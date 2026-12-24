//! Фальшивий Mac у памʼяті: симулятор проходить збереження, рахунок і всі
//! відмови без мережі. Лише з фічею `demo`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use phone_core::{
    Ccy, Change, Chat, Invoice, Order, Outcome, Project, Receipt, Refusal, Row, Said, Secret,
    Snapshot, Status, Unit,
};
use zeroize::Zeroizing;

use super::demo::{ANSWER, WHO};
use crate::draft::ask::Asked;
use crate::draft::outbox::Reply;
use crate::estimate::{self, Line, Terms};
use crate::{keys, markup, AnswerEvents, Answered, Fetched, Ledger, Live, Phone, PhoneError};

/// Крок відповіді в симуляторі: уся — за 6 с.
const PACE: Duration = Duration::from_millis(500);
const STEPS: u32 = 12;
/// Перші кроки «Порадник» ще дивиться дані, тексту немає.
const LOOKING: u32 = 3;
/// Тут `ask_lost` губить звʼязок.
const CUT: u32 = 7;
const LOOKS: &str = "категорії по місяцях";
const BUSY: &str = "Порадник саме відповідає на інше питання";
const SPENT: &str = "Ліміт Claude вичерпано до 18:00";
const BEFORE_LIMIT: &str = "Спершу подивлюся на витрати";

#[derive(Clone, Copy, PartialEq)]
enum Scenario {
    Ok,
    /// Перший запис: кошторис на Mac тим часом змінили.
    Changed,
    NumberTaken,
    Missing,
    Invalid,
    NotSaved,
    NotReady,
    /// Mac записав, а відповідь загубилася; повтор її віддає.
    NoAnswer,
    Offline,
    Off,
    Revoked,
    /// Зміни з телефона не дозволені, і питати теж.
    Locked,
    AskBusy,
    AskOff,
    /// Звʼязок губиться посеред відповіді й не вертається.
    AskLost,
    AskRevoked,
    AskFailed,
}

struct Mac {
    snap: Snapshot,
    before: Option<Snapshot>,
    done: HashMap<[u8; 16], Receipt>,
    tripped: bool,
    counter: u64,
    talks: Vec<Talk>,
}

/// Поставлене питання: відповідь росте за справжнім часом, тож і після замка
/// видно, скільки вже написано.
struct Talk {
    id: String,
    chat: String,
    since: Instant,
    stopped: Option<u32>,
    lost: bool,
}

pub(crate) struct FakeMac {
    scenario: Scenario,
    pace: Duration,
    mac: Mutex<Mac>,
}

/// `ok`, `changed`, `number_taken`, `missing`, `invalid`, `not_saved`,
/// `not_ready`, `no_answer`, `offline`, `off`, `revoked`, `locked`,
/// `ask_busy`, `ask_off`, `ask_lost`, `ask_revoked`, `ask_failed`, `ask_slow`.
#[uniffi::export]
pub fn demo_phone(name: String) -> Option<Arc<Phone>> {
    paced(&name, PACE)
}

pub(crate) fn paced(name: &str, pace: Duration) -> Option<Arc<Phone>> {
    let scenario = match name {
        "ok" => Scenario::Ok,
        "changed" => Scenario::Changed,
        "number_taken" => Scenario::NumberTaken,
        "missing" => Scenario::Missing,
        "invalid" => Scenario::Invalid,
        "not_saved" => Scenario::NotSaved,
        "not_ready" => Scenario::NotReady,
        "no_answer" => Scenario::NoAnswer,
        "offline" => Scenario::Offline,
        "off" => Scenario::Off,
        "revoked" => Scenario::Revoked,
        "locked" => Scenario::Locked,
        "ask_busy" => Scenario::AskBusy,
        "ask_off" => Scenario::AskOff,
        "ask_lost" => Scenario::AskLost,
        "ask_revoked" => Scenario::AskRevoked,
        "ask_failed" => Scenario::AskFailed,
        // Щоб устигнути погортати й зупинити рукою.
        "ask_slow" => return paced("ok", pace.saturating_mul(6)),
        _ => return None,
    };
    let block = keys::encode(
        &[7; 16],
        &Secret::from_bytes([1; 32]),
        &Secret::from_bytes([2; 32]),
        "127.0.0.1:1".parse().ok()?,
    );
    let mut snap = (*super::demo::make("live")?.snap).clone();
    snap.can_change = scenario != Scenario::Locked;
    if scenario == Scenario::Locked {
        (snap.can_ask, snap.advisor) = (false, None);
    }
    // Щоб було видно, як виглядає поле, яке телефон не дає правити.
    if let Some(client) = snap.clients.first_mut() {
        client.reg = "••••5678".into();
        client.masked = vec!["reg".into()];
    }
    let mut phone = Phone::new(keys::decode(&block)?);
    phone.fake = Some(FakeMac {
        scenario,
        pace,
        mac: Mutex::new(Mac {
            snap,
            before: None,
            done: HashMap::new(),
            tripped: false,
            counter: 100,
            talks: Vec::new(),
        }),
    });
    Some(Arc::new(phone))
}

