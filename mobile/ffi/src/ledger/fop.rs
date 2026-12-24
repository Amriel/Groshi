//! «Податки ФОП». Суми, ставки й строки порахував Mac.

use phone_core::{Fop, FopQuarter};

use super::invest::taxes::TaxRow;
use super::{Ledger, View};
use crate::money::{number, phrase, Phrase, Sum, NBSP};
use crate::when::{days_word, plural, Date};

#[derive(uniffi::Record)]
pub struct FopCard {
    pub year: String,
    pub total: Sum,
    pub total_alt: Option<Sum>,
    /// Для «Огляду»: найближчий строк, а коли обидва минули — з чого складається сума.
    pub about: String,
    pub rows: Vec<TaxRow>,
    pub quarters: Vec<FopRow>,
    pub terms: Vec<FopTerm>,
    pub note: String,
}

#[derive(uniffi::Record)]
pub struct FopRow {
    pub name: String,
    pub income: Sum,
    pub taxes: Phrase,
}

#[derive(uniffi::Record)]
pub struct FopTerm {
    pub title: String,
    pub sub: String,
    pub date: String,
    pub past: bool,
}

/// Рік — лише коли це не рік картки: Q4 минулого стоїть поруч із Q1 цього.
fn quarter(year: u16, q: u8, card: u16) -> String {
    if year == card {
        format!("Q{q}")
    } else {
        format!("Q{q} {year}")
    }
}

fn rows(v: &View, f: &Fop) -> Vec<TaxRow> {
    let from = f.account.clone().unwrap_or_else(|| {
        let word = plural(f.accounts_n.into(), "рахунок", "рахунки", "рахунків");
        format!("{} {word}", f.accounts_n)
    });
    let rate = |pct: Option<f64>| {
        pct.map_or_else(
            || "фіксована сума, за весь рік".into(),
            |p| format!("{}{NBSP}% від доходу", number(p, 0, 2, false)),
        )
    };
    let row = |title: &str, sub: String, sum: f64| TaxRow {
        title: title.into(),
        sub,
        sum: v.money.plain(sum),
        inner: false,
    };
    let mut rows = vec![
        row("Дохід за рік", from, f.income),
        row("Єдиний податок", rate(f.ep_pct), f.ep),
    ];
    if f.vz != 0.0 {
        rows.push(row("Військовий збір", rate(f.vz_pct), f.vz));
    }
    if f.esv != 0.0 {
        rows.push(row("ЄСВ", "за весь рік".into(), f.esv));
    }
    rows
}

fn quarter_row(v: &View, f: &Fop, x: &FopQuarter) -> FopRow {
    let (ep, vz) = (v.money.plain(x.ep), v.money.plain(x.vz));
    FopRow {
        name: quarter(x.year, x.q, f.year),
        income: v.money.plain(x.income),
        taxes: phrase(|s| {
            if x.vz == 0.0 {
                format!("ЄП {}", s(&ep))
            } else {
                format!("ЄП {} · ВЗ {}", s(&ep), s(&vz))
            }
        }),
    }
}

fn term(v: &View, title: String, date: Date) -> FopTerm {
    let left = date.days() - v.today.days();
    FopTerm {
        title,
        sub: match left {
            ..0 => "строк минув".into(),
            0 => "сьогодні останній день".into(),
            1 => "завтра останній день".into(),
            _ => format!("ще {}", days_word(left)),
        },
        date: format!("до {}", date.day_month(v.today)),
        past: left < 0,
    }
}

pub(super) fn build(l: &Ledger, now: i64) -> Option<FopCard> {
    let v = l.view(now);
    let f = l.snap.fop.as_ref()?;
    let last = quarter(f.last_year, f.last_q, f.year);
    let (declare, pay) = (Date::parse(&f.declare), Date::parse(&f.pay));
    let ahead = |d: &Option<Date>| d.filter(|d| *d >= v.today);
    let about = match (ahead(&declare), ahead(&pay)) {
        (Some(d), _) => format!("декларація за {last} до {}", d.day_month(v.today)),
        (None, Some(d)) => format!("сплата за {last} до {}", d.day_month(v.today)),
        (None, None) => {
            let named = |sum: f64, name| (sum != 0.0).then_some(name);
            let more = [named(f.vz, "ВЗ"), named(f.esv, "ЄСВ")];
            let names: Vec<_> = more.into_iter().flatten().collect();
            match names.as_slice() {
                [] => "єдиний податок".into(),
                [one] => format!("ЄП і {one}"),
                _ => format!("ЄП, {}", names.join(" і ")),
            }
        }
    };
    let mut note = String::new();
    if f.quarters.iter().any(|x| x.year != f.year) {
        note.push_str(&format!("{last} до сум за {} рік не входить. ", f.year));
    }
    note.push_str(
        "Суми — з банківських зарахувань. Це довідка, а не податкова консультація. \
         Рахунки й ставки змінюють на Mac.",
    );
    Some(FopCard {
        year: f.year.to_string(),
        total: v.money.plain(f.total),
        total_alt: v.money.alt(f.total),
        about,
        rows: rows(&v, f),
        quarters: f.quarters.iter().map(|x| quarter_row(&v, f, x)).collect(),
        terms: [
            declare.map(|d| term(&v, format!("Декларація за {last}"), d)),
            pay.map(|d| term(&v, format!("Сплата за {last}"), d)),
        ]
        .into_iter()
        .flatten()
        .collect(),
        note,
    })
}
