//! Use with Claude Desktop (`docs/ai-assistant.md`, "Claude Desktop"): Claude Desktop, signed in
//! with the person's own Claude plan, works on the open presentation through `turappt-cli mcp
//! --claude-desktop` and the window's agents link ([`crate::agents`]).
//!
//! - **Connect / Disconnect** (`ui.claudeDesktop.connect`, `ui.claudeDesktop.disconnect`) add or
//!   remove TuraPPT's own entry in Claude Desktop's configuration file
//!   ([`turappt_account::claude_desktop`]). Without `"confirm": true` they only show what would
//!   change (the AI assistant pane asks Confirm / Cancel), and an agent's request can never change
//!   the file. The link listens while the entry is there.
//! - **The gate** ([`gate`]): every request that comes over the link is checked before it runs:
//!   signed in to TuraOffice, the assistant on for the account, the administrator's
//!   `claude_desktop` mode, consent to the current data notice, and not stopped in this window.
//!   The server's answer is asked for again at most every [`RECHECK`] while the link is on; a
//!   change of consent in the app applies at once.
//! - **The indicator** in the status bar shows the connection, "Claude Desktop is working…" while
//!   requests come, and Stop (`ui.claudeDesktop.stop`) refuses further requests for this session.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use craft::i18n::Word;
use craft::ui::buttons::{Button, Link};
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Shade, Text};
use craft::ui::layout_components::Row;
use craft::ui::style::Variant;
use egui::Ui;
use serde_json::{Value, json};
use turappt_account::assist::{AssistError, AssistStatus};
use turappt_account::claude_desktop::{self as config, Status};

use crate::SlideApp;
use crate::agents::APP_ID;

/// How often the server is asked again whether Claude Desktop may be used, while the link is on.
pub const RECHECK: Duration = Duration::from_secs(60);
/// How long after a request the indicator says Claude Desktop is working.
pub const WORKING: Duration = Duration::from_secs(5);

/// The gate's refusals: words for Claude, and through it the person.
pub const CHECKING: &str = "TuraPPT is checking with the TuraOffice server; try again in a moment.";
pub const SIGN_IN: &str = "Sign in to TuraOffice in TuraPPT first.";
pub const TURNED_OFF: &str = "The AI assistant is turned off for your account by your administrator.";
pub const NOT_ALLOWED: &str = "Your administrator does not allow Claude Desktop with TuraOffice.";
pub const AGREE: &str = "Agree to the AI data notice in TuraPPT (AI assistant pane) first.";
pub const STOPPED: &str = "Claude Desktop was stopped in TuraPPT for this session: choose Allow again in TuraPPT.";

/// Whether a request from Claude Desktop may run, from what the TuraOffice server last said
/// (`status`, or the `error` of the last attempt to ask) and whether the person pressed Stop.
pub fn gate(status: Option<&AssistStatus>, error: Option<&AssistError>, stopped: bool) -> Result<(), String> {
    if stopped {
        return Err(STOPPED.into());
    }
    if matches!(error, Some(AssistError::SignedOut)) {
        return Err(SIGN_IN.into());
    }
    let Some(st) = status else {
        return Err(error.map_or_else(|| CHECKING.to_string(), ToString::to_string));
    };
    if !st.enabled {
        return Err(TURNED_OFF.into());
    }
    if !st.claude_desktop_allowed() {
        return Err(NOT_ALLOWED.into());
    }
    // The server judges consent against its current notice; an agreement it reports for an older
    // version doesn't count either.
    if !st.consented() || st.consent.version.is_some_and(|v| v != st.notice_version) {
        return Err(AGREE.into());
    }
    Ok(())
}

/// A change waiting for Confirm in the pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pending {
    Connect,
    Disconnect,
}

/// The window's side of Use with Claude Desktop.
#[derive(Default)]
pub struct ClaudeDesktop {
    /// Claude Desktop's configuration file; `None` (tests, the default) changes nothing.
    pub(crate) config_path: Option<PathBuf>,
    /// `turappt-cli` beside the app.
    pub(crate) cli: Option<PathBuf>,
    /// The folder Claude Desktop may open and save in.
    pub(crate) folder: Option<PathBuf>,
    /// The file's status as last read.
    pub(crate) file: Option<Status>,
    pub(crate) confirming: Option<Pending>,
    /// The file changed in this run: Claude Desktop reads it when it starts.
    pub(crate) restart: bool,
    /// The last change's failure, in English.
    pub(crate) message: Option<String>,
    /// Stop was pressed: requests are refused until Allow again.
    pub(crate) stopped: bool,
    /// When the last request was let through.
    pub(crate) last_call: Option<Instant>,
    /// When the server was last asked while the link was on.
    pub(crate) last_check: Option<Instant>,
}

