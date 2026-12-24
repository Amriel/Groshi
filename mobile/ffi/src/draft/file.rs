//! Вміст файла чернеток (усередині `seal_drafts`). Свій малий двійковий запис:
//! serde в залежностях мосту немає. Кожне читання перевіряє межі, зайвий хвіст —
//! відмова.

use phone_core::{
    CashAdd, Ccy, Change, DebtAdd, DebtBack, Every, FindAnswer, Format, InvoiceDraft, OpCategory,
    OpNote, OpRefund, OpTag, PaidChange, Price, Prices, ProjectDraft, Restore, RowDraft, Status,
    StatusChange, SubscriptionDraft, SwitchOff, Tag, Unit,
};
use zeroize::Zeroizing;

use super::ask::{Typed, Waiting};
use super::entry::{Entry, FIELDS, FORMS};
use super::model::{Bad, Draft, DraftRow, Num, Text};
use super::outbox::{Last, Pending, Slot};
use super::pick::Picked;
use super::{State, UndoPlace};
use crate::invoice::{InvoiceCurrency, InvoiceFormat, PriceKind, SavedForm};

/// Версію 1 (без питань «Порадникові») досі читаємо: там набране й черга команд.
const VERSION: u8 = 5;

#[derive(Default)]
struct W(Zeroizing<Vec<u8>>);

impl W {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn bool(&mut self, v: bool) {
        self.u8(u8::from(v));
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_bits().to_be_bytes());
    }
    fn len(&mut self, v: usize) {
        self.u32(u32::try_from(v).unwrap_or(u32::MAX));
    }
    fn str(&mut self, v: &str) {
        self.len(v.len());
        self.0.extend_from_slice(v.as_bytes());
    }
    fn opt<T>(&mut self, v: Option<&T>, f: impl FnOnce(&mut W, &T)) {
        self.bool(v.is_some());
        if let Some(v) = v {
            f(self, v);
        }
    }
    fn opt_str(&mut self, v: Option<&String>) {
        self.opt(v, |w, s| w.str(s));
    }
    fn list<T>(&mut self, v: &[T], f: impl Fn(&mut W, &T)) {
        self.len(v.len());
        for item in v {
            f(self, item);
        }
    }
}

