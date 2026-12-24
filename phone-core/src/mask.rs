//! Ховає номери рахунків, карток та ІПН у вільному тексті знімка.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex_lite::{Captures, Regex};

use crate::change::forbidden;
use crate::edit::{Edit, EditCat, EditTag};
use crate::fop::Fop;
use crate::invest::{
    Card, Deal, DivNext, DivPaid, DivPayer, Invest, NavMark, Plat, Slice, Step, Watch,
};
use crate::snapshot::{
    Account, Advisor, Base, CapPoint, Capital, Cat, Chat, Choice, Client, Debt, Forecast, Invoice,
    Limit, Mcc, Model, Month, MonthSum, Months, Op, Orig, Pay, Position, Project, Rate, Regular,
    Row, Said, Snapshot, Sources, Suggest, Template, WorkType,
};

const HIDDEN: &str = "•••";
/// Межі вільного тексту й позначки: довше телефон однаково не покаже.
const MAX_TEXT: usize = 300;
const MAX_TAG: usize = 40;
/// Як на Mac: назва розмови — початок першого питання.
const MAX_TITLE: usize = 48;
/// Текст, який власник пише сам: думка про папір, довша за підпис рядка.
const MAX_LONG: usize = 4_000;
/// Текст усіх розмов у знімку разом, байтів: історія не має витіснити самі дані.
const MAX_CHATS: usize = 1024 * 1024;

/// Чим люди й банки ділять цифри: пробіли (звичайний, нерозривний, вузький,
/// тонкий та решта), невидимі знаки й тире; дефіс додається в кінці класу. Без
/// них той самий номер із «іншим пробілом» пройшов би повз маску.
const SPACES: &str =
    " \t\r\n\u{00A0}\u{00AD}\u{2000}-\u{2015}\u{202F}\u{205F}\u{2060}\u{2212}\u{3000}\u{FEFF}";
/// Невидиме не розриває число «підряд»: на екрані воно лишається суцільним.
const UNSEEN: &str = "[\u{00AD}\u{200B}-\u{200F}\u{2060}\u{FEFF}]";
/// Не літера й не цифра. Кирилиця перелічена, бо `\p{…}` у `regex-lite` немає,
/// а без неї «і» між числами зійшло б за роздільник.
const NOT_WORD: &str = "[^0-9A-Za-zА-Яа-яЁёІіЇїЄєҐґ]";
/// Чим банки замінюють сховані цифри картки.
const STAR_SIGNS: &str = "*•●∙∗";
/// Літери в тій самій ролі; кирилична «х» виглядає так само.
const STAR_LETTERS: &str = "xXхХ";
/// Перші літери всіх слів-підказок.
const KEYWORD_STARTS: &str = "ІіIiРрЄєЕеИиТт";

struct Rules {
    keyword: Regex,
    ua_iban: Regex,
    iban: Regex,
    iban_groups: Regex,
    card: Regex,
    quads: Regex,
    date: Regex,
    phone: Regex,
    grouped: Regex,
    long: Regex,
    tag_grouped: Regex,
    broker: Regex,
}

