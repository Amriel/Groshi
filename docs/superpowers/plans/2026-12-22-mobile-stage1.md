# «Гроші» на iPhone, етап 1: шифрування, протокол і проба на телефоні

Статус: частково, 22.12.2026, гілка `phone`. Задачі 1–6 зроблено; job у CI ще не запускався (без push). Задача 7: проба пройдена в симуляторі й на iPhone, у домашньому Wi-Fi і з мобільного інтернету через Tailscale (гілка `phone-spike`). Лишилися: прибрати пробу з телефона (крок 5; вона ще потрібна задачі 7 етапу 2), план етапу 3 (крок 6)

> **Для виконавців:** кроки позначено `- [ ]`. Задачі 1–6 пише `impl-sonnet` за брифом
> (одна задача — один бриф), приймає й комітить main loop. Диф задач 2, 3 і 5
> (шифрування, ключі) main loop читає повністю до коміту.

**Мета:** бібліотека `phone-core`, якою Mac і iPhone безпечно обмінюються знімком, і
доведений на справжньому iPhone перелік того, що в захисті працює, а що треба замінити.

**Архітектура:** `phone-core` — окремий крейт без Tauri: кадри, сесія Noise, підключення,
типи знімка, маскування, шифрована копія. Сервер і клієнт в одному крейті, тому всі
атаки перевіряються звичайним `cargo test`. Проба — окрема апка на викид, що бере
`phone-core` і з'єднується з консольним сервером на Mac зі штучними даними.

**Технології:** Rust, `snow` 0.10.3, `chacha20poly1305` 0.11, `blake2` 0.11, `serde`;
для проби — UniFFI 0.33 і SwiftUI (iOS 26+). До 22.12.2026 тут були Tauri й Leptos;
причина заміни — у дизайні, «Чому екрани на SwiftUI, а не Tauri».

**Дизайн:** [2026-12-22-mobile-design.md](../specs/2026-12-22-mobile-design.md), кроки 1–2.
Кроки 3–10 отримають власні плани після проби й злиття `claude-writes` у `main`.

## Спільні обмеження

- Гілка `phone` від `claude-writes` у worktree `../worktrees/phone` (відносно `repo/`).
  Спільний чекаут `repo/` гілки не міняє. Пуш — лише на прохання власника: репозиторій публічний.
- `phone-core`: edition 2021, `rust-version = "1.88"`, без Tauri, без спільного workspace,
  власний `Cargo.lock` у Git. Усі команди — з `--locked`. У кожному брифі `cargo test` має
  строк 5 хвилин: завислий мережевий тест інакше тримав би виконавця годинами.
- `#![forbid(unsafe_code)]` і `#![deny(clippy::unwrap_used, clippy::expect_used,
  clippy::panic, clippy::indexing_slicing)]` у `src/`. Причина: десктоп збирається з
  `panic = "abort"`, тож паніка на чужому байті вбила б усю апку. У тестах дозволено.
- Схема рівно `Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`. Власних криптосхем не вигадуємо.
- Секрети не друкуються: `Debug` для `Secret` дає `Secret(…)`; помилки не містять даних.
- Дані лише штучні. IBAN і номери карток у тестах — з хибною контрольною сумою, інакше
  `privacy_check.py` зупинить коміт.
- Коментарі й документи українською, пояснюють «чому».

## Увага рецензента

Чого дизайн не каже, але на що користувач точно натрапить. Кожен рядок має тест.

1. VPN зник посеред завантаження: клієнт повертає помилку, а не половину знімка (задача 2).
2. Помилка в одній цифрі коду: можна виправитись, четвертої спроби немає (задача 3).
3. Порожня апка без банку, брокера й ФОП: знімок розбирається, невідоме — це «немає», а не 0 (задача 4).
4. Назва операції з емодзі, довгим числом або датою: маска не псує текст і не чіпає дату (задача 4).
5. Хтось у мережі сканує порт чи шле сміття: без паніки й без жодного байта у відповідь (задача 6).

## Файли

