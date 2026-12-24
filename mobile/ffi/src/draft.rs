//! Чернетки кошторисів і черга команд на телефоні. Апка замикається за секунди,
//! а прорахунок триває хвилини, тож незбережене лежить у шифрованому файлі.
//!
//! Swift не бачить вмісту: кожна зміна повертає готовий екран, а байти файла —
//! `sealed()`.

pub(crate) mod ask;
pub(crate) mod entry;
mod file;
pub(crate) mod model;
pub(crate) mod outbox;
pub(crate) mod pick;
mod quick;
pub(crate) mod view;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use phone_core::{
    Change, PaidChange, Project, Restore, Secret, Snapshot, Status, StatusChange, SwitchOff,
};

use crate::invoice::SavedForm;
use crate::ledger::edit::{debt_by, lookup};
use crate::ledger::Ledger;
use crate::money::Phrase;
use crate::when::Date;
use model::{Draft, DraftRow, NumField, Text};
use outbox::{Last, Pending, Request, Slot};
use view::{EstimateView, ProjectState, MAX_ROWS};

/// Відмови чернеток. Тексти без назв, сум і номерів.
#[derive(Debug, PartialEq, uniffi::Error)]
pub enum DraftError {
    /// Файл пошкоджений або чужий. Мовчки вважати його порожнім не можна: там
    /// могла бути команда, яку ще не підтверджено.
    BadFile,
    Refused {
        why: String,
    },
}

impl std::fmt::Display for DraftError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for DraftError {}

pub(crate) fn refused(why: &str) -> DraftError {
    DraftError::Refused { why: why.into() }
}

fn gone() -> DraftError {
    refused("Такого проєкту вже немає")
}

pub(crate) fn no_rights() -> DraftError {
    refused(&format!("Зміни з телефона вимкнені. {}", outbox::ENABLE))
}

#[derive(Default, Clone)]
pub(crate) struct State {
    pub drafts: Vec<Draft>,
    pub pending: Vec<Pending>,
    /// Остання застосована зміна — для «Скасувати».
    pub last: Option<Last>,
    /// Набране у формах рахунку: апка замикається, щойно з неї вийшли.
    pub forms: Vec<SavedForm>,
    /// Набране «Порадникові», окремо для кожної розмови; новіше в кінці.
    pub typed: Vec<ask::Typed>,
    /// Поставлене питання, чия доля ще не відома.
    pub asked: Option<ask::Waiting>,
    /// Вибрані на телефоні модель і effort, по одному запису на спосіб.
    pub picks: Vec<pick::Picked>,
    /// Набране у формах підписок, операцій, боргів і готівки; новіше в кінці.
    pub entries: Vec<entry::Entry>,
    /// Ключ файла; `None` лише в порожнього стану до `Drafts::open`.
    pub key: Option<Secret>,
}

impl State {
    /// Байти файла чернеток; порожньо — чернеток немає.
    pub(crate) fn seal_bytes(&self) -> Option<Vec<u8>> {
        match file::encode(self) {
            None => Some(Vec::new()),
            Some(plain) => phone_core::seal_drafts(self.key.as_ref()?, &plain).ok(),
        }
    }

    pub(crate) fn draft(&self, key: &str) -> Option<&Draft> {
        self.drafts.iter().find(|d| d.key == key)
    }

    pub(crate) fn pending_at(&self, slot: &Slot) -> Option<&Pending> {
        self.pending.iter().find(|p| p.slot == *slot)
    }

    /// Чернетка без правок, під якою Mac змінив кошторис: тримати в ній нічого.
    fn outdated(snap: &Snapshot, d: &Draft) -> bool {
        !d.changed() && view::conflicts(snap, d)
    }

    /// Набране у формі цього проєкту.
    pub(crate) fn form(&self, project: &str) -> SavedForm {
        self.forms
            .iter()
            .find(|f| f.project == project)
            .cloned()
            .unwrap_or_else(|| SavedForm::new(project))
    }

