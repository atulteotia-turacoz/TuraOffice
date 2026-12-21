# Rules for agents in TuraPPT

1. TuraPPT lives in `TuraPPT/` of github.com/atulteotia-turacoz/TuraOffice, branch `main` (read the root `AGENTS.md` too). Commit only when asked.
2. Rust only for app code; no Tauri, Electron or webview. `unsafe` is forbidden.
3. Engine state changes only through registered commands (`crates/engine/src/cmd/*`), so the CLI
   and MCP can do everything a panel does. Colours, sizes and fonts come from theme tokens.
4. Do not present partial or placeholder behaviour as success; say what is missing.
5. User-facing text goes through `tl!` with English as the key.
6. Fix lint findings instead of silencing them. Non-test code should not panic.
7. Do not delete, weaken or `#[ignore]` a test to make a check pass. A bug fix adds a test that
   fails without it.
8. Write features and assets ourselves: do not copy another product's code, artwork or templates.
   Matching PowerPoint's behaviour and file format is the goal; copying Microsoft's assets is not.
9. Keep secrets and personal details out of code, logs and fixtures.
10. Run the checks below for the crates you change, and report what ran and what did not.

## This repository

TuraPPT is a pure-Rust presentation application (PowerPoint parity target) for macOS, Windows, Linux, FreeBSD and the web (WASM). Internal fork of DeckCraft, maintained by Turacoz; no upstream repositories are needed to build.

- Layout (crates in `crates/`, by layer; `cargo xtask layers` checks it): L0 `geom`, `color`; L1 `model`, `fonts`; standalone `account` (the client of the TuraOffice account server in `../accounts`); L2 `text`, `media`, `anim`, `format` (.turappt); L3 `render` (vello_cpu), `pptx`, `ppt` (97-2003 import); L4 `pdf` (export); L5 `engine` (session, history, commands, tools, keys); L6 `ui-egui`, `mcp` (nothing below L6 depends on egui, eframe, winit or rfd). Apps in `apps/`: `turappt` (desktop), `turappt-cli`, `turappt-web`. Preset shape geometry comes from `third_party/craft-drawingml`.
- Commands: each is a file under `crates/engine/src/cmd/*` with id, label, menu place, shortcut, params doc, `enabled` and `run`. Pointer gestures go through `Session::pointer`, keys through `Session::key`.
- Panic guard: `Session::execute` runs every command inside `crates/engine/src/guard.rs`.
- Checks for the crates you changed: `cargo fmt --check` (not `--all`, which would also reformat `third_party/`), `cargo clippy -p <crate> --all-targets -- -D warnings`, `cargo test -p <crate>` (or `cargo nextest run -p <crate>`), `cargo xtask wasm`, `cargo xtask assets` when assets change. `cargo xtask ci` runs all of them plus the layering check for the whole workspace.
- `unsafe`: forbidden by the workspace lint (`unsafe_code = "forbid"`); no module uses it. Crates set `[lints] workspace = true`, and production crate roots declare the clippy deny attributes before modules.
- Attribution: `ATTRIBUTION.md` (a row per file under `assets/`, `docs/images/`; `cargo xtask assets` checks it) and `NOTICE`. Keep the original DeckCraft copyright lines in `LICENSE-*` and `NOTICE`: the licences require them. Do not add ArtCraft names or logos (trademarks).
- Vendored code: every former git dependency lives in `third_party/<crate>` and is wired through path dependencies and `[patch.crates-io]` in the root `Cargo.toml`. Change it in place; there is no upstream to sync with.
- Fonts and translations: `.cargo/config.toml` points `CRAFT_FONTS_DIR` at `third_party/craft-fonts` and `CRAFT_I18N_DIR` at `third_party/craft-i18n` (catalog `locales/<lang>/turappt.tsv`). `crates/fonts/build.rs` excludes Adobe's Source Sans/Serif/Han families and Noto CJK.
- Run: `cargo run --release -p turappt -- --sample --control 7990` starts the app with a sample deck and the control channel (JSON lines on `127.0.0.1:7990`; methods in `crates/ui-egui/src/control.rs`, docs in `docs/control-protocol.md`). Headless: `turappt-cli render --sample --all --scale 1 out/` and `turappt-cli run --sample --cmd ... --export out.png`. MCP: `turappt-cli mcp --automation-read-root DIR --automation-write-root DIR` confines the headless server to those folders; `turappt-cli mcp --connect 7990` drives a running app, which the roots do not confine. See `docs/mcp.md`.
- Headless column: `docs/parity-checklist.md` rows may carry a fifth `Headless` cell, `no (<reach>)` or `partial (<reach>)` with a reach of `window`, `os` or `engine-gap`; without one a row is `unknown`, and `cargo xtask parity` counts them in the summary. The rows name no command ids yet, so the check refuses `yes`: adding the engine command id a row needs comes first.
- Notes and progress: `plan/` is an optional gitignored notebook. Committed: `ROADMAP.md` (progress log), `docs/gaps.md` (work list), `docs/roadmap.md`, `docs/parity-checklist.md` (`cargo xtask parity` regenerates its summary), `docs/target-app-parity.md`, `docs/architecture.md`.
- Contributor credits: `docs/contributors.md`.
- macOS: if `cc` fails with `unable to locate xcodebuild`, build with `DEVELOPER_DIR=/Library/Developer/CommandLineTools`.
