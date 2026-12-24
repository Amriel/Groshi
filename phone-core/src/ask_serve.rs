//! Бік Mac у питанні «Порадникові»: запуск, стеження, зупинка. Маскує саме тут,
//! а не `Host`: інакше бік Mac міг би забути.

use zeroize::Zeroizing;

use crate::ask::{Body, Step, WireEnd, MAX_LOOKS, MAX_SHOWN};
use crate::change::MAX_WHY;
use crate::mask::{plain, settled, visible};
use crate::server::is_revoked;
use crate::session::{
    read_rest, Channel, Limits, ASK_FOLLOW, ASK_NEW, ASK_STOP, MAX_PLAIN, MSG_MISSING,
    MSG_NO_ANSWER, MSG_OFF, MSG_REVOKED, MSG_SEEN, MSG_STEP, MSG_STOPPED,
};
use crate::snapshot::is_chat;
use crate::{
    mask, Conn, End, Error, Host, Id, Look, Progress, Question, Served, MAX_ANSWER, MAX_ASK,
};

/// Найбільше нового тексту в одному кроці: у JSON байт займає щонайбільше шість,
/// і ще лишається місце для решти полів.
const STEP: usize = (MAX_PLAIN - 4096) / 6;

const TOO_LONG: &str = "Відповідь задовга для телефона. Повністю вона на Mac";
const UNFIT: &str = "Питання порожнє, задовге або має керівні знаки";
const UNREAD: &str = "Mac не зрозумів питання";

/// Що вже надіслано телефонові в цьому з'єднанні.
struct Sent {
    text: Zeroizing<String>,
    chat: Option<String>,
    looks: Option<String>,
}

/// `first` — вид, номер питання й довжина тіла (`u32` BE); саме тіло далі.
pub(crate) fn serve<C: Conn>(
    channel: &mut Channel<'_, C>,
    host: &dyn Host,
    limits: &Limits,
    device: &Id,
    first: &[u8],
) -> Result<Served, Error> {
    let (&kind, rest) = first.split_first().ok_or(Error::Protocol)?;
    let (&question, rest) = rest.split_first_chunk::<16>().ok_or(Error::Protocol)?;
    let len = <[u8; 4]>::try_from(rest).map_err(|_| Error::Protocol)?;
    let len = usize::try_from(u32::from_be_bytes(len)).map_err(|_| Error::TooLarge)?;
    // Межа перевіряється до виділення пам'яті: довжину прислав інший бік.
    if len > MAX_ASK {
        return Err(Error::TooLarge);
    }
    match (kind, len) {
        (ASK_NEW, 1..) | (ASK_FOLLOW | ASK_STOP, 0) => {}
        _ => return Err(Error::Protocol),
    }
    let mut body = Zeroizing::new(Vec::with_capacity(len));
    read_rest(channel, &mut body, len)?;

    if is_revoked(host, device)? {
        return revoked(channel);
    }
    let mut sent = Sent {
        // Місце одразу: рядок, що росте, лишав би незатерті копії.
        text: Zeroizing::new(String::with_capacity(MAX_SHOWN)),
        chat: None,
        looks: None,
    };
    match kind {
        ASK_NEW => {
            let parsed = serde_json::from_slice::<Body>(&body).map(|b| Question {
                id: question,
                chat: b.chat,
                text: b.text,
                model: b.model,
                effort: b.effort,
            });
            let refused = match parsed {
                Err(_) => UNREAD,
                Ok(q) if !q.check() => UNFIT,
                Ok(q) => {
                    if !host.ask(device, q) {
                        return tell(channel, host, limits, device, MSG_OFF);
                    }
                    return watch(channel, host, limits, device, &question, sent);
                }
            };
            let end = End::Refused(refused.to_string());
            step(channel, limits, &mut sent, 0, "", Some(end))?;
            Ok(Served::Ask)
        }
        ASK_FOLLOW => watch(channel, host, limits, device, &question, sent),
        _ => {
            let answer = if host.stop_ask(device, &question) {
                MSG_STOPPED
            } else {
                MSG_MISSING
            };
            tell(channel, host, limits, device, answer)
        }
    }
}

/// Відповідь з одного байта, без підтвердження. Право — ще раз: відкликаний
/// поки `Host` думав має почути саме про відкликання.
fn tell<C: Conn>(
    channel: &mut Channel<'_, C>,
    host: &dyn Host,
    limits: &Limits,
    device: &Id,
    message: u8,
) -> Result<Served, Error> {
    if is_revoked(host, device)? {
        return revoked(channel);
    }
    channel.limit(limits.beat)?;
    channel.send(&[message])?;
    Ok(Served::Ask)
}

fn revoked<C: Conn>(channel: &mut Channel<'_, C>) -> Result<Served, Error> {
    channel.send(&[MSG_REVOKED])?;
    Ok(Served::Revoked)
}

