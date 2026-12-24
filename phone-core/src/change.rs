//! Команда зміни з телефона й відповідь на неї: закритий перелік типів і межі
//! полів, спільні для обох боків.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::edit::{
    CashAdd, DebtAdd, DebtBack, FindAnswer, OpCategory, OpNote, OpRefund, OpTag, SubscriptionDraft,
};
use crate::snapshot::is_id;
use crate::Id;

/// Номери проєктів і рядків дає Mac, і вони короткі; межа лише від сміття.
const ID: usize = 64;
pub(crate) const NAME: usize = 120;
const KIND: usize = 60;
pub(crate) const NOTE: usize = 300;
/// Чи схоже це на курс євро до долара; чи він нинішній, звіряє Mac.
const EUR: std::ops::RangeInclusive<f64> = 0.2..=5.0;
const NO: usize = 40;
const PROFILE: usize = 120;
const LEGAL: usize = 200;
const REG: usize = 80;
const ADDR: usize = 300;
const AGR: usize = 200;
const AGR_DATE: usize = 40;

const RATE: f64 = 100_000.0;
const TAX: f64 = 100.0;
const USD: f64 = 10_000.0;
const DAYS: f64 = 3_650.0;
const IND: f64 = 10_000_000.0;

const ROWS: usize = 100;
const OPEN: usize = 50;

/// Пояснення відмови на дроті, байтів.
pub(crate) const MAX_WHY: usize = 200;

/// Усе, що телефон може попросити змінити. Чого тут нема, того Mac не зрозуміє.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    ProjectSave(ProjectDraft),
    ProjectStatus(StatusChange),
    InvoiceCreate(InvoiceDraft),
    InvoicePaid(PaidChange),
    InvoiceDoc {
        no: String,
    },
    SubscriptionRestore(Restore),
    SubscriptionOff(SwitchOff),
    SubscriptionFind(FindAnswer),
    SubscriptionSave(SubscriptionDraft),
    OpCategory(OpCategory),
    OpNote(OpNote),
    OpTag(OpTag),
    OpRefund(OpRefund),
    DebtAdd(DebtAdd),
    DebtBack(DebtBack),
    CashAdd(CashAdd),
    /// Видалити операцію, додану вручну. Банківську Mac відхиляє: вона повернулася б із виписки.
    OpDelete {
        op: String,
    },
    /// Оновити дані банку зараз. Нічого не міняє, тож скасовувати нема чого. Дужки — щоб
    /// у JSON лишився обʼєкт, як у решти.
    BankSync {},
    /// `of` — номер команди. Попередні значення тримає Mac, тож старих даних
    /// телефон не називає й підробити їх не може.
    Undo {
        of: String,
    },
}

