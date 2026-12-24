//! Форма рахунку: ті самі поля, що у вікні `invoiceFlow` на Mac, підставлені з
//! реквізитів клієнта. Суми чистих цін і з податком рахує `estimate`.

use std::sync::Arc;

use phone_core::{Ccy, Change, Format, InvoiceDraft, Order, Prices, Project, Snapshot};

use crate::draft::model::{self, field_name, text_error, Text, TextField};
use crate::draft::outbox::{Slot, ENABLE};
use crate::draft::view::FieldView;
use crate::draft::{project, refused, today, DraftError, Drafts, Outgoing, PendingRow};
use crate::estimate::{self, Line, Terms};
use crate::ledger::Ledger;
use crate::money::{phrase, sum, Cents, Phrase, Sum, Tone, NBSP};
use crate::number;
use crate::when::Date;

#[derive(uniffi::Enum, Debug, Clone, Copy, PartialEq)]
pub enum InvoiceCurrency {
    Usd,
    Eur,
    Uah,
}

impl InvoiceCurrency {
    fn of(c: Ccy) -> Self {
        match c {
            Ccy::Usd => Self::Usd,
            Ccy::Eur => Self::Eur,
            Ccy::Uah => Self::Uah,
        }
    }

    fn wire(self) -> Ccy {
        match self {
            Self::Usd => Ccy::Usd,
            Self::Eur => Ccy::Eur,
            Self::Uah => Ccy::Uah,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Usd => "USD",
            Self::Eur => "EUR",
            Self::Uah => "UAH",
        }
    }
}

#[derive(uniffi::Enum, Debug, Clone, Copy, PartialEq)]
pub enum InvoiceFormat {
    ActBoth,
    Both,
    ActEn,
    En,
    ActUa,
    Ua,
}

/// Порядок і підписи — `INVC_FORMATS` у шаблоні.
const FORMATS: [(InvoiceFormat, Format, &str); 6] = [
    (
        InvoiceFormat::ActBoth,
        Format::ActBoth,
        "Інвойс-акт, двомовний",
    ),
    (InvoiceFormat::Both, Format::Both, "Інвойс, двомовний"),
    (
        InvoiceFormat::ActEn,
        Format::ActEn,
        "Інвойс-акт, англійською",
    ),
    (InvoiceFormat::En, Format::En, "Інвойс, англійською"),
    (
        InvoiceFormat::ActUa,
        Format::ActUa,
        "Інвойс-акт, українською",
    ),
    (InvoiceFormat::Ua, Format::Ua, "Інвойс, українською"),
];

#[derive(uniffi::Enum, Debug, Clone, Copy, PartialEq)]
pub enum PriceKind {
    Net,
    WithTax,
}

impl PriceKind {
    fn wire(self) -> Prices {
        match self {
            Self::Net => Prices::Net,
            Self::WithTax => Prices::WithTax,
        }
    }

    fn of(p: Prices) -> Self {
        match p {
            Prices::Net => Self::Net,
            Prices::WithTax => Self::WithTax,
        }
    }
}

#[derive(uniffi::Enum, Clone, Copy)]
pub enum InvoiceField {
    No,
    Date,
    Cname,
    Creg,
    Caddr,
    Agr,
    Agrd,
}

#[derive(uniffi::Record)]
pub struct CurrencyChoice {
    pub currency: InvoiceCurrency,
    pub label: String,
    /// Чому вибрати не можна.
    pub unavailable: Option<String>,
}

#[derive(uniffi::Record)]
pub struct FormatChoice {
    pub format: InvoiceFormat,
    pub label: String,
}

#[derive(uniffi::Record)]
pub struct PriceChoice {
    pub prices: PriceKind,
    pub label: String,
}

#[derive(uniffi::Record)]
pub struct OpenQuestion {
    pub title: String,
    pub text: Phrase,
    pub replace_label: String,
    pub replace_hint: String,
    pub keep_label: String,
    pub keep_hint: String,
}

