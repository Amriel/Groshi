//! «Рахунки».

use phone_core::Invoice;

use super::home::{Alert, AlertKind};
use super::Ledger;
use crate::money::{sum, Cents, Sum, Tone};
use crate::when::{days_word, plural, Date};

#[derive(uniffi::Record)]
pub struct Bills {
    pub total: Sum,
    pub total_alt: Option<Sum>,
    pub late: Option<Sum>,
    pub note: Option<String>,
    pub open: Vec<BillRow>,
    pub paid: Vec<BillRow>,
}

#[derive(uniffi::Record)]
pub struct BillRow {
    pub client: String,
    pub no: String,
    pub sum: Sum,
    pub state: String,
    pub late: bool,
}

/// Скільки днів минуло після строку: 0 — строк сьогодні. `None` — ще попереду або строк невідомий.
fn overdue(inv: &Invoice, today: Date) -> Option<i64> {
    let due = Date::parse(inv.due.as_deref()?)?;
    let days = today.days() - due.days();
    (days >= 0).then_some(days)
}

/// Сума рахунка — у його валюті.
fn own_sum(inv: &Invoice) -> Sum {
    sum(inv.amount, &inv.ccy, Cents::Present, false, Tone::Plain)
}

fn open(l: &Ledger) -> Vec<&Invoice> {
    let mut list: Vec<&Invoice> = l
        .snap
        .invoices
        .iter()
        .filter(|i| i.paid.is_none())
        .collect();
    // Прострочені найдавніші самі стають першими; без дати — останні.
    list.sort_by_key(|i| {
        let due = i.due.as_deref().and_then(Date::parse);
        (due.is_none(), due)
    });
    list
}

/// Ті, про які треба нагадати: строк сьогодні або минув.
pub(super) fn alerts(l: &Ledger, today: Date) -> Vec<Alert> {
    open(l)
        .into_iter()
        .filter_map(|inv| {
            let days = overdue(inv, today)?;
            let sub = if days == 0 {
                "Рахунок: строк сьогодні".into()
            } else {
                format!("Рахунок прострочено на {}", days_word(days))
            };
            Some(Alert {
                kind: AlertKind::Invoice,
                title: inv.client.clone(),
                sub,
                sum: Some(own_sum(inv)),
            })
        })
        .collect()
}

fn open_row(inv: &Invoice, today: Date) -> BillRow {
    let days = overdue(inv, today);
    let late = days.is_some_and(|d| d > 0);
    let state = match days {
        Some(0) => "строк сьогодні".into(),
        Some(d) => format!("прострочено на {}", days_word(d)),
        None => inv.due.as_deref().and_then(Date::parse).map_or_else(
            || "строк невідомий".into(),
            |d| format!("до {}", d.day_month(today)),
        ),
    };
    BillRow {
        client: inv.client.clone(),
        no: inv.no.clone(),
        sum: own_sum(inv),
        state,
        late,
    }
}

fn paid_row(inv: &Invoice, today: Date) -> BillRow {
    let state = inv.paid.as_deref().and_then(Date::parse).map_or_else(
        || "оплачено".into(),
        |d| format!("оплачено {}", d.day_month(today)),
    );
    BillRow {
        client: inv.client.clone(),
        no: inv.no.clone(),
        sum: own_sum(inv),
        state,
        late: false,
    }
}

pub(super) fn build(l: &Ledger, now: i64) -> Bills {
    let v = l.view(now);
    let waiting = open(l);
    let total: f64 = waiting.iter().filter_map(|i| i.uah).sum();
    let late: Vec<f64> = waiting
        .iter()
        .filter(|i| overdue(i, v.today).is_some_and(|d| d > 0))
        .filter_map(|i| i.uah)
        .collect();
    let unknown = waiting.iter().filter(|i| i.uah.is_none()).count();
    let note = (unknown > 0).then(|| {
        let n = u64::try_from(unknown).unwrap_or(u64::MAX);
        let word = plural(n, "рахунка", "рахунків", "рахунків");
        format!("Без {n} {word}: немає курсу")
    });
    let mut paid: Vec<&Invoice> = l
        .snap
        .invoices
        .iter()
        .filter(|i| i.paid.is_some())
        .collect();
    paid.sort_by(|a, b| b.paid.cmp(&a.paid));
    Bills {
        total: v.money.plain(total),
        total_alt: v.money.alt(total),
        late: (!late.is_empty()).then(|| {
            let mut s = v.money.plain(late.iter().sum());
            s.tone = Tone::Bad;
            s
        }),
        note,
        open: waiting.iter().map(|i| open_row(i, v.today)).collect(),
        paid: paid.into_iter().map(|i| paid_row(i, v.today)).collect(),
    }
}
