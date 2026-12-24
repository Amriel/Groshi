//! Валюта показу: перемикання без Mac, друга валюта й сума у валюті рахунку.

use std::sync::Arc;

use super::asked;
use super::screens::{demo, ledger, nb, snap, text};
use crate::*;

fn rows(l: &Ledger, now: i64) -> Vec<OpRow> {
    l.ops(now, asked(OpFilter::All, String::new(), Period::All))
        .days
        .into_iter()
        .flat_map(|d| d.rows)
        .collect()
}

fn row(l: &Ledger, now: i64, title: &str) -> OpRow {
    rows(l, now)
        .into_iter()
        .find(|r| r.title.starts_with(title))
        .unwrap()
}

fn papers(l: &Ledger, now: i64) -> Half {
    l.port(now).papers.unwrap()
}

fn shown_in(l: &Ledger, code: &str) -> Arc<Ledger> {
    l.shown_in(code.into())
}

#[test]
fn currencies_come_from_the_snapshot_in_its_order() {
    let (l, _) = demo();
    let got: Vec<_> = l
        .currencies()
        .into_iter()
        .map(|c| (c.code, c.sign, c.name, c.rate))
        .collect();
    let want = [
        ("UAH", "₴", "гривня", String::new()),
        ("USD", "$", "долар", nb("1_$ = 41,50_₴")),
        ("EUR", "€", "євро", nb("1_€ = 48,50_₴")),
    ];
    assert_eq!(
        got,
        want.map(|(a, b, c, d)| (a.to_string(), b.to_string(), c.to_string(), d))
    );
    assert_eq!(l.shown(), "UAH");
}

#[test]
fn switching_gives_exact_strings() {
    let (l, now) = demo();
    let h = l.home(now);
    assert_eq!(h.capital.text, nb("1_202_500_₴"));
    let alt = h.capital_alt.unwrap();
    assert_eq!(alt.text, nb("≈_28_976_$"));
    assert_eq!(alt.hidden, nb("≈_••••_$"));
    assert_eq!(alt.spoken, nb("приблизно 28_976 доларів"));
    assert_eq!(
        text(&papers(&l, now).total_alt),
        Some(nb("≈_14_549_$").as_str())
    );
    assert_eq!(
        text(&l.bills(now).total_alt),
        Some(nb("≈_2_359_$").as_str())
    );

    let usd = shown_in(&l, "USD");
    assert_eq!(usd.shown(), "USD");
    let h = usd.home(now);
    assert_eq!(h.capital.text, nb("28_976_$"));
    assert_eq!(text(&h.capital_alt), Some(nb("≈_1_202_500_₴").as_str()));
    assert_eq!(papers(&usd, now).total.text, nb("14_549_$"));
    assert_eq!(
        text(&papers(&usd, now).total_alt),
        Some(nb("≈_603_800_₴").as_str())
    );
    assert_eq!(usd.bills(now).total.text, nb("2_359_$"));
    // Рахунок клієнту лишається у власній валюті.
    assert_eq!(usd.bills(now).open[3].sum.text, nb("400_€"));

    let eur = shown_in(&usd, "EUR");
    assert_eq!(eur.home(now).capital.text, nb("24_794_€"));
    assert_eq!(
        text(&eur.home(now).capital_alt),
        Some(nb("≈_1_202_500_₴").as_str())
    );

    let back = shown_in(&eur, "UAH");
    assert_eq!(back.home(now).capital.text, nb("1_202_500_₴"));
    // Вихідна копія не міняється.
    assert_eq!(l.shown(), "UAH");
}

#[test]
fn unknown_code_is_as_on_the_mac() {
    let mut s = snap();
    s.base.ccy = "USD".into();
    s.base.k = 41.5;
    let now = s.made_at;
    let l = ledger(s);
    for code in ["", "PLN", "usd"] {
        let got = shown_in(&shown_in(&l, "EUR"), code);
        assert_eq!(got.shown(), "USD", "{code}");
        assert_eq!(got.home(now).capital.text, nb("28_976_$"), "{code}");
    }
}

