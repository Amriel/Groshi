//! «Інвестиції»: рядки, графіки й сторінки на `demo.json`.

use phone_core::invest::{DealKind, DivSpan};

use super::screens::{demo, ledger, nb, snap, text};
use crate::*;

const WINDOWS: [PortWindow; 7] = [
    PortWindow::Day,
    PortWindow::Month,
    PortWindow::Quarter,
    PortWindow::Half,
    PortWindow::ThisYear,
    PortWindow::Year,
    PortWindow::All,
];

/// Обходить усі сторінки; повертає суми, які ховає око, і речення з ними.
pub(super) fn sums(l: &Ledger, now: i64) -> (Vec<Sum>, Vec<Phrase>) {
    let (mut sums, mut phrases) = (Vec::new(), Vec::new());
    let p = l.port(now);
    let halves = p.whole.into_iter().chain(p.papers).chain(p.coins);
    let mut keys = Vec::new();
    for h in halves {
        sums.push(h.total);
        sums.extend(h.total_alt);
        sums.extend(h.facts.into_iter().map(|f| f.sum));
        for g in h.groups {
            sums.extend(g.sum);
            for r in g.rows {
                sums.extend(r.sum);
                keys.push(r.key);
            }
        }
    }
    let mut curves = vec![CurveOf::Coins, CurveOf::Goal];
    for window in WINDOWS {
        curves.extend([true, false].map(|profit| CurveOf::Papers { window, profit }));
        if let Some(m) = l.port_moves(now, window) {
            sums.extend(m.tiles.into_iter().map(|t| t.value));
            phrases.push(m.note);
        }
    }
    for key in keys {
        for span in [PriceSpan::Month, PriceSpan::Half, PriceSpan::Year] {
            curves.push(CurveOf::Price {
                key: key.clone(),
                span,
            });
        }
        if let Some(a) = l.asset(now, key) {
            sums.extend(
                a.deals
                    .into_iter()
                    .flat_map(|d| [d.sum, d.result])
                    .flatten(),
            );
        }
    }
    for of in curves {
        for at in [0, 7, u32::MAX] {
            let point = l.curve_point(now, of.clone(), at);
            sums.extend(point.map(|p| p.sum));
        }
        phrases.extend(l.curve(now, of).and_then(|c| c.range));
    }
    if let Some(d) = l.divs(now) {
        for w in d.windows {
            sums.push(w.total);
            sums.extend(w.facts.into_iter().map(|f| f.sum));
            sums.extend(w.who.into_iter().map(|b| b.sum));
            for b in w.bars {
                let m = l.div_month(now, b.ym).unwrap();
                sums.push(m.sum);
                sums.extend(m.rows.into_iter().map(|r| r.sum));
            }
        }
        sums.extend(d.next.into_iter().map(|n| n.sum));
        phrases.extend(d.ahead);
    }
    if let Some(s) = l.port_split(now) {
        let bars = s.tabs.into_iter().flat_map(|t| t.bars);
        sums.extend(bars.map(|b| b.sum));
        sums.extend(s.steps.into_iter().map(|s| s.sum));
    }
    if let Some(g) = l.goal(now) {
        phrases.extend([g.target, g.horizon_text]);
    }
    if let Some(t) = l.taxes(now) {
        for y in t.years {
            sums.push(y.total);
            sums.extend(y.rows.into_iter().map(|r| r.sum));
        }
        sums.extend(t.realized.into_iter().map(|b| b.sum));
    }
    l.watch();
    // Відсотки й біржові ціни нічого про мої гроші не кажуть.
    sums.retain(|s| s.text != s.hidden);
    (sums, phrases)
}

fn asset(l: &Ledger, now: i64, symbol: &str) -> Asset {
    l.asset(now, key(l, now, symbol)).unwrap()
}

fn key(l: &Ledger, now: i64, symbol: &str) -> String {
    let p = l.port(now);
    let rows = p.papers.into_iter().chain(p.coins).flat_map(|h| h.groups);
    rows.flat_map(|g| g.rows)
        .find(|r| r.symbol == symbol)
        .unwrap()
        .key
}

