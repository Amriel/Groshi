//! Вкладка «Кошториси»: чотири підсумки як `pjTotals` на Mac і проєкти за
//! клієнтом. Суми проєктів порахував Mac; тут їх лише складають.

use std::sync::Arc;

use phone_core::{Project, Status};

use super::Ledger;
use crate::draft::outbox::{Slot, ENABLE};
use crate::draft::view::{days_text, dollars, draft_sums, hryvnia, ProjectState};
use crate::draft::{project_key, Drafts};
use crate::money::{phrase, Phrase, Sum};
use crate::when::plural;

#[derive(uniffi::Enum, Debug, Clone, Copy, PartialEq)]
pub enum ProjectFilter {
    All,
    Active,
    Done,
    Paid,
}

#[derive(uniffi::Record)]
pub struct TotalCard {
    pub title: String,
    pub sum: Sum,
    pub sub: Phrase,
}

#[derive(uniffi::Record)]
pub struct ProjectRow {
    /// Ключ для `Drafts`.
    pub key: String,
    pub client: String,
    pub name: String,
    pub state: ProjectState,
    pub state_label: String,
    /// Із податком.
    pub usd: Sum,
    pub uah: Option<Sum>,
    pub days: String,
    /// «не збережено на Mac».
    pub unsaved: bool,
    /// Чому його не можна правити з телефона.
    pub note: Option<String>,
}

#[derive(uniffi::Record)]
pub struct ClientGroup {
    pub client: String,
    pub rows: Vec<ProjectRow>,
}

#[derive(uniffi::Record)]
pub struct TemplateRow {
    /// Для `Drafts.new_from_template`.
    pub index: u32,
    pub name: String,
    /// «3 рядки».
    pub rows: String,
}

#[derive(uniffi::Record)]
pub struct Projects {
    pub totals: Vec<TotalCard>,
    pub groups: Vec<ClientGroup>,
    pub templates: Vec<TemplateRow>,
    /// Назви клієнтів для вибору в новому кошторисі.
    pub clients: Vec<String>,
    pub can_change: bool,
    /// Де ввімкнути дозвіл; `None` — він є.
    pub locked_note: Option<String>,
    pub empty_note: Option<String>,
}

#[derive(uniffi::Record)]
pub struct InvoiceState {
    pub paid: bool,
    /// Mac може скласти файл цього рахунку.
    pub has_file: bool,
    /// Чи можна позначити оплату з телефона.
    pub can_mark: bool,
}

const UNSAVED_NEW: &str = "Без клієнта";

fn projects_word(n: usize) -> String {
    let n = u64::try_from(n).unwrap_or(u64::MAX);
    let word = plural(n, "проєкт", "проєкти", "проєктів");
    format!("{n} {word}")
}

fn card(title: &str, list: &[&Project], tail: Option<String>) -> TotalCard {
    let usd: f64 = list.iter().map(|p| p.taxed).sum();
    let uah = hryvnia(list.iter().map(|p| p.uah).sum());
    let count = projects_word(list.len());
    TotalCard {
        title: title.into(),
        sum: dollars(usd),
        sub: phrase(|p| match &tail {
            Some(tail) => format!("{} · {tail}", p(&uah)),
            None => format!("{count} · {}", p(&uah)),
        }),
    }
}

fn totals(projects: &[Project]) -> Vec<TotalCard> {
    let by = |s: Status| -> Vec<&Project> { projects.iter().filter(|p| p.status == s).collect() };
    let wait = by(Status::Done);
    let names: Vec<&str> = wait.iter().take(2).map(|p| p.name.as_str()).collect();
    let mut waiting = card("Чекає оплати", &wait, Some(names.join(", ")));
    if wait.is_empty() {
        waiting.sub = phrase(|_| "усе оплачено".into());
    }
    let all: Vec<&Project> = projects.iter().collect();
    let mut total = card("Усього", &all, None);
    let uah = hryvnia(projects.iter().map(|p| p.uah).sum());
    total.sub = phrase(|p| p(&uah).to_string());
    vec![
        card("У роботі", &by(Status::Active), None),
        waiting,
        card("Оплачено", &by(Status::Paid), None),
        total,
    ]
}

fn matches(filter: ProjectFilter, s: Status) -> bool {
    match filter {
        ProjectFilter::All => true,
        ProjectFilter::Active => s == Status::Active,
        ProjectFilter::Done => s == Status::Done,
        ProjectFilter::Paid => s == Status::Paid,
    }
}

