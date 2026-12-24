//! Бік Mac: єдиний вхід для кожного з'єднання.

use zeroize::Zeroizing;

use crate::change::{forbidden, MAX_WHY};
use crate::pair::{
    code, commit, CODE_TRIES, MSG_COMMIT, MSG_DENIED, MSG_KEY, MSG_MAC_NONCE, MSG_REVEAL,
    MSG_STORED,
};
use crate::session::{
    read_rest, send_long, Channel, Limits, CHANGE_PROJECT, CHANGE_SMALL, HELLO_LEN, KIND_PAIR,
    KIND_SESSION, MSG_ASK, MSG_CHANGE, MSG_DONE, MSG_NOT_READY, MSG_NO_ANSWER, MSG_OFF,
    MSG_REFUSED, MSG_REQUEST, MSG_REVOKED, MSG_SNAPSHOT, MSG_UNSUPPORTED, VERSION,
};
use crate::{ask_serve, Look, Question};
use crate::{
    fill_random, random_id, read_frame, Change, Conn, Error, Id, Order, Outcome, Prepared, Refusal,
    Secret, MAX_CHANGE, MAX_DOC, MAX_PROJECT, MAX_SNAPSHOT,
};

pub enum Device {
    Active(Secret),
    /// Ключ лишається, щоб сказати про відкликання всередині шифрованої сесії:
    /// відкриту відмову міг би підробити чужий і стерти дані на телефоні.
    Revoked(Secret),
}

pub enum SnapshotFor {
    /// `stale` — вебв'ю Mac мовчить, і це останній збережений знімок: телефон не
    /// має показувати його як свіжий.
    Ready {
        snapshot: Prepared,
        stale: bool,
    },
    NotReady,
    Unsupported,
}

pub trait Host: Send + Sync {
    fn device(&self, id: &Id) -> Option<Device>;
    fn snapshot(&self, version: u16) -> SnapshotFor;
    /// Секрет запрошення, лише чинного й не простроченого (строк `INVITE_TTL`
    /// рахує `Host`). Запрошення не спалює: чуже з'єднання без секрету не має
    /// його зіпсувати.
    fn invite(&self, id: &Id) -> Option<Secret>;
    /// Атомарно; `false` — запрошення вже спалене або прострочене.
    fn burn_invite(&self, id: &Id) -> bool;
    /// Чекає на введення коду для запрошення `invite`; `None` — скасовано або
    /// минуло 120 с. Строк один на всі спроби разом: з'єднання живе 150 с, і три
    /// окремі строки в нього не влізли б.
    ///
    /// Якщо `invite` уже замінене новим, відповідь — `None` одразу, і чекання, що
    /// вже триває, переривається: інакше код, введений для нового QR, забрала б
    /// стара спроба того, хто сфотографував попередній. Спалене чи прострочене,
    /// але не замінене запрошення тут ще чинне.
    fn next_code(&self, invite: &Id, tries_left: u8) -> Option<String>;
    /// Робить `id` єдиним чинним телефоном; `false` — не збережено, зокрема якщо
    /// `invite` уже замінене новим. Попередній телефон переходить у `Revoked`, а
    /// не видаляється: інакше він бачив би лише мовчанку й не стер би дані.
    ///
    /// Запис чинний, навіть якщо `handle` потім повернув помилку: загубитися
    /// могло лише підтвердження, а ключ телефон має.
    fn save_device(&self, invite: &Id, id: &Id, key: &Secret) -> bool;
    /// Застосовує команду; `order` уже перевірений `Order::check`. Типово —
    /// відмова: бік, що про зміни не знає, лишається читанням.
    fn change(&self, _id: &Id, _order: Order) -> Outcome {
        Outcome::Off
    }
    /// Запускає «Порадника»; `question` уже перевірене. `false` — питати з
    /// цього телефона не дозволено. Повтор того самого номера нічого не
    /// запускає вдруге. Типові відмови — щоб бік, що про питання не знає,
    /// лишався без них.
    fn ask(&self, _device: &Id, _question: Question) -> bool {
        false
    }
    /// Чи дозвіл на питання ще є. Довга відповідь іде частинами, а повільний
    /// телефон розтягнув би їх на хвилини, тож питаємо перед кожною.
    fn may_ask(&self, _device: &Id) -> bool {
        false
    }
    /// Чекає новин про відповідь після версії `seen`, не довше за 5 с.
    fn watch(&self, _device: &Id, _question: &Id, _seen: u64) -> Look {
        Look::Off
    }
    /// `false` — зупиняти нічого або не дозволено.
    fn stop_ask(&self, _device: &Id, _question: &Id) -> bool {
        false
    }
}

