//! The downloader: a direct file, a page, or an HLS stream, into a folder.
//!
//! The shape is the same for all three. The link is opened once, its type decides what it
//! is, and every branch ends in the same two steps: a unique `.part` file beside the
//! destination, and a rename that only happens when the transfer completed. A cancelled or
//! failed download leaves no file with the final name, so a half-written `aula.mp4` cannot
//! be mistaken for a finished one.
//!
//! Every cap is enforced while reading, never after: a page or playlist is a document cap, a
//! segment is a segment cap, and the whole output — including an HLS concatenation — is one
//! running total. The transport's own cap is separate and belongs to the [`Fetch`]
//! implementation.
//!
//! HLS segments are concatenated, not remuxed. That is what makes an `.mp4` out of a
//! fragmented stream playable in most players and a `.ts` out of a transport stream; turning
//! either into something else would be a transcoder, and this is not one.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use url::Url;

use crate::error::MediaError;
use crate::fetch::{Fetch, Response};
use crate::hls::{self, Playlist};
use crate::naming;

/// The largest page or playlist that will be read into memory.
pub const MAX_DOCUMENT_BYTES: u64 = 4 * 1024 * 1024;

/// The largest single HLS segment that will be read.
pub const MAX_SEGMENT_BYTES: u64 = 256 * 1024 * 1024;

/// The largest total download unless the caller says otherwise.
pub const MAX_MEDIA_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// How many page and master-playlist hops a link may take.
const MAX_HOPS: usize = 3;

/// What a download is allowed to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// The cap on the whole output, in bytes.
    pub max_bytes: u64,
    /// The cap on one HLS segment, in bytes.
    pub max_segment_bytes: u64,
    /// The cap on a page or a playlist document, in bytes.
    pub max_document_bytes: u64,
    /// Which variant of a master playlist to take, by index; `None` takes the highest
    /// bandwidth, which is what a person who did not choose expects.
    pub variant: Option<usize>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_bytes: MAX_MEDIA_BYTES,
            max_segment_bytes: MAX_SEGMENT_BYTES,
            max_document_bytes: MAX_DOCUMENT_BYTES,
            variant: None,
        }
    }
}

/// What kind of stream the saved file came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One response body, saved as it arrived.
    File,
    /// HLS segments concatenated in playlist order.
    Hls,
}

/// What a finished download left on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downloaded {
    /// The finished file.
    pub path: PathBuf,
    /// How many bytes were written.
    pub bytes: u64,
    /// Whether it was one body or a concatenation.
    pub kind: Kind,
    /// The address the bytes actually came from, after redirects.
    pub source: Url,
}