/// Кроки, доки не прийде кінець. Право перевіряється перед кожним: відкликання
/// чи вимкнений дозвіл обриває відповідь посередині.
fn watch<C: Conn>(
    channel: &mut Channel<'_, C>,
    host: &dyn Host,
    limits: &Limits,
    device: &Id,
    question: &Id,
    mut sent: Sent,
) -> Result<Served, Error> {
    let mut seen = 0;
    loop {
        if is_revoked(host, device)? {
            return revoked(channel);
        }
        let look = host.watch(device, question, seen);
        // `watch` спить до кількох секунд: відкликаний за цей час нового тексту
        // не дістане.
        if is_revoked(host, device)? {
            return revoked(channel);
        }
        let progress = match look {
            Look::News(progress) => progress,
            Look::Same => {
                let keep = sent.text.len();
                step(channel, limits, &mut sent, keep, "", None)?;
                continue;
            }
            Look::Silent => return tell(channel, host, limits, device, MSG_NO_ANSWER),
            Look::Missing => return tell(channel, host, limits, device, MSG_MISSING),
            Look::Off => return tell(channel, host, limits, device, MSG_OFF),
        };
        seen = progress.version;
        match news(channel, host, limits, device, &mut sent, progress)? {
            Pushed::End => return Ok(Served::Ask),
            Pushed::Revoked => return revoked(channel),
            Pushed::Off => return tell(channel, host, limits, device, MSG_OFF),
            Pushed::More => {}
        }
    }
}

enum Pushed {
    More,
    End,
    Revoked,
    Off,
}

/// Надсилає різницю між уже показаним і тим, що є тепер.
fn news<C: Conn>(
    channel: &mut Channel<'_, C>,
    host: &dyn Host,
    limits: &Limits,
    device: &Id,
    sent: &mut Sent,
    progress: Progress,
) -> Result<Pushed, Error> {
    let Progress {
        version: _,
        chat,
        text,
        looks,
        mut end,
    } = progress;
    let mut whole = text.as_str();
    let long = whole.len() > MAX_ANSWER;
    if long {
        let mut cut = MAX_ANSWER;
        while !whole.is_char_boundary(cut) {
            cut -= 1;
        }
        whole = whole.get(..cut).ok_or(Error::Protocol)?;
        end = Some(End::Failed(TOO_LONG.to_string()));
    }
    // Доки текст росте чи обірваний, його кінець може бути половиною номера.
    let part = if end == Some(End::Done) && !long {
        whole
    } else {
        whole.get(..settled(whole)).ok_or(Error::Protocol)?
    };
    let masked = Zeroizing::new(mask(part));
    let mut target = Zeroizing::new(plain(&masked));
    // Коротший початок уже надісланого: не блимаємо.
    if end.is_none() && sent.text.starts_with(target.as_str()) {
        target = sent.text.clone();
    }
    sent.chat = chat.filter(|c| is_chat(c));
    sent.looks = looks.map(|l| visible(&l).chars().take(MAX_LOOKS).collect());

    let mut keep = sent
        .text
        .bytes()
        .zip(target.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !target.is_char_boundary(keep) {
        keep -= 1;
    }
    let mut add = target.get(keep..).ok_or(Error::Protocol)?;
    loop {
        let mut cut = add.len().min(STEP);
        while !add.is_char_boundary(cut) {
            cut -= 1;
        }
        let (now, rest) = add.split_at_checked(cut).ok_or(Error::Protocol)?;
        let last = rest.is_empty();
        let ending = if last { end.clone() } else { None };
        step(channel, limits, sent, keep, now, ending)?;
        if last {
            return Ok(if end.is_some() {
                Pushed::End
            } else {
                Pushed::More
            });
        }
        if is_revoked(host, device)? {
            return Ok(Pushed::Revoked);
        }
        if !host.may_ask(device) {
            return Ok(Pushed::Off);
        }
        keep += now.len();
        add = rest;
    }
}

// Різати лише замаскований текст: відрізаний шматок номера вже не впізнати.
fn why(text: &str) -> String {
    let mut text = visible(text);
    let mut cut = text.len().min(MAX_WHY);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text.truncate(cut);
    text
}

/// Один крок і чекання, доки телефон його покаже.
fn step<C: Conn>(
    channel: &mut Channel<'_, C>,
    limits: &Limits,
    sent: &mut Sent,
    keep: usize,
    add: &str,
    end: Option<End>,
) -> Result<(), Error> {
    let end = end.map(|end| match end {
        End::Failed(text) => End::Failed(why(&text)),
        End::Refused(text) => End::Refused(why(&text)),
        end => end,
    });
    sent.text.truncate(keep);
    sent.text.push_str(add);
    let step = Step {
        keep,
        add: add.to_string(),
        chat: sent.chat.clone(),
        looks: sent.looks.clone(),
        end: end.map(WireEnd::from),
    };
    let json = serde_json::to_vec(&step);
    drop(Zeroizing::new(step.add));
    let json = Zeroizing::new(json.map_err(|_| Error::Protocol)?);
    let mut msg = Zeroizing::new(Vec::with_capacity(1 + json.len()));
    msg.push(MSG_STEP);
    msg.extend_from_slice(&json);
    channel.limit(limits.beat)?;
    channel.send(&msg)?;
    channel.limit(limits.beat)?;
    if channel.recv()? != [MSG_SEEN] {
        return Err(Error::Protocol);
    }
    Ok(())
}