#[test]
fn papers_and_coins_are_apart() {
    let (l, now) = demo();
    let p = l.port(now);
    assert!(p.whole.is_none());
    let papers = p.papers.unwrap();
    assert_eq!(papers.total.text, nb("603_800_₴"));
    let facts: Vec<_> = papers
        .facts
        .iter()
        .map(|f| format!("{} {}", f.sum.text, f.text))
        .collect();
    assert_eq!(
        facts,
        [
            nb("+1_190_₴ за день"),
            nb("+90_949_₴ прибутку, +17,7_%"),
            nb("512_851_₴ вкладено"),
            nb("86_% портфеля"),
        ]
    );
    let groups: Vec<_> = papers
        .groups
        .iter()
        .map(|g| {
            let rows: Vec<_> = g.rows.iter().map(|r| r.symbol.as_str()).collect();
            (g.title.as_str(), text(&g.sum).unwrap(), rows)
        })
        .collect();
    assert_eq!(
        groups,
        [
            ("Акції", nb("71_300_₴").as_str(), vec!["KO"]),
            (
                "ETF",
                nb("532_500_₴").as_str(),
                vec!["VWCE", "CSPX", "EIMI"]
            ),
        ]
    );
    let r = &papers.groups[1].rows[0];
    assert_eq!(r.line.text, nb("40 × 144,95_€, 47_%"));
    assert_eq!(r.line.hidden, nb("•••• × 144,95_€, 47_%"));
    assert_eq!(text(&r.sum), Some(nb("281_200_₴").as_str()));
    let gain = r.gain.as_ref().unwrap();
    assert_eq!(gain.text, nb("+43_700_₴, +18,4_%"));
    assert_eq!(gain.hidden, nb("+••••_₴, +18,4_%"));
    assert_eq!(gain.spoken, nb("плюс 43_700 гривень, плюс 18,4_%"));
    assert_eq!(text(&r.day), Some(nb("+0,26_%").as_str()));

    let coins = p.coins.unwrap();
    assert_eq!(coins.total.text, nb("96_400_₴"));
    assert_eq!(coins.groups[0].title, "Монети");
    let r = &coins.groups[0].rows[0];
    assert_eq!(r.line.text, nb("0,75 × 3_097,19_$, 100_%"));
    assert_eq!(r.gain.as_ref().unwrap().tone, Tone::Bad);
}

#[test]
fn links_name_what_is_inside() {
    let (l, now) = demo();
    let p = l.port(now);
    let links: Vec<_> = p
        .links
        .iter()
        .map(|x| (x.page, x.sub.as_str(), text(&x.value)))
        .collect();
    assert_eq!(
        links,
        [
            (
                PortPage::Divs,
                "за 12 місяців, далі KO 15 січня 2027",
                Some(nb("4_316_₴").as_str())
            ),
            (PortPage::Split, "найбільше VWCE", Some(nb("47_%").as_str())),
            (
                PortPage::Goal,
                nb("≈_грудень 2031, ще 5 р.").as_str(),
                Some(nb("30_%").as_str())
            ),
            (
                PortPage::Taxes,
                "орієнтовно за 2026 рік",
                Some(nb("1_726_₴").as_str())
            ),
            (PortPage::Watch, "досягли цілі: MSFT", None),
        ]
    );
    let plats: Vec<_> = p.plats.iter().map(|x| x.state.as_str()).collect();
    assert_eq!(plats, ["оновлено 4 дні тому", "оновлено 1 день тому"]);
}

#[test]
fn the_dividend_link_repeats_the_page() {
    let (l, now) = demo();
    let link = |l: &Ledger| {
        let x = l.port(now).links.into_iter().next().unwrap();
        (x.sub, x.value.map(|s| s.text))
    };
    let d = l.divs(now).unwrap();
    let tab = &d.windows[d.start as usize];
    assert_eq!(tab.title, "12М");
    assert_eq!(link(&l).1.as_deref(), Some(tab.total.text.as_str()));

    // Платили лише давно: коротких вікон немає, і починати нема з «12М».
    let mut s = (*l.snap).clone();
    let i = s.invest.as_mut().unwrap();
    for w in &mut i.divs {
        if matches!(w.per, DivSpan::Half | DivSpan::Year) {
            w.total = 0.0;
        }
    }
    i.div_next.clear();
    let l = ledger(s);
    let d = l.divs(now).unwrap();
    assert_eq!(d.start, 0);
    assert_eq!(d.windows[0].title, "24М");
    assert_eq!(link(&l), ("за 12 місяців виплат не було".into(), None));
}

