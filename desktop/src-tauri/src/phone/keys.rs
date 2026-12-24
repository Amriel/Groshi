//! Запис телефона в Keychain: чи увімкнено доступ, чинний телефон і відкликані.

use std::fmt::{self, Write};
use std::sync::{Mutex, PoisonError};

use phone_core::{Allow, Device, Id, Secret};
use serde::Deserialize;
use zeroize::Zeroizing;

/// Версії запису: незнайому не читаємо й не переписуємо. Друга — лише з
/// дозволом на зміни, третя — з дозволом питати «Порадника»: стара апка після
/// відкату не ввімкнеться, а не загубить дозвіл мовчки.
const VERSION: u64 = 1;
const VERSION_CHANGE: u64 = 2;
const VERSION_ASK: u64 = 3;
/// Відкликаний памʼятається стільки, щоб телефон устиг дізнатися про відʼєднання.
const REVOKED_FOR: i64 = 30 * 86_400;

pub trait KeyStore: Send + Sync {
    /// `None` — запису немає.
    fn load(&self) -> Result<Option<Zeroizing<String>>, String>;
    fn save(&self, text: &str) -> Result<(), String>;
}

/// Справжнє сховище: один запис поряд із токеном банку.
pub struct Keychain;

impl KeyStore for Keychain {
    fn load(&self) -> Result<Option<Zeroizing<String>>, String> {
        loaded(crate::broker_entry("phone")?.get_password())
    }
    fn save(&self, text: &str) -> Result<(), String> {
        crate::broker_entry("phone")?
            .set_password(text)
            .map_err(|_| "Не вдалося зберегти запис телефона в Keychain".to_string())
    }
}

// Розрізняємо за типом помилки: «Заборонити» в запиті macOS не має виглядати
// як «запису немає», інакше наступний запис затер би ключі.
fn loaded(got: Result<String, keyring::Error>) -> Result<Option<Zeroizing<String>>, String> {
    match got {
        Ok(text) => Ok(Some(Zeroizing::new(text))),
        Err(keyring::Error::NoEntry) => Ok(None),
        // Саму помилку не передаємо: деякі її види несуть вміст запису.
        Err(_) => Err("Не вдалося прочитати ключ телефона з Keychain".to_string()),
    }
}

// Без `Debug` на жодному з цих типів: ключ не має потрапити в журнал.
#[derive(Clone)]
struct Entry {
    id: Id,
    key: Secret,
    /// Для чинного — коли підключено, для відкликаного — коли відкликано.
    at: i64,
}

#[derive(Clone, Default)]
struct Record {
    on: bool,
    /// Що дозволено чинному телефонові.
    allow: Allow,
    active: Option<Entry>,
    revoked: Vec<Entry>,
}

impl Record {
    fn prune(&mut self, now: i64) {
        // saturating_sub: переведений назад годинник не переповнює віднімання.
        self.revoked
            .retain(|e| now.saturating_sub(e.at) <= REVOKED_FOR);
    }

    fn revoke(&mut self, now: i64) -> bool {
        let old = self.active.take();
        let had = old.is_some();
        // Дозволи дані телефонові, а не апці: новий починає без них.
        self.allow = Allow::default();
        self.revoked.extend(old.map(|e| Entry { at: now, ..e }));
        had
    }
}

/// Лише щоб назвати незнайому версію незнайомою, а не пошкодженим записом.
#[derive(Deserialize)]
struct Version {
    v: u64,
}

// `&str` посилаються на сам текст запису, тож копій ключів розбір не робить.
// Незнайоме поле — помилка: перезапис мовчки його загубив би.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire<'a> {
    #[serde(rename = "v")]
    _v: u64,
    on: bool,
    change: Option<bool>,
    ask: Option<bool>,
    #[serde(borrow)]
    active: Option<WireEntry<'a>>,
    #[serde(borrow)]
    revoked: Vec<WireEntry<'a>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireEntry<'a> {
    id: &'a str,
    key: &'a str,
    at: i64,
}

