#![no_main]
//! A hostile PDF: the fuzzer owns the bytes, the crate owns the budgets.

use libfuzzer_sys::fuzz_target;
use vn_pdf::Limits;

fuzz_target!(|data: &[u8]| {
    // Small budgets on purpose: a mutation must not be able to ask the fuzzer to inflate a
    // gigabyte, which would make the run a memory test rather than a parser test.
    let limits = Limits {
        max_file_bytes: 1 << 20,
        max_inflate_bytes: 4 << 20,
        ..Limits::default()
    };
    let _ = vn_pdf::load(data, &limits);
});
