// Суми й дати на екрані: звірка рахунків, квартал Q4, живий курс, підписки,
// людські числа, дата рахунку, сума прописом, місцевий «сьогодні», сторно брокера.
// Кожна перевірка незалежна (своя сторінка); одну запускає ONLY=B6.
// Лише штучні дані; міст Tauri підмінений.
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {openDesktop} from './helpers/desktop-boot.mjs';

const require = createRequire(import.meta.url);
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const browser = await chromium.launch({executablePath: process.env.CHROMIUM || undefined});

async function open({state = {}, time = null} = {}) {
  const proxy = {newContext: async o => {
    const ctx = await browser.newContext(time ? {...o, timezoneId: 'Europe/Kyiv'} : o);
    if (time) await ctx.clock.install({time: new Date(time)});
    return ctx;
  }};
  return openDesktop(proxy, {width: 1400, state});
}
const modalOpen = page => page.evaluate(() => !el('modal').hidden && el('modal').classList.contains('on'));
const flat = s => String(s).replace(/\s+/g, ' ');
const dep = (id, date, amount, extra = {}) => ({id, date, time: '10:00', merchant: 'Штучне зарахування', amount, dir: 'income', cat: 'Дохід', sub: '', account: 'Test', ...extra});
const invc = (no, date, total, extra = {}) => ({no, date, client: 'TEST CLIENT', total, ccy: 'UAH', paid: null, lang: 'en', biz: '', ...extra});

