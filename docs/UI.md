# The design system

One look for four applications, with one variable: the accent family. This page is the
contract a new `vn-*` application is held to, and the reason a screenshot of one product is
recognisably a screenshot of the suite.

## What varies, and what does not

An application supplies a [`vn_ui::theme::Brand`]:

```rust
pub const BRAND: Brand = Brand {
    name: "vn-finance",                     // the top bar, the title bar
    tagline: "A local tax assistant.",      // the line under it
    accent: Accent::TEAL,                   // one of four tested families
    mark: Mark::TEAL,                       // the crystal's inlay
    geometry: Geometry::SPACIOUS,           // window, rail, margins
};
```

Everything else is shared:

- the 30-token neutral palette, identical in all five products;
- the type scale and the two embedded typefaces;
- spacing, radii, the rail, the top bar, the page header, the notice, the modal;
- the icon set and the suite crystal;
- the contrast tests.

The shared half is a value, not a set of globals. `vn_ui::theme::Theme` is the palette,
the type scale, the spacing, the radii and the geometry in one `Copy` struct;
`theme(ctx)` returns the one in force, and an application that disagrees with a number
builds its own and calls `apply_theme(ctx, &theme)`:

```rust
let mine = Theme {
    geometry: Geometry { top_bar: 64.0, ..Geometry::COMPACT },
    ..Theme::new(&BRAND, dark)
};
vn_ui::theme::apply_theme(ctx, &mine);
```

Every widget reads `palette(ctx)`, which is `theme(ctx).palette`, so a customised theme
and the kit cannot disagree. The value is `Copy` and `theme(ctx)` is a lookup in the
context's temp store: reading the theme on a paint pass allocates nothing.

Four accent families ship: `TEAL` (the personal assistant), `EMBER` (the cleaner), `AZURE`
(the launcher) and `CRIMSON` (the accountant). A fifth is a value, not a file: add an
`Accent` constant with light and dark variants, and the tests in `vn-ui::theme` will hold
it to the same WCAG floor as the others.

## Colour

Two modes, one token per role. The palette is built from the brand, so a component never
names a hex value.

| Group | Tokens | Use |
| --- | --- | --- |
| Surfaces | `bg`, `surface`, `surface_2`, `surface_3` | page, card, quiet fill, quiet fill's fill |
| Lines | `border`, `border_2` | hairline, control boundary |
| Text | `text`, `text_2`, `text_3`, `text_4` | primary, secondary, muted, micro-label |
| Accent | `accent`, `accent_2`, `accent_fg`, `accent_bg`, `accent_border` | links, active rail item, primary button, tint |
| Status | `ok`, `warn`, `danger`, `slate`, each with `_bg` and `_border` | pills, notices, meters |
| Tool | `tool`, `tool_bg`, `tool_border` | a line a tool produced, not a status |
| Chrome | `scroll`, `scroll_hover` | the scroll handle, which must be findable |

The floors are tests, not intentions:

- every text pair clears **4.5:1** on every surface it is drawn on;
- a control boundary and the scroll handle clear **3:1** (WCAG 1.4.11);
- the primary button's label clears **4.5:1** on its own fill, in every accent, in both
  modes.

The preference is **pinned**: choosing light or dark sets the egui theme as well as the
visuals, so a desktop switching at dusk cannot repaint a window that was told to stay
white. A profile with no preference file opens **dark**, which is the first frame the four
applications show; light is a choice, and it is persisted.

The native title bar is told once more after the first focused frame, because on Windows
the message egui sends with frame zero reaches the title and not the caption. Two tests
hold this: one asserts the exact `SetTheme` command per frame in `vn-ui::theme`, and one
draws the chrome headlessly and asserts the top bar's fill is the palette's `surface` on
its first frame in `vn-shell::chrome`.

Scroll bars are solid theme chrome: 12 px wide, 2 px corner radius, a 36 px minimum handle, and
the `scroll`/`scroll_hover` tokens for the handle. The same style covers vertical and horizontal
scroll areas, so a bar reads as a rectangle of the theme rather than an egui default.

## Type

