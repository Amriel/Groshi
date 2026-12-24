//! Підключення телефона: запрошення з QR, відбиток, шість цифр.

use std::fmt::Write as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use blake2::{Blake2s256, Digest};
use zeroize::Zeroizing;

use crate::session::{hello, Channel, Limits, KIND_PAIR};
use crate::{fill_random, random_id, write_frame, Conn, Error, Id, Secret};

/// Скільки живе запрошення. Дотримується `Host`.
pub const INVITE_TTL: Duration = Duration::from_secs(120);
/// Спроб ввести шість цифр на Mac.
pub const CODE_TRIES: u8 = 3;

/// Перші байти повідомлень підключення.
pub(crate) const MSG_COMMIT: u8 = 0x10;
pub(crate) const MSG_MAC_NONCE: u8 = 0x11;
pub(crate) const MSG_REVEAL: u8 = 0x12;
pub(crate) const MSG_KEY: u8 = 0x13;
pub(crate) const MSG_STORED: u8 = 0x14;
pub(crate) const MSG_DENIED: u8 = 0x15;

const QR_TAG: &str = "GROSHI1";

/// Адреси, які Tailscale роздає пристроям: 100.64.0.0/10.
pub fn from_tailnet(addr: Ipv4Addr) -> bool {
    let [a, b, ..] = addr.octets();
    a == 100 && (64..=127).contains(&b)
}

/// Те, що Mac показує у QR-коді.
#[derive(Debug)]
pub struct Invite {
    pub id: Id,
    pub secret: Secret,
    pub addr: SocketAddr,
}

impl Invite {
    pub fn new(addr: SocketAddr) -> Result<Self, Error> {
        Ok(Invite {
            id: random_id()?,
            secret: Secret::random()?,
            addr,
        })
    }

    /// Навмисно не посилання: `groshi://…` системна камера віддала б будь-якій
    /// апці з такою схемою.
    pub fn to_qr(&self) -> String {
        // Місце з запасом наперед: переростання лишило б у пам'яті копії
        // рядка з секретом, яких уже не затерти.
        let mut out = String::with_capacity(192);
        out.push_str(QR_TAG);
        out.push(' ');
        push_hex(&mut out, &self.id);
        out.push(' ');
        push_hex(&mut out, self.secret.expose());
        out.push(' ');
        let mut ip = self.addr.ip().to_string();
        ip.make_ascii_uppercase();
        out.push_str(&ip);
        // Запис у `String` не відмовляє.
        let _ = write!(out, " {}", self.addr.port());
        out
    }

    pub fn from_qr(s: &str) -> Result<Self, Error> {
        let text = s.trim();
        let mut parts = text.split(' ');
        let (Some(QR_TAG), Some(id), Some(secret), Some(ip), Some(port), None) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            return Err(Error::Protocol);
        };
        let ip: IpAddr = ip.parse().map_err(|_| Error::Protocol)?;
        let port: u16 = port.parse().map_err(|_| Error::Protocol)?;
        if port == 0 || ip.is_unspecified() {
            return Err(Error::Protocol);
        }
        let mut inv = Invite {
            id: [0; 16],
            secret: Secret([0; 32]),
            addr: SocketAddr::new(ip, port),
        };
        read_hex(id, &mut inv.id)?;
        read_hex(secret, &mut inv.secret.0)?;
        // Приймається лише той самий запис, який робить `to_qr`: інакше
        // пройшли б малі літери, `+1`, нулі попереду та інші форми адреси.
        if Zeroizing::new(inv.to_qr()).as_str() != text {
            return Err(Error::Protocol);
        }
        Ok(inv)
    }
}

fn push_hex(out: &mut String, bytes: &[u8]) {
    for b in bytes {
        let _ = write!(out, "{b:02X}");
    }
}

fn read_hex(text: &str, out: &mut [u8]) -> Result<(), Error> {
    if text.len() != out.len() * 2 {
        return Err(Error::Protocol);
    }
    let nibble = |c: u8| match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => Err(Error::Protocol),
    };
    let (pairs, _) = text.as_bytes().as_chunks::<2>();
    for (byte, &[hi, lo]) in out.iter_mut().zip(pairs) {
        *byte = nibble(hi)? << 4 | nibble(lo)?;
    }
    Ok(())
}

