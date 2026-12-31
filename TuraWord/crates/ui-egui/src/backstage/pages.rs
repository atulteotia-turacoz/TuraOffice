//! The File pages with a form or a list of their own: Info, Save As, Export (and Print) and Recover.

use craft::i18n::Direction;
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Gap, LeastWidth, Props as _, Show as _, ShowContainer as _, Sizing, clicked};
use craft::ui::display::Text;
use craft::ui::form::{Field, FieldGroup};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::text::TextField;
use egui::Ui;
use serde_json::json;

use super::{error_line, heading, label, subheading};
use crate::WordApp;

/// Recovery is a separate copy. Leaving this page never discards it.
pub(super) fn recovery(ui: &mut Ui, app: &mut WordApp) {
    heading(ui, "Recover documents");
    let _ = Text::new(label("Restore opens an unsaved copy. Your original file stays unchanged.")).show(ui);
    if app.session.password.is_some() {
        let _ = Text::new(label("Recovery is disabled while this document has a password.")).show(ui);
    }
    if let Some(error) = app.session.recovery_error() {
        error_line(ui, error);
    }
    if !app.session.recovery_ready() {
        let _ = Text::new(label("Local recovery is unavailable or still loading.")).show(ui);
    }
    let documents = app.session.recovery_documents();
    if documents.is_empty() && app.session.recovery_ready() {
        let _ = Text::new(label("No recovery copies.")).show(ui);
    }
    let busy = app.session.recovery_busy();
    for (at, doc) in documents.iter().enumerate() {
        let _ = Row::new().gap(Gap::Section).show(ui, |ui, _| {
            let _ = Text::new(doc.name.clone()).show(ui);
            let _ = Text::new(doc.saved_at.clone()).show(ui);
            if clicked(&Button::new(label("Restore")).id_salt(("restore", at)).enabled(!busy).show(ui)) {
                let _ = app.run("file.recover", json!({"restore": doc.id}));
            }
            if clicked(&Button::new(label("Discard…")).id_salt(("discard", at)).enabled(!busy).show(ui)) {
                let _ = app.run("ui.recoveryDiscard", json!({"id": doc.id}));
            }
        });
    }
    let _ = Row::new().gap(Gap::Tight).show(ui, |ui, _| {
        if clicked(&Button::new(label("Continue without restoring")).id_salt("recover-continue").show(ui)) {
            let _ = app.run("ui.backstage", json!({"value": false}));
            app.canvas.focus_page_after_pass();
        }
        if clicked(&Button::new(label("Refresh")).id_salt("recover-refresh").enabled(!busy && app.session.recovery_ready()).show(ui)) {
            let _ = app.run("file.recover", json!({"refresh": true}));
        }
    });
}

/// Save As: Browse… asks where to save. It has no recent-documents list: clicking one of those
/// opens it, which is not what Save As is for.
pub(super) fn save_as(ui: &mut Ui, app: &mut WordApp) {
    heading(ui, "Save As");
    if let Some(error) = app.backstage_state.save_as_error.clone() {
        error_line(ui, &error);
    }
    if clicked(&Button::new(label("Browse…")).id_salt("save-as-browse").show(ui)) {
        app.save_as_dialog();
    }
    // Linux and the BSDs (#3535): TuraWord's own browser when the system dialog doesn't appear.
    #[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
    if clicked(&Button::new(label("Browse in TuraWord…")).id_salt("save-as-browse-own").show(ui)) {
        let _ = app.run("ui.fileBrowser", json!({"purpose": "save"}));
    }
    // A Word template in the user templates folder, which File › New lists under Personal (#2852).
    if clicked(
        &Button::new(label("Save as Word Template…"))
            .id_salt("save-as-template")
            .tooltip(tl!("Saves a .dotx template in your templates folder. It shows up in File › New under Personal.").to_owned())
            .show(ui),
    ) {
        let _ = app.run("ui.saveAsTemplate", json!({}));
    }
    // Template managers: the organisation's library on the TuraOffice server.
    if turaword_engine::cmd::org_templates::library(&app.session).is_some_and(|l| l.can_manage)
        && clicked(
            &Button::new(label("Publish to organisation templates…"))
                .id_salt("save-as-publish-template")
                .tooltip(tl!("Uploads this document as a template everyone in your organisation can start from in File › New.").to_owned())
                .show(ui),
        )
    {
        let _ = crate::dialogs::open(app, crate::dialogs::template_forms::PUBLISH, &json!({}));
    }
}

