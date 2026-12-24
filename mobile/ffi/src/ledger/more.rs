//! Подробиці «Огляду»: середнє, мерчанти, графік місяців, категорія, прогноз
//! і рахунки. Правила — `renderKpis`, `renderTopMerch` і `renderOvExtras` на Mac.

use std::collections::{BTreeMap, BTreeSet};

use phone_core::{Op, OpKind};

use super::home::ratio;
use super::ops::collation;
use super::{Ledger, View};
use crate::money::{hidden_spoken, phrase, sum, Cents, Phrase, Sum, Tone, NBSP};
use crate::period::{iso, range, totals, History, Period};
use crate::when::{days_word, Date, Month};

/// Стільки мерчантів показує «Огляд» на Mac.
const TOP: usize = 10;
/// Стільки категорій показує картка «Куди йдуть гроші»: від них і відсотки.
const CATS_SHOWN: usize = 9;
/// Коротші відрізки «на місяць» були б уже прогнозом.
const SHORT_DAYS: i64 = 28;
/// Середня довжина місяця — як на Mac для свого періоду.
const MONTH_DAYS: f64 = 30.44;

#[derive(uniffi::Record)]
pub struct PeriodMore {
    /// Надходження мінус витрати; `None` — надходжень немає, порівнювати нема з чим.
    pub net: Option<Sum>,
    pub average: Sum,
    pub average_note: Phrase,
    pub merchants: Vec<NameRow>,
}

#[derive(uniffi::Record)]
pub struct NameRow {
    pub name: String,
    pub count: u32,
    pub sum: Sum,
    /// Частка від найбільшого, 0…1.
    pub ratio: f64,
}

#[derive(uniffi::Record)]
pub struct CatName {
    pub name: String,
    pub slot: u8,
}

#[derive(uniffi::Record)]
pub struct MonthBar {
    pub ym: String,
    pub short: String,
    pub year: String,
    /// Частки 0…1 від найбільшого стовпчика графіка.
    pub exp: f64,
    pub inc: f64,
    /// Для VoiceOver.
    pub spoken: Phrase,
}

#[derive(uniffi::Record)]
pub struct CategoryCard {
    pub sum: Sum,
    /// Частка серед дев'яти найбільших категорій, як у рядку на Mac.
    pub share: f64,
    pub share_text: String,
    pub count: u32,
    pub subs: Vec<SubRow>,
}

#[derive(uniffi::Record)]
pub struct SubRow {
    /// Без підкатегорії — порожньо, як на Mac. Це ж значення для `OpsQuery.sub`.
    pub name: String,
    pub sum: Sum,
    pub count: u32,
    pub ratio: f64,
    /// Частка в категорії.
    pub share: f64,
    pub share_text: String,
}

#[derive(uniffi::Record)]
pub struct ForecastCard {
    /// «9 днів лишилось».
    pub hint: String,
    /// «≈ 13 164 ₴» ще піде до кінця місяця.
    pub rest: Sum,
    /// Уже витрачена частка прогнозу місяця, 0…1.
    pub fill: f64,
    pub spent: Phrase,
    pub total: Phrase,
    pub trend: Option<Trend>,
}

#[derive(uniffi::Record)]
pub struct Trend {
    /// «▲ 12%».
    pub text: String,
    /// `Bad` — вийде більше, ніж минулого місяця.
    pub tone: Tone,
    /// «до лис 26 (58 240 ₴)».
    pub tail: Phrase,
}

#[derive(uniffi::Record)]
pub struct AccountRow {
    pub name: String,
    /// У валюті рахунку.
    pub balance: Sum,
    /// У валюті показу; `None` — курсу немає або це та сама валюта.
    pub uah: Option<Sum>,
}

/// Операції, що входять у витрати (витрата чи повернення), за період.
fn spending(l: &Ledger, bounds: Option<(Date, Date)>) -> impl Iterator<Item = &Op> {
    let within = bounds.map(|(a, b)| (iso(a), iso(b)));
    l.snap.ops.iter().filter(move |op| {
        matches!(op.kind, OpKind::Spend | OpKind::Refund)
            && within
                .as_ref()
                .is_some_and(|(a, b)| op.date >= *a && op.date <= *b)
    })
}

/// Сума й кількість за ключем, найбільші перші.
fn group<'a>(
    ops: impl Iterator<Item = &'a Op>,
    key: impl Fn(&'a Op) -> &'a str,
) -> Vec<(&'a str, f64, u32)> {
    let mut by: BTreeMap<&str, (f64, u32)> = BTreeMap::new();
    for op in ops {
        let entry = by.entry(key(op)).or_default();
        entry.0 -= op.amount;
        entry.1 = entry.1.saturating_add(1);
    }
    let mut list: Vec<_> = by.into_iter().map(|(k, (s, n))| (k, s, n)).collect();
    list.sort_by(|a, b| b.1.total_cmp(&a.1));
    list
}

