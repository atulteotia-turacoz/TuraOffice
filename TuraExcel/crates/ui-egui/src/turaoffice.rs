//! TuraExcel in TuraOffice: the window's side of the account (`turaexcel_engine::account`) and of
//! workbooks kept on the TuraOffice server (`turaexcel_engine::cloud`).
//!
//! - **Sign-in gate** (desktop, [`SheetApp::require_sign_in`]): until the account server says the
//!   signed-in account may use TuraExcel (or, offline, for seven days after it last said so), the
//!   window shows a sign-in page instead of the workbook; files given at launch or dropped wait,
//!   and the engine refuses every command but `account.*`. While the app is in use the server is
//!   asked again every six hours; a definite no keeps the workbooks open behind a page that offers
//!   Save all and quit and allows no editing.
//! - **Account**: requests run on a thread that repaints the window, the saved sign-in is tried
//!   once, and new comments and notes are signed with the signed-in account's name
//!   (`account.author`). In the browser version the account is the website's (its `tura-user-*`
//!   metas), with the website's Sign out.
//! - **Shared workbooks**: `share.tick` runs whenever a request finished or a lock renewal is due;
//!   the bar under the ribbon says when a server workbook is read-only or its last Save didn't
//!   happen, with the ways out (Open again, Save a copy on the server, Save to this computer).
//!   File › Share, File › Open › TuraOffice and File › Info › Version history draw from here.
//!
//! - **AI assistant**: `assist.tick` applies answers that arrived off the UI thread.
//!
//! Every change runs a command through [`SheetApp::run`], so the CLI and MCP can do the same.

use std::sync::Arc;

use egui::{Color32, RichText, Ui, vec2};
use serde_json::{Value, json};
use turaexcel_account::Access;
use turaexcel_account::docs::{DocRole, Document, LinkScope};
use turaexcel_engine::account;
use turaexcel_engine::cloud::{Problem, ReadOnly};
use zeroize::Zeroizing;

use crate::SheetApp;
use crate::theme::{self, Tokens};

/// How often the server is asked again while TuraExcel is in use: every six hours.
pub(crate) const RECHECK_MS: f64 = 6.0 * 60.0 * 60.0 * 1000.0;

/// What runs once access is granted.
type Launch = Box<dyn FnOnce(&mut SheetApp)>;

/// Who signed in on the TuraOffice website that served the browser version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserAccount {
    pub name: String,
    pub email: String,
}

impl BrowserAccount {
    /// The name, or the email when the website gave no name.
    pub fn shown(&self) -> &str {
        if self.name.trim().is_empty() { self.email.trim() } else { self.name.trim() }
    }
}

/// The sign-in form. The password is wiped from memory when dropped.
#[derive(Default)]
pub(crate) struct SignInForm {
    pub(crate) email: String,
    pub(crate) password: Zeroizing<String>,
    /// A request the form started is running.
    pub(crate) waiting: bool,
    pub(crate) error: Option<String>,
}

/// What the window keeps of TuraOffice between frames.
#[derive(Default)]
pub struct TuraOffice {
    /// The desktop app requires a sign-in ([`SheetApp::require_sign_in`]).
    pub(crate) required: bool,
    /// Account and document requests run off the UI thread from now on.
    background: bool,
    /// The account change last seen ([`account::generation`]).
    generation: u64,
    /// Who was signed in then.
    signed_in: Option<String>,
    pub(crate) form: SignInForm,
    /// Waiting for access: what the launch asked for (files given at start or dropped).
    held: Vec<Launch>,
    /// When the server was last asked (monotonic milliseconds).
    last_check: Option<f64>,
    /// The access last seen, to tell a change.
    seen: Option<Access>,
    /// The offline notice as last posted.
    pub(crate) offline_notice: Option<String>,
    /// Sign out waits for the workbooks to be saved or closed.
    sign_out_pending: bool,
    /// The comment author last set, so it is set once per account.
    author_sent: Option<String>,
    /// The browser version: who signed in on the website.
    pub browser_account: Option<BrowserAccount>,
    /// The browser version: leaves the website's session (its Sign out).
    pub website_sign_out: Option<Box<dyn Fn()>>,
    /// The organization's name when its policy fixes the account server.
    pub(crate) server_owner: Option<String>,
    /// File › Account: the account server being typed (`None`: not edited yet).
    server_draft: Option<String>,
    /// File › Share: the name to upload under, the email to add and whether as an editor.
    pub(crate) share_name: String,
    pub(crate) share_email: String,
    pub(crate) as_editor: bool,
    /// The server id whose people were asked for, so they are asked once per visit.
    asked_people: Option<String>,
    /// The server id and version whose versions were asked for.
    asked_versions: Option<(String, i64)>,
    /// File › Open › TuraOffice asked for the list.
    asked_list: bool,
    /// A Save to the server is on its way for this workbook, and then it closes (and, `true`,
    /// quitting goes on).
    pub(crate) close_after_save: Option<(u64, bool)>,
    /// The browser version's blank workbook while `?doc=` downloads.
    start_doc: Option<u64>,
    /// File › Share's link settings being changed (`None`: as on the server).
    pub(crate) link_scope: Option<LinkScope>,
    pub(crate) link_editor: Option<bool>,
    /// Days the link works (0: no end).
    pub(crate) link_days: u16,
    /// When Copy link was last pressed (egui time), for "Link copied".
    copied_at: Option<f64>,
    /// File › Open › TuraOffice's "Open a link" field.
    pub(crate) paste_link: String,
}

impl SheetApp {
    /// Requires a signed-in account before TuraExcel can be used: the desktop app calls this once
    /// in `main`, and nothing (no setting, variable or flag) turns it off again there. Tests and
    /// other embedders leave it off.
    pub fn require_sign_in(&mut self) {
        self.turaoffice.required = true;
        account::require_sign_in(true);
    }

    /// Fixes the account server to the organization's (`accountServer` of the policy file), naming
    /// the organization beside it.
    pub fn lock_account_server(&mut self, server: Option<String>, owner: Option<String>) {
        self.turaoffice.server_owner = server.as_ref().and(owner);
        account::lock_server(server);
    }

    /// Runs `launch` once TuraExcel may be used: now, or after the sign-in when one is required
    /// and not yet granted.
    pub fn after_access(&mut self, launch: impl FnOnce(&mut SheetApp) + 'static) {
        if self.gate_closed() {
            self.turaoffice.held.push(Box::new(launch));
        } else {
            launch(self);
        }
    }

    /// Whether the gate is shut: a sign-in is required and access is neither granted nor within
    /// the offline days.
    pub fn gate_closed(&self) -> bool {
        self.turaoffice.required && !account::gate_open()
    }

