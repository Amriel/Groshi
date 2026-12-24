//! Атаки на сесію: все на справжніх сокетах, зі строками.

use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::server::handle;
use crate::session::{fetch, fetch_with, hello, Channel, Limits, KIND_SESSION};
use crate::testkit::*;
use crate::TcpConn;
use crate::{read_frame, write_frame, Conn, Error, Reply, Secret, Served, MAX_FRAME, MAX_SNAPSHOT};

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

fn fresh(data: &[u8]) -> Reply {
    Reply::Snapshot {
        data: data.to_vec(),
        stale: false,
    }
}

/// Чесний обмін зі строками за замовчуванням, тобто через публічні функції.
fn honest(host: Arc<FakeHost>) -> (Result<Reply, Error>, Result<Served, Error>) {
    let (mut phone, mut mac) = pair_conns();
    let server = thread::spawn(move || handle(&mut mac, host.as_ref()));
    let got = fetch(&mut phone, &ID, &key(), 1);
    drop(phone);
    (got, server.join().unwrap())
}

/// Mac із чужою поведінкою: чесне рукостискання, а далі довільні повідомлення.
fn hostile(messages: Vec<Vec<u8>>) -> Result<Reply, Error> {
    let (mut phone, mut mac) = pair_conns();
    let server = thread::spawn(move || {
        let intro = read_frame(&mut mac).unwrap();
        let mut ch = Channel::respond(&mut mac, &key(), &intro).unwrap();
        ch.recv().unwrap();
        for m in messages {
            // Телефон може відмовитись і закритись раніше, ніж усе надіслано.
            if ch.send(&m).is_err() {
                break;
            }
        }
    });
    let got = fetch_with(&mut phone, &ID, &key(), 1, &short_limits());
    drop(phone);
    server.join().unwrap();
    got
}

fn header(len: usize, data: &[u8]) -> Vec<u8> {
    let mut m = vec![1, 0];
    m.extend_from_slice(&u32::try_from(len).unwrap().to_be_bytes());
    m.extend_from_slice(data);
    m
}

#[test]
fn channel_handshake_frames_and_hash() {
    let (phone, mac) = pair_conns();
    let intro = hello(KIND_SESSION, &ID);
    let server = thread::spawn(move || {
        let mut tap = Tap::new(mac);
        let mut ch = Channel::respond(&mut tap, &key(), &intro).unwrap();
        let hash = ch.hash();
        ch.send(&vec![5; MAX_FRAME - 16]).unwrap();
        assert_eq!(ch.send(&vec![5; MAX_FRAME - 15]), Err(Error::TooLarge));
        (hash, tap.written.get(..2).map(<[u8]>::to_vec))
    });
    let mut tap = Tap::new(phone);
    let mut ch = Channel::initiate(&mut tap, &key(), &intro).unwrap();
    let hash = ch.hash();
    assert_eq!(ch.recv(), Ok(vec![5; MAX_FRAME - 16]));
    assert_eq!(tap.written.len(), 2 + 48);
    let (server_hash, server_head) = server.join().unwrap();
    assert_eq!(server_hash, hash);
    assert_ne!(hash, [0; 32]);
    assert_eq!(server_head, Some(vec![0, 48]));
}

#[test]
fn fetch_small_and_large() {
    for len in [10, MAX_SNAPSHOT] {
        let data = pattern(len);
        let host = FakeHost::ready(&data);
        let (got, served) = honest(host.clone());
        assert!(got == Ok(fresh(&data)), "знімок {len} байт");
        assert_eq!(served, Ok(Served::Snapshot));
        assert_eq!(*host.versions.lock().unwrap(), [1]);
    }
}

