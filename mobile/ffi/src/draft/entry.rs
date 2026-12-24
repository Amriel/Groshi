//! Форми підписок, операцій, боргів і готівки. Одна будова на всі: Swift малює
//! поля за переліком, а що це за поля, помилки й готовність каже Rust. Зберігається
//! лише набране — решта щоразу береться зі свіжого знімка.

use std::sync::Arc;

use phone_core::{
    CashAdd, Ccy, Change, DebtAdd, Edit, Every, Op, OpCategory, OpNote, OpTag, Order, Price,
    Regular, Snapshot, SubscriptionDraft, Tag, MAX_MEMO, MAX_WHO,
};

use super::model::{invalid_text, trimmed, typed};
use super::outbox::Slot;
use super::view::FieldView;
use super::{iso, quick, refused, DraftError, Drafts, Outgoing, State};
use crate::invoice::date_text;
use crate::ledger::edit::{debt_of, editable, is_expense, rights, GONE_OP};
use crate::ledger::subs::every;
use crate::ledger::{Ledger, View};
use crate::money::{phrase, sum, symbol, usable, Cents, Phrase, Tone, NBSP};
use crate::number;
use crate::when::{plural, Date};

/// Яка форма. Операцію позначає її номер, а не місце у знімку: форма відкрита,
/// поки приходять нові дані, і зміна лягла б на чужу операцію.
#[derive(uniffi::Enum, Clone, PartialEq, Eq, Hash)]
pub enum FormKind {
    NewSubscription,
    Subscription { key: String },
    OpCategory { op: String },
    OpNote { op: String },
    OpDebt { op: String },
    NewDebt,
    Cash,
}

/// Порядок — це код поля у файлі чернеток: лише дописувати в кінець.
#[derive(uniffi::Enum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormFieldId {
    Way,
    Name,
    Amount,
    Currency,
    Period,
    Day,
    Category,
    Subcategory,
    Scope,
    Like,
    Note,
    Who,
}

/// Скільки кодів полів і видів форм знає цей запис.
pub(crate) const FIELDS: u8 = 12;
pub(crate) const FORMS: u8 = 7;
/// Стільки незакінчених форм тримаємо; найстаріші витісняються.
const MAX_ENTRIES: usize = 50;

#[derive(uniffi::Record)]
pub struct FormOption {
    pub id: String,
    pub name: String,
    pub on: bool,
    /// Колір категорії.
    pub slot: Option<u8>,
}

#[derive(uniffi::Enum)]
pub enum FormInput {
    Text,
    Lines,
    Money {
        unit: String,
    },
    /// `coming` — лише від сьогодні, інакше лише до сьогодні.
    Day {
        iso: Option<String>,
        coming: bool,
    },
    /// Підказки, але набрати можна й своє.
    Suggest {
        options: Vec<FormOption>,
    },
    Choice {
        options: Vec<FormOption>,
    },
    Segments {
        options: Vec<FormOption>,
    },
}

#[derive(uniffi::Record)]
pub struct FormField {
    pub id: FormFieldId,
    pub label: String,
    pub field: FieldView,
    pub input: FormInput,
}

#[derive(uniffi::Record)]
pub struct FormView {
    pub title: String,
    pub sub: Option<Phrase>,
    pub fields: Vec<FormField>,
    pub hint: Option<Phrase>,
    /// Напис кнопки.
    pub send: String,
    pub ready: bool,
    /// Людина щось набрала.
    pub typed: bool,
}

/// Набране в одній формі.
#[derive(Clone, PartialEq)]
pub(crate) struct Entry {
    pub form: u8,
    /// Відбиток підписки чи номер операції; порожньо — форма нового.
    pub target: String,
    /// Код поля й текст.
    pub values: Vec<(u8, String)>,
    /// Номер команди, якою це відправлено; правка знімає.
    pub sent: Option<[u8; 16]>,
}

impl FormKind {
    fn key(&self) -> (u8, &str) {
        match self {
            FormKind::NewSubscription => (0, ""),
            FormKind::Subscription { key } => (1, key),
            FormKind::OpCategory { op } => (2, op),
            FormKind::OpNote { op } => (3, op),
            FormKind::OpDebt { op } => (4, op),
            FormKind::NewDebt => (5, ""),
            FormKind::Cash => (6, ""),
        }
    }

    fn slot(&self) -> Slot {
        match self {
            FormKind::NewSubscription => Slot::NewSubscription,
            FormKind::Subscription { key } => Slot::Regular(key.clone()),
            FormKind::OpCategory { op } => Slot::Category(op.clone()),
            FormKind::OpNote { op } => Slot::Note(op.clone()),
            FormKind::OpDebt { op } => Slot::Tag(op.clone()),
            FormKind::NewDebt => Slot::NewDebt,
            FormKind::Cash => Slot::Cash,
        }
    }

    fn gone(&self) -> &'static str {
        match self {
            FormKind::Subscription { .. } => "Такої підписки вже немає",
            _ => GONE_OP,
        }
    }
}

impl State {
    fn values(&self, kind: &FormKind) -> Vec<(u8, String)> {
        let (form, target) = kind.key();
        let found = self
            .entries
            .iter()
            .find(|e| e.form == form && e.target == target);
        found.map(|e| e.values.clone()).unwrap_or_default()
    }