#[derive(uniffi::Record)]
pub struct InvoiceFormView {
    pub client: String,
    pub project: String,
    pub no: FieldView,
    pub date: FieldView,
    /// Той самий день для календаря; `None` — дата не читається.
    pub date_iso: Option<String>,
    pub profiles: Vec<String>,
    pub profile: Option<String>,
    pub cname: FieldView,
    pub creg: FieldView,
    pub caddr: FieldView,
    pub agr: FieldView,
    pub agrd: FieldView,
    pub currency: InvoiceCurrency,
    pub currencies: Vec<CurrencyChoice>,
    /// «1 $ = 0,8889 €»; `None` — курсу немає.
    pub euro_rate: Option<String>,
    pub prices: PriceKind,
    pub price_choices: Vec<PriceChoice>,
    pub format: InvoiceFormat,
    pub formats: Vec<FormatChoice>,
    /// Сума чистих цін і з податком у вибраній валюті.
    pub net: Option<Sum>,
    pub with_tax: Option<Sum>,
    /// Сума рахунку за вибраними цінами.
    pub total: Option<Sum>,
    /// Є неоплачені рахунки: відповідь обовʼязкова.
    pub open_question: Option<OpenQuestion>,
    pub replace: Option<bool>,
    /// Чому виставити не можна.
    pub blocked: Option<String>,
    /// Попередній рахунок невідомо чи дійшов: кнопка тоді перевіряє, а не виставляє вдруге.
    pub unknown: Option<String>,
    /// Він самий, для «Повторити» й «Не повторювати». Поля тоді показують відправлене.
    pub pending: Option<PendingRow>,
    pub can_issue: bool,
}

#[derive(Clone)]
struct Form {
    no: Text,
    date: String,
    profile: Option<String>,
    cname: Text,
    creg: Text,
    caddr: Text,
    agr: Text,
    agrd: Text,
    currency: InvoiceCurrency,
    prices: PriceKind,
    format: InvoiceFormat,
    replace: Option<bool>,
}

/// Те, що людина змінила у формі; решта йде зі знімка. Замаскованих значень
/// тут не буває: такі поля не правляться.
#[derive(Clone, PartialEq)]
pub(crate) struct SavedForm {
    pub project: String,
    pub no: Option<String>,
    pub date: Option<String>,
    pub profile: Option<String>,
    pub cname: Option<String>,
    pub creg: Option<String>,
    pub caddr: Option<String>,
    pub agr: Option<String>,
    pub agrd: Option<String>,
    pub currency: Option<InvoiceCurrency>,
    pub prices: Option<PriceKind>,
    pub format: Option<InvoiceFormat>,
    /// Відповідь і неоплачені рахунки, про які її дано.
    pub replace: Option<(bool, Vec<String>)>,
}

impl SavedForm {
    pub fn new(project: &str) -> SavedForm {
        SavedForm {
            project: project.to_string(),
            no: None,
            date: None,
            profile: None,
            cname: None,
            creg: None,
            caddr: None,
            agr: None,
            agrd: None,
            currency: None,
            prices: None,
            format: None,
            replace: None,
        }
    }
}

#[derive(uniffi::Object)]
pub struct InvoiceForm {
    snap: Arc<Snapshot>,
    drafts: Arc<Drafts>,
    /// Місце проєкту в `snap.projects`.
    at: usize,
    /// Те, що підставляє Mac.
    defaults: Form,
}

// Вручну: всередині реквізити клієнта.
impl std::fmt::Debug for InvoiceForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("InvoiceForm(…)")
    }
}

const NO_CLIENT: &str = "Без клієнта";