impl Rules {
    fn build() -> Option<Self> {
        let re = |pattern: String| Regex::new(&pattern).ok();
        let sep = format!("[{SPACES}-]");
        // Як `sep`, але з тим, чим пишуть телефони.
        let phone_sep = format!("[{SPACES}.()-]");
        let day = "(?:0[1-9]|[12][0-9]|3[01])";
        let month = "(?:0[1-9]|1[0-2])";
        let year = "(?:19|20)[0-9]{2}";
        let d = "[./-]";
        let dash = " *[-–—] *";
        let dmy = format!("{day}{d}{month}{d}{year}");
        let ymd = format!("{year}{d}{month}{d}{day}");
        // Меж слова немає навмисно: «IBAN:UA12…» і «р/р1234…» теж треба ховати.
        Some(Rules {
            // Обидва регістри вручну: `(?i)` тут не знає кирилиці.
            keyword: re(format!(
                "((?:[ІіIi][Пп][Нн]|[Рр][Нн][Оо][Кк][Пп][Пп]|[ЄєЕе][Дд][Рр][Пп][Оо][Уу]\
                 |[Ии][Нн][Нн]|[Рр]/[Рр]|[Тт][Ее][Лл]|[ІіIi][Bb][Aa][Nn]){NOT_WORD}{{0,5}})\
                 [0-9](?:[{SPACES}./()-]*[0-9]){{5,}}"
            ))?,
            // «А» і кириличну: на клавіатурі вона виглядає так само.
            ua_iban: re(format!("[Uu][AaАа](?:[{SPACES}._/-]*[0-9]){{27}}"))?,
            iban: re("[A-Za-z]{2}[0-9]{2}[A-Za-z0-9]{11,30}".to_string())?,
            iban_groups: re(format!(
                "[A-Z]{{2}}[0-9]{{2}}(?:{sep}[A-Z0-9]{{4}}){{2,7}}(?:{sep}[A-Z0-9]{{1,3}})?"
            ))?,
            card: re(format!(
                "[0-9](?:{sep}*[0-9]){{3,5}}((?:{sep}*[{STAR_SIGNS}{STAR_LETTERS}]){{2,}})\
                 {sep}*([0-9]{{2,4}})"
            ))?,
            quads: re(format!("(?:[0-9]{{4}}{NOT_WORD}{{1,3}}){{3}}[0-9]{{1,7}}"))?,
            // Від найдовшої: з того самого місця перемагає перша.
            date: re(format!(
                "{dmy}{dash}{dmy}|{ymd}{dash}{ymd}\
                 |{day}[./]{month}{dash}{day}[./]{month}[./]{year}\
                 |{ymd}|{dmy}|{year}{d}{month}|{month}{d}{year}"
            ))?,
            // Сусід з обох боків входить у збіг, бо lookaround немає; сам номер
            // — перша група. Після `+` — міжнародний, інакше `0` і ще 9 цифр.
            // Крапка одразу за нулем — дріб: «0.001234567 BTC».
            phone: re(format!(
                "(?:^|[^0-9])(\\+[0-9](?:{phone_sep}*[0-9]){{8,14}}\
                 |(?:\\+?38{phone_sep}*|\\()?0{sep}*[0-9](?:{phone_sep}*[0-9]){{8}})(?:[^0-9]|$)"
            ))?,
            grouped: re(format!("[0-9](?:{sep}*[0-9]){{11,}}"))?,
            long: re(format!("[0-9](?:{UNSEEN}*[0-9]){{7,}}"))?,
            // У номері рахунка й тикері 12 цифр ще бувають датою з номером.
            tag_grouped: re(format!("[0-9](?:{sep}*[0-9]){{12,}}"))?,
            // Рахунок IBKR — «U0000000»: сім цифр, а довгим число стає з восьми.
            broker: re("(^|[^0-9A-Za-z])[A-Z]{1,2}[0-9]{6,}".into())?,
        })
    }

    /// Вільний текст.
    fn text(&self, text: &str) -> String {
        // Порядок важить: слова-підказки й точні правила — доки номер цілий,
        // загальні — лише між датами, щоб не з'їсти періоди.
        let keyword = |c: &Captures| {
            let whole = c.get(0);
            let before = whole.and_then(|m| c_before(text, m.start()));
            // «Готель 123456» — не телефон.
            if before.is_some_and(char::is_alphabetic) {
                whole.map_or("", |m| m.as_str()).to_string()
            } else {
                format!("{}{HIDDEN}", c.get(1).map_or("", |m| m.as_str()))
            }
        };
        let text = if text.contains(|c| KEYWORD_STARTS.contains(c)) {
            self.keyword.replace_all(text, keyword)
        } else {
            Cow::Borrowed(text)
        };
        let text = self.exact(&text);
        self.between_dates(&text)
    }

