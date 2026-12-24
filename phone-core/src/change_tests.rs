//! Команда зміни: правила полів, обмін на справжніх сокетах, чернетки.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;

use zeroize::Zeroizing;

use crate::server::handle;
use crate::session::{hello, send_change, Channel, KIND_SESSION, MAX_PLAIN};
use crate::testkit::*;
use crate::{
    open, open_drafts, read_frame, seal, seal_drafts, Ccy, Change, Device, Error, Format, Host, Id,
    InvoiceDraft, Order, Outcome, PaidChange, Prices, ProjectDraft, Receipt, Refusal, Restore,
    RowDraft, Secret, Served, SnapshotFor, Status, StatusChange, SwitchOff, TcpConn, Unit,
    MAX_CHANGE, MAX_DOC, MAX_PROJECT, MAX_SNAPSHOT,
};

const ORDER: Id = [3; 16];
const MARK: &str = "0123456789abcdef";

fn row() -> RowDraft {
    RowDraft {
        id: Some("r1".into()),
        task: Some("Монтаж".into()),
        kind: "Edit".into(),
        unit: Unit::Days,
        rate: 300.0,
        days: 1.5,
        ot: 0.5,
        ind: 20.0,
        note: Some("нотатка".into()),
    }
}

fn new_project() -> ProjectDraft {
    ProjectDraft {
        id: None,
        mark: None,
        client: Some("Вигаданий клієнт".into()),
        name: Some("Ролик".into()),
        rate: 300.0,
        tax: 6.0,
        usd: 45.0,
        rows: vec![row()],
    }
}

fn old_project() -> ProjectDraft {
    ProjectDraft {
        id: Some("p1".into()),
        mark: Some(MARK.into()),
        client: None,
        name: None,
        ..new_project()
    }
}

fn status() -> StatusChange {
    StatusChange {
        id: "p1".into(),
        was: Status::Active,
        to: Status::Paid,
        date: Some("2026-02-03".into()),
    }
}

fn invoice() -> InvoiceDraft {
    InvoiceDraft {
        project: "p1".into(),
        mark: MARK.into(),
        open: vec!["INV-001".into()],
        replace: true,
        no: "INV-002".into(),
        date: "2026-02-03".into(),
        profile: "Основний".into(),
        cname: Some("ACME".into()),
        creg: Some("123".into()),
        caddr: Some(String::new()),
        agr: None,
        agrd: None,
        ccy: Ccy::Eur,
        eur: Some(0.8889),
        format: Format::ActBoth,
        prices: Prices::WithTax,
    }
}

fn paid() -> PaidChange {
    PaidChange {
        no: "INV-001".into(),
        was: None,
        to: Some("2026-02-03".into()),
    }
}

fn restore() -> Restore {
    Restore {
        key: MARK.into(),
        off: true,
        next: Some("2026-02-03".into()),
    }
}

fn all_changes() -> Vec<Change> {
    vec![
        Change::ProjectSave(new_project()),
        Change::ProjectStatus(status()),
        Change::InvoiceCreate(invoice()),
        Change::InvoicePaid(paid()),
        Change::InvoiceDoc {
            no: "INV-001".into(),
        },
        Change::SubscriptionRestore(restore()),
        Change::SubscriptionOff(SwitchOff {
            key: MARK.into(),
            live: true,
        }),
        Change::SubscriptionFind(crate::FindAnswer {
            key: MARK.into(),
            mine: true,
        }),
        Change::SubscriptionSave(crate::edit_tests::new_sub()),
        Change::OpCategory(crate::edit_tests::category()),
        Change::OpNote(crate::edit_tests::note()),
        Change::OpTag(crate::edit_tests::tag()),
        Change::OpRefund(crate::edit_tests::refund()),
        Change::DebtAdd(crate::edit_tests::debt()),
        Change::DebtBack(crate::DebtBack {
            key: MARK.into(),
            back: true,
        }),
        Change::CashAdd(crate::edit_tests::cash()),
        Change::OpDelete { op: "a1".into() },
        Change::BankSync {},
        Change::Undo {
            of: "ab".repeat(16),
        },
    ]
}

fn order(change: Change) -> Order {
    Order { id: ORDER, change }
}

fn undo() -> Order {
    order(Change::Undo { of: "0".repeat(32) })
}

/// Кошторис, що не вміщається в один кадр.
fn big_project() -> Order {
    let mut draft = old_project();
    draft.rows = (0..100)
        .map(|i| RowDraft {
            id: Some(format!("r{i}")),
            task: Some("ж".repeat(120)),
            note: Some("ж".repeat(300)),
            ..row()
        })
        .collect();
    order(Change::ProjectSave(draft))
}

fn receipt() -> Receipt {
    Receipt {
        project: Some("p1".into()),
        mark: Some(MARK.into()),
        usd: Some(470.0),
        taxed: Some(498.2),
        uah: Some(22419.000000000004),
        invoice: Some("INV-002".into()),
        total: Some(498.2),
        ccy: Some(Ccy::Usd),
        count: Some(12),
    }
}

fn done(doc: Option<Vec<u8>>) -> Outcome {
    Outcome::Done {
        receipt: receipt(),
        doc: doc.map(Zeroizing::new),
    }
}

fn answering(outcome: Outcome) -> Arc<FakeHost> {
    let host = FakeHost::ready(b"0123456789");
    *host.outcome.lock().unwrap() = Some(outcome);
    host
}

fn exchange(host: Arc<FakeHost>, sent: &Order) -> (Result<Outcome, Error>, Result<Served, Error>) {
    let (mut phone, mut mac) = pair_conns();
    let server = thread::spawn(move || handle(&mut mac, host.as_ref()));
    let got = send_change(&mut phone, &ID, &key(), sent);
    drop(phone);
    (got, server.join().unwrap())
}

