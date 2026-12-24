//! Знімок ззовні крейта: сувора перевірка на Mac, поблажливе читання на телефоні, маска.

use phone_core::{mask, prepare, read, Allow, Error, Snapshot, MAX_SNAPSHOT, SNAP_V};
use serde_json::{json, Value};

const DEMO: &str = include_str!("demo.json");
// Контрольна сума хибна навмисно: справжній номер зупинив би privacy_check.
const IBAN: &str = "UA123456789012345678901234567";

/// Стале «зараз»: доба після знімка з `demo.json`.
const NOW: i64 = 1_797_923_640;

/// Телефон без жодного дозволу.
const NONE: Allow = Allow {
    change: false,
    ask: false,
};
const ASK: Allow = Allow {
    change: false,
    ask: true,
};

fn demo() -> Value {
    serde_json::from_str(DEMO).unwrap()
}

fn set(v: &mut Value, pointer: &str, new: Value) {
    *v.pointer_mut(pointer).unwrap() = new;
}

/// Прибрати ключ або (з `Some`) додати його в об'єкт за вказівником.
fn key(v: &mut Value, pointer: &str, name: &str, new: Option<Value>) {
    let obj = v.pointer_mut(pointer).unwrap().as_object_mut().unwrap();
    match new {
        Some(x) => obj.insert(name.into(), x),
        None => obj.remove(name),
    };
}

fn prep(v: &Value) -> Result<Snapshot, Error> {
    read(prepare(&v.to_string(), NOW, NONE)?.as_bytes())
}

fn bad(v: &Value) -> String {
    match prep(v) {
        Err(Error::BadSnapshot(why)) => why,
        other => panic!("очікували BadSnapshot, а маємо {other:?}"),
    }
}

#[test]
fn demo_roundtrip() {
    let mut sent: Snapshot = serde_json::from_str(DEMO).unwrap();
    // Вигаданий восьмизначний код клієнта маска ховає й позначає — решта йде як є.
    sent.clients[0].reg = "•••".into();
    sent.clients[0].masked = vec!["reg".into()];
    // Без дозволу на питання розмови не їдуть.
    sent.advisor = None;
    let got = read(prepare(DEMO, NOW, NONE).unwrap().as_bytes()).unwrap();
    assert_eq!(got, sent);
    assert_eq!(got.v, SNAP_V);
}

#[test]
fn demo_is_consistent() {
    let s: Snapshot = serde_json::from_str(DEMO).unwrap();
    let c = &s.capital;
    assert_eq!(c.total, c.bank.unwrap() + c.inv.unwrap() + c.other);
    assert_eq!(
        c.inv.unwrap(),
        s.positions.iter().filter_map(|p| p.value).sum::<f64>()
    );
    assert_eq!(s.month.exp, s.cats.iter().map(|c| c.sum).sum::<f64>());
    assert_eq!(Some(s.months[0].exp), s.month.prev_total);
    for m in &s.months {
        assert_eq!(m.exp, m.cats.iter().map(|c| c.sum).sum::<f64>(), "{}", m.ym);
    }
    let shares: f64 = s.positions.iter().filter_map(|p| p.share).sum();
    assert!((shares - 100.0).abs() < 1e-9, "{shares}");
}

#[test]
fn amounts_stay_bit_exact() {
    let mut v = demo();
    let odd = [0.1_f64 + 0.2, -1234567.8900000001, 1.0 / 3.0];
    for (i, x) in odd.iter().enumerate() {
        set(&mut v, &format!("/ops/{i}/amount"), json!(x));
    }
    let got = prep(&v).unwrap();
    for (op, x) in got.ops.iter().zip(odd) {
        assert_eq!(op.amount.to_bits(), x.to_bits());
    }
}

#[test]
fn empty_app() {
    let v = json!({
        "v": 1, "made_at": NOW, "utc_min": 0, "base": {"ccy": "UAH", "k": 1}, "rates": [],
        "sources": {"mono": null, "ibkr": null, "binance": null, "quotes": null,
                    "fx": null, "auto_sync_min": 0},
        "capital": {"total": 0, "bank": null, "inv": null, "other": 0, "inv_day": null},
        "history": [], "month": {"ym": "2026-12", "exp": 0, "inc": 0, "prev_same_days": null,
                  "prev_total": null},
        "cats": [], "months": [], "ops": [], "pays": [], "positions": [], "invoices": [], "debts": [],
        "mccs": [], "accounts": [], "forecast": null, "detail_from": null,
        "projects": [], "templates": [], "clients": [], "profiles": [], "work_types": [],
        "next_invoice": null, "calendar": null, "subs": [], "finds": [], "subs_off": [], "can_sub_off": true, "edit": null, "subs_month": null,
        "subs_year": null, "invest": null, "debts_back": [], "fop": null, "advisor": null
    });
    let got = prep(&v).unwrap();
    assert_eq!(got.capital.bank, None);
    assert_eq!(got.capital.inv, None);
}

#[test]
fn extra_field_rejected() {
    let mut v = demo();
    key(&mut v, "/ops/3", "iban", Some(json!(IBAN)));
    let why = bad(&v);
    assert!(why.contains("ops.3.iban"), "{why}");
    assert!(!why.contains("1234567"), "{why}");
}

#[test]
fn sensitive_key_name_is_masked_in_error() {
    let mut v = demo();
    key(&mut v, "/ops/0", IBAN, Some(json!(1)));
    let why = bad(&v);
    assert!(why.contains("ops.0"), "{why}");
    assert!(!why.contains("1234567"), "{why}");
}

#[test]
fn errors_never_quote_values() {
    for pointer in ["/ops/0/amount", "/pays/0/kind", "/ops/0/hold", "/made_at"] {
        let mut v = demo();
        set(&mut v, pointer, json!(IBAN));
        let why = bad(&v);
        assert!(!why.contains("1234567"), "{pointer}: {why}");
    }
}

#[test]
fn phone_ignores_extra_field_and_missing_option() {
    let mut v = demo();
    key(&mut v, "/ops/0", "iban", Some(json!(IBAN)));
    key(&mut v, "/invoices/0", "paid", None);
    key(&mut v, "/sources", "mono", None);
    let got = read(v.to_string().as_bytes()).unwrap();
    assert_eq!(got.invoices[0].paid, None);
    assert_eq!(got.sources.mono, None);
}

#[test]
fn missing_option_field_rejected() {
    for (parent, name) in [
        ("/sources", "mono"),
        ("/capital", "bank"),
        ("/month", "prev_same_days"),
        ("/ops/0", "time"),
        ("/ops/0", "orig"),
        ("/pays/1", "amount"),
        ("/positions/0", "share"),
        ("/invoices/0", "paid"),
        ("/debts/1", "note"),
        ("/debts/1", "title"),
        ("/debts/1", "person"),
        ("/debts_back/0", "title"),
        ("/fop", "account"),
        ("/fop", "ep_pct"),
        ("/month", "prev_total"),
        ("/pays/0", "no"),
        ("/invoices/0", "uah"),
        ("/invoices/0", "date"),
        ("/invoices/0", "due"),
        ("/debts/0", "date"),
        ("/capital", "inv_day"),
        ("/subs/0", "amount"),
        ("/subs/0", "orig"),
        ("/subs/0", "note"),
        ("/finds/0", "conf"),
        ("/subs_off/0", "last"),
        ("/subs/0", "mark"),
        ("/finds/0", "mark"),
        ("/debts/0", "key"),
        ("/debts/3", "op"),
        ("/debts_back/0", "key"),
    ] {
        let mut v = demo();
        key(&mut v, parent, name, None);
        let path = format!("{}.{name}", parent[1..].replace('/', "."));
        let why = bad(&v);
        assert!(why.contains(&path), "{path}: {why}");
    }
}

#[test]
fn typo_in_option_name_rejected() {
    let mut v = demo();
    key(&mut v, "/pays/0", "amount", None);
    key(&mut v, "/pays/0", "ammount", Some(json!(-350)));
    assert!(bad(&v).contains("pays.0.ammount"));
}

#[test]
fn array_instead_of_object_rejected() {
    let mut v = demo();
    set(&mut v, "/base", json!(["UAH", 1.0]));
    assert!(bad(&v).contains("base"));
}

#[test]
fn nan_and_bad_date_rejected() {
    let mut v = demo();
    set(&mut v, "/ops/0/amount", Value::Null);
    bad(&v);

    let huge = DEMO.replacen("\"amount\": -164", "\"amount\": 1e999", 1);
    assert_ne!(huge, DEMO);
    assert!(prepare(&huge, NOW, NONE).is_err());
    assert!(prepare(&format!("{DEMO}x"), NOW, NONE).is_err());

    for (pointer, path) in [
        ("/history/0/date", "history.0.date"),
        ("/ops/0/date", "ops.0.date"),
        ("/pays/0/date", "pays.0.date"),
        ("/invoices/0/date", "invoices.0.date"),
        ("/invoices/0/due", "invoices.0.due"),
        ("/invoices/3/paid", "invoices.3.paid"),
        ("/debts/0/date", "debts.0.date"),
        ("/debts_back/0/date", "debts_back.0.date"),
        ("/fop/declare", "fop.declare"),
        ("/fop/pay", "fop.pay"),
        ("/subs/0/last", "subs.0.last"),
        ("/finds/0/next", "finds.0.next"),
        ("/subs_off/0/next", "subs_off.0.next"),
    ] {
        for wrong in ["22.12.2026", "2026-02-30", "2027-02-29", "2026-+2-22", ""] {
            let mut v = demo();
            set(&mut v, pointer, json!(wrong));
            assert!(bad(&v).contains(path), "{path} {wrong}");
        }
        let mut v = demo();
        set(&mut v, pointer, json!("2028-02-29"));
        assert!(prep(&v).is_ok(), "{path}");
    }
}