    /// IBAN і картки: впізнаються за виглядом, тож годяться й для позначок.
    fn exact(&self, text: &str) -> String {
        // Умови перед правилами — лише те, без чого правило не збіжиться:
        // `regex-lite` на довгому тексті з самих цифр інакше йшов би секундами.
        let mut text = Cow::Borrowed(text);
        if text.contains(['U', 'u']) {
            text = Cow::Owned(self.ua_iban.replace_all(&text, HIDDEN).into_owned());
        }
        // У справжньому IBAN цифр щонайменше десять; без цієї межі маска
        // псувала б назви на зразок «iPhone15ProMax256GB».
        let iban = |c: &Captures| {
            let found = c.get(0).map_or("", |m| m.as_str());
            if found.bytes().filter(u8::is_ascii_digit).count() < 10 {
                found.to_string()
            } else {
                HIDDEN.to_string()
            }
        };
        if text
            .as_bytes()
            .windows(2)
            .any(|w| w.iter().all(u8::is_ascii_alphabetic))
        {
            text = Cow::Owned(self.iban.replace_all(&text, iban).into_owned());
            text = Cow::Owned(self.iban_groups.replace_all(&text, iban).into_owned());
        }
        let card = |c: &Captures| {
            let stars = c.get(1).map_or("", |m| m.as_str());
            let count = |set: &str| stars.chars().filter(|ch| set.contains(*ch)).count();
            // «Кабель 2000 хх 50» — розмір, а не картка.
            if count(STAR_SIGNS) >= 2 || count(STAR_LETTERS) >= 4 {
                // Останні цифри лишаємо, щоб дві картки різнилися.
                format!("•{}", c.get(2).map_or("", |m| m.as_str()))
            } else {
                c.get(0).map_or("", |m| m.as_str()).to_string()
            }
        };
        if has_star_pair(&text) {
            text = Cow::Owned(self.card.replace_all(&text, card).into_owned());
        }
        if has_four_digits(&text) {
            text = Cow::Owned(self.quads.replace_all(&text, HIDDEN).into_owned());
        }
        text.into_owned()
    }

    /// Дати й періоди лишає як є, решту віддає правилам довгих чисел.
    fn between_dates(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let (mut kept, mut from) = (0, 0);
        // У кожному вигляді дати є рік.
        let dated = has_four_digits(text);
        while let Some(date) = dated.then(|| self.date.find_at(text, from)).flatten() {
            if stands_alone(text, date.start(), date.end()) {
                out.push_str(&self.numbers(text.get(kept..date.start()).unwrap_or_default()));
                out.push_str(date.as_str());
                kept = date.end();
                from = date.end();
            } else {
                from = run_end(text, date.start());
            }
        }
        out.push_str(&self.numbers(text.get(kept..).unwrap_or_default()));
        out
    }

    /// Телефони й довгі числа в шматку без дат.
    fn numbers(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut done = 0;
        // І міжнародний, і місцевий номер мають `+` або нуль.
        let maybe = text.contains(['+', '0']);
        // Пошук від кінця номера, а не збігу: роздільник між двома номерами
        // потрібен обом.
        while let Some(found) = maybe
            .then(|| self.phone.captures_at(text, done))
            .flatten()
            .and_then(|c| c.get(1))
        {
            out.push_str(text.get(done..found.start()).unwrap_or_default());
            out.push_str(HIDDEN);
            done = found.end();
        }
        out.push_str(text.get(done..).unwrap_or_default());
        let out = hide_unless_fraction(&self.grouped, &out);
        hide_unless_fraction(&self.long, &out)
    }

    /// Номер рахунка й тикер.
    fn tag(&self, text: &str) -> String {
        let text = self.exact(text);
        self.tag_grouped.replace_all(&text, HIDDEN).into_owned()
    }
}

/// Дробова частина після «0.» — кількість крипти, а не номер. Лише до 12 цифр
/// підряд: у картки їх від 13, у рахунка 14, і нуль попереду не має їх відкрити.
fn hide_unless_fraction(rule: &Regex, text: &str) -> String {
    let replace = |c: &Captures| {
        let found = c.get(0);
        let digits = found.map_or("", |m| m.as_str());
        let mut before = found
            .and_then(|m| text.get(..m.start()))
            .unwrap_or_default()
            .chars()
            .rev();
        let fraction = digits.len() <= 12
            && digits.bytes().all(|b| b.is_ascii_digit())
            && matches!(before.next(), Some('.' | ','))
            && before.next() == Some('0')
            && !before.next().is_some_and(|c| c.is_ascii_digit());
        if fraction {
            digits.to_string()
        } else {
            HIDDEN.to_string()
        }
    };
    rule.replace_all(text, replace).into_owned()
}

fn has_four_digits(text: &str) -> bool {
    text.as_bytes()
        .windows(4)
        .any(|w| w.iter().all(u8::is_ascii_digit))
}

/// Чи є дві позначки прихованої цифри, між якими лише роздільники.
fn has_star_pair(text: &str) -> bool {
    let mut after_star = false;
    for c in text.chars() {
        if STAR_SIGNS.contains(c) || STAR_LETTERS.contains(c) {
            if after_star {
                return true;
            }
            after_star = true;
        } else if !(SPACES.contains(c) || matches!(c, '-' | '\u{2000}'..='\u{2015}')) {
            after_star = false;
        }
    }
    false
}

