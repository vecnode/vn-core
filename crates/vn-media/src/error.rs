//! What can go wrong, as values a page can turn into a sentence.

use std::fmt;
use std::path::PathBuf;

use crate::fetch::FetchError;

/// Why an HTML page did not yield a media address.
///
/// These are separated because they are three different next actions: a page with no
/// element is a page that does not have a video, a page whose player is built in JavaScript
/// needs a browser, and a page that names only an inline or blob address is handing the
/// bytes to its own player rather than exposing a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageError {
    /// The document has no media element and no metadata naming one.
    NoElement,
    /// The document mentions an address only inside a script: a player builds it.
    ScriptPlayer,
    /// The only addresses are `blob:` or `data:`, which name no fetchable file.
    InlineOnly,
    /// The player advertises a DRM system, so its stream is not a file this crate may copy.
    Drm,
    /// A candidate resolved to a scheme that is not `http` or `https`.
    NotFetchable,
    /// The body is not a readable document.
    NotText,
}

impl fmt::Display for PageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NoElement => "this page names no video or audio file",
            Self::ScriptPlayer => "this page builds its player in JavaScript, so there is no file to read",
            Self::InlineOnly => "this page plays an inline blob rather than exposing a file",
            Self::Drm => "this page's player is protected by DRM, which this application does not bypass",
            Self::NotFetchable => "this page names an address that is not http or https",
            Self::NotText => "the page is not a readable document",
        })
    }
}

impl std::error::Error for PageError {}

/// Why a playlist could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HlsError {
    /// The bytes are not UTF-8.
    NotUtf8,
    /// The first line is not `#EXTM3U`.
    NoHeader,
    /// A master playlist that names no variant.
    NoVariant,
    /// A media playlist that names no segment.
    NoSegments,
}

impl fmt::Display for HlsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotUtf8 => "the playlist is not UTF-8",
            Self::NoHeader => "the playlist has no #EXTM3U header",
            Self::NoVariant => "the master playlist names no variant",
            Self::NoSegments => "the media playlist names no segment",
        })
    }
}

impl std::error::Error for HlsError {}

/// Why a download or a probe did not produce an answer.
#[derive(Debug)]
pub enum MediaError {
    /// A request failed, was refused, or was cancelled.
    Fetch(FetchError),
    /// The address is not a URL.
    Url {
        /// What was handed in.
        url: String,
        /// The parser's own sentence.
        message: String,
    },
    /// The page named no media.
    Page(PageError),
    /// The playlist could not be read.
    Hls(HlsError),
    /// The playlist is encrypted (AES-128 or a sample encryption).
    Encrypted,
    /// The playlist uses byte ranges, which this downloader does not reassemble.
    ByteRanges,
    /// The link returned a document type a downloader cannot save.
    NotMedia {
        /// The `Content-Type` the server sent, empty when it sent none.
        content_type: String,
    },
    /// The answer is larger than the cap the caller set.
    TooLarge {
        /// The cap, in bytes.
        limit: u64,
    },
    /// A file could not be created, written or renamed.
    Io {
        /// The path being used.
        path: PathBuf,
        /// What was being attempted.
        action: &'static str,
        /// The operating system's error.
        source: std::io::Error,
    },
    /// The caller asked to stop.
    Cancelled,
    /// A page or playlist points at an address already visited, so following it would loop.
    Loop {
        /// The address that came back.
        url: String,
    },
    /// The probe could not read the container.
    Probe(String),
}

impl fmt::Display for MediaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch(error) => write!(formatter, "{error}"),
            Self::Url { url, message } => write!(formatter, "not a URL: {url} ({message})"),
            Self::Page(error) => write!(formatter, "{error}"),
            Self::Hls(error) => write!(formatter, "the HLS playlist could not be read: {error}"),
            Self::Encrypted => formatter.write_str("this stream is encrypted; it is not supported"),
            Self::ByteRanges => formatter
                .write_str("this playlist uses byte ranges, which this downloader does not reassemble"),
            Self::NotMedia { content_type } if content_type.is_empty() => {
                formatter.write_str("the link did not say what it returned, and it is not media")
            }
            Self::NotMedia { content_type } => {
                write!(formatter, "the link returned {content_type}, not a media file")
            }
            Self::TooLarge { limit } => write!(
                formatter,
                "the download is larger than the {} limit",
                human_bytes(*limit)
            ),
            Self::Io { path, action, source } => {
                write!(formatter, "could not {action} {}: {source}", path.display())
            }
            Self::Cancelled => formatter.write_str("cancelled"),
            Self::Loop { url } => {
                write!(formatter, "this link points back at itself ({url})")
            }
            Self::Probe(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for MediaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Fetch(error) => Some(error),
            Self::Page(error) => Some(error),
            Self::Hls(error) => Some(error),
            Self::Io { source, .. } => Some(source),
            Self::Url { .. }
            | Self::Encrypted
            | Self::ByteRanges
            | Self::NotMedia { .. }
            | Self::TooLarge { .. }
            | Self::Cancelled
            | Self::Loop { .. }
            | Self::Probe(_) => None,
        }
    }
}

impl From<FetchError> for MediaError {
    fn from(error: FetchError) -> Self {
        match error {
            FetchError::Cancelled => Self::Cancelled,
            other => Self::Fetch(other),
        }
    }
}

impl From<PageError> for MediaError {
    fn from(error: PageError) -> Self {
        Self::Page(error)
    }
}

impl From<HlsError> for MediaError {
    fn from(error: HlsError) -> Self {
        Self::Hls(error)
    }
}

/// A byte count with the unit a person would say.
fn human_bytes(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * MIB;
    if bytes >= GIB && bytes.is_multiple_of(GIB) {
        format!("{} GiB", bytes / GIB)
    } else if bytes >= MIB && bytes.is_multiple_of(MIB) {
        format!("{} MiB", bytes / MIB)
    } else {
        format!("{bytes} bytes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_reads_in_the_unit_it_was_set_in() {
        assert_eq!(human_bytes(4 * 1024 * 1024 * 1024), "4 GiB");
        assert_eq!(human_bytes(256 * 1024 * 1024), "256 MiB");
        assert_eq!(human_bytes(977), "977 bytes");
    }

    #[test]
    fn the_three_page_refusals_are_three_sentences() {
        let messages = [
            PageError::NoElement.to_string(),
            PageError::ScriptPlayer.to_string(),
            PageError::InlineOnly.to_string(),
        ];
        assert_ne!(messages[0], messages[1]);
        assert_ne!(messages[1], messages[2]);
        assert!(messages.iter().all(|message| !message.contains("cancelled")));
    }
}
