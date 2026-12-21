//! The sign-in gate of the desktop app ([`SlideApp::require_sign_in`]): until the account server
//! says the signed-in account may use TuraPPT (or, offline, for seven days after it last said so;
//! `turappt_engine::account`), the window shows a full-window sign-in page instead of the editor,
//! files given at launch or by the system wait, and no command but `account.*`, Preferences and
//! Quit runs. While the app is in use the server is asked again every six hours; a definite no
//! keeps the presentations open behind a page that offers Save all and quit and allows no editing.
//! The engine refuses the commands ([`account::gate_refusal`]); this module draws the pages.

use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, CommandSet as _, Gap, Props as _, Show as _, ShowContainer as _, WrapWidth};
use craft::ui::display::{Shade, Text};
use craft::ui::form::Field;
use craft::ui::layout_components::{Row, Stack};
use craft::ui::runtime::windows::{WindowAction, WindowHost};
use craft::ui::shell::{AppShell, PageKind, Title, TitleBar};
use craft::ui::style::{TypeRole, Variant};
use craft::ui::text::TextField;
use serde_json::json;
use turappt_account::Access;
use turappt_engine::account;

use crate::SlideApp;

/// How often the server is asked again while TuraPPT is in use: every six hours.
pub(crate) const RECHECK_SECS: f64 = 6.0 * 60.0 * 60.0;

/// What runs once access is granted (files from the command line, the sample, AutoRecover).
type Launch = Box<dyn FnOnce(&mut SlideApp)>;

/// The gate's state between frames.
#[derive(Default)]
pub(crate) struct Gate {
    /// The desktop app requires a sign-in ([`SlideApp::require_sign_in`]).
    pub(crate) required: bool,
    /// Waiting for access: what the launch asked for.
    held: Vec<Launch>,
    /// Files the system sent while the gate was closed.
    pub(crate) held_intake: Vec<craft::platform::open::Intake>,
    /// When the server was last asked (the window's clock, seconds).
    last_check: Option<f64>,
    /// The access last seen, to tell a change.
    seen: Option<Access>,
    /// The offline notice as last posted ("Offline — signed in as …").
    pub(crate) notice: Option<String>,
    /// Sign out waits for the presentations to close.
    sign_out_pending: bool,
}

impl SlideApp {
    /// Requires a signed-in account before TuraPPT can be used: the desktop app calls this once in
    /// `main`, and nothing (no setting, variable or flag) turns it off again. Tests and other
    /// embedders leave it off.
    pub fn require_sign_in(&mut self) {
        self.gate.required = true;
        account::require_sign_in(true);
    }

    /// Runs `launch` once TuraPPT may be used: now, or after the sign-in when one is required and
    /// not yet granted (files from the command line, the sample deck, AutoRecover).
    pub fn after_access(&mut self, launch: impl FnOnce(&mut SlideApp) + 'static) {
        if self.gate_closed() {
            self.gate.held.push(Box::new(launch));
        } else {
            launch(self);
        }
    }

    /// Whether the gate is shut: a sign-in is required and access is neither granted nor within
    /// the offline days.
    pub fn gate_closed(&self) -> bool {
        self.gate.required && !account::gate_open()
    }

    /// The notice shown while offline within the seven days, if any.
    pub fn offline_notice(&self) -> Option<&str> {
        self.gate.notice.as_deref()
    }
}

/// The offline notice for `email` with `days` left.
fn offline_text(email: &str, days: u32) -> String {
    let text = crate::i18n::tn(
        u64::from(days),
        "Offline — signed in as {email}. Connect within {n} day to keep using TuraPPT.",
        "Offline — signed in as {email}. Connect within {n} days to keep using TuraPPT.",
    );
    crate::i18n::fmt(&text, &[("email", email)])
}

