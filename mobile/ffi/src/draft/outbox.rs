//! Команди, про які ще невідомо, чи дійшли, і що робити з відповіддю Mac.
//!
//! Правило одне: номер команди живе, доки її долю не відомо. Інакше повтор
//! після обриву виставив би другий рахунок.

use phone_core::{Change, Order, Outcome, Receipt, Refusal};
use zeroize::Zeroizing;

use super::model::field_name;
use super::State;
use crate::invoice::date_text;
use crate::money::{phrase, sum, Cents, Phrase, Sum, Tone};
use crate::when::Date;

/// Чого стосується команда: на кожне місце — одна непідтверджена.
#[derive(Clone, PartialEq)]
pub(crate) enum Slot {
    /// Ключ чернетки.
    Save(String),
    Status(String),
    Invoice(String),
    Paid(String),
    Undo,
    /// Відбиток підписки. Місце одне на обидва боки: доки не ясно, чи дійшло «вимкнути»,
    /// нове «відновити» могло б випередити його.
    Regular(String),
}

impl Slot {
    pub fn code(&self) -> u8 {
        match self {
            Slot::Save(_) => 0,
            Slot::Status(_) => 1,
            Slot::Invoice(_) => 2,
            Slot::Paid(_) => 3,
            Slot::Undo => 4,
            Slot::Regular(_) => 5,
        }
    }

    pub fn target(&self) -> &str {
        match self {
            Slot::Save(t)
            | Slot::Status(t)
            | Slot::Invoice(t)
            | Slot::Paid(t)
            | Slot::Regular(t) => t,
            Slot::Undo => "",
        }
    }

    pub fn read(code: u8, target: String) -> Option<Slot> {
        Some(match code {
            0 => Slot::Save(target),
            1 => Slot::Status(target),
            2 => Slot::Invoice(target),
            3 => Slot::Paid(target),
            4 => Slot::Undo,
            5 => Slot::Regular(target),
            _ => return None,
        })
    }

    /// Непрозорий для Swift.
    pub fn handle(&self) -> String {
        format!("{}:{}", self.code(), self.target())
    }
}

const RESTORED: &str = "Відновлення підписки";
const SWITCHED_OFF: &str = "Вимкнення підписки";

#[derive(Clone)]
pub(crate) struct Pending {
    pub slot: Slot,
    pub id: [u8; 16],
    pub change: Change,
    /// Команда могла піти в мережу, а відповіді ми не маємо.
    pub doubt: bool,
    /// Суми, які людина бачила, відправляючи: чисті, з податком, гривня для
    /// кошторису; для рахунку — сума тричі.
    pub shown: Option<[f64; 3]>,
    /// Рядки чернетки в порядку команди.
    pub uids: Vec<u32>,
}

impl Pending {
    /// `name` — назва проєкту чи підписки: дві однакові картки «Збереження» не розрізнити.
    pub fn title(&self, name: &str) -> String {
        let of = |what: &str| match name {
            "" => what.to_string(),
            name => format!("{what} «{name}»"),
        };
        match &self.change {
            Change::ProjectSave(_) => of("Кошторис"),
            Change::ProjectStatus(_) => of("Стан проєкту"),
            Change::InvoiceCreate(i) => format!("Рахунок № {}", i.no),
            Change::InvoicePaid(p) => format!("Оплата рахунку № {}", p.no),
            Change::InvoiceDoc { no } => format!("Файл рахунку № {no}"),
            Change::SubscriptionRestore(_) => of(RESTORED),
            Change::SubscriptionOff(_) => of(SWITCHED_OFF),
            Change::Undo { .. } => "Скасування зміни".into(),
        }
    }

    /// Сума й дата рахунку.
    pub fn detail(&self) -> Option<Phrase> {
        let Change::InvoiceCreate(i) = &self.change else {
            return None;
        };
        let day = Date::parse(&i.date).map(date_text)?;
        Some(match self.shown {
            Some([total, _, _]) => {
                let total = invoice_sum(total, i.ccy);
                phrase(|p| format!("{} від {day}", p(&total)))
            }
            None => plain(format!("від {day}")),
        })
    }
}

