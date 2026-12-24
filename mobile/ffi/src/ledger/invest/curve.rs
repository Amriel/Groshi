//! Графіки: де стоїть кожна точка, як її звати й що під нею.

use std::borrow::Cow;

use phone_core::invest::{Invest, NavWindow, Quote, SpanPer, Window};

use super::{day_moved, find, invest, moved, open_text, price, quantity, tone, PortTile};
use crate::ledger::home::Dot;
use crate::ledger::{Ledger, View};
use crate::money::{dots, number, phrase, Phrase, Sum, Tone};
use crate::when::{age, Date};

#[derive(uniffi::Enum, Clone, Copy, PartialEq, Debug)]
pub enum PortWindow {
    Day,
    Month,
    Quarter,
    Half,
    ThisYear,
    Year,
    All,
}

#[derive(uniffi::Record)]
pub struct WindowTab {
    pub window: PortWindow,
    pub title: String,
}

#[derive(uniffi::Enum, Clone, Copy, PartialEq, Debug)]
pub enum PriceSpan {
    Month,
    Half,
    Year,
}

#[derive(uniffi::Enum, Clone, PartialEq)]
pub enum CurveOf {
    /// Папери: чистий дохід або вартість.
    Papers {
        window: PortWindow,
        profit: bool,
    },
    Coins,
    Price {
        key: String,
        span: PriceSpan,
    },
    /// Капітал за роками плану.
    Goal,
}

/// Обидві осі 0…1.
#[derive(uniffi::Record)]
pub struct Curve {
    pub dots: Vec<Dot>,
    /// Висота нуля, коли лінія через нього переходить.
    pub zero: Option<f64>,
    /// Висота пунктиру: середня ціна входу чи капітал незалежності.
    pub level: Option<f64>,
    pub marks: Vec<CurveMark>,
    /// `Plain` — напрямок нічого не означає.
    pub tone: Tone,
    pub from: String,
    pub to: String,
    /// «Від 5 до 10»; порожньо для чистого доходу: його каже плитка.
    pub range: Option<Phrase>,
    pub spoken: String,
}

/// Моя угода на лінії.
#[derive(uniffi::Record)]
pub struct CurveMark {
    pub at: u32,
    pub y: f64,
    pub buy: bool,
}

#[derive(uniffi::Record)]
pub struct CurvePoint {
    pub title: String,
    pub sum: Sum,
    pub note: Option<Phrase>,
}

#[derive(uniffi::Record)]
pub struct Moves {
    pub tiles: Vec<PortTile>,
    pub note: Phrase,
}

/// Чим є значення точок.
enum Unit<'a> {
    Uah { signed: bool },
    Price(&'a str),
}

/// Місце позначки, її значення, купівля чи продаж.
type Mark = (u32, f64, bool);

struct Line<'a> {
    what: &'static str,
    values: Vec<f64>,
    /// Дати, години або роки — як у знімку.
    names: Vec<Cow<'a, str>>,
    unit: Unit<'a>,
    level: Option<f64>,
    marks: Vec<Mark>,
    tone: Tone,
}

pub(crate) fn windows(i: &Invest) -> Vec<WindowTab> {
    if i.windows.is_empty() {
        return Vec::new();
    }
    [
        (PortWindow::Day, "1Д"),
        (PortWindow::Month, "1М"),
        (PortWindow::Quarter, "3М"),
        (PortWindow::Half, "6М"),
        (PortWindow::ThisYear, "YTD"),
        (PortWindow::Year, "Рік"),
        (PortWindow::All, "Все"),
    ]
    .into_iter()
    .map(|(window, title)| WindowTab {
        window,
        title: title.into(),
    })
    .collect()
}

fn window(i: &Invest, window: PortWindow) -> Option<&NavWindow> {
    let per = match window {
        PortWindow::Day => return None,
        PortWindow::Month => Window::Month,
        PortWindow::Quarter => Window::Quarter,
        PortWindow::Half => Window::Half,
        PortWindow::ThisYear => Window::ThisYear,
        PortWindow::Year => Window::Year,
        PortWindow::All => Window::All,
    };
    i.windows.iter().find(|w| w.per == per)
}

fn index(at: u32) -> usize {
    usize::try_from(at).unwrap_or(usize::MAX)
}

