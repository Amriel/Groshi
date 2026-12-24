//! Чернетки: введення, маска й незмінене, черга команд, файл, конфлікт.

use phone_core::{Change, Outcome, ProjectDraft, Receipt, Refusal, Snapshot};
use serde_json::Value;

use super::*;
use crate::draft::outbox::{Reply, Request, SentKind};
use crate::draft::view::{days_text, dollars, draft_sums, hryvnia, EstimateView, ProjectState};
use crate::draft::{DraftError, Drafts, EstimateField as F, Outgoing, RowField as R};

pub(super) const KEY: &str = "p1797000000001";
pub(super) const NOW: i64 = 1_797_923_640;

pub(super) fn snap() -> Snapshot {
    let mut s = phone_core::read(DEMO.as_bytes()).unwrap();
    s.can_change = true;
    s
}

pub(super) fn ledger(snap: Snapshot) -> Arc<Ledger> {
    Arc::new(Ledger::new(snap, NOW, false))
}

pub(super) fn drafts() -> Arc<Drafts> {
    open(&[]).unwrap()
}

fn open(file: &[u8]) -> Result<Arc<Drafts>, DraftError> {
    Drafts::with_key(Secret::from_bytes([2; 32]), file).map(Arc::new)
}

/// Те саме після перезапуску апки.
pub(super) fn restarted(d: &Drafts) -> Arc<Drafts> {
    open(&d.sealed().unwrap()).unwrap()
}

fn project_of(request: &Request) -> ProjectDraft {
    match &request.order.change {
        Change::ProjectSave(p) => p.clone(),
        other => panic!("{other:?}"),
    }
}

fn set(d: &Drafts, l: &Arc<Ledger>, field: F, text: &str) -> EstimateView {
    d.set_field(l.clone(), KEY.into(), field, text.into(), NOW)
        .unwrap()
}

fn set_row(d: &Drafts, l: &Arc<Ledger>, row: u32, field: R, text: &str) -> EstimateView {
    d.set_row_field(l.clone(), KEY.into(), row, field, text.into(), NOW)
        .unwrap()
}

fn save(d: &Drafts, l: &Arc<Ledger>) -> Outgoing {
    d.prepare_save(l.clone(), KEY.into()).unwrap()
}

fn answer(d: &Drafts, request: &Request, outcome: Outcome) -> crate::draft::outbox::Sent {
    d.state().finish(request, Reply::Mac(outcome))
}

fn done(receipt: Receipt) -> Outcome {
    Outcome::Done { receipt, doc: None }
}

fn refused(r: Refusal) -> Outcome {
    Outcome::Refused(r)
}

#[test]
fn shared_examples_give_the_same_sums_through_drafts() {
    let examples: Vec<Value> =
        serde_json::from_str(include_str!("../../../../tests/fixtures/estimate.json")).unwrap();
    let l = ledger(snap());
    let mut checked = 0;
    for e in &examples {
        let rows = e["rows"].as_array().unwrap();
        // Відʼємних днів у поле не набрати; формулу для них тримає `estimate`.
        if rows
            .iter()
            .any(|r| r["days"].as_f64().unwrap() < 0.0 || r["ot"].as_f64().unwrap() < 0.0)
        {
            continue;
        }
        let d = drafts();
        let view = d.new_estimate(l.clone(), "Хтось".into(), NOW).unwrap();
        let key = view.key;
        // Набране людиною — з комою.
        let text = |v: &Value| v.as_f64().unwrap().to_string().replace('.', ",");
        for (field, name) in [(F::Tax, "tax"), (F::Usd, "usd")] {
            d.set_field(l.clone(), key.clone(), field, text(&e[name]), NOW)
                .unwrap();
        }
        for r in rows {
            let view = d.add_row(l.clone(), key.clone(), NOW).unwrap();
            let row = view.rows.last().unwrap().row;
            d.set_row_units(l.clone(), key.clone(), row, r["unit"] == "u", NOW)
                .unwrap();
            for (field, name) in [
                (R::Rate, "rate"),
                (R::Days, "days"),
                (R::Ot, "ot"),
                (R::Ind, "ind"),
            ] {
                d.set_row_field(l.clone(), key.clone(), row, field, text(&r[name]), NOW)
                    .unwrap();
            }
        }
        let name = e["name"].as_str().unwrap();
        let want = &e["want"];
        let number = |k: &str| want[k].as_f64().unwrap();
        let view = d.estimate(l.clone(), key.clone(), NOW).unwrap();
        assert_eq!(view.totals.net.text, dollars(number("net")).text, "{name}");
        assert_eq!(
            view.totals.taxed.text,
            dollars(number("taxed")).text,
            "{name}"
        );
        assert_eq!(view.totals.days, days_text(number("days")), "{name}");
        let uah = (e["usd"].as_f64().unwrap() > 0.0).then(|| hryvnia(number("uah")).text);
        assert_eq!(view.totals.uah.map(|s| s.text), uah, "{name}");
        let state = d.state();
        let sums = draft_sums(state.draft(&key).unwrap());
        assert_eq!(sums.taxed.to_bits(), number("taxed").to_bits(), "{name}");
        assert_eq!(sums.uah.to_bits(), number("uah").to_bits(), "{name}");
        checked += 1;
    }
    assert!(checked + 1 >= examples.len(), "{checked}");
}

