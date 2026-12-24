//! Штучні знімки для симулятора й тестів; у збірку без `demo` не потрапляють.

use std::collections::BTreeMap;

use phone_core::invest::Kind;
use phone_core::{
    Account, Advisor, Cat, Chat, Choice, Debt, EditCat, Every, FopQuarter, Invoice, Limit, Model,
    MonthSum, Op, OpKind, Orig, Pay, PayKind, Position, Regular, Said, Snapshot, Suggest,
};

use super::Ledger;
use crate::when::Date;

const DEMO: &[u8] = include_bytes!("../../../../phone-core/tests/demo.json");

/// Невідома назва — `None`.
pub(crate) fn make(name: &str) -> Option<Ledger> {
    let mut snap = phone_core::read(DEMO).ok()?;
    let mut stale = false;
    advisor(&mut snap);
    match name {
        "live" => {}
        "noask" => (snap.can_ask, snap.advisor) = (false, None),
        // Давність задає `now` екрана.
        "old" => stale = true,
        "empty" => empty(&mut snap),
        "usd" => {
            snap.base.ccy = "USD".into();
            snap.base.k = 41.5;
        }
        "long" => long(&mut snap),
        "solo" => solo(&mut snap),
        "edge" => edge(&mut snap),
        "sold" => sold(&mut snap),
        _ => return None,
    }
    let saved_at = snap.made_at;
    Some(Ledger::new(snap, saved_at, stale))
}

#[cfg(feature = "demo")]
#[uniffi::export]
pub fn demo_ledger(name: String) -> Option<std::sync::Arc<Ledger>> {
    make(&name).map(std::sync::Arc::new)
}

/// Для проби `tests/phone_sums.mjs`: знімок із її штучних даних, після `prepare()`.
#[cfg(feature = "demo")]
pub fn probe_ledger(bytes: &[u8]) -> Option<Ledger> {
    let snap = phone_core::read(bytes).ok()?;
    let saved_at = snap.made_at;
    Some(Ledger::new(snap, saved_at, false))
}

#[cfg(feature = "demo")]
pub type ProbeTotals = (f64, f64, Vec<(String, f64)>);

/// Витрати, надходження й категорії періоду без округлення: рядки екрана
/// копійок не мають, а проба звіряє з Mac до копійки.
#[cfg(feature = "demo")]
pub fn probe_totals(l: &Ledger, period: &crate::period::Period) -> Option<ProbeTotals> {
    use crate::period::{range, totals, History};
    let h = History::of(l);
    let (from, to) = range(l, &h, period)?;
    let t = totals(l, &h, from, to);
    let cats = t.list().into_iter().map(|c| (c.name, c.sum)).collect();
    Some((t.exp, t.inc, cats))
}

/// Папери продано, лишилася крипта: податки й дивіденди нікуди не ділися.
fn sold(snap: &mut Snapshot) {
    snap.positions
        .retain(|p| p.card.as_ref().is_some_and(|c| c.crypto));
    snap.capital.inv_day = None;
    if let Some(i) = &mut snap.invest {
        (i.sec, i.cost, i.day, i.goal, i.plan) = (0.0, None, None, None, None);
        (i.div_year, i.div_next) = (0.0, Vec::new());
        i.by_pos.clear();
        i.by_sect.clear();
        i.by_ctry.clear();
        i.by_ccy.clear();
        for (p, (sum, pct)) in i.plats.iter_mut().zip([(0.0, 0.0), (i.cry, 100.0)]) {
            (p.sum, p.pct) = (sum, pct);
        }
    }
}

/// Копія зі старого Mac: курсів і підписок немає, платежі лише попереду.
fn solo(s: &mut Snapshot) {
    s.rates.clear();
    s.calendar = None;
    s.subs.clear();
    s.finds.clear();
    (s.subs_off, s.can_sub_off) = (None, false);
    (s.subs_month, s.subs_year) = (None, None);
    s.invest = None;
    for p in &mut s.positions {
        p.card = None;
    }
    (s.fop, s.debts_back) = (None, Vec::new());
    for d in &mut s.debts {
        (d.title, d.person, d.key, d.op) = (None, None, None, None);
    }
    // Правок операцій, боргів і підписок старий Mac не знає.
    s.edit = None;
    for op in &mut s.ops {
        op.tag_key = None;
    }
    let today = Date::at(s.made_at, s.utc_min);
    let last = today.month().next();
    s.pays
        .retain(|p| Date::parse(&p.date).is_some_and(|d| d >= today && d.month() <= last));
}

