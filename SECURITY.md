# Security

`vn-core` is the foundation of four local-first desktop applications that hold personal
data — tax records, a document library, the startup entries and scan results of the machine
they run on. This document states what that foundation protects, how, what it deliberately
does not do, and how to report a problem.

It describes the **crates in this repository**. Each application documents its own domain's
threat model on top of it; a claim here is a claim about the foundation, not a promise that
an application built on it is safe.

---

## 1. What is being protected

| Asset | Where it lives | Who could reach it |
| --- | --- | --- |
| The person's data folder | `Paths::data_dir` (per-user, OS-protected) | the signed-in account, and anything running as it |
| The person's files (documents, PDFs, images) | inside that folder, or a folder the person chose | the same |
| Machine facts (OS, memory, hostname) | `vn-sys`, read-only | the same |
| Credentials | **not stored anywhere in this repository** | — |
| The integrity of a release | the tag, the archive, `SHA256SUMS.txt` | anyone who can replace a download |

The foundation stores no passwords, tokens, keys or cookies. `vn-net` can send a request;
it does not persist a credential, and the core has no authentication scheme because a
single-user desktop window has nobody to authenticate to.

## 2. Trust boundaries

1. **The window ↔ the machine.** The UI (and `vn-ui`) is not allowed to touch the machine:
   `xtask audit` refuses `std::fs`, `std::process`, `std::net` and `thread::sleep` under
   `crates/vn-ui`, and the shell returns *actions* that the application carries out. A
   drawing bug cannot become a file write.
2. **The core ↔ the application.** No core crate depends on the example; an application
   cannot make a primitive behave differently by editing its own code, and auditing the
   foundation is auditing code the application did not change.
3. **This process ↔ another local process.** The single-instance lock is advisory. It
   prevents two windows of the *same* application from writing one folder; it does not and
   cannot stop a different program with the same account from reading that folder.
4. **The application ↔ the network.** Every crate except `vn-net` contains no socket at
   all. `vn-net` is the only transport, and it is a dependency an application adds on
   purpose.
5. **The application ↔ a child process.** A child owns a process group; a cancel kills the
   group, not just the first process. Arguments are passed as an argument vector, never
   through a shell.
6. **The application ↔ a document.** A PDF is attacker-controlled input. `vn-pdf` parses it
   with every budget stated (`Limits`) and inflates a stream only through
   `decompress_to_vec_*_with_limit`; a bomb is an error, not an allocation.
7. **The frame ↔ the core.** Everything the interface calls while drawing comes from
   `vn-core`, and it is total, bounded and allocation-free in its class
   ([`docs/UPSTREAM-CANDIDATES.md`](docs/UPSTREAM-CANDIDATES.md) §3). A panic or an
   unbounded loop there is not an error a person can read — it is a window that stops
   responding, at sixty frames a second.

## 3. What an attacker would have to do