/// Once per frame, while a sign-in is required: runs what waited for access, posts the offline
/// notice, asks the server again every six hours and finishes a sign-out.
pub(crate) fn tick(app: &mut SlideApp) {
    if !app.gate.required {
        return;
    }
    let Ok(server) = account::server(&app.session) else { return };
    let access = account::access();
    if access != app.gate.seen {
        app.gate.seen = access.clone();
        match &access {
            Some(Access::OfflineGrace { days_left }) => {
                let email = account::user(&server).map(|u| u.email).unwrap_or_default();
                let text = offline_text(&email, *days_left);
                app.notify(text.clone());
                app.gate.notice = Some(text);
            }
            _ => app.gate.notice = None,
        }
        if access.as_ref().is_some_and(Access::is_open) {
            app.gate.last_check = Some(app.clock.now());
        }
    }
    if !app.gate_closed() {
        for launch in std::mem::take(&mut app.gate.held) {
            launch(app);
        }
        let due = app.gate.last_check.is_none_or(|at| app.clock.now() - at >= RECHECK_SECS);
        if due && !account::busy() {
            app.gate.last_check = Some(app.clock.now());
            let _ = app.run("account.check", json!({}));
        }
    }
    finish_sign_out(app);
}

/// Signs out after the usual Save / Don't Save / Cancel for each changed presentation; the gate
/// follows. Cancel keeps the sign-in.
pub(crate) fn sign_out(app: &mut SlideApp) {
    let dirty: Vec<u64> = app.session.documents().iter().filter(|d| d.is_dirty()).map(|d| d.uid).collect();
    app.gate.sign_out_pending = true;
    if !dirty.is_empty() {
        app.start_closing(craft::quit::CloseScope::Close, dirty);
    }
    finish_sign_out(app);
}

fn finish_sign_out(app: &mut SlideApp) {
    if !app.gate.sign_out_pending || app.closing_busy() {
        return;
    }
    app.gate.sign_out_pending = false;
    if app.session.documents().iter().any(|d| d.is_dirty()) {
        // Cancelled, or a save failed: still signed in.
        return;
    }
    while app.session.active().is_some() {
        if app.session.execute("file.close", &json!({"discard": true})).is_err() {
            break;
        }
    }
    app.account.own = Default::default();
    let _ = app.run("account.signOut", json!({}));
}

/// Draws the gate in place of the editor.
pub(crate) fn show(app: &mut SlideApp, ui: &mut egui::Ui) {
    AppShell::new(craft::ui::runtime::env::WindowKey::main())
        .title_bar(
            |_| None,
            |ui, _, _: &mut SlideApp| {
                TitleBar::new().title_when_native().show_titled(ui, Title::new("TuraPPT"), |_, _| {}, |_, _| {});
            },
        )
        .page(
            true,
            craft::menu::ribbon::BackstageCommands::SCOPE,
            |_| None,
            |ui, _, app| {
                page(app, ui);
                app.shell_body_end(ui);
            },
        )
        .page_kind(PageKind::BelowTitle)
        .body(|ui, _, app| app.shell_body_end(ui))
        .show(ui, app);
}

fn error_line(ui: &mut egui::Ui, text: &str) {
    Text::new(tl!(text).to_string()).tone(Tone::Bad).show(ui);
}

