//! Питання «Порадникові»: обмін на справжніх сокетах, відмови, сміття, строки.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crate::ask::{ask_with, follow_with, stop_with, Body, MAX_SHOWN};
use crate::server::handle_with;
use crate::session::{hello, Channel, Limits, KIND_SESSION, MAX_PLAIN};
use crate::testkit::*;
use crate::{
    mask, read_frame, Conn, Device, End, Error, Host, Id, Look, Outcome, Progress, Question,
    Secret, Served, Shown, SnapshotFor, TcpConn, Told, MAX_ANSWER, MAX_ASK, MAX_QUESTION,
};

const Q: Id = [9; 16];

/// Щедрі строки: маска без оптимізації повільна, а зависнути тест однаково не може.
fn limits() -> Limits {
    Limits {
        hello: Duration::from_secs(5),
        session: Duration::from_secs(20),
        beat: Duration::from_secs(20),
        ..short_limits()
    }
}

/// Відповідь `watch` і те, чи відкликати телефон, поки він «спить».
struct Act(Look, bool);

#[derive(Default)]
struct AskHost {
    refuse: bool,
    stops: bool,
    revoke_in_call: bool,
    revoked: AtomicBool,
    gone: AtomicBool,
    forbidden: AtomicBool,
    script: Mutex<VecDeque<Act>>,
    asked: Mutex<Vec<Question>>,
    stopped: Mutex<Vec<Id>>,
    seen: Mutex<Vec<u64>>,
}

impl AskHost {
    fn playing(looks: impl IntoIterator<Item = Look>) -> Self {
        AskHost {
            script: Mutex::new(looks.into_iter().map(|l| Act(l, false)).collect()),
            ..AskHost::default()
        }
    }

    fn called(&self) {
        if self.revoke_in_call {
            self.revoked.store(true, Ordering::SeqCst);
        }
    }
}

impl Host for AskHost {
    fn device(&self, id: &Id) -> Option<Device> {
        if *id != ID || self.gone.load(Ordering::SeqCst) {
            None
        } else if self.revoked.load(Ordering::SeqCst) {
            Some(Device::Revoked(key()))
        } else {
            Some(Device::Active(key()))
        }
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
    fn change(&self, _: &Id, _: crate::Order) -> Outcome {
        Outcome::Off
    }
    fn ask(&self, _: &Id, question: Question) -> bool {
        self.asked.lock().unwrap().push(question);
        self.called();
        !self.refuse
    }
    fn may_ask(&self, _: &Id) -> bool {
        !self.forbidden.load(Ordering::SeqCst)
    }
    fn watch(&self, _: &Id, question: &Id, seen: u64) -> Look {
        assert_eq!(*question, Q);
        self.seen.lock().unwrap().push(seen);
        // Порожній сценарій — `Missing`: інакше зламаний обмін крутився б вічно.
        let Act(look, revoke) = self
            .script
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Act(Look::Missing, false));
        if revoke {
            self.revoked.store(true, Ordering::SeqCst);
        }
        look
    }
    fn stop_ask(&self, _: &Id, question: &Id) -> bool {
        self.stopped.lock().unwrap().push(*question);
        self.called();
        self.stops
    }
}

fn progress(version: u64, text: &str, end: Option<End>) -> Progress {
    Progress {
        version,
        chat: Some("c-1".into()),
        text: Zeroizing::new(text.to_string()),
        looks: None,
        end,
    }
}

fn news(text: &str) -> Look {
    Look::News(progress(1, text, None))
}

fn done(text: &str) -> Look {
    Look::News(progress(2, text, Some(End::Done)))
}

fn question() -> Question {
    Question {
        id: Q,
        chat: None,
        text: "Скільки я витратив?\nЗа грудень.".into(),
        model: None,
        effort: None,
    }
}

