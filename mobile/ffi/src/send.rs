//! Відправлення команди на Mac: поруч із `fetch`, тим самим сокетом, який
//! рве `close`.

use std::io::{self, Read, Write};
use std::sync::Arc;
use std::time::Duration;

use phone_core::{Conn, Error};

use crate::draft::outbox::{Reply, Request, Sent};
use crate::draft::{DraftError, Drafts};
use crate::{reason, Phone, PhoneError};

/// Перші два кадри — вступ і рукостискання; команда починається з третього, а
/// кожен кадр скидається рівно раз.
const BEFORE_COMMAND: u32 = 2;

/// Рахує кадри, щоб знати, чи могла команда дійти до Mac.
struct Counted<C> {
    conn: C,
    frames: u32,
}

impl<C: Read> Read for Counted<C> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.conn.read(buf)
    }
}

impl<C: Write> Write for Counted<C> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.conn.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.frames = self.frames.saturating_add(1);
        self.conn.flush()
    }
}

impl<C: Conn> Conn for Counted<C> {
    fn limit(&mut self, total: Duration) -> Result<(), Error> {
        self.conn.limit(total)
    }
}

fn why(e: &Error) -> &'static str {
    match e {
        Error::Io(kind) => reason(*kind),
        Error::Closed => "з'єднання закрито",
        Error::Crypto => "не вдалося встановити захищений зв'язок",
        Error::Version => "оновіть «Гроші»",
        Error::TooLarge => "зміна завелика",
        _ => "порушення протоколу",
    }
}

impl Phone {
    fn deliver(&self, request: &Request) -> Reply {
        #[cfg(feature = "demo")]
        if let Some(fake) = &self.fake {
            return fake.answer(&request.order);
        }
        self.wire(request)
    }

    fn wire(&self, request: &Request) -> Reply {
        let (conn, _held) = match self.connection() {
            Ok(c) => c,
            Err(PhoneError::Unreachable { .. }) => return Reply::NotSent("з'єднатися не вдалося"),
            Err(_) => return Reply::NotSent("з'єднання не встановлено"),
        };
        let mut conn = Counted { conn, frames: 0 };
        match phone_core::send_change(&mut conn, &self.keys.id, &self.keys.key, &request.order) {
            Ok(outcome) => Reply::Mac(outcome),
            Err(e) if conn.frames <= BEFORE_COMMAND => Reply::NotSent(why(&e)),
            Err(_) => Reply::Unknown,
        }
    }
}

#[uniffi::export]
impl Phone {
    /// Чернетки з байтів файла; порожньо — чернеток немає.
    pub fn drafts(&self, file: Vec<u8>) -> Result<Arc<Drafts>, DraftError> {
        Drafts::with_key(self.keys.copy_key.clone(), &file).map(Arc::new)
    }

    /// Відправити підготовлену команду. Чекає на мережу: не з головного потоку.
    /// Кличеться лише після того, як байти з `Outgoing` записано.
    pub fn send(&self, drafts: Arc<Drafts>, request: Arc<Request>) -> Sent {
        // Замок чернеток на час мережі не тримаємо: людина править далі.
        let reply = self.deliver(&request);
        drafts.state().finish(&request, reply)
    }
}