#[test]
fn typing_keeps_the_text_and_the_last_good_sum() {
    let (d, l) = (drafts(), ledger(snap()));
    let was = d.estimate(l.clone(), KEY.into(), NOW).unwrap();
    let row = was.rows[0].row;
    assert_eq!(was.rows[0].days.text, "4");
    for (typed, error) in [
        ("1,", None),
        ("", None),
        ("-", Some("Не число")),
        ("1,5,2", Some("Не число")),
        ("-3", Some("Не може бути відʼємним")),
        ("9999", Some("Забагато")),
    ] {
        let view = set_row(&d, &l, row, R::Days, typed);
        assert_eq!(view.rows[0].days.text, typed);
        assert_eq!(view.rows[0].days.error.as_deref(), error, "{typed:?}");
        if error.is_some() {
            assert!(!view.can_save);
            // «1,» і «» дали 1 і 0; помилка після них лишає останнє правильне.
            assert_eq!(view.rows[0].sums.net.text, dollars(0.0).text, "{typed:?}");
        }
    }
    let view = set_row(&d, &l, row, R::Rate, "1 200");
    assert_eq!(
        (
            view.rows[0].rate.text.as_str(),
            view.rows[0].rate.error.is_none()
        ),
        ("1 200", true)
    );
    assert_eq!(
        set_row(&d, &l, row, R::Ind, "-50,5").rows[0].ind.error,
        None
    );
    // Помилка в заголовку теж біля свого поля.
    let view = set(&d, &l, F::Tax, "101");
    assert_eq!(view.tax.error.as_deref(), Some("Забагато"));
    let view = set(&d, &l, F::Name, &"я".repeat(121));
    assert!(view.name.error.is_some() && !view.can_save);
    let view = set(&d, &l, F::Name, "Два\nрядки");
    assert!(view.name.error.is_some());
    let view = set(&d, &l, F::Name, "  ");
    assert_eq!(view.name.error.as_deref(), Some("Заповніть поле"));
}

#[test]
fn unchanged_and_masked_texts_go_as_null() {
    let mut s = snap();
    // Стара назва з пробілом і невидимим знаком перевірку не пройшла б.
    s.projects[0].name = " Ролик\u{200f} ".into();
    s.projects[0].rows[0].task = "Код ••••5678".into();
    s.projects[0].rows[0].masked = vec!["task".into()];
    let (d, l) = (drafts(), ledger(s));
    let view = d.estimate(l.clone(), KEY.into(), NOW).unwrap();
    assert!(view.rows[0].task.locked && !view.changed && !view.can_save);
    let row = view.rows[0].row;
    // Замасковане не правиться навіть прямим викликом.
    assert_eq!(
        set_row(&d, &l, row, R::Task, "інше").rows[0].task.text,
        "Код ••••5678"
    );
    let view = set(&d, &l, F::Rate, "310");
    assert!(view.can_save, "{:?}", view.error);
    let p = project_of(&save(&d, &l).request);
    assert_eq!((p.client, p.name), (None, None));
    assert!(p.rows.iter().all(|r| r.task.is_none() && r.note.is_none()));
    assert_eq!(
        (p.rate, p.id.as_deref(), p.mark.as_deref()),
        (310.0, Some(KEY), Some("9f2c4a7e1b3d5608"))
    );

    // Правка й повернення до початкового — знову `null`.
    let d = drafts();
    let row = d.estimate(l.clone(), KEY.into(), NOW).unwrap().rows[1].row;
    assert!(set(&d, &l, F::Client, "Інший").changed);
    assert!(set_row(&d, &l, row, R::Note, "нова").changed);
    set(&d, &l, F::Client, "Студія Схід ");
    let view = set_row(&d, &l, row, R::Note, "з орендою світла");
    assert!(!view.changed && !view.can_save);
    assert_eq!(d.sealed().unwrap(), Vec::<u8>::new());
    // Стерта нотатка — порожній рядок, а не «без змін».
    set_row(&d, &l, row, R::Note, "");
    let p = project_of(&save(&d, &l).request);
    assert_eq!(p.rows[1].note.as_deref(), Some(""));
}

#[test]
fn a_copy_of_masked_texts_asks_to_type_them_again() {
    let mut s = snap();
    s.projects[0].name = "Договір ••••5678".into();
    s.projects[0].masked = vec!["name".into()];
    s.projects[0].rows[0].note = Some("IBAN UA••••".into());
    s.projects[0].rows[0].masked = vec!["note".into()];
    let (d, l) = (drafts(), ledger(s));
    let view = d.copy_estimate(l.clone(), KEY.into(), NOW).unwrap();
    let key = view.key.clone();
    assert!(view.is_new && view.changed && !view.can_save);
    assert!(!view.name.locked && view.name.error.is_some());
    assert!(view.rows[0].note.error.is_some());
    assert!(d.prepare_save(l.clone(), key.clone()).is_err());
    d.set_field(l.clone(), key.clone(), F::Name, "Нова назва".into(), NOW)
        .unwrap();
    let row = view.rows[0].row;
    let view = d
        .set_row_field(l.clone(), key.clone(), row, R::Note, String::new(), NOW)
        .unwrap();
    assert!(view.can_save, "{:?}", view.error);
    let out = d.prepare_save(l, key).unwrap();
    let p = project_of(&out.request);
    assert_eq!((p.id, p.mark), (None, None));
    assert_eq!(p.name.as_deref(), Some("Нова назва"));
    assert!(p.client.is_some() && p.rows.iter().all(|r| r.id.is_none() && r.task.is_some()));
    assert_eq!(p.rows[0].note, None);
    assert_eq!(out.request.order.check(), Ok(()));
}

