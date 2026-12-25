# Rules for agents in TuraExcel

1. TuraExcel lives in `TuraExcel/` of github.com/atulteotia-turacoz/TuraOffice, branch `main` (read the root `AGENTS.md` too). Commit only when asked.
2. Rust only for app code; no Tauri, Electron or webview, no handwritten JavaScript. `unsafe` is forbidden.
3. Engine state changes only through registered commands (`crates/engine/src/cmd/*`), so the CLI
   and MCP can do everything a panel does. Colours, sizes and fonts come from theme tokens
   (`theme::Tokens`).
4. Do not present partial or placeholder behaviour as success; say what is missing, in the app and
   in CLI and automation results.
5. User-facing text goes through the translation system with English as the key
   (`i18n::current(ctx).tr("…")`, or the `tr` helpers in `widgets.rs`); add English only.
6. Fix lint findings instead of silencing them (no new `allow` attributes or lint-config edits).
   Non-test code should not panic.
7. Do not delete, weaken or `#[ignore]` a test to make a check pass. A bug fix adds a test that
   fails without it.
8. Write features and assets ourselves: do not copy another product's code, artwork, templates or
   wording, and do not read GPL, LGPL or AGPL source. Matching Excel's behaviour and file format is
   the goal; copying Microsoft's assets is not. Feature labels use no other company's trademarked
   product or feature names: describe the feature in our own words.
9. Keep secrets and personal details out of code, logs and fixtures.
10. Run the checks below for the crates you change, and report what ran and what did not.

## This repository

TuraExcel is a pure-Rust spreadsheet application (Excel parity target) on egui/eframe for macOS, Windows, Linux, FreeBSD and the web (WASM). Internal fork of GridCraft (storytold/gridcraft, forked at `75bd528a468fd42a1ad2855fd82a1d691c35bcec`), maintained by Turacoz; there is no upstream to sync with.

- Layout (`cargo xtask layers` checks it): L0 `core`, `numfmt`, `pdf`, `sandbox`, `account` (TuraOffice sign-in and shared-document client); L1 `formula`, `functions`, `math`; L2 `model`, `calc` (dependency graph, evaluator), `xlsx` (XLSX read/write, CSV, XLS/XLSB/ODS import); L3 `chart`; L5 `engine` (session, commands, history, file I/O); L6 `ui-egui`, `mcp`; L7 apps. Nothing below L6 depends on egui, eframe, winit or rfd. Apps in `apps/`: `turaexcel` (desktop), `turaexcel-cli` (headless, MCP), `turaexcel-web` (trunk). `xtask/` holds the checks.
- Commands: `crates/engine/src/cmd/*`; ids follow the ribbon (`home.bold`, `data.sortAscending`) plus primitives (`cell.set`, `range.setValues`). UI-only commands live in `crates/ui-egui`. Panels act through `app.run(id, params)`. A command called with empty params runs with defaults or returns an error; only menu-style invocation opens a dialog (`UiRequest::Dialog`).
- Files: `.xlsx` is the default save format (Save on a new workbook suggests `Book1.xlsx`); PDF export is `file.exportPdf` and a Save As type. Markers that saved workbooks depend on keep their GridCraft names: the `gridcraft:latex:` equation marker, the pivot and filter extension namespaces, the `gridcraft_solver_*` names, and the external `craft-gridcraft-format` crate for the JSON workbook.
- Checks for the crates you changed: `cargo fmt --check`, `cargo clippy -p <crate> --all-targets -- -D warnings`, `cargo test -p <crate>`, `cargo xtask layers`, `cargo xtask assets`, `cargo xtask wasm`, `cargo xtask parity` (regenerates `docs/parity-checklist.md`), `cargo xtask i18n-report`. `cargo xtask ci` runs them for the whole workspace. Web: `cd apps/turaexcel-web && trunk build --release` (trunk ^0.22.2, wasm-bindgen 0.2.129 and wasm-opt version_131 are pinned in `Trunk.toml`).
- `unsafe`: forbidden by the workspace lint (`unsafe_code = "forbid"`); no module uses it.
- Attribution: `ATTRIBUTION.md` (a row per file under `assets/`, `docs/images/`; `cargo xtask assets` checks it; `third_party/` and `turacoz-sheets-pilot/` keep their own records) and `NOTICE`. Keep the original GridCraft copyright lines in `LICENSE-*` and `NOTICE`: the licences require them. Do not add ArtCraft names or logos (trademarks).
- Dependencies: `third_party/craft-update` is vendored (TuraOffice tag stem: releases are tagged `turaexcel-v<version>`, never marked latest) and wired as a path dependency; the other craft-libs crates and the egui/winit forks still come from storytold git revisions pinned in `Cargo.toml`. Fonts: `.cargo/config.toml` points `CRAFT_FONTS_DIR` at `third_party/craft-fonts`; `crates/ui-egui/src/craft_fonts_policy.rs` bars Adobe, Source and Noto CJK faces.
- Run: `cargo run --release -p turaexcel -- --sample sales --control 7979` (control channel; drive it with `turaexcel-cli send 7979 <method> '<json>'`, methods in `crates/ui-egui/src/control.rs`, protocol in `docs/control-protocol.md`). Offscreen render: `cargo run -p turaexcel-ui-egui --example snapshot -- --sample sales out.png`. Headless: `turaexcel-cli eval '=SUM(1,2,3)'`; `turaexcel-cli mcp --automation-read-root DIR --automation-write-root DIR` (see `docs/mcp.md`).
- Pilot: `turacoz-sheets-pilot/` is the GridCraft evaluation (faults B1 to B36 in `spec/observed-behaviour.md`, patches against upstream `79186cdf` in `fixes/`). It is data and history, not part of the build.
- Notes and progress: `plan/` is an optional gitignored notebook. Committed: `ROADMAP.md`, `docs/gaps.md`, `docs/architecture.md`, `docs/target-app-parity.md`, `docs/roadmap.md`, `docs/parity-checklist.md`, `docs/contributors.md`.
- macOS: if `cc` fails with `unable to locate xcodebuild`, build with `DEVELOPER_DIR=/Library/Developer/CommandLineTools`.
