//! Календар грошей: місяць списань і надходжень, як його показує Mac.

use phone_core::{Pay, PayKind};

use super::{Ledger, View};
use crate::money::{phrase, Phrase, Sum, Tone};
use crate::when::{days_word, plural, Date, Month};

#[derive(uniffi::Record)]
pub struct PayMonth {
    pub ym: String,
    pub title: String,
    /// Сусідні місяці; `None` — знімок про них нічого не каже.
    pub prev: Option<String>,
    pub next: Option<String>,
    /// Місяць, у якому сьогодні.
    pub current: bool,
    pub out: Sum,
    pub inc: Sum,
    /// «Ще попереду 1 250 ₴» або що місяць минув.
    pub left: Phrase,
    pub note: Option<String>,
    pub rows: Vec<PayRow>,
}

#[derive(uniffi::Record)]
pub struct PayRow {
    pub day: String,
    pub mon: String,
    pub title: String,
    pub sub: String,
    pub sum: Option<Sum>,
    /// Гроші будуть, а скільки — невідомо. Без суми й без цього — подія без
    /// грошей, як декларація.
    pub unknown: bool,
    pub past: bool,
}

/// Коли, відносно сьогодні.
pub(super) fn due(date: Date, today: Date) -> String {
    match date.days() - today.days() {
        0 => "сьогодні".into(),
        1 => "завтра".into(),
        -1 => "вчора".into(),
        n if n > 0 => format!("через {}", days_word(n)),
        n => format!("{} тому", days_word(n)),
    }
}

fn row(v: &View, pay: &Pay, date: Date) -> PayRow {
    let sub = match pay.kind {
        PayKind::Sub => "Підписка".into(),
        PayKind::Tax => "Податок".into(),
        PayKind::Div => "Дивіденди".into(),
        PayKind::Invc => match pay.no.as_deref() {
            Some(no) if !no.is_empty() => format!("Рахунок {no}"),
            _ => "Рахунок".into(),
        },
    };
    PayRow {
        day: date.d.to_string(),
        mon: date.short_month().into(),
        title: pay.title.clone(),
        sub,
        sum: pay.amount.filter(|a| *a != 0.0).map(|a| {
            let tone = if a > 0.0 { Tone::Good } else { Tone::Plain };
            v.money.signed(a, tone)
        }),
        unknown: pay.amount.is_none(),
        past: date < v.today,
    }
}

/// Усі, для кого `keep`, за датою.
fn dated(l: &Ledger, keep: impl Fn(Date) -> bool) -> Vec<(Date, &Pay)> {
    let mut list: Vec<_> = l
        .snap
        .pays
        .iter()
        .filter_map(|p| Some((Date::parse(&p.date)?, p)))
        .filter(|(d, _)| keep(*d))
        .collect();
    list.sort_by_key(|(d, _)| *d);
    list
}

pub(super) fn next(l: &Ledger, v: &View, count: usize) -> Vec<PayRow> {
    dated(l, |d| d >= v.today)
        .into_iter()
        .take(count)
        .map(|(d, p)| row(v, p, d))
        .collect()
}

/// Перший і останній місяць, про які знімок каже все.
fn edges(l: &Ledger) -> (Month, Month) {
    let named = l.snap.calendar.as_ref();
    named
        .and_then(|c| Some((Month::parse(&c.from)?, Month::parse(&c.to)?)))
        // Стара копія: платежі лише попереду, за два місяці від знімка.
        .unwrap_or_else(|| {
            let first = l.made_day().month();
            (first, first.next())
        })
}

pub(super) fn build(l: &Ledger, now: i64, ym: Option<&str>) -> PayMonth {
    let v = l.view(now);
    let (from, to) = edges(l);
    let this = v.today.month();
    // Давня копія може не знати поточного місяця: тоді найближчий, про який знає.
    let month = ym.and_then(Month::parse).unwrap_or(this).min(to).max(from);
    let list = dated(l, |d| d.month() == month);

    let (mut out, mut inc, mut left, mut unknown) = (0.0, 0.0, 0.0, 0u64);
    for (date, pay) in &list {
        match pay.amount {
            Some(a) if a < 0.0 => {
                out -= a;
                if *date >= v.today {
                    left -= a;
                }
            }
            Some(a) => inc += a,
            None => unknown += 1,
        }
    }
    let left = if month < this {
        phrase(|_| "Місяць уже минув".into())
    } else {
        let left = v.money.plain(left);
        phrase(|s| format!("Ще попереду {}", s(&left)))
    };
    let rows = list
        .iter()
        .map(|(date, pay)| {
            let mut row = row(&v, pay, *date);
            let when = if row.past {
                "минуло".into()
            } else {
                due(*date, v.today)
            };
            row.sub = format!("{}, {when}", row.sub);
            row
        })
        .collect();
    PayMonth {
        ym: month.key(),
        title: month.with_year(month.title(), v.today),
        prev: (month > from).then(|| month.prev().key()),
        next: (month < to).then(|| month.next().key()),
        current: month == this,
        out: v.money.plain(out),
        inc: v.money.plain(inc),
        left,
        note: (unknown > 0).then(|| {
            let word = plural(unknown, "платежу", "платежів", "платежів");
            format!("Без {unknown} {word}: суми ще немає")
        }),
        rows,
    }
}