fn c_before(text: &str, at: usize) -> Option<char> {
    text.get(..at)?.chars().next_back()
}

/// Чи не є «дата» шматком довшого номера: впритул немає ні цифри, ні
/// «роздільник і цифра».
fn stands_alone(text: &str, start: usize, end: usize) -> bool {
    fn glued(mut side: impl Iterator<Item = char>) -> bool {
        match side.next() {
            Some('-' | '.' | '/') => side.next().is_some_and(|c| c.is_ascii_digit()),
            next => next.is_some_and(|c| c.is_ascii_digit()),
        }
    }
    let before = text.get(..start).unwrap_or_default();
    let after = text.get(end..).unwrap_or_default();
    !glued(before.chars().rev()) && !glued(after.chars())
}

/// Кінець суцільного числа з роздільниками, що починається з цифри в `at`.
/// Кожна пізніша «дата» всередині нього теж прилипла до цифри ліворуч, тож
/// шукати там нічого, а пошук із кожної позиції коштував би секунд.
fn run_end(text: &str, at: usize) -> usize {
    let bytes = text.as_bytes();
    let digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    let mut end = at + 1;
    loop {
        if digit(end) {
            end += 1;
        } else if matches!(bytes.get(end), Some(b'-' | b'.' | b'/')) && digit(end + 1) {
            end += 2;
        } else {
            return end;
        }
    }
}

static RULES: LazyLock<Option<Rules>> = LazyLock::new(Rules::build);

fn apply(text: &str, rules: fn(&Rules, &str) -> String) -> String {
    // Жодне правило не спрацює без цифри, а таких текстів більшість.
    if !text.bytes().any(|b| b.is_ascii_digit()) {
        return text.to_string();
    }
    match RULES.as_ref() {
        Some(compiled) => rules(compiled, text),
        // Зламане правило не має права пропустити номер: ховаємо все.
        None => HIDDEN.to_string(),
    }
}

/// Замаскувати номери в довільному тексті.
pub fn mask(text: &str) -> String {
    apply(text, Rules::text)
}

/// Літери слова для `settled`: ASCII-латинка, цифри й та сама кирилиця, що в
/// `NOT_WORD`. Усе інше — роздільник, отже притримуємо й далі.
fn in_word(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(c, 'А'..='Я' | 'а'..='я' | 'Ё' | 'ё' | 'І' | 'і' | 'Ї' | 'ї' | 'Є' | 'є' | 'Ґ' | 'ґ')
}

/// Чи кінчається на слові все, що маска ще могла б переписати. Кожен виняток —
/// це правило, яке бачить літери:
/// - слово з цифрами — частина номера, що ще росте;
/// - латинське в кінці тексту ще може дістати цифри й стати IBAN (`iban`);
/// - самі «х» — це «зірочки» замаскованої картки (`card`);
/// - до чотирьох великих латинських — група IBAN із пробілами (`iban_groups`).
///   Вона забирає й самий лише початок слова («IBAN» з «IBANxx»), і тоді
///   «•••» із залишком «xx» стають зірочками картки, тож перепона лише та, що
///   після такого початку лишає щось, крім «х»;
/// - «UA» в кінці слова — початок українського IBAN, він меж слова не вимагає
///   (`ua_iban`).
///
/// Решта літер номер розриває. Слово-підказка («тел», «ІПН») теж перепона: маска
/// лишає його як є, а ховає цифри після нього, які ще притримані.
fn is_barrier(word: &str, growing: bool) -> bool {
    let mut tail = word.chars().rev();
    let ua = matches!(tail.next(), Some('A' | 'a' | 'А' | 'а'))
        && matches!(tail.next(), Some('U' | 'u'));
    let group = word
        .bytes()
        .take(4)
        .take_while(u8::is_ascii_uppercase)
        .count();
    let rest = word.get(group..).unwrap_or_default();
    !(word.bytes().any(|b| b.is_ascii_digit())
        || (growing && word.bytes().any(|b| b.is_ascii_alphabetic()))
        || rest.chars().all(|c| STAR_LETTERS.contains(c))
        || ua)
}

