//! The desktop app's sign-in gate: TuraWord opens only for an account the account server lets use
//! it, and keeps working without a connection for 7 days after the server last confirmed that
//! ([`turaword_account::access`], `turaword_engine::account::access`).
//!
//! The gate is on only when the host asks for it ([`WordApp::require_sign_in`]); the desktop binary
//! always does, and nothing (a setting, a variable, a flag) turns it off there. Tests, `ui_shot` and
//! the browser build (which the TuraOffice server gates itself) leave it off.
//!
//! - Closed: the window shows the sign-in screen instead of the editor, and no command but the
//!   account's and Quit runs, from any route (menus, shortcuts, the control channel). Files handed
//!   over meanwhile wait and open once it opens.
//! - Open: the editor. The server is asked again every [`RECHECK_MS`]. Working offline, a line on the
//!   status bar says how many days are left.
//! - Locked: the server refused the account while the app was open (or the offline days ran out).
//!   Nothing is discarded: the documents stay, editing stops, and a dialog offers Save all and quit.
//!   Signing out ends here too when documents still hold unsaved work.

use craft::platform::clock::monotonic_ms;
use craft::quit::CloseScope;
use craft::theme::Variant;
use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Gap, Props as _, Show as _, ShowContainer as _, clicked};
use craft::ui::display::Text;
use craft::ui::form::Field;
use craft::ui::layout_components::Row;
use craft::ui::notices::Notice;
use craft::ui::runtime::env::Label;
use craft::ui::style::TypeRole;
use craft::ui::text::TextField;
use serde_json::{Value, json};
use turaword_account::{Access, Blocked};
use turaword_engine::account;
use zeroize::Zeroizing;

use crate::WordApp;

/// How often the server is asked again while the app is open: every 6 hours.
pub(crate) const RECHECK_MS: f64 = 6.0 * 60.0 * 60.0 * 1000.0;

/// The dialog that offers Save all and quit once the account is refused.
pub(crate) const LOCKED_DIALOG: &str = "accessLocked";

/// The gate's state.
#[derive(Default)]
pub(crate) struct Gate {
    /// The host asked for the gate ([`WordApp::require_sign_in`]).
    pub(crate) required: bool,
    /// The account may use TuraWord (or did, before it was refused while open).
    pub(crate) open: bool,
    /// Why the account was refused while the app was open: editing stops until the app quits.
    pub(crate) locked: Option<String>,
    /// When the server was last asked ([`monotonic_ms`]).
    last_check_ms: f64,
    /// Files handed over while the gate was closed: (path, base64 bytes when the name isn't text).
    waiting_files: Vec<(String, Option<String>)>,
    /// The offline notice last put on the status bar (days left).
    offline_said: Option<u32>,
    // The sign-in screen's fields.
    pub(crate) email: String,
    password: Zeroizing<String>,
    /// The server address being typed (Change… was pressed).
    server_field: Option<String>,
    /// What went wrong, shown under the fields.
    pub(crate) error: Option<String>,
    /// A sign-in this screen started is running.
    waiting: bool,
    /// The email field took the focus.
    focused: bool,
}

impl Gate {
    /// The sign-in screen shows instead of the editor.
    pub(crate) fn closed(&self) -> bool {
        self.required && !self.open
    }
}

/// Commands that run whatever the gate says: the account's, and Quit.
fn always_allowed(id: &str) -> bool {
    id.starts_with("account.") || id == "ui.quit"
}

/// Commands that still run once the account is refused while the app is open: saving and closing,
/// so no work is lost.
fn allowed_when_locked(id: &str) -> bool {
    always_allowed(id)
        || id.starts_with("help.")
        || matches!(id, "file.save" | "file.saveAs" | "file.close" | "ui.saveChanges" | "ui.closeDialog" | "ui.openFileDialog" | "ui.fileBrowser")
}

impl WordApp {
    /// Turns the sign-in gate on: the window opens only for an account that may use TuraWord.
    /// The desktop app calls it at start-up; there is no way to turn it off again.
    pub fn require_sign_in(mut self) -> Self {
        self.sign_in.required = true;
        self
    }

    /// Whether the sign-in screen shows instead of the editor.
    pub fn sign_in_gate_closed(&self) -> bool {
        self.sign_in.closed()
    }

