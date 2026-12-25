//! The repository's own commands, run through `cargo xtask`.
//!
//! One gate, the same one CI runs, and three audits that keep the promises the plan makes
//! in machine-checkable form:
//!
//! - **no unsafe** anywhere in the workspace sources;
//! - **no side effects in the pure and drawing crates** — `vn-core`, `vn-ui`,
//!   `vn-installer-ui`, `vn-graph` and `vn-audio` may not name the filesystem, a process, a
//!   socket or a sleeping thread, which is what makes "pure" and "real-time" checkable
//!   rather than aspirational;
//! - **no socket in the reference application's graph** — proven with `cargo tree`, since
//!   the lockfile necessarily contains `vn-net`'s dependencies when `vn-net` is a member.
//!
//! The commands are deliberately dependency-free: a build harness that needs compiling
//! for a minute has already failed at being a harness.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

/// The crates that must not name a side effect.
///
/// `vn-pdf`, `vn-doc` and `vn-docker` are pure in the same sense as `vn-core`: one takes
/// bytes and returns pages, another takes Markdown and returns pages, the last takes
/// strings and returns an argv, and an application's file and process policy stays in
/// the application. `vn-audio` takes a prepared graph and blocks and returns samples;
/// `vn-audio-rate` converts caller-owned blocks with no I/O; their device and file layers are
/// the separate `vn-audio-io` and `vn-audio-file` crates.
const PURE_CRATES: [&str; 12] = [
    "vn-core",
    "vn-doc",
    "vn-ui",
    "vn-installer-ui",
    "vn-pdf",
    "vn-docker",
    "vn-graph",
    "vn-signature",
    "vn-binary",
    "vn-audio",
    "vn-audio-rate",
    "vn-audio-analysis",
];

/// Crates that may not touch the filesystem, a process or a socket, but may own threads.
const PURE_SHELL_CRATES: [&str; 1] = ["vn-shell"];

/// Words that give an application a socket.
const NETWORK_CRATES: [&str; 10] = [
    "ureq",
    "rustls",
    "ring",
    "reqwest",
    "hyper",
    "native-tls",
    "openssl",
    "openssl-sys",
    "curl",
    "curl-sys",
];

fn main() -> ExitCode {
    let task = std::env::args().nth(1).unwrap_or_else(|| "ci".to_owned());
    match task.as_str() {
        "ci" => ci(),
        "fmt" => step("fmt", &["fmt", "--all", "--", "--check"]),
        "fmt-fix" => step("fmt", &["fmt", "--all"]),
        "lint" => lint(),
        "test" => test(),
        "doc" => step_with_env(
            "doc",
            &["doc", "--workspace", "--no-deps"],
            &[("RUSTDOCFLAGS", "-D warnings")],
        ),
        "audit" => audit(),
        "dist" => dist(),
        "release-check" => release_check(std::env::args().nth(2).as_deref()),
        "changelog-section" => changelog_section(std::env::args().nth(2).as_deref()),
        "notices" => notices_write(),
        "notices-check" => notices_check(),
        "downstream" => {
            downstream();
            ExitCode::SUCCESS
        }
        "version" => {
            println!("vn-core {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "help" | "-h" | "--help" => {
            help();
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("unknown task: {other}");
            help();
            ExitCode::FAILURE
        }
    }
}

/// Print every sibling application's pinned `vn-core` tag against this release.
///
/// Read-only and offline: it reads the four `Cargo.toml` files that sit beside this
/// repository, never edits them and never asks the network. A repository that is not
/// checked out is a row that says so, not an error — the command is useful from a
/// partial clone and from a release machine alike.
fn downstream() {
    const REPOS: [&str; 4] = ["vn-launcher", "vn-personal", "vn-finance", "vn-ranger"];
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let current = format!("v{}", env!("CARGO_PKG_VERSION"));
    println!(
        "{:<14} {:>8} {:>10} {:>10}  state",
        "repository", "version", "pinned", "current"
    );
    for repo in REPOS {
        let manifest = root.join("..").join(repo).join("Cargo.toml");
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            println!("{repo:<14} {:>8} {:>10} {current:>10}  not checked out", "-", "-");
            continue;
        };
        let pinned = unique_tag(&text).unwrap_or_else(|| "mixed".to_owned());
        let version = first_version(&text).unwrap_or_else(|| "-".to_owned());
        let state = if pinned == current { "current" } else { "stale" };
        println!("{repo:<14} {version:>8} {pinned:>10} {current:>10}  {state}");
    }
}