    /// Записує набране форми; порожнє прибирає.
    fn keep(&mut self, kind: &FormKind, values: Vec<(u8, String)>) {
        let (form, target) = kind.key();
        self.entries
            .retain(|e| e.form != form || e.target != target);
        if !values.is_empty() {
            self.entries.push(Entry {
                form,
                target: target.to_string(),
                values,
                sent: None,
            });
            let extra = self.entries.len().saturating_sub(MAX_ENTRIES);
            self.entries.drain(..extra);
        }
    }

    pub(super) fn sending(&mut self, form: u8, target: &str, id: [u8; 16]) {
        let found = self
            .entries
            .iter_mut()
            .find(|e| e.form == form && e.target == target);
        if let Some(e) = found {
            e.sent = Some(id);
        }
    }
}

/// Чому значення не годиться: `error` — біля набраного поля, `hint` — коли людина
/// його ще не чіпала.
struct Problem {
    error: &'static str,
    hint: &'static str,
}

fn problem(error: &'static str, hint: &'static str) -> Option<Problem> {
    Some(Problem { error, hint })
}

const BAD_TEXT: &str = "Задовгий текст або недопустимі знаки";
const EMPTY: &str = "Заповніть поле";

struct Sheet<'a> {
    typed: &'a [(u8, String)],
    fields: Vec<FormField>,
    /// Значення зі знімка й чи замкнене поле.
    bases: Vec<(FormFieldId, String, bool)>,
    missing: Option<&'static str>,
    bad: bool,
    dirty: bool,
}

impl<'a> Sheet<'a> {
    fn new(typed: &'a [(u8, String)]) -> Self {
        Sheet {
            typed,
            fields: Vec::new(),
            bases: Vec::new(),
            missing: None,
            bad: false,
            dirty: false,
        }
    }

    fn value(&self, id: FormFieldId, base: &str) -> String {
        let found = self.typed.iter().find(|(f, _)| *f == id as u8);
        found.map_or_else(|| base.to_string(), |(_, v)| v.clone())
    }

    /// Набране, що дорівнює тому, що вже є, — не зміна.
    fn changed(&self, id: FormFieldId, base: &str) -> bool {
        trimmed(&self.value(id, base)) != trimmed(base)
    }

    fn push(
        &mut self,
        id: FormFieldId,
        label: &str,
        base: &str,
        locked: bool,
        input: FormInput,
        problem: Option<Problem>,
    ) {
        let value = if locked {
            base.to_string()
        } else {
            self.value(id, base)
        };
        let changed = trimmed(&value) != trimmed(base);
        self.dirty |= changed;
        let mut error = None;
        if let Some(p) = problem.filter(|_| !locked) {
            if changed {
                self.bad = true;
                error = Some(p.error.to_string());
            } else {
                self.missing.get_or_insert(p.hint);
            }
        }
        // Дату людина бачить так, як у формі рахунку, а не як її пише команда.
        let text = match &input {
            FormInput::Day { .. } => Date::parse(&value).map(date_text).unwrap_or_default(),
            _ => value,
        };
        self.bases.push((id, base.to_string(), locked));
        self.fields.push(FormField {
            id,
            label: label.into(),
            field: FieldView {
                text,
                locked,
                error,
            },
            input,
        });
    }

    fn ok(&self) -> bool {
        !self.bad && self.missing.is_none()
    }
}

fn passes(change: Change) -> bool {
    Order {
        id: [0; 16],
        change,
    }
    .check()
    .is_ok()
}

fn cash_probe() -> CashAdd {
    CashAdd {
        income: false,
        name: "x".into(),
        amount: 1.0,
        ccy: Ccy::Uah,
        date: "2026-01-01".into(),
        cat: "x".into(),
        sub: None,
    }
}

fn debt_probe() -> DebtAdd {
    DebtAdd {
        who: "x".into(),
        amount: 1.0,
        date: "2026-01-01".into(),
        note: None,
    }
}

// Межі полів не переписані тут: кожну перевіряє `Order::check`.
fn name_fits(v: &str) -> bool {
    let mut probe = cash_probe();
    probe.name = v.into();
    passes(Change::CashAdd(probe))
}

fn note_fits(v: &str) -> bool {
    let mut probe = debt_probe();
    probe.note = Some(v.into());
    passes(Change::DebtAdd(probe))
}

/// Обовʼязкова назва: категорія, назва операції чи підписки.
fn name_problem(v: &str, hint: &'static str) -> Option<Problem> {
    if trimmed(v).is_empty() {
        problem(EMPTY, hint)
    } else if !name_fits(trimmed(v)) {
        problem(BAD_TEXT, "Виправте поля з помилками")
    } else {
        None
    }
}

fn optional_name(v: &str) -> Option<Problem> {
    let v = trimmed(v);
    (!v.is_empty() && !name_fits(v))
        .then(|| problem(BAD_TEXT, "Виправте поля з помилками"))
        .flatten()
}

fn note_problem(v: &str) -> Option<Problem> {
    let v = trimmed(v);
    (!v.is_empty() && !note_fits(v))
        .then(|| problem(BAD_TEXT, "Виправте поля з помилками"))
        .flatten()
}

