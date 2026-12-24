//! Клієнт Monobank personal API.
//!
//! ЧОМУ ОПИТУВАННЯ, А НЕ ВЕБХУК
//! Вебхук вимагає постійно доступного HTTPS-адреса й того, щоб токен лежав
//! на сервері. Це десктопна апка на одній машині — сервера немає й не буде.
//! Банк віддає виписку одразу, тож опитування раз на кілька хвилин дає ту
//! саму свіжість без жодної інфраструктури.
//!
//! ЛІМІТИ БАНКУ (документовані)
//!   · не частіше ніж 1 запит на 60 секунд — і на client-info, і на statement;
//!   · вікно виписки — не більше 31 доби + 1 година (2 682 000 с).
//! Тому історія тягнеться вікнами по 30 діб із паузою між запитами, а
//! звичайне оновлення бере лише останні дні.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

const BASE: &str = "https://api.monobank.ua";
/// Банк дає рівно 31 добу + 1 годину. Беремо 31 добу: на рік це 12 вікон
/// замість 13, тобто на одну хвилину очікування менше на кожному рахунку.
pub const WINDOW: i64 = 31 * 86_400;
const GAP: u64 = 62; // ліміт 60 с; +2 с щоб не впертись у межу через дрейф годинника

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub title: String,
    pub kind: String,   // black / white / fop / platinum / iron / jar
    pub currency: i64,
    pub balance: f64,
    pub iban: String,
    pub masked: Vec<String>,
    /// Цільова сума банки (грн). Тільки для kind=jar і тільки коли
    /// власник її поставив — фронтенд малює прогрес до цілі.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub stage: String,
    pub account: String,
    pub done: usize,
    pub total: usize,
    pub added: usize,
    pub wait: u64,
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        // Перенаправлення можуть віддати токени іншому вузлу; API мають фіксовані адреси.
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .referer(false)
        .timeout(Duration::from_secs(30))
        .user_agent("Groshi/1.0")
        .build()
        .map_err(|e| e.without_url().to_string())
}

