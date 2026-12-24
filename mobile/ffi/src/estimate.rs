//! Підсумки кошторису, поки телефон править чернетку без зв'язку. Це друга
//! копія формул шаблону (`pjUSD`, `pjTax`, `pjUAH`, `pjDays`, `invcRows`, `invcEur`),
//! тому порядок дій у `f64` тут рівно той самий: інакше суми розійшлися б в
//! останньому знаку. Обидва боки тримає `tests/fixtures/estimate.json`.

use phone_core::{Ccy, Prices, Unit};

pub(crate) struct Line {
    pub unit: Unit,
    pub rate: f64,
    pub days: f64,
    pub ot: f64,
    pub ind: f64,
}

pub(crate) struct Terms {
    /// У відсотках.
    pub tax: f64,
    /// Гривень за долар; 0 — курсу нема.
    pub usd: f64,
}

pub(crate) struct Sums {
    pub net: f64,
    pub taxed: f64,
    pub uah: f64,
    pub days: f64,
}

const NOTHING: Sums = Sums {
    net: 0.0,
    taxed: 0.0,
    uah: 0.0,
    days: 0.0,
};

/// Овертайм для поштучної роботи сенсу не має.
fn quantity(l: &Line) -> f64 {
    l.days + if l.unit == Unit::Units { 0.0 } else { l.ot }
}

fn with_tax(t: &Terms) -> f64 {
    1.0 + t.tax / 100.0
}

/// Додає рядок до вже накопиченого: дні на Mac ідуть як `(s + days) + ot`,
/// а не `s + (days + ot)`, тож готову суму рядка додавати не можна.
fn add(t: &Terms, s: Sums, l: &Line) -> Sums {
    let net = l.rate * quantity(l) + l.ind;
    let taxed = net * with_tax(t);
    Sums {
        net: s.net + net,
        taxed: s.taxed + taxed,
        uah: s.uah + taxed * t.usd,
        days: match l.unit {
            Unit::Days => s.days + l.days + l.ot,
            Unit::Units => s.days,
        },
    }
}

pub(crate) fn line(t: &Terms, l: &Line) -> Sums {
    add(t, NOTHING, l)
}

pub(crate) fn total<'a>(t: &Terms, lines: impl IntoIterator<Item = &'a Line>) -> Sums {
    lines.into_iter().fold(NOTHING, |s, l| add(t, s, l))
}

/// `Math.round` веде половину вгору, а `f64::round` — від нуля: для знижки,
/// більшої за роботу, це різна копійка.
fn js_round(v: f64) -> f64 {
    let down = v.floor();
    if v - down >= 0.5 {
        down + 1.0
    } else {
        down
    }
}

/// До копійок чи центів.
fn cents(v: f64) -> f64 {
    js_round(v * 100.0) / 100.0
}

/// Євро за долар із курсів обох до гривні. Чотири знаки — як у вікні рахунку на
/// Mac: саме цей курс людина бачить, і він іде в команді.
pub(crate) fn euro(usd: f64, eur: f64) -> Option<f64> {
    (usd > 0.0 && eur > 0.0).then(|| js_round(usd / eur * 1e4) / 1e4)
}

/// Сума рахунку, який Mac виставить із цих рядків; `eur` — курс із `euro`.
/// `None` — немає курсу валюти рахунку.
pub(crate) fn invoice<'a>(
    t: &Terms,
    lines: impl IntoIterator<Item = &'a Line>,
    ccy: Ccy,
    prices: Prices,
    eur: Option<f64>,
) -> Option<f64> {
    let mut k = match prices {
        Prices::Net => 1.0,
        Prices::WithTax => with_tax(t),
    };
    k *= match ccy {
        Ccy::Usd => 1.0,
        Ccy::Uah => Some(t.usd).filter(|usd| *usd != 0.0)?,
        Ccy::Eur => eur?,
    };
    // `k || 1` у `invcRows`.
    if k == 0.0 {
        k = 1.0;
    }
    // У євро ціна округлюється до множення: так рядок рахунку сходиться сам.
    let amount = |v: f64, q: f64| match ccy {
        Ccy::Eur => cents(cents(v * k) * q),
        Ccy::Usd | Ccy::Uah => v * q * k,
    };
    let mut total = 0.0;
    for l in lines {
        let q = quantity(l);
        if q > 0.0 && l.rate > 0.0 {
            total += amount(l.rate, q);
        }
        if l.ind != 0.0 {
            total += amount(l.ind, 1.0);
        }
    }
    Some(cents(total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const FIXTURE: &str = include_str!("../../../tests/fixtures/estimate.json");

    fn number(v: &Value, key: &str) -> f64 {
        v[key].as_f64().unwrap()
    }

    /// До біта, але `-0` і `0` — одна сума.
    fn bits(v: Option<f64>) -> Option<u64> {
        v.map(|v| if v == 0.0 { 0 } else { v.to_bits() })
    }

    #[test]
    fn shared_examples_match_the_mac() {
        let examples: Vec<Value> = serde_json::from_str(FIXTURE).unwrap();
        assert!(!examples.is_empty());
        for e in &examples {
            let name = e["name"].as_str().unwrap();
            let terms = Terms {
                tax: number(e, "tax"),
                usd: number(e, "usd"),
            };
            let lines: Vec<Line> = e["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| Line {
                    unit: serde_json::from_value(r["unit"].clone()).unwrap(),
                    rate: number(r, "rate"),
                    days: number(r, "days"),
                    ot: number(r, "ot"),
                    ind: number(r, "ind"),
                })
                .collect();
            let want = &e["want"];
            let got = total(&terms, &lines);
            for (key, got) in [
                ("net", got.net),
                ("taxed", got.taxed),
                ("uah", got.uah),
                ("days", got.days),
            ] {
                assert_eq!(
                    bits(Some(got)),
                    bits(Some(number(want, key))),
                    "{name}: {key}"
                );
            }
            let eur = euro(number(&e["fx"], "USD"), number(&e["fx"], "EUR"));
            assert_eq!(bits(eur), bits(want["eur"].as_f64()), "{name}: курс євро");
            for (key, ccy, prices) in [
                ("usd_net", Ccy::Usd, Prices::Net),
                ("usd_tax", Ccy::Usd, Prices::WithTax),
                ("uah_net", Ccy::Uah, Prices::Net),
                ("uah_tax", Ccy::Uah, Prices::WithTax),
                ("eur_net", Ccy::Eur, Prices::Net),
                ("eur_tax", Ccy::Eur, Prices::WithTax),
            ] {
                assert_eq!(
                    bits(invoice(&terms, &lines, ccy, prices, eur)),
                    bits(want["invoice"][key].as_f64()),
                    "{name}: {key}"
                );
            }
        }
    }

    #[test]
    fn a_single_line_is_a_total_of_one() {
        let terms = Terms {
            tax: 6.0,
            usd: 45.0,
        };
        let l = Line {
            unit: Unit::Units,
            rate: 50.0,
            days: 4.0,
            ot: 3.0,
            ind: 0.0,
        };
        let s = line(&terms, &l);
        assert_eq!((s.net, s.taxed, s.uah, s.days), (200.0, 212.0, 9540.0, 0.0));
    }

    #[test]
    fn halves_round_up_as_in_js() {
        assert_eq!(js_round(12.5), 13.0);
        assert_eq!(js_round(-12.5), -12.0);
        assert_eq!(js_round(-12.51), -13.0);
        assert_eq!(js_round(0.49999999999999994), 0.0);
    }
}
