//! Готовий екран кошторису: поля тим текстом, який набрано, помилки біля них і
//! суми. Swift нічого з цього не рахує.

use phone_core::{Project, Snapshot, Status, Unit, WorkType};

use super::model::{text_error, Draft, DraftRow, Num, Text, TextField};
use super::outbox::ENABLE;
use crate::estimate::{self, Sums};
use crate::money::{phrase, sum, Cents, Phrase, Sum, Tone, NBSP};
use crate::number;
use crate::when::{days_word, Date};

#[derive(uniffi::Enum, Debug, Clone, Copy, PartialEq)]
pub enum ProjectState {
    Active,
    Done,
    Paid,
}

impl ProjectState {
    pub(crate) fn of(s: Status) -> ProjectState {
        match s {
            Status::Active => ProjectState::Active,
            Status::Done => ProjectState::Done,
            Status::Paid => ProjectState::Paid,
        }
    }

    pub(crate) fn wire(self) -> Status {
        match self {
            ProjectState::Active => Status::Active,
            ProjectState::Done => Status::Done,
            ProjectState::Paid => Status::Paid,
        }
    }

    /// Назви станів — як на Mac.
    pub(crate) fn label(self) -> &'static str {
        match self {
            ProjectState::Active => "В роботі",
            ProjectState::Done => "Чекає оплати",
            ProjectState::Paid => "Оплачено",
        }
    }
}

#[derive(uniffi::Record)]
pub struct FieldView {
    pub text: String,
    /// Показати, але не давати правити.
    pub locked: bool,
    pub error: Option<String>,
}

#[derive(uniffi::Record)]
pub struct WorkTypeView {
    pub key: String,
    pub name: String,
    /// Колір серії, 1–8.
    pub slot: u8,
}

#[derive(uniffi::Record)]
pub struct EstimateSums {
    pub net: Sum,
    pub taxed: Sum,
    /// `None` — курсу в кошторисі нема.
    pub uah: Option<Sum>,
    pub days: String,
}

#[derive(uniffi::Record)]
pub struct EstimateRow {
    pub row: u32,
    pub task: FieldView,
    pub kind: WorkTypeView,
    /// Поштучна робота: овертайму немає.
    pub units: bool,
    pub rate: FieldView,
    pub days: FieldView,
    pub ot: FieldView,
    pub ind: FieldView,
    pub note: FieldView,
    /// «4 дні × 300 $».
    pub summary: Phrase,
    pub sums: EstimateSums,
}

#[derive(uniffi::Record)]
pub struct Conflict {
    pub message: String,
    pub mine: EstimateSums,
    /// `None` — на Mac проєкту вже нема.
    pub mac: Option<EstimateSums>,
    /// Чи можна «Лишити мою».
    pub can_keep: bool,
}

#[derive(uniffi::Record)]
pub struct EstimateView {
    pub key: String,
    pub client: FieldView,
    pub name: FieldView,
    pub rate: FieldView,
    pub tax: FieldView,
    pub usd: FieldView,
    pub rows: Vec<EstimateRow>,
    pub totals: EstimateSums,
    /// Те, що зараз на Mac; `None` — проєкту там ще нема.
    pub mac: Option<EstimateSums>,
    pub state: ProjectState,
    pub state_label: String,
    /// «оплачено 3 грудня».
    pub paid_note: Option<String>,
    /// Проєкту на Mac ще нема.
    pub is_new: bool,
    pub editable: bool,
    /// Чому не можна правити.
    pub locked_note: Option<String>,
    /// Є що зберігати.
    pub changed: bool,
    pub can_save: bool,
    pub can_add_row: bool,
    /// Помилка, що не належить одному полю.
    pub error: Option<String>,
    pub conflict: Option<Conflict>,
    /// Попереднє збереження невідомо чи дійшло: «Зберегти» спершу повторить його.
    pub unknown: bool,
    pub work_types: Vec<WorkTypeView>,
}

