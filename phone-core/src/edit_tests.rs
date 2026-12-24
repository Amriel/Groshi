//! Межі команд для підписок, операцій, боргів і готівки.

use crate::snapshot::Every;
use crate::{
    CashAdd, Ccy, Change, DebtAdd, DebtBack, FindAnswer, OpCategory, OpNote, OpRefund, OpTag,
    Order, Price, Refusal, SubscriptionDraft, Tag, MAX_MEMO, MAX_WHO,
};

const MARK: &str = "0123456789abcdef";
const DAY: &str = "2026-02-03";

pub(crate) fn new_sub() -> SubscriptionDraft {
    SubscriptionDraft {
        key: None,
        mark: None,
        name: Some("Музика".into()),
        price: Some(Price {
            amount: 7.99,
            ccy: "USD".into(),
        }),
        period: Some(Every::Month),
        next: Some(DAY.into()),
        cat: Some("Підписки".into()),
        note: None,
    }
}

fn old_sub() -> SubscriptionDraft {
    SubscriptionDraft {
        key: Some(MARK.into()),
        mark: Some(MARK.into()),
        name: Some("Музика".into()),
        price: None,
        period: None,
        next: None,
        cat: None,
        note: None,
    }
}

pub(crate) fn category() -> OpCategory {
    OpCategory {
        op: "Zx_1-2".into(),
        cat: "Кафе".into(),
        sub: Some("Ресторани".into()),
        like: Some("Пекарня".into()),
    }
}

pub(crate) fn note() -> OpNote {
    OpNote {
        op: "a1".into(),
        was: Some(String::new()),
        note: "на двох\nповерне в пʼятницю".into(),
    }
}

pub(crate) fn tag() -> OpTag {
    OpTag {
        op: "a1".into(),
        tag: Some(Tag::Debt),
        who: Some("Оля".into()),
    }
}

pub(crate) fn refund() -> OpRefund {
    OpRefund {
        op: "a1".into(),
        refund: true,
        of: Some("a2".into()),
    }
}

pub(crate) fn debt() -> DebtAdd {
    DebtAdd {
        who: "Оля".into(),
        amount: 500.0,
        date: DAY.into(),
        note: Some("за квитки".into()),
    }
}

pub(crate) fn cash() -> CashAdd {
    CashAdd {
        income: false,
        name: "Ринок".into(),
        amount: 120.5,
        ccy: Ccy::Uah,
        date: DAY.into(),
        cat: "Продукти".into(),
        sub: None,
    }
}

fn verdict(change: Change) -> Option<String> {
    match (Order {
        id: [7; 16],
        change,
    })
    .check()
    {
        Ok(()) => None,
        Err(Refusal::Invalid(field)) => Some(field),
        Err(other) => panic!("{other:?}"),
    }
}

fn some(field: &str) -> Option<String> {
    Some(field.into())
}

fn sub(from: SubscriptionDraft, edit: impl FnOnce(&mut SubscriptionDraft)) -> Option<String> {
    let mut d = from;
    edit(&mut d);
    verdict(Change::SubscriptionSave(d))
}

const BAD_SUMS: [f64; 6] = [
    0.0,
    -1.0,
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
    1_000_000_000.01,
];

#[test]
fn a_new_subscription_needs_everything_but_the_note() {
    assert_eq!(sub(new_sub(), |_| ()), None);
    assert_eq!(sub(new_sub(), |d| d.note = Some("родинна".into())), None);
    for (field, drop) in [
        ("name", (|d| d.name = None) as fn(&mut SubscriptionDraft)),
        ("price", |d| d.price = None),
        ("period", |d| d.period = None),
        ("next", |d| d.next = None),
        ("cat", |d| d.cat = None),
    ] {
        assert_eq!(sub(new_sub(), drop), some(field));
    }
    assert_eq!(sub(new_sub(), |d| d.mark = Some(MARK.into())), some("mark"));
}

