//! "Use with Claude Desktop": the person's Claude Desktop (signed in with their own Claude plan)
//! works on the workbook open in this window through `turaexcel-cli mcp --claude-desktop`.
//!
//! - **Connecting** adds TuraExcel's entry to Claude Desktop's configuration file, after a
//!   confirmation that shows exactly what changes (`turaexcel_account::claude_desktop`).
//!   **Disconnecting** removes only that entry. While the entry is there the window serves its
//!   agent link (`crate::agents`), with file access limited to the Claude folder.
//! - **The gate** ([`gate`]): every request Claude Desktop sends is refused unless the person is
//!   signed in to TuraOffice, the server says the assistant is on for them and the administrator
//!   allows the `claude_desktop` mode, the person agreed to the current data notice, and they
//!   haven't pressed **Stop** in this session. The server's answer is asked again at most every
//!   [`REFRESH`] while Claude Desktop is connected; agreeing or withdrawing in the window changes it
//!   at once.
//! - **The indicator** on the status bar says Claude Desktop is connected, or working (a request in
//!   the last [`ACTIVE`]), with **Stop** / **Allow again**.
//!
//! Commands (UI-only): `ui.claudeDesktop.status`, `ui.claudeDesktop.connect {"confirm": true}`,
//! `ui.claudeDesktop.disconnect {"confirm": true}`, `ui.claudeDesktop.stop`,
//! `ui.claudeDesktop.allow`. Without `confirm`, connect and disconnect only describe what they
//! would change. A request from an agent can't connect, disconnect or allow.

use std::path::PathBuf;
use std::time::Duration;

use egui::{RichText, Ui};
use serde_json::{Value as Json, json};
use turaexcel_account::assist::{AssistError, AssistStatus};
use turaexcel_account::claude_desktop::{self as config, SERVER_NAME, Status};

use crate::SheetApp;
use crate::i18n::Language;

/// How often the server's answer is asked again while Claude Desktop is connected.
pub const REFRESH: Duration = Duration::from_secs(60);
/// How long after a request the indicator says Claude Desktop is working.
pub const ACTIVE: Duration = Duration::from_secs(5);
/// How long the configuration file's state is kept before it is read again for the pane.
const STATUS_TTL: Duration = Duration::from_secs(3);

/// The monotonic clock, in milliseconds.
pub(crate) fn now() -> f64 {
    crate::clock::monotonic_ms()
}

/// Whether `span` has passed since `since` ([`now`]).
fn elapsed(since: f64, span: Duration) -> bool {
    now() - since >= span.as_secs_f64() * 1000.0
}

/// What a confirmation is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Connect,
    Disconnect,
}

/// The window's Claude Desktop state. The paths are set by the desktop app's `main`; tests set
/// temporary ones, and without them nothing can be connected.
#[derive(Debug, Default)]
pub struct ClaudeDesktop {
    /// Claude Desktop's configuration file.
    pub config_path: Option<PathBuf>,
    /// The installed `turaexcel-cli`.
    pub cli: Option<PathBuf>,
    /// The folder Claude Desktop may open files from and save to.
    pub folder: Option<PathBuf>,
    /// TuraExcel's entry is in the configuration file: the agent link runs.
    pub connected: bool,
    /// Stop was pressed: requests are refused for the rest of this session.
    pub stopped: bool,
    /// When Claude Desktop's last request ran ([`crate::clock::monotonic_ms`]).
    pub last_call: Option<f64>,
    /// When the server's answer was last asked for.
    last_refresh: Option<f64>,
    /// Connected or disconnected in this session: Claude Desktop reads its file only at start.
    pub restart: bool,
    /// The pane's open confirmation.
    pub confirming: Option<Action>,
    /// The last connect or disconnect failure, for the pane.
    pub problem: Option<String>,
    /// The configuration file's state, and when it was read.
    status: Option<(f64, Status)>,
}

impl ClaudeDesktop {
    /// The entry this install writes, when the CLI and the folder are known.
    pub fn entry(&self) -> Option<Json> {
        Some(config::entry(self.cli.as_deref()?, self.folder.as_deref()?))
    }

    /// The configuration file's state (read again after [`STATUS_TTL`]); keeps
    /// [`Self::connected`] in line with it.
    pub fn status(&mut self) -> Option<Status> {
        let path = self.config_path.clone()?;
        if let Some((at, st)) = &self.status
            && !elapsed(*at, STATUS_TTL)
        {
            return Some(st.clone());
        }
        let st = config::status(&path, SERVER_NAME, self.entry().as_ref());
        self.connected = matches!(st, Status::Connected { .. });
        self.status = Some((now(), st.clone()));
        Some(st)
    }

