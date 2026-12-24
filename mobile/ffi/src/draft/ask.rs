//! Набране й поставлене питання «Порадникові». Апка замикається за секунди, а
//! відповідь іде довго, тож обидва лежать у тому самому зашифрованому файлі.

use std::sync::Arc;

use phone_core::{Question, MAX_QUESTION};

use super::{refused, DraftError, Drafts, State};
use crate::ask::{hex, Answered};
use crate::ledger::Ledger;
use crate::markup::{self, TextBlock};
use crate::when::plural;

/// Для скількох розмов тримаємо набране: інакше записи про давно зниклі росли б
/// без кінця.
const MAX_TYPED: usize = 20;
/// Молодше питання можна спитати знову, давніше людина вже могла забути.
const FRESH: i64 = 10 * 60;

/// Набране в полі однієї розмови; `None` — нової.
#[derive(Clone)]
pub(crate) struct Typed {
    pub chat: Option<String>,
    pub text: String,
}

#[derive(Clone)]
pub(crate) struct Waiting {
    pub id: String,
    pub chat: Option<String>,
    pub text: String,
    pub at: i64,
    /// Вибране на телефоні в ту мить; повтор питає тим самим.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub who: Option<String>,
}

#[derive(uniffi::Record, Clone)]
pub struct Asked {
    /// 32 hex.
    pub id: String,
    pub chat: Option<String>,
    pub text: String,
    /// Той самий текст для екрана, із прихованими номерами.
    pub body: Vec<TextBlock>,
    pub at: i64,
    /// `None` — що вибрано на Mac.
    pub model: Option<String>,
    pub effort: Option<String>,
    /// «Claude Code · Sonnet · високий», коли це відомо.
    pub who: Option<String>,
}

// Вручну: всередині питання.
impl std::fmt::Debug for Asked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Asked(…)")
    }
}

impl Waiting {
    fn shown(&self) -> Asked {
        Asked {
            id: self.id.clone(),
            chat: self.chat.clone(),
            text: self.text.clone(),
            // Замасковане, як прийде у знімку: інакше питання з номером картки
            // після замка було б видно двічі.
            body: markup::plain(&phone_core::mask(&self.text)),
            at: self.at,
            model: self.model.clone(),
            effort: self.effort.clone(),
            who: self.who.clone(),
        }
    }
}

/// Те саме, що відхиляє `Question::check`, прибираємо ще в полі: відмова на
/// невидимий знак людині нічого не пояснила б.
fn clean(text: &str) -> String {
    let allowed = |c: char| {
        c == '\n'
            || Question {
                id: Default::default(),
                chat: None,
                text: format!("а{c}"),
                model: None,
                effort: None,
            }
            .check()
    };
    text.replace("\r\n", "\n")
        .chars()
        .map(|c| match c {
            '\r' => '\n',
            '\t' => ' ',
            c => c,
        })
        .filter(|c| allowed(*c))
        .collect()
}

impl State {
    fn typed_in(&self, chat: &Option<String>) -> &str {
        self.typed
            .iter()
            .find(|t| t.chat == *chat)
            .map_or("", |t| &t.text)
    }

    fn put_typed(&mut self, chat: Option<String>, text: String) {
        self.typed.retain(|t| t.chat != chat);
        if !text.is_empty() {
            self.typed.push(Typed { chat, text });
        }
        let extra = self.typed.len().saturating_sub(MAX_TYPED);
        self.typed.drain(..extra);
    }

    /// Поставлене вертається в поле; набране після нього не губиться.
    fn take_back(&mut self) {
        let Some(asked) = self.asked.take() else {
            return;
        };
        let typed = self.typed_in(&asked.chat);
        let text = if typed.is_empty() {
            asked.text
        } else {
            format!("{}\n\n{typed}", asked.text)
        };
        self.put_typed(asked.chat, text);
    }
}

#[uniffi::export]
impl Drafts {
    /// Набране для розмови; `None` — для нової.
    pub fn question(&self, chat: Option<String>) -> String {
        self.state().typed_in(&chat).to_string()
    }

    pub fn set_question(&self, chat: Option<String>, text: String) {
        self.state().put_typed(chat, clean(&text));
    }

    /// Набране стає поставленим питанням. Файл записати **до** `Phone.ask`.
    pub fn begin_ask(
        &self,
        ledger: Arc<Ledger>,
        chat: Option<String>,
        now: i64,
    ) -> Result<Asked, DraftError> {
        let mut state = self.state();
        if state.asked.is_some() {
            return Err(refused("Спершу дочекайтеся відповіді на попереднє питання"));
        }
        let text = state.typed_in(&chat).trim().to_string();
        if text.is_empty() {
            return Err(refused("Напишіть питання"));
        }
        if text.len() > MAX_QUESTION {
            // Знаки з кінця, що не вміщаються: межа в байтах людині нічого не каже.
            let over = text
                .char_indices()
                .filter(|(at, c)| at + c.len_utf8() > MAX_QUESTION)
                .count() as u64;
            let word = plural(over, "знак", "знаки", "знаків");
            return Err(refused(&format!(
                "Питання задовге: приберіть ще {over} {word}"
            )));
        }
        let id = phone_core::random_id().map_err(|_| refused("Немає системної випадковості"))?;
        let pick = state.sent_pick(&ledger, chat.as_deref());
        let asked = Waiting {
            id: hex(&id),
            chat: chat.clone(),
            text,
            at: now,
            model: pick.model,
            effort: pick.effort,
            who: pick.who,
        };
        let shown = asked.shown();
        state.put_typed(chat, String::new());
        state.asked = Some(asked);
        Ok(shown)
    }

    pub fn asked(&self) -> Option<Asked> {
        self.state().asked.as_ref().map(Waiting::shown)
    }

    /// Mac питання не памʼятає: свіже віддається для нового `Phone.ask`, давніше
    /// вертається в поле.
    pub fn resume_ask(&self, id: String, now: i64) -> Option<Asked> {
        let mut state = self.state();
        let asked = state.asked.as_ref().filter(|a| a.id == id)?;
        // Годинник, що пішов назад, віку не каже: вважаємо давнім.
        if (0..FRESH).contains(&now.saturating_sub(asked.at)) {
            return Some(asked.shown());
        }
        state.take_back();
        None
    }

    /// Чим скінчилося питання `id`; чужий номер нічого не змінює.
    pub fn end_ask(&self, id: String, end: Answered) {
        let mut state = self.state();
        if state.asked.as_ref().is_none_or(|a| a.id != id) {
            return;
        }
        match end {
            Answered::Refused { .. } | Answered::Off => state.take_back(),
            // Відповідь ще можна підхопити.
            Answered::Lost { .. } | Answered::Closed | Answered::Missing => {}
            Answered::Done | Answered::Stopped | Answered::Failed { .. } | Answered::Revoked => {
                state.asked = None;
            }
        }
    }
}
