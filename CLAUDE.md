# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

«Гроші» — особистий фінансовий застосунок (Monobank, IBKR, Binance, підписки,
ФОП, кошториси й рахунки клієнтам). Мова інтерфейсу, коментарів, документації
й відповідей — **українська**.

## Команди

```bash
# Збірка (обидві після БУДЬ-ЯКОЇ зміни шаблону; проби працюють лише зі зібраними файлами)
python app/build_app.py              # → app/Groshi_app.html (браузер, дані вшиті)
python desktop/build_desktop.py      # → desktop/dist/index.html + desktop/dist/app.js

# Проби (Playwright, Chromium)
npm ci && npx playwright install chromium
npm test                             # повний набір, як у CI; phone_snap потребує cargo
node tests/allcheck.mjs              # одна проба; більшість ганяє обидві збірки
CHROMIUM=/path/to/chromium node tests/modal.mjs   # свій Chromium

# Python-тести захисту приватності та збирання
python -m unittest discover -s tests -p 'test_*.py' -v
python scripts/privacy_check.py --staged          # те саме робить pre-commit hook

# Нативна частина (тести — Windows і macOS; phone/ лише на macOS)
cd desktop/src-tauri && cargo test --release --locked
cd desktop && npm ci && npm run build             # інсталятор NSIS
cd desktop && npm run dev                         # tauri dev

# MCP-сервер: самоперевірка читання даних
node mcp/selftest.js

# Бібліотека для телефона (без Tauri, окремий Cargo.lock)
cargo test --locked --manifest-path phone-core/Cargo.toml

# iPhone (macOS, Xcode 27)
cargo test --locked --features demo --manifest-path mobile/ffi/Cargo.toml
mobile/build.sh test                              # Swift Testing у симуляторі
mobile/build.sh device Release                    # збірка для телефона й пошук у ній зайвого
mobile/shots.sh home ops                          # знімки екранів зі штучними даними
```

Мінімум перед видачею: `allcheck.mjs`, `modal.mjs`, `pjjump.mjs` плюс проба
зміненої поведінки. Тимчасові результати — у `.test-artifacts/`.
Хук `.githooks/pre-commit` має бути підключений: `git config core.hooksPath .githooks`.
Він же зупиняє коміт, якщо індекс відстав від HEAD (`scripts/stale_index_check.py`):
лікується `git reset` без шляхів, а не обходом.

## Архітектура

**Один шаблон — дві збірки.** Весь інтерфейс і логіка (~10 тис. рядків HTML/CSS/JS)
живуть в `app/app.template.html`. Підстановки `__DATA__`, `__MCCNAME__`,
`__META__` заповнюються складачами:

- `app/build_app.py` вшиває дані (`dataset.private.json`, якщо є, інакше
  порожній публічний `dataset.json`) в один автономний HTML. Стан — у
  `localStorage`. `--data/--out` збирають окремий HTML зі штучними даними
  для проб і знімків (`npm test` робить це сам у `pretest`).
- `desktop/build_desktop.py` робить кілька точкових підмін: `TX` береться з
  `window.__BOOT__`, `store` пише в `state.json` через Tauri (читання синхронне,
  запис із затримкою), додається екран Monobank. Скрипт виноситься в окремий
  `app.js`, бо CSP не допускає inline-скриптів.

**Дизайн-система** (§4б `docs/РОЗРОБКА.md`): один набір токенів у `:root`
шаблону, плоскі поверхні без скла й `backdrop-filter`, шрифт лише Onest,
колір категорії лише в `.dot`/`.badge-ico`/`.tag`, екрани — з класів блоку
«КОМПОНЕНТИ», інлайн `style="…"` лише для даних (ширина, висота, `flex`)
із коментарем «чому». Сторожать `contrast`, `nav`, `nostripe`, `overflow`,
`shell-a11y` (зокрема замок поверх модалки), `inv`, `budget`.

Ключова хитрість десктопа: код апки синхронно викликає `store.get()`, тому
`desktop/dist/desktop.js` спершу асинхронно дочитує всі дані з диска в
`window.__BOOT__` і лише тоді завантажує `app.js`. Не переписувати апку на `await`.

У `desktop/dist/` генеруються лише `index.html` і `app.js`. `desktop.js`
(міст: IPC, сповіщення), `mononorm.js` (розбір виписки й категоризація),
`invnorm.js` (розбір Flex XML IBKR і Binance) — вихідний код. `legacy.json` —
порожній seed; непорожній зупиняє збірку.

