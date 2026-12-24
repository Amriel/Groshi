//! Підставний `Host`, справжні сокети та обгортки, що псують, пишуть і рвуть потік.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::server::handle_with;
use crate::session::Limits;
use crate::{
    Conn, Device, Error, Host, Id, Order, Outcome, Prepared, Secret, Served, SnapshotFor, TcpConn,
};

pub const ID: Id = [7; 16];
pub const INVITE_ID: Id = [5; 16];

pub fn invite_secret() -> Secret {
    Secret::from_bytes([11; 32])
}

pub fn key() -> Secret {
    Secret::from_bytes([42; 32])
}

pub fn short_limits() -> Limits {
    Limits {
        hello: Duration::from_millis(300),
        session: Duration::from_secs(1),
        beat: Duration::from_millis(600),
        pair: Duration::from_millis(1500),
    }
}

/// Пара (телефон, Mac). Власний строк є одразу: тест, що читає з неї напряму,
/// не має змоги зависнути.
pub fn pair_conns() -> (TcpConn, TcpConn) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let a = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (b, _) = listener.accept().unwrap();
    let limit = Duration::from_secs(10);
    (
        TcpConn::new(a, limit).unwrap(),
        TcpConn::new(b, limit).unwrap(),
    )
}

#[derive(Clone)]
pub enum Answer {
    Ready(Vec<u8>),
    NotReady,
    Unsupported,
}

/// Що трапилось із пристроєм між першим і другим запитом `device`.
#[derive(Clone, Copy)]
pub enum Later {
    Revoked,
    Gone,
}

pub struct FakeHost {
    pub revoked: bool,
    pub later: Option<Later>,
    pub answer: Answer,
    pub device_calls: AtomicUsize,
    pub snapshot_calls: AtomicUsize,
    pub versions: Mutex<Vec<u16>>,
    pub stale: bool,

    pub has_invite: bool,
    /// `invite` ще віддає секрет, а `burn_invite` вже відмовляє: так виглядає
    /// перегонка двох з'єднань за одне запрошення.
    pub burn_fails: bool,
    pub save_fails: bool,
    burned: AtomicBool,
    pub burn_calls: AtomicUsize,
    /// Спершу вводиться черга, далі те, що прийде каналом від «екрана телефона».
    pub codes: Mutex<VecDeque<String>>,
    pub screen: Mutex<Option<Receiver<String>>>,
    pub tries: Mutex<Vec<u8>>,
    /// Показане зараз запрошення; інші вважаються заміненими.
    current: Mutex<Id>,
    /// Замінити запрошення, щойно код віддано: між введенням і збереженням.
    pub replace_after_code: Option<Id>,
    /// Для яких запрошень бібліотека просила код і збереження.
    pub asked: Mutex<Vec<Id>>,
    pub saved_for: Mutex<Vec<Id>>,
    pub saved: Mutex<Vec<(Id, [u8; 32])>>,

    /// Відповідь на наступну команду; порожньо — `Off`.
    pub outcome: Mutex<Option<Outcome>>,
    /// Команди, що дійшли до `change`.
    pub changes: Mutex<Vec<Order>>,
    /// Відкликати посеред обміну: тест вмикає між кадрами.
    pub revoked_now: AtomicBool,
    /// Відкликати, поки команда застосовується.
    pub revoke_in_change: AtomicBool,
}

impl FakeHost {
    pub fn new(answer: Answer) -> Self {
        FakeHost {
            revoked: false,
            later: None,
            answer,
            device_calls: AtomicUsize::new(0),
            snapshot_calls: AtomicUsize::new(0),
            versions: Mutex::new(Vec::new()),
            stale: false,
            current: Mutex::new(INVITE_ID),
            replace_after_code: None,
            asked: Mutex::new(Vec::new()),
            saved_for: Mutex::new(Vec::new()),
            has_invite: false,
            burn_fails: false,
            save_fails: false,
            burned: AtomicBool::new(false),
            burn_calls: AtomicUsize::new(0),
            codes: Mutex::new(VecDeque::new()),
            screen: Mutex::new(None),
            tries: Mutex::new(Vec::new()),
            saved: Mutex::new(Vec::new()),
            outcome: Mutex::new(None),
            changes: Mutex::new(Vec::new()),
            revoked_now: AtomicBool::new(false),
            revoke_in_change: AtomicBool::new(false),
        }
    }

