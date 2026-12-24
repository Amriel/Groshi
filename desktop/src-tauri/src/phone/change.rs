//! Одна команда зміни з телефона: від події вебвʼю до відповіді. Без Tauri й
//! Keychain, щоб перевірити окремо.
//!
//! Чекає → пише → готово. Замок тут власний і короткий: під ним нічого не
//! кличуть, тож братися за нього можна звідки завгодно.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use phone_core::{Outcome, Receipt, Refusal, MAX_CHANGE, MAX_DOC};
use serde_json::Value;
use zeroize::Zeroizing;

/// Право, з яким прийшла команда: у мить запису воно має бути тим самим.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Right {
    pub epoch: u64,
    pub revokes: u64,
}

enum Stage {
    Waiting,
    /// `left` — телефон не дочекався: результат уже нікому віддавати, але місце
    /// зайняте, доки запис не скінчиться.
    Writing {
        left: bool,
    },
    Done(Outcome),
}

struct Command {
    n: u64,
    right: Right,
    deadline: Instant,
    stage: Stage,
}

#[derive(Default)]
struct Inner {
    last: u64,
    /// Росте з кожним перериванням: хто чекає на чергу, має здатися.
    cuts: u64,
    command: Option<Command>,
}

impl Inner {
    fn of(&mut self, n: u64) -> Option<&mut Command> {
        self.command.as_mut().filter(|c| c.n == n)
    }

    /// Команда, яку ще можна почати чи відхилити: прострочена вже скасована,
    /// навіть якщо той, хто чекає, ще не прокинувся.
    fn waiting(&mut self, n: u64) -> Option<&mut Command> {
        self.of(n)
            .filter(|c| matches!(c.stage, Stage::Waiting) && Instant::now() < c.deadline)
    }
}

#[derive(Default)]
pub struct Desk {
    inner: Mutex<Inner>,
    news: Condvar,
}

impl Desk {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sleep<'a>(&self, s: MutexGuard<'a, Inner>, until: Instant) -> MutexGuard<'a, Inner> {
        self.news
            .wait_timeout(s, until.saturating_duration_since(Instant::now()))
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }

    /// Займає місце, дочекавшись попередньої команди; `None` — не дочекалася.
    pub fn enter(&self, right: Right, deadline: Instant) -> Option<u64> {
        let mut s = self.lock();
        let cuts = s.cuts;
        loop {
            if s.cuts != cuts || Instant::now() >= deadline {
                return None;
            }
            if s.command.is_none() {
                break;
            }
            s = self.sleep(s, deadline);
        }
        s.last += 1;
        let n = s.last;
        s.command = Some(Command {
            n,
            right,
            deadline,
            stage: Stage::Waiting,
        });
        Some(n)
    }

    /// Звільняє місце команди, про яку вебвʼю так і не почув.
    pub fn leave(&self, n: u64) {
        let mut s = self.lock();
        if s.of(n).is_some() {
            s.command = None;
            self.news.notify_all();
        }
    }

    /// Чекає на відповідь. Строк минув, а запис не починався — команду
    /// скасовано; запис уже йде — ще `late`, тоді «невідомо».
    pub fn wait(&self, n: u64, late: Duration) -> Outcome {
        let mut s = self.lock();
        loop {
            let Some(command) = s.of(n) else {
                return Outcome::NoAnswer;
            };
            let deadline = command.deadline;
            let until = match &mut command.stage {
                Stage::Done(_) => break,
                Stage::Waiting if Instant::now() >= deadline => {
                    s.command = None;
                    self.news.notify_all();
                    return Outcome::Refused(Refusal::NotReady);
                }
                Stage::Waiting => deadline,
                Stage::Writing { left } => {
                    let last = deadline.checked_add(late).unwrap_or(deadline);
                    if Instant::now() >= last {
                        *left = true;
                        return Outcome::NoAnswer;
                    }
                    // До строку прокидаємося на ньому, далі — на останньому.
                    if Instant::now() < deadline {
                        deadline
                    } else {
                        last
                    }
                }
            };
            s = self.sleep(s, until);
        }
        let got = s.command.take();
        self.news.notify_all();
        match got.map(|c| c.stage) {
            Some(Stage::Done(outcome)) => outcome,
            _ => Outcome::NoAnswer,
        }
    }

    /// Чекає → пише. `None` — чужа, повторна чи прострочена: писати не можна.
    pub fn start(&self, n: u64) -> Option<Right> {
        let mut s = self.lock();
        let command = s.waiting(n)?;
        command.stage = Stage::Writing { left: false };
        Some(command.right)
    }

    /// Пише → готово.
    pub fn finish(&self, n: u64, outcome: Outcome) {
        let mut s = self.lock();
        let Some(command) = s.of(n) else { return };
        match command.stage {
            Stage::Writing { left: false } => command.stage = Stage::Done(outcome),
            Stage::Writing { left: true } => s.command = None,
            _ => return,
        }
        self.news.notify_all();
    }

    /// Вебвʼю відмовив, нічого не записуючи.
    pub fn refuse(&self, n: u64, refusal: Refusal) -> bool {
        let mut s = self.lock();
        let Some(command) = s.waiting(n) else {
            return false;
        };
        command.stage = Stage::Done(Outcome::Refused(refusal));
        self.news.notify_all();
        true
    }

    /// Доступ, телефон чи дозвіл зникли: чекати більше нема чого. Запис, що вже
    /// йде, не чіпаємо.
    pub fn interrupt(&self) {
        let mut s = self.lock();
        s.cuts += 1;
        if let Some(command) = &mut s.command {
            if matches!(command.stage, Stage::Waiting) {
                command.stage = Stage::Done(Outcome::Off);
            }
        }
        self.news.notify_all();
    }
}

