//! Числа кожного екрана на `demo.json` у мить знімка.

use phone_core::Snapshot;

use super::asked;
use crate::money::{Phrase, Sum, Tone};
use crate::when::plural;
use crate::*;

/// `_` — нерозривний пробіл: інакше очікувані рядки не прочитати.
pub(super) fn nb(s: &str) -> String {
    s.replace('_', "\u{a0}")
}

pub(super) fn snap() -> Snapshot {
    phone_core::read(super::DEMO.as_bytes()).unwrap()
}

pub(super) fn ledger(snap: Snapshot) -> Ledger {
    let saved_at = snap.made_at;
    Ledger::new(snap, saved_at, false)
}

pub(super) fn demo() -> (Ledger, i64) {
    let s = snap();
    let now = s.made_at;
    (ledger(s), now)
}

pub(super) fn text(sum: &Option<Sum>) -> Option<&str> {
    sum.as_ref().map(|s| s.text.as_str())
}

pub(super) fn words(p: &Option<Phrase>) -> Option<&str> {
    p.as_ref().map(|p| p.text.as_str())
}

#[test]
fn home_capital_and_change() {
    let (l, now) = demo();
    let h = l.home(now);
    assert_eq!(h.capital.text, nb("1_202_500_₴"));
    assert_eq!(h.capital.hidden, nb("••••_₴"));
    assert_eq!(h.capital.spoken, nb("1_202_500 гривень"));
    let c = h.change.unwrap();
    assert_eq!(c.sum.text, nb("+124_500_₴"));
    assert_eq!(c.sum.tone, Tone::Good);
    assert_eq!(c.since, "з 31 жовтня");
}

#[test]
fn home_spark_covers_all_history() {
    let (l, now) = demo();
    let h = l.home(now);
    assert_eq!(h.spark.len(), 12);
    assert_eq!((h.spark[0].x, h.spark[0].y), (0.0, 0.0));
    assert_eq!((h.spark[11].x, h.spark[11].y), (1.0, 1.0));
    assert_eq!(
        (h.spark_from.as_str(), h.spark_to.as_str()),
        ("січень", "грудень")
    );
    assert_eq!(h.spark_spoken, "Капітал із 31 січня по 22 грудня зріс");
}

#[test]
fn home_parts() {
    let (l, now) = demo();
    let parts = l.home(now).parts;
    let got: Vec<_> = parts
        .iter()
        .map(|p| (p.name.as_str(), p.slot, p.sum.text.clone()))
        .collect();
    assert_eq!(
        got,
        [
            ("Банк", 1, nb("412_300_₴")),
            ("Інвестиції", 3, nb("700_200_₴")),
            ("Інше майно", 4, nb("90_000_₴")),
        ]
    );
    assert!((parts[0].share - 412_300.0 / 1_202_500.0).abs() < 1e-9);
}

#[test]
fn alerts_go_invoices_first() {
    let (l, now) = demo();
    let a = l.home(now).alerts;
    let got: Vec<_> = a
        .iter()
        .map(|a| (a.kind, a.title.as_str(), a.sub.as_str(), text(&a.sum)))
        .collect();
    let money = nb("27_500_₴");
    assert_eq!(
        got,
        [
            (
                AlertKind::Invoice,
                "Студія Схід",
                "Рахунок прострочено на 6 днів",
                Some(money.as_str())
            ),
            (
                AlertKind::Source,
                "Брокер не оновлювався 4 дні",
                "Портфель може бути неточним",
                None
            ),
            (
                AlertKind::Source,
                "Ціни не оновлювалися 4 дні",
                "Портфель може бути неточним",
                None
            ),
        ]
    );
}

#[test]
fn current_month_card() {
    let (l, now) = demo();
    let months = l.home(now).months;
    assert_eq!(months.len(), 12);
    let m = &months[0];
    assert_eq!((m.ym.as_str(), m.title.as_str()), ("2026-12", "Грудень"));
    assert_eq!(m.days.as_deref(), Some("22 з 31 дня"));
    assert_eq!(m.exp.text, nb("41_996_₴"));
    assert_eq!(m.inc.text, nb("106_800_₴"));
    assert!((m.fill.unwrap() - 41_996.0 / 58_240.0).abs() < 1e-9);
    assert!((m.mark.unwrap() - 43_100.0 / 58_240.0).abs() < 1e-9);
    assert_eq!(
        words(&m.pace),
        Some(
            nb("На 1_104_₴ менше, ніж за ті самі дні листопада. Увесь листопад: 58_240_₴").as_str()
        )
    );
    assert_eq!(m.cats.len(), 8);
    assert_eq!(
        (m.cats[0].name.as_str(), m.cats[0].slot, m.cats[0].width),
        ("Житло", 1, 1.0)
    );
    assert_eq!((m.cats[7].name.as_str(), m.cats[7].slot), ("Підписки", 8));
}

