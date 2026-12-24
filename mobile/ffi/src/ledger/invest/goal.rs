//! Ціль портфеля й далекий обрій. План — припущення власника, а не прогноз.

use phone_core::invest::{Goal, GoalWhen};

use super::{invest, share};
use crate::ledger::card::{money_row, row, CardRow};
use crate::ledger::home::ratio;
use crate::ledger::Ledger;
use crate::money::{number, percent, phrase, Phrase};
use crate::when::Month;

#[derive(uniffi::Record)]
pub struct GoalCard {
    /// 0…1.
    pub done: f64,
    pub done_text: String,
    /// «з 2 000 000 ₴, ≈ 48 193 $».
    pub target: Phrase,
    pub when: String,
    pub rows: Vec<CardRow>,
    /// «Далекий обрій, 15 р.».
    pub horizon: String,
    pub horizon_text: Phrase,
}

/// «≈ грудень 2031, ще 5 р.».
pub(crate) fn when(g: &Goal) -> Option<String> {
    let month = Month::parse(g.ym.as_deref()?)?;
    let left = g.months.map_or_else(String::new, |n| {
        if n >= 12.0 {
            format!(", ще {} р.", number(n / 12.0, 0, 1, false))
        } else {
            format!(", ще {} міс.", number(n.ceil(), 0, 0, false))
        }
    });
    Some(format!("≈\u{a0}{} {}{left}", month.lower(), month.y))
}

pub(super) fn build(l: &Ledger, now: i64) -> Option<GoalCard> {
    let v = l.view(now);
    let i = invest(l)?;
    let g = i.goal.as_ref()?;
    let left = (g.target - i.sec).max(0.0);
    let years = u16::try_from(g.series.len().saturating_sub(1)).unwrap_or(0);
    let end = v.money.plain(g.series.last().copied().unwrap_or(0.0));
    let free = g.fi.zip(g.spend).map(|(fi, spend)| {
        let year = g.fi_year.map_or_else(
            || format!("за {years} р. за цим планом не вийде"),
            |y| format!("за цим планом — близько {y} року"),
        );
        ([fi, spend].map(|x| v.money.plain(x)), year)
    });
    let text = phrase(|show| {
        let mut text = format!(
            "Через {years} р. — близько {} у сьогоднішніх грошах: дохідність {} мінус інфляція {} — це {} реальних.",
            show(&end),
            percent(g.rate, false),
            percent(g.infl, false),
            percent(g.real, false),
        );
        if let Some(([fi, spend], year)) = &free {
            text.push_str(&format!(
                " Витрати {} на місяць за правилом 4 % покриє капітал {}; {year}.",
                show(spend),
                show(fi)
            ));
        }
        text
    });
    Some(GoalCard {
        done: ratio(g.done, 100.0),
        done_text: share(g.done),
        target: phrase(|show| {
            let alt = v.money.alt(g.target);
            let alt = alt.map_or_else(String::new, |x| format!(", {}", show(&x)));
            format!("з {}{alt}", show(&v.money.plain(g.target)))
        }),
        when: match g.when {
            GoalWhen::Done => "Ціль досягнуто".into(),
            GoalWhen::At => when(g).unwrap_or_default(),
            GoalWhen::Never => {
                "За цих внесків і дохідності не досяжна: більший внесок або менша ціль".into()
            }
        },
        rows: vec![
            money_row("Зараз у паперах", "", &v.money.plain(i.sec), ""),
            money_row("Бракує", "", &v.money.plain(left), ""),
            money_row("Внески", "", &v.money.plain(g.monthly), " на місяць"),
            row(
                "Очікувана дохідність",
                format!("{} на рік", percent(g.rate, false)),
            ),
        ],
        horizon: format!("Далекий обрій, {years} р."),
        horizon_text: text,
    })
}
