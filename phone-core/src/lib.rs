//! Спільна для Mac та iPhone частина «Грошей»: кадри, сесія, знімок, зміни.

#![forbid(unsafe_code)]
// Десктоп збирається з panic = "abort": паніка на чужому байті вбила б усю
// апку. У тестах паніка і є способом провалити перевірку, тому там дозволено.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

use std::fmt;
use std::io;

use zeroize::ZeroizeOnDrop;

mod ask;
mod ask_serve;
mod change;
mod edit;
mod fop;
pub mod invest;
mod mask;
mod pair;
mod server;
mod session;
mod snapshot;
mod vault;
mod wire;

#[cfg(test)]
mod ask_tests;
#[cfg(test)]
mod change_tests;
#[cfg(test)]
mod edit_tests;
#[cfg(test)]
mod pair_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod settled_tests;
#[cfg(test)]
mod testkit;

pub use ask::{
    ask, follow, stop_ask, End, Look, Progress, Question, Shown, Told, MAX_ANSWER, MAX_ASK,
    MAX_QUESTION,
};
pub use change::{
    Ccy, Change, Format, InvoiceDraft, Order, Outcome, PaidChange, Prices, ProjectDraft, Receipt,
    Refusal, Restore, RowDraft, Status, StatusChange, SwitchOff, Unit,
};
pub use edit::{
    like_fits, Bank, CashAdd, DebtAdd, DebtBack, Edit, EditCat, EditTag, FindAnswer, OpCategory,
    OpNote, OpRefund, OpTag, Price, SubscriptionDraft, Tag, MAX_MEMO, MAX_WHO,
};
pub use fop::{Fop, FopQuarter};
pub use mask::mask;
pub use pair::{from_tailnet, pair, Invite, CODE_TRIES, INVITE_TTL};
pub use server::{handle, Device, Host, Served, SnapshotFor};
pub use session::{fetch, send_change, Reply};
pub use snapshot::{
    prepare, read, Account, Advisor, Allow, Base, CapPoint, Capital, Cat, Chat, Choice, Client,
    Debt, Every, Forecast, Invoice, Limit, Mcc, Model, Month, MonthSum, Months, Op, OpKind, Orig,
    Pay, PayKind, Position, Prepared, Project, Rate, Regular, Row, Said, Snapshot, Sources,
    Suggest, Template, WorkType, SNAP_V,
};
pub use vault::{open, open_drafts, seal, seal_drafts};
pub use wire::{read_frame, write_frame, Conn, TcpConn};

/// Найбільше тіло кадру: довжина їде двома байтами.
pub const MAX_FRAME: usize = 65_535;
/// Межа знімка, щоб чужа довжина не змусила телефон виділити гігабайти.
pub const MAX_SNAPSHOT: usize = 4 * 1024 * 1024;
/// Межа команди; кошторис із сотнею рядків має свою, більшу.
pub const MAX_CHANGE: usize = 8 * 1024;
pub const MAX_PROJECT: usize = 128 * 1024;
/// Межа файла рахунку у відповіді.
pub const MAX_DOC: usize = 2 * 1024 * 1024;
/// Порт сталий: правило доступу в Tailscale дозволяє один порт.
pub const DEFAULT_PORT: u16 = 47613;

/// Випадковий номер пристрою чи запрошення. Не секрет.
pub type Id = [u8; 16];

/// Помилки навмисно не містять переданих даних: вони потрапляють у журнали.
#[derive(Debug, PartialEq)]
pub enum Error {
    Io(io::ErrorKind),
    Closed,
    Protocol,
    Crypto,
    TooLarge,
    Unknown,
    Version,
    Denied,
    BadSnapshot(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(kind) => write!(f, "помилка вводу-виводу: {kind}"),
            Error::Closed => f.write_str("з'єднання закрито"),
            Error::Protocol => f.write_str("порушення протоколу"),
            Error::Crypto => f.write_str("помилка шифрування"),
            Error::TooLarge => f.write_str("завеликі дані"),
            Error::Unknown => f.write_str("невідомий пристрій"),
            Error::Version => f.write_str("несумісна версія"),
            Error::Denied => f.write_str("відмовлено"),
            Error::BadSnapshot(why) => write!(f, "неприйнятний знімок: {why}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        use io::ErrorKind as K;
        match e.kind() {
            // Для користувача це одне й те саме: той бік пішов.
            K::UnexpectedEof | K::ConnectionReset | K::BrokenPipe | K::ConnectionAborted => {
                Error::Closed
            }
            // Тайм-аут сокета: macOS каже WouldBlock, Windows — TimedOut.
            K::WouldBlock | K::TimedOut => Error::Io(K::TimedOut),
            kind => Error::Io(kind),
        }
    }
}

/// 256-бітний ключ. Затирається при звільненні й не друкується.
#[derive(Clone, ZeroizeOnDrop)]
pub struct Secret([u8; 32]);

impl Secret {
    pub fn random() -> Result<Self, Error> {
        // Заповнюємо на місці, щоб не лишати незатертої копії в стеку.
        let mut s = Secret([0; 32]);
        fill_random(&mut s.0)?;
        Ok(s)
    }

    pub fn from_bytes(b: [u8; 32]) -> Self {
        Secret(b)
    }

    pub fn expose(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(…)")
    }
}

pub fn random_id() -> Result<Id, Error> {
    let mut id = [0; 16];
    fill_random(&mut id)?;
    Ok(id)
}

// Без системної випадковості ключі створювати не можна: це відмова шифрування.
fn fill_random(buf: &mut [u8]) -> Result<(), Error> {
    getrandom::fill(buf).map_err(|_| Error::Crypto)
}
