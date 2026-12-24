// Баги аудиту 22.12.2026 у розрахунках і MCP (частина C плану): суми, що
// виходили неправильними без жодного сигналу людині.
//  C1 — будь-яке зарахування від знайомого мерчанта ставало «поверненням»;
//  C2 — сторно дивіденду чи повернення податку додавались замість відніматись;
//  C3 — довгоживучий MCP не бачив нової виписки;
//  C4 — дохід ФОП у MCP рахував перекази собі й замінені рахунки;
//  C5 — дохідність у MCP розходилась із застосунком і складала різні валюти;
//  C6 — «сьогодні» бралось за UTC.
// Лише штучні дані; теки — у .test-artifacts/calcfix, і GROSHI_DIR задається
// кожному дочірньому процесу: інакше tools.js мовчки пішов би в живу теку апки.
// Окрема секція: node tests/calcfix.mjs C3
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import fs from 'node:fs';
import path from 'node:path';

const require = createRequire(import.meta.url);
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const art = path.join(root, '.test-artifacts', 'calcfix');
fs.rmSync(art, {recursive: true, force: true});
const toolsPath = path.join(root, 'mcp', 'tools.js');
const normPath = path.join(root, 'mcp', 'mononorm.js');

const mk = (name, files = {}) => {
  const d = path.join(art, name);
  fs.mkdirSync(d, {recursive: true});
  for (const [f, v] of Object.entries(files)) fs.writeFileSync(path.join(d, f), JSON.stringify(v));
  return d;
};
const node = (dir, code, env = {}) => {
  const r = spawnSync(process.execPath, ['-e', code],
    {env: {...process.env, GROSHI_PSEUDO: '', ...env, GROSHI_DIR: dir}, encoding: 'utf8', timeout: 20000});
  assert.equal(r.status, 0, r.stderr);
  return r.stdout;
};
// uk-UA ставить нерозривні пробіли між розрядами — зводимо до звичайних
const tool = (dir, name, args = {}, env = {}) =>
  node(dir, `process.stdout.write(require(${JSON.stringify(toolsPath)}).T.${name}.run(${JSON.stringify(args)}))`, env)
    .replace(/[\u00a0\u202f]/g, ' ');
const sec = iso => Date.parse(iso + 'T12:00:00Z') / 1000;
const kop = v => Math.round(v * 100);
const item = (id, date, amount, description, extra = {}) => ({id, time: sec(date), amount: kop(amount),
  operationAmount: kop(amount), currencyCode: 980, description, balance: 100000, ...extra});

const only = process.argv.slice(2);
const failed = [];
async function section(id, fn) {
  if (only.length && !only.includes(id)) return;
  try { await fn(); console.log(`${id}: OK`); }
  catch (e) { failed.push(id); console.log(`${id}: FAIL — ${e.message}`); }
}

/* ── C1: що вважати поверненням ───────────────────────────────────── */
await section('C1', () => {
  global.window = {};
  require(normPath);
  const M = {mcc: 5411};
  const usd = {mcc: 5411, currencyCode: 840, operationAmount: -49999};
  // назви сценаріїв навмисне не є підрядками одна одної: спорідненість — через includes
  const items = [
    item('a-buy', '2026-03-01', -100, 'Альфа', M), item('a-in', '2026-03-05', 20000, 'Альфа', M),
    item('b-buy', '2026-03-01', -1000, 'Бета', M), item('b-in', '2026-03-06', 300, 'Бета', M),
    item('c1', '2026-03-01', -100, 'Гама', M), item('c2', '2026-03-02', -200, 'Гама', M),
    item('c3', '2026-03-03', -300, 'Гама', M), item('c-in', '2026-03-07', 550, 'Гама', M),
    item('d-buy', '2026-03-01', -500, 'Дельта', M), item('d-in', '2026-03-08', 900, 'Скасування. Дельта', M),
    item('e-buy', '2026-03-01', -20000, 'Епсилон', usd),
    item('e-in', '2026-03-09', 21000, 'Епсилон', {...usd, operationAmount: 49999}),
    item('f-old', '2025-10-01', -9000, 'Жовтень', M), item('f-buy', '2026-03-01', -50, 'Жовтень', M),
    item('f-in', '2026-03-10', 4000, 'Жовтень', M),
  ];
  const tx = window.monoNormalize({accounts: [{id: 'a1', title: 'Чорна', currencyCode: 980, currency: 980}], items: {a1: items}});
  const by = Object.fromEntries(tx.map(t => [t.id, t]));
  assert.ok(!by['a-in'].refund, '100 ₴ → 20 000 ₴ без слова про повернення визнано поверненням');
  assert.ok(!by['a-buy'].refunded, 'покупку на 100 ₴ позначено поверненою');
  assert.equal(by['b-in'].refundOf, 'b-buy', 'часткове повернення');
  assert.ok(by['c-in'].refund, 'одне зарахування за три покупки в межах їхньої суми');
  assert.ok(by['d-in'].refund, '«Скасування. X» на більшу суму');
  assert.ok(by['e-in'].refund, 'рівна сума у валюті за іншого курсу');
  assert.ok(!by['f-in'].refund, 'витрати старші 90 діб не мусять рахуватись у межу');
});

