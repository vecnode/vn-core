//! The `cargo-fuzz` target for `vn-pdf`.
//!
//! Run it with a nightly toolchain:
//!
//! ```text
//! cargo +nightly fuzz run load
//! ```
//!
//! The gate does not run this: `cargo xtask ci` runs the deterministic mutation harness in
//! `crates/vn-pdf/tests/fuzz.rs`, which needs no nightly and no libFuzzer. This target is
//! the deeper tool for a person with a spare core.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // The file budget is checked first inside `load`, but a fuzzer should not hand it a
    // gigabyte to reject; the cap keeps a corpus entry meaningful.
    if data.len() > 1024 * 1024 {
        return;
    }
    let limits = vn_pdf::Limits {
        max_inflate_bytes: 4 * 1024 * 1024,
        ..vn_pdf::Limits::default()
    };
    let _ = vn_pdf::load(data, &limits);
});
