//! File › Account: Sign in or Create account while signed out; signed in, who it is (name, email,
//! role, apps), the display name, Change password and Sign out; for administrators, Invites and
//! users. Every button runs an `account.*` command through [`SlideApp::run`]; the requests run in
//! the background and the page follows `account::status`. TuraPPT works fully without an account.

use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, BodyCx, Entry, Gap, Props as _, Show as _, ShowContainer as _, WrapWidth};
use craft::ui::display::{Shade, Text};
use craft::ui::form::Field;
use craft::ui::layout_components::{Row, Stack};
use craft::ui::pickers::Select;
use craft::ui::runtime::commands::{ClipItem, ClipboardHandle};
use craft::ui::style::{TypeRole, Variant};
use craft::ui::text::TextField;
use serde_json::{Value, json};
use turappt_account::{AdminUser, Role, User};
use turappt_engine::account;

use super::{SlideApp, Ui};
use crate::account_ui::{AdminFields, OwnFields, SignInFields, apps_label, role_label};

fn subheading(ui: &mut Ui, text: &'static str) {
    Text::new(tl!(text)).role(TypeRole::Heading).show(ui);
}

fn error_line(ui: &mut Ui, text: &str) {
    // Words, not only colour: the line says what is wrong.
    Text::new(text.to_string()).tone(Tone::Bad).show(ui);
}

fn muted(ui: &mut Ui, text: &'static str) {
    Text::new(tl!(text)).shade(Shade::Muted).show(ui);
}

/// The File › Account page.
pub(super) fn account(app: &mut SlideApp, ui: &mut Ui, _cx: &mut BodyCx<'_>) {
    Stack::new().wrap_width(WrapWidth::Column).gap(Gap::Section).show(ui, |ui, _| page(app, ui));
}

/// The browser version: who signed in on the TuraOffice website, and Sign out of it
/// (`app.browserSignOut`). The desktop sign-in isn't used there.
fn website_account(app: &mut SlideApp, ui: &mut Ui, user: &crate::BrowserAccount) {
    subheading(ui, "Signed in");
    Text::new(format!("{} ({})", user.name, user.email)).show(ui);
    muted(ui, "You are signed in on the TuraOffice website.");
    if Button::new(tl!("Sign out")).id_salt("account-website-sign-out").show(ui).clicked() {
        let _ = app.run("app.browserSignOut", json!({}));
    }
}

