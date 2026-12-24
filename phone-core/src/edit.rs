//! Зміни підписок, операцій, боргів і готівки: команди з телефона, їхні межі та
//! те, що знімок каже про самі правки.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::change::{date, filled, forbidden, hex, need, opaque, text, Ccy, Refusal, NAME, NOTE};
use crate::snapshot::{is_ccy, is_id, Every};

/// Примітка операції. Довшу, набрану на Mac, маска обрізає: телефон її не показує в полі
/// й не звіряє, а нова замінює її цілком.
pub const MAX_MEMO: usize = 300;
/// Як на Mac: довше імʼя він обрізав би.
pub const MAX_WHO: usize = 40;
/// Найбільша сума: далі `f64` губить копійки, а такої готівки не буває.
const SUM: f64 = 1_000_000_000.0;

/// Мітка витрати: ключі `TAGS` на Mac.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tag {
    Debt,
    Rent,
    Family,
    Gift,
}

/// Відповідь на «схоже на підписку».
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindAnswer {
    /// Відбиток ключа зі знімка.
    pub key: String,
    /// «Це підписка»; інакше — «Ні», і більше її не пропонувати.
    pub mine: bool,
}

/// Сума одного списання у валюті підписки.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    pub amount: f64,
    pub ccy: String,
}

/// Нова підписка чи правка своєї. `None` — «без змін»: незмінене Mac не чіпає,
/// інакше знайдена підписка застигла б на сьогоднішній сумі й даті.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubscriptionDraft {
    /// Відбиток ключа зі знімка; `None` — нова.
    pub key: Option<String>,
    /// Відбиток вмісту, з якого почали правити.
    pub mark: Option<String>,
    pub name: Option<String>,
    pub price: Option<Price>,
    pub period: Option<Every>,
    /// Наступне списання.
    pub next: Option<String>,
    pub cat: Option<String>,
    /// Порожня — стерти.
    pub note: Option<String>,
}

