//! Питання «Порадникові» з телефона: типи, байти кроку й клієнтський бік.
//! Бік Mac — в `ask_serve.rs`.

use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::change::{forbidden, MAX_WHY};
use crate::session::{
    hello, Channel, Limits, ASK_FOLLOW, ASK_NEW, ASK_STOP, KIND_SESSION, MAX_PLAIN, MSG_ASK,
    MSG_MISSING, MSG_NO_ANSWER, MSG_OFF, MSG_REVOKED, MSG_SEEN, MSG_STEP, MSG_STOPPED,
};
use crate::snapshot::{is_chat, is_model, is_word};
use crate::{write_frame, Conn, Error, Id, Secret};

/// Найбільший текст питання, байтів.
pub const MAX_QUESTION: usize = 8 * 1024;
/// Найбільше тіло питання: текст у JSON з екрануванням і номер розмови.
pub const MAX_ASK: usize = 24 * 1024;
/// Найбільша відповідь Mac, яку несемо телефонові.
pub const MAX_ANSWER: usize = 256 * 1024;
/// Замаскований текст буває трохи довшим за відповідь («•••» замість короткого
/// номера), але не більш ніж у півтора раза.
pub(crate) const MAX_SHOWN: usize = MAX_ANSWER + MAX_ANSWER / 2;
/// Межа «що дивиться», символів.
pub(crate) const MAX_LOOKS: usize = 200;

#[derive(Clone, PartialEq)]
pub struct Question {
    /// Випадковий номер: повтор після обриву підхоплює ту саму відповідь.
    pub id: Id,
    /// `None` — нова розмова.
    pub chat: Option<String>,
    pub text: String,
    /// `None` — що вибрано на Mac.
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Question {
    /// Одна перевірка для обох боків.
    pub fn check(&self) -> bool {
        !self.text.trim().is_empty()
            && self.text.len() <= MAX_QUESTION
            && !self.text.chars().any(|c| c != '\n' && forbidden(c))
            && self.chat.as_deref().is_none_or(is_chat)
            && self.model.as_deref().is_none_or(is_model)
            && self.effort.as_deref().is_none_or(is_word)
    }
}

/// Тіло «спитати».
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Body {
    pub chat: Option<String>,
    pub text: String,
    // Старша апка на Mac відхиляє незнайоме поле, тож невибраного не шлемо.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

#[derive(Clone, PartialEq)]
pub enum End {
    Done,
    Stopped,
    Failed(String),
    /// Не запускалось і в розмову не потрапило.
    Refused(String),
}

/// Стан відповіді на Mac: увесь текст, що вже є.
#[derive(Clone, PartialEq)]
pub struct Progress {
    pub version: u64,
    pub chat: Option<String>,
    pub text: Zeroizing<String>,
    /// Що «Порадник» зараз дивиться.
    pub looks: Option<String>,
    pub end: Option<End>,
}

#[derive(Clone, PartialEq)]
pub enum Look {
    /// Нічого нового за відведений час.
    Same,
    News(Progress),
    /// Вебв'ю мовчить.
    Silent,
    /// Такого питання Mac не пам'ятає.
    Missing,
    Off,
}

/// Те, що телефонові показати зараз.
pub struct Shown<'a> {
    pub text: &'a str,
    pub looks: Option<&'a str>,
    pub chat: Option<&'a str>,
}

#[derive(Clone, PartialEq)]
pub enum Told {
    End(End),
    Silent,
    Missing,
    Off,
    Revoked,
}

// Вручну: похідний `Debug` виніс би питання чи відповідь у журнал.
macro_rules! opaque {
    ($($name:ident)*) => {$(
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "(…)"))
            }
        }
    )*};
}
opaque!(Question Progress);

impl fmt::Debug for Shown<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Shown(…)")
    }
}

impl fmt::Debug for End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            End::Done => "Done",
            End::Stopped => "Stopped",
            End::Failed(_) => "Failed(…)",
            End::Refused(_) => "Refused(…)",
        })
    }
}

impl fmt::Debug for Look {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Look::Same => "Same",
            Look::News(_) => "News(…)",
            Look::Silent => "Silent",
            Look::Missing => "Missing",
            Look::Off => "Off",
        })
    }
}

