# Releasing

One tag publishes one suite release. The tag is the source of truth: the archive is built
from it, the downstream repositories pin it by name, and `cargo xtask downstream` says which
of them have moved.

## What a release is

| Artifact | Built by | Proof |
| --- | --- | --- |
| `<version>.zip` | one `release` job on Ubuntu, from the tag | the tagged repository tree |
| the tag's release notes | `CHANGELOG.md` | the section naming the version |

**One source zip, one job.** The release is the tagged repository as a zip, built once on
Ubuntu. There are no per-platform binaries, no universal launcher, no checksum rebuild and no
Windows/macOS release jobs. GitHub also keeps its own `Source code (zip)` and `(tar.gz)` for
every tag; both are the same tree.

The pull-request gate runs `cargo xtask ci` on Ubuntu only. The MSRV, API diff and
`cargo deny` workflows are manual; the release does not spend action minutes rebuilding them.
The older attached assets are removed by `release-assets.yml`, which keeps only the latest
release's zip.

## The steps

1. **Land the work on `main`.** Every change reaches `main` through a pull request whose
   `Gate` check is green; `dev` is aligned to `main` afterwards.
2. **Bump the version.** `[workspace.package] version` in `Cargo.toml`, every crate
   inherits it. Regenerate `Cargo.lock` (`cargo check` does it) and review the diff.
3. **Write the changelog section.** `Added` / `Fixed` / `Upgrading`, and an `Upgrading`
   note whenever a downstream crate must change a line.
4. **Update any documentation that names the current release.** The README no longer carries
   a downstream dependency snippet or tag pin.
5. **Run the gate.** `cargo xtask ci` from `dev`: fmt, clippy `-D warnings`, tests, the
   audits and the notices freshness check. On CI the same command runs once on Ubuntu.
   Run the platform-specific checks locally when the change is platform-specific. The
   `Quality` and Advisories workflows are manual.
6. **Open the pull request into `main`**, wait for `Gate`, squash-merge, then align `dev`
   to `main`.
7. **Tag the merge commit** — `git tag v<version> && git push origin v<version>`. The tag
   is what publishes; never tag a branch tip that `main` does not point at. The release
   workflow checks the version and changelog section and that the tag is contained in
   `main`; then it attaches `<version>.zip` — titled `<version>`, with `<version>/` as the
   archive's top-level folder — and publishes the release.
8. **Verify the release.** `gh release view v<version>` must list the source zip;
   `gh release download v<version>` must give the same tree as `git archive v<version>`.
   The `release-assets.yml` job keeps that zip only on the latest release.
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
- A release published without its source zip; the workflow creates the release with the zip
  in one call, and it refuses a tag that is not on `main`.

## The application version rule

The core follows the suite's own version (`0.3.x` through the four ports). An application
keeps its own `0.1.x` and takes a **patch** bump each time it adopts a core tag:
launcher `0.1.2 → 0.1.3`, personal `0.1.3 → 0.1.4`, finance `0.1.7 → 0.1.8`,
ranger `0.1.8 → 0.1.9`. The two numbers answer different questions — which foundation,
which product — and a downstream jump to `0.2.0` would say a product milestone that did
not happen.