/// Остання застосована зміна — та, яку скасує «Скасувати».
#[derive(Clone)]
pub(crate) struct Last {
    pub id: [u8; 16],
    /// Проєкт чи підписка, чию назву додати до назви зміни; порожньо — вона вже повна.
    pub project: String,
    /// «Кошторис», «Рахунок № …», «Вимкнення підписки».
    pub what: String,
    pub invoice: bool,
}

impl Last {
    fn of(id: [u8; 16], change: &Change, receipt: &Receipt) -> Last {
        let (project, what) = match change {
            Change::ProjectSave(p) => (
                receipt.project.clone().or_else(|| p.id.clone()),
                "Кошторис".to_string(),
            ),
            Change::ProjectStatus(s) => (Some(s.id.clone()), "Стан проєкту".into()),
            Change::InvoiceCreate(i) => (None, format!("Рахунок № {}", i.no)),
            Change::InvoicePaid(p) => (None, format!("Оплата рахунку № {}", p.no)),
            Change::SubscriptionRestore(r) => (Some(r.key.clone()), RESTORED.into()),
            Change::SubscriptionOff(o) => (Some(o.key.clone()), SWITCHED_OFF.into()),
            Change::InvoiceDoc { .. } | Change::Undo { .. } => (None, String::new()),
        };
        Last {
            id,
            project: project.unwrap_or_default(),
            what,
            invoice: matches!(change, Change::InvoiceCreate(_)),
        }
    }

    pub fn title(&self, name: Option<&str>) -> String {
        match name {
            Some(name) if !name.is_empty() => format!("{} «{name}»", self.what),
            _ => self.what.clone(),
        }
    }

    pub fn is(&self, of: &str) -> bool {
        hex(&self.id) == of
    }
}

/// Готова до відправлення команда. Видає її лише `prepare_*` разом із байтами
/// файла чернеток, які треба записати першими.
#[derive(uniffi::Object)]
pub struct Request {
    pub(crate) order: Order,
    /// `None` — прохання файла: воно нічого не міняє.
    pub(crate) slot: Option<Slot>,
    /// До цієї спроби команда точно нікуди не ходила.
    pub(crate) first: bool,
}

// Вручну: всередині назви й суми.
impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Request(…)")
    }
}

#[derive(uniffi::Enum, Debug, Clone, Copy, PartialEq)]
pub enum SentKind {
    Done,
    /// Кошторис чи запис на Mac уже інший: оновити дані.
    Changed,
    NumberTaken,
    Refused,
    /// Команда не пішла: нічого не змінено.
    NotSent,
    /// Невідомо, чи дійшла: повторити.
    Unknown,
    Off,
    /// Ключі треба стерти, як після `PhoneError.Revoked`.
    Revoked,
}

/// Файл рахунку з моїми реквізитами: живе лише в памʼяті й затирається.
#[derive(uniffi::Object)]
pub struct InvoiceFile {
    name: String,
    html: Zeroizing<Vec<u8>>,
}

#[uniffi::export]
impl InvoiceFile {
    /// Назва PDF, який зробить телефон.
    pub fn name(&self) -> String {
        self.name.clone()
    }

    pub fn html(&self) -> Vec<u8> {
        self.html.to_vec()
    }
}

impl std::fmt::Debug for InvoiceFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("InvoiceFile(…)")
    }
}

/// Номер рахунку в назві файла: без косих рисок і крапок спереду.
fn file_name(no: &str) -> String {
    let clean: String = no
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_.№ ".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    let clean = clean.trim_start_matches(['.', ' ']);
    let clean = if clean.is_empty() {
        "рахунок"
    } else {
        clean
    };
    format!("{clean}.pdf")
}

#[derive(uniffi::Record)]
pub struct Sent {
    pub kind: SentKind,
    /// Коротке речення для екрана.
    pub message: Phrase,
    /// Попросити в Mac новий знімок.
    pub refresh: bool,
    /// Новий вміст файла чернеток; `None` — зашифрувати не вдалося, старий
    /// лишити. Порожній — чернеток немає.
    pub sealed: Option<Vec<u8>>,
    pub file: Option<std::sync::Arc<InvoiceFile>>,
    /// Номер проєкту, який записав Mac.
    pub project: Option<String>,
    /// Виставлений номер рахунку або вільний замість зайнятого.
    pub number: Option<String>,
    /// Сума виставленого рахунку. З команди, а не з форми: повтор шле старий
    /// вміст, хоч би що набрали у формі потім.
    pub total: Option<Sum>,
}

