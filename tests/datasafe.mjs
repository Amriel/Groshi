// Дані не губляться: невдалий запис, пошкоджений файл, перечитування банку,
// «скинути», автобекап, «Оновити IBKR» і стан автооновлення IBKR та Binance.
// Кожна перевірка незалежна (своя сторінка); одну запускає ONLY=B1.
// Лише штучні дані; міст Tauri підмінений.
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {openDesktop} from './helpers/desktop-boot.mjs';

const require = createRequire(import.meta.url);
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const browser = await chromium.launch({executablePath: process.env.CHROMIUM || undefined});

/* Фікстура desktop-boot не знає нових команд Rust і сама ставить __TAURI__.
   Перехоплюємо присвоєння, щоб додати відповіді, не змінюючи помічник. */
function wrapBridge(cfg) {
  let t;
  window.__backups = 0; window.__cacheSigs = [];
  Object.defineProperty(window, '__TAURI__', {configurable: true, get: () => t, set(v) {
    const inner = v.core.invoke;
    v.core.invoke = async (c, a) => {
      if (c === 'broken_files') return cfg.broken;
      if (c === 'backup_run') { window.__backups++; await new Promise(r => setTimeout(r, cfg.slowBackup || 0)); return {files: 1, path: 'x'}; }
      if (c === 'inv_cache_set') { window.__cacheSigs.push(a.value.sig); return; }
      return inner(c, a);
    };
    t = v;
  }});
}
async function open({state = {}, broken = [], slowBackup = 0, clock = false} = {}) {
  const proxy = {newContext: async o => {
    const ctx = await browser.newContext(o);
    if (clock) await ctx.clock.install();
    await ctx.addInitScript(wrapBridge, {broken, slowBackup});
    return ctx;
  }};
  return openDesktop(proxy, {width: 1400, state});
}
const modalOpen = page => page.evaluate(() => !el('modal').hidden && el('modal').classList.contains('on'));
const sec = () => Math.floor(Date.now() / 1000);