    /// The browser version: who signed in on the website.
    pub fn with_browser_account(mut self, account: Option<BrowserAccount>) -> SheetApp {
        self.turaoffice.browser_account = account;
        self
    }

    /// The browser version opened with `?doc=<id>` (the link people send): a blank workbook while
    /// the server's downloads, which then takes its place.
    pub fn open_server_document_on_start(&mut self, id: &str) -> Result<(), String> {
        if self.session.active().is_none() {
            self.session.new_workbook();
        }
        self.turaoffice.start_doc = self.session.active().map(|d| d.uid);
        self.run("share.open", json!({"id": id})).map(|_| ())
    }

    /// Whether workbook `uid` is kept on the TuraOffice server.
    pub fn on_server(&self, uid: u64) -> bool {
        self.session.cloud.doc(uid).is_some()
    }

    /// Quitting: gives back every edit lock this window holds, waiting for the server on the
    /// desktop (each request gives up after its timeout).
    pub fn release_edit_locks(&mut self) {
        if let Err(e) = self.session.run("share.release", json!({"wait": true})) {
            log::warn!("edit locks: {e}");
        }
    }

    fn status_toast(&mut self, text: &str) {
        let text = self.ui.language.tr(text).to_string();
        self.toast = Some((text, crate::now_ms()));
    }
}

/// The offline notice for `email` with `days` left.
fn offline_text(app: &SheetApp, email: &str, days: u32) -> String {
    let template = if days == 1 {
        "Offline — signed in as {email}. Connect within {n} day to keep using TuraExcel."
    } else {
        "Offline — signed in as {email}. Connect within {n} days to keep using TuraExcel."
    };
    app.ui.language.tr_fill(template, &[("email", email), ("n", &days.to_string())])
}

/// Once per frame, before drawing: requests run off the UI thread, the saved sign-in is tried
/// once, a change of account is announced, the comment author follows the account, the gate
/// runs what waited and asks again every six hours, and finished document requests are applied.
pub fn tick(app: &mut SheetApp, ctx: &egui::Context) {
    if !app.turaoffice.background {
        app.turaoffice.background = true;
        let repaint = ctx.clone();
        account::set_background(Some(Arc::new(move || repaint.request_repaint())));
        let wake = ctx.clone();
        app.session.cloud.set_background(Some(Arc::new(move || wake.request_repaint())));
        let wake = ctx.clone();
        app.session.assist.set_background(Some(Arc::new(move || wake.request_repaint())));
    }
    account_tick(app);
    sync_author(app);
    gate_tick(app);
    cloud_tick(app, ctx);
    assist_tick(app, ctx);
    if account::busy() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
}

fn account_tick(app: &mut SheetApp) {
    if !account::available() {
        return;
    }
    let Ok(server) = account::server(&app.session) else { return };
    account::restore_once(&server);
    let generation = account::generation();
    if generation == app.turaoffice.generation {
        return;
    }
    app.turaoffice.generation = generation;
    let now = account::user(&server).map(|u| u.display_name);
    let message = match (&app.turaoffice.signed_in, &now) {
        (Some(_), None) => Some(app.ui.language.tr("Signed out").to_string()),
        (None, Some(name)) => Some(app.ui.language.tr_fill("Signed in as {name}", &[("name", name)])),
        _ => None,
    };
    if now.is_none() {
        app.turaoffice.author_sent = None;
    }
    app.turaoffice.signed_in = now;
    if let Some(m) = message {
        app.toast = Some((m, crate::now_ms()));
    }
}

/// The name of who is signed in: the website's account in the browser version, else the desktop
/// sign-in.
fn signed_in_name(app: &SheetApp) -> Option<String> {
    let name = match &app.turaoffice.browser_account {
        Some(u) => u.shown().to_string(),
        None => {
            let server = account::server(&app.session).ok()?;
            account::user(&server)?.display_name.trim().to_string()
        }
    };
    let name: String = name.chars().filter(|c| !c.is_control()).take(100).collect();
    (!name.trim().is_empty()).then(|| name.trim().to_string())
}

/// New comments, notes and replies are signed with the signed-in account's name, so each person
/// commenting on a workbook shows under their own name.
pub(crate) fn sync_author(app: &mut SheetApp) {
    if app.gate_closed() {
        return;
    }
    let Some(name) = signed_in_name(app) else { return };
    if app.turaoffice.author_sent.as_deref() == Some(name.as_str()) {
        return;
    }
    app.turaoffice.author_sent = Some(name.clone());
    if app.session.prefs.user_name != name
        && let Err(e) = app.run("account.author", json!({"name": name}))
    {
        log::warn!("comment author: {e}");
    }
}

fn gate_tick(app: &mut SheetApp) {
    if !app.turaoffice.required {
        return;
    }
    let Ok(server) = account::server(&app.session) else { return };
    let access = account::access();
    if access != app.turaoffice.seen {
        app.turaoffice.seen = access.clone();
        match &access {
            Some(Access::OfflineGrace { days_left }) => {
                let email = account::user(&server).map(|u| u.email).unwrap_or_default();
                let text = offline_text(app, &email, *days_left);
                app.notice = Some(crate::Notice { text: text.clone(), kind: crate::NoticeKind::Warning, action: None });
                app.turaoffice.offline_notice = Some(text);
            }
            _ => {
                if let Some(old) = app.turaoffice.offline_notice.take()
                    && app.notice.as_ref().is_some_and(|n| n.text == old)
                {
                    app.notice = None;
                }
            }
        }
        if access.as_ref().is_some_and(Access::is_open) {
            app.turaoffice.last_check = Some(crate::monotonic_ms());
        }
    }
    if !app.gate_closed() {
        for launch in std::mem::take(&mut app.turaoffice.held) {
            launch(app);
        }
        let now = crate::monotonic_ms();
        let due = app.turaoffice.last_check.is_none_or(|at| now - at >= RECHECK_MS);
        if due && !account::busy() {
            app.turaoffice.last_check = Some(now);
            let _ = app.run("account.check", json!({}));
        }
    }
    finish_sign_out(app);
}

/// Signs out after the usual Save / Don't Save / Cancel for each changed workbook; with a
/// sign-in required the gate follows. Cancel keeps the sign-in.
pub(crate) fn sign_out(app: &mut SheetApp) {
    if !app.turaoffice.required {
        let _ = app.run("account.signOut", json!({}));
        return;
    }
    app.turaoffice.sign_out_pending = true;
    if let Some(d) = app.session.documents().iter().find(|d| d.is_dirty()) {
        let (uid, title) = (d.uid, d.display_title());
        if let Some(window) = app.session.doc_window(uid) {
            app.enter_window(window);
        }
        app.open_dialog("saveChanges", json!({"title": title}));
        return;
    }
    finish_sign_out(app);
}

