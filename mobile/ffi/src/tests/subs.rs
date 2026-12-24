//! Підписки й календар платежів.

use super::screens::{demo, ledger, snap, text};
use super::*;
use crate::ledger::demo::make;
use crate::{CardRow, PayMonth, RegularCard, RegularRow};

fn nb(s: &str) -> String {
    s.replace('_', "\u{a0}")
}

fn month(l: &Ledger, now: i64, ym: &str) -> PayMonth {
    l.pay_month(now, Some(ym.into()))
}

fn names(rows: &[RegularRow]) -> Vec<&str> {
    rows.iter().map(|r| r.title.as_str()).collect()
}

fn card(l: &Ledger, now: i64, title: &str) -> RegularCard {
    let r = l.regulars(now);
    let all = [&r.active, &r.stopped, &r.finds, &r.off];
    let mut all = all.into_iter().flatten();
    let key = all.find(|r| r.title == title).unwrap().key.clone();
    l.regular_card(now, key).unwrap()
}

fn shown(rows: &[CardRow]) -> Vec<String> {
    let line = |r: &CardRow| format!("{}: {}", r.label, r.text);
    rows.iter().map(line).collect()
}

#[test]
fn calendar_shows_the_whole_month() {
    let (l, now) = demo();
    let m = l.pay_month(now, None);
    assert_eq!((m.ym.as_str(), m.title.as_str()), ("2026-12", "Грудень"));
    assert!(m.current);
    // Разом із тим, що вже списалось; попереду — лише інтернет і спортзал.
    assert_eq!(m.out.text, nb("20_494_₴"));
    assert_eq!(m.inc.text, nb("67_080_₴"));
    assert_eq!(m.left.text, nb("Ще попереду 1_250_₴"));
    assert_eq!(m.left.hidden, nb("Ще попереду ••••_₴"));
    assert!(m.note.is_none());
    let rows: Vec<_> = m
        .rows
        .iter()
        .map(|r| (r.day.as_str(), r.sub.as_str(), r.past))
        .collect();
    assert_eq!(
        rows,
        [
            ("5", "Підписка, минуло", true),
            ("7", "Підписка, минуло", true),
            ("16", "Рахунок 2026-038, минуло", true),
            ("18", "Підписка, минуло", true),
            ("23", "Підписка, завтра", false),
            ("26", "Дивіденди, через 4 дні", false),
            ("28", "Рахунок 2026-041, через 6 днів", false),
            ("30", "Підписка, через 8 днів", false),
        ]
    );
    let today = l.pay_month(now + 86_400, None);
    assert_eq!(today.rows[4].sub, "Підписка, сьогодні");
}

#[test]
fn calendar_turns_from_edge_to_edge() {
    let (l, now) = demo();
    let mut m = month(&l, now, "2025-12");
    assert_eq!(m.title, "Грудень 2025");
    assert!(m.prev.is_none() && m.rows.is_empty());
    assert_eq!(m.left.text, "Місяць уже минув");
    let mut seen = 1;
    while let Some(next) = m.next.clone() {
        let before = m.ym;
        m = month(&l, now, &next);
        assert_eq!(m.prev, Some(before));
        seen += 1;
    }
    assert_eq!((seen, m.ym.as_str()), (25, "2027-12"));
    // Поза краями — найближчий край, а не порожній місяць, якого знімок не знає.
    assert_eq!(month(&l, now, "2031-05").ym, "2027-12");
    assert_eq!(month(&l, now, "2019-05").ym, "2025-12");
    assert_eq!(month(&l, now, "казна-що").ym, "2026-12");
    let years_later = now + 3 * 366 * 86_400;
    let m = l.pay_month(years_later, None);
    assert_eq!((m.ym.as_str(), m.current), ("2027-12", false));
}

#[test]
fn event_without_money_is_not_an_unknown_sum() {
    let (l, now) = demo();
    let m = month(&l, now, "2027-02");
    let tax: Vec<_> = m.rows.iter().filter(|r| r.title.contains("Q4")).collect();
    assert_eq!(tax.len(), 2);
    assert!(tax[0].title.starts_with("Декларація") && tax[0].sum.is_none() && !tax[0].unknown);
    assert!(tax[1].title.starts_with("Сплатити") && tax[1].sum.is_none() && tax[1].unknown);
    assert_eq!(m.note.as_deref(), Some("Без 1 платежу: суми ще немає"));
    assert_eq!(m.title, "Лютий 2027");
    assert_eq!(m.left.text, nb("Ще попереду 20_494_₴"));
}

#[test]
fn old_copy_knows_two_months() {
    let l = make("solo").unwrap();
    let now = l.snap.made_at;
    let m = l.pay_month(now, None);
    assert_eq!((m.ym.as_str(), m.rows.len()), ("2026-12", 4));
    assert!(m.prev.is_none());
    let m = month(&l, now, &m.next.unwrap());
    assert_eq!(m.ym, "2027-01");
    assert!(m.next.is_none() && !m.rows.is_empty());
    assert!(!l.regulars(now).known);
}

