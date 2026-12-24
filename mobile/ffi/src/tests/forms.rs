//! Форми, дії одним дотиком і фальшивий Mac для них.

use phone_core::{
    Bank, Ccy, Change, Every, OpKind, Outcome, Receipt, Refusal, Snapshot, SubscriptionDraft, Tag,
};

use super::drafts::{drafts, ledger, restarted, snap, NOW};
use super::*;
use crate::draft::entry::{codes_are_distinct, match_guess};
use crate::draft::outbox::{Reply, Request, Sent};
use crate::draft::{DraftError, Drafts, Outgoing, UndoPlace};
use crate::ledger::demo::make;
use crate::{FormFieldId as F, FormInput, FormKind, FormView, OpTagKind};

/// Ключі підписок і боргів демо-знімка.
const INTERNET: &str = "a1c4e907a1c4e907";
const MUSIC: &str = "d40b6c72d40b6c72";
const EUR_SUB: &str = "e5f81a39e5f81a39";
const FIND: &str = "18fa4d6018fa4d60";
const OLYA: &str = "d1d1d1d1d1d1d1d1";
const OLYA_BACK: &str = "d5d5d5d5d5d5d5d5";

fn mac() -> Arc<Ledger> {
    ledger(snap())
}

fn sub_of(key: &str) -> FormKind {
    FormKind::Subscription { key: key.into() }
}

fn category(op: &str) -> FormKind {
    FormKind::OpCategory { op: op.into() }
}

fn memo(op: &str) -> FormKind {
    FormKind::OpNote { op: op.into() }
}

fn debtor(op: &str) -> FormKind {
    FormKind::OpDebt { op: op.into() }
}

fn view(d: &Drafts, l: &Arc<Ledger>, kind: &FormKind) -> FormView {
    d.form(l.clone(), kind.clone(), NOW).unwrap()
}

fn set(d: &Drafts, l: &Arc<Ledger>, kind: &FormKind, id: F, value: &str) -> FormView {
    d.set_form(l.clone(), kind.clone(), id, value.into(), NOW)
        .unwrap()
}

fn field(v: &FormView, id: F) -> &crate::FormField {
    v.fields.iter().find(|f| f.id == id).unwrap()
}

fn shown(v: &FormView, id: F) -> &str {
    &field(v, id).field.text
}

fn error(v: &FormView, id: F) -> Option<&str> {
    field(v, id).field.error.as_deref()
}

fn hint(v: &FormView) -> &str {
    v.hint.as_ref().map_or("", |h| h.text.as_str())
}

fn options(v: &FormView, id: F) -> Vec<(String, bool)> {
    match &field(v, id).input {
        FormInput::Suggest { options }
        | FormInput::Choice { options }
        | FormInput::Segments { options } => {
            options.iter().map(|o| (o.name.clone(), o.on)).collect()
        }
        _ => panic!("не вибір"),
    }
}

fn prepare(d: &Drafts, l: &Arc<Ledger>, kind: &FormKind) -> Outgoing {
    d.prepare_form(l.clone(), kind.clone(), NOW).unwrap()
}

fn command(d: &Drafts, l: &Arc<Ledger>, kind: &FormKind) -> Change {
    let out = prepare(d, l, kind);
    assert_eq!(out.request.order.check(), Ok(()));
    // Щоб наступна команда того самого місця не повторювала цю.
    d.state().pending.clear();
    out.request.order.change.clone()
}

fn answer(d: &Drafts, request: &Request, outcome: Outcome) -> Sent {
    d.state().finish(request, Reply::Mac(outcome))
}

fn done() -> Outcome {
    Outcome::Done {
        receipt: Receipt::default(),
        doc: None,
    }
}

