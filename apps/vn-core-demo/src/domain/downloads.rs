//! What counts as a download the media downloader produced.

/// The extensions the downloader writes.
pub const MEDIA_EXTENSIONS: [&str; 8] = ["mp3", "wav", "mp4", "m4a", "webm", "opus", "flac", "ogg"];

/// The lowercase extension of a filename.
#[must_use]
pub fn extension_of(name: &str) -> String {
    name.rsplit_once('.')
        .map_or_else(String::new, |(_, extension)| extension.to_ascii_lowercase())
}

/// Whether a filename is one of the downloader's outputs.
#[must_use]
pub fn is_media(name: &str) -> bool {
    let extension = extension_of(name);
    MEDIA_EXTENSIONS.contains(&extension.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_downloader_outputs_are_media() {
        assert!(is_media("track.mp3"));
        assert!(is_media("Track.MP4"));
        assert!(!is_media("track.tex"));
        assert!(!is_media("no-extension"));
    }
}
