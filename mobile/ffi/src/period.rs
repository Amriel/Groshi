//! Вибраний період: межі, суми, назви, календар і відбір операцій.
//!
//! Правила меж — `periodRange()` і `prevPeriod()` на Mac: інакше «3 місяці» на
//! телефоні й на Mac були б різними числами.

use std::collections::HashMap;

use phone_core::{Op, OpKind};

use crate::ledger::home::{self, MonthCard};
use crate::ledger::{ops, subs, Ledger, View};
use crate::money::{phrase, Phrase};
use crate::when::{days_word, plural, with_year, Date, Month};

#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum Period {
    Month { ym: String },
    Three,
    Half,
    Year,
    All,
    Custom { from: String, to: String },
}

#[derive(uniffi::Record)]
pub struct Bounds {
    pub from: String,
    pub to: String,
}

#[derive(uniffi::Record)]
pub struct OpsSum {
    pub title: Phrase,
    pub count: String,
}

/// Стільки операцій показує розгорнутий рядок на Mac (`OV_CAP`).
const CAP: usize = 25;

#[derive(uniffi::Record)]
pub struct Brief {
    pub rows: Vec<ops::OpRow>,
    /// «Показати всі 40 операцій»; `None` — показано все.
    pub more: Option<String>,
}

/// Дні й підсумок одним відбором: два виклики могли б розійтися.
#[derive(uniffi::Record)]
pub struct OpsList {
    pub days: Vec<ops::OpDay>,
    pub sum: OpsSum,
}

#[derive(uniffi::Record)]
pub struct CalMonth {
    pub ym: String,
    pub title: String,
    /// Порожніх клітинок до першого числа; тиждень починається з понеділка.
    pub lead: u32,
    pub days: Vec<CalDay>,
    pub prev: Option<String>,
    pub next: Option<String>,
}

#[derive(uniffi::Record)]
pub struct CalDay {
    pub iso: String,
    pub n: u32,
    /// Чи є день у межах історії операцій.
    pub on: bool,
    /// День знімка за Mac: Swift дат не порівнює з «зараз».
    pub today: bool,
    /// Витрати дня 0…1 від найдорожчого.
    pub level: f64,
    pub spoken: String,
}

#[derive(uniffi::Record)]
pub struct CalYear {
    pub title: String,
    pub months: Vec<CalPick>,
}

#[derive(uniffi::Record)]
pub struct CalPick {
    pub ym: String,
    pub short: String,
    pub on: bool,
}

/// Днів у місяці не більше, ніж є: `Date::parse` пропускає й 31 лютого.
fn real(s: &str) -> Option<Date> {
    Date::parse(s).filter(|d| d.d <= d.month().len())
}

pub(crate) fn iso(d: Date) -> String {
    format!("{}-{:02}", d.month().key(), d.d)
}

fn first_day(m: Month) -> Date {
    Date {
        y: m.y,
        m: m.m,
        d: 1,
    }
}

fn last_day(m: Month) -> Date {
    Date {
        y: m.y,
        m: m.m,
        d: m.len(),
    }
}

fn months_back(mut m: Month, back: u32) -> Month {
    for _ in 0..back {
        m = m.prev();
    }
    m
}

fn add_days(d: Date, n: i64) -> Date {
    Date::from_days(d.days() + n)
}

/// Межі історії знімка.
pub(crate) struct History {
    /// Найдавніша операція: раніше за неї в `ops` порожньо.
    pub(crate) first_op: Option<Date>,
    /// Початок «Весь час»: коли Mac обрізав найдавніші операції, місяці
    /// сягають далі за них.
    pub(crate) start: Date,
    /// Остання операція — від неї відлічуються відрізки (`DMAX` на Mac).
    pub(crate) last: Date,
}

impl History {
    pub(crate) fn of(l: &Ledger) -> History {
        let dates = || l.snap.ops.iter().filter_map(|o| real(&o.date));
        let made = l.made_day();
        let first_op = dates().min();
        let last = dates().max().unwrap_or(made);
        let oldest = l
            .snap
            .months
            .iter()
            .filter_map(|m| Month::parse(&m.ym))
            .min();
        let start = match (first_op, oldest) {
            (Some(op), Some(m)) if m < op.month() => first_day(m),
            (Some(op), _) => op,
            (None, Some(m)) => first_day(m),
            (None, None) => made,
        };
        History {
            first_op,
            start,
            last,
        }
    }
}