fn why<T>(r: Result<T, DraftError>) -> String {
    match r.err() {
        Some(DraftError::Refused { why }) => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn codes_of_fields_cover_the_list() {
    assert!(codes_are_distinct());
}

#[test]
fn a_new_subscription_says_what_is_missing_and_sends_everything() {
    let (d, l, kind) = (drafts(), mac(), FormKind::NewSubscription);
    let v = view(&d, &l, &kind);
    assert_eq!(
        (v.title.as_str(), v.send.as_str()),
        ("Нова підписка", "Додати")
    );
    assert!(!v.ready && !v.typed);
    assert_eq!(hint(&v), "Впишіть назву");
    assert!(v.fields.iter().all(|f| f.field.error.is_none()));
    assert_eq!(shown(&v, F::Category), "Підписки");
    assert_eq!(shown(&v, F::Currency), "UAH");
    let period = options(&v, F::Period);
    assert!(period.contains(&("щомісяця".into(), true)));
    assert!(matches!(
        field(&v, F::Day).input,
        FormInput::Day {
            iso: None,
            coming: true
        }
    ));

    set(&d, &l, &kind, F::Name, "  Газета ");
    let v = set(&d, &l, &kind, F::Amount, "-5");
    assert_eq!(error(&v, F::Amount), Some("Не може бути відʼємним"));
    for (typed, said) in [("abc", "Не число"), ("0", "Має бути більше нуля")]
    {
        let v = set(&d, &l, &kind, F::Amount, typed);
        assert_eq!(error(&v, F::Amount), Some(said));
        assert!(!v.ready);
    }
    let v = set(&d, &l, &kind, F::Amount, "1 234,56");
    assert_eq!(hint(&v), "Виберіть дату наступного списання");
    let v = set(&d, &l, &kind, F::Day, "2026-12-21");
    assert_eq!(error(&v, F::Day), Some("Ця дата вже минула"));
    let v = set(&d, &l, &kind, F::Day, "2027-01-05");
    assert_eq!(shown(&v, F::Day), "05.01.2027");
    assert!(v.ready && v.typed, "{}", hint(&v));
    let v = set(&d, &l, &kind, F::Currency, "USD");
    assert!(matches!(&field(&v, F::Amount).input, FormInput::Money { unit } if unit == "$"));
    // Невідомий варіант вибору не приймається.
    let v = set(&d, &l, &kind, F::Currency, "XXX");
    assert_eq!(shown(&v, F::Currency), "USD");

    let Change::SubscriptionSave(s) = command(&d, &l, &kind) else {
        panic!()
    };
    assert_eq!(
        (s.key, s.mark, s.name.as_deref()),
        (None, None, Some("Газета"))
    );
    let price = s.price.unwrap();
    assert_eq!((price.amount, price.ccy.as_str()), (1234.56, "USD"));
    assert_eq!(s.period, Some(Every::Month));
    assert_eq!(s.next.as_deref(), Some("2027-01-05"));
    assert_eq!((s.cat.as_deref(), s.note), (Some("Підписки"), None));
}

#[test]
fn editing_a_subscription_sends_only_what_changed() {
    let (d, l, kind) = (drafts(), mac(), sub_of(EUR_SUB));
    let v = view(&d, &l, &kind);
    assert_eq!(
        (shown(&v, F::Amount), shown(&v, F::Currency)),
        ("6,8", "EUR")
    );
    assert!(!v.ready && !v.typed);
    assert_eq!(hint(&v), "Змін поки немає");
    assert!(why(d.prepare_form(l.clone(), kind.clone(), NOW)).contains("Змін"));
    // Те саме число іншим записом — не зміна.
    let v = set(&d, &l, &kind, F::Amount, "6,80");
    assert!(!v.ready);
    // Змінили лише суму — ціна йде цілою.
    set(&d, &l, &kind, F::Amount, "7");
    let mark = l.snap.subs.iter().find(|r| r.key == EUR_SUB).unwrap();
    let Change::SubscriptionSave(s) = command(&d, &l, &kind) else {
        panic!()
    };
    assert_eq!((s.key.as_deref(), &s.mark), (Some(EUR_SUB), &mark.mark));
    let price = s.price.unwrap();
    assert_eq!((price.amount, price.ccy.as_str()), (7.0, "EUR"));
    assert!(s.name.is_none() && s.period.is_none() && s.next.is_none());
    assert!(s.cat.is_none() && s.note.is_none());

    // Повернення назад — знову без змін; лише валюта — ціна цілою.
    let d = drafts();
    set(&d, &l, &kind, F::Amount, "7");
    let v = set(&d, &l, &kind, F::Amount, "6,8");
    assert!(!v.typed && d.sealed().unwrap().is_empty());
    set(&d, &l, &kind, F::Currency, "USD");
    set(&d, &l, &kind, F::Period, "year");
    let v = set(&d, &l, &kind, F::Name, "");
    assert_eq!(error(&v, F::Name), Some("Заповніть поле"));
    set(&d, &l, &kind, F::Name, "Нова назва");
    let Change::SubscriptionSave(s) = command(&d, &l, &kind) else {
        panic!()
    };
    let price = s.price.unwrap();
    assert_eq!((price.amount, price.ccy.as_str()), (6.8, "USD"));
    assert_eq!(
        (s.period, s.name.as_deref()),
        (Some(Every::Year), Some("Нова назва"))
    );
}

#[test]
fn a_masked_field_of_a_subscription_stays_locked() {
    let mut s = snap();
    let sub = s.subs.iter_mut().find(|r| r.key == INTERNET).unwrap();
    sub.name = "Код ••••".into();
    sub.masked = vec!["name".into()];
    let (d, l, kind) = (drafts(), ledger(s), sub_of(INTERNET));
    let v = set(&d, &l, &kind, F::Name, "інше");
    assert!(field(&v, F::Name).field.locked);
    assert_eq!(shown(&v, F::Name), "Код ••••");
    set(&d, &l, &kind, F::Note, "для дому");
    let Change::SubscriptionSave(SubscriptionDraft { name, note, .. }) = command(&d, &l, &kind)
    else {
        panic!()
    };
    assert_eq!((name, note.as_deref()), (None, Some("для дому")));
}

#[test]
fn a_category_form_suggests_and_applies_to_similar() {
    let (d, l) = (drafts(), mac());
    // «Супермаркет «Лан»» трапляється кілька разів.
    let kind = category("d03");
    let v = view(&d, &l, &kind);
    assert_eq!(shown(&v, F::Category), "Продукти");
    // Підкатегорія, що повторює категорію, — порожнє поле.
    assert_eq!(shown(&v, F::Subcategory), "");
    assert!(!v.ready);
    assert!(v.fields.iter().all(|f| f.id != F::Like));
    let sub = v.sub.as_ref().unwrap();
    assert!(sub.text.starts_with("Супермаркет «Лан» · "));
    assert!(sub.hidden.contains("••••") && !sub.hidden.contains("842"));

    // Нова категорія спорожнює підкатегорію.
    let v = set(&d, &l, &kind, F::Category, "Кафе");
    assert_eq!(shown(&v, F::Subcategory), "");
    assert_eq!(options(&v, F::Subcategory).len(), 2);
    let v = set(&d, &l, &kind, F::Subcategory, "Ресто");
    assert_eq!(options(&v, F::Subcategory)[0].0, "Ресторани");
    let v = set(&d, &l, &kind, F::Category, "Дохід");
    assert_eq!(shown(&v, F::Subcategory), "");
    let v = set(&d, &l, &kind, F::Scope, "like");
    assert_eq!(shown(&v, F::Like), "Супермаркет «Лан»");
    assert!(hint(&v).contains("3 операції"), "{}", hint(&v));
    let v = set(&d, &l, &kind, F::Like, "ла");
    assert_eq!(error(&v, F::Like), Some("Щонайменше 3 знаки"));
    let v = set(&d, &l, &kind, F::Like, "Метро");
    assert_eq!(
        error(&v, F::Like),
        Some("Ця операція під умову не підпадає")
    );
    assert!(!v.ready);
    set(&d, &l, &kind, F::Like, "«лан»");
    let Change::OpCategory(c) = command(&d, &l, &kind) else {
        panic!()
    };
    assert_eq!(
        (c.op.as_str(), c.cat.as_str(), c.sub, c.like.as_deref()),
        ("d03", "Дохід", None, Some("«лан»"))
    );
    // Назад на «Лише ця»: умова в команду не йде.
    let d = drafts();
    set(&d, &l, &kind, F::Scope, "like");
    set(&d, &l, &kind, F::Category, "Кафе");
    set(&d, &l, &kind, F::Scope, "one");
    let Change::OpCategory(c) = command(&d, &l, &kind) else {
        panic!()
    };
    assert_eq!(c.like, None);
}

/// Живий прогін 24.12.2026: Mac шукає в справжній назві, де знака маски немає.
#[test]
fn a_masked_name_cannot_become_a_rule() {
    let mut s = snap();
    for op in s.ops.iter_mut().take(2) {
        op.title = "Оплата •6789".into();
    }
    let (d, l, kind) = (drafts(), ledger(s), category("d01"));
    set(&d, &l, &kind, F::Category, "Кафе");
    let v = set(&d, &l, &kind, F::Scope, "like");
    assert_eq!(shown(&v, F::Like), "Оплата");
    assert!(v.ready);
    let v = set(&d, &l, &kind, F::Like, "Оплата •6789");
    assert!(error(&v, F::Like).is_some_and(|e| e.starts_with("Без «•»")));
    assert!(!v.ready);
}

#[test]
fn a_masked_category_is_an_empty_field() {
    let mut s = snap();
    s.ops[0].cat = "Схована ••••".into();
    s.ops[0].sub = None;
    let (d, l) = (drafts(), ledger(s));
    let v = view(&d, &l, &category("d01"));
    assert_eq!(shown(&v, F::Category), "");
    assert_eq!(hint(&v), "Виберіть категорію");
    assert!(!v.ready);
}

#[test]
fn guess_follows_the_mac() {
    let titles: Vec<String> = [
        "CLOUDRUN* A1B2",
        "CLOUDRUN* X7Y8",
        "CLOUDRUN* Q",
        "Метро",
        "Магазин Ріг",
        "Магазин Ліс",
    ]
    .iter()
    .map(|t| t.to_lowercase())
    .collect();
    assert_eq!(match_guess(&titles, "CLOUDRUN* A1B2"), "CLOUDRUN*");
    assert_eq!(match_guess(&titles, "Магазин Ріг"), "Магазин");
    assert_eq!(match_guess(&titles, "Метро"), "");
    assert_eq!(match_guess(&titles, "Ян"), "");
}

/// Довгий номер у назві Mac у правило не прийме, тож форма його й не пропонує.
#[test]
fn a_rule_keeps_long_numbers_out() {
    let titles = ["азс 12345 київ", "азс 12345 львів"].map(String::from);
    assert_eq!(match_guess(&titles, "АЗС 12345 Київ"), "АЗС");
    let mut s = snap();
    s.ops[0].title = "АЗС 12345".into();
    let (d, l, kind) = (drafts(), ledger(s), category("d01"));
    set(&d, &l, &kind, F::Scope, "like");
    let v = set(&d, &l, &kind, F::Like, "АЗС 12345");
    assert!(error(&v, F::Like).unwrap().contains("чотирьох") && !v.ready);
    assert_eq!(error(&set(&d, &l, &kind, F::Like, "АЗС"), F::Like), None);
}

#[test]
fn a_note_keeps_lines_and_respects_the_mask() {
    let (d, l, kind) = (drafts(), mac(), memo("d05"));
    let v = view(&d, &l, &kind);
    assert_eq!(shown(&v, F::Note), "Подарунок Олі");
    assert!(matches!(field(&v, F::Note).input, FormInput::Lines));
    let v = set(&d, &l, &kind, F::Note, "Подарунок Олі\n");
    assert!(!v.ready);
    let v = set(&d, &l, &kind, F::Note, &"я".repeat(301));
    assert_eq!(error(&v, F::Note), Some("Не довше 300 знаків"));
    set(&d, &l, &kind, F::Note, " перший\r\nдругий ");
    let Change::OpNote(n) = command(&d, &l, &kind) else {
        panic!()
    };
    assert_eq!(n.note, "перший\nдругий");
    assert_eq!(n.was.as_deref(), Some("Подарунок Олі"));

    let mut s = snap();
    s.ops[4].memo_masked = true;
    let (d, l) = (drafts(), ledger(s));
    let v = view(&d, &l, &kind);
    assert_eq!(shown(&v, F::Note), "");
    assert_eq!(hint(&v), "Стару примітку приховано: нова її замінить");
    set(&d, &l, &kind, F::Note, "нова");
    let Change::OpNote(n) = command(&d, &l, &kind) else {
        panic!()
    };
    assert_eq!((n.was, n.note.as_str()), (None, "нова"));
}

#[test]
fn a_debtor_is_named_on_the_operation() {
    let (d, l, kind) = (drafts(), mac(), debtor("d07"));
    let v = view(&d, &l, &kind);
    // Ще не борг: позначити можна й без імені.
    assert!(v.ready && !v.typed);
    let Change::OpTag(t) = command(&d, &l, &kind) else {
        panic!()
    };
    assert_eq!(
        (t.op.as_str(), t.tag, t.who),
        ("d07", Some(Tag::Debt), None)
    );
    let v = set(&d, &l, &kind, F::Who, "ар");
    assert_eq!(options(&v, F::Who)[0].0, "Марко");
    let v = set(&d, &l, &kind, F::Who, &"я".repeat(41));
    assert_eq!(error(&v, F::Who), Some("Не довше 40 знаків"));
    set(&d, &l, &kind, F::Who, " Нова людина ");
    let Change::OpTag(t) = command(&d, &l, &kind) else {
        panic!()
    };
    assert_eq!(t.who.as_deref(), Some("Нова людина"));
    // Надходження боргом не буває.
    assert!(d.form(l.clone(), debtor("d04"), NOW).is_none());

    let mut s = snap();
    s.ops[6].tag_key = Some(Tag::Debt);
    s.debts[0].op = Some(6);
    s.debts[0].who = "Без імені".into();
    let v = view(&drafts(), &ledger(s), &kind);
    assert_eq!(shown(&v, F::Who), "");
    assert!(!v.ready);
}

#[test]
fn a_new_debt_takes_today_by_default() {
    let (d, l, kind) = (drafts(), mac(), FormKind::NewDebt);
    let v = view(&d, &l, &kind);
    assert_eq!(shown(&v, F::Day), "22.12.2026");
    assert_eq!(hint(&v), "Впишіть, хто винен");
    set(&d, &l, &kind, F::Who, "Оля");
    set(&d, &l, &kind, F::Amount, "150");
    let v = set(&d, &l, &kind, F::Day, "2026-12-23");
    assert_eq!(error(&v, F::Day), Some("Ця дата ще не настала"));
    let v = set(&d, &l, &kind, F::Day, "2026-02-30");
    assert_eq!(error(&v, F::Day), Some("Виберіть дату"));
    set(&d, &l, &kind, F::Day, "2026-12-01");
    set(&d, &l, &kind, F::Note, "обід");
    let Change::DebtAdd(a) = command(&d, &l, &kind) else {
        panic!()
    };
    assert_eq!(
        (a.who.as_str(), a.amount, a.date.as_str(), a.note.as_deref()),
        ("Оля", 150.0, "2026-12-01", Some("обід"))
    );
}

#[test]
fn cash_counts_hryvnia_and_defaults_the_category() {
    let (d, l, kind) = (drafts(), mac(), FormKind::Cash);
    let v = view(&d, &l, &kind);
    assert_eq!(options(&v, F::Currency).len(), 3);
    assert_eq!(hint(&v), "Впишіть назву");
    set(&d, &l, &kind, F::Name, "Обід");
    let v = set(&d, &l, &kind, F::Amount, "100");
    assert!(v.ready);
    let Change::CashAdd(c) = command(&d, &l, &kind) else {
        panic!()
    };
    assert!(!c.income);
    assert_eq!((c.cat.as_str(), c.sub, c.ccy), ("Інше", None, Ccy::Uah));
    assert_eq!(c.date, "2026-12-22");

    set(&d, &l, &kind, F::Way, "in");
    set(&d, &l, &kind, F::Category, "Кафе");
    set(&d, &l, &kind, F::Subcategory, "Ресторани");
    let v = set(&d, &l, &kind, F::Currency, "USD");
    let h = v.hint.as_ref().unwrap();
    assert!(
        h.text.starts_with("≈") && h.text.ends_with('₴'),
        "{}",
        h.text
    );
    assert!(h.hidden.contains("••••"));
    let Change::CashAdd(c) = command(&d, &l, &kind) else {
        panic!()
    };
    assert!(c.income);
    assert_eq!(
        (c.cat.as_str(), c.sub.as_deref(), c.ccy),
        ("Кафе", Some("Ресторани"), Ccy::Usd)
    );
    let v = set(&d, &l, &kind, F::Category, "Дохід");
    assert_eq!(shown(&v, F::Subcategory), "");
}

#[test]
fn a_form_disappears_after_done_and_stays_after_a_refusal() {
    let (d, l, kind) = (drafts(), mac(), FormKind::NewDebt);
    set(&d, &l, &kind, F::Who, "Оля");
    set(&d, &l, &kind, F::Amount, "150");
    for refusal in [
        Refusal::Changed,
        Refusal::Missing,
        Refusal::Invalid("who".into()),
        Refusal::NotSaved,
    ] {
        let out = prepare(&d, &l, &kind);
        answer(&d, &out.request, Outcome::Refused(refusal));
        assert_eq!(shown(&view(&d, &l, &kind), F::Who), "Оля");
    }
    // Набране переживає перезапуск.
    let d = restarted(&d);
    assert_eq!(shown(&view(&d, &l, &kind), F::Amount), "150");
    let out = prepare(&d, &l, &kind);
    let sent = answer(&d, &out.request, done());
    assert_eq!(sent.message.text, "Борг додано");
    assert!(sent.refresh);
    assert!(!view(&d, &l, &kind).typed);
    assert_eq!(d.undo(l.clone()).unwrap().title, "Борг «Оля»");
    assert_eq!(d.undo(l).unwrap().place, UndoPlace::Debts);
}

#[test]
fn an_unknown_fate_is_settled_first_and_later_typing_survives() {
    let (d, l, kind) = (drafts(), mac(), memo("d05"));
    set(&d, &l, &kind, F::Note, "перша");
    let first = prepare(&d, &l, &kind);
    answer(&d, &first.request, Outcome::NoAnswer);
    let d = restarted(&d);
    let v = view(&d, &l, &kind);
    assert!(v.ready && hint(&v).contains("не підтвердив"));
    let rows = d.unconfirmed(l.clone());
    assert_eq!(rows[0].title, "Примітка «Книгарня «Абзац»»");
    set(&d, &l, &kind, F::Note, "друга");
    let again = prepare(&d, &l, &kind);
    assert!(again.repeats_earlier);
    assert_eq!(again.request.order.id, first.request.order.id);
    assert_eq!(again.request.order.change, first.request.order.change);
    answer(&d, &again.request, done());
    assert_eq!(shown(&view(&d, &l, &kind), F::Note), "друга");

    // Той самий вміст: повтор — та сама команда, і форма зникає.
    let next = prepare(&d, &l, &kind);
    answer(&d, &next.request, Outcome::NoAnswer);
    let repeat = prepare(&d, &l, &kind);
    assert!(!repeat.repeats_earlier);
    assert_eq!(repeat.request.order.id, next.request.order.id);
    answer(&d, &repeat.request, done());
    assert!(!view(&d, &l, &kind).typed);

    // Mac уже записав і знімок оновився: кнопка все ще зʼясовує долю.
    set(&d, &l, &kind, F::Note, "третя");
    let third = prepare(&d, &l, &kind);
    answer(&d, &third.request, Outcome::NoAnswer);
    let mut s = snap();
    s.ops[4].memo = Some("третя".into());
    let applied = ledger(s);
    let repeat = prepare(&d, &applied, &kind);
    assert_eq!(repeat.request.order.id, third.request.order.id);
    answer(&d, &repeat.request, done());
    assert!(d.sealed().is_ok() && !view(&d, &applied, &kind).typed);
}

#[test]
fn only_fifty_forms_are_kept() {
    let mut s = snap();
    let op = s.ops[0].clone();
    s.ops = (0..60)
        .map(|i| {
            let mut op = op.clone();
            op.id = Some(format!("x{i}"));
            op
        })
        .collect();
    let (d, l) = (drafts(), ledger(s));
    for i in 0..60 {
        set(&d, &l, &memo(&format!("x{i}")), F::Note, "є");
    }
    assert_eq!(d.state().entries.len(), 50);
    let d = restarted(&d);
    assert!(!view(&d, &l, &memo("x9")).typed);
    assert!(view(&d, &l, &memo("x10")).typed);
    d.drop_form(l.clone(), memo("x10"));
    assert!(!view(&d, &l, &memo("x10")).typed);
}

#[test]
fn without_rights_there_is_nothing_to_change() {
    let mut old = snap();
    old.edit = None;
    let mut locked = snap();
    locked.can_change = false;
    for (s, said) in [(old, "оновіть"), (locked, "вимкнені")] {
        let (d, l) = (drafts(), ledger(s));
        assert!(!l.can_edit() && l.bank().is_none());
        assert!(l.op_card(0, NOW).unwrap().edit.is_none());
        assert!(!l.regulars(NOW).can_add && !l.debts(NOW).can_add);
        let card = l.regular_card(NOW, FIND.into()).unwrap();
        assert!(!card.can_answer);
        assert!(!l.regular_card(NOW, MUSIC.into()).unwrap().can_edit);
        assert!(!l.debt_card(OLYA.into(), NOW).unwrap().can);
        assert!(d.form(l.clone(), FormKind::Cash, NOW).is_none());
        assert!(d
            .set_form(l.clone(), FormKind::Cash, F::Name, "x".into(), NOW)
            .is_none());
        for r in [
            d.prepare_form(l.clone(), FormKind::Cash, NOW),
            d.prepare_find(l.clone(), FIND.into(), true),
            d.prepare_tag(l.clone(), "d01".into(), Some(OpTagKind::Debt)),
            d.prepare_refund(l.clone(), "d04".into(), true, None),
            d.prepare_debt_back(l.clone(), OLYA.into(), true),
            d.prepare_delete(l.clone(), "d19".into()),
            d.prepare_bank(l.clone()),
        ] {
            assert!(why(r).contains(said));
        }
    }
}

#[test]
fn operations_are_named_by_id_and_hide_when_details_are_gone() {
    let (d, l) = (drafts(), mac());
    let e = l.op_card(0, NOW).unwrap().edit.unwrap();
    assert_eq!((e.id.as_str(), e.note.as_str()), ("d01", "Додати примітку"));
    assert_eq!(e.tags.len(), 1, "у кафе лише борг");
    assert!(e.refund.is_none() && e.debt.is_none());
    assert_eq!(l.find_op("d05".into()), Some(4));
    assert_eq!(l.find_op("нема".into()), None);
    let book = l.op_card(4, NOW).unwrap().edit.unwrap();
    assert_eq!(book.note, "Змінити примітку");
    assert_eq!(l.op_card(3, NOW).unwrap().edit.unwrap().refund, Some(false));
    assert_eq!(l.op_card(10, NOW).unwrap().edit.unwrap().refund, Some(true));

    let mut s = snap();
    s.ops[0].cat = "Готівка".into();
    s.ops[0].tag_key = Some(Tag::Rent);
    s.ops[1].id = None;
    s.detail_from = Some("2026-12-21".into());
    s.debts[0].op = Some(2);
    let l = ledger(s);
    let e = l.op_card(0, NOW).unwrap().edit.unwrap();
    assert_eq!(e.tags.len(), 4);
    assert!(e.tags.iter().any(|t| t.kind == OpTagKind::Rent && t.on));
    assert!(l.op_card(1, NOW).unwrap().edit.is_none());
    assert!(l.op_card(4, NOW).unwrap().edit.is_none());
    let debt = l.op_card(2, NOW).unwrap().edit.unwrap().debt.unwrap();
    assert_eq!((debt.key.as_str(), debt.back), (OLYA, false));
    assert!(why(d.prepare_tag(l.clone(), "d05".into(), None)).contains("лише на Mac"));
    assert!(why(d.prepare_tag(l.clone(), "zz".into(), None)).contains("вже немає"));
    assert!(d.form(l.clone(), memo("zz"), NOW).is_none());
    assert!(why(d.prepare_form(l.clone(), memo("zz"), NOW)).contains("вже немає"));
}

#[test]
fn one_touch_commands_carry_the_operation() {
    let (d, l) = (drafts(), mac());
    let sent = |out: Outgoing| out.request.order.change.clone();
    let Change::SubscriptionFind(f) = sent(d.prepare_find(l.clone(), FIND.into(), false).unwrap())
    else {
        panic!()
    };
    assert_eq!((f.key.as_str(), f.mine), (FIND, false));
    assert!(why(d.prepare_find(l.clone(), MUSIC.into(), true)).contains("немає"));

    let tag = |d: &Drafts, op: &str, tag| d.prepare_tag(l.clone(), op.into(), tag);
    let Change::OpTag(t) = sent(tag(&d, "d01", Some(OpTagKind::Debt)).unwrap()) else {
        panic!()
    };
    assert_eq!(
        (t.op.as_str(), t.tag, t.who),
        ("d01", Some(Tag::Debt), None)
    );
    assert!(tag(&drafts(), "d01", Some(OpTagKind::Rent)).is_err());
    assert!(tag(&drafts(), "d04", None).is_err());

    let refund = |of: Option<&str>| {
        drafts().prepare_refund(l.clone(), "d11".into(), true, of.map(Into::into))
    };
    let Change::OpRefund(r) = sent(refund(Some("d13")).unwrap()) else {
        panic!()
    };
    assert_eq!((r.refund, r.of.as_deref()), (true, Some("d13")));
    assert!(why(refund(Some("d01"))).contains("раніше"));
    assert!(why(refund(Some("zz"))).contains("вже немає"));
    assert!(why(drafts().prepare_refund(l.clone(), "d01".into(), true, None)).contains("лише"));
    let Change::OpRefund(r) = sent(
        drafts()
            .prepare_refund(l.clone(), "d11".into(), false, Some("d13".into()))
            .unwrap(),
    ) else {
        panic!()
    };
    assert_eq!((r.refund, r.of), (false, None));

    let Change::DebtBack(b) = sent(d.prepare_debt_back(l.clone(), OLYA.into(), true).unwrap())
    else {
        panic!()
    };
    assert_eq!((b.key.as_str(), b.back), (OLYA, true));
    assert!(why(d.prepare_debt_back(l.clone(), OLYA_BACK.into(), true)).contains("уже"));
    assert!(why(d.prepare_debt_back(l.clone(), "0".repeat(16), true)).contains("немає"));
}

/// Живий прогін 24.12.2026: Mac прийняв позначку, а картка далі казала «не повернення».
#[test]
fn a_refund_between_own_accounts_shows_as_one() {
    let mut s = snap();
    s.ops[3].kind = OpKind::Move;
    let shown = |s: &Snapshot| {
        ledger(s.clone())
            .op_card(3, NOW)
            .unwrap()
            .edit
            .unwrap()
            .refund
    };
    assert_eq!(shown(&s), Some(false));
    s.ops[3].refund = true;
    assert_eq!(shown(&s), Some(true));
}

#[test]
fn refund_picks_put_the_same_sum_first() {
    let l = mac();
    let picks = l.refund_picks("d11".into(), NOW);
    assert_eq!(picks[0].op, "d13", "та сама сума");
    assert!(picks.iter().all(|p| p.op != "d01"), "пізніші не підходять");
    assert!(picks.len() <= 12);
    assert!(l.refund_picks("d01".into(), NOW).is_empty());

    let mut s = snap();
    s.ops[12].date = "2026-05-01".into();
    let l = ledger(s);
    assert!(l
        .refund_picks("d11".into(), NOW)
        .iter()
        .all(|p| p.op != "d13"));
}

#[test]
fn debts_open_a_card() {
    let l = mac();
    let debts = l.debts(NOW);
    assert!(debts.can_add);
    assert!(debts.back[0].key.as_deref() == Some(OLYA_BACK));
    let c = l.debt_card(OLYA.into(), NOW).unwrap();
    assert_eq!((c.who.as_str(), c.back, c.can), ("Оля", false, true));
    assert!(c.op.is_none());
    assert!(l.debt_card(OLYA_BACK.into(), NOW).unwrap().back);
    assert!(l.debt_card("0".repeat(16), NOW).is_none());
    let mut s = snap();
    s.debts[0].op = Some(2);
    let c = ledger(s).debt_card(OLYA.into(), NOW).unwrap();
    assert_eq!(c.op.as_deref(), Some("d03"));
}

#[test]
fn past_days_only_in_the_past_calendar() {
    let l = mac();
    let december = l.past_month("2026-12".into(), NOW);
    let on: Vec<u32> = december.days.iter().filter(|d| d.on).map(|d| d.n).collect();
    assert_eq!((on.first(), on.last()), (Some(&1), Some(&22)));
    assert_eq!(december.next, None);
    assert_eq!(
        l.past_month("2026-11".into(), NOW).next.as_deref(),
        Some("2026-12")
    );
}

#[test]
fn bank_refresh_is_not_queued() {
    let (d, l) = (drafts(), mac());
    assert_eq!(
        l.bank().unwrap().text,
        "Mac одразу запитає банк про нові операції"
    );
    let out = d.prepare_bank(l.clone()).unwrap();
    assert_eq!(out.request.order.change, Change::BankSync {});
    let sent = answer(&d, &out.request, Outcome::NoAnswer);
    assert_eq!(sent.message.text, "Mac не відповів. Спробуйте ще раз");
    assert!(d.unconfirmed(l.clone()).is_empty());
    let out = d.prepare_bank(l.clone()).unwrap();
    let sent = answer(&d, &out.request, Outcome::Refused(Refusal::Missing));
    assert_eq!(sent.message.text, "Банк на Mac не підключено");
    let out = d.prepare_bank(l.clone()).unwrap();
    let sent = answer(&d, &out.request, done());
    assert!(sent.refresh && sent.message.text.starts_with("Mac почав"));
    assert!(d.undo(l).is_none() && d.sealed().unwrap().is_empty());
    let mut s = snap();
    if let Some(e) = &mut s.edit {
        e.bank = Bank::Off;
    }
    assert!(ledger(s).bank().is_none());
}

#[test]
fn done_says_what_happened_and_undo_names_it() {
    let (d, l) = (drafts(), mac());
    let finish = |out: Outgoing, receipt: Receipt| {
        answer(&d, &out.request, Outcome::Done { receipt, doc: None })
            .message
            .text
    };
    let last = || {
        let u = d.undo(l.clone()).unwrap();
        (u.title, u.place)
    };
    let kind = category("d03");
    set(&d, &l, &kind, F::Scope, "like");
    let counted = Receipt {
        count: Some(12),
        ..Receipt::default()
    };
    assert_eq!(
        finish(prepare(&d, &l, &kind), counted),
        "Категорію змінено: 12 операцій"
    );
    assert_eq!(
        last(),
        (
            "Категорія «Супермаркет «Лан»»".into(),
            UndoPlace::Operations
        )
    );
    let back = d.prepare_debt_back(l.clone(), OLYA.into(), true).unwrap();
    assert_eq!(finish(back, Receipt::default()), "Позначено: повернули");
    assert_eq!(last(), ("Борг повернуто «Оля»".into(), UndoPlace::Debts));
    let find = d.prepare_find(l.clone(), FIND.into(), false).unwrap();
    assert_eq!(
        finish(find, Receipt::default()),
        "Відхилено. Вона у «Вимкнених»"
    );
    assert_eq!(
        last(),
        (
            "Відхилення підписки «Застосунок для нотаток»".into(),
            UndoPlace::Subscriptions
        )
    );
    let tag = d.prepare_tag(l.clone(), "d01".into(), None).unwrap();
    assert_eq!(finish(tag, Receipt::default()), "Мітку знято");
    // Місце зміни переживає перезапуск.
    let again = restarted(&d);
    assert_eq!(again.undo(l.clone()).unwrap().place, UndoPlace::Operations);
    let undo = d.prepare_undo(l.clone()).unwrap();
    assert_eq!(finish(undo, Receipt::default()), "Зміну скасовано");
    assert!(d.undo(l).is_none());
}

/// Видаляється лише додане вручну. Назву памʼятає сама команда: у новому знімку операції вже нема.
#[test]
fn only_a_hand_made_operation_can_be_deleted() {
    let l = mac();
    let ask = |l: &Arc<Ledger>, op: &str| {
        let at = l.find_op(op.into()).unwrap();
        l.op_card(at, NOW).unwrap().edit.unwrap().delete
    };
    assert_eq!(ask(&l, "d01"), None);
    let text = ask(&l, "d19").unwrap();
    assert_eq!(
        text,
        "Вона зникне і на Mac. Одразу після цього видалення можна скасувати."
    );
    assert!(why(drafts().prepare_delete(l.clone(), "d01".into())).contains("лише на Mac"));
    assert!(why(drafts().prepare_delete(l.clone(), "zz".into())).contains("вже немає"));

    let mut old = snap();
    old.edit.as_mut().unwrap().delete = false;
    let old = ledger(old);
    assert_eq!(ask(&old, "d19"), None);
    assert!(drafts().prepare_delete(old, "d19".into()).is_err());

    let mut owed = snap();
    owed.debts[0].op = Some(18);
    assert!(ask(&ledger(owed), "d19").unwrap().contains("борг"));
    let mut back = snap();
    back.ops[18].refunded_by = Some("d04".into());
    assert!(ask(&ledger(back), "d19")
        .unwrap()
        .contains("Повернення за неї"));

    let mut after = snap();
    after.ops.remove(18);
    for r in &mut after.subs {
        r.ops.retain(|i| *i != 18);
    }
    let after = ledger(after);
    let d = drafts();
    let out = d.prepare_delete(l.clone(), "d19".into()).unwrap();
    assert!(matches!(&out.request.order.change, Change::OpDelete { op } if op == "d19"));
    // Відповідь загубилась, а операції вже нема: рядок однаково каже, про що він.
    answer(&d, &out.request, Outcome::NoAnswer);
    for d in [&d, &restarted(&d)] {
        let rows = d.unconfirmed(after.clone());
        assert_eq!(rows[0].title, "Видалення операції «Оренда»");
    }
    let again = d.retry("14:d19".into()).unwrap();
    let done = Outcome::Done {
        receipt: Receipt::default(),
        doc: None,
    };
    let sent = answer(&d, &again.request, done);
    assert_eq!(sent.message.text, "Операцію видалено");
    let undo = restarted(&d).undo(after).unwrap();
    assert_eq!(undo.title, "Видалення операції «Оренда»");
    assert_eq!(undo.place, UndoPlace::Operations);

    for (field, said) in [("paid", "зніміть з нього оплату"), ("op", "додану вручну")]
    {
        let d = drafts();
        let out = d.prepare_delete(l.clone(), "d19".into()).unwrap();
        let no = Outcome::Refused(Refusal::Invalid(field.into()));
        assert!(answer(&d, &out.request, no).message.text.contains(said));
        assert!(d.undo(l.clone()).is_none() && d.unconfirmed(l.clone()).is_empty());
    }
}

/// Усі нові види команд читаються з файла такими, як записані.
#[test]
fn every_queued_command_survives_the_file() {
    let (d, l) = (drafts(), mac());
    let form = |kind: FormKind, fields: &[(F, &str)]| {
        for (id, value) in fields {
            set(&d, &l, &kind, *id, value);
        }
        let out = prepare(&d, &l, &kind);
        answer(&d, &out.request, Outcome::NoAnswer);
    };
    form(
        FormKind::NewSubscription,
        &[
            (F::Name, "Газета"),
            (F::Amount, "5"),
            (F::Day, "2027-01-01"),
            (F::Note, "н"),
        ],
    );
    form(sub_of(MUSIC), &[(F::Period, "half")]);
    form(
        category("d03"),
        &[(F::Scope, "like"), (F::Category, "Кафе")],
    );
    form(memo("d02"), &[(F::Note, "н")]);
    form(debtor("d07"), &[(F::Who, "Оля")]);
    form(FormKind::NewDebt, &[(F::Who, "Оля"), (F::Amount, "5")]);
    form(FormKind::Cash, &[(F::Name, "Чай"), (F::Amount, "5")]);
    for out in [
        d.prepare_find(l.clone(), FIND.into(), true),
        d.prepare_refund(l.clone(), "d11".into(), true, Some("d13".into())),
        d.prepare_debt_back(l.clone(), OLYA.into(), true),
        d.prepare_delete(l.clone(), "d19".into()),
    ] {
        answer(&d, &out.unwrap().request, Outcome::NoAnswer);
    }
    let queued = |d: &Drafts| -> Vec<(String, Change)> {
        let state = d.state();
        state
            .pending
            .iter()
            .map(|p| (p.slot.handle(), p.change.clone()))
            .collect()
    };
    let back = restarted(&d);
    assert_eq!(queued(&d).len(), 11);
    assert_eq!(queued(&back), queued(&d));
    assert_eq!(back.state().entries.len(), d.state().entries.len());
    assert_eq!(back.unconfirmed(l).len(), 11);
}

/// Версія 3 писала останню зміну без місця: воно виводиться з назви.
#[test]
fn a_file_of_version_three_keeps_the_undo_place() {
    let str = |s: &str| [&(s.len() as u32).to_be_bytes()[..], s.as_bytes()].concat();
    let none = 0u32.to_be_bytes();
    let file = |what: &str, invoice: u8| {
        let plain = [
            // Версія, чернетки, черга.
            vec![3],
            none.to_vec(),
            none.to_vec(),
            vec![1],
            [7u8; 16].to_vec(),
            str(MUSIC),
            str(what),
            vec![invoice],
            // Форми, набране, поставлене, вибране.
            none.to_vec(),
            none.to_vec(),
            vec![0],
            none.to_vec(),
        ]
        .concat();
        phone_core::seal_drafts(&Secret::from_bytes([2; 32]), &plain).unwrap()
    };
    for (what, invoice, place) in [
        ("Вимкнення підписки", 0, UndoPlace::Subscriptions),
        ("Відновлення підписки", 0, UndoPlace::Subscriptions),
        ("Кошторис", 0, UndoPlace::Estimates),
        ("Рахунок № 1", 1, UndoPlace::Estimates),
    ] {
        let d = Drafts::with_key(Secret::from_bytes([2; 32]), &file(what, invoice)).unwrap();
        assert_eq!(d.undo(mac()).unwrap().place, place, "{what}");
        assert_eq!(restarted(&d).undo(mac()).unwrap().place, place);
    }
}

/// Версія 4 назви в черзі не мала: непідтверджена команда зі старого файла не губиться.
#[test]
fn a_file_of_version_four_keeps_the_queue() {
    let str = |s: &str| [&(s.len() as u32).to_be_bytes()[..], s.as_bytes()].concat();
    let none = 0u32.to_be_bytes();
    let plain = [
        vec![4],
        none.to_vec(),
        // Черга: «борг повернуто», доля невідома, без сум і рядків.
        1u32.to_be_bytes().to_vec(),
        vec![10],
        str(OLYA),
        [7u8; 16].to_vec(),
        vec![15],
        str(OLYA),
        vec![1, 1, 0],
        none.to_vec(),
        // Остання зміна, форми, набране, поставлене, вибране, форми змін.
        vec![0],
        none.to_vec(),
        none.to_vec(),
        vec![0],
        none.to_vec(),
        none.to_vec(),
    ]
    .concat();
    let file = phone_core::seal_drafts(&Secret::from_bytes([2; 32]), &plain).unwrap();
    let d = Drafts::with_key(Secret::from_bytes([2; 32]), &file).unwrap();
    for d in [&d, &*restarted(&d)] {
        assert_eq!(d.unconfirmed(mac())[0].title, "Борг повернуто «Оля»");
    }
}

/// Пошкоджений запис форми — відмова, а не порожні чернетки.
#[test]
fn a_broken_form_entry_is_refused() {
    let base: Vec<u8> = [
        vec![4],
        0u32.to_be_bytes().to_vec(),
        0u32.to_be_bytes().to_vec(),
        vec![0],
        0u32.to_be_bytes().to_vec(),
        0u32.to_be_bytes().to_vec(),
        vec![0],
        0u32.to_be_bytes().to_vec(),
    ]
    .concat();
    let open = |tail: &[u8]| {
        let plain = [&base[..], tail].concat();
        let file = phone_core::seal_drafts(&Secret::from_bytes([2; 32]), &plain).unwrap();
        Drafts::with_key(Secret::from_bytes([2; 32]), &file).map(|_| ())
    };
    assert_eq!(open(&0u32.to_be_bytes()), Ok(()));
    // Невідомий вид форми й обірваний запис.
    for tail in [
        &[0, 0, 0, 1, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0][..],
        &[0, 0, 0, 1],
    ] {
        assert_eq!(open(tail), Err(DraftError::BadFile));
    }
}

#[test]
fn old_mac_demo_has_no_edits() {
    let l = make("solo").unwrap();
    assert!(l.snap.edit.is_none());
    assert!(l.snap.debts.iter().all(|d| d.key.is_none()));
    assert!(l.snap.subs.is_empty());
    let empty = make("empty").unwrap();
    assert!(empty.snap.edit.is_some() && empty.snap.ops.is_empty());
    let edge = make("edge").unwrap();
    assert!(
        edge.snap.edit.as_ref().unwrap().cats[0]
            .name
            .chars()
            .count()
            > 40
    );
}

#[cfg(feature = "demo")]
mod fake {
    use phone_core::Snapshot;

    use super::*;
    use crate::demo_phone;
    use crate::draft::outbox::SentKind;

    struct Run {
        phone: Arc<Phone>,
        d: Arc<Drafts>,
    }

    impl Run {
        fn new() -> Run {
            let phone = demo_phone("ok".into()).unwrap();
            let d = phone.drafts(Vec::new()).unwrap();
            Run { phone, d }
        }

        fn ledger(&self) -> Arc<Ledger> {
            self.phone.fetch().unwrap().ledger
        }

        fn send(&self, out: Outgoing) -> Sent {
            let sent = self.phone.send(self.d.clone(), out.request);
            assert_eq!(sent.kind, SentKind::Done, "{}", sent.message.text);
            sent
        }

        fn form(&self, kind: FormKind, fields: &[(F, &str)]) -> Sent {
            let l = self.ledger();
            for (id, value) in fields {
                set(&self.d, &l, &kind, *id, value);
            }
            self.send(prepare(&self.d, &l, &kind))
        }

        /// Зміна, перевірка на новому знімку й скасування, після якого все як було.
        fn there_and_back(
            &self,
            state: impl Fn(&Snapshot) -> String,
            change: impl FnOnce(&Run),
            check: impl Fn(&Snapshot),
        ) {
            let before = state(&self.ledger().snap);
            change(self);
            check(&self.ledger().snap);
            let l = self.ledger();
            self.send(self.d.prepare_undo(l).unwrap());
            assert_eq!(state(&self.ledger().snap), before);
        }
    }

    fn all(s: &Snapshot) -> String {
        serde_json::to_string(s).unwrap()
    }

    #[test]
    fn applies_and_undoes_every_command() {
        let run = Run::new();
        let l = |r: &Run| r.ledger();
        run.there_and_back(
            all,
            |r| {
                r.send(r.d.prepare_find(l(r), FIND.into(), true).unwrap());
            },
            |s| assert!(s.subs.iter().any(|x| x.key == FIND)),
        );
        run.there_and_back(
            all,
            |r| {
                r.send(r.d.prepare_find(l(r), FIND.into(), false).unwrap());
            },
            |s| assert!(s.subs_off.iter().flatten().any(|x| x.key == FIND)),
        );
        run.there_and_back(
            all,
            |r| {
                r.form(
                    FormKind::NewSubscription,
                    &[
                        (F::Name, "Газета"),
                        (F::Amount, "50"),
                        (F::Day, "2027-01-02"),
                    ],
                );
            },
            |s| {
                assert!(s
                    .subs
                    .iter()
                    .any(|x| x.name == "Газета" && x.mark.is_some()))
            },
        );
        run.there_and_back(
            all,
            |r| {
                r.form(sub_of(MUSIC), &[(F::Amount, "19000")]);
            },
            |s| {
                let sub = s.subs.iter().find(|x| x.key == MUSIC).unwrap();
                assert_eq!(sub.amount, Some(19000.0));
                assert_ne!(sub.mark.as_deref(), Some("27c6b04d27c6b04d"));
            },
        );
        run.there_and_back(
            all,
            |r| {
                let sent = r.form(
                    category("d03"),
                    &[(F::Category, "Нова категорія"), (F::Scope, "like")],
                );
                assert_eq!(sent.message.text, "Категорію змінено: 3 операції");
            },
            |s| {
                assert_eq!(
                    s.ops.iter().filter(|o| o.cat == "Нова категорія").count(),
                    3
                );
                let cats = &s.edit.as_ref().unwrap().cats;
                assert!(cats.iter().any(|c| c.name == "Нова категорія"));
            },
        );
        run.there_and_back(
            all,
            |r| {
                r.form(memo("d05"), &[(F::Note, "інша")]);
            },
            |s| assert_eq!(s.ops[4].memo.as_deref(), Some("інша")),
        );
        run.there_and_back(
            all,
            |r| {
                r.send(
                    r.d.prepare_tag(l(r), "d01".into(), Some(OpTagKind::Debt))
                        .unwrap(),
                );
            },
            |s| {
                assert_eq!(s.ops[0].tag_key, Some(Tag::Debt));
                let debt = s.debts.iter().find(|d| d.op == Some(0)).unwrap();
                assert_eq!(debt.amount, 164.0);
            },
        );
        run.there_and_back(
            all,
            |r| {
                r.form(debtor("d07"), &[(F::Who, "Оля")]);
            },
            |s| {
                assert_eq!(s.ops[6].tag.as_deref(), Some("борг · Оля"));
                let mine: Vec<_> = s.debts.iter().filter(|d| d.who == "Оля").collect();
                assert!(mine.len() == 2 && mine[0].person == mine[1].person);
            },
        );
        run.there_and_back(
            all,
            |r| {
                r.send(
                    r.d.prepare_refund(l(r), "d04".into(), true, Some("d13".into()))
                        .unwrap(),
                );
            },
            |s| {
                assert_eq!(s.ops[3].refund_of.as_deref(), Some("d13"));
                assert_eq!(s.ops[12].refunded_by.as_deref(), Some("d04"));
                assert_eq!(s.ops[3].cat, s.ops[12].cat);
            },
        );
        run.there_and_back(
            all,
            |r| {
                r.form(FormKind::NewDebt, &[(F::Who, "Ната"), (F::Amount, "70")]);
            },
            |s| assert!(s.debts.iter().any(|d| d.who == "Ната" && d.key.is_some())),
        );
        run.there_and_back(
            all,
            |r| {
                r.send(r.d.prepare_debt_back(l(r), OLYA.into(), true).unwrap());
            },
            |s| {
                assert!(s.debts.iter().all(|d| d.key.as_deref() != Some(OLYA)));
                assert!(s.debts_back.iter().any(|d| d.key.as_deref() == Some(OLYA)));
            },
        );
    }

    /// Нова операція стає на своє місце за датою, а посилання за місцем
    /// лишаються на тих самих операціях.
    #[test]
    fn cash_shifts_the_places_that_point_after_it() {
        let run = Run::new();
        run.send(
            run.d
                .prepare_tag(run.ledger(), "d07".into(), Some(OpTagKind::Debt))
                .unwrap(),
        );
        let linked = |s: &Snapshot| -> Vec<String> {
            let id = |i: u32| s.ops[i as usize].id.clone().unwrap();
            let subs = s.subs.iter().flat_map(|r| r.ops.iter().map(|i| id(*i)));
            let debts = s.debts.iter().filter_map(|d| d.op.map(id));
            subs.chain(debts).collect()
        };
        let before = run.ledger();
        let count = before.snap.ops.len();
        run.there_and_back(
            all,
            |r| {
                r.form(
                    FormKind::Cash,
                    &[
                        (F::Name, "Чай"),
                        (F::Amount, "10"),
                        (F::Currency, "USD"),
                        (F::Day, "2026-12-22"),
                    ],
                );
            },
            |s| {
                assert_eq!(s.ops.len(), count + 1);
                assert_eq!(s.ops[0].title, "Чай");
                assert!(s.ops[0].manual && s.ops[0].amount < -100.0);
                assert_eq!(linked(s), linked(&before.snap));
            },
        );
    }

    /// Обернене до попереднього: місця після видаленої зсуваються назад, борг за нею зникає.
    #[test]
    fn delete_takes_the_operation_and_its_debt() {
        let run = Run::new();
        run.form(
            FormKind::Cash,
            &[(F::Name, "Чай"), (F::Amount, "10"), (F::Day, "2026-12-22")],
        );
        let l = run.ledger();
        let id = l.snap.ops[0].id.clone().unwrap();
        run.send(
            run.d
                .prepare_tag(l.clone(), id.clone(), Some(OpTagKind::Debt))
                .unwrap(),
        );
        let clean = Run::new().ledger();
        run.there_and_back(
            all,
            |r| {
                r.send(r.d.prepare_delete(r.ledger(), id.clone()).unwrap());
            },
            |s| {
                assert_eq!(s.ops.len(), clean.snap.ops.len());
                let subs = |s: &Snapshot| s.subs.iter().map(|r| r.ops.clone()).collect::<Vec<_>>();
                assert_eq!(subs(s), subs(&clean.snap));
                assert_eq!(s.debts.len(), clean.snap.debts.len());
            },
        );
    }

    #[test]
    fn bank_is_busy_for_one_snapshot() {
        let run = Run::new();
        let bank = |r: &Run| r.ledger().bank().unwrap().busy;
        assert!(!bank(&run));
        let sent = run.send(run.d.prepare_bank(run.ledger()).unwrap());
        assert!(sent.refresh);
        assert!(bank(&run));
        assert!(!bank(&run));
    }
}