/* ── C2: знаки грошових операцій IBKR ─────────────────────────────── */
await section('C2', async () => {
  const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
  const rows = [
    ['Dividends', 100], ['Dividends', -40], ['Withholding Tax', -15], ['Withholding Tax', 5],
    ['Other Fees', -2], ['Other Fees', 1], ['Broker Interest Received', 3], ['Broker Interest Paid', -1],
    ['Deposits/Withdrawals', 500], ['Deposits/Withdrawals', -100],
  ].map(([type, amount], i) => `<CashTransaction transactionID="S${i}" type="${type}" amount="${amount}" dateTime="202603${String(i + 1).padStart(2, '0')}" symbol="TEST" currency="USD"/>`).join('');
  const xml = `<FlexQueryResponse><FlexStatements><FlexStatement accountId="TEST" currency="USD" toDate="20260401"><CashTransactions>${rows}</CashTransactions></FlexStatement></FlexStatements></FlexQueryResponse>`;
  const browser = await chromium.launch({executablePath: process.env.CHROMIUM || undefined});
  let ivt;
  try {
    const page = await browser.newPage();
    await page.addScriptTag({path: path.join(root, 'desktop/dist/invnorm.js')});
    ivt = await page.evaluate(x => window.invNormalize({ibkrXml: x}).ivt, xml);
  } finally { await browser.close(); }
  assert.deepEqual(ivt.map(t => [t.type, t.amount]), [
    ['div', 100], ['div', -40], ['tax', 15], ['tax', -5], ['fee', 2], ['fee', -1],
    ['interest', 3], ['interest', -1], ['deposit', 500], ['withdraw', 100],
  ], 'знаки грошових операцій');
  const out = tool(mk('c2', {'inv_cache.json': {data: {pos: [], ivt, navh: []}}}), 'portfolio_dividends');
  assert.match(out, /2026: 60 \$/, 'сторно дивіденду не відняте:\n' + out);
  assert.match(out, /податку у джерела за весь час: 10 \$/, 'повернення податку не відняте:\n' + out);
});

/* ── C3: MCP бачить свіжу виписку ─────────────────────────────────── */
await section('C3', () => {
  const raw = {accounts: [{id: 'a1', title: 'Чорна', currency: 980}],
    items: {a1: [item('op-old', '2026-03-01', -100, 'Крамниця стара', {mcc: 5411})]}};
  const dir = mk('c3', {'mono_raw.json': raw, 'state.json': {}, 'legacy.json': []});
  const out = JSON.parse(node(dir, `
    const fs = require('fs'), path = require('path');
    global.window = {};
    require(${JSON.stringify(normPath)});          // той самий модуль візьме tools.js
    const real = window.monoNormalize;
    let runs = 0;
    window.monoNormalize = (...a) => { runs++; return real(...a); };
    const m = require(${JSON.stringify(toolsPath)});
    let clock = 1800000000;                        // явний mtime: два записи поспіль не злипаються
    const put = (name, v) => { const p = path.join(process.env.GROSHI_DIR, name);
      fs.writeFileSync(p, JSON.stringify(v)); clock += 10; fs.utimesSync(p, clock, clock); };
    const raw = ${JSON.stringify(raw)};
    const snap = () => ({ids: m.txAll().map(t => t.id), cat: m.txAll()[0].category || m.txAll()[0].cat, runs});
    const res = [snap()];
    raw.items.a1.push(${JSON.stringify(item('op-new', '2026-03-02', -200, 'Крамниця нова', {mcc: 5411}))});
    put('mono_raw.json', raw); res.push(snap());
    put('state.json', {txCats: {'op-old': ['Ручна', 'Ручна']}}); res.push(snap());
    put('state.json', {}); res.push(snap());
    put('legacy.json', [{id: 'n1', date: '2020-01-01', dir: 'expense', amount: 5, merchant: 'Давня', cat: 'Інше'}]);
    res.push(snap());
    process.stdout.write(JSON.stringify(res));`));
  const [first, afterRaw, manual, cleared, legacy] = out;
  assert.deepEqual(first.ids, ['op-old']);
  assert.deepEqual(afterRaw.ids, ['op-old', 'op-new'], 'нова операція не видна в тому ж процесі');
  assert.equal(manual.cat, 'Ручна', 'ручна категорія не накладена після зміни state.json');
  assert.equal(manual.runs, afterRaw.runs, 'зміна state.json не мусить запускати нормалізацію');
  assert.equal(cleared.cat, first.cat, 'знята ручна категорія не повернулась до банківської');
  assert.deepEqual(legacy.ids, ['n1', 'op-old', 'op-new'], 'зміну legacy.json не помічено');
});