fn finish_sign_out(app: &mut SheetApp) {
    if !app.turaoffice.sign_out_pending || app.dialog.is_some() {
        return;
    }
    app.turaoffice.sign_out_pending = false;
    if app.session.documents().iter().any(|d| d.is_dirty()) {
        // Cancelled, or a save failed: still signed in.
        return;
    }
    let uids: Vec<u64> = app.session.documents().iter().map(|d| d.uid).collect();
    for uid in uids {
        if let Some(i) = app.session.documents().iter().position(|d| d.uid == uid) {
            app.session.close_document(i);
        }
    }
    app.session.new_workbook();
    app.backstage = None;
    let _ = app.run("account.signOut", json!({}));
}

fn cloud_tick(app: &mut SheetApp, ctx: &egui::Context) {
    if app.session.cloud.wants_tick()
        && let Ok(v) = app.session.run("share.tick", json!({}))
    {
        for e in v["events"].as_array().cloned().unwrap_or_default() {
            event(app, ctx, &e);
        }
    }
    if let Some(secs) = app.session.cloud.next_watch_in() {
        ctx.request_repaint_after(std::time::Duration::from_secs(u64::try_from(secs).unwrap_or(0).max(1)));
    }
    if let Some(secs) = app.session.cloud.next_renewal_in() {
        ctx.request_repaint_after(std::time::Duration::from_secs(u64::try_from(secs).unwrap_or(0).max(1)));
    }
    if app.session.cloud.busy(None) {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// Applies AI assistant answers that arrived off the UI thread (the AI Assistant pane shows them
/// from `assist.status`).
fn assist_tick(app: &mut SheetApp, ctx: &egui::Context) {
    if app.session.assist.wants_tick() {
        let _ = app.session.run("assist.tick", json!({}));
    }
    if app.session.assist.busy() {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// What a finished request means for the window.
fn event(app: &mut SheetApp, ctx: &egui::Context, e: &Value) {
    let uid = e["document"].as_u64();
    let message = e["message"].as_str().unwrap_or_default().to_string();
    match e["kind"].as_str().unwrap_or_default() {
        "saved" => {
            app.status_toast("Saved to TuraOffice");
            if let Some((waiting, quit)) = app.turaoffice.close_after_save
                && Some(waiting) == uid
            {
                app.turaoffice.close_after_save = None;
                if let Some(i) = app.session.documents().iter().position(|d| d.uid == waiting && !d.is_dirty()) {
                    app.session.set_active(i);
                    app.close_answered(quit);
                    if quit {
                        app.continue_quit(ctx);
                    }
                }
            }
        }
        "saveFailed" => {
            if app.turaoffice.close_after_save.is_some_and(|(w, _)| Some(w) == uid) {
                // The workbook stays open with its changes; quitting stops so they can be kept.
                app.turaoffice.close_after_save = None;
            }
            let text = app.ui.language.tr(&message).to_string();
            app.message = Some(("TuraExcel".into(), text));
        }
        "opened" => {
            replace_start_document(app);
            app.backstage = None;
            app.after_engine();
        }
        "uploaded" => app.status_toast("The workbook is on TuraOffice. Save keeps it there."),
        "restored" => app.status_toast("The version is restored as the newest one."),
        "shared" if e["op"] == "link" => app.status_toast("The link settings are saved."),
        "shared" if e["op"] == "stop" => app.status_toast("The workbook is no longer shared."),
        "newer" => app.status_toast("A newer version of the workbook was saved. Open again to see it."),
        "failed" => {
            let text = app.ui.language.tr(&message).to_string();
            app.toast = Some((text, crate::now_ms()));
        }
        _ => {}
    }
}

/// The blank workbook the browser started with gives way to the one just opened, if it is still
/// untitled and unchanged.
fn replace_start_document(app: &mut SheetApp) {
    let Some(blank) = app.turaoffice.start_doc.take() else { return };
    let opened = app.session.active().map(|d| d.uid);
    if opened == Some(blank) {
        return;
    }
    if let Some(i) = app.session.documents().iter().position(|d| d.uid == blank && d.path.is_none() && !d.is_dirty()) {
        app.session.close_document(i);
        if let Some(i) = app.session.documents().iter().position(|d| Some(d.uid) == opened) {
            app.session.set_active(i);
        }
    }
}

// ---------------------------------------------------------------- the gate

fn error_line(ui: &mut Ui, t: &Tokens, text: &str) {
    // Words, not only colour, say what is wrong.
    ui.label(RichText::new(text).color(t.danger));
}

fn primary_button(ui: &mut Ui, t: &Tokens, label: &str, enabled: bool) -> egui::Response {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(t.accent).min_size(vec2(120.0, 28.0)))
}

/// The sign-in page in place of the workbook, with the reason access ended above it when
/// workbooks are open.
pub fn gate_page(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    let server = account::server(&app.session);
    let address = server.clone().unwrap_or_default();
    let st = account::status(&address);
    let busy = !st["busy"].is_null();
    if busy {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    let revoked = account::revoked().filter(|_| app.session.documents().iter().any(|d| d.is_dirty() || d.path.is_some()));
    let (mut submit, mut save_and_quit, mut quit, mut create) = (false, false, false, false);
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.ribbon)).show(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.set_max_width(420.0);
            ui.add_space(60.0);
            ui.label(RichText::new("TuraExcel").font(theme::ui_bold(30.0)).color(t.text));
            ui.add_space(14.0);
            if let Some(reason) = &revoked {
                ui.label(RichText::new(lang.tr("TuraExcel can't be used with this account any more.")).font(theme::ui_bold(16.0)).color(t.text));
                error_line(ui, &t, lang.tr(reason));
                ui.label(lang.tr("Your workbooks are still open. Save them before TuraExcel closes; editing is turned off."));
                save_and_quit = primary_button(ui, &t, lang.tr("Save all and quit"), true).clicked();
                ui.label(RichText::new(lang.tr("Or sign in with an account that may use TuraExcel.")).color(t.text_dim));
            } else if st["access"]["state"] == "checking" {
                ui.label(lang.tr("Checking your sign-in…"));
            } else {
                ui.label(RichText::new(lang.tr("Sign in to use TuraExcel.")).font(theme::ui_bold(16.0)).color(t.text));
            }
            ui.add_space(10.0);
            let f = &mut app.turaoffice.form;
            // A request the gate started has ended: its failure shows under the form.
            if f.waiting && !busy {
                f.waiting = false;
                f.error = st["error"].as_str().map(|e| lang.tr(e).to_string());
                if f.error.is_none() {
                    *f = SignInForm::default();
                }
            }
            egui::Grid::new("gate_form").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                let label = ui.label(lang.tr("Email"));
                let email = ui.add(egui::TextEdit::singleline(&mut f.email).hint_text("name@example.com").desired_width(260.0)).labelled_by(label.id);
                submit |= email.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.end_row();
                let label = ui.label(lang.tr("Password"));
                let password = ui.add(egui::TextEdit::singleline(&mut *f.password).password(true).desired_width(260.0)).labelled_by(label.id);
                submit |= password.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.end_row();
            });
            ui.add_space(8.0);
            let label = if busy { lang.tr("Signing in…") } else { lang.tr("Sign in") };
            submit |= primary_button(ui, &t, label, !busy).clicked();
            if let Some(e) = &app.turaoffice.form.error {
                error_line(ui, &t, e);
            } else if !app.turaoffice.form.waiting
                && revoked.is_none()
                && let Some(e) = st["error"].as_str()
            {
                // Why the saved sign-in didn't open TuraExcel (offline too long, refused…).
                error_line(ui, &t, lang.tr(e));
            }
            ui.add_space(10.0);
            match &server {
                Ok(s) => ui.label(RichText::new(lang.tr_fill("Account server: {server}", &[("server", s)])).color(t.text_dim)),
                Err(e) => ui.label(RichText::new(lang.tr(e)).color(t.danger)),
            };
            if let Some(owner) = &app.turaoffice.server_owner {
                ui.label(RichText::new(lang.tr_fill("Set by {owner}", &[("owner", owner)])).color(t.text_dim));
            }
            ui.horizontal(|ui| {
                create = ui.add_enabled(server.is_ok(), egui::Button::new(lang.tr("Create an account"))).clicked();
                quit = ui.button(lang.tr("Quit")).clicked();
            });
        });
    });
    if submit && !busy {
        let f = &mut app.turaoffice.form;
        f.error = turaexcel_account::check_email(&f.email).err().map(|e| lang.tr(&e.to_string()).to_string());
        if f.error.is_none() && f.password.is_empty() {
            f.error = Some(lang.tr("Enter your password.").to_string());
        }
        if f.error.is_none() {
            let params = json!({"email": f.email.trim(), "password": f.password.as_str()});
            f.waiting = true;
            if let Err(e) = app.run("account.signIn", params) {
                let f = &mut app.turaoffice.form;
                f.waiting = false;
                f.error = Some(lang.tr(&crate::clean_error(&e)).to_string());
            }
        }
    }
    if create
        && let Ok(s) = &server
        && let Some(open) = &app.services.open_url
    {
        open(&format!("{s}/signup"));
    }
    if save_and_quit {
        save_all(app);
        quit = true;
    }
    if quit {
        app.allow_close = !app.session.documents().iter().any(|d| d.is_dirty());
        ui.ctx().send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
    }
}

