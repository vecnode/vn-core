//! Code, drawn: a highlighted read-only view with line numbers, and the editor a snippet
//! opens in.
//!
//! The conversation a model writes is full of commands and small programs, and the
//! transcript can only show them a few lines wide. This module is the surface that takes
//! one of those blocks and gives it the whole panel: the same monospaced face the transcript
//! uses, the palette's colours for a keyword, a string and a comment, and a gutter that
//! makes a line number something a person can point at.
//!
//! The highlighter is a tokenizer, not a parser. It knows the shape of a comment, a string,
//! a number and an identifier, and one keyword list per language. It deliberately does not
//! follow a grammar: a snippet arrives from a model, may be half a program, and a highlighter
//! that refused to colour an unfinished line would be useless on exactly the input it is for.
//! Nothing here is compiled, executed or trusted; the text is drawn and edited, and that is
//! all a code block in a chat can honestly promise.

use std::ops::Range;

use egui::{Color32, FontFamily, FontId, Label, Margin, Response, Sense, Stroke, TextFormat, Ui, Vec2};

use crate::theme;

/// The languages the highlighter has a keyword list for.
///
/// The list is short on purpose: it is the set a local model actually writes. An unknown
/// fence tag (`yaml`, `sql`, a made-up one) is [`Language::Plain`], which is still drawn in
/// the code face with a gutter; it just has no colours to give it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    /// Rust.
    Rust,
    /// Python.
    Python,
    /// JavaScript, TypeScript and the JSON-ish things a model labels `js`.
    JavaScript,
    /// `sh`, `bash`, `zsh`, `console` and `shell`.
    Shell,
    /// JSON.
    Json,
    /// TOML.
    Toml,
    /// Markdown, which is drawn with no colours because the snippet is the source.
    Markdown,
    /// Anything else.
    #[default]
    Plain,
}

impl Language {
    /// The language a fence's info string names.
    ///
    /// The comparison is case-insensitive and covers the spellings a model uses for the
    /// same language: `rs` and `rust`, `py` and `python`, `sh` and `bash`.
    #[must_use]
    pub fn from_tag(tag: &str) -> Self {
        match tag.trim().to_ascii_lowercase().as_str() {
            "rust" | "rs" => Self::Rust,
            "python" | "py" | "python3" => Self::Python,
            "javascript" | "js" | "jsx" | "typescript" | "ts" | "tsx" | "node" => Self::JavaScript,
            "shell" | "sh" | "bash" | "zsh" | "console" | "terminal" | "powershell" | "ps1" => Self::Shell,
            "json" | "jsonc" => Self::Json,
            "toml" => Self::Toml,
            "markdown" | "md" => Self::Markdown,
            _ => Self::Plain,
        }
    }

