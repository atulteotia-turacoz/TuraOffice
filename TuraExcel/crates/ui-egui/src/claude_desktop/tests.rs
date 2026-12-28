use serde_json::json;
use turaexcel_account::assist::{AssistError, AssistStatus, Consent, MODE_CHATGPT, MODE_CLAUDE_DESKTOP};

use super::*;

fn allowed() -> AssistStatus {
    AssistStatus {
        enabled: true,
        modes: vec![MODE_CHATGPT.into(), MODE_CLAUDE_DESKTOP.into()],
        consent: Consent { given: true, version: Some(1), at: Some(1) },
        notice_version: 1,
        ..AssistStatus::default()
    }
}

fn refusal(r: Result<(), String>) -> String {
    r.expect_err("the gate should refuse")
}

#[test]
fn the_gate_lets_claude_desktop_in_only_when_everything_allows_it() {
    let ok = allowed();
    assert_eq!(gate(Ok(()), Some(&ok), None, false), Ok(()));
    // Signed out: no session, or the server said so.
    assert!(refusal(gate(Err("sign in"), Some(&ok), None, false)).starts_with("Sign in to TuraOffice"));
    assert!(refusal(gate(Ok(()), None, Some(&AssistError::SignedOut), false)).starts_with("Sign in to TuraOffice"));
    // The server hasn't answered yet, or couldn't be reached.
    assert!(refusal(gate(Ok(()), None, None, false)).contains("checking with the TuraOffice server"));
    assert!(refusal(gate(Ok(()), None, Some(&AssistError::Offline), false)).contains("couldn't check"));
    // Turned off for the account.
    let off = AssistStatus { enabled: false, ..allowed() };
    assert!(refusal(gate(Ok(()), Some(&off), None, false)).contains("turned off"));
    // The administrator allows other modes, but not Claude Desktop.
    let no_mode = AssistStatus { modes: vec![MODE_CHATGPT.into(), turaexcel_account::assist::MODE_API_KEY.into()], ..allowed() };
    assert!(refusal(gate(Ok(()), Some(&no_mode), None, false)).contains("does not allow Claude Desktop"));
    // No consent to the current notice (an older one doesn't count).
    let old = AssistStatus { consent: Consent { given: false, version: Some(0), at: Some(1) }, ..allowed() };
    assert!(refusal(gate(Ok(()), Some(&old), None, false)).contains("Agree to the AI data notice"));
    // Stopped in the window wins over everything else.
    assert!(refusal(gate(Ok(()), Some(&ok), None, true)).contains("Allow again"));
}

fn app_with(dir: &std::path::Path) -> SheetApp {
    let mut session = turaexcel_engine::Session::new();
    session.new_workbook();
    let mut app = SheetApp::new(session, crate::Services::default());
    app.claude.config_path = Some(dir.join("Claude").join(config::CONFIG_FILE));
    app.claude.cli = Some(dir.join("turaexcel-cli"));
    app.claude.folder = Some(dir.join("files"));
    app
}