/// Save all: every changed workbook with a file (or on the server) is saved; the rest are asked
/// about by the usual quit questions.
fn save_all(app: &mut SheetApp) {
    let uids: Vec<u64> = app.session.documents().iter().filter(|d| d.is_dirty()).map(|d| d.uid).collect();
    for uid in uids {
        let has_target = app.session.documents().iter().any(|d| d.uid == uid && d.path.is_some()) || app.on_server(uid);
        if !has_target {
            continue;
        }
        if let Some(i) = app.session.documents().iter().position(|d| d.uid == uid) {
            app.session.set_active(i);
            if let Err(e) = app.session.run("file.save", json!({})) {
                log::warn!("save all: {e}");
            }
        }
    }
}

// ---------------------------------------------------------------- File › Account

/// File › Account's account section: who is signed in, with Sign out; signed out (without the
/// gate), the sign-in form.
pub fn account_section(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    if let Some(u) = app.turaoffice.browser_account.clone() {
        ui.label(RichText::new(u.shown()).font(theme::ui_bold(16.0)).color(t.text));
        ui.label(RichText::new(&u.email).color(t.text_dim));
        ui.label(RichText::new(lang.tr("Signed in on the TuraOffice website.")).color(t.text_dim));
        ui.add_space(6.0);
        if ui.button(lang.tr("Sign out")).clicked()
            && let Some(out) = &app.turaoffice.website_sign_out
        {
            out();
        }
        return;
    }
    if !account::available() {
        ui.label(RichText::new(lang.tr("Accounts aren't available here.")).color(t.text_dim));
        return;
    }
    let server = account::server(&app.session);
    let address = server.clone().unwrap_or_default();
    match account::user(&address) {
        Some(u) => {
            ui.label(RichText::new(&u.display_name).font(theme::ui_bold(16.0)).color(t.text));
            ui.label(RichText::new(&u.email).color(t.text_dim));
            let role = match u.role {
                turaexcel_account::Role::User => "User",
                turaexcel_account::Role::Admin => "Administrator",
                turaexcel_account::Role::Superadmin => "Superadmin",
            };
            ui.label(RichText::new(lang.tr(role)).color(t.text_dim));
            if let Some(text) = &app.turaoffice.offline_notice {
                ui.label(RichText::new(text).color(t.warning_ink));
            }
            ui.label(RichText::new(lang.tr_fill("Account server: {server}", &[("server", &address)])).color(t.text_dim));
            ui.add_space(6.0);
            if ui.add_enabled(!account::busy(), egui::Button::new(lang.tr("Sign out"))).clicked() {
                sign_out(app);
            }
        }
        None => {
            ui.label(lang.tr("You are not signed in."));
            let busy = account::busy();
            let f = &mut app.turaoffice.form;
            let mut submit = false;
            egui::Grid::new("account_form").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                let label = ui.label(lang.tr("Email"));
                ui.add(egui::TextEdit::singleline(&mut f.email).desired_width(260.0)).labelled_by(label.id);
                ui.end_row();
                let label = ui.label(lang.tr("Password"));
                let pw = ui.add(egui::TextEdit::singleline(&mut *f.password).password(true).desired_width(260.0)).labelled_by(label.id);
                submit |= pw.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.end_row();
            });
            submit |= ui.add_enabled(!busy, egui::Button::new(lang.tr("Sign in"))).clicked();
            if let Some(e) = &f.error {
                error_line(ui, &t, e);
            }
            if submit && !busy {
                let params = json!({"email": f.email.trim(), "password": f.password.as_str()});
                f.password = Zeroizing::default();
                if let Err(e) = app.run("account.signIn", params) {
                    app.turaoffice.form.error = Some(lang.tr(&crate::clean_error(&e)).to_string());
                }
            }
            if let Err(e) = &server {
                error_line(ui, &t, lang.tr(e));
            }
            server_setting(app, ui);
        }
    }
}

