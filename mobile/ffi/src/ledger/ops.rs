//! «Операції»: уся історія знімка, відбір, пошук і порядок.

use std::cmp::Ordering;
use std::collections::HashMap;

use phone_core::{Op, OpKind};

use super::{Ledger, View};
use crate::money::{phrase, sum, Cents, Phrase, Sum, Tone};
use crate::period::Period;
use crate::when::Date;

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq)]
pub enum OpFilter {
    All,
    Out,
    In,
    Hold,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq)]
pub enum OpSort {
    Date,
    Amount,
    Merchant,
    Category,
}

/// Усе, чим відбирають і впорядковують список, одним записом.
#[derive(uniffi::Record, Clone, Debug)]
pub struct OpsQuery {
    pub filter: OpFilter,
    /// Набране в пошуку.
    pub query: String,
    pub period: Period,
    pub cat: Option<String>,
    /// Порожній рядок — операції без підкатегорії.
    pub sub: Option<String>,
    /// Назва мерчанта, точний збіг.
    pub merchant: Option<String>,
    /// Ключ підписки: лише привʼязані до неї операції.
    pub regular: Option<String>,
    /// Лише те, з чого складено суму рядка «Огляду» (`Ledger::kept`).
    pub counted: bool,
    pub sort: OpSort,
    pub ascending: bool,
}

#[derive(uniffi::Record)]
pub struct OpsSpan {
    /// Місяць останньої операції; `None` — операцій немає.
    pub last: Option<String>,
    pub first: Option<String>,
}

#[derive(uniffi::Record)]
pub struct OpDay {
    pub ym: String,
    pub title: String,
    pub sums: Phrase,
    pub rows: Vec<OpRow>,
}

#[derive(uniffi::Record)]
pub struct OpRow {
    /// Місце операції в знімку.
    pub id: u32,
    pub title: String,
    pub sub: String,
    pub cat: String,
    pub slot: u8,
    pub sum: Sum,
    pub exact: Sum,
    /// Точна сума в другій валюті.
    pub alt: Option<Sum>,
    /// Сума у валюті рахунку, коли він не гривневий.
    pub orig: Option<Sum>,
    /// Назва рядка для `orig` (напрямок — слова Rust); без нього порожня.
    pub orig_label: String,
    pub when: String,
    pub account: String,
    pub state: String,
}

/// Регістр і вид апострофа пошуку не заважають.
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| if matches!(c, '\'' | '’') { 'ʼ' } else { c })
        .collect()
}

#[derive(Clone, Copy)]
enum Compare {
    More,
    Less,
    NotLess,
    NotMore,
}

struct Word {
    text: String,
    /// Те саме слово як сума: без знака, з крапкою.
    number: Option<String>,
    /// «>500» та інші: порівняння з сумою замість пошуку тексту.
    compare: Option<(Compare, f64)>,
}

fn is_number(s: &str) -> bool {
    let s = s.trim_start_matches(['-', '+', '−']);
    s.starts_with(|c: char| c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, ',' | '.'))
}

/// Як `numUA` на Mac: з двох розділювачів десятковий той, що правіше.
fn number(s: &str) -> Option<f64> {
    let mut s: String = s
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.'))
        .collect();
    if s.contains(',') && s.contains('.') {
        let thousands = if s.rfind(',') > s.rfind('.') {
            '.'
        } else {
            ','
        };
        s.retain(|c| c != thousands);
    }
    let s = s.replace(',', ".");
    s.parse().ok().filter(|x: &f64| x.is_finite())
}

fn compare(word: &str) -> Option<(Compare, f64)> {
    // Двознакові перші: інакше `>=` читалося б як `>`.
    let (kind, rest) = [
        (">=", Compare::NotLess),
        ("<=", Compare::NotMore),
        (">", Compare::More),
        ("<", Compare::Less),
    ]
    .into_iter()
    .find_map(|(sign, kind)| Some((kind, word.strip_prefix(sign)?)))?;
    Some((kind, number(rest)?))
}