impl FakeMac {
    pub(crate) fn fetch(&self, copy_key: &Secret, now: i64) -> Result<Fetched, PhoneError> {
        let mut mac = self.mac();
        mac.sync(self);
        // Копію апка відкриє тим самим ключем; справжні байти знімка тут не
        // відтворюємо: `open_copy` у демо бачить вихідний файл прикладу.
        let mut copy = include_str!("../../../../phone-core/tests/demo.json").to_string();
        // Інакше вкладка «Порадник» у копії казала б, що питання вимкнені.
        if self.scenario != Scenario::Locked {
            copy = copy.replacen('{', "{\"can_ask\":true,", 1);
        }
        let sealed =
            phone_core::seal(copy_key, now, copy.as_bytes()).map_err(|_| PhoneError::BadCopy)?;
        Ok(Fetched {
            ledger: Arc::new(Ledger::new(mac.snap.clone(), now, false)),
            sealed,
            saved_at: now,
            total_ms: 1,
        })
    }

    fn mac(&self) -> MutexGuard<'_, Mac> {
        self.mac.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Скільки кроків відповіді вже минуло.
    fn step(&self, talk: &Talk) -> u32 {
        let passed = talk
            .since
            .elapsed()
            .as_nanos()
            .checked_div(self.pace.as_nanos())
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(STEPS);
        let end = match self.scenario {
            Scenario::AskLost => CUT,
            Scenario::AskFailed => LOOKING + 1,
            _ => STEPS,
        };
        talk.stopped.unwrap_or(passed.min(end))
    }