/// File › Account › Account server: this person's setting (`account.server`), unless the
/// organization's policy fixes it, which is then named instead.
fn server_setting(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    ui.add_space(10.0);
    let current = account::server(&app.session).unwrap_or_default();
    if let Some(owner) = app.turaoffice.server_owner.clone() {
        ui.label(RichText::new(lang.tr_fill("Account server: {server}", &[("server", &current)])).color(t.text_dim));
        ui.label(RichText::new(lang.tr_fill("Set by {owner}", &[("owner", &owner)])).color(t.text_dim));
        return;
    }
    let mut apply = false;
    let draft = app.turaoffice.server_draft.get_or_insert_with(|| app.session.prefs.account_server.clone());
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(lang.tr("Account server"));
        let r = ui.add(egui::TextEdit::singleline(draft).hint_text(turaexcel_account::DEFAULT_SERVER).desired_width(300.0)).labelled_by(label.id);
        apply |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        apply |= ui.button(lang.tr("Apply")).clicked();
    });
    ui.label(RichText::new(lang.tr("Leave it empty for the TuraOffice server.")).color(t.text_dim));
    if apply {
        let url = draft.trim().to_string();
        match app.run("account.server", json!({"url": url})) {
            Ok(_) => app.status_toast("Account server saved"),
            Err(e) => app.message = Some(("TuraExcel".into(), crate::clean_error(&e))),
        }
    }
}

// ---------------------------------------------------------------- shared workbooks

/// `1800000000` → `2027-01-15 08:00 UTC`.
pub(crate) fn when(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", rest / 3600, rest % 3600 / 60)
}

fn role_label(role: &str) -> &'static str {
    match role {
        "owner" => "Owner",
        "editor" => "Can edit",
        _ => "Can view",
    }
}

/// `share.status` of the active workbook.
fn share_status(app: &mut SheetApp) -> Value {
    app.session.run("share.status", json!({})).unwrap_or_default()
}

/// The last failure of request `ops`, if that was the last one to fail.
fn error_of(st: &Value, ops: &[&str]) -> Option<String> {
    let op = st["errorOp"].as_str()?;
    ops.contains(&op).then(|| st["error"].as_str().map(str::to_string)).flatten()
}

fn waiting(app: &SheetApp, ui: &mut Ui, st: &Value) {
    // The quiet look for a newer version isn't something to wait for.
    if st["busy"].as_array().is_some_and(|b| b.iter().any(|x| x != "watch")) {
        ui.label(app.ui.language.tr("Waiting for the TuraOffice server…"));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
}

fn heading(app: &SheetApp, ui: &mut Ui, text: &str) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(10.0);
    ui.label(RichText::new(app.ui.language.tr(text)).font(theme::ui_bold(14.0)).color(t.text));
}

fn muted(ui: &mut Ui, text: &str) {
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(text).color(t.text_dim));
}

/// File › Share.
pub fn share_page(app: &mut SheetApp, ui: &mut Ui) {
    let st = share_status(app);
    let lang = app.ui.language;
    if st["available"] != true {
        muted(ui, lang.tr("Sign in to TuraOffice in File › Account to share workbooks with other TuraOffice accounts."));
        return;
    }
    if app.session.active().is_none() {
        muted(ui, lang.tr("No workbook is open."));
        return;
    }
    waiting(app, ui, &st);
    if st["server"].is_null() {
        upload_form(app, ui, &st);
    } else {
        people_panel(app, ui, &st);
    }
}

/// Not on the server yet: its name there, and Upload and share.
fn upload_form(app: &mut SheetApp, ui: &mut Ui, st: &Value) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    heading(app, ui, "Share with people");
    muted(
        ui,
        lang.tr("The workbook is uploaded to TuraOffice as an .xlsx file. From then on Save keeps it there, and the people you add can open it."),
    );
    let title = app.session.active().map(|d| d.display_title()).unwrap_or_default();
    if app.turaoffice.share_name.is_empty() {
        app.turaoffice.share_name = turaexcel_engine::cloud::default_name(&title);
    }
    let mut submitted = false;
    ui.horizontal(|ui| {
        let label = ui.label(lang.tr("Name on TuraOffice"));
        let r = ui.add(egui::TextEdit::singleline(&mut app.turaoffice.share_name).desired_width(320.0)).labelled_by(label.id);
        submitted |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    });
    let busy = st["busy"].as_array().is_some_and(|b| b.iter().any(|x| x == "upload"));
    let label = if busy { lang.tr("Uploading…") } else { lang.tr("Upload and share") };
    submitted |= primary_button(ui, &t, label, !busy).clicked();
    if let Some(e) = error_of(st, &["upload"]) {
        error_line(ui, &t, lang.tr(&e));
    }
    if submitted && !busy {
        let name = app.turaoffice.share_name.trim().to_string();
        match turaexcel_engine::cloud::check_name(&name) {
            Ok(name) => match app.run("share.upload", json!({"name": name})) {
                Ok(_) => app.turaoffice.share_name.clear(),
                Err(e) => app.message = Some(("TuraExcel".into(), crate::clean_error(&e))),
            },
            Err(e) => app.message = Some(("TuraExcel".into(), lang.tr(&e.to_string()).to_string())),
        }
    }
}

/// On the server: the link, the people and, for the owner, adding and removing them.
fn people_panel(app: &mut SheetApp, ui: &mut Ui, st: &Value) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    let server = &st["server"];
    let id = server["id"].as_str().unwrap_or_default().to_string();
    let owner = server["role"] == "owner";
    let link = server["link"].as_str().unwrap_or_default().to_string();
    heading(app, ui, "Link");
    ui.horizontal_wrapped(|ui| {
        ui.label(&link);
        if ui.add_enabled(!link.is_empty(), egui::Button::new(lang.tr("Copy link"))).clicked() {
            ui.ctx().copy_text(link.clone());
            app.turaoffice.copied_at = Some(ui.input(|i| i.time));
            app.status_toast("Copied the link");
        }
    });
    copied_note(app, ui);
    muted(ui, &link_words(app, &server["sharing"]));
    if owner {
        link_settings(app, ui, st);
    }
    if app.turaoffice.asked_people.as_deref() != Some(id.as_str()) {
        app.turaoffice.asked_people = Some(id.clone());
        if st["people"].is_null() {
            let _ = app.run("share.people", json!({}));
        }
    }
    heading(app, ui, "People");
    let people = st["people"].as_array().cloned().unwrap_or_default();
    let mut remove = None;
    for p in &people {
        let name = p["name"].as_str().filter(|n| !n.is_empty()).or(p["email"].as_str()).unwrap_or_default();
        let email = p["email"].as_str().unwrap_or_default();
        let role = p["role"].as_str().unwrap_or("viewer");
        let via_link = p["via_link"] == true;
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{name} ({email})"));
            let shown = if via_link {
                lang.tr_fill("{role} (opened the link)", &[("role", lang.tr(role_label(role)))])
            } else {
                lang.tr(role_label(role)).to_string()
            };
            ui.label(RichText::new(shown).color(t.text_dim));
            if owner
                && !via_link
                && role != "owner"
                && ui.button(lang.tr("Remove")).on_hover_text(lang.tr_fill("Stop sharing with {name}", &[("name", name)])).clicked()
            {
                remove = p["user_id"].as_i64();
            }
        });
    }
    if people.is_empty() && st["busy"].as_array().is_none_or(|b| b.is_empty()) {
        muted(ui, lang.tr("Only you have this workbook."));
    }
    if let Some(user) = remove {
        let _ = app.run("share.remove", json!({"userId": user}));
    }
    if owner {
        add_person(app, ui, st);
        let shared = people.len() > 1 || server["sharing"]["scope"] != "people";
        let busy = st["busy"].as_array().is_some_and(|b| b.iter().any(|x| x == "stop"));
        if ui
            .add_enabled(shared && !busy, egui::Button::new(lang.tr("Stop sharing")))
            .on_hover_text(lang.tr("Only you keep the workbook: everyone else loses it and the link opens it for nobody."))
            .clicked()
        {
            let _ = app.run("share.stop", json!({}));
        }
    } else {
        muted(ui, lang.tr("Only the owner can add or remove people."));
    }
    if let Some(e) = error_of(st, &["people", "add", "remove", "link", "stop"]) {
        error_line(ui, &t, lang.tr(&e));
    }
}