/* ── C4: дохід ФОП і замінені рахунки ─────────────────────────────── */
await section('C4', () => {
  const own = 'UA' + '1'.repeat(27);
  const raw = {accounts: [{id: 'f', title: 'ФОП', currency: 980, iban: 'UA' + '2'.repeat(27)},
      {id: 'c', title: 'Чорна', currency: 980, iban: own}],
    items: {f: [
      item('cl', '2026-02-01', 10000, 'Клієнт Перший'),
      item('ex', '2026-02-02', 3000, 'Клієнт Другий'),
      item('mv', '2026-02-03', 5000, 'З власної картки', {counterIban: own}),
      item('sp', '2026-02-04', -700, 'Хостинг', {mcc: 7372}),
      item('rf', '2026-02-05', 700, 'Хостинг', {mcc: 7372}),
    ]}};
  const state = {invcLog: [
    {no: 'INV-1', client: 'A', total: 10, ccy: 'USD', date: '2026-02-01', paid: null, void: {date: '2026-02-02', by: 'INV-2'}},
    {no: 'INV-2', client: 'A', total: 12, ccy: 'USD', date: '2026-02-02', paid: null},
    {no: 'INV-3', client: 'A', total: 5, ccy: 'USD', date: '2026-02-03', paid: {date: '2026-02-09'}},
  ]};
  const s = {v: 1, built: new Date().toISOString(), today: '2026-03-01', tx: {
    cl: {c: 'Дохід', k: 'income'}, ex: {c: 'Дохід', k: 'excluded'},
    mv: {c: 'Між рахунками', k: 'move'}, rf: {c: 'AI та софт', k: 'refund'},
    pv: {c: 'Дохід', k: 'income', raw: {date: '2026-02-06', dir: 'income', amount: 2000, merchant: 'Платник', account: 'ФОП'}},
  }};
  const bare = tool(mk('c4-bare', {'mono_raw.json': raw, 'state.json': state}), 'fop_and_invoices', {year: '2026'});
  assert.match(bare, /Разом: дохід 13 000 ₴/, 'без знімка перекази й повернення пораховано доходом:\n' + bare);
  assert.match(bare, /без внутрішніх переказів і повернень/, 'без знімка потрібна примітка:\n' + bare);
  assert.match(bare, /3 у журналі, 1 без оплати/, 'замінений рахунок пораховано неоплаченим:\n' + bare);
  assert.match(bare, /INV-1 .*не рахується/, 'замінений рахунок:\n' + bare);
  assert.doesNotMatch(bare, /INV-1 .*ЧЕКАЄ/);
  const full = tool(mk('c4-snap', {'mono_raw.json': raw, 'state.json': state, 'advice_cache.json': s}),
    'fop_and_invoices', {year: '2026'});
  assert.match(full, /Разом: дохід 12 000 ₴/, 'дохід не як в апці:\n' + full);
  // знімок покриває лише останній рік: старші рядки мусять мати запасне правило, а не 0
  const part = tool(mk('c4-part', {'mono_raw.json': raw, 'state.json': state,
    'advice_cache.json': {...s, tx: {}}}), 'fop_and_invoices', {year: '2026'});
  assert.match(part, /Разом: дохід 13 000 ₴/, 'операції поза знімком:\n' + part);
  assert.match(part, /поза знімком/, 'про операції поза знімком треба сказати:\n' + part);
});