| Файл | За що відповідає |
|---|---|
| `phone-core/src/lib.rs` | `Error`, `Id`, `Secret`, сталі, реекспорт |
| `phone-core/src/wire.rs` | З'єднання зі строком, кадри |
| `phone-core/src/session.rs` | Noise, зашифрований канал, клієнтський `fetch` |
| `phone-core/src/pair.rs` | Запрошення (QR), 6 цифр, клієнтський `pair` |
| `phone-core/src/server.rs` | `Host` і `handle`: єдиний вхід на боці Mac |
| `phone-core/src/snapshot.rs`, `mask.rs` | Типи знімка, сувора перевірка, маскування |
| `phone-core/src/vault.rs` | Шифрована копія на диску телефона |
| `phone-core/examples/phone_cli.rs` | Консольні сервер і клієнт зі штучними даними |
| `phone-core/src/testkit.rs`, `session_tests.rs`, `pair_tests.rs` | Лише `#[cfg(test)]`: підставний `Host`, псування байтів, атаки |
| `phone-core/tests/*.rs`, `tests/demo.json` | Перевірки ззовні крейта й штучний знімок |

---

### Перед початком (main loop)

- [x] `git worktree add ../worktrees/phone -b phone claude-writes` з `repo/`. Теку `worktrees`
  MEGA не синхронізує.
- [x] Перенести туди з `repo/` цей план, дизайн і прототип: вони ще не в Git. Чуже
  `.claude/settings.local.json` не чіпати.
- [x] `python scripts/privacy_check.py --staged` → код 0. Коміт: `Дизайн і план апки для iPhone`.


### Задача 1: каркас, кадри, CI

**Файли:** створити `phone-core/{Cargo.toml,Cargo.lock,src/lib.rs,src/wire.rs,tests/wire.rs}`;
змінити `.gitignore` (додати `phone-core/target/`), `.github/workflows/build.yml`.

**Дає:**

```rust
pub enum Error { Io(std::io::ErrorKind), Closed, Protocol, Crypto, TooLarge, Unknown,
                 Version, Denied, BadSnapshot(String) }
pub type Id = [u8; 16];
pub struct Secret([u8; 32]);            // Clone, ZeroizeOnDrop
impl Secret { pub fn random() -> Result<Self, Error>;
              pub fn from_bytes(b: [u8; 32]) -> Self; pub fn expose(&self) -> &[u8; 32]; }
pub fn random_id() -> Result<Id, Error>;

pub const MAX_FRAME: usize = 65_535;
pub const MAX_SNAPSHOT: usize = 4 * 1024 * 1024;
pub const DEFAULT_PORT: u16 = 47613;    // сталий: правило Tailscale дозволяє один порт

pub trait Conn: Read + Write { fn limit(&mut self, total: Duration) -> Result<(), Error>; }
pub struct TcpConn { /* TcpStream + Instant */ }
impl TcpConn { pub fn new(s: TcpStream, total: Duration) -> Result<Self, Error>; }
pub fn read_frame(r: &mut impl Read) -> Result<Vec<u8>, Error>;
pub fn write_frame(w: &mut impl Write, body: &[u8]) -> Result<(), Error>;
```

Кадр: довжина `u16` big-endian і тіло 1…65535 байт. Перед кожним системним читанням чи
записом `TcpConn` ставить тайм-аут «скільки лишилося до строку»: тайм-аут на одне читання
не зупинив би того, хто шле по байту на секунду.

- [x] **Крок 1.** Тести в `tests/wire.rs` (пара через `TcpListener` на `127.0.0.1:0`):
  - `frame_roundtrip`: тіла 1 і 65535 байт приходять тими самими;
  - `frame_rejects_empty_and_oversize`: `write_frame` з 0 байт → `Protocol`, з 65536 →
    `TooLarge`; прочитаний заголовок `[0, 0]` → `Protocol`;
  - `cut_frame_is_closed`: заголовок 100, надіслано 40 байт, з'єднання закрито → `Closed`;
  - `slow_peer_hits_total_limit`: байт кожні 50 мс при строку 300 мс → `Io(TimedOut)` не
    пізніше ніж за 600 мс;
  - `secret_debug_hides_value`: `format!("{:?}", Secret::from_bytes([7; 32])) == "Secret(…)"`.
- [x] **Крок 2.** `cargo test --manifest-path phone-core/Cargo.toml` → не збирається: немає `wire`.
- [x] **Крок 3.** Реалізувати. Системний `WouldBlock` від тайм-ауту зводити до `TimedOut`:
  macOS повертає перше, Windows — друге.