/// Скільки байтів тексту, що ще росте, вже не змінить маска: `mask` від цього
/// початку є початком `mask` від усього тексту, хоч би що дописали. Інакше
/// телефон побачив би пів номера до того, як його стане видно цілим.
pub(crate) fn settled(text: &str) -> usize {
    let mut chars = text.char_indices().rev().peekable();
    while let Some((at, c)) = chars.next() {
        if !in_word(c) {
            continue;
        }
        let end = at + c.len_utf8();
        let mut start = at;
        while let Some((i, _)) = chars.next_if(|&(_, c)| in_word(c)) {
            start = i;
        }
        let word = text.get(start..end).unwrap_or_default();
        if is_barrier(word, end == text.len()) {
            return end;
        }
    }
    0
}

/// Керівні знаки й знаки напрямку письма, крім переносу рядка, — пробілом. Заміна
/// знак у знак, тож початок замаскованого тексту лишається початком.
pub(crate) fn plain(text: &str) -> String {
    text.chars()
        .map(|c| if forbidden(c) && c != '\n' { ' ' } else { c })
        .collect()
}

/// Замаскований рядок для екрана: без переносів і знаків, якими підробляють вигляд.
pub(crate) fn visible(text: &str) -> String {
    mask(text)
        .chars()
        .map(|c| if forbidden(c) { ' ' } else { c })
        .collect()
}

/// Тексти «Порадника» — без обрізання; найстаріші розмови понад `MAX_CHATS` не
/// їдуть, і телефон знає, скільки їх лишилось на Mac.
fn mask_advisor(advisor: &mut Advisor) {
    let Advisor {
        who,
        hidden: _,
        limits,
        blocked,
        suggest,
        chats,
        older,
        by: _,
        choices,
    } = advisor;
    hide(who);
    for Limit {
        text,
        alarm: _,
        until: _,
    } in limits
    {
        hide(text);
    }
    hide_opt(blocked);
    for Suggest { title, text } in suggest {
        hide(title);
        *text = mask(text);
    }
    for Choice {
        by: _,
        name,
        model,
        effort: _,
        models,
    } in choices
    {
        hide_model(name);
        // Замаскований `id` Mac не впізнав би, а відкритий міг би нести номер.
        let whole = |id: &str| apply(id, Rules::tag) == id;
        if !whole(model) {
            model.clear();
        }
        models.retain(|m| whole(&m.id));
        for Model {
            id: _,
            name,
            about,
            efforts: _,
        } in models
        {
            hide_model(name);
            hide(about);
        }
    }
    let mut room = MAX_CHATS;
    let mut kept = 0;
    for Chat {
        // Обмежені перевіркою.
        id: _,
        title,
        at: _,
        who,
        hidden: _,
        phone: _,
        live: _,
        by: _,
        model,
        msgs,
    } in chats.iter_mut()
    {
        // Mac дає перше питання цілим: у назві, обрізаній ще там, шматок номера
        // маска вже не впізнала б.
        *title = cut(visible(title), MAX_TITLE);
        hide(who);
        if let Some(model) = model {
            hide_model(model);
        }
        let mut size = title.len() + who.len();
        for Said {
            mine: _,
            text,
            part,
            note,
            error,
        } in msgs
        {
            if *part {
                text.truncate(settled(text));
            }
            *text = plain(&mask(text));
            hide_opt(note);
            hide_opt(error);
            size += text.len()
                + note.as_ref().map_or(0, String::len)
                + error.as_ref().map_or(0, String::len);
        }
        let Some(left) = room.checked_sub(size) else {
            break;
        };
        room = left;
        kept += 1;
    }
    let dropped = u32::try_from(chats.len() - kept).unwrap_or(u32::MAX);
    *older = older.saturating_add(dropped);
    chats.truncate(kept);
}

// Різати лише замаскований текст: відрізаний шматок номера вже не впізнати.
fn cut(mut text: String, max: usize) -> String {
    if text.chars().nth(max).is_some() {
        text = text.chars().take(max - 1).chain(['…']).collect();
    }
    text
}

fn hide(text: &mut String) {
    *text = cut(mask(text), MAX_TEXT);
}

/// Назва моделі несе дату випуску цифрами підряд («…-20251001»): правило вільного
/// тексту сховало б її.
fn hide_model(text: &mut String) {
    *text = cut(apply(text, Rules::tag), MAX_TEXT);
}

fn hide_tag(text: &mut String) {
    *text = cut(apply(text, Rules::tag), MAX_TAG);
}

