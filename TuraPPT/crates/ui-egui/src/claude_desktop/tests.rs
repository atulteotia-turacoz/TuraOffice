//! Use with Claude Desktop: the gate, the link following the entry, Stop, refusals of agents, and
//! the pane's section, against test copies of Claude Desktop's configuration (never the real one).

use std::path::Path;
use std::time::Duration;

use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use turappt_account::assist::{AssistError, AssistStatus, Consent, MODE_CHATGPT, MODE_CLAUDE_DESKTOP};
use turappt_account::claude_desktop::CONFIG_FILE;
use turappt_account::fake_assist::FakeAssist;

use super::*;
use crate::agents::tests::{Harness, agent_client, agent_request, claude_allowed, folders, window_with_server};

fn allowed_status() -> AssistStatus {
    AssistStatus {
        enabled: true,
        modes: vec![MODE_CHATGPT.into(), MODE_CLAUDE_DESKTOP.into()],
        consent: Consent { given: true, version: Some(1), at: Some(1) },
        notice_version: 1,
        ..AssistStatus::default()
    }
}

// Each condition refuses on its own, with words that say what to do; all of them together allow.
#[test]
fn the_gate_needs_sign_in_the_switches_the_mode_and_consent() {
    let ok = allowed_status();
    assert_eq!(gate(Some(&ok), None, false), Ok(()));
    assert_eq!(gate(Some(&ok), Some(&AssistError::SignedOut), false), Err(SIGN_IN.into()), "signed out wins over an old answer");
    assert_eq!(gate(None, Some(&AssistError::SignedOut), false), Err(SIGN_IN.into()));
    assert_eq!(gate(None, None, false), Err(CHECKING.into()));
    assert_eq!(gate(None, Some(&AssistError::Offline), false), Err(AssistError::Offline.to_string()));
    let off = AssistStatus { enabled: false, ..ok.clone() };
    assert_eq!(gate(Some(&off), None, false), Err(TURNED_OFF.into()));
    let no_mode = AssistStatus { modes: vec![MODE_CHATGPT.into()], ..ok.clone() };
    assert_eq!(gate(Some(&no_mode), None, false), Err(NOT_ALLOWED.into()));
    let no_consent = AssistStatus { consent: Consent::default(), ..ok.clone() };
    assert_eq!(gate(Some(&no_consent), None, false), Err(AGREE.into()));
    // Agreed to an older notice: the server says not given for the current one.
    let old_notice = AssistStatus { notice_version: 2, consent: Consent { given: false, version: Some(1), at: Some(1) }, ..ok.clone() };
    assert_eq!(gate(Some(&old_notice), None, false), Err(AGREE.into()));
    let stale = AssistStatus { notice_version: 2, ..ok.clone() };
    assert_eq!(gate(Some(&stale), None, false), Err(AGREE.into()), "given, but for version 1");
    assert_eq!(gate(Some(&ok), None, true), Err(STOPPED.into()));
}