- [x] **Крок 4.** Та сама команда → усі тести проходять;
  `cargo clippy --manifest-path phone-core/Cargo.toml --all-targets -- -D warnings` → 0 попереджень.
- [x] **Крок 5.** У `build.yml` додати job `phone-core` (`needs: checks`, `ubuntu-latest`, ті
  самі закріплені `checkout` і `rust-toolchain`, що в `native`, плюс `components: clippy`): `cargo test --locked` і
  `cargo clippy --locked --all-targets -- -D warnings` у `phone-core`.
- [x] **Крок 6.** Коміт: `phone-core: кадри зі строком і межами`.

### Задача 2: сесія та знімок

**Файли:** створити `src/session.rs`, `src/server.rs`, `src/testkit.rs`, `src/session_tests.rs`.

**Бере:** усе із задачі 1. **Дає:**

```rust
pub enum Device { Active(Secret), Revoked(Secret) }
#[derive(Clone)] pub struct Prepared(/* приватне: Arc<Vec<u8>> */);   // створює лише snapshot.rs
impl Prepared { pub fn as_bytes(&self) -> &[u8]; }        // лише читання
pub enum SnapshotFor { Ready(Prepared), NotReady, Unsupported }
pub trait Host: Send + Sync {
    fn device(&self, id: &Id) -> Option<Device>;
    fn snapshot(&self, version: u16) -> SnapshotFor;
    fn invite(&self, id: &Id) -> Option<Secret>;            // лише чинне й не прострочене
    fn burn_invite(&self, id: &Id) -> bool;                 // атомарно; false — вже спалене
    fn next_code(&self, tries_left: u8) -> Option<String>;  // чекає на введення; None — скасовано або минуло 120 с
    fn save_device(&self, id: &Id, key: &Secret) -> bool;   // замінює попередній телефон
}
pub enum Served { Snapshot, NotReady, Unsupported, Revoked, Paired, PairDenied }
pub fn handle<C: Conn>(c: &mut C, host: &dyn Host) -> Result<Served, Error>;

pub enum Reply { Snapshot(Vec<u8>), NotReady, NeedUpdate, Revoked }
pub fn fetch<C: Conn>(c: &mut C, id: &Id, key: &Secret, version: u16) -> Result<Reply, Error>;
```

`Prepared` потрібен, щоб сервер не міг відправити неперевірений JSON: інакше маскування
трималося б на пам'яті того, хто пише `phone.rs`. Сирий конструктор `Prepared::raw(Vec<u8>)` —
`pub(crate)`: ззовні крейта знімок робить лише `prepare` (задача 4), а тести сесії живуть
усередині крейта, тому їм його досить. Публічним `raw` не робити, навіть якщо так простіше
написати тест.

**Протокол.** Відкритий вступ, 18 байт, один кадр: версія `1`, вид (`1` сесія, `2`
підключення), `Id`. Ці самі 18 байт — `prologue` Noise, тож підмінити їх не можна. Далі два
кадри рукостискання з порожнім вмістом і зашифровані повідомлення:

| Хто | Повідомлення |
|---|---|
| Телефон | `01` + версія знімка `u16` BE |
| Mac | `01` + довжина `u32` BE + початок знімка, далі кадри з рештою; або `02` відкликано; `03` ще не готово; `04` потрібна новіша апка |

- Знімок Mac віддає лише після першого **зашифрованого** запиту. Повторений чужий запис
  першого кадру рукостискання новий сервер приймає (перевірено на `snow` 0.10.3), тож саме
  рукостискання ще нічого не доводить.
- Невідомий `Id`, хибна версія чи вид → з'єднання закривається, жодного байта у відповідь.
- Строки: 5 с до кінця рукостискання, далі 30 с. Обидва — у `pub(crate) struct Limits`, яку
  приймають внутрішні `handle_with` і `fetch_with`: тести ставлять 300 мс, інакше кожна
  зіпсована довжина кадру чекала б півхвилини.

- [x] **Крок 1.** `src/testkit.rs`: `pair_conns()`, `FakeHost` із лічильниками викликів,
  обгортка `Flip { at }`, що псує один байт, і `Tap`, що записує передане.
