//! «Інвестиції»: папери й крипта окремо. Підсумки рахує Mac; глибше — `invest`.

use phone_core::invest::{Card, DivSpan, GoalWhen, Invest, Kind};
use phone_core::Position;

use super::invest::curve::{windows, WindowTab};
use super::invest::{self, day_moved, goal, moved, open_text, quantity, share, tone};
use super::{Ledger, View};
use crate::money::{dots, number, percent, Phrase, Sum, Tone, NBSP};
use crate::when::{age, plural};

#[derive(uniffi::Record)]
pub struct Port {
    /// Копія зі старого Mac: лише список, без поділу й історії.
    pub whole: Option<Half>,
    pub papers: Option<Half>,
    pub coins: Option<Half>,
    /// Пусто — історії вартості немає.
    pub windows: Vec<WindowTab>,
    pub links: Vec<PortLink>,
    pub plats: Vec<PlatRow>,
    /// Що Mac не зміг розібрати у звіті.
    pub warn: Vec<String>,
}

#[derive(uniffi::Record)]
pub struct Half {
    pub total: Sum,
    pub total_alt: Option<Sum>,
    pub facts: Vec<Fact>,
    pub groups: Vec<PosGroup>,
}

/// «+1 190 ₴ за день»: сума й слова після неї.
#[derive(uniffi::Record)]
pub struct Fact {
    pub sum: Sum,
    pub text: String,
}

#[derive(uniffi::Record)]
pub struct PosGroup {
    pub title: String,
    pub sum: Option<Sum>,
    pub rows: Vec<PosRow>,
}

#[derive(uniffi::Record)]
pub struct PosRow {
    pub key: String,
    pub symbol: String,
    pub name: String,
    /// «40 × 144,95, 47 %».
    pub line: Phrase,
    pub sum: Option<Sum>,
    /// Прибуток грошима й відсотком.
    pub gain: Option<Sum>,
    pub day: Option<Sum>,
    /// Є картка, яку можна відкрити.
    pub opens: bool,
}

#[derive(uniffi::Enum, Clone, Copy, PartialEq, Debug)]
pub enum PortPage {
    Divs,
    Split,
    Goal,
    Taxes,
    Watch,
}

/// Рядок, що відкриває сторінку.
#[derive(uniffi::Record)]
pub struct PortLink {
    pub page: PortPage,
    pub title: String,
    pub sub: String,
    pub value: Option<Sum>,
}

#[derive(uniffi::Record)]
pub struct PlatRow {
    pub name: String,
    pub on: bool,
    pub state: String,
    pub sum: Option<Sum>,
    pub share: String,
}

fn amount(p: &Position, c: &Card) -> Phrase {
    let part = c.part.map(share);
    let with = |head: String| match &part {
        Some(part) if head.is_empty() => part.clone(),
        Some(part) => format!("{head}, {part}"),
        None => head,
    };
    let Some(qty) = c.qty else {
        let text = with(String::new());
        return Phrase {
            hidden: text.clone(),
            text,
        };
    };
    if c.kind == Kind::Cash {
        let line = |qty: &str| with(format!("{qty}{NBSP}{}", p.symbol));
        return Phrase {
            text: line(&number(qty, 2, 2, false)),
            hidden: line(dots()),
        };
    }
    let cost = c.price.map(|x| invest::price(x, &c.ccy).text);
    let line = |qty: &str| match &cost {
        Some(cost) => with(format!("{qty} × {cost}")),
        None => with(qty.into()),
    };
    Phrase {
        text: line(&quantity(qty)),
        hidden: line(dots()),
    }
}

/// «+43 700 ₴, +18,4 %»: гроші ховаються, відсоток — ні.
pub(super) fn gain(v: &View, uah: Option<f64>, pct: Option<f64>) -> Option<Sum> {
    let Some(uah) = uah else {
        return pct.map(moved);
    };
    let mut out = v.money.signed(uah, tone(uah));
    if let Some(pct) = pct.map(moved) {
        for (text, add) in [
            (&mut out.text, &pct.text),
            (&mut out.hidden, &pct.text),
            (&mut out.spoken, &pct.spoken),
        ] {
            text.push_str(", ");
            text.push_str(add);
        }
    }
    Some(out)
}

