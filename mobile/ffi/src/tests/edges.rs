//! Межі: пояси, стара копія, невідоме, приховане, інша валюта, обсяг.

use std::time::Instant;

use phone_core::{Cat, Op, OpKind};

use super::asked;
use super::screens::{demo, ledger, nb, snap, text, words};
use crate::money::{Phrase, Sum};
use crate::*;

const DAY: i64 = 86_400;

fn op(date: &str, amount: f64) -> Op {
    Op {
        date: date.into(),
        time: None,
        kind: if amount < 0.0 {
            OpKind::Spend
        } else {
            OpKind::Income
        },
        title: "Вигадана крамниця".into(),
        cat: "Різне".into(),
        amount,
        account: "Картка".into(),
        hold: false,
        orig: None,
        id: None,
        sub: None,
        mcc: None,
        comment: None,
        counter: None,
        note: None,
        memo: None,
        tag: None,
        cashback: None,
        commission: None,
        balance: None,
        in_op: None,
        rate: None,
        refund_of: None,
        refund: false,
        refunded_by: None,
        pair: None,
        manual: false,
        memo_masked: false,
        tag_key: None,
    }
}

fn all(l: &Ledger, now: i64) -> Vec<crate::OpDay> {
    l.ops(now, asked(OpFilter::All, String::new(), Period::All))
        .days
}

#[test]
fn today_is_the_macs_not_the_phones() {
    let (l, made) = demo();
    // Опівніч 22 грудня за UTC: знімок зроблено о 07:14 UTC.
    let utc_day = made - (7 * 3600 + 14 * 60);
    // 22:30 UTC — за Mac (+2) вже 23-тє.
    assert_eq!(all(&l, utc_day + 22 * 3600 + 1800)[0].title, "Вчора");
    let mut s = snap();
    s.utc_min = -300;
    let l = ledger(s);
    // 02:00 UTC 23-го — за Mac (−5) ще 22-ге.
    assert_eq!(all(&l, utc_day + 26 * 3600)[0].title, "Сьогодні");
}

#[test]
fn phone_time_zone_changes_nothing() {
    let (l, now) = demo();
    let shot = || {
        let h = l.home(now);
        let days = all(&l, now);
        (
            h.months[0].days.clone(),
            days[0].title.clone(),
            l.bills(now).open[0].state.clone(),
            l.pay_month(now, None).rows[4].sub.clone(),
        )
    };
    std::env::set_var("TZ", "Pacific/Kiritimati");
    let east = shot();
    std::env::set_var("TZ", "Pacific/Pago_Pago");
    let west = shot();
    std::env::remove_var("TZ");
    assert_eq!(east, west);
    assert_eq!(east.1, "Сьогодні");
}

#[test]
fn old_copy_keeps_its_month_and_drops_day_count() {
    let (l, made) = demo();
    let h = l.home(made + 3 * DAY);
    assert_eq!(h.months[0].days.as_deref(), Some("22 з 31 дня"));
    assert_eq!(h.months[0].title, "Грудень");

    let later = made + 12 * DAY;
    let h = l.home(later);
    // 3 січня 2027: рік місяця вже не той, що в «сьогодні».
    assert_eq!(h.months[0].title, "Грудень 2026");
    assert!(h.months[0].days.is_none());
    assert!(h.months[0].pace.is_some());
    // Місяць календаря — той, що надворі, а не той, коли зняли копію.
    let p = l.pay_month(later, None);
    assert_eq!((p.ym.as_str(), p.title.as_str()), ("2027-01", "Січень"));
    assert_eq!(p.rows[0].sub, "Підписка, через 2 дні");
    assert_eq!(h.next[0].day, "5");
}

