//! Черга команд від Claude: `<тека даних>/inbox/`.
//!
//! MCP-сервер із `GROSHI_WRITE=1` не пише у `state.json`: апка тримає
//! проєкти й журнал рахунків у пам'яті вебвʼю й записує їх цілими
//! масивами, тож дописане ззовні затерлося б. Натомість він кладе сюди
//! `<id>.json`, а апка забирає файл (перейменовує на `<id>.taken`, щоб не
//! віддати двічі), передає вебвʼю подією `inbox`, і JS застосовує
//! команду тими самими функціями, що й кнопки. Відповідь — `<id>.result.json`.
//!
//! Тут лише файлова частина: імена, розміри, посилання. Зміст команди
//! перевіряє JS, бо тільки він знає проєкти й рахунки.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Команда більша за це — не кошторис, а щось чуже; читати її не варто.
const MAX_BYTES: u64 = 256 * 1024;

pub fn dir(data: &Path) -> PathBuf { data.join("inbox") }

/// Ідентифікатор іде в імʼя файлу, тож лише `[0-9a-z-]`: жодних `/`, `..`
/// чи розширень, якими можна було б дістатися поза теку.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'-')
}

fn is_link(p: &Path) -> bool { fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false) }

/// Після падіння апки посеред застосування лишаються `.taken`: повертаємо
/// їх у чергу. Повтор безпечний — JS памʼятає застосовані id (`inboxDone`).
pub fn requeue(data: &Path) {
    let Ok(rd) = fs::read_dir(dir(data)) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        if let Some(id) = name.strip_suffix(".taken") {
            if valid_id(id) && !is_link(&p) { let _ = fs::rename(&p, p.with_file_name(format!("{id}.json"))); }
        }
    }
}

/// Забирає нові команди: `[{id, cmd}]` у порядку надходження (id починається
/// з часу в мс). Битий файл не валить чергу — на нього одразу йде відмова.
pub fn take(data: &Path) -> Vec<Value> {
    let d = dir(data);
    if is_link(&d) { return vec![]; }
    let Ok(rd) = fs::read_dir(&d) else { return vec![] };
    let mut ids: Vec<String> = rd.flatten().filter_map(|e| {
        let name = e.file_name().into_string().ok()?;
        let id = name.strip_suffix(".json")?;
        if id.ends_with(".result") || !valid_id(id) { return None; }
        Some(id.to_string())
    }).collect();
    ids.sort();
    let mut out = Vec::new();
    for id in ids {
        let src = d.join(format!("{id}.json"));
        let taken = d.join(format!("{id}.taken"));
        let meta = match fs::symlink_metadata(&src) { Ok(m) => m, Err(_) => continue };
        if !meta.is_file() || meta.len() > MAX_BYTES {
            let _ = fs::remove_file(&src);
            let _ = finish(data, &id, &json!({"ok": false, "msg": "Файл команди некоректний або завеликий"}));
            continue;
        }
        if fs::rename(&src, &taken).is_err() { continue; }
        match fs::read_to_string(&taken).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
            Some(cmd) if cmd.is_object() => out.push(json!({"id": id, "cmd": cmd})),
            _ => { let _ = finish(data, &id, &json!({"ok": false, "msg": "Команда не є JSON-обʼєктом"})); }
        }
    }
    out
}

/// Відповідь для MCP і прибирання `.taken`. Пишемо через тимчасовий файл:
/// сервер опитує теку й не має прочитати половину.
pub fn finish(data: &Path, id: &str, result: &Value) -> Result<(), String> {
    if !valid_id(id) { return Err("Некоректний id команди".into()); }
    let d = dir(data);
    if is_link(&d) { return Err("Тека inbox — посилання".into()); }
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let tmp = d.join(format!("{id}.result.tmp"));
    let dst = d.join(format!("{id}.result.json"));
    if is_link(&tmp) || is_link(&dst) { return Err("Файл відповіді — посилання".into()); }
    fs::write(&tmp, serde_json::to_vec(result).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &dst).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(d.join(format!("{id}.taken")));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        // Лічильник, а не лише час: тести йдуть паралельно, а годинник macOS
        // дає однакові значення двом потокам — теки збігались і тести падали.
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!("groshi-inbox-{}-{}-{}", std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(dir(&p)).unwrap();
        p
    }

    #[test]
    fn ids_cannot_leave_the_folder() {
        assert!(valid_id("1765300000000-ab12cd34"));
        for bad in ["", "../state", "a/b", "x.json", "A1", "a b", &"1".repeat(65)] { assert!(!valid_id(bad), "{bad}"); }
    }

    #[test]
    fn take_returns_in_order_once_and_finish_answers() {
        let d = tmp();
        fs::write(dir(&d).join("2-b.json"), r#"{"op":"x"}"#).unwrap();
        fs::write(dir(&d).join("1-a.json"), r#"{"op":"y"}"#).unwrap();
        fs::write(dir(&d).join("3-c.tmp"), "{").unwrap();                // ще пишеться
        fs::write(dir(&d).join("0-z.result.json"), "{}").unwrap();       // чужа відповідь
        let got = take(&d);
        assert_eq!(got.iter().map(|v| v["id"].as_str().unwrap()).collect::<Vec<_>>(), ["1-a", "2-b"]);
        assert!(take(&d).is_empty(), "забрані не віддаються вдруге");
        finish(&d, "1-a", &json!({"ok": true})).unwrap();
        assert!(dir(&d).join("1-a.result.json").is_file());
        assert!(!dir(&d).join("1-a.taken").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn broken_or_huge_commands_are_rejected_not_stuck() {
        let d = tmp();
        fs::write(dir(&d).join("1-a.json"), "не json").unwrap();
        fs::write(dir(&d).join("2-b.json"), vec![b' '; (MAX_BYTES + 1) as usize]).unwrap();
        assert!(take(&d).is_empty());
        for id in ["1-a", "2-b"] {
            let r: Value = serde_json::from_slice(&fs::read(dir(&d).join(format!("{id}.result.json"))).unwrap()).unwrap();
            assert_eq!(r["ok"], false);
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn requeue_returns_unfinished_after_crash() {
        let d = tmp();
        fs::write(dir(&d).join("1-a.taken"), r#"{"op":"x"}"#).unwrap();
        requeue(&d);
        assert_eq!(take(&d).len(), 1);
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        let d = tmp();
        let outside = d.join("secret.json");
        fs::write(&outside, r#"{"op":"x"}"#).unwrap();
        std::os::unix::fs::symlink(&outside, dir(&d).join("1-a.json")).unwrap();
        assert!(take(&d).is_empty());
        assert!(outside.is_file(), "файл за посиланням не чіпаємо");
        let _ = fs::remove_dir_all(&d);
    }
}