/// Чим закінчилася спроба.
pub(crate) enum Reply {
    Mac(Outcome),
    /// Жоден байт команди не пішов.
    NotSent(&'static str),
    Unknown,
}

pub(crate) const ENABLE: &str = "На Mac: Налаштування → Телефон → Дозволити зміни з телефона";

fn plain(text: impl Into<String>) -> Phrase {
    let text = text.into();
    Phrase {
        hidden: text.clone(),
        text,
    }
}

/// Копійки, якими суму бачить людина.
fn cents(v: f64) -> f64 {
    (v * 100.0).round()
}

fn money(v: f64, ccy: &str) -> Sum {
    sum(v, ccy, Cents::Present, false, Tone::Plain)
}

fn invoice_sum(v: f64, ccy: phone_core::Ccy) -> Sum {
    let ccy = match ccy {
        phone_core::Ccy::Usd => "USD",
        phone_core::Ccy::Eur => "EUR",
        phone_core::Ccy::Uah => "UAH",
    };
    money(v, ccy)
}

/// Суми Mac, коли вони не ті, що людина бачила.
fn mismatch(change: &Change, shown: Option<[f64; 3]>, r: &Receipt) -> Option<Phrase> {
    let [net, taxed, uah] = shown?;
    let differs = |mac: Option<f64>, mine: f64| mac.is_some_and(|m| cents(m) != cents(mine));
    match change {
        Change::ProjectSave(_) => {
            if !(differs(r.usd, net) || differs(r.taxed, taxed) || differs(r.uah, uah)) {
                return None;
            }
            let usd = money(r.taxed.unwrap_or(taxed), "USD");
            let uah = money(r.uah.unwrap_or(uah), "UAH");
            Some(phrase(|p| {
                format!(
                    "Збережено. Mac порахував інакше: {} з податком, {}",
                    p(&usd),
                    p(&uah)
                )
            }))
        }
        Change::InvoiceCreate(i) => {
            if !differs(r.total, net) {
                return None;
            }
            let total = invoice_sum(r.total.unwrap_or(net), i.ccy);
            Some(phrase(|p| {
                format!("Рахунок виставлено. Сума на Mac інша: {}", p(&total))
            }))
        }
        _ => None,
    }
}

fn hex(id: &[u8; 16]) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn undo_change(id: &[u8; 16]) -> Change {
    Change::Undo { of: hex(id) }
}

struct Told {
    kind: SentKind,
    message: Phrase,
    refresh: bool,
    file: Option<InvoiceFile>,
    project: Option<String>,
    number: Option<String>,
    total: Option<Sum>,
}

fn told(kind: SentKind, message: Phrase) -> Told {
    Told {
        kind,
        message,
        refresh: false,
        file: None,
        project: None,
        number: None,
        total: None,
    }
}

impl State {
    /// Кладе команду в скриньку. `true` — замість неї повторюємо попередню, про
    /// яку ще нічого не відомо.
    pub(crate) fn stage(
        &mut self,
        slot: Slot,
        change: Change,
        shown: Option<[f64; 3]>,
        uids: Vec<u32>,
    ) -> Option<(Request, bool)> {
        let at = self.pending.iter().position(|p| p.slot == slot);
        if let Some(p) = at.and_then(|at| self.pending.get_mut(at)) {
            let same = p.change == change;
            if same || p.doubt {
                let first = !p.doubt;
                p.doubt = true;
                let request = Request {
                    order: Order {
                        id: p.id,
                        change: p.change.clone(),
                    },
                    slot: Some(slot),
                    first,
                };
                return Some((request, !same));
            }
        }
        let id = phone_core::random_id().ok()?;
        self.pending.retain(|p| p.slot != slot);
        self.pending.push(Pending {
            slot: slot.clone(),
            id,
            change: change.clone(),
            doubt: true,
            shown,
            uids,
        });
        let request = Request {
            order: Order { id, change },
            slot: Some(slot),
            first: true,
        };
        Some((request, false))
    }

