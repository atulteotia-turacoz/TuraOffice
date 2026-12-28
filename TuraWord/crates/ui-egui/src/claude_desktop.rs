//! Use with Claude Desktop: Claude Desktop, signed in with the person's own Claude plan, works on the
//! document open in this window through `turaword-cli mcp --claude-desktop`.
//!
//! - **The entry**: Connect adds TuraWord's entry to Claude Desktop's configuration file after a
//!   confirmation that shows exactly what changes; Disconnect removes only that entry
//!   ([`turaword_account::claude_desktop`]). The window remembers the choice (`claudeDesktop` in its
//!   preferences).
//! - **The link**: while the choice is on, the window serves its control channel to agents on
//!   loopback (the framework's `AgentLink`, with its token and connection file in the settings
//!   folder), where `turaword-cli mcp --claude-desktop` finds it. No launcher or suite switch is
//!   involved: TuraOffice's own gate decides.
//! - **The gate** ([`gate`]): every request is refused unless the person is signed in to TuraOffice,
//!   the administrator lets the AI assistant and Claude Desktop (`claude_desktop`) be used, the person
//!   agreed to the current data notice, and Stop wasn't chosen in this session. The server's status is
//!   asked again at most every [`REFRESH`] while the link is on; agreeing or withdrawing updates it at
//!   once.
//! - **Confined**: Claude's requests open and save files only in the Claude folder
//!   (`Documents/TuraOffice/Claude/TuraWord`), and may use only [`METHODS`]: no synthetic input,
//!   no screenshots of the window, and not this feature's own command.
//! - **The indicator**: the status bar says "Claude Desktop connected" while the link is on, and
//!   "Claude Desktop is working…" for a few seconds after a request; its menu has Stop and Allow again.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use craft::automation::agents::{AgentLink, AgentSettings, remove_stale_connection};
use craft::automation::control::{ControlChannel, Reply};
use craft::ui::runtime::motion;
use craft::ui::runtime::windows::WindowHost;
use serde_json::{Value, json};
use turaword_account::assist::{AssistError, Status};
use turaword_account::claude_desktop::{self as config, SERVER_NAME};
use turaword_engine::file_access::{self, AutomationRoots};

use crate::WordApp;

/// How often the server's status is asked again while the link is on.
pub const REFRESH: Duration = Duration::from_secs(60);
/// How long after a request the indicator says Claude Desktop is working.
const WORKING: Duration = Duration::from_secs(5);
/// The control methods Claude's requests may use.
pub const METHODS: &[&str] = &["engine.execute", "command", "engine.commands", "document.inspect", "ui.inspect", "ui.render", "ui.parity"];
/// This feature's own command, which Claude's requests may not run.
pub const COMMAND: &str = "ui.claudeDesktop";

/// Where the real app finds Claude Desktop's file, the CLI and the Claude folder. Tests give temporary
/// paths or none; [`Setup::default`] has none, so nothing is read or written.
#[derive(Clone, Debug, Default)]
pub struct Setup {
    /// Claude Desktop's configuration file.
    pub config_path: Option<PathBuf>,
    /// The `turaword-cli` installed beside the app.
    pub cli: Option<PathBuf>,
    /// The folder Claude's requests may open and save in.
    pub folder: Option<PathBuf>,
    /// The settings folder: the link's token and connection file.
    pub settings_dir: Option<PathBuf>,
}

impl Setup {
    /// This install's paths: the real configuration file, the CLI beside the app and the Claude folder,
    /// with the app's settings folder `settings_dir`. Only the desktop app calls it.
    pub fn installed(settings_dir: Option<PathBuf>) -> Self {
        Self { config_path: config::config_path(), cli: config::installed_cli(), folder: config::folder(), settings_dir }
    }
}

/// What the pane is asking to confirm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Confirm {
    Connect,
    Disconnect,
}

/// The window's side of Use with Claude Desktop.
#[derive(Default)]
pub(crate) struct ClaudeDesktop {
    pub(crate) setup: Setup,
    link: Option<AgentLink>,
    channel: Option<ControlChannel>,
    roots: Option<Arc<AutomationRoots>>,
    /// Stop was chosen: every request is refused until Allow again.
    pub(crate) stopped: bool,
    last_call: Option<Instant>,
    last_refresh: Option<Instant>,
    /// The confirmation the pane shows.
    pub(crate) confirm: Option<Confirm>,
    /// The entry changed in this session: Claude Desktop reads it when it starts.
    pub(crate) restart: bool,
    /// A request from Claude is running now.
    agent_request: bool,
}