/// Steps until background answers came.
fn settle(h: &mut Harness) {
    for _ in 0..40 {
        h.run_steps(1);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn refused(r: &Result<Value, String>, words: &str) -> bool {
    r.as_ref().is_err_and(|e| e.contains(words))
}

// Over the link: a server that doesn't allow the mode, or a person who hasn't agreed, refuses
// every request before it runs; agreeing in the app lets the next one through at once.
#[test]
fn link_requests_pass_the_gate_first() {
    let base = folders("claude-gate");
    let server = FakeAssist::new();
    server.set_modes(&[MODE_CHATGPT]);
    let (mut h, _) = window_with_server(&base, true, &server);
    let mut client = Some(agent_client(&base, &h));
    let r = agent_request(&mut h, &mut client, "engine.commands", json!({}));
    assert!(refused(&r, NOT_ALLOWED), "{r:?}");

    server.set_modes(&[MODE_CHATGPT, MODE_CLAUDE_DESKTOP]);
    server.set_consent(false);
    h.state_mut().run("assist.status", json!({"refresh": true})).unwrap();
    settle(&mut h);
    let slides = h.state().session.active().map(|d| d.doc.slides.len());
    let r = agent_request(&mut h, &mut client, "engine.execute", json!({"command": "slide.new", "params": {}}));
    assert!(refused(&r, AGREE), "{r:?}");
    assert_eq!(h.state().session.active().map(|d| d.doc.slides.len()), slides, "a refused request changes nothing");

    h.state_mut().run("assist.consent", json!({"accept": true})).unwrap();
    settle(&mut h);
    let r = agent_request(&mut h, &mut client, "engine.commands", json!({}));
    assert!(r.is_ok(), "consent applies at once: {r:?}");
    let _ = std::fs::remove_dir_all(&base);
}

// A new notice version (the server's 2, agreed to 1): the earlier consent no longer counts, so
// Claude Desktop is refused and the pane asks again; agreeing sends the server's version and the
// next request goes through. Nothing here assumes version 1.
#[test]
fn a_new_notice_version_asks_again_before_claude_desktop_works() {
    let base = folders("claude-notice");
    let server = claude_allowed();
    let (mut h, _) = window_with_server(&base, true, &server);
    // The pane shows beside an open presentation.
    h.state_mut().run("file.new", json!({})).unwrap();
    let mut client = Some(agent_client(&base, &h));
    assert!(agent_request(&mut h, &mut client, "engine.commands", json!({})).is_ok());

    server.set_notice_version(2);
    h.state_mut().run("assist.status", json!({"refresh": true})).unwrap();
    settle(&mut h);
    let st = h.state().session.assist.status().cloned().unwrap();
    assert_eq!((st.notice_version, st.consent.version, st.consent.given), (2, Some(1), false));
    let r = agent_request(&mut h, &mut client, "engine.commands", json!({}));
    assert!(refused(&r, AGREE), "{r:?}");
    h.state_mut().ui.pane = Some("assistant".into());
    settle(&mut h);
    assert!(h.query_by_label("Notice version 2").is_some(), "the pane shows the new notice to agree to");

    h.get_by_label("I agree").click();
    settle(&mut h);
    let consent = server.bodies_to("/v1/assist/consent");
    assert_eq!(consent.last().map(|b| b["version"].clone()), Some(json!(2)), "{consent:?}");
    assert!(agent_request(&mut h, &mut client, "engine.commands", json!({})).is_ok());
    let _ = std::fs::remove_dir_all(&base);
}

// Signed out of TuraOffice: refused with a sign-in message.
#[test]
fn signed_out_link_requests_are_refused() {
    let base = folders("claude-signed-out");
    let server = claude_allowed();
    server.fail_with(Some((401, "not_signed_in")));
    let (mut h, _) = window_with_server(&base, true, &server);
    let mut client = Some(agent_client(&base, &h));
    let r = agent_request(&mut h, &mut client, "engine.commands", json!({}));
    assert!(refused(&r, SIGN_IN), "{r:?}");
    let _ = std::fs::remove_dir_all(&base);
}

// Stop refuses Claude Desktop's requests for the session, the status bar says so, and an agent
// can neither allow itself again nor change Claude Desktop's configuration.
#[test]
fn stop_refuses_requests_and_agents_cannot_undo_it_or_connect() {
    let base = folders("claude-stop");
    let (mut h, _) = window_with_server(&base, true, &claude_allowed());
    // The status bar shows with an open presentation.
    h.state_mut().run("file.new", json!({})).unwrap();
    let mut client = Some(agent_client(&base, &h));
    assert!(agent_request(&mut h, &mut client, "engine.commands", json!({})).is_ok());
    h.run_steps(2);
    assert!(h.query_by_label("Claude Desktop is working…").is_some(), "the indicator shows the request");

    let r = agent_request(&mut h, &mut client, "engine.execute", json!({"command": "ui.claudeDesktop.connect", "params": {"confirm": true}}));
    assert!(refused(&r, "can't be connected by an agent"), "{r:?}");
    let r = agent_request(&mut h, &mut client, "engine.execute", json!({"command": "ui.claudeDesktop.disconnect", "params": {"confirm": true}}));
    assert!(refused(&r, "can't be disconnected by an agent"), "{r:?}");

    h.get_by_label("Stop").click();
    h.run_steps(2);
    assert!(h.query_by_label("Claude Desktop stopped").is_some());
    let r = agent_request(&mut h, &mut client, "engine.commands", json!({}));
    assert!(refused(&r, STOPPED), "{r:?}");
    let r = agent_request(&mut h, &mut client, "engine.execute", json!({"command": "ui.claudeDesktop.stop", "params": {"stop": false}}));
    assert!(refused(&r, STOPPED), "still stopped: {r:?}");

    h.get_by_label("Allow again").click();
    h.run_steps(2);
    assert!(agent_request(&mut h, &mut client, "engine.commands", json!({})).is_ok());
    let _ = std::fs::remove_dir_all(&base);
}

// Disconnect removes the entry and the link stops listening.
#[test]
fn disconnecting_stops_the_link() {
    let base = folders("claude-disconnect");
    let (mut h, _) = window_with_server(&base, true, &claude_allowed());
    assert!(h.state().agents.as_ref().and_then(|a| a.status().port).is_some());
    let preview = h.state_mut().run("ui.claudeDesktop.disconnect", json!({})).unwrap();
    assert_eq!(preview["confirmNeeded"], true);
    assert!(h.state().claude.connected(), "nothing changes without confirm");
    h.state_mut().run("ui.claudeDesktop.disconnect", json!({"confirm": true})).unwrap();
    h.run_steps(3);
    assert_eq!(h.state().agents.as_ref().and_then(|a| a.status().port), None);
    let text = std::fs::read_to_string(base.join("Claude").join(CONFIG_FILE)).unwrap();
    assert!(!text.contains("turappt"), "{text}");
    let status = h.state_mut().run("ui.claudeDesktop.status", json!({})).unwrap();
    assert_eq!((status["state"].as_str(), status["restartNeeded"].as_bool()), (Some("notConnected"), Some(true)));
    let _ = std::fs::remove_dir_all(&base);
}

/// A window without agents, with a test copy of Claude Desktop's folder in `base` (with another
/// server in its file), a stand-in CLI, and the assistant turned off so the pane is short.
fn pane_window(base: &Path) -> Harness {
    let claude = base.join("Claude");
    std::fs::create_dir_all(&claude).unwrap();
    std::fs::write(claude.join(CONFIG_FILE), r#"{"mcpServers": {"other": {"command": "x"}}, "keep": 1}"#).unwrap();
    let cli = base.join("turappt-cli");
    std::fs::write(&cli, b"stand-in").unwrap();
    let mut session = turappt_engine::Session::with_new();
    let server = FakeAssist::new();
    server.set_enabled(false);
    session.assist.set_transport(Some(std::sync::Arc::new(move || std::sync::Arc::new(server.clone()))));
    let mut h = crate::test_harness::harness_with(
        session,
        crate::Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 1400.0)).with_step_dt(1.0 / 60.0),
        |_| {},
    );
    h.state_mut().with_claude_desktop(Some(claude.join(CONFIG_FILE)), Some(cli), Some(base.join("Claude files")));
    h.state_mut().ui.pane = Some("assistant".into());
    settle(&mut h);
    h
}

// The pane's section: Connect asks first, showing the file and the entry; Confirm writes it and
// keeps the other server; the entry can be copied; Disconnect asks too.
#[test]
fn the_pane_connects_after_confirm_and_keeps_other_servers() {
    let base = std::env::temp_dir().join(format!("dc-ui-claude-pane-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let mut h = pane_window(&base);
    let file = base.join("Claude").join(CONFIG_FILE);
    assert!(h.query_by_label("Use with Claude Desktop").is_some());
    assert!(h.query_by_label("Not connected.").is_some());
    assert!(h.query_by_label("Copy entry").is_some(), "the entry to add by hand");
    let before = std::fs::read_to_string(&file).unwrap();

    h.get_by_label("Connect to Claude Desktop").click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("This adds TuraPPT's entry to").is_some());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before, "nothing is written before Confirm");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(h.query_by_label("Confirm").is_none());

    h.get_by_label("Connect to Claude Desktop").click();
    h.run_steps(3);
    h.get_by_label("Confirm").click();
    h.run_steps(3);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(v["mcpServers"]["other"]["command"], "x");
    assert_eq!(v["keep"], 1);
    assert_eq!(v["mcpServers"]["turappt"]["args"][1], "--claude-desktop");
    assert!(base.join("Claude files").is_dir(), "Claude's folder is made");
    assert!(h.query_by_label("Connected. Restart Claude Desktop to apply.").is_some());
    assert!(h.query_by_label("The AI assistant is turned off for your account by your administrator.").is_some(), "the gate says why it won't work");

    h.get_by_label("Disconnect").click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("This removes TuraPPT's entry from").is_some());
    h.get_by_label("Confirm").click();
    h.run_steps(3);
    assert!(!std::fs::read_to_string(&file).unwrap().contains("turappt"));
    let _ = std::fs::remove_dir_all(&base);
}