    /// Mac із чинним запрошенням.
    pub fn inviting() -> Self {
        let mut host = Self::new(Answer::Ready(b"0123456789".to_vec()));
        host.has_invite = true;
        host
    }

    /// Mac показав новий QR замість попереднього.
    pub fn replace_invite(&self, id: Id) {
        *self.current.lock().unwrap() = id;
        self.burned.store(false, Ordering::SeqCst);
    }

    pub fn burns(&self) -> usize {
        self.burn_calls.load(Ordering::SeqCst)
    }

    pub fn saved(&self) -> Vec<(Id, [u8; 32])> {
        self.saved.lock().unwrap().clone()
    }

    pub fn tries(&self) -> Vec<u8> {
        self.tries.lock().unwrap().clone()
    }

    pub fn ready(data: &[u8]) -> Arc<Self> {
        Arc::new(Self::new(Answer::Ready(data.to_vec())))
    }

    pub fn snapshots(&self) -> usize {
        self.snapshot_calls.load(Ordering::SeqCst)
    }
}

impl Host for FakeHost {
    fn device(&self, id: &Id) -> Option<Device> {
        let before = self.device_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(later) = self.later.filter(|_| before > 0) {
            return match later {
                Later::Revoked => Some(Device::Revoked(key())),
                Later::Gone => None,
            };
        }
        let saved = self.saved.lock().unwrap();
        if let Some(at) = saved.iter().position(|(saved, _)| saved == id) {
            let key = Secret::from_bytes(saved[at].1);
            // Попередні телефони відкликані, а не забуті.
            return Some(if at + 1 == saved.len() {
                Device::Active(key)
            } else {
                Device::Revoked(key)
            });
        }
        if *id != ID {
            None
        } else if self.revoked || self.revoked_now.load(Ordering::SeqCst) {
            Some(Device::Revoked(key()))
        } else {
            Some(Device::Active(key()))
        }
    }

    fn snapshot(&self, version: u16) -> SnapshotFor {
        self.snapshot_calls.fetch_add(1, Ordering::SeqCst);
        self.versions.lock().unwrap().push(version);
        match &self.answer {
            Answer::Ready(data) => SnapshotFor::Ready {
                snapshot: Prepared::raw(data.clone()),
                stale: self.stale,
            },
            Answer::NotReady => SnapshotFor::NotReady,
            Answer::Unsupported => SnapshotFor::Unsupported,
        }
    }

    fn change(&self, _: &Id, order: Order) -> Outcome {
        self.changes.lock().unwrap().push(order);
        if self.revoke_in_change.load(Ordering::SeqCst) {
            self.revoked_now.store(true, Ordering::SeqCst);
        }
        self.outcome.lock().unwrap().take().unwrap_or(Outcome::Off)
    }

    fn invite(&self, id: &Id) -> Option<Secret> {
        let alive = self.burn_fails || !self.burned.load(Ordering::SeqCst);
        (self.has_invite && *id == *self.current.lock().unwrap() && alive).then(invite_secret)
    }

    fn burn_invite(&self, _: &Id) -> bool {
        self.burn_calls.fetch_add(1, Ordering::SeqCst);
        !self.burned.swap(true, Ordering::SeqCst) && !self.burn_fails
    }

