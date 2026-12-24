//! Періоди, їхні суми, календар і назви.

use phone_core::{Op, OpKind, Snapshot};

use super::asked;
use super::screens::{ledger, nb, snap, words};
use crate::ledger::demo::make;
use crate::period::prev_bounds;
use crate::when::Date;
use crate::*;

fn date(s: &str) -> Date {
    Date::parse(s).unwrap()
}

fn day(d: Date) -> String {
    format!("{}-{:02}", d.month().key(), d.d)
}

fn custom(from: &str, to: &str) -> Period {
    Period::Custom {
        from: from.into(),
        to: to.into(),
    }
}

fn month(ym: &str) -> Period {
    Period::Month { ym: ym.into() }
}

fn op(day: &str, kind: OpKind, cat: &str, amount: f64) -> Op {
    Op {
        date: day.into(),
        time: None,
        kind,
        title: "Вигадана крамниця".into(),
        cat: cat.into(),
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

/// Знімок із двома операціями: найдавнішою й останньою.
fn between(first: &str, last: &str) -> Ledger {
    let mut s = snap();
    s.ops = vec![
        op(last, OpKind::Spend, "Різне", -10.0),
        op(first, OpKind::Spend, "Різне", -10.0),
    ];
    s.months.clear();
    s.made_at = date(last).days() * 86_400 + 43_200;
    s.utc_min = 0;
    s.month.ym = date(last).month().key();
    ledger(s)
}

fn bounds(l: &Ledger, p: &Period) -> Option<(String, String)> {
    l.period_bounds(l.snap.made_at, p.clone())
        .map(|b| (b.from, b.to))
}

fn pair(a: &str, b: &str) -> Option<(String, String)> {
    Some((a.into(), b.into()))
}

/// Очікуване порахували `periodRange()` і `prevPeriod()` з app.template.html у
/// node на тих самих датах (DMIN = 2020-01-01): телефон і Mac мають різати
/// час однаково, інакше числа за «3 місяці» розійдуться.
#[test]
fn bounds_match_the_mac() {
    type Row = (&'static str, Period, [&'static str; 2], [&'static str; 2]);
    let rows: Vec<Row> = vec![
        (
            "2026-12-22",
            Period::Three,
            ["2026-10-01", "2026-12-22"],
            ["2026-07-01", "2026-09-22"],
        ),
        (
            "2026-12-22",
            Period::Half,
            ["2026-07-01", "2026-12-22"],
            ["2026-01-01", "2026-06-22"],
        ),
        (
            "2026-12-22",
            Period::Year,
            ["2026-01-01", "2026-12-22"],
            ["2025-01-01", "2025-12-22"],
        ),
        (
            "2026-03-31",
            Period::Three,
            ["2026-01-01", "2026-03-31"],
            ["2025-10-01", "2025-12-31"],
        ),
        (
            "2026-03-31",
            Period::Half,
            ["2025-10-01", "2026-03-31"],
            ["2025-04-01", "2025-09-30"],
        ),
        (
            "2026-03-31",
            Period::Year,
            ["2025-04-01", "2026-03-31"],
            ["2024-04-01", "2025-03-31"],
        ),
        (
            "2026-02-28",
            Period::Three,
            ["2025-12-01", "2026-02-28"],
            ["2025-09-01", "2025-11-30"],
        ),
        (
            "2026-02-28",
            Period::Year,
            ["2025-03-01", "2026-02-28"],
            ["2024-03-01", "2025-02-28"],
        ),
        (
            "2027-01-15",
            Period::Three,
            ["2026-11-01", "2027-01-15"],
            ["2026-08-01", "2026-10-15"],
        ),
        (
            "2027-01-15",
            Period::Year,
            ["2026-02-01", "2027-01-15"],
            ["2025-02-01", "2026-01-15"],
        ),
        (
            "2024-02-29",
            Period::Three,
            ["2023-12-01", "2024-02-29"],
            ["2023-09-01", "2023-11-30"],
        ),
        (
            "2024-02-29",
            Period::Year,
            ["2023-03-01", "2024-02-29"],
            ["2022-03-01", "2023-02-28"],
        ),
        (
            "2026-05-31",
            Period::Three,
            ["2026-03-01", "2026-05-31"],
            ["2025-12-01", "2026-02-28"],
        ),
        (
            "2026-04-30",
            Period::Half,
            ["2025-11-01", "2026-04-30"],
            ["2025-05-01", "2025-10-31"],
        ),
        (
            "2027-01-15",
            custom("2026-12-25", "2027-01-10"),
            ["2026-12-25", "2027-01-10"],
            ["2026-12-08", "2026-12-24"],
        ),
        (
            "2027-01-15",
            custom("2026-03-01", "2026-03-31"),
            ["2026-03-01", "2026-03-31"],
            ["2026-01-29", "2026-02-28"],
        ),
        (
            "2027-01-15",
            custom("2024-02-28", "2024-03-01"),
            ["2024-02-28", "2024-03-01"],
            ["2024-02-25", "2024-02-27"],
        ),
        (
            "2027-01-15",
            custom("2026-11-03", "2026-11-17"),
            ["2026-11-03", "2026-11-17"],
            ["2026-10-19", "2026-11-02"],
        ),
    ];
    for (last, p, now, prev) in rows {
        let l = between("2020-01-01", last);
        assert_eq!(bounds(&l, &p), pair(now[0], now[1]), "{last} {p:?}");
        let got = prev_bounds(&p, date(now[0]), date(now[1]));
        let got = got.map(|(a, b)| (day(a), day(b)));
        assert_eq!(got, pair(prev[0], prev[1]), "{last} {p:?}");
    }
    let l = between("2020-01-01", "2026-12-22");
    assert_eq!(bounds(&l, &Period::All), pair("2020-01-01", "2026-12-22"));
    assert!(prev_bounds(&Period::All, date("2020-01-01"), date("2026-12-22")).is_none());
}

#[test]
fn month_is_whole_and_the_current_one_ends_today() {
    let l = between("2020-01-01", "2026-12-22");
    assert_eq!(
        bounds(&l, &month("2026-02")),
        pair("2026-02-01", "2026-02-28")
    );
    assert_eq!(
        bounds(&l, &month("2024-02")),
        pair("2024-02-01", "2024-02-29")
    );
    assert_eq!(
        bounds(&l, &month("2026-12")),
        pair("2026-12-01", "2026-12-22")
    );
}

#[test]
fn custom_is_clipped_and_reversed_ends_swap() {
    let l = between("2026-03-05", "2026-12-22");
    let want = pair("2026-03-05", "2026-12-22");
    assert_eq!(bounds(&l, &custom("2020-01-01", "2030-01-01")), want);
    assert_eq!(bounds(&l, &custom("2030-01-01", "2020-01-01")), want);
    assert_eq!(
        bounds(&l, &custom("2026-05-09", "2026-05-02")),
        pair("2026-05-02", "2026-05-09")
    );
}

#[test]
fn crooked_input_is_an_empty_answer() {
    let l = make("long").unwrap();
    let now = l.snap.made_at;
    for bad in [
        month("2026-13"),
        month(""),
        month("грудень"),
        custom("2026-02-31", "2026-03-01"),
        custom("", "2026-03-01"),
        custom("2026-01-01", "щось"),
    ] {
        assert_eq!(bounds(&l, &bad), None, "{bad:?}");
        let card = l.period_card(now, bad.clone());
        assert_eq!(card.exp.text, nb("0_₴"), "{bad:?}");
        assert!(card.cats.is_empty() && card.title.is_empty() && card.pace.is_none());
        assert_eq!(l.period_title(now, bad.clone()), "");
        let found = l.ops(now, asked(OpFilter::All, String::new(), bad));
        assert!(found.days.is_empty());
    }
    for bad in ["", "2026-13", "грудень"] {
        assert!(l.calendar(bad.into(), now).days.is_empty());
    }
    assert_eq!(l.cal_range("".into(), "2026-01-01".into(), now), "");
    // Крайній рік не має ні панікувати, ні крутити місяці тисячоліттями.
    let far = l.period_card(now, month("9999-12"));
    assert_eq!(far.exp.text, nb("0_₴"));
}

/// Усе, що видно на картці місяця.
fn face(c: &MonthCard) -> (String, String, Vec<(String, String)>) {
    let cats = c
        .cats
        .iter()
        .map(|c| (c.name.clone(), c.sum.text.clone()))
        .collect();
    (c.exp.text.clone(), c.inc.text.clone(), cats)
}

#[test]
fn a_full_month_from_ops_equals_months() {
    let l = make("long").unwrap();
    let now = l.snap.made_at;
    let mut bare: Snapshot = (*l.snap).clone();
    bare.months.clear();
    let bare = ledger(bare);
    let home = l.home(now);
    assert!(home.months.len() > 20);
    // Без поточного: він неповний. Найдавніший обрізаний початком `ops`.
    for card in home.months.iter().skip(1) {
        let from_ops = bare.period_card(now, month(&card.ym));
        assert_eq!(face(&from_ops), face(card), "{}", card.ym);
    }
}

/// Повні місяці — ті, що порахував Mac, а не перерахунок телефона.
#[test]
fn full_months_come_from_the_mac() {
    let mut s = (*make("long").unwrap().snap).clone();
    s.months[2].exp = 7_000_000.0;
    let ym = s.months[2].ym.clone();
    let l = ledger(s);
    let now = l.snap.made_at;
    let end = crate::when::Month::parse(&ym).unwrap().len();
    let whole = l.period_card(now, custom(&format!("{ym}-01"), &format!("{ym}-{end:02}")));
    assert_eq!(whole.exp.text, nb("7_000_000_₴"));
    // Неповний — з операцій.
    let part = l.period_card(now, custom(&format!("{ym}-02"), &format!("{ym}-{end:02}")));
    assert_ne!(part.exp.text, nb("7_000_000_₴"));
}

#[test]
fn edges_are_summed_by_kind() {
    let mut s = snap();
    s.months.clear();
    s.ops = vec![
        op("2026-12-22", OpKind::Spend, "Кафе", -5.0),
        op("2026-10-20", OpKind::Spend, "Кафе", -100.0),
        op("2026-10-19", OpKind::Refund, "Кафе", 30.0),
        op("2026-10-18", OpKind::Income, "Дохід", 500.0),
        op("2026-10-17", OpKind::Move, "Переказ", -900.0),
        op("2026-10-16", OpKind::Spend, "Дім", -100.0),
        op("2026-10-01", OpKind::Spend, "Дім", -1.0),
    ];
    let now = s.made_at;
    let card = ledger(s).period_card(now, custom("2026-10-02", "2026-10-30"));
    assert_eq!(card.exp.text, nb("170_₴"));
    assert_eq!(card.inc.text, nb("500_₴"));
    assert_eq!(
        face(&card).2,
        [
            ("Дім".to_string(), nb("100_₴")),
            ("Кафе".to_string(), nb("70_₴"))
        ]
    );
}

#[test]
fn trimmed_oldest_ops_do_not_spoil_all_time() {
    let whole = make("long").unwrap();
    let now = whole.snap.made_at;
    let mut s = (*whole.snap).clone();
    s.ops.truncate(200);
    let cut = ledger(s);
    let a = whole.period_card(now, Period::All);
    let b = cut.period_card(now, Period::All);
    assert_eq!(face(&a), face(&b));
}

#[test]
fn month_card_is_exactly_the_home_one() {
    for name in ["live", "long", "empty", "edge", "usd"] {
        let l = make(name).unwrap();
        let now = l.snap.made_at;
        for card in l.home(now).months {
            let same = l.period_card(now, month(&card.ym));
            assert_eq!(face(&same), face(&card), "{name} {}", card.ym);
            assert_eq!(same.ym, card.ym);
            assert_eq!(same.title, card.title);
            assert_eq!(same.days, card.days);
            assert_eq!(same.fill, card.fill);
            assert_eq!(same.mark, card.mark);
            assert_eq!(words(&same.pace), words(&card.pace));
        }
    }
}

#[test]
fn a_longer_card_has_title_days_and_comparison() {
    let l = make("long").unwrap();
    let now = l.snap.made_at;
    let c = l.period_card(now, Period::Three);
    assert_eq!(c.ym, "");
    assert_eq!(c.title, "1 жов — 22 гру");
    assert_eq!(c.days.as_deref(), Some("83 дні"));
    let pace = words(&c.pace).unwrap();
    assert!(pace.ends_with("ніж за 1 лип — 22 вер"), "{pace}");
    assert!(c.fill.is_some() && c.mark.is_some());

    let all = l.period_card(now, Period::All);
    assert_eq!(all.title, "Увесь час");
    assert!(all.pace.is_none() && all.fill.is_none() && all.mark.is_none());

    // Попередній відрізок починається раніше за першу операцію.
    let short = between("2026-01-01", "2026-12-22");
    assert!(short
        .period_card(short.snap.made_at, Period::Year)
        .pace
        .is_none());
}

#[test]
fn period_names() {
    let l = between("2025-01-01", "2026-12-22");
    let now = l.snap.made_at;
    let name = |p| l.period_title(now, p);
    assert_eq!(name(month("2026-12")), "Грудень");
    assert_eq!(name(month("2025-10")), "Жовтень 2025");
    assert_eq!(name(Period::Three), "3 місяці");
    assert_eq!(name(Period::Half), "Півроку");
    assert_eq!(name(Period::Year), "Рік");
    assert_eq!(name(Period::All), "Весь час");
    assert_eq!(name(custom("2026-11-03", "2026-11-17")), "3–17 лис");
    assert_eq!(name(custom("2026-11-03", "2026-11-03")), "3 лис");
    assert_eq!(name(custom("2026-10-28", "2026-11-03")), "28 жов — 3 лис");
    assert_eq!(name(custom("2025-11-03", "2025-11-17")), "3–17 лис 2025");
    assert_eq!(
        name(custom("2025-12-28", "2026-01-03")),
        "28 гру 2025 — 3 січ 2026"
    );
}

#[test]
fn chosen_range_is_spelled_out() {
    let l = between("2020-01-01", "2026-12-22");
    let now = l.snap.made_at;
    let say = |a: &str, b: &str| l.cal_range(a.into(), b.into(), now);
    assert_eq!(
        say("2026-11-03", "2026-11-17"),
        "3 — 17 листопада 2026, 15 днів"
    );
    assert_eq!(
        say("2026-11-17", "2026-11-03"),
        "3 — 17 листопада 2026, 15 днів"
    );
    assert_eq!(say("2026-11-03", "2026-11-03"), "3 листопада 2026, 1 день");
    assert_eq!(
        say("2026-10-28", "2026-11-03"),
        "28 жовтня — 3 листопада 2026, 7 днів"
    );
    assert_eq!(
        say("2025-12-28", "2026-01-03"),
        "28 грудня 2025 — 3 січня 2026, 7 днів"
    );
}

#[test]
fn calendar_month() {
    let mut s = snap();
    s.ops = vec![
        op("2026-12-22", OpKind::Spend, "Кафе", -100.0),
        op("2026-12-10", OpKind::Spend, "Кафе", -400.0),
        op("2026-12-09", OpKind::Income, "Дохід", 900.0),
        op("2026-12-08", OpKind::Move, "Переказ", -900.0),
        op("2026-11-04", OpKind::Spend, "Кафе", -25.0),
    ];
    // Місяці demo-знімка сягають раніше за ці операції.
    s.months.clear();
    let now = s.made_at;
    let l = ledger(s);
    let dec = l.calendar("2026-12".into(), now);
    assert_eq!(dec.title, "Грудень 2026");
    // 1 грудня 2026 — вівторок.
    assert_eq!((dec.lead, dec.days.len()), (1, 31));
    assert_eq!(
        (dec.prev.as_deref(), dec.next.as_deref()),
        (Some("2026-11"), None)
    );
    let day = |n: usize| &dec.days[n - 1];
    assert_eq!((day(10).level, day(22).level), (1.0, 0.5));
    assert_eq!((day(9).level, day(8).level, day(1).level), (0.0, 0.0, 0.0));
    assert!(day(22).on && day(1).on && !day(23).on);
    assert!(day(22).today && !day(21).today);
    assert_eq!((day(3).iso.as_str(), day(3).n), ("2026-12-03", 3));
    assert_eq!(day(3).spoken, "3 грудня 2026, четвер");

    let nov = l.calendar("2026-11".into(), now);
    assert_eq!(nov.lead, 6);
    assert_eq!(
        (nov.prev.as_deref(), nov.next.as_deref()),
        (None, Some("2026-12"))
    );
    assert!(!nov.days[2].on && nov.days[3].on);
}

/// 2026 рік має 53 тижні: перший і останній дні не губляться.
#[test]
fn calendar_covers_a_53_week_year() {
    let l = between("2026-01-01", "2027-01-03");
    let now = l.snap.made_at;
    let jan = l.calendar("2026-01".into(), now);
    assert_eq!((jan.lead, jan.days.len()), (3, 31));
    let dec = l.calendar("2026-12".into(), now);
    assert_eq!((dec.lead, dec.days.len()), (1, 31));
    assert_eq!(l.calendar("2027-01".into(), now).lead, 4);
    let years = l.cal_years(now);
    let titles: Vec<&str> = years.iter().map(|y| y.title.as_str()).collect();
    assert_eq!(titles, ["2027", "2026"]);
    let on: Vec<&str> = years[0]
        .months
        .iter()
        .filter(|m| m.on)
        .map(|m| m.ym.as_str())
        .collect();
    assert_eq!(on, ["2027-01"]);
    assert_eq!(years[1].months.iter().filter(|m| m.on).count(), 12);
    assert_eq!(years[1].months[0].short, "Січ");
}

#[test]
fn ops_by_period_and_category() {
    let mut s = snap();
    s.ops = vec![
        op("2026-12-22", OpKind::Spend, "Кафе", -100.0),
        op("2026-11-10", OpKind::Spend, "Дім", -300.0),
        op("2026-11-09", OpKind::Income, "Дохід", 900.0),
        op("2026-11-08", OpKind::Move, "Кафе", -50.0),
        op("2026-11-07", OpKind::Spend, "Кафе", -20.0),
    ];
    let now = s.made_at;
    let l = ledger(s);
    let ask = |p, cat: Option<&str>| {
        l.ops(
            now,
            OpsQuery {
                filter: OpFilter::All,
                query: String::new(),
                period: p,
                cat: cat.map(str::to_string),
                sub: None,
                merchant: None,
                regular: None,
                counted: false,
                sort: OpSort::Date,
                ascending: false,
            },
        )
    };
    let nov = ask(month("2026-11"), None);
    assert_eq!(nov.days.len(), 4);
    assert_eq!(nov.sum.title.text, nb("Витрати 320_₴ · Надходження 900_₴"));
    assert_eq!(
        nov.sum.title.hidden,
        nb("Витрати ••••_₴ · Надходження ••••_₴")
    );
    assert_eq!(nov.sum.count, "4 операції");
    let cafe = ask(Period::All, Some("Кафе"));
    assert_eq!(cafe.sum.count, "3 операції");
    assert_eq!(cafe.sum.title.text, nb("Витрати 120_₴ · Надходження 0_₴"));
    let one = ask(month("2026-12"), Some("Кафе"));
    assert_eq!(one.sum.count, "1 операція");
    assert!(ask(month("2026-09"), None).days.is_empty());
    assert_eq!(ask(month("2026-09"), None).sum.count, "0 операцій");
}