#[derive(Debug, PartialEq)]
pub enum Served {
    Snapshot,
    NotReady,
    Unsupported,
    Revoked,
    Paired,
    PairDenied,
    /// На команду зміни відповіли: зроблено, відмовлено чи вимкнено.
    Change,
    /// Обмін про питання «Порадникові» доведено до кінця.
    Ask,
}

/// Обслуговує одне з'єднання від телефона.
pub fn handle<C: Conn>(c: &mut C, host: &dyn Host) -> Result<Served, Error> {
    handle_with(c, host, &Limits::default())
}

pub(crate) fn handle_with<C: Conn>(
    c: &mut C,
    host: &dyn Host,
    limits: &Limits,
) -> Result<Served, Error> {
    let mut nm = [0; 32];
    fill_random(&mut nm)?;
    handle_with_nonce(c, host, limits, nm)
}

/// `nm` — число Mac для підключення; аргументом, щоб тести могли задати стале.
pub(crate) fn handle_with_nonce<C: Conn>(
    c: &mut C,
    host: &dyn Host,
    limits: &Limits,
    nm: [u8; 32],
) -> Result<Served, Error> {
    c.limit(limits.hello)?;
    // Доки вступ і ключ не перевірені, назовні не йде жодного байта: той, хто
    // сканує порт, не має дізнатися, що тут щось є.
    let intro = <[u8; HELLO_LEN]>::try_from(read_frame(c)?).map_err(|_| Error::Protocol)?;
    let [version, kind, id @ ..] = intro;
    if version != VERSION {
        return Err(Error::Version);
    }
    match kind {
        KIND_SESSION => session(c, host, limits, &intro, &id),
        KIND_PAIR => pairing(c, host, limits, &intro, &id, nm),
        _ => Err(Error::Protocol),
    }
}

fn session<C: Conn>(
    c: &mut C,
    host: &dyn Host,
    limits: &Limits,
    intro: &[u8],
    id: &Id,
) -> Result<Served, Error> {
    let (Device::Active(key) | Device::Revoked(key)) = host.device(id).ok_or(Error::Unknown)?;
    let mut channel = Channel::respond(c, &key, intro)?;
    // Саме рукостискання ще нічого не доводить: чужий запис першого кадру
    // проходить і вдруге. Доказ — лише перше зашифроване повідомлення.
    let request = Zeroizing::new(channel.recv()?);
    channel.limit(limits.session)?;
    let (hi, lo) = match request.as_slice() {
        &[MSG_REQUEST, hi, lo] => (hi, lo),
        [MSG_CHANGE, rest @ ..] => return change(&mut channel, host, id, rest),
        [MSG_ASK, rest @ ..] => {
            return ask_serve::serve(&mut channel, host, limits, id, rest);
        }
        _ => return Err(Error::Protocol),
    };
    // Між рукостисканням і запитом пристрій могли від'єднати: знімок іде лише
    // за відповіддю, отриманою зараз.
    if let Device::Revoked(_) = host.device(id).ok_or(Error::Unknown)? {
        channel.send(&[MSG_REVOKED])?;
        return Ok(Served::Revoked);
    }
    match host.snapshot(u16::from_be_bytes([hi, lo])) {
        SnapshotFor::Ready { snapshot, stale } => {
            send_snapshot(&mut channel, snapshot.as_bytes(), stale)?;
            Ok(Served::Snapshot)
        }
        SnapshotFor::NotReady => {
            channel.send(&[MSG_NOT_READY])?;
            Ok(Served::NotReady)
        }
        SnapshotFor::Unsupported => {
            channel.send(&[MSG_UNSUPPORTED])?;
            Ok(Served::Unsupported)
        }
    }
}

