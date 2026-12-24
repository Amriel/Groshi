//! Вік даних угорі екранів і в налаштуваннях.

use super::home::{Alert, AlertKind};
use super::Ledger;
use crate::when::{age, span};

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq)]
pub enum Reach {
    Trying,
    Ok,
    Offline,
}

#[derive(uniffi::Record)]
pub struct Status {
    pub bank: Fresh,
    pub port: Fresh,
    pub bills: Fresh,
    pub mac: Fresh,
    pub sources: Vec<Source>,
    pub auto: String,
}

#[derive(uniffi::Record)]
pub struct Fresh {
    pub text: String,
    pub warn: bool,
}

#[derive(uniffi::Record)]
pub struct Source {
    pub name: String,
    pub age: String,
    pub warn: bool,
}

const HOUR: i64 = 3600;
/// Розбіжність годинників телефона й Mac, яку ще не вважаємо відставанням.
const CLOCK_DRIFT: i64 = 300;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Bank,
    Broker,
    Binance,
    Quotes,
    Fx,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Bank => "Monobank",
            Kind::Broker => "Брокер",
            Kind::Binance => "Binance",
            Kind::Quotes => "Ціни",
            Kind::Fx => "Курс",
        }
    }

    /// Старше за це — застаріле. Ціни Mac бере лише в торгові години, тож із
    /// вечора пʼятниці до понеділка минає 65 годин.
    fn limit(self) -> i64 {
        match self {
            Kind::Bank | Kind::Binance => 24 * HOUR,
            Kind::Fx => 48 * HOUR,
            Kind::Broker | Kind::Quotes => 72 * HOUR,
        }
    }

    fn title(self, span: &str) -> String {
        match self {
            Kind::Bank => format!("Банк не оновлювався {span}"),
            Kind::Broker => format!("Брокер не оновлювався {span}"),
            Kind::Binance => format!("Binance не оновлювався {span}"),
            Kind::Quotes => format!("Ціни не оновлювалися {span}"),
            Kind::Fx => format!("Курс не оновлювався {span}"),
        }
    }

    fn consequence(self) -> &'static str {
        match self {
            Kind::Bank => "Операції можуть бути неповними",
            Kind::Fx => "Суми у валюті можуть бути неточними",
            Kind::Broker | Kind::Binance | Kind::Quotes => "Портфель може бути неточним",
        }
    }

    fn stale(self, now: i64, at: i64) -> bool {
        now.saturating_sub(at) > self.limit()
    }
}

/// Лише підключені джерела.
fn connected(l: &Ledger) -> impl Iterator<Item = (Kind, i64)> {
    let s = &l.snap.sources;
    [
        (Kind::Bank, s.mono),
        (Kind::Broker, s.ibkr),
        (Kind::Binance, s.binance),
        (Kind::Quotes, s.quotes),
        (Kind::Fx, s.fx),
    ]
    .into_iter()
    .filter_map(|(kind, at)| Some((kind, at?)))
}

fn stale_title(kind: Kind, now: i64, at: i64) -> String {
    kind.title(&span(now, at).unwrap_or_default())
}

pub(super) fn alerts(l: &Ledger, now: i64) -> Vec<Alert> {
    connected(l)
        .filter(|(kind, at)| kind.stale(now, *at))
        .map(|(kind, at)| Alert {
            kind: AlertKind::Source,
            title: stale_title(kind, now, at),
            sub: kind.consequence().into(),
            sum: None,
        })
        .collect()
}

fn fresh(text: String, warn: bool) -> Fresh {
    Fresh { text, warn }
}

pub(super) fn build(l: &Ledger, clock: i64, reach: Reach) -> Status {
    // Відставання видно лише з показів самого годинника, до `not_before`.
    let behind = clock.saturating_add(CLOCK_DRIFT) < l.saved_at;
    let now = l.not_before(clock);
    let data = age(now, l.data_at());
    // Коли самі дані з Mac давні, вік окремих джерел лише збив би з толку.
    let trouble = if reach == Reach::Offline && behind {
        Some("Mac не відповідає. Годинник iPhone відстає".into())
    } else if reach == Reach::Offline {
        Some(format!("Mac не відповідає. Дані {data}"))
    } else if l.stale {
        Some(format!("Mac не оновив знімок. Дані {data}"))
    } else {
        None
    };
    let head = |own: Fresh| match &trouble {
        Some(text) => fresh(text.clone(), true),
        None => own,
    };
    let at = |wanted: Kind| connected(l).find(|(k, _)| *k == wanted).map(|(_, at)| at);
    let plain = || fresh(format!("Дані {data}"), false);

    let bank = at(Kind::Bank).map_or_else(plain, |t| {
        fresh(format!("Банк: {}", age(now, t)), Kind::Bank.stale(now, t))
    });
    let port = connected(l)
        .filter(|(k, _)| matches!(k, Kind::Broker | Kind::Binance | Kind::Quotes))
        .find(|(k, t)| k.stale(now, *t))
        .map(|(k, t)| fresh(stale_title(k, now, t), true))
        .or_else(|| at(Kind::Quotes).map(|t| fresh(format!("Ціни: {}", age(now, t)), false)))
        .unwrap_or_else(plain);
    let mac = match reach {
        Reach::Trying => fresh("перевіряємо".into(), false),
        Reach::Ok => fresh("на звʼязку".into(), false),
        Reach::Offline => fresh("не відповідає".into(), true),
    };
    let every = l.snap.sources.auto_sync_min;
    Status {
        bank: head(bank),
        port: head(port),
        bills: head(plain()),
        mac,
        sources: connected(l)
            .map(|(k, t)| Source {
                name: k.name().into(),
                age: age(now, t),
                warn: k.stale(now, t),
            })
            .collect(),
        auto: if every == 0 {
            "вимкнене".into()
        } else {
            format!("кожні {every} хв")
        },
    }
}
