# Where TuraPPT falls short of PowerPoint

> **Last reviewed:** 2026-10-30 · **Last updated:** 2026-11-03 · **Change:** minor (English and German interface, #15; previous: trivial (run alternate language and reflection transforms survive saves; reused slide contents scale to the destination, picker thumbnails remain a gap; previous: trivial (locked No Fill and no-outline click-through regression coverage added; No Fill hit-testing follows resolved fill instead of the presence of a style (#1621); scores unchanged))) · **Target:** Microsoft PowerPoint for Mac 16.113 (Microsoft 365)
> **Last reviewed:** 2026-10-30 · **Last updated:** 2026-12-18 · **Change:** minor (closed: Close's save prompt #60, media playback options #74, SVG text and pictures, font faces #69; a safe-graphics fallback for #40/#59; previous: minor, legacy `.ppt` import landed; its entry lists what it leaves out; previous: trivial (workflow-breaking regression fixed: Ctrl+C/X/V use the system clipboard again; #1414 to re-test on Windows; previous: trivial, run alternate language and reflection transforms survive saves; reused slide contents scale to the destination, picker thumbnails remain a gap; previous: trivial (locked No Fill and no-outline click-through regression coverage added; No Fill hit-testing follows resolved fill instead of the presence of a style (#1621); scores unchanged))) · **Target:** Microsoft PowerPoint for Mac 16.113 (Microsoft 365)

Every known shortfall, one entry each, ranked by how much it stops someone who presents with
PowerPoint from switching. This is the work list: pick from the top. Numbers are summarized in
[target-app-parity.md](target-app-parity.md); the feature-by-feature scores are in
[parity-checklist.md](parity-checklist.md). Hours are Opus 5.5 agent wall-clock hours including
tests (calibration in [target-app-parity.md](target-app-parity.md#calibration-how-the-hours-were-derived)).
`B` marks a gap that blocks **beta**. None blocks **alpha**: all six core workflows pass the
[alpha gate](roadmap.md#alpha-gate-powerpoints-core-workflows).

When a gap closes, delete its entry, update the parity doc it points to, and add a line to the
revision history.

## Ranked: the top 11

| # | Gap | Category | Beta | Hours | Doc |
|---|---|---|:-:|---|---|
| 1 | PPTX corpus is only decks we author (no PowerPoint reference renders) | File format | B | 20–35 | [file-format-parity.md](file-format-parity.md) |
| 2 | Startup crashes on some Windows GPUs (#40, #59): safe graphics is untried on that hardware | Stability | B | 1–3 | this file |
| 3 | Localization: 7 interface languages (en, de, es, fr, it, pt-BR, hi), the 5 new ones machine-assisted and not native-reviewed; no CJK, Arabic or Russian interface | Localization | B (native review; more languages) | 30–60 | [localization-parity.md](localization-parity.md) |
| 4 | Print: no printer properties (trays, print quality) or live print progress | Feature | | 1–2 | [file-format-parity.md](file-format-parity.md) |
| 5 | Image paste fails on Windows (#1414); Linux not re-checked | Feature | B | 2–4 | [ui-parity.md](ui-parity.md) |
| 6 | Two-display presenting is untried on a real projector (tested with simulated displays) | Hardware | B | 1–2 | [slideshow-parity.md](slideshow-parity.md) |
| 7 | Animations: 168 of 168 gallery effects; Drop's preset id and Zoom's Vanishing Point subtypes unchecked against PowerPoint files; 3-D effects flat; per-letter clips, masks and paths act on the whole text | Feature | B (pane) | 3–5 | [animation-parity.md](animation-parity.md) |
| 8 | Charts: Edit Data is a sheet, not Excel (the embedded workbook is updated in place only when its series run down columns); data label places are chart-wide, not per series or per point; a horizontal combo's secondary axis is not drawn | Feature | | 2–4 | [parity-checklist.md](parity-checklist.md) |
| 9 | Text 3-D: bevels and contours are drawn, approximately: ten of the twelve bevel profiles are modelled, not measured against PowerPoint; the depth's stepped copies are not inset along a bevel; Wireframe shades as matte; warped text gets no 3-D | UI/UX | | 2–3 | [ui-parity.md](ui-parity.md) |
| 10 | Chart Styles and Change Colors: the chart style and colour parts are written from the schema but not yet opened in PowerPoint (it will not mark our looks in its own gallery); Office 2016 chart types (waterfall, funnel, histogram, treemap…) save their look's fills only as far as the `chartEx` writer keeps them, with no style parts; menu items are text, not pictures | UI/UX | | 1–2 | [ui-parity.md](ui-parity.md) |
| 11 | Slides rasterize on the CPU; no performance baseline | Performance / hardware | | 15–30 | [hardware-parity.md](hardware-parity.md) |

## Stability

### Startup crashes on some Windows GPUs (#40, #59)
- **Evidence:** #59 (Intel UHD, access violation in `igvk64.dll` during Vulkan enumeration), #40
  (WordCraft, GridCraft and TuraPPT all fail on one Windows 11 PC). The DX12 default (#16) fixed
  AMD's `atio6axx.dll` crash only. Since 2026-12-18 a start leaves a marker until its graphics
  are up (`apps/turappt/src/graphics_guard.rs`); the start after one that died there uses safe
  graphics (Windows: DirectX 12 alone on WARP, its software adapter, so no Vulkan or OpenGL vendor
  driver loads), and `--safe-graphics` or `TURAPPT_SAFE_GRAPHICS=1` asks for it outright.
- **Impact:** an affected PC should crash once and then open, slower. Nobody has tried it on the
  hardware, and a crash in the DirectX 12 adapter listing itself would still loop.
- **Estimate:** 1–3 h with a tester who has the hardware. **Beta blocker** until confirmed.

### Soak memory budgets run in CI on Linux only
- **Evidence:** `crates/engine/src/soak_tests.rs` runs seeded random command sequences over a
  ~100-slide deck (validity, selection, undo/redo exactness, bounded undo, save/reopen in both
  formats every 100 steps); `TURAPPT_SOAK_STEPS` runs it long. It found a chart `clamp` panic
  that blanked whole slides. `crates/ui-egui/src/ui_soak_tests.rs` drives the whole window with
  seeded random clicks, drags, keys (plain, Ctrl, Shift), typing and scrolling over the sample
  deck, checking document validity, bounded undo/journal/thumbnail/texture caches, zero caught
  command and render panics (`Session::panics_caught`, `turappt_render::panics_caught`) and a
  mean frame under 250 ms; 4 × 3000-action runs are clean. Both soaks also sample resident memory
  (`memory-stats`: `/proc` on Linux, `GetProcessMemoryInfo` on Windows, Mach task info on macOS)
  after a quarter of the run and fail if it then grows by more than 256 MiB.
- **Impact:** long-session crash rate is sampled in CI; the RSS budget is only exercised on Linux
  (`ci.yml`), and the Windows and macOS code paths have never run in CI. The engine soak has no
  wall-time budget.
- **Estimate:** 1 h (a Windows and macOS test job; a timing budget).

## File formats

Detail in [file-format-parity.md](file-format-parity.md).

### PPTX corpus is only decks we author
- **Evidence:** every PPTX test (`crates/pptx/tests`) uses decks built in this repo; the
  2026-10-07 alpha checklist already listed this as open, and no reference renders from PowerPoint
  exist to compare against. The owned corpus checks open → save → reopen (package parts and text):
  `corpus.rs` (a talk with a table, chart, picture, link and comment; a notes master's header and
  footer), `corpus_kinds.rs` (tables, charts, animations, media, sections, several masters and
  layouts; a handout master's header, footer, date and slide number), `corpus_elements.rs`
  (comments, hyperlinks and actions, custom shows, grouped rotated objects, placeholders that
  inherit from the layout), `corpus_style.rs` (text effects, autofit, columns, vertical and RTL
  text, tab stops, line spacing, theme effects, gradient and pattern fills, 3-D bevels,
  connectors), `corpus_themes.rs` (PowerPoint-shaped themes and two masters with their layouts,
  effects, text and shape hyperlinks and actions), `corpus_charts.rs` (a combo chart with data
  labels and trendlines, a merged table with diagonal borders, text columns, autofit, vertical
  text, a WordArt warp) and `corpus_media.rs` (SmartArt and OLE kept as XML, with no diagram or
  embedding parts, which stay with #203; audio and video bookmarks and trims; a section holding a
  hidden slide; slide-number and date fields; ink as freeform lines; `.glb` 3-D models; animation
  repeat, bounce end and triggers). Losses these checks found are fixed: notes- and handout-master
  text, paragraph default run properties (`defRPr`, including a link), action sounds, a run's
  inner shadow, reflection and soft edge, a bevel preset with no kept `sp3d`, and text Mouse Over
  actions. Still open: a corpus of decks from outside this repo.
- **Impact:** the main reason to switch is "open my PowerPoint decks". Fidelity on real decks
  (corporate templates, SmartArt, `chartex` charts, embedded fonts, EMF) is still mostly unknown.
- **Estimate:** 20–35 h: grow the owned corpus in `storytold/photocraft-corpus` style, add render checks, have the owner open outputs in PowerPoint, fix
  what breaks. **Beta blocker.**

### Macro-enabled variants aren't recognized
- **Evidence:** `.pptx`, `.potx` and `.ppsx` open and save with their own main content types
  (`crates/pptx/src/lib.rs` `export_as`); `.pptm`/`.potm`/`.ppsm` aren't recognized.
- **Impact:** macro decks can't be opened even to view.
- **Estimate:** 2–4 h (content types; keep `vbaProject.bin` untouched without running it).

### Legacy `.ppt` import is partial
- **Evidence:** `crates/ppt` opens PowerPoint 97–2003 files (slides, masters, text and styles, shapes,
  pictures, notes) but leaves out transitions, animations, hyperlinks and actions, sounds and
  video; tables arrive as grouped shapes, OLE objects and charts as their preview pictures, WordArt
  as plain text; PICT pictures don't show, and embossed text is plain. Only checked against decks
  built in tests and one outside lecture deck: committed tests use files built from records (no
  PowerPoint-made files, AGENTS.md §1.1), so real decks need a corpus of files we own, kept in a
  separate repository.
- **Impact:** old decks open with their text, layout and pictures, but lose their motion, links,
  sounds and video. Tables, OLE objects, charts and WordArt come in degraded and can't be edited as
  such. PICT pictures are missing, and embossed text comes in plain.
- **Estimate:** 10–18 h (transitions and build effects, interactive info, tables, a corpus).

### No OpenDocument `.odp`
- **Evidence:** PowerPoint opens and saves `.odp`.
- **Impact:** LibreOffice users and public-sector exchange.
- **Estimate:** 12–20 h (read and write the common subset).

### Print: the rest of PowerPoint's Print page
- **Evidence:** the Print page prints full-page slides, notes pages, the outline and handouts,
  with a range, paper, orientation, frames and Color, Grayscale or Pure Black and White (black
  text and lines, white fills and backgrounds, grey pictures: `turappt_pdf::pure_black_and_white`),
  Print Comments (a page of each slide's comments and replies after it), Scale to Fit Paper
  (full-page slides on the paper inside an 18 pt margin) and High Quality (soft effects at
  300 dpi), straight to a chosen printer (copies, collation, one or two sides: `file.print`, CUPS
  or the Windows spooler) or through the PDF viewer; the web downloads the PDF. The same options
  are `file.export` / `file.print` params (`blackAndWhite`, `comments`, `scaleToFit`,
  `highQuality`). Missing: the printer's own properties (trays, quality: craft-print reads them,
  the page doesn't show them) and a live print progress. Pure Black and White leaves charts,
  ink and colour emoji in grey rather than black and white; comments do not print on the outline.
- **Impact:** small: the common print jobs work.
- **Estimate:** 1–2 h.

### No video export; the animated GIF has no transitions or builds
- **Evidence:** checklist row "Export video (MP4) / animated GIF" is partial: `file.export` writes
  an animated GIF with one frame per slide (#171), but there is no MP4/MOV export, and the GIF
  doesn't animate transitions or build animations.
- **Impact:** sharing a talk as a video is a common request.
- **Estimate:** 10–16 h (render the timeline frame by frame, which the GIF can then reuse for
  transitions and builds; an H.264 encoder is the hard part, FilmCraft has one to copy).

### Embedded MicroType Express font subsets aren't drawn
- **Evidence:** `p:embeddedFontLst` is read and written. A raw TrueType/OpenType face, or one inside an Embedded OpenType wrapper, is loaded and used to draw. A MicroType Express subset (`application/x-fontdata` with neither form) is kept and written back, and the text still uses a stand-in.
- **Impact:** decks that embed a MicroType subset reflow until that face is installed.
- **Estimate:** 3–5 h.

## Features

### Image paste fails on Windows (#1414)
- **Evidence:** #53 is closed (PR #88 pastes an image-only clipboard as a picture); #1414 (Ctrl+V fails to paste external images on Windows) is open. From the egui 0.37 migration (#1350, v0.11.1) to 0.15.0 the desktop build left out eframe's `clipboard` feature, so egui simulated a clipboard inside the app and Ctrl+V never read the system clipboard on any platform. Fixed 2026-11-01, as is a browser's Copy Image on Linux, which pasted its link because Ctrl+V preferred any text over the picture. #1414 may have either cause: re-test on Windows.
- **Impact:** copy-paste of screenshots is a core workflow.
- **Estimate:** 2–4 h. **Beta blocker.**

### Charts: data grid, elements and the newer chart types
- **Evidence:** Edit Data (Chart Design › Data) opens a sheet of the chart's categories (a
  scatter chart's X values) and series: cells, + Row, + Series, Delete Row and Delete Series on
  the selected cell; OK is one undoable `chart.data`, and each series keeps its formatting by
  where it came from. The same sheet is reachable cell by cell from the CLI and MCP:
  `chart.sheet`, `chart.cell`, `chart.insertCategory`, `chart.deleteCategory`,
  `chart.insertSeries`, `chart.deleteSeries` (`crates/model/src/chart_data.rs`,
  `crates/engine/src/cmd/insert/chart_edit.rs`). An edited or new chart is saved with its
  `c:cat`/`c:val`/`c:tx` caches and a fresh embedded workbook (`ppt/embeddings/
  Microsoft_Excel_WorksheetN.xlsx`, one `Sheet1` laid out as the series formulas say,
  `c:externalData`), so PowerPoint's Edit Data opens the current data. Since 2026-12-18 a chart
  read with a workbook whose series run down columns (names in one row, values under them,
  categories in the column to the left) keeps that workbook: its cells are updated in place
  (values, series names, categories; rows and columns past the new block emptied), a table over
  the block is resized with its column names, the calculation chain is dropped and Excel told to
  recalculate on open, so other sheets, formulas, styles and shared strings survive
  (`third_party/craft-pptx/src/write/chart_book.rs`, `crates/pptx/tests/it/chart_embed.rs`).
  Other layouts (series in rows, gaps, several areas) still get a fresh workbook, and bubble
  charts and the `chartex` types are still saved without one.
  Chart Design › Add Chart Element sets axes, axis titles, chart title, data labels (on or off),
  data table (with or without legend keys), major and minor gridlines, legend position and
  trendlines (linear, exponential, linear forecast, moving average) through `chart.options`;
  hidden axes are now written `c:delete` (the value axis used to come back shown), and data
  tables are modelled (`Chart.data_table`), drawn under the plot of column, line, area and
  (under the value labels) bar charts and survive an edit. Add Chart Element also has, as in
  PowerPoint: Data Labels › Center, Inside End, Inside Base, Outside End, Best Fit, Left, Right,
  Above, Below (the places the chart's types take) and Data Callout; Error Bars › Standard
  Error, Percentage, Standard Deviation, Fixed Value with direction and end style (custom
  amounts and per-point plus/minus values through `chart.options` only); Lines › Drop Lines and
  High-Low Lines; Up/Down Bars on line charts of two or more series. All are drawn, saved
  (`c:dLblPos`, the c15 callout shape, `c:errBars`, `c:dropLines`, `c:hiLowLines`,
  `c:upDownBars`) and read back (`crates/pptx/tests/it/chart_elements.rs`). Still missing: label
  places are chart-wide (PowerPoint sets them per series and per point), only the rectangular
  callout shape is modelled, and treemap and sunburst outer levels and bubble sizes are not in
  the sheet.
  `chartex` parts (waterfall, funnel, treemap, sunburst, histogram, Pareto,
  box & whisker) are read, drawn, inserted, edited and saved as `chartEx` (kept unchanged, else
  written from the model, with a plain chart fallback). Waterfalls float and total, funnels,
  treemaps (squarified, nested by level with group banners) and sunbursts (one ring per level)
  have their own layouts, histograms and Paretos bin their data (count, width or Scott's rule),
  and box & whisker charts use exclusive or inclusive quartiles with 1.5 IQR whiskers. Region maps are kept
  (their cached geography too, also through edits) and drawn as value-coloured tiles with a
  colour scale, since TuraPPT ships no map boundaries. Radar charts are drawn polar (filled
  or lines), stock charts as high-low lines with close dashes or up/down bars and saved as
  `c:stockChart`, and combo charts start as columns with a line. Trendlines round-trip
  (`corpus_charts.rs`) and are drawn: linear, exponential, logarithmic, polynomial, power and
  moving average, with forecast and the equation and R² label. A moving average is drawn with
  neither label. A combo chart's secondary value axis is read (`y2_*`,
  `Series.secondary_axis`), set per series with `chart.options` `secondaryAxis`, and written
  back when the chart is rebuilt (a second plot group on axes of its own, series order kept);
  it is drawn on vertical charts only. `chartex` axes can be hidden (`cx:axis hidden`), and a
  funnel with its category axis hidden drops its names.
  An unchanged chart's embedded workbook survives save (#335). The workbook and other retained chart parts
  also survive `.turappt` save/reopen (`crates/engine/tests/it/chart_native.rs`), with binary
  payloads in bounded ZIP entries sharing the media load budget (`crates/format` tests).
- **Impact:** most business decks have charts; editing their data is routine.
- **Estimate:** 2–4 h. The data grid and the elements, the beta blockers, are done.

### SmartArt editing is shallow
- **Evidence:** a SmartArt graphic keeps its outline (`Shape.diagram`) and has a Text Pane, Add
  Shape, Promote, Demote, Remove and layout switching (`crates/engine/src/cmd/smartart.rs`). On
  `.pptx` the outline is written as a real diagram (data, layout, quick style, colours and the
  cached drawing; `crates/pptx/src/dgm.rs`), and PowerPoint diagrams read their outline from the
  data model, so they get the Text Pane too. 15 layouts (bullet and block lists, five process, two cycle and
  a radial, hierarchy, two pyramids, two matrices), four SmartArt Styles and Change Colors
  (colourful or one accent). Still missing: TuraPPT's own layout definitions are simple (not yet
  checked in PowerPoint itself); PowerPoint has ~200 layouts, picture layouts and 3-D styles; editing an
  imported diagram's outline redraws it with TuraPPT's layout; a diagram with no cached drawing
  isn't drawn.
- **Impact:** a PowerPoint diagram edited in TuraPPT changes look.
- **Estimate:** 6–10 h.

### Animation Pane, effect count and preview
Animations ▸ Preview and the pane's Play All play the current slide's animations on the editor
canvas (Escape or a click stops them); with an effect selected the pane's button reads Play From
and starts at that effect. The pane has an advanced timeline with draggable bars
(`crates/ui-egui/src/panels/animtimeline.rs`). The gallery holds all 168 effects PowerPoint
365's More Effects lists, grouped as PowerPoint groups them, each played in the show, saved as
PowerPoint's own `p:timing` and read back as itself (`crates/pptx/tests/it/anim_effects.rs`);
Effect Options offer direction, amount, colour, Sequence (As One Object, All at Once, By
Paragraph) and Animate Text (all at once, by word, by letter, saved as `p:iterate`); Font Color,
Brush Color, Grow With Color, Bold Flash and Bold Reveal act on the letters. Still open: Drop's
preset id (38) and Zoom's Object Center / Slide Center subtypes come from LibreOffice's tables
and Basic Zoom's codes, not from files saved by PowerPoint; our Loops shares Curvy Right's preset
61 and is told apart by its path; 3-D effects (Flip, Swivel, Boomerang, Pinwheel) are flat
approximations; a word or letter fades, moves, grows and turns on its own but clips, masks and
motion paths act on the whole text, and warped or 3-D text animates as a whole; no frame
comparison with PowerPoint yet. Detail in [animation-parity.md](animation-parity.md). 3–5 h; the
pane is a **beta blocker**.

### Interactive decks: media-action links, audio-triggered effects and click boxes
- **Evidence:** the slide show plays click-triggered animations, keeps each slide's state across
  visits and ignores shapes an animation has hidden (`crates/anim/src/interact.rs`). Still open,
  found by running three classroom game decks (Jeopardy-style boards, hide-and-reveal, score
  counters): a click on a shape whose action is "play sound" (`ppaction://media`, 126 and 486
  shapes in two decks) does nothing; triggers that start on `onStopAudio` or `begin` conditions are
  not read as triggers; click boxes are the shape's bounding box (a hexagon's corners count).
  Slide-show click targets now follow animated translations and scales, including text links.
  Trigger sequences now keep their separate
  click steps on PPTX save, including paragraph builds (`crates/pptx/tests/it/trigger_steps.rs`).
- **Impact:** games built around sound effects on buttons or audio-triggered effects do not play
  as authored.
- **Estimate:** 4–8 h.

### Notes and Handout masters
- **Evidence:** View ▸ Handout Master and View ▸ Notes Master edit both masters (placeholders,
  background, a slides-per-page preview for handouts) and PPTX keeps them. Notes pages (view and
  PDF) place the slide and notes where the notes master does and print its header, date, footer
  and page number in their own fonts, sizes and colours; PDF handouts print the handout master's.
  Notes Master view previews the slide in its slide-image placeholder. PDF pages lay master text
  out with the text engine (wrapping, mixed formatting), and the Notes Page view draws the same
  layout. Left: the view draws it in the interface font (sizes, colours and weights kept).
- **Estimate:** done for beta.

### Edit points, text warp, 3-D
- **Evidence:** checklist rows "Edit points" (P1 partial: Edit Points converts a shape to a
  freeform, vertices drag, Ctrl/Cmd-click adds or deletes, smooth/straight/corner points and Bézier
  handles, Add Point, Delete Segment (closed outlines), Straight/Curved Segment and Open/Close Path
  on a segment, and Open/Close Path on a point), "Text warp transforms" (partial: all 40
  `prstTxWarp` presets render, their adjusts round-trip, Shape Format ▸ Text Effects ▸ Transform
  applies one with `format.textWarp`, and a selected warp shows a yellow handle per adjust that
  dragging sets; arc/circle placement can differ from PowerPoint by 1–3 % of the path length),
  "Bevel and 3-D rotation" (partial: bevels, camera presets and rotations and face lighting render
  as approximations and `scene3d`/`sp3d` round-trip as raw XML; extrusions draw their sides under
  turned cameras, each lit for its own normal; the preset light rigs, rig directions and materials
  shade bevels and sides approximately (fitted to PowerPoint for three-point/matte only); contours
  draw as a band round the face outline (not round the extruded silhouette); all twelve bevel
  profiles are drawn, circle and angle fitted, the rest modelled; text's own 3-D draws its
  bevels, contour and depth the same way; Format Shape ▸ Effects has 3-D Format and 3-D
  Rotation).
- **Estimate:** 1–2 h (fitting the other rigs and materials to PowerPoint renders).

### Proofing: spelling, thesaurus, AutoCorrect
- **Evidence:** `review.spelling` checks with Hunspell-format dictionaries the system already has
  (`crates/engine/src/spell.rs`: affixes, cross products, one level of continuation, compounds,
  case rules, suggestions), each run in its own language (`lang` from PPTX), with a user dictionary
  for Add to Dictionary. Red squiggles on the current slide come from a worker thread, with a
  context menu to correct, ignore or add; table cells and speaker notes are squiggled too, each
  with a right-click menu; repeated words (`the the`) are flagged with Delete Repeated Word;
  Review › Language marks the selection's proofing language or Do Not Check Spelling, or the
  whole presentation's (`format.languageAll`: every run, notes, masters, layouts and the default
  text style) (`lang`/`noProof` round-trip in PPTX). Grammar and style come from the organisation's
  LanguageTool behind the TuraOffice server (`grammar.*`, `../docs/grammar-check.md`): each text
  box checked in the background, a double straight underline in the theme's information colour, message, replacements and Ignore on
  right-click, walked by the Spelling dialog, Preferences › Proofing and policy `grammarServer`;
  speaker notes aren't grammar-checked yet. The web build checks spelling on the UI
  thread a few milliseconds per frame. No dictionaries ship with TuraPPT, so without one
  installed (always on Windows and the web) only a short list of common misspellings is found.
  `review.thesaurus` looks up the selected word (checklist row partial). AutoCorrect has
  PowerPoint's options (two initial capitals, sentence and day capitals, caps lock, fractions, an
  editable replace list), and AutoFormat superscripts ordinals (1st) and starts bulleted and
  numbered lists (`* `, `1. `) as you type; no undo of a single correction. Automatic lists start
  independently of Replace text as you type, and Backspace right after one puts the typed lead
  back, which PowerPoint does not.
- **Estimate:** 1–2 h (bundle openly licensed dictionaries; under 1 h for the AutoFormat option).

### Copying text and cell ranges
- **Evidence:** a copied text range carries no media, so a picture bullet in it is lost when
  pasted into another deck; the writer saves a bullet whose picture is missing as `•`. A copied
  range of table cells is tab-separated text, not a table, so pasting it makes text rather than
  cells.
- **Estimate:** 2–4 h.

### Equations
- **Evidence:** checklist row missing; PR #55 (OMML editor, +10.5k lines) is open.
- **Estimate:** 3–6 h to review, land and round-trip.

### Smaller missing rows
Zoom: live thumbnails, the zoom-in animation and the native `p166:sldZm` element (3–5 h;
`insert.zoom` makes linked pictures with Return to Zoom), reuse slides pane with thumbnails
(1–2 h; `slide.reuseList` picks which slides of a file to insert, #1103; reused content now fits the destination size), laser pointer from the presenter window (1–2 h),
artistic effects (3–6 h for the other 15 of 22; 7 approximated and round-tripped), remove
background (6–10 h; needs a model or a classical matte), insert screenshot (2–3 h), record
audio/screen and record slide show (8–12 h), compare presentations beyond accepting and rejecting each revision, or all (#850; per-object accept and reject, markers on the slide: 2–4 h), password protection (4–6 h, ECMA-376
agile encryption), ink to text and math beyond Ink to Shape (6–10 h), 3-D models and stock content
(6–10 h; Insert › Icons places a Lucide stroke set).

## UI/UX

Detail in [ui-parity.md](ui-parity.md).

- **Chart Styles and Change Colors.** Chart Design › Chart Styles is a gallery of the selected
  chart drawn in each of the app's own 14 looks (plain, white or dark outline, shadow, gradient,
  soft tint, hollow, data labels, dashed gridlines, fine grid, shaded plot area, dark, dark
  gradient, tinted background), beside Change Colors with ten palettes (Colorful 1–4 from the
  theme accents, Monochromatic 1–6 one per accent); `chart.style {style}` and `chart.colors
  {palette}` run them from the CLI and MCP, and the macOS menu bar has Format › Chart Style and
  Chart Colors beside Chart Type, greyed unless a chart is selected. A look is applied as ordinary
  chart formatting (series fills, outlines and shadows, chart and plot area, gridline colour and
  dash, data labels, text colour), so any reader draws it. On save the look's number goes into
  the chart style part (`cs:chartStyle`, our own id range 9001–9014, content written from the
  chart's own formatting) and the palette into the colour part (`cs:colorStyle`, ids 10–19),
  both read back; `c14:style` with a `c:style` fallback carries the nearest Office 2007 style
  (2, 10, 26 or 42). Left: neither part has been opened in PowerPoint yet: PowerPoint should draw
  the formatting but will not mark our looks in its own Chart Styles gallery, and whether it
  takes our parts without a repair prompt is unverified; Office 2016 charts (`chartEx`) get no
  style parts; shadows are drawn with an approximate blur; the menu bar lists the looks as text.
  1–2 h (opening the parts in PowerPoint).
- **Format Shape pane: text 3-D.** Shape Options and Text Options are in, through
  commands, with Lock aspect ratio saved on the shape (`noChangeAspect`, honoured by resize
  handles and `shape.resize`), reflection, soft edges, a dashed outline and 3-D on text (drawn),
  3-D depth and contour colours, lighting angle, perspective and Keep text flat, Do not rotate
  text, and a picture's Relative to original picture size and Reset. Text's own 3-D draws its
  top bevel (a band inside each letter as wide as the bevel, lit per pixel by the profile's
  normal against the light rig, its angle and the material, as shape bevels are), its contour (a
  band round each letter and round each depth copy in the contour colour, behind the face), and
  under a turned camera its depth as stepped copies covering the top bevel's height, the
  extrusion and the bottom bevel's height (`crates/render/src/text3d.rs`). Left, approximations:
  the circle and angle profiles are fitted to PowerPoint's shape exports and the other ten
  (relaxed inset, cross, cool slant, soft round, convex, slope, divot, riblet, hard edge, art
  deco) are modelled, not measured; the stepped copies are not inset along a bevel's profile, so
  a bevel's side reads as a lit straight side; Wireframe and the legacy materials shade as matte
  (as on shapes); warped text (Transform) draws flat; soft edges on text blur inward and outward;
  a reflection follows the first reflecting run and is not drawn on warped text. 2–3 h, most of
  it measuring the ten profiles against PowerPoint renders.
- **File tab depth** (#76 landed the Backstage): no online templates, cloud places,
  video/GIF/CD exports or document protection. 4–8 h for the parts that need no cloud.
- **Window chrome** (#71 macOS controls misaligned, #26 GNOME title bar, #41 system light/dark).
  2–4 h.
- **Icon consistency across Craft apps** (#73, #56). 2–4 h.
- **Dialogs**: 42 dialogs vs PowerPoint's ~60. In since the d556ff9 count of 27: Font, Paragraph
  and Tabs, Columns, Bullets and Numbering, Find and Replace, Replace Fonts, Action Settings, Size and
  Position, Date and Time, Photo Album (Edit Photo Album reopens it), Create New Theme Colors and
  Create New Theme Fonts (each edits the open master's scheme, not a saved library; theme fonts
  are latin only), Grid Options, AutoCorrect and Paste Special. Format Background picture options
  are pane controls on `design.background`, not another dialog. Still missing: Print, Insert
  Object…. 4–8 h.

## Hardware

Detail in [hardware-parity.md](hardware-parity.md).

- **Two-display presenting is untried on real hardware.** The show goes on the other display, Presenter View on the window's, a chosen display and Swap Displays work with simulated displays; try it with a projector on macOS, Windows and Linux (full screen per platform). 1–2 h.
  **Beta blocker.**
- **CPU slide rasterization** (`vello_cpu`); PowerPoint renders on the GPU. 12–20 h (vello hybrid
  or wgpu path).
- **Software-only video decode**; PowerPoint uses VideoToolbox/Media Foundation. 8–14 h (copy
  FilmCraft's hardware decode).
- **No pen tilt and no pinch-zoom** (it does not keep the point under the pointer). Pen pressure
  scales ink width when the pointer reports it (a mouse or a missing reading stays at the pen
  width; a stroke saved as a flat `0.5` still draws at the pen width). A two-finger twist rotates
  the selected shapes, and a trackpad swipe turns the page when the slide fits the window and
  during the show. 2–4 h.

## Localization

Detail in [localization-parity.md](localization-parity.md).

- **English and German only** (#15, #30; Ukrainian PR #34 open). The interface reads the shared
  craft-i18n catalogs and follows the system language; German covers the ribbon, menus, palette,
  status bar, File tab, dialogs and panes. PowerPoint for Mac ships 26 languages: 3–16 h per
  language plus native review. Beta needs at least Simplified Chinese, Spanish, French and Japanese
  as well (~25–40 h).
- **Hangul in the interface needs an installed Korean font** (#101). craft-fonts has no Korean face
  (Noto CJK is excluded by the asset policy), so the web build draws Korean file names, notes and
  outline text as boxes; desktop borrows Malgun Gothic, Apple SD Gothic Neo or Noto Sans CJK.
  Adding an openly licensed Korean face (e.g. Nanum Gothic, OFL) to craft-fonts: 1–2 h.
- **UI isn't mirrored for right-to-left languages.** 6–10 h.
- **Browser build draws Arabic and Hebrew as missing-glyph boxes in exports** (#81). 1–2 h.

## Performance

- **Baseline measured, not compared.** `cargo xtask bench` (and `turappt-cli bench FILE`) times
  open, per-slide render, save, PPTX round trip and PDF export, and peak memory, against a saved
  baseline; show frame rate isn't measured and there are no PowerPoint numbers to set beside it.
  2–4 h.

## Ecosystem

- **Six original starter decks; PowerPoint's large template gallery remains.** File › New and the
  start screen offer Briefing, Lesson, Pitch, Field Notes, Quarterly and Evening Talk
  (`file.new {template}`), each a few slides on one of our themes. Dozens of further offline
  designs, and any online gallery, are still absent. 4–8 h for a larger original set (asset policy:
  our own designs only).
- **No add-ins or VBA.** Out of scope by policy; MCP/CLI automation is the alternative.

## AI features

- **No Designer, Copilot, Speaker Coach, live subtitles or Translate.** All are Microsoft cloud
  services; an offline rule-based Designer is in the catalogue (P2). Local models (speech-to-text
  for subtitles, translation) need an owner decision on licensed models. 20–40 h.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-20 | minor | Charts: Chart Design › Chart Styles (a gallery of 14 looks of our own, drawn from the selected chart) and Change Colors (10 palettes), `chart.style` and `chart.colors`, macOS Format › Chart Style and Chart Colors; looks saved as chart formatting with the chart style and colour parts and `c14:style`, read back. Row 10 becomes checking those parts in PowerPoint (1–2 h) |
| 2026-12-20 | minor | Text 3-D bevels and contours drawn: the top bevel lit per letter by its profile, light rig, angle and material; the contour round the letters and their depth; bevel heights add to the depth under a turned camera; all twelve bevel profiles (ten modelled) for shapes and text. Row 9 narrows to the approximations (2–3 h) |
| 2026-12-18 | minor | Charts: data label places and callouts, error bars, drop and high-low lines and up/down bars in Add Chart Element, drawn and round-tripped; combo secondary axis written on save; data tables on bar charts; hidden `chartex` axes; Edit Data updates the embedded workbook in place when its series run down columns. Row 8 shrinks to the sheet-not-Excel and per-series label places (2–4 h) |
| 2026-12-18 | minor | Format Shape pane: Lock aspect ratio saved on the shape (`shape.lockAspect`, `noChangeAspect` read and written, honoured when resizing), reflection, soft edges, dashed outlines and 3-D on text drawn (`format.textEffects`, `format.textOutline {dash}`, `format.text3d`), 3-D depth and contour colours, lighting angle, perspective and Keep text flat, Do not rotate text (`format.upright`), Relative to original picture size and Reset (`picture.resetSize`); macOS menu bar: Insert › Zoom with its slide and section pickers, Format › Table Style, Chart Type and Diagram Style. Row 9 shrinks to text bevels (1–2 h, no longer a beta blocker), row 10 to a Chart Style submenu |
| 2026-12-18 | minor | Animations: 168 of 168 gallery effects (Drop, Curvy Right); Animate Text by word or letter and Sequence › All at Once, saved as PowerPoint saves them; Zoom's Object Center / Slide Center; text colour and bold effects on the letters; effect names translated. Row 7 shrinks to checks against PowerPoint files and per-letter fidelity (3–5 h) |
| 2026-12-18 | minor | Animations: 165 of PowerPoint 365's 168 gallery effects (64 before), grouped Basic/Subtle/Moderate/Exciting; non-rectangular reveals; Effect Options amount and colour; per-effect PPTX round-trip. Row 7 shrinks to Drop, Curvy Right and fidelity (3–6 h) |
| 2026-12-18 | minor | Charts: Edit Data's sheet adds and deletes rows and series and keeps each series' formatting; `chart.sheet`, `chart.cell`, `chart.insert`/`deleteCategory` and `chart.insert`/`deleteSeries` edit it headless; edited and new charts are saved with a fresh embedded workbook; Chart Design › Add Chart Element (axes, axis titles, title, data labels, data table, gridlines, legend, trendline), hidden axes written, data tables modelled and drawn. Row 8 shrinks to what is left and is no longer a beta blocker |
| 2026-12-18 | minor | Format Shape pane: Shape Options and Text Options (Text Fill & Outline, Text Effects, Text Box) over new `format.textFill` and `format.textEffects`, a wider `format.textOutline` and `shape.line` (gradient line, transparency, arrow width and length); Print: Pure Black and White, Print Comments, Scale to Fit Paper and High Quality; macOS menu bar gallery submenus. Rows 4, 9 and 10 shrink to what is left |
| 2026-12-18 | minor | Accounts (docs/accounts.md): optional sign-in to the Tura account server shared with TuraWord (`account.*`), Sign in or the initials in the title bar, File › Account, and Invites and users for administrators with each account's role and TuraWord/TuraPPT access; not a PowerPoint parity gap, so no entry is removed |
| 2026-12-18 | minor | Closed #60 (`file.close` keeps unsaved changes unless told to discard them; the window asks from every path), #74 (Start Automatically written as PowerPoint's main-sequence Play effect and read back as the clip's setting), SVG `<text>` and embedded `data:` pictures, and #69 (the font list's faces set PowerPoint's typeface for them; PDF keeps variable-font instances). #40/#59 got a safe-graphics fallback after a start that died loading the driver, untried on that hardware |
| 2026-12-18 | minor | PDF export and printing draw slides as vector graphics (the renderer records its drawing, `turappt_render::record_slide`, and the PDF writer replays it); effects that exist only as pixels are pictures. Removed the "PDF export rasterizes slide artwork" gap |
| 2026-12-18 | minor | Organization policy (admin control, docs/admin-policy.md): locked Preferences settings, turned-off commands, organization templates in File › New and Home (`file.new {fromFile}`), name and logo on Home and in About; no accounts or usage reports, which need a server |
| 2026-12-18 | minor | macOS menu bar: PowerPoint's ten menus and the app menu over the app's commands, Open Recent, the open presentations in Window; the gap keeps the gallery submenus and stops being a beta blocker |
| 2026-12-18 | minor | Two displays: the show goes on the other display and Presenter View on the window's, Slide show monitor and Swap Displays; the gap keeps a check on real hardware |
| 2026-12-18 | minor | Printing: Outline layout, Grayscale, and printing straight to a printer (`file.printers`, `file.print`: copies, collation, sides) from the Print page, the CLI and MCP; the gap now covers the rest of the Print page and is no longer a beta blocker |
| 2026-10-26 | trivial | The engine and UI soaks fail if resident memory grows by more than 256 MiB after warm-up (through `memory-stats`: Linux, Windows and macOS; only Linux runs in CI) |
| 2026-10-30 | trivial | Chart titles wrap and clip to their reserved area while leaving a positive minimum plot height; line-count checks tolerate font metrics |
| 2026-11-02 | trivial | Run alternate-language metadata now survives native and PPTX saves; UI and proofing gaps remain; scores unchanged |
| 2026-11-02 | trivial | PPTX reflection geometry is retained through native and PPTX resaves; no rendering parity claim |
| 2026-11-02 | trivial | Reused slide geometry and content scale to the destination; picker thumbnails remain the reuse gap |
| 2026-11-01 | trivial | Workflow-breaking regression: image paste entry: the OS clipboard was off from #1350 to 0.15.0; Linux re-checked, Windows #1414 to re-test |
| 2026-10-31 | trivial | No Fill hit-testing follows resolved fill instead of the presence of a style (#1621); scores unchanged |
| 2026-10-30 | minor | Slide-show click targets use each shape’s own animation state; scale and rotation test added |
| 2026-10-28 | trivial | Automatic lists now run independently of Replace text as you type; proofing gap description updated |
| 2026-10-27 | minor | Refreshed against merged PRs: removed the Morph alignment entry (#67 merged 2026-10-14); #77 (animation rewind, PR #83) is fixed, leaving #74 in the round-trip gap; #75 was closed unmerged, so #60 stays open with no fix PR; #53 is closed and the image-paste gap is now Windows #1414; Reuse Slides (#1103) and Compare reject (#850) noted in the smaller rows; the duplicate header line is gone |
| 2026-10-25 | trivial | New entries: copying text and cell ranges (no media, no table), a control-server timing test that may fail under load; Proofing notes that automatic lists follow Replace text as you type and that Backspace puts the typed lead back |
| 2026-10-24 | trivial | AutoFormat starts bulleted and numbered lists as you type (`* `, `-- `, `> `, `1. `, `a) ` and the rest), with an AutoCorrect option to turn it off |
| 2026-10-22 | minor | Animation Pane ▸ Play From starts the preview at the selected effect; gap 10 keeps the effect gallery (7–13 h) |
| 2026-10-24 | trivial | Columns dialog (number and spacing of text columns); dialog count 41 → 42 |
| 2026-10-20 | trivial | Explicit empty chart number-format sections hide their values; blank whole-code General fallback is retained. Synthetic formatter regressions; chart-element scores and readiness estimates unchanged |
| 2026-10-18 | minor | Native chart payloads use referenced ZIP members and share media byte/item limits; old inline sidecars remain readable. Synthetic tests cover multi-megabyte layout, all shape owners, shared budgets, missing/corrupt members and invalid references. Scores and milestone scope unchanged |
| 2026-10-15 | trivial | Native saves retain chart package parts and relationships, including charts in groups; edited chart data still does not export a stale source workbook. Chart editing gaps and scores remain unchanged |
| 2026-10-15 | trivial | PPTX trigger sequences keep later On Click steps instead of converting them to After Previous; mixed starts, independent buttons and paragraph builds have synthetic round-trip regressions |
| 2026-10-16 | trivial | AutoFormat superscripts ordinals (1st, 22nd) as you type, with an AutoCorrect option to turn it off; automatic bulleted lists remain |
| 2026-10-15 | minor | Edit Points: Straight/Curved Segment on a right-clicked segment and Open/Close Path on a point (`shape.segmentType`, `shape.openPath`, `shape.closePath`); left: Delete Segment and Add Point in the menu |
| 2026-10-15 | trivial | Compare: slide-level Reject and Reject All landed; the entry keeps per-object accept and reject and the slide markers |
| 2026-10-14 | trivial | Fixed #718: remote MCP no longer accepts unrelated or buffered stale success; loopback regressions cover invalid envelopes, incomplete and oversized frames |
| 2026-10-14 | minor | Community PR wave folded: one entry each for the soak tests (engine and UI), the PPTX corpus (seven owned corpus files), edit points / text warp / 3-D, proofing (Hunspell spelling, thesaurus, AutoCorrect), the smaller missing rows, dialogs (41 vs ~60; Print and Insert Object left) and pen/trackpad input; ranked rows 3, 4 and 10 de-duplicated (comment threads #70 and the pane timeline are done); the fixed command-palette entry (#79) removed |
| 2026-10-13 | minor | EMF/WMF rectangle clip regions (`INTERSECTCLIPRECT`, `EXCLUDECLIPRECT`, `EXTSELECTCLIPRGN`) limit later drawing. EMF+ records remain |
| 2026-10-13 | minor | Embedded fonts are read, written and drawn (TrueType, OpenType, Embedded OpenType). The gap is now MicroType Express subsets, which are kept but not drawn |
| 2026-10-13 | minor | WordArt Transform gallery: Shape Format ▸ Text Effects lists the 40 presets and No Transform; `format.textWarp` applies one (adjust handles still open) |
| 2026-10-13 | minor | Edit Points: smooth/straight/corner point types, Bézier handle dragging, right-click point menu, no selection box while editing |
| 2026-10-13 | minor | Edit Points: convert to freeform, drag, add and delete vertices (`shape.editPoints`, `shape.movePoint`, `shape.addPoint`, `shape.deletePoint`); left: point types and control handles |
| 2026-10-13 | minor | Owned PPTX corpus round-trip (parts and text). Notes-master header and footer text is kept; the corpus gap is now a larger set and PowerPoint reference renders |
| 2026-10-13 | minor | Owned PPTX corpus for comments, links and actions, custom shows, rotated groups and inherited placeholders. Paragraph `defRPr` and action sounds kept. Embedded fonts and #70/#74/#77 stay open |
| 2026-10-13 | minor | Owned PPTX corpus for text effects, body layout, theme effects, fills, bevels and connectors. A run's inner shadow, reflection and soft edge, and a bevel preset with no kept 3-D XML, are kept. #70, #74, #77 and embedded fonts stay open |
| 2026-10-13 | minor | Benchmark suite (`cargo xtask bench`, `turappt-cli bench`): the performance gap is now frame rate and a PowerPoint comparison |
| 2026-10-14 | minor | Owned corpus `corpus_media.rs`: 3-D model parts and animation bounce end now round-trip. The real-deck corpus and #70/#74/#77 stay open |
| 2026-10-14 | trivial | Corpus slice: themes, masters, effects and links; text Mouse Over actions round-trip |
| 2026-10-14 | trivial | A moving average trendline is drawn without an equation or an R² label |
| 2026-10-14 | minor | Chart trendlines are drawn (six types, forecast, equation and R²). The charts gap stays open for the data grid, chartex and secondary-axis export; the real-deck corpus gap stays open |
| 2026-10-14 | minor | Chart trendlines round-trip. The real-deck corpus gap stays open; secondary-axis export and drawing trendlines stay in the charts gap |
| 2026-10-14 | trivial | 3-D contours |
| 2026-10-14 | trivial | 3-D light rigs and materials; extrusion sides lit per side |
| 2026-10-14 | trivial | 3-D extrusions draw their sides under turned cameras |
| 2026-10-14 | minor | Insert › Icons places Lucide 1.56.0 stroke icons as custom shapes. The checklist row stays missing until 3-D models and stock content exist |
| 2026-10-14 | minor | Size and Position dialog landed (position, size, rotation, scale, lock aspect, one undo). The dialog gap remains Font, Bullets and Numbering, Find/Replace, Replace Fonts, Action Settings, Print, Insert Object and the rest of the ~60 |
| 2026-10-14 | minor | File › New has six original starter decks; a large template gallery is still open |
| 2026-10-14 | minor | An IME composition in a table cell is underlined in place, and the caret and candidate window sit in that cell |
| 2026-10-14 | trivial | Photo Album dialog counted (28 vs ~60). Font, Bullets, Find, Replace Fonts, Action Settings, Print and Insert Object remain |
| 2026-10-14 | trivial | Edit Photo Album reuses the Photo Album dialog (still 28 vs ~60). Font, Bullets, Find, Replace Fonts, Action Settings, Print and Insert Object remain |
| 2026-10-14 | minor | Create New Theme Colors is in (dialogs 27 → 28). Font, Bullets and Numbering, Find/Replace, Replace Fonts, Action Settings, Print and Insert Object stay open |
| 2026-10-14 | minor | Create New Theme Fonts is in (dialogs 27 → 28): heading and body latin on the open master. Font, Bullets and Numbering, Find/Replace, Replace Fonts, Action Settings, Print and Insert Object stay open |
| 2026-10-14 | minor | Insert › Date and Time dialog. Dialog count 27 → 28; Font, Bullets and Numbering, Find/Replace, Replace Fonts, Action Settings, Print and Insert Object are still missing |
| 2026-10-13 | minor | Artistic effects: 7 of 22 (blur, pencil grayscale, line drawing, film grain, cutout, glow edges, photocopy) applied, removed and round-tripped (`a14:imgLayer`) |
| 2026-10-14 | trivial | Notes Page view draws master text wrapped, as the PDF does |
| 2026-10-14 | trivial | PDF master header/footer text wraps and keeps mixed formatting |
| 2026-10-14 | trivial | Notes Master slide preview; master header/footer text keeps its formatting |
| 2026-10-14 | minor | Notes pages and PDF handouts follow the notes and handout masters |
| 2026-10-14 | minor | Notes Master view: the masters gap is now notes pages and PDF handouts following the masters |
| 2026-10-14 | minor | Handout Master view: the masters gap is now the Notes Master view and handout text in PDF |
| 2026-10-13 | minor | Owned PPTX corpus for tables, charts, animations, media, sections and masters. Handout-master text is kept; the corpus gap is now a larger set and PowerPoint reference renders |
| 2026-10-13 | minor | Laser pointer in the slide show (checklist row Partial). Highlighter, eraser and a laser driven from presenter view remain |
| 2026-10-13 | trivial | Command palette skips commands that need a value, so Export opens the dialog (#79) |
| 2026-10-14 | minor | Design ▸ Effects applies a named effect scheme. The checklist row stays P, so breadth stays 79%. Dialogs stay 27 |
| 2026-10-14 | minor | Slide Master Preserve and Title/Footers placeholders. Checklist letters unchanged (breadth stays 79%); dialogs stay 27 |
| 2026-10-14 | minor | Format Background picture and solid options are in the existing pane. Dialogs stay 27 |
| 2026-10-13 | minor | AutoCorrect options: case rules, fractions, ellipsis, a larger built-in list and your own entries (`text.autocorrect`, Tools ▸ AutoCorrect) |
| 2026-10-14 | trivial | Notes spelling menu, Review › Language with Do Not Check Spelling, repeated words |
| 2026-10-14 | trivial | Spelling squiggles in table cells and notes, and on the web |
| 2026-10-14 | minor | Spelling squiggles while typing, Add to Dictionary, per-run language editing and compounds; run language metadata now round-trips |
| 2026-10-14 | minor | Spelling checks with installed Hunspell dictionaries and suggests corrections |
| 2026-10-13 | minor | Animation preview plays the current slide on the editor canvas; the pane gap keeps the timeline, preview from the selected effect, and the remaining effects |
| 2026-10-14 | minor | A two-finger twist rotates the selected shapes. Pinch-zoom is still open |
| 2026-10-14 | minor | A trackpad swipe (and the mouse wheel, in the show) turns the page. Pinch-zoom remains |
| 2026-10-14 | minor | Paragraph dialog sets alignment, indentation, spacing and line spacing in one step; its Tabs… button opens a standalone Tabs dialog |
| 2026-10-14 | minor | Font dialog sets typeface, size, style, underline, colour, strikethrough, baseline, caps and character spacing in one step |
| 2026-10-13 | minor | Grid Options dialog sets spacing, snap and whether gridlines and guides show; the on-screen grid follows that spacing |
| 2026-10-13 | minor | WordArt adjust handles: a selected text warp shows one yellow handle per adjust, and dragging it sets that guide value (gallery and command still open) |
| 2026-10-14 | minor | Pen pressure scales ink width when the pointer reports it; tilt, pinch-zoom and other trackpad gestures remain |
| 2026-10-13 | trivial | Chart workbook round-trip (#335) noted under the charts gap; editing chart data is still open |
| 2026-10-13 | minor | Shape, picture and table rendering checked against PowerPoint on ~150 synthetic edge-case slides; 3-D bevels, cameras and face lighting now render approximately (gap narrowed to extrusion, rigs and the 3-D pane) |
| 2026-10-13 | minor | Interactive decks: triggers, return-to-slide state and click rules landed in the slide show; the remaining pieces are one new entry under Features |
| 2026-10-12 | minor | IME composition in slide text and notes, and CJK interface text with real glyphs (#101): the IME gap is now Korean on the web and table-cell underlines |
| 2026-10-12 | minor | EMF/WMF text, pattern and hatch brushes drawn; legacy OLE and ActiveX previews shown; the SVG gap keeps only EMF clip regions |
| 2026-10-12 | minor | Text warps render (all 40 presets, adjusts round-trip); the warp gap is now the gallery, command and handles |
| 2026-10-11 | minor | Removed "Tab inside a text box ends text entry" (#78, fixed) |
| 2026-10-11 | minor | Animated GIF export landed (#171); the entry now covers video export and animating transitions in the GIF |
| 2026-10-10 | minor | Noted that no gap blocks alpha (core-workflow gate passes) |
| 2026-10-10 | major | Created: every gap from the 2026-10-10 re-measure and the 16 open GitHub issues, ranked, with beta blockers marked |
