# Third-party notices

`vn-core` is under the GNU Affero General Public License v3.0 or later. It uses the
following third-party work. The list covers the direct dependencies at 0.1.0; the full
transitive set is pinned in `Cargo.lock`, and `deny.toml` is the licence allow-list a
`cargo deny check` would apply (the tool is not required to build or run the suite).

`vn-core` itself has **no dependencies**: the logger, the folder policy and the format
helpers that would otherwise be third-party crates are implemented in `vn-platform` on the
standard library, so an application that only needs the vocabulary inherits nothing.

## Rust crates

| Crate | Licence | Used for |
| --- | --- | --- |
| `egui` | MIT OR Apache-2.0 | the immediate-mode interface |
| `eframe` | MIT OR Apache-2.0 | the window and event loop |
| `winit` (transitive) | MIT OR Apache-2.0 | the platform window |
| `wgpu` (transitive) | MIT OR Apache-2.0 | the GPU renderer |
| `naga` (transitive) | MIT OR Apache-2.0 | shader translation for wgpu |
| `serde` | MIT OR Apache-2.0 | serialisation |
| `serde_json` | MIT OR Apache-2.0 | the JSON files (preferences, cache) |
| `log` | MIT OR Apache-2.0 | the logging facade |
| `fs4` | MIT OR Apache-2.0 | the advisory file lock |
| `sha2` | MIT OR Apache-2.0 | SHA-256 |
| `object` | Apache-2.0 OR MIT | reading PE, ELF and Mach-O headers (`vn-binary`) |
| `command-group` | MIT OR Apache-2.0 | process groups / job objects |
| `sysinfo` | MIT | the machine snapshot in `vn-sys` |
| `ureq` | MIT OR Apache-2.0 | the optional HTTP client |
| `rustls` (transitive) | Apache-2.0 OR ISC OR MIT | TLS for `ureq` |
| `ring` (transitive) | ISC-style | the cryptography behind rustls |
| `rustls-platform-verifier` (transitive) | MIT OR Apache-2.0 | the operating system's certificate store |

## Typefaces

| File | Licence |
| --- | --- |
| `assets/fonts/Inter-Regular.ttf` | SIL Open Font License 1.1 |
| `assets/fonts/Inter-SemiBold.ttf` | SIL Open Font License 1.1 |
| `assets/fonts/JetBrainsMono-Regular.ttf` | SIL Open Font License 1.1 |

The licence texts are `assets/fonts/LICENSE-Inter.txt` and
`assets/fonts/LICENSE-JetBrainsMono.txt`, and they travel with every release archive.

## Artwork

The suite crystal is drawn from the geometry in `crates/vn-ui/src/brand.rs`; there is no
third-party image in this repository.