fn entry(wire: &WireEntry<'_>) -> Option<Entry> {
    let mut id = Id::default();
    let mut key = Zeroizing::new([0; 32]);
    hex::decode_to_slice(wire.id, &mut id).ok()?;
    hex::decode_to_slice(wire.key, key.as_mut_slice()).ok()?;
    Some(Entry {
        id,
        key: Secret::from_bytes(*key),
        at: wire.at,
    })
}

// Сам по собі такий запис не виправиться, тому кажемо, що з ним зробити.
fn broken(what: &str) -> String {
    let service = crate::KEYRING_SERVICE.get().copied().unwrap_or("Groshi");
    format!(
        "Запис телефона в Keychain {what}. Видаліть запис «phone» сервісу «{service}» \
         у «Звʼязці ключів» і підключіть телефон знову"
    )
}

// Текст помилки serde цитує значення, тому назовні — лише сталі фрази.
fn decode(text: &str) -> Result<Record, String> {
    let damaged = || broken("пошкоджений");
    let version: Version = serde_json::from_str(text).map_err(|_| damaged())?;
    if ![VERSION, VERSION_CHANGE, VERSION_ASK].contains(&version.v) {
        return Err(broken("незнайомої версії"));
    }
    let wire: Wire = serde_json::from_str(text).map_err(|_| damaged())?;
    if wire.change.is_some() != (version.v >= VERSION_CHANGE)
        || wire.ask.is_some() != (version.v == VERSION_ASK)
    {
        return Err(damaged());
    }
    let active = match &wire.active {
        Some(w) => Some(entry(w).ok_or_else(damaged)?),
        None => None,
    };
    let revoked = wire
        .revoked
        .iter()
        .map(entry)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(damaged)?;
    Ok(Record {
        on: wire.on,
        allow: Allow {
            change: wire.change.unwrap_or(false),
            ask: wire.ask.unwrap_or(false),
        },
        active,
        revoked,
    })
}

/// Із запасом на кожен запис: найдовший займає менш як 160 байтів.
fn capacity(record: &Record) -> usize {
    96 + (record.revoked.len() + 1) * 160
}

// JSON складаємо самі, у заздалегідь виділений буфер: серіалізатор лишив би
// незатерті копії ключів. Тут лише hex і числа, екранувати нема чого.
fn encode(record: &Record) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(capacity(record)));
    let version = match record.allow {
        Allow { ask: true, .. } => VERSION_ASK,
        Allow { change: true, .. } => VERSION_CHANGE,
        _ => VERSION,
    };
    let _ = write!(out, "{{\"v\":{version},\"on\":{}", record.on);
    if version >= VERSION_CHANGE {
        let _ = write!(out, ",\"change\":{}", record.allow.change);
    }
    if version >= VERSION_ASK {
        out.push_str(",\"ask\":true");
    }
    out.push_str(",\"active\":");
    match &record.active {
        Some(e) => encode_entry(&mut out, e),
        None => out.push_str("null"),
    }
    out.push_str(",\"revoked\":[");
    for (i, e) in record.revoked.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        encode_entry(&mut out, e);
    }
    out.push_str("]}");
    out
}

// Запис у `String` не буває невдалим, тож результат `write!` нічого не каже.
fn encode_entry(out: &mut String, e: &Entry) {
    out.push_str("{\"id\":\"");
    for b in e.id {
        let _ = write!(out, "{b:02x}");
    }
    out.push_str("\",\"key\":\"");
    for b in e.key.expose() {
        let _ = write!(out, "{b:02x}");
    }
    let _ = write!(out, "\",\"at\":{}}}", e.at);
}

#[derive(Default)]
struct State {
    /// `None` — ще не прочитано або прочитати не вдалося. Поки так, записувати
    /// нема звідки, і тому чужий чи пошкоджений запис не затирається.
    record: Option<Record>,
    /// Відкликання чи вимкнення діє в памʼяті, але в Keychain ще не лягло.
    unsaved: bool,
    /// Вимкнули, доки запис не читався: застосувати, щойно прочитається, інакше
    /// старе «увімкнено» повернуло б доступ.
    off_pending: bool,
}

