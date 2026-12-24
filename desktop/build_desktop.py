# -*- coding: utf-8 -*-
"""Складання десктопної версії.

Відмінності від браузерної:
  · дані не вшиваються у файл, а читаються з диска під час запуску;
  · store пише в state.json, а не в localStorage;
  · зʼявляється екран Monobank у налаштуваннях;
  · сам застосунок стартує ПІСЛЯ того, як дані прийшли, тож головний
    зовнішній app.js завантажується після читання даних;
  · CSP дозволяє лише власні скрипти та локальний IPC.
"""
import io, json, pathlib, re, sys

# Шляхи — від скрипта, щоб збірка працювала з будь-якої робочої теки:
#   repo/app     — браузерний шаблон і його скрипти
#   repo/desktop/dist — куди лягає зібраний index.html
# Шляхи — від скрипта, щоб збірка працювала з будь-якої робочої теки:
#   repo/app     — браузерний шаблон і його скрипти
#   repo/desktop/dist — куди лягає зібраний index.html
ROOT = pathlib.Path(__file__).resolve().parent
SRC = ROOT.parent / 'app'
OUT = ROOT / 'dist'
sys.path.insert(0, str(SRC))
from build_security import script_json, protect_html

tpl = (SRC / 'app.template.html').read_text('utf-8')
mcc = json.loads((SRC / 'mcc_names.json').read_text('utf-8'))

def sub(s, a, b, what):
    assert s.count(a) == 1, f'якір «{what}» знайдено {s.count(a)} разів'
    return s.replace(a, b)

# ── 1. дані з диска ───────────────────────────────────────────────────
tpl = sub(tpl, 'const TX = __DATA__;', 'const TX = window.__BOOT__.tx;', 'TX')
tpl = sub(tpl, 'const META = __META__;', 'const META = window.__BOOT__.meta;', 'META')

# ── 2. store пише у файл ──────────────────────────────────────────────
OLD_STORE = """const mem = {};
const store = {
  get(k, d){ try{ const v = localStorage.getItem(k); return v===null ? (k in mem?mem[k]:d) : JSON.parse(v); }
             catch(e){ return k in mem ? mem[k] : d; } },
  set(k, v){ mem[k]=v; try{ localStorage.setItem(k, JSON.stringify(v)); }catch(e){} },
  del(k){ delete mem[k]; try{ localStorage.removeItem(k); }catch(e){} }
};"""
NEW_STORE = """/* Стан живе у %APPDATA%\\\\Groshi\\\\state.json, а не в localStorage:
   файл видно, його можна покласти в бекап, і він не зникає разом із
   даними сайту. Читання лишається синхронним — увесь стан завантажено
   ще до запуску апки; запис іде на диск із затримкою, бо десятки
   store.set() підряд не мають перетворюватись на десятки записів. */
const mem = Object.assign({}, window.__BOOT__.state);
const _dirty = new Map();
let _flushT = null;
/* Невдалий запис (диск повний, немає прав) раніше губився мовчки: ключ уже
   викинуто з черги. Тепер він лишається в ній — якщо його за цей час не
   змінили, — людина бачить тост, а запис повторюється. */
let _retryT = null, _inflight = 0, _failed = false;
/* На час запису зміни з телефона нові записи чекають: `state_set`, що долетів би
   після `state_apply`, стер би з диска записаний рахунок. */
let _hold = false;
const _pending = new Set();
function _flush(){
  clearTimeout(_flushT); _flushT = null;
  if(_hold) return;                    // черга лишається, її спорожнить storeRelease()
  const batch = [..._dirty]; _dirty.clear();
  _inflight += batch.length;
  /* Усі виклики стартують синхронно: при закритті вікна чекати нема коли. */
  const jobs = batch.map(([k, v])=>{
    let job;
    try{ job = Promise.resolve(v === undefined ? window.__DESK__.stateDel(k) : window.__DESK__.stateSet(k, v)); }
    catch(e){ job = Promise.reject(e); }
    return job.then(()=>{ _inflight--; return null; }, e=>{
      _inflight--;
      if(!_dirty.has(k) && (v === undefined ? !(k in mem) : mem[k] === v)) _dirty.set(k, v);
      return String(e || 'невідома помилка');
    });
  });
  const all = Promise.all(jobs);
  _pending.add(all);
  all.then(errs=>{
    _pending.delete(all);
    const err = errs.find(Boolean);
    if(err){
      _failed = true; appToast('Не вдалося зберегти зміни: ' + err);
      if(!_retryT) _retryT = setTimeout(()=>{ _retryT = null; _flush(); }, 5000);
    } else if(_failed && !_dirty.size && !_inflight){
      _failed = false; appToast('Зміни збережено');
    }
  });
}
/* Дописує все незаписане, чекає всіх розпочатих записів і ставить паузу. false —
   запис не вдається, і зміну з телефона на таку памʼять класти не можна. */
async function storeHold(){
  for(;;){
    if(_dirty.size) _flush();
    if(!_pending.size){ if(_failed) return false; _hold = true; return true; }
    if((await Promise.all([..._pending])).flat().some(Boolean)) return false;
  }
}
function storeRelease(){
  _hold = false;
  if(_dirty.size && !_flushT) _flushT = setTimeout(_flush, 400);
}
const store = {
  get(k, d){ return k in mem ? mem[k] : d; },
  committed(k,v){ mem[k]=v; _dirty.delete(k); },
  set(k, v){ mem[k] = v; _dirty.set(k, v);
             if(!_flushT) _flushT = setTimeout(_flush, 400); },
  del(k){ delete mem[k]; _dirty.set(k, undefined);
          if(!_flushT) _flushT = setTimeout(_flush, 400); }
};
/* Закриття вікна не має ковтати останні 400 мс змін. */
addEventListener('beforeunload', ()=>{ if(_dirty.size) _flush(); });
addEventListener('blur', ()=>{ if(_dirty.size) _flush(); });"""
tpl = sub(tpl, OLD_STORE, NEW_STORE, 'store')

# ── 2b. межі дат перераховуються після синхронізації ──────────────────
OLD_D = """const ALL_DATES = TX.map(t=>t.date).sort();"""
NEW_D = """/* У десктопі операції додаються під час роботи, тож межі періоду не
   константи, а змінні: після синхронізації їх переобчислює bootDates. */
let ALL_DATES = TX.map(t=>t.date).sort();
function bootDates(){
  ALL_DATES = TX.map(t=>t.date).sort();
  DMIN = ALL_DATES[0] || todayISO();
  DMAX = ALL_DATES[ALL_DATES.length-1] || DMIN;
  LASTYM = DMAX.slice(0,7);
}"""
tpl = sub(tpl, OLD_D, NEW_D, 'dates')
tpl = sub(tpl, '''const DMIN = ALL_DATES[0] || TODAY_ISO;
const DMAX = ALL_DATES[ALL_DATES.length-1] || TODAY_ISO;''',
               '''let DMIN = ALL_DATES[0] || TODAY_ISO;
let DMAX = ALL_DATES[ALL_DATES.length-1] || TODAY_ISO;''', 'DMIN/DMAX')
tpl = sub(tpl, 'const LASTYM = DMAX.slice(0,7);', 'let LASTYM = DMAX.slice(0,7);', 'LASTYM')

# ── 3. PWA-манифест у десктопі зайвий ─────────────────────────────────
i = tpl.index("/* PWA: manifest + offline")
j = tpl.index("render();", i)
tpl = tpl[:i] + tpl[j:]

# ── 3b. банер «немає надходжень» — інша причина в десктопі ────────────
i = tpl.index("el('incomeNotice').innerHTML = (incN || !TX.length) ? '' : `")
j = tpl.index("</div>`;", i) + len("</div>`;")
NOTICE = """/* У браузерній версії тут пояснювалось, чому Notion не віддає
     надходжень. Десктоп бере виписку напряму з банку, тож єдина причина
     порожнечі — банк ще не підключено або період без зарахувань.
     Період без зарахувань пояснює сама плитка «Надходження»: окремий
     банер над сторінкою дублював її й займав перший екран. */
  el('incomeNotice').innerHTML = TX.length ? '' : `
    <div class="warnbox">
      <b>Даних ще немає.</b><br>
      Підключіть Monobank у «Налаштування → Банки» — токен читає лише виписку, платежі ним неможливі.
      Перше завантаження бере рік історії; банк віддає один запит на 60 секунд,
      тож це триває приблизно чверть години. Апку можна згорнути в трей.
      <button class="btn pri" id="goMono">Підключити банк</button>
    </div>`;
  const gm = el('goMono'); if(gm) gm.onclick = ()=>go2set('bank');"""
tpl = tpl[:i] + NOTICE + tpl[j:]

# ── 3c. «перегляд на телефоні» в десктопі не потрібен ─────────────────
# Це був інструмент для браузерної версії — подивитись, як апка виглядає
# на телефоні. У власному вікні застосунку сенсу в ньому немає.
tpl = sub(tpl, "if(!INNER && innerWidth >= 860){\n  const btn = el('phoneBtn'); btn.hidden = false;",
          "if(false){\n  const btn = el('phoneBtn'); btn.hidden = false;", 'phone off')
# сам елемент лишається в розмітці (його читає phRender), але назавжди прихований;
# досить атрибута hidden — глобальне [hidden]{display:none !important} шаблону
# перебиває будь-який display, тож інлайнового display:none не треба
tpl = sub(tpl, 'id="phoneBtn" aria-label="Перегляд на телефоні" data-tip="Перегляд на телефоні" data-key="P" hidden',
          'id="phoneBtn" aria-hidden="true" hidden', 'phone btn')

# ── 3d. картка «Рахунки» на Огляді ───────────────────────────────────
# Баланси приходять із client-info, у браузерній версії їх немає взагалі.
tpl = sub(tpl, '    <div id="ovBalSlot"></div>',
"""    <div class="card" id="balCard" hidden>
    <div class="cardhead" id="balHead">
      <span class="tw-arrow" id="balArrow">▾</span>
      <h2>Рахунки</h2><span class="hint" id="balFx"></span>
      <span class="hint" id="balSum"></span>
    </div>
    <div id="balList"></div>
  </div>""", 'balCard')

# ── 3e. звіт про склеювання Notion + банк ────────────────────────────
# Питання «а чи не подвоїлись у мене витрати» має мати відповідь у самій
# апці, а не в моїх словах.
tpl = sub(tpl, """  el('dataInfo').innerHTML = `Операцій: ${TX.length} · ${DMIN} → ${DMAX}${META.built ? ' · знімок ' + META.built : ''}`;""",
"""  const mg = window.monoMerge || {};
  el('dataInfo').innerHTML = `Усього операцій: ${TX.length} · ${DMIN} → ${DMAX}`
    + (mg.bank ? ` · з банку ${mg.bank}` : '')
    + (mg.kept ? ` · з Notion ${mg.kept}` : '')
    + (mg.dropped ? ` · ${mg.dropped} записів Notion відкинуто як уже покриті банком` : '')
    + (mg.since ? ` · межа ${mg.since}` : '');""", 'dataInfo')

# ── 3f. нагадування: це застосунок, а не сторінка ────────────────────
# У браузері сповіщення живуть, поки відкрита вкладка, — звідси й уся
# та обережна мова. У десктопі їх шле сама оболонка через системний
# центр сповіщень, і апка сидить у треї навіть із закритим вікном.
# Лишати тут «обмеження браузера» означало б брехати користувачу.
tpl = sub(tpl, """      <p class="muted subhint">Сторінка може сповістити лише поки вона відкрита — це обмеження
        браузера, а не налаштування. Щоб нагадування приходили й тоді, коли апку закрито,
        експортуйте підписки в календар: у файлі є правило повтору й будильник за вказану кількість днів.</p>""",
"""      <p class="muted subhint">Сповіщення показує сама апка через центр сповіщень <span data-os="name">Windows</span> —
        вікно для цього відкривати не треба, досить щоб вона сиділа в треї. Експорт у календар лишається
        для телефона: у файлі є правило повтору й будильник за вказану кількість днів.</p>""", 'notif text')

tpl = sub(tpl, """function notifyDue(){
  if(!('Notification' in window) || Notification.permission!=='granted') return;""",
"""function notifyDue(){
  if(!(window.__DESK__ && window.__DESK__.notify)) return;""", 'notifyDue guard')

tpl = sub(tpl, """    new Notification('Списання за підпискою', {
      body: `${s.merchant} — ${money(s.amount)} ${d===0?'сьогодні':d===1?'завтра':'через '+d+' дн.'}`,
      tag: 'sub-'+s.key,
    });""",
"""    window.__DESK__.notify('Списання за підпискою',
      `${s.merchant} — ${money(s.amount)} ${d===0?'сьогодні':d===1?'завтра':'через '+d+' дн.'}`);""",
   'notifyDue body')

tpl = sub(tpl, """async function askNotify(){
  if(!('Notification' in window)){ toastSub('Браузер не підтримує сповіщення'); return; }
  const r = await Notification.requestPermission();
  toastSub(r==='granted' ? 'Сповіщення увімкнено — працюють, поки апка відкрита'
                         : 'Дозвіл не надано. Локальні файли часто блокуються — надійніше експорт у календар.');
  renderSubs();
  if(r==='granted') notifyDue();
}""",
"""async function askNotify(){
  /* Дозволу питає сама оболонка; тут лишається тільки перевірити, що
     він є, і показати, як воно виглядатиме. */
  if(!(window.__DESK__ && window.__DESK__.notify)) return;
  window.__DESK__.notify('Гроші', 'Сповіщення увімкнено — нагадування приходитимуть навіть із закритим вікном.');
  toastSub(`Перевірте центр сповіщень ${IS_MAC ? 'macOS' : 'Windows'} — туди щойно пішло тестове.`);
  renderSubs();
  notifyDue();
}""", 'askNotify')

tpl = sub(tpl, """  const perm = ('Notification' in window) ? Notification.permission : 'unsupported';
  el('subNotifyState').textContent =
    perm==='granted' ? 'сповіщення увімкнено (працюють, поки апку відкрито)'
  : perm==='denied'  ? 'браузер заблокував сповіщення — лишається календар'
  : perm==='unsupported' ? 'браузер не підтримує сповіщення'
  : 'не увімкнено';""",
"""  el('subNotifyState').textContent = 'приходять від апки, поки вона в треї';
  el('subNotify').textContent = 'Перевірити сповіщення';""", 'notif state')

tpl = sub(tpl, """<span class="hint">Зберігається у браузері разом із рештою налаштувань — банк про неї не знає.</span>""",
"""<span class="hint">Зберігається у вашій теці з даними разом із рештою налаштувань — банк про неї не знає.</span>""",
   'note hint')

# ── 4. екран Monobank у налаштуваннях ─────────────────────────────────
# Розмітка — словником екрана «Ще» (.setlead, .setgap, .setfine, .stat…,
# блок «ЕКРАНИ» шаблону); проміжки між картками дає gap #tab-settings,
# тож власних margin-bottom у вставок немає. Стан підключення — крапка
# (.dot.ok / .dot.off) і текст, а не кольорова картка.
MONO_HTML = """  <div class="card">
    <div class="cardhead"><h2>Monobank</h2><span class="hint stat"><span class="dot off" id="monoDot" aria-hidden="true"></span><span id="monoState"></span></span></div>
    <p class="muted setlead">Токен читає лише виписку — платежі ним неможливі.
      Кнопка «Де взяти токен» відкриє <b>api.monobank.ua</b> — там вхід через застосунок Monobank
      і кнопка «Отримати токен». Зберігається <span data-os="ks">у Диспетчері облікових даних Windows</span>, а не у файлі.</p>
    <div class="mfields">
      <label class="mf grow"><span>Токен</span>
        <input id="monoTok" type="password" placeholder="вставте токен" autocomplete="off"></label>
      <label class="mf"><span>&nbsp;</span>
        <button class="btn pri" id="monoSave">Підключити</button></label>
      <label class="mf"><span>&nbsp;</span>
        <button class="btn" id="monoGet">Де взяти токен</button></label>
      <label class="mf"><span>&nbsp;</span>
        <button class="btn" id="monoForget">Забути токен</button></label>
    </div>
    <div id="monoAccs" class="setgap"></div>
    <div class="fieldrow setgap">
      <button class="btn pri" id="monoSync">Оновити</button>
      <button class="btn" id="monoFull">Завантажити історію</button>
      <button class="btn" id="monoStop" hidden>Зупинити</button>
      <span class="muted" id="monoProg"></span>
    </div>
    <p class="muted setfine">Банк віддає один запит на 60 секунд,
      а виписка приходить вікнами по 31 добі — тому історія набирається довго. Спершу приходить
      останній місяць по всіх рахунках, далі глибина; зупинити можна будь-коли, завантажене лишиться.</p>
  </div>
"""
UPD_HTML = """  <div class="sethero" id="updHero">
    <div class="sethico" aria-hidden="true">₴</div>
    <div class="sethw">
      <span class="setbadge" id="updHeroBadge" data-empty><span class="dot" aria-hidden="true"></span><span id="updHeroBadgeT"></span></span>
      <div class="sethv" id="updHeroTitle">Гроші</div>
      <div class="setdm" id="updHeroMeta" role="status"></div>
    </div>
    <button class="btn" id="updHeroBtn">Перевірити</button>
  </div>
  <p class="muted setfoot setnotes" id="updNotes" data-empty></p>
  <div class="setbox">
    <div class="setgcap">Автоматично</div>
    <div class="setgrp">
      <div class="setrow">
        <div class="setrt"><b class="setrn" id="rnUpdAuto">Перевіряти оновлення</b>
          <div class="setrd" id="rdUpdAuto">Раз на добу. Якщо є нова версія, у налаштуваннях з’явиться бейдж.</div></div>
        <button class="sw" id="updAuto" role="switch" aria-pressed="false" aria-labelledby="rnUpdAuto" aria-describedby="rdUpdAuto"></button>
      </div>
    </div>
    <div class="setgcap">Вручну</div>
    <div class="setgrp">
      <div class="setrow">
        <div class="setrt"><b class="setrn">Перевірити зараз</b>
          <div class="setrd" id="updLastTxt"></div></div>
        <div class="setctl"><button class="btn" id="updCheck">Перевірити</button></div>
      </div>
      <div class="setrow">
        <div class="setrt"><b class="setrn">Звідки брати оновлення</b>
          <div class="setrd"><code id="updSrcShow"></code> · репозиторій GitHub, тека (локальна чи мережева) або адреса з <code>latest.json</code></div></div>
        <div class="setctl"><button class="btn" id="updSrcEdit" aria-expanded="false" aria-controls="updSrcBox">Змінити</button></div>
      </div>
      <div class="setrow" id="updSrcBox" hidden>
        <div class="setrt"><label class="setrn" for="updSrc">Репозиторій, тека або адреса</label></div>
        <div class="setctl"><input id="updSrc" class="updsrc" placeholder="github:Amriel/Groshi" autocomplete="off">
          <button class="btn" id="updPick">Обрати теку</button></div>
      </div>
    </div>
    <p class="muted setfoot">Дані, підписки й токени лишаються на місці — оновлюється тільки програма.</p>
  </div>
"""
# «Застосунок» розрізано: автозапуск/синхронізація/тиша — у «Запуск і
# синхронізація» (рядки без картки «Застосунок»), тека з даними — окремим
# блоком у «Дані і бекап». Стан оновлення (autoSyncInfo, autoIbkrInfo,
# autoBinInfo) — опис свого рядка (клас mfval потрібен для крапки збою
# .mfval.bad::before).
RUN_HTML = """  <div class="setbox">
    <div class="setgcap">Запуск</div>
    <div class="setgrp">
      <label class="setrow">
        <div class="setrt"><b class="setrn" id="rnAutoStart">Запускати з <span data-os="name">Windows</span></b>
          <div class="setrd">Апка стартує разом із системою й сидить у треї.</div></div>
        <input type="checkbox" id="autoStart" class="sw" role="switch" aria-labelledby="rnAutoStart">
      </label>
    </div>
    <div class="setgcap">Синхронізація</div>
    <div class="setgrp">
      <div class="setrow">
        <div class="setrt"><b class="setrn">Оновлювати самому</b>
          <div class="setrd mfval" id="autoSyncInfo"></div></div>
        <div class="setctl"><select id="autoSync"></select></div>
      </div>
      <div class="setrow">
        <div class="setrt"><b class="setrn">Брокер IBKR</b>
          <div class="setrd mfval" id="autoIbkrInfo"></div></div>
        <div class="setctl"><select id="autoIbkr"></select></div>
      </div>
      <div class="setrow">
        <div class="setrt"><b class="setrn">Біржа Binance</b>
          <div class="setrd mfval" id="autoBinInfo"></div></div>
        <div class="setctl"><select id="autoBin"></select></div>
      </div>
      <div class="setrow">
        <div class="setrt"><b class="setrn">Нічна тиша з … до …</b>
          <div class="setrd">Уночі банк не смикаємо; однакові години — без паузи.</div></div>
        <div class="setctl">з <input id="quietFrom" class="setnum" type="number" min="0" max="23" step="1" aria-label="Тиша з години">
          до <input id="quietTo" class="setnum" type="number" min="0" max="23" step="1" aria-label="Тиша до години"> год</div>
      </div>
    </div>
  </div>
"""
# Доступ з iPhone. Увесь блок схований, доки phoneWire() не побачить macOS: у
# Windows команд немає, і порожній розділ прибирає setPaneHasContent. Вузли
# сталі (міняються лише текст і hidden), щоб подія чи відлік не забирали фокус.
# Приписка внизу статична, бо пошук налаштувань читає лише розмітку; «QR-код» у
# ній прихований: на екрані це слово було б зайвим, а шукають розділ саме за ним.
PHONE_HTML = """  <div class="setbox" id="phoneBox" hidden>
    <div class="setgrp">
      <label class="setrow">
        <div class="setrt"><b class="setrn" id="rnPhone">Дозволити доступ з iPhone</b>
          <div class="setrd">Дані йдуть лише через Tailscale, зашифровані. Зміни з телефона вмикаються окремо</div></div>
        <input type="checkbox" id="phoneOnSw" class="sw" role="switch" aria-labelledby="rnPhone">
      </label>
      <div class="setrow phonestate" id="phoneRow" hidden>
        <div class="setrt"><b class="setrn"><span class="dot" id="phoneDot" aria-hidden="true" hidden></span><span id="phoneName"></span></b>
          <div class="setrd" id="phoneDesc" role="status"></div></div>
        <div class="setctl">
          <button class="btn pri" id="phoneShow" hidden>Показати код</button>
          <button class="btn" id="phoneCancel" hidden>Скасувати</button>
          <button class="btn" id="phoneRetryBtn" hidden>Спробувати ще раз</button>
          <button class="btn danger" id="phoneRevokeBtn" hidden>Відʼєднати</button>
        </div>
      </div>
      <div class="phonestage" id="phoneStage" hidden>
        <canvas class="phoneqr" id="phoneQr" role="img" aria-label="QR-код для підключення телефона" hidden></canvas>
        <p class="phoneleft" id="phoneLeft" hidden></p>
        <input id="phoneCodeI" class="phonecode" inputmode="numeric" autocomplete="off" maxlength="7" placeholder="000 000" aria-label="Введіть 6 цифр з телефона" hidden>
        <p class="muted" id="phoneTries" hidden></p>
        <button class="btn pri" id="phoneSend" hidden>Підтвердити</button>
      </div>
    </div>
    <p class="setfoot" id="phoneErr" role="alert" hidden></p>
    <div class="setgrp" id="phoneChangeRow" hidden>
      <label class="setrow">
        <div class="setrt"><b class="setrn" id="rnPhoneChange">Дозволити зміни з телефона</b>
          <div class="setrd">Телефон зможе змінювати кошториси, виставляти рахунки, керувати підписками, категоріями, примітками й мітками операцій, боргами та готівкою й оновлювати банк. Видалити може лише операцію, додану вручну. Грошей не переказує, ключів не бачить і ваших реквізитів не міняє</div></div>
        <input type="checkbox" id="phoneChangeSw" class="sw" role="switch" aria-labelledby="rnPhoneChange">
      </label>
      <label class="setrow">
        <div class="setrt"><b class="setrn" id="rnPhoneAsk">Питання Порадникові з телефона</b>
          <div class="setrd">Телефон зможе читати ваші розмови з Порадником і ставити питання. Вони витрачають той самий ліміт, що й питання з Mac. Міняти дані Порадник не може</div></div>
        <input type="checkbox" id="phoneAskSw" class="sw" role="switch" aria-labelledby="rnPhoneAsk">
      </label>
    </div>
    <div class="setgcap" id="phoneLogCap" hidden>Зміни з телефона</div>
    <div class="setgrp phonelog" id="phoneLog" hidden></div>
    <div class="setgrp" id="phoneSnapRow" hidden>
      <div class="setrow">
        <div class="setrt"><b class="setrn" id="phoneSnapAt"></b>
          <div class="setrd" id="phoneSnapWhy"></div></div>
      </div>
    </div>
    <div class="setgrp" id="phoneRareRow" hidden>
      <div class="setrow">
        <div class="setrt"><div class="setrd" id="phoneRare"></div></div>
        <div class="setctl"><button class="btn" id="phoneRareGo">Розклад</button></div>
      </div>
    </div>
    <div class="setgrp" id="phonePinRow" hidden>
      <div class="setrow">
        <div class="setrt"><div class="setrd">Увімкніть код апки: без нього підключити телефон може кожен, хто сів за цей Mac</div></div>
        <div class="setctl"><button class="btn" id="phonePinGo">Увімкнути код</button></div>
      </div>
    </div>
    <p class="muted setfoot">Потрібен Tailscale на Mac і на iPhone<span hidden> · QR-код</span></p>
  </div>
"""
DIR_HTML = """  <div class="setbox" id="dirBlock">
    <div class="setgcap">Тека з даними</div>
    <div class="setgrp">
      <div class="setrow">
        <div class="setrt"><b class="setrn">Де лежать дані</b>
          <div class="setrd" id="dirPath"></div></div>
        <div class="setctl"><button class="btn" id="openDir">Показати теку з даними</button></div>
      </div>
      <div class="setrow">
        <div class="setrt"><b class="setrn">Місце зберігання</b>
          <div class="setrd">Дані можна перенести в іншу теку.</div></div>
        <div class="setctl">
          <button class="btn" id="dirPick">Змінити теку</button>
          <button class="btn" id="dirReset">Стандартна</button>
        </div>
      </div>
    </div>
    <p class="muted setfoot">Під час зміни теки дані <b>переносяться</b>,
      а не копіюються — двох однакових копій не лишається. Тека переживає перевстановлення апки;
      якщо покласти її в OneDrive, Google Drive чи Dropbox, дані синхронізуються між комп'ютерами.
      Тільки не тримайте апку відкритою одночасно на двох машинах: хмара не вміє зливати зміни
      й лишить ту версію, яка збереглась останньою.</p>
    <div id="dirFiles" class="setbox"></div>
  </div>

"""
# Лишній </div> у вставці виштовхує наступні картки з .setpane (так і було
# з DIR_HTML), а візуальна проба цього не бачить: баланс тегів ловимо тут.
for _n, _h in (('MONO_HTML', MONO_HTML), ('UPD_HTML', UPD_HTML), ('RUN_HTML', RUN_HTML), ('PHONE_HTML', PHONE_HTML), ('DIR_HTML', DIR_HTML)):
    assert _h.count('<div') == _h.count('</div>'), f'{_n}: <div {_h.count("<div")} проти </div> {_h.count("</div>")}'