fn serve_ask(
    mut mac: TcpConn,
    host: Arc<dyn Host>,
    limits: Limits,
) -> JoinHandle<Result<Served, Error>> {
    thread::spawn(move || handle_with(&mut mac, host.as_ref(), &limits))
}

/// Текст, «що дивиться» й розмова на кожне оновлення екрана.
type Screen = Vec<(String, Option<String>, Option<String>)>;

fn record(screen: &mut Screen) -> impl FnMut(Shown<'_>) + '_ {
    |s| {
        screen.push((
            s.text.to_string(),
            s.looks.map(str::to_string),
            s.chat.map(str::to_string),
        ));
    }
}

struct Ran {
    told: Result<Told, Error>,
    served: Result<Served, Error>,
    screen: Screen,
}

impl Ran {
    fn text(&self) -> &str {
        self.screen.last().map_or("", |s| &s.0)
    }
}

fn exchange(
    host: Arc<dyn Host>,
    phone: impl FnOnce(&mut TcpConn, &mut Screen) -> Result<Told, Error>,
) -> Ran {
    let (mut conn, mac) = pair_conns();
    let server = serve_ask(mac, host, limits());
    let mut screen = Screen::new();
    let told = phone(&mut conn, &mut screen);
    drop(conn);
    Ran {
        told,
        served: server.join().unwrap(),
        screen,
    }
}

fn asked(host: Arc<dyn Host>) -> Ran {
    exchange(host, |c, screen| {
        ask_with(c, &ID, &key(), &question(), record(screen), &limits())
    })
}

fn followed(host: Arc<dyn Host>) -> Ran {
    exchange(host, |c, screen| {
        follow_with(c, &ID, &key(), &Q, record(screen), &limits())
    })
}

fn stopped(host: Arc<dyn Host>) -> Ran {
    exchange(host, |c, _| stop_with(c, &ID, &key(), &Q, &limits()))
}

#[test]
fn whole_exchange() {
    let mut first = progress(1, "Дивлюся на витрати. ", None);
    first.looks = Some("Операції за грудень".into());
    let host = Arc::new(AskHost::playing([
        Look::News(first),
        Look::Same,
        done("Дивлюся на витрати. Разом 41 996 грн."),
    ]));
    let ran = asked(host.clone());
    assert_eq!(ran.told, Ok(Told::End(End::Done)));
    assert_eq!(ran.served, Ok(Served::Ask));
    let looks = Some("Операції за грудень".to_string());
    let chat = Some("c-1".to_string());
    // Порожнє серцебиття екрана не чіпає.
    assert_eq!(
        ran.screen,
        [
            ("Дивлюся на витрати".to_string(), looks, chat.clone()),
            (
                "Дивлюся на витрати. Разом 41 996 грн.".to_string(),
                None,
                chat
            ),
        ]
    );
    assert!(*host.asked.lock().unwrap() == [question()]);
    assert_eq!(*host.seen.lock().unwrap(), [0, 1, 1]);
}

#[test]
fn replaced_name_rewrites_and_shorter_text_does_not_blink() {
    let host = Arc::new(AskHost::playing([
        news("Клієнт К1 винен гроші "),
        // Коротший початок уже показаного: нічого не перемальовуємо.
        news("Клієнт К1 вин"),
        news("Клієнт Ромашка винен гроші "),
        done("Клієнт Ромашка винен гроші."),
    ]));
    let ran = asked(host);
    let texts: Vec<&str> = ran.screen.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Клієнт К1 винен гроші",
            "Клієнт Ромашка винен гроші",
            "Клієнт Ромашка винен гроші."
        ]
    );
}

