//! Чужі байти ззовні крейта: сканер порту, сміття, обрізане й підправлене
//! рукостискання. Паніка тут вбила б увесь десктоп (`panic = "abort"`), а
//! відповідь без знання ключа видала б, що за портом щось є.

use std::io::{self, Cursor, Read, Write};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use phone_core::{
    fetch, handle, open, pair, read, seal, Conn, Device, Error, Host, Id, Invite, Secret,
    SnapshotFor, SNAP_V,
};

/// Зерно стале: падіння має відтворюватися з тим самим входом.
const SEED: u64 = 0x9E37_79B9_7F4A_7C15;
const DEVICE: Id = [0xD1; 16];
const INVITE: Id = [0x1B; 16];
const KIND_SESSION: u8 = 1;
const KIND_PAIR: u8 = 2;
/// Кадр вступу: два байти довжини й 18 байт тіла.
const INTRO_FRAME: usize = 20;
/// Відповідь рукостискання: два байти довжини й 48 байт тіла.
const REPLY_FRAME: usize = 50;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }

    /// Від 0 до 300 байт.
    fn garbage(&mut self) -> Vec<u8> {
        let len = self.below(301);
        self.bytes(len)
    }
}

/// З'єднання в пам'яті: віддає вхід, далі — кінець потоку; записане лишає собі.
struct Mem {
    input: Cursor<Vec<u8>>,
    written: Vec<u8>,
}

impl Mem {
    fn new(input: Vec<u8>) -> Self {
        Mem {
            input: Cursor::new(input),
            written: Vec::new(),
        }
    }
}

impl Read for Mem {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.input.read(buf)
    }
}

impl Write for Mem {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Conn for Mem {
    fn limit(&mut self, _: Duration) -> Result<(), Error> {
        Ok(())
    }
}

/// `known` — чи знає Mac пристрій і чинне запрошення. Лічильники стежать, щоб
/// чужий не дійшов ні до знімка, ні до зміни стану.
struct Mac {
    known: bool,
    touched: AtomicUsize,
}

impl Mac {
    fn new(known: bool) -> Self {
        Mac {
            known,
            touched: AtomicUsize::new(0),
        }
    }

    fn touched(&self) -> usize {
        self.touched.load(Ordering::SeqCst)
    }

    fn touch(&self) {
        self.touched.fetch_add(1, Ordering::SeqCst);
    }
}

fn device_key() -> Secret {
    Secret::from_bytes([0xAA; 32])
}

fn invite() -> Invite {
    Invite {
        id: INVITE,
        secret: Secret::from_bytes([0xBB; 32]),
        addr: SocketAddr::from(([127, 0, 0, 1], 47613)),
    }
}

impl Host for Mac {
    fn device(&self, id: &Id) -> Option<Device> {
        (self.known && *id == DEVICE).then(|| Device::Active(device_key()))
    }

    fn snapshot(&self, _: u16) -> SnapshotFor {
        self.touch();
        SnapshotFor::NotReady
    }

    fn invite(&self, id: &Id) -> Option<Secret> {
        (self.known && *id == INVITE).then(|| invite().secret)
    }

    fn burn_invite(&self, _: &Id) -> bool {
        self.touch();
        true
    }

    fn next_code(&self, _: &Id, _: u8) -> Option<String> {
        None
    }