    /// Reads the file again at the next [`Self::status`].
    fn forget_status(&mut self) {
        self.status = None;
    }

    /// Claude Desktop sent a request in the last [`ACTIVE`].
    pub fn working(&self) -> bool {
        self.last_call.is_some_and(|t| !elapsed(t, ACTIVE))
    }
}

/// Whether Claude Desktop may act on the open workbook: `reachable` is whether the window is
/// signed in to TuraOffice (`Err` says why not), `status` and `error` what `GET /v1/assist` last
/// said, `stopped` whether Stop was pressed. `Err` is the message the tool call returns.
pub fn gate(reachable: Result<(), &str>, status: Option<&AssistStatus>, error: Option<&AssistError>, stopped: bool) -> Result<(), String> {
    if stopped {
        return Err("Claude Desktop was stopped in TuraExcel for this session: choose Allow again in TuraExcel.".into());
    }
    if reachable.is_err() || matches!(error, Some(AssistError::SignedOut)) {
        return Err("Sign in to TuraOffice in TuraExcel first.".into());
    }
    if let Some(e) = error {
        return Err(format!("TuraExcel couldn't check the AI assistant with the TuraOffice server: {e}"));
    }
    let Some(st) = status else {
        return Err("TuraExcel is checking with the TuraOffice server; try again in a moment.".into());
    };
    if !st.enabled {
        return Err("The AI assistant is turned off for your account by your administrator.".into());
    }
    if !st.claude_desktop_allowed() {
        return Err("Your administrator does not allow Claude Desktop with TuraOffice.".into());
    }
    if !st.consented() {
        return Err("Agree to the AI data notice in TuraExcel (AI assistant pane) first.".into());
    }
    Ok(())
}

/// [`gate`] for the window now; asks the server when it hasn't answered yet.
pub fn check(app: &mut SheetApp) -> Result<(), String> {
    let reachable = turaexcel_engine::assist::available(&app.session);
    if reachable.is_ok() && app.session.assist.status().is_none() && app.session.assist.status_error().is_none() && !app.session.assist.status_busy()
    {
        let _ = turaexcel_engine::assist::status(&mut app.session, false);
    }
    let a = &app.session.assist;
    gate(reachable.as_ref().map(|_| ()).map_err(String::as_str), a.status(), a.status_error(), app.claude.stopped)
}

/// Once a frame before agent requests run: the link follows the connection, and the server's
/// answer is asked again every [`REFRESH`] while connected.
pub fn tick(app: &mut SheetApp, ctx: &egui::Context) {
    let connected = app.claude.connected;
    let Some(agents) = app.agents.as_mut() else { return };
    agents.set_allowed(connected);
    if !connected || agents.launched() {
        return;
    }
    if app.claude.last_refresh.is_none_or(|t| elapsed(t, REFRESH)) {
        app.claude.last_refresh = Some(now());
        if turaexcel_engine::assist::available(&app.session).is_ok() && !app.session.assist.status_busy() {
            let _ = turaexcel_engine::assist::status(&mut app.session, true);
        }
    }
    ctx.request_repaint_after(REFRESH);
    if app.claude.working() {
        ctx.request_repaint_after(ACTIVE);
    }
}

/// The command ids, for `engine.commands`: (id, label, params).
pub const COMMANDS: [(&str, &str, &str); 5] = [
    ("ui.claudeDesktop.status", "Claude Desktop Status", "{} → {state, path, entry, snippet, restart, stopped, working, gate}"),
    (
        "ui.claudeDesktop.connect",
        "Connect to Claude Desktop",
        "{confirm?: bool} → without confirm: what would change {preview: true, path, entry, backup}; with it: adds TuraExcel's entry to Claude Desktop's configuration file",
    ),
    (
        "ui.claudeDesktop.disconnect",
        "Disconnect from Claude Desktop",
        "{confirm?: bool} → without confirm: what would change; with it: removes only TuraExcel's entry",
    ),
    ("ui.claudeDesktop.stop", "Stop Claude Desktop", "{} → refuses Claude Desktop's requests for this session"),
    ("ui.claudeDesktop.allow", "Allow Claude Desktop Again", "{} → lets Claude Desktop's requests through again (the TuraOffice gate still applies)"),
];

