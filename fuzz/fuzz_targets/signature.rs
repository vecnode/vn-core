#![no_main]
//! A hostile `.ndb` library: every line is a small grammar, and the fuzzer mutates all of
//! them at once. The crate keeps the good lines and reports the bad ones.

use libfuzzer_sys::fuzz_target;
use vn_core::report::Problems;
use vn_signature::Limits;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut problems = Problems::new(16);
    let _ = vn_signature::parse_library(&text, &Limits::default(), &mut problems);
});