    /// Текст відповіді на кроці.
    fn written(&self, step: u32) -> &'static str {
        if step <= LOOKING {
            return "";
        }
        if self.scenario == Scenario::AskFailed {
            return BEFORE_LIMIT;
        }
        let all = ANSWER.chars().count();
        let part = all * usize::try_from(step - LOOKING).unwrap_or(0)
            / usize::try_from(STEPS - LOOKING).unwrap_or(1);
        let end = ANSWER
            .char_indices()
            .nth(part)
            .map_or(ANSWER.len(), |(at, _)| at);
        ANSWER.get(..end).unwrap_or(ANSWER)
    }

    /// `None` — відповідь ще пишеться.
    fn ending(&self, talk: &Talk, step: u32) -> Option<Answered> {
        if talk.stopped.is_some() {
            return Some(Answered::Stopped);
        }
        match self.scenario {
            Scenario::AskFailed if step > LOOKING => Some(Answered::Failed { why: SPENT.into() }),
            _ if step >= STEPS => Some(Answered::Done),
            _ => None,
        }
    }

    pub(crate) fn ask(&self, phone: &Phone, asked: Asked, events: &dyn AnswerEvents) -> Answered {
        let why = |text: &str| Answered::Refused { why: text.into() };
        match self.scenario {
            Scenario::AskBusy => return why(BUSY),
            Scenario::AskOff | Scenario::Locked => return Answered::Off,
            _ => {}
        }
        if let Some(end) = self.unreachable() {
            return end;
        }
        let id = asked.id.clone();
        self.mac().put(asked);
        self.listen(phone, &id, events)
    }

    pub(crate) fn follow(&self, phone: &Phone, id: &str, events: &dyn AnswerEvents) -> Answered {
        if let Some(end) = self.unreachable() {
            return end;
        }
        self.listen(phone, id, events)
    }

    fn unreachable(&self) -> Option<Answered> {
        match self.scenario {
            Scenario::Revoked | Scenario::AskRevoked => Some(Answered::Revoked),
            Scenario::Offline => Some(lost()),
            _ => None,
        }
    }

    fn listen(&self, phone: &Phone, id: &str, events: &dyn AnswerEvents) -> Answered {
        let mut shown = None;
        loop {
            if phone.is_closed() {
                return Answered::Closed;
            }
            let (step, chat, end) = {
                let mut mac = self.mac();
                mac.sync(self);
                let Some(talk) = mac.talks.iter_mut().find(|t| t.id == id) else {
                    return Answered::Missing;
                };
                if talk.lost {
                    return lost();
                }
                let step = self.step(talk);
                talk.lost = self.scenario == Scenario::AskLost && step >= CUT;
                (step, talk.chat.clone(), self.ending(talk, step))
            };
            if shown != Some(step) {
                shown = Some(step);
                events.show(Live {
                    body: markup::blocks(self.written(step)),
                    looks: (step <= LOOKING).then(|| LOOKS.to_string()),
                    chat: Some(chat),
                });
            }
            if let Some(end) = end {
                return end;
            }
            if !phone.pause(self.pace.max(Duration::from_millis(1))) {
                return Answered::Closed;
            }
        }
    }

    pub(crate) fn stop(&self, id: &str) -> bool {
        let mut mac = self.mac();
        let Some(talk) = mac.talks.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        let step = self.step(talk);
        if talk.lost || self.ending(talk, step).is_some() {
            return false;
        }
        talk.stopped = Some(step);
        mac.sync(self);
        true
    }

    pub(crate) fn answer(&self, order: &Order) -> Reply {
        let mut mac = self.mac();
        let refuse = |r: Refusal| Reply::Mac(Outcome::Refused(r));
        match self.scenario {
            Scenario::Offline => return Reply::NotSent("немає відповіді"),
            Scenario::Off | Scenario::Locked => return Reply::Mac(Outcome::Off),
            Scenario::Revoked => return Reply::Mac(Outcome::Revoked),
            Scenario::Missing => return refuse(Refusal::Missing),
            Scenario::Invalid => return refuse(Refusal::Invalid("rows.task".into())),
            Scenario::NotSaved => return refuse(Refusal::NotSaved),
            Scenario::NotReady => return refuse(Refusal::NotReady),
            _ => {}
        }
        if let Err(r) = order.check() {
            return refuse(r);
        }
        if let Some(receipt) = mac.done.get(&order.id) {
            return Reply::Mac(Outcome::Done {
                receipt: receipt.clone(),
                doc: file(&order.change, receipt),
            });
        }
        let first = !mac.tripped;
        match (self.scenario, &order.change) {
            (Scenario::Changed, Change::ProjectSave(p)) if first && p.id.is_some() => {
                mac.tripped = true;
                let mark = mac.mark();
                if let Some(found) = mac.project(p.id.as_deref()) {
                    found.rate += 10.0;
                    found.mark = mark;
                    for row in &mut found.rows {
                        row.rate += 10.0;
                    }
                    recount(found);
                }
                return refuse(Refusal::Changed);
            }
            (Scenario::NumberTaken, Change::InvoiceCreate(i)) if first => {
                mac.tripped = true;
                let free = next_number(&i.no);
                mac.snap.next_invoice = Some(free.clone());
                return refuse(Refusal::NumberTaken(free));
            }
            _ => {}
        }
        let before = mac.snap.clone();
        let receipt = match mac.apply(&order.change) {
            Ok(receipt) => receipt,
            Err(r) => return refuse(r),
        };
        if !matches!(
            order.change,
            Change::Undo { .. } | Change::InvoiceDoc { .. }
        ) {
            mac.before = Some(before);
        }
        mac.done.insert(order.id, receipt.clone());
        if self.scenario == Scenario::NoAnswer && first {
            mac.tripped = true;
            return Reply::Unknown;
        }
        Reply::Mac(Outcome::Done {
            doc: file(&order.change, &receipt),
            receipt,
        })
    }
}