    /// Форму без жодної правки не тримаємо.
    pub(crate) fn edit_form(&mut self, project: &str, edit: impl FnOnce(&mut SavedForm)) {
        let mut form = self.form(project);
        edit(&mut form);
        self.forms.retain(|f| f.project != project);
        if form != SavedForm::new(project) {
            self.forms.push(form);
        }
    }

    /// Є команда, про долю якої ще не відомо.
    pub(crate) fn doubts(&self) -> bool {
        self.pending.iter().any(|p| p.doubt)
    }

    /// Назва того, чого стосується зміна: проєкту (з чернетки, а без неї зі
    /// знімка), підписки, операції чи боржника.
    fn name_of<'a>(&'a self, snap: &'a Snapshot, place: UndoPlace, key: &str) -> Option<&'a str> {
        match place {
            UndoPlace::Estimates => self
                .draft(key)
                .map(|d| d.name.text.as_str())
                .or_else(|| project(snap, key).map(|p| p.name.as_str())),
            UndoPlace::Subscriptions => subscription(snap, key).or_else(|| {
                let found = snap.finds.iter().find(|r| r.key == key);
                found.map(|r| r.name.as_str())
            }),
            UndoPlace::Operations => lookup(snap, key).map(|(_, op)| op.title.as_str()),
            UndoPlace::Debts => debt_by(snap, key).map(|(d, _)| d.who.as_str()),
        }
    }

    pub(crate) fn row(&self, snap: &Snapshot, p: &Pending) -> PendingRow {
        let name = self.name_of(snap, outbox::place(&p.change), p.slot.target());
        let mut title = p.title(name.unwrap_or_default());
        if let (Change::Undo { of }, Some(last)) = (&p.change, &self.last) {
            if last.is(of) {
                let what = last.title(self.name_of(snap, last.place, &last.project));
                title = format!("{title} · {what}");
            }
        }
        PendingRow {
            handle: p.slot.handle(),
            title,
            detail: p.detail(),
        }
    }

    pub(crate) fn unknown(&self, slot: &Slot) -> bool {
        self.pending_at(slot).is_some_and(|p| p.doubt)
    }
}

#[derive(uniffi::Object)]
pub struct Drafts {
    state: Mutex<State>,
}

// Вручну: всередині кошториси й ключ.
impl std::fmt::Debug for Drafts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Drafts(…)")
    }
}

#[derive(uniffi::Enum, Clone, Copy)]
pub enum EstimateField {
    Client,
    Name,
    Rate,
    Tax,
    Usd,
}

#[derive(uniffi::Enum, Clone, Copy)]
pub enum RowField {
    Task,
    Rate,
    Days,
    Ot,
    Ind,
    Note,
}

/// Готова команда. `sealed` записати на диск першими, тоді `Phone.send`.
#[derive(uniffi::Record)]
pub struct Outgoing {
    pub sealed: Vec<u8>,
    pub request: Arc<Request>,
    /// Замість нового спершу повторюється попередня команда, доля якої
    /// невідома; `note` це пояснює.
    pub repeats_earlier: bool,
    pub note: Option<String>,
}

/// До якого розділу належить зміна.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UndoPlace {
    Estimates,
    Subscriptions,
    Operations,
    Debts,
}

/// Що саме скасує «Скасувати останню зміну».
#[derive(uniffi::Record)]
pub struct UndoView {
    pub title: String,
    /// Що станеться на Mac.
    pub text: String,
    /// Де кнопка потрібна ще й на самому екрані.
    pub place: UndoPlace,
    /// Чому зараз не можна.
    pub blocked: Option<String>,
}

#[derive(uniffi::Record)]
pub struct PendingRow {
    /// Для `retry` і `forget`.
    pub handle: String,
    pub title: String,
    /// Сума й дата рахунку: повтор може виставити його саме зараз.
    pub detail: Option<Phrase>,
}

/// Назва своєї чи вимкненої підписки за відбитком.
fn subscription<'a>(snap: &'a Snapshot, key: &str) -> Option<&'a str> {
    let off = snap.subs_off.iter().flatten();
    let mut all = snap.subs.iter().chain(off);
    all.find(|r| r.key == key).map(|r| r.name.as_str())
}