#[test]
fn refusals() {
    let off = AskHost {
        refuse: true,
        ..AskHost::default()
    };
    let ran = asked(Arc::new(off));
    assert_eq!((ran.told, ran.served), (Ok(Told::Off), Ok(Served::Ask)));

    for (look, told) in [
        (Look::Off, Told::Off),
        (Look::Silent, Told::Silent),
        (Look::Missing, Told::Missing),
    ] {
        // Посеред відповіді, після вже показаного.
        let host = AskHost::playing([news("Перше слово "), look.clone()]);
        let ran = asked(Arc::new(host));
        assert_eq!(ran.text(), "Перше слово", "{look:?}");
        assert_eq!((ran.told, ran.served), (Ok(told), Ok(Served::Ask)));
    }

    for end in [
        End::Stopped,
        End::Failed("Ліміт вичерпано".into()),
        End::Refused("Порадник зайнятий".into()),
    ] {
        let host = AskHost::playing([Look::News(progress(1, "", Some(end.clone())))]);
        let ran = asked(Arc::new(host));
        assert_eq!(ran.told, Ok(Told::End(end)));
        assert_eq!(ran.served, Ok(Served::Ask));
    }
}

#[test]
fn revoked_at_start_and_midway() {
    let host = Arc::new(AskHost::playing([done("таємне")]));
    host.revoked.store(true, Ordering::SeqCst);
    for ran in [
        asked(host.clone()),
        followed(host.clone()),
        stopped(host.clone()),
    ] {
        assert_eq!(
            (ran.told, ran.served),
            (Ok(Told::Revoked), Ok(Served::Revoked))
        );
        assert!(ran.screen.is_empty());
    }
    assert!(host.asked.lock().unwrap().is_empty());
    assert!(host.stopped.lock().unwrap().is_empty());

    // Відкликали, поки `watch` спав: нового тексту телефон уже не дістає.
    let host = AskHost::playing([news("Перше слово ")]);
    host.script
        .lock()
        .unwrap()
        .push_back(Act(done("Перше слово і таємне"), true));
    let ran = asked(Arc::new(host));
    assert_eq!(ran.text(), "Перше слово");
    assert_eq!(
        (ran.told, ran.served),
        (Ok(Told::Revoked), Ok(Served::Revoked))
    );
}

#[test]
fn revoked_while_host_thinks() {
    let host = |refuse, stops| {
        Arc::new(AskHost {
            refuse,
            stops,
            revoke_in_call: true,
            ..AskHost::default()
        })
    };
    // Відмова `Host` не має ховати відкликання за «вимкнено» чи «немає такого».
    for ran in [
        asked(host(true, false)),
        stopped(host(false, false)),
        stopped(host(false, true)),
    ] {
        assert_eq!(
            (ran.told, ran.served),
            (Ok(Told::Revoked), Ok(Served::Revoked))
        );
    }
    let off = AskHost::default();
    off.script.lock().unwrap().push_back(Act(Look::Off, true));
    assert_eq!(followed(Arc::new(off)).told, Ok(Told::Revoked));
}

#[test]
fn forgotten_device_gets_nothing() {
    let host = Arc::new(AskHost::playing([news("Перше слово "), done("усе")]));
    let forget = host.clone();
    let ran = exchange(host, |c, screen| {
        let mut each = record(screen);
        let gone = |s: Shown<'_>| {
            forget.gone.store(true, Ordering::SeqCst);
            each(s);
        };
        ask_with(c, &ID, &key(), &question(), gone, &limits())
    });
    assert_eq!(ran.told, Err(Error::Closed));
    assert_eq!(ran.served, Err(Error::Unknown));
}

#[test]
fn stop_is_accepted_or_missing() {
    let host = Arc::new(AskHost {
        stops: true,
        ..AskHost::default()
    });
    let ran = stopped(host.clone());
    assert_eq!(ran.told, Ok(Told::End(End::Stopped)));
    assert_eq!(ran.served, Ok(Served::Ask));
    assert_eq!(*host.stopped.lock().unwrap(), [Q]);
    assert_eq!(
        stopped(Arc::new(AskHost::default())).told,
        Ok(Told::Missing)
    );
}