/// Забутий пристрій — помилка: йому нема чого відповідати.
pub(crate) fn is_revoked(host: &dyn Host, id: &Id) -> Result<bool, Error> {
    match host.device(id) {
        Some(Device::Active(_)) => Ok(false),
        Some(Device::Revoked(_)) => Ok(true),
        None => Err(Error::Unknown),
    }
}

/// `first` — вид, номер команди й довжина JSON (`u32` BE); сам JSON далі.
fn change<C: Conn>(
    channel: &mut Channel<'_, C>,
    host: &dyn Host,
    id: &Id,
    first: &[u8],
) -> Result<Served, Error> {
    let (&kind, rest) = first.split_first().ok_or(Error::Protocol)?;
    let (&order, rest) = rest.split_first_chunk::<16>().ok_or(Error::Protocol)?;
    let len = <[u8; 4]>::try_from(rest).map_err(|_| Error::Protocol)?;
    let max = match kind {
        CHANGE_SMALL => MAX_CHANGE,
        CHANGE_PROJECT => MAX_PROJECT,
        _ => return Err(Error::Protocol),
    };
    let len = usize::try_from(u32::from_be_bytes(len)).map_err(|_| Error::TooLarge)?;
    // Межа перевіряється до виділення пам'яті: довжину прислав інший бік.
    if len > max {
        return Err(Error::TooLarge);
    }
    if len == 0 {
        return Err(Error::Protocol);
    }
    let mut body = Zeroizing::new(Vec::with_capacity(len));
    read_rest(channel, &mut body, len)?;

    let revoked = || is_revoked(host, id);
    // Команда могла йти довго: відкликаний за цей час нічого не змінить.
    if revoked()? {
        channel.send(&[MSG_REVOKED])?;
        return Ok(Served::Revoked);
    }
    let outcome = match serde_json::from_slice::<Change>(&body) {
        // Новіший телефон із незнайомою командою має почути відмову, а не тишу.
        Err(_) => Outcome::Refused(Refusal::Invalid("command".to_string())),
        Ok(change) => {
            // Інакше звичайна команда проїхала б під більшою межею кошторису.
            if matches!(change, Change::ProjectSave(_)) != (kind == CHANGE_PROJECT) {
                return Err(Error::Protocol);
            }
            let order = Order { id: order, change };
            match order.check() {
                Ok(()) => host.change(id, order),
                Err(refusal) => Outcome::Refused(refusal),
            }
        }
    };
    // Застосування теж триває, а у відповіді буває файл із моїми реквізитами.
    if revoked()? {
        channel.send(&[MSG_REVOKED])?;
        return Ok(Served::Revoked);
    }
    send_outcome(channel, &outcome)
}

/// Усе перевіряється до першого кадру: пів відповіді телефонові ні до чого.
fn send_outcome<C: Conn>(channel: &mut Channel<'_, C>, outcome: &Outcome) -> Result<Served, Error> {
    match outcome {
        Outcome::Done { receipt, doc } => {
            let receipt = serde_json::to_vec(receipt).map_err(|_| Error::Protocol)?;
            let doc = doc.as_ref().map_or(&[][..], |d| d.as_slice());
            if receipt.len() > MAX_CHANGE || doc.len() > MAX_DOC {
                return Err(Error::TooLarge);
            }
            let mut head = vec![MSG_DONE];
            for len in [receipt.len(), doc.len()] {
                let len = u32::try_from(len).map_err(|_| Error::TooLarge)?;
                head.extend_from_slice(&len.to_be_bytes());
            }
            let mut body = Zeroizing::new(Vec::with_capacity(receipt.len() + doc.len()));
            body.extend_from_slice(&receipt);
            body.extend_from_slice(doc);
            send_long(channel, &head, &body)?;
        }
        Outcome::Refused(refusal) => {
            let (code, why) = refusal.wire();
            if why.len() > MAX_WHY {
                return Err(Error::TooLarge);
            }
            if why.chars().any(forbidden) {
                return Err(Error::Protocol);
            }
            let mut msg = vec![MSG_REFUSED, code];
            msg.extend_from_slice(why.as_bytes());
            channel.send(&msg)?;
        }
        Outcome::Revoked => {
            channel.send(&[MSG_REVOKED])?;
            return Ok(Served::Revoked);
        }
        Outcome::Off => channel.send(&[MSG_OFF])?,
        Outcome::NoAnswer => channel.send(&[MSG_NO_ANSWER])?,
    }
    Ok(Served::Change)
}

