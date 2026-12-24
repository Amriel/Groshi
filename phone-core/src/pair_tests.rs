//! Атаки на підключення: запрошення, шість цифр, посередник і обриви.

use std::io::{ErrorKind, Read};
use std::net::SocketAddr;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::pair::{code, commit, digits, pair_with};
use crate::server::{handle, handle_with, handle_with_nonce};
use crate::session::{fetch, hello, Channel, Limits, KIND_PAIR};
use crate::testkit::*;
use crate::{
    pair, read_frame, write_frame, Conn, Error, Id, Invite, Reply, Secret, Served, TcpConn,
};

const NP: [u8; 32] = [1; 32];

fn invite() -> Invite {
    invite_for(INVITE_ID)
}

fn invite_for(id: Id) -> Invite {
    Invite {
        id,
        secret: invite_secret(),
        addr: "100.64.0.1:47613".parse().unwrap(),
    }
}

type Stored = Option<(Id, [u8; 32])>;

struct Phone {
    got: Result<(), Error>,
    shown: Option<String>,
    stored: Stored,
}

/// Чесний телефон. Показаний код іде в `screen`, звідки його «вводять» на Mac.
fn phone<C: Conn>(conn: &mut C, screen: Sender<String>, store_ok: bool, limits: &Limits) -> Phone {
    phone_with(invite(), conn, screen, store_ok, limits)
}

fn phone_with<C: Conn>(
    invite: Invite,
    conn: &mut C,
    screen: Sender<String>,
    store_ok: bool,
    limits: &Limits,
) -> Phone {
    let mut shown = None;
    let mut stored = None;
    let got = pair_with(
        conn,
        invite,
        |code| {
            shown = Some(code.to_owned());
            // Mac міг уже піти: тоді вводити нікому.
            let _ = screen.send(code.to_owned());
        },
        |id, key| {
            stored = Some((*id, *key.expose()));
            store_ok
        },
        NP,
        limits,
    );
    Phone { got, shown, stored }
}

struct Run {
    phone: Phone,
    mac: Result<Served, Error>,
    mac_written: Vec<u8>,
}

fn attempt(host: &Arc<FakeHost>, store_ok: bool) -> Run {
    let (mut conn, mac) = pair_conns();
    let (tx, rx) = channel();
    *host.screen.lock().unwrap() = Some(rx);
    let server = serve(mac, host.clone(), short_limits());
    let phone = phone(&mut conn, tx, store_ok, &short_limits());
    drop(conn);
    let (mac, mac_written) = server.join().unwrap();
    Run {
        phone,
        mac,
        mac_written,
    }
}

#[test]
fn happy_path() {
    let host = Arc::new(FakeHost::inviting());
    let (tx, rx) = channel();
    *host.screen.lock().unwrap() = Some(rx);
    let (mut conn, mut mac) = pair_conns();
    let server_host = host.clone();
    let server = thread::spawn(move || handle(&mut mac, server_host.as_ref()));
    let mut shown = Vec::new();
    let mut stored = None;
    let got = pair(
        &mut conn,
        invite(),
        |code| {
            shown.push(code.to_owned());
            tx.send(code.to_owned()).unwrap();
        },
        |id, key| {
            stored = Some((*id, *key.expose()));
            true
        },
    );
    drop(conn);
    assert_eq!(got, Ok(()));
    assert_eq!(server.join().unwrap(), Ok(Served::Paired));
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].len(), 6);
    assert!(shown[0].bytes().all(|b| b.is_ascii_digit()));
    assert_eq!(host.tries(), [3]);
    assert_eq!(host.burns(), 1);
    let (id, key) = stored.unwrap();
    assert_eq!(host.saved(), [(id, key)]);
    assert_eq!(*host.asked.lock().unwrap(), [INVITE_ID]);
    assert_eq!(*host.saved_for.lock().unwrap(), [INVITE_ID]);

    let (mut conn, mut mac) = pair_conns();
    let server = thread::spawn(move || handle(&mut mac, host.as_ref()));
    let got = fetch(&mut conn, &id, &Secret::from_bytes(key), 1);
    let data = b"0123456789".to_vec();
    assert_eq!(got, Ok(Reply::Snapshot { data, stale: false }));
    assert_eq!(server.join().unwrap(), Ok(Served::Snapshot));
}