/// Whether Claude Desktop's request may run now: signed in, the assistant on, Claude Desktop allowed
/// by the administrator, the current notice agreed to, and not stopped. `Err` is the sentence Claude
/// shows the person.
pub fn gate(status: Option<&Result<Status, AssistError>>, stopped: bool) -> Result<(), String> {
    if stopped {
        return Err(tl!("Claude Desktop was stopped in TuraWord for this session: choose Allow again in TuraWord.").to_string());
    }
    let st = match status {
        None => return Err(tl!("TuraWord is checking with the TuraOffice server; try again in a moment.").to_string()),
        Some(Err(AssistError::NotSignedIn)) => return Err(tl!("Sign in to TuraOffice in TuraWord first.").to_string()),
        Some(Err(e)) => return Err(crate::i18n::t(&e.to_string()).to_string()),
        Some(Ok(st)) => st,
    };
    if !st.enabled {
        return Err(tl!("The AI assistant is turned off for your account by your administrator.").to_string());
    }
    if !st.claude_desktop_allowed() {
        return Err(tl!("Your administrator does not allow Claude Desktop with TuraOffice.").to_string());
    }
    if !st.consented() {
        return Err(tl!("Agree to the AI data notice in TuraWord (AI assistant pane) first.").to_string());
    }
    Ok(())
}

impl ClaudeDesktop {
    /// The entry this install writes; `None` without the CLI or the Claude folder.
    fn entry(&self) -> Option<Value> {
        Some(config::entry(self.setup.cli.as_deref()?, self.setup.folder.as_deref()?))
    }

    /// Where the entry stands in Claude Desktop's file.
    pub(crate) fn status(&self) -> config::Status {
        config::status(self.setup.config_path.as_deref(), SERVER_NAME, self.setup.cli.as_deref(), self.setup.folder.as_deref())
    }

    /// The JSON to paste by hand (with placeholders when this install has no CLI).
    pub(crate) fn snippet(&self) -> String {
        let entry = self.entry().unwrap_or_else(|| {
            config::entry(std::path::Path::new("/path/to/turaword-cli"), std::path::Path::new("/path/to/Documents/TuraOffice/Claude/TuraWord"))
        });
        config::snippet(SERVER_NAME, &entry)
    }

    /// The port the link listens on, while it does.
    pub(crate) fn port(&self) -> Option<u16> {
        self.link.as_ref().and_then(|l| l.status().port)
    }

    /// Whether Claude Desktop sent a request in the last few seconds.
    pub(crate) fn working(&self) -> bool {
        self.last_call.is_some_and(|t| motion::now().saturating_duration_since(t) < WORKING)
    }
}

/// Uses `setup` for this window; a connection file a crashed run left is removed.
pub(crate) fn install(app: &mut WordApp, setup: Setup) {
    if let Some(dir) = &setup.settings_dir {
        remove_stale_connection(dir);
    }
    app.claude.setup = setup;
}

/// Once a frame: brings the link in line with the choice, keeps the server's status fresh while it
/// is on, and answers Claude's requests through the gate.
pub(crate) fn logic(app: &mut WordApp, ctx: &egui::Context) {
    let on = app.ui.claude_desktop && app.claude.setup.folder.is_some() && app.claude.setup.settings_dir.is_some();
    if on && app.claude.link.is_none() {
        let version = format!("TuraWord {}", env!("CARGO_PKG_VERSION"));
        app.claude.link = Some(AgentLink::new(app.claude.setup.settings_dir.clone(), version));
    }
    let Some(link) = app.claude.link.as_mut() else { return };
    let want = AgentSettings::default();
    let update = link.sync(on.then_some(&want), &WindowHost::of(ctx));
    if update.stopped {
        app.claude.channel = None;
    }
    if let Some(requests) = update.requests {
        app.claude.channel = Some(ControlChannel::new(requests));
    }
    if update.changed {
        if on
            && let Some(folder) = &app.claude.setup.folder
            && let Err(e) = std::fs::create_dir_all(folder)
        {
            log::warn!("Claude Desktop: couldn't create {}: {e}", folder.display());
        }
        app.claude.roots = app.claude.setup.folder.as_deref().and_then(|f| AutomationRoots::new(Some(f), Some(f)).ok().flatten());
    }
    if !on {
        return;
    }
    let now = motion::now();
    if app.claude.last_refresh.is_none_or(|t| now.saturating_duration_since(t) >= REFRESH) {
        app.claude.last_refresh = Some(now);
        turaword_engine::assist::refresh(&mut app.session);
    }
    ctx.request_repaint_after(REFRESH);
    if app.claude.working() {
        ctx.request_repaint_after(WORKING);
    }
    drain(app, ctx);
}

