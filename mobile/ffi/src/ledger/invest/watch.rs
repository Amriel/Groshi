//! Папери, за якими стежать до купівлі.

use phone_core::invest::Watch;

use super::{day_moved, invest, open_text, price};
use crate::ledger::Ledger;
use crate::money::{number, percent, Sum, Tone, NBSP};

#[derive(uniffi::Record)]
pub struct WatchRow {
    pub symbol: String,
    pub name: String,
    /// «52 тижні: 399,00 – 502,01»; може бути порожнє.
    pub range: String,
    pub price: Option<Sum>,
    pub day: Option<Sum>,
    pub target: Option<Sum>,
}

fn row(w: &Watch) -> WatchRow {
    let plain = |x: f64| number(x, 2, 2, false);
    WatchRow {
        symbol: w.symbol.clone(),
        name: w.name.clone(),
        range: w.low.zip(w.high).map_or_else(String::new, |(low, high)| {
            format!("52 тижні: {}{NBSP}– {}", plain(low), plain(high))
        }),
        price: w.price.map(|x| price(x, &w.ccy)),
        day: w.day_pct.map(day_moved),
        target: w.target.map(|t| match w.gap {
            Some(gap) if gap <= 0.0 => open_text(format!("нижче цілі {}", plain(t)), Tone::Good),
            Some(gap) => open_text(
                format!("до цілі {} ще {}", plain(t), percent(-gap, false)),
                Tone::Plain,
            ),
            None => open_text(format!("ціль {}", plain(t)), Tone::Plain),
        }),
    }
}

pub(super) fn build(l: &Ledger) -> Vec<WatchRow> {
    invest(l)
        .map(|i| i.watch.iter().map(row).collect())
        .unwrap_or_default()
}