/// Info: the document's properties beside its statistics.
pub(super) fn info(ui: &mut Ui, app: &mut WordApp) {
    heading(ui, "Info");
    let info = app.session.run("file.info", &json!({})).unwrap_or_default();
    // The row starts at the reading start, so Properties are at the right in a mirrored interface.
    // Two equal columns across the page, as production's `ui.columns(2)`.
    let _ = Row::new().fill_width().gap(Gap::Section).show(ui, |ui, _| {
        // Protect Document stands a section apart from the properties above it (production's 18 pt).
        let _ = Stack::new().fill_width().gap(Gap::Section).show(ui, |ui, _| {
            let _ = Stack::new().fill_width().gap(Gap::Tight).show(ui, |ui, _| properties(ui, app, &info));
            let _ = Stack::new().fill_width().gap(Gap::Tight).show(ui, |ui, _| protect(ui, app, &info));
        });
        let _ = Stack::new().fill_width().gap(Gap::Tight).show(ui, |ui, _| {
            statistics(ui, &info);
            super::server::versions(ui, app);
        });
    });
}

/// The editable properties and the password controls.
fn properties(ui: &mut Ui, app: &mut WordApp, _info: &serde_json::Value) {
    subheading(ui, "Properties");
    // The fields edit a copy of the document's properties that is read afresh every pass, so each
    // change goes into the document as it is typed (#260): waiting for the field to lose focus
    // dropped the keystrokes, and leaving File with Escape never loses it at all. The keystrokes
    // of one visit to a field are a single undo step.
    let mut props = app.session.doc.core.clone();
    let mut edited = false;
    // A typing visit to a field is one gesture: its `Begin` starts an undo step and the updates
    // after it join that step. A value that arrives whole (`Set`) is a step of its own.
    let mut join = false;
    // PLAN: the `info_editing` field of `WordApp`/`WindowUi` (lib.rs, window_ui.rs, app.rs; app-hub) is unused now and goes.
    // Each field shows its name beside it, the names in one column so the fields line up (production's two-column table).
    let _ = FieldGroup::new(label("Properties")).show(ui, |ui, _| {
        for (name, value) in [
            ("Title", &mut props.title),
            ("Subject", &mut props.subject),
            ("Author", &mut props.creator),
            ("Keywords", &mut props.keywords),
            ("Category", &mut props.category),
        ] {
            let _ = Field::new(label(name)).show(ui, |ui, _| {
                let out = TextField::new(label(name), Bind::bound(&mut *value)).id_salt(("info-prop", name)).show(ui);
                if out.value().is_some() {
                    edited = true;
                    join = !out.events.began() && out.events.ended().is_none();
                }
            });
        }
    });
    if edited {
        if join {
            app.session.join_next_undo();
        }
        let _ = app.run(
            "file.properties",
            json!({"title": props.title, "subject": props.subject, "author": props.creator, "keywords": props.keywords, "category": props.category}),
        );
    }
    // Advanced Properties › Custom (#2982): view and edit the document's custom properties.
    if clicked(
        &Button::new(label("Advanced Properties…"))
            .id_salt("info-advanced")
            // Across the column, as production's button in its justified column.
            .sizing(Sizing::FillWidth)
            .tooltip(tl!("View and edit the document's custom properties.").to_owned())
            .show(ui),
    ) {
        let _ = app.run("ui.dialog", json!({"name": "customProperties"}));
    }
}

/// Protect Document › Encrypt with Password (#55): whether a password guards the document, and the buttons that set
/// or remove it.
fn protect(ui: &mut Ui, app: &mut WordApp, info: &serde_json::Value) {
    subheading(ui, "Protect Document");
    let encrypted = info.get("encrypted").and_then(|v| v.as_bool()).unwrap_or(false);
    let _ = Text::new(if encrypted {
        label("A password is required to open this document.")
    } else {
        label("Anyone can open this document. Encrypt it with a password to keep it private.")
    })
    .show(ui);
    let _ = Row::new().gap(Gap::Tight).show(ui, |ui, _| {
        let name = if encrypted { label("Change Password…") } else { label("Encrypt with Password…") };
        if clicked(&Button::new(name).id_salt("info-encrypt").show(ui)) {
            let _ = app.run("file.encrypt", json!({}));
        }
        if encrypted && clicked(&Button::new(label("Remove Password")).id_salt("info-unencrypt").show(ui)) {
            let _ = app.run("file.encrypt", json!({"password": null}));
        }
    });
}

