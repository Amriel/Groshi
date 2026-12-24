//! Відкритий знімок. Swift бачить його лише як непрозорий об'єкт.

pub(crate) mod advisor;
pub(crate) mod bills;
pub(crate) mod card;
pub(crate) mod debts;
pub(crate) mod edit;
pub(crate) mod fop;
pub(crate) mod home;
pub(crate) mod invest;
pub(crate) mod more;
pub(crate) mod ops;
pub(crate) mod pays;
pub(crate) mod port;
pub(crate) mod projects;
pub(crate) mod status;
pub(crate) mod subs;

#[cfg(any(test, feature = "demo"))]
pub(crate) mod demo;
#[cfg(feature = "demo")]
pub(crate) mod demo_mac;

use std::collections::HashMap;
use std::sync::Arc;

use crate::money::{sum, symbol, usable, Cents, Money, Tone, NBSP};
use crate::when::Date;

#[derive(uniffi::Object)]
pub struct Ledger {
    pub(crate) snap: Arc<phone_core::Snapshot>,
    /// Валюта показу: лише лінза, числа знімка в гривні.
    pub(crate) show: phone_core::Base,
    pub(crate) saved_at: i64,
    pub(crate) stale: bool,
}

/// Валюта, яку можна вибрати.
#[derive(uniffi::Record)]
pub struct Currency {
    pub code: String,
    pub sign: String,
    pub name: String,
    /// «1 $ = 41,50 ₴»; для гривні порожній.
    pub rate: String,
}

fn currency(code: &str, k: f64) -> Currency {
    let sign = symbol(code);
    let name = match code {
        "UAH" => "гривня",
        "USD" => "долар",
        "EUR" => "євро",
        other => other,
    };
    let rate = if code == "UAH" {
        String::new()
    } else {
        let uah = sum(k, "UAH", Cents::Always, false, Tone::Plain).text;
        format!("1{NBSP}{sign} = {uah}")
    };
    Currency {
        code: code.into(),
        sign: sign.into(),
        name: name.into(),
        rate,
    }
}

/// Те, що потрібно кожному екрану.
pub(crate) struct View<'a> {
    pub money: Money<'a>,
    pub today: Date,
    slots: HashMap<&'a str, u8>,
}

impl View<'_> {
    /// Правило `catSlots` на Mac: місце в категоріях поточного місяця, для решти — за кодами назви.
    pub fn slot(&self, cat: &str) -> u8 {
        self.slots.get(cat).copied().unwrap_or_else(|| {
            let sum: u64 = cat.chars().map(|c| u64::from(u32::from(c))).sum();
            slot_at(sum)
        })
    }
}

fn slot_at(i: u64) -> u8 {
    u8::try_from(i % 8).unwrap_or(0) + 1
}

impl Ledger {
    /// Відкриває знімок у тій валюті, що вибрана на Mac.
    pub(crate) fn new(snap: phone_core::Snapshot, saved_at: i64, stale: bool) -> Self {
        Ledger {
            show: snap.base.clone(),
            snap: Arc::new(snap),
            saved_at,
            stale,
        }
    }

    pub(crate) fn view(&self, now: i64) -> View<'_> {
        let slots = (0u64..)
            .zip(&self.snap.cats)
            .map(|(i, c)| (c.name.as_str(), slot_at(i)))
            .collect();
        View {
            money: Money::new(&self.show, &self.snap.rates),
            today: Date::at(now, self.snap.utc_min),
            slots,
        }
    }

    /// День, на який зняті числа.
    pub(crate) fn made_day(&self) -> Date {
        Date::at(self.snap.made_at, self.snap.utc_min)
    }

    /// Переведений назад годинник телефона не робить старе свіжим: раніше за
    /// сам знімок «зараз» не буває.
    pub(crate) fn not_before(&self, now: i64) -> i64 {
        now.max(self.snap.made_at)
    }

    /// Дані не можуть бути молодшими за мить, коли телефон їх отримав: це
    /// страхує від годинника Mac, що спішить.
    pub(crate) fn data_at(&self) -> i64 {
        self.snap.made_at.min(self.saved_at)
    }
}

// Вручну: всередині суми й назви.
impl std::fmt::Debug for Ledger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ledger(…)")
    }
}

/// `now` — unix-секунди телефона: власного годинника для екранів тут немає.
#[uniffi::export]
impl Ledger {
    /// У порядку знімка; без курсів — лише валюта Mac.
    pub fn currencies(&self) -> Vec<Currency> {
        let list: Vec<_> = self
            .snap
            .rates
            .iter()
            .filter(|r| usable(r.k))
            .map(|r| currency(&r.ccy, r.k))
            .collect();
        if list.is_empty() {
            vec![currency(&self.snap.base.ccy, self.snap.base.k)]
        } else {
            list
        }
    }

    /// Код поточної валюти показу.
    pub fn shown(&self) -> String {
        self.show.ccy.clone()
    }

    /// Та сама копія в іншій валюті; невідомий код — як на Mac.
    pub fn shown_in(&self, code: String) -> Arc<Ledger> {
        let base = &self.snap.base;
        let show = self
            .snap
            .rates
            .iter()
            .find(|r| r.ccy == code && r.ccy != base.ccy && usable(r.k))
            .map_or_else(
                || base.clone(),
                |r| phone_core::Base {
                    ccy: r.ccy.clone(),
                    k: r.k,
                },
            );
        Arc::new(Ledger {
            snap: Arc::clone(&self.snap),
            show,
            saved_at: self.saved_at,
            stale: self.stale,
        })
    }

    pub fn home(&self, now: i64) -> home::Home {
        home::build(self, self.not_before(now))
    }

    pub fn ops_span(&self) -> ops::OpsSpan {
        ops::span(self)
    }

    /// Місяць календаря; `None` — поточний.
    pub fn pay_month(&self, now: i64, ym: Option<String>) -> pays::PayMonth {
        pays::build(self, self.not_before(now), ym.as_deref())
    }

    pub fn regulars(&self, now: i64) -> subs::Regulars {
        subs::build(self, self.not_before(now))
    }

    pub fn regular_card(&self, now: i64, key: String) -> Option<subs::RegularCard> {
        subs::card(self, self.not_before(now), &key)
    }

    pub fn port(&self, now: i64) -> port::Port {
        port::build(self, self.not_before(now))
    }

    pub fn bills(&self, now: i64) -> bills::Bills {
        bills::build(self, self.not_before(now))
    }

    pub fn debts(&self, now: i64) -> debts::Debts {
        debts::build(self, self.not_before(now))
    }

    /// Вкладка «Порадник».
    pub fn advisor(&self, now: i64) -> advisor::AdvisorView {
        advisor::build(self, self.not_before(now))
    }

    pub fn chat(&self, id: String, now: i64) -> Option<advisor::ChatView> {
        // Від часу в розмові поки нічого не залежить; `now` — як у решти екранів.
        let _ = now;
        advisor::chat(self, &id)
    }

    pub fn fop(&self, now: i64) -> Option<fop::FopCard> {
        fop::build(self, self.not_before(now))
    }

    pub fn status(&self, now: i64, reach: status::Reach) -> status::Status {
        status::build(self, now, reach)
    }
}
