//! Міст між `phone-core` і SwiftUI. Swift отримує лише готові значення та
//! непрозорі для нього блоки байтів.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use phone_core::{Error, Invite, Reply, Secret, TcpConn, SNAP_V};
use zeroize::Zeroizing;

mod ask;
mod draft;
mod estimate;
mod invoice;
mod keep;
mod keys;
mod ledger;
mod markup;
mod money;
mod number;
mod period;
mod send;
mod when;

#[cfg(test)]
mod tests;

pub use ask::{AnswerEvents, Answered, Live};
pub use draft::{
    ask::Asked,
    entry::{FormField, FormFieldId, FormInput, FormKind, FormOption, FormView},
    outbox::{InvoiceFile, Request, Sent, SentKind},
    view::{
        Conflict, EstimateRow, EstimateSums, EstimateView, FieldView, ProjectState, WorkTypeView,
    },
    DraftError, Drafts, EstimateField, Outgoing, PendingRow, RowField, UndoPlace, UndoView,
};
pub use invoice::{
    CurrencyChoice, FormatChoice, InvoiceCurrency, InvoiceField, InvoiceForm, InvoiceFormView,
    InvoiceFormat, OpenQuestion, PriceChoice, PriceKind,
};
pub use keep::{
    check_marks, marks_after_contact, marks_from_bytes, marks_to_bytes, Marks, Verdict,
};
#[cfg(feature = "demo")]
pub use ledger::demo::{demo_ledger, probe_ledger, probe_totals};
#[cfg(feature = "demo")]
pub use ledger::demo_mac::demo_phone;
pub use ledger::{
    advisor::{AdvisorView, ChatRow, ChatView, LimitView, SaidView, SuggestView},
    bills::{BillRow, Bills},
    card::{CardRow, OpCard},
    debts::{DebtRow, Debtor, Debts},
    edit::{BankView, DebtCard, OpDebtView, OpEdit, OpTagKind, RefundPick, TagChoice},
    fop::{FopCard, FopRow, FopTerm},
    home::{Alert, AlertKind, CapPart, CatRow, Change, Dot, Home, MonthCard},
    invest::{
        asset::{Asset, DealRow, SpanTab},
        curve::{Curve, CurveMark, CurveOf, CurvePoint, Moves, PortWindow, PriceSpan, WindowTab},
        divs::{DivAhead, DivBar, DivMonthCard, DivPaidRow, DivTab, Divs},
        goal::GoalCard,
        split::{PortSplit, SplitStep, SplitTab},
        taxes::{TaxCard, TaxRow, Taxes},
        watch::WatchRow,
        PortBar, PortTile,
    },
    more::{AccountRow, CategoryCard, ForecastCard, MonthBar, NameRow, PeriodMore, SubRow, Trend},
    ops::{OpDay, OpFilter, OpRow, OpSort, OpsQuery, OpsSpan},
    pays::{PayMonth, PayRow},
    port::{Fact, Half, PlatRow, Port, PortLink, PortPage, PosGroup, PosRow},
    projects::{
        ClientGroup, InvoiceState, ProjectFilter, ProjectRow, Projects, TemplateRow, TotalCard,
    },
    status::{Fresh, Reach, Source, Status},
    subs::{RegularCard, RegularRow, Regulars},
    Currency, Ledger,
};
pub use markup::{Cell, Run, TextBlock};
pub use money::{hidden_spoken, Phrase, Sum, Tone};
pub use period::{Bounds, Brief, CalDay, CalMonth, CalPick, CalYear, OpsList, OpsSum, Period};

uniffi::setup_scaffolding!();

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Без секретів, адрес і вмісту даних: текст потрапляє на екран.
#[derive(Debug, PartialEq, uniffi::Error)]
pub enum PhoneError {
    BadQr,
    WrongBuild,
    Unreachable { why: String },
    Denied,
    Revoked,
    NotReady,
    NeedUpdate,
    BadKeys,
    BadCopy,
    Other { why: String },
}

impl std::fmt::Display for PhoneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for PhoneError {}

#[uniffi::export(with_foreign)]
pub trait PairEvents: Send + Sync {
    fn show_code(&self, code: String);
    /// `false` — ключі не збережено, підключення не відбулося.
    fn store(&self, keys: Vec<u8>) -> bool;
}

fn other(why: &str) -> PhoneError {
    PhoneError::Other { why: why.into() }
}

fn unreachable(why: &str) -> PhoneError {
    PhoneError::Unreachable { why: why.into() }
}

/// Системні назви англійські, а текст читає людина.
fn reason(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::ConnectionRefused => "«Гроші» на ньому не відповідають",
        ErrorKind::TimedOut | ErrorKind::WouldBlock => "немає відповіді",
        ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable => "немає шляху до нього",
        ErrorKind::PermissionDenied => "iPhone не дозволив з'єднання",
        ErrorKind::NetworkDown | ErrorKind::NotConnected => "немає мережі",
        _ => "з'єднання обірвалося",
    }
}

