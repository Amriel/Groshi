//! З'єднання з єдиним строком на все й кадри «довжина u16 BE + тіло».

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use crate::{Error, MAX_FRAME};

pub trait Conn: Read + Write {
    /// Новий строк на все подальше читання й запис, рахуючи від цієї миті.
    fn limit(&mut self, total: Duration) -> Result<(), Error>;
}

/// Тайм-аут на одне читання не зупинив би того, хто шле по байту на секунду,
/// тому перед кожним системним викликом ставиться залишок до спільного строку.
pub struct TcpConn {
    stream: TcpStream,
    deadline: Instant,
}

impl TcpConn {
    pub fn new(s: TcpStream, total: Duration) -> Result<Self, Error> {
        // Прийняте з неблокуючого слухача з'єднання на macOS і Windows
        // успадковує цей режим, і тоді тайм-аути не діють.
        s.set_nonblocking(false)?;
        Ok(TcpConn {
            stream: s,
            deadline: deadline(total)?,
        })
    }

    fn left(&self) -> io::Result<Duration> {
        // Нульовий тайм-аут сокет не приймає, тож прострочене відсікаємо тут.
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    }
}

fn deadline(total: Duration) -> Result<Instant, Error> {
    Instant::now().checked_add(total).ok_or(Error::TooLarge)
}

// Коли обидва напрямки закриті, macOS відмовляє в налаштуванні тайм-ауту
// (EINVAL), і отриманий, але ще не прочитаний кадр губився б. Блокуватися на
// такому сокеті нічому: читання віддасть залишок або кінець, запис — помилку.
// Нульового тайм-ауту тут не буває, тож InvalidInput означає лише це.
fn armed(set: io::Result<()>) -> io::Result<()> {
    match set {
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => Ok(()),
        other => other,
    }
}

fn timed_out(e: io::Error) -> io::Error {
    if e.kind() == io::ErrorKind::WouldBlock {
        io::ErrorKind::TimedOut.into()
    } else {
        e
    }
}

impl Conn for TcpConn {
    fn limit(&mut self, total: Duration) -> Result<(), Error> {
        self.deadline = deadline(total)?;
        Ok(())
    }
}

impl Read for TcpConn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.left()?;
        armed(self.stream.set_read_timeout(Some(left)))?;
        self.stream.read(buf).map_err(timed_out)
    }
}

impl Write for TcpConn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let left = self.left()?;
        armed(self.stream.set_write_timeout(Some(left)))?;
        self.stream.write(buf).map_err(timed_out)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

pub fn read_frame(r: &mut impl Read) -> Result<Vec<u8>, Error> {
    let mut head = [0; 2];
    r.read_exact(&mut head)?;
    let len = usize::from(u16::from_be_bytes(head));
    if len == 0 {
        return Err(Error::Protocol);
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)?;
    Ok(body)
}

pub fn write_frame(w: &mut impl Write, body: &[u8]) -> Result<(), Error> {
    if body.is_empty() {
        return Err(Error::Protocol);
    }
    if body.len() > MAX_FRAME {
        return Err(Error::TooLarge);
    }
    let len = u16::try_from(body.len()).map_err(|_| Error::TooLarge)?;
    // Одним записом: окремий заголовок ішов би окремим пакетом.
    let mut frame = Vec::with_capacity(body.len() + 2);
    frame.extend_from_slice(&len.to_be_bytes());
    frame.extend_from_slice(body);
    w.write_all(&frame)?;
    w.flush()?;
    Ok(())
}