/// The one `tag = "v…"` every `vn-*` dependency in a manifest names, when they agree.
fn unique_tag(manifest: &str) -> Option<String> {
    let mut tag: Option<String> = None;
    for line in manifest.lines() {
        let Some(start) = line.find("tag = \"") else {
            continue;
        };
        let rest = &line[start + 7..];
        let Some(end) = rest.find('"') else {
            continue;
        };
        let value = &rest[..end];
        if !value.starts_with('v') {
            continue;
        }
        match &tag {
            Some(existing) if existing != value => return None,
            Some(_) => {}
            None => tag = Some(value.to_owned()),
        }
    }
    tag
}

/// The first `version = "…"` line of a manifest: `[workspace.package]` or a package.
fn first_version(manifest: &str) -> Option<String> {
    for line in manifest.lines() {
        let Some(rest) = line.strip_prefix("version = \"") else {
            continue;
        };
        let Some(end) = rest.find('"') else {
            continue;
        };
        return Some(rest[..end].to_owned());
    }
    None
}

/// Check that a tag agrees with the tree it names: the version, the changelog and the
/// README pin. A release whose body and pins disagree with its tag is a release somebody
/// will install the wrong thing from.
fn release_check(tag: Option<&str>) -> ExitCode {
    let Some(tag) = tag else {
        eprintln!("release-check: give a tag, e.g. v0.3.2");
        return ExitCode::FAILURE;
    };
    let Some(version) = tag.strip_prefix('v') else {
        eprintln!("release-check: `{tag}` does not start with v");
        return ExitCode::FAILURE;
    };
    let mut ok = true;
    if version != env!("CARGO_PKG_VERSION") {
        eprintln!(
            "release-check: the tree is {} but the tag is {tag}",
            env!("CARGO_PKG_VERSION")
        );
        ok = false;
    }
    let root = workspace_root();
    let changelog = std::fs::read_to_string(root.join("CHANGELOG.md")).unwrap_or_default();
    if !changelog
        .lines()
        .any(|line| line.starts_with(&format!("## {version}")))
    {
        eprintln!("release-check: CHANGELOG.md has no `## {version}` section");
        ok = false;
    }
    let readme = std::fs::read_to_string(root.join("README.md")).unwrap_or_default();
    if !readme.contains(&format!("tag = \"{tag}\"")) {
        eprintln!("release-check: README.md does not pin {tag}");
        ok = false;
    }
    if ok {
        println!("release-check: ok for {tag}");
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Print the changelog section for a tag: the release body, computed rather than typed.
fn changelog_section(tag: Option<&str>) -> ExitCode {
    let Some(tag) = tag else {
        eprintln!("changelog-section: give a tag, e.g. v0.3.2");
        return ExitCode::FAILURE;
    };
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let changelog = std::fs::read_to_string(workspace_root().join("CHANGELOG.md")).unwrap_or_default();
    let mut section: Vec<&str> = Vec::new();
    let mut inside = false;
    for line in changelog.lines() {
        if line.starts_with("## ") {
            if inside {
                break;
            }
            inside = line.starts_with(&format!("## {version}"));
            continue;
        }
        if inside {
            section.push(line);
        }
    }
    let body = section.join("\n");
    let body = body.trim();
    if body.is_empty() {
        eprintln!("changelog-section: no `## {version}` section in CHANGELOG.md");
        return ExitCode::FAILURE;
    }
    println!("{body}");
    ExitCode::SUCCESS
}

/// Regenerate the third-party notices from the graph a release resolves.
fn notices_write() -> ExitCode {
    let path = workspace_root().join("docs").join("THIRD-PARTY-NOTICES.md");
    match std::fs::write(&path, notices_page()) {
        Ok(()) => {
            println!("notices: wrote {}", path.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("notices: could not write {}: {error}", path.display());
            ExitCode::FAILURE
        }
    }
}

/// Fail when the page no longer covers the lockfile.
///
/// This check is offline and host-independent on purpose: it compares the package set in
/// `Cargo.lock` with the rows on the page. The licences themselves are refreshed by
/// `cargo xtask notices`, which reads them from the registry and therefore needs the
/// network — but a dependency added without a page update is caught here, on every
/// platform, in a second.
fn notices_check() -> ExitCode {
    let path = workspace_root().join("docs").join("THIRD-PARTY-NOTICES.md");
    let page = std::fs::read_to_string(&path).unwrap_or_default();
    let lock = std::fs::read_to_string(workspace_root().join("Cargo.lock")).unwrap_or_default();

    let mut expected: BTreeMap<String, String> = BTreeMap::new();
    let mut name: Option<String> = None;
    let mut version: Option<String> = None;
    let mut has_source = false;
    let mut flush = |name: &mut Option<String>, version: &mut Option<String>, has_source: &mut bool| {
        if let (Some(name), Some(version)) = (name.take(), version.take())
            && *has_source
        {
            expected.insert(format!("{name} {version}"), String::new());
        }
        *has_source = false;
    };
    for line in lock.lines() {
        if line.starts_with("[[package]]") {
            flush(&mut name, &mut version, &mut has_source);
            continue;
        }
        if let Some(value) = line.strip_prefix("name = \"") {
            name = value.strip_suffix('"').map(str::to_owned);
        } else if let Some(value) = line.strip_prefix("version = \"") {
            version = value.strip_suffix('"').map(str::to_owned);
        } else if line.starts_with("source = ") {
            has_source = true;
        }
    }
    flush(&mut name, &mut version, &mut has_source);

    let mut listed: BTreeMap<String, String> = BTreeMap::new();
    let mut detail = false;
    for line in page.lines() {
        if line.starts_with("## Every crate") {
            detail = true;
            continue;
        }
        if !detail {
            continue;
        }
        if let Some(row) = line.strip_prefix("| `") {
            let mut cells = row.split(" | ");
            let (Some(name), Some(version)) = (cells.next(), cells.next()) else {
                continue;
            };
            let name = name.trim_end_matches('`');
            if name.starts_with("vn-") || name == "xtask" {
                continue;
            }
            listed.insert(format!("{name} {version}"), String::new());
        }
    }

    let missing: Vec<&String> = expected.keys().filter(|key| !listed.contains_key(*key)).collect();
    let extra: Vec<&String> = listed.keys().filter(|key| !expected.contains_key(*key)).collect();
    if missing.is_empty() && extra.is_empty() {
        println!("notices: ok ({} crates, the lockfile's set)", expected.len());
        return ExitCode::SUCCESS;
    }
    eprintln!("notices: docs/THIRD-PARTY-NOTICES.md is stale; run `cargo xtask notices`");
    for key in missing.iter().take(8) {
        eprintln!("  missing from the page: {key}");
    }
    for key in extra.iter().take(8) {
        eprintln!("  not in the lockfile: {key}");
    }
    ExitCode::FAILURE
}

/// One row of the resolved graph.
struct CrateRow {
    name: String,
    version: String,
    license: String,
}

/// The page, generated rather than typed.
///
/// The source is the lockfile's resolution, not a `cargo tree` walk: a tree depends on the
/// host that runs the generator (build dependencies, feature unification), and a page that
/// changes with the machine that wrote it fails the freshness check on every other one.
/// `cargo metadata` lists every package the lockfile resolves, for every platform, and the
/// two fields this page needs are declared rather than resolved.
fn notices_page() -> String {
    let mut rows = metadata_packages();
    rows.sort_by(|a, b| a.name.cmp(&b.name).then(a.version.cmp(&b.version)));

    let mut groups: BTreeMap<&str, usize> = BTreeMap::new();
    for row in &rows {
        *groups.entry(row.license.as_str()).or_default() += 1;
    }
    let mut groups: Vec<(&str, usize)> = groups.into_iter().collect();
    groups.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));

    let mut page = String::new();
    page.push_str("# Third-party notices\n\n");
    page.push_str(
        "The shared core is licensed under MIT OR Apache-2.0 — see\n\
         [LICENSE-MIT](../LICENSE-MIT) and [LICENSE-APACHE](../LICENSE-APACHE). This page lists\n\
         the third-party crates the lockfile resolves, with the licence each one declares. The\n\
         four applications inherit this lockfile, so a dependency added here appears in their\n\
         notices too. The list is conservative: it includes the crates only the tests use. The\n\
         three bundled typefaces (Inter and JetBrains Mono in `assets/fonts`, Schibsted\n\
         Grotesk in `crates/vn-installer-ui/assets/fonts`) are under the SIL Open Font License\n\
         1.1; their licence texts sit beside the files.\n\n",
    );
    page.push_str("## Totals\n\n");
    page.push_str(&format!(
        "{} third-party crates are resolved by `Cargo.lock`, for every platform the suite\n\
         builds for. This page is generated: `cargo xtask notices` rewrites it and\n\
         `cargo xtask notices-check` fails the gate when it is stale.\n\n",
        rows.len(),
    ));
    page.push_str("| Licence expression | Crates |\n|---|---:|\n");
    for (license, count) in groups {
        page.push_str(&format!("| `{license}` | {count} |\n"));
    }
    page.push_str("\n## Every crate\n\n| Crate | Version | Licence |\n|---|---|---|\n");
    for row in &rows {
        page.push_str(&format!(
            "| `{}` | {} | {} |\n",
            row.name, row.version, row.license
        ));
    }
    page
}

/// Every third-party package the lockfile resolves, whatever the host.
fn metadata_packages() -> Vec<CrateRow> {
    // `--all-features` because `Cargo.lock` is feature-independent: an optional dependency
    // that nothing enables today is still a crate the lockfile resolves, and this page is
    // checked against the lockfile. Without it, adding an optional dependency — hayro behind
    // `vn-pdf`'s `render` — makes the page and the lock disagree in exactly the way
    // `notices-check` exists to catch.
    let Ok(output) = Command::new(cargo())
        .args(["metadata", "--format-version", "1", "--locked", "--all-features"])
        .current_dir(workspace_root())
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let Some(start) = text.find("\"packages\":[") else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let mut index = start + "\"packages\":[".len();
    let bytes = text.as_bytes();
    while index < bytes.len() {
        match bytes[index] {
            b'{' => {
                let Some(end) = object_end(&text, index) else {
                    break;
                };
                let object = &text[index..end];
                index = end;
                // A workspace package has no source; it is the application, not a third
                // party.
                if object.contains("\"source\":null") {
                    continue;
                }
                let (Some(name), Some(version)) =
                    (string_field(object, "name"), string_field(object, "version"))
                else {
                    continue;
                };
                let license = string_field(object, "license").unwrap_or_else(|| "unknown".to_owned());
                rows.push(CrateRow {
                    name,
                    version,
                    license,
                });
            }
            b']' => break,
            _ => index += 1,
        }
    }
    rows
}

/// The end of the JSON object that starts at `start`, string escapes respected.
fn object_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut index = start;
    while index < bytes.len() {
        let byte = bytes[index];
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
        } else {
            match byte {
                b'"' => in_string = true,
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(index + 1);
                    }
                }
                _ => {}
            }
        }
        index += 1;
    }
    None
}

