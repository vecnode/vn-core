//! What a downloaded file is called.
//!
//! Three rules, and the first is the one that matters: a name that arrives in a header or a
//! URL is a *claim*, not a path. Separators are removed rather than interpreted, a name is
//! trimmed of the dots and spaces Windows refuses, and the result is always one component.
//! The second rule is that an existing file is never replaced: the downloader is a personal
//! tool and overwriting somebody's `aula.mp4` because the server reused a name is a data
//! loss, not a convenience. The third is that the name says what the file is when the server
//! did not: a content type becomes an extension, and a URL without one gets a sensible one.

use std::path::{Path, PathBuf};

use url::Url;

/// The longest name this module will produce, in characters.
const MAX_NAME: usize = 180;

/// A name that is one path component and nothing else.
///
/// Separators are dropped, a leading `~` or dot is harmless because the result is joined to
/// a folder the caller owns, and the Windows-reserved characters are removed rather than
/// percent-encoded, because a file called `a%3Ab.mp4` is not an improvement.
#[must_use]
pub fn sanitise(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let name: String = name
        .chars()
        .filter(|character| {
            !character.is_control()
                && !matches!(character, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '/' | '\\')
        })
        .collect();
    let name = name.trim().trim_matches('.').trim();
    if name.chars().count() > MAX_NAME {
        name.chars().take(MAX_NAME).collect()
    } else {
        name.to_owned()
    }
}

/// The name a response should be saved under.
///
/// `Content-Disposition` wins because it is the server naming the file; the URL's last
/// segment is next; the content type supplies an extension when neither has one.
#[must_use]
pub fn from_response(url: &Url, content_type: Option<&str>, disposition: Option<&str>) -> String {
    if let Some(disposition) = disposition
        && let Some(index) = disposition.find("filename=")
    {
        let raw = disposition[index + 9..].trim_matches('"').trim();
        let name = sanitise(raw);
        if !name.is_empty() && name != "." && name != ".." {
            return name;
        }
    }
    let content_type = content_type.unwrap_or_default().to_ascii_lowercase();
    let from_url = url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .filter(|segment| !segment.is_empty())
        .map(sanitise)
        .unwrap_or_default();
    if !from_url.is_empty() && from_url.contains('.') {
        return from_url;
    }
    let extension = extension_for(&content_type);
    if from_url.is_empty() {
        format!("media.{extension}")
    } else {
        format!("{from_url}.{extension}")
    }
}

/// The extension a content type implies, or `bin`.
#[must_use]
pub fn extension_for(content_type: &str) -> &'static str {
    let content_type = content_type.trim().to_ascii_lowercase();
    if content_type.starts_with("video/mp4") {
        "mp4"
    } else if content_type.starts_with("video/webm") {
        "webm"
    } else if content_type.starts_with("video/") {
        "mp4"
    } else if content_type.starts_with("audio/mpeg") {
        "mp3"
    } else if content_type.starts_with("audio/mp4") || content_type.starts_with("audio/aac") {
        "m4a"
    } else if content_type.starts_with("audio/wav") {
        "wav"
    } else if content_type.starts_with("audio/") {
        "m4a"
    } else if content_type.contains("mpegurl") {
        "m3u8"
    } else {
        "bin"
    }
}

/// Whether a content type names a media body a downloader can save.
#[must_use]
pub fn is_media_type(content_type: &str) -> bool {
    let content_type = content_type.trim().to_ascii_lowercase();
    content_type.starts_with("video/")
        || content_type.starts_with("audio/")
        || content_type.contains("octet-stream")
}

/// Whether a content type is a document that might name media.
#[must_use]
pub fn is_document_type(content_type: &str) -> bool {
    content_type.trim().to_ascii_lowercase().starts_with("text/html")
}

/// A path in `folder` that is free.
///
/// An existing name gets `-1`, `-2`, … rather than being replaced. The check is a courtesy,
/// not a lock: two processes racing for one name can still collide, and the caller that
/// cares serialises them.
#[must_use]
pub fn collision_safe(folder: &Path, name: &str) -> PathBuf {
    let name = sanitise(name);
    let name = if name.is_empty() {
        "media.bin".to_owned()
    } else {
        name
    };
    let mut candidate = folder.join(&name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(&name);
    let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or("media");
    let extension = path.extension().and_then(|extension| extension.to_str());
    for index in 1..10_000 {
        let file = match extension {
            Some(extension) => format!("{stem}-{index}.{extension}"),
            None => format!("{stem}-{index}"),
        };
        candidate = folder.join(file);
        if !candidate.exists() {
            return candidate;
        }
    }
    folder.join("media.bin")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filename_cannot_escape_its_folder() {
        assert_eq!(sanitise("../../etc/passwd"), "passwd");
        assert_eq!(sanitise(r"..\..\windows\system32\evil.exe"), "evil.exe");
        assert_eq!(sanitise("a:b"), "ab");
        assert_eq!(sanitise("  ...  "), "");
    }

    #[test]
    fn the_server_name_wins_and_the_url_is_the_fallback() {
        let url = Url::parse("https://example.com/media/lesson.mp4").expect("a URL");
        assert_eq!(
            from_response(
                &url,
                Some("video/mp4"),
                Some("attachment; filename=\"aula 7.mp4\"")
            ),
            "aula 7.mp4"
        );
        assert_eq!(from_response(&url, Some("video/mp4"), None), "lesson.mp4");
    }

    #[test]
    fn a_url_without_an_extension_takes_one_from_the_type() {
        let url = Url::parse("https://example.com/watch/7").expect("a URL");
        assert_eq!(from_response(&url, Some("video/webm"), None), "7.webm");
        let root = Url::parse("https://example.com/").expect("a URL");
        assert_eq!(from_response(&root, Some("audio/mpeg"), None), "media.mp3");
        assert_eq!(from_response(&root, None, None), "media.bin");
    }

    fn folder() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&root).expect("the workspace's temporary folder");
        tempfile::Builder::new()
            .prefix("vn-media-naming-")
            .tempdir_in(&root)
            .expect("a temporary folder")
    }

    #[test]
    fn an_existing_name_is_suffixed_rather_than_replaced() {
        let directory = folder();
        std::fs::write(directory.path().join("aula.mp4"), b"old").expect("a file");
        let path = collision_safe(directory.path(), "aula.mp4");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("aula-1.mp4")
        );
        std::fs::write(&path, b"new").expect("the second file");
        let third = collision_safe(directory.path(), "aula.mp4");
        assert_eq!(
            third.file_name().and_then(|name| name.to_str()),
            Some("aula-2.mp4")
        );
    }

    #[test]
    fn a_long_name_is_cut_rather_than_refused() {
        let name = "a".repeat(400);
        assert_eq!(sanitise(&name).chars().count(), MAX_NAME);
    }
}