#[test]
fn every_command_arrives() {
    for change in all_changes() {
        let sent = order(change);
        let host = answering(done(None));
        let (got, served) = exchange(host.clone(), &sent);
        assert_eq!(got, Ok(done(None)), "{sent:?}");
        assert_eq!(served, Ok(Served::Change));
        assert!(*host.changes.lock().unwrap() == [sent]);
        assert_eq!(host.snapshots(), 0);
    }
}

#[test]
fn project_in_many_frames_arrives() {
    let sent = big_project();
    assert!(serde_json::to_vec(&sent.change).unwrap().len() > MAX_PLAIN);
    let host = answering(done(None));
    let (got, served) = exchange(host.clone(), &sent);
    assert_eq!(got, Ok(done(None)));
    assert_eq!(served, Ok(Served::Change));
    assert!(*host.changes.lock().unwrap() == [sent]);
}

#[test]
fn every_answer_arrives() {
    let doc: Vec<u8> = (0..MAX_DOC).map(|i| (i % 251) as u8).collect();
    let refusals = [
        Refusal::Changed,
        Refusal::NumberTaken("INV-007".into()),
        Refusal::Missing,
        Refusal::Invalid("rows.task".into()),
        Refusal::NotSaved,
        Refusal::NotReady,
    ];
    let cases = [
        done(None),
        done(Some(vec![1])),
        done(Some(doc)),
        Outcome::Revoked,
        Outcome::Off,
        Outcome::NoAnswer,
    ]
    .into_iter()
    .chain(refusals.map(Outcome::Refused));
    let copy = |o: &Outcome| match o {
        Outcome::Done { receipt, doc } => Outcome::Done {
            receipt: receipt.clone(),
            doc: doc.clone(),
        },
        Outcome::Refused(r) => Outcome::Refused(r.clone()),
        Outcome::Revoked => Outcome::Revoked,
        Outcome::Off => Outcome::Off,
        Outcome::NoAnswer => Outcome::NoAnswer,
    };
    for want in cases {
        let (got, served) = exchange(answering(copy(&want)), &undo());
        let outcome = if want == Outcome::Revoked {
            Served::Revoked
        } else {
            Served::Change
        };
        assert!(got == Ok(want), "{got:?}");
        assert_eq!(served, Ok(outcome));
    }
}

/// Довжини кадрів на дроті разом із заголовками.
fn frame_ends(mut wire: &[u8]) -> Vec<usize> {
    let total = wire.len();
    let mut ends = Vec::new();
    while !wire.is_empty() {
        read_frame(&mut wire).unwrap();
        ends.push(total - wire.len());
    }
    ends
}

#[test]
fn cut_after_every_frame() {
    let sent = big_project();
    let doc = vec![7; MAX_PLAIN * 2];
    // Чистий обмін: межі кадрів обох боків.
    let (phone, mac) = pair_conns();
    let server = serve(mac, answering(done(Some(doc.clone()))), short_limits());
    let mut tap = Tap::new(phone);
    let got = send_change(&mut tap, &ID, &key(), &sent);
    assert_eq!(got, Ok(done(Some(doc.clone()))));
    let out = frame_ends(&tap.written);
    drop(tap);
    let back = frame_ends(&server.join().unwrap().1);
    // Вступ, рукостискання й щонайменше два кадри команди.
    assert!(out.len() >= 4, "{out:?}");
    // Рукостискання й щонайменше три кадри відповіді.
    assert!(back.len() >= 4, "{back:?}");

    // Обрив на боці телефона: жодна неповна команда не доходить до `change`.
    for &left in &out[..out.len() - 1] {
        let (phone, mac) = pair_conns();
        let host = answering(done(None));
        let server = serve(mac, host.clone(), short_limits());
        let mut cut = Cut { inner: phone, left };
        let got = send_change(&mut cut, &ID, &key(), &sent);
        drop(cut);
        assert_eq!(got, Err(Error::Closed), "після {left} байт");
        assert!(server.join().unwrap().0.is_err());
        assert!(host.changes.lock().unwrap().is_empty());
    }

    // Обрив відповіді: команда застосована, а телефон не бачить «зроблено».
    for &left in &back[..back.len() - 1] {
        let (mut phone, mac) = pair_conns();
        let cut = Cut { inner: mac, left };
        let server = serve(cut, answering(done(Some(doc.clone()))), short_limits());
        let got = send_change(&mut phone, &ID, &key(), &sent);
        drop(phone);
        assert_eq!(got, Err(Error::Closed), "після {left} байт");
        assert!(server.join().unwrap().0.is_err());
    }
}

/// Перший кадр команди; JSON іде наступними.
fn head(kind: u8, len: usize) -> Vec<u8> {
    let mut m = vec![2, kind];
    m.extend_from_slice(&ORDER);
    m.extend_from_slice(&u32::try_from(len).unwrap().to_be_bytes());
    m
}

/// Телефон із чужою поведінкою: довільні кадри. Повертає відповідь Mac, якщо є.
fn raw(frames: Vec<Vec<u8>>) -> (Result<Served, Error>, Option<Vec<u8>>, usize) {
    let host = FakeHost::ready(b"0123456789");
    let (mut phone, mac) = pair_conns();
    let server = serve(mac, host.clone(), short_limits());
    let intro = hello(KIND_SESSION, &ID);
    crate::write_frame(&mut phone, &intro).unwrap();
    let mut ch = Channel::initiate(&mut phone, &key(), &intro).unwrap();
    for f in frames {
        if ch.send(&f).is_err() {
            break;
        }
    }
    let reply = ch.recv().ok();
    let served = server.join().unwrap().0;
    let changes = host.changes.lock().unwrap().len();
    (served, reply, changes)
}

fn whole(kind: u8, json: &[u8]) -> Vec<Vec<u8>> {
    let mut frames = vec![head(kind, json.len())];
    frames.extend(json.chunks(MAX_PLAIN).map(<[u8]>::to_vec));
    frames
}