type Clock = Box<dyn Fn() -> i64 + Send + Sync>;

pub struct Keys {
    store: Box<dyn KeyStore>,
    clock: Clock,
    state: Mutex<State>,
}

impl fmt::Debug for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Keys")
    }
}

impl Keys {
    /// Нічого не читає: запит macOS про Keychain не має зʼявлятися, доки
    /// телефоном не користуються.
    pub fn open(store: Box<dyn KeyStore>) -> Self {
        Keys {
            store,
            clock: Box::new(crate::now),
            state: Mutex::default(),
        }
    }

    /// Виконує `f` над прочитаним записом. Замок тримається весь час, щоб два
    /// звернення не записали кожне свою половину змін.
    fn with<T>(&self, f: impl FnOnce(&mut Record, &mut bool, i64) -> T) -> Result<T, String> {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let state = &mut *guard;
        let record = match &mut state.record {
            Some(record) => record,
            empty => {
                let mut record = match self.store.load()? {
                    Some(text) => decode(&text)?,
                    None => Record::default(),
                };
                if std::mem::take(&mut state.off_pending) {
                    record.on = false;
                }
                empty.insert(record)
            }
        };
        let now = (self.clock)();
        record.prune(now);
        Ok(f(record, &mut state.unsaved, now))
    }

    /// Читання нічого не пише: воно буває з мережі, і чужий пристрій викликав би
    /// запити macOS про Keychain.
    fn read<T>(&self, f: impl FnOnce(&Record) -> T) -> Result<T, String> {
        self.with(|record, _, _| f(record))
    }

    fn write(&self, record: &Record, unsaved: &mut bool) -> Result<(), String> {
        self.store.save(&encode(record))?;
        *unsaved = false;
        Ok(())
    }

    /// Спершу запис, потім памʼять: те, чого не збережено, не починає діяти.
    fn replace(&self, record: &mut Record, unsaved: &mut bool, next: Record) -> Result<(), String> {
        self.write(&next, unsaved)?;
        *record = next;
        Ok(())
    }

    pub fn on(&self) -> Result<bool, String> {
        self.read(|r| r.on)
    }

    pub fn unsaved(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .unsaved
    }

    /// Дописує те, що раніше не вдалося зберегти. Лише з дії людини.
    pub fn save_unsaved(&self) -> Result<(), String> {
        self.with(|record, unsaved, _| {
            if *unsaved {
                self.write(record, unsaved)
            } else {
                Ok(())
            }
        })?
    }

    /// Вимкнення без читання Keychain: запамʼятати до вдалого читання.
    pub fn off_later(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        match &mut state.record {
            Some(record) => record.on = false,
            None => state.off_pending = true,
        }
        state.unsaved = true;
    }

    /// Вимкнення діє одразу, навіть якщо запис не вдався; увімкнення — лише
    /// після вдалого запису.
    pub fn set_on(&self, on: bool) -> Result<(), String> {
        let done = self.with(|record, unsaved, _| {
            if on {
                let mut next = record.clone();
                next.on = true;
                self.replace(record, unsaved, next)
            } else {
                record.on = false;
                *unsaved = true;
                self.write(record, unsaved)
            }
        });
        // Не прочиталося — вимкнення все одно має пережити наступне читання.
        if done.is_err() && !on {
            self.off_later();
        }
        done?
    }

    /// Дозволено лише разом із чинним телефоном.
    pub fn allow(&self) -> Result<Allow, String> {
        self.read(|r| match r.active {
            Some(_) => r.allow,
            None => Allow::default(),
        })
    }

    pub fn set_change(&self, on: bool) -> Result<(), String> {
        self.set(|allow| &mut allow.change, on)
    }

    pub fn set_ask(&self, on: bool) -> Result<(), String> {
        self.set(|allow| &mut allow.ask, on)
    }