// Мітка розводить два застосування хешу. Роздільники між частинами не потрібні:
// кожна має сталу довжину (мітка в межах свого застосування, `hh`, `np`, `nm` —
// по 32 байти), тож різні набори не дають однакового входу.
fn blake(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Blake2s256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

/// Відбиток числа телефона, прив'язаний до цієї сесії.
pub(crate) fn commit(hash: &[u8; 32], np: &[u8; 32]) -> [u8; 32] {
    blake(&[b"groshi-commit", hash, np])
}

/// Шість цифр, які людина переписує з телефона на Mac.
pub(crate) fn code(hash: &[u8; 32], np: &[u8; 32], nm: &[u8; 32]) -> String {
    let [a, b, c, d, e, f, g, h, ..] = blake(&[b"groshi-code", hash, np, nm]);
    digits([a, b, c, d, e, f, g, h])
}

pub(crate) fn digits(first8: [u8; 8]) -> String {
    format!("{:06}", u64::from_be_bytes(first8) % 1_000_000)
}

/// Бік телефона. `show_code` отримує 6 цифр для екрана; `store` зберігає ключ і
/// повертає, чи вдалося.
///
/// Запрошення забирається: один скан — одна спроба. Будь-яка помилка означає
/// новий QR, і автоповтору бути не повинно, бо кожен повтор дає посередникові з
/// секретом QR ще одну спробу вгадати код.
pub fn pair<C: Conn>(
    c: &mut C,
    inv: Invite,
    show_code: impl FnOnce(&str),
    store: impl FnOnce(&Id, &Secret) -> bool,
) -> Result<(), Error> {
    let mut np = [0; 32];
    fill_random(&mut np)?;
    pair_with(c, inv, show_code, store, np, &Limits::default())
}

/// `np` — аргументом, щоб тести могли задати стале число.
pub(crate) fn pair_with<C: Conn>(
    c: &mut C,
    inv: Invite,
    show_code: impl FnOnce(&str),
    store: impl FnOnce(&Id, &Secret) -> bool,
    np: [u8; 32],
    limits: &Limits,
) -> Result<(), Error> {
    c.limit(limits.hello)?;
    let intro = hello(KIND_PAIR, &inv.id);
    write_frame(c, &intro)?;
    let mut channel = Channel::initiate(c, &inv.secret, &intro)?;
    channel.limit(limits.pair)?;
    let hash = channel.hash();

    // Спершу лише відбиток: своє число телефон відкриє, коли Mac уже назвав
    // своє і не зможе його підлаштувати.
    let mut msg = vec![MSG_COMMIT];
    msg.extend_from_slice(&commit(&hash, &np));
    channel.send(&msg)?;

    let reply = channel.recv()?;
    let Some((&MSG_MAC_NONCE, nm)) = reply.split_first() else {
        return Err(Error::Protocol);
    };
    let nm = <[u8; 32]>::try_from(nm).map_err(|_| Error::Protocol)?;

    let mut msg = vec![MSG_REVEAL];
    msg.extend_from_slice(&np);
    channel.send(&msg)?;
    show_code(&code(&hash, &np, &nm));

    let reply = Zeroizing::new(channel.recv()?);
    let body = match reply.split_first() {
        Some((&MSG_KEY, body)) => body,
        Some((&MSG_DENIED, [])) => return Err(Error::Denied),
        _ => return Err(Error::Protocol),
    };
    let (id, secret) = body.split_first_chunk::<16>().ok_or(Error::Protocol)?;
    let secret = <&[u8; 32]>::try_from(secret).map_err(|_| Error::Protocol)?;
    // Заповнюємо на місці, щоб не лишати незатертої копії в стеку.
    let mut key = Secret([0; 32]);
    key.0.copy_from_slice(secret);

    if !store(id, &key) {
        return Err(Error::Denied);
    }
    // Ключ уже чинний на обох боках: Mac зберіг його раніше, ніж відправив. Якби
    // загублене підтвердження давало помилку, телефон показав би «не підключено»
    // з робочим ключем у сховищі.
    let _ = channel.send(&[MSG_STORED]);
    Ok(())
}

#[cfg(test)]
mod tailnet_tests {
    use super::*;

    #[test]
    fn the_tailnet_range_has_exact_borders() {
        for (ip, inside) in [
            ([100, 63, 255, 255], false),
            ([100, 64, 0, 0], true),
            ([100, 127, 255, 255], true),
            ([100, 128, 0, 0], false),
            ([101, 64, 0, 0], false),
            ([127, 0, 0, 1], false),
            ([0, 0, 0, 0], false),
        ] {
            assert_eq!(from_tailnet(ip.into()), inside, "{ip:?}");
        }
    }
}
