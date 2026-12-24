use std::io::Write;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use phone_core::{
    handle, prepare, read_frame, seal, write_frame, Allow, Device, Error, Host, Id, Invite,
    Prepared, Secret, Served, SnapshotFor, TcpConn,
};

use super::*;

mod advisor;
mod currency;
mod details;
mod drafts;
mod edges;
mod forms;
mod invest;
mod invoices;
mod period;
mod screens;
mod sending;
mod subs;

/// Запит, яким був список до `OpsQuery`: без відбору за назвами, новіші зверху.
fn asked(filter: OpFilter, query: String, period: Period) -> OpsQuery {
    OpsQuery {
        filter,
        query,
        period,
        cat: None,
        sub: None,
        merchant: None,
        regular: None,
        counted: false,
        sort: OpSort::Date,
        ascending: false,
    }
}

const DEMO: &str = include_str!("../../../phone-core/tests/demo.json");
const WAIT: Duration = Duration::from_secs(10);

/// Місця в блоці ключів, щоб псувати саме той ключ.
const DEVICE_KEY_AT: usize = 1 + 16;
const COPY_KEY_AT: usize = 1 + 16 + 32;

/// Mac: той самий `phone_core::handle`, що й у апці.
struct TestHost {
    invite: Invite,
    burned: AtomicBool,
    device: Mutex<Option<(Id, Secret)>>,
    revoked: AtomicBool,
    codes: Mutex<Receiver<String>>,
    snapshot: Prepared,
}

impl Host for TestHost {
    fn device(&self, id: &Id) -> Option<Device> {
        let device = self.device.lock().unwrap();
        let (_, key) = device.as_ref().filter(|(known, _)| known == id)?;
        Some(if self.revoked.load(Ordering::SeqCst) {
            Device::Revoked(key.clone())
        } else {
            Device::Active(key.clone())
        })
    }
    fn snapshot(&self, _version: u16) -> SnapshotFor {
        SnapshotFor::Ready {
            snapshot: self.snapshot.clone(),
            stale: true,
        }
    }
    fn invite(&self, id: &Id) -> Option<Secret> {
        (*id == self.invite.id && !self.burned.load(Ordering::SeqCst))
            .then(|| self.invite.secret.clone())
    }
    fn burn_invite(&self, id: &Id) -> bool {
        *id == self.invite.id && !self.burned.swap(true, Ordering::SeqCst)
    }
    fn next_code(&self, _invite: &Id, _tries_left: u8) -> Option<String> {
        self.codes.lock().unwrap().recv_timeout(WAIT).ok()
    }
    fn save_device(&self, _invite: &Id, id: &Id, key: &Secret) -> bool {
        *self.device.lock().unwrap() = Some((*id, key.clone()));
        true
    }
}

/// Час береться з файла: вміст demo-знімка змінюється разом зі схемою.
fn demo_made_at() -> i64 {
    phone_core::read(DEMO.as_bytes()).unwrap().made_at
}

struct Events {
    codes: Mutex<Sender<String>>,
    stored: Mutex<Option<Vec<u8>>>,
    calls: AtomicUsize,
    accept: bool,
}

impl PairEvents for Events {
    fn show_code(&self, code: String) {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.codes.lock().unwrap().send(code).unwrap();
    }
    fn store(&self, keys: Vec<u8>) -> bool {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.accept {
            *self.stored.lock().unwrap() = Some(keys);
        }
        self.accept
    }
}

struct Mac {
    host: Arc<TestHost>,
    events: Arc<Events>,
    qr: String,
    port: u16,
    served: Receiver<Result<Served, Error>>,
}

impl Mac {
    fn start(accept: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let invite = Invite::new(addr).unwrap();
        let qr = invite.to_qr();
        let (send, receive) = mpsc::channel();
        let host = Arc::new(TestHost {
            invite,
            burned: AtomicBool::new(false),
            device: Mutex::new(None),
            revoked: AtomicBool::new(false),
            codes: Mutex::new(receive),
            snapshot: prepare(DEMO, demo_made_at(), Allow::default()).unwrap(),
        });
        let (report, served) = mpsc::channel();
        let serving = Arc::clone(&host);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut conn = TcpConn::new(stream, WAIT).unwrap();
                let _ = report.send(handle(&mut conn, serving.as_ref()));
            }
        });
        let events = Arc::new(Events {
            codes: Mutex::new(send),
            stored: Mutex::new(None),
            calls: AtomicUsize::new(0),
            accept,
        });
        Mac {
            host,
            events,
            qr,
            port: addr.port(),
            served,
        }
    }

    fn pair(&self) -> Result<(), PhoneError> {
        pair_to(self.qr.clone(), self.port, self.events.clone(), |_| true)
    }

    fn served(&self) -> Result<Served, Error> {
        self.served.recv_timeout(WAIT).unwrap()
    }
}