Two faces, embedded: **Inter** (regular and semibold) and **JetBrains Mono**, both under
the SIL Open Font License 1.1. egui's own families stay behind them for glyphs the suite
does not carry.

| Token | Size | Use |
| --- | --- | --- |
| `PAGE_HEADING` | 21 | the page's name |
| `SECTION_TITLE` | 17 | a section within a page |
| `FIGURE` | 24 | the one number a page is about |
| `FIGURE_SMALL` | 18 | a figure inside a card |
| `FIGURE_ROW` | 16 | one of several numbers in a column |
| `BODY` | 13.5 | prose |
| `BODY_SMALL` | 12.5 | secondary prose, buttons |
| `CAPTION` | 12 | captions |
| `MICRO` | 11 | uppercase micro-labels; the floor |
| `MONO` | 11.5 | paths, logs, code |

Nothing is below 11 px. `TypeScale` names sixteen roles — `Display`, `PageHeading`,
`PageTitle`, `PageSubtitle`, `Title`, `SectionTitle`, `Body`, `BodySmall`, `Label`,
`Caption`, `Micro`, `Mono`, `Figure`, `FigureSmall`, `FigureRow`, `DialogTitle` — and
`theme.font(role)` / `theme.strong(role)` resolve one. `text_styles(heading)` remains the
five-style table egui itself asks for; a dialog asks for a smaller heading rather than
defining a second scale.

## Spacing and geometry

`Spacing::SUITE` is the 4-pixel scale every margin and gap comes from (4, 8, 12, 16, 24,
32). Radii are `4` for a small control, `6` for a card and `10` for a large surface.
The default rail is `264` wide with a `64`-point foot, the content margin `20`, the page
`1440` at most, the window `1400 × 900` starting and `980 × 740` at minimum.
`Geometry::COMPACT` is the tighter variant for a tool with few pages. A brand that needs a
different window says so in its geometry rather than in the chrome.

`vn_shell::geometry` remembers the window between runs: the outer position, the inner size,
and whether it was maximised or fullscreen. The arithmetic is pure and clamped to the
monitor, so a window saved on a monitor that no longer exists comes back where it can still
be grabbed. A new profile opens the brand's start size; the first move is written to
`window-geometry.json` 400 ms after it stops, not on every frame. `WindowState` is the
controller: `center`, `maximize`, `fullscreen`, `restore`, `minimize` and `focus` are its
vocabulary, and Settings in the reference application exercises them.

## The vocabulary

From `vn_ui::widgets`, all taking `&str` and palette values, never a domain type:

| Group | Functions |
| --- | --- |
| Structure | `card`, `section`, `capped`, `lead`, `empty`, `separator` |
| Text | `micro_label`, `caption`, `footnote`, `figure`, `icon_label` |
| State | `pill`, `badge`, `severity`, `count`, `meter`, `Tone` |
| Actions | `button`, `button_enabled`, `primary_button`, `primary_button_enabled`, `ButtonKind`, `button_with`, `button_with_full`, `icon_button`, `icon_toggle`, `chip` |
| Data | `Kpi`, `kpi_rows`, `kpi_grid`, `Def`, `defs`, `notes`, `table`, `Cells`, `Column` |
| Input | `field`, `search_field`, `path` |

`Tone` is `vn_core::notice::Tone`: a notice and a pill describe the same six meanings, so
there is one vocabulary and the kit only decides how each is drawn
(`colours(tone, &palette)`).

The chrome's words are `vn_ui::labels::Labels` — theme chip, dismiss, close, the privacy
line and the telemetry line — so a window that speaks another language supplies six
strings instead of forking the shell. `Chrome::with_labels` installs them; `Chrome::new`
uses `Labels::ENGLISH`.

## Charts

`vn_ui::chart` draws the three charts a page usually needs, from borrowed data and the
palette:

| Builder | What it draws |
| --- | --- |
| `LineChart::new(&series)` | one or more `Series` of `Point`s, a grid, an axis, an optional fill, a fixed or computed range |
| `BarChart::new(&values)` | one bar per category, an optional label per bar, a baseline that crosses zero |
| `Sparkline::new(&values)` | a line with no axes, for a KPI or a table cell |
| `sparkline(ui, &values)` | the one-line form of the sparkline |
| `SpectrumChart::new(&bins, bin_hz)` | a log-frequency dBFS spectrum with an optional peak marker and label; `spectrum(ui, &bins, bin_hz)` is the one-line form |

A `Series` is `label`, `points` and an optional colour; `ChartStyle::from_theme` supplies the
palette's line, fill, grid and text colours. The builders are values: build one for the
frame, call `show(ui)`, and read `ChartResponse` for the range and the number drawn. The
module owns no cache, reads no clock and opens no file; a non-finite point is skipped and a
long series is sampled to a fixed cap rather than allowed to grow the frame.

## The canvas

`vn_ui::nodes` draws and edits a `vn_graph::Graph`. The application owns the graph, the plan
and the report; `show` borrows the graph for one call and returns a `CanvasResponse`:

```rust
let response = vn_ui::nodes::show(ui, &mut graph, &mut state, &registry, &style);
if response.change.topology { /* rebuild the plan */ }
if response.change.payload  { /* evaluate again, if it is live */ }
```

| Piece | What it is |
| --- | --- |
| `Transform` | pan and zoom in graph space, clamped to 0.25–2.0, a non-finite value replaced by the identity |
| `CanvasStyle` | `Metrics` plus the palette's card, border, text, accent, ok and danger colours; one place, resolved from `Theme` |
| `node_rect`, `pin_pos`, `hit_test` | the geometry, pure and testable with no egui context |
| `show` / `show_with_report` | the frame and the gestures; the report form draws the last values beside the output pins |
| `palette`, `inspector`, `outline` | the panels: create, edit and navigate without a pointer |
| `CanvasState` | transform, selection, gesture, notice, the 100-command `History` and the galley cache |

What the canvas does not do is draw a picture and call it an interface. The outline is a
focusable list of every node in the accessibility tree, so a graph can be navigated and edited
from a keyboard; the canvas itself carries a label and a focus ring. A node outside the visible
rectangle is skipped before any text is measured, and a still frame lays out no text at all.

The reference application's **Canvas** tab is this module in a page: the palette, the canvas and
the inspector in three columns when the window is wide, and the canvas with one chip-selected
panel under it when it is not.

The document is not the canvas's: `vn_graph::GraphFile` is the wire shape and the application
writes it with `vn_platform::store::JsonFile` under its own path policy.

## The shell

The chrome is `vn-shell`, not a style guide: the top bar, the rail (grouped, with badges
and `Ctrl/Cmd+1..9`), the page header, the notice toast and the scroll reset are drawn
once. A page draws only its content, inside the page header, and returns actions.

The rail is painted, but it is not a picture: each row is a `WidgetInfo::selected` button
in the accessibility tree, focusable with `Tab`, activated by `Enter` or `Space`, with a
focus ring. A test reads the tree and asserts the labels, so a regression there fails the
gate rather than reaching a screen-reader user.

## Audio instrument views

