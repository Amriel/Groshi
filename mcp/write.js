/* ═══════════════════════════════════════════════════════════════════
   Гроші · інструменти запису (лише з GROSHI_WRITE=1)

   Сервер за замовчуванням тільки читає. Запис вмикається змінною
   GROSHI_WRITE=1 у конфігурації Claude власника — і ніде більше:
   «Порадник» апки бачить увесь tools/list сервера й дозволяє моделі
   mcp__groshi__*, а модель там читає неперевірений текст операцій з
   банку. Тому апка для Порадника прапорець явно знімає (advisor.rs,
   advisor_mcp.rs, advisor_local.rs, advisor_api.rs).

   Чому через чергу, а не прямим записом у state.json: поки апка
   запущена, вона тримає проєкти й журнал рахунків у пам'яті й пише їх
   назад цілими масивами — дописане ззовні затерлося б при наступному
   збереженні. Тож сервер кладе команду файлом у <тека даних>/inbox/,
   апка забирає її, перевіряє як неперевірене введення, застосовує тими
   самими функціями, що й кнопки, і відповідає файлом <id>.result.json.
   ═══════════════════════════════════════════════════════════════════ */

'use strict';
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { DIR, state } = require('./tools.js');

const INBOX = path.join(DIR, 'inbox');
const WAIT_MS = +process.env.GROSHI_WRITE_WAIT_MS || 12000;
const sleep = ms => new Promise(r => setTimeout(r, ms));

/* Застарілі відповіді (апка застосувала команду, коли сервер уже не
   чекав) прибираємо, щоб тека не росла. Тиждень — з запасом. */
function sweep() {
  try {
    const old = Date.now() - 7 * 864e5;
    for (const f of fs.readdirSync(INBOX)) {
      if (!f.endsWith('.result.json')) continue;
      const p = path.join(INBOX, f);
      if (fs.statSync(p).mtimeMs < old) fs.unlinkSync(p);
    }
  } catch (e) { /* теки ще нема — це норма */ }
}

async function submit(op, args) {
  fs.mkdirSync(INBOX, { recursive: true });
  sweep();
  const id = `${Date.now()}-${crypto.randomBytes(4).toString('hex')}`;
  const cmd = { v: 1, id, op, args: args || {}, at: new Date().toISOString(), by: 'claude' };
  /* Атомарно: апка не має побачити напівзаписаний файл. */
  const tmp = path.join(INBOX, `${id}.tmp`);
  fs.writeFileSync(tmp, JSON.stringify(cmd));
  const cmdPath = path.join(INBOX, `${id}.json`);
  fs.renameSync(tmp, cmdPath);
  const res = path.join(INBOX, `${id}.result.json`);
  const wait = async ms => {
    const until = Date.now() + ms;
    while (Date.now() < until) {
      await sleep(250);
      let r = null;
      try { r = JSON.parse(fs.readFileSync(res, 'utf8')); } catch (e) { continue; }
      try { fs.unlinkSync(res); } catch (e) { /* уже прибрали */ }
      if (!r.ok) throw new Error(r.msg || 'Апка відхилила команду');
      return r.msg || 'Готово';
    }
    return null;
  };
  const got = await wait(WAIT_MS);
  if (got !== null) return got;
  /* Не дочекались. Команду, яку апка ще не забрала, відкликаємо: інакше вона
     застосувалась би колись потім, а Claude тим часом повторив би запит —
     і вийшло б два кошториси чи два рахунки (до того ж із датою «сьогодні»
     того, іншого дня). Забрала — значить уже застосовує, чекаємо ще. */
  try {
    fs.unlinkSync(cmdPath);
    throw new Error('апка «Гроші» не запущена (або не відповіла), тож нічого не змінено. '
      + 'Попроси відкрити апку й повтори.');
  } catch (e) {
    if (e.code !== 'ENOENT') throw e;
  }
  const late = await wait(WAIT_MS);
  if (late !== null) return late;
  throw new Error(`апка взяла команду ${id}, але не відповіла. Перш ніж повторювати, `
    + 'перевір інструментом estimates, чи зміна вже є — інакше можна задвоїти.');
}

