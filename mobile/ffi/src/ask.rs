//! Питання «Порадникові»: відповідь іде довго, а мережа телефона рветься, тож
//! обрив тут — не кінець, а привід підхопити ту саму відповідь тим самим номером.

use std::sync::Arc;
use std::time::{Duration, Instant};

use phone_core::{End, Error, Id, Question, Shown, Told};

use crate::draft::ask::Asked;
use crate::markup::{self, TextBlock};
use crate::{net_error, Phone, PhoneError};

/// Подія на кожен показаний стан відповіді.
#[uniffi::export(with_foreign)]
pub trait AnswerEvents: Send + Sync {
    fn show(&self, live: Live);
}

#[derive(uniffi::Record)]
pub struct Live {
    pub body: Vec<TextBlock>,
    /// Що «Порадник» зараз дивиться.
    pub looks: Option<String>,
    /// Номер розмови; нова дістає його з першою новиною.
    pub chat: Option<String>,
}

// Вручну: всередині відповідь.
impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Live(…)")
    }
}

/// Чим скінчилося питання.
#[derive(uniffi::Enum, Clone, PartialEq)]
pub enum Answered {
    Done,
    Stopped,
    Failed {
        why: String,
    },
    /// Не запускалось: текст вертається в поле.
    Refused {
        why: String,
    },
    /// Mac такого питання не памʼятає.
    Missing,
    Off,
    Revoked,
    /// Звʼязок утрачено; питання лишається, його можна підхопити.
    Lost {
        why: String,
    },
    Closed,
}

// Вручну: `why` приходить від Mac.
impl std::fmt::Debug for Answered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Answered::Done => "Done",
            Answered::Stopped => "Stopped",
            Answered::Failed { .. } => "Failed(…)",
            Answered::Refused { .. } => "Refused(…)",
            Answered::Missing => "Missing",
            Answered::Off => "Off",
            Answered::Revoked => "Revoked",
            Answered::Lost { .. } => "Lost(…)",
            Answered::Closed => "Closed",
        })
    }
}

/// Строки повторів.
#[derive(Clone, Copy)]
pub(crate) struct Patience {
    /// Скільки без новин триваємо, доки не здамося.
    pub quiet: Duration,
    /// Перша пауза між спробами; далі вдвічі довші.
    pub first: Duration,
    pub cap: Duration,
    /// Спроба, довша за це, була живою: Mac мовчить порожніми кроками, яких
    /// звідси не видно, а без них зʼєднання обірвалося б раніше (зʼєднатися 5 с,
    /// рукостискання 5 с, крок 20 с).
    pub alive: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Patience {
            quiet: Duration::from_secs(60),
            first: Duration::from_secs(1),
            cap: Duration::from_secs(8),
            alive: Duration::from_secs(31),
        }
    }
}

enum Want<'a> {
    Ask(&'a Question),
    Follow(Id),
}

struct Broke {
    why: String,
    /// Повтор цього не вилікує.
    forever: bool,
}

fn said(e: PhoneError) -> String {
    match e {
        PhoneError::Unreachable { why } | PhoneError::Other { why } => why,
        PhoneError::NeedUpdate => "оновіть «Гроші»".into(),
        _ => "порушення протоколу".into(),
    }
}

pub(crate) fn hex(id: &Id) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

