//! Слухач для телефона: хто може зʼєднатися, що йому віддати, як його
//! підключити. Про Tauri тут нічого немає: апка стоїть за трейтом `Shell`.
//!
//! Порядок замків завжди один: `gate` → `keys` і `gate` → `writing` → `state`,
//! ніколи навпаки. Замок `state` короткий: під ним не читають Keychain, не
//! кличуть Tailscale, не пишуть на диск і не шлють подій.
//!
//! `writing` тримається лише навколо перевірки права й запису зміни з телефона
//! або передачі його питання вікну. Відʼєднання, вимкнення доступу, змін чи
//! питань і новий телефон спершу ставлять свою позначку в `state`, а тоді
//! коротко беруть `writing`: коли кнопка на Mac спрацювала, ні запису, ні нового
//! питання вже немає й не буде. Під ним не чіпають Keychain, тож запит macOS, що
//! чекає на людину, запису не тримає. Замки черги команд (`change::Desk`) і
//! питань (`ask::Asks`) власні, під ними нічого іншого не беруть.

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use phone_core::{
    handle, Allow, Change, Device, Error, Host, Id, Invite, Look, Order, Outcome, Question,
    Refusal, Secret, Served, SnapshotFor, TcpConn, CODE_TRIES, INVITE_TTL,
};
use qrcode::{Color, EcLevel, QrCode};
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tauri::async_runtime::{channel, Receiver, Sender};
use zeroize::Zeroizing;

use super::ask::{Asks, Said};
use super::change::{self, Desk, Right};
use super::keys::Keys;
use super::snap::{Silent, Snap};
use super::tail::{from_tailnet, is_old, Tail, Tailscale, Why};

/// Стільки невдач за `FAILURE_WINDOW` — привід сказати людині.
const FAILURES: usize = 5;
const FAILURE_WINDOW: Duration = Duration::from_secs(600);
const ALARM_PAUSE: Duration = Duration::from_secs(3600);

/// Що потрібно від апки.
pub trait Shell: Send + Sync {
    /// Щось зі стану для екрана змінилось.
    fn changed(&self);
    /// Попросити вебвʼю порахувати знімок.
    fn pull(&self, n: u64);
    /// Системне сповіщення про невдалі спроби.
    fn alarm(&self);
    /// Стан апки: у ньому хеш коду на вхід. Помилка — стан є, але не читається.
    fn state(&self) -> Result<Value, String>;
    /// Передати команду телефона головному вікну; `order` — її номер hex.
    fn change(&self, n: u64, order: &str, change: &Change);
    /// Передати питання «Порадникові» головному вікну; `id` — його номер hex.
    fn ask(&self, n: u64, id: &str, question: &Question);
    /// Зупинити відповідь; `None` — на будь-яке питання з телефона.
    fn ask_stop(&self, id: Option<&str>);
    /// Записати зміну одним разом. Порожній `set` нічого не пише.
    fn apply(&self, day: &str, set: Map<String, Value>) -> Result<(), String>;
}

/// Межі й строки. Окремо, щоб тести не чекали хвилинами.
pub struct Config {
    pub port: u16,
    pub real: bool,
    pub allow: fn(Ipv4Addr) -> bool,
    pub max_total: usize,
    pub max_per_ip: usize,
    /// Як часто перевіряти, що адреса ще наша.
    pub alive: Duration,
    /// Пауза перед новою спробою, коли слухача немає.
    pub retry: Duration,
    /// Як часто перепитувати Tailscale, коли слухач є.
    pub full: Duration,
    pub refresh: Duration,
    pub snapshot: Duration,
    pub code: Duration,
    pub invite: Duration,
    pub conn: Duration,
    pub pin_pause: Duration,
    /// Строк команди телефона разом із чеканням на попередню.
    pub change: Duration,
    /// Скільки ще чекати на запис, що вже почався.
    pub change_late: Duration,
    /// Скільки чекати, доки вікно озветься на питання.
    pub ask: Duration,
    /// Як часто казати телефонові, що відповідь ще пишеться.
    pub ask_beat: Duration,
    /// Скільки збирати слова в один крок.
    pub ask_gap: Duration,
}

impl Config {
    pub fn new(port: u16, real: bool) -> Self {
        Config {
            port,
            real,
            allow: from_tailnet,
            max_total: 4,
            // Відповідь «Порадника» тримає зʼєднання, а поряд телефон бере знімок і
            // може натиснути «Зупинити».
            max_per_ip: 3,
            alive: Duration::from_secs(30),
            retry: Duration::from_secs(60),
            full: Duration::from_secs(600),
            refresh: Duration::from_secs(300),
            snapshot: Duration::from_secs(3),
            code: Duration::from_secs(120),
            invite: INVITE_TTL,
            conn: Duration::from_secs(150),
            pin_pause: Duration::from_secs(1),
            change: Duration::from_secs(15),
            change_late: Duration::from_secs(5),
            ask: Duration::from_secs(20),
            ask_beat: Duration::from_secs(5),
            ask_gap: Duration::from_millis(120),
        }
    }
}

/// Договір з екраном «Телефон».
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Status {
    pub on: bool,
    pub why: Option<&'static str>,
    pub listening: bool,
    pub port: u16,
    pub old: bool,
    pub paired_at: Option<i64>,
    /// Чи дозволені зміни з телефона.
    pub change: bool,
    /// Чи дозволено питати «Порадника» з телефона.
    pub ask: bool,
    pub seen_at: Option<i64>,
    pub snap_at: Option<i64>,
    pub snap_why: Option<&'static str>,
    pub pair: Option<PairView>,
    pub last_pair: Option<&'static str>,
    /// Вимкнення чи відʼєднання діє в памʼяті, але в Keychain не лягло.
    pub unsaved: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "step", rename_all = "lowercase")]
pub enum PairView {
    Qr { left: u64 },
    Code { tries: u8, left: u64 },
}

/// QR для екрана: матриця рядками зверху вниз, без тихої зони.
#[derive(Serialize)]
pub struct Qr {
    pub size: usize,
    pub bits: String,
    pub left: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Paired {
    Ok,
    Denied,
    Expired,
    NoPq,
    Failed,
}

impl Paired {
    fn name(self) -> &'static str {
        match self {
            Paired::Ok => "ok",
            Paired::Denied => "denied",
            Paired::Expired => "expired",
            Paired::NoPq => "no_pq",
            Paired::Failed => "failed",
        }
    }
}

fn why_name(why: Why) -> &'static str {
    match why {
        Why::NoApp => "no_app",
        Why::Off => "off",
        Why::NoAddr => "no_addr",
        Why::Old => "old",
        Why::PortBusy => "port_busy",
        Why::Keychain => "keychain",
    }
}

#[derive(Clone, Copy, PartialEq)]
enum KeyState {
    Unread,
    Ready,
    /// Читати знову — лише з дії людини: інакше запит macOS виринав би сам.
    Failed,
}

#[derive(Clone, Copy)]
struct Live {
    addr: SocketAddr,
    /// Власна адреса Mac у Tailscale.
    own: Ipv4Addr,
    /// Чому новий телефон не підключити, хоч слухач і працює.
    limit: Option<Why>,
}

fn limit(tail: &Tail) -> Option<Why> {
    is_old(tail).then_some(Why::Old)
}

struct CodeWait {
    tries: u8,
    deadline: Instant,
    waiting: bool,
    entered: Option<Zeroizing<String>>,
}

struct Pairing {
    id: Id,
    secret: Secret,
    deadline: Instant,
    burned: bool,
    code: Option<CodeWait>,
}

struct State {
    on: bool,
    keys: KeyState,
    stopped: bool,
    why: Option<Why>,
    live: Option<Live>,
    /// Не чекати наступної спроби: людина щойно щось зробила.
    kick: bool,
    /// Росте, коли слухач перестає діяти: старі зʼєднання більше нічого не
    /// отримують.
    epoch: u64,
    /// Росте з кожним відʼєднанням. Окремо від `epoch`: відкликаному телефонові
    /// треба ще сказати, що його відʼєднано.
    revokes: u64,
    invite: Option<Pairing>,
    last_pair: Option<Paired>,
    paired_at: Option<i64>,
    /// Копія дозволів із `Keys`, як `on`: перевірки й `status()` не чекають на
    /// його замок.
    allow: Allow,
    /// Копія з `Keys`: `status()` не може чекати на його замок, доки macOS чекає
    /// на людину.
    unsaved: bool,
    seen_at: Option<i64>,
    failures: Vec<Instant>,
    alarmed: Option<Instant>,
    connections: Vec<Ipv4Addr>,
    published: Option<Status>,
}

pub struct Phone {
    cfg: Config,
    tail: Box<dyn Tailscale>,
    keys: Keys,
    snap: Snap,
    shell: Box<dyn Shell>,
    /// Підключення, відʼєднання, вмикання й усе, що пише в Keychain, ідуть по
    /// черзі.
    gate: Mutex<()>,
    pin: Mutex<()>,
    /// Перевірка права й запис зміни з телефона чи передача його питання.
    writing: Mutex<()>,
    desk: Desk,
    asks: Asks,
    state: Mutex<State>,
    code_news: Condvar,
    wake: Sender<()>,
    wake_end: Mutex<Option<Receiver<()>>>,
    done: Mutex<Option<mpsc::Receiver<()>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Послаблення для перевірок: консольний клієнт на тому ж Mac `hybrid-pq` мати
/// не може. Єдине місце, де вимогу знято.
fn pq_exempt(real: bool, peer: Ipv4Addr, own: Ipv4Addr) -> bool {
    !real && peer == own
}

const PIN_DAMAGED: &str = "Код апки не читається. Задайте його знову";

enum PinRecord {
    Open,
    Set { hash: String, salt: String },
    Damaged,
}

// Те, чого не вдалося зрозуміти, не означає «коду немає».
fn pin_record(state: &Value) -> PinRecord {
    match state.get("pinHash") {
        None | Some(Value::Null) => PinRecord::Open,
        Some(Value::String(h)) if h.is_empty() => PinRecord::Open,
        Some(Value::String(hash)) => match state.get("pinSalt") {
            Some(Value::String(salt)) => PinRecord::Set {
                hash: hash.clone(),
                salt: salt.clone(),
            },
            _ => PinRecord::Damaged,
        },
        Some(_) => PinRecord::Damaged,
    }
}

/// Те саме, що `pinHash()` в апці: SHA-256 від `сіль:код`, малі hex-літери.
fn pin_hash(pin: &str, salt: &str) -> String {
    hex::encode(Sha256::digest(format!("{salt}:{pin}").as_bytes()))
}

// Час порівняння не залежить від того, скільки літер збіглося.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0, |diff, (x, y)| diff | (x ^ y))
            == 0
}

fn seconds_left(deadline: Instant) -> u64 {
    let left = deadline.saturating_duration_since(Instant::now());
    left.as_secs() + u64::from(left.subsec_nanos() > 0)
}

impl Phone {
    pub fn new(
        cfg: Config,
        tail: Box<dyn Tailscale>,
        keys: Keys,
        shell: Box<dyn Shell>,
    ) -> Arc<Self> {
        let (wake, wake_end) = channel(1);
        Arc::new(Phone {
            cfg,
            tail,
            keys,
            snap: Snap::new(),
            shell,
            gate: Mutex::new(()),
            pin: Mutex::new(()),
            writing: Mutex::new(()),
            desk: Desk::default(),
            asks: Asks::default(),
            state: Mutex::new(State {
                on: false,
                keys: KeyState::Unread,
                stopped: false,
                why: None,
                live: None,
                kick: false,
                epoch: 0,
                revokes: 0,
                invite: None,
                last_pair: None,
                paired_at: None,
                allow: Allow::default(),
                unsaved: false,
                seen_at: None,
                failures: Vec::new(),
                alarmed: None,
                connections: Vec::new(),
                published: None,
            }),
            code_news: Condvar::new(),
            wake,
            wake_end: Mutex::new(Some(wake_end)),
            done: Mutex::new(None),
        })
    }

