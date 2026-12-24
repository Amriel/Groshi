//! «Огляд».

use phone_core::{Cat, MonthSum};

use super::pays::{self, PayRow};
use super::{bills, status, Ledger, View};
use crate::money::{phrase, Phrase, Sum, Tone};
use crate::when::{plural, Date, Month};

#[derive(uniffi::Record)]
pub struct Home {
    pub capital: Sum,
    /// У другій валюті; `None` — курсу немає.
    pub capital_alt: Option<Sum>,
    pub change: Option<Change>,
    pub spark: Vec<Dot>,
    pub spark_from: String,
    pub spark_to: String,
    pub spark_spoken: String,
    pub parts: Vec<CapPart>,
    pub alerts: Vec<Alert>,
    /// `[0]` — поточний місяць знімка.
    pub months: Vec<MonthCard>,
    pub next: Vec<PayRow>,
}

#[derive(uniffi::Record)]
pub struct Change {
    pub sum: Sum,
    pub since: String,
}

/// Обидві осі 0…1; `y` росте разом із капіталом.
#[derive(uniffi::Record)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
}

#[derive(uniffi::Record)]
pub struct CapPart {
    pub name: String,
    pub slot: u8,
    pub share: f64,
    pub sum: Sum,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq)]
pub enum AlertKind {
    Invoice,
    Source,
}

#[derive(uniffi::Record)]
pub struct Alert {
    pub kind: AlertKind,
    pub title: String,
    pub sub: String,
    pub sum: Option<Sum>,
}

#[derive(uniffi::Record)]
pub struct MonthCard {
    pub ym: String,
    pub title: String,
    pub days: Option<String>,
    pub exp: Sum,
    pub inc: Sum,
    pub fill: Option<f64>,
    pub mark: Option<f64>,
    pub pace: Option<Phrase>,
    pub cats: Vec<CatRow>,
}

#[derive(uniffi::Record)]
pub struct CatRow {
    pub name: String,
    pub slot: u8,
    pub sum: Sum,
    pub width: f64,
}

/// Точка «місяць тому» для зміни капіталу.
const BACK_DAYS: i64 = 30;

fn history(l: &Ledger) -> Vec<(Date, f64)> {
    let mut points: Vec<_> = l
        .snap
        .history
        .iter()
        .filter_map(|p| Some((Date::parse(&p.date)?, p.total)))
        .collect();
    points.sort_by_key(|(d, _)| *d);
    points
}

fn change(l: &Ledger, v: &View, points: &[(Date, f64)]) -> Option<Change> {
    if points.len() < 2 {
        return None;
    }
    let edge = l.made_day().days() - BACK_DAYS;
    let (date, total) = points
        .iter()
        .rev()
        .find(|(d, _)| d.days() <= edge)
        .or_else(|| points.first())?;
    let diff = l.snap.capital.total - total;
    let tone = if diff > 0.0 {
        Tone::Good
    } else if diff < 0.0 {
        Tone::Bad
    } else {
        Tone::Plain
    };
    Some(Change {
        sum: v.money.signed(diff, tone),
        since: format!("з {}", date.day_month(v.today)),
    })
}

struct Spark {
    dots: Vec<Dot>,
    from: String,
    to: String,
    spoken: String,
}

fn spark(v: &View, points: &[(Date, f64)]) -> Spark {
    let (Some(&(first, start)), Some(&(last, end))) = (points.first(), points.last()) else {
        return Spark::empty();
    };
    if points.len() < 2 {
        return Spark::empty();
    }
    let low = points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let high = points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    let width = (last.days() - first.days()) as f64;
    let dots = points
        .iter()
        .map(|(d, total)| Dot {
            x: if width > 0.0 {
                (d.days() - first.days()) as f64 / width
            } else {
                0.0
            },
            y: if high > low {
                finite((total - low) / (high - low), 0.5)
            } else {
                0.5
            },
        })
        .collect();
    let name = |d: Date| d.month().with_year(d.month().lower(), v.today);
    let went = if end > start {
        "зріс"
    } else if end < start {
        "зменшився"
    } else {
        "не змінився"
    };
    Spark {
        dots,
        from: name(first),
        to: name(last),
        spoken: format!(
            "Капітал із {} по {} {went}",
            first.day_month(v.today),
            last.day_month(v.today)
        ),
    }
}

impl Spark {
    fn empty() -> Spark {
        Spark {
            dots: Vec::new(),
            from: String::new(),
            to: String::new(),
            spoken: String::new(),
        }
    }
}

fn parts(l: &Ledger, v: &View) -> Vec<CapPart> {
    let c = &l.snap.capital;
    let known: Vec<_> = [
        ("Банк", 1, c.bank),
        ("Інвестиції", 3, c.inv),
        ("Інше майно", 4, Some(c.other)),
    ]
    .into_iter()
    .filter_map(|(name, slot, value)| Some((name, slot, value.filter(|x| *x != 0.0)?)))
    .collect();
    let positive: f64 = known.iter().map(|p| p.2.max(0.0)).sum();
    known
        .into_iter()
        .map(|(name, slot, value)| CapPart {
            name: name.into(),
            slot,
            share: ratio(value, positive),
            sum: v.money.plain(value),
        })
        .collect()
}

/// Частка 0…1; від'ємне й ділення на нуль — 0.
pub(crate) fn ratio(value: f64, of: f64) -> f64 {
    if of > 0.0 {
        finite((value / of).clamp(0.0, 1.0), 0.0)
    } else {
        0.0
    }
}