fn paired() -> (Mac, Vec<u8>) {
    let mac = Mac::start(true);
    mac.pair().unwrap();
    assert_eq!(mac.served(), Ok(Served::Paired));
    let block = mac.events.stored.lock().unwrap().take().unwrap();
    (mac, block)
}

fn unlock(block: &[u8]) -> Arc<Phone> {
    Phone::unlock(block.to_vec()).unwrap()
}

fn block_at(addr: SocketAddr) -> Vec<u8> {
    keys::encode(
        &[7; 16],
        &Secret::from_bytes([1; 32]),
        &Secret::from_bytes([2; 32]),
        addr,
    )
    .to_vec()
}

fn block() -> Vec<u8> {
    block_at("127.0.0.1:47614".parse().unwrap())
}

/// Той самий блок, але з довільним текстом адреси.
fn block_with_address(text: &str) -> Vec<u8> {
    let mut out = block();
    out.truncate(COPY_KEY_AT + 32);
    out.push(u8::try_from(text.len()).unwrap());
    out.extend_from_slice(text.as_bytes());
    out
}

#[test]
fn pair_then_fetch_then_open_copy() {
    let (mac, block) = paired();
    let phone = unlock(&block);
    let got = phone.fetch().unwrap();
    assert_eq!(mac.served(), Ok(Served::Snapshot));
    assert!(got.ledger.stale);
    assert_eq!(got.ledger.saved_at, got.saved_at);
    assert_eq!(got.ledger.snap.made_at, demo_made_at());

    let copy = phone.open_copy(got.sealed.clone(), got.saved_at).unwrap();
    assert!(!copy.stale);
    assert_eq!(copy.saved_at, got.saved_at);
    assert!(copy.snap == got.ledger.snap);
}

#[test]
fn qr_of_another_build_never_connects() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let mac = Mac::start(true);
    let qr = Invite::new(addr).unwrap().to_qr();
    assert_eq!(
        pair(qr, addr.port() ^ 1, mac.events.clone()),
        Err(PhoneError::WrongBuild)
    );
    // Локальне з'єднання вже стояло б у черзі слухача на момент відповіді.
    assert_eq!(
        listener.accept().err().map(|e| e.kind()),
        Some(std::io::ErrorKind::WouldBlock)
    );
    assert_eq!(mac.events.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn bad_qr() {
    let mac = Mac::start(true);
    assert_eq!(
        pair("GROSHI1 нісенітниця".into(), mac.port, mac.events.clone()),
        Err(PhoneError::BadQr)
    );
}

#[test]
fn failed_store_is_not_a_pairing() {
    let mac = Mac::start(false);
    assert_eq!(
        mac.pair(),
        Err(PhoneError::Other {
            why: "ключі не збережено".into()
        })
    );
    assert!(mac.served().is_err());
}

#[test]
fn denied_by_mac_is_denied() {
    let mac = Mac::start(true);
    // Три хибні спроби наперед: справжні цифри Mac прочитає лише після них.
    for _ in 0..3 {
        mac.events
            .codes
            .lock()
            .unwrap()
            .send("хибні".into())
            .unwrap();
    }
    assert_eq!(mac.pair(), Err(PhoneError::Denied));
    assert_eq!(mac.served(), Ok(Served::PairDenied));
}

#[test]
fn revoked_comes_only_from_the_session() {
    let (mac, block) = paired();
    mac.host.revoked.store(true, Ordering::SeqCst);
    assert_eq!(unlock(&block).fetch().err(), Some(PhoneError::Revoked));
    assert_eq!(mac.served(), Ok(Served::Revoked));

    // Чужий ключ пристрою: Mac не відповідає й словом.
    let mut foreign = block.clone();
    foreign[DEVICE_KEY_AT] ^= 1;
    assert!(matches!(
        unlock(&foreign).fetch(),
        Err(PhoneError::Unreachable { .. })
    ));
    assert!(mac.served().is_err());

    // Mac уже забув пристрій.
    *mac.host.device.lock().unwrap() = None;
    assert!(matches!(
        unlock(&block).fetch(),
        Err(PhoneError::Unreachable { .. })
    ));

    // Обрив одразу.
    assert!(matches!(
        impostor(None),
        Err(PhoneError::Unreachable { .. })
    ));
    // Відкрите «відкликано» замість рукостискання: саме таким його підробили б.
    assert!(matches!(
        impostor(Some(vec![2])),
        Err(PhoneError::Other { .. })
    ));
    // Сміття завдовжки з рукостискання.
    assert!(matches!(
        impostor(Some(vec![2; 48])),
        Err(PhoneError::Unreachable { .. })
    ));
}

/// Співрозмовник, що ключа не знає: читає два кадри телефона й відповідає своїм.
fn impostor(reply: Option<Vec<u8>>) -> Result<Fetched, PhoneError> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let serving = thread::spawn(move || {
        let (mut stream, _): (TcpStream, _) = listener.accept().unwrap();
        if let Some(reply) = reply {
            read_frame(&mut stream).unwrap();
            read_frame(&mut stream).unwrap();
            write_frame(&mut stream, &reply).unwrap();
            stream.flush().unwrap();
        }
    });
    let result = unlock(&block_at(addr)).fetch();
    serving.join().unwrap();
    result
}