/// Дописує в групу клієнта; порядок груп — за першою появою, як на Mac.
fn put(groups: &mut Vec<(Option<u32>, ClientGroup)>, at: Option<u32>, row: ProjectRow) {
    let name = row.client.clone();
    // Дві замасковані назви однакові на вигляд, а клієнти різні.
    let found = groups
        .iter_mut()
        .find(|(a, g)| g.client == name && (at.is_none() || *a == at || a.is_none()));
    match found {
        Some((_, g)) => g.rows.push(row),
        None => groups.push((
            at,
            ClientGroup {
                client: name,
                rows: vec![row],
            },
        )),
    }
}

#[uniffi::export]
impl Ledger {
    /// `drafts` — щоб позначити незбережене й показати нові проєкти.
    pub fn projects(&self, filter: ProjectFilter, drafts: Option<Arc<Drafts>>) -> Projects {
        let snap = &self.snap;
        let state = drafts.as_ref().map(|d| d.state());
        let mut groups = Vec::new();
        for p in snap.projects.iter().filter(|p| matches(filter, p.status)) {
            let key = project_key(p);
            let unsaved = state.as_ref().is_some_and(|s| {
                s.draft(&key).is_some_and(|d| d.changed())
                    || s.pending_at(&Slot::Save(key.clone())).is_some()
            });
            let status = ProjectState::of(p.status);
            let row = ProjectRow {
                key,
                client: p.client.clone(),
                name: p.name.clone(),
                state: status,
                state_label: status.label().into(),
                usd: dollars(p.taxed),
                uah: (p.usd > 0.0).then(|| hryvnia(p.uah)),
                days: days_text(p.days),
                unsaved,
                note: p
                    .id
                    .is_none()
                    .then(|| "Правте на Mac: телефон не зберіг би його без втрат".into()),
            };
            put(&mut groups, p.client_at, row);
        }
        // Нові проєкти, яких на Mac ще нема: завжди «в роботі».
        if matches(filter, Status::Active) {
            for d in state.iter().flat_map(|s| &s.drafts) {
                let shown = d
                    .id
                    .as_deref()
                    .is_some_and(|id| snap.projects.iter().any(|p| p.id.as_deref() == Some(id)));
                // Чернетка проєкту, який Mac прибрав, теж не має загубитися.
                if shown {
                    continue;
                }
                let client = crate::draft::model::trimmed(&d.client.text);
                let sums = draft_sums(d);
                let name = crate::draft::model::trimmed(&d.name.text);
                let row = ProjectRow {
                    key: d.key.clone(),
                    client: if client.is_empty() {
                        UNSAVED_NEW.into()
                    } else {
                        client.into()
                    },
                    name: if name.is_empty() {
                        "Новий проєкт".into()
                    } else {
                        name.into()
                    },
                    state: ProjectState::Active,
                    state_label: ProjectState::Active.label().into(),
                    usd: dollars(sums.taxed),
                    uah: (d.usd.value > 0.0).then(|| hryvnia(sums.uah)),
                    days: days_text(sums.days),
                    unsaved: true,
                    note: None,
                };
                put(&mut groups, None, row);
            }
        }
        let mut clients: Vec<String> = snap.clients.iter().map(|c| c.key.clone()).collect();
        for p in &snap.projects {
            if !clients.contains(&p.client) {
                clients.push(p.client.clone());
            }
        }
        let groups: Vec<ClientGroup> = groups.into_iter().map(|(_, g)| g).collect();
        Projects {
            totals: totals(&snap.projects),
            empty_note: groups.is_empty().then(|| "Проєктів немає".into()),
            groups,
            templates: (0u32..)
                .zip(&snap.templates)
                .map(|(index, t)| {
                    let n = u64::try_from(t.rows.len()).unwrap_or(u64::MAX);
                    TemplateRow {
                        index,
                        name: t.name.clone(),
                        rows: format!("{n} {}", plural(n, "рядок", "рядки", "рядків")),
                    }
                })
                .collect(),
            clients,
            can_change: snap.can_change,
            locked_note: (!snap.can_change).then(|| ENABLE.into()),
        }
    }

    /// Що можна зробити з рахунком із вкладки «Рахунки».
    pub fn invoice_state(&self, no: String) -> Option<InvoiceState> {
        let inv = self.snap.invoices.iter().find(|i| i.no == no)?;
        let plain_no = !inv.masked.iter().any(|m| m == "no");
        Some(InvoiceState {
            paid: inv.paid.is_some(),
            has_file: inv.doc && plain_no,
            can_mark: self.snap.can_change && plain_no,
        })
    }
}
