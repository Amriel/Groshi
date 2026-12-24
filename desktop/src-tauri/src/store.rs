//! Дані на диску.
//!
//! Усе лежить простими JSON-файлами в теці застосунку — щоб їх можна було
//! відкрити блокнотом, покласти в бекап чи в хмару без жодного експорту.
//! Бази даних тут не треба: обсяг — тисячі записів, а не мільйони.
//!
//!   %APPDATA%\Groshi\
//!     mono_raw.json   сирі відповіді банку, як прийшли. Ніколи не
//!                     переписуються «розумнішою» версією: якщо завтра
//!                     зміниться категоризація, історію перебирати не треба.
//!     state.json      налаштування інтерфейсу, підписки, примітки, кошториси
//!     legacy.json     одноразовий імпорт старого знімка з Notion
//!     state-before-phone-РРРР-ММ-ДД.json
//!                     копія state.json перед першою зміною з телефона за день

use serde_json::{json, Map, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Що може міняти телефон. Мої реквізити, код апки й решта стану з нього не
/// міняються, навіть якщо помилиться вебвʼю.
const PHONE_KEYS: [&str; 18] = [
    "projects", "invcLog", "clientsDB", "invSeq", "phoneDone", "bizCur", "projFold", "subsOn",
    "subsOff", "subsMan", "txCats", "rules", "txNotes", "txTags", "txDebts", "debtsMan",
    "refunds", "manualTx",
];
const PHONE_COPY: &str = "state-before-phone-";
const PHONE_COPIES: usize = 7;

pub struct Store {
    pub dir: PathBuf,
    lock: Mutex<()>,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&dir);
        Store { dir, lock: Mutex::new(()) }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Копії файлів даних, відкладені через пошкодження, — з теки, а не з
    /// памʼяті: після перезапуску стан порожній, і без цього переліку апка
    /// вважала б себе новою та замінила б добрий бекап порожнім.
    pub fn broken_files(&self) -> Vec<String> {
        let ours = |n: &str| crate::safety::DATA_FILES.iter().any(|f| {
            let stem = f.strip_suffix(".json").unwrap_or(f);
            n.strip_prefix(stem).is_some_and(|r| r.starts_with(".broken-") && r.ends_with(".json"))
        });
        let mut names: Vec<String> = fs::read_dir(&self.dir)
            .map(|d| d.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| ours(n)).collect())
            .unwrap_or_default();
        names.sort();
        names
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Прочитати файл, розрізняючи «немає», «не читається» і «не розбирається».
    /// Раніше всі три давали Null, і наступний запис затирав пошкоджений
    /// файл майже порожнім — разом із підписками, примітками й кошторисами.
    /// Тепер пошкоджений відкладається поруч, а Err означає «писати не можна».
    /// Викликати лише під `self.lock`.
    fn load(&self, name: &str) -> Result<Value, String> {
        let bytes = match fs::read(self.path(name)) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Value::Null),
            Err(e) => return Err(format!("Не вдалося прочитати {name}, тому нічого не записано: {e}")),
        };
        match serde_json::from_slice(&bytes) {
            Ok(v) => Ok(v),
            Err(_) => {
                self.set_aside(name)?;
                Ok(Value::Null)
            }
        }
    }

    fn set_aside(&self, name: &str) -> Result<(), String> {
        let stem = name.strip_suffix(".json").unwrap_or(name);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        for n in 0..1000 {
            let aside = if n == 0 {
                format!("{stem}.broken-{stamp}.json")
            } else {
                format!("{stem}.broken-{stamp}-{n}.json")
            };
            // rename мовчки затирає наявний файл, тож зайняте ім'я пропускаємо
            if fs::symlink_metadata(self.path(&aside)).is_ok() {
                continue;
            }
            fs::rename(self.path(name), self.path(&aside))
                .map_err(|e| format!("Файл {name} пошкоджений, і відкласти його не вдалося: {e}"))?;
            return Ok(());
        }
        Err(format!("Файл {name} пошкоджений, а вільного імені для копії немає"))
    }

    pub fn read(&self, name: &str) -> Value {
        let _g = self.guard();
        self.load(name).unwrap_or(Value::Null)
    }

    /// Запис через тимчасовий файл і перейменування. Якщо світло згасне
    /// посеред запису, старий файл лишиться цілим, а не обрізаним.
    pub fn write(&self, name: &str, v: &Value) -> Result<(), String> {
        let _g = self.guard();
        self.load(name)?;
        write_json(&self.path(name), v)
    }

    pub fn state(&self) -> Value {
        let v = self.read("state.json");
        if v.is_object() { v } else { json!({}) }
    }

    /// Стан для перевірки коду апки: «файла немає» (`Null`) не те саме, що «не
    /// читається», інакше збій читання знімав би код. Нічого не відкладає.
    pub fn state_strict(&self) -> Result<Value, String> {
        let _g = self.guard();
        match fs::read(self.path("state.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| format!("state.json не розбирається: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
            Err(e) => Err(format!("Не вдалося прочитати state.json: {e}")),
        }
    }

    pub fn state_set(&self, key: &str, val: Value) -> Result<(), String> {
        let _g = self.guard();
        let mut cur = self.load("state.json")?;
        if !cur.is_object() {
            cur = Value::Object(Map::new());
        }
        if let Some(o) = cur.as_object_mut() {
            o.insert(key.to_string(), val);
        }
        write_json(&self.path("state.json"), &cur)
    }

    /// Зміна з телефона: усі ключі одним записом, із копією стану перед першою
    /// за день. Читає суворо: замість зниклого чи пошкодженого файла не має
    /// зʼявитися новий майже порожній. Помилки без вмісту.
    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
    pub fn state_apply(&self, day: &str, set: Map<String, Value>) -> Result<(), String> {
        if set.is_empty() {
            return Ok(());
        }
        if !set.keys().all(|k| PHONE_KEYS.contains(&k.as_str())) {
            return Err("Телефон не може міняти ці дані, тому нічого не записано".into());
        }
        // День іде в імʼя файла.
        if crate::nbu::compact_date(day).is_none() {
            return Err("Некоректна дата зміни, тому нічого не записано".into());
        }
        let _g = self.guard();
        let unread = || "Не вдалося прочитати state.json, тому нічого не записано".to_string();
        let bytes = fs::read(self.path("state.json")).map_err(|_| unread())?;
        let Ok(Value::Object(mut state)) = serde_json::from_slice(&bytes) else {
            return Err(unread());
        };
        self.copy_day(day, &bytes)?;
        state.extend(set);
        write_json(&self.path("state.json"), &Value::Object(state))
            .map_err(|_| "Не вдалося записати state.json".to_string())?;
        // Телефон після «збережено» забуває номер команди, тож і саме перейменування має
        // пережити зникнення живлення. Помилка тут не означає «не записано».
        let _ = fs::File::open(self.path("")).and_then(|d| d.sync_all());
        Ok(())
    }

    fn copy_day(&self, day: &str, bytes: &[u8]) -> Result<(), String> {
        let failed = || "Не вдалося зберегти копію даних, тому нічого не записано".to_string();
        let name = format!("{PHONE_COPY}{day}.json");
        let path = self.path(&name);
        match fs::symlink_metadata(&path) {
            Ok(m) if m.is_file() => return Ok(()),
            // Посилання чи тека на місці копії: копії насправді немає.
            Ok(_) => return Err(failed()),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(failed()),
            Err(_) => {}
        }
        let mut tmp = tempfile::Builder::new()
            .prefix(PHONE_COPY)
            .suffix(".tmp")
            .tempfile_in(&self.dir)
            .map_err(|_| failed())?;
        tmp.write_all(bytes).map_err(|_| failed())?;
        tmp.as_file().sync_all().map_err(|_| failed())?;
        tmp.persist(&path).map_err(|_| failed())?;
        self.prune_copies(&name);
        Ok(())
    }

    /// Лишає сім копій. Щойно зроблену не чіпає, навіть коли годинник перевели
    /// назад і за іменем вона найстаріша. Збій прибирання запису не скасовує.
    fn prune_copies(&self, today: &str) {
        let ours = |n: &str| {
            n.strip_prefix(PHONE_COPY)
                .and_then(|r| r.strip_suffix(".json"))
                .is_some_and(|day| crate::nbu::compact_date(day).is_some())
        };
        let Ok(dir) = fs::read_dir(&self.dir) else { return };
        let mut older: Vec<String> = dir
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n != today && ours(n))
            .collect();
        older.sort_by(|a, b| b.cmp(a));
        for name in older.iter().skip(PHONE_COPIES - 1) {
            let _ = fs::remove_file(self.path(name));
        }
    }

    pub fn state_del(&self, key: &str) -> Result<(), String> {
        let _g = self.guard();
        let mut cur = self.load("state.json")?;
        if let Some(o) = cur.as_object_mut() {
            o.remove(key);
            return write_json(&self.path("state.json"), &cur);
        }
        Ok(())
    }

    /// Замінити стан цілком — потрібно для імпорту з браузерної версії.
    pub fn state_replace(&self, v: Value) -> Result<(), String> {
        let _g = self.guard();
        self.load("state.json")?;
        write_json(&self.path("state.json"), &v)
    }
}

