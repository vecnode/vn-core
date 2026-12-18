# Helm interface — delivered plan

**Status (2026-12-18):** the Helm interface plan is closed. U1.1a–U1.8, U1–U5 and H1–H14 are
delivered on `dev`; no item in this file is open. The historical phase log is in
`CHANGELOG.md` and git history. The widget/panel inventory is
[`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md), the full non-UI port gap register is
[`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md), current behavior is
[`AUDIO-UI.md`](AUDIO-UI.md), and the engine reference is [`AUDIO-HELM.md`](AUDIO-HELM.md).

## Delivered in this pass

- **H1 — Helm's separate modules.** Distortion, Delay, Reverb and Stutter share a 2×2 grid
  with Formant spanning below; all five are separate cards with inline controls and header power
  toggles. `MONO LFO 1`, `MONO LFO 2` and `POLY LFO` are separate cards. Keyboard Mod holds
  Helm's six performance sources in a 2×3 card; the other engine sources sit in a More sources
  drawer and the Routes view.
- **H2 — Helm's control model.** Per-control modulation badges/menus/drag (U3), envelope
  A/D/S/R bars beside the graph, one combined oscillator display with MOD between the shapes
  and aligned rows below, and power marks in every module header (always-on fixed on,
  bypassable clickable).
- **H3 — Chrome and proportions.** One compact instrument bar holding the patch viewer, output
  level bar, scope, device status popover, BPM and ARP strip; centered uppercase module titles;
  the 2/6 voice, 3/6 keyboard, 1/6 Portamento footer; the matrix and Voice · Analysis moved
  into the Board/Routes/Voice secondary views; the four-column patch browser rendered
  window-sized.
- **H4 — Presentation options.** Synth focus mode hides the shell rail/top bar through
  `Chrome::set_focus_mode`; the Info panel switch enters and exits it. The optional neutral grey
  Helm skin is local to the Audio page; vn-core remains the default.
- **U1–U5.** Click-cycling waveform selectors, the filter power toggle, per-control modulation,
  the Info-panel extras and the bank/folder/patch-info browser.

## Constraints kept

- No Helm source, skin, patch or other GPL asset is copied; the official Helm screenshot is the
  structural reference only.
- The vn-core theme, fonts and accessible controls remain the default; every existing control
  stays reachable through the board, the view tabs, cards, menus or dialogs.
- The audio render path remains allocation, lock, log and block free; all UI work is
  control-side.
- Responsive fallbacks below 1,050 px and the 100/125/150/200% scaling, narrow, light/dark and
  modal-header tests remain; the real-window captures are refreshed.
- `AUDIO-HELM-PARITY.md` keeps the remaining list honest: it now records no open UI row.