/// One `"key":"value"` field of a JSON object, unescaped enough for a crate name.
fn string_field(object: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":\"");
    let start = object.find(&needle)? + needle.len();
    let bytes = object.as_bytes();
    let mut end = start;
    let mut escaped = false;
    while end < bytes.len() {
        let byte = bytes[end];
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            break;
        }
        end += 1;
    }
    Some(object[start..end].to_owned())
}

fn help() {
    println!(
        "cargo xtask <task>

  ci        the gate: fmt, clippy, tests and the audits (the default)
  fmt       check formatting
  fmt-fix   format the tree
  lint      clippy with warnings denied
  test      the test suite (the application is checked, not tested)
  doc       build the API documentation
  audit     the unsafe, layering and no-socket audits
  dist      build the release binary and package it into dist/
  downstream  print each sibling application's pinned tag against this release
  release-check <tag>   fail unless the version, README pin and changelog agree with the tag
  changelog-section <tag>  print the changelog section for the tag (the release body)
  notices   regenerate docs/THIRD-PARTY-NOTICES.md from the resolved graph
  notices-check  fail when the page is stale
  version   print the workspace version"
    );
}

fn ci() -> ExitCode {
    let start = Instant::now();
    if step("fmt", &["fmt", "--all", "--", "--check"]) != ExitCode::SUCCESS {
        return ExitCode::FAILURE;
    }
    if lint() != ExitCode::SUCCESS {
        return ExitCode::FAILURE;
    }
    if without_file() != ExitCode::SUCCESS {
        return ExitCode::FAILURE;
    }
    if without_capabilities() != ExitCode::SUCCESS {
        return ExitCode::FAILURE;
    }
    if test() != ExitCode::SUCCESS {
        return ExitCode::FAILURE;
    }
    if doc() != ExitCode::SUCCESS {
        return ExitCode::FAILURE;
    }
    if audit() != ExitCode::SUCCESS {
        return ExitCode::FAILURE;
    }
    if notices_check() != ExitCode::SUCCESS {
        return ExitCode::FAILURE;
    }
    println!("\nci: ok in {:.1}s", start.elapsed().as_secs_f32());
    ExitCode::SUCCESS
}