| Attack | What stops it | Where |
| --- | --- | --- |
| Read or modify a data file as another user | Operating-system access control on the per-user folder | the OS; this repository does not weaken it |
| Replace a settings file with a malformed one | Parsing is total: a corrupt file becomes `Load::invalid` and the defaults, never a panic or a partially applied value | `vn_platform::store`, `vn_core::load` |
| Crash the window mid-write and leave a half file | Every write is temp file → `sync_all` → rename → directory sync; the old value survives a failure | `vn_platform::store::write_atomic` |
| Point a data folder somewhere unexpected | An environment override must be absolute and is probed for write access; a refused folder is replaced and reported | `vn_platform::paths` |
| Pass a URL that becomes a command | The scheme is allow-listed (`http`, `https`, `mailto`); operator characters, quotes, backslashes, control characters and whitespace are refused; the opener receives an argument vector | `vn_platform::open` |
| Leave an orphan process after a cancel | Children own a process group / job object; a cancel kills the group | `vn_platform::runner` |
| Feed a hostile HTTP response | Timeouts (10 s connect, 25 s global), the operating system's certificate store, a byte cap enforced while reading, and a status returned as data | `vn_net::http` |
| Exhaust disk or memory with a download | Body cap and streaming read; a cancelled transfer stops between chunks | `vn_net::http::get_to_writer` |
| Fill the disk with logs | The log rotates at 8 MiB, keeping one previous file | `vn_platform::log` |
| Hash a 4 GiB file into memory | Streaming SHA-256 with a size cap; the cache is keyed by size and modification time so it cannot report a stale digest as current | `vn_platform::hash` |
| Make one job's panic take the window down | A job runs on its own thread inside `catch_unwind`; a panic becomes `Failed`, reported like any other | `vn_shell::jobs` |
| Race the lock to open two windows | The lock is an advisory exclusive lock; `try_lock_exclusive` returning `Ok(false)` is treated as held — the bug that let two windows open before | `vn_platform::instance` |
| Trust a tampered download | `SHA256SUMS.txt` is published beside every archive; verifying it detects a changed byte in transit | the release page, not a signature — see §5 |
| Turn a few kilobytes of PDF into gigabytes of memory | Every stream inflates through the bounded API, against one document-wide budget; exceeding it is `PdfError::LimitExceeded` | `vn_pdf::filter`, `vn_pdf::load` |
| Make a PDF parser allocate or recurse without limit | File, object, value, page, depth and text budgets, all enforced while reading | `vn_pdf::Limits` |
| Escape an archive into `~/.bashrc` | A zip entry is validated component by component: `..`, absolute paths, drive letters, device names, symlinks and duplicates are refusals; the tree is staged and renamed | `vn_platform::archive` |
| Turn a container name into a flag or a second command | Identifiers are validated on construction (no leading `-`, no whitespace, no slash in a name); every call is an argv and never a shell | `vn_docker`, `vn_platform::docker` |
| Make a PATH lookup run a program from a relative folder | Only absolute `PATH` entries are searched; a name with a path separator is refused | `vn_platform::detect` |
| Make an application start at sign-in without the person's knowledge | The entry is a file in the person's own autostart folder, created only by an explicit call, removable by name, with no elevation | `vn_platform::autostart` |
| Learn the process's privilege or battery state through `unsafe` FFI | No FFI: `/proc` and sysfs are read, `id`/`whoami`/`pmset` are argv probes, and the Windows CIM query is one literal script with no interpolation; the answers are cached | `vn_platform::elevation`, `vn_platform::power` |
| Pass a credential through git | A URL whose userinfo contains a password is refused; the key is never read, and the remote is one argv element after `--` | `vn_platform::git` |
| Hang a window on Docker, or flood it with output | Every call has a deadline and a per-stream cap, and a child that outlives the deadline is killed | `vn_platform::runner::capture_with` |
| Draw a file as a different type than it is | Direction and invisibility controls (U+202A–U+202E, U+2066–U+2069, the zero-width set, the BOM, C0 and C1) are removed before a path or a finding reaches the screen; the stored string is never rewritten | `vn_core::text::safe` |
| Freeze a window with a machine-supplied string | A display function is total, bounded by an argument, and borrowed on the common path, so a hostile string costs one scan rather than an allocation per row | `vn_core::text` |
| Feed a hostile signature database or a malformed executable | A pattern is bounded by `Limits` and matched under a `Budget`, so it cannot hang; an executable is summarised under `Limits`; a bad line is a `Problem`, never a panic | `vn_signature`, `vn_binary` |

## 4. Properties the code enforces

- **No `unsafe`.** `unsafe_code = "forbid"` in every crate, plus an audit over all sources.
  Operating-system access goes through crates that wrap it (`fs4`, `command-group`,
  `sysinfo`, `ring`); those contain `unsafe` internally, which is why they are chosen
  deliberately and named in `THIRD-PARTY-NOTICES.md`.
- **No dependency at all in `vn-core`.** The vocabulary cannot pull a transport, a parser
  or an allocator choice into an application.
- **No socket outside `vn-net`.** The reference application's dependency graph is checked
  with `cargo tree`, so "this application has no network" is a fact about the binary, not a
  convention.
- **No C toolchain in the default build.** The window, the cryptography and the system
  snapshot are Rust crates; no C or C++ compiler is required on a supported platform.
- **Bounded work.** Body caps, hash caps, a log rotation, a bounded instance lock retry, a
  cancellation point between chunks and a `Limits` on every PDF budget: nothing in the
  foundation reads an unbounded input into memory, and the one format that needed a
  decompressor uses its bounded API.
- **Real-time safe where the frame runs.** A `vn-core` display function is total, bounded by
  an argument, and returns a borrowed `Cow` when there is nothing to change — and a borrowed
  value cannot have allocated, so the claim is proved rather than promised. Every module
  added from wave two is placed in a class before it lands
  ([`docs/UPSTREAM-CANDIDATES.md`](docs/UPSTREAM-CANDIDATES.md) §3). Nothing in the
  vocabulary reads the clock, starts a thread or takes a lock, and nothing that produces
  output iterates a hash map; `xtask audit` refuses those names.
- **Errors, not panics.** `unwrap`, `expect` and `panic` are denied in library code. A
  failure is a typed error or a stated default.
- **A logger that is local.** Lines go to `<data>/logs/<app>.log` and, in a development
  build, to stderr. Nothing is sent anywhere.

## 5. What this foundation does **not** do

These are deliberate boundaries. An application that needs one of them must add it and
document it; a reader should not assume otherwise:

- **It does not encrypt data at rest.** Files are protected by the operating system's
  account isolation and, if the person enabled it, full-disk encryption. A stolen disk is
  outside what a library can solve.
- **It does not sign releases.** The archive is the tagged source, and `SHA256SUMS.txt`
  detects corruption in transit, not a malicious publisher. There is no code signing, no
  notarisation and no attestation; build from source if that matters.