fn lost() -> Answered {
    Answered::Lost {
        why: "немає відповіді".into(),
    }
}

fn file(change: &Change, receipt: &Receipt) -> Option<Zeroizing<Vec<u8>>> {
    let no = match change {
        Change::InvoiceCreate(_) => receipt.invoice.as_deref()?,
        Change::InvoiceDoc { no } => no,
        _ => return None,
    };
    Some(Zeroizing::new(
        format!(
            "<!doctype html><meta charset=\"utf-8\"><h1>Рахунок {no}</h1><p>Штучний документ.</p>"
        )
        .into_bytes(),
    ))
}

fn next_number(no: &str) -> String {
    let (head, tail) = no.rsplit_once('-').unwrap_or(("INV", no));
    let n: u64 = tail.parse().unwrap_or(0);
    format!("{head}-{:03}", n + 1)
}

fn lines(p: &Project) -> Vec<Line> {
    p.rows
        .iter()
        .map(|r| Line {
            unit: r.unit,
            rate: r.rate,
            days: r.days,
            ot: r.ot,
            ind: r.ind,
        })
        .collect()
}

fn recount(p: &mut Project) {
    let s = estimate::total(
        &Terms {
            tax: p.tax,
            usd: p.usd,
        },
        &lines(p),
    );
    (p.net, p.taxed, p.uah, p.days) = (s.net, s.taxed, s.uah, s.days);
}

impl Mac {
    /// Питання в розмові, нова чи наявна стає першою. Той самий номер удруге
    /// нічого не додає.
    fn put(&mut self, asked: Asked) {
        if self.talks.iter().any(|t| t.id == asked.id) {
            return;
        }
        self.counter += 1;
        let chat = asked.chat.unwrap_or_else(|| format!("d{}", self.counter));
        let made = self.snap.made_at;
        let Some(advisor) = &mut self.snap.advisor else {
            return;
        };
        let who = asked.who.unwrap_or_else(|| WHO.into());
        let mut found = match advisor.chats.iter().position(|c| c.id == chat) {
            Some(at) => advisor.chats.remove(at),
            None => Chat {
                id: chat.clone(),
                title: asked.text.chars().take(60).collect(),
                at: made,
                who: String::new(),
                hidden: advisor.hidden,
                phone: true,
                live: None,
                by: advisor.by.clone(),
                model: None,
                msgs: Vec::new(),
            },
        };
        found.at = crate::now().max(made);
        found.who.clone_from(&who);
        for (mine, text) in [(true, asked.text), (false, String::new())] {
            found.msgs.push(Said {
                mine,
                text,
                part: false,
                note: (!mine).then(|| who.clone()),
                error: None,
            });
        }
        advisor.chats.insert(0, found);
        self.talks.push(Talk {
            id: asked.id,
            chat,
            since: Instant::now(),
            stopped: None,
            lost: false,
        });
    }

    /// Переносить у знімок те, що на цю мить уже «написано».
    fn sync(&mut self, fake: &FakeMac) {
        let Some(advisor) = &mut self.snap.advisor else {
            return;
        };
        // Пізніше питання в тій самій розмові пише в останню відповідь.
        for chat in &mut advisor.chats {
            let Some(talk) = self.talks.iter().rev().find(|t| t.chat == chat.id) else {
                continue;
            };
            let step = fake.step(talk);
            let end = fake.ending(talk, step);
            chat.live = end.is_none().then(|| talk.id.clone());
            if let Some(last) = chat.msgs.last_mut() {
                last.text = fake.written(step).into();
                last.error = match end {
                    Some(Answered::Failed { why }) => Some(why),
                    _ => None,
                };
            }
        }
    }

    fn mark(&mut self) -> String {
        self.counter += 1;
        format!("{:016x}", self.counter)
    }

    fn id(&mut self, letter: char) -> String {
        self.counter += 1;
        format!("{letter}1{:012}", self.counter)
    }