#[test]
fn old_host_answers_off() {
    let host = FakeHost::ready(b"x");
    assert_eq!(asked(host.clone()).told, Ok(Told::Off));
    assert_eq!(followed(host.clone()).told, Ok(Told::Off));
    // Зупиняти такому нема чого.
    assert_eq!(stopped(host).told, Ok(Told::Missing));
}

#[test]
fn repeated_number_goes_the_same_way() {
    let host = Arc::new(AskHost::playing([done("Так."), done("Так.")]));
    for _ in 0..2 {
        let ran = asked(host.clone());
        assert_eq!(ran.told, Ok(Told::End(End::Done)));
        assert_eq!(ran.text(), "Так.");
    }
    assert!(*host.asked.lock().unwrap() == [question(), question()]);
}

/// Перший кадр питання.
fn head(kind: u8, len: usize) -> Vec<u8> {
    let mut m = vec![3, kind];
    m.extend_from_slice(&Q);
    m.extend_from_slice(&u32::try_from(len).unwrap().to_be_bytes());
    m
}

/// Телефон із довільними кадрами. `talk` — що робити після них.
fn raw(
    host: Arc<dyn Host>,
    limits: Limits,
    frames: Vec<Vec<u8>>,
    talk: impl FnOnce(&mut Channel<'_, TcpConn>),
) -> Result<Served, Error> {
    let (mut phone, mac) = pair_conns();
    let server = serve_ask(mac, host, limits);
    let intro = hello(KIND_SESSION, &ID);
    crate::write_frame(&mut phone, &intro).unwrap();
    let mut ch = Channel::initiate(&mut phone, &key(), &intro).unwrap();
    for f in frames {
        if ch.send(&f).is_err() {
            break;
        }
    }
    talk(&mut ch);
    drop(phone);
    server.join().unwrap()
}

#[test]
fn follow_after_a_break_gets_everything() {
    let host = Arc::new(AskHost::playing([news("Перша частина, ")]));
    let got = raw(host.clone(), limits(), vec![head(1, 0)], |ch| {
        assert_eq!(ch.recv().unwrap()[0], 9);
        // Обрив без підтвердження.
    });
    assert_eq!(got, Err(Error::Closed));
    host.script
        .lock()
        .unwrap()
        .push_back(Act(done("Перша частина, друга."), false));
    let ran = followed(host.clone());
    assert_eq!(ran.told, Ok(Told::End(End::Done)));
    assert_eq!(ran.text(), "Перша частина, друга.");
    // Нове з'єднання питає від нуля.
    assert_eq!(*host.seen.lock().unwrap(), [0, 0]);
    assert!(host.asked.lock().unwrap().is_empty());
}

#[test]
fn silent_phone_is_dropped_after_beat() {
    let host = Arc::new(AskHost::playing([news("Слово ")]));
    let start = Instant::now();
    let got = raw(host, short_limits(), vec![head(1, 0)], |ch| {
        ch.recv().unwrap();
        // Тримаємо з'єднання й мовчимо, доки Mac сам не закриє.
        assert_eq!(ch.recv(), Err(Error::Closed));
    });
    assert_eq!(got, Err(Error::Io(ErrorKind::TimedOut)));
    assert!(start.elapsed() < Duration::from_secs(4));
}

#[test]
fn anything_but_seen_breaks_the_exchange() {
    for reply in [vec![1], vec![4, 0], vec![3]] {
        let host = Arc::new(AskHost::playing([news("Слово "), done("Слово і все")]));
        let got = raw(host, limits(), vec![head(1, 0)], |ch| {
            ch.recv().unwrap();
            ch.send(&reply).unwrap();
            assert!(ch.recv().is_err());
        });
        assert_eq!(got, Err(Error::Protocol));
    }
}

/// Мережа, якої не має торкнутися жоден байт.
struct NoNetwork;
impl Read for NoNetwork {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        panic!("читання")
    }
}
impl Write for NoNetwork {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        panic!("запис")
    }
    fn flush(&mut self) -> io::Result<()> {
        panic!("запис")
    }
}
impl Conn for NoNetwork {
    fn limit(&mut self, _: Duration) -> Result<(), Error> {
        panic!("строк")
    }
}

