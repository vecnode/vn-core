//! A table a person can hand to somebody else.
//!
//! Exports are where a desktop program becomes dangerous. A scan result, an invoice list or a
//! rule set leaves as CSV, somebody opens it in a spreadsheet, and a cell that starts with `=`
//! is not text to that spreadsheet — it is a formula. `=cmd|' /C calc'!A0` is the demonstration
//! everybody quotes; the export path here is a file name or a rule subject, and both are
//! strings an attacker chooses.
//!
//! Quoting does not stop it. RFC 4180 says a field containing a comma, a quote or a newline is
//! wrapped in quotes, and a wrapped `=cmd|…` is *still* a formula when the file is opened. The
//! mitigation is a different one: a leading apostrophe, which both Excel and LibreOffice treat
//! as "this cell is text". That decision is a [`Policy`], because a caller that would rather
//! drop the row and say so should be able to say so.
//!
//! The other half is the reader. [`parse`] takes a bounded slice, returns borrowed cells where
//! it can, and refuses rather than allocating its way through a hostile file.

use std::borrow::Cow;
use std::fmt;

/// What to do with a cell a spreadsheet would read as a formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Formula {
    /// Prefix the cell with `'`, which a spreadsheet reads as "text".
    ///
    /// The cell keeps its content; a person sees `'=cmd` in the formula bar and `=cmd` in the
    /// grid. This is the default because a silently missing row is worse than a visible one.
    #[default]
    Neutralise,
    /// Refuse to write the row at all, naming the column.
    ///
    /// For a caller that would rather fail loudly than hand somebody a file with an apostrophe
    /// in it — an importer that will read the file back, for instance.
    Refuse,
}

/// The limits and the formula rule a call uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// What to do with a cell a spreadsheet would evaluate.
    pub formula: Formula,
    /// The most rows [`parse`] will return.
    pub max_rows: usize,
    /// The largest input [`parse`] will look at, in bytes.
    pub max_bytes: usize,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            formula: Formula::Neutralise,
            max_rows: 100_000,
            max_bytes: 16 * 1024 * 1024,
        }
    }
}

/// Why a CSV could not be written or read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsvError {
    /// The input is larger than the policy allows.
    TooLarge {
        /// The limit, in bytes.
        limit: usize,
    },
    /// The input has more rows than the policy allows.
    TooManyRows {
        /// The limit, in rows.
        limit: usize,
    },
    /// A quoted field was still open at the end of the input.
    UnterminatedQuote {
        /// The byte offset of the opening quote.
        at: usize,
    },
    /// A quote appeared where it cannot belong.
    ///
    /// A quote inside an unquoted field, or after a closing quote and before the delimiter.
    StrayQuote {
        /// The byte offset of the quote.
        at: usize,
    },
    /// A cell would be read as a formula and the policy is [`Formula::Refuse`].
    Formula {
        /// The zero-based column the cell is in.
        column: usize,
    },
}

impl fmt::Display for CsvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { limit } => write!(f, "the file is larger than {limit} bytes"),
            Self::TooManyRows { limit } => write!(f, "the file has more than {limit} rows"),
            Self::UnterminatedQuote { at } => {
                write!(f, "a quoted field opened at byte {at} is never closed")
            }
            Self::StrayQuote { at } => write!(f, "a quote at byte {at} does not start a field"),
            Self::Formula { column } => {
                write!(f, "column {column} would be read as a formula")
            }
        }
    }
}

impl std::error::Error for CsvError {}

/// One row of a parsed file.
///
/// The cells are borrowed from the input whenever the field had no `""` escape; a field that
/// did is the only case that allocates, because `"a""b"` is not a contiguous slice of `"a""b"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row<'a> {
    cells: Vec<Cow<'a, str>>,
}

impl<'a> Row<'a> {
    /// The cells, in file order.
    #[must_use]
    pub fn cells(&self) -> &[Cow<'a, str>] {
        &self.cells
    }

    /// The cell at `index`, if the row is that wide.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&str> {
        self.cells.get(index).map(Cow::as_ref)
    }

    /// How many cells the row holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    /// Whether the row holds no cells at all. A blank line is one empty cell, not an empty row.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
}