/// Answers the queued requests: refused through the gate, or run confined to the Claude folder.
fn drain(app: &mut WordApp, ctx: &egui::Context) {
    let Some(mut channel) = app.claude.channel.take() else { return };
    if app.fonts_frames >= 2 {
        while let Some(req) = channel.next_request() {
            let reply = answer(app, ctx, &req);
            let document = Some(craft::automation::screenshot::DocumentId::new(app.session.document_id(), app.session.rev()));
            channel.settle(req, reply, document, 0.0);
        }
    }
    app.claude.channel = Some(channel);
}

/// One request from Claude Desktop.
fn answer(app: &mut WordApp, ctx: &egui::Context, req: &craft::automation::control::ControlRequest) -> Reply {
    if !METHODS.contains(&req.method.as_str()) {
        return Reply::from_result(Err(format!("`{}` isn't available to Claude Desktop in TuraWord", req.method)));
    }
    let command = req.params.get("command").or(req.params.get("id")).and_then(Value::as_str);
    if command == Some(COMMAND) {
        return Reply::from_result(Err(tl!("Only you can change Use with Claude Desktop, in TuraWord's AI assistant pane.").to_string()));
    }
    if let Err(e) = gate(turaword_engine::assist::status(&app.session), app.claude.stopped) {
        if turaword_engine::assist::status(&app.session).is_none() {
            turaword_engine::assist::refresh(&mut app.session);
        }
        return Reply::from_result(Err(e));
    }
    let Some(roots) = app.claude.roots.clone() else {
        return Reply::from_result(Err(tl!(
            "TuraWord can't use its Claude folder (Documents/TuraOffice/Claude/TuraWord), so it refuses Claude Desktop's requests."
        )
        .to_string()));
    };
    app.claude.last_call = Some(motion::now());
    app.claude.agent_request = true;
    let reply = file_access::confine(Some(&roots), || crate::control::handle(app, ctx, req));
    app.claude.agent_request = false;
    reply
}

/// What the person sees about the entry, for the pane and `ui.claudeDesktop`.
pub(crate) fn status_text(app: &WordApp) -> String {
    let c = &app.claude;
    if c.setup.config_path.is_none() {
        return tl!("Claude Desktop's settings can't be found on this computer.").to_string();
    }
    match c.status() {
        config::Status::NoClaude => tl!("Claude Desktop not found. Install Claude Desktop and open it once.").to_string(),
        config::Status::Unreadable(e) => crate::i18n::t(&e).to_string(),
        _ if c.restart => tl!("Restart Claude Desktop to apply the change.").to_string(),
        config::Status::NotConnected => tl!("Not connected.").to_string(),
        config::Status::Connected { current: true } if app.ui.claude_desktop => tl!("Connected.").to_string(),
        config::Status::Connected { current: true } => {
            tl!("Claude Desktop has TuraWord's entry, but Use with Claude Desktop is off in TuraWord. Connect again to turn it on.").to_string()
        }
        config::Status::Connected { current: false } => {
            tl!("Claude Desktop's entry for TuraWord points to another program or folder. Connect again to update it.").to_string()
        }
    }
}

fn state_json(app: &WordApp) -> Value {
    let c = &app.claude;
    json!({
        "status": c.status().code(),
        "message": status_text(app),
        "configPath": c.setup.config_path.as_ref().map(|p| p.display().to_string()),
        "cli": c.setup.cli.as_ref().map(|p| p.display().to_string()),
        "folder": c.setup.folder.as_ref().map(|p| p.display().to_string()),
        "on": app.ui.claude_desktop,
        "listening": c.port().is_some(),
        "stopped": c.stopped,
        "working": c.working(),
        "restart": c.restart,
        "allowed": gate(turaword_engine::assist::status(&app.session), c.stopped).err(),
        "snippet": c.snippet(),
    })
}