    /// Як `set_on`: вмикання — лише після вдалого запису, вимкнення діє одразу.
    /// Відкладати вимкнення на потім нема потреби: доки запис не читається,
    /// доступу немає взагалі.
    fn set(&self, which: fn(&mut Allow) -> &mut bool, on: bool) -> Result<(), String> {
        self.with(|record, unsaved, _| {
            if !on {
                *which(&mut record.allow) = false;
                *unsaved = true;
                return self.write(record, unsaved);
            }
            if record.active.is_none() {
                return Err("Спершу підключіть телефон".to_string());
            }
            let mut next = record.clone();
            *which(&mut next.allow) = true;
            self.replace(record, unsaved, next)
        })?
    }

    pub fn device(&self, id: &Id) -> Option<Device> {
        self.read(|r| match &r.active {
            Some(e) if e.id == *id => Some(Device::Active(e.key.clone())),
            _ => r
                .revoked
                .iter()
                .find(|e| e.id == *id)
                .map(|e| Device::Revoked(e.key.clone())),
        })
        .ok()
        .flatten()
    }

    /// Робить телефон єдиним чинним; попередній переходить у відкликані.
    pub fn pair(&self, id: &Id, key: &Secret) -> Result<(), String> {
        self.with(|record, unsaved, now| {
            let mut next = record.clone();
            next.revoke(now);
            next.active = Some(Entry {
                id: *id,
                key: key.clone(),
                at: now,
            });
            self.replace(record, unsaved, next)
        })?
    }

    /// Відʼєднання діє одразу: невдалий запис не повертає телефонові доступ.
    pub fn revoke(&self) -> Result<(), String> {
        self.with(|record, unsaved, now| {
            if record.revoke(now) {
                *unsaved = true;
            }
            if *unsaved {
                self.write(record, unsaved)
            } else {
                Ok(())
            }
        })?
    }

    pub fn paired_at(&self) -> Option<i64> {
        self.read(|r| r.active.as_ref().map(|e| e.at))
            .ok()
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering::SeqCst};
    use std::sync::{Arc, Mutex};

    const NOW: i64 = 1_800_000_000;
    const DAY: i64 = 86_400;

    /// Підставне сховище: справжнього Keychain тести не торкаються.
    #[derive(Default)]
    struct Fake {
        text: Mutex<Option<String>>,
        loads: AtomicUsize,
        saves: AtomicUsize,
        deny_load: AtomicBool,
        deny_save: AtomicBool,
    }

    impl KeyStore for Arc<Fake> {
        fn load(&self) -> Result<Option<Zeroizing<String>>, String> {
            self.loads.fetch_add(1, SeqCst);
            if self.deny_load.load(SeqCst) {
                return Err("відмовлено".into());
            }
            Ok(self.text.lock().unwrap().clone().map(Zeroizing::new))
        }
        fn save(&self, text: &str) -> Result<(), String> {
            self.saves.fetch_add(1, SeqCst);
            if self.deny_save.load(SeqCst) {
                return Err("відмовлено".into());
            }
            *self.text.lock().unwrap() = Some(text.to_string());
            Ok(())
        }
    }

    impl Fake {
        fn saves(&self) -> usize {
            self.saves.load(SeqCst)
        }
        fn text(&self) -> String {
            self.text.lock().unwrap().clone().unwrap_or_default()
        }
    }

    fn keys(fake: &Arc<Fake>) -> (Keys, Arc<AtomicI64>) {
        let time = Arc::new(AtomicI64::new(NOW));
        let mut k = Keys::open(Box::new(fake.clone()));
        let t = time.clone();
        k.clock = Box::new(move || t.load(SeqCst));
        (k, time)
    }

    fn secret(byte: u8) -> Secret {
        Secret::from_bytes([byte; 32])
    }

    /// `(чинний, байт ключа)`.
    fn seen(k: &Keys, id: u8) -> Option<(bool, u8)> {
        k.device(&[id; 16]).map(|d| match d {
            Device::Active(s) => (true, s.expose()[0]),
            Device::Revoked(s) => (false, s.expose()[0]),
        })
    }

    #[test]
    fn opening_reads_nothing() {
        let fake = Arc::new(Fake::default());
        let _ = keys(&fake);
        assert_eq!(fake.loads.load(SeqCst), 0);
    }