/// «1 842» — одне число, а не два слова.
fn words(query: &str) -> Vec<Word> {
    let mut parts: Vec<String> = Vec::new();
    for part in fold(query).split_whitespace() {
        let group = part.len() >= 3
            && part.bytes().take(3).all(|b| b.is_ascii_digit())
            && part
                .as_bytes()
                .get(3)
                .is_none_or(|b| matches!(b, b',' | b'.'));
        match parts.last_mut() {
            Some(last) if group && is_number(last) && !last.contains([',', '.']) => {
                last.push_str(part);
            }
            _ => parts.push(part.to_string()),
        }
    }
    parts
        .into_iter()
        .map(|text| {
            let number = is_number(&text)
                .then(|| text.trim_start_matches(['-', '+', '−']).replace(',', "."));
            let compare = compare(&text);
            Word {
                text,
                number,
                compare,
            }
        })
        .collect()
}

/// Те, по чому шукає `hay()` на Mac, крім IBAN: його на телефоні немає.
fn hay(op: &Op, mccs: &HashMap<u32, &str>) -> String {
    let code = op.mcc.map(|c| c.to_string());
    let fields = [
        Some(op.title.as_str()),
        Some(&op.cat),
        op.sub.as_deref(),
        Some(&op.account),
        op.comment.as_deref(),
        op.counter.as_deref(),
        op.note.as_deref(),
        code.as_deref(),
        op.mcc.and_then(|c| mccs.get(&c).copied()),
        Some(&op.date),
        Some(if op.amount > 0.0 {
            "надходження дохід +"
        } else {
            "витрата −"
        }),
    ];
    fold(&fields.into_iter().flatten().collect::<Vec<_>>().join(" "))
}

/// `value` — сума у валюті показу; `uah` — показ у гривні.
fn matches(op: &Op, value: f64, uah: bool, words: &[Word], mccs: &HashMap<u32, &str>) -> bool {
    if words.is_empty() {
        return true;
    }
    let hay = hay(op, mccs);
    let abs = value.abs();
    let cents = format!("{:.2}", (abs * 100.0).round() / 100.0);
    words.iter().all(|w| {
        if let Some((kind, than)) = w.compare {
            return match kind {
                Compare::More => abs > than,
                Compare::Less => abs < than,
                Compare::NotLess => abs >= than,
                Compare::NotMore => abs <= than,
            };
        }
        hay.contains(&w.text)
            || w.number.as_ref().is_some_and(|n| {
                if uah {
                    // Той самий запис числа, що й на Mac; копійки — лише коли їх
                    // набрано, бо інакше «00» знаходило б усе.
                    format!("{abs}").contains(n) || (n.contains('.') && cents.contains(n))
                } else {
                    format!("{}", abs.round()).contains(n) || cents.contains(n)
                }
            })
    })
}

/// Порядок літер українською, як `Intl.Collator('uk')` на Mac: розділові знаки,
/// числа за значенням, кирилиця, латиниця. Регістр не важить.
pub(super) fn collation(s: &str) -> Vec<(u8, u64)> {
    const CYRILLIC: &str = "абвгґдеёєжзиіїйклмнопрстуфхцчшщъыьэюя";
    let mut out: Vec<(u8, u64)> = Vec::new();
    let mut number: Option<u64> = None;
    for c in s.chars().flat_map(char::to_lowercase) {
        if let Some(d) = c.to_digit(10) {
            number = Some(
                number
                    .unwrap_or(0)
                    .saturating_mul(10)
                    .saturating_add(u64::from(d)),
            );
            continue;
        }
        if let Some(n) = number.take() {
            out.push((1, n));
        }
        let code = u64::from(u32::from(c));
        out.push(
            if let Some(i) = CYRILLIC.chars().position(|letter| letter == c) {
                (2, u64::try_from(i).unwrap_or(u64::MAX))
            } else if matches!(c, 'ʼ') || !c.is_alphabetic() {
                (0, code)
            } else if c.is_ascii_alphabetic() {
                (3, code)
            } else {
                (4, code)
            },
        );
    }
    if let Some(n) = number {
        out.push((1, n));
    }
    out
}

fn when(op: &Op) -> (&str, &str) {
    (&op.date, op.time.as_deref().unwrap_or(""))
}