#[test]
fn other_values_are_checked() {
    for (pointer, path, wrong) in [
        ("/month/ym", "month.ym", json!("2026-13")),
        ("/month/ym", "month.ym", json!("2026-12-01")),
        ("/ops/0/time", "ops.0.time", json!("24:00")),
        ("/ops/0/time", "ops.0.time", json!("9:05")),
        ("/ops/0/time", "ops.0.time", json!("12:60")),
        ("/base/ccy", "base.ccy", json!("uah")),
        ("/base/ccy", "base.ccy", json!("ГРН")),
        ("/invoices/0/ccy", "invoices.0.ccy", json!("EURO")),
        ("/base/k", "base.k", json!(0)),
        ("/base/k", "base.k", json!(-41.5)),
        (
            "/calendar",
            "calendar",
            json!({"from": "2026-13", "to": "2027-12"}),
        ),
        (
            "/calendar",
            "calendar",
            json!({"from": "2027-01", "to": "2026-12"}),
        ),
        ("/subs/0/key", "subs.0.key", json!("Інтернет|350")),
        ("/finds/0/key", "finds.0.key", json!("")),
        ("/subs_off/1/key", "subs_off.1.key", json!("Хостинг|415")),
        (
            "/subs/4/orig",
            "subs.4.orig.ccy",
            json!({"amount": 7, "ccy": "€"}),
        ),
    ] {
        let mut v = demo();
        set(&mut v, pointer, wrong.clone());
        assert!(bad(&v).contains(path), "{path} {wrong}");
    }
}

#[test]
fn other_version() {
    let mut v = demo();
    set(&mut v, "/v", json!(2));
    // Новіша схема має нові поля: це все одно «несумісна версія», а не «зіпсований знімок».
    key(&mut v, "/ops/0", "new_field", Some(json!(1)));
    assert_eq!(prep(&v), Err(Error::Version));
    assert_eq!(read(v.to_string().as_bytes()), Err(Error::Version));
}

#[test]
fn limits() {
    let mut v = demo();
    let op = v["ops"][0].clone();
    set(&mut v, "/ops", Value::Array(vec![op.clone(); 20_000]));
    assert!(prep(&v).is_ok());
    set(&mut v, "/ops", Value::Array(vec![op; 20_001]));
    assert!(bad(&v).contains("ops"));

    // Назви обрізаються, тому межу за розміром досягаємо кількістю рядків.
    let mut v = demo();
    let row = json!({"date": "2026-12-22", "total": 1234567.25});
    set(
        &mut v,
        "/history",
        Value::Array(vec![row; MAX_SNAPSHOT / 36]),
    );
    assert_eq!(prep(&v), Err(Error::TooLarge));
}

#[test]
fn mask_table() {
    for (from, to) in [
        // Український IBAN
        (IBAN, "•••"),
        (
            "на UA12 3456 7890 1234 5678 9012 3456 7 дякую",
            "на ••• дякую",
        ),
        // Інший IBAN
        ("DE00123456781234567890", "•••"),
        ("IBAN PL00ABCD123456789012 ok", "IBAN ••• ok"),
        // Замаскована картка
        ("537541******1234", "•1234"),
        ("Переказ 4441 11** **** 9876", "Переказ •9876"),
        ("4441 •••• •••• 55", "•55"),
        ("444111xxxxxx4321", "•4321"),
        // Довге число з пробілами чи дефісами
        ("4111 1111 1111 1112", "•••"),
        ("рах. 1234-5678-9012 за світло", "рах. ••• за світло"),
        // Картка з іншими роздільниками
        ("4111.1111.1111.1112", "•••"),
        ("на 4111/1111/1111/1112 дякую", "на ••• дякую"),
        ("4111_1111_1111_1112", "•••"),
        // ІПН, ЄДРПОУ, рахунок
        ("ІПН 1234567890", "ІПН •••"),
        ("ЄДРПОУ 12345678", "ЄДРПОУ •••"),
    ] {
        assert_eq!(mask(from), to, "{from}");
    }
}

#[test]
fn mask_resists_bypass() {
    // Нерозривний, вузький, тонкий пробіли, дефіси, невидимі знаки.
    for sep in [
        "\u{00A0}", "\u{202F}", "\u{2009}", "\u{2011}", "\u{2013}", "\u{200B}", "  ",
    ] {
        let card = ["4111", "1111", "1111", "1112"].join(sep);
        assert_eq!(mask(&card), "•••", "картка {sep:?}");
        let iban = ["UA12", "3456", "7890", "1234", "5678", "9012", "3456", "7"].join(sep);
        assert_eq!(mask(&iban), "•••", "IBAN {sep:?}");
        let masked = ["4441", "11**", "****", "9876"].join(sep);
        assert_eq!(mask(&masked), "•9876", "замаскована {sep:?}");
    }
    let body = &IBAN[2..];
    for (from, to) in [
        (format!("U\u{0410}{body}"), "•••".to_string()),
        (format!("u\u{0430}{body}"), "•••".to_string()),
        (IBAN.to_lowercase(), "•••".to_string()),
        ("de00123456781234567890".into(), "•••".into()),
        (format!("IBAN:{IBAN}"), "IBAN:•••".into()),
        (format!("IBAN{IBAN}"), "IBAN•••".into()),
        ("р/р1234567890".into(), "р/р•••".into()),
        ("1234\u{200B}5678".into(), "•••".into()),
        // Префікс підмінено повністю: літери лишаються, цифр немає.
        (format!("ЦА{body}"), "ЦА•••".into()),
    ] {
        assert_eq!(mask(&from), to, "{from:?}");
    }
}

#[test]
fn mask_keeps_normal_text() {
    for text in [
        "Кава ☕ 2",
        "Оплата 2026-12-22",
        "Оплата 22.12.2026",
        "2026-12-22 14:05",
        "Дім 24/7",
        "Рейс PS 101",
        "АЗС №1234567",
        "1 250 000 ₴",
        "1\u{202F}250\u{202F}000 ₴",
        "Піца 🍕 4x4",
        "iPhone15ProMax256GB",
        "01.12.2026 – 31.12.2026",
        "2026/12/22",
        "1.250.000 ₴",
        "",
    ] {
        assert_eq!(mask(text), text);
    }
}

#[test]
fn every_text_field_is_masked() {
    let mut v = demo();
    for pointer in [
        "/cats/0/name",
        "/months/0/cats/0/name",
        "/ops/0/title",
        "/ops/0/cat",
        "/ops/0/account",
        "/pays/0/title",
        "/positions/0/name",
        "/invoices/0/client",
        "/debts/0/who",
        "/debts/0/note",
        "/debts/3/title",
        "/debts_back/0/who",
        "/debts_back/0/note",
        "/debts_back/0/title",
        "/fop/account",
        "/ops/0/sub",
        "/ops/0/comment",
        "/ops/0/counter",
        "/ops/0/note",
        "/ops/0/memo",
        "/ops/0/tag",
        "/mccs/0/name",
        "/accounts/0/name",
        "/subs/0/name",
        "/subs/0/cat",
        "/subs/0/note",
        "/subs/0/why",
        "/finds/0/name",
        "/finds/0/conf",
        "/subs_off/0/name",
        "/subs_off/0/note",
    ] {
        set(&mut v, pointer, json!(format!("x {IBAN}")));
    }
    let bytes = prepare(&v.to_string(), NOW, NONE).unwrap();
    let text = std::str::from_utf8(bytes.as_bytes()).unwrap();
    assert!(!text.contains("1234567"), "{text}");
    assert_eq!(text.matches("x •••").count(), 31);
}

#[test]
fn invoice_number_not_masked() {
    let mut v = demo();
    set(&mut v, "/invoices/0/no", json!("20261222"));
    set(&mut v, "/positions/0/symbol", json!("12345678"));
    let got = prep(&v).unwrap();
    assert_eq!(got.invoices[0].no, "20261222");
    assert_eq!(got.positions[0].symbol, "12345678");
}

#[test]
fn positional_form_cannot_skip_version() {
    // Serde приймає структуру й масивом, де ключа «v» немає взагалі.
    let v = demo();
    let row: Vec<Value> = [
        "v",
        "made_at",
        "utc_min",
        "base",
        "rates",
        "sources",
        "capital",
        "history",
        "month",
        "cats",
        "months",
        "ops",
        "pays",
        "positions",
        "invoices",
        "debts",
    ]
    .iter()
    .map(|name| {
        if *name == "v" {
            json!(2)
        } else {
            v[*name].clone()
        }
    })
    .collect();
    let row = Value::Array(row);
    assert_eq!(read(row.to_string().as_bytes()), Err(Error::Version));
    assert_eq!(prep(&row), Err(Error::Version));
}

#[test]
fn mask_keywords() {
    for (from, to) in [
        ("ІПН 301 234 5678", "ІПН •••"),
        ("іпн: 301-234-5678", "іпн: •••"),
        ("IПН 123456", "IПН •••"),
        ("РНОКПП 301.234.5678", "РНОКПП •••"),
        ("ЄДРПОУ 1234 5678", "ЄДРПОУ •••"),
        ("едрпоу №123456", "едрпоу №•••"),
        ("ІПН: № 301 234 5678", "ІПН: № •••"),
        ("ИНН 123456", "ИНН •••"),
        ("р/р 26/00/123456", "р/р •••"),
        ("тел. 67-12-34", "тел. •••"),
        ("Тел: (044) 123-45", "Тел: (•••"),
        ("IBAN 1234 5678", "IBAN •••"),
    ] {
        assert_eq!(mask(from), to, "{from}");
    }
}

#[test]
fn mask_brief_numbers() {
    for from in [
        "050 123 45 67",
        "(050) 123-45-67",
        "+38 (050) 123-45-67",
        "38.050.123.45.67",
        "0501234567",
        "+48 601 234 567",
        // Контрольні цифри хибні навмисно: справжній номер зупинив би privacy_check.
        "NL00 ABNA 0417 1643 00",
        "UA12.3456.7890.1234.5678.9012.3456.7",
        "UA12_3456/7890.1234_5678/9012.3456_7",
        "4111 / 1111 / 1111 / 1112",
        "4111. 1111. 1111. 1112",
        "4111 · 1111 · 1111 · 1112",
        "4111 | 1111 | 1111 | 1112",
        "4111:1111:1111:1112",
        "4111, 1111, 1111, 1112",
    ] {
        assert_eq!(mask(from), "•••", "{from}");
    }
    for (from, to) in [
        ("мама 050 123 45 67, дім", "мама •••, дім"),
        ("0501234567,0671234567", "•••,•••"),
        ("картка **9876", "картка **9876"),
        // Дріб — лише після самотнього нуля.
        ("10.12345678", "10.•••"),
        ("0.4111111111111112", "0.•••"),
        ("0,26001234567890", "0,•••"),
        ("0.4111 1111 1111 1112", "0.•••"),
        ("537541 ** 1234", "•1234"),
        ("4441 11xxxx 9876", "•9876"),
    ] {
        assert_eq!(mask(from), to, "{from}");
    }
}

