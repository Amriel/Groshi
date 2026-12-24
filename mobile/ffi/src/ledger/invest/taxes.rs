//! Податки з інвестицій за роками. Ставки й курси НБУ — справа Mac.

use phone_core::invest::{TaxYear, YearSum};

use super::{invest, open_text, tone, PortBar};
use crate::ledger::home::ratio;
use crate::ledger::{Ledger, View};
use crate::money::{percent, Sum, Tone};
use crate::when::plural;

#[derive(uniffi::Record)]
pub struct Taxes {
    pub years: Vec<TaxCard>,
    /// Результат продажів за роками.
    pub realized: Vec<PortBar>,
    pub wins: Option<String>,
}

#[derive(uniffi::Record)]
pub struct TaxCard {
    pub year: String,
    pub total: Sum,
    pub total_alt: Option<Sum>,
    pub rows: Vec<TaxRow>,
    pub note: String,
}

#[derive(uniffi::Record)]
pub struct TaxRow {
    pub title: String,
    pub sub: String,
    pub sum: Sum,
    /// Податок із рядка вище.
    pub inner: bool,
}

fn count(n: u32, one: &'static str, few: &'static str, many: &'static str) -> String {
    format!("{n} {}", plural(n.into(), one, few, many))
}

fn card(v: &View, t: &TaxYear) -> TaxCard {
    let mut rows = Vec::new();
    let mut add = |title: &str, sub: String, sum, inner| {
        rows.push(TaxRow {
            title: title.into(),
            sub,
            sum,
            inner,
        });
    };
    let pays = count(t.divs_n, "виплата", "виплати", "виплат");
    add(
        "Дивіденди нараховано",
        format!("{pays}, за курсом НБУ на дати виплат"),
        v.money.plain(t.divs),
        false,
    );
    if t.divs > 0.0 {
        let army = if t.year <= 2024 {
            "1,5 % або 5 %, за датою виплати"
        } else {
            "5 %"
        };
        add("ПДФО", "9 %".into(), v.money.plain(t.div_pdfo), true);
        add(
            "Військовий збір",
            army.into(),
            v.money.plain(t.div_vz),
            true,
        );
    }
    if t.held != 0.0 {
        let sub = "за довідкою можна зарахувати проти ПДФО, п. 13.4 ПКУ";
        add(
            "Утримано за кордоном",
            sub.into(),
            v.money.plain(t.held),
            false,
        );
    }
    let sold = if t.sells_n > 0 {
        let sells = count(t.sells_n, "продаж", "продажі", "продажів");
        format!("{sells}, за курсом НБУ на їхні дати")
    } else {
        "продажів не було".into()
    };
    add(
        "Результат продажів",
        sold,
        v.money.signed(t.result, tone(t.result)),
        false,
    );
    if t.result > 0.0 {
        add("ПДФО", "18 %".into(), v.money.plain(t.inv_pdfo), true);
        add(
            "Військовий збір",
            String::new(),
            v.money.plain(t.inv_vz),
            true,
        );
    } else if t.result < 0.0 {
        let sub = "збиток можна перенести на наступні роки";
        add("Податку немає", sub.into(), v.money.plain(0.0), true);
    }
    if t.fees != 0.0 {
        let sub = "уже враховані в результаті";
        add("Комісії брокера", sub.into(), v.money.plain(t.fees), false);
    }
    let mut note = String::new();
    if t.no_rate > 0 {
        note.push_str("Частину курсів НБУ Mac ще не стягнув: ці суми пораховано за сьогоднішнім. ");
    }
    note.push_str(
        "Декларацію подають до 1 травня наступного року, платять до 1 серпня. \
         Це довідка за даними брокера, а не податкова консультація.",
    );
    TaxCard {
        year: t.year.to_string(),
        total: v.money.plain(t.total),
        total_alt: v.money.alt(t.total),
        rows,
        note,
    }
}

fn realized(v: &View, list: &[YearSum]) -> Vec<PortBar> {
    let top = list.iter().map(|y| y.sum.abs()).fold(0.0, f64::max);
    list.iter()
        .rev()
        .map(|y| PortBar {
            name: y.year.to_string(),
            note: String::new(),
            share: String::new(),
            sum: v.money.signed(y.sum, tone(y.sum)),
            width: ratio(y.sum.abs(), top),
            mark: None,
        })
        .collect()
}

pub(super) fn build(l: &Ledger, now: i64) -> Option<Taxes> {
    let v = l.view(now);
    let i = invest(l)?;
    let wins = (i.deals_all > 0).then(|| {
        let part = f64::from(i.deals_won) / f64::from(i.deals_all) * 100.0;
        let part = open_text(percent(part.round(), false), Tone::Plain).text;
        format!(
            "У плюс закрито {} із {} продажів, {part}",
            i.deals_won, i.deals_all
        )
    });
    Some(Taxes {
        years: i.taxes.iter().map(|t| card(&v, t)).collect(),
        realized: realized(&v, &i.realized),
        wins,
    })
}