const checks = {
  async B6() {
    const {ctx, page, errors} = await open({time: '2026-12-22T12:00:00+02:00'});
    const run = (tx, log) => page.evaluate(([tx, log]) => {
      for (let i = TX.length - 1; i >= 0; i--) if (String(TX[i].id).startsWith('t-')) TX.splice(i, 1);
      TX.push(...tx); INVCLOG = log; store.set('invcLog', INVCLOG); go('budget'); renderInvcLog();
      return INVCLOG.map(x => x.paid && x.paid.tx || (x.paid ? 'no-tx' : null));
    }, [tx, log]);
    // Одне зарахування — один рахунок, і це найдавніший (журнал іде від найновішого).
    assert.deepEqual(await run([dep('t-1', '2026-12-10', 123457)],
      [invc('B', '2026-12-05', 123457), invc('A', '2026-12-01', 123457)]), [null, 't-1'], 'одне зарахування — один рахунок');
    // Найближча сума, далі найраніша.
    assert.deepEqual(await run([dep('t-a', '2026-12-03', 120000), dep('t-b', '2026-12-04', 123457), dep('t-c', '2026-12-08', 123457)],
      [invc('A', '2026-12-01', 123457)]), ['t-b'], 'найближча сума, потім найраніша');
    // Стара автооплата без tx займає зарахування своєї дати.
    assert.equal((await run([dep('t-1', '2026-12-10', 123457)],
      [invc('B', '2026-12-05', 123457), invc('A', '2026-12-01', 123457, {paid: {date: '2026-12-10', auto: true}})]))[0], null, 'стара автооплата займає зарахування');
    // «↺» запамʼятовує зарахування; нове пропонує.
    await run([dep('t-1', '2026-12-10', 123457)], [invc('A', '2026-12-01', 123457)]);
    await page.click('#invcLogList [data-iunpay="0"]');
    assert.equal(await page.evaluate(() => !!INVCLOG[0].paid), false, '«↺» не повертає ту саму оплату');
    assert.deepEqual(await page.evaluate(() => INVCLOG[0].noTx), ['t-1']);
    assert.equal(await page.evaluate(d => { TX.push(d); renderInvcLog(); return INVCLOG[0].paid && INVCLOG[0].paid.tx; }, dep('t-2', '2026-12-12', 123457)), 't-2', 'нове зарахування пропонується');
    // Те саме командою Claude.
    await page.evaluate(() => window.__listeners.inbox({payload: [{id: 'x-1', cmd: {v: 1, op: 'invoice_paid', args: {invoice: 'A', paid: false}}}]}));
    await page.waitForFunction(() => (window.__inboxResults || []).length);
    assert.deepEqual(await page.evaluate(() => [!!INVCLOG[0].paid, INVCLOG[0].noTx]), [false, ['t-1', 't-2']], 'invoice_paid=false теж запамʼятовує');
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B7() {
    const {ctx, page, errors} = await open({time: '2027-02-05T12:00:00+02:00', state: {fopCfg: {mode: 'pct', pct: 5, vz: 1, esv: 0, accs: ['ФОП тест']}}});
    const ev = await page.evaluate(() => calEvents('2027-02').filter(e => e.kind === 'tax').map(e => [e.date, e.text]));
    assert.deepEqual(ev, [['2027-02-09', 'Декларація ФОП за Q4'], ['2027-02-19', 'Сплатити ЄП і ВЗ за Q4']]);
    const body = await page.evaluate(d => { TX.push(d); renderFop(); return el('fopBody').textContent; }, dep('t-1', '2026-11-10', 100000, {account: 'ФОП тест'}));
    assert.match(flat(body), /За Q4 2026: декларація до 09\.02, сплата до 19\.02/);
    assert.match(flat(body), /Q4 2026\s*100 000/, 'сума Q4 минулого року');
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B8() {
    const {ctx, page, errors} = await open();
    await page.evaluate(() => {
      window.__BOOT__.raw = {accounts: [{id: 'a', title: 'T', balance: 100, currency: 840, kind: 'card'}]};
      window.__rate = 40; window.__age = 7200; window.__calls = 0;
      window.__DESK__.fx = async () => { window.__calls++; return {rates: {USD: window.__rate, EUR: 45}, at: Math.floor(Date.now() / 1000) - window.__age, stale: false}; };
      FX = null;
    });
    const usd = () => page.evaluate(() => window.FX_NOW.USD);
    await page.evaluate(async () => { window.__rate = 41; await balRender(); });
    assert.equal(await usd(), 41);
    // Курс старший за годину — перечитується на «Огляді».
    await page.evaluate(() => { window.__rate = 50; window.__age = 0; go('inv'); go('overview'); });
    await page.waitForFunction(() => window.FX_NOW.USD === 50, null, {timeout: 5000}).catch(() => {});
    assert.equal(await usd(), 50, 'на Огляді курс оновився');
    // Свіжий не перечитується, і render не крутиться по колу.
    const loop = await page.evaluate(async () => {
      let n = 0; const r = window.render; window.render = (...a) => { n++; return r(...a); };
      const c = window.__calls; await balRender(); await balRender(); window.render = r;
      return [n, window.__calls - c];
    });
    assert.deepEqual(loop, [0, 0], 'свіжий курс: без перемальовувань і запитів');
    // Повернення у вікно зі старим курсом.
    // Час курсу — у секундах; інший вік дає іншу мітку, навіть коли обидва запити в одну секунду.
    await page.evaluate(() => { FX.at -= 7200; window.__rate = 55; window.__age = 60; dispatchEvent(new Event('focus')); });
    await page.waitForFunction(() => window.FX_NOW.USD === 55, null, {timeout: 5000}).catch(() => {});
    assert.equal(await usd(), 55, 'повернення у вікно перечитало курс');
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B10() {
    const {ctx, page, errors} = await open({state: {subsOn: {'TSTSUB|200': {note: 'штучна примітка'}}, subsOff: ['TSTOFF|100']}});
    const r = await page.evaluate(() => {
      const add = (m, amts) => amts.forEach((a, i) => TX.push({id: `${m}${i}-${a}`, date: `2026-0${i + 4}-05`, time: '10:00', merchant: m, amount: a, dir: 'expense', cat: 'Підписки', sub: '', mcc: '', account: 'T'}));
      add('TSTSUB', [200, 212, 214, 214]); add('TSTOFF', [100, 112, 113, 113]);
      // Два ряди одного мерчанта: точний ключ дістається своєму, а не чужому нечітко.
      add('TSTTWO', [100, 100, 100, 100]); add('TSTTWO', [130, 130, 130, 130]);
      SUBS_ON['TSTTWO|130'] = {note: 'дорожча'};
      invalidateSubs();
      const d = detected();
      return {sub: d.filter(s => s.merchant === 'TSTSUB').map(s => s.key), off: d.filter(s => s.merchant === 'TSTOFF').map(s => s.key),
        two: d.filter(s => s.merchant === 'TSTTWO').map(s => [s.amount, s.key]).sort((a, b) => a[0] - b[0]),
        mine: subsMine().filter(s => s.merchant === 'TSTSUB').map(s => s.note)};
    });
    assert.deepEqual(r.sub, ['TSTSUB|200'], 'підтверджена не злітає після подорожчання');
    assert.deepEqual(r.mine, ['штучна примітка']);
    assert.deepEqual(r.off, ['TSTOFF|100'], 'відхилена лишається відхиленою');
    assert.deepEqual(r.two, [[100, 'TSTTWO|100'], [130, 'TSTTWO|130']]);
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B11() {
    const {ctx, page, errors} = await open();
    const r = await page.evaluate(() => {
      const p = (s, v) => { const f = amtPred(s); return f ? f(v) : null; };
      const nb = String.fromCharCode(0xa0), nn = String.fromCharCode(0x202f);
      return {
        num: typeof numUA === 'function' ? ['6 200', `6${nb}200,50`, `1${nn}234.5`, '1.234,5', '1,234.5', '0,5'].map(numUA) : null,
        bad: typeof numUA === 'function' ? ['', 'abc', '12abc', '1,2,3'].map(v => Number.isNaN(numUA(v))) : null,
        a: p('6 200', 6200), b: [p('5000,50-6500,75', 6500.75), p('5000,50-6500,75', 5000)], c: [p('> 2 000', 2500), p('> 2 000', 100)],
        junk: ruleTest({amt: '12abc', match: 'x', cat: 'y'}, {merchant: 'x', amount: 12}),
        junkOnly: ruleTest({amt: 'abc', cat: 'y'}, {merchant: 'x', amount: 1}),
        nw: nwAmt('12 000,50'),
      };
    });
    assert.deepEqual(r.num, [6200, 6200.5, 1234.5, 1234.5, 1234.5, 0.5]);
    assert.deepEqual(r.bad, [true, true, true, true]);
    assert.equal(r.a, true); assert.deepEqual(r.b, [true, false]); assert.deepEqual(r.c, [true, false]);
    assert.equal(r.junk, false, 'незрозуміла сума не збігається ні з чим'); assert.equal(r.junkOnly, false);
    assert.equal(r.nw, 12000.5);
    // Форма правила не приймає незрозумілу суму.
    const n = await page.evaluate(() => { const b = RULES.length; el('rMatch').value = 'x'; el('rCat').value = 'Продукти'; el('rAmt').value = 'скільки-небудь'; el('rAdd').click(); return [RULES.length - b, document.body.textContent]; });
    assert.equal(n[0], 0, 'правило з незрозумілою сумою не створюється'); assert.match(n[1], /Суму не зрозуміло/);
    // Текстове поле форми «Нова операція».
    await page.evaluate(() => { addManualTx(); });
    await page.waitForSelector('#mff1');
    await page.fill('#mff0', 'Штучний продаж'); await page.fill('#mff1', '1 200,50');
    await page.click('#modalYes'); await page.waitForTimeout(400);
    assert.deepEqual(await page.evaluate(() => MANUAL.map(m => m.amount)), [1200.5]);
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B12() {
    const {ctx, page, errors} = await open({time: '2026-12-22T12:00:00+02:00', state: {bizProfiles: [{label: 'ФОП', name: 'Тест', addr: '', iban: 'UA00', swift: 'X', bank: 'B', tax: '0'}]}});
    await page.evaluate(() => { PROJ = [{id: 'p1', client: 'Клієнт', name: 'П', status: 'active', rate: 300, tax: 0, usd: 41, rows: [{id: 'r', task: 'a', type: 'Art', rate: 300, days: 1, ot: 0, ind: 0, note: ''}]}]; PJ_CUR = 'p1'; window.download = () => {}; });
    await page.evaluate(() => { invoiceFlow(PROJ[0]); });
    await page.waitForSelector('#mff1');
    await page.fill('#mff1', '31.02.2026'); await page.click('#modalYes'); await page.waitForTimeout(400);
    assert.equal(await page.evaluate(() => INVCLOG.length), 0, 'неіснуюча дата не приймається');
    assert.equal(await modalOpen(page), true, 'вікно лишається');
    assert.match(await page.evaluate(() => el('mfh1').textContent), /ДД\.ММ\.РРРР/);
    await page.fill('#mff1', '22.12.2026'); await page.click('#modalYes'); await page.waitForTimeout(600);
    assert.equal(await page.evaluate(() => INVCLOG[0] && INVCLOG[0].date), '2026-12-22');
    // Уже збережений рахунок із поганою датою.
    const r = await page.evaluate(() => {
      INVCLOG = [{no: 'BAD', date: 'абищо', client: 'C', total: 5, ccy: 'UAH', paid: null},
        {no: 'UA', date: '01.12.2026', client: 'C', total: 7, ccy: 'UAH', paid: null}];
      const ev = calEvents('2026-12').filter(e => e.kind === 'invc').map(e => [e.date, e.text.split(' ')[1]]);
      const od = invcOverdue().map(x => x.no);
      go('budget'); renderInvcLog();
      return {ev, od, log: el('invcLogList').textContent};
    });
    assert.deepEqual(r.ev, [['2026-12-15', 'UA']]);
    assert.deepEqual(r.od, ['UA']);
    assert.match(r.log, /BAD/); assert.doesNotMatch(r.log, /NaN/);
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B13() {
    const {ctx, page, errors} = await open();
    const r = await page.evaluate(() => ({
      a: wordsUA(99.999, 'UAH'), b: wordsUA(1.995, 'UAH'), c: wordsEN(99.999, 'USD'), d: wordsEN(1.995, 'UAH'), e: wordsUA(0.995, 'USD'),
      same: [0.995, 1.005, 1.995, 2.675, 99.999, 1000.004, 6200.5].map(v => [wordsUA(v, 'UAH').match(/(\d+) коп/)[1], fmt2(v).split(',')[1]]),
    }));
    assert.equal(r.a, 'сто гривень 00 копійок');
    assert.equal(r.b, 'дві гривні 00 копійок');
    assert.equal(r.c, 'one hundred US dollars and 00 cents');
    assert.equal(r.d, 'two hryvnias and 00 kopecks');
    assert.equal(r.e, 'один долар США 00 центів');
    for (const [w, f] of r.same) assert.equal(w, f, 'копійки прописом = копійки цифрами');
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B14() {
    const {ctx, page, errors} = await open({time: '2027-01-01T00:30:00+02:00'});
    const r = await page.evaluate(() => ({today: todayISO(), T: TODAY_ISO, built: window.__BOOT__.meta.built}));
    assert.deepEqual(r, {today: '2027-01-01', T: '2027-01-01', built: '2027-01-01'});
    const months = await page.evaluate(() => {
      window.invSet({pos: INV.pos, navh: INV.navh, fetched: INV.fetched, warn: [], ivt: [{type: 'div', symbol: 'TSTA', date: '2027-01-01', amount: 10, ccy: 'USD'}]});
      go('inv'); return [...document.querySelectorAll('#invDiv [data-dvm]')].map(x => x.dataset.dvm);
    });
    assert.equal(months.at(-1), '2027-01', 'поточний місяць у стовпчиках дивідендів');
    assert.deepEqual(errors, []);
    await ctx.close();
  },

  async B16() {
    const {ctx, page, errors} = await open({time: '2026-12-22T12:00:00+02:00'});
    const t = (type, date, amount, ccy = 'USD') => ({type, symbol: 'TSTA', date, amount, ccy});
    await page.evaluate(ivt => {
      window.invSet({pos: INV.pos, navh: INV.navh, fetched: INV.fetched, warn: [], ivt});
      go('inv');
    }, [t('div', '2026-09-01', 100), t('div', '2026-10-01', 100, 'EUR'), t('div', '2026-11-01', -20), t('tax', '2026-09-01', 15), t('tax', '2026-11-01', -3), t('fee', '2026-09-02', 5), t('fee', '2026-09-03', -1), t('deposit', '2026-08-01', 50)]);
    const txt = flat(await page.evaluate(() => el('invTax').textContent));
    assert.match(txt, /Утримано за кордоном[^₴]*?480 ₴/, 'сторно податку віднімається');
    assert.match(txt, /Комісії брокера за рік[^₴]*?160 ₴/, 'сторно комісії віднімається');
    // 100×40 + 100×45 − 20×40
    const kpi = flat(await page.evaluate(() => el('invKpis').textContent));
    assert.match(kpi, /Дивіденди за 12 міс\s*7 700 ₴/, 'різні валюти не складаються як одна');
    const next = flat(await page.evaluate(() => el('invDivNext').textContent));
    assert.match(next, /≈ 100,00/, 'оцінка не зі сторно');
    await page.evaluate(() => { [...document.querySelectorAll('#invPos .invrow')].find(n => n.textContent.includes('TSTA')).click(); });
    await page.waitForSelector('.invdet .tr2');
    const rows = await page.evaluate(() => [...document.querySelectorAll('.invdet .tr2')].map(x => x.lastElementChild.textContent.trim()));
    for (const s of ['+100,00 $', '−20,00 $', '−15,00 $', '+3,00 $', '−5,00 $', '+1,00 $', '+50,00 $'])
      assert.ok(rows.map(flat).includes(s), `немає «${s}» у ${JSON.stringify(rows)}`);
    assert.deepEqual(errors, []);
    await ctx.close();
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
console.log(failed ? `moneyfix: не пройшло ${failed}` : 'moneyfix: суми й дати — OK');
process.exit(failed ? 1 : 0);
