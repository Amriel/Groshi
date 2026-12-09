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
function _flush(){
  _flushT = null;
  for(const [k, v] of _dirty){
    if(v === undefined) window.__DESK__.stateDel(k);
    else window.__DESK__.stateSet(k, v);
  }
  _dirty.clear();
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
addEventListener('beforeunload', ()=>{ if(_flushT){ clearTimeout(_flushT); _flush(); } });
addEventListener('blur', ()=>{ if(_flushT){ clearTimeout(_flushT); _flush(); } });"""
tpl = sub(tpl, OLD_STORE, NEW_STORE, 'store')

# ── 2b. межі дат перераховуються після синхронізації ──────────────────
OLD_D = """const ALL_DATES = TX.map(t=>t.date).sort();"""
NEW_D = """/* У десктопі операції додаються під час роботи, тож межі періоду не
   константи, а змінні: після синхронізації їх переобчислює bootDates. */
let ALL_DATES = TX.map(t=>t.date).sort();
function bootDates(){
  ALL_DATES = TX.map(t=>t.date).sort();
  DMIN = ALL_DATES[0] || new Date().toISOString().slice(0,10);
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
# блоком у «Дані і бекап». autoSyncInfo — опис рядка «Оновлювати самому»
# (клас mfval потрібен для крапки збою .mfval.bad::before).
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
        <div class="setrt"><b class="setrn">Брокер IBKR</b></div>
        <div class="setctl"><select id="autoIbkr"></select></div>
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
for _n, _h in (('MONO_HTML', MONO_HTML), ('UPD_HTML', UPD_HTML), ('RUN_HTML', RUN_HTML), ('DIR_HTML', DIR_HTML)):
    assert _h.count('<div') == _h.count('</div>'), f'{_n}: <div {_h.count("<div")} проти </div> {_h.count("</div>")}'
# Кожна картка — у свою панель за маркером; sub() падає, якщо маркера нема.
tpl = sub(tpl, '      <!-- desk:bank -->\n', MONO_HTML + '      <!-- desk:bank -->\n', 'desk:bank')
tpl = sub(tpl, '      <!-- desk:upd -->\n', UPD_HTML + '      <!-- desk:upd -->\n', 'desk:upd')
tpl = sub(tpl, '      <!-- desk:run -->\n', RUN_HTML + '      <!-- desk:run -->\n', 'desk:run')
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
  TX.length = 0; TX.push(...tx);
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
  D.onTraySync(()=>{ go2set('bank'); monoRun(0); });
  /* Апка оновилась сама — мовчки підмінити дані під руками не можна,
     тож перемальовуємо й кажемо, що саме змінилось. */
  /* Брокер оновився сам — дані під руками не можна підмінити мовчки. */
  D.onAutoIbkr(async ()=>{
    try{ await invReload(); autoInfo(); toastMono('IBKR оновився сам'); }catch(e){}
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
function autoWire(){
  const sel = el('autoSync'); if(!sel) return;
  const cur = store.get('autoSyncMin', 0);
  sel.innerHTML = AUTO_STEPS.map(s=>
    `<option value="${s.v}"${s.v===cur?' selected':''}>${s.n}</option>`).join('');
  if(window.cselSync) cselSync(sel);
  sel.onchange = ()=>{ store.set('autoSyncMin', +sel.value); autoInfo(); };

  const ib = el('autoIbkr');
  if(ib){
    const ci = store.get('autoIbkrH', 0);
    ib.innerHTML = IBKR_STEPS.map(s=>
      `<option value="${s.v}"${s.v===ci?' selected':''}>${s.n}</option>`).join('');
    if(window.cselSync) cselSync(ib);
    ib.onchange = ()=>{ store.set('autoIbkrH', +ib.value); autoInfo(); };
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
  const last  = store.get('autoSyncLast', 0);
  const err   = store.get('autoSyncErr', '');
  /* Банк вимкнено — це ще не «нічого не оновлюється»: брокер може
     мати свій розклад, і мовчати про нього не можна. */
  /* Збій позначає крапка (.mfval.bad::before), а не колір тексту: дрібний
     --warn на картці світлої теми не тримає 4,5:1. */
  if(!every){
    const ih = store.get('autoIbkrH', 0);
    n.classList.remove('bad');
    n.textContent = ih ? `банк — тільки кнопкою · IBKR раз на ${ih} год`
                       : 'оновлення тільки кнопкою';
    return;
  }
  if(err){ n.textContent = 'остання спроба: ' + err; n.classList.add('bad'); return; }
  n.classList.remove('bad');
  const ibh = store.get('autoIbkrH', 0);
  const ibl = store.get('autoIbkrLast', 0);
  const qf = store.get('autoQuietFrom', 23), qt = store.get('autoQuietTo', 8);
  const parts = [ last
    ? 'востаннє ' + new Date(last*1000).toLocaleString('uk-UA',
        {day:'2-digit',month:'2-digit',hour:'2-digit',minute:'2-digit'})
    : 'ще не запускалось' ];
  if(qf !== qt) parts.push(`тиша ${qf}:00–${qt}:00`);
  if(ibh) parts.push('IBKR ' + (ibl
    ? new Date(ibl*1000).toLocaleString('uk-UA', {day:'2-digit',month:'2-digit',hour:'2-digit',minute:'2-digit'})
    : 'ще не тягнули'));
  n.textContent = parts.join(' · ');
}

/* ── скільки лежить на рахунках ────────────────────────────────────
   Баланси приходять разом зі списком рахунків при кожній синхронізації.
   Валютні переводимо в гривню за АКТУАЛЬНИМ курсом банку: на відміну
   від операцій, де потрібен курс того дня, тут питання «скільки це
   зараз», і відповідь на нього дає лише сьогоднішній курс. */
let FX = null;
async function balRender(){
  const card = el('balCard'); if(!card) return;
  const accs = (window.__BOOT__.raw && window.__BOOT__.raw.accounts) || [];
  if(!accs.length){ card.hidden = true; return; }
  card.hidden = false;

  if(!FX){ try{ FX = await D.fx(false); }catch(e){ FX = null; } }
  const rates = (FX && FX.rates) || {};
  /* Живий курс потрібен не лише цій картці: у ньому вся друга валюта
     й перемикання основної. Тому кладемо його туди, де його бачить
     решта апки, і перемальовуємо один раз, коли він щойно приїхав. */
  if(FX && !window.FX_NOW){ window.FX_NOW = rates; try{ render(); }catch(e){} }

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
function inboxNum(v, name, max, dflt){
  if(v === undefined || v === null || v === '') return dflt;
  const n = typeof v === 'number' ? v : NaN;
  if(!Number.isFinite(n) || n < 0 || n > max) inboxFail(`«${name}» має бути числом від 0 до ${max}`);
  return Math.round(n * 100) / 100;
}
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
    const r = { id:'r' + Date.now() + '_' + i, task: inboxStr(x.task, `рядок ${i+1}: task`, 120, true), type: ty.k,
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
    const was = p.rows.map(r => `${r.task} [${r.type}] ${pjQty(r)} ${r.unit === 'u' ? 'од.' : 'дн.'} × $${+r.rate||0}`
      + `${+r.ot && r.unit !== 'u' ? ` (з них ОТ ${+r.ot})` : ''}${+r.ind ? ` + $${+r.ind}` : ''}${r.note ? ` · ${r.note}` : ''}`);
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
    const FMTS = ['Інвойс-акт, двомовний','Інвойс, двомовний','Інвойс-акт, англійською','Інвойс, англійською','Інвойс-акт, українською','Інвойс, українською'];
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
      wtax: a.prices === 'with_tax' ? `З податком (+${p.tax||0}%)` : 'Чисті (без податку)' };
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
    else { inv.paid = null; invcSyncStatus(inv); }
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
      (raw.ibkr && raw.ibkr.extra || []).length, raw.binance && raw.binance.fetched || 0, 3]);
    d.fetched = { ibkr: raw.ibkr && raw.ibkr.fetched || 0, binance: raw.binance && raw.binance.fetched || 0 };
    D.invCacheSet({ sig, data: d }).catch(()=>{});
  }catch(e){}
  d.fetched = { ibkr: raw.ibkr && raw.ibkr.fetched || 0,
                binance: raw.binance && raw.binance.fetched || 0 };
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