    #[test]
    fn an_empty_store_means_off_and_unpaired() {
        let fake = Arc::new(Fake::default());
        let (k, _) = keys(&fake);
        assert_eq!(k.on(), Ok(false));
        assert_eq!(k.paired_at(), None);
        assert_eq!(seen(&k, 1), None);
        assert_eq!(fake.saves(), 0);
    }

    #[test]
    fn what_was_saved_is_read_back() {
        let fake = Arc::new(Fake::default());
        let (k, _) = keys(&fake);
        k.set_on(true).unwrap();
        k.pair(&[1; 16], &secret(0xab)).unwrap();
        k.pair(&[2; 16], &secret(0xcd)).unwrap();
        let (again, _) = keys(&fake);
        assert_eq!(again.on(), Ok(true));
        assert_eq!(again.paired_at(), Some(NOW));
        assert_eq!(seen(&again, 1), Some((false, 0xab)));
        assert_eq!(seen(&again, 2), Some((true, 0xcd)));
        assert_eq!(seen(&again, 3), None);
    }

    #[test]
    fn pairing_moves_the_previous_phone_to_revoked() {
        let fake = Arc::new(Fake::default());
        let (k, _) = keys(&fake);
        k.pair(&[1; 16], &secret(1)).unwrap();
        k.pair(&[2; 16], &secret(2)).unwrap();
        assert_eq!(seen(&k, 1), Some((false, 1)));
        assert_eq!(seen(&k, 2), Some((true, 2)));
    }

    #[test]
    fn a_failed_save_does_not_make_the_new_phone_active() {
        let fake = Arc::new(Fake::default());
        let (k, _) = keys(&fake);
        k.pair(&[1; 16], &secret(1)).unwrap();
        fake.deny_save.store(true, SeqCst);
        assert!(k.pair(&[2; 16], &secret(2)).is_err());
        assert_eq!(seen(&k, 1), Some((true, 1)));
        assert_eq!(seen(&k, 2), None);
        // Відмова запису нового не лишає боргу: читання не переписує Keychain.
        assert_eq!(fake.saves(), 2);
    }

    #[test]
    fn revoke_acts_in_memory_at_once_and_is_saved_later_if_the_save_fails() {
        let fake = Arc::new(Fake::default());
        let (k, _) = keys(&fake);
        k.pair(&[1; 16], &secret(1)).unwrap();
        fake.deny_save.store(true, SeqCst);
        assert!(k.revoke().is_err());
        assert_eq!(seen(&k, 1), Some((false, 1)));
        assert_eq!(k.paired_at(), None);
        assert!(
            k.revoke().is_err(),
            "незбережене відкликання не стає успіхом"
        );
        fake.deny_save.store(false, SeqCst);
        // Читання, зокрема з мережі, не викликає запит macOS про Keychain.
        let before = fake.saves();
        assert_eq!(seen(&k, 1), Some((false, 1)));
        assert_eq!((k.on(), k.paired_at()), (Ok(false), None));
        assert_eq!(fake.saves(), before, "читання не пише");
        assert_eq!(k.revoke(), Ok(()));
        assert_eq!(fake.saves(), before + 1);
        assert_eq!(seen(&keys(&fake).0, 1), Some((false, 1)));
        assert_eq!(k.revoke(), Ok(()));
        assert_eq!(fake.saves(), before + 1, "збережене вдруге не пишеться");
    }

    #[test]
    fn a_repeated_revoke_saves_what_the_first_one_could_not() {
        let fake = Arc::new(Fake::default());
        let (k, _) = keys(&fake);
        k.pair(&[1; 16], &secret(1)).unwrap();
        fake.deny_save.store(true, SeqCst);
        assert!(k.revoke().is_err());
        fake.deny_save.store(false, SeqCst);
        assert_eq!(k.revoke(), Ok(()));
        assert_eq!(seen(&keys(&fake).0, 1), Some((false, 1)));
    }

