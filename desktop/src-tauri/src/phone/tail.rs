//! Tailscale: адреса, версія й `hybrid-pq` від його ж консольної програми.

use std::io::{self, Read};
use std::net::{Ipv4Addr, TcpListener, UdpSocket};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

/// Старіші знімки віддають, але новий телефон не підключають.
const MIN_VERSION: (u32, u32, u32) = (1, 106, 5);
/// Лише сталі шляхи: програма з `PATH` могла б виявитися чужою.
const PROGRAMS: [&str; 2] = [
    "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    "/opt/homebrew/bin/tailscale",
];
const LIMIT: Duration = Duration::from_secs(5);
/// `status` із сотнями пристроїв займає десятки кілобайтів; це запас.
const MAX_OUTPUT: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    NoApp,
    Off,
    NoAddr,
    Old,
    PortBusy,
    Keychain,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tail {
    pub addr: Ipv4Addr,
    pub version: (u32, u32, u32),
}

pub use phone_core::from_tailnet;

/// Шов для тестів: вони не кличуть справжній Tailscale.
pub trait Tailscale: Send + Sync {
    fn status(&self) -> Result<Tail, Why>;
    /// Чи йде звʼязок із цим пристроєм із постквантовим захистом.
    fn pq(&self, peer: Ipv4Addr) -> bool;
    /// Дешева перевірка «адреса ще наша»: привʼязати сокет можна лише до
    /// адреси, яка є на одному з інтерфейсів.
    fn has_addr(&self, addr: Ipv4Addr) -> bool {
        UdpSocket::bind((addr, 0)).is_ok()
    }
    fn bind(&self, addr: Ipv4Addr, port: u16) -> io::Result<TcpListener> {
        TcpListener::bind((addr, port))
    }
}

pub fn is_old(tail: &Tail) -> bool {
    tail.version < MIN_VERSION
}

/// `1.106.7-t1a2b3c-g4d5e` → (1, 106, 7). Нерозібрана версія вважається
/// старою: тоді новий телефон не підключиться, доки це не зʼясують.
fn parse_version(text: &str) -> (u32, u32, u32) {
    let numbers = text.split(['-', '+']).next().unwrap_or_default();
    let mut parts = numbers.split('.').map(str::parse::<u32>);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(a)), Some(Ok(b)), Some(Ok(c))) => (a, b, c),
        _ => (0, 0, 0),
    }
}

/// Відповідь `status --json`.
pub fn parse_status(json: &str) -> Result<Tail, Why> {
    let v: Value = serde_json::from_str(json).map_err(|_| Why::Off)?;
    if v.get("BackendState").and_then(Value::as_str) != Some("Running") {
        return Err(Why::Off);
    }
    // Лише з мережі Tailscale: так зіпсована відповідь не змусить слухати
    // 0.0.0.0 чи домашню мережу.
    let addr = v
        .get("Self")
        .and_then(|s| s.get("TailscaleIPs"))
        .and_then(Value::as_array)
        .and_then(|ips| {
            ips.iter()
                .filter_map(Value::as_str)
                .find_map(|ip| ip.parse::<Ipv4Addr>().ok())
        })
        .filter(|ip| from_tailnet(*ip))
        .ok_or(Why::NoAddr)?;
    let version = v.get("Version").and_then(Value::as_str).unwrap_or_default();
    Ok(Tail {
        addr,
        version: parse_version(version),
    })
}

/// Відповідь `status --verbose`. Захист є, лише коли в рядку саме цієї адреси
/// один зі шматків між `;` і `,` дорівнює `hybrid-pq`; будь-який інший вигляд
/// тексту означає, що його немає.
pub fn has_pq(verbose: &str, peer: Ipv4Addr) -> bool {
    let peer = peer.to_string();
    verbose
        .lines()
        .filter(|line| line.split(char::is_whitespace).next() == Some(peer.as_str()))
        .any(|line| {
            line.split([';', ','])
                .any(|part| part.trim() == "hybrid-pq")
        })
}

