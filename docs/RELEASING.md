# Releasing

One tag publishes one suite release. The tag is the source of truth: the archive is built
from it, the downstream repositories pin it by name, and `cargo xtask downstream` says which
of them have moved.

## What a release is

| Artifact | Built by | Proof |
| --- | --- | --- |
| `vn-core-<version>-universal.zip` | one `universal` job on Ubuntu, from the tag | the tagged tree, `run.sh`, `run.bat` |
| `SHA256SUMS.txt` | the same workflow, after the archive is attached | one checksum per asset |
| the tag's release notes | `CHANGELOG.md` | the section naming the version |

**One archive, every platform.** The gate tests on Linux, Windows and macOS, but those jobs
publish nothing: the release is a single portable source zip, built once, that a person on
any of the three unpacks and runs with `cargo`. It is not one zip per platform and it
contains no binaries.

A native executable is not shipped: a binary cannot be built once and run on three
operating systems, so the archive is portable source and each application ships its own
native builds.

## The steps

1. **Land the work on `main`.** Every change reaches `main` through a pull request whose
   `Gate` check is green; `dev` is aligned to `main` afterwards.
2. **Bump the version.** `[workspace.package] version` in `Cargo.toml`, every crate
   inherits it. Regenerate `Cargo.lock` (`cargo check` does it) and review the diff.
3. **Write the changelog section.** `Added` / `Fixed` / `Upgrading`, and an `Upgrading`
   note whenever a downstream crate must change a line.
4. **Bump the README pin** (`tag = "v<version>"`) and any documentation that names the
   current release.
5. **Run the gate.** `cargo xtask ci` from `dev`: fmt, clippy `-D warnings`, tests, the
   audits and the notices freshness check. On CI the same command runs on Linux, Windows
   and macOS in parallel; the release workflow also runs the `Quality` workflow (MSRV and
   the API diff) and builds the documentation with warnings denied.
6. **Open the pull request into `main`**, wait for `Gate`, squash-merge, then align `dev`
   to `main`.
7. **Tag the merge commit** — `git tag v<version> && git push origin v<version>`. The tag
   is what publishes; never tag a branch tip that `main` does not point at. The release
   workflow asks GitHub whether the tag is contained in `main` and refuses to create a
   draft when it is not, so a tag placed on `dev` fails before anything is published.
8. **Verify the release.** `gh release view v<version>` must list the archive and
   `SHA256SUMS.txt`, and `gh release download` plus a checksum check must match.
9. **Ask the downstream repositories where they stand.**

   ```text
   cargo xtask downstream
   ```

   It prints each sibling application's version, its pinned tag and this release's tag.
   A `stale` row is the work: a one-line pin bump, a changelog line naming the tag, and a
   pull request in that repository. Nothing here edits another repository.
10. **Update `docs/PLAN.md`** (and [`PLAN-NODES.md`](PLAN-NODES.md) when the current wave
    closes) if the release changes the plan, and `docs/UPSTREAM-CANDIDATES.md` if it answers
    a candidate.

## What never happens

- A `[patch]`, a `path = "…"` or a `branch = "…"` in a committed downstream manifest.
- A tag moved after publication. A mistake is a new version.
- A release published before its archive and checksums are attached; the workflow creates
  a draft and only then publishes it.

## The application version rule

The core follows the suite's own version (`0.3.x` through the four ports). An application
keeps its own `0.1.x` and takes a **patch** bump each time it adopts a core tag:
launcher `0.1.2 → 0.1.3`, personal `0.1.3 → 0.1.4`, finance `0.1.7 → 0.1.8`,
ranger `0.1.8 → 0.1.9`. The two numbers answer different questions — which foundation,
which product — and a downstream jump to `0.2.0` would say a product milestone that did
not happen.