const READ_ONLY: &str = "Цей кошторис телефон не зберіг би без втрат: правте на Mac";
/// Стільки приймає `Order::check`.
pub(crate) const MAX_ROWS: usize = 100;

pub(crate) fn dollars(v: f64) -> Sum {
    sum(v, "USD", Cents::Present, false, Tone::Plain)
}

pub(crate) fn hryvnia(v: f64) -> Sum {
    sum(v, "UAH", Cents::Present, false, Tone::Plain)
}

/// «3 дні», «3,5 дня».
pub(crate) fn days_text(v: f64) -> String {
    let v = (v * 100.0).round() / 100.0;
    if v.fract() == 0.0 {
        let n = days_word(v.abs() as i64);
        if v < 0.0 {
            format!("\u{2212}{n}")
        } else {
            n
        }
    } else {
        format!("{}{NBSP}дня", number::show(v))
    }
}

fn sums_view(s: &Sums, has_rate: bool) -> EstimateSums {
    EstimateSums {
        net: dollars(s.net),
        taxed: dollars(s.taxed),
        uah: has_rate.then(|| hryvnia(s.uah)),
        days: days_text(s.days),
    }
}

pub(crate) fn draft_sums(d: &Draft) -> Sums {
    let lines: Vec<_> = d.rows.iter().map(DraftRow::line).collect();
    estimate::total(&d.terms(), &lines)
}

fn mac_sums(p: &Project) -> EstimateSums {
    sums_view(
        &Sums {
            net: p.net,
            taxed: p.taxed,
            uah: p.uah,
            days: p.days,
        },
        p.usd > 0.0,
    )
}

pub(crate) fn work_type(types: &[WorkType], key: &str) -> WorkTypeView {
    types.iter().find(|t| t.key == key).map_or_else(
        || WorkTypeView {
            key: key.into(),
            name: key.into(),
            slot: 2,
        },
        |t| WorkTypeView {
            key: t.key.clone(),
            name: t.name.clone(),
            slot: t.slot,
        },
    )
}

fn text_view(t: &Text, owned: bool, editable: bool, field: TextField) -> FieldView {
    let locked = !editable || (owned && t.masked);
    FieldView {
        text: t.text.clone(),
        locked,
        error: text_error(t, owned, field)
            .filter(|_| editable)
            .map(Into::into),
    }
}

fn num_view(n: &Num, editable: bool) -> FieldView {
    FieldView {
        text: n.text.clone(),
        locked: !editable,
        error: n.bad.filter(|_| editable).map(|b| b.text().into()),
    }
}

fn summary(r: &DraftRow) -> Phrase {
    let units = r.unit == Unit::Units;
    let quantity = if units {
        format!("{}{NBSP}од", number::show(r.days.value))
    } else {
        days_text(r.days.value)
    };
    let rate = dollars(r.rate.value);
    let extra = (r.ind.value != 0.0).then(|| dollars(r.ind.value));
    let ot = (!units && r.ot.value != 0.0).then(|| number::show(r.ot.value));
    phrase(|p| {
        let mut out = format!("{quantity} × {}", p(&rate));
        if let Some(ot) = &ot {
            out.push_str(&format!(" + {ot}{NBSP}ОТ"));
        }
        if let Some(extra) = &extra {
            out.push_str(&format!(", окремо {}", p(extra)));
        }
        out
    })
}

fn row_view(d: &Draft, r: &DraftRow, types: &[WorkType], editable: bool) -> EstimateRow {
    let owned = r.id.is_some();
    let units = r.unit == Unit::Units;
    let mut ot = num_view(&r.ot, editable);
    if units {
        ot.locked = true;
        ot.error = None;
    }
    EstimateRow {
        row: r.uid,
        task: text_view(&r.task, owned, editable, TextField::Task),
        kind: work_type(types, &r.kind),
        units,
        rate: num_view(&r.rate, editable),
        days: num_view(&r.days, editable),
        ot,
        ind: num_view(&r.ind, editable),
        note: text_view(&r.note, owned, editable, TextField::Note),
        summary: summary(r),
        sums: sums_view(&estimate::line(&d.terms(), &r.line()), d.usd.value > 0.0),
    }
}

