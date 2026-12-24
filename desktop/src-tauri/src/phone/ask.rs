//! Питання «Порадникові» з телефона: від події вебвʼю до останнього слова
//! відповіді. Лише в памʼяті; без Tauri й Keychain, щоб перевірити окремо.
//!
//! Відповідь не належить зʼєднанню: телефон може замкнутися чи загубити мережу
//! посеред неї, а тоді прийти за тим самим номером. Замок тут власний і
//! короткий: під ним нічого не кличуть.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use phone_core::{End, Id, Look, Progress};
use zeroize::Zeroizing;

/// Стільки останніх питань памʼятаємо. Досить двох: «Порадник» відповідає на
/// одне, а телефон міг щойно поставити наступне. Старіші є в розмовах.
const KEEP: usize = 4;

enum Stage {
    /// Вебвʼю ще не озвалося; строк — коли сказати, що й не озветься.
    Waiting(Instant),
    Live,
    Ended,
}

struct Entry {
    id: Id,
    n: u64,
    stage: Stage,
    now: Progress,
}

#[derive(Default)]
struct Inner {
    last: u64,
    /// Росте, коли тих, хто чекає, треба розбудити без новин.
    cuts: u64,
    entries: Vec<Entry>,
}

impl Inner {
    fn of(&self, id: &Id) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == *id)
    }
}

#[derive(Default)]
pub struct Asks {
    inner: Mutex<Inner>,
    news: Condvar,
}

/// Те, що сказало вебвʼю: щоразу весь стан, а не приріст.
pub struct Said {
    pub chat: Option<String>,
    pub text: Zeroizing<String>,
    pub looks: Option<String>,
    pub end: Option<End>,
}

impl Asks {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Номер, з яким передати питання вебвʼю. `None` — передавати не треба: на це
    /// саме питання воно вже відповідає чи відповіло, телефон лише повернувся.
    pub fn open(&self, id: &Id, deadline: Instant) -> Option<u64> {
        let mut s = self.lock();
        if let Some(e) = s.of(id) {
            match e.stage {
                Stage::Waiting(until) if Instant::now() >= until => {}
                _ => return None,
            }
        }
        s.last += 1;
        let n = s.last;
        s.entries.retain(|e| e.id != *id);
        if s.entries.len() >= KEEP {
            // Найстаріше з тих, що вже скінчились; решта ще комусь потрібна.
            let at = s.entries.iter().position(|e| matches!(e.stage, Stage::Ended));
            s.entries.remove(at.unwrap_or(0));
        }
        s.entries.push(Entry {
            id: *id,
            n,
            stage: Stage::Waiting(deadline),
            now: Progress {
                version: 0,
                chat: None,
                text: Zeroizing::default(),
                looks: None,
                end: None,
            },
        });
        self.news.notify_all();
        Some(n)
    }

    /// `false` — такого питання вже немає або на нього вже відповіли.
    pub fn say(&self, n: u64, said: Said) -> bool {
        let mut s = self.lock();
        let Some(e) = s.entries.iter_mut().find(|e| e.n == n) else {
            return false;
        };
        if matches!(e.stage, Stage::Ended) {
            return false;
        }
        e.stage = if said.end.is_some() {
            Stage::Ended
        } else {
            Stage::Live
        };
        e.now = Progress {
            version: e.now.version + 1,
            chat: said.chat,
            text: said.text,
            looks: said.looks,
            end: said.end,
        };
        self.news.notify_all();
        true
    }