fn page(app: &mut SlideApp, ui: &mut Ui) {
    if let Some(user) = app.browser_account.clone() {
        website_account(app, ui, &user);
        return;
    }
    if !account::available() {
        muted(ui, "Accounts aren't available in the browser.");
        return;
    }
    if !app.accounts_allowed() {
        Text::new(app.policy_refusal_text()).shade(Shade::Muted).show(ui);
        return;
    }
    let server = match account::server(&app.session) {
        Ok(s) => s,
        Err(e) => {
            error_line(ui, tl!(&e));
            muted(ui, "Fix the account server address in Preferences.");
            return;
        }
    };
    let st = account::status(&server);
    let busy = !st["busy"].is_null();
    Text::new(crate::i18n::fmt(tl!("Account server: {server}"), &[("server", &server)])).shade(Shade::Muted).show(ui);
    if busy {
        Text::new(tl!("Waiting for the account server…")).show(ui);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    if let Some(n) = st["notice"].as_str() {
        Text::new(tl!(n).to_string()).show(ui);
    }
    match account::user(&server) {
        None => {
            app.account.own = OwnFields::default();
            app.account.admin = AdminFields::default();
            signed_out(app, ui, &st, busy);
        }
        Some(user) => {
            // Signed in: the form's password is wiped.
            app.account.form = SignInFields::default();
            if let Some(e) = st["error"].as_str()
                && app.account.admin.pending.is_none()
            {
                error_line(ui, tl!(e));
            }
            signed_in(app, ui, &server, &user, busy);
        }
    }
}

/// Sign in, or with Create account on, a display name, the password twice and, when the server's
/// sign-up is by invite, the invite code.
fn signed_out(app: &mut SlideApp, ui: &mut Ui, st: &Value, busy: bool) {
    let signup = st["signup"].as_str().map(str::to_string);
    let f = &mut app.account.form;
    // A request the form started has ended: its failure goes by the field it is about.
    if f.waiting && !busy {
        f.waiting = false;
        if let Some(e) = st["error"].as_str() {
            if st["errorKind"] == "badInvite" {
                f.invite_error = Some(tl!(e).to_string());
            } else {
                f.error = Some(tl!(e).to_string());
            }
        } else {
            *f = SignInFields::default();
        }
    }
    muted(ui, "You are not signed in. TuraPPT works fully without an account.");
    let mut create = f.create;
    Row::new().gap(Gap::Tight).show(ui, |ui, _| {
        let entries = [Entry::new(false, tl!("Sign in")), Entry::new(true, tl!("Create account"))];
        if let Some(v) = Select::new(tl!("Account action"), Bind::given(create), &entries).id_salt("account-mode").show(ui).value() {
            create = *v;
        }
    });
    if create != f.create {
        f.create = create;
        f.error = None;
        f.invite_error = None;
    }
    let wants_code = f.create && !matches!(signup.as_deref(), Some("open" | "closed"));
    let closed = f.create && signup.as_deref() == Some("closed");
    let mut submitted = false;
    Field::new(tl!("Email")).id_salt("account-email").show(ui, |ui, _| {
        submitted |= TextField::new(tl!("Email"), Bind::bound(&mut f.email)).placeholder("name@example.com").show(ui).submitted;
    });
    if f.create {
        Field::new(tl!("Display name")).id_salt("account-display-name").show(ui, |ui, _| {
            submitted |= TextField::new(tl!("Display name"), Bind::bound(&mut f.display_name)).show(ui).submitted;
        });
    }
    Field::new(tl!("Password")).id_salt("account-password").show(ui, |ui, _| {
        submitted |= TextField::new(tl!("Password"), Bind::bound(&mut *f.password)).masked().show(ui).submitted;
    });
    if f.create {
        Field::new(tl!("Confirm password")).id_salt("account-confirm").show(ui, |ui, _| {
            submitted |= TextField::new(tl!("Confirm password"), Bind::bound(&mut *f.confirm)).masked().show(ui).submitted;
        });
    }
    if wants_code {
        Field::new(tl!("Invite code")).id_salt("account-invite-code").show(ui, |ui, _| {
            submitted |=
                TextField::new(tl!("Invite code"), Bind::bound(&mut *f.invite_code)).placeholder("TURA-XXXX-XXXX-XXXX-XXXX").show(ui).submitted;
        });
        muted(ui, "New accounts on this server need an invite code from its administrator.");
        if let Some(e) = &f.invite_error {
            error_line(ui, e);
        }
    }
    if closed {
        muted(ui, "This account server isn't accepting new accounts. Ask its administrator.");
    }
    let action = match (busy, f.create) {
        (true, true) => tl!("Creating account…"),
        (true, false) => tl!("Signing in…"),
        (false, true) => tl!("Create account"),
        (false, false) => tl!("Sign in"),
    };
    let pressed = Button::new(action).id_salt("account-submit").variant(Variant::PRIMARY).enabled(!busy && !closed).show(ui).clicked();
    if let Some(e) = &f.error {
        error_line(ui, e);
    } else if !f.waiting
        && let Some(e) = st["error"].as_str()
    {
        // A failure no form request caused (a saved sign-in the server refused).
        error_line(ui, tl!(e));
    }
    // Ask the server once whether new accounts need a code.
    let ask_signup = f.create && signup.is_none() && !f.asked_signup && !busy;
    if ask_signup {
        f.asked_signup = true;
    }
    let request = if (pressed || submitted) && !busy && !closed { submit(f, signup.as_deref()) } else { None };
    if ask_signup {
        let _ = app.run("account.signup", json!({}));
    }
    if let Some((command, params)) = request {
        app.account.form.waiting = true;
        if let Err(e) = app.run(command, params) {
            let bad_invite = account::status(&account::server(&app.session).unwrap_or_default())["errorKind"] == "badInvite";
            let f = &mut app.account.form;
            f.waiting = false;
            if bad_invite {
                f.invite_error = Some(tl!(&e).to_string());
            } else {
                f.error = Some(tl!(&e).to_string());
            }
        }
    }
}

/// The command the form asks for, after the checks the server would make; `None` with the error
/// shown when a field is wrong.
fn submit(f: &mut SignInFields, signup: Option<&str>) -> Option<(&'static str, Value)> {
    let check = |r: Result<(), turappt_account::Error>| r.err().map(|e| tl!(&e.to_string()).to_string());
    f.error = None;
    f.invite_error = None;
    f.error = check(turappt_account::check_email(&f.email));
    if f.error.is_none() && f.password.is_empty() {
        f.error = Some(tl!("Enter your password.").to_string());
    }
    if f.error.is_none() && f.create {
        f.error = check(turappt_account::check_display_name(&f.display_name))
            .or_else(|| check(turappt_account::check_new_password(&f.password)))
            .or_else(|| (*f.password != *f.confirm).then(|| tl!("The passwords don't match.").to_string()));
        if f.error.is_none() && signup == Some("invite") && f.invite_code.trim().is_empty() {
            f.invite_error = Some(tl!("Enter the invite code you were sent.").to_string());
        }
    }
    if f.error.is_some() || f.invite_error.is_some() {
        return None;
    }
    if f.create {
        let mut p = json!({"email": f.email.trim(), "password": f.password.as_str(), "displayName": f.display_name.trim()});
        if !matches!(signup, Some("open" | "closed")) && !f.invite_code.trim().is_empty() {
            p["inviteCode"] = json!(f.invite_code.trim());
        }
        Some(("account.register", p))
    } else {
        Some(("account.signIn", json!({"email": f.email.trim(), "password": f.password.as_str()})))
    }
}

fn signed_in(app: &mut SlideApp, ui: &mut Ui, server: &str, user: &User, busy: bool) {
    subheading(ui, "Signed in");
    Text::new(format!("{} ({})", user.display_name, user.email)).show(ui);
    Text::new(crate::i18n::fmt(tl!("Role: {role}"), &[("role", role_label(user.role))])).show(ui);
    if let Some(apps) = apps_label(&user.apps) {
        Text::new(crate::i18n::fmt(tl!("Apps: {apps}"), &[("apps", &apps)])).show(ui);
    }

    let own = &mut app.account.own;
    let name = own.display_name.get_or_insert_with(|| user.display_name.clone());
    let mut save_name = false;
    Row::new().gap(Gap::Tight).show(ui, |ui, _| {
        Field::new(tl!("Display name")).id_salt("account-own-name").show(ui, |ui, _| {
            save_name |= TextField::new(tl!("Display name"), Bind::bound(name)).show(ui).submitted;
        });
    });
    let name = name.trim().to_string();
    let changed = name != user.display_name;
    save_name |= Button::new(tl!("Save name")).id_salt("account-save-name").enabled(!busy && changed).show(ui).clicked();
    if save_name && !busy && changed {
        let r = app.run("account.update", json!({"displayName": name}));
        app.account.own.error = r.err();
    }

    subheading(ui, "Change password");
    let own = &mut app.account.own;
    Field::new(tl!("Current password")).id_salt("account-old-password").show(ui, |ui, _| {
        TextField::new(tl!("Current password"), Bind::bound(&mut *own.old_password)).masked().show(ui);
    });
    Field::new(tl!("New password")).id_salt("account-new-password").show(ui, |ui, _| {
        TextField::new(tl!("New password"), Bind::bound(&mut *own.new_password)).masked().show(ui);
    });
    Field::new(tl!("Confirm new password")).id_salt("account-confirm-new").show(ui, |ui, _| {
        TextField::new(tl!("Confirm new password"), Bind::bound(&mut *own.confirm)).masked().show(ui);
    });
    if let Some(e) = &own.error {
        error_line(ui, e);
    }
    let ready = !own.old_password.is_empty() && !own.new_password.is_empty();
    if Button::new(tl!("Change password")).id_salt("account-change-password").enabled(!busy && ready).show(ui).clicked() {
        let own = &mut app.account.own;
        if *own.new_password != *own.confirm {
            own.error = Some(tl!("The passwords don't match.").to_string());
        } else {
            let params = json!({"oldPassword": own.old_password.as_str(), "newPassword": own.new_password.as_str()});
            own.old_password.clear();
            own.new_password.clear();
            own.confirm.clear();
            let r = app.run("account.changePassword", params);
            app.account.own.error = r.err();
        }
    }

    if user.is_admin {
        admin_section(app, ui, server, busy, user);
    } else {
        // Someone else signed in here since: nothing of an administrator's stays.
        app.account.admin = AdminFields::default();
    }

    subheading(ui, "Sign out");
    if app.gate.required {
        muted(ui, "Signing out closes your presentations (you are asked to save changes first) and returns to the sign-in page.");
    } else {
        muted(ui, "Signing out ends this session on the server and forgets it on this computer. Your presentations stay as they are.");
    }
    if Button::new(tl!("Sign out")).id_salt("account-sign-out").enabled(!busy).show(ui).clicked() {
        if app.gate.required {
            crate::gate::sign_out(app);
        } else {
            app.account.own = OwnFields::default();
            let _ = app.run("account.signOut", json!({}));
        }
    }
}

/// Runs an admin command for the section, to announce when it ends.
fn admin_run(app: &mut SlideApp, what: &'static str, command: &str, params: Value) {
    match app.run(command, params) {
        Ok(r) => {
            app.account.admin.error = None;
            // Done at once (no background thread): the code came in the result.
            if let Some(code) = r.get("code").and_then(Value::as_str) {
                app.account.admin.fresh_code = Some(zeroize::Zeroizing::new(code.to_string()));
            }
            if r.get("started").is_some() {
                app.account.admin.pending = Some(what);
            } else {
                app.set_status(done_message(what));
            }
        }
        Err(e) => app.account.admin.error = Some(e),
    }
}

fn done_message(what: &str) -> &'static str {
    match what {
        "create" => tl!("Invite created. Copy the code now: it won't be shown again."),
        "revoke" => tl!("Invite revoked"),
        "disable" => tl!("Account disabled and signed out"),
        "enable" => tl!("Account enabled"),
        "apps" => tl!("Apps changed"),
        "role" => tl!("Role changed"),
        _ => "",
    }
}