/* ── C5: дохідність як у застосунку, валюти не складаються ────────── */
const pct = n => (n >= 0 ? '+' : '−') + Math.abs(n).toFixed(1) + '%';
const days = (a, b) => (Date.parse(b) - Date.parse(a)) / 864e5;
/* Незалежний розрахунок за формулою з app.template.html («дохідність: Дітц»):
   усе в гривні через kfx, потоки строго після першої дати. */
function expected(navh, ivt, rates) {
  const kfx = c => (c === 'UAH' ? 1 : rates[c]);
  const d0 = navh[0].date, d1 = navh.at(-1).date;
  const n = Math.round(days(d0, d1));
  const V0 = navh[0].value * kfx(navh[0].ccy), V1 = navh.at(-1).value * kfx(navh.at(-1).ccy);
  const moves = ivt.filter(t => (t.type === 'deposit' || t.type === 'withdraw') && t.date > d0)
    .map(t => ({date: t.date, v: (t.type === 'deposit' ? 1 : -1) * t.amount * kfx(t.ccy)}));
  const flows = moves.filter(f => f.date <= d1);
  const netF = flows.reduce((s, f) => s + f.v, 0);
  const wsum = flows.reduce((s, f) => s + f.v * days(f.date, d1) / n, 0);
  const twr = (V1 - V0 - netF) / (V0 + wsum);
  const cf = [{d: d0, v: -V0}, ...moves.map(f => ({d: f.date, v: -f.v})), {d: d1, v: V1}];
  const npv = r => cf.reduce((s, c) => s + c.v / Math.pow(1 + r, days(d0, c.d) / 365), 0);
  let lo = -0.95, hi = 9;
  for (let i = 0; i < 80; i++) { const m = (lo + hi) / 2; (npv(lo) * npv(m) <= 0) ? hi = m : lo = m; }
  return {twr: pct(twr * 100), ann: pct((Math.pow(1 + twr, 365 / n) - 1) * 100), xirr: pct((lo + hi) / 2 * 100),
    net: Math.round(netF / kfx(navh.at(-1).ccy))};
}
await section('C5', () => {
  const nav = (date, value) => ({date, value, ccy: 'USD'});
  const navh = [nav('2026-01-01', 10000), nav('2026-02-01', 16000), nav('2026-03-01', 16500), nav('2026-07-01', 18000)];
  const mv = (type, date, amount, ccy = 'USD') => ({type, date, amount, ccy});
  const rates = {USD: 40, EUR: 46};
  const usd = [mv('deposit', '2026-01-01', 5000), mv('deposit', '2026-01-20', 4000), mv('withdraw', '2026-03-15', 500)];
  const eur = [usd[0], mv('deposit', '2026-01-20', 4000, 'EUR'), usd[2]];
  const run = (name, ivt, fx, nh = navh) => {
    const files = {'inv_cache.json': {data: {pos: [], ivt, navh: nh}}};
    if (fx) files['fx.json'] = {at: sec('2026-07-01'), rates};
    return tool(mk(name, files), 'portfolio_performance');
  };
  const check = (out, ivt, what) => {
    const e = expected(navh, ivt, rates);
    assert.ok(out.includes(`TWR за період: ${e.twr} · річними ${e.ann}`), `${what}: TWR ${e.twr}, річними ${e.ann}\n${out}`);
    assert.ok(out.includes(`XIRR за весь час: ${e.xirr}`), `${what}: XIRR ${e.xirr}\n${out}`);
    assert.equal(+out.match(/Внески за період: ([+−][\d ]+)/)[1].replace(/ /g, '').replace('−', '-'), e.net, `${what}: внески\n${out}`);
  };
  // доларові дані без fx.json: курс не потрібен, внесок першого дня вже сидить у NAV
  const plain = run('c5-usd', usd, false);
  check(plain, usd, 'внесок у перший день вікна');
  assert.doesNotMatch(plain, /⚠/);
  check(run('c5-eur', eur, true), eur, 'внесок у EUR за NAV у USD');
  const bare = run('c5-nofx', eur, false);
  assert.match(bare, /⚠.*курсу.*EUR/i, 'немає курсу — мусить бути попередження:\n' + bare);
  assert.doesNotMatch(bare, /TWR за період:|XIRR за весь час:|Внески за період:/, 'без курсу EUR відсотки були б неправдою:\n' + bare);
  // потік після останньої точки NAV: у вікно не входить, а XIRR (як в апці) бере всі після першої дати
  const late = [...usd, mv('deposit', '2026-07-10', 1000)];
  check(run('c5-late', late, false), late, 'потік після останньої дати NAV');
  const none = run('c5-noflows', [], false);
  assert.match(none, /XIRR за весь час/, 'XIRR без внесків (перший потік — початкова вартість):\n' + none);

  const div = (type, symbol, amount, ccy) => ({type, symbol, amount, ccy, date: '2026-02-10'});
  const d = tool(mk('c5-div', {'inv_cache.json': {data: {navh: [],
    pos: [{symbol: 'AAA', qty: 10, ccy: 'USD'}, {symbol: 'BBB', qty: 10, ccy: 'EUR'}],
    ivt: [div('div', 'AAA', 10, 'USD'), div('div', 'BBB', 20, 'EUR'), div('tax', 'BBB', 3, 'EUR')]}},
    'quotes.json': {fetched: sec('2026-07-01'), quotes: {AAA: {divRate: 2}, BBB: {divRate: 5}}}}), 'portfolio_dividends');
  assert.match(d, /2026: 10 \$ · 20 EUR/, 'дивіденди різних валют складено:\n' + d);
  assert.match(d, /податку у джерела за весь час: 3 EUR/, 'податок за валютами:\n' + d);
  assert.match(d, /BBB: 20 EUR/);
  const fwd = d.split('\n').find(l => l.startsWith('ПРОГНОЗ'));
  assert.ok(fwd?.includes('20 $ (2 $/міс)') && fwd.includes('50 EUR (4 EUR/міс)'), 'прогноз за валютами:\n' + d);
});