/// Рівні лишаються новішими зверху — і за зростанням теж.
fn order(list: &mut [(usize, &Op)], sort: OpSort, ascending: bool) {
    let turn = |o: Ordering| if ascending { o } else { o.reverse() };
    match sort {
        OpSort::Date => list.sort_by(|a, b| turn(when(a.1).cmp(&when(b.1)))),
        OpSort::Amount => list.sort_by(|a, b| {
            turn(a.1.amount.abs().total_cmp(&b.1.amount.abs()))
                .then_with(|| when(b.1).cmp(&when(a.1)))
        }),
        OpSort::Merchant | OpSort::Category => {
            let name = |op: &Op| {
                collation(if sort == OpSort::Merchant {
                    &op.title
                } else {
                    &op.cat
                })
            };
            let mut keyed: Vec<_> = list.iter().map(|x| (name(x.1), *x)).collect();
            keyed.sort_by(|a, b| {
                turn(a.0.cmp(&b.0)).then_with(|| when((b.1).1).cmp(&when((a.1).1)))
            });
            for (slot, (_, item)) in list.iter_mut().zip(keyed) {
                *slot = item;
            }
        }
    }
}

fn row(v: &View, id: usize, op: &Op, date: Option<Date>) -> OpRow {
    let tone = match op.kind {
        OpKind::Income | OpKind::Refund => Tone::Good,
        OpKind::Spend | OpKind::Move => Tone::Plain,
    };
    let mut sub = op.cat.clone();
    let mut when = date.map_or_else(String::new, Date::full);
    if let Some(time) = &op.time {
        sub = format!("{sub}, {time}");
        when = format!("{when}, {time}");
    }
    if op.kind == OpKind::Move {
        sub.push_str(", між своїми");
    }
    if op.hold {
        sub.push_str(", уточнюється");
    }
    let orig = op.orig.as_ref();
    // Рахунок уже в другій валюті: дублікат лише повторив би оригінал (`dup` на Mac).
    let dup = orig.is_some_and(|o| v.money.alt_ccy() == Some(o.ccy.as_str()));
    let orig_label = match orig {
        Some(_) if op.amount > 0.0 => "Зараховано на рахунок",
        Some(_) => "Списано з рахунку",
        None => "",
    };
    OpRow {
        id: u32::try_from(id).unwrap_or(u32::MAX),
        title: op.title.clone(),
        sub,
        cat: op.cat.clone(),
        slot: v.slot(&op.cat),
        sum: v.money.signed(op.amount, tone),
        exact: v.money.exact(op.amount, tone),
        alt: v.money.alt_exact(op.amount).filter(|_| !dup),
        orig: orig.map(|o| sum(o.amount, &o.ccy, Cents::Always, true, Tone::Plain)),
        orig_label: orig_label.into(),
        when,
        account: op.account.clone(),
        state: if op.hold {
            "Уточнюється".into()
        } else {
            "Проведено".into()
        },
    }
}

/// Витрати мінус повернення й окремо надходження; рух між своїми не рахується.
fn day_sums(v: &View, spent: f64, got: f64) -> Phrase {
    let mut sums = Vec::new();
    for value in [-spent, got] {
        let s = v.money.signed(value, Tone::Plain);
        // Те, що округлилося до нуля, знака не має — і в заголовку не потрібне.
        if s.text.starts_with(['+', '−']) {
            sums.push(s);
        }
    }
    phrase(|pick| sums.iter().map(pick).collect::<Vec<_>>().join(" · "))
}

fn day_title(date: Option<Date>, today: Date) -> String {
    let Some(date) = date else {
        return "Без дати".into();
    };
    match today.days() - date.days() {
        0 => "Сьогодні".into(),
        1 => "Вчора".into(),
        _ => format!("{}, {}", date.day_month(today), date.weekday()),
    }
}

pub(crate) struct Found {
    pub days: Vec<OpDay>,
    /// Місця показаних операцій у знімку — для підсумку.
    pub ids: Vec<usize>,
}