impl ClaudeDesktop {
    /// The entry the app writes, when the CLI and the folder are known.
    pub(crate) fn entry(&self) -> Option<Value> {
        Some(config::entry(self.cli.as_deref()?, self.folder.as_deref()?))
    }

    /// Reads the file's status again.
    pub(crate) fn reread(&mut self) {
        self.file = match (&self.config_path, self.entry()) {
            (Some(path), Some(entry)) => Some(config::status(path, APP_ID, &entry)),
            (Some(path), None) => Some(config::status(path, APP_ID, &Value::Null)),
            (None, _) => None,
        };
    }

    /// The entry is in Claude Desktop's configuration: the link listens.
    pub(crate) fn connected(&self) -> bool {
        matches!(self.file, Some(Status::Connected { .. }))
    }

    /// The status's name for scripts and tests.
    pub(crate) fn state(&self) -> &'static str {
        match &self.file {
            None => "unavailable",
            Some(Status::NoClaude) => "noClaude",
            Some(Status::NotConnected) => "notConnected",
            Some(Status::Connected { current: true }) => "connected",
            Some(Status::Connected { current: false }) => "outdated",
            Some(Status::Unreadable(_)) => "unreadable",
        }
    }

    /// Why Connect can't be used now, in English; `None` when it can.
    fn connect_blocked(&self) -> Option<String> {
        if self.config_path.is_none() {
            return Some("This TuraPPT can't change Claude Desktop's configuration (no settings folder).".into());
        }
        let Some(cli) = &self.cli else {
            return Some("turappt-cli wasn't found beside TuraPPT: reinstall TuraPPT, or add the entry by hand.".into());
        };
        if !cli.is_file() {
            return Some(format!("turappt-cli wasn't found at {}: reinstall TuraPPT, or add the entry by hand.", cli.display()));
        }
        if self.folder.is_none() {
            return Some("There is no Documents folder for the files Claude Desktop may use.".into());
        }
        match &self.file {
            Some(Status::NoClaude) => Some("Claude Desktop not found: install it and open it once, then try again.".into()),
            Some(Status::Unreadable(e)) => Some(e.clone()),
            _ => None,
        }
    }
}

impl SlideApp {
    /// Lets the person connect Claude Desktop from this window: its configuration file
    /// `config_path`, `turappt-cli` at `cli` and `folder` for the files it may use. The desktop app
    /// gives the real ones; tests give their own.
    pub fn with_claude_desktop(&mut self, config_path: Option<PathBuf>, cli: Option<PathBuf>, folder: Option<PathBuf>) {
        self.claude = ClaudeDesktop { config_path, cli, folder, ..ClaudeDesktop::default() };
        self.claude.reread();
    }
}

/// Whether the agents link is on for Claude Desktop (connected, the launch options not in charge).
pub(crate) fn link_on(app: &SlideApp) -> bool {
    app.agents.as_ref().is_some_and(|a| a.allowed() && a.is_link())
}

/// Before each request that came over the link: the gate. Asks the server when its answer isn't
/// known yet.
pub(crate) fn check(app: &mut SlideApp) -> Result<(), String> {
    let assist = &app.session.assist;
    let verdict = gate(assist.status(), assist.status_error(), app.claude.stopped);
    if assist.status().is_none() && assist.status_error().is_none() {
        turappt_engine::assist::refresh_status(&mut app.session);
        app.claude.last_check = Some(Instant::now());
    }
    if verdict.is_ok() {
        app.claude.last_call = Some(Instant::now());
    }
    verdict
}