/// `None` — кривий `ym` чи дата.
pub(crate) fn range(l: &Ledger, h: &History, p: &Period) -> Option<(Date, Date)> {
    let back = |n| (first_day(months_back(h.last.month(), n)), h.last);
    Some(match p {
        Period::Month { ym } => {
            let m = Month::parse(ym)?;
            let made = l.made_day();
            // Поточний місяць ще не скінчився: кінець — день знімка.
            let to = if m == made.month() { made } else { last_day(m) };
            (first_day(m), to)
        }
        Period::Three => back(2),
        Period::Half => back(5),
        Period::Year => back(11),
        Period::All => (h.start, h.last),
        Period::Custom { from, to } => {
            let first = h.first_op.unwrap_or(h.last);
            let clip = |d: Date| d.clamp(first, h.last);
            let (a, b) = (clip(real(from)?), clip(real(to)?));
            (a.min(b), a.max(b))
        }
    })
}

/// Відрізок для порівняння (`prevRange` і гілка `custom` у `prevPeriod`):
/// той самий шматок календаря, а не весь попередній період.
pub(crate) fn prev_bounds(p: &Period, from: Date, to: Date) -> Option<(Date, Date)> {
    let months = match p {
        Period::All => return None,
        Period::Custom { .. } => {
            let len = to.days() - from.days() + 1;
            let end = add_days(from, -1);
            return Some((add_days(end, -(len - 1)), end));
        }
        Period::Month { .. } => 1,
        Period::Three => 3,
        Period::Half => 6,
        Period::Year => 12,
    };
    let end = to.month();
    let target = months_back(end, months);
    // Останнє число лишається останнім: 31 серпня — проти 31 липня.
    let d = if to.d == end.len() {
        target.len()
    } else {
        to.d.min(target.len())
    };
    Some((
        first_day(months_back(end, 2 * months - 1)),
        Date {
            y: target.y,
            m: target.m,
            d,
        },
    ))
}

#[derive(Default)]
pub(crate) struct Totals<'a> {
    pub(crate) exp: f64,
    pub(crate) inc: f64,
    pub(crate) cats: HashMap<&'a str, f64>,
}

impl<'a> Totals<'a> {
    fn add(&mut self, op: &'a Op) {
        match op.kind {
            // Повернення додатне, тож віднімає витрату саме.
            OpKind::Spend | OpKind::Refund => {
                self.exp -= op.amount;
                *self.cats.entry(&op.cat).or_default() -= op.amount;
            }
            OpKind::Income => self.inc += op.amount,
            OpKind::Move => {}
        }
    }

    pub(crate) fn list(&self) -> Vec<phone_core::Cat> {
        let mut list: Vec<_> = self
            .cats
            .iter()
            .map(|(name, sum)| phone_core::Cat {
                name: (*name).to_string(),
                sum: *sum,
            })
            .collect();
        list.sort_by(|a, b| b.sum.total_cmp(&a.sum).then_with(|| a.name.cmp(&b.name)));
        list
    }
}

/// Повні місяці — з чисел Mac (вони правильні й там, де `ops` обрізані),
/// неповні краї — з операцій.
pub(crate) fn totals<'a>(l: &'a Ledger, h: &History, from: Date, to: Date) -> Totals<'a> {
    let mut t = Totals::default();
    let end = h.last.max(l.made_day());
    let (lo, hi) = (from.max(h.start), to.min(end));
    if lo > hi {
        return t;
    }
    let current = Month::parse(&l.snap.month.ym);
    let mut partial = Vec::new();
    let mut m = lo.month();
    while m <= hi.month() {
        let whole = lo <= first_day(m).max(h.start) && hi >= last_day(m).min(h.last);
        let ready = whole
            .then(|| {
                if current == Some(m) {
                    let month = &l.snap.month;
                    Some((month.exp, month.inc, &l.snap.cats))
                } else {
                    l.snap
                        .months
                        .iter()
                        .find(|s| Month::parse(&s.ym) == Some(m))
                        .map(|s| (s.exp, s.inc, &s.cats))
                }
            })
            .flatten();
        if let Some((exp, inc, cats)) = ready {
            t.exp += exp;
            t.inc += inc;
            for c in cats {
                *t.cats.entry(&c.name).or_default() += c.sum;
            }
        } else {
            partial.push((iso(lo.max(first_day(m))), iso(hi.min(last_day(m)))));
        }
        m = m.next();
    }
    if !partial.is_empty() {
        for op in &l.snap.ops {
            if partial.iter().any(|(a, b)| op.date >= *a && op.date <= *b) {
                t.add(op);
            }
        }
    }
    t
}