    fn next_code(&self, invite: &Id, tries_left: u8) -> Option<String> {
        self.asked.lock().unwrap().push(*invite);
        self.tries.lock().unwrap().push(tries_left);
        // Зі строком: зіпсований обмін може так і не показати код.
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            {
                // Замки лише на крок: друга спроба не має чекати на першу, а
                // заміна запрошення мусить перервати вже розпочате чекання.
                let mut current = self.current.lock().unwrap();
                if *current != *invite {
                    return None;
                }
                let typed = match self.codes.lock().unwrap().pop_front() {
                    Some(code) => Ok(code),
                    None => self.screen.lock().unwrap().as_ref()?.try_recv(),
                };
                match typed {
                    Ok(code) => {
                        if let Some(next) = self.replace_after_code {
                            *current = next;
                        }
                        return Some(code);
                    }
                    Err(TryRecvError::Disconnected) => return None,
                    Err(TryRecvError::Empty) => {}
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        None
    }

    fn save_device(&self, invite: &Id, id: &Id, key: &Secret) -> bool {
        let current = self.current.lock().unwrap();
        if self.save_fails || *current != *invite {
            return false;
        }
        self.saved_for.lock().unwrap().push(*invite);
        self.saved.lock().unwrap().push((*id, *key.expose()));
        true
    }
}

/// Mac в окремому потоці. Повертає результат і все, що він записав у мережу;
/// з'єднання закривається разом із потоком, інакше телефон не побачив би кінця.
pub fn serve<C: Conn + Send + 'static>(
    conn: C,
    host: Arc<FakeHost>,
    limits: Limits,
) -> JoinHandle<(Result<Served, Error>, Vec<u8>)> {
    thread::spawn(move || {
        let mut tap = Tap::new(conn);
        let got = handle_with(&mut tap, host.as_ref(), &limits);
        (got, tap.written)
    })
}

/// Записує все передане в обидва боки.
pub struct Tap<C> {
    inner: C,
    pub written: Vec<u8>,
    pub read: Vec<u8>,
}

impl<C> Tap<C> {
    pub fn new(inner: C) -> Self {
        Tap {
            inner,
            written: Vec::new(),
            read: Vec::new(),
        }
    }
}

impl<C: Read> Read for Tap<C> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read.extend_from_slice(&buf[..n]);
        Ok(n)
    }
}

impl<C: Write> Write for Tap<C> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.written.extend_from_slice(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<C: Conn> Conn for Tap<C> {
    fn limit(&mut self, total: Duration) -> Result<(), Error> {
        self.inner.limit(total)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Dir {
    Write,
    Read,
}

/// Псує один байт за наскрізним зміщенням у потоці одного напрямку.
pub struct Flip<C> {
    inner: C,
    at: Option<(Dir, usize, u8)>,
    written: usize,
    read: usize,
}

impl<C> Flip<C> {
    pub fn new(inner: C, at: Option<(Dir, usize, u8)>) -> Self {
        Flip {
            inner,
            at,
            written: 0,
            read: 0,
        }
    }
}

impl<C: Read> Read for Flip<C> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if let Some((Dir::Read, pos, mask)) = self.at {
            if pos >= self.read && pos < self.read + n {
                buf[pos - self.read] ^= mask;
            }
        }
        self.read += n;
        Ok(n)
    }
}

impl<C: Write> Write for Flip<C> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut copy = buf.to_vec();
        if let Some((Dir::Write, pos, mask)) = self.at {
            if pos >= self.written && pos < self.written + copy.len() {
                copy[pos - self.written] ^= mask;
            }
        }
        let n = self.inner.write(&copy)?;
        self.written += n;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<C: Conn> Conn for Flip<C> {
    fn limit(&mut self, total: Duration) -> Result<(), Error> {
        self.inner.limit(total)
    }
}

/// Рве запис після `left` байтів: так виглядає VPN, що зник посеред передачі.
pub struct Cut<C> {
    pub inner: C,
    pub left: usize,
}

impl<C: Read> Read for Cut<C> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

impl<C: Write> Write for Cut<C> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let n = self.inner.write(&buf[..buf.len().min(self.left)])?;
        self.left -= n;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<C: Conn> Conn for Cut<C> {
    fn limit(&mut self, total: Duration) -> Result<(), Error> {
        self.inner.limit(total)
    }
}