/// Once a frame: the link follows the entry, and while it is on the server is asked again every
/// [`RECHECK`]; the indicator's "working" ends after [`WORKING`].
pub(crate) fn tick(app: &mut SlideApp, ctx: &egui::Context) {
    let connected = app.claude.connected();
    if let Some(agents) = app.agents.as_mut() {
        agents.set_claude(connected);
    }
    if !link_on(app) {
        return;
    }
    let due = app.claude.last_check.is_none_or(|t| t.elapsed() >= RECHECK);
    if due {
        app.claude.last_check = Some(Instant::now());
        turappt_engine::assist::refresh_status(&mut app.session);
    }
    if let Some(t) = app.claude.last_call.filter(|t| t.elapsed() < WORKING) {
        ctx.request_repaint_after(WORKING.saturating_sub(t.elapsed()));
    }
    ctx.request_repaint_after(RECHECK);
}

fn is_agent_request() -> bool {
    turappt_engine::file_access::current().is_some()
}

/// `ui.claudeDesktop.status`.
pub(crate) fn status_json(app: &mut SlideApp) -> Value {
    app.claude.reread();
    let c = &app.claude;
    let entry = c.entry();
    let assist = &app.session.assist;
    let gate = gate(assist.status(), assist.status_error(), c.stopped);
    json!({
        "state": c.state(),
        "configPath": c.config_path.as_ref().map(|p| p.display().to_string()),
        "cli": c.cli.as_ref().map(|p| p.display().to_string()),
        "folder": c.folder.as_ref().map(|p| p.display().to_string()),
        "entry": entry,
        "snippet": entry.as_ref().map(|e| config::snippet(APP_ID, e)),
        "restartNeeded": c.restart,
        "linkOn": link_on(app),
        "port": app.agents.as_ref().and_then(|a| a.status().port),
        "stopped": c.stopped,
        "gate": match gate { Ok(()) => json!({"ok": true}), Err(e) => json!({"ok": false, "message": e}) },
        "confirming": c.confirming.map(|p| if p == Pending::Connect { "connect" } else { "disconnect" }),
        "error": c.message,
    })
}

fn confirmed(p: &Value) -> bool {
    p.get("confirm").and_then(Value::as_bool) == Some(true)
}

/// `ui.claudeDesktop.connect {confirm?}`: without `confirm`, what would change (and the pane asks);
/// with it, the entry is written.
pub(crate) fn connect(app: &mut SlideApp, p: &Value) -> Result<Value, String> {
    if is_agent_request() {
        return Err("Claude Desktop can't be connected by an agent: the person connects it in TuraPPT's AI assistant pane.".into());
    }
    app.claude.reread();
    if let Some(why) = app.claude.connect_blocked() {
        app.claude.message = Some(why.clone());
        return Err(why);
    }
    let (Some(path), Some(entry), Some(folder)) = (app.claude.config_path.clone(), app.claude.entry(), app.claude.folder.clone()) else {
        return Err("Claude Desktop can't be connected from here.".into());
    };
    if !confirmed(p) {
        app.claude.confirming = Some(Pending::Connect);
        app.ui.pane = Some("assistant".into());
        return Ok(json!({
            "confirmNeeded": true,
            "path": path.display().to_string(),
            "entry": entry,
            "backup": config::backup_path(&path).display().to_string(),
            "folder": folder.display().to_string(),
            "note": "Only TuraPPT's entry changes; every other server and setting in the file is kept. Run again with {\"confirm\": true}, then restart Claude Desktop.",
        }));
    }
    app.claude.confirming = None;
    let done = std::fs::create_dir_all(&folder)
        .map_err(|e| format!("Couldn't make the folder {}: {e}", folder.display()))
        .and_then(|()| config::connect(&path, APP_ID, &entry).map_err(|e| e.to_string()));
    app.claude.reread();
    match done {
        Ok(change) => {
            app.claude.message = None;
            app.claude.restart = true;
            app.claude.stopped = false;
            Ok(
                json!({"connected": true, "path": path.display().to_string(), "backup": change.backup.map(|b| b.display().to_string()), "restartNeeded": true}),
            )
        }
        Err(e) => {
            app.claude.message = Some(e.clone());
            Err(e)
        }
    }
}