    #[test]
    fn turning_off_acts_at_once_but_turning_on_needs_a_save() {
        let fake = Arc::new(Fake::default());
        let (k, _) = keys(&fake);
        fake.deny_save.store(true, SeqCst);
        assert!(k.set_on(true).is_err());
        assert_eq!(k.on(), Ok(false));
        fake.deny_save.store(false, SeqCst);
        k.set_on(true).unwrap();
        fake.deny_save.store(true, SeqCst);
        assert!(k.set_on(false).is_err());
        assert_eq!(k.on(), Ok(false));
        fake.deny_save.store(false, SeqCst);
        assert_eq!(k.on(), Ok(false));
        assert_eq!(keys(&fake).0.on(), Ok(true), "читання не дописує");
        k.set_on(false).unwrap();
        assert_eq!(keys(&fake).0.on(), Ok(false));
    }

    #[test]
    fn a_revoked_phone_older_than_thirty_days_disappears() {
        let fake = Arc::new(Fake::default());
        let (k, time) = keys(&fake);
        k.pair(&[1; 16], &secret(1)).unwrap();
        k.revoke().unwrap();
        time.store(NOW + 30 * DAY, SeqCst);
        assert_eq!(seen(&k, 1), Some((false, 1)));
        time.store(NOW + 30 * DAY + 1, SeqCst);
        assert_eq!(
            seen(&k, 1),
            None,
            "зникає в памʼяті, навіть без нового читання"
        );
        k.set_on(true).unwrap();
        assert!(
            !fake.text().contains(&"01".repeat(32)),
            "і зі сховища при записі"
        );
    }

    #[test]
    fn a_clock_set_back_keeps_revoked_phones() {
        let fake = Arc::new(Fake::default());
        let (k, time) = keys(&fake);
        k.pair(&[1; 16], &secret(1)).unwrap();
        k.revoke().unwrap();
        for wrong in [0, i64::MIN] {
            time.store(wrong, SeqCst);
            assert_eq!(seen(&k, 1), Some((false, 1)));
        }
    }

    #[test]
    fn a_failed_load_is_an_error_and_nothing_is_ever_saved_over_it() {
        let fake = Arc::new(Fake::default());
        keys(&fake).0.pair(&[1; 16], &secret(1)).unwrap();
        let (stored, saves) = (fake.text(), fake.saves());
        fake.deny_load.store(true, SeqCst);
        let (k, _) = keys(&fake);
        assert!(k.on().is_err());
        assert_eq!(seen(&k, 1), None);
        assert_eq!(k.paired_at(), None);
        assert!(k.set_on(true).is_err());
        assert!(k.set_on(false).is_err());
        assert!(k.pair(&[2; 16], &secret(2)).is_err());
        assert!(k.revoke().is_err());
        assert_eq!((fake.saves(), fake.text()), (saves, stored));
        // Дозвіл дали — наступне звернення читає знову.
        fake.deny_load.store(false, SeqCst);
        assert_eq!(seen(&k, 1), Some((true, 1)));
    }

    #[test]
    fn a_damaged_record_is_an_error_not_an_empty_one() {
        let good = {
            let fake = Arc::new(Fake::default());
            keys(&fake).0.pair(&[1; 16], &secret(1)).unwrap();
            fake.text()
        };
        let damaged = [
            String::new(),
            "{}".to_string(),
            "не JSON".to_string(),
            good[..good.len() - 1].to_string(),
            good.replace("\"v\":1", "\"v\":2"),
            good.replace(&"01".repeat(32), &"01".repeat(31)),
            good.replace(&"01".repeat(32), &"zz".repeat(32)),
            good.replace("\"on\":false", "\"on\":false,\"extra\":1"),
        ];
        for text in damaged {
            assert_ne!(text, good);
            let fake = Arc::new(Fake::default());
            *fake.text.lock().unwrap() = Some(text.clone());
            let (k, _) = keys(&fake);
            let why = k.on().expect_err(&text);
            assert!(!why.contains(&"01".repeat(8)), "{why}");
            assert!(why.contains("«phone»"), "{why}");
            assert!(k.pair(&[2; 16], &secret(2)).is_err());
            assert!(k.revoke().is_err());
            assert_eq!((fake.saves(), fake.text()), (0, text));
        }
    }