- **It does not sandbox an application or a child process.** A process started by
  `vn_platform::runner` has the account's rights. Privilege dropping, containers and
  `--cap-drop` are the application's decisions.
- **It does not verify a downloaded program** beyond whatever hash the caller checks. The
  primitives exist (`hash`), the policy does not.
- **It does not store secrets.** There is no keychain integration and no credential file.
- **It does not render or interpret a document.** `vn-pdf` returns pages of positioned text
  and the problems it met; it does not draw a page, fill a form, execute JavaScript or
  decide what a number means. An archive is unpacked with a refusal list, but what an
  unpacked program then does is the application's decision.
- **It does not make Docker safe.** On Linux, access to the Docker daemon is root-equivalent:
  a member of the `docker` group can mount the host filesystem into a container. `vn-docker`
  is a validated client, not a sandbox, and an application that offers Docker must say this
  in its own words.
- **It does not rewrite what it stores.** `vn_core::text::safe` is a *display* function: it
  removes the characters that deceive a screen, and the file, the receipt and the log keep
  the bytes they arrived with. Deciding whether to store the raw string or the safe one is
  the application's, and both answers are defensible.
- **It does not make a spreadsheet safe.** Neutralising a leading formula removes the
  demonstration, not the class of problem: a CSV is still a file another program parses, and
  the application that exports one owns where it came from and who is expected to open it.
- **It does not elevate an application.** `vn-platform::elevation` reports whether the
  process is already elevated; raising a UAC prompt or a `sudo` is the application's
  decision, and this module does not do it. On Linux, access to Docker remains
  root-equivalent — that is the Docker boundary above, not a separate one.
- **It does not decide whether a file is malicious.** `vn-signature` says whether a pattern is
  in a byte slice and `vn-binary` says what an executable's header declares; neither has an
  opinion, a severity or a quarantine. Those are the application's, and so is the consequence of
  acting on them.
- **It does not protect against an attacker who is already the user** — or root, or able to
  read process memory. No local-first desktop application can.

## 6. Supply chain

- **`Cargo.lock` is committed** and releases build with `--locked`: the dependency graph
  that was tested is the graph that is built.
- **Licences and sources are declared.** `deny.toml` is the allow-list a `cargo deny check`
  applies; `THIRD-PARTY-NOTICES.md` names the direct dependencies and the typefaces.
- **The dependency surface is audited.** `cargo xtask audit` fails if a crate declares a
  dependency its source never names — an unused dependency is pure supply-chain risk — and it
  prints the number of declarations on every run. The number is not repeated here: a count in
  prose goes stale silently, while the audit's count is a fact about the tree that was built.
  `vn-core` declares none.
- **Cryptography is not hand-rolled.** SHA-256 is `sha2` (RustCrypto); TLS is `rustls` with
  `ring` and the operating system's certificate verifier. A "small pure-Rust replacement"
  for either would be a vulnerability, not a simplification.
- **Unsafe is isolated.** Our crates forbid it; the crates that need it are safe wrappers
  with a narrow interface, and each is justified in its manifest or in
  `THIRD-PARTY-NOTICES.md`.

## 7. Reporting a vulnerability

Do **not** open a public issue. Use a private security advisory:

<https://github.com/vecnode/vn-core/security/advisories/new>

Please include:

- the version (a tag such as `v0.1.0`), the platform and the architecture;
- the smallest reproduction you can — a code snippet against a crate API, a malformed file,
  a sequence of actions;
- what you expected and what happened;
- whether the issue is in this repository or in an application built on it (the latter
  belongs in that application's advisory, and can reference this one).

Do not include personal data — a real tax record, a document, a scan of a real machine — in
a report. A synthetic file that reproduces the behaviour is enough.

There is no bounty programme and no formal response SLA. A confirmed report is fixed on
`dev`, released as a new tag, and named in `CHANGELOG.md` with the version that carries the
fix.

## 8. Supported versions

The latest release tag on `main`. `0.x` releases are supported until the next minor; a
security fix is released as a patch on the newest line and, where it applies, noted for the
older one.

## 9. Hardening an application built on this foundation

1. Keep `unsafe_code = "forbid"` and the audit list — they are the cheapest guarantees.
2. Do not add `vn-net` unless the product genuinely needs a socket; if it does, say so in
   the application's `SECURITY.md` in the same words this document uses.
3. Treat a path from a file or a user as untrusted: resolve it, refuse `..`, and prefer a
   handle over a path where the operating system allows it.
4. Run as the signed-in user. Elevation, where an application needs it, is its own decision
   with its own warning.
5. Verify a download against a hash the release publishes, not one the download supplied.
6. Keep the data folder inside the per-user directory; a shared or synced folder widens who
   can read it.
7. Draw from the core rather than around it. A `format!` inside a loop over visible rows is
   where the allocation and the deceptive character both get in; `vn_core::text` returns a
   borrowed string for the common case, and a type that is `Copy` cannot be surprising.