#[test]
fn new_estimates_take_terms_from_the_last_project() {
    let l = ledger(snap());
    let d = drafts();
    let view = d.new_estimate(l.clone(), "Nordlys AB".into(), NOW).unwrap();
    assert_eq!(
        (
            view.rate.text.as_str(),
            view.tax.text.as_str(),
            view.usd.text.as_str()
        ),
        ("320", "0", "41,5")
    );
    let view = d.new_estimate(l.clone(), "Невідомий".into(), NOW).unwrap();
    assert_eq!(
        (view.rate.text.as_str(), view.usd.text.as_str()),
        ("300", "48,5")
    );
    let mut s = snap();
    s.projects.clear();
    let view = d.new_estimate(ledger(s), String::new(), NOW).unwrap();
    assert_eq!(
        (
            view.rate.text.as_str(),
            view.tax.text.as_str(),
            view.usd.text.as_str()
        ),
        ("300", "6", "41,5")
    );
    let other = d
        .new_from_template(l.clone(), 0, "Хтось".into(), NOW)
        .unwrap();
    assert_ne!(other.key, view.key);
    assert_eq!(
        (other.name.text.as_str(), other.rows.len()),
        ("Рекламний ролик", 2)
    );
    // Кілька нових — кожна зі своїм ключем, і всі видно в списку.
    let list = l.projects(ProjectFilter::Active, Some(d.clone()));
    let unsaved = list
        .groups
        .iter()
        .flat_map(|g| &g.rows)
        .filter(|r| r.unsaved)
        .count();
    assert_eq!(unsaved, 4);
    d.discard(other.key.clone());
    assert!(d.estimate(l, other.key, NOW).is_none());
}

#[test]
fn a_hundred_rows_and_not_one_more() {
    let (d, l) = (drafts(), ledger(snap()));
    let key = d.new_estimate(l.clone(), "Хтось".into(), NOW).unwrap().key;
    for _ in 0..100 {
        d.add_row(l.clone(), key.clone(), NOW).unwrap();
    }
    let view = d.estimate(l.clone(), key.clone(), NOW).unwrap();
    assert!(!view.can_add_row && view.rows.len() == 100);
    assert!(matches!(
        d.add_row(l.clone(), key.clone(), NOW),
        Err(DraftError::Refused { .. })
    ));
    // Порядок і прибирання.
    let (first, last) = (view.rows[0].row, view.rows[99].row);
    let view = d.move_row(l.clone(), key.clone(), last, 0, NOW).unwrap();
    assert_eq!((view.rows[0].row, view.rows[1].row), (last, first));
    let view = d.remove_row(l.clone(), key.clone(), first, NOW).unwrap();
    assert_eq!(view.rows.len(), 99);
    // Копія кошторису, більшого за межу, не зберігається.
    let mut s = snap();
    let row = s.projects[0].rows[0].clone();
    s.projects[0].rows = vec![row; 101];
    s.projects[0].id = None;
    let l = ledger(s);
    let key = format!("#{}", l.snap.projects[0].mark);
    let view = d.estimate(l.clone(), key.clone(), NOW).unwrap();
    assert!(!view.editable && view.locked_note.is_some());
    assert!(d.edit(l.clone(), key.clone(), NOW).is_err());
    let copy = d.copy_estimate(l, key, NOW).unwrap();
    assert!(!copy.can_save);
    assert_eq!(
        copy.error.as_deref(),
        Some("Забагато рядків: не більше 100")
    );
}

#[test]
fn the_screen_shows_what_the_mac_has_now() {
    let (d, l) = (drafts(), ledger(snap()));
    let view = set(&d, &l, F::Usd, "50");
    let mac = view.mac.unwrap();
    assert_eq!(mac.net.text, dollars(2700.0).text);
    assert_eq!(mac.taxed.text, dollars(2862.0).text);
    assert_eq!(mac.uah.map(|s| s.text), Some(hryvnia(118_773.0).text));
    assert_eq!(mac.days, days_text(7.0));
    assert_ne!(
        view.totals.uah.map(|s| s.text),
        Some(hryvnia(118_773.0).text)
    );
    assert!(d
        .new_estimate(l, "Хтось".into(), NOW)
        .unwrap()
        .mac
        .is_none());
}

#[test]
fn any_month_has_every_day_and_no_history_bounds() {
    let l = ledger(snap());
    let december = l.any_month("2026-12".into(), NOW);
    assert_eq!(december.title, "Грудень 2026");
    assert_eq!((december.days.len(), december.lead), (31, 1));
    assert!(december.days.iter().all(|d| d.on && d.level == 0.0));
    let today: Vec<&str> = december
        .days
        .iter()
        .filter(|d| d.today)
        .map(|d| d.iso.as_str())
        .collect();
    assert_eq!(today, ["2026-12-22"]);
    assert_eq!(
        (december.prev.as_deref(), december.next.as_deref()),
        (Some("2026-11"), Some("2027-01"))
    );
    let leap = l.any_month("2028-02".into(), NOW);
    assert_eq!(
        (leap.days.len(), leap.days[28].iso.as_str()),
        (29, "2028-02-29")
    );
    assert_eq!(l.any_month("0000-01".into(), NOW).prev, None);
    assert_eq!(l.any_month("9999-12".into(), NOW).next, None);
    assert!(l.any_month("2026-13".into(), NOW).days.is_empty());
}

#[test]
fn nothing_changes_without_permission() {
    let l = ledger(phone_core::read(DEMO.as_bytes()).unwrap());
    let d = drafts();
    let view = d.estimate(l.clone(), KEY.into(), NOW).unwrap();
    assert!(!view.editable && !view.can_save && view.locked_note.unwrap().contains("Налаштування"));
    assert!(d.edit(l.clone(), KEY.into(), NOW).is_err());
    assert!(d.new_estimate(l.clone(), String::new(), NOW).is_err());
    assert!(d
        .prepare_status(l.clone(), KEY.into(), ProjectState::Paid, None, NOW)
        .is_err());
    assert!(d
        .prepare_paid(l.clone(), "2026-038".into(), true, NOW)
        .is_err());
    let list = l.projects(ProjectFilter::All, None);
    assert!(!list.can_change && list.locked_note.is_some());
}