/// «3–17 лис», «28 жов — 3 лис», «28 гру 2025 — 3 січ 2026».
fn short_range(from: Date, to: Date, today: Date) -> String {
    let day = |d: Date| format!("{} {}", d.d, d.short_month());
    if from.y != to.y {
        return format!("{} {} — {} {}", day(from), from.y, day(to), to.y);
    }
    let text = if from == to {
        day(from)
    } else if from.m == to.m {
        format!("{}–{}", from.d, day(to))
    } else {
        format!("{} — {}", day(from), day(to))
    };
    with_year(&text, to.y, today)
}

fn card(l: &Ledger, v: &View, p: &Period, from: Date, to: Date, h: &History) -> MonthCard {
    let now = totals(l, h, from, to);
    let title = match p {
        Period::Month { .. } => from.month().with_year(from.month().title(), v.today),
        Period::All => "Увесь час".into(),
        // Заголовок на «3 місяці» мусить казати, які саме дні пораховано.
        _ => short_range(from, to, v.today),
    };
    // Неповну історію не порівнюємо.
    let before = prev_bounds(p, from, to)
        .filter(|(a, _)| h.first_op.is_some_and(|first| *a >= first))
        .map(|(a, b)| (a, b, totals(l, h, a, b).exp));
    let largest = before
        .map(|(_, _, exp)| exp.max(now.exp))
        .filter(|x| *x > 0.0);
    let pace = before.map(|(a, b, exp)| {
        let than = format!("за {}", short_range(a, b, v.today));
        home::compare(v, now.exp, exp, &than)
    });
    MonthCard {
        ym: match p {
            Period::Month { ym } => ym.clone(),
            _ => String::new(),
        },
        title,
        days: (!matches!(p, Period::Month { .. })).then(|| days_word(to.days() - from.days() + 1)),
        exp: v.money.plain(now.exp),
        inc: v.money.plain(now.inc),
        fill: largest.map(|x| home::ratio(now.exp, x)),
        mark: largest
            .zip(before)
            .map(|(x, (_, _, exp))| home::ratio(exp, x)),
        pace,
        cats: home::cats(v, &now.list()),
    }
}

/// Порожня картка: кривий ввід зі Swift не має ні падати, ні вигадувати.
fn nothing(v: &View) -> MonthCard {
    MonthCard {
        ym: String::new(),
        title: String::new(),
        days: None,
        exp: v.money.plain(0.0),
        inc: v.money.plain(0.0),
        fill: None,
        mark: None,
        pace: None,
        cats: Vec::new(),
    }
}

impl Ledger {
    /// Відбір запиту: період і назви, а з `counted` — ще й лише те, що входить у
    /// суму рядка «Огляду»: у категорії витрати й повернення, у мерчанта ще й
    /// надходження. Рух коштів — ніколи. Одне правило для `brief` і `ops`.
    fn kept<'a>(&'a self, query: &'a ops::OpsQuery) -> impl Fn(usize, &Op) -> bool + 'a {
        let named = self.named(query);
        let income = query.merchant.is_some() || (query.cat.is_none() && query.sub.is_none());
        // `None` — відбору за підпискою немає.
        let places = query.regular.as_ref().map(|key| subs::places(self, key));
        move |i: usize, op: &Op| {
            named(op)
                && places
                    .is_none_or(|p| u32::try_from(i).is_ok_and(|i| p.binary_search(&i).is_ok()))
                && (!query.counted
                    || match op.kind {
                        OpKind::Spend | OpKind::Refund => true,
                        OpKind::Income => income,
                        OpKind::Move => false,
                    })
        }
    }

    /// Відбір запиту за періодом і назвами.
    fn named<'a>(&self, query: &'a ops::OpsQuery) -> impl Fn(&Op) -> bool + 'a {
        let within = match (
            &query.period,
            range(self, &History::of(self), &query.period),
        ) {
            // «Весь час» не відсікає нічого.
            (Period::All, _) => Some(None),
            (_, Some((a, b))) => Some(Some((iso(a), iso(b)))),
            (_, None) => None,
        };
        move |op: &Op| {
            within.as_ref().is_some_and(|w| {
                w.as_ref()
                    .is_none_or(|(a, b)| op.date >= *a && op.date <= *b)
            }) && query.cat.as_ref().is_none_or(|c| op.cat == *c)
                && query
                    .sub
                    .as_ref()
                    .is_none_or(|s| op.sub.as_deref().unwrap_or("") == s)
                && query.merchant.as_ref().is_none_or(|m| op.title == *m)
        }
    }

    /// Операції під рядком «Огляду», новіші зверху.
    pub(crate) fn summed(&self, v: &View, mut query: ops::OpsQuery) -> Vec<(usize, &Op)> {
        query.sort = ops::OpSort::Date;
        query.ascending = false;
        query.counted = true;
        ops::select(self, v, &query, self.kept(&query))
    }
}