#[test]
fn mask_keeps_dates_and_periods() {
    for text in [
        "Оренда 2026-12-01 - 2026-12-31",
        "2026-12-01 – 2026-12-31",
        "01.12-31.12.2026",
        "01.12.2026 – 31.12.2026",
        "ФОП ЄП 2026-10 2026-11 2026-12",
        "12.2026 01.2027 02.2027",
        "PS 101 2026-12-22 14:05",
        "1 250 000 000 ₴",
        "Кабель 2000 хх 50",
        "0.001234567 BTC",
        "0,123456789012 ETH",
        "Готель 123456",
        "1111 і 2222 і 3333 і 4444",
        // Періоди без пробілів: друга дата впритул, але це не довгий номер.
        "01.12.2026-31.12.2026",
        "01.12.2026 - 31.12.2026",
        "2026-12-01-2026-12-31",
        "01/12/2026-31/12/2026",
    ] {
        assert_eq!(mask(text), text);
    }
}

#[test]
fn mask_date_inside_long_number_is_not_a_date() {
    for text in [
        "12026-12-2212345",
        "99-2026-12-22-99999",
        "2026-12-22-123456",
    ] {
        let out = mask(text);
        assert!(out.contains("•••"), "{text} → {out}");
    }
}

#[test]
fn mask_known_gaps() {
    // Поведінка, яку треба знати: тест не дасть їй змінитися непомітно.
    // Без слова-підказки, `0` чи `+` попереду 8–11 цифр групами не впізнати.
    for text in ["1234 567 890", "50 123 45 67", "12 34 56 78"] {
        assert_eq!(mask(text), text);
    }
    // І навпаки: чотири роки підряд виглядають як номер картки.
    assert_eq!(mask("2024 2025 2026 2027"), "•••");
}

#[test]
fn mask_is_linear_on_hostile_text() {
    for unit in [
        "1 1 1 1 1 1 1 1 1 1 1x",
        "0-",
        "0",
        "4111 ",
        "2026-12-",
        "01.12.2026",
        "2026-12 ",
        "0501234567,",
        "ІПН ",
        "+1 ",
        "UA1 ",
        "AB12 ",
    ] {
        let text = unit.repeat(200 * 1024 / unit.len());
        // Найкращий із трьох: решта тестів ділить процесор, а квадратичний
        // пошук не вклався б у жодну спробу.
        let mut best = f64::MAX;
        for _ in 0..3 {
            let start = std::time::Instant::now();
            std::hint::black_box(mask(&text));
            best = best.min(start.elapsed().as_secs_f64());
            if best < 10.0 {
                break;
            }
        }
        // Запас для повільного CI: квадратичний пошук ішов би хвилинами.
        assert!(best < 10.0, "{unit:?}: {best} с");
    }
}

#[test]
fn tags_get_only_exact_rules() {
    for (tag, want) in [
        ("20261222", "20261222"),
        ("2026-12-22-0001", "2026-12-22-0001"),
        ("AAPL  261218C00150000", "AAPL  261218C00150000"),
        ("0501234567", "0501234567"),
        (IBAN, "•••"),
        ("NL00 ABNA 0417 1643 00", "•••"),
        ("DE00123456781234567890", "•••"),
        ("537541******1234", "•1234"),
        ("4111.1111.1111.1112", "•••"),
        ("4111111111112", "•••"),
        // Компактне правило IBAN без меж слова зачіпає й тикер опціону.
        ("AAPL261218C00150000", "AA•••"),
    ] {
        let mut v = demo();
        set(&mut v, "/invoices/0/no", json!(tag));
        set(&mut v, "/positions/0/symbol", json!(tag));
        let got = prep(&v).unwrap();
        assert_eq!(got.invoices[0].no, want, "no {tag}");
        assert_eq!(got.positions[0].symbol, want, "symbol {tag}");
    }
}

#[test]
fn long_texts_are_cut_after_masking() {
    let mut v = demo();
    // Номер перетинає межу: різання до маски лишило б його початок.
    let title = format!("{} {IBAN} {}", "а".repeat(290), "б".repeat(100));
    set(&mut v, "/ops/0/title", json!(title));
    set(&mut v, "/debts/0/note", json!("ї".repeat(300)));
    set(&mut v, "/invoices/0/no", json!("№".repeat(41)));
    set(&mut v, "/positions/0/symbol", json!("Я".repeat(40)));
    let got = prep(&v).unwrap();
    let title = &got.ops[0].title;
    assert_eq!(title.chars().count(), 300);
    assert!(title.ends_with('…') && title.contains("••• б"), "{title}");
    assert!(!title.contains("UA1"));
    assert_eq!(got.debts[0].note.as_deref(), Some("ї".repeat(300).as_str()));
    assert_eq!(got.invoices[0].no, format!("{}…", "№".repeat(39)));
    assert_eq!(got.positions[0].symbol, "Я".repeat(40));
}

#[test]
fn timestamps_are_checked() {
    const FROM: i64 = 1_577_836_800;
    for name in ["made_at", "mono", "ibkr", "binance", "quotes", "fx"] {
        let (pointer, path) = if name == "made_at" {
            ("/made_at".to_string(), name.to_string())
        } else {
            (format!("/sources/{name}"), format!("sources.{name}"))
        };
        for wrong in [0, -1, FROM - 1, NOW + 86_401, NOW * 1000, i64::MAX] {
            let mut v = demo();
            set(&mut v, &pointer, json!(wrong));
            assert!(bad(&v).contains(&path), "{path} {wrong}");
        }
        for right in [FROM, NOW + 86_400] {
            let mut v = demo();
            set(&mut v, &pointer, json!(right));
            assert!(prep(&v).is_ok(), "{path} {right}");
        }
    }
    // Годинник Mac на краю типу не валить апку.
    assert!(prepare(DEMO, i64::MAX, NONE).is_ok());
}

#[test]
fn debug_shows_only_counts() {
    let s: Snapshot = serde_json::from_str(DEMO).unwrap();
    let text = format!("{s:?}");
    assert!(text.starts_with("Snapshot {"), "{text}");
    assert!(text.contains("ops: 21"), "{text}");
    assert!(text.len() < 250, "{text}");
    for (got, name) in [
        (format!("{:?}", s.base), "Base"),
        (format!("{:?}", s.capital), "Capital"),
        (format!("{:?}", s.history[0]), "CapPoint"),
        (format!("{:?}", s.month), "Month"),
        (format!("{:?}", s.cats[0]), "Cat"),
        (format!("{:?}", s.months[0]), "MonthSum"),
        (format!("{:?}", s.ops[0]), "Op"),
        (format!("{:?}", s.pays[0]), "Pay"),
        (format!("{:?}", s.positions[0]), "Position"),
        (format!("{:?}", s.invoices[0]), "Invoice"),
        (format!("{:?}", s.debts[0]), "Debt"),
        (format!("{:?}", s.fop.as_ref().unwrap()), "Fop"),
        (
            format!("{:?}", s.fop.as_ref().unwrap().quarters[0]),
            "FopQuarter",
        ),
        (format!("{:?}", s.projects[0]), "Project"),
        (format!("{:?}", s.projects[0].rows[0]), "Row"),
        (format!("{:?}", s.templates[0]), "Template"),
        (format!("{:?}", s.clients[0]), "Client"),
        (format!("{:?}", s.work_types[0]), "WorkType"),
        (format!("{:?}", s.subs[0]), "Regular"),
    ] {
        assert_eq!(got, name);
    }
}

#[test]
fn error_path_hides_strange_keys() {
    let token = "eyJhbGciOiJ".repeat(100_000);
    for (name, want) in [
        (token.as_str(), "ops.0.…"),
        ("Secret", "ops.0.…"),
        ("a.b", "ops.0.…"),
        ("abcdefghijklmnopqrstuvwxy", "ops.0.…"),
        ("abcdefghijklmnopqrstuvwx", "ops.0.abcdefghijklmnopqrstuvwx"),
        ("x1234567890", "ops.0.x•••"),
        ("new_field_2", "ops.0.new_field_2"),
    ] {
        let mut v = demo();
        key(&mut v, "/ops/0", name, Some(json!(1)));
        let why = bad(&v);
        assert!(why.ends_with(want), "{want}: {why:.200}");
        assert!(why.len() < 200);
    }
    // Тисяча крапок у ключі не перетворюється на тисячу «безпечних» частин.
    let mut v = demo();
    key(&mut v, "/ops/0", &"a.".repeat(100_000), Some(json!(1)));
    assert!(bad(&v).len() < 200);
}

/// Без цього тести на відмову проходили б і тоді, коли не приймається сам `demo.json`.
fn accepted_demo() -> Value {
    let v = demo();
    prep(&v).unwrap();
    v
}

#[test]
fn debt_and_invoice_without_date_are_accepted() {
    let mut v = accepted_demo();
    set(&mut v, "/debts/0/date", Value::Null);
    set(&mut v, "/invoices/0/date", Value::Null);
    set(&mut v, "/invoices/0/due", Value::Null);
    let got = prep(&v).unwrap();
    assert_eq!(got.debts[0].date, None);
    assert_eq!(got.invoices[0].date, None);
    assert_eq!(got.invoices[0].due, None);
}

#[test]
fn empty_date_string_is_rejected() {
    for (pointer, path) in [
        ("/debts/0/date", "debts.0.date"),
        ("/invoices/0/date", "invoices.0.date"),
        ("/invoices/0/due", "invoices.0.due"),
    ] {
        let mut v = accepted_demo();
        set(&mut v, pointer, json!(""));
        assert!(bad(&v).contains(path), "{path}");
    }
}

#[test]
fn missing_op_kind_is_rejected() {
    let mut v = accepted_demo();
    key(&mut v, "/ops/0", "kind", None);
    bad(&v);
}

#[test]
fn unknown_op_kind_is_rejected() {
    for wrong in [json!("transfer"), json!("Spend"), Value::Null] {
        let mut v = accepted_demo();
        set(&mut v, "/ops/0/kind", wrong.clone());
        let why = bad(&v);
        assert!(!why.contains("transfer"), "{wrong}: {why}");
    }
}

#[test]
fn pay_number_is_masked_like_invoice_number() {
    for (number, want) in [(IBAN, "•••"), ("INV-2026-041", "INV-2026-041")] {
        let mut v = accepted_demo();
        set(&mut v, "/pays/2/no", json!(number));
        set(&mut v, "/invoices/1/no", json!(number));
        let got = prep(&v).unwrap();
        assert_eq!(got.pays[2].no.as_deref(), Some(want));
        assert_eq!(got.invoices[1].no, want);
    }
}