fn empty(s: &mut Snapshot) {
    let src = &mut s.sources;
    (src.mono, src.ibkr, src.binance, src.quotes, src.fx) = (None, None, None, None, None);
    src.auto_sync_min = 0;
    let c = &mut s.capital;
    (c.total, c.bank, c.inv, c.other, c.inv_day) = (0.0, None, None, 0.0, None);
    let m = &mut s.month;
    (m.exp, m.inc, m.prev_same_days, m.prev_total) = (0.0, 0.0, None, None);
    s.history.clear();
    s.cats.clear();
    s.months.clear();
    s.ops.clear();
    s.pays.clear();
    s.subs.clear();
    s.finds.clear();
    s.subs_off = Some(Vec::new());
    (s.subs_month, s.subs_year) = (Some(0.0), Some(0.0));
    s.positions.clear();
    s.invest = None;
    s.invoices.clear();
    s.debts.clear();
    s.debts_back.clear();
    s.fop = None;
    s.mccs.clear();
    s.accounts.clear();
    s.forecast = None;
    if let Some(a) = &mut s.advisor {
        a.chats.clear();
    }
}

/// Відповідь, яку «пише» фальшивий Mac і яка лежить у першій розмові.
pub(crate) const ANSWER: &str = "У грудні найбільше пішло на житло — понад половину всіх витрат.

| Категорія | Грудень | Частка |
|---|---|---|
| Житло | 21 370 ₴ | 51% |
| Техніка | 5 890 ₴ | 14% |
| Продукти | 5 720 ₴ | 14% |
| Здоровʼя | 3 884 ₴ | 9% |
| Кафе | 1 624 ₴ | 4% |

## Що можна зробити
- Переглянути підписки: вимкнути ті, якими не користуєтеся.
- Поставити місячну межу на техніку й кафе.";

pub(crate) const WHO: &str = "Claude Code · sonnet";

/// Вкладка «Порадник» із розмовами, датованими від миті знімка.
fn advisor(s: &mut Snapshot) {
    let made = s.made_at;
    let said = |mine, text: &str| Said {
        mine,
        text: text.into(),
        part: false,
        note: (!mine).then(|| "Дивився категорії по місяцях".into()),
        error: None,
    };
    let talk = |turns: &[(&str, &str)]| -> Vec<Said> {
        turns
            .iter()
            .flat_map(|(q, a)| [said(true, q), said(false, a)])
            .collect()
    };
    let chat = |id: &str, title: &str, ago: i64, who: &str, msgs| Chat {
        id: id.into(),
        title: title.into(),
        at: made - ago,
        who: who.into(),
        hidden: who == WHO,
        phone: false,
        live: None,
        by: if who == WHO { "cc" } else { "local" }.into(),
        model: None,
        msgs,
    };
    let day = 86_400;
    let mut spending = chat(
        "c4",
        "Куди йдуть мої гроші?",
        600,
        WHO,
        talk(&[
            (
                "Скільки я витратив у грудні?",
                "За грудень вийшло **41 996 ₴**, з них житло — 21 370 ₴.",
            ),
            ("Куди йдуть мої гроші?", ANSWER),
        ]),
    );
    spending.phone = true;
    let chats = vec![
        spending,
        chat(
            "c3",
            "Чи вистачить на податки у січні",
            3 * day,
            WHO,
            talk(&[
                (
                    "Чи вистачить на податки у січні?",
                    "Так: на рахунку ФОП більше, ніж треба сплатити.",
                ),
                (
                    "Коли останній день?",
                    "Дивіться картку «Податки ФОП»: там обидва строки.",
                ),
                (
                    "Скільки відкласти щомісяця?",
                    "Приблизно шосту частину доходу: це з запасом.",
                ),
            ]),
        ),
        chat(
            "c2",
            "Що з портфелем і ринком",
            5 * day,
            "LM Studio · qwen",
            talk(&[(
                "Що з моїм портфелем і ринком?",
                "Найбільша позиція — понад чверть портфеля. Це головний ризик.",
            )]),
        ),
        chat(
            "c1",
            "Як мені скоротити витрати",
            9 * day,
            WHO,
            talk(&[
                (
                    "Як мені скоротити витрати?",
                    "Почніть із підписок і кафе: там найлегша економія.",
                ),
                (
                    "Які підписки зайві?",
                    "Ті, за які платите, а відкриваєте рідко.",
                ),
                ("А кафе?", "Межа на тиждень працює краще, ніж на місяць."),
                (
                    "Скільки зекономлю за рік?",
                    "Орієнтовно **12 000 ₴**, якщо триматися межі.",
                ),
            ]),
        ),
    ];
    let suggest = |title: &str, text: &str| Suggest {
        title: title.into(),
        text: text.into(),
    };
    s.can_ask = true;
    s.advisor = Some(Advisor {
        who: WHO.into(),
        hidden: true,
        limits: vec![Limit {
            text: "5 год: 42% · до 18:00".into(),
            alarm: false,
            // Без строку: демо живе за справжнім годинником і ліміт інакше зник би.
            until: None,
        }],
        blocked: None,
        // Ті самі, що `ADV_SUGGEST` на Mac.
        suggest: vec![
            suggest(
                "Куди йдуть гроші",
                "Куди йдуть мої гроші? Розбери витрати за останні місяці по категоріях і покажи, що змінилось.",
            ),
            suggest(
                "Як скоротити витрати",
                "Як мені скоротити витрати? Назви 1–3 найреальніші кроки з оцінкою економії в ₴ на місяць.",
            ),
            suggest(
                "Що з портфелем і ринком",
                "Що з моїм портфелем і станом ринку зараз? Які є варіанти, з плюсами й ризиками?",
            ),
        ],
        chats,
        older: 0,
        by: "cc".into(),
        choices: choices(),
    });
}