    fn project(&mut self, id: Option<&str>) -> Option<&mut Project> {
        let id = id?;
        self.snap
            .projects
            .iter_mut()
            .find(|p| p.id.as_deref() == Some(id))
    }

    fn apply(&mut self, change: &Change) -> Result<Receipt, Refusal> {
        match change {
            Change::ProjectSave(d) => self.save(d),
            Change::ProjectStatus(s) => {
                let p = self.project(Some(&s.id)).ok_or(Refusal::Missing)?;
                if p.status != s.was {
                    return Err(Refusal::Changed);
                }
                p.status = s.to;
                p.paid = s.date.clone();
                Ok(Receipt {
                    project: Some(s.id.clone()),
                    ..Receipt::default()
                })
            }
            Change::InvoiceCreate(i) => self.invoice(i),
            Change::InvoicePaid(paid) => {
                let inv = self
                    .snap
                    .invoices
                    .iter_mut()
                    .find(|x| x.no == paid.no)
                    .ok_or(Refusal::Missing)?;
                if inv.paid != paid.was {
                    return Err(Refusal::Changed);
                }
                inv.paid = paid.to.clone();
                Ok(Receipt {
                    invoice: Some(paid.no.clone()),
                    ..Receipt::default()
                })
            }
            Change::InvoiceDoc { .. } => Ok(Receipt::default()),
            Change::SubscriptionRestore(r) => self.restore(r),
            Change::SubscriptionOff(o) => self.switch_off(o),
            Change::Undo { .. } => {
                let mut before = self.before.take().ok_or(Refusal::Changed)?;
                // Скасування стосується грошей, а не розмов.
                before.advisor = self.snap.advisor.take();
                self.snap = before;
                Ok(Receipt::default())
            }
        }
    }