/// Write one row, terminated by `\n`, into `out`.
///
/// The row is written with RFC 4180 quoting, and — when the policy is
/// [`Formula::Neutralise`] — a leading apostrophe on a cell a spreadsheet would evaluate. With
/// [`Formula::Refuse`] nothing is written and the error names the column, so a refused export
/// leaves the caller's buffer exactly as it was.
pub fn write_row(out: &mut String, cells: &[&str], formula: Formula) -> Result<(), CsvError> {
    if formula == Formula::Refuse
        && let Some(column) = cells.iter().position(|cell| is_a_formula(cell))
    {
        return Err(CsvError::Formula { column });
    }

    let mut first = true;
    for cell in cells {
        if !first {
            out.push(',');
        }
        first = false;
        if formula == Formula::Neutralise && is_a_formula(cell) {
            out.push('\'');
        }
        write_field(out, cell);
    }
    out.push('\n');
    Ok(())
}

/// Write one field, quoting it only when RFC 4180 requires it.
fn write_field(out: &mut String, cell: &str) {
    if !cell.contains([',', '"', '\n', '\r']) {
        out.push_str(cell);
        return;
    }
    out.push('"');
    for ch in cell.chars() {
        if ch == '"' {
            out.push('"');
        }
        out.push(ch);
    }
    out.push('"');
}

/// Whether a spreadsheet would evaluate this cell.
///
/// `=`, `+`, `@`, a tab and a carriage return all begin a formula. A leading `-` is the awkward
/// one: `-3.50` is a number a finance export must keep as a number, while `-2+3` is an
/// expression. So a `-` counts only when what follows is not a plain number — digits, a decimal
/// point and an exponent. That rule is conservative in one direction only: it may neutralise a
/// number written `-1e+5`, and it never lets an expression through.
fn is_a_formula(cell: &str) -> bool {
    let mut chars = cell.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    match first {
        '=' | '+' | '@' | '\t' | '\r' => true,
        '-' => !looks_like_a_number(chars.as_str()),
        _ => false,
    }
}

/// Whether the text after a leading `-` is an unsigned number.
fn looks_like_a_number(rest: &str) -> bool {
    !rest.is_empty()
        && rest
            .chars()
            .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == 'e' || ch == 'E')
}

/// Parse RFC 4180 text into rows, within the policy's limits.
///
/// Accepts `\n`, `\r\n` and a bare `\r` as a row terminator, a quoted field containing
/// delimiters or newlines, and `""` inside a quoted field as one quote. A trailing terminator
/// does not produce a final empty row; a blank line does produce a row of one empty cell, which
/// is what a spreadsheet shows.
///
/// The size limit is checked before anything is allocated, and the row limit while parsing, so a
/// hostile file is refused rather than read.
pub fn parse<'a>(text: &'a str, policy: &Policy) -> Result<Vec<Row<'a>>, CsvError> {
    if text.len() > policy.max_bytes {
        return Err(CsvError::TooLarge {
            limit: policy.max_bytes,
        });
    }
    let mut rows: Vec<Row<'a>> = Vec::new();
    if text.is_empty() {
        return Ok(rows);
    }

    let bytes = text.as_bytes();
    let mut index = 0;
    loop {
        let mut cells: Vec<Cow<'a, str>> = Vec::new();
        loop {
            let (value, next) = field(text, index)?;
            cells.push(value);
            index = next;
            if bytes.get(index) == Some(&b',') {
                index += 1;
            } else {
                break;
            }
        }
        rows.push(Row { cells });
        if rows.len() > policy.max_rows {
            return Err(CsvError::TooManyRows {
                limit: policy.max_rows,
            });
        }

        match bytes.get(index) {
            Some(&b'\r') => {
                index += 1;
                if bytes.get(index) == Some(&b'\n') {
                    index += 1;
                }
            }
            Some(&b'\n') => index += 1,
            _ => {}
        }
        if index >= bytes.len() {
            break;
        }
    }
    Ok(rows)
}

