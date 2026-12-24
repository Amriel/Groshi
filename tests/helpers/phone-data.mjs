// Штучні дані для телефона: одні й ті самі для проби tests/phone_snap.mjs і
// для теки тестової збірки (`node tests/helpers/phone-data.mjs [--years 2] --out <тека>`).
// Тут навмисно є все, на чому знімок може зламатися: переказ між картками,
// повернення, операція без часу, утримання, рахунок з датою «вчора», борг без
// дати, IBAN у назві та мітки в полях, які на телефон не їдуть. IBAN і картки —
// лише з хибною контрольною сумою, інакше privacy_check зупинить коміт.
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {syntheticTx} from './synthetic.mjs';
import {syntheticFlexXml, syntheticBinance, syntheticQuotes} from './desktop-boot.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const DAY = 864e5;
const MARK = 'groshi-phone-data';

// За місцевим часом, як і апка: дата за Гринвічем уночі була б учорашньою.
const local = ms => { const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`; };

/** Мітки з полів, яких у знімку бути не має. */
export const SECRET_MARKS = ['МІТКА-РЕКВІЗИТИ-ФОП', 'МІТКА-РЕКВІЗИТИ-КЛІЄНТА', 'МІТКА-PIN-HASH',
  'МІТКА-PIN-SALT', 'МІТКАПІДПИСУ', 'МІТКА-IBAN-ПРОФІЛЮ', 'МІТКА-ПІБ-ПРОФІЛЮ', 'МІТКА-РНОКПП-ПРОФІЛЮ'];
// Контрольна сума хибна навмисно, як і в інших штучних IBAN.
const COUNTER_IBAN = 'UA11 3052 9900 0002 6009 8765 4321 0';
SECRET_MARKS.push(COUNTER_IBAN);

/* Багаторічна історія для тестової апки. Без випадковості: суми й дати —
   з номера дня. Разом із syntheticTx це близько 2000 операцій на рік. */
function longTx(years, now, op) {
  const d = new Date(now);
  return Array.from({length: years * 365 * 2}, (_, i) => {
    const day = Math.floor(i / 2) + 1;
    const date = local(new Date(d.getFullYear(), d.getMonth(), d.getDate() - day, 12).getTime());
    return op('long' + i, date, i % 2 ? '14:20' : '20:45', `Крамниця ${i % 11}`, 40 + (i * 53) % 700,
      'expense', ['Продукти', 'Транспорт', 'Техніка'][i % 3]);
  });
}

/** years > 0 — стільки років історії замість кількох місяців. */
export function phoneTx(now = Date.now(), years = 0) {
  const today = local(now);
  const d = new Date(now);
  const prevDay = n => local(new Date(d.getFullYear(), d.getMonth() - 1, n, 12).getTime());
  const op = (id, date, time, merchant, amount, dir, cat, extra = {}) => ({
    id: 'ph_' + id, date, time, merchant, amount, dir, cat, sub: cat, mcc: '', conf: 'mono',
    balance: 50000, account: 'Чорна картка', acctype: 'black', ...extra,
  });
  const all = [...syntheticTx(years ? years * 365 : undefined),
    ...longTx(years, now, op),
    // Дворічна давність: знімок несе всю історію, а не останні місяці.
    op('old', local(now - 730 * DAY), '12:00', 'Ноутбук давній', 18000, 'expense', 'Техніка'),
    ...[230, 200, 170].map(n => op('host' + n, local(now - n * DAY), '09:00', 'Старий хостинг', 415, 'expense', 'Підписки')),
    // Сьогоднішні рядки задані явно: інакше першого числа місяць був би порожній.
    // Велика покупка — щоб витрати місяця лишались додатними попри повернення:
    // інакше «Огляд» ховає порівняння з минулим місяцем, і звіряти нема з чим.
    op('big', today, '08:00', 'Монітор', 4200, 'expense', 'Техніка',
      {mcc: '5732', sub: 'Екрани', comment: 'Подарунок для студії', cashback: 42}),
    op('spend', today, '09:02', 'Пекарня на розі', 164, 'expense', 'Кафе і ресторани',
      {hold: true, mcc: '5814', note: 'Круасани зранку'}),
    op('move', today, '09:40', 'На банку', 10000, 'expense', 'Між рахунками', {pair: 'ph_movein'}),
    // IBAN контрагента на телефон не їде: проба шукає в знімку саме його.
    op('movein', today, '09:41', 'З картки', 10000, 'income', 'Між рахунками',
      {pair: 'ph_move', counterName: 'Вигаданий контрагент', counterIban: COUNTER_IBAN}),
    op('phones', today, '10:05', 'Навушники тестові', 890, 'expense', 'Техніка',
      {mcc: '5732', refunded: 'ph_refund'}),
    op('refund', today, '10:15', 'Повернення за навушники', 890, 'income', 'Техніка',
      {refund: true, refundOf: 'ph_phones'}),
    op('notime', today, '', 'Готівка на ринку', 320, 'expense', 'Продукти', {account: 'Вручну', manual: true}),
    // Дрібна витрата: без неї пошук «<50» не мав би чого знайти.
    op('metro', today, '07:50', 'Метро', 16, 'expense', 'Транспорт', {mcc: '4111'}),
    // Чужа валюта операції на гривневій картці, з комісією.
    op('abroad', today, '08:20', 'Квиток за кордон', 610, 'expense', 'Транспорт',
      {mcc: '4111', currency: 'EUR', opAmount: 12.5, commission: 5.5}),
    op('iban', today, today + 'T11:05:00', 'Оплата UA00 3052 9900 0002 6001 2345 6789', 75, 'expense', 'Інше'),
    // Без accRate: інакше апка вивчила б із них курс, і сценарій «курсів ще не було» зник би.
    op('usd', today, '08:30', 'Оплата з доларової картки', 400, 'expense', 'Підписки',
      {account: 'Валютна картка', accCcy: 'USD', accAmount: 10, currency: 'USD', opAmount: 10,
        cashback: 0.1, balance: 1190.5}),
    op('usdin', today, '08:40', 'Надходження на доларову картку', 1000, 'income', 'Дохід',
      {account: 'Валютна картка', accCcy: 'USD', accAmount: 25}),
    // Курс — лише франка: USD чи EUR апка вивчила б і сама (див. вище).
    op('franc', today, '08:50', 'Оплата з франкової картки', 230, 'expense', 'Інше',
      {account: 'Франкова картка', accCcy: 'CHF', accAmount: 5, accRate: 46}),
    op('prev', prevDay(1), '10:00', 'Оренда торік', 5000, 'expense', 'Житло'),
    op('prevlate', prevDay(28), '10:00', 'Кінець минулого місяця', 700, 'expense', 'Транспорт'),
  ];
  // Банк віддає повну мить. З самим «09:02» new Date() не читається, і «Гроші» не знаходили
  // жодної покупки для повернення, хоч на справжніх даних знаходять.
  return all.map(t => ({...t, time: /^\d\d:/.test(t.time) ? `${t.date}T${t.time}:00` : t.time}));
}

export function phoneRaw(now = Date.now()) {
  const acc = (id, title, currency, balance) => ({id, title, currency, balance, kind: 'black', masked: ['444111******0000']});
  return {
    accounts: [acc('a1', 'Чорна картка', 980, 41230.5), acc('a2', 'Валютна картка', 840, 1200.25)],
    items: {}, fetched: {}, synced: Math.floor(now / 1000) - 600,
  };
}

export const phoneFx = (now = Date.now()) => ({at: Math.floor(now / 1000), rates: {USD: 40, EUR: 45}});

export function phoneHistory(now = Date.now()) {
  return Array.from({length: 40}, (_, i) => {
    const total = 900000 + i * 2500;
    return {date: local(now - (40 - i) * DAY), total, bank: 90000, inv: total - 130000, other: 40000};
  });
}

/* Кошториси: дні, одиниці, овертайм, знижка (від'ємні окремі витрати), свій
   тип і всі три стани. Номери — як робить апка: літера + Date.now(). */
function phoneProjects(day) {
  const row = (n, task, type, extra) => ({id: 'r17000000000' + n, task, type, rate: 300, days: 0, ot: 0, ind: 0,
    note: '', ...extra});
  const project = (n, client, name, status, extra) => ({id: 'p17000000000' + n, client, name, status,
    rate: 300, tax: 6, usd: 40, ...extra});
  return [
    project('01', 'Студія Тест', 'Ролик тестовий', 'done', {rows: [
      row('01', 'Концепція', 'Art', {days: 4}),
      row('02', 'Зйомка', 'Shooting', {rate: 350, days: 2, ot: 1, ind: 120, note: 'з орендою світла'}),
      row('03', 'Тестові рендери', 'Development', {rate: 40, days: 12, unit: 'u'}),
      row('04', 'Знижка', 'Other', {rate: 0, ind: -150})]}),
    project('02', 'Lumen Test', 'Сайт тестовий', 'done', {tax: 0, usd: 41.5, rows: [
      row('11', 'Верстка', 'Development', {days: 8.5, ot: 2})]}),
    project('03', 'Студія Тест', 'Монтаж тестовий', 'paid', {paidAt: day(-2), rows: [
      row('21', 'Монтаж', 't1700000000900', {rate: 250, days: 3, ot: 0.5, ind: 45.5})]}),
    project('04', 'Без клієнта', 'Ідея тестова', 'active', {usd: 45, rows: [
      row('31', 'Генерація', 'AI Fee', {rate: 15, days: 40, unit: 'u', ind: 30})]}),
  ];
}

export function phoneState(now = Date.now()) {
  const day = n => local(now + n * DAY);
  const inv = (no, client, total, ccy, date, extra = {}) => ({no, client, total, ccy, date, ...extra});
  return {
    wizDone: true,
    syntheticData: MARK,
    autoSyncMin: 30,
    invcStSync: true,
    invcDueDays: 14,
    txNotes: {ph_big: 'Ділимо з Тарасом'},
    txTags: {ph_phones: 'gift'},
    nwManual: [{name: 'Готівка', amount: 12000, ccy: 'UAH'}, {name: 'Депозит', amount: 1000, ccy: 'EUR'}],
    subsMan: [
      {key: 'man:1', merchant: 'Інтернет вдома', amount: 350, ccy: 'UAH', period: 'month', last: day(-20)},
      {key: 'man:2', merchant: 'Хмарне сховище', amount: 400, ccy: 'USD', famt: 10, period: 'month', last: day(-12)},
      {key: 'man:8', merchant: 'Старий хостинг', amount: 415, ccy: 'UAH', period: 'month', last: day(-170),
        note: 'поки без сайту', txIds: ['ph_host230', 'ph_host200', 'ph_host170']},
      {key: 'man:9', merchant: 'Кіно вдома', amount: 199, ccy: 'UAH', period: 'month', last: day(-11)},
    ],
    // Вимкнені: списання скінчились пів року тому — апка питає дату наступного, інакше — ні.
    subsOff: ['man:8', 'man:9'],
    // Податок ФОП зʼявляється лише в місяцях сплати; сума в ньому невідома.
    fopCfg: {mode: 'pct', pct: 5, vz: 1, epMo: 0, vzMo: 0, esv: 0, accs: []},
    invcLog: [
      inv('2024-001', 'Студія Тест', 6400, 'UAH', day(-740), {paid: {date: day(-730), auto: false}}),
      inv('2026-001', 'Студія Тест', 12600, 'UAH', day(-5), {pj: 'p1700000000001'}),
      inv('2026-002', 'Lumen Test', 400, 'USD', day(-3), {pj: 'p1700000000002'}),
      inv('2026-003', 'Студія Тест', 900, 'UAH', 'вчора', {pj: 'p1700000000001'}),
      inv('2026-004', 'Студія Тест', 5000, 'UAH', day(-20), {paid: {date: day(-2), auto: false}}),
      inv('2026-005', 'Студія Тест', 7000, 'UAH', day(-230), {paid: {date: day(-200), auto: false}}),
      inv('2026-006', 'Студія Тест', 8000, 'UAH', day(-4), {void: true}),
    ],
    debtsMan: [
      {id: 'dm:1', who: 'Тарас', amount: 1500, date: '', note: '', back: false},
      {id: 'dm:2', who: '', amount: 620, date: day(-9), note: 'за квитки', back: false},
      {id: 'dm:3', who: 'Оля', amount: 4000, date: day(-30), note: 'позика', back: true},
    ],
    bizReqs: {name: 'МІТКА-РЕКВІЗИТИ-ФОП', iban: 'UA00 3052 9900 0002 6001 2345 6789'},
    // `details` — поле, якого знімок не знає: мітка з нього на телефон не їде.
    clientsDB: {
      'Студія Тест': {details: 'МІТКА-РЕКВІЗИТИ-КЛІЄНТА', name: 'ТОВ «Студія Тест»', reg: '00000000',
        addr: 'м. Тестів, вул. Вигадана, 7', agr: 'Договір про послуги', agrd: '2026-06-26', ccy: 'UAH',
        fmt: 'Інвойс, українською'},
      'Lumen Test': {name: 'Lumen Test Ltd', ccy: 'EUR', fmt: 'Інвойс-акт, двомовний'},
    },
    projects: phoneProjects(day),
    projTypes: [
      {k: 'Art', n: 'Арт', c: '--s7'}, {k: 'Development', n: 'Розробка', c: '--s3'},
      {k: 'Shooting', n: 'Зйомка', c: '--s4'}, {k: 'AI Fee', n: 'AI та GPU', c: '--s5'},
      {k: 'Other', n: 'Інше', c: '--s2'}, {k: 't1700000000900', n: 'Монтаж', c: '--s1', own: true},
    ],
    projTpl: [{id: 't1700000000950', name: 'Шаблон тестовий', rate: 300, tax: 6, usd: 40, rows: [
      {task: 'Концепція', type: 'Art', rate: 300, days: 2, ot: 0, ind: 0, note: ''}]}],
    bizProfiles: [
      {label: 'Основні', name: 'МІТКА-ПІБ-ПРОФІЛЮ', iban: 'МІТКА-IBAN-ПРОФІЛЮ', tax: 'МІТКА-РНОКПП-ПРОФІЛЮ'},
      {label: 'Валютний', name: 'МІТКА-ПІБ-ПРОФІЛЮ', iban: 'МІТКА-IBAN-ПРОФІЛЮ'},
    ],
    bizCur: 'Валютний',
    bizSign: 'data:image/png;base64,МІТКАПІДПИСУ',
    pinHash: 'МІТКА-PIN-HASH',
    pinSalt: 'МІТКА-PIN-SALT',
  };
}

/** Імена файлів — із safety.rs: інші апка в теці даних не чекає. */
function dataNames() {
  const rs = fs.readFileSync(path.join(root, 'desktop', 'src-tauri', 'src', 'safety.rs'), 'utf8');
  const body = rs.match(/DATA_FILES: \[&str; \d+\] = \[([\s\S]*?)\];/);
  if (!body) throw new Error('не знайдено DATA_FILES у safety.rs');
  return [...body[1].matchAll(/"([^"]+)"/g)].map(m => m[1]);
}

export function writeData(dir, now = Date.now(), years = 0) {
  const names = dataNames();
  fs.mkdirSync(dir, {recursive: true});
  // Справжні дані не затираємо ніколи: писати можна лише в порожню теку або
  // туди, де вже лежить наша штучна мітка.
  if (names.some(n => fs.existsSync(path.join(dir, n)))) {
    let mark = null;
    try { mark = JSON.parse(fs.readFileSync(path.join(dir, 'state.json'), 'utf8')).syntheticData; } catch { /* без мітки */ }
    if (mark !== MARK) throw new Error('у теці вже є дані без штучної мітки — нічого не записано');
  }
  const {pinHash, pinSalt, ...state} = phoneState(now);   // вигаданий код замкнув би тестову апку назавжди
  const fetched = Math.floor(now / 1000) - 7200;
  const files = {
    // Тестова апка бачить справжній Claude Code власника й за типовим налаштуванням оновила б його.
    'state.json': {...state, advisorCcAutoUpd: false},
    'mono_raw.json': phoneRaw(now),
    'legacy.json': phoneTx(now, years),
    'ibkr_raw.json': {xml: syntheticFlexXml(now), extra: [], fetched},
    'binance_raw.json': syntheticBinance(now),
    'quotes.json': syntheticQuotes(now),
    'logos.json': {},
    'cry_hist.json': [],
    'networth.json': phoneHistory(now),
    'fx.json': phoneFx(now),
  };
  for (const [name, value] of Object.entries(files)) {
    if (!names.includes(name)) throw new Error('апка не знає файла ' + name);
    fs.writeFileSync(path.join(dir, name), JSON.stringify(value));
  }
  return Object.keys(files);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const i = process.argv.indexOf('--out');
  const j = process.argv.indexOf('--years');
  const years = j < 0 ? 0 : Number(process.argv[j + 1]);
  if (i < 0 || !process.argv[i + 1] || !Number.isInteger(years) || years < 0 || years > 9) {
    console.error('вжиток: node tests/helpers/phone-data.mjs [--years <0–9>] --out <тека>'); process.exit(2);
  }
  try { console.log('записано:', writeData(path.resolve(process.argv[i + 1]), Date.now(), years).join(', ')); }
  catch (e) { console.error(e.message); process.exit(1); }
}
