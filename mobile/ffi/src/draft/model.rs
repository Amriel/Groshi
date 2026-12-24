//! Чернетка кошторису: що людина набрала, з чого почала, і яка з цього вийде
//! команда. Межі полів не переписані тут: кожне значення перевіряє `Order::check`.

use phone_core::{
    Change, InvoiceDraft, Order, Project, ProjectDraft, Refusal, RowDraft, Template, Unit,
};

use crate::estimate::{Line, Terms};
use crate::number;

/// Пасту на мегабайт поле не тримає: найдовше з дозволених — 300 знаків.
const MAX_TYPED: usize = 4096;

/// Обрізання з країв — як у `Order::check`: U+FEFF `trim` у Rust лишає.
pub(crate) fn trimmed(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

pub(crate) fn typed(s: String) -> String {
    match s.char_indices().nth(MAX_TYPED) {
        Some((at, _)) => s.get(..at).unwrap_or_default().to_string(),
        None => s,
    }
}

/// Текстове поле. `base` — значення, з якого почали (на Mac або в джерелі копії).
#[derive(Clone, PartialEq)]
pub(crate) struct Text {
    pub text: String,
    pub base: String,
    /// Маска щось у `base` сховала: назад такий текст слати не можна.
    pub masked: bool,
}

impl Text {
    pub fn from(value: &str, masked: bool) -> Text {
        Text {
            text: value.to_string(),
            base: value.to_string(),
            masked,
        }
    }

    pub fn empty() -> Text {
        Text::from("", false)
    }

    fn same(&self) -> bool {
        trimmed(&self.text) == trimmed(&self.base)
    }

    /// Значення для команди. `owned` — поле вже є на Mac: незмінене й замасковане
    /// тоді йде `None`. Незмінене — теж, бо стара назва з пробілом чи невидимим
    /// знаком інакше не пройшла б перевірку.
    pub fn value(&self, owned: bool) -> Option<String> {
        if owned && (self.masked || self.same()) {
            None
        } else {
            Some(trimmed(&self.text).to_string())
        }
    }

    /// Нове поле з джерела, де маска щось сховала, треба набрати заново.
    pub fn retype(&self, owned: bool) -> bool {
        !owned && self.masked && !trimmed(&self.text).is_empty() && self.same()
    }
}

/// Числове поле. `value` — останнє правильне: хибне введення суму не обнуляє.
#[derive(Clone, PartialEq)]
pub(crate) struct Num {
    pub text: String,
    pub value: f64,
    pub base: f64,
    pub bad: Option<Bad>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Bad {
    NotNumber,
    Negative,
    TooBig,
}

impl Bad {
    pub fn text(self) -> &'static str {
        match self {
            Bad::NotNumber => "Не число",
            Bad::Negative => "Не може бути відʼємним",
            Bad::TooBig => "Забагато",
        }
    }
}

impl Num {
    pub fn from(v: f64) -> Num {
        Num {
            text: number::show(v),
            value: v,
            base: v,
            bad: None,
        }
    }

    pub fn set(&mut self, text: String, which: NumField) {
        let text = typed(text);
        match number::parse(&text) {
            Ok(v) if which.accepts(v) => {
                self.value = v;
                self.bad = None;
            }
            Ok(v) if v < 0.0 && which != NumField::Ind => self.bad = Some(Bad::Negative),
            Ok(_) => self.bad = Some(Bad::TooBig),
            Err(_) => self.bad = Some(Bad::NotNumber),
        }
        self.text = text;
    }

    fn changed(&self) -> bool {
        self.bad.is_some() || self.value != self.base
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum NumField {
    Rate,
    Tax,
    Usd,
    RowRate,
    Days,
    Ot,
    Ind,
}

impl NumField {
    /// Чи прийме це число `Order::check`.
    fn accepts(self, v: f64) -> bool {
        let mut p = probe();
        let mut row = probe_row();
        match self {
            NumField::Rate => p.rate = v,
            NumField::Tax => p.tax = v,
            NumField::Usd => p.usd = v,
            NumField::RowRate => row.rate = v,
            NumField::Days => row.days = v,
            NumField::Ot => row.ot = v,
            NumField::Ind => row.ind = v,
        }
        p.rows.push(row);
        passes(Change::ProjectSave(p))
    }
}

#[derive(Clone, Copy)]
pub(crate) enum TextField {
    Client,
    Name,
    Task,
    Note,
    No,
    Cname,
    Creg,
    Caddr,
    Agr,
    Agrd,
}

impl TextField {
    fn required(self) -> bool {
        matches!(
            self,
            TextField::Client
                | TextField::Name
                | TextField::Task
                | TextField::No
                | TextField::Cname
        )
    }

    fn accepts(self, value: &str) -> bool {
        let v = Some(value.to_string());
        match self {
            TextField::Client | TextField::Name | TextField::Task | TextField::Note => {
                let mut p = probe();
                let mut row = probe_row();
                match self {
                    TextField::Client => p.client = v,
                    TextField::Name => p.name = v,
                    TextField::Task => row.task = v,
                    _ => row.note = v,
                }
                p.rows.push(row);
                passes(Change::ProjectSave(p))
            }
            _ => {
                let mut i = probe_invoice();
                match self {
                    TextField::No => i.no = value.to_string(),
                    TextField::Cname => i.cname = v,
                    TextField::Creg => i.creg = v,
                    TextField::Caddr => i.caddr = v,
                    TextField::Agr => i.agr = v,
                    _ => i.agrd = v,
                }
                passes(Change::InvoiceCreate(i))
            }
        }
    }
}

fn passes(change: Change) -> bool {
    Order {
        id: [0; 16],
        change,
    }
    .check()
    .is_ok()
}

fn probe() -> ProjectDraft {
    ProjectDraft {
        id: None,
        mark: None,
        client: Some("x".into()),
        name: Some("x".into()),
        rate: 0.0,
        tax: 0.0,
        usd: 0.0,
        rows: Vec::new(),
    }
}

fn probe_row() -> RowDraft {
    RowDraft {
        id: None,
        task: Some("x".into()),
        kind: "Other".into(),
        unit: Unit::Days,
        rate: 0.0,
        days: 0.0,
        ot: 0.0,
        ind: 0.0,
        note: None,
    }
}

fn probe_invoice() -> InvoiceDraft {
    InvoiceDraft {
        project: "x".into(),
        mark: "0".repeat(16),
        open: Vec::new(),
        replace: false,
        no: "x".into(),
        date: "2026-01-01".into(),
        profile: "x".into(),
        cname: None,
        creg: None,
        caddr: None,
        agr: None,
        agrd: None,
        ccy: phone_core::Ccy::Usd,
        eur: None,
        format: phone_core::Format::ActBoth,
        prices: phone_core::Prices::Net,
    }
}

/// Помилка біля текстового поля; `None` — поле годиться.
pub(crate) fn text_error(t: &Text, owned: bool, field: TextField) -> Option<&'static str> {
    if t.retype(owned) {
        return Some("Частину приховано: введіть заново");
    }
    let value = t.value(owned)?;
    if value.is_empty() {
        return field.required().then_some("Заповніть поле");
    }
    (!field.accepts(&value)).then_some("Задовгий текст або недопустимі знаки")
}

/// Назва поля з `Invalid` — словами з екрана.
pub(crate) fn field_name(field: &str) -> &'static str {
    match field {
        "client" => "Клієнт",
        "name" => "Назва",
        "rate" => "Ставка",
        "tax" => "Податок",
        "usd" => "Курс",
        "rows" | "rows.id" => "Рядки",
        "rows.task" => "Робота",
        "rows.kind" => "Тип роботи",
        "rows.note" => "Нотатка",
        "rows.rate" => "Ставка рядка",
        "rows.days" => "Кількість",
        "rows.ot" => "Овертайм",
        "rows.ind" => "Окремі витрати",
        "no" => "Номер",
        "date" | "was" => "Дата",
        "to" => "Стан",
        "profile" => "Мої реквізити",
        "cname" => "Клієнт",
        "creg" => "Код",
        "caddr" => "Адреса",
        "agr" => "Договір",
        "agrd" => "Дата договору",
        "eur" => "Курс євро",
        "open" => "Неоплачені рахунки",
        "id" | "mark" | "project" => "Проєкт",
        "next" => "Наступне списання",
        "key" => "Підписка",
        "like" => "Частина назви",
        "who" => "Хто",
        "price" | "amount" => "Сума",
        "ccy" => "Валюта",
        "period" => "Період",
        "cat" => "Категорія",
        "sub" => "Підкатегорія",
        "note" => "Примітка",
        "of" => "Покупка",
        "tag" => "Мітка",
        "op" => "Операція",
        _ => "Зміна",
    }
}

/// Відмова `check()` реченням для екрана.
pub(crate) fn invalid_text(refusal: &Refusal) -> String {
    let field = match refusal {
        Refusal::Invalid(field) => field.as_str(),
        _ => "",
    };
    format!("Mac не прийме поле «{}»", field_name(field))
}

#[derive(Clone, PartialEq)]
pub(crate) struct DraftRow {
    /// Номер рядка на телефоні: сталий, доки чернетка жива.
    pub uid: u32,
    /// Номер на Mac; `None` — новий рядок.
    pub id: Option<String>,
    pub task: Text,
    pub kind: String,
    pub base_kind: String,
    pub unit: Unit,
    pub base_unit: Unit,
    pub rate: Num,
    pub days: Num,
    pub ot: Num,
    pub ind: Num,
    pub note: Text,
}

impl DraftRow {
    pub fn from_row(uid: u32, r: &phone_core::Row) -> DraftRow {
        let masked = |field: &str| r.masked.iter().any(|m| m == field);
        DraftRow {
            uid,
            id: r.id.clone(),
            task: Text::from(&r.task, masked("task")),
            kind: r.kind.clone(),
            base_kind: r.kind.clone(),
            unit: r.unit,
            base_unit: r.unit,
            rate: Num::from(r.rate),
            days: Num::from(r.days),
            ot: Num::from(r.ot),
            ind: Num::from(r.ind),
            note: Text::from(r.note.as_deref().unwrap_or(""), masked("note")),
        }
    }

    pub fn line(&self) -> Line {
        Line {
            unit: self.unit,
            rate: self.rate.value,
            days: self.days.value,
            ot: self.ot.value,
            ind: self.ind.value,
        }
    }

    pub fn command(&self) -> RowDraft {
        let owned = self.id.is_some();
        let note = self.note.value(owned);
        RowDraft {
            id: self.id.clone(),
            task: self.task.value(owned),
            kind: self.kind.clone(),
            unit: self.unit,
            rate: self.rate.value,
            days: self.days.value,
            ot: match self.unit {
                Unit::Days => self.ot.value,
                Unit::Units => 0.0,
            },
            ind: self.ind.value,
            // У нового рядка порожня нотатка — це її відсутність.
            note: note.filter(|n| owned || !n.is_empty()),
        }
    }

    fn changed(&self) -> bool {
        let c = self.command();
        c.task.is_some()
            || c.note.is_some()
            || self.kind != self.base_kind
            || self.unit != self.base_unit
            || self.rate.changed()
            || self.days.changed()
            || (self.unit == Unit::Days && self.ot.changed())
            || self.ind.changed()
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct Draft {
    /// Номер проєкту на Mac, а для нового — «+» і випадкові знаки.
    pub key: String,
    pub id: Option<String>,
    /// Відбиток кошторису, з якого почали правити.
    pub mark: Option<String>,
    /// Що ще покаже знімок, старіший за щойно записане: `Some(None)` — проєкту
    /// там нема. Інакше одразу після збереження телефон бачив би «конфлікт».
    pub before: Option<Option<String>>,
    pub client: Text,
    pub name: Text,
    pub rate: Num,
    pub tax: Num,
    pub usd: Num,
    pub rows: Vec<DraftRow>,
    /// Номери рядків на Mac за порядком.
    pub base_ids: Vec<Option<String>>,
    pub next_uid: u32,
    /// Назва поля, яке не прийняв Mac; перша ж правка прибирає.
    pub mac_error: Option<String>,
}

impl Draft {
    pub fn blank(key: String, client: &str, rate: f64, tax: f64, usd: f64) -> Draft {
        Draft {
            key,
            id: None,
            mark: None,
            before: None,
            client: Text::from(client, false),
            name: Text::empty(),
            rate: Num::from(rate),
            tax: Num::from(tax),
            usd: Num::from(usd),
            rows: Vec::new(),
            base_ids: Vec::new(),
            next_uid: 1,
            mac_error: None,
        }
    }

    pub fn of_project(key: String, p: &Project) -> Draft {
        let masked = |field: &str| p.masked.iter().any(|m| m == field);
        let mut d = Draft::blank(key, "", p.rate, p.tax, p.usd);
        d.id = p.id.clone();
        d.mark = Some(p.mark.clone());
        d.client = Text::from(&p.client, masked("client"));
        d.name = Text::from(&p.name, masked("name"));
        d.fill(&p.rows);
        d.base_ids = d.rows.iter().map(|r| r.id.clone()).collect();
        d
    }

    fn fill(&mut self, rows: &[phone_core::Row]) {
        for r in rows {
            let uid = self.take_uid();
            self.rows.push(DraftRow::from_row(uid, r));
        }
    }

    pub fn copy_of(key: String, p: &Project) -> Draft {
        let mut d = Draft::of_project(key, p);
        d.id = None;
        d.mark = None;
        d.base_ids.clear();
        for row in &mut d.rows {
            row.id = None;
        }
        d
    }

    pub fn from_template(key: String, client: &str, t: &Template) -> Draft {
        let mut d = Draft::blank(key, client, t.rate, t.tax, t.usd);
        d.name = Text::from(&t.name, t.masked.iter().any(|m| m == "name"));
        d.fill(&t.rows);
        for row in &mut d.rows {
            row.id = None;
        }
        d
    }

    pub fn take_uid(&mut self) -> u32 {
        let uid = self.next_uid;
        self.next_uid = self.next_uid.saturating_add(1);
        uid
    }

    pub fn owned(&self) -> bool {
        self.id.is_some()
    }

    pub fn terms(&self) -> Terms {
        Terms {
            tax: self.tax.value,
            usd: self.usd.value,
        }
    }

    pub fn command(&self) -> ProjectDraft {
        let owned = self.owned();
        ProjectDraft {
            id: self.id.clone(),
            mark: self.mark.clone(),
            client: self.client.value(owned),
            name: self.name.value(owned),
            rate: self.rate.value,
            tax: self.tax.value,
            usd: self.usd.value,
            rows: self.rows.iter().map(DraftRow::command).collect(),
        }
    }

    /// Чи є що зберігати. Новий проєкт — завжди.
    pub fn changed(&self) -> bool {
        !self.owned()
            || self.client.value(true).is_some()
            || self.name.value(true).is_some()
            || self.rate.changed()
            || self.tax.changed()
            || self.usd.changed()
            || !self.rows.iter().map(|r| &r.id).eq(self.base_ids.iter())
            || self.rows.iter().any(DraftRow::changed)
    }

    /// Помилка, що не належить одному полю.
    pub fn general_error(&self) -> Option<String> {
        if let Some(field) = &self.mac_error {
            return Some(format!("Mac не прийняв поле «{}»", field_name(field)));
        }
        // Обидві межі рядків — з `Order::check`.
        let order = Order {
            id: [0; 16],
            change: Change::ProjectSave(self.command()),
        };
        match order.check() {
            Ok(()) => None,
            Err(Refusal::Invalid(f)) if f == "rows" => Some(if self.rows.is_empty() {
                "Спорожнити кошторис можна лише на Mac".into()
            } else {
                "Забагато рядків: не більше 100".into()
            }),
            Err(refusal) => Some(invalid_text(&refusal)),
        }
    }

    /// Чи є помилка біля якогось поля.
    pub fn has_field_errors(&self) -> bool {
        let owned = self.owned();
        text_error(&self.client, owned, TextField::Client).is_some()
            || text_error(&self.name, owned, TextField::Name).is_some()
            || [&self.rate, &self.tax, &self.usd]
                .iter()
                .any(|n| n.bad.is_some())
            || self.rows.iter().any(|r| {
                let owned = r.id.is_some();
                text_error(&r.task, owned, TextField::Task).is_some()
                    || text_error(&r.note, owned, TextField::Note).is_some()
                    || r.rate.bad.is_some()
                    || r.days.bad.is_some()
                    || (r.unit == Unit::Days && r.ot.bad.is_some())
                    || r.ind.bad.is_some()
            })
    }

    /// Mac записав `sent`, а людина тим часом правила далі: тепер це правки
    /// поверх записаного. `uids` — рядки телефона в порядку `sent`.
    pub fn applied(&mut self, sent: &ProjectDraft, uids: &[u32], id: Option<String>, mark: String) {
        self.before = Some(self.mark.clone());
        // Інакше чернетка нового проєкту загубилася б: у списку він уже під
        // своїм номером.
        if let Some(id) = id {
            self.key = id.clone();
            self.id = Some(id);
        }
        self.mark = Some(mark);
        for (field, value) in [
            (&mut self.client, &sent.client),
            (&mut self.name, &sent.name),
        ] {
            if let Some(value) = value {
                field.base = value.clone();
                field.masked = false;
            }
        }
        self.rate.base = sent.rate;
        self.tax.base = sent.tax;
        self.usd.base = sent.usd;
        for (uid, was) in uids.iter().zip(&sent.rows) {
            let Some(row) = self.rows.iter_mut().find(|r| r.uid == *uid) else {
                continue;
            };
            // Нові рядки лишаються новими: команда замінює рядки всі разом.
            if row.id.is_none() {
                continue;
            }
            if let Some(task) = &was.task {
                row.task.base = task.clone();
            }
            if let Some(note) = &was.note {
                row.note.base = note.clone();
            }
            row.base_kind = was.kind.clone();
            row.base_unit = was.unit;
            row.rate.base = was.rate;
            row.days.base = was.days;
            row.ot.base = was.ot;
            row.ind.base = was.ind;
        }
        self.base_ids = sent.rows.iter().map(|r| r.id.clone()).collect();
    }

    /// «Лишити мою»: те саме, що набрано, поверх нового кошторису з Mac (або як
    /// новий проєкт, коли там його вже нема).
    pub fn rebase(&mut self, mac: Option<&Project>) {
        let base = mac.map(|p| Draft::of_project(self.key.clone(), p));
        let owned = base.is_some();
        self.id = base.as_ref().and_then(|b| b.id.clone());
        self.mark = base.as_ref().and_then(|b| b.mark.clone());
        self.before = None;
        self.mac_error = None;
        if let Some(b) = &base {
            over_text(&mut self.client, &b.client, owned);
            over_text(&mut self.name, &b.name, owned);
            self.rate.base = b.rate.value;
            self.tax.base = b.tax.value;
            self.usd.base = b.usd.value;
        }
        for row in &mut self.rows {
            let theirs = base
                .as_ref()
                .and_then(|b| b.rows.iter().find(|r| row.id.is_some() && r.id == row.id));
            match theirs {
                Some(t) => {
                    over_text(&mut row.task, &t.task, true);
                    over_text(&mut row.note, &t.note, true);
                    row.base_kind = t.base_kind.clone();
                    row.base_unit = t.base_unit;
                    row.rate.base = t.rate.value;
                    row.days.base = t.days.value;
                    row.ot.base = t.ot.value;
                    row.ind.base = t.ind.value;
                }
                // Рядка на Mac нема: тепер він новий. Замасковане в ньому — це
                // зірочки, тож `retype` попросить набрати заново.
                None => row.id = None,
            }
        }
        self.base_ids = base.map(|b| b.base_ids).unwrap_or_default();
    }
}

/// Нова основа під набраним текстом. Замасковане на будь-якому боці людина не
/// правила — беремо те, що на Mac.
fn over_text(mine: &mut Text, theirs: &Text, owned: bool) {
    if owned && (mine.masked || theirs.masked) {
        *mine = theirs.clone();
    } else {
        mine.base = theirs.base.clone();
        mine.masked = false;
    }
}
