//! «Порадник»: канал із повторами, набране питання, екрани й демо.

use std::collections::VecDeque;
use std::net::Shutdown;
use std::time::Instant;

use phone_core::{Chat, End, Look, Progress, Question, Said};
use zeroize::Zeroizing;

use super::drafts::{drafts, ledger, restarted, NOW};
use super::*;
use crate::ask::Patience;
use crate::draft::{DraftError, Drafts};
use crate::ledger::demo::{make, ANSWER};

/// Короткі строки: справжні хвилини тестам ні до чого.
const QUICK: Patience = Patience {
    quiet: Duration::from_millis(400),
    first: Duration::from_millis(10),
    cap: Duration::from_millis(40),
    alive: WAIT,
};

enum Act {
    Say(Look),
    /// Обірвати всі зʼєднання: телефон «загубив мережу».
    Break,
    /// Мовчати, доки «Стоп» не покладе нового.
    Hold,
}

#[derive(Default)]
struct Advice {
    script: Mutex<VecDeque<Act>>,
    asked: Mutex<Vec<Question>>,
    streams: Mutex<Vec<TcpStream>>,
    refuse: AtomicBool,
    revoked: AtomicBool,
}

impl Host for Advice {
    fn device(&self, id: &Id) -> Option<Device> {
        let key = Secret::from_bytes([1; 32]);
        (*id == [7; 16]).then(|| {
            if self.revoked.load(Ordering::SeqCst) {
                Device::Revoked(key)
            } else {
                Device::Active(key)
            }
        })
    }
    fn snapshot(&self, _: u16) -> SnapshotFor {
        SnapshotFor::NotReady
    }
    fn invite(&self, _: &Id) -> Option<Secret> {
        None
    }
    fn burn_invite(&self, _: &Id) -> bool {
        false
    }
    fn next_code(&self, _: &Id, _: u8) -> Option<String> {
        None
    }
    fn save_device(&self, _: &Id, _: &Id, _: &Secret) -> bool {
        false
    }
    fn ask(&self, _: &Id, question: Question) -> bool {
        self.asked.lock().unwrap().push(question);
        !self.refuse.load(Ordering::SeqCst)
    }
    fn may_ask(&self, _: &Id) -> bool {
        true
    }
    fn watch(&self, _: &Id, _: &Id, _: u64) -> Look {
        let mut script = self.script.lock().unwrap();
        if matches!(script.front(), Some(Act::Hold)) {
            drop(script);
            thread::sleep(Duration::from_millis(10));
            return Look::Same;
        }
        match script.pop_front() {
            Some(Act::Say(look)) => look,
            Some(Act::Break) => {
                for s in self.streams.lock().unwrap().drain(..) {
                    let _ = s.shutdown(Shutdown::Both);
                }
                Look::Same
            }
            _ => Look::Missing,
        }
    }
    fn stop_ask(&self, _: &Id, _: &Id) -> bool {
        let mut script = self.script.lock().unwrap();
        if script.is_empty() {
            return false;
        }
        script.clear();
        script.push_back(Act::Say(news("Пів відповіді", Some(End::Stopped))));
        true
    }
}

fn news(text: &str, end: Option<End>) -> Look {
    Look::News(Progress {
        version: 1,
        chat: Some("c-1".into()),
        text: Zeroizing::new(text.into()),
        looks: None,
        end,
    })
}

fn say(text: &str, end: Option<End>) -> Act {
    Act::Say(news(text, end))
}

fn serve(acts: Vec<Act>) -> (Arc<Advice>, Arc<Phone>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let host = Arc::new(Advice {
        script: Mutex::new(acts.into()),
        ..Advice::default()
    });
    let serving = Arc::clone(&host);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            serving
                .streams
                .lock()
                .unwrap()
                .push(stream.try_clone().unwrap());
            let host = Arc::clone(&serving);
            thread::spawn(move || {
                let mut conn = TcpConn::new(stream, WAIT).unwrap();
                let _ = handle(&mut conn, host.as_ref());
            });
        }
    });
    (host, unlock(&block_at(addr)))
}

