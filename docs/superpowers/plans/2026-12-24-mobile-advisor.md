# План: «Порадник» на iPhone

Статус: виконано 24.12.2026, поставлено на Mac і телефон. Справжнє питання з телефона власник поставив того ж дня: працює. Знайдене рецензією й виправлене — у §10п. Того ж дня додано
вибір моделі й effort, теж поставлено на Mac і телефон, власник підтвердив; контракт нижче — початковий, чинний — у коді.

**Мета.** Спитати «Порадника» з телефона й читати ті самі розмови, що на Mac.
**Основа:** [погоджений дизайн](../specs/2026-12-24-mobile-advisor-design.md), [§10п](../../РОЗРОБКА.md).
**Підхід.** Питання йде каналом, яким уже ходять знімок і зміни. Rust на Mac перевіряє право й передає питання вебвʼю; те
запускає `advSend`-шлях, спільний із кнопкою, і віддає Rust увесь текст, що вже є. Rust маскує й шле телефонові різницю.

## Обмеження для всіх кроків

- Паніка заборонена лінтами (`unwrap`, `expect`, `panic`, індексація) поза тестами. Помилки й журнал — без тексту питань, відповідей і назв.
- Коментарі українською і пояснюють «чому». Тексти на екрані — українською.
- `SNAP_V` лишається 1; нове в знімку — `#[serde(default)]`. Стара копія й старий файл чернеток мусять відкритися.
- Дозвіл на питання окремий від дозволу на зміни, типово вимкнений; новий телефон починає без нього.
- Справжнього `claude` у тестах не запускати. Сабагенти не комітять.

## Договір

### Канал (`phone-core/src/ask.rs`)

Телефон: `[MSG_ASK = 3, вид, номер питання 16 Б, довжина u32 BE]`, далі тіло кадрами. Вид: `0` спитати, `1` стежити, `2` зупинити; у `1` і `2`
довжина 0. Тіло «спитати» — JSON `{"chat": string|null, "text": string}`, до `MAX_ASK = 24 КБ`; сам текст до `MAX_QUESTION = 8 КБ`.

Mac: `[MSG_STEP = 9, JSON]`, де JSON — `{"keep": n, "add": "…", "chat": …, "looks": …, "end": null | {"kind": "done|stopped|failed|refused", "why": "…"}}`.
`keep` — скільки байтів уже показаного тексту лишити. Після кожного кроку телефон відповідає `[MSG_SEEN = 4]`; без цього за
`Limits::beat = 20 с` Mac закриває зʼєднання: інакше мертві зʼєднання телефона, що загубив мережу, зайняли б усі місця. Без новин Mac шле
порожній крок кожні 5 с. Крок із `end` — останній. Інші відповіді: `MSG_REVOKED`, `MSG_OFF`, `MSG_NO_ANSWER` (вебвʼю мовчить),
`MSG_MISSING = 10` (такого питання Mac не памʼятає), `MSG_STOPPED = 11` (на «зупинити»).

```rust
pub struct Question { pub id: Id, pub chat: Option<String>, pub text: String }   // check() -> bool
pub enum End { Done, Stopped, Failed(String), Refused(String) }                  // Refused: не запускалось, у розмову не потрапило
pub struct Progress { pub version: u64, pub chat: Option<String>, pub text: Zeroizing<String>, pub looks: Option<String>, pub end: Option<End> }
pub enum Look { Same, News(Progress), Silent, Missing, Off }

// Host, усі з типовою відмовою:
fn ask(&self, device: &Id, question: Question) -> bool;                // false — не дозволено
fn watch(&self, device: &Id, question: &Id, seen: u64) -> Look;        // чекає новин не довше за 5 с
fn stop_ask(&self, device: &Id, question: &Id) -> bool;
fn may_ask(&self, device: &Id) -> bool;                                // між частинами довгої відповіді

// Телефон:
pub struct Shown<'a> { pub text: &'a str, pub looks: Option<&'a str>, pub chat: Option<&'a str> }
pub enum Told { End(End), Silent, Missing, Off, Revoked }
pub fn ask<C: Conn>(c, id, key, question: &Question, each: impl FnMut(Shown<'_>)) -> Result<Told, Error>;
pub fn follow<C: Conn>(c, id, key, question: &Id, each: impl FnMut(Shown<'_>)) -> Result<Told, Error>;
pub fn stop_ask<C: Conn>(c, id, key, question: &Id) -> Result<Told, Error>;   // End(Stopped) — прийнято
```

Маскує сервер у `phone-core`, а не `Host`: інакше бік Mac міг би забути. Поки кінця немає, показується
`mask(text[..settled(text)])`; `settled` — межа, після якої маска ще може змінити написане.