fn unfit() -> Vec<Question> {
    let with = |text: &str| Question {
        text: text.into(),
        ..question()
    };
    let chat = |chat: &str| Question {
        chat: Some(chat.into()),
        ..question()
    };
    vec![
        with(""),
        with(" \n "),
        with(&"а".repeat(MAX_QUESTION / 2 + 1)),
        with("a\u{0}b"),
        with("a\rb"),
        with("a\tb"),
        with("a\u{202e}b"),
        with("a\u{2028}b"),
        chat(""),
        chat("a b"),
        chat("ї"),
        chat(&"a".repeat(65)),
        picked("", "high"),
        picked("a\nb", "high"),
        picked("a\u{202e}b", "high"),
        picked(&"a".repeat(201), "high"),
        picked("sonnet", ""),
        picked("sonnet", "High"),
        picked("sonnet", "--effort"),
        picked("sonnet", &"a".repeat(17)),
    ]
}

fn picked(model: &str, effort: &str) -> Question {
    Question {
        model: Some(model.into()),
        effort: Some(effort.into()),
        ..question()
    }
}

#[test]
fn unfit_question_never_leaves_the_phone() {
    for q in unfit() {
        let got = ask_with(&mut NoNetwork, &ID, &key(), &q, |_| {}, &limits());
        assert!(matches!(got, Ok(Told::End(End::Refused(_)))), "{got:?}");
    }
    let fit = Question {
        chat: Some("A-z_09".into()),
        text: "а".repeat(MAX_QUESTION / 2),
        ..picked("qwen/qwen3-30b@4bit", "xhigh")
    };
    assert!(fit.check());
}

#[test]
fn choice_travels_with_the_question() {
    for q in [picked("qwen/qwen3-30b@4bit", "xhigh"), question()] {
        let host = Arc::new(AskHost::playing([done("Так.")]));
        let ran = exchange(host.clone(), |c, screen| {
            ask_with(c, &ID, &key(), &q, record(screen), &limits())
        });
        assert_eq!(ran.told, Ok(Told::End(End::Done)));
        assert!(*host.asked.lock().unwrap() == [q]);
    }
}

#[test]
fn question_without_choice_is_the_old_one() {
    // Старша апка на Mac відхиляє незнайомі поля, старша на телефоні їх не шле.
    let old = r#"{"chat":null,"text":"a"}"#;
    let body: Body = serde_json::from_str(old).unwrap();
    assert!(body.model.is_none() && body.effort.is_none());
    assert_eq!(serde_json::to_string(&body).unwrap(), old);
}

/// Кадри «спитати» з готовим тілом.
fn body(json: &[u8]) -> Vec<Vec<u8>> {
    let mut frames = vec![head(0, json.len())];
    frames.extend(json.chunks(MAX_PLAIN).map(<[u8]>::to_vec));
    frames
}

