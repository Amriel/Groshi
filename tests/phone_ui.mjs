// Розділ «Телефон» у налаштуваннях десктопа на macOS (задача 5 плану
// docs/superpowers/plans/2026-12-22-mobile-stage2-mac.md). Rust підмінено: стан і
// відповіді команд керуються через window.__phone (tests/helpers/desktop-boot.mjs).
// Ловить: стан без свого тексту; QR не тим боком, не чорним по білому чи лишений
// після виходу; код запрошення без скасування; подвійне натискання — два коди;
// рядок стану чи блок підключення, що смикаються; старішу відповідь поверх новішої; таймер після виходу;
// згублений фокус; увімкнення без коду апки; розділ у Windows чи браузері.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {createRequire} from 'node:module';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {openDesktop} from './helpers/desktop-boot.mjs';

const require = createRequire(import.meta.url);
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const shots = path.join(root, '.test-artifacts', 'phone-ui');
fs.mkdirSync(shots, {recursive: true});
const browser = await chromium.launch({executablePath: process.env.CHROMIUM || undefined});

const now = Math.floor(Date.now() / 1000);
const BASE_ST = {on: true, why: null, listening: true, port: 47613, old: false, paired_at: null,
  seen_at: null, snap_at: null, snap_why: null, pair: null, last_pair: null, unsaved: false};
/* Код апки ввімкнений і банк оновлюється часто — щоб поради не заважали там,
   де перевіряється інше. Хеш вигаданий: звіряє його Rust, а не вебвʼю. */
const CALM = {autoSyncMin: 60, autoBinH: 24, setSec: 'bank'};

/* Візерунок із трьома «вічками», несиметричний: дзеркальна чи транспонована
   матриця не зійдеться з переданою. */
function matrix(size) {
  const eye = (r, c) => { for (const [a, b] of [[0, 0], [0, size - 7], [size - 7, 0]]) {
    const y = r - a, x = c - b;
    if (y >= -1 && y <= 7 && x >= -1 && x <= 7) {
      if (y < 0 || y > 6 || x < 0 || x > 6) return 0;
      return y === 0 || y === 6 || x === 0 || x === 6 || (y >= 2 && y <= 4 && x >= 2 && x <= 4) ? 1 : 0;
    } } return null; };
  let s = '';
  for (let r = 0; r < size; r++) for (let c = 0; c < size; c++) {
    const e = eye(r, c);
    s += e === null ? ((r * 7 + c * 3 + r * c) % 5 < 2 ? 1 : 0) : e;
  }
  return s;
}
const BITS = matrix(33);

/* Знімки для власника: лише область налаштувань, з полем довкола. Вікно
   підтвердження гасне 220 мс — чекаємо, інакше воно лишиться тінню на знімку.
   calm — без поради про код апки: вона є на окремому знімку «warnings». */
async function shot(page, name, {calm = true} = {}) {
  await page.locator('#modal').waitFor({state: 'hidden'});
  const had = await page.evaluate(() => store.get('pinHash', null));
  if (calm && !had) { await page.evaluate(() => { store.set('pinHash', 'x'); phonePaint(); }); }
  await page.evaluate(() => scrollTo(0, 0));
  const b = await page.locator('#tab-settings').boundingBox();
  await page.screenshot({path: path.join(shots, name + '.png'), fullPage: true, animations: 'disabled',
    clip: {x: b.x - 20, y: b.y - 16, width: b.width + 40, height: b.height + 32}});
  if (calm && !had) { await page.evaluate(() => { store.del('pinHash'); phonePaint(); }); }
}
async function open(opts = {}) {
  const o = await openDesktop(browser, {width: 1360, platform: 'MacIntel', state: CALM, ...opts});
  await o.page.evaluate(bits => { window.__phone.invite = {size: 33, bits, left: 107}; }, BITS);
  return o;
}
const calls = (page, command) => page.evaluate(c => window.__phone.calls.filter(x => x.command === c), command);
const count = async (page, command) => (await calls(page, command)).length;
const reset = page => page.evaluate(() => { window.__phone.calls.length = 0; });
const fire = page => page.evaluate(() => window.__listeners.phone && window.__listeners.phone({payload: null}));
const text = page => page.evaluate(() => {
  const p = document.querySelector('#tab-settings .setpane[data-sec="phone"]');
  return p ? p.innerText.replace(/\s+/g, ' ') : '';
});
const sees = (page, t) => page.waitForFunction(t => {
  const p = document.querySelector('#tab-settings .setpane[data-sec="phone"]');
  return !!p && p.innerText.replace(/\s+/g, ' ').includes(t);
}, t, {timeout: 5000}).catch(async () => { throw Error(`немає тексту «${t}»; на екрані: ${await text(page)}`); });
const gone = async (page, t) => assert.ok(!(await text(page)).includes(t), `зайвий текст «${t}»`);
async function set(page, patch, expect) {
  await page.evaluate(st => { window.__phone.status = st; }, {...BASE_ST, ...patch});
  await fire(page);
  if (expect) await sees(page, expect);
}
const docBox = (page, sel) => page.locator(sel).evaluate(e => { const r = e.getBoundingClientRect();
  return {x: r.x + scrollX, y: r.y + scrollY, width: r.width, height: r.height}; });
