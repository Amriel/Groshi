//! Доступ з iPhone: стан телефона в Keychain, останній знімок у памʼяті,
//! слухач у Tailscale й команди екрана «Телефон».

// Десктоп збирається з panic = "abort": паніка тут убила б усю апку. У тестах
// паніка і є способом провалити перевірку, тому там дозволено.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

mod ask;
mod change;
pub mod keys;
pub mod serve;
pub mod snap;
pub mod tail;

use std::sync::Arc;

use phone_core::{Change, Question};
use serde::Serialize;
use serde_json::{json, Map, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

use self::ask::Said;
use self::keys::{Keychain, Keys};
use self::serve::{Config, Phone, Qr, Shell, Status};
use self::tail::Cli;
use crate::profile::Profile;
use crate::store::Store;

struct AppShell {
    handle: AppHandle,
    store: Arc<Store>,
}

/// Подія `phone-change`.
#[derive(Clone, Serialize)]
struct Command<'a> {
    n: u64,
    id: &'a str,
    change: &'a Change,
}

/// Подія `phone-ask`.
#[derive(Clone, Serialize)]
struct Ask<'a> {
    n: u64,
    id: &'a str,
    chat: Option<&'a str>,
    text: &'a str,
    /// Чи є такі на Mac, вирішує вебвʼю: списки моделей у неї.
    model: Option<&'a str>,
    effort: Option<&'a str>,
}

impl Shell for AppShell {
    fn changed(&self) {
        let _ = self.handle.emit("phone", ());
    }
    fn pull(&self, n: u64) {
        let _ = self.handle.emit("phone-pull", json!({ "n": n }));
    }
    fn alarm(&self) {
        let _ = self
            .handle
            .notification()
            .builder()
            .title("Гроші")
            .body("Кілька невдалих спроб отримати доступ з iPhone")
            .show();
    }
    fn state(&self) -> Result<Value, String> {
        self.store.state_strict()
    }
    // Лише головному вікну: у команді назви й суми.
    fn change(&self, n: u64, order: &str, change: &Change) {
        let command = Command {
            n,
            id: order,
            change,
        };
        let _ = self.handle.emit_to("main", "phone-change", command);
    }
    // Так само: у питанні бувають назви й суми.
    fn ask(&self, n: u64, id: &str, question: &Question) {
        let ask = Ask {
            n,
            id,
            chat: question.chat.as_deref(),
            text: &question.text,
            model: question.model.as_deref(),
            effort: question.effort.as_deref(),
        };
        let _ = self.handle.emit_to("main", "phone-ask", ask);
    }
    fn ask_stop(&self, id: Option<&str>) {
        let _ = self
            .handle
            .emit_to("main", "phone-ask-stop", json!({ "id": id }));
    }
    fn apply(&self, day: &str, set: Map<String, Value>) -> Result<(), String> {
        self.store.state_apply(day, set)
    }
}

/// Викликати з `setup`. Keychain читається вже в окремому потоці.
pub fn start(handle: &AppHandle, store: Arc<Store>, profile: &Profile) {
    let shell = AppShell {
        handle: handle.clone(),
        store,
    };
    let phone = Phone::new(
        Config::new(profile.port, profile.real),
        Box::new(Cli),
        Keys::open(Box::new(Keychain)),
        Box::new(shell),
    );
    handle.manage(phone.clone());
    // Без потоку доступу не буде, але апка має відкритися; у стані це видно як
    // «не слухає».
    let _ = phone.run();
}

/// Викликати, коли головне вікно починає завантажувати сторінку.
pub fn window_loaded(handle: &AppHandle) {
    if let Some(phone) = handle.try_state::<Arc<Phone>>() {
        phone.window_loaded();
    }
}

pub fn stop(handle: &AppHandle) {
    if let Some(phone) = handle.try_state::<Arc<Phone>>() {
        phone.stop();
    }
}

// Синхронна команда Tauri виконується на головному потоці, а тут Keychain із
// запитом macOS, запуск Tailscale і пауза після хибного коду.
async fn off_main<T: Send + 'static>(
    phone: State<'_, Arc<Phone>>,
    f: impl FnOnce(&Phone) -> T + Send + 'static,
) -> Result<T, String> {
    let phone = Arc::clone(&phone);
    tauri::async_runtime::spawn_blocking(move || f(&phone))
        .await
        .map_err(|_| "Не вдалося виконати дію".to_string())
}