fn flat(body: &[TextBlock]) -> String {
    let runs = |runs: &[Run]| runs.iter().map(|r| r.text.as_str()).collect::<String>();
    body.iter()
        .map(|b| match b {
            TextBlock::Head { runs: r, .. }
            | TextBlock::Text { runs: r }
            | TextBlock::Item { runs: r, .. } => runs(r),
            TextBlock::Table { head, rows } => std::iter::once(head)
                .chain(rows)
                .flatten()
                .map(|c| runs(&c.runs))
                .collect::<Vec<_>>()
                .join("|"),
            TextBlock::Code { text, .. } => text.clone(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

type State = (String, Option<String>, Option<String>);

#[derive(Default)]
struct Screen(Mutex<Vec<State>>);

impl AnswerEvents for Screen {
    fn show(&self, live: Live) {
        self.0
            .lock()
            .unwrap()
            .push((flat(&live.body), live.looks, live.chat));
    }
}

impl Screen {
    fn last(&self) -> String {
        self.0
            .lock()
            .unwrap()
            .last()
            .map_or_else(String::new, |s| s.0.clone())
    }

    fn wait_for_news(&self) {
        let started = Instant::now();
        while self.0.lock().unwrap().is_empty() {
            assert!(started.elapsed() < WAIT, "новин немає");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Знімок із моделями Claude й локальною.
fn mac() -> Arc<Ledger> {
    Arc::new(make("live").unwrap())
}

fn asked(text: &str) -> (Arc<Drafts>, Asked) {
    let d = drafts();
    d.set_question(None, text.into());
    let asked = d.begin_ask(mac(), None, NOW).unwrap();
    (d, asked)
}

/// Запит в окремому потоці: завислий тест має впасти, а не висіти.
fn start<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (done, result) = mpsc::channel();
    thread::spawn(move || done.send(job()));
    result
}

fn ask_in_thread(
    phone: &Arc<Phone>,
    screen: &Arc<Screen>,
    patience: Patience,
) -> Receiver<Answered> {
    let (phone, screen) = (phone.clone(), screen.clone());
    let question = asked("Куди йдуть гроші?").1;
    start(move || phone.ask_with(question, screen.as_ref(), &patience))
}

fn run(phone: &Arc<Phone>) -> (Answered, Arc<Screen>) {
    let screen = Arc::new(Screen::default());
    let got = ask_in_thread(phone, &screen, QUICK)
        .recv_timeout(WAIT)
        .unwrap();
    (got, screen)
}

#[test]
fn a_break_in_the_middle_picks_up_the_same_answer() {
    let (host, phone) = serve(vec![
        say("Перша частина. ", None),
        Act::Break,
        say("Перша частина. Друга.", Some(End::Done)),
    ]);
    let (got, screen) = run(&phone);
    assert_eq!(got, Answered::Done);
    assert_eq!(screen.last(), "Перша частина. Друга.");
    assert_eq!(
        screen.0.lock().unwrap().last().unwrap().2.as_deref(),
        Some("c-1")
    );
    let asked = host.asked.lock().unwrap();
    assert_eq!(asked.len(), 2);
    // Той самий номер: Mac не запустить удруге.
    assert!(asked[0] == asked[1]);
}

/// Довгу відповідь Mac після обриву шле спочатку й частинами.
#[test]
fn the_answer_never_shrinks_after_a_break() {
    let (_, phone) = serve(vec![
        say("Перша. Друга. ", None),
        Act::Break,
        say("Перша. ", None),
        say("Перша. Друга. ", None),
        say("Перша. Друга. Третя.", Some(End::Done)),
    ]);
    let (got, screen) = run(&phone);
    assert_eq!(got, Answered::Done);
    let shown = screen.0.lock().unwrap();
    let sizes: Vec<usize> = shown.iter().map(|s| s.0.len()).collect();
    assert!(sizes.is_sorted(), "{sizes:?}");
    assert_eq!(shown.last().unwrap().0, "Перша. Друга. Третя.");
}

#[test]
fn every_end_and_refusal_reaches_swift() {
    let why = || "Ліміт".to_string();
    for (look, want) in [
        (news("а", Some(End::Done)), Answered::Done),
        (news("а", Some(End::Stopped)), Answered::Stopped),
        (
            news("а", Some(End::Failed(why()))),
            Answered::Failed { why: why() },
        ),
        (
            news("а", Some(End::Refused(why()))),
            Answered::Refused { why: why() },
        ),
        (Look::Off, Answered::Off),
        (Look::Missing, Answered::Missing),
    ] {
        let (_host, phone) = serve(vec![Act::Say(look)]);
        assert_eq!(run(&phone).0, want);
    }
    // Mac спав і прокинувся.
    let (_host, phone) = serve(vec![Act::Say(Look::Silent), say("а", Some(End::Done))]);
    assert_eq!(run(&phone).0, Answered::Done);

    let (host, phone) = serve(Vec::new());
    host.refuse.store(true, Ordering::SeqCst);
    assert_eq!(run(&phone).0, Answered::Off);
    host.revoked.store(true, Ordering::SeqCst);
    assert_eq!(run(&phone).0, Answered::Revoked);

    let screen = Screen::default();
    let id = "0".repeat(32);
    let (host, phone) = serve(Vec::new());
    assert_eq!(phone.follow_with(&id, &screen, &QUICK), Answered::Missing);
    assert!(host.asked.lock().unwrap().is_empty());
    for bad in ["", "xyz", &"A".repeat(32), &"0".repeat(31)] {
        assert_eq!(phone.follow_with(bad, &screen, &QUICK), Answered::Missing);
        assert!(!phone.stop_ask(bad.into()));
    }
}

#[test]
fn follow_reads_the_answer_without_asking() {
    let (host, phone) = serve(vec![say("Готово.", Some(End::Done))]);
    let screen = Screen::default();
    let got = phone.follow_with(&"ab".repeat(16), &screen, &QUICK);
    assert_eq!(got, Answered::Done);
    assert_eq!(screen.last(), "Готово.");
    assert!(host.asked.lock().unwrap().is_empty());
}

#[test]
fn silence_without_news_ends_as_lost() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let phone = unlock(&block_at(addr));
    let started = Instant::now();
    let (got, screen) = run(&phone);
    assert!(matches!(got, Answered::Lost { ref why } if !why.is_empty()));
    assert!(started.elapsed() >= QUICK.quiet);
    assert!(screen.0.lock().unwrap().is_empty());

    // Mac, який щоразу мовчить, теж не тримає вічно.
    let silent = (0..100).map(|_| Act::Say(Look::Silent)).collect();
    let (_host, phone) = serve(silent);
    assert_eq!(
        run(&phone).0,
        Answered::Lost {
            why: "Mac не відповідає".into()
        }
    );
}

#[test]
fn close_ends_a_request_and_an_answer_at_once() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let phone = unlock(&block_at(listener.local_addr().unwrap()));
    let fetching = phone.clone();
    let fetched = start(move || fetching.fetch().map(|_| ()));
    let first = listener.accept().unwrap();
    let screen = Arc::new(Screen::default());
    let answered = ask_in_thread(&phone, &screen, QUICK);
    // Співрозмовник приймає обох і мовчить.
    let second = listener.accept().unwrap();
    thread::sleep(Duration::from_millis(100));
    phone.close();
    let soon = Duration::from_secs(1);
    assert!(matches!(
        fetched.recv_timeout(soon).unwrap(),
        Err(PhoneError::Unreachable { .. })
    ));
    assert_eq!(answered.recv_timeout(soon).unwrap(), Answered::Closed);
    drop((first, second));
    assert_eq!(run(&phone).0, Answered::Closed);
}

#[test]
fn close_wakes_the_pause_between_attempts() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let phone = unlock(&block_at(addr));
    let slow = Patience {
        quiet: Duration::from_secs(60),
        first: Duration::from_secs(30),
        cap: Duration::from_secs(30),
        alive: WAIT,
    };
    let answered = ask_in_thread(&phone, &Arc::default(), slow);
    thread::sleep(Duration::from_millis(100));
    phone.close();
    let got = answered.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(got, Answered::Closed);
}

#[test]
fn stop_goes_beside_the_answer() {
    let (_host, phone) = serve(vec![say("Пів відповіді", None), Act::Hold]);
    let screen = Arc::new(Screen::default());
    let answered = ask_in_thread(&phone, &screen, QUICK);
    screen.wait_for_news();
    assert!(phone.stop_ask("cd".repeat(16)));
    assert_eq!(answered.recv_timeout(WAIT).unwrap(), Answered::Stopped);
    // Зупиняти вже нічого.
    assert!(!phone.stop_ask("cd".repeat(16)));
}

/// Файл версії 1, записаний апкою до «Порадника»: чернетка з непідтвердженим
/// збереженням і набране у формі рахунку. Ключ — `[2; 32]`.
const V1: &[&str] = &[
    "4752443185eb1ee15fd8c4d67117162e5757e7a26093c3dcb18671d43af4217adeb89dc484a6c8d4",
    "8a5eda55af555e1be4cc1fc80b952be30d4a865a3a3ada945a3bdfd5a99615564e1b68aa6c4aabef",
    "3c9f4b5154c1d58924a6f39bbb3d1ab419a1291e51785a7d75c42b0c0b392752e083e0b750695a9d",
    "3e3d081bcb1c46ee3138c9855fcbf1a92131ab43ba01b7bf1c3090376d61647f0c985b0e9750ba8e",
    "e4f73a538d48557c6e5ab1f8f99ec7990ae71f0d6614bec46c57c2c3e9c7bd00fa245d8f18ec13b1",
    "abad6f16296f198d948132d791f9199b7611b16e1537da83289038116a6161433907186dd74e800e",
    "2db463a5df7d042fe1231d384d40b98f7fbc4b2b53c75f8ad72c1e98b45d641c816fe8312694a9f0",
    "601d2707907cb08764c01217f5ab33565503c851ffb7e7a8b4e352e4f24bb9de02f5e4aaa0e1f03e",
    "c923209c7ed96b2d9f0f24d21660923686850514bf3e4e13c3ceaea7b261f605215e24f5306312c9",
    "500a53ea6bc54dfc520c8eda799c45a89e6e8a080d83caf73aeaf32fe8c148908c6e40e26324a476",
    "caefdfc1b10775a4e1efc3ee977cdb0faf3d971367ea67edc1394e282c4386800ec6aac4e18e8419",
    "08f064ec24ab8ea820433e32ff431babe73d7c8ee23c0339387cbbd48b53b667bc1cea5514f48642",
    "462e649049da8d0bb2228b8e81dcfc",
];
const V1_DRAFT: &str = "+306e66a1402a7286a46853e8c4aecfef";

fn open(file: &[u8]) -> Result<Arc<Drafts>, DraftError> {
    Drafts::with_key(Secret::from_bytes([2; 32]), file).map(Arc::new)
}

#[test]
fn a_file_of_version_one_still_opens() {
    let hex = V1.concat();
    let file: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    let d = open(&file).unwrap();
    let again = restarted(&d);
    for d in [d, again] {
        let l = ledger(super::drafts::snap());
        let view = d.estimate(l.clone(), V1_DRAFT.into(), NOW).unwrap();
        assert_eq!(view.name.text, "Ролик перший");
        assert_eq!(d.state().pending.len(), 1);
        assert_eq!(d.state().form("p1797000000001").no.as_deref(), Some("T-7"));
        assert!(d.asked().is_none());
        assert_eq!(d.question(None), "");
    }
}

/// Файл версії 2: набране й поставлене, без вибору моделі.
#[test]
fn a_file_of_version_two_still_opens() {
    let str = |s: &str| [&(s.len() as u32).to_be_bytes()[..], s.as_bytes()].concat();
    let id = "ab".repeat(16);
    let plain = [
        // Версія, чернетки, черга, остання зміна, форми.
        vec![2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        // Набране: один запис, для нової розмови.
        vec![0, 0, 0, 1, 0],
        str("набране"),
        // Поставлене в розмові `c2`.
        vec![1],
        str(&id),
        vec![1],
        str("c2"),
        str("Куди йдуть гроші?"),
        NOW.to_be_bytes().to_vec(),
    ]
    .concat();
    let d = open(&phone_core::seal_drafts(&Secret::from_bytes([2; 32]), &plain).unwrap()).unwrap();
    for d in [d.clone(), restarted(&d)] {
        assert_eq!(d.question(None), "набране");
        let asked = d.asked().unwrap();
        assert_eq!((asked.id, asked.at), (id.clone(), NOW));
        assert!(asked.model.is_none() && asked.effort.is_none() && asked.who.is_none());
    }
}

#[test]
fn questions_survive_the_file() {
    let d = drafts();
    assert!(d.sealed().unwrap().is_empty());
    d.set_question(Some("c1".into()), "Про податки".into());
    d.set_question(None, "Нова розмова".into());
    d.set_question(Some("c2".into()), "  Куди йдуть гроші?\n ".into());
    let put = d.begin_ask(mac(), Some("c2".into()), NOW).unwrap();
    assert_eq!(put.text, "Куди йдуть гроші?");
    assert_eq!(put.id.len(), 32);
    assert_eq!(flat(&put.body), put.text);

    let d = restarted(&d);
    let asked = d.asked().unwrap();
    assert_eq!(
        (asked.id, asked.chat, asked.text, asked.at),
        (put.id.clone(), Some("c2".into()), put.text.clone(), NOW)
    );
    assert_eq!(d.question(Some("c1".into())), "Про податки");
    assert_eq!(d.question(None), "Нова розмова");
    assert_eq!(d.question(Some("c2".into())), "");

    d.end_ask(put.id, Answered::Done);
    d.set_question(Some("c1".into()), String::new());
    d.set_question(None, String::new());
    assert!(d.sealed().unwrap().is_empty());
}

#[test]
fn what_is_typed_is_cleaned_capped_and_limited() {
    let d = drafts();
    d.set_question(None, "а\r\nб\rв\tг\u{202e}\u{0}ґ".into());
    assert_eq!(d.question(None), "а\nб\nв гґ");

    for i in 0..25 {
        d.set_question(Some(format!("c{i}")), "так".into());
    }
    assert_eq!(d.question(None), "");
    assert_eq!(d.question(Some("c4".into())), "");
    assert_eq!(d.question(Some("c5".into())), "так");

    let why = |d: &Drafts| match d.begin_ask(mac(), None, NOW) {
        Err(DraftError::Refused { why }) => why,
        other => panic!("{:?}", other.map(|_| ())),
    };
    assert_eq!(why(&d), "Напишіть питання");
    for (extra, word) in [(1, "1 знак"), (2, "2 знаки"), (5, "5 знаків")] {
        let long = "я".repeat(phone_core::MAX_QUESTION / 2 + extra);
        d.set_question(None, long.clone());
        assert_eq!(why(&d), format!("Питання задовге: приберіть ще {word}"));
        assert_eq!(d.question(None), long);
    }
    d.set_question(None, "я".repeat(phone_core::MAX_QUESTION / 2));
    d.begin_ask(mac(), None, NOW).unwrap();
    d.set_question(None, "ще".into());
    assert_eq!(why(&d), "Спершу дочекайтеся відповіді на попереднє питання");
}

#[test]
fn each_end_decides_what_stays() {
    let why = String::new;
    // (кінець, чи питання лишається, що в полі)
    let cases = [
        (Answered::Done, false, "набране"),
        (Answered::Stopped, false, "набране"),
        (Answered::Failed { why: why() }, false, "набране"),
        (Answered::Revoked, false, "набране"),
        (
            Answered::Refused { why: why() },
            false,
            "питання\n\nнабране",
        ),
        (Answered::Off, false, "питання\n\nнабране"),
        (Answered::Lost { why: why() }, true, "набране"),
        (Answered::Closed, true, "набране"),
        (Answered::Missing, true, "набране"),
    ];
    for (end, stays, field) in cases {
        let (d, put) = asked("питання");
        d.set_question(None, "набране".into());
        d.end_ask("чужий".into(), end.clone());
        assert!(d.asked().is_some());
        d.end_ask(put.id, end.clone());
        assert_eq!(d.asked().is_some(), stays, "{end:?}");
        assert_eq!(d.question(None), field, "{end:?}");
    }
    let (d, put) = asked("питання");
    d.end_ask(put.id, Answered::Off);
    assert_eq!(d.question(None), "питання");
}

// Інакше після замка те саме питання стояло б двічі: зі знімка — вже з «•••».
#[test]
fn a_question_is_shown_as_the_snapshot_will_show_it() {
    let (_, put) = asked("Чия картка 4111 1111 1111 1112?");
    assert_eq!(flat(&put.body), "Чия картка •••?");
    assert!(put.text.contains("4111"), "Mac дістає набране");
}

#[test]
fn only_a_fresh_question_is_asked_again() {
    for (after, fresh) in [(0, true), (599, true), (600, false), (-1, false)] {
        let (d, put) = asked("питання");
        assert!(d.resume_ask("чужий".into(), NOW + after).is_none());
        assert!(d.asked().is_some());
        let again = d.resume_ask(put.id.clone(), NOW + after);
        assert_eq!(
            again.map(|a| a.id),
            fresh.then(|| put.id.clone()),
            "{after}"
        );
        assert_eq!(d.asked().is_some(), fresh);
        assert_eq!(d.question(None), if fresh { "" } else { "питання" });
    }
}

/// Мить знімка `demo.json`.
const MADE: i64 = 1_797_923_640;

fn with(edit: impl FnOnce(&mut phone_core::Snapshot)) -> Ledger {
    let mut snap = (*make("live").unwrap().snap).clone();
    edit(&mut snap);
    Ledger::new(snap, MADE, false)
}

fn subs(l: &Ledger, now: i64) -> Vec<String> {
    l.advisor(now).chats.into_iter().map(|c| c.sub).collect()
}

#[test]
fn the_list_reads_like_a_person_wrote_it() {
    let l = make("live").unwrap();
    let view = l.advisor(MADE);
    assert!(view.allowed && view.hidden && view.blocked.is_none() && view.older.is_none());
    assert_eq!(view.who, "Claude Code · sonnet");
    assert_eq!(view.limits[0].text, "5 год: 42% · до 18:00");
    assert_eq!(view.suggest.len(), 3);
    assert_eq!(view.chats[0].title.text, "Куди йдуть мої гроші?");
    assert_eq!(
        subs(&l, MADE),
        [
            "сьогодні · 4 повідомлення · з iPhone",
            "19 грудня · 6 повідомлень",
            "17 грудня · 2 повідомлення · локально на Mac",
            "13 грудня · 8 повідомлень",
        ]
    );
    assert!(subs(&l, MADE + DAY)[0].starts_with("вчора · "));
    assert!(subs(&l, MADE + 20 * DAY)[1].starts_with("19 грудня 2026 · "));

    for (older, text) in [
        (1, "Ще 1 давніша розмова — на Mac"),
        (3, "Ще 3 давніші розмови — на Mac"),
        (11, "Ще 11 давніших розмов — на Mac"),
    ] {
        let l = with(|s| s.advisor.as_mut().unwrap().older = older);
        assert_eq!(l.advisor(MADE).older.as_deref(), Some(text));
    }
    let one = with(|s| {
        let a = s.advisor.as_mut().unwrap();
        a.chats[0].msgs.truncate(1);
        a.chats[0].title = "Витрати 2026".into();
        a.limits[0].until = Some(MADE + 60);
    });
    assert_eq!(subs(&one, MADE)[0], "сьогодні · 1 повідомлення · з iPhone");
    assert_eq!(one.advisor(MADE).chats[0].title.hidden, "Витрати ••••");
    // Годинник Mac попереду, і опівночі розмова ніби «завтрашня».
    let ahead = with(|s| s.advisor.as_mut().unwrap().chats[0].at = MADE + 86_400);
    assert!(subs(&ahead, MADE)[0].starts_with("сьогодні · "));
    assert_eq!(one.advisor(MADE + 59).limits.len(), 1);
    assert!(one.advisor(MADE + 60).limits.is_empty());
}

#[test]
fn without_right_or_talks_the_screen_says_so() {
    let off = make("noask").unwrap();
    let view = off.advisor(MADE);
    assert!(!view.allowed && view.who.is_empty() && view.chats.is_empty());
    assert!(view.blocked.is_none() && view.suggest.is_empty() && view.limits.is_empty());
    assert!(off.chat("c4".into(), MADE).is_none());

    let none = with(|s| s.advisor = None).advisor(MADE);
    assert!(none.allowed);
    assert_eq!(
        none.blocked.as_deref(),
        Some("Mac ще не передав розмов. Оновіть дані")
    );
    assert!(make("empty").unwrap().advisor(MADE).chats.is_empty());
}

#[test]
fn an_unfinished_answer_goes_to_the_tail() {
    let done = make("live").unwrap().chat("c4".into(), MADE).unwrap();
    assert_eq!(done.sub, "Назви приховано · Claude Code · sonnet");
    assert_eq!((done.msgs.len(), done.tail.len(), done.live), (4, 0, None));
    assert!(done.msgs[0].mine && !done.msgs[3].mine);
    assert_eq!(done.msgs[3].body, crate::markup::blocks(ANSWER));
    assert!(done.msgs[3].note.is_some());

    let id = "ab".repeat(16);
    let live = |msgs: Option<Said>| {
        let l = with(|s| {
            let c: &mut Chat = &mut s.advisor.as_mut().unwrap().chats[0];
            c.live = Some("ab".repeat(16));
            c.hidden = false;
            c.msgs.extend(msgs);
        });
        l.chat("c4".into(), MADE).unwrap()
    };
    let writing = live(None);
    assert_eq!(writing.sub, "Claude Code · sonnet");
    assert_eq!(writing.live, Some(id));
    assert_eq!(writing.msgs.len(), 3);
    assert_eq!(writing.tail, crate::markup::blocks(ANSWER));
    // Відповіді ще немає: останнє слово за людиною.
    let waiting = live(Some(Said {
        mine: true,
        text: "**як є**".into(),
        part: false,
        note: None,
        error: None,
    }));
    assert_eq!((waiting.msgs.len(), waiting.tail.len()), (5, 0));
    assert_eq!(flat(&waiting.msgs[4].body), "**як є**");
    assert!(make("live").unwrap().chat("немає".into(), MADE).is_none());
}

#[cfg(feature = "demo")]
mod demo {
    use super::*;
    use crate::ledger::demo_mac::paced;

    const TICK: Duration = Duration::from_millis(1);
    const SLOW: Duration = Duration::from_millis(100);

    fn ask(name: &str) -> (Arc<Phone>, Answered, Arc<Screen>, String) {
        let phone = paced(name, TICK).unwrap();
        let screen = Arc::new(Screen::default());
        let question = asked("Скільки пішло на каву?").1;
        let id = question.id.clone();
        let (asking, shown) = (phone.clone(), screen.clone());
        let got = start(move || asking.ask_with(question, shown.as_ref(), &QUICK))
            .recv_timeout(WAIT)
            .unwrap();
        (phone, got, screen, id)
    }

    #[test]
    fn the_answer_grows_and_stays_in_the_snapshot() {
        let (phone, got, screen, id) = ask("ok");
        assert_eq!(got, Answered::Done);
        let states = screen.0.lock().unwrap().clone();
        let full = flat(&crate::markup::blocks(ANSWER));
        assert_eq!(states.last().unwrap().0, full);
        assert!(states.last().unwrap().1.is_none());

        let fetched = phone.fetch().unwrap();
        let first = &fetched.ledger.advisor(MADE).chats[0];
        assert_eq!(first.title.text, "Скільки пішло на каву?");
        assert!(!first.live);
        let chat = fetched.ledger.chat(first.id.clone(), MADE).unwrap();
        assert_eq!(flat(&chat.msgs[1].body), full);
        let copy = phone.open_copy(fetched.sealed, 0).unwrap();
        assert!(copy.advisor(MADE).allowed);

        let after = Screen::default();
        assert_eq!(phone.follow_with(&id, &after, &QUICK), Answered::Done);
        assert_eq!(after.last(), full);
    }

    #[test]
    fn a_slow_answer_is_live_and_can_be_stopped() {
        let phone = paced("ok", SLOW).unwrap();
        let screen = Arc::new(Screen::default());
        let answered = ask_in_thread(&phone, &screen, QUICK);
        screen.wait_for_news();
        assert_eq!(
            screen.0.lock().unwrap()[0].1.as_deref(),
            Some("категорії по місяцях")
        );
        let ledger = phone.fetch().unwrap().ledger;
        let row = &ledger.advisor(MADE).chats[0];
        assert!(row.live);
        let id = ledger.chat(row.id.clone(), MADE).unwrap().live.unwrap();
        assert!(phone.stop_ask(id.clone()));
        assert_eq!(answered.recv_timeout(WAIT).unwrap(), Answered::Stopped);
        assert!(!phone.stop_ask(id));
        assert!(!phone.fetch().unwrap().ledger.advisor(MADE).chats[0].live);
    }

    #[test]
    fn closing_ends_the_demo_answer() {
        let phone = paced("ok", Duration::from_secs(30)).unwrap();
        let screen = Arc::new(Screen::default());
        let answered = ask_in_thread(&phone, &screen, QUICK);
        screen.wait_for_news();
        phone.close();
        let got = answered.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(got, Answered::Closed);
    }

    #[test]
    fn every_scenario_ends_its_own_way() {
        let why = |text: &str| text.to_string();
        for (name, want) in [
            (
                "ask_busy",
                Answered::Refused {
                    why: why("Порадник саме відповідає на інше питання"),
                },
            ),
            ("ask_off", Answered::Off),
            ("locked", Answered::Off),
            ("ask_revoked", Answered::Revoked),
            (
                "ask_failed",
                Answered::Failed {
                    why: why("Ліміт Claude вичерпано до 18:00"),
                },
            ),
            (
                "ask_lost",
                Answered::Lost {
                    why: why("немає відповіді"),
                },
            ),
        ] {
            assert_eq!(ask(name).1, want, "{name}");
        }
        let (_, _, screen, _) = ask("ask_failed");
        assert!(!screen.last().is_empty());

        let (phone, _, screen, id) = ask("ask_lost");
        let cut = screen.last();
        assert!(!cut.is_empty() && cut.len() < flat(&crate::markup::blocks(ANSWER)).len());
        let silent = Screen::default();
        assert!(matches!(
            phone.follow_with(&id, &silent, &QUICK),
            Answered::Lost { .. }
        ));
        assert!(silent.0.lock().unwrap().is_empty());

        assert!(
            !paced("locked", TICK)
                .unwrap()
                .fetch()
                .unwrap()
                .ledger
                .advisor(MADE)
                .allowed
        );
    }
}

// ---- модель і effort ---------------------------------------------------

/// (рядок, вибір Mac, вибрана модель, вибраний рівень, рівні, яких модель не має).
fn picked(d: &Drafts, chat: Option<&str>) -> (String, Option<String>, String, String, usize) {
    let p = d.pick(mac(), chat.map(str::to_string)).unwrap();
    let on = |list: Vec<(bool, String)>| {
        let on: Vec<_> = list.into_iter().filter(|x| x.0).map(|x| x.1).collect();
        assert!(on.len() < 2, "{on:?}");
        on.concat()
    };
    (
        p.line,
        p.mac,
        on(p.models.into_iter().map(|m| (m.on, m.id)).collect()),
        on(p.efforts.iter().map(|e| (e.on, e.id.clone())).collect()),
        p.efforts.iter().filter(|e| !e.fits).count(),
    )
}

fn sent(d: &Drafts, chat: Option<&str>) -> (Option<String>, Option<String>, Option<String>) {
    let chat = chat.map(str::to_string);
    d.set_question(chat.clone(), "питання".into());
    let asked = d.begin_ask(mac(), chat, NOW).unwrap();
    d.end_ask(asked.id, Answered::Done);
    (asked.model, asked.effort, asked.who)
}

#[test]
fn untouched_choice_is_the_one_on_the_mac() {
    let d = drafts();
    let all = ("Sonnet".into(), None, "sonnet".into(), "default".into(), 0);
    assert_eq!(picked(&d, None), all);
    assert_eq!(
        sent(&d, None),
        (None, None, Some("Claude Code · Sonnet".into())),
        "Mac вирішує сам, навіть якщо вибір на ньому вже інший"
    );
    let p = d.pick(mac(), None).unwrap();
    let names: Vec<_> = p.efforts.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "За замовчуванням",
            "Низький",
            "Середній",
            "Високий",
            "Дуже високий",
            "Максимальний"
        ]
    );
    assert_eq!(
        p.models[0].about.as_deref(),
        Some("Opus 5.6 · Best for complex tasks")
    );
    assert!(d.sealed().unwrap().is_empty());
}

#[test]
fn choice_is_kept_for_each_way_and_survives_the_file() {
    let d = drafts();
    d.pick_effort(mac(), None, "high".into());
    d.pick_model(mac(), Some("c4".into()), "default".into());
    let d = restarted(&d);
    // Одна для всіх розмов цього способу.
    for chat in [None, Some("c4"), Some("щойно з телефона")] {
        let line = "Default (recommended) · високий".to_string();
        assert_eq!(
            picked(&d, chat),
            (
                line,
                Some("Sonnet".into()),
                "default".into(),
                "high".into(),
                0
            )
        );
        let who = Some("Claude Code · Default (recommended) · високий".into());
        assert_eq!(
            sent(&d, chat),
            (Some("default".into()), Some("high".into()), who)
        );
    }
    // Локальна — інший спосіб, і рівнів у неї немає.
    let local = (
        "Qwen3 30B · 17,4 ГБ".into(),
        None,
        "qwen".into(),
        "".into(),
        0,
    );
    assert_eq!(picked(&d, Some("c2")), local);
    let who = Some("LM Studio · Qwen3 30B · 17,4 ГБ".into());
    assert_eq!(sent(&d, Some("c2")), (None, None, who));

    d.pick_mac(mac(), None);
    assert_eq!(picked(&d, None).1, None);
    assert!(d.sealed().unwrap().is_empty());
}

#[test]
fn level_the_model_lacks_waits_for_one_that_has_it() {
    let d = drafts();
    d.pick_effort(mac(), None, "max".into());
    d.pick_model(mac(), None, "haiku".into());
    let mac_line = Some("Sonnet".to_string());
    assert_eq!(
        picked(&d, None),
        (
            "Haiku".into(),
            mac_line.clone(),
            "haiku".into(),
            "".into(),
            6
        )
    );
    assert_eq!(sent(&d, None).0.as_deref(), Some("haiku"));
    assert_eq!(sent(&d, None).1, None, "Haiku з рівнем відмовила б");
    // Недоступного рівня не вибрати, а вибраний раніше вертається з моделлю.
    d.pick_effort(mac(), None, "low".into());
    d.pick_model(mac(), None, "sonnet".into());
    assert_eq!(picked(&d, None).0, "Sonnet · максимальний");
    assert_eq!(picked(&d, None).1, mac_line);
}

#[test]
fn what_the_mac_no_longer_offers_is_not_sent() {
    let d = drafts();
    d.pick_model(mac(), None, "haiku".into());
    d.pick_effort(mac(), None, "low".into());
    d.pick_model(mac(), None, "невідома".into());
    assert_eq!(picked(&d, None).2, "haiku");
    let l = Arc::new(with(|s| {
        let c = &mut s.advisor.as_mut().unwrap().choices[0];
        c.models.retain(|m| m.id != "haiku");
        c.effort = "xhigh".into();
    }));
    let p = d.pick(l.clone(), None).unwrap();
    assert_eq!((p.line.as_str(), p.mac), ("Sonnet · дуже високий", None));
    d.set_question(None, "питання".into());
    let asked = d.begin_ask(l, None, NOW).unwrap();
    assert!(asked.model.is_none() && asked.effort.is_none());
}

#[test]
fn model_of_an_api_chat_is_fixed() {
    let l = Arc::new(with(|s| {
        let a = s.advisor.as_mut().unwrap();
        a.chats[0].by = "api".into();
        a.chats[0].model = Some("claude-old-1".into());
        let mut api = a.choices[0].clone();
        api.by = "api".into();
        api.name = "API".into();
        api.effort = "medium".into();
        for m in &mut api.models {
            m.efforts = vec!["low".into(), "medium".into(), "max".into()];
        }
        a.choices.push(api);
    }));
    let d = drafts();
    let chat = Some("c4".to_string());
    d.pick_model(l.clone(), chat.clone(), "haiku".into());
    d.pick_effort(l.clone(), chat.clone(), "max".into());
    let p = d.pick(l.clone(), chat.clone()).unwrap();
    assert_eq!(p.who, "API · claude-old-1 · максимальний");
    assert_eq!(p.mac.as_deref(), Some("claude-old-1 · середній"));
    assert_eq!(
        (p.fixed.as_deref(), p.models.len()),
        (Some("claude-old-1"), 0)
    );
    d.set_question(chat.clone(), "питання".into());
    let asked = d.begin_ask(l, chat, NOW).unwrap();
    assert_eq!((asked.model, asked.effort.as_deref()), (None, Some("max")));
}

#[test]
fn nothing_to_choose_without_models() {
    let d = drafts();
    let edits: [fn(&mut phone_core::Snapshot); 4] = [
        |s| s.advisor.as_mut().unwrap().choices.clear(),
        |s| s.advisor.as_mut().unwrap().by.clear(),
        |s| s.can_ask = false,
        |s| s.advisor = None,
    ];
    for edit in edits {
        let l = Arc::new(with(edit));
        d.pick_model(l.clone(), None, "haiku".into());
        assert!(d.pick(l.clone(), None).is_none());
        d.set_question(None, "питання".into());
        let asked = d.begin_ask(l, None, NOW).unwrap();
        assert!(asked.model.is_none() && asked.who.is_none());
        d.end_ask(asked.id, Answered::Done);
    }
}

#[test]
fn mac_hears_the_choice_after_a_break_too() {
    let (host, phone) = serve(vec![Act::Break, say("Так.", Some(End::Done))]);
    let d = drafts();
    d.pick_model(mac(), None, "haiku".into());
    d.set_question(None, "питання".into());
    let asked = d.begin_ask(mac(), None, NOW).unwrap();
    let end = start(move || phone.ask_with(asked, &Screen::default(), &QUICK));
    assert_eq!(end.recv_timeout(WAIT).unwrap(), Answered::Done);
    let heard = host.asked.lock().unwrap();
    assert!(heard.len() == 2 && heard[0] == heard[1]);
    assert_eq!(
        (heard[0].model.as_deref(), &heard[0].effort),
        (Some("haiku"), &None)
    );
}
