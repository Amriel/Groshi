//! Картка операції, пошук, порядок і подробиці «Огляду» на `demo.json`.

use phone_core::{Op, OpKind, Snapshot};

use super::asked;
use super::screens::{ledger, nb, snap};
use crate::ledger::demo::make;
use crate::*;

fn month() -> Period {
    Period::Month {
        ym: "2026-12".into(),
    }
}

fn demo() -> (Ledger, i64) {
    let s = snap();
    let now = s.made_at;
    (ledger(s), now)
}

/// Місце операції в знімку за її `id`.
fn at(l: &Ledger, id: &str) -> u32 {
    let i = l
        .snap
        .ops
        .iter()
        .position(|o| o.id.as_deref() == Some(id))
        .unwrap();
    u32::try_from(i).unwrap()
}

fn card(l: &Ledger, id: &str) -> OpCard {
    l.op_card(at(l, id), l.snap.made_at).unwrap()
}

fn labels(c: &OpCard) -> Vec<&str> {
    c.rows.iter().map(|r| r.label.as_str()).collect()
}

fn value<'a>(c: &'a OpCard, label: &str) -> &'a CardRow {
    c.rows.iter().find(|r| r.label == label).unwrap()
}

#[test]
fn card_of_a_spend() {
    let (l, _) = demo();
    let c = card(&l, "d01");
    assert_eq!(c.title, "Пекарня на розі");
    assert_eq!(c.amount.text, nb("−164,00_₴"));
    assert_eq!(c.alt.as_ref().unwrap().text, nb("≈_−3,95_$"));
    assert_eq!(c.cat, "Кафе");
    assert_eq!(c.same, "Усі 1 операція «Пекарня на розі»");
    assert_eq!(
        labels(&c),
        [
            "Дата і час",
            "Коментар",
            "Підкатегорія",
            "MCC",
            "Рахунок",
            "Кешбек",
            "Баланс після",
            "Статус"
        ]
    );
    assert_eq!(value(&c, "Дата і час").text, "22 грудня 2026, 09:02");
    assert_eq!(value(&c, "MCC").text, "5814 — Фастфуд і кавʼярні");
    let cashback = value(&c, "Кешбек");
    assert_eq!(cashback.text, nb("+1,64_₴"));
    assert_eq!(cashback.hidden, nb("+••••_₴"));
    assert!(cashback.spoken.starts_with("плюс 1,64"));
    assert_eq!(value(&c, "Баланс після").text, nb("50_000,00_₴"));
}

#[test]
fn card_of_an_income_a_currency_and_a_manual_one() {
    let (l, _) = demo();
    let income = card(&l, "d04");
    assert_eq!(value(&income, "Нотатка").text, "Оплата за рахунком");
    assert_eq!(value(&income, "Контрагент").text, "Nordlys AB");
    assert!(!labels(&income).contains(&"MCC"));

    let usd = card(&l, "d08");
    assert_eq!(value(&usd, "Списано з рахунку").text, nb("−10,00_$"));
    assert_eq!(value(&usd, "Курс").text, nb("1_$ = 41,50_₴"));
    assert_eq!(value(&usd, "У валюті операції").text, nb("−10,00_$"));
    // Комісія й баланс — у валюті рахунку.
    assert_eq!(value(&usd, "Комісія").text, nb("0,20_$"));
    assert_eq!(value(&usd, "Баланс після").text, nb("1_190,50_$"));
    assert!(usd.alt.is_none(), "долар уже є в оригіналі");

    let manual = card(&l, "d19");
    assert!(value(&manual, "Джерело").text.starts_with("додано вручну"));
    let gift = card(&l, "d05");
    assert_eq!(value(&gift, "Ваша примітка").text, "Подарунок Олі");
    assert_eq!(value(&gift, "Позначка").text, "подарунок");
}