#[test]
fn subscription_points_only_to_operations_it_has() {
    // 21 операція: місця 0–20, за зростанням і без повторів.
    for wrong in [json!([21]), json!([7, 7]), json!([9, 2])] {
        let mut v = accepted_demo();
        set(&mut v, "/subs/0/ops", wrong.clone());
        assert!(bad(&v).contains("subs.0.ops"), "{wrong}");
    }
    let mut v = accepted_demo();
    set(&mut v, "/subs/0/ops", json!([0, 20]));
    assert_eq!(prep(&v).unwrap().subs[0].ops, [0, 20]);
}

#[test]
fn subscription_periods_are_those_of_the_mac() {
    // Ключі `SUB_PERIODS` у шаблоні.
    let page = include_str!("../../app/app.template.html");
    let from = page.find("const SUB_PERIODS").unwrap();
    let list = &page[from..from + page[from..].find("];").unwrap()];
    let keys: Vec<&str> = list
        .split("k:'")
        .skip(1)
        .map(|part| part.split('\'').next().unwrap())
        .collect();
    assert_eq!(keys.len(), 6);
    for key in keys {
        let mut v = accepted_demo();
        set(&mut v, "/subs/0/period", json!(key));
        assert!(prep(&v).is_ok(), "{key}");
    }
    let mut v = accepted_demo();
    set(&mut v, "/subs/0/period", json!("day"));
    bad(&v);
}

#[test]
fn copy_made_before_subscriptions_still_opens() {
    let mut v = demo();
    for name in [
        "calendar",
        "subs",
        "finds",
        "subs_off",
        "can_sub_off",
        "subs_month",
        "subs_year",
    ] {
        key(&mut v, "", name, None);
    }
    let got = read(v.to_string().as_bytes()).unwrap();
    assert!(got.calendar.is_none() && got.subs.is_empty() && got.finds.is_empty());
    // Саме `None`, а не порожній список: старий Mac команди «відновити» не знає.
    assert!(got.subs_off.is_none() && !got.can_sub_off);
    assert_eq!((got.subs_month, got.subs_year), (None, None));
    assert!(bad(&v).contains("calendar"));
}

#[test]
fn too_many_subscriptions_are_rejected() {
    let mut v = accepted_demo();
    let one = v["finds"][0].clone();
    set(&mut v, "/finds", Value::Array(vec![one.clone(); 500]));
    assert!(prep(&v).is_ok());
    set(&mut v, "/finds", Value::Array(vec![one.clone(); 501]));
    assert!(bad(&v).ends_with("finds"));
    let mut v = accepted_demo();
    set(&mut v, "/subs_off", Value::Array(vec![one; 501]));
    assert!(bad(&v).ends_with("subs_off"));
}

#[test]
fn non_finite_new_sums_are_rejected() {
    // `json!` перетворює нескінченність на `null`, тому псуємо сам текст.
    accepted_demo();
    for (from, to) in [
        ("\"prev_total\": 58240", "\"prev_total\": 1e999"),
        ("\"uah\": 19400", "\"uah\": 1e999"),
        ("\"inv_day\": 1190", "\"inv_day\": 1e999"),
        ("\"exp\": 58240", "\"exp\": 1e999"),
    ] {
        let huge = DEMO.replacen(from, to, 1);
        assert_ne!(huge, DEMO);
        assert!(
            matches!(prepare(&huge, NOW, NONE), Err(Error::BadSnapshot(_))),
            "{to}"
        );
    }
}

#[test]
fn utc_min_outside_the_globe_is_rejected() {
    for wrong in [-721, 841] {
        let mut v = accepted_demo();
        set(&mut v, "/utc_min", json!(wrong));
        assert!(bad(&v).contains("utc_min"), "{wrong}");
    }
    for right in [-720, 120, 840] {
        let mut v = accepted_demo();
        set(&mut v, "/utc_min", json!(right));
        assert_eq!(prep(&v).unwrap().utc_min, right);
    }
}

#[test]
fn missing_utc_min_is_rejected() {
    let mut v = accepted_demo();
    key(&mut v, "", "utc_min", None);
    bad(&v);
}

#[test]
fn non_finite_inv_day_is_rejected() {
    accepted_demo();
    let huge = DEMO.replacen("\"inv_day\": 1190", "\"inv_day\": 1e999", 1);
    assert_ne!(huge, DEMO);
    assert!(matches!(
        prepare(&huge, NOW, NONE),
        Err(Error::BadSnapshot(_))
    ));
    let mut v = accepted_demo();
    set(&mut v, "/capital/inv_day", Value::Null);
    assert_eq!(prep(&v).unwrap().capital.inv_day, None);
}

#[test]
fn twenty_thousand_ops_fit() {
    let mut v = accepted_demo();
    let mut typical = v["ops"].as_array().unwrap().clone();
    // Двадцять тисяч уміщаються лише без подробиць, id та підкатегорій: `pack`
    // знімає подробиці, а цих двох не чіпає. Mac шле не більше 15 000.
    for op in &mut typical {
        for name in NEW_OP {
            op[name] = Value::Null;
        }
        op["manual"] = json!(false);
    }
    let ops: Vec<Value> = typical.iter().cycle().take(20_000).cloned().collect();
    set(&mut v, "/ops", Value::Array(ops.clone()));
    let bytes = prepare(&v.to_string(), NOW, NONE).unwrap();
    let len = bytes.as_bytes().len();
    println!("20 000 операцій: {len} байтів з {MAX_SNAPSHOT}");
    assert!(len < MAX_SNAPSHOT, "{len}");
    assert_eq!(read(bytes.as_bytes()).unwrap().ops.len(), 20_000);

    let mut over = ops;
    over.push(typical[0].clone());
    set(&mut v, "/ops", Value::Array(over));
    assert!(bad(&v).contains("ops"));
}

#[test]
fn the_most_ops_mac_sends_keep_their_links() {
    let mut v = accepted_demo();
    let typical = v["ops"].as_array().unwrap().clone();
    let ops: Vec<Value> = typical.iter().cycle().take(15_000).cloned().collect();
    set(&mut v, "/ops", Value::Array(ops));
    let bytes = prepare(&v.to_string(), NOW, NONE).unwrap();
    println!("15 000 звичайних: {} байтів", bytes.as_bytes().len());
    let got = read(bytes.as_bytes()).unwrap();
    assert_eq!(got.ops.len(), 15_000);
    assert!(got.ops.iter().all(|op| op.id.is_some() && op.sub.is_some()));
}

#[test]
fn month_category_is_masked() {
    let mut v = accepted_demo();
    set(
        &mut v,
        "/months/1/cats/0/name",
        json!(format!("Оренда {IBAN}")),
    );
    let got = prep(&v).unwrap();
    assert_eq!(got.months[1].cats[0].name, "Оренда •••");
}

#[test]
fn months_must_be_newest_first() {
    for (pointer, wrong, path) in [
        ("/months/1/ym", "2026-12", "months.1.ym"),
        ("/months/1/ym", "2026-11", "months.1.ym"),
        ("/months/0/ym", "2026-12", "months.0.ym"),
        ("/months/0/ym", "2027-01", "months.0.ym"),
        ("/months/0/ym", "2026-13", "months.0.ym"),
    ] {
        let mut v = accepted_demo();
        set(&mut v, pointer, json!(wrong));
        assert!(bad(&v).contains(path), "{pointer} {wrong}");
    }
}

#[test]
fn month_count_is_limited() {
    let month = |i: u32| {
        json!({"ym": format!("{:04}-{:02}", 2025 - i / 12, 12 - i % 12),
               "exp": 0, "inc": 0, "cats": []})
    };
    let mut v = accepted_demo();
    set(&mut v, "/months", (0..600).map(month).collect());
    assert!(prep(&v).is_ok());
    set(&mut v, "/months", (0..601).map(month).collect());
    assert!(bad(&v).contains("months"));
}

#[test]
fn old_copy_without_rates_and_orig_reads() {
    let mut v = demo();
    key(&mut v, "", "rates", None);
    for op in v["ops"].as_array_mut().unwrap() {
        op.as_object_mut().unwrap().remove("orig");
    }
    let got = read(v.to_string().as_bytes()).unwrap();
    assert!(got.rates.is_empty());
    assert!(got.ops.iter().all(|op| op.orig.is_none()));
}

#[test]
fn mac_must_send_rates() {
    let mut v = demo();
    key(&mut v, "", "rates", None);
    assert!(bad(&v).contains("rates"));
}

#[test]
fn bad_rates_rejected() {
    let rate = |ccy: &str, k: f64| json!({"ccy": ccy, "k": k});
    let many: Vec<Value> = ('A'..='K').map(|c| rate(&format!("AA{c}"), 1.0)).collect();
    assert_eq!(many.len(), 11);
    for (rates, path) in [
        (vec![rate("USD", 0.0)], "rates.0.k"),
        (vec![rate("USD", -1.0)], "rates.0.k"),
        (vec![rate("usd", 41.5)], "rates.0.ccy"),
        (vec![rate("USD", 41.5), rate("USD", 42.0)], "rates.1.ccy"),
        (many, "rates"),
    ] {
        let mut v = demo();
        set(&mut v, "/rates", Value::Array(rates));
        let why = bad(&v);
        assert!(why.contains(path), "{path}: {why}");
    }
}

#[test]
fn bad_orig_rejected() {
    let mut v = demo();
    set(&mut v, "/ops/0/orig", json!({"amount": -1, "ccy": "usd"}));
    assert!(bad(&v).contains("ops.0.orig.ccy"));
}

/// Номери картки з хибною контрольною сумою: справжній зупинив би privacy_check.
const CARD: &str = "4441 1100 0000 0000";

#[test]
fn every_new_text_field_hides_card_and_iban() {
    let fields = [
        "/ops/0/sub",
        "/ops/0/comment",
        "/ops/0/counter",
        "/ops/0/note",
        "/ops/0/memo",
        "/ops/0/tag",
        "/mccs/0/name",
        "/accounts/0/name",
    ];
    for secret in [CARD, IBAN] {
        for pointer in fields {
            let mut v = demo();
            set(&mut v, pointer, json!(format!("x {secret}")));
            let bytes = prepare(&v.to_string(), NOW, NONE).unwrap();
            let text = std::str::from_utf8(bytes.as_bytes()).unwrap();
            assert!(!text.contains(secret), "{pointer}");
            assert!(!text.contains("1234567"), "{pointer}");
            assert!(!text.contains("0000 0000"), "{pointer}");
        }
    }
}