    /// Окремий потік: перше читання Keychain може чекати на людину, а головний
    /// потік має тим часом відкрити вікно.
    pub fn run(self: &Arc<Self>) -> Result<(), String> {
        let failed = || "Не вдалося запустити доступ з iPhone".to_string();
        let Some(wake) = lock(&self.wake_end).take() else {
            return Ok(());
        };
        let (send, done) = mpsc::channel();
        let phone = Arc::clone(self);
        thread::Builder::new()
            .name("phone".into())
            .spawn(move || {
                phone.boot();
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    rt.block_on(phone.supervise(wake));
                }
                let _ = send.send(());
            })
            .map_err(|_| failed())?;
        *lock(&self.done) = Some(done);
        Ok(())
    }

    fn boot(&self) {
        {
            let _gate = lock(&self.gate);
            if lock(&self.state).keys == KeyState::Unread {
                let _ = self.load();
            }
        }
        self.publish();
    }

    /// Читає запис. Лише під `gate`.
    fn load(&self) -> Result<(), String> {
        match self.keys.on() {
            Ok(on) => {
                let paired_at = self.keys.paired_at();
                let allow = self.keys.allow().unwrap_or_default();
                let mut s = lock(&self.state);
                s.keys = KeyState::Ready;
                s.allow = allow;
                s.on = on;
                s.paired_at = paired_at;
                Ok(())
            }
            Err(why) => {
                lock(&self.state).keys = KeyState::Failed;
                Err(why)
            }
        }
    }

    /// Після кожної дії, що пише в запис. Лише під `gate`.
    fn note_unsaved(&self) {
        let unsaved = self.keys.unsaved();
        lock(&self.state).unsaved = unsaved;
    }

    fn wake(&self) {
        // Повний канал означає, що наглядача вже розбуджено.
        let _ = self.wake.try_send(());
    }

    /// Забуває запрошення й будить того, хто чекає на код.
    fn drop_invite(&self, s: &mut State) {
        s.invite = None;
        self.code_news.notify_all();
    }

    fn expire(&self, s: &mut State) {
        let expired = s
            .invite
            .as_ref()
            .is_some_and(|i| !i.burned && Instant::now() >= i.deadline);
        if expired {
            s.last_pair = Some(Paired::Expired);
            self.drop_invite(s);
        }
    }

    fn view(&self, s: &State) -> Status {
        let (snap_at, snap_why) = self.snap.note();
        let listening = s.live.is_some() && s.on;
        let why = match s.keys {
            KeyState::Failed => Some(Why::Keychain),
            _ if s.on && !listening => s.why,
            _ => None,
        };
        let pair = s.invite.as_ref().map(|i| match &i.code {
            Some(c) => PairView::Code {
                tries: c.tries,
                left: seconds_left(c.deadline),
            },
            None => PairView::Qr {
                left: seconds_left(i.deadline),
            },
        });
        Status {
            on: s.on,
            why: why.map(why_name),
            listening,
            port: self.cfg.port,
            old: s.live.is_some_and(|l| l.limit == Some(Why::Old)),
            paired_at: s.paired_at,
            change: s.allow.change,
            ask: s.allow.ask,
            seen_at: s.seen_at,
            snap_at,
            snap_why: snap_why.map(|w| match w {
                Silent::Fx => "fx",
                Silent::Broken => "broken",
                Silent::NoAnswer => "no_answer",
                Silent::Bad(_) => "bad",
            }),
            pair,
            last_pair: s.last_pair.map(Paired::name),
            unsaved: s.unsaved,
        }
    }

    /// Подія `phone` — лише коли щось змінилось; відлік секунд не рахується.
    fn publish(&self) {
        let changed = {
            let mut s = lock(&self.state);
            let mut now = self.view(&s);
            now.pair = now.pair.map(|p| match p {
                PairView::Qr { .. } => PairView::Qr { left: 0 },
                PairView::Code { tries, .. } => PairView::Code { tries, left: 0 },
            });
            let changed = s.published.as_ref() != Some(&now);
            s.published = Some(now);
            changed
        };
        if changed {
            self.shell.changed();
        }
    }

    // ---- команди ------------------------------------------------------

    /// Нічого не читає й не запускає: віддає вже відоме.
    pub fn status(&self) -> Status {
        let mut s = lock(&self.state);
        self.expire(&mut s);
        self.view(&s)
    }

    /// Перевірки йдуть по одній, і пауза після хибного коду — під замком: інакше
    /// паралельні виклики перебирали б коди без затримки.
    fn check_pin(&self, pin: Option<&str>) -> Result<(), String> {
        let _one = lock(&self.pin);
        // Помилку читання далі не передаємо: у ній текст системи.
        let state = self.shell.state().map_err(|_| PIN_DAMAGED)?;
        match pin_record(&state) {
            PinRecord::Open => Ok(()),
            PinRecord::Damaged => Err(PIN_DAMAGED.into()),
            PinRecord::Set { hash, salt } => {
                let pin = pin.ok_or("Введіть код апки")?;
                if same(&pin_hash(pin, &salt), &hash) {
                    Ok(())
                } else {
                    thread::sleep(self.cfg.pin_pause);
                    Err("Код апки не збігся".into())
                }
            }
        }
    }

    pub fn turn_on(&self, pin: Option<&str>) -> Result<(), String> {
        self.check_pin(pin)?;
        let done = {
            let _gate = lock(&self.gate);
            let done = self.load().and_then(|()| {
                self.keys.set_on(true)?;
                let mut s = lock(&self.state);
                s.on = true;
                s.why = None;
                s.kick = true;
                Ok(())
            });
            self.note_unsaved();
            done
        };
        self.wake();
        self.publish();
        done
    }

    fn silence(&self) -> KeyState {
        let keys = {
            let mut s = lock(&self.state);
            s.on = false;
            s.live = None;
            s.epoch += 1;
            self.drop_invite(&mut s);
            s.keys
        };
        self.wake();
        self.no_more_writes();
        self.no_more_asks();
        keys
    }

    /// Викликати після позначки в `state`: хто чекає на команду, здається, а
    /// запис, що вже йде, закінчується до повернення.
    fn no_more_writes(&self) {
        self.desk.interrupt();
        drop(lock(&self.writing));
    }

    /// Так само після позначки в `state`. Відповідь, яку саме пише «Порадник»,
    /// зупиняємо: питав телефон, якому це більше не дозволено.
    fn no_more_asks(&self) {
        drop(lock(&self.writing));
        if self.asks.busy() {
            self.shell.ask_stop(None);
        }
        self.asks.clear();
    }

    /// Слухач зупиняється одразу, навіть коли запис не вдався чи ще триває.
    pub fn turn_off(&self) -> Result<(), String> {
        // Ще до `gate`: його може тримати запис, що чекає на відповідь людини
        // macOS. Під `gate` — вдруге, бо той запис міг бути ввімкненням.
        self.silence();
        self.publish();
        let done = {
            let _gate = lock(&self.gate);
            let keys = self.silence();
            // Нечитаний Keychain не чіпаємо: запит macOS має зʼявлятися лише
            // з увімкнення чи нової спроби.
            let done = if keys == KeyState::Failed {
                self.keys.off_later();
                Err(())
            } else {
                self.keys.set_on(false).map_err(drop)
            };
            self.note_unsaved();
            done
        };
        self.publish();
        done.map_err(|()| {
            "Доступ вимкнено, але не вдалося це зберегти: після перезапуску він може \
             ввімкнутися знову"
                .into()
        })
    }

    /// «Спробувати зараз» після відмови Keychain, зайнятого порту чи вимкненого
    /// Tailscale.
    pub fn retry(&self) -> Result<(), String> {
        let done = {
            let _gate = lock(&self.gate);
            let loaded = if lock(&self.state).keys == KeyState::Ready {
                Ok(())
            } else {
                self.load()
            };
            // Спершу читання: саме воно застосовує вимкнення, яке ще не збережено.
            let saved = loaded.and_then(|()| self.keys.save_unsaved());
            self.note_unsaved();
            lock(&self.state).kick = true;
            saved
        };
        self.wake();
        self.publish();
        done
    }

    pub fn invite(&self, pin: Option<&str>) -> Result<Qr, String> {
        self.check_pin(pin)?;
        let qr = {
            let _gate = lock(&self.gate);
            let mut s = lock(&self.state);
            let live = s
                .live
                .filter(|_| s.on)
                .ok_or("Доступ з iPhone зараз не працює")?;
            if live.limit == Some(Why::Old) {
                return Err(
                    "Щоб підключити телефон, оновіть Tailscale до 1.106.5 або новішої".into(),
                );
            }
            let failed = |_| "Не вдалося створити код".to_string();
            let invite = Invite::new(live.addr).map_err(failed)?;
            let text = Zeroizing::new(invite.to_qr());
            let code = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M)
                .map_err(|_| "Не вдалося створити код".to_string())?;
            let bits = code
                .to_colors()
                .into_iter()
                .map(|c| if c == Color::Dark { '1' } else { '0' })
                .collect();
            let deadline = Instant::now()
                .checked_add(self.cfg.invite)
                .ok_or("Не вдалося створити код")?;
            // Спершу будимо того, хто чекав на код для попереднього.
            self.drop_invite(&mut s);
            s.invite = Some(Pairing {
                id: invite.id,
                secret: invite.secret,
                deadline,
                burned: false,
                code: None,
            });
            s.last_pair = None;
            Qr {
                size: code.width(),
                bits,
                left: seconds_left(deadline),
            }
        };
        self.wake();
        self.publish();
        Ok(qr)
    }

    pub fn invite_cancel(&self) {
        {
            let _gate = lock(&self.gate);
            self.drop_invite(&mut lock(&self.state));
        }
        self.publish();
    }

    /// Шість цифр із телефона. Набране не так, як цифри, спроби не витрачає.
    pub fn code(&self, text: &str) -> Result<(), String> {
        let digits = Zeroizing::new(
            text.chars()
                .filter(|c| !c.is_whitespace())
                .take(7)
                .collect::<String>(),
        );
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Потрібні 6 цифр".into());
        }
        let mut s = lock(&self.state);
        let wait = s
            .invite
            .as_mut()
            .and_then(|i| i.code.as_mut())
            .filter(|c| c.waiting && c.entered.is_none())
            .ok_or("Зараз код не очікується")?;
        wait.entered = Some(digits);
        self.code_news.notify_all();
        Ok(())
    }

    // Того, хто чекає на команду, тут не перериваємо: `revoke` зробить це, коли
    // телефон уже відкликаний, і той почує саме це.
    fn cut_off(&self) -> KeyState {
        let keys = {
            let mut s = lock(&self.state);
            s.revokes += 1;
            s.allow = Allow::default();
            self.drop_invite(&mut s);
            s.keys
        };
        drop(lock(&self.writing));
        // «Порадника» зупиняємо вже тут: далі може бути запит macOS, що чекає на
        // людину.
        if self.asks.busy() {
            self.shell.ask_stop(None);
        }
        keys
    }

    pub fn revoke(&self) -> Result<(), String> {
        // Двічі, як у `turn_off`: той запис міг бути підключенням телефона.
        self.cut_off();
        let done = {
            let _gate = lock(&self.gate);
            let keys = self.cut_off();
            if keys != KeyState::Ready {
                Err("Не вдалося відʼєднати: macOS не дала прочитати ключ телефона".to_string())
            } else {
                let done = self.keys.revoke();
                // Прочитаний запис міняється в памʼяті, навіть коли не зберігся.
                lock(&self.state).paired_at = None;
                self.note_unsaved();
                self.desk.interrupt();
                self.no_more_asks();
                done.map_err(|_| {
                    "Телефон відʼєднано, але не вдалося це зберегти: після перезапуску він \
                     може знову стати підключеним"
                        .to_string()
                })
            }
        };
        self.publish();
        done
    }

    pub fn set_change(&self, on: bool, pin: Option<&str>) -> Result<(), String> {
        self.grant(&CHANGES, on, pin)
    }

    pub fn set_ask(&self, on: bool, pin: Option<&str>) -> Result<(), String> {
        self.grant(&ASKING, on, pin)
    }

    fn forbid(&self, what: &Grant) {
        {
            let mut s = lock(&self.state);
            *(what.field)(&mut s.allow) = false;
            // Одразу: хтось може вже чекати на знімок, складений із дозволом.
            self.snap.permit(s.allow);
        }
        (what.stop)(self);
    }

    /// Як `turn_on` і `turn_off`: код апки лише для вмикання, вимкнення діє ще
    /// до запису в Keychain.
    fn grant(&self, what: &Grant, on: bool, pin: Option<&str>) -> Result<(), String> {
        if on {
            self.check_pin(pin)?;
        } else {
            self.forbid(what);
            self.publish();
        }
        let done = {
            let _gate = lock(&self.gate);
            let done = if on {
                // Прочитаний запис не перечитуємо: `load` повернув би «увімкнено»
                // тому, хто саме вимикає доступ і чекає на `gate`.
                let ready = lock(&self.state).keys == KeyState::Ready;
                let loaded = if ready { Ok(()) } else { self.load() };
                loaded.and_then(|()| (what.save)(&self.keys, true))
            } else {
                // Удруге: той, хто тримав `gate`, міг повернути старий дозвіл.
                self.forbid(what);
                // Нечитаний Keychain не чіпаємо, як у `turn_off`.
                if lock(&self.state).keys == KeyState::Ready {
                    (what.save)(&self.keys, false).map_err(|_| what.not_saved.into())
                } else {
                    Err(what.unread.into())
                }
            };
            if lock(&self.state).keys == KeyState::Ready {
                let allow = self.keys.allow().unwrap_or_default();
                lock(&self.state).allow = allow;
            }
            self.note_unsaved();
            done
        };
        self.publish();
        done
    }

    /// Слухач той самий, нікого не відʼєднували, зміни дозволені.
    fn allows(s: &State, right: Right) -> bool {
        !s.stopped
            && s.on
            && s.live.is_some()
            && s.epoch == right.epoch
            && s.revokes == right.revokes
            && s.allow.change
    }

    /// Записує зміну, яку склав вебвʼю. `Err` — на диску нічого не змінилось.
    pub fn change_apply(
        &self,
        n: u64,
        day: &str,
        set: Map<String, Value>,
        receipt: Value,
        doc: Option<Zeroizing<Vec<u8>>>,
    ) -> Result<(), String> {
        // Від перевірки права до кінця запису жодне відʼєднання не повернеться.
        let _writing = lock(&self.writing);
        let right = self
            .desk
            .start(n)
            .ok_or("Команда вже не чекає: нічого не записано")?;
        let allowed = Self::allows(&lock(&self.state), right);
        if !allowed {
            self.desk.finish(n, Outcome::Off);
            return Err("Зміни з телефона вже не дозволені: нічого не записано".into());
        }
        let not_saved = Outcome::Refused(Refusal::NotSaved);
        let Some(done) = change::done(receipt, doc) else {
            self.desk.finish(n, not_saved);
            return Err("Відповідь на команду телефона завелика чи незрозуміла".into());
        };
        let saved = self.shell.apply(day, set);
        // До відповіді: телефон просить нові дані щойно її отримає.
        self.snap.moved();
        self.desk
            .finish(n, if saved.is_ok() { done } else { not_saved });
        saved
    }

    pub fn change_refuse(&self, n: u64, code: &str, why: Option<&str>) -> Result<(), String> {
        if self.desk.refuse(n, change::refusal(code, why)) {
            Ok(())
        } else {
            Err("Команда вже не чекає".into())
        }
    }

    /// Що вікно каже про відповідь «Порадника». `Err` — її вже ніхто не чекає.
    pub fn ask_said(&self, n: u64, said: Said) -> Result<(), String> {
        let ended = said.end.is_some();
        if !self.asks.say(n, said) {
            return Err("Питання вже не чекає на відповідь".into());
        }
        if ended {
            // Телефон просить розмови щойно дочитає; порахований раніше знімок
            // був би без цієї відповіді.
            self.snap.moved();
        }
        Ok(())
    }

    /// Вікно завантажилося наново: про початі відповіді воно вже не знає, і
    /// телефон чекав би на них без строку.
    pub fn window_loaded(&self) {
        self.asks.clear();
    }

    pub fn answer(&self, n: u64, json: Option<&str>, why: Option<&str>) {
        let failed = || Silent::Bad("Не вдалося скласти знімок".into());
        let got = match (why, json) {
            (Some("fx"), _) => Err(Silent::Fx),
            (Some("broken"), _) => Err(Silent::Broken),
            (None, Some(json)) => Ok(json),
            _ => Err(failed()),
        };
        self.snap.permit(lock(&self.state).allow);
        self.snap.answer(n, got);
        self.publish();
    }

    /// Зупинка при виході. Чекає лише мить: зʼєднань і запиту macOS не чекаємо.
    pub fn stop(&self) {
        {
            let mut s = lock(&self.state);
            s.stopped = true;
            s.live = None;
            s.epoch += 1;
            self.drop_invite(&mut s);
        }
        self.desk.interrupt();
        self.asks.nudge();
        self.wake();
        if let Some(done) = lock(&self.done).take() {
            let _ = done.recv_timeout(Duration::from_millis(500));
        }
    }

    // ---- наглядач -----------------------------------------------------

    async fn supervise(self: Arc<Self>, mut wake: Receiver<()>) {
        let now = Instant::now();
        let mut at = Timers {
            next_try: now,
            check: now,
            full: now,
            refresh: now,
        };
        let mut sock: Option<(tokio::net::TcpListener, u64)> = None;
        while !lock(&self.state).stopped {
            self.reconcile(&mut sock, &mut at);
            let sleep = self.tick(sock.is_some(), &mut at);
            self.publish();
            tokio::select! {
                woken = wake.recv() => {
                    if woken.is_none() {
                        break;
                    }
                }
                got = accept(&sock) => match got {
                    Ok((stream, peer)) => self.accept(stream, peer),
                    // Без паузи вичерпані дескриптори крутили б цикл вхолосту.
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                },
                () = tokio::time::sleep(sleep) => {}
            }
        }
    }

    /// Приводить слухача у відповідність до стану.
    fn reconcile(&self, sock: &mut Option<(tokio::net::TcpListener, u64)>, at: &mut Timers) {
        let (want, mut kick, epoch, live) = {
            let mut s = lock(&self.state);
            let want = !s.stopped && s.on && s.keys == KeyState::Ready;
            let kick = std::mem::take(&mut s.kick);
            (want, kick, s.epoch, s.live)
        };
        // Вимкнули чи ввімкнули знову — старий слухач закриваємо.
        if sock.as_ref().is_some_and(|(_, e)| !want || *e != epoch) {
            *sock = None;
            kick = want;
        }
        // Поки доступ вимкнений, Tailscale не запускаємо взагалі.
        if !want {
            return;
        }
        let now = Instant::now();
        if let (Some(_), Some(live)) = (sock.as_ref(), live) {
            if now >= at.check {
                at.check = now + self.cfg.alive;
                if !self.tail.has_addr(live.own) {
                    *sock = None;
                    self.lost(None);
                    kick = true;
                }
            }
            if sock.is_some() && (kick || now >= at.full) {
                at.full = now + self.cfg.full;
                match self.tail.status() {
                    Ok(t) if t.addr == live.own => {
                        if let Some(l) = &mut lock(&self.state).live {
                            l.limit = limit(&t);
                        }
                    }
                    Ok(_) => {
                        *sock = None;
                        self.lost(None);
                        kick = true;
                    }
                    // Тайм-аут на завантаженому Mac — ще не зникла мережа: доки
                    // адреса наша, слухача не чіпаємо, а невдовзі питаємо знову.
                    Err(_) if self.tail.has_addr(live.own) => at.full = now + self.cfg.retry,
                    Err(why) => {
                        *sock = None;
                        self.lost(Some(why));
                        at.next_try = now + self.cfg.retry;
                        return;
                    }
                }
            }
        }
        if sock.is_none() && (kick || now >= at.next_try) {
            at.next_try = Instant::now() + self.cfg.retry;
            match self.listen() {
                Ok(new) => {
                    let now = Instant::now();
                    at.check = now + self.cfg.alive;
                    at.full = now + self.cfg.full;
                    at.refresh = now + self.cfg.refresh;
                    *sock = new;
                }
                Err(why) => lock(&self.state).why = Some(why),
            }
        }
    }

    /// `Ok(None)` — доки питали Tailscale, доступ устигли вимкнути.
    fn listen(&self) -> Result<Option<(tokio::net::TcpListener, u64)>, Why> {
        let epoch = lock(&self.state).epoch;
        let tail = self.tail.status()?;
        let busy = |e: std::io::Error| {
            if e.kind() == ErrorKind::AddrInUse {
                Why::PortBusy
            } else {
                Why::NoAddr
            }
        };
        let std = self.tail.bind(tail.addr, self.cfg.port).map_err(busy)?;
        std.set_nonblocking(true).map_err(busy)?;
        let addr = std.local_addr().map_err(busy)?;
        let listener = tokio::net::TcpListener::from_std(std).map_err(busy)?;
        let mut s = lock(&self.state);
        if s.stopped || !s.on || s.epoch != epoch {
            return Ok(None);
        }
        s.why = None;
        s.live = Some(Live {
            addr,
            own: tail.addr,
            limit: limit(&tail),
        });
        Ok(Some((listener, epoch)))
    }

    /// Слухач більше не на тій адресі.
    fn lost(&self, why: Option<Why>) {
        let mut s = lock(&self.state);
        s.live = None;
        s.why = why;
        s.epoch += 1;
        self.drop_invite(&mut s);
        drop(s);
        self.desk.interrupt();
        // Мережа зникла, а не дозвіл: відповідь дописується, телефон по неї
        // повернеться.
        self.asks.nudge();
    }

    /// Строк запрошення й пʼятихвилинний знімок; повертає, скільки спати.
    fn tick(&self, listening: bool, at: &mut Timers) -> Duration {
        let now = Instant::now();
        let (refresh, invite, want) = {
            let mut s = lock(&self.state);
            self.expire(&mut s);
            let invite = s.invite.as_ref().filter(|i| !i.burned).map(|i| i.deadline);
            let want = s.on && s.keys == KeyState::Ready;
            (listening && s.paired_at.is_some(), invite, want)
        };
        if refresh && now >= at.refresh {
            at.refresh = now + self.cfg.refresh;
            // Якщо вебвʼю потім засне, останній знімок буде недавнім.
            self.snap.ask(|n| self.shell.pull(n));
        }
        let next = [
            listening.then_some(at.check),
            listening.then_some(at.full),
            refresh.then_some(at.refresh),
            invite,
            (want && !listening).then_some(at.next_try),
        ]
        .into_iter()
        .flatten()
        .min();
        next.map_or(Duration::from_secs(3600), |t| {
            t.saturating_duration_since(Instant::now())
        })
    }

    // ---- зʼєднання ----------------------------------------------------

    fn accept(self: &Arc<Self>, stream: tokio::net::TcpStream, peer: SocketAddr) {
        let IpAddr::V4(peer) = peer.ip() else { return };
        if !(self.cfg.allow)(peer) {
            return;
        }
        // Успадкований від `tokio` режим повертав би з читання помилку одразу.
        let Ok(stream) = stream.into_std() else {
            return;
        };
        if stream.set_nonblocking(false).is_err() {
            return;
        }
        let (epoch, revokes, own) = {
            let mut s = lock(&self.state);
            let Some(live) = s.live.filter(|_| s.on) else {
                return;
            };
            let from_peer = s.connections.iter().filter(|a| **a == peer).count();
            if s.connections.len() >= self.cfg.max_total || from_peer >= self.cfg.max_per_ip {
                return;
            }
            s.connections.push(peer);
            (s.epoch, s.revokes, live.own)
        };
        let slot = Slot {
            phone: Arc::clone(self),
            peer,
        };
        // Без потоку замикання відкидається, а з ним зʼєднання й місце.
        let _ = thread::Builder::new().spawn(move || {
            let slot = slot;
            let Ok(mut conn) = TcpConn::new(stream, slot.phone.cfg.conn) else {
                return;
            };
            let host = Link {
                phone: &slot.phone,
                peer,
                own,
                epoch,
                revokes,
                burned: Mutex::new(None),
            };
            host.finish(handle(&mut conn, &host));
            // Місце звільняється раніше, ніж телефон побачить кінець зʼєднання.
            drop(slot);
        });
    }
}

