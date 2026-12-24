//! Шифрована копія знімка: будь-яка зміна файла мусить дати відмову, не паніку.

use phone_core::{open, seal, Error, Secret, MAX_SNAPSHOT};

// Магія + час + nonce + тег: стільки копія додає до вмісту.
const OVERHEAD: usize = 4 + 8 + 24 + 16;
// Усі байти різні, щоб перевірка відрізнила BE від LE.
const SAVED_AT: i64 = 0x0102_0304_0506_0708;

fn key() -> Secret {
    Secret::from_bytes([7; 32])
}

#[test]
fn roundtrip() {
    for (saved_at, plain) in [(SAVED_AT, &b"snapshot"[..]), (-1, &b""[..])] {
        let file = seal(&key(), saved_at, plain).unwrap();
        assert_eq!(open(&key(), &file), Ok((saved_at, plain.to_vec())));
    }
}

#[test]
fn format_is_stable() {
    let file = seal(&key(), SAVED_AT, b"snapshot").unwrap();
    assert_eq!(&file[..4], b"GRV1");
    assert_eq!(&file[4..12], &SAVED_AT.to_be_bytes());
    assert_eq!(file.len(), b"snapshot".len() + OVERHEAD);
}

#[test]
fn two_seals_differ() {
    let a = seal(&key(), SAVED_AT, b"snapshot").unwrap();
    let b = seal(&key(), SAVED_AT, b"snapshot").unwrap();
    // Порівнюємо nonce й шифротекст окремо: повтор nonce ламає шифр.
    assert_ne!(a[12..36], b[12..36]);
    assert_ne!(a[36..], b[36..]);
}

#[test]
fn every_flipped_byte_fails() {
    let file = seal(&key(), SAVED_AT, b"snapshot").unwrap();
    for i in 0..file.len() {
        let mut bad = file.clone();
        bad[i] ^= 1;
        // Байти 4..12 доводять, що вік копії захищений як додаткові дані.
        let want = if i < 4 {
            Error::Protocol
        } else {
            Error::Crypto
        };
        assert_eq!(open(&key(), &bad), Err(want), "позиція {i}");
    }
}

#[test]
fn every_truncation_fails() {
    let file = seal(&key(), SAVED_AT, b"snapshot").unwrap();
    for len in 0..file.len() {
        // Коротше за порожню копію — це не наш формат, а не хибний ключ.
        let want = if len < OVERHEAD {
            Error::Protocol
        } else {
            Error::Crypto
        };
        assert_eq!(open(&key(), &file[..len]), Err(want), "довжина {len}");
    }
}

#[test]
fn wrong_key_fails() {
    let file = seal(&key(), SAVED_AT, b"snapshot").unwrap();
    let other = Secret::from_bytes([8; 32]);
    assert_eq!(open(&other, &file), Err(Error::Crypto));
}

#[test]
fn no_plaintext_inside() {
    let word = "Пекарня".as_bytes();
    let plain = "{\"title\":\"Пекарня\"}".as_bytes();
    let file = seal(&key(), SAVED_AT, plain).unwrap();
    assert!(plain.windows(word.len()).any(|w| w == word));
    assert!(!file.windows(word.len()).any(|w| w == word));
}

#[test]
fn size_limit() {
    let mut plain = vec![0; MAX_SNAPSHOT];
    let file = seal(&key(), SAVED_AT, &plain).unwrap();
    assert_eq!(open(&key(), &file).map(|(_, p)| p.len()), Ok(MAX_SNAPSHOT));
    plain.push(0);
    assert_eq!(seal(&key(), SAVED_AT, &plain), Err(Error::TooLarge));
    let huge = vec![0; MAX_SNAPSHOT + OVERHEAD + 1];
    assert_eq!(open(&key(), &huge), Err(Error::TooLarge));
}