fn who_problem(v: &str, required: bool) -> Option<Problem> {
    let v = trimmed(v);
    if v.is_empty() {
        return required
            .then(|| problem(EMPTY, "Впишіть, хто винен"))
            .flatten();
    }
    let mut probe = debt_probe();
    probe.who = v.into();
    if passes(Change::DebtAdd(probe)) {
        None
    } else if v.encode_utf16().count() > MAX_WHO {
        problem("Не довше 40 знаків", "Виправте поля з помилками")
    } else {
        problem(BAD_TEXT, "Виправте поля з помилками")
    }
}

/// Число з поля: те саме читання, що в кошторисі.
fn amount(v: &str) -> Result<f64, Problem> {
    let wrong = |error| Problem {
        error,
        hint: "Виправте поля з помилками",
    };
    let value = number::parse(v).map_err(|_| wrong("Не число"))?;
    if trimmed(v).is_empty() {
        return Err(Problem {
            error: EMPTY,
            hint: "Впишіть суму",
        });
    }
    if value < 0.0 {
        return Err(wrong("Не може бути відʼємним"));
    }
    if value == 0.0 {
        return Err(wrong("Має бути більше нуля"));
    }
    let mut probe = debt_probe();
    probe.amount = value;
    if !passes(Change::DebtAdd(probe)) {
        return Err(wrong("Забагато"));
    }
    Ok(value)
}

/// Справжній день календаря.
fn real(text: &str) -> Option<Date> {
    Date::parse(text).filter(|d| Date::from_days(d.days()) == *d)
}

fn day_problem(v: &str, coming: bool, today: Date, hint: &'static str) -> Option<Problem> {
    let Some(day) = real(v) else {
        return problem("Виберіть дату", hint);
    };
    if coming && day < today {
        problem("Ця дата вже минула", "Виправте поля з помилками")
    } else if !coming && day > today {
        problem("Ця дата ще не настала", "Виправте поля з помилками")
    } else {
        None
    }
}

fn day_input(value: &str, coming: bool) -> FormInput {
    FormInput::Day {
        iso: real(value).map(|_| value.to_string()),
        coming,
    }
}

fn option(id: &str, name: &str, on: bool, slot: Option<u8>) -> FormOption {
    FormOption {
        id: id.into(),
        name: name.into(),
        on,
        slot,
    }
}

fn choices(list: &[(&str, &str)], value: &str) -> Vec<FormOption> {
    list.iter()
        .map(|(id, name)| option(id, name, *id == value, None))
        .collect()
}

/// Набране — частина якихось назв: вони стають першими.
fn suggest<'n>(
    names: impl Iterator<Item = &'n str>,
    value: &str,
    typed: bool,
    slot: impl Fn(&str) -> Option<u8>,
) -> FormInput {
    let mut names: Vec<&str> = names.collect();
    let part = trimmed(value).to_lowercase();
    if typed && !part.is_empty() {
        names.sort_by_key(|n| !n.to_lowercase().contains(&part));
    }
    FormInput::Suggest {
        options: names
            .into_iter()
            .map(|n| option(n, n, n == value, slot(n)))
            .collect(),
    }
}

/// Категорії з кольорами списку операцій.
fn category_input(v: &View, edit: &Edit, value: &str, typed: bool) -> FormInput {
    let names = edit.cats.iter().map(|c| c.name.as_str());
    suggest(names, value, typed, |name| Some(v.slot(name)))
}

fn subs_of<'e>(edit: &'e Edit, cat: &str) -> &'e [String] {
    let found = edit.cats.iter().find(|c| c.name == trimmed(cat));
    found.map_or(&[], |c| &c.subs)
}

fn sub_input(edit: &Edit, cat: &str, value: &str, typed: bool) -> FormInput {
    let names = subs_of(edit, cat).iter().map(String::as_str);
    suggest(names, value, typed, |_| None)
}

/// Чим знімок заступає номери рахунків і карток. Правила Mac шукають у справжній назві, де
/// цього знака немає, тож така частина не зловила б нічого.
const MASK: char = '•';

/// Частини назви, до яких її можна обрізати, і та з них, що ловить найбільше:
/// `matchGuess()` на Mac.
pub(crate) fn match_guess(titles: &[String], name: &str) -> String {
    let name = trimmed(name);
    if name.encode_utf16().count() < 3 {
        return String::new();
    }
    let separator = |c: char| c.is_whitespace() || "*/-_#:,.|".contains(c);
    let mut candidates: Vec<&str> = name
        .char_indices()
        .skip(1)
        .filter(|(_, c)| separator(*c))
        .filter_map(|(at, _)| name.get(..at))
        .collect();
    candidates.push(name);
    let (mut best, mut most) = ("", 1);
    for part in candidates {
        let part = trimmed(part);
        let length = part.encode_utf16().count();
        if length < 3 || part.contains(MASK) || !phone_core::like_fits(part) {
            continue;
        }
        let needle = part.to_lowercase();
        let hits = titles.iter().filter(|t| t.contains(&needle)).count();
        // Більше збігів краще; за рівної кількості — довший, він точніший.
        if hits > most || (hits == most && hits > 1 && length > best.encode_utf16().count()) {
            (best, most) = (part, hits);
        }
    }
    if most > 1 {
        best.to_string()
    } else {
        String::new()
    }
}