/* ── C6: «сьогодні» — за місцевим часом ───────────────────────────── */
await section('C6', () => {
  // пояс, у якому прямо зараз місцева дата не збігається з UTC
  const [TZ, off] = new Date().getUTCHours() >= 10 ? ['Pacific/Kiritimati', 14] : ['Etc/GMT+12', -12];
  const local = new Date(Date.now() + off * 3600e3).toISOString().slice(0, 10);
  const dir = mk('c6', {'advice_cache.json': {v: 1, built: new Date().toISOString(), today: local,
    months: [{ym: '2026-01', full: true, inc: 1, exp: 1, moves: 0, invest: 0, people: 0, cash: 0}]}});
  const out = tool(dir, 'money_flow', {}, {TZ});
  assert.doesNotMatch(out, /застарів/, `${TZ}: знімок з місцевим «сьогодні» ${local} названо застарілим`);
});

/* ── C7: портфель і угоди не складають валюти як долари ───────────── */
await section('C7', () => {
  const stock = (symbol, ccy, avgCost, price) => ({symbol, kind: 'stock', ccy, qty: 10, avgCost, price, value: 10 * price});
  const aaa = stock('AAA', 'USD', 100, 110), bbb = stock('BBB', 'EUR', 100, 90);
  const cash = {symbol: 'EUR', kind: 'cash', ccy: 'EUR', qty: 1, value: 500, price: 500};
  const inv = pos => ({data: {pos, ivt: [], navh: []}});
  const usdOnly = {'USD:2026-07-01': 40}, both = {...usdOnly, 'EUR:2026-07-01': 50};
  const bad = [];
  const want = (ok, what, out) => { if (!ok) bad.push(`${what}\n${out}`); };

  const conv = tool(mk('c7-conv', {'inv_cache.json': inv([aaa, bbb]), 'nbu_rates.json': both}), 'portfolio');
  want(conv.includes('Папери: вкладено 2 250 $ → зараз 2 225 $ (−1.1%, −25 $)'), 'portfolio «Папери»: євро додано як долари', conv);

  const miss = tool(mk('c7-miss', {'inv_cache.json': inv([aaa, bbb, cash]), 'nbu_rates.json': usdOnly,
    'state.json': {invTargets: {BBB: 30}}}), 'portfolio');
  want(/⚠.*курсу.*EUR/.test(miss) && !miss.includes('1:1'), 'portfolio без курсу: попередження, а не 1:1', miss);
  want(miss.includes('Разом активів: 1 100 $') && !miss.includes('вільні кошти'), 'portfolio без курсу: євро в доларовому підсумку', miss);
  want(miss.includes('Папери: вкладено 1 000 $ → зараз 1 100 $ (+10.0%, +100 $)'), 'portfolio «Папери» без курсу', miss);
  const row = miss.split('\n')[miss.split('\n').indexOf('BBB') + 1] || '';
  want(row.includes('900 EUR') && !row.includes('% портфеля'), 'позиція без курсу: видна у своїй валюті й без частки', miss);
  want(!miss.includes('зараз 0.0%') && !/BBB: ціль 30% · зараз/.test(miss), 'цільова частка без курсу — не нуль', miss);

  const lone = tool(mk('c7-lone', {'inv_cache.json': inv([bbb])}), 'portfolio');
  want(!/Разом активів: (0|900) \$/.test(lone), 'жодного курсу: не друкувати ні 0, ні 1:1', lone);

  const usd = tool(mk('c7-usd', {'inv_cache.json': inv([aaa])}), 'portfolio');
  want(!usd.includes('⚠') && usd.includes('Разом активів: 1 100 $') && usd.includes('(+10.0%, +100 $)'), 'доларовий портфель без курсів', usd);

  const sell = (amount, ccy) => ({type: 'sell', symbol: 'X', date: '2026-02-01', qty: 1, price: 1, amount: 1, pnl: amount, ccy});
  const tr = tool(mk('c7-trades', {'inv_cache.json': {data: {pos: [], navh: [], ivt: [sell(100, 'USD'), sell(-30, 'EUR')]}}}), 'portfolio_trades');
  const year = tr.split('\n').find(l => l.trim().startsWith('2026:')) || '';
  want(year.includes('+100 $') && year.includes('−30 EUR') && year.includes('продажів 2'), 'portfolio_trades: реалізований результат складено між валютами', tr);

  // фільтр стосується і підсумку: інакше під угодами одного тікера стояв би результат усього портфеля
  const two = {data: {pos: [], navh: [], ivt: [{...sell(100, 'USD'), date: '2025-02-01'}, {...sell(7, 'USD'), symbol: 'Y'}]}};
  const only = tool(mk('c7-filter', {'inv_cache.json': two}), 'portfolio_trades', {symbol: 'Y'});
  want(only.includes('2026: +7 $') && !only.includes('2025:'), 'portfolio_trades: результат не враховує фільтр', only);

  // папір без ціни входу не порівнюємо: він є лише в «зараз» і роздуває відсоток
  const gift = {...stock('CCC', 'USD', null, 50)};
  const part = tool(mk('c7-nocost', {'inv_cache.json': inv([aaa, gift])}), 'portfolio');
  want(part.includes('Папери: вкладено 1 000 $ → зараз 1 100 $ (+10.0%, +100 $)') && /без ціни входу.*CCC/.test(part)
    && part.includes('Разом активів: 1 600 $'), 'portfolio «Папери»: позиція без ціни входу', part);

  // довгоживучий сервер: курс зʼявився — попередження мусить зникнути
  const dir = mk('c7-live', {'inv_cache.json': inv([aaa, bbb]), 'nbu_rates.json': usdOnly});
  const [before, after] = JSON.parse(node(dir, `
    const fs = require('fs'), path = require('path');
    const m = require(${JSON.stringify(toolsPath)});
    const a = m.T.portfolio.run({});
    const p = path.join(process.env.GROSHI_DIR, 'nbu_rates.json');
    fs.writeFileSync(p, ${JSON.stringify(JSON.stringify(both))});
    fs.utimesSync(p, 1800000000, 1800000000);
    process.stdout.write(JSON.stringify([a, m.T.portfolio.run({})]));`));
  want(before.includes('⚠') && !after.includes('⚠'), 'попередження про курс прилипає після появи курсу', after);

  assert.ok(!bad.length, `${bad.length} місць:\n` + bad.join('\n---\n'));
});

if (failed.length) { console.log('calcfix: FAIL ' + failed.join(' ')); process.exit(1); }
console.log('calcfix: OK');