const enter = async (page, sec = 'phone') => { await page.evaluate(s => go2set(s), sec); };
const show = page => page.locator('#phoneShow').click();
const canvasEmpty = page => page.evaluate(() => {
  const c = document.getElementById('phoneQr');
  if (!c.width || !c.height) return true;
  return c.getContext('2d').getImageData(0, 0, c.width, c.height).data.every(v => v === 0);
});
async function qrGone(page, label) {
  await page.waitForFunction(() => !document.getElementById('phoneQr').offsetParent, null, {timeout: 5000});
  assert.ok(await canvasEmpty(page), `${label}: канву очищено`);
}
async function openQr(page) {
  await set(page, {}, 'Показати код');
  await show(page);
  await page.locator('#phoneQr').waitFor({state: 'visible', timeout: 5000});
}
/* Кнопки в рядку стану: які саме видно. */
const rowButtons = page => page.$$eval('#phoneRow .setctl button', b => b.filter(x => x.offsetParent).map(x => x.textContent));
const rowName = page => page.locator('#phoneName').textContent();
/* Матриця з пікселів канви: лише чисте чорне й біле, поле ≥ 4 модулів. */
async function readQr(page, size) {
  return page.evaluate(size => {
    const c = document.getElementById('phoneQr'), W = c.width;
    const d = c.getContext('2d').getImageData(0, 0, W, c.height).data;
    const at = (x, y) => { const i = (y * W + x) * 4; return [d[i], d[i + 1], d[i + 2], d[i + 3]].join(); };
    const BLACK = '0,0,0,255', WHITE = '255,255,255,255';
    let other = 0, minX = W, minY = W, maxX = 0, maxY = 0;
    for (let y = 0; y < c.height; y++) for (let x = 0; x < W; x++) {
      const v = at(x, y);
      if (v === BLACK) { minX = Math.min(minX, x); minY = Math.min(minY, y); maxX = Math.max(maxX, x); maxY = Math.max(maxY, y); }
      else if (v !== WHITE) other++;
    }
    // Вічка стоять у трьох кутах, тож чорна рамка — це рівно матриця.
    const px = (maxX - minX + 1) / size;
    let bits = '', torn = 0;
    for (let r = 0; r < size; r++) for (let col = 0; col < size; col++) {
      const x0 = minX + col * px, y0 = minY + r * px, v = at(x0 + (px >> 1), y0 + (px >> 1));
      bits += v === BLACK ? 1 : 0;
      for (let y = y0; y < y0 + px; y++) for (let x = x0; x < x0 + px; x++) if (at(x, y) !== v) torn++;
    }
    const css = c.getBoundingClientRect();
    return {bits, px, other, torn, quiet: Math.min(minX, minY, W - 1 - maxX, c.height - 1 - maxY) / px,
      W, H: c.height, cssW: css.width, dpr: devicePixelRatio, role: c.getAttribute('role'),
      label: c.getAttribute('aria-label')};
  }, size);
}

