//! Консольні «Mac» і «телефон» для перевірки `phone-core` руками.
//!
//! ЛИШЕ ДЛЯ ПЕРЕВІРОК ЗІ ШТУЧНИМИ ДАНИМИ. Ключі тут лежать у звичайних
//! файлах (`mac.json`, `phone.json`, права 0600), бо Keychain потребує
//! підписаної апки. Справжні апки тримають ключі лише в Keychain.
//!
//! ```text
//! phone_cli serve  --addr IP:PORT --state DIR [--no-pair]
//! phone_cli pair   --qr "<текст із serve>" --state DIR
//! phone_cli fetch  --state DIR [--json]
//! phone_cli revoke --state DIR
//! phone_cli check  FILE
//! ```
//!
//! Ключі не друкуються. Виняток — QR: у ньому одноразовий секрет запрошення,
//! і показати його — його призначення. Повідомлення про помилки не повторюють
//! ні аргументів, ні вмісту файлів: там може бути секрет.

#[cfg(unix)]
fn main() -> std::process::ExitCode {
    match cli::run(std::env::args().skip(1).collect()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("помилка: {why}");
            std::process::ExitCode::FAILURE
        }
    }
}

// Права на файли ключів задаються по-юніксовому; на інших системах приклад
// не вдає, що захищає їх.
#[cfg(not(unix))]
fn main() {
    eprintln!("phone_cli працює лише на macOS і Linux");
}

#[cfg(unix)]
mod cli {
    use std::fs::{self, DirBuilder, OpenOptions};
    use std::io::{self, BufRead, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{self, Receiver};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use phone_core::{
        fetch, handle, pair, prepare, random_id, read, Allow, Device, Error, Host, Id, Invite,
        Prepared, Reply, Secret, Served, SnapshotFor, TcpConn, CODE_TRIES, INVITE_TTL, SNAP_V,
    };
    use qrcode::render::unicode::Dense1x2;
    use qrcode::QrCode;
    use serde::{de::DeserializeOwned, Deserialize, Serialize};

    const DEMO: &str = include_str!("../tests/demo.json");
    const MAC_STATE: &str = "mac.json";
    const PHONE_STATE: &str = "phone.json";
    const MAX_CONNECTIONS: usize = 4;
    const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
    /// Один строк на всі три спроби: див. `Host::next_code`.
    const CODE_TIME: Duration = Duration::from_secs(120);

    const USAGE: &str = "команди: serve --addr IP:PORT --state DIR [--no-pair] | \
         pair --qr TEXT --state DIR | fetch --state DIR [--json] | revoke --state DIR | \
         check FILE";

    // Без `Debug`: інакше ключ легко опинився б у виводі.
    #[derive(Serialize, Deserialize)]
    struct MacDevice {
        id: Id,
        key: [u8; 32],
        revoked: bool,
    }

    #[derive(Serialize, Deserialize, Default)]
    struct MacState {
        device: Option<MacDevice>,
        /// Замінені телефони: їхні ключі потрібні, щоб сказати «від'єднано».
        #[serde(default)]
        revoked: Vec<MacDevice>,
    }

    #[derive(Serialize, Deserialize)]
    struct PhoneState {
        addr: SocketAddr,
        id: Id,
        key: [u8; 32],
    }

    #[derive(Default)]
    struct Args {
        addr: Option<String>,
        state: Option<PathBuf>,
        qr: Option<String>,
        no_pair: bool,
        json: bool,
    }

    pub fn run(args: Vec<String>) -> Result<(), String> {
        let mut args = args.into_iter();
        let command = args.next().ok_or(USAGE)?;
        // До розбору прапорців: тут файл без прапорця, і стан не потрібен.
        if command == "check" {
            return match (args.next(), args.next()) {
                (Some(file), None) => check(Path::new(&file)),
                _ => Err(USAGE.into()),
            };
        }
        let mut a = Args::default();
        while let Some(flag) = args.next() {
            let mut value = || args.next().ok_or_else(|| USAGE.to_string());
            match flag.as_str() {
                "--addr" => a.addr = Some(value()?),
                "--state" => a.state = Some(value()?.into()),
                "--qr" => a.qr = Some(value()?),
                "--no-pair" => a.no_pair = true,
                "--json" => a.json = true,
                // Сам аргумент не повторюємо: це міг бути QR без `--qr`.
                _ => return Err(format!("невідомий аргумент; {USAGE}")),
            }
        }
        let dir = a.state.clone().ok_or("потрібен --state DIR")?;
        match command.as_str() {
            "serve" => serve(&a, &dir),
            "pair" => pair_phone(&a, &dir),
            "fetch" => fetch_snapshot(&dir, a.json),
            "revoke" => revoke(&dir),
            _ => Err(format!("невідома команда; {USAGE}")),
        }
    }

    /// Та сама перевірка, що й перед відправленням, для знімка, складеного поза
    /// прикладом. Ні вмісту файла, ні шляху не друкуємо.
    fn check(file: &Path) -> Result<(), String> {
        let text = fs::read_to_string(file)
            .map_err(|e| format!("не вдалося прочитати файл: {}", e.kind()))?;
        prepare(&text, unix_now(), Allow::default()).map_err(|e| e.to_string())?;
        println!("знімок прийнято");
        Ok(())
    }

    fn unix_now() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
    }

