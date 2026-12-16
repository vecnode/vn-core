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
browser does not yet convert or play them; that importer is the next slice. This folder is a
source collection and a licence/attribution record, not a finished factory bank.

No Helm source, skin, font, factory image or GPL preset is copied into this repository.