/// `calMonths()` на Mac: повні місяці плюс частка останнього.
fn months_between(from: Date, to: Date) -> f64 {
    let whole = (to.y * 12 + to.m) - (from.y * 12 + from.m);
    whole as f64 + to.d as f64 / to.month().len() as f64
}

/// `monthsIn(TX)` на Mac: місяці, в яких щось було.
fn months_with_data(l: &Ledger) -> usize {
    let older = l
        .snap
        .months
        .iter()
        .filter(|m| m.exp != 0.0 || m.inc != 0.0)
        .map(|m| m.ym.as_str());
    let months: BTreeSet<&str> = l
        .snap
        .ops
        .iter()
        .filter_map(|op| op.date.get(0..7))
        .chain(older)
        .collect();
    months.len().max(1)
}

/// `toFixed(0)` на Mac: цілі відсотки; ділити нема на що — нуль.
fn whole_percent(part: f64, of: f64) -> String {
    let value = if of == 0.0 {
        0.0
    } else {
        (part / of * 100.0).round()
    };
    // `+ 0.0` прибирає «-0».
    format!("{}%", value + 0.0)
}

fn average(l: &Ledger, v: &View, p: &Period, from: Date, to: Date, exp: f64) -> (Sum, Phrase) {
    let days = (to.days() - from.days() + 1).max(1);
    let per_day = exp / days as f64;
    if *p != Period::All && days < SHORT_DAYS {
        let note = format!("на день · за {days}{NBSP}дн. періоду");
        return (v.money.plain(per_day), phrase(|_| note.clone()));
    }
    let months = match p {
        Period::All => months_with_data(l) as f64,
        Period::Custom { .. } => days as f64 / MONTH_DAYS,
        _ => months_between(from, to),
    };
    let day = v.money.plain(per_day);
    let note = phrase(|s| {
        format!(
            "на місяць · {} на день · за {days}{NBSP}дн. періоду",
            s(&day)
        )
    });
    (v.money.plain(exp / months), note)
}

#[uniffi::export]
impl Ledger {
    pub fn period_more(&self, period: Period) -> PeriodMore {
        let v = self.view(self.snap.made_at);
        let h = History::of(self);
        let Some((from, mut to)) = range(self, &h, &period) else {
            return PeriodMore {
                net: None,
                average: v.money.plain(0.0),
                average_note: phrase(|_| String::new()),
                merchants: Vec::new(),
            };
        };
        let t = totals(self, &h, from, to);
        // Поточний місяць Mac ділить по останню операцію, а не по «сьогодні».
        if matches!(period, Period::Month { .. }) && h.last >= from {
            to = to.min(h.last);
        }
        let net = (t.inc != 0.0).then(|| {
            let diff = t.inc - t.exp;
            let tone = if diff >= 0.0 { Tone::Good } else { Tone::Bad };
            v.money.signed(diff, tone)
        });
        let (average, average_note) = average(self, &v, &period, from, to, t.exp);
        let list = group(spending(self, range(self, &h, &period)), |op| &op.title);
        let largest = list.first().map_or(0.0, |x| x.1);
        let merchants = list
            .into_iter()
            .take(TOP)
            .map(|(name, sum, count)| NameRow {
                name: name.into(),
                count,
                sum: v.money.plain(sum),
                ratio: ratio(sum, largest),
            })
            .collect();
        PeriodMore {
            net,
            average,
            average_note,
            merchants,
        }
    }

    /// Уся історія, новіші останні.
    pub fn month_bars(&self) -> Vec<MonthBar> {
        let v = self.view(self.snap.made_at);
        let current = &self.snap.month;
        let months: Vec<_> = self
            .snap
            .months
            .iter()
            .rev()
            .map(|m| (&m.ym, m.exp, m.inc))
            .chain([(&current.ym, current.exp, current.inc)])
            .filter_map(|(ym, exp, inc)| Some((Month::parse(ym)?, exp, inc)))
            .collect();
        // Без операцій і місяців графіка немає.
        if months
            .iter()
            .all(|(_, exp, inc)| *exp == 0.0 && *inc == 0.0)
        {
            return Vec::new();
        }
        let largest = months
            .iter()
            .fold(0.0_f64, |top, (_, exp, inc)| top.max(*exp).max(*inc));
        months
            .into_iter()
            .map(|(m, exp, inc)| {
                let (spent, got) = (v.money.plain(exp), v.money.plain(inc));
                let name = format!("{} {}", m.title(), m.y);
                MonthBar {
                    ym: m.key(),
                    short: m.short_title(),
                    year: m.y.to_string(),
                    exp: ratio(exp, largest),
                    inc: ratio(inc, largest),
                    spoken: Phrase {
                        text: format!(
                            "{name}: витрати {}, надходження {}",
                            spent.spoken, got.spoken
                        ),
                        hidden: format!("{name}: {}", hidden_spoken()),
                    },
                }
            })
            .collect()
    }