#[test]
fn an_unanswered_command_keeps_its_number_until_the_fate_is_known() {
    let (d, l) = (drafts(), ledger(snap()));
    set(&d, &l, F::Rate, "310");
    let first = save(&d, &l);
    let id = first.request.order.id;
    assert_eq!(first.request.order.check(), Ok(()));
    assert_eq!(
        answer(&d, &first.request, Outcome::NoAnswer).kind,
        SentKind::Unknown
    );
    assert!(d.estimate(l.clone(), KEY.into(), NOW).unwrap().unknown);
    let waiting = d.unconfirmed(l.clone());
    let name = d.estimate(l.clone(), KEY.into(), NOW).unwrap().name.text;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].title, format!("Кошторис «{name}»"));

    // Той самий вміст — той самий номер, і після перезапуску теж.
    let d = restarted(&d);
    let again = save(&d, &l);
    assert_eq!((again.request.order.id, again.repeats_earlier), (id, false));
    // Нова правка: спершу стара команда, дослівно.
    set(&d, &l, F::Rate, "320");
    let again = save(&d, &l);
    assert!(again.repeats_earlier && again.note.is_some());
    assert_eq!(
        (again.request.order.id, project_of(&again.request).rate),
        (id, 310.0)
    );
    // `not_ready` на повторі нічого про першу спробу не доводить.
    answer(&d, &again.request, refused(Refusal::NotReady));
    assert_eq!(save(&d, &l).request.order.id, id);
    // І «не записав» теж: Mac відповідає так, ще не глянувши, чи знає цей номер.
    let out = save(&d, &l);
    let sent = answer(&d, &out.request, refused(Refusal::NotSaved));
    assert!(sent.kind == SentKind::Refused && !sent.message.text.contains("Нічого не змінено"));
    assert_eq!(save(&d, &l).request.order.id, id);
    // Mac відмовив по суті — тепер новий вміст іде з новим номером.
    let out = save(&d, &l);
    answer(&d, &out.request, refused(Refusal::Changed));
    d.keep_mine(l.clone(), KEY.into(), NOW).unwrap();
    let fresh = save(&d, &l);
    assert_ne!(fresh.request.order.id, id);
    assert_eq!(project_of(&fresh.request).rate, 320.0);
}

#[test]
fn a_command_that_surely_did_not_leave_may_be_replaced() {
    let (d, l) = (drafts(), ledger(snap()));
    set(&d, &l, F::Rate, "310");
    for reply in [
        Reply::NotSent("немає відповіді"),
        Reply::Mac(Outcome::Off),
        Reply::Mac(refused(Refusal::NotReady)),
    ] {
        let out = save(&d, &l);
        let id = out.request.order.id;
        d.state().finish(&out.request, reply);
        assert!(d.unconfirmed(l.clone()).is_empty());
        set(&d, &l, F::Tax, "7");
        assert_ne!(save(&d, &l).request.order.id, id);
        set(&d, &l, F::Tax, "6");
        d.discard(KEY.into());
        set(&d, &l, F::Rate, "310");
    }
}

#[test]
fn done_drops_the_draft_and_tells_a_different_sum() {
    let (d, l) = (drafts(), ledger(snap()));
    set(&d, &l, F::Rate, "310");
    let row = d.estimate(l.clone(), KEY.into(), NOW).unwrap().rows[0].row;
    set_row(&d, &l, row, R::Days, "5");
    let out = save(&d, &l);
    let sums = {
        let state = d.state();
        draft_sums(state.draft(KEY).unwrap())
    };
    let receipt = Receipt {
        project: Some(KEY.into()),
        mark: Some("00000000000000aa".into()),
        usd: Some(sums.net),
        taxed: Some(sums.taxed + 0.01),
        uah: Some(sums.uah),
        ..Receipt::default()
    };
    let sent = answer(&d, &out.request, done(receipt));
    assert_eq!(sent.kind, SentKind::Done);
    assert!(
        sent.message.text.contains(&dollars(sums.taxed + 0.01).text),
        "{}",
        sent.message.text
    );
    assert!(!sent
        .message
        .hidden
        .contains(&dollars(sums.taxed + 0.01).text));
    assert!(sent.refresh && d.state().draft(KEY).is_none());
    // Скасування — з номером саме тієї команди; воно переживає перезапуск.
    let d = restarted(&d);
    let name = &l
        .snap
        .projects
        .iter()
        .find(|p| p.id.as_deref() == Some(KEY))
        .unwrap()
        .name;
    let view = d.undo(l.clone()).unwrap();
    assert_eq!(view.title, format!("Кошторис «{name}»"));
    assert!(view.blocked.is_none());
    let undo = d.prepare_undo(l.clone()).unwrap();
    let of: String = out
        .request
        .order
        .id
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(undo.request.order.change, Change::Undo { of });
    assert_eq!(
        answer(&d, &undo.request, done(Receipt::default())).kind,
        SentKind::Done
    );
    assert!(d.undo(l).is_none());
}