/// Parse one field, returning its value and the offset of the delimiter that ends it.
fn field<'a>(text: &'a str, start: usize) -> Result<(Cow<'a, str>, usize), CsvError> {
    let bytes = text.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        return unquoted(text, start);
    }

    let content_start = start + 1;
    let mut index = content_start;
    let mut segment = content_start;
    let mut owned: Option<String> = None;
    loop {
        match bytes.get(index) {
            None => return Err(CsvError::UnterminatedQuote { at: start }),
            Some(&b'"') => {
                if bytes.get(index + 1) == Some(&b'"') {
                    let buffer = owned.get_or_insert_default();
                    buffer.push_str(&text[segment..index]);
                    buffer.push('"');
                    index += 2;
                    segment = index;
                } else {
                    let value = match owned {
                        Some(mut buffer) => {
                            buffer.push_str(&text[segment..index]);
                            Cow::Owned(buffer)
                        }
                        None => Cow::Borrowed(&text[content_start..index]),
                    };
                    index += 1;
                    return match bytes.get(index) {
                        None | Some(&b',') | Some(&b'\r') | Some(&b'\n') => Ok((value, index)),
                        Some(_) => Err(CsvError::StrayQuote { at: index }),
                    };
                }
            }
            Some(_) => index += 1,
        }
    }
}