/// `ui.claudeDesktop.disconnect {confirm?}`: removes only TuraPPT's entry.
pub(crate) fn disconnect(app: &mut SlideApp, p: &Value) -> Result<Value, String> {
    if is_agent_request() {
        return Err("Claude Desktop can't be disconnected by an agent: the person does it in TuraPPT's AI assistant pane.".into());
    }
    let Some(path) = app.claude.config_path.clone() else {
        return Err("This TuraPPT can't change Claude Desktop's configuration (no settings folder).".into());
    };
    if !confirmed(p) {
        app.claude.confirming = Some(Pending::Disconnect);
        app.ui.pane = Some("assistant".into());
        return Ok(json!({"confirmNeeded": true, "path": path.display().to_string(), "backup": config::backup_path(&path).display().to_string(),
            "note": "Only TuraPPT's entry is removed. Run again with {\"confirm\": true}, then restart Claude Desktop."}));
    }
    app.claude.confirming = None;
    let done = config::disconnect(&path, APP_ID);
    app.claude.reread();
    match done {
        Ok(change) => {
            app.claude.message = None;
            app.claude.restart |= change.is_some();
            Ok(json!({"disconnected": true, "changed": change.is_some(), "restartNeeded": app.claude.restart}))
        }
        Err(e) => {
            app.claude.message = Some(e.to_string());
            Err(e.to_string())
        }
    }
}

/// `ui.claudeDesktop.stop {stop?: bool}`: refuses (default) or again allows Claude Desktop's
/// requests for this session. An agent can stop itself but not allow itself again.
pub(crate) fn stop(app: &mut SlideApp, p: &Value) -> Result<Value, String> {
    let stop = p.get("stop").and_then(Value::as_bool).unwrap_or(true);
    if !stop && is_agent_request() {
        return Err("Only the person can allow Claude Desktop again, in TuraPPT.".into());
    }
    app.claude.stopped = stop;
    Ok(json!({"stopped": stop}))
}

/// The status bar's item while the link is on: connected, working or stopped, with Stop / Allow
/// again.
pub(crate) fn indicator(app: &mut SlideApp, ui: &mut Ui) {
    if !link_on(app) {
        return;
    }
    let working = app.claude.last_call.is_some_and(|t| t.elapsed() < WORKING);
    let label = if app.claude.stopped {
        tl!("Claude Desktop stopped")
    } else if working {
        tl!("Claude Desktop is working…")
    } else {
        tl!("Claude Desktop connected")
    };
    let action = if app.claude.stopped { tl!("Allow again") } else { tl!("Stop") };
    let tip = tl!("Stop refuses Claude Desktop's requests to TuraPPT until you allow them again.");
    let open = Link::new(Word::plain(label)).shade(if working { Shade::Normal } else { Shade::Muted }).show(ui).clicked();
    let toggle = Link::new(Word::plain(action)).tooltip(craft::ui::contract::TooltipSpec::new(tip)).show(ui).clicked();
    if open {
        app.ui.pane = Some("assistant".into());
    }
    if toggle {
        let stopped = !app.claude.stopped;
        let _ = app.run("ui.claudeDesktop.stop", json!({"stop": stopped}));
    }
}

/// The AI assistant pane's "Use with Claude Desktop" section.
pub(crate) fn section(app: &mut SlideApp, ui: &mut Ui) {
    if app.claude.file.is_none() && app.claude.config_path.is_none() {
        return;
    }
    let c = &app.claude;
    Text::new(Word::plain(tl!("Use with Claude Desktop"))).show(ui);
    let folder = c.folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default();
    Text::new(
        tl!(
            "Claude Desktop, signed in with your own Claude plan, can read and edit the open presentation. Files it opens or saves stay in {folder}."
        )
        .replace("{folder}", &folder),
    )
    .shade(Shade::Muted)
    .show(ui);
    let line = match (&c.file, c.restart) {
        (Some(Status::Connected { .. }), true) => tl!("Connected. Restart Claude Desktop to apply.").to_string(),
        (Some(Status::NotConnected), true) => tl!("Disconnected. Restart Claude Desktop to apply.").to_string(),
        (Some(Status::Connected { current: true }), false) => tl!("Connected to Claude Desktop.").to_string(),
        (Some(Status::Connected { current: false }), false) => {
            tl!("Connected, but the entry is from another install: connect again to update it.").to_string()
        }
        (Some(Status::NotConnected), false) => tl!("Not connected.").to_string(),
        (Some(Status::NoClaude), _) => tl!("Claude Desktop not found: install it and open it once.").to_string(),
        (Some(Status::Unreadable(e)), _) => tl!(e).to_string(),
        (None, _) => String::new(),
    };
    Text::new(line).show(ui);
    if c.connected() {
        let assist = &app.session.assist;
        if let Err(why) = gate(assist.status(), assist.status_error(), c.stopped) {
            Text::new(tl!(&why).to_string()).shade(Shade::Muted).show(ui);
        }
    }
    if let Some(e) = &c.message {
        Text::new(tl!(e).to_string()).shade(Shade::Muted).show(ui);
    }
    match app.claude.confirming {
        Some(pending) => confirmation(app, ui, pending),
        None => buttons(app, ui),
    }
    snippet(app, ui);
}