    // Переростання буфера лишило б у памʼяті незатерту копію ключів.
    #[test]
    fn the_record_fits_the_reserved_buffer() {
        let entry = Entry {
            id: [255; 16],
            key: secret(255),
            at: i64::MIN,
        };
        for revoked in [0, 1, 50] {
            let record = Record {
                on: false,
                // Найдовший запис: обидва поля дозволів є.
                allow: Allow {
                    change: false,
                    ask: true,
                },
                active: Some(entry.clone()),
                revoked: vec![entry.clone(); revoked],
            };
            assert!(encode(&record).len() <= capacity(&record), "{revoked}");
        }
    }

    fn paired_keys(fake: &Arc<Fake>) -> Keys {
        let (k, _) = keys(fake);
        k.pair(&[1; 16], &secret(1)).unwrap();
        k
    }

    fn can_change(k: &Keys) -> Result<bool, String> {
        k.allow().map(|a| a.change)
    }

    #[test]
    fn asking_is_its_own_permission_and_an_older_app_does_not_read_past_it() {
        let fake = Arc::new(Fake::default());
        let k = paired_keys(&fake);
        let v1 = fake.text();
        let both = |change, ask| Ok(Allow { change, ask });
        for (change, ask, version) in [
            (false, true, 3),
            (true, true, 3),
            (true, false, 2),
            (false, false, 1),
        ] {
            k.set_change(change).unwrap();
            k.set_ask(ask).unwrap();
            assert_eq!(keys(&fake).0.allow(), both(change, ask));
            assert!(fake.text().starts_with(&format!("{{\"v\":{version},")));
        }
        assert_eq!(fake.text(), v1, "без дозволів запис такий самий, як був");

        k.set_change(true).unwrap();
        k.set_ask(true).unwrap();
        fake.deny_save.store(true, SeqCst);
        assert!(k.set_ask(false).is_err());
        assert_eq!((k.allow(), k.unsaved()), (both(true, false), true));
        fake.deny_save.store(false, SeqCst);
        k.set_ask(true).unwrap();
        k.pair(&[2; 16], &secret(2)).unwrap();
        assert_eq!(k.allow(), both(false, false), "новий телефон — без дозволів");
        k.set_ask(true).unwrap();
        k.revoke().unwrap();
        assert_eq!(k.allow(), both(false, false));
        assert!(k.set_ask(true).is_err(), "телефона немає");
    }

    // Без дозволу запис — ті самі байти, що писала апка без змін.
    #[test]
    fn the_record_is_v1_until_changes_are_allowed() {
        let fake = Arc::new(Fake::default());
        let k = paired_keys(&fake);
        let v1 = fake.text();
        assert_eq!(
            v1,
            format!(
                "{{\"v\":1,\"on\":false,\"active\":{{\"id\":\"{}\",\"key\":\"{}\",\"at\":{NOW}}},\"revoked\":[]}}",
                "01".repeat(16),
                "01".repeat(32)
            )
        );
        assert_eq!(can_change(&k), Ok(false));
        k.set_change(true).unwrap();
        assert_eq!(
            fake.text(),
            v1.replace("\"v\":1", "\"v\":2")
                .replace("\"on\":false", "\"on\":false,\"change\":true")
        );
        assert_eq!(can_change(&keys(&fake).0), Ok(true));
        k.set_change(false).unwrap();
        assert_eq!(fake.text(), v1);
        assert_eq!(can_change(&keys(&fake).0), Ok(false));
    }

