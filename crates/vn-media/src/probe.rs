//! What is in a link, before the bytes are spent on it.
//!
//! Two questions, and one rule: never invent a figure. A size is reported when the server
//! said it (`Content-Length`, or the total in a `Content-Range`) and is `None` when it did
//! not; a duration is reported when the container carries one and is `None` when it does
//! not. A card that shows `—` is honest; a card that shows a plausible zero is a lie with a
//! number in it.
//!
//! The read is bounded twice. A [`Range`] request asks for a window, not a file, and the
//! reader stops at the window even when the server ignored the header and started sending
//! everything. Then the probe counts requests: [`ProbeSettings::max_requests`] of them, after
//! which it reports what it has and says it stopped. The ISO-BMFF walk is what makes that
//! enough: each box header is a size and a four-character type, so a `moov` after a 4 GB
//! `mdat` is reached by adding the size — one small request — rather than by reading the
//! `mdat`.
//!
//! [`Range`]: https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Range

use std::fmt;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};

use url::Url;

use crate::error::MediaError;
use crate::fetch::Fetch;
use crate::hls::{self, Variant};
use crate::naming;
use crate::page;

/// The default window one request asks for.
pub const DEFAULT_WINDOW: u64 = 64 * 1024;

/// The default number of requests a probe may spend.
pub const DEFAULT_MAX_REQUESTS: usize = 12;

/// The largest `moov` this probe will read; a bigger one is reported as truncated.
const MAX_MOOV_BYTES: u64 = 8 * 1024 * 1024;

/// The largest document (a page or a playlist) the probe reads into memory.
const MAX_DOCUMENT_BYTES: u64 = 4 * 1024 * 1024;

/// How many top-level boxes are walked before the probe gives up.
const MAX_TOP_BOXES: usize = 64;

/// What a probe is allowed to spend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeSettings {
    /// How many requests the probe may make, counting the first one.
    pub max_requests: usize,
    /// How many bytes one request asks for.
    pub window: u64,
}

impl Default for ProbeSettings {
    fn default() -> Self {
        Self {
            max_requests: DEFAULT_MAX_REQUESTS,
            window: DEFAULT_WINDOW,
        }
    }
}

/// What the link turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    /// An ISO base media file: MP4, M4A, MOV.
    IsoBmff,
    /// An HLS playlist.
    Hls,
    /// Something the probe could not classify.
    Unknown,
}

/// The kind of track a container carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    /// A video track.
    Video,
    /// An audio track.
    Audio,
    /// A subtitle or caption track.
    Subtitle,
    /// A track whose handler is none of the above.
    Other,
}

impl TrackKind {
    /// The word a card shows.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Subtitle => "subtitles",
            Self::Other => "other",
        }
    }
}

/// One track of an ISO base media file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// Video, audio, subtitle or other.
    pub kind: TrackKind,
    /// The sample-entry format: `avc1`, `hvc1`, `mp4a`, `encv`, …
    pub codec: String,
    /// The width the track header declares, when it does.
    pub width: Option<u32>,
    /// The height the track header declares, when it does.
    pub height: Option<u32>,
    /// Whether the sample entry is encrypted (`encv`, `enca`).
    pub encrypted: bool,
}

/// A figure the probe could not honestly report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// The server did not say how large the file is.
    SizeUnknown,
    /// The container does not carry a total duration (a fragmented or live stream).
    DurationUnknown,
    /// The stream is protected by DRM.
    Drm,
    /// The probe stopped at its request budget.
    BudgetExhausted,
    /// The probe read as much of the container as it could and gave up.
    Truncated,
    /// No `moov` was found, so the file carries no track table this reader can see.
    NoMoov,
    /// The playlist names byte ranges of one resource; the downloader does not reassemble it.
    ByteRanges,
}

impl fmt::Display for Warning {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::SizeUnknown => "the server did not say how large the file is",
            Self::DurationUnknown => "the container carries no total duration",
            Self::Drm => "the stream is protected by DRM, which this application does not bypass",
            Self::BudgetExhausted => "the probe stopped after its request budget",
            Self::Truncated => "the file ended before the container did",
            Self::NoMoov => "no track table (moov) was found",
            Self::ByteRanges => "the playlist uses byte ranges the downloader does not reassemble",
        })
    }
}

/// What a probe found.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeReport {
    /// The address the bytes came from, after redirects.
    pub url: Url,
    /// The container the probe believes it is.
    pub kind: MediaKind,
    /// The container's own name: `MP4 (isom)`, `HLS`, …
    pub container: Option<String>,
    /// The tracks a `moov` names; empty for a stream this reader could not open.
    pub tracks: Vec<Track>,
    /// The total size, only when the server said.
    pub size: Option<u64>,
    /// The total duration in seconds, only when the container said.
    pub duration: Option<f64>,
    /// The variants of an HLS master playlist.
    pub variants: Vec<Variant>,
    /// What the probe could not report, and why.
    pub warnings: Vec<Warning>,
    /// How many requests the probe made.
    pub requests: usize,
}