    /// Opens a file the platform handed over (the command line, the Finder): now, or once the
    /// sign-in gate opens.
    pub fn open_when_signed_in(&mut self, path: &str, data: Option<&str>) {
        if self.sign_in.closed() {
            self.sign_in.waiting_files.push((path.to_string(), data.map(str::to_string)));
            return;
        }
        if let Err(e) = self.open_from_platform(path, data) {
            self.report_open_failure(path, &e);
        }
    }

    /// Why `id` can't run now because of the sign-in gate, or `None`. While locked it brings the
    /// Save all and quit dialog back.
    pub(crate) fn sign_in_refusal(&mut self, id: &str) -> Option<String> {
        if !self.sign_in.required || always_allowed(id) {
            return None;
        }
        if !self.sign_in.open {
            return Some(tl!("Sign in to TuraWord first.").to_string());
        }
        let reason = self.sign_in.locked.clone()?;
        if allowed_when_locked(id) {
            return None;
        }
        open_locked_dialog(self);
        let message = crate::i18n::fmt(tl!("Editing is off: {reason}"), &[("reason", tl!(&reason))]);
        self.status(message.clone());
        Some(message)
    }

    /// Signing out with the gate on: every document with unsaved work is asked about first (Save,
    /// Don't Save, Cancel), then the documents close and the sign-in screen comes back. `Some` is
    /// the prompt's answer while it asks; `None` lets the sign-out run.
    pub(crate) fn sign_out_to_gate(&mut self, params: &Value) -> Option<Result<Value, String>> {
        if !self.sign_in.required || !self.sign_in.open {
            return None;
        }
        if let Some(result) = self.raise_closing() {
            return Some(Ok(result));
        }
        let unsaved = self.unsaved_documents();
        let forced = params.get("force").and_then(Value::as_bool) == Some(true);
        if !unsaved.is_empty() && !forced {
            self.ui.backstage = false;
            return Some(self.begin_closing(CloseScope::Close, unsaved, "account.signOut".into(), params.clone()));
        }
        // Every document is answered for: they close, so the next account starts afresh.
        for d in self.session.documents() {
            if !d.active {
                let _ = self.session.close_document(d.id);
            }
        }
        let blank = self.session.blank_document();
        self.replace_startup_document(blank);
        self.start_screen();
        None
    }
}

/// Opens the Save all and quit dialog unless it is open, or a Save Changes prompt or a file
/// dialog is (the quit it started is under way).
fn open_locked_dialog(app: &mut WordApp) {
    let open = app.dialog_host.open_dialogs().iter().any(|d| d.key.as_deref() == Some(LOCKED_DIALOG));
    if !open && app.closing.is_none() && !app.file_dialog_open() {
        let _ = crate::dialogs::open(app, LOCKED_DIALOG, &json!({}));
    }
}

/// Once per frame: follows the account's access, opens the files that waited, asks the server
/// again when it is time and keeps the offline notice up.
pub(crate) fn tick(app: &mut WordApp, ctx: &egui::Context) {
    if !app.sign_in.required {
        return;
    }
    let Ok(server) = account::server(&app.session) else { return };
    let busy = !account::status(&server)["busy"].is_null();
    let now = monotonic_ms();
    match account::access(&server) {
        Some(access) if access.allows() => {
            app.sign_in.locked = None;
            if !app.sign_in.open {
                open_gate(app, ctx);
            }
            if let Access::OfflineGrace { days_left } = access {
                offline_notice(app, &server, days_left, ctx);
            } else {
                app.sign_in.offline_said = None;
            }
            let since = now - app.sign_in.last_check_ms;
            if since >= RECHECK_MS && !busy {
                app.sign_in.last_check_ms = now;
                account::recheck(&server);
            }
            let wait = (RECHECK_MS - since).max(1000.0);
            ctx.request_repaint_after(std::time::Duration::from_millis(wait as u64));
        }
        Some(Access::Blocked(why)) if app.sign_in.open => {
            // Signed out with every document answered for: back to the sign-in screen. Anything else
            // (a refusal, the offline days ending, a sign-out that left work) keeps the documents.
            if why == Blocked::NoSession && app.sign_in.locked.is_none() && app.unsaved_documents().is_empty() {
                app.sign_in.open = false;
                app.sign_in.focused = false;
            } else if app.sign_in.locked.is_none() {
                app.sign_in.locked = Some(why.message().to_string());
                let text = crate::i18n::fmt(tl!("Editing is off: {reason}"), &[("reason", tl!(why.message()))]);
                app.status_long(text.clone());
                crate::announce::say(app, text, ctx);
                open_locked_dialog(app);
            }
        }
        Some(_) | None => {}
    }
    // The answer to a sign-in the screen started.
    if app.sign_in.waiting && !busy {
        app.sign_in.waiting = false;
        let st = account::status(&server);
        if account::access(&server).is_some_and(Access::allows) {
            app.sign_in.error = None;
        } else if let Some(e) = st["error"].as_str() {
            app.sign_in.error = Some(tl!(e).to_string());
            crate::announce::say(app, tl!(e).to_string(), ctx);
        }
    }
}