struct R<'a>(&'a [u8]);

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        <[u8; N]>::try_from(self.take(N)?).ok()
    }
    fn u8(&mut self) -> Option<u8> {
        let [v] = self.array::<1>()?;
        Some(v)
    }
    fn bool(&mut self) -> Option<bool> {
        match self.u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_be_bytes)
    }
    fn i64(&mut self) -> Option<i64> {
        self.array().map(i64::from_be_bytes)
    }
    fn f64(&mut self) -> Option<f64> {
        let v = f64::from_bits(u64::from_be_bytes(self.array()?));
        v.is_finite().then_some(v)
    }
    fn str(&mut self) -> Option<String> {
        let n = usize::try_from(self.u32()?).ok()?;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    fn opt<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<Option<T>> {
        Some(if self.bool()? { Some(f(self)?) } else { None })
    }
    fn opt_str(&mut self) -> Option<Option<String>> {
        self.opt(Self::str)
    }
    fn list<T>(&mut self, f: impl Fn(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let n = self.u32()?;
        let mut out = Vec::new();
        // Місце наперед не виділяємо: довжину прочитано з файла.
        for _ in 0..n {
            out.push(f(self)?);
        }
        Some(out)
    }
}

/// Варіант переліку — його місце в сталому списку.
macro_rules! codes {
    ($write:ident, $read:ident, $ty:ty, [$($v:path),+]) => {
        fn $write(w: &mut W, v: &$ty) {
            let at = [$($v),+].iter().position(|x| x == v).unwrap_or(0);
            w.u8(u8::try_from(at).unwrap_or(0));
        }
        fn $read(r: &mut R) -> Option<$ty> {
            [$($v),+].get(usize::from(r.u8()?)).copied()
        }
    };
}

codes!(w_unit, r_unit, Unit, [Unit::Days, Unit::Units]);
codes!(
    w_status,
    r_status,
    Status,
    [Status::Active, Status::Done, Status::Paid]
);
codes!(w_ccy, r_ccy, Ccy, [Ccy::Usd, Ccy::Eur, Ccy::Uah]);
codes!(
    w_tag,
    r_tag,
    Tag,
    [Tag::Debt, Tag::Rent, Tag::Family, Tag::Gift]
);
codes!(
    w_every,
    r_every,
    Every,
    [
        Every::Week,
        Every::TwoWeeks,
        Every::Month,
        Every::Quarter,
        Every::Half,
        Every::Year
    ]
);
codes!(w_prices, r_prices, Prices, [Prices::Net, Prices::WithTax]);
codes!(
    w_format,
    r_format,
    Format,
    [
        Format::ActBoth,
        Format::Both,
        Format::ActEn,
        Format::En,
        Format::ActUa,
        Format::Ua
    ]
);

codes!(
    w_form_ccy,
    r_form_ccy,
    InvoiceCurrency,
    [
        InvoiceCurrency::Usd,
        InvoiceCurrency::Eur,
        InvoiceCurrency::Uah
    ]
);
codes!(
    w_form_prices,
    r_form_prices,
    PriceKind,
    [PriceKind::Net, PriceKind::WithTax]
);
codes!(
    w_form_format,
    r_form_format,
    InvoiceFormat,
    [
        InvoiceFormat::ActBoth,
        InvoiceFormat::Both,
        InvoiceFormat::ActEn,
        InvoiceFormat::En,
        InvoiceFormat::ActUa,
        InvoiceFormat::Ua
    ]
);

fn w_typed(w: &mut W, t: &Typed) {
    w.opt_str(t.chat.as_ref());
    w.str(&t.text);
}

fn r_typed(r: &mut R) -> Option<Typed> {
    Some(Typed {
        chat: r.opt_str()?,
        text: r.str()?,
    })
}

fn w_waiting(w: &mut W, q: &Waiting) {
    w.str(&q.id);
    w.opt_str(q.chat.as_ref());
    w.str(&q.text);
    w.i64(q.at);
    for v in [&q.model, &q.effort, &q.who] {
        w.opt_str(v.as_ref());
    }
}

fn r_waiting(r: &mut R, version: u8) -> Option<Waiting> {
    let mut waiting = Waiting {
        id: r.str()?,
        chat: r.opt_str()?,
        text: r.str()?,
        at: r.i64()?,
        model: None,
        effort: None,
        who: None,
    };
    if version > 2 {
        for v in [&mut waiting.model, &mut waiting.effort, &mut waiting.who] {
            *v = r.opt_str()?;
        }
    }
    Some(waiting)
}

fn w_picked(w: &mut W, p: &Picked) {
    w.str(&p.by);
    w.opt_str(p.model.as_ref());
    w.opt_str(p.effort.as_ref());
}

fn r_picked(r: &mut R) -> Option<Picked> {
    Some(Picked {
        by: r.str()?,
        model: r.opt_str()?,
        effort: r.opt_str()?,
    })
}

fn w_form(w: &mut W, f: &SavedForm) {
    w.str(&f.project);
    for v in [
        &f.no, &f.date, &f.profile, &f.cname, &f.creg, &f.caddr, &f.agr, &f.agrd,
    ] {
        w.opt_str(v.as_ref());
    }
    w.opt(f.currency.as_ref(), w_form_ccy);
    w.opt(f.prices.as_ref(), w_form_prices);
    w.opt(f.format.as_ref(), w_form_format);
    w.opt(f.replace.as_ref(), |w, (replace, open)| {
        w.bool(*replace);
        w.list(open, |w, no| w.str(no));
    });
}

fn r_form(r: &mut R) -> Option<SavedForm> {
    Some(SavedForm {
        project: r.str()?,
        no: r.opt_str()?,
        date: r.opt_str()?,
        profile: r.opt_str()?,
        cname: r.opt_str()?,
        creg: r.opt_str()?,
        caddr: r.opt_str()?,
        agr: r.opt_str()?,
        agrd: r.opt_str()?,
        currency: r.opt(r_form_ccy)?,
        prices: r.opt(r_form_prices)?,
        format: r.opt(r_form_format)?,
        replace: r.opt(|r| Some((r.bool()?, r.list(R::str)?)))?,
    })
}

fn w_text(w: &mut W, t: &Text) {
    w.str(&t.text);
    w.str(&t.base);
    w.bool(t.masked);
}

fn r_text(r: &mut R) -> Option<Text> {
    Some(Text {
        text: r.str()?,
        base: r.str()?,
        masked: r.bool()?,
    })
}

fn w_num(w: &mut W, n: &Num) {
    w.str(&n.text);
    w.f64(n.value);
    w.f64(n.base);
    w.u8(match n.bad {
        None => 0,
        Some(Bad::NotNumber) => 1,
        Some(Bad::Negative) => 2,
        Some(Bad::TooBig) => 3,
    });
}

fn r_num(r: &mut R) -> Option<Num> {
    Some(Num {
        text: r.str()?,
        value: r.f64()?,
        base: r.f64()?,
        bad: match r.u8()? {
            0 => None,
            1 => Some(Bad::NotNumber),
            2 => Some(Bad::Negative),
            3 => Some(Bad::TooBig),
            _ => return None,
        },
    })
}

fn w_draft_row(w: &mut W, row: &DraftRow) {
    w.u32(row.uid);
    w.opt_str(row.id.as_ref());
    w_text(w, &row.task);
    w.str(&row.kind);
    w.str(&row.base_kind);
    w_unit(w, &row.unit);
    w_unit(w, &row.base_unit);
    for n in [&row.rate, &row.days, &row.ot, &row.ind] {
        w_num(w, n);
    }
    w_text(w, &row.note);
}

fn r_draft_row(r: &mut R) -> Option<DraftRow> {
    Some(DraftRow {
        uid: r.u32()?,
        id: r.opt_str()?,
        task: r_text(r)?,
        kind: r.str()?,
        base_kind: r.str()?,
        unit: r_unit(r)?,
        base_unit: r_unit(r)?,
        rate: r_num(r)?,
        days: r_num(r)?,
        ot: r_num(r)?,
        ind: r_num(r)?,
        note: r_text(r)?,
    })
}

fn w_draft(w: &mut W, d: &Draft) {
    w.str(&d.key);
    w.opt_str(d.id.as_ref());
    w.opt_str(d.mark.as_ref());
    w.opt(d.before.as_ref(), |w, b| w.opt_str(b.as_ref()));
    w_text(w, &d.client);
    w_text(w, &d.name);
    for n in [&d.rate, &d.tax, &d.usd] {
        w_num(w, n);
    }
    w.list(&d.rows, w_draft_row);
    w.list(&d.base_ids, |w, id| w.opt_str(id.as_ref()));
    w.u32(d.next_uid);
    w.opt_str(d.mac_error.as_ref());
}

fn r_draft(r: &mut R) -> Option<Draft> {
    Some(Draft {
        key: r.str()?,
        id: r.opt_str()?,
        mark: r.opt_str()?,
        before: r.opt(R::opt_str)?,
        client: r_text(r)?,
        name: r_text(r)?,
        rate: r_num(r)?,
        tax: r_num(r)?,
        usd: r_num(r)?,
        rows: r.list(r_draft_row)?,
        base_ids: r.list(R::opt_str)?,
        next_uid: r.u32()?,
        mac_error: r.opt_str()?,
    })
}

fn w_change(w: &mut W, change: &Change) {
    match change {
        Change::ProjectSave(p) => {
            w.u8(0);
            w.opt_str(p.id.as_ref());
            w.opt_str(p.mark.as_ref());
            w.opt_str(p.client.as_ref());
            w.opt_str(p.name.as_ref());
            for v in [p.rate, p.tax, p.usd] {
                w.f64(v);
            }
            w.list(&p.rows, |w, row| {
                w.opt_str(row.id.as_ref());
                w.opt_str(row.task.as_ref());
                w.str(&row.kind);
                w_unit(w, &row.unit);
                for v in [row.rate, row.days, row.ot, row.ind] {
                    w.f64(v);
                }
                w.opt_str(row.note.as_ref());
            });
        }
        Change::ProjectStatus(s) => {
            w.u8(1);
            w.str(&s.id);
            w_status(w, &s.was);
            w_status(w, &s.to);
            w.opt_str(s.date.as_ref());
        }
        Change::InvoiceCreate(i) => {
            w.u8(2);
            w.str(&i.project);
            w.str(&i.mark);
            w.list(&i.open, |w, no| w.str(no));
            w.bool(i.replace);
            w.str(&i.no);
            w.str(&i.date);
            w.str(&i.profile);
            for v in [&i.cname, &i.creg, &i.caddr, &i.agr, &i.agrd] {
                w.opt_str(v.as_ref());
            }
            w_ccy(w, &i.ccy);
            w.opt(i.eur.as_ref(), |w, v| w.f64(*v));
            w_format(w, &i.format);
            w_prices(w, &i.prices);
        }
        Change::InvoicePaid(p) => {
            w.u8(3);
            w.str(&p.no);
            w.opt_str(p.was.as_ref());
            w.opt_str(p.to.as_ref());
        }
        Change::InvoiceDoc { no } => {
            w.u8(4);
            w.str(no);
        }
        Change::Undo { of } => {
            w.u8(5);
            w.str(of);
        }
        Change::SubscriptionRestore(s) => {
            w.u8(6);
            w.str(&s.key);
            w.bool(s.off);
            w.opt_str(s.next.as_ref());
        }
        Change::SubscriptionOff(o) => {
            w.u8(7);
            w.str(&o.key);
            w.bool(o.live);
        }
        Change::SubscriptionFind(f) => {
            w.u8(8);
            w.str(&f.key);
            w.bool(f.mine);
        }
        Change::SubscriptionSave(d) => {
            w.u8(9);
            w.opt_str(d.key.as_ref());
            w.opt_str(d.mark.as_ref());
            w.opt_str(d.name.as_ref());
            w.opt(d.price.as_ref(), |w, p| {
                w.f64(p.amount);
                w.str(&p.ccy);
            });
            w.opt(d.period.as_ref(), w_every);
            w.opt_str(d.next.as_ref());
            w.opt_str(d.cat.as_ref());
            w.opt_str(d.note.as_ref());
        }
        Change::OpCategory(c) => {
            w.u8(10);
            w.str(&c.op);
            w.str(&c.cat);
            w.opt_str(c.sub.as_ref());
            w.opt_str(c.like.as_ref());
        }
        Change::OpNote(n) => {
            w.u8(11);
            w.str(&n.op);
            w.opt_str(n.was.as_ref());
            w.str(&n.note);
        }
        Change::OpTag(t) => {
            w.u8(12);
            w.str(&t.op);
            w.opt(t.tag.as_ref(), w_tag);
            w.opt_str(t.who.as_ref());
        }
        Change::OpRefund(o) => {
            w.u8(13);
            w.str(&o.op);
            w.bool(o.refund);
            w.opt_str(o.of.as_ref());
        }
        Change::DebtAdd(d) => {
            w.u8(14);
            w.str(&d.who);
            w.f64(d.amount);
            w.str(&d.date);
            w.opt_str(d.note.as_ref());
        }
        Change::DebtBack(d) => {
            w.u8(15);
            w.str(&d.key);
            w.bool(d.back);
        }
        Change::CashAdd(c) => {
            w.u8(16);
            w.bool(c.income);
            w.str(&c.name);
            w.f64(c.amount);
            w_ccy(w, &c.ccy);
            w.str(&c.date);
            w.str(&c.cat);
            w.opt_str(c.sub.as_ref());
        }
        // У черзі не буває: лише щоб перелік був повний.
        Change::BankSync {} => w.u8(17),
        Change::OpDelete { op } => {
            w.u8(18);
            w.str(op);
        }
    }
}

fn r_change(r: &mut R) -> Option<Change> {
    Some(match r.u8()? {
        0 => Change::ProjectSave(ProjectDraft {
            id: r.opt_str()?,
            mark: r.opt_str()?,
            client: r.opt_str()?,
            name: r.opt_str()?,
            rate: r.f64()?,
            tax: r.f64()?,
            usd: r.f64()?,
            rows: r.list(|r| {
                Some(RowDraft {
                    id: r.opt_str()?,
                    task: r.opt_str()?,
                    kind: r.str()?,
                    unit: r_unit(r)?,
                    rate: r.f64()?,
                    days: r.f64()?,
                    ot: r.f64()?,
                    ind: r.f64()?,
                    note: r.opt_str()?,
                })
            })?,
        }),
        1 => Change::ProjectStatus(StatusChange {
            id: r.str()?,
            was: r_status(r)?,
            to: r_status(r)?,
            date: r.opt_str()?,
        }),
        2 => Change::InvoiceCreate(InvoiceDraft {
            project: r.str()?,
            mark: r.str()?,
            open: r.list(R::str)?,
            replace: r.bool()?,
            no: r.str()?,
            date: r.str()?,
            profile: r.str()?,
            cname: r.opt_str()?,
            creg: r.opt_str()?,
            caddr: r.opt_str()?,
            agr: r.opt_str()?,
            agrd: r.opt_str()?,
            ccy: r_ccy(r)?,
            eur: r.opt(R::f64)?,
            format: r_format(r)?,
            prices: r_prices(r)?,
        }),
        3 => Change::InvoicePaid(PaidChange {
            no: r.str()?,
            was: r.opt_str()?,
            to: r.opt_str()?,
        }),
        4 => Change::InvoiceDoc { no: r.str()? },
        5 => Change::Undo { of: r.str()? },
        6 => Change::SubscriptionRestore(Restore {
            key: r.str()?,
            off: r.bool()?,
            next: r.opt_str()?,
        }),
        7 => Change::SubscriptionOff(SwitchOff {
            key: r.str()?,
            live: r.bool()?,
        }),
        8 => Change::SubscriptionFind(FindAnswer {
            key: r.str()?,
            mine: r.bool()?,
        }),
        9 => Change::SubscriptionSave(SubscriptionDraft {
            key: r.opt_str()?,
            mark: r.opt_str()?,
            name: r.opt_str()?,
            price: r.opt(|r| {
                Some(Price {
                    amount: r.f64()?,
                    ccy: r.str()?,
                })
            })?,
            period: r.opt(r_every)?,
            next: r.opt_str()?,
            cat: r.opt_str()?,
            note: r.opt_str()?,
        }),
        10 => Change::OpCategory(OpCategory {
            op: r.str()?,
            cat: r.str()?,
            sub: r.opt_str()?,
            like: r.opt_str()?,
        }),
        11 => Change::OpNote(OpNote {
            op: r.str()?,
            was: r.opt_str()?,
            note: r.str()?,
        }),
        12 => Change::OpTag(OpTag {
            op: r.str()?,
            tag: r.opt(r_tag)?,
            who: r.opt_str()?,
        }),
        13 => Change::OpRefund(OpRefund {
            op: r.str()?,
            refund: r.bool()?,
            of: r.opt_str()?,
        }),
        14 => Change::DebtAdd(DebtAdd {
            who: r.str()?,
            amount: r.f64()?,
            date: r.str()?,
            note: r.opt_str()?,
        }),
        15 => Change::DebtBack(DebtBack {
            key: r.str()?,
            back: r.bool()?,
        }),
        16 => Change::CashAdd(CashAdd {
            income: r.bool()?,
            name: r.str()?,
            amount: r.f64()?,
            ccy: r_ccy(r)?,
            date: r.str()?,
            cat: r.str()?,
            sub: r.opt_str()?,
        }),
        17 => Change::BankSync {},
        18 => Change::OpDelete { op: r.str()? },
        _ => return None,
    })
}

fn w_entry(w: &mut W, e: &Entry) {
    w.u8(e.form);
    w.str(&e.target);
    w.list(&e.values, |w, (field, text)| {
        w.u8(*field);
        w.str(text);
    });
    w.opt(e.sent.as_ref(), |w, id| w.0.extend_from_slice(id));
}

fn r_entry(r: &mut R) -> Option<Entry> {
    Some(Entry {
        form: r.u8().filter(|f| *f < FORMS)?,
        target: r.str()?,
        values: r.list(|r| Some((r.u8().filter(|f| *f < FIELDS)?, r.str()?)))?,
        sent: r.opt(R::array)?,
    })
}

codes!(
    w_place,
    r_place,
    UndoPlace,
    [
        UndoPlace::Estimates,
        UndoPlace::Subscriptions,
        UndoPlace::Operations,
        UndoPlace::Debts
    ]
);

fn r_last(r: &mut R, version: u8) -> Option<Last> {
    let id = r.array()?;
    let project = r.str()?;
    let what = r.str()?;
    let invoice = r.bool()?;
    let place = if version > 3 {
        r_place(r)?
    } else {
        Last::place_of_old(&what, invoice)
    };
    Some(Last {
        id,
        project,
        what,
        invoice,
        place,
    })
}

fn w_pending(w: &mut W, p: &Pending) {
    w.u8(p.slot.code());
    w.str(p.slot.target());
    w.0.extend_from_slice(&p.id);
    w_change(w, &p.change);
    w.bool(p.doubt);
    w.opt(p.shown.as_ref(), |w, shown| {
        for v in shown {
            w.f64(*v);
        }
    });
    w.list(&p.uids, |w, uid| w.u32(*uid));
    w.opt_str(p.name.as_ref());
}

fn r_pending(r: &mut R, version: u8) -> Option<Pending> {
    Some(Pending {
        slot: Slot::read(r.u8()?, r.str()?)?,
        id: r.array()?,
        change: r_change(r)?,
        doubt: r.bool()?,
        shown: r.opt(|r| Some([r.f64()?, r.f64()?, r.f64()?]))?,
        uids: r.list(R::u32)?,
        name: if version > 4 { r.opt_str()? } else { None },
    })
}

/// Правка без змін і без команди — не чернетка: її не зберігаємо.
pub(super) fn encode(state: &State) -> Option<Zeroizing<Vec<u8>>> {
    let drafts: Vec<&Draft> = state
        .drafts
        .iter()
        .filter(|d| {
            d.changed()
                || state
                    .pending
                    .iter()
                    .any(|p| p.slot == Slot::Save(d.key.clone()))
        })
        .collect();
    // Порожнє — це «немає чернеток»: Swift прибирає файл.
    if drafts.is_empty()
        && state.pending.is_empty()
        && state.last.is_none()
        && state.forms.is_empty()
        && state.typed.is_empty()
        && state.asked.is_none()
        && state.picks.is_empty()
        && state.entries.is_empty()
    {
        return None;
    }
    let mut w = W::default();
    w.u8(VERSION);
    w.len(drafts.len());
    for d in drafts {
        w_draft(&mut w, d);
    }
    w.list(&state.pending, w_pending);
    w.opt(state.last.as_ref(), |w, last| {
        w.0.extend_from_slice(&last.id);
        w.str(&last.project);
        w.str(&last.what);
        w.bool(last.invoice);
        w_place(w, &last.place);
    });
    w.list(&state.forms, w_form);
    w.list(&state.typed, w_typed);
    w.opt(state.asked.as_ref(), w_waiting);
    w.list(&state.picks, w_picked);
    w.list(&state.entries, w_entry);
    Some(w.0)
}

pub(super) fn decode(plain: &[u8]) -> Option<State> {
    let mut r = R(plain);
    let version = r.u8()?;
    if !(1..=VERSION).contains(&version) {
        return None;
    }
    let mut state = State {
        drafts: r.list(r_draft)?,
        pending: r.list(|r| r_pending(r, version))?,
        last: r.opt(|r| r_last(r, version))?,
        forms: r.list(r_form)?,
        ..State::default()
    };
    if version > 1 {
        state.typed = r.list(r_typed)?;
        state.asked = r.opt(|r| r_waiting(r, version))?;
    }
    if version > 2 {
        state.picks = r.list(r_picked)?;
    }
    if version > 3 {
        state.entries = r.list(r_entry)?;
    }
    r.0.is_empty().then_some(state)
}
