//! «Підписки»: свої, зупинені, схожі на підписки й вимкнені. Рахує й шукає їх Mac.

use phone_core::{Every, Op, Regular};

use super::card::{money_row, row, CardRow};
use super::edit::rights;
use super::pays::due;
use super::{Ledger, View};
use crate::draft::outbox::ENABLE;
use crate::money::{sum, Cents, Sum, Tone};
use crate::when::{plural, Date};

#[derive(uniffi::Record)]
pub struct Regulars {
    /// `false` — копія зі старого Mac: про підписки вона не каже нічого.
    pub known: bool,
    pub month: Sum,
    pub month_alt: Option<Sum>,
    pub year: Sum,
    /// «6 активних, 1 зупинена».
    pub count: String,
    pub active: Vec<RegularRow>,
    pub stopped: Vec<RegularRow>,
    pub finds: Vec<RegularRow>,
    /// Вимкнені на Mac; зі старим Mac порожньо.
    pub off: Vec<RegularRow>,
    /// «3 підписки».
    pub off_count: String,
    /// Чи можна додати нову.
    pub can_add: bool,
}

#[derive(uniffi::Record)]
pub struct RegularRow {
    pub key: String,
    /// День і місяць наступного списання; порожні — зупинена чи дати немає.
    pub day: String,
    pub mon: String,
    pub title: String,
    pub sub: String,
    /// `None` — невідома.
    pub sum: Option<Sum>,
    /// Та сама сума у валюті підписки.
    pub own: Option<Sum>,
}

#[derive(uniffi::Record)]
pub struct RegularCard {
    pub title: String,
    pub every: String,
    pub sum: Option<Sum>,
    pub own: Option<Sum>,
    pub rows: Vec<CardRow>,
    /// Ще не підтверджена.
    pub find: bool,
    /// Напис кнопки з кількістю; `None` — показати нічого.
    pub ops: Option<String>,
    /// Привʼязаних операцій немає: шукати за назвою, як Mac.
    pub by_name: bool,
    /// `None` — повертати нічого або Mac ще не вміє.
    pub restore: Option<Restoring>,
    /// Чи можна вимкнути: своя, Mac це вміє й зміни дозволено.
    pub can_off: bool,
    /// Знайдену можна прийняти чи відхилити звідси.
    pub can_answer: bool,
    /// Свою, не вимкнену, можна правити.
    pub can_edit: bool,
}

/// Як повернути вимкнену чи зупинену.
#[derive(uniffi::Record)]
pub struct Restoring {
    /// Свіжих списань немає: дату наступного мусить назвати людина.
    pub asks: bool,
    /// Дата, яку апка й так вважала б наступною: на ній відкривається календар.
    pub next: Option<String>,
    /// Чому зараз не можна.
    pub why: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Own,
    Find,
    Off,
}

pub(crate) fn every(period: Every) -> &'static str {
    match period {
        Every::Week => "щотижня",
        Every::TwoWeeks => "раз на 2 тижні",
        Every::Month => "щомісяця",
        Every::Quarter => "раз на квартал",
        Every::Half => "раз на пів року",
        Every::Year => "щороку",
    }
}

fn date(text: Option<&String>) -> Option<Date> {
    text.and_then(|d| Date::parse(d))
}

/// Сума в валюті показу й, коли підписка в іншій, — у її власній. Без курсу є
/// лише власна. Коли це одна валюта, показуємо точну, а не перераховану.
fn sums(v: &View, r: &Regular) -> (Option<Sum>, Option<Sum>) {
    let shown = r.amount.map(|a| v.money.plain(a));
    let own = r
        .orig
        .as_ref()
        .map(|o| sum(o.amount, &o.ccy, Cents::Present, false, Tone::Plain));
    let same = r.orig.as_ref().is_some_and(|o| v.money.is(&o.ccy));
    match (shown, own) {
        (None, own) => (own, None),
        (Some(_), Some(own)) if same => (Some(own), None),
        pair => pair,
    }
}

fn line(v: &View, r: &Regular, kind: Kind) -> RegularRow {
    // У вимкненої `live` каже лише, що списання свіжі: наступного вона не чекає.
    let live = r.live && kind != Kind::Off;
    let next = date(r.next.as_ref()).filter(|_| live);
    let every = every(r.period);
    let sub = match (live, kind, &r.conf) {
        (_, Kind::Find, Some(conf)) => format!("{every}, впевненість {conf}"),
        (false, ..) => match date(r.last.as_ref()) {
            Some(last) => format!("{every}, востаннє {}", last.day_month(v.today)),
            None => every.into(),
        },
        _ => next.map_or_else(
            || every.into(),
            |next| format!("{every}, {}", due(next, v.today)),
        ),
    };
    let (sum, own) = sums(v, r);
    RegularRow {
        key: r.key.clone(),
        day: next.map_or_else(String::new, |d| d.d.to_string()),
        mon: next.map_or_else(String::new, |d| d.short_month().into()),
        title: r.name.clone(),
        sub,
        sum,
        own,
    }
}