/// Проєкт знімка за ключем: номер, а для тих, що лише для читання, — `#відбиток`.
pub(crate) fn project<'a>(snap: &'a Snapshot, key: &str) -> Option<&'a Project> {
    snap.projects.iter().find(|p| match key.strip_prefix('#') {
        Some(mark) => p.id.is_none() && p.mark == mark,
        None => p.id.as_deref() == Some(key),
    })
}

pub(crate) fn project_key(p: &Project) -> String {
    p.id.clone().unwrap_or_else(|| format!("#{}", p.mark))
}

fn new_key() -> Result<String, DraftError> {
    let id = phone_core::random_id().map_err(|_| refused("Немає системної випадковості"))?;
    Ok(format!(
        "+{}",
        id.iter().map(|b| format!("{b:02x}")).collect::<String>()
    ))
}

fn usd_now(snap: &Snapshot) -> f64 {
    snap.rates
        .iter()
        .find(|r| r.ccy == "USD" && crate::money::usable(r.k))
        .map_or(0.0, |r| r.k)
}

/// Назву клієнта, яку підставив екран зі знімка, могла сховати маска.
fn masked_client(snap: &Snapshot, name: &str) -> bool {
    let has = |masked: &[String], field: &str| masked.iter().any(|m| m == field);
    snap.projects
        .iter()
        .any(|p| p.client == name && has(&p.masked, "client"))
        || snap
            .clients
            .iter()
            .any(|c| c.key == name && has(&c.masked, "key"))
}

fn view_of(state: &State, snap: &Snapshot, key: &str, now: i64) -> Option<EstimateView> {
    let unknown = state.unknown(&Slot::Save(key.to_string()));
    if let Some(draft) = state.draft(key).filter(|d| !State::outdated(snap, d)) {
        return Some(view::build(
            view::Shown {
                snap,
                draft,
                project: None,
                unknown,
            },
            now,
        ));
    }
    let p = project(snap, key)?;
    let draft = Draft::of_project(key.to_string(), p);
    Some(view::build(
        view::Shown {
            snap,
            draft: &draft,
            project: Some(p),
            unknown,
        },
        now,
    ))
}