fn line(v: &View, at: usize, p: &Position) -> PosRow {
    let card = p.card.as_ref();
    PosRow {
        key: invest::key(at, p),
        symbol: p.symbol.clone(),
        name: p.name.clone(),
        line: card.map_or_else(
            || {
                let text = p.share.map_or_else(String::new, share);
                Phrase {
                    hidden: text.clone(),
                    text,
                }
            },
            |c| amount(p, c),
        ),
        sum: p.value.map(|x| v.money.plain(x)),
        gain: gain(v, card.and_then(|c| c.gain), p.total_pct),
        day: p.day_pct.map(day_moved),
        opens: card.is_some(),
    }
}

/// Групи в порядку Mac, у групі — дорожчі перші.
fn groups(l: &Ledger, v: &View, crypto: bool) -> Vec<PosGroup> {
    let mine = |kind: Kind| {
        let mut list: Vec<_> = l
            .snap
            .positions
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                // Без картки виду не знаємо, але позиція зникнути не має.
                p.card
                    .as_ref()
                    .map_or((false, Kind::Stock), |c| (c.crypto, c.kind))
                    == (crypto, kind)
            })
            .collect();
        list.sort_by(|a, b| {
            let worth = |p: &Position| p.value.unwrap_or(-1.0);
            worth(b.1).total_cmp(&worth(a.1))
        });
        list
    };
    [Kind::Stock, Kind::Etf, Kind::Crypto, Kind::Cash]
        .into_iter()
        .filter_map(|kind| {
            let list = mine(kind);
            let total: f64 = list.iter().filter_map(|(_, p)| p.value).sum();
            let title = match (kind, crypto) {
                (Kind::Stock, _) => "Акції",
                (Kind::Etf, _) => "ETF",
                (Kind::Crypto, _) => "Монети",
                (Kind::Cash, true) => "Стейбли",
                (Kind::Cash, false) => "Гроші",
            };
            (!list.is_empty()).then(|| PosGroup {
                title: title.into(),
                sum: Some(v.money.plain(total)),
                rows: list.into_iter().map(|(at, p)| line(v, at, p)).collect(),
            })
        })
        .collect()
}

fn half(v: &View, total: f64, facts: Vec<Fact>, groups: Vec<PosGroup>, keep: bool) -> Option<Half> {
    (keep || !groups.is_empty()).then(|| Half {
        total: v.money.plain(total),
        total_alt: v.money.alt(total),
        facts,
        groups,
    })
}

fn fact(sum: Sum, text: impl Into<String>) -> Fact {
    Fact {
        sum,
        text: text.into(),
    }
}

/// Частка половини, коли є обидві.
fn part(value: f64, i: &Invest) -> Option<Fact> {
    let total = i.sec + i.cry;
    (i.sec > 0.0 && i.cry > 0.0).then(|| {
        let text = share(value / total * 100.0);
        fact(open_text(text, Tone::Plain), "портфеля")
    })
}

/// `keep` — є що показати й без позицій: паперів уже немає, а податки, дивіденди чи
/// список спостереження лишилися. Mac тримає їх на тій самій половині.
fn papers(l: &Ledger, v: &View, i: &Invest, keep: bool) -> Option<Half> {
    let mut facts = Vec::new();
    if let Some(day) = l.snap.capital.inv_day {
        facts.push(fact(v.money.signed(day, tone(day)), "за день"));
    }
    if let Some(c) = &i.cost {
        let pct = percent(c.pct, true);
        facts.push(fact(
            v.money.signed(c.gain, tone(c.gain)),
            format!("прибутку, {pct}"),
        ));
        facts.push(fact(v.money.plain(c.invested), "вкладено"));
    }
    facts.extend(part(i.sec, i));
    half(v, i.sec, facts, groups(l, v, false), keep)
}

fn coins(l: &Ledger, v: &View, i: &Invest) -> Option<Half> {
    let mut facts = Vec::new();
    if i.stables > 0.0 {
        facts.push(fact(v.money.plain(i.coins), "у монетах"));
        facts.push(fact(v.money.plain(i.stables), "у стейблах"));
    }
    facts.extend(part(i.cry, i));
    half(v, i.cry, facts, groups(l, v, true), false)
}

