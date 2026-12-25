# Installer UI

This is the boundary for `vn-installer-ui`, the product-specific interface crate for
`VST_Craft_Installer`. The crate lives in this repository so the installer can consume one
owned interface instead of carrying its rack layout, product theme, controls and dialogs.

The decision was taken by the maintainer on 2026-12-25. Version 0.7.0 adds the workspace
scaffold and this contract. No renderer has moved yet: the first view and action types will
land with the first real surface, so their API is shaped by a consumer rather than guessed
in advance. The migration sequence is at the end of this page.

## 1. The boundary

```text
VST_Craft_Installer
  state, catalogue, downloads, files, workers, policy
                 │
                 │  borrowed view data      returned intents
                 ▼                              ▲
          vn-installer-ui ─── uses ───▶ vn-ui ───▶ egui
```

There is one rule: **the host owns the facts and the decisions; the UI crate owns how they
look and what the person can interact with.** The UI never reaches back into the installer
to ask a question or perform an action. The installer gives it a complete display model for
the frame and applies the intents it receives afterwards.

This boundary matters because egui is immediate mode. It would be easy to move drawing
functions while leaving them borrowing `InstallerApp`, its catalogue and its filesystem
helpers. That would put installer internals into a supposedly reusable interface crate and
leave the dependency pointing both ways. The view/intent split is the part that prevents it.

## 2. What each side owns

| Concern | Owner |
| --- | --- |
| Release manifest, catalogue copy, versions, installed records and scan results | Installer |
| Whether an install, update, reinstall or removal is offered, and why | Installer |
| Downloading, checksums, archive mapping, filesystem writes, uninstall and recovery | Installer |
| Running-DAW detection, privilege checks, installation-folder validation and self-update | Installer |
| Worker threads, cancellation tokens, progress and completion events | Installer |
| Persisting the theme and chosen install folders | Installer |
| Confirmation stages and any operation state that depends on policy | Installer |
| Rack-faceplate geometry, product typography and colours and custom painting | `vn-installer-ui` |
| Layout of the suite sidebar, plug-in browser, detail pane, footer and folders drawer | `vn-installer-ui` |
| Installer dialogs and their rendering, once their display data is in the view | `vn-installer-ui` |
| Search text, selected suite and plug-in, scroll focus, open folders drawer and widget focus | `vn-installer-ui` |
| Rendering tests for those surfaces | `vn-installer-ui` |
| Generic palette primitives, common widgets, icons, fonts and the modal surface | `vn-ui` |

The installer keeps the product's content and artwork. Catalogue entries, plug-in
descriptions, version strings, folder path text, emblems, previews and other product assets
are passed to the view as display data or opaque asset references. The UI crate must not
embed a second copy of the manifest or a second catalogue. Static interface wording such as
a button caption is presentation and may live with the surface that draws it; product copy
does not.

Theme control is split the same way. The installer persists the person's choice and passes
the current mode. `vn-installer-ui` owns the VST Craft tokens and how they are applied. A
look that does not fit `vn_ui::theme::Brand` stays in the product crate; it is not added as
a VST Craft special case to the generic kit.

## 3. The frame contract

The planned public shape is a long-lived UI object per window, one borrowed view per frame
and an intent queue owned by the caller. These names are working names; the first slice
freezes only the part it uses.

```rust
let view = InstallerView {
    // borrowed display data for this frame
    // ...
};
self.ui.show(ui, &view, &mut intents);
for intent in intents.drain(..) {
    self.apply(intent);
}
```

`InstallerUi` is created once and kept by the installer. It owns transient visual state and
texture caches, not domain state. Its `show` receives `&mut egui::Ui`, the immutable
`InstallerView<'_>` and a queue of owned intents. It may read its own prior-frame state, but
it may not retain references into the view after `show` returns.

`InstallerView` is assembled by the installer from domain state that it already has. It is
borrowed and display-only: no `Catalog`, no `InstalledSuite`, no manifest type, no
`PathBuf` as an instruction. Paths, status labels, versions, button labels and content are
already resolved to text or stable display identifiers. Loading, loaded and failed are
explicit view states, so the UI never interprets an empty list to mean either one.

The initial view will cover the regions the first slice paints rather than every screen at
once. Its areas are:

- product identity, version and the current light/dark mode;
- catalogue state: loading, ready with suites and plug-ins, or a display error;
- a job or operation, with progress, the current step and whether cancel is offered;
- notices and banners that the installer wants shown;
- one active app-owned overlay, when a confirmation or setup dialog is open.