    /// Повтор того самого після перезапуску чи обриву.
    pub(crate) fn again(&mut self, handle: &str) -> Option<Request> {
        let p = self
            .pending
            .iter_mut()
            .find(|p| p.slot.handle() == handle)?;
        let first = !p.doubt;
        p.doubt = true;
        Some(Request {
            order: Order {
                id: p.id,
                change: p.change.clone(),
            },
            slot: Some(p.slot.clone()),
            first,
        })
    }

    /// Скасували чи вже не можна скасувати саме її; новішої зміни це не стосується.
    fn forget_last(&mut self, of: &str) {
        if self.last.as_ref().is_some_and(|last| last.is(of)) {
            self.last = None;
        }
    }

    fn drop_pending(&mut self, id: &[u8; 16]) {
        self.pending.retain(|p| p.id != *id);
    }

    fn settle(&mut self, id: &[u8; 16], doubt: bool) {
        if let Some(p) = self.pending.iter_mut().find(|p| p.id == *id) {
            p.doubt = doubt;
        }
    }

    fn done(
        &mut self,
        request: &Request,
        receipt: Receipt,
        doc: Option<Zeroizing<Vec<u8>>>,
    ) -> Told {
        let id = request.order.id;
        let change = &request.order.change;
        let pending = self.pending.iter().find(|p| p.id == id).cloned();
        self.drop_pending(&id);
        let file = doc.map(|html| {
            let no = match change {
                Change::InvoiceDoc { no } => no.as_str(),
                _ => receipt.invoice.as_deref().unwrap_or(""),
            };
            InvoiceFile {
                name: file_name(no),
                html,
            }
        });
        let message = match change {
            Change::ProjectSave(_) => "Збережено на Mac",
            Change::ProjectStatus(_) => "Стан змінено",
            Change::InvoiceCreate(_) => "Рахунок виставлено",
            Change::InvoicePaid(p) if p.to.is_none() => "Оплату знято",
            Change::InvoicePaid(_) => "Оплату позначено",
            Change::InvoiceDoc { .. } if file.is_some() => "Файл отримано",
            Change::InvoiceDoc { .. } => "Файл цього рахунку — лише на Mac",
            Change::SubscriptionRestore(_) => "Підписку відновлено",
            Change::SubscriptionOff(_) => "Підписку вимкнено",
            Change::Undo { .. } => "Зміну скасовано",
        };
        match change {
            // Прохання файла нічого не міняє: скасовувати нема чого.
            Change::InvoiceDoc { .. } => {}
            Change::Undo { of } => self.forget_last(of),
            _ => self.last = Some(Last::of(id, change, &receipt)),
        }
        if let Change::InvoiceCreate(i) = change {
            self.forms.retain(|f| f.project != i.project);
        }
        if let (Change::ProjectSave(sent), Some(p)) = (change, &pending) {
            self.saved(p, sent, &receipt);
        }
        let shown = pending.and_then(|p| p.shown);
        let total = match change {
            Change::InvoiceCreate(i) => receipt
                .total
                .or(shown.map(|[net, _, _]| net))
                .map(|v| invoice_sum(v, i.ccy)),
            _ => None,
        };
        let mismatch = mismatch(change, shown, &receipt);
        let mut out = told(SentKind::Done, mismatch.unwrap_or_else(|| plain(message)));
        out.refresh = !matches!(change, Change::InvoiceDoc { .. });
        out.file = file;
        out.number = receipt.invoice;
        out.project = receipt.project;
        out.total = total;
        out
    }

    /// Чернетка зникає, хіба людина правила далі, поки команда летіла.
    fn saved(&mut self, p: &Pending, sent: &phone_core::ProjectDraft, receipt: &Receipt) {
        let Slot::Save(key) = &p.slot else { return };
        let Some(at) = self.drafts.iter().position(|d| d.key == *key) else {
            return;
        };
        let Some(draft) = self.drafts.get_mut(at) else {
            return;
        };
        match &receipt.mark {
            Some(mark) if draft.command() != *sent => {
                draft.applied(sent, &p.uids, receipt.project.clone(), mark.clone());
            }
            _ => {
                self.drafts.remove(at);
            }
        }
    }