#[test]
fn without_rates_there_is_no_second_currency() {
    let mut s = snap();
    s.rates.clear();
    let now = s.made_at;
    let l = ledger(s);
    let list = l.currencies();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].code, "UAH");
    assert!(shown_in(&l, "USD").home(now).capital_alt.is_none());
    assert_eq!(shown_in(&l, "USD").shown(), "UAH");
    assert!(papers(&l, now).total_alt.is_none());
    assert!(l.bills(now).total_alt.is_none());
    assert!(rows(&l, now).iter().all(|r| r.alt.is_none()));
}

#[test]
fn missing_dollar_rate_leaves_no_alt_for_hryvnia() {
    let mut s = snap();
    s.rates.retain(|r| r.ccy != "USD");
    let now = s.made_at;
    let l = ledger(s);
    assert!(l.home(now).capital_alt.is_none());
    assert_eq!(
        text(&shown_in(&l, "EUR").home(now).capital_alt),
        Some(nb("≈_1_202_500_₴").as_str())
    );
}

#[test]
fn operation_shows_second_currency_and_original() {
    let (l, now) = demo();
    let bakery = row(&l, now, "Пекарня");
    assert_eq!(text(&bakery.alt), Some(nb("≈_−3,95_$").as_str()));
    assert!(bakery.orig.is_none());
    assert_eq!(bakery.orig_label, "");
    // Рахунок уже в другій валюті: дублікат повторив би оригінал.
    let cloud = row(&l, now, "Хмарне");
    assert!(cloud.alt.is_none());
    assert_eq!(text(&cloud.orig), Some(nb("−10,00_$").as_str()));
    let music = row(&l, now, "Музика");
    assert_eq!(text(&music.alt), Some(nb("≈_−7,93_$").as_str()));
    assert_eq!(text(&music.orig), Some(nb("−6,80_€").as_str()));
    assert_eq!(music.orig_label, "Списано з рахунку");

    let mut s = snap();
    s.ops[3].orig = Some(phone_core::Orig {
        amount: 1562.0,
        ccy: "USD".into(),
    });
    let income = row(&ledger(s), now, "Nordlys");
    assert_eq!(income.orig_label, "Зараховано на рахунок");

    let usd = shown_in(&l, "USD");
    let cloud = row(&usd, now, "Хмарне");
    assert_eq!(cloud.exact.text, nb("−10,00_$"));
    assert_eq!(text(&cloud.alt), Some(nb("≈_−415,00_₴").as_str()));
    assert_eq!(text(&cloud.orig), Some(nb("−10,00_$").as_str()));
}

#[test]
fn hidden_second_sums_have_no_digits() {
    let (l, now) = demo();
    let h = l.home(now);
    let music = row(&l, now, "Музика");
    let port = papers(&l, now);
    let bills = l.bills(now);
    for s in [
        h.capital_alt.unwrap(),
        port.total_alt.unwrap(),
        bills.total_alt.unwrap(),
        music.alt.unwrap(),
        music.orig.unwrap(),
    ] {
        assert!(
            !s.hidden.chars().any(|c| c.is_ascii_digit()),
            "{}",
            s.hidden
        );
        assert!(s.hidden.contains("••••"), "{}", s.hidden);
    }
}

/// Період і валюта разом: той самий відрізок, ті самі операції, інша валюта.
#[test]
fn period_follows_the_shown_currency() {
    let (l, now) = demo();
    let usd = shown_in(&l, "USD");
    for period in [Period::Three, Period::All] {
        let (a, b) = (
            l.period_card(now, period.clone()),
            usd.period_card(now, period.clone()),
        );
        assert_eq!(a.title, b.title);
        assert!(a.exp.text.ends_with('₴') && b.exp.text.ends_with('$'));
        assert_eq!(a.cats.len(), b.cats.len());
        assert!(b.cats.iter().all(|c| c.sum.text.ends_with('$')));
        let (a, b) = (
            l.ops(now, asked(OpFilter::All, String::new(), period.clone())),
            usd.ops(now, asked(OpFilter::All, String::new(), period)),
        );
        assert_eq!(a.sum.count, b.sum.count);
        assert_eq!(a.days.len(), b.days.len());
    }
    let card = usd.period_card(now, Period::Three);
    // 150 106 ₴ за курсом 41,50.
    assert_eq!(card.exp.text, nb("3_617_$"));
}
