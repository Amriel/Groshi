// Питання Порадникові з iPhone (десктопна збірка): подія `phone-ask` іде тим самим
// шляхом, що й кнопка «Надіслати», а Mac щоразу віддає назад увесь стан відповіді.
//
// Головне: запит моделі з телефона байт у байт той самий, що з кнопки. Решта:
// вкладку могли не відкривати, повтор номера не питає вдруге, відмови словами,
// «Стоп», відкрита на Mac розмова не чіпається, стан іде без rAF і строго по
// одному виклику, `advisor` у знімку й перемикач у налаштуваннях.
// Лише штучні дані; claude тут немає: advisorAsk записує запит, події шле проба.
import assert from 'node:assert/strict';
import path from 'node:path';
import {createRequire} from 'node:module';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {openDesktop} from './helpers/desktop-boot.mjs';

const require = createRequire(import.meta.url);
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const browser = await chromium.launch({executablePath: process.env.CHROMIUM || undefined});

const CLIENT = 'ТОВ "Альфа Груп"';
const Q = 'Скільки заплатила Альфа Груп?';
const DAY = 864e5;
const STATE = {
  clientsDB: {[CLIENT]: {name: CLIENT, reg: '12345678'}},
  privacyServices: {advisor: true},
  advisorModel: 'sonnet', advisorEffort: 'high', advisorLocalModel: 'model-a',
};
const said = (role, text, extra = {}) => ({role, text, ...extra});
const conv = (id, provider, extra = {}) => ({id, title: 'Розмова ' + id, provider, session: null, created: Date.now() - DAY,
  msgs: [said('user', 'перше питання'), said('assistant', 'перша відповідь', {prov: provider, model: provider === 'local' ? 'model-a' : 'sonnet', tools: []})], ...extra});
const history = () => [
  conv('advcc1', 'cc', {session: 'sess-1'}),
  conv('advapi1', 'api', {model: 'claude-sonnet-5-5', api: [{role: 'user', content: 'перше питання'}, {role: 'assistant', content: 'перша відповідь'}]}),
  conv('advloc1', 'local'),
];

/* ── апка з підробленим «Порадником» ── Міст телефона справжній (desktop.js): команди
   лягають у window.__phone.calls, події приходять через window.__listeners. */
async function open({state = STATE, hist = history(), histFail = false, ...opts} = {}) {
  const app = await openDesktop(browser, {width: 1400, platform: 'MacIntel', state, ...opts});
  await app.page.evaluate(([hist, histFail]) => {
    const D = window.__DESK__, clone = v => JSON.parse(JSON.stringify(v));
    window.__reqs = []; window.__stops = 0; window.__sets = []; window.__histReads = 0; window.__probes = 0;
    let emit = null;
    D.advisorProbe = async () => { window.__probes++; return {found: true, version: '2.0.0', node: 'v22.0.0'}; };
    D.advisorStop = async () => { window.__stops++; };
    D.advisorHist = async () => { window.__histReads++; if (histFail) throw new Error('пошкоджено'); return clone(hist); };
    D.advisorHistSet = async v => { window.__sets.push(clone(v)); };
    D.onAdvisor = cb => { emit = cb; };
    const mk = kind => async req => { window.__reqs.push({kind, req: clone(req)}); };
    D.advisorAsk = mk('cc'); D.advisorLocalAsk = mk('local'); D.advisorApiAsk = mk('api');
    D.advisorLocalModels = async () => ['model-a'];
    D.advisorLmsModels = async () => [{key: 'model-a', name: 'A', params: '', size_gb: 1, tools: true},
      {key: 'model-b', name: 'B', params: '', size_gb: 1, tools: true}];
    window.__lists = 0;
    D.advisorCcModels = async () => { window.__lists++; return [
      {value: 'default', name: 'Default', description: 'Opus', efforts: ['low', 'high']},
      {value: 'sonnet', name: 'Sonnet', description: '', efforts: ['low', 'medium', 'high']},
      {value: 'haiku', name: 'Haiku', description: '', efforts: []}]; };
    D.advisorKeyHas = async () => true;
    window.__emit = (kind, text = '', at = window.__reqs.length - 1) => emit({conv: window.__reqs[at].req.conv, kind, text});
  }, [hist, histFail]);
  return app;
}
let N = 0;
const hex = () => (++N).toString(16).padStart(32, '0');
const ask = (page, {id = hex(), n = ++N, chat = null, text = Q, model = null, effort = null} = {}) => page.evaluate(p => {
  window.__listeners['phone-ask']({payload: p});
}, {n, id, chat, text, model, effort}).then(() => ({id, n}));
const stop = (page, id) => page.evaluate(id => window.__listeners['phone-ask-stop']({payload: {id}}), id);
const states = (page, n) => page.evaluate(n => window.__phone.calls
  .filter(c => c.command === 'phone_ask_state' && (n == null || c.args.n === n)).map(c => c.args), n ?? null);
const last = async (page, n) => (await states(page, n)).at(-1);
const state = async (page, n, pred = () => true) => {
  await page.waitForFunction(([n, pred]) => {
    const s = window.__phone.calls.filter(c => c.command === 'phone_ask_state' && c.args.n === n).at(-1);
    return !!s && (0, eval)(pred)(s.args);
  }, [n, pred.toString()], {timeout: 8000});
  return last(page, n);
};
const reqs = (page, k) => page.waitForFunction(k => window.__reqs.length >= k, k, {timeout: 8000})
  .then(() => page.evaluate(() => window.__reqs));
