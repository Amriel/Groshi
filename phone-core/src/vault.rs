//! Шифровані файли на диску телефона: копія знімка й чернетки.
//!
//! Копія: `GRV1` + `saved_at` (i64 BE) + nonce (24 байти) + шифротекст із тегом.
//! Чернетки: `GRD1` + nonce + шифротекст із тегом. Заголовки різні, тож одне
//! замість другого не відкриється.

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305};

use crate::{fill_random, Error, Secret, MAX_SNAPSHOT};

const MAGIC: &[u8; 4] = b"GRV1";
const DRAFTS: &[u8; 4] = b"GRD1";
// XChaCha, а не звичайний ChaCha20-Poly1305: ключ той самий для всіх копій, а
// лічильник nonce на телефоні може відкотитись (перевстановлення, відновлення з
// резерву). 24 байти дозволяють брати nonce навмання з нехтовно малим ризиком
// повтору, чого 12 байтів не дають.
const NONCE: usize = 24;
const TAG: usize = 16;

pub fn seal(key: &Secret, saved_at: i64, plain: &[u8]) -> Result<Vec<u8>, Error> {
    // Вік копії їде відкрито, але входить у додаткові дані: підправлений вік не
    // відкриється, тож стару копію не видати за свіжу.
    let mut header = MAGIC.to_vec();
    header.extend_from_slice(&saved_at.to_be_bytes());
    encrypt(key, header, plain)
}

pub fn open(key: &Secret, file: &[u8]) -> Result<(i64, Vec<u8>), Error> {
    let (saved_at, plain) = decrypt::<8>(key, MAGIC, file)?;
    Ok((i64::from_be_bytes(saved_at), plain))
}

pub fn seal_drafts(key: &Secret, plain: &[u8]) -> Result<Vec<u8>, Error> {
    encrypt(key, DRAFTS.to_vec(), plain)
}

pub fn open_drafts(key: &Secret, file: &[u8]) -> Result<Vec<u8>, Error> {
    let ([], plain) = decrypt::<0>(key, DRAFTS, file)?;
    Ok(plain)
}

fn encrypt(key: &Secret, header: Vec<u8>, plain: &[u8]) -> Result<Vec<u8>, Error> {
    // Те, що відкрити відмовимося, не слід і записувати.
    if plain.len() > MAX_SNAPSHOT {
        return Err(Error::TooLarge);
    }
    let mut nonce = [0; NONCE];
    fill_random(&mut nonce)?;

    let mut file = header;
    file.reserve_exact(NONCE + plain.len() + TAG);
    let sealed = XChaCha20Poly1305::new(key.expose().into())
        .encrypt(
            &nonce.into(),
            Payload {
                msg: plain,
                aad: &file,
            },
        )
        .map_err(|_| Error::Crypto)?;
    file.extend_from_slice(&nonce);
    file.extend_from_slice(&sealed);
    Ok(file)
}

/// `EXTRA` — відкриті байти заголовка після позначки формату.
fn decrypt<const EXTRA: usize>(
    key: &Secret,
    magic: &[u8; 4],
    file: &[u8],
) -> Result<([u8; EXTRA], Vec<u8>), Error> {
    let header = magic.len() + EXTRA;
    let overhead = header + NONCE + TAG;
    // Розмір перевіряється першим: розшифрування копіює весь вхід у пам'ять.
    if file.len() > MAX_SNAPSHOT + overhead {
        return Err(Error::TooLarge);
    }
    // Коротший за порожню копію файл не міг вийти з `seal`: це не наш формат,
    // а не хибний ключ.
    if file.len() < overhead {
        return Err(Error::Protocol);
    }
    let (header, rest) = file.split_at_checked(header).ok_or(Error::Protocol)?;
    let extra = header
        .strip_prefix(magic)
        .and_then(|t| t.first_chunk::<EXTRA>())
        .ok_or(Error::Protocol)?;
    let (nonce, sealed) = rest.split_first_chunk::<NONCE>().ok_or(Error::Protocol)?;
    let plain = XChaCha20Poly1305::new(key.expose().into())
        .decrypt(
            &(*nonce).into(),
            Payload {
                msg: sealed,
                aad: header,
            },
        )
        .map_err(|_| Error::Crypto)?;
    Ok((*extra, plain))
}