/// Runs `id` if it is one of [`COMMANDS`].
pub fn command(app: &mut SheetApp, id: &str, p: &Json) -> Option<Result<Json, String>> {
    let confirm = p.get("confirm").and_then(Json::as_bool) == Some(true);
    let from_agent = turaexcel_engine::file_access::current().is_some();
    let refuse =
        || Err("Claude Desktop's connection is the person's choice: it can't be changed by an agent or a script confined to folders.".into());
    Some(match id {
        "ui.claudeDesktop.status" => Ok(status_json(app)),
        "ui.claudeDesktop.connect" if from_agent => refuse(),
        "ui.claudeDesktop.disconnect" if from_agent => refuse(),
        "ui.claudeDesktop.allow" if from_agent => refuse(),
        "ui.claudeDesktop.connect" => connect(app, confirm),
        "ui.claudeDesktop.disconnect" => disconnect(app, confirm),
        "ui.claudeDesktop.stop" => {
            app.claude.stopped = true;
            Ok(json!({"stopped": true}))
        }
        "ui.claudeDesktop.allow" => {
            app.claude.stopped = false;
            Ok(json!({"stopped": false}))
        }
        _ => return None,
    })
}

fn state_name(st: Option<&Status>) -> &'static str {
    match st {
        None => "unavailable",
        Some(Status::NoClaude) => "noClaude",
        Some(Status::NotConnected) => "notConnected",
        Some(Status::Connected { current: true }) => "connected",
        Some(Status::Connected { current: false }) => "outdated",
        Some(Status::Unreadable(_)) => "unreadable",
    }
}

/// `ui.claudeDesktop.status`.
pub fn status_json(app: &mut SheetApp) -> Json {
    let st = app.claude.status();
    let entry = app.claude.entry();
    let gate = if app.claude.connected { check(app).err() } else { None };
    let c = &app.claude;
    json!({
        "state": state_name(st.as_ref()),
        "problem": match &st { Some(Status::Unreadable(e)) => Some(e.clone()), _ => c.problem.clone() },
        "path": c.config_path.as_ref().map(|p| p.display().to_string()),
        "cli": c.cli.as_ref().map(|p| p.display().to_string()),
        "folder": c.folder.as_ref().map(|p| p.display().to_string()),
        "entry": entry,
        "snippet": entry.as_ref().map(|e| config::snippet(SERVER_NAME, e)),
        "connected": c.connected,
        "restart": c.restart,
        "stopped": c.stopped,
        "working": c.working(),
        "gate": gate,
    })
}

/// What connecting needs: the file, the CLI and the folder.
fn parts(app: &SheetApp) -> Result<(PathBuf, Json, PathBuf), String> {
    let c = &app.claude;
    let path = c.config_path.clone().ok_or("Claude Desktop's configuration file can't be found on this computer (no home folder is set).")?;
    let cli = c.cli.clone().ok_or("turaexcel-cli was not found beside TuraExcel, so Claude Desktop can't start it. Reinstall TuraExcel.")?;
    let folder = c.folder.clone().ok_or("TuraExcel has no folder for Claude Desktop's files (no home folder is set).")?;
    Ok((path, config::entry(&cli, &folder), folder))
}

fn connect(app: &mut SheetApp, confirm: bool) -> Result<Json, String> {
    let (path, entry, folder) = parts(app)?;
    let backup = config::backup_path(&path);
    if !confirm {
        return Ok(json!({"preview": true, "path": path.display().to_string(), "server": SERVER_NAME, "entry": entry,
            "backup": backup.display().to_string(), "folder": folder.display().to_string()}));
    }
    std::fs::create_dir_all(&folder).map_err(|e| format!("couldn't create {} ({e})", folder.display()))?;
    let done = config::connect(&path, SERVER_NAME, &entry).map_err(|e| e.to_string());
    app.claude.forget_status();
    app.claude.confirming = None;
    if let Err(e) = done {
        app.claude.problem = Some(e.clone());
        return Err(e);
    }
    app.claude.problem = None;
    app.claude.connected = true;
    app.claude.restart = true;
    app.claude.last_refresh = None;
    Ok(json!({"connected": true, "path": path.display().to_string(), "entry": entry, "restartClaudeDesktop": true}))
}