/// Увесь кошторис однією командою: правки по рядку лишали б після обриву
/// половину. `None` у тексті — «без змін».
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectDraft {
    /// `None` — новий проєкт.
    pub id: Option<String>,
    /// Відбиток кошторису від Mac, з якого почали правити.
    pub mark: Option<String>,
    pub client: Option<String>,
    pub name: Option<String>,
    pub rate: f64,
    pub tax: f64,
    pub usd: f64,
    pub rows: Vec<RowDraft>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowDraft {
    pub id: Option<String>,
    pub task: Option<String>,
    pub kind: String,
    pub unit: Unit,
    pub rate: f64,
    pub days: f64,
    pub ot: f64,
    pub ind: f64,
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Unit {
    #[serde(rename = "d")]
    Days,
    #[serde(rename = "u")]
    Units,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Active,
    Done,
    Paid,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusChange {
    pub id: String,
    pub was: Status,
    pub to: Status,
    pub date: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Ccy {
    Usd,
    Eur,
    Uah,
}

/// Шість форматів вікна рахунку: акт чи ні, і мова. Підписи знає Mac.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    ActBoth,
    Both,
    ActEn,
    En,
    ActUa,
    Ua,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Prices {
    Net,
    WithTax,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvoiceDraft {
    pub project: String,
    pub mark: String,
    /// Неоплачені рахунки проєкту, які бачила людина.
    pub open: Vec<String>,
    pub replace: bool,
    pub no: String,
    pub date: String,
    /// Мої реквізити — лише за назвою: підмінений IBAN забрав би оплату.
    pub profile: String,
    pub cname: Option<String>,
    pub creg: Option<String>,
    pub caddr: Option<String>,
    pub agr: Option<String>,
    pub agrd: Option<String>,
    pub ccy: Ccy,
    /// Євро за долар, за яким телефон показав суму; лише для рахунку в євро. Без
    /// нього Mac порахував би за своїм, уже новішим, і сума вийшла б іншою.
    pub eur: Option<f64>,
    pub format: Format,
    pub prices: Prices,
}

/// Дата оплати чи `None` — «не оплачено».
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaidChange {
    pub no: String,
    pub was: Option<String>,
    pub to: Option<String>,
}

/// Повернути вимкнену чи зупинену підписку.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Restore {
    /// Відбиток ключа зі знімка.
    pub key: String,
    /// Чи бачила її людина серед вимкнених; інакше — серед зупинених.
    pub off: bool,
    /// Наступне списання; `None` — списання й так свіжі, питати було нічого.
    pub next: Option<String>,
}

/// Вимкнути свою підписку. На Mac це прапорець: правки й операції лишаються.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwitchOff {
    /// Відбиток ключа зі знімка.
    pub key: String,
    /// Чи бачила її людина активною; інакше — зупиненою.
    pub live: bool,
}

#[derive(Clone, PartialEq)]
pub struct Order {
    /// Випадковий номер команди: за ним Mac пізнає повтор.
    pub id: Id,
    pub change: Change,
}

/// Суми й номери, які записав Mac. Без `deny_unknown_fields`: новіший Mac
/// може додати поле.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub project: Option<String>,
    pub mark: Option<String>,
    pub usd: Option<f64>,
    pub taxed: Option<f64>,
    pub uah: Option<f64>,
    pub invoice: Option<String>,
    pub total: Option<f64>,
    pub ccy: Option<Ccy>,
    /// Скільки операцій отримали категорію.
    #[serde(default)]
    pub count: Option<u32>,
}

#[derive(PartialEq)]
pub enum Outcome {
    /// `doc` — файл рахунку з реквізитами, тому затирається.
    Done {
        receipt: Receipt,
        doc: Option<Zeroizing<Vec<u8>>>,
    },
    Refused(Refusal),
    Revoked,
    /// Зміни з телефона на Mac не дозволені.
    Off,
    /// Mac не дочекався власного вікна; повтор із тим самим номером безпечний.
    NoAnswer,
}

#[derive(Clone, PartialEq)]
pub enum Refusal {
    Changed,
    /// Новий вільний номер.
    NumberTaken(String),
    Missing,
    /// Назва поля, без значення.
    Invalid(String),
    NotSaved,
    NotReady,
}

impl Refusal {
    /// Чи пройде пояснення на дріт: те, що не пройшло б, обірвало б відповідь.
    pub fn check(&self) -> bool {
        let (_, why) = self.wire();
        why.len() <= MAX_WHY && !why.chars().any(forbidden)
    }

    pub(crate) fn wire(&self) -> (u8, &str) {
        match self {
            Refusal::Changed => (1, ""),
            Refusal::NumberTaken(no) => (2, no),
            Refusal::Missing => (3, ""),
            Refusal::Invalid(field) => (4, field),
            Refusal::NotSaved => (5, ""),
            Refusal::NotReady => (6, ""),
        }
    }

    pub(crate) fn from_wire(code: u8, why: String) -> Option<Refusal> {
        match (code, why.is_empty()) {
            (1, true) => Some(Refusal::Changed),
            (2, _) => Some(Refusal::NumberTaken(why)),
            (3, true) => Some(Refusal::Missing),
            (4, _) => Some(Refusal::Invalid(why)),
            (5, true) => Some(Refusal::NotSaved),
            (6, true) => Some(Refusal::NotReady),
            _ => None,
        }
    }
}

/// Керівні знаки, розриви рядка й знаки напрямку письма: ними підробляють вигляд
/// тексту.
pub(crate) fn forbidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

// Вручну: похідний `Debug` виніс би назви, суми й номери в журнал.
macro_rules! opaque {
    ($($name:ident)*) => {$(
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "(…)"))
            }
        }
    )*};
}
pub(crate) use opaque;

opaque!(ProjectDraft RowDraft StatusChange InvoiceDraft PaidChange Restore SwitchOff Receipt);