#[test]
fn subscriptions_are_split_and_totalled() {
    let (l, now) = demo();
    let r = l.regulars(now);
    assert!(r.known);
    assert_eq!(r.month.text, nb("20_536_₴"));
    assert_eq!(r.year.text, nb("246_426_₴"));
    assert_eq!(text(&r.month_alt), Some(nb("≈_495_$").as_str()));
    assert_eq!(r.count, "6 активних, 1 зупинена");
    assert_eq!(
        names(&r.active),
        [
            "Інтернет вдома",
            "Спортзал",
            "Оренда",
            "Музика, сімейна",
            "Хмарне сховище",
            "Домен сайту"
        ]
    );
    assert_eq!(names(&r.stopped), ["Журнал «Поле»"]);
    assert_eq!(
        names(&r.finds),
        ["Застосунок для нотаток", "Супермаркет «Лан»"]
    );

    let first = &r.active[0];
    assert_eq!((first.day.as_str(), first.mon.as_str()), ("23", "гру"));
    assert_eq!(first.sub, "щомісяця, завтра");
    assert_eq!(text(&first.sum), Some(nb("350_₴").as_str()));
    assert!(first.own.is_none());
    let cloud = &r.active[4];
    assert_eq!(text(&cloud.own), Some(nb("10_$").as_str()));
    assert_eq!(r.active[5].sub, "щороку, через 82 дні");
    assert_eq!(r.stopped[0].sub, "щомісяця, востаннє 2 вересня");
    assert!(r.stopped[0].day.is_empty() && r.stopped[0].mon.is_empty());
    assert_eq!(r.finds[1].sub, "щотижня, впевненість середня");
    // Копія пролежала тиждень: списання, що мало бути, лишається з датою.
    let late = l.regulars(now + 7 * 86_400);
    assert_eq!(late.active[0].sub, "щомісяця, 6 днів тому");
}

#[test]
fn sum_in_the_shown_currency_is_the_exact_one() {
    let (l, now) = demo();
    let usd = l.shown_in("USD".into());
    let r = usd.regulars(now);
    let cloud = &r.active[4];
    assert_eq!(text(&cloud.sum), Some(nb("10_$").as_str()));
    assert!(cloud.own.is_none(), "двічі те саме не пишемо");
    let music = &r.active[3];
    assert_eq!(text(&music.own), Some(nb("6,80_€").as_str()));

    // Курсу немає: лишається сума у валюті підписки, а не старі гривні.
    let mut s = snap();
    (s.subs[5].amount, s.subs[5].month) = (None, None);
    let l = ledger(s);
    let cloud = &l.regulars(now).active[4];
    assert_eq!(text(&cloud.sum), Some(nb("10_$").as_str()));
    assert!(cloud.own.is_none());
}

#[test]
fn card_tells_what_the_mac_tells() {
    let (l, now) = demo();
    let c = card(&l, now, "Домен сайту");
    assert_eq!((c.every.as_str(), c.find), ("щороку", false));
    assert_eq!(
        shown(&c.rows),
        [
            "Наступне списання: 14 березня 2027, через 82 дні".to_string(),
            "Останнє списання: 14 березня".into(),
            nb("На місяць: 42_₴"),
            "Категорія: Робота".into(),
            "Як визначено: додано вручну".into(),
        ]
    );
    assert!(c.rows[2].hidden.contains("••••"));
    assert!(c.ops.is_none(), "немає ні привʼязаних, ні з такою назвою");

    let c = card(&l, now, "Журнал «Поле»");
    assert_eq!(shown(&c.rows)[0], "Стан: зупинена");
    let c = card(&l, now, "Супермаркет «Лан»");
    assert!(c.find && !c.by_name);
    assert_eq!(c.ops.as_deref(), Some("Показати 3 операції"));
    assert!(shown(&c.rows).contains(&"Впевненість: середня".to_string()));
    assert!(l.regular_card(now, "0".repeat(16)).is_none());
}