/// Що можна вибрати: Claude — як його віддає `claude`, локальна модель без рівнів.
fn choices() -> Vec<Choice> {
    let model = |id: &str, name: &str, about: &str, efforts: usize| Model {
        id: id.into(),
        name: name.into(),
        about: about.into(),
        efforts: ["default", "low", "medium", "high", "xhigh", "max"]
            .iter()
            .take(efforts)
            .map(|e| e.to_string())
            .collect(),
    };
    vec![
        Choice {
            by: "cc".into(),
            name: "Claude Code".into(),
            model: "sonnet".into(),
            effort: "default".into(),
            models: vec![
                model(
                    "default",
                    "Default (recommended)",
                    "Opus 5.6 · Best for complex tasks",
                    6,
                ),
                model(
                    "sonnet",
                    "Sonnet",
                    "Sonnet 5.6 · Best for everyday tasks",
                    6,
                ),
                model("haiku", "Haiku", "Haiku 5.5 · Fastest for quick answers", 0),
            ],
        },
        Choice {
            by: "local".into(),
            name: "LM Studio".into(),
            model: "qwen".into(),
            effort: "default".into(),
            models: vec![model("qwen", "Qwen3 30B · 17,4 ГБ", "", 0)],
        },
    ]
}

/// Витрати, надходження й категорії місяця — так, як їх порахував би Mac.
fn totals<'a>(ops: impl Iterator<Item = &'a Op>) -> (f64, f64, Vec<Cat>) {
    let (mut exp, mut inc) = (0.0, 0.0);
    let mut by: BTreeMap<&str, f64> = BTreeMap::new();
    for op in ops {
        match op.kind {
            OpKind::Spend | OpKind::Refund => {
                exp -= op.amount;
                *by.entry(&op.cat).or_default() -= op.amount;
            }
            OpKind::Income => inc += op.amount,
            OpKind::Move => {}
        }
    }
    let mut cats: Vec<Cat> = by
        .into_iter()
        .map(|(name, sum)| Cat {
            name: name.into(),
            sum,
        })
        .collect();
    cats.sort_by(|a, b| b.sum.total_cmp(&a.sum));
    (exp, inc, cats)
}