**Rust-оболонка** (`desktop/src-tauri/src/`): `main.rs` — команди, трей,
автозапуск, синхронізація за розкладом; `mono.rs` — клієнт Monobank (ліміт
1 запит/60 с, вікна по 30 діб, опитування, не вебхук); `ibkr.rs`, `binance.rs`,
`quotes.rs` (Yahoo), `nbu.rs` (курси НБУ); `store.rs` — JSON на диску через
тимчасовий файл; `advisor.rs` — запуск `claude` для вкладки «Порадник»; `advisor_mcp.rs` — власний MCP-цикл
(≤ 8 кроків) для local/API; `advisor_local.rs` — LM Studio (лише localhost);
`advisor_api.rs` — API Anthropic (ключ у системному сховищі ключів); `update.rs` — оновлення з перевіркою Ed25519-підпису
(`update-key.pub`); `native_csp.rs` + `safety.rs` — CSP і захисні перевірки.
Токени — лише в системному сховищі ключів: Диспетчер облікових даних Windows
або Keychain macOS (`keyring` з фічами `windows-native` + `apple-native`).

**MCP** (`mcp/groshi-mcp.js` — лише stdio-протокол, `mcp/tools.js` — 12
інструментів читання) — без мережевого коду. Запис (`mcp/write.js`: кошториси,
рахунки, оплачено) — лише з `GROSHI_WRITE=1` і ніколи з `GROSHI_PSEUDO=1`:
сервер кладе команду в `<тека даних>/inbox/`, а застосовує її апка
(`src-tauri/src/inbox.rs` → подія `inbox` → `INBOX_OPS` у `build_desktop.py`),
бо в `state.json` повз вебвʼю писати не можна. Порадник прапорець не отримує
ніколи (§10н `docs/РОЗРОБКА.md`). `mcp/mononorm.js` — копія `desktop/dist/mononorm.js` (джерело);
змінюючи одну, синхронізувати другу — рівність сторожить
`tests/test_mononorm_sync.py`. `mcp/pseudo.js` — знеособлювач для «Порадника»
(джерело), `desktop/dist/pseudo.js` — його копія для вебвʼю; рівність сторожить
`tests/test_pseudo_sync.py`.

**Телефон** (§10п `docs/РОЗРОБКА.md`). `phone-core/` — спільна для Mac і
iPhone бібліотека: сесія Noise із ключем пристрою, підключення за QR і шістьма цифрами,
суворі типи знімка, маскування, шифрована копія. `mobile/ffi` — міст UniFFI: усі рядки для
екранів (суми, дати, підсумки, пошук) готує Rust, Swift грошей не рахує й не форматує.
`mobile/ios` — SwiftUI: замок і Keychain (`App/Guard/`), вигляд (`App/Look/`), екрани. Шторки й
панель свої, не `.sheet` і не `TabView`; на вмісті, що гортається, — `SideSwipe`, а не
`DragGesture`. Штучні дані й послаблення ключа — лише в `#if targetEnvironment(simulator)`.
Ознаки «встановлено» й «не підтверджено» — файли `flags/`, не `UserDefaults`: порожні налаштування до
розблокування iPhone стерли б справжній ключ.
`mobile/generated/` не правити: його щоразу робить `build.sh`. Телефон міняє лише кошториси, стани проєктів,
рахунки, оплати, підписки, категорії, примітки й мітки операцій, борги, готівку (додану вручну операцію ще й
видаляє) та просить оновити банк
(`phone-core/src/change.rs`, `edit.rs`) і лише коли на Mac увімкнено окремий перемикач, типово вимкнений; застосовує
вебвʼю в одній черзі з командами Claude (`INBOX_Q`) одним записом `state_apply`, тими самими функціями, що й кнопки. Нового виду команди (надто переказ, ключі,
власні реквізити, інше видалення) не додавати без згоди власника. «Порадника» телефон лише питає (`phone-core/src/ask.rs`, свій
перемикач, типово вимкнений): запускає Mac спільними з кнопкою `advCompose`/`advLaunch`, а недописаний, зупинений чи обірваний
текст (`part`) іде тільки до `settled()`, бо половини номера картки маска не впізнає. Модель і effort із телефона йдуть із
питанням і налаштувань Mac не міняють; Mac звіряє їх зі своїм списком (`advPickWhy`), а вигляд — ще й Rust. Знімок для
відправлення робить тільки `prepare()`; `Prepared::raw` публічним не робити, бо тоді
маскування можна обійти. Паніка заборонена лінтами: десктоп збирається з `panic = "abort"`.
Бік Mac — `desktop/src-tauri/src/phone/` (лише macOS): `serve.rs` — слухач на адресі Tailscale,
типово вимкнений; `tail.rs` — що каже програма Tailscale; `keys.rs` — ключ телефона, «увімкнено»
і відкликані одним записом Keychain (не в `state.json`: його пише вебвʼю й відновлює бекап);
`snap.rs` — прохання знімка. Суми для телефона рахує лише `phoneData()` у шаблоні, тими самими
функціями, що й «Огляд»: другої формули в Rust чи Swift не заводити. Виняток — `mobile/ffi/src/period.rs`
і `ledger/more.rs`: підсумок періоду, категорії, підкатегорії й мерчанти складаються з готових місяців і операцій, чий
вид (`kind`) уже визначив Mac, `ledger/pays.rs`: підсумок місяця календаря з готових подій, та
`ledger/port.rs` і `ledger/invest/`: сума групи, частка, середнє й чистий дохід у вікні з готових чисел, `ledger/debts.rs`: сума боргів людини; збіг із Mac сторожить `tests/phone_sums.mjs`. Ключі, QR, цифри й знімок
не пишуться у файли, журнал, помилки й події. `src/profile.rs`: справжні ключі бачить лише
`ua.groshi.desktop`; тестова збірка — `--config src-tauri/tauri.test.conf.json`, дані для неї —
`node tests/helpers/phone-data.mjs --out <тека>`, «телефон» до неї — `mobile/ffi/examples/live.rs`.