/// The document's counts and its location.
fn statistics(ui: &mut Ui, info: &serde_json::Value) {
    subheading(ui, "Statistics");
    for (name, key) in [("Pages", "pages"), ("Words", "words"), ("Paragraphs", "paragraphs"), ("Sections", "sections"), ("Comments", "comments")] {
        let _ = Text::new(format!("{}: {}", tl!(name), info.get(key).map(|v| v.to_string()).unwrap_or_default())).show(ui);
    }
    let path = info.get("path").and_then(|v| v.as_str()).unwrap_or(tl!("Not saved yet"));
    // A path reads left to right whatever its folders are called, so it is set apart from the words
    // around it; a left-to-right interface gets it unchanged.
    let direction = if crate::i18n::current().rtl() { Direction::Rtl } else { Direction::Ltr };
    let shown = craft::i18n::path(path, direction);
    let _ = Text::new(tl!("Location: {path}").replace("{path}", &shown)).show(ui);
}

/// Export, and the Print page that shares its function: formats to save a copy in, or the print
/// settings with their preview.
pub(super) fn export(ui: &mut Ui, app: &mut WordApp) {
    if app.ui.backstage_page == "print" {
        heading(ui, "Print");
        // Print Markup (a print setting, as in Word): the comments beside each page.
        let mut markup = app.session.prefs.print_markup;
        let out = Checkbox::new(Bind::bound(&mut markup))
            .label(label("Print Markup"))
            .tooltip(
                tl!("Comments beside each page and tracked changes in PDFs, prints and images; a comment list at the end of web pages, Markdown and text.")
                    .to_owned(),
            )
            .show(ui);
        if out.value().is_some() {
            let _ = app.run("file.printMarkup", json!({"value": markup}));
        }
        crate::print_page::show(app, ui);
        return;
    }
    heading(ui, "Export");
    let _ = Text::new(label("Save a copy in another format. Printing goes through a PDF you can print from any viewer.")).show(ui);
    // The Print page's settings column: the format buttons fill it, not the page (as production's 320 pt rows).
    // The row keeps the page's width from reaching the column, so the column is as wide as its least width.
    let _ = Row::new().show(ui, |ui, _| {
        let _ = Stack::new().least_width(LeastWidth::Dialog).gap(Gap::Stack).show(ui, |ui, _| crate::print_page::export_formats(app, ui));
    });
}

/// File › Share: the document on the TuraOffice server with the people who may open it, a copy to
/// send, or editing together with others on a co-authoring server.
pub(super) fn share(ui: &mut Ui, app: &mut WordApp) {
    heading(ui, "Share");
    super::server::share(ui, app);
    subheading(ui, "Send a copy");
    let _ = Text::new(label("Save or export a copy (a Word document, a PDF) and send it.")).show(ui);
    if clicked(&Button::new(label("Export a copy…")).id_salt("share-export").show(ui)) {
        app.ui.backstage_page = "export".into();
    }
    subheading(ui, "Co-author on a server");
    let _ = Text::new(label(
        "Edit this document at the same time as other people, through a co-authoring server your team runs. Paragraphs are merged whole: when two people change the same paragraph at once, the later change wins and the other is told.",
    ))
    .show(ui);
    let st = app.session.coauthor_status();
    let _ = Text::new(crate::dialogs::coauthor::status_words(&st)).show(ui);
    if clicked(&Button::new(label("Co-author on a Server…")).id_salt("share-coauthor").show(ui)) {
        let _ = crate::dialogs::open(app, "coauthor", &json!({}));
    }
    if app.session.coauthor_on() && clicked(&Button::new(label("Disconnect")).id_salt("share-disconnect").show(ui)) {
        let _ = app.run("share.coauthorDisconnect", json!({}));
    }
}

/// File › Account in the browser version: who signed in on the TuraOffice website, and Sign out of
/// it (`ui.browserSignOut`). The desktop sign-in isn't used there.
fn website_account(ui: &mut Ui, app: &mut WordApp, user: &crate::BrowserAccount) {
    subheading(ui, "Signed in");
    let _ = Text::new(format!("{} ({})", user.name, user.email)).show(ui);
    let _ = Text::new(label("You are signed in on the TuraOffice website.")).show(ui);
    if clicked(&Button::new(label("Sign out")).id_salt("account-website-sign-out").show(ui)) {
        let _ = app.run("ui.browserSignOut", json!({}));
    }
}

