// Суми, пошук і порядок телефона проти Mac (десктопна збірка) на одних штучних
// даних: знімок зі сторінки проходить prepare(), а приклад mobile/ffi
// (`sums`) друкує те, що порахував би міст. Числа Mac беруться з функцій, якими
// малюються «Огляд» і «Операції», а не зі знімка.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import {openDesktop} from './helpers/desktop-boot.mjs';
import {phoneState, phoneRaw, phoneTx, phoneHistory} from './helpers/phone-data.mjs';

const require = createRequire(import.meta.url);
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

/* Копійка; складання тих самих чисел в іншому порядку розходиться ще менше. */
const near = (got, want, what) => assert.ok(Math.abs(got - want) < 0.005, `${what}: телефон ${got}, Mac ${want}`);

function bridge(file, specs) {
  const r = spawnSync('cargo', ['run', '--locked', '--quiet', '--features', 'demo', '--manifest-path',
    path.join(root, 'mobile', 'ffi', 'Cargo.toml'), '--example', 'sums', '--', file, ...specs],
    {encoding: 'utf8', timeout: 280000, maxBuffer: 64 * 1024 * 1024});
  assert.ok(!r.error, `cargo не запустився (${r.error && r.error.code}): встановіть Rust`);
  assert.equal(r.status, 0, 'sums: ' + r.stderr);
  const out = {total: new Map(), cat: new Map(), ids: new Map(), calendar: new Map(), pays: new Map(), subs: null, sub: [], inv: [], work: []};
  for (const line of r.stdout.split('\n').filter(Boolean)) {
    const [kind, spec, ...rest] = line.split('\t');
    if (kind === 'total') out.total.set(spec, rest.map(Number));
    if (kind === 'cat') {
      if (!out.cat.has(spec)) out.cat.set(spec, new Map());
      out.cat.get(spec).set(rest[0], Number(rest[1]));
    }
    if (kind === 'ids') out.ids.set(spec, rest[0] ? rest[0].split(',') : []);
    if (kind === 'calendar') { out.calendar.set(spec, rest); out.pays.set(spec, []); }
    if (kind === 'pay') out.pays.get(spec).push(rest);
    if (kind === 'subs') out.subs = [spec, ...rest];
    if (kind === 'sub') out.sub.push([spec, ...rest]);
    if (kind === 'inv') out.inv.push([spec, ...rest]);
    if (kind === 'work') out.work.push([spec, ...rest]);
  }
  return out;
}

/* Усі числа з тексту: «+43 700 ₴, +18,4 %» → [43700, 18.4]. Знак — окремо, бо
   Mac місцями ставить стрілку, а телефон мінус. Тикери з цифрами — не числа. */
const nums = text => (String(text).replace(/\u00a0|\u202f/g, ' ')
  .match(/(?<![\p{L}\d])\d{1,3}(?: \d{3})+(?:[.,]\d+)?|(?<![\p{L}\d])\d+(?:[.,]\d+)?/gu) || [])
  .map(x => Number(x.replace(/ /g, '').replace(',', '.')));

/* Картки «Податки ФОП» і «Борги» — словами, що на них стоять. */
function macWork() {
  renderFop(); renderDebts();
  const text = n => n ? n.textContent.trim() : '';
  const all = (id, sel) => [...document.querySelectorAll(id + ' ' + sel)];
  const spans = r => [...r.children].map(text);
  return {
    hidden: el('fopCard').hidden,
    lines: all('#fopBody', '.ovline').map(spans), note: text(document.querySelector('#fopBody .ovnote')),
    total: text(document.querySelector('#debtBody .num-lg')), sum: text(document.querySelector('#debtBody .ovnote')),
    people: all('#debtBody', '.debtp').map(b => [...spans(b),
      [...document.querySelectorAll('#debtBody .debtd')].find(d => d.dataset.dd === b.dataset.dp)]
      .map(x => typeof x === 'string' ? x : [...x.querySelectorAll('.debti > .num')].map(text))),
    back: all('#debtBackList', '.debti').map(d => [text(d.querySelector('b')), text(d.querySelector('.num'))]),
  };
}

const MONTHS = ['січня', 'лютого', 'березня', 'квітня', 'травня', 'червня', 'липня', 'серпня', 'вересня', 'жовтня',
  'листопада', 'грудня'];