#[test]
fn copy_older_than_marks_is_refused() {
    let phone = unlock(&block());
    let sealed = seal(&Secret::from_bytes([2; 32]), 1000, DEMO.as_bytes()).unwrap();
    assert!(phone.open_copy(sealed.clone(), 1000).is_ok());
    assert_eq!(
        phone.open_copy(sealed, 1001).err(),
        Some(PhoneError::BadCopy)
    );
}

#[test]
fn damaged_copy_is_bad_copy() {
    let phone = unlock(&block());
    let key = Secret::from_bytes([2; 32]);
    let sealed = seal(&key, 1000, DEMO.as_bytes()).unwrap();
    let mut flipped = sealed.clone();
    *flipped.last_mut().unwrap() ^= 1;
    // Вік їде відкрито: підправлений не має відкритися.
    let mut younger = sealed.clone();
    younger[11] ^= 1;
    let garbage = seal(&key, 1000, b"{").unwrap();
    for bad in [
        flipped,
        younger,
        sealed[..10].to_vec(),
        sealed[..sealed.len() - 1].to_vec(),
        Vec::new(),
        garbage,
    ] {
        assert_eq!(phone.open_copy(bad, 0).err(), Some(PhoneError::BadCopy));
    }
}

#[test]
fn copy_of_another_key_is_bad_copy() {
    let mut other = block();
    other[COPY_KEY_AT] ^= 1;
    let sealed = seal(&Secret::from_bytes([2; 32]), 1000, DEMO.as_bytes()).unwrap();
    assert_eq!(
        unlock(&other).open_copy(sealed, 0).err(),
        Some(PhoneError::BadCopy)
    );
}

#[test]
fn copy_of_another_snapshot_version_needs_update() {
    let sealed = seal(&Secret::from_bytes([2; 32]), 1000, br#"{"v":999}"#).unwrap();
    assert_eq!(
        unlock(&block()).open_copy(sealed, 0).err(),
        Some(PhoneError::NeedUpdate)
    );
}

#[test]
fn key_block_round_trip() {
    let keys = keys::decode(&block()).unwrap();
    assert_eq!(keys.id, [7; 16]);
    assert_eq!(keys.key.expose(), &[1; 32]);
    assert_eq!(keys.copy_key.expose(), &[2; 32]);
    assert_eq!(keys.addr, "127.0.0.1:47614".parse().unwrap());
}

fn refused(block: Vec<u8>) -> bool {
    matches!(Phone::unlock(block), Err(PhoneError::BadKeys))
}

#[test]
fn cut_key_block_is_refused() {
    let good = block();
    for len in 0..good.len() {
        assert!(refused(good[..len].to_vec()), "довжина {len}");
    }
    let mut longer = good.clone();
    longer.push(b'0');
    assert!(refused(longer));
    let mut foreign = good;
    foreign[0] = 2;
    assert!(refused(foreign));
    for text in [
        "127.0.0.1:0",
        "0.0.0.0:47614",
        "[::]:47614",
        "127.0.0.1:047614",
    ] {
        assert!(refused(block_with_address(text)), "{text}");
    }
}

#[test]
fn debug_shows_no_keys_or_sums() {
    let (_mac, block) = paired();
    let phone = unlock(&block);
    let got = phone.fetch().unwrap();
    // Сталі рядки: нічого з вмісту в них не може опинитися.
    assert_eq!(format!("{phone:?}"), "Phone(…)");
    assert_eq!(format!("{got:?}"), "Fetched(…)");
    assert_eq!(format!("{:?}", got.ledger), "Ledger(…)");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || drop(listener.accept()));
    let error = unlock(&block_at(addr)).fetch().unwrap_err();
    let shown = format!("{error} {error:?}");
    assert!(!shown.contains("127.0.0.1") && !shown.contains(&addr.port().to_string()));
}

