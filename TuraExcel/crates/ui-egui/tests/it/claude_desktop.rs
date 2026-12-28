//! "Use with Claude Desktop" in the AI assistant pane: Connect shows exactly what changes before
//! it writes, then adds TuraExcel's entry to Claude Desktop's configuration file and keeps every
//! other server and a backup; Disconnect removes only that entry; without Claude Desktop's folder
//! nothing can be connected. Every path is a temporary one: the real configuration is never read.

use std::path::PathBuf;
use std::sync::Arc;

use egui_kittest::kittest::Queryable as _;
use serde_json::{Value, json};
use turaexcel_account::docs::Transport;
use turaexcel_account::fake_assist::FakeAssist;
use turaexcel_ui_egui::panes::assist::{Mode, open};

type Harness = crate::common::Harness;

fn temp(label: &str) -> PathBuf {
    #[allow(clippy::disallowed_methods)] // native-only fixture
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("turaexcel-claude-desktop-{label}-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A window with the pane open, the in-memory server, and Claude Desktop's file at `config`.
fn window(dir: &std::path::Path, config: PathBuf) -> Harness {
    let fake = FakeAssist::new();
    let mut s = crate::support::blank_session();
    s.assist.set_transport(Some(Arc::new(move || Arc::new(fake.clone()) as Arc<dyn Transport>)));
    // Tall enough that the section at the end of the pane shows without scrolling.
    let builder = crate::common::builder().with_size(egui::vec2(1200.0, 1600.0));
    let mut h = crate::common::harness_with(builder, crate::common::app(s), 3);
    let app = h.state_mut();
    app.claude.config_path = Some(config);
    app.claude.cli = Some(dir.join("bin").join("turaexcel-cli"));
    app.claude.folder = Some(dir.join("Claude files"));
    let ctx = h.ctx.clone();
    open(h.state_mut(), &ctx, Mode::Ask, false);
    for _ in 0..300 {
        crate::support::frames(&mut h, 1);
        if h.query_by_label("Use with Claude Desktop").is_some() && !h.state().session.assist.busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    crate::support::frames(&mut h, 3);
    h
}

fn read(path: &std::path::Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn connect_shows_what_changes_then_writes_only_turaexcels_entry() {
    let dir = temp("connect");
    let claude = dir.join("Claude");
    std::fs::create_dir_all(&claude).unwrap();
    let config = claude.join("claude_desktop_config.json");
    let before = r#"{"mcpServers": {"filesystem": {"command": "npx", "args": ["-y", "x"]}}, "globalShortcut": "Alt+Space"}"#;
    std::fs::write(&config, before).unwrap();
    let mut h = window(&dir, config.clone());
    assert!(h.query_by_label("Not connected.").is_some());

    h.get_by_label("Connect to Claude Desktop").click();
    crate::support::frames(&mut h, 3);
    // The confirmation names the file, the entry and the backup, and nothing is written yet.
    assert!(h.query_by_label(&config.display().to_string()).is_some());
    assert!(h.query_by_label_contains("\"--claude-desktop\"").is_some(), "the exact entry is shown");
    assert!(h.query_by_label("Every other server and setting in the file stays as it is.").is_some());
    assert!(h.query_by_label_contains("claude_desktop_config.json.bak").is_some());
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
    h.get_by_label("Cancel changing Claude Desktop's settings").click();
    crate::support::frames(&mut h, 3);
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before, "Cancel writes nothing");

    h.get_by_label("Connect to Claude Desktop").click();
    crate::support::frames(&mut h, 3);
    h.get_by_label("Confirm and connect").click();
    crate::support::frames(&mut h, 3);
    let after = read(&config);
    assert_eq!(after["mcpServers"]["filesystem"]["command"], "npx");
    assert_eq!(after["globalShortcut"], "Alt+Space");
    assert_eq!(after["mcpServers"]["turaexcel"]["args"][1], "--claude-desktop");
    assert_eq!(std::fs::read_to_string(dir.join("Claude").join("claude_desktop_config.json.bak")).unwrap(), before);
    assert!(dir.join("Claude files").is_dir(), "Claude's folder is made on connect");
    assert!(h.state().claude.connected);
    assert!(h.query_by_label("Connected.").is_some());
    assert!(h.query_by_label("Restart Claude Desktop to apply.").is_some());

    h.get_by_label("Disconnect").click();
    crate::support::frames(&mut h, 3);
    h.get_by_label("Confirm and disconnect").click();
    crate::support::frames(&mut h, 3);
    let after = read(&config);
    assert!(after["mcpServers"].get("turaexcel").is_none());
    assert_eq!(after["mcpServers"]["filesystem"]["command"], "npx");
    assert!(!h.state().claude.connected);
}

#[test]
fn without_claude_desktop_nothing_can_be_connected() {
    let dir = temp("missing");
    let config = dir.join("Claude").join("claude_desktop_config.json");
    let mut h = window(&dir, config.clone());
    assert!(h.query_by_label_contains("Claude Desktop not found").is_some());
    h.get_by_label("Connect to Claude Desktop").click();
    crate::support::frames(&mut h, 3);
    assert!(h.query_by_label("Confirm and connect").is_none(), "the button is turned off");
    // The command says why, and creates nothing.
    let e = h.state_mut().run("ui.claudeDesktop.connect", json!({"confirm": true})).unwrap_err();
    assert!(e.contains("Claude Desktop not found"), "{e}");
    assert!(!dir.join("Claude").exists());
}