/// Категорія операції чи всіх схожих.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpCategory {
    /// Номер операції зі знімка.
    pub op: String,
    pub cat: String,
    /// `None` — така сама, як категорія.
    pub sub: Option<String>,
    /// Частина назви: правило для всіх, чия назва її містить, і для майбутніх.
    /// `None` — лише ця операція.
    pub like: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpNote {
    pub op: String,
    /// Яку примітку бачила людина (порожня — жодної); `None` — її сховала маска.
    pub was: Option<String>,
    /// Порожня — стерти.
    pub note: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpTag {
    pub op: String,
    /// `None` — зняти мітку.
    pub tag: Option<Tag>,
    /// Хто винен; лише з міткою «борг». `None` — «без змін».
    pub who: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpRefund {
    pub op: String,
    /// «Це повернення»; інакше — «це не повернення».
    pub refund: bool,
    /// Покупка, за яку повернули; `None` — її немає в даних.
    pub of: Option<String>,
}

/// Борг без операції: позичили готівкою. Гривня, як у формі на Mac.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DebtAdd {
    pub who: String,
    pub amount: f64,
    pub date: String,
    pub note: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DebtBack {
    /// Відбиток боргу зі знімка.
    pub key: String,
    /// Повернуто; інакше — знову винні.
    pub back: bool,
}

/// Операція, про яку банк не знає.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CashAdd {
    pub income: bool,
    pub name: String,
    pub amount: f64,
    pub ccy: Ccy,
    pub date: String,
    pub cat: String,
    pub sub: Option<String>,
}

opaque!(FindAnswer Price SubscriptionDraft OpCategory OpNote OpTag OpRefund DebtAdd DebtBack CashAdd);

fn sum(field: &str, v: f64) -> Result<(), Refusal> {
    // NaN не входить у жоден проміжок.
    need(v > 0.0 && (0.0..=SUM).contains(&v), field)
}

/// Номер операції: той самий вигляд, що дозволяє знімок.
fn op(field: &str, id: &str) -> Result<(), Refusal> {
    need(is_id(id), field)
}

fn some<T>(v: Option<&T>, check: impl FnOnce(&T) -> Result<(), Refusal>) -> Result<(), Refusal> {
    v.map_or(Ok(()), check)
}

/// Текст на кілька рядків: як `text`, але розрив рядка дозволено.
fn lines(field: &str, s: &str, max: usize) -> Result<(), Refusal> {
    let edge = |c: char| c.is_whitespace() || c == '\u{feff}';
    need(
        s.encode_utf16().count() <= max
            && !s.starts_with(edge)
            && !s.ends_with(edge)
            && !s.chars().any(|c| c != '\n' && forbidden(c)),
        field,
    )
}

impl FindAnswer {
    pub(crate) fn check(&self) -> Result<(), Refusal> {
        hex("key", &self.key, 16)
    }
}

impl SubscriptionDraft {
    pub(crate) fn check(&self) -> Result<(), Refusal> {
        let new = self.key.is_none();
        need(new == self.mark.is_none(), "mark")?;
        some(self.key.as_ref(), |k| hex("key", k, 16))?;
        some(self.mark.as_ref(), |m| hex("mark", m, 16))?;
        for (field, there) in [
            ("name", self.name.is_some()),
            ("price", self.price.is_some()),
            ("period", self.period.is_some()),
            ("next", self.next.is_some()),
            ("cat", self.cat.is_some()),
        ] {
            need(!new || there, field)?;
        }
        some(self.name.as_ref(), |s| filled("name", s, NAME))?;
        some(self.price.as_ref(), |p| {
            sum("price", p.amount)?;
            need(is_ccy(&p.ccy), "ccy")
        })?;
        some(self.next.as_ref(), |d| date("next", d))?;
        some(self.cat.as_ref(), |s| filled("cat", s, NAME))?;
        some(self.note.as_ref(), |s| text("note", s, NOTE))?;
        // Правка, що нічого не міняє, — помилка телефона, а не зміна.
        need(
            self.name.is_some()
                || self.price.is_some()
                || self.period.is_some()
                || self.next.is_some()
                || self.cat.is_some()
                || self.note.is_some(),
            "name",
        )
    }
}

/// Чи годиться частина назви в умову правила. Mac шукає її в повній назві, а телефон бачить
/// номери заступленими «•»: «підійшло» на кожну спробу видавало б сховане цифра за цифрою.
/// Тому цифр мало й лише поруч зі словом.
pub fn like_fits(part: &str) -> bool {
    let digits = part.chars().filter(char::is_ascii_digit).count();
    digits == 0 || (digits <= 4 && part.chars().filter(|c| c.is_alphabetic()).count() >= 3)
}

impl OpCategory {
    pub(crate) fn check(&self) -> Result<(), Refusal> {
        op("op", &self.op)?;
        filled("cat", &self.cat, NAME)?;
        some(self.sub.as_ref(), |s| filled("sub", s, NAME))?;
        some(self.like.as_ref(), |s| {
            // Одна-дві літери зачепили б пів журналу.
            need(s.chars().count() >= 3 && like_fits(s), "like")?;
            filled("like", s, NAME)
        })
    }
}

impl OpNote {
    pub(crate) fn check(&self) -> Result<(), Refusal> {
        op("op", &self.op)?;
        // Стара примітка — для порівняння: пробілів по краях у ній не перевіряємо.
        some(self.was.as_ref(), |s| {
            need(s.encode_utf16().count() <= MAX_MEMO, "was")
        })?;
        lines("note", &self.note, MAX_MEMO)?;
        need(self.was.as_deref() != Some(&*self.note), "note")
    }
}

impl OpTag {
    pub(crate) fn check(&self) -> Result<(), Refusal> {
        op("op", &self.op)?;
        need(self.who.is_none() || self.tag == Some(Tag::Debt), "who")?;
        some(self.who.as_ref(), |s| text("who", s, MAX_WHO))
    }
}

impl OpRefund {
    pub(crate) fn check(&self) -> Result<(), Refusal> {
        op("op", &self.op)?;
        need(self.refund || self.of.is_none(), "of")?;
        some(self.of.as_ref(), |id| {
            op("of", id)?;
            need(*id != self.op, "of")
        })
    }
}

impl DebtAdd {
    pub(crate) fn check(&self) -> Result<(), Refusal> {
        filled("who", &self.who, MAX_WHO)?;
        sum("amount", self.amount)?;
        date("date", &self.date)?;
        some(self.note.as_ref(), |s| filled("note", s, NOTE))
    }
}

impl DebtBack {
    pub(crate) fn check(&self) -> Result<(), Refusal> {
        hex("key", &self.key, 16)
    }
}

impl CashAdd {
    pub(crate) fn check(&self) -> Result<(), Refusal> {
        filled("name", &self.name, NAME)?;
        sum("amount", self.amount)?;
        date("date", &self.date)?;
        filled("cat", &self.cat, NAME)?;
        some(self.sub.as_ref(), |s| filled("sub", s, NAME))
    }
}

/// Що Mac каже телефонові про правки операцій, боргів і підписок. Немає — старий
/// Mac: таких команд він не зрозуміє.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Edit {
    /// Категорії, що вже трапляються. Змінених маскою тут немає: телефон повертає
    /// назву дослівно, і зірочки стали б новою категорією.
    pub cats: Vec<EditCat>,
    pub tags: Vec<EditTag>,
    /// Категорії, де витраті пасує будь-яка мітка; решті — лише «борг».
    pub tag_cats: Vec<String>,
    /// Імена боржників для підказки; змінених маскою немає.
    pub who: Vec<String>,
    pub bank: Bank,
    /// Чи вміє Mac видаляти додані вручну операції; старіший цього поля не шле.
    #[serde(default)]
    pub delete: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct EditCat {
    pub name: String,
    pub subs: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct EditTag {
    pub key: Tag,
    pub name: String,
}

/// Чи може Mac оновити дані банку просто зараз.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Bank {
    /// Банк не підключено.
    Off,
    Idle,
    /// Уже оновлює.
    Busy,
}

opaque!(Edit EditCat EditTag);

/// Більше категорій чи імен — ознака помилки; `phoneEdit()` обрізає до них сам.
const MAX_CATS: usize = 500;

/// Повертає шлях поля.
pub(crate) fn check_edit(e: &Edit) -> Result<(), String> {
    let need = |ok: bool, path: &str| if ok { Ok(()) } else { Err(path.to_string()) };
    need(e.cats.len() <= MAX_CATS, "edit.cats")?;
    need(
        e.cats.iter().all(|c| c.subs.len() <= MAX_CATS),
        "edit.cats.subs",
    )?;
    need(e.tags.len() <= 20, "edit.tags")?;
    need(e.tag_cats.len() <= MAX_CATS, "edit.tag_cats")?;
    need(e.who.len() <= MAX_CATS, "edit.who")
}
