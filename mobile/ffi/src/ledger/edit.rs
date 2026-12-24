//! Що з операцією й боргом можна зробити з телефона. Ті самі правила, що в
//! кнопках на Mac: тут лише вирішується, які з них показати.

use phone_core::{Bank, Debt, Edit, Op, OpKind, Snapshot, Tag};

use super::{debts, Ledger, View};
use crate::money::{Sum, Tone};
use crate::when::Date;

/// Мітка витрати.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OpTagKind {
    Debt,
    Rent,
    Family,
    Gift,
}

impl OpTagKind {
    pub(crate) fn of(t: Tag) -> Self {
        match t {
            Tag::Debt => Self::Debt,
            Tag::Rent => Self::Rent,
            Tag::Family => Self::Family,
            Tag::Gift => Self::Gift,
        }
    }

    pub(crate) fn wire(self) -> Tag {
        match self {
            Self::Debt => Tag::Debt,
            Self::Rent => Tag::Rent,
            Self::Family => Tag::Family,
            Self::Gift => Tag::Gift,
        }
    }
}

#[derive(uniffi::Record)]
pub struct TagChoice {
    pub kind: OpTagKind,
    pub name: String,
    pub on: bool,
}

#[derive(uniffi::Record)]
pub struct OpDebtView {
    pub key: String,
    pub who: String,
    pub back: bool,
}

#[derive(uniffi::Record)]
pub struct OpEdit {
    /// Ним операцію називають у всіх діях: місце у знімку з новими даними зсувається.
    pub id: String,
    /// Напис кнопки примітки.
    pub note: String,
    pub tags: Vec<TagChoice>,
    pub debt: Option<OpDebtView>,
    /// Лише для надходжень: чи вже повернення.
    pub refund: Option<bool>,
    /// Що буде після видалення; `None` — кнопки немає: операція з банку або Mac такого не вміє.
    pub delete: Option<String>,
}

#[derive(uniffi::Record)]
pub struct RefundPick {
    pub op: String,
    pub title: String,
    pub sub: String,
    pub sum: Sum,
}

#[derive(uniffi::Record)]
pub struct DebtCard {
    pub title: String,
    pub sub: Option<String>,
    pub who: String,
    pub sum: Sum,
    pub back: bool,
    /// Чи можна позначити звідси.
    pub can: bool,
    /// Номер операції, з якої борг.
    pub op: Option<String>,
}

#[derive(uniffi::Record)]
pub struct BankView {
    pub busy: bool,
    pub text: String,
}

pub(crate) const GONE_OP: &str = "Такої операції вже немає";
pub(crate) const MAC_ONLY: &str = "Цю операцію можна змінити лише на Mac";

/// Зміни дозволені й Mac їх уміє.
pub(crate) fn rights(snap: &Snapshot) -> Option<&Edit> {
    snap.edit.as_ref().filter(|_| snap.can_change)
}

/// Операція, яку можна правити: є, і подробиці її телефон має. Без них легко
/// затерти те, чого він не бачить.
pub(crate) fn editable<'a>(snap: &'a Snapshot, id: &str) -> Result<(u32, &'a Op), &'static str> {
    let (at, op) = lookup(snap, id).ok_or(GONE_OP)?;
    let stripped = snap
        .detail_from
        .as_deref()
        .is_some_and(|from| op.date.as_str() < from);
    if stripped {
        return Err(MAC_ONLY);
    }
    Ok((at, op))
}

pub(crate) fn lookup<'a>(snap: &'a Snapshot, id: &str) -> Option<(u32, &'a Op)> {
    (0u32..)
        .zip(&snap.ops)
        .find(|(_, op)| op.id.as_deref() == Some(id))
}

/// Витрата й надходження — за знаком, як `dir` на Mac.
pub(crate) fn is_expense(op: &Op) -> bool {
    op.amount < 0.0
}

pub(crate) fn is_income(op: &Op) -> bool {
    op.amount > 0.0
}

/// Правило `tagChips()`: переказам і готівці всі мітки, іншій витраті лише «борг».
pub(crate) fn allowed_tags<'a>(edit: &'a Edit, op: &Op) -> Vec<(Tag, &'a str)> {
    if !is_expense(op) {
        return Vec::new();
    }
    let all = edit.tag_cats.contains(&op.cat);
    edit.tags
        .iter()
        .filter(|t| all || t.key == Tag::Debt)
        .map(|t| (t.key, t.name.as_str()))
        .collect()
}

/// Банківську прибирати марно: вона повернулася б із виписки.
pub(crate) fn deletable(edit: &Edit, op: &Op) -> bool {
    edit.delete && op.manual
}

/// Борг за операцією на місці `at`; `true` — уже повернутий.
pub(crate) fn debt_of(snap: &Snapshot, at: u32) -> Option<(&Debt, bool)> {
    let open = snap.debts.iter().map(|d| (d, false));
    let back = snap.debts_back.iter().map(|d| (d, true));
    open.chain(back).find(|(d, _)| d.op == Some(at))
}

/// Борг за відбитком; `true` — уже повернутий.
pub(crate) fn debt_by<'a>(snap: &'a Snapshot, key: &str) -> Option<(&'a Debt, bool)> {
    let open = snap.debts.iter().map(|d| (d, false));
    let back = snap.debts_back.iter().map(|d| (d, true));
    open.chain(back)
        .find(|(d, _)| d.key.as_deref() == Some(key))
}