impl Drafts {
    pub(crate) fn with_key(key: Secret, file: &[u8]) -> Result<Drafts, DraftError> {
        let mut state = if file.is_empty() {
            State::default()
        } else {
            let plain = zeroize::Zeroizing::new(
                phone_core::open_drafts(&key, file).map_err(|_| DraftError::BadFile)?,
            );
            file::decode(&plain).ok_or(DraftError::BadFile)?
        };
        state.key = Some(key);
        Ok(Drafts {
            state: Mutex::new(state),
        })
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Нова чернетка й одразу її екран.
    fn add(&self, ledger: &Ledger, now: i64, draft: Draft) -> Result<EstimateView, DraftError> {
        if !ledger.snap.can_change {
            return Err(no_rights());
        }
        let key = draft.key.clone();
        let mut state = self.state();
        state.drafts.push(draft);
        view_of(&state, &ledger.snap, &key, now).ok_or_else(gone)
    }

    /// Правка чернетки; наявний проєкт без чернетки спершу отримує її.
    fn change(
        &self,
        ledger: &Ledger,
        key: &str,
        now: i64,
        edit: impl FnOnce(&mut Draft) -> Result<(), DraftError>,
    ) -> Result<EstimateView, DraftError> {
        let snap = &ledger.snap;
        if !snap.can_change {
            return Err(no_rights());
        }
        let mut state = self.state();
        state
            .drafts
            .retain(|d| d.key != key || !State::outdated(snap, d));
        if state.draft(key).is_none() {
            let p = project(snap, key).ok_or_else(gone)?;
            if p.id.is_none() {
                return Err(refused("Цей кошторис правлять на Mac"));
            }
            state.drafts.push(Draft::of_project(key.to_string(), p));
        }
        if let Some(draft) = state.drafts.iter_mut().find(|d| d.key == key) {
            edit(draft)?;
            draft.mac_error = None;
        }
        view_of(&state, snap, key, now).ok_or_else(gone)
    }

    fn change_row(
        &self,
        ledger: &Ledger,
        key: &str,
        row: u32,
        now: i64,
        edit: impl FnOnce(&mut DraftRow),
    ) -> Result<EstimateView, DraftError> {
        self.change(ledger, key, now, |d| {
            let r = d
                .rows
                .iter_mut()
                .find(|r| r.uid == row)
                .ok_or_else(|| refused("Такого рядка вже немає"))?;
            edit(r);
            Ok(())
        })
    }

    /// Кладе команду в скриньку й віддає її разом із байтами файла. Не вдалося
    /// зашифрувати — нічого не змінюється.
    pub(crate) fn outgoing(
        &self,
        slot: Slot,
        change: Change,
        shown: Option<[f64; 3]>,
        uids: Vec<u32>,
    ) -> Result<Outgoing, DraftError> {
        self.outgoing_from(slot, change, shown, uids, None, None)
    }

    /// `form` — форма, з якої ця команда: після «Готово» її набране зникне. `name` — назва
    /// того, що команда прибирає.
    fn outgoing_from(
        &self,
        slot: Slot,
        change: Change,
        shown: Option<[f64; 3]>,
        uids: Vec<u32>,
        form: Option<(u8, String)>,
        name: Option<String>,
    ) -> Result<Outgoing, DraftError> {
        let mut state = self.state();
        let mut next = state.clone();
        let (request, repeats) = next
            .stage(slot, change, shown, uids)
            .ok_or_else(|| refused("Немає системної випадковості"))?;
        // Повторюється давніша команда: набране зараз у ній не їде.
        if let Some((form, target)) = form.filter(|_| !repeats) {
            next.sending(form, &target, request.order.id);
        }
        let staged = next.pending.iter_mut().find(|p| p.id == request.order.id);
        if let (Some(p), Some(name)) = (staged, name) {
            p.name = Some(name);
        }
        let sealed = next
            .seal_bytes()
            .ok_or_else(|| refused("Не вдалося зашифрувати чернетки"))?;
        *state = next;
        Ok(Outgoing {
            sealed,
            request: Arc::new(request),
            repeats_earlier: repeats,
            note: repeats.then(|| {
                "Спершу з’ясуємо, чи дійшла попередня зміна: після цього відправте ще раз".into()
            }),
        })
    }
}

#[uniffi::export]
impl Drafts {
    /// Байти для файла після будь-якої зміни; порожньо — файл не потрібен.
    pub fn sealed(&self) -> Result<Vec<u8>, DraftError> {
        self.state()
            .seal_bytes()
            .ok_or_else(|| refused("Не вдалося зашифрувати чернетки"))
    }

    /// Екран кошторису: чернетка, а без неї — те, що на Mac. `None` — нема ні
    /// того, ні того.
    pub fn estimate(&self, ledger: Arc<Ledger>, key: String, now: i64) -> Option<EstimateView> {
        view_of(&self.state(), &ledger.snap, &key, now)
    }

    /// Чи є на телефоні правки цього кошторису. Екранові після збереження:
    /// знімок ще старий, і сам він цього не скаже.
    pub fn has_changes(&self, key: String) -> bool {
        self.state().draft(&key).is_some_and(Draft::changed)
    }

    /// Почати правити наявний.
    pub fn edit(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        now: i64,
    ) -> Result<EstimateView, DraftError> {
        self.change(&ledger, &key, now, |_| Ok(()))
    }