/// Відібрані операції з місцями у знімку, у порядку запиту. `keep` — відбір
/// за періодом, категорією, мерчантом і підпискою.
pub(crate) fn select<'a>(
    l: &'a Ledger,
    v: &View,
    q: &OpsQuery,
    keep: impl Fn(usize, &Op) -> bool,
) -> Vec<(usize, &'a Op)> {
    let words = words(&q.query);
    let mccs: HashMap<u32, &str> = l
        .snap
        .mccs
        .iter()
        .map(|m| (m.code, m.name.as_str()))
        .collect();
    let uah = l.show.ccy == "UAH";
    let mut shown: Vec<(usize, &Op)> = l
        .snap
        .ops
        .iter()
        .enumerate()
        .filter(|(i, op)| {
            let wanted = match q.filter {
                OpFilter::All => true,
                OpFilter::Out => op.amount < 0.0,
                OpFilter::In => op.amount > 0.0,
                OpFilter::Hold => op.hold,
            };
            wanted && keep(*i, op) && matches(op, v.money.value(op.amount), uah, &words, &mccs)
        })
        .collect();
    order(&mut shown, q.sort, q.ascending);
    shown
}

/// Рядки без заголовків днів: дата — в самому рядку. Під розгорнутою категорією
/// її назва в кожному рядку зайва (`cat: false`).
pub(crate) fn dated(v: &View, list: &[(usize, &Op)], cat: bool) -> Vec<OpRow> {
    list.iter()
        .map(|&(id, op)| {
            let date = Date::parse(&op.date);
            let mut row = row(v, id, op, date);
            let day = date.map(|d| d.day_month(v.today));
            let rest = match row.sub.strip_prefix(op.cat.as_str()) {
                Some(rest) if !cat => rest.trim_start_matches(", "),
                _ => row.sub.as_str(),
            };
            let parts = [day.as_deref().unwrap_or_default(), rest];
            row.sub = parts
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            row
        })
        .collect()
}

pub(crate) fn list(l: &Ledger, now: i64, q: &OpsQuery, keep: impl Fn(usize, &Op) -> bool) -> Found {
    let v = l.view(now);
    let shown = select(l, &v, q, keep);
    let ids = shown.iter().map(|x| x.0).collect();

    // Не за датою один день розпався б на шматки: один блок без заголовків.
    if q.sort != OpSort::Date {
        let rows = dated(&v, &shown, true);
        let days = (!rows.is_empty()).then(|| OpDay {
            ym: String::new(),
            title: String::new(),
            sums: phrase(|_| String::new()),
            rows,
        });
        return Found {
            days: days.into_iter().collect(),
            ids,
        };
    }

    let mut days = Vec::new();
    // Впорядковано за датою, тож день — суцільний відрізок.
    let mut current: Option<(&str, Vec<OpRow>, f64, f64)> = None;
    let close = |days: &mut Vec<OpDay>, (date, rows, spent, got): (&str, Vec<OpRow>, f64, f64)| {
        days.push(OpDay {
            ym: date.get(0..7).unwrap_or_default().into(),
            title: day_title(Date::parse(date), v.today),
            sums: day_sums(&v, spent, got),
            rows,
        });
    };
    for (id, op) in shown {
        if current.as_ref().is_some_and(|c| c.0 != op.date) {
            if let Some(done) = current.take() {
                close(&mut days, done);
            }
        }
        let (_, rows, spent, got) = current.get_or_insert((&op.date, Vec::new(), 0.0, 0.0));
        rows.push(row(&v, id, op, Date::parse(&op.date)));
        match op.kind {
            OpKind::Spend | OpKind::Refund => *spent -= op.amount,
            OpKind::Income => *got += op.amount,
            OpKind::Move => {}
        }
    }
    if let Some(done) = current {
        close(&mut days, done);
    }
    Found { days, ids }
}

pub(super) fn span(l: &Ledger) -> OpsSpan {
    let dates = l.snap.ops.iter().filter_map(|op| Date::parse(&op.date));
    OpsSpan {
        last: dates.clone().max().map(|d| d.month().key()),
        first: dates.min().map(|d| format!("Перша операція: {}", d.full())),
    }
}