#[test]
fn unknown_is_never_zero() {
    let mut s = snap();
    let now = s.made_at;
    s.capital.bank = None;
    s.capital.inv = None;
    s.capital.inv_day = None;
    s.sources.mono = None;
    s.sources.fx = None;
    s.positions[0].value = None;
    s.positions[0].share = None;
    s.positions[0].total_pct = None;
    s.positions[0].card.as_mut().unwrap().gain = None;
    s.invoices[0].uah = None;
    s.debts = vec![s.debts[1].clone()];
    s.month.prev_total = None;
    s.month.prev_same_days = None;
    let l = ledger(s);

    let h = l.home(now);
    assert_eq!(h.parts.len(), 1);
    assert_eq!(h.parts[0].name, "Інше майно");
    assert!(h.months[0].pace.is_none() && h.months[0].fill.is_none() && h.months[0].mark.is_none());
    let p = l.port(now);
    let papers = p.papers.unwrap();
    assert!(papers.facts.iter().all(|f| f.text != "за день"));
    // Без ціни позиція остання у своїй групі.
    let r = papers.groups[1].rows.last().unwrap();
    assert_eq!(r.symbol, "VWCE");
    assert!(r.sum.is_none() && r.gain.is_none());
    let b = l.bills(now);
    assert_eq!(b.total.text, nb("70_400_₴"));
    assert!(b.late.is_none());
    assert_eq!(b.note.as_deref(), Some("Без 1 рахунка: немає курсу"));
    assert!(l.debts(now).people[0].items[0].sub.is_none());
    let names: Vec<_> = l
        .status(now, Reach::Ok)
        .sources
        .iter()
        .map(|s| s.name.clone())
        .collect();
    assert_eq!(names, ["Брокер", "Binance", "Ціни"]);
}

#[test]
fn zero_is_shown_when_it_is_zero() {
    let mut s = snap();
    let now = s.made_at;
    s.month.exp = 0.0;
    s.capital.total = 0.0;
    let h = ledger(s).home(now);
    assert_eq!(h.capital.text, nb("0_₴"));
    assert_eq!(h.months[0].exp.text, nb("0_₴"));
    assert_eq!(h.months[0].exp.spoken, "0 гривень");
    assert_eq!(h.months[0].fill, Some(0.0));
}

#[test]
fn dollar_base_divides_and_rounds() {
    let mut s = snap();
    let now = s.made_at;
    s.base.ccy = "USD".into();
    s.base.k = 41.5;
    let l = ledger(s);
    let h = l.home(now);
    assert_eq!(h.capital.text, nb("28_976_$"));
    assert_eq!(h.capital.spoken, nb("28_976 доларів"));
    // Рахунок клієнту лишається у своїй валюті.
    assert_eq!(text(&h.alerts[0].sum), Some(nb("27_500_₴").as_str()));
    let r = &all(&l, now)[0].rows[0];
    assert_eq!(r.sum.text, nb("−4_$"));
    assert_eq!(r.exact.text, nb("−3,95_$"));
    assert_eq!(r.exact.spoken, "мінус 3,95 долара");
    assert_eq!(l.bills(now).total.text, nb("2_359_$"));
}

#[test]
fn tiny_sum_shows_cents() {
    let mut s = snap();
    let now = s.made_at;
    s.ops = vec![op("2026-12-22", -0.4), op("2026-12-21", -0.001)];
    let days = all(&ledger(s), now);
    assert_eq!(days[0].rows[0].sum.text, nb("−0,40_₴"));
    assert_eq!(days[0].rows[0].sum.spoken, "мінус 0,40 гривні");
    assert_eq!(days[0].sums.text, nb("−0,40_₴"));
    assert_eq!(days[1].rows[0].sum.text, nb("0_₴"));
}

#[test]
fn half_rounds_away_from_zero() {
    let mut s = snap();
    let now = s.made_at;
    s.ops = vec![op("2026-12-22", 2.5), op("2026-12-22", -2.5)];
    let days = all(&ledger(s), now);
    assert_eq!(days[0].rows[0].sum.text, nb("+3_₴"));
    assert_eq!(days[0].rows[1].sum.text, nb("−3_₴"));
    assert_eq!(days[0].rows[1].sum.spoken, "мінус 3 гривні");
}