struct Composed {
    view: FormView,
    /// Команда, коли все набране годиться.
    change: Option<Change>,
    bases: Vec<(FormFieldId, String, bool)>,
}

struct Head {
    title: &'static str,
    sub: Option<Phrase>,
    send: &'static str,
    /// Що станеться, коли надіслати.
    info: Option<Phrase>,
}

fn head(title: &'static str, send: &'static str) -> Head {
    Head {
        title,
        sub: None,
        send,
        info: None,
    }
}

fn plain(text: impl Into<String>) -> Phrase {
    let text = text.into();
    Phrase {
        hidden: text.clone(),
        text,
    }
}

fn finish(sheet: Sheet, head: Head, change: Option<Change>) -> Composed {
    let change = change.filter(|_| sheet.ok());
    let refused = change.as_ref().and_then(|c| {
        let order = Order {
            id: [0; 16],
            change: c.clone(),
        };
        order.check().err()
    });
    let change = change.filter(|_| refused.is_none());
    let hint = if sheet.bad {
        Some(plain("Виправте поля з помилками"))
    } else if let Some(missing) = sheet.missing {
        Some(plain(missing))
    } else if let Some(refusal) = &refused {
        Some(plain(invalid_text(refusal)))
    } else if head.info.is_some() {
        head.info
    } else {
        change.is_none().then(|| plain("Змін поки немає"))
    };
    Composed {
        view: FormView {
            title: head.title.into(),
            sub: head.sub,
            fields: sheet.fields,
            hint,
            send: head.send.into(),
            ready: change.is_some(),
            typed: sheet.dirty,
        },
        change,
        bases: sheet.bases,
    }
}

const PERIODS: [(&str, Every); 6] = [
    ("week", Every::Week),
    ("2weeks", Every::TwoWeeks),
    ("month", Every::Month),
    ("quarter", Every::Quarter),
    ("half", Every::Half),
    ("year", Every::Year),
];

fn period_id(p: Every) -> &'static str {
    PERIODS.iter().find(|x| x.1 == p).map_or("month", |x| x.0)
}

/// Валюти підписок, які приймає Mac.
const SUB_CCY: [&str; 5] = ["UAH", "USD", "EUR", "PLN", "GBP"];

fn subscription(v: &View, edit: &Edit, own: Option<&Regular>, sheet: &mut Sheet) -> Option<Change> {
    use FormFieldId as F;
    let new = own.is_none();
    let masked = |field: &str| own.is_some_and(|r| r.masked.iter().any(|m| m == field));
    let name_base = own.map_or("", |r| r.name.as_str());
    let price = own.map(|r| match &r.orig {
        Some(o) => (Some(o.amount), o.ccy.as_str()),
        None => (r.amount, "UAH"),
    });
    let amount_base = price
        .and_then(|p| p.0)
        .map(number::show)
        .unwrap_or_default();
    let ccy_base = price.map_or("UAH", |p| p.1);
    let period_base = own.map_or("month", |r| period_id(r.period));
    let next_base = own.and_then(|r| r.next.as_deref()).unwrap_or("");
    let cat_base = own.map_or("Підписки", |r| r.cat.as_str());
    let note_base = own.and_then(|r| r.note.as_deref()).unwrap_or("");

    let name = sheet.value(F::Name, name_base);
    let name_set = !masked("name") && (new || sheet.changed(F::Name, name_base));
    let check = name_set
        .then(|| name_problem(&name, "Впишіть назву"))
        .flatten();
    sheet.push(
        F::Name,
        "Назва",
        name_base,
        masked("name"),
        FormInput::Text,
        check,
    );

    let ccy = sheet.value(F::Currency, ccy_base);
    let typed_amount = sheet.value(F::Amount, &amount_base);
    // «1 200,00» замість «1200» — те саме число.
    let amount_changed = sheet.changed(F::Amount, &amount_base)
        && (amount_base.is_empty() || number::parse(&typed_amount) != number::parse(&amount_base));
    let price_set = new || amount_changed || ccy != ccy_base;
    let value = amount(&typed_amount);
    let (value, check) = match value {
        Ok(v) => (Some(v), None),
        Err(p) => (None, price_set.then_some(p)),
    };
    sheet.push(
        F::Amount,
        "Сума",
        &amount_base,
        false,
        FormInput::Money {
            unit: symbol(&ccy).into(),
        },
        check,
    );
    let mut codes: Vec<&str> = SUB_CCY.to_vec();
    if !codes.contains(&ccy_base) {
        codes.push(ccy_base);
    }
    let options = codes
        .iter()
        .map(|c| option(c, c, *c == ccy, None))
        .collect();
    sheet.push(
        F::Currency,
        "Валюта",
        ccy_base,
        false,
        FormInput::Choice { options },
        None,
    );

    let period = sheet.value(F::Period, period_base);
    let options = PERIODS
        .iter()
        .map(|(id, p)| option(id, every(*p), *id == period, None))
        .collect();
    sheet.push(
        F::Period,
        "Період",
        period_base,
        false,
        FormInput::Choice { options },
        None,
    );

    let next = sheet.value(F::Day, next_base);
    let next_set = new || sheet.changed(F::Day, next_base);
    let check = next_set
        .then(|| day_problem(&next, true, v.today, "Виберіть дату наступного списання"))
        .flatten();
    sheet.push(
        F::Day,
        "Наступне списання",
        next_base,
        false,
        day_input(&next, true),
        check,
    );

    let cat = sheet.value(F::Category, cat_base);
    let cat_set = !masked("cat") && (new || sheet.changed(F::Category, cat_base));
    let check = cat_set
        .then(|| name_problem(&cat, "Виберіть категорію"))
        .flatten();
    let input = category_input(v, edit, &cat, sheet.changed(F::Category, cat_base));
    sheet.push(
        F::Category,
        "Категорія",
        cat_base,
        masked("cat"),
        input,
        check,
    );

    let note = sheet.value(F::Note, note_base);
    let note_set = !masked("note") && sheet.changed(F::Note, note_base);
    let check = note_set.then(|| note_problem(&note)).flatten();
    sheet.push(
        F::Note,
        "Примітка",
        note_base,
        masked("note"),
        FormInput::Text,
        check,
    );

    let price = match value.filter(|_| price_set) {
        Some(amount) => Some(Price { amount, ccy }),
        // Без суми нової ціни немає, а помилку вже показано біля поля.
        None if price_set => return None,
        None => None,
    };
    let draft = SubscriptionDraft {
        key: own.map(|r| r.key.clone()),
        mark: own.and_then(|r| r.mark.clone()),
        name: name_set.then(|| trimmed(&name).to_string()),
        price,
        period: (new || period != period_base)
            .then(|| PERIODS.iter().find(|x| x.0 == period).map(|x| x.1))
            .flatten(),
        next: next_set.then_some(next),
        cat: cat_set.then(|| trimmed(&cat).to_string()),
        note: (note_set && !(new && trimmed(&note).is_empty())).then(|| trimmed(&note).to_string()),
    };
    let nothing = draft.name.is_none()
        && draft.price.is_none()
        && draft.period.is_none()
        && draft.next.is_none()
        && draft.cat.is_none()
        && draft.note.is_none();
    (!nothing).then_some(Change::SubscriptionSave(draft))
}