/// The public documentation builds, with no link into something private.
///
/// This used to be checked only by the release job, which meant the first time a crate was
/// documented was also the first time its links were tested - so a broken link failed a
/// release instead of a pull request. 0.3.9 shipped two of them, both of which only resolved
/// inside the application the code had been written in.
fn doc() -> ExitCode {
    step_with_env(
        "doc",
        &["doc", "--workspace", "--no-deps", "--profile", "ci"],
        &[("RUSTDOCFLAGS", "-D warnings")],
    )
}

fn lint() -> ExitCode {
    step(
        "clippy",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--profile",
            "ci",
            "--",
            "-D",
            "warnings",
        ],
    )
}

/// The `file` feature is optional, and the claim is that an application can drop it — and
/// `serde` with it. A claim nothing compiles is a wish, so the gate builds the crate with
/// its default features turned off.
fn without_file() -> ExitCode {
    step(
        "vn-graph without file",
        &[
            "clippy",
            "-p",
            "vn-graph",
            "--no-default-features",
            "--all-targets",
            "--profile",
            "ci",
            "--",
            "-D",
            "warnings",
        ],
    )
}

/// The kit's optional modules are features, and the claim is that an application can take
/// only what it paints. A claim nothing compiles is a wish, so the gate builds the kit with
/// every optional module off, and the reference application with no capability at all.
fn without_capabilities() -> ExitCode {
    if step(
        "vn-ui without modules",
        &[
            "clippy",
            "-p",
            "vn-ui",
            "--no-default-features",
            "--all-targets",
            "--profile",
            "ci",
            "--",
            "-D",
            "warnings",
        ],
    ) != ExitCode::SUCCESS
    {
        return ExitCode::FAILURE;
    }
    // No `--all-targets`: the application's tests exercise the capabilities, so they are
    // compiled by the all-features run below, not by the lean build this check exists for.
    step(
        "vn-core-demo lean",
        &[
            "clippy",
            "-p",
            "vn-core-demo",
            "--no-default-features",
            "--profile",
            "ci",
            "--",
            "-D",
            "warnings",
        ],
    )
}

