// Вимкнена, зупинена й «забута» підписка: усі три повертаються.
//
// Симптоми, які це ловить:
//   1. Хрестик у «Моїх підписках» і «Ні» в знайдених клали ключ у subsOff, а
//      показати цей список апка не вміла ніде: повернути підписку було нічим.
//      Правки людини (назва, сума, примітка) хрестик стирав, а додану вручну
//      підписку видаляв зовсім і без питання.
//   2. «Зупинена» не мала кнопки: дату треба було здогадатись поправити в «✎».
//   3. Пауза понад три періоди ламала ряд у пошуку, і вже підтверджена
//      підписка зникала з обох списків саме тоді, коли її поновили.
//   4. Додана вручну не бачила нових списань того самого мерчанта: ставала
//      «зупиненою», а її ж списання пропонувались як нова підписка.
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
    await page.waitForFunction(() => typeof window.renderSubs === 'function' && typeof window.go === 'function');

    /* Операції рахуються від сьогодні: «жива» залежить від дати останнього списання. */
    await page.evaluate(() => {
      window.__ago = n => dstr(dnum(todayISO()) - n);
      window.__reset = () => { TX.length = 0; SUBS_ON = {}; SUBS_OFF = new Set(); SUBS_MAN = []; saveSubs(); invalidateSubs(); invalidate(); };
      window.__add = (m, amt, days, tag = '') => { days.forEach(d => TX.push({id: `${m}${tag}-${d}`, date: __ago(d),
        time: __ago(d) + 'T10:00:00', merchant: m, amount: amt, cat: 'Софт', sub: '', mcc: '', dir: 'expense',
        account: 'Test', acctype: 'black', conf: 'test', balance: 0})); invalidateSubs(); };
      window.__man = (o) => SUBS_MAN.push({ccy: 'UAH', famt: 0, period: 'month', cat: 'Софт', txIds: [], note: '', ...o});
      window.__mine = () => { invalidateSubs(); return subsMine().map(s => ({name: s.merchant, live: s.live, amount: s.amount,
        last: s.last, note: s.note || '', ops: subTxIds(s).length})); };
      window.__show = () => { go('subs'); renderSubs(); };
    });
    const mine = () => page.evaluate(() => __mine());
    const cands = () => page.evaluate(() => { invalidateSubs(); return subsCandidates().map(s => s.merchant); });
    const total = () => page.evaluate(() => subsTotals(subsMine()).month);
    const openOff = () => page.evaluate(() => { const d = document.querySelector('#subOffBox'); if (d) d.open = true; });

    // ── 1. Знайдена: вимкнули → видно у «Вимкнених» → відновили разом із правками ──
    await page.evaluate(() => { __reset(); __add('Рівна', 300, [130, 100, 70, 40, 10]);
      SUBS_ON[detected()[0].key] = {note: 'сімейний тариф', amount: 350, merchant: 'Моя назва'}; saveSubs(); __show(); });
    const before = await total();
    assert.ok(before > 0, `${mode}: підписка рахується в місяці`);
    await page.click('#subMine [data-subdel]');
    assert.deepEqual(await mine(), [], `${mode}: вимкнена не лишається в «Моїх»`);
    assert.equal(await total(), 0, `${mode}: вимкнена не рахується в сумі`);
    assert.deepEqual(await cands(), [], `${mode}: вимкнена не вертається в «Схоже на підписки»`);
    assert.ok(await page.locator('#subOffBox').isVisible(), `${mode}: вимкнені мають де показатись`);
    await openOff();
    assert.match(await page.locator('#subOff').innerText(), /Моя назва/, `${mode}: у «Вимкнених» видно назву`);
    await page.click('#subOff [data-subon]');
    let r = await mine();
    assert.equal(r.length, 1, `${mode}: підписка повернулась: ${JSON.stringify(r)}`);
    assert.deepEqual([r[0].name, r[0].amount, r[0].note, r[0].live], ['Моя назва', 350, 'сімейний тариф', true], `${mode}: правки на місці`);
    assert.equal(await total(), before, `${mode}: сума місяця та сама, що до вимикання`);
    assert.equal(await page.locator('#subOffBox').isVisible(), false, `${mode}: порожній список не показується`);

    // ── 2. «Ні» у знайдених теж не вирок ──
    await page.evaluate(() => { __reset(); __add('Кандидат', 200, [100, 70, 40, 10]); __show(); });
    await page.click('#subFound [data-subno]');
    assert.deepEqual(await cands(), [], `${mode}: відхилена зникла зі знайдених`);
    await openOff();
    await page.click('#subOff [data-subon]');
    assert.deepEqual((await mine()).map(s => s.name), ['Кандидат'], `${mode}: відхилену можна повернути`);

    // ── 3. Стара версія правок не лишала, лише ключ: така теж повертається, і без операцій у базі ──
    await page.evaluate(() => { __reset(); SUBS_OFF = new Set(['Стара|250']); saveSubs(); __show(); });
    await openOff();
    assert.match(await page.locator('#subOff').innerText(), /Стара/, `${mode}: ключ без операцій видно`);
    await page.click('#subOff [data-subon]');
    await page.waitForSelector('#modal:not([hidden]) #mff0');
    await page.keyboard.press('Escape');
    await page.waitForSelector('#modal', {state: 'hidden'});
    assert.deepEqual(await mine(), [], `${mode}: Esc нічого не відновлює`);
    await page.click('#subOff [data-subon]');
    await page.waitForSelector('#modal:not([hidden]) #mff0');
    await page.fill('#mff0', await page.evaluate(() => __ago(3)));
    await page.click('#modalYes');
    assert.ok(await page.locator('#modal').isVisible(), `${mode}: минула дата не приймається`);
    await page.fill('#mff0', await page.evaluate(() => __ago(-9)));
    await page.click('#modalYes');
    await page.waitForFunction(() => __mine().length === 1);
    r = await mine();
    assert.deepEqual([r[0].name, r[0].amount, r[0].live], ['Стара', 250, true], `${mode}: стара повернулась активною`);
    assert.equal(await page.evaluate(() => subsMine()[0].next), await page.evaluate(() => __ago(-9)), `${mode}: наступне списання — як вписали`);

    // ── 4. Додана вручну: хрестик не видаляє, «Видалити» питає ──
    await page.evaluate(() => { __reset(); __man({key: 'man:1', merchant: 'Оренда', amount: 9000, last: __ago(20), note: 'готівкою'}); saveSubs(); __show(); });
    await page.click('#subMine [data-subdel]');
    assert.equal((await mine()).length, 0, `${mode}: ручну вимкнено`);
    assert.equal(await page.evaluate(() => store.get('subsMan', []).length), 1, `${mode}: ручна лишилась у сховищі`);
    await openOff();
    await page.click('#subOff [data-subon]');
    r = await mine();
    assert.deepEqual([r[0].name, r[0].note, r[0].live], ['Оренда', 'готівкою', true], `${mode}: ручна повернулась`);
    await page.click('#subMine [data-subdel]');
    await openOff();
    await page.click('#subOff [data-subkill]');
    await page.waitForSelector('#modal:not([hidden]) #modalYes');
    await page.keyboard.press('Escape');
    await page.waitForSelector('#modal', {state: 'hidden'});
    assert.equal(await page.evaluate(() => store.get('subsMan', []).length), 1, `${mode}: Esc не видаляє`);
    await page.click('#subOff [data-subkill]');
    await page.waitForSelector('#modal:not([hidden]) #modalYes');
    await page.click('#modalYes');
    await page.waitForFunction(() => store.get('subsMan', []).length === 0);
    assert.equal(await page.evaluate(() => store.get('subsOff', []).length), 0, `${mode}: ключ видаленої не лишається`);

    // ── 5. «Зупинена» відновлюється з рядка: питає лише дату ──
    await page.evaluate(() => { __reset(); __add('Давня', 400, [220, 190, 160, 130]); SUBS_ON[detected()[0].key] = {}; saveSubs(); __show(); });
    assert.equal((await mine())[0].live, false, `${mode}: без списань 130 днів — зупинена`);
    await page.click('#subMine [data-subresume]');
    await page.waitForSelector('#modal:not([hidden]) #mff0');
    assert.ok((await page.inputValue('#mff0')) >= await page.evaluate(() => todayISO()), `${mode}: дата вже підставлена`);
    await page.click('#modalYes');
    await page.waitForFunction(() => __mine()[0].live);
    assert.equal(await page.locator('#subMine [data-subresume]').count(), 0, `${mode}: в активної кнопки немає`);

    // Дата далі ніж за період: показується саме вона, а не «останнє», пораховане від неї.
    await page.evaluate(() => { __reset(); __man({key: 'man:7', merchant: 'Далека', amount: 100, last: __ago(200), txIds: []});
      SUBS_OFF.add('man:7'); const far = __ago(-47); SUBS_MAN[0].last = subLastFromNext('month', far); saveSubs(); window.__far = far; __show(); });
    await openOff();
    await page.click('#subOff [data-subon]');
    assert.deepEqual(await page.evaluate(() => { const s = subsMine()[0], l = s.last;
      return [s.next === __far || +__far.slice(8) > 28, calEvents(l.slice(0, 7)).some(e => e.kind === 'sub' && e.date === l)]; }), [true, false],
      `${mode}: дата наступного далі ніж за місяць`);
    assert.deepEqual(await page.evaluate(() => [subLastFromNext('month', '2027-03-31'), subLastFromNext('quarter', '2027-05-31'), subLastFromNext('month', '2027-01-15')]),
      ['2027-02-28', '2027-02-28', '2026-12-15'], `${mode}: короткий місяць не перескакує`);

    // ── 6. Пауза понад три періоди не викидає підтверджену ──
    for (const gap of [120, 150, 300]) {
      await page.evaluate(gap => { __reset(); __add('Пауза', 300, [157, 126, 96, 65, 35].map(d => d + gap).concat(5));
        SUBS_ON[subKey('Пауза', 300)] = {note: 'повернулась'}; saveSubs(); invalidateSubs(); }, gap);
      r = await mine();
      assert.equal(r.length, 1, `${mode}: пауза ${gap} днів — підписка на місці`);
      assert.deepEqual([r[0].live, r[0].note, r[0].ops], [true, 'повернулась', 6], `${mode}: пауза ${gap} днів: ${JSON.stringify(r)}`);
      assert.equal(await page.evaluate(() => subsMine()[0].period), 'month', `${mode}: період не «поплив» через паузу`);
    }
    // Непідтверджений ряд із такою дірою й далі не пропонується: це поріг пошуку, а не збій.
    await page.evaluate(() => { SUBS_ON = {}; saveSubs(); });
    assert.deepEqual(await cands(), [], `${mode}: пошук нових не послабшав`);

    // ── 7. Ручна бачить нові списання, а чужих не бере ──
    await page.evaluate(() => { __reset(); __add('Хостинг', 250, [100, 70, 40, 10]);
      __add('Хостинг', 900, [35], 'дорога'); __add('Хостинг', 250, [38], 'повтор'); __add('Інша', 250, [12]);
      __man({key: 'man:2', merchant: 'Мій хостинг', amount: 250, last: __ago(100), txIds: ['Хостинг-100']}); saveSubs(); invalidateSubs(); });
    r = await mine();
    assert.deepEqual([r[0].live, r[0].last, r[0].ops], [true, await page.evaluate(() => __ago(10)), 4], `${mode}: ${JSON.stringify(r)}`);
    assert.deepEqual(await cands(), [], `${mode}: власні списання не пропонуються як нова підписка`);
    assert.deepEqual(await page.evaluate(() => ['Хостинг-10', 'Хостингдорога-35', 'Інша-12'].map(id => !!subOfTx(TX.find(t => t.id === id)))),
      [true, false, false], `${mode}: зайвого не привʼязано`);
    // «Відвʼязати» сильніше за автоматику: інакше операція чіплялася б знову.
    await page.evaluate(() => { go('tx'); setRange('2000-01-01', '2100-01-01');
      const b = document.createElement('button'); b.dataset.unlink = 'Хостинг-10'; document.body.append(b); b.click(); b.remove(); });
    assert.deepEqual(await page.evaluate(() => { invalidateSubs(); return subTxIds(subsMine()[0]); }), ['Хостинг-100', 'Хостинг-70', 'Хостинг-40'],
      `${mode}: відвʼязана не повертається сама`);

    // ── 8. Готівкова, без жодної операції: списань апка не побачить, тож «зупиненою» не робить ──
    await page.evaluate(() => { __reset(); __man({key: 'man:3', merchant: 'Готівкою', amount: 100, last: __ago(300)}); saveSubs(); invalidateSubs(); });
    r = await mine();
    assert.equal(r[0].live, true, `${mode}: без операцій активна, доки її не вимкнули`);

    // ── 9. Рядки не зсуваються, коли розгортають «Вимкнені» ──
    await page.evaluate(() => { __reset(); __add('Перша', 300, [130, 100, 70, 40, 10]); __add('Друга', 500, [128, 98, 68, 38, 8]);
      for (const s of detected()) SUBS_ON[s.key] = {}; saveSubs(); __show(); });
    await page.click('#subMine [data-subdel]');
    // Від верху розділу, а не вікна: клік сам прокручує сторінку до заголовка списку.
    const box = () => page.evaluate(() => { const b = document.querySelector('#subMine .subrow').getBoundingClientRect(),
      top = document.querySelector('#tab-subs').getBoundingClientRect().y; return [b.x, b.y - top, b.width, b.height]; });
    const at = await box();
    await page.click('#subOffBox summary');
    assert.deepEqual(await box(), at, `${mode}: «Мої підписки» не зрушили`);

    // ── 10. Після перезапуску вимкнена лишається вимкненою ──
    assert.deepEqual(await page.evaluate(() => [store.get('subsOff', []).length, Object.keys(store.get('subsOn', {})).length]), [1, 2],
      `${mode}: збережено і вимкнення, і правки`);

    assert.deepEqual(errors, [], `${mode}: помилки JavaScript`);
    console.log(`${mode}: вимкнену, відхилену, зупинену й підписку після паузи можна повернути з правками; ручна бачить нові списання — OK`);
    await context.close();
  }
} finally {
  await browser.close();
}