try {
  for (const theme of ['dark', 'light']) {
    const {ctx, page, errors} = await open({theme, dpr: 2});
    await page.evaluate(() => { store.set('pinHash', 'x'); store.set('pinSalt', 'y'); });
    await enter(page);
    assert.equal(await page.evaluate(() => SETSEC), 'phone', `${theme}: розділ відкривається`);
    const order = await page.$$eval('#setNav .setit', b => b.map(x => x.dataset.sec));
    assert.equal(order[order.indexOf('run') + 1], 'phone', `${theme}: після «Запуску»`);

    // ── Стани таблиці ──
    await sees(page, 'Дозволити доступ з iPhone');
    await sees(page, 'Дані йдуть лише через Tailscale, зашифровані. Зміни з телефона вмикаються окремо');
    assert.equal(await page.locator('#phoneOnSw').isChecked(), false);
    assert.equal(await page.locator('#phoneStage').isVisible(), false, 'вимкнено: без блоку підключення');
    await shot(page, `off-${theme}`);

    /* Стани спокою — один рядок сталої висоти; блок підключення їх не показує. */
    const rows = [], stage = [];
    const row = async label => rows.push([label, await docBox(page, '#phoneRow')]);
    const idle = async (label, name, buttons) => {
      assert.equal(await page.locator('#phoneStage').isVisible(), false, `${label}: блоку підключення не видно`);
      assert.equal(await rowName(page), name, `${label}: назва рядка`);
      assert.deepEqual(await rowButtons(page), buttons, `${label}: кнопки`);
      await row(label);
    };
    const NONE = 'Доступу немає', FREE = 'Телефон не підключено', LINKED = 'Телефон підключено';
    await set(page, {why: 'no_app', listening: false}, 'Tailscale не встановлено');
    await idle('no_app', NONE, []);
    await shot(page, `no-tailscale-${theme}`);
    await set(page, {why: 'off', listening: false}, 'Tailscale вимкнено. Увімкніть його — доступ повернеться сам');
    await idle('off', NONE, []);
    await set(page, {why: 'no_addr', listening: false}, 'не дав адресу');
    await idle('no_addr', NONE, []);
    await set(page, {why: 'old', old: true}, 'Щоб підключити телефон, оновіть Tailscale до 1.106.5 або новішої');
    await idle('old', FREE, []);
    // Слухач працює, причини немає, але новий телефон не підключити — лише ознака old.
    await set(page, {why: 'no_app', listening: false}, 'Tailscale не встановлено');
    await set(page, {old: true}, 'оновіть Tailscale до 1.106.5');
    await idle('old-flag', FREE, []);
    await set(page, {listening: false}, 'Вмикаємо доступ…');
    await idle('starting', 'Вмикаємо доступ…', []);
    await reset(page);
    await set(page, {why: 'port_busy', listening: false, port: 47999}, 'Порт 47999 зайняла інша програма');
    await idle('port_busy', NONE, ['Спробувати ще раз']);
    await page.locator('#phoneRetryBtn').click();
    assert.equal(await count(page, 'phone_retry'), 1, 'повтор при зайнятому порті');
    await set(page, {on: false, why: 'keychain', listening: false},
      'macOS не дала прочитати ключ телефона. Натисніть «Спробувати ще раз» і дозвольте доступ');
    assert.equal(await page.locator('#phoneOnSw').isChecked(), false, 'keychain: перемикач вимкнений, а рядок видно');
    await idle('keychain', NONE, ['Спробувати ще раз']);
    await page.locator('#phoneRetryBtn').click();
    assert.equal(await count(page, 'phone_retry'), 2);
    for (const [k, t] of [['denied', 'Цифри не збіглися. Покажіть новий код'],
      ['expired', 'Строк минув. Покажіть новий код'],
      ['no_pq', 'Зʼєднання без постквантового захисту. Оновіть Tailscale на iPhone і спробуйте ще раз'],
      ['failed', 'Не вдалося зберегти ключ. Спробуйте ще раз']]) {
      await set(page, {last_pair: k}, t);
      await idle(k, FREE, ['Показати код']);
    }
    // ── Підключений телефон ──
    const day = t => new Date(t * 1000).toLocaleDateString('uk-UA');
    await set(page, {paired_at: now}, `З ${day(now)} · після запуску апки ще не звертався`);
    await idle('paired', LINKED, ['Відʼєднати']);
    await set(page, {old: true, paired_at: now}, 'Телефон підключено');
    await gone(page, 'оновіть Tailscale');
    assert.equal(await page.locator('#phoneRow .dot.ok').isVisible(), true, 'old не тривожить підключений телефон');
    await idle('old-paired', LINKED, ['Відʼєднати']);
    for (const [why, t, extra] of [['off', 'Tailscale вимкнено', []],
      ['port_busy', 'зайняла інша програма', ['Спробувати ще раз']],
      ['keychain', 'не дала прочитати ключ', ['Спробувати ще раз']]]) {
      await set(page, {paired_at: now, why, listening: false}, t);
      await gone(page, 'останній звʼязок');
      await gone(page, 'ще не звертався');
      assert.equal(await page.locator('#phoneRow .dot.warn').isVisible(), true, `${why}: тривожна крапка`);
      await idle('paired-' + why, LINKED, [...extra, 'Відʼєднати']);
    }
    // ── Доступ вимкнено, а телефон лишився: відʼєднати можна, не вмикаючи доступ ──
    const OFF = {on: false, listening: false};
    await set(page, {...OFF, paired_at: now}, 'Доступ вимкнено: телефон не отримує нових даних');
    assert.equal(await page.locator('#phoneRow .dot.off').isVisible(), true, 'вимкнено: нейтральна крапка');
    await idle('off-paired', LINKED, ['Відʼєднати']);
    await shot(page, `off-paired-${theme}`);
    await reset(page);
    await page.locator('#phoneRevokeBtn').click();
    await page.locator('#modalYes').click();
    await page.locator('#phoneRow').waitFor({state: 'hidden'});
    await page.locator('#modal').waitFor({state: 'hidden'});
    assert.deepEqual([await count(page, 'phone_revoke'), await count(page, 'phone_on')], [1, 0], 'відʼєднано без увімкнення');

    // ── Незбережене в Keychain ──
    const UNSAVED = 'Після перезапуску доступ може повернутися. Дозвольте запис у Keychain';
    for (const [label, patch, buttons] of [
      ['unsaved-off', {...OFF, unsaved: true}, ['Спробувати ще раз']],
      ['unsaved-off-paired', {...OFF, unsaved: true, paired_at: now}, ['Спробувати ще раз', 'Відʼєднати']],
      ['unsaved-on', {unsaved: true}, ['Спробувати ще раз']],
      ['unsaved-paired', {unsaved: true, paired_at: now}, ['Спробувати ще раз', 'Відʼєднати']],
      ['unsaved-trouble', {unsaved: true, paired_at: now, why: 'keychain', listening: false}, ['Спробувати ще раз', 'Відʼєднати']]]) {
      await set(page, patch, UNSAVED);
      await idle(label, 'Зміну не збережено', buttons);
      await shot(page, `${label}-${theme}`);
      await set(page, {}, 'Показати код');
    }
    await set(page, {...OFF, unsaved: true}, UNSAVED);
    await reset(page);
    await page.locator('#phoneRetryBtn').click();
    await page.locator('#phoneRow').waitFor({state: 'hidden'});
    assert.equal(await count(page, 'phone_retry'), 1, 'незбережене — повтор запису');
    // Підключення, що триває, важливіше за незбережене.
    await set(page, {unsaved: true, pair: {step: 'code', tries: 3, left: 90}}, 'Введіть 6 цифр з телефона');
    await gone(page, 'Зміну не збережено');
    // Стара апка без поля unsaved.
    await page.evaluate(st => { delete st.unsaved; window.__phone.status = st; }, {...BASE_ST});
    await fire(page);
    await sees(page, 'Показати код');
    await gone(page, 'Зміну не збережено');
    await idle('no-field', FREE, ['Показати код']);
    await set(page, {}, 'Показати код');
    assert.equal(await page.locator('#phoneOnSw').isChecked(), true);
    await sees(page, 'Відскануйте код в апці на iPhone і введіть шість цифр');
    assert.equal(await page.locator('#phoneRow .dot').isVisible(), false, 'без телефона крапки немає');
    await idle('ready', FREE, ['Показати код']);
    await shot(page, `ready-${theme}`);

    // ── QR ──
    await reset(page);
    await show(page);
    const pinModal = async value => {
      await page.locator('#modalI').waitFor({state: 'visible'});
      assert.equal(await page.locator('#modalI').getAttribute('type'), 'password', 'код апки прихований');
      if (value === null) await page.locator('#modalNo').click();
      else { await page.locator('#modalI').fill(value); await page.locator('#modalYes').click(); }
      await page.locator('#modal').waitFor({state: 'hidden'});
    };
    await pinModal(null);
    assert.equal(await count(page, 'phone_invite'), 0, 'без коду апки QR не просимо');
    assert.equal(await page.locator('#phoneQr').isVisible(), false);
    await show(page);
    await pinModal('4321');
    await page.locator('#phoneQr').waitFor({state: 'visible'});
    assert.deepEqual((await calls(page, 'phone_invite'))[0].args, {pin: '4321'});
    assert.equal(await page.locator('#modalI').getAttribute('type'), 'text');
    assert.equal(await page.locator('#modalI').inputValue(), '');
    await sees(page, 'Діє ще 1:4');
    await sees(page, 'Відскануйте в апці «Гроші» на iPhone');
    assert.equal(await rowName(page), 'Підключення телефона');
    assert.deepEqual(await rowButtons(page), ['Скасувати'], 'скасування — у рядку, не в блоці');
    assert.equal(await page.locator('#phoneStage button:visible').count(), 0, 'на QR у блоці кнопок немає');
    const qr = await readQr(page, 33);
    assert.equal(qr.bits, BITS, `${theme}: матриця збігається з переданою`);
    assert.deepEqual([qr.other, qr.torn, Number.isInteger(qr.px)], [0, 0, true], `${theme}: чорне по білому, цілі пікселі`);
    assert.ok(qr.quiet >= 4, `${theme}: тихе поле ${qr.quiet}`);
    assert.equal(qr.W, Math.round(qr.cssW * qr.dpr), 'канва — у пікселях екрана');
    assert.deepEqual([qr.role, qr.label], ['img', 'QR-код для підключення телефона']);
    assert.equal(await page.evaluate(bits => document.documentElement.outerHTML.includes(bits)
      || Object.keys(localStorage).some(k => localStorage.getItem(k).includes(bits)), BITS), false, 'даних QR немає в DOM');
    await row('qr');
    stage.push(['qr', await docBox(page, '#phoneStage')]);
    await shot(page, `qr-${theme}`);
    const left = await page.locator('#phoneLeft').evaluate(e => [e.getBoundingClientRect().width,
      getComputedStyle(e).fontVariantNumeric, e.textContent]);
    await page.waitForFunction(t => document.getElementById('phoneLeft').textContent !== t, left[2], {timeout: 4000});
    assert.equal(await page.locator('#phoneLeft').evaluate(e => e.getBoundingClientRect().width), left[0], 'відлік сталої ширини');
    assert.equal(left[1], 'tabular-nums');
    assert.ok(await count(page, 'phone_status') > 0, 'поки видно QR — опитуємо');
    await page.evaluate(() => { Object.defineProperty(document, 'hidden', {configurable: true, get: () => true});
      document.dispatchEvent(new Event('visibilitychange')); });
    await page.evaluate(() => { delete document.hidden; });
    assert.equal(await count(page, 'phone_invite_cancel'), 0, 'сховане вікно не скасовує');

    await reset(page);
    await page.locator('#phoneCancel').click();
    await qrGone(page, 'Скасувати');
    assert.equal(await count(page, 'phone_invite_cancel'), 1);
    await sees(page, 'Показати код');
    assert.equal(await page.locator('#phoneStage').isVisible(), false, 'після «Скасувати» блок закрито');
    await row('cancelled');

    // ── Цифри ──
    await page.evaluate(() => store.del('pinHash'));
    await openQr(page);
    await reset(page);
    await set(page, {pair: {step: 'code', tries: 3, left: 90}}, 'Введіть 6 цифр з телефона');
    await qrGone(page, 'крок цифр');
    assert.equal(await count(page, 'phone_invite_cancel'), 0, 'перехід QR → цифри не скасовує');
    await row('code');
    stage.push(['code', await docBox(page, '#phoneStage')]);
    assert.equal(await rowName(page), 'Підключення телефона');
    assert.deepEqual(await rowButtons(page), ['Скасувати']);
    assert.equal(await page.locator('#phoneCodeI').getAttribute('aria-label'), 'Введіть 6 цифр з телефона');
    assert.equal((await text(page)).split('Введіть 6 цифр').length, 2, 'підказка про цифри не двічі');
    const input = page.locator('#phoneCodeI');
    assert.deepEqual([await input.getAttribute('inputmode'), await input.getAttribute('autocomplete')], ['numeric', 'off']);
    await input.fill('123 456');
    assert.equal(await input.inputValue(), '123 456');
    await input.fill('654321');
    assert.equal(await input.inputValue(), '654 321', 'згруповано');
    await input.press('Enter');
    await sees(page, 'Лишилося спроб: 2');
    assert.deepEqual((await calls(page, 'phone_code'))[0].args, {code: '654321'});
    assert.equal(await input.inputValue(), '', 'після хибного — порожньо');
    assert.equal(await page.evaluate(() => document.activeElement.id), 'phoneCodeI', 'фокус у полі');
    await row('code-wrong');
    stage.push(['code-wrong', await docBox(page, '#phoneStage')]);
    await shot(page, `code-${theme}`);
    await input.press('1'); await input.press('2');
    await input.press('Enter');
    assert.equal(await count(page, 'phone_code'), 1, 'неповний код не надсилаємо');
    await reset(page);
    await page.evaluate(() => { window.__phone.status.pair.tries = 1; });
    await fire(page);
    await sees(page, 'Лишилося спроб: 1');
    // Тік відліку теж не чіпає набране: чекаємо ще одне опитування.
    const n0 = await count(page, 'phone_status');
    await page.waitForFunction(n => window.__phone.calls.filter(x => x.command === 'phone_status').length > n, n0, {timeout: 4000});
    assert.deepEqual([await input.inputValue(), await page.evaluate(() => document.activeElement.id)],
      ['12', 'phoneCodeI'], 'подія й тік не гублять фокус і введене');
    await input.fill('123456');
    await input.press('Enter');
    await sees(page, 'Телефон підключено');
    await idle('connected', LINKED, ['Відʼєднати']);
    await set(page, {paired_at: now - 86400 * 3, seen_at: now - 60}, 'останній звʼязок');
    await sees(page, `З ${day(now - 86400 * 3)} · останній звʼязок`);
    await idle('seen', LINKED, ['Відʼєднати']);
    await shot(page, `connected-${theme}`);
    await reset(page);
    await page.waitForTimeout(1600);
    assert.equal(await count(page, 'phone_status'), 0, 'без QR і цифр не опитуємо');

    for (const [label, box] of rows)
      assert.deepEqual(box, rows[0][1], `${theme}: рядок сталий (${label} проти ${rows[0][0]})`);
    for (const [label, box] of stage)
      assert.deepEqual(box, stage[0][1], `${theme}: блок сталий (${label} проти ${stage[0][0]})`);

    // ── Відʼєднати ──
    await reset(page);
    await page.locator('#phoneRevokeBtn').click();
    await page.locator('#modalNo').waitFor({state: 'visible'});
    assert.equal(await page.locator('#modalI').isVisible(), false, 'відʼєднання коду не питає');
    await page.locator('#modalNo').click();
    await page.locator('#modal').waitFor({state: 'hidden'});
    assert.equal(await count(page, 'phone_revoke'), 0);
    await page.evaluate(() => { window.__phone.errors.phone_revoke = 'Не вдалося зберегти відʼєднання'; });
    await page.locator('#phoneRevokeBtn').click();
    await page.locator('#modalYes').click();
    await sees(page, 'Не вдалося зберегти відʼєднання');
    await sees(page, 'Телефон підключено');
    assert.ok(await count(page, 'phone_status') > 0, 'після помилки стан перечитано');
    await page.locator('#modal').waitFor({state: 'hidden'});
    await page.evaluate(() => { window.__phone.errors = {}; });
    await page.locator('#phoneRevokeBtn').click();
    await page.locator('#modalYes').click();
    await sees(page, 'Показати код');
    await gone(page, 'Не вдалося зберегти відʼєднання');
    assert.equal(await count(page, 'phone_revoke'), 2);

    // ── Застарілий знімок, банк, код апки ──
    const d = new Date((now - 86400 * 2) * 1000), p2 = n => String(n).padStart(2, '0');
    for (const [why, t] of [['fx', 'немає курсу валют'], ['broken', 'пошкоджено файл даних'],
      ['no_answer', 'апка не відповіла вчасно'], ['bad', 'не вдалося підготувати знімок']]) {
      await set(page, {snap_at: now - 86400 * 2, snap_why: why}, t);
      await sees(page, `Телефон бачить дані за ${p2(d.getDate())}.${p2(d.getMonth() + 1)}, ${p2(d.getHours())}:${p2(d.getMinutes())}`);
    }
    await set(page, {snap_at: now, snap_why: 'fx'}, 'немає курсу валют');
    assert.match(await text(page), /Телефон бачить дані за \d\d:\d\d/);
    await set(page, {}, 'Показати код');
    await gone(page, 'Телефон бачить дані');
    for (const [min, rare] of [[0, true], [360, true], [180, false], [30, false]]) {
      await enter(page, 'rules');
      await page.evaluate(m => store.set('autoSyncMin', m), min);
      await enter(page);
      assert.equal((await text(page)).includes('Банк оновлюється рідко, тож телефон показуватиме старі суми'), rare, `autoSyncMin=${min}`);
    }
    // Біржа: радимо розклад, лише коли ключ є, а сама вона не оновлюється.
    const BANK = 'Банк оновлюється рідко, тож телефон', BIN = 'Binance оновлюється лише кнопкою, тож телефон',
      BOTH = 'Банк і Binance оновлюються рідко, тож телефон';
    for (const [min, key, hours, want] of [[30, true, 0, BIN], [0, true, 0, BOTH], [0, true, 6, BANK],
      [0, false, 0, BANK], [30, false, 0, null], [30, true, 24, null]]) {
      await enter(page, 'rules');
      await page.evaluate(([m, k, h]) => { store.set('autoSyncMin', m); store.set('autoBinH', h); window.__BOOT__.hasBin = k; },
        [min, key, hours]);
      await enter(page);
      const now = await text(page);
      assert.deepEqual([BANK, BIN, BOTH].filter(x => now.includes(x)), want ? [want] : [], `банк ${min}, ключ ${key}, біржа ${hours}`);
    }
    await sees(page, 'Увімкніть код апки: без нього підключити телефон може кожен, хто сів за цей Mac');
    await enter(page, 'rules');
    await page.evaluate(() => { store.set('autoSyncMin', 0); store.set('autoBinH', 0); window.__BOOT__.hasBin = true; });
    await enter(page);
    await shot(page, `warnings-${theme}`, {calm: false});
    await page.locator('#phoneRareGo').click();
    assert.equal(await page.evaluate(() => SETSEC), 'run', 'перехід у розклад');
    await enter(page);
    await page.locator('#phonePinGo').click();
    assert.equal(await page.evaluate(() => SETSEC), 'priv', 'перехід до коду апки');
    await enter(page);

    // ── Системні елементи ──
    assert.equal(await page.locator('.setpane[data-sec="phone"]')
      .locator('select, input[type=date], input[list], [title], input[type=checkbox]:not(.sw)').count(), 0);
    assert.deepEqual(errors, [], `${theme}: помилки сторінки`);
    await ctx.close();
  }

  // ── Вихід з розділу, строк, замок, подвійне натискання, порядок ──
  for (const theme of ['dark', 'light']) {
    const {ctx, page, errors} = await open({theme});
    await enter(page);
    for (const [label, leave] of [['інший розділ', () => enter(page, 'rules')],
      ['інша вкладка', () => page.evaluate(() => go('overview'))]]) {
      await openQr(page);
      await reset(page);
      await leave();
      assert.equal(await count(page, 'phone_invite_cancel'), 1, `${label}: скасовано`);
      assert.ok(await canvasEmpty(page), `${label}: канву очищено`);
      await reset(page);
      await page.waitForTimeout(2500);
      await fire(page);
      assert.equal((await page.evaluate(() => window.__phone.calls.length)), 0, `${label}: після виходу команд немає`);
      await enter(page);
      await sees(page, 'Показати код');
    }
    await set(page, {pair: {step: 'code', tries: 3, left: 90}}, 'Введіть 6 цифр з телефона');
    await reset(page);
    await enter(page, 'loc');
    assert.equal(await count(page, 'phone_invite_cancel'), 1, 'вихід на кроці цифр скасовує');

    await enter(page);
    await page.evaluate(() => { window.__phone.invite.left = 2; });
    await openQr(page);
    await reset(page);
    await qrGone(page, 'строк');
    await sees(page, 'Строк минув. Покажіть новий код');
    assert.equal(await count(page, 'phone_invite_cancel'), 1, 'кінець строку скасовує');
    await page.evaluate(() => { window.__phone.invite.left = 107; });

    await openQr(page);
    await reset(page);
    await page.evaluate(() => { store.set('pinHash', 'x'); pinLock(); });
    assert.equal(await count(page, 'phone_invite_cancel'), 1, 'замок скасовує');
    assert.ok(await canvasEmpty(page), 'замок: канву очищено');
    await page.evaluate(() => { el('lockScreen').hidden = true; pinInert(false); store.del('pinHash'); });

    await set(page, {}, 'Показати код');
    await reset(page);
    await page.evaluate(() => { window.__phone.hold.phone_invite = true;
      el('phoneShow').click(); el('phoneShow').click(); });
    assert.equal(await count(page, 'phone_invite'), 1, 'подвійне натискання — один код');
    // Пішли з розділу, доки команда не відповіла: запізнілий код не малюємо й гасимо.
    await enter(page, 'rules');
    await reset(page);
    await page.evaluate(() => { window.__phone.hold = {}; window.__phone.status.pair = {step: 'qr', left: 107};
      window.__phone.queue.shift().resolve(); });
    await page.waitForFunction(() => window.__phone.calls.some(c => c.command === 'phone_invite_cancel'));
    assert.ok(await canvasEmpty(page), 'запізнілий код не намальовано');

    await enter(page);
    await set(page, {}, 'Показати код');
    await page.evaluate(() => { window.__phone.hold.phone_status = true; });
    await set(page, {why: 'no_app', listening: false});
    await set(page, {why: 'off', listening: false});
    await page.evaluate(() => { window.__phone.hold = {}; window.__phone.queue.pop().resolve(); });
    await sees(page, 'Tailscale вимкнено');
    await page.evaluate(() => window.__phone.queue.pop().resolve());
    await page.waitForTimeout(100);
    await sees(page, 'Tailscale вимкнено');
    await gone(page, 'Tailscale не встановлено');

    // ── Перемикач і код апки ──
    await set(page, {on: false, listening: false});
    await page.waitForFunction(() => !el('phoneOnSw').checked);
    await reset(page);
    await page.locator('#phoneOnSw').click();
    await sees(page, 'Показати код');
    assert.deepEqual((await calls(page, 'phone_on'))[0].args, {on: true, pin: null});
    assert.equal(await page.locator('#modal').isVisible(), false, 'без коду апки не питаємо');
    await page.evaluate(() => store.set('pinHash', 'x'));
    await reset(page);
    await page.locator('#phoneOnSw').click();
    await page.waitForFunction(() => !el('phoneOnSw').checked);
    assert.deepEqual((await calls(page, 'phone_on'))[0].args, {on: false, pin: null});
    assert.equal(await page.locator('#modal').isVisible(), false, 'вимкнення коду не питає');
    await reset(page);
    await page.locator('#phoneOnSw').click();
    await page.locator('#modalNo').click();
    await page.locator('#modal').waitFor({state: 'hidden'});
    await page.waitForFunction(() => !el('phoneOnSw').checked);
    assert.equal(await count(page, 'phone_on'), 0, 'скасований код нічого не змінює');
    await page.evaluate(() => { window.__phone.errors.phone_on = 'Код апки не підходить'; });
    await page.locator('#phoneOnSw').click();
    await page.locator('#modalI').fill('0000'); await page.locator('#modalYes').click();
    await sees(page, 'Код апки не підходить');
    await page.waitForFunction(() => !el('phoneOnSw').checked);
    await page.locator('#modal').waitFor({state: 'hidden'});
    await page.evaluate(() => { window.__phone.errors = {}; });
    await page.locator('#phoneOnSw').click();
    await page.locator('#modalI').fill('4321'); await page.locator('#modalYes').click();
    await sees(page, 'Показати код');
    assert.deepEqual((await calls(page, 'phone_on')).at(-1).args, {on: true, pin: '4321'});
    await page.locator('#modal').waitFor({state: 'hidden'});
    await page.evaluate(() => { window.__phone.errors.phone_on = 'Не вдалося зберегти вимкнення'; });
    await page.locator('#phoneOnSw').click();
    await sees(page, 'Не вдалося зберегти вимкнення');
    await page.waitForFunction(() => el('phoneOnSw').checked);
    await page.evaluate(() => { window.__phone.errors = {}; store.del('pinHash'); });

    // Поки новий стан у дорозі, перемикач не повертається у старе положення.
    await set(page, {on: false, listening: false});
    await page.waitForFunction(() => !el('phoneOnSw').checked);
    await page.evaluate(() => { window.__phone.hold.phone_status = true; });
    await page.locator('#phoneOnSw').click();
    await page.waitForFunction(() => !el('phoneOnSw').disabled);
    assert.equal(await page.locator('#phoneOnSw').isChecked(), true, 'перемикач не блимає');
    await page.evaluate(() => { window.__phone.hold = {}; window.__phone.queue.splice(0).forEach(q => q.resolve()); });

    // ── Рух і пошук ──
    // Перемикач із кроку вище ще доїжджає зі звичайною тривалістю: на зайнятому компʼютері
    // цей рух доживав до перевірки, і проба падала через раз.
    await page.waitForFunction(() => !document.getAnimations().some(a => a instanceof CSSTransition));
    await page.emulateMedia({reducedMotion: 'reduce'});
    await openQr(page);
    await page.waitForTimeout(100);
    assert.equal(await page.evaluate(() => document.getAnimations()
      .filter(a => a.effect.target && a.effect.target.closest('.setpane[data-sec="phone"]')).length), 0, 'reduced-motion: спокій');
    for (const q of ['телефон', 'iPhone', 'QR', 'Tailscale']) {
      await page.locator('#setQ').fill(q);
      assert.ok(await page.locator('#setNav .setit[data-sec="phone"]').isVisible(), `пошук «${q}»`);
    }
    await page.locator('#setQ').fill('');
    assert.deepEqual(errors, [], 'помилки сторінки');
    await ctx.close();
  }

  /* Увімкнений код замикає апку ще на старті, до коду розділу: гачок замка не
     має звертатися до того, чого ще немає, інакше впав би весь запуск. */
  {
    const {ctx, page, errors} = await open({state: {...CALM, pinHash: 'x', pinSalt: 'y', setSec: 'phone'}});
    assert.deepEqual(errors, [], 'старт із кодом апки: без помилок');
    assert.equal(await page.locator('#lockScreen').isVisible(), true);
    await page.evaluate(() => { el('lockScreen').hidden = true; pinInert(false); go('settings'); });
    await set(page, {}, 'Показати код');
    assert.deepEqual(errors, []);
    await ctx.close();
  }

  // ── Ширини ──
  for (const width of [1360, 390]) {   // тут щільність 1: у темах вище — 2
    const {ctx, page, errors} = await open({width, height: 844});
    await enter(page);
    const flat = async label => assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
      `${width}/${label}: без горизонтального прокручування`);
    await openQr(page);
    await flat('qr');
    const fits = async label => assert.ok(await page.evaluate(() => el('phoneStage').scrollHeight <= el('phoneStage').clientHeight),
      `${width}: уміст уміщається (${label})`);
    await fits('qr');
    assert.equal((await readQr(page, 33)).bits, BITS, `${width}: матриця при щільності 1`);
    const box = await docBox(page, '#phoneStage'), line = await docBox(page, '#phoneRow');
    await set(page, {pair: {step: 'code', tries: 3, left: 90}}, 'Введіть 6 цифр');
    await flat('code');
    await fits('code');
    assert.deepEqual(await docBox(page, '#phoneStage'), box, `${width}: блок сталий`);
    for (const patch of [{why: 'keychain', on: false}, {last_pair: 'no_pq'}, {paired_at: now},
      {paired_at: now, why: 'keychain', listening: false}, {on: false, listening: false, paired_at: now},
      {unsaved: true, paired_at: now}, {on: false, listening: false, unsaved: true}]) {
      await set(page, patch);
      await page.waitForTimeout(100);
      await flat(JSON.stringify(patch));
      assert.equal(await page.locator('#phoneStage').isVisible(), false, `${width}: поза підключенням блока немає`);
      /* На широкому два рядки опису зарезервовано; на вузькому рядок переноситься,
         як решта .setrow. */
      if (width === 1360) assert.deepEqual(await docBox(page, '#phoneRow'), line, `рядок сталий ${JSON.stringify(patch)}`);
    }
    assert.deepEqual(errors, []);
    await ctx.close();
  }

  // ── Де розділу немає ──
  {
    const saved = {...CALM, setSec: 'phone'};
    const mac = await open({state: saved});
    await mac.page.evaluate(() => go('settings'));
    assert.equal(await mac.page.evaluate(() => SETSEC), 'phone', 'Mac: збережений розділ не губиться');
    await mac.ctx.close();
    const win = await open({state: saved, platform: 'Win32'});
    await win.page.evaluate(() => { go('settings'); });
    assert.equal(await win.page.locator('#setNav .setit[data-sec="phone"]').count(), 0, 'Windows: пункту немає');
    assert.notEqual(await win.page.evaluate(() => SETSEC), 'phone');
    assert.equal(await win.page.locator('#tab-settings .setpane:not([hidden])').count(), 1);
    assert.equal(await count(win.page, 'phone_status'), 0, 'Windows: команд немає');
    assert.deepEqual(win.errors, []);
    await win.ctx.close();
    const ctx = await browser.newContext({viewport: {width: 1360, height: 900}});
    await ctx.addInitScript(() => { Object.defineProperty(Navigator.prototype, 'platform', {get: () => 'MacIntel'});
      localStorage.setItem('wizDone', 'true'); });
    await ctx.route(/^https?:/, r => r.abort());
    const page = await ctx.newPage(), errors = [];
    page.on('pageerror', e => errors.push(e.message));
    await page.goto(pathToFileURL(path.join(root, '.test-artifacts/synthetic_app.html')).href);
    await page.waitForFunction(() => typeof window.go === 'function');
    await page.evaluate(() => go('settings'));
    assert.equal(await page.locator('#setNav .setit[data-sec="phone"]').count(), 0, 'браузер: пункту немає');
    assert.deepEqual(errors, []);
    await ctx.close();
  }
  console.log('phone_ui: стани, QR, цифри, скасування, код апки, порядок відповідей, ширини, Windows і браузер — OK');
} finally {
  await browser.close();
}
