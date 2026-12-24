//! Модель і effort для питань «Порадникові». Вибір живе на телефоні, окремо для
//! кожного способу, і їде разом із питанням: налаштувань Mac він не змінює.
//! Невибране — «як на Mac».

use std::sync::Arc;

use phone_core::{Choice, Model};

use super::{Drafts, State};
use crate::ledger::Ledger;

/// Рівень, за якого Mac нічого моделі не каже.
const DEFAULT: &str = "default";

/// Вибране для питань одним способом.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Picked {
    pub by: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(uniffi::Record)]
pub struct PickView {
    /// «Sonnet · високий».
    pub line: String,
    /// «Claude Code».
    pub way: String,
    /// «Claude Code · Sonnet · високий».
    pub who: String,
    /// Те саме, що `line`, з вибором Mac; `None` — на телефоні нічого не вибрано.
    pub mac: Option<String>,
    /// Модель, яку в цій розмові вже не змінити; тоді `models` порожній.
    pub fixed: Option<String>,
    pub models: Vec<PickModel>,
    /// Рівні всіх моделей: перелік не змінюється від вибору моделі.
    pub efforts: Vec<PickEffort>,
}

#[derive(uniffi::Record)]
pub struct PickModel {
    pub id: String,
    pub name: String,
    pub about: Option<String>,
    pub on: bool,
}

#[derive(uniffi::Record)]
pub struct PickEffort {
    pub id: String,
    /// «Високий».
    pub name: String,
    pub on: bool,
    /// Вибрана модель такий рівень має.
    pub fits: bool,
}

fn effort_name(id: &str) -> &str {
    match id {
        DEFAULT => "за замовчуванням",
        "low" => "низький",
        "medium" => "середній",
        "high" => "високий",
        "xhigh" => "дуже високий",
        "max" => "максимальний",
        // Новіший за цю апку.
        other => other,
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Вибір, накладений на те, що Mac дозволяє вибрати.
struct Seat<'a> {
    choice: &'a Choice,
    /// Модель, прибита до розмови.
    fixed: Option<&'a str>,
}

impl<'a> Seat<'a> {
    fn find(ledger: &'a Ledger, chat: Option<&str>) -> Option<Self> {
        let a = ledger
            .snap
            .advisor
            .as_ref()
            .filter(|_| ledger.snap.can_ask)?;
        // Щойно розпочатої з телефона у знімку ще немає: вона того самого способу,
        // що й нова.
        let chat = chat.and_then(|id| a.chats.iter().find(|c| c.id == id));
        let by = chat.map_or(&a.by, |c| &c.by);
        Some(Seat {
            choice: a.choices.iter().find(|c| c.by == *by)?,
            fixed: chat.and_then(|c| c.model.as_deref()),
        })
    }

    fn listed(&self, id: &str) -> Option<&'a Model> {
        self.choice.models.iter().find(|m| m.id == id)
    }

    /// Вибрана на телефоні, якщо Mac її ще має.
    fn own_model(&self, picked: &Picked) -> Option<&'a Model> {
        if self.fixed.is_some() {
            return None;
        }
        self.listed(picked.model.as_deref()?)
    }

    fn model(&self, picked: &Picked) -> Option<&'a Model> {
        match self.fixed {
            // Прибитої може вже не бути в переліку; рівні в моделей API однакові.
            Some(id) => self.listed(id).or_else(|| self.choice.models.first()),
            None => self
                .own_model(picked)
                .or_else(|| self.listed(&self.choice.model)),
        }
    }

    fn own_effort<'p>(&self, picked: &'p Picked) -> Option<&'p str> {
        let own = picked.effort.as_deref()?;
        let model = self.model(picked)?;
        model.efforts.iter().any(|e| e == own).then_some(own)
    }

    /// Рівень, з яким піде питання; `None` — модель їх не має.
    fn effort<'p>(&'p self, picked: &'p Picked) -> Option<&'p str> {
        let efforts = &self.model(picked)?.efforts;
        self.own_effort(picked).or_else(|| {
            let mac = self.choice.effort.as_str();
            let has = |id: &str| efforts.iter().any(|e| e == id);
            // Рівень Mac, якого ця модель не має, Mac і сам не передав би.
            [mac, DEFAULT].into_iter().find(|id| has(id))
        })
    }

    fn line(&self, picked: &Picked) -> String {
        let name = match self.fixed {
            Some(id) => id,
            // Без переліку й без назви: таку модель Mac телефонові не передає.
            None => self.model(picked).map_or("модель з Mac", |m| &m.name),
        };
        match self.effort(picked).filter(|e| *e != DEFAULT) {
            Some(effort) => format!("{name} · {}", effort_name(effort)),
            None => name.to_string(),
        }
    }

    fn view(&self, picked: &Picked) -> PickView {
        let line = self.line(picked);
        let on = self.model(picked).map(|m| m.id.as_str());
        let models = self.choice.models.iter().filter(|_| self.fixed.is_none());
        let fits = self.model(picked).map_or(&[][..], |m| &m.efforts);
        let effort = self.effort(picked);
        // За довжиною: у найдовшому переліку порядок від слабшого до сильнішого.
        let all = self.choice.models.iter().map(|m| &m.efforts);
        let all = all.max_by_key(|e| e.len()).map_or(&[][..], |e| e);
        PickView {
            way: self.choice.name.clone(),
            who: format!("{} · {line}", self.choice.name),
            mac: (self.own_model(picked).is_some() || self.own_effort(picked).is_some())
                .then(|| self.line(&Picked::default())),
            fixed: self.fixed.map(str::to_string),
            models: models
                .map(|m| PickModel {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    about: Some(m.about.clone()).filter(|a| !a.is_empty()),
                    on: on == Some(&m.id),
                })
                .collect(),
            efforts: all
                .iter()
                .map(|id| PickEffort {
                    id: id.clone(),
                    name: capital(effort_name(id)),
                    on: effort == Some(id),
                    fits: fits.contains(id),
                })
                .collect(),
            line,
        }
    }
}