async fn get(token: &str, path: &str) -> Result<Value, String> {
    let c = client()?;
    let mut tries = 0;
    loop {
        tries += 1;
        let r = c
            .get(format!("{BASE}{path}"))
            .header("X-Token", token)
            .send()
            .await
            .map_err(|e| format!("мережа: {}", e.without_url()))?;
        let code = r.status().as_u16();
        let body = r.text().await.unwrap_or_default();
        match code {
            200 => {
                return serde_json::from_str(&body)
                    .map_err(|_| "Відповідь банку не читається".to_string())
            }
            401 | 403 => return Err("Токен відхилено банком. Перевірте його в налаштуваннях.".into()),
            // 429 — впертись у ліміт це нормально: чекаємо й пробуємо ще
            429 => {
                if tries > 5 {
                    return Err("Банк тримає ліміт запитів. Спробуйте за кілька хвилин.".into());
                }
                tokio::time::sleep(Duration::from_secs(GAP)).await;
            }
            _ => {
                if tries > 3 {
                    // Сервер або проксі може повторити токен у тілі помилки.
                    return Err(format!("Банк відповів {code}"));
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

/// Рахунки й банки. Дає ще й імена, щоб у списку операцій було видно,
/// звідки саме пішли гроші.
pub async fn accounts(token: &str) -> Result<(Vec<Account>, String), String> {
    let v = get(token, "/personal/client-info").await?;
    /* Імʼя власника потрібне, щоб упізнати переказ самому собі: банк у
       такій операції пише в counterName саме його, і без цього знання
       зарахування виглядає як дохід ззовні. */
    let owner = v.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let mut out = Vec::new();

    if let Some(list) = v.get("accounts").and_then(|x| x.as_array()) {
        for a in list {
            let kind = a.get("type").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let ccy = a.get("currencyCode").and_then(|x| x.as_i64()).unwrap_or(980);
            let iban = a.get("iban").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let masked: Vec<String> = a
                .get("maskedPan")
                .and_then(|x| x.as_array())
                .map(|v| v.iter().filter_map(|s| s.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let title = format!(
                "{} {}",
                match kind.as_str() {
                    "black" => "Чорна",
                    "white" => "Біла",
                    "platinum" => "Платинум",
                    "iron" => "Айрон",
                    "fop" => "ФОП",
                    "yellow" => "Жовта",
                    _ => "Рахунок",
                },
                ccy_name(ccy)
            );
            out.push(Account {
                id: a.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                title,
                kind,
                currency: ccy,
                balance: a.get("balance").and_then(|x| x.as_i64()).unwrap_or(0) as f64 / 100.0,
                iban,
                masked,
                goal: None,
            });
        }
    }
    if let Some(list) = v.get("jars").and_then(|x| x.as_array()) {
        for j in list {
            out.push(Account {
                id: j.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                title: format!("Банка «{}»", j.get("title").and_then(|x| x.as_str()).unwrap_or("")),
                kind: "jar".into(),
                currency: j.get("currencyCode").and_then(|x| x.as_i64()).unwrap_or(980),
                balance: j.get("balance").and_then(|x| x.as_i64()).unwrap_or(0) as f64 / 100.0,
                iban: String::new(),
                masked: vec![],
                goal: j
                    .get("goal")
                    .and_then(|x| x.as_i64())
                    .filter(|g| *g > 0)
                    .map(|g| g as f64 / 100.0),
            });
        }
    }
    Ok((out, owner))
}

fn ccy_name(c: i64) -> &'static str {
    match c {
        980 => "₴",
        840 => "$",
        978 => "€",
        985 => "zł",
        826 => "£",
        _ => "",
    }
}

/// Виписка одного рахунку за проміжок. Повертає сирі елементи як є —
/// розбір і категоризація живуть в інтерфейсі, щоб правила можна було
/// міняти без перезбирання застосунку.
pub async fn statement(token: &str, account: &str, from: i64, to: i64) -> Result<Vec<Value>, String> {
    let v = get(token, &format!("/personal/statement/{account}/{from}/{to}")).await?;
    Ok(v.as_array().cloned().unwrap_or_default())
}

/// Курси валют банку. Ендпоінт публічний — токен не потрібен, і це
/// добре: курс потрібен навіть тоді, коли банк ще не підключено.
/// Ліміт — один запит на 5 хвилин, тож відповідь кешуємо на годину.
pub async fn currency() -> Result<Vec<(String, f64)>, String> {
    let c = client()?;
    let r = c
        .get(format!("{BASE}/bank/currency"))
        .send()
        .await
        .map_err(|e| format!("мережа: {}", e.without_url()))?;
    if r.status().as_u16() == 429 {
        return Err("Курси щойно запитували — банк дає їх раз на 5 хвилин".into());
    }
    if !r.status().is_success() {
        return Err(format!("Банк відповів {}", r.status().as_u16()));
    }
    let v: Value = r.json().await.map_err(|e| e.without_url().to_string())?;
    let mut out = Vec::new();
    for it in v.as_array().unwrap_or(&vec![]) {
        // цікавлять лише пари «валюта → гривня»
        if it.get("currencyCodeB").and_then(|x| x.as_i64()) != Some(980) {
            continue;
        }
        let a = match it.get("currencyCodeA").and_then(|x| x.as_i64()) {
            Some(x) => x,
            None => continue,
        };
        let name = match ccy_code(a) {
            Some(n) => n,
            None => continue,
        };
        /* Купівля й продаж — це те, за чим міняють. Для оцінки «скільки
           це в гривні» чесніша середина; якщо банк дав лише крос-курс
           (так буває для рідших валют), беремо його. */
        let buy = it.get("rateBuy").and_then(|x| x.as_f64());
        let sell = it.get("rateSell").and_then(|x| x.as_f64());
        let rate = match (buy, sell) {
            (Some(b), Some(s)) if b > 0.0 && s > 0.0 => (b + s) / 2.0,
            _ => match it.get("rateCross").and_then(|x| x.as_f64()) {
                Some(c) if c > 0.0 => c,
                _ => continue,
            },
        };
        out.push((name.to_string(), (rate * 10000.0).round() / 10000.0));
    }
    if out.is_empty() {
        return Err("Банк не віддав жодного курсу".into());
    }
    Ok(out)
}

fn ccy_code(c: i64) -> Option<&'static str> {
    Some(match c {
        840 => "USD", 978 => "EUR", 985 => "PLN", 826 => "GBP",
        756 => "CHF", 124 => "CAD", 392 => "JPY", 203 => "CZK",
        _ => return None,
    })
}

/// Розбиття проміжку на вікна, які банк погодиться віддати.
pub fn windows(from: i64, to: i64) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let mut a = from;
    while a < to {
        let b = (a + WINDOW).min(to);
        out.push((a, b));
        a = b;
    }
    /* Порожній або зворотний проміжок — порожній список, а не вікно
       (from, to) «як є»: таке вікно йшло в банк зайвим запитом при ліміті
       1 запит/60 с, і банк його відхиляв. plan_windows дає from <= to,
       тож порожній результат означає «нового нема». */
    out
}

pub const REQ_GAP: u64 = GAP;

const DAY: i64 = 86_400;
/// Банк віддає не більше стількох операцій на один запит виписки.
const PAGE: usize = 500;
/// За скільки днів назад перечитувати ще не списані холди.
const HOLD_DAYS: i64 = 14;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub from: i64,
    pub till: i64,
    /// Докопування в глибину (а не свіжа частина).
    pub deep: bool,
}

#[derive(Debug, PartialEq)]
pub struct Applied {
    pub added: usize,
    /// Залишок вікна, який банк не вмістив у відповідь.
    pub rest: Option<Span>,
}

fn mark(raw: &Value, key: &str, acc: &str) -> Option<i64> {
    raw.get(key).and_then(|v| v.get(acc)).and_then(|v| v.as_i64())
}

/// Запис у `raw[key][acc]`. Пряма індексація serde панікує, якщо у файлі
/// на місці об'єкта лежить число чи масив, а panic тут = abort.
fn put(raw: &mut Value, key: &str, acc: &str, val: Value) {
    if let Some(top) = raw.as_object_mut() {
        let slot = top.entry(key.to_string()).or_insert_with(|| json!({}));
        if !slot.is_object() {
            *slot = json!({});
        }
        if let Some(o) = slot.as_object_mut() {
            o.insert(acc.to_string(), val);
        }
    }
}

/// Ще не завантажені відрізки «свіжої» частини; биті пари пропускаються.
fn pending(raw: &Value, acc: &str) -> Vec<(i64, i64)> {
    raw.get("pending")
        .and_then(|v| v.get(acc))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|p| Some((p.get(0)?.as_i64()?, p.get(1)?.as_i64()?)))
                .filter(|(a, b)| a < b)
                .collect()
        })
        .unwrap_or_default()
}

