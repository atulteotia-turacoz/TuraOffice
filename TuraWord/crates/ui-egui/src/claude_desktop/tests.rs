//! Use with Claude Desktop: the gate, the requests Claude may send, and the pane's Connect and Disconnect against a
//! configuration file in a temporary folder (never the real one; Claude Desktop is never started).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use turaword_account::assist::{AssistError, Consent, MODE_CLAUDE_DESKTOP, Status};
use turaword_account::fake_assist::FakeAssist;
use turaword_doc::Document;
use turaword_engine::{Session, assist};

use super::*;

/// A fresh folder with a `Claude` folder in it, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("turaword-ui-claude-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Claude")).unwrap();
        Self(dir)
    }

    fn config(&self) -> PathBuf {
        self.0.join("Claude").join("claude_desktop_config.json")
    }

    /// Paths for the window: the configuration file here, a stand-in CLI and the Claude folder; no settings folder,
    /// so no link listens.
    fn setup(&self) -> Setup {
        let cli = self.0.join("turaword-cli");
        std::fs::write(&cli, b"stand-in").unwrap();
        Setup { config_path: Some(self.config()), cli: Some(cli), folder: Some(self.0.join("Documents").join("Claude")), settings_dir: None }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const OTHERS: &str = r#"{"theme": "dark", "mcpServers": {"filesystem": {"command": "npx", "args": ["-y", "server"]}}}"#;

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn ok_status() -> Status {
    Status {
        enabled: true,
        modes: vec![MODE_CLAUDE_DESKTOP.into()],
        consent: Consent { given: true, version: Some(1), at: Some(1) },
        notice_version: 1,
        ..Status::default()
    }
}

/// Each condition the gate checks refuses Claude's request with its own reason; with all of them met it lets it in.
#[test]
fn the_gate_refuses_until_signed_in_allowed_and_agreed() {
    let refused = |status: Option<&Result<Status, AssistError>>, stopped: bool| gate(status, stopped).unwrap_err();
    assert!(refused(None, false).contains("checking"));
    assert!(refused(Some(&Err(AssistError::NotSignedIn)), false).contains("Sign in"));
    assert!(!refused(Some(&Err(AssistError::Offline)), false).is_empty());
    let off = Status { enabled: false, ..ok_status() };
    assert!(refused(Some(&Ok(off)), false).contains("turned off"));
    let no_mode = Status { modes: vec!["chatgpt_signin".into(), "api_key".into()], ..ok_status() };
    assert!(refused(Some(&Ok(no_mode)), false).contains("does not allow Claude Desktop"));
    let no_consent = Status { consent: Consent::default(), ..ok_status() };
    assert!(refused(Some(&Ok(no_consent)), false).contains("Agree"));
    assert!(refused(Some(&Ok(ok_status())), true).contains("stopped"));
    assert_eq!(gate(Some(&Ok(ok_status())), false), Ok(()));
}

fn app_with(server: &FakeAssist) -> WordApp {
    let mut s = Session::new(Document::from_text("The patients were randomised."));
    let fake = server.clone();
    assist::set_transport(&mut s, Some(Arc::new(move || Box::new(fake.clone()))));
    WordApp::new(s, crate::Services::default())
}

fn ask(app: &mut WordApp, method: &str, params: Value) -> Value {
    let (req, _rx) = craft::automation::control::ControlRequest::new(method, params);
    match answer(app, &egui::Context::default(), &req) {
        Reply::Done(v) => v,
        _ => panic!("{method}: not answered at once"),
    }
}

/// Claude's requests go through the gate on every call, run confined to the Claude folder, and may not use input,
/// screenshots or this feature's own command; Stop refuses them until Allow again.
#[test]
fn claudes_requests_pass_the_gate_and_stay_in_the_claude_folder() {
    let scratch = Scratch::new();
    let folder = scratch.0.join("Claude-folder");
    std::fs::create_dir_all(&folder).unwrap();
    let server = FakeAssist::new().with_modes(&[MODE_CLAUDE_DESKTOP]);
    let mut app = app_with(&server);
    app.claude.roots = AutomationRoots::new(Some(&folder), Some(&folder)).unwrap();
    let run = json!({"command": "document.text"});
    // The server hasn't answered yet: refused, and the status is asked for.
    let first = ask(&mut app, "engine.execute", run.clone());
    assert_eq!(first["ok"], false, "{first}");
    assert!(assist::status(&app.session).is_some(), "the refusal asked the server");
    // No consent yet.
    let no_consent = ask(&mut app, "engine.execute", run.clone());
    assert!(no_consent["error"].as_str().unwrap().contains("Agree"), "{no_consent}");
    // Agreed: the document's text comes back.
    app.run("assist.consent", json!({"accept": true})).unwrap();
    let ok = ask(&mut app, "engine.execute", run.clone());
    assert_eq!(ok["ok"], true, "{ok}");
    assert!(ok["result"]["text"].as_str().unwrap().contains("randomised"));
    // Files only inside the Claude folder.
    let outside = scratch.0.join("outside.docx");
    let saved = ask(&mut app, "engine.execute", json!({"command": "file.saveAs", "params": {"path": outside.to_string_lossy()}}));
    assert_eq!(saved["ok"], false, "{saved}");
    assert!(!outside.exists());
    let inside = folder.join("inside.docx");
    let saved = ask(&mut app, "engine.execute", json!({"command": "file.saveAs", "params": {"path": inside.to_string_lossy()}}));
    assert_eq!(saved["ok"], true, "{saved}");
    // No input, no window screenshots, and never this feature's own command.
    for method in ["ui.click", "ui.key", "ui.type", "ui.screenshot", "ui.clipboard"] {
        assert_eq!(ask(&mut app, method, json!({}))["ok"], false, "{method}");
    }
    let own = ask(&mut app, "engine.execute", json!({"command": COMMAND, "params": {"action": "connect", "confirm": true}}));
    assert_eq!(own["ok"], false, "{own}");
    // Stop refuses; Allow again lets Claude in again.
    app.run(COMMAND, json!({"action": "stop"})).unwrap();
    let stopped = ask(&mut app, "engine.execute", run.clone());
    assert!(stopped["error"].as_str().unwrap().contains("stopped"), "{stopped}");
    app.run(COMMAND, json!({"action": "allow"})).unwrap();
    assert_eq!(ask(&mut app, "engine.execute", run.clone())["ok"], true);
    // The administrator turns Claude Desktop off: refused at the next status.
    server.set_enabled(false);
    app.run("assist.status", json!({"refresh": true})).unwrap();
    assert_eq!(ask(&mut app, "engine.execute", run)["ok"], false);
}

/// Without `confirm`, Connect and Disconnect only say what would change, so a sweep over every command with empty
/// params writes nothing; a window given no paths has nothing to connect; Claude's own (confined) requests can't run it.
#[test]
fn the_command_writes_only_when_confirmed() {
    let server = FakeAssist::new();
    let mut bare = app_with(&server);
    assert_eq!(bare.run(COMMAND, json!({})).unwrap()["status"], "noClaude");
    assert!(bare.run(COMMAND, json!({"action": "connect", "confirm": true})).is_err(), "no paths: nothing to connect");
    let scratch = Scratch::new();
    std::fs::write(scratch.config(), OTHERS).unwrap();
    let mut app = app_with(&server).with_claude_desktop(scratch.setup());
    for action in ["connect", "disconnect"] {
        let preview = app.run(COMMAND, json!({"action": action})).unwrap();
        assert_eq!(preview["preview"], true, "{preview}");
    }
    let preview = app.run(COMMAND, json!({"action": "connect"})).unwrap();
    assert_eq!(preview["entry"]["args"][1], "--claude-desktop");
    assert_eq!(std::fs::read_to_string(scratch.config()).unwrap(), OTHERS, "a preview writes nothing");
    let roots = AutomationRoots::new(Some(&scratch.0), Some(&scratch.0)).unwrap();
    let confined = file_access::confine(roots.as_ref(), || app.run(COMMAND, json!({"action": "connect", "confirm": true})));
    assert!(confined.is_err(), "an agent can't connect itself");
    assert_eq!(std::fs::read_to_string(scratch.config()).unwrap(), OTHERS);
    assert!(!app.ui.claude_desktop);
}

/// A new notice (version 2) asks everyone again: consent given for version 1 no longer counts, the pane asks again
/// and Claude Desktop's requests are refused until the person agrees to the new version.
#[test]
fn a_new_notice_version_refuses_claude_until_agreed_again() {
    let stale = Status { consent: Consent { given: true, version: Some(1), at: Some(1) }, notice_version: 2, ..ok_status() };
    assert!(gate(Some(&Ok(stale)), false).unwrap_err().contains("Agree"));
    let scratch = Scratch::new();
    let folder = scratch.0.join("Claude-folder");
    std::fs::create_dir_all(&folder).unwrap();
    let server = FakeAssist::new().with_modes(&[MODE_CLAUDE_DESKTOP]).consented();
    let mut app = app_with(&server);
    app.claude.roots = AutomationRoots::new(Some(&folder), Some(&folder)).unwrap();
    let run = json!({"command": "document.text"});
    app.run("assist.status", json!({"refresh": true})).unwrap();
    assert_eq!(ask(&mut app, "engine.execute", run.clone())["ok"], true, "agreed to version 1");
    server.set_notice_version(2);
    app.run("assist.status", json!({"refresh": true})).unwrap();
    assert_eq!(assist::state_code(&app.session), "consent_required", "the pane asks again");
    let refused = ask(&mut app, "engine.execute", run.clone());
    assert!(refused["error"].as_str().unwrap().contains("Agree"), "{refused}");
    app.run("assist.consent", json!({"accept": true})).unwrap();
    assert_eq!(server.consent(), Some(2), "the agreement names the notice shown, version 2");
    assert_eq!(ask(&mut app, "engine.execute", run)["ok"], true);
}

type H<'a> = egui_kittest::Harness<'a, WordApp>;

fn click(h: &mut H<'_>, name: &str) {
    h.query_all_by_label(name).find(|n| n.accesskit_node().role() == Role::Button).unwrap_or_else(|| panic!("no button {name}")).click();
    h.run_steps(3);
}

fn has_text(h: &H<'_>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// The pane's section: Connect shows the file and the exact entry first, Confirm writes it beside the other servers
/// (with a backup) and asks for a restart; Disconnect removes only TuraWord's entry.
#[test]
fn the_pane_connects_and_disconnects_after_a_confirmation() {
    let scratch = Scratch::new();
    std::fs::write(scratch.config(), OTHERS).unwrap();
    let server = FakeAssist::new().with_modes(&[MODE_CLAUDE_DESKTOP]).consented();
    let app = app_with(&server).with_claude_desktop(scratch.setup());
    let mut h = crate::test_harness::builder().with_size(egui::vec2(1600.0, 1400.0)).build_eframe(|_| app);
    h.run_steps(2);
    h.state_mut().run("ui.assist", json!({"action": "open"})).unwrap();
    h.run_steps(5);
    assert!(has_text(&h, "Not connected."), "the entry's state shows");
    click(&mut h, "Connect to Claude Desktop");
    assert!(has_text(&h, "claude_desktop_config.json"), "the confirmation names the file");
    assert!(has_text(&h, "--claude-desktop"), "and shows the entry");
    assert_eq!(std::fs::read_to_string(scratch.config()).unwrap(), OTHERS, "nothing changes before Confirm");
    click(&mut h, "Confirm and connect");
    let v = read(&scratch.config());
    assert_eq!(v["mcpServers"]["turaword"]["args"][1], "--claude-desktop");
    assert_eq!(v["mcpServers"]["filesystem"]["command"], "npx");
    assert_eq!(v["theme"], "dark");
    assert!(scratch.0.join("Claude").join("claude_desktop_config.json.bak").is_file());
    assert!(h.state().ui.claude_desktop);
    assert!(has_text(&h, "Restart Claude Desktop"));
    click(&mut h, "Disconnect from Claude Desktop");
    click(&mut h, "Confirm and disconnect");
    let v = read(&scratch.config());
    assert!(v["mcpServers"].get("turaword").is_none());
    assert_eq!(v["mcpServers"]["filesystem"]["command"], "npx");
    assert!(!h.state().ui.claude_desktop);
}