// Лише для обміну з Mac: та сама помилка шифрування в копії означає інше, тому
// спільного `From` немає. `Revoked` тут немає навмисно: ця відповідь стирає
// ключі, тож її дає тільки сам Mac усередині сесії.
fn net_error(e: Error) -> PhoneError {
    match e {
        Error::Io(kind) => unreachable(reason(kind)),
        Error::Closed => unreachable("з'єднання закрито"),
        Error::Crypto => unreachable("не вдалося встановити захищений зв'язок"),
        Error::Version => PhoneError::NeedUpdate,
        Error::Denied => PhoneError::Denied,
        Error::Protocol => other("порушення протоколу"),
        Error::TooLarge => other("завеликі дані"),
        // Текст `BadSnapshot` назовні не пересилаємо.
        Error::BadSnapshot(_) => other("знімок не прочитано"),
        Error::Unknown => other("невідомий пристрій"),
    }
}

fn dial(addr: SocketAddr) -> Result<TcpStream, PhoneError> {
    TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| unreachable(reason(e.kind())))
}

fn connect(addr: SocketAddr) -> Result<TcpConn, PhoneError> {
    TcpConn::new(dial(addr)?, CONNECT_TIMEOUT).map_err(net_error)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

#[uniffi::export]
pub fn pair(qr: String, port: u16, events: Arc<dyn PairEvents>) -> Result<(), PhoneError> {
    pair_to(qr, port, events, phone_core::from_tailnet)
}

fn pair_to(
    qr: String,
    port: u16,
    events: Arc<dyn PairEvents>,
    allowed: fn(Ipv4Addr) -> bool,
) -> Result<(), PhoneError> {
    let qr = Zeroizing::new(qr);
    let invite = Invite::from_qr(&qr).map_err(|_| PhoneError::BadQr)?;
    let addr = invite.addr;
    // Тестова й справжня апки різняться портом: чужий QR не має навіть
    // дістатися до Mac, інакше спалив би запрошення й змішав дані.
    if addr.port() != port {
        return Err(PhoneError::WrongBuild);
    }
    // Mac слухає лише в Tailscale: інша адреса в QR означає підроблений код, і
    // ключ пішов би чужій машині.
    if !matches!(addr.ip(), IpAddr::V4(ip) if allowed(ip)) {
        return Err(PhoneError::BadQr);
    }
    // До з'єднання: відмова генератора не має спалити запрошення.
    let copy_key = Secret::random().map_err(|_| other("немає системної випадковості"))?;
    let mut conn = connect(addr)?;
    let not_stored = AtomicBool::new(false);
    // Один скан — одна спроба: автоповтору немає навмисно.
    let done = phone_core::pair(
        &mut conn,
        invite,
        |code| events.show_code(code.to_string()),
        |id, key| {
            let block = keys::encode(id, key, &copy_key, addr);
            let ok = events.store(block.to_vec());
            not_stored.store(!ok, Ordering::SeqCst);
            ok
        },
    );
    // Бібліотека каже тут `Denied`, а відмовив не Mac, а власне сховище.
    if not_stored.load(Ordering::SeqCst) {
        return Err(other("ключі не збережено"));
    }
    done.map_err(net_error)
}

#[derive(uniffi::Object)]
pub struct Phone {
    keys: keys::Keys,
    closed: AtomicBool,
    /// Копії сокетів усіх запитів, що тривають: щоб `close` міг їх обірвати.
    sockets: Mutex<Sockets>,
    /// Будить сон між повторами: замкнена апка не чекає.
    woke: Condvar,
    /// Фальшивий Mac у памʼяті для симулятора.
    #[cfg(feature = "demo")]
    fake: Option<ledger::demo_mac::FakeMac>,
}

/// Відповідь «Порадника» йде довго, а поряд беруть знімок і шлють зміни, тож
/// сокетів кілька і кожен запит має свій номер.
#[derive(Default)]
struct Sockets {
    next: u64,
    open: Vec<(u64, TcpStream)>,
}

/// Прибирає свій сокет на всіх виходах із запиту.
struct Held<'a>(&'a Phone, u64);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.sockets().open.retain(|(id, _)| *id != self.1);
    }
}

impl Phone {
    fn new(keys: keys::Keys) -> Self {
        Phone {
            keys,
            closed: AtomicBool::new(false),
            sockets: Mutex::default(),
            woke: Condvar::new(),
            #[cfg(feature = "demo")]
            fake: None,
        }
    }