#[test]
fn old_copy_without_new_fields_reads() {
    let mut v = demo();
    for name in ["mccs", "accounts", "forecast", "detail_from"] {
        key(&mut v, "", name, None);
    }
    for op in v["ops"].as_array_mut().unwrap() {
        let op = op.as_object_mut().unwrap();
        for name in NEW_OP {
            op.remove(name);
        }
    }
    let got = read(v.to_string().as_bytes()).unwrap();
    assert!(got.mccs.is_empty() && got.accounts.is_empty());
    assert!(got.forecast.is_none() && got.detail_from.is_none());
    assert!(got.ops.iter().all(|op| op.id.is_none() && !op.manual));
}

const NEW_OP: [&str; 18] = [
    "id",
    "sub",
    "mcc",
    "comment",
    "counter",
    "note",
    "memo",
    "tag",
    "tag_key",
    "cashback",
    "commission",
    "balance",
    "in_op",
    "rate",
    "refund_of",
    "refunded_by",
    "pair",
    "manual",
];

#[test]
fn mac_must_send_every_new_field() {
    let mut v = demo();
    key(&mut v, "", "edit", None);
    assert!(bad(&v).contains("edit"));
    for name in NEW_OP {
        let mut v = demo();
        key(&mut v, "/ops/0", name, None);
        assert!(bad(&v).contains(&format!("ops.0.{name}")), "{name}");
    }
    for name in ["mccs", "accounts", "forecast", "detail_from"] {
        let mut v = demo();
        key(&mut v, "", name, None);
        assert!(bad(&v).contains(name), "{name}");
    }
}

#[test]
fn bad_links_are_rejected() {
    for name in ["id", "refund_of", "refunded_by", "pair"] {
        for wrong in [
            "",
            "a b",
            "a/b",
            "ід",
            "4441110000000000",
            "x1234567890123",
            &"a".repeat(65),
        ] {
            let mut v = demo();
            set(&mut v, &format!("/ops/0/{name}"), json!(wrong));
            let why = bad(&v);
            assert!(why.contains(&format!("ops.0.{name}")), "{name}: {why}");
        }
        // Дванадцять цифр і межа довжини ще годяться.
        for good in [
            "man_123456789012",
            "123456789012-123456789012",
            &"a".repeat(64),
        ] {
            let mut v = demo();
            set(&mut v, &format!("/ops/0/{name}"), json!(good));
            prep(&v).unwrap();
        }
    }
}

#[test]
fn mac_never_sends_detail_from() {
    let mut v = demo();
    set(&mut v, "/detail_from", json!("2026-01-01"));
    assert!(bad(&v).contains("detail_from"));
}

#[test]
fn bytes_have_no_empty_op_fields() {
    let bytes = prepare(DEMO, NOW, NONE).unwrap();
    let v: Value = serde_json::from_slice(bytes.as_bytes()).unwrap();
    for op in v["ops"].as_array().unwrap() {
        let op = op.as_object().unwrap();
        assert!(op.values().all(|x| !x.is_null()), "{op:?}");
        assert_ne!(op.get("manual"), Some(&Value::Bool(false)));
        // Обовʼязкові для старої апки лишаються, зокрема `hold: false`.
        for name in ["date", "kind", "title", "cat", "amount", "account", "hold"] {
            assert!(op.contains_key(name), "{name}");
        }
    }
}

/// `n` операцій, по п'ять на день, новіші перші; назви й коментарі довгі.
fn heavy(n: usize, comment: &str) -> Value {
    let mut v = demo();
    let typical = v["ops"][0].clone();
    let ops: Vec<Value> = (0..n)
        .map(|i| {
            let day = i / 5;
            let mut op = typical.clone();
            op["date"] = json!(format!(
                "{:04}-{:02}-{:02}",
                2026 - day / 336,
                12 - day % 336 / 28,
                28 - day % 28
            ));
            op["id"] = json!(format!("op{i}"));
            op["refund_of"] = json!("op0");
            op["title"] = json!("Крамниця вигаданих речей на розі");
            op["comment"] = json!(comment);
            op["counter"] = json!("Вигаданий контрагент із довгою назвою");
            op
        })
        .collect();
    set(&mut v, "/ops", Value::Array(ops));
    v
}

#[test]
fn oversized_snapshot_drops_details_of_oldest_days_only() {
    let comment = "Довгий коментар про вигадану покупку № 12, ".repeat(8);
    let v = heavy(15_000, &comment);
    let json = v.to_string();
    let started = std::time::Instant::now();
    let bytes = prepare(&json, NOW, NONE).unwrap();
    let took = started.elapsed();
    let len = bytes.as_bytes().len();
    println!("15 000 операцій: {len} байтів з {MAX_SNAPSHOT}, prepare() {took:?}");
    assert!(len <= MAX_SNAPSHOT, "{len}");
    // Без запасу в тисячі рядків: ріжемо стільки, скільки треба.
    assert!(len > MAX_SNAPSHOT - 20_000, "{len}");
    if !cfg!(debug_assertions) {
        assert!(took.as_secs_f64() <= 2.0, "{took:?}");
    }
    let got = read(bytes.as_bytes()).unwrap();
    assert_eq!(got.ops.len(), 15_000);
    let from = got.detail_from.clone().unwrap();
    assert!(got.ops.iter().any(|op| op.date < from));
    for (i, op) in got.ops.iter().enumerate() {
        assert_eq!(op.id.as_deref(), Some(format!("op{i}").as_str()));
        assert_eq!(op.refund_of.as_deref(), Some("op0"));
        assert!(op.sub.is_some());
        let kept = op.date >= from;
        assert_eq!(op.comment.is_some(), kept, "{i} {}", op.date);
        assert_eq!(op.counter.is_some(), kept, "{i}");
        assert_eq!(op.mcc.is_some(), kept, "{i}");
    }
}

#[test]
fn snapshot_that_fits_keeps_every_detail() {
    let got = read(prepare(DEMO, NOW, NONE).unwrap().as_bytes()).unwrap();
    assert_eq!(got.detail_from, None);
}

const NEW_ROOT: [&str; 6] = [
    "projects",
    "templates",
    "clients",
    "profiles",
    "work_types",
    "next_invoice",
];

#[test]
fn old_copy_without_estimates_reads() {
    let mut v = demo();
    for name in NEW_ROOT {
        key(&mut v, "", name, None);
    }
    for inv in v["invoices"].as_array_mut().unwrap() {
        let inv = inv.as_object_mut().unwrap();
        inv.remove("project");
        inv.remove("doc");
    }
    let got = read(v.to_string().as_bytes()).unwrap();
    assert!(!got.can_change && got.projects.is_empty() && got.templates.is_empty());
    assert!(got.clients.is_empty() && got.profiles.is_empty() && got.work_types.is_empty());
    assert_eq!(got.next_invoice, None);
    assert!(got
        .invoices
        .iter()
        .all(|i| i.project.is_none() && !i.doc && i.masked.is_empty()));
}

#[test]
fn mac_must_send_estimate_fields() {
    for name in NEW_ROOT {
        let mut v = accepted_demo();
        key(&mut v, "", name, None);
        assert!(bad(&v).contains(name), "{name}");
    }
    for (parent, name) in [
        ("/invoices/0", "project"),
        ("/invoices/0", "doc"),
        ("/projects/0", "id"),
        ("/projects/0", "paid"),
        ("/projects/0", "client_at"),
        ("/projects/0/rows/0", "id"),
        ("/projects/0/rows/0", "note"),
        ("/templates/0/rows/0", "note"),
    ] {
        let mut v = accepted_demo();
        key(&mut v, parent, name, None);
        let path = format!("{}.{name}", parent[1..].replace('/', "."));
        let why = bad(&v);
        assert!(why.contains(&path), "{path}: {why}");
    }
}

#[test]
fn can_change_comes_only_from_rust() {
    for allowed in [false, true] {
        let allow = Allow {
            change: allowed,
            ask: false,
        };
        let bytes = prepare(DEMO, NOW, allow).unwrap();
        assert_eq!(read(bytes.as_bytes()).unwrap().can_change, allowed);
        let text = std::str::from_utf8(bytes.as_bytes()).unwrap();
        assert_eq!(text.contains("can_change"), allowed);
    }
    let mut v = accepted_demo();
    key(&mut v, "", "can_change", Some(json!(false)));
    prep(&v).unwrap();
    set(&mut v, "/can_change", json!(true));
    assert!(bad(&v).contains("can_change"));
}

#[test]
fn masked_comes_only_from_rust() {
    for pointer in [
        "/projects/0",
        "/projects/0/rows/0",
        "/templates/0",
        "/templates/0/rows/0",
        "/clients/1",
        "/invoices/0",
        "/subs/0",
        "/finds/0",
        "/subs_off/0",
        "/debts/0",
        "/debts_back/0",
    ] {
        let mut v = accepted_demo();
        key(&mut v, pointer, "masked", Some(json!([])));
        prep(&v).unwrap();
        key(&mut v, pointer, "masked", Some(json!(["name"])));
        assert!(bad(&v).contains("masked"), "{pointer}");
    }
    let bytes = prepare(DEMO, NOW, NONE).unwrap();
    let v: Value = serde_json::from_slice(bytes.as_bytes()).unwrap();
    let mut v2 = accepted_demo();
    key(&mut v2, "/ops/0", "memo_masked", Some(json!(true)));
    assert!(bad(&v2).contains("ops.0.memo_masked"));
    // Порожні позначки в байти не пишуться.
    assert!(v["projects"][0].get("masked").is_none());
    assert_eq!(v["clients"][0]["masked"], json!(["reg"]));
}