/// Дозвіл, який людина вмикає окремо: що саме, як зберегти й що спинити.
struct Grant {
    field: fn(&mut Allow) -> &mut bool,
    save: fn(&Keys, bool) -> Result<(), String>,
    stop: fn(&Phone),
    not_saved: &'static str,
    unread: &'static str,
}

const CHANGES: Grant = Grant {
    field: |allow| &mut allow.change,
    save: Keys::set_change,
    stop: Phone::no_more_writes,
    not_saved: "Зміни вимкнено, але не вдалося це зберегти: після перезапуску вони \
                можуть знову стати дозволеними",
    unread: "Не вдалося вимкнути зміни: macOS не дала прочитати ключ телефона",
};

const ASKING: Grant = Grant {
    field: |allow| &mut allow.ask,
    save: Keys::set_ask,
    stop: Phone::no_more_asks,
    not_saved: "Питання вимкнено, але не вдалося це зберегти: після перезапуску вони \
                можуть знову стати дозволеними",
    unread: "Не вдалося вимкнути питання: macOS не дала прочитати ключ телефона",
};

struct Timers {
    next_try: Instant,
    check: Instant,
    full: Instant,
    refresh: Instant,
}

async fn accept(
    sock: &Option<(tokio::net::TcpListener, u64)>,
) -> std::io::Result<(tokio::net::TcpStream, SocketAddr)> {
    match sock {
        Some((listener, _)) => listener.accept().await,
        None => std::future::pending().await,
    }
}

struct Slot {
    phone: Arc<Phone>,
    peer: Ipv4Addr,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut s = lock(&self.phone.state);
        if let Some(i) = s.connections.iter().position(|a| *a == self.peer) {
            s.connections.swap_remove(i);
        }
    }
}

/// `Host` на одне зʼєднання: `phone-core` не знає, звідки той прийшов.
struct Link<'a> {
    phone: &'a Phone,
    peer: Ipv4Addr,
    own: Ipv4Addr,
    epoch: u64,
    revokes: u64,
    /// Запрошення, яким скористалося це зʼєднання.
    burned: Mutex<Option<Id>>,
}

impl Link<'_> {
    /// Слухач, що прийняв зʼєднання, досі діє.
    fn listening(&self, s: &State) -> bool {
        !s.stopped && s.on && s.live.is_some() && s.epoch == self.epoch
    }

    /// І від того часу нікого не відʼєднували.
    fn current(&self, s: &State) -> bool {
        self.listening(s) && s.revokes == self.revokes
    }

    fn mine<'s>(&self, s: &'s mut State, invite: &Id) -> Option<&'s mut Pairing> {
        if !self.current(s) {
            return None;
        }
        s.invite.as_mut().filter(|i| i.id == *invite)
    }

    fn pq(&self) -> bool {
        pq_exempt(self.phone.cfg.real, self.peer, self.own) || self.phone.tail.pq(self.peer)
    }

    /// Підсумок підключення; лише поки запрошення досі те саме.
    fn conclude(&self, invite: &Id, outcome: Paired) {
        {
            let mut s = lock(&self.phone.state);
            if self.mine(&mut s, invite).is_none() {
                return;
            }
            s.last_pair = Some(outcome);
            self.phone.drop_invite(&mut s);
        }
        self.phone.publish();
    }

    fn finish(&self, result: Result<Served, Error>) {
        let burned = *lock(&self.burned);
        if let Some(invite) = burned {
            match result {
                Ok(Served::PairDenied) => self.conclude(&invite, Paired::Denied),
                _ => self.conclude(&invite, Paired::Failed),
            }
        }
        let failed = matches!(
            result,
            Err(Error::Unknown | Error::Crypto | Error::Denied) | Ok(Served::PairDenied)
        );
        let alarm = {
            let mut s = lock(&self.phone.state);
            if result == Ok(Served::Snapshot) {
                s.seen_at = Some(crate::now());
            }
            failed && self.listening(&s) && count_failure(&mut s, Instant::now())
        };
        if alarm {
            self.phone.shell.alarm();
        }
        self.phone.publish();
    }
}

/// Чи час сказати людині.
fn count_failure(s: &mut State, now: Instant) -> bool {
    s.failures
        .retain(|at| now.saturating_duration_since(*at) < FAILURE_WINDOW);
    // Більше за поріг не тримаємо: потік чужих спроб не має їсти памʼять.
    if s.failures.len() >= FAILURES {
        s.failures.remove(0);
    }
    s.failures.push(now);
    let quiet = s
        .alarmed
        .is_some_and(|at| now.saturating_duration_since(at) < ALARM_PAUSE);
    if s.failures.len() < FAILURES || quiet {
        return false;
    }
    s.alarmed = Some(now);
    true
}

