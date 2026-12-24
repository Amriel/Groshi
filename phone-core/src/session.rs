//! Зашифрований канал Noise поверх кадрів і клієнтський бік сесії.

use std::fmt;
use std::time::Duration;

use snow::{Builder, HandshakeState, TransportState};
use zeroize::Zeroizing;

use crate::change::{forbidden, MAX_WHY};
use crate::{
    read_frame, write_frame, Change, Conn, Error, Id, Order, Outcome, Receipt, Refusal, Secret,
    MAX_CHANGE, MAX_DOC, MAX_FRAME, MAX_PROJECT, MAX_SNAPSHOT,
};

const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
/// Ефемерний ключ і тег: вміст повідомлень рукостискання порожній.
const HANDSHAKE_LEN: usize = 48;
const TAG_LEN: usize = 16;
/// Найбільший відкритий текст одного повідомлення.
pub(crate) const MAX_PLAIN: usize = MAX_FRAME - TAG_LEN;

pub(crate) const VERSION: u8 = 1;
pub(crate) const KIND_SESSION: u8 = 1;
pub(crate) const KIND_PAIR: u8 = 2;
pub(crate) const HELLO_LEN: usize = 18;

/// Перші байти зашифрованих повідомлень.
pub(crate) const MSG_REQUEST: u8 = 1;
pub(crate) const MSG_SNAPSHOT: u8 = 1;
pub(crate) const MSG_REVOKED: u8 = 2;
pub(crate) const MSG_NOT_READY: u8 = 3;
pub(crate) const MSG_UNSUPPORTED: u8 = 4;
/// Телефон: команда зміни.
pub(crate) const MSG_CHANGE: u8 = 2;
/// Mac: відповіді на команду; відкликання — той самий `MSG_REVOKED`.
pub(crate) const MSG_DONE: u8 = 5;
pub(crate) const MSG_REFUSED: u8 = 6;
pub(crate) const MSG_OFF: u8 = 7;
pub(crate) const MSG_NO_ANSWER: u8 = 8;

/// Телефон: питання «Порадникові» й «крок прочитано».
pub(crate) const MSG_ASK: u8 = 3;
pub(crate) const MSG_SEEN: u8 = 4;
/// Mac: відповіді на питання; відкликання, «вимкнено» й «мовчить» — ті самі, що в змінах.
pub(crate) const MSG_STEP: u8 = 9;
pub(crate) const MSG_MISSING: u8 = 10;
pub(crate) const MSG_STOPPED: u8 = 11;

/// Що телефон просить у першому кадрі питання.
pub(crate) const ASK_NEW: u8 = 0;
pub(crate) const ASK_FOLLOW: u8 = 1;
pub(crate) const ASK_STOP: u8 = 2;

/// Вид команди в першому кадрі: за ним Mac знає межу ще до розбору JSON.
pub(crate) const CHANGE_SMALL: u8 = 0;
pub(crate) const CHANGE_PROJECT: u8 = 1;

/// Строки сесії. Короткий `hello` діє, доки співрозмовник не довів, що знає
/// ключ: інакше чужий тримав би потік увесь довгий строк.
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub hello: Duration,
    pub session: Duration,
    /// Один крок відповіді «Порадника» разом із підтвердженням. Без межі
    /// мертві з'єднання телефона, що загубив мережу, зайняли б усі місця.
    pub beat: Duration,
    /// Увесь обмін підключення: людині треба встигнути переписати код.
    pub pair: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            hello: Duration::from_secs(5),
            // Уся історія — це сотні кілобайтів, і на слабкому мобільному
            // зв'язку за 30 с вони можуть не дійти.
            session: Duration::from_secs(90),
            beat: Duration::from_secs(20),
            pair: Duration::from_secs(150),
        }
    }
}

/// Відкритий вступ. Ті самі байти йдуть у `prologue`, тож підмінити їх не можна.
pub(crate) fn hello(kind: u8, id: &Id) -> [u8; HELLO_LEN] {
    let mut out = [0; HELLO_LEN];
    let head = [VERSION, kind];
    for (to, from) in out.iter_mut().zip(head.iter().chain(id)) {
        *to = *from;
    }
    out
}