/// How long "Link copied" shows after Copy link, in seconds.
const COPIED_SECS: f64 = 6.0;

/// For a few seconds after Copy link, a line saying so (a toast is easy to miss).
fn copied_note(app: &mut SheetApp, ui: &mut Ui) {
    let Some(at) = app.turaoffice.copied_at else { return };
    let now = ui.input(|i| i.time);
    if now - at < COPIED_SECS {
        let t = Tokens::get(ui.ctx());
        ui.label(RichText::new(app.ui.language.tr("Link copied. Paste it in an email or a chat message.")).color(t.accent_dark));
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(COPIED_SECS - (now - at)));
    } else {
        app.turaoffice.copied_at = None;
    }
}

/// What the link gives, in words.
fn link_words(app: &SheetApp, sharing: &Value) -> String {
    let lang = app.ui.language;
    let editor = sharing["role"] == "editor";
    let who = match (sharing["scope"].as_str().unwrap_or("people"), editor) {
        ("org", true) => "Everyone in your organisation with the link can edit.",
        ("org", false) => "Everyone in your organisation with the link can view.",
        ("anyone", true) => "Anyone with the link can view; people in your organisation can edit.",
        ("anyone", false) => "Anyone with the link can view.",
        _ => return lang.tr("Only the people listed below can open this workbook. The link works for them alone.").to_string(),
    };
    match sharing["expiresAt"].as_i64() {
        Some(at) => lang.tr_fill("{who} The link works until {time}.", &[("who", lang.tr(who)), ("time", &when(at))]),
        None => lang.tr(who).to_string(),
    }
}

/// The owner's link settings: who the link works for, View or Edit, how long; Apply.
fn link_settings(app: &mut SheetApp, ui: &mut Ui, st: &Value) {
    let lang = app.ui.language;
    let sharing = &st["server"]["sharing"];
    let current_scope = sharing["scope"].as_str().and_then(LinkScope::parse).unwrap_or_default();
    let current_editor = sharing["role"] == "editor";
    let mut scope = app.turaoffice.link_scope.unwrap_or(current_scope);
    let mut editor = app.turaoffice.link_editor.unwrap_or(current_editor);
    let anyone = st["anyoneLinks"] == true || current_scope == LinkScope::Anyone;
    ui.label(lang.tr("Who the link works for"));
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut scope, LinkScope::People, lang.tr("Only people I choose"));
        ui.radio_value(&mut scope, LinkScope::Org, lang.tr("Everyone in my organisation with the link"));
        if anyone {
            ui.radio_value(&mut scope, LinkScope::Anyone, lang.tr("Anyone with the link (no sign-in; view and download only)"));
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut editor, true, lang.tr("Can edit"));
        ui.radio_value(&mut editor, false, lang.tr("Can view"));
        ui.separator();
        ui.radio_value(&mut app.turaoffice.link_days, 0, lang.tr("With no end"));
        ui.radio_value(&mut app.turaoffice.link_days, 7, lang.tr("For 7 days"));
        ui.radio_value(&mut app.turaoffice.link_days, 30, lang.tr("For 30 days"));
    });
    if scope != current_scope {
        app.turaoffice.link_scope = Some(scope);
    }
    if editor != current_editor {
        app.turaoffice.link_editor = Some(editor);
    }
    let changed = scope != current_scope || editor != current_editor || app.turaoffice.link_days != 0;
    let busy = st["busy"].as_array().is_some_and(|b| b.iter().any(|x| x == "link"));
    if ui.add_enabled(changed && !busy, egui::Button::new(lang.tr("Apply link settings"))).clicked() {
        let mut params = json!({"scope": scope.name(), "role": if editor { "editor" } else { "viewer" }});
        if app.turaoffice.link_days > 0 {
            params["expiresInDays"] = json!(app.turaoffice.link_days);
        }
        if app.run("share.link", params).is_ok() {
            app.turaoffice.link_scope = None;
            app.turaoffice.link_editor = None;
            app.turaoffice.link_days = 0;
        }
    }
}

fn add_person(app: &mut SheetApp, ui: &mut Ui, st: &Value) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    heading(app, ui, "Add people");
    let mut submitted = false;
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(lang.tr("Email"));
        let r = ui
            .add(egui::TextEdit::singleline(&mut app.turaoffice.share_email).hint_text("name@example.com").desired_width(260.0))
            .labelled_by(label.id);
        submitted |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.radio_value(&mut app.turaoffice.as_editor, false, lang.tr("Can view"));
        ui.radio_value(&mut app.turaoffice.as_editor, true, lang.tr("Can edit"));
    });
    let busy = st["busy"].as_array().is_some_and(|b| b.iter().any(|x| x == "add"));
    submitted |= primary_button(ui, &t, lang.tr("Add"), !busy).clicked();
    if submitted && !busy {
        let email = app.turaoffice.share_email.trim().to_string();
        if let Err(e) = turaexcel_account::check_email(&email) {
            app.message = Some(("TuraExcel".into(), lang.tr(&e.to_string()).to_string()));
            return;
        }
        let role = if app.turaoffice.as_editor { DocRole::Editor } else { DocRole::Viewer };
        if app.run("share.add", json!({"email": email, "role": role.name()})).is_ok() {
            app.turaoffice.share_email.clear();
        }
    }
}