fn test() -> ExitCode {
    if step(
        "test",
        &[
            "test",
            "--workspace",
            "--exclude",
            "vn-core-demo",
            "--exclude",
            "xtask",
            "--profile",
            "ci",
        ],
    ) != ExitCode::SUCCESS
    {
        return ExitCode::FAILURE;
    }
    // The default build of `vn-ui` has no optional module, so the tests of the markdown,
    // document and node modules are invisible to the run above; the application's tests are
    // gated by its capabilities for the same reason. One all-features run compiles both.
    if step(
        "test all features",
        &[
            "test",
            "-p",
            "vn-ui",
            "-p",
            "vn-core-demo",
            "-p",
            "vn-audio-file",
            "-p",
            "vn-audio-session",
            "--all-features",
            "--profile",
            "ci",
        ],
    ) != ExitCode::SUCCESS
    {
        return ExitCode::FAILURE;
    }
    step("check app", &["check", "-p", "vn-core-demo", "--profile", "ci"])
}

fn audit() -> ExitCode {
    let root = workspace_root();
    let mut failed = false;

    // 1. No unsafe anywhere we write.
    let sources = rust_sources(&root);
    let mut unsafe_hits = Vec::new();
    for path in &sources {
        if let Ok(text) = std::fs::read_to_string(path)
            && let Some(line) = first_code_line_with(&text, "unsafe ")
        {
            unsafe_hits.push(format!("{}: {}", relative(path, &root), line));
        }
    }
    if unsafe_hits.is_empty() {
        println!("audit unsafe: ok ({} files)", sources.len());
    } else {
        eprintln!("audit unsafe: FAILED");
        for hit in unsafe_hits {
            eprintln!("  {hit}");
        }
        failed = true;
    }

    // 2. The pure and drawing crates name no side effect.
    for name in PURE_CRATES {
        if let Some(found) = side_effects(&root, name) {
            eprintln!("audit layers: {name} names {found}");
            failed = true;
        } else {
            println!("audit layers: {name} is pure");
        }
    }
    for name in PURE_SHELL_CRATES {
        if let Some(found) = shell_side_effects(&root, name) {
            eprintln!("audit layers: {name} names {found}");
            failed = true;
        } else {
            println!("audit layers: {name} does no I/O of its own");
        }
    }

    // 3. The reference application's graph has no socket.
    match graph_has_no_socket(&root) {
        Ok(()) => {}
        Err(message) => {
            eprintln!("audit network: {message}");
            failed = true;
        }
    }

    // 4. The core is independent: no foundation crate depends on the application.
    match core_is_independent(&root) {
        Ok(()) => println!("audit independence: every core crate stands alone"),
        Err(message) => {
            eprintln!("audit independence: {message}");
            failed = true;
        }
    }

    // 5. No mojibake in a source or document.
    match mojibake(&root) {
        Ok(()) => println!("audit text: no mojibake"),
        Err(hits) => {
            eprintln!("audit text: mojibake found");
            for hit in hits {
                eprintln!("  {hit}");
            }
            failed = true;
        }
    }

    // 6. Every dependency a crate declares is named by that crate's source.
    match unused_dependencies(&root) {
        Ok(count) => println!("audit dependencies: {count} declared, all used"),
        Err(hits) => {
            eprintln!("audit dependencies: declared but never named");
            for hit in hits {
                eprintln!("  {hit}");
            }
            failed = true;
        }
    }

    // 7. The vocabulary names no clock, thread, lock or hash map.
    match vocabulary_side_effects(&root) {
        None => println!("audit vocabulary: no clock, thread, lock or hash map"),
        Some(found) => {
            eprintln!("audit vocabulary: {found}");
            failed = true;
        }
    }

    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn dist() -> ExitCode {
    let root = workspace_root();
    if step("build", &["build", "--release", "--locked", "-p", "vn-core-demo"]) != ExitCode::SUCCESS {
        return ExitCode::FAILURE;
    }
    let version = env!("CARGO_PKG_VERSION");
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let stem = format!("vn-core-demo-{version}-{os}-{arch}");
    let folder = root.join("dist").join(format!("vn-core-demo-{version}"));
    let _ = std::fs::remove_dir_all(&folder);
    if let Err(error) = std::fs::create_dir_all(&folder) {
        eprintln!("could not create {}: {error}", folder.display());
        return ExitCode::FAILURE;
    }
    let binary = if cfg!(windows) {
        root.join("target/release/vn-core-demo.exe")
    } else {
        root.join("target/release/vn-core-demo")
    };
    let mut files = vec![binary];
    for name in [
        "README.md",
        "LICENSE-APACHE",
        "LICENSE-MIT",
        "NOTICE",
        "THIRD-PARTY-NOTICES.md",
    ] {
        let path = root.join(name);
        if path.exists() {
            files.push(path);
        }
    }
    for file in &files {
        let name = file.file_name().unwrap_or_default();
        if let Err(error) = std::fs::copy(file, folder.join(name)) {
            eprintln!("could not copy {}: {error}", file.display());
            return ExitCode::FAILURE;
        }
    }

    // The typefaces are embedded in the binary, but their licences must travel with it.
    let fonts = folder.join("fonts");
    if let Err(error) = std::fs::create_dir_all(&fonts) {
        eprintln!("could not create {}: {error}", fonts.display());
        return ExitCode::FAILURE;
    }
    if let Ok(entries) = std::fs::read_dir(root.join("assets/fonts")) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let text = name.to_string_lossy();
            if text.starts_with("LICENSE-") || text == "README.md" {
                let _ = std::fs::copy(entry.path(), fonts.join(&name));
            }
        }
    }

    let archive = root.join("dist").join(format!("{stem}.zip"));
    let _ = std::fs::remove_file(&archive);
    let status = if cfg!(windows) {
        Command::new("tar")
            .args(["-a", "-c", "-f"])
            .arg(&archive)
            .arg("-C")
            .arg(root.join("dist"))
            .arg(folder.file_name().unwrap_or_default())
            .status()
    } else {
        Command::new("zip")
            .args(["-qr"])
            .arg(&archive)
            .arg(folder.file_name().unwrap_or_default())
            .current_dir(root.join("dist"))
            .status()
    };
    match status {
        Ok(status) if status.success() => {
            println!("dist: {}", relative(&archive, &root));
            ExitCode::SUCCESS
        }
        Ok(_) => {
            eprintln!("dist: the archiver failed");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("dist: could not run the archiver: {error}");
            ExitCode::FAILURE
        }
    }
}

