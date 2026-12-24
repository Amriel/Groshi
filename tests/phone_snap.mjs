// Знімок для телефона проти «Огляду» й «Інвестицій» (десктопна збірка).
// Числа «Огляду» беруться зі сторінки, а не з тих самих функцій: інакше проба
// порівнювала б розрахунок із самим собою. Прийнятність знімка перевіряє
// справжній prepare() із phone-core.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {createRequire} from 'node:module';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {openDesktop} from './helpers/desktop-boot.mjs';
import {phoneState, phoneRaw, phoneTx, phoneHistory, SECRET_MARKS} from './helpers/phone-data.mjs';

const require = createRequire(import.meta.url);
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const num = s => Number(String(s).replace(/[^\d−-]/g, '').replace('−', '-'));
const near = (got, want, what, tol = 0) =>
  assert.ok(Math.abs(got - want) <= tol, `${what}: у знімку ${got}, на екрані ${want}`);
const open = (browser, extra = {}) => openDesktop(browser, {
  width: 1360, state: phoneState(), raw: phoneRaw(), history: phoneHistory(), tx: phoneTx(), fxPreset: false, ...extra,
});
const snap = page => page.evaluate(() => phoneData());
const withoutTime = s => ({...s, made_at: 0});

async function done(page, errors, ctx) {
  assert.deepEqual(errors, []);
  assert.deepEqual(await page.evaluate(() => window.__unexpectedCommands), []);
  await ctx.close();
}

/* Прохання подією, як від Rust: одна подія — рівно одна відповідь із тим самим n. */
async function pull(page, n) {
  await page.evaluate(n => { window.__phoneAnswers = []; window.__listeners['phone-pull']({payload: {n}}); }, n);
  await page.waitForFunction(() => window.__phoneAnswers.length > 0);
  await page.waitForTimeout(300);
  const got = await page.evaluate(() => window.__phoneAnswers);
  assert.equal(got.length, 1, 'на одне прохання одна відповідь');
  assert.equal(got[0].n, n);
  return got[0];
}

function cargoCheck(file) {
  const r = spawnSync('cargo', ['run', '--locked', '--quiet', '--manifest-path',
    path.join(root, 'phone-core', 'Cargo.toml'), '--example', 'phone_cli', '--', 'check', file],
    {encoding: 'utf8', timeout: 300000});
  assert.ok(!r.error, `cargo не запустився (${r.error && r.error.code}): без нього знімок нікому перевірити — встановіть Rust`);
  assert.equal(r.status, 0, 'phone_cli check відхилив знімок: ' + r.stderr);
}

/* Плашка «Сьогодні» на «Паперах»; null — плашки немає. */
const todayTile = page => page.evaluate(() => {
  const d = [...document.querySelectorAll('#invDyn .d')].find(x => x.querySelector('.t').textContent === 'Сьогодні');
  return d ? d.querySelector('.v').textContent : null;
});

function sameDay(s, ui, label) {
  if (ui === null) assert.equal(s.capital.inv_day, null, label + ': плашки «Сьогодні» немає, у знімку теж');
  else near(Math.round(s.capital.inv_day / s.base.k), num(ui), label + ' «Сьогодні»', 1);
}

/* Минулий місяць проти «Огляду», в якому вибрано саме його. */
async function compareMonth(page, s, m) {
  await page.evaluate(ym => {
    const [y, mo] = ym.split('-').map(Number);
    go('overview');
    setRange(ym + '-01', ym + '-' + new Date(y, mo, 0).getDate());
  }, m.ym);
  const ui = await page.evaluate(() => ({
    kpi: [...document.querySelectorAll('#kpis .kpi .val')].map(x => x.textContent),
    cats: [...document.querySelectorAll('#chartCats .ovcat')]
      .map(r => [r.querySelector('.nm').textContent, r.querySelector('.amt').textContent]),
  }));
  const shown = x => Math.round(x / s.base.k);
  near(shown(m.exp), num(ui.kpi[0]), m.ym + ' витрати');
  near(shown(m.inc), num(ui.kpi[1]), m.ym + ' надходження');
  assert.ok(m.exp > 0 && m.inc > 0 && ui.cats.length >= 3, 'у місяці є що звіряти');
  for (const [name, amt] of ui.cats) {
    const c = m.cats.find(x => x.name === name);
    assert.ok(c, `${m.ym} категорія «${name}» є у знімку`);
    near(shown(c.sum), num(amt), `${m.ym} категорія «${name}»`);
  }
  near(m.cats.reduce((a, c) => a + c.sum, 0), m.exp, m.ym + ' сума категорій', 0.01);
  await page.$eval('[data-p="1m"]', b => b.click());
}

/* Те, що людина бачить на «Огляді» з періодом «місяць». */
const screen = page => page.evaluate(() => {
  const t = n => n ? n.textContent : null;
  const kpi = [...document.querySelectorAll('#kpis .kpi')];
  return {
    exp: t(kpi[0].querySelector('.val')), inc: t(kpi[1].querySelector('.val')),
    cur: t(document.querySelector('#momCmp .num-md')),
    prv: t(document.querySelector('#momCmp .ovhead .muted')).split(' у ')[0],
    pm: t(document.querySelector('#fcast .ovnote:last-child')).match(/\(([^)]*)\)\s*$/)[1],
    cats: [...document.querySelectorAll('#chartCats .ovcat')].map(r => [t(r.querySelector('.nm')), t(r.querySelector('.amt'))]),
    nw: t(document.querySelector('#nwBody .num-lg')),
    nwRows: Object.fromEntries([...document.querySelectorAll('#nwBody .ovline')]
      .map(r => [t(r.querySelector('.muted')), t(r.querySelector('.num'))])),
  };
});

async function compareWithScreen(page, label) {
  await page.evaluate(() => { go('overview'); document.querySelector('[data-p="1m"]').click(); });
  await page.waitForFunction(() => document.querySelector('#nwBody .num-lg') && !document.getElementById('momCmpCard').hidden);
  const ui = await screen(page);
  const s = await snap(page);
  const shown = x => Math.round(x / s.base.k);
  near(shown(s.capital.total), num(ui.nw), label + ' капітал');
  near(shown(s.capital.bank), num(ui.nwRows['на рахунках']), label + ' рахунки');
  near(shown(s.capital.inv), num(ui.nwRows['інвестиції']), label + ' інвестиції');
  near(shown(s.capital.other), num(ui.nwRows['інше майно']), label + ' майно');
  near(shown(s.month.exp), num(ui.exp), label + ' витрати');
  near(shown(s.month.inc), num(ui.inc), label + ' надходження');
  near(shown(s.month.exp), num(ui.cur), label + ' «проти минулого»: цей');
  near(shown(s.month.prev_same_days), num(ui.prv), label + ' «проти минулого»: той самий відрізок');
  near(shown(s.month.prev_total), num(ui.pm), label + ' увесь минулий місяць');
  assert.ok(ui.cats.length >= 3, 'на «Огляді» є категорії');
  for (const [name, amt] of ui.cats) {
    const c = s.cats.find(x => x.name === name);
    assert.ok(c, `${label} категорія «${name}» є у знімку`);
    near(shown(c.sum), num(amt), `${label} категорія «${name}»`);
  }
  near(s.cats.reduce((a, c) => a + c.sum, 0), s.month.exp, label + ' сума категорій', 0.01);
  near(s.positions.reduce((a, p) => a + (p.value || 0), 0), s.capital.inv, label + ' сума позицій', 0.01);

  // Вкладка «Інвестиції» округлює папери й крипту окремо, тож звіряємо обидві частини разом із допуском.
  await page.evaluate(() => go('inv'));
  const sec = num(await page.textContent('#invKpis .kpi .val'));
  // Клік зі сторінки: штучний pinHash вмикає замок, який перехоплює мишу.
  await page.$eval('[data-iseg="cry"]', b => b.click());
  const cry = num(await page.textContent('#invKpisC .kpi .val'));
  await page.$eval('[data-iseg="sec"]', b => b.click());
  near(shown(s.capital.inv), sec + cry, label + ' вкладка «Інвестиції»', 1);
  const ui2 = await todayTile(page);
  assert.notEqual(ui2, null, '«Сьогодні» є');
  sameDay(s, ui2, label);
  await page.evaluate(() => go('overview'));
  return s;
}

