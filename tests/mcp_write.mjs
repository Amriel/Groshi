// Claude пише в «Гроші»: кошториси, рахунки, оплачено/не оплачено.
//
// Два боки однієї черги (mcp/write.js → <тека>/inbox/ → src-tauri/src/inbox.rs
// → подія inbox → INBOX_OPS у desktop/build_desktop.py):
// 1) MCP-сервер: інструменти запису є лише з GROSHI_WRITE=1 і ніколи разом із
//    GROSHI_PSEUDO=1 (Порадник читає неперевірений текст із банку); команда
//    лягає файлом у inbox/, відповідь апки повертається Claude; без апки —
//    «поставлено в чергу», а не зависання.
// 2) Апка: команди застосовуються тими самими функціями, що й кнопки,
//    неперевірене введення відхиляється БЕЗ змін у даних (номер рахунку теж
//    не згорає), повтор того самого id не дублює, журнал проєкту каже «Claude».
// Лише штучні дані; тимчасова тека — у .test-artifacts/.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import fs from 'node:fs';
import path from 'node:path';
import {openDesktop} from './helpers/desktop-boot.mjs';

const require = createRequire(import.meta.url);
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const art = path.join(root, '.test-artifacts', 'mcp_write');
fs.rmSync(art, {recursive: true, force: true});
fs.mkdirSync(art, {recursive: true});

/* ───────────── 1. MCP-сервер ───────────── */

function server(env) {
  const p = spawn(process.execPath, [path.join(root, 'mcp', 'groshi-mcp.js')], {
    env: {...process.env, GROSHI_WRITE: '', GROSHI_PSEUDO: '', ...env, GROSHI_DIR: art},
    stdio: ['pipe', 'pipe', 'inherit']});
  let buf = '', id = 0;
  const wait = new Map();
  p.stdout.on('data', d => {
    buf += d;
    let i;
    while ((i = buf.indexOf('\n')) >= 0) {
      const line = buf.slice(0, i); buf = buf.slice(i + 1);
      if (!line.trim()) continue;
      const m = JSON.parse(line);
      wait.get(m.id)?.(m); wait.delete(m.id);
    }
  });
  const rpc = (method, params) => new Promise(res => {
    const n = ++id; wait.set(n, res);
    p.stdin.write(JSON.stringify({jsonrpc: '2.0', id: n, method, params}) + '\n');
  });
  return {
    async tools() { await rpc('initialize', {}); return (await rpc('tools/list')).result.tools.map(t => t.name); },
    async call(name, args) { const r = (await rpc('tools/call', {name, arguments: args})).result; return {text: r.content[0].text, err: !!r.isError}; },
    stop() { p.kill(); },
  };
}

fs.writeFileSync(path.join(art, 'state.json'), JSON.stringify({
  projects: [{id: 'p1', client: 'Клієнт А', name: 'Лендінг', status: 'active', rate: 300, tax: 6, usd: 41.5,
    rows: [{id: 'r1', task: 'Дизайн', type: 'Art', rate: 300, days: 2, ot: 0, ind: 0, note: ''}]}],
  invcLog: [{no: 'INV-2099-001', pj: 'p1', date: '2099-01-01', client: 'A LTD', total: 636, ccy: 'USD', paid: null}],
  clientsDB: {'Клієнт А': {name: 'A LTD'}},
}));

const WRITE = ['estimates', 'estimate_create', 'estimate_add_rows', 'estimate_set_rows', 'project_status', 'invoice_create', 'invoice_paid'];
for (const [env, want] of [[{}, false], [{GROSHI_WRITE: '1'}, true], [{GROSHI_WRITE: '1', GROSHI_PSEUDO: '1'}, false], [{GROSHI_WRITE: 'true'}, false]]) {
  const s = server(env);
  const names = await s.tools();
  s.stop();
  for (const w of WRITE) assert.equal(names.includes(w), want, `${JSON.stringify(env)}: ${w}`);
  assert.equal(names.length, want ? 12 + WRITE.length : 12, `${JSON.stringify(env)}: кількість інструментів`);
}