/// Download the media a link points at into `out_dir`.
///
/// The link may be a direct media file, an HLS playlist, or an HTML page naming one of
/// those. The caller's [`Fetch`] decides which addresses may be reached; this function only
/// follows what the page or the playlist names.
///
/// # Errors
///
/// The link is not a URL, the page names no media, the playlist is encrypted or uses byte
/// ranges, the transfer fails or exceeds a cap, the output cannot be written, or the caller
/// cancelled.
pub fn download(
    fetch: &dyn Fetch,
    url: &str,
    out_dir: &Path,
    settings: &Settings,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Downloaded, MediaError> {
    let parsed = Url::parse(url).map_err(|error| MediaError::Url {
        url: url.to_owned(),
        message: error.to_string(),
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(MediaError::Url {
            url: url.to_owned(),
            message: "only http and https links can be downloaded".to_owned(),
        });
    }
    let mut visited = BTreeSet::new();
    fetch_link(
        fetch,
        parsed,
        out_dir,
        settings,
        cancel,
        progress,
        &mut visited,
        0,
    )
}

/// Open one link and decide what to do with it.
fn fetch_link(
    fetch: &dyn Fetch,
    url: Url,
    out_dir: &Path,
    settings: &Settings,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, Option<u64>),
    visited: &mut BTreeSet<String>,
    hop: usize,
) -> Result<Downloaded, MediaError> {
    if hop > MAX_HOPS {
        return Err(MediaError::Loop { url: url.to_string() });
    }
    if !visited.insert(url.to_string()) {
        return Err(MediaError::Loop { url: url.to_string() });
    }
    let mut response = fetch.get(&url, &[], cancel)?;
    let content_type = response
        .header("content-type")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let path = response.url.path().to_ascii_lowercase();

    if content_type.contains("mpegurl") || path.ends_with(".m3u8") {
        let body = read_document(&mut response.body, settings.max_document_bytes, cancel)?;
        return play(fetch, &body, &response.url, out_dir, settings, cancel, progress);
    }
    if naming::is_document_type(&content_type) {
        let body = read_document(&mut response.body, settings.max_document_bytes, cancel)?;
        let found = crate::page::find(&body, &response.url)?;
        if found.url == response.url {
            return Err(MediaError::Loop {
                url: found.url.to_string(),
            });
        }
        return fetch_link(
            fetch,
            found.url,
            out_dir,
            settings,
            cancel,
            progress,
            visited,
            hop + 1,
        );
    }
    if content_type.starts_with("text/") {
        // A playlist served as `text/plain`: the only text body a downloader interprets.
        let body = read_document(&mut response.body, settings.max_document_bytes, cancel)?;
        if body.starts_with(b"#EXTM3U") {
            return play(fetch, &body, &response.url, out_dir, settings, cancel, progress);
        }
        return Err(MediaError::NotMedia { content_type });
    }
    if !content_type.is_empty()
        && !naming::is_media_type(&content_type)
        && !content_type.contains("octet-stream")
    {
        return Err(MediaError::NotMedia { content_type });
    }
    save_direct(response, out_dir, settings, cancel, progress)
}

/// Read a playlist and write what it names.
fn play(
    fetch: &dyn Fetch,
    body: &[u8],
    base: &Url,
    out_dir: &Path,
    settings: &Settings,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Downloaded, MediaError> {
    let playlist = hls::parse(body)?;
    if playlist.encrypted {
        return Err(MediaError::Encrypted);
    }
    if playlist.byte_ranges {
        return Err(MediaError::ByteRanges);
    }
    let (media, media_base) = if playlist.is_master() {
        let variant = match settings.variant {
            Some(index) => playlist
                .variants
                .get(index)
                .ok_or(MediaError::Hls(crate::error::HlsError::NoVariant))?,
            None => playlist
                .best()
                .ok_or(MediaError::Hls(crate::error::HlsError::NoVariant))?,
        };
        let url = base.join(&variant.uri).map_err(|error| MediaError::Url {
            url: variant.uri.clone(),
            message: error.to_string(),
        })?;
        let mut response = fetch.get(&url, &[], cancel)?;
        let body = read_document(&mut response.body, settings.max_document_bytes, cancel)?;
        let media = hls::parse(&body)?;
        if media.is_master() {
            return Err(MediaError::Hls(crate::error::HlsError::NoVariant));
        }
        (media, response.url)
    } else {
        (playlist, base.clone())
    };
    if media.segments.is_empty() {
        return Err(MediaError::Hls(crate::error::HlsError::NoSegments));
    }
    write_hls(fetch, &media, &media_base, out_dir, settings, cancel, progress)
}

/// Concatenate a media playlist's segments into one file.
fn write_hls(
    fetch: &dyn Fetch,
    playlist: &Playlist,
    base: &Url,
    out_dir: &Path,
    settings: &Settings,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Downloaded, MediaError> {
    let fragmented = playlist
        .segments
        .iter()
        .any(|segment| segment.uri.contains(".m4s") || segment.uri.contains(".mp4"));
    let extension = if fragmented { "mp4" } else { "ts" };
    let stem = playlist
        .segments
        .first()
        .and_then(|segment| Path::new(&segment.uri).file_stem())
        .and_then(|stem| stem.to_str())
        .unwrap_or("video");
    let name = format!("{stem}.{extension}");
    let (part, mut file) = PartFile::create(out_dir, &name)?;
    let mut received = 0_u64;

    let mut urls = Vec::new();
    if let Some(map) = playlist.segments.iter().find_map(|segment| segment.map.as_ref()) {
        urls.push(map.clone());
    }
    urls.extend(playlist.segments.iter().map(|segment| segment.uri.clone()));
    for uri in &urls {
        if cancel.load(Ordering::Relaxed) {
            return Err(MediaError::Cancelled);
        }
        let url = base.join(uri).map_err(|error| MediaError::Url {
            url: uri.clone(),
            message: error.to_string(),
        })?;
        let response = fetch.get(&url, &[], cancel)?;
        received += copy_body(
            response,
            &mut file,
            settings.max_segment_bytes,
            settings.max_bytes,
            received,
            None,
            cancel,
            &mut |_written, _total| {},
        )?;
        progress(received, None);
    }
    let path = part.commit(&mut file)?;
    Ok(Downloaded {
        path,
        bytes: received,
        kind: Kind::Hls,
        source: base.clone(),
    })
}

/// Stream one response body to a collision-safe file.
fn save_direct(
    response: Response,
    out_dir: &Path,
    settings: &Settings,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Downloaded, MediaError> {
    let total = response.content_length();
    let disposition = response.header("content-disposition").map(str::to_owned);
    let content_type = response.header("content-type").map(str::to_owned);
    let source = response.url.clone();
    let name = naming::from_response(&source, content_type.as_deref(), disposition.as_deref());
    let (part, mut file) = PartFile::create(out_dir, &name)?;
    let written = copy_body(
        response,
        &mut file,
        settings.max_bytes,
        settings.max_bytes,
        0,
        total,
        cancel,
        progress,
    )?;
    let path = part.commit(&mut file)?;
    Ok(Downloaded {
        path,
        bytes: written,
        kind: Kind::File,
        source,
    })
}

/// Copy a response body into a file, with a per-response and a running cap.
///
/// Returns the bytes written. The running total starts at `already` so an HLS concatenation
/// cannot exceed the whole-output cap by adding segments that each pass their own check.
fn copy_body(
    mut response: Response,
    file: &mut std::fs::File,
    response_cap: u64,
    total_cap: u64,
    already: u64,
    total: Option<u64>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, MediaError> {
    let mut written = 0_u64;
    let mut buffer = [0_u8; 128 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(MediaError::Cancelled);
        }
        let read = response.body.read(&mut buffer).map_err(|source| MediaError::Io {
            path: PathBuf::from("<response body>"),
            action: "read",
            source,
        })?;
        if read == 0 {
            break;
        }
        written += read as u64;
        if written > response_cap || already + written > total_cap {
            let limit = response_cap.min(total_cap.saturating_sub(already));
            return Err(MediaError::TooLarge { limit });
        }
        file.write_all(&buffer[..read]).map_err(|source| MediaError::Io {
            path: PathBuf::from("<part file>"),
            action: "write",
            source,
        })?;
        progress(already + written, total);
    }
    Ok(written)
}

/// Read a bounded document into memory.
fn read_document(body: &mut dyn Read, limit: u64, cancel: &AtomicBool) -> Result<Vec<u8>, MediaError> {
    let mut document = Vec::new();
    let mut chunk = [0_u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(MediaError::Cancelled);
        }
        let read = body.read(&mut chunk).map_err(|source| MediaError::Io {
            path: PathBuf::from("<response body>"),
            action: "read",
            source,
        })?;
        if read == 0 {
            break;
        }
        if document.len() as u64 + read as u64 > limit {
            return Err(MediaError::TooLarge { limit });
        }
        document.extend_from_slice(&chunk[..read]);
    }
    Ok(document)
}

/// A part file beside its destination, removed unless [`PartFile::commit`] renamed it.
struct PartFile {
    path: PathBuf,
    destination: PathBuf,
    committed: bool,
}

impl PartFile {
    /// Create a uniquely named part file in `out_dir`, for a collision-free `name`.
    fn create(out_dir: &Path, name: &str) -> Result<(Self, std::fs::File), MediaError> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        std::fs::create_dir_all(out_dir).map_err(|source| MediaError::Io {
            path: out_dir.to_path_buf(),
            action: "create",
            source,
        })?;
        let destination = naming::collision_safe(out_dir, name);
        let stem = destination
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("media");
        for _ in 0..64 {
            let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = out_dir.join(format!(".{stem}.{}.{counter}.part", std::process::id()));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => {
                    return Ok((
                        Self {
                            path,
                            destination,
                            committed: false,
                        },
                        file,
                    ));
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(source) => {
                    return Err(MediaError::Io {
                        path,
                        action: "create",
                        source,
                    });
                }
            }
        }
        Err(MediaError::Io {
            path: out_dir.to_path_buf(),
            action: "create a part file in",
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "every candidate part name was taken",
            ),
        })
    }

    /// Flush, close and rename the part file into place.
    fn commit(mut self, file: &mut std::fs::File) -> Result<PathBuf, MediaError> {
        file.flush().map_err(|source| MediaError::Io {
            path: self.path.clone(),
            action: "flush",
            source,
        })?;
        file.sync_all().map_err(|source| MediaError::Io {
            path: self.path.clone(),
            action: "sync",
            source,
        })?;
        let path = self.destination.clone();
        std::fs::rename(&self.path, &path).map_err(|source| MediaError::Io {
            path: path.clone(),
            action: "move into place",
            source,
        })?;
        self.committed = true;
        Ok(path)
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    /// One route's status, headers and body.
    type Route = (u16, Vec<(String, String)>, Vec<u8>);

    /// A transport that answers from a table and remembers what was asked.
    struct Fake {
        routes: BTreeMap<String, Route>,
        asked: Mutex<Vec<String>>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                routes: BTreeMap::new(),
                asked: Mutex::new(Vec::new()),
            }
        }

        fn with(mut self, url: &str, content_type: &str, body: impl AsRef<[u8]>) -> Self {
            let body = body.as_ref().to_vec();
            self.routes.insert(
                url.to_owned(),
                (
                    200,
                    vec![
                        ("content-type".to_owned(), content_type.to_owned()),
                        ("content-length".to_owned(), body.len().to_string()),
                    ],
                    body,
                ),
            );
            self
        }

        fn named(mut self, url: &str, name: &str, body: impl AsRef<[u8]>) -> Self {
            let body = body.as_ref().to_vec();
            self.routes.insert(
                url.to_owned(),
                (
                    200,
                    vec![
                        ("content-type".to_owned(), "video/mp4".to_owned()),
                        (
                            "content-disposition".to_owned(),
                            format!("attachment; filename=\"{name}\""),
                        ),
                        ("content-length".to_owned(), body.len().to_string()),
                    ],
                    body,
                ),
            );
            self
        }

        fn asked(&self) -> Vec<String> {
            self.asked.lock().map(|asked| asked.clone()).unwrap_or_default()
        }
    }

    impl Fetch for Fake {
        fn get(
            &self,
            url: &Url,
            _headers: &[(&str, &str)],
            _cancel: &AtomicBool,
        ) -> Result<Response, crate::fetch::FetchError> {
            if let Ok(mut asked) = self.asked.lock() {
                asked.push(url.to_string());
            }
            let Some((status, headers, body)) = self.routes.get(url.as_str()) else {
                return Err(crate::fetch::FetchError::Status {
                    url: url.to_string(),
                    status: 404,
                });
            };
            Ok(Response {
                url: url.clone(),
                status: *status,
                headers: headers.clone(),
                body: Box::new(std::io::Cursor::new(body.clone())),
            })
        }
    }

    fn folder() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&root).expect("the workspace's temporary folder");
        tempfile::Builder::new()
            .prefix("vn-media-")
            .tempdir_in(&root)
            .expect("a temporary folder")
    }

    fn leftovers(folder: &Path) -> Vec<String> {
        std::fs::read_dir(folder)
            .expect("read the folder")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".part"))
            .collect()
    }

    fn download(
        fake: &Fake,
        url: &str,
        folder: &Path,
        settings: &Settings,
    ) -> Result<Downloaded, MediaError> {
        super::download(
            fake,
            url,
            folder,
            settings,
            &AtomicBool::new(false),
            &mut |_written, _total| {},
        )
    }

    #[test]
    fn a_direct_file_is_saved_under_its_url_name() {
        let fake = Fake::new().with("https://example.com/media/aula-7.mp4", "video/mp4", b"the bytes");
        let folder = folder();
        let downloaded = download(
            &fake,
            "https://example.com/media/aula-7.mp4",
            folder.path(),
            &Settings::default(),
        )
        .expect("a download");
        assert_eq!(downloaded.bytes, 9);
        assert_eq!(downloaded.kind, Kind::File);
        assert_eq!(
            downloaded.path.file_name().and_then(|name| name.to_str()),
            Some("aula-7.mp4")
        );
        assert_eq!(std::fs::read(&downloaded.path).expect("the file"), b"the bytes");
        assert!(leftovers(folder.path()).is_empty(), "no part file is left");
    }

    #[test]
    fn a_server_named_file_wins_over_the_url() {
        let fake = Fake::new().named("https://example.com/download?id=7", "Aula 7.mp4", b"x");
        let folder = folder();
        let downloaded = download(
            &fake,
            "https://example.com/download?id=7",
            folder.path(),
            &Settings::default(),
        )
        .expect("a download");
        assert_eq!(
            downloaded.path.file_name().and_then(|name| name.to_str()),
            Some("Aula 7.mp4")
        );
    }

    #[test]
    fn a_page_naming_a_video_is_followed() {
        let fake = Fake::new()
            .with(
                "https://example.com/watch",
                "text/html; charset=utf-8",
                r#"<html><body><video src="/clips/a.mp4"></video></body></html>"#,
            )
            .with("https://example.com/clips/a.mp4", "video/mp4", b"clip");
        let folder = folder();
        let downloaded = download(
            &fake,
            "https://example.com/watch",
            folder.path(),
            &Settings::default(),
        )
        .expect("a download");
        assert_eq!(downloaded.bytes, 4);
        assert_eq!(
            downloaded.path.file_name().and_then(|name| name.to_str()),
            Some("a.mp4")
        );
        assert_eq!(fake.asked().len(), 2, "the page and the file");
    }

    #[test]
    fn a_page_that_points_at_itself_is_refused() {
        let fake = Fake::new().with(
            "https://example.com/watch",
            "text/html",
            r#"<meta property="og:video" content="https://example.com/watch">"#,
        );
        let folder = folder();
        let error = download(
            &fake,
            "https://example.com/watch",
            folder.path(),
            &Settings::default(),
        )
        .expect_err("a loop");
        assert!(matches!(error, MediaError::Loop { .. }), "{error}");
    }

    #[test]
    fn a_master_playlist_takes_the_highest_bandwidth_by_default() {
        let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=800000\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2400000\nhigh.m3u8\n";
        let low = "#EXTM3U\n#EXTINF:10,\nlow1.ts\n";
        let high = "#EXTM3U\n#EXTINF:10,\nhigh1.ts\n#EXTINF:10,\nhigh2.ts\n";
        let fake = Fake::new()
            .with(
                "https://example.com/live/master.m3u8",
                "application/vnd.apple.mpegurl",
                master,
            )
            .with(
                "https://example.com/live/low.m3u8",
                "application/vnd.apple.mpegurl",
                low,
            )
            .with(
                "https://example.com/live/high.m3u8",
                "application/vnd.apple.mpegurl",
                high,
            )
            .with("https://example.com/live/high1.ts", "video/mp2t", b"AAA")
            .with("https://example.com/live/high2.ts", "video/mp2t", b"BBB")
            .with("https://example.com/live/low1.ts", "video/mp2t", b"LOW");
        let folder = folder();
        let downloaded = download(
            &fake,
            "https://example.com/live/master.m3u8",
            folder.path(),
            &Settings::default(),
        )
        .expect("a download");
        assert_eq!(downloaded.kind, Kind::Hls);
        assert_eq!(downloaded.bytes, 6);
        assert_eq!(std::fs::read(&downloaded.path).expect("the file"), b"AAABBB");
        let asked = fake.asked();
        assert!(asked.iter().any(|url| url.ends_with("high.m3u8")));
        assert!(!asked.iter().any(|url| url.ends_with("low1.ts")));
    }

    #[test]
    fn a_chosen_variant_is_the_one_taken() {
        let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=800000\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2400000\nhigh.m3u8\n";
        let fake = Fake::new()
            .with(
                "https://example.com/master.m3u8",
                "application/vnd.apple.mpegurl",
                master,
            )
            .with(
                "https://example.com/low.m3u8",
                "application/vnd.apple.mpegurl",
                "#EXTM3U\n#EXTINF:10,\nlow.ts\n",
            )
            .with("https://example.com/low.ts", "video/mp2t", b"low")
            .with(
                "https://example.com/high.m3u8",
                "application/vnd.apple.mpegurl",
                "#EXTM3U\n#EXTINF:10,\nhigh.ts\n",
            )
            .with("https://example.com/high.ts", "video/mp2t", b"high");
        let folder = folder();
        let downloaded = download(
            &fake,
            "https://example.com/master.m3u8",
            folder.path(),
            &Settings {
                variant: Some(0),
                ..Settings::default()
            },
        )
        .expect("a download");
        assert_eq!(std::fs::read(&downloaded.path).expect("the file"), b"low");
    }

    #[test]
    fn a_concatenated_stream_cannot_exceed_the_whole_cap() {
        let site = "#EXTM3U\n#EXTINF:1,\na.ts\n#EXTINF:1,\nb.ts\n#EXTINF:1,\nc.ts\n";
        let fake = Fake::new()
            .with(
                "https://example.com/stream.m3u8",
                "application/vnd.apple.mpegurl",
                site,
            )
            .with("https://example.com/a.ts", "video/mp2t", b"aaa")
            .with("https://example.com/b.ts", "video/mp2t", b"bbb")
            .with("https://example.com/c.ts", "video/mp2t", b"ccc");
        let folder = folder();
        let error = download(
            &fake,
            "https://example.com/stream.m3u8",
            folder.path(),
            &Settings {
                max_bytes: 7,
                ..Settings::default()
            },
        )
        .expect_err("a cap");
        assert!(matches!(error, MediaError::TooLarge { .. }), "{error}");
        assert!(
            std::fs::read_dir(folder.path())
                .expect("the folder")
                .next()
                .is_none(),
            "a refused download leaves nothing behind"
        );
    }

    #[test]
    fn an_encrypted_playlist_is_refused_before_a_segment_is_fetched() {
        let fake = Fake::new()
            .with(
                "https://example.com/stream.m3u8",
                "application/vnd.apple.mpegurl",
                "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key\"\n#EXTINF:1,\na.ts\n",
            )
            .with("https://example.com/a.ts", "video/mp2t", b"aaa");
        let folder = folder();
        let error = download(
            &fake,
            "https://example.com/stream.m3u8",
            folder.path(),
            &Settings::default(),
        )
        .expect_err("encrypted");
        assert!(matches!(error, MediaError::Encrypted));
        assert!(!fake.asked().iter().any(|url| url.ends_with("a.ts")));
    }

    #[test]
    fn a_cancel_mid_sequence_leaves_no_file() {
        let fake = Fake::new()
            .with(
                "https://example.com/stream.m3u8",
                "application/vnd.apple.mpegurl",
                "#EXTM3U\n#EXTINF:1,\na.ts\n#EXTINF:1,\nb.ts\n",
            )
            .with("https://example.com/a.ts", "video/mp2t", b"aaa")
            .with("https://example.com/b.ts", "video/mp2t", b"bbb");
        let folder = folder();
        let cancel = AtomicBool::new(false);
        let error = super::download(
            &fake,
            "https://example.com/stream.m3u8",
            folder.path(),
            &Settings::default(),
            &cancel,
            &mut |written, _total| {
                if written >= 3 {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
        )
        .expect_err("a cancellation");
        assert!(matches!(error, MediaError::Cancelled));
        assert!(
            std::fs::read_dir(folder.path())
                .expect("the folder")
                .next()
                .is_none(),
            "nothing claims the final name"
        );
    }

    #[test]
    fn a_text_playlist_is_recognised_by_its_header() {
        let fake = Fake::new()
            .with(
                "https://example.com/list",
                "text/plain",
                "#EXTM3U\n#EXTINF:1,\nonly.ts\n",
            )
            .with("https://example.com/only.ts", "video/mp2t", b"x");
        let folder = folder();
        let downloaded = download(
            &fake,
            "https://example.com/list",
            folder.path(),
            &Settings::default(),
        )
        .expect("a download");
        assert_eq!(downloaded.kind, Kind::Hls);
        assert_eq!(std::fs::read(&downloaded.path).expect("the file"), b"x");
    }

    #[test]
    fn a_non_media_document_is_named_as_such() {
        let fake = Fake::new().with("https://example.com/notes.pdf", "application/pdf", b"%PDF");
        let folder = folder();
        let error = download(
            &fake,
            "https://example.com/notes.pdf",
            folder.path(),
            &Settings::default(),
        )
        .expect_err("not media");
        assert!(
            matches!(error, MediaError::NotMedia { ref content_type } if content_type == "application/pdf")
        );
    }
}