// Without a configuration path (tests, the browser, a run without settings) nothing can be
// written, even with confirm; run with empty parameters, every command only reports or asks.
#[test]
fn without_a_path_nothing_is_written_and_empty_params_only_ask() {
    let mut h = crate::test_harness::harness(turappt_engine::Session::with_new(), crate::Services::default());
    let app = h.state_mut();
    assert!(app.run("ui.claudeDesktop.connect", json!({"confirm": true})).is_err());
    assert!(app.run("ui.claudeDesktop.disconnect", json!({"confirm": true})).is_err());
    assert_eq!(app.run("ui.claudeDesktop.status", json!({})).unwrap()["state"], "unavailable");
    assert_eq!(app.run("ui.claudeDesktop.stop", json!({})).unwrap()["stopped"], true);

    let base = std::env::temp_dir().join(format!("dc-ui-claude-empty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let mut h = pane_window(&base);
    let file = base.join("Claude").join(CONFIG_FILE);
    let before = std::fs::read_to_string(&file).unwrap();
    for id in ["ui.claudeDesktop.status", "ui.claudeDesktop.connect", "ui.claudeDesktop.disconnect"] {
        let _ = h.state_mut().run(id, json!({}));
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    assert!(!base.join("Claude files").exists());
    let _ = std::fs::remove_dir_all(&base);
}