Selection and search do not go back to the installer unless an intent needs them. If the
catalogue changes under a selection, the UI clamps it by stable suite or plug-in id and
keeps the rest of its visual state. A person's click on a selection alone changes what is
drawn; it is not an installer action.

`InstallerAction` is owned data because the installer applies it after drawing. The current
intents are expected to include, under whatever names the implementation settles on:

- refresh or retry loading the catalogue, and check for an installer update;
- request installation for a suite id, and request removal for a suite id;
- apply a self-update;
- set light or dark mode;
- edit or reset an installation-folder slot, or copy its displayed path;
- cancel a named operation;
- confirm or cancel the pending overlay, identified by the token the installer supplied;
- dismiss a named notice.

These are **requests**, not authorization. The installer validates every one against its
current state, because the world can have changed since the frame was drawn. In particular,
a click does not itself start an installation. The installer turns a valid install request
into the appropriate app-owned confirmation state; the next view carries that dialog and
its token. Confirmation, the running-DAW warning and the final operation remain separate
stages decided by the installer. The UI only displays those stages and returns the choice
made in them.

The UI must not return a sequence that encodes policy, such as "install, then confirm, then
delete saved files". It returns the one intent the person expressed; the host composes the
workflow.

## 4. Dependencies and checks

When rendering lands, `vn-installer-ui` depends on `egui` and `vn-ui` only. It does not
depend on `eframe`: the installer keeps the window, event loop and application trait, so
this crate is drawable in a headless `egui::Context`. It does not depend on `vn-shell`
either. The suite shell's rail, page and job-board model is a different interface from the
installer's rack, and adopting it would be a separate design change.

It must not depend on the installer, `vn-platform`, `vn-net`, `vn-sys`, `vn-audio`, `vn-doc`
or any other domain or I/O crate. It must not name `std::fs`, `std::process`, `std::net` or a
sleeping thread. No installer operation runs on the UI thread. The crate joins the
pure-crate audit, keeps the workspace's `forbid(unsafe_code)` lint, and must build without
`eframe`.

`vn-ui` remains the home for something another `vn-*` application can use unchanged. If a
widget built here becomes useful to a second product with no VST installer concepts, move
the generic mechanism to `vn-ui` and leave the product composition here.

## 5. Moving without changing the installer

The migration is deliberately not a rewrite of the installer's `rack_ui.rs`. Each step
moves a complete surface and the view/action fields only it needs:

1. **A thin vertical slice.** Add the view/intent envelope and move one small repeated
   surface with its light and dark states. Prove the host can render it from borrowed data,
   receive an intent, and stay in control of the resulting work. This also settles how
   textures are referenced and where fonts and the product theme are installed.
2. **The browsing surface.** Move the suite sidebar, plug-in browser, detail pane, search
   and preview layout. Selection and search become UI-owned; suite and catalogue data remain
   installer-owned.
3. **The stateful surfaces.** Move the folders drawer, confirmation and warning dialogs,
   progress, notices, the setup offer and self-update controls. Their display state comes
   from the installer; each decision returns as a single intent.
4. **The hand-off and cleanup.** The installer keeps only its domain, adapters, eframe
   startup and the mapping from its state to the view and intents. Remove the replaced
   source and do not keep a second copy of the theme or controls.

Each slice keeps behaviour and visual output unchanged unless a redesign is part of that
change. Use the installer's local-manifest captures in light and dark mode as the visual
comparison and its existing headless interactions as the behavioural guard. The UI's own
widget and layout tests move here and run with `vn-ui-test`. A screenshot is acceptance
evidence, not the first test.

The installer continues to own screenshots, release packaging and end-to-end installation
tests. Moving code into a dependency does not promise a smaller binary; the objective is a
smaller product-owned codebase and one place that owns the interface.

## 6. What this is not

- It is not a general installer framework and does not add installer screens to `vn-ui`.
- It is not a second source of catalogue data, product assets, validation or operation
  policy.
- It is not a new window runtime and does not move `eframe`, platform detection or threads.
- It is not a visual redesign. The rack remains the rack while ownership changes.
- It is not published to crates.io yet. The package stays `publish = false` until the first
  real consumer has exercised the API.

The one-consumer exception is recorded in [`PLAN-NODES.md`](PLAN-NODES.md) section 4 and in
the 0.7.0 changelog. The cost is a product-specific crate in a shared repository and an API
that the installer will reshape while it moves. The boundary above, the purity audit and the
rule that `vn-ui` stays domain-free are the limits on that cost.