/// A date as the account server gave it (Unix seconds), as `2026-12-19`.
fn day(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0).map_or_else(String::new, |d| d.format("%Y-%m-%d").to_string())
}

fn invite_status(status: &str) -> String {
    match status {
        "active" => tl!("Active"),
        "used" => tl!("Used up"),
        "expired" => tl!("Expired"),
        "revoked" => tl!("Revoked"),
        other => other,
    }
    .to_string()
}

/// File › Account › Invites and users: administrators make invite codes, revoke them, disable or
/// enable accounts and pick the apps each may use; a superadmin also picks each account's role.
fn admin_section(app: &mut SlideApp, ui: &mut Ui, server: &str, busy: bool, me: &User) {
    subheading(ui, "Invites and users");
    muted(ui, "New accounts on this server may need an invite code. Make one for each person, or one for several, and send it to them.");
    // What a request this section started came to.
    if let Some(what) = app.account.admin.pending
        && !busy
    {
        app.account.admin.pending = None;
        let st = account::status(server);
        if let Some(e) = st["error"].as_str() {
            app.account.admin.error = Some(tl!(e).to_string());
        } else {
            if what == "create"
                && let Some(code) = account::take_fresh_code()
            {
                app.account.admin.fresh_code = Some(code);
            }
            app.set_status(done_message(what));
        }
    }
    // The lists, once each when the section first shows (one request at a time).
    if !busy {
        let fields = &mut app.account.admin;
        if !fields.asked_invites {
            fields.asked_invites = true;
            let _ = app.run("account.invites.list", json!({}));
        } else if !fields.asked_users {
            fields.asked_users = true;
            let _ = app.run("account.users.list", json!({}));
        }
    }

    subheading(ui, "Create an invite");
    let fields = &mut app.account.admin;
    Field::new(tl!("Uses")).id_salt("account-invite-uses").show(ui, |ui, _| {
        TextField::new(tl!("Uses"), Bind::bound(&mut fields.uses)).show(ui);
    });
    Field::new(tl!("Expires after (days)")).id_salt("account-invite-days").show(ui, |ui, _| {
        TextField::new(tl!("Expires after (days)"), Bind::bound(&mut fields.days)).placeholder(tl!("never")).show(ui);
    });
    Field::new(tl!("Label")).id_salt("account-invite-label").show(ui, |ui, _| {
        TextField::new(tl!("Label"), Bind::bound(&mut fields.label)).placeholder(tl!("Who the invite is for")).show(ui);
    });
    if Button::new(tl!("Create invite")).id_salt("account-invite-create").enabled(!busy).show(ui).clicked() {
        let fields = &app.account.admin;
        let uses = fields.uses.trim().parse::<i64>().ok().filter(|u| (1..=1000).contains(u));
        let days = match fields.days.trim() {
            "" => Some(None),
            d => d.parse::<i64>().ok().filter(|d| (1..=365).contains(d)).map(Some),
        };
        match (uses, days) {
            (Some(uses), Some(days)) => {
                let params = json!({"uses": uses, "expiresDays": days, "label": fields.label.trim()});
                app.account.admin.fresh_code = None;
                admin_run(app, "create", "account.invites.create", params);
            }
            (None, _) => app.account.admin.error = Some(tl!("Uses must be a whole number from 1 to 1000.").to_string()),
            (_, None) => app.account.admin.error = Some(tl!("Expires after must be a whole number of days from 1 to 365, or empty.").to_string()),
        }
    }
    if let Some(code) = app.account.admin.fresh_code.as_ref().map(|c| c.to_string()) {
        Text::new(crate::i18n::fmt(tl!("New invite code: {code}"), &[("code", &code)])).role(TypeRole::Heading).show(ui);
        muted(ui, "This code won't be shown again. Copy it now and send it to the person you're inviting.");
        Row::new().gap(Gap::Tight).show(ui, |ui, _| {
            if Button::new(tl!("Copy code")).id_salt("account-invite-copy").show(ui).clicked() {
                match ClipboardHandle::of(ui.ctx()).offer(&[ClipItem::Text(code.as_str().into())]) {
                    Ok(_) => app.set_status(tl!("Invite code copied")),
                    Err(reason) => app.set_status(reason.to_string()),
                }
            }
            if Button::new(tl!("Done")).id_salt("account-invite-done").show(ui).clicked() {
                app.account.admin.fresh_code = None;
            }
        });
    }
    if let Some(e) = &app.account.admin.error {
        error_line(ui, e);
    }

    subheading(ui, "Invites");
    match account::invites(server) {
        None => muted(ui, "Loading the invites…"),
        Some(list) if list.is_empty() => muted(ui, "No invites yet."),
        Some(list) => {
            for i in &list {
                let name = if i.label.is_empty() { tl!("(no label)").to_string() } else { i.label.clone() };
                let expires =
                    i.expires_at.map_or_else(|| tl!("never expires").to_string(), |e| crate::i18n::fmt(tl!("expires {date}"), &[("date", &day(e))]));
                let line = crate::i18n::fmt(
                    tl!("Invite {id}: {label}, {uses} of {max} used, {expires}, {status}"),
                    &[
                        ("id", &i.id.to_string()),
                        ("label", &name),
                        ("uses", &i.uses.to_string()),
                        ("max", &i.max_uses.to_string()),
                        ("expires", &expires),
                        ("status", &invite_status(&i.status)),
                    ],
                );
                let revoke = Row::new()
                    .gap(Gap::Section)
                    .show(ui, |ui, _| {
                        Text::new(line.clone()).show(ui);
                        Button::new(tl!("Revoke"))
                            .id_salt(("account-invite-revoke", i.id))
                            .description(line.clone())
                            .enabled(!busy && i.status == "active")
                            .show(ui)
                            .clicked()
                    })
                    .inner
                    .unwrap_or(false);
                if revoke {
                    admin_run(app, "revoke", "account.invites.revoke", json!({"id": i.id}));
                }
            }
        }
    }

    subheading(ui, "Users");
    match account::users(server) {
        None => muted(ui, "Loading the users…"),
        Some(list) => {
            for u in &list {
                if let Some((what, command, params)) = user_row(ui, me, u, busy) {
                    admin_run(app, what, command, params);
                }
            }
        }
    }
    if Button::new(tl!("Refresh lists")).id_salt("account-admin-refresh").enabled(!busy).show(ui).clicked() {
        let fields = &mut app.account.admin;
        fields.asked_invites = false;
        fields.asked_users = false;
    }
}