/* Повертає, скільки чисел звірено. */
function workSame(rows, mac, label) {
  const of = part => rows.filter(r => r[0] === part).map(r => r.slice(1));
  let count = 0;
  const equal = (phone, here, what) => { assert.deepEqual(nums(phone), nums(here), `${label}, ${what}: телефон «${phone}», Mac «${here}»`);
    count += nums(phone).length; };
  assert.equal(of('рік').length, mac.hidden ? 0 : 1, label + ': картка податків');
  if (!mac.hidden) {
    const lines = mac.lines.slice(), sum = lines.pop(), quarters = of('квартал');
    assert.deepEqual(quarters.map(q => q[0]), lines.map(l => l[0]), label + ': квартали');
    // «ЄП 5% 10 700 ₴»: ставка на телефоні стоїть рядком вище, а не в кожному кварталі.
    quarters.forEach(([name, text], i) => equal(text.replace('|', ''), lines[i][1] + ' ' + lines[i][2].replace(/[\d.]+%/, ''), name));
    const tax = Object.fromEntries(of('податок')), brief = t => tax[t] ? tax[t].split(' | ')[0] : '';
    equal(brief('Дохід за рік'), sum[1], 'дохід');
    const [, total, parts, last, dates] = mac.note.match(/≈ (.*?)\s*\((.*?)\)\.\s*За (.*?): (.*?)\. Суми/) || assert.fail(mac.note);
    equal(of('рік')[0][1], total, 'до сплати');
    equal([brief('Єдиний податок'), brief('Військовий збір'), brief('ЄСВ')].join(' '), parts, 'частини');
    const day = t => { const [, d, m] = t.match(/^до (\d+) (\S+)/); return `${d.padStart(2, '0')}.${String(MONTHS.indexOf(m) + 1).padStart(2, '0')}`; };
    assert.deepEqual(of('строк').map(([t, d]) => [t, day(d)]),
      [['Декларація за ' + last, dates.match(/декларація до (\S+),/)[1]], ['Сплата за ' + last, dates.match(/сплата до (\S+)$/)[1]]], label);
    count += 2;
  }
  const people = of('людина'), [[note, total]] = of('борги');
  if (!mac.total) assert.equal(note, '', label);
  else {
    equal(total.split(' | ')[0], mac.total, 'разом винні');
    equal(note + ' ' + total.split(' | ')[1], mac.sum, 'підпис боргів');
  }
  assert.equal(people.length, mac.people.length, label + ': людей');
  let at = 0;
  const items = of('борг');
  people.forEach(([who, text], i) => {
    const [name, sum, here] = mac.people[i];
    assert.ok(name.toLowerCase().includes(who.toLowerCase().split(' •••')[0]), `${label}: ${who} / ${name}`);
    equal(text, sum + ' ' + name.split('·').pop(), who);
    here.forEach(x => equal(items[at++][1], x, who + ', борг'));
  });
  assert.equal(at, items.length);
  assert.deepEqual(of('повернуто').map(r => r[0].toLowerCase()), mac.back.map(r => r[0].toLowerCase().replace(/\d{9,}/, '•••')), label + ': повернуті');
  of('повернуто').forEach(([who, text], i) => equal(text, mac.back[i][1], 'повернуто ' + who));
  return count;
}

/* «Інвестиції»: вкладка Mac у кожному вікні, році й зрізі. Нічого не рахуємо
   самі — лише читаємо, що написано. */
function macInvest() {
  /* Шматки окремо: textContent зліпив би «52 тижні» з числом після них. */
  const text = n => { if (!n) return '';
    const walk = document.createTreeWalker(n, NodeFilter.SHOW_TEXT), out = [];
    while (walk.nextNode()) out.push(walk.currentNode.data.trim());
    return out.filter(Boolean).join(' | '); };
  /* Точки ліній — з підказки курсора: там Mac підписує кожен день. */
  let hovered = [], price = [];
  const strip = html => { const d = document.createElement('div'); d.innerHTML = html || ''; return d.textContent; };
  const draw = window.hoverize;
  window.hoverize = (host, dates, vals, fmtV, notes) => {
    const list = dates.map((d, i) => [d, strip(fmtV(vals[i])), strip(notes && notes[d])]);
    if (host.dataset.qhov) price = list; else hovered = list;
    return draw(host, dates, vals, fmtV, notes);
  };
  const q = (sel, root = document) => root.querySelector(sel);
  const all = (sel, root = document) => [...root.querySelectorAll(sel)];
  const kpis = host => all('.kpi', el(host)).map(k => [text(q('.lbl', k)), text(q('.val', k)) + ' ' + text(q('.sub', k))]);
  const rows = host => all('.invgrp', el(host)).map(g => [text(q('.invgt', g)), text(q('.invgsum', g)),
    all('.invrow', g).map(r => [r.dataset.invsym, text(q('.invmain', r)) + ' ' + text(q('.invamt', r))])]);
  const press = (host, sel) => { q(sel, el(host)).click(); };
  const bars = host => all('.ivb', el(host)).map(b => [text(b.children[0]), text(b.children[2])]);
  const out = {windows: {}, divs: {}, split: {}, taxes: {}, assets: {}};
  INVPER = 'all'; INVMODE = 'profit'; INVSEG = 'sec'; INVOPEN = null;
  go('inv');
  out.papers = {kpis: kpis('invKpis'), groups: rows('invPos')};
  out.plats = all('.invplat').map(r => [text(q('b', r)), text(q('.invamt', r))]);
  for (const per of all('#invPerSeg [data-iper]').map(b => b.dataset.iper)) {
    out.windows[per] = {};
    for (const mode of ['value', 'profit']) {
      press('invPerSeg', `[data-iper="${per}"]`);
      press('invModeSeg', `[data-imode="${mode}"]`);
      const w = out.windows[per];
      w[mode] = {line: text(q('#invNav .invnavlbl')), points: hovered};
      w.tiles = all('#invDyn .d').map(d => [text(q('.t', d)), text(q('.v', d)), q('.v', d).className]);
      w.note = text(el('invTwrNote'));
    }
  }
  for (const per of all('#invDivPer [data-idper]').map(b => b.dataset.idper)) {
    press('invDivPer', `[data-idper="${per}"]`);
    press('invDivSeg', '[data-idiv="m"]');
    const months = all('[data-dvm]', el('invDiv')).map(c => { c.onmouseenter();
      const tip = q('.qlab', el('invDiv')); return [c.dataset.dvm, +tip.style.opacity ? text(tip) : '']; });
    const note = text(q('.invnote', el('invDiv')));
    press('invDivSeg', '[data-idiv="' + all('#invDivSeg [data-idiv]').map(b => b.dataset.idiv).find(x => x !== 'm') + '"]');
    out.divs[per] = {months, note, who: bars('invDiv')};
  }
  out.next = all('#invDivNext .invmini').map(r => [text(q('b', r)), text(q('.num', r))]);
  out.ahead = text(q('#invDivNext .invnote'));
  for (const kind of all('#invAllocSeg [data-ialloc]').map(b => b.dataset.ialloc)) {
    press('invAllocSeg', `[data-ialloc="${kind}"]`);
    out.split[kind] = bars('invAlloc');
    if (kind === 'pos') out.steps = text(q('#invAlloc .invnote'));
  }
  for (const year of all('#invTaxSeg [data-taxy]').map(b => b.dataset.taxy)) {
    press('invTaxSeg', `[data-taxy="${year}"]`);
    out.taxes[year] = all('#invTax > .invline').map(r => [text(r.children[0]), text(r.children[1])]);
  }
  out.realized = all('#invTax .invyr').map(r => [text(r.children[0]), text(r.children[2])]);
  out.wins = text(q('#invTax .invsub .invnote'));
  out.goal = text(el('invGoalHint')) + ' | ' + text(el('invGoal'));
  out.watch = all('#invWatchList .invrow').map(r => [text(q('b', r)), text(q('.invmeta', r)) + ' | ' + text(q('.invamt', r))]);
  const details = host => all('.invrow', el(host)).map(r => r.dataset.invsym).map(sym => {
    q(`[data-invsym="${sym}"]`, el(host)).click();
    const d = q('.invdet', el(host)), old = QRANGE[sym];
    const got = {head: text(q('.invqhead', d)), stats: text(q('.qstats', d)), facts: text(q('.invfacts', d)),
      legend: text(q('.invlegend:last-of-type', d)), points: q('[data-qhov]', d) ? price : [],
      deals: all('.tr2', d).map(r => text(r))};
    QRANGE[sym] = old;
    q(`[data-invsym="${sym}"]`, el(host)).click();
    return [sym, got];
  });
  out.assets = Object.fromEntries(details('invPos'));
  press('invSeg', '[data-iseg="cry"]');
  out.coins = {kpis: kpis('invKpisC'), groups: rows('invPosC'), points: hovered};
  Object.assign(out.assets, Object.fromEntries(details('invPosC')));
  press('invSeg', '[data-iseg="sec"]');
  window.hoverize = draw;
  return out;
}