/// Людина тисне «Скасувати», маючи на увазі те, що зробила щойно.
#[test]
fn undo_never_takes_an_older_change_for_the_newest() {
    let (d, l) = (drafts(), ledger(snap()));
    let pay = |no: &str| d.prepare_paid(l.clone(), no.into(), true, NOW).unwrap();
    let hex = |id: &[u8; 16]| id.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let first = pay("2026-038");
    answer(&d, &first.request, done(Receipt::default()));
    assert_eq!(
        d.undo(l.clone()).unwrap().title,
        "Оплата рахунку № 2026-038"
    );
    // Доля новішої зміни невідома: скасування пішло б на давнішу.
    set(&d, &l, F::Rate, "310");
    let second = save(&d, &l);
    answer(&d, &second.request, Outcome::NoAnswer);
    assert!(d.undo(l.clone()).unwrap().blocked.is_some());
    assert!(d.prepare_undo(l.clone()).is_err());
    let again = save(&d, &l);
    answer(&d, &again.request, done(Receipt::default()));
    // Невідома доля самого скасування: далі йде лише його повтор, з картки.
    let undo = d.prepare_undo(l.clone()).unwrap();
    assert_eq!(
        undo.request.order.change,
        Change::Undo {
            of: hex(&second.request.order.id)
        }
    );
    answer(&d, &undo.request, Outcome::NoAnswer);
    let row = d.unconfirmed(l.clone()).remove(0);
    assert!(
        row.title.starts_with("Скасування зміни · Кошторис «"),
        "{}",
        row.title
    );
    assert!(d.prepare_undo(l.clone()).is_err());
    // Нова зміна пройшла; давнє скасування дійшло пізніше й нової не чіпає.
    let third = pay("2026-041");
    answer(&d, &third.request, done(Receipt::default()));
    let again = d.retry(row.handle).unwrap();
    answer(&d, &again.request, done(Receipt::default()));
    assert_eq!(
        d.undo(l.clone()).unwrap().title,
        "Оплата рахунку № 2026-041"
    );
    let undo = d.prepare_undo(l.clone()).unwrap();
    assert_eq!(
        undo.request.order.change,
        Change::Undo {
            of: hex(&third.request.order.id)
        }
    );
}

#[test]
fn edits_made_while_saving_are_not_lost() {
    let (d, l) = (drafts(), ledger(snap()));
    set(&d, &l, F::Name, "Перша");
    let out = save(&d, &l);
    set(&d, &l, F::Rate, "333");
    let receipt = Receipt {
        project: Some(KEY.into()),
        mark: Some("00000000000000aa".into()),
        ..Receipt::default()
    };
    answer(&d, &out.request, done(receipt));
    // Старий знімок — не конфлікт.
    let view = d.estimate(l.clone(), KEY.into(), NOW).unwrap();
    assert!(view.conflict.is_none() && view.can_save);
    let next = project_of(&save(&d, &l).request);
    assert_eq!(
        (next.name, next.rate, next.mark.as_deref()),
        (None, 333.0, Some("00000000000000aa"))
    );
}

#[test]
fn a_saved_new_project_moves_under_its_number() {
    let (d, l) = (drafts(), ledger(snap()));
    let key = d.new_estimate(l.clone(), "Хтось".into(), NOW).unwrap().key;
    d.set_field(l.clone(), key.clone(), F::Name, "Новий".into(), NOW)
        .unwrap();
    let row = d.add_row(l.clone(), key.clone(), NOW).unwrap().rows[0].row;
    d.set_row_field(l.clone(), key.clone(), row, R::Task, "Робота".into(), NOW)
        .unwrap();
    let out = d.prepare_save(l.clone(), key.clone()).unwrap();
    d.set_field(l.clone(), key.clone(), F::Rate, "333".into(), NOW)
        .unwrap();
    let receipt = Receipt {
        project: Some("p1800000000001".into()),
        mark: Some("00000000000000aa".into()),
        ..Receipt::default()
    };
    let sent = answer(&d, &out.request, done(receipt));
    let new = sent.project.unwrap();
    assert!(d.estimate(l.clone(), key, NOW).is_none());
    let view = d.estimate(l.clone(), new.clone(), NOW).unwrap();
    assert!(view.can_save && view.conflict.is_none() && !view.is_new);
    let p = project_of(&d.prepare_save(l, new).unwrap().request);
    assert_eq!(
        (p.id.as_deref(), p.name, p.rate),
        (Some("p1800000000001"), None, 333.0)
    );
}

#[test]
fn a_returned_mark_after_saving_shows_as_a_conflict() {
    // Зберегли, а на Mac зміну скасували: знімок знову зі старим відбитком.
    let (d, l) = (drafts(), ledger(snap()));
    set(&d, &l, F::Name, "Перша");
    let out = save(&d, &l);
    set(&d, &l, F::Rate, "333");
    let receipt = Receipt {
        mark: Some("00000000000000aa".into()),
        ..Receipt::default()
    };
    answer(&d, &out.request, done(receipt));
    let out = save(&d, &l);
    answer(&d, &out.request, refused(Refusal::Changed));
    assert!(d.estimate(l, KEY.into(), NOW).unwrap().conflict.is_some());
}

#[test]
fn an_untouched_draft_follows_the_mac() {
    let (d, l) = (drafts(), ledger(snap()));
    d.edit(l, KEY.into(), NOW).unwrap();
    let mut s = snap();
    s.projects[0].mark = "00000000000000bb".into();
    s.projects[0].rate = 400.0;
    let l = ledger(s);
    let view = d.estimate(l.clone(), KEY.into(), NOW).unwrap();
    assert!(view.conflict.is_none() && view.rate.text == "400");
    let view = set(&d, &l, F::Name, "Своя");
    assert!(view.conflict.is_none() && view.rate.text == "400" && view.can_save);
}

#[test]
fn a_masked_client_name_is_not_sent_back() {
    let mut s = snap();
    s.projects[0].client = "Клієнт ••••".into();
    s.projects[0].masked = vec!["client".into()];
    let l = ledger(s);
    let view = drafts().new_estimate(l, "Клієнт ••••".into(), NOW).unwrap();
    assert!(view.client.error.is_some() && !view.client.locked);
}