fn step(label: &str, args: &[&str]) -> ExitCode {
    step_with_env(label, args, &[])
}

fn step_with_env(label: &str, args: &[&str], envs: &[(&str, &str)]) -> ExitCode {
    let start = Instant::now();
    let mut command = Command::new(cargo());
    command.args(args).current_dir(workspace_root());
    for (key, value) in envs {
        command.env(key, value);
    }
    let status = command.status();
    match status {
        Ok(status) if status.success() => {
            println!("{label}: ok in {:.1}s", start.elapsed().as_secs_f32());
            ExitCode::SUCCESS
        }
        Ok(status) => {
            eprintln!("{label}: failed ({status})");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("{label}: could not run cargo: {error}");
            ExitCode::FAILURE
        }
    }
}

fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned())
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn relative(path: &Path, root: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).display().to_string()
}

/// Every `.rs` file under the workspace's crates and apps.
///
/// `xtask` is excluded from the textual audits on purpose: the audit's own needles
/// (`unsafe `, the mojibake sequences) live in its source, and the harness is covered by
/// `unsafe_code = "forbid"` at workspace level like every other crate.
fn rust_sources(root: &Path) -> Vec<PathBuf> {
    let mut sources = Vec::new();
    for folder in ["crates", "apps"] {
        collect_rust(&root.join(folder), &mut sources);
    }
    sources
}