fn links(v: &View, i: &Invest) -> Vec<PortLink> {
    let mut out = Vec::new();
    let mut add = |page, title: &str, sub: String, value| {
        out.push(PortLink {
            page,
            title: title.into(),
            sub,
            value,
        });
    };
    if !i.div_months.is_empty() || !i.div_next.is_empty() || i.div_year > 0.0 {
        let next = i.div_next.iter().find_map(|n| {
            let day = invest::ahead(&n.date, v)?.day_month(v.today);
            Some(format!("далі {} {day}", n.symbol))
        });
        // Те саме число, що зустріне на сторінці. `div12` рахує 365 днів, а не
        // місяці: поруч із «12М» дві різні суми виглядали б помилкою.
        let year = i
            .divs
            .iter()
            .find(|w| w.per == DivSpan::Year && w.total > 0.0);
        let past = if year.is_some() {
            "за 12 місяців"
        } else {
            "за 12 місяців виплат не було"
        };
        let sub = next.map_or_else(|| past.into(), |next| format!("{past}, {next}"));
        add(
            PortPage::Divs,
            "Дивіденди",
            sub,
            year.map(|w| v.money.plain(w.total)),
        );
    }
    if let Some(top) = i.by_pos.first() {
        let part = open_text(share(top.pct), Tone::Plain);
        let sub = format!("найбільше {}", top.name);
        add(PortPage::Split, "Розподіл", sub, Some(part));
    }
    if let Some(g) = &i.goal {
        let sub = match g.when {
            GoalWhen::At => goal::when(g).unwrap_or_default(),
            GoalWhen::Done => "досягнуто".into(),
            GoalWhen::Never => "за цих внесків не досяжна".into(),
        };
        let done = open_text(share(g.done), Tone::Plain);
        add(PortPage::Goal, "Ціль", sub, Some(done));
    }
    if let Some(t) = i.taxes.first() {
        let sub = format!("орієнтовно за {} рік", t.year);
        add(
            PortPage::Taxes,
            "Податки",
            sub,
            Some(v.money.plain(t.total)),
        );
    }
    if !i.watch.is_empty() {
        let near: Vec<_> = i
            .watch
            .iter()
            .filter(|w| w.gap.is_some_and(|g| g <= 0.0))
            .map(|w| w.symbol.as_str())
            .collect();
        let n = u64::try_from(i.watch.len()).unwrap_or(u64::MAX);
        let sub = if near.is_empty() {
            format!("{n} {}", plural(n, "папір", "папери", "паперів"))
        } else {
            format!("досягли цілі: {}", near.join(", "))
        };
        add(PortPage::Watch, "Стежу", sub, None);
    }
    out
}

fn plats(v: &View, i: &Invest, now: i64) -> Vec<PlatRow> {
    i.plats
        .iter()
        .map(|p| PlatRow {
            name: p.name.clone(),
            on: p.on,
            state: match p.at {
                _ if !p.on => "не підключено".into(),
                Some(at) => format!("оновлено {}", age(now, at)),
                None => "підключено".into(),
            },
            sum: (p.sum > 0.0).then(|| v.money.plain(p.sum)),
            share: format!("{} портфеля", share(p.pct)),
        })
        .collect()
}

/// Список зі старого знімка: без видів, тож одною групою.
fn whole(l: &Ledger, v: &View) -> Option<Half> {
    let c = &l.snap.capital;
    let day = c
        .inv_day
        .map(|x| fact(v.money.signed(x, tone(x)), "папери за день"));
    let rows: Vec<_> = l
        .snap
        .positions
        .iter()
        .enumerate()
        .map(|(at, p)| line(v, at, p))
        .collect();
    c.inv.map(|total| Half {
        total: v.money.plain(total),
        total_alt: v.money.alt(total),
        facts: day.into_iter().collect(),
        groups: vec![PosGroup {
            title: "Позиції".into(),
            sum: None,
            rows,
        }],
    })
}

pub(super) fn build(l: &Ledger, now: i64) -> Port {
    let v = l.view(now);
    let Some(i) = invest::invest(l) else {
        return Port {
            whole: whole(l, &v),
            papers: None,
            coins: None,
            windows: Vec::new(),
            links: Vec::new(),
            plats: Vec::new(),
            warn: Vec::new(),
        };
    };
    let (windows, links) = (windows(i), links(&v, i));
    Port {
        whole: None,
        papers: papers(l, &v, i, !(windows.is_empty() && links.is_empty())),
        coins: coins(l, &v, i),
        windows,
        links,
        plats: plats(&v, i, now),
        warn: i.warn.clone(),
    }
}
