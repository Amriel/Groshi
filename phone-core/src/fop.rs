//! «Податки ФОП» у знімку: типи й перевірка. Рахує Mac (`fopCalc()` у шаблоні).
//!
//! Суми в гривні, ставки — числом: 5 означає 5 %.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::snapshot::is_date;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Fop {
    pub year: u16,
    /// Назва рахунку, коли він один.
    pub account: Option<String>,
    pub accounts_n: u32,
    /// Ставки групи з відсотком; `None` — податок фіксований.
    pub ep_pct: Option<f64>,
    pub vz_pct: Option<f64>,
    /// Квартали з доходом, старші перші. У січні — березні першим стоїть Q4 минулого
    /// року: декларують саме його, а в підсумок року він не входить.
    pub quarters: Vec<FopQuarter>,
    pub income: f64,
    pub ep: f64,
    pub vz: f64,
    pub esv: f64,
    /// До сплати за рік.
    pub total: f64,
    /// Останній закритий квартал і його строки.
    pub last_year: u16,
    pub last_q: u8,
    pub declare: String,
    pub pay: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct FopQuarter {
    pub year: u16,
    pub q: u8,
    pub income: f64,
    pub ep: f64,
    pub vz: f64,
}

impl fmt::Debug for Fop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Fop")
    }
}

impl fmt::Debug for FopQuarter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FopQuarter")
    }
}

/// Повертає шлях поля.
pub(crate) fn check_fop(f: &Fop) -> Result<(), String> {
    let quarter = |q: u8| (1..=4).contains(&q);
    // Чотири квартали року й останній минулого.
    let quarters = f.quarters.len() <= 5
        && f.quarters.iter().all(|x| quarter(x.q))
        && f.quarters
            .is_sorted_by(|a, b| (a.year, a.q) < (b.year, b.q));
    for (ok, name) in [
        (quarters, "quarters"),
        (quarter(f.last_q), "last_q"),
        (is_date(&f.declare), "declare"),
        (is_date(&f.pay), "pay"),
    ] {
        if !ok {
            return Err(format!("fop.{name}"));
        }
    }
    Ok(())
}