/* Підсумки кошторисів проти екрана «Кошториси»: список, картки #pjTotals і
   рядок «Разом» відкритого проєкту — а не ті самі функції, що рахують знімок. */
async function compareProjects(page, s) {
  await page.evaluate(() => { PJ_VIEW = 'list'; go('budget'); renderProjects(); });
  const ui = await page.evaluate(() => ({
    items: [...document.querySelectorAll('#pjList .pjitem')].map(x => ({id: x.dataset.open,
      usd: x.querySelector('.usd').textContent, uah: x.querySelector('.uah').textContent,
      meta: x.querySelector('.meta').textContent})),
    totals: [...document.querySelectorAll('#pjTotals .kpi')].map(k =>
      [k.querySelector('.val').textContent, k.querySelector('.sub').textContent]),
  }));
  assert.equal(ui.items.length, s.projects.length, 'усі проєкти екрана є в знімку');
  const k = s.base.k;
  for (const p of s.projects) {
    const x = ui.items.find(i => i.id === p.id);
    assert.ok(x, 'проєкт є на екрані: ' + p.name);
    near(Math.round(p.taxed), num(x.usd), p.name + ' з податком');
    near(Math.round(p.uah / k), num(x.uah), p.name + ' гривня');
    const days = x.meta.match(/· ([\d.]+) дн\./);
    assert.equal(p.days, days ? Number(days[1]) : 0, p.name + ' дні');
  }
  // Чотири картки: три стани й «Усього».
  for (const [i, status] of ['active', 'done', 'paid', null].entries()) {
    const list = s.projects.filter(p => !status || p.status === status);
    const sum = f => list.reduce((a, p) => a + p[f], 0);
    const [val, sub] = ui.totals[i];
    near(Math.round(sum('taxed')), num(val), 'картка ' + status);
    const uah = status === 'done' ? sub.split(' · ')[0] : status ? sub.split(' · ')[1] : sub;
    near(Math.round(sum('uah') / k), num(uah), 'гривня картки ' + status);
  }
  for (const p of s.projects) {
    await page.evaluate(id => pjOpen(id), p.id);
    near(Math.round(p.net), num(await page.textContent('#pjFootU')), p.name + ' без податку');
  }
  await page.evaluate(() => { pjBack(); go('overview'); });
}

const stored = page => page.evaluate(() => JSON.stringify([PROJ, CLIENTS, PJ_TYPES, PJ_TPL, INVCLOG, BIZPROF, INVSEQ]));

