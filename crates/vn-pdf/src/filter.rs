//! `FlateDecode`, with a hard limit on what one stream may become.
//!
//! The finance parser this crate grew out of called `decompress_to_vec_zlib` with no
//! limit, so a few kilobytes of input could become gigabytes of output: a decompression
//! bomb. `miniz_oxide` offers the bounded form of the same function, and the bounded form
//! is the one this crate uses — everywhere, without exception.

use miniz_oxide::inflate::TINFLStatus;

/// Why a stream did not inflate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InflateError {
    /// The output would have been larger than the limit, so it was stopped.
    TooLarge,
    /// The bytes are not a zlib or raw-deflate stream.
    Invalid,
}

/// Inflate `data`, refusing to produce more than `limit` bytes.
///
/// A zlib stream and a raw-deflate stream are both accepted, because generators disagree
/// about which one `/FlateDecode` means. Trailing end-of-line bytes are tolerated.
pub(crate) fn inflate(data: &[u8], limit: usize) -> Result<Vec<u8>, InflateError> {
    if limit == 0 {
        return Err(InflateError::TooLarge);
    }
    let trimmed = trim_trailing_eol(data);
    for candidate in [data, trimmed] {
        // `HasMoreOutput` is the bounded inflater saying "the limit was reached", which is
        // the one error worth reporting as a limit rather than as corruption.
        match miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(candidate, limit) {
            Ok(bytes) => return Ok(bytes),
            Err(error) if error.status == TINFLStatus::HasMoreOutput => {
                return Err(InflateError::TooLarge);
            }
            Err(_) => {}
        }
        match miniz_oxide::inflate::decompress_to_vec_with_limit(candidate, limit) {
            Ok(bytes) => return Ok(bytes),
            Err(error) if error.status == TINFLStatus::HasMoreOutput => {
                return Err(InflateError::TooLarge);
            }
            Err(_) => {}
        }
    }
    Err(InflateError::Invalid)
}

fn trim_trailing_eol(bytes: &[u8]) -> &[u8] {
    let mut end = bytes.len();
    while end > 0 && matches!(bytes[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    &bytes[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_compressed_stream_round_trips() {
        let original = b"BT /F1 12 Tf (hello) Tj ET";
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(original, 6);
        assert_eq!(inflate(&compressed, 1024).unwrap(), original);
    }

    #[test]
    fn a_trailing_newline_is_tolerated() {
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(b"content", 6);
        let mut with_eol = compressed.clone();
        with_eol.push(b'\n');
        assert_eq!(inflate(&with_eol, 1024).unwrap(), b"content");
    }

    #[test]
    fn a_bomb_hits_the_limit_instead_of_the_disk() {
        let zeros = vec![0_u8; 1024 * 1024];
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&zeros, 9);
        assert!(compressed.len() < 4096, "the bomb is small on the wire");
        assert_eq!(inflate(&compressed, 4096), Err(InflateError::TooLarge));
    }

    #[test]
    fn bytes_that_are_not_a_stream_are_refused() {
        assert_eq!(
            inflate(b"not compressed at all", 1024),
            Err(InflateError::Invalid)
        );
    }

    #[test]
    fn a_zero_limit_refuses_before_inflating() {
        assert_eq!(inflate(b"anything", 0), Err(InflateError::TooLarge));
    }
}