#[test]
fn an_edit_names_what_it_was_made_from_and_what_it_changes() {
    assert_eq!(sub(old_sub(), |_| ()), None);
    assert_eq!(sub(old_sub(), |d| d.mark = None), some("mark"));
    assert_eq!(sub(old_sub(), |d| d.mark = Some("0".into())), some("mark"));
    assert_eq!(sub(old_sub(), |d| d.key = Some("0".into())), some("key"));
    assert_eq!(sub(old_sub(), |d| d.name = None), some("name"));
    // Порожня примітка — «стерти», а порожньої назви не буває.
    assert_eq!(
        sub(old_sub(), |d| (d.name, d.note) =
            (None, Some(String::new()))),
        None
    );
    assert_eq!(
        sub(old_sub(), |d| d.name = Some(String::new())),
        some("name")
    );
    assert_eq!(sub(old_sub(), |d| d.cat = Some("  ".into())), some("cat"));
    assert_eq!(
        sub(old_sub(), |d| d.note = Some("ж".repeat(301))),
        some("note")
    );
    assert_eq!(
        sub(old_sub(), |d| d.next = Some("2026-02-30".into())),
        some("next")
    );
}

#[test]
fn a_price_is_positive_and_in_a_real_currency() {
    let price = |amount, ccy: &str| {
        let ccy = ccy.to_string();
        sub(old_sub(), |d| d.price = Some(Price { amount, ccy }))
    };
    assert_eq!(price(0.01, "GBP"), None);
    assert_eq!(price(1_000_000_000.0, "UAH"), None);
    for bad in BAD_SUMS {
        assert_eq!(price(bad, "UAH"), some("price"), "{bad}");
    }
    for bad in ["", "usd", "₴", "USDT"] {
        assert_eq!(price(1.0, bad), some("ccy"), "{bad}");
    }
}

#[test]
fn operations_are_named_by_ids_the_snapshot_allows() {
    for bad in ["", "a b", "номер", "a\n", &"a".repeat(65)] {
        let op = bad.to_string();
        let all = [
            Change::OpCategory(OpCategory {
                op: op.clone(),
                ..category()
            }),
            Change::OpNote(OpNote {
                op: op.clone(),
                ..note()
            }),
            Change::OpTag(OpTag {
                op: op.clone(),
                ..tag()
            }),
            Change::OpRefund(OpRefund {
                op: op.clone(),
                ..refund()
            }),
            Change::OpDelete { op: op.clone() },
        ];
        for change in all {
            assert_eq!(verdict(change), some("op"), "{bad:?}");
        }
        let of = Change::OpRefund(OpRefund {
            of: Some(op),
            ..refund()
        });
        assert_eq!(verdict(of), some("of"), "{bad:?}");
    }
}

#[test]
fn category_rules() {
    let cat = |edit: fn(&mut OpCategory)| {
        let mut c = category();
        edit(&mut c);
        verdict(Change::OpCategory(c))
    };
    assert_eq!(cat(|_| ()), None);
    assert_eq!(cat(|c| (c.sub, c.like) = (None, None)), None);
    assert_eq!(cat(|c| c.cat = String::new()), some("cat"));
    assert_eq!(cat(|c| c.sub = Some(String::new())), some("sub"));
    // Коротка частина назви зачепила б пів журналу.
    assert_eq!(cat(|c| c.like = Some("ат".into())), some("like"));
    assert_eq!(cat(|c| c.like = Some("атб".into())), None);
    assert_eq!(cat(|c| c.like = Some("ж".repeat(121))), some("like"));
    // Цифра за цифрою так вгадали б номер, який сховала маска.
    assert_eq!(cat(|c| c.like = Some("АЗС 1234".into())), None);
    assert_eq!(cat(|c| c.like = Some("АЗС 12345".into())), some("like"));
    assert_eq!(cat(|c| c.like = Some("4441".into())), some("like"));
    assert_eq!(cat(|c| c.like = Some("UA12".into())), some("like"));
}

#[test]
fn note_rules() {
    let n = |was: Option<&str>, text: &str| {
        verdict(Change::OpNote(OpNote {
            was: was.map(String::from),
            note: text.into(),
            ..note()
        }))
    };
    assert_eq!(n(Some(""), "один\nдва"), None);
    assert_eq!(n(Some("було"), ""), None);
    assert_eq!(n(None, "нова"), None);
    assert_eq!(n(None, ""), None);
    assert_eq!(n(Some("та сама"), "та сама"), some("note"));
    assert_eq!(n(Some(""), &"ж".repeat(MAX_MEMO)), None);
    assert_eq!(n(Some(""), &"ж".repeat(MAX_MEMO + 1)), some("note"));
    assert_eq!(n(Some(&"ж".repeat(MAX_MEMO + 1)), "нова"), some("was"));
    for bad in [" край", "край\n", "а\u{0}б", "а\tб", "а\u{202e}б"] {
        assert_eq!(n(Some(""), bad), some("note"), "{bad:?}");
    }
}

