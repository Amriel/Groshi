//! Суми й речення із сумами: Swift лише вибирає між `text` і `hidden`.

use crate::when::plural;

/// Нерозривний пробіл: і між розрядами, і перед знаком валюти.
pub(crate) const NBSP: char = '\u{a0}';
const MINUS: &str = "\u{2212}";
const DOTS: &str = "••••";

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Plain,
    Good,
    Bad,
}

#[derive(uniffi::Record)]
pub struct Sum {
    pub text: String,
    pub hidden: String,
    pub spoken: String,
    pub tone: Tone,
}

#[derive(uniffi::Record)]
pub struct Phrase {
    pub text: String,
    pub hidden: String,
}

/// VoiceOver каже це замість прихованої суми; сталий текст, щоб Swift не складав свого.
#[uniffi::export]
pub fn hidden_spoken() -> String {
    "суму приховано".into()
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Cents {
    /// Цілі; менше за одиницю — з копійками, інакше 40 копійок стали б «0».
    Small,
    Always,
    /// Рахунок клієнту: копійки лише коли є.
    Present,
}

/// Знак валюти — як `CCYSGN` на Mac.
pub(crate) fn symbol(ccy: &str) -> &str {
    match ccy {
        "UAH" => "₴",
        "USD" => "$",
        "EUR" => "€",
        "PLN" => "zł",
        "GBP" => "£",
        "CHF" => "₣",
        "CAD" => "C$",
        // Валюти Mac не розпізнав: число без знака чесніше за чужий.
        "XXX" => "",
        other => {
            let code = (2..=10).contains(&other.len())
                && other.starts_with(|c: char| c.is_ascii_uppercase())
                && other
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
            if code {
                other
            } else {
                "—"
            }
        }
    }
}

/// Уголос: три валюти словами, решта — кодом, бо знак VoiceOver читає як попало.
fn word(ccy: &str, whole: u64, fraction: bool) -> &str {
    let (one, few, many, part) = match ccy {
        "UAH" => ("гривня", "гривні", "гривень", "гривні"),
        "USD" => ("долар", "долари", "доларів", "долара"),
        "EUR" => ("євро", "євро", "євро", "євро"),
        "XXX" => return "",
        _ => return ccy,
    };
    if fraction {
        part
    } else {
        plural(whole, one, few, many)
    }
}

fn group(n: u64) -> String {
    spaced(&n.to_string())
}

fn spaced(digits: &str) -> String {
    let mut out = String::with_capacity(digits.len() * 2);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && matches!((digits.len() - i) % 3, 0) {
            out.push(NBSP);
        }
        out.push(c);
    }
    out
}

/// `value` — уже у валюті `ccy`. `signed` — «+» перед додатним.
pub(crate) fn sum(value: f64, ccy: &str, cents: Cents, signed: bool, tone: Tone) -> Sum {
    let value = if value.is_finite() { value } else { 0.0 };
    let abs = value.abs();
    // `round` — пів від нуля.
    let hundredths = (abs * 100.0).round() as u64;
    let with_cents = match cents {
        Cents::Always => true,
        Cents::Present => !matches!(hundredths % 100, 0),
        Cents::Small => abs < 1.0 && hundredths != 0,
    };
    let (whole, part) = if with_cents {
        (hundredths / 100, hundredths % 100)
    } else if cents == Cents::Small && abs < 1.0 {
        (0, 0)
    } else {
        (abs.round() as u64, 0)
    };
    // Знак — після округлення: «−0 ₴» не буває.
    let sign = if whole == 0 && part == 0 {
        ""
    } else if value < 0.0 {
        MINUS
    } else if signed {
        "+"
    } else {
        ""
    };
    let mut number = group(whole);
    if with_cents {
        number.push_str(&format!(",{part:02}"));
    }
    let said = match sign {
        MINUS => "мінус ",
        "+" => "плюс ",
        _ => "",
    };
    let sym = match symbol(ccy) {
        "" => String::new(),
        sym => format!("{NBSP}{sym}"),
    };
    let spoken = format!("{said}{number} {}", word(ccy, whole, part != 0));
    Sum {
        text: format!("{sign}{number}{sym}"),
        hidden: format!("{sign}{DOTS}{sym}"),
        spoken: spoken.trim_end().into(),
        tone,
    }
}

/// Число без валюти: щонайменше `min` знаків після коми, щонайбільше `max`.
pub(crate) fn number(value: f64, min: usize, max: usize, signed: bool) -> String {
    let value = if value.is_finite() { value } else { 0.0 };
    let text = format!("{:.max$}", value.abs());
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let keep = part.trim_end_matches('0').len().max(min);
    let part = part.get(..keep).unwrap_or(part);
    let sign = if text.bytes().all(|b| matches!(b, b'0' | b'.')) {
        ""
    } else if value < 0.0 {
        MINUS
    } else if signed {
        "+"
    } else {
        ""
    };
    let whole = spaced(whole);
    if part.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole},{part}")
    }
}