#[test]
fn refund_and_pair_lead_both_ways() {
    let (l, _) = demo();
    let back = card(&l, "d11");
    let row = value(&back, "Це повернення");
    assert_eq!(row.text, nb("за покупку 13 грудня 2026 на 890,00_₴"));
    assert_eq!(row.hidden, nb("за покупку 13 грудня 2026 на ••••_₴"));
    assert_eq!(row.link, Some(at(&l, "d13")));
    let bought = card(&l, "d13");
    let row = value(&bought, "Повернено");
    assert_eq!(row.text, nb("890,00_₴ · 15 грудня 2026 · повністю"));
    assert_eq!(row.link, Some(at(&l, "d11")));

    let from = card(&l, "d14");
    let row = value(&from, "Парна операція");
    assert_eq!(row.text, "зарахування на «ФОП, гривня» 12 грудня 2026");
    assert_eq!(row.link, Some(at(&l, "d15")));
    let to = card(&l, "d15");
    let row = value(&to, "Парна операція");
    assert_eq!(row.text, "списання з «ФОП, гривня» 12 грудня 2026");
    assert_eq!(row.link, Some(at(&l, "d14")));
}

#[test]
fn a_link_without_its_pair_is_not_shown() {
    let mut s = snap();
    for op in &mut s.ops {
        (op.refund_of, op.refunded_by, op.pair) = (
            Some("gone".into()),
            Some("gone".into()),
            Some("gone".into()),
        );
    }
    let l = ledger(s);
    let c = card(&l, "d01");
    assert!(c.rows.iter().all(|r| r.link.is_none()));
}

#[test]
fn old_copy_opens_the_card_by_place() {
    let mut s = snap();
    for op in &mut s.ops {
        (op.id, op.sub, op.mcc, op.comment) = (None, None, None, None);
        (op.cashback, op.balance) = (None, None);
    }
    let l = ledger(s);
    let c = l.op_card(0, l.snap.made_at).unwrap();
    assert_eq!(c.title, "Пекарня на розі");
    assert_eq!(labels(&c), ["Дата і час", "Рахунок", "Статус"]);
    assert!(l.op_card(u32::MAX, 0).is_none());
}

#[test]
fn stripped_operation_says_where_the_details_are() {
    let mut s = snap();
    s.detail_from = Some("2026-12-10".into());
    let l = ledger(s);
    let old = card(&l, "d18");
    assert_eq!(
        value(&old, "Подробиці").text,
        "Подробиці операцій до 10 грудня 2026 — лише на Mac"
    );
    assert!(!labels(&card(&l, "d01")).contains(&"Подробиці"));
}

fn found(l: &Ledger, q: &str) -> Vec<String> {
    l.ops(l.snap.made_at, asked(OpFilter::All, q.into(), Period::All))
        .days
        .into_iter()
        .flat_map(|d| d.rows)
        .map(|r| l.snap.ops[r.id as usize].id.clone().unwrap())
        .collect()
}

#[test]
fn search_looks_where_the_mac_looks() {
    let (l, _) = demo();
    for (q, id) in [
        ("круасани", "d01"),
        ("nordlys рахунком", "d04"),
        ("5912", "d09"),
        ("аптеки", "d09"),
        ("студія надходження", "d15"),
        ("2026-12-05", "d19"),
        ("туди й назад", "d20"),
    ] {
        assert!(found(&l, q).contains(&id.to_string()), "{q}");
    }
    assert_eq!(found(&l, "фастфуд"), ["d01", "d07"]);
    // Примітка й позначка власника в `hay()` не входять.
    assert!(found(&l, "олі").is_empty());
}

