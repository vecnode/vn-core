# Helm parity — what is left

**Status (2026-12-18):** the actual Helm six-column board, the U1.8/widget-polish work and the
U1–U5 interaction rows are delivered on `dev`; per-control modulation (H4) is now part of the
board, while the full-window browser (H12) and the remaining chrome/presentation rows are open.
The historical parity inventory was removed from this file; what remains is the open UI
difference list. The execution plan is [`AUDIO-UI-PLAN.md`](AUDIO-UI-PLAN.md), the full Helm port
register (engine, MIDI, patches, host and verification gaps) is
[`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md), current behavior is
[`AUDIO-UI.md`](AUDIO-UI.md), and the engine reference is [`AUDIO-HELM.md`](AUDIO-HELM.md).

The structural reference is the official Helm screenshot:
<https://tytel.org/static/images/helm_screenshot.png> (from <https://tytel.org/helm/>). No Helm
source, skin, patch or other GPL asset is committed.

## Already matched

- Six-column macro layout: oscillators above split Sub/Mixer, feedback above filter with the
  modulation matrix, effects above extra modulation and the arpeggiator, three envelopes across,
  then LFO/step and the 2/6 voice + 4/6 keyboard footer.
- Descriptor-bound controls for oscillators, sub/mixer, envelopes, filter, LFOs, step sequencer,
  modulation, effects, voice/expression and keyboard; every existing control stays reachable.
- Grab-hand ADSR handles, curve-only wave/filter/LFO previews, compact modal headers, doubled `…`
  hit width, light-theme contrast, themed solid scrollbars, and the actual Helm board order.
- Per-control modulation: a selected source highlights its destinations, a route badge appears
  on modulatable controls, a right-click menu connects/disconnects/removes all routes, dragging
  adjusts the selected source's depth, double-clicking removes it, and the matrix/manager still
  lists every route. The X/Y formant axes carry the same menu.
- Waveform selectors cycle on primary/secondary click; the filter card has a top-left power
  button; the Info panel carries Animate Graphics, window size, audio output and active MIDI
  inputs; the patch browser has Banks, Folders, Patches and Patch info columns.
- The real-window dark, light, reference and narrow captures are in [`screenshots/`](screenshots/).

## Remaining differences

| # | Remaining gap | Current | Helm target |
| --- | --- | --- | --- |
| H1 | Effects are one card | Five-node rail with click-to-open inspector | Distortion, Delay, Reverb, Formant and Stutter as separate cards with inline controls and header power toggles |
| H2 | LFOs are one card | Three sub-cards inside one LFO card | Separate `MONO LFO 1`, `MONO LFO 2` and `POLY LFO` cards |
| H3 | Extra modulation exposes every source | 15 source buttons | `Keyboard Mod` with Helm's six sources; other sources through per-control menus/secondary drawer |
| H5 | Envelope widgets | Wide graph plus 2×2 ADSR knobs | Larger graph with A/D/S/R bar controls beside it |
| H6 | Oscillator visual | Two stacked oscillator wave previews | One combined display for both oscillator shapes with the MOD control between them |
| H7 | ARP placement | Standalone card in the top-right group | Helm's ARP strip in the top bar |
| H8 | Top bar | Patch/output/controls bar with device transport | Patch view, volume meter, scope, BPM and ARP strip in one compact top bar |
| H9 | Card headers | Left title, metadata and info control | Plain centered uppercase module titles |
| H10 | Footer | 2/6 voice + 4/6 keyboard | Voice controls, keyboard and a separate Portamento module (2/6 + 3/6 + 1/6) |
| H11 | Extra board cards | Matrix, Voice · Analysis and ARP card stay on the main board | Move them to secondary views/drawers |
| H12 | Patch browser | Four-column bank/folder/patch/info modal | Full-window browser layout |
| H13 | Window chrome | App rail/top bar always visible | Optional Synth focus mode with Helm-like proportions |
| H14 | Skin | vn-core theme (dark/light) | Optional neutral grey Helm-style variant; vn-core remains the default |

These are ordered in [`AUDIO-UI-PLAN.md`](AUDIO-UI-PLAN.md) as H1–H4 delivery groups.

## Accepted deferrals

- **Copied Helm chrome/skin:** the vn-core theme, fonts and egui typography remain the default;
  only geometry, hierarchy and interaction are matched.
- **Full-window modulation modal:** the page-based manager remains the accepted workflow.
- **Engine-law deltas:** the measured engine differences are recorded in the engine history,
  not treated as UI defects.
- **Exact Helm window rather than vn-core shell:** the app keeps its rail/top bar unless the
  optional Synth focus mode (H13) is delivered.