/// «ДД.ММ.РРРР» чи «РРРР-ММ-ДД», як `parseDateUA`; чи є такий день, скаже
/// `Order::check`.
fn parse_date(text: &str) -> Option<String> {
    let text = model::trimmed(text);
    let number = |s: &str, len: std::ops::RangeInclusive<usize>| {
        (len.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<u32>().ok())
            .flatten()
    };
    let mut parts = text.split(['.', '-']);
    let (a, b, c) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let (y, m, d) = if text.contains('.') && !text.contains('-') {
        (number(c, 4..=4)?, number(b, 1..=2)?, number(a, 1..=2)?)
    } else if !text.contains('.') {
        (number(a, 4..=4)?, number(b, 1..=2)?, number(c, 1..=2)?)
    } else {
        return None;
    };
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// Так дату підставляє форма; день із календаря має виглядати так само.
pub(crate) fn date_text(d: Date) -> String {
    format!("{:02}.{:02}.{:04}", d.d, d.m, d.y)
}

/// Євро за долар із курсів знімка.
fn euro_of(snap: &Snapshot) -> Option<f64> {
    let k = |code: &str| {
        snap.rates
            .iter()
            .find(|r| r.ccy == code && crate::money::usable(r.k))
            .map_or(0.0, |r| r.k)
    };
    estimate::euro(k("USD"), k("EUR"))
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

fn unavailable(c: InvoiceCurrency, p: &Project, snap: &Snapshot) -> Option<&'static str> {
    match c {
        InvoiceCurrency::Usd => None,
        InvoiceCurrency::Eur => euro_of(snap).is_none().then_some("Курсу євро зараз немає"),
        InvoiceCurrency::Uah => (p.usd <= 0.0).then_some("У кошторисі не заданий курс ₴"),
    }
}

impl InvoiceForm {
    pub(crate) fn open(
        drafts: Arc<Drafts>,
        ledger: &Ledger,
        key: &str,
        now: i64,
    ) -> Result<InvoiceForm, DraftError> {
        let snap = Arc::clone(&ledger.snap);
        let found = project(&snap, key).ok_or_else(|| refused("Такого проєкту вже немає"))?;
        let at = snap
            .projects
            .iter()
            .position(|p| std::ptr::eq(p, found))
            .ok_or_else(|| refused("Такого проєкту вже немає"))?;
        let client = found
            .client_at
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| snap.clients.get(i));
        let masked = |field: &str| client.is_some_and(|c| c.masked.iter().any(|m| m == field));
        let text = |value: Option<&String>, field: &str| {
            Text::from(value.map_or("", String::as_str), masked(field))
        };
        let mut cname = text(client.map(|c| &c.name), "name");
        if cname.text.is_empty() && found.client != NO_CLIENT {
            // Mac тоді пропонує назву клієнта з проєкту. Замаскована — лише
            // заготовка: її треба набрати заново.
            cname.text = found.client.clone();
            if client.is_none() && found.masked.iter().any(|m| m == "client") {
                cname.base = found.client.clone();
                cname.masked = true;
            }
        }
        let currency = client
            .map(|c| InvoiceCurrency::of(c.ccy))
            .filter(|c| unavailable(*c, found, &snap).is_none())
            .unwrap_or(InvoiceCurrency::Usd);
        let format = client
            .and_then(|c| FORMATS.iter().find(|f| f.1 == c.format))
            .map_or(InvoiceFormat::ActBoth, |f| f.0);
        let today = today(ledger, now);
        // Проєкту вже нема — і набраному для нього нема куди піти.
        drafts.state().forms.retain(|f| {
            snap.projects
                .iter()
                .any(|p| p.id.as_deref() == Some(f.project.as_str()))
        });
        let defaults = Form {
            no: Text::from(snap.next_invoice.as_deref().unwrap_or(""), false),
            date: date_text(today),
            profile: snap.profiles.first().cloned(),
            cname,
            creg: text(client.map(|c| &c.reg), "reg"),
            caddr: text(client.map(|c| &c.addr), "addr"),
            agr: text(client.map(|c| &c.agr), "agr"),
            agrd: text(client.map(|c| &c.agr_date), "agr_date"),
            currency,
            prices: PriceKind::Net,
            format,
            replace: None,
        };
        Ok(InvoiceForm {
            snap,
            drafts,
            at,
            defaults,
        })
    }

    fn project(&self) -> Option<&Project> {
        self.snap.projects.get(self.at)
    }

    /// Реквізити є в записі клієнта: незмінене тоді йде «без змін».
    fn known(&self) -> bool {
        self.project().is_some_and(|p| {
            p.client_at
                .and_then(|i| usize::try_from(i).ok())
                .is_some_and(|i| self.snap.clients.get(i).is_some())
        })
    }

    fn slot(&self) -> Option<Slot> {
        self.project()?.id.clone().map(Slot::Invoice)
    }

    /// Типові значення й поверх них набране. Те, що тепер не годиться
    /// (зниклий профіль, недоступна валюта, інші неоплачені), — звичайна зміна
    /// даних: лишається типове.
    fn current(&self) -> Form {
        let mut form = self.defaults.clone();
        let (Some(p), Some(Slot::Invoice(id))) = (self.project(), self.slot()) else {
            return form;
        };
        let saved = self.drafts.state().form(&id);
        let known = self.known();
        if let Some(no) = saved.no {
            form.no.text = no;
        }
        if let Some(date) = saved.date {
            form.date = date;
        }
        if let Some(profile) = saved.profile {
            if self.snap.profiles.contains(&profile) {
                form.profile = Some(profile);
            }
        }
        for (field, value) in [
            (&mut form.cname, saved.cname),
            (&mut form.creg, saved.creg),
            (&mut form.caddr, saved.caddr),
            (&mut form.agr, saved.agr),
            (&mut form.agrd, saved.agrd),
        ] {
            if let Some(value) = value.filter(|_| !(known && field.masked)) {
                field.text = value;
            }
        }
        if let Some(c) = saved.currency {
            if unavailable(c, p, &self.snap).is_none() {
                form.currency = c;
            }
        }
        form.prices = saved.prices.unwrap_or(form.prices);
        form.format = saved.format.unwrap_or(form.format);
        form.replace = saved
            .replace
            .filter(|(_, open)| *open == p.open)
            .map(|(replace, _)| replace);
        match self.waiting() {
            Some((sent, _)) => as_sent(form, &sent),
            None => form,
        }
    }

    /// Рахунок, про який ще невідомо, чи дійшов, і сума, яку людина бачила.
    fn waiting(&self) -> Option<(InvoiceDraft, Option<f64>)> {
        let slot = self.slot()?;
        let state = self.drafts.state();
        let pending = state.pending_at(&slot).filter(|p| p.doubt)?;
        match &pending.change {
            Change::InvoiceCreate(sent) => {
                Some((sent.clone(), pending.shown.map(|[total, _, _]| total)))
            }
            _ => None,
        }
    }

    /// Записує правку в чернетки й віддає новий вигляд. Поки доля рахунку невідома,
    /// правити нічого: повтор шле відправлене, і правка мовчки зникла б.
    fn edit(&self, edit: impl FnOnce(&mut SavedForm)) -> InvoiceFormView {
        if let (Some(Slot::Invoice(id)), None) = (self.slot(), self.waiting()) {
            self.drafts.state().edit_form(&id, edit);
        }
        self.shown(&self.current())
    }

    fn amount(&self, form: &Form, prices: PriceKind) -> Option<f64> {
        let p = self.project()?;
        let terms = Terms {
            tax: p.tax,
            usd: p.usd,
        };
        estimate::invoice(
            &terms,
            &lines(p),
            form.currency.wire(),
            prices.wire(),
            euro_of(&self.snap),
        )
    }

    fn blocked(&self) -> Option<String> {
        if !self.snap.can_change {
            return Some(format!("Зміни з телефона вимкнені. {ENABLE}"));
        }
        let Some(p) = self.project() else {
            return Some("Такого проєкту вже немає".into());
        };
        let Some(id) = &p.id else {
            return Some("Рахунок за цим проєктом виставляють на Mac".into());
        };
        if p.rows.is_empty() {
            return Some("У кошторисі немає рядків: нема з чого зібрати рахунок".into());
        }
        if p.masked.iter().any(|m| m == "open") {
            return Some("Номер неоплаченого рахунку приховано: виставте на Mac".into());
        }
        if self.drafts.state().draft(id).is_some_and(|d| d.changed()) {
            return Some("У кошторисі є незбережені зміни: спершу збережіть їх на Mac".into());
        }
        None
    }

    fn errors(&self, form: &Form) -> [Option<&'static str>; 7] {
        let known = self.known();
        let date = day(&form.date).is_none().then_some("Дата — ДД.ММ.РРРР");
        let no = model::trimmed(&form.no.text);
        let taken = self
            .snap
            .invoices
            .iter()
            .any(|i| i.no == no)
            .then_some("Цей номер уже зайнятий");
        [
            text_error(&form.no, false, TextField::No).or(taken),
            date,
            text_error(&form.cname, known, TextField::Cname),
            text_error(&form.creg, known, TextField::Creg),
            text_error(&form.caddr, known, TextField::Caddr),
            text_error(&form.agr, known, TextField::Agr),
            text_error(&form.agrd, known, TextField::Agrd),
        ]
    }

    fn command(&self, form: &Form) -> Option<InvoiceDraft> {
        let p = self.project()?;
        let known = self.known();
        let currency = form.currency;
        Some(InvoiceDraft {
            project: p.id.clone()?,
            mark: p.mark.clone(),
            open: p.open.clone(),
            replace: !p.open.is_empty() && form.replace == Some(true),
            no: model::trimmed(&form.no.text).to_string(),
            date: parse_date(&form.date)?,
            profile: form.profile.clone()?,
            cname: form.cname.value(known),
            creg: form.creg.value(known),
            caddr: form.caddr.value(known),
            agr: form.agr.value(known),
            agrd: form.agrd.value(known),
            ccy: currency.wire(),
            eur: (currency == InvoiceCurrency::Eur)
                .then(|| euro_of(&self.snap))
                .flatten(),
            format: FORMATS
                .iter()
                .find(|f| f.0 == form.format)
                .map_or(Format::ActBoth, |f| f.1),
            prices: form.prices.wire(),
        })
    }

    /// Чого бракує, щоб виставити; `None` — усе готово.
    fn missing(&self, form: &Form) -> Option<String> {
        if let Some(why) = self.blocked() {
            return Some(why);
        }
        if self.errors(form).iter().any(Option::is_some) {
            return Some("Виправте поля з помилками".into());
        }
        if form.profile.is_none() {
            return Some("Немає моїх реквізитів: заповніть їх на Mac".into());
        }
        let p = self.project()?;
        if let Some(why) = unavailable(form.currency, p, &self.snap) {
            return Some(why.into());
        }
        if !p.open.is_empty() && form.replace.is_none() {
            return Some("Виберіть: правка старого рахунку чи окремий платіж".into());
        }
        let change = Change::InvoiceCreate(self.command(form)?);
        Order {
            id: [0; 16],
            change,
        }
        .check()
        .err()
        .map(|r| match r {
            phone_core::Refusal::Invalid(f) => {
                format!("Mac не прийме поле «{}»", field_name(&f))
            }
            _ => "Mac не прийме цей рахунок".into(),
        })
    }

    fn question(&self) -> Option<OpenQuestion> {
        let p = self.project()?;
        if p.open.is_empty() {
            return None;
        }
        let listed: Vec<(&String, Option<Sum>)> = p
            .open
            .iter()
            .map(|no| {
                let found = self.snap.invoices.iter().find(|i| i.no == *no);
                let amount =
                    found.map(|i| sum(i.amount, &i.ccy, Cents::Present, false, Tone::Plain));
                (no, amount)
            })
            .collect();
        let text = phrase(|pick| {
            let list: Vec<String> = listed
                .iter()
                .map(|(no, amount)| match amount {
                    Some(amount) => format!("{no} на {}", pick(amount)),
                    None => (*no).clone(),
                })
                .collect();
            format!(
                "Виставлено: {}. Новий рахунок — це правка старого чи окремий платіж?",
                list.join("; ")
            )
        });
        Some(OpenQuestion {
            title: "Цей проєкт уже має рахунок без оплати".into(),
            text,
            replace_label: "Це правка: замінити старий".into(),
            replace_hint: "старий лишиться в журналі, але не чекатиме оплати".into(),
            keep_label: "Окремий платіж: лишити обидва".into(),
            keep_hint: "обидва чекатимуть оплати".into(),
        })
    }

    fn shown(&self, form: &Form) -> InvoiceFormView {
        let known = self.known();
        let p = self.project();
        let waiting = self.waiting();
        // Відправлене вже перевіряли; а номер у свіжому знімку міг зайняти воно саме.
        let errors = match waiting {
            Some(_) => [None; 7],
            None => self.errors(form),
        };
        let [no_e, date_e, cname_e, creg_e, caddr_e, agr_e, agrd_e] = errors;
        let field = |t: &Text, owned: bool, error: Option<&str>| FieldView {
            text: t.text.clone(),
            locked: owned && t.masked,
            error: error.map(Into::into),
        };
        let money = |v: Option<f64>| {
            v.map(|v| sum(v, form.currency.code(), Cents::Present, false, Tone::Plain))
        };
        let tax = p.map_or(0.0, |p| p.tax);
        let unknown = waiting.as_ref().map(|(sent, _)| {
            format!(
                "Невідомо, чи дійшов рахунок № {}. Двічі він не виставиться",
                sent.no
            )
        });
        let pending = self.slot().and_then(|slot| {
            let state = self.drafts.state();
            let pending = state.pending_at(&slot).filter(|p| p.doubt)?;
            Some(state.row(&self.snap, pending))
        });
        let shown = waiting.as_ref().and_then(|(_, total)| *total);
        // Питання про нові неоплачені до вже відправленого не стосується.
        let asked = waiting
            .as_ref()
            .is_none_or(|(sent, _)| p.is_some_and(|p| p.open == sent.open));
        // Неактивна кнопка без пояснення виглядає зламаною: питання чи помилка
        // можуть бути далеко вгорі.
        let missing = self.missing(form);
        let blocked = match &unknown {
            Some(_) => self.blocked(),
            None => missing.clone(),
        };
        InvoiceFormView {
            client: p.map_or_else(String::new, |p| p.client.clone()),
            project: p.map_or_else(String::new, |p| p.name.clone()),
            no: field(&form.no, false, no_e),
            date: FieldView {
                text: form.date.clone(),
                locked: false,
                error: date_e.map(Into::into),
            },
            date_iso: day(&form.date),
            profiles: self.snap.profiles.clone(),
            profile: form.profile.clone(),
            cname: field(&form.cname, known, cname_e),
            creg: field(&form.creg, known, creg_e),
            caddr: field(&form.caddr, known, caddr_e),
            agr: field(&form.agr, known, agr_e),
            agrd: field(&form.agrd, known, agrd_e),
            currency: form.currency,
            currencies: [
                (InvoiceCurrency::Usd, "USD"),
                (InvoiceCurrency::Eur, "EUR"),
                (InvoiceCurrency::Uah, "UAH"),
            ]
            .into_iter()
            .map(|(currency, label)| CurrencyChoice {
                currency,
                label: label.into(),
                unavailable: p
                    .and_then(|p| unavailable(currency, p, &self.snap))
                    .map(Into::into),
            })
            .collect(),
            euro_rate: euro_of(&self.snap)
                .map(|eur| format!("1{NBSP}$ = {}{NBSP}€", number::show(eur))),
            prices: form.prices,
            price_choices: vec![
                PriceChoice {
                    prices: PriceKind::Net,
                    label: "Чисті (без податку)".into(),
                },
                PriceChoice {
                    prices: PriceKind::WithTax,
                    label: format!("З податком (+{}{NBSP}%)", number::show(tax)),
                },
            ],
            format: form.format,
            formats: FORMATS
                .iter()
                .map(|(format, _, label)| FormatChoice {
                    format: *format,
                    label: (*label).into(),
                })
                .collect(),
            net: money(self.amount(form, PriceKind::Net)),
            with_tax: money(self.amount(form, PriceKind::WithTax)),
            total: money(shown.or_else(|| self.amount(form, form.prices))),
            open_question: self.question().filter(|_| asked),
            replace: form.replace,
            can_issue: unknown.is_some() || missing.is_none(),
            blocked,
            unknown,
            pending,
        }
    }
}