    fn switch_off(&mut self, o: &phone_core::SwitchOff) -> Result<Receipt, Refusal> {
        let s = &mut self.snap;
        let at = s.subs.iter().position(|x| x.key == o.key);
        let at = at.ok_or(Refusal::Missing)?;
        let sub = s.subs.remove(at);
        if sub.live != o.live {
            s.subs.insert(at, sub);
            return Err(Refusal::Changed);
        }
        let month = sub.month.filter(|_| sub.live).unwrap_or(0.0);
        s.subs_month = s.subs_month.map(|m| m - month);
        s.subs_year = s.subs_year.map(|y| y - month * 12.0);
        let off = s.subs_off.get_or_insert_default();
        off.push(sub);
        off.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Receipt::default())
    }

    fn restore(&mut self, r: &phone_core::Restore) -> Result<Receipt, Refusal> {
        let s = &mut self.snap;
        let off = s.subs_off.get_or_insert_default();
        let from = if r.off { off } else { &mut s.subs };
        let at = from.iter().position(|x| x.key == r.key);
        let at = at.ok_or(Refusal::Missing)?;
        let mut sub = from.remove(at);
        if sub.live != r.next.is_none() || sub.live && !r.off {
            from.insert(at, sub);
            return Err(Refusal::Changed);
        }
        sub.live = true;
        if r.next.is_some() {
            sub.next.clone_from(&r.next);
        }
        let month = sub.month.unwrap_or(0.0);
        s.subs.push(sub);
        s.subs.sort_by(|a, b| a.next.cmp(&b.next));
        s.subs_month = s.subs_month.map(|m| m + month);
        s.subs_year = s.subs_year.map(|y| y + month * 12.0);
        Ok(Receipt::default())
    }

    fn save(&mut self, d: &phone_core::ProjectDraft) -> Result<Receipt, Refusal> {
        let old = match &d.id {
            Some(_) => {
                let p = self.project(d.id.as_deref()).ok_or(Refusal::Missing)?;
                if Some(&p.mark) != d.mark.as_ref() {
                    return Err(Refusal::Changed);
                }
                Some(p.clone())
            }
            None => None,
        };
        let mut rows = Vec::new();
        for r in &d.rows {
            let was = old
                .as_ref()
                .and_then(|p| p.rows.iter().find(|w| r.id.is_some() && w.id == r.id));
            rows.push(Row {
                id: Some(r.id.clone().unwrap_or_else(|| self.id('r'))),
                task: r
                    .task
                    .clone()
                    .or_else(|| was.map(|w| w.task.clone()))
                    .unwrap_or_default(),
                kind: r.kind.clone(),
                unit: r.unit,
                rate: r.rate,
                days: r.days,
                ot: if r.unit == Unit::Units { 0.0 } else { r.ot },
                ind: r.ind,
                note: r.note.clone().or_else(|| was.and_then(|w| w.note.clone())),
                masked: was.map(|w| w.masked.clone()).unwrap_or_default(),
            });
        }
        let mark = self.mark();
        let id = match &d.id {
            Some(id) => id.clone(),
            None => self.id('p'),
        };
        let mut p = old.clone().unwrap_or_else(|| Project {
            id: Some(id.clone()),
            mark: String::new(),
            client: String::new(),
            client_at: None,
            name: String::new(),
            status: Status::Active,
            paid: None,
            rate: 0.0,
            tax: 0.0,
            usd: 0.0,
            net: 0.0,
            taxed: 0.0,
            uah: 0.0,
            days: 0.0,
            open: Vec::new(),
            rows: Vec::new(),
            masked: Vec::new(),
        });
        if let Some(client) = &d.client {
            p.client = client.clone();
            p.client_at = (0u32..)
                .zip(&self.snap.clients)
                .find(|(_, c)| c.key == *client)
                .map(|(i, _)| i);
        }
        if let Some(name) = &d.name {
            p.name = name.clone();
        }
        (p.rate, p.tax, p.usd, p.rows) = (d.rate, d.tax, d.usd, rows);
        p.mark = mark.clone();
        recount(&mut p);
        let receipt = Receipt {
            project: Some(id.clone()),
            mark: Some(mark),
            usd: Some(p.net),
            taxed: Some(p.taxed),
            uah: Some(p.uah),
            ..Receipt::default()
        };
        match self.project(Some(&id)) {
            Some(found) => *found = p,
            None => self.snap.projects.push(p),
        }
        Ok(receipt)
    }

    fn invoice(&mut self, i: &phone_core::InvoiceDraft) -> Result<Receipt, Refusal> {
        if self.snap.invoices.iter().any(|x| x.no == i.no) {
            return Err(Refusal::NumberTaken(next_number(&i.no)));
        }
        let p = self.project(Some(&i.project)).ok_or(Refusal::Missing)?;
        if p.mark != i.mark || p.open != i.open {
            return Err(Refusal::Changed);
        }
        let terms = Terms {
            tax: p.tax,
            usd: p.usd,
        };
        let total = estimate::invoice(&terms, &lines(p), i.ccy, i.prices, i.eur)
            .ok_or_else(|| Refusal::Invalid("eur".into()))?;
        if i.replace {
            p.open.clear();
        }
        p.open.push(i.no.clone());
        p.status = Status::Done;
        let client = i.cname.clone().unwrap_or_else(|| p.client.clone());
        let code = match i.ccy {
            Ccy::Usd => "USD",
            Ccy::Eur => "EUR",
            Ccy::Uah => "UAH",
        };
        // Як справжній Mac: інакше підсумок рахунків казав би «немає курсу».
        let k = match code {
            "UAH" => Some(1.0),
            _ => self.snap.rates.iter().find(|r| r.ccy == code).map(|r| r.k),
        };
        if i.replace {
            self.snap.invoices.retain(|x| !i.open.contains(&x.no));
        }
        self.snap.invoices.insert(
            0,
            Invoice {
                client,
                no: i.no.clone(),
                amount: total,
                ccy: code.into(),
                date: Some(i.date.clone()),
                due: None,
                paid: None,
                uah: k.map(|k| total * k),
                project: Some(i.project.clone()),
                doc: true,
                masked: Vec::new(),
            },
        );
        self.snap.next_invoice = Some(next_number(&i.no));
        Ok(Receipt {
            project: Some(i.project.clone()),
            invoice: Some(i.no.clone()),
            total: Some(total),
            ccy: Some(i.ccy),
            ..Receipt::default()
        })
    }
}