#[test]
fn chunk_boundaries() {
    // Перший кадр несе ще 6 байт заголовка: межі нарізки зсунуті на них.
    let first = MAX_FRAME - 16 - 6;
    let rest = MAX_FRAME - 16;
    let cases = [
        (first - 1, 1),
        (first, 1),
        (first + 1, 2),
        (first + rest, 2),
        (first + rest + 1, 3),
    ];
    for (len, frames) in cases {
        let data = pattern(len);
        let (mut phone, mac) = pair_conns();
        let server = serve(mac, FakeHost::ready(&data), short_limits());
        let got = fetch_with(&mut phone, &ID, &key(), 1, &short_limits());
        drop(phone);
        assert!(got == Ok(fresh(&data)), "знімок {len} байт");
        let (served, written) = server.join().unwrap();
        assert_eq!(served, Ok(Served::Snapshot));
        let mut wire = written.as_slice();
        let mut count = 0;
        while !wire.is_empty() {
            read_frame(&mut wire).unwrap();
            count += 1;
        }
        // Мінус кадр рукостискання.
        assert_eq!(count - 1, frames, "знімок {len} байт");
    }
}

#[test]
fn stale_flag_arrives() {
    for stale in [false, true] {
        let mut host = FakeHost::new(Answer::Ready(b"0123456789".to_vec()));
        host.stale = stale;
        let (got, served) = honest(Arc::new(host));
        let data = b"0123456789".to_vec();
        assert_eq!(got, Ok(Reply::Snapshot { data, stale }));
        assert_eq!(served, Ok(Served::Snapshot));
    }
}

#[test]
fn hostile_stale_byte() {
    let data = vec![9];
    assert_eq!(
        hostile(vec![vec![1, 1, 0, 0, 0, 1, 9]]),
        Ok(Reply::Snapshot { data, stale: true })
    );
    assert_eq!(
        hostile(vec![vec![1, 2, 0, 0, 0, 1, 9]]),
        Err(Error::Protocol)
    );
    // Заголовок не цілий: без ознаки чи з обрізаною довжиною.
    assert_eq!(hostile(vec![vec![1]]), Err(Error::Protocol));
    assert_eq!(hostile(vec![vec![1, 0, 0, 0, 0]]), Err(Error::Protocol));
}

#[test]
fn too_large_is_refused() {
    let host = FakeHost::ready(&vec![0; MAX_SNAPSHOT + 1]);
    let (got, served) = honest(host);
    assert_eq!(served, Err(Error::TooLarge));
    assert_eq!(got, Err(Error::Closed));
}

#[test]
fn empty_snapshot_is_not_sent() {
    let (got, served) = honest(FakeHost::ready(&[]));
    assert_eq!(served, Err(Error::Protocol));
    assert_eq!(got, Err(Error::Closed));
}

#[test]
fn hostile_server_lengths() {
    let over = MAX_SNAPSHOT + 1;
    assert_eq!(hostile(vec![header(over, &[1])]), Err(Error::TooLarge));
    assert_eq!(
        hostile(vec![header(u32::MAX as usize, &[1])]),
        Err(Error::TooLarge)
    );
    assert_eq!(hostile(vec![header(0, &[])]), Err(Error::Protocol));
    assert_eq!(hostile(vec![header(2, &[1, 2, 3])]), Err(Error::Protocol));
    assert_eq!(
        hostile(vec![header(4, &[1, 2]), vec![3, 4, 5]]),
        Err(Error::Protocol)
    );
    assert_eq!(hostile(vec![header(4, &[1, 2])]), Err(Error::Closed));
    assert_eq!(
        hostile(vec![header(4, &[1, 2]), vec![]]),
        Err(Error::Protocol)
    );
    assert_eq!(hostile(vec![vec![1, 0, 0]]), Err(Error::Protocol));
    assert_eq!(hostile(vec![vec![]]), Err(Error::Protocol));
    assert_eq!(hostile(vec![vec![5]]), Err(Error::Protocol));
    for code in [2, 3, 4] {
        assert_eq!(hostile(vec![vec![code, 0]]), Err(Error::Protocol));
    }
}

