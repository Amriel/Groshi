//! Календар без бібліотек: дати знімка — календар Mac, пояс телефона участі не бере.

const DAY: i64 = 86_400;
/// Близько ±270 тисяч років: далі арифметика нічого не означає, а переповнитись може.
const FAR: i64 = 100_000_000;

const NOM: [&str; 12] = [
    "Січень",
    "Лютий",
    "Березень",
    "Квітень",
    "Травень",
    "Червень",
    "Липень",
    "Серпень",
    "Вересень",
    "Жовтень",
    "Листопад",
    "Грудень",
];
const LOW: [&str; 12] = [
    "січень",
    "лютий",
    "березень",
    "квітень",
    "травень",
    "червень",
    "липень",
    "серпень",
    "вересень",
    "жовтень",
    "листопад",
    "грудень",
];
const GEN: [&str; 12] = [
    "січня",
    "лютого",
    "березня",
    "квітня",
    "травня",
    "червня",
    "липня",
    "серпня",
    "вересня",
    "жовтня",
    "листопада",
    "грудня",
];
const SHORT: [&str; 12] = [
    "січ", "лют", "бер", "кві", "тра", "чер", "лип", "сер", "вер", "жов", "лис", "гру",
];
/// З неділі.
const WEEK: [&str; 7] = [
    "неділя",
    "понеділок",
    "вівторок",
    "середа",
    "четвер",
    "пʼятниця",
    "субота",
];

fn pick(names: &[&'static str], i: i64) -> &'static str {
    usize::try_from(i)
        .ok()
        .and_then(|i| names.get(i))
        .copied()
        .unwrap_or("")
}

fn digits(s: Option<&str>) -> Option<i64> {
    let s = s?;
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Month {
    pub y: i64,
    pub m: i64,
}

impl Month {
    pub fn parse(s: &str) -> Option<Month> {
        let y = digits(s.get(0..4))?;
        let m = digits(s.get(5..7))?;
        (s.len() == 7 && (1..=12).contains(&m)).then_some(Month { y, m })
    }

    pub fn key(self) -> String {
        format!("{:04}-{:02}", self.y, self.m)
    }

    pub fn prev(self) -> Month {
        if self.m <= 1 {
            Month {
                y: self.y - 1,
                m: 12,
            }
        } else {
            Month {
                y: self.y,
                m: self.m - 1,
            }
        }
    }

    pub fn next(self) -> Month {
        if self.m >= 12 {
            Month {
                y: self.y + 1,
                m: 1,
            }
        } else {
            Month {
                y: self.y,
                m: self.m + 1,
            }
        }
    }

    pub fn len(self) -> i64 {
        let first = |m: Month| {
            Date {
                y: m.y,
                m: m.m,
                d: 1,
            }
            .days()
        };
        first(self.next()) - first(self)
    }

    pub fn title(self) -> &'static str {
        pick(&NOM, self.m - 1)
    }

    /// «Січ» — для сітки вибору місяця.
    pub fn short_title(self) -> String {
        let mut chars = pick(&SHORT, self.m - 1).chars();
        chars
            .next()
            .map(|c| c.to_uppercase().chain(chars).collect())
            .unwrap_or_default()
    }

    pub fn lower(self) -> &'static str {
        pick(&LOW, self.m - 1)
    }

    pub fn of(self) -> &'static str {
        pick(&GEN, self.m - 1)
    }

    /// Рік пишемо лише коли він не той, що сьогодні.
    pub fn with_year(self, name: &str, today: Date) -> String {
        with_year(name, self.y, today)
    }
}

pub(crate) fn with_year(name: &str, y: i64, today: Date) -> String {
    if y == today.y {
        name.to_string()
    } else {
        format!("{name} {y}")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Date {
    pub y: i64,
    pub m: i64,
    pub d: i64,
}

impl Date {
    pub fn parse(s: &str) -> Option<Date> {
        let month = Month::parse(s.get(0..7)?)?;
        let d = digits(s.get(8..10))?;
        (s.len() == 10 && (1..=31).contains(&d)).then_some(Date {
            y: month.y,
            m: month.m,
            d,
        })
    }

    /// Дата за календарем Mac у мить `unix`.
    pub fn at(unix: i64, utc_min: i32) -> Date {
        let local = unix.saturating_add(i64::from(utc_min) * 60);
        Date::from_days(local.div_euclid(DAY).clamp(-FAR, FAR))
    }

    /// Днів від 1970-01-01 (алгоритм `days_from_civil` Г. Хіннанта).
    pub fn days(self) -> i64 {
        let y = if self.m <= 2 { self.y - 1 } else { self.y };
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let mp = (self.m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + self.d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    pub fn from_days(days: i64) -> Date {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        Date { y, m, d }
    }

    pub fn month(self) -> Month {
        Month {
            y: self.y,
            m: self.m,
        }
    }

    pub fn weekday(self) -> &'static str {
        // 1970-01-01 — четвер.
        pick(&WEEK, (self.days() + 4).rem_euclid(7))
    }

    pub fn short_month(self) -> &'static str {
        pick(&SHORT, self.m - 1)
    }

    /// «3 грудня», з роком — коли не поточний.
    pub fn day_month(self, today: Date) -> String {
        with_year(&format!("{} {}", self.d, self.month().of()), self.y, today)
    }

    pub fn full(self) -> String {
        format!("{} {} {}", self.d, self.month().of(), self.y)
    }
}

pub(crate) fn plural(
    n: u64,
    one: &'static str,
    few: &'static str,
    many: &'static str,
) -> &'static str {
    match (n % 100, n % 10) {
        (11..=14, _) => many,
        (_, 1) => one,
        (_, 2..=4) => few,
        _ => many,
    }
}

pub(crate) fn days_word(n: i64) -> String {
    let n = n.unsigned_abs();
    format!("{n} {}", plural(n, "день", "дні", "днів"))
}

/// Скільки минуло, без «тому»; `None` — менше хвилини або час із майбутнього.
pub(crate) fn span(now: i64, at: i64) -> Option<String> {
    let secs = now.saturating_sub(at);
    match secs {
        ..60 => None,
        60..3600 => Some(format!("{} хв", secs / 60)),
        3600..DAY => Some(format!("{} год", secs / 3600)),
        _ => Some(days_word(secs / DAY)),
    }
}

pub(crate) fn age(now: i64, at: i64) -> String {
    span(now, at).map_or_else(|| "щойно".into(), |s| format!("{s} тому"))
}
