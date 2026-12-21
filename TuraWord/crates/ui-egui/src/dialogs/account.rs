//! The Sign-in dialog (`signIn`): email and password, or with Create account on, a display name,
//! the password again and, when the server's sign-up is by invite, the invite code. Sign in runs `account.signIn` or `account.register`; the request runs in
//! the background, the dialog shows "Signing in…" meanwhile, an error inline when it fails, and
//! closes itself when the account is signed in.
//!
//! The passwords are never part of the dialog's fields as automation reads them.

use craft::theme::Variant;
use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::choice::Switch;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, clicked};
use craft::ui::dialog::DialogId;
use craft::ui::display::Text;
use craft::ui::form::Field;
use craft::ui::notices::Notice;
use craft::ui::patterns::form_dialogs::{FormButtons, FormCx};
use craft::ui::runtime::env::Label;
use craft::ui::text::TextField;
use egui::Ui;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::host::{Asks, DialogHooks, FormHost, Settle, WordForm, open_form_with};
use crate::WordApp;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct SignInForm {
    pub email: String,
    pub display_name: String,
    /// Create account instead of signing in.
    pub create: bool,
    /// Never serialised: automation can't read a typed password back.
    #[serde(skip)]
    password: String,
    #[serde(skip)]
    confirm: String,
    /// Never serialised, like the passwords.
    #[serde(skip)]
    invite_code: String,
    /// Who may sign up on the server, as `account.signup` found (`invite`, `open`, `closed`).
    #[serde(skip)]
    signup: Option<String>,
    /// `account.signup` was asked once.
    #[serde(skip)]
    asked_signup: bool,
    /// What is wrong with the invite code, shown under its field.
    #[serde(skip)]
    pub invite_error: Option<String>,
    /// The invite code field takes the focus next pass.
    #[serde(skip)]
    focus_invite: bool,
    /// The first field took the focus.
    #[serde(skip)]
    focused: bool,
    /// A request this dialog started is running.
    #[serde(skip)]
    waiting: bool,
    /// Any account request is running.
    #[serde(skip)]
    busy: bool,
    /// What went wrong, shown under the fields.
    #[serde(skip)]
    pub error: Option<String>,
    /// The request worked: the dialog closes.
    #[serde(skip)]
    done: bool,
    /// The server address, shown so a wrong one can be seen.
    #[serde(skip)]
    server: String,
}

impl SignInForm {
    /// The invite code field is shown: creating an account on a server whose sign-up is by invite,
    /// or one that hasn't said (the server ignores a code it doesn't need).
    fn wants_code(&self) -> bool {
        self.create && !matches!(self.signup.as_deref(), Some("open" | "closed"))
    }

    fn closed(&self) -> bool {
        self.create && self.signup.as_deref() == Some("closed")
    }

    /// Checks the fields as the server will, so a slip is shown before anything is sent.
    fn local_error(&self) -> Option<String> {
        let check = |r: Result<(), turaword_account::Error>| r.err().map(|e| tl!(&e.to_string()).to_string());
        if let Some(e) = check(turaword_account::check_email(&self.email)) {
            return Some(e);
        }
        if self.password.is_empty() {
            return Some(tl!("Enter your password.").to_string());
        }
        if self.create {
            if let Some(e) = check(turaword_account::check_display_name(&self.display_name)) {
                return Some(e);
            }
            if let Some(e) = check(turaword_account::check_new_password(&self.password)) {
                return Some(e);
            }
            if self.password != self.confirm {
                return Some(tl!("The passwords don't match.").to_string());
            }
        }
        None
    }

    /// The invite code is missing where the server needs one.
    fn local_invite_error(&self) -> Option<String> {
        (self.wants_code() && self.signup.as_deref() == Some("invite") && self.invite_code.trim().is_empty())
            .then(|| tl!("Enter the invite code you were sent.").to_string())
    }