    fn sockets(&self) -> MutexGuard<'_, Sockets> {
        self.sockets.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    fn still_open(&self) -> Result<(), PhoneError> {
        if self.is_closed() {
            return Err(unreachable("з'єднання закрито"));
        }
        Ok(())
    }

    /// Сон, який перериває `close`; `false` — апку замкнули.
    fn pause(&self, time: Duration) -> bool {
        // Ознака перевіряється під тим самим замком, яким `close` проходить
        // перед сигналом, тож сигнал не загубиться.
        let slept = self
            .woke
            .wait_timeout_while(self.sockets(), time, |_| !self.is_closed());
        drop(slept.unwrap_or_else(PoisonError::into_inner));
        !self.is_closed()
    }

    /// Зʼєднання, яке `close` обірве, доки живий другий член пари.
    fn connection(&self) -> Result<(TcpConn, Held<'_>), PhoneError> {
        self.still_open()?;
        let stream = dial(self.keys.addr)?;
        // Без копії `close` не обірвав би запит, тож краще його не починати.
        let copy = stream
            .try_clone()
            .map_err(|e| unreachable(reason(e.kind())))?;
        let held = {
            let mut sockets = self.sockets();
            sockets.next = sockets.next.wrapping_add(1);
            let id = sockets.next;
            sockets.open.push((id, copy));
            Held(self, id)
        };
        self.still_open()?;
        let conn = TcpConn::new(stream, CONNECT_TIMEOUT).map_err(net_error)?;
        Ok((conn, held))
    }
}

// Вручну: всередині ключі й адреса Mac.
impl std::fmt::Debug for Phone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Phone(…)")
    }
}

#[derive(uniffi::Record)]
pub struct Fetched {
    pub ledger: Arc<Ledger>,
    pub sealed: Vec<u8>,
    pub saved_at: i64,
    pub total_ms: u64,
}

// Вручну: всередині дані й копія.
impl std::fmt::Debug for Fetched {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Fetched(…)")
    }
}

#[uniffi::export]
impl Phone {
    #[uniffi::constructor]
    pub fn unlock(keys: Vec<u8>) -> Result<Arc<Self>, PhoneError> {
        let block = Zeroizing::new(keys);
        let keys = keys::decode(&block).ok_or(PhoneError::BadKeys)?;
        Ok(Arc::new(Phone::new(keys)))
    }

    /// Замок і стирання: кличеться з головного потоку, тому нічого не чекає.
    pub fn close(&self) {
        // Спершу ознака, потім сокети: запит робить навпаки, тож вікна немає.
        self.closed.store(true, Ordering::SeqCst);
        for (_, socket) in &self.sockets().open {
            // Помилка означає, що зʼєднання вже розірване.
            let _ = socket.shutdown(Shutdown::Both);
        }
        self.woke.notify_all();
    }

    pub fn fetch(&self) -> Result<Fetched, PhoneError> {
        let started = Instant::now();
        #[cfg(feature = "demo")]
        if let Some(fake) = &self.fake {
            self.still_open()?;
            return fake.fetch(&self.keys.copy_key, now());
        }
        let (mut conn, _held) = self.connection()?;
        let reply = phone_core::fetch(&mut conn, &self.keys.id, &self.keys.key, SNAP_V)
            .map_err(net_error)?;
        let (data, stale) = match reply {
            Reply::Snapshot { data, stale } => (Zeroizing::new(data), stale),
            Reply::NotReady => return Err(PhoneError::NotReady),
            Reply::NeedUpdate => return Err(PhoneError::NeedUpdate),
            Reply::Revoked => return Err(PhoneError::Revoked),
        };
        let snap = phone_core::read(&data).map_err(net_error)?;
        let saved_at = now();
        let sealed = phone_core::seal(&self.keys.copy_key, saved_at, &data)
            .map_err(|_| other("копію не зашифровано"))?;
        Ok(Fetched {
            ledger: Arc::new(Ledger::new(snap, saved_at, stale)),
            sealed,
            saved_at,
            total_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        })
    }

    /// `min_saved_at` — час останньої записаної копії: давнішу хтось підклав.
    pub fn open_copy(&self, sealed: Vec<u8>, min_saved_at: i64) -> Result<Arc<Ledger>, PhoneError> {
        let (saved_at, data) =
            phone_core::open(&self.keys.copy_key, &sealed).map_err(|_| PhoneError::BadCopy)?;
        let data = Zeroizing::new(data);
        if saved_at < min_saved_at {
            return Err(PhoneError::BadCopy);
        }
        let snap = phone_core::read(&data).map_err(|e| match e {
            Error::Version => PhoneError::NeedUpdate,
            _ => PhoneError::BadCopy,
        })?;
        Ok(Arc::new(Ledger::new(snap, saved_at, false)))
    }
}