/// `now` — unix-секунди телефона, як і в решти екранів.
#[uniffi::export]
impl Ledger {
    pub fn period_card(&self, now: i64, period: Period) -> MonthCard {
        let v = self.view(self.not_before(now));
        // Місяці, які «Огляд» уже має, — тією самою карткою: з прогнозним рядком.
        if let Period::Month { ym } = &period {
            if let Some(card) = home::month_card(self, &v, ym) {
                return card;
            }
        }
        let h = History::of(self);
        match range(self, &h, &period) {
            Some((from, to)) => card(self, &v, &period, from, to, &h),
            None => nothing(&v),
        }
    }

    /// Коротка назва для кнопки.
    pub fn period_title(&self, now: i64, period: Period) -> String {
        let today = Date::at(self.not_before(now), self.snap.utc_min);
        let h = History::of(self);
        let Some((from, to)) = range(self, &h, &period) else {
            return String::new();
        };
        match period {
            Period::Month { .. } => from.month().with_year(from.month().title(), today),
            Period::Three => "3 місяці".into(),
            Period::Half => "Півроку".into(),
            Period::Year => "Рік".into(),
            Period::All => "Весь час".into(),
            Period::Custom { .. } => short_range(from, to, today),
        }
    }

    /// Дати вибраного періоду — щоб календар підсвітив те саме, що пораховано.
    pub fn period_bounds(&self, _now: i64, period: Period) -> Option<Bounds> {
        let (from, to) = range(self, &History::of(self), &period)?;
        Some(Bounds {
            from: iso(from),
            to: iso(to),
        })
    }

    pub fn ops(&self, now: i64, query: ops::OpsQuery) -> OpsList {
        let now = self.not_before(now);
        let shown = self.kept(&query);
        let found = ops::list(self, now, &query, shown);
        let v = self.view(now);
        let (mut spent, mut got, mut count) = (0.0, 0.0, 0u64);
        for op in found.ids.iter().filter_map(|i| self.snap.ops.get(*i)) {
            count += 1;
            match op.kind {
                OpKind::Spend | OpKind::Refund => spent -= op.amount,
                OpKind::Income => got += op.amount,
                OpKind::Move => {}
            }
        }
        let (spent, got) = (v.money.plain(spent), v.money.plain(got));
        OpsList {
            days: found.days,
            sum: OpsSum {
                title: phrase(|s| format!("Витрати {} · Надходження {}", s(&spent), s(&got))),
                count: format!(
                    "{count} {}",
                    plural(count, "операція", "операції", "операцій")
                ),
            },
        }
    }

    /// Операції під розгорнутим рядком «Огляду»: перші `CAP`, новіші зверху.
    pub fn brief(&self, query: ops::OpsQuery, now: i64) -> Brief {
        let v = self.view(self.not_before(now));
        let named = query.cat.is_some();
        let list = self.summed(&v, query);
        let count = u64::try_from(list.len()).unwrap_or(u64::MAX);
        let more = (list.len() > CAP).then(|| {
            let word = plural(count, "операцію", "операції", "операцій");
            format!("Показати всі {count} {word}")
        });
        Brief {
            rows: ops::dated(&v, list.get(..CAP).unwrap_or(&list), !named),
            more,
        }
    }

    pub fn cal_range(&self, from: String, to: String, now: i64) -> String {
        let _ = now;
        let (Some(a), Some(b)) = (real(&from), real(&to)) else {
            return String::new();
        };
        let (a, b) = (a.min(b), a.max(b));
        let text = if a == b {
            a.full()
        } else if a.month() == b.month() {
            format!("{} — {}", a.d, b.full())
        } else if a.y == b.y {
            format!("{} {} — {}", a.d, a.month().of(), b.full())
        } else {
            format!("{} — {}", a.full(), b.full())
        };
        format!("{text}, {}", days_word(b.days() - a.days() + 1))
    }

