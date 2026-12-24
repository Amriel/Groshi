//! Картка операції: ті самі рядки, що `detailCard()` на Mac.

use phone_core::{Op, OpKind};

use super::edit::{op_edit, OpEdit};
use super::{subs, Ledger, View};
use crate::money::{sum, symbol, Cents, Sum, Tone, NBSP};
use crate::when::{plural, Date};

#[derive(uniffi::Record)]
pub struct OpCard {
    /// Мерчант: ним же відбирають «усі операції» у `OpsQuery`.
    pub title: String,
    pub amount: Sum,
    /// Та сама сума в другій валюті.
    pub alt: Option<Sum>,
    pub cat: String,
    pub slot: u8,
    pub rows: Vec<CardRow>,
    /// «Усі 5 операцій «Назва»».
    pub same: String,
    /// Дії з операцією; `None` — звідси її не змінити.
    pub edit: Option<OpEdit>,
}

#[derive(uniffi::Record)]
pub struct CardRow {
    pub label: String,
    pub text: String,
    pub hidden: String,
    pub spoken: String,
    /// Місце операції у знімку, куди веде рядок.
    pub link: Option<u32>,
}

pub(super) fn row(label: &str, text: impl Into<String>) -> CardRow {
    let text = text.into();
    CardRow {
        label: label.into(),
        hidden: text.clone(),
        spoken: text.clone(),
        text,
        link: None,
    }
}

/// Рядок із сумою всередині: чотири форми з одного шаблону.
pub(super) fn money_row(label: &str, before: &str, value: &Sum, after: &str) -> CardRow {
    let join = |s: &str| format!("{before}{s}{after}");
    CardRow {
        label: label.into(),
        text: join(&value.text),
        hidden: join(&value.hidden),
        spoken: join(&value.spoken),
        link: None,
    }
}

fn day(op: &Op) -> String {
    Date::parse(&op.date).map_or_else(|| op.date.clone(), Date::full)
}

fn find<'a>(l: &'a Ledger, id: Option<&str>) -> Option<(u32, &'a Op)> {
    let id = id?;
    let (i, op) = l
        .snap
        .ops
        .iter()
        .enumerate()
        .find(|(_, op)| op.id.as_deref() == Some(id))?;
    Some((u32::try_from(i).ok()?, op))
}

fn linked(mut row: CardRow, to: u32) -> CardRow {
    row.link = Some(to);
    row
}