impl fmt::Debug for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Change::ProjectSave(_) => "ProjectSave",
            Change::ProjectStatus(_) => "ProjectStatus",
            Change::InvoiceCreate(_) => "InvoiceCreate",
            Change::InvoicePaid(_) => "InvoicePaid",
            Change::InvoiceDoc { .. } => "InvoiceDoc",
            Change::SubscriptionRestore(_) => "SubscriptionRestore",
            Change::SubscriptionOff(_) => "SubscriptionOff",
            Change::SubscriptionFind(_) => "SubscriptionFind",
            Change::SubscriptionSave(_) => "SubscriptionSave",
            Change::OpCategory(_) => "OpCategory",
            Change::OpNote(_) => "OpNote",
            Change::OpTag(_) => "OpTag",
            Change::OpRefund(_) => "OpRefund",
            Change::DebtAdd(_) => "DebtAdd",
            Change::DebtBack(_) => "DebtBack",
            Change::CashAdd(_) => "CashAdd",
            Change::OpDelete { .. } => "OpDelete",
            Change::BankSync {} => "BankSync",
            Change::Undo { .. } => "Undo",
        })
    }
}

impl fmt::Debug for Order {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Order({:?})", self.change)
    }
}

impl fmt::Debug for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Outcome::Done { doc, .. } => {
                let len = doc.as_ref().map_or(0, |d| d.len());
                write!(f, "Done(документ {len} байт)")
            }
            Outcome::Refused(r) => write!(f, "Refused({r:?})"),
            Outcome::Revoked => f.write_str("Revoked"),
            Outcome::Off => f.write_str("Off"),
            Outcome::NoAnswer => f.write_str("NoAnswer"),
        }
    }
}

impl fmt::Debug for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refusal::Changed => "Changed",
            Refusal::NumberTaken(_) => "NumberTaken(…)",
            Refusal::Missing => "Missing",
            Refusal::Invalid(_) => "Invalid(…)",
            Refusal::NotSaved => "NotSaved",
            Refusal::NotReady => "NotReady",
        })
    }
}

impl Order {
    /// Одна перевірка для обох боків. Відмова називає поле, але не значення.
    pub fn check(&self) -> Result<(), Refusal> {
        match &self.change {
            Change::ProjectSave(p) => p.check(),
            Change::ProjectStatus(s) => s.check(),
            Change::InvoiceCreate(i) => i.check(),
            Change::InvoicePaid(p) => p.check(),
            Change::InvoiceDoc { no } => filled("no", no, NO),
            Change::SubscriptionRestore(r) => r.check(),
            Change::SubscriptionOff(o) => hex("key", &o.key, 16),
            Change::SubscriptionFind(f) => f.check(),
            Change::SubscriptionSave(d) => d.check(),
            Change::OpCategory(c) => c.check(),
            Change::OpNote(n) => n.check(),
            Change::OpTag(t) => t.check(),
            Change::OpRefund(r) => r.check(),
            Change::DebtAdd(d) => d.check(),
            Change::DebtBack(d) => d.check(),
            Change::CashAdd(c) => c.check(),
            Change::OpDelete { op } => need(is_id(op), "op"),
            Change::BankSync {} => Ok(()),
            Change::Undo { of } => hex("of", of, 32),
        }
    }
}

pub(crate) fn need(ok: bool, field: &str) -> Result<(), Refusal> {
    if ok {
        Ok(())
    } else {
        Err(Refusal::Invalid(field.to_string()))
    }
}

pub(crate) fn text(field: &str, s: &str, max: usize) -> Result<(), Refusal> {
    // U+FEFF `trim` у JS зрізає, а в Rust — ні.
    let edge = |c: char| c.is_whitespace() || c == '\u{feff}';
    need(
        s.encode_utf16().count() <= max
            && !s.starts_with(edge)
            && !s.ends_with(edge)
            && !s.chars().any(forbidden),
        field,
    )
}

pub(crate) fn filled(field: &str, s: &str, max: usize) -> Result<(), Refusal> {
    need(!s.is_empty(), field)?;
    text(field, s, max)
}

/// Текст, який можна лишити «без змін», але не стерти.
fn kept(field: &str, s: Option<&str>, max: usize, new: bool) -> Result<(), Refusal> {
    match s {
        Some(s) => filled(field, s, max),
        None => need(!new, field),
    }
}

fn number(field: &str, v: f64, max: f64) -> Result<(), Refusal> {
    // NaN не входить у жоден проміжок.
    need((0.0..=max).contains(&v), field)
}

pub(crate) fn hex(field: &str, s: &str, len: usize) -> Result<(), Refusal> {
    // Лише малі літери: Mac порівнює номери як рядки.
    need(
        s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        field,
    )
}