/* Кожне число телефона мусить стояти в тому самому місці вкладки Mac. */
function investSame(rows, mac) {
  let count = 0;
  const of = part => rows.filter(r => r[0] === part).map(r => [r[1], r[2] || '']);
  const one = (part, name) => { const r = of(part).find(r => r[0] === name); assert.ok(r, `телефон має «${part}: ${name}»`); return r[1]; };
  /* Цілі гривні на екранах округлено, тож дозволяємо одиницю; решта — точно. */
  const close = (a, b) => Math.abs(a - b) <= (Number.isInteger(a) && Number.isInteger(b) && a > 100 ? 1 : 0.0501);
  const inside = (phone, here, what) => {
    const want = nums(here), list = nums(phone);
    assert.ok(list.length, `${what}: є число у «${phone}»`);
    for (const x of list) assert.ok(want.some(y => close(x, y)), `${what}: телефон «${phone}», Mac «${here}»`);
    count += list.length;
  };
  const kpi = (list, name) => list.find(k => k[0].startsWith(name))[1];

  const {papers, coins} = mac;
  inside(one('папери', 'разом'), kpi(papers.kpis, 'Вартість'), 'папери');
  inside(one('папери', 'вкладено'), kpi(papers.kpis, 'Вкладено'), 'вкладено');
  inside(one('папери', 'прибутку'), kpi(papers.kpis, 'Нереалізований'), 'прибуток');
  inside(one('папери', 'портфеля'), kpi(papers.kpis, 'Вартість'), 'частка паперів');
  inside(one('крипта', 'разом'), kpi(coins.kpis, 'Вартість'), 'крипта');
  inside(one('крипта', 'у монетах'), kpi(coins.kpis, 'Монети'), 'монети');
  inside(one('крипта', 'у стейблах'), kpi(coins.kpis, 'Стейбли'), 'стейбли');
  for (const [part, half] of [['папери', papers], ['крипта', coins]]) {
    assert.deepEqual(of(part + ' група').map(r => r[0]), half.groups.map(g => g[0]), part + ': групи');
    for (const [name, sum] of half.groups) inside(one(part + ' група', name), sum, name);
    const here = half.groups.flatMap(g => g[2]);
    assert.deepEqual(of(part + ' рядок').map(r => r[0]), here.map(r => r[0]), part + ': позиції в тому самому порядку');
    of(part + ' рядок').forEach(([name, text], i) => inside(text, here[i][1], name));
  }
  for (const [name, text] of of('платформа')) inside(text, mac.plats.find(p => p[0] === name)[1], name);

  const titles = {'1d': '1Д', 30: '1М', 91: '3М', 182: '6М', ytd: 'YTD', 365: 'Рік', all: 'Все'};
  const label = t => t.replace(' ▾', '').replace('за вікно', 'за період').replace('Сьогодні', 'за день').replace(' сьогодні', ' за день');
  /* Mac пише дату «2026-12-21», телефон — словами: порядок точок однаковий. */
  const same = (part, points) => {
    const phone = of(part);
    assert.equal(phone.length, points.length, part + ': точок');
    phone.forEach(([day, text], i) => {
      const [sum, note] = text.split(' | '), [date, value, deals] = points[i];
      const [a, b] = [nums(sum)[0], nums(value)[0]];
      assert.ok(close(a, b), `${part}, ${date} (${day}): телефон ${sum}, Mac ${value}`);
      assert.equal(sum.includes('−') && a > 0, value.includes('−') && b > 0, `${part}, ${date}: знак`);
      for (const word of note.match(/[A-Z]{3,}/g) || []) assert.ok(deals.includes(word), `${part}, ${date}: ${note} / ${deals}`);
      assert.equal(Boolean(note), Boolean(deals), `${part}, ${date}: позначка угоди`);
      count++;
    });
  };
  for (const [per, w] of Object.entries(mac.windows)) {
    const name = titles[per], tiles = of('вікно ' + name);
    // «Сьогодні» у довгих вікнах на телефоні стоїть у підсумку зверху.
    const here = w.tiles.filter(t => per === '1d' || t[0] !== 'Сьогодні');
    assert.equal(tiles.length, here.length, `вікно ${name}: плитки ${tiles.map(t => t[0])} / ${here.map(t => t[0])}`);
    tiles.forEach(([title, value], i) => {
      if (per !== '1d') assert.equal(title, label(here[i][0]));
      inside(value, here[i][1], `вікно ${name}, ${title}`);
      assert.equal(value.includes('−'), here[i][1].includes('−'), `вікно ${name}, ${title}: знак`);
    });
    if (per !== '1d') { const note = one(`вікно ${name} примітка`, ''); if (nums(note).length) inside(note, w.note, 'примітка ' + name); }
    same(`лінія ${name} дохід`, w.profit.points);
    same(`лінія ${name} вартість`, w.value.points);
  }
  same('лінія крипти', coins.points);

  const divTitle = {6: '6М', 12: '12М', 24: '24М', all: 'Все'};
  for (const [per, d] of Object.entries(mac.divs)) {
    const part = 'дивіденди ' + divTitle[per];
    for (const [name, text] of of(part)) inside(text, d.note, `${part}: ${name}`);
    assert.deepEqual(of(part + ' хто').map(r => r[0]), d.who.map(w => w[0].split(' | ')[0]), part);
    of(part + ' хто').forEach(([name, text], i) => inside(text, d.who[i].join(' | '), part + ' ' + name));
    const months = of(part + ' місяць');
    assert.deepEqual(months.map(m => m[0]), d.months.map(m => m[0]), part + ': місяці');
    months.forEach(([ym, text], i) => d.months[i][1] ? inside(text, d.months[i][1], ym) : assert.equal(nums(text)[0], 0, ym));
  }
  assert.deepEqual(of('очікується').map(r => r[0]), mac.next.map(n => n[0]));
  of('очікується').forEach(([name, text], i) => inside(text, mac.next[i][1], name));
  inside(one('очікується примітка', ''), mac.ahead + ' 365', 'за оголошеними ставками');

  const cuts = {pos: 'Позиції', sect: 'Сектори', ctry: 'Країни', ccy: 'Валюти'};
  for (const [kind, bars] of Object.entries(mac.split)) {
    const list = of('розподіл ' + cuts[kind]);
    assert.deepEqual(list.map(r => r[0]), bars.map(b => b[0].split(' | ')[0]), cuts[kind]);
    list.forEach(([name, text], i) => inside(text, bars[i].join(' | '), `${cuts[kind]}: ${name}`));
  }
  assert.ok(of('кроки').length >= 2, 'є кроки до цілей');
  for (const [name, sum] of of('кроки')) {
    const step = mac.steps.toLowerCase().split('·').find(x => x.includes(name.toLowerCase()));
    assert.ok(step, `${name}: ${mac.steps}`);
    inside(sum, step, name);
  }

  assert.equal(Object.keys(mac.taxes).length, 2, 'два податкові роки');
  for (const [year, lines] of Object.entries(mac.taxes)) {
    const list = of('податки ' + year);
    assert.equal(list.length, lines.length, 'рядки податків ' + year);
    list.forEach(([name, text], i) => { inside(text, lines[i][1], `${year}: ${name} / ${lines[i][0]}`);
      assert.equal(text.includes('−'), lines[i][1].includes('−'), `${year}: ${name}: знак`); });
  }
  for (const [name, sum] of of('результат')) {
    if (name === 'успішних') { inside(sum, mac.wins, name); continue; }
    const here = mac.realized.find(r => r[0] === name)[1];
    inside(sum, here, 'результат ' + name);
    assert.equal(sum.includes('−'), here.includes('−'), 'результат ' + name + ': знак');
  }
  for (const [name, text] of of('ціль')) if (nums(text).length) inside(text, mac.goal, 'ціль: ' + name);
  assert.deepEqual(of('стежу').map(r => r[0]), mac.watch.map(w => w[0]));
  of('стежу').forEach(([name, text], i) => { if (nums(text).length) inside(text, mac.watch[i][1], 'стежу: ' + name); });

  for (const [sym, a] of Object.entries(mac.assets)) {
    const part = 'папір ' + sym, here = [a.head, a.stats, a.facts, a.legend].join(' | ');
    const row = [...papers.groups, ...coins.groups].flatMap(g => g[2]).find(r => r[0] === sym)[1];
    for (const [name, text] of of(part)) {
      if (name === 'Наступна виплата' || !nums(text).length) continue;
      // Скільки разів продавали, Mac рахує, але не пише.
      const said = name === 'Продано' ? text.replace(/^\d+ раз\S* на /, '') : text;
      inside(said, here + ' | ' + row, `${part}: ${name}`);
    }
    const deals = of(part + ' угода');
    assert.equal(deals.length, a.deals.length, part + ': угод');
    // Дату Mac пише «21.12.26», тож число дня окремим словом там не стоїть.
    deals.forEach(([name, text], i) => { const cut = text.slice(text.search(/[,|]/));
      inside(cut, a.deals[i], `${part}: ${name}`); });
    if (a.points.length) {
      const year = of(part + ' зміна').find(r => r[0] === 'Рік');
      inside(year[1], nums(a.head).slice(-1).join().replace('.', ','), part + ': за рік');
      same(part + ' лінія', a.points);
    }
  }
  return count;
}

