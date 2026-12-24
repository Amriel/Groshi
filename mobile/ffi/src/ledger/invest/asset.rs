//! Сторінка позиції: ціна, моє, показники, думка й журнал брокера.

use phone_core::invest::{Card, Deal, DealKind, Kind, Quote};
use phone_core::Position;

use super::curve::{span, PriceSpan};
use super::{day_moved, find, moved, own, price, quantity, share};
use crate::ledger::card::{money_row, row, CardRow};
use crate::ledger::port::gain;
use crate::ledger::{Ledger, View};
use crate::money::{dots, number, percent, sum, symbol, Cents, Phrase, Sum, Tone, NBSP};
use crate::when::{plural, Date};

#[derive(uniffi::Record)]
pub struct Asset {
    pub symbol: String,
    pub name: String,
    pub price: Option<Sum>,
    /// Пусто — історії ціни немає.
    pub spans: Vec<SpanTab>,
    /// «середня ціна входу 122,43 €».
    pub average: Option<String>,
    pub mine: Vec<CardRow>,
    pub facts: Vec<CardRow>,
    pub thesis: Option<String>,
    pub deals: Vec<DealRow>,
}

#[derive(uniffi::Record)]
pub struct SpanTab {
    pub span: PriceSpan,
    pub title: String,
    pub change: Sum,
    /// «за місяць».
    pub over: String,
}

#[derive(uniffi::Record)]
pub struct DealRow {
    pub title: String,
    /// «24 серпня 2025, 4 × 143,60».
    pub line: Phrase,
    /// Може бути порожня. У купівлі й продажу там комісія — моя сума, її ховає око.
    pub note: Phrase,
    pub sum: Option<Sum>,
    /// Результат продажу.
    pub result: Option<Sum>,
}

fn spans(q: &Quote) -> Vec<SpanTab> {
    [
        (PriceSpan::Month, "1М", "за місяць"),
        (PriceSpan::Half, "6М", "за пів року"),
        (PriceSpan::Year, "Рік", "за рік"),
    ]
    .into_iter()
    .filter_map(|(per, title, over)| {
        Some(SpanTab {
            span: per,
            title: title.into(),
            change: moved(span(q, per)?.pct),
            over: over.into(),
        })
    })
    .collect()
}

fn times(n: u32) -> String {
    format!("{n} {}", plural(n.into(), "раз", "рази", "разів"))
}

fn same(label: &str, value: &Sum) -> CardRow {
    let mut out = row(label, value.text.as_str());
    out.spoken.clone_from(&value.spoken);
    out
}

fn mine(v: &View, p: &Position, c: &Card) -> Vec<CardRow> {
    let mut rows = Vec::new();
    if let Some(value) = p.value {
        rows.push(money_row("Вартість", "", &v.money.plain(value), ""));
    }
    if let Some(qty) = c.qty {
        let cash = c.kind == Kind::Cash;
        let text = if cash {
            format!("{}{NBSP}{}", number(qty, 2, 2, false), p.symbol)
        } else {
            quantity(qty)
        };
        let mut line = row(
            if cash {
                "Залишок"
            } else {
                "Кількість"
            },
            text,
        );
        line.hidden = dots().into();
        rows.push(line);
    }
    if let Some(part) = c.part {
        let of = if c.crypto {
            "крипти"
        } else {
            "паперів"
        };
        rows.push(row("Частка", format!("{} {of}", share(part))));
    }
    if let Some(gain) = gain(v, c.gain, p.total_pct) {
        rows.push(money_row("Прибуток", "", &gain, ""));
    }
    if let Some(day) = p.day_pct {
        rows.push(same("За день", &day_moved(day)));
    }
    if let Some(avg) = c.avg.filter(|_| c.kind != Kind::Cash) {
        rows.push(same("Середня ціна входу", &price(avg, &c.ccy)));
    }
    if c.buys > 0 {
        let before = format!("{} на ", times(c.buys));
        rows.push(money_row("Куплено", &before, &own(c.bought, &c.ccy), ""));
    }
    if c.sells > 0 {
        let before = format!("{} на ", times(c.sells));
        rows.push(money_row("Продано", &before, &own(c.sold, &c.ccy), ""));
        if c.realized != 0.0 {
            let result = sum(c.realized, &c.ccy, Cents::Always, true, Tone::Plain);
            rows.push(money_row("Результат продажів", "", &result, ""));
        }
    }
    if c.divs != 0.0 {
        let after = c.div_pct.map_or_else(String::new, |x| {
            // За весь журнал, а не за рік: «на рік» тут росло б із кожною виплатою.
            format!(", {} від вартості", percent(x, false))
        });
        rows.push(money_row("Дивіденди", "", &own(c.divs, &c.ccy), &after));
    }
    if c.div_tax != 0.0 {
        rows.push(money_row(
            "Утримано податку",
            "",
            &own(c.div_tax, &c.ccy),
            "",
        ));
    }
    rows
}

