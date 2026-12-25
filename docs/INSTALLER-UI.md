# Installer UI

`vn-installer-ui` is the product-specific interface crate for `VST_Craft_Installer`. It lives
in this repository so the installer can consume one owned interface instead of carrying its
rack layout, product theme, controls and dialogs.

The maintainer approved the boundary on 2026-12-25. Version 0.7.0 added the workspace
scaffold; 0.8.0 contains the real renderer after the installer cutover. This page records the
boundary the code is held to and what moved.

## 1. The boundary

```text
VST_Craft_Installer
  state, catalogue, downloads, files, workers, policy
                 │
                 │  InstallerView snapshot        Vec<Intent>
                 ▼                                    ▲
          vn-installer-ui ─── depends on ───▶ egui
```

The host owns the facts and the decisions; the UI crate owns how they look and what the
person can interact with. The UI never reaches into the installer to ask a question or
perform an action. The installer resolves a complete display snapshot for the frame and
applies the requests it receives afterwards.

This split matters because egui is immediate mode. Moving drawing functions while they still
borrowed `InstallerApp`, its catalogue or its filesystem helpers would put installer
internals into the interface crate and leave the dependency pointing both ways. The
view/intent split is what prevents that.

## 2. What each side owns

| Concern | Owner |
| --- | --- |
| Release manifest, catalogue copy, versions, installed records and scan results | Installer |
| Whether an install, update, reinstall or removal is offered, and why | Installer |
| Downloading, checksums, archive mapping, filesystem writes, uninstall and recovery | Installer |
| Running-DAW detection, privilege checks, installation-folder validation and self-update | Installer |
| Worker threads, cancellation tokens, progress and completion events | Installer |
| Persisting the theme and chosen install folders | Installer |
| Confirmation stages and operation state that depends on policy | Installer |
| Preview decoding cache and product artwork loading | Installer |
| Resolving domain state into `InstallerView` display values | Installer adapter |
| Rack-faceplate geometry, product typography and colours and custom painting | `vn-installer-ui` |
| Suite sidebar, plug-in browser, detail pane, preview pane, footer and folders drawer | `vn-installer-ui` |
| Install, setup, removal and running-DAW overlays and banners | `vn-installer-ui` |
| Search text, selected suite and plug-in, scroll focus, open folders drawer and widget focus | `vn-installer-ui` |
| Local checkbox choices inside the setup and removal prompts | `vn-installer-ui` |
| Palette contrast and layout-helper tests | `vn-installer-ui` |

The installer keeps the product's content and artwork. Catalogue entries, plug-in
descriptions, version strings, folder path text, emblems, previews and other product assets
are resolved by the installer into display text or texture handles. The UI crate does not
embed a second copy of the manifest, catalogue or preview cache.

Theme control is split the same way. The installer persists the person's choice and passes
the current appearance through egui's theme. `vn-installer-ui` owns the VST Craft palette,
Schibsted Grotesk type scale, icons and how they are applied. The generic `vn-ui` kit keeps
its own suite design and is not changed for this product.

## 3. The frame contract

```rust
let view = app.installer_view(ctx);
let mut intents = Vec::new();
app.ui.show(ui, &view, &mut intents);
app.handle_intents(intents, ctx, frame);
```

`InstallerUi` is created once and kept by the installer. It owns transient presentation
state and no domain state. Its `show` receives `&mut egui::Ui`, an `&InstallerView` and a
queue of owned `Intent` values. It has no reference to the installer.

`InstallerView` is an owned, display-only snapshot assembled by `src/app/view.rs`. It is
rebuilt for each frame from already-resolved values: no `Catalog`, no `InstalledSuite`, no
manifest type and no filesystem path used as an instruction. The one-frame allocation is the
same trade the previous rack code made when it cloned the catalogue for each frame, and it
keeps the boundary free of lifetimes that could leak domain borrows into the crate.

The view covers the whole interface:

- product identity, version and application artwork;
- catalogue state: loading, ready with suites and plug-ins, or a display error;
- a job with its progress, step and cancel affordance;
- notices and banners;
- activity log and install-folder rows;
- loaded or failed preview textures by stable name;
- app-owned overwrite prompts in display order.