    /// Чекає новин не довше за `limit`. `gap` — скільки збирати дрібні частини в
    /// одну: модель пише по слову, і кожне слово окремим кроком будило б телефон
    /// десятки разів на секунду. Кінець не чекає.
    pub fn watch(&self, id: &Id, seen: u64, limit: Duration, gap: Duration) -> Look {
        let fresh = |s: &Inner| s.of(id).is_none_or(|e| e.now.version > seen);
        let s = self.lock();
        let cuts = s.cuts;
        // Не довше, ніж до строку мовчання: інакше про нього сказали б пізніше.
        let limit = match s.of(id).map(|e| &e.stage) {
            Some(Stage::Waiting(until)) => {
                limit.min(until.saturating_duration_since(Instant::now()))
            }
            _ => limit,
        };
        let (s, _) = self
            .news
            .wait_timeout_while(s, limit, |s| !fresh(s) && s.cuts == cuts)
            .unwrap_or_else(PoisonError::into_inner);
        let s = if s.of(id).is_some_and(|e| e.now.version > seen) {
            self.news
                .wait_timeout_while(s, gap, |s| {
                    s.cuts == cuts && s.of(id).is_some_and(|e| e.now.end.is_none())
                })
                .unwrap_or_else(PoisonError::into_inner)
                .0
        } else {
            s
        };
        match s.of(id) {
            None => Look::Missing,
            Some(e) if e.now.version > seen => Look::News(e.now.clone()),
            Some(Entry {
                stage: Stage::Waiting(until),
                ..
            }) if Instant::now() >= *until => Look::Silent,
            Some(_) => Look::Same,
        }
    }

    /// `None` — такого питання немає; інакше чи воно ще триває.
    pub fn runs(&self, id: &Id) -> Option<bool> {
        self.lock()
            .of(id)
            .map(|e| !matches!(e.stage, Stage::Ended))
    }

    /// Чи відповідає «Порадник» зараз комусь із телефона.
    pub fn busy(&self) -> bool {
        self.lock()
            .entries
            .iter()
            .any(|e| !matches!(e.stage, Stage::Ended))
    }

    /// Забуває все: дозвіл, доступ чи телефон зникли, або вікно завантажилося
    /// наново й про початі відповіді вже не знає.
    pub fn clear(&self) {
        let mut s = self.lock();
        s.cuts += 1;
        s.entries.clear();
        self.news.notify_all();
    }

    /// Будить тих, хто чекає, нічого не забуваючи: слухача вже немає, але
    /// телефон повернеться за тією самою відповіддю.
    pub fn nudge(&self) {
        self.lock().cuts += 1;
        self.news.notify_all();
    }
}

