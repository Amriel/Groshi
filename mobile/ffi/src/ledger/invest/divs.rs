//! Дивіденди: скільки, коли, від кого і що попереду.

use phone_core::invest::{DivPaid, DivSpan, DivWindow, Invest};

use super::{invest, open_text, own, share, PortBar};
use crate::ledger::home::ratio;
use crate::ledger::port::Fact;
use crate::ledger::{Ledger, View};
use crate::money::{hidden_spoken, percent, phrase, Phrase, Sum, Tone};
use crate::when::{plural, Month};

#[derive(uniffi::Record)]
pub struct Divs {
    /// Пусто — виплат у звіті ще не було.
    pub windows: Vec<DivTab>,
    /// З якого вікна починати: «12М», як на Mac; порожніх вікон у списку немає.
    pub start: u32,
    pub next: Vec<DivAhead>,
    pub ahead: Option<Phrase>,
}

#[derive(uniffi::Record)]
pub struct DivTab {
    pub title: String,
    pub total: Sum,
    pub total_alt: Option<Sum>,
    pub facts: Vec<Fact>,
    pub bars: Vec<DivBar>,
    /// Остання виплата; її місяць вибрано спочатку, бо він на видноті.
    pub latest: Option<String>,
    pub who: Vec<PortBar>,
}

#[derive(uniffi::Record)]
pub struct DivBar {
    pub ym: String,
    pub short: String,
    pub year: String,
    /// 0…1 від найбільшого місяця.
    pub height: f64,
    pub spoken: Phrase,
}

#[derive(uniffi::Record)]
pub struct DivAhead {
    pub symbol: String,
    pub date: String,
    pub sum: Sum,
}

/// Хто платив у місяці, якого торкнулися.
#[derive(uniffi::Record)]
pub struct DivMonthCard {
    pub title: String,
    pub sum: Sum,
    pub rows: Vec<DivPaidRow>,
}

#[derive(uniffi::Record)]
pub struct DivPaidRow {
    pub symbol: String,
    pub sum: Sum,
}

fn payments(n: u32) -> String {
    format!("{n} {}", plural(n.into(), "виплата", "виплати", "виплат"))
}

fn tab(v: &View, i: &Invest, w: &DivWindow) -> DivTab {
    let months = usize::try_from(w.months).unwrap_or(0);
    let from = i.div_months.len().saturating_sub(months);
    let list = i.div_months.get(from..).unwrap_or_default();
    let top = list.iter().map(|m| m.sum).fold(0.0, f64::max);
    let paid = list.iter().rev().filter(|m| m.sum > 0.0);
    // Mac пише «на рік» за будь-яке вікно, але за пів року чи два це неправда.
    let over = if w.per == DivSpan::Year {
        "на рік"
    } else {
        "від вартості"
    };
    let most = w.who.first().map_or(0.0, |p| p.sum);
    let mut facts = Vec::new();
    if w.months > 0 {
        facts.push(Fact {
            sum: v.money.plain(w.total / f64::from(w.months)),
            text: "на місяць".into(),
        });
    }
    if let Some(pct) = w.on_cost {
        facts.push(Fact {
            sum: open_text(percent(pct, false), Tone::Plain),
            text: "річних на вкладене".into(),
        });
    }
    // З однакових — перший, як на Mac.
    let best = paid.clone().max_by(|a, b| a.sum.total_cmp(&b.sum));
    if let Some((best, month)) = best.and_then(|m| Some((m, Month::parse(&m.ym)?))) {
        facts.push(Fact {
            sum: v.money.plain(best.sum),
            text: format!(
                "у найщедріший місяць, {}",
                month.with_year(month.lower(), v.today)
            ),
        });
    }
    if w.tax > 0.0 {
        facts.push(Fact {
            sum: v.money.plain(w.tax),
            text: "утримано податку".into(),
        });
    }
    DivTab {
        title: match w.per {
            DivSpan::Half => "6М",
            DivSpan::Year => "12М",
            DivSpan::TwoYears => "24М",
            DivSpan::All => "Все",
        }
        .into(),
        total: v.money.plain(w.total),
        total_alt: v.money.alt(w.total),
        facts,
        bars: list
            .iter()
            .filter_map(|m| {
                let month = Month::parse(&m.ym)?;
                let name = month.with_year(month.lower(), v.today);
                Some(DivBar {
                    ym: m.ym.clone(),
                    short: month.short_title(),
                    year: month.y.to_string(),
                    height: ratio(m.sum, top),
                    spoken: Phrase {
                        text: format!("{name}: {}", v.money.plain(m.sum).spoken),
                        hidden: format!("{name}: {}", hidden_spoken()),
                    },
                })
            })
            .collect(),
        latest: paid.map(|m| m.ym.clone()).next(),
        who: w
            .who
            .iter()
            .map(|p| {
                let pct = p
                    .pct
                    .map_or_else(String::new, |x| format!(", {} {over}", percent(x, false)));
                PortBar {
                    name: p.symbol.clone(),
                    note: format!("{}{pct}", payments(p.n)),
                    share: share(ratio(p.sum, w.total) * 100.0),
                    sum: v.money.plain(p.sum),
                    width: ratio(p.sum, most),
                    mark: None,
                }
            })
            .collect(),
    }
}

fn about(mut s: Sum) -> Sum {
    for text in [&mut s.text, &mut s.hidden] {
        text.insert_str(0, "≈\u{a0}");
    }
    s.spoken.insert_str(0, "приблизно ");
    s
}

pub(super) fn build(l: &Ledger, now: i64) -> Option<Divs> {
    let v = l.view(now);
    let i = invest(l)?;
    let ahead = (i.div_year > 0.0).then(|| {
        let [year, month, fact] =
            [i.div_year, i.div_year / 12.0, i.div12 / 12.0].map(|x| v.money.plain(x));
        phrase(|show| {
            let mut text = format!(
                "За оголошеними ставками портфель має платити близько {} на місяць, {} на рік.",
                show(&month),
                show(&year)
            );
            if i.div12 > 0.0 {
                text.push_str(&format!(
                    " За останні 365 днів виходило {} на місяць.",
                    show(&fact)
                ));
            }
            text.push_str(" Дати і ставки компанії можуть змінити.");
            text
        })
    });
    let paid: Vec<_> = i.divs.iter().filter(|w| w.total > 0.0).collect();
    let start = paid.iter().position(|w| w.per == DivSpan::Year);
    Some(Divs {
        start: start.and_then(|at| u32::try_from(at).ok()).unwrap_or(0),
        windows: paid.into_iter().map(|w| tab(&v, i, w)).collect(),
        next: i
            .div_next
            .iter()
            .filter_map(|n| {
                let day = super::ahead(&n.date, &v)?.day_month(v.today);
                Some(DivAhead {
                    symbol: n.symbol.clone(),
                    date: if n.ex {
                        format!("{day}, екс-дата")
                    } else {
                        day
                    },
                    sum: about(own(n.amount, &n.ccy)),
                })
            })
            .collect(),
        ahead,
    })
}

pub(super) fn month(l: &Ledger, now: i64, ym: &str) -> Option<DivMonthCard> {
    let v = l.view(now);
    let m = invest(l)?.div_months.iter().find(|m| m.ym == ym)?;
    let month = Month::parse(ym)?;
    let paid = |p: &DivPaid| DivPaidRow {
        symbol: p.symbol.clone(),
        sum: own(p.amount, &p.ccy),
    };
    Some(DivMonthCard {
        title: month.with_year(month.title(), v.today),
        sum: v.money.plain(m.sum),
        rows: m.who.iter().map(paid).collect(),
    })
}