    /// Порожній кошторис: ставка, податок і курс — з останнього проєкту цього
    /// клієнта, далі з останнього взагалі.
    pub fn new_estimate(
        &self,
        ledger: Arc<Ledger>,
        client: String,
        now: i64,
    ) -> Result<EstimateView, DraftError> {
        let snap = &ledger.snap;
        let name = model::trimmed(&client);
        // Найновіші — у кінці списку.
        let base = snap
            .projects
            .iter()
            .rev()
            .find(|p| !name.is_empty() && p.client == name)
            .or_else(|| snap.projects.last());
        let or = |v: f64, other: f64| if v > 0.0 { v } else { other };
        let (rate, tax, usd) = base.map_or_else(
            || (300.0, 6.0, usd_now(snap)),
            |p| (or(p.rate, 300.0), p.tax, or(p.usd, usd_now(snap))),
        );
        let mut draft = Draft::blank(new_key()?, &client, rate, tax, usd);
        draft.client.masked = masked_client(snap, &client);
        self.add(&ledger, now, draft)
    }

    /// `template` — місце в `Projects.templates`.
    pub fn new_from_template(
        &self,
        ledger: Arc<Ledger>,
        template: u32,
        client: String,
        now: i64,
    ) -> Result<EstimateView, DraftError> {
        let t = usize::try_from(template)
            .ok()
            .and_then(|at| ledger.snap.templates.get(at))
            .ok_or_else(|| refused("Такого шаблону вже немає"))?;
        let mut draft = Draft::from_template(new_key()?, &client, t);
        draft.client.masked = masked_client(&ledger.snap, &client);
        self.add(&ledger, now, draft)
    }

    /// Копія проєкту. Замасковане в джерелі доведеться набрати заново.
    pub fn copy_estimate(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        now: i64,
    ) -> Result<EstimateView, DraftError> {
        let p = project(&ledger.snap, &key).ok_or_else(gone)?;
        let draft = Draft::copy_of(new_key()?, p);
        self.add(&ledger, now, draft)
    }

    pub fn set_field(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        field: EstimateField,
        text: String,
        now: i64,
    ) -> Result<EstimateView, DraftError> {
        self.change(&ledger, &key, now, |d| {
            let owned = d.owned();
            let put = |t: &mut Text, text: String| {
                if !(owned && t.masked) {
                    t.text = model::typed(text);
                }
            };
            match field {
                EstimateField::Client => put(&mut d.client, text),
                EstimateField::Name => put(&mut d.name, text),
                EstimateField::Rate => d.rate.set(text, NumField::Rate),
                EstimateField::Tax => d.tax.set(text, NumField::Tax),
                EstimateField::Usd => d.usd.set(text, NumField::Usd),
            }
            Ok(())
        })
    }

    pub fn set_row_field(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        row: u32,
        field: RowField,
        text: String,
        now: i64,
    ) -> Result<EstimateView, DraftError> {
        self.change_row(&ledger, &key, row, now, |r| {
            let owned = r.id.is_some();
            let put = |t: &mut Text, text: String| {
                if !(owned && t.masked) {
                    t.text = model::typed(text);
                }
            };
            match field {
                RowField::Task => put(&mut r.task, text),
                RowField::Note => put(&mut r.note, text),
                RowField::Rate => r.rate.set(text, NumField::RowRate),
                RowField::Days => r.days.set(text, NumField::Days),
                RowField::Ot => r.ot.set(text, NumField::Ot),
                RowField::Ind => r.ind.set(text, NumField::Ind),
            }
        })
    }

    /// `kind` — ключ із `work_types`; інший ігнорується.
    pub fn set_row_kind(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        row: u32,
        kind: String,
        now: i64,
    ) -> Result<EstimateView, DraftError> {
        let known = ledger.snap.work_types.iter().any(|t| t.key == kind);
        self.change_row(&ledger, &key, row, now, |r| {
            if known || kind == r.base_kind {
                r.kind = kind;
            }
        })
    }

    pub fn set_row_units(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        row: u32,
        units: bool,
        now: i64,
    ) -> Result<EstimateView, DraftError> {
        self.change_row(&ledger, &key, row, now, |r| {
            r.unit = if units {
                phone_core::Unit::Units
            } else {
                phone_core::Unit::Days
            };
        })
    }