    pub fn calendar(&self, ym: String, now: i64) -> CalMonth {
        let _ = now;
        let Some(month) = Month::parse(&ym) else {
            return CalMonth {
                ym,
                title: String::new(),
                lead: 0,
                days: Vec::new(),
                prev: None,
                next: None,
            };
        };
        let h = History::of(self);
        let mut spent: HashMap<&str, f64> = HashMap::new();
        for op in &self.snap.ops {
            if matches!(op.kind, OpKind::Spend | OpKind::Refund) {
                *spent.entry(&op.date).or_default() -= op.amount;
            }
        }
        // Нуль замість `mx||1`: без витрат рівнів немає.
        let top = spent.values().copied().fold(0.0, f64::max);
        let today = self.made_day();
        let days = (1..=month.len())
            .map(|d| {
                let date = Date {
                    y: month.y,
                    m: month.m,
                    d,
                };
                let key = iso(date);
                let level = match spent.get(key.as_str()) {
                    Some(sum) if *sum > 0.0 && top > 0.0 => (sum / top).sqrt().min(1.0),
                    _ => 0.0,
                };
                CalDay {
                    n: u32::try_from(d).unwrap_or(0),
                    on: h
                        .first_op
                        .is_some_and(|first| date >= first && date <= h.last),
                    today: date == today,
                    level: if level.is_finite() { level } else { 0.0 },
                    spoken: format!("{}, {}", date.full(), date.weekday()),
                    iso: key,
                }
            })
            .collect();
        let (start, end) = (h.start.month(), h.last.month().max(today.month()));
        CalMonth {
            title: format!("{} {}", month.title(), month.y),
            // 1970-01-01 — четвер, тобто третій день тижня від понеділка.
            lead: u32::try_from((first_day(month).days() + 3).rem_euclid(7)).unwrap_or(0),
            days,
            prev: (month > start).then(|| month.prev().min(end).key()),
            next: (month < end).then(|| month.next().max(start).key()),
            ym,
        }
    }

    /// Календар для дати рахунку й оплати: меж історії тут немає, вибрати
    /// можна будь-який день, який прийме `Order::check`. Сьогодні — за
    /// календарем Mac.
    pub fn any_month(&self, ym: String, now: i64) -> CalMonth {
        self.month_from(ym, now, None, None)
    }

    /// Те саме для дати, яка ще попереду: минулі дні вибрати не можна.
    pub fn coming_month(&self, ym: String, now: i64) -> CalMonth {
        let today = Date::at(self.not_before(now), self.snap.utc_min);
        self.month_from(ym, now, Some(today), None)
    }

    /// Для дати, яка вже настала: завтра вибрати не можна.
    pub fn past_month(&self, ym: String, now: i64) -> CalMonth {
        let today = Date::at(self.not_before(now), self.snap.utc_min);
        self.month_from(ym, now, None, Some(today))
    }

    /// Новіші роки перші: шторка відкривається біля них.
    pub fn cal_years(&self, now: i64) -> Vec<CalYear> {
        let _ = now;
        let h = History::of(self);
        let (start, end) = (h.start.month(), h.last.month().max(self.made_day().month()));
        // Як `MAX_MONTHS` знімка: крива дата не має породити тисячі років.
        let from = start.y.max(end.y - 50);
        (from..=end.y)
            .rev()
            .map(|y| CalYear {
                title: y.to_string(),
                months: (1..=12)
                    .map(|m| {
                        let month = Month { y, m };
                        CalPick {
                            ym: month.key(),
                            short: month.short_title(),
                            on: month >= start && month <= end,
                        }
                    })
                    .collect(),
            })
            .collect()
    }
}

impl Ledger {
    /// `from` і `to` — перший і останній день, який можна вибрати; без них — будь-який.
    fn month_from(&self, ym: String, now: i64, from: Option<Date>, to: Option<Date>) -> CalMonth {
        // Далі чотирьох знаків року дата команди не буває.
        const FIRST: Month = Month { y: 0, m: 1 };
        const LAST: Month = Month { y: 9999, m: 12 };
        let Some(month) = Month::parse(&ym) else {
            return CalMonth {
                ym,
                title: String::new(),
                lead: 0,
                days: Vec::new(),
                prev: None,
                next: None,
            };
        };
        let today = Date::at(self.not_before(now), self.snap.utc_min);
        let days = (1..=month.len())
            .map(|d| {
                let date = Date {
                    y: month.y,
                    m: month.m,
                    d,
                };
                CalDay {
                    iso: crate::draft::iso(date),
                    n: u32::try_from(d).unwrap_or(0),
                    on: from.is_none_or(|from| date >= from) && to.is_none_or(|to| date <= to),
                    today: date == today,
                    level: 0.0,
                    spoken: format!("{}, {}", date.full(), date.weekday()),
                }
            })
            .collect();
        CalMonth {
            title: format!("{} {}", month.title(), month.y),
            lead: u32::try_from((first_day(month).days() + 3).rem_euclid(7)).unwrap_or(0),
            days,
            prev: (month > from.map_or(FIRST, |d| d.month())).then(|| month.prev().key()),
            next: (month < to.map_or(LAST, |d| d.month())).then(|| month.next().key()),
            ym,
        }
    }
}