fn category(
    l: &Ledger,
    v: &View,
    edit: &Edit,
    op: &Op,
    id: &str,
    sheet: &mut Sheet,
    head: &mut Head,
) -> Option<Change> {
    use FormFieldId as F;
    let known = edit.cats.iter().any(|c| c.name == op.cat);
    let cat_base = if known { op.cat.as_str() } else { "" };
    let cat = sheet.value(F::Category, cat_base);
    let cat_changed = sheet.changed(F::Category, cat_base);
    let check = name_problem(&cat, "Виберіть категорію");
    let input = category_input(v, edit, &cat, cat_changed);
    sheet.push(F::Category, "Категорія", cat_base, false, input, check);

    // Нова категорія — стара підкатегорія вже не її.
    let sub_base = op
        .sub
        .as_deref()
        .filter(|s| !cat_changed && *s != op.cat && subs_of(edit, cat_base).iter().any(|x| x == s))
        .unwrap_or("");
    let sub = sheet.value(F::Subcategory, sub_base);
    let sub_changed = sheet.changed(F::Subcategory, sub_base);
    let input = sub_input(edit, &cat, &sub, sub_changed);
    let check = optional_name(&sub);
    sheet.push(
        F::Subcategory,
        "Підкатегорія",
        sub_base,
        false,
        input,
        check,
    );

    let scope = sheet.value(F::Scope, "one");
    let like_scope = scope == "like";
    let options = choices(&[("one", "Лише ця"), ("like", "Усі схожі")], &scope);
    sheet.push(
        F::Scope,
        "Операції",
        "one",
        false,
        FormInput::Segments { options },
        None,
    );

    let mut like = None;
    if like_scope {
        let titles: Vec<String> = l.snap.ops.iter().map(|o| o.title.to_lowercase()).collect();
        let base = match_guess(&titles, &op.title);
        let typed = sheet.value(F::Like, &base);
        let part = trimmed(&typed).to_string();
        let needle = part.to_lowercase();
        let check = if part.chars().count() < 3 {
            problem("Щонайменше 3 знаки", "Впишіть частину назви")
        } else if part.contains(MASK) {
            problem(
                "Без «•»: на Mac назва повна, і з прихованим не збіжиться",
                "Виправте поля з помилками",
            )
        } else if !phone_core::like_fits(&part) {
            problem(
                "Цифр — не більше чотирьох і лише поруч зі словом",
                "Виправте поля з помилками",
            )
        } else if !op.title.to_lowercase().contains(&needle) {
            problem(
                "Ця операція під умову не підпадає",
                "Виправте поля з помилками",
            )
        } else {
            optional_name(&part)
        };
        if check.is_none() {
            let hits = titles.iter().filter(|t| t.contains(&needle)).count();
            let hits = u64::try_from(hits).unwrap_or(u64::MAX);
            let word = plural(hits, "операція", "операції", "операцій");
            head.info = Some(plain(format!(
                "Під правило зараз підпадає: {hits} {word}. Нові з такою назвою — теж"
            )));
            like = Some(part);
        }
        sheet.push(
            F::Like,
            "Назва містить",
            &base,
            false,
            FormInput::Text,
            check,
        );
    }

    if !(cat_changed || sub_changed || like_scope) {
        return None;
    }
    let sub = trimmed(&sub);
    Some(Change::OpCategory(OpCategory {
        op: id.into(),
        cat: trimmed(&cat).to_string(),
        sub: (!sub.is_empty()).then(|| sub.to_string()),
        like,
    }))
}