fn write_json(p: &Path, v: &Value) -> Result<(), String> {
    let tmp = p.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let s = serde_json::to_vec(v).map_err(|e| e.to_string())?;
        f.write_all(&s).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, p).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::new(d.path().to_path_buf());
        (d, s)
    }

    #[test]
    fn write_then_read_roundtrip() {
        let (_d, s) = store();
        let v = json!({"a": 1, "b": [1, 2, "x"], "ж": "їжак"});
        s.write("x.json", &v).unwrap();
        assert_eq!(s.read("x.json"), v);
    }

    #[test]
    fn missing_file_reads_null() {
        let (_d, s) = store();
        assert_eq!(s.read("nope.json"), Value::Null);
    }

    #[test]
    fn corrupt_json_reads_null_not_panic() {
        // Обрізаний/зіпсований файл не має валити апку при старті.
        let (_d, s) = store();
        fs::write(s.path("bad.json"), b"{\"a\": [1, 2").unwrap();
        assert_eq!(s.read("bad.json"), Value::Null);
    }

    fn broken_copy(d: &Path, stem: &str) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(d).unwrap().filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with(&format!("{stem}.broken-")) && n.ends_with(".json"))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn a1_truncated_state_is_set_aside_not_overwritten() {
        let (d, s) = store();
        let cut = br#"{"subs":{"x":1},"note":"y""#; // без останньої дужки
        fs::write(s.path("state.json"), cut).unwrap();
        s.state_set("new", json!(1)).unwrap();
        let aside = broken_copy(d.path(), "state");
        assert_eq!(aside.len(), 1, "пошкоджений state.json затерто");
        assert_eq!(fs::read(s.path(&aside[0])).unwrap(), cut);
        assert_eq!(s.state(), json!({"new": 1}));
        assert_eq!(s.broken_files(), aside);
    }

    #[test]
    fn a1_broken_files_survive_restart() {
        // Перелік пам'ятав копії лише в тому запуску, де їх відклав: після
        // перезапуску автобекап порожнього стану замінив би добру копію.
        let (d, s) = store();
        fs::write(s.path("state.json"), b"{1").unwrap();
        s.state();
        let aside = s.broken_files();
        assert_eq!(aside.len(), 1);
        fs::write(s.path("notes.broken-1.json"), b"{}").unwrap(); // не наш файл даних
        fs::write(s.path("state.broken-1.json.bak"), b"{}").unwrap();
        assert_eq!(Store::new(d.path().to_path_buf()).broken_files(), aside);
    }

    #[test]
    fn a1_second_damage_does_not_replace_first_copy() {
        let (d, s) = store();
        fs::write(s.path("x.json"), b"{1").unwrap();
        assert_eq!(s.read("x.json"), Value::Null);
        fs::write(s.path("x.json"), b"{2").unwrap();
        s.write("x.json", &json!({})).unwrap();
        let aside = broken_copy(d.path(), "x");
        assert_eq!(aside.len(), 2, "копії: {aside:?}");
        let mut bytes: Vec<Vec<u8>> = aside.iter().map(|n| fs::read(s.path(n)).unwrap()).collect();
        bytes.sort();
        assert_eq!(bytes, vec![b"{1".to_vec(), b"{2".to_vec()]);
    }

    #[cfg(unix)]
    #[test]
    fn a1_unreadable_file_refuses_every_write() {
        use std::os::unix::fs::PermissionsExt;
        let (_d, s) = store();
        fs::write(s.path("state.json"), br#"{"a":1}"#).unwrap();
        fs::set_permissions(s.path("state.json"), fs::Permissions::from_mode(0o000)).unwrap();
        let results = [
            s.state_set("b", json!(2)),
            s.state_del("a"),
            s.write("state.json", &json!({})),
            s.state_replace(json!({})),
        ];
        fs::set_permissions(s.path("state.json"), fs::Permissions::from_mode(0o600)).ok();
        assert!(results.iter().all(|r| r.is_err()), "{results:?}");
        assert_eq!(fs::read(s.path("state.json")).unwrap(), br#"{"a":1}"#);
    }

    #[test]
    fn a1_set_aside_file_does_not_break_dir_check_backup_or_move() {
        // Відкладена копія — сторонній для переліку файл: перевірка теки,
        // бекап і перенесення мають працювати поруч із нею, як без неї.
        let (d, s) = store();
        fs::write(s.path("state.json"), b"{").unwrap();
        s.state_set("a", json!(1)).unwrap();
        let aside = broken_copy(d.path(), "state");
        let source = fs::canonicalize(d.path()).unwrap();
        crate::safety::check_data_dir(&source).unwrap();

        let other = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(other.path()).unwrap();
        let (backup, files, _) = crate::safety::write_backup(&source, &root, "backup-2026-12-22").unwrap();
        assert_eq!(files, 1);
        assert!(crate::safety::owned_backup(&root, &backup));

        let target = root.join("moved");
        fs::create_dir(&target).unwrap();
        crate::safety::copy_migration(&source, &target, "move").unwrap();
        crate::safety::remove_migrated_sources(&source, &target).unwrap();
        assert!(target.join("state.json").is_file());
        assert!(source.join(&aside[0]).is_file(), "відкладена копія має лишитись на місці");
    }

    #[test]
    fn state_set_on_empty_store_creates_object() {
        let (_d, s) = store();
        s.state_set("k", json!(5)).unwrap();
        assert_eq!(s.state(), json!({"k": 5}));
    }

    #[test]
    fn state_set_keeps_other_keys() {
        // Симптом, який ловимо: запис одного налаштування стирає решту стану.
        let (_d, s) = store();
        s.state_set("a", json!(1)).unwrap();
        s.state_set("b", json!(2)).unwrap();
        assert_eq!(s.state(), json!({"a": 1, "b": 2}));
    }

    #[test]
    fn state_set_over_non_object_resets_to_object() {
        // Якщо state.json містить не об'єкт (масив/сміття), set не падає, а починає з чистого.
        let (_d, s) = store();
        s.write("state.json", &json!([1, 2])).unwrap();
        s.state_set("a", json!(1)).unwrap();
        assert_eq!(s.state(), json!({"a": 1}));
    }

    #[test]
    fn state_returns_empty_object_when_missing() {
        let (_d, s) = store();
        assert_eq!(s.state(), json!({}));
    }

    #[test]
    fn state_del_removes_only_that_key() {
        let (_d, s) = store();
        s.state_set("a", json!(1)).unwrap();
        s.state_set("b", json!(2)).unwrap();
        s.state_del("a").unwrap();
        assert_eq!(s.state(), json!({"b": 2}));
    }

    #[test]
    fn state_del_without_file_is_ok_and_creates_nothing() {
        let (_d, s) = store();
        s.state_del("a").unwrap();
        assert!(!s.path("state.json").exists());
    }

    #[test]
    fn strict_state_tells_a_missing_file_from_a_damaged_one() {
        let (_d, s) = store();
        assert_eq!(s.state_strict(), Ok(Value::Null));
        s.state_set("a", json!(1)).unwrap();
        assert_eq!(s.state_strict(), Ok(json!({"a": 1})));
        fs::write(s.path("state.json"), b"{1").unwrap();
        assert!(s.state_strict().is_err());
        // Перевірка коду лише дивиться: відкладати чи міняти файл — не її справа.
        assert_eq!(fs::read(s.path("state.json")).unwrap(), b"{1");
        assert!(s.broken_files().is_empty());
    }

    #[test]
    fn strict_state_reports_an_unreadable_file() {
        let (_d, s) = store();
        // Тека замість файла не читається на будь-якій системі.
        fs::create_dir(s.path("state.json")).unwrap();
        assert!(s.state_strict().is_err());
    }

    #[test]
    fn state_replace_overwrites_wholesale() {
        let (_d, s) = store();
        s.state_set("old", json!(1)).unwrap();
        s.state_replace(json!({"new": 2})).unwrap();
        assert_eq!(s.state(), json!({"new": 2}));
    }

    const DAY: &str = "2026-12-23";

    fn set(pairs: &[(&str, Value)]) -> Map<String, Value> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(d).unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    fn copy_name(day: &str) -> String {
        format!("state-before-phone-{day}.json")
    }

    #[test]
    fn state_apply_changes_all_keys_at_once_and_keeps_the_rest() {
        let (_d, s) = store();
        s.write("state.json", &json!({"pinHash": "h", "projects": [1]})).unwrap();
        let before = fs::read(s.path("state.json")).unwrap();
        s.state_apply(DAY, set(&[("projects", json!([2])), ("invSeq", json!(5))])).unwrap();
        assert_eq!(s.state(), json!({"pinHash": "h", "projects": [2], "invSeq": 5}));
        assert_eq!(fs::read(s.path(&copy_name(DAY))).unwrap(), before);
        for key in ["invcLog", "clientsDB", "phoneDone", "bizCur", "projFold", "subsOn", "subsOff", "subsMan",
            "txCats", "rules", "txNotes", "txTags", "txDebts", "debtsMan", "refunds", "manualTx"] {
            s.state_apply(DAY, set(&[(key, json!(1))])).unwrap();
        }
    }

    // Один запис, а не по ключу: невдалий не лишає половини.
    #[test]
    fn state_apply_writes_once() {
        let (d, s) = store();
        s.write("state.json", &json!({})).unwrap();
        let before = fs::read(s.path("state.json")).unwrap();
        fs::create_dir(s.path("state.tmp")).unwrap();
        assert!(s.state_apply(DAY, set(&[("projects", json!(1)), ("invSeq", json!(2))])).is_err());
        assert_eq!(fs::read(s.path("state.json")).unwrap(), before);
        fs::remove_dir(d.path().join("state.tmp")).unwrap();
        s.state_apply(DAY, set(&[("projects", json!(1)), ("invSeq", json!(2))])).unwrap();
        assert_eq!(s.state(), json!({"projects": 1, "invSeq": 2}));
        assert_eq!(names(d.path()), [copy_name(DAY), "state.json".into()]);
    }

    #[test]
    fn state_apply_with_nothing_to_change_touches_nothing() {
        let (d, s) = store();
        s.state_apply("не дата", Map::new()).unwrap();
        assert!(names(d.path()).is_empty());
    }

    #[test]
    fn state_apply_refuses_foreign_keys_and_dates() {
        let (d, s) = store();
        s.write("state.json", &json!({"pinHash": "h"})).unwrap();
        for key in ["pinHash", "pinSalt", "my", "backupDir", "Projects", "subsLead"] {
            let why = s.state_apply(DAY, set(&[("projects", json!("Назва")), (key, json!("x"))])).unwrap_err();
            assert!(!why.contains("Назва"), "{why}");
        }
        for day in ["", "2026-12-32", "2026-02-29", "2026-1-01", "../../../etc", "2026-12-23/..", "٢٠٢٦-١٢-٢٣"] {
            assert!(s.state_apply(day, set(&[("projects", json!(1))])).is_err(), "{day}");
        }
        assert_eq!(s.state(), json!({"pinHash": "h"}));
        assert_eq!(names(d.path()), ["state.json"]);
    }

    #[test]
    fn state_apply_needs_a_readable_state_and_sets_nothing_aside() {
        let (d, s) = store();
        let change = || set(&[("projects", json!(1))]);
        assert!(s.state_apply(DAY, change()).is_err());
        assert!(names(d.path()).is_empty(), "замість зниклого файла нового немає");
        for bad in ["{\"subs\":{\"Назва\"", "[1]", "null", ""] {
            fs::write(s.path("state.json"), bad).unwrap();
            let why = s.state_apply(DAY, change()).unwrap_err();
            assert!(!why.contains("Назва"), "{why}");
            assert_eq!(fs::read_to_string(s.path("state.json")).unwrap(), bad);
            assert_eq!(names(d.path()), ["state.json"]);
        }
    }

    #[test]
    fn the_day_copy_is_made_once() {
        let (_d, s) = store();
        s.write("state.json", &json!({"a": 0})).unwrap();
        s.state_apply(DAY, set(&[("invSeq", json!(1))])).unwrap();
        s.state_apply(DAY, set(&[("invSeq", json!(2))])).unwrap();
        assert_eq!(s.read(&copy_name(DAY)), json!({"a": 0}));
    }

    #[test]
    fn an_eighth_copy_removes_the_oldest_and_nothing_else() {
        let (d, s) = store();
        s.write("state.json", &json!({})).unwrap();
        let strangers = [
            "state-before-phone-2000-01-01.json.bak", "state-before-phone-old.json",
            "state-before-phone-2000-13-01.json", "state.broken-1.json", "notes.json",
        ];
        for name in strangers {
            fs::write(s.path(name), b"x").unwrap();
        }
        fs::create_dir(s.path(&copy_name("2000-01-02"))).unwrap();
        let days: Vec<String> = (1..=8).map(|d| format!("2026-12-{d:02}")).collect();
        for day in &days {
            s.state_apply(day, set(&[("invSeq", json!(1))])).unwrap();
        }
        let mut want: Vec<String> = days[1..].iter().map(|d| copy_name(d)).collect();
        want.extend(strangers.iter().map(|n| n.to_string()));
        want.extend([copy_name("2000-01-02"), "state.json".into()]);
        want.sort();
        assert_eq!(names(d.path()), want);

        // Годинник перевели назад: щойно зроблена копія не зникає.
        s.state_apply("2026-11-01", set(&[("invSeq", json!(2))])).unwrap();
        assert!(s.path(&copy_name("2026-11-01")).is_file());
        assert!(!s.path(&copy_name(&days[1])).exists());
    }

    #[test]
    fn without_a_copy_there_is_no_write() {
        let (_d, s) = store();
        s.write("state.json", &json!({})).unwrap();
        fs::create_dir(s.path(&copy_name(DAY))).unwrap();
        assert!(s.state_apply(DAY, set(&[("invSeq", json!(1))])).is_err());
        assert_eq!(s.state(), json!({}));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_place_of_the_copy_is_refused() {
        let (_d, s) = store();
        s.write("state.json", &json!({})).unwrap();
        let other = tempfile::tempdir().unwrap();
        let target = other.path().join("x");
        for exists in [false, true] {
            if exists {
                fs::write(&target, b"keep").unwrap();
            }
            let _ = fs::remove_file(s.path(&copy_name(DAY)));
            std::os::unix::fs::symlink(&target, s.path(&copy_name(DAY))).unwrap();
            assert!(s.state_apply(DAY, set(&[("invSeq", json!(1))])).is_err());
            assert_eq!(s.state(), json!({}));
        }
        assert_eq!(fs::read(&target).unwrap(), b"keep");
    }

    #[test]
    fn write_leaves_no_tmp_file() {
        let (d, s) = store();
        s.write("x.json", &json!({"a": 1})).unwrap();
        let tmps: Vec<_> = fs::read_dir(d.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().map(|x| x == "tmp").unwrap_or(false))
            .collect();
        assert!(tmps.is_empty(), "лишився тимчасовий файл: {tmps:?}");
    }

    #[test]
    fn stale_tmp_does_not_affect_read_and_is_overwritten_by_next_write() {
        // Імітація обриву живлення посеред запису: tmp зі сміттям поруч із
        // цілим файлом. Читання має віддати старий вміст, наступний запис — перетерти tmp.
        let (_d, s) = store();
        let old = json!({"v": "old"});
        s.write("x.json", &old).unwrap();
        let tmp = s.path("x.tmp");
        fs::write(&tmp, b"{\"v\": \"half-wri").unwrap();

        assert_eq!(s.read("x.json"), old);

        let new = json!({"v": "new"});
        s.write("x.json", &new).unwrap();
        assert_eq!(s.read("x.json"), new);
        assert!(!tmp.exists());
    }
}