fn pairing<C: Conn>(
    c: &mut C,
    host: &dyn Host,
    limits: &Limits,
    intro: &[u8],
    id: &Id,
    nm: [u8; 32],
) -> Result<Served, Error> {
    let secret = host.invite(id).ok_or(Error::Unknown)?;
    let mut channel = Channel::respond(c, &secret, intro)?;
    let first = channel.recv()?;
    let commitment = match first.split_first() {
        Some((&MSG_COMMIT, rest)) => <[u8; 32]>::try_from(rest).map_err(|_| Error::Protocol),
        _ => Err(Error::Protocol),
    };
    // Спалюється й за хибного формату: секретом із QR уже хтось скористався.
    let fresh = host.burn_invite(id);
    let commitment = commitment?;
    if !fresh {
        return Err(Error::Denied);
    }
    channel.limit(limits.pair)?;
    let hash = channel.hash();

    let mut msg = vec![MSG_MAC_NONCE];
    msg.extend_from_slice(&nm);
    channel.send(&msg)?;

    let reveal = channel.recv()?;
    let Some((&MSG_REVEAL, np)) = reveal.split_first() else {
        return Err(Error::Protocol);
    };
    let np = <[u8; 32]>::try_from(np).map_err(|_| Error::Protocol)?;
    // Без цієї звірки посередник підбирав би `np` під потрібний код.
    if commit(&hash, &np) != commitment {
        return Err(Error::Crypto);
    }

    if !code_entered(host, id, &code(&hash, &np, &nm)) {
        channel.send(&[MSG_DENIED])?;
        return Ok(Served::PairDenied);
    }
    let device = random_id()?;
    let key = Secret::random()?;
    // Збереження — до відправлення ключа. Якщо зв'язок урветься, Mac матиме
    // зайвий запис, а телефон чесно покаже «не підключено»; навпаки телефон
    // вважав би себе підключеним, а Mac мовчки його відкидав би.
    if !host.save_device(id, &device, &key) {
        channel.send(&[MSG_DENIED])?;
        return Ok(Served::PairDenied);
    }
    let mut msg = Zeroizing::new(Vec::with_capacity(1 + device.len() + 32));
    msg.push(MSG_KEY);
    msg.extend_from_slice(&device);
    msg.extend_from_slice(key.expose());
    channel.send(&msg)?;

    if channel.recv()? != [MSG_STORED] {
        return Err(Error::Protocol);
    }
    Ok(Served::Paired)
}

/// До `CODE_TRIES` спроб. Пробіли не рахуються: цифри зручно вводити групами.
fn code_entered(host: &dyn Host, invite: &Id, expected: &str) -> bool {
    for tries_left in (1..=CODE_TRIES).rev() {
        let Some(input) = host.next_code(invite, tries_left) else {
            return false;
        };
        if input
            .chars()
            .filter(|c| !c.is_whitespace())
            .eq(expected.chars())
        {
            return true;
        }
    }
    false
}

fn send_snapshot<C: Conn>(
    channel: &mut Channel<'_, C>,
    data: &[u8],
    stale: bool,
) -> Result<(), Error> {
    // Обидві межі — до першого кадру: телефон такого однаково не прийняв би.
    if data.len() > MAX_SNAPSHOT {
        return Err(Error::TooLarge);
    }
    if data.is_empty() {
        return Err(Error::Protocol);
    }
    let len = u32::try_from(data.len()).map_err(|_| Error::TooLarge)?;
    let mut head = vec![MSG_SNAPSHOT, u8::from(stale)];
    head.extend_from_slice(&len.to_be_bytes());
    send_long(channel, &head, data)
}