#[test]
fn public_and_home_addresses_are_refused() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let mac = Mac::start(true);
    for ip in [
        "127.0.0.1",
        "8.8.8.8",
        "192.168.0.5",
        "10.0.0.5",
        "100.63.255.255",
        "100.128.0.0",
        "::1",
        "fd7a:115c:a1e0::5",
    ] {
        let addr = SocketAddr::new(ip.parse().unwrap(), port);
        let qr = Invite::new(addr).unwrap().to_qr();
        let started = std::time::Instant::now();
        assert_eq!(
            pair(qr, port, mac.events.clone()),
            Err(PhoneError::BadQr),
            "{ip}"
        );
        assert!(started.elapsed() < Duration::from_secs(1), "{ip}");
    }
    assert_eq!(
        listener.accept().err().map(|e| e.kind()),
        Some(std::io::ErrorKind::WouldBlock)
    );
    assert_eq!(mac.events.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn close_ends_a_silent_request() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let phone = unlock(&block_at(listener.local_addr().unwrap()));
    let asking = Arc::clone(&phone);
    let (done, result) = mpsc::channel();
    thread::spawn(move || done.send(asking.fetch().map(|_| ())));
    // Співрозмовник приймає й мовчить; потік тримаємо, щоб не було обриву.
    let _silent = listener.accept().unwrap();
    thread::sleep(Duration::from_millis(100));
    phone.close();
    let got = result.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(
        matches!(got, Err(PhoneError::Unreachable { .. })),
        "{got:?}"
    );
}

#[test]
fn closed_phone_does_not_connect() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let phone = unlock(&block_at(listener.local_addr().unwrap()));
    phone.close();
    assert!(matches!(phone.fetch(), Err(PhoneError::Unreachable { .. })));
    assert_eq!(
        listener.accept().err().map(|e| e.kind()),
        Some(std::io::ErrorKind::WouldBlock)
    );
}

const DAY: i64 = 86_400;

#[test]
fn copy_lives_fourteen_days_after_contact() {
    let marks = marks_after_contact(100, 1_000_000);
    assert!(!check_marks(Some(marks), 1_000_000 + 14 * DAY).erase_copy);
    assert!(check_marks(Some(marks), 1_000_000 + 14 * DAY + 1).erase_copy);
}

#[test]
fn clock_turned_back_does_not_extend() {
    let marks = marks_after_contact(100, 1_000_000);
    let later = check_marks(Some(marks), 1_000_000 + 13 * DAY)
        .marks
        .unwrap();
    let back = check_marks(Some(later), 500);
    assert_eq!(back.marks.unwrap().seen, 1_000_000 + 13 * DAY);
    let expired = check_marks(Some(later), 1_000_000 + 15 * DAY)
        .marks
        .unwrap();
    assert!(check_marks(Some(expired), 1_000_000).erase_copy);
}

#[test]
fn clock_ahead_is_forgotten_after_contact() {
    let marks = marks_after_contact(100, 1_000_000);
    let ahead = check_marks(Some(marks), 1_000_000 + 400 * DAY);
    assert!(ahead.erase_copy);
    let fresh = marks_after_contact(200, 1_000_000);
    assert_eq!(fresh.seen, 1_000_000);
    assert!(!check_marks(Some(fresh), 1_000_000).erase_copy);
}

#[test]
fn no_marks_means_no_copy() {
    assert_eq!(
        check_marks(None, 0),
        Verdict {
            erase_copy: true,
            marks: None
        }
    );
}

#[test]
fn marks_bytes_round_trip() {
    let marks = Marks {
        contact: 1,
        saved_at: -2,
        seen: i64::MAX,
    };
    let bytes = marks_to_bytes(marks);
    let expected = [
        1_i64.to_be_bytes(),
        (-2_i64).to_be_bytes(),
        i64::MAX.to_be_bytes(),
    ]
    .concat();
    assert_eq!(bytes, expected);
    assert_eq!(marks_from_bytes(bytes.clone()), Some(marks));
    for len in 0..bytes.len() {
        assert_eq!(
            marks_from_bytes(bytes[..len].to_vec()),
            None,
            "довжина {len}"
        );
    }
    assert_eq!(marks_from_bytes(vec![0; 25]), None);
}