/// Чим скінчилося, словами вебвʼю. Незнайоме слово — теж кінець: інакше телефон
/// чекав би на нього без строку.
pub fn end(kind: &str, why: Option<String>) -> End {
    let why = why.unwrap_or_default();
    match kind {
        "done" => End::Done,
        "stopped" => End::Stopped,
        "refused" => End::Refused(why),
        _ => End::Failed(why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    const LONG: Duration = Duration::from_secs(5);
    const SHORT: Duration = Duration::from_millis(30);
    const NOW: Duration = Duration::ZERO;

    fn later() -> Instant {
        Instant::now() + LONG
    }

    fn said(text: &str, end: Option<End>) -> Said {
        Said {
            chat: Some("adv1".into()),
            text: Zeroizing::new(text.into()),
            looks: None,
            end,
        }
    }

    fn text(look: Look) -> (u64, String, bool) {
        match look {
            Look::News(p) => (p.version, p.text.to_string(), p.end.is_some()),
            Look::Same => panic!("немає новин"),
            Look::Silent => panic!("мовчання"),
            Look::Missing => panic!("немає питання"),
            Look::Off => panic!("вимкнено"),
        }
    }

    #[test]
    fn a_question_goes_to_the_window_once_and_a_returning_phone_reads_the_same_answer() {
        let asks = Asks::default();
        let n = asks.open(&[1; 16], later()).unwrap();
        assert_eq!(asks.open(&[1; 16], later()), None, "ще чекає");
        assert!(asks.say(n, said("Стан", None)));
        assert_eq!(asks.open(&[1; 16], later()), None, "уже відповідає");
        assert_eq!(text(asks.watch(&[1; 16], 0, LONG, NOW)), (1, "Стан".into(), false));
        assert!(matches!(asks.watch(&[1; 16], 1, SHORT, NOW), Look::Same));
        assert!(asks.say(n, said("Стан добрий", Some(End::Done))));
        assert!(!asks.say(n, said("запізніле", None)), "кінець — останнє слово");
        assert_eq!(asks.open(&[1; 16], later()), None, "уже відповіло");
        assert_eq!(
            text(asks.watch(&[1; 16], 0, LONG, LONG)),
            (2, "Стан добрий".into(), true)
        );
        assert_eq!((asks.runs(&[1; 16]), asks.busy()), (Some(false), false));
    }

    #[test]
    fn a_silent_window_is_reported_at_the_deadline_and_the_same_question_may_be_sent_again() {
        let asks = Asks::default();
        let n = asks.open(&[1; 16], Instant::now() + SHORT).unwrap();
        let started = Instant::now();
        assert!(matches!(asks.watch(&[1; 16], 0, LONG, NOW), Look::Silent));
        assert!(started.elapsed() < LONG);
        let again = asks.open(&[1; 16], later()).unwrap();
        assert!(again > n);
        assert!(!asks.say(n, said("на старий номер", None)));
        assert!(asks.say(again, said("на новий", None)));
    }

    #[test]
    fn small_parts_are_gathered_but_the_end_does_not_wait() {
        let asks = Arc::new(Asks::default());
        let n = asks.open(&[1; 16], later()).unwrap();
        asks.say(n, said("а", None));
        let writer = {
            let asks = asks.clone();
            thread::spawn(move || {
                thread::sleep(SHORT);
                asks.say(n, said("а б", None));
                thread::sleep(SHORT);
                asks.say(n, said("а б в", Some(End::Done)));
            })
        };
        let started = Instant::now();
        assert_eq!(
            text(asks.watch(&[1; 16], 0, LONG, LONG)),
            (3, "а б в".into(), true)
        );
        assert!(started.elapsed() < LONG);
        writer.join().unwrap();
    }

    #[test]
    fn clearing_forgets_and_nudging_only_wakes() {
        for clear in [true, false] {
            let asks = Arc::new(Asks::default());
            let n = asks.open(&[1; 16], later()).unwrap();
            asks.say(n, said("а", None));
            let reader = {
                let asks = asks.clone();
                thread::spawn(move || {
                    let started = Instant::now();
                    let got = asks.watch(&[1; 16], 1, LONG, NOW);
                    (matches!(got, Look::Missing), started.elapsed())
                })
            };
            thread::sleep(SHORT);
            if clear {
                asks.clear();
            } else {
                asks.nudge();
            }
            let (missing, waited) = reader.join().unwrap();
            assert_eq!(missing, clear);
            assert!(waited < LONG);
            assert_eq!(asks.busy(), !clear);
        }
    }

    #[test]
    fn only_a_few_questions_are_kept_and_the_running_one_is_not_dropped_first() {
        let asks = Asks::default();
        let running = asks.open(&[0; 16], later()).unwrap();
        asks.say(running, said("пишу", None));
        for i in 1..=10 {
            let n = asks.open(&[i; 16], later()).unwrap();
            asks.say(n, said("", Some(End::Refused("зайнято".into()))));
        }
        assert_eq!(asks.runs(&[0; 16]), Some(true));
        assert_eq!(asks.runs(&[1; 16]), None);
        assert_eq!(asks.runs(&[10; 16]), Some(false));
        assert_eq!(asks.lock().entries.len(), KEEP);
    }

    #[test]
    fn an_unknown_ending_still_ends() {
        assert!(end("done", None) == End::Done);
        assert!(end("stopped", None) == End::Stopped);
        assert!(end("refused", Some("зайнято".into())) == End::Refused("зайнято".into()));
        assert!(end("щось", None) == End::Failed(String::new()));
    }
}