impl ProbeReport {
    /// Whether the downloader would refuse this stream.
    #[must_use]
    pub fn refuses_download(&self) -> bool {
        self.warnings
            .iter()
            .any(|warning| matches!(warning, Warning::Drm | Warning::ByteRanges))
    }

    /// A one-line summary for a card: `MP4 · 2 tracks · 1:05`.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        parts.push(self.container.clone().unwrap_or_else(|| "—".to_owned()));
        if !self.tracks.is_empty() {
            parts.push(format!("{} track(s)", self.tracks.len()));
        }
        if let Some(duration) = self.duration {
            parts.push(clock(duration));
        }
        parts.join(" · ")
    }
}

/// A figure as a person reads a length: `1:05`, `1:02:03`.
#[must_use]
pub fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Inspect a link without downloading it.
///
/// # Errors
///
/// The link is not a URL, the page names no media, a request fails, the server answers with
/// an error status, or the container cannot be read at all. A file the probe only partly
/// reached is a report with a [`Warning`], not an error.
pub fn probe(
    fetch: &dyn Fetch,
    url: &str,
    cancel: &AtomicBool,
    settings: &ProbeSettings,
) -> Result<ProbeReport, MediaError> {
    let parsed = Url::parse(url).map_err(|error| MediaError::Url {
        url: url.to_owned(),
        message: error.to_string(),
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(MediaError::Url {
            url: url.to_owned(),
            message: "only http and https links can be inspected".to_owned(),
        });
    }
    inspect(fetch, parsed, cancel, settings, 0, &mut 0)
}

/// One hop: the first window decides whether this is a container, a playlist or a page.
fn inspect(
    fetch: &dyn Fetch,
    url: Url,
    cancel: &AtomicBool,
    settings: &ProbeSettings,
    hop: usize,
    requests: &mut usize,
) -> Result<ProbeReport, MediaError> {
    if hop > 3 {
        return Err(MediaError::Loop { url: url.to_string() });
    }
    let mut source = Source::open(fetch, url, cancel, settings)?;
    *requests += source.requests;
    let content_type = source.content_type.clone();
    let path = source.url.path().to_ascii_lowercase();

    if content_type.contains("mpegurl") || path.ends_with(".m3u8") {
        let document = plain_document(fetch, &source.url, cancel, settings, requests)?;
        return hls_report(&source.url, &document, *requests);
    }
    if naming::is_document_type(&content_type) {
        let document = plain_document(fetch, &source.url, cancel, settings, requests)?;
        let found = page::find(&document, &source.url)?;
        if found.url == source.url {
            return Err(MediaError::Loop {
                url: found.url.to_string(),
            });
        }
        return inspect(fetch, found.url, cancel, settings, hop + 1, requests);
    }
    if content_type.starts_with("text/") {
        let window = source.window_bytes();
        if window.starts_with(b"#EXTM3U") {
            let document = plain_document(fetch, &source.url, cancel, settings, requests)?;
            return hls_report(&source.url, &document, *requests);
        }
    }

    let mut report = ProbeReport {
        url: source.url.clone(),
        kind: MediaKind::IsoBmff,
        container: None,
        tracks: Vec::new(),
        size: source.size,
        duration: None,
        variants: Vec::new(),
        warnings: Vec::new(),
        requests: *requests,
    };
    if report.size.is_none() {
        report.warnings.push(Warning::SizeUnknown);
    }
    let outcome = walk_top(&mut source, &mut report);
    *requests += source.requests - source.counted_on_open;
    report.requests = *requests;
    match outcome {
        Ok(()) => {}
        Err(MediaError::Probe(message)) if source.budget_exhausted => {
            push(&mut report.warnings, Warning::BudgetExhausted);
            let _ = message;
        }
        Err(other) => return Err(other),
    }
    if report.tracks.is_empty() {
        push(&mut report.warnings, Warning::NoMoov);
    }
    if report.duration.is_none() {
        push(&mut report.warnings, Warning::DurationUnknown);
    }
    if report.tracks.iter().any(|track| track.encrypted) {
        push(&mut report.warnings, Warning::Drm);
    }
    Ok(report)
}

/// A report for a playlist document.
fn hls_report(url: &Url, document: &[u8], requests: usize) -> Result<ProbeReport, MediaError> {
    let playlist = hls::parse(document)?;
    let mut warnings = vec![Warning::SizeUnknown];
    if playlist.encrypted {
        warnings.push(Warning::Drm);
    }
    if playlist.byte_ranges {
        warnings.push(Warning::ByteRanges);
    }
    let duration = playlist.duration();
    if duration.is_none() {
        warnings.push(Warning::DurationUnknown);
    }
    Ok(ProbeReport {
        url: url.clone(),
        kind: MediaKind::Hls,
        container: Some(if playlist.is_master() {
            "HLS (master)".to_owned()
        } else {
            "HLS".to_owned()
        }),
        tracks: Vec::new(),
        size: None,
        duration,
        variants: playlist.variants,
        warnings,
        requests,
    })
}

/// Fetch a page or a playlist without a `Range`, capped.
fn plain_document(
    fetch: &dyn Fetch,
    url: &Url,
    cancel: &AtomicBool,
    _settings: &ProbeSettings,
    requests: &mut usize,
) -> Result<Vec<u8>, MediaError> {
    *requests += 1;
    let response = fetch.get(url, &[], cancel)?;
    let mut body = response.body;
    let mut document = Vec::new();
    let mut chunk = [0_u8; 64 * 1024];
    let limit = MAX_DOCUMENT_BYTES;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(MediaError::Cancelled);
        }
        let read = body.read(&mut chunk).map_err(|source| MediaError::Io {
            path: std::path::PathBuf::from("<response body>"),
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

/// The first window, and the requests that extend it.
struct Source<'a> {
    fetch: &'a dyn Fetch,
    url: Url,
    cancel: &'a AtomicBool,
    window: u64,
    budget: usize,
    start: u64,
    cache: Vec<u8>,
    size: Option<u64>,
    content_type: String,
    requests: usize,
    counted_on_open: usize,
    budget_exhausted: bool,
}

impl<'a> Source<'a> {
    /// Open the link and read its first window.
    fn open(
        fetch: &'a dyn Fetch,
        url: Url,
        cancel: &'a AtomicBool,
        settings: &ProbeSettings,
    ) -> Result<Self, MediaError> {
        let range = format!("bytes=0-{}", settings.window.saturating_sub(1));
        let mut response = fetch.get(&url, &[("Range", &range)], cancel)?;
        let content_type = response
            .header("content-type")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let size = response
            .header("content-range")
            .and_then(content_range_total)
            .or_else(|| {
                (response.status == 200)
                    .then(|| response.content_length())
                    .flatten()
            });
        let cache = read_window(&mut response.body, settings.window, cancel)?;
        Ok(Self {
            fetch,
            url: response.url,
            cancel,
            window: settings.window.max(1024),
            budget: settings.max_requests.saturating_sub(1),
            start: 0,
            cache,
            size,
            content_type,
            requests: 1,
            counted_on_open: 1,
            budget_exhausted: false,
        })
    }

    /// The bytes of the first window, for a caller classifying a text body.
    fn window_bytes(&self) -> &[u8] {
        &self.cache
    }

    /// Make sure `len` bytes at `offset` are cached.
    fn ensure(&mut self, offset: u64, len: usize) -> Result<(), MediaError> {
        let end = offset
            .checked_add(len as u64)
            .ok_or_else(|| MediaError::Probe("the box offset is not a number".to_owned()))?;
        let cached_end = self.start.saturating_add(self.cache.len() as u64);
        if offset >= self.start && end <= cached_end {
            return Ok(());
        }
        if self.budget == 0 {
            self.budget_exhausted = true;
            return Err(MediaError::Probe(
                "the probe stopped after its request budget".to_owned(),
            ));
        }
        self.budget -= 1;
        self.requests += 1;
        let want = (len as u64).max(self.window);
        let range = format!("bytes={offset}-{}", offset.saturating_add(want).saturating_sub(1));
        let mut response = self.fetch.get(&self.url, &[("Range", &range)], self.cancel)?;
        if !(200..300).contains(&response.status) {
            return Err(MediaError::Probe(format!(
                "the server answered {} for bytes {offset}-",
                response.status
            )));
        }
        let mut cache = read_window(&mut response.body, want, self.cancel)?;
        if cache.is_empty() && offset > 0 {
            return Err(MediaError::Probe(
                "the file ended before the container did".to_owned(),
            ));
        }
        cache.shrink_to_fit();
        self.cache = cache;
        self.start = offset;
        Ok(())
    }

    /// `N` bytes at an offset, copied so the cache can move under the parser.
    fn bytes<const N: usize>(&mut self, offset: u64) -> Result<[u8; N], MediaError> {
        self.ensure(offset, N)?;
        let start = (offset - self.start) as usize;
        let slice = self
            .cache
            .get(start..start + N)
            .ok_or_else(|| MediaError::Probe("the file ended before the box did".to_owned()))?;
        let mut out = [0_u8; N];
        out.copy_from_slice(slice);
        Ok(out)
    }

    /// A big-endian unsigned long.
    fn u32(&mut self, offset: u64) -> Result<u32, MediaError> {
        Ok(u32::from_be_bytes(self.bytes::<4>(offset)?))
    }

    /// A big-endian unsigned 64-bit integer.
    fn u64(&mut self, offset: u64) -> Result<u64, MediaError> {
        Ok(u64::from_be_bytes(self.bytes::<8>(offset)?))
    }
}

/// Read at most `limit` bytes, cancelling between chunks.
fn read_window(body: &mut dyn Read, limit: u64, cancel: &AtomicBool) -> Result<Vec<u8>, MediaError> {
    let mut window = Vec::new();
    let mut chunk = [0_u8; 64 * 1024];
    while (window.len() as u64) < limit {
        if cancel.load(Ordering::Relaxed) {
            return Err(MediaError::Cancelled);
        }
        let want = chunk.len().min((limit - window.len() as u64) as usize);
        let read = body.read(&mut chunk[..want]).map_err(|source| MediaError::Io {
            path: std::path::PathBuf::from("<response body>"),
            action: "read",
            source,
        })?;
        if read == 0 {
            break;
        }
        window.extend_from_slice(&chunk[..read]);
    }
    Ok(window)
}

/// The total of a `Content-Range: bytes 0-65535/123456` header.
fn content_range_total(value: &str) -> Option<u64> {
    let total = value.rsplit_once('/')?.1.trim();
    if total == "*" {
        return None;
    }
    total.parse().ok()
}

/// One box header.
struct Head {
    /// Where the box starts.
    start: u64,
    /// The box's declared size, header included.
    size: u64,
    /// The header's own length: 8, or 16 for a 64-bit size.
    header: u64,
    /// The four-character type.
    kind: [u8; 4],
}

impl Head {
    /// The content's first byte.
    fn content(&self) -> u64 {
        self.start.saturating_add(self.header)
    }

    /// The box's last byte.
    fn end(&self) -> Option<u64> {
        (self.size != u64::MAX).then(|| self.start.saturating_add(self.size))
    }
}

/// Read one box header, and refuse a size the file cannot hold.
fn read_box(source: &mut Source<'_>, offset: u64) -> Result<Head, MediaError> {
    let header = source.bytes::<8>(offset)?;
    let size32 = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    let kind = [header[4], header[5], header[6], header[7]];
    let (size, header_len) = match size32 {
        0 => (
            source
                .size
                .map(|total| total.saturating_sub(offset))
                .unwrap_or(u64::MAX),
            8,
        ),
        1 => (source.u64(offset + 8)?, 16),
        other => (u64::from(other), 8),
    };
    if size != u64::MAX && size < header_len {
        return Err(MediaError::Probe(format!(
            "the box '{}' is smaller than its header",
            tag(&kind)
        )));
    }
    if let Some(total) = source.size
        && size != u64::MAX
        && offset.saturating_add(size) > total
    {
        return Err(MediaError::Probe(format!(
            "the box '{}' claims {} bytes, and the file has {}",
            tag(&kind),
            size,
            total.saturating_sub(offset)
        )));
    }
    Ok(Head {
        start: offset,
        size,
        header: header_len,
        kind,
    })
}

/// A four-character type as text.
fn tag(kind: &[u8; 4]) -> String {
    kind.iter()
        .map(|byte| {
            if byte.is_ascii_graphic() {
                char::from(*byte)
            } else {
                '?'
            }
        })
        .collect()
}

/// Walk the top-level boxes until `moov`, jumping over `mdat` by its own size.
fn walk_top(source: &mut Source<'_>, report: &mut ProbeReport) -> Result<(), MediaError> {
    let mut offset = 0_u64;
    for _ in 0..MAX_TOP_BOXES {
        if source.budget_exhausted {
            return Ok(());
        }
        let head = read_box(source, offset)?;
        match &head.kind {
            b"ftyp" => read_ftyp(source, &head, report)?,
            b"moov" => {
                read_moov(source, &head, report)?;
                return Ok(());
            }
            _ => {}
        }
        let Some(end) = head.end() else {
            report.warnings.push(Warning::NoMoov);
            return Ok(());
        };
        if end <= offset {
            return Err(MediaError::Probe("a box does not advance the reader".to_owned()));
        }
        offset = end;
        if let Some(total) = source.size
            && offset >= total
        {
            report.warnings.push(Warning::NoMoov);
            return Ok(());
        }
    }
    report.warnings.push(Warning::NoMoov);
    Ok(())
}

/// The `ftyp` brand, which is what the container calls itself.
fn read_ftyp(source: &mut Source<'_>, head: &Head, report: &mut ProbeReport) -> Result<(), MediaError> {
    let content = head.content();
    let major = source.bytes::<4>(content)?;
    let brand = tag(&major);
    let label = match brand.as_str() {
        "isom" | "iso5" | "iso6" | "mp41" | "mp42" | "M4V " | "M4A " | "dash" => {
            format!("MP4 ({brand})")
        }
        "qt  " => "QuickTime".to_owned(),
        "avif" | "avis" => "AVIF".to_owned(),
        other => other.to_owned(),
    };
    report.container = Some(label);
    Ok(())
}

/// Walk a `moov`'s children.
fn read_moov(source: &mut Source<'_>, head: &Head, report: &mut ProbeReport) -> Result<(), MediaError> {
    let mut duration: Option<(u64, u64)> = None;
    let mut mehd: Option<(u64, u64)> = None;
    let mut offset = head.content();
    let mut end = head
        .end()
        .unwrap_or_else(|| head.start.saturating_add(MAX_MOOV_BYTES));
    if end.saturating_sub(offset) > MAX_MOOV_BYTES {
        end = offset.saturating_add(MAX_MOOV_BYTES);
        push(&mut report.warnings, Warning::Truncated);
    }
    let mut seen = 0_usize;
    while offset + 8 <= end && seen < 1024 {
        let child = read_box(source, offset)?;
        match &child.kind {
            b"mvhd" => duration = read_mvhd(source, &child)?,
            b"mvex" => mehd = read_mvex(source, &child)?,
            b"trak" => read_trak(source, &child, report)?,
            _ => {}
        }
        let Some(next) = child.end() else { break };
        if next <= offset {
            break;
        }
        offset = next;
        seen += 1;
    }
    let total = duration.or(mehd);
    if let Some((timescale, ticks)) = total
        && timescale > 0
        && ticks > 0
    {
        report.duration = Some(ticks as f64 / timescale as f64);
    }
    Ok(())
}

/// The movie header's timescale and duration.
fn read_mvhd(source: &mut Source<'_>, head: &Head) -> Result<Option<(u64, u64)>, MediaError> {
    let content = head.content();
    let version = source.bytes::<1>(content)?[0];
    if version == 1 {
        let timescale = u64::from(source.u32(content + 20)?);
        let duration = source.u64(content + 24)?;
        Ok((timescale > 0).then_some((timescale, duration)))
    } else {
        let timescale = u64::from(source.u32(content + 12)?);
        let duration = u64::from(source.u32(content + 16)?);
        Ok((timescale > 0).then_some((timescale, duration)))
    }
}

/// The fragment duration of a fragmented stream, when `mehd` declares one.
fn read_mvex(source: &mut Source<'_>, head: &Head) -> Result<Option<(u64, u64)>, MediaError> {
    let mut offset = head.content();
    let Some(end) = head.end() else {
        return Ok(None);
    };
    while offset + 8 <= end {
        let child = read_box(source, offset)?;
        if &child.kind == b"mehd" {
            let content = child.content();
            let version = source.bytes::<1>(content)?[0];
            let ticks = if version == 1 {
                source.u64(content + 4)?
            } else {
                u64::from(source.u32(content + 4)?)
            };
            return Ok((ticks > 0).then_some((1000, ticks)));
        }
        let Some(next) = child.end() else { break };
        if next <= offset {
            break;
        }
        offset = next;
    }
    Ok(None)
}

/// One track: its header, its media header and its sample entry.
fn read_trak(source: &mut Source<'_>, head: &Head, report: &mut ProbeReport) -> Result<(), MediaError> {
    let mut track = Track {
        kind: TrackKind::Other,
        codec: String::new(),
        width: None,
        height: None,
        encrypted: false,
    };
    let mut offset = head.content();
    let Some(end) = head.end() else {
        return Ok(());
    };
    let mut seen = 0_usize;
    while offset + 8 <= end && seen < 64 {
        let child = read_box(source, offset)?;
        match &child.kind {
            b"tkhd" => read_tkhd(source, &child, &mut track)?,
            b"mdia" => read_mdia(source, &child, &mut track)?,
            _ => {}
        }
        let Some(next) = child.end() else { break };
        if next <= offset {
            break;
        }
        offset = next;
        seen += 1;
    }
    if track.codec.is_empty() && track.kind == TrackKind::Other {
        return Ok(());
    }
    report.tracks.push(track);
    Ok(())
}

/// The track header's declared picture size.
fn read_tkhd(source: &mut Source<'_>, head: &Head, track: &mut Track) -> Result<(), MediaError> {
    let content = head.content();
    let version = source.bytes::<1>(content)?[0];
    let (width_at, height_at) = if version == 1 {
        (content + 88, content + 92)
    } else {
        (content + 76, content + 80)
    };
    if head.size >= (width_at - head.start) + 8 {
        let width = source.u32(width_at)? >> 16;
        let height = source.u32(height_at)? >> 16;
        if width > 0 && height > 0 {
            track.width = Some(width);
            track.height = Some(height);
        }
    }
    Ok(())
}

/// `mdia`: the media header, the handler and the sample table.
fn read_mdia(source: &mut Source<'_>, head: &Head, track: &mut Track) -> Result<(), MediaError> {
    let mut offset = head.content();
    let Some(end) = head.end() else {
        return Ok(());
    };
    let mut seen = 0_usize;
    while offset + 8 <= end && seen < 64 {
        let child = read_box(source, offset)?;
        match &child.kind {
            b"hdlr" => {
                let handler = source.bytes::<4>(child.content() + 8)?;
                track.kind = match &handler {
                    b"vide" => TrackKind::Video,
                    b"soun" => TrackKind::Audio,
                    b"subt" | b"sbtl" | b"text" | b"clcp" => TrackKind::Subtitle,
                    _ => TrackKind::Other,
                };
            }
            b"minf" => read_minf(source, &child, track)?,
            _ => {}
        }
        let Some(next) = child.end() else { break };
        if next <= offset {
            break;
        }
        offset = next;
        seen += 1;
    }
    Ok(())
}

/// `minf` → `stbl` → `stsd`: the sample entry says the codec and whether it is encrypted.
fn read_minf(source: &mut Source<'_>, head: &Head, track: &mut Track) -> Result<(), MediaError> {
    let mut offset = head.content();
    let Some(end) = head.end() else {
        return Ok(());
    };
    while offset + 8 <= end {
        let child = read_box(source, offset)?;
        if &child.kind == b"stbl" {
            read_stbl(source, &child, track)?;
            return Ok(());
        }
        let Some(next) = child.end() else { break };
        if next <= offset {
            break;
        }
        offset = next;
    }
    Ok(())
}

/// `stbl` → `stsd`.
fn read_stbl(source: &mut Source<'_>, head: &Head, track: &mut Track) -> Result<(), MediaError> {
    let mut offset = head.content();
    let Some(end) = head.end() else {
        return Ok(());
    };
    while offset + 8 <= end {
        let child = read_box(source, offset)?;
        if &child.kind == b"stsd" {
            read_stsd(source, &child, track)?;
            return Ok(());
        }
        let Some(next) = child.end() else { break };
        if next <= offset {
            break;
        }
        offset = next;
    }
    Ok(())
}

/// The first sample entry: `avc1`, `hvc1`, `mp4a`, `encv`, `enca`.
fn read_stsd(source: &mut Source<'_>, head: &Head, track: &mut Track) -> Result<(), MediaError> {
    let content = head.content();
    let count = source.u32(content + 4)?;
    if count == 0 {
        return Ok(());
    }
    let entry = content + 8;
    let _entry_size = source.u32(entry)?;
    let format = source.bytes::<4>(entry + 4)?;
    let codec = tag(&format);
    track.encrypted = matches!(format, [b'e', b'n', b'c', _]);
    track.codec = codec;
    Ok(())
}

/// Add a warning once.
fn push(warnings: &mut Vec<Warning>, warning: Warning) {
    if !warnings.contains(&warning) {
        warnings.push(warning);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn be32(value: u32) -> [u8; 4] {
        value.to_be_bytes()
    }

    fn be64(value: u64) -> [u8; 8] {
        value.to_be_bytes()
    }

    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + body.len());
        out.extend_from_slice(&be32((8 + body.len()) as u32));
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn mvhd(timescale: u32, duration: u32) -> Vec<u8> {
        let mut body = vec![0_u8; 20];
        body[12..16].copy_from_slice(&be32(timescale));
        body[16..20].copy_from_slice(&be32(duration));
        atom(b"mvhd", &body)
    }

    fn tkhd(width: u32, height: u32) -> Vec<u8> {
        let mut body = vec![0_u8; 84];
        body[76..80].copy_from_slice(&be32(width << 16));
        body[80..84].copy_from_slice(&be32(height << 16));
        atom(b"tkhd", &body)
    }

    fn mdhd(timescale: u32, duration: u32) -> Vec<u8> {
        let mut body = vec![0_u8; 20];
        body[12..16].copy_from_slice(&be32(timescale));
        body[16..20].copy_from_slice(&be32(duration));
        atom(b"mdhd", &body)
    }

    fn hdlr(handler: &[u8; 4]) -> Vec<u8> {
        let mut body = vec![0_u8; 24];
        body[8..12].copy_from_slice(handler);
        atom(b"hdlr", &body)
    }

    fn stsd(format: &[u8; 4]) -> Vec<u8> {
        let entry = atom(format, &[0_u8; 32]);
        let mut body = vec![0_u8; 4];
        body.extend_from_slice(&be32(1));
        body.extend_from_slice(&entry);
        atom(b"stsd", &body)
    }

    /// The three top-level atoms of a video file.
    fn video_parts(mdat_len: usize, format: &[u8; 4]) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let stbl = atom(b"stbl", &stsd(format));
        let minf = atom(b"minf", &stbl);
        let media = [mdhd(90_000, 5_850_000), hdlr(b"vide")].concat();
        let mdia = atom(b"mdia", &[media, minf].concat());
        let trak = atom(b"trak", &[tkhd(1920, 1080), mdia].concat());
        let moov = atom(b"moov", &[mvhd(1000, 65_000), trak].concat());
        let ftyp = atom(b"ftyp", b"isomisommp42");
        let mdat = atom(b"mdat", &vec![0_u8; mdat_len]);
        (ftyp, mdat, moov)
    }

    /// A file whose `moov` follows a large `mdat`: what a writer without faststart produces.
    fn video_file(mdat_len: usize, format: &[u8; 4]) -> Vec<u8> {
        let (ftyp, mdat, moov) = video_parts(mdat_len, format);
        [ftyp, mdat, moov].concat()
    }

    /// A file whose `moov` is before `mdat`: the faststart case.
    fn video_file_front(mdat_len: usize, format: &[u8; 4]) -> Vec<u8> {
        let (ftyp, mdat, moov) = video_parts(mdat_len, format);
        [ftyp, moov, mdat].concat()
    }

    /// A transport that answers ranges over one in-memory file, and counts them.
    struct Server {
        url: String,
        data: Vec<u8>,
        content_type: String,
        honour_range: bool,
        say_length: bool,
        ranges: Mutex<Vec<(u64, u64)>>,
    }

    impl Server {
        fn new(url: &str, data: Vec<u8>, content_type: &str) -> Self {
            Self {
                url: url.to_owned(),
                data,
                content_type: content_type.to_owned(),
                honour_range: true,
                say_length: true,
                ranges: Mutex::new(Vec::new()),
            }
        }

        fn ignoring_range(mut self) -> Self {
            self.honour_range = false;
            self
        }

        fn quiet_about_length(mut self) -> Self {
            self.say_length = false;
            self
        }

        fn requested(&self) -> u64 {
            self.ranges
                .lock()
                .map(|ranges| ranges.iter().map(|(start, end)| end - start + 1).sum())
                .unwrap_or(0)
        }

        fn count(&self) -> usize {
            self.ranges.lock().map(|ranges| ranges.len()).unwrap_or(0)
        }
    }

    impl Fetch for Server {
        fn get(
            &self,
            url: &Url,
            headers: &[(&str, &str)],
            _cancel: &AtomicBool,
        ) -> Result<crate::fetch::Response, crate::fetch::FetchError> {
            if url.as_str() != self.url {
                return Err(crate::fetch::FetchError::Status {
                    url: url.to_string(),
                    status: 404,
                });
            }
            let range = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("range"))
                .and_then(|(_, value)| value.strip_prefix("bytes="))
                .and_then(|value| value.split_once('-'));
            let (status, body, extra) = match range {
                Some((start, end)) if self.honour_range => {
                    let start: u64 = start.parse().unwrap_or(0);
                    let end: u64 = end.parse().unwrap_or(u64::MAX);
                    let end = end.min(self.data.len().saturating_sub(1) as u64);
                    let start = start.min(self.data.len() as u64);
                    if let Ok(mut ranges) = self.ranges.lock() {
                        ranges.push((start, end));
                    }
                    let slice = self
                        .data
                        .get(start as usize..=(end as usize).min(self.data.len().saturating_sub(1)))
                        .unwrap_or_default()
                        .to_vec();
                    let headers = if self.say_length {
                        vec![
                            ("content-type".to_owned(), self.content_type.clone()),
                            (
                                "content-range".to_owned(),
                                format!("bytes {start}-{end}/{}", self.data.len()),
                            ),
                        ]
                    } else {
                        vec![("content-type".to_owned(), self.content_type.clone())]
                    };
                    (206, slice, headers)
                }
                _ => {
                    if let Ok(mut ranges) = self.ranges.lock() {
                        ranges.push((0, self.data.len().saturating_sub(1) as u64));
                    }
                    let mut headers = vec![("content-type".to_owned(), self.content_type.clone())];
                    if self.say_length {
                        headers.push(("content-length".to_owned(), self.data.len().to_string()));
                    }
                    (200, self.data.clone(), headers)
                }
            };
            Ok(crate::fetch::Response {
                url: url.clone(),
                status,
                headers: extra,
                body: Box::new(std::io::Cursor::new(body)),
            })
        }
    }

    fn settings() -> ProbeSettings {
        ProbeSettings::default()
    }

    fn probe(server: &Server) -> Result<ProbeReport, MediaError> {
        super::probe(server, &server.url, &AtomicBool::new(false), &settings())
    }

    #[test]
    fn the_container_names_its_tracks_and_duration() {
        let server = Server::new(
            "https://example.com/a.mp4",
            video_file_front(0, b"avc1"),
            "video/mp4",
        );
        let report = probe(&server).expect("a report");
        assert_eq!(report.kind, MediaKind::IsoBmff);
        assert_eq!(report.container.as_deref(), Some("MP4 (isom)"));
        assert_eq!(report.tracks.len(), 1);
        assert_eq!(report.tracks[0].kind, TrackKind::Video);
        assert_eq!(report.tracks[0].codec, "avc1");
        assert_eq!(report.tracks[0].width, Some(1920));
        assert_eq!(report.duration, Some(65.0));
        assert_eq!(report.size, Some(server.data.len() as u64));
    }

    #[test]
    fn a_moov_after_a_large_mdat_is_reached_without_reading_the_mdat() {
        let file = video_file(2 * 1024 * 1024, b"avc1");
        let total = file.len() as u64;
        let server = Server::new("https://example.com/big.mp4", file, "video/mp4");
        let report = probe(&server).expect("a report");
        assert_eq!(report.duration, Some(65.0));
        assert!(
            server.requested() < total / 4,
            "the walk asked for {} of {total} bytes",
            server.requested()
        );
        assert!(server.count() <= 4, "one window and one for the moov");
    }

    #[test]
    fn a_box_larger_than_the_file_is_refused() {
        let mut file = Vec::new();
        file.extend_from_slice(&atom(b"ftyp", b"isomisom"));
        // A 64-bit size of 40 GiB, which the file cannot hold.
        let mut huge = Vec::new();
        huge.extend_from_slice(&be32(1));
        huge.extend_from_slice(b"mdat");
        huge.extend_from_slice(&be64(40 * 1024 * 1024 * 1024));
        file.extend_from_slice(&huge);
        let server = Server::new("https://example.com/huge.mp4", file, "video/mp4");
        let error = probe(&server).expect_err("a refusal");
        assert!(
            error.to_string().contains("larger than the file") || error.to_string().contains("claims"),
            "{error}"
        );
    }

    #[test]
    fn a_truncated_moov_is_an_error_not_a_panic() {
        let mut file = Vec::new();
        file.extend_from_slice(&atom(b"ftyp", b"isomisom"));
        let mut moov = Vec::new();
        moov.extend_from_slice(&be32(500));
        moov.extend_from_slice(b"moov");
        moov.extend_from_slice(&[0_u8; 16]);
        file.extend_from_slice(&moov);
        let server = Server::new("https://example.com/broken.mp4", file, "video/mp4");
        let error = probe(&server).expect_err("a refusal");
        assert!(!error.to_string().is_empty());
    }

    #[test]
    fn an_encrypted_sample_entry_is_drm() {
        let file = video_file(0, b"encv");
        let server = Server::new("https://example.com/drm.mp4", file, "video/mp4");
        let report = probe(&server).expect("a report");
        assert!(report.tracks.iter().any(|track| track.encrypted));
        assert!(report.warnings.contains(&Warning::Drm));
        assert!(report.refuses_download());
    }

    #[test]
    fn a_size_the_server_did_not_say_is_none_and_the_card_says_so() {
        let file = video_file(0, b"avc1");
        let server = Server::new("https://example.com/a.mp4", file, "video/mp4").quiet_about_length();
        let report = probe(&server).expect("a report");
        assert_eq!(report.size, None);
        assert!(report.warnings.contains(&Warning::SizeUnknown));
    }

    #[test]
    fn a_server_that_ignores_range_is_still_read_only_for_a_window() {
        let file = video_file(0, b"avc1");
        let server = Server::new("https://example.com/a.mp4", file, "video/mp4").ignoring_range();
        let report = probe(&server).expect("a report");
        assert_eq!(report.duration, Some(65.0));
        assert_eq!(server.count(), 1, "one request, and the reader stopped");
    }

    #[test]
    fn the_probe_stops_at_its_budget() {
        let mut file = Vec::new();
        file.extend_from_slice(&atom(b"ftyp", b"isomisom"));
        for _ in 0..64 {
            file.extend_from_slice(&atom(b"free", &[0_u8; 4096]));
        }
        let server = Server::new("https://example.com/boxes.mp4", file, "video/mp4");
        let report = super::probe(
            &server,
            &server.url,
            &AtomicBool::new(false),
            &ProbeSettings {
                max_requests: 3,
                window: 1024,
            },
        )
        .expect("a partial report");
        assert!(report.warnings.contains(&Warning::BudgetExhausted));
        assert!(server.count() <= 3);
    }

    #[test]
    fn an_hls_master_lists_its_variants_and_leaves_the_size_unknown() {
        let master = b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2400000,RESOLUTION=1920x1080\nhigh.m3u8\n".to_vec();
        let server = Server::new(
            "https://example.com/master.m3u8",
            master,
            "application/vnd.apple.mpegurl",
        );
        let report = probe(&server).expect("a report");
        assert_eq!(report.kind, MediaKind::Hls);
        assert_eq!(report.variants.len(), 2);
        assert_eq!(report.variants[1].resolution, Some((1920, 1080)));
        assert_eq!(report.size, None);
        assert!(report.warnings.contains(&Warning::SizeUnknown));
    }

    #[test]
    fn an_hls_media_playlist_reports_the_duration_it_declares() {
        let media = b"#EXTM3U\n#EXTINF:10,\na.ts\n#EXTINF:10,\nb.ts\n#EXT-X-ENDLIST\n".to_vec();
        let server = Server::new(
            "https://example.com/live.m3u8",
            media,
            "application/vnd.apple.mpegurl",
        );
        let report = probe(&server).expect("a report");
        assert_eq!(report.kind, MediaKind::Hls);
        assert_eq!(report.duration, Some(20.0));
    }

    #[test]
    fn an_encrypted_playlist_is_reported_and_refused() {
        let media = b"#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n#EXTINF:10,\na.ts\n".to_vec();
        let server = Server::new(
            "https://example.com/drm.m3u8",
            media,
            "application/vnd.apple.mpegurl",
        );
        let report = probe(&server).expect("a report");
        assert!(report.warnings.contains(&Warning::Drm));
        assert!(report.refuses_download());
    }

    #[test]
    fn a_clock_is_a_length_a_person_reads() {
        assert_eq!(clock(5.0), "0:05");
        assert_eq!(clock(65.0), "1:05");
        assert_eq!(clock(3725.0), "1:02:05");
        assert_eq!(clock(-3.0), "0:00");
    }
}