- [x] **Крок 2.** Тести в `src/session_tests.rs`:
  - `fetch_small_and_large`: знімки 10 байт і рівно `MAX_SNAPSHOT` приходять тими самими;
  - `too_large_is_refused`: `MAX_SNAPSHOT + 1` → на Mac `TooLarge`, на телефоні помилка;
  - `wrong_key_gets_nothing`: `fetch` → `Err`, `host.snapshot_calls == 0`;
  - `unknown_id_is_silent`: сервер → `Err(Unknown)`, записано 0 байт;
  - `replay_gets_no_snapshot`: байти чесної сесії, відтворені новому серверу → `Err`,
    `host.snapshot_calls` не зріс;
  - `every_flipped_byte_fails`: для кожної позиції в обох напрямках `fetch` не повертає
    `Ok(Reply::Snapshot(_))` зі зміненим умістом;
  - `cut_mid_snapshot_is_error`: з'єднання обірвано після половини → `Err(Closed)`;
  - `revoked_only_inside_session`: `Device::Revoked` → `Ok(Reply::Revoked)`; сервер без ключа,
    що шле байт `02` відкрито, → `Err`. Інакше чужий міг би стерти дані на телефоні;
  - `not_ready_and_unsupported`: `Reply::NotReady` і `Reply::NeedUpdate`;
  - `silent_peer_is_dropped`: порожнє з'єднання → сервер завершує за 5–6 с.
- [x] **Крок 3.** Запустити → падають. **Крок 4.** Реалізувати. **Крок 5.** Тести й clippy чисті.
- [x] **Крок 6.** Main loop читає диф. Коміт: `phone-core: сесія Noise з ключем пристрою`.

### Задача 3: підключення телефона

**Файли:** створити `src/pair.rs`, `src/pair_tests.rs`; доповнити `src/server.rs`.

**Бере:** `Host`, `handle`, `Conn`. **Дає:**

```rust
pub const INVITE_TTL: Duration = Duration::from_secs(120);
pub const CODE_TRIES: u8 = 3;
pub struct Invite { pub id: Id, pub secret: Secret, pub addr: SocketAddr }
impl Invite { pub fn new(addr: SocketAddr) -> Result<Self, Error>;
              pub fn to_qr(&self) -> String; pub fn from_qr(s: &str) -> Result<Self, Error>; }
/// show_code отримує 6 цифр для екрана; store зберігає ключ і повертає, чи вдалося.
pub fn pair<C: Conn>(c: &mut C, inv: &Invite, show_code: impl FnOnce(&str),
                     store: impl FnOnce(&Id, &Secret) -> bool) -> Result<(), Error>;
```

**QR:** `GROSHI1 <id hex> <секрет hex> <IP> <порт>`, великими літерами. Навмисно не
посилання: `groshi://…` системна камера віддала б будь-якій апці з такою схемою.

**Повідомлення** всередині сесії Noise, де PSK — секрет запрошення; `hh` — хеш рукостискання:

| Крок | Хто | Повідомлення |
|---|---|---|
| 1 | Телефон | `10` + `BLAKE2s("groshi-commit" ‖ hh ‖ np)`, `np` — 32 випадкові байти |
| 2 | Mac | спалює запрошення; `11` + `nm`, 32 випадкові байти |
| 3 | Телефон | `12` + `np`; Mac звіряє з відбитком із кроку 1 |
| 4 | Обидва | код = перші 8 байт `BLAKE2s("groshi-code" ‖ hh ‖ np ‖ nm)` як `u64` BE mod 1 000 000, завжди 6 цифр |
| 5 | Mac | до 3 спроб `next_code`, пробіли не рахуються; збіг → `save_device`, тоді `13` + `Id` + ключ; інакше `15` |
| 6 | Телефон | `store`, тоді `14` |

- Порядок 1–2–3 не міняти: якби код рахувався прямо з `hh`, посередник із секретом із QR
  підібрав би свою половину рукостискання до збігу за мільйон спроб.
- `save_device` іде **до** відправлення ключа. Якщо зв'язок урветься, Mac матиме зайвий
  запис, а телефон чесно покаже «не підключено». Навпаки телефон вважав би себе
  підключеним, а Mac мовчки його відкидав би.