fn note(op: &Op, id: &str, sheet: &mut Sheet, head: &mut Head) -> Option<Change> {
    use FormFieldId as F;
    let memo = op.memo.as_deref().unwrap_or("");
    let base = if op.memo_masked { "" } else { memo };
    // Телефонна клавіатура й вставка дають різні розриви рядка, Mac — лише `\n`.
    let value = sheet.value(F::Note, base).replace("\r\n", "\n");
    let value = trimmed(&value.replace('\r', "\n")).to_string();
    let changed = value != trimmed(base);
    let probe = OpNote {
        op: id.into(),
        was: None,
        note: value.clone(),
    };
    let check = if !changed || passes(Change::OpNote(probe)) {
        None
    } else if value.encode_utf16().count() > MAX_MEMO {
        problem("Не довше 300 знаків", "Виправте поля з помилками")
    } else {
        problem(BAD_TEXT, "Виправте поля з помилками")
    };
    sheet.push(F::Note, "Примітка", base, false, FormInput::Lines, check);
    if op.memo_masked {
        head.info = Some(plain("Стару примітку приховано: нова її замінить"));
    }
    changed.then(|| {
        Change::OpNote(OpNote {
            op: id.into(),
            was: (!op.memo_masked).then(|| memo.to_string()),
            note: value,
        })
    })
}

/// Так Mac називає боржника, якого не назвали.
const NAMELESS: &str = "Без імені";

fn op_debt(
    snap: &Snapshot,
    edit: &Edit,
    at: u32,
    op: &Op,
    id: &str,
    sheet: &mut Sheet,
    head: &mut Head,
) -> Option<Change> {
    use FormFieldId as F;
    let base = debt_of(snap, at)
        .map(|(d, _)| d)
        .filter(|d| d.who != NAMELESS && !d.masked.iter().any(|m| m == "who"))
        .map_or("", |d| d.who.as_str());
    let who = sheet.value(F::Who, base);
    let changed = sheet.changed(F::Who, base);
    let marked = op.tag_key == Some(Tag::Debt);
    let check = changed.then(|| who_problem(&who, false)).flatten();
    let names = edit.who.iter().map(String::as_str);
    let input = suggest(names, &who, changed, |_| None);
    sheet.push(F::Who, "Хто винен", base, false, input, check);
    head.send = if marked {
        "Зберегти"
    } else {
        "Позначити"
    };
    (!marked || changed).then(|| {
        Change::OpTag(OpTag {
            op: id.into(),
            tag: Some(Tag::Debt),
            who: changed.then(|| trimmed(&who).to_string()),
        })
    })
}

fn new_debt(v: &View, edit: &Edit, sheet: &mut Sheet) -> Option<Change> {
    use FormFieldId as F;
    let who = sheet.value(F::Who, "");
    let names = edit.who.iter().map(String::as_str);
    let input = suggest(names, &who, sheet.changed(F::Who, ""), |_| None);
    let check = who_problem(&who, true);
    sheet.push(F::Who, "Хто винен", "", false, input, check);

    let value = amount(&sheet.value(F::Amount, ""));
    let (value, check) = match value {
        Ok(v) => (Some(v), None),
        Err(p) => (None, Some(p)),
    };
    let input = FormInput::Money {
        unit: symbol("UAH").into(),
    };
    sheet.push(F::Amount, "Сума", "", false, input, check);

    let today = iso(v.today);
    let date = sheet.value(F::Day, &today);
    let check = day_problem(&date, false, v.today, "Виберіть дату");
    sheet.push(
        F::Day,
        "Дата",
        &today,
        false,
        day_input(&date, false),
        check,
    );

    let note = sheet.value(F::Note, "");
    let check = note_problem(&note);
    sheet.push(F::Note, "Примітка", "", false, FormInput::Text, check);

    let note = trimmed(&note);
    Some(Change::DebtAdd(DebtAdd {
        who: trimmed(&who).to_string(),
        amount: value?,
        date,
        note: (!note.is_empty()).then(|| note.to_string()),
    }))
}

fn cash_ccy(code: &str) -> Option<Ccy> {
    match code {
        "UAH" => Some(Ccy::Uah),
        "USD" => Some(Ccy::Usd),
        "EUR" => Some(Ccy::Eur),
        _ => None,
    }
}

