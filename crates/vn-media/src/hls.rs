//! An HLS playlist, read as far as a download or an inspection needs.
//!
//! HLS is a line format: a tag applies to the URI line that follows it. `EXT-X-STREAM-INF`
//! opens a variant, `EXTINF` opens a segment, `EXT-X-KEY` changes the encryption in force,
//! `EXT-X-MAP` names an initialisation segment, and `EXT-X-BYTERANGE` says the URI names a
//! slice of one file. Reading those five and ignoring the rest is deliberate: a parser that
//! interprets every tag would be a parser of a format nobody here reviews, and the tags it
//! ignores cannot change what a download does.
//!
//! Two features are read only to be refused. An encrypted stream is not decrypted — this
//! suite has no key handling and no DRM — and a playlist whose segments are byte ranges of
//! one resource is not reassembled; both are reported before a byte is written.

use crate::error::HlsError;

/// One variant of a master playlist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    /// The advertised peak bandwidth, in bits per second; zero when it did not say.
    pub bandwidth: u64,
    /// The advertised average bandwidth, when it said.
    pub average_bandwidth: Option<u64>,
    /// The frame size, when the playlist names one.
    pub resolution: Option<(u32, u32)>,
    /// The codec list, exactly as the playlist wrote it.
    pub codecs: Option<String>,
    /// The playlist this variant names.
    pub uri: String,
}

impl Variant {
    /// What a person reads on the card: `1920×1080 · 2.4 Mbps · avc1`.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some((width, height)) = self.resolution {
            parts.push(format!("{width}×{height}"));
        }
        if self.bandwidth > 0 {
            parts.push(format!("{:.1} Mbps", self.bandwidth as f64 / 1_000_000.0));
        }
        if let Some(codecs) = &self.codecs {
            parts.push(codecs.clone());
        }
        parts.join(" · ")
    }
}

/// One media segment.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// The address the playlist names, relative to the playlist.
    pub uri: String,
    /// The initialisation segment in force, when an `EXT-X-MAP` named one.
    pub map: Option<String>,
    /// The segment's declared duration, in seconds.
    pub duration: Option<f64>,
    /// Whether the segment is a byte range of a larger resource.
    pub byte_range: bool,
    /// Whether a key other than `NONE` is in force.
    pub encrypted: bool,
}

/// A playlist: variants for a master, segments for a media playlist.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Playlist {
    /// The variants a master playlist names; empty for a media playlist.
    pub variants: Vec<Variant>,
    /// The segments a media playlist names; empty for a master playlist.
    pub segments: Vec<Segment>,
    /// Whether any `EXT-X-KEY` names a real encryption method.
    pub encrypted: bool,
    /// Whether any `EXT-X-BYTERANGE` appears.
    pub byte_ranges: bool,
    /// Whether `EXT-X-ENDLIST` says the stream is complete.
    pub end_list: bool,
}

impl Playlist {
    /// Whether this is a master playlist.
    #[must_use]
    pub fn is_master(&self) -> bool {
        !self.variants.is_empty()
    }

    /// The variant with the most bandwidth, which is what a download takes without a choice.
    #[must_use]
    pub fn best(&self) -> Option<&Variant> {
        self.variants
            .iter()
            .max_by_key(|variant| (variant.bandwidth, variant.average_bandwidth.unwrap_or(0)))
    }

    /// The total of the declared segment durations, when every segment declared one.
    #[must_use]
    pub fn duration(&self) -> Option<f64> {
        if self.segments.is_empty() || self.segments.iter().any(|segment| segment.duration.is_none()) {
            return None;
        }
        Some(self.segments.iter().filter_map(|segment| segment.duration).sum())
    }
}

/// Read the tags of a playlist.
///
/// # Errors
///
/// The bytes are not UTF-8, the first line is not `#EXTM3U`, or a playlist that should name
/// a variant or a segment names none.
pub fn parse(body: &[u8]) -> Result<Playlist, HlsError> {
    let text = std::str::from_utf8(body).map_err(|_| HlsError::NotUtf8)?;
    let mut lines = text.lines().map(str::trim);
    if lines.next() != Some("#EXTM3U") {
        return Err(HlsError::NoHeader);
    }
    let mut playlist = Playlist::default();
    let mut pending_bandwidth: Option<u64> = None;
    let mut pending_average: Option<u64> = None;
    let mut pending_resolution: Option<(u32, u32)> = None;
    let mut pending_codecs: Option<String> = None;
    let mut pending_duration: Option<f64> = None;
    let mut map: Option<String> = None;
    let mut encrypted = false;
    let mut byte_range = false;
    let mut saw_stream_inf = false;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some(attributes) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            saw_stream_inf = true;
            pending_bandwidth = Some(
                attribute(attributes, "BANDWIDTH")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(0),
            );
            pending_average = attribute(attributes, "AVERAGE-BANDWIDTH").and_then(|value| value.parse().ok());
            pending_resolution = attribute(attributes, "RESOLUTION").and_then(|value| {
                let (width, height) = value.split_once(['x', 'X'])?;
                Some((width.parse().ok()?, height.parse().ok()?))
            });
            pending_codecs = attribute(attributes, "CODECS");
        } else if let Some(attributes) = line.strip_prefix("#EXT-X-KEY:") {
            if !attribute(attributes, "METHOD").is_some_and(|method| method.eq_ignore_ascii_case("NONE")) {
                encrypted = true;
            }
        } else if let Some(range) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            playlist.byte_ranges = true;
            byte_range = !range.trim().is_empty();
        } else if let Some(attributes) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri) = attribute(attributes, "URI") {
                map = Some(uri);
            }
        } else if let Some(value) = line.strip_prefix("#EXTINF:") {
            pending_duration = value
                .split(',')
                .next()
                .and_then(|seconds| seconds.trim().parse().ok());
        } else if line == "#EXT-X-ENDLIST" {
            playlist.end_list = true;
        } else if line.starts_with('#') {
            continue;
        } else if let Some(bandwidth) = pending_bandwidth.take() {
            playlist.variants.push(Variant {
                bandwidth,
                average_bandwidth: pending_average.take(),
                resolution: pending_resolution.take(),
                codecs: pending_codecs.take(),
                uri: line.to_owned(),
            });
        } else {
            playlist.segments.push(Segment {
                uri: line.to_owned(),
                map: map.clone(),
                duration: pending_duration.take(),
                byte_range,
                encrypted,
            });
        }
    }
    playlist.encrypted = encrypted;
    if playlist.variants.is_empty() && playlist.segments.is_empty() {
        return Err(if saw_stream_inf {
            HlsError::NoVariant
        } else {
            HlsError::NoSegments
        });
    }
    Ok(playlist)
}