const browser = await chromium.launch({executablePath: process.env.CHROMIUM || undefined});
try {
  const {ctx, page, errors} = await openDesktop(browser, {
    width: 1360, state: phoneState(), raw: phoneRaw(), history: phoneHistory(), tx: phoneTx(), fxPreset: false,
  });
  await page.waitForFunction(() => window.FX_NOW);
  /* Підтверджена знайдена, дві з однаковим ключем (так буває в одного мерчанта з
     дрібними сумами), річна й зупинена. */
  await page.evaluate(() => {
    SUBS_ON[subsCandidates()[0].key] = {};
    const day = n => { const d = new Date(); d.setDate(d.getDate() + n); return isoLocal(d); };
    const add = (key, merchant, amount, period, ago, txIds = []) => SUBS_MAN.push({key, merchant, amount, ccy: 'UAH', period, last: day(-ago), txIds});
    add('man:3', 'Домен сайту', 498, 'year', 90);
    /* Зупинена — та, чиї списання апка бачила й перестала бачити. Без жодної
       операції (готівка) підписка активна, доки її не вимкнуть. */
    const paid = [260, 230, 200].map(n => ({id: 'ph_mag' + n, date: day(-n), time: day(-n) + 'T09:00:00', merchant: 'Журнал', amount: 120, dir: 'expense',
      cat: 'Підписки', sub: 'Підписки', mcc: '', conf: 'mono', balance: 50000, account: 'Чорна картка', acctype: 'black'}));
    TX.push(...paid); invalidate(); dpInvalidate();
    add('man:4', 'Журнал', 120, 'month', 200, paid.map(t => t.id));
    add('man:5', 'Сховище А', 30, 'month', 3);
    add('man:5', 'Сховище Б', 45, 'week', 2);
    invalidateSubs();
  });
  await page.evaluate(() => {
    const day = n => isoLocal(new Date(Date.now() - n * 864e5));
    /* Торік: продаж у мінус і виплата — другий податковий рік зі збитком. */
    const T = (id, type, ago, x) => ({id, src: 'ibkr', type, date: day(ago), symbol: 'TSTB', qty: null, price: null, amount: 0,
      ccy: 'USD', note: '', ...x});
    INV.ivt.push(T('ph_b', 'buy', 420, {qty: 5, price: 80, amount: -400}), T('ph_s', 'sell', 400, {qty: 5, price: 61.5, amount: 307.5, pnl: -92.5}),
      T('ph_d', 'div', 402, {symbol: 'TSTA', amount: 7.35}));
    INV.ivt.sort((a, b) => a.date < b.date ? 1 : a.date > b.date ? -1 : 0);
    INVGOAL = {target: 2e6, monthly: 15000, rate: 8, infl: 4, years: 15};
    INVTGT = {TSTA: 45, TETF: 40, TSTB: 10};
    INVWATCH = [{sym: 'WATA', target: 90}, {sym: 'WATB', target: 130}, {sym: 'WATC', target: null}];
    const q = (price, prev) => ({ysym: 'x', name: 'Synthetic watch', price, prev, ccy: 'USD', w52Low: 71.5, w52High: 144.25, closes: [], dates: []});
    Object.assign(QUOTES.quotes, {WATA: q(104.2, 101), WATB: q(121.75, 125)});
    Object.assign(QUOTES.quotes.TSTA, {dayLow: 149.1, dayHigh: 153.4, volume: 14.2e6});
    CRYHIST = [9, 6, 4, 2, 1].map((n, i) => ({date: day(n), value: 4600 + i * 35.5}));
    const grid = Array.from({length: 40}, (_, i) => `${day(0)} ${String(10 + Math.floor(i / 12)).padStart(2, '0')}:${String(i % 12 * 5).padStart(2, '0')}`);
    const live = (prev, step) => ({prev, price: prev + step * 39, dates: grid, closes: grid.map((_, i) => prev + step * i - (i % 7) * 0.05)});
    window.QT = {fetched: Math.floor(Date.now() / 1000), quotes: {TSTA: live(150, 0.05), TSTB: live(50, -0.02), TETF: live(100, 0.03), SPY: live(498, 0.05)}};
  });
  const snap = await page.evaluate(() => phoneData());
  const today = await page.evaluate(() => todayISO());

  /* Усі нові поля трапляються у штучних даних: інакше звіряти нема чого. */
  for (const key of ['id', 'sub', 'mcc', 'comment', 'counter', 'note', 'memo', 'tag', 'cashback',
    'commission', 'balance', 'in_op', 'rate', 'refund_of', 'refunded_by', 'pair'])
    assert.ok(snap.ops.some(o => o[key] !== null), 'у знімку є ' + key);
  assert.ok(snap.ops.some(o => o.manual), 'є операція, додана вручну');
  assert.ok(snap.mccs.length && snap.accounts.length === 2 && snap.forecast, 'довідник, рахунки й прогноз');
  assert.equal(snap.detail_from, null);
  const usd = snap.accounts.find(a => a.ccy === 'USD');
  assert.deepEqual([usd.name, usd.balance, usd.uah], ['Валютна картка 444111******0000', 1200.25, 1200.25 * 40]);

  /* Прогноз: картка «Огляду» показує ті самі числа, що пішли в знімок. */
  await page.evaluate(() => go('overview'));
  const card = await page.textContent('#fcast');
  const shown = await page.evaluate(f => [money(f.rest), money(f.spent), money(f.typ), money(f.proj)], snap.forecast);
  for (const part of shown) assert.ok(card.includes(part), `на картці «Прогноз» є ${part}: ${card}`);

  const [y, m] = today.split('-').map(Number);
  const ym = today.slice(0, 7);
  const back = (months, day) => {
    const d = new Date(Date.UTC(y, m - 1 - months, day));
    return d.toISOString().slice(0, 10);
  };
  const periods = [
    [`period=month:${ym}`, '1m'], ['period=three', '3m'], ['period=half', '6m'], ['period=year', '12m'],
    ['period=all', 'all'],
    [`period=custom:${back(2, 14)}:${back(0, 1)}`, [back(2, 14), back(0, 1)]],
    [`period=custom:${back(3, 1)}:${back(2, 20)}`, [back(3, 1), back(2, 20)]],
  ];

  const word = await page.evaluate(() => MCCNAME['5814'].toLowerCase().split(/[\s,]+/)[0]);
  const queries = ['таксі', 'оплата доларової', 'техніка', '5814', word, 'студії', 'контрагент',
    back(0, 1), '>500', '<50'];
  const sorts = ['date', 'amount', 'merchant', 'category'].flatMap(k => [`sort=${k}:asc`, `sort=${k}:desc`]);

  /* Розгорнуті рядки «Огляду»: набір операцій — той самий, що в категорії
     (`rowsOfCat`) і мерчанта (`renderTopMerch`) на Mac. */
  const briefs = await page.evaluate(ym => {
    go('overview');
    document.querySelector('[data-p="1m"]').click();
    const rows = inPeriod(), newest = list => list.sort((a,b) => (b.date + (b.time || '')).localeCompare(a.date + (a.time || '')))
      .slice(0, OV_CAP).map(t => t.id);
    return [
      ...groupSum(rows, catOf).slice(0, 9).map(c => [`brief=month:${ym}:cat:${c.k}`, newest(rowsOfCat(rows, c.k))]),
      ...groupSum(rows, t => t.merchant).slice(0, 10).filter(d => !/UA\d/.test(d.k)).map(d =>
        [`brief=month:${ym}:merchant:${d.k}`, newest(rows.filter(t => t.merchant === d.k && (inSpend(t) || isIncome(t))))]),
    ];
  }, ym);

  const file = path.join(root, '.test-artifacts', 'phone_sums.json');
  fs.mkdirSync(path.dirname(file), {recursive: true});
  fs.writeFileSync(file, JSON.stringify(snap));
  const back12 = snap.calendar.from, months = Array.from({length: 25}, (_, i) => {
    const d = new Date(Date.UTC(+back12.slice(0, 4), +back12.slice(5) - 1 + i, 1));
    return d.toISOString().slice(0, 7);
  });
  const linked = [...snap.subs, ...snap.finds].filter(s => s.ops.length);
  const got = bridge(file, [...months.map(m => 'calendar=' + m), 'subs=', 'inv=', ...linked.map(s => 'regular=' + s.key),
    ...periods.map(p => p[0]), ...queries.map(q => 'query=' + q), ...sorts,
    ...briefs.map(b => b[0])]);
  assert.ok(briefs.length >= 8, 'є що розгортати');
  for (const [spec, want] of briefs) {
    assert.ok(want.length, spec + ': є операції');
    assert.deepEqual(got.ids.get(spec), want, spec);
  }

  for (const [spec, mac] of periods) {
    const want = await page.evaluate(mac => {
      go('overview');
      if (Array.isArray(mac)) setRange(...mac);
      else document.querySelector(`[data-p="${mac}"]`).click();
      const rows = inPeriod();
      return {exp: sum(rows, 'expense'), inc: sum(rows, 'income'), cats: groupSum(rows, catOf).map(c => [c.k, c.v])};
    }, mac);
    const [exp, inc] = got.total.get(spec);
    near(exp, want.exp, spec + ' витрати');
    near(inc, want.inc, spec + ' надходження');
    const nonzero = list => new Map(list.filter(([, v]) => Math.abs(v) >= 0.005));
    const phone = nonzero([...(got.cat.get(spec) || [])]), here = nonzero(want.cats);
    assert.deepEqual([...phone.keys()].sort(), [...here.keys()].sort(), spec + ' категорії');
    for (const [name, v] of here) near(phone.get(name), v, `${spec} «${name}»`);
    assert.ok(want.exp > 0, spec + ': є що звіряти');
  }

  /* Пошук і порядок — тим самим filteredTx(), що й список на Mac. */
  const macIds = (q, sort) => page.evaluate(({q, sort}) => {
    go('tx');
    S.ids = null; S.sort = sort;
    el('fCat').value = ''; el('fDir').value = ''; el('qAll').checked = true; el('q').value = q;
    const today = todayISO();
    return filteredTx().filter(t => t.date <= today).map(t => t.id);
  }, {q, sort});
  for (const q of queries) {
    const want = await macIds(q, {k: 'date', dir: -1});
    assert.ok(want.length, `запит «${q}» щось знаходить`);
    assert.deepEqual(got.ids.get('query=' + q), want, `запит «${q}»`);
  }
  /* Назву з IBAN телефон бачить замаскованою, тож її місце в абетці інше. */
  const masked = id => id !== 'ph_iban';
  for (const spec of sorts) {
    const [k, way] = spec.slice('sort='.length).split(':');
    const want = await macIds('', {k: k === 'category' ? 'cat' : k, dir: way === 'asc' ? 1 : -1});
    assert.deepEqual(got.ids.get(spec).filter(masked), want.filter(masked), spec);
  }

  /* «Підписки»: те, що написано на вкладці Mac, проти рядків, готових для телефона. */
  const num = s => Number(String(s).replace(/[^\d,−-]/g, '').replace('−', '-').replace(',', '.')) || 0;
  const same = (a, b, what) => assert.ok(Math.abs(num(a) - num(b)) <= 1, `${what}: телефон ${a}, Mac ${b}`);
  const mac = await page.evaluate(() => {
    go('subs');
    const all = (root, sel) => [...document.querySelectorAll(root + ' ' + sel)];
    const text = (r, sel) => { const n = r.querySelector(sel); return n ? n.textContent.trim() : ''; };
    const own = r => { const n = r.querySelector('.amt').cloneNode(true), fx = n.querySelector('.subfx');
      if (fx) fx.remove(); return [n.textContent.trim(), fx ? fx.textContent.trim() : '']; };
    const row = r => [text(r, '.nm'), text(r, '.subwhen'), ...own(r)];
    return {tiles: all('#subTotals', '.val').map(n => n.textContent), mine: all('#subMine', '.subrow').map(row),
      finds: all('#subFound', '.subrow').map(row),
      off: all('#subOff', '.subrow').map(r => [text(r, '.nm'), ...own(r)])};
  });
  same(got.subs[0], mac.tiles[0], 'підписки на місяць');
  same(got.subs[1], mac.tiles[1], 'підписки на рік');
  const kinds = kind => got.sub.filter(r => r[0] === kind);
  const [active, stopped] = [kinds('active'), kinds('stopped')];
  assert.deepEqual(mac.tiles[2].match(/\d+/g).map(Number), [active.length, stopped.length], 'активних і зупинених');
  assert.equal(stopped.length, 1);
  const line = (phone, here) => {
    const [, , title, day, , sum, own] = phone, [name, when, amount, fx] = here;
    assert.equal(title, name);
    assert.equal(day, when.startsWith('зупинена') ? '' : String(+when.slice(0, 2)), title + ': день списання');
    same(sum, amount, title);
    same(own, fx, title + ' у своїй валюті');
  };
  const stops = r => r[1].startsWith('зупинена');
  for (const [phone, here] of [[active, mac.mine.filter(r => !stops(r))], [stopped, mac.mine.filter(stops)], [kinds('find'), mac.finds]]) {
    assert.equal(phone.length, here.length);
    phone.forEach((r, i) => line(r, here[i]));
  }
  assert.deepEqual(kinds('off').map(r => r[2]), mac.off.map(r => r[0]), 'вимкнені — ті самі й у тому самому порядку');
  assert.ok(mac.off.length);
  kinds('off').forEach((r, i) => { same(r[5], mac.off[i][1], r[2]); same(r[6], mac.off[i][2], r[2] + ' у своїй валюті'); });
  assert.equal(new Set(got.sub.map(r => r[1])).size, got.sub.length, 'ключі різні, навіть коли на Mac однакові');

  /* Операції підписки — ті самі, що відкриває кнопка «Операції» на Mac. */
  const confirmed = snap.subs.filter(s => s.ops.length);
  assert.ok(confirmed.length, 'є підписка з операціями');
  for (const s of confirmed) {
    const want = await page.evaluate(name => {
      const s = subsMine().find(x => x.merchant === name && subTxIds(x).length);
      openTx({ids: subTxIds(s), label: ''});
      const ids = filteredTx().map(t => t.id);
      S.ids = null; go('subs');
      return ids;
    }, s.name);
    assert.ok(want.length > 2);
    assert.deepEqual(got.ids.get('regular=' + s.key).slice().sort(), want.slice().sort(), 'операції підписки ' + s.name);
  }

  /* Календар: кожен місяць, про який знає знімок. */
  let events = 0;
  for (const [i, m] of months.entries()) {
    const want = await page.evaluate(shift => {
      CALM = shift; renderCal();
      const cell = (r, sel) => r.querySelector(sel).textContent.trim();
      const stat = name => { const n = [...document.querySelectorAll('#calBody .calstat')].find(x => x.textContent.startsWith(name));
        return n ? n.querySelector('b').textContent : null; };
      return {out: stat('Спишеться'), inc: stat('Має прийти'), left: stat('Ще попереду'),
        rows: [...document.querySelectorAll('#calBody .calrow')].map(r => [cell(r, '.d'), cell(r, '.a'), r.classList.contains('past')])};
    }, i - 12);
    const spec = 'calendar=' + m, [ym, out, inc, left] = got.calendar.get(spec), rows = got.pays.get(spec);
    assert.equal(ym, m);
    same(out, want.out || 0, m + ' списання');
    same(inc, want.inc || 0, m + ' надходження');
    if (i < 12) assert.equal(left, 'Місяць уже минув');
    // Mac мовчить, коли попереду нуль або все: телефон у цих випадках каже саме це число.
    else if (want.left !== null) same(left, want.left, m + ' попереду');
    else assert.ok(num(left) === 0 || Math.abs(num(left) - num(want.out)) <= 1, `${m} попереду: ${left}`);
    const plain = list => list.map(r => r.join('|')).sort();
    assert.deepEqual(plain(rows.map(([day, , sum, past]) => [+day, Math.round(num(sum)), past === 'true'])),
      plain(want.rows.map(([d, sum, past]) => [+d.slice(0, 2), Math.round(num(sum.replace('+', ''))), past])), m + ' події');
    events += rows.length;
  }
  assert.ok(events > 50, 'є що звіряти: ' + events);

  const compared = investSame(got.inv, await page.evaluate(macInvest));
  assert.ok(compared > 900, 'чисел «Інвестицій» звірено: ' + compared);

  /* Податки ФОП і борги: ставки, рахунки, пора року й люди, яких маска робить тезками. */
  let work = 0;
  const cases = {
    'відсоток': [{mode: 'pct', pct: 5, vz: 1, esv: 0, accs: ['ФОП гривня']}, null, 'mix'],
    'два рахунки й ЄСВ': [{mode: 'pct', pct: 3, vz: 1.5, esv: 1902.34, accs: ['ФОП гривня', 'Другий ФОП']}, '02-05', 'mix'],
    'фіксований': [{mode: 'fix', epMo: 1600, vzMo: 800, esv: 1760, accs: ['Другий ФОП']}, '04-01', 'back'],
    'без налаштувань': [null, '07-20', 'none'],
    'вимкнено': [{mode: 'pct', pct: 0, vz: 0, accs: []}, null, 'mix'],
  };
  for (const [label, [cfg, date, owed]] of Object.entries(cases)) {
    if (date) await page.clock.setFixedTime(new Date(`${y + 1}-${date}T12:00:00`));
    const [s, here] = [await page.evaluate(([cfg, owed]) => {
      const Y = +todayISO().slice(0, 4), today = todayISO();
      for (let i = TX.length - 1; i >= 0; i--) if (String(TX[i].id).startsWith('fop_')) TX.splice(i, 1);
      for (const y of [Y - 1, Y]) for (let m = 1; m <= 12; m++) for (const [account, d] of [['ФОП гривня', '05'], ['Другий ФОП', '19']]) {
        const at = `${y}-${String(m).padStart(2, '0')}-${d}`;
        if (at <= today && (m + +d) % 5) TX.push({id: 'fop_' + y + m + d, date: at, time: at + 'T10:00:00', merchant: 'Замовник', amount: 1234.56 * m + +d,
          dir: 'income', cat: 'Дохід', sub: '', account});
      }
      const D = (n, who, amount, back, x = {}) => ({id: 'dm:' + n, who, amount, date: '', note: '', back, ...x});
      DEBTM = owed === 'none' ? [] : [D(1, 'Оля 380501112233', 900.4, false), D(2, 'Оля 380671112233', 350, false, {note: 'за каву'}),
        D(3, 'Тарас', 1500, false, {date: `${Y}-01-02`}), D(4, 'ТАРАС', 77.7, false), D(5, '', 12, false), D(6, 'Ната', 640, true)]
        .map(m => owed === 'back' ? {...m, back: true} : m);
      store.set('fopCfg', cfg);
      return phoneData();
    }, [cfg, owed]), await page.evaluate(macWork)];
    const file = path.join(root, '.test-artifacts', 'phone_sums_work.json');
    fs.writeFileSync(file, JSON.stringify(s));
    work += workSame(bridge(file, ['work=']).work, here, label);
  }
  assert.ok(work > 90, 'чисел податків і боргів звірено: ' + work);

  assert.deepEqual(errors, []);
  await ctx.close();
  console.log(`phone_sums: ${compared} чисел «Інвестицій», ${work} — податків ФОП і боргів, ${got.sub.length} підписок, ${events} подій за ${months.length} місяців, ${periods.length} періодів, ${queries.length} запитів, ${sorts.length} порядків і ${briefs.length} розгорнутих рядків — телефон = Mac`);
} finally {
  await browser.close();
}