#[tauri::command]
pub async fn phone_status(phone: State<'_, Arc<Phone>>) -> Result<Status, String> {
    off_main(phone, Phone::status).await
}

#[tauri::command]
pub async fn phone_on(
    phone: State<'_, Arc<Phone>>,
    on: bool,
    pin: Option<String>,
) -> Result<(), String> {
    let pin = pin.map(zeroize::Zeroizing::new);
    off_main(phone, move |p| {
        if on {
            p.turn_on(pin.as_deref().map(String::as_str))
        } else {
            p.turn_off()
        }
    })
    .await?
}

#[tauri::command]
pub async fn phone_retry(phone: State<'_, Arc<Phone>>) -> Result<(), String> {
    off_main(phone, Phone::retry).await?
}

#[tauri::command]
pub async fn phone_invite(phone: State<'_, Arc<Phone>>, pin: Option<String>) -> Result<Qr, String> {
    let pin = pin.map(zeroize::Zeroizing::new);
    off_main(phone, move |p| p.invite(pin.as_deref().map(String::as_str))).await?
}

#[tauri::command]
pub async fn phone_invite_cancel(phone: State<'_, Arc<Phone>>) -> Result<(), String> {
    off_main(phone, Phone::invite_cancel).await
}

#[tauri::command]
pub async fn phone_code(phone: State<'_, Arc<Phone>>, code: String) -> Result<(), String> {
    let code = zeroize::Zeroizing::new(code);
    off_main(phone, move |p| p.code(&code)).await?
}

#[tauri::command]
pub async fn phone_revoke(phone: State<'_, Arc<Phone>>) -> Result<(), String> {
    off_main(phone, Phone::revoke).await?
}

#[tauri::command]
pub async fn phone_answer(
    phone: State<'_, Arc<Phone>>,
    n: u64,
    json: Option<String>,
    why: Option<String>,
) -> Result<(), String> {
    off_main(phone, move |p| p.answer(n, json.as_deref(), why.as_deref())).await
}

#[tauri::command]
pub async fn phone_change_on(
    phone: State<'_, Arc<Phone>>,
    on: bool,
    pin: Option<String>,
) -> Result<(), String> {
    let pin = pin.map(zeroize::Zeroizing::new);
    off_main(phone, move |p| {
        p.set_change(on, pin.as_deref().map(String::as_str))
    })
    .await?
}

#[tauri::command]
pub async fn phone_ask_on(
    phone: State<'_, Arc<Phone>>,
    on: bool,
    pin: Option<String>,
) -> Result<(), String> {
    let pin = pin.map(zeroize::Zeroizing::new);
    off_main(phone, move |p| {
        p.set_ask(on, pin.as_deref().map(String::as_str))
    })
    .await?
}

// Синхронна, на відміну від решти: стани йдуть один за одним, і окремі потоки
// могли б переставити їх місцями. Робота тут — лише покласти текст у памʼять.
#[tauri::command]
pub fn phone_ask_state(
    phone: State<'_, Arc<Phone>>,
    n: u64,
    chat: Option<String>,
    text: String,
    looks: Option<String>,
    end: Option<String>,
    why: Option<String>,
) -> Result<(), String> {
    let said = Said {
        chat,
        text: zeroize::Zeroizing::new(text),
        looks,
        end: end.map(|kind| ask::end(&kind, why)),
    };
    phone.ask_said(n, said)
}

#[tauri::command]
pub async fn phone_change_apply(
    phone: State<'_, Arc<Phone>>,
    n: u64,
    day: String,
    set: Map<String, Value>,
    receipt: Value,
    doc: Option<String>,
) -> Result<(), String> {
    // У документі мої реквізити.
    let doc = doc.map(|d| zeroize::Zeroizing::new(d.into_bytes()));
    off_main(phone, move |p| p.change_apply(n, &day, set, receipt, doc)).await?
}

#[tauri::command]
pub async fn phone_change_refuse(
    phone: State<'_, Arc<Phone>>,
    n: u64,
    code: String,
    why: Option<String>,
) -> Result<(), String> {
    off_main(phone, move |p| p.change_refuse(n, &code, why.as_deref())).await?
}