impl Host for Link<'_> {
    fn device(&self, id: &Id) -> Option<Device> {
        if !self.listening(&lock(&self.phone.state)) {
            return None;
        }
        // Запис уже прочитаний, інакше слухача не було б.
        let device = self.phone.keys.device(id);
        device.filter(|d| {
            let s = lock(&self.phone.state);
            // «Відʼєднати» вже натиснули, а запис Keychain ще чекає: чинним телефон не вважати.
            match d {
                Device::Active(_) => self.current(&s),
                Device::Revoked(_) => self.listening(&s),
            }
        })
    }

    fn snapshot(&self, version: u16) -> SnapshotFor {
        let allow = {
            let s = lock(&self.phone.state);
            if !self.current(&s) {
                return SnapshotFor::NotReady;
            }
            self.phone.snap.permit(s.allow);
            s.allow
        };
        let got = self
            .phone
            .snap
            .serve(version, self.phone.cfg.snapshot, |n| {
                self.phone.shell.pull(n)
            });
        // Доки чекали, доступ чи дозвіл могли забрати, а телефон відʼєднати.
        let s = lock(&self.phone.state);
        if !self.current(&s) || s.allow != allow {
            return SnapshotFor::NotReady;
        }
        got
    }

    fn invite(&self, id: &Id) -> Option<Secret> {
        let mut s = lock(&self.phone.state);
        self.mine(&mut s, id)
            .filter(|i| !i.burned && Instant::now() < i.deadline)
            .map(|i| i.secret.clone())
    }

    fn burn_invite(&self, id: &Id) -> bool {
        let mut s = lock(&self.phone.state);
        let Some(invite) = self
            .mine(&mut s, id)
            .filter(|i| !i.burned && Instant::now() < i.deadline)
        else {
            return false;
        };
        invite.burned = true;
        *lock(&self.burned) = Some(*id);
        true
    }

    fn next_code(&self, invite: &Id, tries_left: u8) -> Option<String> {
        let phone = self.phone;
        // Без захисту цифр навіть не питаємо: ключ однаково не піде.
        if tries_left == CODE_TRIES && !self.pq() {
            self.conclude(invite, Paired::NoPq);
            return None;
        }
        {
            let mut s = lock(&phone.state);
            let pairing = self.mine(&mut s, invite)?;
            // Один строк на всі спроби разом.
            let deadline = match &pairing.code {
                Some(c) => c.deadline,
                None => Instant::now().checked_add(phone.cfg.code)?,
            };
            pairing.code = Some(CodeWait {
                tries: tries_left,
                deadline,
                waiting: true,
                entered: None,
            });
        }
        phone.publish();
        let mut s = lock(&phone.state);
        loop {
            let wait = self.mine(&mut s, invite)?.code.as_mut()?;
            if let Some(code) = wait.entered.take() {
                wait.waiting = false;
                return Some(code.to_string());
            }
            let left = wait.deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            s = phone
                .code_news
                .wait_timeout(s, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        drop(s);
        self.conclude(invite, Paired::Expired);
        None
    }

    fn save_device(&self, invite: &Id, id: &Id, key: &Secret) -> bool {
        let phone = self.phone;
        // Ще раз: саме після цього йде ключ. Поза замками, бо це запуск програми.
        if !self.pq() {
            self.conclude(invite, Paired::NoPq);
            return false;
        }
        let saved = {
            // До кінця запису жодне відʼєднання, вимкнення чи новий QR не влізе.
            let _gate = lock(&phone.gate);
            if self.mine(&mut lock(&phone.state), invite).is_none() {
                return false;
            }
            let saved = phone.keys.pair(id, key).is_ok();
            let paired_at = phone.keys.paired_at();
            let allow = phone.keys.allow().unwrap_or_default();
            phone.note_unsaved();
            let mut s = lock(&phone.state);
            s.paired_at = paired_at;
            s.allow = allow;
            // Новий телефон відʼєднує попередній: його команда не має лягти,
            // навіть якщо зміни встигнуть дозволити вже новому.
            if saved {
                s.revokes += 1;
            }
            s.last_pair = Some(if saved { Paired::Ok } else { Paired::Failed });
            phone.drop_invite(&mut s);
            drop(s);
            if saved {
                phone.no_more_writes();
                phone.no_more_asks();
            }
            saved
        };
        phone.wake();
        phone.publish();
        saved
    }

    fn change(&self, _id: &Id, order: Order) -> Outcome {
        let phone = self.phone;
        let right = Right {
            epoch: self.epoch,
            revokes: self.revokes,
        };
        let Some(deadline) = Instant::now().checked_add(phone.cfg.change) else {
            return Outcome::Refused(Refusal::NotReady);
        };
        let entered = phone.desk.enter(right, deadline);
        let allowed = Phone::allows(&lock(&phone.state), right);
        let Some(n) = entered else {
            return if allowed {
                Outcome::Refused(Refusal::NotReady)
            } else {
                Outcome::Off
            };
        };
        if !allowed {
            phone.desk.leave(n);
            return Outcome::Off;
        }
        phone.shell.change(n, &hex::encode(order.id), &order.change);
        phone.desk.wait(n, phone.cfg.change_late)
    }

    fn may_ask(&self, _id: &Id) -> bool {
        let s = lock(&self.phone.state);
        self.current(&s) && s.allow.ask
    }

    fn ask(&self, id: &Id, question: Question) -> bool {
        let phone = self.phone;
        // Між перевіркою і подією дозвіл не зникне: заборона чекає на цей замок, а
        // вже тоді зупиняє «Порадника».
        let _writing = lock(&phone.writing);
        if !self.may_ask(id) {
            return false;
        }
        let Some(deadline) = Instant::now().checked_add(phone.cfg.ask) else {
            return false;
        };
        if let Some(n) = phone.asks.open(&question.id, deadline) {
            phone.shell.ask(n, &hex::encode(question.id), &question);
        }
        true
    }

    fn watch(&self, id: &Id, question: &Id, seen: u64) -> Look {
        let cfg = &self.phone.cfg;
        if !self.may_ask(id) {
            return Look::Off;
        }
        let look = self
            .phone
            .asks
            .watch(question, seen, cfg.ask_beat, cfg.ask_gap);
        // Доки чекали, дозвіл могли забрати: написаного за цей час не віддаємо.
        if self.may_ask(id) {
            look
        } else {
            Look::Off
        }
    }

    fn stop_ask(&self, id: &Id, question: &Id) -> bool {
        if !self.may_ask(id) {
            return false;
        }
        match self.phone.asks.runs(question) {
            None => false,
            Some(running) => {
                if running {
                    self.phone.shell.ask_stop(Some(&hex::encode(question)));
                }
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::keys::KeyStore;
    use super::*;
    use phone_core::{ask as put, follow, stop_ask, End, StatusChange, Told};
    use phone_core::{
        fetch, pair, random_id, send_change, Receipt, Reply, Status as Project, SNAP_V,
    };
    use serde_json::json;
    use std::collections::VecDeque;
    use std::io::Read;
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::sync::{OnceLock, Weak};

    const DEMO: &str = include_str!("../../../../phone-core/tests/demo.json");
    /// Строк на все, чого тест чекає: зависнути він не може.
    const WAIT: Duration = Duration::from_secs(10);
    const SHORT: Duration = Duration::from_millis(100);
    const TAILNET: Ipv4Addr = Ipv4Addr::new(100, 64, 0, 5);
    const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;

    /// Підставне сховище: справжнього Keychain тести не торкаються.
    #[derive(Default)]
    struct Vault {
        text: Mutex<Option<String>>,
        loads: AtomicUsize,
        /// Разом із відмовленими: кожна спроба — це запит macOS.
        saves: AtomicUsize,
        deny_load: AtomicBool,
        deny_save: AtomicBool,
    }

    impl KeyStore for Arc<Vault> {
        fn load(&self) -> Result<Option<Zeroizing<String>>, String> {
            self.loads.fetch_add(1, SeqCst);
            if self.deny_load.load(SeqCst) {
                return Err("відмовлено".into());
            }
            Ok(lock(&self.text).clone().map(Zeroizing::new))
        }
        fn save(&self, text: &str) -> Result<(), String> {
            self.saves.fetch_add(1, SeqCst);
            if self.deny_save.load(SeqCst) {
                return Err("відмовлено".into());
            }
            *lock(&self.text) = Some(text.to_string());
            Ok(())
        }
    }

    impl Vault {
        /// Чи ввімкнено доступ у тому, що збережено.
        fn on(&self) -> Option<bool> {
            let text = lock(&self.text).clone()?;
            serde_json::from_str::<Value>(&text).ok()?["on"].as_bool()
        }
    }

    /// Підставний Tailscale. Адреса вигадана, а слухач завжди на 127.0.0.1.
    struct Net {
        status: Mutex<Result<Tail, Why>>,
        /// `None` — адреса є, доки `status` її називає.
        addr_ours: Mutex<Option<bool>>,
        asked: AtomicUsize,
        /// Відповіді по черзі; коли скінчились — `pq_always`.
        pq_next: Mutex<VecDeque<bool>>,
        pq_always: AtomicBool,
    }

    fn tail(addr: Ipv4Addr) -> Tail {
        Tail {
            addr,
            version: (1, 106, 5),
        }
    }

    impl Net {
        fn set(&self, status: Result<Tail, Why>) {
            *lock(&self.status) = status;
        }
    }

    impl Tailscale for Arc<Net> {
        fn status(&self) -> Result<Tail, Why> {
            self.asked.fetch_add(1, SeqCst);
            lock(&self.status).clone()
        }
        fn pq(&self, _peer: Ipv4Addr) -> bool {
            lock(&self.pq_next)
                .pop_front()
                .unwrap_or_else(|| self.pq_always.load(SeqCst))
        }
        fn has_addr(&self, addr: Ipv4Addr) -> bool {
            lock(&self.addr_ours)
                .unwrap_or_else(|| lock(&self.status).as_ref().is_ok_and(|t| t.addr == addr))
        }
        fn bind(&self, _addr: Ipv4Addr, port: u16) -> std::io::Result<TcpListener> {
            TcpListener::bind((LOCAL, port))
        }
    }

    struct App {
        news: Mutex<mpsc::Sender<()>>,
        alarms: AtomicUsize,
        pulls: AtomicUsize,
        /// Вікно знімка не дає: зайняте чи спить.
        mute: AtomicBool,
        record: Mutex<Value>,
        unreadable: AtomicBool,
        phone: OnceLock<Weak<Phone>>,
        /// Події `phone-change`.
        asked: Mutex<mpsc::Sender<Asked>>,
        /// Події `phone-ask` і `phone-ask-stop`.
        questions: Mutex<mpsc::Sender<(u64, String, Question)>>,
        stops: Mutex<Vec<Option<String>>>,
        /// Записане «на диск»: день і ключі.
        applied: Mutex<Vec<(String, Map<String, Value>)>>,
        /// Доки тест тримає цей замок, запис триває.
        disk: Mutex<()>,
        writing: AtomicBool,
        disk_fails: AtomicBool,
    }

    type Asked = (u64, String, Change);

    impl Shell for Arc<App> {
        fn changed(&self) {
            let _ = lock(&self.news).send(());
        }
        // «Вебвʼю» відповідає одразу демо-знімком.
        fn pull(&self, n: u64) {
            self.pulls.fetch_add(1, SeqCst);
            if self.mute.load(SeqCst) {
                return;
            }
            if let Some(phone) = self.phone.get().and_then(Weak::upgrade) {
                phone.answer(n, Some(DEMO), None);
            }
        }
        fn alarm(&self) {
            self.alarms.fetch_add(1, SeqCst);
        }
        fn state(&self) -> Result<Value, String> {
            if self.unreadable.load(SeqCst) {
                return Err("помилка читання".into());
            }
            Ok(lock(&self.record).clone())
        }
        fn change(&self, n: u64, order: &str, change: &Change) {
            let _ = lock(&self.asked).send((n, order.to_string(), change.clone()));
        }
        fn ask(&self, n: u64, id: &str, question: &Question) {
            let _ = lock(&self.questions).send((n, id.to_string(), question.clone()));
        }
        fn ask_stop(&self, id: Option<&str>) {
            lock(&self.stops).push(id.map(str::to_string));
        }
        fn apply(&self, day: &str, set: Map<String, Value>) -> Result<(), String> {
            self.writing.store(true, SeqCst);
            let _disk = lock(&self.disk);
            if self.disk_fails.load(SeqCst) {
                return Err("диск".into());
            }
            lock(&self.applied).push((day.to_string(), set));
            Ok(())
        }
    }

    struct Rig {
        phone: Arc<Phone>,
        vault: Arc<Vault>,
        net: Arc<Net>,
        app: Arc<App>,
        news: mpsc::Receiver<()>,
        asked: mpsc::Receiver<Asked>,
        questions: mpsc::Receiver<(u64, String, Question)>,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            self.phone.stop();
        }
    }

    type Client = thread::JoinHandle<(Result<(), Error>, Option<(Id, Secret)>)>;

    fn rig_with(vault: Arc<Vault>, set: impl FnOnce(&mut Config, &Net)) -> Rig {
        let net = Arc::new(Net {
            status: Mutex::new(Ok(tail(TAILNET))),
            addr_ours: Mutex::default(),
            asked: AtomicUsize::new(0),
            pq_next: Mutex::default(),
            pq_always: AtomicBool::new(true),
        });
        let (send, news) = mpsc::channel();
        let (ask, asked) = mpsc::channel();
        let (put, questions) = mpsc::channel();
        let app = Arc::new(App {
            news: Mutex::new(send),
            alarms: AtomicUsize::new(0),
            pulls: AtomicUsize::new(0),
            mute: AtomicBool::new(false),
            record: Mutex::new(json!({})),
            unreadable: AtomicBool::new(false),
            phone: OnceLock::new(),
            asked: Mutex::new(ask),
            questions: Mutex::new(put),
            stops: Mutex::default(),
            applied: Mutex::default(),
            disk: Mutex::default(),
            writing: AtomicBool::new(false),
            disk_fails: AtomicBool::new(false),
        });
        let mut cfg = Config::new(0, true);
        cfg.allow = |_| true;
        cfg.snapshot = WAIT;
        cfg.code = WAIT;
        cfg.pin_pause = SHORT;
        cfg.ask_gap = Duration::ZERO;
        set(&mut cfg, &net);
        let phone = Phone::new(
            cfg,
            Box::new(net.clone()),
            Keys::open(Box::new(vault.clone())),
            Box::new(app.clone()),
        );
        app.phone.set(Arc::downgrade(&phone)).ok().unwrap();
        phone.run().unwrap();
        Rig {
            phone,
            vault,
            net,
            app,
            news,
            asked,
            questions,
        }
    }

    fn rig(set: impl FnOnce(&mut Config, &Net)) -> Rig {
        rig_with(Arc::default(), set)
    }

    impl Rig {
        /// Чекає на подію, після якої стан такий, як треба.
        fn until(&self, ready: impl Fn(&Status) -> bool) -> Status {
            let deadline = Instant::now() + WAIT;
            loop {
                let status = self.phone.status();
                if ready(&status) {
                    return status;
                }
                assert!(Instant::now() < deadline, "не дочекалися: {status:?}");
                let _ = self.news.recv_timeout(SHORT);
            }
        }

        /// Для того, що не відображається у стані.
        fn wait_for(&self, what: &str, ready: impl Fn() -> bool) {
            let deadline = Instant::now() + WAIT;
            while !ready() {
                assert!(Instant::now() < deadline, "не дочекалися: {what}");
                let _ = self.news.recv_timeout(Duration::from_millis(5));
            }
        }

        fn on(&self) {
            self.phone.turn_on(None).unwrap();
            self.until(|s| s.listening);
        }

        fn port(&self) -> u16 {
            lock(&self.phone.state).live.unwrap().addr.port()
        }

        fn connect(&self) -> TcpConn {
            connect(self.port())
        }

        /// Те, що телефон прочитав би з QR.
        fn scanned(&self) -> Invite {
            let s = lock(&self.phone.state);
            let pairing = s.invite.as_ref().unwrap();
            Invite {
                id: pairing.id,
                secret: pairing.secret.clone(),
                addr: s.live.unwrap().addr,
            }
        }

        /// Телефон у своєму потоці; цифри приходять каналом.
        fn pairing(&self) -> (Client, mpsc::Receiver<String>) {
            let invite = self.scanned();
            let mut conn = self.connect();
            let (show, digits) = mpsc::channel();
            let client = thread::spawn(move || {
                let mut saved = None;
                let done = pair(
                    &mut conn,
                    invite,
                    |code| show.send(code.to_string()).unwrap(),
                    |id, key| {
                        saved = Some((*id, key.clone()));
                        true
                    },
                );
                (done, saved)
            });
            (client, digits)
        }

        fn code_step(&self) {
            self.until(|s| matches!(s.pair, Some(PairView::Code { .. })));
        }

        /// Повне підключення від QR до ключа.
        fn paired(&self) -> (Id, Secret) {
            self.phone.invite(None).unwrap();
            let (client, digits) = self.pairing();
            let code = digits.recv_timeout(WAIT).unwrap();
            self.code_step();
            // Цифри вводять групами.
            self.phone
                .code(&format!("{} {}", &code[..3], &code[3..]))
                .unwrap();
            let (done, saved) = client.join().unwrap();
            done.unwrap();
            saved.unwrap()
        }

        /// Підключення, яке має закінчитися відмовою ще до цифр.
        fn refused(&self) {
            self.phone.invite(None).unwrap();
            let (client, _digits) = self.pairing();
            let (done, saved) = client.join().unwrap();
            assert_eq!(done, Err(Error::Denied));
            assert!(saved.is_none());
            let status = self.until(|s| s.last_pair.is_some());
            assert_eq!((status.last_pair, status.paired_at), (Some("no_pq"), None));
        }
    }

    fn connect(port: u16) -> TcpConn {
        TcpConn::new(TcpStream::connect((LOCAL, port)).unwrap(), WAIT).unwrap()
    }

    /// Чи сервер закрив зʼєднання.
    fn closed(c: &mut TcpConn, within: Duration) -> bool {
        phone_core::Conn::limit(c, within).unwrap();
        match c.read(&mut [0; 64]) {
            Ok(n) => n == 0,
            Err(e) => e.kind() != ErrorKind::TimedOut,
        }
    }

    /// Один запит телефона. Дочитує до кінця: тоді сервер уже все порахував.
    fn ask(port: u16, id: &Id, key: &Secret) -> Result<Reply, Error> {
        let mut c = connect(port);
        let reply = fetch(&mut c, id, key, SNAP_V);
        assert!(closed(&mut c, WAIT));
        reply
    }

    fn stranger(port: u16) {
        assert!(ask(port, &random_id().unwrap(), &Secret::random().unwrap()).is_err());
    }

    fn refuses(port: u16) -> bool {
        TcpStream::connect((LOCAL, port)).is_err()
    }

    fn expect_bits(invite: &Invite) -> String {
        QrCode::with_error_correction_level(invite.to_qr().as_bytes(), EcLevel::M)
            .unwrap()
            .to_colors()
            .into_iter()
            .map(|c| if c == Color::Dark { '1' } else { '0' })
            .collect()
    }

    #[test]
    fn pairing_then_a_snapshot_then_disconnecting() {
        let r = rig(|_, _| {});
        r.on();
        let qr = r.phone.invite(None).unwrap();
        assert_eq!(qr.bits, expect_bits(&r.scanned()));
        assert_eq!(qr.bits.len(), qr.size * qr.size);
        assert!(qr.left > 100);
        let (id, key) = r.paired();
        let status = r.until(|s| s.paired_at.is_some());
        assert_eq!((status.last_pair, status.pair), (Some("ok"), None));

        match ask(r.port(), &id, &key).unwrap() {
            Reply::Snapshot { stale, data } => {
                assert!(!stale);
                assert!(!phone_core::read(&data).unwrap().can_change);
            }
            _ => panic!("мав бути знімок"),
        }
        let status = r.phone.status();
        assert!(status.seen_at.is_some() && status.snap_at.is_some());
        // Дозвіл іде в знімок із Keychain, і змінений дає новий знімок.
        for on in [true, false] {
            r.phone.set_change(on, None).unwrap();
            match ask(r.port(), &id, &key).unwrap() {
                Reply::Snapshot { data, .. } => {
                    assert_eq!(phone_core::read(&data).unwrap().can_change, on)
                }
                _ => panic!("мав бути знімок"),
            }
        }

        r.phone.revoke().unwrap();
        assert_eq!(r.phone.status().paired_at, None);
        assert!(matches!(ask(r.port(), &id, &key), Ok(Reply::Revoked)));
        assert_eq!(r.app.alarms.load(SeqCst), 0);
    }

    #[test]
    fn protection_lost_between_the_code_and_the_key_gives_no_key() {
        let r = rig(|_, net| lock(&net.pq_next).extend([true, false]));
        r.on();
        let stored = lock(&r.vault.text).clone();
        r.phone.invite(None).unwrap();
        let (client, digits) = r.pairing();
        let code = digits.recv_timeout(WAIT).unwrap();
        r.code_step();
        r.phone.code(&code).unwrap();
        let (done, saved) = client.join().unwrap();
        assert_eq!(done, Err(Error::Denied));
        assert!(saved.is_none());
        let status = r.until(|s| s.last_pair.is_some());
        assert_eq!((status.last_pair, status.paired_at), (Some("no_pq"), None));
        assert_eq!(*lock(&r.vault.text), stored, "запису немає");
    }

    #[test]
    fn the_real_app_requires_protection_even_from_its_own_address() {
        let r = rig(|_, net| {
            net.set(Ok(tail(LOCAL)));
            net.pq_always.store(false, SeqCst);
        });
        r.on();
        r.refused();
    }

    #[test]
    fn the_test_build_skips_protection_only_for_its_own_address() {
        let own = rig(|cfg, net| {
            cfg.real = false;
            net.set(Ok(tail(LOCAL)));
            net.pq_always.store(false, SeqCst);
        });
        own.on();
        own.paired();

        let other = rig(|cfg, net| {
            cfg.real = false;
            net.pq_always.store(false, SeqCst);
        });
        other.on();
        other.refused();

        assert!(pq_exempt(false, LOCAL, LOCAL));
        assert!(!pq_exempt(true, LOCAL, LOCAL));
        assert!(!pq_exempt(false, LOCAL, TAILNET));
    }

    #[test]
    fn a_new_qr_cancels_the_old_one_and_the_code_goes_only_to_the_new() {
        let r = rig(|_, _| {});
        r.on();
        r.phone.invite(None).unwrap();
        let (old, old_digits) = r.pairing();
        old_digits.recv_timeout(WAIT).unwrap();
        r.code_step();

        let (id, _) = r.paired();
        let (done, saved) = old.join().unwrap();
        assert_eq!(done, Err(Error::Denied));
        assert!(saved.is_none());
        assert_eq!(r.phone.status().last_pair, Some("ok"));
        assert!(matches!(r.phone.keys.device(&id), Some(Device::Active(_))));
    }

    #[test]
    fn three_wrong_codes_deny_and_mistyped_ones_cost_nothing() {
        let r = rig(|_, _| {});
        r.on();
        r.phone.invite(None).unwrap();
        assert!(r.phone.code("123456").is_err(), "цифр ще ніхто не чекає");
        let (client, digits) = r.pairing();
        let right = digits.recv_timeout(WAIT).unwrap();
        let wrong = if right == "000000" {
            "111111"
        } else {
            "000000"
        };
        for tries in (1..=3).rev() {
            r.until(|s| matches!(s.pair, Some(PairView::Code { tries: t, .. }) if t == tries));
            r.wait_for("черга коду", || {
                lock(&r.phone.state)
                    .invite
                    .as_ref()
                    .and_then(|i| i.code.as_ref())
                    .is_some_and(|c| c.waiting && c.tries == tries)
            });
            for typo in ["12345", "1234567", "12345a", ""] {
                assert!(r.phone.code(typo).is_err(), "{typo}");
            }
            r.phone.code(wrong).unwrap();
        }
        assert_eq!(client.join().unwrap().0, Err(Error::Denied));
        assert_eq!(r.until(|s| s.last_pair.is_some()).last_pair, Some("denied"));
    }

    #[test]
    fn a_code_not_entered_in_time_and_an_unscanned_qr_expire() {
        let r = rig(|cfg, _| cfg.code = SHORT);
        r.on();
        r.phone.invite(None).unwrap();
        let (client, _digits) = r.pairing();
        assert_eq!(client.join().unwrap().0, Err(Error::Denied));
        assert_eq!(
            r.until(|s| s.last_pair.is_some()).last_pair,
            Some("expired")
        );

        let r = rig(|cfg, _| cfg.invite = SHORT);
        r.on();
        r.phone.invite(None).unwrap();
        let status = r.until(|s| s.pair.is_none());
        assert_eq!(status.last_pair, Some("expired"));
    }

    #[test]
    fn cancelling_disconnecting_or_turning_off_ends_a_waiting_pairing() {
        let stops: [fn(&Phone); 3] = [
            |p| p.invite_cancel(),
            |p| p.revoke().unwrap(),
            |p| p.turn_off().unwrap(),
        ];
        for stop in stops {
            let r = rig(|_, _| {});
            r.on();
            r.phone.invite(None).unwrap();
            let (client, digits) = r.pairing();
            let code = digits.recv_timeout(WAIT).unwrap();
            r.code_step();
            stop(&r.phone);
            let (done, saved) = client.join().unwrap();
            assert!(done.is_err() && saved.is_none());
            assert!(r.phone.code(&code).is_err());
            let status = r.phone.status();
            assert_eq!((status.pair, status.paired_at), (None, None));
        }
    }

    // Зʼєднання, прийняте до вимкнення, нічого не отримує навіть після того, як
    // доступ увімкнули знову.
    #[test]
    fn a_connection_from_before_turning_off_gets_nothing() {
        let r = rig(|_, _| {});
        r.on();
        let (id, key) = r.paired();
        let mut old = r.connect();
        r.wait_for("зʼєднання прийнято", || {
            !lock(&r.phone.state).connections.is_empty()
        });
        r.phone.turn_off().unwrap();
        r.on();
        assert!(fetch(&mut old, &id, &key, SNAP_V).is_err());
        assert!(matches!(
            ask(r.port(), &id, &key),
            Ok(Reply::Snapshot { .. })
        ));
    }

    #[test]
    fn a_third_connection_from_one_address_and_a_fifth_at_all_are_dropped() {
        for (per_address, kept) in [(2, 2), (10, 4)] {
            let r = rig(|cfg, _| cfg.max_per_ip = per_address);
            r.on();
            // Приймає один потік по черзі, тож порядок зберігається.
            let mut open: Vec<_> = (0..kept).map(|_| r.connect()).collect();
            let mut extra = r.connect();
            assert!(closed(&mut extra, WAIT), "{per_address}");
            for c in &mut open {
                assert!(!closed(c, Duration::from_millis(20)), "{per_address}");
            }
            // Місце звільняється, коли зʼєднання закрили.
            drop(open);
            r.wait_for("місця вільні", || {
                lock(&r.phone.state).connections.is_empty()
            });
        }
    }

    // Навіть із чинним ключем: телефон, що прийшов не через Tailscale, не
    // отримує нічого.
    #[test]
    fn an_address_outside_the_tailnet_is_dropped_without_a_byte() {
        let vault = Arc::<Vault>::default();
        let (id, key) = ([1; 16], Secret::from_bytes([2; 32]));
        let keys = Keys::open(Box::new(vault.clone()));
        keys.set_on(true).unwrap();
        keys.pair(&id, &key).unwrap();
        let r = rig_with(vault, |cfg, _| cfg.allow = from_tailnet);
        r.until(|s| s.listening);
        assert!(ask(r.port(), &id, &key).is_err());
        assert_eq!(r.phone.status().seen_at, None);
        assert_eq!(r.app.pulls.load(SeqCst), 0);
    }

    #[test]
    fn five_failures_raise_one_alarm() {
        let r = rig(|_, _| {});
        r.on();
        for _ in 0..4 {
            stranger(r.port());
        }
        assert_eq!(r.app.alarms.load(SeqCst), 0);
        for _ in 0..8 {
            stranger(r.port());
        }
        assert_eq!(r.app.alarms.load(SeqCst), 1);
    }

    #[test]
    fn alarms_are_counted_within_ten_minutes_and_repeat_after_an_hour() {
        let r = rig(|_, _| {});
        let mut s = lock(&r.phone.state);
        let start = Instant::now();
        let at = |secs| start + Duration::from_secs(secs);
        let mut alarms = |times: &[u64]| -> Vec<bool> {
            times
                .iter()
                .map(|t| count_failure(&mut s, at(*t)))
                .collect()
        };
        assert_eq!(alarms(&[0, 1, 2, 3, 700]), [false; 5]);
        assert_eq!(alarms(&[701, 702, 703, 704]), [false, false, false, true]);
        assert_eq!(alarms(&[705, 706, 707, 708, 709]), [false; 5]);
        assert_eq!(
            alarms(&[4400, 4401, 4402, 4403, 4404]),
            [false, false, false, false, true]
        );
        assert!(s.failures.len() <= FAILURES);
    }

    #[test]
    fn a_vanished_address_closes_the_port_and_a_new_one_is_listened_to() {
        let r = rig(|cfg, _| {
            cfg.alive = Duration::from_millis(20);
            cfg.retry = Duration::from_millis(20);
        });
        r.on();
        let old = r.port();
        r.net.set(Err(Why::Off));
        let status = r.until(|s| !s.listening && s.why.is_some());
        assert_eq!((status.on, status.why), (true, Some("off")));
        r.wait_for("порт закрито", || refuses(old));

        let other = Ipv4Addr::new(100, 64, 0, 77);
        r.net.set(Ok(tail(other)));
        assert_eq!(r.until(|s| s.listening).why, None);
        assert_eq!(lock(&r.phone.state).live.unwrap().own, other);
        drop(r.connect());

        // Адреса змінилась, поки Tailscale працював.
        r.net.set(Ok(tail(TAILNET)));
        r.wait_for("нова адреса", || {
            lock(&r.phone.state).live.is_some_and(|l| l.own == TAILNET)
        });
    }

    #[test]
    fn a_busy_port_is_reported_without_a_loop_and_retried_on_request() {
        let busy = TcpListener::bind((LOCAL, 0)).unwrap();
        let port = busy.local_addr().unwrap().port();
        let r = rig(|cfg, _| cfg.port = port);
        r.phone.turn_on(None).unwrap();
        let status = r.until(|s| s.why.is_some());
        assert_eq!(
            (status.why, status.listening, status.port),
            (Some("port_busy"), false, port)
        );
        thread::sleep(SHORT);
        assert_eq!(r.net.asked.load(SeqCst), 1);
        drop(busy);
        r.phone.retry().unwrap();
        assert_eq!(r.until(|s| s.listening).why, None);
    }

    #[test]
    fn while_off_there_is_no_listener_and_tailscale_is_not_run() {
        let r = rig(|_, _| {});
        thread::sleep(SHORT);
        let status = r.phone.status();
        assert_eq!(
            (status.on, status.listening, status.why),
            (false, false, None)
        );
        assert!(r.phone.invite(None).is_err());
        assert_eq!(r.net.asked.load(SeqCst), 0);

        r.on();
        let (port, asked) = (r.port(), r.net.asked.load(SeqCst));
        r.phone.turn_off().unwrap();
        assert!(!r.phone.status().listening);
        r.wait_for("порт закрито", || refuses(port));
        r.phone.retry().unwrap();
        thread::sleep(SHORT);
        assert_eq!(r.net.asked.load(SeqCst), asked);
    }

    #[test]
    fn turning_off_stops_the_listener_even_when_it_cannot_be_saved() {
        let r = rig(|_, _| {});
        r.on();
        let port = r.port();
        r.vault.deny_save.store(true, SeqCst);
        assert!(r.phone.turn_off().is_err());
        assert!(!r.phone.status().listening);
        r.wait_for("порт закрито", || refuses(port));
    }

    // `gate` тримає той, хто пише в Keychain, доки на екрані запит macOS.
    #[test]
    fn turning_off_does_not_wait_for_an_open_keychain_request() {
        let r = rig(|_, _| {});
        r.on();
        r.phone.invite(None).unwrap();
        let port = r.port();
        let gate = lock(&r.phone.gate);
        let phone = Arc::clone(&r.phone);
        let off = thread::spawn(move || phone.turn_off());
        r.wait_for("порт закрито", || refuses(port));
        let status = r.phone.status();
        assert_eq!((status.on, status.pair), (false, None));
        drop(gate);
        off.join().unwrap().unwrap();
        assert!(!r.phone.status().on);
        assert_eq!(r.vault.on(), Some(false));
    }

    #[test]
    fn disconnecting_does_not_wait_for_an_open_keychain_request() {
        let r = rig(|_, _| {});
        r.on();
        r.paired();
        let live = lock(&r.phone.state).revokes;
        let gate = lock(&r.phone.gate);
        let phone = Arc::clone(&r.phone);
        let revoke = thread::spawn(move || phone.revoke());
        r.wait_for("старі зʼєднання відрізано", || {
            lock(&r.phone.state).revokes > live
        });
        drop(gate);
        revoke.join().unwrap().unwrap();
        assert_eq!(r.phone.status().paired_at, None);
    }

    #[test]
    fn a_denied_keychain_is_read_again_only_on_request() {
        let vault = Arc::<Vault>::default();
        vault.deny_load.store(true, SeqCst);
        let r = rig_with(vault, |_, _| {});
        let status = r.until(|s| s.why.is_some());
        assert_eq!((status.why, status.on), (Some("keychain"), false));
        for _ in 0..5 {
            r.phone.status();
        }
        r.phone.invite_cancel();
        assert!(r.phone.invite(None).is_err());
        assert!(r.phone.revoke().is_err());
        assert!(r.phone.turn_off().is_err());
        assert_eq!(r.vault.loads.load(SeqCst), 1);
        assert_eq!(r.net.asked.load(SeqCst), 0);

        assert!(r.phone.retry().is_err());
        assert_eq!(r.vault.loads.load(SeqCst), 2);
        r.vault.deny_load.store(false, SeqCst);
        r.phone.retry().unwrap();
        assert_eq!(r.phone.status().why, None);
    }

    #[test]
    fn a_stored_switch_starts_the_listener_and_refreshes_the_snapshot() {
        let vault = Arc::<Vault>::default();
        let keys = Keys::open(Box::new(vault.clone()));
        keys.set_on(true).unwrap();
        keys.pair(&[1; 16], &Secret::from_bytes([2; 32])).unwrap();
        let r = rig_with(vault, |cfg, _| cfg.refresh = Duration::from_millis(30));
        let status = r.until(|s| s.listening && s.snap_at.is_some());
        assert!(status.paired_at.is_some());
        assert!(r.app.pulls.load(SeqCst) >= 1);
    }

    // `printf '%s' 'a1b2c3d4e5f60718:4821' | shasum -a 256`, як `pinHash()` в апці.
    const HASH: &str = "1987a39725caa2311606f731fcc604cd49d20501589d8c7fba997d951f2c12b0";

    #[test]
    fn a_wrong_app_code_gives_no_qr_and_costs_a_pause() {
        let r = rig(|_, _| {});
        r.on();
        *lock(&r.app.record) = json!({"pinHash": HASH, "pinSalt": "a1b2c3d4e5f60718"});
        assert!(r.phone.invite(None).is_err());
        let start = Instant::now();
        thread::scope(|scope| {
            scope.spawn(|| assert!(r.phone.invite(Some("0000")).is_err()));
            scope.spawn(|| assert!(r.phone.turn_on(Some("0000")).is_err()));
        });
        // Паралельні спроби не обходять паузу.
        assert!(start.elapsed() >= SHORT * 2);
        assert_eq!(r.phone.status().pair, None);
        r.phone.invite(Some("4821")).unwrap();
        r.phone.turn_on(Some("4821")).unwrap();
        r.phone.revoke().unwrap();
        r.phone.turn_off().unwrap();
    }

    #[test]
    fn a_damaged_app_code_is_not_the_same_as_none() {
        let open = |v: Value| matches!(pin_record(&v), PinRecord::Open);
        assert!(open(json!({})));
        assert!(open(json!({"pinHash": null})));
        assert!(open(json!({"pinHash": ""})));
        for bad in [
            json!({"pinHash": 5, "pinSalt": "a"}),
            json!({"pinHash": HASH}),
            json!({"pinHash": HASH, "pinSalt": 1}),
        ] {
            assert!(matches!(pin_record(&bad), PinRecord::Damaged), "{bad}");
        }
        assert_eq!(pin_hash("4821", "a1b2c3d4e5f60718"), HASH);
    }

    #[test]
    fn an_old_tailscale_serves_but_does_not_pair() {
        let r = rig(|_, net| {
            net.set(Ok(Tail {
                addr: TAILNET,
                version: (1, 106, 4),
            }))
        });
        r.on();
        let status = r.phone.status();
        assert_eq!((status.old, status.why), (true, None));
        assert!(r.phone.invite(None).err().unwrap().contains("1.106.5"));
    }

    #[test]
    fn the_reason_from_the_webview_reaches_the_screen_and_events_mean_changes() {
        let r = rig(|_, _| {});
        r.on();
        for (why, shown) in [("fx", "fx"), ("broken", "broken"), ("error", "bad")] {
            let n = r.phone.snap.ask(|_| {});
            r.phone.answer(n, None, Some(why));
            assert_eq!(r.phone.status().snap_why, Some(shown));
        }
        let n = r.phone.snap.ask(|_| {});
        r.phone.answer(n, None, None);
        assert_eq!(r.phone.status().snap_why, Some("bad"));

        while r.news.recv_timeout(SHORT).is_ok() {}
        r.phone.publish();
        r.phone.retry().unwrap();
        assert!(r.news.recv_timeout(SHORT).is_err(), "без змін — без події");
    }

    #[test]
    fn an_unsaved_disconnection_is_shown_and_saved_only_by_a_person() {
        let r = rig(|_, _| {});
        r.on();
        let (id, key) = r.paired();
        assert!(!r.phone.status().unsaved);
        r.vault.deny_save.store(true, SeqCst);
        assert!(r.phone.revoke().is_err());
        let status = r.phone.status();
        assert_eq!((status.unsaved, status.paired_at), (true, None));

        r.vault.deny_save.store(false, SeqCst);
        let saves = r.vault.saves.load(SeqCst);
        assert!(matches!(ask(r.port(), &id, &key), Ok(Reply::Revoked)));
        stranger(r.port());
        assert_eq!(r.vault.saves.load(SeqCst), saves, "мережа не пише");
        assert!(r.phone.status().unsaved);

        r.phone.retry().unwrap();
        assert!(!r.phone.status().unsaved);
        assert_eq!(r.vault.saves.load(SeqCst), saves + 1);
        let again = Keys::open(Box::new(r.vault.clone()));
        assert!(matches!(again.device(&id), Some(Device::Revoked(_))));
        r.phone.retry().unwrap();
        assert_eq!(r.vault.saves.load(SeqCst), saves + 1, "боргу немає");
    }

    #[test]
    fn an_unsaved_turning_off_is_shown_until_a_retry_saves_it() {
        let r = rig(|_, _| {});
        r.on();
        r.vault.deny_save.store(true, SeqCst);
        assert!(r.phone.turn_off().is_err());
        assert!(r.phone.status().unsaved);
        assert!(r.phone.retry().is_err());
        assert!(r.phone.status().unsaved);
        r.vault.deny_save.store(false, SeqCst);
        r.phone.retry().unwrap();
        let status = r.phone.status();
        assert_eq!((status.unsaved, status.on), (false, false));
        assert_eq!(r.vault.on(), Some(false));
    }

    #[test]
    fn any_successful_write_clears_the_unsaved_mark() {
        let r = rig(|_, _| {});
        r.on();
        r.vault.deny_save.store(true, SeqCst);
        assert!(r.phone.turn_off().is_err());
        r.vault.deny_save.store(false, SeqCst);
        r.phone.turn_on(None).unwrap();
        assert!(!r.phone.status().unsaved);

        r.until(|s| s.listening);
        r.paired();
        r.vault.deny_save.store(true, SeqCst);
        assert!(r.phone.revoke().is_err());
        assert!(r.phone.status().unsaved);
        r.vault.deny_save.store(false, SeqCst);
        r.paired();
        assert!(!r.phone.status().unsaved);
    }

    // Інакше «Спробувати ще раз» увімкнуло б доступ зі старого запису.
    #[test]
    fn turning_off_without_a_readable_keychain_holds_after_it_is_read() {
        let vault = Arc::<Vault>::default();
        Keys::open(Box::new(vault.clone())).set_on(true).unwrap();
        vault.deny_load.store(true, SeqCst);
        let r = rig_with(vault, |_, _| {});
        r.until(|s| s.why.is_some());
        let loads = r.vault.loads.load(SeqCst);
        assert!(r.phone.revoke().is_err());
        assert!(!r.phone.status().unsaved, "відʼєднання нічого не змінило");
        assert!(r.phone.turn_off().is_err());
        assert!(r.phone.status().unsaved);
        assert_eq!(r.vault.loads.load(SeqCst), loads, "Keychain не чіпали");
        assert!(r.phone.retry().is_err());
        assert!(r.phone.status().unsaved);

        r.vault.deny_load.store(false, SeqCst);
        r.phone.retry().unwrap();
        let status = r.phone.status();
        assert_eq!(
            (status.on, status.unsaved, status.why),
            (false, false, None)
        );
        assert_eq!(r.vault.on(), Some(false));
        thread::sleep(SHORT);
        assert!(!r.phone.status().listening);
        assert_eq!(r.net.asked.load(SeqCst), 0);
    }

    #[test]
    fn a_failed_status_keeps_the_listener_while_the_address_is_ours() {
        let r = rig(|cfg, _| cfg.retry = Duration::from_millis(20));
        r.on();
        r.phone.invite(None).unwrap();
        let (port, epoch) = (r.port(), lock(&r.phone.state).epoch);
        let asked = r.net.asked.load(SeqCst);
        *lock(&r.net.addr_ours) = Some(true);
        r.net.set(Err(Why::Off));
        // Повне питання — одразу; далі воно має повторюватися саме.
        r.phone.retry().unwrap();
        r.wait_for("повтор", || r.net.asked.load(SeqCst) >= asked + 3);
        let status = r.phone.status();
        assert_eq!((status.listening, status.why), (true, None));
        assert!(status.pair.is_some());
        assert_eq!(lock(&r.phone.state).epoch, epoch);
        drop(connect(port));
    }

    #[test]
    fn a_failed_status_without_the_address_closes_the_port() {
        let r = rig(|_, _| {});
        r.on();
        let port = r.port();
        r.net.set(Err(Why::Off));
        r.phone.retry().unwrap();
        let status = r.until(|s| !s.listening);
        assert_eq!((status.on, status.why), (true, Some("off")));
        r.wait_for("порт закрито", || refuses(port));
    }

    #[test]
    fn an_unreadable_app_state_gives_no_qr() {
        let r = rig(|_, _| {});
        r.on();
        r.app.unreadable.store(true, SeqCst);
        let why = r.phone.invite(None).err().expect("QR без перевірки коду");
        assert_eq!(why, "Код апки не читається. Задайте його знову");
        assert_eq!(r.phone.turn_on(Some("4821")), Err(why));
        assert_eq!(r.phone.status().pair, None);
    }

    const DAY: &str = "2026-12-23";

    fn order() -> Order {
        Order {
            id: random_id().unwrap(),
            change: Change::ProjectStatus(StatusChange {
                id: "p1".into(),
                was: Project::Active,
                to: Project::Done,
                date: None,
            }),
        }
    }

    type Sent = thread::JoinHandle<Result<Outcome, Error>>;

    fn send(port: u16, id: Id, key: &Secret, order: Order) -> Sent {
        let key = key.clone();
        thread::spawn(move || send_change(&mut connect(port), &id, &key, &order))
    }

    fn one_key() -> Map<String, Value> {
        json!({"projects": []}).as_object().unwrap().clone()
    }

    fn apply(phone: &Phone, n: u64) -> Result<(), String> {
        phone.change_apply(n, DAY, one_key(), json!({"project": "p1"}), None)
    }

    fn done() -> Outcome {
        Outcome::Done {
            receipt: Receipt {
                project: Some("p1".into()),
                ..Receipt::default()
            },
            doc: None,
        }
    }

    impl Rig {
        /// Підключений телефон із дозволом на зміни.
        fn allowed(&self) -> (Id, Secret) {
            self.on();
            let phone = self.paired();
            self.phone.set_change(true, None).unwrap();
            phone
        }

        fn asked(&self) -> Asked {
            self.asked.recv_timeout(WAIT).unwrap()
        }

        fn applied(&self) -> usize {
            lock(&self.app.applied).len()
        }

        fn writing(&self) {
            self.wait_for("запис почався", || {
                self.app.writing.load(SeqCst)
            });
        }
    }

    #[test]
    fn a_change_reaches_the_window_and_is_answered_after_the_write() {
        let r = rig(|_, _| {});
        let (id, key) = r.allowed();
        let order = order();
        let client = send(r.port(), id, &key, order.clone());
        let (n, hex_id, change) = r.asked();
        assert_eq!((hex_id, change), (hex::encode(order.id), order.change));
        assert!(!client.is_finished(), "відповідь лише після запису");
        r.phone
            .change_apply(
                n,
                DAY,
                one_key(),
                json!({"project": "p1"}),
                Some(Zeroizing::new(b"<html>".to_vec())),
            )
            .unwrap();
        match client.join().unwrap().unwrap() {
            Outcome::Done { receipt, doc } => {
                assert_eq!(receipt.project.as_deref(), Some("p1"));
                assert_eq!(doc.unwrap().as_slice(), b"<html>");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(*lock(&r.app.applied), [(DAY.to_string(), one_key())]);
    }

    #[test]
    fn without_the_permission_the_window_hears_nothing() {
        let r = rig(|_, _| {});
        r.on();
        let (id, key) = r.paired();
        assert!(!r.phone.status().change);
        assert_eq!(
            send(r.port(), id, &key, order()).join().unwrap(),
            Ok(Outcome::Off)
        );
        assert!(r.asked.try_recv().is_err());
        assert_eq!(r.applied(), 0);
    }

    #[test]
    fn forbidding_while_the_window_thinks_leaves_nothing_to_write() {
        let r = rig(|cfg, _| cfg.change = WAIT * 6);
        let (id, key) = r.allowed();
        let client = send(r.port(), id, &key, order());
        let (n, ..) = r.asked();
        r.phone.set_change(false, None).unwrap();
        assert_eq!(client.join().unwrap(), Ok(Outcome::Off));
        assert!(apply(&r.phone, n).is_err());
        assert_eq!(r.applied(), 0);
    }

    #[test]
    fn disconnecting_between_the_event_and_the_write_leaves_nothing_to_write() {
        let r = rig(|cfg, _| cfg.change = WAIT * 6);
        let (id, key) = r.allowed();
        let client = send(r.port(), id, &key, order());
        let (n, ..) = r.asked();
        r.phone.revoke().unwrap();
        assert!(apply(&r.phone, n).is_err());
        assert_eq!(client.join().unwrap(), Ok(Outcome::Revoked));
        assert_eq!(r.applied(), 0);
    }

    // Коли кнопка на Mac спрацювала, запису вже немає й не буде.
    #[test]
    fn disconnecting_forbidding_and_turning_off_wait_for_a_write_in_progress() {
        let stops: [fn(&Phone); 3] = [
            |p| p.revoke().unwrap(),
            |p| p.set_change(false, None).unwrap(),
            |p| p.turn_off().unwrap(),
        ];
        for (kind, stop) in stops.into_iter().enumerate() {
            let r = rig(|cfg, _| {
                cfg.change = WAIT * 6;
                cfg.change_late = WAIT;
            });
            let (id, key) = r.allowed();
            let client = send(r.port(), id, &key, order());
            let (n, ..) = r.asked();
            let disk = lock(&r.app.disk);
            thread::scope(|scope| {
                let writer = scope.spawn(|| apply(&r.phone, n));
                r.writing();
                let stopper = scope.spawn(|| stop(&r.phone));
                r.wait_for("позначка", || {
                    let s = lock(&r.phone.state);
                    !s.allow.change || !s.on
                });
                thread::sleep(SHORT);
                assert!(!stopper.is_finished(), "{kind}: запис іще триває");
                drop(disk);
                writer.join().unwrap().unwrap();
                stopper.join().unwrap();
            });
            assert_eq!(r.applied(), 1);
            // Чим закінчиться звʼязок, залежить від того, що саме натиснули.
            let _ = client.join().unwrap();

            let right = lock(&r.phone.state);
            let (epoch, revokes) = (right.epoch, right.revokes);
            drop(right);
            let link = Link {
                phone: &r.phone,
                peer: LOCAL,
                own: TAILNET,
                epoch,
                revokes,
                burned: Mutex::new(None),
            };
            assert_eq!(link.change(&id, order()), Outcome::Off, "{kind}");
            assert!(r.asked.try_recv().is_err());
        }
    }

    // Позначки (`revokes`) самої досить: навіть без скасування команди.
    #[test]
    fn a_write_checks_the_right_again() {
        let spoils: [fn(&mut State); 4] = [
            |s| s.revokes += 1,
            |s| s.epoch += 1,
            |s| s.allow.change = false,
            |s| s.on = false,
        ];
        for spoil in spoils {
            let r = rig(|cfg, _| cfg.change = SHORT * 20);
            let (id, key) = r.allowed();
            let client = send(r.port(), id, &key, order());
            let (n, ..) = r.asked();
            spoil(&mut lock(&r.phone.state));
            assert!(apply(&r.phone, n).is_err());
            assert_eq!(r.applied(), 0);
            let _ = client.join().unwrap();
        }
    }

    #[test]
    fn a_new_phone_cancels_the_command_of_the_old_one() {
        let r = rig(|cfg, _| cfg.change = WAIT * 6);
        let (id, key) = r.allowed();
        let client = send(r.port(), id, &key, order());
        let (n, ..) = r.asked();
        r.paired();
        assert!(!r.phone.status().change);
        r.phone.set_change(true, None).unwrap();
        assert!(apply(&r.phone, n).is_err());
        assert_eq!(client.join().unwrap(), Ok(Outcome::Revoked));
        assert_eq!(r.applied(), 0);
    }

    #[test]
    fn a_command_not_applied_in_time_is_cancelled() {
        let r = rig(|cfg, _| cfg.change = SHORT * 10);
        let (id, key) = r.allowed();
        let client = send(r.port(), id, &key, order());
        let (n, ..) = r.asked();
        assert_eq!(
            client.join().unwrap(),
            Ok(Outcome::Refused(Refusal::NotReady))
        );
        assert!(apply(&r.phone, n).is_err());
        assert!(r.phone.change_refuse(n, "changed", None).is_err());
        assert_eq!(r.applied(), 0);
    }

    #[test]
    fn a_write_that_outlasts_both_limits_gives_no_answer() {
        let r = rig(|cfg, _| {
            cfg.change = SHORT * 20;
            cfg.change_late = SHORT;
        });
        let (id, key) = r.allowed();
        let client = send(r.port(), id, &key, order());
        let (n, ..) = r.asked();
        let disk = lock(&r.app.disk);
        thread::scope(|scope| {
            let writer = scope.spawn(|| apply(&r.phone, n));
            r.writing();
            assert_eq!(client.join().unwrap(), Ok(Outcome::NoAnswer));
            drop(disk);
            writer.join().unwrap().unwrap();
        });
        // Місце звільнилося.
        let client = send(r.port(), id, &key, order());
        let (n, ..) = r.asked();
        apply(&r.phone, n).unwrap();
        assert_eq!(client.join().unwrap(), Ok(done()));
    }

    #[test]
    fn a_write_that_ends_after_the_deadline_but_soon_is_answered() {
        let r = rig(|cfg, _| {
            cfg.change = SHORT * 10;
            cfg.change_late = WAIT;
        });
        let (id, key) = r.allowed();
        let client = send(r.port(), id, &key, order());
        let (n, ..) = r.asked();
        let disk = lock(&r.app.disk);
        thread::scope(|scope| {
            let writer = scope.spawn(|| apply(&r.phone, n));
            r.writing();
            thread::sleep(SHORT * 11);
            assert!(!client.is_finished());
            drop(disk);
            writer.join().unwrap().unwrap();
        });
        assert_eq!(client.join().unwrap(), Ok(done()));
    }

    #[test]
    fn a_repeated_or_foreign_number_writes_nothing() {
        let r = rig(|_, _| {});
        let (id, key) = r.allowed();
        let client = send(r.port(), id, &key, order());
        let (n, ..) = r.asked();
        assert!(apply(&r.phone, n + 1).is_err());
        assert!(r.phone.change_refuse(n + 1, "changed", None).is_err());
        assert_eq!(r.applied(), 0);
        apply(&r.phone, n).unwrap();
        assert!(apply(&r.phone, n).is_err());
        assert!(r.phone.change_refuse(n, "changed", None).is_err());
        assert_eq!(client.join().unwrap(), Ok(done()));
        assert!(apply(&r.phone, n).is_err());
        assert_eq!(r.applied(), 1);
    }

    #[test]
    fn two_commands_go_one_after_another() {
        let r = rig(|cfg, _| cfg.change = WAIT);
        let (id, key) = r.allowed();
        let first = send(r.port(), id, &key, order());
        let (n, one, _) = r.asked();
        let second = send(r.port(), id, &key, order());
        r.wait_for("друге зʼєднання", || {
            lock(&r.phone.state).connections.len() == 2
        });
        assert!(r.asked.recv_timeout(SHORT).is_err(), "друга чекає");
        apply(&r.phone, n).unwrap();
        let (m, two, _) = r.asked();
        assert!(m != n && one != two);
        apply(&r.phone, m).unwrap();
        assert_eq!(first.join().unwrap(), Ok(done()));
        assert_eq!(second.join().unwrap(), Ok(done()));
    }

    #[test]
    fn a_refusal_of_the_window_reaches_the_phone() {
        let r = rig(|_, _| {});
        let (id, key) = r.allowed();
        let long = "x".repeat(201);
        for (code, why, want) in [
            ("changed", None, Refusal::Changed),
            ("number_taken", Some("8"), Refusal::NumberTaken("8".into())),
            ("invalid", Some(long.as_str()), Refusal::NotReady),
        ] {
            let client = send(r.port(), id, &key, order());
            let (n, ..) = r.asked();
            r.phone.change_refuse(n, code, why).unwrap();
            assert!(apply(&r.phone, n).is_err());
            assert_eq!(client.join().unwrap(), Ok(Outcome::Refused(want)));
        }
        assert_eq!(r.applied(), 0);
    }

    // Інакше рахунок записано, а телефон отримав помилку.
    #[test]
    fn a_document_too_large_for_the_wire_is_refused_before_the_write() {
        let r = rig(|_, _| {});
        let (id, key) = r.allowed();
        let client = send(r.port(), id, &key, order());
        let (n, ..) = r.asked();
        let doc = Zeroizing::new(vec![b'x'; phone_core::MAX_DOC + 1]);
        assert!(r
            .phone
            .change_apply(n, DAY, one_key(), json!({}), Some(doc))
            .is_err());
        assert_eq!(
            client.join().unwrap(),
            Ok(Outcome::Refused(Refusal::NotSaved))
        );
        assert!(!r.app.writing.load(SeqCst));
    }

    #[test]
    fn a_failed_write_is_an_error_for_the_window_and_not_saved_for_the_phone() {
        let r = rig(|_, _| {});
        let (id, key) = r.allowed();
        r.app.disk_fails.store(true, SeqCst);
        let client = send(r.port(), id, &key, order());
        let (n, ..) = r.asked();
        assert!(apply(&r.phone, n).is_err());
        assert_eq!(
            client.join().unwrap(),
            Ok(Outcome::Refused(Refusal::NotSaved))
        );
    }

    // Строк команди тут довший за все, чого чекає тест: звільнити зʼєднання
    // може лише переривання.
    #[test]
    fn stopping_and_losing_the_listener_wake_the_waiting_command() {
        let stops: [fn(&Rig); 3] = [
            |r| r.phone.stop(),
            |r| {
                r.net.set(Err(Why::Off));
                r.phone.retry().unwrap();
            },
            |r| r.phone.turn_off().unwrap(),
        ];
        for stop in stops {
            let r = rig(|cfg, _| cfg.change = WAIT * 60);
            let (id, key) = r.allowed();
            let client = send(r.port(), id, &key, order());
            let (n, ..) = r.asked();
            stop(&r);
            r.wait_for("зʼєднання звільнено", || {
                lock(&r.phone.state).connections.is_empty()
            });
            assert!(apply(&r.phone, n).is_err());
            let _ = client.join().unwrap();
        }
    }

    #[test]
    fn allowing_changes_needs_the_app_code_and_a_phone_forbidding_does_not() {
        let r = rig(|_, _| {});
        r.on();
        assert!(r.phone.set_change(true, None).is_err(), "телефона немає");
        r.paired();
        *lock(&r.app.record) = json!({"pinHash": HASH, "pinSalt": "a1b2c3d4e5f60718"});
        assert!(r.phone.set_change(true, None).is_err());
        assert!(r.phone.set_change(true, Some("0000")).is_err());
        assert!(!r.phone.status().change);
        while r.news.recv_timeout(SHORT).is_ok() {}
        r.phone.set_change(true, Some("4821")).unwrap();
        assert!(r.phone.status().change);
        assert!(r.news.recv_timeout(WAIT).is_ok(), "подія phone");
        r.phone.set_change(false, None).unwrap();
        assert!(!r.phone.status().change);
    }

    #[test]
    fn a_permission_that_cannot_be_saved() {
        let r = rig(|_, _| {});
        r.on();
        r.paired();
        r.vault.deny_save.store(true, SeqCst);
        assert!(r.phone.set_change(true, None).is_err());
        assert!(!r.phone.status().change);
        r.vault.deny_save.store(false, SeqCst);
        r.phone.set_change(true, None).unwrap();
        r.vault.deny_save.store(true, SeqCst);
        assert!(r.phone.set_change(false, None).is_err());
        let status = r.phone.status();
        assert_eq!((status.change, status.unsaved), (false, true));
        r.vault.deny_save.store(false, SeqCst);
        r.phone.retry().unwrap();
        assert!(!r.phone.status().unsaved);
        let again = Keys::open(Box::new(r.vault.clone()));
        assert_eq!(again.allow(), Ok(Allow::default()));
    }

    #[test]
    fn a_stored_permission_is_shown_and_an_unread_keychain_is_left_alone() {
        let vault = Arc::<Vault>::default();
        let keys = Keys::open(Box::new(vault.clone()));
        keys.pair(&[1; 16], &Secret::from_bytes([2; 32])).unwrap();
        keys.set_change(true).unwrap();
        let r = rig_with(vault.clone(), |_, _| {});
        r.until(|s| s.change);

        vault.deny_load.store(true, SeqCst);
        let r = rig_with(vault, |_, _| {});
        r.until(|s| s.why.is_some());
        let loads = r.vault.loads.load(SeqCst);
        assert!(r.phone.set_change(false, None).is_err());
        assert_eq!(r.vault.loads.load(SeqCst), loads);
    }

    // ---- питання «Порадникові» ----------------------------------------

    fn question(text: &str) -> Question {
        Question {
            id: random_id().unwrap(),
            chat: None,
            text: text.into(),
            model: None,
            effort: None,
        }
    }

    fn said(text: &str, end: Option<End>) -> Said {
        Said {
            chat: Some("adv1".into()),
            text: Zeroizing::new(text.into()),
            looks: None,
            end,
        }
    }

    /// Телефон, що питає: показане приходить каналом, кінець — із потоку.
    struct Asking {
        shown: mpsc::Receiver<String>,
        end: thread::JoinHandle<Result<Told, Error>>,
    }

    impl Asking {
        fn sees(&self, text: &str) {
            assert_eq!(self.shown.recv_timeout(WAIT).unwrap(), text);
        }
        fn end(self) -> Result<Told, Error> {
            self.end.join().unwrap()
        }
    }

    impl Rig {
        fn asker(&self) -> (Id, Secret) {
            self.on();
            let phone = self.paired();
            self.phone.set_ask(true, None).unwrap();
            phone
        }

        fn put(&self, (id, key): &(Id, Secret), question: &Question, again: bool) -> Asking {
            let (port, id, key, question) = (self.port(), *id, key.clone(), question.clone());
            let (show, shown) = mpsc::channel();
            let end = thread::spawn(move || {
                let mut conn = connect(port);
                let each = |s: phone_core::Shown<'_>| drop(show.send(s.text.to_string()));
                if again {
                    follow(&mut conn, &id, &key, &question.id, each)
                } else {
                    put(&mut conn, &id, &key, &question, each)
                }
            });
            Asking { shown, end }
        }

        /// Питання, яке вікно вже почало відповідати.
        fn answering(&self, phone: &(Id, Secret), question: &Question) -> (Asking, u64) {
            let asking = self.put(phone, question, false);
            let (n, ..) = self.questions.recv_timeout(WAIT).unwrap();
            self.phone.ask_said(n, said("Перше 44", None)).unwrap();
            // Цифри ще можуть вирости в номер картки, тому поки що без них.
            asking.sees("Перше");
            (asking, n)
        }

        fn stops(&self) -> Vec<Option<String>> {
            lock(&self.app.stops).clone()
        }
    }

    #[test]
    fn a_question_reaches_the_window_and_the_answer_comes_in_parts() {
        let r = rig(|_, _| {});
        let phone = r.asker();
        assert!(r.phone.status().ask && !r.phone.status().change);
        let q = question("Як справи?");
        let asking = r.put(&phone, &q, false);
        let (n, id, got) = r.questions.recv_timeout(WAIT).unwrap();
        assert_eq!(id, hex::encode(q.id));
        assert!(got == q);
        r.phone.ask_said(n, said("", None)).unwrap();
        r.phone
            .ask_said(n, said("Добре живемо. Далі", None))
            .unwrap();
        let pulls = r.app.pulls.load(SeqCst);
        r.phone
            .ask_said(n, said("Добре живемо. Далі буде", Some(End::Done)))
            .unwrap();
        assert!(asking.end() == Ok(Told::End(End::Done)));
        assert!(r.phone.ask_said(n, said("пізно", None)).is_err());
        // Розмови телефон бере зі знімка, порахованого вже після відповіді.
        let Reply::Snapshot { data, .. } = ask(r.port(), &phone.0, &phone.1).unwrap() else {
            panic!("мав бути знімок")
        };
        assert!(phone_core::read(&data).unwrap().can_ask);
        assert_eq!(r.app.pulls.load(SeqCst), pulls + 1);
        assert_eq!(r.stops(), []);
    }

    #[test]
    fn without_the_permission_the_window_hears_no_question() {
        let r = rig(|_, _| {});
        let phone = r.allowed();
        assert!(!r.phone.status().ask, "дозвіл на зміни — інший дозвіл");
        let q = question("Як справи?");
        assert!(r.put(&phone, &q, false).end() == Ok(Told::Off));
        assert!(r.put(&phone, &q, true).end() == Ok(Told::Off));
        assert!(r.questions.try_recv().is_err());
    }

    #[test]
    fn a_phone_that_lost_the_network_comes_back_for_the_same_answer() {
        let r = rig(|_, _| {});
        let phone = r.asker();
        let q = question("Як справи?");
        let (first, n) = r.answering(&phone, &q);
        // Мережа зникла й повернулася: слухач новий, відповідь та сама.
        r.phone.lost(None);
        assert!(!matches!(first.end(), Ok(Told::End(_))));
        r.phone.retry().unwrap();
        r.until(|s| s.listening);
        assert_eq!(r.stops(), [], "«Порадника» не зупиняли");
        let again = r.put(&phone, &q, true);
        again.sees("Перше");
        // І те саме питання вдруге вікну не передається.
        let twice = r.put(&phone, &q, false);
        twice.sees("Перше");
        r.phone
            .ask_said(n, said("Перше. Друге.", Some(End::Done)))
            .unwrap();
        assert!(again.end() == Ok(Told::End(End::Done)));
        assert!(twice.end() == Ok(Told::End(End::Done)));
        assert!(r.questions.try_recv().is_err());
    }

    #[test]
    fn forbidding_disconnecting_and_turning_off_stop_the_answer() {
        type Act = fn(&Phone) -> Result<(), String>;
        let acts: [(Act, Option<Told>); 3] = [
            (|p| p.set_ask(false, None), Some(Told::Off)),
            (Phone::revoke, Some(Told::Revoked)),
            (Phone::turn_off, None),
        ];
        for (i, (act, told)) in acts.into_iter().enumerate() {
            let r = rig(|_, _| {});
            let phone = r.asker();
            let (asking, n) = r.answering(&phone, &question("Як справи?"));
            act(&r.phone).unwrap();
            assert!(r.stops().contains(&None), "{i}");
            assert!(r
                .phone
                .ask_said(n, said("Перше. Друге. Третє", None))
                .is_err());
            assert!(asking.shown.recv_timeout(SHORT).is_err(), "{i}");
            match (asking.end(), told) {
                (Ok(got), Some(want)) => assert!(got == want, "{i}"),
                (got, None) => assert!(got.is_err() || got == Ok(Told::Off), "{i}"),
                _ => panic!("{i}"),
            }
        }
    }

    // Вікно мовчить, і телефон дістав би останній знімок — складений ще з розмовами.
    #[test]
    fn forbidding_while_a_snapshot_is_awaited_keeps_the_talks_on_mac() {
        let r = rig(|cfg, _| cfg.snapshot = Duration::from_secs(1));
        let (id, key) = r.asker();
        assert!(matches!(
            ask(r.port(), &id, &key),
            Ok(Reply::Snapshot { .. })
        ));
        r.app.mute.store(true, SeqCst);
        let pulls = r.app.pulls.load(SeqCst);
        let (port, phone) = (r.port(), key.clone());
        let waiting = thread::spawn(move || ask(port, &id, &phone));
        r.wait_for("телефон чекає", || {
            r.app.pulls.load(SeqCst) > pulls
        });
        r.phone.set_ask(false, None).unwrap();
        assert!(matches!(waiting.join().unwrap(), Ok(Reply::NotReady)));
    }

    #[test]
    fn forbidding_changes_leaves_the_answer_alone() {
        let r = rig(|_, _| {});
        let phone = r.asker();
        r.phone.set_change(true, None).unwrap();
        let (asking, n) = r.answering(&phone, &question("Як справи?"));
        r.phone.set_change(false, None).unwrap();
        assert!(r.phone.status().ask);
        r.phone
            .ask_said(n, said("Кінець", Some(End::Done)))
            .unwrap();
        assert!(asking.end() == Ok(Told::End(End::Done)));
        assert_eq!(r.stops(), []);
    }

    #[test]
    fn a_new_phone_gets_neither_the_permission_nor_the_answer() {
        let r = rig(|_, _| {});
        let old = r.asker();
        let q = question("Як справи?");
        let (asking, _) = r.answering(&old, &q);
        let new = r.paired();
        assert!(asking.end() == Ok(Told::Revoked));
        assert!(!r.phone.status().ask);
        assert_eq!(r.stops(), [None]);
        r.phone.set_ask(true, None).unwrap();
        assert!(r.put(&new, &q, true).end() == Ok(Told::Missing));
    }

    #[test]
    fn stopping_reaches_the_window_only_for_an_answer_in_progress() {
        let r = rig(|_, _| {});
        let phone = r.asker();
        let q = question("Як справи?");
        let stop = |id: &Id| stop_ask(&mut r.connect(), &phone.0, &phone.1, id);
        assert!(stop(&q.id) == Ok(Told::Missing));
        let (asking, n) = r.answering(&phone, &q);
        assert!(stop(&q.id) == Ok(Told::End(End::Stopped)));
        assert_eq!(r.stops(), [Some(hex::encode(q.id))]);
        r.phone
            .ask_said(n, said("Перше. Друге", Some(End::Stopped)))
            .unwrap();
        assert!(asking.end() == Ok(Told::End(End::Stopped)));
        assert!(stop(&q.id) == Ok(Told::End(End::Stopped)));
        assert_eq!(r.stops().len(), 1, "зупиняти вже нема чого");
    }

    #[test]
    fn a_silent_or_reloaded_window_does_not_keep_the_phone_waiting() {
        let r = rig(|cfg, _| cfg.ask = SHORT);
        let phone = r.asker();
        let q = question("Як справи?");
        assert!(r.put(&phone, &q, false).end() == Ok(Told::Silent));
        let (first, ..) = r.questions.recv_timeout(WAIT).unwrap();
        // Та сама спроба ще раз: вікно дістає її під новим номером.
        let (asking, second) = r.answering(&phone, &q);
        assert!(second > first);
        r.phone.window_loaded();
        assert!(asking.end() == Ok(Told::Missing));
    }

    #[test]
    fn allowing_questions_needs_the_app_code_and_a_phone() {
        let r = rig(|_, _| {});
        r.on();
        assert!(r.phone.set_ask(true, None).is_err(), "телефона немає");
        r.paired();
        *lock(&r.app.record) = json!({"pinHash": HASH, "pinSalt": "a1b2c3d4e5f60718"});
        assert!(r.phone.set_ask(true, None).is_err());
        assert!(r.phone.set_ask(true, Some("0000")).is_err());
        assert!(!r.phone.status().ask);
        r.phone.set_ask(true, Some("4821")).unwrap();
        r.vault.deny_save.store(true, SeqCst);
        let why = r.phone.set_ask(false, None).unwrap_err();
        assert!(why.starts_with("Питання вимкнено"), "{why}");
        let status = r.phone.status();
        assert_eq!((status.ask, status.unsaved), (false, true));
    }

    #[test]
    fn stopping_closes_the_port() {
        let r = rig(|_, _| {});
        r.on();
        let port = r.port();
        r.phone.stop();
        assert!(refuses(port));
    }
}