// Причину відмови шифрування назовні не виносимо: вона лише допомогла б тому,
// хто підбирає байти.
fn crypto<T>(r: Result<T, snow::Error>) -> Result<T, Error> {
    r.map_err(|_| Error::Crypto)
}

fn handshake(psk: &Secret, prologue: &[u8], initiator: bool) -> Result<HandshakeState, Error> {
    let builder = Builder::new(crypto(PATTERN.parse())?);
    let builder = crypto(builder.psk(0, psk.expose()))?;
    let builder = crypto(builder.prologue(prologue))?;
    crypto(if initiator {
        builder.build_initiator()
    } else {
        builder.build_responder()
    })
}

fn send_handshake(c: &mut impl Conn, state: &mut HandshakeState) -> Result<(), Error> {
    let mut msg = [0; HANDSHAKE_LEN];
    let n = crypto(state.write_message(&[], &mut msg))?;
    write_frame(c, msg.get(..n).ok_or(Error::Crypto)?)
}

fn recv_handshake(c: &mut impl Conn, state: &mut HandshakeState) -> Result<(), Error> {
    let msg = read_frame(c)?;
    if msg.len() != HANDSHAKE_LEN {
        return Err(Error::Protocol);
    }
    crypto(state.read_message(&msg, &mut []))?;
    Ok(())
}

pub(crate) struct Channel<'a, C: Conn> {
    conn: &'a mut C,
    noise: TransportState,
    hash: [u8; 32],
}

impl<'a, C: Conn> Channel<'a, C> {
    /// Бік телефона: шле перший кадр рукостискання.
    pub(crate) fn initiate(conn: &'a mut C, psk: &Secret, hello: &[u8]) -> Result<Self, Error> {
        let mut state = handshake(psk, hello, true)?;
        send_handshake(conn, &mut state)?;
        recv_handshake(conn, &mut state)?;
        Self::finish(conn, state)
    }

    /// Бік Mac: хибний ключ виявляється на першому ж кадрі, до будь-якої відповіді.
    pub(crate) fn respond(conn: &'a mut C, psk: &Secret, hello: &[u8]) -> Result<Self, Error> {
        let mut state = handshake(psk, hello, false)?;
        recv_handshake(conn, &mut state)?;
        send_handshake(conn, &mut state)?;
        Self::finish(conn, state)
    }

    fn finish(conn: &'a mut C, state: HandshakeState) -> Result<Self, Error> {
        // Після переходу в транспортний режим хеш рукостискання вже не дістати.
        let hash = <[u8; 32]>::try_from(state.get_handshake_hash()).map_err(|_| Error::Crypto)?;
        let noise = crypto(state.into_transport_mode())?;
        Ok(Channel { conn, noise, hash })
    }

    /// Хеш рукостискання: прив'язує відбиток і код саме до цієї сесії.
    pub(crate) fn hash(&self) -> [u8; 32] {
        self.hash
    }

    pub(crate) fn limit(&mut self, total: Duration) -> Result<(), Error> {
        self.conn.limit(total)
    }

    pub(crate) fn send(&mut self, plain: &[u8]) -> Result<(), Error> {
        if plain.len() > MAX_PLAIN {
            return Err(Error::TooLarge);
        }
        let mut msg = vec![0; plain.len() + TAG_LEN];
        let n = crypto(self.noise.write_message(plain, &mut msg))?;
        msg.truncate(n);
        write_frame(self.conn, &msg)
    }

    pub(crate) fn recv(&mut self) -> Result<Vec<u8>, Error> {
        let msg = read_frame(self.conn)?;
        let mut plain = vec![0; msg.len()];
        let n = crypto(self.noise.read_message(&msg, &mut plain))?;
        plain.truncate(n);
        Ok(plain)
    }
}

#[derive(PartialEq)]
pub enum Reply {
    /// `stale` — Mac віддав останній збережений знімок, а не щойно складений:
    /// телефон не має показувати його як свіжий.
    Snapshot {
        data: Vec<u8>,
        stale: bool,
    },
    NotReady,
    NeedUpdate,
    Revoked,
}

