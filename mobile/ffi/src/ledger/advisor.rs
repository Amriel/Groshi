//! Вкладка «Порадник»: ліміти, готові питання й розмови з Mac.

use phone_core::{Advisor, Chat, Said};

use super::Ledger;
use crate::markup::{self, TextBlock};
use crate::money::Phrase;
use crate::when::{plural, Date};

#[derive(uniffi::Record, Default)]
pub struct AdvisorView {
    /// `false` — питання з iPhone вимкнені, решта порожня.
    pub allowed: bool,
    pub who: String,
    /// «Назви приховано».
    pub hidden: bool,
    pub limits: Vec<LimitView>,
    /// Чому зараз спитати не можна.
    pub blocked: Option<String>,
    pub suggest: Vec<SuggestView>,
    pub chats: Vec<ChatRow>,
    /// «Ще 3 давніші розмови — на Mac».
    pub older: Option<String>,
}

#[derive(uniffi::Record)]
pub struct LimitView {
    pub text: String,
    pub alarm: bool,
}

#[derive(uniffi::Record)]
pub struct SuggestView {
    pub title: String,
    pub text: String,
}

#[derive(uniffi::Record)]
pub struct ChatRow {
    pub id: String,
    pub title: Phrase,
    /// «сьогодні · 4 повідомлення · з iPhone».
    pub sub: String,
    /// Mac саме відповідає в ній.
    pub live: bool,
}

#[derive(uniffi::Record)]
pub struct ChatView {
    pub title: Phrase,
    pub sub: String,
    /// Номер питання, на яке Mac саме відповідає: його `follow`.
    pub live: Option<String>,
    /// Без недописаної відповіді, коли є `live`.
    pub msgs: Vec<SaidView>,
    /// Недописана відповідь на час знімка.
    pub tail: Vec<TextBlock>,
}

#[derive(uniffi::Record)]
pub struct SaidView {
    pub mine: bool,
    pub body: Vec<TextBlock>,
    pub note: Option<Phrase>,
    pub error: Option<Phrase>,
}

// Вручну: всередині назви й тексти розмов.
macro_rules! opaque {
    ($($name:ident)*) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($name), "(…)"))
            }
        }
    )*};
}
opaque!(AdvisorView LimitView SuggestView ChatRow ChatView SaidView);

/// `None` у дозволеного — Mac розмов ще не передав.
fn advisor(l: &Ledger) -> Option<&Advisor> {
    l.snap.advisor.as_ref().filter(|_| l.snap.can_ask)
}

fn day(l: &Ledger, at: i64, now: i64) -> String {
    let today = Date::at(now, l.snap.utc_min);
    let date = Date::at(at, l.snap.utc_min);
    match today.days() - date.days() {
        // Годинник Mac буває попереду, і опівночі це вже «завтра».
        i64::MIN..=0 => "сьогодні".into(),
        1 => "вчора".into(),
        _ => date.day_month(today),
    }
}

fn row(l: &Ledger, c: &Chat, now: i64) -> ChatRow {
    let n = c.msgs.len() as u64;
    let word = plural(n, "повідомлення", "повідомлення", "повідомлень");
    let mut sub = format!("{} · {n} {word}", day(l, c.at, now));
    if c.phone {
        sub.push_str(" · з iPhone");
    }
    if c.who.starts_with("LM Studio") {
        sub.push_str(" · локально на Mac");
    }
    ChatRow {
        id: c.id.clone(),
        title: markup::phrase(&c.title),
        sub,
        live: c.live.is_some(),
    }
}

pub(crate) fn build(l: &Ledger, now: i64) -> AdvisorView {
    if !l.snap.can_ask {
        return AdvisorView::default();
    }
    let Some(a) = advisor(l) else {
        return AdvisorView {
            allowed: true,
            blocked: Some("Mac ще не передав розмов. Оновіть дані".into()),
            ..AdvisorView::default()
        };
    };
    let older = u64::from(a.older);
    let word = plural(
        older,
        "давніша розмова",
        "давніші розмови",
        "давніших розмов",
    );
    AdvisorView {
        allowed: true,
        who: a.who.clone(),
        hidden: a.hidden,
        limits: a
            .limits
            .iter()
            .filter(|x| x.until.is_none_or(|until| until > now))
            .map(|x| LimitView {
                text: x.text.clone(),
                alarm: x.alarm,
            })
            .collect(),
        blocked: a.blocked.clone(),
        suggest: a
            .suggest
            .iter()
            .map(|s| SuggestView {
                title: s.title.clone(),
                text: s.text.clone(),
            })
            .collect(),
        chats: a.chats.iter().map(|c| row(l, c, now)).collect(),
        older: (older > 0).then(|| format!("Ще {older} {word} — на Mac")),
    }
}

fn said(s: &Said) -> SaidView {
    SaidView {
        mine: s.mine,
        body: if s.mine {
            markup::plain(&s.text)
        } else {
            markup::blocks(&s.text)
        },
        note: s.note.as_deref().map(markup::phrase),
        error: s.error.as_deref().map(markup::phrase),
    }
}

pub(crate) fn chat(l: &Ledger, id: &str) -> Option<ChatView> {
    let c = advisor(l)?.chats.iter().find(|c| c.id == id)?;
    let mut msgs = c.msgs.as_slice();
    let mut tail = Vec::new();
    if c.live.is_some() {
        if let Some((last, before)) = msgs.split_last().filter(|(last, _)| !last.mine) {
            tail = markup::blocks(&last.text);
            msgs = before;
        }
    }
    // Спершу приховане: довга назва моделі виштовхувала б його за край.
    let mut sub = c.who.clone();
    if c.hidden {
        sub.insert_str(0, "Назви приховано · ");
    }
    Some(ChatView {
        title: markup::phrase(&c.title),
        sub,
        live: c.live.clone(),
        msgs: msgs.iter().map(said).collect(),
        tail,
    })
}