fn conflicted() -> (Arc<Drafts>, Arc<Ledger>) {
    let (d, l) = (drafts(), ledger(snap()));
    set(&d, &l, F::Name, "Моя назва");
    let row = d.estimate(l.clone(), KEY.into(), NOW).unwrap().rows[0].row;
    set_row(&d, &l, row, R::Days, "6");
    let out = save(&d, &l);
    assert_eq!(
        answer(&d, &out.request, refused(Refusal::Changed)).kind,
        SentKind::Changed
    );
    let mut s = snap();
    let p = &mut s.projects[0];
    p.mark = "00000000000000bb".into();
    p.client = "Перейменований".into();
    p.taxed = 5000.0;
    p.rows.truncate(3);
    (d, ledger(s))
}

#[test]
fn a_conflict_shows_both_sums_and_keeps_mine_on_request() {
    let (d, l) = conflicted();
    let view = d.estimate(l.clone(), KEY.into(), NOW).unwrap();
    let conflict = view.conflict.unwrap();
    assert!(!view.can_save && conflict.can_keep);
    assert_eq!(conflict.mac.unwrap().taxed.text, dollars(5000.0).text);
    assert_eq!(conflict.mine.taxed.text, view.totals.taxed.text);
    assert!(d.prepare_save(l.clone(), KEY.into()).is_err());

    let view = d.keep_mine(l.clone(), KEY.into(), NOW).unwrap();
    assert!(view.conflict.is_none() && view.can_save, "{:?}", view.error);
    let p = project_of(&save(&d, &l).request);
    assert_eq!(p.mark.as_deref(), Some("00000000000000bb"));
    // Той самий вміст: і те, що я правив, і те, що на Mac змінили під ним.
    assert_eq!(p.name.as_deref(), Some("Моя назва"));
    assert_eq!(p.client.as_deref(), Some("Студія Схід"));
    assert_eq!(p.rows[0].days, 6.0);
    // Рядка, якого на Mac уже нема, шлемо як новий, з усіма текстами.
    assert_eq!(p.rows.len(), 4);
    assert!(p.rows[3].id.is_none() && p.rows[3].task.is_some());
}

#[test]
fn a_conflict_can_take_the_mac_version() {
    let (d, l) = conflicted();
    d.take_mac(KEY.into());
    let view = d.estimate(l, KEY.into(), NOW).unwrap();
    assert!(view.conflict.is_none() && !view.changed);
    assert_eq!(view.client.text, "Перейменований");
}

#[test]
fn a_project_removed_on_the_mac_can_be_saved_anew() {
    let (d, l) = conflicted();
    let mut s = (*l.snap).clone();
    s.projects.remove(0);
    let l = ledger(s);
    let view = d.estimate(l.clone(), KEY.into(), NOW).unwrap();
    assert!(view.conflict.unwrap().mac.is_none());
    let view = d.keep_mine(l.clone(), KEY.into(), NOW).unwrap();
    assert!(view.is_new && view.can_save, "{:?}", view.error);
    let p = project_of(&save(&d, &l).request);
    assert_eq!((p.id, p.mark, p.rows.len()), (None, None, 4));
}

#[test]
fn drafts_survive_a_restart_and_a_bad_file_is_an_error() {
    let (d, l) = (drafts(), ledger(snap()));
    let row = d.estimate(l.clone(), KEY.into(), NOW).unwrap().rows[0].row;
    set_row(&d, &l, row, R::Days, "1,5,2");
    let new = d.new_estimate(l.clone(), "Хтось".into(), NOW).unwrap().key;
    let file = d.sealed().unwrap();
    let back = open(&file).unwrap();
    let view = back.estimate(l.clone(), KEY.into(), NOW).unwrap();
    assert_eq!(view.rows[0].days.text, "1,5,2");
    assert!(view.rows[0].days.error.is_some() && view.changed);
    assert!(back.estimate(l, new, NOW).unwrap().is_new);

    let mut broken = file.clone();
    *broken.last_mut().unwrap() ^= 1;
    let copy = seal(&Secret::from_bytes([2; 32]), 1, b"x").unwrap();
    let junk = phone_core::seal_drafts(&Secret::from_bytes([2; 32]), &[1, 0, 0]).unwrap();
    let future = phone_core::seal_drafts(&Secret::from_bytes([2; 32]), &[9]).unwrap();
    for bad in [&broken[..], &file[..10], b"junk", &copy, &junk, &future] {
        assert_eq!(open(bad).err(), Some(DraftError::BadFile));
    }
    let foreign = Drafts::with_key(Secret::from_bytes([3; 32]), &file);
    assert_eq!(foreign.err(), Some(DraftError::BadFile));
}

#[test]
fn status_and_payment_carry_what_was_seen() {
    let (d, l) = (drafts(), ledger(snap()));
    let out = d
        .prepare_status(l.clone(), KEY.into(), ProjectState::Paid, None, NOW)
        .unwrap();
    match &out.request.order.change {
        Change::ProjectStatus(s) => {
            assert_eq!(s.was, phone_core::Status::Done);
            assert_eq!(s.date.as_deref(), Some("2026-12-22"));
        }
        other => panic!("{other:?}"),
    }
    assert!(d
        .prepare_status(l.clone(), KEY.into(), ProjectState::Done, None, NOW)
        .is_err());
    assert!(d
        .prepare_status(
            l.clone(),
            KEY.into(),
            ProjectState::Paid,
            Some("2026-02-30".into()),
            NOW
        )
        .is_err());
    let paid = d
        .prepare_paid(l.clone(), "2026-038".into(), true, NOW)
        .unwrap();
    assert!(
        matches!(&paid.request.order.change, Change::InvoicePaid(p) if p.was.is_none() && p.to.is_some())
    );
    // Зняти ще не поставлене — нічого не міняє.
    assert!(d
        .prepare_paid(l.clone(), "2026-038-x".into(), false, NOW)
        .is_err());
    let file = d.prepare_file("2026-041".into()).unwrap();
    assert_eq!(d.unconfirmed(l.clone()).len(), 2);
    let sent = answer(
        &d,
        &file.request,
        Outcome::Done {
            receipt: Receipt::default(),
            doc: Some(zeroize::Zeroizing::new(b"<html>".to_vec())),
        },
    );
    let doc = sent.file.unwrap();
    assert_eq!(
        (doc.name().as_str(), doc.html()),
        ("2026-041.pdf", b"<html>".to_vec())
    );
    assert_eq!(format!("{doc:?}"), "InvoiceFile(…)");
    assert!(!sent.refresh);
}

