//! `Phone::send` через справжню сесію `phone_core` на localhost.

use std::collections::VecDeque;

use phone_core::{Change, Order, Outcome, Receipt};

use super::drafts::{drafts, ledger, snap, KEY, NOW};
use super::*;
use crate::draft::outbox::SentKind;
use crate::draft::EstimateField;

/// Mac, який відповідає на команди по черзі.
struct Changes {
    answers: Mutex<VecDeque<Outcome>>,
    orders: Mutex<Vec<Order>>,
}

impl Host for Changes {
    fn device(&self, id: &Id) -> Option<Device> {
        (*id == [7; 16]).then(|| Device::Active(Secret::from_bytes([1; 32])))
    }
    fn snapshot(&self, _: u16) -> SnapshotFor {
        SnapshotFor::NotReady
    }
    fn invite(&self, _: &Id) -> Option<Secret> {
        None
    }
    fn burn_invite(&self, _: &Id) -> bool {
        false
    }
    fn next_code(&self, _: &Id, _: u8) -> Option<String> {
        None
    }
    fn save_device(&self, _: &Id, _: &Id, _: &Secret) -> bool {
        false
    }
    fn change(&self, _: &Id, order: Order) -> Outcome {
        self.orders.lock().unwrap().push(order);
        self.answers.lock().unwrap().pop_front().unwrap()
    }
}

fn serve(answers: Vec<Outcome>) -> (Arc<Changes>, Arc<Phone>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let host = Arc::new(Changes {
        answers: Mutex::new(answers.into()),
        orders: Mutex::new(Vec::new()),
    });
    let serving = Arc::clone(&host);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut conn = TcpConn::new(stream, WAIT).unwrap();
            let _ = handle(&mut conn, serving.as_ref());
        }
    });
    (host, unlock(&block_at(addr)))
}

#[test]
fn a_lost_answer_is_repeated_with_the_same_number() {
    // Завеликий документ Mac не відправить і закриє зʼєднання: команда дійшла,
    // а відповіді нема.
    let (host, phone) = serve(vec![
        Outcome::Done {
            receipt: Receipt::default(),
            doc: Some(zeroize::Zeroizing::new(vec![0; phone_core::MAX_DOC + 1])),
        },
        Outcome::NoAnswer,
        Outcome::Done {
            receipt: Receipt {
                project: Some(KEY.into()),
                mark: Some("00000000000000aa".into()),
                ..Receipt::default()
            },
            doc: None,
        },
    ]);
    let (d, l) = (drafts(), ledger(snap()));
    d.set_field(
        l.clone(),
        KEY.into(),
        EstimateField::Rate,
        "310".into(),
        NOW,
    )
    .unwrap();
    for kind in [SentKind::Unknown, SentKind::Unknown, SentKind::Done] {
        let out = d.prepare_save(l.clone(), KEY.into()).unwrap();
        let sent = phone.send(d.clone(), out.request);
        assert_eq!(sent.kind, kind);
        assert!(sent.sealed.is_some());
    }
    let orders = host.orders.lock().unwrap();
    assert_eq!(orders.len(), 3);
    assert!(orders
        .iter()
        .all(|o| o.id == orders[0].id && o.change == orders[0].change));
    assert!(matches!(orders[0].change, Change::ProjectSave(_)));
}

#[test]
fn nothing_sent_is_not_unknown() {
    let d = drafts();
    let l = ledger(snap());
    d.set_field(
        l.clone(),
        KEY.into(),
        EstimateField::Rate,
        "310".into(),
        NOW,
    )
    .unwrap();
    let send = |phone: &Phone| {
        let out = d.prepare_save(l.clone(), KEY.into()).unwrap();
        phone.send(d.clone(), out.request).kind
    };
    // Порт, на якому ніхто не слухає.
    let free = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    assert_eq!(send(&unlock(&block_at(free))), SentKind::NotSent);
    // Чужий ключ: рукостискання не відбулося, команда не пішла.
    let (host, _) = serve(Vec::new());
    drop(host);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || drop(listener.accept()));
    assert_eq!(send(&unlock(&block_at(addr))), SentKind::NotSent);
    // Замкнена апка нічого не шле.
    let phone = unlock(&block());
    phone.close();
    assert_eq!(send(&phone), SentKind::NotSent);
    assert!(d.unconfirmed(l.clone()).is_empty());
}

#[test]
fn the_phone_opens_its_own_drafts_file_only() {
    let phone = unlock(&block());
    let d = phone.drafts(Vec::new()).unwrap();
    let l = ledger(snap());
    d.new_estimate(l, "Хтось".into(), NOW).unwrap();
    let file = d.sealed().unwrap();
    assert!(phone.drafts(file.clone()).is_ok());
    let other = keys::encode(
        &[7; 16],
        &Secret::from_bytes([1; 32]),
        &Secret::from_bytes([9; 32]),
        "127.0.0.1:47614".parse().unwrap(),
    );
    assert!(unlock(&other).drafts(file).is_err());
}