/// Mac рахує дохід вікна сам; телефон малює лінію з двох рядів. Кінець лінії
/// мусить збігтися з плиткою.
#[test]
fn the_line_ends_where_the_tile_says() {
    let (l, now) = demo();
    let nav = &l.snap.invest.as_ref().unwrap().nav;
    let last = u32::try_from(nav.len() - 1).unwrap();
    for window in WINDOWS {
        let of = CurveOf::Papers {
            window,
            profit: true,
        };
        let c = l.curve(now, of.clone()).unwrap();
        let end = u32::try_from(c.dots.len() - 1).unwrap();
        let tile = &l.port_moves(now, window).unwrap().tiles[0];
        let point = l.curve_point(now, of.clone(), end).unwrap();
        assert_eq!(point.sum.text, tile.value.text, "{window:?}");
        let day = window == PortWindow::Day;
        assert_eq!(point.title, if day { "22:30" } else { "21 грудня" });
        // Денна лінія рахує від учорашнього закриття, тож відкриття — вже не нуль.
        let first = l.curve_point(now, of.clone(), 0).unwrap();
        assert_eq!(first.sum.text == nb("0_₴"), !day);
        assert!(l.curve_point(now, of, end + 1).is_none());
        if window == PortWindow::All {
            assert_eq!(end, last);
        }
    }
}

#[test]
fn tiles_of_a_window() {
    let (l, now) = demo();
    let m = l.port_moves(now, PortWindow::All).unwrap();
    let tiles: Vec<_> = m
        .tiles
        .iter()
        .map(|t| (t.title.as_str(), t.value.text.as_str(), t.value.tone))
        .collect();
    assert_eq!(
        tiles,
        [
            ("Дохід за період", nb("+176_037_₴").as_str(), Tone::Good),
            ("Дохідність (TWR)", nb("+66,3_%").as_str(), Tone::Good),
            ("Річними", nb("+31_%").as_str(), Tone::Good),
            ("XIRR за весь час", nb("+32,6_%").as_str(), Tone::Good),
            ("Макс. просадка", nb("−12,5_%").as_str(), Tone::Bad),
            ("Sharpe (спрощений)", "1,41", Tone::Good),
            ("S&P 500 за період", nb("+15,7_%").as_str(), Tone::Good),
        ]
    );
    assert_eq!(
        m.note.hidden,
        nb("Поповнення за період, ••••_₴, у чистий дохід і TWR не входять. З прибутку за весь час \
            ріст паперів — +••••_₴, курс долара — +••••_₴, за курсами НБУ на дати поповнень.")
    );
    // Дрібне коливання просадкою не звемо, а зняття — не поповнення.
    let mut s = snap();
    let i = s.invest.as_mut().unwrap();
    i.windows[0].drop = Some(-0.4);
    i.windows[0].net = -500.0;
    i.windows[1].net = 0.0;
    let l = ledger(s);
    let m = l.port_moves(now, PortWindow::Month).unwrap();
    assert!(m.tiles.iter().all(|t| t.title != "Макс. просадка"));
    assert!(m.note.text.starts_with(&nb("Зняття за період, 500_₴,")));
    let m = l.port_moves(now, PortWindow::Quarter).unwrap();
    assert_eq!(m.note.text, "Поповнень за період не було.");
}

#[test]
fn day_window_waits_for_prices() {
    let (l, now) = demo();
    let m = l.port_moves(now, PortWindow::Day).unwrap();
    let tiles: Vec<_> = m.tiles.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(tiles, ["21 грудня", "У відсотках", "S&P 500 за день"]);
    assert_eq!(m.tiles[1].value.text, nb("+0,20_%"));
    let of = CurveOf::Papers {
        window: PortWindow::Day,
        profit: false,
    };
    let c = l.curve(now, of.clone()).unwrap();
    assert_eq!((c.from.as_str(), c.to.as_str()), ("10:00", "22:30"));
    let mut s = snap();
    s.invest.as_mut().unwrap().day = None;
    let l = ledger(s);
    assert!(l.curve(now, of).is_none());
    let m = l.port_moves(now, PortWindow::Day).unwrap();
    assert!(m.tiles.is_empty() && m.note.text.starts_with("Цін за день ще немає"));
}

#[test]
fn marks_say_what_was_bought() {
    let (l, now) = demo();
    let of = CurveOf::Papers {
        window: PortWindow::Month,
        profit: true,
    };
    let c = l.curve(now, of.clone()).unwrap();
    assert_eq!(c.marks.len(), 1);
    assert!(c.marks[0].buy && c.zero.is_some());
    let point = l.curve_point(now, of, c.marks[0].at).unwrap();
    assert_eq!(point.title, "28 листопада");
    assert_eq!(point.note.unwrap().text, "купівля VWCE");

    let of = CurveOf::Price {
        key: key(&l, now, "KO"),
        span: PriceSpan::Half,
    };
    let c = l.curve(now, of.clone()).unwrap();
    assert!(!c.marks[0].buy);
    let note = l
        .curve_point(now, of, c.marks[0].at)
        .and_then(|p| p.note)
        .unwrap();
    assert_eq!(note.text, "продаж 6 × 70,90");
    assert_eq!(note.hidden, "продаж •••• × 70,90");
}