#[test]
fn switched_off_ones_are_listed_and_say_how_to_return() {
    let (_, now) = demo();
    let mut s = snap();
    s.can_change = true;
    let l = ledger(s);
    let r = l.regulars(now);
    assert_eq!(names(&r.off), ["Кіно вдома", "Старий хостинг"]);
    assert_eq!(r.off_count, "2 підписки");
    assert_eq!(r.count, "6 активних, 1 зупинена", "вимкнені не рахуються");
    // Списання свіжі, та наступного вимкнена не чекає: дати ліворуч немає.
    assert_eq!(r.off[0].sub, "щомісяця, востаннє 11 грудня");
    assert!(r.off[0].day.is_empty());

    let c = card(&l, now, "Кіно вдома");
    assert_eq!(shown(&c.rows)[0], "Стан: вимкнена");
    assert!(!shown(&c.rows).iter().any(|r| r.starts_with("Наступне")));
    let back = c.restore.unwrap();
    assert!(!back.asks && back.why.is_none());
    let back = card(&l, now, "Старий хостинг").restore.unwrap();
    assert!(back.asks);
    assert_eq!(back.next.as_deref(), Some("2027-01-04"));
    assert!(card(&l, now, "Журнал «Поле»").restore.unwrap().asks);
    for name in ["Оренда", "Супермаркет «Лан»"] {
        assert!(card(&l, now, name).restore.is_none(), "{name}");
    }

    // Вимкнути можна лише своє: активне чи зупинене.
    for (name, can) in [
        ("Оренда", true),
        ("Журнал «Поле»", true),
        ("Кіно вдома", false),
        ("Супермаркет «Лан»", false),
    ] {
        assert_eq!(card(&l, now, name).can_off, can, "{name}");
    }

    // Перемикач на Mac вимкнено: кнопки немає, є пояснення.
    let locked = ledger(snap());
    assert!(!card(&locked, now, "Оренда").can_off);
    let why = card(&locked, now, "Кіно вдома").restore.unwrap().why;
    assert!(why.unwrap().contains("Налаштування"));

    // Старий Mac команди не знає: зупинена виглядає, як і раніше.
    let mut s = snap();
    (s.can_change, s.subs_off) = (true, None);
    let old = ledger(s);
    assert!(card(&old, now, "Журнал «Поле»").restore.is_none());
    assert!(old.regulars(now).off.is_empty());
    // Вчорашній Mac повертати вже вміє, а вимикати — ще ні.
    let mut s = snap();
    (s.can_change, s.can_sub_off) = (true, false);
    let c = card(&ledger(s), now, "Журнал «Поле»");
    assert!(c.restore.is_some() && !c.can_off);
}

#[test]
fn next_charge_is_picked_only_from_today_on() {
    let (l, now) = demo();
    let december = l.coming_month("2026-12".into(), now);
    let on: Vec<u32> = december.days.iter().filter(|d| d.on).map(|d| d.n).collect();
    assert_eq!((on.first(), on.last()), (Some(&22), Some(&31)));
    assert!(december.prev.is_none());
    let january = l.coming_month("2027-01".into(), now);
    assert!(january.days.iter().all(|d| d.on));
    assert_eq!(january.prev.as_deref(), Some("2026-12"));
}

#[test]
fn operations_of_a_subscription_are_the_linked_ones() {
    let (l, now) = demo();
    let ids = |key: &str| -> Vec<u32> {
        let mut q = asked(OpFilter::All, String::new(), Period::All);
        q.regular = Some(key.into());
        let days = l.ops(now, q).days;
        days.iter().flat_map(|d| &d.rows).map(|r| r.id).collect()
    };
    assert_eq!(ids(&l.snap.finds[1].key), [2, 9, 15]);
    assert!(ids(&l.snap.subs[0].key).is_empty());
    // Підписку прибрали, поки список був відкритий.
    assert!(ids("ffffffffffffffff").is_empty());

    // Привʼязок немає, але є однойменні: Mac теж шукає за назвою.
    let mut s = snap();
    s.subs[5].ops.clear();
    let c = card(&ledger(s), now, "Хмарне сховище");
    assert!(c.by_name);
    assert_eq!(c.ops.as_deref(), Some("Показати 1 операцію"));
}

#[test]
fn operation_card_names_its_subscription() {
    let (l, now) = demo();
    let row = |l: &Ledger, id: u32| {
        let rows = l.op_card(id, now).unwrap().rows;
        rows.into_iter().find(|r| r.label == "Підписка")
    };
    let music = row(&l, 17).unwrap();
    assert_eq!(music.text, nb("Музика, сімейна, щомісяця, 329_₴"));
    assert_eq!(music.hidden, nb("Музика, сімейна, щомісяця, ••••_₴"));
    assert!(row(&l, 0).is_none());
    // Знайдена, але не підтверджена — ще не підписка.
    assert!(row(&l, 2).is_none());
}

#[test]
fn every_demo_keeps_subscription_links() {
    for name in ["live", "long", "edge", "usd"] {
        let l = make(name).unwrap();
        for r in l.snap.subs.iter().chain(&l.snap.finds) {
            for i in &r.ops {
                let op = &l.snap.ops[usize::try_from(*i).unwrap()];
                assert_eq!(op.title, r.name, "{name}");
            }
        }
    }
    let edge = make("edge").unwrap();
    let r = edge.regulars(edge.snap.made_at);
    let last = r.active.last().unwrap();
    assert_eq!(text(&last.sum), Some(nb("1_234_567,50_zł").as_str()));
}