fn every_sum(l: &Ledger, now: i64) -> (Vec<Sum>, Vec<Phrase>) {
    let (mut sums, mut phrases) = (Vec::new(), Vec::new());
    let h = l.home(now);
    sums.push(h.capital);
    sums.extend(h.change.map(|c| c.sum));
    sums.extend(h.parts.into_iter().map(|p| p.sum));
    sums.extend(h.alerts.into_iter().filter_map(|a| a.sum));
    sums.extend(h.next.into_iter().filter_map(|r| r.sum));
    for m in h.months {
        sums.extend([m.exp, m.inc]);
        sums.extend(m.cats.into_iter().map(|c| c.sum));
        phrases.extend(m.pace);
    }
    for d in all(l, now) {
        phrases.push(d.sums);
        for r in d.rows {
            sums.extend([r.sum, r.exact]);
        }
    }
    let mut ym = l.pay_month(now, Some("0000-01".into())).ym;
    loop {
        let m = l.pay_month(now, Some(ym));
        if m.left.text != m.left.hidden {
            phrases.push(m.left);
        }
        sums.extend([m.out, m.inc]);
        sums.extend(m.rows.into_iter().filter_map(|r| r.sum));
        let Some(next) = m.next else { break };
        ym = next;
    }
    let r = l.regulars(now);
    sums.extend([r.month, r.year]);
    sums.extend(r.month_alt);
    for row in r.active.into_iter().chain(r.stopped).chain(r.finds) {
        sums.extend(row.sum.into_iter().chain(row.own));
        let card = l.regular_card(now, row.key).unwrap();
        sums.extend(card.sum.into_iter().chain(card.own));
    }
    let (port, said) = super::invest::sums(l, now);
    sums.extend(port);
    phrases.extend(said);
    let b = l.bills(now);
    sums.push(b.total);
    sums.extend(b.late);
    sums.extend(b.open.into_iter().chain(b.paid).map(|r| r.sum));
    let d = l.debts(now);
    sums.push(d.total);
    sums.extend(d.total_alt);
    sums.extend(d.back.into_iter().map(|r| r.sum));
    for p in d.people {
        sums.push(p.sum);
        sums.extend(p.items.into_iter().map(|r| r.sum));
    }
    if let Some(f) = l.fop(now) {
        sums.push(f.total);
        sums.extend(f.total_alt);
        sums.extend(f.rows.into_iter().map(|r| r.sum));
        for q in f.quarters {
            sums.push(q.income);
            phrases.push(q.taxes);
        }
    }
    (sums, phrases)
}

#[test]
fn hidden_strings_have_no_digits_of_the_sum() {
    let (l, now) = demo();
    let (sums, phrases) = every_sum(&l, now);
    assert!(sums.len() > 100);
    for s in &sums {
        assert!(s.hidden.contains("••••"), "{}", s.hidden);
        assert!(
            !s.hidden.chars().any(|c| c.is_ascii_digit()),
            "{}",
            s.hidden
        );
    }
    // У реченнях лишаються дати й кількості, тож шукаємо самі суми.
    for p in &phrases {
        for s in &sums {
            let digits = s.text.trim_start_matches(['+', '−']);
            if digits.chars().count() > 4 {
                assert!(!p.hidden.contains(digits), "{}", p.hidden);
            }
        }
    }
    let pace = phrases.iter().find(|p| p.text.starts_with("На 1")).unwrap();
    assert_eq!(
        pace.hidden,
        nb("На ••••_₴ менше, ніж за ті самі дні листопада. Увесь листопад: ••••_₴")
    );
}

#[test]
fn hidden_and_text_differ_only_in_sums() {
    let (l, now) = demo();
    let (sums, phrases) = every_sum(&l, now);
    let pairs = sums
        .iter()
        .map(|s| (&s.text, &s.hidden))
        .chain(phrases.iter().map(|p| (&p.text, &p.hidden)));
    for (text, hidden) in pairs {
        let mut rest = text.as_str();
        let mut chunks = hidden.split("••••");
        let head = chunks.next().unwrap();
        rest = rest.strip_prefix(head).expect(hidden);
        for chunk in chunks {
            // Замість крапок у тексті — число, потім той самий шматок.
            let number = rest.len()
                - rest
                    .trim_start_matches(|c: char| c.is_ascii_digit() || c == ',' || c == '\u{a0}')
                    .len();
            let number = rest[..number].trim_end_matches('\u{a0}').len();
            assert!(number > 0, "{text}");
            rest = rest[number..].strip_prefix(chunk).expect(hidden);
        }
        assert!(rest.is_empty(), "{text}");
    }
    assert_eq!(hidden_spoken(), "суму приховано");
}

