//! Agents in the open window: the link listens while Use with Claude Desktop is on, agent requests
//! pass the TuraOffice gate, they and the input they queue stay inside the agent folders, and
//! agents can't change the agent settings.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use craft::automation::agents::{AgentSettings, CONNECTION_FILE, read_connection};
use craft::automation::client::ControlClient;
use craft::host::NoPickFiles;
use serde_json::{Value, json};
use turappt_account::fake_assist::FakeAssist;
use turappt_engine::file_access::{self, AutomationRoots};

use super::Agents;
use crate::SlideApp;
use crate::confined_files::ConfinedFiles;
use crate::test_harness::harness_with;

pub(crate) type Harness = egui_kittest::Harness<'static, SlideApp>;

/// A test's folder with `settings` (the app's settings folder), `in` (the read folder, with
/// `a.turappt`), `out` (the write folder) and `outside` (with `b.turappt`).
pub(crate) fn folders(tag: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("dc-ui-agents-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for d in ["settings", "in", "out", "outside"] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    let mut session = turappt_engine::Session::with_new();
    for path in [base.join("in/a.turappt"), base.join("outside/b.turappt")] {
        session.execute("file.save", &json!({"path": s(path)})).unwrap();
    }
    base
}

pub(crate) fn s(p: PathBuf) -> String {
    p.to_string_lossy().into_owned()
}

/// A TuraOffice server that lets this person use Claude Desktop: the assistant on, the
/// `claude_desktop` mode allowed and the notice agreed to.
pub(crate) fn claude_allowed() -> FakeAssist {
    let fake = FakeAssist::new();
    fake.set_modes(&["chatgpt_signin", "claude_desktop"]);
    fake
}

/// A window with the desktop's (confined) file service whose agents link listens while `claude`,
/// with `in` and `out` as the agent folders and `server` as the TuraOffice server; the settings it
/// saves land in the returned list.
fn window_with_agents(base: &Path, claude: bool) -> (Harness, Arc<Mutex<Vec<AgentSettings>>>) {
    window_with_server(base, claude, &claude_allowed())
}

pub(crate) fn window_with_server(base: &Path, claude: bool, server: &FakeAssist) -> (Harness, Arc<Mutex<Vec<AgentSettings>>>) {
    let mut session = turappt_engine::Session::new();
    let f = server.clone();
    session.assist.set_transport(Some(Arc::new(move || Arc::new(f.clone()))));
    let mut harness = harness_with(
        session,
        crate::Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0),
        |platform| platform.host = platform.host.clone().with_files(Arc::new(ConfinedFiles::new(Arc::new(NoPickFiles::default())))),
    );
    let mut settings = AgentSettings::default();
    settings.read_root = s(base.join("in"));
    settings.write_root = s(base.join("out"));
    let saved = Arc::new(Mutex::new(Vec::new()));
    let into = saved.clone();
    let save: super::SaveFn = Box::new(move |settings| {
        into.lock().unwrap().push(settings.clone());
        Ok(())
    });
    let agents = Agents::new(Some(base.join("settings")), "TuraPPT test".into(), claude, settings, save).with_default_folder(None);
    harness.state_mut().with_agents(agents);
    if claude {
        // Use with Claude Desktop is on: the app's entry is in (a test copy of) Claude Desktop's file.
        connect_claude(&mut harness, base);
    }
    // The server's answer comes from its thread.
    for _ in 0..40 {
        harness.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    (harness, saved)
}

/// Writes the app's entry into `base/Claude/claude_desktop_config.json` through the window, as
/// Connect and Confirm do, with a stand-in `turappt-cli` and `out` as Claude's folder.
pub(crate) fn connect_claude(harness: &mut Harness, base: &Path) {
    std::fs::create_dir_all(base.join("Claude")).unwrap();
    let cli = base.join("bin").join("turappt-cli");
    std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
    std::fs::write(&cli, b"stand-in").unwrap();
    let app = harness.state_mut();
    app.with_claude_desktop(Some(base.join("Claude").join(turappt_account::claude_desktop::CONFIG_FILE)), Some(cli), Some(base.join("out")));
    app.run("ui.claudeDesktop.connect", json!({"confirm": true})).unwrap();
}

/// An agent's client of the window's link, authenticated with the token the connection file names.
pub(crate) fn agent_client(base: &Path, harness: &Harness) -> ControlClient {
    let port = harness.state().agents.as_ref().and_then(|a| a.status().port).expect("the link listens while Use with Claude Desktop is on");
    let connection = read_connection(&base.join("settings")).unwrap().expect("the connection file is published");
    assert_eq!(connection.port, port);
    let token = std::fs::read_to_string(&connection.token_file).unwrap();
    ControlClient::connect(([127, 0, 0, 1], port).into(), token.trim()).unwrap()
}

/// One request from an agent's client through the link's server, answered by the window's frames.
pub(crate) fn agent_request(harness: &mut Harness, client: &mut Option<ControlClient>, method: &str, params: Value) -> Result<Value, String> {
    let mut c = client.take().expect("a connected client");
    let method = method.to_owned();
    let call = std::thread::spawn(move || {
        let r = c.call(&method, params);
        (c, r)
    });
    for _ in 0..2000 {
        if call.is_finished() {
            break;
        }
        harness.step();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let (c, r) = call.join().unwrap();
    *client = Some(c);
    r
}

// With Use with Claude Desktop on, the window serves agents on loopback and publishes where; their requests open and save only inside the agent folders, the window's own file
// service included, while the person is not confined.
#[test]
fn agents_reach_the_window_only_inside_the_agent_folders() {
    let base = folders("on");
    let (mut harness, _) = window_with_agents(&base, true);
    let mut client = Some(agent_client(&base, &harness));

    let inside = agent_request(&mut harness, &mut client, "app.open", json!({"path": s(base.join("in/a.turappt"))}));
    assert!(inside.is_ok(), "{inside:?}");
    let outside = agent_request(&mut harness, &mut client, "app.open", json!({"path": s(base.join("outside/b.turappt"))}));
    assert!(outside.as_ref().is_err_and(|e| e.contains("outside the read roots")), "{outside:?}");
    let exported = agent_request(&mut harness, &mut client, "app.export", json!({"path": s(base.join("outside/a.pdf"))}));
    assert!(exported.as_ref().is_err_and(|e| e.contains("outside the write roots")), "{exported:?}");
    // `ui.render` writes through the window's file service, not an engine command.
    let rendered = agent_request(&mut harness, &mut client, "ui.render", json!({"path": s(base.join("outside/a.png"))}));
    assert!(rendered.is_err(), "{rendered:?}");
    let rendered = agent_request(&mut harness, &mut client, "ui.render", json!({"path": s(base.join("out/a.png"))}));
    assert!(rendered.is_ok(), "{rendered:?}");
    assert!(!base.join("outside/a.pdf").exists() && !base.join("outside/a.png").exists());
    // The person at the keyboard opens what they like.
    assert!(harness.state_mut().run("file.open", json!({"path": s(base.join("outside/b.turappt"))})).is_ok());
    let _ = std::fs::remove_dir_all(&base);
}

// A shortcut an agent presses fires its command in a later pass, still held to the agent folders:
// Save on a presentation the person opened from elsewhere is refused and leaves its file alone.
#[test]
fn input_an_agent_queues_stays_inside_the_agent_folders() {
    let base = folders("input");
    let (mut harness, _) = window_with_agents(&base, true);
    let theirs = base.join("outside/b.turappt");
    let before = std::fs::read(&theirs).unwrap();
    harness.state_mut().run("file.open", json!({"path": s(theirs.clone())})).unwrap();
    harness.state_mut().run("slide.new", json!({})).unwrap();
    harness.run_steps(2);
    let mut client = Some(agent_client(&base, &harness));
    let pressed = agent_request(&mut harness, &mut client, "ui.key", json!({"key": "S", "command": true}));
    assert!(pressed.is_ok(), "{pressed:?}");
    harness.run_steps(4);
    assert_eq!(std::fs::read(&theirs).unwrap(), before, "the agent's Save must not write outside the agent folders");
    assert!(harness.state().agent_scope().is_none(), "once the input is handled, the person's own input is not confined");
    let _ = std::fs::remove_dir_all(&base);
}

// With Use with Claude Desktop off, nothing listens and no connection file is published.
#[test]
fn without_claude_desktop_nothing_listens() {
    let base = folders("off");
    let (harness, _) = window_with_agents(&base, false);
    assert!(harness.state().control.is_none());
    assert_eq!(harness.state().agents.as_ref().and_then(|a| a.status().port), None);
    assert!(!base.join("settings").join(CONNECTION_FILE).exists());
    let _ = std::fs::remove_dir_all(&base);
}

// `app.agents` saves the person's settings, refuses unknown keys, and refuses every change from a
// confined request: agents can't widen their own folders.
#[test]
fn app_agents_saves_and_agents_cannot_change_it() {
    let base = folders("prefs");
    let (mut harness, saved) = window_with_agents(&base, false);
    let app = harness.state_mut();
    let r = super::command(app, &json!({"whenAppClosed": "headless"})).unwrap();
    assert_eq!(r["settings"]["whenAppClosed"], "headless");
    assert_eq!(saved.lock().unwrap().len(), 1);
    assert!(super::command(app, &json!({"port": 7})).is_err());
    assert!(super::command(app, &json!({"controlPort": 70000})).is_err());
    let roots = AutomationRoots::new(&[base.join("in")], &[base.join("out")]).unwrap().unwrap();
    let widened = file_access::confine(Some(&roots), || super::command(app, &json!({"readRoot": s(base.clone())})));
    assert!(widened.is_err_and(|e| e.contains("can't change the agent settings")));
    assert_eq!(saved.lock().unwrap().len(), 1, "nothing more was saved");
    // Reading them is fine.
    assert!(file_access::confine(Some(&roots), || super::command(app, &json!({}))).is_ok());
    let _ = std::fs::remove_dir_all(&base);
}
