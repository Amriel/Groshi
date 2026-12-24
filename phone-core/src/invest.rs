//! «Інвестиції» у знімку: типи й перевірка. Рахує все Mac (`phoneInv()` у шаблоні).
//!
//! Суми в гривні, ціни — у валюті папера, відсотки — числом: 12.5 означає 12,5 %.

use serde::{Deserialize, Serialize};

use crate::snapshot::{is_ccy, is_date, is_month, is_time};

/// Днів вартості: сорок років щодня; більше — помилка.
const MAX_DAYS: usize = 15_000;
/// Точок графіка: рік денних цін або день пʼятихвилинних.
const MAX_POINTS: usize = 600;
const MAX_DEALS: usize = 5_000;
/// Решта списків: вікна, роки, папери, країни.
const MAX_LIST: usize = 1_000;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Invest {
    /// Папери й крипта окремо, як на Mac.
    pub sec: f64,
    pub cry: f64,
    /// `None` — жодної позиції з ціною входу.
    pub cost: Option<Cost>,
    /// Дивіденди за 12 місяців.
    pub div12: f64,
    pub div12_n: u32,
    /// Вартість паперів за днями; пусто — звіт без історії.
    pub nav: Vec<NavDay>,
    pub marks: Vec<NavMark>,
    pub windows: Vec<NavWindow>,
    /// Прибуток за весь час: ріст паперів і курс долара.
    pub split: Option<Split>,
    /// З чим порівнюємо: назва.
    pub bench: String,
    /// Рух за останній торговий день; `None` — Mac іще не має цін.
    pub day: Option<Day>,
    pub divs: Vec<DivWindow>,
    /// Місяці підряд, старіші перші; вікна `divs` — їхній хвіст.
    pub div_months: Vec<DivMonth>,
    pub div_next: Vec<DivNext>,
    /// За оголошеними ставками на рік; 0 — невідомо.
    pub div_year: f64,
    pub by_pos: Vec<Slice>,
    pub by_sect: Vec<Slice>,
    pub by_ctry: Vec<Slice>,
    pub by_ccy: Vec<Slice>,
    /// Кроки до цільових часток; `None` — цілей немає, порожньо — вже в межах.
    pub plan: Option<Vec<Step>>,
    /// Новіші роки перші.
    pub taxes: Vec<TaxYear>,
    pub realized: Vec<YearSum>,
    pub deals_won: u32,
    pub deals_all: u32,
    pub goal: Option<Goal>,
    pub watch: Vec<Watch>,
    pub plats: Vec<Plat>,
    /// Вартість крипти за днями.
    pub cry_nav: Vec<CryDay>,
    pub coins: f64,
    pub stables: f64,
    /// Попередження розбору звіту.
    pub warn: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Cost {
    pub invested: f64,
    pub gain: f64,
    pub pct: f64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct NavDay {
    pub date: String,
    pub value: f64,
    /// Внески мінус зняття від початку ряду. Чистий дохід вікна — різниця
    /// вартості мінус різниця цього числа.
    pub flow: f64,
}

/// Мої угоди дня `nav[at]`: тикери.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct NavMark {
    pub at: u32,
    pub buy: Vec<String>,
    pub sell: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Window {
    #[serde(rename = "30")]
    Month,
    #[serde(rename = "91")]
    Quarter,
    #[serde(rename = "182")]
    Half,
    #[serde(rename = "ytd")]
    ThisYear,
    #[serde(rename = "365")]
    Year,
    #[serde(rename = "all")]
    All,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct NavWindow {
    pub per: Window,
    /// Перший день вікна в `nav`; останній — завжди кінець ряду.
    pub from: u32,
    /// Внески мінус зняття за вікно.
    pub net: f64,
    pub profit: f64,
    pub twr: Option<f64>,
    pub ann: Option<f64>,
    pub xirr: Option<f64>,
    pub bench: Option<f64>,
    /// Найбільша просадка, відʼємна.
    pub drop: Option<f64>,
    pub sharpe: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Split {
    pub papers: f64,
    pub fx: f64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Day {
    pub date: String,
    /// Коли взято ціни.
    pub at: Option<i64>,
    /// Учорашня вартість.
    pub base: f64,
    pub change: f64,
    pub bench: Option<f64>,
    pub points: Vec<DayPoint>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct DayPoint {
    pub time: String,
    pub value: f64,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum DivSpan {
    #[serde(rename = "6")]
    Half,
    #[serde(rename = "12")]
    Year,
    #[serde(rename = "24")]
    TwoYears,
    #[serde(rename = "all")]
    All,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct DivWindow {
    pub per: DivSpan,
    /// Скільки останніх місяців `div_months`.
    pub months: u32,
    pub total: f64,
    pub tax: f64,
    /// Річних на вкладене; коротшому за рік вікну немає.
    pub on_cost: Option<f64>,
    pub who: Vec<DivPayer>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct DivPayer {
    pub symbol: String,
    pub sum: f64,
    pub n: u32,
    /// До нинішньої вартості позиції.
    pub pct: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct DivMonth {
    pub ym: String,
    pub sum: f64,
    pub who: Vec<DivPaid>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct DivPaid {
    pub symbol: String,
    pub amount: f64,
    pub ccy: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct DivNext {
    pub symbol: String,
    pub date: String,
    /// Дата — екс-дивідендна, а не виплати.
    pub ex: bool,
    pub amount: f64,
    pub ccy: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Slice {
    pub name: String,
    pub sum: f64,
    pub pct: f64,
    /// Цільова частка; лише в `by_pos`.
    pub target: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Step {
    pub symbol: String,
    /// Додатна — докупити.
    pub sum: f64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct TaxYear {
    pub year: u16,
    pub divs: f64,
    pub divs_n: u32,
    pub div_pdfo: f64,
    pub div_vz: f64,
    /// Утримано за кордоном.
    pub held: f64,
    pub result: f64,
    pub sells_n: u32,
    pub inv_pdfo: f64,
    pub inv_vz: f64,
    pub fees: f64,
    pub total: f64,
    /// Скільки разів замість курсу НБУ взято сьогоднішній.
    pub no_rate: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct YearSum {
    pub year: u16,
    pub sum: f64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Goal {
    pub target: f64,
    pub monthly: f64,
    pub rate: f64,
    pub infl: f64,
    /// Частка зробленого, до 100.
    pub done: f64,
    pub when: GoalWhen,
    /// Місяць, коли вийде, і скільки місяців лишилось; лише для `At`.
    pub ym: Option<String>,
    pub months: Option<f64>,
    /// Реальна дохідність, % на рік.
    pub real: f64,
    /// Капітал у сьогоднішніх грошах за роками; перший — `from`.
    pub from: u16,
    pub series: Vec<f64>,
    /// Витрати за місяць і капітал, 4 % якого їх покривають; `None` — витрат не видно.
    pub spend: Option<f64>,
    pub fi: Option<f64>,
    /// Рік, коли капітал дійде до `fi`.
    pub fi_year: Option<u16>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum GoalWhen {
    Done,
    At,
    Never,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Watch {
    pub symbol: String,
    pub name: String,
    pub price: Option<f64>,
    pub ccy: String,
    pub day_pct: Option<f64>,
    pub target: Option<f64>,
    /// Скільки ціна вища за цільову; ≤ 0 — уже там.
    pub gap: Option<f64>,
    pub low: Option<f64>,
    pub high: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Plat {
    pub name: String,
    pub on: bool,
    pub sum: f64,
    pub pct: f64,
    pub at: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct CryDay {
    pub date: String,
    pub value: f64,
}

/// Картка позиції: те, чого не видно в рядку списку.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Card {
    pub kind: Kind,
    pub crypto: bool,
    pub qty: Option<f64>,
    pub price: Option<f64>,
    pub ccy: String,
    /// Середня ціна входу.
    pub avg: Option<f64>,
    /// Прибуток у гривні.
    pub gain: Option<f64>,
    /// Частка серед паперів або серед крипти.
    pub part: Option<f64>,
    pub buys: u32,
    pub bought: f64,
    pub sells: u32,
    pub sold: f64,
    pub realized: f64,
    pub divs: f64,
    pub div_tax: f64,
    pub div_pct: Option<f64>,
    pub thesis: Option<String>,
    pub quote: Option<Quote>,
    /// Журнал брокера, новіші перші.
    pub deals: Vec<Deal>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Stock,
    Etf,
    Crypto,
    Cash,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Quote {
    pub ccy: String,
    pub price: f64,
    pub dates: Vec<String>,
    pub closes: Vec<f64>,
    pub spans: Vec<Span>,
    pub marks: Vec<DealMark>,
    pub prev: Option<f64>,
    pub day_low: Option<f64>,
    pub day_high: Option<f64>,
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub volume: Option<f64>,
    pub pe: Option<f64>,
    /// Капіталізація у валюті котирування.
    pub cap: Option<f64>,
    pub eps: Option<f64>,
    /// Дивіденди на акцію за рік.
    pub div_rate: Option<f64>,
    pub div_pct: Option<f64>,
    /// Дивіденди до моєї ціни входу.
    pub div_on_cost: Option<f64>,
    pub pay: Option<String>,
    pub pay_ex: bool,
}

/// Відрізок графіка ціни: від точки `from` до кінця.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Span {
    pub per: SpanPer,
    pub from: u32,
    pub pct: f64,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpanPer {
    #[serde(rename = "1mo")]
    Month,
    #[serde(rename = "6mo")]
    Half,
    #[serde(rename = "1y")]
    Year,
}

/// Мої угоди на графіку ціни: кількість і середня ціна дня.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct DealMark {
    pub at: u32,
    pub buy: Option<f64>,
    pub buy_price: Option<f64>,
    pub sell: Option<f64>,
    pub sell_price: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Deal {
    pub kind: DealKind,
    pub date: String,
    pub qty: Option<f64>,
    pub price: Option<f64>,
    /// Зі знаком руху грошей: купівля відʼємна, сторно дивіденду теж.
    pub amount: Option<f64>,
    pub ccy: String,
    /// Результат продажу у валюті угоди.
    pub result: Option<f64>,
    pub note: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum DealKind {
    Buy,
    Sell,
    Div,
    Tax,
    Fee,
    Deposit,
    Withdraw,
    Interest,
}

fn need(ok: bool, path: impl FnOnce() -> String) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(path())
    }
}

/// Чи вказує місце на елемент списку такої довжини.
fn inside(at: u32, len: usize) -> bool {
    usize::try_from(at).is_ok_and(|at| at < len)
}

/// Телефон ділить графік за датами й місцями: непослідовні дали б криву навиворіт.
pub(crate) fn check_invest(v: &Invest) -> Result<(), String> {
    let at = |name: &str| format!("invest.{name}");
    let days = v.nav.len();
    need(
        days <= MAX_DAYS
            && v.nav.iter().all(|d| is_date(&d.date))
            && v.nav.is_sorted_by(|a, b| a.date <= b.date),
        || at("nav"),
    )?;
    need(
        v.marks.iter().all(|m| inside(m.at, days)) && v.marks.is_sorted_by(|a, b| a.at < b.at),
        || at("marks"),
    )?;
    need(
        v.windows.len() <= 6 && v.windows.iter().all(|w| inside(w.from, days)),
        || at("windows"),
    )?;
    if let Some(d) = &v.day {
        need(is_date(&d.date), || at("day.date"))?;
        need(
            d.points.len() <= MAX_POINTS && d.points.iter().all(|p| is_time(&p.time)),
            || at("day.points"),
        )?;
    }
    need(
        v.div_months.len() <= MAX_LIST
            && v.div_months.iter().all(|m| is_month(&m.ym))
            && v.div_months.is_sorted_by(|a, b| a.ym < b.ym),
        || at("div_months"),
    )?;
    need(
        v.divs.iter().all(|w| {
            usize::try_from(w.months).is_ok_and(|n| n <= v.div_months.len())
                && w.who.len() <= MAX_LIST
        }),
        || at("divs"),
    )?;
    need(
        v.div_months
            .iter()
            .flat_map(|m| &m.who)
            .all(|p| is_ccy(&p.ccy)),
        || at("div_months.ccy"),
    )?;
    need(
        v.div_next
            .iter()
            .all(|n| is_date(&n.date) && is_ccy(&n.ccy)),
        || at("div_next"),
    )?;
    for (name, list) in [
        ("by_pos", &v.by_pos),
        ("by_sect", &v.by_sect),
        ("by_ctry", &v.by_ctry),
        ("by_ccy", &v.by_ccy),
    ] {
        need(list.len() <= MAX_LIST, || at(name))?;
    }
    need(v.taxes.len() <= 100 && v.realized.len() <= 100, || {
        at("taxes")
    })?;
    if let Some(g) = &v.goal {
        need(g.ym.as_deref().is_none_or(is_month), || at("goal.ym"))?;
        need(g.series.len() <= 100, || at("goal.series"))?;
    }
    need(
        v.watch.len() <= MAX_LIST && v.watch.iter().all(|w| is_ccy(&w.ccy)),
        || at("watch"),
    )?;
    need(v.plats.len() <= 10, || at("plats"))?;
    need(
        v.cry_nav.len() <= MAX_DAYS
            && v.cry_nav.iter().all(|d| is_date(&d.date))
            && v.cry_nav.is_sorted_by(|a, b| a.date <= b.date),
        || at("cry_nav"),
    )?;
    need(v.warn.len() <= MAX_LIST, || at("warn"))
}

pub(crate) fn check_card(c: &Card, at: &str) -> Result<(), String> {
    need(is_ccy(&c.ccy), || format!("{at}.ccy"))?;
    need(c.deals.len() <= MAX_DEALS, || format!("{at}.deals"))?;
    need(
        c.deals.iter().all(|d| is_date(&d.date) && is_ccy(&d.ccy)),
        || format!("{at}.deals"),
    )?;
    let Some(q) = &c.quote else { return Ok(()) };
    let n = q.dates.len();
    need(is_ccy(&q.ccy), || format!("{at}.quote.ccy"))?;
    need(
        n <= MAX_POINTS
            && n == q.closes.len()
            && q.dates.iter().all(|d| is_date(d))
            && q.dates.is_sorted(),
        || format!("{at}.quote.dates"),
    )?;
    need(q.spans.iter().all(|s| inside(s.from, n)), || {
        format!("{at}.quote.spans")
    })?;
    need(q.marks.iter().all(|m| inside(m.at, n)), || {
        format!("{at}.quote.marks")
    })?;
    need(q.pay.as_deref().is_none_or(is_date), || {
        format!("{at}.quote.pay")
    })
}
