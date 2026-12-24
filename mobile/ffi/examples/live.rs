//! «iPhone» у консолі: справжній міст і справжня мережа проти «Гроші тест».
//!
//! ЛИШЕ ДЛЯ ШТУЧНИХ ДАНИХ. Ключі тут лежать у файлі (права 0600), бо Keychain
//! потребує підписаної апки, тому порт — лише тестової збірки: до справжніх
//! «Грошей» цей приклад не підключиться.
//!
//! ```text
//! live pair ТЕКА < текст-QR     підключитися; цифри ввести в «Гроші тест»
//! live look ТЕКА                що віддає Mac
//! live play ТЕКА                усі зміни підряд, кожну звірено з новим знімком
//! live hold ТЕКА                підготувати зміну, чекати Enter і відправити
//! live ask ТЕКА ТЕКСТ           спитати «Порадника» в новій розмові
//! live ask-chat ТЕКА НОМЕР ТЕКСТ   те саме в наявній
//! live ask-with ТЕКА МОДЕЛЬ РІВЕНЬ ТЕКСТ   у новій, із вибором моделі й effort
//! live follow ТЕКА ID           дочитати відповідь
//! live stop ТЕКА ID             зупинити її
//! ```

use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use groshi_phone::{
    pair, AnswerEvents, Answered, DraftError, Drafts, EstimateField, FormFieldId, FormInput,
    FormKind, InvoiceField, Ledger, Live as Shown, OpCard, OpFilter, OpSort, OpTagKind, OpsQuery,
    Outgoing, PairEvents, Period, Phone, ProjectFilter, ProjectRow, ProjectState, RowField, Run,
    Sent, SentKind, TextBlock,
};

const TEST_PORT: u16 = 47614;
const CLIENT: &str = "Перевірка звʼязку";
const TASK: &str = "Монтаж «live» & <b>знаки</b>";

type Res<T> = Result<T, String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["pair", dir] => pair_with(Path::new(dir)),
        ["look", dir] => Live::open(dir).and_then(|l| l.look()),
        ["play", dir] => Live::open(dir).and_then(|mut l| l.play()),
        ["hold", dir] => Live::open(dir).and_then(|mut l| l.hold()),
        ["ask", dir, text] => Live::open(dir).and_then(|l| l.ask(None, text, None)),
        ["ask-chat", dir, chat, text] => {
            Live::open(dir).and_then(|l| l.ask(Some(chat.into()), text, None))
        }
        ["ask-with", dir, model, effort, text] => {
            Live::open(dir).and_then(|l| l.ask(None, text, Some((model, effort))))
        }
        ["follow", dir, id] => Live::open(dir).and_then(|l| l.follow(id)),
        ["stop", dir, id] => Live::open(dir).and_then(|l| l.stop(id)),
        _ => {
            Err("вжиток: live pair|look|play|hold|ask|ask-chat|ask-with|follow|stop ТЕКА …".into())
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("помилка: {why}");
            ExitCode::FAILURE
        }
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(bytes)
}

struct ToFile(PathBuf);

impl PairEvents for ToFile {
    fn show_code(&self, code: String) {
        println!("цифри для «Гроші тест»: {code}");
    }

    fn store(&self, keys: Vec<u8>) -> bool {
        write_private(&self.0, &keys).is_ok()
    }
}

fn pair_with(dir: &Path) -> Res<()> {
    let mut qr = String::new();
    io::stdin()
        .read_to_string(&mut qr)
        .map_err(|e| e.to_string())?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let events = Arc::new(ToFile(dir.join("keys")));
    pair(qr.trim().into(), TEST_PORT, events).map_err(|e| e.to_string())?;
    println!("підключено");
    Ok(())
}