fn collect_rust(folder: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rust(&path, into);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            into.push(path);
        }
    }
}

/// The first line that contains `needle` outside a comment.
fn first_code_line_with(text: &str, needle: &str) -> Option<String> {
    for (number, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        if trimmed.contains(needle) {
            return Some(format!("{}: {}", number + 1, trimmed));
        }
    }
    None
}

/// Everything before the test module, which is where unit tests live by convention.
fn production_part(text: &str) -> &str {
    match text.find("#[cfg(test)]") {
        Some(index) => &text[..index],
        None => text,
    }
}

/// A side effect named by a crate's sources, if any.
fn side_effects(root: &Path, crate_name: &str) -> Option<String> {
    let folder = root.join("crates").join(crate_name).join("src");
    let mut sources = Vec::new();
    collect_rust(&folder, &mut sources);
    for path in sources {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let production = production_part(&text);
        for needle in ["std::fs::", "std::process::", "std::net::", "thread::sleep"] {
            if let Some(line) = first_code_line_with(production, needle) {
                return Some(format!("{needle} at {}:{}", relative(&path, root), line));
            }
        }
    }
    None
}

/// A filesystem, process or socket use in a crate that may own threads but not I/O.
fn shell_side_effects(root: &Path, crate_name: &str) -> Option<String> {
    let folder = root.join("crates").join(crate_name).join("src");
    let mut sources = Vec::new();
    collect_rust(&folder, &mut sources);
    for path in sources {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let production = production_part(&text);
        for needle in ["std::fs::", "std::process::", "std::net::"] {
            if let Some(line) = first_code_line_with(production, needle) {
                return Some(format!("{needle} at {}:{}", relative(&path, root), line));
            }
        }
    }
    None
}

/// A clock, thread, lock or hash map named by the vocabulary's sources, if any.
///
/// `vn-core` is the code a frame runs. A module there may not read the clock (a timestamp is
/// a parameter), start a thread, take a lock, or produce output in the iteration order of a
/// hash map. The class system behind these rules is `docs/UPSTREAM-CANDIDATES.md` §3.
fn vocabulary_side_effects(root: &Path) -> Option<String> {
    let folder = root.join("crates").join("vn-core").join("src");
    let mut sources = Vec::new();
    collect_rust(&folder, &mut sources);
    for path in sources {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let production = production_part(&text);
        for needle in ["std::time::", "std::thread", "std::sync", "HashMap", "HashSet"] {
            if let Some(line) = first_code_line_with(production, needle) {
                return Some(format!("{needle} at {}:{}", relative(&path, root), line));
            }
        }
    }
    None
}

/// Whether the reference application's dependency graph is free of a socket.
/// The crate a `cargo tree` line names, with the box-drawing prefix removed.
///
/// `cargo tree` indents every line but the root with `│ ├── ` and friends; a parser that
/// takes the first whitespace-separated token reads a drawing character and finds nothing,
/// which is how an audit can pass for years without looking at anything.
fn crate_of(line: &str) -> Option<&str> {
    let line =
        line.trim_start_matches(|character: char| !character.is_ascii_alphanumeric() && character != '_');
    let token = line.split_whitespace().next()?;
    (!token.is_empty()).then_some(token)
}

fn graph_has_no_socket(root: &Path) -> Result<(), String> {
    let output = Command::new(cargo())
        .args(["tree", "-p", "vn-core-demo", "--edges", "normal", "--offline"])
        .current_dir(root)
        .output()
        .map_err(|error| format!("could not run cargo tree: {error}"))?;
    if !output.status.success() {
        return Err("cargo tree failed".to_owned());
    }
    let tree = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
    let found: Vec<&str> = NETWORK_CRATES
        .iter()
        .copied()
        .filter(|name| {
            tree.lines()
                .any(|line| crate_of(line).is_some_and(|crate_name| crate_name.starts_with(name)))
        })
        .collect();
    if found.is_empty() {
        return Ok(());
    }

    // The application now speaks to a model server and downloads media, so its graph has a
    // socket — and the rule that matters is which crate carries it. `vn-net` is the suite's
    // one network crate: it is where the transport, the provider and the address policy are
    // reviewed. A socket crate that arrives any other way is a second door, and the reverse
    // dependency tree is what proves the difference.
    for name in &found {
        let reverse = Command::new(cargo())
            .args([
                "tree",
                "-p",
                "vn-core-demo",
                "--edges",
                "normal",
                "--offline",
                "-i",
                name,
            ])
            .current_dir(root)
            .output()
            .map_err(|error| format!("could not run cargo tree -i {name}: {error}"))?;
        let reverse = String::from_utf8_lossy(&reverse.stdout).to_ascii_lowercase();
        if !reverse
            .lines()
            .any(|line| crate_of(line).is_some_and(|crate_name| crate_name.starts_with("vn-net")))
        {
            return Err(format!(
                "{name} reaches the application without passing through vn-net: {reverse}"
            ));
        }
    }
    println!(
        "audit network: {} socket crate(s), all through vn-net: {}",
        found.len(),
        found.join(", ")
    );
    Ok(())
}