fn cash(l: &Ledger, v: &View, edit: &Edit, sheet: &mut Sheet, head: &mut Head) -> Option<Change> {
    use FormFieldId as F;
    let way = sheet.value(F::Way, "out");
    let options = choices(&[("out", "Витрата"), ("in", "Надходження")], &way);
    let input = FormInput::Segments { options };
    sheet.push(F::Way, "Напрямок", "out", false, input, None);

    let name = sheet.value(F::Name, "");
    let check = name_problem(&name, "Впишіть назву");
    sheet.push(F::Name, "Назва", "", false, FormInput::Text, check);

    // Курс є лише в тих валют, які Mac уміє перерахувати.
    let rates: Vec<(&str, f64)> = ["USD", "EUR"]
        .into_iter()
        .filter_map(|code| {
            let rate = l.snap.rates.iter().find(|r| r.ccy == code && usable(r.k))?;
            Some((code, rate.k))
        })
        .collect();
    let ccy = sheet.value(F::Currency, "UAH");
    let value = amount(&sheet.value(F::Amount, ""));
    let (value, check) = match value {
        Ok(v) => (Some(v), None),
        Err(p) => (None, Some(p)),
    };
    let input = FormInput::Money {
        unit: symbol(&ccy).into(),
    };
    sheet.push(F::Amount, "Сума", "", false, input, check);
    let options = std::iter::once("UAH")
        .chain(rates.iter().map(|r| r.0))
        .map(|c| option(c, c, c == ccy, None))
        .collect();
    let known = ccy == "UAH" || rates.iter().any(|r| r.0 == ccy);
    let check = (!known)
        .then(|| problem("Курсу цієї валюти зараз немає", "Виберіть валюту"))
        .flatten();
    let input = FormInput::Choice { options };
    sheet.push(F::Currency, "Валюта", "UAH", false, input, check);

    let today = iso(v.today);
    let date = sheet.value(F::Day, &today);
    let check = day_problem(&date, false, v.today, "Виберіть дату");
    sheet.push(
        F::Day,
        "Дата",
        &today,
        false,
        day_input(&date, false),
        check,
    );

    let cat = sheet.value(F::Category, "");
    let input = category_input(v, edit, &cat, sheet.changed(F::Category, ""));
    let check = optional_name(&cat);
    sheet.push(F::Category, "Категорія", "", false, input, check);
    let sub = sheet.value(F::Subcategory, "");
    let input = sub_input(edit, &cat, &sub, sheet.changed(F::Subcategory, ""));
    let check = optional_name(&sub);
    sheet.push(F::Subcategory, "Підкатегорія", "", false, input, check);

    if let (Some(value), Some(rate)) = (value, rates.iter().find(|r| r.0 == ccy)) {
        let uah = sum(value * rate.1, "UAH", Cents::Present, false, Tone::Plain);
        head.info = Some(phrase(|p| format!("≈{NBSP}{}", p(&uah))));
    }
    let (cat, sub) = (trimmed(&cat), trimmed(&sub));
    Some(Change::CashAdd(CashAdd {
        income: way == "in",
        name: trimmed(&name).to_string(),
        amount: value?,
        ccy: cash_ccy(&ccy)?,
        date,
        // Порожня на Mac — «Інше».
        cat: if cat.is_empty() { "Інше" } else { cat }.to_string(),
        sub: (!sub.is_empty()).then(|| sub.to_string()),
    }))
}

/// Підпис під назвою форми операції: яку саме правимо.
fn about(v: &View, op: &Op) -> Phrase {
    let value = v.money.exact(op.amount, Tone::Plain);
    let day = Date::parse(&op.date).map_or_else(String::new, |d| d.day_month(v.today));
    phrase(|p| format!("{} · {day} · {}", op.title, p(&value)))
}

/// `None` — звідси цього не змінити або того, що правлять, уже немає.
fn compose(l: &Ledger, kind: &FormKind, values: &[(u8, String)], now: i64) -> Option<Composed> {
    let snap = &l.snap;
    let edit = rights(snap)?;
    let v = l.view(l.not_before(now));
    let mut sheet = Sheet::new(values);
    let found = |id: &str| editable(snap, id).ok();
    let (head, change) = match kind {
        FormKind::NewSubscription => {
            let change = subscription(&v, edit, None, &mut sheet);
            (head("Нова підписка", "Додати"), change)
        }
        FormKind::Subscription { key } => {
            let own = snap
                .subs
                .iter()
                .find(|r| r.key == *key && r.mark.is_some())?;
            let change = subscription(&v, edit, Some(own), &mut sheet);
            let mut head = head("Змінити підписку", "Зберегти");
            head.sub = Some(plain(own.name.clone()));
            (head, change)
        }
        FormKind::OpCategory { op: id } => {
            let (_, op) = found(id)?;
            let mut head = head("Категорія операції", "Зберегти");
            head.sub = Some(about(&v, op));
            let change = category(l, &v, edit, op, id, &mut sheet, &mut head);
            (head, change)
        }
        FormKind::OpNote { op: id } => {
            let (_, op) = found(id)?;
            let mut head = head("Примітка", "Зберегти");
            head.sub = Some(about(&v, op));
            let change = note(op, id, &mut sheet, &mut head);
            (head, change)
        }
        FormKind::OpDebt { op: id } => {
            let (at, op) = found(id).filter(|(_, op)| is_expense(op))?;
            let mut head = head("Хто винен", "Позначити");
            head.sub = Some(about(&v, op));
            let change = op_debt(snap, edit, at, op, id, &mut sheet, &mut head);
            (head, change)
        }
        FormKind::NewDebt => {
            let change = new_debt(&v, edit, &mut sheet);
            (head("Новий борг", "Додати"), change)
        }
        FormKind::Cash => {
            let mut head = head("Нова операція", "Додати");
            let change = cash(l, &v, edit, &mut sheet, &mut head);
            (head, change)
        }
    };
    Some(finish(sheet, head, change))
}