#[test]
fn search_reaches_the_first_operation() {
    let mut s = snap();
    let now = s.made_at;
    let mut first = op("2024-03-03", -77.0);
    first.title = "Давня покупка".into();
    s.ops.push(first);
    let l = ledger(s);
    let found = l
        .ops(now, asked(OpFilter::All, "давня".into(), Period::All))
        .days;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "3 березня 2024, неділя");
    assert_eq!(found[0].rows[0].id, 21);
    let span = l.ops_span();
    assert_eq!(
        span.first.as_deref(),
        Some("Перша операція: 3 березня 2024")
    );
    assert_eq!(
        l.period_title(
            now,
            Period::Month {
                ym: "2024-03".into()
            }
        ),
        "Березень 2024"
    );
}

#[test]
fn slot_repeats_the_mac_rule() {
    let mut s = snap();
    let now = s.made_at;
    s.cats.push(Cat {
        name: "Девʼята".into(),
        sum: 1.0,
    });
    let l = ledger(s);
    let cats = l.home(now).months.remove(0).cats;
    assert_eq!((cats[0].slot, cats[8].slot), (1, 1));
    let income = &all(&l, now)[1].rows[1];
    assert_eq!((income.cat.as_str(), income.slot), ("Дохід", 2));
}

#[test]
fn due_today_is_an_alert_but_not_late() {
    let mut s = snap();
    let now = s.made_at;
    s.invoices[0].due = Some("2026-12-22".into());
    let l = ledger(s);
    let a = &l.home(now).alerts[0];
    assert_eq!(a.sub, "Рахунок: строк сьогодні");
    let b = l.bills(now);
    assert_eq!(
        (b.open[0].state.as_str(), b.open[0].late),
        ("строк сьогодні", false)
    );
    assert!(b.late.is_none());
}

#[test]
fn leap_day_and_new_year() {
    let mut s = snap();
    s.ops = vec![op("2028-02-29", -1.0)];
    s.month.ym = "2028-02".into();
    s.made_at = 1_835_431_200; // 29.02.2028 10:00 UTC
    let l = ledger(s);
    assert_eq!(
        l.home(1_835_431_200).months[0].days.as_deref(),
        Some("29 з 29 днів")
    );
    assert_eq!(all(&l, 1_835_517_600)[0].title, "Вчора");

    let mut s = snap();
    s.ops = vec![op("2026-12-31", -1.0)];
    let l = ledger(s);
    assert_eq!(all(&l, 1_798_797_600)[0].title, "Вчора");
    let days = all(&l, 1_798_797_600 + DAY);
    assert_eq!(days[0].title, "31 грудня 2026, четвер");
}

