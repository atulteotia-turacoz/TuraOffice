//! The window's side of the account (`turappt_engine::account`): account requests run on a thread
//! that repaints the window, the saved sign-in is tried once, a sign-in or sign-out is announced in
//! the status bar, and the title bar shows Sign in or the account's initials. File › Account
//! (`backstage::account`) keeps its drafts here. Every change runs an `account.*` command through
//! [`SlideApp::run`], so the organization policy's turned-off commands stay off.

use std::sync::Arc;

use craft::review::ui::Avatar;
use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::display::Divider;
use craft::ui::menu::{Menu, MenuItem};
use turappt_account::Role;
use turappt_engine::account;
use zeroize::Zeroizing;

use crate::SlideApp;

/// What the window keeps of the account between frames. Passwords and codes are wiped from memory
/// when dropped and have no `Debug`.
#[derive(Default)]
pub(crate) struct AccountUi {
    /// Requests run on a thread from now on.
    pub(crate) background: bool,
    /// The account change last seen ([`account::generation`]).
    generation: u64,
    /// Who was signed in then.
    signed_in: Option<String>,
    /// File › Account while signed out: Sign in or Create account.
    pub(crate) form: SignInFields,
    /// File › Account while signed in.
    pub(crate) own: OwnFields,
    /// File › Account › Invites and users.
    pub(crate) admin: AdminFields,
    /// The account name `comment.author` refused, not sent again until the account changes.
    author_refused: Option<(String, String)>,
}

/// The sign-in and create-account form.
#[derive(Default)]
pub(crate) struct SignInFields {
    pub(crate) email: String,
    pub(crate) display_name: String,
    pub(crate) password: Zeroizing<String>,
    pub(crate) confirm: Zeroizing<String>,
    pub(crate) invite_code: Zeroizing<String>,
    /// Create account instead of signing in.
    pub(crate) create: bool,
    /// `account.signup` was asked once.
    pub(crate) asked_signup: bool,
    /// A request the form started is running.
    pub(crate) waiting: bool,
    pub(crate) error: Option<String>,
    /// What is wrong with the invite code, shown under its field.
    pub(crate) invite_error: Option<String>,
}

/// The signed-in account's name and password drafts.
#[derive(Default)]
pub(crate) struct OwnFields {
    pub(crate) display_name: Option<String>,
    pub(crate) old_password: Zeroizing<String>,
    pub(crate) new_password: Zeroizing<String>,
    pub(crate) confirm: Zeroizing<String>,
    pub(crate) error: Option<String>,
}

/// Invites and users, for administrators.
pub(crate) struct AdminFields {
    pub(crate) uses: String,
    pub(crate) days: String,
    pub(crate) label: String,
    /// A new invite's code, shown until Done or leaving the account; never kept anywhere else.
    pub(crate) fresh_code: Option<Zeroizing<String>>,
    pub(crate) asked_invites: bool,
    pub(crate) asked_users: bool,
    /// A request this section started, to announce when it ends.
    pub(crate) pending: Option<&'static str>,
    pub(crate) error: Option<String>,
}

impl Default for AdminFields {
    fn default() -> Self {
        AdminFields {
            uses: "1".into(),
            days: String::new(),
            label: String::new(),
            fresh_code: None,
            asked_invites: false,
            asked_users: false,
            pending: None,
            error: None,
        }
    }
}

/// A role as the account menu and File › Account name it.
pub(crate) fn role_label(role: Role) -> &'static str {
    match role {
        Role::User => tl!("User"),
        Role::Admin => tl!("Administrator"),
        Role::Superadmin => tl!("Superadmin"),
    }
}

/// The apps an account may use, by name (`TuraWord, TuraPPT`), or `None` when the server doesn't say.
pub(crate) fn apps_label(apps: &[String]) -> Option<String> {
    let names: Vec<&str> = turappt_account::APPS.iter().filter(|(id, _)| apps.iter().any(|a| a == id)).map(|(_, name)| *name).collect();
    (!apps.is_empty()).then(|| if names.is_empty() { tl!("none").to_string() } else { names.join(", ") })
}

impl SlideApp {
    /// Whether the organization policy lets the account be used at all.
    pub(crate) fn accounts_allowed(&self) -> bool {
        account::available() && (self.gate.required || self.policy.allows("account.status"))
    }
}

/// Once per frame: requests run on a thread from the first frame, the saved sign-in is tried once,
/// and a change of who is signed in is announced.
pub(crate) fn tick(app: &mut SlideApp, ctx: &egui::Context) {
    if !app.account.background {
        app.account.background = true;
        let repaint = ctx.clone();
        account::set_background(Some(Arc::new(move || repaint.request_repaint())));
    }
    if !app.accounts_allowed() {
        return;
    }
    let Ok(server) = account::server(&app.session) else { return };
    account::restore_once(&server);
    let generation = account::generation();
    if generation == app.account.generation {
        return;
    }
    app.account.generation = generation;
    let now = account::user(&server).map(|u| u.display_name);
    let message = match (&app.account.signed_in, &now) {
        (Some(_), None) => Some(tl!("Signed out").to_string()),
        (None, Some(name)) => Some(crate::i18n::fmt(tl!("Signed in as {name}"), &[("name", name)])),
        _ => None,
    };
    if now.is_none() {
        // What an administrator saw goes with them.
        app.account.admin = AdminFields::default();
        app.account.own = OwnFields::default();
    }
    app.account.signed_in = now;
    if let Some(m) = message {
        app.set_status(m);
    }
}

