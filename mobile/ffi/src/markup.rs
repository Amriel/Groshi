//! Розмітка відповіді «Порадника» → готові блоки. Правила ті самі, що в `advMd()`
//! на Mac: заголовки, абзаци, списки, таблиці, код і жирне. Посилань і картинок
//! немає навмисно: у відповіді чужий текст, і вести кудись він не має.

use crate::Phrase;

/// Під «оком» кожна цифра стає крапкою: довжина та сама, тож рядки не
/// переламуються, коли око натиснули.
pub(crate) fn no_digits(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_numeric() { '•' } else { c })
        .collect()
}

pub(crate) fn phrase(text: &str) -> Phrase {
    Phrase {
        text: text.into(),
        hidden: no_digits(text),
    }
}

/// Клітинок таблиць на одну відповідь. Коротші рядки доповнюються до найширшого, тож
/// крива таблиця на кілька кілобайтів дала б мільйони клітинок і вбила б апку, а
/// після Face ID та сама відповідь прийшла б знову. Понад межу рядки лишаються текстом.
const MAX_CELLS: usize = 4_000;

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub hidden: String,
    pub bold: bool,
    pub code: bool,
}

#[derive(uniffi::Record, Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub runs: Vec<Run>,
    /// Стовпець чисел: притиснути праворуч.
    pub number: bool,
}

#[derive(uniffi::Enum, Clone, Debug, PartialEq)]
pub enum TextBlock {
    Head {
        runs: Vec<Run>,
        big: bool,
    },
    Text {
        runs: Vec<Run>,
    },
    /// `mark` — «•» або «1.».
    Item {
        mark: String,
        runs: Vec<Run>,
    },
    Table {
        head: Vec<Cell>,
        rows: Vec<Vec<Cell>>,
    },
    Code {
        text: String,
        hidden: String,
    },
}

/// «10 000 ₴» не розривається між рядками: пробіл між розрядами й перед знаком
/// валюти чи відсотком стає нерозривним. Решту пробілів не чіпаємо.
fn glued(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let digit = |at: usize| chars.get(at).is_some_and(char::is_ascii_digit);
    chars
        .iter()
        .enumerate()
        .map(|(at, &c)| {
            let next = at.saturating_add(1);
            let after = |n: usize| digit(next.saturating_add(n));
            let group = after(0) && after(1) && after(2) && !after(3);
            let sign = matches!(chars.get(next), Some('₴' | '$' | '€' | '%'));
            let glue = c == ' ' && at.checked_sub(1).is_some_and(digit) && (group || sign);
            if glue {
                '\u{a0}'
            } else {
                c
            }
        })
        .collect()
}

fn run(text: &str, bold: bool, code: bool, out: &mut Vec<Run>) {
    if !text.is_empty() {
        let text = glued(text);
        out.push(Run {
            hidden: no_digits(&text),
            text,
            bold,
            code,
        });
    }
}

/// `**жирне**`; зірочка всередині — уже не жирне, як і на Mac.
fn bolds(mut text: &str, out: &mut Vec<Run>) {
    let mut plain = String::new();
    while let Some((before, rest)) = text.split_once("**") {
        let inner = rest
            .split_once('*')
            .filter(|(inner, after)| !inner.is_empty() && after.starts_with('*'));
        if let Some((inner, after)) = inner {
            plain.push_str(before);
            run(&plain, false, false, out);
            plain.clear();
            run(inner, true, false, out);
            text = after.strip_prefix('*').unwrap_or(after);
        } else {
            // Непарне: перша зірочка лишається текстом, шукаємо далі від другої.
            plain.push_str(before);
            plain.push('*');
            text = text
                .get(before.len().saturating_add(1)..)
                .unwrap_or_default();
        }
    }
    plain.push_str(text);
    run(&plain, false, false, out);
}

fn inline(mut text: &str, out: &mut Vec<Run>) {
    while let Some((before, rest)) = text.split_once('`') {
        let Some((code, after)) = rest.split_once('`') else {
            break;
        };
        bolds(before, out);
        run(code, false, true, out);
        text = after;
    }
    bolds(text, out);
}