/// File › Account: who is signed in, the display name, Change password and Sign out; or Sign in
/// and Create account while signed out. Every button runs an `account.*` command.
pub(super) fn account(ui: &mut Ui, app: &mut WordApp) {
    heading(ui, "Account");
    if let Some(user) = app.browser_account.clone() {
        website_account(ui, app, &user);
        return;
    }
    let server = match turaword_engine::account::server(&app.session) {
        Ok(s) => s,
        Err(e) => {
            error_line(ui, tl!(&e));
            return;
        }
    };
    let st = turaword_engine::account::status(&server);
    let busy = !st["busy"].is_null();
    let _ = Text::new(crate::i18n::fmt(tl!("Account server: {server}"), &[("server", &server)])).show(ui);
    if busy {
        let _ = Text::new(label("Waiting for the account server…")).show(ui);
    }
    if let Some(e) = st["error"].as_str() {
        error_line(ui, tl!(e));
    }
    if let Some(n) = st["notice"].as_str() {
        let _ = Text::new(tl!(n).to_string()).show(ui);
    }
    let Some(user) = turaword_engine::account::user(&server) else {
        if app.sign_in.required {
            // Open without a user only while working offline (the server can't say who it is now).
            let email = turaword_engine::account::session_email(&server).unwrap_or_default();
            let _ =
                Text::new(crate::i18n::fmt(tl!("Working offline as {email}. Connect to the internet to manage your account."), &[("email", &email)]))
                    .show(ui);
            return;
        }
        let _ = Text::new(label(
            "You are not signed in. TuraWord works fully without an account; signing in puts your account's name on comments and tracked changes.",
        ))
        .show(ui);
        let _ = Row::new().gap(Gap::Section).show(ui, |ui, _| {
            if clicked(&Button::new(label("Sign in…")).id_salt("account-sign-in").enabled(!busy).show(ui)) {
                let _ = crate::dialogs::open(app, "signIn", &json!({}));
            }
            if clicked(&Button::new(label("Create account…")).id_salt("account-create").enabled(!busy).show(ui)) {
                let _ = crate::dialogs::open(app, "signIn", &json!({"create": true}));
            }
        });
        return;
    };
    subheading(ui, "Signed in");
    let _ = Text::new(format!("{} ({})", user.display_name, user.email)).show(ui);
    let fields = &mut app.backstage_state.account;
    let name = fields.display_name.get_or_insert_with(|| user.display_name.clone());
    let mut save_name = false;
    let _ = Field::new(label("Display name:")).show(ui, |ui, _| {
        save_name |= TextField::new(label("Display name:"), Bind::bound(name)).show(ui).submitted;
    });
    let name = name.trim().to_string();
    let changed = name != user.display_name;
    save_name |= clicked(&Button::new(label("Save name")).id_salt("account-save-name").enabled(!busy && changed).show(ui));
    if save_name && !busy && changed {
        let r = app.run("account.update", json!({"displayName": name}));
        app.backstage_state.account.error = r.err();
    }
    subheading(ui, "Change password");
    let fields = &mut app.backstage_state.account;
    let _ = Field::new(label("Current password:")).show(ui, |ui, _| {
        TextField::new(label("Current password:"), Bind::bound(&mut fields.old_password)).masked().show(ui);
    });
    let _ = Field::new(label("New password:")).show(ui, |ui, _| {
        TextField::new(label("New password:"), Bind::bound(&mut fields.new_password)).masked().show(ui);
    });
    let _ = Field::new(label("Confirm new password:")).show(ui, |ui, _| {
        TextField::new(label("Confirm new password:"), Bind::bound(&mut fields.confirm)).masked().show(ui);
    });
    if let Some(e) = &fields.error {
        error_line(ui, e);
    }
    let ready = !fields.old_password.is_empty() && !fields.new_password.is_empty();
    if clicked(&Button::new(label("Change password")).id_salt("account-change-password").enabled(!busy && ready).show(ui)) {
        let fields = &mut app.backstage_state.account;
        if fields.new_password != fields.confirm {
            fields.error = Some(tl!("The passwords don't match.").to_string());
        } else {
            let params = json!({"oldPassword": fields.old_password, "newPassword": fields.new_password});
            fields.old_password.clear();
            fields.new_password.clear();
            fields.confirm.clear();
            let r = app.run("account.changePassword", params);
            app.backstage_state.account.error = r.err();
        }
    }
    if user.is_admin {
        admin_section(ui, app, &server, busy, user.id);
    } else {
        // Someone else signed in here since: nothing of an administrator's stays.
        app.backstage_state.account.admin = super::AdminFields::default();
    }
    subheading(ui, "Sign out");
    let _ =
        Text::new(label("Signing out ends this session on the server and forgets it on this computer. Your documents stay as they are.")).show(ui);
    if clicked(&Button::new(label("Sign out")).id_salt("account-sign-out").enabled(!busy).show(ui)) {
        app.backstage_state.account = super::AccountFields::default();
        let _ = app.run("account.signOut", json!({}));
    }
}

