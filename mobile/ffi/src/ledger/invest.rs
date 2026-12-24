//! «Інвестиції». Числа порахував Mac; тут — рядки для екранів і місця точок на
//! графіках. Свого тут лише дії з готовими числами: вартість мінус внески (`curve.rs`),
//! сума групи, частка й середнє на місяць.

pub(crate) mod asset;
pub(crate) mod curve;
pub(crate) mod divs;
pub(crate) mod goal;
pub(crate) mod split;
pub(crate) mod taxes;
pub(crate) mod watch;

use phone_core::invest::Invest;
use phone_core::Position;

use super::{Ledger, View};
use crate::money::{number, percent, said, sum, Cents, Sum, Tone, NBSP};
use crate::when::Date;

/// Число з назвою: плитка під графіком.
#[derive(uniffi::Record)]
pub struct PortTile {
    pub title: String,
    pub value: Sum,
}

/// Рядок зі смугою частки.
#[derive(uniffi::Record)]
pub struct PortBar {
    pub name: String,
    /// Дрібно під назвою; може бути порожнє.
    pub note: String,
    pub share: String,
    pub sum: Sum,
    /// 0…1 від найдовшої смуги.
    pub width: f64,
    /// Місце цільової частки на смузі.
    pub mark: Option<f64>,
}

#[uniffi::export]
impl Ledger {
    /// `None` — точок замало для лінії.
    pub fn curve(&self, now: i64, of: curve::CurveOf) -> Option<curve::Curve> {
        curve::build(self, self.not_before(now), &of)
    }

    /// Точка під пальцем.
    pub fn curve_point(&self, now: i64, of: curve::CurveOf, at: u32) -> Option<curve::CurvePoint> {
        curve::point(self, self.not_before(now), &of, at)
    }

    /// Плитки й пояснення під графіком паперів.
    pub fn port_moves(&self, now: i64, window: curve::PortWindow) -> Option<curve::Moves> {
        curve::moves(self, self.not_before(now), window)
    }

    pub fn asset(&self, now: i64, key: String) -> Option<asset::Asset> {
        asset::build(self, self.not_before(now), &key)
    }

    pub fn divs(&self, now: i64) -> Option<divs::Divs> {
        divs::build(self, self.not_before(now))
    }

    pub fn div_month(&self, now: i64, ym: String) -> Option<divs::DivMonthCard> {
        divs::month(self, self.not_before(now), &ym)
    }

    pub fn port_split(&self, now: i64) -> Option<split::PortSplit> {
        split::build(self, self.not_before(now))
    }

    pub fn goal(&self, now: i64) -> Option<goal::GoalCard> {
        goal::build(self, self.not_before(now))
    }

    pub fn taxes(&self, now: i64) -> Option<taxes::Taxes> {
        taxes::build(self, self.not_before(now))
    }

    pub fn watch(&self) -> Vec<watch::WatchRow> {
        watch::build(self)
    }
}

pub(super) fn tone(value: f64) -> Tone {
    if value > 0.0 {
        Tone::Good
    } else if value < 0.0 {
        Tone::Bad
    } else {
        Tone::Plain
    }
}

/// Текст, який ховати нема чого: відсоток, ціна на біржі.
pub(super) fn open_text(text: String, tone: Tone) -> Sum {
    Sum {
        hidden: text.clone(),
        spoken: said(&text),
        text,
        tone,
    }
}

/// «+18,4 %» із кольором знака.
pub(super) fn moved(value: f64) -> Sum {
    open_text(percent(value, true), tone(value))
}

/// Денний рух — із сотими: він здебільшого менший за відсоток.
pub(super) fn day_moved(value: f64) -> Sum {
    let text = number(value, 2, 2, true);
    open_text(format!("{text}{NBSP}%"), tone(value))
}

/// Ціна паперу. Її видно й коли суми приховано: вона є на біржі.
pub(super) fn price(value: f64, ccy: &str) -> Sum {
    let mut out = own(value, ccy);
    out.hidden.clone_from(&out.text);
    out
}

/// Сума у валюті папера, завжди з копійками.
pub(super) fn own(value: f64, ccy: &str) -> Sum {
    sum(value, ccy, Cents::Always, false, Tone::Plain)
}

/// Правило `fmtQty` на Mac: тисячі — цілими, частки монети — до шести знаків.
pub(super) fn quantity(value: f64) -> String {
    let digits = match value.abs() {
        1000.0.. => 0,
        x if x < 1.0 => 6,
        _ => 2,
    };
    number(value, 0, digits, false)
}

/// Частка — цілим; крихітна не повинна стати «0 %».
pub(super) fn share(value: f64) -> String {
    let whole = value.round();
    percent(if whole == 0.0 { value } else { whole }, false)
}

/// Дата, що ще не минула: у копії кількаденної давнини «наступна виплата» могла
/// вже відбутися.
pub(super) fn ahead(date: &str, v: &View) -> Option<Date> {
    Date::parse(date).filter(|d| *d >= v.today)
}

pub(super) fn invest(l: &Ledger) -> Option<&Invest> {
    l.snap.invest.as_ref()
}

/// Місце і назва разом: після оновлення позиція могла переїхати, а однакові
/// тикери бувають і в паперів, і в крипти.
pub(super) fn key(at: usize, p: &Position) -> String {
    format!("{at}:{}", p.symbol)
}

pub(super) fn find<'a>(l: &'a Ledger, key: &str) -> Option<&'a Position> {
    let (at, symbol) = key.split_once(':')?;
    let list = &l.snap.positions;
    let same = |p: &&Position| p.symbol == symbol && p.card.is_some();
    at.parse()
        .ok()
        .and_then(|at: usize| list.get(at))
        .filter(same)
        .or_else(|| list.iter().find(same))
}