# Кожна картка — у свою панель за маркером; sub() падає, якщо маркера нема.
tpl = sub(tpl, '      <!-- desk:bank -->\n', MONO_HTML + '      <!-- desk:bank -->\n', 'desk:bank')
tpl = sub(tpl, '      <!-- desk:upd -->\n', UPD_HTML + '      <!-- desk:upd -->\n', 'desk:upd')
tpl = sub(tpl, '      <!-- desk:run -->\n', RUN_HTML + '      <!-- desk:run -->\n', 'desk:run')
tpl = sub(tpl, '      <!-- desk:phone -->\n', PHONE_HTML + '      <!-- desk:phone -->\n', 'desk:phone')
tpl = sub(tpl, '      <!-- desk:data -->\n', DIR_HTML + '      <!-- desk:data -->\n', 'desk:data')
# ── 4б. екрани брокерів (тільки читання) ──────────────────────────────
INV_HTML = """  <div class="card">
    <div class="cardhead"><h2>Interactive Brokers</h2><span class="hint stat"><span class="dot off" id="ibkrDot" aria-hidden="true"></span><span id="ibkrState"></span></span></div>
    <p class="muted setlead">Підключення через Flex Web Service — звітний сервіс,
      який фізично не вміє торгувати чи виводити гроші. Налаштовується один раз, хвилин за пʼять:</p>
    <ol class="muted setsteps">
      <li>У Client Portal: <b>Performance &amp; Reports → Flex Queries</b> →
        плюсик біля <b>Activity Flex Query</b>. Назва — будь-яка, напр. <code>Groshi</code>.</li>
      <li>У <b>Sections</b> клацніть <b>пʼять</b> розділів: <b>Open Positions</b>, <b>Trades</b>,
        <b>Cash Transactions</b>, <b>Cash Report</b> і <b>Net Asset Value (NAV) in Base</b>.
        У вікні кожного розділу поставте верхню галочку <b>Select All</b> і натисніть
        <b>Save</b> унизу (Options, як-от Summary/Lot, не чіпайте). Зайві поля не шкодять —
        апка бере лише потрібні.</li>
      <li>У <b>Delivery Configuration</b> поставте <b>Period → Last 365 Calendar Days</b>
        (інакше угоди й дивіденди прийдуть лише за один день). Format лишіть <b>XML</b>,
        решту (yyyyMMdd, HHmmss, «;») не чіпайте — стандартні значення саме ті, що треба.</li>
      <li><b>Continue → Create</b>. У списку Flex Queries біля назви зʼявиться
        <b>Query ID</b> — число з ~6 цифр, скопіюйте його в поле нижче.</li>
      <li>На тій же сторінці знайдіть <b>Flex Web Service Configuration</b> →
        увімкніть → <b>Generate New Token</b>, термін — рік. Токен — у поле нижче.</li>
    </ol>
    <p class="muted setlead">Токен і Query ID зберігаються
      <span data-os="ks">у Диспетчері облікових даних Windows</span>, а не у файлі. Перший звіт IBKR формує до двох хвилин —
      апка почекає сама.</p>
    <div class="mfields">
      <label class="mf grow"><span>Токен</span>
        <input id="ibkrTok" type="password" placeholder="вставте токен Flex Web Service" autocomplete="off"></label>
      <label class="mf w130"><span>Query ID</span>
        <input id="ibkrQid" placeholder="напр. 123456" autocomplete="off" inputmode="numeric"></label>
      <label class="mf"><span>&nbsp;</span>
        <button class="btn pri" id="ibkrSave">Підключити</button></label>
      <label class="mf"><span>&nbsp;</span>
        <button class="btn pri" id="ibkrSync" hidden>Оновити зараз</button></label>
      <label class="mf"><span>&nbsp;</span>
        <button class="btn" id="ibkrGet">Відкрити Client Portal</button></label>
      <label class="mf"><span>&nbsp;</span>
        <button class="btn" id="ibkrImport">Імпортувати XML</button></label>
      <label class="mf"><span>&nbsp;</span>
        <button class="btn" id="ibkrForget">Забути</button></label>
    </div>
    <p class="muted setmsg" id="ibkrMsg" role="status"></p>
    <p class="muted setfine">«Імпортувати XML» — два призначення.
      <b>Запасний хід</b>, коли веб-сервіс вередує: Run біля свого query → зберегти XML → вибрати тут.
      І <b>глибока історія</b>: Flex-звіт віддає щонайбільше 365 днів, тож за старші роки зробіть у
      порталі окремий запит (Custom date range, до 365 днів на запит), збережіть XML і імпортуйте —
      файли <b>склеюються</b>, дублікати відкидаються, і динаміка з угодами стає на всю глибину.
      <span id="ibkrExtraInfo"></span></p>
    <div class="fieldrow setgap-s" id="ibkrExtraRow" hidden>
      <button class="btn" id="ibkrExtraClear">Прибрати імпортовані XML</button>
    </div>
  </div>

  <div class="card">
    <div class="cardhead"><h2>Binance</h2><span class="hint stat"><span class="dot off" id="binDot" aria-hidden="true"></span><span id="binState"></span></span></div>
    <ol class="muted setsteps">
      <li>На сайті Binance: іконка профілю → <b>Account → API Management</b> →
        <b>Create API</b> → System generated. Назва — будь-яка, напр. <code>Groshi</code>.</li>
      <li>Після створення відкрийте <b>Edit restrictions</b>: має стояти <b>лише</b>
        галочка <b>Enable Reading</b> — без Spot Trading, без Withdrawals, без Transfer.
        Обмеження за IP можна не вмикати (домашній IP змінюється).</li>
      <li>Скопіюйте <b>API Key</b> і <b>Secret Key</b> у поля нижче.
        Секрет Binance показує лише раз — якщо загубили, створіть ключ заново.</li>
    </ol>
    <p class="muted setlead">Апка перевіряє права ключа і відмовиться від
      ключа, яким можна щось, крім читання. Ключ і секрет зберігаються
      <span data-os="ks">у Диспетчері облікових даних Windows</span>, а не у файлі.</p>
    <div class="mfields">
      <label class="mf grow"><span>API Key</span>
        <input id="binKey" type="password" placeholder="вставте ключ" autocomplete="off"></label>
      <label class="mf grow"><span>Secret</span>
        <input id="binSec" type="password" placeholder="вставте секрет" autocomplete="off"></label>
      <label class="mf"><span>&nbsp;</span>
        <button class="btn pri" id="binSave">Підключити</button></label>
      <label class="mf"><span>&nbsp;</span>
        <button class="btn pri" id="binSync" hidden>Оновити зараз</button></label>
      <label class="mf"><span>&nbsp;</span>
        <button class="btn" id="binGet">Відкрити API Management</button></label>
      <label class="mf"><span>&nbsp;</span>
        <button class="btn" id="binForget">Забути</button></label>
    </div>
    <p class="muted setmsg" id="binMsg" role="status"></p>
  </div>

"""
assert INV_HTML.count('<div') == INV_HTML.count('</div>'), 'INV_HTML: баланс <div>'
tpl = sub(tpl, '      <!-- desk:inv -->\n', INV_HTML + '      <!-- desk:inv -->\n', 'desk:inv')