    fn save_device(&self, _: &Id, _: &Id, _: &Secret) -> bool {
        self.touch();
        true
    }
}

fn frame(body: &[u8]) -> Vec<u8> {
    let mut out = (body.len() as u16).to_be_bytes().to_vec();
    out.extend_from_slice(body);
    out
}

fn intro(kind: u8, id: &Id) -> Vec<u8> {
    let mut body = vec![1, kind];
    body.extend_from_slice(id);
    frame(&body)
}

/// Справжній початок з'єднання (вступ і перший кадр рукостискання), як його
/// шле телефон: клієнт пише обидва й отримує кінець потоку замість відповіді.
fn real_prefix(kind: u8) -> Vec<u8> {
    let mut wire = Mem::new(Vec::new());
    if kind == KIND_SESSION {
        let got = fetch(&mut wire, &DEVICE, &device_key(), SNAP_V);
        assert_eq!(got, Err(Error::Closed));
    } else {
        let got = pair(&mut wire, invite(), |_| {}, |_, _| false);
        assert_eq!(got, Err(Error::Closed));
    }
    assert_eq!(wire.written.len(), INTRO_FRAME + REPLY_FRAME);
    wire.written
}

/// Скільки байтів Mac записав у відповідь. Жоден такий вхід не має закінчитися
/// успіхом чи торкнутися стану.
fn answered(host: &Mac, input: Vec<u8>, case: &str) -> usize {
    let mut conn = Mem::new(input);
    assert!(handle(&mut conn, host).is_err(), "{case}: успіх на смітті");
    assert_eq!(host.touched(), 0, "{case}: чужий дістався до стану");
    conn.written.len()
}

#[test]
fn garbage_never_panics_or_answers() {
    let mut rng = Rng(SEED);
    let host = Mac::new(false);
    let key = device_key();
    for i in 0..20_000 {
        let input = rng.garbage();
        assert_eq!(answered(&host, input.clone(), &format!("вхід {i}")), 0);
        let _ = Invite::from_qr(&String::from_utf8_lossy(&input));
        assert!(read(&input).is_err(), "вхід {i}: сміття прочиталось");
        assert!(open(&key, &input).is_err(), "вхід {i}: сміття відкрилось");
    }
}

#[test]
fn right_intro_then_garbage_gets_no_answer() {
    let mut rng = Rng(SEED);
    for known in [false, true] {
        let host = Mac::new(known);
        for (kind, id) in [(KIND_SESSION, DEVICE), (KIND_PAIR, INVITE)] {
            for i in 0..200 {
                let mut input = intro(kind, &id);
                // Половина входів — кадр правильної довжини: лише такий
                // доходить до перевірки шифрування.
                if i % 2 == 0 {
                    input.extend(frame(&rng.bytes(48)));
                }
                input.extend(rng.garbage());
                let case = format!("known={known} kind={kind} вхід {i}");
                assert_eq!(answered(&host, input, &case), 0, "{case}");
            }
        }
    }
}

#[test]
fn damaged_handshake_gets_no_answer() {
    let host = Mac::new(true);
    for kind in [KIND_SESSION, KIND_PAIR] {
        let prefix = real_prefix(kind);
        for at in 0..prefix.len() {
            let mut input = prefix.clone();
            input[at] ^= 1;
            let case = format!("kind={kind} байт {at}");
            assert_eq!(answered(&host, input, &case), 0, "{case}");
            let cut = prefix[..at].to_vec();
            assert_eq!(answered(&host, cut, &case), 0, "обрив, {case}");
        }
    }
}

// Повторити записаний початок може будь-хто в мережі. Mac відповідає рівно
// рукостисканням і далі нічого: без ключа не скласти першого повідомлення.
#[test]
fn replayed_handshake_then_garbage_gets_only_the_handshake() {
    let mut rng = Rng(SEED);
    let host = Mac::new(true);
    for kind in [KIND_SESSION, KIND_PAIR] {
        let prefix = real_prefix(kind);
        for i in 0..30 {
            let mut input = prefix.clone();
            if i % 2 == 1 {
                let len = 1 + rng.below(100);
                input.extend(frame(&rng.bytes(len)));
            }
            if i > 0 {
                input.extend(rng.garbage());
            }
            let case = format!("kind={kind} вхід {i}");
            assert_eq!(answered(&host, input, &case), REPLY_FRAME, "{case}");
        }
    }
}

// Випадкові байти відсіюються на першому ж знаку, тому глибші гілки розборів
// перевіряються на зіпсованих справжніх даних.
#[test]
fn damaged_real_data_never_panics() {
    let mut rng = Rng(SEED);

    let qr = invite().to_qr().into_bytes();
    for _ in 0..2_000 {
        let mut bad = qr.clone();
        let at = rng.below(bad.len());
        bad[at] = rng.next() as u8;
        bad.truncate(1 + rng.below(bad.len() + 8));
        let text = String::from_utf8_lossy(&bad);
        if let Ok(got) = Invite::from_qr(&text) {
            assert_eq!(got.to_qr(), text.trim(), "прийнято не канонічний запис");
        }
    }

    let demo = include_bytes!("demo.json");
    for _ in 0..500 {
        let mut bad = demo.to_vec();
        let at = rng.below(bad.len());
        bad[at] = rng.next() as u8;
        let _ = read(&bad);
    }

    let key = device_key();
    let sealed = seal(&key, 1_797_923_640, b"{}").unwrap();
    for at in 0..sealed.len() {
        let mut bad = sealed.clone();
        bad[at] ^= 1;
        assert!(open(&key, &bad).is_err(), "байт {at}: підміна пройшла");
        assert!(
            open(&key, &sealed[..at]).is_err(),
            "обрив на {at} відкрився"
        );
    }
}