#[test]
fn masked_names_every_changed_field() {
    let mut v = accepted_demo();
    let secret = json!(format!("x {IBAN}"));
    for pointer in [
        "/projects/0/client",
        "/projects/0/name",
        "/projects/0/open/0",
        "/projects/0/rows/0/task",
        "/projects/0/rows/0/note",
        "/templates/0/name",
        "/templates/0/rows/0/task",
        "/templates/0/rows/0/note",
        "/clients/1/key",
        "/clients/1/name",
        "/clients/1/reg",
        "/clients/1/addr",
        "/clients/1/agr",
        "/clients/1/agr_date",
        "/invoices/0/client",
        "/work_types/0/name",
        "/ops/4/memo",
        "/subs/0/name",
        "/subs/0/note",
        "/finds/0/cat",
        "/subs_off/0/why",
        "/debts/3/who",
        "/debts/3/note",
        "/debts_back/0/who",
    ] {
        set(&mut v, pointer, secret.clone());
    }
    set(&mut v, "/invoices/0/no", json!(IBAN));
    set(&mut v, "/projects/0/rows/1/note", json!("ї".repeat(301)));
    let bytes = prepare(&v.to_string(), NOW, NONE).unwrap();
    let text = std::str::from_utf8(bytes.as_bytes()).unwrap();
    assert!(!text.contains("1234567"), "{text}");
    let got = read(bytes.as_bytes()).unwrap();
    let p = &got.projects[0];
    assert_eq!(p.masked, ["client", "name", "open"]);
    assert_eq!(p.rows[0].masked, ["task", "note"]);
    assert_eq!(p.rows[1].masked, ["note"]);
    assert_eq!(got.templates[0].masked, ["name"]);
    assert_eq!(got.templates[0].rows[0].masked, ["task", "note"]);
    assert_eq!(
        got.clients[1].masked,
        ["key", "name", "reg", "addr", "agr", "agr_date"]
    );
    assert_eq!(got.invoices[0].masked, ["client", "no"]);
    assert_eq!(got.work_types[0].name, "x •••");
    let hidden: Vec<bool> = got.ops.iter().map(|o| o.memo_masked).collect();
    assert_eq!(hidden.iter().filter(|m| **m).count(), 1);
    assert!(hidden[4]);
    assert_eq!(got.subs[0].masked, ["name", "note"]);
    assert_eq!(got.finds[0].masked, ["cat"]);
    // Пояснення пошуку телефон назад не шле.
    assert!(got.subs_off.unwrap()[0].masked.is_empty());
    assert_eq!(got.debts[3].masked, ["who"]);
    assert_eq!(got.debts_back[0].masked, ["who"]);
}

#[test]
fn edit_lists_drop_every_changed_name() {
    let mut v = accepted_demo();
    let secret = json!(format!("x {IBAN}"));
    for pointer in [
        "/edit/cats/0/name",
        "/edit/cats/2/subs/0",
        "/edit/tag_cats/0",
        "/edit/who/1",
        "/edit/tags/1/name",
    ] {
        set(&mut v, pointer, secret.clone());
    }
    let bytes = prepare(&v.to_string(), NOW, NONE).unwrap();
    let text = std::str::from_utf8(bytes.as_bytes()).unwrap();
    assert!(!text.contains("1234567"), "{text}");
    let edit = read(bytes.as_bytes()).unwrap().edit.unwrap();
    // Назву зі зірочками телефон повернув би як нову категорію чи людину.
    assert_eq!(edit.cats.len(), 10);
    assert_eq!(edit.cats[0].name, "Готівка");
    assert_eq!(edit.cats[1].subs, ["Оренда"]);
    assert_eq!(edit.tag_cats, ["Готівка"]);
    assert_eq!(edit.who, ["Марко", "Тарас"]);
    // Мітку телефон називає ключем, тож підпис лише ховаємо.
    assert_eq!(edit.tags[1].name, "x •••");
}

/// Примітку на кілька рядків телефон править і звіряє дослівно.
#[test]
fn a_note_in_several_lines_arrives_as_it_is() {
    let mut v = accepted_demo();
    set(&mut v, "/ops/4/memo", json!("Олі\nна день народження"));
    set(&mut v, "/ops/5/memo", json!("ж".repeat(301)));
    let got = prep(&v).unwrap();
    assert_eq!(got.ops[4].memo.as_deref(), Some("Олі\nна день народження"));
    assert!(!got.ops[4].memo_masked);
    assert!(got.ops[5].memo_masked);
}

#[test]
fn edit_and_new_marks_are_checked() {
    for (pointer, path, wrong) in [
        ("/subs/0/mark", "subs.0.mark", json!("Музика")),
        ("/finds/0/mark", "finds.0.mark", json!("")),
        ("/debts/0/key", "debts.0.key", json!("dm:1")),
        ("/debts_back/0/key", "debts_back.0.key", json!("0")),
        ("/debts/0/op", "debts.0.op", json!(21)),
    ] {
        let mut v = accepted_demo();
        set(&mut v, pointer, wrong.clone());
        let why = bad(&v);
        assert!(why.contains(path), "{path} {wrong}: {why}");
    }
    for (pointer, wrong) in [("/edit/bank", "on"), ("/ops/0/tag_key", "подарунок")] {
        let mut v = accepted_demo();
        set(&mut v, pointer, json!(wrong));
        bad(&v);
    }
    let mut v = accepted_demo();
    set(&mut v, "/debts/0/op", json!(20));
    prep(&v).unwrap();
    for list in ["/edit/cats", "/edit/who", "/edit/tag_cats", "/edit/tags"] {
        let mut v = accepted_demo();
        let one = v.pointer(list).unwrap()[0].clone();
        set(&mut v, list, Value::Array(vec![one; 501]));
        assert!(bad(&v).contains(&list[1..].replace('/', ".")), "{list}");
    }
}

#[test]
fn copy_from_a_mac_without_edits_still_opens() {
    let mut v = demo();
    key(&mut v, "", "edit", None);
    for list in ["subs", "finds", "subs_off"] {
        for r in v[list].as_array_mut().unwrap() {
            r.as_object_mut().unwrap().remove("mark");
        }
    }
    for list in ["debts", "debts_back"] {
        for d in v[list].as_array_mut().unwrap() {
            d.as_object_mut().unwrap().remove("key");
            d.as_object_mut().unwrap().remove("op");
        }
    }
    let got = read(v.to_string().as_bytes()).unwrap();
    assert!(got.edit.is_none());
    assert!(got.subs.iter().all(|r| r.mark.is_none()));
    assert!(got.debts.iter().all(|d| d.key.is_none() && d.op.is_none()));
}

/// Mac, що ще не вміє видаляти, поля не шле: телефон не пропонує того, чого той не зрозуміє.
#[test]
fn a_mac_that_cannot_delete_says_nothing() {
    let delete = |v: &Value| {
        let got = read(v.to_string().as_bytes()).unwrap();
        got.edit.unwrap().delete
    };
    let mut v = accepted_demo();
    assert!(delete(&v));
    v["edit"].as_object_mut().unwrap().remove("delete");
    assert!(!delete(&v));
}

#[test]
fn changed_profile_and_next_number_are_dropped() {
    let mut v = accepted_demo();
    set(&mut v, "/profiles/0", json!(format!("Банк {IBAN}")));
    set(&mut v, "/next_invoice", json!(IBAN));
    let got = prep(&v).unwrap();
    assert_eq!(got.profiles, ["Валютний"]);
    assert_eq!(got.next_invoice, None);
    assert_eq!(
        prep(&accepted_demo()).unwrap().next_invoice.as_deref(),
        Some("INV-2026-043")
    );
}

#[test]
fn estimate_numbers_from_date_now_pass() {
    let pointers = [
        "/projects/0/id",
        "/projects/0/rows/0/id",
        "/templates/0/rows/0/id",
        "/invoices/0/project",
        "/projects/0/rows/0/kind",
        "/work_types/0/key",
    ];
    // Так нумерує апка: `p`+Date.now(), рядки з лічильником.
    for good in [
        "p1797000000001",
        "r1797000000001",
        "r17970000000010",
        "r1797000000001999",
        "r1797000000001_7",
        "t1797000000001_999",
    ] {
        for pointer in pointers {
            let mut v = accepted_demo();
            set(&mut v, pointer, json!(good));
            prep(&v).unwrap_or_else(|e| panic!("{pointer} {good}: {e:?}"));
        }
    }
    // Картка, IBAN і все, що лише схоже на номер апки.
    for wrong in [
        "4441110000000000",
        "UA123456789012345678901234567",
        "p4441110000000",
        "P1797000000001",
        "r17970000000011234",
        "r1797000000001_",
        "r1797000000001_1234",
        "",
    ] {
        for pointer in pointers {
            let mut v = accepted_demo();
            set(&mut v, pointer, json!(wrong));
            let path = pointer[1..].replace('/', ".");
            assert!(bad(&v).contains(&path), "{pointer} {wrong}");
        }
    }
}

#[test]
fn work_type_keys() {
    for good in ["AI Fee", "Монтаж-2_б", &"ж".repeat(60)] {
        let mut v = accepted_demo();
        set(&mut v, "/projects/0/rows/0/kind", json!(good));
        prep(&v).unwrap();
    }
    for wrong in [
        &"ж".repeat(61),
        "a/b",
        "a\nb",
        "x4441110000000000",
        "4441 1100 0000 0000",
        "4441-1100-0000-0000",
    ] {
        let mut v = accepted_demo();
        set(&mut v, "/projects/0/rows/0/kind", json!(wrong));
        assert!(bad(&v).contains("projects.0.rows.0.kind"), "{wrong}");
    }
}

#[test]
fn estimate_values_are_checked() {
    for (pointer, wrong, path) in [
        (
            "/projects/0/mark",
            json!("9F2C4A7E1B3D5608"),
            "projects.0.mark",
        ),
        (
            "/projects/0/mark",
            json!("9f2c4a7e1b3d560"),
            "projects.0.mark",
        ),
        ("/projects/0/client_at", json!(3), "projects.0.client_at"),
        ("/projects/2/paid", json!("2026-02-30"), "projects.2.paid"),
        ("/work_types/0/slot", json!(0), "work_types.0.slot"),
        ("/work_types/0/slot", json!(9), "work_types.0.slot"),
    ] {
        let mut v = accepted_demo();
        set(&mut v, pointer, wrong.clone());
        assert!(bad(&v).contains(path), "{path} {wrong}");
    }
    for (from, to) in [
        ("\"net\": 2700", "\"net\": 1e999"),
        ("\"ind\": -150", "\"ind\": -1e999"),
    ] {
        let huge = DEMO.replacen(from, to, 1);
        assert_ne!(huge, DEMO);
        assert!(prepare(&huge, NOW, NONE).is_err(), "{to}");
    }
}