#[test]
fn empty_snapshot_gives_empty_screens() {
    let l = crate::ledger::demo::make("empty").unwrap();
    let now = l.snap.made_at;
    let h = l.home(now);
    assert_eq!(h.capital.text, nb("0_₴"));
    assert!(h.change.is_none() && h.spark.is_empty() && h.parts.is_empty());
    assert!(h.alerts.is_empty() && h.next.is_empty());
    assert_eq!(h.months.len(), 1);
    assert!(h.months[0].cats.is_empty() && h.months[0].pace.is_none());
    assert_eq!((h.spark_from.as_str(), h.spark_spoken.as_str()), ("", ""));
    assert!(all(&l, now).is_empty());
    let span = l.ops_span();
    assert!(span.last.is_none() && span.first.is_none());
    let p = l.pay_month(now, None);
    assert!(p.rows.is_empty() && p.note.is_none());
    assert_eq!(p.out.text, nb("0_₴"));
    let r = l.regulars(now);
    assert!(r.known && r.active.is_empty() && r.stopped.is_empty() && r.finds.is_empty());
    assert_eq!((r.month.text, r.count.as_str()), (nb("0_₴"), "0 активних"));
    let p = l.port(now);
    assert!(p.whole.is_none() && p.papers.is_none() && p.coins.is_none() && p.links.is_empty());
    let b = l.bills(now);
    assert!(b.late.is_none() && b.open.is_empty() && b.paid.is_empty());
    let d = l.debts(now);
    assert!(d.people.is_empty() && d.back.is_empty() && d.note.is_empty());
    assert!(l.fop(now).is_none());
    let s = l.status(now, Reach::Ok);
    assert!(s.sources.is_empty());
    assert_eq!(s.auto, "вимкнене");
    assert_eq!(s.bank.text, "Дані щойно");
}

#[test]
fn demo_names_all_open() {
    let make = crate::ledger::demo::make;
    assert!(make("інше").is_none());
    for name in ["live", "old", "empty", "usd", "long", "edge"] {
        let l = make(name).expect(name);
        let now = l.snap.made_at;
        let _ = every_sum(&l, now);
        let _ = (l.ops_span(), l.status(now, Reach::Ok));
    }
    let now = snap().made_at;
    let old = make("old").unwrap();
    assert!(old
        .status(now + 3 * DAY, Reach::Ok)
        .bank
        .text
        .starts_with("Mac не оновив"));
    assert!(make("usd").unwrap().home(now).capital.text.ends_with('$'));

    let long = make("long").unwrap();
    assert!((3800..=4200).contains(&long.snap.ops.len()));
    assert!(long.snap.months.len() >= 23);
    assert_eq!(long.ops_span().last.as_deref(), Some("2026-12"));
    // Підсумки місяців збігаються з операціями.
    let spent = |ym: &str| -> f64 {
        long.snap
            .ops
            .iter()
            .filter(|o| o.date.starts_with(ym))
            .map(|o| match o.kind {
                OpKind::Spend | OpKind::Refund => -o.amount,
                _ => 0.0,
            })
            .sum()
    };
    assert_eq!(long.snap.month.exp, spent(&long.snap.month.ym));
    for m in &long.snap.months {
        assert_eq!(m.exp, spent(&m.ym), "{}", m.ym);
        assert_eq!(m.exp, m.cats.iter().map(|c| c.sum).sum::<f64>(), "{}", m.ym);
    }

    let edge = make("edge").unwrap();
    let papers = edge.port(now).papers.unwrap();
    let mut rows = papers.groups.iter().flat_map(|g| &g.rows);
    assert!(rows.any(|r| r.sum.is_none()));
    assert!(edge.bills(now).note.is_some());
    assert!(edge.pay_month(now, None).note.is_some());
    let debts = edge.debts(now);
    assert!(debts
        .people
        .iter()
        .flat_map(|p| &p.items)
        .any(|d| d.sub.is_none()));
    assert_eq!(debts.back.len(), 3);
    assert!(!edge.fop(now).unwrap().terms[0].past);
    let days = all(&edge, now);
    let subs: Vec<_> = days
        .iter()
        .flat_map(|d| &d.rows)
        .map(|r| r.sub.clone())
        .collect();
    assert!(subs.iter().any(|s| s.ends_with("між своїми")));
    assert!(subs.iter().any(|s| s.ends_with("уточнюється")));
    assert!(days
        .iter()
        .flat_map(|d| &d.rows)
        .any(|r| r.sum.text == nb("−0,40_₴")));
}

#[test]
fn search_is_quick_on_fifteen_thousand_ops() {
    let mut s = snap();
    let now = s.made_at;
    let base = s.ops.clone();
    s.ops = base.into_iter().cycle().take(15_000).collect();
    let l = ledger(s);
    for q in ["", "лан", "1 842"] {
        let start = Instant::now();
        let found = l.ops(now, asked(OpFilter::All, q.into(), Period::All)).days;
        let took = start.elapsed();
        assert!(!found.is_empty());
        assert!(took.as_secs_f64() < 1.0, "{q}: {took:?}");
    }
    let _ = words(&None);
}