    fn submit(&mut self, asks: &mut Vec<Asks>) {
        if self.busy {
            return;
        }
        if self.closed() {
            return;
        }
        self.error = self.local_error();
        self.invite_error = if self.error.is_none() { self.local_invite_error() } else { None };
        if self.invite_error.is_some() {
            self.focus_invite = true;
        }
        if self.error.is_some() || self.invite_error.is_some() {
            return;
        }
        let (command, params) = if self.create {
            let mut p = json!({"email": self.email.trim(), "password": self.password, "displayName": self.display_name.trim()});
            if self.wants_code() && !self.invite_code.trim().is_empty() {
                p["inviteCode"] = json!(self.invite_code.trim());
            }
            ("account.register", p)
        } else {
            ("account.signIn", json!({"email": self.email.trim(), "password": self.password}))
        };
        self.waiting = true;
        self.busy = true;
        asks.push(Asks::Run(command.into(), params));
    }
}

impl WordForm for SignInForm {
    fn key(&self) -> &'static str {
        "signIn"
    }

    fn title(&self) -> Label {
        Label::from(if self.create { tl!("Create a TuraWord account") } else { tl!("Sign in to TuraWord") })
    }

    fn buttons(&self) -> FormButtons {
        FormButtons::Close
    }

    fn cancel_label(&self) -> Option<Label> {
        Some(Label::from(tl!("Cancel")))
    }

    fn commands(&self) -> Vec<(String, Value)> {
        Vec::new()
    }

    fn body(&mut self, ui: &mut Ui, _cx: &mut FormCx<'_, '_>, asks: &mut Vec<Asks>) -> bool {
        Text::new(Label::from(crate::i18n::fmt(tl!("Account server: {server}"), &[("server", &self.server)]))).show(ui);
        let mut submitted = false;
        Field::new(Label::from(tl!("Email:"))).show(ui, |ui, _| {
            let out = TextField::new(Label::from(tl!("Email:")), Bind::bound(&mut self.email)).show(ui);
            if !self.focused {
                self.focused = true;
                out.response.request_focus();
            }
            submitted |= out.submitted;
        });
        if self.create {
            Field::new(Label::from(tl!("Display name:"))).show(ui, |ui, _| {
                submitted |= TextField::new(Label::from(tl!("Display name:")), Bind::bound(&mut self.display_name)).show(ui).submitted;
            });
        }
        Field::new(Label::from(tl!("Password:"))).show(ui, |ui, _| {
            submitted |= TextField::new(Label::from(tl!("Password:")), Bind::bound(&mut self.password)).masked().show(ui).submitted;
        });
        if self.create {
            Field::new(Label::from(tl!("Confirm password:"))).show(ui, |ui, _| {
                submitted |= TextField::new(Label::from(tl!("Confirm password:")), Bind::bound(&mut self.confirm)).masked().show(ui).submitted;
            });
        }
        if self.wants_code() {
            Field::new(Label::from(tl!("Invite code:"))).show(ui, |ui, _| {
                let out = TextField::new(Label::from(tl!("Invite code:")), Bind::bound(&mut self.invite_code))
                    .description(
                        tl!("New accounts on this server need an invite code from its administrator, like TURA-XXXX-XXXX-XXXX-XXXX.").to_string(),
                    )
                    .show(ui);
                if self.focus_invite {
                    self.focus_invite = false;
                    out.response.request_focus();
                }
                submitted |= out.submitted;
            });
            if let Some(e) = &self.invite_error {
                // Words, not only colour, right under the field it is about.
                Notice::new(Tone::Bad, e.clone()).show(ui);
            }
        }
        if self.closed() {
            Notice::new(Tone::Info, tl!("This account server isn't accepting new accounts. Ask its administrator.").to_string()).show(ui);
        }
        let mut create = self.create;
        Switch::new(Bind::bound(&mut create)).label(tl!("Create account").to_string()).show(ui);
        if create != self.create {
            self.create = create;
            self.error = None;
            self.invite_error = None;
        }
        // Ask the server once whether new accounts need a code.
        if self.create && self.signup.is_none() && !self.asked_signup && !self.busy {
            self.asked_signup = true;
            asks.push(Asks::Run("account.signup".into(), json!({})));
        }
        let action = if self.busy {
            if self.create { tl!("Creating account…") } else { tl!("Signing in…") }
        } else if self.create {
            tl!("Create account")
        } else {
            tl!("Sign in")
        };
        let pressed = clicked(
            &Button::new(Label::from(action)).id_salt("account-submit").variant(Variant::PRIMARY).enabled(!self.busy && !self.closed()).show(ui),
        );
        if pressed || submitted {
            self.submit(asks);
        }
        if let Some(e) = &self.error {
            // Words, not only colour: the notice says what is wrong.
            Notice::new(Tone::Bad, e.clone()).show(ui);
        }
        false
    }

    fn prepare(&mut self, app: &WordApp) {
        let server = match turaword_engine::account::server(&app.session) {
            Ok(s) => s,
            Err(e) => {
                // A bad address in File › Options: nothing can be sent.
                self.server = String::new();
                self.busy = true;
                self.error = Some(tl!(&e).to_string());
                return;
            }
        };
        let st = turaword_engine::account::status(&server);
        self.server = server;
        self.busy = !st["busy"].is_null();
        if let Some(m) = st["signup"].as_str() {
            self.signup = Some(m.to_string());
        }
        if self.waiting && !self.busy {
            self.waiting = false;
            if st["signedIn"] == true {
                self.done = true;
                self.password.clear();
                self.confirm.clear();
                self.invite_code.clear();
            } else if let Some(e) = st["error"].as_str() {
                if st["errorKind"] == "badInvite" {
                    // By the code field, which takes the focus so the code can be fixed at once.
                    self.invite_error = Some(tl!(e).to_string());
                    self.focus_invite = true;
                    if self.signup.is_none() {
                        self.signup = Some("invite".into());
                    }
                } else {
                    self.error = Some(tl!(e).to_string());
                }
            }
        }
    }
}

