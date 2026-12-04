//! A content stream into positioned text runs.
//!
//! The operators that matter are the ones that place and show text: `Tf`, `TL`, `Td`,
//! `TD`, `Tm`, `T*`, `Tj`, `TJ`, `'`, `"`, inside the `q`/`Q`/`cm` graphics state. Every
//! other operator is read and ignored, which is what makes an unknown graphics operator a
//! non-event rather than a parse failure.
//!
//! Only the **start** of each shown string is kept. Rows are built by baseline, so an
//! approximated advance width would add error to the one coordinate that matters and none
//! to the one that does not.

use std::collections::BTreeMap;

use crate::Problem;
use crate::TextItem;
use crate::document::FontDecoder;
use crate::encoding::{decode_cp1252, is_delimiter, is_pdf_whitespace, latin1_to_string};
use crate::object::{
    Cursor, read_hex_string, read_literal_string, read_name, read_number_token, skip_whitespace,
};

/// How many operands are kept before the oldest are dropped: an operator takes at most a
/// few, and a stream of numbers with no operator must not grow without bound.
const MAX_OPERANDS: usize = 64;

/// One operand of a content stream.
#[derive(Debug, Clone, PartialEq)]
enum Operand {
    /// A shown string, literal or hex.
    Str(Vec<u8>),
    /// A number.
    Number(f64),
    /// A name, such as the font in `Tf`.
    Name(String),
    /// An array, which `TJ` uses.
    Array(Vec<Operand>),
    /// Anything else, including the operator itself.
    Other,
}

/// A 2-D affine transform, in the PDF's order.
type Matrix = [f64; 6];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn multiply(left: &Matrix, right: &Matrix) -> Matrix {
    [
        left[0] * right[0] + left[2] * right[1],
        left[1] * right[0] + left[3] * right[1],
        left[0] * right[2] + left[2] * right[3],
        left[1] * right[2] + left[3] * right[3],
        left[0] * right[4] + left[2] * right[5] + left[4],
        left[1] * right[4] + left[3] * right[5] + left[5],
    ]
}

/// The text object's state.
struct TextState {
    font_name: String,
    font_size: f64,
    leading: f64,
    /// The text matrix: where the next run starts, relative to the text line.
    tm: Matrix,
    /// The text line matrix: the start of the current line.
    tlm: Matrix,
}

/// Everything one page's content stream needs while it is walked.
struct Shower<'a> {
    fonts: &'a BTreeMap<String, FontDecoder>,
    items: &'a mut Vec<TextItem>,
    problems: &'a mut Vec<Problem>,
    missing_fonts: Vec<String>,
    text_left: &'a mut usize,
}

impl Shower<'_> {
    /// Place one shown string. `false` means the text budget is spent.
    fn show(&mut self, bytes: &[u8], state: &TextState, ctm: &Matrix) -> bool {
        let size = if state.font_size > 0.0 {
            state.font_size
        } else {
            10.0
        };
        let placed = multiply(ctm, &state.tm);

        let (text, font) = match self.fonts.get(&state.font_name) {
            Some(decoder) => (decoder.decode(bytes), state.font_name.clone()),
            None => {
                if !state.font_name.is_empty() && !self.missing_fonts.contains(&state.font_name) {
                    self.missing_fonts.push(state.font_name.clone());
                    self.problems.push(Problem::MissingFont(state.font_name.clone()));
                }
                // No declared font: cp1252 is the best reading of the bytes.
                (decode_cp1252(bytes), state.font_name.clone())
            }
        };
        if text.is_empty() {
            return true;
        }
        if text.len() > *self.text_left {
            // Keep the prefix the budget allows rather than dropping the whole run: half a
            // sentence is still the document's text, and the caller is told it was cut.
            let mut kept = String::new();
            for character in text.chars() {
                if kept.len() + character.len_utf8() > *self.text_left {
                    break;
                }
                kept.push(character);
            }
            *self.text_left = 0;
            if !kept.is_empty() {
                self.items.push(TextItem {
                    x: placed[4] as f32,
                    y: placed[5] as f32,
                    size: size as f32,
                    font,
                    text: kept,
                });
            }
            return false;
        }
        *self.text_left -= text.len();
        self.items.push(TextItem {
            x: placed[4] as f32,
            y: placed[5] as f32,
            size: size as f32,
            font,
            text,
        });
        true
    }
}

