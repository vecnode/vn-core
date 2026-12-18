# Helm parity — the UI rows are closed

**Status (2026-12-18):** the six-column Helm board, the U1–U5 interaction rows and the
H1–H14 interface rows are delivered on `dev`. No UI difference remains open in this file. The
execution record is [`AUDIO-UI-PLAN.md`](AUDIO-UI-PLAN.md), the full Helm port register (engine,
MIDI, patches, host and verification gaps) is
[`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md), current behavior is
[`AUDIO-UI.md`](AUDIO-UI.md), and the engine reference is [`AUDIO-HELM.md`](AUDIO-HELM.md).

The structural reference is the official Helm screenshot:
<https://tytel.org/static/images/helm_screenshot.png> (from <https://tytel.org/helm/>). No Helm
source, skin, patch or other GPL asset is committed.

## Delivered

- **Board and footer** — three top groups (oscillators above split Sub/Mixer; feedback, filter
  and Keyboard Mod; five effect cards), three wide envelopes, a four-column LFO/step row, and a
  footer split 2/6 voice, 3/6 keyboard, 1/6 Portamento.
- **Separate modules** — Distortion, Delay, Reverb, Formant and Stutter are five cards with
  inline controls and a header power toggle (four in a 2×2 grid, Formant spanning below);
  `MONO LFO 1`, `MONO LFO 2` and `POLY LFO` are three cards; Keyboard Mod is Helm's six-source
  2×3 card and the remaining engine sources live in a More sources drawer and the Routes view.
- **Control model** — per-control modulation badges, right-click connect/disconnect/remove-all,
  drag-to-adjust depth and double-click removal; envelope A/D/S/R bar controls beside the graph;
  one combined oscillator display with MOD between the two shapes and aligned control rows below;
  every module header carries its power mark, with always-on modules fixed on and bypassable
  modules clickable.
- **Chrome and proportions** — one compact instrument bar with the patch viewer, output level
  bar, scope, device status popover, BPM and ARP strip; centered uppercase module titles with
  metadata and explanations in tooltips/accessible labels; the matrix and Voice · Analysis moved
  to Board/Routes/Voice secondary views; a window-sized four-column patch browser.
- **Presentation** — Synth focus mode hides the shell rail and top bar through
  `Chrome::set_focus_mode`; the optional neutral grey Helm skin applies only while the Audio page
  draws, with the vn-core theme remaining the default.
- **Interaction rows** — U1–U5: click-cycling waveform selectors, the filter header power
  toggle, the per-control modulation workflow, the Info-panel extras (Animate Graphics, window
  size, audio output, active MIDI inputs) and the bank/folder/patch-info browser.
- **Tests and captures** — the headless tests name each boundary; the dark reference, dark
  narrow and light real-window captures are in [`screenshots/`](screenshots/).

## Accepted deferrals

- **Copied Helm chrome/skin:** the vn-core theme, fonts and egui typography remain the default;
  the optional neutral skin is a local Audio-page variant, not a copied Helm skin.
- **Engine-law deltas:** the measured engine differences are recorded in the engine history,
  not treated as UI defects.
- **Patch metadata and bank import/export:** author and licence are shown as not stored and
  Helmbank import/export remains P2/P3 work in [`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md).
- **Update check:** the Info panel's Check for Updates control is disabled because X2 keeps
  `vn-net` separate from the audio application.