    /// The name shown in the editor's header.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Python => "Python",
            Self::JavaScript => "JavaScript",
            Self::Shell => "Shell",
            Self::Json => "JSON",
            Self::Toml => "TOML",
            Self::Markdown => "Markdown",
            Self::Plain => "código",
        }
    }

    /// The marker that starts a comment which runs to the end of the line.
    fn line_comment(self) -> &'static str {
        match self {
            Self::Rust | Self::JavaScript => "//",
            Self::Python | Self::Shell | Self::Toml => "#",
            Self::Json | Self::Markdown | Self::Plain => "",
        }
    }

    /// Whether `/* … */` is a comment in this language.
    fn has_block_comments(self) -> bool {
        matches!(self, Self::Rust | Self::JavaScript)
    }

    /// Whether `word` is a keyword in this language.
    fn is_keyword(self, word: &str) -> bool {
        match self {
            Self::Rust => matches!(
                word,
                "as" | "async"
                    | "await"
                    | "break"
                    | "const"
                    | "continue"
                    | "crate"
                    | "dyn"
                    | "else"
                    | "enum"
                    | "false"
                    | "fn"
                    | "for"
                    | "if"
                    | "impl"
                    | "in"
                    | "let"
                    | "loop"
                    | "match"
                    | "mod"
                    | "move"
                    | "mut"
                    | "pub"
                    | "ref"
                    | "return"
                    | "self"
                    | "Self"
                    | "static"
                    | "struct"
                    | "super"
                    | "trait"
                    | "true"
                    | "type"
                    | "use"
                    | "where"
                    | "while"
            ),
            Self::Python => matches!(
                word,
                "and"
                    | "as"
                    | "async"
                    | "await"
                    | "break"
                    | "class"
                    | "continue"
                    | "def"
                    | "del"
                    | "elif"
                    | "else"
                    | "except"
                    | "False"
                    | "finally"
                    | "for"
                    | "from"
                    | "global"
                    | "if"
                    | "import"
                    | "in"
                    | "is"
                    | "lambda"
                    | "None"
                    | "nonlocal"
                    | "not"
                    | "or"
                    | "pass"
                    | "raise"
                    | "return"
                    | "True"
                    | "try"
                    | "while"
                    | "with"
                    | "yield"
            ),
            Self::JavaScript => matches!(
                word,
                "async"
                    | "await"
                    | "break"
                    | "case"
                    | "catch"
                    | "class"
                    | "const"
                    | "continue"
                    | "default"
                    | "delete"
                    | "do"
                    | "else"
                    | "export"
                    | "extends"
                    | "false"
                    | "finally"
                    | "for"
                    | "from"
                    | "function"
                    | "if"
                    | "import"
                    | "in"
                    | "instanceof"
                    | "let"
                    | "new"
                    | "null"
                    | "of"
                    | "return"
                    | "switch"
                    | "this"
                    | "throw"
                    | "true"
                    | "try"
                    | "typeof"
                    | "undefined"
                    | "var"
                    | "while"
                    | "yield"
            ),
            Self::Shell => matches!(
                word,
                "case"
                    | "cd"
                    | "do"
                    | "done"
                    | "echo"
                    | "elif"
                    | "else"
                    | "esac"
                    | "export"
                    | "fi"
                    | "for"
                    | "function"
                    | "if"
                    | "in"
                    | "local"
                    | "read"
                    | "return"
                    | "set"
                    | "then"
                    | "while"
            ),
            Self::Json | Self::Toml => matches!(word, "true" | "false" | "null"),
            Self::Markdown | Self::Plain => false,
        }
    }
}

/// What a run of source is, for the colour the highlighter gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Letters, punctuation and whitespace: the body of the code.
    Plain,
    /// A word from the language's keyword list.
    Keyword,
    /// A quoted string or a character literal.
    Str,
    /// A comment, from its marker to the end of its line or its closing `*/`.
    Comment,
    /// A number, including a hex literal and a decimal point.
    Number,
}

/// One run of source and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    range: Range<usize>,
    kind: Kind,
}

/// The line height every view and editor uses, so a gutter cannot drift from its code.
const LINE_HEIGHT: f32 = (theme::MONO + 0.5) * 1.6;

/// The size the code is set at.
const CODE_SIZE: f32 = theme::MONO + 0.5;

/// Highlight `text` for a [`LayoutJob`](egui::text::LayoutJob) in the palette in force.
///
/// The job is not wrapped: a code block scrolls sideways rather than folding a long line,
/// which is what every editor a person already uses does.
#[must_use]
pub fn highlight(text: &str, language: Language, palette: &theme::Palette) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    for token in tokens(text, language) {
        let colour = match token.kind {
            Kind::Plain => palette.text_2,
            Kind::Keyword => palette.accent,
            Kind::Str => palette.ok,
            Kind::Comment => palette.text_4,
            Kind::Number => palette.warn,
        };
        job.append(&text[token.range], 0.0, format(colour));
    }
    job
}