/// Злити відрізки, що перетинаються чи торкаються.
fn union(mut v: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    v.retain(|(a, b)| a < b);
    v.sort_unstable();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for (a, b) in v {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// Прибрати з відрізків проміжок (from, to).
fn subtract(v: Vec<(i64, i64)>, from: i64, to: i64) -> Vec<(i64, i64)> {
    v.into_iter()
        .flat_map(|(a, b)| [(a, b.min(from)), (a.max(to), b)])
        .filter(|(a, b)| a < b)
        .collect()
}

/// Початок свіжої частини: від останнього успішного запиту мінус доба (холди
/// банк дописує заднім числом), а якщо є недавній холд — від нього, інакше
/// уточнена сума чи списання так і не прийдуть.
fn head_from(raw: &Value, acc: &str, to: i64) -> i64 {
    let newest = mark(raw, "newest", acc).or_else(|| mark(raw, "fetched", acc)).unwrap_or(0);
    if newest <= 0 {
        return (to - WINDOW).min(to);
    }
    let hold = raw
        .get("items")
        .and_then(|v| v.get(acc))
        .and_then(|v| v.as_array())
        .and_then(|list| {
            list.iter()
                .filter(|x| x.get("hold").and_then(|h| h.as_bool()) == Some(true))
                .filter_map(|x| x.get("time").and_then(|t| t.as_i64()))
                .filter(|t| *t >= to - HOLD_DAYS * DAY)
                .min()
        });
    let base = newest.saturating_sub(DAY);
    hold.map_or(base, |h| h.min(base)).min(to)
}

/// Вікна для одного рахунку, від НАЙСВІЖІШОГО до найдавнішого.
///
/// Порядок важливий. Раніше йшли від старого до нового, і перші свіжі
/// операції зʼявлялись аж наприкінці — тобто після години очікування.
/// Тепер перше ж вікно приносить останній місяць, а глибина набирається
/// потім; зупинити можна будь-якої миті, уже завантажене лишиться.
pub fn plan_windows(raw: &Value, acc: &str, months: i64, to: i64) -> Vec<Span> {
    let head = head_from(raw, acc, to);
    let old = union(pending(raw, acc));
    let mut out: Vec<Span> = Vec::new();
    let mut push = |from: i64, till: i64| {
        for w in windows(from, till).into_iter().rev() {
            out.push(Span { from: w.0, till: w.1, deep: false });
        }
    };

    // 1) свіже
    push(head, to);
    // 2) те, що лишилось від перерваних прогонів: без цього між старими
    //    даними й новою «головою» назавжди лишалась дірка
    for (a, b) in subtract(old.clone(), head, to).into_iter().rev() {
        push(a, b);
    }

    // 3) глибина: докопуємось назад від найдавнішого, що вже маємо
    if months > 0 {
        let target = to.saturating_sub(months.saturating_mul(30 * DAY)).max(0);
        let mut edge = mark(raw, "oldest", acc).filter(|o| *o > 0).unwrap_or(head);
        if let Some((a, _)) = old.first() {
            edge = edge.min(*a); // нижче вже заплановано пунктом 2
        }
        while edge > target {
            let from = (edge - WINDOW).max(target);
            out.push(Span { from, till: edge, deep: true });
            edge = from;
        }
    }
    out
}

/// Записати свіжу частину як ще не завантажену — до першого запису на диск,
/// щоб обрив чи «Зупинити» не загубили проміжок.
pub fn open_pending(raw: &mut Value, acc: &str, to: i64) {
    let mut list = pending(raw, acc);
    list.push((head_from(raw, acc, to), to));
    put(raw, "pending", acc, json!(union(list)));
}

/// Покласти відповідь банку за одне вікно в сирі дані.
pub fn apply_window(raw: &mut Value, acc: &str, span: Span, items: Vec<Value>) -> Result<Applied, String> {
    /* Повна сторінка означає, що старіші операції вікна не влізли: банк
       просить повторити з `to` = час найстарішої отриманої. Якщо ця межа
       не рухається, вікно вважаємо закінченим — інакше цикл без кінця. */
    let oldest_got = items.iter().filter_map(|x| x.get("time").and_then(|t| t.as_i64())).min();
    let rest = match oldest_got {
        Some(t) if items.len() >= PAGE && t > span.from && t < span.till => {
            Some(Span { from: span.from, till: t, deep: span.deep })
        }
        _ => None,
    };
    let loaded = rest.map_or(span.from, |r| r.till);

    let mut added = 0;
    let arr = raw
        .get_mut("items")
        .and_then(|v| v.as_object_mut())
        .ok_or("mono_raw.json: items не є об'єктом")?
        .entry(acc.to_string())
        .or_insert_with(|| Value::Array(vec![]));
    // Рахунок із не-масивом у файлі: починаємо його історію заново,
    // а не падаємо; інші рахунки при цьому не чіпаються.
    if !arr.is_array() {
        *arr = Value::Array(vec![]);
    }
    let list = arr.as_array_mut().ok_or("mono_raw.json: список операцій не є масивом")?;
    let mut have: std::collections::HashMap<String, usize> = list
        .iter()
        .enumerate()
        .filter_map(|(i, x)| Some((x.get("id")?.as_str()?.to_string(), i)))
        .collect();
    for it in items {
        let id = it.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if id.is_empty() {
            continue;
        }
        match have.get(&id) {
            // холд списався чи сума уточнилась: та сама операція, новий вміст
            Some(&i) => {
                if let Some(slot) = list.get_mut(i) {
                    *slot = it;
                }
            }
            None => {
                have.insert(id, list.len());
                list.push(it);
                added += 1;
            }
        }
    }

    // межі завантаженого: newest тягнеться вперед, oldest — назад
    if span.till > mark(raw, "newest", acc).unwrap_or(0) {
        put(raw, "newest", acc, json!(span.till));
    }
    if loaded < mark(raw, "oldest", acc).unwrap_or(i64::MAX) {
        put(raw, "oldest", acc, json!(loaded));
    }
    put(raw, "fetched", acc, json!(span.till)); // сумісність зі старим полем
    let left = subtract(pending(raw, acc), loaded, span.till);
    put(raw, "pending", acc, json!(left));
    Ok(Applied { added, rest })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_interval_is_one_window_with_exact_bounds() {
        assert_eq!(windows(1000, 1000 + WINDOW - 1), vec![(1000, 1000 + WINDOW - 1)]);
        // рівно одне вікно — теж одне, без порожнього хвоста
        assert_eq!(windows(1000, 1000 + WINDOW), vec![(1000, 1000 + WINDOW)]);
    }

    #[test]
    fn exact_multiple_gives_exactly_n_windows() {
        let w = windows(0, 3 * WINDOW);
        assert_eq!(w, vec![(0, WINDOW), (WINDOW, 2 * WINDOW), (2 * WINDOW, 3 * WINDOW)]);
    }

    #[test]
    fn remainder_goes_to_last_shorter_window() {
        let w = windows(0, 2 * WINDOW + 5);
        assert_eq!(w.len(), 3);
        assert_eq!(w[2], (2 * WINDOW, 2 * WINDOW + 5));
    }

    #[test]
    fn windows_are_contiguous_ordered_and_within_bank_limit() {
        // Симптом: дірка між вікнами губить операції, перетин — дублює їх;
        // вікно довше за ліміт банку дає відмову.
        let (from, to) = (123, 123 + 7 * WINDOW + 999);
        let w = windows(from, to);
        assert_eq!(w.first().unwrap().0, from);
        assert_eq!(w.last().unwrap().1, to);
        for pair in w.windows(2) {
            assert_eq!(pair[0].1, pair[1].0);
        }
        for (a, b) in &w {
            assert!(a < b);
            assert!(b - a <= 2_682_000, "вікно більше за ліміт банку");
        }
    }

    #[test]
    fn empty_or_reversed_interval_yields_no_windows() {
        // Симптом: вікно (from, to) із порожнього проміжку йшло в банк
        // зайвим запитом, який той відхиляв.
        assert!(windows(500, 500).is_empty());
        assert!(windows(900, 100).is_empty());
    }

    const DAY: i64 = 86_400;
    const N: i64 = 1_700_000_000;

    fn raw_loaded(newest: i64) -> Value {
        json!({"items": {}, "newest": {"a": newest}, "oldest": {"a": newest - 200 * DAY}, "fetched": {"a": newest}})
    }

    fn op(id: &str, time: i64) -> Value {
        json!({"id": id, "time": time, "amount": -100})
    }

    /// Чи накривають відрізки весь проміжок без дірок.
    fn covers(mut got: Vec<(i64, i64)>, from: i64, to: i64) -> bool {
        got.sort();
        let mut edge = from;
        for (a, b) in got {
            if a > edge { return false; }
            edge = edge.max(b);
        }
        edge >= to
    }

    fn pending_of(raw: &Value) -> usize {
        raw.get("pending").and_then(|p| p.get("a")).and_then(|v| v.as_array()).map_or(0, |a| a.len())
    }

    #[test]
    fn a2_interrupted_sync_keeps_the_gap() {
        let mut raw = raw_loaded(N);
        let to = N + 100 * DAY;
        let plan = plan_windows(&raw, "a", 0, to);
        open_pending(&mut raw, "a", to);
        apply_window(&mut raw, "a", plan[0], vec![]).unwrap(); // далі — обрив
        let to2 = to + 600;
        let next = plan_windows(&raw, "a", 0, to2);
        let mut got: Vec<(i64, i64)> = next.iter().map(|s| (s.from, s.till)).collect();
        assert!(next.iter().all(|s| !s.deep));
        got.push((plan[0].from, plan[0].till));
        assert!(covers(got, N - DAY, to2), "дірка після перерваного синку: {next:?}");
    }

    #[test]
    fn a2_full_pass_empties_pending_and_old_file_works() {
        let mut raw = raw_loaded(N); // старий файл без pending
        let to = N + 100 * DAY;
        let plan = plan_windows(&raw, "a", 0, to);
        open_pending(&mut raw, "a", to);
        assert!(pending_of(&raw) > 0, "свіжа частина не записана в pending");
        for s in plan { apply_window(&mut raw, "a", s, vec![]).unwrap(); }
        assert_eq!(pending_of(&raw), 0);
    }

    #[test]
    fn a3_full_response_continues_from_oldest_received() {
        let mut raw = json!({"items": {}});
        let span = Span { from: N, till: N + 10 * DAY, deep: false };
        open_pending(&mut raw, "a", N + 10 * DAY);
        let items: Vec<Value> = (0..500).map(|i| op(&format!("o{i}"), N + 5 * DAY + i)).collect();
        let r = apply_window(&mut raw, "a", span, items).unwrap();
        assert_eq!(r.rest, Some(Span { from: N, till: N + 5 * DAY, deep: false }));
        assert_eq!(raw["oldest"]["a"], json!(N + 5 * DAY));
        assert!(raw["pending"]["a"].as_array().unwrap().iter().any(|p| p[1] == json!(N + 5 * DAY)));
    }

    #[test]
    fn a3_oldest_that_does_not_move_ends_the_window() {
        let mut raw = json!({"items": {}});
        let till = N + DAY;
        let items: Vec<Value> = (0..500).map(|i| op(&format!("o{i}"), till)).collect();
        let r = apply_window(&mut raw, "a", Span { from: N, till, deep: true }, items).unwrap();
        assert_eq!(r.rest, None);
        assert_eq!(raw["oldest"]["a"], json!(N));
    }

    #[test]
    fn a4_changed_operation_replaces_old_one_in_place() {
        let mut raw = json!({"items": {"a": [
            {"id": "h", "time": N, "amount": -100, "hold": true}, op("z", N + 1)]}});
        let new = json!({"id": "h", "time": N, "amount": -120, "hold": false});
        let r = apply_window(&mut raw, "a", Span { from: N - DAY, till: N + DAY, deep: false }, vec![new.clone()]).unwrap();
        assert_eq!(r.added, 0);
        assert_eq!(raw["items"]["a"][0], new);
        assert_eq!(raw["items"]["a"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a4_head_reaches_back_to_recent_hold() {
        let to = N + 20 * DAY;
        let mut raw = raw_loaded(to - 600);
        raw["items"] = json!({"a": [
            {"id": "old", "time": to - 20 * DAY, "hold": true},
            {"id": "h", "time": to - 9 * DAY, "hold": true}]});
        let from = plan_windows(&raw, "a", 0, to).iter().map(|s| s.from).min().unwrap();
        assert_eq!(from, to - 9 * DAY);
    }

    #[test]
    fn a2_damaged_bounds_do_not_panic() {
        let mut raw = json!({"items": {}, "newest": 5, "oldest": "x", "fetched": [], "pending": {"a": [[1], "y"]}});
        open_pending(&mut raw, "a", N);
        apply_window(&mut raw, "a", Span { from: N - DAY, till: N, deep: false }, vec![]).unwrap();
        assert_eq!(raw["newest"]["a"], json!(N));
    }

    #[test]
    fn ccy_name_known_and_unknown() {
        assert_eq!(ccy_name(980), "₴");
        assert_eq!(ccy_name(840), "$");
        assert_eq!(ccy_name(978), "€");
        assert_eq!(ccy_name(985), "zł");
        assert_eq!(ccy_name(826), "£");
        assert_eq!(ccy_name(999), "");
    }

    #[test]
    fn ccy_code_known_and_unknown() {
        assert_eq!(ccy_code(840), Some("USD"));
        assert_eq!(ccy_code(978), Some("EUR"));
        assert_eq!(ccy_code(980), None); // гривня — це база, не пара
        assert_eq!(ccy_code(0), None);
    }
}