**`settled(text)`.** Слова — найдовші відрізки з цифр, латинки й кирилиці. Ідемо від кінця, поки не зустрінемо слово-перепону; межа — кінець
перепони, а як немає — 0. Перепона — слово без цифр, у якому є літера, крім:
- латинського (хоч одна латинська літера), що ще росте, тобто торкається кінця тексту;
- самих «зірочок» `xXхХ`;
- самих великих латинських до 4 літер (група IBAN);
- з кінцем `[Uu][AaАа]` (початок IBAN).

Властивість, яку сторожать тести на всіх прикладах маски, її межах і випадкових текстах: для кожного початку `p` тексту `T` показане для `p` —
початок `mask(T)`.

### Знімок

```rust
#[serde(default, skip_serializing_if = "is_false")] pub can_ask: bool,     // ставить лише prepare(), як can_change
#[serde(default)] pub advisor: Option<Advisor>,
pub struct Advisor { who: String, hidden: bool, limits: Vec<Limit>, blocked: Option<String>, suggest: Vec<Suggest>, chats: Vec<Chat>, older: u32 }
pub struct Limit { text: String, alarm: bool, until: Option<i64> }
pub struct Suggest { title: String, text: String }
pub struct Chat { id: String, title: String, at: i64, who: String, hidden: bool, phone: bool, live: Option<String>, msgs: Vec<Said> }
pub struct Said { mine: bool, text: String, part: bool, note: Option<String>, error: Option<String> }
pub struct Allow { pub change: bool, pub ask: bool }
pub fn prepare(json: &str, now: i64, allow: Allow) -> Result<Prepared, Error>
```
`part` — відповідь ще пишеться або обірвалась: текст ріжеться до `settled`, тоді маскується. `title` приходить повним першим питанням, ріже Rust.
Без `ask` поле `advisor` стає `None`. Тексти розмов маскуються без обрізання; найстаріші розмови понад 1 МБ разом не їдуть, їхня кількість — у `older`
(телефон про це каже). `live` — hex номера питання, на яке Mac зараз відповідає.

### Rust ↔ вебвʼю на Mac

- Події: `phone-ask` `{n, id, chat, text}` (id — hex), `phone-ask-stop` `{id}` (`null` — будь-яке питання з телефона).
- Команди: `phone_ask_state {n, chat, text, looks, end, why}` — щоразу весь стан; `end`: `null|"done"|"stopped"|"failed"|"refused"`.
  `phone_ask_on {on, pin}` — дозвіл. `phone_status` має ще `ask: bool`.
- Міст: `D.phoneAskOn(on, pin)`, `D.phoneAskState(state)`, `D.onPhoneAsk(fn)`, `D.onPhoneAskStop(fn)`.

### Міст для iPhone (`mobile/ffi`)

`Phone` тримає кілька сокетів одразу: відповідь іде довго, а поряд беруть знімок, шлють зміну чи «зупинити». `close()` рве всі.

```rust
// ask.rs
#[uniffi::export(with_foreign)] pub trait AnswerEvents: Send + Sync { fn show(&self, live: Live); }
pub struct Live { body: Vec<TextBlock>, looks: Option<String>, chat: Option<String> }
pub enum Answered { Done, Stopped, Failed { why }, Refused { why }, Missing, Off, Revoked, Lost { why }, Closed }
impl Phone {
    pub fn ask(&self, asked: Asked, events: Arc<dyn AnswerEvents>) -> Answered;   // повтори того самого номера всередині
    pub fn follow(&self, id: String, events: Arc<dyn AnswerEvents>) -> Answered;
    pub fn stop_ask(&self, id: String) -> bool;
}
// markup.rs: ті самі правила, що в advMd() на Mac
pub struct Run { text, hidden: String, bold, code: bool }                       // hidden: кожна цифра стає «•»
pub struct Cell { runs: Vec<Run>, number: bool }                                // number: притиснути праворуч
pub enum TextBlock { Head { runs, big: bool }, Text { runs }, Item { mark: String, runs }, Table { head: Vec<Cell>, rows: Vec<Vec<Cell>> }, Code { text, hidden } }
// ledger/advisor.rs
impl Ledger { pub fn advisor(&self, now: i64) -> AdvisorView; pub fn chat(&self, id: String, now: i64) -> Option<ChatView>; }
pub struct AdvisorView {
    allowed: bool,               // can_ask; false — екран «Питання з iPhone вимкнено», решта порожня
    who: String, hidden: bool,   // hidden — «назви приховано»
    limits: Vec<LimitView>,      // { text, alarm }; ті, чий until уже минув, не показуються
    blocked: Option<String>,     // чому зараз спитати не можна
    suggest: Vec<SuggestView>,   // { title, text }
    chats: Vec<ChatRow>,         // { id, title: Phrase, sub, live: bool }
    older: Option<String>,       // «Ще 3 давніші розмови — на Mac»
}
// ChatRow.sub: «сьогодні · 4 повідомлення · з iPhone», «21 грудня · 6 повідомлень», торік — із роком
pub struct ChatView {
    title: Phrase, sub: String,  // «Claude Code · sonnet · назви приховано»
    live: Option<String>,        // номер питання, на яке Mac саме відповідає: його `follow`
    msgs: Vec<SaidView>,         // без недописаної відповіді, коли є live
    tail: Vec<TextBlock>,            // недописана відповідь на час знімка
}
pub struct SaidView { mine: bool, body: Vec<TextBlock>, note: Option<Phrase>, error: Option<Phrase> }
// Питання — чистий текст, без розмітки, як на Mac: один TextBlock::Text.
// draft/ask.rs, у тому самому зашифрованому файлі чернеток
impl Drafts {
    pub fn question(&self, chat: Option<String>) -> String;
    pub fn set_question(&self, chat: Option<String>, text: String);
    pub fn begin_ask(&self, chat: Option<String>, now: i64) -> Result<Asked, DraftError>;
    pub fn asked(&self) -> Option<Asked>;
    pub fn resume_ask(&self, id: String, now: i64) -> Option<Asked>;
    pub fn end_ask(&self, id: String, end: Answered);
}
pub struct Asked { id: String, chat: Option<String>, text: String, body: Vec<TextBlock>, at: i64 }
```