#[test]
fn mac_refuses_unfit_and_unreadable_questions() {
    let mut jsons: Vec<Vec<u8>> = unfit()
        .into_iter()
        .map(|q| {
            serde_json::to_vec(&serde_json::json!({
            "chat": q.chat, "text": q.text, "model": q.model, "effort": q.effort}))
            .unwrap()
        })
        .filter(|j| j.len() <= MAX_ASK)
        .collect();
    for broken in [
        "не JSON",
        r#"{"chat":null}"#,
        r#"{"chat":null,"text":"a","more":1}"#,
        r#"{"chat":null,"text":"a"} {}"#,
        r#"{"chat":1,"text":"a"}"#,
    ] {
        jsons.push(broken.into());
    }
    for json in jsons {
        let host = Arc::new(AskHost::default());
        let got = raw(host.clone(), limits(), body(&json), |ch| {
            let step = ch.recv().unwrap();
            assert_eq!(step[0], 9);
            let step = String::from_utf8(step[1..].to_vec()).unwrap();
            assert!(step.contains(r#""kind":"refused""#), "{step}");
            ch.send(&[4]).unwrap();
        });
        assert_eq!(got, Ok(Served::Ask));
        assert!(host.asked.lock().unwrap().is_empty());
    }
}

#[test]
fn broken_frames_from_the_phone() {
    let bad = |frames: Vec<Vec<u8>>, want: Error| {
        let host = Arc::new(AskHost::playing([done("таємне")]));
        let got = raw(host.clone(), short_limits(), frames, |ch| {
            assert!(ch.recv().is_err());
        });
        assert_eq!(got, Err(want));
        assert!(host.asked.lock().unwrap().is_empty());
        assert!(host.stopped.lock().unwrap().is_empty());
    };
    bad(vec![head(0, MAX_ASK + 1)], Error::TooLarge);
    bad(vec![head(1, u32::MAX as usize)], Error::TooLarge);
    bad(vec![head(0, 0)], Error::Protocol);
    bad(vec![head(1, 1), b"x".to_vec()], Error::Protocol);
    bad(vec![head(2, 1), b"x".to_vec()], Error::Protocol);
    bad(vec![head(3, 0)], Error::Protocol);
    bad(vec![head(1, 0)[..21].to_vec()], Error::Protocol);
    bad(vec![[head(0, 2), b"{}".to_vec()].concat()], Error::Protocol);
    bad(vec![vec![3]], Error::Protocol);
    bad(vec![head(0, 4), vec![]], Error::Protocol);
    bad(vec![head(0, 1), b"{}".to_vec()], Error::Protocol);
}

/// Mac із чужою поведінкою: приймає питання й шле що завгодно.
fn hostile(kind_stop: bool, messages: Vec<Vec<u8>>) -> (Result<Told, Error>, Vec<String>) {
    let (mut phone, mut mac) = pair_conns();
    let server = thread::spawn(move || {
        let intro = read_frame(&mut mac).unwrap();
        let mut ch = Channel::respond(&mut mac, &key(), &intro).unwrap();
        ch.recv().unwrap();
        if !kind_stop {
            ch.recv().unwrap();
        }
        for m in messages {
            if ch.send(&m).is_err() || ch.recv().is_err() {
                break;
            }
        }
    });
    let mut texts = Vec::new();
    let got = if kind_stop {
        stop_with(&mut phone, &ID, &key(), &Q, &short_limits())
    } else {
        let each = |s: Shown<'_>| texts.push(s.text.to_string());
        ask_with(&mut phone, &ID, &key(), &question(), each, &limits())
    };
    drop(phone);
    server.join().unwrap();
    (got, texts)
}

fn step(json: &str) -> Vec<u8> {
    [&[9], json.as_bytes()].concat()
}

#[test]
fn phone_distrusts_the_mac() {
    let ok = r#"{"keep":0,"add":"ї","chat":null,"looks":null,"end":null}"#;
    let long_looks = format!(r#"{{"keep":0,"add":"","looks":"{}"}}"#, "а".repeat(201));
    let long_why = format!(
        r#"{{"keep":0,"add":"","end":{{"kind":"failed","why":"{}"}}}}"#,
        "a".repeat(201)
    );
    let protocol = [
        vec![vec![9]],
        vec![step("x")],
        vec![step(r#"{"keep":0,"add":""}x"#)],
        vec![step(r#"{"keep":1,"add":""}"#)],
        // Посеред літери.
        vec![step(ok), step(r#"{"keep":1,"add":""}"#)],
        vec![step(r#"{"keep":-1,"add":""}"#)],
        vec![step(r#"{"keep":0,"add":"","chat":"a b"}"#)],
        vec![step(r#"{"keep":0,"add":"","looks":"a\nb"}"#)],
        vec![step(&long_looks)],
        vec![step(&long_why)],
        vec![step(
            r#"{"keep":0,"add":"","end":{"kind":"refused","why":"a\u202eb"}}"#,
        )],
        vec![step(r#"{"keep":0,"add":"","end":{"kind":"later"}}"#)],
        vec![vec![42]],
        vec![vec![11]],
        vec![vec![7, 0]],
        vec![vec![5]],
    ];
    for messages in protocol {
        let case = format!("{messages:?}");
        assert_eq!(hostile(false, messages).0, Err(Error::Protocol), "{case}");
    }

    let add = "a".repeat(60_000);
    let endless = (0..=MAX_SHOWN / add.len())
        .map(|i| step(&format!(r#"{{"keep":{},"add":"{add}"}}"#, i * add.len())))
        .collect();
    assert_eq!(hostile(false, endless).0, Err(Error::TooLarge));

    // Після `end` телефон нічого не читає; зайві поля новішого Mac не заважають.
    let last = r#"{"keep":0,"add":"усе","more":1,"end":{"kind":"done"}}"#;
    let extra = step(r#"{"keep":0,"add":"зайве"}"#);
    let (got, texts) = hostile(false, vec![step(last), extra.clone()]);
    assert_eq!(got, Ok(Told::End(End::Done)));
    assert_eq!(texts, ["усе"]);

    for messages in [vec![extra], vec![vec![11, 0]], vec![vec![]]] {
        assert_eq!(hostile(true, messages).0, Err(Error::Protocol));
    }
    assert_eq!(hostile(true, vec![vec![8]]).0, Ok(Told::Silent));
}

#[test]
fn silent_mac_hits_phone_beat() {
    let (mut phone, mut mac) = pair_conns();
    let server = thread::spawn(move || {
        let intro = read_frame(&mut mac).unwrap();
        let mut ch = Channel::respond(&mut mac, &key(), &intro).unwrap();
        ch.recv().unwrap();
        let _ = mac.read_to_end(&mut Vec::new());
    });
    let start = Instant::now();
    let got = follow_with(&mut phone, &ID, &key(), &Q, |_| {}, &short_limits());
    drop(phone);
    server.join().unwrap();
    assert_eq!(got, Err(Error::Io(ErrorKind::TimedOut)));
    assert!(start.elapsed() < Duration::from_secs(4));
}

#[test]
fn numbers_arriving_by_letter_never_show() {
    // Контрольні цифри хибні навмисно: справжній номер зупинив би privacy_check.
    let full = "Картка 4111 1111 1111 1112, рахунок UA12 3456 7890 1234 5678 9012 3456 7, \
                IBAN DE00 1234 5678 1234 5678 90, тел. +38 050 123 45 67. Усе.";
    let ends = full.char_indices().map(|(i, _)| i).skip(1);
    let looks = ends.map(|i| news(&full[..i])).chain([done(full)]);
    let ran = asked(Arc::new(AskHost::playing(looks)));
    assert_eq!(ran.told, Ok(Told::End(End::Done)));
    let whole = mask(full);
    assert_eq!(ran.text(), whole);
    assert!(!whole.chars().any(|c| c.is_ascii_digit()), "{whole}");
    for (text, ..) in &ran.screen {
        assert!(whole.starts_with(text.as_str()), "{text}");
    }
}

#[test]
fn long_text_is_cut_into_frames() {
    let text = "\"лапки\" \\ і рядок\n".repeat(4_000);
    let ran = asked(Arc::new(AskHost::playing([done(&text)])));
    assert_eq!(ran.told, Ok(Told::End(End::Done)));
    assert_eq!(ran.text(), text);
    assert!(ran.screen.len() > 5, "{}", ran.screen.len());

    // Відкликання чи заборона між шматками обриває довгу відповідь.
    type Flag = fn(&AskHost) -> &AtomicBool;
    let stops: [(Flag, Told); 2] = [
        (|h| &h.revoked, Told::Revoked),
        (|h| &h.forbidden, Told::Off),
    ];
    for (flag, told) in stops {
        let host = Arc::new(AskHost::playing([done(&text)]));
        let mac = host.clone();
        let ran = exchange(host, |c, screen| {
            let mut each = record(screen);
            let once = |s: Shown<'_>| {
                flag(&mac).store(true, Ordering::SeqCst);
                each(s);
            };
            follow_with(c, &ID, &key(), &Q, once, &limits())
        });
        assert_eq!(ran.told, Ok(told));
        assert_eq!(ran.screen.len(), 1);
    }
}

// «Стоп» чи збій посеред номера: дописувати вже нікому, і маска його не впізнає.
#[test]
fn a_broken_answer_never_ends_with_half_a_number() {
    let text = "Гроші пішли на картку 4111 1111 11";
    for end in [End::Stopped, End::Failed("Ліміт вичерпано".into())] {
        let ran = asked(Arc::new(AskHost::playing([Look::News(progress(
            1,
            text,
            Some(end.clone()),
        ))])));
        assert_eq!(ran.told, Ok(Told::End(end)));
        assert_eq!(ran.text(), "Гроші пішли на картку");
    }
    let ran = asked(Arc::new(AskHost::playing([done("Разом 41 996")])));
    assert_eq!(ran.text(), "Разом 41 996");
}

#[test]
fn an_answer_cannot_turn_the_text_around() {
    let ran = asked(Arc::new(AskHost::playing([done(
        "сума \u{202e}001\u{2066} грн\nі все",
    )])));
    assert_eq!(ran.text(), "сума  001  грн\nі все");
}

#[test]
fn too_long_answer_ends_as_failed() {
    let text = "слово ".repeat(MAX_ANSWER / "слово ".len() + 10);
    let ran = asked(Arc::new(AskHost::playing([news(&text), done("не дійде")])));
    let Ok(Told::End(End::Failed(why))) = &ran.told else {
        panic!("{:?}", ran.told);
    };
    assert!(why.contains("задовга"), "{why}");
    assert_eq!(ran.served, Ok(Served::Ask));
    let shown = ran.text();
    assert!(shown.len() <= MAX_ANSWER && shown.len() > MAX_ANSWER - 32);
    assert!(text.starts_with(shown));
}

#[test]
fn why_and_looks_are_masked_and_cut() {
    let secret = format!("4111 1111 1111 1112\u{202e}\n{}", "ї".repeat(300));
    let mut failed = progress(1, "", Some(End::Failed(secret.clone())));
    failed.looks = Some(secret);
    failed.chat = Some("не номер".into());
    let ran = asked(Arc::new(AskHost::playing([Look::News(failed)])));
    let Ok(Told::End(End::Failed(why))) = &ran.told else {
        panic!("{:?}", ran.told);
    };
    assert!(why.starts_with("•••  ї") && why.len() <= 200, "{why}");
    let (_, looks, chat) = &ran.screen[0];
    let looks = looks.as_deref().unwrap();
    assert!(looks.starts_with("•••  ї"), "{looks}");
    assert_eq!(looks.chars().count(), 200);
    assert_eq!(*chat, None);
}

#[test]
fn control_characters_in_answer_become_spaces() {
    let ran = asked(Arc::new(AskHost::playing([done("а\tб\r\nв\u{1b}г")])));
    assert_eq!(ran.text(), "а б \nв г");
}

#[test]
fn debug_says_nothing() {
    let p = progress(1, "таємне", Some(End::Failed("таємне".into())));
    let shown = Shown {
        text: "таємне",
        looks: None,
        chat: None,
    };
    let all = format!(
        "{:?} {p:?} {:?} {shown:?} {:?}",
        question(),
        Look::News(p.clone()),
        Told::End(End::Refused("таємне".into())),
    );
    assert_eq!(
        all,
        "Question(…) Progress(…) News(…) Shown(…) End(Refused(…))"
    );
}