fn plain(body: &[TextBlock]) -> String {
    let line = |runs: &[Run]| runs.iter().map(|r| r.text.as_str()).collect::<String>();
    body.iter()
        .map(|b| match b {
            TextBlock::Head { runs, .. } | TextBlock::Text { runs } => line(runs),
            TextBlock::Item { mark, runs } => format!("{mark} {}", line(runs)),
            TextBlock::Table { head, rows } => std::iter::once(head)
                .chain(rows)
                .map(|row| {
                    let cells: Vec<_> = row.iter().map(|c| line(&c.runs)).collect();
                    cells.join(" | ")
                })
                .collect::<Vec<_>>()
                .join("\n"),
            TextBlock::Code { text, .. } => text.clone(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Друкує кожен стан відповіді й памʼятає останній.
#[derive(Default)]
struct Printed(Mutex<String>);

impl AnswerEvents for Printed {
    fn show(&self, live: Shown) {
        let text = plain(&live.body);
        println!(
            "  {} знаків · …{:?} · дивиться: {} · розмова: {}",
            text.chars().count(),
            text.chars()
                .skip(text.chars().count().saturating_sub(24))
                .collect::<String>(),
            live.looks.as_deref().unwrap_or("—"),
            live.chat.as_deref().unwrap_or("—"),
        );
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = text;
    }
}

impl Printed {
    fn finish(&self, end: Answered) {
        println!("{}", self.0.lock().unwrap_or_else(PoisonError::into_inner));
        let (kind, why) = match end {
            Answered::Done => ("готово", String::new()),
            Answered::Stopped => ("зупинено", String::new()),
            Answered::Failed { why } => ("помилка", why),
            Answered::Refused { why } => ("відмова", why),
            Answered::Missing => ("Mac такого не памʼятає", String::new()),
            Answered::Off => ("питання вимкнені", String::new()),
            Answered::Revoked => ("телефон відʼєднано", String::new()),
            Answered::Lost { why } => ("звʼязок утрачено", why),
            Answered::Closed => ("закрито", String::new()),
        };
        println!("кінець: {kind} {why}");
    }
}

fn check(what: &str, ok: bool) -> Res<()> {
    println!("{} {what}", if ok { "✓" } else { "✗" });
    if ok {
        Ok(())
    } else {
        Err(format!("не збіглося: {what}"))
    }
}

struct Live {
    dir: PathBuf,
    phone: Arc<Phone>,
    drafts: Arc<Drafts>,
}

impl Live {
    fn open(dir: &str) -> Res<Live> {
        let dir = PathBuf::from(dir);
        let keys = fs::read(dir.join("keys")).map_err(|_| "спершу live pair")?;
        let phone = Phone::unlock(keys).map_err(|e| e.to_string())?;
        let drafts = phone.drafts(Vec::new()).map_err(|e| e.to_string())?;
        Ok(Live { dir, phone, drafts })
    }

    fn ledger(&self) -> Res<Arc<Ledger>> {
        self.phone
            .fetch()
            .map(|f| f.ledger)
            .map_err(|e| e.to_string())
    }

    fn rows(&self, l: &Ledger) -> Vec<ProjectRow> {
        let groups = l.projects(ProjectFilter::All, None).groups;
        groups.into_iter().flat_map(|g| g.rows).collect()
    }

    fn send(&self, out: &Outgoing) -> Res<Sent> {
        // Як і в апці: спершу файл, потім мережа.
        write_private(&self.dir.join("drafts"), &out.sealed).map_err(|e| e.to_string())?;
        let sent = self.phone.send(self.drafts.clone(), out.request.clone());
        println!("  Mac: {:?} — {}", sent.kind, sent.message.text);
        Ok(sent)
    }

    fn done(&self, what: &str, out: Result<Outgoing, groshi_phone::DraftError>) -> Res<Sent> {
        let sent = self.send(&out.map_err(|e| format!("{what}: {e}"))?)?;
        check(what, sent.kind == SentKind::Done)?;
        Ok(sent)
    }

    fn ask(&self, chat: Option<String>, text: &str, pick: Option<(&str, &str)>) -> Res<()> {
        let (l, d) = (self.ledger()?, &self.drafts);
        if let Some((model, effort)) = pick {
            d.pick_model(l.clone(), chat.clone(), model.into());
            d.pick_effort(l.clone(), chat.clone(), effort.into());
        }
        d.set_question(chat.clone(), text.into());
        let asked = d.begin_ask(l, chat, now()).map_err(|e| e.to_string())?;
        println!("чим: {}", asked.who.as_deref().unwrap_or("як на Mac"));
        // Як і в апці: спершу файл, потім мережа.
        let sealed = self.drafts.sealed().map_err(|e| e.to_string())?;
        write_private(&self.dir.join("drafts"), &sealed).map_err(|e| e.to_string())?;
        println!("питання {}", asked.id);
        let printed = Arc::new(Printed::default());
        let end = self.phone.ask(asked, printed.clone());
        printed.finish(end);
        Ok(())
    }

    fn follow(&self, id: &str) -> Res<()> {
        let printed = Arc::new(Printed::default());
        let end = self.phone.follow(id.into(), printed.clone());
        printed.finish(end);
        Ok(())
    }

    fn stop(&self, id: &str) -> Res<()> {
        check("Mac зупинив", self.phone.stop_ask(id.into()))
    }

    fn look(&self) -> Res<()> {
        let l = self.ledger()?;
        let p = l.projects(ProjectFilter::All, None);
        println!("зміни дозволено: {}", p.can_change);
        for r in self.rows(&l) {
            println!(
                "{} · {} · {} · {} · {}",
                r.key, r.client, r.name, r.state_label, r.usd.text
            );
        }
        let a = l.advisor(now());
        println!(
            "питання дозволено: {}, розмов: {}",
            a.allowed,
            a.chats.len()
        );
        if let Some(p) = self.drafts.pick(l.clone(), None) {
            println!("чим спитати: {}", p.who);
            for m in &p.models {
                println!("  {} {} · {}", if m.on { "•" } else { " " }, m.id, m.name);
            }
            let efforts: Vec<_> = p.efforts.iter().map(|e| e.id.as_str()).collect();
            println!("  рівні: {}", efforts.join(", "));
        }
        for c in a.chats.iter().take(3) {
            println!("«{}» · {}", c.title.text, c.sub);
            let chat = l.chat(c.id.clone(), now());
            if let Some(m) = chat.as_ref().and_then(|c| c.msgs.last()) {
                println!("  остання: {:?}", plain(&m.body));
            }
        }
        Ok(())
    }

    /// Новий кошторис: 3 дні × 200 $, податок 5 %, курс 41.
    fn fresh(&self, l: &Arc<Ledger>, name: &str) -> Res<String> {
        let d = &self.drafts;
        let e = |e: groshi_phone::DraftError| e.to_string();
        let t = now();
        let key = d.new_estimate(l.clone(), CLIENT.into(), t).map_err(e)?.key;
        for (field, text) in [
            (EstimateField::Name, name),
            (EstimateField::Rate, "200"),
            (EstimateField::Tax, "5"),
            (EstimateField::Usd, "41"),
        ] {
            d.set_field(l.clone(), key.clone(), field, text.into(), t)
                .map_err(e)?;
        }
        let mut view = d
            .estimate(l.clone(), key.clone(), t)
            .ok_or("немає чернетки")?;
        if view.rows.is_empty() {
            view = d.add_row(l.clone(), key.clone(), t).map_err(e)?;
        }
        let row = view.rows.first().ok_or("немає рядка")?.row;
        for (field, text) in [
            (RowField::Task, TASK),
            (RowField::Rate, "200"),
            (RowField::Days, "3"),
        ] {
            d.set_row_field(l.clone(), key.clone(), row, field, text.into(), t)
                .map_err(e)?;
        }
        Ok(key)
    }

    fn play(&mut self) -> Res<()> {
        let e = |e: groshi_phone::DraftError| e.to_string();
        // Довге число маска сховала б, як номер картки.
        let name = format!("Проєкт {}", now() % 10_000);
        let l = self.ledger()?;
        let before = self.rows(&l).len();

        println!("— кошторис");
        let key = self.fresh(&l, &name)?;
        let mine = self
            .drafts
            .estimate(l.clone(), key.clone(), now())
            .ok_or("немає чернетки")?
            .totals;
        let out = self
            .drafts
            .prepare_save(l.clone(), key.clone())
            .map_err(e)?;
        let sent = self.send(&out)?;
        check("новий кошторис збережено", sent.kind == SentKind::Done)?;
        let again = self.send(&out)?;
        check(
            "повтор тієї самої команди — той самий проєкт",
            again.project == sent.project,
        )?;
        let id = sent.project.ok_or("Mac не назвав проєкту")?;
        let l = self.ledger()?;
        check(
            "проєктів стало рівно на один більше",
            self.rows(&l).len() == before + 1,
        )?;
        let mac = self
            .drafts
            .estimate(l.clone(), id.clone(), now())
            .ok_or("проєкту немає в знімку")?;
        println!(
            "  сума: телефон {}, Mac {}",
            mine.taxed.text, mac.totals.taxed.text
        );
        check(
            "сума з податком однакова",
            mac.totals.taxed.text == mine.taxed.text,
        )?;
        check(
            "гривні однакові",
            mac.totals.uah.map(|s| s.text) == mine.uah.map(|s| s.text),
        )?;
        check(
            "назва роботи дійшла без змін",
            mac.rows.first().is_some_and(|r| r.task.text == TASK),
        )?;

        println!("— скасування");
        self.done("скасовано", self.drafts.prepare_undo(l.clone()))?;
        let l = self.ledger()?;
        check(
            "проєкту знову немає",
            !self.rows(&l).iter().any(|r| r.key == id),
        )?;

        println!("— правка й конфлікт");
        let key = self.fresh(&l, &name)?;
        let sent = self.done("збережено знову", self.drafts.prepare_save(l.clone(), key))?;
        let id = sent.project.ok_or("Mac не назвав проєкту")?;
        let l = self.ledger()?;
        // Другий телефон зі старим знімком: Mac має відмовити, а не затерти.
        let late = self.phone.drafts(Vec::new()).map_err(e)?;
        late.set_field(
            l.clone(),
            id.clone(),
            EstimateField::Rate,
            "999".into(),
            now(),
        )
        .map_err(e)?;
        late.set_field(
            l.clone(),
            id.clone(),
            EstimateField::Name,
            "Чужа".into(),
            now(),
        )
        .map_err(e)?;
        let stale = late.prepare_save(l.clone(), id.clone()).map_err(e)?;
        self.drafts
            .set_field(
                l.clone(),
                id.clone(),
                EstimateField::Tax,
                "10".into(),
                now(),
            )
            .map_err(e)?;
        self.done(
            "правку збережено",
            self.drafts.prepare_save(l.clone(), id.clone()),
        )?;
        let refused = self.phone.send(late, stale.request.clone());
        println!("  Mac: {:?} — {}", refused.kind, refused.message.text);
        check(
            "застаріла правка відхилена",
            refused.kind == SentKind::Changed,
        )?;
        let l = self.ledger()?;
        let mac = self
            .drafts
            .estimate(l.clone(), id.clone(), now())
            .ok_or("проєкту немає")?;
        check(
            "на Mac лишилася перша правка",
            mac.name.text == name && mac.tax.text == "10",
        )?;

        println!("— рахунок");
        let form = self
            .drafts
            .clone()
            .invoice_form(l.clone(), id.clone(), now())
            .map_err(e)?;
        form.set_text(InvoiceField::Creg, "UA-TEST-1".into());
        let view = form.view();
        if let Some(why) = &view.blocked {
            println!("  форма: {why}");
        }
        let out = form.prepare().map_err(e)?;
        let sent = self.send(&out)?;
        check("рахунок виставлено", sent.kind == SentKind::Done)?;
        let no = sent.number.clone().ok_or("Mac не назвав номера")?;
        let total = sent.total.as_ref().map(|s| s.text.clone());
        println!("  № {no}, сума {total:?}");
        check("сума як у формі", total == view.total.map(|s| s.text))?;
        let html = sent.file.as_ref().map(|f| f.html()).unwrap_or_default();
        let text = String::from_utf8_lossy(&html).into_owned();
        check("файл прийшов і має номер", text.contains(&no))?;
        check(
            "теги з назви роботи екрановано",
            !text.contains("<b>знаки</b>"),
        )?;
        let again = self.send(&out)?;
        check(
            "повтор не виставив другого",
            again.number.as_deref() == Some(no.as_str()),
        )?;
        let l = self.ledger()?;
        let state = l
            .invoice_state(no.clone())
            .ok_or("рахунку немає в знімку")?;
        check(
            "рахунок у знімку, не оплачений",
            !state.paid && state.has_file,
        )?;
        let file = self.done(
            "файл рахунку на прохання",
            self.drafts.prepare_file(no.clone()),
        )?;
        check(
            "той самий файл",
            file.file.map(|f| f.html()).unwrap_or_default() == html,
        )?;

        println!("— оплата й стан");
        self.done(
            "оплачено",
            self.drafts.prepare_paid(l.clone(), no.clone(), true, now()),
        )?;
        let l = self.ledger()?;
        check(
            "у знімку оплачений",
            l.invoice_state(no.clone()).is_some_and(|s| s.paid),
        )?;
        self.done(
            "оплату знято",
            self.drafts
                .prepare_paid(l.clone(), no.clone(), false, now()),
        )?;
        let l = self.ledger()?;
        check(
            "у знімку знову ні",
            l.invoice_state(no).is_some_and(|s| !s.paid),
        )?;
        // Знята оплата вже повернула «чекає оплати».
        let state = |l: &Arc<Ledger>| {
            let row = self.rows(l).into_iter().find(|r| r.key == id);
            row.map(|r| r.state)
        };
        check("знову чекає оплати", state(&l) == Some(ProjectState::Done))?;
        let to = ProjectState::Active;
        self.done(
            "проєкт у роботі",
            self.drafts.prepare_status(l, id.clone(), to, None, now()),
        )?;
        let l = self.ledger()?;
        check("стан дійшов", state(&l) == Some(ProjectState::Active))?;
        self.done("стан скасовано", self.drafts.prepare_undo(l))?;
        let l = self.ledger()?;
        check("стан повернувся", state(&l) == Some(ProjectState::Done))?;

        println!("— підписки");
        let ask = |key: String, next: Option<String>| {
            let l = self.ledger()?;
            self.drafts.prepare_restore(l, key, next, now()).map_err(e)
        };
        let l = self.ledger()?;
        let had = l.regulars(now());
        for row in &had.off {
            let card = l.regular_card(now(), row.key.clone());
            let back = card.and_then(|c| c.restore).ok_or("не відновлюється")?;
            println!("  «{}», питає дату: {}", row.title, back.asks);
            let out = ask(row.key.clone(), back.next.filter(|_| back.asks))?;
            check("відновлено", self.send(&out)?.kind == SentKind::Done)?;
            check("повтор безпечний", self.send(&out)?.kind == SentKind::Done)?;
            let on = self.ledger()?.regulars(now()).active;
            check("тепер активна", on.iter().any(|r| r.key == row.key))?;
        }
        let l = self.ledger()?;
        let last = had.off.last().ok_or("немає вимкнених")?;
        check("вимкнених не лишилося", l.regulars(now()).off.is_empty())?;
        self.done("відновлення скасовано", self.drafts.prepare_undo(l))?;
        let off = self.ledger()?.regulars(now()).off;
        check(
            "вимкнена знову лише остання",
            off.len() == 1 && off.iter().all(|r| r.key == last.key),
        )?;

        let own = self.ledger()?.regulars(now()).active;
        let one = own.first().ok_or("немає активних")?;
        let l = self.ledger()?;
        let card = l.regular_card(now(), one.key.clone());
        check("вимкнути можна", card.is_some_and(|c| c.can_off))?;
        println!("  «{}»", one.title);
        let out = self
            .drafts
            .prepare_switch_off(l, one.key.clone())
            .map_err(e)?;
        check("вимкнено", self.send(&out)?.kind == SentKind::Done)?;
        check("повтор безпечний", self.send(&out)?.kind == SentKind::Done)?;
        let l = self.ledger()?;
        let r = l.regulars(now());
        check(
            "тепер серед вимкнених",
            r.off.iter().any(|x| x.key == one.key) && !r.active.iter().any(|x| x.key == one.key),
        )?;
        self.done("вимкнення скасовано", self.drafts.prepare_undo(l))?;
        let on = self.ledger()?.regulars(now()).active;
        check("знову активна", on.iter().any(|r| r.key == one.key))?;
        self.pack()?;
        println!("усе збіглося");
        Ok(())
    }

    /// Заповнити форму й відправити. Назв і сум у вивід не пускаємо.
    fn form(&self, kind: FormKind, fields: &[(FormFieldId, &str)]) -> Res<Sent> {
        let l = self.ledger()?;
        for (id, text) in fields {
            self.drafts
                .set_form(l.clone(), kind.clone(), *id, (*text).into(), now())
                .ok_or("форми немає")?;
        }
        let out = self.drafts.prepare_form(l, kind, now());
        self.step(out)
    }

    fn step(&self, out: Result<Outgoing, DraftError>) -> Res<Sent> {
        let out = out.map_err(|e| e.to_string())?;
        let sent = self.send(&out)?;
        check("Mac прийняв", sent.kind == SentKind::Done)?;
        Ok(sent)
    }

    fn undo(&self) -> Res<()> {
        let l = self.ledger()?;
        self.step(self.drafts.prepare_undo(l)).map(|_| ())
    }

    /// Що стоїть у полі форми з нинішнього знімка.
    fn field(&self, kind: FormKind, id: FormFieldId) -> Res<String> {
        let l = self.ledger()?;
        let view = self.drafts.form(l, kind, now()).ok_or("форми немає")?;
        let found = view.fields.into_iter().find(|f| f.id == id);
        let found = found.ok_or("поля немає")?;
        Ok(match found.input {
            FormInput::Day { iso, .. } => iso.unwrap_or_default(),
            _ => found.field.text,
        })
    }

    fn places(&self, l: &Ledger) -> Vec<u32> {
        let q = OpsQuery {
            filter: OpFilter::All,
            query: String::new(),
            period: Period::All,
            cat: None,
            sub: None,
            merchant: None,
            regular: None,
            counted: false,
            sort: OpSort::Date,
            ascending: false,
        };
        let days = l.ops(now(), q).days;
        days.iter().flat_map(|d| &d.rows).map(|r| r.id).collect()
    }

    /// Картка операції за номером у свіжому знімку.
    fn card(&self, id: &str) -> Res<OpCard> {
        let l = self.ledger()?;
        let at = l.find_op(id.into()).ok_or("операції немає")?;
        l.op_card(at, now()).ok_or_else(|| "картки немає".into())
    }

    /// Перша операція, яка підходить.
    fn op(&self, fits: impl Fn(&OpCard) -> bool) -> Res<Option<String>> {
        let l = self.ledger()?;
        Ok(self.places(&l).into_iter().find_map(|at| {
            let card = l.op_card(at, now())?;
            fits(&card).then(|| card.edit.map(|e| e.id)).flatten()
        }))
    }

    /// Нові види змін: кожну звірено з новим знімком і скасовано.
    fn pack(&self) -> Res<()> {
        use FormFieldId as F;
        println!("— знайдені підписки");
        let finds = self.ledger()?.regulars(now()).finds;
        if let Some(find) = finds.first() {
            let there = |mine: bool| -> Res<bool> {
                let r = self.ledger()?.regulars(now());
                let rows = if mine {
                    r.active.iter().chain(&r.stopped).collect::<Vec<_>>()
                } else {
                    r.off.iter().collect()
                };
                Ok(rows.iter().any(|x| x.key == find.key)
                    && !r.finds.iter().any(|x| x.key == find.key))
            };
            for mine in [true, false] {
                let l = self.ledger()?;
                self.step(self.drafts.prepare_find(l, find.key.clone(), mine))?;
                check("відповідь у знімку", there(mine)?)?;
                self.undo()?;
                let back = self.ledger()?.regulars(now()).finds;
                check("знову знайдена", back.iter().any(|x| x.key == find.key))?;
            }
        } else {
            println!("  знахідок немає: пропущено");
        }

        println!("— нова підписка й правка");
        let today = self.field(FormKind::NewDebt, F::Day)?;
        let count = || -> Res<usize> {
            let r = self.ledger()?.regulars(now());
            Ok(r.active.len() + r.stopped.len())
        };
        let had = count()?;
        self.form(
            FormKind::NewSubscription,
            &[
                (F::Name, "Перевірка live"),
                (F::Amount, "5"),
                (F::Day, &today),
            ],
        )?;
        check("підписок на одну більше", count()? == had + 1)?;
        self.undo()?;
        check("знову стільки ж", count()? == had)?;
        let own = self.ledger()?.regulars(now()).active;
        let one = own.first().ok_or("немає активних")?.key.clone();
        let kind = FormKind::Subscription { key: one };
        let was = self.field(kind.clone(), F::Note)?;
        self.form(kind.clone(), &[(F::Note, "перевірка live")])?;
        check(
            "примітка підписки дійшла",
            self.field(kind.clone(), F::Note)? == "перевірка live",
        )?;
        self.undo()?;
        check("і повернулась", self.field(kind, F::Note)? == was)?;

        println!("— категорія");
        let spend = self
            // Замаскована назва в умову правила не годиться: це форма каже сама.
            .op(|c| !c.title.contains('•') && c.edit.as_ref().is_some_and(|e| !e.tags.is_empty()))?
            .ok_or("немає витрати")?;
        let was = self.card(&spend)?.cat;
        for like in [false, true] {
            let kind = FormKind::OpCategory { op: spend.clone() };
            let mut fields = vec![(F::Category, "Перевірка live")];
            let title = self.card(&spend)?.title;
            if like {
                fields.push((F::Scope, "like"));
                fields.push((F::Like, &title));
            }
            self.form(kind, &fields)?;
            check(
                "категорія змінена",
                self.card(&spend)?.cat == "Перевірка live",
            )?;
            self.undo()?;
            check("категорія повернулась", self.card(&spend)?.cat == was)?;
        }

        println!("— примітка");
        let kind = FormKind::OpNote { op: spend.clone() };
        let was = self.field(kind.clone(), F::Note)?;
        self.form(kind.clone(), &[(F::Note, "перевірка\nlive")])?;
        check(
            "примітка дійшла",
            self.field(kind.clone(), F::Note)? == "перевірка\nlive",
        )?;
        self.undo()?;
        check("примітка повернулась", self.field(kind, F::Note)? == was)?;

        println!("— мітка й боржник");
        let marked = |id: &str| -> Res<bool> {
            let tags = self.card(id)?.edit.ok_or("дій немає")?.tags;
            Ok(tags.iter().any(|t| t.kind == OpTagKind::Debt && t.on))
        };
        let was = marked(&spend)?;
        let l = self.ledger()?;
        let tag = (!was).then_some(OpTagKind::Debt);
        self.step(self.drafts.prepare_tag(l, spend.clone(), tag))?;
        check("мітка змінена", marked(&spend)? != was)?;
        self.undo()?;
        check("мітка повернулась", marked(&spend)? == was)?;
        let who = |id: &str| -> Res<Option<String>> {
            Ok(self.card(id)?.edit.and_then(|e| e.debt).map(|d| d.who))
        };
        let was = who(&spend)?;
        self.form(
            FormKind::OpDebt { op: spend.clone() },
            &[(F::Who, "Перевірка")],
        )?;
        check(
            "боржник записаний",
            who(&spend)?.as_deref() == Some("Перевірка"),
        )?;
        self.undo()?;
        check("боржник повернувся", who(&spend)? == was)?;

        println!("— повернення");
        let income = |c: &OpCard| c.edit.as_ref().is_some_and(|e| e.refund == Some(false));
        if let Some(back) = self.op(income)? {
            let l = self.ledger()?;
            let of = l.refund_picks(back.clone(), now()).into_iter().next();
            let of = of.map(|p| p.op);
            self.step(self.drafts.prepare_refund(l, back.clone(), true, of))?;
            let refund =
                |id: &str| -> Res<Option<bool>> { Ok(self.card(id)?.edit.and_then(|e| e.refund)) };
            check("стало поверненням", refund(&back)? == Some(true))?;
            self.undo()?;
            check("знову надходження", refund(&back)? == Some(false))?;
        } else {
            println!("  надходжень немає: пропущено");
        }

        println!("— борги");
        let keys = || -> Res<Vec<String>> {
            let debts = self.ledger()?.debts(now());
            let items = debts.people.iter().flat_map(|p| &p.items);
            Ok(items.filter_map(|r| r.key.clone()).collect())
        };
        if let Some(key) = keys()?.first().cloned() {
            let l = self.ledger()?;
            self.step(self.drafts.prepare_debt_back(l, key.clone(), true))?;
            check("борг повернуто", !keys()?.contains(&key))?;
            self.undo()?;
            check("знову винні", keys()?.contains(&key))?;
        } else {
            println!("  боргів немає: пропущено");
        }
        let had = keys()?.len();
        self.form(
            FormKind::NewDebt,
            &[(F::Who, "Перевірка"), (F::Amount, "1")],
        )?;
        check("боргів на один більше", keys()?.len() == had + 1)?;
        self.undo()?;
        check("знову стільки ж боргів", keys()?.len() == had)?;

        println!("— готівка");
        let count = || -> Res<usize> { Ok(self.places(&*self.ledger()?).len()) };
        let had = count()?;
        self.form(
            FormKind::Cash,
            &[(F::Name, "Перевірка live"), (F::Amount, "1")],
        )?;
        check("операцій на одну більше", count()? == had + 1)?;
        self.undo()?;
        check("знову стільки ж операцій", count()? == had)?;

        println!("— видалення доданої вручну");
        self.form(
            FormKind::Cash,
            &[(F::Name, "Перевірка live"), (F::Amount, "1")],
        )?;
        let mine = |c: &OpCard| {
            c.title == "Перевірка live" && c.edit.as_ref().is_some_and(|e| e.delete.is_some())
        };
        let id = self.op(mine)?.ok_or("доданої операції немає")?;
        let delete = || self.step(self.drafts.prepare_delete(self.ledger()?, id.clone()));
        delete()?;
        check(
            "операцію видалено",
            count()? == had && self.card(&id).is_err(),
        )?;
        self.undo()?;
        check("операція повернулась", self.card(&id).is_ok())?;
        delete()?;
        check("видалено знову", count()? == had)?;
        let bank = |c: &OpCard| c.edit.as_ref().is_some_and(|e| e.delete.is_none());
        let bank = self.op(bank)?.ok_or("операцій із банку немає")?;
        let no = self.drafts.prepare_delete(self.ledger()?, bank);
        check("банківську телефон не видаляє", no.is_err())?;

        println!("— банк");
        let l = self.ledger()?;
        let out = self.drafts.prepare_bank(l).map_err(|e| e.to_string())?;
        let sent = self.send(&out)?;
        // Тестовий Mac без банку відповідає «не підключено» — теж очікувано.
        check(
            "оновлення банку прийняте чи банку немає",
            matches!(sent.kind, SentKind::Done | SentKind::Refused),
        )
    }

    /// Команда, підготовлена з дозволом, іде вже без нього (чи після замка Mac).
    fn hold(&mut self) -> Res<()> {
        let l = self.ledger()?;
        let key = self.fresh(&l, &format!("Затримано {}", now()))?;
        let out = self
            .drafts
            .prepare_save(l, key)
            .map_err(|e| e.to_string())?;
        println!("готово; Enter — відправити");
        io::stdin()
            .lock()
            .read_line(&mut String::new())
            .map_err(|e| e.to_string())?;
        self.send(&out).map(|_| ())
    }
}