fn rows(l: &Ledger, v: &View, id: u32, op: &Op) -> Vec<CardRow> {
    let mut out = Vec::new();
    let time = op
        .time
        .as_ref()
        .map_or_else(String::new, |t| format!(", {t}"));
    out.push(row("Дата і час", format!("{}{time}", day(op))));
    if let Some(r) = subs::of_op(l, id) {
        out.push(subs::op_row(v, r));
    }
    for (label, text) in [
        ("Нотатка", &op.note),
        ("Коментар", &op.comment),
        ("Контрагент", &op.counter),
        ("Підкатегорія", &op.sub),
    ] {
        if let Some(text) = text {
            out.push(row(label, text.as_str()));
        }
    }
    if let Some(code) = op.mcc {
        let name = l
            .snap
            .mccs
            .iter()
            .find(|m| m.code == code)
            .map_or("невідомий код", |m| m.name.as_str());
        out.push(row("MCC", format!("{code} — {name}")));
    }
    if !op.account.is_empty() {
        out.push(row("Рахунок", op.account.as_str()));
    }

    // Валюта рахунку: без `orig` він гривневий.
    let own = op.orig.as_ref().map_or("UAH", |o| o.ccy.as_str());
    let in_own = |value: f64, signed: bool| sum(value, own, Cents::Always, signed, Tone::Plain);
    if let Some(orig) = &op.orig {
        let label = if op.amount > 0.0 {
            "Зараховано на рахунок"
        } else {
            "Списано з рахунку"
        };
        out.push(money_row(label, "", &in_own(orig.amount, true), ""));
    }
    if let Some(rate) = op.rate {
        let uah = sum(rate, "UAH", Cents::Always, false, Tone::Plain);
        let one = if own == "UAH" {
            String::new()
        } else {
            format!("1{NBSP}{} = ", symbol(own))
        };
        out.push(row("Курс", format!("{one}{}", uah.text)));
    }
    if let Some(m) = &op.in_op {
        let value = sum(m.amount, &m.ccy, Cents::Always, true, Tone::Plain);
        out.push(money_row("У валюті операції", "", &value, ""));
    }
    if let Some(value) = op.cashback {
        out.push(money_row("Кешбек", "", &in_own(value, true), ""));
    }
    if let Some(value) = op.commission {
        out.push(money_row("Комісія", "", &in_own(value, false), ""));
    }
    if let Some(value) = op.balance {
        out.push(money_row("Баланс після", "", &in_own(value, false), ""));
    }
    if op.hold {
        out.push(row("Статус", "холд — сума ще може змінитися"));
    }

    // Посилання без пари у знімку не показуємо: вести нікуди.
    if let Some((i, source)) = find(l, op.refund_of.as_deref()) {
        let before = format!("за покупку {} на ", day(source));
        let value = v.money.cents(source.amount.abs());
        out.push(linked(money_row("Це повернення", &before, &value, ""), i));
    }
    if let Some((i, back)) = find(l, op.refunded_by.as_deref()) {
        let part = if (back.amount.abs() - op.amount.abs()).abs() < 0.02 {
            "повністю"
        } else {
            "частково"
        };
        let after = format!(" · {} · {part}", day(back));
        let value = v.money.cents(back.amount.abs());
        out.push(linked(money_row("Повернено", "", &value, &after), i));
    }
    if let Some((i, other)) = find(l, op.pair.as_deref()) {
        let way = if other.amount > 0.0 {
            "зарахування на"
        } else {
            "списання з"
        };
        let account = if other.account.is_empty() {
            "інший рахунок"
        } else {
            &other.account
        };
        let text = format!("{way} «{account}» {}", day(other));
        out.push(linked(row("Парна операція", text), i));
    }
    if let Some(memo) = &op.memo {
        out.push(row("Ваша примітка", memo.as_str()));
    }
    if let Some(tag) = &op.tag {
        out.push(row("Позначка", tag.as_str()));
    }
    if op.manual {
        out.push(row(
            "Джерело",
            "додано вручну — банк про цю операцію не знає",
        ));
    }
    let stripped = l
        .snap
        .detail_from
        .as_deref()
        .filter(|from| op.date.as_str() < *from)
        .and_then(Date::parse);
    if let Some(from) = stripped {
        let text = format!("Подробиці операцій до {} — лише на Mac", from.full());
        out.push(row("Подробиці", text));
    }
    out
}

/// `id` — місце операції у знімку (`OpRow.id`): у старій копії інших ключів немає.
#[uniffi::export]
impl Ledger {
    pub fn op_card(&self, id: u32, now: i64) -> Option<OpCard> {
        let v = self.view(self.not_before(now));
        let op = self.snap.ops.get(usize::try_from(id).ok()?)?;
        let tone = match op.kind {
            OpKind::Income | OpKind::Refund => Tone::Good,
            OpKind::Spend | OpKind::Move => Tone::Plain,
        };
        // Рахунок уже в другій валюті: дублікат лише повторив би оригінал.
        let dup = op
            .orig
            .as_ref()
            .is_some_and(|o| v.money.alt_ccy() == Some(o.ccy.as_str()));
        let count = self.snap.ops.iter().filter(|o| o.title == op.title).count();
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        let word = plural(count, "операція", "операції", "операцій");
        Some(OpCard {
            title: op.title.clone(),
            amount: v.money.exact(op.amount, tone),
            alt: v.money.alt_exact(op.amount).filter(|_| !dup),
            cat: op.cat.clone(),
            slot: v.slot(&op.cat),
            rows: rows(self, &v, id, op),
            edit: op_edit(self, id, op),
            // Дві однакові лапки поспіль не пишуть: «Супермаркет «Лан».
            same: format!(
                "Усі {count} {word} «{}»",
                op.title.strip_suffix('»').unwrap_or(&op.title)
            ),
        })
    }
}