/// The text format one run of code is drawn in.
fn format(colour: Color32) -> TextFormat {
    TextFormat {
        font_id: FontId::new(CODE_SIZE, FontFamily::Monospace),
        color: colour,
        line_height: Some(LINE_HEIGHT),
        ..TextFormat::default()
    }
}

/// Read `text` as tokens.
///
/// The tokens cover the whole input, in order and without a gap, so a caller can rebuild
/// the text by concatenating their slices. Adjacent runs of the same kind are merged, which
/// keeps a plain sentence from becoming one section per character.
fn tokens(text: &str, language: Language) -> Vec<Token> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let Some(character) = text[at..].chars().next() else {
            break;
        };
        let rest = &text[at..];

        if let Some(marker) = line_marker(language)
            && rest.starts_with(marker)
        {
            let end = rest.find('\n').map_or(text.len(), |offset| at + offset);
            push(&mut out, at..end, Kind::Comment);
            at = end;
            continue;
        }
        if language.has_block_comments() && rest.starts_with("/*") {
            let end = rest.find("*/").map_or(text.len(), |offset| at + offset + 2);
            push(&mut out, at..end, Kind::Comment);
            at = end;
            continue;
        }
        if is_quote(text, at, character, language) {
            let end = string_end(text, at, character);
            push(&mut out, at..end, Kind::Str);
            at = end;
            continue;
        }
        if character.is_ascii_digit() {
            let mut end = at + character.len_utf8();
            while end < text.len() {
                let Some(next) = text[end..].chars().next() else {
                    break;
                };
                if next.is_ascii_alphanumeric() || matches!(next, '.' | '_') {
                    end += next.len_utf8();
                } else {
                    break;
                }
            }
            push(&mut out, at..end, Kind::Number);
            at = end;
            continue;
        }
        if character.is_alphabetic() || character == '_' {
            let mut end = at + character.len_utf8();
            while end < text.len() {
                let Some(next) = text[end..].chars().next() else {
                    break;
                };
                if next.is_alphanumeric() || next == '_' {
                    end += next.len_utf8();
                } else {
                    break;
                }
            }
            let kind = if language.is_keyword(&text[at..end]) {
                Kind::Keyword
            } else {
                Kind::Plain
            };
            push(&mut out, at..end, kind);
            at = end;
            continue;
        }
        let end = at + character.len_utf8();
        push(&mut out, at..end, Kind::Plain);
        at = end;
    }
    out
}

/// The comment marker, when a language has a line comment.
fn line_marker(language: Language) -> Option<&'static str> {
    match language.line_comment() {
        "" => None,
        marker => Some(marker),
    }
}

/// Whether the character at `at` opens a string literal in `language`.
///
/// A double quote and a JavaScript backtick always do. A single quote is ambiguous: Rust
/// writes a lifetime as `'a` and a character as `'a'`, and painting the rest of the line as
/// a string because of a lifetime would be worse than painting no character literal at all.
/// So a single quote only opens a string when a matching one closes it within a few
/// characters on the same line.
fn is_quote(text: &str, at: usize, character: char, language: Language) -> bool {
    match character {
        '"' => true,
        '`' => language == Language::JavaScript,
        '\'' => {
            let rest = text[at + character.len_utf8()..]
                .split('\n')
                .next()
                .unwrap_or_default();
            rest.char_indices()
                .take(8)
                .any(|(_, candidate)| candidate == '\'')
        }
        _ => false,
    }
}

/// The end of the string that starts at `start`, exclusive.
///
/// A quote that has not closed by the end of its line ends the line: an unterminated string
/// in a half-written snippet must not paint the rest of the block as string.
fn string_end(text: &str, start: usize, quote: char) -> usize {
    let mut at = start + quote.len_utf8();
    let mut escaped = false;
    while at < text.len() {
        let Some(character) = text[at..].chars().next() else {
            break;
        };
        if escaped {
            escaped = false;
            at += character.len_utf8();
            continue;
        }
        if character == '\\' {
            escaped = true;
            at += character.len_utf8();
            continue;
        }
        if character == quote {
            return at + character.len_utf8();
        }
        if character == '\n' && quote != '`' {
            return at;
        }
        at += character.len_utf8();
    }
    text.len()
}

