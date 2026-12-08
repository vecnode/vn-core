//! What a Markdown document is made of: its front matter and its headings.
//!
//! The conversion needs to know the document before it lays it out — a cover needs a title
//! and an author, a contents page needs the headings and their order, a numbered section
//! needs its number. This module answers those questions from the text alone.

use crate::Flow;
use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};

use crate::model::options;

/// The fields a leading `---` block may carry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Meta {
    /// The document's title.
    pub title: Option<String>,
    /// The subtitle a cover shows under the title.
    pub subtitle: Option<String>,
    /// The author.
    pub author: Option<String>,
    /// The date, as the document wrote it.
    pub date: Option<String>,
}

impl Meta {
    /// Whether the block named nothing at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.title.is_none() && self.subtitle.is_none() && self.author.is_none() && self.date.is_none()
    }
}

/// One heading, in the order the document writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// Its level, 1 to 6.
    pub level: u8,
    /// Its text, without the inline markup that decorated it.
    pub text: String,
    /// Its number (`2`, `2.1`), empty when the template does not number headings.
    pub number: String,
}

/// Every heading of a document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outline {
    /// The headings, in document order.
    pub headings: Vec<Heading>,
}

/// Split a leading YAML front matter block from the Markdown body.
///
/// The block is deliberately read as plain `key: value` lines rather than as YAML: the
/// converter needs four fields, and an unparseable block must leave the document intact
/// rather than fail the conversion.
#[must_use]
pub fn split_frontmatter(text: &str) -> (Meta, &str) {
    let empty = Meta::default();
    let Some(rest) = text.strip_prefix("---") else {
        return (empty, text);
    };
    let Some(rest) = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')) else {
        return (empty, text);
    };
    let Some(end) = rest.find("\n---") else {
        return (empty, text);
    };
    let front = &rest[..end];
    let body = &rest[end + 4..];
    let body = body
        .strip_prefix("\r\n")
        .or_else(|| body.strip_prefix('\n'))
        .unwrap_or(body);
    let mut meta = Meta::default();
    for line in front.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim().trim_matches('"').trim_matches('\'');
        if value.is_empty() {
            continue;
        }
        match key.trim().to_ascii_lowercase().as_str() {
            "title" => meta.title = Some(value.to_owned()),
            "subtitle" | "subject" => meta.subtitle = Some(value.to_owned()),
            "author" | "authors" => meta.author = Some(value.to_owned()),
            "date" => meta.date = Some(value.to_owned()),
            _ => {}
        }
    }
    (meta, body)
}

/// The headings of a document, numbered when the flow asks for it.
#[must_use]
pub fn outline(markdown: &str, flow: &Flow) -> Outline {
    let mut headings = Vec::new();
    let mut current: Option<(u8, String)> = None;
    for event in Parser::new_ext(markdown, options()) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                current = Some((level_number(level), String::new()));
            }
            Event::End(TagEnd::Heading(_)) => {
                let Some((level, text)) = current.take() else {
                    continue;
                };
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if text.is_empty() {
                    continue;
                }
                headings.push(Heading {
                    level,
                    text,
                    number: String::new(),
                });
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some((_, heading)) = current.as_mut() {
                    heading.push_str(&text);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((_, heading)) = current.as_mut() {
                    heading.push(' ');
                }
            }
            _ => {}
        }
    }
    number(&mut headings, flow);
    Outline { headings }
}

/// Give every heading its number.
///
/// A sequence of documents is numbered as one book: the counter runs across the whole
/// outline, so the second file's first chapter continues the first file's last one rather
/// than starting again at one.
pub(crate) fn number(headings: &mut [Heading], flow: &Flow) {
    let mut chapter = 0_u32;
    let mut section = 0_u32;
    for heading in headings {
        heading.number = if flow.numbered_sections {
            match heading.level {
                1 => {
                    chapter += 1;
                    section = 0;
                    chapter.to_string()
                }
                2 => {
                    section += 1;
                    if chapter == 0 {
                        section.to_string()
                    } else {
                        format!("{chapter}.{section}")
                    }
                }
                _ => String::new(),
            }
        } else {
            String::new()
        };
    }
}

/// The level of a heading, as a number.
fn level_number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain_flow() -> Flow {
        Flow {
            cover: false,
            contents: false,
            contents_depth: 2,
            section_break: false,
            numbered_sections: false,
            justified: false,
            body_starts_at_one: true,
        }
    }

    fn numbering() -> Flow {
        Flow {
            numbered_sections: true,
            ..plain_flow()
        }
    }

    #[test]
    fn a_front_matter_title_is_split_from_the_body() {
        let (meta, body) =
            split_frontmatter("---\ntitle: A Note\nauthor: \"L. Arandas\"\ndate: 2026-12-06\n---\n\nHello");
        assert_eq!(meta.title.as_deref(), Some("A Note"));
        assert_eq!(meta.author.as_deref(), Some("L. Arandas"));
        assert_eq!(meta.date.as_deref(), Some("2026-12-06"));
        assert_eq!(body.trim(), "Hello");
    }

    #[test]
    fn a_document_without_front_matter_is_unchanged() {
        let (meta, body) = split_frontmatter("# Hello\n");
        assert!(meta.is_empty());
        assert_eq!(body, "# Hello\n");
    }

    #[test]
    fn a_broken_front_matter_leaves_the_document_alone() {
        let text = "---\ntitle: x\n";
        let (meta, body) = split_frontmatter(text);
        assert!(meta.is_empty());
        assert_eq!(body, text);
    }

    #[test]
    fn headings_keep_their_levels_and_lose_their_markup() {
        let outline = outline("# One\n\n## Two *words*\n\n### Three", &numbering());
        let found: Vec<(u8, &str)> = outline
            .headings
            .iter()
            .map(|heading| (heading.level, heading.text.as_str()))
            .collect();
        assert_eq!(found, vec![(1, "One"), (2, "Two words"), (3, "Three")]);
    }

    #[test]
    fn numbered_sections_count_chapters_and_reset_their_sections() {
        let outline = outline("# One\n## A\n## B\n# Two\n## C", &numbering());
        let numbers: Vec<&str> = outline
            .headings
            .iter()
            .map(|heading| heading.number.as_str())
            .collect();
        assert_eq!(numbers, vec!["1", "1.1", "1.2", "2", "2.1"]);
    }

    #[test]
    fn a_template_that_does_not_number_leaves_the_numbers_empty() {
        let flow = Flow {
            numbered_sections: false,
            ..numbering()
        };
        let outline = outline("# One\n## A", &flow);
        assert!(outline.headings.iter().all(|heading| heading.number.is_empty()));
    }
}
