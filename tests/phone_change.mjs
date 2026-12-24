// Зміни з телефона (десктопна збірка): вебвʼю застосовує команду тими самими
// функціями, що й кнопки, пише один раз і відповідає рівно раз.
//
// Головна вимога — «стан після команди = стан після тієї самої кнопки», тож
// кожна команда порівнюється з другою апкою, де те саме зроблено руками. Решта:
// відмови без змін, невдалий запис, повільний state_set, повтор номера,
// скасування, документ рахунку, чужий текст, Keychain-перемикач.
// Лише штучні дані; підміни phoneApply/phoneRefuse імітують чергу Rust.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import {openDesktop} from './helpers/desktop-boot.mjs';

const require = createRequire(import.meta.url);
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const art = path.join(root, '.test-artifacts', 'phone_change');
fs.rmSync(art, {recursive: true, force: true});
fs.mkdirSync(art, {recursive: true});

const YEAR = new Date().getFullYear();
const NO1 = `INV-${YEAR}-001`, NO2 = `INV-${YEAR}-002`, NO3 = `INV-${YEAR}-003`;
const IBAN = 'UA000000000000000000000000777';
const SIGN = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

const row = (id, extra = {}) => ({id, task: 'Дизайн', type: 'Art', rate: 300, days: 2, ot: 0, ind: 0, note: 'ескіз', ...extra});
const seed = () => ({
  projects: [
    {id: 'p1700000000001', client: 'Клієнт А', name: 'Лендінг', status: 'active', rate: 400, tax: 6, usd: 41.5,
      rows: [row('r1700000000001', {keep: 'поле, якого телефон не знає'}), row('r1700000000002', {task: 'Макети', unit: 'u', days: 3, ot: 9})]},
    {id: 'p1700000000002', client: 'Клієнт Б', name: 'Бренд', status: 'active', rate: 300, tax: 0, usd: 41.5,
      rows: [row('r1700000000003', {type: 't1700000000009'})]},
  ],
  projTypes: [{k: 'Art', n: 'Арт', c: '--s7'}, {k: 't1700000000009', n: 'Озвучка', c: '--s6', own: true}],
  invcLog: [], invSeq: {}, invcStSync: true,
  clientsDB: {'Клієнт А': {name: 'A LTD', reg: '12345678', addr: 'Street 1', agr: 'A-1', agrd: '2099-01-01',
    ccy: 'USD', fmt: 'Інвойс, англійською'}},
  bizProfiles: [{label: 'ФОП', name: 'Тест Тестович', addr: 'Київ', iban: IBAN, swift: 'X', bank: 'Банк', tax: '0', email: '', phone: ''}],
  bizSign: SIGN,
});

/* ── апка й «Rust» ── */
const browser = await chromium.launch({executablePath: process.env.CHROMIUM || undefined});
const apps = [];
async function open(state = seed(), opts = {}) {
  const app = await openDesktop(browser, {width: 1400, platform: 'MacIntel', state, ...opts});
  const {page} = app;
  await page.evaluate(() => {
    const D = window.__DESK__, clone = v => v === undefined ? v : JSON.parse(JSON.stringify(v));
    const ph = window.__ph = {answers: [], order: [], fail: false, slow: 0, during: null, after: null, live: new Set(), disk: null};
    ph.disk = clone(window.__BOOT__.state);
    const set = D.stateSet.bind(D);
    D.stateSet = async (k, v) => {
      const value = clone(v);
      ph.order.push('set:' + k);
      if (ph.slow) await new Promise(r => setTimeout(r, ph.slow));
      ph.disk[k] = value; ph.order.push('done:' + k);
      return set(k, clone(value));
    };
    /* Як Desk у Rust: команда чекає на одну відповідь, друга відкидається. */
    const answer = (n, what) => {
      if (!ph.live.delete(n)) return false;
      ph.answers.push({n, ...what});
      return true;
    };
    D.phoneApply = async (n, day, set, receipt, doc) => {
      const got = clone({day, set, receipt, doc: doc ?? null});
      ph.order.push('apply');
      await new Promise(r => setTimeout(r, 20));
      if (ph.during) { const f = ph.during; ph.during = null; f(); }
      if (ph.fail) { answer(n, {refused: 'not_saved', by: 'rust'}); throw 'Не вдалося записати state.json'; }
      if (!answer(n, {done: got})) throw 'Команда вже не чекає';
      Object.assign(ph.disk, got.set);
      /* Телефон уже має відповідь, а вебвʼю дізнається про запис пізніше. */
      if (ph.after) { const f = ph.after; ph.after = null; f(); await new Promise(r => setTimeout(r, 150)); }
    };
    D.phoneRefuse = async (n, code, why) => {
      if (!answer(n, {refused: code, why: why ?? null})) throw 'Команда вже не чекає';
    };
  });
  apps.push(app);
  app.n = 0;
  return app;
}
const hex = i => i.toString(16).padStart(32, '0');
let ids = 0;
/* Одна команда: відповідь мусить бути рівно одна. */
async function send(app, change, id = hex(++ids)) {
  const n = ++app.n;
  await app.page.evaluate(([n, id, change]) => {
    window.__ph.live.add(n);
    window.__listeners['phone-change']({payload: {n, id, change}});
  }, [n, id, change]);
  /* Не `evaluate(() => INBOX_Q)`: Chromium може прибрати обіцянку, на яку чекає
     лише інспектор, і проба падає, хоч команда завершилась. */
  await app.page.evaluate(n => { INBOX_Q.then(() => { window.__ph.idle = n; }); }, n);
  await app.page.waitForFunction(n => window.__ph.idle === n, n);
  const got = await app.page.evaluate(n => window.__ph.answers.filter(a => a.n === n), n);
  assert.equal(got.length, 1, `команда ${JSON.stringify(change).slice(0, 80)}: відповідей ${got.length}`);
  assert.equal(await app.page.evaluate(() => window.__ph.live.size), 0, 'жодна не лишилась без відповіді');
  return {...got[0], id};
}
const ok = async (app, change, id) => {
  const r = await send(app, change, id);
  assert.ok(r.done, `відмова ${r.refused} ${r.why}`);
  return r;
};
/* Усе, що команда може змінити, рядком — для «байт у байт». */
const memory = app => app.page.evaluate(() => JSON.stringify([PROJ, INVCLOG, CLIENTS, INVSEQ, [...PJ_FOLD],
  store.get('phoneDone', []), store.get('bizCur', null), SUBS_ON, [...SUBS_OFF], SUBS_MAN,
  TXCAT, RULES, TXNOTE, TXTAG, TXDEBT, DEBTM, RFN, MANUAL.map(phcBare), TX.map(t => t.id)]));
/* Лише ключі, які команда може змінити: апка сама дописує сторонні. */
const disk = app => app.page.evaluate(() => JSON.stringify(Object.fromEntries(
  ['projects', 'invcLog', 'clientsDB', 'invSeq', 'phoneDone', 'bizCur', 'projFold', 'subsOn', 'subsOff', 'subsMan',
    'txCats', 'rules', 'txNotes', 'txTags', 'txDebts', 'debtsMan', 'refunds', 'manualTx'].map(k => [k, window.__ph.disk[k]]))));
async function refused(app, change, code, why) {
  await app.page.waitForTimeout(500);                  // недописане від попередньої дії
  const before = [await memory(app), await disk(app)];
  const r = await send(app, change);
  assert.equal(r.refused, code, `${JSON.stringify(change).slice(0, 100)} → ${JSON.stringify(r)}`);
  if (why !== undefined) assert.equal(r.why, why);
  const after = [await memory(app), await disk(app)];
  for (const [i, x] of after.entries()) {
    let at = 0; while (at < x.length && x[at] === before[i][at]) at++;
    assert.ok(x === before[i], `відмова ${code} змінила ${['памʼять', 'диск'][i]}: …${before[i].slice(at - 80, at + 120)} ↔ …${x.slice(at - 80, at + 120)}`);
  }
  return r;
}
const mark = (app, id) => app.page.evaluate(id => pjMark(PROJ.find(p => p.id === id)), id);
const project = (app, id) => app.page.evaluate(id => JSON.parse(JSON.stringify(PROJ.find(p => p.id === id) ?? null)), id);
const invoices = app => app.page.evaluate(() => JSON.parse(JSON.stringify(INVCLOG)));
const today = app => app.page.evaluate(() => todayISO());

const P1 = 'p1700000000001', P2 = 'p1700000000002';
/* Кошторис таким, яким його надсилає телефон. */
async function draft(app, id, patch = {}) {
  const p = await project(app, id);
  return {project_save: {id, mark: await mark(app, id), client: null, name: null, rate: p.rate, tax: p.tax, usd: p.usd,
    rows: p.rows.map(r => ({id: r.id, task: null, kind: r.type, unit: r.unit === 'u' ? 'u' : 'd', rate: r.rate,
      days: r.days, ot: r.unit === 'u' ? 0 : r.ot, ind: r.ind, note: null})), ...patch}};
}
const newRow = (extra = {}) => ({id: null, task: 'Монтаж', kind: 'Art', unit: 'd', rate: 350.555, days: 1.5, ot: 0, ind: -20, note: null, ...extra});
async function invoiceCmd(app, id, extra = {}) {
  const live = await app.page.evaluate(id => INVCLOG.filter(x => x.pj === id && invcLive(x)).map(x => x.no), id);
  return {invoice_create: {project: id, mark: await mark(app, id), open: live, replace: false, no: NO1, date: '2099-03-01',
    profile: 'ФОП', cname: null, creg: null, caddr: null, agr: null, agrd: null, ccy: 'USD', eur: null,
    format: 'en', prices: 'net', ...extra}};
}

/* Порівняння «команда проти кнопки»: без журналу проєкту (там різні слова) і
   без номерів, що залежать від годинника. */
const comparable = app => app.page.evaluate(() => JSON.parse(JSON.stringify({
  projects: PROJ.map(p => ({...p, log: undefined, rows: p.rows.map(r => ({...r, id: /^r\d{13}_/.test(r.id) || /^r\d{13}$/.test(r.id) && r.id > 'r1700000000009' ? 'new' : r.id}))})),
  invoices: INVCLOG, clients: CLIENTS, seq: INVSEQ, bizCur: store.get('bizCur', null)})));

async function uiOpen(app, id) { await app.page.evaluate(id => { go('budget'); pjOpen(id); }, id); }
async function uiInvoice(app, id, fields = {}, pick = null) {
  await uiOpen(app, id);
  await app.page.locator('#pjInvoice').click();
  /* Вікно ставить курсор у перше поле з затримкою: інакше дата набиралась у номер. */
  await app.page.waitForFunction(() => document.activeElement?.id === 'mff0');
  for (const [i, v] of Object.entries(fields)) await app.page.locator('#mff' + i).fill(v);
  await app.page.locator('#modalYes').click();
  if (pick) await app.page.getByText(pick).click();
  await app.page.locator('#modal').waitFor({state: 'hidden'});
  await app.page.waitForTimeout(100);
}