fn day(i: &Invest, profit: bool) -> Option<Line<'_>> {
    let d = i.day.as_ref()?;
    let less = if profit { d.base } else { 0.0 };
    Some(Line {
        what: if profit {
            "Рух за день"
        } else {
            "Вартість паперів"
        },
        values: d.points.iter().map(|p| p.value - less).collect(),
        names: d.points.iter().map(|p| p.time.as_str().into()).collect(),
        unit: Unit::Uah { signed: profit },
        level: None,
        marks: Vec::new(),
        tone: if profit { tone(d.change) } else { Tone::Plain },
    })
}

/// Правило `invNavChart` на Mac: чистий дохід — вартість мінус внески, обоє від
/// початку вікна.
fn papers(i: &Invest, per: PortWindow, profit: bool) -> Option<Line<'_>> {
    if per == PortWindow::Day {
        return day(i, profit);
    }
    let from = window(i, per)?.from;
    let days = i.nav.get(index(from)..)?;
    let first = days.first()?;
    let values: Vec<f64> = days
        .iter()
        .map(|d| {
            if profit {
                (d.value - first.value) - (d.flow - first.flow)
            } else {
                d.value
            }
        })
        .collect();
    let marks = i
        .marks
        .iter()
        .filter_map(|m| {
            let at = m.at.checked_sub(from)?;
            let value = *values.get(index(at))?;
            let one = |list: &[String], buy| (!list.is_empty()).then_some((at, value, buy));
            Some([one(&m.buy, true), one(&m.sell, false)])
        })
        .flatten()
        .flatten()
        .collect();
    let end = values.last().copied().unwrap_or(0.0);
    Some(Line {
        what: if profit {
            "Чистий дохід"
        } else {
            "Вартість паперів"
        },
        names: days.iter().map(|d| d.date.as_str().into()).collect(),
        unit: Unit::Uah { signed: profit },
        level: None,
        marks,
        tone: match profit {
            true if end < 0.0 => Tone::Bad,
            true => Tone::Good,
            false => Tone::Plain,
        },
        values,
    })
}

fn coins(i: &Invest) -> Line<'_> {
    let values: Vec<f64> = i.cry_nav.iter().map(|d| d.value).collect();
    let up = values.last() >= values.first();
    Line {
        what: "Вартість крипти",
        names: i.cry_nav.iter().map(|d| d.date.as_str().into()).collect(),
        unit: Unit::Uah { signed: false },
        level: None,
        marks: Vec::new(),
        tone: if up { Tone::Good } else { Tone::Bad },
        values,
    }
}

pub(super) fn span(q: &Quote, span: PriceSpan) -> Option<&phone_core::invest::Span> {
    let per = match span {
        PriceSpan::Month => SpanPer::Month,
        PriceSpan::Half => SpanPer::Half,
        PriceSpan::Year => SpanPer::Year,
    };
    q.spans.iter().find(|s| s.per == per)
}

fn prices<'a>(l: &'a Ledger, key: &str, per: PriceSpan) -> Option<Line<'a>> {
    let card = find(l, key)?.card.as_ref()?;
    let q = card.quote.as_ref()?;
    let s = span(q, per)?;
    let values = q.closes.get(index(s.from)..)?.to_vec();
    let marks = q
        .marks
        .iter()
        .filter_map(|m| {
            let at = m.at.checked_sub(s.from)?;
            let one =
                |qty: Option<f64>, price: Option<f64>, buy| qty.and(price).map(|p| (at, p, buy));
            Some([
                one(m.buy, m.buy_price, true),
                one(m.sell, m.sell_price, false),
            ])
        })
        .flatten()
        .flatten()
        .collect();
    let (low, high) = bounds(&values)?;
    Some(Line {
        what: "Ціна",
        names: q
            .dates
            .get(index(s.from)..)?
            .iter()
            .map(|d| d.as_str().into())
            .collect(),
        unit: Unit::Price(&q.ccy),
        level: card.avg.filter(|a| (low..=high).contains(a)),
        marks,
        tone: if s.pct < 0.0 { Tone::Bad } else { Tone::Good },
        values,
    })
}

fn plan(i: &Invest) -> Option<Line<'_>> {
    let g = i.goal.as_ref()?;
    let (low, high) = bounds(&g.series)?;
    Some(Line {
        what: "Капітал за планом",
        values: g.series.clone(),
        names: (u32::from(g.from)..)
            .zip(&g.series)
            .map(|(year, _)| year.to_string().into())
            .collect(),
        unit: Unit::Uah { signed: false },
        level: g.fi.filter(|x| (low..=high).contains(x)),
        marks: Vec::new(),
        tone: Tone::Plain,
    })
}