fn temp(label: &str) -> PathBuf {
    #[allow(clippy::disallowed_methods)] // native-only fixture
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("turaexcel-claude-cmd-{label}-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(dir.join("Claude")).unwrap();
    dir
}

#[test]
fn without_confirm_the_commands_only_describe_the_change() {
    let dir = temp("preview");
    let mut app = app_with(&dir);
    let config = dir.join("Claude").join(config::CONFIG_FILE);
    for id in ["ui.claudeDesktop.connect", "ui.claudeDesktop.disconnect", "ui.claudeDesktop.status"] {
        let v = app.run(id, json!({})).unwrap();
        assert!(!config.exists(), "{id} with empty params wrote the file: {v}");
    }
    let v = app.run("ui.claudeDesktop.connect", json!({})).unwrap();
    assert_eq!(v["preview"], true);
    assert_eq!(v["entry"]["args"][1], "--claude-desktop");
    assert!(!dir.join("files").exists());
    let v = app.run("ui.claudeDesktop.connect", json!({"confirm": true})).unwrap();
    assert_eq!(v["connected"], true);
    assert!(config.exists() && app.claude.connected && app.claude.restart);
    assert_eq!(app.run("ui.claudeDesktop.status", json!({})).unwrap()["state"], "connected");
    app.run("ui.claudeDesktop.disconnect", json!({"confirm": true})).unwrap();
    assert!(!app.claude.connected);
    assert_eq!(app.run("ui.claudeDesktop.status", json!({})).unwrap()["state"], "notConnected");
}

#[test]
fn nothing_is_connected_without_a_configuration_path_or_from_an_agent() {
    let mut session = turaexcel_engine::Session::new();
    session.new_workbook();
    let mut app = SheetApp::new(session, crate::Services::default());
    // A window made without `main` (tests, embedding hosts) never looks for the real file.
    assert!(app.run("ui.claudeDesktop.connect", json!({"confirm": true})).is_err());
    assert_eq!(app.run("ui.claudeDesktop.status", json!({})).unwrap()["state"], "unavailable");

    let dir = temp("agent");
    let mut app = app_with(&dir);
    let roots = turaexcel_engine::file_access::AutomationRoots::none();
    for id in ["ui.claudeDesktop.connect", "ui.claudeDesktop.disconnect", "ui.claudeDesktop.allow"] {
        let r = turaexcel_engine::file_access::confine(Some(&roots), || app.run(id, json!({"confirm": true})));
        assert!(r.is_err_and(|e| e.contains("person's choice")), "{id}");
    }
    assert!(!dir.join("Claude").join(config::CONFIG_FILE).exists());
    // Stop is always allowed, and Allow again is the person's.
    app.run("ui.claudeDesktop.stop", json!({})).unwrap();
    assert!(app.claude.stopped);
    app.run("ui.claudeDesktop.allow", json!({})).unwrap();
    assert!(!app.claude.stopped);
}

/// The server raised its notice version: consent to the earlier one no longer lets Claude Desktop
/// in, whether the server says `given: false` or (a stale answer) `given: true` for version 1.
#[test]
fn a_raised_notice_version_refuses_until_agreed_again() {
    for given in [false, true] {
        let stale = AssistStatus { notice_version: 2, consent: Consent { given, version: Some(1), at: Some(1) }, ..allowed() };
        assert!(refusal(gate(Ok(()), Some(&stale), None, false)).contains("Agree to the AI data notice"), "given: {given}");
    }
    let agreed = AssistStatus { notice_version: 2, consent: Consent { given: true, version: Some(2), at: Some(2) }, ..allowed() };
    assert_eq!(gate(Ok(()), Some(&agreed), None, false), Ok(()));
}

/// Against the in-memory server: the notice goes to version 2, the gate refuses and the pane's
/// status asks again; agreeing sends version 2 (the server's, never a fixed 1) and lets it in.
#[test]
fn a_new_notice_asks_again_and_agreeing_uses_the_servers_version() {
    use turaexcel_account::docs::Transport;
    let fake = turaexcel_account::fake_assist::FakeAssist::new();
    fake.set_modes(&[MODE_CLAUDE_DESKTOP]);
    let f = fake.clone();
    let mut app = app_with(&temp("notice"));
    app.session.assist.set_transport(Some(std::sync::Arc::new(move || std::sync::Arc::new(f.clone()) as std::sync::Arc<dyn Transport>)));
    let _ = turaexcel_engine::assist::status(&mut app.session, true);
    assert_eq!(check(&mut app), Ok(()));

    fake.set_notice_version(2);
    let v = turaexcel_engine::assist::status(&mut app.session, true);
    assert_eq!(v["consent"]["given"], false, "the pane shows the notice again: {v}");
    assert!(check(&mut app).unwrap_err().contains("Agree to the AI data notice"));

    app.run("assist.consent", json!({"accept": true})).unwrap();
    assert!(fake.consented(), "agreed to version 2");
    assert_eq!(check(&mut app), Ok(()));
}