#[test]
fn wrong_key_gets_nothing() {
    let host = FakeHost::ready(b"0123456789");
    let (mut phone, mac) = pair_conns();
    let server = serve(mac, host.clone(), short_limits());
    let wrong = Secret::from_bytes([43; 32]);
    let got = fetch_with(&mut phone, &ID, &wrong, 1, &short_limits());
    drop(phone);
    let (served, written) = server.join().unwrap();
    assert_eq!(got, Err(Error::Closed));
    assert_eq!(served, Err(Error::Crypto));
    assert!(written.is_empty());
    assert_eq!(host.snapshots(), 0);
}

/// Вступ, який Mac відхиляє ще до шифрування: жодного байта у відповідь.
fn refused(intro: &[u8]) -> (Result<Served, Error>, Vec<u8>, usize) {
    let host = FakeHost::ready(b"0123456789");
    let (mut phone, mac) = pair_conns();
    let server = serve(mac, host.clone(), short_limits());
    write_frame(&mut phone, intro).unwrap();
    let (served, written) = server.join().unwrap();
    (served, written, host.device_calls.load(Ordering::SeqCst))
}

#[test]
fn unknown_id_is_silent() {
    let (served, written, calls) = refused(&hello(KIND_SESSION, &[9; 16]));
    assert_eq!(served, Err(Error::Unknown));
    assert!(written.is_empty());
    assert_eq!(calls, 1);
}

#[test]
fn bad_intro_is_silent() {
    let good = hello(KIND_SESSION, &ID);
    let mut version = good;
    version[0] = 2;
    let mut long = good.to_vec();
    long.push(0);
    let cases: [(&[u8], Error); 4] = [
        (&version, Error::Version),
        (&hello(3, &ID), Error::Protocol),
        (&good[..17], Error::Protocol),
        (&long, Error::Protocol),
    ];
    for (intro, want) in cases {
        let (served, written, calls) = refused(intro);
        assert_eq!(served, Err(want));
        assert!(written.is_empty());
        assert_eq!(calls, 0);
    }
}

/// Записує все, що чесний телефон надіслав у вдалій сесії.
fn record(host: &Arc<FakeHost>) -> Vec<u8> {
    let (phone, mac) = pair_conns();
    let server = serve(mac, host.clone(), short_limits());
    let mut tap = Tap::new(phone);
    let got = fetch_with(&mut tap, &ID, &key(), 1, &short_limits());
    assert_eq!(got, Ok(fresh(b"0123456789")));
    let sent = tap.written.clone();
    drop(tap);
    server.join().unwrap().0.unwrap();
    sent
}

#[test]
fn replay_gets_no_snapshot() {
    let host = FakeHost::ready(b"0123456789");
    let sent = record(&host);
    assert_eq!(host.snapshots(), 1);

    let (mut phone, mac) = pair_conns();
    let server = serve(mac, host.clone(), short_limits());
    phone.write_all(&sent).unwrap();
    // Рукостискання повтор проходить: саме тому воно ще нічого не доводить.
    assert_eq!(read_frame(&mut phone).map(|f| f.len()), Ok(48));
    let (served, written) = server.join().unwrap();
    assert_eq!(served, Err(Error::Crypto));
    assert_eq!(written.len(), 2 + 48);
    assert_eq!(host.snapshots(), 1);
}

#[test]
fn replayed_handshake_is_held_only_hello_limit() {
    let host = FakeHost::ready(b"0123456789");
    let sent = record(&host);
    let (mut phone, mac) = pair_conns();
    let limits = Limits {
        hello: Duration::from_millis(300),
        session: Duration::from_secs(8),
        ..short_limits()
    };
    let start = Instant::now();
    let server = serve(mac, host, limits);
    // Лише вступ і рукостискання, без зашифрованого запиту.
    phone.write_all(&sent[..2 + 18 + 2 + 48]).unwrap();
    let (served, _) = server.join().unwrap();
    assert_eq!(served, Err(Error::Io(ErrorKind::TimedOut)));
    assert!(start.elapsed() < Duration::from_secs(3));
}