/// Як `attempt`, але перед справжнім кодом Mac «вводить» задані рядки.
fn with_typos(typos: &[&str]) -> (Arc<FakeHost>, Run) {
    let host = Arc::new(FakeHost::inviting());
    host.codes
        .lock()
        .unwrap()
        .extend(typos.iter().map(|s| (*s).to_owned()));
    let run = attempt(&host, true);
    (host, run)
}

fn assert_denied(host: &FakeHost, run: &Run, tries: &[u8]) {
    assert_eq!(run.phone.got, Err(Error::Denied));
    assert_eq!(run.mac, Ok(Served::PairDenied));
    assert_eq!(host.tries(), tries);
    assert!(host.saved().is_empty());
    assert!(run.phone.stored.is_none());
}

#[test]
fn typo_then_right_code() {
    let (host, run) = with_typos(&["abc", ""]);
    assert_eq!(run.phone.got, Ok(()));
    assert_eq!(run.mac, Ok(Served::Paired));
    assert_eq!(host.tries(), [3, 2, 1]);
    assert_eq!(host.saved().len(), 1);
}

#[test]
fn spaces_in_code_are_ignored() {
    let host = Arc::new(FakeHost::inviting());
    let (mut conn, mac) = pair_conns();
    let (tx, rx) = channel::<String>();
    let (spaced_tx, spaced_rx) = channel();
    *host.screen.lock().unwrap() = Some(spaced_rx);
    let typist = thread::spawn(move || {
        let code = rx.recv().unwrap();
        let (a, b) = code.split_at(3);
        spaced_tx.send(format!(" {a}\u{a0}{b}\t\n")).unwrap();
    });
    let server = serve(mac, host.clone(), short_limits());
    let got = phone(&mut conn, tx, true, &short_limits()).got;
    drop(conn);
    typist.join().unwrap();
    assert_eq!(got, Ok(()));
    assert_eq!(server.join().unwrap().0, Ok(Served::Paired));
}

#[test]
fn three_wrong_codes_deny() {
    // Справжній код чекає в каналі четвертим, але четвертої спроби немає.
    let (host, run) = with_typos(&["a", "b", "c"]);
    assert_denied(&host, &run, &[3, 2, 1]);
}

#[test]
fn cancel_denies() {
    let host = Arc::new(FakeHost::inviting());
    let (mut conn, mac) = pair_conns();
    // Без екрана й черги `next_code` одразу дає `None`.
    let server = serve(mac, host.clone(), short_limits());
    let (tx, _rx) = channel();
    let got = phone(&mut conn, tx, true, &short_limits());
    let (mac, mac_written) = server.join().unwrap();
    let run = Run {
        phone: got,
        mac,
        mac_written,
    };
    assert_denied(&host, &run, &[3]);
}

#[test]
fn used_invite_refused() {
    let host = Arc::new(FakeHost::inviting());
    assert_eq!(attempt(&host, true).phone.got, Ok(()));
    let again = attempt(&host, true);
    assert_eq!(again.phone.got, Err(Error::Closed));
    assert_eq!(again.mac, Err(Error::Unknown));
    assert!(again.mac_written.is_empty());
    assert_eq!(host.saved().len(), 1);
}

#[test]
fn lost_burn_race_is_denied() {
    let mut host = FakeHost::inviting();
    host.burn_fails = true;
    let host = Arc::new(host);
    let run = attempt(&host, true);
    assert_eq!(run.mac, Err(Error::Denied));
    assert_eq!(run.phone.got, Err(Error::Closed));
    // Лише рукостискання, жодної зашифрованої відповіді.
    assert_eq!(run.mac_written.len(), 2 + 48);
    assert!(run.phone.shown.is_none());
}

const NEW_INVITE: Id = [6; 16];