#[cfg(feature = "demo")]
#[test]
fn every_demo_scenario_can_be_walked() {
    use crate::ledger::demo_mac::demo_phone;
    for (name, kind) in [
        ("ok", SentKind::Done),
        ("changed", SentKind::Changed),
        ("missing", SentKind::Refused),
        ("invalid", SentKind::Refused),
        ("not_saved", SentKind::Refused),
        ("not_ready", SentKind::Refused),
        ("no_answer", SentKind::Unknown),
        ("offline", SentKind::NotSent),
        ("off", SentKind::Off),
        ("revoked", SentKind::Revoked),
    ] {
        let phone = demo_phone(name.into()).unwrap();
        let l = phone.fetch().unwrap().ledger;
        let d = phone.drafts(Vec::new()).unwrap();
        d.set_field(
            l.clone(),
            KEY.into(),
            EstimateField::Rate,
            "310".into(),
            NOW,
        )
        .unwrap();
        let out = d.prepare_save(l, KEY.into()).unwrap();
        assert_eq!(phone.send(d.clone(), out.request).kind, kind, "{name}");
        let l = phone.fetch().unwrap().ledger;
        let view = d.estimate(l.clone(), KEY.into(), NOW).unwrap();
        match name {
            "ok" => assert!(!view.changed && view.rate.text == "310"),
            "changed" => assert!(view.conflict.is_some()),
            "no_answer" => {
                let again = d.retry(d.unconfirmed(l.clone())[0].handle.clone()).unwrap();
                assert_eq!(phone.send(d.clone(), again.request).kind, SentKind::Done);
            }
            _ => {}
        }
    }
    let phone = demo_phone("number_taken".into()).unwrap();
    let l = phone.fetch().unwrap().ledger;
    let d = phone.drafts(Vec::new()).unwrap();
    let f = d
        .clone()
        .invoice_form(l, "p1797000000030".into(), NOW)
        .unwrap();
    let send = |f: &InvoiceForm| phone.send(d.clone(), f.prepare().unwrap().request);
    assert_eq!(send(&f).kind, SentKind::NumberTaken);
    let sent = send(&f);
    assert_eq!(sent.kind, SentKind::Done);
    assert!(sent.file.is_some());

    // Вимкнена підписка: повернути й скасувати.
    let phone = demo_phone("ok".into()).unwrap();
    let d = phone.drafts(Vec::new()).unwrap();
    let l = phone.fetch().unwrap().ledger;
    let before = l.regulars(NOW);
    for row in &before.off {
        let l = phone.fetch().unwrap().ledger;
        let next = Some("2027-01-05".into());
        let out = d.prepare_restore(l, row.key.clone(), next, NOW).unwrap();
        assert_eq!(phone.send(d.clone(), out.request).kind, SentKind::Done);
    }
    let after = phone.fetch().unwrap().ledger.regulars(NOW);
    assert!(after.off.is_empty());
    assert_eq!(after.active.len(), before.active.len() + before.off.len());
    let l = phone.fetch().unwrap().ledger;
    let undo = d.prepare_undo(l).unwrap();
    assert_eq!(phone.send(d, undo.request).kind, SentKind::Done);
    assert_eq!(phone.fetch().unwrap().ledger.regulars(NOW).off.len(), 1);

    // І навпаки: активну й зупинену вимкнути, останню скасувати.
    let phone = demo_phone("ok".into()).unwrap();
    let d = phone.drafts(Vec::new()).unwrap();
    let before = phone.fetch().unwrap().ledger.regulars(NOW);
    let (on, stopped) = (
        before.active.first().unwrap(),
        before.stopped.first().unwrap(),
    );
    for row in [on, stopped] {
        let l = phone.fetch().unwrap().ledger;
        assert!(l.regular_card(NOW, row.key.clone()).unwrap().can_off);
        let out = d.prepare_switch_off(l, row.key.clone()).unwrap();
        let sent = phone.send(d.clone(), out.request);
        assert_eq!(sent.message.text, "Підписку вимкнено");
    }
    let l = phone.fetch().unwrap().ledger;
    let after = l.regulars(NOW);
    assert_eq!(after.off.len(), before.off.len() + 2);
    assert_ne!(after.month.text, before.month.text);
    let card = l.regular_card(NOW, on.key.clone()).unwrap();
    assert!(
        !card.can_off && !card.restore.unwrap().asks,
        "списання свіжі"
    );
    let undo = d.prepare_undo(l).unwrap();
    assert_eq!(phone.send(d, undo.request).kind, SentKind::Done);
    let back = phone.fetch().unwrap().ledger.regulars(NOW);
    assert_eq!(
        (back.off.len(), back.stopped.len()),
        (before.off.len() + 1, before.stopped.len())
    );

    let l = demo_phone("locked".into()).unwrap().fetch().unwrap().ledger;
    assert!(!l.projects(ProjectFilter::All, None).can_change);
}
