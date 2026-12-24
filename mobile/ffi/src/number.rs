//! Числа з полів кошторису. Незрозуміле — помилка поля, а не мовчазний нуль,
//! інакше «1,5,2» тихо стерло б суму.

/// Довше за це людина в поле ціни не набирає.
const MAX_CHARS: usize = 32;

#[derive(Debug, PartialEq)]
pub(crate) struct BadNumber;

/// Звичайний і нерозривні пробіли, якими розділяють розряди.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\u{a0}' | '\u{2007}' | '\u{2009}' | '\u{202f}')
}

pub(crate) fn parse(text: &str) -> Result<f64, BadNumber> {
    if text.chars().count() > MAX_CHARS {
        return Err(BadNumber);
    }
    let text = text.trim_matches(is_space);
    if text.is_empty() {
        return Ok(0.0);
    }
    let (negative, body) = match text.strip_prefix(['-', '\u{2212}']) {
        Some(body) => (true, body),
        None => (false, text),
    };
    let mut plain = String::new();
    let mut chars = body.chars().peekable();
    let mut separated = false;
    let mut after_digit = false;
    while let Some(c) = chars.next() {
        match c {
            '0'..='9' => plain.push(c),
            ',' | '.' if !separated => {
                separated = true;
                plain.push('.');
            }
            // Пробіл годиться лише між цифрами.
            c if is_space(c) && after_digit && chars.peek().is_some_and(char::is_ascii_digit) => {}
            _ => return Err(BadNumber),
        }
        after_digit = c.is_ascii_digit();
    }
    // Самий мінус чи кому відкидає вже розбір: цифр там нема.
    let v: f64 = plain.parse().map_err(|_| BadNumber)?;
    // Віднімання від нуля не дає `-0`.
    Ok(if negative { 0.0 - v } else { v })
}

/// Найкоротший запис, що читається назад у те саме число; `Display` для
/// `f64` не вдається до експоненти.
pub(crate) fn show(v: f64) -> String {
    // `-0` у полі виглядало б помилкою.
    let v = if v == 0.0 { 0.0 } else { v };
    v.to_string().replace('.', ",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_people_type() {
        for (text, want) in [
            ("", 0.0),
            ("   ", 0.0),
            ("\u{a0}\u{202f}", 0.0),
            ("0", 0.0),
            ("8", 8.0),
            ("1,5", 1.5),
            ("1.5", 1.5),
            (",5", 0.5),
            ("5,", 5.0),
            (" 12 ", 12.0),
            ("1 200", 1200.0),
            ("1\u{a0}200,50", 1200.5),
            ("10\u{202f}000\u{2009}000", 10_000_000.0),
            ("-250", -250.0),
            ("\u{2212}0,5", -0.5),
        ] {
            assert_eq!(parse(text), Ok(want), "{text:?}");
        }
        assert_eq!(parse("-0").map(f64::to_bits), Ok(0.0_f64.to_bits()));
    }

    #[test]
    fn refuses_instead_of_guessing() {
        for text in [
            "1,5,2",
            "1.200,50",
            "1..5",
            "abc",
            "12a",
            "1e5",
            "NaN",
            "inf",
            "-",
            "\u{2212}",
            ",",
            ".",
            "-,",
            "--1",
            "+1",
            "1-",
            "- 5",
            "1 ,5",
            "1,\u{a0}5",
            "1  000",
            "\t5",
            "5\n",
            "\u{0661}",
            "\u{ff15}",
            "½",
        ] {
            assert_eq!(parse(text), Err(BadNumber), "{text:?}");
        }
    }

    #[test]
    fn length_is_limited() {
        assert!(parse(&"1".repeat(MAX_CHARS)).is_ok());
        assert_eq!(parse(&"1".repeat(MAX_CHARS + 1)), Err(BadNumber));
    }

    #[test]
    fn shows_short_and_without_grouping() {
        for (v, want) in [
            (8.0, "8"),
            (1.5, "1,5"),
            (0.0, "0"),
            (-0.0, "0"),
            (-12.25, "-12,25"),
            (10_000_000.0, "10000000"),
            (1e-7, "0,0000001"),
            (0.1 + 0.2, "0,30000000000000004"),
        ] {
            assert_eq!(show(v), want);
        }
    }

    #[test]
    fn shown_text_reads_back_to_the_same_bits() {
        let mut values = vec![
            0.1 + 0.2,
            1.0 / 3.0,
            2.0 / 3.0 * 1e6,
            1e-7,
            1.0 / 3.0 * 1e-9,
            1e-13 / 3.0 * 7.0,
            333.33,
            9_999_999.999999998,
            10_000_000.0,
        ];
        values.extend((1..2000).map(|i| f64::from(i) * 5_000.0 / 7.0 / f64::from(i % 13 + 1)));
        for v in values.iter().flat_map(|&v| [v, -v]) {
            let text = show(v);
            assert!(!text.contains(['e', 'E', ' ', '.']), "{text}");
            assert_eq!(parse(&text).map(f64::to_bits), Ok(v.to_bits()), "{text}");
        }
    }
}