#[test]
fn mac_refusals_read_as_plain_words() {
    let (d, l) = (drafts(), ledger(snap()));
    set(&d, &l, F::Rate, "310");
    let out = save(&d, &l);
    let sent = answer(
        &d,
        &out.request,
        refused(Refusal::Invalid("rows.task".into())),
    );
    assert_eq!(sent.message.text, "Mac не прийняв поле «Робота»");
    let view = d.estimate(l.clone(), KEY.into(), NOW).unwrap();
    assert_eq!(view.error.as_deref(), Some("Mac не прийняв поле «Робота»"));
    assert!(!view.can_save);
    assert!(set(&d, &l, F::Rate, "311").error.is_none());
    for (reply, kind) in [
        (refused(Refusal::Missing), SentKind::Refused),
        (Outcome::Revoked, SentKind::Revoked),
        (Outcome::Off, SentKind::Off),
    ] {
        let out = save(&d, &l);
        assert_eq!(answer(&d, &out.request, reply).kind, kind);
        set(&d, &l, F::Rate, "312");
        set(&d, &l, F::Rate, "311");
    }
}

#[test]
fn a_refused_undo_is_not_offered_again() {
    let (d, l) = (drafts(), ledger(snap()));
    let pay = |l: &Arc<Ledger>, paid| {
        d.prepare_paid(l.clone(), "2026-038".into(), paid, NOW)
            .unwrap()
    };
    let sent = answer(&d, &pay(&l, true).request, done(Receipt::default()));
    assert_eq!(sent.message.text, "Оплату позначено");
    // Mac не зміг записати — скасувати ще можна; змінили вдруге — вже ні.
    for (refusal, left) in [(Refusal::NotSaved, true), (Refusal::Changed, false)] {
        let undo = d.prepare_undo(l.clone()).unwrap();
        answer(&d, &undo.request, refused(refusal));
        assert_eq!(d.undo(l.clone()).is_some(), left);
    }
    let mut paid = snap();
    for i in &mut paid.invoices {
        i.paid = Some("2026-12-20".into());
    }
    let sent = answer(
        &d,
        &pay(&ledger(paid), false).request,
        done(Receipt::default()),
    );
    assert_eq!(sent.message.text, "Оплату знято");
}

const CINEMA: &str = "3b6d80f43b6d80f4";
const HOSTING: &str = "4c7e91054c7e9105";
const JOURNAL: &str = "c93e5a18c93e5a18";

#[test]
fn switching_off_carries_what_was_seen() {
    const MUSIC: &str = "d40b6c72d40b6c72";
    let (d, l) = (drafts(), ledger(snap()));
    let off = |d: &Drafts, l: &Arc<Ledger>, key: &str| d.prepare_switch_off(l.clone(), key.into());
    let sent = |out: Outgoing| match &out.request.order.change {
        Change::SubscriptionOff(o) => (o.key.clone(), o.live),
        other => panic!("{other:?}"),
    };
    assert_eq!(sent(off(&d, &l, MUSIC).unwrap()), (MUSIC.into(), true));
    assert_eq!(sent(off(&d, &l, JOURNAL).unwrap()), (JOURNAL.into(), false));

    let why = |l: &Arc<Ledger>, key: &str| match off(&drafts(), l, key).err() {
        Some(DraftError::Refused { why }) => why,
        other => panic!("{other:?}"),
    };
    assert!(why(&l, CINEMA).contains("вже вимкнена"));
    assert!(why(&l, "ffffffffffffffff").contains("немає"));
    // Знайдену «Ні» каже лише Mac.
    let find = l.snap.finds.first().unwrap().key.clone();
    assert!(why(&l, &find).contains("немає"));
    let mut s = snap();
    s.can_sub_off = false;
    assert!(why(&ledger(s), MUSIC).contains("оновіть"));
    let mut s = snap();
    s.can_change = false;
    assert!(why(&ledger(s), MUSIC).contains("вимкнені"));

    // Доля «вимкнути» невідома й після перезапуску: зворотна зміна спершу питає про неї.
    let d = restarted(&d);
    let rows = d.unconfirmed(l.clone());
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    let music = l.snap.subs.iter().find(|r| r.key == MUSIC).unwrap();
    let first = format!("Вимкнення підписки «{}»", music.name);
    assert_eq!(
        titles,
        [first.as_str(), "Вимкнення підписки «Журнал «Поле»»"]
    );
    let next = Some("2026-12-22".to_string());
    let out = d
        .prepare_restore(l.clone(), JOURNAL.into(), next, NOW)
        .unwrap();
    assert!(out.repeats_earlier);
    assert_eq!(sent(out), (JOURNAL.into(), false));
}