/// Запускає програму з порожнім середовищем і строком. `None` — не вийшло, не
/// встигла чи сказала забагато. Вивід не потрапляє ні в помилки, ні в журнал.
fn run(program: &str, args: &[&str], limit: Duration, max: usize) -> Option<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        // Без цього програма з пакета .app відкрила б вікно замість відповіді.
        .env("TAILSCALE_BE_CLI", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(home) = std::env::var_os("HOME") {
        command.env("HOME", home);
    }
    let deadline = Instant::now().checked_add(limit)?;
    let mut child = command.spawn().ok()?;
    let out = child.stdout.take();
    let (send, receive) = mpsc::channel();
    // Окремий потік: повна труба інакше зупинила б процес, доки ми чекаємо.
    let reader = thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        let read = out.and_then(|o| {
            let limit = u64::try_from(max).ok()?.checked_add(1)?;
            o.take(limit).read_to_end(&mut bytes).ok()
        });
        let _ = send.send(read.map(|_| bytes));
    });
    while reader.is_ok() && matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    let done = matches!(child.try_wait(), Ok(Some(_)));
    if !done {
        // `wait` після `kill`, інакше лишився б зомбі.
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    // Не `join`: трубу може тримати нащадок процесу, і потік читав би вічно.
    let left = deadline.saturating_duration_since(Instant::now());
    let bytes = receive
        .recv_timeout(left.max(Duration::from_millis(100)))
        .ok()??;
    if bytes.len() > max {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Справжня програма Tailscale.
pub struct Cli;

impl Cli {
    fn program() -> Option<&'static str> {
        PROGRAMS
            .into_iter()
            .find(|p| std::path::Path::new(p).is_file())
    }
}

impl Tailscale for Cli {
    fn status(&self) -> Result<Tail, Why> {
        let program = Self::program().ok_or(Why::NoApp)?;
        let json = run(program, &["status", "--json"], LIMIT, MAX_OUTPUT).ok_or(Why::Off)?;
        parse_status(&json)
    }

    fn pq(&self, peer: Ipv4Addr) -> bool {
        let Some(program) = Self::program() else {
            return false;
        };
        // Пінг змушує встановити звʼязок: без нього в `status` ознаки ще немає.
        // Чи він вдався, видно з самого `status`.
        let ip = peer.to_string();
        let _ = run(
            program,
            &["ping", "--tsmp", "-c", "1", &ip],
            LIMIT,
            MAX_OUTPUT,
        );
        run(program, &["status", "--verbose"], LIMIT, MAX_OUTPUT)
            .is_some_and(|text| has_pq(&text, peer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: &str, version: &str, ips: &str) -> String {
        format!(
            r#"{{"Version":"{version}","BackendState":"{state}","Self":{{"HostName":"mac","TailscaleIPs":{ips}}},"Peer":{{}}}}"#
        )
    }

    const IPS: &str = r#"["100.64.0.5","fd7a:115c:a1e0::5"]"#;

    #[test]
    fn a_running_tailscale_gives_its_ipv4_and_version() {
        let tail = parse_status(&status("Running", "1.106.7-t1a2b3c", IPS)).unwrap();
        assert_eq!(tail.addr, Ipv4Addr::new(100, 64, 0, 5));
        assert_eq!(tail.version, (1, 106, 7));
        assert!(!is_old(&tail));
    }

    #[test]
    fn a_version_below_the_required_one_is_old_but_still_usable() {
        for (version, old) in [
            ("1.106.4", true),
            ("1.106.5", false),
            ("1.108.0", false),
            ("1.9.9", true),
            ("?", true),
        ] {
            let tail = parse_status(&status("Running", version, IPS)).unwrap();
            assert_eq!(is_old(&tail), old, "{version}");
        }
    }

    #[test]
    fn anything_but_running_is_off() {
        assert_eq!(
            parse_status(&status("Stopped", "1.106.5", IPS)),
            Err(Why::Off)
        );
        assert_eq!(
            parse_status(&status("NeedsLogin", "1.106.5", IPS)),
            Err(Why::Off)
        );
        assert_eq!(parse_status("Tailscale is stopped."), Err(Why::Off));
        assert_eq!(parse_status("{}"), Err(Why::Off));
    }

    // Слухати чуже не можна: лише адреса з мережі Tailscale, ніколи 0.0.0.0.
    #[test]
    fn without_a_tailnet_ipv4_there_is_no_address() {
        for ips in [
            r#"["fd7a:115c:a1e0::5"]"#,
            "[]",
            "null",
            r#"["0.0.0.0"]"#,
            r#"["192.168.0.5"]"#,
            r#"["127.0.0.1"]"#,
        ] {
            assert_eq!(
                parse_status(&status("Running", "1.106.5", ips)),
                Err(Why::NoAddr),
                "{ips}"
            );
        }
    }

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

    const PEER: Ipv4Addr = Ipv4Addr::new(100, 64, 0, 1);

    fn line(ip: &str, name: &str, tail: &str) -> String {
        format!("100.64.0.9  mac  u@  macOS  -\n{ip:<15} {name:<14} u@  iOS  {tail}\n")
    }

    #[test]
    fn hybrid_pq_is_recognised_on_the_line_of_that_address() {
        for tail in [
            "active; hybrid-pq; direct 192.0.2.7:41641, tx 10 rx 20",
            "active; hybrid-pq; relay \"waw\", tx 10 rx 20",
            "idle; hybrid-pq, tx 10 rx 20",
        ] {
            assert!(has_pq(&line("100.64.0.1", "phone", tail), PEER), "{tail}");
        }
    }

    #[test]
    fn anything_else_means_no_protection() {
        for text in [
            line(
                "100.64.0.1",
                "phone",
                "active; direct 192.0.2.7:41641, tx 10 rx 20",
            ),
            line(
                "100.64.0.10",
                "phone",
                "active; hybrid-pq; direct 192.0.2.7:41641",
            ),
            line("100.64.0.1", "hybrid-pq", "active; direct 192.0.2.7:41641"),
            line("100.64.0.1", "phone", "active; no-hybrid-pq; direct"),
            format!("  {}", "100.64.0.1 phone u@ iOS active; hybrid-pq; direct"),
            String::new(),
        ] {
            assert!(!has_pq(&text, PEER), "{text:?}");
        }
    }

    // Програму заступають системні утиліти: справжній Tailscale тести не кличуть.
    #[test]
    fn the_program_gets_nothing_but_home_and_the_cli_flag() {
        let out = run("/usr/bin/env", &[], LIMIT, MAX_OUTPUT).unwrap();
        let mut names: Vec<_> = out.lines().filter_map(|l| l.split('=').next()).collect();
        names.sort_unstable();
        assert_eq!(names, ["HOME", "TAILSCALE_BE_CLI"]);
        assert!(out.contains("TAILSCALE_BE_CLI=1"));
    }

    #[test]
    fn a_program_that_hangs_is_killed_at_the_deadline() {
        let start = Instant::now();
        assert_eq!(
            run(
                "/bin/sleep",
                &["30"],
                Duration::from_millis(200),
                MAX_OUTPUT
            ),
            None
        );
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn too_much_output_or_a_missing_program_gives_nothing() {
        assert_eq!(run("/bin/echo", &["0123456789"], LIMIT, 4), None);
        assert_eq!(run("/bin/echo", &["ok"], LIMIT, 4).as_deref(), Some("ok\n"));
        assert_eq!(run("/nonexistent/tailscale", &[], LIMIT, 4), None);
    }
}
