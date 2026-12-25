# TuraExcel

The spreadsheet app of [TuraOffice](../README.md): an Excel-style workbook editor written in pure
Rust, for macOS, Windows, Linux and the browser (WebAssembly). It opens and saves `.xlsx` (the
default format, as in Excel), imports `.xls`, `.xlsb`, `.ods`, CSV and TSV, and exports PDF, CSV
and web pages. Every button is also a command that the CLI and AI agents (through MCP) can drive.

TuraExcel is an internal fork of [GridCraft](https://github.com/storytold/gridcraft)
(MIT OR Apache-2.0), forked at upstream commit `75bd528a468fd42a1ad2855fd82a1d691c35bcec`
(`main`, 2026-12-23) with its history, and maintained by Turacoz in
[atulteotia-turacoz/TuraOffice](https://github.com/atulteotia-turacoz/TuraOffice) under `TuraExcel/`.

Status: a TuraOffice app. The desktop app needs a TuraOffice account that may use TuraExcel
(sign-in page at launch, seven days offline, File › Account); the browser version is served at
`https://turaoffice.turacoz.com/app/turaexcel/` to signed-in accounts; workbooks can be kept on the
TuraOffice server and shared (File › Share, File › Open › TuraOffice, File › Info › Version
history; see `../docs/shared-documents.md` and `../docs/account-server.md`). Releases are tagged
`turaexcel-v<version>` (below). The craft-libs crates and the egui/winit forks still come from
pinned storytold git revisions (all fetch anonymously; not vendored).

## A look around

<table>
<tr>
<td width="50%" valign="top"><img src="docs/images/budget.png" alt="A household budget with accounting number formats, red highlights for overspent categories, a green-yellow-red colour scale on the percent-used column, a totals row with a double border, and a horizontal bar chart comparing budget with actual" width="100%"><p align="center"><sub><b>Formatting.</b> Accounting formats, cell styles, conditional rules and colour scales, frozen headers and a bar chart.</sub></p></td>
<td width="50%" valign="top"><img src="docs/images/grades-formulas.png" alt="A gradebook table with averages and letter grades computed with IFS, green highlights on A grades and data bars, with the Formulas ribbon tab open showing the function library" width="100%"><p align="center"><sub><b>Formulas.</b> 500+ functions, dynamic arrays, LET and LAMBDA, structured table references.</sub></p></td>
</tr>
<tr>
<td width="50%" valign="top"><img src="docs/images/dark-insert.png" alt="The sales dashboard in dark mode with the Insert ribbon tab open, showing Pivot Table, Table, Pictures, Shapes, chart, sparkline, link, comment, text box and symbol buttons" width="100%"><p align="center"><sub><b>Dark mode</b> and the Insert tab: tables, charts, sparklines, pictures, shapes, links and comments.</sub></p></td>
<td width="50%" valign="top"><img src="docs/images/pivot.png" alt="A pivot table summarising revenue by region and product with a Channel report filter, grand totals and currency formatting, with the Pivot Table Fields pane open on the right showing ticked fields and the Filters, Columns, Rows and Values areas" width="100%"><p align="center"><sub><b>Pivot tables.</b> Field list, filters, layouts, date grouping and show-values-as, saved to and read from XLSX.</sub></p></td>
</tr>
<tr>
<td width="50%" valign="top"><img src="docs/images/format-chart.png" alt="The sales dashboard with the column chart selected: resize handles on the chart, its source data outlined in the table, the Chart Design tab open and the Format Chart Area pane on the right" width="100%"><p align="center"><sub><b>Charts.</b> Seventeen chart types, Chart Design tab and a Format pane; selecting a chart outlines its source data.</sub></p></td>
<td width="50%" valign="top"><img src="docs/images/page-break.png" alt="The household budget in Page Break Preview: the print area outlined in blue with a dashed page break, Page 1 and Page 2 watermarks, and the area outside the print range greyed out" width="100%"><p align="center"><sub><b>Page Break Preview</b>, print settings, and PDF export and printing.</sub></p></td>
</tr>
</table>

## Why TuraExcel

- **Familiar.** Ribbon, formula bar, Name Box, sheet tabs, keyboard shortcuts, fill handle,
  point-mode formula entry with coloured references, Format Cells, Paste Special,
  conditional formatting, tables, charts and more. Everything is right where you expect it.
- **Compatible.** XLSX is the native format: styles, themes, formulas (including dynamic arrays),
  tables, conditional formats, validation, comments, hyperlinks, charts, pictures, sparklines,
  pivot tables and print settings round-trip. CSV and TSV too.
  Legacy 97-2003 `.xls` workbooks open with their values, formulas and number formats (formatting and objects not yet).
  [XLSB worksheet data can be imported](docs/xlsb-import.md), using saved values instead of formulas.
  [ODS worksheet data can be imported](docs/ods-import.md), using saved values instead of formulas.
  [Static pictures can live inside cells](docs/cell-pictures.md), fitting their size and moving with the data.
- **Capable.** A dependency-graph calculation engine with dynamic arrays and spilling,
  500+ worksheet functions plus LET, LAMBDA, MAP, REDUCE, SCAN, BYROW, BYCOL and MAKEARRAY,
  structured table references, a comprehensive number-format language, sort and AutoFilter,
  Flash Fill, data validation, outlining and subtotals.
- **Fast.** Copy-on-write workbooks (undo snapshots are nearly free), incremental recalculation,
  and a virtualised grid that only lays out what's on screen.
- **Agent-native.** Every ribbon button, menu item, dialog, keystroke and mouse gesture is a
  command that agents can run over a JSON control channel, an **MCP server**, or the CLI.
- **Everywhere.** One Rust codebase for desktop and the web. No telemetry.

## Quick start

```sh
cargo run --release -p turaexcel                              # desktop app
cargo run --release -p turaexcel -- --sample sales            # open a sample (sales, budget, grades)
cargo run --release -p turaexcel -- book.xlsx                 # open a workbook
cargo run --release -p turaexcel -- --sample sales --control 7979   # + JSON control channel
cargo xtask ci                                                 # fmt, clippy, tests, assets, layering, wasm
```

Choose Español under View → Interface language for [Spanish formula names, decimal commas, and semicolon arguments](docs/formula-input.md).
Workbooks, clipboard exchange, and programmatic APIs retain canonical English syntax.

### Web

```sh
cd apps/turaexcel-web && trunk build --release     # → dist/web (serve it with any static server)
cd apps/turaexcel-web && trunk serve --release     # http://127.0.0.1:8771  (?sample=sales opens a sample)
```

You need [trunk](https://trunk-rs.github.io/trunk/) and the `wasm32-unknown-unknown` target. Open uses the
browser's file picker (dropping files works too) and Save downloads the workbook.

### Ribbon access keys

Press and release **left Alt** on Windows/Linux/BSD, or press **F10** on any platform,
then type a sequence below one key at a time. Keytips appear on the supported Home
controls and menu items. On macOS, use F10 (Fn+F10 if required by your keyboard); Option
remains available for entering accented characters.

| Sequence after Alt/F10 | Action |
|---|---|
| `H A L` / `H A C` / `H A R` | Align left / center / right |
| `H V S` or legacy `E S` | Open Paste Special |
| `H O I` or legacy `O C A` | AutoFit selected columns |

In Paste Special, **T/V/F/C** select formats/values/formulas/comments, and **E** toggles
Transpose. **Enter** applies the selected options; **Escape** cancels the dialog.
These letters also work with Alt held on Windows/Linux/BSD.

Escape backs out one keytip level; Alt/F10 again exits keytips. Clicking, scrolling,
or switching windows cancels navigation. Access keys do not start while editing text
or using another dialog. This is initial support for these Home and legacy paths;
other ribbon commands and full mouse-free navigation remain to be implemented.
Browsers or desktop environments may reserve Alt/F10 for their own menus.

### Logs

The desktop app writes its log to standard error and to `turaexcel.log` in the `logs` folder
next to its settings: `~/.config/turaexcel/logs` on Linux and BSD (`$XDG_CONFIG_HOME/turaexcel/logs`
when set), `~/Library/Application Support/TuraExcel/logs` on macOS and
`%APPDATA%\TuraExcel\logs` on Windows. Each start moves the previous log to `turaexcel.1.log` and
that one to `turaexcel.2.log`, so the log of a run that crashed survives the next start; attach
them to a bug report. A log file stops growing at 16 MiB. By default TuraExcel's own crates log
at `info` and everything else at `warn`; `RUST_LOG` replaces that with env_logger-style
directives, e.g. `RUST_LOG=debug` or `RUST_LOG=warn,turaexcel_engine=debug` (a trailing `*`
matches a prefix: `turaexcel*=debug`). Runs with `TURAEXCEL_NO_PREFS` set (no saved settings)
log to standard error only.

## For agents: MCP, CLI and the control channel

```sh
turaexcel-cli mcp                                              # MCP server: the open window while AI agents are on
turaexcel-cli mcp --headless                                   # MCP server without a window
turaexcel-cli eval '=XLOOKUP("b",{"a","b"},{1,2})'             # → 2
turaexcel-cli run --sample budget --cmd 'home.bold={"range":"B4:F4"}' --out budget.xlsx
turaexcel-cli cat budget.xlsx --range B4:F15                   # aligned text table
turaexcel-cli commands --search chart                          # every command and its params
```

The MCP server offers tools such as `read_range`, `write_range`, `set_cell`, `evaluate_formula`,
`format_range`, `insert_chart`, `create_table`, `sort_range`, `filter` and `execute_command`
(which reaches every one of TuraExcel's commands). The desktop app's control channel adds real
pointer and keyboard input, dialogs and screenshots. See [`docs/mcp.md`](docs/mcp.md),
[`docs/cli.md`](docs/cli.md) and [`docs/control-protocol.md`](docs/control-protocol.md).

## Architecture

TuraExcel is an engine-first Cargo workspace with enforced layering (`cargo xtask layers`). The
egui frontend is a separate crate, so the UI can be swapped without touching the engine.

| Layer | Crates |
|---|---|
| L0 | `core` (addresses, values, errors, dates, input parsing) · `numfmt` (number format codes) |
| L1 | `formula` (lexer, parser, printer, reference adjustment) · `functions` (worksheet function library) |
| L2 | `model` (workbook, sheets, copy-on-write cells, styles, tables, charts…) · `calc` (dependency graph, evaluator, dynamic arrays) · `xlsx` (XLSX, CSV, plus XLSB and ODS data import) |
| L3 | `chart` (toolkit-free chart layout and rendering) |
| L5 | `engine` (session, commands, history, clipboard, fill, sort, filter, file I/O) |
| L6 | `ui-egui` (spreadsheet UI, control channel) · `mcp` (MCP server) |
| L7 | `apps/turaexcel`, `apps/turaexcel-cli`, `apps/turaexcel-web` |

- **Contributor and agent rules** (clean-room, asset policy, never-crash, quality gates): [`AGENTS.md`](AGENTS.md)
- **Bundled assets:** each one is listed with its licence in [`ATTRIBUTION.md`](ATTRIBUTION.md)
- **Releases:** tagged `turaexcel-v<version>` in the TuraOffice repository (never marked latest); the packaging scripts are in `packaging/`, inherited from GridCraft and not yet adapted

## Roadmap

TuraExcel is in **alpha**: the core workflow works end to end, but depth, fidelity and file
compatibility are still rough. It covers 89% of standard ribbon commands in our catalog
([`docs/parity-checklist.md`](docs/parity-checklist.md)) and 514 standard worksheet functions
([`docs/function-parity.md`](docs/function-parity.md)); this is a parity inventory, not a count of working implementations. Weighted by what spreadsheet users rely on, we
estimate it is about 50% ready for real work. Next up: XLSX fidelity on real-world files, very large
workbooks and multi-threaded recalc, chart depth, text in every script, and `.xls` import. Stage,
numbers and estimates are in [ROADMAP.md](ROADMAP.md); the ranked work list is [`docs/gaps.md`](docs/gaps.md).

## Releases

A release is cut from `main` of the TuraOffice repository:

1. Set the version: `cargo xtask version set X.Y.Z` (it changes `[workspace.package] version` in
   `Cargo.toml`), commit it with `Cargo.lock`.
2. Push a tag `turaexcel-vX.Y.Z` that equals that version. The workflow
   `.github/workflows/turaexcel-release.yml` refuses a tag that doesn't match.
3. It builds and publishes the GitHub release "TuraExcel X.Y.Z" (never marked the repository's
   latest, so TuraWord's and TuraPPT's releases keep theirs) with:
   `turaexcel-X.Y.Z-macos-universal.dmg`, `turaexcel-cli-X.Y.Z-macos-universal.zip`,
   `turaexcel-X.Y.Z-windows-x64.msi`, `turaexcel-X.Y.Z-windows-x64-portable.zip`,
   `turaexcel-web-X.Y.Z.zip` (the browser version, which the TuraOffice server's
   `turaoffice-update` publishes at `/app/turaexcel/`) and `SHA256SUMS.txt`. The release is
   published even when the Mac job fails; re-running that job later adds the DMG. Without signing
   secrets the Mac build is ad-hoc signed and the Windows build unsigned (`packaging/macos`,
   `packaging/windows/sign.ps1`).

Running the workflow by hand builds the same files as workflow artifacts without publishing (give
it an existing tag to publish that release). `.github/workflows/turaexcel-ci.yml` runs the
`cargo xtask ci` checks on every push to `main` and pull request touching `TuraExcel/`. Both build
the craft-libs crates and the egui, winit and winprint.rs forks from the public storytold
repositories at the revisions in `Cargo.lock`; if those ever become unavailable, vendor them under
`third_party/` as TuraPPT did.

## Fonts

The craft-fonts pack is vendored under `third_party/craft-fonts` (the same pack TuraPPT uses);
`.cargo/config.toml` passes it to the build as `CRAFT_FONTS_DIR`. TuraExcel embeds only the faces
its font policy allows (`crates/ui-egui/src/craft_fonts_policy.rs`): never Adobe, Source or Noto CJK.

## License and credits

Licensed under either the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE),
at your option. Copyright (c) 2026 ArtCraft Team and the GridCraft contributors; TuraExcel changes
(c) 2026 Turacoz. Required notices are in [NOTICE](NOTICE); bundled assets are listed in
[ATTRIBUTION.md](ATTRIBUTION.md).