pub(crate) fn op_edit(l: &Ledger, at: u32, op: &Op) -> Option<OpEdit> {
    let edit = rights(&l.snap)?;
    let id = op.id.clone()?;
    editable(&l.snap, &id).ok()?;
    let debt = debt_of(&l.snap, at);
    let has_note = op.memo_masked || op.memo.as_ref().is_some_and(|m| !m.is_empty());
    Some(OpEdit {
        id,
        note: if has_note {
            "Змінити примітку".into()
        } else {
            "Додати примітку".into()
        },
        tags: allowed_tags(edit, op)
            .into_iter()
            .map(|(tag, name)| TagChoice {
                kind: OpTagKind::of(tag),
                name: name.into(),
                on: op.tag_key == Some(tag),
            })
            .collect(),
        delete: deletable(edit, op).then(|| {
            let and_debt = if debt.is_some() {
                " Разом із нею зникне й борг."
            } else {
                ""
            };
            let refund = if op.refunded_by.is_some() {
                " Повернення за неї й далі зменшуватиме витрати."
            } else {
                ""
            };
            format!(
                "Вона зникне і на Mac.{and_debt}{refund} Одразу після цього видалення можна скасувати."
            )
        }),
        debt: debt.and_then(|(d, back)| {
            Some(OpDebtView {
                key: d.key.clone()?,
                who: d.who.clone(),
                back,
            })
        }),
        refund: is_income(op).then_some(op.refund || op.kind == OpKind::Refund),
    })
}

/// Сума в тій валюті, якою власник її бачить у самій операції: для «та сама
/// сума у валюті».
fn foreign(op: &Op) -> (&str, f64) {
    op.in_op
        .as_ref()
        .map(|m| (m.ccy.as_str(), m.amount.abs()))
        .or_else(|| op.orig.as_ref().map(|o| (o.ccy.as_str(), o.amount.abs())))
        .unwrap_or(("UAH", op.amount.abs()))
}

const HALF_YEAR: i64 = 180;

/// Покупки, за які могло бути це повернення: правила `markRefund()`.
fn picks(v: &View, snap: &Snapshot, back: &Op) -> Vec<RefundPick> {
    let Some(day) = Date::parse(&back.date) else {
        return Vec::new();
    };
    let when = |op: &Op| (op.date.clone(), op.time.clone().unwrap_or_default());
    let (currency, amount) = foreign(back);
    let mut near: Vec<(bool, f64, &Op, Date)> = snap
        .ops
        .iter()
        .filter(|x| is_expense(x) && x.id.is_some() && when(x) <= when(back))
        .filter_map(|x| {
            let date = Date::parse(&x.date)?;
            (day.days() - date.days() < HALF_YEAR).then_some(())?;
            let (ccy, value) = foreign(x);
            let same = ccy == currency && (value - amount).abs() <= 0.02 && !x.manual;
            let far = (x.amount.abs() - back.amount).abs() / back.amount.max(1.0);
            Some((same, far, x, date))
        })
        .collect();
    near.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
    near.into_iter()
        .take(12)
        .filter_map(|(same, _, x, date)| {
            let mut sub = date.day_month(v.today);
            if same {
                sub.push_str(" · та сама сума у валюті");
            }
            Some(RefundPick {
                op: x.id.clone()?,
                title: x.title.clone(),
                sub,
                sum: v.money.exact(x.amount, Tone::Plain),
            })
        })
        .collect()
}

#[uniffi::export]
impl Ledger {
    /// Чи можна міняти операції, борги й підписки з телефона.
    pub fn can_edit(&self) -> bool {
        rights(&self.snap).is_some()
    }

    /// Місце операції в цьому знімку: щоб відкрити її картку після оновлення.
    pub fn find_op(&self, id: String) -> Option<u32> {
        lookup(&self.snap, &id).map(|(at, _)| at)
    }

    pub fn refund_picks(&self, op: String, now: i64) -> Vec<RefundPick> {
        let v = self.view(self.not_before(now));
        match editable(&self.snap, &op) {
            Ok((_, back)) if rights(&self.snap).is_some() && is_income(back) => {
                picks(&v, &self.snap, back)
            }
            _ => Vec::new(),
        }
    }

    pub fn debt_card(&self, key: String, now: i64) -> Option<DebtCard> {
        let v = self.view(self.not_before(now));
        let (d, back) = debt_by(&self.snap, &key)?;
        let row = debts::row(&v, d, false);
        let op =
            d.op.and_then(|at| usize::try_from(at).ok())
                .and_then(|at| self.snap.ops.get(at))
                .and_then(|op| op.id.clone());
        Some(DebtCard {
            title: row.title,
            sub: row.sub,
            who: d.who.clone(),
            sum: row.sum,
            back,
            can: rights(&self.snap).is_some(),
            op,
        })
    }

    /// `None` — кнопки оновлення банку немає.
    pub fn bank(&self) -> Option<BankView> {
        let busy = match rights(&self.snap)?.bank {
            Bank::Off => return None,
            Bank::Idle => false,
            Bank::Busy => true,
        };
        Some(BankView {
            busy,
            text: if busy {
                "Mac оновлює банк…".into()
            } else {
                "Mac одразу запитає банк про нові операції".into()
            },
        })
    }
}