    /// Новий рядок у кінці: ставка — з кошторису.
    pub fn add_row(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        now: i64,
    ) -> Result<EstimateView, DraftError> {
        let kind = ledger
            .snap
            .work_types
            .iter()
            .find(|t| t.key == "Other")
            .or_else(|| ledger.snap.work_types.first())
            .map_or_else(|| "Other".to_string(), |t| t.key.clone());
        self.change(&ledger, &key, now, |d| {
            if d.rows.len() >= MAX_ROWS {
                return Err(refused("Не більше 100 рядків"));
            }
            let row = phone_core::Row {
                id: None,
                task: String::new(),
                kind,
                unit: phone_core::Unit::Days,
                rate: d.rate.value,
                days: 0.0,
                ot: 0.0,
                ind: 0.0,
                note: None,
                masked: Vec::new(),
            };
            let uid = d.take_uid();
            d.rows.push(DraftRow::from_row(uid, &row));
            Ok(())
        })
    }

    /// `to` — нове місце від нуля.
    pub fn move_row(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        row: u32,
        to: u32,
        now: i64,
    ) -> Result<EstimateView, DraftError> {
        self.change(&ledger, &key, now, |d| {
            if let Some(from) = d.rows.iter().position(|r| r.uid == row) {
                let moved = d.rows.remove(from);
                let to = usize::try_from(to).unwrap_or(usize::MAX).min(d.rows.len());
                d.rows.insert(to, moved);
            }
            Ok(())
        })
    }

    pub fn remove_row(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        row: u32,
        now: i64,
    ) -> Result<EstimateView, DraftError> {
        self.change(&ledger, &key, now, |d| {
            d.rows.retain(|r| r.uid != row);
            Ok(())
        })
    }

    /// Скинути чернетку разом із непідтвердженим збереженням.
    pub fn discard(&self, key: String) {
        let mut state = self.state();
        state.drafts.retain(|d| d.key != key);
        let slot = Slot::Save(key);
        state.pending.retain(|p| p.slot != slot);
    }

    /// Конфлікт: «Взяти з Mac».
    pub fn take_mac(&self, key: String) {
        self.discard(key);
    }

    /// Конфлікт: «Лишити мою» — набране поверх нового кошторису з Mac.
    pub fn keep_mine(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        now: i64,
    ) -> Result<EstimateView, DraftError> {
        let snap = &ledger.snap;
        let mut state = self.state();
        let draft = state
            .drafts
            .iter_mut()
            .find(|d| d.key == key)
            .ok_or_else(gone)?;
        let mac = view::mac_project(snap, draft);
        if mac.is_some_and(|p| p.id.is_none()) {
            return Err(refused("Цей кошторис тепер правлять лише на Mac"));
        }
        draft.rebase(mac);
        view_of(&state, snap, &key, now).ok_or_else(gone)
    }

    /// Зберегти кошторис на Mac.
    pub fn prepare_save(&self, ledger: Arc<Ledger>, key: String) -> Result<Outgoing, DraftError> {
        let slot = Slot::Save(key.clone());
        let (change, shown, uids) = {
            let state = self.state();
            let draft = state.draft(&key);
            // Невідома доля попередньої команди: `stage` повторить саме її, хай
            // що тепер у чернетці, і перевіряти чернетку тут нема чого.
            if let Some(p) = state.pending_at(&slot).filter(|p| p.doubt) {
                let same = draft.map(|d| Change::ProjectSave(d.command()));
                (same.unwrap_or_else(|| p.change.clone()), None, Vec::new())
            } else {
                if !ledger.snap.can_change {
                    return Err(no_rights());
                }
                let d = draft
                    .filter(|d| d.changed())
                    .ok_or_else(|| refused("Зберігати нічого"))?;
                if view::conflicts(&ledger.snap, d) {
                    return Err(refused("На Mac кошторис уже інший: виберіть, що лишити"));
                }
                if d.has_field_errors() || d.general_error().is_some() {
                    return Err(refused("Спершу виправте помилки в кошторисі"));
                }
                let sums = view::draft_sums(d);
                (
                    Change::ProjectSave(d.command()),
                    Some([sums.net, sums.taxed, sums.uah]),
                    d.rows.iter().map(|r| r.uid).collect(),
                )
            }
        };
        self.outgoing(slot, change, shown, uids)
    }