/// What Connect or Disconnect would change, for the confirmation.
pub(crate) fn preview(app: &WordApp, change: Confirm) -> Result<Value, String> {
    let c = &app.claude;
    let path = c.setup.config_path.as_ref().ok_or_else(|| tl!("Claude Desktop's settings can't be found on this computer.").to_string())?;
    let entry = match change {
        Confirm::Connect => Some(
            c.entry()
                .ok_or_else(|| tl!("TuraWord's command-line tool isn't installed beside the app, so Claude Desktop can't start it.").to_string())?,
        ),
        Confirm::Disconnect => None,
    };
    Ok(json!({
        "preview": true,
        "change": if change == Confirm::Connect { "connect" } else { "disconnect" },
        "configPath": path.display().to_string(),
        "server": SERVER_NAME,
        "entry": entry,
        "backup": config::backup_path(path).display().to_string(),
        "folder": c.setup.folder.as_ref().map(|p| p.display().to_string()),
        "confirm": "run again with {\"confirm\": true} to make the change",
    }))
}

/// `ui.claudeDesktop {"action": "status"|"connect"|"disconnect"|"cancel"|"stop"|"allow", "confirm"?: bool}`:
/// the entry's state; Connect and Disconnect show what would change (and open the pane's confirmation)
/// unless `confirm` is true; Stop refuses Claude's further requests in this session, Allow again lets them
/// in. Claude's own requests can't run it.
pub(crate) fn command(app: &mut WordApp, p: &Value) -> Result<Value, String> {
    if app.claude.agent_request || file_access::current().is_some() {
        return Err(tl!("Only you can change Use with Claude Desktop, in TuraWord's AI assistant pane.").to_string());
    }
    let confirmed = p.get("confirm").and_then(Value::as_bool) == Some(true);
    match p.get("action").and_then(Value::as_str).unwrap_or("status") {
        "status" => Ok(state_json(app)),
        "connect" if !confirmed => {
            let out = preview(app, Confirm::Connect)?;
            app.claude.confirm = Some(Confirm::Connect);
            Ok(out)
        }
        "disconnect" if !confirmed => {
            let out = preview(app, Confirm::Disconnect)?;
            app.claude.confirm = Some(Confirm::Disconnect);
            Ok(out)
        }
        "connect" => connect(app),
        "disconnect" => disconnect(app),
        "cancel" => {
            app.claude.confirm = None;
            Ok(state_json(app))
        }
        "stop" => {
            app.claude.stopped = true;
            say(app, tl!("Claude Desktop stopped: TuraWord refuses its requests until you allow them again.").to_string());
            Ok(state_json(app))
        }
        "allow" => {
            app.claude.stopped = false;
            say(app, tl!("Claude Desktop may work on the document again.").to_string());
            Ok(state_json(app))
        }
        other => Err(format!("unknown action `{other}` (status, connect, disconnect, cancel, stop, allow)")),
    }
}

fn connect(app: &mut WordApp) -> Result<Value, String> {
    app.claude.confirm = None;
    preview(app, Confirm::Connect)?;
    let c = &app.claude;
    let (Some(path), Some(folder), Some(entry)) = (c.setup.config_path.clone(), c.setup.folder.clone(), c.entry()) else {
        return Err(tl!("TuraWord's command-line tool isn't installed beside the app, so Claude Desktop can't start it.").to_string());
    };
    std::fs::create_dir_all(&folder).map_err(|e| format!("couldn't create {}: {e}", folder.display()))?;
    config::connect(&path, SERVER_NAME, &entry).map_err(|e| crate::i18n::t(&e.to_string()).to_string())?;
    app.ui.claude_desktop = true;
    app.claude.restart = true;
    app.claude.stopped = false;
    say(app, tl!("Connected to Claude Desktop. Restart Claude Desktop to apply the change.").to_string());
    Ok(state_json(app))
}

fn disconnect(app: &mut WordApp) -> Result<Value, String> {
    app.claude.confirm = None;
    app.ui.claude_desktop = false;
    if let Some(path) = app.claude.setup.config_path.clone()
        && config::disconnect(&path, SERVER_NAME).map_err(|e| crate::i18n::t(&e.to_string()).to_string())?
    {
        app.claude.restart = true;
    }
    say(app, tl!("Disconnected from Claude Desktop.").to_string());
    Ok(state_json(app))
}

fn say(app: &mut WordApp, text: String) {
    match app.ctx.clone() {
        Some(ctx) => crate::announce::say(app, text, &ctx),
        None => app.status(text),
    }
}

#[cfg(test)]
mod tests;