impl fmt::Debug for Told {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Told::End(end) => write!(f, "End({end:?})"),
            Told::Silent => f.write_str("Silent"),
            Told::Missing => f.write_str("Missing"),
            Told::Off => f.write_str("Off"),
            Told::Revoked => f.write_str("Revoked"),
        }
    }
}

/// Один крок відповіді на дроті. Без `deny_unknown_fields`: новіший Mac може
/// додати поле.
#[derive(Serialize, Deserialize)]
pub(crate) struct Step {
    /// Скільки байтів уже показаного тексту лишити.
    pub keep: usize,
    pub add: String,
    pub chat: Option<String>,
    pub looks: Option<String>,
    pub end: Option<WireEnd>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct WireEnd {
    kind: Kind,
    #[serde(default)]
    why: String,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Done,
    Stopped,
    Failed,
    Refused,
}

impl From<End> for WireEnd {
    fn from(end: End) -> Self {
        let (kind, why) = match end {
            End::Done => (Kind::Done, String::new()),
            End::Stopped => (Kind::Stopped, String::new()),
            End::Failed(why) => (Kind::Failed, why),
            End::Refused(why) => (Kind::Refused, why),
        };
        WireEnd { kind, why }
    }
}

impl WireEnd {
    // Текст з'явиться на екрані, тож і від свого Mac перевіряється.
    fn read(self) -> Result<End, Error> {
        if self.why.len() > MAX_WHY || self.why.chars().any(forbidden) {
            return Err(Error::Protocol);
        }
        Ok(match self.kind {
            Kind::Done => End::Done,
            Kind::Stopped => End::Stopped,
            Kind::Failed => End::Failed(self.why),
            Kind::Refused => End::Refused(self.why),
        })
    }
}

/// Спитати. Непридатне питання нікуди не йде.
pub fn ask<C: Conn>(
    c: &mut C,
    id: &Id,
    key: &Secret,
    question: &Question,
    each: impl FnMut(Shown<'_>),
) -> Result<Told, Error> {
    ask_with(c, id, key, question, each, &Limits::default())
}

pub(crate) fn ask_with<C: Conn>(
    c: &mut C,
    id: &Id,
    key: &Secret,
    question: &Question,
    each: impl FnMut(Shown<'_>),
    limits: &Limits,
) -> Result<Told, Error> {
    if !question.check() {
        let why = "Питання порожнє, задовге або має керівні знаки";
        return Ok(Told::End(End::Refused(why.to_string())));
    }
    let body = Body {
        chat: question.chat.clone(),
        text: question.text.clone(),
        model: question.model.clone(),
        effort: question.effort.clone(),
    };
    let json = serde_json::to_vec(&body);
    // Копію питання затираємо; саме `question` належить тому, хто кличе.
    drop(Zeroizing::new(body.text));
    let json = Zeroizing::new(json.map_err(|_| Error::Protocol)?);
    if json.len() > MAX_ASK {
        return Err(Error::TooLarge);
    }
    let mut channel = open(c, id, key, ASK_NEW, &question.id, &json, limits)?;
    listen(&mut channel, each, limits)
}

/// Дочитати відповідь на вже поставлене питання: текст іде від початку.
pub fn follow<C: Conn>(
    c: &mut C,
    id: &Id,
    key: &Secret,
    question: &Id,
    each: impl FnMut(Shown<'_>),
) -> Result<Told, Error> {
    follow_with(c, id, key, question, each, &Limits::default())
}

pub(crate) fn follow_with<C: Conn>(
    c: &mut C,
    id: &Id,
    key: &Secret,
    question: &Id,
    each: impl FnMut(Shown<'_>),
    limits: &Limits,
) -> Result<Told, Error> {
    let mut channel = open(c, id, key, ASK_FOLLOW, question, &[], limits)?;
    listen(&mut channel, each, limits)
}

/// Зупинити відповідь. `End(Stopped)` — Mac прийняв.
pub fn stop_ask<C: Conn>(c: &mut C, id: &Id, key: &Secret, question: &Id) -> Result<Told, Error> {
    stop_with(c, id, key, question, &Limits::default())
}

pub(crate) fn stop_with<C: Conn>(
    c: &mut C,
    id: &Id,
    key: &Secret,
    question: &Id,
    limits: &Limits,
) -> Result<Told, Error> {
    let mut channel = open(c, id, key, ASK_STOP, question, &[], limits)?;
    channel.limit(limits.beat)?;
    let msg = Zeroizing::new(channel.recv()?);
    match msg.as_slice() {
        [MSG_STOPPED] => Ok(Told::End(End::Stopped)),
        other => refusal(other),
    }
}

/// Відповіді без тексту; все інше — порушення протоколу.
fn refusal(msg: &[u8]) -> Result<Told, Error> {
    match msg {
        [MSG_REVOKED] => Ok(Told::Revoked),
        [MSG_OFF] => Ok(Told::Off),
        [MSG_NO_ANSWER] => Ok(Told::Silent),
        [MSG_MISSING] => Ok(Told::Missing),
        _ => Err(Error::Protocol),
    }
}

/// Рукостискання, перший кадр і тіло.
fn open<'a, C: Conn>(
    c: &'a mut C,
    id: &Id,
    key: &Secret,
    kind: u8,
    question: &Id,
    body: &[u8],
    limits: &Limits,
) -> Result<Channel<'a, C>, Error> {
    let len = u32::try_from(body.len()).map_err(|_| Error::TooLarge)?;
    let mut head = vec![MSG_ASK, kind];
    head.extend_from_slice(question);
    head.extend_from_slice(&len.to_be_bytes());

    c.limit(limits.hello)?;
    let intro = hello(KIND_SESSION, id);
    write_frame(c, &intro)?;
    let mut channel = Channel::initiate(c, key, &intro)?;
    channel.limit(limits.session)?;
    // Короткий перший кадр, як у `send_change`: до нього діє строк `hello`.
    channel.send(&head)?;
    for part in body.chunks(MAX_PLAIN) {
        channel.send(part)?;
    }
    Ok(channel)
}

/// Приймає кроки, доки не прийде кінець чи відмова.
fn listen<C: Conn>(
    channel: &mut Channel<'_, C>,
    mut each: impl FnMut(Shown<'_>),
    limits: &Limits,
) -> Result<Told, Error> {
    // Місце виділене одразу: рядок, що росте, лишав би незатерті копії.
    let mut text = Zeroizing::new(String::with_capacity(MAX_SHOWN));
    let mut looks: Option<String> = None;
    let mut chat: Option<String> = None;
    loop {
        channel.limit(limits.beat)?;
        let msg = Zeroizing::new(channel.recv()?);
        let json = match msg.split_first() {
            Some((&MSG_STEP, json)) => json,
            _ => return refusal(&msg),
        };
        let step: Step = serde_json::from_slice(json).map_err(|_| Error::Protocol)?;
        let add = Zeroizing::new(step.add);
        if !text.is_char_boundary(step.keep) {
            return Err(Error::Protocol);
        }
        if step.keep.saturating_add(add.len()) > MAX_SHOWN {
            return Err(Error::TooLarge);
        }
        let fine = |l: &str| l.chars().count() <= MAX_LOOKS && !l.chars().any(forbidden);
        if !step.chat.as_deref().is_none_or(is_chat) || !step.looks.as_deref().is_none_or(fine) {
            return Err(Error::Protocol);
        }
        let end = step.end.map(WireEnd::read).transpose()?;
        let changed =
            step.keep < text.len() || !add.is_empty() || step.looks != looks || step.chat != chat;
        text.truncate(step.keep);
        text.push_str(&add);
        looks = step.looks;
        chat = step.chat;
        if changed {
            each(Shown {
                text: &text,
                looks: looks.as_deref(),
                chat: chat.as_deref(),
            });
        }
        // Після `each`: підтвердження означає «показано», а не «дійшло».
        let seen = channel.send(&[MSG_SEEN]);
        if let Some(end) = end {
            // Відповідь уже ціла: те, що підтвердження не пішло, її не псує.
            return Ok(Told::End(end));
        }
        seen?;
    }
}