{
  const s = server({GROSHI_WRITE: '1', GROSHI_WRITE_WAIT_MS: '4000'});
  await s.tools();
  const est = await s.call('estimates', {});
  assert.match(est.text, /\[p1\] Клієнт А · Лендінг — в роботі; \$600 чисті \/ \$636/, 'estimates: суми');
  assert.match(est.text, /INV-2099-001 від 2099-01-01: 636 USD — очікує оплати/, 'estimates: рахунки');

  // «Апка»: забирає команду, як inbox.rs, і відповідає. Перевіряємо формат файла.
  const inbox = path.join(art, 'inbox');
  let seen = null;
  const fake = setInterval(() => {
    for (const f of fs.existsSync(inbox) ? fs.readdirSync(inbox) : []) {
      if (!/^[0-9a-z-]+\.json$/.test(f) || f.endsWith('.result.json')) continue;
      seen = JSON.parse(fs.readFileSync(path.join(inbox, f), 'utf8'));
      fs.unlinkSync(path.join(inbox, f));
      const ok = seen.op === 'estimate_create';
      fs.writeFileSync(path.join(inbox, f.replace('.json', '.result.json')), JSON.stringify({ok, msg: ok ? 'створено' : 'не можна'}));
    }
  }, 50);
  const ok = await s.call('estimate_create', {client: 'Клієнт А', name: 'Q1'});
  assert.deepEqual(ok, {text: 'створено', err: false}, 'відповідь апки доходить до Claude');
  assert.equal(seen.v, 1); assert.equal(seen.by, 'claude'); assert.deepEqual(seen.args, {client: 'Клієнт А', name: 'Q1'});
  const no = await s.call('invoice_paid', {invoice: 'X', paid: true});
  assert.deepEqual(no, {text: 'Не застосовано: не можна', err: true}, 'відмова апки — помилка інструмента');
  clearInterval(fake);
  assert.deepEqual(fs.readdirSync(inbox), [], 'відповіді прибрано');
  s.stop();
}
{
  // Апка не запущена: команду відкликано, Claude чує «нічого не змінено» —
  // і його повтор пізніше не задвоїть кошторис.
  const s = server({GROSHI_WRITE: '1', GROSHI_WRITE_WAIT_MS: '400'});
  await s.tools();
  const q = await s.call('project_status', {project: 'p1', status: 'done'});
  assert.equal(q.err, true); assert.match(q.text, /не запущена.*нічого не змінено/, q.text);
  assert.deepEqual(fs.readdirSync(path.join(art, 'inbox')), [], 'відкликана команда не лишилась у черзі');

  // Апка забрала команду, але відповіла пізно: сервер чекає далі, а не відкликає.
  const inbox = path.join(art, 'inbox');
  const late = setInterval(() => {
    for (const f of fs.readdirSync(inbox)) {
      if (!/^[0-9a-z-]+\.json$/.test(f)) continue;
      const taken = path.join(inbox, f.replace('.json', '.taken'));
      fs.renameSync(path.join(inbox, f), taken);
      setTimeout(() => { fs.unlinkSync(taken); fs.writeFileSync(path.join(inbox, f.replace('.json', '.result.json')), JSON.stringify({ok: true, msg: 'пізно, але так'})); }, 600);
    }
  }, 50);
  const l = await s.call('project_status', {project: 'p1', status: 'done'});
  clearInterval(late);
  assert.deepEqual(l, {text: 'пізно, але так', err: false}, 'забрану команду дочекались');
  s.stop();
}

/* ───────────── 2. Апка застосовує ───────────── */