**Приватність.** `scripts/privacy_check.py` блокує коміт приватних файлів
(`*.private.*`, `*_raw.json`, `state.json`, CSV/XML виписок тощо) і секретів;
публічні seed-файли (`dataset.json`, `meta.json`, `legacy.json`) мусять
лишатися порожніми. Проби використовують лише штучні дані.

**CI** (`.github/workflows/build.yml`): privacy + unittest → `npm test` на
Linux, окремо тести й clippy `phone-core` і `mobile/ffi`, апка для iPhone на образі `xcode-27` → `cargo test` і `desktop-csp.mjs` на Windows і macOS
(arm64, там же clippy десктопа) → підписані `.exe` і `.dmg`
лише для теґів `v*` / ручного запуску. Версія — у
`desktop/src-tauri/tauri.conf.json`.

## Налаштування Claude Code (`.claude/`)

- Хук `guard.py` блокує запис у згенеровані та приватні файли, системні
  елементи UI в новому тексті й `git add -A`/`.`; `build.py` після правки
  шаблону сам перезбирає обидві версії. Відмова сторожа — правило проєкту,
  а не збій: виправляти підхід, не обходити хук.
- `/release <версія>` — підготовка релізу до підпису; підпис, теґ і пуш — лише
  коли власник прямо попросив випустити саме цю версію; `new-probe` — нова
  проба з реєстрацією; агент `groshi-rules-reviewer` — рецензія диффу на
  правила проєкту перед «готово». Подробиці — §10ґ `docs/РОЗРОБКА.md`.

## Правила проєкту

- **Документація разом із кодом.** Нова можливість, зміна структури даних,
  нове правило чи показове виправлення → розділ у `docs/РОЗРОБКА.md` (з причиною)
  і дата «Оновлено» вгорі. Там же — історія рішень: перш ніж міняти поведінку,
  пошукати, чому її зробили саме так. Чинний перелік проб — `tests/README.md`.
- **Жодного системного вигляду:** не використовувати `prompt/confirm/alert`,
  нативний `<select>`, `<input type="date">`, `<input list>`, системний
  checkbox, атрибут `title`. Заміни: `uiAsk()`/`uiConfirm()`/`uiPick()`,
  `.csel`, `buildCombo()`, `SD`/`DP`, `data-tip` (§5 `РОЗРОБКА.md`).
  `modal.mjs` це сторожить.
- **Нічого не смикається:** перемальовувати на місці замість `innerHTML =`,
  якщо елемент лишається; фіксувати ширину змінного тексту; після змін UI
  звіряти `getBoundingClientRect()` до й після.
- **Збереження файлів** — тільки через `download()`: власний `Blob` +
  `<a download>` у WebView2 мовчки не працює.
- **Коментарі пояснюють чому** (симптом і причина рішення), а не що.
- Наприкінці роботи, якщо потрібні ручні дії, — блок «Що зробити» з точними
  кроками; якщо ні — прямо сказати це.
