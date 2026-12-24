#!/usr/bin/env node
/* ═══════════════════════════════════════════════════════════════════
   Гроші · MCP-сервер

   Дає Claude доступ до даних застосунку «Гроші» — READ ONLY.

   Чому саме так:
   • Жодних залежностей. `node groshi-mcp.js` — і все; ніякого npm
     install, нічого ламатися при оновленні Node.
   • Читає ТІ САМІ JSON-файли, що пише апка (%APPDATA%\ua.groshi.desktop).
     Нічого не пише — сервер фізично не має коду запису, тож зіпсувати
     дані апки він не може навіть помилково.
   • Токенів не торкається: Monobank, IBKR і Binance лежать у Диспетчері
     облікових даних Windows, а не у файлах. Сервер їх не бачить і не
     шукає — і не має жодного мережевого коду взагалі.

   Інвестиції беруться з inv_cache.json — нормалізованого зрізу, який
   апка пише сама. Розбір сирого IBKR XML тут неможливий: він потребує
   DOMParser, якого в Node немає. Практичний наслідок один: щоб сервер
   побачив свіжі дані брокера, апку треба хоч раз відкрити після
   синхронізації (вона перезапише кеш).
   ═══════════════════════════════════════════════════════════════════ */

'use strict';
const fs = require('fs');
const path = require('path');
const os = require('os');

/* ── де лежать дані ────────────────────────────────────────────────
   Порядок: змінна оточення (для нестандартних установок) → тека Tauri
   → location.json усередині неї (людина могла перенести дані на інший
   диск кнопкою «Змінити теку»). */
function dataDir() {
  const env = process.env.GROSHI_DIR;
  if (env && fs.existsSync(env)) return follow(env);
  const app = process.env.APPDATA
    || (process.platform === 'darwin'
      ? path.join(os.homedir(), 'Library', 'Application Support')
      : path.join(os.homedir(), '.local', 'share'));
  for (const name of ['ua.groshi.desktop', 'Groshi', 'groshi']) {
    const p = path.join(app, name);
    if (fs.existsSync(p)) return follow(p);
  }
  return follow(path.join(app, 'ua.groshi.desktop'));
}
function follow(base) {
  try {
    const v = JSON.parse(fs.readFileSync(path.join(base, 'location.json'), 'utf8'));
    if (v && v.dir && fs.existsSync(v.dir)) return v.dir;
  } catch (e) { /* покажчика немає — це норма */ }
  return base;
}
const DIR = dataDir();

/* Кеш за mtime: апка може писати файли просто зараз, а перечитувати
   кілька МБ на кожен виклик — марно. */
const _cache = new Map();
function readJson(name, dflt) {
  const p = path.join(DIR, name);
  try {
    const st = fs.statSync(p);
    const hit = _cache.get(name);
    if (hit && hit.mtime === st.mtimeMs) return hit.val;
    const val = JSON.parse(fs.readFileSync(p, 'utf8'));
    _cache.set(name, { mtime: st.mtimeMs, val });
    return val;
  } catch (e) { return dflt; }
}

/* ── нормалізація операцій ─────────────────────────────────────────
   Використовуємо ТОЙ САМИЙ mononorm.js, що й апка (лежить поруч із цим
   файлом): парування переказів між своїми рахунками, дедуп, курси —
   усе вже вирішено там, і другої реалізації бути не повинно. */
let monoNorm = null;
function loadMono() {
  if (monoNorm !== null) return monoNorm;
  try {
    global.window = global.window || {};
    require(path.join(__dirname, 'mononorm.js'));
    monoNorm = global.window.monoNormalize || false;
  } catch (e) { monoNorm = false; }
  return monoNorm;
}
/* Сервер живе довго, а апка тим часом синхронізує банк. `readJson` віддає той
   самий обʼєкт, доки mtime не змінився, тож зміну видно порівнянням посилань.
   Нормалізація дорога — її запускає лише нова виписка; ручні категорії
   накладаються на чисту копію, інакше знята категорія лишалась би назавжди. */
let _base = null, _raw, _legacy, _tx = null, _st;
function txAll() {
  const raw = readJson('mono_raw.json', null);
  const legacy = readJson('legacy.json', null);
  const st = readJson('state.json', null);
  if (!_base || raw !== _raw || legacy !== _legacy) {
    const fn = loadMono();
    _raw = raw; _legacy = legacy; _tx = null;
    try { _base = (fn && raw && fn(raw, legacy)) || []; } catch (e) { _base = []; }
  }
  if (_tx && st === _st) return _tx;
  _st = st;
  /* Ручні категорії з апки мають головувати над банківськими: людина
     вже виправила те, що банк вгадав неправильно. */
  const over = (st && st.txCats) || {};
  _tx = _base.map(t => {
    const o = over[t.id];
    if (!Array.isArray(o) || !o[0]) return { ...t };
    return o[1] ? { ...t, category: o[0], sub: o[1] } : { ...t, category: o[0] };
  });
  return _tx;
}
const state = () => readJson('state.json', {}) || {};
const invCache = () => {
  const c = readJson('inv_cache.json', null);
  return (c && c.data) ? c.data : null;
};
const quotes = () => {
  const q = readJson('quotes.json', null);
  return (q && q.quotes) ? q : { quotes: {}, fetched: 0 };
};

/* Курс долара: живого курсу банку у файлах немає, тож беремо
   найсвіжіший курс НБУ. Для «скільки це в гривні» цього достатньо;
   для податкових розрахунків апка все одно бере курс на дату. */
function ccyRate(ccy) {
  if (!ccy || ccy === 'UAH') return { rate: 1, date: '' };
  const nb = readJson('nbu_rates.json', {}) || {};
  const pre = ccy.toUpperCase() + ':';
  let best = null, bestD = '';
  for (const k of Object.keys(nb)) {
    if (!k.startsWith(pre)) continue;
    const d = k.slice(pre.length);
    if (d > bestD) { bestD = d; best = nb[k]; }
  }
  return { rate: best, date: bestD };
}
const usdRate = () => ccyRate('USD');
/* Усе зводимо до долара: портфель мультивалютний (акції в USD, ETF в
   євро, крипта в USDT), і без спільної одиниці частки й концентрація
   були б неправдою. Міст — курси НБУ: інших у файлах немає. */
function toUsd(value, ccy) {
  if (value == null) return null;
  const c = (ccy || 'USD').toUpperCase();
  if (c === 'USD') return value;
  const u = usdRate().rate;
  const r = ccyRate(c).rate;
  /* Курсу немає (апка ще не тягнула НБУ по цій валюті) — null, а не один до
     одного: для гривні чи єни це помилка в десятки разів. Хто складає суми,
     мусить таку позицію виключити з підсумку й назвати в попередженні. */
  if (!u || !r) return null;
  return value * r / u;          // валюта → грн → долар
}