/// Closes the dialog once its sign-in worked.
fn settle(app: &mut WordApp, ctx: &egui::Context, id: DialogId) -> Settle {
    let done = app.dialog_host.get_mut_by_id::<FormHost<SignInForm>>(id).is_some_and(|h| h.form().done);
    if !done {
        return Settle::Keep;
    }
    app.dialog_host.close_by_id(id);
    // `account_ui::tick` announces the sign-in; the focus goes back to the page.
    app.canvas.focus_page(ctx);
    Settle::Done
}

/// Opens the dialog (name `signIn`; `{"create": true}` starts on Create account).
pub(crate) fn open(app: &mut WordApp, _name: &str, params: &Value, parent: Option<DialogId>) -> Option<DialogId> {
    let mut form = SignInForm { create: params.get("create").and_then(Value::as_bool).unwrap_or(false), ..SignInForm::default() };
    form.prepare(app);
    Some(open_form_with(app, parent, form, DialogHooks { prepare: None, settle }))
}

/// The dialog the sign-in gate opens when the account server refuses the account while TuraWord
/// is open (`accessLocked`, [`crate::sign_in_gate`]): why, and Save all and quit, which asks about
/// every document with unsaved work (Save, Don't Save, Cancel) before quitting. Nothing is
/// discarded unasked; Close leaves the documents open to read, with editing off.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct LockedForm {
    /// The English reason.
    pub reason: String,
}

impl WordForm for LockedForm {
    fn key(&self) -> &'static str {
        crate::sign_in_gate::LOCKED_DIALOG
    }

    fn title(&self) -> Label {
        Label::from(tl!("You can't edit in TuraWord now"))
    }

    fn ok_label(&self) -> Option<Label> {
        Some(Label::from(tl!("Save all and quit")))
    }

    fn cancel_label(&self) -> Option<Label> {
        Some(Label::from(tl!("Close")))
    }

    fn commands(&self) -> Vec<(String, Value)> {
        vec![("ui.quit".into(), json!({}))]
    }

    fn body(&mut self, ui: &mut Ui, _cx: &mut FormCx<'_, '_>, _asks: &mut Vec<Asks>) -> bool {
        Notice::new(Tone::Bad, tl!(&self.reason).to_string()).show(ui);
        Text::new(Label::from(tl!(
            "Your documents stay open so you can save them, but editing is off. Save all and quit asks about each document with unsaved changes."
        )))
        .show(ui);
        false
    }

    fn prepare(&mut self, app: &WordApp) {
        if let Some(reason) = &app.sign_in.locked {
            self.reason.clone_from(reason);
        }
    }
}

/// Opens the dialog (name `accessLocked`).
pub(crate) fn open_locked(app: &mut WordApp, parent: Option<DialogId>) -> Option<DialogId> {
    let mut form = LockedForm::default();
    form.prepare(app);
    Some(super::host::open_form(app, parent, form))
}