`vn_ui::audio` (behind the `audio` feature) draws the synth-specific views with
`egui::Painter`/`Shape`: the rotary `Knob` (accent, amber and small variants), the vertical
`LevelBar`, `WaveView`, `FilterResponseView`, `FormantResponseView`, `EnvelopeView` and
`EnvelopeEditor`, `LfoView`, `ScopeView`, `StepSequencerView` and `StepSequencerEditor`,
`ModMatrixView`, `ModMeterView`, `ModSourceButton`, `ModulationOverlay`, `XyPad`, `VoiceMeter`
and the playable `KeyboardView`. Every view is a value for one frame built from parameters,
borrowed samples or a row list; none touches the engine, an audio callback or a lock. The wave,
LFO, filter and formant previews use the pure preview helpers in `vn-audio`; the keyboard returns
`KeyboardEvent` values for the page's allocator. Generic cards, buttons, dropdowns and sliders
stay in the kit. The Helm panel/widget inventory and its explicit deferrals are in
[`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md).

## The Audio page

The reference application's Audio page exposes the **Synth** instrument surface in the 0.5.7
release over a 32-voice prepared voice graph with a live 1–32 polyphony limit. The
Audio screen is its own full-width surface: no shell page heading and no one-tab strip, with one
compact status/device bar above the instrument bar. The older **Signal & mixer** (engine test
bench) and **Analysis** (spectrum, device, latency and diagnostics) views are reached from the
Info panel, with a **← Synth** button back to the instrument. The Synth surface's keyboard, allocator, two shared
LFOs plus one per-voice LFO, three envelopes, route-based
modulation matrix with a source/target/depth editor, source chips and live source meters,
oscillator (with noise, sub octave
and feedback amount/transpose/tune), envelopes (with delay/hold/curve and draggable ADSR),
per-voice filter (with 12/24 dB and shelf types, pass blend, shelf gain, drive, invertible
keytrack and envelope depth), aftertouch, pitch bend and range, the five-node effects chain,
the tempo-synced step sequencer, the arpeggiator, the version-3 route patch strip over the local
bank and an embedded 24-patch original factory bank, the MIDI/MPE byte parser/router, the
multi-select MIDI input list with MIDI Learn, selected-voice envelope analysis and output
scope are live; the worker opens every selected operating-system MIDI port and re-enumerates
them, while a hardware capture is not part of the automated tests. The Signal Deck rail and
optional focus mode are the current Synth surface (the shell rail remains visible by default),
and the patch browser exchanges `.helm`/`.helmbank` files and edits author, licence and folder
metadata; the conversion limits are in [`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md). The footer
splits 2/6 Voice · Dynamics, 3/6 Keyboard and 1/6 Portamento; the
keyboard carries a Hold latch that shares the sustain state. The knob's margins are density-aware: a
tight row reduces its top/side padding and label/value depth before stepping the dial down, and
the 24 px hit target, descriptor label and accessible value survive at every size. The U1.8
parity widgets (`ModulationHighlight`, `ModulationSlider`, `FormantTuner`, `TextSlider`) and the
refreshed captures are recorded in [`AUDIO-UI.md`](AUDIO-UI.md) and
[`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md). Plugin hosting is deferred. [`AUDIO-UI.md`](AUDIO-UI.md) records
the implementation, the design
reference is [`mockups/audio-signal-deck.html`](mockups/audio-signal-deck.html) with its dark
and light captures, and the Signal and Analysis screenshots are in
[`screenshots/audio-signal.png`](screenshots/audio-signal.png) and
[`screenshots/audio-analysis.png`](screenshots/audio-analysis.png). The older `audio-helm` and
`audio-studio` mockups were retired when the Signal Deck became the Audio design reference. The
page uses compact summary rows for the engine facts, the mockup's two-line tab strip, signal
lane, voice/level columns and analysis cards; the rows stay readable at narrow widths where
four large cards would have pushed the page sideways.
The spectrum is drawn by the new `vn_ui::chart::SpectrumChart` widget from `vn-audio-analysis`
bins, fed by a bounded `vn-audio-io` output tap; `vn-audio` still has no FFT API. The page
follows the same palette, type and table rules as the rest of the kit, uses a slightly smaller
type step inside its dense cards, and keeps declared, measured and absent values separate.

## Rules of thumb

- A page is a heading, a subtitle and content. It does not draw its own title or divider.
- A destructive action is a confirmation, not a toast, and the sentence says exactly what
  will happen.
- A notice is one sentence and one tone; it does not ask a question.
- A number that matters is a `figure`, not body text.
- A table is `widgets::table`, not hand-rolled columns: that is where right alignment,
  empty cells and the header row are decided.
- A control scales by tightening its own margins, gaps and label rows before it wraps or is
  hidden: keep a 24 px minimum hit target and the same descriptor, value and accessible label
  at every size. The audio knobs, cards, mixer bars and fixed columns follow this rule.
- A select is `widgets::dropdown` and a decimal slider is `widgets::slider_f64`: egui's
  neutral-grey controls are not part of the kit's surface language.
- If a widget is needed by two applications, it moves here; if by one, it stays there.