#[test]
fn only_a_debt_has_a_person() {
    let t = |tag, who: Option<&str>| {
        verdict(Change::OpTag(OpTag {
            op: "a1".into(),
            tag,
            who: who.map(String::from),
        }))
    };
    assert_eq!(t(Some(Tag::Debt), Some("Оля")), None);
    // Імʼя можна стерти: на Mac борг буває й без нього.
    assert_eq!(t(Some(Tag::Debt), Some("")), None);
    assert_eq!(t(Some(Tag::Debt), None), None);
    assert_eq!(t(Some(Tag::Gift), None), None);
    assert_eq!(t(None, None), None);
    assert_eq!(t(Some(Tag::Gift), Some("Оля")), some("who"));
    assert_eq!(t(None, Some("Оля")), some("who"));
    let long = "ж".repeat(MAX_WHO + 1);
    assert_eq!(t(Some(Tag::Debt), Some(&long)), some("who"));
}

#[test]
fn a_refund_points_to_another_operation() {
    let r = |refund, of: Option<&str>| {
        verdict(Change::OpRefund(OpRefund {
            op: "a1".into(),
            refund,
            of: of.map(String::from),
        }))
    };
    assert_eq!(r(true, Some("a2")), None);
    assert_eq!(r(true, None), None);
    assert_eq!(r(false, None), None);
    assert_eq!(r(false, Some("a2")), some("of"));
    assert_eq!(r(true, Some("a1")), some("of"));
}

#[test]
fn debt_and_cash_rules() {
    let d = |edit: fn(&mut DebtAdd)| {
        let mut x = debt();
        edit(&mut x);
        verdict(Change::DebtAdd(x))
    };
    assert_eq!(d(|_| ()), None);
    assert_eq!(d(|x| x.note = None), None);
    assert_eq!(d(|x| x.who = String::new()), some("who"));
    assert_eq!(d(|x| x.who = "ж".repeat(MAX_WHO + 1)), some("who"));
    assert_eq!(d(|x| x.date = "2026-13-01".into()), some("date"));
    assert_eq!(d(|x| x.note = Some(String::new())), some("note"));

    let c = |edit: fn(&mut CashAdd)| {
        let mut x = cash();
        edit(&mut x);
        verdict(Change::CashAdd(x))
    };
    assert_eq!(c(|_| ()), None);
    assert_eq!(c(|x| x.name = String::new()), some("name"));
    assert_eq!(c(|x| x.date = String::new()), some("date"));
    assert_eq!(c(|x| x.cat = String::new()), some("cat"));
    assert_eq!(c(|x| x.sub = Some(" ".into())), some("sub"));

    for bad in BAD_SUMS {
        let mut x = debt();
        x.amount = bad;
        assert_eq!(verdict(Change::DebtAdd(x)), some("amount"), "{bad}");
        let mut x = cash();
        x.amount = bad;
        assert_eq!(verdict(Change::CashAdd(x)), some("amount"), "{bad}");
    }
    for key in ["", "0123456789ABCDEF"] {
        let key = key.to_string();
        let back = Change::DebtBack(DebtBack {
            key: key.clone(),
            back: true,
        });
        let find = Change::SubscriptionFind(FindAnswer { key, mine: false });
        assert_eq!((verdict(back), verdict(find)), (some("key"), some("key")));
    }
}

#[test]
fn names_on_the_wire() {
    let json = |c: &Change| serde_json::to_string(c).unwrap();
    assert_eq!(json(&Change::BankSync {}), r#"{"bank_sync":{}}"#);
    assert_eq!(
        json(&Change::OpTag(tag())),
        r#"{"op_tag":{"op":"a1","tag":"debt","who":"Оля"}}"#
    );
    assert!(json(&Change::SubscriptionSave(new_sub()))
        .contains(r#""price":{"amount":7.99,"ccy":"USD"},"period":"month""#));
}

#[test]
fn debug_says_nothing() {
    let all = [
        Change::SubscriptionSave(new_sub()),
        Change::OpCategory(category()),
        Change::OpNote(note()),
        Change::OpTag(tag()),
        Change::DebtAdd(debt()),
        Change::CashAdd(cash()),
    ];
    for change in all {
        let text = format!("{change:?}");
        for secret in ["Музика", "Пекарня", "двох", "Оля", "квитки", "Ринок", "120"]
        {
            assert!(!text.contains(secret), "{text}");
        }
    }
}