/// One account in the list: who, the role (a picker for a superadmin), its apps (check boxes the
/// signed-in administrator may change) and Disable or Enable. Returns the command a change asks for.
fn user_row(ui: &mut Ui, me: &User, u: &AdminUser, busy: bool) -> Option<(&'static str, &'static str, Value)> {
    let state = if u.disabled { tl!("disabled") } else { tl!("active") };
    let line = crate::i18n::fmt(
        tl!("{name} ({email}), {state}, since {date}"),
        &[("name", &u.display_name), ("email", &u.email), ("state", state), ("date", &day(u.created_at))],
    );
    let manage = account::may_manage(me, u) && u.id != me.id;
    let mut asked = None;
    Row::new().gap(Gap::Section).wrap(true).show(ui, |ui, _| {
        Text::new(line.clone()).show(ui);
        if u.id == me.id {
            Text::new(tl!("(you)")).shade(Shade::Muted).show(ui);
        }
        if me.role == Role::Superadmin {
            let entries: Vec<Entry<&'static str>> = Role::ALL.iter().map(|r| Entry::new(r.name(), role_label(*r))).collect();
            let picked = Select::new(crate::i18n::fmt(tl!("Role of {name}"), &[("name", &u.display_name)]), Bind::given(u.role.name()), &entries)
                .id_salt(("account-user-role", u.id))
                .enabled(!busy)
                .show(ui)
                .value()
                .copied();
            if let Some(role) = picked.filter(|r| *r != u.role.name()) {
                asked = Some(("role", "account.users.role", json!({"id": u.id, "role": role})));
            }
        } else {
            Text::new(role_label(u.role)).show(ui);
        }
        for (id, name) in turappt_account::APPS {
            let had = u.apps.iter().any(|a| a == id);
            let mut on = had;
            Checkbox::new(Bind::bound(&mut on))
                .label(name)
                .description(crate::i18n::fmt(tl!("{app} for {name}"), &[("app", name), ("name", &u.display_name)]))
                .id_salt(("account-user-app", u.id, id))
                .enabled(!busy && manage)
                .show(ui);
            if on != had {
                let mut apps: Vec<&str> = u.apps.iter().map(String::as_str).filter(|a| *a != id).collect();
                if on {
                    apps.push(id);
                }
                asked = Some(("apps", "account.users.apps", json!({"id": u.id, "apps": apps})));
            }
        }
        if manage {
            let (word, what, command) =
                if u.disabled { (tl!("Enable"), "enable", "account.users.enable") } else { (tl!("Disable"), "disable", "account.users.disable") };
            // One id for both words, so the focus stays on the button when it flips.
            if Button::new(word).id_salt(("account-user-toggle", u.id)).description(line.clone()).enabled(!busy).show(ui).clicked() {
                asked = Some((what, command, json!({"id": u.id})));
            }
        }
    });
    asked
}