#[test]
fn comparisons_use_the_shown_currency() {
    let (l, _) = demo();
    let over = |l: &Ledger, q: &str, keep: &dyn Fn(f64) -> bool| {
        let k = l.show.k;
        let want: Vec<String> = l
            .snap
            .ops
            .iter()
            .filter(|o| keep(o.amount.abs() / k))
            .map(|o| o.id.clone().unwrap())
            .collect();
        assert!(!want.is_empty(), "{q}");
        assert_eq!(found(l, q), want, "{q}");
    };
    over(&l, ">18500", &|x| x > 18_500.0);
    over(&l, ">=18500", &|x| x >= 18_500.0);
    over(&l, "<164", &|x| x < 164.0);
    over(&l, "<=164", &|x| x <= 164.0);
    let usd = l.shown_in("USD".into());
    over(&usd, ">500", &|x| x > 500.0);
    over(&usd, "<10", &|x| x < 10.0);
}

fn ordered(l: &Ledger, sort: OpSort, ascending: bool) -> Vec<Op> {
    let mut q = asked(OpFilter::All, String::new(), Period::All);
    (q.sort, q.ascending) = (sort, ascending);
    let days = l.ops(l.snap.made_at, q).days;
    if sort != OpSort::Date {
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].title, "");
        assert!(days[0].rows[0].sub.contains("груд"), "дата в рядку");
    }
    days.into_iter()
        .flat_map(|d| d.rows)
        .map(|r| l.snap.ops[r.id as usize].clone())
        .collect()
}

#[test]
fn four_orders_both_ways() {
    let (l, _) = demo();
    let usd = l.shown_in("USD".into());
    for l in [&l, &*usd] {
        let dates: Vec<_> = ordered(l, OpSort::Date, true)
            .iter()
            .map(|o| format!("{} {}", o.date, o.time.as_deref().unwrap_or("")))
            .collect();
        assert!(dates.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(ordered(l, OpSort::Date, false)[0].title, "Пекарня на розі");

        let sums = |up| -> Vec<f64> {
            ordered(l, OpSort::Amount, up)
                .iter()
                .map(|o| o.amount.abs())
                .collect()
        };
        assert!(sums(true).windows(2).all(|w| w[0] <= w[1]));
        assert!(sums(false).windows(2).all(|w| w[0] >= w[1]));

        let first = |sort, up| ordered(l, sort, up)[0].clone();
        assert_eq!(first(OpSort::Merchant, true).title, "Аптека");
        assert_eq!(first(OpSort::Merchant, false).title, "Nordlys AB");
        assert_eq!(first(OpSort::Category, true).cat, "Дохід");
        assert_eq!(first(OpSort::Category, false).cat, "Транспорт");
        // Рівні — новіші зверху в обидва боки.
        assert_eq!(first(OpSort::Category, false).title, "Метро");
        let income = ordered(l, OpSort::Category, true);
        assert_eq!(
            [&income[0].title, &income[1].title],
            ["Nordlys AB", "Студія Схід"]
        );
    }
}

#[test]
fn filters_by_category_subcategory_and_merchant() {
    let (l, now) = demo();
    let count = |cat: Option<&str>, sub: Option<&str>, merchant: Option<&str>| {
        let mut q = asked(OpFilter::All, String::new(), Period::All);
        q.cat = cat.map(Into::into);
        q.sub = sub.map(Into::into);
        q.merchant = merchant.map(Into::into);
        l.ops(now, q).sum.count
    };
    assert_eq!(count(Some("Продукти"), None, None), "3 операції");
    assert_eq!(
        count(Some("Продукти"), Some("Продукти"), None),
        "3 операції"
    );
    assert_eq!(count(Some("Продукти"), Some(""), None), "0 операцій");
    assert_eq!(count(None, None, Some("Супермаркет «Лан»")), "3 операції");
    assert_eq!(count(None, None, Some("Супермаркет")), "0 операцій");
}

#[test]
fn period_more_of_the_month() {
    let (l, _) = demo();
    let m = l.period_more(month());
    assert_eq!(m.net.unwrap().text, nb("+64_804_₴"));
    // 22 дні місяця з 31: коротко, тож на день.
    assert_eq!(m.average.text, nb("1_909_₴"));
    assert_eq!(m.average_note.text, nb("на день · за 22_дн. періоду"));
    let names: Vec<_> = m.merchants.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names.len(), 10);
    assert_eq!(names[..2], ["Оренда", "Клавіатура"]);
    assert_eq!((m.merchants[0].count, m.merchants[0].ratio), (1, 1.0));
    let lan = m
        .merchants
        .iter()
        .find(|x| x.name == "Супермаркет «Лан»")
        .unwrap();
    assert_eq!(lan.count, 3);
    assert_eq!(lan.sum.text, nb("5_720_₴"));
    assert!((lan.ratio - 5720.0 / 18500.0).abs() < 1e-12);

    let long = l.period_more(Period::Year);
    assert!(long.average_note.text.starts_with("на місяць · "));
    assert!(long.average_note.hidden.contains("••••"));
    let usd = l.shown_in("USD".into()).period_more(month());
    assert_eq!(usd.average.text, nb("46_$"));
}