/// `РРРР-ММ-ДД`, і такий день справді є.
pub(crate) fn date(field: &str, s: &str) -> Result<(), Refusal> {
    let real = || {
        let &[a, b, c, d, b'-', e, f, b'-', g, h] = s.as_bytes() else {
            return None;
        };
        let num = |digits: &[u8]| {
            digits.iter().try_fold(0u32, |n, x| {
                x.is_ascii_digit().then(|| n * 10 + u32::from(x - b'0'))
            })
        };
        let (year, month, day) = (num(&[a, b, c, d])?, num(&[e, f])?, num(&[g, h])?);
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let last = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return None,
        };
        (1..=last).contains(&day).then_some(())
    };
    need(real().is_some(), field)
}

impl ProjectDraft {
    fn check(&self) -> Result<(), Refusal> {
        let new = self.id.is_none();
        need(new == self.mark.is_none(), "mark")?;
        if let Some(id) = &self.id {
            filled("id", id, ID)?;
        }
        if let Some(mark) = &self.mark {
            hex("mark", mark, 16)?;
        }
        kept("client", self.client.as_deref(), NAME, new)?;
        kept("name", self.name.as_deref(), NAME, new)?;
        number("rate", self.rate, RATE)?;
        number("tax", self.tax, TAX)?;
        number("usd", self.usd, USD)?;
        // Спорожнити наявний кошторис можна лише на Mac.
        need(
            self.rows.len() <= ROWS && (new || !self.rows.is_empty()),
            "rows",
        )?;
        let mut seen = HashSet::new();
        for row in &self.rows {
            if let Some(id) = &row.id {
                filled("rows.id", id, ID)?;
                need(seen.insert(id), "rows.id")?;
            }
            row.check(new || row.id.is_none())?;
        }
        Ok(())
    }
}

impl RowDraft {
    fn check(&self, new: bool) -> Result<(), Refusal> {
        kept("rows.task", self.task.as_deref(), NAME, new)?;
        filled("rows.kind", &self.kind, KIND)?;
        if let Some(note) = &self.note {
            text("rows.note", note, NOTE)?;
        }
        number("rows.rate", self.rate, RATE)?;
        number("rows.days", self.days, DAYS)?;
        number("rows.ot", self.ot, DAYS)?;
        need(self.unit == Unit::Days || self.ot == 0.0, "rows.ot")?;
        // Від'ємні окремі витрати — так на Mac пишуть знижку.
        need((-IND..=IND).contains(&self.ind), "rows.ind")
    }
}

impl StatusChange {
    fn check(&self) -> Result<(), Refusal> {
        filled("id", &self.id, ID)?;
        need(self.was != self.to, "to")?;
        need(self.date.is_some() == (self.to == Status::Paid), "date")?;
        self.date.as_deref().map_or(Ok(()), |d| date("date", d))
    }
}

impl InvoiceDraft {
    fn check(&self) -> Result<(), Refusal> {
        filled("project", &self.project, ID)?;
        hex("mark", &self.mark, 16)?;
        need(self.open.len() <= OPEN, "open")?;
        for no in &self.open {
            filled("open", no, NO)?;
        }
        filled("no", &self.no, NO)?;
        date("date", &self.date)?;
        filled("profile", &self.profile, PROFILE)?;
        kept("cname", self.cname.as_deref(), LEGAL, false)?;
        for (field, value, max) in [
            ("creg", &self.creg, REG),
            ("caddr", &self.caddr, ADDR),
            ("agr", &self.agr, AGR),
            ("agrd", &self.agrd, AGR_DATE),
        ] {
            if let Some(value) = value {
                text(field, value, max)?;
            }
        }
        need(
            match self.eur {
                Some(rate) => self.ccy == Ccy::Eur && EUR.contains(&rate),
                None => self.ccy != Ccy::Eur,
            },
            "eur",
        )
    }
}

impl Restore {
    fn check(&self) -> Result<(), Refusal> {
        hex("key", &self.key, 16)?;
        // Зупинена зупинилась саме тому, що свіжих списань немає.
        need(self.off || self.next.is_some(), "next")?;
        self.next.as_deref().map_or(Ok(()), |d| date("next", d))
    }
}

impl PaidChange {
    fn check(&self) -> Result<(), Refusal> {
        filled("no", &self.no, NO)?;
        self.was.as_deref().map_or(Ok(()), |d| date("was", d))?;
        self.to.as_deref().map_or(Ok(()), |d| date("to", d))?;
        need(self.was != self.to, "to")
    }
}