/// One `KEY=VALUE` attribute of an HLS tag, with its quotes removed.
fn attribute(list: &str, key: &str) -> Option<String> {
    let bytes = list.as_bytes();
    let mut start = 0;
    let mut quoted = false;
    for index in 0..=bytes.len() {
        let byte = if index == bytes.len() { b',' } else { bytes[index] };
        if byte == b'"' {
            quoted = !quoted;
        }
        if byte == b',' && !quoted {
            let part = &list[start..index.min(list.len())];
            if let Some((name, value)) = part.split_once('=')
                && name.trim().eq_ignore_ascii_case(key)
            {
                let value = value.trim();
                let value = value
                    .strip_prefix('"')
                    .and_then(|value| value.strip_suffix('"'))
                    .unwrap_or(value);
                return Some(value.to_owned());
            }
            start = index + 1;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: &[u8] = b"#EXTM3U\n\
        #EXT-X-STREAM-INF:BANDWIDTH=800000,AVERAGE-BANDWIDTH=700000,RESOLUTION=640x360,CODECS=\"avc1.4d401e,mp4a.40.2\"\n\
        low.m3u8\n\
        #EXT-X-STREAM-INF:BANDWIDTH=2400000,RESOLUTION=1920x1080,CODECS=\"avc1.640028,mp4a.40.2\"\n\
        high.m3u8\n";

    #[test]
    fn a_master_playlist_is_read_for_its_variants() {
        let playlist = parse(MASTER).expect("a master playlist");
        assert!(playlist.is_master());
        assert_eq!(playlist.variants.len(), 2);
        assert_eq!(playlist.variants[0].bandwidth, 800_000);
        assert_eq!(playlist.variants[0].resolution, Some((640, 360)));
        assert_eq!(
            playlist.variants[0].codecs.as_deref(),
            Some("avc1.4d401e,mp4a.40.2"),
            "a quoted attribute carries a comma"
        );
        assert_eq!(
            playlist.best().map(|variant| variant.uri.as_str()),
            Some("high.m3u8")
        );
        assert_eq!(
            playlist.best().map(Variant::summary),
            Some("1920×1080 · 2.4 Mbps · avc1.640028,mp4a.40.2".to_owned())
        );
    }

    #[test]
    fn a_media_playlist_is_read_for_its_segments() {
        let body = b"#EXTM3U\r\n#EXT-X-MAP:URI=\"init.mp4\"\r\n#EXTINF:10.5,\r\nseg1.m4s\r\n#EXTINF:9.5,\r\nseg2.m4s\r\n#EXT-X-ENDLIST\r\n";
        let playlist = parse(body).expect("a media playlist");
        assert!(!playlist.is_master());
        assert_eq!(playlist.segments.len(), 2);
        assert_eq!(playlist.segments[0].map.as_deref(), Some("init.mp4"));
        assert_eq!(playlist.segments[0].duration, Some(10.5));
        assert_eq!(playlist.duration(), Some(20.0));
        assert!(playlist.end_list);
        assert!(!playlist.encrypted);
    }

    #[test]
    fn an_attribute_is_found_past_a_quoted_comma() {
        assert_eq!(
            attribute("METHOD=AES-128,URI=\"key.bin\"", "METHOD").as_deref(),
            Some("AES-128")
        );
        assert_eq!(
            attribute("CODECS=\"a,b\",BANDWIDTH=1", "CODECS").as_deref(),
            Some("a,b")
        );
        assert_eq!(
            attribute("METHOD=AES-128,URI=\"key.bin\"", "URI").as_deref(),
            Some("key.bin")
        );
    }

    #[test]
    fn an_encrypted_playlist_is_flagged() {
        let key = b"#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n#EXTINF:10,\nseg.ts\n";
        assert!(parse(key).expect("a playlist").encrypted);
        let none = b"#EXTM3U\n#EXT-X-KEY:METHOD=NONE\n#EXTINF:10,\nseg.ts\n";
        assert!(!parse(none).expect("a playlist").encrypted);
    }

    #[test]
    fn a_playlist_with_byte_ranges_is_flagged() {
        let body = b"#EXTM3U\n#EXT-X-BYTERANGE:1000@0\n#EXTINF:10,\nseg.ts\n";
        let playlist = parse(body).expect("a playlist");
        assert!(playlist.byte_ranges);
        assert!(playlist.segments[0].byte_range);
    }

    #[test]
    fn a_playlist_without_its_header_is_refused() {
        assert_eq!(parse(b"#EXTINF:10,\nseg.ts\n"), Err(HlsError::NoHeader));
    }

    #[test]
    fn a_duration_that_is_not_declared_is_not_invented() {
        let body = b"#EXTM3U\nseg1.ts\nseg2.ts\n";
        assert_eq!(parse(body).expect("a playlist").duration(), None);
    }
}