    /// Стан проєкту. `date` — дата оплати для «Оплачено»; `None` — сьогодні.
    pub fn prepare_status(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        to: ProjectState,
        date: Option<String>,
        now: i64,
    ) -> Result<Outgoing, DraftError> {
        let snap = &ledger.snap;
        if !snap.can_change {
            return Err(no_rights());
        }
        let p = project(snap, &key).ok_or_else(gone)?;
        let id =
            p.id.clone()
                .ok_or_else(|| refused("Цей проєкт правлять на Mac"))?;
        let was: Status = p.status;
        let to = to.wire();
        if was == to {
            return Err(refused("Проєкт уже в цьому стані"));
        }
        let date = (to == Status::Paid).then(|| date.unwrap_or_else(|| iso(today(&ledger, now))));
        let change = Change::ProjectStatus(StatusChange {
            id: id.clone(),
            was,
            to,
            date,
        });
        self.checked(Slot::Status(id), change)
    }

    /// Позначити оплату рахунку чи зняти її.
    pub fn prepare_paid(
        &self,
        ledger: Arc<Ledger>,
        no: String,
        paid: bool,
        now: i64,
    ) -> Result<Outgoing, DraftError> {
        let snap = &ledger.snap;
        if !snap.can_change {
            return Err(no_rights());
        }
        let inv = snap
            .invoices
            .iter()
            .find(|i| i.no == no)
            .ok_or_else(|| refused("Такого рахунку вже немає"))?;
        if inv.masked.iter().any(|m| m == "no") {
            return Err(refused("Номер цього рахунку приховано: позначте на Mac"));
        }
        let change = Change::InvoicePaid(PaidChange {
            no: no.clone(),
            was: inv.paid.clone(),
            to: paid.then(|| iso(today(&ledger, now))),
        });
        self.checked(Slot::Paid(no), change)
    }

    /// Повернути вимкнену чи зупинену підписку. `next` — дата з календаря, коли
    /// картка про неї питає.
    pub fn prepare_restore(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        next: Option<String>,
        now: i64,
    ) -> Result<Outgoing, DraftError> {
        let snap = &ledger.snap;
        if !snap.can_change {
            return Err(no_rights());
        }
        let off = snap
            .subs_off
            .as_ref()
            .ok_or_else(|| refused("Спершу оновіть програму на Mac"))?;
        let (sub, off) = off
            .iter()
            .map(|r| (r, true))
            .chain(snap.subs.iter().map(|r| (r, false)))
            .find(|(r, _)| r.key == key)
            .ok_or_else(|| refused("Такої підписки вже немає"))?;
        if sub.live && !off {
            return Err(refused("Ця підписка вже активна"));
        }
        let next = if sub.live {
            None
        } else {
            let day = next.ok_or_else(|| refused("Виберіть дату наступного списання"))?;
            if day < iso(today(&ledger, now)) {
                return Err(refused("Ця дата вже минула"));
            }
            Some(day)
        };
        let change = Change::SubscriptionRestore(Restore {
            key: key.clone(),
            off,
            next,
        });
        self.checked(Slot::Regular(key), change)
    }

    /// Вимкнути свою підписку, активну чи зупинену.
    pub fn prepare_switch_off(
        &self,
        ledger: Arc<Ledger>,
        key: String,
    ) -> Result<Outgoing, DraftError> {
        let snap = &ledger.snap;
        if !snap.can_change {
            return Err(no_rights());
        }
        if !snap.can_sub_off {
            return Err(refused("Спершу оновіть програму на Mac"));
        }
        let Some(sub) = snap.subs.iter().find(|r| r.key == key) else {
            let off = subscription(snap, &key).is_some();
            return Err(refused(if off {
                "Ця підписка вже вимкнена"
            } else {
                "Такої підписки вже немає"
            }));
        };
        let change = Change::SubscriptionOff(SwitchOff {
            key: key.clone(),
            live: sub.live,
        });
        self.checked(Slot::Regular(key), change)
    }

