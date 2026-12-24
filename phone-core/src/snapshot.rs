//! Знімок: типи, сувора перевірка на Mac і читання на телефоні.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_ignored::Path;
use serde_json::Value;

use crate::change::{forbidden, Ccy, Format, Status, Unit};
use crate::edit::{check_edit, Edit, Tag};
use crate::fop::{check_fop, Fop};
use crate::invest::{check_card, check_invest, Card, Invest};
use crate::mask::{mask, mask_snapshot};
use crate::{Error, MAX_SNAPSHOT};

/// Версія схеми знімка.
///
/// Піднімати і тоді, коли змінюється зміст чи одиниці наявного поля: телефон
/// читає пропущене `Option` як «невідомо», тож сам розбіжності не помітить.
///
/// Нові поля (`prev_total`, `kind`, `no`, `uah`, `utc_min`, `inv_day`, `months`,
/// дати, що стали `Option`) версію
/// не підняли: випущеної iOS-апки ще немає, цю схему читала лише проба.
pub const SNAP_V: u16 = 1;
/// Уся історія: навіть 2000 операцій на рік — це десять років. Коли вони з
/// подробицями не вміщаються в `MAX_SNAPSHOT`, `pack` знімає подробиці
/// найдавніших. Mac шле найновіші, не більше 15 000.
const MAX_OPS: usize = 20_000;
/// Пів століття місяців; більше — ознака помилки на боці Mac.
const MAX_MONTHS: usize = 600;
/// Mac шле гривню, долар і євро; більше — ознака помилки.
const MAX_RATES: usize = 10;
/// Рахунків банку буває з десяток, кодів MCC — кілька сотень; більше — помилка.
const MAX_ACCOUNTS: usize = 200;
const MAX_MCCS: usize = 2_000;
// Межі кошторисів. Справжні списки в рази менші; ці не дають помилці на боці
// Mac (чи зацикленому списку) розрости знімок. `phoneData()` обрізає до них сам.
const MAX_PROJECTS: usize = 2_000;
/// Більше за 100 рядків телефон не збереже, але побачити такий кошторис можна.
const MAX_ROWS: usize = 500;
const MAX_TEMPLATES: usize = 500;
const MAX_CLIENTS: usize = 2_000;
/// Профілів реквізитів буває кілька — по одному на банк і валюту.
const MAX_PROFILES: usize = 100;
const MAX_WORK_TYPES: usize = 500;
/// Неоплачених рахунків одного проєкту; понад 50 телефон рахунок не виставить.
const MAX_OPEN: usize = 200;
/// Підписок, своїх чи знайдених. `phoneSubs()` обрізає до цього сам.
const MAX_SUBS: usize = 500;
const MAX_POSITIONS: usize = 2_000;
/// Як `KIND` у `change.rs`: довший тип телефон не поверне.
const MAX_KIND: usize = 60;
/// Найдовший `id` моделі, байтів.
const MAX_MODEL: usize = 200;
/// Скільки зайвих полів назвати в помилці, щоб вона не розрослася на мегабайти.
const MAX_NAMED: usize = 10;
/// 2020-01-01: раніших знімків бути не може.
const MIN_TIME: i64 = 1_577_836_800;
/// Доба запасу на переведений годинник.
const CLOCK_SLACK: i64 = 86_400;

// Суми в гривні, `f64`, без округлення: Mac показує їх через ділення на курс і
// округлення, і округлене двічі розійшлося б на гривню.

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Snapshot {
    pub v: u16,
    pub made_at: i64,
    /// Хвилини від UTC у Mac: усі дати знімка — його календар, і «сьогодні»
    /// телефон рахує за ним, а не за своїм поясом.
    pub utc_min: i32,
    pub base: Base,
    /// Курси, якими телефон перемикає валюту показу без Mac. Порожні в старій
    /// копії й у старого Mac.
    #[serde(default)]
    pub rates: Vec<Rate>,
    pub sources: Sources,
    pub capital: Capital,
    pub history: Vec<CapPoint>,
    pub month: Month,
    pub cats: Vec<Cat>,
    /// Минулі місяці, новіші перші; поточний — у `month`.
    pub months: Vec<MonthSum>,
    pub ops: Vec<Op>,
    /// Календар: списання й надходження місяців `calendar`.
    pub pays: Vec<Pay>,
    pub positions: Vec<Position>,
    pub invoices: Vec<Invoice>,
    pub debts: Vec<Debt>,
    /// Назви кодів MCC, що є в `ops`.
    #[serde(default)]
    pub mccs: Vec<Mcc>,
    #[serde(default)]
    pub accounts: Vec<Account>,
    /// `None` — днів історії замало.
    #[serde(default)]
    pub forecast: Option<Forecast>,
    /// Найдавніша дата, з якої операції мають подробиці. Mac шле `null`:
    /// заповнює `prepare()`, коли знімок не вміщається.
    #[serde(default)]
    pub detail_from: Option<String>,
    /// Чи дозволено зміни з цього телефона. Каже Rust із Keychain, а не вебвʼю,
    /// тому від Mac приймається лише `false`, а `false` у байти не пишеться.
    #[serde(default, skip_serializing_if = "is_false")]
    pub can_change: bool,
    #[serde(default)]
    pub projects: Vec<Project>,
    #[serde(default)]
    pub templates: Vec<Template>,
    #[serde(default)]
    pub clients: Vec<Client>,
    /// Лише назви моїх профілів реквізитів, остання вживана перша.
    #[serde(default)]
    pub profiles: Vec<String>,
    #[serde(default)]
    pub work_types: Vec<WorkType>,
    #[serde(default)]
    pub next_invoice: Option<String>,
    /// Перший і останній місяць, про які `pays` каже все. `None` — стара копія:
    /// там лише платежі попереду за цей і наступний місяць.
    #[serde(default)]
    pub calendar: Option<Months>,
    /// Підписки за датою наступного списання.
    #[serde(default)]
    pub subs: Vec<Regular>,
    /// Схоже на підписки: підтверджують їх на Mac.
    #[serde(default)]
    pub finds: Vec<Regular>,
    /// Вимкнені на Mac. `None` — старий Mac: повертати підписки звідси він не вміє.
    #[serde(default)]
    pub subs_off: Option<Vec<Regular>>,
    /// Чи вміє Mac вимкнути підписку на прохання телефона. `false` — старий Mac.
    #[serde(default)]
    pub can_sub_off: bool,
    /// `None` — старий Mac: операцій, боргів і підписок із телефона не змінити.
    #[serde(default)]
    pub edit: Option<Edit>,
    /// Разом за активними. `None` — копія без підписок.
    #[serde(default)]
    pub subs_month: Option<f64>,
    #[serde(default)]
    pub subs_year: Option<f64>,
    /// `None` — брокерів не підключено; у старій копії є лише `positions`.
    #[serde(default)]
    pub invest: Option<Invest>,
    /// Повернуті борги. Окремо від `debts`: стара апка позначки не знає й порахувала б
    /// їх неповернутими.
    #[serde(default)]
    pub debts_back: Vec<Debt>,
    /// `None` — картки «Податки ФОП» на Mac немає.
    #[serde(default)]
    pub fop: Option<Fop>,
    /// Чи дозволено питати «Порадника» з цього телефона. Як `can_change`:
    /// ставить лише `prepare()`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub can_ask: bool,
    /// `None` — питати не дозволено (тоді й розмови не їдуть) або стара копія.
    #[serde(default)]
    pub advisor: Option<Advisor>,
}