/// «265,4 млрд $».
fn large(value: f64, ccy: &str) -> String {
    let (value, word) = match value {
        1e12.. => (value / 1e12, "трлн"),
        1e9.. => (value / 1e9, "млрд"),
        1e6.. => (value / 1e6, "млн"),
        _ => return number(value, 0, 0, false),
    };
    let text = format!("{} {word}", number(value, 0, 1, false));
    match symbol(ccy) {
        "" => text,
        sign => format!("{text}{NBSP}{sign}"),
    }
}

fn facts(v: &View, q: &Quote) -> Vec<CardRow> {
    let ccy = &q.ccy;
    let range = |low: Option<f64>, high: Option<f64>| {
        let [low, high] = [low?, high?].map(|x| number(x, 2, 2, false));
        Some(format!("{low} – {high}"))
    };
    let cost = |x: f64| price(x, ccy).text;
    let pay = q.pay.as_deref().and_then(|d| super::ahead(d, v)).map(|d| {
        let day = d.day_month(v.today);
        if q.pay_ex {
            format!("{day}, екс-дата")
        } else {
            day
        }
    });
    let yearly = q.div_rate.map(|rate| {
        let pct = q
            .div_pct
            .map_or_else(String::new, |x| format!(", {}", percent(x, false)));
        format!("{}{pct}", cost(rate))
    });
    [
        ("Попереднє закриття", q.prev.map(cost)),
        ("Діапазон дня", range(q.day_low, q.day_high)),
        ("За 52 тижні", range(q.low, q.high)),
        ("Обсяг за день", q.volume.map(|x| large(x, "XXX"))),
        ("P/E", q.pe.map(|x| number(x, 0, 1, false))),
        ("Капіталізація", q.cap.map(|x| large(x, ccy))),
        ("EPS", q.eps.map(cost)),
        ("Дивіденди на рік", yearly),
        (
            "Дивіденди на вкладене",
            q.div_on_cost.map(|x| percent(x, false)),
        ),
        ("Наступна виплата", pay),
    ]
    .into_iter()
    .filter_map(|(label, text)| Some(row(label, text?)))
    .collect()
}

/// «комісія 1.25» → «комісія ••••».
fn covered(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut number = false;
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        if c.is_ascii_digit() {
            if !number {
                out.push_str(dots());
            }
            number = true;
        } else {
            // «1.25» — одне число, а кома в «1.25, лот 3» вже ні.
            let inside = matches!(c, '.' | ',') && rest.peek().is_some_and(char::is_ascii_digit);
            if !(number && inside) {
                number = false;
                out.push(c);
            }
        }
    }
    out
}

fn deal(v: &View, d: &Deal) -> DealRow {
    let title = match d.kind {
        DealKind::Buy => "Купівля",
        DealKind::Sell => "Продаж",
        DealKind::Div => "Дивіденди",
        DealKind::Tax => "Податок",
        DealKind::Fee => "Комісія",
        DealKind::Deposit => "Поповнення",
        DealKind::Withdraw => "Зняття",
        DealKind::Interest => "Відсотки",
    };
    let day = Date::parse(&d.date).map_or_else(|| d.date.clone(), |x| x.day_month(v.today));
    let line = |qty: &str| match d.price {
        Some(cost) => format!("{day}, {qty} × {}", number(cost, 2, 2, false)),
        None => format!("{day}, {qty}"),
    };
    let signed = |x: f64, tone| sum(x, &d.ccy, Cents::Always, true, tone);
    DealRow {
        title: title.into(),
        line: match d.qty {
            Some(qty) => Phrase {
                text: line(&quantity(qty)),
                hidden: line(dots()),
            },
            None => Phrase {
                text: day.clone(),
                hidden: day,
            },
        },
        note: {
            let text = d.note.clone().unwrap_or_default();
            let open = matches!(d.kind, DealKind::Div | DealKind::Tax);
            Phrase {
                hidden: if open { text.clone() } else { covered(&text) },
                text,
            }
        },
        sum: d.amount.map(|x| {
            // Як на Mac: колір — лише там, де гроші прийшли чи пішли без обміну на папери.
            let tone = match d.kind {
                DealKind::Div | DealKind::Tax => super::tone(x),
                _ => Tone::Plain,
            };
            signed(x, tone)
        }),
        result: d.result.map(|x| signed(x, super::tone(x))),
    }
}

pub(super) fn build(l: &Ledger, now: i64, key: &str) -> Option<Asset> {
    let v = l.view(now);
    let p = find(l, key)?;
    let c = p.card.as_ref()?;
    let q = c.quote.as_ref();
    let cost = q
        .map(|q| price(q.price, &q.ccy))
        .or_else(|| c.price.map(|x| price(x, &c.ccy)));
    Some(Asset {
        symbol: p.symbol.clone(),
        name: p.name.clone(),
        price: cost,
        spans: q.map(spans).unwrap_or_default(),
        average: c
            .avg
            .map(|x| format!("середня ціна входу {}", price(x, &c.ccy).text)),
        mine: mine(&v, p, c),
        facts: q.map(|q| facts(&v, q)).unwrap_or_default(),
        thesis: c.thesis.clone(),
        deals: c.deals.iter().map(|d| deal(&v, d)).collect(),
    })
}
