//! Кадри та строк з'єднання перевіряються на справжніх сокетах: тайм-аути
//! живуть в ОС, підставний потік їх не відтворив би.

use std::io::{Cursor, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use phone_core::{read_frame, write_frame, Error, Secret, TcpConn, MAX_FRAME};

fn pair() -> (TcpStream, TcpStream) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let (b, _) = l.accept().unwrap();
    (a, b)
}

#[test]
fn frame_roundtrip() {
    let (a, b) = pair();
    let limit = Duration::from_secs(10);
    let mut a = TcpConn::new(a, limit).unwrap();
    let mut b = TcpConn::new(b, limit).unwrap();
    for len in [1, MAX_FRAME] {
        let body: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
        let sent = body.clone();
        // Окремий потік: великий кадр не вміщується в буфер сокета.
        let writer = thread::spawn(move || {
            write_frame(&mut a, &sent).unwrap();
            a
        });
        assert_eq!(read_frame(&mut b).unwrap(), body);
        a = writer.join().unwrap();
    }
}

#[test]
fn frame_rejects_empty_and_oversize() {
    let mut out = Vec::new();
    assert_eq!(write_frame(&mut out, &[]), Err(Error::Protocol));
    assert_eq!(
        write_frame(&mut out, &vec![0; MAX_FRAME + 1]),
        Err(Error::TooLarge)
    );
    assert!(out.is_empty(), "відхилений кадр не має лишати байтів");
    assert_eq!(read_frame(&mut Cursor::new([0u8, 0])), Err(Error::Protocol));
}

#[test]
fn cut_frame_is_closed() {
    let (mut a, b) = pair();
    let mut b = TcpConn::new(b, Duration::from_secs(5)).unwrap();
    a.write_all(&100u16.to_be_bytes()).unwrap();
    a.write_all(&[1; 40]).unwrap();
    drop(a);
    assert_eq!(read_frame(&mut b), Err(Error::Closed));
}

#[test]
fn slow_peer_hits_total_limit() {
    let (mut a, b) = pair();
    let writer = thread::spawn(move || {
        a.write_all(&1000u16.to_be_bytes()).unwrap();
        // Обмежений цикл: якщо строк не спрацює, тест усе одно завершиться.
        for _ in 0..60 {
            thread::sleep(Duration::from_millis(50));
            if a.write_all(&[1]).is_err() {
                break;
            }
        }
    });
    let start = Instant::now();
    let mut b = TcpConn::new(b, Duration::from_millis(300)).unwrap();
    let got = read_frame(&mut b);
    let spent = start.elapsed();
    drop(b);
    writer.join().unwrap();
    assert_eq!(got, Err(Error::Io(std::io::ErrorKind::TimedOut)));
    assert!(spent <= Duration::from_millis(600), "{spent:?}");
}

#[test]
fn secret_debug_hides_value() {
    assert_eq!(format!("{:?}", Secret::from_bytes([7; 32])), "Secret(…)");
}

#[test]
fn closed_both_ways_still_reads_rest_then_closed() {
    let (mut a, b) = pair();
    let raw = b.try_clone().unwrap();
    let mut b = TcpConn::new(b, Duration::from_secs(5)).unwrap();
    a.write_all(&[0, 3, 1, 2, 3]).unwrap();
    drop(a);
    raw.shutdown(std::net::Shutdown::Write).unwrap();
    // macOS на такому сокеті відмовляє в налаштуванні тайм-ауту (EINVAL), і
    // без обходу вже отриманий кадр губився б за незрозумілою помилкою.
    thread::sleep(Duration::from_millis(100));
    assert_eq!(read_frame(&mut b), Ok(vec![1, 2, 3]));
    assert_eq!(read_frame(&mut b), Err(Error::Closed));
}
