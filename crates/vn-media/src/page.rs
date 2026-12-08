//! The media address an HTML page names.
//!
//! A player page is not a format: it is a document with a `<video>`, a `<source>`, an
//! `<audio>`, an Open Graph tag or a playlist `<link>`, and the address is one quoted
//! attribute among them. This module reads start tags and their quoted attributes, skipping
//! comments and the raw text of `script` and `style`, which is enough for that and is not an
//! HTML tree. A page that builds its address in JavaScript is not read: the scan reports
//! that the address exists only inside a script rather than guessing one out of the code.
//!
//! The order is the page's own claim of what it is, not the order the tags appear: Open
//! Graph and Twitter metadata, then the player element, then a plain link to a file.

use url::Url;

use crate::error::PageError;

/// Why a candidate was believed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    /// `og:video`, `og:video:url` or `og:video:secure_url`.
    OpenGraph,
    /// `itemprop="contentUrl"`.
    SchemaOrg,
    /// `twitter:player:stream`.
    Twitter,
    /// The `src` of a `<video>`.
    Video,
    /// The `src` of a `<source>` inside a `<video>`.
    VideoSource,
    /// The `src` of an `<audio>`.
    Audio,
    /// The `src` of a `<source>` outside a video.
    Source,
    /// An `<a href>` to a file ending in `.mp4`.
    Anchor,
    /// A `<link rel="alternate" type="application/x-mpegURL">`.
    Playlist,
}

impl Evidence {
    /// A short label for a card that shows where the address came from.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::OpenGraph => "Open Graph",
            Self::SchemaOrg => "schema.org",
            Self::Twitter => "Twitter",
            Self::Video => "<video>",
            Self::VideoSource => "<source>",
            Self::Audio => "<audio>",
            Self::Source => "<source>",
            Self::Anchor => "link",
            Self::Playlist => "playlist",
        }
    }
}

/// One address a page names, and the tag that named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The resolved absolute address.
    pub url: Url,
    /// Why it was believed.
    pub evidence: Evidence,
}

/// Every media address a page names, best first.
///
/// A relative address is resolved against `base`, which must be the page's final address
/// after redirects; an address that is not `http` or `https` is skipped rather than
/// returned, and a page whose only addresses are inline blobs yields [`PageError::InlineOnly`].
///
/// # Errors
///
/// The page names no usable address. The error says which of the three reasons it is.
pub fn candidates(body: &[u8], base: &Url) -> Result<Vec<Found>, PageError> {
    let text = String::from_utf8_lossy(body);
    let mut buckets: [Vec<String>; 11] = std::array::from_fn(|_| Vec::new());
    let mut in_video = false;
    for_each_tag(&text, |name, closing, attributes| {
        if name.eq_ignore_ascii_case("video") {
            if closing {
                in_video = false;
            } else {
                in_video = true;
                if let Some(src) = attribute(attributes, "src") {
                    buckets[5].push(src.to_owned());
                }
            }
        } else if name.eq_ignore_ascii_case("source") && !closing {
            if let Some(src) = attribute(attributes, "src") {
                let bucket = if in_video { 6 } else { 8 };
                buckets[bucket].push(src.to_owned());
            }
        } else if name.eq_ignore_ascii_case("audio") && !closing {
            if let Some(src) = attribute(attributes, "src") {
                buckets[7].push(src.to_owned());
            }
        } else if name.eq_ignore_ascii_case("meta") && !closing {
            let Some(content) = attribute(attributes, "content") else {
                return;
            };
            let bucket = attribute(attributes, "property").and_then(|property| {
                match property.to_ascii_lowercase().as_str() {
                    "og:video" => Some(0),
                    "og:video:url" => Some(1),
                    "og:video:secure_url" => Some(2),
                    _ => None,
                }
            });
            let bucket = bucket
                .or_else(|| {
                    attribute(attributes, "itemprop")
                        .filter(|value| value.eq_ignore_ascii_case("contentUrl"))
                        .map(|_| 3)
                })
                .or_else(|| {
                    attribute(attributes, "name")
                        .filter(|value| value.eq_ignore_ascii_case("twitter:player:stream"))
                        .map(|_| 4)
                });
            if let Some(bucket) = bucket {
                buckets[bucket].push(content.to_owned());
            }
        } else if name.eq_ignore_ascii_case("a") && !closing {
            if let Some(href) = attribute(attributes, "href")
                && href.trim_end().to_ascii_lowercase().ends_with(".mp4")
            {
                buckets[9].push(href.to_owned());
            }
        } else if name.eq_ignore_ascii_case("link") && !closing {
            let alternate = attribute(attributes, "rel").is_some_and(|rel| {
                rel.split_ascii_whitespace()
                    .any(|part| part.eq_ignore_ascii_case("alternate"))
            });
            let playlist = attribute(attributes, "type")
                .is_some_and(|kind| kind.eq_ignore_ascii_case("application/x-mpegURL"));
            if alternate
                && playlist
                && let Some(href) = attribute(attributes, "href")
            {
                buckets[10].push(href.to_owned());
            }
        }
    });

    let evidence = [
        Evidence::OpenGraph,
        Evidence::OpenGraph,
        Evidence::OpenGraph,
        Evidence::SchemaOrg,
        Evidence::Twitter,
        Evidence::Video,
        Evidence::VideoSource,
        Evidence::Audio,
        Evidence::Source,
        Evidence::Anchor,
        Evidence::Playlist,
    ];
    let mut found = Vec::new();
    let mut saw_inline = false;
    let mut saw_foreign_scheme = false;
    for (bucket, evidence) in buckets.into_iter().zip(evidence) {
        for value in bucket {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            if value.starts_with("blob:") || value.starts_with("data:") {
                saw_inline = true;
                continue;
            }
            if value.starts_with("javascript:") {
                continue;
            }
            match base.join(value) {
                Ok(url) if matches!(url.scheme(), "http" | "https") => {
                    found.push(Found { url, evidence });
                }
                Ok(_) => saw_foreign_scheme = true,
                Err(_) => saw_foreign_scheme = true,
            }
        }
    }
    if !found.is_empty() {
        return Ok(found);
    }
    if mentions_drm(&text) {
        return Err(PageError::Drm);
    }
    if saw_inline {
        return Err(PageError::InlineOnly);
    }
    if mentions_media_in_script(&text) {
        return Err(PageError::ScriptPlayer);
    }
    if saw_foreign_scheme {
        return Err(PageError::NotFetchable);
    }
    Err(PageError::NoElement)
}