/// What Connect or Disconnect will change, with Confirm and Cancel.
fn confirmation(app: &mut SlideApp, ui: &mut Ui, pending: Pending) {
    let path = app.claude.config_path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    let backup = app.claude.config_path.as_deref().map(|p| config::backup_path(p).display().to_string()).unwrap_or_default();
    match pending {
        Pending::Connect => {
            Text::new(tl!("This adds TuraPPT's entry to {path}:").replace("{path}", &path)).show(ui);
            let entry = app.claude.entry().map(|e| serde_json::to_string_pretty(&json!({APP_ID: e})).unwrap_or_default()).unwrap_or_default();
            Text::new(entry).shade(Shade::Muted).show(ui);
        }
        Pending::Disconnect => {
            Text::new(tl!("This removes TuraPPT's entry from {path}.").replace("{path}", &path)).show(ui);
        }
    }
    Text::new(
        tl!(
            "Every other server and setting in the file is kept. A copy of the current file is saved as {backup}. Restart Claude Desktop afterwards."
        )
        .replace("{backup}", &backup),
    )
    .shade(Shade::Muted)
    .show(ui);
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let confirm = Button::new(Word::plain(tl!("Confirm"))).variant(Variant::PRIMARY).show(ui).clicked();
        let cancel = Button::new(Word::plain(tl!("Cancel"))).show(ui).clicked();
        (confirm, cancel)
    });
    let (confirm, cancel) = row.settle(|_, v| *v).unwrap_or_default();
    if confirm {
        let id = if pending == Pending::Connect { "ui.claudeDesktop.connect" } else { "ui.claudeDesktop.disconnect" };
        let _ = app.run(id, json!({"confirm": true}));
    } else if cancel {
        app.claude.confirming = None;
    }
}

/// Connect (or connect again) and Disconnect.
fn buttons(app: &mut SlideApp, ui: &mut Ui) {
    let blocked = app.claude.connect_blocked();
    let connected = app.claude.connected();
    let current = matches!(app.claude.file, Some(Status::Connected { current: true }));
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let connect = (!current).then(|| {
            Button::new(Word::plain(tl!("Connect to Claude Desktop"))).variant(Variant::PRIMARY).enabled(blocked.is_none()).show(ui).clicked()
        });
        let disconnect = connected.then(|| Button::new(Word::plain(tl!("Disconnect"))).variant(Variant::GHOST).show(ui).clicked());
        (connect.unwrap_or(false), disconnect.unwrap_or(false))
    });
    let (connect, disconnect) = row.settle(|_, v| *v).unwrap_or_default();
    if let Some(why) = blocked.filter(|_| !current) {
        Text::new(tl!(&why).to_string()).shade(Shade::Muted).show(ui);
    }
    if connect {
        let _ = app.run("ui.claudeDesktop.connect", json!({}));
    } else if disconnect {
        let _ = app.run("ui.claudeDesktop.disconnect", json!({}));
    }
}

/// The entry to add by hand, with Copy.
fn snippet(app: &mut SlideApp, ui: &mut Ui) {
    let Some(entry) = app.claude.entry() else { return };
    let text = config::snippet(APP_ID, &entry);
    Text::new(Word::plain(tl!("Or add this to Claude Desktop's configuration by hand (Settings › Developer › Edit Config):")))
        .shade(Shade::Muted)
        .show(ui);
    Text::new(text.clone()).shade(Shade::Muted).show(ui);
    if Button::new(Word::plain(tl!("Copy entry"))).variant(Variant::GHOST).show(ui).clicked() {
        ui.ctx().copy_text(text);
        app.set_status(tl!("Copied the Claude Desktop entry.").to_string());
    }
}

#[cfg(test)]
mod tests;