const reqCount = page => page.evaluate(() => window.__reqs.length);
const emit = (page, kind, text, at) => page.evaluate(([k, t, a]) => window.__emit(k, t, a ?? undefined), [kind, text, at ?? null]);
const settle = page => page.waitForTimeout(150);
const clean = async (app, label) => {
  assert.deepEqual(app.errors, [], label + ': помилки JavaScript');
  assert.deepEqual(await app.page.evaluate(() => window.__unexpectedCommands), [], label + ': неочікувані IPC-команди');
  await app.ctx.close();
};
const openTab = async page => {
  await page.evaluate(() => go('advisor'));
  await page.waitForSelector('#advIn', {state: 'visible'});
};
/* Запит без conv — єдиного, що відрізняється між двома апками. */
const bytes = r => { const {conv: _, ...rest} = r.req; return r.kind + ' ' + JSON.stringify(rest); };

try {
  // ── 1–2. той самий запит байт у байт; назв клієнтів у хмарному запиті немає ──
  for (const prov of ['cc', 'api', 'local']) {
    for (const chat of [null, {cc: 'advcc1', api: 'advapi1', local: 'advloc1'}[prov]]) {
      const label = `${prov} ${chat ? 'продовження' : 'нова'}`;
      const mac = await open();
      await openTab(mac.page);
      await mac.page.waitForFunction(() => ADV.hist === 'ok' && ADV.ccModels);
      if (chat) await mac.page.click(`[data-advopen="${chat}"]`);
      else await mac.page.evaluate(p => { ADV.prov = p; advShow(); }, prov);
      await mac.page.fill('#advIn', Q);
      await mac.page.click('#advSend');
      const [a] = await reqs(mac.page, 1);
      const ph = await open();
      await ph.page.evaluate(p => { ADV.prov = p; }, prov);
      const {n} = await ask(ph.page, {chat});
      const [b] = await reqs(ph.page, 1);
      assert.equal(a.kind, prov, label);
      assert.equal(bytes(b), bytes(a), label + ': запит із телефона не той самий');
      if (prov === 'local') assert.ok(JSON.stringify(b.req).includes('Альфа'), label + ': локальній — справжні назви');
      else assert.ok(!JSON.stringify(b.req).includes('Альфа'), label + ': назва клієнта в запиті');
      if (prov === 'cc') assert.deepEqual([b.req.effort, b.req.session], ['high', chat ? 'sess-1' : undefined], label);
      const alias = prov === 'local' ? CLIENT : await ph.page.evaluate(c => groshiPseudo.alias('client', c), CLIENT);
      await emit(ph.page, 'text', 'Платила ' + alias + '.');
      const s = await state(ph.page, n, s => !!s.text);
      assert.ok(s.text.includes('Альфа'), label + ': телефонові — справжні назви: ' + s.text);
      if (prov !== 'local') assert.ok(!s.text.includes(alias), label + ': псевдонім доїхав на телефон');
      await clean(mac, label);
      await clean(ph, label);
    }
  }

  // ── вибір із телефона: той самий запит, що з кнопки після такого самого вибору на Mac ──
  for (const [prov, chat, pick, set, want] of [
    ['cc', null, {model: 'default', effort: 'low'}, {advisorModel: null, advisorEffort: 'low'}, [undefined, 'low']],
    ['cc', 'advcc1', {model: 'sonnet', effort: 'default'}, {advisorModel: 'sonnet', advisorEffort: null}, ['sonnet', undefined]],
    // Рівень як на Mac («високий»), але Haiku рівнів не має: з --effort claude відмовив би.
    ['cc', null, {model: 'haiku'}, {advisorModel: 'haiku', advisorEffort: null}, ['haiku', undefined]],
    ['cc', null, {effort: 'medium'}, {advisorModel: 'sonnet', advisorEffort: 'medium'}, ['sonnet', 'medium']],
    ['api', null, {model: 'claude-haiku-5-5', effort: 'max'}, {advisorApiModel: 'claude-haiku-5-5', advisorApiEffort: 'max'}, ['claude-haiku-5-5', 'max']],
    ['api', 'advapi1', {effort: 'low'}, {advisorApiEffort: 'low'}, ['claude-sonnet-5-5', 'low']],
    ['local', null, {model: 'model-b'}, {advisorLocalModel: 'model-b'}, ['model-b', undefined]],
  ]) {
    const label = `${prov} ${JSON.stringify(pick)}`;
    const mac = await open({state: {...STATE, ...set}}), ph = await open();
    await openTab(mac.page);
    await mac.page.waitForFunction(() => ADV.hist === 'ok' && ADV.ccModels);
    if (chat) await mac.page.click(`[data-advopen="${chat}"]`);
    else await mac.page.evaluate(p => { ADV.prov = p; advShow(); }, prov);
    await mac.page.fill('#advIn', Q);
    await mac.page.click('#advSend');
    const [a] = await reqs(mac.page, 1);
    await ph.page.evaluate(p => { ADV.prov = p; return Promise.all([advCcModelsRefresh(), advLocalRefresh()]); }, prov);
    const chosen = () => ph.page.evaluate(() => ['advisorModel', 'advisorEffort', 'advisorApiModel', 'advisorApiEffort',
      'advisorLocalModel'].map(k => store.get(k, null)));
    const before = await chosen();
    const {n} = await ask(ph.page, {chat, ...pick});
    const [b] = await reqs(ph.page, 1);
    assert.equal(bytes(b), bytes(a), label + ': запит не той, що після такого вибору на Mac');
    assert.deepEqual([b.req.model, b.req.effort], want, label);
    assert.deepEqual(await chosen(), before, label + ': телефон змінив налаштування Mac');
    await emit(ph.page, 'text', 'Так.');
    await emit(ph.page, 'done');
    await state(ph.page, n, s => s.end === 'done');
    const at = await ph.page.evaluate(() => { const m = ADV.convs[0].msgs.at(-1); return [m.model, m.effort]; });
    if (!chat) assert.deepEqual(at, [want[0] || '', want[1]], label + ': підпис відповіді');
    await clean(mac, label);
    await clean(ph, label);
  }

  // ── вибране, якого на Mac уже немає; список ще невідомий ──
  {
    const app = await open();
    const {page} = app;
    const gone = 'Моделі на Mac змінилися. Оновіть дані й виберіть модель ще раз';
    const refused = async (opts, label) => {
      const s = await state(page, (await ask(page, opts)).n, s => !!s.end);
      assert.deepEqual([s.end, s.why], ['refused', gone], label);
    };
    await page.evaluate(() => Promise.all([advCcModelsRefresh(), advLocalRefresh()]));
    await refused({model: 'opus'}, 'немає моделі');
    await refused({model: 'haiku', effort: 'low'}, 'рівня в моделі немає');
    await refused({effort: 'max'}, 'рівня немає в моделі Mac');
    await refused({chat: 'advloc1', model: 'model-c'}, 'локальна');
    await refused({chat: 'advloc1', effort: 'low'}, 'у локальної рівнів немає');
    await refused({chat: 'advapi1', effort: 'default'}, 'API без рівня не буває');
    const other = await state(page, (await ask(page, {chat: 'advapi1', model: 'claude-opus-5-6'})).n, s => !!s.end);
    assert.deepEqual([other.end, other.why], ['refused', 'У цій розмові модель уже не змінити. Почніть нову розмову'], 'інша модель у розмові API');
    assert.equal(await reqCount(page), 0, 'відхилене запустилось');
    await page.evaluate(() => { ADV.ccModels = null; });
    await ask(page, {model: 'opus', effort: 'max'});
    const [r] = await reqs(page, 1);
    assert.deepEqual([r.req.model, r.req.effort], ['opus', 'max'], 'без списку вирішує сам claude');
    await emit(page, 'done');
    await settle(page);
    // Та сама модель у розмові API — не заміна: телефон ще не знає, що вона вже прибита.
    await ask(page, {chat: 'advapi1', model: 'claude-sonnet-5-5'});
    assert.equal((await reqs(page, 2))[1].req.model, 'claude-sonnet-5-5');
    await clean(app, 'вибір, якого вже немає');
  }

  // ── що телефон може вибрати: рівно те, що випадайки вкладки ──
  {
    const app = await open();
    const {page} = app;
    const offers = () => page.evaluate(async () => (await phoneData()).advisor.choices);
    assert.deepEqual((await offers()).map(c => c.by), ['api', 'local'], 'списку Claude ще немає');
    await settle(page);
    assert.equal(await page.evaluate(() => window.__lists), 0, 'питання вимкнені, а claude запущено');
    await page.evaluate(() => { Object.assign(window.__phone.status, {on: true, ask: true}); });
    await offers();
    await page.waitForFunction(() => ADV.ccModels, null, {timeout: 8000});
    assert.deepEqual((await offers()).map(c => c.by), ['cc', 'api', 'local']);
    await settle(page);
    assert.equal(await page.evaluate(() => window.__lists), 1, 'список береться раз');
    // Невдачу повторюємо, але не з кожним знімком.
    await page.evaluate(() => { ADV.ccModels = null; window.__DESK__.advisorCcModels = async () => { window.__lists++; throw new Error('ні'); }; });
    const tries = async () => { await offers(); await settle(page); await offers(); await settle(page); return page.evaluate(() => window.__lists); };
    assert.equal(await tries(), 1);
    await page.evaluate(() => { ADV.ccAt -= 11 * 6e4; });
    assert.equal(await tries(), 2);
    // Невдача для телефона не забирає спроби у вкладки на Mac.
    await openTab(page);
    await page.waitForFunction(() => window.__lists === 3, null, {timeout: 8000});
    // Доступ вимкнено — дозвіл на питання лишається, а claude запускати нема для кого.
    await page.evaluate(() => { ADV.ccAt = 0; window.__phone.status.on = false; });
    assert.equal(await tries(), 3);
    await clean(app, 'список для телефона');
  }
  // Непридатна назва моделі не має лишити телефон без усього знімка.
  {
    const app = await open();
    const {page} = app;
    const local = items => page.evaluate(async l => { ADV.lmItems = l.map(k => ({key: k, label: k}));
      const c = (await phoneData()).advisor.choices.find(x => x.by === 'local'); return c ? c.models.map(m => m.id) : null; }, items);
    assert.deepEqual(await local(['model-a', '', 'х'.repeat(101), 'a'.repeat(200), 'б\u0007', '\u202eв', 'шлях/до моделі.gguf']),
      ['model-a', 'a'.repeat(200), 'шлях/до моделі.gguf']);
    await page.evaluate(() => store.set('advisorLocalModel', 'х'.repeat(101)));
    assert.equal(await local(['model-a']), null, 'вибрана на Mac непридатна');
    await clean(app, 'непридатні назви моделей');
  }
  for (const [prov, state] of [['cc', {}], ['cc', {advisorModel: 'haiku', advisorEffort: null}], ['cc', {advisorModel: null, advisorEffort: null}],
    ['api', {}], ['api', {advisorApiModel: 'claude-old-1', advisorApiEffort: 'max'}], ['local', {}], ['local', {advisorLocalModel: 'зниклa'}]]) {
    const label = 'випадайки: ' + prov + ' ' + JSON.stringify(state);
    const app = await open({state: {...STATE, ...state}});
    const {page} = app;
    await openTab(page);
    await page.waitForFunction(() => ADV.hist === 'ok' && ADV.ccModels);
    await page.evaluate(p => { ADV.prov = p; advShow(); return p === 'local' ? advLocalRefresh() : null; }, prov);
    const got = await page.evaluate(async () => (await phoneData()).advisor);
    const offer = got.choices.find(c => c.by === got.by);
    const ui = await page.evaluate(() => {
      const list = id => [...el(id).options].map(o => o.value || 'default');
      return {models: list('advQModel'), names: [...el('advQModel').options].map(o => o.textContent), model: el('advQModel').value || 'default',
        efforts: el('advQEffortW').hidden ? [] : list('advQEffort'), effort: el('advQEffortW').hidden ? 'default' : el('advQEffort').value || 'default'};
    });
    assert.deepEqual({models: offer.models.map(m => m.id), names: offer.models.map(m => m.name), model: offer.model,
      efforts: offer.models.find(m => m.id === offer.model).efforts, effort: offer.effort}, ui, label);
    await clean(app, label);
  }

  // ── 3–4. вкладку не відкривали; повтор номера; перезапуск сторінки ──
  let saved;
  const ids = {};
  {
    const app = await open();
    const {page} = app;
    assert.equal(await page.evaluate(() => window.__probes + window.__histReads), 0, 'без питання claude не запускаємо');
    const q = await ask(page);
    ids.done = q.id;
    await reqs(page, 1);
    const first = await state(page, q.n);
    assert.deepEqual(Object.keys(first).sort(), ['chat', 'end', 'looks', 'n', 'text', 'why']);
    assert.deepEqual([first.text, first.looks, first.end, first.why], ['', null, null, null]);
    assert.ok(first.chat);
    assert.deepEqual(await page.evaluate(() => [S.tab, ADV.cur]), ['overview', null], 'вкладку й відкриту розмову не чіпаємо');
    await emit(page, 'tool', 'mcp__groshi__transactions: вересень');
    assert.equal((await state(page, q.n, s => !!s.looks)).looks, 'операції: вересень');
    await emit(page, 'text', 'Усього ');
    assert.deepEqual([(await state(page, q.n, s => s.text)).text, (await last(page, q.n)).looks], ['Усього ', null]);

    // повтор під час відповіді: лише новий n і поточний стан
    const again = await ask(page, {id: q.id});
    assert.deepEqual((await state(page, again.n)), {n: again.n, chat: first.chat, text: 'Усього ', looks: null, end: null, why: null});
    await settle(page);
    assert.equal(await reqCount(page), 1, 'повтор номера запустив вдруге');
    await emit(page, 'text', 'багато.');
    await emit(page, 'done');
    const end = await state(page, again.n, s => !!s.end);
    assert.deepEqual([end.text, end.end, end.why], ['Усього багато.', 'done', null]);
    const sets = await page.evaluate(() => window.__sets);
    assert.deepEqual(sets.at(-1).map(c => c.id).slice(1), ['advcc1', 'advapi1', 'advloc1'], 'стара історія не ціла');
    assert.equal(sets.at(-1).length, 4);
    assert.ok(sets.every(s => s.length === 4), 'збереження без старих розмов затерло б файл');
    assert.equal(sets.at(-1)[0].msgs[0].ask, q.id);
    assert.equal(await page.evaluate(() => window.__stops), 1, 'стартовий advisorStop — один');

    // помилка й «стоп» — щоб перевірити стани після перезапуску
    const bad = await ask(page, {text: 'збій'});
    ids.failed = bad.id;
    await reqs(page, 2);
    await emit(page, 'error', 'Збій Claude');
    assert.deepEqual([(await state(page, bad.n, s => !!s.end)).end, (await last(page, bad.n)).why], ['failed', 'Збій Claude']);
    const halt = await ask(page, {text: 'довге'});
    ids.stopped = halt.id;
    await reqs(page, 3);
    await emit(page, 'text', 'почав');
    await stop(page, halt.id);
    const st = await state(page, halt.n, s => !!s.end);
    assert.deepEqual([st.end, st.text, st.why], ['stopped', 'почав', null]);
    assert.equal(await page.evaluate(() => window.__stops), 2, '«стоп» не дійшов до Rust');

    // повтор після відповіді — зі збереженого
    for (const [id, want] of [[ids.done, 'done'], [ids.failed, 'failed'], [ids.stopped, 'stopped']]) {
      const r = await ask(page, {id, text: 'інше'});
      assert.equal((await state(page, r.n)).end, want);
    }
    await settle(page);
    assert.equal(await reqCount(page), 3);

    // відкрита вперше вкладка після питань із телефона працює як завжди
    await openTab(page);
    assert.match(await page.locator('#advList').innerText(), /з iPhone/);
    assert.equal(await page.evaluate(() => window.__stops), 2, 'відкриття вкладки не перезапускає Порадника');
    saved = await page.evaluate(() => window.__sets.at(-1));
    await clean(app, 'вкладку не відкривали');
  }
  {
    const app = await open({hist: saved});
    const {page} = app;
    for (const [id, want, text, why] of [[ids.done, 'done', 'Усього багато.', null],
      [ids.failed, 'failed', '', 'Збій Claude'], [ids.stopped, 'stopped', 'почав', null]]) {
      const r = await ask(page, {id});
      const s = await state(page, r.n);
      assert.deepEqual([s.end, s.text, s.why], [want, text, why], 'після перезапуску: ' + want);
    }
    assert.equal(await reqCount(page), 0, 'після перезапуску повтор запустив відповідь');
    await clean(app, 'перезапуск');
  }

  // ── 5. відмови словами; друга подія; одна подія двічі ──
  {
    const app = await open();
    const {page} = app;
    const refused = async (opts, why, label) => {
      const before = await reqCount(page);
      const r = await ask(page, opts);
      const s = await state(page, r.n, s => !!s.end);
      assert.deepEqual([s.end, s.why, s.text], ['refused', why, ''], label);
      assert.equal(await reqCount(page), before, label + ': запит пішов');
    };
    await refused({chat: 'advgone'}, 'Цієї розмови на Mac уже немає', 'немає розмови');
    await page.evaluate(() => store.set('privacyServices', {advisor: false}));
    await refused({}, 'Порадник у хмарі вимкнено', 'хмара');
    await page.evaluate(() => { store.set('privacyServices', {advisor: true}); ADV.prov = 'local'; store.del('advisorLocalModel'); ADV.lmItems = []; });
    await page.evaluate(() => { window.__DESK__.advisorLmsModels = async () => []; window.__DESK__.advisorLocalModels = async () => []; });
    await refused({}, 'Оберіть модель у налаштуваннях Порадника', 'локальна без моделі');
    await page.evaluate(() => { ADV.prov = 'api'; ADV.keyHas = false; });
    await refused({}, 'Спершу збережіть ключ API у налаштуваннях Порадника', 'без ключа');
    // нова розмова бере ADV.prov, а не спосіб відкритої
    await page.evaluate(() => { ADV.prov = 'cc'; ADV.cur = 'advloc1'; window.__P = window.groshiPseudo; window.groshiPseudo = null; });
    await refused({}, 'Знеособлювач не завантажено — питання не надіслано', 'без знеособлювача');
    await page.evaluate(() => { window.groshiPseudo = window.__P; window.__dig = advDigest; advDigest = () => { throw new Error('штучний збій'); }; });
    await refused({}, 'Не вдалось скласти зведення: штучний збій', 'зведення');
    await page.evaluate(() => { advDigest = window.__dig; ADV.auRun = true; });
    await refused({}, 'Mac саме оновлює Claude Code. Спробуйте за хвилину', 'оновлення');
    await page.evaluate(() => { ADV.auRun = false; });

    // дві події підряд і повтор у тому самому такті
    const [x, y] = [hex(), hex()];
    await page.evaluate(([x, y]) => {
      const send = (id, n) => window.__listeners['phone-ask']({payload: {n, id, chat: null, text: 'двічі'}});
      send(x, 9001); send(y, 9002); send(x, 9003);
    }, [x, y]);
    await state(page, 9002, s => s.end === 'refused');
    assert.equal((await last(page, 9002)).why, 'Порадник саме відповідає на інше питання');
    await settle(page);
    assert.equal(await reqCount(page), 1, 'друга подія дала другий запуск');
    assert.equal((await reqs(page, 1))[0].kind, 'cc', 'спосіб нової розмови — ADV.prov');
    assert.equal(await page.evaluate(() => ADV.stream.ask.n), 9003, 'повтор не оновив n');
    await emit(page, 'text', 'ок'); await emit(page, 'done');
    await state(page, 9003, s => s.end === 'done');

    // відповідає Mac — телефон чує «зайнято», а `null` і чужий id його не зупиняють
    await openTab(page);
    await page.click('#advNew');
    await page.fill('#advIn', 'з Mac');
    await page.click('#advSend');
    await reqs(page, 2);
    await refused({}, 'Порадник саме відповідає на інше питання', 'відповідає Mac');
    const stops = await page.evaluate(() => window.__stops);
    await stop(page, null);
    await stop(page, x);
    await settle(page);
    assert.deepEqual(await page.evaluate(() => [window.__stops, !!ADV.stream, el('advStop').hidden]), [stops, true, false],
      '«стоп» з телефона зупинив питання з Mac');
    await emit(page, 'done');

    // ── 6. стоп: null зупиняє питання з телефона; стоп до запуску ──
    const q = await ask(page);
    await reqs(page, 3);
    await stop(page, null);
    assert.equal((await state(page, q.n, s => !!s.end)).end, 'stopped');
    assert.equal(await page.evaluate(() => window.__stops), stops + 1);
    await emit(page, 'done');
    await page.waitForFunction(() => !ADV.drain);
    for (const byId of [true, false]) {
      const id = hex(), n = ++N;
      await page.evaluate(([id, n, byId]) => {
        window.__listeners['phone-ask']({payload: {n, id, chat: null, text: 'не встигло'}});
        window.__listeners['phone-ask-stop']({payload: {id: byId ? id : null}});
      }, [id, n, byId]);
      assert.equal((await state(page, n, s => !!s.end)).end, 'stopped');
    }
    await settle(page);
    assert.equal(await reqCount(page), 3, 'зупинене до запуску запустилось');
    await clean(app, 'відмови');
  }

  // ── 7. вигляд Mac: відкрита розмова не чіпається; відкрита відповідана росте ──
  {
    const long = conv('advlong', 'cc', {msgs: Array.from({length: 40}, (_, i) =>
      said(i % 2 ? 'assistant' : 'user', 'рядок ' + i + ' '.concat('довгого тексту '.repeat(8)), i % 2 ? {prov: 'cc', model: '', tools: []} : {}))});
    const app = await open({hist: [long, ...history()]});
    const {page} = app;
    await openTab(page);
    await page.click('[data-advopen="advlong"]');
    await page.fill('#advIn', 'набране не губиться');
    await page.evaluate(() => { el('advMsgs').scrollTop = 7; });
    const look = () => page.evaluate(() => ({
      rects: ['#tab-advisor .advhead', '#advIn', '#advListCard'].map(s => {
        const b = document.querySelector(s).getBoundingClientRect();
        return [b.x, b.y, b.width, b.height].map(v => Math.round(v * 10) / 10); }),
      cur: ADV.cur, typed: el('advIn').value, top: el('advMsgs').scrollTop, msgs: el('advMsgs').children.length}));
    const before = await look();
    const q = await ask(page, {chat: 'advcc1'});
    await reqs(page, 1);
    await emit(page, 'tool', 'money_flow');
    await emit(page, 'text', 'перша частина ');
    await state(page, q.n, s => !!s.text);
    assert.deepEqual(await look(), before, 'Mac смикнувся чи переключився');
    const ui = () => page.evaluate(() => ({stop: !el('advStop').hidden, send: !el('advSend').hidden, off: el('advSend').disabled,
      tip: el('advSend').parentNode.dataset.tip || ''}));
    assert.deepEqual(await ui(), {stop: false, send: true, off: true, tip: 'Порадник відповідає на питання з iPhone'});
    assert.match(await page.locator('[data-advopen="advcc1"]').innerText(), / · з iPhone · 4 повідомлень/);

    // відповідану розмову видалити не можна
    await page.click('[data-advdel="advcc1"]');
    await settle(page);
    assert.ok(await page.evaluate(() => el('modal').hidden), 'запропоновано видалити розмову посеред відповіді');

    await page.click('[data-advopen="advcc1"]');
    const body = () => page.locator('#advMsgs .advmsg.bot').last().innerText();
    assert.match(await body(), /перша частина/);
    assert.match(await body(), /дивлюсь: доходи й витрати/);
    assert.deepEqual(await ui(), {stop: true, send: false, off: true, tip: ''});
    await emit(page, 'text', 'друга частина');
    await page.waitForFunction(() => el('advMsgs').innerText.includes('перша частина друга частина'));
    // назад у іншу — і знову сюди: вузол новий, текст той самий
    await page.click('[data-advopen="advlong"]');
    await emit(page, 'text', ' і третя');
    assert.deepEqual([(await ui()).stop, (await look()).msgs], [false, 40]);
    await page.click('[data-advopen="advcc1"]');
    assert.match(await body(), /перша частина друга частина і третя/);
    await emit(page, 'done');
    await state(page, q.n, s => s.end === 'done');
    assert.equal(await page.locator('#advMsgs .advmsg.bot').last().locator('.advcap').isVisible(), true);
    assert.deepEqual(await ui(), {stop: false, send: true, off: false, tip: ''});

    // відкрита на момент питання — дописується наживо, «Стоп» працює кнопкою
    const w = await ask(page, {chat: 'advcc1', text: 'наживо'});
    await reqs(page, 2);
    await emit(page, 'text', 'видно одразу');
    await page.waitForFunction(() => el('advMsgs').innerText.includes('видно одразу'));
    assert.equal(await page.evaluate(() => el('advIn').value), 'набране не губиться');
    await page.click('#advStop');
    assert.equal((await state(page, w.n, s => !!s.end)).end, 'stopped');
    await clean(app, 'вигляд');
  }

  // ── 8. стан іде без requestAnimationFrame; виклики строго по одному ──
  {
    const app = await open();
    const {page} = app;
    await page.evaluate(() => { window.requestAnimationFrame = () => 0; });
    const q = await ask(page);
    await reqs(page, 1);
    await emit(page, 'text', 'без кадрів');
    assert.equal((await state(page, q.n, s => !!s.text)).text, 'без кадрів');
    await emit(page, 'done');
    await state(page, q.n, s => s.end === 'done');

    await page.evaluate(() => {
      const D = window.__DESK__, real = D.phoneAskState;
      window.__slow = {now: 0, max: 0, got: [], fail: false};
      D.phoneAskState = async s => {
        const w = window.__slow; w.now++; w.max = Math.max(w.max, w.now); w.got.push(s);
        await new Promise(r => setTimeout(r, 60));
        w.now--;
        if (w.fail) throw new Error('Rust не памʼятає');
        return real(s);
      };
    });
    const r = await ask(page);
    await reqs(page, 2);
    const words = Array.from({length: 50}, (_, i) => 'с' + i + ' ');
    await page.evaluate(words => { for (const w of words) window.__emit('text', w); window.__emit('done'); }, words);
    await page.waitForFunction(() => window.__slow.got.at(-1).end === 'done' && !window.__slow.now);
    const w = await page.evaluate(() => window.__slow);
    assert.equal(w.max, 1, 'виклики йшли паралельно');
    assert.equal(w.got[0].text, '', 'перший стан — порожній');
    assert.ok(w.got.length <= 3, 'проміжні стани не злиплися: ' + w.got.length);
    assert.equal(w.got.at(-1).text, words.join(''));
    assert.equal(w.got.filter(s => s.end).length, 1);
    assert.equal(w.got.at(-1).n, r.n);

    // помилка виклику: про це n мовчимо, а відповідь дописується
    await page.evaluate(() => { window.__slow.got = []; window.__slow.fail = true; });
    await ask(page);
    await reqs(page, 3);
    await page.waitForTimeout(150);
    await emit(page, 'text', 'телефон пішов');
    await emit(page, 'done');
    await page.waitForTimeout(150);
    assert.equal(await page.evaluate(() => window.__slow.got.length), 1);
    assert.equal(await page.evaluate(() => window.__sets.at(-1)[0].msgs[1].text), 'телефон пішов');
    await clean(app, 'без кадрів і по одному');
  }

  // ── 9. історія не прочиталась ──
  {
    const app = await open({histFail: true});
    const {page} = app;
    for (let i = 0; i < 2; i++) {
      const q = await ask(page);
      const s = await state(page, q.n, s => !!s.end);
      assert.deepEqual([s.end, s.why], ['refused', 'Не вдалося прочитати розмови на Mac']);
    }
    const a = await page.evaluate(() => phoneAdvisor(Math.floor(Date.now() / 1000), () => null));
    assert.deepEqual([a.chats, a.blocked], [[], 'Не вдалося прочитати розмови на Mac']);
    assert.deepEqual(await page.evaluate(() => [window.__reqs.length, window.__sets.length, window.__histReads]), [0, 0, 1]);
    await clean(app, 'історія не прочиталась');
  }

  // ── 10. `advisor` у знімку ──
  {
    const soon = Math.floor(Date.now() / 1000) + 3600;
    const hist = [...history(), conv('advbad', 'cc', {created: 5}), conv('не id', 'cc')];
    const app = await open({hist, state: {...STATE, advisorLimits: {cc: {
      five_hour: {status: 'rejected', utilization: 1, resets_at: soon, at: Date.now()},
      seven_day: {status: 'allowed_warning', utilization: 0.81, resets_at: soon + 86400, at: Date.now()},
      seven_day_opus: {status: 'allowed', utilization: null, resets_at: null, at: Date.now()}}}}});
    const {page} = app;
    const snap = async () => (await page.evaluate(() => phoneData()));
    const all = await snap();
    assert.ok(all.advisor, 'немає advisor: ' + JSON.stringify(all).slice(0, 200));
    assert.ok(!('can_ask' in all), 'can_ask ставить не вебвʼю');
    const a = all.advisor;
    const keys = o => Object.keys(o).sort();
    assert.deepEqual(keys(a), ['blocked', 'by', 'chats', 'choices', 'hidden', 'limits', 'older', 'suggest', 'who']);
    assert.deepEqual([a.who, a.hidden, a.blocked, a.older, a.by], ['Claude Code · sonnet', true, null, 0, 'cc']);
    assert.deepEqual(a.suggest.map(s => keys(s)), [['text', 'title'], ['text', 'title'], ['text', 'title']]);
    assert.deepEqual(a.limits.map(l => [keys(l), l.alarm, l.until]),
      [[['alarm', 'text', 'until'], true, soon], [['alarm', 'text', 'until'], true, soon + 86400]]);
    await openTab(page);
    const chips = await page.locator('#advLim .tag').allTextContents();
    assert.deepEqual(a.limits.map(l => l.text), chips, 'ліміти знімка не збігаються з чипами');
    assert.deepEqual(a.chats.map(c => c.id), ['advcc1', 'advapi1', 'advloc1', 'advbad']);
    for (const c of a.chats) {
      assert.deepEqual(keys(c), ['at', 'by', 'hidden', 'id', 'live', 'model', 'msgs', 'phone', 'title', 'who']);
      const h = hist.find(x => x.id === c.id);
      assert.deepEqual([c.title, c.live, c.phone, c.msgs.map(m => [m.mine, m.text])],
        [h.title, null, false, h.msgs.map(m => [m.role === 'user', m.text])]);
      for (const m of c.msgs) assert.deepEqual([keys(m), m.part], [['error', 'mine', 'note', 'part', 'text'], false]);
    }
    assert.equal(a.chats[0].at, Math.floor(hist[0].created / 1000));
    assert.equal(a.chats[3].at, all.made_at, 'негодяща дата — made_at');
    assert.deepEqual(a.chats.map(c => c.who), ['Claude Code · sonnet', 'API · claude-sonnet-5-5', 'LM Studio · model-a', 'Claude Code · sonnet']);
    assert.deepEqual(a.chats.map(c => c.hidden), [true, true, false, true]);
    assert.deepEqual(a.chats.map(c => [c.by, c.model]), [['cc', null], ['api', 'claude-sonnet-5-5'], ['local', null], ['cc', null]]);
    assert.deepEqual(a.chats[0].msgs.map(m => [m.note, m.error]), [[null, null], ['Claude Code · sonnet', null]]);

    const q = await ask(page, {chat: 'advcc1'});
    await reqs(page, 1);
    let live = (await snap()).advisor.chats[0];
    assert.deepEqual([live.live, live.phone, live.msgs.at(-1).text, live.msgs.length], [q.id, true, '', 4]);
    await emit(page, 'error', 'Збій');
    live = (await snap()).advisor.chats[0];
    assert.deepEqual([live.live, live.msgs.at(-1).error], [null, 'Збій']);
    assert.equal(live.msgs.at(-1).part, true, 'після збою хвіст відповіді йде як цілий');

    // Недописане позначене від першої літери; знімає позначку лише успішний кінець.
    const tail = async () => { const m = (await snap()).advisor.chats[0].msgs.at(-1); return [m.text, m.part]; };
    await ask(page, {chat: 'advcc1'});
    await reqs(page, 2);
    await emit(page, 'text', 'на картку 4111 11');
    assert.deepEqual(await tail(), ['на картку 4111 11', true]);
    await emit(page, 'done');
    assert.deepEqual(await tail(), ['на картку 4111 11', false]);
    // «Стоп» на Mac посеред відповіді на питання з Mac — так само.
    await page.click('[data-advopen="advcc1"]');
    await page.fill('#advIn', 'з Mac');
    await page.click('#advSend');
    await reqs(page, 3);
    await emit(page, 'text', 'рахунок UA12 34');
    assert.deepEqual(await tail(), ['рахунок UA12 34', true], 'відповідь, розпочата на Mac');
    await page.click('#advStop');
    assert.deepEqual(await tail(), ['рахунок UA12 34', true], 'зупинене на Mac');
    await emit(page, 'done');
    await page.waitForFunction(() => !ADV.drain);

    // Назва на Mac коротка, а телефонові йде все питання: маска має бачити номер цілим.
    const card = 'Чи прийшов учора платіж на картку мою 4111 1111 1111 1112 від клієнта?';
    await ask(page, {text: card});
    await reqs(page, 4);
    assert.equal((await snap()).advisor.chats[0].title, card);
    assert.equal(await page.evaluate(() => ADV.convs[0].title), card.slice(0, 48));
    await emit(page, 'done');
    // Емодзі на межі 48-го знака не ріжемо навпіл: Rust такого JSON не прочитав би.
    const smile = 'а'.repeat(47) + '🙂 і далі';
    await ask(page, {text: smile});
    await reqs(page, 5);
    await emit(page, 'done');
    assert.equal(await page.evaluate(() => ADV.convs[0].title), 'а'.repeat(47) + '🙂');
    await page.evaluate(() => {
      TX[0].comment = 'обрізане \ud83d'; TX[1].comment = 'ціле 🙂 \\ud83d';
      window.__phoneAnswers = [];
      window.__listeners['phone-pull']({payload: {n: 77}});
    });
    await page.waitForFunction(() => window.__phoneAnswers.length, null, {timeout: 8000});
    const broken = (await page.evaluate(() => window.__phoneAnswers))[0].json;
    assert.ok(!/[^\\]\\ud83d/.test(broken) && broken.includes('обрізане \\ufffd'), 'половина емодзі дійшла до Rust');
    assert.ok(JSON.parse(broken).ops.some(o => Object.values(o).includes('ціле 🙂 \\ud83d')), 'ціле емодзі зіпсовано');

    await page.evaluate(() => { ADV.prov = 'local'; });
    const loc = (await snap()).advisor;
    assert.deepEqual([loc.who, loc.hidden, loc.limits], ['LM Studio · model-a', false, []]);
    await clean(app, 'знімок');
  }
  {
    const ctx = await browser.newContext({viewport: {width: 1400, height: 900}});
    const page = await ctx.newPage();
    await page.goto(pathToFileURL(path.join(root, '.test-artifacts', 'synthetic_app.html')).href);
    await page.waitForFunction(() => typeof window.go === 'function');
    assert.equal(await page.evaluate(() => phoneAdvisor(0, () => null)), null, 'у браузері advisor: null');
    await ctx.close();
  }

  // ── апку закрили посеред відповіді: уривок не видаємо за готове ──
  {
    const [cut, halted] = [hex(), hex()];
    const pair = (id, extra) => [said('user', 'питання', {ask: id}), said('assistant', 'на картку 4111', {prov: 'cc', model: '', tools: [], part: true, ...extra})];
    const app = await open({hist: [conv('advcut', 'cc', {msgs: pair(cut, {})}), conv('advhalt', 'cc', {msgs: pair(halted, {stopped: true})})]});
    const {page} = app;
    const a = await ask(page, {id: cut}), b = await ask(page, {id: halted});
    const [x, y] = [await state(page, a.n, s => !!s.end), await state(page, b.n, s => !!s.end)];
    assert.deepEqual([x.end, x.why, y.end, y.why], ['failed', 'Відповідь перервано', 'stopped', null]);
    const msgs = (await page.evaluate(() => phoneData())).advisor.chats.map(c => c.msgs[1]);
    assert.deepEqual(msgs.map(m => [m.part, m.error]), [[true, 'Відповідь перервано'], [true, null]]);
    await clean(app, 'закрита посеред відповіді');
  }

  // ── 11. перемикач у налаштуваннях ──
  {
    const app = await open();
    const {page} = app;
    const status = patch => page.evaluate(p => { Object.assign(window.__phone.status, p);
      window.__listeners.phone({payload: null}); }, patch);
    const calls = () => page.evaluate(() => window.__phone.calls.filter(c => c.command === 'phone_ask_on').map(c => c.args));
    const sw = page.locator('#phoneAskSw');
    await page.evaluate(() => go2set('phone'));
    await page.locator('#phoneOnSw').waitFor();
    assert.equal(await sw.isVisible(), false, 'без доступу рядка немає');
    await status({on: true, listening: true, paired_at: 1700000000});
    await sw.waitFor({state: 'visible'});
    assert.equal(await sw.isChecked(), false);
    await sw.click();
    await page.waitForFunction(() => window.__phone.status.ask && el('phoneAskSw').checked && !el('phoneAskSw').disabled);
    assert.deepEqual(await calls(), [{on: true, pin: null}]);
    assert.equal(await page.evaluate(() => window.__phone.status.change), false, 'дозволи переплутано');
    await sw.click();
    await page.waitForFunction(() => !window.__phone.status.ask && !el('phoneAskSw').disabled);
    await page.evaluate(() => store.set('pinHash', 'x'));
    await sw.click();
    await page.locator('#modal').waitFor({state: 'visible'});
    await page.fill('#modalI', '4321');
    await page.click('#modalYes');
    await page.waitForFunction(() => window.__phone.status.ask && !el('phoneAskSw').disabled);
    assert.deepEqual((await calls()).at(-1), {on: true, pin: '4321'});
    await sw.click();                                   // вимкнення — без коду
    await page.waitForFunction(() => !window.__phone.status.ask && !el('phoneAskSw').disabled);
    assert.deepEqual((await calls()).at(-1), {on: false, pin: null});
    await page.evaluate(() => store.del('pinHash'));
    await page.fill('#setQ', 'порадникові з телефона');
    assert.ok(await page.locator('#setNav .setit[data-sec="phone"]').isVisible(), 'пошук не знаходить рядок');
    assert.equal(await page.locator('#setNav .setit[data-sec="bank"]').isVisible(), false);
    await page.fill('#setQ', '');
    await status({paired_at: null});
    await sw.waitFor({state: 'hidden'});
    await clean(app, 'перемикач');
  }

  console.log('phone_ask: ok');
} finally {
  await browser.close();
}