#[test]
fn estimate_counts_are_limited() {
    let of = |v: &Value, pointer: &str, n: usize| {
        let item = v.pointer(pointer).unwrap()[0].clone();
        Value::Array(vec![item; n])
    };
    for (pointer, max, path) in [
        ("/projects", 2_000, "projects"),
        ("/projects/0/rows", 500, "projects.0.rows"),
        ("/templates", 500, "templates"),
        ("/templates/0/rows", 500, "templates.0.rows"),
        ("/clients", 2_000, "clients"),
        ("/profiles", 100, "profiles"),
        ("/work_types", 500, "work_types"),
        ("/projects/0/open", 200, "projects.0.open"),
    ] {
        let mut v = accepted_demo();
        // Малий зразок: інакше дві тисячі проєктів не вмістилися б у знімок.
        set(
            &mut v,
            "/projects/0/rows",
            of(&demo(), "/projects/1/rows", 1),
        );
        if pointer == "/projects" {
            set(&mut v, "/projects/0/open", json!([]));
        }
        let many = of(&v, pointer, max);
        set(&mut v, pointer, many);
        prep(&v).unwrap_or_else(|e| panic!("{path}: {e:?}"));
        let over = of(&v, pointer, max + 1);
        set(&mut v, pointer, over);
        assert!(bad(&v).contains(path), "{path}");
    }
}

#[test]
fn the_largest_estimate_fits_with_the_largest_history() {
    let comment = "Довгий коментар про вигадану покупку № 12, ".repeat(8);
    let mut v = heavy(15_000, &comment);
    let mut row = v["projects"][0]["rows"][0].clone();
    // Найбільший, який телефон уміє зберегти: 100 рядків із межами `change.rs`.
    row["task"] = json!("ж".repeat(120));
    row["note"] = json!("ї".repeat(300));
    let rows: Vec<Value> = vec![row; 100];
    set(&mut v, "/projects/0/rows", Value::Array(rows));
    let bytes = prepare(
        &v.to_string(),
        NOW,
        Allow {
            change: true,
            ask: false,
        },
    )
    .unwrap();
    assert!(bytes.as_bytes().len() <= MAX_SNAPSHOT);
    let got = read(bytes.as_bytes()).unwrap();
    assert_eq!(got.ops.len(), 15_000);
    assert_eq!(got.projects[0].rows.len(), 100);
}

/// Тексти брокера й власника маскуються, а непослідовні дати й чужі місця
/// відхиляються: телефон ділить за ними графік.
#[test]
fn investments_are_masked_and_checked() {
    let mut v = accepted_demo();
    let texts = [
        "/positions/0/card/deals/0/note",
        "/positions/3/card/thesis",
        "/invest/bench",
        "/invest/by_sect/0/name",
        "/invest/by_ctry/0/name",
        "/invest/by_ccy/0/name",
        "/invest/watch/0/name",
        "/invest/plats/0/name",
        "/invest/warn/0",
        "/invest/watch/0/symbol",
        "/invest/by_pos/0/name",
        "/invest/plan/0/symbol",
        "/invest/divs/0/who/0/symbol",
        "/invest/div_next/0/symbol",
        "/invest/marks/0/buy/0",
    ];
    set(&mut v, "/invest/warn", json!([""]));
    for pointer in texts {
        set(&mut v, pointer, json!(format!("x {IBAN}")));
    }
    let months = v.pointer_mut("/invest/div_months").unwrap();
    let paid = months
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|m| m["sum"] != json!(0))
        .unwrap();
    paid["who"][0]["symbol"] = json!(format!("x {IBAN}"));
    let bytes = prepare(&v.to_string(), NOW, NONE).unwrap();
    let text = std::str::from_utf8(bytes.as_bytes()).unwrap();
    assert!(!text.contains("1234567"), "номер у знімку");
    assert_eq!(text.matches("x •••").count(), texts.len() + 1);

    for (pointer, path, wrong) in [
        ("/invest/nav/0/date", "invest.nav", json!("2027-01-01")),
        ("/invest/marks/0/at", "invest.marks", json!(100_000)),
        ("/invest/windows/0/from", "invest.windows", json!(100_000)),
        ("/invest/divs/0/months", "invest.divs", json!(500)),
        (
            "/invest/day/points/0/time",
            "invest.day.points",
            json!("24:00"),
        ),
        ("/invest/goal/ym", "invest.goal.ym", json!("2031-13")),
        ("/invest/watch/0/ccy", "invest.watch", json!("GBp")),
        ("/invest/cry_nav/0/date", "invest.cry_nav", json!("")),
        (
            "/positions/0/card/ccy",
            "positions.0.card.ccy",
            json!("євро"),
        ),
        (
            "/positions/0/card/deals/0/date",
            "positions.0.card.deals",
            json!(""),
        ),
        (
            "/positions/0/card/quote/closes",
            "positions.0.card.quote.dates",
            json!([1.5]),
        ),
        (
            "/positions/0/card/quote/marks/0/at",
            "positions.0.card.quote.marks",
            json!(100_000),
        ),
        (
            "/positions/0/card/quote/spans/0/from",
            "positions.0.card.quote.spans",
            json!(100_000),
        ),
    ] {
        let mut v = demo();
        set(&mut v, pointer, wrong.clone());
        assert!(bad(&v).contains(path), "{path} {wrong}");
    }
    for (parent, name) in [
        ("/invest", "goal"),
        ("/invest/windows/0", "twr"),
        ("/positions/0", "card"),
        ("/positions/0/card/quote", "pay"),
    ] {
        let mut v = demo();
        key(&mut v, parent, name, None);
        assert!(bad(&v).contains(name), "{name}");
    }
}

/// Стара копія на телефоні не має ні `invest`, ні карток позицій.
#[test]
fn copy_without_investments_still_opens() {
    let mut v = demo();
    v.as_object_mut().unwrap().remove("invest");
    for p in v["positions"].as_array_mut().unwrap() {
        p.as_object_mut().unwrap().remove("card");
    }
    let old = read(v.to_string().as_bytes()).unwrap();
    assert!(old.invest.is_none() && old.positions.iter().all(|p| p.card.is_none()));
    let none = {
        let mut v = demo();
        set(&mut v, "/invest", Value::Null);
        prep(&v).unwrap()
    };
    assert!(none.invest.is_none());
}

/// Рахунок IBKR — літера й сім цифр: загальне правило довгих чисел його не бачить. А
/// тикери, дати й кількості в тих самих текстах мають лишитися.
#[test]
fn broker_account_is_masked() {
    let mut v = accepted_demo();
    set(
        &mut v,
        "/invest/warn",
        json!([
            "IBKR (U0000000): у звіті немає секцій Trades, NAV",
            "IBKR (DU0000000): рядок від 2026-11-30, BRK2026, 150000 шт."
        ]),
    );
    set(
        &mut v,
        "/positions/0/card/deals/0/note",
        json!("переказ U0000000, комісія 1.25"),
    );
    let bytes = prepare(&v.to_string(), NOW, NONE).unwrap();
    let out: Value = serde_json::from_slice(bytes.as_bytes()).unwrap();
    assert_eq!(
        out["invest"]["warn"],
        json!([
            "IBKR (•••): у звіті немає секцій Trades, NAV",
            "IBKR (•••): рядок від 2026-11-30, BRK2026, 150000 шт."
        ])
    );
    assert_eq!(
        out["positions"][0]["card"]["deals"][0]["note"],
        json!("переказ •••, комісія 1.25")
    );
}

/// Копія від старішого Mac: боргам бракує `title`, а повернутих і податків немає.
#[test]
fn copy_without_taxes_still_opens() {
    let mut v = demo();
    for name in ["fop", "debts_back"] {
        v.as_object_mut().unwrap().remove(name);
    }
    for d in v["debts"].as_array_mut().unwrap() {
        for name in ["title", "person"] {
            d.as_object_mut().unwrap().remove(name);
        }
    }
    let old = read(v.to_string().as_bytes()).unwrap();
    assert!(old.fop.is_none() && old.debts_back.is_empty());
    assert_eq!(old.debts.len(), 4);
    assert!(old
        .debts
        .iter()
        .all(|d| d.title.is_none() && d.person.is_none()));
}

/// Телефон підписує квартали за номером і порядком.
#[test]
fn quarters_are_checked() {
    let quarter = |year: u16, q: u8| json!({"year": year, "q": q, "income": 1, "ep": 1, "vz": 0});
    for (wrong, path) in [
        (json!([quarter(2026, 5)]), "fop.quarters"),
        (json!([quarter(2026, 0)]), "fop.quarters"),
        (json!([quarter(2026, 2), quarter(2026, 1)]), "fop.quarters"),
        (json!([quarter(2026, 1), quarter(2026, 1)]), "fop.quarters"),
    ] {
        let mut v = demo();
        set(&mut v, "/fop/quarters", wrong);
        assert!(bad(&v).contains(path));
    }
    let mut v = demo();
    set(&mut v, "/fop/last_q", json!(5));
    assert!(bad(&v).contains("fop.last_q"));
    // Січень: Q4 минулого року й перший квартал цього.
    let mut v = demo();
    set(
        &mut v,
        "/fop/quarters",
        json!([quarter(2025, 4), quarter(2026, 1)]),
    );
    assert!(prep(&v).is_ok());
}

fn asking(v: &Value) -> Result<Snapshot, Error> {
    read(prepare(&v.to_string(), NOW, ASK)?.as_bytes())
}

#[test]
fn advisor_goes_only_with_permission() {
    for (allow, goes) in [(NONE, false), (ASK, true)] {
        let bytes = prepare(DEMO, NOW, allow).unwrap();
        let got = read(bytes.as_bytes()).unwrap();
        assert_eq!((got.can_ask, got.advisor.is_some()), (goes, goes));
        assert!(!got.can_change);
        let text = std::str::from_utf8(bytes.as_bytes()).unwrap();
        assert_eq!(text.contains("can_ask"), goes);
        assert_eq!(text.contains("Оплата оренди"), goes);
    }
    let got = asking(&demo()).unwrap().advisor.unwrap();
    assert_eq!(got.chats.len(), 2);
    assert_eq!(got.older, 0);
    assert_eq!(
        got.chats[1].msgs[1].text,
        "Минулого разу платили на картку •••."
    );
    // Переноси рядків таблиці лишаються.
    assert!(got.chats[0].msgs[1].text.contains("\n|---|---|\n"));
}

#[test]
fn can_ask_comes_only_from_rust() {
    let mut v = demo();
    key(&mut v, "", "can_ask", Some(json!(false)));
    asking(&v).unwrap();
    set(&mut v, "/can_ask", json!(true));
    assert!(bad(&v).contains("can_ask"));
}