/// Whether any foundation crate depends on the application.
///
/// The dependency law runs one way: the application implements the core, and the core does
/// not know the application exists. `cargo tree` is the check that survives a manifest
/// edit, a re-export or a path dependency added in a hurry.
fn core_is_independent(root: &Path) -> Result<(), String> {
    for crate_name in [
        "vn-core",
        "vn-docker",
        "vn-platform",
        "vn-net",
        "vn-pdf",
        "vn-ui",
        "vn-installer-ui",
        "vn-ui-test",
        "vn-shell",
        "vn-sys",
    ] {
        let output = Command::new(cargo())
            .args(["tree", "-p", crate_name, "--edges", "normal", "--offline"])
            .current_dir(root)
            .output()
            .map_err(|error| format!("could not run cargo tree for {crate_name}: {error}"))?;
        if !output.status.success() {
            return Err(format!("cargo tree failed for {crate_name}"));
        }
        let tree = String::from_utf8_lossy(&output.stdout);
        if tree.lines().any(|line| {
            line.split_whitespace()
                .next()
                .is_some_and(|package| package == "vn-core-demo")
        }) {
            return Err(format!("{crate_name} depends on the application"));
        }
    }
    Ok(())
}

/// Declared dependencies whose crate never names them.
///
/// A dependency is a compile-time and supply-chain cost paid by every application that
/// uses the crate. The audit is textual on purpose: it catches the common case (a crate
/// that was removed from the source and left in the manifest), and a false positive is
/// resolved by naming the dependency in a comment or by removing it.
fn unused_dependencies(root: &Path) -> Result<usize, Vec<String>> {
    let mut hits = Vec::new();
    let mut declared = 0;
    let mut manifests = Vec::new();
    for folder in ["crates", "apps"] {
        let Ok(entries) = std::fs::read_dir(root.join(folder)) else {
            continue;
        };
        for entry in entries.flatten() {
            let manifest = entry.path().join("Cargo.toml");
            if manifest.is_file() {
                manifests.push(manifest);
            }
        }
    }
    for manifest in manifests {
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        let dependencies = declared_dependencies(&text);
        declared += dependencies.len();
        let Some(crate_name) = crate_name(&text) else {
            continue;
        };
        let mut sources = Vec::new();
        collect_rust(&manifest.parent().unwrap_or(root).join("src"), &mut sources);
        let source: String = sources
            .iter()
            .filter_map(|path| std::fs::read_to_string(path).ok())
            .collect::<Vec<_>>()
            .join("\n");
        for dependency in dependencies {
            let ident = dependency.replace('-', "_");
            if !source.contains(&ident) {
                hits.push(format!("{crate_name}: {dependency}"));
            }
        }
    }
    if hits.is_empty() { Ok(declared) } else { Err(hits) }
}

fn crate_name(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if in_package && let Some(value) = line.strip_prefix("name") {
            let value = value.trim_start().strip_prefix('=')?.trim();
            return Some(value.trim_matches('"').to_owned());
        }
    }
    None
}

fn declared_dependencies(manifest: &str) -> Vec<String> {
    let mut in_dependencies = false;
    let mut dependencies = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_dependencies = line == "[dependencies]";
            continue;
        }
        if !in_dependencies || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, _)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if !name.is_empty() {
            dependencies.push(name.to_owned());
        }
    }
    dependencies
}

fn mojibake(root: &Path) -> Result<(), Vec<String>> {
    let mut hits = Vec::new();
    for folder in ["crates", "apps", "docs"] {
        let mut files = Vec::new();
        collect_text(&root.join(folder), &mut files);
        for path in files {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            for (number, line) in text.lines().enumerate() {
                if line.contains("â€") || line.contains("Ã©") || line.contains("Ã£") {
                    hits.push(format!("{}:{}", relative(&path, root), number + 1));
                }
            }
        }
    }
    if hits.is_empty() { Ok(()) } else { Err(hits) }
}

fn collect_text(folder: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_text(&path, into);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "rs" || extension == "md")
        {
            into.push(path);
        }
    }
}