const checks = {
  async B1() {
    const {ctx, page, errors} = await open();
    await page.evaluate(() => {
      window.__writes = []; window.__fail = true;
      window.__DESK__.stateSet = async (k, v) => { window.__writes.push([k, v]); if (window.__fail) throw 'No space left on device'; };
      store.set('invcDueDays', 21); store.set('pinIdle', 1);
    });
    await page.waitForTimeout(700);
    assert.match(await page.evaluate(() => (el('apptoast') || {}).textContent || ''), /Не вдалося зберегти зміни: No space left/, 'тост про збій запису');
    assert.equal(await page.evaluate(() => _dirty.has('invcDueDays')), true, 'ключ лишився в черзі');
    // Значення, змінене за час простою, не перетирається старим.
    await page.evaluate(() => { window.__fail = false; store.set('pinIdle', 2); window.__writes = []; });
    await page.waitForTimeout(5800);
    const w = await page.evaluate(() => window.__writes);
    assert.deepEqual(w.filter(x => x[0] === 'invcDueDays').map(x => x[1]), [21], 'повтор записав невдалий ключ');
    assert.deepEqual(w.filter(x => x[0] === 'pinIdle').map(x => x[1]), [2], 'старе значення не повернулось');
    assert.match(await page.evaluate(() => el('apptoast').textContent), /Зміни збережено/);
    // Під час закриття всі виклики стартують синхронно.
    const n = await page.evaluate(() => { window.__writes = []; store.set('a1', 1); store.set('a2', 2); store.set('a3', 3);
      dispatchEvent(new Event('beforeunload')); return window.__writes.length; });
    assert.equal(n, 3, 'при закритті — усі записи одразу');
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B2() {
    const {ctx, page, errors} = await open({broken: ['state.broken-1766360000.json', 'ibkr_raw.broken-1766360000-1.json'], clock: true});
    await page.clock.fastForward(2000);
    await page.waitForTimeout(400);
    assert.equal(await modalOpen(page), true, 'вікно про пошкоджений файл');
    const text = await page.evaluate(() => el('modalT').textContent + ' ' + el('modalM').textContent);
    for (const re of [/state\.broken-1766360000\.json/, /ibkr_raw\.broken-1766360000-1\.json/, /state\.json/, /ibkr_raw\.json/, /backup-/]) assert.match(text, re);
    await page.click('#modalYes');
    await page.clock.fastForward(10000);
    await page.clock.fastForward('02:00:00');
    await page.evaluate(() => dispatchEvent(new Event('focus')));
    assert.equal(await page.evaluate(() => window.__backups), 0, 'автобекап у такому запуску не робиться');
    assert.deepEqual(errors, []);
    await ctx.close();
    const ok = await open({clock: true});
    await ok.page.clock.fastForward(10000);
    assert.equal(await modalOpen(ok.page), false, 'без пошкоджень вікна немає');
    assert.equal(await ok.page.evaluate(() => window.__backups), 1, 'без пошкоджень бекап робиться');
    await ok.page.waitForTimeout(300);   // перший бекап мусить завершитись
    await ok.page.evaluate(() => el('bkNow').click());
    await ok.page.waitForTimeout(300);
    assert.equal(await modalOpen(ok.page), false, 'ручний бекап без пошкоджень не питає');
    assert.equal(await ok.page.evaluate(() => window.__backups), 2);
    await ok.ctx.close();
  },

  // Копії лежать у теці й після перезапуску: доки людина не позначить, що дані
  // на місці, порожній стан не можна ні бекапити, ні приймати за нову апку.
  async B2restart() {
    const broken = ['state.broken-1766360000.json'];
    const shown = async (state, list = broken) => {
      const o = await open({state, broken: list, clock: true});
      await o.page.clock.fastForward(2000); await o.page.waitForTimeout(400);
      return {...o, modal: await modalOpen(o.page)};
    };
    const one = await shown({wizDone: false});
    assert.equal(one.modal, true, 'вікно є й після перезапуску');
    assert.equal(await one.page.evaluate(() => el('modalChk').checked), false, 'позначка сама не стоїть');
    await one.page.click('#modalYes');
    await one.page.clock.fastForward(10000);
    assert.deepEqual(await one.page.evaluate(() => [store.get('brokenAck', null), store.get('wizDone', false), window.__backups]),
      [null, false, 0], 'без позначки: нагадування лишається, бекапу немає');
    await one.ctx.close();

    const two = await shown({});
    await two.page.evaluate(() => { el('modalChk').checked = true; });
    await two.page.click('#modalYes'); await two.page.waitForTimeout(400);
    assert.deepEqual(await two.page.evaluate(() => store.get('brokenAck', null)), broken, 'позначку збережено');
    await two.page.clock.fastForward('02:00:00'); await two.page.waitForTimeout(300);
    assert.equal(await two.page.evaluate(() => window.__backups), 1, 'після позначки автобекап знову працює');
    await two.ctx.close();

    const three = await shown({brokenAck: broken});
    assert.equal(three.modal, false, 'позначене більше не нагадує');
    await three.ctx.close();
    const four = await shown({brokenAck: broken}, [...broken, 'quotes.broken-1766370000.json']);
    assert.equal(four.modal, true, 'нове пошкодження — нове вікно');
    assert.doesNotMatch(await four.page.evaluate(() => el('modalM').textContent), /1766360000/, 'старе вже не перелічує');
    assert.deepEqual([one, two, three, four].flatMap(o => o.errors), []);
    await four.ctx.close();
  },

  // Ручний бекап того ж дня замінює теку: з пошкодженими файлами спершу питає.
  async B2manual() {
    const {ctx, page, errors} = await open({broken: ['state.broken-1766360000.json'], clock: true});
    await page.clock.fastForward(2000); await page.waitForTimeout(400);
    await page.click('#modalYes'); await page.waitForTimeout(400);
    await page.evaluate(() => el('bkNow').click()); await page.waitForTimeout(400);
    assert.equal(await modalOpen(page), true, 'ручний бекап питає');
    assert.match(await page.evaluate(() => el('modalM').textContent), /замінити добру копію за сьогодні/);
    await page.click('#modalNo'); await page.waitForTimeout(400);
    assert.equal(await page.evaluate(() => window.__backups), 0, '«Скасувати» нічого не робить');
    await page.evaluate(() => el('bkNow').click()); await page.waitForTimeout(400);
    await page.click('#modalYes'); await page.waitForTimeout(400);
    assert.equal(await page.evaluate(() => window.__backups), 1, 'після згоди бекап робиться');
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B3() {
    const rec = (id, merchant) => ({id, manual: true, date: '2026-12-01', time: '', merchant, amount: 777, dir: 'expense', cat: 'Продукти', sub: '', account: 'Вручну'});
    const {ctx, page, errors} = await open({state: {manualTx: [rec('man_1', 'Готівка вручну')], privatTx: [rec('pv_1', 'Приват штучний')]}});
    const count = () => page.evaluate(() => [TX.filter(x => x.id === 'man_1').length, TX.filter(x => x.id === 'pv_1').length]);
    assert.deepEqual(await count(), [1, 1], 'на старті обидві');
    await page.evaluate(() => window.__listeners['auto-synced']({payload: {added: 0}}));
    await page.waitForTimeout(500);
    assert.deepEqual(await count(), [1, 1], 'після перечитування банку — ті самі, без дублів');
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B4() {
    const {ctx, page, errors} = await open({state: {rules: [{match: 'x', cat: 'Продукти'}], budgets: {'Продукти': 1000}}});
    const rules = () => page.evaluate(() => RULES.length);
    await page.evaluate(() => el('reset').click());
    await page.waitForTimeout(300);
    assert.equal(await modalOpen(page), true, 'скидання питає');
    assert.equal(await rules(), 1, 'до відповіді нічого не зникло');
    const text = await page.evaluate(() => el('modalM').textContent);
    for (const w of [/правил/i, /ліміт|бюджет/i, /виключен/i, /переказ/i]) assert.match(text, w);
    await page.click('#modalNo'); await page.waitForTimeout(300);
    assert.equal(await rules(), 1, '«Скасувати» лишає все');
    await page.evaluate(() => el('reset').click()); await page.waitForTimeout(300);
    await page.click('#modalYes'); await page.waitForTimeout(300);
    assert.equal(await rules(), 0, 'підтвердження скидає');
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B5() {
    const {ctx, page, errors} = await open({clock: true, slowBackup: 3000, state: {backupLast: Date.now() - 6.9 * 864e5}});
    await page.clock.fastForward(10000);
    assert.equal(await page.evaluate(() => window.__backups), 0, 'тиждень ще не минув');
    for (let i = 0; i < 4; i++) await page.clock.fastForward('01:00:00');
    assert.equal(await page.evaluate(() => window.__backups), 1, 'щогодинна перевірка зробила бекап');
    await page.clock.fastForward(5000);
    // Повернення у вікно, двічі поспіль, поки перший ще йде — один запуск.
    await page.evaluate(() => { store.set('backupLast', 0); dispatchEvent(new Event('focus')); dispatchEvent(new Event('focus')); });
    assert.equal(await page.evaluate(() => window.__backups), 2, 'повернення у вікно, без паралельних');
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B9() {
    const {ctx, page, errors} = await open();
    assert.deepEqual(await page.evaluate(() => window.__cacheSigs.map(s => JSON.parse(s)[3])), [5], 'версія кешу на старті');
    const before = await page.evaluate(async () => {
      const xml = (await window.__TAURI__.core.invoke('inv_raw')).ibkr.xml;
      const old = xml.replace(/(reportDate|tradeDate|dateTime)="(\d{4})/g, (m, k, y) => `${k}="${y - 1}`).replace(/transactionID="/g, 'transactionID="OLD');
      window.__DESK__.invRaw = async () => ({ibkr: {xml, extra: [old], fetched: 1}, binance: null});
      window.__DESK__.ibkrSync = async () => ({});
      await invReload(); go('inv'); return INV.navh.length;
    });
    await page.click('[data-invsync="ibkr"]');
    await page.waitForTimeout(800);
    assert.equal(await page.evaluate(() => INV.navh.length), before, '«Оновити IBKR» не губить склеєні звіти');
    assert.deepEqual(await page.evaluate(() => window.__cacheSigs.slice(1).map(s => JSON.parse(s)[3]).filter(v => v !== 5)), [], 'версія кешу після синку');
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B15() {
    const {ctx, page, errors} = await open({state: {autoSyncMin: 0, autoIbkrH: 24}});
    assert.equal(await page.evaluate(() => typeof window.__listeners['auto-status']), 'function', 'слухач auto-status');
    await page.evaluate(() => { window.__writes = []; window.__DESK__.stateSet = async k => { window.__writes.push(k); }; });
    const emit = p => page.evaluate(p => window.__listeners['auto-status']({payload: p}), p);
    const info = (id = 'autoIbkrInfo') => page.evaluate(id => ({t: el(id).textContent, bad: el(id).classList.contains('bad')}), id);
    const last = Math.floor(new Date(2026, 4, 17, 14, 35) / 1000);
    await emit({autoSyncLast: 0, autoSyncErr: '', autoIbkrLast: last, autoIbkrTry: sec(), autoIbkrErr: 'штучна помилка IBKR'});
    let i = await info();
    assert.match(i.t, /^Востаннє 17\.05.* · помилка: штучна помилка IBKR$/, 'час останнього успіху'); assert.equal(i.bad, true);
    assert.deepEqual(await info('autoSyncInfo'), {t: 'оновлення тільки кнопкою', bad: false}, 'банк не показує чужу помилку');
    assert.deepEqual(await info('autoBinInfo'), {t: 'Тільки кнопкою', bad: false}, 'сусід не показує чужу помилку');
    await emit({autoSyncLast: 0, autoSyncErr: '', autoIbkrLast: sec(), autoIbkrTry: sec(), autoIbkrErr: ''});
    i = await info();
    assert.doesNotMatch(i.t, /помилка/); assert.equal(i.bad, false);
    // Старий state.json: autoIbkrLast — час спроби, autoIbkrTry ще немає.
    await emit({autoSyncLast: 0, autoSyncErr: '', autoIbkrLast: last, autoIbkrTry: 0, autoIbkrErr: 'штучна помилка IBKR'});
    i = await info();
    assert.match(i.t, /^Остання спроба 17\.05/, 'не видаємо спробу за успіх'); assert.match(i.t, /штучна помилка IBKR/);
    await page.waitForTimeout(600);
    assert.deepEqual(await page.evaluate(() => window.__writes.filter(k => /^auto(Sync|Ibkr|Bin)(Last|Err|Try)$/.test(k))), [], 'значення з диска не пишуться назад');
    // Банк увімкнено й справний — помилку брокера все одно видно.
    await page.evaluate(() => store.set('autoSyncMin', 60));
    await emit({autoSyncLast: sec(), autoSyncErr: '', autoIbkrLast: 0, autoIbkrTry: sec(), autoIbkrErr: 'штучна помилка IBKR'});
    i = await info();
    assert.match(i.t, /^Ще не оновлювали · помилка: штучна помилка IBKR$/); assert.equal(i.bad, true);
    i = await info('autoSyncInfo');
    assert.match(i.t, /^востаннє /); assert.doesNotMatch(i.t, /IBKR|помилка/); assert.equal(i.bad, false);
    assert.deepEqual(errors, []);
    await ctx.close();
  },
  async B16() {
    const {ctx, page, errors} = await open({state: {autoSyncMin: 0, autoIbkrH: 0}});
    const rows = await page.evaluate(() => [...el('autoSync').closest('.setgrp').querySelectorAll('.setrn')].map(x => x.textContent));
    assert.equal(rows.indexOf('Біржа Binance'), rows.indexOf('Брокер IBKR') + 1, 'рядок Binance одразу під IBKR');
    const sel = await page.evaluate(() => ({v: el('autoBin').value, o: [...el('autoBin').options].map(o => o.value + ' ' + o.textContent),
      own: !!el('autoBin').closest('.csel')}));
    assert.deepEqual(sel, {v: '0', o: ['0 Ніколи', '1 Щогодини', '6 Раз на 6 годин', '24 Раз на день'], own: true});
    await page.evaluate(() => { window.__writes = []; window.__DESK__.stateSet = async k => { window.__writes.push(k); }; });
    const emit = p => page.evaluate(p => window.__listeners['auto-status']({payload: p}), p);
    const info = (id = 'autoBinInfo') => page.evaluate(id => ({t: el(id).textContent, bad: el(id).classList.contains('bad')}), id);
    assert.deepEqual(await info(), {t: 'Тільки кнопкою', bad: false}, 'опис є й у вимкненого');
    // Увімкнений лише Binance: банк мовчить, а стан біржі все одно видно.
    await page.evaluate(() => { el('autoBin').value = '6'; el('autoBin').dispatchEvent(new Event('change')); });
    let i = await info();
    assert.deepEqual(i, {t: 'Ще не оновлювали', bad: false});
    const last = Math.floor(new Date(2026, 4, 17, 14, 35) / 1000);
    await emit({autoBinLast: last, autoBinTry: sec(), autoBinErr: 'штучна помилка Binance'});
    i = await info();
    assert.match(i.t, /^Востаннє 17\.05.* · помилка: штучна помилка Binance$/, 'час — останнього успіху, не спроби'); assert.equal(i.bad, true);
    assert.deepEqual(await info('autoIbkrInfo'), {t: 'Тільки кнопкою', bad: false}, 'сусід не показує чужу помилку');
    assert.deepEqual(await info('autoSyncInfo'), {t: 'оновлення тільки кнопкою', bad: false}, 'банк не показує чужу помилку');
    await emit({autoBinLast: 0, autoBinTry: sec(), autoBinErr: 'штучна помилка Binance'});
    i = await info();
    assert.match(i.t, /^Ще не оновлювали · помилка: штучна помилка Binance$/); assert.equal(i.bad, true);
    await emit({autoBinLast: last, autoBinTry: last, autoBinErr: ''});
    i = await info();
    assert.match(i.t, /^Востаннє 17\.05/); assert.doesNotMatch(i.t, /помилка/); assert.equal(i.bad, false);
    await page.waitForTimeout(600);
    assert.deepEqual(await page.evaluate(() => window.__writes.filter(k => /^autoBin(Last|Err|Try)$/.test(k))), [], 'значення з диска не пишуться назад');
    // Банк увімкнено й справний — помилку біржі все одно видно.
    await page.evaluate(() => store.set('autoSyncMin', 60));
    await emit({autoSyncLast: sec(), autoSyncErr: '', autoBinTry: sec(), autoBinErr: 'штучна помилка Binance'});
    i = await info();
    assert.match(i.t, /штучна помилка Binance/); assert.equal(i.bad, true);
    assert.equal((await info('autoSyncInfo')).bad, false);
    // Фонове оновлення: дані перечитуються рівно раз, як і після IBKR.
    await page.evaluate(() => {
      const orig = window.__DESK__.invRaw || (async () => window.__TAURI__.core.invoke('inv_raw'));
      window.__reads = 0;
      window.__DESK__.invRaw = async () => { window.__reads++; return orig(); };
    });
    for (const name of ['auto-ibkr', 'auto-binance']) {
      assert.equal(await page.evaluate(n => typeof window.__listeners[n], name), 'function', `слухач ${name}`);
      await page.evaluate(n => { window.__reads = 0; window.__listeners[n]({payload: {fetched: 1}}); }, name);
      await page.waitForTimeout(600);
      assert.equal(await page.evaluate(() => window.__reads), 1, `${name}: рівно один invReload`);
    }
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B17() {
    // Стан приходить сам і вмикається під курсором: сусідні рядки не мають їхати.
    for (const width of [1400, 900]) {
      const {ctx, page, errors} = await open({state: {autoSyncMin: 0, autoIbkrH: 0, autoBinH: 0}});
      await page.setViewportSize({width, height: 900});
      await page.evaluate(() => { go('set'); go2set('run'); });
      await page.waitForTimeout(600);
      const rects = () => page.evaluate(() => [...el('autoSync').closest('.setbox').querySelectorAll('.setrow')].map(r => {
        const {x, y, width, height} = r.getBoundingClientRect(); return [x, y, width, height].map(Math.round).join(' '); }));
      const before = await rects();
      assert.ok(before.length >= 5 && before.every(r => !r.endsWith(' 0')), `${width}: рядки видимі`);
      const same = async what => { await page.waitForTimeout(100); assert.deepEqual(await rects(), before, `${width}: ${what}`); };
      const pick = (id, v) => page.evaluate(([id, v]) => { el(id).value = v; el(id).dispatchEvent(new Event('change')); }, [id, v]);
      const t = sec();
      await pick('autoIbkr', '24'); await same('увімкнено IBKR');
      await pick('autoBin', '6'); await same('увімкнено Binance');
      await page.evaluate(t => window.__listeners['auto-status']({payload: {autoIbkrLast: t, autoIbkrTry: t, autoIbkrErr: '',
        autoBinLast: t, autoBinTry: t, autoBinErr: ''}}), t);
      assert.match(await page.evaluate(() => el('autoBinInfo').textContent), /^Востаннє /);
      await same('прийшов успіх');
      await pick('autoIbkr', '0'); await pick('autoBin', '0'); await same('вимкнено обидва');
      assert.deepEqual(errors, []);
      await ctx.close();
    }
  },
};

const only = (process.env.ONLY || '').split(',').filter(Boolean);
let failed = 0;
try {
  for (const [name, fn] of Object.entries(checks)) {
    if (only.length && !only.includes(name)) continue;
    try { await fn(); console.log(`${name}: OK`); }
    catch (e) { failed++; console.log(`${name}: FAIL — ${String(e.message).split('\n').slice(0, 4).join(' | ')}`); }
  }
} finally { await browser.close(); }
console.log(failed ? `datasafe: не пройшло ${failed}` : 'datasafe: дані не губляться — OK');
process.exit(failed ? 1 : 0);