Selection and search stay in `InstallerUi` unless an intent needs them. If the catalogue
changes under a selection, the UI clamps it by stable suite or plug-in name and keeps the
rest of its visual state. Clicking a selection alone changes what is drawn; it is not an
installer action.

`Intent` is owned data because the installer applies it after drawing. It covers refreshing
the catalogue, requesting install or removal, confirming or cancelling prompts, setting the
theme, editing folder slots, copying or opening a path, clearing the log, cancelling the job,
opening a URL and requesting a preview.

These are **requests**, not authorization. The installer validates each one against current
state, because the world can have changed since the frame was drawn. A click does not start
an installation. The installer turns a valid install request into its confirmation state;
the next view carries that prompt. Confirmation, the running-DAW warning and the operation
remain separate stages decided by the installer.

The UI does not return a sequence that encodes policy. It returns the request the person
expressed; the host composes the workflow. Preview loading follows the same rule: the UI
emits `Intent::PreviewRequested` and never decodes or touches an image itself.

## 4. Dependencies and checks

`vn-installer-ui` currently depends on `egui` only, at the workspace's pinned 0.37 version.
It does not depend on `vn-ui`: the installer's rack is a distinct product design, and
replacing its palette or widgets with the suite kit would be a visual redesign rather than an
ownership move. A generic mechanism that fits both can move to `vn-ui` later; nothing in
this crate assumes it must.

It does not depend on `eframe`: the installer keeps the window, event loop and application
trait, so the crate is drawable in a headless `egui::Context`. It does not depend on
`vn-shell`; that shell's rail, page and job-board model is a different interface. It also
does not depend on the installer, `vn-platform`, `vn-net`, `vn-sys`, `vn-audio`, `vn-doc` or
any other domain or I/O crate.

The crate must not name `std::fs`, `std::process`, `std::net` or a sleeping thread. It joins
the pure-crate audit and the workspace's `forbid(unsafe_code)` lint. Its only runtime
dependency is the drawing library; fonts, preview bytes and textures are supplied by the
installer or owned as visual assets beside the crate.

## 5. What moved in 0.8.0

| Before, in the installer | After |
| --- | --- |
| `src/ui.rs`: palette, weights, icons, controls | `vn-installer-ui/src/ui.rs` |
| `src/app/rack_ui.rs`: rack, browser, preview pane, footer, folders drawer | `vn-installer-ui/src/rack.rs` |
| Install, removal, setup and DAW prompts and banners in the installer | Overlay and banner rendering in the same crate |
| Selection, search, focus and drawer state on `InstallerApp` | `InstallerUi` |
| Installer-owned UI actions | Owned `Intent` values handled in `src/app/intents.rs` |
| Installer-owned drawing and selection methods | Removed |
| Schibsted Grotesk font and licence under the installer's assets | `vn-installer-ui/assets/fonts` |

The installer keeps the catalogue and manifest modules, preview decoder and texture cache,
plugin copy and preview assets, emblems and logos, and every operation that touches files or
the network. Its `src/app/view.rs` resolves those facts into display data; `src/app/intents.rs`
translates requests back into validated operations.

The move was checked against the installer's four existing reference captures:
windows in dark and light mode, the install-all confirmation and the expanded folders drawer.
All four rendered byte-for-byte identical PNGs after the cutover. The installer's existing
headless interaction tests moved to `src/app/ui_tests.rs` and still go through the full
application; palette contrast and layout-helper tests live with the renderer.

Moving code into a dependency does not promise a smaller binary; the objective was a smaller
product-owned codebase and one owner for the interface.

## 6. What this is not

- It is not a general installer framework and does not add installer screens to `vn-ui`.
- It is not a second source of catalogue data, product assets, validation or operation
  policy.
- It is not a new window runtime and does not move `eframe`, platform detection or threads.
- It is not a visual redesign. The cutover kept the rack, tokens and strings unchanged.
- It is not published to crates.io yet. The package stays `publish = false`; a consumer pins
  an exact repository tag.

The one-consumer exception is recorded in [`PLAN-NODES.md`](PLAN-NODES.md) section 4 and the
0.7.0/0.8.0 changelog. The cost is a product-specific crate in a shared repository and a
contract that the installer can still reshape. The boundary above, the purity audit and the
rule that `vn-ui` stays domain-free are the limits on that cost.
