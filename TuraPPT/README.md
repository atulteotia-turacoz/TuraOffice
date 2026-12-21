# TuraPPT

Internal presentation app (PowerPoint-style editor and slide show), written in pure Rust.
Opens and saves .pptx, imports PowerPoint 97–2003 .ppt, exports PDF and images, and presents
full screen. Runs on macOS, Windows and Linux. Every button is also a command that the CLI and
AI agents (through MCP) can drive.

## What works today

TuraPPT is in alpha, heading for beta (see the [roadmap](ROADMAP.md)).
Today it can:

- **Make decks**: slide masters and eleven layouts with placeholders that inherit position and
  formatting, eight original themes with colour and font schemes, sections, notes, comments,
  headers and footers, custom slide sizes.
- **Draw**: 150+ preset shapes with adjust handles, connectors that stay glued to shapes, freeform,
  curve and scribble tools, merge shapes (union, combine, fragment, intersect, subtract), gradient,
  picture and pattern fills, outlines with dashes and arrowheads, shadows, glow, soft edges and
  reflections.
- **Write**: in-place text editing with full font and paragraph formatting, bullets and numbering,
  columns, autofit, vertical text, fields and hyperlinks.
- **Add content**: pictures with crop and corrections, tables with styles, charts, SmartArt basics,
  audio and video (MP3, AAC, FLAC, ALAC, Ogg, Opus, WAV, AIFF; H.264, HEVC, VP9, AV1).
- **Present**: transitions (including Morph), entrance/emphasis/exit and motion-path animations,
  by-paragraph builds, full-screen slide show, presenter view, pen, rehearse timings, media playback.
- **Exchange files**: open and save .pptx presentations, open PowerPoint 97–2003 .ppt/.pot/.pps files (import only: Save asks for a new name), export PDF (slides, notes pages, handouts
  with selectable text), PNG/JPEG, an animated GIF of the deck and outlines. Unsaved work is kept by AutoRecover.
- **Automate**: 200+ commands with undo, all scriptable from the CLI, a JSON control channel and an
  MCP server for AI agents.
- **Sign in** (optional): accounts on the Tura account server shared with TuraWord, with roles,
  per-app access and invites managed in File › Account ([docs/accounts.md](docs/accounts.md)).

<table>
  <tr>
    <td width="50%"><img alt="A selected shape with the Shape Format tab" src="docs/images/shape-format.png"><br><sub>Shape Format contextual tab and selection handles</sub></td>
    <td width="50%"><img alt="The Format Shape pane editing a gradient fill" src="docs/images/format-pane.png"><br><sub>Format Shape pane: gradient type, direction and stops</sub></td>
  </tr>
  <tr>
    <td width="50%"><img alt="Slide Sorter view with transitions under each slide" src="docs/images/slide-sorter.png"><br><sub>Slide Sorter with each slide's transition</sub></td>
    <td width="50%"><img alt="TuraPPT in dark mode showing a chart slide" src="docs/images/dark-mode.png"><br><sub>Dark mode, with a native chart</sub></td>
  </tr>
</table>

<p align="center">
  <img alt="All eight slides of the Northern Lights sample deck" src="docs/images/sample-deck.png" width="900"><br>
  <sub>The built-in sample deck, rendered by <code>turappt-cli render --sample --all</code></sub>
</p>

## Getting started

PDF export uses the shared `craft-pdf` writer with import features disabled. See
[`crates/pdf/README.md`](crates/pdf/README.md) for the dependency and validation requirements.

```sh
git clone https://github.com/atulteotia-turacoz/TuraOffice
cd TuraOffice/TuraPPT
cargo run --release -p turappt-cli -- render --sample --all --scale 1 out/
```

On Linux, the build also needs the ALSA headers for slide-show sound: `alsa-lib-devel` on Fedora,
`libasound2-dev` on Debian and Ubuntu, `alsa-lib` on Arch. Without them it stops at `alsa-sys`.

Fonts come from [craft-fonts](third_party/craft-fonts): clone it next to this repo
(`../craft-fonts`) and local builds pick it up automatically; without it TuraPPT uses your system
fonts.