/// Близько 4000 операцій за два роки з тих самих вигаданих назв.
fn long(s: &mut Snapshot) {
    let templates = s.ops.clone();
    let today = Date::at(s.made_at, s.utc_min);
    let mut source = templates.iter().cycle();
    let mut ops = Vec::new();
    let mut n = 0u32;
    for back in 0..730 {
        let date = Date::from_days(today.days() - back);
        // 5 або 6 на день.
        for slot in 0..5 + u32::from(back % 2 == 0) {
            let Some(op) = source.next() else { break };
            let mut op = op.clone();
            n += 1;
            op.date = format!("{}-{:02}", date.month().key(), date.d);
            op.time = Some(format!("{:02}:{:02}", 21 - slot * 2, n * 7 % 60));
            // Цілі гривні: суми місяця мають збігатися точно.
            op.amount = (op.amount * f64::from(50 + n * 13 % 100) / 600.0).round();
            op.hold = back == 0;
            // Кілька підкатегорій і порожня — щоб було що розгортати.
            op.sub = match n % 4 {
                0 => Some("Разове".into()),
                1 => None,
                _ => op.sub,
            };
            // Суму в валюті рахунку разом із гривневою не перераховуємо.
            op.orig = None;
            op.in_op = None;
            op.rate = None;
            // Копії одного шаблону не мають ділити `id` і пари.
            op.id = Some(format!("l{n}"));
            (op.refund_of, op.refunded_by, op.pair) = (None, None, None);
            ops.push(op);
        }
    }

    let this = today.month().key();
    let in_month = |key: &str| totals(ops.iter().filter(|o| o.date.starts_with(key)));
    let (exp, inc, cats) = in_month(&this);
    let mut months = Vec::new();
    let oldest = Date::from_days(today.days() - 729).month();
    let mut month = today.month().prev();
    while month >= oldest {
        let key = month.key();
        let (exp, inc, cats) = in_month(&key);
        months.push(MonthSum {
            ym: key,
            exp,
            inc,
            cats,
        });
        month = month.prev();
    }
    let prev = today.month().prev().key();
    let same = totals(ops.iter().filter(|o| {
        o.date.starts_with(&prev) && Date::parse(&o.date).is_some_and(|d| d.d <= today.d)
    }))
    .0;
    s.month.exp = exp;
    s.month.inc = inc;
    s.month.prev_same_days = Some(same);
    s.month.prev_total = months.first().map(|m| m.exp);
    s.cats = cats;
    s.months = months;
    for r in s.subs.iter_mut().chain(&mut s.finds) {
        r.ops = (0u32..)
            .zip(&ops)
            .filter(|(_, op)| op.title == r.name)
            .map(|(i, _)| i)
            .collect();
    }
    s.ops = ops;
}