/// Крайні суми дають у `f64` нескінченність і NaN, а малюванню потрібне число.
fn finite(value: f64, or: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        or
    }
}

pub(crate) fn cats(v: &View, list: &[Cat]) -> Vec<CatRow> {
    let largest = list.iter().map(|c| c.sum).fold(0.0, f64::max);
    list.iter()
        .map(|c| CatRow {
            name: c.name.clone(),
            slot: v.slot(&c.name),
            sum: v.money.plain(c.sum),
            width: ratio(c.sum, largest),
        })
        .collect()
}

/// Речення порівняння: `lead` — різниця зі знаком, `tail` — з чим.
pub(crate) fn compare(v: &View, now: f64, before: f64, than: &str) -> Phrase {
    let diff = now - before;
    let size = v.money.plain(diff.abs());
    let equal = v.money.value(diff).abs() < 0.005;
    phrase(|s| {
        if equal {
            format!("Стільки ж, скільки {than}")
        } else if diff < 0.0 {
            format!("На {} менше, ніж {than}", s(&size))
        } else {
            format!("На {} більше, ніж {than}", s(&size))
        }
    })
}

fn current(l: &Ledger, v: &View) -> MonthCard {
    let m = &l.snap.month;
    let month = Month::parse(&m.ym);
    let made = l.made_day();
    // Числа зняті на день знімка, тож і лічба днів — про нього.
    let days = month
        .filter(|mm| *mm == made.month() && *mm == v.today.month())
        .map(|mm| {
            let len = mm.len();
            // Після «з» — родовий: «з 31 дня», «з 30 днів».
            let word = plural(len.unsigned_abs(), "дня", "днів", "днів");
            format!("{} з {len} {word}", made.d)
        });
    let total = m.prev_total.filter(|t| *t > 0.0);
    let largest = total.map(|t| t.max(m.exp));
    let prev_name = month.map_or("", |mm| mm.prev().of());
    let pace = m.prev_same_days.map(|same| {
        let than = format!("за ті самі дні {prev_name}");
        let mut p = compare(v, m.exp, same, &than);
        if let Some(total) = total {
            let whole = v.money.plain(total);
            let tail = phrase(|s| format!(". Увесь {}: {}", prev_lower(month), s(&whole)));
            p.text.push_str(&tail.text);
            p.hidden.push_str(&tail.hidden);
        }
        p
    });
    MonthCard {
        ym: m.ym.clone(),
        title: month.map_or_else(String::new, |mm| mm.with_year(mm.title(), v.today)),
        days,
        exp: v.money.plain(m.exp),
        inc: v.money.plain(m.inc),
        fill: largest.map(|x| ratio(m.exp, x)),
        mark: largest
            .zip(m.prev_same_days)
            .map(|(x, same)| ratio(same, x)),
        pace,
        cats: cats(v, &l.snap.cats),
    }
}

fn prev_lower(month: Option<Month>) -> &'static str {
    month.map_or("", |m| m.prev().lower())
}

fn past(l: &Ledger, v: &View, i: usize, m: &MonthSum) -> MonthCard {
    let month = Month::parse(&m.ym);
    // Найдавніший місяць неповний: ні його, ні з ним не порівнюємо.
    let first = l.snap.months.len().saturating_sub(1);
    let before = l
        .snap
        .months
        .get(i + 1)
        .filter(|_| i + 1 < first)
        .filter(|b| Month::parse(&b.ym) == month.map(Month::prev))
        .map(|b| b.exp);
    let largest = before.map(|b| b.max(m.exp)).filter(|x| *x > 0.0);
    let pace = before.map(|b| {
        let than = format!("за {}", prev_lower(month));
        compare(v, m.exp, b, &than)
    });
    MonthCard {
        ym: m.ym.clone(),
        title: month.map_or_else(String::new, |mm| mm.with_year(mm.title(), v.today)),
        days: None,
        exp: v.money.plain(m.exp),
        inc: v.money.plain(m.inc),
        fill: largest.map(|x| ratio(m.exp, x)),
        mark: largest.zip(before).map(|(x, b)| ratio(b, x)),
        pace,
        cats: cats(v, &m.cats),
    }
}

/// Картка місяця, який «Огляд» уже знає: поточного або з `months`.
pub(crate) fn month_card(l: &Ledger, v: &View, ym: &str) -> Option<MonthCard> {
    if l.snap.month.ym == ym {
        return Some(current(l, v));
    }
    l.snap
        .months
        .iter()
        .enumerate()
        .find(|(_, m)| m.ym == ym)
        .map(|(i, m)| past(l, v, i, m))
}

pub(super) fn build(l: &Ledger, now: i64) -> Home {
    let v = l.view(now);
    let points = history(l);
    let line = spark(&v, &points);
    let mut alerts = bills::alerts(l, v.today);
    alerts.extend(status::alerts(l, now));
    let mut months = vec![current(l, &v)];
    months.extend(
        l.snap
            .months
            .iter()
            .enumerate()
            .map(|(i, m)| past(l, &v, i, m)),
    );
    Home {
        capital: v.money.plain(l.snap.capital.total),
        capital_alt: v.money.alt(l.snap.capital.total),
        change: change(l, &v, &points),
        spark: line.dots,
        spark_from: line.from,
        spark_to: line.to,
        spark_spoken: line.spoken,
        parts: parts(l, &v),
        alerts,
        months,
        next: pays::next(l, &v, 3),
    }
}
