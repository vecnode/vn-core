//! The downloader and the link inspector, over the suite's strict fetch.
//!
//! Everything about *what* a link contains — the HTML player scan, the HLS playlist, the
//! ISO-BMFF box walk, the naming rules and the caps — is `vn-media`'s. What the socket may
//! reach is `vn_net::fetch::Strict`'s: loopback, private, link-local and reserved addresses
//! are refused, a redirect is re-checked, and the connection is pinned to the address that
//! was checked. This module is the join between the two, and the page's shape of the answer.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use vn_media::{Fetch, ProbeSettings, Settings};
use vn_net::fetch::Strict;

use crate::domain::state::MediaReport;

/// The one transport a pasted link is fetched with.
fn client() -> Strict {
    Strict::new(format!("vn-core-demo/{}", env!("CARGO_PKG_VERSION")))
}

/// Download the media a URL points at into `out_dir`.
///
/// The URL may be a direct media file, an HLS playlist, or an HTML page with one video or
/// audio element. Redirects are followed only to another public address.
///
/// # Errors
///
/// The URL is not http(s), the host is not public, the page names no media file, the playlist
/// is encrypted, the transfer fails, or the output cannot be written.
pub fn download(
    url: &str,
    out_dir: &Path,
    variant: Option<usize>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> anyhow::Result<PathBuf> {
    let settings = Settings {
        variant,
        ..Settings::default()
    };
    let downloaded = vn_media::download(&client(), url, out_dir, &settings, cancel, progress)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    Ok(downloaded.path)
}

/// Inspect a link without downloading it.
///
/// The report is the media crate's; the transport rules are the strict fetch's, so a probe
/// cannot reach an address the downloader would refuse. The page's own shape is
/// [`MediaReport`], mapped here so the interface never depends on the engine's types.
///
/// # Errors
///
/// The URL is not http(s), the host is not public, the page names no media, or the container
/// cannot be read.
pub fn probe(url: &str, cancel: &AtomicBool) -> anyhow::Result<MediaReport> {
    let report = vn_media::probe(&client(), url, cancel, &ProbeSettings::default())
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    Ok(MediaReport {
        host: report.url.host_str().map_or_else(
            || report.url.as_str().to_owned(),
            |host| {
                report
                    .url
                    .port()
                    .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"))
            },
        ),
        container: report.container.clone().unwrap_or_else(|| "—".to_owned()),
        size: report.size,
        duration: report.duration.map(vn_media::probe::clock),
        tracks: report
            .tracks
            .iter()
            .map(|track| {
                let kind = match track.kind {
                    vn_media::TrackKind::Video => "video",
                    vn_media::TrackKind::Audio => "audio",
                    vn_media::TrackKind::Subtitle => "subtitles",
                    vn_media::TrackKind::Other => "other",
                };
                let mut line = format!("{kind} · {}", track.codec);
                if let (Some(width), Some(height)) = (track.width, track.height) {
                    line.push_str(&format!(" · {width}×{height}"));
                }
                if track.encrypted {
                    line.push_str(" · encrypted");
                }
                line
            })
            .collect(),
        variants: report.variants.iter().map(vn_media::Variant::summary).collect(),
        warnings: report.warnings.iter().map(ToString::to_string).collect(),
        refused: report.refuses_download(),
    })
}

/// A small text answer, such as GitHub's JSON.
///
/// The strict fetch is used so the same address policy applies to a listing as to a download;
/// the body is read whole because a listing is a document, not a stream.
///
/// # Errors
///
/// The URL is not http(s), the host is not public, the answer is not UTF-8, or the transfer
/// fails.
pub fn get_text(url: &str, headers: &[(&str, &str)], cancel: &AtomicBool) -> anyhow::Result<String> {
    let parsed = url::Url::parse(url).map_err(|error| anyhow::anyhow!("not a URL: {url} ({error})"))?;
    let mut response = client()
        .get(&parsed, headers, cancel)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut response.body, &mut body)
        .map_err(|error| anyhow::anyhow!("could not read the answer: {error}"))?;
    String::from_utf8(body).map_err(|error| anyhow::anyhow!("the answer is not UTF-8: {error}"))
}