/* ── спільні схеми ── */
const ROW = {
  type: 'object',
  properties: {
    task: { type: 'string', description: 'Назва робіт, напр. «Concept art»' },
    type: { type: 'string', description: 'Тип рядка: Art, Development, Shooting, AI Fee, Other (або власний тип з апки). Типово Other' },
    days: { type: 'number', description: 'Кількість днів (або одиниць, якщо unit=u)' },
    rate: { type: 'number', description: 'Ставка за день/одиницю в USD. Типово — ставка проєкту' },
    ot: { type: 'number', description: 'Овертайм у днях (лише для unit=d)' },
    ind: { type: 'number', description: 'Окрема сума в USD поверх днів (витрати, підписки)' },
    note: { type: 'string', description: 'Коментар до рядка' },
    unit: { type: 'string', enum: ['d', 'u'], description: 'd — дні (типово), u — поштучно' }
  },
  required: ['task']
};
const PROJECT = { type: 'string', description: 'id проєкту (з estimates) або точна назва проєкту' };

const W = {};

W.estimates = {
  desc: 'Кошториси (прорахунки) з апки «Гроші»: id, клієнт, назва, стан (active — в роботі, done — чекає оплати, paid — оплачено), ставка, податок, курс, рядки, суми й рахунки по кожному. Потрібен перед будь-якою зміною, щоб знати id.',
  schema: {
    type: 'object',
    properties: {
      client: { type: 'string', description: 'Лише цей клієнт (частина назви)' },
      status: { type: 'string', enum: ['active', 'done', 'paid'], description: 'Лише цей стан' },
      rows: { type: 'boolean', description: 'Показати рядки кожного кошторису (типово так, якщо проєктів ≤ 5)' }
    }
  },
  run(a) {
    const st = state();
    const all = Array.isArray(st.projects) ? st.projects : [];
    const log = Array.isArray(st.invcLog) ? st.invcLog : [];
    const q = a && a.client ? String(a.client).toLowerCase() : '';
    const list = all.filter(p => (!q || String(p.client || '').toLowerCase().includes(q))
      && (!a || !a.status || (p.status || 'active') === a.status));
    if (!list.length) return 'Кошторисів за цим запитом немає.';
    const showRows = a && typeof a.rows === 'boolean' ? a.rows : list.length <= 5;
    const ST = { active: 'в роботі', done: 'чекає оплати', paid: 'оплачено' };
    const qty = r => (+r.days || 0) + (r.unit === 'u' ? 0 : (+r.ot || 0));
    const L = [];
    for (const p of list) {
      const net = (p.rows || []).reduce((s, r) => s + (+r.rate || 0) * qty(r) + (+r.ind || 0), 0);
      const gross = net * (1 + (+p.tax || 0) / 100);
      L.push(`• [${p.id}] ${p.client || 'Без клієнта'} · ${p.name} — ${ST[p.status || 'active'] || p.status}`
        + `${p.paidAt ? ` ${p.paidAt}` : ''}; $${Math.round(net)} чисті / $${Math.round(gross)} з податком ${p.tax || 0}%`
        + ` (ставка $${p.rate || 0}/день, курс ₴${p.usd || 0})`);
      if (showRows) for (const r of p.rows || [])
        L.push(`    – ${r.task} [${r.type || 'Other'}] ${qty(r)} ${r.unit === 'u' ? 'од.' : 'дн.'} × $${+r.rate || 0}`
          + `${+r.ind ? ` + $${+r.ind}` : ''}${r.note ? ` · ${r.note}` : ''}`);
      for (const x of log.filter(x => x.pj === p.id))
        L.push(`    рахунок ${x.no} від ${x.date}: ${x.total} ${x.ccy} — `
          + (x.paid ? `оплачено ${x.paid.date}${x.paid.auto ? ' (знайдено в банку)' : ''}` : x.void ? 'не рахується' : 'очікує оплати'));
    }
    const clients = Object.keys(st.clientsDB || {});
    if (clients.length) L.push(`Клієнти з реквізитами для рахунків: ${clients.join(', ')}`);
    return L.join('\n');
  }
};