/// Форма з тим, що вже відправлено; не надіслане («без змін») лишається зі знімка.
fn as_sent(mut form: Form, sent: &InvoiceDraft) -> Form {
    form.no.text.clone_from(&sent.no);
    if let Some(d) = Date::parse(&sent.date) {
        form.date = date_text(d);
    }
    form.profile = Some(sent.profile.clone());
    for (field, value) in [
        (&mut form.cname, &sent.cname),
        (&mut form.creg, &sent.creg),
        (&mut form.caddr, &sent.caddr),
        (&mut form.agr, &sent.agr),
        (&mut form.agrd, &sent.agrd),
    ] {
        if let Some(value) = value {
            field.text.clone_from(value);
        }
    }
    form.currency = InvoiceCurrency::of(sent.ccy);
    form.prices = PriceKind::of(sent.prices);
    if let Some(f) = FORMATS.iter().find(|f| f.1 == sent.format) {
        form.format = f.0;
    }
    form.replace = (!sent.open.is_empty()).then_some(sent.replace);
    form
}

fn valid_date(date: &str) -> bool {
    Order {
        id: [0; 16],
        change: Change::InvoicePaid(phone_core::PaidChange {
            no: "x".into(),
            was: None,
            to: Some(date.to_string()),
        }),
    }
    .check()
    .is_ok()
}