fn line<'a>(l: &'a Ledger, of: &CurveOf) -> Option<Line<'a>> {
    let i = invest(l)?;
    let line = match of {
        CurveOf::Papers { window, profit } => papers(i, *window, *profit)?,
        CurveOf::Coins => coins(i),
        CurveOf::Price { key, span } => prices(l, key, *span)?,
        CurveOf::Goal => plan(i)?,
    };
    (line.values.len() >= 2 && line.values.len() == line.names.len()).then_some(line)
}

fn bounds(values: &[f64]) -> Option<(f64, f64)> {
    let low = values.iter().copied().reduce(f64::min)?;
    let high = values.iter().copied().reduce(f64::max)?;
    Some((low, high))
}

fn name(raw: &str, today: Date) -> String {
    Date::parse(raw).map_or_else(|| raw.into(), |d| d.day_month(today))
}

fn written(v: &View, unit: &Unit, value: f64) -> Sum {
    match unit {
        Unit::Uah { signed: true } => v.money.signed(value, tone(value)),
        Unit::Uah { signed: false } => v.money.plain(value),
        Unit::Price(ccy) => price(value, ccy),
    }
}

pub(super) fn build(l: &Ledger, now: i64, of: &CurveOf) -> Option<Curve> {
    let v = l.view(now);
    let line = line(l, of)?;
    let (low, high) = bounds(&line.values)?;
    let y = |value: f64| {
        let at = (value - low) / (high - low);
        if at.is_finite() {
            at.clamp(0.0, 1.0)
        } else {
            0.5
        }
    };
    let last = (line.values.len() - 1) as f64;
    let dots = (0u32..)
        .zip(&line.values)
        .map(|(i, value)| Dot {
            x: f64::from(i) / last,
            y: y(*value),
        })
        .collect();
    let from = name(line.names.first()?, v.today);
    let to = name(line.names.last()?, v.today);
    let went = match line.values.last().partial_cmp(&line.values.first()) {
        Some(std::cmp::Ordering::Greater) => "зростання",
        Some(std::cmp::Ordering::Less) => "падіння",
        _ => "без змін",
    };
    let signed = matches!(line.unit, Unit::Uah { signed: true });
    let ends = [low, high].map(|x| written(&v, &line.unit, x));
    Some(Curve {
        dots,
        zero: (signed && low < 0.0 && high > 0.0).then(|| y(0.0)),
        level: line.level.map(y),
        marks: line
            .marks
            .iter()
            .map(|&(at, value, buy)| CurveMark {
                at,
                y: y(value),
                buy,
            })
            .collect(),
        tone: line.tone,
        range: (!signed).then(|| {
            let [low, high] = &ends;
            phrase(|show| format!("від {} до {}", show(low), show(high)))
        }),
        spoken: format!("{}, {from} – {to}: {went}", line.what),
        from,
        to,
    })
}

/// «VWCE, KO, ETH, CSPX +2».
fn some(list: &[String]) -> String {
    let shown = list.iter().take(4).map(String::as_str).collect::<Vec<_>>();
    let rest = list.len() - shown.len();
    let shown = shown.join(", ");
    if rest > 0 {
        format!("{shown} +{rest}")
    } else {
        shown
    }
}

fn deals(l: &Ledger, of: &CurveOf, at: u32) -> Option<Phrase> {
    let i = invest(l)?;
    let mut said = Vec::new();
    match of {
        CurveOf::Papers { window: per, .. } => {
            let at = at.checked_add(window(i, *per)?.from)?;
            let m = i.marks.iter().find(|m| m.at == at)?;
            for (word, list) in [("купівля", &m.buy), ("продаж", &m.sell)] {
                if !list.is_empty() {
                    let text = format!("{word} {}", some(list));
                    said.push((text.clone(), text));
                }
            }
        }
        CurveOf::Price { key, span: per } => {
            let q = find(l, key)?.card.as_ref()?.quote.as_ref()?;
            let at = at.checked_add(span(q, *per)?.from)?;
            let m = q.marks.iter().find(|m| m.at == at)?;
            for (word, qty, cost) in [
                ("купівля", m.buy, m.buy_price),
                ("продаж", m.sell, m.sell_price),
            ] {
                if let (Some(qty), Some(cost)) = (qty, cost) {
                    let line = |q: &str| format!("{word} {q} × {}", number(cost, 2, 2, false));
                    said.push((line(&quantity(qty)), line(dots())));
                }
            }
        }
        CurveOf::Coins | CurveOf::Goal => {}
    }
    let (text, hidden): (Vec<_>, Vec<_>) = said.into_iter().unzip();
    (!text.is_empty()).then(|| Phrase {
        text: text.join(", "),
        hidden: hidden.join(", "),
    })
}