#[test]
fn other_currencies_are_spoken_by_code() {
    let mut s = snap();
    let now = s.made_at;
    s.invoices[0].ccy = "PLN".into();
    s.invoices[0].amount = 12.5;
    let b = ledger(s).bills(now);
    assert_eq!(b.open[0].sum.text, nb("12,50_zł"));
    assert_eq!(b.open[0].sum.spoken, "12,50 PLN");
}

#[test]
fn clock_moved_back_is_not_fresh() {
    let (l, made) = demo();
    let s = l.status(made - 5 * DAY, Reach::Offline);
    for line in [&s.bank, &s.port, &s.bills] {
        assert_eq!(line.text, "Mac не відповідає. Годинник iPhone відстає");
        assert!(line.warn);
    }
    assert!(!s.mac.text.contains("щойно"));
    // Кілька хвилин розбіжності — ще не привід лякати.
    let near = l.status(made - 300, Reach::Offline);
    assert!(!near.bank.text.contains("відстає"));
    // Екрани живуть не раніше, ніж зроблено знімок.
    assert_eq!(all(&l, made - 5 * DAY)[0].title, all(&l, made)[0].title);
    assert_eq!(
        l.home(made - 40 * DAY).months[0].days,
        l.home(made).months[0].days
    );
}

/// Усе, що `read()` пропустить із крайніми числами, має лишитися без паніки:
/// Swift кличе ці методи через `try!`.
fn hammer(l: &Ledger) {
    let times = [0, i64::MIN, i64::MAX, l.snap.made_at, 1_797_923_640];
    for now in times {
        let h = l.home(now);
        let mut shares: Vec<f64> = h.spark.iter().flat_map(|d| [d.x, d.y]).collect();
        shares.extend(h.parts.iter().map(|p| p.share));
        for m in &h.months {
            shares.extend(m.fill.iter().chain(&m.mark));
            shares.extend(m.cats.iter().map(|c| c.width));
        }
        // NaN чи нескінченність зламали б малювання.
        assert!(shares.iter().all(|x| x.is_finite()), "{shares:?}");
        for filter in [OpFilter::All, OpFilter::Out, OpFilter::In, OpFilter::Hold] {
            for query in ["", "а", "1 842,5", "-0", "99999999999999999999", "’"] {
                l.ops(now, asked(filter, query.into(), Period::All));
            }
        }
        hammer_subs(l, now);
        super::invest::sums(l, now);
        l.bills(now);
        l.debts(now);
        l.fop(now);
        for reach in [Reach::Trying, Reach::Ok, Reach::Offline] {
            l.status(now, reach);
        }
    }
    l.ops_span();
}

fn hammer_subs(l: &Ledger, now: i64) {
    for ym in [None, Some("0000-01"), Some("9999-12"), Some("рррр-мм")] {
        l.pay_month(now, ym.map(str::to_string));
    }
    let r = l.regulars(now);
    for row in r.active.into_iter().chain(r.stopped).chain(r.finds) {
        l.regular_card(now, row.key.clone());
        let mut q = asked(OpFilter::All, String::new(), Period::All);
        q.regular = Some(row.key);
        l.ops(now, q);
    }
    for i in 0..4 {
        l.op_card(i, now);
    }
}

