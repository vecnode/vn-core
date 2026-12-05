#![no_main]
//! A hostile executable header: the reader is bounded, and the fuzzer looks for the byte
//! sequence that makes it misread a length.

use libfuzzer_sys::fuzz_target;
use vn_binary::Limits;

fuzz_target!(|data: &[u8]| {
    let _ = vn_binary::read(data, &Limits::default());
});