/* ── дрібні помічники ─────────────────────────────────────────────── */
const n2 = n => (Math.round(n * 100) / 100).toLocaleString('uk-UA', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const n0 = n => Math.round(n).toLocaleString('uk-UA');
const pct = n => (n >= 0 ? '+' : '−') + Math.abs(n).toFixed(1) + '%';
/* За місцевим часом, як в апці: UTC після півночі за Києвом ще кілька годин
   показував би вчора — і свіжий знімок апки виходив «застарілим». */
const today = () => {
  const d = new Date(), p = n => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
};
const signed = n => `${n >= 0 ? '+' : '−'}${n0(Math.abs(n))}`;
/* Підсумки операцій рахуємо окремо за валютами: долари з євро не складаємо —
   сума «150 $», де третина — євро, неправда. */
const curSign = c => (c || 'USD') === 'USD' ? '$' : c;
const addBy = (m, ccy, v) => { const c = curSign(ccy); m[c] = (m[c] || 0) + v; return m; };
const byCcy = (m, num = n0) => Object.entries(m).map(([c, v]) => `${num(v)} ${c}`).join(' · ');
const dnum = s => { const [y, m, d] = String(s).split('-').map(Number); return Date.UTC(y, m - 1, d) / 864e5; };
const dstr = n => new Date(n * 864e5).toISOString().slice(0, 10);
const ago = ts => {
  if (!ts) return 'невідомо';
  const m = Math.round((Date.now() / 1000 - ts) / 60);
  if (m < 60) return m + ' хв тому';
  if (m < 1440) return Math.round(m / 60) + ' год тому';
  return Math.round(m / 1440) + ' дн. тому';
};

/* ── знімок апки ─────────────────────────────────────────────────────
   Що вважати витратою, вирішує апка: правила, ручні категорії, повернення,
   виключення, режим переказів, мітки, підписки. Власна копія цієї логіки
   тут відставала (витрати місяця були удвічі більші, ніж у зведенні), тож
   сервер читає готовий знімок, який пише десктопна апка, і нічого не
   перераховує. Без знімка — запасний розрахунок із попередженням. */
const snap = () => {
  const s = readJson('advice_cache.json', null);
  return s && s.v === 1 ? s : null;
};
function snapWarn(s) {
  if (!s) return '⚠ Знімка апки немає — цифри пораховано без правил і налаштувань апки. '
    + 'Відкрийте десктопну апку «Гроші»: за кілька секунд вона запише знімок.\n\n';
  const raw = readJson('mono_raw.json', null);
  const built = Date.parse(s.built) / 1000;
  /* Підписки рахують «активна» й «наступне списання» від дня запису, тож
     знімок старіє й без нової виписки. */
  if (s.today !== today() || (raw && raw.synced && built < raw.synced))
    return `⚠ Знімок апки застарів (побудовано ${ago(built)}) — відкрийте апку, щоб оновити цифри.\n\n`;
  return '';
}
const TAGN = { debt: 'борг', rent: 'квартира', family: 'рідним', gift: 'подарунок' };
/* Операції з рішеннями апки поверх сирих полів. Ручні й приватбанківські
   операції є лише в знімку (з полем raw): виписка Monobank про них не знає. */
function txView() {
  const s = snap(), base = txAll();
  const plain = t => ({ ...t, category: t.category || t.cat });
  if (!s || !s.tx) return base.map(plain);
  const seen = new Set(), out = [];
  for (const t of base) {
    seen.add(t.id);
    const r = s.tx[t.id];
    out.push(r ? { ...t, category: r.c, sub: r.s, kind: r.k, tag: r.tag, note: r.note } : plain(t));
  }
  for (const [id, r] of Object.entries(s.tx))
    if (!seen.has(id) && r.raw) out.push({ id, ...r.raw, category: r.c, sub: r.s, kind: r.k, tag: r.tag, note: r.note });
  return out.sort((a, b) => (a.date < b.date ? -1 : a.date > b.date ? 1 : 0));
}

/* ── позиції з цінами ─────────────────────────────────────────────── */
const localDay = ts => {
  const d = new Date(ts * 1000), p = n => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
};
/* Те саме правило, що livePos у шаблоні апки: інакше MCP і «Огляд» назвуть
   різні суми. Жива ціна — лише у валюті звіту й новіша за день його цін. */
function liveQuote(p, q, file, report) {
  if (p.src !== 'ibkr' || p.kind === 'cash' || !q || !q.price || (q.ccy && p.ccy && q.ccy !== p.ccy)) return false;
  const at = q.at || ((file.misses || []).includes(p.symbol) ? 0 : file.fetched || 0);
  // asOf — день цін у звіті; день завантаження відстає, тож він лише запасний.
  return p.asOf ? localDay(at) > p.asOf : !(report && localDay(at) < localDay(report));
}
function positions() {
  const inv = invCache();
  if (!inv || !Array.isArray(inv.pos)) return { pos: [], ivt: [], navh: [], fetched: {} };
  const file = quotes(), report = (inv.fetched || {}).ibkr;
  const pos = inv.pos.map(p => {
    const q = file.quotes[p.symbol] || null;
    const live = liveQuote(p, q, file, report);
    const price = live ? q.price : p.price;
    const value = live && p.qty != null ? p.qty * price
      : p.value != null ? p.value : p.qty != null && price != null ? p.qty * price : null;
    const cost = p.avgCost != null && p.qty != null ? p.avgCost * p.qty : null;
    return {
      ...p, price, value, cost,
      pnl: value != null && cost != null ? value - cost : null,
      pnlPct: value != null && cost && cost > 0 ? (value / cost - 1) * 100 : null,
      dayPct: live && q.prev ? (q.price / q.prev - 1) * 100 : null,
      sector: q && q.sector || null, pe: q && q.pe != null ? q.pe : null,
      cap: q && q.cap || null, divRate: q && q.divRate || null,
      divYield: q && q.divYield || null, payDate: q && q.payDate || null,
      name: q && q.name || p.name || null,
      w52Low: q && q.w52Low || null, w52High: q && q.w52High || null,
    };
  });
  return { pos, ivt: inv.ivt || [], navh: inv.navh || [], fetched: inv.fetched || {} };
}
const isCash = p => p.kind === 'cash';
const inUah = (p, r) => {
  if (p.value == null) return null;
  const k = p.ccy === 'UAH' ? 1 : (p.ccy === 'USD' || !p.ccy ? r : null);
  return k ? p.value * k : null;
};

/* ═══════════════════ ІНСТРУМЕНТИ ═══════════════════ */
const T = {};

T.groshi_status = {
  desc: 'Що бачить сервер: тека з даними, свіжість кожного джерела, обсяги. Кликати першим, якщо щось виглядає порожнім або застарілим.',
  schema: { type: 'object', properties: {} },
  run() {
    const inv = invCache(), q = quotes(), tx = txAll(), st = state();
    const nw = readJson('networth.json', []) || [];
    const raw = readJson('mono_raw.json', null);
    /* У режимі «Порадник» відповідь іде в хмару: шлях теки містить імʼя користувача Windows, а
       імена файлів — зайва поверхня витоку. */
    const L = process.env.GROSHI_PSEUDO === '1'
      ? ['Тека даних: прихована']
      : [`Тека даних: ${DIR}`,
         `Файли: ${fs.existsSync(DIR) ? fs.readdirSync(DIR).filter(f => f.endsWith('.json')).join(', ') : 'теки немає'}`];
    L.push('');
    L.push(`Операції: ${tx.length}${tx.length ? ` (${tx[0].date} … ${tx[tx.length - 1].date})` : ''}`
      + (loadMono() ? '' : '  ⚠ mononorm.js не знайдено поруч із сервером — операції недоступні'));
    L.push(`Банк синхронізовано: ${raw && raw.synced ? ago(raw.synced) : 'невідомо'}`);
    L.push(`Рахунки: ${raw && raw.accounts ? raw.accounts.length : 0}`);
    L.push(`Інвестиції: ${inv ? `${(inv.pos || []).length} позицій, ${(inv.ivt || []).length} операцій, ${(inv.navh || []).length} точок NAV` : '⚠ inv_cache.json немає — відкрийте апку раз після синхронізації'}`);
    if (inv && inv.fetched) L.push(`  IBKR: ${ago(inv.fetched.ibkr)} · Binance: ${inv.fetched.binance ? ago(inv.fetched.binance) : 'не підключено'}`);
    L.push(`Котирування: ${Object.keys(q.quotes).length} тікерів, оновлені ${ago(q.fetched)}`);
    L.push(`Знімки капіталу: ${nw.length}${nw.length ? ` (з ${nw[0].date})` : ''}`);
    const subsOff = new Set(st.subsOff || []);
    L.push(`Підписки: ${(st.subsMan || []).filter(m => !subsOff.has(m.key)).length} вручну + ${Object.keys(st.subsOn || {}).filter(k => !subsOff.has(k)).length} підтверджених`);
    const s = snap();
    L.push(`Знімок апки: ${s ? `побудовано ${ago(Date.parse(s.built) / 1000)}, операції до ${s.dmax}` + (snapWarn(s) ? ' ⚠ застарів' : '')
      : 'немає — відкрийте десктопну апку, щоб цифри збігались із нею'}`);
    L.push(`Рахунки клієнтам у журналі: ${(st.invcLog || []).length}`);
    const r = usdRate();
    L.push(`Курс USD для перерахунку: ${r.rate ? r.rate.toFixed(2) + ' (НБУ на ' + r.date + ')' : 'немає — суми будуть у валюті інструмента'}`);
    return L.join('\n');
  }
};

T.portfolio = {
  desc: 'Повний зріз портфеля: кожна позиція з кількістю, середньою ціною входу, поточною ціною, прибутком, часткою, сектором і дивідендами; підсумки, готівка, концентрація, розподіл за секторами й валютами. Головний інструмент для аналізу.',
  schema: {
    type: 'object',
    properties: {
      include_thesis: { type: 'boolean', description: 'Додати мої записані тези по позиціях (нащо тримаю, коли вийду). Типово так.' }
    }
  },
  run(a) {
    const { pos, fetched } = positions();
    if (!pos.length) return 'Інвестиційних даних немає. Відкрийте апку після синхронізації з брокером — вона перезапише inv_cache.json.';
    const r = usdRate().rate;
    const st = state(), th = st.invThesis || {};
    const secs = pos.filter(p => !isCash(p) && p.kind !== 'crypto');
    const cry = pos.filter(p => p.kind === 'crypto');
    const cash = pos.filter(isCash);
    const totV = p => toUsd(p.value || 0, p.ccy);   // усе в USD-еквіваленті за курсами НБУ; null — курсу немає
    const priced = list => list.filter(p => totV(p) != null);
    const sum = list => priced(list).reduce((s, p) => s + totV(p), 0);
    const bySize = (x, y) => (totV(y) ?? -1) - (totV(x) ?? -1);   // без курсу — в кінець
    const held = [...secs, ...cry];
    const total = sum(held);
    const cashTot = sum(cash);

    const L = [];
    L.push(`ПОРТФЕЛЬ (дані брокера ${ago(fetched.ibkr)}${fetched.binance ? `, Binance ${ago(fetched.binance)}` : ''}, ціни ${ago(quotes().fetched)})`);
    const unknown = pos.filter(p => totV(p) == null);
    if (unknown.length) L.push(`⚠ Немає курсу НБУ для ${[...new Set(unknown.map(p => p.ccy))].join(', ')} — `
      + `${unknown.map(p => p.symbol).join(', ')} не враховано в доларових підсумках і частках.`);
    L.push((held.length && !priced(held).length ? 'Разом активів: не пораховано (немає курсу)'
      : `Разом активів: ${n0(total)} $${r ? ` ≈ ${n0(total * r)} ₴` : ''}`)
      + (cashTot ? ` · вільні кошти на брокері: ${n0(cashTot)} $` : ''));
    /* Вкладене зводимо тим самим курсом, що й поточну вартість, а позицію без
       курсу чи без ціни входу прибираємо з обох боків — інакше відсоток
       порівнює різні речі. */
    const costed = secs.filter(p => p.cost != null);
    const cost = priced(costed).reduce((s, p) => s + toUsd(p.cost, p.ccy), 0);
    const val = sum(costed);
    if (cost > 0) L.push(`Папери: вкладено ${n0(cost)} $ → зараз ${n0(val)} $ (${pct((val / cost - 1) * 100)}, ${val - cost >= 0 ? '+' : '−'}${n0(Math.abs(val - cost))} $)`);
    const noCost = secs.filter(p => p.cost == null);
    if (cost > 0 && noCost.length) L.push(`  без ціни входу, тож не враховано в цьому рядку: ${noCost.map(p => p.symbol).join(', ')}`);
    L.push('');

    const row = p => {
      const parts = [`${p.symbol}${p.name ? ` (${p.name})` : ''}`];
      const bits = [];
      if (p.qty != null) bits.push(`${p.qty} шт.`);
      if (p.avgCost != null) bits.push(`вхід ${n2(p.avgCost)}`);
      if (p.price != null) bits.push(`зараз ${n2(p.price)}`);
      if (p.value != null) bits.push(`${n0(p.value)} ${p.ccy || '$'}`);
      if (total > 0 && totV(p) != null) bits.push(`${(totV(p) / total * 100).toFixed(1)}% портфеля`);
      if (p.pnlPct != null) bits.push(`P&L ${pct(p.pnlPct)} (${p.pnl >= 0 ? '+' : '−'}${n0(Math.abs(p.pnl))})`);
      if (p.dayPct != null) bits.push(`за день ${pct(p.dayPct)}`);
      if (p.sector) bits.push(p.sector);
      if (p.divYield) {
        const yoc = p.divRate && p.avgCost ? ` / на вкладене ${(p.divRate / p.avgCost * 100).toFixed(1)}%` : '';
        bits.push(`дивіденди ${(p.divYield * 100).toFixed(1)}%${yoc}`);
      }
      if (p.pe != null) bits.push(`P/E ${p.pe.toFixed(1)}`);
      if (p.w52Low && p.w52High && p.price)
        bits.push(`52т ${n2(p.w52Low)}–${n2(p.w52High)} (${((p.price - p.w52Low) / (p.w52High - p.w52Low) * 100).toFixed(0)}% діапазону)`);
      parts.push('  ' + bits.join(' · '));
      if (a && a.include_thesis !== false && th[p.symbol]) parts.push(`  теза: ${th[p.symbol]}`);
      return parts.join('\n');
    };

    if (secs.length) {
      L.push('ПАПЕРИ:');
      L.push(secs.slice().sort(bySize).map(row).join('\n'));
      L.push('');
    }
    if (cry.length) {
      L.push('КРИПТА:');
      L.push(cry.slice().sort(bySize).map(row).join('\n'));
      L.push('');
    }
    if (cash.length) {
      L.push('ГОТІВКА НА РАХУНКУ БРОКЕРА: '
        + cash.map(p => `${n0(p.value)} ${p.ccy}`).join(', '));
      L.push('');
    }

    /* Концентрація — те, заради чого зазвичай і дивляться на портфель. */
    const sorted = priced(held).sort(bySize);
    if (sorted.length && total > 0) {
      const top = k => sorted.slice(0, k).reduce((s, p) => s + totV(p), 0) / total * 100;
      L.push(`КОНЦЕНТРАЦІЯ: найбільша позиція ${sorted[0].symbol} ${(totV(sorted[0]) / total * 100).toFixed(1)}%`
        + ` · топ-3 ${top(3).toFixed(0)}% · топ-5 ${top(5).toFixed(0)}% · всього позицій ${sorted.length}`);
    }
    const by = (key, label) => {
      const m = {};
      for (const p of priced(held)) {
        const k = p[key] || 'невідомо';
        m[k] = (m[k] || 0) + totV(p);
      }
      const rows = Object.entries(m).sort((x, y) => y[1] - x[1])
        .map(([k, v]) => `${k} ${(v / total * 100).toFixed(0)}%`);
      if (rows.length > 1) L.push(`${label}: ${rows.join(' · ')}`);
    };
    if (total > 0) { by('sector', 'СЕКТОРИ'); by('ccy', 'ВАЛЮТИ'); by('country', 'КРАЇНИ'); }

    /* Цілі ребалансу й watchlist — те, з чим порівнювати фактичні
       частки, коли просять пораду «що докупити». */
    const tgt = st.invTargets || {};
    const tk = Object.keys(tgt).filter(k => tgt[k]);
    if (tk.length && total > 0) {
      L.push('\nЦІЛЬОВІ ЧАСТКИ (задані в апці) проти фактичних:');
      for (const k of tk) {
        const p = pos.find(x => x.symbol === k);
        if (p && totV(p) == null) { L.push(`  ${k}: ціль ${tgt[k]}% · частку не пораховано (немає курсу)`); continue; }
        const now = p ? totV(p) / total * 100 : 0;
        const diff = now - tgt[k];
        L.push(`  ${k}: ціль ${tgt[k]}% · зараз ${now.toFixed(1)}% · `
          + (Math.abs(diff) < 1 ? 'у нормі' : diff > 0 ? `перевага ${diff.toFixed(1)} п.п.` : `бракує ${Math.abs(diff).toFixed(1)} п.п.`));
      }
    }
    const watch = st.invWatch || [];
    if (watch.length) {
      L.push('\nWATCHLIST (стежу, але не куплено):');
      for (const w of watch) {
        const q = quotes().quotes[w.sym];
        L.push(`  ${w.sym}${q && q.price ? ` — ${n2(q.price)}` : ''}${w.target ? ` · чекаю ціну ${w.target}` : ''}`);
      }
    }

    const noPrice = pos.filter(p => !isCash(p) && p.price == null);
    if (noPrice.length) L.push(`\n⚠ Без свіжої ціни: ${noPrice.map(p => p.symbol).join(', ')} — оновіть ціни в апці.`);
    return L.join('\n');
  }
};

T.market = {
  desc: 'Ринкові дані з кешу апки (без мережі): курси USD/EUR до гривні (НБУ й банк) і зміна за день по паперах мого портфеля. Перший рядок — дата, станом на яку дані; перш ніж радити «куди вкладати», звірте її з сьогоднішньою.',
  schema: { type: 'object', properties: {} },
  run() {
    const isoOf = ts => new Date(ts * 1000).toISOString().slice(0, 10);
    const dates = [];                    // дати джерел, з яких реально щось показано
    const L = [];

    /* Курси: НБУ — найсвіжіша дата в ключах «USD:2025-01-06»; fx.json —
       банк (середина купівлі/продажу), `at` у секундах. */
    const fx = readJson('fx.json', null);
    const bank = fx && fx.rates && typeof fx.rates === 'object' ? fx.rates : null;
    const rl = [];
    for (const c of ['USD', 'EUR']) {
      const nb = ccyRate(c);
      const parts = [];
      if (nb.rate) { parts.push(`НБУ ${n2(nb.rate)} ₴ (${nb.date})`); dates.push(nb.date); }
      /* Дата — у кожному джерелі своя: один свіжий блок не має маскувати застарілий. */
      if (bank && bank[c] && fx.at) { parts.push(`банк ${n2(bank[c])} ₴ (${isoOf(fx.at)})`); dates.push(isoOf(fx.at)); }
      if (parts.length) rl.push(`${c}: ${parts.join(', ')}`);
    }
    if (rl.length) L.push('Курси до гривні:', ...rl);

    /* Зміна за день — лише по паперах портфеля: решта кешу квот (список
       спостереження тощо) раднику не потрібна й роздула б відповідь. */
    const q = quotes();
    const rows = positions().pos
      .filter(p => !isCash(p) && q.quotes[p.symbol] && q.quotes[p.symbol].price != null)
      .map(p => {
        const x = q.quotes[p.symbol];
        const d = x.prev ? (x.price / x.prev - 1) * 100 : null;
        return `${p.symbol}: ${n2(x.price)}${d != null ? ` (${pct(d)} за день)` : ''}`;
      });
    if (rows.length) {
      if (q.fetched) dates.push(isoOf(q.fetched));
      L.push(`Ціни паперів портфеля станом на ${q.fetched ? isoOf(q.fetched) : 'невідомо'} (${ago(q.fetched)}):`, ...rows);
    }

    if (!L.length) return 'Ринкових даних у кеші немає — відкрийте вкладку Інвестиції';
    const fresh = dates.filter(Boolean).sort()[0];   // найстарша з показаних — чесна межа свіжості
    return [fresh ? `Станом на ${fresh}` : 'Станом на невідомо', ...L].join('\n');
  }
};

T.portfolio_performance = {
  desc: 'Дохідність портфеля: TWR і річними за період, XIRR за весь час, максимальна просадка, внески й зняття, крива вартості. Для питань «як я насправді йду» і «чи обганяю ринок».',
  schema: {
    type: 'object',
    properties: {
      period: { type: 'string', description: 'ytd | 1m | 3m | 6m | 1y | 2y | all (типово all)' }
    }
  },
  run(a) {
    const { navh, ivt } = positions();
    if (!navh.length) return 'Історії вартості немає (navh порожній). Потрібен Flex-звіт IBKR із розділом Change in NAV.';
    const per = (a && a.period) || 'all';
    const last = navh[navh.length - 1].date;
    const from = per === 'all' ? navh[0].date
      : per === 'ytd' ? last.slice(0, 4) + '-01-01'
        : dstr(dnum(last) - ({ '1m': 30, '3m': 91, '6m': 182, '1y': 365, '2y': 730 }[per] || 365));
    const win = navh.filter(n => n.date >= from);
    if (win.length < 2) return `За період ${per} лише ${win.length} точок — замало.`;

    /* Усі суми зводимо до валюти NAV за курсами банку: внесок у євро, доданий
       до доларів як є, спотворював і внески, і відсотки. Своя валюта курсу не
       потребує. Чужа без курсу — не 1:1 і не нуль: показники, яким вона
       потрібна, не друкуємо взагалі. */
    const fx = readJson('fx.json', null);
    const rates = (fx && fx.rates) || {};
    const base = navh[navh.length - 1].ccy || 'USD';
    const uah = c => (c === 'UAH' ? 1 : rates[c] || 0);
    const k = c => (c || 'USD') === base ? 1
      : uah(c || 'USD') && uah(base) ? uah(c || 'USD') / uah(base) : null;
    const lacking = list => [...new Set(list.filter(x => k(x.ccy) == null)
      .map(x => uah(x.ccy || 'USD') ? base : x.ccy || 'USD'))];
    const noRate = (ccys, what) => `⚠ Немає курсу ${ccys.join(', ')} у fx.json — ${what} не пораховано. Відкрийте апку, щоб вона оновила курси.`;
    const badNav = lacking(navh);
    if (badNav.length) return noRate(badNav, 'дохідність');
    const sign = base === 'USD' ? '$' : base;
    const val = n => n.value * k(n.ccy);

    /* Потоки — строго після першої дати вікна: внесок того дня вже сидить у
       початковій вартості, і врахований удруге зʼїдав дохідність. */
    const end = win[win.length - 1].date;
    const moves = ivt.filter(t => t.type === 'deposit' || t.type === 'withdraw');
    const inWin = moves.filter(t => t.date > win[0].date && t.date <= end);
    const flow = t => (t.type === 'deposit' ? 1 : -1) * t.amount * k(t.ccy);
    const V0 = val(win[0]), V1 = val(win[win.length - 1]);
    const days = Math.max(1, dnum(end) - dnum(win[0].date));
    const badWin = lacking(inWin);
    let netF = null, twr = null, ann = null;
    if (!badWin.length) {
      const flows = inWin.map(t => ({ date: t.date, v: flow(t) }));
      netF = flows.reduce((s, f) => s + f.v, 0);
      /* Модифікований Дітц — той самий метод, що в апці: внески зважуються
         за часом, який вони реально пробули в портфелі. */
      const wsum = flows.reduce((s, f) => s + f.v * (dnum(end) - dnum(f.date)) / days, 0);
      const denom = V0 + wsum;
      twr = denom > 0 ? (V1 - V0 - netF) / denom : null;
      ann = twr != null && twr > -1 && days >= 28 ? Math.pow(1 + twr, 365 / days) - 1 : null;
    }

    let peak = V0, mdd = 0;
    for (const n of win) { const v = val(n); if (v > peak) peak = v; if (peak > 0) mdd = Math.min(mdd, v / peak - 1); }

    /* XIRR за весь час — грошовозважена: враховує, КОЛИ заведено гроші. Перший
       потік — те, що вже лежало на рахунку на початку історії. */
    let xirr = null;
    const f0 = navh[0].date;
    const after = moves.filter(t => t.date > f0);
    const badAll = lacking(after);
    if (!badAll.length) {
      const cf = [{ d: dnum(f0), v: -val(navh[0]) },
        ...after.map(t => ({ d: dnum(t.date), v: -flow(t) })),
        { d: dnum(last), v: val(navh[navh.length - 1]) }];
      const npv = rr => cf.reduce((s, c) => s + c.v / Math.pow(1 + rr, (c.d - dnum(f0)) / 365), 0);
      let lo = -0.95, hi = 9;
      if (npv(lo) * npv(hi) < 0) {
        for (let i = 0; i < 80; i++) { const mid = (lo + hi) / 2; (npv(lo) * npv(mid) <= 0 ? hi = mid : lo = mid); }
        xirr = (lo + hi) / 2;
      }
    }

    const L = [`ДОХІДНІСТЬ (${per}, ${win[0].date} … ${end}, ${days} дн.)`];
    const bad = [...new Set([...badWin, ...badAll])];
    if (bad.length) L.push(noRate(bad, badWin.length ? 'внески, TWR і XIRR' : 'XIRR'));
    L.push(`Вартість: ${n0(V0)} → ${n0(V1)} ${sign}`);
    if (netF != null) {
      L.push(`Внески за період: ${signed(netF)} ${sign}${netF < 0 ? ' (зняття)' : ''}`);
      L.push(`Чистий результат (без внесків): ${signed(V1 - V0 - netF)} ${sign}`);
    }
    if (twr != null) L.push(`TWR за період: ${pct(twr * 100)}${ann != null ? ` · річними ${pct(ann * 100)}` : ''}`);
    if (xirr != null) L.push(`XIRR за весь час: ${pct(xirr * 100)} річних (грошовозважена — враховує, коли саме заводились гроші)`);
    L.push(`Максимальна просадка в цьому вікні: ${(mdd * 100).toFixed(1)}%`);

    /* Крива — рідко, але рівно: місяцями, щоб було видно форму. */
    const step = Math.max(1, Math.floor(win.length / 14));
    L.push('\nКрива вартості:');
    for (let i = 0; i < win.length; i += step) L.push(`  ${win[i].date}  ${n0(val(win[i]))} ${sign}`);
    if ((win.length - 1) % step) L.push(`  ${end}  ${n0(V1)} ${sign}`);
    return L.join('\n');
  }
};

T.portfolio_trades = {
  desc: 'Угоди: купівлі й продажі з фільтрами, реалізований прибуток по роках і частка прибуткових продажів. Для питань «як я торгую» і «що дала активність понад просто тримати».',
  schema: {
    type: 'object',
    properties: {
      symbol: { type: 'string', description: 'Тільки по цьому тікеру' },
      since: { type: 'string', description: 'Від дати РРРР-ММ-ДД' },
      limit: { type: 'number', description: 'Скільки останніх угод показати (типово 40)' }
    }
  },
  run(a) {
    const { ivt } = positions();
    a = a || {};
    let rows = ivt.filter(t => t.type === 'buy' || t.type === 'sell');
    if (a.symbol) rows = rows.filter(t => (t.symbol || '').toUpperCase() === a.symbol.toUpperCase());
    if (a.since) rows = rows.filter(t => t.date >= a.since);
    if (!rows.length) return 'Угод за цими умовами немає.';
    const lim = a.limit || 40;
    const L = [`УГОДИ: ${rows.length}${a.symbol ? ` по ${a.symbol}` : ''}${a.since ? ` з ${a.since}` : ''}`];

    const byYear = {};
    for (const t of rows.filter(t => t.type === 'sell')) {
      const y = t.date.slice(0, 4);
      const b = byYear[y] = byYear[y] || { n: 0, win: 0, pnl: {} };
      b.n++; if (t.pnl > 0) b.win++; addBy(b.pnl, t.ccy, t.pnl || 0);
    }
    const years = Object.keys(byYear).sort();
    if (years.length) {
      L.push('\nРеалізований результат (закриті угоди):');
      for (const y of years) {
        const b = byYear[y];
        L.push(`  ${y}: ${byCcy(b.pnl, signed)} · продажів ${b.n} · прибуткових ${Math.round(b.win / b.n * 100)}%`);
      }
    }
    L.push(`\nОстанні ${Math.min(lim, rows.length)}:`);
    for (const t of rows.slice(-lim).reverse()) {
      L.push(`  ${t.date}  ${t.type === 'buy' ? 'купив ' : 'продав'} ${t.symbol}  ${t.qty} × ${n2(t.price)} = ${n0(t.amount)} ${t.ccy || '$'}`
        + (t.type === 'sell' && t.pnl ? `  P&L ${t.pnl >= 0 ? '+' : '−'}${n0(Math.abs(t.pnl))}` : '')
        + (t.note ? `  (${t.note})` : ''));
    }
    return L.join('\n');
  }
};

T.portfolio_dividends = {
  desc: 'Дивіденди: отримані по роках і тікерах, а також прогноз на наступні 12 місяців за поточними ставками. Для питань про пасивний дохід і дивідендну частину стратегії.',
  schema: { type: 'object', properties: {} },
  run() {
    const { pos, ivt } = positions();
    const divs = ivt.filter(t => t.type === 'div');
    const L = [];
    const size = m => Object.values(m).reduce((s, v) => s + v, 0);      // лише для порядку рядків
    if (divs.length) {
      const byY = {}, byS = {};
      for (const d of divs) {
        const y = d.date.slice(0, 4);
        addBy(byY[y] = byY[y] || {}, d.ccy, d.amount);
        addBy(byS[d.symbol] = byS[d.symbol] || {}, d.ccy, d.amount);
      }
      L.push('ОТРИМАНІ ДИВІДЕНДИ (до податків):');
      for (const y of Object.keys(byY).sort()) L.push(`  ${y}: ${byCcy(byY[y])}`);
      L.push('\nПо тікерах за весь час:');
      for (const [s, v] of Object.entries(byS).sort((a, b) => size(b[1]) - size(a[1])))
        L.push(`  ${s}: ${byCcy(v)}`);
      const tax = ivt.filter(t => t.type === 'tax').reduce((m, t) => addBy(m, t.ccy, t.amount), {});
      if (Object.values(tax).some(v => v)) L.push(`\nУтримано податку у джерела за весь час: ${byCcy(tax)}`);
    } else L.push('Отриманих дивідендів у звіті немає.');

    const fwd = pos.filter(p => p.divRate && p.qty).map(p => ({
      s: p.symbol, ccy: p.ccy, y: p.qty * p.divRate, yield: p.divYield, pay: p.payDate,
      yoc: p.avgCost ? p.divRate / p.avgCost * 100 : null
    })).sort((a, b) => b.y - a.y);
    if (fwd.length) {
      const tot = fwd.reduce((m, x) => addBy(m, x.ccy, x.y), {});
      L.push(`\nПРОГНОЗ НА 12 МІСЯЦІВ за поточними ставками: ${Object.entries(tot)
        .map(([c, v]) => `${n0(v)} ${c} (${n0(v / 12)} ${c}/міс)`).join(' · ')}`);
      for (const f of fwd) L.push(`  ${f.s}: ${n0(f.y)} ${curSign(f.ccy)}/рік`
        + (f.yield ? ` · дохідність ${(f.yield * 100).toFixed(1)}%` : '')
        + (f.yoc ? ` · на вкладене ${f.yoc.toFixed(1)}%` : '')
        + (f.pay ? ` · найближча виплата ${f.pay}` : ''));
      L.push('Прогноз лінійний: ставка × кількість. Скорочення чи підвищення дивідендів він не передбачає.');
    }
    return L.join('\n');
  }
};

T.position = {
  desc: 'Одна позиція детально: кількість, середня ціна, поточна, прибуток, фундаментал, дивіденди, усі мої угоди по ній і моя записана теза. Для розбору конкретного паперу.',
  schema: {
    type: 'object',
    properties: { symbol: { type: 'string', description: 'Тікер, напр. MSFT або BTC' } },
    required: ['symbol']
  },
  run(a) {
    const sym = String((a && a.symbol) || '').toUpperCase();
    const { pos, ivt } = positions();
    const p = pos.find(x => (x.symbol || '').toUpperCase() === sym);
    const ops = ivt.filter(t => (t.symbol || '').toUpperCase() === sym);
    if (!p && !ops.length) return `Позиції чи операцій по ${sym} немає.`;
    const L = [`${sym}${p && p.name ? ` — ${p.name}` : ''}`];
    if (p) {
      if (p.qty != null) L.push(`Кількість: ${p.qty}`);
      if (p.avgCost != null) L.push(`Середня ціна входу: ${n2(p.avgCost)} ${p.ccy || '$'}`);
      if (p.price != null) L.push(`Поточна ціна: ${n2(p.price)}${p.dayPct != null ? ` (за день ${pct(p.dayPct)})` : ''}`);
      if (p.value != null) L.push(`Вартість позиції: ${n0(p.value)} ${p.ccy || '$'}`);
      if (p.pnl != null) L.push(`Нереалізований P&L: ${p.pnl >= 0 ? '+' : '−'}${n0(Math.abs(p.pnl))} (${pct(p.pnlPct)})`);
      const f = [];
      if (p.sector) f.push(p.sector);
      if (p.country) f.push(p.country);
      if (p.pe != null) f.push(`P/E ${p.pe.toFixed(1)}`);
      if (p.cap) f.push(`капіталізація ${(p.cap / 1e9).toFixed(1)} млрд`);
      if (p.w52Low && p.w52High) f.push(`52 тижні ${n2(p.w52Low)}–${n2(p.w52High)}`);
      if (f.length) L.push('Фундаментал: ' + f.join(' · '));
      if (p.divRate) L.push(`Дивіденди: ${n2(p.divRate)}/рік`
        + (p.divYield ? ` · ${(p.divYield * 100).toFixed(1)}% до ціни` : '')
        + (p.avgCost ? ` · ${(p.divRate / p.avgCost * 100).toFixed(1)}% на вкладене` : '')
        + (p.payDate ? ` · виплата ${p.payDate}` : ''));
      const th = (state().invThesis || {})[p.symbol];
      if (th) L.push(`Моя теза: ${th}`);
    } else L.push('(позиції зараз немає — папір закритий)');
    if (ops.length) {
      L.push(`\nМої операції (${ops.length}):`);
      for (const t of ops.slice(-30)) L.push(`  ${t.date}  ${t.type}  ${t.qty != null ? t.qty + ' × ' : ''}${t.price != null ? n2(t.price) : ''} = ${n0(t.amount)} ${t.ccy || '$'}`
        + (t.pnl ? ` · P&L ${t.pnl >= 0 ? '+' : '−'}${n0(Math.abs(t.pnl))}` : ''));
    }
    return L.join('\n');
  }
};

T.money_flow = {
  desc: 'Гроші поза брокером: доходи й витрати по місяцях, скільки в середньому лишається, баланси рахунків, капітал і його динаміка. Потрібно, щоб радити суму регулярного внеску без ризику залишитись без подушки.',
  schema: {
    type: 'object',
    properties: { months: { type: 'number', description: 'Скільки останніх місяців показати (типово 6)' } }
  },
  run(a) {
    const tx = txAll();
    const months = (a && a.months) || 6;
    const L = [];
    const raw = readJson('mono_raw.json', null);
    const CCY = { 980: 'UAH', 840: 'USD', 978: 'EUR', 985: 'PLN', 826: 'GBP' };
    if (raw && raw.accounts) {
      L.push('БАЛАНСИ РАХУНКІВ:');
      for (const acc of raw.accounts)
        L.push(`  ${acc.title || acc.type || acc.id}: ${n2(acc.balance)} ${CCY[acc.currency] || acc.currency}`);
      L.push('');
    }
    const nw = readJson('networth.json', []) || [];
    if (nw.length) {
      const l = nw[nw.length - 1], f = nw[0];
      L.push(`КАПІТАЛ (знімок ${l.date}): ${n0(l.total)} ₴`
        + ` — рахунки ${n0(l.bank)}, інвестиції ${n0(l.inv)}, інше ${n0(l.other)}`);
      if (nw.length > 1) L.push(`  від ${f.date}: ${l.total - f.total >= 0 ? '+' : '−'}${n0(Math.abs(l.total - f.total))} ₴ за ${dnum(l.date) - dnum(f.date)} дн.`);
      L.push('');
    }
    const s = snap();
    const net = (i, e) => `+${n0(i)} / −${n0(e)} → ${i - e >= 0 ? '+' : '−'}${n0(Math.abs(i - e))}`;
    if (s && s.months && s.months.length) {
      /* Знімок: ті самі витрати й доходи, що на «Огляді» апки. Рух між
         своїми рахунками й інвестиції — окремо, бо в підсумки не входять. */
      /* `months` — повних місяців, як у зведенні; неповний поточний іде
         зверху. Інакше типові 6 захоплювали б неповний і середнє рахувалось
         би за п'ятьма — і Порадник бачив би два різні «середні». */
      const ms = s.months.filter(m => m.full).slice(-months).concat(s.months.filter(m => !m.full));
      const inExp = s.moveMode === 'count' ? ' (у витратах)' : '';
      L.push(`ДОХОДИ Й ВИТРАТИ (як на «Огляді» апки, останні ${ms.length} міс., у гривні):`);
      for (const m of ms)
        L.push(`  ${m.ym}${m.full ? '' : ' (неповний)'}: ${net(m.inc, m.exp)}`
          + (m.work != null ? ` · з витрат робочі (ФОП) ${n0(m.work)} · особисті ${n0(m.exp - m.work)}` : '')
          + ` · між рахунками ${n0(m.moves)} · відкладено в інвестиції ${n0(m.invest)}`
          + ` · перекази людям ${n0(m.people)}${inExp} · готівка ${n0(m.cash)}${inExp}`);
      L.push('  Рух між своїми рахунками й відкладене в інвестиції не входять ні у витрати, ні в доходи.'
        + (s.moveMode === 'count' ? ' Перекази людям і готівка входять у витрати.'
                                  : ' Перекази людям і готівка за налаштуванням власника у витрати НЕ входять.'));
      const full = ms.filter(m => m.full);
      if (full.length) {
        const ai = full.reduce((a, m) => a + m.inc, 0) / full.length;
        const ae = full.reduce((a, m) => a + m.exp, 0) / full.length;
        L.push(`\nУ середньому за ${full.length} повних міс.: дохід ${n0(ai)} ₴, витрати ${n0(ae)} ₴, лишається ${n0(ai - ae)} ₴/міс`);
        const r = usdRate().rate;
        if (r && ai - ae > 0) L.push(`Це ≈ ${n0((ai - ae) / r)} $ на місяць — стеля регулярного внеску до подушки безпеки.`);
      }
      return snapWarn(s) + L.join('\n');
    }
    if (!tx.length) return snapWarn(s) + L.join('\n') + '\nОперацій немає (mononorm.js поруч із сервером?).';

    /* Без знімка — запасний розрахунок. Перекази між своїми рахунками тут
       принаймні не рахуються: саме вони роздували витрати місяця. */
    const by = {};
    for (const t of tx) {
      if (t.internal || (t.category || t.cat) === 'Між рахунками') continue;
      const m = t.date.slice(0, 7);
      const b = by[m] = by[m] || { inc: 0, exp: 0 };
      if (t.dir === 'income' && !t.refund) b.inc += t.amount;
      else if (t.dir === 'expense') b.exp += t.amount;
    }
    const keys = Object.keys(by).sort().slice(-months);
    L.push(`ДОХОДИ Й ВИТРАТИ (останні ${keys.length} міс., у гривні, без переказів між своїми рахунками):`);
    for (const k of keys) L.push(`  ${k}: ${net(by[k].inc, by[k].exp)}`);
    /* Поточний місяць неповний — у середнє його не беремо, інакше воно
       завжди виглядало б краще за правду. */
    const full = keys.filter(k => k !== today().slice(0, 7));
    if (full.length) {
      const ai = full.reduce((s, k) => s + by[k].inc, 0) / full.length;
      const ae = full.reduce((s, k) => s + by[k].exp, 0) / full.length;
      L.push(`\nУ середньому за ${full.length} повних міс.: дохід ${n0(ai)} ₴, витрати ${n0(ae)} ₴, лишається ${n0(ai - ae)} ₴/міс`);
      const r = usdRate().rate;
      if (r && ai - ae > 0) L.push(`Це ≈ ${n0((ai - ae) / r)} $ на місяць — стеля регулярного внеску до подушки безпеки.`);
    }
    return snapWarn(s) + L.join('\n');
  }
};

T.transactions = {
  desc: 'Пошук операцій банку з фільтрами (період, напрямок, рахунок, категорія, мітка, текст, сума). Категорії, мітки й примітки — як в апці, тож «з чого складаються Послуги» закривається одним запитом.',
  schema: {
    type: 'object',
    properties: {
      query: { type: 'string', description: 'Текст: мерчант, коментар, контрагент, примітка власника' },
      from: { type: 'string', description: 'Від РРРР-ММ-ДД' },
      to: { type: 'string', description: 'До РРРР-ММ-ДД' },
      direction: { type: 'string', description: 'income | expense' },
      account: { type: 'string', description: 'Назва рахунку (частково)' },
      category: { type: 'string', description: 'Категорія апки, точна назва (регістр не важить)' },
      sub: { type: 'string', description: 'Підкатегорія апки, точна назва (регістр не важить)' },
      tag: { type: 'string', description: 'Мітка переказу: debt | rent | family | gift (або борг / квартира / рідним / подарунок)' },
      min: { type: 'number' }, max: { type: 'number' },
      limit: { type: 'number', description: 'Типово 50' }
    }
  },
  run(a) {
    a = a || {};
    const s = snap(), warn = snapWarn(s);
    let rows = txView();
    if (!rows.length) return warn + 'Операцій немає.';
    const eq = (x, y) => String(x || '').toLowerCase() === String(y).toLowerCase();
    if (a.from) rows = rows.filter(t => t.date >= a.from);
    if (a.to) rows = rows.filter(t => t.date <= a.to);
    if (a.direction) rows = rows.filter(t => t.dir === a.direction);
    if (a.account) rows = rows.filter(t => (t.account || '').toLowerCase().includes(a.account.toLowerCase()));
    if (a.category) rows = rows.filter(t => eq(t.category, a.category));
    if (a.sub) rows = rows.filter(t => eq(t.sub, a.sub));
    if (a.tag) rows = rows.filter(t => t.tag && (eq(t.tag, a.tag) || eq(TAGN[t.tag], a.tag)));
    if (a.min != null) rows = rows.filter(t => t.amount >= a.min);
    if (a.max != null) rows = rows.filter(t => t.amount <= a.max);
    if (a.query) {
      const q = a.query.toLowerCase();
      rows = rows.filter(t => [t.merchant, t.comment, t.counterName, t.category, t.account, t.note]
        .some(x => x && String(x).toLowerCase().includes(q)));
    }
    if (!rows.length) return warn + 'За цими умовами нічого не знайдено.';
    const sum = rows.reduce((s, t) => s + (t.dir === 'income' ? t.amount : -t.amount), 0);
    const lim = a.limit || 50;
    const L = [`Знайдено ${rows.length} операцій, підсумок ${sum >= 0 ? '+' : '−'}${n0(Math.abs(sum))} ₴`];
    /* Вид операції потрібен, щоб не складати непорівнюване: «рух» і
       «інвестиції» в апці не є витратами, «поза підсумками» — виключене. */
    /* Робочі категорії (ФОП) обирають в апці: з виписки не видно, що куплено
       для роботи, а Порадник має рахувати їх окремо від особистих. */
    const work = new Set((s && s.work) || []);
    const KN = { move: 'між рахунками, не витрата', invest: 'інвестиції, не витрата', excluded: 'поза підсумками',
      refund: 'повернення', other: 'поза підсумками за налаштуванням' };
    for (const t of rows.slice(0, lim))
      L.push(`  ${t.date}  ${t.dir === 'income' ? '+' : '−'}${n2(t.amount)} ₴  ${t.merchant || t.counterName || ''}`
        + (t.category ? ` · ${t.category}${t.sub && t.sub !== t.category ? ' / ' + t.sub : ''}` : '')
        + (t.account ? ` · ${t.account}` : '')
        + (t.currency && t.opAmount ? ` · ${t.opAmount} ${t.currency}` : '')
        + (KN[t.kind] ? ` · ${KN[t.kind]}` : '')
        + (work.has(t.category) && t.dir === 'expense' ? ' · робоча (ФОП)' : '')
        + (t.tag ? ` · мітка: ${TAGN[t.tag] || t.tag}` : '')
        + (t.note ? ` · примітка: ${t.note}` : ''));
    if (rows.length > lim) L.push(`  … ще ${rows.length - lim}`);
    return warn + L.join('\n');
  }
};

T.spending_by_category = {
  desc: 'Витрати по категоріях за місяцями (як на «Огляді» апки) з ознаками регулярності: у скількох місяцях були витрати, медіана, мінімум, максимум, найбільші операції. З параметром category — те саме для підкатегорій однієї категорії. Щоб відрізнити регулярне від разового й рахувати «звичайний місяць».',
  schema: {
    type: 'object',
    properties: {
      months: { type: 'number', description: 'Скільки останніх повних місяців (типово 6, не більше, ніж у знімку)' },
      category: { type: 'string', description: 'Розкласти одну категорію на підкатегорії' }
    }
  },
  run(a) {
    a = a || {};
    const s = snap(), warn = snapWarn(s);
    if (!s || !Array.isArray(s.cats)) return warn + 'Без знімка апки категорій по місяцях немає.';
    const full = (s.months || []).filter(m => m.full).map(m => m.ym).slice(-(a.months || 6));
    if (!full.length) return warn + 'Повних місяців у даних ще немає.';
    /* Ознаки рахуються за вікном, яке попросили, а не за всіма місяцями
       знімка: інакше «у скількох місяцях» не збігалось би з таблицею поруч. */
    const st = byM => {
      const v = full.map(ym => byM[ym] || 0), o = [...v].sort((x, y) => x - y), h = o.length >> 1;
      return { v, n: v.filter(x => x > 0).length, med: o.length % 2 ? o[h] : (o[h - 1] + o[h]) / 2, min: o[0], max: o[o.length - 1] };
    };
    const table = (list, head, title) => {
      const L = [title, `| ${head} | ${full.join(' | ')} | міс. | медіана | мін | макс |`,
        `|---|${full.map(() => '---:').join('|')}|---:|---:|---:|---:|`];
      for (const c of list) {
        const x = st(c.byM || {});
        if (x.n) L.push(`| ${c.k}${c.work ? ' (ФОП)' : ''} | ${x.v.map(n0).join(' | ')} | ${x.n} | ${n0(x.med)} | ${n0(x.min)} | ${n0(x.max)} |`);
      }
      return L;
    };
    let L;
    if (a.category) {
      const c = s.cats.find(c => c.k.toLowerCase() === String(a.category).toLowerCase());
      if (!c) return warn + `Категорії «${a.category}» з витратами за ці місяці немає. Є: ${s.cats.map(c => c.k).join(', ')}.`;
      L = table(c.subs || [], 'Підкатегорія', `Підкатегорії «${c.k}» по місяцях (у гривні; «міс.» — у скількох місяцях були витрати):`);
      if (c.top && c.top.length) L.push('', 'Найбільші операції:', ...c.top.map(t => `  ${t.date}  ${n2(t.amt)} ₴  ${t.merchant}`));
    } else {
      L = table(s.cats, 'Категорія', 'Категорії по місяцях (у гривні; «міс.» — у скількох місяцях були витрати):');
      L.push('', 'Найбільші операції в категоріях:');
      for (const c of s.cats.slice(0, 15)) if (c.top && c.top.length)
        L.push(`  ${c.k}: ` + c.top.map(t => `${t.date} ${n0(t.amt)} ₴ ${t.merchant}`).join('; '));
      const tg = Object.entries(s.tags || {});
      if (tg.length) {
        L.push('', 'Мітки переказів:');
        for (const [k, byM] of tg) L.push(`  ${TAGN[k] || k}: ` + Object.entries(byM).sort().map(([m, v]) => `${m} ${n0(v)} ₴`).join('; '));
      }
    }
    return warn + L.join('\n');
  }
};

T.subscriptions = {
  desc: 'Підписки: активні й зупинені окремо, суми на місяць і на рік, дати останнього й наступного списання — як у вкладці «Підписки» апки.',
  schema: { type: 'object', properties: {} },
  run() {
    const PN = { week: 'щотижня', '2weeks': 'раз на 2 тижні', month: 'щомісяця', quarter: 'щокварталу', half: 'раз на пів року', year: 'щороку' };
    const s = snap(), warn = snapWarn(s);
    const line = x => `  ${x.name || x.merchant}: ${n0(x.amount || 0)} ₴ ${PN[x.period] || x.period}`
      + (x.ccy && x.ccy !== 'UAH' && x.famt ? ` (${x.famt} ${x.ccy})` : '')
      + (x.last ? ` · останнє ${x.last}` : '') + (x.next ? ` · наступне ${x.next}` : '')
      + (x.src ? ` · ${x.src}` : '') + (x.note ? ` · ${x.note}` : '');
    if (s && Array.isArray(s.subs)) {
      /* Знайдені апкою підписки зберігають у стані лише правки, а суму
         рахує апка — тому беремо її зі знімка, а не з state.json (звідти
         непоправлені підписки виходили з 0 ₴). Зупинені — окремо й поза
         сумою, як у зведенні. */
      if (!s.subs.length) return warn + 'Підписок не збережено.';
      const live = s.subs.filter(x => x.live), off = s.subs.filter(x => !x.live);
      const perM = live.reduce((a, x) => a + (x.perMonth || 0), 0);
      const L = ['ПІДПИСКИ (активні):', ...live.sort((x, y) => ((x.next || '') < (y.next || '') ? -1 : 1)).map(line)];
      if (off.length) L.push('', 'ЗУПИНЕНІ (не рахуються в сумі — давно не було списання):', ...off.map(line));
      L.push(`\nРазом: ${n0(perM)} ₴/міс · ${n0(perM * 12)} ₴/рік`);
      return warn + L.join('\n');
    }
    const st = state();
    /* Вимкнена підписка лишається в стані з правками, щоб її можна було повернути. */
    const off = new Set(st.subsOff || []);
    const man = (st.subsMan || []).filter(m => !off.has(m.key));
    const on = Object.fromEntries(Object.entries(st.subsOn || {}).filter(([k]) => !off.has(k)));
    const PD = { week: 7, '2weeks': 14, month: 30.4375, quarter: 91.31, half: 182.62, year: 365.25 };
    const list = man.map(m => ({ ...m, src: 'вручну' }));
    for (const [k, v] of Object.entries(on)) {
      const name = k.split('|')[0];
      list.push({ merchant: v.merchant || name, amount: v.amount, period: v.period || 'month',
        last: v.last, ccy: v.ccy, famt: v.famt, src: 'знайдена апкою', note: v.note });
    }
    if (!list.length) return warn + 'Підписок не збережено.';
    let perM = 0;
    const L = ['ПІДПИСКИ:'];
    for (const x of list) { perM += (x.amount || 0) * 30.4375 / (PD[x.period] || 30.4375); L.push(line(x)); }
    L.push(`\nРазом: ${n0(perM)} ₴/міс · ${n0(perM * 12)} ₴/рік`);
    return warn + L.join('\n');
  }
};

T.fop_and_invoices = {
  desc: 'ФОП і рахунки клієнтам: надходження по кварталах, ЄП і ВЗ до сплати, дедлайни, виставлені рахунки та які з них ще не оплачені.',
  schema: {
    type: 'object',
    properties: { year: { type: 'string', description: 'Рік, типово поточний' } }
  },
  run(a) {
    const st = state(), cfg = st.fopCfg || null;
    const Y = (a && a.year) || today().slice(0, 4);
    const L = [];
    const accs = cfg && cfg.accs && cfg.accs.length ? cfg.accs : null;
    /* Дохід — те, що доходом вважає апка: переказ із власної картки чи
       повернення, пораховані доходом, завищували податки. Знімок покриває
       лише останній рік, тож операції поза ним відсіюємо запасним правилом. */
    const s = snap();
    const own = t => t.internal || (t.category || t.cat) === 'Між рахунками';
    const rows = txView().filter(t => t.date.slice(0, 4) === Y
      && (accs ? accs.includes(t.account) : /фоп/i.test(t.account || '')));
    const tx = rows.filter(t => t.kind ? t.kind === 'income'
      : t.dir === 'income' && !own(t) && !t.refund);
    const loose = rows.filter(t => !t.kind && t.dir === 'income').length;
    if (!s || !s.tx) L.push('Без знімка апки дохід — це надходження без внутрішніх переказів і повернень; виключення й ручні позначки апки не враховані.');
    else if (loose) L.push(`⚠ Надходжень поза знімком апки: ${loose} — для них відкинуто лише внутрішні перекази й повернення.`);
    if (!cfg) L.push('Картка «Податки ФОП» в апці не налаштована — ставки нижче взято типові (ЄП 5%, ВЗ 1%).');
    const c = cfg || { mode: 'pct', pct: 5, vz: 1, esv: 0 };
    const qs = [0, 1, 2, 3].map(q => {
      const inc = tx.filter(t => Math.floor(+t.date.slice(5, 7) / 3.001) === q).reduce((s, t) => s + t.amount, 0);
      return { q, inc,
        ep: c.mode === 'fix' ? (c.epMo || 0) * 3 : inc * (c.pct || 0) / 100,
        vz: c.mode === 'fix' ? (c.vzMo || 0) * 3 : inc * (c.vz || 0) / 100 };
    });
    L.push(`ФОП ${Y}${accs ? ` (рахунки: ${accs.join(', ')})` : ''}:`);
    let tot = 0, tep = 0, tvz = 0;
    for (const q of qs) {
      if (!q.inc) continue;
      tot += q.inc; tep += q.ep; tvz += q.vz;
      L.push(`  Q${q.q + 1}: дохід ${n0(q.inc)} ₴ → ЄП ${n0(q.ep)} ₴ · ВЗ ${n0(q.vz)} ₴`);
    }
    L.push(`  Разом: дохід ${n0(tot)} ₴ · податків ${n0(tep + tvz + (c.esv || 0) * 12)} ₴`
      + (c.esv ? ` (з ЄСВ ${n0((c.esv || 0) * 12)} ₴)` : ''));
    /* Ліміт 3 групи змінюється щороку — свідомо не зашитий у код,
       щоб не показувати застаріле число як факт. */
    L.push('  (річний ліміт доходу для 3 групи змінюється — звіряйте з чинним на цей рік)');

    const log = st.invcLog || [];
    if (log.length) {
      // замінений рахунок лишається в журналі як історія, але грошей по ньому не чекають
      const un = log.filter(x => !x.paid && !x.void);
      L.push(`\nРАХУНКИ КЛІЄНТАМ: ${log.length} у журналі, ${un.length} без оплати`);
      for (const x of log.slice(0, 15)) {
        const d = Math.floor((Date.now() - new Date(x.date + 'T12:00:00')) / 864e5);
        L.push(`  ${x.no} · ${x.client} · ${n2(x.total)} ${x.ccy} · ${x.date} · `
          + (x.paid ? `оплачено ${x.paid.date}`
            : x.void ? `не рахується${x.void.by ? ` (замінено на ${x.void.by})` : ''}` : `ЧЕКАЄ ${d} дн.`));
      }
    }
    return (s ? snapWarn(s) : '') + L.join('\n');
  }
};


module.exports = { T, DIR, state, txAll, txView };
