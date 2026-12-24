//! Розподіл паперів і кроки до цільових часток.

use phone_core::invest::{Invest, Slice};

use super::{invest, share, PortBar};
use crate::ledger::home::ratio;
use crate::ledger::{Ledger, View};
use crate::money::{number, percent, Sum};

#[derive(uniffi::Record)]
pub struct PortSplit {
    pub tabs: Vec<SplitTab>,
    pub steps: Vec<SplitStep>,
    /// Підпис до кроків або чому їх немає.
    pub note: String,
}

#[derive(uniffi::Record)]
pub struct SplitTab {
    pub title: String,
    pub bars: Vec<PortBar>,
}

#[derive(uniffi::Record)]
pub struct SplitStep {
    pub title: String,
    pub sum: Sum,
}

fn bars(v: &View, list: &[Slice]) -> Vec<PortBar> {
    let top = list.first().map_or(0.0, |s| s.pct);
    list.iter()
        .map(|s| PortBar {
            name: s.name.clone(),
            note: s.target.map_or_else(String::new, |t| {
                let off = number(s.pct - t, 1, 1, true);
                format!("ціль {}, {off}", percent(t, false))
            }),
            share: share(s.pct),
            sum: v.money.plain(s.sum),
            width: ratio(s.pct, top),
            mark: s.target.map(|t| ratio(t, top)),
        })
        .collect()
}

fn steps(v: &View, i: &Invest) -> Vec<SplitStep> {
    let list = i.plan.as_deref().unwrap_or_default();
    list.iter()
        .map(|s| {
            let word = if s.sum > 0.0 {
                "Докупити"
            } else {
                "Продати"
            };
            SplitStep {
                title: format!("{word} {}", s.symbol),
                sum: v.money.plain(s.sum.abs()),
            }
        })
        .collect()
}

pub(super) fn build(l: &Ledger, now: i64) -> Option<PortSplit> {
    let v = l.view(now);
    let i = invest(l)?;
    let tabs = [
        ("Позиції", &i.by_pos),
        ("Сектори", &i.by_sect),
        ("Країни", &i.by_ctry),
        ("Валюти", &i.by_ccy),
    ]
    .into_iter()
    .filter(|(_, list)| !list.is_empty())
    .map(|(title, list)| SplitTab {
        title: title.into(),
        bars: bars(&v, list),
    })
    .collect();
    Some(PortSplit {
        tabs,
        steps: steps(&v, i),
        note: match &i.plan {
            None => "Цільові частки ставлять на Mac: тоді тут буде, що докупити чи продати.",
            Some(steps) if steps.is_empty() => "Частки в межах цілей. Змінити цілі можна на Mac.",
            Some(_) => "Щоб вийти на цільові частки. Змінити цілі можна на Mac.",
        }
        .into(),
    })
}