#[test]
fn past_month_is_compared_whole() {
    let (l, now) = demo();
    let m = l.home(now).months;
    assert_eq!(m[1].title, "Листопад");
    assert!(m[1].days.is_none());
    assert_eq!(
        words(&m[1].pace),
        Some(nb("На 8_370_₴ більше, ніж за жовтень").as_str())
    );
    assert_eq!(m[1].fill, Some(1.0));
    assert!((m[1].mark.unwrap() - 49_870.0 / 58_240.0).abs() < 1e-9);
    // Колір той самий, що в поточному місяці, хоч порядок інший.
    assert_eq!(
        (m[1].cats[0].name.as_str(), m[1].cats[0].slot),
        ("Транспорт", 6)
    );
    assert_eq!(
        words(&m[2].pace),
        Some(nb("На 3_540_₴ менше, ніж за вересень").as_str())
    );

    let mut s = snap();
    s.months[2].exp = s.months[1].exp;
    s.month.prev_same_days = Some(s.month.exp);
    let m = ledger(s).home(now).months;
    assert_eq!(words(&m[2].pace), Some("Стільки ж, скільки за вересень"));
    assert_eq!(
        words(&m[0].pace),
        Some(nb("Стільки ж, скільки за ті самі дні листопада. Увесь листопад: 58_240_₴").as_str())
    );
}

#[test]
fn month_after_the_first_is_not_compared() {
    let (l, now) = demo();
    let m = l.home(now).months;
    for i in [10, 11] {
        assert!(
            m[i].pace.is_none() && m[i].fill.is_none() && m[i].mark.is_none(),
            "{i}"
        );
    }
    assert!(m[9].pace.is_some());
}