/// Відповідь вебвʼю про вдалу зміну. Перевіряється до запису: інакше зміна лягла
/// б на диск, а телефон дістав би помилку замість завеликої відповіді.
pub fn done(receipt: Value, doc: Option<Zeroizing<Vec<u8>>>) -> Option<Outcome> {
    // serde прийняв би й масив, а квитанція — це обʼєкт.
    if !receipt.is_object() || doc.as_ref().is_some_and(|d| d.len() > MAX_DOC) {
        return None;
    }
    let receipt: Receipt = serde_json::from_value(receipt).ok()?;
    if serde_json::to_vec(&receipt).ok()?.len() > MAX_CHANGE {
        return None;
    }
    Some(Outcome::Done { receipt, doc })
}

/// Відмова вебвʼю словами протоколу. Незнайоме чи те, що не лізе на дріт, стає
/// «не готовий», а не обриває відповідь.
pub fn refusal(code: &str, why: Option<&str>) -> Refusal {
    let why = why.unwrap_or_default().to_string();
    let refusal = match code {
        "changed" => Refusal::Changed,
        "number_taken" => Refusal::NumberTaken(why),
        "missing" => Refusal::Missing,
        "invalid" => Refusal::Invalid(why),
        "not_saved" => Refusal::NotSaved,
        _ => Refusal::NotReady,
    };
    if refusal.check() {
        refusal
    } else {
        Refusal::NotReady
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;
    use std::thread;

    const RIGHT: Right = Right {
        epoch: 1,
        revokes: 2,
    };
    const LONG: Duration = Duration::from_secs(60);

    fn soon(d: Duration) -> Instant {
        Instant::now() + d
    }

    fn not_ready(o: Outcome) -> bool {
        o == Outcome::Refused(Refusal::NotReady)
    }

    #[test]
    fn waiting_writing_done_and_the_place_is_free_again() {
        let desk = Desk::default();
        let n = desk.enter(RIGHT, soon(LONG)).unwrap();
        assert_eq!(desk.start(n + 1), None, "чужий номер");
        assert_eq!(desk.start(n), Some(RIGHT));
        assert_eq!(desk.start(n), None, "повтор");
        assert!(!desk.refuse(n, Refusal::Changed), "уже пишеться");
        desk.finish(n, Outcome::Off);
        assert_eq!(desk.wait(n, LONG), Outcome::Off);
        assert_eq!(desk.start(n), None);
        let next = desk.enter(RIGHT, soon(LONG)).unwrap();
        assert_ne!(next, n);
    }

    #[test]
    fn a_refusal_reaches_the_waiter_and_nothing_can_start_after_it() {
        let desk = Desk::default();
        let n = desk.enter(RIGHT, soon(LONG)).unwrap();
        assert!(!desk.refuse(n + 1, Refusal::Changed));
        assert!(desk.refuse(n, Refusal::Missing));
        assert_eq!(desk.start(n), None);
        assert_eq!(desk.wait(n, LONG), Outcome::Refused(Refusal::Missing));
    }

    #[test]
    fn past_the_deadline_the_command_is_cancelled_even_before_the_waiter_wakes() {
        let desk = Desk::default();
        let n = desk.enter(RIGHT, soon(Duration::from_millis(200))).unwrap();
        thread::sleep(Duration::from_millis(250));
        assert_eq!(desk.start(n), None);
        assert!(!desk.refuse(n, Refusal::Changed));
        assert!(not_ready(desk.wait(n, LONG)));
        assert_eq!(desk.enter(RIGHT, Instant::now()), None, "строк минув");
        assert!(desk.enter(RIGHT, soon(LONG)).is_some());
    }

    #[test]
    fn a_write_longer_than_both_limits_gives_no_answer_and_holds_the_place() {
        let desk = Desk::default();
        let n = desk.enter(RIGHT, soon(Duration::from_millis(500))).unwrap();
        desk.start(n).unwrap();
        assert_eq!(desk.wait(n, Duration::from_millis(20)), Outcome::NoAnswer);
        assert_eq!(desk.enter(RIGHT, soon(Duration::from_millis(30))), None);
        desk.finish(n, Outcome::Off);
        assert!(desk.enter(RIGHT, soon(LONG)).is_some());
    }

    #[test]
    fn a_write_that_ends_in_the_late_window_is_answered() {
        let desk = Arc::new(Desk::default());
        let n = desk
            .enter(RIGHT, soon(Duration::from_millis(1000)))
            .unwrap();
        desk.start(n).unwrap();
        let writer = {
            let desk = desk.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(1100));
                desk.finish(n, Outcome::Revoked);
            })
        };
        assert_eq!(desk.wait(n, LONG), Outcome::Revoked);
        writer.join().unwrap();
    }

    #[test]
    fn a_second_command_waits_for_the_first() {
        let desk = Arc::new(Desk::default());
        let n = desk.enter(RIGHT, soon(LONG)).unwrap();
        let second = {
            let desk = desk.clone();
            thread::spawn(move || desk.enter(RIGHT, soon(LONG)))
        };
        thread::sleep(Duration::from_millis(50));
        assert!(!second.is_finished());
        desk.leave(n);
        assert_eq!(second.join().unwrap(), Some(n + 1));
    }

    #[test]
    fn an_interruption_ends_both_the_waiting_and_the_queued_one_but_not_a_write() {
        let desk = Arc::new(Desk::default());
        let n = desk.enter(RIGHT, soon(LONG)).unwrap();
        let queued = {
            let desk = desk.clone();
            thread::spawn(move || desk.enter(RIGHT, soon(LONG)))
        };
        // Переривання має застати другу вже в черзі: повторюємо, доки не вийде.
        while !queued.is_finished() {
            desk.interrupt();
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(queued.join().unwrap(), None);
        assert_eq!(desk.start(n), None);
        assert_eq!(desk.wait(n, LONG), Outcome::Off);

        let n = desk.enter(RIGHT, soon(LONG)).unwrap();
        desk.start(n).unwrap();
        desk.interrupt();
        desk.finish(n, Outcome::Revoked);
        assert_eq!(desk.wait(n, LONG), Outcome::Revoked);
    }

    #[test]
    fn the_answer_of_the_webview_must_fit_the_wire() {
        let doc = |len| Some(Zeroizing::new(vec![b'x'; len]));
        match done(json!({"invoice": "7", "usd": 1.5}), doc(MAX_DOC)) {
            Some(Outcome::Done { receipt, doc }) => {
                assert_eq!(receipt.invoice.as_deref(), Some("7"));
                assert_eq!(receipt.usd, Some(1.5));
                assert_eq!(doc.map(|d| d.len()), Some(MAX_DOC));
            }
            other => panic!("{other:?}"),
        }
        assert!(done(json!({}), None).is_some());
        assert!(done(json!({}), doc(MAX_DOC + 1)).is_none());
        assert!(done(json!({"invoice": "x".repeat(MAX_CHANGE)}), None).is_none());
        for bad in [json!(null), json!([]), json!("x"), json!({"usd": "1"})] {
            assert!(done(bad.clone(), None).is_none(), "{bad}");
        }
    }

    #[test]
    fn refusals_from_the_webview() {
        let why = Some("rows.rate");
        assert_eq!(refusal("changed", why), Refusal::Changed);
        assert_eq!(refusal("missing", None), Refusal::Missing);
        assert_eq!(refusal("not_saved", None), Refusal::NotSaved);
        assert_eq!(refusal("not_ready", None), Refusal::NotReady);
        assert_eq!(refusal("інше", None), Refusal::NotReady);
        assert_eq!(
            refusal("number_taken", Some("8")),
            Refusal::NumberTaken("8".into())
        );
        assert_eq!(
            refusal("invalid", why),
            Refusal::Invalid("rows.rate".into())
        );
        let fits = "x".repeat(200);
        assert_eq!(
            refusal("invalid", Some(&fits)),
            Refusal::Invalid(fits.clone())
        );
        for bad in [
            "x".repeat(201),
            "я".repeat(101),
            "a\nb".into(),
            "\u{202e}".into(),
        ] {
            assert_eq!(refusal("invalid", Some(&bad)), Refusal::NotReady);
            assert_eq!(refusal("number_taken", Some(&bad)), Refusal::NotReady);
        }
    }
}