#[test]
fn extreme_snapshots_do_not_panic() {
    let long = "щ".repeat(2_000);
    let dates = ["0000-01-01", "9999-12-31", "", "2026-99-99", "рррр-мм-дд"];
    for (amount, time, offset) in [
        (f64::MAX, i64::MAX, i32::MAX),
        (-f64::MAX, i64::MIN, i32::MIN),
        (0.0, 0, 0),
        (f64::MIN_POSITIVE, -1, -720),
    ] {
        for (n, date) in dates.iter().enumerate() {
            let name = if n % 2 == 0 {
                long.clone()
            } else {
                String::new()
            };
            let mut s = snap();
            s.made_at = time;
            s.utc_min = offset;
            s.base.ccy = name.clone();
            s.base.k = if amount == 0.0 {
                -1.0
            } else {
                f64::MIN_POSITIVE
            };
            let at = Some(time);
            let src = &mut s.sources;
            (src.mono, src.ibkr, src.binance, src.quotes, src.fx) = (at, at, at, at, at);
            src.auto_sync_min = u32::MAX;
            let c = &mut s.capital;
            c.total = amount;
            c.bank = Some(amount);
            c.inv = Some(amount);
            c.other = amount;
            c.inv_day = Some(-amount);
            for (i, p) in s.history.iter_mut().enumerate() {
                p.total = if i % 2 == 0 { amount } else { -amount };
                if i % 3 == 0 {
                    p.date = (*date).into();
                }
            }
            s.month.ym = date.get(0..7).unwrap_or_default().into();
            s.month.exp = amount;
            s.month.inc = -amount;
            s.month.prev_same_days = Some(-amount);
            s.month.prev_total = Some(amount);
            for cat in s
                .cats
                .iter_mut()
                .chain(s.months.iter_mut().flat_map(|m| &mut m.cats))
            {
                cat.sum = amount;
                cat.name = name.clone();
            }
            for m in &mut s.months {
                m.exp = amount;
                m.inc = amount;
            }
            if let Some(m) = s.months.first_mut() {
                m.ym = "0000-01".into();
            }
            for op in &mut s.ops {
                op.amount = amount;
                op.date = (*date).into();
                op.time = Some(name.clone());
                op.title = name.clone();
                op.cat = name.clone();
                op.account = name.clone();
            }
            for p in &mut s.pays {
                p.date = (*date).into();
                p.amount = Some(amount);
                p.title = name.clone();
                p.no = Some(name.clone());
            }
            if let Some(c) = &mut s.calendar {
                c.from = name.clone();
            }
            (s.subs_month, s.subs_year) = (Some(amount), Some(amount));
            for r in s.subs.iter_mut().chain(&mut s.finds) {
                r.amount = (n % 3 > 0).then_some(amount);
                r.month = Some(amount);
                r.last = Some((*date).into());
                r.next = (n % 2 == 0).then(|| (*date).into());
                r.ops = vec![u32::MAX, 3, 3];
                for text in [&mut r.key, &mut r.name, &mut r.cat] {
                    text.clone_from(&name);
                }
            }
            for p in &mut s.positions {
                p.value = Some(amount);
                p.share = Some(amount);
                p.total_pct = Some(-amount);
                p.name = name.clone();
            }
            for i in &mut s.invoices {
                i.amount = amount;
                i.ccy = name.clone();
                i.due = Some((*date).into());
                i.paid = (n % 2 == 0).then(|| (*date).into());
                i.uah = Some(amount);
                i.client = name.clone();
            }
            for d in &mut s.debts {
                d.amount = amount;
                d.date = Some((*date).into());
                d.who = name.clone();
                d.note = Some(name.clone());
                d.title = Some(name.clone());
                d.person = Some(u32::MAX);
            }
            s.debts_back = s.debts.clone();
            if let Some(f) = &mut s.fop {
                (f.income, f.ep, f.vz, f.esv, f.total) = (amount, amount, amount, amount, amount);
                (f.declare, f.pay) = ((*date).into(), (*date).into());
                (f.year, f.last_q) = (u16::MAX, u8::MAX);
                (f.ep_pct, f.accounts_n) = (Some(amount), u32::MAX);
                f.account = None;
            }
            let mut l = ledger(s);
            l.saved_at = time;
            l.stale = n % 2 == 0;
            hammer(&l);
        }
    }
    let mut s = snap();
    s.history.clear();
    s.cats.clear();
    s.months.clear();
    s.ops.clear();
    s.pays.clear();
    s.positions.clear();
    s.invoices.clear();
    s.debts.clear();
    s.debts_back.clear();
    hammer(&ledger(s));
}