// Вручну: похідний `Debug` виніс би весь знімок із грошима в журнал.
impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reply::Snapshot { data, stale } => {
                write!(f, "Snapshot({} байт, stale: {stale})", data.len())
            }
            Reply::NotReady => f.write_str("NotReady"),
            Reply::NeedUpdate => f.write_str("NeedUpdate"),
            Reply::Revoked => f.write_str("Revoked"),
        }
    }
}

/// Один обмін телефона з Mac: знімок версії `version` або причина, чому його нема.
pub fn fetch<C: Conn>(c: &mut C, id: &Id, key: &Secret, version: u16) -> Result<Reply, Error> {
    fetch_with(c, id, key, version, &Limits::default())
}

pub(crate) fn fetch_with<C: Conn>(
    c: &mut C,
    id: &Id,
    key: &Secret,
    version: u16,
    limits: &Limits,
) -> Result<Reply, Error> {
    c.limit(limits.hello)?;
    let intro = hello(KIND_SESSION, id);
    write_frame(c, &intro)?;
    let mut channel = Channel::initiate(c, key, &intro)?;
    // Відповідь на рукостискання вже довела, що той бік знає ключ.
    channel.limit(limits.session)?;
    let [hi, lo] = version.to_be_bytes();
    channel.send(&[MSG_REQUEST, hi, lo])?;

    let first = channel.recv()?;
    match first.split_first() {
        Some((&MSG_SNAPSHOT, rest)) => {
            let (stale, rest) = match rest.split_first() {
                Some((&0, rest)) => (false, rest),
                Some((&1, rest)) => (true, rest),
                _ => return Err(Error::Protocol),
            };
            let data = read_snapshot(&mut channel, rest)?;
            Ok(Reply::Snapshot { data, stale })
        }
        Some((&MSG_REVOKED, [])) => Ok(Reply::Revoked),
        Some((&MSG_NOT_READY, [])) => Ok(Reply::NotReady),
        Some((&MSG_UNSUPPORTED, [])) => Ok(Reply::NeedUpdate),
        _ => Err(Error::Protocol),
    }
}

/// `first` — довжина `u32` BE і початок знімка. Повертає лише цілий знімок.
fn read_snapshot<C: Conn>(channel: &mut Channel<'_, C>, first: &[u8]) -> Result<Vec<u8>, Error> {
    let (len, start) = first.split_first_chunk::<4>().ok_or(Error::Protocol)?;
    let len = usize::try_from(u32::from_be_bytes(*len)).map_err(|_| Error::TooLarge)?;
    // Межа перевіряється до виділення пам'яті: довжину прислав інший бік.
    if len > MAX_SNAPSHOT {
        return Err(Error::TooLarge);
    }
    if len == 0 || start.len() > len {
        return Err(Error::Protocol);
    }
    let mut data = Vec::with_capacity(len);
    data.extend_from_slice(start);
    read_rest(channel, &mut data, len)?;
    Ok(data)
}

/// Дочитує довге повідомлення до `len`. Місце в `data` вже виділене.
pub(crate) fn read_rest<C: Conn>(
    channel: &mut Channel<'_, C>,
    data: &mut Vec<u8>,
    len: usize,
) -> Result<(), Error> {
    while data.len() < len {
        let part = Zeroizing::new(channel.recv()?);
        // Порожній кадр не наближає до кінця, і ним можна було б тягнути строк.
        if part.is_empty() || part.len() > len.saturating_sub(data.len()) {
            return Err(Error::Protocol);
        }
        data.extend_from_slice(&part);
    }
    Ok(())
}

/// Заголовок і тіло, нарізані на кадри. Заголовок цілком у першому.
pub(crate) fn send_long<C: Conn>(
    channel: &mut Channel<'_, C>,
    head: &[u8],
    body: &[u8],
) -> Result<(), Error> {
    let room = MAX_PLAIN.checked_sub(head.len()).ok_or(Error::TooLarge)?;
    let (start, rest) = body
        .split_at_checked(body.len().min(room))
        .ok_or(Error::Protocol)?;
    let mut first = Zeroizing::new(Vec::with_capacity(MAX_PLAIN));
    first.extend_from_slice(head);
    first.extend_from_slice(start);
    channel.send(&first)?;
    for part in rest.chunks(MAX_PLAIN) {
        channel.send(part)?;
    }
    Ok(())
}