const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const browser = await chromium.launch({executablePath: process.env.CHROMIUM || undefined});
try {
  const row = {id: 'r1', task: 'Дизайн', type: 'Art', rate: 300, days: 2, ot: 0, ind: 0, note: ''};
  const {ctx, page, errors} = await openDesktop(browser, {width: 1400, state: {
    projects: [
      // p1 — останній проєкт «Клієнта А»: з нього новий кошторис бере ставку, податок і курс.
      {id: 'p3', client: 'Клієнт А', name: 'Лого', status: 'active', rate: 300, tax: 0, usd: 0, rows: [row]},
      {id: 'p2', client: 'Без реквізитів', name: 'Лого', status: 'active', rate: 300, tax: 0, usd: 41.5, rows: [row]},
      {id: 'p1', client: 'Клієнт А', name: 'Лендінг', status: 'active', rate: 400, tax: 6, usd: 41.5, rows: [row]},
    ],
    invcLog: [], invSeq: {},
    clientsDB: {'Клієнт А': {name: 'A LTD', reg: '123', addr: 'Street 1', agr: 'A-1', agrd: '2099-01-01', ccy: 'USD', fmt: 'Інвойс, англійською'}},
    bizProfiles: [{label: 'ФОП', name: 'Тест Тестович', addr: 'Київ', iban: 'UA00', swift: 'X', bank: 'Банк', tax: '0', email: '', phone: ''}],
  }});

  let n = 0;
  const send = async (op, args, id) => {
    id = id || `${Date.now()}-${(++n).toString(16).padStart(4, '0')}`;
    const before = await page.evaluate(() => (window.__inboxResults || []).length);
    await page.evaluate(([id, op, args]) => window.__listeners.inbox({payload: [{id, cmd: {v: 1, id, op, args}}]}), [id, op, args]);
    await page.waitForFunction(b => (window.__inboxResults || []).length > b, before);
    const r = await page.evaluate(() => window.__inboxResults.at(-1));
    assert.equal(r.id, id);
    return r.result;
  };
  const snap = () => page.evaluate(() => JSON.stringify([PROJ, INVCLOG, CLIENTS, store.get('invSeq', {})]));

  // Неперевірене введення: відмова з поясненням і жодних змін.
  const s0 = await snap();
  for (const [op, args, why] of [
    ['drop_tables', {}, /Невідома команда/],
    ['estimate_create', {client: 'X', name: 'Y', rows: [{task: 'a', days: -1}]}, /days.*від 0/],
    ['estimate_create', {client: 'X', name: 'Y', rows: [{task: 'a', days: '3'}]}, /days.*числом/],
    ['estimate_create', {client: 'X', name: 'Y', rows: [{task: 'a', type: 'Хакінг'}]}, /невідомий тип/],
    ['estimate_create', {client: 'X', name: 'Y', rate: 1e9}, /rate/],
    ['estimate_create', {client: 'X'}, /name/],
    ['estimate_add_rows', {project: 'нема', rows: [{task: 'a'}]}, /Проєкту «нема» немає/],
    ['estimate_add_rows', {project: 'Лого', rows: [{task: 'a'}]}, /неоднозначна/],
    ['estimate_set_rows', {project: 'p1', rows: []}, /хоча б один рядок/],
    ['estimate_set_rows', {project: 'p1', rows: [{task: 'ok', days: 1}, {task: '', days: 1}]}, /task/],
    ['project_status', {project: 'p1', status: 'deleted'}, /status/],
    ['project_status', {project: 'p1', status: 'paid', date: '2099-02-30'}, /дата/],
    ['invoice_create', {project: 'p2'}, /Немає реквізитів клієнта/],
    ['invoice_create', {project: 'p3', ccy: 'UAH'}, /курс ₴/],
    ['invoice_create', {project: 'p1', format: 'PDF'}, /format/],
    ['invoice_paid', {invoice: 'INV-0000-000', paid: true}, /немає/],
  ]) {
    const r = await send(op, args);
    assert.equal(r.ok, false, `${op} ${JSON.stringify(args)} мав бути відхилений`);
    assert.match(r.msg, why, `${op}: ${r.msg}`);
  }
  assert.equal(await snap(), s0, 'відхилені команди нічого не змінили (і номер рахунку не згорів)');

  // Типовий кошторис: 14 днів по $440 (штучні цифри).
  let r = await send('estimate_create', {client: 'Клієнт А', name: 'Q9_Test',
    rows: [{task: 'Brand <img src=x onerror=alert(1)>', type: 'art', days: 14, rate: 440}]});
  assert.equal(r.ok, true, r.msg);
  assert.match(r.msg, /\$6\s160 чисті \/ \$6\s530 з податком/, r.msg);
  const pid = r.msg.match(/id (p\d+)/)[1];
  const p = await page.evaluate(id => PROJ.find(p => p.id === id), pid);
  assert.deepEqual([p.rate, p.tax, p.usd, p.status], [400, 6, 41.5, 'active'], 'ставка/податок/курс — з останнього проєкту клієнта');
  assert.equal(p.rows[0].type, 'Art', 'тип нормалізовано до ключа');
  assert.match(p.log.at(-1).txt, /^Claude: проєкт створено/);
  await page.evaluate(() => go('projects'));
  assert.equal(await page.$('img[onerror]'), null, 'назва з розміткою не стала розміткою');

  r = await send('estimate_add_rows', {project: 'q9_test', rows: [{task: 'Підписки', ind: 50, type: 'AI Fee'}, {task: 'Макети', unit: 'u', days: 3, rate: 100, ot: 9}]});
  assert.equal(r.ok, true, r.msg);
  const rows = await page.evaluate(id => PROJ.find(p => p.id === id).rows, pid);
  assert.equal(rows.length, 3); assert.equal(rows[1].rate, 400, 'ставка рядка — зі ставки проєкту');
  assert.equal(rows[2].ot, 0, 'поштучний рядок без овертайму'); assert.equal(rows[2].unit, 'u');

  // Рахунок: номер дає апка, реквізити — з клієнта, проєкт чекає оплати.
  r = await send('invoice_create', {project: pid, date: '2099-03-01'});
  assert.equal(r.ok, true, r.msg);
  const yr = new Date().getFullYear();
  const no1 = `INV-${yr}-001`;
  assert.match(r.msg, new RegExp(`${no1} від 2099-03-01 на 6\\s?510,00 USD для A LTD`), r.msg);
  let inv = await page.evaluate(() => INVCLOG[0]);
  assert.deepEqual([inv.no, inv.pj, inv.client, inv.total, inv.ccy, inv.lang, inv.paid], [no1, pid, 'A LTD', 6510, 'USD', 'en', null]);
  assert.equal(await page.evaluate(id => PROJ.find(p => p.id === id).status, pid), 'done');
  assert.deepEqual(await page.evaluate(() => window.__savedPdf), [`${no1}.pdf`], 'файл рахунку збережено');
  assert.match(r.msg, new RegExp(`Файл на компʼютері: synthetic/${no1}\\.pdf$`), 'відповідь називає справжній файл');

  // Другий рахунок без явного рішення — відмова; з replace_unpaid — заміна.
  r = await send('invoice_create', {project: pid});
  assert.equal(r.ok, false); assert.match(r.msg, /replace_unpaid/);
  // Як на macOS: PDF не вийшов → .html через save_text, і відповідь так і каже.
  await page.evaluate(() => { window.__pdfFail = true; });
  r = await send('invoice_create', {project: pid, prices: 'with_tax', replace_unpaid: true});
  assert.equal(r.ok, true, r.msg);
  assert.match(r.msg, new RegExp(`Файл на компʼютері: synthetic/INV-\\d{4}-002\\.html$`), r.msg);
  assert.deepEqual(await page.evaluate(() => window.__savedText), [`INV-${new Date().getFullYear()}-002.html`]);
  const no2 = `INV-${yr}-002`;
  assert.match(r.msg, new RegExp(`Замінено: ${no1}`));
  inv = await page.evaluate(() => INVCLOG.slice(0, 2));
  assert.equal(inv[0].no, no2); assert.equal(inv[0].total, 6900.6, 'з податком 6%');
  assert.equal(inv[1].void.by, no2, 'старий не рахується');

  // Оплачено → проєкт оплачено; зняти → знову чекає.
  r = await send('invoice_paid', {invoice: no2.toLowerCase(), paid: true, date: '2099-03-10'});
  assert.equal(r.ok, true, r.msg);
  let st = await page.evaluate(id => { const p = PROJ.find(p => p.id === id); return [p.status, p.paidAt, INVCLOG[0].paid]; }, pid);
  assert.deepEqual(st, ['paid', '2099-03-10', {date: '2099-03-10', auto: false}]);
  r = await send('invoice_paid', {invoice: no2, paid: false});
  assert.equal(r.ok, true, r.msg);
  st = await page.evaluate(id => [PROJ.find(p => p.id === id).status, INVCLOG[0].paid], pid);
  assert.deepEqual(st, ['done', null]);

  // Переробка прорахунку: усі рядки замінено, старі — у журналі; рахунок на стару суму названо.
  r = await send('estimate_set_rows', {project: pid, rows: [
    {task: 'Препродакшн', type: 'Other', days: 1, rate: 440},
    {task: 'Арт-дирекшн', type: 'Art', days: 5, rate: 440, note: '2 кола правок включено'}]});
  assert.equal(r.ok, true, r.msg);
  assert.match(r.msg, /тепер 2 рядк\.: \$2\s640 чисті .*\(було \$6\s510 чисті/, r.msg);
  assert.match(r.msg, new RegExp(`рахунок ${no2} лишився на стару суму`), 'живий рахунок названо');
  const after = await page.evaluate(id => PROJ.find(p => p.id === id), pid);
  assert.deepEqual(after.rows.map(x => [x.task, x.days, x.rate, x.note]),
    [['Препродакшн', 1, 440, ''], ['Арт-дирекшн', 5, 440, '2 кола правок включено']]);
  assert.match(after.log.at(-1).txt, /^Claude: рядки замінено \(2\)\. Було: Brand <img[^;]*14 дн\. × \$440; Підписки \[AI Fee\] 0 дн\. × \$400 \+ \$50; Макети \[Other\] 3 од\. × \$100/,
    'старі рядки повністю в журналі');

  // Стан без рахунку.
  r = await send('project_status', {project: 'p2', status: 'paid', date: '2099-04-01'});
  assert.equal(r.ok, true, r.msg);
  assert.deepEqual(await page.evaluate(() => { const p = PROJ.find(p => p.id === 'p2'); return [p.status, p.paidAt]; }), ['paid', '2099-04-01']);

  // Повтор того самого id (апка впала між застосуванням і відповіддю) не дублює.
  const id = `${Date.now()}-dup0`;
  await send('estimate_create', {client: 'Клієнт Б', name: 'Раз'}, id);
  const count = await page.evaluate(() => PROJ.length);
  r = await send('estimate_create', {client: 'Клієнт Б', name: 'Раз'}, id);
  assert.equal(r.ok, true); assert.match(r.msg, /Уже застосовано/);
  assert.equal(await page.evaluate(() => PROJ.length), count, 'повтор не створив другий проєкт');

  // Збережено на диск (через store → state_set), журнал каже, хто змінив.
  await page.waitForTimeout(600);
  const log = await page.evaluate(id => PROJ.find(p => p.id === id).log.map(l => l.txt), pid);
  assert.ok(log.filter(t => t.startsWith('Claude: ')).length >= 5, log.join(' | '));
  assert.deepEqual(errors, []);
  assert.deepEqual(await page.evaluate(() => window.__unexpectedCommands), []);
  await ctx.close();
} finally {
  await browser.close();
}
console.log('mcp_write: прапорець і Порадник, черга й відповідь, без апки — черга; кошторис, рядки, рахунок, заміна, оплачено/знято, стан, відмови без змін, повтор id — OK');