pub(super) fn build(l: &Ledger, now: i64) -> Regulars {
    let v = l.view(now);
    let s = &l.snap;
    let lines = |live: bool| -> Vec<RegularRow> {
        s.subs
            .iter()
            .filter(|r| r.live == live)
            .map(|r| line(&v, r, Kind::Own))
            .collect()
    };
    let (active, stopped) = (lines(true), lines(false));
    let count = |n: usize, one, few, many| {
        let n = u64::try_from(n).unwrap_or(u64::MAX);
        format!("{n} {}", plural(n, one, few, many))
    };
    let mut text = count(active.len(), "активна", "активні", "активних");
    if !stopped.is_empty() {
        let off = count(stopped.len(), "зупинена", "зупинені", "зупинених");
        text = format!("{text}, {off}");
    }
    let month = s.subs_month.unwrap_or(0.0);
    let off = s.subs_off.as_deref().unwrap_or_default();
    Regulars {
        known: s.subs_month.is_some(),
        month: v.money.plain(month),
        month_alt: v.money.alt(month),
        year: v.money.plain(s.subs_year.unwrap_or(0.0)),
        count: text,
        active,
        stopped,
        finds: s.finds.iter().map(|r| line(&v, r, Kind::Find)).collect(),
        off: off.iter().map(|r| line(&v, r, Kind::Off)).collect(),
        off_count: count(off.len(), "підписка", "підписки", "підписок"),
        can_add: rights(s).is_some(),
    }
}

fn find<'a>(l: &'a Ledger, key: &str) -> Option<(&'a Regular, Kind)> {
    let off = l.snap.subs_off.as_deref().unwrap_or_default();
    [
        (&l.snap.subs[..], Kind::Own),
        (&l.snap.finds, Kind::Find),
        (off, Kind::Off),
    ]
    .into_iter()
    .find_map(|(list, kind)| Some((list.iter().find(|r| r.key == key)?, kind)))
}

/// Повернути можна зупинену чи вимкнену, і лише коли Mac це вміє: старий про
/// вимкнені не каже нічого.
fn restoring(l: &Ledger, v: &View, r: &Regular, kind: Kind) -> Option<Restoring> {
    l.snap.subs_off.as_ref()?;
    if kind == Kind::Find || kind == Kind::Own && r.live {
        return None;
    }
    let next = date(r.next.as_ref()).filter(|d| *d >= v.today);
    Some(Restoring {
        asks: !r.live,
        next: next.map(crate::draft::iso),
        why: (!l.snap.can_change).then(|| format!("Зміни з телефона вимкнені. {ENABLE}")),
    })
}

/// Місця операцій підписки у знімку, за зростанням.
pub(crate) fn places<'a>(l: &'a Ledger, key: &str) -> &'a [u32] {
    find(l, key).map_or(&[], |(r, _)| &r.ops)
}

/// Підписка, до якої привʼязано операцію. Остання зі списку: так на Mac
/// розвʼязує спір `txSubMap()`.
pub(super) fn of_op(l: &Ledger, op: u32) -> Option<&Regular> {
    let has = |r: &&Regular| r.ops.binary_search(&op).is_ok();
    l.snap.subs.iter().rev().find(has)
}

/// «Музика, щомісяця, 329 ₴» — для картки операції.
pub(super) fn op_row(v: &View, r: &Regular) -> CardRow {
    let before = format!("{}, {}", r.name, every(r.period));
    match sums(v, r).0 {
        Some(sum) => money_row("Підписка", &format!("{before}, "), &sum, ""),
        None => row("Підписка", before),
    }
}

pub(super) fn card(l: &Ledger, now: i64, key: &str) -> Option<RegularCard> {
    let v = l.view(now);
    let (r, kind) = find(l, key)?;
    let mut rows = Vec::new();
    let day = |d: Date| d.day_month(v.today);
    if kind == Kind::Off {
        rows.push(row("Стан", "вимкнена"));
    } else if !r.live {
        rows.push(row("Стан", "зупинена"));
    } else if let Some(next) = date(r.next.as_ref()) {
        let text = format!("{}, {}", day(next), due(next, v.today));
        rows.push(row("Наступне списання", text));
    }
    if let Some(last) = date(r.last.as_ref()) {
        rows.push(row("Останнє списання", day(last)));
    }
    if let Some(month) = r.month.filter(|_| r.period != Every::Month) {
        rows.push(money_row("На місяць", "", &v.money.plain(month), ""));
    }
    for (label, text) in [
        ("Категорія", Some(&r.cat)),
        ("Примітка", r.note.as_ref()),
        ("Як визначено", r.why.as_ref()),
        ("Впевненість", r.conf.as_ref()),
    ] {
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            rows.push(row(label, text.as_str()));
        }
    }
    let by_name = r.ops.is_empty();
    let count = if by_name {
        let named = |op: &&Op| op.title == r.name;
        l.snap.ops.iter().filter(named).count()
    } else {
        r.ops.len()
    };
    let count = u64::try_from(count).unwrap_or(u64::MAX);
    let ops = (count > 0).then(|| {
        let word = plural(count, "операцію", "операції", "операцій");
        format!("Показати {count} {word}")
    });
    let (sum, own) = sums(&v, r);
    Some(RegularCard {
        title: r.name.clone(),
        every: every(r.period).into(),
        sum,
        own,
        rows,
        find: kind == Kind::Find,
        ops,
        by_name,
        restore: restoring(l, &v, r, kind),
        can_off: kind == Kind::Own && l.snap.can_change && l.snap.can_sub_off,
        can_answer: kind == Kind::Find && rights(&l.snap).is_some(),
        can_edit: kind == Kind::Own && r.mark.is_some() && rights(&l.snap).is_some(),
    })
}
