//! Turning `library/` filenames and its sidecar into what the page shows.

use serde::Deserialize;

/// One override from `library/.portal/portal.json`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct PortalEntry {
    /// The title, when it was overridden.
    #[serde(default)]
    pub title: Option<String>,
    /// The author, when it was overridden.
    #[serde(default)]
    pub author: Option<String>,
    /// The year, when it was overridden.
    #[serde(default)]
    pub year: Option<String>,
    /// The tags.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// The sidecar: a map from the path relative to `library/` to its overrides.
pub type Portal = std::collections::BTreeMap<String, PortalEntry>;

/// Split a camel-cased filename stem into words.
#[must_use]
pub fn split_camel(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut previous: Option<char> = None;
    for character in text.chars() {
        if let Some(before) = previous {
            let boundary = character.is_uppercase() && (before.is_lowercase() || before.is_ascii_digit());
            if boundary {
                out.push(' ');
            }
        }
        if matches!(character, '_' | '-') {
            out.push(' ');
        } else {
            out.push(character);
        }
        previous = Some(character);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Read the year, author and title out of a filename stem.
///
/// The portal's convention is `YYYY-Author-TitleInCamelCase`; anything else keeps the
/// whole stem as its title.
#[must_use]
pub fn derive_title(stem: &str) -> (String, String, String) {
    let bytes = stem.as_bytes();
    let looks_dated = bytes.len() > 5 && bytes[..4].iter().all(u8::is_ascii_digit) && bytes[4] == b'-';
    if !looks_dated {
        return (String::new(), String::new(), split_camel(stem));
    }
    let rest = &stem[5..];
    match rest.split_once('-') {
        Some((author, title)) if !author.is_empty() && !title.is_empty() => {
            (stem[..4].to_owned(), author.to_owned(), split_camel(title))
        }
        _ => (stem[..4].to_owned(), String::new(), split_camel(rest)),
    }
}

/// Normalise tags the way the portal does: lowercase, no `#`, only letters, digits, `_`
/// and `-`, with duplicates removed.
#[must_use]
pub fn norm_tags<I, S>(raw: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut out = Vec::new();
    for value in raw {
        for part in value.as_ref().split([' ', ',']) {
            let tag: String = part
                .trim()
                .trim_start_matches('#')
                .to_lowercase()
                .chars()
                .filter(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
                .collect();
            if !tag.is_empty() && !out.iter().any(|seen: &String| seen == &tag) {
                out.push(tag);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dated_name_is_split() {
        let (year, author, title) = derive_title("2026-Smith-TheArtOfMemory");
        assert_eq!(year, "2026");
        assert_eq!(author, "Smith");
        assert_eq!(title, "The Art Of Memory");
    }

    #[test]
    fn an_undated_name_keeps_its_whole_title() {
        let (year, author, title) = derive_title("notes_on_a_thesis");
        assert_eq!(year, "");
        assert_eq!(author, "");
        assert_eq!(title, "notes on a thesis");
    }

    #[test]
    fn tags_are_normalised_and_deduplicated() {
        let tags = norm_tags(["#Read", "read", "To-Review", "!!"]);
        assert_eq!(tags, vec!["read", "to-review"]);
    }
}