/// The account may use TuraWord: the editor shows, and the files handed over meanwhile open.
fn open_gate(app: &mut WordApp, ctx: &egui::Context) {
    app.sign_in.open = true;
    app.sign_in.last_check_ms = monotonic_ms();
    app.sign_in.password = Zeroizing::default();
    app.sign_in.error = None;
    app.sign_in.server_field = None;
    for (path, data) in std::mem::take(&mut app.sign_in.waiting_files) {
        if let Err(e) = app.open_from_platform(&path, data.as_deref()) {
            app.report_open_failure(&path, &e);
        }
        app.ui.backstage = false;
    }
    app.canvas.focus_page(ctx);
}

/// "Offline — signed in as …": on the status bar while it works offline, said again when the days
/// left change or the bar showed something else.
fn offline_notice(app: &mut WordApp, server: &str, days_left: u32, ctx: &egui::Context) {
    if app.sign_in.offline_said == Some(days_left) && app.status_message().is_some() {
        return;
    }
    let email = account::session_email(server).unwrap_or_default();
    let text = offline_text(&email, days_left);
    let first = app.sign_in.offline_said.is_none();
    app.sign_in.offline_said = Some(days_left);
    app.status_long(text.clone());
    if first {
        crate::announce::say(app, text, ctx);
    }
}

/// The offline notice's words.
pub(crate) fn offline_text(email: &str, days_left: u32) -> String {
    let days = days_left.to_string();
    let template = if days_left == 1 {
        tl!("Offline — signed in as {email}. Connect within 1 day to keep using TuraWord.")
    } else {
        tl!("Offline — signed in as {email}. Connect within {days} days to keep using TuraWord.")
    };
    crate::i18n::fmt(template, &[("email", email), ("days", &days)])
}

fn label(s: &str) -> Label {
    Label::from(tl!(s).to_owned())
}

/// The sign-in screen, filling the window.
pub(crate) fn show(app: &mut WordApp, ui: &mut egui::Ui) {
    let server = account::server(&app.session);
    let st = server.as_ref().ok().map(|s| account::status(s));
    let busy = st.as_ref().is_some_and(|st| !st["busy"].is_null());
    let access = server.as_ref().ok().and_then(|s| account::access(s));
    egui::CentralPanel::default().show(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height().min(900.0) * 0.12);
                ui.set_max_width(400.0);
                let _ = Text::new(Label::from("TuraWord")).role(TypeRole::Display).show(ui);
                let _ = Text::new(label("Sign in to use TuraWord.")).show(ui);
                // Why the gate is closed, when it is more than "nobody is signed in".
                if let Some(Access::Blocked(why)) = access
                    && why != Blocked::NoSession
                {
                    Notice::new(Tone::Info, tl!(why.message()).to_string()).show(ui);
                }
                if access.is_none() && server.is_ok() {
                    let _ = Text::new(label("Checking your sign-in…")).show(ui);
                }
                form(app, ui, busy, server.as_deref().ok());
                server_line(app, ui, &server);
                ui.add_space(12.0);
                let _ = Row::new().gap(Gap::Section).show(ui, |ui, _| {
                    let create = Button::new(label("Create an account")).id_salt("gate-create").enabled(server.is_ok()).show(ui);
                    if clicked(&create)
                        && let Ok(s) = &server
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!("{s}/signup")));
                    }
                    if clicked(&Button::new(label("Quit")).id_salt("gate-quit").show(ui)) {
                        let _ = app.run("ui.quit", json!({}));
                    }
                });
            });
        });
    });
}