fn hide_tag_opt(text: &mut Option<String>) {
    if let Some(text) = text {
        hide_tag(text);
    }
}

/// Тексти від брокера: ще й номер рахунку. В описах операцій банку те саме
/// правило з'їло б номери замовлень.
fn hide_broker(text: &mut String) {
    let hidden = apply(&mask(text), |rules, text| {
        rules
            .broker
            .replace_all(text, format!("${{1}}{HIDDEN}").as_str())
            .into_owned()
    });
    // Обрізаємо наприкінці: від половини номера правило вже не спрацювало б.
    *text = cut(hidden, MAX_TEXT);
}

fn hide_opt(text: &mut Option<String>) {
    if let Some(text) = text {
        hide(text);
    }
}

/// Замаскувати й запамʼятати назву поля, коли текст вийшов іншим: таке поле
/// телефон не дає правити й повертає Mac «без змін».
fn flag(masked: &mut Vec<String>, field: &str, text: &mut String, rule: fn(&mut String)) {
    let before = text.clone();
    rule(text);
    if *text != before && !masked.iter().any(|m| m == field) {
        masked.push(field.to_string());
    }
}

fn flag_opt(masked: &mut Vec<String>, field: &str, text: &mut Option<String>) {
    if let Some(text) = text {
        flag(masked, field, text, hide);
    }
}

/// Чи лишився текст таким, як був.
fn unchanged(text: &mut String, rule: fn(&mut String)) -> bool {
    let before = text.clone();
    rule(text);
    *text == before
}

fn mask_rows(rows: &mut [Row]) {
    for Row {
        // Номер і тип обмежує перевірка (`is_ref`, `is_kind`): маска зламала б їх.
        id: _,
        task,
        kind: _,
        unit: _,
        rate: _,
        days: _,
        ot: _,
        ind: _,
        note,
        masked,
    } in rows
    {
        flag(masked, "task", task, hide);
        flag_opt(masked, "note", note);
    }
}

/// Тикер і код валюти — коротка мітка, решта — вільний текст брокера чи власника.
fn mask_card(card: &mut Card) {
    let Card {
        kind: _,
        crypto: _,
        qty: _,
        price: _,
        ccy: _,
        avg: _,
        gain: _,
        part: _,
        buys: _,
        bought: _,
        sells: _,
        sold: _,
        realized: _,
        divs: _,
        div_tax: _,
        div_pct: _,
        thesis,
        // Лише числа, перевірені дати й код валюти.
        quote: _,
        deals,
    } = card;
    if let Some(thesis) = thesis {
        *thesis = cut(mask(thesis), MAX_LONG);
    }
    for Deal {
        kind: _,
        date: _,
        qty: _,
        price: _,
        amount: _,
        ccy: _,
        result: _,
        note,
    } in deals
    {
        note.iter_mut().for_each(hide_broker);
    }
}

fn mask_invest(invest: &mut Invest) {
    let Invest {
        sec: _,
        cry: _,
        cost: _,
        div12: _,
        div12_n: _,
        nav: _,
        marks,
        windows: _,
        split: _,
        bench,
        day: _,
        divs,
        div_months,
        div_next,
        div_year: _,
        by_pos,
        by_sect,
        by_ctry,
        by_ccy,
        plan,
        taxes: _,
        realized: _,
        deals_won: _,
        deals_all: _,
        goal: _,
        watch,
        plats,
        cry_nav: _,
        coins: _,
        stables: _,
        warn,
    } = invest;
    for NavMark { at: _, buy, sell } in marks {
        buy.iter_mut().chain(sell).for_each(hide_tag);
    }
    hide(bench);
    for DivPayer {
        symbol,
        sum: _,
        n: _,
        pct: _,
    } in divs.iter_mut().flat_map(|w| &mut w.who)
    {
        hide_tag(symbol);
    }
    for DivPaid {
        symbol,
        amount: _,
        ccy: _,
    } in div_months.iter_mut().flat_map(|m| &mut m.who)
    {
        hide_tag(symbol);
    }
    for DivNext {
        symbol,
        date: _,
        ex: _,
        amount: _,
        ccy: _,
    } in div_next
    {
        hide_tag(symbol);
    }
    for Slice {
        name,
        sum: _,
        pct: _,
        target: _,
    } in by_sect.iter_mut().chain(by_ctry).chain(by_ccy)
    {
        hide(name);
    }
    for Slice {
        name: symbol,
        sum: _,
        pct: _,
        target: _,
    } in by_pos
    {
        hide_tag(symbol);
    }
    for Step { symbol, sum: _ } in plan.iter_mut().flatten() {
        hide_tag(symbol);
    }
    for Watch {
        symbol,
        name,
        price: _,
        ccy: _,
        day_pct: _,
        target: _,
        gap: _,
        low: _,
        high: _,
    } in watch
    {
        hide_tag(symbol);
        hide(name);
    }
    for Plat {
        name,
        on: _,
        sum: _,
        pct: _,
        at: _,
    } in plats
    {
        hide(name);
    }
    warn.iter_mut().for_each(hide_broker);
}