/// Прочитана й справжня дата як «РРРР-ММ-ДД».
fn day(text: &str) -> Option<String> {
    parse_date(text).filter(|date| valid_date(date))
}

#[uniffi::export]
impl Drafts {
    /// Вікно рахунку за проєктом; після нового знімка відкрити заново.
    pub fn invoice_form(
        self: Arc<Self>,
        ledger: Arc<Ledger>,
        key: String,
        now: i64,
    ) -> Result<Arc<InvoiceForm>, DraftError> {
        InvoiceForm::open(self, &ledger, &key, now).map(Arc::new)
    }
}

#[uniffi::export]
impl InvoiceForm {
    pub fn view(&self) -> InvoiceFormView {
        self.shown(&self.current())
    }

    /// Забути набране: знову те, що підставляє Mac. Непідтверджений рахунок
    /// це не скидає.
    pub fn reset(&self) -> InvoiceFormView {
        if let Some(Slot::Invoice(id)) = self.slot() {
            self.drafts.state().forms.retain(|f| f.project != id);
        }
        self.view()
    }

    pub fn set_text(&self, field: InvoiceField, text: String) -> InvoiceFormView {
        let mut text = model::typed(text);
        // Календар віддає «РРРР-ММ-ДД»; набране з крапками лишаємо як є.
        if matches!(field, InvoiceField::Date) && text.contains('-') {
            if let Some(d) = day(&text).and_then(|d| Date::parse(&d)) {
                text = date_text(d);
            }
        }
        let d = &self.defaults;
        let (default, masked) = match field {
            InvoiceField::No => (&d.no.text, false),
            InvoiceField::Date => (&d.date, false),
            InvoiceField::Cname => (&d.cname.text, d.cname.masked),
            InvoiceField::Creg => (&d.creg.text, d.creg.masked),
            InvoiceField::Caddr => (&d.caddr.text, d.caddr.masked),
            InvoiceField::Agr => (&d.agr.text, d.agr.masked),
            InvoiceField::Agrd => (&d.agrd.text, d.agrd.masked),
        };
        if masked && self.known() {
            return self.view();
        }
        let value = (text != *default).then_some(text);
        self.edit(|s| {
            let slot = match field {
                InvoiceField::No => &mut s.no,
                InvoiceField::Date => &mut s.date,
                InvoiceField::Cname => &mut s.cname,
                InvoiceField::Creg => &mut s.creg,
                InvoiceField::Caddr => &mut s.caddr,
                InvoiceField::Agr => &mut s.agr,
                InvoiceField::Agrd => &mut s.agrd,
            };
            *slot = value;
        })
    }