const finish = async () => {
  for (const {page, errors, ctx} of apps) {
    assert.deepEqual(errors, []);
    assert.deepEqual(await page.evaluate(() => window.__unexpectedCommands), []);
    await ctx.close();
  }
  apps.length = 0;
};

try {
  /* ───── 1. кошторис: команда = поля на екрані ───── */
  {
    const phone = await open(), mac = await open();
    const cmd = await draft(phone, P1, {name: 'Лендінг 2', rate: 410.5, tax: 7, usd: 42.25});
    cmd.project_save.rows[0].task = 'Дизайн-система';
    cmd.project_save.rows[0].days = 4;
    cmd.project_save.rows[0].note = 'два кола';
    cmd.project_save.rows[1].rate = 111.115;
    const r = await ok(phone, cmd);
    await uiOpen(mac, P1);
    const set = async (sel, v) => { await mac.page.locator(sel).fill(String(v)); await mac.page.locator(sel).press('Tab'); };
    await set('#pjName', 'Лендінг 2'); await set('#pjRate', 410.5); await set('#pjTax', 7); await set('#pjUsd', 42.25);
    const cell = (r, f) => `#pjTable tr[data-r="${r}"] [data-f="${f}"]`;
    await set(cell('r1700000000001', 'task'), 'Дизайн-система');
    await set(cell('r1700000000001', 'days'), 4);
    await set(cell('r1700000000001', 'note'), 'два кола');
    await set(cell('r1700000000002', 'rate'), 111.115);
    assert.deepEqual(await comparable(phone), await comparable(mac), 'кошторис з телефона = руками на Mac');
    const p = await project(phone, P1);
    assert.equal(p.rows[0].keep, 'поле, якого телефон не знає', 'невідомі поля рядка збереглися');
    assert.equal(p.rows[1].ot, 9, 'схований овертайм одиниць не стерся');
    assert.equal(p.rows[1].rate, 111.115, 'числа не округлюються');
    assert.match(p.log.at(-1).txt, /^Телефон: кошторис змінено\. Було «Клієнт А · Лендінг».*Дизайн \[Art\] 2 дн\. × \$300 · ескіз; Макети \[Art\] 3 од\./,
      'старий кошторис — у журналі');
    const sums = await phone.page.evaluate(id => { const p = PROJ.find(x => x.id === id);
      return [pjMark(p), pjSum(p, pjUSD), pjSum(p, pjTax), pjSum(p, pjUAH)]; }, P1);
    assert.deepEqual([r.done.receipt.mark, r.done.receipt.usd, r.done.receipt.taxed, r.done.receipt.uah], sums);
    assert.equal(r.done.receipt.project, P1);
    assert.deepEqual(Object.keys(r.done.set).sort(), ['phoneDone', 'projects'], 'лише змінені ключі');
    assert.match(r.done.day, /^\d{4}-\d{2}-\d{2}$/);

    /* Новий рядок, порядок, прибраний рядок; тип, якого вже немає в переліку. */
    const c2 = await draft(phone, P1);
    c2.project_save.rows = [newRow(), c2.project_save.rows[1]];
    await ok(phone, c2);
    const after = await project(phone, P1);
    assert.match(after.rows[0].id, /^r\d{13}_0$/);
    assert.deepEqual([after.rows[0].rate, after.rows[0].ind, after.rows[0].note], [350.555, -20, '']);
    assert.equal(after.rows[1].id, 'r1700000000002');
    await phone.page.evaluate(() => { PJ_TYPES = PJ_TYPES.filter(t => t.k !== 't1700000000009'); });
    const kept = await draft(phone, P2);
    kept.project_save.rows[0].days = 5;
    await ok(phone, kept);
    assert.equal((await project(phone, P2)).rows[0].type, 't1700000000009', 'незмінений тип прийнято');
    await refused(phone, await draft(phone, P2, {rows: [newRow({kind: 'Хакінг'})]}), 'invalid', 'rows.kind');

    /* Відмови: кожна — без жодної зміни. */
    const stale = await draft(phone, P1, {rate: 1});
    stale.project_save.mark = '0123456789abcdef';
    await refused(phone, stale, 'changed');
    await refused(phone, await draft(phone, P1, {rows: [newRow({id: 'r999'})]}), 'changed');
    await refused(phone, {project_save: {...(await draft(phone, P1)).project_save, id: 'p404'}}, 'missing');
    await refused(phone, await draft(phone, P1, {rate: -1}), 'invalid', 'rate');
    await refused(phone, await draft(phone, P1, {rows: []}), 'invalid', 'rows');
    await refused(phone, {drop_all: {}}, 'invalid', 'kind');

    /* Набране, але ще не прийняте поле Mac входить у відбиток. */
    await uiOpen(phone, P1);
    const cmd3 = await draft(phone, P1, {tax: 9});
    await phone.page.locator('#pjRate').click();
    await phone.page.locator('#pjRate').fill('999');
    await refused(phone, cmd3, 'changed');
    assert.equal(await phone.page.locator('#pjRate').inputValue(), '999', 'набране лишилось');
    await finish();
  }

  /* ───── 2. новий проєкт, стан і оплата ───── */
  {
    const phone = await open(), mac = await open();
    const r = await ok(phone, {project_save: {id: null, mark: null, client: 'Клієнт <b>В</b>', name: '<img src=x onerror=alert(1)>',
      rate: 300, tax: 6, usd: 41.5, rows: [newRow({task: '<img src=y onerror=alert(2)>', note: '<i>x</i>'})]}});
    const id = r.done.receipt.project;
    assert.match(id, /^p\d{13}$/);
    const n = await project(phone, id);
    assert.deepEqual([n.status, n.rows.length, n.name], ['active', 1, '<img src=x onerror=alert(1)>']);
    assert.match(n.log.at(-1).txt, /^Телефон: проєкт створено/);
    await phone.page.evaluate(() => go('budget'));
    await uiOpen(phone, id);
    assert.equal(await phone.page.locator('img[onerror]').count(), 0, 'розмітка в назві — текст');
    await phone.page.evaluate(() => go2set('phone'));
    assert.equal(await phone.page.locator('#phoneLog img, #phoneLog b:not(.setrn)').count(), 0);
    assert.match(await phone.page.locator('#phoneLog').textContent(), /<img src=x onerror=alert\(1\)>/);

    const date = await today(mac);
    await ok(phone, {project_status: {id: P2, was: 'active', to: 'paid', date}});
    await uiOpen(mac, P2);
    await mac.page.evaluate(() => { const s = document.getElementById('pjStatus'); s.value = 'paid'; s.dispatchEvent(new Event('change')); });
    const only = async app => (await comparable(app)).projects.find(p => p.id === P2);
    assert.deepEqual(await only(phone), await only(mac), 'стан з телефона = селект на Mac');
    await refused(phone, {project_status: {id: P2, was: 'active', to: 'done', date: null}}, 'changed');
    await refused(phone, {project_status: {id: 'p404', was: 'active', to: 'done', date: null}}, 'missing');

    /* Оплата: спочатку той самий рахунок з обох боків. */
    for (const app of [phone, mac]) {
      await app.page.evaluate(([NO1, P1]) => { INVCLOG.unshift({no: NO1, pj: P1, date: '2099-03-01', client: 'A LTD', total: 100, ccy: 'USD', paid: null, lang: 'en', biz: 'ФОП'});
        store.set('invcLog', INVCLOG); PROJ.find(p => p.id === P1).status = 'done'; pjSave(); }, [NO1, P1]);
    }
    await ok(phone, {invoice_paid: {no: NO1, was: null, to: date}});
    await mac.page.evaluate(() => { go('budget'); pjBack(); });
    await mac.page.locator('#invcLogList [data-ipay]').click();
    const paidView = async app => { const c = await comparable(app); return [c.invoices, c.projects.find(p => p.id === P1)]; };
    assert.deepEqual(await paidView(phone), await paidView(mac), 'оплата з телефона = «Оплачено» на Mac');
    await refused(phone, {invoice_paid: {no: NO1, was: null, to: date}}, 'changed');
    await refused(phone, {invoice_paid: {no: 'нема', was: null, to: date}}, 'missing');
    await ok(phone, {invoice_paid: {no: NO1, was: date, to: null}});
    await mac.page.locator('#invcLogList [data-iunpay]').click();
    assert.deepEqual(await paidView(phone), await paidView(mac), 'знята оплата = ↺ на Mac');
    await finish();
  }

  /* ───── 3. рахунок: команда = вікно рахунку ───── */
  {
    const phone = await open(), mac = await open();
    const r = await ok(phone, await invoiceCmd(phone, P1));
    await uiInvoice(mac, P1, {1: '2099-03-01'});
    assert.deepEqual(await comparable(phone), await comparable(mac), 'рахунок з телефона = вікно Mac (журнал, src, клієнт, номер, стан)');
    const inv = (await invoices(phone))[0];
    assert.equal(inv.no, NO1);
    assert.equal(inv.src.prof.iban, IBAN);
    assert.ok(!JSON.stringify(inv.src).includes('iVBOR'), 'картинки підпису в src немає');
    assert.match(inv.src.sign, /^[0-9a-f]{16}$/);
    assert.deepEqual([r.done.receipt.invoice, r.done.receipt.total, r.done.receipt.ccy, r.done.receipt.project], [NO1, inv.total, 'USD', P1]);
    assert.ok(r.done.doc.includes(IBAN) && r.done.doc.includes(NO1), 'документ у відповіді');
    assert.deepEqual(Object.keys(r.done.set).sort(), ['bizCur', 'invSeq', 'invcLog', 'phoneDone', 'projects', 'clientsDB'].sort().filter(k => r.done.set[k] !== undefined));
    assert.deepEqual(await phone.page.evaluate(() => window.__savedPdf), [`${NO1}.pdf`], 'файл у «Завантаження» Mac');

    /* Повтор номера: та сама квитанція й документ, другого рахунку немає. */
    const again = await ok(phone, await invoiceCmd(phone, P1), r.id);
    assert.deepEqual([again.done.set, again.done.receipt, again.done.doc], [{}, r.done.receipt, r.done.doc]);
    assert.equal((await invoices(phone)).length, 1);
    const doc = await ok(phone, {invoice_doc: {no: NO1}});
    assert.equal(doc.done.doc, r.done.doc, 'invoice_doc складає той самий документ');
    assert.deepEqual(doc.done.set, {});
    await refused(phone, {invoice_doc: {no: 'INV-0'}}, 'missing');

    /* Прапорець doc у знімку й відсутність src у ньому. */
    const snapshot = await phone.page.evaluate(() => phoneData());
    assert.equal(snapshot.invoices.find(x => x.no === NO1).doc, true);
    assert.ok(!JSON.stringify(snapshot).includes(IBAN), 'IBAN у знімок не йде');
    assert.ok(!('src' in snapshot.invoices[0]));

    /* Той самий src у MCP не видно. */
    await phone.page.waitForTimeout(600);
    fs.writeFileSync(path.join(art, 'state.json'), await phone.page.evaluate(() => JSON.stringify(window.__ph.disk)));
    const mcp = spawnSync(process.execPath, ['-e', `const {T}=require(${JSON.stringify(path.join(root, 'mcp', 'tools.js'))});
      console.log(Object.values(T).map(t => { try { return t.run({}); } catch (e) { return ''; } }).join(' '))`], {env: {...process.env, GROSHI_DIR: art}, encoding: 'utf8', timeout: 30000});
    assert.equal(mcp.status, 0, mcp.stderr);
    assert.ok(mcp.stdout.includes(NO1), 'рахунок у MCP видно');
    assert.ok(!mcp.stdout.includes(IBAN) && !mcp.stdout.includes('Street 1'), 'а src — ні');

    /* Відмови рахунку. */
    await refused(phone, await invoiceCmd(phone, P1), 'number_taken', NO2);
    await refused(phone, await invoiceCmd(phone, P1, {no: NO2, open: []}), 'changed');
    await refused(phone, await invoiceCmd(phone, P1, {no: NO2, mark: '0123456789abcdef'}), 'changed');
    await refused(phone, await invoiceCmd(phone, P1, {no: NO2, profile: 'Чужий'}), 'invalid', 'profile');
    await refused(phone, await invoiceCmd(phone, P2, {no: NO2}), 'invalid', 'cname');
    /* Два мої профілі з однією назвою: чий IBAN — невідомо. */
    await phone.page.evaluate(() => { BIZPROF.push({...BIZPROF[0], iban: 'UA00'}); });
    await refused(phone, await invoiceCmd(phone, P1, {no: NO2}), 'invalid', 'profile');
    await phone.page.evaluate(() => { BIZPROF.pop(); });
    /* Задовгий номер не заводить лічильник за межу точних чисел. */
    assert.deepEqual(await phone.page.evaluate(() => { const seq = {2026: 4};
      invcBump('INV-2026-9007199254740992', seq); const kept = {...seq}; invcBump('INV-2026-000012', seq);
      return [kept, seq]; }), [{2026: 4}, {2026: 12}]);
    await refused(phone, await invoiceCmd(phone, P1, {no: NO2, ccy: 'EUR', eur: 0.93}), 'changed');
    await refused(phone, await invoiceCmd(phone, P1, {no: NO2, format: 'pdf'}), 'invalid', 'format');
    await phone.page.evaluate(id => { PROJ.find(p => p.id === id).usd = 0; }, P1);
    await refused(phone, await invoiceCmd(phone, P1, {no: NO2, ccy: 'UAH'}), 'invalid', 'usd');
    await phone.page.evaluate(id => { PROJ.find(p => p.id === id).usd = 41.5; }, P1);

    /* Євро за курсом команди; замаскований (null) код клієнта не міняється; заміна. */
    await ok(phone, await invoiceCmd(phone, P1, {no: NO2, replace: true, ccy: 'EUR', eur: 0.89, caddr: 'Street 2'}));
    const [b, a] = await invoices(phone);
    assert.deepEqual([b.no, b.src.eur, b.src.r.eur, a.void.by], [NO2, 0.89, 0.89, NO2]);
    const expected = await phone.page.evaluate(id => invcRows(PROJ.find(p => p.id === id), a => a, 0.89, 'EUR').reduce((s, x) => s + x.amount, 0), P1);
    assert.equal(b.total, Math.round(expected * 100) / 100);
    const client = await phone.page.evaluate(() => CLIENTS['Клієнт А']);
    assert.deepEqual([client.reg, client.addr], ['12345678', 'Street 2']);
    /* Заміна кнопкою дає той самий стан. */
    await uiInvoice(mac, P1, {1: '2099-03-01', 5: 'EUR', 6: 'Street 2'}, 'Це правка: замінити старий');
    const strip = async app => { const c = await comparable(app);
      c.invoices.forEach(x => { x.src.eur = x.src.r.eur = 0; x.total = x.no === NO2 ? 0 : x.total; }); return c; };
    assert.deepEqual(await strip(phone), await strip(mac), 'заміна з телефона = «Це правка» на Mac');

    /* Підпис змінили — старі документи не складаються, прапорець знято. */
    await phone.page.evaluate(() => { BIZSIGN = null; });
    await refused(phone, {invoice_doc: {no: NO2}}, 'missing');
    assert.equal((await phone.page.evaluate(() => phoneData())).invoices.find(x => x.no === NO2).doc, false);
    /* Завеликий документ: рахунок є, файла у відповіді нема. */
    await phone.page.evaluate(s => { BIZSIGN = 'data:image/png;base64,' + 'A'.repeat(2.2e6); }, SIGN);
    const big = await ok(phone, await invoiceCmd(phone, P1, {no: NO3}));
    assert.equal(big.done.doc, null);
    assert.equal((await invoices(phone))[0].no, NO3);
    await finish();
  }

  /* ───── 4. невдалий запис, паралельна правка, повільний state_set ───── */
  {
    const phone = await open();
    await phone.page.waitForTimeout(600);
    for (const make of [
      async () => draft(phone, P1, {rate: 500}),
      async () => ({project_status: {id: P1, was: 'active', to: 'done', date: null}}),
      async () => invoiceCmd(phone, P1),
    ]) {
      const cmd = await make();
      const before = [await memory(phone), await disk(phone)];
      await phone.page.evaluate(() => { window.__ph.fail = true; });
      const r = await send(phone, cmd);
      assert.equal(r.refused, 'not_saved');
      await phone.page.waitForTimeout(600);
      assert.deepEqual([await memory(phone), await disk(phone)], before, 'стан байт у байт як був');
      assert.deepEqual(await phone.page.evaluate(() => window.__savedPdf || []), [], 'файла без запису немає');
    }
    /* Правка Mac посеред невдалого запису ціла. */
    const cmd = await invoiceCmd(phone, P1);
    await phone.page.evaluate(([P1, P2]) => { window.__ph.during = () => {
      PROJ.find(p => p.id === P2).name = 'Правка Mac';
      PROJ.find(p => p.id === P1).rows[0].note = 'Mac'; pjSave(); }; }, [P1, P2]);
    assert.equal((await send(phone, cmd)).refused, 'not_saved');
    await phone.page.waitForTimeout(600);
    assert.equal((await project(phone, P2)).name, 'Правка Mac');
    assert.equal((await project(phone, P1)).rows[0].note, 'Mac');
    assert.equal((await invoices(phone)).length, 0);
    assert.match(await disk(phone), /Правка Mac/, 'і вона на диску');
    /* Те саме при вдалому записі: обидві зміни разом, на диску теж. */
    await phone.page.evaluate(() => { window.__ph.fail = false; });
    const next = await invoiceCmd(phone, P1);
    await phone.page.evaluate(P2 => { window.__ph.during = () => { PROJ.find(p => p.id === P2).name = 'Ще правка'; pjSave(); }; }, P2);
    await ok(phone, next);
    await phone.page.waitForTimeout(600);
    const d = JSON.parse(await disk(phone));
    assert.equal(d.projects.find(p => p.id === P2).name, 'Ще правка');
    assert.equal(d.projects.find(p => p.id === P1).status, 'done');
    assert.equal(d.invcLog[0].no, NO1);

    /* Mac відповідає телефонові одразу після диска, і прохання знімка випереджає
       кінець phoneApply: у знімку все одно вже нове. Невдалий запис знімка не тримає. */
    for (const [fail, days] of [[false, 7], [true, 8]]) {
      const cmd = await draft(phone, P1, {});
      cmd.project_save.rows[0].days = days;
      await phone.page.evaluate(fail => { window.__phoneAnswers = []; window.__ph.fail = fail;
        window.__ph[fail ? 'during' : 'after'] = () => window.__listeners['phone-pull']({payload: {n: 900}}); }, fail);
      await send(phone, cmd);
      await phone.page.waitForFunction(() => window.__phoneAnswers.length > 0);
      const [got] = await phone.page.evaluate(() => window.__phoneAnswers);
      assert.ok(got.json, 'знімок складено: ' + got.why);
      assert.equal(JSON.parse(got.json).projects.find(p => p.id === P1).rows[0].days, 7);
    }
    await phone.page.evaluate(() => { window.__ph.fail = false; });

    /* Повільний state_set (недописана правка Mac) не лягає після state_apply. */
    await phone.page.evaluate(P2 => { window.__ph.slow = 700; window.__ph.order.length = 0;
      PROJ.find(p => p.id === P2).name = 'Недописане'; pjSave(); }, P2);
    const c = await draft(phone, P1, {rate: 555});
    await ok(phone, c);
    await phone.page.waitForTimeout(1500);
    const order = await phone.page.evaluate(() => window.__ph.order);
    const at = order.indexOf('apply');
    assert.ok(order.slice(0, at).includes('done:projects'), 'до запису команди старий state_set долетів: ' + order.join(' '));
    assert.equal(order.slice(at).filter(x => x === 'set:projects').length, 0, 'після apply projects старим не переписано: ' + order.join(' '));
    assert.equal(JSON.parse(await disk(phone)).projects.find(p => p.id === P1).rate, 555);
    await finish();
  }

  /* ───── 5. не вдається записати вже незаписане — нічого не міняємо ───── */
  {
    const phone = await open();
    await phone.page.evaluate(P2 => {
      window.__DESK__.stateSet = async () => { throw new Error('диск повний'); };
      PROJ.find(p => p.id === P2).name = 'x'; pjSave(); }, P2);
    const before = await memory(phone);
    const r = await send(phone, {project_status: {id: P1, was: 'active', to: 'done', date: null}});
    assert.equal(r.refused, 'not_saved');
    assert.equal(await memory(phone), before);
    await finish();
  }

  /* ───── 6. скасування ───── */
  {
    const phone = await open();
    const date = await today(phone);
    const core = async () => {
      const c = await comparable(phone);
      return {projects: c.projects, clients: c.clients};
    };
    const undo = id => ok(phone, {undo: {of: id}});
    const before = await core();

    const edit = await ok(phone, await draft(phone, P1, {name: 'Інша', rate: 1}));
    await undo(edit.id);
    assert.deepEqual(await core(), before, 'кошторис повернуто');
    await refused(phone, {undo: {of: edit.id}}, 'changed');

    const made = await ok(phone, {project_save: {id: null, mark: null, client: 'Клієнт Г', name: 'Новий', rate: 1, tax: 0, usd: 1, rows: []}});
    await undo(made.id);
    assert.deepEqual(await core(), before, 'новий проєкт прибрано');

    const status = await ok(phone, {project_status: {id: P1, was: 'active', to: 'paid', date}});
    await undo(status.id);
    assert.deepEqual(await core(), before, 'стан і дату повернуто');

    const inv = await ok(phone, await invoiceCmd(phone, P1));
    const second = await ok(phone, await invoiceCmd(phone, P1, {no: NO2, replace: true}));
    const paid = await ok(phone, {invoice_paid: {no: NO2, was: null, to: date}});
    await undo(paid.id);
    let log = await invoices(phone);
    assert.equal(log[0].paid, null, 'оплату знято назад');
    assert.equal((await project(phone, P1)).status, 'done');
    await undo(second.id);
    log = await invoices(phone);
    assert.ok(log[0].void && !log[1].void, 'новий не рахується, замінений знову живий');
    assert.equal((await phone.page.evaluate(() => INVSEQ))[YEAR], 2, 'номер не повертається');
    await undo(inv.id);
    log = await invoices(phone);
    assert.ok(log.every(x => x.void), 'обидва скасовано');
    assert.equal((await project(phone, P1)).status, 'active');
    assert.deepEqual((await core()).clients, before.clients, 'запис клієнта повернуто');

    /* Після зміни виставили рахунок: ні кошторис, ні стан під ним не повертаються. */
    const edited = await ok(phone, await draft(phone, P1, {rate: 7}));
    const first = await ok(phone, await invoiceCmd(phone, P1, {no: 'INV-2026-011'}));
    await refused(phone, {undo: {of: edited.id}}, 'changed');
    const extra = await ok(phone, await invoiceCmd(phone, P1, {no: 'INV-2026-012', replace: false}));
    const kept = (await core()).clients;
    await undo(first.id);
    assert.equal((await project(phone, P1)).status, 'done', 'за проєктом ще є живий рахунок');
    assert.deepEqual((await core()).clients, kept, 'клієнт новішого рахунку лишається');
    await undo(extra.id);
    await phone.page.evaluate(id => { const p = PROJ.find(p => p.id === id); p.status = 'active'; delete p.paidAt;
      Object.keys(CLIENTS).forEach(k => delete CLIENTS[k]); pjSave(); }, P1);
    await undo(edited.id);
    assert.equal((await project(phone, P1)).rate, before.projects.find(p => p.id === P1).rate);
    const closed = await ok(phone, {project_status: {id: P2, was: 'active', to: 'done', date: null}});
    await phone.page.evaluate(id => { INVCLOG.unshift({no: 'INV-2026-013', pj: id, date: '01.03.2099', total: 5, ccy: 'USD', paid: null});
      store.set('invcLog', INVCLOG); }, P2);
    await refused(phone, {undo: {of: closed.id}}, 'changed');
    await phone.page.evaluate(id => { INVCLOG.shift(); store.set('invcLog', INVCLOG);
      PROJ.find(p => p.id === id).status = 'active'; pjSave(); }, P2);

    /* Пізніша правка не стирається. */
    const later = await ok(phone, await draft(phone, P1, {rate: 2}));
    await phone.page.evaluate(id => { PROJ.find(p => p.id === id).rate = 3; pjSave(); }, P1);
    await refused(phone, {undo: {of: later.id}}, 'changed');
    const st = await ok(phone, {project_status: {id: P1, was: 'active', to: 'done', date: null}});
    await ok(phone, {project_status: {id: P1, was: 'done', to: 'active', date: null}});
    await refused(phone, {undo: {of: st.id}}, 'changed');
    await refused(phone, {undo: {of: 'f'.repeat(32)}}, 'missing');
    const u = await phone.page.evaluate(() => store.get('phoneDone', []).find(e => e.k === 'undo').id);
    await refused(phone, {undo: {of: u}}, 'invalid', 'of');

    /* Кнопка «Скасувати» на Mac — та сама функція. */
    const mine = await ok(phone, {project_status: {id: P2, was: 'active', to: 'done', date: null}});
    await phone.page.evaluate(() => go2set('phone'));
    await phone.page.locator(`#phoneLog [data-id="${mine.id}"] button`).click();
    await phone.page.evaluate(() => { INBOX_Q.then(() => { window.__ph.idle = 'undo'; }); });
    await phone.page.waitForFunction(() => window.__ph.idle === 'undo');
    assert.equal((await project(phone, P2)).status, 'active');
    assert.equal(await phone.page.locator(`#phoneLog [data-id="${mine.id}"] button`).isDisabled(), true);
    await phone.page.waitForTimeout(600);
    assert.equal(JSON.parse(await disk(phone)).projects.find(p => p.id === P2).status, 'active', 'на диску теж');
    /* Відповідь загубилась, зміну скасували на Mac: повтор не каже «готово». */
    const lost = await send(phone, {project_status: {id: P2, was: 'active', to: 'done', date: null}}, mine.id);
    assert.equal(lost.refused, 'changed');

    /* Обсяг: останні 200, дані скасування — поки все вміщається в мегабайт. */
    const trimmed = await phone.page.evaluate(() => {
      const big = i => ({id: String(i), k: 'project_save', receipt: {}, u: {blob: 'я'.repeat(10000)}});
      const out = phcTrim(Array.from({length: 230}, (_, i) => big(i)));
      return [out.length, out[0].id, JSON.stringify(out).length, new TextEncoder().encode(JSON.stringify(out)).length,
        !!out[0].u, !!out.at(-1).u, out.filter(e => e.u).length];
    });
    assert.deepEqual([trimmed[0], trimmed[1], trimmed[4], trimmed[5]], [200, '30', false, true]);
    assert.ok(trimmed[3] <= 1024 * 1024 && trimmed[6] > 40, JSON.stringify(trimmed));
    await finish();
  }

  /* ───── 7. підписки: «Відновити» й «Вимкнути» з телефона = ті самі кнопки ───── */
  {
    const base = await open();
    const ago = n => base.page.evaluate(n => dstr(dnum(todayISO()) - n), n);
    const past = await ago(1), day = await ago(0), next = await ago(-9);
    const tx = [130, 100, 70, 40, 10].map(d => ['Рівна', 300, d]).concat([330, 300, 270, 240].map(d => ['Давня', 80, d]));
    const LEGACY = await Promise.all(tx.map(async ([m, amount, d]) => ({id: `${m}-${d}`, date: await ago(d),
      time: await ago(d) + 'T10:00:00', merchant: m, amount, cat: 'Софт', sub: '', mcc: '', dir: 'expense',
      account: 'Test', acctype: 'black', conf: 'test', balance: 0})));
    const man = (key, merchant, last, more = {}) => ({key, merchant, amount: 90, ccy: 'UAH', famt: 0, period: 'month',
      cat: 'Софт', txIds: [], note: '', last, ...more});
    const state = {...seed(), subsLead: 3, subsOff: ['Рівна|300', 'man:1', 'Забута|250'],
      subsOn: {'Рівна|300': {note: 'сімейний тариф'}, 'Давня|80': {}},
      subsMan: [man('man:1', 'Оренда', await ago(20)), man('man:2', 'Жива', await ago(5))]};
    const start = () => open(state, {tx: LEGACY});
    const phone = await start(), mac = await start();
    const list = app => app.page.evaluate(() => phoneSubs(subsMine(), new Map(TX.map((t, i) => [t.id, i])), d => d || null));
    const keys = async (app, name) => {
      const s = await list(app);
      for (const [kind, rows] of Object.entries({off: s.subs_off, mine: s.subs, find: s.finds})) {
        const row = rows.find(x => x.name === name);
        if (row) return {...row, kind};
      }
      return null;
    };
    const subs = app => app.page.evaluate(() => JSON.stringify([SUBS_ON, [...SUBS_OFF].sort(), SUBS_MAN]));
    const back = (row, next = null) => ({subscription_restore: {key: row.key, off: row.kind === 'off', next}});
    const all = await list(phone);
    assert.deepEqual(all.subs_off.map(s => [s.name, s.live]), [['Забута', false], ['Оренда', true], ['Рівна', true]],
      'вимкнені їдуть окремим списком');
    assert.deepEqual(all.subs.map(s => [s.name, s.live]).sort(), [['Давня', false], ['Жива', true]]);
    assert.equal(new Set([...all.subs, ...all.finds, ...all.subs_off].map(s => s.key)).size, 5, 'відбитки різні');

    /* Чого не можна: чужий відбиток, застарілий вигляд, минула чи пропущена дата. */
    const even = await keys(phone, 'Рівна'), rent = await keys(phone, 'Оренда');
    const lost = await keys(phone, 'Забута'), old = await keys(phone, 'Давня'), alive = await keys(phone, 'Жива');
    await refused(phone, {subscription_restore: {key: 'f'.repeat(16), off: true, next: null}}, 'missing');
    await refused(phone, {subscription_restore: {key: even.key, off: false, next}}, 'changed');
    await refused(phone, back(even, next), 'changed');
    await refused(phone, back(lost), 'changed');
    await refused(phone, back(alive), 'changed');
    await refused(phone, back(alive, next), 'changed');
    await refused(phone, back(lost, past), 'invalid', 'next');
    await refused(phone, back(lost, '2099-02-30'), 'invalid', 'next');

    /* Кнопка на другому Mac — і той самий стан. */
    const click = async (app, sel, date) => {
      await app.page.evaluate(() => { go('subs'); renderSubs(); const d = document.getElementById('subOffBox'); if (d) d.open = true; });
      await app.page.locator(sel).click();
      if (date) {
        await app.page.locator('#mff0').fill(date);
        await app.page.locator('#modalYes').click();
      }
      await app.page.waitForTimeout(100);
    };
    const offBtn = name => `#subOff .subrow:has-text("${name}") [data-subon]`;
    const done = {};
    for (const [row, date, sel] of [[even, null, offBtn('Рівна')], [rent, null, offBtn('Оренда')], [lost, next, offBtn('Забута')],
      [old, day, '#subMine [data-subresume]']]) {
      const was = await subs(phone);
      done[row.name] = {was, ...await ok(phone, back(row, date))};
      await click(mac, sel, date);
      assert.equal(await subs(phone), await subs(mac), `${row.name}: телефон і кнопка роблять те саме`);
      const now = await keys(phone, row.name);
      assert.deepEqual([now.kind, now.live], ['mine', true], row.name + ': серед своїх і активна');
      /* Сьогоднішнє апка вважає вже списаним: далі показує наступне за ним. */
      if (date === next) assert.equal(now.next, date, row.name + ': наступне списання — як вибрали');
      assert.equal(now.next, (await keys(mac, row.name)).next, row.name + ': і той самий день, що після кнопки');
    }
    assert.equal((await keys(phone, 'Рівна')).note, 'сімейний тариф', 'примітка на місці');
    assert.equal((await list(phone)).subs_off.length, 0);
    await phone.page.waitForTimeout(500);
    const kept = await phone.page.evaluate(() => [window.__ph.disk.subsOff, window.__ph.disk.subsLead]);
    assert.deepEqual(kept, [[], 3], 'на диску те саме, сусідні ключі не зачеплено');
    /* Та сама команда вдруге — вже інший вигляд. */
    await refused(phone, back(even), 'changed');

    /* Екран Mac оновлюється сам, журнал каже словами. */
    await phone.page.evaluate(() => { go('subs'); });
    assert.equal(await phone.page.locator('#subOffBox').isVisible(), false);
    await phone.page.evaluate(() => go2set('phone'));
    const line = await phone.page.locator(`#phoneLog [data-id="${done['Рівна'].id}"]`).innerText();
    assert.match(line, /Рівна/); assert.match(line, /вимкнена/); assert.match(line, /активна/);

    /* Скасування: назад рівно те, що було, але не поверх пізнішої правки. */
    await phone.page.evaluate(() => { SUBS_ON['Рівна|300'].amount = 350; saveSubs(); });
    await refused(phone, {undo: {of: done['Рівна'].id}}, 'changed');
    await phone.page.evaluate(() => { delete SUBS_ON['Рівна|300'].amount; saveSubs(); });
    for (const name of ['Давня', 'Забута', 'Оренда', 'Рівна']) {
      await ok(phone, {undo: {of: done[name].id}});
      assert.deepEqual(JSON.parse(await subs(phone)), JSON.parse(done[name].was), name + ': скасовано');
    }

    /* Людина тим часом править іншу підписку: її правка не губиться. */
    await phone.page.evaluate(() => { window.__ph.during = () => { SUBS_MAN.find(m => m.key === 'man:2').note = 'моє';
      SUBS_OFF.add('Нова|1'); saveSubs(); }; });
    await ok(phone, back(await keys(phone, 'Оренда')));
    const mixed = await phone.page.evaluate(() => [SUBS_MAN.map(m => m.note), [...SUBS_OFF].sort()]);
    assert.deepEqual(mixed, [['', 'моє'], ['Забута|250', 'Нова|1', 'Рівна|300']]);
    await phone.page.waitForTimeout(500);
    assert.deepEqual(await phone.page.evaluate(() => [...window.__ph.disk.subsOff].sort()), mixed[1], 'і на диску');

    /* «Вимкнути»: активну, зупинену й додану вручну — те саме, що ✕ на Mac. */
    const off = (row, live = row.live) => ({subscription_off: {key: row.key, live}});
    const away = await start(), desk = await start(), gone = {};
    assert.equal((await list(away)).can_sub_off, true, 'телефон знає, що Mac це вміє');
    await refused(away, off({key: 'f'.repeat(16), live: true}), 'missing');
    await refused(away, off(await keys(away, 'Рівна')), 'changed');
    await refused(away, off(await keys(away, 'Жива'), false), 'changed');
    await refused(away, off(await keys(away, 'Давня'), true), 'changed');
    for (const app of [away, desk]) await ok(app, back(await keys(app, 'Рівна')));
    for (const name of ['Рівна', 'Жива', 'Давня']) {
      const row = await keys(away, name), was = await subs(away), sum = (await list(away)).subs_month;
      gone[name] = {was, ...await ok(away, off(row))};
      await click(desk, `#subMine .subrow:has-text("${name}") [data-subdel]`);
      assert.equal(await subs(away), await subs(desk), `${name}: телефон і кнопка вимикають однаково`);
      const now = await keys(away, name);
      assert.deepEqual([now.kind, now.key, now.live], ['off', row.key, row.live], name + ': серед вимкнених');
      const less = sum - (await list(away)).subs_month;
      assert.ok(Math.abs(less - (row.live ? row.month : 0)) < 0.01, name + ': сума місяця меншає лише на активну');
      await refused(away, off(row), 'changed');
    }
    await away.page.evaluate(() => go2set('phone'));
    const said = await away.page.locator(`#phoneLog [data-id="${gone['Жива'].id}"]`).innerText();
    assert.match(said, /Жива/); assert.match(said, /активна → вимкнена/);
    for (const name of ['Давня', 'Жива', 'Рівна']) {
      await ok(away, {undo: {of: gone[name].id}});
      assert.deepEqual(JSON.parse(await subs(away)), JSON.parse(gone[name].was), name + ': знову серед своїх');
    }
    /* Знайдена, але не підтверджена: «Ні» каже лише Mac. */
    await away.page.evaluate(() => { SUBS_OFF.delete('Забута|250'); delete SUBS_ON['Рівна|300']; SUBS_OFF.delete('Рівна|300'); saveSubs(); });
    const found = await keys(away, 'Рівна');
    assert.equal(found.kind, 'find');
    await refused(away, off(found), 'changed');
    await finish();
  }

  /* ───── 8. Mac не смикається, налаштування ───── */
  {
    const phone = await open();
    await uiOpen(phone, P1);
    await phone.page.locator('#pjName').click();
    const shown = () => phone.page.locator('#pjStatus').evaluate(s => s.value);
    await ok(phone, {project_status: {id: P1, was: 'active', to: 'done', date: null}});
    assert.equal(await shown(), 'active', 'поки курсор у полі — не перемальовуємо');
    await phone.page.locator('#pjName').blur();
    await phone.page.waitForFunction(() => document.getElementById('pjStatus').value === 'done');

    /* Відкрите вікно рахунку не закривається. */
    await phone.page.locator('#pjInvoice').click();
    await phone.page.locator('#mff0').waitFor();
    await ok(phone, {project_status: {id: P2, was: 'active', to: 'done', date: null}});
    assert.equal(await phone.page.locator('#modal').isVisible(), true);
    /* Телефон зайняв номер, запропонований у вікні: «Створити» не стирає його рахунок. */
    assert.equal(await phone.page.locator('#mff0').inputValue(), NO1);
    await ok(phone, await invoiceCmd(phone, P2, {cname: 'B LTD'}));
    await phone.page.locator('#modalYes').click();
    await phone.page.locator('#pjMsg').getByText('щойно зайняв інший рахунок').waitFor();
    assert.deepEqual((await invoices(phone)).map(x => [x.no, x.pj]), [[NO1, P2]], 'рахунок телефона цілий, другого немає');
    /* Те саме, коли «Створити» натиснули посеред запису телефона. */
    await phone.page.locator('#pjInvoice').click();
    await phone.page.waitForFunction(() => document.activeElement?.id === 'mff0');
    assert.equal(await phone.page.locator('#mff0').inputValue(), NO2);
    await phone.page.evaluate(() => { window.__ph.during = () => document.getElementById('modalYes').click(); });
    await ok(phone, await invoiceCmd(phone, P2, {no: NO2, replace: false}));
    await phone.page.waitForTimeout(400);
    assert.deepEqual((await invoices(phone)).map(x => [x.no, x.pj]), [[NO2, P2], [NO1, P2]], 'і цей рахунок телефона цілий');

    /* Налаштування: перемикач видно лише з телефоном; тумблер нічого не зсуває. */
    await phone.page.evaluate(() => {
      window.__phone.status = {...window.__phone.status, on: true, listening: true, paired_at: 1, change: false};
      go2set('phone');
    });
    await phone.page.locator('#phoneChangeRow').waitFor();
    const boxes = () => phone.page.evaluate(() => ['phoneChangeRow', 'phoneLog', 'phoneOnSw'].map(id => {
      const r = document.getElementById(id).getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; }));
    const was = await boxes();
    await phone.page.locator('#phoneChangeSw').click();
    await phone.page.waitForFunction(() => window.__phone.status.change === true);
    await phone.page.waitForTimeout(200);
    assert.equal(await phone.page.locator('#phoneChangeSw').isChecked(), true);
    assert.deepEqual(await boxes(), was, 'нічого не смикнулось');
    assert.deepEqual(await phone.page.evaluate(() => window.__phone.calls.filter(c => c.command === 'phone_change_on').map(c => c.args)),
      [{on: true, pin: null}]);
    await phone.page.screenshot({path: path.join(art, 'settings.png')});
    await phone.page.evaluate(() => { window.__phone.status.paired_at = null; go('overview'); go2set('phone'); });
    await phone.page.locator('#phoneChangeRow').waitFor({state: 'hidden'});
    await finish();
  }

  /* ───── 9. операції, підписки, борги, готівка й банк: команда = кнопка ───── */
  {
    const base = await open();
    const ago = n => base.page.evaluate(n => dstr(dnum(todayISO()) - n), n);
    const tx = async (id, merchant, amount, cat, days, extra = {}) => ({id, date: await ago(days),
      time: await ago(days) + 'T10:00:00', merchant, amount, cat, sub: cat, mcc: '', dir: 'expense',
      account: 'Test', acctype: 'black', conf: 'test', balance: 0, ...extra});
    const LIST = await Promise.all([
      tx('c1', 'CLOUDRUN* A1B2', 200, 'Інше', 3), tx('c2', 'CLOUDRUN* X7Y8', 210, 'Інше', 2),
      tx('p1', 'Переказ Олі', 500, 'Перекази', 5), tx('k1', 'Кавʼярня', 90, 'Кафе', 6),
      tx('buy', 'Навушники', 890, 'Техніка', 10), tx('late', 'Пізня покупка', 890, 'Техніка', 0),
      tx('inc', 'Зарахування', 890, 'Дохід', 1, {dir: 'income'}),
      tx('dup', 'Двійник', 10, 'Інше', 8), tx('dup', 'Двійник', 11, 'Інше', 9),
      ...[130, 100, 70, 40, 10].map(n => tx('r' + n, 'Рівна', 300, 'Софт', n)),
      ...[125, 95, 65, 35, 5].map(n => tx('s' + n, 'Друга', 70, 'Софт', n))]);
    const state = {...seed(), subsLead: 3,
      rules: [{cat: 'Кава', sub: 'Кава', match: 'Кавʼярня'}, {cat: 'Софт', sub: 'Софт', match: 'CLOUDRUN'},
        {cat: 'Zzz', sub: 'Zzz', match: 'Zzz'}],
      txCats: {c1: ['Ручна', 'Ручна']}, txNotes: {c2: 'стара'},
      subsMan: [{key: 'man:1', merchant: 'Жива', amount: 90, ccy: 'UAH', famt: 0, period: 'month', cat: 'Софт',
        txIds: [], note: '', last: await ago(5)}],
      debtsMan: [{id: 'dm:1', who: 'Тарас', amount: 100, date: await ago(4), note: '', back: false}]};
    const start = () => open(state, {tx: LIST});
    const phone = await start(), mac = await start();
    const today9 = await ago(0), soon = await ago(-9);

    const KEYS = ['txCats', 'rules', 'txNotes', 'txTags', 'txDebts', 'debtsMan', 'refunds', 'manualTx',
      'subsOn', 'subsOff', 'subsMan'];
    const look = app => app.page.evaluate(() => JSON.parse(JSON.stringify({txCats: TXCAT, rules: RULES,
      txNotes: TXNOTE, txTags: TXTAG, txDebts: TXDEBT, debtsMan: DEBTM, refunds: RFN,
      manualTx: MANUAL.map(phcBare), subsOn: SUBS_ON, subsOff: [...SUBS_OFF].sort(), subsMan: SUBS_MAN})));
    /* Номери доданого залежать від годинника. */
    const plain = v => JSON.parse(JSON.stringify(v).replace(/man_[a-z0-9]+/g, 'man_X').replace(/dm:\d{5,}/g, 'dm:X')
      .replace(/man:\d{5,}/g, 'man:X'));
    const same = async what => assert.deepEqual(plain(await look(phone)), plain(await look(mac)), what);
    const onDisk = async (r, what) => {
      await phone.page.waitForTimeout(500);
      const disk9 = await phone.page.evaluate(() => window.__ph.disk), mem = await look(phone);
      for (const k of KEYS.filter(k => k in r.done.set)) assert.deepEqual(
        k === 'subsOff' ? [...disk9[k]].sort() : disk9[k], mem[k], `${what}: ${k} на диску`);
    };
    const logLine = async (app, id) => {
      await app.page.evaluate(() => { go2set('phone'); phcLogPaint(); });
      return app.page.locator(`#phoneLog [data-id="${id}"]`).textContent();
    };
    const macUndo = async (app, id) => {
      await app.page.evaluate(id => { go2set('phone'); phcLogPaint();
        document.querySelector(`#phoneLog [data-id="${id}"] button`).click(); }, id);
      await app.page.evaluate(() => INBOX_Q.then(() => null));
      await app.page.waitForTimeout(100);
    };
    /* Команда → диск і памʼять → повтор номера → скасування з телефона → знову й кнопкою
       на Mac → знову, і так і лишається. */
    const cycle = async (change, what, line) => {
      const was = await look(phone), ids = await phone.page.evaluate(() => TX.map(t => t.id).length);
      const first = await ok(phone, change);
      await onDisk(first, what);
      const applied = await look(phone);
      const again = await ok(phone, change, first.id);
      assert.deepEqual([again.done.set, again.done.receipt], [{}, first.done.receipt], what + ': повтор номера');
      assert.deepEqual(await look(phone), applied, what + ': повтор нічого не міняє');
      if (line) assert.match(await logLine(phone, first.id), line, what + ': у «Змінах з телефона»');
      const back = await ok(phone, {undo: {of: first.id}});
      await onDisk(back, what + ', скасування');
      assert.deepEqual(await look(phone), was, what + ': скасовано з телефона');
      assert.equal(await phone.page.evaluate(() => TX.length), ids, what + ': операції ті самі');
      const second = await ok(phone, change);
      await macUndo(phone, second.id);
      assert.deepEqual(await look(phone), was, what + ': скасовано кнопкою на Mac');
      return ok(phone, change);
    };
    const row = (app, name) => app.page.evaluate(name => {
      const s = phoneSubs(subsMine(), new Map(TX.map((t, i) => [t.id, i])), d => d || null);
      return [...s.subs, ...s.finds, ...s.subs_off].find(x => x.name === name) || null;
    }, name);
    const subsTab = app => app.page.evaluate(() => { go('subs'); renderSubs(); });
    const modal = async (app, fields) => {
      await app.page.waitForFunction(() => document.activeElement?.id === 'mff0');
      for (const [i, v] of Object.entries(fields)) await app.page.locator('#mff' + i).fill(v);
      await app.page.locator('#modalYes').click();
      await app.page.locator('#modal').waitFor({state: 'hidden'});
      await app.page.waitForTimeout(150);
    };
    const card = async (app, id) => {
      await app.page.evaluate(id => openTx({ids: [id]}), id);
      if (!await app.page.locator(`[data-note="${id}"]`).count())
        await app.page.locator(`.txrow[data-id="${id}"]`).click();
      await app.page.locator(`[data-note="${id}"]`).waitFor();
    };

    /* ── знайдені підписки ── */
    const yes = await row(phone, 'Рівна'), no = await row(phone, 'Друга'), alive = await row(phone, 'Жива');
    assert.equal(yes.conf !== null && no.conf !== null, true, 'обидві — знайдені');
    await refused(phone, {subscription_find: {key: 'f'.repeat(16), mine: true}}, 'missing');
    await refused(phone, {subscription_find: {key: alive.key, mine: true}}, 'changed');
    await cycle({subscription_find: {key: yes.key, mine: true}}, 'знайдена «так»', /знайдена → активна/);
    await cycle({subscription_find: {key: no.key, mine: false}}, 'знайдена «ні»', /знайдена → вимкнена/);
    await subsTab(mac);
    await mac.page.locator('[data-subyes="Рівна|300"]').click();
    await mac.page.locator('[data-subno="Друга|70"]').click();
    await same('знайдені = «Це підписка» й «Ні»');
    await refused(phone, {subscription_find: {key: yes.key, mine: false}}, 'changed');
    await refused(phone, {subscription_find: {key: no.key, mine: true}}, 'changed');

    /* ── нова підписка ── */
    const draft9 = (extra = {}) => ({subscription_save: {key: null, mark: null, name: 'Хмара', price: {amount: 10, ccy: 'USD'},
      period: 'month', next: soon, cat: 'Софт', note: null, ...extra}});
    await refused(phone, draft9({next: await ago(1)}), 'invalid', 'next');
    await refused(phone, draft9({price: {amount: 10, ccy: 'CHF'}}), 'invalid', 'ccy');
    await refused(phone, draft9({name: null}), 'invalid', 'name');
    const made = await cycle(draft9(), 'нова підписка', /— → 10,00 USD/);
    await subsTab(mac);
    await mac.page.evaluate(soon => { const d = document.getElementById('mName').closest('details'); if (d) d.open = true;
      el('mName').value = 'Хмара'; el('mAmt').value = '10'; el('mCcy').value = 'USD'; el('mPer').value = 'month';
      sdSet(el('mNext'), soon); el('mCat').value = 'Софт'; el('mAdd').click(); }, soon);
    await same('нова підписка = форма «додати»');
    assert.equal((await row(phone, 'Хмара')).next, soon);

    /* Прибрати нову можна, лише поки її не міняли. */
    await phone.page.evaluate(() => { SUBS_MAN.find(m => m.merchant === 'Хмара').note = 'моє'; saveSubs(); });
    await refused(phone, {undo: {of: made.id}}, 'changed');
    await phone.page.evaluate(() => { SUBS_MAN.find(m => m.merchant === 'Хмара').note = ''; saveSubs(); });

    /* ── правка: лише надіслане ── */
    const edit = async (name, patch) => { const r = await row(phone, name);
      return {subscription_save: {key: r.key, mark: r.mark, name: null, price: null, period: null, next: null, cat: null,
        note: null, ...patch}}; };
    assert.match((await row(phone, 'Жива')).mark, /^[0-9a-f]{16}$/);
    const lastOf = () => phone.page.evaluate(() => SUBS_MAN.find(m => m.key === 'man:1').last);
    const last0 = await lastOf();
    await cycle(await edit('Жива', {name: 'Жива 2'}), 'назва', /Жива → Жива 2/);
    assert.equal(await lastOf(), last0, 'без дати й періоду останнє списання не чіпаємо');
    const shown = (await row(phone, 'Жива 2')).next;
    await cycle(await edit('Жива 2', {period: 'year'}), 'період', /щомісяця → /);
    assert.equal(await lastOf(), await phone.page.evaluate(d => subLastFromNext('year', d), shown), 'період без дати — від видимої');
    await cycle(await edit('Жива 2', {price: {amount: 5, ccy: 'EUR'}, next: soon, cat: 'Інше', note: 'сімейний'}), 'сума й дата');
    const now2 = await row(phone, 'Жива 2');
    assert.deepEqual([now2.orig, now2.next, now2.cat, now2.note], [{amount: 5, ccy: 'EUR'}, soon, 'Інше', 'сімейний']);
    await subsTab(mac);
    for (const [name, fields] of [['Жива', {0: 'Жива 2'}], ['Жива 2', {3: await mac.page.evaluate(() => perOf('year').n)}],
      ['Жива 2', {1: '5', 2: 'EUR', 4: soon, 5: 'Інше'}]]) {
      await mac.page.locator(`#subMine .subrow:has-text("${name}") [data-subedit]`).click();
      await modal(mac, fields);
    }
    await mac.page.evaluate(() => { setSubNote('man:1', 'сімейний'); renderSubs(); });
    const viewed = async app => { const r = await row(app, 'Жива 2'); return [r.amount, r.orig, r.period, r.next, r.cat, r.note]; };
    assert.deepEqual(await viewed(phone), await viewed(mac), 'правка = вікно «Редагувати підписку»');
    /* Знайдена: незмінене не застигає. */
    await cycle(await edit('Рівна', {name: 'Рівна 2'}), 'назва знайденої');
    assert.deepEqual(await phone.page.evaluate(() => SUBS_ON['Рівна|300']), {merchant: 'Рівна 2'});
    const stale = await edit('Жива 2', {name: 'x'});
    stale.subscription_save.mark = '0123456789abcdef';
    await refused(phone, stale, 'changed');
    await refused(phone, {subscription_save: {...stale.subscription_save, key: 'f'.repeat(16)}}, 'missing');
    await refused(phone, await edit('Друга', {name: 'x'}), 'changed');          // вимкнена
    await refused(phone, await edit('Жива 2', {next: await ago(1)}), 'invalid', 'next');
    await phone.page.evaluate(() => { SUBS_OFF.delete('Друга|70'); saveSubs(); });
    const found = await row(phone, 'Друга');
    await refused(phone, {subscription_save: {key: found.key, mark: '0123456789abcdef', name: 'x', price: null, period: null,
      next: null, cat: null, note: null}}, 'changed');                            // не підтверджена
    await mac.page.evaluate(() => { SUBS_OFF.delete('Друга|70'); saveSubs(); });

    /* Усе про операції рахуємо від однакового стану обох апок: підписки далі не чіпаємо. */
    const reset = async () => { for (const app of [phone, mac]) await app.page.evaluate(() => { SUBS_MAN = SUBS_MAN.filter(m => m.key === 'man:1');
      SUBS_ON = {}; SUBS_OFF = new Set(); saveSubs(); }); };
    await reset();

    /* ── категорія ── */
    const catCmd = (op, cat, extra = {}) => ({op_category: {op, cat, sub: null, like: null, ...extra}});
    await refused(phone, catCmd('nope', 'Їжа'), 'missing');
    await refused(phone, catCmd('dup', 'Їжа'), 'changed');
    await refused(phone, catCmd('k1', 'Їжа', {like: 'CLOUDRUN'}), 'invalid', 'like');
    const one = await cycle(catCmd('k1', 'Їжа', {sub: 'Кава'}), 'категорія однієї', /Кава → Їжа \/ Кава/);
    assert.equal(one.done.receipt.count, 1);
    const recatMac = async (id, cat, like) => {
      await mac.page.evaluate(id => { recat(id); }, id);
      await modal(mac, {0: cat, 1: cat, 2: like});
    };
    await recatMac('k1', 'Їжа', '');
    await mac.page.evaluate(() => { TXCAT.k1 = ['Їжа', 'Кава']; saveTxCats(); invalidate(); });
    await same('категорія = вікно «Категорія операції»');
    const all = await cycle(catCmd('c2', 'Хостинг', {like: 'CLOUDRUN'}), 'правило', /Хостинг · 2 /);
    assert.equal(all.done.receipt.count, 2);
    await recatMac('c2', 'Хостинг', 'CLOUDRUN');
    await same('правило = «Застосувати до всіх»');
    assert.deepEqual(await phone.page.evaluate(() => [RULES.map(r => r.cat), TXCAT.c1 ?? null, catOf(TX.find(t => t.id === 'c1'))]),
      [['Хостинг', 'Кава', 'Zzz'], null, 'Хостинг']);
    /* Позначку, поставлену вже після правила, скасування не затирає. */
    await phone.page.evaluate(() => { TXCAT.c1 = ['Пізніша', 'Пізніша']; saveTxCats(); });
    await ok(phone, {undo: {of: all.id}});
    assert.deepEqual(await phone.page.evaluate(() => [RULES.map(r => r.cat), TXCAT.c1]),
      [['Кава', 'Софт', 'Zzz'], ['Пізніша', 'Пізніша']], 'витіснене правило — на місці');
    /* Новіше точніше правило, додане вже після, лишається попереду повернутого старого. */
    const older = await ok(phone, catCmd('c2', 'Перше', {like: 'CLOUDRUN'}));
    const newer = await ok(phone, catCmd('c2', 'Друге', {like: 'CLOUDRUN'}));
    await phone.page.evaluate(() => { RULES.unshift({cat: 'Точніше', sub: 'Точніше', match: 'CLOUDRUN*'});
      store.set('rules', RULES); invalidate(); });
    await ok(phone, {undo: {of: newer.id}});
    assert.deepEqual(await phone.page.evaluate(() => RULES.map(r => r.cat).slice(0, 2)), ['Точніше', 'Перше']);
    await phone.page.evaluate(() => { RULES.shift(); store.set('rules', RULES); invalidate(); });
    await ok(phone, {undo: {of: older.id}});
    const rule2 = await ok(phone, catCmd('c2', 'Хостинг', {like: 'CLOUDRUN'}));
    await phone.page.evaluate(() => { RULES[0].cat = 'Інше правило'; invalidate(); });
    await refused(phone, {undo: {of: rule2.id}}, 'changed');
    await phone.page.evaluate(() => { RULES[0].cat = 'Хостинг'; store.set('rules', RULES); invalidate(); });

    /* ── примітка ── */
    const noteCmd = (op, was, note) => ({op_note: {op, was, note}});
    await refused(phone, noteCmd('nope', '', 'x'), 'missing');
    await refused(phone, noteCmd('c2', 'не та', 'x'), 'changed');
    await refused(phone, noteCmd('dup', '', 'x'), 'changed');
    await cycle(noteCmd('c2', 'стара', 'два\nрядки'), 'примітка', /попередня → нова/);
    await card(mac, 'c2');
    await mac.page.locator('[data-note="c2"]').fill('два\nрядки');
    await mac.page.locator('[data-note="c2"]').blur();
    await phone.page.evaluate(() => null);
    assert.equal(await phone.page.evaluate(() => txNote('c2')), await mac.page.evaluate(() => txNote('c2')), 'примітка = поле картки');
    await ok(phone, noteCmd('k1', null, 'поверх схованої'));
    assert.equal(await phone.page.evaluate(() => txNote('k1')), 'поверх схованої', '`was: null` не звіряється');
    await ok(phone, noteCmd('k1', 'поверх схованої', ''));
    assert.equal(await phone.page.evaluate(() => 'k1' in TXNOTE), false, 'порожня — стерти');

    /* Набране в полі не затирається; нечіпане поле одразу отримує новий текст. */
    await card(phone, 'c2');
    const area = phone.page.locator('[data-note="c2"]');
    await area.click();
    await area.fill('набираю');
    await refused(phone, noteCmd('c2', 'два\nрядки', 'з телефона'), 'changed');
    assert.equal(await area.inputValue(), 'набираю');
    await area.blur();
    assert.equal(await phone.page.evaluate(() => txNote('c2')), 'набираю');
    await area.click();
    await ok(phone, noteCmd('c2', 'набираю', 'з телефона'));
    assert.equal(await area.inputValue(), 'з телефона', 'поле під курсором, але не чіпане');
    await area.blur();
    await phone.page.waitForTimeout(300);
    assert.equal(await phone.page.evaluate(() => txNote('c2')), 'з телефона', 'вихід із поля не повернув старе');
    await ok(phone, noteCmd('c2', 'з телефона', 'стара'));
    assert.equal(await area.inputValue(), 'стара');
    await mac.page.evaluate(() => { setTxNote('c2', 'стара'); });

    /* ── мітка ── */
    const tagCmd = (op, tag, who = null) => ({op_tag: {op, tag, who}});
    await refused(phone, tagCmd('nope', 'debt'), 'missing');
    await refused(phone, tagCmd('inc', 'debt'), 'invalid', 'tag');
    await refused(phone, tagCmd('k1', 'rent'), 'invalid', 'tag');
    await cycle(tagCmd('p1', 'debt', 'Оля'), 'мітка «борг»', /без мітки → борг · Оля/);
    await card(mac, 'p1');
    await mac.page.locator('[data-txtag="p1"][data-k="debt"]').click();
    await mac.page.locator('[data-dwho="p1"]').fill('Оля');
    await mac.page.locator('[data-dwho="p1"]').press('Tab');
    await same('мітка й «Кому» = чипи й поле картки');

    /* ── «повернуто» ── */
    const keyOf = (who) => phone.page.evaluate(async who => (await phoneData()).debts.concat((await phoneData()).debts_back)
      .find(d => d.who === who).key, who);
    const olya = await keyOf('Оля'), taras = await keyOf('Тарас');
    await refused(phone, {debt_back: {key: 'f'.repeat(16), back: true}}, 'missing');
    await refused(phone, {debt_back: {key: olya, back: false}}, 'changed');
    await cycle({debt_back: {key: olya, back: true}}, 'борг за операцією повернуто', /винні → повернуто/);
    await cycle({debt_back: {key: taras, back: true}}, 'ручний борг повернуто');
    await mac.page.evaluate(() => { setDebtBack('p1', true); setDebtBack('dm:1', true); });
    await same('«повернуто» = галочка');
    /* Мітка зі збереженим «повернуто» переживає нове імʼя; зняли мітку — запис зник, скасування повертає обидва. */
    await ok(phone, tagCmd('p1', 'debt', 'Ольга'));
    assert.deepEqual(await phone.page.evaluate(() => TXDEBT.p1), {who: 'Ольга', back: true});
    const off = await ok(phone, tagCmd('p1', 'gift'));
    assert.equal(await phone.page.evaluate(() => TXDEBT.p1 ?? null), null);
    await ok(phone, {undo: {of: off.id}});
    assert.deepEqual(await phone.page.evaluate(() => [TXTAG.p1, TXDEBT.p1]), ['debt', {who: 'Ольга', back: true}]);
    const tagged = await ok(phone, tagCmd('p1', 'family'));
    await phone.page.evaluate(() => { setTxTag('p1', 'rent'); });
    await refused(phone, {undo: {of: tagged.id}}, 'changed');
    for (const app of [phone, mac]) await app.page.evaluate(() => { setTxTag('p1', ''); });

    /* ── повернення ── */
    const back = (op, refund, of = null) => ({op_refund: {op, refund, of}});
    await refused(phone, back('nope', true), 'missing');
    await refused(phone, back('k1', true), 'invalid', 'op');
    await refused(phone, back('inc', true, 'nope'), 'missing');
    await refused(phone, back('inc', true, 'late'), 'invalid', 'of');
    await refused(phone, back('inc', true, 'inc'), 'invalid', 'of');
    await cycle(back('inc', true, 'buy'), 'повернення покупки', /не повернення → повернення/);
    await mac.page.evaluate(() => { markRefund('inc'); });
    await mac.page.locator('#modal').getByText('Навушники').click();
    await mac.page.locator('#modal').waitFor({state: 'hidden'});
    await same('повернення = вікно «Це повернення»');
    assert.deepEqual(await phone.page.evaluate(() => [RFN.inc, TXCAT.inc]), ['buy', ['Техніка', 'Техніка']]);
    await cycle(back('inc', false), '«не повернення»');
    assert.equal(await phone.page.evaluate(() => RFN.inc), 0);
    await ok(phone, back('inc', true));
    assert.equal(await phone.page.evaluate(() => RFN.inc), 1);

    /* ── новий борг ── */
    const debtCmd = (extra = {}) => ({debt_add: {who: 'Ірина', amount: 250.555, date: today9, note: 'готівкою', ...extra}});
    await refused(phone, debtCmd({amount: 0.001}), 'invalid', 'amount');
    await refused(phone, debtCmd({date: '2099-02-30'}), 'invalid', 'date');
    const debt = await cycle(debtCmd(), 'новий борг', /— → 250,56 ₴/);
    await mac.page.evaluate(() => { go('overview'); debtEdit(); });
    await modal(mac, {0: 'Ірина', 1: '250.555', 2: today9, 3: 'готівкою'});
    const debts = async app => plain((await look(app)).debtsMan.find(d => d.who === 'Ірина'));
    assert.deepEqual(await debts(phone), await debts(mac), 'борг = «+ Борг»');
    await phone.page.evaluate(() => { DEBTM.find(d => d.who === 'Ірина').amount = 1; saveDebtsMan(); });
    await refused(phone, {undo: {of: debt.id}}, 'changed');

    /* ── готівка ── */
    const cash = (extra = {}) => ({cash_add: {income: false, name: 'Ринок', amount: 12.5, ccy: 'USD', date: today9,
      cat: 'Продукти', sub: null, ...extra}});
    await refused(phone, cash({date: await ago(-1)}), 'invalid', 'date');
    await refused(phone, cash({amount: 0.0001, ccy: 'UAH'}), 'invalid', 'amount');
    await phone.page.evaluate(() => { window.__fxKeep = window.FX_NOW; window.__rate = typeof RATE_NOW !== 'undefined' ? {...RATE_NOW} : null;
      window.FX_NOW = {}; if (window.__rate) delete RATE_NOW.EUR; });
    await refused(phone, cash({ccy: 'EUR'}), 'invalid', 'ccy');
    await phone.page.evaluate(() => { window.FX_NOW = window.__fxKeep; if (window.__rate) Object.assign(RATE_NOW, window.__rate); });
    const month = () => phone.page.evaluate(async () => (await phoneData()).month.exp);
    const before = await month();
    const paid = await cycle(cash(), 'готівка', /— → −12,50 USD/);
    assert.equal(paid.done.receipt.uah, 500, 'гривня за курсом Mac');
    const manual = await phone.page.evaluate(() => MANUAL[0].id);
    assert.ok(await phone.page.evaluate(id => TX.includes(MANUAL[0]) && MANUAL[0].id === id, manual), 'той самий обʼєкт у TX і MANUAL');
    assert.equal(await month() - before, 500, 'у підсумку місяця');
    await phone.page.evaluate(() => openTx({q: 'Ринок'}));
    await phone.page.locator(`.txrow[data-id="${manual}"]`).waitFor();
    assert.equal(await phone.page.evaluate(() => Object.keys(window.__ph.disk.manualTx[0]).filter(k => k[0] === '_').length), 0, 'кеш на диск не їде');
    await mac.page.evaluate(() => { addManualTx(); });
    await modal(mac, {0: 'Ринок', 1: '500', 2: today9, 3: 'Продукти', 4: ''});
    const cashRow = async app => plain((await look(app)).manualTx[0]);
    assert.deepEqual(await cashRow(phone), await cashRow(mac), 'готівка = «Нова операція»');
    await ok(phone, {undo: {of: paid.id}});
    assert.equal(await month(), before, 'після скасування — ні');
    assert.equal(await phone.page.locator(`.txrow[data-id="${manual}"]`).count(), 0, 'і з «Операцій» зникла');
    /* Щось навішене — прибирати вже не можна. */
    const busy = await ok(phone, cash());
    const id = await phone.page.evaluate(() => MANUAL[0].id);
    for (const [put, drop] of [[`TXNOTE`, `'x'`], [`TXCAT`, `['a','a']`], [`TXTAG`, `'debt'`], [`TXDEBT`, `{who:'',back:false}`],
      [`RFN`, `1`]]) {
      await phone.page.evaluate(`${put}[${JSON.stringify(id)}] = ${drop}`);
      await refused(phone, {undo: {of: busy.id}}, 'changed');
      await phone.page.evaluate(`delete ${put}[${JSON.stringify(id)}]`);
    }
    await phone.page.evaluate(id => { RFN.inc = id; }, id);
    await refused(phone, {undo: {of: busy.id}}, 'changed');
    await phone.page.evaluate(id => { RFN.inc = 1; SUBS_MAN[0].txIds = [id]; }, id);
    await refused(phone, {undo: {of: busy.id}}, 'changed');
    await phone.page.evaluate(id => { SUBS_MAN[0].txIds = [];
      INVCLOG.unshift({no: 'INV-CASH', date: todayISO(), total: 1, ccy: 'UAH', paid: {date: todayISO(), auto: true, tx: id}}); }, id);
    await refused(phone, {undo: {of: busy.id}}, 'changed');        // рахунок лишився б оплаченим нічим
    await phone.page.evaluate(() => { INVCLOG.shift(); });
    /* Режим скріншоту ховає суму в списку змін, а в записі вона справжня. */
    const seen = await phone.page.evaluate(id => { const e = store.get('phoneDone', []).find(x => x.id === id);
      scrnToggle(true); const hid = phcLine(e).text; scrnToggle(false); return [hid, phcLine(e).text]; }, busy.id);
    assert.ok(seen[0].includes('−••,•• USD') && seen[1].includes('−12,50 USD'), String(seen));
    await ok(phone, {undo: {of: busy.id}});

    /* ── видалити додане вручну ── */
    const del = op => ({op_delete: {op}});
    await refused(phone, del('nope'), 'missing');
    await refused(phone, del('dup'), 'changed');
    await refused(phone, del('buy'), 'invalid', 'op');             // банківська повернулася б із виписки
    const own = [];
    for (const app of [phone, mac]) {
      await app.page.evaluate(() => { MANUAL.splice(0); for(let i = TX.length; i--;) if(TX[i].manual) TX.splice(i, 1); saveManual(); });
      own.push(await app.page.evaluate(() => { for(const name of ['Перша', 'Зайва', 'Третя']){
        const m = manualRow({date: todayISO(), name, uah: 70, income: false, cat: 'Перекази'}); MANUAL.push(m); TX.push(m); }
        saveManual(); const id = MANUAL[1].id;
        setTxNote(id, 'за чай'); setTxTag(id, 'debt'); setTxDebt(id, {who: 'Марко'}); TXCAT[id] = ['Інше', 'Інше']; saveTxCats();
        RFN.inc = id; saveRfn(); invalidate(); render(); return id; }));
    }
    const [mine, theirs] = own;
    const owes = () => phone.page.evaluate(() => debtItems().filter(x => x.who === 'Марко').length);
    const spent = await month();
    assert.equal(await owes(), 1);
    await phone.page.evaluate(id => { INVCLOG.unshift({no: 'INV-DEL', date: todayISO(), total: 1, ccy: 'UAH',
      paid: {date: todayISO(), auto: true, tx: id}}); }, mine);
    await refused(phone, del(mine), 'invalid', 'paid');            // рахунок лишився б оплаченим нічим
    const unpaid = await ok(phone, {invoice_paid: {no: 'INV-DEL', was: await ago(0), to: null}});
    /* Прибирається операція з боргом, а примітка й мітка чекають: скасування повертає її такою, як була. */
    const gone = await cycle(del(mine), 'видалення', /Видалення · Зайва.*−70,00 UAH → видалено/);
    assert.equal(await owes(), 0, 'боргу за нею теж немає');
    assert.deepEqual(await phone.page.evaluate(() => [MANUAL.map(m => m.merchant), TX.filter(t => t.manual).length]), [['Перша', 'Третя'], 2]);
    assert.equal(spent - await month(), 70, 'і з витрат зникла');
    assert.equal(await phone.page.evaluate(() => RFN.inc), mine, 'повернення за неї лишається: про це каже підтвердження');
    await refused(phone, {undo: {of: unpaid.id}}, 'changed');      // оплату повернуло б разом із номером видаленої
    await refused(phone, del(mine), 'missing');
    await mac.page.evaluate(id => { delManualTx(id); }, theirs);
    await mac.page.locator('#modalYes').click();
    await mac.page.locator('#modal').waitFor({state: 'hidden'});
    const left = app => app.page.evaluate(() => [MANUAL.map(phcBare), Object.keys(TXCAT).filter(k => k.startsWith('man_'))]);
    assert.deepEqual(plain(await left(phone)), plain(await left(mac)), 'видалення = кнопка «Видалити»');
    await phone.page.waitForTimeout(600);
    assert.equal(await phone.page.evaluate(id => window.__ph.disk.manualTx.some(m => m.id === id) || id in window.__ph.disk.txCats, mine), false);
    await ok(phone, {undo: {of: gone.id}});
    assert.deepEqual(await phone.page.evaluate(id => [MANUAL[1].id === id, TX.includes(MANUAL[1]), txNote(id), txDebt(id).who, TXCAT[id]], mine),
      [true, true, 'за чай', 'Марко', ['Інше', 'Інше']], 'повернулася на місце з приміткою, боргом і категорією');
    await ok(phone, {undo: {of: unpaid.id}});
    assert.equal(await phone.page.evaluate(() => INVCLOG.shift().paid.tx), mine, 'тепер є чим оплатити');
    /* Додали, видалили й скасовують не по черзі; категорія, що зʼявилася відтоді, новіша за стару. */
    const born = await ok(phone, cash({name: 'Двічі'}));
    const twice = await phone.page.evaluate(() => MANUAL.find(m => m.merchant === 'Двічі').id);
    const cut = await ok(phone, del(twice));
    await refused(phone, {undo: {of: born.id}}, 'changed');
    await phone.page.evaluate(id => { TXCAT[id] = ['Техніка', 'Техніка']; saveTxCats(); }, twice);
    await ok(phone, {undo: {of: cut.id}});
    assert.deepEqual(await phone.page.evaluate(id => TXCAT[id], twice), ['Техніка', 'Техніка']);
    await phone.page.evaluate(id => { delete TXCAT[id]; saveTxCats(); }, twice);
    await ok(phone, {undo: {of: born.id}});
    await refused(phone, {undo: {of: cut.id}}, 'changed');
    /* Примітку цієї операції саме набирають на Mac: недописане не зникає. */
    await card(phone, mine);
    await phone.page.locator(`[data-note="${mine}"]`).pressSequentially(' і цукор');
    await refused(phone, del(mine), 'changed');
    await phone.page.evaluate(() => { document.activeElement.blur(); MANUAL.splice(0);
      for(let i = TX.length; i--;) if(TX[i].manual) TX.splice(i, 1); saveManual(); RFN.inc = 1; saveRfn(); invalidate(); render(); });

    /* ── Mac править, поки йде запис: нічого не губиться ── */
    const during = body => phone.page.evaluate(`window.__ph.during = () => { ${body} }`);
    await during(`RULES.unshift({cat:'Mac', sub:'Mac', match:'Навуш'}); store.set('rules', RULES);
      setTxNote('buy', 'з Mac'); setTxTag('k1', 'debt');`);
    await ok(phone, catCmd('k1', 'Під час', {like: 'Кавʼярня'}));
    await phone.page.waitForTimeout(600);
    const kept = await phone.page.evaluate(() => [RULES.map(r => r.cat), TXNOTE.buy, TXTAG.k1,
      window.__ph.disk.rules.map(r => r.cat), window.__ph.disk.txNotes.buy, window.__ph.disk.txTags.k1]);
    assert.deepEqual(kept.slice(0, 3), kept.slice(3), 'на диску те саме, що в памʼяті');
    assert.ok(kept[0].includes('Mac') && kept[0].includes('Під час'), 'обидва правила: ' + kept[0]);
    assert.deepEqual(kept.slice(1, 3), ['з Mac', 'debt']);
    await during(`const m = manualRow({date:${JSON.stringify(today9)}, name:'Руками', uah:5, income:false}); MANUAL.push(m); saveManual(); TX.push(m);`);
    const both = await ok(phone, cash({name: 'З телефона'}));
    assert.deepEqual(await phone.page.evaluate(() => [MANUAL.map(m => m.merchant).sort(),
      TX.filter(t => t.manual).length]), [['З телефона', 'Руками'], 2]);
    await ok(phone, {undo: {of: both.id}});
    assert.deepEqual(await phone.page.evaluate(() => [MANUAL.map(m => m.merchant), TX.filter(t => t.manual).length]), [['Руками'], 1]);

    /* ── банк ── */
    await phone.page.evaluate(() => { window.__BOOT__.hasToken = false; });
    await refused(phone, {bank_sync: {}}, 'missing');
    await phone.page.evaluate(() => { window.__BOOT__.hasToken = true; window.__syncs = 0;
      window.__DESK__.sync = () => { window.__syncs++;
        return new Promise(res => { window.__syncDone = () => res({added: 0, total: 1, skipped: 0}); }); }; });
    const bank = () => phone.page.evaluate(async () => (await phoneData()).edit.bank);
    assert.equal(await bank(), 'idle');
    const log = await phone.page.evaluate(() => store.get('phoneDone', []).length);
    const sync = await ok(phone, {bank_sync: {}});
    assert.deepEqual([sync.done.set, sync.done.receipt], [{}, {}]);
    await phone.page.waitForFunction(() => window.__syncs === 1);
    assert.equal(await bank(), 'busy');
    await ok(phone, {bank_sync: {}});
    await phone.page.waitForTimeout(300);
    assert.equal(await phone.page.evaluate(() => window.__syncs), 1, 'уже оновлює — другого запуску немає');
    assert.equal(await phone.page.evaluate(() => store.get('phoneDone', []).length), log, 'у список змін не пише');
    await phone.page.evaluate(() => window.__syncDone());
    await phone.page.waitForFunction(() => !MONO_BUSY);
    assert.equal(await bank(), 'idle');
    await refused(phone, {bank_sync: {}}, 'changed');              // щойно питали: банк має перепочити
    await phone.page.evaluate(() => { PHC_BANKED -= PHC_BANK_REST; });
    await ok(phone, {bank_sync: {}});
    await phone.page.waitForFunction(() => window.__syncs === 2);
    await phone.page.evaluate(() => window.__syncDone());
    await phone.page.waitForFunction(() => !MONO_BUSY);
    await finish();
  }
} finally {
  await browser.close();
}
console.log('phone_change: кошторис, стан, оплата й рахунок = кнопки; відмови без змін, повтор номера, невдалий запис і повільний state_set, скасування, документ, чужий текст, підписки, операції, борги, готівка, видалення, банк, Налаштування — OK');