/// Замаскувати всі тексти знімка.
///
/// Структури розібрано повністю, без `..`: нове поле не збереться, доки тут не
/// вирішать, маскувати його чи ні. Пропущені через `_` — числа, перевірені
/// дати й коди валют. Номер рахунка й тикер ідуть через самі точні правила:
/// решта зіпсувала б їх, а відмова всьому знімку лишила б телефон без даних.
pub(crate) fn mask_snapshot(snapshot: &mut Snapshot) {
    let Snapshot {
        v: _,
        made_at: _,
        utc_min: _,
        base,
        rates,
        sources,
        capital,
        history,
        month,
        cats,
        months,
        ops,
        pays,
        positions,
        invoices,
        debts,
        debts_back,
        fop,
        mccs,
        accounts,
        forecast,
        detail_from: _,
        can_change: _,
        can_ask: _,
        advisor,
        projects,
        templates,
        clients,
        profiles,
        work_types,
        next_invoice,
        calendar,
        subs,
        finds,
        subs_off,
        can_sub_off: _,
        edit,
        subs_month: _,
        subs_year: _,
        invest,
    } = snapshot;
    let Base { ccy: _, k: _ } = base;
    for Rate { ccy: _, k: _ } in rates {}
    let Sources {
        mono: _,
        ibkr: _,
        binance: _,
        quotes: _,
        fx: _,
        auto_sync_min: _,
    } = sources;
    let Capital {
        total: _,
        bank: _,
        inv: _,
        other: _,
        inv_day: _,
    } = capital;
    for CapPoint { date: _, total: _ } in history {}
    let Month {
        ym: _,
        exp: _,
        inc: _,
        prev_same_days: _,
        prev_total: _,
    } = month;
    for Cat { name, sum: _ } in cats {
        hide(name);
    }
    for MonthSum {
        ym: _,
        exp: _,
        inc: _,
        cats,
    } in months
    {
        for Cat { name, sum: _ } in cats {
            hide(name);
        }
    }
    for Op {
        date: _,
        time,
        kind: _,
        title,
        cat,
        amount: _,
        account,
        hold: _,
        orig,
        // Посилання обмежує набір символів (`is_id`): маска зламала б їх.
        id: _,
        sub,
        mcc: _,
        comment,
        counter,
        note,
        memo,
        memo_masked,
        tag,
        tag_key: _,
        cashback: _,
        commission: _,
        balance: _,
        in_op,
        rate: _,
        refund: _,
        refund_of: _,
        refunded_by: _,
        pair: _,
        manual: _,
    } in ops
    {
        for text in [sub, comment, counter, note, tag] {
            hide_opt(text);
        }
        *memo_masked = memo.as_mut().is_some_and(|text| !unchanged(text, hide));
        if let Some(Orig { amount: _, ccy: _ }) = in_op {}
        hide_opt(time);
        hide(title);
        hide(cat);
        hide(account);
        if let Some(Orig { amount: _, ccy: _ }) = orig {}
    }
    for Pay {
        date: _,
        kind: _,
        title,
        amount: _,
        no,
    } in pays
    {
        hide(title);
        hide_tag_opt(no);
    }
    if let Some(Months { from: _, to: _ }) = calendar {}
    for Regular {
        // Відбиток: обмежений перевіркою (`is_mark`).
        key: _,
        mark: _,
        name,
        cat,
        period: _,
        amount: _,
        orig,
        month: _,
        last: _,
        next: _,
        live: _,
        note,
        why,
        conf,
        ops: _,
        masked,
    } in subs
        .iter_mut()
        .chain(finds)
        .chain(subs_off.iter_mut().flatten())
    {
        flag(masked, "name", name, hide);
        flag(masked, "cat", cat, hide);
        flag_opt(masked, "note", note);
        for text in [why, conf] {
            hide_opt(text);
        }
        if let Some(Orig { amount: _, ccy: _ }) = orig {}
    }
    for Position {
        symbol,
        name,
        value: _,
        share: _,
        day_pct: _,
        total_pct: _,
        card,
    } in positions
    {
        hide(name);
        hide_tag(symbol);
        if let Some(card) = card {
            mask_card(card);
        }
    }
    if let Some(advisor) = advisor {
        mask_advisor(advisor);
    }
    if let Some(invest) = invest {
        mask_invest(invest);
    }
    for Invoice {
        client,
        no,
        amount: _,
        ccy: _,
        date: _,
        due: _,
        paid: _,
        uah: _,
        // Обмежений перевіркою (`is_ref`).
        project: _,
        doc: _,
        masked,
    } in invoices
    {
        flag(masked, "client", client, hide);
        flag(masked, "no", no, hide_tag);
    }
    for Debt {
        who,
        note,
        date: _,
        amount: _,
        title,
        person: _,
        key: _,
        op: _,
        masked,
    } in debts.iter_mut().chain(debts_back)
    {
        flag(masked, "who", who, hide);
        hide_opt(note);
        hide_opt(title);
    }
    if let Some(Edit {
        cats,
        tags,
        tag_cats,
        who,
        bank: _,
        delete: _,
    }) = edit
    {
        // Назву категорії й імʼя телефон повертає дослівно: зі зірочками Mac завів би нові.
        cats.retain_mut(|EditCat { name, subs }| {
            subs.retain_mut(|sub| unchanged(sub, hide));
            unchanged(name, hide)
        });
        for EditTag { key: _, name } in tags {
            hide(name);
        }
        for list in [tag_cats, who] {
            list.retain_mut(|name| unchanged(name, hide));
        }
    }
    if let Some(Fop {
        year: _,
        account,
        accounts_n: _,
        ep_pct: _,
        vz_pct: _,
        quarters: _,
        income: _,
        ep: _,
        vz: _,
        esv: _,
        total: _,
        last_year: _,
        last_q: _,
        declare: _,
        pay: _,
    }) = fop
    {
        hide_opt(account);
    }
    for Mcc { code: _, name } in mccs {
        hide(name);
    }
    for Account {
        name,
        ccy: _,
        balance: _,
        uah: _,
    } in accounts
    {
        hide(name);
    }
    if let Some(Forecast {
        spent: _,
        typ: _,
        left: _,
        subs: _,
        subs_n: _,
        rest: _,
        proj: _,
    }) = forecast
    {}
    for Project {
        id: _,
        mark: _,
        client,
        client_at: _,
        name,
        status: _,
        paid: _,
        rate: _,
        tax: _,
        usd: _,
        net: _,
        taxed: _,
        uah: _,
        days: _,
        open,
        rows,
        masked,
    } in projects
    {
        flag(masked, "client", client, hide);
        flag(masked, "name", name, hide);
        for no in open {
            flag(masked, "open", no, hide_tag);
        }
        mask_rows(rows);
    }
    for Template {
        name,
        rate: _,
        tax: _,
        usd: _,
        rows,
        masked,
    } in templates
    {
        flag(masked, "name", name, hide);
        mask_rows(rows);
    }
    for Client {
        key,
        name,
        reg,
        addr,
        agr,
        agr_date,
        ccy: _,
        format: _,
        masked,
    } in clients
    {
        for (field, text) in [
            ("key", key),
            ("name", name),
            ("reg", reg),
            ("addr", addr),
            ("agr", agr),
            ("agr_date", agr_date),
        ] {
            flag(masked, field, text, hide);
        }
    }
    // Профіль і номер телефон повертає Mac дослівно: зі зірочками Mac їх не
    // впізнав би, тож краще їх не показувати взагалі.
    profiles.retain_mut(|label| unchanged(label, hide));
    for WorkType {
        key: _,
        name,
        slot: _,
    } in work_types
    {
        hide(name);
    }
    if next_invoice
        .as_mut()
        .is_some_and(|no| !unchanged(no, hide_tag))
    {
        *next_invoice = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_compiles() {
        assert!(RULES.is_some());
    }
}