    /// Назва профілю з `profiles`; інша ігнорується.
    pub fn set_profile(&self, profile: String) -> InvoiceFormView {
        if !self.snap.profiles.contains(&profile) {
            return self.view();
        }
        let value = (self.defaults.profile.as_ref() != Some(&profile)).then_some(profile);
        self.edit(|s| s.profile = value)
    }

    /// Недоступну валюту вибрати не можна.
    pub fn set_currency(&self, currency: InvoiceCurrency) -> InvoiceFormView {
        if !self
            .project()
            .is_some_and(|p| unavailable(currency, p, &self.snap).is_none())
        {
            return self.view();
        }
        let value = (currency != self.defaults.currency).then_some(currency);
        self.edit(|s| s.currency = value)
    }

    pub fn set_prices(&self, prices: PriceKind) -> InvoiceFormView {
        let value = (prices != self.defaults.prices).then_some(prices);
        self.edit(|s| s.prices = value)
    }

    pub fn set_format(&self, format: InvoiceFormat) -> InvoiceFormView {
        let value = (format != self.defaults.format).then_some(format);
        self.edit(|s| s.format = value)
    }

    /// Відповідь на `open_question`.
    pub fn set_replace(&self, replace: bool) -> InvoiceFormView {
        let open = self.project().map(|p| p.open.clone()).unwrap_or_default();
        self.edit(|s| s.replace = Some((replace, open)))
    }

    /// Готова команда «виставити»; поки доля попередньої невідома — вона сама.
    pub fn prepare(&self) -> Result<Outgoing, DraftError> {
        let form = self.current();
        let slot = self
            .slot()
            .ok_or_else(|| refused("Рахунок за цим проєктом виставляють на Mac"))?;
        if let Some((sent, _)) = self.waiting() {
            let change = Change::InvoiceCreate(sent);
            return self.drafts.outgoing(slot, change, None, Vec::new());
        }
        if let Some(why) = self.missing(&form) {
            return Err(refused(&why));
        }
        let command = self
            .command(&form)
            .ok_or_else(|| refused("Виправте поля з помилками"))?;
        let total = self
            .amount(&form, form.prices)
            .ok_or_else(|| refused("Немає курсу валюти рахунку"))?;
        self.drafts.outgoing(
            slot,
            Change::InvoiceCreate(command),
            Some([total; 3]),
            Vec::new(),
        )
    }
}