    #[test]
    fn a_version_and_a_permission_that_disagree_are_damage() {
        let fake = Arc::new(Fake::default());
        let k = paired_keys(&fake);
        let v1 = fake.text();
        k.set_change(true).unwrap();
        let v2 = fake.text();
        k.set_ask(true).unwrap();
        let v3 = fake.text();
        for text in [
            v2.replace("\"v\":2", "\"v\":1"),
            v2.replace(",\"change\":true", ""),
            v1.replace("\"on\":false", "\"on\":false,\"change\":false"),
            v2.replace("\"v\":2", "\"v\":3"),
            v3.replace("\"v\":3", "\"v\":2"),
            v3.replace(",\"ask\":true", ""),
            v3.replace(",\"change\":true", ""),
            v3.replace("\"v\":3", "\"v\":4"),
        ] {
            let other = Arc::new(Fake::default());
            *other.text.lock().unwrap() = Some(text.clone());
            assert!(keys(&other).0.allow().is_err(), "{text}");
            assert_eq!(other.saves(), 0);
        }
    }

    #[test]
    fn allowing_changes_needs_a_phone_and_a_successful_save() {
        let fake = Arc::new(Fake::default());
        let (k, _) = keys(&fake);
        assert!(k.set_change(true).is_err());
        assert_eq!(fake.saves(), 0);
        k.pair(&[1; 16], &secret(1)).unwrap();
        fake.deny_save.store(true, SeqCst);
        assert!(k.set_change(true).is_err());
        assert_eq!((can_change(&k), k.unsaved()), (Ok(false), false));
    }

    #[test]
    fn forbidding_acts_at_once_and_is_saved_later_if_the_save_fails() {
        let fake = Arc::new(Fake::default());
        let k = paired_keys(&fake);
        k.set_change(true).unwrap();
        fake.deny_save.store(true, SeqCst);
        assert!(k.set_change(false).is_err());
        assert_eq!((can_change(&k), k.unsaved()), (Ok(false), true));
        assert_eq!(can_change(&keys(&fake).0), Ok(true), "ще не записано");
        fake.deny_save.store(false, SeqCst);
        k.save_unsaved().unwrap();
        assert_eq!(can_change(&keys(&fake).0), Ok(false));
    }

    #[test]
    fn a_new_phone_and_disconnecting_reset_the_permission_but_turning_off_does_not() {
        let fake = Arc::new(Fake::default());
        let k = paired_keys(&fake);
        k.set_change(true).unwrap();
        k.set_on(true).unwrap();
        k.set_on(false).unwrap();
        assert_eq!(can_change(&k), Ok(true));
        k.pair(&[2; 16], &secret(2)).unwrap();
        assert_eq!(can_change(&k), Ok(false));
        assert!(fake.text().starts_with("{\"v\":1,"));
        k.set_change(true).unwrap();
        k.revoke().unwrap();
        assert_eq!(can_change(&k), Ok(false));
        assert!(fake.text().starts_with("{\"v\":1,"));
    }

    #[test]
    fn an_unreadable_record_allows_nothing_and_is_not_overwritten() {
        let fake = Arc::new(Fake::default());
        paired_keys(&fake).set_change(true).unwrap();
        let (stored, saves) = (fake.text(), fake.saves());
        fake.deny_load.store(true, SeqCst);
        let (k, _) = keys(&fake);
        assert!(can_change(&k).is_err());
        assert!(k.set_change(false).is_err());
        assert!(k.set_change(true).is_err());
        assert_eq!((fake.saves(), fake.text()), (saves, stored));
    }

    #[test]
    fn debug_output_has_no_keys() {
        let fake = Arc::new(Fake::default());
        let (k, _) = keys(&fake);
        k.pair(&[1; 16], &secret(0xab)).unwrap();
        assert_eq!(format!("{k:?}"), "Keys");
    }

    // Типи помилок, а не тексти: «Заборонити» в macOS не має виглядати як «запису немає».
    #[test]
    fn only_a_missing_entry_means_there_is_no_record() {
        assert_eq!(
            loaded(Err(keyring::Error::NoEntry)).map(|v| v.is_none()),
            Ok(true)
        );
        assert_eq!(
            loaded(Ok("x".into())).map(|v| v.map(|v| v.to_string())),
            Ok(Some("x".into()))
        );
        for error in [
            keyring::Error::NoStorageAccess("denied".into()),
            keyring::Error::PlatformFailure("No matching entry".into()),
            keyring::Error::BadEncoding(vec![255]),
        ] {
            assert!(loaded(Err(error)).is_err());
        }
    }
}