    pub fn category(&self, period: Period, name: String) -> CategoryCard {
        let v = self.view(self.snap.made_at);
        let h = History::of(self);
        let bounds = range(self, &h, &period);
        let (total, all) = bounds.map_or((0.0, 0.0), |(from, to)| {
            let t = totals(self, &h, from, to);
            let own = t.cats.get(name.as_str()).copied().unwrap_or(0.0);
            let top = t.list().iter().take(CATS_SHOWN).map(|c| c.sum).sum();
            (own, top)
        });
        let subs = group(spending(self, bounds).filter(|op| op.cat == name), |op| {
            op.sub.as_deref().unwrap_or("")
        });
        let count = subs.iter().fold(0u32, |n, x| n.saturating_add(x.2));
        let largest = subs.first().map_or(0.0, |x| x.1);
        let share = ratio(total, all);
        CategoryCard {
            sum: v.money.plain(total),
            share,
            share_text: whole_percent(total, all),
            count,
            subs: subs
                .into_iter()
                .map(|(name, sum, count)| SubRow {
                    name: name.into(),
                    sum: v.money.plain(sum),
                    count,
                    ratio: ratio(sum, largest),
                    share: ratio(sum, total),
                    share_text: whole_percent(sum, total),
                })
                .collect(),
        }
    }

    /// `None` — Mac прогнозу не дав або місяць уже минув.
    pub fn forecast(&self, now: i64) -> Option<ForecastCard> {
        let v = self.view(self.not_before(now));
        let f = self.snap.forecast.as_ref()?;
        let month = Month::parse(&self.snap.month.ym)?;
        if month != v.today.month() {
            return None;
        }
        let passed = self.made_day().d;
        let spent = v.money.plain(f.spent);
        let typ = v.money.plain(f.typ);
        let subs = v.money.plain(f.subs);
        let spent = phrase(|s| {
            let mut text = format!(
                "Витрачено {} за {} · типовий день ≈{NBSP}{}",
                s(&spent),
                days_word(passed),
                s(&typ)
            );
            if f.subs_n > 0 {
                text.push_str(&format!(" · підписок ще на {} ({})", s(&subs), f.subs_n));
            }
            text
        });
        let proj = v.money.plain(f.proj);
        let trend = self
            .snap
            .month
            .prev_total
            .filter(|x| *x != 0.0)
            .map(|before| {
                let diff = (f.proj - before) / before * 100.0;
                let (arrow, tone) = if diff > 0.0 {
                    ('▲', Tone::Bad)
                } else {
                    ('▼', Tone::Good)
                };
                let prev = month.prev();
                let label = Date {
                    y: prev.y,
                    m: prev.m,
                    d: 1,
                };
                let before = v.money.plain(before);
                Trend {
                    text: format!("{arrow} {}%", diff.abs().round()),
                    tone,
                    tail: phrase(|s| {
                        format!(
                            "до {} {:02} ({})",
                            label.short_month(),
                            prev.y.rem_euclid(100),
                            s(&before)
                        )
                    }),
                }
            });
        Some(ForecastCard {
            hint: format!("{} лишилось", days_word(i64::from(f.left))),
            rest: v.money.about(f.rest),
            fill: ratio(f.spent, f.proj),
            spent,
            total: phrase(|s| format!("Місяць разом вийде ≈{NBSP}{}", s(&proj))),
            trend,
        })
    }

    /// Усі категорії операцій за абеткою — як у відборі на Mac.
    pub fn op_cats(&self) -> Vec<CatName> {
        let v = self.view(self.snap.made_at);
        let names: BTreeSet<&str> = self.snap.ops.iter().map(|op| op.cat.as_str()).collect();
        let mut names: Vec<_> = names.into_iter().filter(|n| !n.is_empty()).collect();
        names.sort_by_cached_key(|n| collation(n));
        names
            .into_iter()
            .map(|name| CatName {
                slot: v.slot(name),
                name: name.into(),
            })
            .collect()
    }

    /// Рахунки банку в порядку Mac.
    pub fn accounts(&self) -> Vec<AccountRow> {
        let v = self.view(self.snap.made_at);
        self.snap
            .accounts
            .iter()
            .map(|a| AccountRow {
                name: a.name.clone(),
                balance: sum(a.balance, &a.ccy, Cents::Always, false, Tone::Plain),
                uah: a
                    .uah
                    .filter(|_| a.ccy != self.show.ccy)
                    .map(|uah| v.money.plain(uah)),
            })
            .collect()
    }
}
