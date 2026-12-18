# Helm interface — remaining plan

**Status (2026-12-18):** U1.1a–U1.8, the actual Helm six-column board, the control/theme
polish and the U1–U5 interaction rows are delivered on `dev`: per-control modulation (item 4),
the waveform selectors, the filter header power toggle, the Info-panel extras and the
four-column patch browser are in place. This file keeps only what is still open; the historical
phase log is in `CHANGELOG.md` and git history. The widget/panel inventory is
[`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md), the full non-UI port gap register is
[`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md), current behavior is
[`AUDIO-UI.md`](AUDIO-UI.md), and the engine reference is [`AUDIO-HELM.md`](AUDIO-HELM.md).

## Delivered baseline

- The Synth page follows Helm's six-column board above 1,050 px: three 2-column groups on top
  (oscillators above split Sub/Mixer; feedback above filter with the modulation matrix; effects
  above extra modulation and the arpeggiator), three wide envelopes, an LFO/step row, and the
  2/6 voice + 4/6 keyboard footer.
- All descriptor-bound controls remain reachable through cards, menus and dialogs; the page is
  captured in dark, light, reference and narrow states.
- U1.8 added the per-control modulation highlight, page-based modulation manager, dedicated
  modulation slider, formant tuner and text sliders; the control polish added the grab-hand
  ADSR editor, curve-only visualisations, light-theme contrast, larger `…` triggers and themed
  scrollbars.
- U1–U5 added the click-cycling waveform selectors, the filter header power toggle, per-control
  modulation badges/menus/drag, the Info panel with Animate Graphics and window size, and the
  four-column bank/folder/patch/info patch browser. Item 4 below is delivered; the remaining
  numbers are kept stable so earlier references stay readable.

## What is left

### H1 — Helm's separate modules

1. **Five effect modules.** Distortion, Delay, Reverb, Formant and Stutter as separate cards
   with their controls always visible and a power toggle in each header. The rail plus
   click-to-open inspector remains a fallback, not the primary Helm-like path.
2. **Three LFO cards.** `MONO LFO 1`, `MONO LFO 2` and `POLY LFO` as separate cards with a
   graph, frequency/tempo control and depth.
3. **Keyboard Mod card.** Helm's six sources (Aftertouch, Mod Wheel, Note, Pitch Wheel,
   Velocity, Random) in a 2×3 card. Move the other sources into per-control menus or a
   secondary drawer.

### H2 — Helm's control model

4. ~~**Per-control modulation icons.**~~ Delivered in U3: a source badge, a right-click
   connect/disconnect/remove-all menu, a drag-to-adjust gesture and double-click removal, in
   addition to the page manager and matrix.
5. **Envelope shape.** A larger envelope graph with A/D/S/R bar controls beside it instead of
   the 2×2 rotary knob cluster.
6. **Oscillator display.** One combined display for both oscillator shapes, with the MOD
   control between them, and aligned control rows below.
7. **Power toggles in module headers** for the separate effect cards and other bypassable
   modules. The filter header toggle is delivered; the five effects already expose bypass
   switches in the rail, and those become header toggles when H1 separates the cards.

### H3 — Helm chrome and proportions

8. **Top bar.** Bring the patch viewer, volume meter, scope, BPM and ARP strip into one Helm-like
   instrument bar; move the vn-core device transport into a compact menu or status popover.
9. **Centered module headers.** Plain centered uppercase titles; keep metadata and explanations
   in hover/accessible labels instead of the title row.
10. **Footer split.** The Helm footer is voice controls (2/6), keyboard (3/6), then a separate
    Portamento module (1/6); the current footer is 2/6 voice + 4/6 keyboard.
11. **Move non-Helm extras out of the main board.** The standalone ARP card, Voice · Analysis
    and the matrix table should become secondary views/tabs or drawers.
12. **Full-window patch browser.** Helm's browser owns most of the window rather than a compact
    centered modal. The four-column bank/folder/patch/info layout is delivered in U5; the
    remaining work is the window-sized layout rather than a centered dialog.

### H4 — Presentation options

13. **Synth focus mode.** A view that hides the vn-core rail/top bar so the audio window has
    Helm-like full-window proportions.
14. **Optional neutral Helm skin.** A grey theme variant; the vn-core theme stays the default.

## Constraints

- Do not copy Helm source, assets, patches or layout code; use the actual Helm screenshots as
  the structural reference only.
- Keep the vn-core theme, fonts and accessible controls as the default; every existing control
  must remain reachable.
- Keep the audio render path allocation, lock, log and block free; UI work is control-side.
- Preserve the responsive fallbacks below 1,050 px and the 100/125/150/200% scaling, narrow,
  light/dark and modal-header tests.
- A change is complete when its headless tests pass, `cargo xtask ci` is green, the real-window
  captures are refreshed, and the docs reflect the new remaining gap count.

## Acceptance for each remaining item

- [ ] A test names the new interaction or module boundary.
- [ ] All descriptor-bound controls stay reachable and accessible.
- [ ] Dark and light captures show the change; narrow layouts still fit.
- [ ] `AUDIO-HELM-PARITY.md` removes the delivered row and keeps the remaining list honest.