#[test]
fn next_three_payments() {
    let (l, now) = demo();
    let got: Vec<_> = l
        .home(now)
        .next
        .iter()
        .map(|r| {
            format!(
                "{} {} | {} | {} | {}",
                r.day,
                r.mon,
                r.title,
                r.sub,
                text(&r.sum).unwrap()
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            nb("23 гру | Інтернет вдома | Підписка | −350_₴"),
            nb("26 гру | VWCE | Дивіденди | +1_180_₴"),
            nb("28 гру | Nordlys AB | Рахунок 2026-041 | +38_400_₴"),
        ]
    );
}

#[test]
fn ops_days_and_rows() {
    let (l, now) = demo();
    let days = l
        .ops(now, asked(OpFilter::All, String::new(), Period::All))
        .days;
    assert_eq!(days[0].title, "Сьогодні");
    assert_eq!(days[1].title, "Вчора");
    assert_eq!(days[1].sums.text, nb("−1_842_₴ · +64_800_₴"));
    assert_eq!(days[2].title, "20 грудня, неділя");
    assert_eq!(days[2].sums.text, nb("−1_508_₴"));
    assert_eq!(days[0].ym, "2026-12");

    let r = &days[0].rows[0];
    assert_eq!(r.id, 0);
    assert_eq!(r.title, "Пекарня на розі");
    assert_eq!(r.sub, "Кафе, 09:02, уточнюється");
    assert_eq!((r.cat.as_str(), r.slot), ("Кафе", 5));
    assert_eq!(r.sum.text, nb("−164_₴"));
    assert_eq!(r.sum.spoken, "мінус 164 гривні");
    assert_eq!(r.exact.text, nb("−164,00_₴"));
    assert_eq!(r.when, "22 грудня 2026, 09:02");
    assert_eq!(r.account, "Чорна картка");
    assert_eq!(r.state, "Уточнюється");

    let income = &days[1].rows[1];
    assert_eq!((income.slot, income.sum.tone), (2, Tone::Good));
    assert_eq!(income.sum.text, nb("+64_800_₴"));
    assert_eq!(income.state, "Проведено");
}

#[test]
fn moves_are_in_no_total() {
    let (l, now) = demo();
    let days = l
        .ops(now, asked(OpFilter::All, String::new(), Period::All))
        .days;
    let day = days
        .iter()
        .find(|d| d.title.starts_with("12 грудня"))
        .unwrap();
    assert_eq!(day.sums.text, nb("+42_000_₴"));
    let mv = &day.rows[0];
    assert_eq!(mv.sub, "Переказ, 09:40, між своїми");
    assert_eq!(mv.sum.text, nb("−10_000_₴"));
    // Повернення гасить витрату дня, тож без неї день додатний.
    let refund = days
        .iter()
        .find(|d| d.title.starts_with("15 грудня"))
        .unwrap();
    assert_eq!(refund.sums.text, nb("+890_₴"));
}

#[test]
fn ops_filters() {
    let (l, now) = demo();
    let count = |f| -> usize {
        l.ops(now, asked(f, String::new(), Period::All))
            .days
            .iter()
            .map(|d| d.rows.len())
            .sum()
    };
    assert_eq!(count(OpFilter::All), 21);
    assert_eq!(count(OpFilter::Out), 18);
    assert_eq!(count(OpFilter::In), 3);
    assert_eq!(count(OpFilter::Hold), 2);
}

#[test]
fn search_words_and_sums() {
    let (l, now) = demo();
    let ids = |q: &str| -> Vec<u32> {
        l.ops(now, asked(OpFilter::All, q.into(), Period::All))
            .days
            .iter()
            .flat_map(|d| d.rows.iter().map(|r| r.id))
            .collect()
    };
    for q in ["1842", "1 842", "-1842", "−1\u{a0}842", "1842,00"] {
        assert_eq!(ids(q), [2], "{q}");
    }
    assert_eq!(ids("лан").len(), 3);
    assert_eq!(ids("ПЕКАРНЯ"), [0]);
    assert_eq!(ids("чорна кафе"), [0, 6]);
    assert_eq!(ids("  ").len(), 21);
    assert!(ids("нема такого").is_empty());
}

#[test]
fn ops_span_names_the_first_operation() {
    let (l, _) = demo();
    let span = l.ops_span();
    assert_eq!(span.last.as_deref(), Some("2026-12"));
    assert_eq!(span.first.as_deref(), Some("Перша операція: 1 грудня 2026"));
}

#[test]
fn bills_screen() {
    let (l, now) = demo();
    let b = l.bills(now);
    assert_eq!(b.total.text, nb("97_900_₴"));
    assert_eq!(text(&b.late), Some(nb("27_500_₴").as_str()));
    assert!(b.note.is_none());
    let open: Vec<_> = b
        .open
        .iter()
        .map(|r| (r.client.as_str(), r.state.as_str(), r.late))
        .collect();
    assert_eq!(
        open,
        [
            ("Студія Схід", "прострочено на 6 днів", true),
            ("Nordlys AB", "до 28 грудня", false),
            ("Кава і Ко", "до 9 січня 2027", false),
            ("Lumen Studio", "строк невідомий", false),
        ]
    );
    assert_eq!(b.open[3].sum.text, nb("400_€"));
    assert_eq!(b.open[3].sum.spoken, "400 євро");
    let paid: Vec<_> = b.paid.iter().map(|r| r.state.as_str()).collect();
    assert_eq!(paid, ["оплачено 21 грудня", "оплачено 12 грудня"]);
}

#[test]
fn debts_screen() {
    let (l, now) = demo();
    let d = l.debts(now);
    assert_eq!(d.total.text, nb("6_500_₴"));
    assert_eq!(text(&d.total_alt), Some(nb("≈_157_$").as_str()));
    assert_eq!(d.note, "Неповернуто: 4 борги");
    let people: Vec<_> = d
        .people
        .iter()
        .map(|p| (p.who.as_str(), p.count.as_str(), p.sum.text.clone()))
        .collect();
    // «Марко» й «марко» — одна людина: так вирішив Mac.
    assert_eq!(
        people,
        [
            ("Оля", "1 борг", nb("4_000_₴")),
            ("Тарас", "1 борг", nb("1_500_₴")),
            ("Марко", "2 борги", nb("1_000_₴")),
        ]
    );
    let rows = |list: &[crate::DebtRow]| -> Vec<(String, Option<String>)> {
        list.iter()
            .map(|r| (r.title.clone(), r.sub.clone()))
            .collect()
    };
    let row = |title: &str, sub: &str| (title.to_string(), Some(sub.to_string()));
    assert_eq!(
        rows(&d.people[2].items),
        [
            row("За квитки", "3 грудня · додано вручну"),
            row("Сільпо", "10 грудня"),
        ]
    );
    assert_eq!(
        rows(&d.people[1].items),
        [("Додано вручну".to_string(), None)]
    );
    assert_eq!(d.back_count, "2 борги");
    assert_eq!(
        rows(&d.back),
        [
            row("Оля", "Uklon · за таксі · 2 жовтня"),
            row("Без імені", "додано вручну"),
        ]
    );
}

#[test]
fn debts_of_masked_names_and_old_copy() {
    let s = snap();
    let now = s.made_at;
    // Після маски двоє різних людей звуться однаково: рядки мають лишитися різними.
    let mut twins = s.clone();
    for d in &mut twins.debts {
        d.who = "Оля •••".into();
    }
    let d = ledger(twins).debts(now);
    assert_eq!(d.people.len(), 3);
    let keys: std::collections::HashSet<_> = d.people.iter().map(|p| p.key.clone()).collect();
    assert_eq!(keys.len(), 3);

    // Старіший Mac місць не присилає: групуємо за іменем і не кажемо «вручну».
    let mut old = s.clone();
    for d in &mut old.debts {
        (d.title, d.person) = (None, None);
    }
    let d = ledger(old).debts(now);
    let who: Vec<_> = d.people.iter().map(|p| p.who.as_str()).collect();
    assert_eq!(who, ["Оля", "Тарас", "Марко"]);
    assert_eq!(d.people[1].items[0].title, "Без опису");
    assert_eq!(d.people[2].items.len(), 2);

    let mut paid = s;
    paid.debts.clear();
    let d = ledger(paid.clone()).debts(now);
    assert_eq!(
        (d.total.text.as_str(), d.note.as_str()),
        (nb("0_₴").as_str(), "Усе повернуто")
    );
    assert!(d.total_alt.is_none() && d.people.is_empty() && d.back.len() == 2);
    paid.debts_back.clear();
    assert_eq!(ledger(paid).debts(now).note, "");
}

#[test]
fn fop_screen() {
    let (l, now) = demo();
    let f = l.fop(now).unwrap();
    assert_eq!(
        (f.year.as_str(), f.about.as_str()),
        ("2026", "ЄП, ВЗ і ЄСВ")
    );
    assert_eq!(f.total.text, nb("71_421_₴"));
    let rows: Vec<_> = f
        .rows
        .iter()
        .map(|r| (r.title.as_str(), r.sub.clone(), r.sum.text.clone()))
        .collect();
    assert_eq!(
        rows,
        [
            ("Дохід за рік", "ФОП, гривня".into(), nb("838_351_₴")),
            ("Єдиний податок", nb("5_% від доходу"), nb("41_918_₴")),
            ("Військовий збір", nb("1_% від доходу"), nb("8_384_₴")),
            ("ЄСВ", "за весь рік".into(), nb("21_120_₴")),
        ]
    );
    let names: Vec<_> = f.quarters.iter().map(|q| q.name.as_str()).collect();
    assert_eq!(names, ["Q1", "Q2", "Q3", "Q4"]);
    assert_eq!(f.quarters[0].taxes.text, nb("ЄП 10_700_₴ · ВЗ 2_140_₴"));
    assert_eq!(f.quarters[0].taxes.hidden, nb("ЄП ••••_₴ · ВЗ ••••_₴"));
    let terms: Vec<_> = f
        .terms
        .iter()
        .map(|t| (t.title.as_str(), t.sub.as_str(), t.date.as_str(), t.past))
        .collect();
    assert_eq!(
        terms,
        [
            ("Декларація за Q3", "строк минув", "до 9 листопада", true),
            ("Сплата за Q3", "строк минув", "до 19 листопада", true),
        ]
    );
    assert!(!f.note.contains("не входить"));
}

/// Перший квартал: декларують Q4 минулого року, строки ще попереду.
#[test]
fn fop_terms_ahead() {
    let mut s = snap();
    let now = s.made_at;
    let f = s.fop.as_mut().unwrap();
    (f.year, f.last_year, f.last_q) = (2027, 2026, 4);
    f.quarters.retain(|q| q.q == 4);
    (f.income, f.ep, f.vz, f.esv, f.total) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut about = |declare: &str, pay: &str| {
        let f = s.fop.as_mut().unwrap();
        (f.declare, f.pay) = (declare.into(), pay.into());
        let f = ledger(s.clone()).fop(now).unwrap();
        let subs: Vec<_> = f.terms.iter().map(|t| t.sub.clone()).collect();
        (f, subs)
    };
    let (f, subs) = about("2027-02-09", "2027-02-19");
    assert_eq!(f.about, "декларація за Q4 2026 до 9 лютого 2027");
    assert_eq!(subs, ["ще 49 днів", "ще 59 днів"]);
    assert_eq!(f.quarters[0].name, "Q4 2026");
    assert!(f
        .note
        .starts_with("Q4 2026 до сум за 2027 рік не входить. "));
    assert_eq!(f.rows.len(), 2);
    let (f, subs) = about("2026-12-21", "2026-12-23");
    assert_eq!(f.about, "сплата за Q4 2026 до 23 грудня");
    assert_eq!(subs, ["строк минув", "завтра останній день"]);
    assert!(f.terms[0].past && !f.terms[1].past);
    let (f, subs) = about("2026-12-21", "2026-12-22");
    assert_eq!(f.about, "сплата за Q4 2026 до 22 грудня");
    assert_eq!(subs[1], "сьогодні останній день");
    let (f, _) = about("2026-12-01", "2026-12-11");
    assert_eq!(f.about, "єдиний податок");
}

/// Фіксований податок і кілька рахунків.
#[test]
fn fop_fixed_tax() {
    let mut s = snap();
    let now = s.made_at;
    let f = s.fop.as_mut().unwrap();
    (f.account, f.accounts_n, f.ep_pct, f.vz_pct) = (None, 3, None, None);
    f.esv = 0.0;
    let card = ledger(s.clone()).fop(now).unwrap();
    assert_eq!(card.rows[0].sub, "3 рахунки");
    assert_eq!(card.rows[1].sub, "фіксована сума, за весь рік");
    assert_eq!((card.rows.len(), card.about.as_str()), (3, "ЄП і ВЗ"));
    let f = s.fop.as_mut().unwrap();
    (f.ep_pct, f.vz_pct) = (Some(2.0), Some(1.5));
    assert_eq!(
        ledger(s.clone()).fop(now).unwrap().rows[2].sub,
        nb("1,5_% від доходу")
    );
    s.fop = None;
    assert!(ledger(s).fop(now).is_none());
}

#[test]
fn status_screen() {
    let (l, now) = demo();
    let s = l.status(now, Reach::Ok);
    assert_eq!(
        (s.bank.text.as_str(), s.bank.warn),
        ("Банк: 12 хв тому", false)
    );
    assert_eq!(
        (s.port.text.as_str(), s.port.warn),
        ("Брокер не оновлювався 4 дні", true)
    );
    assert_eq!((s.bills.text.as_str(), s.bills.warn), ("Дані щойно", false));
    assert_eq!((s.mac.text.as_str(), s.mac.warn), ("на звʼязку", false));
    assert_eq!(s.auto, "кожні 30 хв");
    let got: Vec<_> = s
        .sources
        .iter()
        .map(|s| (s.name.as_str(), s.age.as_str(), s.warn))
        .collect();
    assert_eq!(
        got,
        [
            ("Monobank", "12 хв тому", false),
            ("Брокер", "4 дні тому", true),
            // Рівно доба — ще не застаріле.
            ("Binance", "1 день тому", false),
            ("Ціни", "4 дні тому", true),
            ("Курс", "1 год тому", false),
        ]
    );
}

#[test]
fn status_offline_stale_and_trying() {
    let (l, now) = demo();
    let s = l.status(now + 5 * 3600, Reach::Offline);
    for f in [&s.bank, &s.port, &s.bills] {
        assert_eq!(
            (f.text.as_str(), f.warn),
            ("Mac не відповідає. Дані 5 год тому", true)
        );
    }
    assert_eq!((s.mac.text.as_str(), s.mac.warn), ("не відповідає", true));
    let t = l.status(now, Reach::Trying);
    assert_eq!(
        (t.mac.text.as_str(), t.bank.text.as_str()),
        ("перевіряємо", "Банк: 12 хв тому")
    );

    let mut stale = ledger(snap());
    stale.stale = true;
    let s = stale.status(now + 40 * 60, Reach::Ok);
    assert_eq!(s.bank.text, "Mac не оновив знімок. Дані 40 хв тому");
    assert!(s.bank.warn);

    let mut no_bank = snap();
    no_bank.sources.mono = None;
    let s = ledger(no_bank).status(now + 5 * 3600, Reach::Ok);
    assert_eq!(s.bank.text, "Дані 5 год тому");
    // Час із майбутнього — не «−N хв».
    let (l, now) = demo();
    assert_eq!(l.status(now - 9000, Reach::Ok).bills.text, "Дані щойно");
}

#[test]
fn plural_forms() {
    let p = |n| plural(n, "день", "дні", "днів");
    for n in [1, 21, 101] {
        assert_eq!(p(n), "день", "{n}");
    }
    for n in [2, 3, 4, 22, 104] {
        assert_eq!(p(n), "дні", "{n}");
    }
    for n in [0, 5, 11, 12, 14, 20, 111, 112] {
        assert_eq!(p(n), "днів", "{n}");
    }
}