    /// Попросити файл уже виставленого рахунку. Нічого не міняє, тож не
    /// запамʼятовується.
    pub fn prepare_file(&self, no: String) -> Result<Outgoing, DraftError> {
        self.unkept(Change::InvoiceDoc { no })
    }

    /// Що скасує «Скасувати»; `None` — нічого.
    pub fn undo(&self, ledger: Arc<Ledger>) -> Option<UndoView> {
        let state = self.state();
        let last = state.last.as_ref()?;
        Some(UndoView {
            title: last.title(state.name_of(&ledger.snap, last.place, &last.project)),
            text: if last.invoice {
                "На Mac він лишиться в журналі як «не рахується». Клієнт міг його вже отримати."
            } else {
                "На Mac повернеться те, що було до цієї зміни."
            }
            .into(),
            place: last.place,
            // Людина мала б на увазі саме непідтверджену, а скасувалася б давніша.
            blocked: state
                .doubts()
                .then(|| "Спершу зʼясуйте зміну, яку Mac не підтвердив".into()),
        })
    }

    /// «Скасувати» останню зміну з цього телефона.
    pub fn prepare_undo(&self, ledger: Arc<Ledger>) -> Result<Outgoing, DraftError> {
        if !ledger.snap.can_change {
            return Err(no_rights());
        }
        let change = {
            let state = self.state();
            if state.doubts() {
                return Err(refused("Спершу зʼясуйте зміну, яку Mac не підтвердив"));
            }
            let last = state.last.as_ref();
            outbox::undo_change(&last.ok_or_else(|| refused("Скасовувати нічого"))?.id)
        };
        self.checked(Slot::Undo, change)
    }

    /// Команди, доля яких невідома: їх треба повторити.
    pub fn unconfirmed(&self, ledger: Arc<Ledger>) -> Vec<PendingRow> {
        let state = self.state();
        state
            .pending
            .iter()
            .filter(|p| p.doubt)
            .map(|p| state.row(&ledger.snap, p))
            .collect()
    }

    /// Більше не повторювати. Те, що вже дійшло, на Mac лишається.
    pub fn forget(&self, handle: String) {
        self.state().pending.retain(|p| p.slot.handle() != handle);
    }

    /// Повторити з тим самим номером і вмістом.
    pub fn retry(&self, handle: String) -> Result<Outgoing, DraftError> {
        let mut state = self.state();
        let mut next = state.clone();
        let request = next
            .again(&handle)
            .ok_or_else(|| refused("Повторювати вже нічого"))?;
        let sealed = next
            .seal_bytes()
            .ok_or_else(|| refused("Не вдалося зашифрувати чернетки"))?;
        *state = next;
        Ok(Outgoing {
            sealed,
            request: Arc::new(request),
            repeats_earlier: false,
            note: None,
        })
    }
}

impl Drafts {
    /// Команда, що не займає місця в черзі: повтор їй не потрібен.
    fn unkept(&self, change: Change) -> Result<Outgoing, DraftError> {
        let id = phone_core::random_id().map_err(|_| refused("Немає системної випадковості"))?;
        let order = phone_core::Order { id, change };
        order
            .check()
            .map_err(|r| refused(&model::invalid_text(&r)))?;
        Ok(Outgoing {
            sealed: self.sealed()?,
            request: Arc::new(Request {
                order,
                slot: None,
                first: true,
            }),
            repeats_earlier: false,
            note: None,
        })
    }

    fn checked(&self, slot: Slot, change: Change) -> Result<Outgoing, DraftError> {
        phone_core::Order {
            id: [0; 16],
            change: change.clone(),
        }
        .check()
        .map_err(|r| refused(&model::invalid_text(&r)))?;
        self.outgoing(slot, change, None, Vec::new())
    }
}

/// Сьогодні за календарем Mac; переведений назад годинник не датує минулим.
pub(crate) fn today(ledger: &Ledger, now: i64) -> Date {
    Date::at(ledger.not_before(now), ledger.snap.utc_min)
}

pub(crate) fn iso(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.y, d.m, d.d)
}