/// Рівно 32 малі hex, як пише `hex`.
pub(crate) fn unhex(text: &str) -> Option<Id> {
    let digits = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    if text.len() != 32 || !text.bytes().all(digits) {
        return None;
    }
    let mut id = Id::default();
    for (to, pair) in id.iter_mut().zip(text.as_bytes().chunks(2)) {
        *to = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(id)
}

impl Phone {
    fn attempt(&self, want: &Want, each: &mut dyn FnMut(Shown<'_>)) -> Result<Told, Broke> {
        let (mut conn, _held) = self.connection().map_err(|e| Broke {
            why: said(e),
            forever: false,
        })?;
        let (id, key) = (&self.keys.id, &self.keys.key);
        match want {
            Want::Ask(question) => phone_core::ask(&mut conn, id, key, question, each),
            Want::Follow(question) => phone_core::follow(&mut conn, id, key, question, each),
        }
        .map_err(|e| Broke {
            forever: !matches!(e, Error::Io(_) | Error::Closed),
            why: said(net_error(e)),
        })
    }

    /// Повторює той самий запит, доки не буде кінця чи не минуть `quiet` без
    /// новин. Повторний `ask` безпечний: Mac номер упізнає.
    fn hear(&self, want: &Want, events: &dyn AnswerEvents, patience: &Patience) -> Answered {
        // Відколи без звʼязку й новин; `None` — доки не було обриву.
        let mut since: Option<Instant> = None;
        let mut wait = patience.first;
        // Після обриву Mac шле довгу відповідь спочатку частинами, і текст на
        // екрані на мить коротшав би.
        let mut seen = String::new();
        let mut behind = false;
        loop {
            if self.is_closed() {
                return Answered::Closed;
            }
            let started = Instant::now();
            let mut news = false;
            let told = self.attempt(want, &mut |shown| {
                // Дочитане з буфера після замка на екран не йде.
                if !self.is_closed() {
                    news = true;
                    behind =
                        behind && shown.text.len() < seen.len() && seen.starts_with(shown.text);
                    if behind {
                        return;
                    }
                    seen.clear();
                    seen.push_str(shown.text);
                    events.show(Live {
                        body: markup::blocks(shown.text),
                        looks: shown.looks.map(str::to_string),
                        chat: shown.chat.map(str::to_string),
                    });
                }
            });
            let why = match told {
                Ok(Told::End(End::Done)) => return Answered::Done,
                Ok(Told::End(End::Stopped)) => return Answered::Stopped,
                Ok(Told::End(End::Failed(why))) => return Answered::Failed { why },
                Ok(Told::End(End::Refused(why))) => return Answered::Refused { why },
                Ok(Told::Missing) => return Answered::Missing,
                Ok(Told::Off) => return Answered::Off,
                Ok(Told::Revoked) => return Answered::Revoked,
                // Mac міг саме прокинутись.
                Ok(Told::Silent) => "Mac не відповідає".to_string(),
                Err(_) if self.is_closed() => return Answered::Closed,
                // `Lost`, а не `Failed`: чи дійшло питання, невідомо, і так
                // телефон його не викидає.
                Err(broke) if broke.forever => return Answered::Lost { why: broke.why },
                Err(broke) => broke.why,
            };
            if news || started.elapsed() > patience.alive {
                since = None;
                wait = patience.first;
            }
            let quiet = since.get_or_insert_with(Instant::now).elapsed();
            let Some(left) = patience.quiet.checked_sub(quiet).filter(|d| !d.is_zero()) else {
                return Answered::Lost { why };
            };
            if !self.pause(wait.min(left)) {
                return Answered::Closed;
            }
            wait = wait.saturating_mul(2).min(patience.cap);
            behind = true;
        }
    }

    pub(crate) fn ask_with(
        &self,
        asked: Asked,
        events: &dyn AnswerEvents,
        patience: &Patience,
    ) -> Answered {
        let Some(id) = unhex(&asked.id) else {
            return Answered::Missing;
        };
        #[cfg(feature = "demo")]
        if let Some(fake) = &self.fake {
            return fake.ask(self, asked, events);
        }
        let question = Question {
            id,
            chat: asked.chat,
            text: asked.text,
            model: asked.model,
            effort: asked.effort,
        };
        self.hear(&Want::Ask(&question), events, patience)
    }

    pub(crate) fn follow_with(
        &self,
        id: &str,
        events: &dyn AnswerEvents,
        patience: &Patience,
    ) -> Answered {
        let Some(question) = unhex(id) else {
            return Answered::Missing;
        };
        #[cfg(feature = "demo")]
        if let Some(fake) = &self.fake {
            return fake.follow(self, id, events);
        }
        self.hear(&Want::Follow(question), events, patience)
    }
}

#[uniffi::export]
impl Phone {
    /// Спитати й слухати відповідь. Чекає на мережу: не з головного потоку.
    /// Кличеться лише після того, як файл чернеток із питанням записано.
    pub fn ask(&self, asked: Asked, events: Arc<dyn AnswerEvents>) -> Answered {
        self.ask_with(asked, events.as_ref(), &Patience::default())
    }

    /// Дочитати відповідь на вже поставлене питання.
    pub fn follow(&self, id: String, events: Arc<dyn AnswerEvents>) -> Answered {
        self.follow_with(&id, events.as_ref(), &Patience::default())
    }

    /// `true` — Mac зупинив. Одна спроба: кнопку можна натиснути ще раз.
    pub fn stop_ask(&self, id: String) -> bool {
        let Some(question) = unhex(&id) else {
            return false;
        };
        #[cfg(feature = "demo")]
        if let Some(fake) = &self.fake {
            return !self.is_closed() && fake.stop(&id);
        }
        let Ok((mut conn, _held)) = self.connection() else {
            return false;
        };
        let told = phone_core::stop_ask(&mut conn, &self.keys.id, &self.keys.key, &question);
        matches!(told, Ok(Told::End(End::Stopped)))
    }
}