#[test]
fn asset_page() {
    let (l, now) = demo();
    let a = asset(&l, now, "KO");
    assert_eq!(text(&a.price), Some(nb("71,59_$").as_str()));
    let spans: Vec<_> = a.spans.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(spans, ["1М", "6М", "Рік"]);
    let row = |label: &str| {
        let r = a.mine.iter().chain(&a.facts).find(|r| r.label == label);
        r.map(|r| (r.text.as_str(), r.hidden.as_str())).unwrap()
    };
    assert_eq!(row("Кількість"), ("24", "••••"));
    assert_eq!(
        row("Продано"),
        (
            nb("1 раз на 425,40_$").as_str(),
            nb("1 раз на ••••_$").as_str()
        )
    );
    assert_eq!(row("Результат продажів").0, nb("+38,40_$"));
    assert_eq!(row("Дивіденди").0, nb("90,30_$, 5,3_% від вартості"));
    assert_eq!(row("Капіталізація").0, nb("308 млрд_$"));
    assert_eq!(row("Обсяг за день").0, "14,2 млн");
    assert_eq!(row("Наступна виплата").0, "15 січня 2027");
    assert!(a.thesis.unwrap().starts_with("Стабільні дивіденди"));
    let sale = a.deals.iter().find(|d| d.title == "Продаж").unwrap();
    assert_eq!(sale.line.text, "11 листопада, 6 × 70,90");
    assert_eq!(text(&sale.sum), Some(nb("+425,40_$").as_str()));
    assert_eq!(text(&sale.result), Some(nb("+38,40_$").as_str()));
    let tax = a.deals.iter().find(|d| d.title == "Податок").unwrap();
    assert_eq!(text(&tax.sum), Some(nb("−2,30_$").as_str()));
}

/// Після оновлення позиція могла переїхати в списку; однаковий тикер паперу й
/// монети не плутаємо, поки місце те саме.
#[test]
fn asset_key_survives_reordering() {
    let mut s = snap();
    let now = s.made_at;
    let mut twin = s.positions[2].clone();
    twin.symbol = "KO".into();
    twin.name = "Монета".into();
    s.positions.push(twin);
    let l = ledger(s);
    assert_eq!(l.asset(now, "3:KO".into()).unwrap().name, "Coca-Cola");
    assert_eq!(l.asset(now, "5:KO".into()).unwrap().name, "Монета");
    assert_eq!(l.asset(now, "0:KO".into()).unwrap().name, "Coca-Cola");
    assert!(l.asset(now, "0:НЕМА".into()).is_none());
    assert!(l.asset(now, "щось".into()).is_none());
}

#[test]
fn unknown_currency_has_no_sign() {
    let mut s = snap();
    let now = s.made_at;
    let card = s.positions[3].card.as_mut().unwrap();
    card.ccy = "XXX".into();
    card.quote.as_mut().unwrap().ccy = "XXX".into();
    let l = ledger(s);
    let a = asset(&l, now, "KO");
    let price = a.price.unwrap();
    assert_eq!(
        (price.text.as_str(), price.spoken.as_str()),
        ("71,59", "71,59")
    );
    let bought = a.mine.iter().find(|r| r.label == "Куплено").unwrap();
    assert_eq!(bought.hidden, "1 раз на ••••");
}

