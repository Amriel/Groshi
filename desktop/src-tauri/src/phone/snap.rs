//! Останній знімок для телефона. Лише в памʼяті: ні на диск, ні в журнал.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use phone_core::{prepare, Allow, Prepared, SnapshotFor, SNAP_V};

/// Доки прохання без відповіді молодше за це, нове не надсилається.
const REASK: Duration = Duration::from_secs(3);

/// Чому свіжого знімка немає.
#[derive(Clone, Debug, PartialEq)]
pub enum Silent {
    Fx,
    Broken,
    NoAnswer,
    /// Лише текст помилки phone-core: він не цитує значень.
    Bad(String),
}

struct State {
    /// Номер останнього прохання.
    asked: u64,
    asked_at: Option<Instant>,
    /// Найбільший номер, на який прийшла відповідь, добра чи ні.
    answered: u64,
    /// Номер прохання, відповіддю на яке є `last`.
    good: u64,
    /// Нинішні дозволи (з Keychain).
    allow: Allow,
    /// Знімок, коли отриманий і з якими дозволами складений.
    last: Option<(Prepared, i64, Allow)>,
    why: Option<Silent>,
}

pub struct Snap {
    state: Mutex<State>,
    news: Condvar,
    reask: Duration,
    clock: fn() -> i64,
}