# ── 5. логіка екрана Monobank ─────────────────────────────────────────
MONO_JS = r"""
/* ═══════════════════════ MONOBANK ═══════════════════════
   Опитування, а не вебхук: вебхук вимагає постійно доступного адреса й
   токена на сервері, а тут ні сервера, ні адреси немає. Банк віддає
   виписку одразу, тож різниці у свіжості практично немає. */
const D = window.__DESK__;
let MONO_ACCS = store.get('monoAccsCache', []);
const MONO_CCY = {980:'UAH', 840:'USD', 978:'EUR', 985:'PLN', 826:'GBP', 756:'CHF', 124:'CAD'};

function monoRenderAccs(){
  const host = el('monoAccs'); if(!host) return;
  if(!MONO_ACCS.length){ host.innerHTML = ''; return; }
  const picked = new Set(store.get('monoAccounts', []));
  const auto = picked.size === 0;
  host.innerHTML = `<div class="muted setcap">
      Які рахунки тягнути${auto ? ' <b>· зараз усі гривневі картки</b>' : ''}.
      Валютні можна брати теж: суми перераховуються в гривню за курсом банку на день операції.</div>`
    + MONO_ACCS.map(a=>`
      <label class="mtx${(auto ? (a.kind!=='jar' && a.currency===980) : picked.has(a.id)) ? ' on' : ' off'}"
             data-acc="${esc(a.id)}">
        <span class="tick"></span>
        <span class="c">${esc(a.title)}${a.masked && a.masked[0] ? ' · '+esc(a.masked[0]) : ''}</span>
        <span class="a">${fmt2(a.balance)} ${esc(CCYSIGN[MONO_CCY[a.currency]] || '₴')}</span>
      </label>`).join('');
  host.querySelectorAll('[data-acc]').forEach(n=>n.onclick=()=>{
    const id = n.dataset.acc;
    let cur = new Set(store.get('monoAccounts', []));
    if(!cur.size) cur = new Set(MONO_ACCS.filter(a=>a.kind!=='jar' && a.currency===980).map(a=>a.id));
    cur.has(id) ? cur.delete(id) : cur.add(id);
    store.set('monoAccounts', [...cur]);
    monoRenderAccs();
  });
}

function monoRenderState(){
  const n = el('monoState'); if(!n) return;
  const has = window.__BOOT__.hasToken;
  const raw = window.__BOOT__.raw || {};
  const when = raw.synced ? new Date(raw.synced*1000) : null;
  n.textContent = !has ? 'не підключено'
    : when ? `оновлено ${when.toLocaleString('uk-UA',{day:'2-digit',month:'2-digit',hour:'2-digit',minute:'2-digit'})}`
           : 'підключено, даних ще немає';
  /* Крапка поруч із текстом — клас на наявному елементі, не нова розмітка. */
  const dt = el('monoDot'); if(dt) dt.className = 'dot ' + (has ? 'ok' : 'off');
  el('monoForget').hidden = !has;
  /* Лайм — лише на одній головній дії: до підключення це «Підключити»,
     після — «Оновити». Два лаймові поруч не кажуть, куди тиснути. */
  el('monoSave').classList.toggle('pri', !has);
  el('monoSync').classList.toggle('pri', has);
  el('monoSync').disabled = !has;
  el('monoFull').disabled = !has;
}

async function monoReload(){
  window.__BOOT__.raw = await D.raw();
  FX = null;                       // після синку курс теж варто освіжити
  const tx = window.monoNormalize(window.__BOOT__.raw, window.__BOOT__.legacy);
  /* Ручні й приватівські записи в банківській виписці не живуть: без них тут
     вони зникали з екрана після кожної синхронізації до перезапуску. */
  TX.length = 0; TX.push(...tx, ...MANUAL, ...PRIVAT);
  invalidate(); invalidateSubs(); dpInvalidate();
  bootDates();
  render();
  monoRenderState();
  advSnapSoon();                   // нова виписка — нові підсумки для MCP
}

/* Десктоп збирається один для Windows і macOS, а вставки вище написані
   статичним HTML. Без підміни Mac показував «Запускати з Windows» і
   «Диспетчер облікових даних», хоча ключі там у Keychain. */
function osTexts(){
  document.querySelectorAll('[data-os="ks"]').forEach(e=>{ e.textContent = keyStoreName(); });
  document.querySelectorAll('[data-os="name"]').forEach(e=>{ e.textContent = IS_MAC ? 'macOS' : 'Windows'; });
}

function monoWire(){
  if(!el('monoSave')) return;
  osTexts();
  monoRenderAccs(); monoRenderState();
  dirShow();
  autoWire();
  el('openDir').onclick = ()=>D.reveal();
  el('dirPick').onclick = async ()=>{
    const d = await D.pickDirT('Куди складати дані «Грошей»');
    if(d) dirMove(d);
  };
  el('dirReset').onclick = ()=>dirMove(null);

  updWire();
  D.autostartIs().then(v=>{ el('autoStart').checked = !!v; });
  el('autoStart').onchange = e=> e.target.checked ? D.autostartOn() : D.autostartOff();

  el('monoSave').onclick = async ()=>{
    const t = el('monoTok').value.trim();
    if(!t){ toastMono('Вставте токен'); return; }
    el('monoSave').disabled = true;
    try{
      const r = await D.tokenSet(t);
      MONO_ACCS = r.accounts || [];
      store.set('monoAccsCache', MONO_ACCS);
      window.__BOOT__.hasToken = true;
      el('monoTok').value = '';
      monoRenderAccs(); monoRenderState();
      toastMono(`Підключено · рахунків ${MONO_ACCS.length}`);
    }catch(e){ toastMono(String(e)); }
    el('monoSave').disabled = false;
  };
  el('monoForget').onclick = async ()=>{
    const ok = await uiConfirm({title:'Забути токен?',
      text:'Доступ до банку зникне. Уже завантажені операції лишаться на диску.',
      ok:'Забути'});
    if(!ok) return;
    await D.tokenClear();
    window.__BOOT__.hasToken = false;
    monoRenderState(); toastMono('Токен видалено');
  };
  /* Кнопка веде на сторінку банку, де токен і видають. Відкриваємо у
     звичайному браузері, а не всередині вікна: там вхід через Дію і
     QR-код, і робити це у вбудованому webview незручно й небезпечно. */
  el('monoGet').onclick = ()=>D.openUrl('https://api.monobank.ua/');
  el('monoSync').onclick = ()=>monoRun(0);
  el('monoStop').onclick = ()=>{ D.syncStop(); el('monoStop').textContent = 'Зупиняю…'; };
  el('monoFull').onclick = monoDeep;

  D.onSync(p=>{
    const n = el('monoProg'); if(!n) return;
    if(p.stage === 'пауза')
      n.textContent = `ліміт банку · наступний запит через ${p.wait} с (${p.done}/${p.total})`;
    else if(p.stage === 'виписка')
      n.textContent = `${p.account}: запит ${p.done+1} з ${p.total} · нових ${p.added}`;
    else if(p.stage === 'рахунки') n.textContent = 'читаю список рахунків…';
    else n.textContent = '';
  });
  /* Стан кожної спроби, вдалої чи ні: значення вже лежать у state.json,
     тож committed, а не set — писати їх назад не треба. */
  D.onAutoStatus(p=>{
    for(const k of ['autoSyncLast','autoSyncErr','autoIbkrLast','autoIbkrTry','autoIbkrErr',
                    'autoBinLast','autoBinTry','autoBinErr'])
      if(p && p[k] !== undefined) store.committed(k, p[k]);
    autoInfo();
  });
  D.onTraySync(()=>{ go2set('bank'); monoRun(0); });
  /* Апка оновилась сама — мовчки підмінити дані під руками не можна,
     тож перемальовуємо й кажемо, що саме змінилось. */
  /* Брокер оновився сам — дані під руками не можна підмінити мовчки. */
  D.onAutoIbkr(async ()=>{
    try{ await invReload(); autoInfo(); toastMono('IBKR оновився сам'); }catch(e){}
  });
  D.onAutoBinance(async ()=>{
    try{ await invReload(); autoInfo(); toastMono('Binance оновився сам'); }catch(e){}
  });
  D.onAutoSync(async d=>{
    await monoReload();
    autoInfo(); balRender();
    if(d && d.added) toastMono(`Само оновилось: +${d.added} операцій`);
  });
}

/* ── оновлення ────────────────────────────────────────────────────
   Rust перевіряє Ed25519-підпис точних байтів до запуску інсталятора.
   GitHub, HTTPS-маніфест і локальна тека вимагають однаковий .exe.sig.
   Адреса джерела не надає права запускати непідписану програму. */
function updWire(){
  if(!el('updCheck')) return;
  /* Версію кешуємо: updPending() порівнює з нею знайдену версію і мовчить, доки вона невідома. */
  D.version().then(v=>{ window.__appVer = v; updBadgeUi(); updHeroUi(); }).catch(()=>{});
  /* До переходу на GitHub джерелом за замовчуванням була тека на диску,
     і в кого апка вже працювала, вона лежить у налаштуваннях. Без цього
     блоку вона мовчки перебивала б нове джерело, і апка й далі шукала б
     збірки в теці, якої на іншому компʼютері немає.

     Скидаємо рівно один раз (позначка `updSrcV`) і тільки ТЕКУ: адресу
     чи репозиторій вписували свідомо, чіпати їх не можна. Хто справді
     оновлюється з теки — обере її знову одним кліком. */
  let saved = store.get('updSource', null);
  if(store.get('updSrcV', 0) < 2){
    store.set('updSrcV', 2);
    if(saved && !/^(https?:|github:|github\.com\/)/i.test(saved.trim())){
      store.del('updSource'); saved = null;
    }
  }
  if(saved){ el('updSrc').value = saved; updSrcUi(); }
  else D.updSource().then(s=>{ if(!el('updSrc').value) el('updSrc').value = s || ''; updSrcUi(); });
  updSrcUi();

  el('updSrc').onchange = ()=>{ store.set('updSource', el('updSrc').value.trim()); updSrcUi(); };
  el('updPick').onclick = async ()=>{
    const d = await D.pickDirT('Тека з оновленнями');
    if(d){ el('updSrc').value = d; store.set('updSource', d); updSrcUi(); }
  };
  /* Поле джерела згорнуте: у рядку лише поточне значення, «Змінити» розкриває його на місці. */
  el('updSrcEdit').onclick = ()=>{
    const box = el('updSrcBox'), open = box.hidden;
    box.hidden = !open;
    el('updSrcEdit').setAttribute('aria-expanded', String(open));
    el('updSrcEdit').textContent = open ? 'Готово' : 'Змінити';
    if(open) el('updSrc').focus();
  };
  el('updCheck').onclick = ()=>updRun();
  el('updHeroBtn').onclick = ()=>updHeroGo();
  updLastUi(); updHeroUi();
}

/* Стан картки. st: idle (ще не питали) · busy · ok (найновіша) · err · inst (готуємо інсталятор);
   «нова версія» не зберігається окремо, а виводиться з updPending(): так вона переживає
   перезапуск апки, а застаріла (версія вже стоїть) зникає сама. */
const UPD = {st:'idle', err:'', ierr:'', busy:false};

function updSrcUi(){
  const v = el('updSrc').value.trim();
  el('updSrcShow').textContent = v || 'github:Amriel/Groshi';
}
function updLastTxt(){
  const t = store.get('updLastCheck', 0);
  if(!t) return 'ніколи';
  const d = new Date(t), p = n=>String(n).padStart(2,'0'), now = new Date();
  const hm = p(d.getHours()) + ':' + p(d.getMinutes());
  return d.toDateString() === now.toDateString() ? 'сьогодні о ' + hm
    : p(d.getDate()) + '.' + p(d.getMonth()+1) + ' о ' + hm;
}
function updLastUi(){ el('updLastTxt').textContent = 'Остання перевірка: ' + updLastTxt(); }

/* Перемальовує картку НА МІСЦІ (лише textContent/className наявних вузлів): висота
   фіксована в CSS, а innerHTML усієї картки скинув би фокус кнопки. */
function updHeroUi(){
  if(!el('updHero')) return;
  const cur = window.__appVer || '', a = store.get('updAvail', null);
  let kind = 'idle', badge = '', dot = '', title = cur ? 'Гроші ' + cur : 'Гроші', meta = 'Остання перевірка: ' + updLastTxt();
  let btn = 'Перевірити', pri = false, off = false;
  if(UPD.st === 'inst'){ kind = 'new'; btn = 'Готую…'; off = true; }
  else if(UPD.st === 'err'){ kind = 'err'; badge = 'Не вдалося перевірити'; dot = 'warn'; meta = UPD.err; }
  else if(updPending()){
    kind = 'new'; badge = 'Нова версія'; dot = 'info'; title = 'Гроші ' + a.version;
    meta = 'у вас ' + cur; btn = 'Встановити й перезапустити'; pri = true;
    if(UPD.ierr){ badge = 'Не вдалося встановити'; dot = 'warn'; meta = UPD.ierr; }
  }
  else if(UPD.st === 'ok'){ badge = 'Найновіша'; dot = 'ok'; }
  if(UPD.st === 'inst'){ badge = 'Нова версія'; dot = 'info'; title = 'Гроші ' + (a ? a.version : ''); meta = 'у вас ' + cur; }
  /* Перевірка йде: картка лишає знайоме (бейдж, версія), міняється лише кнопка. */
  if(UPD.busy){ btn = 'Дивлюсь…'; off = true; pri = false; }
  const b = el('updHeroBadge');
  b.toggleAttribute('data-empty', !badge);
  b.querySelector('.dot').className = 'dot' + (dot ? ' ' + dot : '');
  el('updHeroBadgeT').textContent = badge;
  el('updHeroTitle').textContent = title;
  el('updHeroMeta').textContent = meta;
  const hb = el('updHeroBtn');
  hb.textContent = btn; hb.disabled = off; hb.classList.toggle('pri', pri);
  hb.dataset.kind = kind;
  el('updCheck').disabled = UPD.busy || UPD.st === 'inst';
  /* Нотатки релізу — дрібно під карткою, лише коли є що читати. */
  const n = el('updNotes'), notes = (kind === 'new' && a && a.notes) ? a.notes : '';
  n.textContent = notes; n.toggleAttribute('data-empty', !notes);
  if(notes) n.dataset.tip = notes; else delete n.dataset.tip;
}

async function updRun(){
  if(UPD.busy || UPD.st === 'inst') return;
  UPD.busy = true; UPD.ierr = '';
  updHeroUi();
  store.set('updLastCheck', Date.now());
  try{
    const src = el('updSrc').value.trim();
    const r = await D.updCheck(src);
    /* «Найновіша» скидає updAvail, а знайдена версія зберігається — її читають бейдж
       у колонці й крапка на шестерні. Версія, що вже стоїть, нової не вважається. */
    const fresh = !!r.available && r.version !== window.__appVer;
    UPD.st = fresh ? 'idle' : 'ok';
    UPD.err = '';
    updAvailSet(fresh ? r : null, src);
  }catch(e){
    UPD.st = 'err'; UPD.err = String(e);
  }
  UPD.busy = false;
  updLastUi(); updHeroUi();
}

/* Кнопка картки: у стані «нова версія» встановлює, в інших перевіряє. */
async function updHeroGo(){
  if(!updPending()){ updRun(); return; }
  const a = store.get('updAvail', null);
  /* Збережена версія без файлу (запис зі старого запуску): спершу дізнаємось ім'я збірки. */
  /* Так само, якщо джерело в полі вже інше, ніж було в перевірки: файл і шлях мусять з одного місця. */
  if(!a.file || (a.source || '') !== updSrcNow()){ await updRun(); return; }
  const ok = await uiConfirm({title:`Встановити ${a.version}?`,
    text:'Гроші закриються, далі все зробить інсталятор — лишіть у ньому галочку запуску, і апка відкриється сама.',
    ok:'Встановити', danger:false});
  if(!ok) return;
  UPD.st = 'inst'; UPD.ierr = ''; updHeroUi();
  try{ await D.updInstall(el('updSrc').value.trim(), a.file); }
  catch(e){ UPD.st = 'idle'; UPD.ierr = String(e); updHeroUi(); }
}

/* Скільки це триватиме — питання номер один. Раніше апка мовчки бралась
   за 96 запитів по хвилині кожен, тобто за півтори години, і людина про
   це дізнавалась із лічильника. Тепер глибину обирають, а поруч одразу
   написано, скільки чекати. */
const MONO_DEPTHS = [
  {m:1,  n:'Місяць'},
  {m:3,  n:'3 місяці'},
  {m:6,  n:'Півроку'},
  {m:12, n:'Рік'},
  {m:24, n:'2 роки'},
];
const humanTime = sec => {
  const m = Math.round(sec/60);
  if(m < 1) return 'менш ніж хвилина';
  if(m < 60) return `${m} хв`;
  const h = Math.floor(m/60), r = m%60;
  return r ? `${h} год ${r} хв` : `${h} год`;
};

async function monoDeep(){
  if(MONO_BUSY) return;
  el('monoProg').textContent = 'рахую, скільки це займе…';
  let plans;
  try{
    plans = await Promise.all(MONO_DEPTHS.map(d=>D.syncPlan(d.m).then(p=>({...d, ...p}))));
  }catch(e){ el('monoProg').textContent = ''; toastMono(String(e)); return; }
  el('monoProg').textContent = '';
  const pick = await uiPick({
    title:'Яку глибину завантажити',
    text:`Рахунків обрано: ${plans[0].accounts}. Банк віддає один запит на 60 секунд — час рахується з цього.`,
    options: plans.map(p=>({v:String(p.m), n:p.n,
      h: p.requests ? `${p.requests} запитів · ${humanTime(p.seconds)}` : 'усе вже є'}))});
  if(!pick) return;
  monoRun(+pick);
}

/* ── саме оновлення з банку ────────────────────────────────────────
   Апка й так сидить у треї заради нагадувань. Раз вона там — хай сама
   забирає нове: питати банк раз на годину дешевше за клацання кнопки,
   а ліміт у 60 секунд це чіпає лише в момент самого запиту. */
const AUTO_STEPS = [
  {v:0,    n:'Ніколи'},
  {v:30,   n:'Кожні 30 хв'},
  {v:60,   n:'Щогодини'},
  {v:180,  n:'Кожні 3 години'},
  {v:360,  n:'Кожні 6 годин'},
  {v:1440, n:'Раз на день'},
];
/* Брокер окремим розкладом: Flex-звіт денний, а IBKR ще й блокує
   токен за надто часті запити — тягнути його щогодини і безглуздо, і
   шкідливо. */
const IBKR_STEPS = [
  {v:0,  n:'Ніколи'},
  {v:12, n:'Двічі на день'},
  {v:24, n:'Раз на день'},
  {v:72, n:'Раз на 3 дні'},
];
/* Баланси біржі міняються протягом дня, тому кроки частіші за брокерські. */
const BIN_STEPS = [
  {v:0,  n:'Ніколи'},
  {v:1,  n:'Щогодини'},
  {v:6,  n:'Раз на 6 годин'},
  {v:24, n:'Раз на день'},
];
function autoWire(){
  const sel = el('autoSync'); if(!sel) return;
  const cur = store.get('autoSyncMin', 0);
  sel.innerHTML = AUTO_STEPS.map(s=>
    `<option value="${s.v}"${s.v===cur?' selected':''}>${s.n}</option>`).join('');
  if(window.cselSync) cselSync(sel);
  sel.onchange = ()=>{ store.set('autoSyncMin', +sel.value); autoInfo(); };

  for(const [id, key, steps] of [['autoIbkr','autoIbkrH',IBKR_STEPS], ['autoBin','autoBinH',BIN_STEPS]]){
    const s2 = el(id); if(!s2) continue;
    const c = store.get(key, 0);
    s2.innerHTML = steps.map(s=>
      `<option value="${s.v}"${s.v===c?' selected':''}>${s.n}</option>`).join('');
    if(window.cselSync) cselSync(s2);
    s2.onchange = ()=>{ store.set(key, +s2.value); autoInfo(); };
  }
  const qf = el('quietFrom'), qt = el('quietTo');
  if(qf && qt){
    qf.value = store.get('autoQuietFrom', 23);
    qt.value = store.get('autoQuietTo', 8);
    const h = v => Math.max(0, Math.min(23, parseInt(v)||0));
    qf.onchange = ()=>{ store.set('autoQuietFrom', h(qf.value)); autoInfo(); };
    qt.onchange = ()=>{ store.set('autoQuietTo', h(qt.value)); autoInfo(); };
  }
  /* Rust не має chrono — годину він рахує зі зсуву, який кладемо тут. */
  store.set('autoTzMin', -new Date().getTimezoneOffset());
  autoInfo();
}
function autoInfo(){
  const n = el('autoSyncInfo'); if(!n) return;
  const every = store.get('autoSyncMin', 0);
  const fmtT = t => new Date(t*1000).toLocaleString('uk-UA',
    {day:'2-digit',month:'2-digit',hour:'2-digit',minute:'2-digit'});
  /* Збій позначає крапка (.mfval.bad::before), а не колір тексту: дрібний
     --warn на картці світлої теми не тримає 4,5:1. */
  const show = (node, parts, bad) => { node.textContent = parts.join(' · '); node.classList.toggle('bad', !!bad); };
  /* Стан брокера й біржі — кожен у своєму рядку: в спільному довгий текст
     зсував усе нижче, і не було видно, чия помилка. Опис є завжди, щоб рядок
     не міняв висоти, коли розклад вмикають. …Last — час УСПІХУ; у старому
     state.json autoIbkrLast був часом спроби (autoIbkrTry ще немає), тому з
     помилкою не видаємо його за успіх. */
  for(const k of ['autoIbkr','autoBin']){
    const m = el(k+'Info'); if(!m) continue;
    if(!store.get(k+'H', 0)){ show(m, ['Тільки кнопкою']); continue; }
    const at = store.get(k+'Last', 0), e = store.get(k+'Err', '');
    const old = k === 'autoIbkr' && e && !store.get('autoIbkrTry', 0);
    const parts = [ at ? (old ? 'Остання спроба ' : 'Востаннє ') + fmtT(at) : 'Ще не оновлювали' ];
    if(e) parts.push('помилка: ' + e);
    show(m, parts, e);
  }
  if(!every){ show(n, ['оновлення тільки кнопкою']); return; }
  const last = store.get('autoSyncLast', 0), err = store.get('autoSyncErr', '');
  const qf = store.get('autoQuietFrom', 23), qt = store.get('autoQuietTo', 8);
  const parts = [ err ? 'остання спроба: ' + err : last ? 'востаннє ' + fmtT(last) : 'ще не запускалось' ];
  if(!err && qf !== qt) parts.push(`тиша ${qf}:00–${qt}:00`);
  show(n, parts, err);
}

/* ── скільки лежить на рахунках ────────────────────────────────────
   Баланси приходять разом зі списком рахунків при кожній синхронізації.
   Валютні переводимо в гривню за АКТУАЛЬНИМ курсом банку: на відміну
   від операцій, де потрібен курс того дня, тут питання «скільки це
   зараз», і відповідь на нього дає лише сьогоднішній курс. */
let FX = null, FX_SEEN = null;
/* Курс старший за годину перечитуємо: апка тижнями не перезапускається. */
const fxOld = () => !FX || Date.now()/1000 - FX.at > 3600;
function fxRecheck(){ if(FX && fxOld()) balRender(); }
/* Окремо від картки рахунків: та виходить раніше без рахунків банку, а
   fxRecheck чекає фокуса вікна, тож апка в треї могла так і не мати курсу,
   а знімок для телефона без нього не порахувати. */
let fxReq = null;
async function fxLoad(){
  if(fxOld()){
    // Один запит на всіх, хто чекає: банк дає курс раз на 5 хвилин.
    fxReq ||= (async ()=>{ try{ FX = await D.fx(false) || FX; }catch(e){ /* лишається попередній */ } })()
      .finally(()=>{ fxReq = null; });
    await fxReq;
  }
  const rates = (FX && FX.rates) || {};
  /* Живий курс потрібен не лише картці рахунків: у ньому вся друга валюта
     й перемикання основної. Тому кладемо його туди, де його бачить
     решта апки, і перемальовуємо один раз, коли він щойно приїхав. */
  /* За часом курсу, а не «ще порожньо»: інакше перший курс застигав назавжди.
     FX_SEEN ставимо до render(), тож по колу render ↔ balRender не піде. */
  if(FX && FX.at !== FX_SEEN && Object.keys(rates).length){
    FX_SEEN = FX.at; window.FX_NOW = rates; try{ render(); }catch(e){}
    nwKick();            // точка капіталу, якої без курсу не записали
  }
}
async function balRender(){
  const card = el('balCard'); if(!card) return;
  const accs = (window.__BOOT__.raw && window.__BOOT__.raw.accounts) || [];
  if(!accs.length){ card.hidden = true; return; }
  card.hidden = false;

  await fxLoad();
  const rates = (FX && FX.rates) || {};

  let total = 0, unknown = 0;
  const rows = accs.map(a=>{
    const c = MONO_CCY[a.currency] || '?';
    const r = c === 'UAH' ? 1 : (rates[c] || null);
    if(r) total += a.balance * r; else unknown++;
    return {a, c, r, uah: r ? a.balance * r : null};
  }).sort((x,y)=> (y.uah ?? -1) - (x.uah ?? -1));

  el('balFx').textContent = FX
    ? (FX.stale ? 'курс застарілий' : 'курс банку на '
        + new Date(FX.at*1000).toLocaleString('uk-UA',
            {day:'2-digit',month:'2-digit',hour:'2-digit',minute:'2-digit'}))
    : 'курс не завантажено';

  /* Картка згортається: рахунків буває вісім, а щодня потрібна лише
     загальна сума — вона лишається в шапці й у згорнутому вигляді. */
  const open = store.get('balOpen', true);
  el('balArrow').textContent = open ? '▾' : '▸';
  el('balList').hidden = !open;
  el('balSum').innerHTML = open ? '' : `<b>${money(total)}</b>`
    + (alt(total) ? ` <span class="muted">${alt(total)}</span>` : '');
  el('balHead').onclick = ()=>{ store.set('balOpen', !open); balRender(); };

  /* Рахунки ФОП і особисті картки — це різні гроші: перші оборотні,
     другі свої. Мішати їх в один стовпчик означає щоразу перечитувати
     список, шукаючи очима, де чиє.

     Головна сума завжди СПРАВА, в одній колонці однакової ширини, а
     сірий переклад у гривню — ліворуч від неї. Доти, доки вони стояли
     в порядку «сума, потім сірий», кожен рядок мав свою ширину, і
     стовпчик читався як драбина. */
  const line = ({a,c,r,uah}) => `
    <div class="balrow">
      <span class="nm">${esc(a.title)}${a.masked && a.masked[0]
        ? ` <span class="muted">${esc(a.masked[0])}</span>` : ''}</span>
      <span class="sec">${uah != null && c !== 'UAH'
        ? money(uah) + (r ? ` · курс ${fmt2(r)}` : '') : ''}</span>
      <span class="val">${fmt2(a.balance)} ${esc(CCYSIGN[c] || '₴')}</span>
    </div>`
    /* банка з ціллю: тонкий прогрес просто під рядком — Monobank ціль
       віддає, гріх її не показати. Ширина смуги — частка цілі, відома
       лише тут (єдиний інлайн); заливка й відступи — у #balList. */
    + (a.kind==='jar' && a.goal > 0 ? `
    <div class="meter"><i style="width:${Math.min(100, a.balance/a.goal*100).toFixed(1)}%"></i></div>
    <div class="ovnote xs">${(a.balance/a.goal*100).toFixed(0)}% з ${fmt2(a.goal)} ${esc(CCYSIGN[c] || '₴')}</div>` : '');
  const GROUPS = [
    ['ФОП',     x => x.a.kind === 'fop'],
    ['Картки',  x => x.a.kind !== 'fop' && x.a.kind !== 'jar'],
    ['Банки',   x => x.a.kind === 'jar'],
  ];
  let left = rows.slice(), html = '';
  for(const [name, test] of GROUPS){
    const part = left.filter(test);
    if(!part.length) continue;
    left = left.filter(x => !test(x));
    const sum = part.reduce((n2, x) => n2 + (x.uah ?? 0), 0);
    html += `<div class="balgrp"><span class="nm">${name}</span>
        <span class="sec">${alt(sum) || ''}</span>
        <span class="val">${money(sum)}</span></div>`
      + part.map(line).join('');
  }
  if(left.length) html += `<div class="balgrp"><span class="nm">Інші</span>
      <span class="sec"></span><span class="val"></span></div>` + left.map(line).join('');

  el('balList').innerHTML = html
    + `<div class="balrow baltot">
         <span class="nm"><b>Разом</b></span>
         <span class="sec">${alt(total) || ''}${unknown ? ` · ${unknown} без курсу` : ''}</span>
         <span class="val"><b>${money(total)}</b></span>
       </div>`;
}

/* ── тека з даними ──────────────────────────────────────────────── */
/* Питання «а де взагалі лежить усе, що я нанастроював» має мати
   відповідь у самій апці. Інакше людина боїться чіпати теку. */
const DIR_FILES = [
  ['state.json',    'усі ваші налаштування: власні категорії й підкатегорії, правила, ' +
                    'примітки, підписки, кошториси проєктів, ліміти, виключення, тема'],
  ['mono_raw.json', 'сирі відповіді банку — операції, рахунки, баланси'],
  ['legacy.json',   'знімок історії з Notion'],
  ['fx.json',       'останні курси валют'],
  ['ibkr_raw.json', 'звіт Interactive Brokers'],
  ['binance_raw.json', 'дані Binance'],
  ['inv_cache.json', 'оброблені інвестиції'],
  ['networth.json', 'історія капіталу'],
  ['quotes.json', 'кеш котирувань'],
  ['logos.json', 'кеш логотипів'],
  ['cry_hist.json', 'історія криптовалют'],
  ['nbu_rates.json', 'кеш курсів НБУ'],
];
async function dirShow(){
  const [cur, def] = await Promise.all([D.dir(), D.dirDefault()]);
  el('dirPath').innerHTML = `<code>${esc(cur)}</code>`
    + (cur === def ? ' <span class="muted">· стандартна</span>' : '')
    + (store.get('migrationError','') ? `<p class="warnbox">${esc(store.get('migrationError',''))}</p>` : '');
  el('dirReset').hidden = cur === def;
  /* Той самий вигляд рядків, що й у налаштуваннях: підпис групи, рядки .setrow. */
  el('dirFiles').innerHTML =
    `<div class="setgcap">Що саме там лежить</div>`
    + `<div class="setgrp">` + DIR_FILES.map(([f, d])=>`
        <div class="setrow dirrow"><span class="setrn"><code>${esc(f)}</code></span>
          <span class="setrd">${esc(d)}</span></div>`).join('') + `</div>`
    + `<p class="muted setfoot">
         Токена серед них немає — він ${keyStoreName()}.
         Скопіювати теку = зробити повний бекап; повернути на місце — і все на місці.</p>`;
}

async function dirMove(path){
  try{
    let mode = 'move';
    /* Якщо в цільовій теці вже щось лежить, мовчки затирати не можна:
       це або та сама хмарна тека з іншого комп'ютера, або чужі дані. */
    if(path){
      const peek = await D.dirPeek(path);
      if(!peek.writable){ toastMono('У цю теку не можна писати'); return; }
      if(peek.has_data){
        const pick = await uiPick({
          title:'Там уже є дані «Грошей»',
          text:`У «${path}» лежать файли з даними. Що з ними робити?`,
          options:[
            {v:'adopt', n:'Працювати з тамтешніми',
             h:'поточні лишаться, де були'},
            {v:'overwrite', n:'Перенести туди мої',
             h:'тамтешні буде замінено'}]});
        if(!pick) return;
        mode = pick;
      }
    }
    const r = await D.dirSet(path, mode);
    const ok = await uiConfirm({
      title:'Перезапустити зараз?',
      text: r.used_existing
        ? `Після перезапуску апка працюватиме з даними в «${r.dir}». Поточні дані залишаться у старій теці.`
        : `Після перезапуску апка перенесе актуальні дані в «${r.dir}». До цього вона працює у поточній теці. Старі резервні копії залишаться на місці.`,
      ok:'Перезапустити', danger:false});
    if(ok) D.restart(); else dirShow();
  }catch(e){ toastMono(String(e)); }
}

let MONO_BUSY = false;
async function monoRun(months){
  if(MONO_BUSY) return;
  MONO_BUSY = true;
  el('monoSync').disabled = true; el('monoFull').disabled = true;
  el('monoStop').hidden = false; el('monoStop').textContent = 'Зупинити';
  try{
    const r = await D.sync(months);
    await monoReload();
    el('monoProg').textContent = '';
    const bits = [];
    bits.push(r.added ? `Додано ${r.added} операцій` : 'Нових операцій немає');
    bits.push(`усього ${r.total}`);
    if(r.skipped) bits.push(`${r.skipped} рахунків без руху пропущено`);
    if(r.stopped) bits.push('зупинено — завантажене збережено');
    toastMono(bits.join(' · '));
    if(r.added && !r.stopped) D.notify('Гроші', `Підтягнуто ${r.added} нових операцій`);
  }catch(e){
    el('monoProg').textContent = '';
    toastMono(String(e));
  }
  MONO_BUSY = false;
  el('monoSync').disabled = false; el('monoFull').disabled = false;
  el('monoStop').hidden = true;
}
function toastMono(m){
  const n = el('dataInfo'); if(!n) return;
  const was = n.textContent;
  n.textContent = m; clearTimeout(n._t);
  n._t = setTimeout(()=>{ n.textContent = was; }, 6000);
}
monoWire();
balRender();

/* ── розділ «Телефон» ─────────────────────────────────────────────
   Правду тримає Rust: екран лише перечитує phone_status — при відкритті, на
   подію `phone` і раз на секунду, поки видно QR чи цифри. Відповіді можуть
   прийти не по порядку, тож застосовується тільки новіша за вже показану;
   власна дія піднімає цю межу, щоб давніший стан її не перекрив.
   Дані QR живуть лише в phoneBits і на канві. */
let phoneShown = false, phoneSt = null, phoneSeq = 0, phoneDone = 0, phoneGen = 0;
let phoneBits = null, phoneDeadline = 0, phoneExpired = false, phoneTimer = null;
let phoneInviting = false, phoneSwitching = false, phoneSending = false, phoneStep = null;

const PHONE_WHY = {
  no_app: 'Tailscale не встановлено',
  off: 'Tailscale вимкнено. Увімкніть його — доступ повернеться сам',
  no_addr: 'Tailscale не дав адресу. Доступ повернеться сам, щойно вона зʼявиться',
  old: 'Щоб підключити телефон, оновіть Tailscale до 1.106.5 або новішої',
  port_busy: 'Порт {port} зайняла інша програма',
  keychain: 'macOS не дала прочитати ключ телефона. Натисніть «Спробувати ще раз» і дозвольте доступ',
};
const PHONE_LAST = {
  denied: 'Цифри не збіглися. Покажіть новий код',
  expired: 'Строк минув. Покажіть новий код',
  no_pq: 'Зʼєднання без постквантового захисту. Оновіть Tailscale на iPhone і спробуйте ще раз',
  failed: 'Не вдалося зберегти ключ. Спробуйте ще раз',
};
const PHONE_SNAP = { fx: 'немає курсу валют', broken: 'пошкоджено файл даних',
  no_answer: 'апка не відповіла вчасно', bad: 'не вдалося підготувати знімок' };

function phoneWhen(t){
  const d = new Date(t * 1000);
  const hm = d.toLocaleTimeString('uk-UA', {hour:'2-digit', minute:'2-digit'});
  return d.toDateString() === new Date().toDateString() ? hm
    : d.toLocaleDateString('uk-UA', {day:'2-digit', month:'2-digit'}) + ', ' + hm;
}
function phoneText(id, text){
  const n = el(id);
  n.hidden = !text;
  if(n.textContent !== (text || '')) n.textContent = text || '';
}
function phoneError(e){ phoneText('phoneErr', e ? String(e && e.message || e) : ''); }

function phoneDraw(){
  const c = el('phoneQr'), size = phoneBits.size, bits = phoneBits.bits;
  /* Цілі пікселі екрана на модуль: дробові дали б сірі краї, а на Retina —
     ще й мило. Решта канви — біле тихе поле, не менше 4 модулів. */
  const w = Math.round(196 * (window.devicePixelRatio || 1));
  const px = Math.floor(w / (size + 8)), off = Math.floor((w - px * size) / 2);
  c.width = c.height = w;
  const g = c.getContext('2d');
  g.fillStyle = '#fff'; g.fillRect(0, 0, w, w);
  g.fillStyle = '#000';
  for(let i = 0; i < size * size; i++)
    if(bits[i] === '1') g.fillRect(off + (i % size) * px, off + Math.floor(i / size) * px, px, px);
}
function phoneWipe(){
  phoneBits = null;
  const c = el('phoneQr');
  if(c){ c.width = 0; c.height = 0; }
}
/* Прибрати з екрана й погасити запрошення в Rust. Перехід QR → цифри сюди
   не ходить: там досить phoneWipe, скасування обірвало б підключення. */
function phoneDrop(){
  phoneGen++;
  phoneWipe();
  if(phoneSt) phoneSt.pair = null;
  phoneDone = phoneSeq;
  D.phoneInviteCancel();
}
function phoneLeave(){
  el('phoneCodeI').value = '';
  if(phoneInviting || phoneBits || (phoneSt && phoneSt.pair)) phoneDrop();
  else phoneGen++;                     // діалог коду, відкритий до виходу, вже ні до чого
  phonePaint();
  if(phoneShown) phoneLoad();
}
function phoneSetShow(on){
  if(on === phoneShown) return;
  phoneShown = on;
  if(on){ phoneError(''); phonePaint(); phoneLoad(); }
  else phoneLeave();
}
async function phoneLoad(){
  const n = ++phoneSeq;
  let st;
  try{ st = await D.phoneStatus(); }
  catch(e){ if(n > phoneDone && phoneShown) phoneError(e); return; }
  if(!st || n <= phoneDone || !phoneShown) return;
  phoneDone = n;
  phoneSt = st;
  if(st.pair) phoneDeadline = Date.now() + st.pair.left * 1000;
  /* QR без даних — залишок від запрошення, яке цей екран уже не намалює. */
  if(st.pair && st.pair.step === 'qr' && !phoneBits && !phoneInviting) phoneDrop();
  phonePaint();
}
function phoneTick(){
  if(!phoneSt || !phoneSt.pair) return;
  if(Date.now() >= phoneDeadline){
    phoneExpired = true;
    el('phoneCodeI').value = '';
    phoneDrop();
  }
  phonePaint();
  phoneLoad();
}

function phonePaint(){
  if(!el('phoneBox')) return;
  const st = phoneSt, on = !!(st && st.on), pair = st && st.pair;
  const paired = !!(st && st.paired_at);
  const unsaved = !!(st && st.unsaved);
  /* `old` приходить і окремою ознакою: слухач працює, причини немає, а новий
     телефон підключити не можна. */
  const why = st && (st.why || (st.old ? 'old' : null));
  if(!pair || pair.step !== 'qr') phoneWipe();
  const step = pair && (pair.step === 'code' ? 'code' : phoneBits ? 'qr' : null);
  const linked = !step && paired;
  /* «old» не заважає вже підключеному телефону — лише новому. */
  const trouble = !step && why && why !== 'old' ? why : !step && !paired ? why : null;
  const ready = !step && !paired && !unsaved && !why && on && st.listening;

  const sw = el('phoneOnSw');
  sw.disabled = phoneSwitching;
  if(!phoneSwitching) sw.checked = on;

  /* Стан спокою — один рядок налаштувань; блок нижче відкривається лише на
     підключення, інакше одна кнопка висіла б посеред порожньої картки. */
  /* І при вимкненому доступі: інакше загублений телефон не відʼєднати, не ввімкнувши доступ знову. */
  el('phoneRow').hidden = !(on || paired || unsaved || why === 'keychain');
  let name = 'Телефон не підключено', desc = '';
  if(step){
    name = 'Підключення телефона';
    desc = step === 'qr' ? 'Відскануйте в апці «Гроші» на iPhone' : 'Введіть 6 цифр з телефона';
  } else if(unsaved){
    name = 'Зміну не збережено';
    desc = 'Після перезапуску доступ може повернутися. Дозвольте запис у Keychain';
  } else if(paired){
    name = 'Телефон підключено';
    /* seen_at Mac тримає лише в памʼяті: після перезапуску «звʼязку не було» — неправда. */
    desc = trouble ? PHONE_WHY[trouble].replace('{port}', st.port)
      : !on ? 'Доступ вимкнено: телефон не отримує нових даних'
      : 'З ' + new Date(st.paired_at * 1000).toLocaleDateString('uk-UA')
        + (st.seen_at ? ' · останній звʼязок ' + phoneWhen(st.seen_at) : ' · після запуску апки ще не звертався');
  } else if(trouble){
    if(trouble !== 'old') name = 'Доступу немає';
    desc = PHONE_WHY[trouble].replace('{port}', st.port);
  } else if(on && !st.listening){
    name = 'Вмикаємо доступ…';
  } else if(on){
    desc = PHONE_LAST[phoneExpired ? 'expired' : st.last_pair]
      || 'Відскануйте код в апці на iPhone і введіть шість цифр';
  }
  if(el('phoneName').textContent !== name) el('phoneName').textContent = name;
  if(el('phoneDesc').textContent !== desc) el('phoneDesc').textContent = desc;
  el('phoneDot').hidden = !linked;
  el('phoneDot').className = 'dot ' + (trouble || unsaved ? 'warn' : on ? 'ok' : 'off');
  el('phoneShow').hidden = !ready;
  el('phoneShow').disabled = phoneInviting;
  el('phoneCancel').hidden = !step;
  el('phoneRetryBtn').hidden = !(!step && unsaved || trouble === 'keychain' || trouble === 'port_busy');
  el('phoneRevokeBtn').hidden = !linked;

  el('phoneStage').hidden = !step;
  el('phoneQr').hidden = step !== 'qr';
  const s = Math.max(0, Math.ceil((phoneDeadline - Date.now()) / 1000));
  phoneText('phoneLeft', step === 'qr' ? `Діє ще ${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}` : '');
  el('phoneCodeI').hidden = el('phoneSend').hidden = step !== 'code';
  phoneText('phoneTries', step === 'code' ? 'Лишилося спроб: ' + pair.tries : '');
  /* Фокус — лише в мить переходу до цифр: далі поле людини не чіпаємо. */
  if(step === 'code' && phoneStep !== 'code' && el('modal').hidden && el('lockScreen').hidden)
    el('phoneCodeI').focus({preventScroll:true});
  phoneStep = step;

  el('phoneSnapRow').hidden = !(on && st.snap_why);
  if(on && st.snap_why){
    el('phoneSnapAt').textContent = st.snap_at
      ? 'Телефон бачить дані за ' + phoneWhen(st.snap_at) : 'Телефон ще не отримав даних';
    el('phoneSnapWhy').textContent = 'Причина: ' + (PHONE_SNAP[st.snap_why] || st.snap_why);
  }
  const every = store.get('autoSyncMin', 0), bank = !every || every > 180;
  const bin = !!window.__BOOT__.hasBin && !store.get('autoBinH', 0);
  el('phoneRareRow').hidden = !(on && (bank || bin));
  el('phoneRare').textContent = (bank && bin ? 'Банк і Binance оновлюються рідко'
    : bin ? 'Binance оновлюється лише кнопкою' : 'Банк оновлюється рідко') + ', тож телефон показуватиме старі суми';
  el('phonePinRow').hidden = pinOn();
  el('phoneChangeRow').hidden = !(on && paired);
  for(const [key, id] of [['change', 'phoneChangeSw'], ['ask', 'phoneAskSw']]){
    const csw = el(id);
    csw.disabled = phcSwitching[key];
    if(!phcSwitching[key]) csw.checked = !!(st && st[key]);
  }
  phcLogPaint();

  const need = phoneShown && !!step;
  if(need && !phoneTimer) phoneTimer = setInterval(phoneTick, 1000);
  else if(!need && phoneTimer){ clearInterval(phoneTimer); phoneTimer = null; }
}

/* Код апки йде в Rust разом із командою й ніде не лишається; звіряє його
   Rust. uiAsk не має режиму пароля, тому тип поля міняємо на час вікна.
   null — людина передумала (або відкрите інше вікно). */
async function phoneAskPin(){
  if(!pinOn()) return {pin:null};
  if(uiBusy) return null;
  const p = uiAsk({ title:'Код апки', label:'Код', ok:'Далі',
    text:'Потрібен, щоб дозволити доступ до даних із телефона.' });
  el('modalI').type = 'password';
  const v = await p;
  el('modalI').type = 'text'; el('modalI').value = '';
  return v === null ? null : {pin:v};
}
async function phoneSwitch(want){
  phoneSwitching = true; phoneError(''); phonePaint();
  const gen = phoneGen;
  let a = want ? await phoneAskPin() : {pin:null};
  /* Поки питали код, апка могла замкнутись або людина пішла з розділу. */
  if(a && (!want || gen === phoneGen)){
    try{
      await D.phoneOn(want, a.pin);
      /* Без цього перемикач на мить вернувся б у старе, доки йде новий стан. */
      if(phoneSt) phoneSt.on = want;
    }
    catch(e){ phoneError(e); }
  }
  a = null;
  phoneSwitching = false; phoneDone = phoneSeq;
  phonePaint(); phoneLoad();
}
/* Дозволи на зміни й на питання — як і доступ: код апки лише для вмикання. `key` — поле phone_status. */
const phcSwitching = { change:false, ask:false };
async function phcSwitch(key, want){
  phcSwitching[key] = true; phoneError(''); phonePaint();
  const gen = phoneGen;
  let a = want ? await phoneAskPin() : {pin:null};
  if(a && (!want || gen === phoneGen)){
    try{
      await (key === 'ask' ? D.phoneAskOn(want, a.pin) : D.phoneChangeOn(want, a.pin));
      if(phoneSt) phoneSt[key] = want;
    }
    catch(e){ phoneError(e); }
  }
  a = null;
  phcSwitching[key] = false; phoneDone = phoneSeq;
  phonePaint(); phoneLoad();
  advCcPhone();                      // інакше перший знімок після дозволу прийшов би без вибору моделі
}
async function phoneInviteShow(){
  if(phoneInviting) return;            // інакше другий клік дав би другий код
  phoneInviting = true; phoneExpired = false; phoneError(''); phonePaint();
  const gen = phoneGen;
  let a = await phoneAskPin();
  if(a && gen === phoneGen && phoneShown){
    try{
      const r = await D.phoneInvite(a.pin);
      if(gen !== phoneGen || !phoneShown){ D.phoneInviteCancel(); }
      else {
        phoneBits = {size:r.size, bits:r.bits};
        phoneDeadline = Date.now() + r.left * 1000;
        phoneSt.pair = {step:'qr', left:r.left};
        phoneDraw();
      }
    }catch(e){ phoneError(e); }
  }
  a = null;
  phoneInviting = false; phoneDone = phoneSeq;
  phonePaint();
  if(phoneShown) phoneLoad();
}
async function phoneSubmit(){
  const inp = el('phoneCodeI'), code = inp.value.replace(/\D/g, '');
  if(phoneSending || code.length !== 6) return;
  phoneSending = true; phoneError('');
  inp.readOnly = true;                 // не disabled: фокус лишається в полі
  try{ await D.phoneCode(code); }catch(e){ phoneError(e); }
  inp.value = ''; inp.readOnly = false; inp.focus({preventScroll:true});
  phoneSending = false; phoneDone = phoneSeq;
  phoneLoad();
}
async function phoneDisconnect(){
  const ok = await uiConfirm({title:'Відʼєднати телефон?', ok:'Відʼєднати', danger:true,
    text:'Він перестане отримувати дані. Щоб повернути, знадобиться новий код.'});
  if(!ok) return;
  phoneError('');
  /* Помилку показуємо словами й перечитуємо стан: без збереження не можна
     обіцяти, що телефон відʼєднано. */
  try{ await D.phoneRevoke(); }catch(e){ phoneError(e); }
  phoneDone = phoneSeq; phoneLoad();
}
function phoneWire(){
  const box = el('phoneBox'); if(!box) return;
  /* Синхронно, до першого малювання колонки: інакше setSecNorm викинув би
     збережений розділ «Телефон» на перший. */
  box.hidden = !IS_MAC;
  if(!IS_MAC) return;
  el('phoneOnSw').onchange = e => phoneSwitch(e.target.checked);
  el('phoneChangeSw').onchange = e => phcSwitch('change', e.target.checked);
  el('phoneAskSw').onchange = e => phcSwitch('ask', e.target.checked);
  el('phoneShow').onclick = phoneInviteShow;
  el('phoneCancel').onclick = ()=>{ el('phoneCodeI').value = ''; phoneDrop(); phonePaint(); phoneLoad(); };
  el('phoneRetryBtn').onclick = async ()=>{
    phoneError('');
    try{ await D.phoneRetry(); }catch(e){ phoneError(e); }
    phoneDone = phoneSeq; phoneLoad();
  };
  el('phoneRevokeBtn').onclick = phoneDisconnect;
  el('phoneSend').onclick = phoneSubmit;
  const inp = el('phoneCodeI');
  inp.oninput = ()=>{
    const d = inp.value.replace(/\D/g, '').slice(0, 6);
    inp.value = d.length > 3 ? d.slice(0, 3) + ' ' + d.slice(3) : d;
  };
  inp.onkeydown = e => { if(e.key === 'Enter'){ e.preventDefault(); phoneSubmit(); } };
  el('phoneRareGo').onclick = ()=>go2set('run');
  el('phonePinGo').onclick = ()=>go2set('priv');
  if(D.onPhone) D.onPhone(()=>{ if(phoneShown) phoneLoad(); });
  /* Шаблон кличе гачки звідси, а не за іменем функції: замок на старті спрацьовує
     раніше за цей код, а функції вже видно на window — і вони впали б на
     ще не оголошених змінних, зупинивши запуск. */
  window.phoneHooks = {show: phoneSetShow, leave: phoneLeave};
}
phoneWire();


/* ═══════════════════════ КОМАНДИ CLAUDE (inbox/) ═══════════════════════
   MCP-сервер із GROSHI_WRITE=1 кладе команду файлом у <тека даних>/inbox/,
   Rust забирає її й шле сюди подією (src-tauri/src/inbox.rs). Застосовуємо
   тут, бо лише вебвʼю тримає PROJ/INVCLOG у памʼяті: запис повз нього
   затерся б наступним pjSave(). Усе, що прийшло, — неперевірене введення:
   числа в межах, дати справжні, рядки обрізані, проєкт і рахунок мусять
   існувати. Застосовуємо без питань (людина хоче, щоб Claude робив сам,
   зокрема з телефона), але видно: тост, сповіщення при схованому вікні й
   запис «Claude: …» у журналі проєкту. Повтор того самого id (апка впала
   між застосуванням і відповіддю) пропускаємо — памʼять у inboxDone. */
const INBOX_BY = 'Claude';
const inboxFail = m => { throw new Error(m); };
function inboxStr(v, name, max, need){
  if(v === undefined || v === null || v === ''){ if(need) inboxFail(`Потрібне поле «${name}»`); return ''; }
  if(typeof v !== 'string') inboxFail(`«${name}» має бути текстом`);
  const s = v.replace(/[\u0000-\u001f\u007f]/g, ' ').trim();
  if(need && !s) inboxFail(`Потрібне поле «${name}»`);
  if(s.length > max) inboxFail(`«${name}» задовге (більше ${max} символів)`);
  return s;
}
/* Без округлення: числа з телефона лягають так, як зі своєї форми Mac. */
function inboxRange(v, name, max, min = 0){
  const n = typeof v === 'number' ? v : NaN;
  if(!Number.isFinite(n) || n < min || n > max) inboxFail(`«${name}» має бути числом від ${min} до ${max}`);
  return n;
}
function inboxNum(v, name, max, dflt){
  if(v === undefined || v === null || v === '') return dflt;
  return Math.round(inboxRange(v, name, max) * 100) / 100;
}
const inboxRowId = i => 'r' + Date.now() + '_' + i;
function inboxDate(v, name){
  if(v === undefined || v === null || v === '') return todayISO();
  if(typeof v !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(v)
     || new Date(v + 'T12:00:00Z').toISOString().slice(0,10) !== v) inboxFail(`«${name}» — дата у форматі РРРР-ММ-ДД`);
  return v;
}
function inboxProject(ref){
  const s = inboxStr(ref, 'project', 200, true);
  const byId = PROJ.find(p=>p.id === s);
  if(byId) return byId;
  const hits = PROJ.filter(p=>String(p.name).toLowerCase() === s.toLowerCase());
  if(hits.length === 1) return hits[0];
  if(hits.length > 1) inboxFail(`Назва «${s}» неоднозначна: ${hits.map(p=>`${p.id} (${p.client})`).join(', ')}. Вкажи id.`);
  inboxFail(`Проєкту «${s}» немає. Список — інструмент estimates.`);
}
function inboxRows(rows, p){
  if(rows === undefined) return [];
  if(!Array.isArray(rows)) inboxFail('rows має бути списком');
  if(rows.length > 100) inboxFail('Не більше 100 рядків за раз');
  const types = PJ_TYPES.length ? PJ_TYPES : PJ_TYPES_BASE;
  return rows.map((x, i)=>{
    if(!x || typeof x !== 'object') inboxFail(`Рядок ${i+1}: має бути обʼєктом`);
    const want = x.type === undefined ? 'Other' : inboxStr(x.type, `рядок ${i+1}: type`, 60, true);
    const ty = types.find(t=>t.k.toLowerCase() === want.toLowerCase() || String(t.n).toLowerCase() === want.toLowerCase());
    if(!ty) inboxFail(`Рядок ${i+1}: невідомий тип «${want}». Є: ${types.map(t=>t.k).join(', ')}`);
    const unit = x.unit === undefined ? 'd' : x.unit;
    if(unit !== 'd' && unit !== 'u') inboxFail(`Рядок ${i+1}: unit — d або u`);
    const r = { id: inboxRowId(i), task: inboxStr(x.task, `рядок ${i+1}: task`, 120, true), type: ty.k,
      rate: inboxNum(x.rate, `рядок ${i+1}: rate`, 100000, +p.rate || 0),
      days: inboxNum(x.days, `рядок ${i+1}: days`, 3650, 0),
      ot:   unit === 'u' ? 0 : inboxNum(x.ot, `рядок ${i+1}: ot`, 3650, 0),
      ind:  inboxNum(x.ind, `рядок ${i+1}: ind`, 10000000, 0),
      note: inboxStr(x.note, `рядок ${i+1}: note`, 300, false) };
    if(unit === 'u') r.unit = 'u';
    return r;
  });
}
/* fmt0_/fmt2_, а не fmt/fmt2: режим скріншоту маскує суми, а Claude потрібні цифри. */
const inboxTot = p => `$${fmt0_(Math.round(pjSum(p, pjUSD)))} чисті / $${fmt0_(Math.round(pjSum(p, pjTax)))} з податком`;
/* Старий кошторис повністю йде в журнал проєкту: відновити можна звідти,
   зникнення без сліду немає. */
const inboxRowsWas = rows => rows.map(r => `${r.task} [${r.type}] ${pjQty(r)} ${r.unit === 'u' ? 'од.' : 'дн.'} × $${+r.rate||0}`
  + `${+r.ot && r.unit !== 'u' ? ` (з них ОТ ${+r.ot})` : ''}${+r.ind ? ` + $${+r.ind}` : ''}${r.note ? ` · ${r.note}` : ''}`);
function inboxRedraw(){
  try{ renderProjects(); }catch(e){}
  try{ if(typeof renderInvcLog === 'function') renderInvcLog(); }catch(e){}
}

const INBOX_OPS = {
  estimate_create(a){
    const client = inboxStr(a.client, 'client', 120, true);
    const name = inboxStr(a.name, 'name', 120, true);
    /* Ставку, податок і курс без явних значень беремо з останнього проєкту
       цього клієнта: так робить і кнопка «+ Проєкт» (від поточного). */
    const base = [...PROJ].reverse().find(p=>p.client === client) || pjCur() || {};
    const n = { id:'p' + Date.now(), client, name, status:'active',
      rate: inboxNum(a.rate, 'rate', 100000, +base.rate || 300),
      tax:  inboxNum(a.tax, 'tax', 100, base.tax === undefined ? 6 : +base.tax),
      usd:  inboxNum(a.usd, 'usd', 10000, +base.usd || 45), rows: [] };
    n.rows = inboxRows(a.rows, n);
    PROJ.push(n); PJ_FOLD.delete(client);
    pjLog(n, `${INBOX_BY}: проєкт створено`, true);
    pjSave();
    return `Кошторис «${name}» для ${client} створено (id ${n.id}): ${n.rows.length} рядк., ${inboxTot(n)}.`;
  },
  estimate_add_rows(a){
    const p = inboxProject(a.project);
    const rows = inboxRows(a.rows, p);
    if(!rows.length) inboxFail('Немає рядків для додавання');
    p.rows.push(...rows);
    pjLog(p, `${INBOX_BY}: додано ${rows.length} рядк. (${rows.map(r=>r.task).join(', ')})`, true);
    pjSave();
    return `До «${p.name}» додано ${rows.length} рядк. Тепер: ${inboxTot(p)}.`;
  },
  /* Переробка прорахунку: «прибрати три рядки, поставити чотири». Додавати
     вміли й раніше, а прибирати — ні, і Claude лишалось лише керувати
     екраном. Старі рядки повністю йдуть у журнал проєкту: відновити можна
     звідти, зникнення без сліду немає. */
  estimate_set_rows(a){
    const p = inboxProject(a.project);
    const rows = inboxRows(a.rows, p);
    if(!rows.length) inboxFail('Потрібен хоча б один рядок; очистити кошторис повністю можна лише руками в апці');
    const was = inboxRowsWas(p.rows);
    const before = inboxTot(p);
    p.rows = rows;
    pjLog(p, `${INBOX_BY}: рядки замінено (${rows.length}). Було${was.length ? ': ' + was.join('; ') : ' порожньо'} — ${before}`, true);
    pjSave();
    const live = INVCLOG.filter(x => x.pj === p.id && invcLive(x));
    return `У «${p.name}» тепер ${rows.length} рядк.: ${inboxTot(p)} (було ${before}). Старі рядки — у журналі проєкту.`
      + (live.length ? ` Увага: виставлений рахунок ${live.map(x=>x.no).join(', ')} лишився на стару суму — за потреби виставити новий з replace_unpaid: true.` : '');
  },
  project_status(a){
    const p = inboxProject(a.project);
    if(!PJ_ST[a.status]) inboxFail('status — active, done або paid');
    const date = a.status === 'paid' ? inboxDate(a.date, 'date') : null;
    p.status = a.status;
    if(date) p.paidAt = date; else delete p.paidAt;
    pjLog(p, `${INBOX_BY}: стан — ${PJ_ST[a.status].n}${date ? ' ' + date : ''}`, true);
    pjSave();
    return `«${p.name}»: ${PJ_ST[a.status].n}${date ? ' ' + date : ''}.`;
  },
  invoice_create(a){
    const p = inboxProject(a.project);
    if(!p.rows.length) inboxFail('У кошторисі немає рядків — нема з чого зібрати рахунок');
    const c = CLIENTS[p.client];
    if(!c || !c.name) inboxFail(`Немає реквізитів клієнта «${p.client}». Перший рахунок цьому клієнту створіть в апці — далі реквізити підставлятимуться самі.`);
    if(!BIZPROF.length) inboxFail('Не заповнені мої реквізити (профіль ФОП) в апці');
    const prof = a.profile === undefined ? store.get('bizCur', BIZPROF[0].label) : inboxStr(a.profile, 'profile', 120, true);
    if(!BIZPROF.some(b=>b.label === prof) && a.profile !== undefined)
      inboxFail(`Немає профілю «${prof}». Є: ${BIZPROF.map(b=>b.label).join(', ')}`);
    const ccy = a.ccy === undefined ? (c.ccy || 'USD') : a.ccy;
    if(!['USD','EUR','UAH'].includes(ccy)) inboxFail('ccy — USD, EUR або UAH');
    const FMTS = Object.values(INVC_FORMATS);
    const fmtv = a.format === undefined ? (c.fmt || FMTS[0]) : FMTS.find(f=>f.toLowerCase() === String(a.format).toLowerCase());
    if(!fmtv) inboxFail(`format — один з: ${FMTS.join('; ')}`);
    if(a.prices !== undefined && a.prices !== 'net' && a.prices !== 'with_tax') inboxFail('prices — net або with_tax');
    const prior = INVCLOG.filter(x => x.pj === p.id && invcLive(x));
    if(prior.length && typeof a.replace_unpaid !== 'boolean')
      inboxFail(`По проєкту вже є неоплачений рахунок (${prior.map(x=>`${x.no} на ${x.total} ${x.ccy}`).join('; ')}). Вкажи replace_unpaid: true (це правка старого) або false (окремий платіж).`);
    const r = { no: invcNo(), date: inboxDate(a.date, 'date'),
      prof: BIZPROF.some(b=>b.label === prof) ? prof : BIZPROF[0].label,
      cname: c.name, creg: c.reg || '', caddr: c.addr || '', agr: c.agr || '', agrd: c.agrd || '',
      ccy, fmt: fmtv,
      wtax: INVC_PRICES(p)[a.prices === 'with_tax' ? 'with_tax' : 'net'] };
    const out = invoiceCreate(p, r, a.replace_unpaid ? prior : [], INBOX_BY);
    const msg = `Рахунок ${out.inv.no} від ${r.date} на ${fmt2_(out.total)} ${ccy} для ${c.name} («${p.name}») виставлено; проєкт чекає оплати.`
      + (prior.length ? (a.replace_unpaid ? ` Замінено: ${prior.map(x=>x.no).join(', ')}.` : ' Попередні рахунки теж чекають оплати.') : '');
    /* Чекаємо файл: на macOS PDF ще немає, і замість нього ляже .html —
       Claude має назвати справжній файл, а не обіцяти PDF. */
    return Promise.resolve(out.saved).then(path => msg + (path
      ? ` Файл на компʼютері: ${path}`
      : ' Файл рахунку зберегти не вдалося — рахунок у журналі є, файл можна зібрати з апки.'));
  },
  invoice_paid(a){
    const no = inboxStr(a.invoice, 'invoice', 40, true);
    const inv = INVCLOG.find(x=>String(x.no).toLowerCase() === no.toLowerCase());
    if(!inv) inboxFail(`Рахунку ${no} в журналі немає`);
    if(typeof a.paid !== 'boolean') inboxFail('paid — true або false');
    if(a.paid){ inv.paid = { date: inboxDate(a.date, 'date'), auto:false }; invcSyncStatus(inv, 'paid'); }
    else { invcUnpay(inv); invcSyncStatus(inv); }
    const p = invcProjOf(inv);
    if(p) pjLog(p, `${INBOX_BY}: ${inv.no} ${a.paid ? 'оплачено ' + inv.paid.date : '— оплату знято'}`, true);
    store.set('invcLog', INVCLOG); pjSave();
    return `${inv.no} (${inv.client}, ${inv.total} ${inv.ccy}): ${a.paid ? 'оплачено ' + inv.paid.date : 'позначку оплати знято'}`
      + (p ? `; проєкт «${p.name}» — ${pjSt(p).n}.` : '.');
  },
};

async function inboxRun(list){
  const done = store.get('inboxDone', []);
  for(const item of Array.isArray(list) ? list : []){
    const id = item && item.id, cmd = item && item.cmd;
    if(typeof id !== 'string') continue;
    let res;
    if(done.includes(id)) res = { ok:true, msg:'Уже застосовано раніше' };
    else try{
      if(!cmd || cmd.v !== 1 || !Object.prototype.hasOwnProperty.call(INBOX_OPS, cmd.op))
        inboxFail(`Невідома команда «${cmd && cmd.op}»`);
      const args = cmd.args && typeof cmd.args === 'object' && !Array.isArray(cmd.args) ? cmd.args : {};
      res = { ok:true, msg: await INBOX_OPS[cmd.op](args) };
      done.push(id); if(done.length > 200) done.splice(0, done.length - 200);
      store.set('inboxDone', done);
    }catch(e){ res = { ok:false, msg: String(e && e.message || e) }; }
    /* Окремо від застосування: збій тосту чи сповіщення після вже зробленої
       зміни дав би Claude «не застосовано» — і він повторив би, задвоївши. */
    if(res.ok) try{
      appToast(`${INBOX_BY}: ${res.msg}`);
      if(document.hidden) D.notify('Гроші · ' + INBOX_BY, res.msg);
    }catch(e){}
    try{ await D.inboxResult(id, res); }catch(e){}
  }
  inboxRedraw();
}
/* Пакети — строго по черзі: invoice_create чекає збереження файла, а Rust
   шле нову подію кожні 2 с. Паралельні inboxRun читали б старий inboxDone
   і перетирали один одного — захист від повтору id зникав би. */
let INBOX_Q = Promise.resolve();
if(D.onInbox){ D.onInbox(list=>{ INBOX_Q = INBOX_Q.then(()=>inboxRun(list)).catch(()=>{}); }); D.inboxReady(); }

/* ═══════════════════════ ЗМІНИ З ТЕЛЕФОНА ═══════════════════════
   Rust шле подію `phone-change` з командою `{n, id, change}` і чекає на одну
   відповідь: `phoneApply` (один запис усіх ключів) або `phoneRefuse`. Тип і межі
   команди вже перевірив Rust, тут перевіряється те, що знає лише Mac: чи не
   змінили те саме, чи вільний номер, чи є реквізити.

   Зміну складаємо на копіях даних і лише записане на диск переносимо в памʼять.
   Тож невдалий запис не лишає в памʼяті нічого, а правку, яку людина встигла
   зробити, поки йшов запис, перенесення не стирає. */
const PHC_BY = 'Телефон';
const PHC_LAST = 200, PHC_BYTES = 1024 * 1024, PHC_DOC = 2 * 1024 * 1024;
/* Відмова словами протоколу: без назв і сум. */
class PhoneNo extends Error{ constructor(code, why){ super(code); this.code = code; this.why = why; } }
const phcNo = (code, why) => { throw new PhoneNo(code, why); };
/* Спільні з Claude перевірки відповідають реченням, а телефон чує лише назву
   поля: довге пояснення обірвало б відповідь. */
const phcCheck = (field, fn) => { try{ return fn(); }catch(e){ return phcNo('invalid', field); } };
const phcText = (v, field, max) => phcCheck(field, () => inboxStr(v, field, max, true));
const phcNum = (v, field, max, min) => phcCheck(field, () => inboxRange(v, field, max, min));
const phcDate = (v, field) => phcCheck(field, () => {
  const d = inboxDate(v, field);
  if(!v || parseDateUA(d) !== d) throw new Error(field);
  return d;
});
const phcBytes = v => new TextEncoder().encode(typeof v === 'string' ? v : JSON.stringify(v)).length;
const phcCopy = v => v === undefined ? undefined : JSON.parse(JSON.stringify(v));

/* ── копії даних і перенесення в памʼять ── */
/* Ручні операції — ті самі обʼєкти, що в TX, а на них кеш catOf/subOf/hay (`_c`, `_s`,
   `_h`): у копію й на диск він не їде. */
const phcBare = t => Object.fromEntries(Object.entries(t).filter(([k]) => k[0] !== '_'));
const phcWorld = () => phcCopy({ projects: PROJ, invcLog: INVCLOG, clientsDB: CLIENTS, invSeq: INVSEQ,
  subsOn: SUBS_ON, subsOff: [...SUBS_OFF], subsMan: SUBS_MAN,
  txCats: TXCAT, rules: RULES, txNotes: TXNOTE, txTags: TXTAG, txDebts: TXDEBT, debtsMan: DEBTM,
  refunds: RFN, manualTx: MANUAL.map(phcBare),
  bizCur: store.get('bizCur', null), projFold: [...PJ_FOLD], phoneDone: store.get('phoneDone', []) });
const phcSame = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const phcObj = v => !!v && typeof v === 'object' && !Array.isArray(v);
/* Правило не має номера, тож його впізнає умова: без ключа правка, зроблена на Mac
   під час запису, мовчки викинула б правило з телефона. */
const phcKey = x => {
  if(!phcObj(x)) return undefined;
  const k = x.id ?? x.no ?? x.key ?? (x.t === undefined ? undefined : x.t + '|' + x.txt);
  if(k !== undefined || x.cat === undefined || !(x.match || x.acc || x.amt || x.dir)) return k;
  return 'rule:' + JSON.stringify([x.match, x.acc, x.amt, x.dir]);
};

/* Тристороннє злиття: те, що команда змінила (was → now), переноситься в cur на
   місці (обробники тримають ті самі обʼєкти); те, що людина тим часом змінила
   сама, лишається її. */
function phcMerge(cur, was, now){
  if(phcSame(was, now)) return cur;
  if(phcObj(cur) && phcObj(was) && phcObj(now)){
    for(const k of new Set([...Object.keys(was), ...Object.keys(now)])){
      if(phcSame(was[k], now[k])) continue;
      if(k in cur && k in was && k in now) cur[k] = phcMerge(cur[k], was[k], now[k]);
      else if(phcSame(cur[k], was[k])){ if(k in now) cur[k] = now[k]; else delete cur[k]; }
    }
    return cur;
  }
  if(Array.isArray(cur) && Array.isArray(was) && Array.isArray(now)){
    const maps = [cur, was, now].map(a => new Map(a.map(x => [phcKey(x), x])));
    /* За ключем — лише коли він є в кожного й не повторюється. */
    if([cur, was, now].every((a, i) => maps[i].size === a.length && !maps[i].has(undefined))){
      const [mc, mw, mn] = maps, out = [];
      for(const x of now){
        const k = phcKey(x);
        if(!mw.has(k)) out.push(mc.has(k) ? mc.get(k) : x);
        else if(mc.has(k)) out.push(phcMerge(mc.get(k), mw.get(k), x));
      }
      cur.forEach((x, i) => {
        const k = phcKey(x);
        if(!mn.has(k) && !(mw.has(k) && phcSame(x, mw.get(k)))) out.splice(Math.min(i, out.length), 0, x);
      });
      cur.splice(0, cur.length, ...out);
      return cur;
    }
  }
  return phcSame(cur, was) ? now : cur;
}

/* written — це вже на диску (зміна з телефона); інакше (кнопка «Скасувати» на
   Mac) пишемо звичайним шляхом. */
function phcCommit(was, now, written){
  const moved = k => !phcSame(was[k], now[k]);
  const ops = ['txCats', 'rules', 'refunds', 'manualTx'].some(moved);
  /* Кеш на ручних операціях заважав би злиттю: видалену вважало б зміненою на Mac. */
  if(moved('manualTx')) invalidate();
  const put = (k, v, w) => { if(written && phcSame(v, w)) store.committed(k, v); else store.set(k, v); };
  for(const k of Object.keys(was)){
    if(phcSame(was[k], now[k])) continue;
    if(k === 'phoneDone') put(k, now[k], now[k]);
    else if(k === 'bizCur'){ if(phcSame(store.get(k, null), was[k])) put(k, now[k], now[k]); }
    else if(k === 'projFold' || k === 'subsOff'){
      const live = k === 'subsOff' ? SUBS_OFF : PJ_FOLD;
      was[k].filter(c => !now[k].includes(c)).forEach(c => live.delete(c));
      now[k].filter(c => !was[k].includes(c)).forEach(c => live.add(c));
      put(k, [...live], now[k]);
    } else {
      const live = { projects: PROJ, invcLog: INVCLOG, clientsDB: CLIENTS, invSeq: INVSEQ,
        subsOn: SUBS_ON, subsMan: SUBS_MAN, txCats: TXCAT, rules: RULES, txNotes: TXNOTE, txTags: TXTAG,
        txDebts: TXDEBT, debtsMan: DEBTM, refunds: RFN, manualTx: MANUAL }[k];
      const got = phcMerge(live, was[k], now[k]);
      if(got !== live){                  // список без ключів: заміна цілком, теж на місці
        if(Array.isArray(live)) live.splice(0, live.length, ...got);
        else { Object.keys(live).forEach(x => delete live[x]); Object.assign(live, got); }
      }
      put(k, live, now[k]);
    }
  }
  if(moved('manualTx')) phcSyncTx(was.manualTx, now.manualTx);
  if(ops){ invalidate(); invalidateSubs(); dpInvalidate(); }
  _txSub = null;                       // «операція → підписка» рахується з тих самих правок
  phcSeen(was, now);
}
/* TX і MANUAL тримають ті самі обʼєкти: додане зʼявляється в обох, прибране — зникає з обох. */
function phcSyncTx(was, now){
  const ids = a => new Set(a.map(x => x.id)), before = ids(was), after = ids(now);
  for(const id of before){
    if(after.has(id) || MANUAL.some(m => m.id === id)) continue;
    const i = TX.findIndex(t => t.id === id);
    if(i >= 0) TX.splice(i, 1);
    if(S.openRow === id) S.openRow = null;
  }
  for(const m of MANUAL) if(!before.has(m.id) && after.has(m.id) && !TX.includes(m)) TX.push(m);
}
/* Що перемалювати: назбирується, поки Mac чекає з перемальовуванням. */
const phcClean = () => ({ ops: false, debts: false, ids: new Set() });
let PHC_PAINT = phcClean();
/* Банк відповідає раз на хвилину. Прохання за проханням із телефона тримали б його зайнятим,
   і кнопки оновлення на Mac не дочекались би своєї черги. */
const PHC_BANK_REST = 2 * 60000;
let PHC_BANKED = -Infinity;
function phcSeen(was, now){
  const ids = new Set();
  for(const k of ['txNotes', 'txTags', 'txDebts'])
    for(const id of new Set([...Object.keys(was[k]), ...Object.keys(now[k])]))
      if(!phcSame(was[k][id], now[k][id])){ ids.add(id); PHC_PAINT.ids.add(id); }
  /* Поле примітки, якого людина не чіпала, отримує новий текст одразу: інакше вихід
     із нього записав би старий назад. */
  for(const ta of document.querySelectorAll('[data-note]')){
    const id = ta.dataset.note;
    if(ids.has(id) && ta.value === (was.txNotes[id] || '')) ta.value = txNote(id);
  }
  const moved = k => !phcSame(was[k], now[k]);
  if(['txCats', 'rules', 'refunds', 'manualTx'].some(moved)) PHC_PAINT.ops = true;
  /* Значок ✎ у рядку зʼявляється й зникає разом із приміткою — як і після поля на Mac. */
  if([...ids].some(id => !was.txNotes[id] !== !now.txNotes[id])) PHC_PAINT.ops = true;
  if(moved('debtsMan')) PHC_PAINT.debts = true;
}

/* Те, що вже набране в полі кошторису, але Mac ще не прийняв (подія change не
   пройшла): відбиток мусить його бачити, інакше телефон затер би правку. */
let PHC_TYPED = null;
document.addEventListener('input', e => { PHC_TYPED = e.target; }, true);
document.addEventListener('change', () => { PHC_TYPED = null; }, true);
function phcTyped(p){
  const a = document.activeElement;
  if(!p || !a || a !== PHC_TYPED || p !== pjCur() || !a.closest('#pjOneView')) return p;
  const c = phcCopy(p);
  const head = { pjName:'name', pjClient:'client', pjRate:'rate', pjTax:'tax', pjUsd:'usd' }[a.id];
  if(head){
    c[head] = head === 'name' || head === 'client'
      ? (a.value.trim() || (head === 'client' ? PJ_NOCLIENT : '—')) : (parseFloat(a.value) || 0);
    return c;
  }
  const tr = a.closest('tr[data-r]'), f = a.dataset.f, r = tr && c.rows.find(x => x.id === tr.dataset.r);
  if(r && f) r[f] = f === 'task' || f === 'note' ? a.value : (parseFloat(a.value) || 0);
  return c;
}
const phcUnchanged = (p, mark) => pjMark(phcTyped(PROJ.find(x => x.id === p.id))) === mark;

function phcProject(w, id){
  const hits = w.projects.filter(p => p.id === id);
  if(!hits.length) phcNo('missing');
  if(hits.length > 1) phcNo('changed');       // дві копії одного номера: яку змінювати, невідомо
  return hits[0];
}
const phcInvoice = (w, no) => w.invcLog.find(x => x.no === no) || phcNo('missing');
const phcPaidAt = x => x ? parseDateUA(x.date) || x.date : null;
const phcStatus = p => Object.hasOwn(PJ_ST, p.status) ? p.status : 'active';
const phcState = p => p ? { status: p.status, paidAt: p.paidAt } : null;
function phcPutState(p, s){
  if(s.status === undefined) delete p.status; else p.status = s.status;
  if(s.paidAt === undefined) delete p.paidAt; else p.paidAt = s.paidAt;
}
const phcName = p => `${p.client} · ${p.name}`;
/* Неоплачені рахунки проєкту. Кошторис і стан можна скасувати, лише поки вони ті
   самі: інакше проєкт із живим рахунком повернувся б «у роботу» чи до іншої суми. */
const phcOpen = (w, id) => w.invcLog.filter(x => x.pj === id && invcLive(x)).map(x => String(x.no)).sort();
const phcEstimate = p => ({ project: p.id, mark: pjMark(p), usd: pjSum(p, pjUSD),
  taxed: pjSum(p, pjTax), uah: pjSum(p, pjUAH) });
const phcMoney = x => ({ invoice: x.no, project: x.pj || null, total: Number.isFinite(x.total) ? x.total : null,
  ccy: ['USD','EUR','UAH'].includes(x.ccy) ? x.ccy : null });
function phcDoc(x){
  const html = x && invoiceDocHtml(x);
  return html && phcBytes(html) <= PHC_DOC ? html : null;
}
function phcFreeNo(w){
  const y = new Date().getFullYear();
  let k = w.invSeq[y] || 0, no;
  do no = `INV-${y}-${String(++k).padStart(3, '0')}`; while(w.invcLog.some(x => x.no === no));
  return no;
}

/* Операція за номером зі знімка. Двічі той самий — яку міняти, невідомо. */
function phcOp(id){
  const hits = TX.filter(t => t.id === id);
  if(!hits.length) phcNo('missing');
  if(hits.length > 1) phcNo('changed');
  return hits[0];
}
const phcCat = (c, s) => s && s !== c ? `${c} / ${s}` : c;
const phcPut = (map, id, v) => { if(v == null) delete map[id]; else map[id] = phcCopy(v); };
function phcTagText(w, id){
  const k = w.txTags[id], d = w.txDebts[id];
  if(!TAGN[k]) return 'без мітки';
  return k === 'debt' ? ['борг', d && d.who, d && d.back && 'повернуто'].filter(Boolean).join(' · ') : TAGN[k];
}
/* Примітку саме цієї операції зараз набирають: команда затерла б недописане. */
const phcNoteTyped = id => { const a = document.activeElement;
  return !!a && a === PHC_TYPED && a.dataset.note === id && a.value.trim() !== txNote(id); };
/* Як у Rust: керівні знаки й напрямок письма заборонені, розрив рядка — можна. */
const PHC_BAD = /(?!\n)[\p{Cc}\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069]/u;

/* ── команди ── Кожна міняє лише копію w і повертає квитанцію, запис для списку
   «Зміни з телефона» (`u` — чим скасувати) та, за потреби, документ. */
const PHC_OPS = {
  project_save(w, a){
    const isNew = a.id == null;
    let p = null;
    if(!isNew){
      p = phcProject(w, a.id);
      if(!phcUnchanged(p, a.mark)) phcNo('changed');
    }
    const client = a.client == null && p ? p.client : phcText(a.client, 'client', 120);
    const name = a.name == null && p ? p.name : phcText(a.name, 'name', 120);
    const rate = phcNum(a.rate, 'rate', 100000), tax = phcNum(a.tax, 'tax', 100), usd = phcNum(a.usd, 'usd', 10000);
    if(!Array.isArray(a.rows) || a.rows.length > 100 || (!isNew && !a.rows.length)) phcNo('invalid', 'rows');
    const types = phoneTypes([...w.projects, ...(Array.isArray(PJ_TPL) ? PJ_TPL : [])]
      .flatMap(x => phoneRows(x && x.rows).map(r => r.kind)));
    const seen = new Set();
    const rows = a.rows.map((x, i) => {
      const old = x.id == null ? null : p && p.rows.find(r => r.id === x.id);
      if(x.id != null && !old) phcNo('changed');
      if(old && seen.has(x.id)) phcNo('invalid', 'rows.id');
      seen.add(x.id);
      /* Тип, якого вже немає в переліку, дозволено лише лишити як був. */
      if(!types.has(x.kind) && !(old && old.type === x.kind)) phcNo('invalid', 'rows.kind');
      if(x.unit !== 'd' && x.unit !== 'u') phcNo('invalid', 'rows.unit');
      const v = { rate: phcNum(x.rate, 'rows.rate', 100000), days: phcNum(x.days, 'rows.days', 3650),
        ot: x.unit === 'u' ? 0 : phcNum(x.ot, 'rows.ot', 3650), ind: phcNum(x.ind, 'rows.ind', 1e7, -1e7) };
      const note = x.note == null ? null : phcCheck('rows.note', () => inboxStr(x.note, 'note', 300, false));
      if(!old){
        const r = { id: inboxRowId(i), task: phcText(x.task, 'rows.task', 120), type: x.kind, ...v, note: note || '' };
        if(x.unit === 'u') r.unit = 'u';
        return r;
      }
      /* Копія наявного: поля, яких телефон не знає, лишаються; однакові
         значення не переписуються, щоб не міняти їхній вигляд. */
      const r = { ...old };
      if(x.task != null) r.task = phcText(x.task, 'rows.task', 120);
      if(x.kind !== old.type) r.type = x.kind;
      if(x.unit !== (old.unit === 'u' ? 'u' : 'd')) r.unit = x.unit;
      /* Овертайм одиниць не рахується, але лишається на випадок повернення в дні. */
      for(const f of ['rate', 'days', 'ot', 'ind'])
        if(!(f === 'ot' && x.unit === 'u') && (+old[f] || 0) !== v[f]) r[f] = v[f];
      if(note != null && note !== (old.note || '')) r.note = note;
      return r;
    });
    if(isNew){
      let k = Date.now();
      while(w.projects.some(x => x.id === 'p' + k)) k++;
      const n = { id: 'p' + k, client, name, status:'active', rate, tax, usd, rows };
      w.projects.push(n);
      const folded = w.projFold.includes(client);
      w.projFold = w.projFold.filter(c => c !== client);
      pjLog(n, `${PHC_BY}: проєкт створено`, true);
      return { receipt: phcEstimate(n), entry: { name: phcName(n), was: null, now: pjSum(n, pjTax),
        u: { id: n.id, created: true, folded, mark: pjMark(n), open: phcOpen(w, n.id) } } };
    }
    const before = {};
    for(const f of ['client', 'name', 'rate', 'tax', 'usd', 'rows']) if(f in p) before[f] = p[f];
    const markWas = pjMark(p), tot = inboxTot(p), wasTaxed = pjSum(p, pjTax), list = inboxRowsWas(p.rows);
    const head = `«${phcName(p)}», ставка ${p.rate}, податок ${p.tax}%, курс ${p.usd}`;
    if(a.client != null) p.client = client;
    if(a.name != null) p.name = name;
    for(const [f, v] of [['rate', rate], ['tax', tax], ['usd', usd]]) if((+p[f] || 0) !== v) p[f] = v;
    p.rows = rows;
    if(pjMark(p) === markWas) return { receipt: phcEstimate(p) };    // нічого не змінилось
    pjLog(p, `${PHC_BY}: кошторис змінено. Було ${head}; рядки: ${list.length ? list.join('; ') : 'порожньо'} — ${tot}`, true);
    return { receipt: phcEstimate(p), entry: { name: phcName(p), was: wasTaxed, now: pjSum(p, pjTax),
      u: { id: p.id, was: before, mark: pjMark(p), open: phcOpen(w, p.id) } } };
  },

  project_status(w, a){
    const p = phcProject(w, a.id);
    if(phcStatus(p) !== a.was) phcNo('changed');
    if(!Object.hasOwn(PJ_ST, a.to)) phcNo('invalid', 'to');
    const date = a.to === 'paid' ? phcDate(a.date, 'date') : null;
    const was = phcState(p);
    p.status = a.to;
    if(date) p.paidAt = date; else delete p.paidAt;
    pjLog(p, `${PHC_BY}: стан — ${PJ_ST[a.to].n}${date ? ' ' + date : ''}`, true);
    return { receipt: { project: p.id, mark: pjMark(p) },
      entry: { name: phcName(p), was: a.was, now: a.to,
        u: { id: p.id, was, now: phcState(p), open: phcOpen(w, p.id) } } };
  },

  invoice_paid(w, a){
    const inv = phcInvoice(w, a.no);
    if(phcPaidAt(inv.paid) !== a.was) phcNo('changed');
    const to = a.to == null ? null : phcDate(a.to, 'to');
    const p = invcProjOf(inv, w.projects);
    const u = { no: inv.no, paid: phcCopy(inv.paid) ?? null, noTx: inv.noTx, was: phcState(p) };
    if(to){ inv.paid = { date: to, auto:false }; invcSyncStatus(inv, 'paid', w.projects, w.invcLog); }
    else { invcUnpay(inv); invcSyncStatus(inv, undefined, w.projects, w.invcLog); }
    if(p) pjLog(p, `${PHC_BY}: ${inv.no} ${to ? 'оплачено ' + to : '— оплату знято'}`, true);
    u.after = phcCopy(inv.paid);
    u.now = phcState(p);
    return { receipt: phcMoney(inv), entry: { name: inv.no, was: a.was, now: to, u } };
  },

  invoice_create(w, a){
    const p = phcProject(w, a.project);
    if(!phcUnchanged(p, a.mark)) phcNo('changed');
    const live = w.invcLog.filter(x => x.pj === p.id && invcLive(x)), open = phcOpen(w, p.id);
    if(!phcSame(open, [...a.open].sort())) phcNo('changed');
    if(!p.rows.length) phcNo('invalid', 'rows');
    const no = phcText(a.no, 'no', 40);
    if(w.invcLog.some(x => String(x.no).toLowerCase() === no.toLowerCase())) phcNo('number_taken', phcFreeNo(w));
    const date = phcDate(a.date, 'date');
    /* Невідомий профіль або два з однією назвою — відмова: перший із них міг би
       віддати не той IBAN, а телефон їх не розрізняє. */
    const same = BIZPROF.filter(b => b.label === a.profile), biz = same[0];
    if(same.length !== 1) phcNo('invalid', 'profile');
    const c = w.clientsDB[p.client] || {};
    const cname = a.cname ?? c.name ?? '', creg = a.creg ?? c.reg ?? '', caddr = a.caddr ?? c.addr ?? '';
    const agr = a.agr ?? c.agr ?? '', agrd = a.agrd ?? c.agrd ?? '';
    if(!cname) phcNo('invalid', 'cname');
    if(!['USD','EUR','UAH'].includes(a.ccy)) phcNo('invalid', 'ccy');
    if(a.ccy === 'EUR'){
      /* Курс, за яким телефон показав суму; розійшовся з нинішнім — знімок застарів. */
      const now = invcEur();
      if(!now || !(Math.abs(a.eur - now) <= now * 0.02)) phcNo('changed');
    }
    if(a.ccy === 'UAH' && !(+p.usd)) phcNo('invalid', 'usd');
    const fmtv = Object.hasOwn(INVC_FORMATS, a.format) ? INVC_FORMATS[a.format] : phcNo('invalid', 'format');
    const prices = INVC_PRICES(p);
    const wtax = Object.hasOwn(prices, a.prices) ? prices[a.prices] : phcNo('invalid', 'prices');
    const r = { no, date, prof: biz.label, cname, creg, ccy: a.ccy, caddr, agr, agrd, wtax, fmt: fmtv };
    if(a.ccy === 'EUR') r.eur = a.eur;
    const built = invoiceBuild(p, r);
    const replaceOf = a.replace ? live : [];
    const u = { no, pj: p.id, open, voided: replaceOf.map(o => ({ no: o.no, void: o.void || null })),
      client: p.client === PJ_NOCLIENT ? null : p.client, was: phcState(p) };
    u.clientWas = u.client ? phcCopy(w.clientsDB[u.client]) ?? null : null;
    const done = invoiceApply(w, p, r, built, replaceOf, PHC_BY);
    w.bizCur = built.biz.label;
    u.clientNow = u.client ? phcCopy(w.clientsDB[u.client]) : null;
    u.now = phcState(p);
    return { receipt: { ...phcMoney(done.inv), mark: pjMark(p) },
      doc: phcBytes(built.html) <= PHC_DOC ? built.html : null,
      file: () => invoiceSave(no, built.html),
      entry: { name: no, was: null, now: { total: built.total, ccy: r.ccy }, u } };
  },

  invoice_doc(w, a){
    const inv = phcInvoice(w, a.no);
    return { receipt: phcMoney(inv), doc: phcDoc(inv) || phcNo('missing') };
  },

  /* Телефон називає підписку відбитком і каже, якою її бачила людина. Списання могли
     прийти чи підписку могли повернути вже після знімка: тоді дата, яку вибрали,
     нічого не означає, і телефон має показати нове. */
  subscription_restore(w, a){
    const s = phoneSubBy(a.key) || phcNo('missing');
    if(!!s.off !== a.off || !s.confirmed || (!s.off && s.live) || s.live !== (a.next == null)) phcNo('changed');
    const next = a.next == null ? null : phcDate(a.next, 'next');
    if(next && next < todayISO()) phcNo('invalid', 'next');
    const u = { key: s.key, was: phcSub(w, s.key) };
    subBack(w, s.key, next && subLastFromNext(s.period, next));
    u.now = phcSub(w, s.key);
    return { receipt: {}, entry: { name: s.merchant, was: s.off ? 'off' : 'stopped', now: 'on', u } };
  },

  /* Лише свою: «Ні» для знайденої — окреме рішення, його телефон не просить. */
  subscription_off(w, a){
    const s = phoneSubBy(a.key) || phcNo('missing');
    if(s.off || !s.confirmed || s.live !== a.live) phcNo('changed');
    const u = { key: s.key, was: phcSub(w, s.key) };
    w.subsOff.push(s.key);
    u.now = phcSub(w, s.key);
    return { receipt: {}, entry: { name: s.merchant, was: s.live ? 'on' : 'stopped', now: 'off', u } };
  },

  /* «Схоже на підписку»: «так» — своя без правок, «ні» — вимкнена, як кнопки на Mac. */
  subscription_find(w, a){
    const s = phoneSubBy(a.key) || phcNo('missing');
    if(s.confirmed || s.off) phcNo('changed');
    const u = { key: s.key, was: phcSub(w, s.key) };
    if(a.mine) w.subsOn[s.key] = {}; else w.subsOff.push(s.key);
    u.now = phcSub(w, s.key);
    return { receipt: {}, entry: { name: s.merchant, was: 'find', now: a.mine ? 'on' : 'off', u } };
  },

  subscription_save(w, a){
    const per = a.period == null ? null
      : SUB_PERIODS.some(p => p.k === a.period) ? a.period : phcNo('invalid', 'period');
    let price = null;
    if(a.price != null){
      if(!['UAH','USD','EUR','PLN','GBP'].includes(a.price.ccy)) phcNo('invalid', 'ccy');
      const sum = phcNum(a.price.amount, 'price', 1e9);
      if(!(sum > 0)) phcNo('invalid', 'price');
      price = subMoney(a.price.ccy, sum);
    }
    const next = a.next == null ? null : phcDate(a.next, 'next');
    if(next && next < todayISO()) phcNo('invalid', 'next');
    const name = a.name == null ? null : phcText(a.name, 'name', 120);
    const cat = a.cat == null ? null : phcText(a.cat, 'cat', 120);
    const note = a.note == null ? null : phcCheck('note', () => inboxStr(a.note, 'note', 300, false));
    const said = price && `${fmt2_(a.price.amount)} ${a.price.ccy}`;
    if(a.key == null){
      for(const [field, v] of [['name', name], ['price', price], ['period', per], ['next', next], ['cat', cat]])
        if(v == null) phcNo('invalid', field);
      let k = Date.now();
      while(w.subsMan.some(m => m.key === 'man:' + k)) k++;
      const row = { key: 'man:' + k, merchant: name, amount: price.amount, period: per, ccy: price.ccy,
        famt: price.famt, last: subLastFromNext(per, next), cat, txIds: [], note: note || '' };
      w.subsMan.push(row);
      return { receipt: {}, entry: { name, was: null, now: `${said} · ${perOf(per).n}`,
        u: { key: row.key, made: phcCopy(row) } } };
    }
    const s = phoneSubBy(a.key) || phcNo('missing');
    if(s.off || !s.confirmed || phoneSubTerms(s) !== a.mark) phcNo('changed');
    const patch = {}, was = [], now = [];
    const note2 = (from, to) => { was.push(from); now.push(to); };
    if(name != null){ patch.merchant = name; note2(s.merchant, name); }
    if(price){
      Object.assign(patch, price);
      note2(`${fmt2_(s.ccy && s.ccy !== 'UAH' && s.famt > 0 ? s.famt : s.amount)} ${s.ccy || 'UAH'}`, said);
    }
    if(per){ patch.period = per; note2(perOf(s.period).n, perOf(per).n); }
    if(next) note2(s.next || '—', next);
    if(cat != null){ patch.cat = cat; note2(s.cat || '—', cat); }
    if(note != null){ patch.note = note; note2('попередня примітка', 'нова примітка'); }
    /* Дату останнього списання міняють лише дата чи період: від суми чи назви вона не залежить. */
    if(next) patch.last = subLastFromNext(per || s.period, next);
    else if(per) patch.last = subLastFromNext(per, s.next || todayISO());
    const u = { key: s.key, was: phcSub(w, s.key) };
    subPut(w, s.key, patch);
    u.now = phcSub(w, s.key);
    return { receipt: {}, entry: { name: name || s.merchant, was: was.join(' · '), now: now.join(' · '), u } };
  },

  op_category(w, a){
    const t = phcOp(a.op);
    const cat = phcText(a.cat, 'cat', 120), sub = a.sub == null ? cat : phcText(a.sub, 'sub', 120);
    const was = phcCat(catOf(t), subOf(t));
    if(a.like == null){
      const u = { op: t.id, was: w.txCats[t.id] ?? null, now: [cat, sub] };
      w.txCats[t.id] = [cat, sub];
      return { receipt: { count: 1 }, entry: { name: t.merchant, was, now: phcCat(cat, sub), u } };
    }
    const cond = { match: phcText(a.like, 'like', 120) };
    if(cond.match.length < 3 || !ruleTest(cond, t)) phcNo('invalid', 'like');
    /* Витіснені правила з місцями й стерті позначки — щоб скасувати саме це. */
    const gone = w.rules.map((r, i) => [i, r]).filter(([, r]) => ruleSame(r, cond));
    const old = { ...w.txCats };
    const { rule, hits } = ruleAdd(w, cond, cat, sub);
    const wiped = Object.fromEntries(hits.filter(x => Object.hasOwn(old, x.id)).map(x => [x.id, old[x.id]]));
    return { receipt: { count: hits.length }, entry: { name: t.merchant, was,
      now: `${phcCat(cat, sub)} · ${nOps(hits.length)}`, u: { op: t.id, rule, gone, wiped } } };
  },

  op_note(w, a){
    const t = phcOp(a.op);
    if(typeof a.note !== 'string' || a.note.length > 300 || PHC_BAD.test(a.note)) phcNo('invalid', 'note');
    const cur = w.txNotes[t.id] || '';
    if((a.was != null && cur !== a.was) || phcNoteTyped(t.id)) phcNo('changed');
    notePut(w.txNotes, t.id, a.note);
    const u = { op: t.id, was: cur, now: w.txNotes[t.id] || '' };
    return { receipt: {}, entry: { name: t.merchant, was: cur ? 'попередня' : 'без примітки',
      now: u.now ? 'нова' : 'без примітки', u } };
  },

  op_tag(w, a){
    const t = phcOp(a.op);
    if(t.dir !== 'expense' || (a.tag != null && !tagChips(t).some(([k]) => k === a.tag))) phcNo('invalid', 'tag');
    if(a.who != null && a.tag !== 'debt') phcNo('invalid', 'who');
    const who = a.who == null ? null : phcCheck('who', () => inboxStr(a.who, 'who', 40, false));
    const pair = () => phcCopy([w.txTags[t.id] ?? null, w.txDebts[t.id] ?? null]);
    const u = { op: t.id, was: pair() }, was = phcTagText(w, t.id);
    tagPut(w.txTags, w.txDebts, t.id, a.tag ?? '');
    if(who != null && who !== (w.txDebts[t.id]?.who || '')) debtPut(w.txDebts, t.id, { who });
    u.now = pair();
    return { receipt: {}, entry: { name: t.merchant, was, now: phcTagText(w, t.id), u } };
  },

  op_refund(w, a){
    const t = phcOp(a.op);
    if(t.dir !== 'income') phcNo('invalid', 'op');
    let src = null;
    if(a.of != null){
      if(!a.refund) phcNo('invalid', 'of');
      src = phcOp(a.of);
      if(!refundFits(src, t)) phcNo('invalid', 'of');
    }
    const pair = () => phcCopy([w.refunds[t.id] ?? null, w.txCats[t.id] ?? null]);
    const u = { op: t.id, was: pair() }, word = v => v ? 'повернення' : 'не повернення';
    const was = word(rfn(t));
    if(a.refund) refundPut(w, t, src ? src.id : null); else w.refunds[t.id] = 0;
    u.now = pair();
    return { receipt: {}, entry: { name: t.merchant, was, now: word(a.refund), u } };
  },

  debt_add(w, a){
    const who = phcText(a.who, 'who', 40);
    const amount = Math.round(phcNum(a.amount, 'amount', 1e9) * 100) / 100;
    if(!(amount > 0)) phcNo('invalid', 'amount');
    const date = phcDate(a.date, 'date');
    const note = a.note == null ? '' : phcText(a.note, 'note', 300);
    let k = Date.now();
    while(w.debtsMan.some(x => x.id === 'dm:' + k)) k++;
    const row = { id: 'dm:' + k, who, amount, date, note, back: false };
    w.debtsMan.push(row);
    return { receipt: {}, entry: { name: who, was: null, now: `${fmt2_(amount)} ₴`,
      u: { id: row.id, made: phcCopy(row) } } };
  },

  debt_back(w, a){
    const hits = debtItems().filter(x => hash16(x.id) === a.key);
    if(!hits.length) phcNo('missing');
    if(hits.length > 1) phcNo('changed');
    const x = hits[0];
    if(x.back === a.back) phcNo('changed');
    const u = { id: x.id, was: phcDebtRec(w, x.id) };
    debtBackPut(w.debtsMan, w.txDebts, x.id, a.back);
    u.now = phcDebtRec(w, x.id);
    const word = v => v ? 'повернуто' : 'винні';
    return { receipt: {}, entry: { name: x.who || 'Без імені', was: word(x.back), now: word(a.back), u } };
  },

  cash_add(w, a){
    const name = phcText(a.name, 'name', 120), cat = phcText(a.cat, 'cat', 120);
    const sub = a.sub == null ? null : phcText(a.sub, 'sub', 120);
    const date = phcDate(a.date, 'date');
    if(date > todayISO()) phcNo('invalid', 'date');
    const k = ['UAH','USD','EUR'].includes(a.ccy) ? fxOf(a.ccy) : 0;
    if(!(k > 0)) phcNo('invalid', 'ccy');
    const sum = phcNum(a.amount, 'amount', 1e9);
    const uah = Math.round(sum * k * 100) / 100;
    if(!(uah > 0)) phcNo('invalid', 'amount');
    const row = manualRow({ date, name, uah, income: !!a.income, cat, sub });
    w.manualTx.push(row);
    return { receipt: { uah }, entry: { name: row.merchant, was: null,
      now: `${a.income ? '+' : '−'}${fmt2_(sum)} ${a.ccy}`, u: { id: row.id, made: phcCopy(row) } } };
  },

  /* Лише додане вручну: банківська однаково повернулася б із виписки. Оплачений нею рахунок
     лишився б оплаченим нічим, тож спершу треба зняти оплату. */
  op_delete(w, a){
    const t = phcOp(a.op), at = w.manualTx.findIndex(m => m.id === t.id);
    if(!t.manual || at < 0) phcNo('invalid', 'op');
    if(w.invcLog.some(x => x.paid && x.paid.tx === t.id)) phcNo('invalid', 'paid');
    if(phcNoteTyped(t.id)) phcNo('changed');
    const u = { at, row: phcCopy(w.manualTx[at]), cat: w.txCats[t.id] ?? null };
    manualCut(w, t.id);
    return { receipt: {}, entry: { name: t.merchant,
      was: `${t.dir === 'income' ? '+' : '−'}${fmt2_(t.amount)} UAH`, now: 'видалено', u } };
  },

  /* Нічого не міняє, тож у список змін не пишеться; сам синк стартує після відповіді. */
  bank_sync(){
    if(!(window.__BOOT__ && window.__BOOT__.hasToken)) phcNo('missing');
    if(performance.now() - PHC_BANKED < PHC_BANK_REST) phcNo('changed');
    return { receipt: {}, sync: true };
  },

  undo(w, a){
    const e = w.phoneDone.find(x => x.id === a.of);
    if(!e) phcNo('missing');
    const receipt = phcUndoIn(w, a.of);
    return { receipt, entry: { of: a.of, kind: e.k, name: e.name, was: e.now, now: e.was } };
  },
};

/* Що стан памʼятає про «повернуто»: у ручного боргу — прапорець, у боргу за операцією — запис. */
const phcDebtRec = (w, id) => phcCopy(id.startsWith('dm:')
  ? w.debtsMan.find(m => m.id === id)?.back : w.txDebts[id]) ?? null;

/* Усе, що про одну підписку памʼятає стан; `null` — запису немає. */
const phcSub = (w, key) => phcCopy({ off: w.subsOff.includes(key),
  own: (key.startsWith('man:') ? w.subsMan.find(m => m.key === key) : w.subsOn[key]) ?? null });

/* Одна функція на скасування з телефона й кнопкою на Mac. Скасовується лише
   доти, доки те саме не змінили вдруге: інакше пізніша правка зникла б. */
const PHC_UNDO = {
  project_save(w, u){
    const at = w.projects.findIndex(p => p.id === u.id);
    if(at < 0) phcNo('changed');
    const p = w.projects[at];
    if(!phcUnchanged(p, u.mark) || !phcSame(phcOpen(w, p.id), u.open)) phcNo('changed');
    if(u.created){
      if(phcStatus(p) !== 'active' || w.invcLog.some(x => x.pj === p.id)) phcNo('changed');
      w.projects.splice(at, 1);
      if(u.folded) w.projFold.push(p.client);
      return { project: p.id };
    }
    for(const f of ['client', 'name', 'rate', 'tax', 'usd', 'rows'])
      if(f in u.was) p[f] = phcCopy(u.was[f]); else delete p[f];
    pjLog(p, `${PHC_BY}: зміну кошторису скасовано`, true);
    return phcEstimate(p);
  },
  project_status(w, u){
    const p = w.projects.find(x => x.id === u.id);
    if(!p || !phcSame(phcState(p), u.now) || !phcSame(phcOpen(w, p.id), u.open)) phcNo('changed');
    phcPutState(p, u.was);
    pjLog(p, `${PHC_BY}: зміну стану скасовано`, true);
    return { project: p.id, mark: pjMark(p) };
  },
  invoice_paid(w, u){
    const inv = w.invcLog.find(x => x.no === u.no);
    if(!inv || !phcSame(inv.paid ?? null, u.after ?? null)) phcNo('changed');
    const p = invcProjOf(inv, w.projects);
    if(p && u.now && !phcSame(phcState(p), u.now)) phcNo('changed');
    /* Надходження, що закривало рахунок, відтоді видалили: він став би оплаченим нічим. */
    const tx = String(u.paid?.tx || '');
    if(tx.startsWith('man_') && !w.manualTx.some(m => m.id === tx)) phcNo('changed');
    inv.paid = phcCopy(u.paid);
    if(u.noTx === undefined) delete inv.noTx; else inv.noTx = u.noTx;
    if(p && u.was){ phcPutState(p, u.was); pjLog(p, `${PHC_BY}: ${inv.no} — зміну оплати скасовано`, true); }
    return phcMoney(inv);
  },
  subscription_restore(w, u){
    if(!phcSame(phcSub(w, u.key), u.now)) phcNo('changed');
    w.subsOff = w.subsOff.filter(k => k !== u.key);
    if(u.was.off) w.subsOff.push(u.key);
    const at = w.subsMan.findIndex(m => m.key === u.key);
    if(at >= 0) w.subsMan[at] = phcCopy(u.was.own);
    else if(u.was.own) w.subsOn[u.key] = phcCopy(u.was.own); else delete w.subsOn[u.key];
    return {};
  },
  /* Рахунок не видаляється (клієнт міг його вже отримати), і номер не
     повертається: новий стає «не рахується», замінені знову чекають. */
  invoice_create(w, u){
    const inv = w.invcLog.find(x => x.no === u.no);
    if(!inv || inv.void || inv.paid) phcNo('changed');
    inv.void = { date: todayISO() };
    for(const v of u.voided){
      const o = w.invcLog.find(x => x.no === v.no);
      if(o && o.void && o.void.by === u.no){ if(v.void) o.void = v.void; else delete o.void; }
    }
    const p = w.projects.find(x => x.id === u.pj);
    /* Стан і запис клієнта повертаємо, лише коли їх не змінили після рахунку й на
       них не спирається новіший рахунок: він чекав би оплати за проєктом «у роботі». */
    if(p){
      if(phcSame(phcState(p), u.now) && phcSame(phcOpen(w, p.id), u.open)) phcPutState(p, u.was);
      pjLog(p, `${PHC_BY}: ${u.no} скасовано`, true);
    }
    const later = w.invcLog.slice(0, w.invcLog.indexOf(inv))
      .some(x => !x.void && invcProjOf(x, w.projects)?.client === u.client);
    if(u.client && !later && phcSame(w.clientsDB[u.client], u.clientNow)){
      if(u.clientWas) w.clientsDB[u.client] = u.clientWas; else delete w.clientsDB[u.client];
    }
    return phcMoney(inv);
  },
};
/* В обидва боки — те саме: повернути, що памʼятав стан про цю підписку. */
PHC_UNDO.subscription_off = PHC_UNDO.subscription_find = PHC_UNDO.subscription_restore;
/* Нову підписку прибираємо, лише поки її не міняли. */
PHC_UNDO.subscription_save = (w, u) => {
  if(!u.made) return PHC_UNDO.subscription_restore(w, u);
  const at = w.subsMan.findIndex(m => m.key === u.key);
  if(at < 0 || !phcSame(w.subsMan[at], u.made) || w.subsOff.includes(u.key)) phcNo('changed');
  w.subsMan.splice(at, 1);
  return {};
};
Object.assign(PHC_UNDO, {
  op_category(w, u){
    if(!u.rule){
      if(!phcSame(w.txCats[u.op] ?? null, u.now)) phcNo('changed');
      phcPut(w.txCats, u.op, u.was);
      return {};
    }
    const at = w.rules.findIndex(r => phcSame(r, u.rule));
    if(at < 0) phcNo('changed');
    w.rules.splice(at, 1);
    /* Перше правило сильніше. Новіші за скасоване (їх `at`) лишаються попереду: інакше
       повернуте старе забрало б операції в правила, якого ніхто не чіпав. */
    for(const [i, r] of u.gone) w.rules.splice(Math.min(at + i, w.rules.length), 0, phcCopy(r));
    /* Позначку, поставлену вже після правила, не затираємо. */
    for(const [id, v] of Object.entries(u.wiped)) if(!Object.hasOwn(w.txCats, id)) w.txCats[id] = phcCopy(v);
    return {};
  },
  op_note(w, u){
    if((w.txNotes[u.op] || '') !== u.now) phcNo('changed');
    phcPut(w.txNotes, u.op, u.was || null);
    return {};
  },
  op_tag(w, u){
    if(!phcSame([w.txTags[u.op] ?? null, w.txDebts[u.op] ?? null], u.now)) phcNo('changed');
    phcPut(w.txTags, u.op, u.was[0]);
    phcPut(w.txDebts, u.op, u.was[1]);
    return {};
  },
  op_refund(w, u){
    if(!phcSame([w.refunds[u.op] ?? null, w.txCats[u.op] ?? null], u.now)) phcNo('changed');
    phcPut(w.refunds, u.op, u.was[0]);
    phcPut(w.txCats, u.op, u.was[1]);
    return {};
  },
  debt_add(w, u){
    const at = w.debtsMan.findIndex(x => x.id === u.id);
    if(at < 0 || !phcSame(w.debtsMan[at], u.made)) phcNo('changed');
    w.debtsMan.splice(at, 1);
    return {};
  },
  debt_back(w, u){
    if(!phcSame(phcDebtRec(w, u.id), u.now)) phcNo('changed');
    if(!u.id.startsWith('dm:')) phcPut(w.txDebts, u.id, u.was);
    else w.debtsMan.find(m => m.id === u.id).back = !!u.was;
    return {};
  },
  /* Прибираємо, лише поки запис той самий і на нього нічого не навішено: інакше
     разом з операцією зникли б і правки людини. */
  cash_add(w, u){
    const at = w.manualTx.findIndex(m => m.id === u.id);
    const hung = [w.txCats, w.txNotes, w.txTags, w.txDebts, w.refunds].some(m => Object.hasOwn(m, u.id))
      || Object.values(w.refunds).includes(u.id)
      || w.invcLog.some(x => x.paid && x.paid.tx === u.id)       // інакше рахунок лишився б оплаченим нічим
      || [...Object.values(w.subsOn), ...w.subsMan].some(s => s && (s.txIds || []).includes(u.id));
    if(at < 0 || !phcSame(w.manualTx[at], u.made) || hung) phcNo('changed');
    w.manualTx.splice(at, 1);
    return {};
  },
  op_delete(w, u){
    if(w.manualTx.some(m => m.id === u.row.id)) phcNo('changed');
    w.manualTx.splice(Math.min(u.at, w.manualTx.length), 0, phcCopy(u.row));
    /* Видалення ключ стерло, тож наявний — новіший: його повернуло скасування правила. */
    if(!Object.hasOwn(w.txCats, u.row.id)) phcPut(w.txCats, u.row.id, u.cat);
    return {};
  },
});
function phcUndoIn(w, of){
  const e = w.phoneDone.find(x => x.id === of);
  if(!e) phcNo('missing');
  if(e.kind || e.of) phcNo('invalid', 'of');        // скасування не скасовується
  if(e.undone) phcNo('changed');
  if(!e.u) phcNo('missing');                       // дані скасування вже витіснені новішими
  const receipt = PHC_UNDO[e.k](w, e.u);
  e.undone = true;
  return receipt;
}

/* Дані скасування тримаємо, доки весь список вміщається в мегабайт: далі
   найстаріші лишаються в списку, але скасувати їх уже нема чим. */
function phcTrim(list){
  list = list.slice(-PHC_LAST);
  let size = phcBytes(list);
  for(const e of list){
    if(size <= PHC_BYTES) break;
    if(e.u){ size -= phcBytes(e.u) + 5; delete e.u; }
  }
  return list;
}

function phcJob(w, id, change){
  const prior = w.phoneDone.find(x => x.id === id);
  /* Поки телефон не знав відповіді, зміну вже скасували кнопкою на Mac. */
  if(prior && prior.undone) phcNo('changed');
  /* Повтор номера: та сама квитанція без жодної зміни, документ — наново. */
  if(prior) return { receipt: prior.receipt, doc: prior.k === 'invoice_create' && !prior.of
    ? phcDoc(w.invcLog.find(x => x.no === prior.receipt.invoice)) : null };
  const kind = change && Object.keys(change)[0];
  if(!Object.hasOwn(PHC_OPS, kind)) phcNo('invalid', 'kind');
  const res = PHC_OPS[kind](w, change[kind]);
  if(res.entry) w.phoneDone = phcTrim([...w.phoneDone,
    { id, at: new Date().toISOString(), k: kind, receipt: res.receipt, ...res.entry }]);
  res.kind = kind;
  return res;
}

const PHC_SAID = { project_save:'кошторис збережено', project_status:'стан проєкту змінено',
  invoice_create:'рахунок виставлено', invoice_paid:'оплату оновлено',
  subscription_restore:'підписку відновлено', subscription_off:'підписку вимкнено',
  subscription_find:'відповідь про підписку збережено', subscription_save:'підписку збережено',
  op_category:'категорію змінено', op_note:'примітку змінено', op_tag:'мітку змінено',
  op_refund:'повернення позначено', debt_add:'борг додано', debt_back:'борг оновлено',
  cash_add:'операцію додано', op_delete:'операцію видалено', undo:'зміну скасовано' };

/* Поки йде запис зміни, знімок чекає: Rust відповідає телефонові одразу після
   диска, той тут же просить дані, і прохання випереджає phcCommit — телефон
   побачив би список без щойно виставленого рахунку. */
let PHC_WRITING = null;

async function phcRun(cmd){
  const n = cmd && cmd.n;
  if(typeof n !== 'number') return;
  const refuse = async (code, why) => { try{ await D.phoneRefuse(n, code, why); }catch(e){} };
  let held = false, job = null, written;
  try{
    held = await storeHold();
    if(!held){ await refuse('not_saved'); return; }
    const was = phcWorld(), now = phcWorld();
    const res = phcJob(now, cmd.id, cmd.change);
    const set = {};
    for(const k of Object.keys(now)) if(!phcSame(was[k], now[k])) set[k] = now[k];
    PHC_WRITING = new Promise(r => { written = r; });
    try{ await D.phoneApply(n, todayISO(), set, res.receipt, res.doc); }
    /* Rust на помилку відповідає сам; відмова слідом нічого не змінить, а коли
       запит до нього не дійшов, телефон не чекатиме до строку. */
    catch(e){ await refuse('not_saved'); return; }
    phcCommit(was, now, true);
    job = res;
  }catch(e){
    await refuse(e instanceof PhoneNo ? e.code : 'not_ready', e instanceof PhoneNo ? e.why : undefined);
  }finally{
    if(written){ PHC_WRITING = null; written(); }
    if(held) storeRelease();
  }
  /* Банк оновлюється довго й сам показує хід: чекати його в черзі команд означало б
     тримати всі наступні. Уже оновлює — monoRun вийде одразу. */
  if(job && job.sync) monoRun(0).finally(() => { PHC_BANKED = performance.now(); });
  /* Окремо від запису, як і в команд Claude: збій тосту чи файла після вже
     зробленої зміни не має її скасовувати. Без сум і назв. */
  if(!job || !PHC_SAID[job.kind]) return;
  try{
    phcRedraw();
    const msg = `${PHC_BY}: ${PHC_SAID[job.kind]}`;
    appToast(msg);
    if(document.hidden) D.notify('Гроші', msg);
    if(job.file) await job.file();
  }catch(e){}
}
if(D.onPhoneChange) D.onPhoneChange(c => { INBOX_Q = INBOX_Q.then(() => phcRun(c)).catch(() => {}); });

/* Mac не смикається: доки курсор у полі кошторису чи рахунку, перемальовування
   чекає, поки поле втратить фокус. */
const phcTyping = () => { const a = document.activeElement;
  return !!a && (a.matches('[data-note],[data-dwho]')
    || a.matches('input:not([type=checkbox]),textarea') && !!a.closest('#pjOneView, #modal')); };
const phcLater = () => setTimeout(phcRedraw, 0);
function phcRedraw(){
  document.removeEventListener('focusout', phcLater);
  if(phcTyping()){ document.addEventListener('focusout', phcLater); return; }
  inboxRedraw();
  try{ bizUi(); }catch(e){}
  try{ renderSubs(); }catch(e){}
  const paint = PHC_PAINT;
  PHC_PAINT = phcClean();
  try{ if(paint.ops) render(); }catch(e){}
  try{ paint.ids.forEach(id => syncTagUi(id)); if(paint.debts || paint.ids.size) renderDebts(); }catch(e){}
  phcLogPaint();
}

/* ── список «Зміни з телефона» ── Вузли живуть між малюваннями; текст лише через
   textContent: назви прийшли з телефона. */
function phcLine(e){
  const kind = e.kind || e.k;
  const sum = v => v == null ? '—' : usd(v);
  const paid = v => v ? 'оплачено ' + v : 'не оплачено';
  const st = v => PJ_ST[v] ? PJ_ST[v].n : '—';
  const bill = v => v ? `${fmt2(v.total)} ${v.ccy}` : '—';
  const sub = v => ({ off:'вимкнена', stopped:'зупинена', on:'активна', find:'знайдена' })[v] || '—';
  /* Решта видів тримає у `was`/`now` уже готові слова: що саме було, знає лише команда.
     Суми в них справжні, тож режим скріншоту ховає їх тут, а не під час запису. */
  const said = v => v == null ? '—' : scrnTxt(v);
  const [title, show] = ({ project_status: ['Стан', st], invoice_paid: ['Оплата', paid],
    invoice_create: ['Рахунок', bill], subscription_restore: ['Підписка', sub], subscription_off: ['Підписка', sub],
    subscription_find: ['Підписка', sub], subscription_save: ['Підписка', said], op_category: ['Категорія', said],
    op_note: ['Примітка', said], op_tag: ['Мітка', said], op_refund: ['Повернення', said],
    debt_add: ['Борг', said], debt_back: ['Борг', said], cash_add: ['Готівка', said],
    op_delete: ['Видалення', said] })[kind] || ['Кошторис', sum];
  return { title: `${e.of ? 'Скасування: ' + title.toLowerCase() : title} · ${e.name}`,
    text: `${pjLogDate(e.at)} · ${show(e.was)} → ${show(e.now)}${e.undone ? ' · скасовано' : ''}` };
}
function phcLogPaint(){
  const box = el('phoneLog'); if(!box) return;
  const list = store.get('phoneDone', []).slice(-100).reverse();
  el('phoneLogCap').hidden = box.hidden = !list.length;
  const old = new Map([...box.children].map(n => [n.dataset.id, n]));
  list.forEach((e, i) => {
    let row = old.get(e.id);
    if(row) old.delete(e.id);
    else {
      row = document.createElement('div');
      row.className = 'setrow'; row.dataset.id = e.id;
      row.innerHTML = '<div class="setrt"><b class="setrn"></b><div class="setrd"></div></div>'
        + '<div class="setctl"><button class="btn sm">Скасувати</button></div>';
      row.querySelector('button').onclick = () => phcMacUndo(e.id);
    }
    const line = phcLine(e);
    pjSetTxt(row.querySelector('.setrn'), line.title);
    pjSetTxt(row.querySelector('.setrd'), line.text);
    row.querySelector('button').disabled = !e.u || !!e.undone;
    if(box.children[i] !== row) box.insertBefore(row, box.children[i] || null);
  });
  old.forEach(n => n.remove());
}
function phcMacUndo(of){
  INBOX_Q = INBOX_Q.then(() => {
    const was = phcWorld(), now = phcWorld();
    try{ phcUndoIn(now, of); }
    catch(e){
      appToast(e.code === 'changed' ? 'Не скасовано: це вже змінили ще раз' : 'Не вдалося скасувати');
      return;
    }
    phcCommit(was, now, false);
    phcRedraw();
    appToast('Зміну з телефона скасовано');
  }).catch(() => {});
}

/* ═══════════════════════ ТЕЛЕФОН ═══════════════════════
   Rust просить знімок подією, а не чекає на зміни: курс, свіжі ціни й нова
   доба приходять без жодної події. Відповідь іде завжди — інакше телефон
   чекав би до строку; текст помилки не шлемо, у ньому могли б бути дані. */
async function phoneAnswer(n){
  let json = null, why = null;
  /* Mac чекає відповіді лише 3 с, а банк — до 30: з наявним курсом віддаємо
     одразу, новий дотягується в тлі. */
  const fx = fxLoad().catch(()=>{});
  if(!window.FX_NOW) await fx;
  while(PHC_WRITING) await PHC_WRITING;
  try{
    const s = await phoneData();
    if(s.why) why = s.why; else json = phoneJson(s);
  }catch(e){ why = 'error'; }
  try{ await D.phoneAnswer(n, json, why); }catch(e){}
}
/* Текст, обрізаний посеред емодзі, дає в JSON половину пари (\ud83d): Rust відхилив би через неї весь знімок,
   і телефон лишився б без даних. */
const phoneJson = v => JSON.stringify(v).replace(/\\(?:(ud[89a-f][0-9a-f]{2})|.)/g, (m, half) => half ? '\\ufffd' : m);
if(D.onPhonePull) D.onPhonePull(p => phoneAnswer(p.n));
advCcPhone();                                         // до першого знімка: він інакше прийшов би без списку моделей

/* ── питання Порадникові з телефона ── Запуск той самий, що з кнопки (advCompose, advLaunch у шаблоні).
   Черга — щоб друга подія бачила вже запущене першою («зайнято»), а не стартувала поруч. Між перевірками
   й запуском немає await: стан не встигне змінитися. */
const phaWaiting = new Set();                        // прийняті, ще не запущені
let phaQueue = Promise.resolve();
function phoneAsk(p){
  if(!p || typeof p.n !== 'number' || typeof p.id !== 'string') return;
  /* Повтор того самого номера (телефон перепідключився) — не друге питання. */
  const st = ADV.stream;
  if(st && st.ask && st.ask.id === p.id){ st.ask.n = p.n; advTell(st); return; }
  for(const w of phaWaiting) if(w.id === p.id){ w.n = p.n; return; }
  const w = { id:p.id, n:p.n, chat:p.chat || null, text:String(p.text || ''), stop:false,
    pick:{ model:p.model || null, effort:p.effort || null } };
  phaWaiting.add(w);
  phaQueue = phaQueue.then(() => phaRun(w))
    .catch(() => advReport(w.n, w.chat, '', null, 'refused', 'Не вдалося поставити питання на Mac'))
    .finally(() => phaWaiting.delete(w));
}
async function phaRun(w){
  const refuse = why => advReport(w.n, w.chat, '', null, 'refused', why);
  /* Без прочитаної історії збереження нової розмови затерло б файл. */
  try{ await advHistLoad(); }catch(e){ return refuse('Не вдалося прочитати розмови на Mac'); }
  advInit();                                          // без цього немає підписки на відповіді
  await ADV.stopP;                                    // інакше стартовий advisorStop міг би вбити цей запуск
  const find = () => w.chat ? ADV.convs.find(c => c.id === w.chat) : null;
  const provOf = c => c ? (c.provider || 'cc') : ADV.prov;
  if(ADV.keyHas === null && provOf(find()) === 'api') await advKeyRefresh();
  for(const c of ADV.convs){
    const i = c.msgs.findIndex(m => m.role === 'user' && m.ask === w.id);
    if(i < 0) continue;
    const a = c.msgs[i + 1] || {}, end = a.stopped ? 'stopped' : a.err ? 'failed' : 'done';
    return advReport(w.n, c.id, a.text || '', null, end, end === 'failed' ? a.err : null);
  }
  if(w.stop) return advReport(w.n, w.chat, '', null, 'stopped', null);
  const c = find();
  if(w.chat && !c) return refuse('Цієї розмови на Mac уже немає');
  if(ADV.stream || ADV.drain) return refuse('Порадник саме відповідає на інше питання');
  if(ADV.auRun) return refuse('Mac саме оновлює Claude Code. Спробуйте за хвилину');
  const q = w.text.trim();
  if(!q) return refuse('Порожнє питання');
  const prov = provOf(c), built = advCompose(c, prov, q, w.pick), why = built.why || advPickWhy(c, prov, w.pick);
  if(why) return refuse(why);
  advLaunch(c, prov, q, built, { id:w.id, n:w.n }).catch(() => {});
}
/* `id: null` — будь-яке питання з телефона. Поставленого на Mac ця подія не зупиняє ніколи. */
function phoneAskStop(id){
  for(const w of phaWaiting) if(!id || w.id === id) w.stop = true;
  const st = ADV.stream;
  if(st && st.ask && (!id || st.ask.id === id)) advStop();
}
if(D.onPhoneAsk) D.onPhoneAsk(phoneAsk);
if(D.onPhoneAskStop) D.onPhoneAskStop(p => phoneAskStop(p && p.id));
/* Баланси живуть на Огляді — перемальовуємо їх щоразу, коли туди заходять. */
(function(){ const g = window.go;
  window.go = function(tab){ g(tab); if(tab === 'overview') balRender(); }; })();

/* ═══════════════════════ БРОКЕРИ ═══════════════════════
   Той самий патерн, що з банком: ключ перевіряється ДО збереження,
   зберігається в Диспетчері облікових даних, і одразу після
   підключення тягнеться перший знімок — щоб людина побачила
   результат, а не порожню вкладку. */
async function invReload(){
  const raw = await D.invRaw();
  const d = window.invNormalize({ ibkrXml: raw.ibkr ? [raw.ibkr.xml].concat(raw.ibkr.extra || []).filter(Boolean) : null,
                                  binanceRaw: raw.binance || null });
  /* Версія має збігатися зі startup у desktop.js: після синку наступний
     старт повторно використовує вже виправлений кеш нормалізації. */
  try{
    const sig = JSON.stringify([raw.ibkr && raw.ibkr.fetched || 0,
      (raw.ibkr && raw.ibkr.extra || []).length, raw.binance && raw.binance.fetched || 0, 5]);
    d.fetched = { ibkr: raw.ibkr && raw.ibkr.fetched || 0, binance: raw.binance && raw.binance.fetched || 0 };
    D.invCacheSet({ sig, data: d }).catch(()=>{});
  }catch(e){}
  d.fetched = { ibkr: raw.ibkr && raw.ibkr.fetched || 0,
                binance: raw.binance && raw.binance.fetched || 0 };
  window.__BOOT__.invBroken = false;
  window.invSet(d);
}
function brokerStates(){
  const i = el('ibkrState'), b = el('binState');
  if(i) i.textContent = window.__BOOT__.hasIbkr ? 'підключено' : 'не підключено';
  if(b) b.textContent = window.__BOOT__.hasBin ? 'підключено' : 'не підключено';
  const di = el('ibkrDot'); if(di) di.className = 'dot ' + (window.__BOOT__.hasIbkr ? 'ok' : 'off');
  const db = el('binDot');  if(db) db.className = 'dot ' + (window.__BOOT__.hasBin ? 'ok' : 'off');
  /* Ключ уже збережено — головна дія тепер «Оновити зараз», а не поля
     токена: вдруге його вбивати не треба. */
  const fi = el('ibkrForget'); if(fi) fi.hidden = !window.__BOOT__.hasIbkr;
  const fb = el('binForget');  if(fb) fb.hidden = !window.__BOOT__.hasBin;
  const si = el('ibkrSync');   if(si) si.hidden = !window.__BOOT__.hasIbkr;
  const sb = el('binSync');    if(sb) sb.hidden = !window.__BOOT__.hasBin;
  /* Лайм лише на головній дії: з ключем це «Оновити зараз», тож
     «Підключити» (заміна ключа) стає звичайною кнопкою. */
  const vi = el('ibkrSave');   if(vi) vi.classList.toggle('pri', !window.__BOOT__.hasIbkr);
  const vb = el('binSave');    if(vb) vb.classList.toggle('pri', !window.__BOOT__.hasBin);
}
function brokerWire(){
  if(!el('ibkrSave')) return;
  brokerStates();
  const msg = (id, t)=>{ const n = el(id); if(n) n.textContent = t; };

  el('ibkrGet').onclick = ()=>D.openUrl('https://www.interactivebrokers.com/portal');
  el('binGet').onclick  = ()=>D.openUrl('https://www.binance.com/en/my/settings/api-management');

  /* «Оновити зараз» — синхронізація збереженим ключем, без повторного
     введення. IBKR по дорозі вміє відповідати «зайдіть пізніше» — апка
     чекає сама, тож кнопка чесно каже, що це може тривати кілька хвилин. */
  el('ibkrSync').onclick = async ()=>{
    el('ibkrSync').disabled = true;
    msg('ibkrMsg','Замовляю звіт в IBKR — інколи це кілька хвилин, апка почекає…');
    try{ await D.ibkrSync(); await invReload();
         msg('ibkrMsg','Готово — портфель оновлено, дивіться вкладку «Інвестиції».'); }
    catch(e){ msg('ibkrMsg', String(e)); }
    el('ibkrSync').disabled = false;
  };
  el('ibkrImport').onclick = async ()=>{
    const path = await D.pickXml();
    if(!path) return;
    msg('ibkrMsg','Читаю файл…');
    try{
      const r = await D.ibkrImport(path); await invReload();
      msg('ibkrMsg', r && r.extra
        ? `Імпортовано і склеєно (додаткових файлів: ${r.extra}) — динаміка стала глибшою.`
        : 'Імпортовано — портфель на вкладці «Інвестиції».');
      ibkrExtraUi();
    }catch(e){ msg('ibkrMsg', String(e)); }
  };
  /* показати, скільки додаткових XML склеєно, і дати їх прибрати */
  async function ibkrExtraUi(){
    try{
      const raw = await D.invRaw();
      const n = raw && raw.ibkr && (raw.ibkr.extra||[]).length || 0;
      el('ibkrExtraRow').hidden = !n;
      el('ibkrExtraInfo').textContent = n ? `Зараз склеєно додаткових файлів: ${n}.` : '';
    }catch(e){}
  }
  ibkrExtraUi();
  el('ibkrExtraClear').onclick = async ()=>{
    try{
      await D.ibkrImportClear(); await invReload(); ibkrExtraUi();
      msg('ibkrMsg','Імпортовані XML прибрано — лишився останній звіт веб-сервісу.');
    }catch(e){ msg('ibkrMsg', String(e)); }
  };
  el('binSync').onclick = async ()=>{
    el('binSync').disabled = true;
    msg('binMsg','Тягну баланси з Binance…');
    try{ await D.binSync(); await invReload();
         msg('binMsg','Готово — портфель оновлено, дивіться вкладку «Інвестиції».'); }
    catch(e){ msg('binMsg', String(e)); }
    el('binSync').disabled = false;
  };

  el('ibkrSave').onclick = async ()=>{
    const t = el('ibkrTok').value.trim(), q = el('ibkrQid').value.trim();
    if(!t || !q){ msg('ibkrMsg','Потрібні і токен, і Query ID'); return; }
    el('ibkrSave').disabled = true; msg('ibkrMsg','Перевіряю токен в IBKR…');
    try{
      const r = await D.ibkrSet(t, q);
      window.__BOOT__.hasIbkr = true;
      el('ibkrTok').value = ''; el('ibkrQid').value = '';
      brokerStates();
      /* IBKR у блокуванні «Too many failed attempts»: токен уже збережено,
         але тягнути звіт зараз означає продовжити блок — чесно кажемо
         почекати і НЕ синхронізуємо. */
      if(r && r.deferred){ msg('ibkrMsg','Токен збережено. ' + r.msg); }
      else{
        msg('ibkrMsg','Підключено. Тягну перший звіт — IBKR інколи формує його кілька хвилин…');
        await D.ibkrSync(); await invReload();
        msg('ibkrMsg','Готово — портфель на вкладці «Інвестиції».');
      }
    }catch(e){ msg('ibkrMsg', String(e)); }
    el('ibkrSave').disabled = false;
  };
  el('ibkrForget').onclick = async ()=>{
    const ok = await uiConfirm({title:'Забути токен IBKR?',
      text:'Доступ до звітів зникне. Останній знімок портфеля лишиться на диску.', ok:'Забути'});
    if(!ok) return;
    await D.ibkrClear(); window.__BOOT__.hasIbkr = false;
    brokerStates(); msg('ibkrMsg','Токен видалено');
  };

  el('binSave').onclick = async ()=>{
    const k = el('binKey').value.trim(), s = el('binSec').value.trim();
    if(!k || !s){ msg('binMsg','Потрібні і ключ, і секрет'); return; }
    el('binSave').disabled = true; msg('binMsg','Перевіряю права ключа…');
    try{
      await D.binSet(k, s);
      window.__BOOT__.hasBin = true;
      el('binKey').value = ''; el('binSec').value = '';
      brokerStates();
      msg('binMsg','Ключ читаючий — приймаю. Тягну баланси…');
      await D.binSync(); await invReload();
      msg('binMsg','Готово — портфель на вкладці «Інвестиції».');
    }catch(e){ msg('binMsg', String(e)); }
    el('binSave').disabled = false;
  };
  el('binForget').onclick = async ()=>{
    const ok = await uiConfirm({title:'Забути ключ Binance?',
      text:'Доступ до балансів зникне. Останній знімок лишиться на диску.', ok:'Забути'});
    if(!ok) return;
    await D.binClear(); window.__BOOT__.hasBin = false;
    brokerStates(); msg('binMsg','Ключ видалено');
  };
}
brokerWire();
(function(){ const g = window.go;
  window.go = function(tab){ g(tab); if(tab === 'settings') brokerStates(); }; })();
"""

# логіка вішається після того, як усе інше визначено
# Після render() у шаблоні тепер живе блок прогрівання — якір лишається
# на самому render(), а не на кінці скрипта.
tpl = sub(tpl, '\nrender();\n', MONO_JS + '\nrender();\n', 'tail')

# ── 6. головний скрипт не виконується сам ─────────────────────────────
tpl = tpl.replace('__MCCNAME__', script_json(mcc))

BOOT = """<script src="mononorm.js"></script>
<script src="pseudo.js"></script>
<script src="invnorm.js"></script>
<script src="desktop.js"></script>"""
# останній <script> у файлі — головний
k = tpl.rindex('<script>')
end = tpl.rindex('</script>')
# Окремий локальний файл дозволяє заборонити виконання довільних inline-скриптів.
(OUT / 'app.js').write_text(tpl[k + len('<script>'):end], encoding='utf-8')
tpl = protect_html(tpl[:k] + BOOT + tpl[end + len('</script>'):], desktop=True)

(OUT / 'index.html').write_text(tpl, encoding='utf-8')
print('desktop built', len(tpl))