/// Той самий рядок для голосу: мінус U+2212 VoiceOver пропускає.
pub(crate) fn said(text: &str) -> String {
    text.replace(MINUS, "мінус ").replace('+', "плюс ")
}

/// Замість кількості, з якої разом із ціною склалася б сума.
pub(crate) fn dots() -> &'static str {
    DOTS
}

/// Курс, на який можна ділити: телефон значень не перевіряє.
pub(crate) fn usable(k: f64) -> bool {
    k > 0.0 && k.is_finite()
}

/// «≈ 14 711 $»: та сама сума з позначкою, що вона приблизна.
fn approx(s: Sum) -> Sum {
    Sum {
        text: format!("≈{NBSP}{}", s.text),
        hidden: format!("≈{NBSP}{}", s.hidden),
        spoken: format!("приблизно {}", s.spoken),
        tone: s.tone,
    }
}

/// Валюта показу.
pub(crate) struct Money<'a> {
    k: f64,
    ccy: &'a str,
    /// Друга валюта: курс і код.
    alt: Option<(f64, &'a str)>,
}

impl<'a> Money<'a> {
    pub fn new(show: &'a phone_core::Base, rates: &'a [phone_core::Rate]) -> Self {
        let k = if usable(show.k) { show.k } else { 1.0 };
        // Правило `ALT()` на Mac: гривня → долар, інакше → гривня.
        let other = if show.ccy == "UAH" { "USD" } else { "UAH" };
        let alt = rates
            .iter()
            .find(|r| r.ccy == other && usable(r.k))
            .map(|r| (r.k, r.ccy.as_str()));
        Money {
            k,
            ccy: &show.ccy,
            alt,
        }
    }

    /// Чи це валюта показу.
    pub fn is(&self, ccy: &str) -> bool {
        self.ccy == ccy
    }

    pub fn alt_ccy(&self) -> Option<&str> {
        self.alt.map(|(_, ccy)| ccy)
    }

    /// Друга валюта під головною сумою.
    pub fn alt(&self, uah: f64) -> Option<Sum> {
        self.alt
            .map(|(k, ccy)| approx(sum(uah / k, ccy, Cents::Small, false, Tone::Plain)))
    }

    /// Те саме для операції: з копійками й знаком, як точна сума.
    pub fn alt_exact(&self, uah: f64) -> Option<Sum> {
        self.alt
            .map(|(k, ccy)| approx(sum(uah / k, ccy, Cents::Always, true, Tone::Plain)))
    }

    /// Точна сума без знака плюса: для тексту «за покупку … на 450,00 ₴».
    pub fn cents(&self, uah: f64) -> Sum {
        sum(self.value(uah), self.ccy, Cents::Always, false, Tone::Plain)
    }

    /// «≈ 13 164 ₴»: оцінка, а не факт.
    pub fn about(&self, uah: f64) -> Sum {
        approx(self.plain(uah))
    }

    pub fn value(&self, uah: f64) -> f64 {
        uah / self.k
    }

    pub fn plain(&self, uah: f64) -> Sum {
        sum(self.value(uah), self.ccy, Cents::Small, false, Tone::Plain)
    }

    pub fn signed(&self, uah: f64, tone: Tone) -> Sum {
        sum(self.value(uah), self.ccy, Cents::Small, true, tone)
    }

    pub fn exact(&self, uah: f64, tone: Tone) -> Sum {
        sum(self.value(uah), self.ccy, Cents::Always, true, tone)
    }
}

/// Відсоток з одним знаком, ціле — без «,0».
pub(crate) fn percent(value: f64, signed: bool) -> String {
    let tenths = (value.abs() * 10.0).round() as u64;
    let sign = if tenths == 0 {
        ""
    } else if value < 0.0 {
        MINUS
    } else if signed {
        "+"
    } else {
        ""
    };
    let (whole, part) = (group(tenths / 10), tenths % 10);
    if part == 0 {
        format!("{sign}{whole}{NBSP}%")
    } else {
        format!("{sign}{whole},{part}{NBSP}%")
    }
}

fn shown(s: &Sum) -> &str {
    &s.text
}

fn masked(s: &Sum) -> &str {
    &s.hidden
}

/// Один шаблон на обидва рядки, щоб речення не розійшлися.
pub(crate) fn phrase(build: impl Fn(fn(&Sum) -> &str) -> String) -> Phrase {
    Phrase {
        text: build(shown),
        hidden: build(masked),
    }
}