#[test]
fn restoring_carries_what_was_seen_and_can_be_undone() {
    let (d, l) = (drafts(), ledger(snap()));
    let back = |l: &Arc<Ledger>, key: &str, next: Option<&str>| {
        d.prepare_restore(l.clone(), key.into(), next.map(Into::into), NOW)
    };
    let sent = |out: &Outgoing| match &out.request.order.change {
        Change::SubscriptionRestore(r) => (r.key.clone(), r.off, r.next.clone()),
        other => panic!("{other:?}"),
    };
    // Списання свіжі: дату, навіть вибрану, не шлемо — Mac знає її краще.
    let out = back(&l, CINEMA, Some("2027-01-20")).unwrap();
    assert_eq!(sent(&out), (CINEMA.into(), true, None));
    let out = back(&l, HOSTING, Some("2026-12-22")).unwrap();
    let day = Some("2026-12-22".to_string());
    assert_eq!(sent(&out), (HOSTING.into(), true, day.clone()));
    let out = back(&l, JOURNAL, Some("2026-12-22")).unwrap();
    assert_eq!(sent(&out), (JOURNAL.into(), false, day));

    let why = |r: Result<Outgoing, DraftError>| match r.err() {
        Some(DraftError::Refused { why }) => why,
        other => panic!("{other:?}"),
    };
    let fresh = drafts();
    let no = |l: &Arc<Ledger>, key: &str, next: Option<&str>| {
        why(fresh.prepare_restore(l.clone(), key.into(), next.map(Into::into), NOW))
    };
    assert!(no(&l, HOSTING, None).contains("Виберіть дату"));
    assert!(no(&l, HOSTING, Some("2026-12-21")).contains("минула"));
    assert!(no(&l, HOSTING, Some("2027-02-30")).contains("Наступне списання"));
    assert!(no(&l, "d40b6c72d40b6c72", None).contains("активна"));
    assert!(no(&l, "ffffffffffffffff", None).contains("немає"));
    let mut s = snap();
    s.subs_off = None;
    assert!(no(&ledger(s), JOURNAL, Some("2026-12-22")).contains("оновіть"));
    let mut s = snap();
    s.can_change = false;
    assert!(no(&ledger(s), CINEMA, None).contains("вимкнені"));

    // Черга з назвою переживає перезапуск, повтор іде з тим самим номером.
    let d = restarted(&d);
    let rows = d.unconfirmed(l.clone());
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Відновлення підписки «Кіно вдома»",
            "Відновлення підписки «Старий хостинг»",
            "Відновлення підписки «Журнал «Поле»»"
        ]
    );
    for row in &rows {
        let again = d.retry(row.handle.clone()).unwrap();
        let told = answer(&d, &again.request, done(Receipt::default()));
        assert_eq!(told.message.text, "Підписку відновлено");
        assert!(told.refresh);
    }
    let undo = restarted(&d).undo(l.clone()).unwrap();
    assert_eq!(undo.title, "Відновлення підписки «Журнал «Поле»»");
    assert!(undo.place == UndoPlace::Subscriptions && undo.blocked.is_none());
    let paid = d
        .prepare_paid(l.clone(), "2026-038".into(), true, NOW)
        .unwrap();
    answer(&d, &paid.request, done(Receipt::default()));
    assert_eq!(d.undo(l).unwrap().place, UndoPlace::Estimates);
}

#[test]
fn only_real_edits_count_as_changes() {
    let (d, l) = (drafts(), ledger(snap()));
    d.edit(l.clone(), KEY.into(), NOW).unwrap();
    assert!(!d.has_changes(KEY.into()));
    set(&d, &l, F::Rate, "310");
    assert!(d.has_changes(KEY.into()));
    let out = save(&d, &l);
    answer(&d, &out.request, done(Receipt::default()));
    assert!(!d.has_changes(KEY.into()));
}

#[test]
fn the_list_adds_up_like_the_mac() {
    let l = ledger(snap());
    let list = l.projects(ProjectFilter::All, None);
    let titles: Vec<&str> = list.totals.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["У роботі", "Чекає оплати", "Оплачено", "Усього"]);
    assert_eq!(list.totals[0].sum.text, dollars(1303.8).text);
    assert_eq!(list.totals[1].sum.text, dollars(2862.0 + 4800.0).text);
    assert_eq!(
        list.totals[3].sum.text,
        dollars(1303.8 + 2862.0 + 4800.0 + 975.73).text
    );
    assert!(list.totals[0].sub.text.starts_with("1 проєкт · "));
    assert!(list.totals[1].sub.text.contains("Ролик про нову колекцію"));
    let clients: Vec<&str> = list.groups.iter().map(|g| g.client.as_str()).collect();
    assert_eq!(
        clients,
        ["Студія Схід", "Nordlys AB", "Кава і Ко", "Lumen Studio"]
    );
    assert_eq!(
        (list.templates.len(), list.templates[0].rows.as_str()),
        (2, "2 рядки")
    );
    let paid = l.projects(ProjectFilter::Paid, None);
    assert_eq!(paid.groups.len(), 1);
    assert_eq!(paid.groups[0].rows[0].days, "3,5\u{a0}дня");
    // Фільтр не міняє підсумків.
    assert_eq!(paid.totals[3].sum.text, list.totals[3].sum.text);
    let d = drafts();
    set(&d, &l, F::Rate, "301");
    let list = l.projects(ProjectFilter::Done, Some(d));
    assert!(list.groups[0].rows[0].unsaved && !list.groups[1].rows[0].unsaved);
    let state = l.invoice_state("2026-041".into()).unwrap();
    assert!(state.has_file && state.can_mark && !state.paid);
}

#[test]
fn debug_shows_no_content() {
    let (d, l) = (drafts(), ledger(snap()));
    set(&d, &l, F::Name, "Таємна назва");
    let out = save(&d, &l);
    let form = d
        .clone()
        .invoice_form(l, "p1797000000030".into(), NOW)
        .unwrap();
    for text in [
        format!("{d:?}"),
        format!("{:?}", out.request),
        format!("{form:?}"),
        format!("{:?}", out.request.order),
        format!("{:?}", DraftError::BadFile),
    ] {
        for secret in ["Таємна", "Lumen", "310", "p1797"] {
            assert!(!text.contains(secret), "{text}");
        }
    }
}