fn disconnect(app: &mut SheetApp, confirm: bool) -> Result<Json, String> {
    let path =
        app.claude.config_path.clone().ok_or("Claude Desktop's configuration file can't be found on this computer (no home folder is set).")?;
    if !confirm {
        return Ok(
            json!({"preview": true, "path": path.display().to_string(), "server": SERVER_NAME, "backup": config::backup_path(&path).display().to_string()}),
        );
    }
    let done = config::disconnect(&path, SERVER_NAME).map_err(|e| e.to_string());
    app.claude.forget_status();
    app.claude.confirming = None;
    match done {
        Err(e) => {
            app.claude.problem = Some(e.clone());
            Err(e)
        }
        Ok(removed) => {
            app.claude.problem = None;
            app.claude.connected = false;
            app.claude.restart |= removed;
            Ok(json!({"connected": false, "removed": removed, "restartClaudeDesktop": removed}))
        }
    }
}

/// The pane's "Use with Claude Desktop" section.
pub fn section(app: &mut SheetApp, ui: &mut Ui, lang: Language) {
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.separator();
    ui.label(RichText::new(lang.tr("Use with Claude Desktop")).strong());
    ui.label(
        RichText::new(lang.tr(
            "Claude Desktop, signed in with your own Claude plan, can read and change the workbook open here. It can open and save files only in its own folder.",
        ))
        .small()
        .color(t.text_dim),
    );
    let st = app.claude.status();
    let line = match &st {
        None => lang.tr("Claude Desktop can't be connected from here: no home folder is set.").to_owned(),
        Some(Status::NoClaude) => lang.tr("Claude Desktop not found. Install it and open it once, then connect.").to_owned(),
        Some(Status::NotConnected) => lang.tr("Not connected.").to_owned(),
        Some(Status::Connected { current: true }) => lang.tr("Connected.").to_owned(),
        Some(Status::Connected { current: false }) => {
            lang.tr("Connected, but the entry points to another TuraExcel. Connect again to update it.").to_owned()
        }
        Some(Status::Unreadable(e)) => lang.tr_fill("Claude Desktop's settings file can't be read: {problem}", &[("problem", e)]),
    };
    ui.label(line);
    if app.claude.restart {
        ui.label(RichText::new(lang.tr("Restart Claude Desktop to apply.")).color(t.warning_ink));
    }
    if let Some(problem) = app.claude.problem.clone() {
        ui.colored_label(t.danger, problem);
    }
    if app.claude.cli.is_none() {
        ui.label(RichText::new(lang.tr("turaexcel-cli was not found beside TuraExcel, so Claude Desktop can't be connected.")).italics());
    }
    match app.claude.confirming {
        Some(action) => confirmation(app, ui, lang, action),
        None => buttons(app, ui, lang, st.as_ref()),
    }
    manual(app, ui, lang);
    ui.label(
        RichText::new(lang.tr("Claude in the browser can't reach TuraExcel on this computer; it uses the TuraOffice connector instead."))
            .small()
            .color(t.text_dim),
    );
}

fn buttons(app: &mut SheetApp, ui: &mut Ui, lang: Language, st: Option<&Status>) {
    let connected = matches!(st, Some(Status::Connected { .. }));
    let can_connect = app.claude.cli.is_some() && app.claude.folder.is_some() && matches!(st, Some(Status::NotConnected | Status::Connected { .. }));
    ui.horizontal(|ui| {
        let label = if connected { "Connect again" } else { "Connect to Claude Desktop" };
        if ui.add_enabled(can_connect, egui::Button::new(lang.tr(label))).clicked() {
            app.claude.confirming = Some(Action::Connect);
        }
        if connected && ui.button(lang.tr("Disconnect")).clicked() {
            app.claude.confirming = Some(Action::Disconnect);
        }
    });
}

