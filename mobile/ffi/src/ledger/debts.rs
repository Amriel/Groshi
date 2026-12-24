//! Борги: неповернуте за людьми й повернуте. Хто з ким одна людина, вирішив Mac.

use std::collections::{BTreeMap, HashMap};

use phone_core::Debt;

use super::{Ledger, View};
use crate::money::Sum;
use crate::when::{plural, Date};

#[derive(uniffi::Record)]
pub struct Debts {
    pub total: Sum,
    /// `None` — неповернутих немає: «≈ 0 $» зайве.
    pub total_alt: Option<Sum>,
    pub note: String,
    pub people: Vec<Debtor>,
    pub back: Vec<DebtRow>,
    pub back_count: String,
    /// Чи можна додати борг звідси.
    pub can_add: bool,
}

#[derive(uniffi::Record)]
pub struct Debtor {
    /// Для розгорнутого стану: переживає нові дані, поки імʼя те саме.
    pub key: String,
    pub who: String,
    pub count: String,
    pub sum: Sum,
    pub items: Vec<DebtRow>,
}

#[derive(uniffi::Record)]
pub struct DebtRow {
    /// Для `debt_card`; `None` — зі старим Mac.
    pub key: Option<String>,
    pub title: String,
    pub sub: Option<String>,
    pub sum: Sum,
}

fn count(n: usize) -> String {
    let n = u64::try_from(n).unwrap_or(u64::MAX);
    format!("{n} {}", plural(n, "борг", "борги", "боргів"))
}

/// `who` — у повернутих людина стоїть у самому рядку, бо груп там немає.
pub(super) fn row(v: &View, d: &Debt, who: bool) -> DebtRow {
    let text = |s: &Option<String>| {
        s.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let title = text(&d.title);
    // Копія від старішого Mac мерчанта не назве, а «вручну» було б неправдою.
    let by_hand = d.title.is_none() && (who || d.person.is_some());
    let mut parts: Vec<String> = Vec::new();
    parts.extend(who.then(|| d.who.clone()));
    parts.extend(title);
    parts.extend(text(&d.note));
    parts.extend(
        d.date
            .as_deref()
            .and_then(Date::parse)
            .map(|d| d.day_month(v.today)),
    );
    parts.extend(by_hand.then(|| "додано вручну".to_string()));
    let mut parts = parts.into_iter();
    let title = parts.next().unwrap_or_else(|| "Без опису".into());
    let sub = parts.collect::<Vec<_>>().join(" · ");
    DebtRow {
        key: d.key.clone(),
        title: capital(&title),
        sub: (!sub.is_empty()).then_some(sub),
        sum: v.money.plain(d.amount),
    }
}

/// Першим у рядку може стати й примітка чи «додано вручну».
fn capital(s: &str) -> String {
    let mut chars = s.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// За місцем людини; у старій копії — за іменем, у порядку появи.
fn people(list: &[Debt]) -> Vec<Vec<&Debt>> {
    let mut names: HashMap<String, u32> = HashMap::new();
    let mut groups: BTreeMap<u32, Vec<&Debt>> = BTreeMap::new();
    for d in list {
        let next = u32::try_from(names.len()).unwrap_or(u32::MAX);
        let at = d
            .person
            .unwrap_or_else(|| *names.entry(d.who.to_lowercase()).or_insert(next));
        groups.entry(at).or_default().push(d);
    }
    groups.into_values().collect()
}

pub(super) fn build(l: &Ledger, now: i64) -> Debts {
    let v = l.view(now);
    let open = &l.snap.debts;
    let total: f64 = open.iter().map(|d| d.amount).sum();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let people = people(open)
        .into_iter()
        .filter_map(|items| {
            let who = items.first()?.who.clone();
            // Після маски двоє можуть зватися однаково.
            let same = seen.entry(who.to_lowercase()).or_default();
            *same += 1;
            Some(Debtor {
                key: format!("{} {same}", who.to_lowercase()),
                who,
                count: count(items.len()),
                sum: v.money.plain(items.iter().map(|d| d.amount).sum()),
                items: items.into_iter().map(|d| row(&v, d, false)).collect(),
            })
        })
        .collect();
    let back = &l.snap.debts_back;
    let note = match (open.is_empty(), back.is_empty()) {
        (false, _) => format!("Неповернуто: {}", count(open.len())),
        (true, false) => "Усе повернуто".into(),
        (true, true) => String::new(),
    };
    Debts {
        total: v.money.plain(total),
        total_alt: (!open.is_empty()).then(|| v.money.alt(total)).flatten(),
        note,
        people,
        back_count: count(back.len()),
        back: back.iter().map(|d| row(&v, d, true)).collect(),
        can_add: super::edit::rights(&l.snap).is_some(),
    }
}