const browser = await chromium.launch({executablePath: process.env.CHROMIUM || undefined});
try {
  /* ── головний сценарій ── */
  {
    const {ctx, page, errors} = await open(browser);
    await page.waitForFunction(() => window.FX_NOW);
    const s = await compareWithScreen(page, 'UAH');
    assert.equal(s.base.ccy, 'UAH');
    assert.equal(s.v, 1);
    /* Курси для перемикання на телефоні — ті самі, якими ділить апка. */
    assert.deepEqual(s.rates, await page.evaluate(() => ['UAH', 'USD', 'EUR'].map(c => ({ccy: c, k: fxOf(c)}))));
    assert.deepEqual(s.rates, [{ccy: 'UAH', k: 1}, {ccy: 'USD', k: 40}, {ccy: 'EUR', k: 45}]);
    const today = await page.evaluate(() => todayISO());
    assert.equal(s.month.ym, today.slice(0, 7));
    assert.equal(s.sources.auto_sync_min, 30);
    assert.equal(s.utc_min, await page.evaluate(() => -new Date().getTimezoneOffset()));
    for (const k of ['mono', 'ibkr', 'binance', 'quotes', 'fx'])
      assert.ok(Number.isInteger(s.sources[k]) && s.sources[k] < 1e10, `sources.${k} у секундах`);
    // nwKick може дописати сьогоднішню точку, тож звіряємо не кількість, а що всі штучні на місці.
    for (const h of phoneHistory()) assert.ok(s.history.some(x => x.date === h.date && x.total === h.total), 'точка історії ' + h.date);
    assert.deepEqual([...s.history].map(p => p.date).sort(), s.history.map(p => p.date));

    /* Операції */
    const month = s.ops.filter(o => o.date.startsWith(s.month.ym));
    const net = month.reduce((a, o) => o.kind === 'spend' ? a - o.amount : o.kind === 'refund' ? a - o.amount : a, 0);
    near(net, s.month.exp, 'витрати мінус повернення з операцій = month.exp', 0.01);
    const op = title => s.ops.find(o => o.title.startsWith(title));
    assert.deepEqual([op('Пекарня').kind, op('Пекарня').amount, op('Пекарня').hold, op('Пекарня').time], ['spend', -164, true, '09:02']);
    assert.deepEqual([op('На банку').kind, op('На банку').amount], ['move', -10000]);
    assert.deepEqual([op('З картки').kind, op('З картки').amount], ['move', 10000]);
    assert.deepEqual([op('Повернення').kind, op('Повернення').amount], ['refund', 890]);
    assert.equal(op('Готівка на ринку').time, null);
    /* Сума у валюті рахунку — лише для валютних, зі знаком, як amount. */
    assert.deepEqual([op('Оплата з доларової').amount, op('Оплата з доларової').orig], [-400, {amount: -10, ccy: 'USD'}]);
    assert.deepEqual(op('Надходження на доларову').orig, {amount: 25, ccy: 'USD'});
    assert.deepEqual(s.ops.filter(o => o.orig !== null).map(o => o.title).sort(),
      ['Надходження на доларову картку', 'Оплата з доларової картки', 'Оплата з франкової картки']);
    assert.equal(op('Оплата UA00').time, '11:05');
    const old = op('Ноутбук давній');
    assert.ok(old, 'операція дворічної давності є в знімку');
    assert.ok(s.ops.every(o => o.date <= today), 'без майбутнього');

    /* Минулі місяці: суцільно від минулого до найранішої операції */
    const prevYm = ym => { const [y, m] = ym.split('-').map(Number); return m > 1 ? `${y}-${String(m - 1).padStart(2, '0')}` : `${y - 1}-12`; };
    let want = s.month.ym;
    for (const m of s.months) assert.equal(m.ym, want = prevYm(want));
    assert.equal(s.months.at(-1).ym, old.date.slice(0, 7), 'до найранішої операції');
    assert.ok(s.months.some(m => m.exp === 0 && m.inc === 0 && !m.cats.length), 'місяць без операцій іде з нулями');
    near(s.months[0].exp, s.month.prev_total, 'минулий місяць і prev_total', 0.01);
    await compareMonth(page, s, s.months[0]);
    assert.ok(s.ops.every((o, i) => !i || (s.ops[i - 1].date + (s.ops[i - 1].time || '')) >= (o.date + (o.time || ''))), 'новіші перші');

    /* Позиції, платежі, рахунки, борги */
    const tsta = s.positions.find(p => p.symbol === 'TSTA');
    near(tsta.value, 10 * 152 * 40, 'TSTA за живою ціною, а не за звітною (150)', 0.01);
    near(tsta.day_pct, (152 / 150 - 1) * 100, 'TSTA день', 1e-9);
    near(tsta.total_pct, (152 / 120 - 1) * 100, 'TSTA за весь час', 1e-9);
    near(s.positions.reduce((a, p) => a + p.share, 0), 100, 'частки', 1e-6);
    assert.ok(s.positions.some(p => p.symbol === 'USD' && p.total_pct === null), 'готівка брокера — теж позиція');
    const pay = t => s.pays.find(p => p.title === t);
    /* Календар: рік назад і рік уперед, межі названо окремо */
    const year = back => `${+s.month.ym.slice(0, 4) + back}${s.month.ym.slice(4)}`;
    assert.deepEqual(s.calendar, {from: year(-1), to: year(1)});
    assert.ok(s.pays.every(p => p.date.slice(0, 7) >= s.calendar.from && p.date.slice(0, 7) <= s.calendar.to));
    assert.ok(s.pays.some(p => p.date < today) && s.pays.some(p => p.date.startsWith(s.calendar.to)), 'і минулі, і до останнього місяця');
    assert.ok(s.pays.every((p, i) => !i || s.pays[i - 1].date <= p.date), 'за датою');

    /* Підписки: ключ — відбиток, а не назва; операції — місця у цьому ж знімку */
    const sub = n => s.subs.find(x => x.name === n);
    assert.deepEqual([sub('Інтернет вдома').amount, sub('Інтернет вдома').orig, sub('Інтернет вдома').live], [350, null, true]);
    near(sub('Хмарне сховище').amount, 400, 'валютна підписка в гривні', 0.01);
    assert.deepEqual(sub('Хмарне сховище').orig, {amount: 10, ccy: 'USD'});
    near(s.subs_month, 750, 'підписки на місяць', 0.01);
    near(s.subs_year, 9000, 'підписки на рік', 0.01);
    assert.ok(s.finds.length && s.finds.every(x => x.conf && x.live), 'знайдені — з упевненістю');
    /* Вимкнені — окремо: ні серед своїх, ні в сумах, ні в календарі */
    assert.deepEqual(s.subs_off.map(x => [x.name, x.amount, x.live, x.note, x.ops.length]),
      [['Кіно вдома', 199, true, null, 0], ['Старий хостинг', 415, false, 'поки без сайту', 3]]);
    assert.ok(!s.subs_off.some(x => sub(x.name) || pay(x.name)));
    assert.equal(s.can_sub_off, true);
    assert.ok([...s.subs, ...s.finds, ...s.subs_off].every(x => /^[0-9a-f]{16}$/.test(x.key)));
    for (const f of s.finds)
      assert.ok(f.ops.length && f.ops.every(i => s.ops[i].title === f.name), f.name + ': операції саме цього мерчанта');
    assert.deepEqual([pay('Інтернет вдома').kind, pay('Інтернет вдома').amount, pay('Інтернет вдома').no], ['sub', -350, null]);
    near(pay('Хмарне сховище').amount, -400, 'валютна підписка за курсом', 0.01);
    assert.ok(s.pays.some(p => p.kind === 'div' && p.title === 'Дивіденди TSTA' && p.amount > 0));
    const due = s.pays.find(p => p.no === '2026-001');
    assert.deepEqual([due.kind, due.title, due.amount], ['invc', 'Студія Тест', 12600]);
    const iv = no => s.invoices.find(i => i.no === no);
    assert.deepEqual(s.invoices.map(i => i.no).sort(), ['2024-001', '2026-001', '2026-002', '2026-003', '2026-004', '2026-005'],
      'без анульованих; давно оплачені теж');
    assert.deepEqual([iv('2026-002').ccy, iv('2026-002').amount, iv('2026-002').uah], ['USD', 400, 16000]);
    assert.deepEqual([iv('2026-003').date, iv('2026-003').due], [null, null], 'рахунок із датою «вчора»');
    assert.ok(iv('2026-001').due > iv('2026-001').date && iv('2026-001').paid === null && iv('2026-004').paid);
    assert.deepEqual(s.debts.map(d => [d.who, d.date === null, d.note]).sort(), [['Без імені', false, 'за квитки'], ['Тарас', true, null]].sort());
    assert.deepEqual(s.debts.map(d => [d.who, d.person, d.title]), [['Тарас', 0, null], ['Без імені', 1, null]], 'більша сума перша');
    assert.deepEqual(s.debts_back.map(d => [d.who, d.amount, d.note, d.person]), [['Оля', 4000, 'позика', null]], 'повернуті — окремо');
    assert.deepEqual([s.fop.accounts_n, s.fop.account, s.fop.income, s.fop.total, s.fop.quarters.length], [0, null, 0, 0, 0],
      'налаштування є, рахунку ФОП немає');
    /* Зіпсовані налаштування прибирають лише картку, а не весь знімок. */
    const odd = await page.evaluate(async () => { const was = store.get('fopCfg', null), out = [];
      for (const c of [{mode: 'pct', pct: 'пʼять', vz: 1, accs: []}, null, {mode: 'pct', pct: 0, vz: 0, accs: []}]) {
        store.set('fopCfg', c); out.push((await phoneData()).fop); }
      store.set('fopCfg', was); return out; });
    assert.deepEqual(odd, [null, null, null]);

    /* Справжній prepare() і чужі поля */
    const text = JSON.stringify(s);
    const file = path.join(root, '.test-artifacts', 'phone_snap.json');
    fs.mkdirSync(path.dirname(file), {recursive: true});
    fs.writeFileSync(file, text);
    cargoCheck(file);
    assert.equal(await page.evaluate(() => store.get('pinHash')), 'МІТКА-PIN-HASH', 'мітки справді в стані');
    for (const m of SECRET_MARKS) assert.ok(!text.includes(m), 'у знімку немає ' + m);

    /* Кошториси: суми, клієнти, реквізити лише назвами */
    const before0 = await stored(page);
    const est = await snap(page);
    assert.equal(await stored(page), before0, 'знімок стану не міняє');
    await compareProjects(page, est);
    assert.deepEqual(est.projects.map(p => p.status).sort(), ['active', 'done', 'done', 'paid']);
    const p1 = est.projects[0];
    assert.deepEqual([p1.id, p1.net, p1.days], ['p1700000000001', 1200 + 1170 + 480 - 150, 7]);
    assert.deepEqual(p1.open, ['2026-001', '2026-003'], 'усі неоплачені, і рахунок без дати');
    assert.ok(est.projects.every(p => /^[0-9a-f]{16}$/.test(p.mark)) && new Set(est.projects.map(p => p.mark)).size === 4);
    assert.deepEqual(est.projects.map(p => p.client_at === null ? null : est.clients[p.client_at].key),
      ['Студія Тест', 'Lumen Test', 'Студія Тест', null]);
    assert.deepEqual(est.clients[0], {key: 'Студія Тест', name: 'ТОВ «Студія Тест»', reg: '00000000',
      addr: 'м. Тестів, вул. Вигадана, 7', agr: 'Договір про послуги', agr_date: '2026-06-26', ccy: 'UAH', format: 'ua'});
    assert.deepEqual([est.clients[1].format, est.clients[1].reg, est.clients[1].agr_date], ['act_both', '', '']);
    assert.deepEqual(est.profiles, ['Валютний', 'Основні'], 'остання вживана перша');
    assert.deepEqual(est.work_types.find(t => t.key === 't1700000000900'), {key: 't1700000000900', name: 'Монтаж', slot: 1});
    assert.equal(est.templates[0].rows[0].id, null);
    assert.equal(est.next_invoice, await page.evaluate(() => invcNo()));
    assert.ok(!('can_change' in est), 'дозвіл каже Rust, а не вебвʼю');
    assert.deepEqual(est.invoices.filter(i => i.project).map(i => [i.no, i.project, i.doc]).sort(),
      [['2026-001', 'p1700000000001', false], ['2026-002', 'p1700000000002', false], ['2026-003', 'p1700000000001', false]]);

    /* Відбиток: той самий після перечитування, інший від кожного поля кошторису */
    const marks = await page.evaluate(() => {
      const p = JSON.parse(JSON.stringify(PROJ[0])), base = pjMark(p);
      const changed = edit => { const c = JSON.parse(JSON.stringify(p)); edit(c); return pjMark(c) !== base; };
      const edits = {
        client: c => c.client += '.', name: c => c.name += '.', rate: c => c.rate++, tax: c => c.tax++, usd: c => c.usd++,
        rowId: c => c.rows[0].id += '1', task: c => c.rows[0].task += '.', type: c => c.rows[0].type = 'Other',
        unit: c => c.rows[0].unit = 'u', rowRate: c => c.rows[0].rate++, days: c => c.rows[0].days++,
        ot: c => c.rows[0].ot++, ind: c => c.rows[0].ind--, note: c => c.rows[0].note = 'інше',
        order: c => c.rows.reverse(), drop: c => c.rows.pop(),
      };
      const same = c => { c.status = 'paid'; c.paidAt = todayISO(); c.log = [1]; delete c.rows[0].note;
        c.rows[0].unit = 'd'; c.rows[0].days = String(c.rows[0].days); };
      return {unchanged: Object.entries(edits).filter(([, e]) => !changed(e)).map(([n]) => n), same: !changed(same),
        reread: pjMark(JSON.parse(JSON.stringify(p))) === base, nan: pjMark({...p, rate: NaN}) === pjMark({...p, rate: null})};
    });
    assert.deepEqual(marks, {unchanged: [], same: true, reread: true, nan: true});

    /* Режим знімків екрана ховає цифри на екрані, але не в знімку. */
    const plain = withoutTime(await snap(page));
    await page.evaluate(() => { SCRN = true; render(); });
    assert.deepEqual(withoutTime(await snap(page)), plain);
    await page.evaluate(() => { SCRN = false; render(); });

    /* Подія phone-pull → рівно один phone_answer */
    const got = await pull(page, 41);
    assert.equal(got.why, null);
    assert.equal(JSON.parse(got.json).v, 1);

    /* Та сама звірка з валютою показу USD */
    await page.evaluate(() => { BASE = 'USD'; store.set('baseCcy', 'USD'); render(); });
    const usd = await compareWithScreen(page, 'USD');
    assert.deepEqual(usd.base, {ccy: 'USD', k: 40});
    near(usd.capital.total, s.capital.total, 'суми в знімку лишаються гривневими', 0.01);
    await page.evaluate(() => { BASE = 'UAH'; store.set('baseCcy', 'UAH'); render(); });

    /* Сховані перекази не йдуть у знімок */
    await page.evaluate(() => { MOVE_MODE = 'hide'; invalidate(); });
    assert.ok(!(await snap(page)).ops.some(o => o.cat === 'Між рахунками'));
    await page.evaluate(() => { MOVE_MODE = 'skip'; invalidate(); });

    /* Помилка всередині не лишає прохання без відповіді й не несе тексту */
    await page.evaluate(() => { window.__nw = nwParts; nwParts = () => { throw new Error('СЕКРЕТ-У-ПОМИЛЦІ'); }; });
    const bad = await pull(page, 42);
    assert.deepEqual(bad, {n: 42, json: null, why: 'error'});
    await page.evaluate(() => { nwParts = window.__nw; });

    /* Апка тижнями в треї: настав новий місяць, перезапуску не було */
    const now = new Date();
    const end = new Date(now.getFullYear(), now.getMonth() + 1, 0, 23, 59, 50);
    /* Нагадування апка перевіряє сама за 1,5 с після старту. На повільній машині
       це вже за пересунутим годинником, і фікстура ловила б чужу команду. */
    await page.evaluate(() => { window.__DESK__.notify = () => {}; });
    await page.clock.setFixedTime(end);
    const before = await snap(page);
    await page.clock.setFixedTime(new Date(end.getTime() + 20000));
    const after = await snap(page);
    assert.equal(before.month.ym, s.month.ym);
    assert.notEqual(after.month.ym, before.month.ym, 'month.ym новий без перезапуску');
    assert.equal(after.month.exp, 0);
    near(after.month.prev_total, before.month.exp, 'минулий місяць', 0.01);
    assert.equal(after.months[0].ym, before.month.ym);
    near(after.months[0].exp, before.month.exp, 'минулий місяць у months', 0.01);

    /* Податок без суми: місяць сплати — лютий */
    await page.clock.setFixedTime(new Date(now.getFullYear() + 1, 1, 1, 12));
    const taxes = (await snap(page)).pays.filter(p => p.kind === 'tax');
    const tax = taxes.find(p => p.title.startsWith('Сплатити ЄП'));
    assert.deepEqual([tax.amount, tax.no], [null, null]);
    assert.equal(taxes.find(p => p.title.startsWith('Декларація')).amount, 0, 'декларація — подія без грошей, а не невідома сума');
    await done(page, errors, ctx);
  }

  /* ── дивний звіт брокера чи котирування не відхиляють знімок ── */
  {
    const {ctx, page, errors} = await open(browser);
    await page.waitForFunction(() => window.FX_NOW);
    await page.evaluate(() => {
      const day = n => isoLocal(new Date(Date.now() - n * 864e5));
      const T = (type, x) => ({id: 'o' + INV.ivt.length, src: 'ibkr', type, date: day(3), symbol: 'TSTA', qty: null, price: null,
        amount: 1, ccy: 'USD', note: '', ...x});
      // Стан на диску — JSON, тож «немає числа» там завжди null, а не NaN.
      for (const x of [T('buy', {qty: null, price: null, amount: null}), T('sell', {date: 'вчора', qty: 1, price: 5, pnl: null}),
        T('div', {amount: null}), T('div', {date: day(3) + ';202100', ccy: 'GBp'}), T('div', {symbol: null, ccy: ''}),
        T('split', {qty: 2}), T('sell', {date: '0001-01-01', qty: 1, price: 1, pnl: 1}),
        T('deposit', {symbol: '', amount: null}), T('div', {date: '0000-00-00'})]) INV.ivt.push(x);
      INV.fetched = {ibkr: 0};
      INVGOAL = {target: 1e6, monthly: 0, rate: 5000, infl: -100, years: 50};
      // О 22:30 за Гринвічем у Києві вже завтра: година й день мають перейти разом.
      const live = {prev: 100, price: 101, dates: [day(1) + ' 14:30', day(1) + ' 22:30', 'сміття'], closes: [100, 101, 102]};
      window.QT = {fetched: Math.floor(Date.now() / 1000), quotes: {TSTA: live}};
      INV.pos.push({src: 'ibkr', kind: 'bond', symbol: 'ДИВО', name: null, qty: null, avgCost: 0, ccy: 'GBp', price: null},
        {src: 'ibkr', kind: 'stock', symbol: 'NOPX', name: 'Без ціни', qty: 3, avgCost: null, ccy: 'USD', price: null},
        {src: 'binance', kind: 'crypto', symbol: 'ZERO', name: 'Нуль', qty: 0, avgCost: 1, ccy: 'USD', price: 0});
      const q = QUOTES.quotes.TSTA;
      Object.assign(q, {dates: q.dates.map((d, i) => i % 50 ? d : 'д' + i), closes: q.closes.map((c, i) => i % 40 ? c : null),
        // Дві сусідні ціни навиворіт: Mac малює як є, а знімок такий ряд відхилив би цілком.
        ...(q.dates.splice(101, 2, q.dates[102], q.dates[101]), {}),
        volume: 'багато', pe: NaN, cap: Infinity, payDate: 'скоро', exDate: '2020-01-01', divYield: null, w52Low: undefined});
      INVWATCH.push({sym: 'NOPE', target: 'дешево'}, {sym: 5, target: -1});
      INVTHESIS.TSTA = 'Думка. '.repeat(100);
      INV.warn = ['рядок 5 пропущено', 7];
      CRYHIST = [{date: 'вчора', value: 5}, {date: day(2), value: NaN}, {date: day(1), value: 4700}, {date: day(4), value: 4600}];
    });
    const s = await snap(page);
    const file = path.join(root, '.test-artifacts', 'phone_snap_odd_inv.json');
    fs.writeFileSync(file, JSON.stringify(s));
    cargoCheck(file);
    const tsta = s.positions.find(p => p.symbol === 'TSTA').card;
    assert.equal(tsta.deals.some(d => !/^\d{4}-\d\d-\d\d$/.test(d.date)), false, 'угода без дати не їде');
    assert.ok(tsta.quote.closes.length > 200 && tsta.quote.closes.every(Number.isFinite), 'порожні дні ціни пропущено');
    assert.deepEqual(tsta.quote.dates, [...tsta.quote.dates].sort(), 'дні ціни за порядком');
    assert.equal(s.invest.goal, null, 'ціль із нескінченністю не їде');
    assert.equal(s.invest.plats.find(p => p.name === 'Interactive Brokers').at, null, 'звіту ще не було');
    const seen = await page.evaluate(() => ['14:30', '22:30'].map(t => {
      const d = new Date(isoLocal(new Date(Date.now() - 864e5)) + 'T' + t + ':00Z');
      return [String(d.getHours()).padStart(2, '0') + ':' + String(d.getMinutes()).padStart(2, '0'), isoLocal(d)]; }));
    assert.deepEqual(s.invest.day.points.map(p => p.time), seen.map(x => x[0]), 'година дня — місцева');
    assert.equal(s.invest.day.date, seen[1][1], 'день останньої ціни — місцевий');
    assert.equal(tsta.thesis, 'Думка. '.repeat(100).trim(), 'думка про папір — цілком');
    assert.equal(s.positions.find(p => p.symbol === 'ДИВО').card.ccy, 'XXX', 'пенси — не фунти');
    assert.equal(s.positions.find(p => p.symbol === 'NOPX').value, null);
    assert.deepEqual(s.invest.cry_nav.map(d => d.value > 0), s.invest.cry_nav.map(() => true));
    await done(page, errors, ctx);
  }

  /* ── дивні дані не відхиляють знімок, а такий проєкт телефон не править ── */
  {
    const state = phoneState();
    const row = (n, extra = {}) => ({id: 'r1700000001' + String(n).padStart(3, '0'), task: 'Робота', type: 'Art',
      rate: 100, days: 1, ot: 0, ind: 0, note: '', ...extra});
    const project = (name, extra = {}) => ({id: 'p17000000020' + name.padStart(2, '0'), client: 'Студія Тест', name,
      status: 'active', rate: 300, tax: 6, usd: 40, rows: [row(1)], ...extra});
    state.projects = [
      project('1', {rows: [row(1, {days: '3', ind: -500}), row(2, {unit: 'u', ot: 7})]}),
      project('2', {rows: Array.from({length: 101}, (_, i) => row(i))}),
      project('3', {id: '4441110000000000'}),
      project('4'), project('4'),
      project('5', {rows: [row(1, {type: 'Тип/з косою'})]}),
      project('6', {rows: [row(1, {type: 'x4441110000000000'})]}),
      project('7', {rate: 'abc', status: 'constructor', paidAt: 'вчора'}),
      project('8', {rows: [5, row(1)]}),
      project('9'),
      project('10', {rows: [row(1, {rate: -1})]}),
      project('11', {rows: [row(1), row(1)]}),
      project('12', {rows: [row(1, {type: '4441 1100 0000 0000'})]}),
    ];
    for (let i = 0; i < 51; i++)
      state.invcLog.push({no: 'X-' + i, client: 'Студія Тест', total: 1, ccy: 'UAH', date: 'вчора', pj: 'p1700000002009'});
    state.invcLog.push({no: 'SRC-1', client: 'Студія Тест', total: 5, ccy: 'UAH', date: 'вчора',
      pj: 'p1700000002001', src: {}});
    state.projTypes.push({k: 'Тип/з косою', n: 'Косий', c: '--s99'}, {k: 'Свій тип', n: 'Свій', c: '--s99'});
    state.bizProfiles.push({label: 'Основні'}, {label: ''});
    state.clientsDB['Дивний'] = {ccy: 'PLN', fmt: 'щось', reg: 123};
    const {ctx, page, errors} = await open(browser, {state});
    assert.deepEqual(errors, []);
    const s = await snap(page);
    const file = path.join(root, '.test-artifacts', 'phone_snap_odd.json');
    fs.writeFileSync(file, JSON.stringify(s));
    cargoCheck(file);
    const by = n => s.projects.filter(p => p.name === n);
    assert.equal(by('1')[0].id, 'p1700000002001', 'рядок-число й знижка не заважають');
    assert.deepEqual(by('1')[0].rows.map(r => [r.days, r.ot, r.ind]), [[3, 0, -500], [1, 0, 0]]);
    for (const n of ['2', '3', '5', '6', '7', '8', '9', '10', '11', '12'])
      assert.equal(by(n)[0].id, null, 'проєкт ' + n + ' правлять лише на Mac');
    assert.deepEqual(by('4').map(p => p.id), [null, null], 'повторений номер');
    assert.equal(by('2')[0].rows.length, 101);
    assert.deepEqual(['5', '6', '12'].map(n => by(n)[0].rows[0].kind), ['Other', 'Other', 'Other']);
    assert.deepEqual([by('7')[0].rate, by('7')[0].status, by('7')[0].paid], [0, 'active', null]);
    assert.equal(by('9')[0].open.length, 51);
    assert.ok(!s.work_types.some(t => t.key.includes('/')));
    assert.equal(s.work_types.find(t => t.key === 'Свій тип').slot, 2);
    assert.deepEqual(s.profiles, ['Валютний', 'Основні']);
    assert.deepEqual(s.clients.find(c => c.key === 'Дивний'),
      {key: 'Дивний', name: '', reg: '123', addr: '', agr: '', agr_date: '', ccy: 'USD', format: 'act_both'});
    const iv = no => s.invoices.find(i => i.no === no);
    // З порожнього `src` документ не скласти, тож телефонові його й не пропонують.
    assert.deepEqual([iv('SRC-1').project, iv('SRC-1').doc], ['p1700000002001', false]);
    await done(page, errors, ctx);
  }

  /* ── курсів ще не було ── */
  {
    const {ctx, page, errors} = await open(browser, {fxReply: null});
    assert.deepEqual(await snap(page), {why: 'fx'});
    assert.deepEqual(await pull(page, 1), {n: 1, json: null, why: 'fx'});
    await done(page, errors, ctx);
  }

  /* ── усе в гривні: курс не потрібен ── */
  {
    const raw = phoneRaw();
    raw.accounts = raw.accounts.filter(a => a.currency === 980);
    const state = {...phoneState(), nwManual: [{name: 'Готівка', amount: 12000, ccy: 'UAH'}]};
    const {ctx, page, errors} = await open(browser, {fxReply: null, raw, state, noInv: true});
    const s = await snap(page);
    assert.equal(s.why, undefined);
    assert.equal(s.capital.inv, null);
    assert.equal(s.capital.inv_day, null);
    near(s.capital.total, 41230.5 + 12000, 'капітал без інвестицій', 0.01);
    assert.equal(s.sources.fx, null);
    assert.deepEqual(s.rates, [{ccy: 'UAH', k: 1}], 'без курсів перемикати нема на що');
    assert.equal(s.invoices.find(i => i.no === '2026-002').uah, null, 'курсу долара немає');
    assert.equal(s.pays.find(p => p.no === '2026-002')?.amount ?? null, null);
    await done(page, errors, ctx);
  }

  /* ── пошкоджений файл ── */
  {
    const {ctx, page, errors} = await open(browser, {broken: ['state.broken-1.json']});
    assert.deepEqual(await snap(page), {why: 'broken'});
    assert.deepEqual(await pull(page, 2), {n: 2, json: null, why: 'broken'});
    await done(page, errors, ctx);
  }

  /* ── вікно сховане, пройшов синк: курс не губиться; і без жодного рахунку банку ── */
  for (const withAccounts of [true, false]) {
    const raw = withAccounts ? phoneRaw() : {accounts: [], items: {}, fetched: {}, synced: 0};
    const {ctx, page, errors} = await open(browser, {raw});
    await page.evaluate(async () => {
      Object.defineProperty(document, 'hidden', {get: () => true, configurable: true});
      await monoReload();
    });
    const got = await pull(page, 3);
    assert.equal(got.why, null, withAccounts ? 'після синку — свіжий знімок' : 'без рахунків курс теж читається');
    assert.ok(JSON.parse(got.json).sources.fx);
    await done(page, errors, ctx);
  }

  /* ── жива ціна: лише новіша за звіт і в його валюті ── */
  {
    const {ctx, page, errors} = await open(browser);
    await page.waitForFunction(() => window.FX_NOW);
    // Підставні ціни «старіють», тож вкладка сама йде по нові: тут це очікувано.
    await page.evaluate(() => { window.__quotesSync = []; });
    /* Звіт — сьогоднішній; часи — від місцевого полудня, щоб «учора» не залежало від години прогону. */
    const set = async change => {
      await page.evaluate(change => {
        const noon = Date.parse(todayISO() + 'T12:00:00') / 1000;
        window.__noon = noon;
        window.FX_NOW = {USD: 40, EUR: 45, GBP: 50};
        INV.fetched.ibkr = noon;
        window.__keep ||= JSON.stringify({q: QUOTES, p: INV.pos});
        const k = JSON.parse(window.__keep);
        QUOTES = k.q; INV.pos = k.p;
        const q = QUOTES.quotes, pos = s => INV.pos.find(p => p.symbol === s);
        QUOTES.fetched = noon;
        if (change === 'pence') {             // Лондон: Yahoo — у пенсах, звіт — у фунтах
          pos('TSTA').ccy = 'GBP'; q.TSTA.ccy = 'GBp'; q.TSTA.ysym = 'TSTA.L';
        }
        if (change === 'misses') QUOTES.misses = ['TSTB'];
        if (change === 'crypto') pos('TSTB').kind = 'crypto';
        if (change === 'yesterday') q.TETF.at = noon - 86400;
        /* Звіт завантажено сьогодні, а ціни в ньому давніші (TETF) чи з того самого дня (TSTB). */
        if (change === 'lag') {
          const day = d => isoLocal(new Date((noon - d * 86400) * 1000));
          q.TETF.at = q.TSTB.at = noon - 86400;
          pos('TETF').asOf = day(2); pos('TSTB').asOf = day(1);
        }
        if (change === 'ages') { q.TSTA.at = noon - 60; q.TSTB.at = noon - 600; q.TETF.at = noon - 86400; }
        if (change === 'none') for (const x of Object.values(q)) x.at = noon - 86400;
        render();
      }, change);
      const s = await snap(page);
      return {s, pos: n => s.positions.find(p => p.symbol === n), noon: await page.evaluate(() => window.__noon)};
    };

    /* «Сьогодні» на вкладці: очікуване рахуємо окремо, з самих котирувань. */
    const today = async () => {
      const got = await page.evaluate(() => {
        go('inv');
        const d = [...document.querySelectorAll('#invDyn .d')].find(x => x.querySelector('.t').textContent === 'Сьогодні');
        const ui = d ? d.querySelector('.v').textContent : null;
        go('overview');
        return {ui, k: baseK(), rows: INV.pos.filter(p => p.src === 'ibkr' && QUOTES.quotes[p.symbol]).map(p => {
          const q = QUOTES.quotes[p.symbol];
          return [p.symbol, p.qty * (q.price - q.prev) * window.FX_NOW[p.ccy]];
        })};
      });
      return {ui: got.ui == null ? null : num(got.ui),
        want: (skip = []) => got.rows.filter(([s]) => !skip.includes(s)).reduce((a, [, v]) => a + v, 0) / got.k};
    };

    let r = await set('plain');
    const plain = await today();
    assert.notEqual(plain.ui, null, '«Сьогодні» є');
    near(plain.ui, plain.want(), '«Сьогодні» = зміна всіх живих цін', 1);
    near(r.s.capital.inv_day, plain.ui, 'inv_day = плашка', 1);
    near(r.pos('TSTA').value, 10 * 152 * 40, 'звичайний випадок: жива ціна діє', 0.01);
    near(r.pos('TSTB').value, 20 * 49 * 40, 'TSTB жива', 0.01);
    assert.equal(r.s.sources.quotes, r.noon, 'без at — час усього оновлення');

    r = await set('pence');
    near(r.pos('TSTA').value, 10 * 150 * 50, 'GBp проти GBP: ціна зі звіту', 0.01);
    assert.equal(r.pos('TSTA').day_pct, null);
    assert.ok(!r.s.pays.some(p => p.title === 'Дивіденди TSTA'), 'дивіденди в пенсах — не у фунтах');
    await compareWithScreen(page, 'чужа валюта');
    const pence = await today();
    near(pence.ui, pence.want(['TSTA']), '«Сьогодні» без паперу, чия ціна в пенсах', 1);
    near(r.s.capital.inv_day, pence.ui, 'inv_day без паперу в пенсах', 1);

    /* Жива крипта брокера — не в «Паперах», тож і не в «Сьогодні» телефона. */
    r = await set('crypto');
    const coin = await today();
    near(coin.ui, coin.want(['TSTB']), '«Сьогодні» без крипти', 1);
    near(r.s.capital.inv_day, coin.ui, 'inv_day без крипти', 1);

    r = await set('misses');
    near(r.pos('TSTB').value, 20 * 50 * 40, 'misses без at: ціна зі звіту', 0.01);
    near(r.pos('TSTA').value, 10 * 152 * 40, 'сусід лишається живим', 0.01);

    r = await set('yesterday');
    near(r.pos('TETF').value, 30 * 100 * 40, 'учорашня ціна проти сьогоднішнього звіту', 0.01);

    r = await set('lag');
    near(r.pos('TETF').value, 30 * 101 * 40, 'ціна новіша за ціни звіту, хоч звіт завантажено пізніше', 0.01);
    near(r.pos('TSTB').value, 20 * 50 * 40, 'той самий день: у звіті вже закриття', 0.01);
    const said = await page.evaluate(() => ({text: advDigest(), k: baseK()}));
    const worth = r.s.positions.reduce((a, p) => a + p.value, 0) / said.k;
    near(num(said.text.match(/Портфель: ([^.]+)\./)[1]), worth, 'Порадник називає ту саму суму портфеля', 1);

    r = await set('ages');
    assert.equal(r.s.sources.quotes, r.noon - 600, 'sources.quotes — найстаріша з живих');

    r = await set('none');
    assert.equal(r.s.sources.quotes, null, 'жодної живої ціни');
    assert.equal(r.s.capital.inv_day, null);
    assert.equal((await today()).ui, null, 'без живих цін плашки теж немає');
    const nullFile = path.join(root, '.test-artifacts', 'phone_snap_noquotes.json');
    fs.writeFileSync(nullFile, JSON.stringify(r.s));
    cargoCheck(nullFile);

    /* Звіту не було коли отримано — умову віку не застосовуємо. */
    await page.evaluate(() => { delete INV.fetched.ibkr; });
    near((await snap(page)).positions.find(p => p.symbol === 'TETF').value, 30 * 101 * 40, 'без часу звіту', 0.01);

    /* Чужий лістинг не закріплюється: Rust шукає символ заново. */
    await set('pence');
    await page.evaluate(() => { window.__qBusy = false; window.__quotesSync = []; invQuotesRefresh(); });
    await page.waitForFunction(() => window.__quotesSync.length > 0);
    const asked = await page.evaluate(() => window.__quotesSync[0].symbols);
    assert.equal(asked.find(x => x.sym === 'TSTA').ysym, null, 'ysym чужої валюти не передаємо');
    assert.equal(asked.find(x => x.sym === 'TSTB').ysym, 'TSTB');

    /* Файл старого вигляду: новий бенчмарк просить свіжі ціни, але сума не міняється, доки вони не прийшли. */
    await set('plain');
    // Свіжий fetched: інакше вкладка сама пішла б по ціни ще до зміни бенчмарка.
    await page.evaluate(() => { QUOTES.fetched = Math.floor(Date.now() / 1000); window.__qBusy = false; window.__quotesSync = []; go('inv'); });
    const value = async () => (await snap(page)).positions.find(p => p.symbol === 'TSTA').value;
    await page.$eval('#invDyn [data-bench]', b => b.click());
    // Клік зі сторінки: штучний pinHash вмикає замок, який перехоплює мишу.
    await page.locator('#modal').waitFor({state: 'attached'});
    await page.evaluate(() => { const i = [...document.querySelectorAll('#modal input')].find(x => x.offsetParent !== null);
      i.value = 'QQQ'; i.dispatchEvent(new Event('input', {bubbles: true})); el('modalYes').click(); });
    await page.waitForFunction(() => window.__quotesSync.length > 0, null, {timeout: 5000});
    assert.ok((await page.evaluate(() => window.__quotesSync[0].symbols)).some(x => x.sym === 'QQQ'));
    near(await value(), 10 * 152 * 40, 'поки ціни в дорозі, TSTA за живою', 0.01);
    await done(page, errors, ctx);
  }

  /* ── неповна сума: ні знімка, ні точки історії ── */
  const written = page => page.evaluate(async () => {
    window.__nwBusy = false; window.__nwAdds.length = 0; await nwKick(); return window.__nwAdds.length;
  });
  { // основна валюта, курсу якої немає, хоч інші курси є
    const {ctx, page, errors} = await open(browser, {state: {...phoneState(), baseCcy: 'PLN'}});
    await page.waitForFunction(() => window.FX_NOW);
    assert.equal(await page.evaluate(() => fxOf('PLN')), 0);
    assert.deepEqual(await snap(page), {why: 'fx'}, 'гривні з підписом злотого не віддаємо');
    assert.equal(await written(page), 0, 'без курсу основної валюти точку не пишемо');
    assert.ok(await page.evaluate(() => document.querySelector('#nwBody .num-lg')), 'картка капіталу малюється');
    await done(page, errors, ctx);
  }
  { // без рахунків банку курс просить сам nwKick: інакше точки не було б ніколи
    const {ctx, page, errors} = await open(browser, {raw: {accounts: [], items: {}, fetched: {}, synced: 0}});
    assert.equal(await page.evaluate(() => !!window.FX_NOW), false);
    assert.ok(await written(page) >= 1, 'точка капіталу є і без банку');
    await done(page, errors, ctx);
  }
  { // звіт брокера не розібрався: капітал без інвестицій неповний
    const {ctx, page, errors} = await open(browser, {invThrows: true});
    await page.waitForFunction(() => window.FX_NOW);
    assert.deepEqual(await snap(page), {why: 'broken'});
    assert.equal(await written(page), 0, 'без інвестицій точку не пишемо');
    await page.evaluate(async () => {
      window.invNormalize = () => ({pos: [], ivt: [], navh: []});
      await invReload();
    });
    assert.equal((await snap(page)).why, undefined, 'вдалий розбір знімає ознаку');
    assert.equal(await written(page), 1);
    await done(page, errors, ctx);
  }
  { // курсу ще не було — точки немає; приїхав пізніше — зʼявилась сама
    const {ctx, page, errors} = await open(browser, {fxReply: null});
    assert.equal(await written(page), 0, 'без курсів точку не пишемо');
    await page.evaluate(async () => {
      window.__nwBusy = false;
      window.__fx.reply = {rates: {USD: 40, EUR: 45}, at: Math.floor(Date.now() / 1000), stale: false};
      await fxLoad();
    });
    await page.waitForFunction(() => window.__nwAdds.length >= 1, null, {timeout: 10000});
    await done(page, errors, ctx);
  }
  { // браузерна збірка: ні __BOOT__, ні MONO_CCY, ні Tauri
    const ctx = await browser.newContext();
    await ctx.addInitScript(() => localStorage.setItem('wizDone', 'true'));
    await ctx.route(/^https?:/, r => r.abort());
    const page = await ctx.newPage(), errors = [];
    page.on('pageerror', e => errors.push(e.message));
    await page.goto(pathToFileURL(path.join(root, '.test-artifacts', 'synthetic_app.html')).href);
    await page.waitForFunction(() => typeof window.go === 'function');
    assert.equal(await page.evaluate(async () => { await nwKick(); return nwGap(); }), null);
    assert.deepEqual(errors, []);
    await ctx.close();
  }

  /* ── свіжий знімок не чекає банку: Mac чекає на вебвʼю лише 3 с ── */
  {
    const {ctx, page, errors} = await open(browser);
    await page.waitForFunction(() => window.FX_NOW);
    const answers = n => page.waitForFunction(n => (window.__phoneAnswers || []).length >= n, n, {timeout: 10000})
      .then(() => page.evaluate(() => window.__phoneAnswers));
    const ask = (...ns) => page.evaluate(ns => { window.__phoneAnswers = [];
      for (const n of ns) window.__listeners['phone-pull']({payload: {n}}); }, ns);
    const calls = () => page.evaluate(() => window.__fx.calls);
    await page.waitForTimeout(300);
    await page.clock.setFixedTime(new Date(Date.now() + 2 * 3600e3));   // курсу понад годину
    await page.evaluate(() => { window.__fx.hold = true; window.__fx.calls = 0; });
    await ask(51, 52);
    const got = await answers(2).catch(() => assert.fail('з наявним курсом відповідь не має чекати банку'));
    assert.deepEqual(got.map(a => [a.n, a.why]).sort(), [[51, null], [52, null]]);
    assert.equal(await calls(), 1, 'два прохання — один запит курсу');
    // Новий курс доїжджає в тлі, і перемальовування не запускає запитів по колу.
    await page.evaluate(() => { window.__fx.hold = false;
      window.__fx.reply = {rates: {USD: 41, EUR: 46}, at: Math.floor(Date.now() / 1000), stale: false};
      window.__fx.queue.splice(0).forEach(f => f()); });
    await page.waitForFunction(() => window.FX_NOW.USD === 41);
    await page.waitForTimeout(300);
    assert.equal(await calls(), 1);

    // Курсу ще не було: обидва прохання чекають на той самий запит.
    await page.evaluate(() => { window.__fx.hold = true; window.__fx.calls = 0; FX = null; window.FX_NOW = null; });
    await ask(53, 54);
    await page.waitForTimeout(300);
    assert.deepEqual(await page.evaluate(() => window.__phoneAnswers), [], 'без курсу чекаємо');
    assert.equal(await calls(), 1, 'один запит на двох');
    await page.evaluate(() => { window.__fx.hold = false;
      window.__fx.reply = {rates: {USD: 40, EUR: 45}, at: Math.floor(Date.now() / 1000) + 1, stale: false};
      window.__fx.queue.splice(0).forEach(f => f()); });
    assert.deepEqual((await answers(2)).map(a => a.why), [null, null]);
    await done(page, errors, ctx);
  }

  /* ── те, з чим телефон править: мітки, борги за операціями, відбитки, списки вибору ── */
  {
    const base = phoneState();
    const long = 'я'.repeat(121);
    const state = {...base, txTags: {...base.txTags, ph_spend: 'debt', ph_metro: 'bogus'},
      txDebts: {ph_spend: {who: 'Ірина', back: false}},
      txCats: {ph_metro: ['Дорога', 'Метро'], ph_big: [long, long], ph_abroad: [' з пробілом ', 'x']},
      debtsMan: [...base.debtsMan, {id: 'dm:4', who: 'я'.repeat(41), amount: 1, date: '', note: '', back: false}]};
    const {ctx, page, errors} = await open(browser, {state});
    await page.waitForFunction(() => window.FX_NOW);
    const s = await snap(page);
    const op = title => s.ops.find(o => o.title === title);
    assert.deepEqual([op('Пекарня на розі').tag_key, op('Навушники тестові').tag_key, op('Метро').tag_key], ['debt', 'gift', null]);
    assert.ok(s.ops.every(o => 'tag_key' in o && !('memo_masked' in o)));
    // Повернення в категорії руху між своїми лишається `move`: без окремої позначки телефон її не показав би.
    assert.deepEqual([op('Повернення за навушники').refund, op('Пекарня на розі').refund], [true, false]);
    const moved = await page.evaluate(async () => {
      RFN['ph_movein'] = 1; invalidate();
      const o = (await phoneData()).ops.find(x => x.title === 'З картки');
      delete RFN['ph_movein']; invalidate();
      return [o.kind, o.refund];
    });
    assert.deepEqual(moved, ['move', true]);
    const debts = [...s.debts, ...s.debts_back];
    assert.ok(debts.every(d => /^[0-9a-f]{16}$/.test(d.key) && 'op' in d && !('masked' in d)));
    assert.equal(new Set(debts.map(d => d.key)).size, debts.length);
    const mine = s.debts.find(d => d.who === 'Ірина');
    assert.equal(s.ops[mine.op].title, 'Пекарня на розі', 'борг веде на свою операцію');
    assert.equal(s.debts.find(d => d.who === 'Тарас').op, null);

    const cat = n => s.edit.cats.find(c => c.name === n);
    assert.deepEqual(cat('Дорога').subs, ['Метро']);
    assert.ok(cat('Транспорт') && !cat('Транспорт').subs.includes('Транспорт'), 'підкатегорії, що дорівнює категорії, немає');
    assert.ok(!s.edit.cats.some(c => c.name === long || c.name.startsWith(' ') || !c.name), 'назв, яких Rust не прийме, немає');
    const names = s.edit.cats.map(c => c.name);
    assert.deepEqual(names, [...names].sort((a, b) => a.localeCompare(b, 'uk')));
    assert.deepEqual(s.edit.tags, [{key: 'debt', name: 'борг'}, {key: 'rent', name: 'квартира'}, {key: 'family', name: 'рідним'},
      {key: 'gift', name: 'подарунок'}]);
    assert.deepEqual(s.edit.tag_cats, ['Перекази', 'Готівка']);
    assert.deepEqual(s.edit.who, ['Ірина', 'Оля', 'Тарас']);
    assert.equal(s.edit.bank, 'off', 'ключа банку немає');
    assert.equal(s.edit.delete, true);
    assert.equal(await page.evaluate(async () => { window.__BOOT__.hasToken = true; return (await phoneData()).edit.bank; }), 'idle');
    assert.equal(await page.evaluate(async () => { MONO_BUSY = true; const b = (await phoneData()).edit.bank; MONO_BUSY = false; return b; }), 'busy');

    /* Відбиток підписки: від правки — інший, від курсу й нового списання — той самий. */
    const marks = () => page.evaluate(() => Object.fromEntries(phoneSubs(subsMine(), new Map(), d => d || null).subs.map(x => [x.name, x.mark])));
    const all = await snap(page);
    assert.ok(all.subs.every(x => /^[0-9a-f]{16}$/.test(x.mark)) && [...all.finds, ...all.subs_off].every(x => x.mark === null));
    const was = await marks();
    await page.evaluate(() => { window.FX_NOW = {USD: 50, EUR: 55}; });
    assert.deepEqual(await marks(), was, 'курс відбитка не міняє');
    await page.evaluate(() => { window.FX_NOW = {USD: 40, EUR: 45};
      TX.push({id: 'ph_new', date: todayISO(), time: '', merchant: 'Старий хостинг', amount: 415, dir: 'expense',
        cat: 'Підписки', sub: 'Підписки', mcc: '', conf: 'mono', account: 'Чорна картка'});
      SUBS_MAN.find(m => m.key === 'man:1').txIds = ['ph_new']; invalidate(); invalidateSubs(); });
    assert.deepEqual(await marks(), was, 'нове списання відбитка не міняє');
    for (const [field, value] of [['merchant', 'Інша назва'], ['amount', 999], ['period', 'year'], ['cat', 'Інше'], ['note', 'нова']]) {
      const got = await page.evaluate(([field, value]) => { const m = SUBS_MAN.find(m => m.key === 'man:1'), keep = m[field];
        m[field] = value; const row = phoneSubs(subsMine(), new Map(), d => d || null).subs.find(x => x.name === m.merchant);
        m[field] = keep; return row.mark; }, [field, value]);
      assert.notEqual(got, was['Інтернет вдома'], 'відбиток міняється: ' + field);
    }
    const usd = await page.evaluate(() => { const m = SUBS_MAN.find(m => m.key === 'man:2'); m.famt = 11;
      return phoneSubs(subsMine(), new Map(), d => d || null).subs.find(x => x.name === m.merchant).mark; });
    assert.notEqual(usd, was['Хмарне сховище'], 'і від суми у валюті');

    const file = path.join(root, '.test-artifacts', 'phone_snap_edit.json');
    fs.writeFileSync(file, JSON.stringify(await snap(page)));
    cargoCheck(file);
    await done(page, errors, ctx);
  }

  /* ── тека штучних даних: не затирає чужого ── */
  {
    fs.mkdirSync(path.join(root, '.test-artifacts'), {recursive: true});
    const dir = fs.mkdtempSync(path.join(root, '.test-artifacts', 'phone-data-'));
    const run = () => spawnSync(process.execPath, [path.join(root, 'tests', 'helpers', 'phone-data.mjs'), '--out', dir], {encoding: 'utf8'});
    try {
      assert.equal(run().status, 0);
      assert.equal(run().status, 0, 'штучну теку можна переписати');
      fs.writeFileSync(path.join(dir, 'state.json'), '{"wizDone":true}');
      assert.equal(run().status, 1, 'без мітки — відмова');
      assert.equal(fs.readFileSync(path.join(dir, 'state.json'), 'utf8'), '{"wizDone":true}');
    } finally { fs.rmSync(dir, {recursive: true, force: true}); }
  }
  console.log('phone_snap: знімок = «Огляд» і «Інвестиції» (UAH, USD), prepare() приймає, прохання отримує рівно одну відповідь');
} finally {
  await browser.close();
}