    // ---- стан на диску -----------------------------------------------------

    fn private_dir(dir: &Path) -> Result<(), String> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|e| format!("не вдалося створити теку стану: {}", e.kind()))?;
        let mode = fs::metadata(dir)
            .map_err(|e| format!("тека стану недоступна: {}", e.kind()))?
            .permissions()
            .mode();
        // Чужу теку не переналаштовуємо: у `--state .` це зачепило б більше,
        // ніж людина мала на увазі.
        if mode & 0o077 != 0 {
            return Err("тека стану відкрита іншим; потрібні права 0700".into());
        }
        Ok(())
    }

    /// `Ok(None)` — файла немає. Текст помилки розбору не виносимо: serde
    /// цитує значення, а тут ключі.
    fn load<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|_| "файл стану пошкоджений".to_string()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("не вдалося прочитати стан: {}", e.kind())),
        }
    }

    /// Тимчасовий файл і `rename`: читач бачить або старий стан, або новий.
    fn save(path: &Path, value: &impl Serialize) -> Result<(), String> {
        let bytes = serde_json::to_vec(value).map_err(|_| "не вдалося записати стан")?;
        let unique = random_id().map_err(|e| e.to_string())?;
        let tmp = path.with_extension(format!("{:032x}.tmp", u128::from_be_bytes(unique)));
        let written = OpenOptions::new()
            .write(true)
            // Лише новий файл: залишений зберіг би свої старі права.
            .create_new(true)
            // Права від створення: після `chmod` лишалося б вікно, коли ключ
            // читається іншими.
            .mode(0o600)
            .open(&tmp)
            .and_then(|mut f| {
                f.write_all(&bytes)?;
                f.sync_all()
            })
            .and_then(|()| fs::rename(&tmp, path));
        written.map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("не вдалося записати стан: {}", e.kind())
        })
    }

    // ---- «Mac» -------------------------------------------------------------

    struct CodeInput {
        lines: Receiver<String>,
        deadline: Option<Instant>,
    }

    struct Mac {
        state: PathBuf,
        snapshot: Prepared,
        /// Лише в пам'яті: перезапуск `serve` скасовує запрошення.
        invite: Option<(Invite, Instant)>,
        burned: AtomicBool,
        code: Mutex<CodeInput>,
    }

    impl Mac {
        fn live_invite(&self, id: &Id) -> Option<&Invite> {
            let (invite, made) = self.invite.as_ref()?;
            let live = invite.id == *id
                && made.elapsed() < INVITE_TTL
                && !self.burned.load(Ordering::SeqCst);
            live.then_some(invite)
        }
    }

    impl Mac {
        /// Чи це досі показане запрошення. Не `live_invite`: під час введення коду
        /// воно вже спалене й могло прострочитися.
        fn current_invite(&self, id: &Id) -> bool {
            self.invite.as_ref().is_some_and(|(i, _)| i.id == *id)
        }
    }

    impl Host for Mac {
        // Стан читається на кожне з'єднання, тож `revoke` з іншого процесу діє
        // без перезапуску.
        fn device(&self, id: &Id) -> Option<Device> {
            let state: MacState = match load(&self.state) {
                Ok(state) => state.unwrap_or_default(),
                Err(why) => {
                    eprintln!("{why}");
                    return None;
                }
            };
            let (device, revoked) = match state.device.filter(|d| d.id == *id) {
                Some(device) => {
                    let revoked = device.revoked;
                    (device, revoked)
                }
                None => (state.revoked.into_iter().find(|d| d.id == *id)?, true),
            };
            let key = Secret::from_bytes(device.key);
            Some(if revoked {
                Device::Revoked(key)
            } else {
                Device::Active(key)
            })
        }

        fn snapshot(&self, version: u16) -> SnapshotFor {
            if version == SNAP_V {
                SnapshotFor::Ready {
                    snapshot: self.snapshot.clone(),
                    // Демо складається на старті, мовчазного вебв'ю тут немає.
                    stale: false,
                }
            } else {
                SnapshotFor::Unsupported
            }
        }

        fn invite(&self, id: &Id) -> Option<Secret> {
            self.live_invite(id).map(|i| i.secret.clone())
        }

        fn burn_invite(&self, id: &Id) -> bool {
            self.live_invite(id).is_some() && !self.burned.swap(true, Ordering::SeqCst)
        }

        fn next_code(&self, invite: &Id, tries_left: u8) -> Option<String> {
            if !self.current_invite(invite) {
                return None;
            }
            let mut input = self.code.lock().ok()?;
            if tries_left == CODE_TRIES {
                // Набране до запиту не стосується цього підключення.
                while input.lines.try_recv().is_ok() {}
                input.deadline = Some(Instant::now() + CODE_TIME);
            }
            println!("Введіть 6 цифр із телефона (спроб: {tries_left}):");
            let left = input.deadline?.saturating_duration_since(Instant::now());
            input.lines.recv_timeout(left).ok()
        }

        fn save_device(&self, invite: &Id, id: &Id, key: &Secret) -> bool {
            if !self.current_invite(invite) {
                return false;
            }
            // Нечитаний стан не перезаписуємо: разом із ним пропав би перелік
            // відкликаних.
            let mut state: MacState = match load(&self.state) {
                Ok(state) => state.unwrap_or_default(),
                Err(why) => {
                    eprintln!("{why}");
                    return false;
                }
            };
            let new = MacDevice {
                id: *id,
                key: *key.expose(),
                revoked: false,
            };
            if let Some(mut old) = state.device.replace(new) {
                old.revoked = true;
                state.revoked.push(old);
            }
            save(&self.state, &state)
                .map_err(|why| eprintln!("{why}"))
                .is_ok()
        }
    }

    // Потоки — через `Builder`: `thread::spawn` панікує, коли потік не
    // створився, а в десктопі паніка вбиває всю апку.
    fn stdin_lines() -> Result<Receiver<String>, String> {
        let (send, receive) = mpsc::channel();
        thread::Builder::new()
            .spawn(move || {
                for line in io::stdin().lock().lines() {
                    let Ok(line) = line else { break };
                    if send.send(line).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| format!("не вдалося створити потік: {}", e.kind()))?;
        Ok(receive)
    }

    fn print_qr(text: &str) -> Result<(), String> {
        let code = QrCode::new(text.as_bytes()).map_err(|_| "не вдалося скласти QR")?;
        // Кольори навпаки: на темному терміналі намальований знак світлий, тож
        // малюємо світлі модулі (разом із полями), а темні лишаємо тлом.
        let picture = code
            .render::<Dense1x2>()
            .dark_color(Dense1x2::Light)
            .light_color(Dense1x2::Dark)
            .quiet_zone(true)
            .build();
        println!("{picture}\n\n{text}\n");
        Ok(())
    }

    fn serve(a: &Args, dir: &Path) -> Result<(), String> {
        let addr: SocketAddr = a
            .addr
            .as_deref()
            .ok_or("потрібен --addr IP:PORT")?
            .parse()
            .map_err(|_| "--addr має вигляд IP:PORT")?;
        // `to_canonical` ловить і `::ffff:0.0.0.0`.
        if addr.ip().to_canonical().is_unspecified() {
            return Err("0.0.0.0 і :: слухали б усю мережу; назвіть конкретну адресу".into());
        }
        if addr.port() == 0 {
            return Err("порт 0 вибрав би випадковий порт; назвіть конкретний".into());
        }
        private_dir(dir)?;
        let state = dir.join(MAC_STATE);
        let paired = load::<MacState>(&state)?.is_some_and(|s| s.device.is_some());
        if a.no_pair && !paired {
            return Err("--no-pair: пристрою ще немає, підключати нема кого".into());
        }

        let snapshot = prepare(DEMO, unix_now(), Allow::default()).map_err(|e| e.to_string())?;
        let listener = TcpListener::bind(addr)
            .map_err(|e| format!("не вдалося слухати адресу: {}", e.kind()))?;
        let invite = if a.no_pair {
            None
        } else {
            Some(Invite::new(addr).map_err(|e| e.to_string())?)
        };
        if let Some(invite) = &invite {
            print_qr(&invite.to_qr())?;
        }
        println!("Слухаю {addr}");
        let mac = Arc::new(Mac {
            state,
            snapshot,
            invite: invite.map(|i| (i, Instant::now())),
            burned: AtomicBool::new(false),
            code: Mutex::new(CodeInput {
                lines: stdin_lines()?,
                deadline: None,
            }),
        });

        let active = Arc::new(AtomicUsize::new(0));
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                // Без паузи вичерпані дескриптори крутили б цикл вхолосту.
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            // Зайве з'єднання закривається мовчки: чужому нема що пояснювати.
            let Some(slot) = Slot::take(&active) else {
                continue;
            };
            let mac = Arc::clone(&mac);
            let spawned = thread::Builder::new().spawn(move || {
                let _slot = slot;
                serve_one(stream, &mac);
            });
            // Без потоку з'єднання закривається, а слот звільняється разом із
            // відкинутим замиканням.
            if let Err(e) = spawned {
                eprintln!("не вдалося створити потік: {}", e.kind());
            }
        }
        Ok(())
    }

    struct Slot(Arc<AtomicUsize>);

    impl Slot {
        fn take(active: &Arc<AtomicUsize>) -> Option<Self> {
            let before = active.fetch_add(1, Ordering::SeqCst);
            // Зайвий слот звільняється тут же, коли `then_some` його відкидає.
            let slot = Slot(Arc::clone(active));
            (before < MAX_CONNECTIONS).then_some(slot)
        }
    }

    impl Drop for Slot {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn serve_one(stream: TcpStream, mac: &Mac) {
        // `handle` сам задає строки; цей діє лише до його першого рядка.
        let served = TcpConn::new(stream, CONNECT_TIMEOUT).and_then(|mut c| handle(&mut c, mac));
        match served {
            Ok(Served::Snapshot) => println!("віддано знімок"),
            Ok(Served::NotReady) => println!("знімок ще не готовий"),
            Ok(Served::Unsupported) => println!("телефон просить непідтримувану версію"),
            Ok(Served::Revoked) => println!("пристрій відкликано, повідомлено"),
            Ok(Served::Paired) => println!("телефон підключено"),
            Ok(Served::PairDenied) => println!("у підключенні відмовлено"),
            Ok(Served::Change) => println!("на команду зміни відповіли"),
            Ok(Served::Ask) => println!("про питання «Порадникові» відповіли"),
            Err(e) => println!("з'єднання відхилено: {e}"),
        }
    }

    fn revoke(dir: &Path) -> Result<(), String> {
        let path = dir.join(MAC_STATE);
        let mut state = load::<MacState>(&path)?.unwrap_or_default();
        let device = state.device.as_mut().ok_or("підключеного пристрою немає")?;
        device.revoked = true;
        save(&path, &state)?;
        println!("пристрій відкликано");
        Ok(())
    }

    // ---- «телефон» ---------------------------------------------------------

    fn connect(addr: SocketAddr) -> Result<TcpConn, String> {
        let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)
            .map_err(|e| format!("Mac недоступний: {}", e.kind()))?;
        TcpConn::new(stream, CONNECT_TIMEOUT).map_err(|e| e.to_string())
    }

    fn pair_phone(a: &Args, dir: &Path) -> Result<(), String> {
        let qr = a.qr.as_deref().ok_or("потрібен --qr \"текст\"")?;
        let invite = Invite::from_qr(qr).map_err(|_| "це не текст із QR «Грошей»")?;
        private_dir(dir)?;
        let path = dir.join(PHONE_STATE);
        let addr = invite.addr;
        let mut conn = connect(addr)?;
        let done = pair(
            &mut conn,
            invite,
            |code| println!("Код: {code}"),
            |id, key| {
                let state = PhoneState {
                    addr,
                    id: *id,
                    key: *key.expose(),
                };
                save(&path, &state)
                    .map_err(|why| eprintln!("{why}"))
                    .is_ok()
            },
        );
        match done {
            Ok(()) => {
                println!("підключено");
                Ok(())
            }
            Err(Error::Denied) => Err("Mac відмовив у підключенні".into()),
            Err(e) => Err(format!("підключення не вдалося: {e}")),
        }
    }

    fn fetch_snapshot(dir: &Path, json: bool) -> Result<(), String> {
        let path = dir.join(PHONE_STATE);
        let phone: PhoneState = load(&path)?.ok_or("ключа немає: спершу pair")?;
        let mut conn = connect(phone.addr)?;
        let key = Secret::from_bytes(phone.key);
        let reply = fetch(&mut conn, &phone.id, &key, SNAP_V).map_err(|e| e.to_string())?;
        match reply {
            Reply::Snapshot { data, stale } => {
                if stale {
                    // Із `--json` — у stderr, щоб не зіпсувати сам JSON.
                    if json {
                        eprintln!("знімок застарілий");
                    } else {
                        println!("знімок застарілий");
                    }
                }
                show(&data, json)
            }
            Reply::NotReady => Err("Mac ще не має знімка".into()),
            Reply::NeedUpdate => Err("онови апку".into()),
            Reply::Revoked => {
                fs::remove_file(&path)
                    .map_err(|e| format!("не вдалося стерти ключ: {}", e.kind()))?;
                println!("від'єднано");
                Ok(())
            }
        }
    }

    fn show(bytes: &[u8], json: bool) -> Result<(), String> {
        let snapshot = read(bytes).map_err(|e| e.to_string())?;
        if json {
            let text = std::str::from_utf8(bytes).map_err(|_| "знімок не в UTF-8")?;
            println!("{text}");
            return Ok(());
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_secs()).ok())
            .ok_or("годинник показує час до 1970 року")?;
        // Зі знаком: годинники двох пристроїв можуть розходитися.
        let age = now.saturating_sub(snapshot.made_at);
        println!("вік знімка: {} хв", age / 60);
        println!(
            "капітал: {:.0} {}",
            snapshot.capital.total / snapshot.base.k,
            snapshot.base.ccy
        );
        match snapshot.ops.first() {
            Some(op) => println!("перша операція: {}", op.title),
            None => println!("операцій немає"),
        }
        Ok(())
    }
}