#[test]
fn mac_must_send_advisor() {
    let mut v = demo();
    set(&mut v, "/advisor", json!(null));
    assert_eq!(asking(&v).unwrap().advisor, None);
    key(&mut v, "", "advisor", None);
    assert!(bad(&v).contains("advisor"));
    let mut v = demo();
    key(&mut v, "/advisor/chats/0", "live", None);
    assert!(bad(&v).contains("live"));
    for (at, field) in [
        ("/advisor", "by"),
        ("/advisor", "choices"),
        ("/advisor/chats/0", "by"),
        ("/advisor/chats/0", "model"),
    ] {
        let mut v = demo();
        key(&mut v, at, field, None);
        assert!(bad(&v).contains(field), "{at} {field}");
        // А копія, збережена до вибору моделі, відкривається.
        read(v.to_string().as_bytes()).unwrap();
    }
    // Стара копія без «Порадника» відкривається.
    let mut v = demo();
    key(&mut v, "", "advisor", None);
    let got = read(v.to_string().as_bytes()).unwrap();
    assert!(!got.can_ask && got.advisor.is_none());
}

#[test]
fn advisor_texts_are_masked() {
    let mut v = demo();
    let pointers = [
        "/advisor/who",
        "/advisor/limits/0/text",
        "/advisor/blocked",
        "/advisor/suggest/0/title",
        "/advisor/suggest/0/text",
        "/advisor/chats/0/title",
        "/advisor/chats/0/who",
        "/advisor/chats/0/msgs/0/text",
        "/advisor/chats/0/msgs/0/note",
        "/advisor/chats/0/msgs/0/error",
        "/advisor/chats/0/model",
        "/advisor/choices/0/name",
        "/advisor/choices/0/models/0/name",
        "/advisor/choices/0/models/0/about",
    ];
    for pointer in pointers {
        set(&mut v, pointer, json!(format!("x {IBAN}")));
    }
    let bytes = prepare(&v.to_string(), NOW, ASK).unwrap();
    let text = std::str::from_utf8(bytes.as_bytes()).unwrap();
    assert!(!text.contains("1234567"), "{text}");
    assert_eq!(text.matches("x •••").count(), pointers.len());
}

#[test]
fn advisor_messages_keep_length_and_lose_control_characters() {
    let mut v = demo();
    let long = "слово ".repeat(2_000);
    set(&mut v, "/advisor/chats/0/msgs/1/text", json!(long));
    set(&mut v, "/advisor/suggest/0/text", json!(long));
    set(
        &mut v,
        "/advisor/chats/0/msgs/0/text",
        json!("а\tб\r\nв\u{0}г"),
    );
    let got = asking(&v).unwrap().advisor.unwrap();
    assert_eq!(got.chats[0].msgs[1].text, long);
    assert_eq!(got.suggest[0].text, long);
    assert_eq!(got.chats[0].msgs[0].text, "а б \nв г");
}

// На Mac назву обрізано на 48-му знаку: половину номера маска вже не впізнала б.
#[test]
fn a_title_is_cut_only_after_masking() {
    let mut v = demo();
    let ask = "Чи прийшов учора платіж на картку мою 4111 1111 1111 1112 від клієнта?";
    set(&mut v, "/advisor/chats/0/title", json!(ask));
    set(&mut v, "/advisor/chats/1/title", json!("Перше\nдруге 🙂"));
    let chats = asking(&v).unwrap().advisor.unwrap().chats;
    assert_eq!(
        chats[0].title,
        "Чи прийшов учора платіж на картку мою ••• від к…"
    );
    assert_eq!(chats[1].title, "Перше друге 🙂");
}

#[test]
fn an_unfinished_answer_keeps_its_tail_on_mac() {
    for tail in ["картку 4111 1111 11", "рахунок UA12 3456 78", "**4111 11"] {
        let mut v = demo();
        let text = format!("Гроші пішли на {tail}");
        set(&mut v, "/advisor/chats/0/msgs/1/text", json!(text));
        set(&mut v, "/advisor/chats/0/msgs/1/part", json!(true));
        let chats = asking(&v).unwrap().advisor.unwrap().chats;
        let got = &chats[0].msgs[1];
        assert!(got.text.starts_with("Гроші пішли на"), "{}", got.text);
        assert!(
            !got.text.contains(|c: char| c.is_ascii_digit()),
            "{}",
            got.text
        );
        assert!(got.part);
    }
    // Дописана закінчується числом і лишається цілою.
    let mut v = demo();
    set(
        &mut v,
        "/advisor/chats/0/msgs/1/text",
        json!("Разом 41 996"),
    );
    let chats = asking(&v).unwrap().advisor.unwrap().chats;
    assert_eq!(chats[0].msgs[1].text, "Разом 41 996");
    // Без позначки Mac не знав би, що відповідь ще росте.
    key(&mut v, "/advisor/chats/0/msgs/1", "part", None);
    assert!(bad(&v).contains("part"));
}

#[test]
fn oldest_chats_over_a_megabyte_stay_on_mac() {
    let mut v = demo();
    let chat = v["advisor"]["chats"][0].clone();
    let chats: Vec<Value> = (0..5)
        .map(|i| {
            let mut c = chat.clone();
            c["id"] = json!(format!("c{i}"));
            c["msgs"][1]["text"] = json!("a ".repeat(200 * 1024));
            c
        })
        .collect();
    set(&mut v, "/advisor/chats", json!(chats));
    set(&mut v, "/advisor/older", json!(7));
    let got = asking(&v).unwrap().advisor.unwrap();
    // 400 КБ на розмову: у мегабайт влазять дві найновіші.
    let ids: Vec<&str> = got.chats.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["c0", "c1"]);
    assert_eq!(got.older, 10);
}

// Розмови є й на Mac, а подробиці операцій телефон показує щодня.
#[test]
fn chats_give_way_before_the_details_of_operations() {
    let asked = Allow {
        change: false,
        ask: true,
    };
    let comment = "Довгий коментар про вигадану покупку № 12, ".repeat(2);
    let sized = |n: usize, chats: Value| {
        let mut v = heavy(n, &comment);
        set(&mut v, "/advisor/chats", chats);
        let bytes = prepare(&v.to_string(), NOW, asked).unwrap();
        let bytes = bytes.as_bytes();
        (bytes.len(), read(bytes).unwrap())
    };
    // Стільки операцій, щоб для розмов лишилося трохи більш як 400 КБ.
    let (empty, _) = sized(1_000, json!([]));
    let (some, _) = sized(2_000, json!([]));
    let n = 1_000 + (MAX_SNAPSHOT - 400_000 - empty) / ((some - empty) / 1_000 + 1);

    let mut chat = demo()["advisor"]["chats"][0].clone();
    let chats: Vec<Value> = (0..3)
        .map(|i| {
            chat["id"] = json!(format!("c{i}"));
            chat["msgs"][1]["text"] = json!("a ".repeat(150_000));
            chat.clone()
        })
        .collect();
    let (len, got) = sized(n, json!(chats));
    assert!(len <= MAX_SNAPSHOT, "{len}");
    assert_eq!((got.detail_from, got.ops.len()), (None, n));
    let advisor = got.advisor.unwrap();
    let ids: Vec<&str> = advisor.chats.iter().map(|c| c.id.as_str()).collect();
    assert_eq!((ids, advisor.older), (vec!["c0"], 2));
}

#[test]
fn advisor_values_are_checked() {
    for (pointer, value) in [
        ("/advisor/chats/0/id", json!("")),
        ("/advisor/chats/0/id", json!("a b")),
        ("/advisor/chats/0/id", json!("a".repeat(65))),
        ("/advisor/chats/0/live", json!("0123")),
        ("/advisor/chats/0/live", json!("A".repeat(32))),
        ("/advisor/chats/0/at", json!(1_797_923_640_000_i64)),
        ("/advisor/chats/0/at", json!(0)),
        ("/advisor/limits/0/until", json!(1_797_923_640_000_i64)),
        ("/advisor/limits/0/until", json!(-1)),
        ("/advisor/by", json!("")),
        ("/advisor/by", json!("Claude Code")),
        ("/advisor/chats/0/by", json!("c c")),
        ("/advisor/choices/0/by", json!("")),
        ("/advisor/choices/0/model", json!("")),
        ("/advisor/choices/0/effort", json!("--high")),
        ("/advisor/choices/0/models/0/id", json!("a\nb")),
        ("/advisor/choices/0/models/0/id", json!("a".repeat(201))),
        ("/advisor/choices/0/models/0/efforts/0", json!("")),
    ] {
        let mut v = demo();
        set(&mut v, pointer, value.clone());
        let why = match asking(&v) {
            Err(Error::BadSnapshot(why)) => why,
            other => panic!("{pointer} {value}: {other:?}"),
        };
        assert!(why.contains("advisor."), "{why}");
        // Без дозволу хибне в «Пораднику» не лишає телефон без даних.
        prep(&v).unwrap();
    }
    let mut v = demo();
    set(&mut v, "/advisor/chats/0/live", json!("0f".repeat(16)));
    asking(&v).unwrap();
}

#[test]
fn advisor_model_goes_whole_or_not_at_all() {
    // Замаскований `id` Mac не впізнав би: краще без такої моделі.
    let mut v = demo();
    set(&mut v, "/advisor/choices/0/models/1/id", json!(CARD));
    set(&mut v, "/advisor/choices/0/model", json!(CARD));
    let choice = asking(&v).unwrap().advisor.unwrap().choices.remove(0);
    let ids: Vec<&str> = choice.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!((ids, &*choice.model), (vec!["default", "haiku"], ""));
    // Звичайні назви лишаються як є.
    let mut v = demo();
    for (i, id) in [
        "claude-haiku-4-5-20251001",
        "sonnet[1m]",
        "qwen/qwen3-30b@4bit",
    ]
    .iter()
    .enumerate()
    {
        set(
            &mut v,
            &format!("/advisor/choices/0/models/{i}/id"),
            json!(id),
        );
        set(&mut v, "/advisor/choices/0/model", json!(id));
        let choice = asking(&v).unwrap().advisor.unwrap().choices.remove(0);
        assert_eq!((&*choice.model, &*choice.models[i].id), (*id, *id));
    }
}

#[test]
fn advisor_debug_says_nothing() {
    let advisor = asking(&demo()).unwrap().advisor.unwrap();
    let chat = &advisor.chats[0];
    let all = format!(
        "{advisor:?} {:?} {:?} {chat:?} {:?} {:?} {:?}",
        advisor.limits[0],
        advisor.suggest[0],
        chat.msgs[0],
        advisor.choices[0],
        advisor.choices[0].models[0]
    );
    assert_eq!(all, "Advisor Limit Suggest Chat Said Choice Model");
}