/// Чужий сфотографував попередній QR і чекає на код, а Mac уже показує новий.
#[test]
fn replaced_invite_cannot_take_the_new_code() {
    let host = Arc::new(FakeHost::inviting());
    let (typed, screen) = channel();
    *host.screen.lock().unwrap() = Some(screen);

    let (mut old_conn, old_mac) = pair_conns();
    let old_server = serve(old_mac, host.clone(), short_limits());
    let old = thread::spawn(move || {
        // Його екрана Mac не бачить: цей код ніхто не перепише.
        let (nowhere, _unseen) = channel();
        phone(&mut old_conn, nowhere, true, &short_limits())
    });
    let start = Instant::now();
    while host.tries().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(1));
        thread::sleep(Duration::from_millis(5));
    }
    host.replace_invite(NEW_INVITE);

    let (mut conn, mac) = pair_conns();
    let server = serve(mac, host.clone(), short_limits());
    let got = phone_with(
        invite_for(NEW_INVITE),
        &mut conn,
        typed,
        true,
        &short_limits(),
    );
    drop(conn);

    assert_eq!(old.join().unwrap().got, Err(Error::Denied));
    assert_eq!(old_server.join().unwrap().0, Ok(Served::PairDenied));
    assert_eq!(got.got, Ok(()));
    assert_eq!(server.join().unwrap().0, Ok(Served::Paired));
    assert_eq!(host.saved(), [got.stored.unwrap()]);
    assert_eq!(*host.asked.lock().unwrap(), [INVITE_ID, NEW_INVITE]);
    assert_eq!(*host.saved_for.lock().unwrap(), [NEW_INVITE]);
}

/// Зразок для `Host`: замінений телефон дізнається про це, а не бачить мовчанку.
#[test]
fn replaced_phone_is_told_it_is_revoked() {
    let host = Arc::new(FakeHost::inviting());
    let old = attempt(&host, true).phone.stored.unwrap();
    host.replace_invite(NEW_INVITE);
    let (mut conn, mac) = pair_conns();
    let server = serve(mac, host.clone(), short_limits());
    let (typed, screen) = channel();
    *host.screen.lock().unwrap() = Some(screen);
    let new = phone_with(
        invite_for(NEW_INVITE),
        &mut conn,
        typed,
        true,
        &short_limits(),
    );
    drop(conn);
    assert_eq!(server.join().unwrap().0, Ok(Served::Paired));
    let new = new.stored.unwrap();

    let ask = |(id, key): (Id, [u8; 32])| {
        let (mut conn, mac) = pair_conns();
        let server = serve(mac, host.clone(), short_limits());
        let got = fetch(&mut conn, &id, &Secret::from_bytes(key), 1);
        drop(conn);
        server.join().unwrap().0.unwrap();
        got
    };
    assert_eq!(ask(old), Ok(Reply::Revoked));
    let data = b"0123456789".to_vec();
    assert_eq!(ask(new), Ok(Reply::Snapshot { data, stale: false }));
}

#[test]
fn replaced_invite_cannot_save_its_device() {
    let mut host = FakeHost::inviting();
    host.replace_after_code = Some(NEW_INVITE);
    let host = Arc::new(host);
    let run = attempt(&host, true);
    assert_denied(&host, &run, &[3]);
}

#[test]
fn unknown_invite_is_silent() {
    let host = FakeHost::ready(b"x");
    let run = attempt(&host, true);
    assert_eq!(run.mac, Err(Error::Unknown));
    assert!(run.mac_written.is_empty());
}

#[test]
fn wrong_secret_keeps_invite() {
    let host = Arc::new(FakeHost::inviting());
    let (mut conn, mac) = pair_conns();
    let server = serve(mac, host.clone(), short_limits());
    let mut wrong = invite();
    wrong.secret = Secret::from_bytes([12; 32]);
    let got = pair_with(
        &mut conn,
        wrong,
        |_| panic!("код без рукостискання"),
        |_, _| panic!("ключ без рукостискання"),
        NP,
        &short_limits(),
    );
    drop(conn);
    let (mac, written) = server.join().unwrap();
    assert_eq!(got, Err(Error::Closed));
    assert_eq!(mac, Err(Error::Crypto));
    assert!(written.is_empty());
    assert_eq!(host.burns(), 0);
    assert_eq!(attempt(&host, true).phone.got, Ok(()));
}

#[test]
fn empty_connection_keeps_invite() {
    let host = Arc::new(FakeHost::inviting());
    let (conn, mac) = pair_conns();
    let server = serve(mac, host.clone(), short_limits());
    drop(conn);
    assert_eq!(server.join().unwrap().0, Err(Error::Closed));
    assert_eq!(host.burns(), 0);
    assert_eq!(attempt(&host, true).phone.got, Ok(()));
}