pub(super) fn point(l: &Ledger, now: i64, of: &CurveOf, at: u32) -> Option<CurvePoint> {
    let v = l.view(now);
    let line = line(l, of)?;
    Some(CurvePoint {
        title: name(line.names.get(index(at))?, v.today),
        sum: written(&v, &line.unit, *line.values.get(index(at))?),
        note: deals(l, of, at),
    })
}

fn same(text: String) -> Phrase {
    Phrase {
        hidden: text.clone(),
        text,
    }
}

fn day_moves(v: &View, now: i64, i: &Invest) -> Moves {
    let Some(d) = &i.day else {
        return Moves {
            tiles: Vec::new(),
            note: same("Цін за день ще немає. Вони можуть зʼявитися після оновлення.".into()),
        };
    };
    let date = Date::parse(&d.date);
    // Доки США не відкрились, для їхніх паперів це вчорашні торги, а для
    // європейських уже сьогоднішні: такий рух не «сьогоднішній».
    let mixed = d.points.windows(2).any(|w| match w {
        [a, b] => b.time < a.time,
        _ => false,
    });
    let title = match date {
        _ if mixed => "Останні торги".into(),
        Some(date) if date != v.today => date.day_month(v.today),
        _ => "Сьогодні".into(),
    };
    let mut tiles = vec![PortTile {
        title,
        value: v.money.signed(d.change, tone(d.change)),
    }];
    if d.base > 0.0 {
        tiles.push(PortTile {
            title: "У відсотках".into(),
            value: day_moved(d.change / d.base * 100.0),
        });
    }
    if let Some(bench) = d.bench {
        tiles.push(PortTile {
            title: format!("{} за день", i.bench),
            value: day_moved(bench),
        });
    }
    let taken =
        d.at.map_or_else(String::new, |at| format!(" Узято {}.", age(now, at)));
    let late = if mixed {
        " Частина бірж сьогодні ще не відкрилась: для них це попередній день."
    } else {
        ""
    };
    Moves {
        tiles,
        note: same(format!(
            "Ціни Yahoo кожні 5 хвилин проти закриття попереднього дня.{late}{taken}"
        )),
    }
}

pub(super) fn moves(l: &Ledger, now: i64, per: PortWindow) -> Option<Moves> {
    let v = l.view(now);
    let i = invest(l)?;
    if per == PortWindow::Day {
        return Some(day_moves(&v, now, i));
    }
    let w = window(i, per)?;
    let mut tiles = vec![PortTile {
        title: "Дохід за період".into(),
        value: v.money.signed(w.profit, tone(w.profit)),
    }];
    let mut add = |title: &str, value: Option<Sum>| {
        if let Some(value) = value {
            tiles.push(PortTile {
                title: title.into(),
                value,
            });
        }
    };
    add("Дохідність (TWR)", w.twr.map(moved));
    add("Річними", w.ann.map(moved));
    add("XIRR за весь час", w.xirr.map(moved));
    // Дрібне коливання — не просадка: межа та сама, що на Mac.
    add("Макс. просадка", w.drop.filter(|x| *x < -0.5).map(moved));
    add(
        "Sharpe (спрощений)",
        w.sharpe.map(|x| {
            let tone = match x {
                1.0.. => Tone::Good,
                x if x < 0.0 => Tone::Bad,
                _ => Tone::Plain,
            };
            open_text(number(x, 2, 2, false), tone)
        }),
    );
    add(&format!("{} за період", i.bench), w.bench.map(moved));

    let flow = v.money.plain(w.net.abs());
    let split = i.split.as_ref().filter(|_| per == PortWindow::All);
    let parts = split.map(|s| [s.papers, s.fx].map(|x| v.money.signed(x, Tone::Plain)));
    let note = phrase(|show| {
        let mut text = if w.net > 0.0 {
            format!(
                "Поповнення за період, {}, у чистий дохід і TWR не входять.",
                show(&flow)
            )
        } else if w.net < 0.0 {
            format!(
                "Зняття за період, {}, чистого доходу й TWR не зменшують.",
                show(&flow)
            )
        } else {
            "Поповнень за період не було.".to_string()
        };
        if let Some([papers, fx]) = &parts {
            text.push_str(&format!(
                " З прибутку за весь час ріст паперів — {}, курс долара — {}, за курсами НБУ на дати поповнень.",
                show(papers),
                show(fx)
            ));
        }
        text
    });
    Some(Moves { tiles, note })
}