fn refused(field: &str) -> Vec<u8> {
    let mut m = vec![6, 4];
    m.extend_from_slice(field.as_bytes());
    m
}

#[test]
fn extra_and_repeated_fields_are_refused() {
    let of = "0".repeat(32);
    let project = serde_json::to_string(&Change::ProjectSave(new_project())).unwrap();
    let cases = [
        (0, format!(r#"{{"undo":{{"of":"{of}","more":1}}}}"#)),
        (0, format!(r#"{{"undo":{{"of":"{of}","of":"{of}"}}}}"#)),
        (
            0,
            format!(r#"{{"undo":{{"of":"{of}"}},"undo":{{"of":"{of}"}}}}"#),
        ),
        (0, format!(r#"{{"undo":{{"of":"{of}"}},"more":1}}"#)),
        (0, format!(r#"{{"undo":{{"of":"{of}"}}}} {{}}"#)),
        (0, r#"{"project_delete":{"id":"p1"}}"#.to_string()),
        (0, r#"{"invoice_doc":{"no":"1","more":1}}"#.to_string()),
        (0, r#"{"invoice_doc":{}}"#.to_string()),
        (0, "не JSON".to_string()),
        (1, project.replace(r#""kind":"#, r#""more":1,"kind":"#)),
        (1, project.replace(r#""kind":"#, r#""kind":"x","kind":"#)),
        (1, project.replace(r#""tax":"#, r#""more":1,"tax":"#)),
        (1, project.replace(r#""tax":6.0"#, r#""tax":null"#)),
        (1, project.replace(r#""tax":6.0"#, r#""tax":1e999"#)),
    ];
    for (kind, json) in cases {
        let (served, reply, changes) = raw(whole(kind, json.as_bytes()));
        assert_eq!(served, Ok(Served::Change), "{json}");
        assert_eq!(reply, Some(refused("command")), "{json}");
        assert_eq!(changes, 0);
    }
}

#[test]
fn mac_checks_before_host() {
    let json = br#"{"undo":{"of":"zz"}}"#;
    let (served, reply, changes) = raw(whole(0, json));
    assert_eq!(served, Ok(Served::Change));
    assert_eq!(reply, Some(refused("of")));
    assert_eq!(changes, 0);
}

#[test]
fn command_lengths() {
    // Рівно на межі: пробіли після JSON дозволені й добивають довжину.
    for (kind, change, max) in [
        (0, undo().change, MAX_CHANGE),
        (1, Change::ProjectSave(new_project()), MAX_PROJECT),
    ] {
        let mut json = serde_json::to_vec(&change).unwrap();
        json.resize(max, b' ');
        let (served, reply, changes) = raw(whole(kind, &json));
        assert_eq!(served, Ok(Served::Change), "{max}");
        assert_eq!(reply, Some(vec![7]));
        assert_eq!(changes, 1);
    }
    let bad = |frames, want: Error| {
        let (served, reply, changes) = raw(frames);
        assert_eq!(served, Err(want));
        assert_eq!((reply, changes), (None, 0));
    };
    // Досить першого кадру: пам'ять під решту ще не виділена.
    bad(vec![head(0, MAX_CHANGE + 1)], Error::TooLarge);
    bad(vec![head(1, MAX_PROJECT + 1)], Error::TooLarge);
    bad(vec![head(0, u32::MAX as usize)], Error::TooLarge);
    bad(vec![head(2, 1)], Error::Protocol);
    bad(vec![head(0, 0)], Error::Protocol);
    bad(vec![head(0, 1), b"{}".to_vec()], Error::Protocol);
    bad(vec![head(0, 4), vec![]], Error::Protocol);
    bad(
        vec![head(0, 4), b"{".to_vec(), b"1234".to_vec()],
        Error::Protocol,
    );
    // JSON у першому кадрі та закороткий заголовок.
    bad(vec![[head(0, 2), b"{}".to_vec()].concat()], Error::Protocol);
    bad(vec![head(0, 4)[..21].to_vec()], Error::Protocol);
    bad(vec![vec![2]], Error::Protocol);
    bad(vec![vec![9, 0, 1]], Error::Protocol);
}

#[test]
fn kind_must_match_command() {
    let project = serde_json::to_vec(&Change::ProjectSave(new_project())).unwrap();
    let other = serde_json::to_vec(&undo().change).unwrap();
    for frames in [whole(0, &project), whole(1, &other)] {
        let (served, reply, changes) = raw(frames);
        assert_eq!(served, Err(Error::Protocol));
        assert_eq!((reply, changes), (None, 0));
    }
}

#[test]
fn oversized_answer_is_not_started() {
    let long = "x".repeat(MAX_CHANGE);
    let cases = [
        (done(Some(vec![0; MAX_DOC + 1])), Error::TooLarge),
        (
            Outcome::Done {
                receipt: Receipt {
                    invoice: Some(long),
                    ..receipt()
                },
                doc: None,
            },
            Error::TooLarge,
        ),
        (
            Outcome::Refused(Refusal::Invalid("x".repeat(201))),
            Error::TooLarge,
        ),
        (
            Outcome::Refused(Refusal::NumberTaken("1\n".into())),
            Error::Protocol,
        ),
    ];
    for (outcome, want) in cases {
        let (mut phone, mac) = pair_conns();
        let server = serve(mac, answering(outcome), short_limits());
        let got = send_change(&mut phone, &ID, &key(), &undo());
        drop(phone);
        let (served, written) = server.join().unwrap();
        assert_eq!(got, Err(Error::Closed));
        assert_eq!(served, Err(want));
        // Лише рукостискання.
        assert_eq!(written.len(), 2 + 48);
    }
}

/// Mac із чужою поведінкою: приймає команду й шле що завгодно. Обидва кадри
/// дочитує: закрившись після першого, він обірвав би ще відправлення.
fn hostile(messages: Vec<Vec<u8>>) -> Result<Outcome, Error> {
    let (mut phone, mut mac) = pair_conns();
    let server = thread::spawn(move || {
        let intro = read_frame(&mut mac).unwrap();
        let mut ch = Channel::respond(&mut mac, &key(), &intro).unwrap();
        ch.recv().unwrap();
        ch.recv().unwrap();
        for m in messages {
            if ch.send(&m).is_err() {
                break;
            }
        }
    });
    let got = send_change(&mut phone, &ID, &key(), &undo());
    drop(phone);
    server.join().unwrap();
    got
}

fn done_head(receipt: usize, doc: usize, body: &[u8]) -> Vec<u8> {
    let mut m = vec![5];
    for len in [receipt, doc] {
        m.extend_from_slice(&u32::try_from(len).unwrap().to_be_bytes());
    }
    m.extend_from_slice(body);
    m
}

#[test]
fn phone_distrusts_the_answer() {
    // Новіший Mac: незнайоме поле квитанції не заважає.
    let json = br#"{"invoice":"INV-1","fresh":[1]}"#;
    assert_eq!(
        hostile(vec![done_head(json.len(), 0, json)]),
        Ok(Outcome::Done {
            receipt: Receipt {
                invoice: Some("INV-1".into()),
                ..Receipt::default()
            },
            doc: None,
        })
    );
    let too_large = [
        done_head(MAX_CHANGE + 1, 0, b"{"),
        done_head(2, MAX_DOC + 1, b"{}"),
        done_head(u32::MAX as usize, u32::MAX as usize, b""),
    ];
    for m in too_large {
        assert_eq!(hostile(vec![m]), Err(Error::TooLarge));
    }
    let mut long = vec![6, 4];
    long.extend_from_slice(&[b'x'; 201]);
    let broken = [
        vec![done_head(0, 0, b"")],
        vec![done_head(2, 0, b"{}x")],
        vec![done_head(2, 0, b"[x")],
        vec![done_head(4, 0, b"{"), vec![]],
        vec![done_head(2, 0, b"{"), b"}}".to_vec()],
        vec![vec![5, 0, 0]],
        vec![long],
        vec![refused("a\nb")],
        vec![refused("a\u{202e}b")],
        vec![vec![6, 4, 0xff]],
        vec![vec![6, 0]],
        vec![vec![6, 7]],
        vec![vec![6]],
        vec![vec![6, 1, b'x']],
        vec![vec![2, 0]],
        vec![vec![7, 0]],
        vec![vec![8, 0]],
        vec![vec![1, 0, 0, 0, 0, 1, 9]],
        vec![vec![3]],
        vec![vec![]],
    ];
    for m in broken {
        let case = format!("{m:?}");
        assert_eq!(hostile(m), Err(Error::Protocol), "{case}");
    }
    let mut limit = vec![6, 4];
    limit.extend_from_slice(&[b'x'; 200]);
    assert_eq!(
        hostile(vec![limit]),
        Ok(Outcome::Refused(Refusal::Invalid("x".repeat(200))))
    );
    assert_eq!(hostile(vec![done_head(2, 1, b"{}")]), Err(Error::Closed));
}

#[test]
fn revoked_phone_changes_nothing() {
    let mut host = FakeHost::new(Answer::NotReady);
    host.revoked = true;
    let host = Arc::new(host);
    let (got, served) = exchange(host.clone(), &big_project());
    assert_eq!(got, Ok(Outcome::Revoked));
    assert_eq!(served, Ok(Served::Revoked));
    assert!(host.changes.lock().unwrap().is_empty());
}

#[test]
fn revoked_between_frames() {
    let host = FakeHost::ready(b"0123456789");
    let (mut phone, mac) = pair_conns();
    let server = serve(mac, host.clone(), short_limits());
    let intro = hello(KIND_SESSION, &ID);
    crate::write_frame(&mut phone, &intro).unwrap();
    let mut ch = Channel::initiate(&mut phone, &key(), &intro).unwrap();
    let json = serde_json::to_vec(&undo().change).unwrap();
    let (start, rest) = json.split_at(5);
    ch.send(&head(0, json.len())).unwrap();
    ch.send(start).unwrap();
    // Команда ще не ціла, тож перевірка після неї мусить це побачити.
    host.revoked_now.store(true, Ordering::SeqCst);
    ch.send(rest).unwrap();
    assert_eq!(ch.recv(), Ok(vec![2]));
    assert_eq!(server.join().unwrap().0, Ok(Served::Revoked));
    assert!(host.changes.lock().unwrap().is_empty());
}

/// Відкликали, поки Mac застосовував: файл із реквізитами вже не йде.
#[test]
fn revoked_during_change_gets_no_document() {
    let host = answering(done(Some(b"UA".to_vec())));
    host.revoke_in_change.store(true, Ordering::SeqCst);
    let (got, served) = exchange(host.clone(), &undo());
    assert_eq!(got, Ok(Outcome::Revoked));
    assert_eq!(served, Ok(Served::Revoked));
    assert_eq!(host.changes.lock().unwrap().len(), 1);
}

/// До першого кадру Mac діє за коротким строком `hello`: великий кошторис у ньому
/// слабким зв'язком не встиг би.
#[test]
fn first_frame_does_not_grow_with_the_project() {
    let (phone, mac) = pair_conns();
    let server = serve(mac, answering(done(None)), short_limits());
    let mut tap = Tap::new(phone);
    assert_eq!(
        send_change(&mut tap, &ID, &key(), &big_project()),
        Ok(done(None))
    );
    let ends = frame_ends(&tap.written);
    drop(tap);
    server.join().unwrap().0.unwrap();
    // Вступ, рукостискання, а тоді заголовок: 2 байти довжини, 22 вмісту, 16 тега.
    assert_eq!(ends[2] - ends[1], 40);
}

#[test]
fn removed_phone_gets_nothing() {
    let mut host = FakeHost::new(Answer::NotReady);
    host.later = Some(Later::Gone);
    let host = Arc::new(host);
    let (got, served) = exchange(host.clone(), &undo());
    assert_eq!(got, Err(Error::Closed));
    assert_eq!(served, Err(Error::Unknown));
    assert!(host.changes.lock().unwrap().is_empty());
}

/// Host, що нічого не знає про зміни.
struct ReadOnly(Arc<FakeHost>);

impl Host for ReadOnly {
    fn device(&self, id: &Id) -> Option<Device> {
        self.0.device(id)
    }
    fn snapshot(&self, version: u16) -> SnapshotFor {
        self.0.snapshot(version)
    }
    fn invite(&self, id: &Id) -> Option<Secret> {
        self.0.invite(id)
    }
    fn burn_invite(&self, id: &Id) -> bool {
        self.0.burn_invite(id)
    }
    fn next_code(&self, id: &Id, tries: u8) -> Option<String> {
        self.0.next_code(id, tries)
    }
    fn save_device(&self, invite: &Id, id: &Id, key: &Secret) -> bool {
        self.0.save_device(invite, id, key)
    }
}

#[test]
fn default_host_is_off() {
    let inner = FakeHost::ready(b"0123456789");
    let host = ReadOnly(inner.clone());
    let (mut phone, mut mac) = pair_conns();
    let server = thread::spawn(move || handle(&mut mac, &host));
    let got = send_change(&mut phone, &ID, &key(), &undo());
    drop(phone);
    assert_eq!(got, Ok(Outcome::Off));
    assert_eq!(server.join().unwrap(), Ok(Served::Change));
    assert_eq!(inner.snapshots(), 0);
    assert_eq!(inner.burns(), 0);
    assert!(inner.saved().is_empty());
    assert!(inner.tries().is_empty());
}

#[test]
fn mac_that_only_reads_closes() {
    for sent in [undo(), big_project()] {
        let (mut phone, mut mac) = pair_conns();
        // Так поводиться Mac без змін: один кадр, «не запит» — і кінець.
        let server = thread::spawn(move || {
            let intro = read_frame(&mut mac).unwrap();
            let mut ch = Channel::respond(&mut mac, &key(), &intro).unwrap();
            ch.recv().unwrap();
        });
        let got = send_change(&mut phone, &ID, &key(), &sent);
        drop(phone);
        server.join().unwrap();
        assert_eq!(got, Err(Error::Closed));
    }
}

/// Відмова перед відправленням: жодного байта в мережу.
fn unsent(sent: &Order) -> Result<Outcome, Error> {
    let (phone, mut mac) = pair_conns();
    let mut tap = Tap::<TcpConn>::new(phone);
    let got = send_change(&mut tap, &ID, &key(), sent);
    assert!(tap.written.is_empty());
    drop(tap);
    let mut left = Vec::new();
    std::io::Read::read_to_end(&mut mac, &mut left).unwrap();
    assert!(left.is_empty());
    got
}

#[test]
fn phone_checks_before_sending() {
    let bad = order(Change::Undo { of: "1".into() });
    assert_eq!(
        unsent(&bad),
        Ok(Outcome::Refused(Refusal::Invalid("of".into())))
    );
    // Кожне поле в межах, а разом понад межу кадрів.
    let mut draft = invoice();
    draft.open = vec!["€".repeat(40); 50];
    draft.caddr = Some("€".repeat(300));
    draft.cname = Some("€".repeat(200));
    draft.agr = Some("€".repeat(200));
    assert_eq!(
        unsent(&order(Change::InvoiceCreate(draft))),
        Err(Error::TooLarge)
    );
    let mut draft = big_project();
    if let Change::ProjectSave(p) = &mut draft.change {
        for r in &mut p.rows {
            r.task = Some("€".repeat(120));
            r.note = Some("€".repeat(300));
        }
    }
    assert_eq!(unsent(&draft), Err(Error::TooLarge));
}

#[test]
fn json_names() {
    let json = |c: &Change| serde_json::to_string(c).unwrap();
    let names: Vec<String> = all_changes()
        .iter()
        .map(|c| json(c).split('"').nth(1).unwrap().to_string())
        .collect();
    assert_eq!(
        names,
        [
            "project_save",
            "project_status",
            "invoice_create",
            "invoice_paid",
            "invoice_doc",
            "subscription_restore",
            "subscription_off",
            "subscription_find",
            "subscription_save",
            "op_category",
            "op_note",
            "op_tag",
            "op_refund",
            "debt_add",
            "debt_back",
            "cash_add",
            "op_delete",
            "bank_sync",
            "undo"
        ]
    );
    assert!(json(&Change::ProjectStatus(status())).contains(r#""was":"active","to":"paid""#));
    assert!(json(&Change::ProjectSave(new_project())).contains(r#""unit":"d""#));
    let inv = json(&Change::InvoiceCreate(invoice()));
    for part in [
        r#""ccy":"EUR""#,
        r#""format":"act_both""#,
        r#""prices":"with_tax""#,
    ] {
        assert!(inv.contains(part), "{inv}");
    }
    let formats = [
        (Format::ActBoth, "act_both"),
        (Format::Both, "both"),
        (Format::ActEn, "act_en"),
        (Format::En, "en"),
        (Format::ActUa, "act_ua"),
        (Format::Ua, "ua"),
    ];
    for (format, code) in formats {
        assert_eq!(
            serde_json::to_string(&format).unwrap(),
            format!("\"{code}\"")
        );
    }
    assert_eq!(serde_json::to_string(&Unit::Units).unwrap(), "\"u\"");
    assert_eq!(serde_json::to_string(&Status::Done).unwrap(), "\"done\"");
    assert_eq!(serde_json::to_string(&Ccy::Uah).unwrap(), "\"UAH\"");
    assert_eq!(serde_json::to_string(&Prices::Net).unwrap(), "\"net\"");
}

fn verdict(change: Change) -> Option<String> {
    match order(change).check() {
        Ok(()) => None,
        Err(Refusal::Invalid(field)) => Some(field),
        Err(other) => panic!("{other:?}"),
    }
}

fn project(edit: impl FnOnce(&mut ProjectDraft)) -> Option<String> {
    let mut p = new_project();
    edit(&mut p);
    verdict(Change::ProjectSave(p))
}

fn existing(edit: impl FnOnce(&mut ProjectDraft)) -> Option<String> {
    let mut p = old_project();
    edit(&mut p);
    verdict(Change::ProjectSave(p))
}

fn inv(edit: impl FnOnce(&mut InvoiceDraft)) -> Option<String> {
    let mut i = invoice();
    edit(&mut i);
    verdict(Change::InvoiceCreate(i))
}

fn some(field: &str) -> Option<String> {
    Some(field.to_string())
}

/// Задати поле рядком довжини `len` у знаках UTF-16.
type Text = (&'static str, usize, fn(String) -> Option<String>);

#[test]
fn text_limits() {
    let cases: [Text; 17] = [
        ("client", 120, |s| project(|p| p.client = Some(s))),
        ("name", 120, |s| project(|p| p.name = Some(s))),
        ("rows.task", 120, |s| project(|p| p.rows[0].task = Some(s))),
        ("rows.kind", 60, |s| project(|p| p.rows[0].kind = s)),
        ("rows.note", 300, |s| project(|p| p.rows[0].note = Some(s))),
        ("rows.id", 64, |s| project(|p| p.rows[0].id = Some(s))),
        ("id", 64, |s| existing(|p| p.id = Some(s))),
        ("project", 64, |s| inv(|i| i.project = s)),
        ("no", 40, |s| inv(|i| i.no = s)),
        ("open", 40, |s| inv(|i| i.open = vec![s])),
        ("profile", 120, |s| inv(|i| i.profile = s)),
        ("cname", 200, |s| inv(|i| i.cname = Some(s))),
        ("creg", 80, |s| inv(|i| i.creg = Some(s))),
        ("caddr", 300, |s| inv(|i| i.caddr = Some(s))),
        ("agr", 200, |s| inv(|i| i.agr = Some(s))),
        ("agrd", 40, |s| inv(|i| i.agrd = Some(s))),
        ("no", 40, |s| verdict(Change::InvoiceDoc { no: s })),
    ];
    for (field, max, set) in cases {
        assert_eq!(set("ж".repeat(max)), None, "{field}");
        assert_eq!(set("ж".repeat(max + 1)), some(field), "{field}");
        // Емодзі — два знаки UTF-16, як `length` у JS.
        assert_eq!(set("😀".repeat(max / 2)), None, "{field}");
        assert_eq!(set("😀".repeat(max / 2 + 1)), some(field), "{field}");
        for bad in [
            " a",
            "a ",
            "\u{a0}a",
            "a\u{feff}",
            "a\nb",
            "a\tb",
            "a\0",
            "a\u{7f}",
            "a\u{85}b",
            "a\u{61c}b",
            "a\u{200e}b",
            "a\u{200f}b",
            "a\u{2028}b",
            "a\u{2029}b",
            "a\u{202a}",
            "a\u{202e}b",
            "a\u{2066}b",
            "a\u{2069}",
        ] {
            assert_eq!(set(bad.to_string()), some(field), "{field} {bad:?}");
        }
    }
    assert_eq!(
        verdict(Change::InvoicePaid(PaidChange {
            no: "ж".repeat(41),
            ..paid()
        })),
        some("no")
    );
}

#[test]
fn empty_texts() {
    let empty = String::new;
    assert_eq!(project(|p| p.client = Some(empty())), some("client"));
    assert_eq!(project(|p| p.name = Some(empty())), some("name"));
    assert_eq!(
        project(|p| p.rows[0].task = Some(empty())),
        some("rows.task")
    );
    assert_eq!(project(|p| p.rows[0].kind = empty()), some("rows.kind"));
    assert_eq!(project(|p| p.rows[0].id = Some(empty())), some("rows.id"));
    assert_eq!(project(|p| p.rows[0].note = Some(empty())), None);
    assert_eq!(existing(|p| p.id = Some(empty())), some("id"));
    assert_eq!(inv(|i| i.project = empty()), some("project"));
    assert_eq!(inv(|i| i.no = empty()), some("no"));
    assert_eq!(inv(|i| i.open = vec![empty()]), some("open"));
    assert_eq!(inv(|i| i.profile = empty()), some("profile"));
    assert_eq!(inv(|i| i.cname = Some(empty())), some("cname"));
    for edit in [
        (|i: &mut InvoiceDraft| i.creg = Some(String::new())) as fn(&mut InvoiceDraft),
        |i| i.caddr = Some(String::new()),
        |i| i.agr = Some(String::new()),
        |i| i.agrd = Some(String::new()),
        |i| {
            i.cname = None;
            i.creg = None;
            i.caddr = None;
        },
    ] {
        assert_eq!(inv(edit), None);
    }
}

#[test]
fn number_limits() {
    type Num = (&'static str, f64, fn(f64) -> Option<String>);
    let cases: [Num; 7] = [
        ("rate", 100_000.0, |v| project(|p| p.rate = v)),
        ("tax", 100.0, |v| project(|p| p.tax = v)),
        ("usd", 10_000.0, |v| project(|p| p.usd = v)),
        ("rows.rate", 100_000.0, |v| project(|p| p.rows[0].rate = v)),
        ("rows.days", 3_650.0, |v| project(|p| p.rows[0].days = v)),
        ("rows.ot", 3_650.0, |v| project(|p| p.rows[0].ot = v)),
        ("rows.ind", 10_000_000.0, |v| project(|p| p.rows[0].ind = v)),
    ];
    for (field, max, set) in cases {
        // Окремі витрати бувають і від'ємними — див. `negative_extra_costs`.
        let min_bad = (field != "rows.ind").then_some(-0.001);
        for ok in [0.0, 1.005, max] {
            assert_eq!(set(ok), None, "{field} {ok}");
        }
        for bad in [
            Some(max + 0.001),
            min_bad,
            Some(f64::NAN),
            Some(f64::INFINITY),
            Some(f64::NEG_INFINITY),
        ]
        .into_iter()
        .flatten()
        {
            assert_eq!(set(bad), some(field), "{field} {bad}");
        }
    }
    assert_eq!(
        project(|p| {
            p.rows[0].unit = Unit::Units;
            p.rows[0].ot = 0.0;
        }),
        None
    );
    assert_eq!(project(|p| p.rows[0].unit = Unit::Units), some("rows.ot"));
}

#[test]
fn negative_extra_costs() {
    let ind = |v: f64| project(|p| p.rows[0].ind = v);
    for ok in [-10_000_000.0, -1.005, -0.0, 10_000_000.0] {
        assert_eq!(ind(ok), None, "{ok}");
    }
    for bad in [-10_000_000.001, 10_000_000.001] {
        assert_eq!(ind(bad), some("rows.ind"), "{bad}");
    }
}

#[test]
fn the_euro_rate_goes_only_with_a_euro_invoice() {
    let check = |ccy, eur| {
        let change = Change::InvoiceCreate(InvoiceDraft {
            ccy,
            eur,
            ..invoice()
        });
        order(change).check()
    };
    let wrong = Err(Refusal::Invalid("eur".into()));
    for ok in [0.2, 0.8889, 5.0] {
        assert_eq!(check(Ccy::Eur, Some(ok)), Ok(()), "{ok}");
        assert_eq!(check(Ccy::Usd, Some(ok)), wrong, "{ok}");
    }
    for bad in [0.0, -0.8889, 0.19, 5.1, f64::NAN, f64::INFINITY] {
        assert_eq!(check(Ccy::Eur, Some(bad)), wrong, "{bad}");
    }
    assert_eq!(check(Ccy::Eur, None), wrong);
    assert_eq!(check(Ccy::Uah, None), Ok(()));
}

#[test]
fn project_rules() {
    assert_eq!(project(|_| {}), None);
    assert_eq!(existing(|_| {}), None);
    // `id` і `mark` — лише разом.
    assert_eq!(project(|p| p.mark = Some(MARK.into())), some("mark"));
    assert_eq!(existing(|p| p.mark = None), some("mark"));
    for bad in ["0123456789abcde", "0123456789abcdef0", "0123456789abcdeg"] {
        assert_eq!(existing(|p| p.mark = Some(bad.into())), some("mark"));
        assert_eq!(inv(|i| i.mark = bad.into()), some("mark"));
    }
    // `null` — «без змін», а для нового нема чого лишати.
    assert_eq!(project(|p| p.client = None), some("client"));
    assert_eq!(project(|p| p.name = None), some("name"));
    assert_eq!(project(|p| p.rows[0].task = None), some("rows.task"));
    assert_eq!(project(|p| p.rows[0].note = None), None);
    assert_eq!(existing(|p| p.rows[0].task = None), None);
    assert_eq!(
        existing(|p| {
            p.rows[0].id = None;
            p.rows[0].task = None;
        }),
        some("rows.task")
    );
    assert_eq!(
        existing(|p| {
            p.rows[0].id = None;
            p.rows[0].note = None;
        }),
        None
    );
    // Порожній кошторис — лише новий.
    assert_eq!(project(|p| p.rows = Vec::new()), None);
    assert_eq!(existing(|p| p.rows = Vec::new()), some("rows"));
    let rows = |n: usize| {
        move |p: &mut ProjectDraft| {
            p.rows = (0..n)
                .map(|i| RowDraft {
                    id: Some(format!("r{i}")),
                    ..row()
                })
                .collect();
        }
    };
    assert_eq!(project(rows(100)), None);
    assert_eq!(project(rows(101)), some("rows"));
    assert_eq!(existing(|p| p.rows = vec![row(), row()]), some("rows.id"));
    // Нові рядки без `id` повторами не є.
    let new_row = || RowDraft { id: None, ..row() };
    assert_eq!(existing(|p| p.rows = vec![new_row(), new_row()]), None);
}

#[test]
fn status_and_paid_rules() {
    let st = |was, to, date: Option<&str>| {
        verdict(Change::ProjectStatus(StatusChange {
            was,
            to,
            date: date.map(String::from),
            ..status()
        }))
    };
    use Status::{Active, Done, Paid};
    assert_eq!(st(Active, Done, None), None);
    assert_eq!(st(Paid, Active, None), None);
    assert_eq!(st(Done, Paid, Some("2026-02-03")), None);
    assert_eq!(st(Done, Paid, None), some("date"));
    assert_eq!(st(Active, Done, Some("2026-02-03")), some("date"));
    for same in [Active, Done, Paid] {
        let date = (same == Paid).then_some("2026-02-03");
        assert_eq!(st(same, same, date), some("to"));
    }

    let pd = |was: Option<&str>, to: Option<&str>| {
        verdict(Change::InvoicePaid(PaidChange {
            was: was.map(String::from),
            to: to.map(String::from),
            ..paid()
        }))
    };
    let day = Some("2026-02-03");
    assert_eq!(pd(None, day), None);
    assert_eq!(pd(day, None), None);
    assert_eq!(pd(day, Some("2026-02-04")), None);
    assert_eq!(pd(None, None), some("to"));
    assert_eq!(pd(day, day), some("to"));
    assert_eq!(pd(Some("2026-02-30"), None), some("was"));
    assert_eq!(pd(None, Some("2026-13-01")), some("to"));
}

#[test]
fn subscription_rules() {
    let back = |edit: fn(&mut Restore)| {
        let mut r = restore();
        edit(&mut r);
        verdict(Change::SubscriptionRestore(r))
    };
    assert_eq!(back(|_| ()), None);
    assert_eq!(back(|r| r.off = false), None);
    // Вимкнена зі свіжими списаннями вертається й без дати, зупинена — ні.
    assert_eq!(back(|r| r.next = None), None);
    assert_eq!(back(|r| (r.off, r.next) = (false, None)), some("next"));
    assert_eq!(back(|r| r.next = Some("2026-02-30".into())), some("next"));
    for bad in [
        "",
        "0123456789abcde",
        "0123456789abcdeg",
        "0123456789ABCDEF",
    ] {
        let mut r = restore();
        r.key = bad.into();
        assert_eq!(verdict(Change::SubscriptionRestore(r)), some("key"));
        let off = |live| {
            Change::SubscriptionOff(SwitchOff {
                key: bad.into(),
                live,
            })
        };
        assert_eq!(
            (verdict(off(true)), verdict(off(false))),
            (some("key"), some("key"))
        );
    }
}

#[test]
fn dates_are_real() {
    let set = |d: &str| inv(|i| i.date = d.to_string());
    for ok in ["2026-01-31", "2028-02-29", "2000-02-29", "2026-12-31"] {
        assert_eq!(set(ok), None, "{ok}");
    }
    for bad in [
        "",
        "2026-02-29",
        "2100-02-29",
        "2026-04-31",
        "2026-00-01",
        "2026-13-01",
        "2026-01-00",
        "2026-01-32",
        "26-01-01",
        "2026-1-01",
        "2026/01/01",
        "01.01.2026",
        "2026-01-01 ",
        "2026-01-0١",
        "+026-01-01",
    ] {
        assert_eq!(set(bad), some("date"), "{bad}");
    }
    assert_eq!(
        verdict(Change::ProjectStatus(StatusChange {
            date: Some("2026-02-30".into()),
            ..status()
        })),
        some("date")
    );
}

#[test]
fn open_and_undo_rules() {
    assert_eq!(inv(|i| i.open = vec!["1".into(); 50]), None);
    assert_eq!(inv(|i| i.open = vec!["1".into(); 51]), some("open"));
    assert_eq!(inv(|i| i.open = Vec::new()), None);
    let of = |of: &str| verdict(Change::Undo { of: of.to_string() });
    assert_eq!(of(&"af09".repeat(8)), None);
    for bad in [
        "",
        &"a".repeat(31),
        &"a".repeat(33),
        &"g".repeat(32),
        &"A".repeat(32),
    ] {
        assert_eq!(of(bad), some("of"));
    }
}

#[test]
fn debug_hides_content() {
    let mut p = old_project();
    p.client = Some("Вигаданий".into());
    p.name = Some("Ролик".into());
    let mut texts: Vec<String> = all_changes()
        .into_iter()
        .flat_map(|c| [format!("{c:?}"), format!("{:?}", order(c))])
        .collect();
    texts.extend([
        format!("{p:?}"),
        format!("{:?}", row()),
        format!("{:?}", status()),
        format!("{:?}", invoice()),
        format!("{:?}", paid()),
        format!("{:?}", receipt()),
        format!("{:?}", done(Some(b"secret".to_vec()))),
        format!("{:?}", Refusal::NumberTaken("INV-007".into())),
        format!("{:?}", Outcome::Refused(Refusal::Invalid("cname".into()))),
    ]);
    for text in texts {
        for secret in [
            "Вигад",
            "Ролик",
            "Монтаж",
            "нотатка",
            "ACME",
            "Основний",
            "INV",
            "p1",
            MARK,
            "2026",
            "300",
            "470",
            "498",
            "22419",
            "secret",
            "115, 101",
            "cname",
            "abab",
        ] {
            assert!(!text.contains(secret), "{text}");
        }
    }
}

#[test]
fn drafts_and_copy_do_not_mix() {
    // Довша за мінімальну копію, щоб підробка дійшла до розшифрування.
    let text = b"draft of a new project";
    let drafts = seal_drafts(&key(), text).unwrap();
    assert_eq!(drafts.get(..4), Some(&b"GRD1"[..]));
    assert_eq!(open_drafts(&key(), &drafts), Ok(text.to_vec()));
    let copy = seal(&key(), 5, b"copy").unwrap();
    assert_eq!(open(&key(), &drafts), Err(Error::Protocol));
    assert_eq!(open_drafts(&key(), &copy), Err(Error::Protocol));
    // Переписаний заголовок не допомагає: він входить у тег.
    let mut forged = drafts.clone();
    forged.splice(..4, *b"GRV1");
    assert_eq!(open(&key(), &forged), Err(Error::Crypto));
    let mut forged = copy.clone();
    forged.splice(..4, *b"GRD1");
    assert_eq!(open_drafts(&key(), &forged), Err(Error::Crypto));

    let other = Secret::from_bytes([1; 32]);
    assert_eq!(open_drafts(&other, &drafts), Err(Error::Crypto));
    for pos in 4..drafts.len() {
        let mut bad = drafts.clone();
        bad[pos] ^= 1;
        assert_eq!(open_drafts(&key(), &bad), Err(Error::Crypto), "{pos}");
    }
    for len in 0..44 {
        assert_eq!(open_drafts(&key(), &drafts[..len]), Err(Error::Protocol));
    }
    assert_ne!(seal_drafts(&key(), text), Ok(drafts));
    let big = vec![0; MAX_SNAPSHOT];
    let sealed = seal_drafts(&key(), &big).unwrap();
    assert!(open_drafts(&key(), &sealed) == Ok(big));
    assert_eq!(
        seal_drafts(&key(), &vec![0; MAX_SNAPSHOT + 1]),
        Err(Error::TooLarge)
    );
    let mut over = sealed;
    over.push(0);
    assert_eq!(open_drafts(&key(), &over), Err(Error::TooLarge));
}