/// Кадри, які чесний телефон надіслав у вдалому підключенні.
fn recorded_frames() -> Vec<Vec<u8>> {
    let host = Arc::new(FakeHost::inviting());
    let (conn, mac) = pair_conns();
    let (tx, rx) = channel();
    *host.screen.lock().unwrap() = Some(rx);
    let server = serve(mac, host, short_limits());
    let mut tap = Tap::new(conn);
    assert_eq!(phone(&mut tap, tx, true, &short_limits()).got, Ok(()));
    let mut sent = tap.written.as_slice();
    let mut frames = Vec::new();
    while !sent.is_empty() {
        frames.push(read_frame(&mut sent).unwrap());
    }
    drop(tap);
    assert_eq!(server.join().unwrap().0, Ok(Served::Paired));
    frames
}

#[test]
fn replayed_first_frame_keeps_invite() {
    let frames = recorded_frames();
    // Вступ і рукостискання, потім ще й записане зашифроване повідомлення.
    for (count, want) in [(2, Error::Closed), (3, Error::Crypto)] {
        let host = Arc::new(FakeHost::inviting());
        let (mut conn, mac) = pair_conns();
        let server = serve(mac, host.clone(), short_limits());
        for frame in &frames[..count] {
            write_frame(&mut conn, frame).unwrap();
        }
        // Повтор доходить до кінця рукостискання, тож тест не порожній.
        assert_eq!(read_frame(&mut conn).map(|f| f.len()), Ok(48));
        if count == 2 {
            drop(conn);
        }
        assert_eq!(server.join().unwrap().0, Err(want));
        assert_eq!(host.burns(), 0);
        assert_eq!(attempt(&host, true).phone.got, Ok(()));
    }
}