struct Flipped {
    got: Result<Reply, Error>,
    served: Result<Served, Error>,
    /// Усе, що Mac записав у мережу.
    mac_written: Vec<u8>,
    snapshots: usize,
    /// Скільки телефон сам записав і прочитав.
    out: usize,
    back: usize,
}

/// Один обмін, де на боці телефона зіпсовано щонайбільше один байт.
fn flipped(data: &[u8], at: Option<(Dir, usize, u8)>) -> Flipped {
    let (phone, mac) = pair_conns();
    let host = FakeHost::ready(data);
    let server = serve(mac, host.clone(), short_limits());
    // Tap ззовні Flip: лічить байти, які телефон сам записав і прочитав.
    let mut conn = Tap::new(Flip::new(phone, at));
    let got = fetch_with(&mut conn, &ID, &key(), 1, &short_limits());
    let (out, back) = (conn.written.len(), conn.read.len());
    drop(conn);
    let (served, mac_written) = server.join().unwrap();
    Flipped {
        got,
        served,
        mac_written,
        snapshots: host.snapshots(),
        out,
        back,
    }
}

#[test]
fn every_flipped_byte_fails() {
    let data = b"0123456789";
    let clean = flipped(data, None);
    assert_eq!(clean.got, Ok(fresh(data)));
    assert!(clean.out > 0 && clean.back > 0);
    for (dir, len) in [(Dir::Write, clean.out), (Dir::Read, clean.back)] {
        for pos in 0..len {
            for mask in [0x01, 0x80] {
                let case = format!("{dir:?} {pos} {mask:#x}");
                let run = flipped(data, Some((dir, pos, mask)));
                assert!(run.got.is_err(), "{case}: {:?}", run.got);
                // Дорога до телефона тут не перевіряється: коли зіпсовано саме
                // її, Mac уже чесно відправив знімок.
                if let Dir::Write = dir {
                    assert!(run.served.is_err(), "{case}: {:?}", run.served);
                    assert_eq!(run.snapshots, 0, "{case}");
                    // Щонайбільше кадр рукостискання, нічого зашифрованого.
                    assert!(run.mac_written.len() <= 2 + 48, "{case}");
                }
            }
        }
    }
}

/// VPN, що зник, дає не закриття, а тишу: Mac тримає сокет, доки телефон сам
/// не здасться. `script` — те, що Mac устигає зробити до цього.
fn silence_after(script: impl FnOnce(&mut TcpConn) + Send + 'static) -> Duration {
    let (mut phone, mut mac) = pair_conns();
    let server = thread::spawn(move || {
        script(&mut mac);
        let _ = mac.read_to_end(&mut Vec::new());
    });
    let start = Instant::now();
    let got = fetch_with(&mut phone, &ID, &key(), 1, &short_limits());
    let spent = start.elapsed();
    drop(phone);
    server.join().unwrap();
    assert_eq!(got, Err(Error::Io(ErrorKind::TimedOut)));
    spent
}

#[test]
fn silent_mac_hits_phone_hello_limit() {
    // Межа менша за власний строк пари (10 с): спрацював саме строк `fetch`.
    let spent = silence_after(|_| {});
    assert!(spent < Duration::from_secs(3), "{spent:?}");
}

#[test]
fn silence_mid_snapshot_hits_phone_session_limit() {
    let spent = silence_after(|mac| {
        let intro = read_frame(mac).unwrap();
        let mut ch = Channel::respond(mac, &key(), &intro).unwrap();
        ch.recv().unwrap();
        ch.send(&header(4, &[1, 2])).unwrap();
    });
    // Не раніше за `session` (1 с): після рукостискання `hello` вже не діє.
    assert!(
        spent >= Duration::from_secs(1) && spent < Duration::from_secs(5),
        "{spent:?}"
    );
}