impl Snap {
    pub fn new() -> Self {
        Snap {
            state: Mutex::new(State {
                asked: 0,
                asked_at: None,
                answered: 0,
                good: 0,
                allow: Allow::default(),
                last: None,
                why: None,
            }),
            news: Condvar::new(),
            reask: REASK,
            clock: crate::now,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Номер прохання. `send` кличеться лише для нового: двоє, що чекають
    /// разом, не мають змушувати вебвʼю рахувати двічі. Саме аргументом, щоб
    /// той, хто просить, не міг забути про подію чи надіслати зайву.
    pub fn ask(&self, send: impl FnOnce(u64)) -> u64 {
        let n = {
            let mut s = self.lock();
            let waiting =
                s.asked > s.answered && s.asked_at.is_some_and(|at| at.elapsed() < self.reask);
            if waiting {
                return s.asked;
            }
            s.asked += 1;
            s.asked_at = Some(Instant::now());
            s.asked
        };
        // Замок уже відпущено: відповідь може прийти одразу з іншого потоку.
        send(n);
        n
    }

    /// Дані щойно змінено: прохання, надіслане раніше, вебвʼю могло вже рахувати
    /// зі старого, тож наступний телефон має просити заново, а не чекати на нього.
    pub fn moved(&self) {
        self.lock().asked_at = None;
    }

    /// Дозволи, які підуть у наступний знімок. Складений з іншими більше не
    /// віддається: телефон показував би кнопки, яких Mac уже не виконує, а після
    /// заборони питань отримав би ще й розмови з «Порадником».
    pub fn permit(&self, allow: Allow) {
        self.lock().allow = allow;
    }

    pub fn answer(&self, n: u64, got: Result<&str, Silent>) {
        let now = (self.clock)();
        let allow = self.lock().allow;
        // Перевірка й маскування мегабайтів — поза замком.
        let got =
            got.and_then(|json| prepare(json, now, allow).map_err(|e| Silent::Bad(e.to_string())));
        let mut s = self.lock();
        // Запізніла стара відповідь не має затерти новішу.
        if n <= s.answered || n > s.asked {
            return;
        }
        s.answered = n;
        match got {
            Ok(snapshot) => {
                s.good = n;
                s.last = Some((snapshot, now, allow));
                s.why = None;
            }
            Err(why) => s.why = Some(why),
        }
        self.news.notify_all();
    }

    pub fn wait(&self, n: u64, limit: Duration) -> SnapshotFor {
        let (mut s, _) = self
            .news
            .wait_timeout_while(self.lock(), limit, |s| s.answered < n)
            .unwrap_or_else(PoisonError::into_inner);
        if s.answered < n {
            s.why = Some(Silent::NoAnswer);
        }
        match &s.last {
            Some((snapshot, _, allow)) if *allow == s.allow => SnapshotFor::Ready {
                snapshot: snapshot.clone(),
                stale: s.good < n,
            },
            _ => SnapshotFor::NotReady,
        }
    }

    /// Відповідь на запит телефона. Чужій версії схеми нема чого чекати.
    pub fn serve(&self, version: u16, limit: Duration, send: impl FnOnce(u64)) -> SnapshotFor {
        if version != SNAP_V {
            return SnapshotFor::Unsupported;
        }
        let n = self.ask(send);
        self.wait(n, limit)
    }

    /// Для екрана: коли отримано останній добрий знімок і чому немає новішого.
    pub fn note(&self) -> (Option<i64>, Option<Silent>) {
        let s = self.lock();
        (s.last.as_ref().map(|(_, at, _)| *at), s.why.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};
    use std::thread;

    const DEMO: &str = include_str!("../../../../phone-core/tests/demo.json");
    const LONG: Duration = Duration::from_secs(20);
    const SHORT: Duration = Duration::from_millis(5);

    // Година після `made_at` демо-знімка: годинник тестів не залежить від справжнього.
    fn demo_now() -> i64 {
        let v: serde_json::Value = serde_json::from_str(DEMO).unwrap();
        v["made_at"].as_i64().unwrap() + 3600
    }

    fn snap(reask: Duration) -> Snap {
        let mut s = Snap::new();
        s.reask = reask;
        s.clock = demo_now;
        s
    }

    /// Той самий демо-знімок з іншим капіталом, щоб відрізняти старий від нового.
    fn demo(total: u32) -> String {
        let mut v: serde_json::Value = serde_json::from_str(DEMO).unwrap();
        v["capital"]["total"] = total.into();
        v.to_string()
    }

    fn ready(got: SnapshotFor) -> (f64, bool) {
        match got {
            SnapshotFor::Ready { snapshot, stale } => (
                phone_core::read(snapshot.as_bytes()).unwrap().capital.total,
                stale,
            ),
            SnapshotFor::NotReady => panic!("NotReady"),
            SnapshotFor::Unsupported => panic!("Unsupported"),
        }
    }

    #[test]
    fn an_answer_wakes_the_waiter_with_a_fresh_snapshot() {
        let s = Arc::new(snap(REASK));
        let n = s.ask(|_| {});
        let waiter = {
            let s = s.clone();
            thread::spawn(move || ready(s.wait(n, LONG)))
        };
        thread::sleep(SHORT);
        s.answer(n, Ok(&demo(111)));
        assert_eq!(waiter.join().unwrap(), (111.0, false));
        assert_eq!(s.note(), (Some(demo_now()), None));
    }

    #[test]
    fn after_a_change_an_earlier_question_is_asked_again() {
        let s = snap(LONG);
        let first = s.ask(|_| ());
        assert_eq!(s.ask(|_| panic!("ще чекаємо")), first);
        s.moved();
        let asked = AtomicUsize::new(0);
        let second = s.ask(|_| {
            asked.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!((second, asked.into_inner()), (first + 1, 1));
        // Відповідь на давнє прохання приходить пізніше: вона не свіжа.
        s.answer(first, Ok(&demo(1)));
        assert_eq!(ready(s.wait(second, SHORT)), (1.0, true));
        s.answer(second, Ok(&demo(2)));
        assert_eq!(ready(s.wait(second, SHORT)), (2.0, false));
    }

    #[test]
    fn an_answer_to_an_older_number_is_not_passed_off_as_fresh() {
        let s = snap(Duration::ZERO);
        let old = s.ask(|_| {});
        let new = s.ask(|_| {});
        assert!(new > old);
        s.answer(old, Ok(&demo(1)));
        assert_eq!(ready(s.wait(new, SHORT)), (1.0, true));
        s.answer(new, Ok(&demo(2)));
        // Запізніла стара відповідь не затирає новішу.
        s.answer(old, Ok(&demo(3)));
        assert_eq!(ready(s.wait(new, SHORT)), (2.0, false));
    }

    #[test]
    fn an_answer_to_a_number_never_issued_is_ignored() {
        let s = snap(REASK);
        let n = s.ask(|_| {});
        s.answer(n + 1, Ok(&demo(1)));
        assert!(matches!(s.wait(n, SHORT), SnapshotFor::NotReady));
    }

    #[test]
    fn silence_gives_the_previous_snapshot_marked_stale() {
        let s = snap(REASK);
        let first = s.ask(|_| {});
        s.answer(first, Ok(&demo(5)));
        let second = s.ask(|_| {});
        assert_eq!(ready(s.wait(second, SHORT)), (5.0, true));
        assert_eq!(s.note().1, Some(Silent::NoAnswer));
    }

    #[test]
    fn a_snapshot_made_under_another_permission_is_not_served() {
        let s = snap(REASK);
        let first = s.ask(|_| {});
        s.answer(first, Ok(&demo(5)));
        for (change, ask) in [(true, false), (true, true), (false, true)] {
            s.permit(Allow { change, ask });
            let n = s.ask(|_| {});
            assert!(matches!(s.wait(n, SHORT), SnapshotFor::NotReady));
            assert_eq!(s.note().0, Some(demo_now()), "екран знає, коли був знімок");
            s.answer(n, Ok(&demo(6)));
            match s.wait(n, SHORT) {
                SnapshotFor::Ready { snapshot, .. } => {
                    let got = phone_core::read(snapshot.as_bytes()).unwrap();
                    assert_eq!((got.can_change, got.can_ask), (change, ask));
                    assert_eq!(got.advisor.is_some(), ask);
                }
                _ => panic!("мав бути знімок"),
            }
        }
    }

    #[test]
    fn silence_before_any_snapshot_is_not_ready() {
        let s = snap(REASK);
        let n = s.ask(|_| {});
        assert!(matches!(s.wait(n, SHORT), SnapshotFor::NotReady));
        assert_eq!(s.note(), (None, Some(Silent::NoAnswer)));
    }

    #[test]
    fn a_rejected_snapshot_keeps_the_previous_one_and_the_reason_has_no_values() {
        let s = snap(REASK);
        let first = s.ask(|_| {});
        s.answer(first, Ok(&demo(7)));
        let second = s.ask(|_| {});
        s.answer(
            second,
            Ok(&demo(8).replace("\"total\":8", "\"total\":\"SECRET-MARKER\"")),
        );
        assert_eq!(ready(s.wait(second, LONG)), (7.0, true));
        match s.note() {
            (Some(_), Some(Silent::Bad(why))) => assert!(!why.contains("SECRET"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_reason_from_the_webview_is_kept_until_a_good_answer() {
        let s = snap(REASK);
        let first = s.ask(|_| {});
        s.answer(first, Err(Silent::Fx));
        assert!(matches!(s.wait(first, LONG), SnapshotFor::NotReady));
        assert_eq!(s.note(), (None, Some(Silent::Fx)));
        let second = s.ask(|_| {});
        assert!(second > first);
        s.answer(second, Ok(&demo(9)));
        assert_eq!(s.note(), (Some(demo_now()), None));
    }

    #[test]
    fn two_waiting_at_once_send_one_event() {
        let s = Arc::new(snap(REASK));
        let events = Arc::new(AtomicUsize::new(0));
        let both_asked = Arc::new(Barrier::new(3));
        let waiters: Vec<_> = (0..2)
            .map(|_| {
                let (s, events, both_asked) = (s.clone(), events.clone(), both_asked.clone());
                thread::spawn(move || {
                    let n = s.ask(|_| {
                        events.fetch_add(1, Ordering::SeqCst);
                    });
                    both_asked.wait();
                    (n, ready(s.wait(n, LONG)))
                })
            })
            .collect();
        both_asked.wait();
        s.answer(1, Ok(&demo(3)));
        for w in waiters {
            assert_eq!(w.join().unwrap(), (1, (3.0, false)));
        }
        assert_eq!(events.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn an_unanswered_request_older_than_the_limit_is_asked_again() {
        let s = snap(SHORT);
        let mut sent = Vec::new();
        let first = s.ask(|n| sent.push(n));
        thread::sleep(SHORT * 2);
        let second = s.ask(|n| sent.push(n));
        assert_eq!(sent, vec![first, second]);
        assert!(second > first);
    }

    // Відповідь може прийти ще до повернення з `send`: замок стану має бути вільний.
    #[test]
    fn the_event_is_sent_without_holding_the_lock() {
        let s = snap(REASK);
        let n = s.ask(|n| s.answer(n, Ok(&demo(4))));
        assert_eq!(ready(s.wait(n, SHORT)), (4.0, false));
    }

    #[test]
    fn serving_the_current_version_asks_and_waits() {
        let s = snap(REASK);
        let got = s.serve(phone_core::SNAP_V, LONG, |n| s.answer(n, Ok(&demo(6))));
        assert_eq!(ready(got), (6.0, false));
    }

    #[test]
    fn another_schema_version_is_unsupported_and_the_webview_is_not_bothered() {
        let s = snap(REASK);
        let got = s.serve(phone_core::SNAP_V + 1, LONG, |_| {
            panic!("вебвʼю не турбуємо")
        });
        assert!(matches!(got, SnapshotFor::Unsupported));
    }
}