#[test]
fn dividends_by_window_and_month() {
    let (l, now) = demo();
    let d = l.divs(now).unwrap();
    let titles: Vec<_> = d.windows.iter().map(|w| w.title.as_str()).collect();
    assert_eq!(titles, ["6М", "12М", "24М", "Все"]);
    let year = &d.windows[1];
    assert_eq!(year.total.text, nb("4_316_₴"));
    assert_eq!(year.bars.len(), 12);
    assert_eq!(year.latest.as_deref(), Some("2026-12"));
    let best = year
        .facts
        .iter()
        .find(|f| f.text.contains("найщедр"))
        .unwrap();
    assert_eq!(best.sum.text, nb("888_₴"));
    assert_eq!(best.text, "у найщедріший місяць, лютий");
    assert_eq!(year.bars[11].ym, "2026-12");
    let who: Vec<_> = year
        .who
        .iter()
        .map(|b| (b.name.as_str(), b.note.as_str(), b.share.as_str()))
        .collect();
    assert_eq!(
        who,
        [
            (
                "KO",
                nb("4 виплати, 3,6_% на рік").as_str(),
                nb("59_%").as_str()
            ),
            ("VHYL", "2 виплати", nb("41_%").as_str()),
        ]
    );
    let m = l.div_month(now, "2026-12".into()).unwrap();
    assert_eq!((m.title.as_str(), m.sum.text), ("Грудень", nb("635_₴")));
    assert_eq!(m.rows[0].sum.text, nb("15,30_$"));
    assert!(l.div_month(now, "2020-01".into()).is_none());
    assert_eq!(d.next[0].sum.text, nb("≈_15,30_$"));
    assert_eq!(d.next[0].sum.spoken, "приблизно 15,30 долара");
}

#[test]
fn split_goal_taxes_and_watch() {
    let (l, now) = demo();
    let s = l.port_split(now).unwrap();
    let titles: Vec<_> = s.tabs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["Позиції", "Сектори", "Країни", "Валюти"]);
    let first = &s.tabs[0].bars[0];
    assert_eq!(first.note, nb("ціль 50_%, −3,4"));
    // Ціль далі за найдовшу смугу стоїть на її краю.
    assert_eq!((first.width, first.mark), (1.0, Some(1.0)));
    assert_eq!(s.steps[1].title, "Продати CSPX");
    assert_eq!(s.steps[1].sum.text, nb("17_460_₴"));

    let g = l.goal(now).unwrap();
    assert_eq!(g.when, nb("≈_грудень 2031, ще 5 р."));
    assert_eq!(g.done_text, nb("30_%"));
    assert_eq!(g.target.text, nb("з 2_000_000_₴, ≈_48_193_$"));
    assert_eq!(g.rows[1].text, nb("1_396_200_₴"));
    assert!(g
        .horizon_text
        .text
        .contains("за 15 р. за цим планом не вийде"));

    let t = l.taxes(now).unwrap();
    assert_eq!(t.years[0].total.text, nb("1_726_₴"));
    let inner: Vec<_> = t.years[0]
        .rows
        .iter()
        .filter(|r| r.inner)
        .map(|r| r.sum.text.clone())
        .collect();
    assert_eq!(inner, [nb("387_₴"), nb("215_₴"), nb("880_₴"), nb("244_₴")]);
    assert_eq!(t.wins.unwrap(), nb("У плюс закрито 2 із 3 продажів, 67_%"));

    let w = l.watch();
    assert_eq!(text(&w[0].target), Some("нижче цілі 480,00"));
    assert_eq!(w[0].target.as_ref().unwrap().tone, Tone::Good);
    assert_eq!(
        text(&w[1].target),
        Some(nb("до цілі 900,00 ще −12,5_%").as_str())
    );
    assert!(w[2].price.is_none() && w[2].target.is_none() && w[2].range.is_empty());
}

#[test]
fn old_copy_keeps_the_plain_list() {
    let l = crate::ledger::demo::make("solo").unwrap();
    let now = l.snap.made_at;
    let p = l.port(now);
    assert!(p.papers.is_none() && p.coins.is_none() && p.windows.is_empty());
    let all = p.whole.unwrap();
    assert_eq!(all.total.text, nb("700_200_₴"));
    let r = &all.groups[0].rows[0];
    assert_eq!(
        (r.line.text.as_str(), r.opens),
        (nb("40_%").as_str(), false)
    );
    assert_eq!(text(&r.gain), Some(nb("+18,4_%").as_str()));
    assert!(l.divs(now).is_none() && l.goal(now).is_none() && l.watch().is_empty());
}

/// Телефон знімка суворо не перевіряє: зіпсовані місця не мають валити апку.
#[test]
fn broken_places_do_not_panic() {
    let mut s = snap();
    let now = s.made_at;
    let i = s.invest.as_mut().unwrap();
    for w in &mut i.windows {
        w.from = u32::MAX;
    }
    for m in &mut i.marks {
        m.at = u32::MAX;
    }
    for w in &mut i.divs {
        (w.months, w.total) = (u32::MAX, f64::MAX);
    }
    i.goal.as_mut().unwrap().series = vec![f64::MAX, f64::MIN];
    i.goal.as_mut().unwrap().from = u16::MAX;
    i.nav.truncate(1);
    i.cry_nav.clear();
    for q in s
        .positions
        .iter_mut()
        .filter_map(|p| p.card.as_mut()?.quote.as_mut())
    {
        q.closes.truncate(3);
        for x in &mut q.spans {
            x.from = 2;
        }
        for m in &mut q.marks {
            m.at = u32::MAX;
        }
    }
    sums(&ledger(s), now);
}