    pub(crate) fn finish(&mut self, request: &Request, reply: Reply) -> Sent {
        let id = request.order.id;
        let out = match reply {
            Reply::NotSent(why) => {
                if request.first {
                    self.settle(&id, false);
                }
                told(
                    SentKind::NotSent,
                    plain(format!("Не змінено: Mac не відповів ({why})")),
                )
            }
            Reply::Unknown | Reply::Mac(Outcome::NoAnswer) => {
                self.settle(&id, true);
                told(
                    SentKind::Unknown,
                    plain("Mac не відповів, і невідомо, чи зміна дійшла. Повторіть: удруге вона не застосується"),
                )
            }
            Reply::Mac(Outcome::Done { receipt, doc }) => self.done(request, receipt, doc),
            Reply::Mac(Outcome::Off) => {
                // Вимкнені зміни нічого не кажуть про попередню спробу.
                if request.first {
                    self.drop_pending(&id);
                }
                told(
                    SentKind::Off,
                    plain(format!("Зміни з телефона вимкнені. {ENABLE}")),
                )
            }
            Reply::Mac(Outcome::Revoked) => {
                told(SentKind::Revoked, plain("Mac відʼєднав цей iPhone"))
            }
            Reply::Mac(Outcome::Refused(refusal)) => self.refused(request, refusal),
        };
        Sent {
            kind: out.kind,
            message: out.message,
            refresh: out.refresh,
            sealed: self.seal_bytes(),
            file: out.file.map(std::sync::Arc::new),
            project: out.project,
            number: out.number,
            total: out.total,
        }
    }

    fn refused(&mut self, request: &Request, refusal: Refusal) -> Told {
        let id = request.order.id;
        // «Ще не готовий» на повторі не доводить, що попередня спроба не дійшла:
        // Mac міг саме її ще й писати.
        if refusal == Refusal::NotReady {
            if request.first {
                self.settle(&id, false);
            }
            return told(
                SentKind::Refused,
                plain("Mac ще не готовий. Спробуйте за кілька секунд"),
            );
        }
        // Так само й «не записав»: Mac каже це, ще не глянувши, чи знає номер. Забутий
        // номер дав би другий такий самий кошторис.
        if refusal == Refusal::NotSaved && !request.first {
            return told(
                SentKind::Refused,
                plain("Mac зараз не може записати. Чи дійшла зміна раніше, ще невідомо"),
            );
        }
        self.drop_pending(&id);
        // Те саме змінили ще раз або Mac про зміну вже не памʼятає: повтор дав би
        // ту саму відмову, тож «Скасувати» більше не пропонуємо.
        if let Change::Undo { of } = &request.order.change {
            if refusal != Refusal::NotSaved {
                self.forget_last(of);
            }
        }
        match refusal {
            Refusal::Changed => {
                if let Some(Slot::Save(key)) = &request.slot {
                    if let Some(d) = self.drafts.iter_mut().find(|d| d.key == *key) {
                        d.before = None;
                    }
                }
                let mut out = told(
                    SentKind::Changed,
                    plain("На Mac це вже змінили. Оновіть дані й перевірте"),
                );
                out.refresh = true;
                out
            }
            Refusal::NumberTaken(no) => {
                if let Some(Slot::Invoice(project)) = &request.slot {
                    let free = no.clone();
                    self.edit_form(project, |f| f.no = Some(free));
                }
                let mut out = told(
                    SentKind::NumberTaken,
                    plain(format!("Цей номер уже зайнятий. Вільний: {no}")),
                );
                out.number = Some(no);
                out.refresh = true;
                out
            }
            Refusal::Missing => {
                if let Some(Slot::Invoice(project)) = &request.slot {
                    self.forms.retain(|f| f.project != *project);
                }
                let mut out = told(
                    SentKind::Refused,
                    plain(match request.order.change {
                        Change::InvoiceDoc { .. } => "Файл цього рахунку — лише на Mac",
                        _ => "На Mac цього вже немає",
                    }),
                );
                out.refresh = true;
                out
            }
            Refusal::Invalid(field) => {
                if let Some(Slot::Save(key)) = &request.slot {
                    if let Some(d) = self.drafts.iter_mut().find(|d| d.key == *key) {
                        d.mac_error = Some(field.clone());
                    }
                }
                told(
                    SentKind::Refused,
                    plain(format!("Mac не прийняв поле «{}»", field_name(&field))),
                )
            }
            Refusal::NotSaved | Refusal::NotReady => told(
                SentKind::Refused,
                plain("Mac не зміг записати. Нічого не змінено"),
            ),
        }
    }
}