- Запрошення спалює перше **зашифроване** повідомлення, а не з'єднання.
- Строк з'єднання під час введення коду — 150 с.

- [x] **Крок 1.** Тести в `src/pair_tests.rs`:
  - `happy_path`: код на телефоні дорівнює коду, який прийняв Mac; `store` і `save_device`
    отримали однакові `Id` і ключ; наступний `fetch` із ними → `Reply::Snapshot`;
  - `typo_then_right_code`: дві хибні спроби, третя правильна → підключено;
  - `three_wrong_codes_deny`: `Served::PairDenied`, `save_device` не викликано, `store` не викликано;
  - `cancel_denies`: `next_code` → `None` → те саме;
  - `used_invite_refused`: друге підключення з тим самим QR → `Err`, `save_device` лише раз;
  - `empty_connection_keeps_invite`: з'єднатися й закрити, потім чесний телефон → підключено;
  - `replayed_first_frame_keeps_invite`: повтор записаного рукостискання → запрошення живе;
  - `bad_reveal_denied`: `np` не відповідає відбитку → `Err(Crypto)`, `next_code` не викликано;
  - `middleman_codes_differ`: посередник із секретом веде дві сесії й переставляє `np` та `nm`
    → коди на телефоні й Mac різні (сталі випадкові числа, без імовірнісних тверджень);
  - `code_keeps_leading_zeros`: код для хешу `0…042` → `"000042"`;
  - `qr_roundtrip_and_garbage`: IPv4 та IPv6; порожнє, обрізане, `https://…`, `GROSHI2 …` → `Err`.
- [x] **Крок 2.** Запустити → падають. **Крок 3.** Реалізувати. **Крок 4.** Тести й clippy чисті.
- [x] **Крок 5.** Main loop читає диф. Коміт: `phone-core: підключення за QR і шістьма цифрами`.

### Задача 4: знімок і маскування

**Файли:** створити `src/snapshot.rs`, `src/mask.rs`, `tests/snapshot.rs`, `tests/demo.json`.

**Дає** (усі типи — `Serialize, Deserialize, Clone, Debug, PartialEq`; назви полів у JSON — ті самі; суми в гривні, `f64`, без округлення: Mac показує
їх через ділення на курс і округлення, і округлене двічі розійшлося б на гривню):

```rust
pub const SNAP_V: u16 = 1;
pub struct Snapshot { pub v: u16, pub made_at: i64, pub base: Base, pub sources: Sources,
    pub capital: Capital, pub history: Vec<CapPoint>, pub month: Month, pub cats: Vec<Cat>,
    pub ops: Vec<Op>, pub pays: Vec<Pay>, pub positions: Vec<Position>,
    pub invoices: Vec<Invoice>, pub debts: Vec<Debt> }
pub struct Base { pub ccy: String, pub k: f64 }          // k — гривень за одиницю валюти показу
pub struct Sources { pub mono: Option<i64>, pub ibkr: Option<i64>, pub binance: Option<i64>,
    pub quotes: Option<i64>, pub fx: Option<i64>, pub auto_sync_min: u32 }   // unix-секунди; 0 — вимкнено
pub struct Capital { pub total: f64, pub bank: Option<f64>, pub inv: Option<f64>, pub other: f64 }
pub struct CapPoint { pub date: String, pub total: f64 }
pub struct Month { pub ym: String, pub exp: f64, pub inc: f64, pub prev_same_days: Option<f64> }
pub struct Cat { pub name: String, pub sum: f64 }
pub struct Op { pub date: String, pub time: Option<String>, pub title: String, pub cat: String,
    pub amount: f64, pub account: String, pub hold: bool }                   // витрата від'ємна
pub enum PayKind { Sub, Tax, Div, Invc }                 // у JSON малими літерами
pub struct Pay { pub date: String, pub kind: PayKind, pub title: String,
    pub amount: Option<f64> }                            // списання від'ємне; None — сума невідома
pub struct Position { pub symbol: String, pub name: String, pub value: Option<f64>,
    pub share: Option<f64>, pub day_pct: Option<f64>, pub total_pct: Option<f64> }
pub struct Invoice { pub client: String, pub no: String, pub amount: f64, pub ccy: String,
    pub date: String, pub due: String, pub paid: Option<String> }            // amount у ccy
pub struct Debt { pub who: String, pub note: Option<String>, pub date: String, pub amount: f64 }

pub fn prepare(json: &str) -> Result<Prepared, Error>;   // Mac: сувора перевірка → маска → байти
pub fn read(bytes: &[u8]) -> Result<Snapshot, Error>;    // телефон: зайві поля пропускає
pub fn mask(text: &str) -> String;
```

