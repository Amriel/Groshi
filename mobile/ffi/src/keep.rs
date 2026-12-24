//! Скільки копії жити без зв'язку з Mac. Чисті функції: Swift лише кладе байти
//! позначок у Keychain.

const KEEP_SECS: i64 = 14 * 86_400;

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Marks {
    /// Останній вдалий зв'язок.
    pub contact: i64,
    /// `saved_at` останньої записаної копії.
    pub saved_at: i64,
    /// Найбільший побачений час: годинник, переведений назад, строк не подовжує.
    pub seen: i64,
}

#[derive(Debug, PartialEq, uniffi::Record)]
pub struct Verdict {
    pub erase_copy: bool,
    /// Що записати назад; `None` — записувати нічого.
    pub marks: Option<Marks>,
}

#[uniffi::export]
pub fn check_marks(marks: Option<Marks>, now: i64) -> Verdict {
    // Без позначок вік копії невідомий, тож лишати її не можна.
    let Some(mut marks) = marks else {
        return Verdict {
            erase_copy: true,
            marks: None,
        };
    };
    marks.seen = marks.seen.max(marks.contact).max(now);
    Verdict {
        erase_copy: marks.seen.saturating_sub(marks.contact) > KEEP_SECS,
        marks: Some(marks),
    }
}

/// Вдалий зв'язок скидає й найбільший побачений час: інакше раз виставлений
/// наперед годинник стирав би копію вічно.
#[uniffi::export]
pub fn marks_after_contact(saved_at: i64, now: i64) -> Marks {
    Marks {
        contact: now,
        saved_at,
        seen: now,
    }
}

/// 24 байти, старший перший: `contact`, `saved_at`, `seen`.
#[uniffi::export]
pub fn marks_to_bytes(marks: Marks) -> Vec<u8> {
    [marks.contact, marks.saved_at, marks.seen]
        .map(i64::to_be_bytes)
        .concat()
}

#[uniffi::export]
pub fn marks_from_bytes(bytes: Vec<u8>) -> Option<Marks> {
    let (contact, rest) = bytes.split_first_chunk::<8>()?;
    let (saved_at, rest) = rest.split_first_chunk::<8>()?;
    let seen = <[u8; 8]>::try_from(rest).ok()?;
    Some(Marks {
        contact: i64::from_be_bytes(*contact),
        saved_at: i64::from_be_bytes(*saved_at),
        seen: i64::from_be_bytes(seen),
    })
}