/// Walk `data`, appending every run of text to `items`.
///
/// Returns `false` when the text budget ran out; the caller stops collecting from the rest
/// of the document, because a document cut at a page is still a document.
pub(crate) fn render(
    data: &[u8],
    fonts: &BTreeMap<String, FontDecoder>,
    items: &mut Vec<TextItem>,
    problems: &mut Vec<Problem>,
    text_left: &mut usize,
) -> bool {
    let mut cursor = Cursor::new(data, 0);
    let mut operands: Vec<Operand> = Vec::new();
    let mut ctm_stack: Vec<Matrix> = Vec::new();
    let mut ctm = IDENTITY;
    let mut state = TextState {
        font_name: String::new(),
        font_size: 0.0,
        leading: 0.0,
        tm: IDENTITY,
        tlm: IDENTITY,
    };
    let mut shower = Shower {
        fonts,
        items,
        problems,
        missing_fonts: Vec::new(),
        text_left,
    };

    loop {
        skip_whitespace(&mut cursor);
        if cursor.peek().is_none() {
            break;
        }
        let before = cursor.pos;
        let Some(operand) = read_operand(&mut cursor) else {
            break;
        };
        if !matches!(operand, Operand::Other) {
            operands.push(operand);
            if operands.len() > MAX_OPERANDS {
                let excess = operands.len() - MAX_OPERANDS;
                operands.drain(0..excess);
            }
            continue;
        }

        let start = cursor.pos;
        while let Some(byte) = cursor.peek() {
            if is_pdf_whitespace(byte) || is_delimiter(byte) {
                break;
            }
            cursor.pos += 1;
        }
        if cursor.pos == before {
            cursor.pos += 1;
            continue;
        }
        let operator = latin1_to_string(&data[start..cursor.pos]);
        let numbers: Vec<f64> = operands
            .iter()
            .filter_map(|item| match item {
                Operand::Number(value) => Some(*value),
                _ => None,
            })
            .collect();
        let arg = |index: usize, fallback: f64| numbers.get(index).copied().unwrap_or(fallback);

        let mut exhausted = false;
        match operator.as_str() {
            "q" => ctm_stack.push(ctm),
            "Q" => ctm = ctm_stack.pop().unwrap_or(IDENTITY),
            "cm" => {
                if numbers.len() >= 6 {
                    let matrix = [
                        arg(0, 1.0),
                        arg(1, 0.0),
                        arg(2, 0.0),
                        arg(3, 1.0),
                        arg(4, 0.0),
                        arg(5, 0.0),
                    ];
                    ctm = multiply(&ctm, &matrix);
                }
            }
            "BT" => {
                state.tm = IDENTITY;
                state.tlm = IDENTITY;
            }
            "Tf" => {
                state.font_name = operands
                    .iter()
                    .find_map(|item| match item {
                        Operand::Name(name) => Some(name.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                state.font_size = numbers.last().copied().unwrap_or(0.0);
            }
            "TL" => state.leading = arg(0, 0.0),
            "Td" | "TD" => {
                let tx = arg(0, 0.0);
                let ty = arg(1, 0.0);
                if operator == "TD" {
                    state.leading = -ty;
                }
                state.tlm = multiply(&state.tlm, &[1.0, 0.0, 0.0, 1.0, tx, ty]);
                state.tm = state.tlm;
            }
            "Tm" => {
                if numbers.len() >= 6 {
                    state.tm = [
                        arg(0, 1.0),
                        arg(1, 0.0),
                        arg(2, 0.0),
                        arg(3, 1.0),
                        arg(4, 0.0),
                        arg(5, 0.0),
                    ];
                    state.tlm = state.tm;
                }
            }
            "T*" => {
                state.tlm = multiply(&state.tlm, &[1.0, 0.0, 0.0, 1.0, 0.0, -state.leading]);
                state.tm = state.tlm;
            }
            "Tj" | "'" | "\"" => {
                if operator != "Tj" {
                    state.tlm = multiply(&state.tlm, &[1.0, 0.0, 0.0, 1.0, 0.0, -state.leading]);
                    state.tm = state.tlm;
                }
                for item in &operands {
                    if let Operand::Str(bytes) = item
                        && !shower.show(bytes, &state, &ctm)
                    {
                        exhausted = true;
                        break;
                    }
                }
            }
            "TJ" => {
                if let Some(Operand::Array(array)) = operands
                    .iter()
                    .rev()
                    .find(|item| matches!(item, Operand::Array(_)))
                {
                    for item in array {
                        if let Operand::Str(bytes) = item
                            && !shower.show(bytes, &state, &ctm)
                        {
                            exhausted = true;
                            break;
                        }
                    }
                }
            }
            _ => {}
        }
        operands.clear();
        if exhausted {
            return false;
        }
    }
    true
}

fn read_operand(cursor: &mut Cursor<'_>) -> Option<Operand> {
    skip_whitespace(cursor);
    let byte = cursor.peek()?;
    if byte == b'(' {
        return Some(Operand::Str(read_literal_string(cursor)));
    }
    if byte == b'<' {
        if cursor.peek_at(1) == Some(b'<') {
            return Some(Operand::Other);
        }
        return Some(Operand::Str(read_hex_string(cursor)));
    }
    if byte == b'/' {
        return Some(Operand::Name(read_name(cursor)));
    }
    if byte == b'[' {
        cursor.pos += 1;
        let mut items: Vec<Operand> = Vec::new();
        loop {
            skip_whitespace(cursor);
            let Some(next) = cursor.peek() else {
                break;
            };
            if next == b']' {
                cursor.pos += 1;
                break;
            }
            let before = cursor.pos;
            if let Some(item) = read_operand(cursor)
                && !matches!(item, Operand::Other)
            {
                items.push(item);
            }
            if cursor.pos == before {
                cursor.pos += 1;
            }
        }
        return Some(Operand::Array(items));
    }
    let saved = cursor.pos;
    if let Some(number) = read_number_token(cursor) {
        return Some(Operand::Number(number));
    }
    cursor.pos = saved;
    Some(Operand::Other)
}