/// Exactly what Connect or Disconnect changes, with Confirm and Cancel.
fn confirmation(app: &mut SheetApp, ui: &mut Ui, lang: Language, action: Action) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let preview = match action {
        Action::Connect => connect(app, false),
        Action::Disconnect => disconnect(app, false),
    };
    let preview = match preview {
        Ok(p) => p,
        Err(e) => {
            app.claude.problem = Some(e);
            app.claude.confirming = None;
            return;
        }
    };
    let path = preview["path"].as_str().unwrap_or_default().to_string();
    let backup = preview["backup"].as_str().unwrap_or_default().to_string();
    egui::Frame::NONE.fill(t.warning_fill).inner_margin(8).corner_radius(4).show(ui, |ui| {
        let title = match action {
            Action::Connect => lang.tr("TuraExcel will change Claude Desktop's settings file:"),
            Action::Disconnect => lang.tr("TuraExcel will remove its entry from Claude Desktop's settings file:"),
        };
        ui.label(RichText::new(title).strong().color(t.warning_ink));
        ui.label(RichText::new(&path).monospace().color(t.warning_ink));
        if action == Action::Connect {
            ui.label(RichText::new(lang.tr("It adds (or replaces) this entry under \"mcpServers\":")).color(t.warning_ink));
            let entry = serde_json::to_string_pretty(&json!({SERVER_NAME: preview["entry"]})).unwrap_or_default();
            ui.label(RichText::new(entry).monospace().color(t.warning_ink));
            let folder = preview["folder"].as_str().unwrap_or_default();
            ui.label(
                RichText::new(lang.tr_fill("Claude Desktop can open and save files only in {folder}.", &[("folder", folder)])).color(t.warning_ink),
            );
        } else {
            ui.label(RichText::new(lang.tr("Only the \"turaexcel\" entry under \"mcpServers\" is removed.")).color(t.warning_ink));
        }
        ui.label(RichText::new(lang.tr("Every other server and setting in the file stays as it is.")).color(t.warning_ink));
        ui.label(RichText::new(lang.tr_fill("The current file is saved first as {backup}.", &[("backup", &backup)])).color(t.warning_ink));
        ui.label(RichText::new(lang.tr("Restart Claude Desktop afterwards to apply.")).color(t.warning_ink));
        ui.horizontal(|ui| {
            let confirm = ui.button(lang.tr(match action {
                Action::Connect => "Confirm and connect",
                Action::Disconnect => "Confirm and disconnect",
            }));
            if ui.memory(|m| m.focused().is_none()) {
                confirm.request_focus();
            }
            if confirm.clicked() {
                let id = match action {
                    Action::Connect => "ui.claudeDesktop.connect",
                    Action::Disconnect => "ui.claudeDesktop.disconnect",
                };
                if let Err(e) = app.run(id, json!({"confirm": true})) {
                    app.claude.problem = Some(e);
                }
            }
            let cancel = ui.button(lang.tr("Cancel"));
            // Another Cancel can be on screen (a request on its way): this one names what it cancels.
            let name = format!("{} {}", lang.tr("Cancel"), lang.tr("changing Claude Desktop's settings"));
            ui.ctx().accesskit_node_builder(cancel.id, |node| node.set_label(name));
            if cancel.clicked() {
                app.claude.confirming = None;
            }
        });
    });
}

/// The entry to add by hand, with Copy.
fn manual(app: &mut SheetApp, ui: &mut Ui, lang: Language) {
    let Some(entry) = app.claude.entry() else { return };
    let snippet = config::snippet(SERVER_NAME, &entry);
    egui::CollapsingHeader::new(lang.tr("Set it up by hand")).id_salt("turaexcel.claude_desktop.manual").show(ui, |ui| {
        ui.label(lang.tr("Add this to Claude Desktop's settings file (Settings › Developer › Edit Config), then restart Claude Desktop:"));
        ui.label(RichText::new(&snippet).monospace());
        if ui.button(lang.tr("Copy")).clicked() {
            ui.ctx().copy_text(snippet.clone());
            app.toast = Some((lang.tr("Copied.").to_owned(), ui.input(|i| i.time)));
        }
    });
}

/// The status bar's indicator while Claude Desktop is connected: connected, working or stopped,
/// with Stop or Allow again.
pub fn indicator(app: &mut SheetApp, ui: &mut Ui) {
    let link_on = app.agents.as_ref().is_some_and(|a| a.allowed() && a.status().port.is_some());
    if !app.claude.connected || !link_on {
        return;
    }
    let t = crate::theme::Tokens::get(ui.ctx());
    let lang = app.ui.language;
    ui.add_space(12.0);
    let (text, color) = if app.claude.stopped {
        (lang.tr("Claude Desktop stopped"), t.danger)
    } else if app.claude.working() {
        (lang.tr("Claude Desktop is working…"), t.text)
    } else {
        (lang.tr("Claude Desktop connected"), t.text_dim)
    };
    ui.add(egui::Label::new(RichText::new(text).font(crate::theme::ui_font(12.5)).color(color)).selectable(false));
    let (label, id) = if app.claude.stopped { ("Allow again", "ui.claudeDesktop.allow") } else { ("Stop", "ui.claudeDesktop.stop") };
    let b = ui.small_button(lang.tr(label));
    let name = format!("{} {}", lang.tr(label), lang.tr("Claude Desktop"));
    ui.ctx().accesskit_node_builder(b.id, |node| node.set_label(name));
    if b.clicked() {
        let _ = app.run(id, json!({}));
    }
}

#[cfg(test)]
mod tests;