`prepare` відхиляє зайві поля через `serde_ignored` (у `BadSnapshot` — шляхи полів, без
значень), `v != 1`, понад 5000 операцій і дату не вигляду `РРРР-ММ-ДД` у будь-якому полі
`date`, `due` чи `paid`. Для рахунка в `Pay.title` іде лише клієнт, без номера: довгий номер маска
зіпсувала б, а повний номер є в `Invoice.no`. `serde_json` — з
фічею `float_roundtrip`, інакше останній знак суми може змінитися.

Маска, `regex-lite`, у такому порядку; діє на всі текстові поля, крім `Invoice.no`, `date`, `ccy`,
`symbol`, `ym`:

| Що | Правило | Стає |
|---|---|---|
| Український IBAN, зокрема з пробілами | `UA` + 27 цифр | `•••` |
| Інший IBAN без пробілів | 2 літери, 2 цифри, 11–30 літер і цифр; усього цифр від 10, інакше ховалися б назви на зразок «iPhone15ProMax256GB» | `•••` |
| Замаскована картка | 4–6 цифр, `*`, `•` чи `x` від двох, 2–4 цифри | `•` + останні цифри, щоб дві картки різнилися |
| Картка через крапку, `/` чи `_` | три групи по 4 цифри й четверта; дати й суми під це не підпадають | `•••` |
| Довге число з пробілами чи дефісами | 12 і більше цифр | `•••` |
| ІПН, ЄДРПОУ, рахунок | 8 і більше цифр підряд | `•••` |

- [x] **Крок 1.** `tests/demo.json` — штучні дані з прототипу. Тести:
  - `demo_roundtrip`: `read(prepare(demo))` дорівнює розібраному `demo`, суми побітово ті самі;
  - `empty_app`: порожні списки, усі `sources` — `null`, `bank` та `inv` — `null` → `Ok`,
    `capital.bank == None`;
  - `extra_field_rejected`: `iban` в операції → `BadSnapshot`, у тексті є `ops`, немає значення;
  - `phone_ignores_extra_field`: `read` того самого → `Ok`;
  - `nan_and_bad_date_rejected`: `null` замість `amount` операції, дата `22.12.2026` → `Err`;
  - `mask_table`: по два приклади на рядок таблиці, зокрема IBAN з пробілами по 4;
  - `mask_keeps_normal_text`: без змін лишаються `"Кава ☕ 2"`, `"Оплата 2026-12-22"`,
    `"Дім 24/7"`, `"Рейс PS 101"`, `"АЗС №1234567"`;
  - `invoice_number_not_masked`: `no: "20261222"` лишається.
- [x] **Крок 2.** Запустити → падають. **Крок 3.** Реалізувати.
- [x] **Крок 4.** Тести, clippy і `python scripts/privacy_check.py --staged` чисті.
- [x] **Крок 5.** Коміт: `phone-core: типи знімка, сувора перевірка й маскування`.

### Задача 5: шифрована копія

**Файли:** створити `src/vault.rs`, `tests/vault.rs`.

```rust
pub fn seal(key: &Secret, saved_at: i64, plain: &[u8]) -> Result<Vec<u8>, Error>;
pub fn open(key: &Secret, file: &[u8]) -> Result<(i64, Vec<u8>), Error>;
```

XChaCha20-Poly1305; файл: `GRV1` + `saved_at` `i64` BE + 24 випадкові байти + шифротекст;
перші 12 байт — додаткові дані, тож підправлений вік копії теж не відкриється.

- [x] **Крок 1.** Тести: `roundtrip`; `two_seals_differ`; `every_flipped_byte_fails`;
  `every_truncation_fails`; `wrong_key_fails`; `no_plaintext_inside` (у файлі немає рядка
  `Пекарня`, хоча він є у вхідних даних).