/// Append a run, merging it with the previous one when both are the same kind.
fn push(out: &mut Vec<Token>, range: Range<usize>, kind: Kind) {
    if range.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.kind == kind
        && last.range.end == range.start
    {
        last.range.end = range.end;
        return;
    }
    out.push(Token { range, kind });
}

/// How many lines `text` is drawn as: one more than its newlines, which also counts the
/// empty line a trailing newline opens in an editor.
#[must_use]
pub fn line_count(text: &str) -> usize {
    text.matches('\n').count().saturating_add(1)
}

/// Draw `text` as read-only code: a gutter of line numbers and the highlighted source.
///
/// The view takes the height it is given, scrolls in both directions and never wraps, so a
/// long line is reachable instead of folded. It is the whole surface, frame included: a
/// caller places it, it does not decorate itself.
pub fn view(ui: &mut Ui, text: &str, language: Language) -> Response {
    let palette = theme::palette(ui.ctx());
    let height = (ui.available_height() - 2.0).max(120.0);
    egui::Frame::new()
        .fill(palette.surface_2)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(theme::radius())
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut response = ui.allocate_response(Vec2::ZERO, Sense::hover());
            egui::ScrollArea::both()
                .id_salt("vn-code-view")
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let job = highlight(text, language, &palette);
                    let galley = ui.painter().layout_job(job);
                    let lines = line_count(text);
                    let numbers = numbers_galley(ui, lines, &palette);
                    let digits = lines.to_string().len() as f32;
                    let gutter = digits * (CODE_SIZE * 0.66) + 20.0;
                    let gutter_height = galley.size().y.max(numbers.size().y) + 16.0;
                    ui.horizontal_top(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(gutter, gutter_height), Sense::hover());
                        ui.painter().galley(
                            egui::pos2(rect.left() + 8.0, rect.top() + 8.0),
                            numbers,
                            palette.text_4,
                        );
                        ui.add_space(6.0);
                        response = ui.add(Label::new(galley).selectable(true));
                    });
                });
            response
        })
        .inner
}

/// The line numbers as one galley, in the same face and line height as the code.
fn numbers_galley(ui: &mut Ui, lines: usize, palette: &theme::Palette) -> std::sync::Arc<egui::Galley> {
    let mut text = String::with_capacity(lines * 4);
    for line in 1..=lines {
        if line > 1 {
            text.push('\n');
        }
        text.push_str(&line.to_string());
    }
    let job = egui::text::LayoutJob::single_section(text, format(palette.text_4));
    ui.painter().layout_job(job)
}