/// Одна команда телефона. Не пройшла власну перевірку — нічого не йде в мережу.
pub fn send_change<C: Conn>(
    c: &mut C,
    id: &Id,
    key: &Secret,
    order: &Order,
) -> Result<Outcome, Error> {
    if let Err(refusal) = order.check() {
        return Ok(Outcome::Refused(refusal));
    }
    let (kind, max) = match order.change {
        Change::ProjectSave(_) => (CHANGE_PROJECT, MAX_PROJECT),
        _ => (CHANGE_SMALL, MAX_CHANGE),
    };
    let body = Zeroizing::new(serde_json::to_vec(&order.change).map_err(|_| Error::Protocol)?);
    // Поля в межах ще не означають, що разом вони вміщаються.
    if body.len() > max {
        return Err(Error::TooLarge);
    }
    let len = u32::try_from(body.len()).map_err(|_| Error::TooLarge)?;
    let mut head = vec![MSG_CHANGE, kind];
    head.extend_from_slice(&order.id);
    head.extend_from_slice(&len.to_be_bytes());

    let limits = Limits::default();
    c.limit(limits.hello)?;
    let intro = hello(KIND_SESSION, id);
    write_frame(c, &intro)?;
    let mut channel = Channel::initiate(c, key, &intro)?;
    channel.limit(limits.session)?;
    // Перший кадр короткий: до нього Mac діє за строком `hello`, і великий
    // кошторис слабким зв'язком не встиг би.
    channel.send(&head)?;
    for part in body.chunks(MAX_PLAIN) {
        channel.send(part)?;
    }
    read_outcome(&mut channel)
}

fn read_outcome<C: Conn>(channel: &mut Channel<'_, C>) -> Result<Outcome, Error> {
    let first = Zeroizing::new(channel.recv()?);
    match first.split_first() {
        Some((&MSG_DONE, rest)) => read_done(channel, rest),
        Some((&MSG_REFUSED, rest)) => {
            let (&code, why) = rest.split_first().ok_or(Error::Protocol)?;
            // Текст з'явиться на екрані, тож і від свого Mac перевіряється.
            let why = std::str::from_utf8(why).map_err(|_| Error::Protocol)?;
            if why.len() > MAX_WHY || why.chars().any(forbidden) {
                return Err(Error::Protocol);
            }
            let refusal = Refusal::from_wire(code, why.to_string()).ok_or(Error::Protocol)?;
            Ok(Outcome::Refused(refusal))
        }
        Some((&MSG_REVOKED, [])) => Ok(Outcome::Revoked),
        Some((&MSG_OFF, [])) => Ok(Outcome::Off),
        Some((&MSG_NO_ANSWER, [])) => Ok(Outcome::NoAnswer),
        _ => Err(Error::Protocol),
    }
}

/// `first` — довжини квитанції й документа (`u32` BE) і початок обох.
fn read_done<C: Conn>(channel: &mut Channel<'_, C>, first: &[u8]) -> Result<Outcome, Error> {
    let size = |bytes: &[u8; 4], max: usize| {
        usize::try_from(u32::from_be_bytes(*bytes))
            .ok()
            .filter(|len| *len <= max)
            .ok_or(Error::TooLarge)
    };
    let (receipt, rest) = first.split_first_chunk::<4>().ok_or(Error::Protocol)?;
    let (doc, start) = rest.split_first_chunk::<4>().ok_or(Error::Protocol)?;
    // Обидві межі — до виділення пам'яті.
    let (receipt, doc) = (size(receipt, MAX_CHANGE)?, size(doc, MAX_DOC)?);
    let len = receipt + doc;
    if receipt == 0 || start.len() > len {
        return Err(Error::Protocol);
    }
    let mut data = Zeroizing::new(Vec::with_capacity(len));
    data.extend_from_slice(start);
    read_rest(channel, &mut data, len)?;
    let (receipt, doc) = data.split_at_checked(receipt).ok_or(Error::Protocol)?;
    let receipt: Receipt = serde_json::from_slice(receipt).map_err(|_| Error::Protocol)?;
    let doc = (!doc.is_empty()).then(|| Zeroizing::new(doc.to_vec()));
    Ok(Outcome::Done { receipt, doc })
}