/// Gives `out` the focus when the section asked for it by `id`.
fn take_focus(app: &mut WordApp, id: &'static str, out: &egui::Response) {
    if app.backstage_state.account.admin.focus == Some(id) {
        app.backstage_state.account.admin.focus = None;
        out.request_focus();
    }
}

/// Runs an admin command for the section, to announce when it ends.
fn admin_run(app: &mut WordApp, what: &'static str, command: &str, params: serde_json::Value) {
    match app.run(command, params) {
        Ok(r) => {
            app.backstage_state.account.admin.pending = Some(what);
            app.backstage_state.account.admin.error = None;
            // Done at once (no background thread): the code came in the result.
            if let Some(code) = r.get("code").and_then(serde_json::Value::as_str) {
                app.backstage_state.account.admin.fresh_code = Some(code.to_string());
            }
        }
        Err(e) => app.backstage_state.account.admin.error = Some(e),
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

/// File › Account › Invites and users: administrators make invite codes, revoke them, and disable
/// or enable accounts. Every button runs an `account.invites.*` or `account.users.*` command; a
/// result that arrives later is announced.
fn admin_section(ui: &mut Ui, app: &mut WordApp, server: &str, busy: bool, me: i64) {
    use turaword_engine::account;
    subheading(ui, "Invites and users");
    let _ = Text::new(label(
        "New accounts on this server need an invite code. Make one for each person (or one for several), send it to them, and they enter it in Create account.",
    ))
    .show(ui);
    // What a request this section started came to.
    if let Some(what) = app.backstage_state.account.admin.pending
        && !busy
    {
        app.backstage_state.account.admin.pending = None;
        let st = account::status(server);
        let message = if let Some(e) = st["error"].as_str() {
            app.backstage_state.account.admin.error = Some(tl!(e).to_string());
            tl!(e).to_string()
        } else {
            match what {
                "create" => {
                    if let Some(code) = account::take_fresh_code() {
                        app.backstage_state.account.admin.fresh_code = Some(code.to_string());
                    }
                    app.backstage_state.account.admin.focus = Some("account-invite-copy");
                    tl!("Invite created. Copy the code now: it won't be shown again.").to_string()
                }
                "revoke" => {
                    app.backstage_state.account.admin.focus = Some("account-admin-refresh");
                    tl!("Invite revoked").to_string()
                }
                "disable" => tl!("Account disabled and signed out").to_string(),
                "enable" => tl!("Account enabled").to_string(),
                _ => String::new(),
            }
        };
        if !message.is_empty() {
            crate::announce::say(app, message, ui.ctx());
        }
    }
    // The lists, once each when the section first shows (one request at a time).
    if !busy {
        let fields = &mut app.backstage_state.account.admin;
        if !fields.asked_invites {
            fields.asked_invites = true;
            let _ = app.run("account.invites.list", json!({}));
        } else if !fields.asked_users {
            fields.asked_users = true;
            let _ = app.run("account.users.list", json!({}));
        }
    }

    subheading(ui, "Create an invite");
    let fields = &mut app.backstage_state.account.admin;
    let _ = Field::new(label("Uses:")).show(ui, |ui, _| {
        TextField::new(label("Uses:"), Bind::bound(&mut fields.uses))
            .description(tl!("How many accounts the code may create, 1 to 1000.").to_string())
            .show(ui);
    });
    let _ = Field::new(label("Expires after (days):")).show(ui, |ui, _| {
        TextField::new(label("Expires after (days):"), Bind::bound(&mut fields.days))
            .description(tl!("1 to 365 days; leave it empty for a code that never expires.").to_string())
            .show(ui);
    });
    let _ = Field::new(label("Label:")).show(ui, |ui, _| {
        TextField::new(label("Label:"), Bind::bound(&mut fields.label))
            .description(tl!("Who the invite is for, to recognise it in the list.").to_string())
            .show(ui);
    });
    let create = Button::new(label("Create invite")).id_salt("account-invite-create").enabled(!busy).show(ui);
    take_focus(app, "account-invite-create", &create);
    if clicked(&create) {
        let fields = &app.backstage_state.account.admin;
        let uses = fields.uses.trim().parse::<i64>().ok().filter(|u| (1..=1000).contains(u));
        let days = match fields.days.trim() {
            "" => Some(None),
            d => d.parse::<i64>().ok().filter(|d| (1..=365).contains(d)).map(Some),
        };
        match (uses, days) {
            (Some(uses), Some(days)) => {
                let params = json!({"uses": uses, "expiresDays": days, "label": fields.label.trim()});
                app.backstage_state.account.admin.fresh_code = None;
                admin_run(app, "create", "account.invites.create", params);
            }
            (None, _) => app.backstage_state.account.admin.error = Some(tl!("Uses must be a whole number from 1 to 1000.").to_string()),
            (_, None) => {
                app.backstage_state.account.admin.error =
                    Some(tl!("Expires after must be a whole number of days from 1 to 365, or empty.").to_string())
            }
        }
    }
    if let Some(code) = app.backstage_state.account.admin.fresh_code.clone() {
        let _ = Text::new(crate::i18n::fmt(tl!("New invite code: {code}"), &[("code", &code)])).show(ui);
        let _ = Text::new(label("This code won't be shown again. Copy it now and send it to the person you're inviting.")).show(ui);
        let _ = Row::new().gap(Gap::Tight).show(ui, |ui, _| {
            let copy = Button::new(label("Copy code")).id_salt("account-invite-copy").show(ui);
            take_focus(app, "account-invite-copy", &copy);
            if clicked(&copy) {
                ui.ctx().copy_text(code.clone());
                crate::announce::say(app, tl!("Invite code copied").to_string(), ui.ctx());
            }
            if clicked(&Button::new(label("Done")).id_salt("account-invite-done").description(tl!("Hides the code").to_string()).show(ui)) {
                app.backstage_state.account.admin.fresh_code = None;
                app.backstage_state.account.admin.focus = Some("account-invite-create");
            }
        });
    }
    if let Some(e) = &app.backstage_state.account.admin.error {
        error_line(ui, e);
    }

    subheading(ui, "Invites");
    match account::invites(server) {
        None => {
            let _ = Text::new(label("Loading the invites…")).show(ui);
        }
        Some(list) if list.is_empty() => {
            let _ = Text::new(label("No invites yet.")).show(ui);
        }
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
                let _ = Row::new().gap(Gap::Section).show(ui, |ui, _| {
                    let _ = Text::new(line.clone()).show(ui);
                    let revoke = Button::new(label("Revoke"))
                        .id_salt(("account-invite-revoke", i.id))
                        .description(line.clone())
                        .enabled(!busy && i.status == "active")
                        .show(ui);
                    if clicked(&revoke) {
                        admin_run(app, "revoke", "account.invites.revoke", json!({"id": i.id}));
                    }
                });
            }
        }
    }

    subheading(ui, "Users");
    match account::users(server) {
        None => {
            let _ = Text::new(label("Loading the users…")).show(ui);
        }
        Some(list) => {
            for u in &list {
                let role = if u.is_admin { tl!("administrator") } else { tl!("user") };
                let state = if u.disabled { tl!("disabled") } else { tl!("active") };
                let line = crate::i18n::fmt(
                    tl!("{name} ({email}), {role}, {state}, since {date}"),
                    &[("name", &u.display_name), ("email", &u.email), ("role", role), ("state", state), ("date", &day(u.created_at))],
                );
                let _ = Row::new().gap(Gap::Section).show(ui, |ui, _| {
                    let _ = Text::new(line.clone()).show(ui);
                    if u.id == me {
                        let _ = Text::new(label("(you)")).show(ui);
                        return;
                    }
                    let (word, what, command) =
                        if u.disabled { ("Enable", "enable", "account.users.enable") } else { ("Disable", "disable", "account.users.disable") };
                    // One id for both words, so the focus stays on the button when it flips.
                    let toggle = Button::new(label(word)).id_salt(("account-user-toggle", u.id)).description(line.clone()).enabled(!busy).show(ui);
                    if clicked(&toggle) {
                        admin_run(app, what, command, json!({"id": u.id}));
                    }
                });
            }
        }
    }
    let refresh = Button::new(label("Refresh lists")).id_salt("account-admin-refresh").enabled(!busy).show(ui);
    take_focus(app, "account-admin-refresh", &refresh);
    if clicked(&refresh) {
        let fields = &mut app.backstage_state.account.admin;
        fields.asked_invites = false;
        fields.asked_users = false;
    }
}
