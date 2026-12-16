# Helm factory preset collection

This folder starts a licensed collection of Helm's factory presets so the reference
application can grow a real preset browser and a later importer without copying the Helm
source or linking a GPL audio dependency.

## What is here

- `Factory Presets/LICENSE` — the Creative Commons Attribution 4.0 International licence text
  that accompanies Helm's factory-preset folder.
- `Factory Presets/` — **268** `.helm` patch files, preserving Helm's folder layout, file
  names, `patch_name`, `folder_name`, `author`, `license` and `synth_version` fields.
- `MANIFEST.json` — the collected patch index: source, pinned commit, authors, excluded files
  and the relative path of every collected preset.

The source is Helm's `patches/Factory Presets` directory at commit
`abdedd527e6e1cf86636f0f1e8a3e75b06ed166a`:

<https://github.com/mtytel/helm>

The collection was read on 2026-12-16. The five presets whose embedded licence is
GPL-3.0-or-later, and the one CC-BY file with no author attribution, were left out. They are
listed under `excluded` in `MANIFEST.json`; none of their contents are copied here.

## Attribution

The collected patches keep their own copyright and licence notices. The embedded authors are:

| Author | Presets |
| --- | ---: |
| Cris Owl Alvarez | 125 |
| Matt Tytel | 39 |
| Mikolis | 24 |
| Ones & Zeros | 24 |
| SF | 56 |
| **Total** | **268** |

The CC-BY 4.0 licence requires attribution; retaining each file's `author` and `license`
fields is part of the import contract. A converted `SynthPatch` must carry those fields
forward rather than replacing them with a blank author.

## Import status

These are **raw Helm `.helm` JSON patches**, not vn-core `SynthPatch` documents. The patch
browser does not yet convert or play them. This folder is a source collection and a
licence/attribution record, not a finished factory bank.

The 2026-12-16 re-audit in
[`docs/AUDIO-HELM.md`](../../docs/AUDIO-HELM.md#12-preset-readiness--a-re-audit-of-the-helm-factory-collection-2026-12-16)
measured why conversion has to wait on the modulation matrix, not on the patch parser:

- The collection has 475 modulation rows across 206 patches, at most 8 rows in one patch. The
  app's 19-row capacity is enough.
- Only 100 of those rows target a destination the matrix has any input for; 85 rows are
  directly wireable in the default Synth template (all cutoff). The other 375 rows target
  oscillator transpose/tune, oscillator/sub/noise levels, cross-modulation, formant X/Y,
  resonance, LFO and effects parameters the matrix does not own yet.
- 33 patches have every route the default graph can express, 62 have no routes, and 173 need
  at least one missing target.

The conversion order is in section 12 of the Helm note: add the audible targets and a live
route contract first, then extend `SynthPatch` with author/license/folder metadata, write the
value conversion table, convert the collection and validate all 268 files. Until then the raw
files stay licensed seeds; no converted patch is claimed to play the Helm factory sound.

No Helm source, skin, font, factory image or GPL preset is copied into this repository.