- [x] **Крок 2.** Запустити → падають. **Крок 3.** Реалізувати. **Крок 4.** Тести й clippy чисті.
- [x] **Крок 5.** Main loop читає диф. Коміт: `phone-core: шифрована копія знімка`.

### Задача 6: консольний клієнт, стійкість, документи

**Файли:** створити `examples/phone_cli.rs`, `tests/noise_input.rs`, `phone-core/README.md`;
змінити `docs/РОЗРОБКА.md` (новий §10п), `tests/README.md`, `CLAUDE.md` (команда й абзац
про крейт; пише main loop), статус цього плану.

Команди прикладу: `serve --addr IP:PORT --state DIR` (показує QR у терміналі й текстом,
питає 6 цифр, віддає `tests/demo.json`), `pair --qr "<текст>" --state DIR`,
`fetch --state DIR`, `revoke --state DIR`. Стан — у `.test-artifacts/`, права `0600`. Адреси
`0.0.0.0` і `::` приклад відхиляє, щоб навіть проба не слухала всю мережу.

- [x] **Крок 1.** `tests/noise_input.rs` — поза крейтом, тож має власний порожній `Host` і `Conn` у
  пам'яті, який після вхідних байтів дає кінець потоку. `garbage_never_panics_or_answers`: 20 000 сталих
  псевдовипадкових входів 0–300 байт у `handle`, `Invite::from_qr`, `read`, `open` → жодної
  паніки, сервер не записав жодного байта. Окремо 200 входів із правильним вступом.
- [x] **Крок 2.** Приклад. Перевірка руками на `127.0.0.1:47613`: `pair` → збіг цифр →
  `fetch` показує назву з `demo.json` → `revoke` → `fetch` показує «від'єднано».
- [x] **Крок 3.** `cargo audit --file phone-core/Cargo.lock` → код 0.
- [x] **Крок 4.** Документи. §10п пояснює, чому Noise з PSK, чому відбиток перед цифрами, чому
  QR не посилання, чому `Prepared`.
- [x] **Крок 5.** Повний прогін: `cargo test` і clippy `phone-core`,
  `python -m unittest discover -s tests -p 'test_*.py'`, `privacy_check.py --staged`.
- [x] **Крок 6.** Коміт: `phone-core: консольний клієнт, документи`.

### Правки після незалежної рецензії (22.12.2026)

Рецензент не зміг без ключа отримати знімок, стерти дані, спалити запрошення чи викликати
паніку. Де цей розділ розходиться із задачами 2–4 вище, чинний він.

- [x] Підключення: `pair` бере `Invite` за значенням, `Clone` немає; тести на порядок
  «відбиток → число Mac → відкриття» і на прив'язку вступу (раніше обидві поломки
  проходили повз тести).
- [x] `next_code` і `save_device` отримують номер запрошення; попередній телефон стає
  «відкликаним».
- [x] Відповідь зі знімком: `01` + байт «застарілий» + `u32` + дані.
- [x] Після запиту Mac ще раз питає стан пристрою.
- [x] `prepare(json, now)` перевіряє час; номер рахунка й тикер проходять точні правила
  маски; довгі тексти обрізаються після маскування; у журнал не потрапляють суми.
- [x] Маска: телефони, IBAN групами, картка з будь-якими роздільниками, число після «ІПН»
  чи «ЄДРПОУ»; дати й періоди лишаються.

### Задача 7: проба на справжньому iPhone

Код на викид: гілка `phone-spike` від `phone`, тека `spike/`, у `main` не зливається.
Код пише `impl-sonnet` за брифом, поводження з ключами main loop читає повністю. На телефоні
перевіряє main loop разом із власником: Face ID і камеру може перевірити лише людина.

**Потрібні** Apple ID в Xcode, режим розробника на iPhone,
цілі Rust `aarch64-apple-ios` і `aarch64-apple-ios-sim`. Для проби на Mac нічого не встановлюємо:
`trunk`, `xcodegen` і `wasm32-unknown-unknown` більше не потрібні. `clippy` для stable (2 МБ, ним
користується CI) — за окремою згодою, перевірку поки робить `cargo +1.98.0 clippy`.

**Потрібно від власника:** iPhone на кабелі й розблокований. Лише для рядка «Зв'язок»:
Tailscale 1.106.5+ на Mac та iPhone, вхід виконано. Паролі вводить лише власник.