/// Проєкт знімка, з якого виросла чернетка.
pub(crate) fn mac_project<'a>(snap: &'a Snapshot, d: &Draft) -> Option<&'a Project> {
    let id = d.id.as_deref()?;
    snap.projects.iter().find(|p| p.id.as_deref() == Some(id))
}

/// Чи розійшлася чернетка з тим, що зараз на Mac.
pub(crate) fn conflicts(snap: &Snapshot, d: &Draft) -> bool {
    let shown = mac_project(snap, d).map(|p| p.mark.clone());
    match &d.mark {
        None => false,
        // Старий знімок, знятий до нашого ж запису, — не чужа правка.
        mark => shown.as_ref() != mark.as_ref() && d.before.as_ref() != Some(&shown),
    }
}

/// Чи лишився `keep_mine` куди писати: проєкт без номера правлять на Mac.
fn keepable(mac: Option<&Project>) -> bool {
    mac.is_none_or(|p| p.id.is_some())
}

pub(crate) struct Shown<'a> {
    pub snap: &'a Snapshot,
    pub draft: &'a Draft,
    /// Проєкт, коли це просто перегляд.
    pub project: Option<&'a Project>,
    pub unknown: bool,
}

pub(crate) fn build(v: Shown<'_>, now: i64) -> EstimateView {
    let Shown {
        snap,
        draft: d,
        project,
        unknown,
    } = v;
    let mac = project.or_else(|| mac_project(snap, d));
    let read_only = mac.is_some_and(|p| p.id.is_none());
    let locked_note = if !snap.can_change {
        Some(format!("Зміни з телефона вимкнені. {ENABLE}"))
    } else {
        read_only.then(|| READ_ONLY.to_string())
    };
    let editable = locked_note.is_none();
    // Перегляд проєкту без номера: чернетки з нього не буде.
    let changed = !read_only && d.changed();
    let conflict = (!read_only && d.changed() && conflicts(snap, d)).then(|| Conflict {
        message: if mac.is_some() {
            "На Mac цей кошторис уже змінили".into()
        } else {
            "На Mac цього проєкту вже немає або його тепер правлять лише там".into()
        },
        mine: sums_view(&draft_sums(d), d.usd.value > 0.0),
        mac: mac.map(mac_sums),
        can_keep: keepable(mac),
    });
    let error = d.general_error().filter(|_| editable);
    let status = ProjectState::of(mac.map_or(Status::Active, |p| p.status));
    let today = Date::at(now, snap.utc_min);
    let paid_note = mac
        .and_then(|p| p.paid.as_deref())
        .and_then(Date::parse)
        .map(|date| format!("оплачено {}", date.day_month(today)));
    let owned = d.owned() || !editable;
    EstimateView {
        key: d.key.clone(),
        client: text_view(&d.client, owned, editable, TextField::Client),
        name: text_view(&d.name, owned, editable, TextField::Name),
        rate: num_view(&d.rate, editable),
        tax: num_view(&d.tax, editable),
        usd: num_view(&d.usd, editable),
        rows: d
            .rows
            .iter()
            .map(|r| row_view(d, r, &snap.work_types, editable))
            .collect(),
        totals: sums_view(&draft_sums(d), d.usd.value > 0.0),
        mac: mac.map(mac_sums),
        state: status,
        state_label: status.label().into(),
        paid_note,
        is_new: d.mark.is_none(),
        editable,
        locked_note,
        changed,
        can_save: editable
            && changed
            && error.is_none()
            && !d.has_field_errors()
            && conflict.is_none(),
        can_add_row: editable && d.rows.len() < MAX_ROWS,
        error,
        conflict,
        unknown,
        work_types: snap
            .work_types
            .iter()
            .map(|t| work_type(&snap.work_types, &t.key))
            .collect(),
    }
}