fn runs(text: &str) -> Vec<Run> {
    let mut out = Vec::new();
    inline(text, &mut out);
    out
}

/// Набране людиною, як є: на Mac питання показується без розмітки.
pub(crate) fn plain(text: &str) -> Vec<TextBlock> {
    let text = glued(text);
    vec![TextBlock::Text {
        runs: vec![Run {
            hidden: no_digits(&text),
            text,
            bold: false,
            code: false,
        }],
    }]
}

/// Рядок без позначки списку. Після неї має бути пробіл: «-5 ₴» — не список.
fn bullet(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix(['-', '*', '•'])?;
    rest.starts_with(char::is_whitespace)
        .then(|| rest.trim_start())
        .filter(|r| !r.is_empty())
}

fn numbered(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    let (number, rest) = line.split_once(['.', ')'])?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let item = rest.trim_start();
    (rest.starts_with(char::is_whitespace) && !item.is_empty()).then_some((number, item))
}

/// Номер беремо з тексту: між пунктами з порожнім рядком лічба не має
/// починатися знову.
fn list_item(line: &str) -> Option<(String, &str)> {
    bullet(line)
        .map(|item| ("•".to_string(), item))
        .or_else(|| numbered(line).map(|(n, item)| (format!("{n}."), item)))
}

fn heading(line: &str) -> Option<(bool, &str)> {
    let rest = line.trim_start_matches('#');
    let level = line.len().saturating_sub(rest.len());
    if !(1..=6).contains(&level) || !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some((level <= 2, rest.trim()))
}

fn is_row(line: &str) -> bool {
    let line = line.trim();
    line.len() >= 2 && line.starts_with('|') && line.ends_with('|')
}

/// «|---|:--:|»: під рядком заголовків.
fn is_ruler(line: &str) -> bool {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    line.split('|').all(|cell| {
        let cell = cell.trim();
        let cell = cell.strip_prefix(':').unwrap_or(cell);
        let cell = cell.strip_suffix(':').unwrap_or(cell);
        cell.len() >= 2 && cell.bytes().all(|b| b == b'-')
    })
}

fn is_table(line: &str, next: Option<&&str>) -> bool {
    is_row(line) && next.is_some_and(|n| is_ruler(n))
}

fn cells(line: &str) -> Vec<&str> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    line.split('|').map(str::trim).collect()
}

/// «21 370 ₴», «−5%», «**$12**» — число; «—» і порожнє про стовпець не кажуть.
fn numeric(cell: &str) -> Option<bool> {
    let bare = cell.trim_start_matches(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '*' | '+' | '-' | '−' | '–' | '—' | '~' | '≈' | '$' | '€' | '₴'
            )
    });
    if bare.is_empty() {
        return None;
    }
    Some(bare.starts_with(|c: char| c.is_ascii_digit()))
}

/// `None` — у `room` не вміщається.
fn table(head: &str, body: &[&str], room: &mut usize) -> Option<TextBlock> {
    let head = cells(head);
    let body: Vec<Vec<&str>> = body.iter().map(|line| cells(line)).collect();
    let width = body.iter().map(Vec::len).fold(head.len(), usize::max);
    *room = room.checked_sub(width.saturating_mul(body.len().saturating_add(1)))?;
    let numbers: Vec<bool> = (0..width)
        .map(|i| {
            let mut seen = body
                .iter()
                .filter_map(|row| row.get(i).and_then(|c| numeric(c)))
                .peekable();
            seen.peek().is_some() && seen.all(|n| n)
        })
        .collect();
    // Модель буває неуважна: коротший рядок доповнюємо, інакше стовпці зʼїхали б.
    let line = |row: &[&str]| -> Vec<Cell> {
        numbers
            .iter()
            .enumerate()
            .map(|(i, number)| Cell {
                runs: row.get(i).map(|c| runs(c)).unwrap_or_default(),
                number: *number,
            })
            .collect()
    };
    Some(TextBlock::Table {
        head: line(&head),
        rows: body.iter().map(|row| line(row)).collect(),
    })
}