Each TuraPPT [GitHub release](https://github.com/atulteotia-turacoz/TuraOffice/releases) (tags `turappt-v<version>`) has ready-made builds, on Linux as
an AppImage, a `.deb`, an `.rpm` and a tarball. On Gentoo, the community [::snakebyte
overlay](https://github.com/switch87/snakebyte-overlay) packages the Linux release as
`app-office/turappt-bin` (not maintained by the TuraPPT team):

```sh
eselect repository add snakebyte git https://github.com/switch87/snakebyte-overlay.git
emaint sync -r snakebyte
echo 'app-office/turappt-bin ~amd64' >> /etc/portage/package.accept_keywords/turappt
emerge --ask app-office/turappt-bin
```

### Logs

The desktop app writes its `log` records to standard error and to `logs/turappt.log` in the
settings directory, beside `ui.json` and `prefs.json` (Linux `~/.config/turappt/logs/`, or
`$XDG_CONFIG_HOME/turappt/logs/`; macOS `~/Library/Application Support/TuraPPT/logs/`; Windows
`%APPDATA%\TuraPPT\logs\`). A start from a desktop menu or the Dock has no terminal, so this file
is what to attach to a bug report: the crash guard's panic report, a failed crash-recovery save,
Parts skipped on import and audio output problems land there. Each launch moves the
previous log to `turappt.1.log` (and that one to `turappt.2.log`), so the log of a run that
crashed survives the next start. The file stops growing at 16 MiB. `--version` writes no file.

| Variable | Effect |
|---|---|
| `RUST_LOG` | Log levels for standard error and the log file. Default: `info` for TuraPPT's own crates, `warn` for everything else. env_logger-style directives replace that, e.g. `RUST_LOG=debug`, `RUST_LOG=warn,turappt_pptx=trace` or `RUST_LOG=info,wgpu_core=warn`; a directive ending in `*` covers every target starting with it (`turappt*=debug`). |

The logger is `apps/turappt/src/logging.rs`; the realtime audio callback does not log. The web
app logs to the browser console instead.

## Agents, CLI and MCP

Every action in TuraPPT is a command with a stable id, so people, scripts and AI agents use the
same verbs:

```sh
turappt-cli commands format.          # list commands
turappt-cli run --sample --cmd 'slide.new={"layout":"titleOnly","title":"Hello"}' --save hello.turappt
turappt-cli mcp                       # MCP server over stdio (headless)
turappt-cli mcp --connect 7990 --control-token-file PATH   # drive the running app with its token file
turappt-cli mcp --automation-read-root DIR --automation-write-root DIR   # confine the headless agent to folders
```

## Admin control

An administrator can lock settings, turn commands off, offer the company's templates in File › New
and show its name and logo, with one `policy.json` per computer and no server. See
[docs/admin-policy.md](docs/admin-policy.md).

## Roadmap

TuraPPT is in **alpha**. It covers **85% of the features tracked in [`docs/target-app-parity.md`](docs/target-app-parity.md) by breadth** (93% of the core
ones, measured) and is about **55% ready for real work across all tracked capabilities** (estimated).
See [ROADMAP.md](ROADMAP.md) for the stage, numbers by dimension and what's next,
[docs/target-app-parity.md](docs/target-app-parity.md) for the full assessment,
[docs/gaps.md](docs/gaps.md) for every known shortfall and
[docs/parity-checklist.md](docs/parity-checklist.md) for the feature-by-feature checklist.

## License and credits

TuraPPT is an internal fork of DeckCraft (MIT OR Apache-2.0), renamed and maintained by Turacoz.
It stays under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
Original work: Copyright (c) 2026 ArtCraft Team and the DeckCraft contributors. Required notices
are in [NOTICE](NOTICE); the licences require keeping them in copies of this code.

Former git dependencies (craft-libs, the egui/winit/cpal forks, vectorcraft, winprint), the
craft-fonts font files and the craft-i18n catalogs are vendored under [`third_party/`](third_party/),
each with its own licence, so builds need no access to their original repositories.

Bundled fonts, icons, images and other assets keep their own open licenses; each one is listed
with its author, source and license in [ATTRIBUTION.md](ATTRIBUTION.md).