/// File › Open › TuraOffice: My documents and Shared with me.
pub fn open_list(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    let st = share_status(app);
    if st["available"] != true {
        muted(ui, lang.tr("Sign in to TuraOffice in File › Account to open workbooks kept there."));
        return;
    }
    if !app.turaoffice.asked_list {
        app.turaoffice.asked_list = true;
        let _ = app.run("share.list", json!({}));
    }
    let st = share_status(app);
    if ui.button(lang.tr("Refresh")).clicked() {
        let _ = app.run("share.list", json!({}));
    }
    open_link(app, ui, &st);
    waiting(app, ui, &st);
    if let Some(e) = error_of(&st, &["list", "open"]) {
        error_line(ui, &t, lang.tr(&e));
    }
    let Some(list) = app.session.cloud.list().cloned() else { return };
    let mut open = None;
    for (title, docs, empty) in [
        ("My documents", &list.owned, "You have no workbooks on TuraOffice yet. Use File › Share to put one there."),
        ("Shared with me", &list.shared, "Nobody has shared a workbook with you yet."),
    ] {
        heading(app, ui, title);
        if docs.is_empty() {
            muted(ui, lang.tr(empty));
        }
        for d in docs {
            if document_row(app, ui, d) {
                open = Some(d.id.clone());
            }
        }
    }
    if let Some(id) = open
        && let Err(e) = app.run("share.open", json!({"id": id}))
    {
        app.message = Some(("TuraExcel".into(), crate::clean_error(&e)));
    }
}

/// Open a link someone sent: paste it, Open link.
fn open_link(app: &mut SheetApp, ui: &mut Ui, st: &Value) {
    let lang = app.ui.language;
    let mut submitted = false;
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(lang.tr("Open a link someone sent you"));
        let r =
            ui.add(egui::TextEdit::singleline(&mut app.turaoffice.paste_link).hint_text("https://…/d/…").desired_width(360.0)).labelled_by(label.id);
        submitted |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let busy = st["busy"].as_array().is_some_and(|b| b.iter().any(|x| x == "open"));
        let ready = !app.turaoffice.paste_link.trim().is_empty() && !busy;
        submitted |= ui.add_enabled(ready, egui::Button::new(lang.tr("Open link"))).clicked();
        submitted &= ready;
    });
    if submitted {
        let link = app.turaoffice.paste_link.trim().to_string();
        match app.run("share.openLink", json!({"link": link})) {
            Ok(_) => app.turaoffice.paste_link.clear(),
            Err(e) => app.message = Some(("TuraExcel".into(), crate::clean_error(&e))),
        }
    }
}

/// One document of the list; whether Open was pressed.
fn document_row(app: &SheetApp, ui: &mut Ui, d: &Document) -> bool {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    ui.horizontal_wrapped(|ui| {
        let open = ui.button(lang.tr("Open")).on_hover_text(lang.tr_fill("Open {name}", &[("name", &d.name)])).clicked();
        ui.vertical(|ui| {
            ui.label(&d.name);
            let by = d.updated_by.as_ref().map_or_else(|| d.owner.shown().to_string(), |p| p.shown().to_string());
            let mut detail =
                lang.tr_fill("Owner: {owner} · Changed {when} by {who}", &[("owner", d.owner.shown()), ("when", &when(d.updated_at)), ("who", &by)]);
            if let Some(l) = d.held_by_other() {
                detail.push_str(" · ");
                detail.push_str(&lang.tr_fill("{name} is editing now", &[("name", l.person().shown())]));
            }
            ui.label(RichText::new(detail).color(t.text_dim));
        });
        open
    })
    .inner
}

/// File › Info › Version history, for a workbook on the server.
pub fn version_history(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    let st = share_status(app);
    if st["server"].is_null() {
        return;
    }
    let server = st["server"].clone();
    let id = server["id"].as_str().unwrap_or_default().to_string();
    let editor = server["role"] != "viewer" && server["readOnly"]["kind"].as_str().is_none_or(|k| k == "lockLost");
    heading(app, ui, "Version history");
    muted(
        ui,
        &lang.tr_fill(
            "On TuraOffice as {name}, version {version}.",
            &[("name", server["name"].as_str().unwrap_or_default()), ("version", &server["base"].to_string())],
        ),
    );
    // Asked once per version of the workbook: a Save makes a new one.
    let asked = (id, server["base"].as_i64().unwrap_or(0));
    if app.turaoffice.asked_versions.as_ref() != Some(&asked) {
        app.turaoffice.asked_versions = Some(asked);
        let _ = app.run("share.versions", json!({}));
    }
    let st = share_status(app);
    if ui.button(lang.tr("Refresh")).clicked() {
        let _ = app.run("share.versions", json!({}));
    }
    waiting(app, ui, &st);
    if let Some(e) = error_of(&st, &["versions", "restore"]) {
        error_line(ui, &t, lang.tr(&e));
    }
    let versions = st["versions"].as_array().cloned().unwrap_or_default();
    let current = server["version"].as_i64();
    let dirty = app.session.active().is_some_and(|d| d.is_dirty());
    let mut action = None;
    for v in &versions {
        let n = v["version"].as_i64().unwrap_or(0);
        let author = v["author"]["name"].as_str().filter(|s| !s.is_empty()).or(v["author"]["email"].as_str()).unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            let label = lang.tr_fill(
                "Version {n} · {who} · {when}",
                &[("n", &n.to_string()), ("who", author), ("when", &when(v["created_at"].as_i64().unwrap_or(0)))],
            );
            ui.label(label);
            if Some(n) == current {
                ui.label(RichText::new(lang.tr("(current)")).color(t.text_dim));
            }
            if ui.button(lang.tr("Open")).on_hover_text(lang.tr_fill("Open version {n} to view", &[("n", &n.to_string())])).clicked() {
                action = Some(("share.versions.open", n));
            }
            if editor
                && Some(n) != current
                && ui.button(lang.tr("Restore")).on_hover_text(lang.tr_fill("Restore version {n}", &[("n", &n.to_string())])).clicked()
            {
                action = Some(("share.restore", n));
            }
        });
    }
    if dirty && editor && versions.len() > 1 {
        muted(ui, lang.tr("Save your changes first to restore a version: restoring would replace them."));
    }
    if let Some((command, n)) = action
        && let Err(e) = app.run(command, json!({"version": n}))
    {
        app.message = Some(("TuraExcel".into(), crate::clean_error(&e)));
    }
}

/// Whether the active workbook needs the bar: read-only, or its last Save to the server failed.
pub fn bar_shown(app: &SheetApp) -> bool {
    app.session.active().and_then(|d| app.session.cloud.doc(d.uid)).is_some_and(|sd| sd.read_only.is_some() || sd.problem.is_some())
}