/// Edit `text` in place, highlighted as it is typed.
///
/// The editor has no gutter: a [`TextEdit`](egui::TextEdit) owns its own scroll and cursor,
/// and a gutter painted beside it would drift the moment the two disagreed. The line count
/// lives in the header the page draws instead. `code_editor` styling keeps Tab inside the
/// field, which is what a person editing a snippet expects.
pub fn editor(ui: &mut Ui, text: &mut String, language: Language) -> Response {
    let palette = theme::palette(ui.ctx());
    let rows = ((ui.available_height() - 16.0) / LINE_HEIGHT)
        .floor()
        .clamp(5.0, 80.0) as usize;
    egui::Frame::new()
        .fill(palette.surface_2)
        .stroke(Stroke::new(1.0, palette.border_2))
        .corner_radius(theme::radius())
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut layouter = |ui: &Ui, buffer: &dyn egui::TextBuffer, wrap_width: f32| {
                let mut job = highlight(buffer.as_str(), language, &palette);
                job.wrap.max_width = wrap_width;
                ui.painter().layout_job(job)
            };
            ui.add(
                egui::TextEdit::multiline(text)
                    .id_salt("vn-code-editor")
                    .code_editor()
                    .font(FontId::new(CODE_SIZE, FontFamily::Monospace))
                    .frame(egui::Frame::NONE)
                    .margin(Margin::symmetric(12, 10))
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
                    .layouter(&mut layouter),
            )
        })
        .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str, language: Language) -> Vec<(String, Kind)> {
        tokens(text, language)
            .into_iter()
            .map(|token| (text[token.range].to_owned(), token.kind))
            .collect()
    }

    #[test]
    fn a_rust_keyword_a_string_and_a_comment_are_three_colours() {
        let found = kinds("let name = \"vn\"; // the suite", Language::Rust);
        assert!(found.contains(&("let".to_owned(), Kind::Keyword)));
        assert!(found.contains(&("\"vn\"".to_owned(), Kind::Str)));
        assert!(found.contains(&("// the suite".to_owned(), Kind::Comment)));
    }

    #[test]
    fn a_comment_marker_inside_a_string_is_part_of_the_string() {
        // The classic highlighter bug: the `#` in a URL painting the rest of the line as
        // a comment. A string is scanned before a comment marker is looked for.
        let found = kinds("url = \"http://x/#fragment\"", Language::Python);
        assert!(found.contains(&("\"http://x/#fragment\"".to_owned(), Kind::Str)));
        assert!(!found.iter().any(|(_, kind)| *kind == Kind::Comment));
    }

    #[test]
    fn an_unclosed_string_stops_at_its_line_and_leaves_the_next_one_alone() {
        let found = kinds("\"open\nlet x = 1;", Language::Rust);
        assert!(found.contains(&("\"open".to_owned(), Kind::Str)));
        assert!(found.contains(&("let".to_owned(), Kind::Keyword)));
        assert!(
            found
                .iter()
                .all(|(text, kind)| !(*kind == Kind::Str && text.contains("let")))
        );
    }

    #[test]
    fn a_block_comment_is_one_run() {
        let found = kinds("/* a\nb */ fn", Language::Rust);
        assert!(found.contains(&("/* a\nb */".to_owned(), Kind::Comment)));
        assert!(found.contains(&("fn".to_owned(), Kind::Keyword)));
    }

    #[test]
    fn a_number_keeps_its_decimal_and_a_hex_literal_keeps_its_digits() {
        let found = kinds("0x1f + 2.5", Language::Rust);
        assert!(found.contains(&("0x1f".to_owned(), Kind::Number)));
        assert!(found.contains(&("2.5".to_owned(), Kind::Number)));
    }

    #[test]
    fn the_tokens_cover_the_text_without_a_gap() {
        // The highlighter rebuilds the source by concatenating its slices; a dropped
        // character would silently change the code a person is reading.
        let text = "fn main() {\n    println!(\"hi\"); // ok\n}\n";
        let rebuilt: String = tokens(text, Language::Rust)
            .into_iter()
            .map(|token| &text[token.range])
            .collect();
        assert_eq!(rebuilt, text);
    }

    #[test]
    fn an_unknown_fence_tag_is_plain_but_still_drawn_as_code() {
        assert_eq!(Language::from_tag("yaml"), Language::Plain);
        assert_eq!(Language::from_tag("RS"), Language::Rust);
        assert_eq!(Language::from_tag("bash"), Language::Shell);
        assert_eq!(Language::from_tag("py"), Language::Python);
    }

    #[test]
    fn a_blank_snippet_is_one_line_and_never_zero() {
        assert_eq!(line_count(""), 1);
        assert_eq!(line_count("one"), 1);
        // The empty line the editor shows after a trailing newline.
        assert_eq!(line_count("one\n"), 2);
        assert_eq!(line_count("one\ntwo"), 2);
    }
}