/// The name and initials of who is signed in: the website's account in the browser version, else
/// the desktop sign-in while accounts are allowed.
fn signed_in_author(app: &SlideApp) -> Option<(String, String)> {
    let (name, initials) = if let Some(u) = &app.browser_account {
        let name = if u.name.trim().is_empty() { u.email.trim() } else { u.name.trim() };
        (name.to_string(), u.initials())
    } else {
        if !app.accounts_allowed() {
            return None;
        }
        let server = account::server(&app.session).ok()?;
        let user = account::user(&server)?;
        (user.display_name.trim().to_string(), user.initials.trim().to_string())
    };
    // As `comment.author` keeps them, so an unchanged account compares equal.
    let name: String = name.chars().take(turappt_engine::MAX_AUTHOR_CHARS).collect();
    let initials: String = initials.chars().take(turappt_engine::MAX_INITIALS_CHARS).collect();
    (!name.is_empty()).then_some((name, initials))
}

/// Once per frame: new comments and replies are signed with the signed-in account's name and
/// initials (`comment.author`), so each person commenting on a file shows under their own name.
/// A name typed in Preferences ([`turappt_engine::Prefs::own_user_name`]) and a name the
/// organization policy locks stay.
pub(crate) fn sync_author(app: &mut SlideApp) {
    if app.session.prefs.own_user_name || app.policy.locks("author") || !app.policy.allows("comment.author") || app.gate_closed() {
        return;
    }
    let Some(who) = signed_in_author(app) else { return };
    let prefs = &app.session.prefs;
    if (prefs.author.as_str(), prefs.initials.as_str()) == (who.0.as_str(), who.1.as_str()) || app.account.author_refused.as_ref() == Some(&who) {
        return;
    }
    if let Err(error) = app.run("comment.author", serde_json::json!({"name": who.0, "initials": who.1})) {
        log::warn!("comment author: {error}");
        app.account.author_refused = Some(who);
    }
}

/// What the title bar's account button asked for.
pub(crate) enum TitleAction {
    /// File › Account.
    Open,
    SignOut,
    /// The browser version's Sign out of the website.
    WebsiteSignOut,
}

/// What the title bar shows of the account, read before the bar is drawn.
pub(crate) enum TitleAccount {
    /// Accounts are off (the browser, or the organization policy).
    Hidden,
    SignIn,
    /// The browser version: who signed in on the website.
    Website {
        name: String,
        email: String,
        initials: String,
    },
    SignedIn {
        name: String,
        email: String,
        initials: String,
        role: Role,
    },
}

impl TitleAccount {
    pub(crate) fn of(app: &SlideApp) -> TitleAccount {
        if let Some(u) = &app.browser_account {
            return TitleAccount::Website { name: u.name.clone(), email: u.email.clone(), initials: u.initials() };
        }
        if !app.accounts_allowed() {
            return TitleAccount::Hidden;
        }
        let server = account::server(&app.session).unwrap_or_default();
        match account::user(&server) {
            Some(u) => TitleAccount::SignedIn { name: u.display_name, email: u.email, initials: u.initials, role: u.role },
            None if app.policy.allows("account.signIn") => TitleAccount::SignIn,
            None => TitleAccount::Hidden,
        }
    }

    /// The account button: Sign in while signed out (File › Account); signed in, the account's
    /// initials, opening a menu with the name, the email, the role, Account settings… and Sign out.
    pub(crate) fn show(&self, ui: &mut egui::Ui) -> Option<TitleAction> {
        match self {
            TitleAccount::Hidden => None,
            TitleAccount::Website { name, email, initials } => {
                let out =
                    Avatar::new(name.clone()).initials(initials.clone()).pressable(true).tooltip(format!("{name} — {}", tl!("Account"))).show(ui);
                let mut action = None;
                Menu::new(tl!("Account")).opened_by(&out.response, Trigger::Click).show(ui, |ui, _| {
                    MenuItem::heading(name.clone()).show(ui);
                    MenuItem::heading(email.clone()).show(ui);
                    Divider::horizontal().show(ui);
                    if MenuItem::new(tl!("Sign out")).show(ui).ran {
                        action = Some(TitleAction::WebsiteSignOut);
                    }
                });
                action
            }
            TitleAccount::SignIn => {
                let out = Button::new(tl!("Sign in")).id_salt("title-sign-in").tooltip(tl!("Sign in to your TuraPPT account")).show(ui);
                out.clicked().then_some(TitleAction::Open)
            }
            TitleAccount::SignedIn { name, email, initials, role } => {
                let letters: String = initials.chars().take(2).collect();
                let out = Avatar::new(name.clone()).initials(letters).pressable(true).tooltip(format!("{name} — {}", tl!("Account"))).show(ui);
                let mut action = None;
                Menu::new(tl!("Account")).opened_by(&out.response, Trigger::Click).show(ui, |ui, _| {
                    MenuItem::heading(name.clone()).show(ui);
                    MenuItem::heading(email.clone()).show(ui);
                    MenuItem::heading(role_label(*role)).show(ui);
                    Divider::horizontal().show(ui);
                    if MenuItem::new(tl!("Account settings…")).show(ui).ran {
                        action = Some(TitleAction::Open);
                    }
                    if MenuItem::new(tl!("Sign out")).show(ui).ran {
                        action = Some(TitleAction::SignOut);
                    }
                });
                action
            }
        }
    }
}

/// Runs what the title bar's account button asked for.
pub(crate) fn act(app: &mut SlideApp, action: TitleAction) {
    match action {
        TitleAction::Open => {
            let _ = app.run("app.backstage", serde_json::json!({"page": "account"}));
        }
        TitleAction::WebsiteSignOut => {
            let _ = app.run("app.browserSignOut", serde_json::json!({}));
        }
        TitleAction::SignOut if app.gate.required => crate::gate::sign_out(app),
        TitleAction::SignOut => {
            app.account.own = OwnFields::default();
            let _ = app.run("account.signOut", serde_json::json!({}));
        }
    }
}