/// Що з вибраного їде з питанням. Чого Mac уже не має, не шлемо: на екрані тоді
/// теж стоїть вибір Mac.
#[derive(Default)]
pub(super) struct Sent {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub who: Option<String>,
}

impl State {
    fn picked(&self, by: &str) -> Picked {
        self.picks
            .iter()
            .find(|p| p.by == by)
            .cloned()
            .unwrap_or_default()
    }

    pub(super) fn sent_pick(&self, ledger: &Ledger, chat: Option<&str>) -> Sent {
        let Some(seat) = Seat::find(ledger, chat) else {
            return Sent::default();
        };
        let picked = self.picked(&seat.choice.by);
        Sent {
            model: seat.own_model(&picked).map(|m| m.id.clone()),
            effort: seat.own_effort(&picked).map(str::to_string),
            who: Some(seat.view(&picked).who),
        }
    }

    fn pick(&mut self, ledger: &Ledger, chat: Option<&str>, set: impl FnOnce(&Seat, &mut Picked)) {
        let Some(seat) = Seat::find(ledger, chat) else {
            return;
        };
        let by = &seat.choice.by;
        let mut picked = self.picked(by);
        set(&seat, &mut picked);
        self.picks.retain(|p| p.by != *by);
        if picked.model.is_some() || picked.effort.is_some() {
            picked.by.clone_from(by);
            self.picks.push(picked);
        }
    }
}

#[uniffi::export]
impl Drafts {
    /// Чим піде питання в цій розмові (`None` — у новій). Немає, коли вибирати ще
    /// нічого: Mac не передав моделей.
    pub fn pick(&self, ledger: Arc<Ledger>, chat: Option<String>) -> Option<PickView> {
        let seat = Seat::find(&ledger, chat.as_deref())?;
        let picked = self.state().picked(&seat.choice.by);
        Some(seat.view(&picked))
    }

    pub fn pick_model(&self, ledger: Arc<Ledger>, chat: Option<String>, id: String) {
        self.state().pick(&ledger, chat.as_deref(), |seat, picked| {
            if seat.fixed.is_none() && seat.listed(&id).is_some() {
                picked.model = Some(id);
            }
        });
    }

    /// Рівень, якого нова модель не має, лишається вибраним для тих, що мають.
    pub fn pick_effort(&self, ledger: Arc<Ledger>, chat: Option<String>, id: String) {
        self.state().pick(&ledger, chat.as_deref(), |seat, picked| {
            let fits = seat.model(picked).is_some_and(|m| m.efforts.contains(&id));
            if fits {
                picked.effort = Some(id);
            }
        });
    }

    /// Знову «як на Mac».
    pub fn pick_mac(&self, ledger: Arc<Ledger>, chat: Option<String>) {
        self.state().pick(&ledger, chat.as_deref(), |_, picked| {
            *picked = Picked::default();
        });
    }
}