/// The sign-in page, with the reason access ended above it when presentations are open.
fn page(app: &mut SlideApp, ui: &mut egui::Ui) {
    let server = account::server(&app.session);
    let address = server.clone().unwrap_or_default();
    let st = account::status(&address);
    let busy = !st["busy"].is_null();
    if busy {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    let mut save_and_quit = false;
    let mut quit = false;
    let mut change_server = false;
    let mut create = false;
    let mut submit = false;
    let revoked = account::revoked().filter(|_| !app.session.documents().is_empty());
    let locked = app.policy.settings.contains_key("accountServer");
    let owner = app.policy.owner();
    ui.vertical_centered(|ui| {
        Stack::new().wrap_width(WrapWidth::Column).gap(Gap::Section).show(ui, |ui, _| {
            Text::new("TuraPPT").role(TypeRole::Display).show(ui);
            if let Some(reason) = &revoked {
                Text::new(tl!("TuraPPT can't be used with this account any more.")).role(TypeRole::Heading).show(ui);
                error_line(ui, reason);
                Text::new(tl!("Your presentations are still open. Save them before TuraPPT closes; editing is turned off.")).show(ui);
                save_and_quit = Button::new(tl!("Save all and quit")).id_salt("gate-save-quit").variant(Variant::PRIMARY).show(ui).clicked();
                Text::new(tl!("Or sign in with an account that may use TuraPPT.")).shade(Shade::Muted).show(ui);
            } else if st["access"]["state"] == "checking" {
                Text::new(tl!("Checking your sign-in…")).show(ui);
            } else {
                Text::new(tl!("Sign in to use TuraPPT.")).role(TypeRole::Heading).show(ui);
            }
            let f = &mut app.account.form;
            // A request the gate started has ended: its failure shows under the form.
            if f.waiting && !busy {
                f.waiting = false;
                f.error = st["error"].as_str().map(|e| tl!(e).to_string());
                if f.error.is_none() {
                    *f = Default::default();
                }
            }
            Field::new(tl!("Email")).id_salt("gate-email").show(ui, |ui, _| {
                submit |= TextField::new(tl!("Email"), Bind::bound(&mut f.email)).placeholder("name@example.com").show(ui).submitted;
            });
            Field::new(tl!("Password")).id_salt("gate-password").show(ui, |ui, _| {
                submit |= TextField::new(tl!("Password"), Bind::bound(&mut *f.password)).masked().show(ui).submitted;
            });
            let label = if busy { tl!("Signing in…") } else { tl!("Sign in") };
            submit |= Button::new(label).id_salt("gate-sign-in").variant(Variant::PRIMARY).enabled(!busy).show(ui).clicked();
            if let Some(e) = &f.error {
                error_line(ui, e);
            } else if !f.waiting
                && revoked.is_none()
                && let Some(e) = st["error"].as_str()
            {
                // Why the saved sign-in didn't open TuraPPT (offline too long, refused…).
                error_line(ui, e);
            }
            match &server {
                Ok(s) => {
                    Text::new(crate::i18n::fmt(tl!("Account server: {server}"), &[("server", s)])).shade(Shade::Muted).show(ui);
                }
                Err(e) => error_line(ui, e),
            }
            Row::new().gap(Gap::Tight).show(ui, |ui, _| {
                if locked {
                    Text::new(crate::i18n::fmt(tl!("Set by {owner}"), &[("owner", &owner)])).shade(Shade::Muted).show(ui);
                } else {
                    change_server = Button::new(tl!("Change server…")).id_salt("gate-server").show(ui).clicked();
                }
                create = Button::new(tl!("Create an account")).id_salt("gate-create").enabled(server.is_ok()).show(ui).clicked();
                quit = Button::new(tl!("Quit")).id_salt("gate-quit").show(ui).clicked();
            });
        });
    });
    if submit && !busy {
        let f = &mut app.account.form;
        f.error = turappt_account::check_email(&f.email).err().map(|e| tl!(&e.to_string()).to_string());
        if f.error.is_none() && f.password.is_empty() {
            f.error = Some(tl!("Enter your password.").to_string());
        }
        if f.error.is_none() {
            let params = json!({"email": f.email.trim(), "password": f.password.as_str()});
            f.waiting = true;
            if let Err(e) = app.run("account.signIn", params) {
                let f = &mut app.account.form;
                f.waiting = false;
                f.error = Some(tl!(&e).to_string());
            }
        }
    }
    if change_server {
        let _ = app.run("app.preferences", json!({}));
    }
    if create && let Ok(s) = &server {
        app.open_url(&format!("{s}/signup"));
    }
    if save_and_quit {
        app.save_all();
        WindowHost::of(ui.ctx()).act(egui::ViewportId::ROOT, WindowAction::Close);
    }
    if quit {
        WindowHost::of(ui.ctx()).act(egui::ViewportId::ROOT, WindowAction::Close);
    }
}

/// What a closed gate still lets run from the window: account commands, Preferences (for the
/// account server) and About.
pub(crate) fn allows(id: &str) -> bool {
    id.starts_with("account.") || matches!(id, "app.preferences" | "app.about")
}