/// Email, password and Sign in, with what went wrong under them.
fn form(app: &mut WordApp, ui: &mut egui::Ui, busy: bool, server: Option<&str>) {
    let mut submitted = false;
    let g = &mut app.sign_in;
    let _ = Field::new(label("Email:")).show(ui, |ui, _| {
        let out = TextField::new(label("Email:"), Bind::bound(&mut g.email)).show(ui);
        if !g.focused {
            g.focused = true;
            out.response.request_focus();
        }
        submitted |= out.submitted;
    });
    let _ = Field::new(label("Password:")).show(ui, |ui, _| {
        submitted |= TextField::new(label("Password:"), Bind::bound(&mut *g.password)).masked().show(ui).submitted;
    });
    let action = if busy && g.waiting { tl!("Signing in…") } else { tl!("Sign in") };
    let pressed =
        clicked(&Button::new(Label::from(action)).id_salt("gate-sign-in").variant(Variant::PRIMARY).enabled(!busy && server.is_some()).show(ui));
    if (pressed || submitted) && !busy && server.is_some() {
        submit(app);
    }
    if let Some(e) = &app.sign_in.error {
        // Words, not only colour: the notice says what is wrong.
        Notice::new(Tone::Bad, e.clone()).show(ui);
    }
}

fn submit(app: &mut WordApp) {
    if let Err(e) = turaword_account::check_email(&app.sign_in.email) {
        app.sign_in.error = Some(tl!(&e.to_string()).to_string());
        return;
    }
    if app.sign_in.password.is_empty() {
        app.sign_in.error = Some(tl!("Enter your password.").to_string());
        return;
    }
    app.sign_in.error = None;
    let params = json!({"email": app.sign_in.email.trim(), "password": app.sign_in.password.as_str()});
    match app.execute("account.signIn", params) {
        Ok(v) if v.get("started").is_some() => app.sign_in.waiting = true,
        // Finished at once (no request thread): `tick` reads the answer next frame.
        Ok(_) => app.sign_in.waiting = true,
        Err(e) => app.sign_in.error = Some(tl!(&e).to_string()),
    }
    app.sign_in.password = Zeroizing::default();
}

/// "Account server: …" with Change…, which edits the File › Options setting (`account.server`).
fn server_line(app: &mut WordApp, ui: &mut egui::Ui, server: &Result<String, String>) {
    match server {
        Ok(s) => {
            let _ = Text::new(crate::i18n::fmt(tl!("Account server: {server}"), &[("server", s)])).role(TypeRole::Caption).show(ui);
        }
        Err(e) => {
            Notice::new(Tone::Bad, tl!(e).to_string()).show(ui);
        }
    }
    let Some(mut typed) = app.sign_in.server_field.take() else {
        if clicked(&Button::new(label("Change server…")).id_salt("gate-server").show(ui)) {
            app.sign_in.server_field = Some(app.session.prefs.account_server.clone());
        }
        return;
    };
    let mut done = false;
    let _ = Field::new(label("Account server:")).show(ui, |ui, _| {
        done |= TextField::new(label("Account server:"), Bind::bound(&mut typed)).show(ui).submitted;
    });
    let mut cancel = false;
    let _ = Row::new().gap(Gap::Section).show(ui, |ui, _| {
        done |= clicked(&Button::new(label("Use this server")).id_salt("gate-server-use").show(ui));
        cancel = clicked(&Button::new(label("Cancel")).id_salt("gate-server-cancel").show(ui));
    });
    if cancel {
        return;
    }
    if done {
        match app.execute("account.server", json!({"url": typed.trim()})) {
            Ok(_) => {
                app.sign_in.error = None;
                if let Ok(s) = account::server(&app.session) {
                    account::restore_once(&s);
                }
                return;
            }
            Err(e) => app.sign_in.error = Some(tl!(&e).to_string()),
        }
    }
    app.sign_in.server_field = Some(typed);
}