#[test]
fn month_bars_go_oldest_first() {
    let (l, _) = demo();
    let bars = l.month_bars();
    assert_eq!(bars.len(), 12);
    assert_eq!(
        (bars[0].ym.as_str(), bars[11].ym.as_str()),
        ("2026-01", "2026-12")
    );
    assert_eq!(
        (bars[11].short.as_str(), bars[11].year.as_str()),
        ("Гру", "2026")
    );
    assert_eq!(bars[10].inc, 1.0);
    assert!(bars.iter().all(|b| b.exp > 0.0 && b.exp <= 1.0));
    assert_eq!(
        bars[11].spoken.text,
        nb("Грудень 2026: витрати 41_996 гривень, надходження 106_800 гривень")
    );
    assert_eq!(bars[11].spoken.hidden, "Грудень 2026: суму приховано");
}

#[test]
fn category_with_its_subcategories() {
    let mut s = snap();
    for op in &mut s.ops {
        if op.title == "Аптека" {
            op.sub = None;
        }
        if op.title == "Стоматолог" {
            op.sub = Some("Зуби".into());
        }
    }
    let l = ledger(s);
    let c = l.category(month(), "Здоровʼя".into());
    assert_eq!(c.sum.text, nb("3_884_₴"));
    assert_eq!(c.count, 2);
    let subs: Vec<_> = c
        .subs
        .iter()
        .map(|x| (x.name.as_str(), x.share_text.as_str(), x.ratio))
        .collect();
    assert_eq!(subs[0], ("Зуби", "82%", 1.0));
    assert_eq!((subs[1].0, subs[1].1), ("", "18%"));
    assert!(c.share > 0.0 && c.share < 0.2);
    assert_eq!(c.share_text, "9%");
    let none = l.category(month(), "Немає такої".into());
    assert_eq!((none.count, none.share, none.subs.len()), (0, 0.0, 0));
}

/// Сума операцій під розгорнутим рядком проти самого рядка.
fn under(l: &Ledger, q: OpsQuery) -> (f64, f64) {
    let v = l.view(l.snap.made_at);
    let list = l.summed(&v, q);
    let spent = list
        .iter()
        .filter(|(_, o)| o.kind != OpKind::Income)
        .map(|(_, o)| -o.amount)
        .sum();
    let income = list
        .iter()
        .filter(|(_, o)| o.kind == OpKind::Income)
        .map(|(_, o)| o.amount)
        .sum();
    (spent, income)
}