/// Незручні значення, на які екран має бути готовий.
fn edge(s: &mut Snapshot) {
    let long_name = "Майстерня вигаданих речей із надзвичайно довгою назвою «Три тихі сови»";
    let op = |time: &str, kind, title: &str, cat: &str, amount, hold| Op {
        date: "2026-12-22".into(),
        time: Some(time.into()),
        kind,
        title: title.into(),
        cat: cat.into(),
        amount,
        account: "Картка з дуже довгою назвою для щоденних витрат".into(),
        hold,
        orig: None,
        id: None,
        sub: None,
        mcc: None,
        comment: None,
        counter: None,
        note: None,
        memo: None,
        tag: None,
        cashback: None,
        commission: None,
        balance: None,
        in_op: None,
        rate: None,
        refund_of: None,
        refund: false,
        refunded_by: None,
        pair: None,
        manual: false,
        memo_masked: false,
        tag_key: None,
    };
    if let Some(edit) = &mut s.edit {
        edit.cats.insert(
            0,
            EditCat {
                name: long_name.into(),
                subs: vec![long_name.into()],
            },
        );
        edit.who.insert(0, long_name.into());
    }
    let mut ops = vec![
        op("23:50", OpKind::Spend, long_name, "Подарунки", -0.4, false),
        op(
            "23:40",
            OpKind::Income,
            long_name,
            "Дохід",
            12_345_678.9,
            false,
        ),
        op(
            "23:30",
            OpKind::Move,
            "Між своїми",
            "Переказ",
            -2_500_000.0,
            false,
        ),
        op(
            "23:20",
            OpKind::Spend,
            "Заправка",
            "Транспорт",
            -1500.0,
            true,
        ),
    ];
    // Довга сума у валюті рахунку: їй теж треба вміститися в шторку.
    // Перші два рядки: списання (його відкриває `-sheet op`) і надходження.
    for (op, amount) in ops.iter_mut().zip([-297_486.24, 297_486.24]) {
        op.orig = Some(Orig {
            amount,
            ccy: "EUR".into(),
        });
    }
    if let [first, _, third, ..] = ops.as_mut_slice() {
        first.pair = Some("edge3".into());
        third.id = Some("edge3".into());
    }
    // Картка з усіма рядками одразу: їм усім треба вміститися в шторку.
    if let Some(op) = ops.first_mut() {
        op.id = Some("edge1".into());
        op.sub = Some(long_name.into());
        op.mcc = Some(5411);
        op.comment = Some(format!("{long_name}. {long_name}"));
        op.counter = Some(long_name.into());
        op.note = Some(long_name.into());
        op.memo = Some(long_name.into());
        op.tag = Some("борг · Оленка · повернуто".into());
        op.cashback = Some(12.34);
        op.commission = Some(5.0);
        op.balance = Some(12_345_678.9);
        op.rate = Some(48.5);
        op.in_op = op.orig.clone();
        op.manual = true;
    }
    s.accounts.push(Account {
        name: long_name.into(),
        ccy: "PLN".into(),
        balance: 1_234_567.5,
        uah: None,
    });
    let shift = u32::try_from(ops.len()).unwrap_or(0);
    for r in s.subs.iter_mut().chain(&mut s.finds) {
        r.ops.iter_mut().for_each(|i| *i += shift);
    }
    ops.append(&mut s.ops);
    s.ops = ops;
    // Курсу злотого немає: лишається власна сума.
    s.subs.push(Regular {
        key: "3a0c6f823a0c6f82".into(),
        mark: Some("9c1d2e3f9c1d2e3f".into()),
        name: long_name.into(),
        cat: long_name.into(),
        period: Every::TwoWeeks,
        amount: None,
        orig: Some(Orig {
            amount: 1_234_567.5,
            ccy: "PLN".into(),
        }),
        month: None,
        last: Some("2026-12-20".into()),
        next: Some("2027-01-03".into()),
        live: true,
        note: Some(format!("{long_name}. {long_name}")),
        why: Some("додано вручну".into()),
        conf: None,
        ops: vec![0],
        masked: Vec::new(),
    });
    if let (Some(off), Some(long)) = (&mut s.subs_off, s.subs.last()) {
        off.push(Regular {
            key: "5d8fa2165d8fa216".into(),
            live: false,
            ..long.clone()
        });
    }
    s.capital.total = 48_765_432.0;
    let mut card = s.positions.last().and_then(|p| p.card.clone());
    if let Some(c) = &mut card {
        (c.kind, c.ccy) = (Kind::Stock, "XXX".into());
        (c.price, c.gain, c.part, c.quote) = (None, None, None, None);
        c.qty = Some(1_234_567.89);
        c.thesis = Some(format!("{long_name}. {long_name}. {long_name}"));
        for d in &mut c.deals {
            (d.ccy, d.amount) = ("XXX".into(), Some(-12_345_678.9));
            d.note = Some(long_name.into());
        }
    }
    s.positions.push(Position {
        symbol: "NOVA".into(),
        name: long_name.into(),
        value: None,
        share: None,
        day_pct: None,
        total_pct: None,
        card,
    });
    if let Some(i) = &mut s.invest {
        // Звіт щойно підключили: історії ще немає, ціни дня теж.
        i.day = None;
        i.warn = vec!["Рядок звіту без тікера пропущено".into()];
        for slice in i.by_ctry.iter_mut().chain(&mut i.by_sect) {
            slice.name = long_name.into();
        }
        for w in &mut i.watch {
            w.name = long_name.into();
        }
    }
    s.invoices.push(Invoice {
        client: long_name.into(),
        no: "2026-099".into(),
        amount: 1_234_567.5,
        ccy: "PLN".into(),
        date: None,
        due: None,
        paid: None,
        uah: None,
        project: None,
        doc: false,
        masked: Vec::new(),
    });
    s.pays.push(Pay {
        date: "2026-12-29".into(),
        kind: PayKind::Invc,
        title: long_name.into(),
        amount: None,
        no: None,
    });
    for d in &mut s.debts {
        d.person = d.person.map(|n| n + 1);
    }
    let debt = Debt {
        who: long_name.into(),
        note: Some(long_name.into()),
        date: None,
        amount: 3_000_000.0,
        title: Some(long_name.into()),
        person: Some(0),
        key: Some("7a1b2c3d7a1b2c3d".into()),
        op: None,
        masked: Vec::new(),
    };
    s.debts_back.push(Debt {
        person: None,
        key: Some("8b2c3d4e8b2c3d4e".into()),
        ..debt.clone()
    });
    s.debts.insert(0, debt);
    // Фіксований податок, два рахунки й строки, що ще попереду; дати вигадані.
    if let Some(f) = &mut s.fop {
        (f.account, f.accounts_n) = (None, 2);
        (f.ep_pct, f.vz_pct) = (None, None);
        (f.last_year, f.last_q) = (f.year - 1, 4);
        (f.declare, f.pay) = ("2026-12-27".into(), "2027-01-06".into());
        f.quarters.truncate(1);
        f.quarters.insert(
            0,
            FopQuarter {
                year: f.year - 1,
                q: 4,
                income: 12_345_678.0,
                ep: 617_283.9,
                vz: 123_456.78,
            },
        );
    }
}
