# Factory presets

`factory.json` is the vn-core factory bank: **24 original Synth patch examples** written for
this repository's own instrument. They are not copies, conversions or derivatives of another
synthesizer's factory patches, and they carry no third-party author or licence fields. The
bank is licensed under the repository's licence (AGPL-3.0-only); the audio crates remain MIT.

The reference application embeds this file at build time into its patch browser. The browser
lists the factory names together with the patches saved in the user's local bank; a saved
patch with the same name shadows the factory version, and the factory bank itself is never
written to disk.

## What is in the bank

| Patch | Character |
| --- | --- |
| Glass Horizon | wide unison pad with slow filter movement and a long reverb |
| Neon Reed | bright pulse/saw lead with delay and a small filter-envelope bite |
| Rubber Bass | square/sub bass with portamento and a quick filter envelope |
| Submerge | deep sine/sub bass with a dark resonant low-pass |
| Arcade Stairs | pulse arpeggio with an up-down pattern and a short delay |
| Bellwether | sine/triangle FM bell with a long natural decay |
| Copper Flute | soft triangle/flute voice with a small vibrato and noise |
| Glass Choir | detuned band-pass choir with two slow LFOs |
| Tape String | unison saw string with slow attack and reverb |
| Pluck Circuit | short saw/square pluck with a steep filter envelope |
| PWM Drift | pulse-width pad with drifting slow modulation |
| Formant Ghost | saw voice through the formant effect with a dark vowel |
| Stutter Machine | rhythmic stutter tail over a short saw pluck |
| Random Walk | noise and sample-and-hold/smooth-random LFOs |
| Sequencer Pulse | step-sequencer pattern modulating the filter cutoff |
| Velocity Keys | velocity-sensitive keys patch with delay and reverb |
| Deep Pad | dark, slow unison pad with a long release |
| Shimmer Lead | unison lead with delay/reverb shimmer |
| Hard Sync | hard-synced second oscillator, distortion and drive |
| Soft Horn | slow-rising horn with a small vibrato |
| Metal Scrape | stepped/pyramid oscillators, cross-mod, fold distortion |
| Air Synth | noise-heavy high-pass air layer with reverb |
| Night Arp | saw arpeggio with delay and reverb |
| Drop Bass | sine/sub bass with portamento and a fast filter drop |

## Schema

Each entry is a version-3 `SynthPatch` document (the same versioned control document the app
saves) with a `routes` list of `{source, target, depth}` entries. The file wraps them in
`{ "version": 1, "patches": [...] }`; the outer version is the bank format, while each patch
carries its own version. A missing field falls back to that control's default, so the presets
only carry the values that define them. A version-2 patch is migrated from its legacy fixed
`matrix_depths` when read; this bank already carries the equivalent version-3 routes. The
fields are documented by the `SynthPatch` type and the parameter descriptors in `vn-audio`;
the bank stores controls, not engine graph keys or DSP state.