/// Вкладка «Порадник» такою, якою її показує Mac.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Advisor {
    /// Хто відповідає.
    pub who: String,
    /// Чи приховано назви від моделі.
    pub hidden: bool,
    pub limits: Vec<Limit>,
    /// Чому зараз спитати не можна.
    pub blocked: Option<String>,
    /// Готові питання.
    pub suggest: Vec<Suggest>,
    /// Новіші перші.
    pub chats: Vec<Chat>,
    /// Скільки давніших розмов лишилось на Mac.
    pub older: u32,
    /// Чим відповість на нову розмову: `cc`, `api` чи `local`.
    #[serde(default)]
    pub by: String,
    /// Що можна вибрати, для кожного способу. Способу немає, коли Mac ще не
    /// знає його моделей.
    #[serde(default)]
    pub choices: Vec<Choice>,
}

/// Моделі одного способу й те, що вибрано на Mac.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Choice {
    pub by: String,
    /// «Claude Code».
    pub name: String,
    /// `id` моделі.
    pub model: String,
    pub effort: String,
    pub models: Vec<Model>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Model {
    /// Вертається на Mac у питанні, тож замаскованим не буває: модель, чий `id`
    /// маска змінила б, не їде зовсім.
    pub id: String,
    pub name: String,
    pub about: String,
    /// Рівні effort; порожньо — модель їх не має.
    pub efforts: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Limit {
    pub text: String,
    pub alarm: bool,
    /// Коли скинеться, unix-секунди.
    pub until: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Suggest {
    pub title: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Chat {
    pub id: String,
    pub title: String,
    /// Unix-секунди.
    pub at: i64,
    pub who: String,
    /// Чи приховано назви від того, хто в ній відповідає.
    pub hidden: bool,
    /// Розпочата з телефона.
    pub phone: bool,
    /// Номер питання, на яке Mac зараз відповідає (32 hex).
    pub live: Option<String>,
    /// Спосіб, як у `Advisor::by`.
    #[serde(default)]
    pub by: String,
    /// Модель, яку в цій розмові вже не змінити.
    #[serde(default)]
    pub model: Option<String>,
    pub msgs: Vec<Said>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Said {
    pub mine: bool,
    pub text: String,
    /// Відповідь ще пишеться або обірвалася: її кінець може бути половиною номера.
    #[serde(default)]
    pub part: bool,
    pub note: Option<String>,
    pub error: Option<String>,
}

/// Дозволи цього телефона з Keychain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Allow {
    pub change: bool,
    pub ask: bool,
}

fn is_false(b: &bool) -> bool {
    !b
}

/// Кошторис проєкту.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Project {
    /// `None` — телефон не зберіг би його без утрат, тож правлять на Mac.
    pub id: Option<String>,
    /// Відбиток кошторису: телефон повертає його як є.
    pub mark: String,
    pub client: String,
    /// Місце клієнта в `clients`. За текстом шукати не можна: дві назви, що
    /// різняться лише номером, після маски однакові.
    pub client_at: Option<u32>,
    pub name: String,
    pub status: Status,
    pub paid: Option<String>,
    pub rate: f64,
    pub tax: f64,
    /// Курс долара в гривнях.
    pub usd: f64,
    // Чотири підсумки порахував Mac тими самими функціями, що й екран.
    pub net: f64,
    pub taxed: f64,
    pub uah: f64,
    pub days: f64,
    /// Номери всіх неоплачених рахунків проєкту.
    pub open: Vec<String>,
    pub rows: Vec<Row>,
    /// Назви полів, які змінила чи обрізала маска: телефон не дає їх правити,
    /// інакше зірочки повернулися б на Mac замість тексту.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masked: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Row {
    pub id: Option<String>,
    pub task: String,
    pub kind: String,
    pub unit: Unit,
    pub rate: f64,
    pub days: f64,
    pub ot: f64,
    /// Окремі витрати; від'ємні — знижка.
    pub ind: f64,
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masked: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Template {
    pub name: String,
    pub rate: f64,
    pub tax: f64,
    pub usd: f64,
    pub rows: Vec<Row>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masked: Vec<String>,
}

/// Реквізити клієнта для вікна рахунку.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Client {
    pub key: String,
    pub name: String,
    pub reg: String,
    pub addr: String,
    pub agr: String,
    pub agr_date: String,
    pub ccy: Ccy,
    pub format: Format,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masked: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct WorkType {
    pub key: String,
    pub name: String,
    /// Колір серії, 1–8.
    pub slot: u8,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Mcc {
    pub code: u32,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Account {
    pub name: String,
    pub ccy: String,
    /// У валюті `ccy`.
    pub balance: f64,
    /// Гривня; `None` — курсу немає.
    pub uah: Option<f64>,
}

/// Прогноз місяця, яким його показує «Огляд» на Mac.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Forecast {
    pub spent: f64,
    pub typ: f64,
    /// Днів лишилось.
    pub left: u32,
    pub subs: f64,
    pub subs_n: u32,
    pub rest: f64,
    pub proj: f64,
}

/// Валюта показу.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Base {
    pub ccy: String,
    /// Гривень за одиницю валюти показу.
    pub k: f64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Rate {
    pub ccy: String,
    /// Гривень за одиницю.
    pub k: f64,
}

/// Коли оновлювалися джерела, unix-секунди.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Sources {
    pub mono: Option<i64>,
    pub ibkr: Option<i64>,
    pub binance: Option<i64>,
    pub quotes: Option<i64>,
    pub fx: Option<i64>,
    /// 0 — автооновлення вимкнене.
    pub auto_sync_min: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Capital {
    pub total: f64,
    pub bank: Option<f64>,
    pub inv: Option<f64>,
    pub other: f64,
    /// Зміна паперів за день у гривні. Рахує Mac: на телефоні це була б друга
    /// формула. `None` — живих цін немає.
    pub inv_day: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct CapPoint {
    pub date: String,
    pub total: f64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Month {
    pub ym: String,
    pub exp: f64,
    pub inc: f64,
    pub prev_same_days: Option<f64>,
    /// Увесь попередній місяць.
    pub prev_total: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Cat {
    pub name: String,
    pub sum: f64,
}

/// Минулий місяць: ті самі числа, що «Огляд» показує за нього.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct MonthSum {
    pub ym: String,
    pub exp: f64,
    pub inc: f64,
    pub cats: Vec<Cat>,
}

// Вид каже Mac, бо зі знака суми його не вгадати: переказ між своїми картками
// теж від'ємний, і телефон порахував би його витратою.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum OpKind {
    Spend,
    Income,
    Refund,
    Move,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Op {
    pub date: String,
    pub time: Option<String>,
    pub kind: OpKind,
    pub title: String,
    pub cat: String,
    /// Витрата від'ємна.
    pub amount: f64,
    pub account: String,
    pub hold: bool,
    /// Сума в валюті рахунку, коли він не гривневий; знак як у `amount`.
    #[serde(default)]
    pub orig: Option<Orig>,
    // Далі — подробиці картки. Порожні в байтах не пишуться, тож у старій копії
    // й у стислому знімку їх просто немає.
    /// Для посилань між операціями; на екрані не показується.
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub sub: Option<String>,
    #[serde(default)]
    pub mcc: Option<u32>,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    pub counter: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    /// Примітка власника.
    #[serde(default)]
    pub memo: Option<String>,
    /// Чи сховала маска щось у примітці: таку телефон не звіряє й не показує в полі.
    #[serde(default, skip_serializing_if = "is_false")]
    pub memo_masked: bool,
    /// Позначка власника словами: «борг · Оля · повернуто».
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub tag_key: Option<Tag>,
    // Три наступні — у валюті рахунку.
    #[serde(default)]
    pub cashback: Option<f64>,
    #[serde(default)]
    pub commission: Option<f64>,
    #[serde(default)]
    pub balance: Option<f64>,
    /// Сума у валюті операції, коли вона не гривня; знак як у `amount`.
    #[serde(default)]
    pub in_op: Option<Orig>,
    /// Гривень за одиницю валюти рахунку.
    #[serde(default)]
    pub rate: Option<f64>,
    /// Чи позначено поверненням. `kind` цього не каже: повернення в категорії руху між
    /// своїми лишається рухом, і телефон показував би, ніби позначки немає.
    #[serde(default, skip_serializing_if = "is_false")]
    pub refund: bool,
    /// Покупка, яку повернула ця операція.
    #[serde(default)]
    pub refund_of: Option<String>,
    /// Чим повернули цю покупку.
    #[serde(default)]
    pub refunded_by: Option<String>,
    /// Друга нога переказу.
    #[serde(default)]
    pub pair: Option<String>,
    #[serde(default)]
    pub manual: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Orig {
    pub amount: f64,
    pub ccy: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum PayKind {
    Sub,
    Tax,
    Div,
    Invc,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Pay {
    pub date: String,
    pub kind: PayKind,
    pub title: String,
    /// Списання від'ємне; `None` — сума невідома, нуль — подія без грошей.
    pub amount: Option<f64>,
    /// Номер рахунка, якщо платіж за ним.
    pub no: Option<String>,
}

/// Місяці `РРРР-ММ`, обидва включно.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Months {
    pub from: String,
    pub to: String,
}

/// Як часто: ключі `SUB_PERIODS` на Mac.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Every {
    Week,
    #[serde(rename = "2weeks")]
    TwoWeeks,
    Month,
    Quarter,
    Half,
    Year,
}

/// Регулярне списання — підписка чи схоже на неї. Не `Sub`: так уже зветься
/// підкатегорія операції.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Regular {
    /// Відбиток ключа Mac: та сама підписка в новому знімку.
    pub key: String,
    /// Відбиток того, що можна правити; `None` — старий Mac.
    #[serde(default)]
    pub mark: Option<String>,
    pub name: String,
    pub cat: String,
    pub period: Every,
    /// Гривня за раз, додатна; `None` — курсу немає.
    pub amount: Option<f64>,
    /// Сума у валюті підписки, коли вона не гривнева.
    pub orig: Option<Orig>,
    /// Гривня на місяць.
    pub month: Option<f64>,
    pub last: Option<String>,
    pub next: Option<String>,
    /// Списання тривають. У вимкненої — що дата для повернення не потрібна.
    pub live: bool,
    pub note: Option<String>,
    /// Як знайшлася.
    pub why: Option<String>,
    /// Впевненість; лише в `finds`.
    pub conf: Option<String>,
    /// Місця операцій в `ops`, новіші перші.
    pub ops: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masked: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Position {
    pub symbol: String,
    pub name: String,
    pub value: Option<f64>,
    /// Усі три — у відсотках: 12.5 означає 12,5 %.
    pub share: Option<f64>,
    pub day_pct: Option<f64>,
    pub total_pct: Option<f64>,
    /// `None` — копія зі старого Mac.
    #[serde(default)]
    pub card: Option<Card>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Invoice {
    pub client: String,
    pub no: String,
    /// Сума у валюті `ccy`.
    pub amount: f64,
    pub ccy: String,
    /// Старий журнал міг зберегти нерозбірливу дату: рядок без неї кращий, ніж
    /// відхилений знімок.
    pub date: Option<String>,
    pub due: Option<String>,
    pub paid: Option<String>,
    /// Гривня для підсумку; `None` — курсу немає.
    pub uah: Option<f64>,
    /// Номер проєкту, за яким виставлено.
    #[serde(default)]
    pub project: Option<String>,
    /// Чи може Mac скласти документ цього рахунку знову.
    #[serde(default)]
    pub doc: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masked: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Debt {
    pub who: String,
    pub note: Option<String>,
    /// Ручний борг може бути без дати.
    pub date: Option<String>,
    pub amount: f64,
    /// Мерчант операції, з якої борг; у ручного — `None`.
    #[serde(default)]
    pub title: Option<String>,
    /// Місце людини серед боржників, більші суми перші. За іменем групувати не можна: два
    /// імені, що різняться лише номером, після маски однакові. `None` — борг повернуто або
    /// копія від старішого Mac.
    #[serde(default)]
    pub person: Option<u32>,
    /// Відбиток боргу; `None` — старий Mac.
    #[serde(default)]
    pub key: Option<String>,
    /// Місце операції в `ops`; `None` — борг додано вручну чи операція не вмістилася.
    #[serde(default)]
    pub op: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masked: Vec<String>,
}

// `Debug` без вмісту: випадковий `{:?}` у журналі не повинен винести суми чи
// імена.
macro_rules! debug_name_only {
    ($($name:ident),*) => {$(
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(stringify!($name))
            }
        }
    )*};
}
debug_name_only!(
    Base, Rate, Capital, CapPoint, Month, Cat, MonthSum, Op, Orig, Pay, Position, Invoice, Debt,
    Mcc, Account, Forecast, Project, Row, Template, Client, WorkType, Months, Regular, Advisor,
    Choice, Model, Limit, Suggest, Chat, Said
);

impl fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Snapshot")
            .field("ops", &self.ops.len())
            .field("history", &self.history.len())
            .field("cats", &self.cats.len())
            .field("months", &self.months.len())
            .field("pays", &self.pays.len())
            .field("positions", &self.positions.len())
            .field("invoices", &self.invoices.len())
            .field("debts", &self.debts.len())
            .field("debts_back", &self.debts_back.len())
            .field("projects", &self.projects.len())
            .field("templates", &self.templates.len())
            .field("clients", &self.clients.len())
            .field("profiles", &self.profiles.len())
            .field("work_types", &self.work_types.len())
            .field("subs", &self.subs.len())
            .field("finds", &self.finds.len())
            .finish_non_exhaustive()
    }
}

/// Mac: сувора перевірка, маскування, байти для відправлення. `now` — поточний
/// час Mac, unix-секунди; `allow` — дозволи з Keychain.
pub fn prepare(json: &str, now: i64, allow: Allow) -> Result<Prepared, Error> {
    let input: Value = serde_json::from_str(json).map_err(|e| json_error(&e))?;
    check_version(&input)?;

    // Типовий розбір — із тексту, а не з `input`: так є рядок і стовпчик
    // помилки й не губляться повтори ключів.
    let mut extra = Vec::new();
    let mut de = serde_json::Deserializer::from_str(json);
    let mut snapshot: Snapshot = serde_ignored::deserialize(&mut de, |path| {
        if extra.len() < MAX_NAMED {
            extra.push(shown_path(&path));
        }
    })
    .map_err(|e| json_error(&e))?;
    check_parsed_version(&snapshot)?;
    if !extra.is_empty() {
        return Err(bad(format!("зайві поля: {}", extra.join(", "))));
    }

    let full = serde_json::to_value(&snapshot).map_err(|e| json_error(&e))?;
    check_shape(&input, &full, "")
        .map_err(|path| bad(format!("немає поля або не той вигляд: {}", shown(&path))))?;
    // Без дозволу розмови не їдуть зовсім, і хибне в них не лишить телефон без
    // решти даних.
    if !allow.ask {
        snapshot.advisor = None;
    }
    check_values(&snapshot, now)
        .map_err(|path| bad(format!("неприйнятне значення: {}", shown(&path))))?;

    mask_snapshot(&mut snapshot);
    snapshot.can_change = allow.change;
    snapshot.can_ask = allow.ask;
    let bytes = pack(&snapshot, MAX_SNAPSHOT)?;
    Ok(Prepared::raw(bytes))
}

/// Подробиці, без яких операція лишається собою: перші йдуть під ніж, коли
/// знімок завеликий. `id`, `sub` і `refund_of` тримаємо для списків і пошуку.
const DETAILS: [&str; 16] = [
    "mcc",
    "comment",
    "counter",
    "note",
    "memo",
    "memo_masked",
    "tag",
    "tag_key",
    "cashback",
    "commission",
    "balance",
    "in_op",
    "rate",
    "refunded_by",
    "pair",
    "manual",
];

/// Байти для телефона: без порожніх полів операцій (відсутнє `Option` телефон
/// читає як `None`, а знімок удвічі менший), а коли й так не вміщається в
/// `max` — без найдавніших розмов, а потім і без подробиць найдавніших днів.
/// Операцій не викидає.
fn pack(snapshot: &Snapshot, max: usize) -> Result<Vec<u8>, Error> {
    let mut value = serde_json::to_value(snapshot).map_err(|e| json_error(&e))?;
    for op in ops_of(&mut value) {
        if let Some(op) = op.as_object_mut() {
            op.retain(|key, v| !v.is_null() && !(key == "manual" && *v == Value::Bool(false)));
        }
    }
    let size = |v: &Value| {
        serde_json::to_vec(v)
            .map(|b| b.len())
            .map_err(|e| json_error(&e))
    };
    let mut total = size(&value)?;
    // Розмови поступаються першими: вони є й на Mac, а без подробиць операцій
    // телефон гірше показував би самі гроші.
    if let Some(advisor) = value.get_mut("advisor").and_then(Value::as_object_mut) {
        let mut dropped = 0;
        while total > max {
            let chats = advisor.get_mut("chats").and_then(Value::as_array_mut);
            let Some(chat) = chats.and_then(Vec::pop) else {
                break;
            };
            // Кому між розмовами не віднімаємо: `total` хіба трохи більший за справжній.
            total = total.saturating_sub(size(&chat)?);
            dropped += 1;
        }
        if let (Some(older), true) = (advisor.get_mut("older"), dropped > 0) {
            *older = Value::from(older.as_u64().unwrap_or(0).saturating_add(dropped));
            // Лічильник міг стати довшим.
            total = total.saturating_add(10);
        }
    }
    if total > max {
        // Замість `null` у `detail_from` стане дата: запас на неї.
        total = total.saturating_add(16);
        let ops = ops_of(&mut value);
        let dates: Vec<&str> = snapshot.ops.iter().map(|op| op.date.as_str()).collect();
        let mut cut = ops.len();
        // Цілими днями: інакше «подробиці до <дата>» брехало б про частину дня.
        while total > max && cut > 0 {
            let date = dates.get(cut - 1).copied();
            while cut > 0 && dates.get(cut - 1).copied() == date {
                cut -= 1;
                if let Some(op) = ops.get_mut(cut) {
                    let before = size(op)?;
                    if let Some(op) = op.as_object_mut() {
                        for key in DETAILS {
                            op.remove(key);
                        }
                    }
                    total = total.saturating_sub(before.saturating_sub(size(op)?));
                }
            }
        }
        let from = dates.get(cut.saturating_sub(1)).map(|d| (*d).to_string());
        if let (Some(root), Some(from)) = (value.as_object_mut(), from) {
            root.insert("detail_from".into(), Value::String(from));
        }
    }
    let bytes = serde_json::to_vec(&value).map_err(|e| json_error(&e))?;
    if bytes.len() > max {
        return Err(Error::TooLarge);
    }
    Ok(bytes)
}

fn ops_of(value: &mut Value) -> &mut [Value] {
    value
        .get_mut("ops")
        .and_then(Value::as_array_mut)
        .map_or(&mut [], Vec::as_mut_slice)
}

/// Телефон: зайві поля пропускає, щоб новіший Mac не зламав старішу апку.
pub fn read(bytes: &[u8]) -> Result<Snapshot, Error> {
    if bytes.len() > MAX_SNAPSHOT {
        return Err(Error::TooLarge);
    }
    let input: Value = serde_json::from_slice(bytes).map_err(|e| json_error(&e))?;
    check_version(&input)?;
    let snapshot: Snapshot = serde_json::from_slice(bytes).map_err(|e| json_error(&e))?;
    check_parsed_version(&snapshot)?;
    Ok(snapshot)
}

fn bad(why: String) -> Error {
    Error::BadSnapshot(why)
}

// Назва поля — теж чужий текст: ключем міг стати номер, токен чи мегабайтний
// рядок. Показуємо лише те, що схоже на назву поля, індекс або `?`.
fn shown_part(part: &str) -> String {
    let index = (1..=4).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
    let name = part.len() <= 24
        && part.starts_with(|c: char| c.is_ascii_lowercase())
        && part
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if index || part == "?" || name {
        mask(part)
    } else {
        "…".to_string()
    }
}

// Власні шляхи: лише назви з типів та індекси, тож крапка завжди ділить.
fn shown(path: &str) -> String {
    path.split('.')
        .map(shown_part)
        .collect::<Vec<_>>()
        .join(".")
}

// Шлях зайвого поля обходимо по ланках, а не ділимо рядок: інакше крапки в
// самому ключі дали б скільки завгодно «безпечних» частин.
fn shown_path(path: &Path) -> String {
    let (parent, part) = match path {
        Path::Root => return String::new(),
        Path::Seq { parent, index } => (parent, shown_part(&index.to_string())),
        Path::Map { parent, key } => (parent, shown_part(key)),
        Path::Some { parent }
        | Path::NewtypeStruct { parent }
        | Path::NewtypeVariant { parent } => (parent, "?".to_string()),
    };
    let parent = shown_path(parent);
    if parent.is_empty() {
        part
    } else {
        format!("{parent}.{part}")
    }
}

// Текст помилки serde_json цитує значення, тому назовні йде лише місце.
fn json_error(e: &serde_json::Error) -> Error {
    bad(format!("JSON, рядок {}, стовпчик {}", e.line(), e.column()))
}

// Версію дивимося до типового розбору: новіша схема має інші поля, і це
// «несумісна версія», а не «зіпсований знімок».
fn check_version(input: &Value) -> Result<(), Error> {
    match input.get("v").and_then(Value::as_u64) {
        Some(v) if v != u64::from(SNAP_V) => Err(Error::Version),
        _ => Ok(()),
    }
}

// Друга перевірка — вже розібраного: serde приймає структуру й масивом, а в
// ньому немає ключа «v», який дивиться `check_version`.
fn check_parsed_version(snapshot: &Snapshot) -> Result<(), Error> {
    if snapshot.v == SNAP_V {
        Ok(())
    } else {
        Err(Error::Version)
    }
}

/// Чи все, що є в типах, Mac сказав явно. Serde мовчки вважає пропущений
/// `Option` за `None`, тож одрук у JS став би «невідомо». Порівняння з
/// повторно записаним знімком не потребує списку полів, який можна забути
/// доповнити. Повертає шлях першої розбіжності.
fn check_shape(input: &Value, full: &Value, path: &str) -> Result<(), String> {
    let join = |part: &str| {
        if path.is_empty() {
            part.to_string()
        } else {
            format!("{path}.{part}")
        }
    };
    match (input, full) {
        (Value::Object(input), Value::Object(full)) => {
            for (key, value) in full {
                let next = join(key);
                match input.get(key) {
                    Some(given) => check_shape(given, value, &next)?,
                    None => return Err(next),
                }
            }
            Ok(())
        }
        (Value::Array(input), Value::Array(full)) => {
            for (i, (given, value)) in input.iter().zip(full).enumerate() {
                check_shape(given, value, &join(&i.to_string()))?;
            }
            Ok(())
        }
        // Serde приймає й масив замість об'єкта; за схемою це не знімок.
        _ if std::mem::discriminant(input) == std::mem::discriminant(full) => Ok(()),
        _ => Err(path.to_string()),
    }
}

/// Значення, яких не видно з типів. Повертає шлях поля.
fn check_values(s: &Snapshot, now: i64) -> Result<(), String> {
    fn need(ok: bool, path: impl FnOnce() -> String) -> Result<(), String> {
        if ok {
            Ok(())
        } else {
            Err(path())
        }
    }

    // Ловить мілісекунди з `Date.now()`, нуль і від'ємне.
    let times = MIN_TIME..=now.saturating_add(CLOCK_SLACK);
    need(times.contains(&s.made_at), || "made_at".into())?;
    for (name, at) in [
        ("mono", s.sources.mono),
        ("ibkr", s.sources.ibkr),
        ("binance", s.sources.binance),
        ("quotes", s.sources.quotes),
        ("fx", s.sources.fx),
    ] {
        need(at.is_none_or(|at| times.contains(&at)), || {
            format!("sources.{name}")
        })?;
    }
    // Від UTC−12 до UTC+14: поза цим поясів немає.
    need((-720..=840).contains(&s.utc_min), || "utc_min".into())?;
    need(is_ccy(&s.base.ccy), || "base.ccy".into())?;
    need(s.base.k > 0.0, || "base.k".into())?;
    need(s.rates.len() <= MAX_RATES, || "rates".into())?;
    for (i, r) in s.rates.iter().enumerate() {
        need(is_ccy(&r.ccy), || format!("rates.{i}.ccy"))?;
        need(!s.rates.iter().take(i).any(|p| p.ccy == r.ccy), || {
            format!("rates.{i}.ccy")
        })?;
        need(r.k > 0.0 && r.k.is_finite(), || format!("rates.{i}.k"))?;
    }
    need(is_month(&s.month.ym), || "month.ym".into())?;
    need(s.months.len() <= MAX_MONTHS, || "months".into())?;
    // Строго за спаданням і раніше поточного: телефон бере сусідній запис за
    // попередній місяць і не перевіряє цього сам.
    let mut later = s.month.ym.as_str();
    for (i, m) in s.months.iter().enumerate() {
        need(is_month(&m.ym) && m.ym.as_str() < later, || {
            format!("months.{i}.ym")
        })?;
        later = &m.ym;
    }
    need(s.ops.len() <= MAX_OPS, || "ops".into())?;
    for (i, p) in s.history.iter().enumerate() {
        need(is_date(&p.date), || format!("history.{i}.date"))?;
    }
    for (i, op) in s.ops.iter().enumerate() {
        need(is_date(&op.date), || format!("ops.{i}.date"))?;
        need(op.time.as_deref().is_none_or(is_time), || {
            format!("ops.{i}.time")
        })?;
        for (name, money) in [("orig", &op.orig), ("in_op", &op.in_op)] {
            if let Some(money) = money {
                need(is_ccy(&money.ccy), || format!("ops.{i}.{name}.ccy"))?;
                need(money.amount.is_finite(), || {
                    format!("ops.{i}.{name}.amount")
                })?;
            }
        }
        need(!op.memo_masked, || format!("ops.{i}.memo_masked"))?;
        for (name, id) in [
            ("id", &op.id),
            ("refund_of", &op.refund_of),
            ("refunded_by", &op.refunded_by),
            ("pair", &op.pair),
        ] {
            need(id.as_deref().is_none_or(is_id), || {
                format!("ops.{i}.{name}")
            })?;
        }
    }
    need(s.detail_from.is_none(), || "detail_from".into())?;
    need(s.mccs.len() <= MAX_MCCS, || "mccs".into())?;
    need(s.accounts.len() <= MAX_ACCOUNTS, || "accounts".into())?;
    for (i, a) in s.accounts.iter().enumerate() {
        need(is_ccy(&a.ccy), || format!("accounts.{i}.ccy"))?;
    }
    for (i, p) in s.pays.iter().enumerate() {
        need(is_date(&p.date), || format!("pays.{i}.date"))?;
    }
    for (i, inv) in s.invoices.iter().enumerate() {
        need(is_ccy(&inv.ccy), || format!("invoices.{i}.ccy"))?;
        need(inv.date.as_deref().is_none_or(is_date), || {
            format!("invoices.{i}.date")
        })?;
        need(inv.due.as_deref().is_none_or(is_date), || {
            format!("invoices.{i}.due")
        })?;
        need(inv.paid.as_deref().is_none_or(is_date), || {
            format!("invoices.{i}.paid")
        })?;
        need(inv.project.as_deref().is_none_or(is_ref), || {
            format!("invoices.{i}.project")
        })?;
        need(inv.masked.is_empty(), || format!("invoices.{i}.masked"))?;
    }
    for (name, list) in [("debts", &s.debts), ("debts_back", &s.debts_back)] {
        for (i, d) in list.iter().enumerate() {
            need(d.date.as_deref().is_none_or(is_date), || {
                format!("{name}.{i}.date")
            })?;
            need(d.key.as_deref().is_none_or(is_mark), || {
                format!("{name}.{i}.key")
            })?;
            let known = |n: u32| usize::try_from(n).is_ok_and(|n| n < s.ops.len());
            need(d.op.is_none_or(known), || format!("{name}.{i}.op"))?;
            need(d.masked.is_empty(), || format!("{name}.{i}.masked"))?;
        }
    }
    if let Some(edit) = &s.edit {
        check_edit(edit)?;
    }
    if let Some(advisor) = &s.advisor {
        check_advisor(advisor, now)?;
    }
    if let Some(fop) = &s.fop {
        check_fop(fop)?;
    }
    check_subs(s)?;
    if let Some(invest) = &s.invest {
        check_invest(invest)?;
    }
    need(s.positions.len() <= MAX_POSITIONS, || "positions".into())?;
    for (i, p) in s.positions.iter().enumerate() {
        if let Some(card) = &p.card {
            check_card(card, &format!("positions.{i}.card"))?;
        }
    }
    check_estimates(s)
}

/// Те з «Порадника», що не маскується. Повертає шлях поля.
fn check_advisor(a: &Advisor, now: i64) -> Result<(), String> {
    fn need(ok: bool, path: impl FnOnce() -> String) -> Result<(), String> {
        if ok {
            Ok(())
        } else {
            Err(path())
        }
    }
    let times = MIN_TIME..=now.saturating_add(CLOCK_SLACK);
    // Ліміт скидається в майбутньому: тижневий — за кілька днів, із запасом рік.
    let ahead = MIN_TIME..=now.saturating_add(366 * CLOCK_SLACK);
    for (i, l) in a.limits.iter().enumerate() {
        need(l.until.is_none_or(|at| ahead.contains(&at)), || {
            format!("advisor.limits.{i}.until")
        })?;
    }
    for (i, c) in a.chats.iter().enumerate() {
        let at = format!("advisor.chats.{i}");
        need(is_chat(&c.id), || format!("{at}.id"))?;
        need(times.contains(&c.at), || format!("{at}.at"))?;
        need(c.live.as_deref().is_none_or(is_question), || {
            format!("{at}.live")
        })?;
        need(is_word(&c.by), || format!("{at}.by"))?;
    }
    need(is_word(&a.by), || "advisor.by".into())?;
    for (i, c) in a.choices.iter().enumerate() {
        let at = format!("advisor.choices.{i}");
        need(is_word(&c.by), || format!("{at}.by"))?;
        need(is_model(&c.model), || format!("{at}.model"))?;
        need(is_word(&c.effort), || format!("{at}.effort"))?;
        for (i, m) in c.models.iter().enumerate() {
            let at = format!("{at}.models.{i}");
            need(is_model(&m.id), || format!("{at}.id"))?;
            need(m.efforts.iter().all(|e| is_word(e)), || {
                format!("{at}.efforts")
            })?;
        }
    }
    Ok(())
}

/// `id` моделі: у локальних це довільна назва файла.
pub(crate) fn is_model(s: &str) -> bool {
    (1..=MAX_MODEL).contains(&s.len()) && !s.chars().any(forbidden)
}

/// Спосіб чи рівень effort. Не перелік: новий рівень на Mac не мусить лишити
/// старшу апку без даних.
pub(crate) fn is_word(s: &str) -> bool {
    (1..=16).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase())
}

/// Номер розмови: той самий вигляд, що приймає питання.
pub(crate) fn is_chat(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Номер питання: 16 байтів малими hex.
fn is_question(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Календар і підписки. Повертає шлях поля.
fn check_subs(s: &Snapshot) -> Result<(), String> {
    fn need(ok: bool, path: impl FnOnce() -> String) -> Result<(), String> {
        if ok {
            Ok(())
        } else {
            Err(path())
        }
    }
    if let Some(c) = &s.calendar {
        // Телефон гортає від краю до краю: навиворіт гортати було б нікуди.
        need(
            is_month(&c.from) && is_month(&c.to) && c.from <= c.to,
            || "calendar".into(),
        )?;
    }
    let off = s.subs_off.as_deref().unwrap_or_default();
    for (list, name) in [
        (&s.subs[..], "subs"),
        (&s.finds, "finds"),
        (off, "subs_off"),
    ] {
        need(list.len() <= MAX_SUBS, || name.into())?;
        for (i, r) in list.iter().enumerate() {
            let at = format!("{name}.{i}");
            need(is_mark(&r.key), || format!("{at}.key"))?;
            need(r.mark.as_deref().is_none_or(is_mark), || {
                format!("{at}.mark")
            })?;
            need(r.masked.is_empty(), || format!("{at}.masked"))?;
            need(r.orig.as_ref().is_none_or(|o| is_ccy(&o.ccy)), || {
                format!("{at}.orig.ccy")
            })?;
            need(r.last.as_deref().is_none_or(is_date), || {
                format!("{at}.last")
            })?;
            need(r.next.as_deref().is_none_or(is_date), || {
                format!("{at}.next")
            })?;
            // Зростання — заразом і без повторів.
            let known = |n: &u32| usize::try_from(*n).is_ok_and(|n| n < s.ops.len());
            need(
                r.ops.iter().all(known) && r.ops.is_sorted_by(|a, b| a < b),
                || format!("{at}.ops"),
            )?;
        }
    }
    Ok(())
}

/// Кошториси й усе для рахунку. Повертає шлях поля.
fn check_estimates(s: &Snapshot) -> Result<(), String> {
    fn need(ok: bool, path: impl FnOnce() -> String) -> Result<(), String> {
        if ok {
            Ok(())
        } else {
            Err(path())
        }
    }
    fn finite(at: &str, values: &[(&str, f64)]) -> Result<(), String> {
        for (name, v) in values {
            need(v.is_finite(), || format!("{at}.{name}"))?;
        }
        Ok(())
    }
    fn rows(at: &str, rows: &[Row]) -> Result<(), String> {
        need(rows.len() <= MAX_ROWS, || format!("{at}.rows"))?;
        for (i, r) in rows.iter().enumerate() {
            let at = format!("{at}.rows.{i}");
            need(r.id.as_deref().is_none_or(is_ref), || format!("{at}.id"))?;
            need(is_kind(&r.kind), || format!("{at}.kind"))?;
            finite(
                &at,
                &[
                    ("rate", r.rate),
                    ("days", r.days),
                    ("ot", r.ot),
                    ("ind", r.ind),
                ],
            )?;
            need(r.masked.is_empty(), || format!("{at}.masked"))?;
        }
        Ok(())
    }

    // Дозвіл і позначки маски ставить лише `prepare()`: від вебвʼю вони —
    // або помилка, або спроба видати себе за Rust.
    need(!s.can_change, || "can_change".into())?;
    need(!s.can_ask, || "can_ask".into())?;
    need(s.projects.len() <= MAX_PROJECTS, || "projects".into())?;
    for (i, p) in s.projects.iter().enumerate() {
        let at = format!("projects.{i}");
        need(p.id.as_deref().is_none_or(is_ref), || format!("{at}.id"))?;
        need(is_mark(&p.mark), || format!("{at}.mark"))?;
        let known = |c: u32| usize::try_from(c).is_ok_and(|c| c < s.clients.len());
        need(p.client_at.is_none_or(known), || format!("{at}.client_at"))?;
        need(p.paid.as_deref().is_none_or(is_date), || {
            format!("{at}.paid")
        })?;
        finite(
            &at,
            &[
                ("rate", p.rate),
                ("tax", p.tax),
                ("usd", p.usd),
                ("net", p.net),
                ("taxed", p.taxed),
                ("uah", p.uah),
                ("days", p.days),
            ],
        )?;
        need(p.open.len() <= MAX_OPEN, || format!("{at}.open"))?;
        need(p.masked.is_empty(), || format!("{at}.masked"))?;
        rows(&at, &p.rows)?;
    }
    need(s.templates.len() <= MAX_TEMPLATES, || "templates".into())?;
    for (i, t) in s.templates.iter().enumerate() {
        let at = format!("templates.{i}");
        finite(&at, &[("rate", t.rate), ("tax", t.tax), ("usd", t.usd)])?;
        need(t.masked.is_empty(), || format!("{at}.masked"))?;
        rows(&at, &t.rows)?;
    }
    need(s.clients.len() <= MAX_CLIENTS, || "clients".into())?;
    for (i, c) in s.clients.iter().enumerate() {
        need(c.masked.is_empty(), || format!("clients.{i}.masked"))?;
    }
    need(s.profiles.len() <= MAX_PROFILES, || "profiles".into())?;
    need(s.work_types.len() <= MAX_WORK_TYPES, || "work_types".into())?;
    for (i, t) in s.work_types.iter().enumerate() {
        need(is_kind(&t.key), || format!("work_types.{i}.key"))?;
        need((1..=8).contains(&t.slot), || format!("work_types.{i}.slot"))?;
    }
    Ok(())
}

// Лише ASCII-цифри: `str::parse` прийняв би й «+2».
fn number(digits: &[u8]) -> Option<u32> {
    digits.iter().try_fold(0u32, |n, b| {
        b.is_ascii_digit().then(|| n * 10 + u32::from(b - b'0'))
    })
}

/// Ідентифікатор операції: вузький набір символів і без 13+ цифр підряд, бо
/// його не маскують.
pub(crate) fn is_id(s: &str) -> bool {
    let mut digits = 0;
    (1..=64).contains(&s.len())
        && s.bytes().all(|b| {
            digits = if b.is_ascii_digit() { digits + 1 } else { 0 };
            digits < 13 && (b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}

/// Номер проєкту чи рядка. Mac робить їх із `Date.now()` (13 цифр підряд), тож
/// сам `is_id` відхилив би весь знімок.
fn is_ref(s: &str) -> bool {
    is_id(s) || is_stamped(s)
}

/// Мала літера, `1` і ще 12 цифр, далі лічильник рядка. Карток із 13–16 цифр, що
/// починаються з 1, немає, тому такий номер без маски безпечний.
fn is_stamped(s: &str) -> bool {
    let [letter, b'1', rest @ ..] = s.as_bytes() else {
        return false;
    };
    let Some((stamp, tail)) = rest.split_at_checked(12) else {
        return false;
    };
    let digits = |d: &[u8]| d.iter().all(u8::is_ascii_digit);
    let tail = match tail {
        [b'_', n @ ..] => !n.is_empty() && n.len() <= 3 && digits(n),
        n => n.len() <= 3 && digits(n),
    };
    letter.is_ascii_lowercase() && digits(stamp) && tail
}

/// Ключ типу робіт: його теж не маскують, бо телефон повертає його як є. Тут
/// дозволено пробіли, тож цифри рахуємо всі разом: картку пишуть четвірками.
fn is_kind(s: &str) -> bool {
    let plain = (1..=MAX_KIND).contains(&s.chars().count())
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-'))
        && s.chars().filter(|c| c.is_numeric()).count() < 13;
    plain || is_stamped(s)
}

/// Відбиток `pjMark()`: 16 малих шістнадцяткових знаків.
fn is_mark(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `РРРР-ММ-ДД`, і такий день справді є в календарі.
pub(crate) fn is_date(s: &str) -> bool {
    let [y1, y2, y3, y4, b'-', m1, m2, b'-', d1, d2] = *s.as_bytes() else {
        return false;
    };
    let (Some(year), Some(month), Some(day)) = (
        number(&[y1, y2, y3, y4]),
        number(&[m1, m2]),
        number(&[d1, d2]),
    ) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=last).contains(&day)
}

/// `РРРР-ММ`.
pub(crate) fn is_month(s: &str) -> bool {
    let [y1, y2, y3, y4, b'-', m1, m2] = *s.as_bytes() else {
        return false;
    };
    number(&[y1, y2, y3, y4]).is_some() && number(&[m1, m2]).is_some_and(|m| (1..=12).contains(&m))
}

/// `ГГ:ХХ`.
pub(crate) fn is_time(s: &str) -> bool {
    let [h1, h2, b':', m1, m2] = *s.as_bytes() else {
        return false;
    };
    number(&[h1, h2]).is_some_and(|h| h < 24) && number(&[m1, m2]).is_some_and(|m| m < 60)
}

pub(crate) fn is_ccy(s: &str) -> bool {
    s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase())
}

/// Перевірений і замаскований знімок, готовий до відправлення.
#[derive(Clone)]
pub struct Prepared(Arc<Vec<u8>>);

impl Prepared {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Не публічний навмисно: інакше сервер зміг би відправити неперевірений
    /// JSON, і маскування трималося б лише на пам'яті того, хто пише сервер.
    pub(crate) fn raw(bytes: Vec<u8>) -> Self {
        Prepared(Arc::new(bytes))
    }
}