/// The bar under the ribbon: why the workbook can't be changed or wasn't saved, and Open again,
/// Save a copy on the server and Save to this computer where they help.
pub fn bar(app: &mut SheetApp, ui: &mut Ui) {
    let Some(uid) = app.session.active().map(|d| d.uid) else { return };
    let Some(sd) = app.session.cloud.doc(uid) else { return };
    if sd.read_only.is_none() && sd.problem.is_none() {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    let read_only = sd.read_only.clone();
    let problem = sd.problem.clone();
    let dirty = app.session.active().is_some_and(|d| d.is_dirty());
    let busy = app.session.cloud.busy(None);
    let mut lines: Vec<(String, Color32)> = Vec::new();
    if let Some(r) = &read_only {
        let text = match r {
            ReadOnly::EditedBy(p) => lang.tr_fill(r.message(), &[("name", p.shown())]),
            ReadOnly::OldVersion(n) => lang.tr_fill(r.message(), &[("version", &n.to_string())]),
            _ => lang.tr(r.message()).to_string(),
        };
        lines.push((text, t.warning_ink));
    }
    if let Some((version, by)) = &sd.newer {
        let who = by.as_ref().map_or_else(|| lang.tr("Someone").to_string(), |p| p.shown().to_string());
        lines.push((
            lang.tr_fill(
                "{name} saved a newer version (version {version}). Open again to see it.",
                &[("name", &who), ("version", &version.to_string())],
            ),
            t.text,
        ));
    }
    if let Some(p) = &problem
        && !(read_only.is_some() && *p == Problem::LockLost)
    {
        lines.push((lang.tr(&p.text()).to_string(), t.danger));
    }
    let old_version = matches!(read_only, Some(ReadOnly::OldVersion(_)));
    let offer_copy = problem.as_ref().is_some_and(Problem::needs_copy) || (read_only.is_some() && dirty);
    let offer_reopen = read_only.is_some() && !old_version;
    let mut clicked = None;
    egui::Panel::top("turaoffice_bar").frame(egui::Frame::NONE.fill(t.notice_warn_bg).inner_margin(egui::Margin::symmetric(12, 4))).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (text, color) in &lines {
                ui.label(RichText::new(text).font(theme::ui_font(12.5)).color(*color));
            }
            if offer_reopen && ui.add_enabled(!busy, egui::Button::new(lang.tr("Open again"))).clicked() {
                clicked = Some("reopen");
            }
            if offer_copy {
                if ui.add_enabled(!busy, egui::Button::new(lang.tr("Save a copy on the server"))).clicked() {
                    clicked = Some("copy");
                }
                if ui.button(lang.tr("Save to this computer")).clicked() {
                    clicked = Some("local");
                }
            }
        });
    });
    match clicked {
        Some("reopen") => {
            // Unsaved changes are kept unless the person saves a copy first.
            if dirty {
                app.status_toast("Save a copy first: Open again would replace your unsaved changes.");
            } else if let Err(e) = app.run("share.reopen", json!({})) {
                app.message = Some(("TuraExcel".into(), crate::clean_error(&e)));
            }
        }
        Some("copy") => {
            if let Err(e) = app.run("share.saveCopy", json!({})) {
                app.message = Some(("TuraExcel".into(), crate::clean_error(&e)));
            }
        }
        Some("local") => app.open_dialog("saveAs", json!({"saveAs": true})),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use turaexcel_account::MemoryVault;
    use turaexcel_account::fake::FakeApi;

    /// A window on this thread's own account, whose server is a fake.
    fn app_with_fake() -> (SheetApp, FakeApi) {
        account::isolate_this_thread();
        let api = FakeApi::new();
        let a = api.clone();
        account::set_api(Some(Arc::new(move |_: &str| Box::new(a.clone()) as Box<dyn turaexcel_account::Api>)));
        account::set_vault(Arc::new(MemoryVault::new()));
        account::set_background(None);
        account::reset();
        let mut session = turaexcel_engine::Session::new();
        session.prefs.account_server = "http://127.0.0.1:8787".into();
        session.new_workbook();
        (SheetApp::new(session, crate::Services::default()), api)
    }

    #[test]
    fn the_gate_holds_a_launch_file_until_the_sign_in() {
        let (mut app, api) = app_with_fake();
        api.add_user("ada@example.com", "a long password", "Ada Example", false);
        app.require_sign_in();
        assert!(app.gate_closed());
        // Edits are refused behind the gate.
        assert!(app.run("cell.set", json!({"cell": "A1", "input": "1"})).is_err());
        app.open_path("/nonexistent/folder/Budget.xlsx");
        assert_eq!(app.turaoffice.held.len(), 1, "the file waits for the sign-in");
        assert!(app.message.is_none());
        app.run("account.signIn", json!({"email": "ada@example.com", "password": "a long password"})).unwrap();
        assert!(!app.gate_closed());
        gate_tick(&mut app);
        assert!(app.turaoffice.held.is_empty(), "what waited runs once access is granted");
        assert!(app.message.is_some(), "the held open ran (and reported the missing file)");
        assert!(app.run("cell.set", json!({"cell": "A1", "input": "1"})).is_ok());
    }

    #[test]
    fn new_comments_are_signed_with_the_signed_in_account() {
        let (mut app, api) = app_with_fake();
        api.add_user("ada@example.com", "a long password", "Ada Example", false);
        assert_ne!(app.session.prefs.user_name, "Ada Example");
        app.run("account.signIn", json!({"email": "ada@example.com", "password": "a long password"})).unwrap();
        sync_author(&mut app);
        assert_eq!(app.session.prefs.user_name, "Ada Example");
    }

    #[test]
    fn the_browser_version_signs_comments_with_the_website_account() {
        let (app, _api) = app_with_fake();
        let mut app = app.with_browser_account(Some(BrowserAccount { name: String::new(), email: "bo@example.com".into() }));
        sync_author(&mut app);
        assert_eq!(app.session.prefs.user_name, "bo@example.com");
    }

    #[test]
    fn a_workbook_on_this_computer_shows_no_server_bar() {
        let (app, _api) = app_with_fake();
        assert!(!bar_shown(&app));
        assert!(!app.on_server(app.session.active().map(|d| d.uid).unwrap_or(0)));
    }

    #[test]
    fn times_read_as_utc_dates() {
        assert_eq!(when(0), "1970-01-01 00:00 UTC");
        assert_eq!(when(1_800_000_000), "2027-01-15 08:00 UTC");
        assert_eq!(when(951_782_400), "2000-02-29 00:00 UTC");
    }

    #[test]
    fn a_website_account_shows_its_name_or_its_email() {
        let named = BrowserAccount { name: "Ada".into(), email: "ada@example.com".into() };
        assert_eq!(named.shown(), "Ada");
        let unnamed = BrowserAccount { name: " ".into(), email: "ada@example.com".into() };
        assert_eq!(unnamed.shown(), "ada@example.com");
    }
}