#[test]
fn brief_adds_up_to_its_row() {
    let (l, _) = demo();
    let base = || asked(OpFilter::All, String::new(), month());
    for c in &l.snap.cats {
        let mut q = base();
        q.cat = Some(c.name.clone());
        assert_eq!(under(&l, q.clone()).0, c.sum, "{}", c.name);
        let card = l.category(month(), c.name.clone());
        for sub in card.subs {
            let mut q = q.clone();
            q.sub = Some(sub.name.clone());
            assert_eq!(l.view(0).money.plain(under(&l, q).0).text, sub.sum.text);
        }
    }
    // Повернення віднімається: техніка — покупки мінус 890.
    let mut q = base();
    q.cat = Some("Техніка".into());
    assert_eq!(under(&l, q).0, 5890.0);
    for m in l.period_more(month()).merchants {
        let mut q = base();
        q.merchant = Some(m.name.clone());
        let spent = under(&l, q).0;
        assert_eq!(l.view(0).money.plain(spent).text, m.sum.text, "{}", m.name);
    }
}

#[test]
fn brief_shows_25_newest_and_offers_the_rest() {
    let l = make("long").unwrap();
    let mut q = asked(OpFilter::All, String::new(), Period::All);
    q.cat = Some("Продукти".into());
    (q.sort, q.ascending) = (OpSort::Amount, true);
    let b = l.brief(q.clone(), l.snap.made_at);
    assert_eq!(b.rows.len(), 25);
    let ids: Vec<u32> = b.rows.iter().map(|r| r.id).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "новіші зверху");
    assert!(b.rows[0].sub.contains("груд"));
    assert!(!b.rows[0].sub.contains("Продукти"), "{}", b.rows[0].sub);
    let card = l.op_card(b.rows[0].id, l.snap.made_at).unwrap();
    assert!(card.title.ends_with('»') && card.same.ends_with('»'));
    assert!(!card.same.contains("»»"), "{}", card.same);
    let more = b.more.unwrap();
    assert!(more.starts_with("Показати всі "), "{more}");

    let (demo, now) = demo();
    let b = demo.brief(q, now);
    assert_eq!(b.rows.len(), 3);
    assert!(b.more.is_none());
}

/// «Показати всі N» відкриває список, де рівно ті N операцій, що й під рядком.
#[test]
fn counted_list_has_exactly_the_operations_of_the_row() {
    let l = make("long").unwrap();
    let now = l.snap.made_at;
    let base = || {
        let mut q = asked(OpFilter::All, String::new(), Period::All);
        q.counted = true;
        q
    };
    let shown = |q: OpsQuery| {
        let rows: usize = l.ops(now, q).days.iter().map(|d| d.rows.len()).sum();
        rows
    };
    let offered = |q: OpsQuery| {
        let more = l.brief(q, now).more.unwrap();
        let digits: String = more.chars().filter(char::is_ascii_digit).collect();
        digits.parse::<usize>().unwrap()
    };
    let mut cat = base();
    cat.cat = Some("Продукти".into());
    let mut sub = cat.clone();
    sub.sub = Some(String::new());
    let mut merchant = base();
    merchant.merchant = Some("Метро".into());
    for q in [cat, sub, merchant] {
        assert_eq!(shown(q.clone()), offered(q));
    }
    // Переказ між своїми в суму не входить, тож і в цьому списку його немає.
    let mut own = base();
    own.cat = Some("Переказ".into());
    assert_eq!(shown(own.clone()), 0);
    own.counted = false;
    assert!(shown(own) > 0);
}

#[test]
fn brief_has_no_own_transfers() {
    let (l, now) = demo();
    let mut q = asked(OpFilter::All, String::new(), Period::All);
    q.merchant = Some("На банку «Подушка»".into());
    assert!(l.brief(q, now).rows.is_empty());
}

