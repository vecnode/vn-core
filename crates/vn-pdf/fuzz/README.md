# Fuzzing `vn-pdf`

The gate runs a deterministic mutation harness (`crates/vn-pdf/tests/fuzz.rs`): a fixed PRNG
mutates a synthetic seed corpus and every input must be refused with a typed error or come
back as a document that respects its `Limits`. That runs on stable, in milliseconds, on every
`cargo xtask ci`.

This directory is the deeper tool, for a person with a nightly toolchain and a spare core:

```sh
cargo install cargo-fuzz
cargo +nightly fuzz run load
```

Notes:

- **The corpus is not committed.** A real invoice is somebody's data, and this repository
  does not take user data. Point the fuzzer at PDFs you have the right to use, or start from
  the mutated seeds the harness already covers.
- **Every input goes through the same `Limits`.** A finding is a panic, a hang past the
  budgets, or a document that violates the limits it was read with — not "it looked odd".
- `target/`, `corpus/` and `artifacts/` are ignored; a crash artefact is worth keeping in a
  private note until it is fixed and reduced to a test in the harness.