#[test]
fn cut_mid_snapshot_is_error() {
    let data = pattern(200_000);
    let (mut phone, mac) = pair_conns();
    let cut = Cut {
        inner: mac,
        left: data.len() / 2,
    };
    let server = serve(cut, FakeHost::ready(&data), short_limits());
    let got = fetch_with(&mut phone, &ID, &key(), 1, &short_limits());
    drop(phone);
    assert_eq!(got, Err(Error::Closed));
    assert_eq!(server.join().unwrap().0, Err(Error::Closed));
}

#[test]
fn revoked_only_inside_session() {
    let mut host = FakeHost::new(Answer::Ready(b"0123456789".to_vec()));
    host.revoked = true;
    let host = Arc::new(host);
    let (got, served) = honest(host.clone());
    assert_eq!(got, Ok(Reply::Revoked));
    assert_eq!(served, Ok(Served::Revoked));
    assert_eq!(host.snapshots(), 0);

    // Чужий без ключа: байт `02` відкритим текстом замість відповіді.
    let (mut phone, mut mac) = pair_conns();
    let server = thread::spawn(move || {
        read_frame(&mut mac).unwrap();
        read_frame(&mut mac).unwrap();
        write_frame(&mut mac, &[2]).unwrap();
        // Дочекатися, поки телефон закриється: раннє закриття дало б інший збій.
        let _ = mac.read(&mut [0]);
    });
    let got = fetch_with(&mut phone, &ID, &key(), 1, &short_limits());
    drop(phone);
    server.join().unwrap();
    assert_eq!(got, Err(Error::Protocol));
}

#[test]
fn not_ready_and_unsupported() {
    let cases = [
        (Answer::NotReady, Reply::NotReady, Served::NotReady),
        (Answer::Unsupported, Reply::NeedUpdate, Served::Unsupported),
    ];
    for (answer, reply, outcome) in cases {
        let (got, served) = honest(Arc::new(FakeHost::new(answer)));
        assert_eq!(got, Ok(reply));
        assert_eq!(served, Ok(outcome));
    }
}

#[test]
fn silent_peer_is_dropped() {
    let (phone, mut mac) = pair_conns();
    // Строк має поставити сам `handle`, а не той, хто створив з'єднання.
    mac.limit(Duration::from_secs(10)).unwrap();
    let start = Instant::now();
    let got = handle(&mut mac, FakeHost::ready(b"x").as_ref());
    let spent = start.elapsed();
    drop(phone);
    assert_eq!(got, Err(Error::Io(ErrorKind::TimedOut)));
    assert!(
        spent >= Duration::from_secs(5) && spent < Duration::from_secs(8),
        "{spent:?}"
    );
}

#[test]
fn reply_debug_hides_snapshot() {
    let reply = Reply::Snapshot {
        data: b"secret".to_vec(),
        stale: true,
    };
    assert_eq!(format!("{reply:?}"), "Snapshot(6 байт, stale: true)");
}

#[test]
fn revoked_between_handshake_and_request() {
    let mut host = FakeHost::new(Answer::Ready(b"0123456789".to_vec()));
    host.later = Some(Later::Revoked);
    let host = Arc::new(host);
    let (got, served) = honest(host.clone());
    assert_eq!(got, Ok(Reply::Revoked));
    assert_eq!(served, Ok(Served::Revoked));
    assert_eq!(host.snapshots(), 0);
    assert_eq!(host.device_calls.load(Ordering::SeqCst), 2);
}

#[test]
fn removed_between_handshake_and_request() {
    let mut host = FakeHost::new(Answer::Ready(b"0123456789".to_vec()));
    host.later = Some(Later::Gone);
    let host = Arc::new(host);
    let (mut phone, mac) = pair_conns();
    let server = serve(mac, host.clone(), short_limits());
    let got = fetch_with(&mut phone, &ID, &key(), 1, &short_limits());
    drop(phone);
    let (served, written) = server.join().unwrap();
    assert_eq!(got, Err(Error::Closed));
    assert_eq!(served, Err(Error::Unknown));
    // Лише рукостискання: забутому пристрою нема чого відповідати.
    assert_eq!(written.len(), 2 + 48);
    assert_eq!(host.snapshots(), 0);
}