- [x] **Крок 1.** `spike/ffi` (міст UniFFI над `phone-core`), `spike/ios` (SwiftUI,
  `ua.groshi.phone.spike`), `spike/build.sh`, `spike/install-iphone.sh`. Тести моста на Mac.
- [x] **Крок 2.** Симулятор: увесь шлях зі штучними даними, обидві теми, збільшений шрифт.
  Доводить, що код і екрани працюють; про захист ключа не доводить нічого.
- [x] **Крок 3.** Поставити на iPhone й пройти таблицю. Результати — `spike/README.md` у гілці
  `phone-spike`; там же позначено рядки, яких на iPhone не перевіряли.

| Перевірка | Працює, якщо | Інакше | Звідки доказ |
|---|---|---|---|
| **Екрани.** `List` на 1000 операцій | Гортається плавно, перший показ до 1 с | Менше рядків за раз | iPhone |
| **Міст.** Знімок розбирає Rust, Swift отримує готові рядки | Сума, мінус, пробіли між тисячами й лапки в назві доходять без змін | Простіші типи на межі | Тест на Mac, iPhone |
| **Ключ.** Один запис Keychain, `whenPasscodeSetThisDeviceOnly` + `biometryCurrentSet` | У «Замірах» «Keychain вимагає Face ID»; один запит на обидва ключі; скасування — окрема помилка, а не «ключа немає» | Розбір причини; слабшого режиму не робимо | iPhone |
| **Строк копії.** Окремий запис Keychain без Face ID | Після 14 днів копія зникає до запиту Face ID; переведений назад годинник строк не подовжує; давніша копія не відкривається | Строк лише після Face ID | Тест на Mac |
| **QR.** `DataScannerViewController` усередині апки | Читає QR з екрана Mac, підключення проходить | `AVCaptureMetadataOutput` | iPhone |
| **Заставка.** Окреме вікно на `willResignActive` | У контейнері, вивантаженому з Xcode, картинка перемикача апок без вмісту | Приховувати вміст самого екрана | iPhone |
| **Зв'язок.** `fetch` до `phone_cli serve` на адресі Tailscale | Працює з мобільного інтернету з вимкненим Wi-Fi; записано час і чи питала iOS про локальну мережу | Розбір причини; запасний підхід Б | iPhone |

Нове обличчя в пробі не перевіряємо: зміна Face ID може вибити збережений вхід в
інших апках. Це перевірка кроку 6 дизайну, з попередженням.

Поки Tailscale не налаштовано, решту рядків можна пройти в домашньому Wi-Fi: `phone_cli serve`
на одній адресі Mac у цій мережі (не `0.0.0.0`), лише штучні дані, зупинити одразу після
перевірки: це робить `spike/serve.sh`, сам зупиняється через 15 хвилин. Це відступ від дизайну лише для проби; рядок «Зв'язок» так не закривається.

- [x] **Крок 4.** `lsof -nP -iTCP:47613 -sTCP:LISTEN` показує лише адресу Tailscale.
  `hybrid-pq` для iPhone є в тексті `tailscale status --verbose`, у `--json` його немає;
  з'являється після першої справжньої сесії, а не коли телефон просто «в мережі».
- [ ] **Крок 5.** Результати таблицею в дизайн, розділ «Припущення й неперевірене»; прибрати з
  нього доведене. Видалити апку-пробу з телефона, гілку лишити до плану iOS-апки.
- [ ] **Крок 6.** Написати плани етапу 2 (Mac: `phoneData()`, `phone.rs`) і етапу 3 (iOS-апка).
  Етап 2 — [написано 22.12.2026](2026-12-22-mobile-stage2-mac.md); етап 3 ще ні.

## Готово, коли

1. `cargo test --locked` і clippy `phone-core` чисті локально, `cargo audit` — код 0. Job у CI
   додано; перевіриться з першим пушем, про який попросить власник.
2. Консольні сервер і клієнт на Mac проходять підключення, знімок і від'єднання.
3. Кожен рядок таблиці задачі 7 має результат зі справжнього iPhone або названу заміну.
4. Чинна апка не змінилася: диф гілки `phone` не чіпає `app/`, `desktop/`, `mcp/`.