/// Parse a field that is not quoted: everything up to the next delimiter.
fn unquoted(text: &str, start: usize) -> Result<(Cow<'_, str>, usize), CsvError> {
    let bytes = text.as_bytes();
    let mut index = start;
    loop {
        match bytes.get(index) {
            None | Some(&b',') | Some(&b'\r') | Some(&b'\n') => {
                return Ok((Cow::Borrowed(&text[start..index]), index));
            }
            Some(&b'"') => return Err(CsvError::StrayQuote { at: index }),
            Some(_) => index += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn neutral() -> Policy {
        Policy {
            formula: Formula::Neutralise,
            ..Policy::default()
        }
    }

    #[test]
    fn a_row_is_written_and_read_back() {
        let mut out = String::new();
        write_row(&mut out, &["at", "kind", "subject"], Formula::Neutralise).expect("a row");
        write_row(&mut out, &["1", "file", "a.txt"], Formula::Neutralise).expect("a row");
        assert_eq!(out, "at,kind,subject\n1,file,a.txt\n");

        let rows = parse(&out, &neutral()).expect("a parse");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].get(0), Some("at"));
        assert_eq!(rows[1].get(2), Some("a.txt"));
    }

    #[test]
    fn a_field_is_quoted_only_when_it_has_to_be() {
        let mut out = String::new();
        write_row(
            &mut out,
            &["plain", "a,b", "a\"b", "a\nb", ""],
            Formula::Neutralise,
        )
        .expect("a row");
        assert_eq!(out, "plain,\"a,b\",\"a\"\"b\",\"a\nb\",\n");

        let rows = parse(&out, &neutral()).expect("a parse");
        let cells = rows[0].cells();
        assert_eq!(cells.len(), 5);
        assert_eq!(cells[1].as_ref(), "a,b");
        assert_eq!(cells[2].as_ref(), "a\"b");
        assert_eq!(cells[3].as_ref(), "a\nb");
        assert_eq!(cells[4].as_ref(), "");
    }

    #[test]
    fn a_formula_is_neutralised_by_default() {
        let mut out = String::new();
        write_row(
            &mut out,
            &["=cmd|' /C calc'!A0", "@SUM(A1)", "+1", "\tline"],
            Formula::Neutralise,
        )
        .expect("a row");
        assert_eq!(out, "'=cmd|' /C calc'!A0,'@SUM(A1),'+1,'\tline\n");
    }

    #[test]
    fn a_negative_number_stays_a_number_and_a_negative_expression_does_not() {
        let mut out = String::new();
        write_row(&mut out, &["-3.50", "-2+3", "-", "-1e5"], Formula::Neutralise).expect("a row");
        assert_eq!(out, "-3.50,'-2+3,'-,-1e5\n");
    }

    #[test]
    fn a_refused_row_names_the_column_and_writes_nothing() {
        let mut out = String::from("header\n");
        let error = write_row(&mut out, &["ok", "=cmd"], Formula::Refuse).expect_err("a refusal");
        assert_eq!(error, CsvError::Formula { column: 1 });
        assert_eq!(out, "header\n", "the buffer is untouched");
    }

    #[test]
    fn a_refused_row_that_is_clean_is_written() {
        let mut out = String::new();
        write_row(&mut out, &["ok", "-3.50"], Formula::Refuse).expect("a row");
        assert_eq!(out, "ok,-3.50\n");
    }

    #[test]
    fn an_empty_input_is_no_rows() {
        assert!(parse("", &neutral()).expect("a parse").is_empty());
    }

    #[test]
    fn a_trailing_terminator_is_not_a_final_empty_row() {
        for text in ["a,b\n", "a,b\r\n", "a,b\r"] {
            let rows = parse(text, &neutral()).expect("a parse");
            assert_eq!(rows.len(), 1, "{text:?}");
            assert_eq!(rows[0].len(), 2);
        }
    }

    #[test]
    fn an_empty_field_is_a_field() {
        let rows = parse("a,,b\n", &neutral()).expect("a parse");
        assert_eq!(rows[0].cells().len(), 3);
        assert_eq!(rows[0].get(1), Some(""));
    }

    #[test]
    fn a_leading_comma_keeps_the_empty_first_field() {
        let rows = parse(",a\n", &neutral()).expect("a parse");
        assert_eq!(rows[0].cells().len(), 2);
        assert_eq!(rows[0].get(0), Some(""));
        assert_eq!(rows[0].get(1), Some("a"));
    }

    #[test]
    fn a_blank_line_is_one_empty_cell() {
        let rows = parse("a\n\nb\n", &neutral()).expect("a parse");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].len(), 1);
        assert_eq!(rows[1].get(0), Some(""));
    }

    #[test]
    fn a_quoted_field_may_hold_a_delimiter_and_a_newline() {
        let rows = parse("\"a,b\",\"c\nd\"\n", &neutral()).expect("a parse");
        assert_eq!(rows[0].get(0), Some("a,b"));
        assert_eq!(rows[0].get(1), Some("c\nd"));
    }

    #[test]
    fn an_escaped_quote_is_one_quote() {
        let rows = parse("\"a\"\"b\"\n", &neutral()).expect("a parse");
        assert_eq!(rows[0].get(0), Some("a\"b"));
        // The escape is the one case that cannot borrow.
        assert!(matches!(rows[0].cells()[0], Cow::Owned(_)));
    }

    #[test]
    fn a_plain_field_is_borrowed() {
        let rows = parse("a,b\n", &neutral()).expect("a parse");
        assert!(matches!(rows[0].cells()[0], Cow::Borrowed(_)));
        assert!(matches!(rows[0].cells()[1], Cow::Borrowed(_)));
    }

    #[test]
    fn an_unterminated_quote_is_refused() {
        let error = parse("\"a\nb", &neutral()).expect_err("a refusal");
        assert_eq!(error, CsvError::UnterminatedQuote { at: 0 });
    }

    #[test]
    fn a_quote_in_the_middle_of_a_field_is_refused() {
        let error = parse("a\"b\n", &neutral()).expect_err("a refusal");
        assert_eq!(error, CsvError::StrayQuote { at: 1 });
    }

    #[test]
    fn text_after_a_closing_quote_is_refused() {
        let error = parse("\"a\"x\n", &neutral()).expect_err("a refusal");
        assert_eq!(error, CsvError::StrayQuote { at: 3 });
    }

    #[test]
    fn too_many_rows_is_refused() {
        let policy = Policy {
            max_rows: 2,
            ..Policy::default()
        };
        let error = parse("a\nb\nc\n", &policy).expect_err("a refusal");
        assert_eq!(error, CsvError::TooManyRows { limit: 2 });
        assert!(parse("a\nb\n", &policy).is_ok());
    }

    #[test]
    fn too_large_is_refused_before_anything_is_read() {
        let policy = Policy {
            max_bytes: 4,
            ..Policy::default()
        };
        let error = parse("a,b,c\n", &policy).expect_err("a refusal");
        assert_eq!(error, CsvError::TooLarge { limit: 4 });
    }

    #[test]
    fn a_utf8_value_round_trips() {
        let mut out = String::new();
        write_row(
            &mut out,
            &["ação", "declaração, de alterações"],
            Formula::Neutralise,
        )
        .expect("a row");
        let rows = parse(&out, &neutral()).expect("a parse");
        assert_eq!(rows[0].get(0), Some("ação"));
        assert_eq!(rows[0].get(1), Some("declaração, de alterações"));
    }

    #[test]
    fn an_error_explains_itself() {
        assert_eq!(
            CsvError::TooManyRows { limit: 10 }.to_string(),
            "the file has more than 10 rows"
        );
        assert_eq!(
            CsvError::Formula { column: 2 }.to_string(),
            "column 2 would be read as a formula"
        );
    }
}
