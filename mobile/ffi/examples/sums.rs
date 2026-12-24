//! Суми й відбір моста з консолі — для проби `tests/phone_sums.mjs`, яка звіряє
//! їх із Mac.
//!
//! ЛИШЕ ДЛЯ ШТУЧНИХ ДАНИХ: друкує суми й номери операцій у термінал.
//!
//! ```text
//! sums ЗНІМОК.json period=three period=custom:2026-01-02:2026-02-03 \
//!      query=таксі sort=amount:asc brief=month:2026-12:cat:Техніка \
//!      calendar=2026-12 regular=0123456789abcdef subs= inv= work=
//! ```
//!
//! Знімок — JSON від `phoneData()`: спершу його бере `prepare()`, як на Mac.

use std::process::ExitCode;

use groshi_phone::{
    probe_ledger, probe_totals, CurveOf, Half, Ledger, OpFilter, OpSort, OpsQuery, Period, PosRow,
    PriceSpan, Sum,
};
use phone_core::{Allow, Snapshot};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        // Без вмісту файла: помилка називає лише крок.
        Err(why) => {
            eprintln!("помилка: {why}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let (file, specs) = args.split_first().ok_or("вжиток: sums ЗНІМОК.json …")?;
    let json = std::fs::read_to_string(file).map_err(|_| "файл не прочитано")?;
    let now = serde_made_at(&json).ok_or("немає made_at")?;
    let prepared = phone_core::prepare(&json, now, Allow::default()).map_err(|e| e.to_string())?;
    let snap = phone_core::read(prepared.as_bytes()).map_err(|e| e.to_string())?;
    let ledger = probe_ledger(prepared.as_bytes()).ok_or("знімок не відкрито")?;
    println!("bytes\t{}", prepared.as_bytes().len());
    for spec in specs {
        let (kind, value) = spec.split_once('=').ok_or("невідомий запит")?;
        match kind {
            "period" => totals(&ledger, spec, &period(value)?)?,
            "query" => ids(&ledger, &snap, spec, query(value, OpSort::Date, false), now),
            "sort" => {
                let (by, way) = value.split_once(':').ok_or("невідомий порядок")?;
                let by = match by {
                    "date" => OpSort::Date,
                    "amount" => OpSort::Amount,
                    "merchant" => OpSort::Merchant,
                    "category" => OpSort::Category,
                    _ => return Err("невідомий порядок".into()),
                };
                ids(&ledger, &snap, spec, query("", by, way == "asc"), now);
            }
            "brief" => {
                // `month:РРРР-ММ:cat|merchant:назва`; назва може мати двокрапку.
                let parts: Vec<&str> = value.splitn(4, ':').collect();
                let [_, ym, by, name] = parts[..] else {
                    return Err("невідомий рядок".into());
                };
                let mut q = query("", OpSort::Date, false);
                q.period = Period::Month { ym: ym.into() };
                match by {
                    "cat" => q.cat = Some(name.into()),
                    "merchant" => q.merchant = Some(name.into()),
                    _ => return Err("невідомий рядок".into()),
                }
                let rows = ledger.brief(q, now).rows;
                print_ids(&snap, spec, rows.into_iter().map(|r| r.id));
            }
            "regular" => {
                let mut q = query("", OpSort::Date, false);
                q.regular = Some(value.into());
                ids(&ledger, &snap, spec, q, now);
            }
            "calendar" => calendar(&ledger, spec, value, now),
            "subs" => subs(&ledger, now),
            "inv" => inv(&ledger, now),
            "work" => work(&ledger, now),
            _ => return Err("невідомий запит".into()),
        }
    }
    Ok(())
}

/// `made_at` без розбору всього JSON: власного `serde_json` прикладу не треба.
fn serde_made_at(json: &str) -> Option<i64> {
    let rest = json.split_once("\"made_at\":")?.1.trim_start();
    let end = rest.find(|c: char| !c.is_ascii_digit())?;
    rest.get(..end)?.parse().ok()
}

fn period(value: &str) -> Result<Period, String> {
    let parts: Vec<&str> = value.split(':').collect();
    Ok(match parts.as_slice() {
        ["month", ym] => Period::Month { ym: (*ym).into() },
        ["three"] => Period::Three,
        ["half"] => Period::Half,
        ["year"] => Period::Year,
        ["all"] => Period::All,
        ["custom", from, to] => Period::Custom {
            from: (*from).into(),
            to: (*to).into(),
        },
        _ => return Err("невідомий період".into()),
    })
}

fn query(text: &str, sort: OpSort, ascending: bool) -> OpsQuery {
    OpsQuery {
        filter: OpFilter::All,
        query: text.into(),
        period: Period::All,
        cat: None,
        sub: None,
        merchant: None,
        regular: None,
        counted: false,
        sort,
        ascending,
    }
}

fn totals(ledger: &Ledger, spec: &str, period: &Period) -> Result<(), String> {
    let (exp, inc, cats) = probe_totals(ledger, period).ok_or("періоду немає")?;
    println!("total\t{spec}\t{exp}\t{inc}");
    for (name, sum) in cats {
        println!("cat\t{spec}\t{name}\t{sum}");
    }
    Ok(())
}

/// Суми — готовими рядками моста: їх і бачить людина.
fn calendar(ledger: &Ledger, spec: &str, ym: &str, now: i64) {
    let m = ledger.pay_month(now, Some(ym.into()));
    let (out, inc, left) = (m.out.text, m.inc.text, m.left.text);
    println!("calendar\t{spec}\t{}\t{out}\t{inc}\t{left}", m.ym);
    for r in m.rows {
        let sum = r.sum.map_or_else(String::new, |s| s.text);
        println!("pay\t{spec}\t{}\t{}\t{sum}\t{}", r.day, r.title, r.past);
    }
}

fn subs(ledger: &Ledger, now: i64) {
    let r = ledger.regulars(now);
    println!("subs\t{}\t{}\t{}", r.month.text, r.year.text, r.count);
    let lists = [
        ("active", r.active),
        ("stopped", r.stopped),
        ("find", r.finds),
        ("off", r.off),
    ];
    for (kind, list) in lists {
        for r in list {
            let text = |s: Option<groshi_phone::Sum>| s.map_or_else(String::new, |s| s.text);
            let (sum, own) = (text(r.sum), text(r.own));
            let (key, title, sub) = (r.key, r.title, r.sub);
            println!(
                "sub\t{kind}\t{key}\t{title}\t{}\t{sub}\t{sum}\t{own}",
                r.day
            );
        }
    }
}

/// `inv РОЗДІЛ НАЗВА ТЕКСТ`: те саме, що стоїть на екрані.
fn say(part: &str, name: &str, text: &str) {
    println!("inv\t{part}\t{name}\t{text}");
}

/// Без суми в другій валюті: на Mac її тут немає.
fn first(text: &str) -> &str {
    text.split(", ≈").next().unwrap_or_default()
}

fn shown(sum: Option<&Sum>) -> &str {
    sum.map_or("", |s| s.text.as_str())
}

fn half(part: &str, h: &Half) {
    say(part, "разом", &h.total.text);
    for f in &h.facts {
        // «прибутку, +17,7 %»: число є і в словах.
        let word = f.text.split(',').next().unwrap_or_default();
        say(part, word, &format!("{} {}", f.sum.text, f.text));
    }
    for g in &h.groups {
        say(&format!("{part} група"), &g.title, shown(g.sum.as_ref()));
        for r in &g.rows {
            let [sum, gain, day] = [&r.sum, &r.gain, &r.day].map(|s| shown(s.as_ref()));
            let text = format!("{} | {sum} | {gain} | {day}", r.line.text);
            say(&format!("{part} рядок"), &r.symbol, &text);
        }
    }
}

/// Лінію звіряємо в кожній точці: саме її телефон рахує сам.
fn curve(ledger: &Ledger, now: i64, part: &str, of: &CurveOf) {
    let mut at = 0;
    while let Some(p) = ledger.curve_point(now, of.clone(), at) {
        let note = p.note.map_or_else(String::new, |n| n.text);
        say(part, &p.title, &format!("{} | {note}", p.sum.text));
        at += 1;
    }
}

fn asset(ledger: &Ledger, now: i64, r: PosRow) {
    let part = format!("папір {}", r.symbol);
    let Some(a) = ledger.asset(now, r.key.clone()) else {
        return;
    };
    say(&part, "ціна", shown(a.price.as_ref()));
    for x in &a.spans {
        say(&format!("{part} зміна"), &x.title, &x.change.text);
    }
    for x in a.mine.iter().chain(&a.facts) {
        say(&part, &x.label, &x.text);
    }
    for d in &a.deals {
        let [sum, result] = [&d.sum, &d.result].map(|s| shown(s.as_ref()));
        say(
            &format!("{part} угода"),
            &d.title,
            &format!("{} | {sum} | {result}", d.line.text),
        );
    }
    if !a.spans.is_empty() {
        let of = CurveOf::Price {
            key: r.key,
            span: PriceSpan::Year,
        };
        curve(ledger, now, &format!("{part} лінія"), &of);
    }
}

fn inv(ledger: &Ledger, now: i64) {
    let p = ledger.port(now);
    for (part, h) in [("папери", &p.papers), ("крипта", &p.coins)] {
        if let Some(h) = h {
            half(part, h);
        }
    }
    for x in &p.plats {
        say(
            "платформа",
            &x.name,
            &format!("{} {}", shown(x.sum.as_ref()), x.share),
        );
    }
    for w in &p.windows {
        let Some(m) = ledger.port_moves(now, w.window) else {
            continue;
        };
        for t in m.tiles {
            say(&format!("вікно {}", w.title), &t.title, &t.value.text);
        }
        say(&format!("вікно {} примітка", w.title), "", &m.note.text);
        for profit in [true, false] {
            let kind = if profit {
                "дохід"
            } else {
                "вартість"
            };
            let of = CurveOf::Papers {
                window: w.window,
                profit,
            };
            curve(ledger, now, &format!("лінія {} {kind}", w.title), &of);
        }
    }
    curve(ledger, now, "лінія крипти", &CurveOf::Coins);
    curve(ledger, now, "лінія цілі", &CurveOf::Goal);
    if let Some(d) = ledger.divs(now) {
        for w in d.windows {
            let part = format!("дивіденди {}", w.title);
            say(&part, "разом", &w.total.text);
            for f in w.facts {
                say(&part, &f.text, &f.sum.text);
            }
            for b in w.who {
                say(
                    &format!("{part} хто"),
                    &b.name,
                    &format!("{} {} {}", b.note, b.share, b.sum.text),
                );
            }
            for b in w.bars {
                let Some(m) = ledger.div_month(now, b.ym.clone()) else {
                    continue;
                };
                let who: Vec<_> = m
                    .rows
                    .iter()
                    .map(|r| format!("{} {}", r.symbol, r.sum.text))
                    .collect();
                say(
                    &format!("{part} місяць"),
                    &b.ym,
                    &format!("{} | {}", m.sum.text, who.join(" ")),
                );
            }
        }
        for n in d.next {
            say("очікується", &n.symbol, &n.sum.text);
        }
        say(
            "очікується примітка",
            "",
            &d.ahead.map_or_else(String::new, |p| p.text),
        );
    }
    if let Some(s) = ledger.port_split(now) {
        for t in s.tabs {
            for b in t.bars {
                let text = format!("{} | {} | {}", b.share, b.sum.text, b.note);
                say(&format!("розподіл {}", t.title), &b.name, &text);
            }
        }
        for x in s.steps {
            say("кроки", &x.title, &x.sum.text);
        }
    }
    if let Some(g) = ledger.goal(now) {
        say(
            "ціль",
            "готово",
            &format!("{} {}", g.done_text, first(&g.target.text)),
        );
        say("ціль", "коли", &g.when);
        for r in g.rows {
            say("ціль", &r.label, &r.text);
        }
        say("ціль", "обрій", &g.horizon_text.text);
    }
    if let Some(t) = ledger.taxes(now) {
        for y in t.years {
            let part = format!("податки {}", y.year);
            for r in y.rows {
                say(&part, &r.title, &r.sum.text);
            }
            say(&part, "разом", &y.total.text);
        }
        for b in t.realized {
            say("результат", &b.name, &b.sum.text);
        }
        say("результат", "успішних", &t.wins.unwrap_or_default());
    }
    for w in ledger.watch() {
        let [price, day, target] = [&w.price, &w.day, &w.target].map(|s| shown(s.as_ref()));
        say(
            "стежу",
            &w.symbol,
            &format!("{price} | {day} | {target} | {}", w.range),
        );
    }
    let rows = p.papers.into_iter().chain(p.coins).flat_map(|h| h.groups);
    for r in rows.flat_map(|g| g.rows) {
        asset(ledger, now, r);
    }
}

/// Податки ФОП і борги.
fn work(ledger: &Ledger, now: i64) {
    let say = |part: &str, name: &str, text: &str| println!("work\t{part}\t{name}\t{text}");
    if let Some(f) = ledger.fop(now) {
        say("рік", &f.year, &f.total.text);
        for r in f.rows {
            say("податок", &r.title, &format!("{} | {}", r.sum.text, r.sub));
        }
        for q in f.quarters {
            let text = format!("{} | {}", q.income.text, q.taxes.text);
            say("квартал", &q.name, &text);
        }
        for t in f.terms {
            say("строк", &t.title, &t.date);
        }
    }
    let d = ledger.debts(now);
    say(
        "борги",
        &d.note,
        &format!("{} | {}", d.total.text, shown(d.total_alt.as_ref())),
    );
    for p in d.people {
        say("людина", &p.who, &format!("{} | {}", p.sum.text, p.count));
        for r in p.items {
            say("борг", &p.who, &r.sum.text);
        }
    }
    for r in d.back {
        say("повернуто", &r.title, &r.sum.text);
    }
}

fn ids(ledger: &Ledger, snap: &Snapshot, spec: &str, query: OpsQuery, now: i64) {
    let rows = ledger.ops(now, query).days.into_iter().flat_map(|d| d.rows);
    print_ids(snap, spec, rows.map(|r| r.id));
}

/// Номери рядків — `id` операцій Mac.
fn print_ids(snap: &Snapshot, spec: &str, rows: impl Iterator<Item = u32>) {
    let found: Vec<String> = rows
        .map(|id| {
            usize::try_from(id)
                .ok()
                .and_then(|i| snap.ops.get(i))
                .and_then(|op| op.id.clone())
                .unwrap_or_else(|| format!("#{id}"))
        })
        .collect();
    println!("ids\t{spec}\t{}", found.join(","));
}