/// Відсоток вікна — не «на рік», крім вікна, що й є роком.
#[test]
fn yield_names_its_span() {
    let (l, now) = demo();
    let d = l.divs(now).unwrap();
    let said: Vec<_> = d
        .windows
        .iter()
        .map(|w| {
            let paid = w.who.iter().find(|b| b.name == "KO").unwrap();
            (w.title.as_str(), paid.note.ends_with("на рік"))
        })
        .collect();
    assert_eq!(
        said,
        [("6М", false), ("12М", true), ("24М", false), ("Все", false)]
    );
}

/// США ще не відкрились, Європа вже торгує: це не «сьогоднішній» рух.
#[test]
fn yesterdays_session_is_not_today() {
    let mut s = snap();
    let now = s.made_at;
    let day = s.invest.as_mut().unwrap().day.as_mut().unwrap();
    for (p, time) in day.points.iter_mut().zip(["16:30", "22:55", "10:05"]) {
        p.time = time.into();
    }
    day.points.truncate(3);
    let m = ledger(s).port_moves(now, PortWindow::Day).unwrap();
    assert_eq!(m.tiles[0].title, "Останні торги");
    assert!(m.note.text.contains("ще не відкрилась"));
    let (l, now) = demo();
    let m = l.port_moves(now, PortWindow::Day).unwrap();
    assert_ne!(m.tiles[0].title, "Останні торги");
    assert!(!m.note.text.contains("ще не відкрилась"));
}

/// Копії кілька тижнів: «наступна» виплата вже минула.
#[test]
fn past_payout_is_not_next() {
    let (l, now) = demo();
    let later = now + 30 * 86_400;
    let pay = |now| {
        let a = asset(&l, now, "KO");
        a.facts.iter().any(|r| r.label == "Наступна виплата")
    };
    assert!(pay(now) && !pay(later));
    assert!(!l.divs(now).unwrap().next.is_empty());
    assert!(l.divs(later).unwrap().next.is_empty());
    assert!(l.port(now).links[0].sub.contains("далі"));
    assert!(!l.port(later).links[0].sub.contains("далі"));
}

/// Папери продано: податки, дивіденди й список спостереження мають лишитися досяжними.
#[test]
fn sold_out_papers_keep_their_pages() {
    let l = crate::ledger::demo::make("sold").unwrap();
    let now = l.snap.made_at;
    let p = l.port(now);
    let papers = p.papers.unwrap();
    assert!(papers.groups.is_empty() && papers.total.text == nb("0_₴"));
    assert!(p.coins.is_some());
    assert!(p.links.iter().any(|x| x.page == PortPage::Taxes));

    let mut s = snap();
    s.positions.clear();
    let i = s.invest.as_mut().unwrap();
    i.windows.clear();
    i.divs.clear();
    i.div_months.clear();
    i.div_next.clear();
    i.by_pos.clear();
    i.taxes.clear();
    i.watch.clear();
    (i.goal, i.div_year) = (None, 0.0);
    let p = ledger(s).port(now);
    assert!(p.links.is_empty() && p.papers.is_none() && p.coins.is_none());
}

/// Комісія — моя сума, опис дивідендів — ні.
#[test]
fn the_eye_covers_the_fee_in_a_note() {
    let mut s = snap();
    let now = s.made_at;
    let deals = &mut s.positions[3].card.as_mut().unwrap().deals;
    let buy = deals.iter_mut().find(|d| d.kind == DealKind::Buy).unwrap();
    buy.note = Some("комісія 1.25, лот 3".into());
    let div = deals.iter_mut().find(|d| d.kind == DealKind::Div).unwrap();
    div.note = Some("KO CASH DIVIDEND 0.51".into());
    let a = asset(&ledger(s), now, "KO");
    let note = |title: &str, part: &str| {
        let d = a
            .deals
            .iter()
            .find(|d| d.title == title && d.note.text.contains(part));
        d.unwrap().note.hidden.clone()
    };
    assert_eq!(note("Купівля", "лот"), "комісія ••••, лот ••••");
    assert_eq!(note("Дивіденди", "0.51"), "KO CASH DIVIDEND 0.51");
}