/// Попередня команда звідси ще без відповіді: кнопка тоді зʼясовує її долю.
fn with_doubt(state: &State, kind: &FormKind, mut view: FormView) -> FormView {
    if state.unknown(&kind.slot()) {
        view.hint = Some(plain(
            "Попередню зміну Mac не підтвердив: спершу зʼясуємо, чи вона дійшла",
        ));
        view.ready = true;
    }
    view
}

/// Чи є такий варіант у переліку: інші значення вибору не приймаються.
fn offered(view: &FormView, id: FormFieldId, text: &str) -> bool {
    view.fields
        .iter()
        .find(|f| f.id == id)
        .is_some_and(|f| match &f.input {
            FormInput::Choice { options } | FormInput::Segments { options } => {
                options.iter().any(|o| o.id == text)
            }
            _ => true,
        })
}

#[uniffi::export]
impl Drafts {
    /// `None` — звідси цього не змінити або такої операції чи підписки вже немає.
    pub fn form(&self, ledger: Arc<Ledger>, kind: FormKind, now: i64) -> Option<FormView> {
        let state = self.state();
        let composed = compose(&ledger, &kind, &state.values(&kind), now)?;
        Some(with_doubt(&state, &kind, composed.view))
    }

    /// Набране в полі; для дати — ISO, для вибору — `FormOption.id`.
    pub fn set_form(
        &self,
        ledger: Arc<Ledger>,
        kind: FormKind,
        id: FormFieldId,
        text: String,
        now: i64,
    ) -> Option<FormView> {
        let mut state = self.state();
        let mut values = state.values(&kind);
        let composed = compose(&ledger, &kind, &values, now)?;
        let field = composed.bases.iter().find(|b| b.0 == id);
        let text = typed(text);
        if let Some((_, base, false)) = field {
            if offered(&composed.view, id, &text) {
                let code = id as u8;
                let was = values
                    .iter()
                    .find(|v| v.0 == code)
                    .map_or(base, |v| &v.1)
                    .clone();
                if was != text {
                    // Дослівний збіг із тим, що є, — повернення назад. Обрізати тут
                    // не можна: пробіл перед наступним словом зникав би під пальцем.
                    values.retain(|v| v.0 != code);
                    if *base != text {
                        values.push((code, text));
                    }
                    if id == FormFieldId::Category {
                        values.retain(|v| v.0 != FormFieldId::Subcategory as u8);
                    }
                    state.keep(&kind, values);
                }
            }
        }
        let composed = compose(&ledger, &kind, &state.values(&kind), now)?;
        Some(with_doubt(&state, &kind, composed.view))
    }

    /// Забути набране.
    pub fn drop_form(&self, ledger: Arc<Ledger>, kind: FormKind) {
        // Знімок тут поки не потрібен; лишений, щоб усі виклики форм були однакові.
        let _ = ledger;
        self.state().keep(&kind, Vec::new());
    }

    pub fn prepare_form(
        &self,
        ledger: Arc<Ledger>,
        kind: FormKind,
        now: i64,
    ) -> Result<Outgoing, DraftError> {
        quick::allowed(&ledger.snap)?;
        let slot = kind.slot();
        let (composed, doubt) = {
            let state = self.state();
            let composed = compose(&ledger, &kind, &state.values(&kind), now);
            let doubt = state.pending_at(&slot).filter(|p| p.doubt);
            (composed, doubt.map(|p| p.change.clone()))
        };
        // Невідома доля попередньої команди: її й повторимо, хай що тепер у формі.
        let (change, mark) = match composed {
            Some(Composed {
                change: Some(change),
                ..
            }) => (change, true),
            other => {
                let typed = other.as_ref().is_some_and(|c| c.view.typed);
                match doubt {
                    Some(change) => (change, !typed),
                    None => {
                        let why = match other {
                            Some(c) => c
                                .view
                                .hint
                                .map_or_else(|| "Змін поки немає".into(), |h| h.text),
                            None => kind.gone().into(),
                        };
                        return Err(refused(&why));
                    }
                }
            }
        };
        Order {
            id: [0; 16],
            change: change.clone(),
        }
        .check()
        .map_err(|r| refused(&invalid_text(&r)))?;
        let (form, target) = kind.key();
        let from = mark.then(|| (form, target.to_string()));
        self.outgoing_from(slot, change, None, Vec::new(), from, None)
    }
}

/// Коди полів і форм у файлі мусять бути різні й покриті переліком.
#[cfg(test)]
pub(crate) fn codes_are_distinct() -> bool {
    use std::collections::HashSet;
    use FormFieldId as F;
    let fields = [
        F::Way,
        F::Name,
        F::Amount,
        F::Currency,
        F::Period,
        F::Day,
        F::Category,
        F::Subcategory,
        F::Scope,
        F::Like,
        F::Note,
        F::Who,
    ];
    let codes: HashSet<u8> = fields.iter().map(|f| *f as u8).collect();
    codes.len() == usize::from(FIELDS) && codes.iter().all(|c| *c < FIELDS)
}