#[test]
fn forecast_and_accounts() {
    let (l, now) = demo();
    let f = l.forecast(now).unwrap();
    assert_eq!(f.hint, "9 днів лишилось");
    assert_eq!(f.rest.text, nb("≈_13_164_₴"));
    assert_eq!(f.rest.hidden, nb("≈_••••_₴"));
    assert_eq!(
        f.spent.text,
        nb("Витрачено 41_996_₴ за 22 дні · типовий день ≈_1_380_₴ · підписок ще на 744_₴ (2)")
    );
    assert_eq!(f.total.text, nb("Місяць разом вийде ≈_55_160_₴"));
    let t = f.trend.unwrap();
    assert_eq!((t.text.as_str(), t.tone), ("▼ 5%", Tone::Good));
    assert_eq!(t.tail.text, nb("до лис 26 (58_240_₴)"));
    // Наступного місяця прогноз уже не про нього.
    assert!(l.forecast(now + 20 * 86_400).is_none());

    let a = l.accounts();
    assert_eq!(a.len(), 3);
    assert_eq!(a[2].name, "Валютна картка •7702");
    assert_eq!(a[2].balance.text, nb("1_190,50_$"));
    assert_eq!(a[2].uah.as_ref().unwrap().text, nb("49_406_₴"));
    assert!(a[0].uah.is_none(), "та сама валюта");

    let usd = l.shown_in("USD".into());
    let a = usd.accounts();
    assert_eq!(a[0].balance.text, nb("268_400,00_₴"));
    assert_eq!(a[0].uah.as_ref().unwrap().text, nb("6_467_$"));
    assert!(a[2].uah.is_none());
    assert_eq!(usd.forecast(now).unwrap().rest.text, nb("≈_317_$"));
    assert_eq!(
        usd.op_card(at(&usd, "d01"), now).unwrap().amount.text,
        nb("−3,95_$")
    );
}

#[test]
fn empty_data_has_no_numbers_made_up() {
    let l = make("empty").unwrap();
    let now = l.snap.made_at;
    assert!(l.op_card(0, now).is_none());
    assert!(l.month_bars().is_empty());
    assert!(l.forecast(now).is_none());
    assert!(l.accounts().is_empty());
    assert!(l.op_cats().is_empty());
    let m = l.period_more(Period::All);
    assert!(m.net.is_none() && m.merchants.is_empty());
    let c = l.category(Period::All, "Кафе".into());
    assert_eq!(c.count, 0);
    assert!(l
        .brief(asked(OpFilter::All, String::new(), Period::All), now)
        .rows
        .is_empty());
}

#[test]
fn every_demo_answers_everything() {
    let snapshot = |name: &str| -> Snapshot { (*make(name).unwrap().snap).clone() };
    for name in ["live", "old", "usd", "long", "solo", "edge"] {
        let l = ledger(snapshot(name));
        let now = l.snap.made_at;
        for i in 0..3 {
            assert!(l.op_card(i, now).is_some(), "{name}");
        }
        l.period_more(Period::All);
        l.category(Period::All, "Продукти".into());
        l.month_bars();
        l.forecast(now);
        l.accounts();
    }
    let edge = make("edge").unwrap();
    assert!(labels(&card(&edge, "edge1")).len() > 10);
}

/// Відбір пропонує кожну категорію рівно раз, і жодна не веде в порожній список.
#[test]
fn category_choice_is_complete_and_sorted() {
    let base = (*make("live").unwrap().snap).clone();
    let mut s = base.clone();
    let names = ["Їжа", "Авто", "Ґаджети", "Гра", "авто", "Їжа", ""];
    s.ops.truncate(names.len());
    for (op, name) in s.ops.iter_mut().zip(names) {
        op.cat = name.into();
    }
    let got: Vec<_> = ledger(s).op_cats().into_iter().map(|c| c.name).collect();
    assert_eq!(got.len(), 5);
    let at = |name: &str| got.iter().position(|n| n == name).unwrap();
    assert!(at("Авто") < at("Гра") && at("Гра") < at("Ґаджети") && at("Ґаджети") < at("Їжа"));

    let l = ledger(base);
    let now = l.snap.made_at;
    for cat in l.op_cats() {
        let mut query = asked(OpFilter::All, String::new(), Period::All);
        query.cat = Some(cat.name.clone());
        assert!(!l.ops(now, query).days.is_empty(), "{}", cat.name);
    }
}