fn starts_block(line: &str, next: Option<&&str>) -> bool {
    line.starts_with("```")
        || heading(line).is_some()
        || list_item(line).is_some()
        || is_table(line, next)
}

pub(crate) fn blocks(text: &str) -> Vec<TextBlock> {
    let lines: Vec<&str> = text.lines().collect();
    let mut left = lines.as_slice();
    let mut room = MAX_CELLS;
    let mut out = Vec::new();
    while let Some((&line, rest)) = left.split_first() {
        if line.starts_with("```") {
            let len = rest
                .iter()
                .position(|l| l.starts_with("```"))
                .unwrap_or(rest.len());
            let (code, after) = rest.split_at(len);
            let text = code.join("\n");
            out.push(TextBlock::Code {
                hidden: no_digits(&text),
                text,
            });
            // Доки відповідь росте, кінця блока ще немає.
            left = after.get(1..).unwrap_or_default();
        } else if line.trim().is_empty() {
            left = rest;
        } else if let Some((big, title)) = heading(line) {
            out.push(TextBlock::Head {
                runs: runs(title),
                big,
            });
            left = rest;
        } else if is_table(line, rest.first()) {
            let body = rest.get(1..).unwrap_or_default();
            let len = body.iter().position(|l| !is_row(l)).unwrap_or(body.len());
            let (body, after) = body.split_at(len);
            let whole = left.len().saturating_sub(after.len());
            out.push(table(line, body, &mut room).unwrap_or_else(|| {
                let lines = left.get(..whole).unwrap_or_default();
                TextBlock::Text {
                    runs: runs(&lines.join("\n")),
                }
            }));
            left = after;
        } else if let Some((mark, item)) = list_item(line) {
            out.push(TextBlock::Item {
                mark,
                runs: runs(item),
            });
            left = rest;
        } else {
            let mut para = runs(line);
            left = rest;
            while let Some((&next, rest)) = left.split_first() {
                if next.trim().is_empty() || starts_block(next, rest.first()) {
                    break;
                }
                run("\n", false, false, &mut para);
                inline(next, &mut para);
                left = rest;
            }
            out.push(TextBlock::Text { runs: para });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_monstrous_table_stays_text() {
        let head = format!("{}|\n{}|\n", "|а".repeat(400), "|--".repeat(400));
        let text = head.clone() + &"||\n".repeat(400);
        let got = blocks(&text);
        assert!(matches!(got.as_slice(), [TextBlock::Text { .. }]));
        // Межа одна на всю відповідь, а не на кожну таблицю.
        let small = "|а|б|\n|--|--|\n".to_string() + &"|1|2|\n".repeat(99) + "\n";
        let got = blocks(&small.repeat(30));
        let tables = got
            .iter()
            .filter(|b| matches!(b, TextBlock::Table { .. }))
            .count();
        assert_eq!((got.len(), tables), (30, MAX_CELLS / 200));
    }

    /// «жирне» — в дужках, `код` — у лапках: так тест читається.
    fn plain(runs: &[Run]) -> String {
        runs.iter()
            .map(|r| match (r.bold, r.code) {
                (true, _) => format!("[{}]", r.text),
                (_, true) => format!("‹{}›", r.text),
                _ => r.text.clone(),
            })
            .collect::<String>()
            .replace('\u{a0}', " ")
    }

    fn drawn(text: &str) -> Vec<String> {
        blocks(text)
            .iter()
            .map(|b| match b {
                TextBlock::Head { runs, big } => {
                    format!("{} {}", if *big { "#" } else { "##" }, plain(runs))
                }
                TextBlock::Text { runs } => plain(runs),
                TextBlock::Item { mark, runs } => format!("{mark} {}", plain(runs)),
                TextBlock::Code { text, .. } => format!("<{text}>"),
                TextBlock::Table { head, rows } => std::iter::once(head)
                    .chain(rows)
                    .map(|row| {
                        row.iter()
                            .map(|c| {
                                format!("{}{}", if c.number { ">" } else { "" }, plain(&c.runs))
                            })
                            .collect::<Vec<_>>()
                            .join("|")
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            })
            .collect()
    }

    #[test]
    fn an_answer_becomes_blocks() {
        let text = "У грудні **41 996 ₴**.\nДругий рядок\n\n## Що робити\n- раз\n- **два**\n\n1. перше\n\n2) друге\n### Код\n```sql\na | b\n- c\n```\nКінець `x*y`";
        assert_eq!(
            drawn(text),
            [
                "У грудні [41 996 ₴].\nДругий рядок",
                "# Що робити",
                "• раз",
                "• [два]",
                "1. перше",
                "2. друге",
                "## Код",
                "<a | b\n- c>",
                "Кінець ‹x*y›",
            ]
        );
    }

    #[test]
    fn a_table_knows_its_number_columns_and_survives_ragged_rows() {
        let text = "Ось:\n| Категорія | Грудень | Частка |\n|---|---:|:--:|\n| Житло | 21 370 ₴ | **51%** |\n| Техніка | — |\n| Решта | −5 | 4% | зайве |\nдалі";
        assert_eq!(
            drawn(text),
            [
                "Ось:",
                "Категорія|>Грудень|>Частка|\nЖитло|>21 370 ₴|>[51%]|\nТехніка|>—|>|\nРешта|>−5|>4%|зайве",
                "далі",
            ]
        );
        assert_eq!(
            drawn("| не | таблиця |\nбо без риски"),
            ["| не | таблиця |\nбо без риски"]
        );
    }

    #[test]
    fn what_only_looks_like_markup_stays_text() {
        for text in [
            "-5 ₴ за день",
            "2026.12 було так",
            "#тег",
            "****",
            "a ** b",
            "непарна `лапка",
            "[текст](https://example.com) ![x](y)",
            "<b>не тег</b>",
        ] {
            assert_eq!(drawn(text), [text]);
        }
        assert_eq!(drawn("***x***"), ["*[x]*"]);
        assert_eq!(drawn(""), [""; 0]);
    }

    // Відповідь росте по літері: жоден її початок не має впасти чи загубити текст.
    #[test]
    fn every_beginning_of_an_answer_can_be_drawn() {
        let text =
            "# Стан\n**Разом** `код`\n| а | б |\n|--|--|\n| 1 | 2 |\n```\nx\n```\n1. так\n• ні";
        for (at, _) in text.char_indices() {
            let part = &text[..at];
            let letters = |s: &str| s.chars().filter(|c| c.is_alphabetic()).count();
            let shown: String = drawn(part).concat();
            assert!(letters(&shown) >= letters(part), "{part}");
        }
    }

    #[test]
    fn the_eye_hides_every_digit_and_keeps_the_length() {
        let Some(TextBlock::Text { runs }) = blocks("Було 1 234,50 ₴ і **7%**").into_iter().next()
        else {
            panic!("мав бути абзац")
        };
        let hidden: String = runs.iter().map(|r| r.hidden.as_str()).collect();
        assert_eq!(hidden, "Було •\u{a0}•••,••\u{a0}₴ і •%");
        assert_eq!(no_digits("½ ² ٣"), "• • •");
    }

    #[test]
    fn a_number_stays_on_one_line() {
        assert_eq!(
            glued("за 10 000 ₴ на 3 дні"),
            "за 10\u{a0}000\u{a0}₴ на 3 дні"
        );
        assert_eq!(glued("1 234 567,5 %"), "1\u{a0}234\u{a0}567,5\u{a0}%");
        // Рік і кількість — різні числа.
        assert_eq!(glued("у 2026 1500 разів, 5 12"), "у 2026 1500 разів, 5 12");
        assert_eq!(glued(" 100"), " 100");
    }
}