- **Повтори.** Обрив під час `ask` чи `follow` — нова спроба через 1, 2, 4, 8, 8… с, доки з останньої новини не мине 60 с; тоді `Lost`. Повторний
  `ask` безпечний: номер той самий. `close()` перериває й чекання: `Closed`.
- **Набране.** Окремо для нової розмови й для кожної наявної. `begin_ask` прибирає його з поля й кладе в `asked`; Swift пише файл **до** мережі.
  `Refused`, `Off` — текст вертається в поле. `Lost` — `asked` лишається. Решта — прибирається.
- **Після замка** Swift бере `asked()` і кличе `follow`. `Missing` → `resume_ask`: якщо питанню менше 10 хвилин, віддає його для нового `ask`
  (Mac не запустить удруге того, що вже є в розмовах); старше — вертає текст у поле, і екран каже «Не знаю, чи дійшло питання. Перегляньте розмову».
- **Чи дійшло.** `chat` приходить у першому ж кроці: до нього нова розмова на екрані не має номера.

## Кроки

- [x] **1. `phone-core`.** `ask.rs`, `settled` у `mask.rs`, поля знімка, `Allow`. Тести: повний обмін через памʼять; кожна відмова; повтор номера; обрив
  посеред відповіді й `follow`; відкликання посеред відповіді; завелике питання, керівні знаки, сміття на місці кадрів; телефон, що не шле `MSG_SEEN`;
  номер рахунку по одній літері не зʼявляється в жодному кроці. *Готово:* `cargo test --locked`, clippy `-D warnings`.
- [x] **2. Вебвʼю.** `advCompose()` і `advLaunch()` зі старого `advSend()`, `advHistLoad()`, питання з телефона, `advisor` у `phoneData()`, перемикач, позначка
  «з iPhone». *Готово:* `tests/phone_ask.mjs` (той самий запит байт у байт; відмови; повтор номера в тій самій і в збереженій історії; стоп;
  відкрита розмова не перемикається), `advisor`, `phone_snap`, `phone_ui`, `settings`, `allcheck`, `modal`, `pjjump`.
- [x] **3. Rust на Mac.** `phone/ask.rs` (стіл питань), право в `keys.rs` (запис версії 3), `serve.rs`, `mod.rs`, `max_per_ip = 3`. Вимкнення дозволу, доступу чи
  відʼєднання обриває відповідь і зупиняє «Порадника», якщо питав телефон; зникла мережа — ні. *Готово:* тести десктопа.
- [x] **4. Міст.** Кілька сокетів у `Phone`; `ask` із повторами того самого номера; розмітка → блоки; список розмов; набране питання у файлі
  чернеток. *Готово:* тести `mobile/ffi` з `demo` і без.
- [x] **5. iPhone.** Вкладка, сторінка розмови, замок через 3 хвилини без дотиків на цій вкладці. *Готово:* тести Swift, знімки 375 і 440 в обох темах,
  живі дотики в симуляторі.
- [x] **6. Приймання.** `arch-opus` перевіряє протокол і бік Mac; наскрізна проба з підставним `claude`; усі проби; документи; злиття в локальний `main`.

## На що дивитися

1. Вкладку «Порадник» на Mac цього запуску не відкривали: історія ще не прочитана, а питання з телефона вже прийшло.
2. Вікно Mac сховане: `requestAnimationFrame` не працює, тож телефон не має від нього залежати.
3. Телефон замкнувся посеред відповіді: після Face ID він підхоплює ту саму, а не питає вдруге.
4. Псевдонім приходить частинами: текст переписується не лише в кінці (`keep` менший за показане).
5. Питання з телефона, доки на Mac саме пишеться відповідь, і навпаки: відмова словами, без другого запуску.