/// Телефон, зібраний вручну: знає секрет QR, але поводиться як заманеться.
fn rogue(
    host: &Arc<FakeHost>,
    script: impl FnOnce(&mut Channel<'_, TcpConn>),
) -> (Result<Served, Error>, Vec<u8>) {
    let (mut conn, mac) = pair_conns();
    let server = serve(mac, host.clone(), short_limits());
    let intro = hello(KIND_PAIR, &INVITE_ID);
    write_frame(&mut conn, &intro).unwrap();
    let mut ch = Channel::initiate(&mut conn, &invite_secret(), &intro).unwrap();
    script(&mut ch);
    drop(conn);
    server.join().unwrap()
}

fn message(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut m = vec![tag];
    m.extend_from_slice(body);
    m
}

#[test]
fn bad_first_message_burns() {
    let cases = [
        message(0x10, &[0; 31]),
        message(0x10, &[0; 33]),
        message(0x12, &[0; 32]),
        vec![],
    ];
    for first in cases {
        let host = Arc::new(FakeHost::inviting());
        let (mac, written) = rogue(&host, |ch| ch.send(&first).unwrap());
        assert_eq!(mac, Err(Error::Protocol));
        assert_eq!(written.len(), 2 + 48);
        assert_eq!(host.burns(), 1);
    }
}

#[test]
fn bad_reveal_denied() {
    let cases = [
        (message(0x12, &[9; 32]), Error::Crypto),
        (message(0x12, &[9; 31]), Error::Protocol),
    ];
    for (reveal, want) in cases {
        let host = Arc::new(FakeHost::inviting());
        let (mac, _) = rogue(&host, |ch| {
            ch.send(&message(0x10, &commit(&ch.hash(), &NP))).unwrap();
            ch.recv().unwrap();
            ch.send(&reveal).unwrap();
        });
        assert_eq!(mac, Err(want));
        assert!(host.tries().is_empty());
        assert!(host.saved().is_empty());
        assert_eq!(host.burns(), 1);
    }
}

#[test]
fn lost_confirmation_is_not_paired() {
    let host = Arc::new(FakeHost::inviting());
    let (tx, rx) = channel();
    *host.screen.lock().unwrap() = Some(rx);
    let (mac, _) = rogue(&host, |ch| {
        let hash = ch.hash();
        ch.send(&message(0x10, &commit(&hash, &NP))).unwrap();
        let reply = ch.recv().unwrap();
        let nm = <[u8; 32]>::try_from(&reply[1..]).unwrap();
        ch.send(&message(0x12, &NP)).unwrap();
        tx.send(code(&hash, &NP, &nm)).unwrap();
        // Ключ отримано, а `14` вже не буде.
        assert_eq!(ch.recv().unwrap().len(), 49);
    });
    assert_eq!(mac, Err(Error::Closed));
    assert_eq!(host.saved().len(), 1);
}

#[test]
fn store_failure_is_denied() {
    let host = Arc::new(FakeHost::inviting());
    let run = attempt(&host, false);
    assert_eq!(run.phone.got, Err(Error::Denied));
    assert_eq!(run.mac, Err(Error::Closed));
    assert_eq!(host.saved().len(), 1);
}

#[test]
fn save_failure_sends_no_key() {
    let mut host = FakeHost::inviting();
    host.save_fails = true;
    let host = Arc::new(host);
    let run = attempt(&host, true);
    assert_denied(&host, &run, &[3]);
    // Рукостискання, `11`+nm і однобайтова відмова `15`.
    assert_eq!(
        run.mac_written.len(),
        (2 + 48) + (2 + 33 + 16) + (2 + 1 + 16)
    );
}

#[test]
fn every_flipped_byte_never_pairs_differently() {
    // Коротший строк підключення: зіпсована довжина кадру чекає саме його.
    let limits = Limits {
        pair: Duration::from_millis(500),
        ..short_limits()
    };
    let run = move |at: Option<(Dir, usize, u8)>| {
        let host = Arc::new(FakeHost::inviting());
        let (tx, rx) = channel();
        *host.screen.lock().unwrap() = Some(rx);
        let (conn, mac) = pair_conns();
        let server = serve(mac, host.clone(), limits);
        let mut conn = Tap::new(Flip::new(conn, at));
        let phone = phone(&mut conn, tx, true, &limits);
        let sizes = (conn.written.len(), conn.read.len());
        drop(conn);
        let (mac, _) = server.join().unwrap();
        (phone, mac, host.saved(), sizes)
    };

    let (clean, mac, saved, (out, back)) = run(None);
    assert_eq!(clean.got, Ok(()));
    assert_eq!(mac, Ok(Served::Paired));
    assert_eq!(saved, [clean.stored.unwrap()]);
    assert!(out > 0 && back > 0);

    let mut cases = Vec::new();
    for (dir, len) in [(Dir::Write, out), (Dir::Read, back)] {
        for pos in 0..len {
            cases.extend([(dir, pos, 0x01), (dir, pos, 0x80)]);
        }
    }
    // Паралельно: кожен випадок має власні сокети, а чекання строків додалося б.
    thread::scope(|scope| {
        for part in cases.chunks(cases.len().div_ceil(8)) {
            scope.spawn(move || {
                for &(dir, pos, mask) in part {
                    let case = format!("{dir:?} {pos} {mask:#x}");
                    let (phone, mac, saved, _) = run(Some((dir, pos, mask)));
                    if let Some(stored) = phone.stored {
                        assert_eq!(saved, [stored], "{case}");
                    }
                    match dir {
                        // Усі байти телефона значущі: Mac не вважає його
                        // підключеним. Телефон після останнього з них уже `Ok`,
                        // але з тим самим ключем (перевірено вище).
                        Dir::Write => assert!(mac.is_err(), "{case}: {mac:?}"),
                        Dir::Read => assert!(phone.got.is_err(), "{case}: {:?}", phone.got),
                    }
                }
            });
        }
    });
}

// Паузи 700 мс лежать між `hello` (300 мс) і `pair` (1,5 с): за наслідком видно,
// який строк діяв у Mac.
const BETWEEN_LIMITS: Duration = Duration::from_millis(700);

#[test]
fn mac_holds_hello_limit_before_first_message() {
    let host = Arc::new(FakeHost::inviting());
    let (mac, _) = rogue(&host, |_| thread::sleep(BETWEEN_LIMITS));
    // Якби вже діяв `pair`, Mac дочекався б закриття й дав `Closed`.
    assert_eq!(mac, Err(Error::Io(ErrorKind::TimedOut)));
    assert_eq!(host.burns(), 0);
}

#[test]
fn mac_waits_pair_limit_after_first_message() {
    let host = Arc::new(FakeHost::inviting());
    let (mac, _) = rogue(&host, |ch| {
        ch.send(&message(0x10, &commit(&ch.hash(), &NP))).unwrap();
        ch.recv().unwrap();
        thread::sleep(BETWEEN_LIMITS);
        ch.send(&message(0x12, &NP)).unwrap();
        // Без екрана код не вводять: відмова доходить, бо з'єднання ще живе.
        assert_eq!(ch.recv(), Ok(vec![0x15]));
    });
    assert_eq!(mac, Ok(Served::PairDenied));
    assert_eq!(host.tries(), [3]);
}

#[test]
fn pair_limit_still_ends_the_wait() {
    // Верхня межа: і після `10` мовчання не триває безкінечно.
    let host = Arc::new(FakeHost::inviting());
    let start = Instant::now();
    let (mac, _) = rogue(&host, |ch| {
        ch.send(&message(0x10, &commit(&ch.hash(), &NP))).unwrap();
        ch.recv().unwrap();
        thread::sleep(Duration::from_millis(1800));
    });
    assert_eq!(mac, Err(Error::Io(ErrorKind::TimedOut)));
    assert!(start.elapsed() < Duration::from_secs(5));
}

/// Mac, що робить `script` і далі мовчить, не закриваючи з'єднання.
fn silent_mac(script: impl FnOnce(&mut TcpConn) + Send + 'static) -> Duration {
    let (mut conn, mut mac) = pair_conns();
    let server = thread::spawn(move || {
        script(&mut mac);
        let _ = mac.read_to_end(&mut Vec::new());
    });
    let (tx, _rx) = channel();
    let start = Instant::now();
    let got = phone(&mut conn, tx, true, &short_limits()).got;
    let spent = start.elapsed();
    drop(conn);
    server.join().unwrap();
    assert_eq!(got, Err(Error::Io(ErrorKind::TimedOut)));
    spent
}

#[test]
fn phone_limits_while_mac_is_silent() {
    let before = silent_mac(|_| {});
    assert!(before < Duration::from_millis(1200), "{before:?}");
    let after = silent_mac(|mac| {
        let intro = read_frame(mac).unwrap();
        let mut ch = Channel::respond(mac, &invite_secret(), &intro).unwrap();
        ch.recv().unwrap();
    });
    assert!(
        after >= Duration::from_millis(1500) && after < Duration::from_secs(5),
        "{after:?}"
    );
}

/// Посередник із секретом веде дві чесні сесії Noise. `own_nm` — чи підставляє
/// він телефону своє число замість числа Mac; `own_np` — чи веде з Mac власний
/// обмін замість пересилання чужих повідомлень.
///
/// Відбиток не дає підібрати код: Mac він мусить віддати `commit` на `np'` ще
/// до того, як побачить `nm`, а телефон відкриває `np` лише після того, як
/// отримав `nm'`. Тож кожен із двох кодів фіксується, коли одна з його частин
/// посередникові ще невідома, і лишається одна спроба з мільйона.
fn middleman(own_np: bool, own_nm: bool) {
    let host = Arc::new(FakeHost::inviting());
    let (tx, rx) = channel();
    // Людина переписує на Mac код, який бачить на телефоні, усі три рази.
    let (typed_tx, typed_rx) = channel();
    *host.screen.lock().unwrap() = Some(typed_rx);
    let typist = thread::spawn(move || {
        let shown: String = rx.recv().ok()?;
        for _ in 0..3 {
            typed_tx.send(shown.clone()).ok()?;
        }
        Some(shown)
    });

    let (mut phone_conn, mut to_phone) = pair_conns();
    let (mut to_mac, mut mac_conn) = pair_conns();
    let server_host = host.clone();
    let server = thread::spawn(move || {
        handle_with_nonce(
            &mut mac_conn,
            server_host.as_ref(),
            &short_limits(),
            [2; 32],
        )
    });
    let victim = thread::spawn(move || phone(&mut phone_conn, tx, true, &short_limits()));

    let intro = read_frame(&mut to_phone).unwrap();
    write_frame(&mut to_mac, &intro).unwrap();
    let mut left = Channel::respond(&mut to_phone, &invite_secret(), &intro).unwrap();
    let mut right = Channel::initiate(&mut to_mac, &invite_secret(), &intro).unwrap();
    assert_ne!(left.hash(), right.hash());

    let np2 = [3; 32];
    let first = left.recv().unwrap();
    if own_np {
        right
            .send(&message(0x10, &commit(&right.hash(), &np2)))
            .unwrap();
    } else {
        right.send(&first).unwrap();
    }
    let second = right.recv().unwrap();
    let nm = <[u8; 32]>::try_from(&second[1..]).unwrap();
    if own_nm {
        left.send(&message(0x11, &[4; 32])).unwrap();
    } else {
        left.send(&second).unwrap();
    }
    let third = left.recv().unwrap();

    if own_np {
        let mac_expects = code(&right.hash(), &np2, &nm);
        right.send(&message(0x12, &np2)).unwrap();
        // Mac відхиляє код телефона; посередник пересилає відмову далі.
        let denial = right.recv().unwrap();
        assert_eq!(denial, [0x15]);
        left.send(&denial).unwrap();
        let shown = typist.join().unwrap().unwrap();
        assert_ne!(shown, mac_expects);
        assert_eq!(server.join().unwrap(), Ok(Served::PairDenied));
        assert_eq!(victim.join().unwrap().got, Err(Error::Denied));
        assert_eq!(host.tries(), [3, 2, 1]);
    } else {
        // Чужий відбиток зроблено з хешем іншої сесії: Mac його не приймає.
        right.send(&third).unwrap();
        assert_eq!(server.join().unwrap(), Err(Error::Crypto));
        drop(to_phone);
        assert_eq!(victim.join().unwrap().got, Err(Error::Closed));
        typist.join().unwrap();
        assert!(host.tries().is_empty());
    }
    assert!(host.saved().is_empty());
}

#[test]
fn middleman_codes_differ() {
    for own_np in [false, true] {
        for own_nm in [false, true] {
            middleman(own_np, own_nm);
        }
    }
}

#[test]
fn code_keeps_leading_zeros() {
    assert_eq!(digits([0, 0, 0, 0, 0, 0, 0, 42]), "000042");
    assert_eq!(digits(1_000_000u64.to_be_bytes()), "000000");
    assert_eq!(digits([0xff; 8]), "551615");
}

#[test]
fn known_answers() {
    // Пораховано окремо (Python `hashlib.blake2s`): мітки й порядок частин
    // мають збігатися між версіями апки на Mac і телефоні.
    let (hh, np, nm) = ([1; 32], [2; 32], [3; 32]);
    assert_eq!(
        commit(&hh, &np),
        [
            230, 93, 119, 67, 199, 184, 101, 110, 227, 204, 110, 116, 15, 17, 141, 15, 140, 166,
            204, 169, 130, 22, 163, 132, 158, 47, 50, 11, 134, 175, 186, 238
        ]
    );
    assert_eq!(code(&hh, &np, &nm), "055014");
    assert_ne!(code(&[4; 32], &np, &nm), "055014");
}

#[test]
fn qr_roundtrip_and_garbage() {
    let addrs = ["100.64.0.1:47613", "[fd7a:115c:a1e0::ab]:1"];
    for addr in addrs {
        let inv = Invite::new(addr.parse::<SocketAddr>().unwrap()).unwrap();
        let text = inv.to_qr();
        assert_eq!(text, text.to_ascii_uppercase());
        let back = Invite::from_qr(&format!("  {text} \n")).unwrap();
        assert_eq!(back.id, inv.id);
        assert_eq!(back.secret.expose(), inv.secret.expose());
        assert_eq!(back.addr, inv.addr);
    }

    let good = invite().to_qr();
    let id = "05".repeat(16);
    let secret = "0B".repeat(32);
    assert_eq!(good, format!("GROSHI1 {id} {secret} 100.64.0.1 47613"));
    let head = format!("GROSHI1 {id} {secret}");
    let bad = [
        String::new(),
        "GROSHI1".to_owned(),
        "https://example.com/pair".to_owned(),
        good.replacen("GROSHI1", "GROSHI2", 1),
        good.replacen("GROSHI1", "groshi1", 1),
        good.replacen("0B", "0b", 1),
        good.replacen("05", "+5", 1),
        good.replacen("05", "ЙЦ", 1),
        good.replacen(' ', "  ", 1),
        good.replacen(' ', "\t", 1),
        format!("{good} 1"),
        format!("{head} 100.64.0.1"),
        format!("{head} 100.64.0.1 0"),
        format!("{head} 100.64.0.1 +47613"),
        format!("{head} 100.64.0.1 047613"),
        format!("{head} 100.64.0.1 65536"),
        format!("{head} 0.0.0.0 47613"),
        format!("{head} :: 47613"),
        format!("{head} [FD7A::1] 47613"),
        format!("{head} fd7a::1 47613"),
        format!("{head} example.com 47613"),
    ];
    for text in bad {
        assert_eq!(
            Invite::from_qr(&text).map(|_| ()),
            Err(Error::Protocol),
            "{text}"
        );
    }
    // Обрізане на будь-якому місці, крім порту: там лишається коротший порт.
    for len in 0..=good.len() - "47613".len() {
        assert!(Invite::from_qr(&good[..len]).is_err(), "{len}");
    }
}

#[test]
fn qr_debug_hides_secret() {
    let text = format!("{:?}", invite());
    assert!(text.contains("Secret(…)"), "{text}");
    assert!(!text.contains("11, 11") && !text.contains("0B0B"), "{text}");
}

/// `handle_with` сам бере випадкове `nm`: два підключення не повторюють його.
#[test]
fn mac_nonce_is_fresh() {
    let nonce = || {
        let host = Arc::new(FakeHost::inviting());
        let (mut conn, mut mac) = pair_conns();
        let server = thread::spawn(move || handle_with(&mut mac, host.as_ref(), &short_limits()));
        let intro = hello(KIND_PAIR, &INVITE_ID);
        write_frame(&mut conn, &intro).unwrap();
        let mut ch = Channel::initiate(&mut conn, &invite_secret(), &intro).unwrap();
        ch.send(&message(0x10, &commit(&ch.hash(), &NP))).unwrap();
        let reply = ch.recv().unwrap();
        drop(conn);
        assert!(server.join().unwrap().is_err());
        reply
    };
    let (a, b) = (nonce(), nonce());
    assert_eq!((a.len(), a[0]), (33, 0x11));
    assert_ne!(a, b);
}

/// Сталий `np` дав би посередникові підібрати `nm'` за мільйон спроб.
#[test]
fn phone_nonce_is_fresh() {
    let reveal = || {
        let (mut conn, mut mac) = pair_conns();
        let server = thread::spawn(move || {
            let intro = read_frame(&mut mac).unwrap();
            let mut ch = Channel::respond(&mut mac, &invite_secret(), &intro).unwrap();
            ch.recv().unwrap();
            ch.send(&message(0x11, &[2; 32])).unwrap();
            ch.recv().unwrap()
        });
        // Саме публічна `pair`: вона бере `np` з системної випадковості.
        let got = pair(&mut conn, invite(), |_| {}, |_, _| false);
        assert_eq!(got, Err(Error::Closed));
        server.join().unwrap()
    };
    let (a, b) = (reveal(), reveal());
    assert_eq!((a.len(), a[0]), (33, 0x12));
    assert_ne!(a, b);
}

#[test]
fn phone_keeps_np_until_mac_nonce() {
    let (mut conn, mut mac) = pair_conns();
    let server = thread::spawn(move || {
        let intro = read_frame(&mut mac).unwrap();
        let mut ch = Channel::respond(&mut mac, &invite_secret(), &intro).unwrap();
        ch.recv().unwrap();
        ch.limit(Duration::from_millis(300)).unwrap();
        ch.recv()
    });
    let (tx, _rx) = channel();
    let _ = phone(&mut conn, tx, true, &short_limits());
    assert_eq!(server.join().unwrap(), Err(Error::Io(ErrorKind::TimedOut)));
}

#[test]
fn intro_is_bound_to_handshake() {
    for pos in 0..18 {
        let (mut conn, mut mac) = pair_conns();
        let intro = hello(KIND_PAIR, &INVITE_ID);
        let mut seen = intro;
        seen[pos] ^= 1;
        let server =
            thread::spawn(move || Channel::respond(&mut mac, &invite_secret(), &seen).map(|_| ()));
        let got = Channel::initiate(&mut conn, &invite_secret(), &intro).map(|_| ());
        assert!(got.is_err(), "{pos}");
        assert_eq!(server.join().unwrap(), Err(Error::Crypto), "{pos}");
    }
}