/// The best media address a page names, and the tag that named it.
///
/// # Errors
///
/// As [`candidates`].
pub fn find(body: &[u8], base: &Url) -> Result<Found, PageError> {
    candidates(body, base)?
        .into_iter()
        .next()
        .ok_or(PageError::NoElement)
}

/// Whether the document's player advertises a DRM system.
fn mentions_drm(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    [
        "widevine",
        "playready",
        "fairplay",
        "com.apple.fps",
        "encrypted-media",
        "requestmediakeysystemaccess",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

/// Whether a script builds a media address, which no tag will show.
fn mentions_media_in_script(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let mut index = 0;
    while let Some(open) = find_ignore_case(&lower[index..], "<script") {
        let start = index + open;
        let Some(close) = find_ignore_case(&lower[start..], "</script") else {
            return media_words(&lower[start..]);
        };
        let end = start + close;
        if media_words(&lower[start..end]) {
            return true;
        }
        index = end;
    }
    false
}

/// Whether a fragment contains a media extension or a blob address.
fn media_words(text: &str) -> bool {
    [".m3u8", ".mp4", ".webm", ".m4s", "blob:"]
        .iter()
        .any(|word| text.contains(word))
}

/// Walk every start tag of a document, with its attributes.
///
/// Quoted attribute values may contain `>`; a comment may contain anything; and the content
/// of `script` and `style` is raw text, not markup, so a `<video` inside a script is not a
/// video.
fn for_each_tag(text: &str, mut visit: impl FnMut(&str, bool, &[(String, String)])) {
    let bytes = text.as_bytes();
    let mut index = 0;
    while let Some(offset) = text[index..].find('<') {
        let open = index + offset;
        if text[open..].starts_with("<!--") {
            match text[open + 4..].find("-->") {
                Some(end) => {
                    index = open + 4 + end + 3;
                    continue;
                }
                None => return,
            }
        }
        let mut cursor = open + 1;
        let mut quote: Option<u8> = None;
        let mut closed = false;
        while cursor < bytes.len() {
            let byte = bytes[cursor];
            match quote {
                Some(expected) => {
                    if byte == expected {
                        quote = None;
                    }
                }
                None => {
                    if byte == b'"' || byte == b'\'' {
                        quote = Some(byte);
                    } else if byte == b'>' {
                        closed = true;
                        break;
                    }
                }
            }
            cursor += 1;
        }
        if !closed {
            return;
        }
        let inner = text[open + 1..cursor].trim();
        index = cursor + 1;
        if inner.is_empty() || inner.starts_with('!') || inner.starts_with('?') {
            continue;
        }
        let (closing, rest) = match inner.strip_prefix('/') {
            Some(rest) => (true, rest.trim_start()),
            None => (false, inner),
        };
        let name_end = rest
            .find(|character: char| character.is_whitespace() || character == '/')
            .unwrap_or(rest.len());
        let name = &rest[..name_end];
        if name.is_empty() {
            continue;
        }
        let attributes = parse_attributes(&rest[name_end..]);
        visit(name, closing, &attributes);
        if !closing && is_raw_text(name) {
            let closing_tag = format!("</{name}");
            if let Some(end) = find_ignore_case(&text[index..], &closing_tag) {
                index += end;
            }
        }
    }
}

/// The attributes of one start tag, names lowercased and values entity-decoded.
fn parse_attributes(mut rest: &str) -> Vec<(String, String)> {
    let mut attributes = Vec::new();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() || rest.starts_with('/') || rest.starts_with('>') {
            break;
        }
        let name_end = rest
            .find(|character: char| character.is_whitespace() || character == '=' || character == '/')
            .unwrap_or(rest.len());
        let name = &rest[..name_end];
        rest = &rest[name_end..];
        if name.is_empty() {
            let step = rest.chars().next().map_or(1, char::len_utf8);
            rest = &rest[step..];
            continue;
        }
        rest = rest.trim_start();
        let mut value = String::new();
        if let Some(after_equals) = rest.strip_prefix('=') {
            let after_equals = after_equals.trim_start();
            match after_equals.chars().next() {
                Some(quote @ ('"' | '\'')) => {
                    let body = &after_equals[1..];
                    let end = body.find(quote).unwrap_or(body.len());
                    value = body[..end].to_owned();
                    rest = &body[end..];
                    if rest.starts_with(quote) {
                        rest = &rest[1..];
                    }
                }
                Some(_) => {
                    let end = after_equals
                        .find(|character: char| character.is_whitespace() || character == '>')
                        .unwrap_or(after_equals.len());
                    value = after_equals[..end].to_owned();
                    rest = &after_equals[end..];
                }
                None => rest = after_equals,
            }
        }
        attributes.push((name.to_ascii_lowercase(), decode_entities(&value)));
    }
    attributes
}

/// The value of one attribute, by its name.
fn attribute<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

/// The five named entities a URL can carry, plus the numeric forms.
fn decode_entities(value: &str) -> String {
    if !value.contains('&') {
        return value.to_owned();
    }
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        let after = &rest[index..];
        let end = after.find(';').filter(|end| *end <= 10).map(|end| end + 1);
        let Some(end) = end else {
            out.push('&');
            rest = &after[1..];
            continue;
        };
        let entity = &after[1..end - 1];
        let decoded = match entity {
            "amp" | "AMP" => Some('&'),
            "lt" | "LT" => Some('<'),
            "gt" | "GT" => Some('>'),
            "quot" | "QUOT" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            _ => {
                let number = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X"));
                let parsed = match number {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => entity.strip_prefix('#').and_then(|decimal| decimal.parse().ok()),
                };
                parsed.and_then(char::from_u32)
            }
        };
        match decoded {
            Some(character) => out.push(character),
            None => out.push_str(&after[..end]),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// Whether an element's content is raw text rather than markup.
fn is_raw_text(name: &str) -> bool {
    ["script", "style", "textarea", "title"]
        .iter()
        .any(|raw| name.eq_ignore_ascii_case(raw))
}

/// The byte offset of `needle` in `haystack`, ignoring ASCII case.
fn find_ignore_case(haystack: &str, needle: &str) -> Option<usize> {
    let haystack = haystack.as_bytes();
    let needle = needle.as_bytes();
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .find(|&index| haystack[index..index + needle.len()].eq_ignore_ascii_case(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://example.com/watch?v=1").expect("a URL")
    }

    #[test]
    fn a_relative_media_url_is_resolved() {
        let html = br#"<html><body><video src="/media/clip.mp4"></video></body></html>"#;
        let found = find(html, &base()).expect("a media URL");
        assert_eq!(found.url.as_str(), "https://example.com/media/clip.mp4");
        assert_eq!(found.evidence, Evidence::Video);
    }

    #[test]
    fn open_graph_can_name_the_media() {
        let html = br#"<html><head><meta property="og:video:secure_url" content="https://cdn.example.com/a.mp4"></head></html>"#;
        let found = find(html, &base()).expect("a media URL");
        assert_eq!(found.url.as_str(), "https://cdn.example.com/a.mp4");
        assert_eq!(found.evidence, Evidence::OpenGraph);
    }

    #[test]
    fn the_page_scanner_reads_attributes_in_any_order() {
        let html = br#"<HTML><BODY><VIDEO controls SRC='/clips/a.mp4?x=1&amp;y=2'></VIDEO></BODY></HTML>"#;
        let found = find(html, &base()).expect("a media URL");
        assert_eq!(found.url.as_str(), "https://example.com/clips/a.mp4?x=1&y=2");
    }

    #[test]
    fn the_page_scanner_skips_comments_and_scripts() {
        let html = br#"<html><head><script>var v = "<video src='https://ads.example/x.mp4'>";</script></head><body><audio src="/a.mp3"></audio></body></html>"#;
        let found = find(html, &base()).expect("a media URL");
        assert_eq!(found.url.as_str(), "https://example.com/a.mp3");
        assert_eq!(found.evidence, Evidence::Audio);
    }

    #[test]
    fn the_page_scanner_prefers_the_pages_own_metadata() {
        let html = br#"<html><body><video src="/player.mp4"></video><meta property="og:video" content="https://cdn.example.com/og.mp4"></body></html>"#;
        let found = find(html, &base()).expect("a media URL");
        assert_eq!(found.url.as_str(), "https://cdn.example.com/og.mp4");
    }

    #[test]
    fn the_page_scanner_reads_a_playlist_link() {
        let html = br#"<html><head><link rel="alternate" type="application/x-mpegURL" href="/live/index.m3u8"></head></html>"#;
        let found = find(html, &base()).expect("a media URL");
        assert_eq!(found.url.as_str(), "https://example.com/live/index.m3u8");
        assert_eq!(found.evidence, Evidence::Playlist);
    }

    #[test]
    fn every_candidate_is_returned_in_the_pages_order_of_trust() {
        let html = br#"<html><body><a href="/plain.mp4">file</a><video src="/player.mp4"></video><meta property="og:video" content="https://cdn.example.com/og.mp4"></body></html>"#;
        let found = candidates(html, &base()).expect("candidates");
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].evidence, Evidence::OpenGraph);
        assert_eq!(found[1].evidence, Evidence::Video);
        assert_eq!(found[2].evidence, Evidence::Anchor);
    }

    #[test]
    fn a_page_without_media_is_reported() {
        assert_eq!(
            find(b"<html><body>nothing</body></html>", &base()),
            Err(PageError::NoElement)
        );
    }

    #[test]
    fn a_page_that_builds_its_player_in_script_is_told_apart() {
        let html = br#"<html><body><div id="player"></div><script>player.load("/hls/master.m3u8")</script></body></html>"#;
        assert_eq!(find(html, &base()), Err(PageError::ScriptPlayer));
    }

    #[test]
    fn a_page_that_only_plays_a_blob_is_told_apart() {
        let html = br#"<html><body><video src="blob:https://example.com/8f2c"></video></body></html>"#;
        assert_eq!(find(html, &base()), Err(PageError::InlineOnly));
    }

    #[test]
    fn a_drm_page_is_refused_with_its_own_sentence() {
        let html = br#"<html><body><video src="blob:x"></video><script>navigator.requestMediaKeySystemAccess("com.widevine.alpha")</script></body></html>"#;
        assert_eq!(find(html, &base()), Err(PageError::Drm));
    }

    #[test]
    fn a_source_inside_a_video_is_a_video_source() {
        let html = br#"<video><source src="a.webm" type="video/webm"><source src="a.mp4"></video>"#;
        let found = candidates(html, &base()).expect("candidates");
        assert_eq!(found[0].evidence, Evidence::VideoSource);
    }
}
