//! Блок ключів для Keychain. Swift його не розбирає.
//!
//! Версія 1: байт версії | номер 16 | ключ пристрою 32 | ключ копії 32 |
//! довжина адреси 1 | адреса текстом.

use std::net::SocketAddr;

use phone_core::{Id, Secret};
use zeroize::Zeroizing;

const VERSION: u8 = 1;

// Без `Debug`: тут ключі й адреса Mac.
pub(crate) struct Keys {
    pub id: Id,
    pub key: Secret,
    pub copy_key: Secret,
    pub addr: SocketAddr,
}

pub(crate) fn encode(
    id: &Id,
    key: &Secret,
    copy_key: &Secret,
    addr: SocketAddr,
) -> Zeroizing<Vec<u8>> {
    let text = addr.to_string();
    // Місце наперед: переростання лишило б у пам'яті незатерту копію ключів.
    let mut out = Zeroizing::new(Vec::with_capacity(1 + 16 + 32 + 32 + 1 + text.len()));
    out.push(VERSION);
    out.extend_from_slice(id);
    out.extend_from_slice(key.expose());
    out.extend_from_slice(copy_key.expose());
    // Без довжини обрізаний порт лишався б чинною адресою, і ключ пішов би не
    // туди. Адреса сокета коротша за 64 байти; хибна довжина дала б лише відмову.
    out.push(u8::try_from(text.len()).unwrap_or(u8::MAX));
    out.extend_from_slice(text.as_bytes());
    out
}

pub(crate) fn decode(block: &[u8]) -> Option<Keys> {
    let (&version, rest) = block.split_first()?;
    if version != VERSION {
        return None;
    }
    let (id, rest) = rest.split_first_chunk::<16>()?;
    let (key, rest) = rest.split_first_chunk::<32>()?;
    let (copy_key, rest) = rest.split_first_chunk::<32>()?;
    let (&len, text) = rest.split_first()?;
    if text.len() != usize::from(len) {
        return None;
    }
    let text = std::str::from_utf8(text).ok()?;
    let addr: SocketAddr = text.parse().ok()?;
    if addr.port() == 0 || addr.ip().is_unspecified() || addr.to_string() != text {
        return None;
    }
    Some(Keys {
        id: *id,
        key: Secret::from_bytes(*key),
        copy_key: Secret::from_bytes(*copy_key),
        addr,
    })
}