W.estimate_create = {
  desc: 'Створити новий кошторис (прорахунок) у «Гроші». Ставка/податок/курс, якщо не задані, беруться з останнього проєкту цього клієнта. Рядки — роботи з днями й ставками.',
  schema: {
    type: 'object',
    properties: {
      client: { type: 'string', description: 'Клієнт (як у списку проєктів апки)' },
      name: { type: 'string', description: 'Назва проєкту, напр. «Q1_Promo»' },
      rate: { type: 'number', description: 'Типова ставка за день, USD' },
      tax: { type: 'number', description: 'Податок, %' },
      usd: { type: 'number', description: 'Курс гривні для прорахунку' },
      rows: { type: 'array', items: ROW }
    },
    required: ['client', 'name']
  },
  run: a => submit('estimate_create', a)
};

W.estimate_add_rows = {
  desc: 'Додати рядки (роботи) до наявного кошторису.',
  schema: { type: 'object', properties: { project: PROJECT, rows: { type: 'array', items: ROW } }, required: ['project', 'rows'] },
  run: a => submit('estimate_add_rows', a)
};

W.estimate_set_rows = {
  desc: 'Замінити ВСІ рядки кошторису новим списком (переробити прорахунок: прибрати старі рядки, змінити дні чи ставки). Старі рядки записуються в журнал проєкту, тож їх можна відновити. Спершу подивись поточні рядки через estimates і покажи людині, що зміниться.',
  schema: { type: 'object', properties: { project: PROJECT, rows: { type: 'array', items: ROW, minItems: 1 } }, required: ['project', 'rows'] },
  run: a => submit('estimate_set_rows', a)
};

W.project_status = {
  desc: 'Змінити стан проєкту без рахунку: active — в роботі, done — здано й чекає оплати, paid — оплачено (з датою). Якщо по проєкту є рахунок, краще позначати оплату рахунку (invoice_paid) — стан проєкту зміниться сам.',
  schema: {
    type: 'object',
    properties: {
      project: PROJECT,
      status: { type: 'string', enum: ['active', 'done', 'paid'] },
      date: { type: 'string', description: 'Дата оплати YYYY-MM-DD (для paid), типово сьогодні' }
    },
    required: ['project', 'status']
  },
  run: a => submit('project_status', a)
};

W.invoice_create = {
  desc: 'Виставити рахунок клієнту з рядків кошторису. Номер дає апка (наступний INV-рік-NNN), реквізити клієнта беруться з апки — якщо їх немає, рахунок буде відхилено з поясненням. Файл рахунку ляже в «Завантаження» на компʼютері (у Windows — PDF, на macOS поки HTML); відповідь назве точний шлях. Якщо по проєкту вже є неоплачений рахунок, треба явно сказати replace_unpaid: true (це правка старого) або false (окремий платіж, напр. аванс і залишок).',
  schema: {
    type: 'object',
    properties: {
      project: PROJECT,
      date: { type: 'string', description: 'Дата рахунку YYYY-MM-DD, типово сьогодні' },
      prices: { type: 'string', enum: ['net', 'with_tax'], description: 'Чисті ціни чи з податком проєкту. Типово net' },
      ccy: { type: 'string', enum: ['USD', 'EUR', 'UAH'], description: 'Валюта, типово як у реквізитах клієнта. UAH — за курсом кошторису, EUR — за поточним курсом банку' },
      format: { type: 'string', description: 'Формат, типово як у реквізитах клієнта: «Інвойс-акт, двомовний», «Інвойс, англійською» тощо' },
      profile: { type: 'string', description: 'Мої реквізити (назва профілю ФОП), типово останній використаний' },
      replace_unpaid: { type: 'boolean', description: 'Обов\'язково, якщо в проєкту вже є неоплачений рахунок' }
    },
    required: ['project']
  },
  run: a => submit('invoice_create', a)
};

W.invoice_paid = {
  desc: 'Позначити рахунок оплаченим або зняти позначку оплати. Стан проєкту зміниться сам. Увага: якщо в банку є надходження, що збігається з рахунком, апка знову позначить його оплаченим автоматично.',
  schema: {
    type: 'object',
    properties: {
      invoice: { type: 'string', description: 'Номер рахунку, напр. INV-2026-001' },
      paid: { type: 'boolean', description: 'true — оплачено, false — зняти позначку' },
      date: { type: 'string', description: 'Дата оплати YYYY-MM-DD, типово сьогодні' }
    },
    required: ['invoice', 'paid']
  },
  run: a => submit('invoice_paid', a)
};

module.exports = { W, INBOX, submit };
