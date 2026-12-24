// Журнал рахунків: правка рахунку не множить очікувані надходження.
//
// Симптом, який це ловить: клієнт тричі правив один рахунок, і кожна правка
// діставала новий номер (INV-001, -002, -003). Кожен неоплачений рахунок окремо
// потрапляв у «Має прийти» календаря, тож по одному проєкту очікувалась утричі
// більша сума. Тепер при виставленні рахунку, коли по проєкту вже є
// неоплачений, апка питає: це правка (старий не рахується) чи окремий платіж.
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {fileURLToPath, pathToFileURL} from 'node:url';
import path from 'node:path';
import fs from 'node:fs';

const require = createRequire(import.meta.url);
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
fs.mkdirSync(path.join(root, '.test-artifacts'), {recursive: true});
const browser = await chromium.launch({executablePath: process.env.CHROMIUM || undefined});
try {
  for (const mode of ['browser', 'desktop']) {
    const context = await browser.newContext({viewport: {width: 1400, height: 1000}});
    await context.addInitScript(() => {
      localStorage.setItem('wizDone', 'true');
      localStorage.setItem('deskState', JSON.stringify({wizDone: true}));
    });
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    await context.route(/^https?:/, r => r.abort());
    await page.goto(pathToFileURL(path.join(root,
      mode === 'browser' ? 'app/Groshi_app.html' : 'desktop/dist/index.html')).href);
    await page.waitForFunction(() => typeof window.invoiceFlow === 'function' && typeof window.calEvents === 'function');

    // Штучні дані. download() підміняємо: файл нікуди не пишемо, лише рахуємо виклики.
    const seed = () => page.evaluate(() => {
      PROJ = [{id: 'p1', client: 'Клієнт А', name: 'Лендінг', status: 'active', rate: 300, tax: 6, usd: 41.5,
        rows: [{id: 'r1', task: 'Дизайн', type: 'Art', rate: 300, days: 8, ot: 1, ind: 0, note: ''}]}];
      PJ_CUR = 'p1'; PJ_VIEW = 'one'; pjSave();
      BIZPROF = [{label: 'Основний', name: 'PE TEST PERSON', tax: '0000000000', addr: 'Ukraine', bank: 'Test Bank',
        iban: 'UA000000000000000000000000000', swift: 'TESTUA2X'}];
      INVCLOG = []; store.set('invcLog', INVCLOG);
      window.__dl = []; window.download = (n, text) => { window.__dl.push(n); window.__html = text; };
    });
    // Очікувані оплати рахунків у календарі того місяця, на який припадає строк.
    const invcEvents = () => page.evaluate(() => {
      const ym = dstr(dnum(todayISO()) + INVC_DUE()).slice(0, 7);
      return calEvents(ym).filter(e => e.kind === 'invc').map(e => e.text);
    });
    // Виставити рахунок через справжній діалог. answer: null — питання не очікується,
    // 'replace' | 'keep' — кнопка списку, 'esc' — Esc на питанні.
    const issue = async answer => {
      await page.evaluate(() => { window.__r = 'pending'; invoiceFlow(PROJ[0]).then(() => { window.__r = 'done'; }, e => { window.__r = 'err ' + e; }); });
      await page.waitForSelector('#modal:not([hidden]) #modalYes:not([hidden])');
      await page.click('#modalYes');
      if (answer) {
        await page.waitForSelector('#modal:not([hidden]) .pickrow');
        if (answer === 'esc') await page.keyboard.press('Escape');
        else await page.click(`#modal .pickrow[data-v="${answer}"]`);
      }
      await page.waitForFunction(() => window.__r !== 'pending');
      assert.equal(await page.evaluate(() => window.__r), 'done', `${mode}: виставлення впало`);
    };
    const log = () => page.evaluate(() => INVCLOG.map(x => ({no: x.no, pj: x.pj, paid: !!x.paid, void: x.void ? x.void.by || true : null})));

    // ── 1. Перший рахунок: питання нема, у журналі звʼязок із проєктом ──
    await seed();
    await issue(null);
    let l = await log();
    assert.equal(l.length, 1, `${mode}: перший рахунок має лягти в журнал`);
    assert.equal(l[0].pj, 'p1', `${mode}: рахунок не привʼязано до проєкту`);
    assert.equal((await invcEvents()).length, 1, `${mode}: один рахунок — одна очікувана оплата`);

    // ── 2. Правка: «замінити» — старий лишається в журналі, але не рахується ──
    await issue('replace');
    l = await log();
    assert.equal(l.length, 2, `${mode}: замінений рахунок лишається в журналі`);
    assert.equal(l.filter(x => x.void).length, 1, `${mode}: рівно один замінений`);
    assert.equal(l[1].void, l[0].no, `${mode}: замінений має вказувати, ким його замінено`);
    assert.equal((await invcEvents()).length, 1, `${mode}: після правки очікується ОДНА оплата, а не дві`);
    // Третя правка — і знову одна (саме тут було «утричі»).
    await issue('replace');
    assert.equal((await invcEvents()).length, 1, `${mode}: після третьої правки очікується одна оплата`);
    assert.equal((await log()).filter(x => x.void).length, 2, `${mode}: два замінених`);

    // ── 3. «Окремий платіж»: обидва чекають оплати ──
    await issue('keep');
    assert.equal((await invcEvents()).length, 2, `${mode}: два справжні рахунки — дві очікувані оплати`);

    // ── 4. Esc: нічого не змінилося, файл не завантажено, номер не витрачено ──
    const before = await page.evaluate(() => ({n: INVCLOG.length, no: invcNo(), dl: window.__dl.length}));
    await issue('esc');
    const after = await page.evaluate(() => ({n: INVCLOG.length, no: invcNo(), dl: window.__dl.length}));
    assert.deepEqual(after, before, `${mode}: Esc на питанні мав скасувати все`);

    // ── 5. Старі записи без звʼязку з проєктом: «Не рахувати» і назад ──
    await page.evaluate(() => {
      const d = todayISO();
      INVCLOG = ['INV-2099-001', 'INV-2099-002', 'INV-2099-003'].map((no, i) =>
        ({no, date: d, client: 'TEST CLIENT', total: 1000 + i, ccy: 'UAH', paid: null, lang: 'en', biz: ''}));
      // Журнал лежить у списку проєктів, а не в картці одного — відкриваємо список.
      PJ_VIEW = 'list'; store.set('projView', 'list');
      store.set('invcLog', INVCLOG); go('budget'); renderProjects(); renderInvcLog();
    });
    assert.equal((await invcEvents()).length, 3, `${mode}: три незамінені рахунки — три оплати`);
    await page.click('#invcLogList [data-ivoid="0"]');
    await page.click('#invcLogList [data-ivoid="1"]');   // перший вже сірий: кнопка в нього інша
    assert.equal((await invcEvents()).length, 1, `${mode}: «Не рахувати» прибирає рахунок із календаря`);
    const hint = await page.textContent('#invcLogHint');
    assert.match(hint, /1 очікує оплати/, `${mode}: підпис журналу: ${hint}`);
    assert.match(hint, /2 не рахується/, `${mode}: підпис журналу про не враховані: ${hint}`);
    assert.equal(await page.locator('#invcLogList .pjline.void').count(), 2, `${mode}: замінені рядки позначені`);
    await page.click('#invcLogList [data-iunvoid="0"]');
    assert.equal((await invcEvents()).length, 2, `${mode}: «↺» повертає рахунок у очікувані`);

    // ── 6. Нагадування про прострочені й автозвірка оплати не чіпають неврахований ──
    const rec = await page.evaluate(() => {
      const old = dstr(dnum(todayISO()) - 40);
      INVCLOG = [
        {no: 'INV-2099-010', date: old, client: 'TEST CLIENT', total: 777, ccy: 'UAH', paid: null, void: {date: old}, lang: 'en', biz: ''},
        {no: 'INV-2099-011', date: old, client: 'TEST CLIENT', total: 777, ccy: 'UAH', paid: null, lang: 'en', biz: ''}];
      TX.push({id: 'tx-inv', date: todayISO(), time: todayISO() + 'T10:00:00', merchant: 'Надходження', amount: 777,
        dir: 'income', cat: 'Дохід', sub: '', conf: 'test', account: 'Test', acctype: 'white'});
      renderInvcLog();
      return {overdue: invcOverdue().map(x => x.no), paid: INVCLOG.map(x => !!x.paid)};
    });
    assert.deepEqual(rec.overdue.filter(n => n === 'INV-2099-010'), [], `${mode}: замінений у «Неоплачених рахунках»`);
    assert.deepEqual(rec.paid, [false, true], `${mode}: автозвірка має оплатити лише живий рахунок: ${JSON.stringify(rec.paid)}`);

    // ── 7. У рядку рахунку видно проєкт; старий запис без звʼязку лишається без назви ──
    await page.evaluate(() => {
      const d = todayISO();
      PROJ = [{id: 'p1', client: 'TEST CLIENT', name: 'Лендінг', status: 'active', rate: 300, tax: 6, usd: 41.5, rows: []},
              {id: 'p2', client: 'TEST CLIENT', name: 'Ролик <b>', status: 'active', rate: 300, tax: 6, usd: 41.5, rows: []}];
      INVCLOG = [
        {no: 'INV-2099-020', pj: 'p2', date: d, client: 'TEST CLIENT', total: 500, ccy: 'USD', paid: null, lang: 'en', biz: ''},
        {no: 'INV-2099-021', pj: 'p1', date: d, client: 'TEST CLIENT', total: 600, ccy: 'USD', paid: null, lang: 'en', biz: ''},
        {no: 'INV-2099-022', date: d, client: 'TEST CLIENT', total: 700, ccy: 'USD', paid: null, lang: 'en', biz: ''},
        {no: 'INV-2099-023', pj: 'gone', date: d, client: 'TEST CLIENT', total: 800, ccy: 'USD', paid: null, lang: 'en', biz: ''}];
      PJ_VIEW = 'list'; store.set('projView', 'list'); pjSave();
      store.set('invcLog', INVCLOG); go('budget'); renderProjects(); renderInvcLog();
    });
    const names = await page.locator('#invcLogList .pjline').evaluateAll(rows =>
      rows.map(r => { const b = r.querySelector('.ivpj'); return b ? b.textContent : null; }));
    assert.deepEqual(names, ['Ролик <b>', 'Лендінг', null, null], `${mode}: назви проєктів у журналі: ${JSON.stringify(names)}`);
    await page.click('#invcLogList .pjline:nth-child(2) .ivpj');
    const opened = await page.evaluate(() => ({view: PJ_VIEW, cur: PJ_CUR}));
    assert.deepEqual(opened, {view: 'one', cur: 'p1'}, `${mode}: назва проєкту відкриває його прорахунок`);

    // ── 8. Рахунок у євро: за курсом, а не тими самими числами (1000 $ ставали 1000 €) ──
    await seed();
    await page.evaluate(() => {
      window.FX_NOW = {USD: 40, EUR: 45};
      CLIENTS['Клієнт А'] = {name: 'TEST CLIENT', ccy: 'EUR'};
      // 333 × 0,8889 = 296,0037: без округлення ціни сума не дорівнювала б ціні × 9.
      Object.assign(PROJ[0].rows[0], {rate: 333, ind: 100});
    });
    await page.evaluate(() => { window.__r = 'pending'; invoiceFlow(PROJ[0]).then(() => { window.__r = 'done'; }); });
    await page.waitForSelector('#modal:not([hidden]) #modalYes:not([hidden])');
    assert.match(await page.textContent('#modal'), /1 \$ = 0,8889 €/, `${mode}: курс видно до виставлення`);
    await page.click('#modalYes');
    await page.waitForFunction(() => window.__r === 'done');
    const eur = await page.evaluate(() => ({total: INVCLOG[0].total, ccy: INVCLOG[0].ccy, log: PROJ[0].log.filter(x => x.txt.startsWith('Рахунок ')).at(-1).txt,
      cells: [...new DOMParser().parseFromString(window.__html, 'text/html').querySelectorAll('td.n')].map(x => x.textContent)}));
    assert.deepEqual([eur.total, eur.ccy], [2752.89, 'EUR'], `${mode}: сума рахунку в євро`);
    assert.deepEqual(eur.cells.slice(0, 7), ['9', '296.00', '2,664.00', '1', '88.89', '88.89', '2,752.89'], `${mode}: рядки документа`);
    assert.match(eur.log, /EUR \(1 \$ = 0,8889 €\)/, `${mode}: курс у журналі проєкту: ${eur.log}`);

    // Без курсу рахунку немає, і нічого не змінилося.
    const state = () => page.evaluate(() => JSON.stringify([INVCLOG, CLIENTS, PROJ, invcNo(), window.__dl.length]));
    await page.evaluate(() => { window.FX_NOW = {USD: 40}; delete RATE_NOW.EUR; INVCLOG = []; });
    const was = await state();
    await issue(null);
    assert.equal(await state(), was, `${mode}: без курсу євро щось змінилося`);

    // ── 9. Шаблон памʼятає одиниці: рядок «3 од» ставав «3 днями» разом з овертаймом ──
    const tpl = await page.evaluate(async () => {
      PROJ[0].rows = [{id: 'r1', task: 'Банери', type: 'Art', unit: 'u', rate: 100, days: 3, ot: 2, ind: 0, note: ''},
                      {id: 'r2', task: 'Дизайн', type: 'Art', rate: 300, days: 8, ot: 1, ind: 0, note: ''}];
      PJ_TPL = []; PJ_CUR = 'p1';
      const saving = pjSaveTemplate(PROJ[0]);
      document.querySelector('#modalYes').click();
      await saving;
      pjFromTemplate(store.get('projTpl', [])[0]);
      const made = PROJ.at(-1);
      return {units: made.rows.map(r => r.unit), was: [pjSum(PROJ[0], pjUSD), pjDays(PROJ[0])], now: [pjSum(made, pjUSD), pjDays(made)]};
    });
    assert.deepEqual(tpl.units, ['u', 'd'], `${mode}: одиниці рядків із шаблону`);
    assert.deepEqual(tpl.now, tpl.was, `${mode}: сума й дні проєкту з шаблону`);

    assert.deepEqual(errors, [], `${mode}: помилки сторінки`);
    console.log(`${mode}: правка рахунку не множить очікувані оплати (замінити/лишити/Esc), «Не рахувати» і «↺», прострочені й автозвірка, проєкт у рядку рахунку, євро за курсом, одиниці в шаблоні — OK`);
    await context.close();
  }
} finally {
  await browser.close();
}
