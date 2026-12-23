//! Presentations on the TuraOffice server in the File view: the Share page (upload, the link with
//! Copy, the people with their roles, add by email, remove), the TuraOffice place of File › Open
//! (My documents, Shared with me) and Info's Version history (open read-only, restore). Every
//! action runs a `share.*` command through [`SlideApp::run`]; requests run in the background and
//! the page follows `share.status`.

use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, BodyCx, Entry, Gap, Props as _, Show as _, ShowContainer as _, WrapWidth};
use craft::ui::display::{Shade, Text};
use craft::ui::form::Field;
use craft::ui::layout_components::{Row, Stack};
use craft::ui::pickers::Select;
use craft::ui::runtime::commands::{ClipItem, ClipboardHandle};
use craft::ui::style::{TypeRole, Variant};
use craft::ui::text::TextField;
use serde_json::{Value, json};
use turappt_account::docs::{DocRole, Document};

use super::{SlideApp, Ui};

fn heading(ui: &mut Ui, text: &'static str) {
    Text::new(tl!(text)).role(TypeRole::Heading).show(ui);
}

fn muted(ui: &mut Ui, text: String) {
    Text::new(text).shade(Shade::Muted).show(ui);
}

fn error_line(ui: &mut Ui, text: &str) {
    // Words, not only colour: the line says what is wrong.
    Text::new(tl!(text).to_string()).tone(Tone::Bad).show(ui);
}

/// `1800000000` → `2027-01-15 08:00 UTC`.
pub(super) fn when(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0).map_or_else(String::new, |d| d.format("%Y-%m-%d %H:%M UTC").to_string())
}

fn role_label(role: &str) -> &'static str {
    match role {
        "owner" => tl!("Owner"),
        "editor" => tl!("Can edit"),
        _ => tl!("Can view"),
    }
}

/// The page's status: `share.status` of the active presentation.
fn status(app: &mut SlideApp) -> Value {
    app.session.execute("share.status", &json!({})).unwrap_or_default()
}

/// The last failure of request `op`, if that was the last one to fail.
fn error_of(st: &Value, ops: &[&str]) -> Option<String> {
    let op = st["errorOp"].as_str()?;
    ops.contains(&op).then(|| st["error"].as_str().map(str::to_string)).flatten()
}

fn waiting(ui: &mut Ui, st: &Value) {
    if st["busy"].as_array().is_some_and(|b| !b.is_empty()) {
        Text::new(tl!("Waiting for the TuraOffice server…")).show(ui);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
}

/// File › Share.
pub(super) fn share(app: &mut SlideApp, ui: &mut Ui, _cx: &mut BodyCx<'_>) {
    Stack::new().wrap_width(WrapWidth::Column).gap(Gap::Section).show(ui, |ui, _| share_page(app, ui));
}

fn share_page(app: &mut SlideApp, ui: &mut Ui) {
    let st = status(app);
    if st["available"] != true {
        muted(ui, tl!("Sign in to TuraOffice in File › Account to share presentations with other TuraOffice accounts.").to_string());
        return;
    }
    waiting(ui, &st);
    if st["server"].is_null() {
        upload_form(app, ui, &st);
    } else {
        people_panel(app, ui, &st);
    }
}

/// Not on the server yet: its name there, and Share.
fn upload_form(app: &mut SlideApp, ui: &mut Ui, st: &Value) {
    heading(ui, "Share with people");
    muted(
        ui,
        tl!("The presentation is uploaded to TuraOffice as a PowerPoint file. From then on Save keeps it there, and the people you add can open it.")
            .to_string(),
    );
    let title = app.session.active().map(|d| d.title()).unwrap_or_default();
    if app.cloud.name.is_empty() {
        app.cloud.name = turappt_engine::cloud::default_name(&title);
    }
    let mut submitted = false;
    Field::new(tl!("Name on TuraOffice")).id_salt("share-name").show(ui, |ui, _| {
        submitted |= TextField::new(tl!("Name on TuraOffice"), Bind::bound(&mut app.cloud.name)).show(ui).submitted;
    });
    let busy = st["busy"].as_array().is_some_and(|b| b.iter().any(|x| x == "upload"));
    let label = if busy { tl!("Uploading…") } else { tl!("Upload and share") };
    submitted |= Button::new(label).id_salt("share-upload").variant(Variant::PRIMARY).enabled(!busy).show(ui).clicked();
    if let Some(e) = error_of(st, &["upload"]) {
        error_line(ui, &e);
    }
    if submitted && !busy {
        let name = app.cloud.name.trim().to_string();
        match turappt_engine::cloud::check_name(&name) {
            Ok(name) => {
                if app.run("share.upload", json!({"name": name})).is_ok() {
                    app.cloud.name.clear();
                }
            }
            Err(e) => app.set_status(tl!(&e.to_string()).to_string()),
        }
    }
}

/// On the server: the link, the people and, for the owner, adding and removing them.
fn people_panel(app: &mut SlideApp, ui: &mut Ui, st: &Value) {
    let server = &st["server"];
    let id = server["id"].as_str().unwrap_or_default().to_string();
    let owner = server["role"] == "owner";
    let link = server["link"].as_str().unwrap_or_default().to_string();
    heading(ui, "Link");
    Row::new().gap(Gap::Tight).wrap(true).show(ui, |ui, _| {
        Text::new(link.clone()).show(ui);
        if Button::new(tl!("Copy link")).id_salt("share-copy-link").enabled(!link.is_empty()).show(ui).clicked() {
            match ClipboardHandle::of(ui.ctx()).offer(&[ClipItem::Text(link.as_str().into())]) {
                Ok(_) => app.set_status(tl!("Copied the link")),
                Err(reason) => app.set_status(reason.to_string()),
            }
        }
    });
    muted(ui, tl!("People you share it with open it from this link or from File › Open › TuraOffice.").to_string());
    if app.cloud.asked_people.as_deref() != Some(id.as_str()) {
        app.cloud.asked_people = Some(id.clone());
        if st["people"].is_null() {
            let _ = app.run("share.people", json!({}));
        }
    }
    heading(ui, "People");
    let people = st["people"].as_array().cloned().unwrap_or_default();
    let mut remove = None;
    for p in &people {
        let name = p["name"].as_str().filter(|n| !n.is_empty()).or(p["email"].as_str()).unwrap_or_default();
        let email = p["email"].as_str().unwrap_or_default();
        let role = p["role"].as_str().unwrap_or("viewer");
        Row::new().gap(Gap::Tight).wrap(true).show(ui, |ui, _| {
            Text::new(format!("{name} ({email})")).show(ui);
            Text::new(role_label(role)).shade(Shade::Muted).show(ui);
            if owner
                && role != "owner"
                && Button::new(tl!("Remove"))
                    .id_salt(("share-remove", email))
                    .tooltip(crate::i18n::fmt(tl!("Stop sharing with {name}"), &[("name", name)]))
                    .show(ui)
                    .clicked()
            {
                remove = p["user_id"].as_i64();
            }
        });
    }
    if people.is_empty() && st["busy"].as_array().is_none_or(|b| b.is_empty()) {
        muted(ui, tl!("Only you have this presentation.").to_string());
    }
    if let Some(user) = remove {
        let _ = app.run("share.remove", json!({"userId": user}));
    }
    if !owner {
        muted(ui, tl!("Only the owner can add or remove people.").to_string());
    } else {
        add_person(app, ui, st);
    }
    if let Some(e) = error_of(st, &["people", "add", "remove"]) {
        error_line(ui, &e);
    }
}

fn add_person(app: &mut SlideApp, ui: &mut Ui, st: &Value) {
    heading(ui, "Add people");
    let mut submitted = false;
    Row::new().gap(Gap::Tight).wrap(true).show(ui, |ui, _| {
        Field::new(tl!("Email")).id_salt("share-email").show(ui, |ui, _| {
            submitted |= TextField::new(tl!("Email"), Bind::bound(&mut app.cloud.email)).placeholder("name@example.com").show(ui).submitted;
        });
        let entries = [Entry::new(false, tl!("Can view")), Entry::new(true, tl!("Can edit"))];
        if let Some(v) = Select::new(tl!("Permission"), Bind::given(app.cloud.as_editor), &entries).id_salt("share-role").show(ui).value() {
            app.cloud.as_editor = *v;
        }
    });
    let busy = st["busy"].as_array().is_some_and(|b| b.iter().any(|x| x == "add"));
    submitted |= Button::new(tl!("Add")).id_salt("share-add").variant(Variant::PRIMARY).enabled(!busy).show(ui).clicked();
    if submitted && !busy {
        let email = app.cloud.email.trim().to_string();
        if let Err(e) = turappt_account::check_email(&email) {
            app.set_status(tl!(&e.to_string()).to_string());
            return;
        }
        let role = if app.cloud.as_editor { DocRole::Editor } else { DocRole::Viewer };
        if app.run("share.add", json!({"email": email, "role": role.name()})).is_ok() {
            app.cloud.email.clear();
        }
    }
}

/// File › Open › TuraOffice: My documents and Shared with me.
pub(super) fn open_list(app: &mut SlideApp, ui: &mut Ui) {
    let st = status(app);
    if st["available"] != true {
        muted(ui, tl!("Sign in to TuraOffice in File › Account to open presentations kept there.").to_string());
        return;
    }
    if !app.cloud.asked_list {
        app.cloud.asked_list = true;
        let _ = app.run("share.list", json!({}));
    }
    let st = status(app);
    Row::new().gap(Gap::Tight).show(ui, |ui, _| {
        if Button::new(tl!("Refresh")).id_salt("open-turaoffice-refresh").show(ui).clicked() {
            let _ = app.run("share.list", json!({}));
        }
    });
    waiting(ui, &st);
    if let Some(e) = error_of(&st, &["list", "open"]) {
        error_line(ui, &e);
    }
    let Some(list) = app.session.cloud.list().cloned() else { return };
    let mut open = None;
    for (title, docs, empty) in [
        ("My documents", &list.owned, "You have no presentations on TuraOffice yet. Use File › Share to put one there."),
        ("Shared with me", &list.shared, "Nobody has shared a presentation with you yet."),
    ] {
        heading(ui, title);
        if docs.is_empty() {
            muted(ui, tl!(empty).to_string());
        }
        for d in docs {
            if document_row(ui, d) {
                open = Some(d.id.clone());
            }
        }
    }
    if let Some(id) = open {
        let _ = app.run("share.open", json!({"id": id}));
    }
}

/// One document of the list; whether Open was pressed.
fn document_row(ui: &mut Ui, d: &Document) -> bool {
    Row::new()
        .gap(Gap::Tight)
        .wrap(true)
        .show(ui, |ui, _| {
            Stack::new().show(ui, |ui, _| {
                Text::new(d.name.clone()).show(ui);
                let by = d.updated_by.as_ref().map_or_else(|| d.owner.shown().to_string(), |p| p.shown().to_string());
                let mut detail = crate::i18n::fmt(
                    tl!("Owner: {owner} · Changed {when} by {who}"),
                    &[("owner", d.owner.shown()), ("when", &when(d.updated_at)), ("who", &by)],
                );
                if let Some(l) = d.held_by_other() {
                    detail.push_str(" · ");
                    detail.push_str(&crate::i18n::fmt(tl!("{name} is editing now"), &[("name", l.person().shown())]));
                }
                Text::new(detail).shade(Shade::Muted).show(ui);
            });
            Button::new(tl!("Open"))
                .id_salt(("open-turaoffice", d.id.as_str()))
                .tooltip(crate::i18n::fmt(tl!("Open {name}"), &[("name", &d.name)]))
                .show(ui)
                .clicked()
        })
        .inner
        .unwrap_or(false)
}

/// File › Info › Version history, for a presentation on the server.
pub(super) fn version_history(app: &mut SlideApp, ui: &mut Ui) {
    let st = status(app);
    if st["server"].is_null() {
        return;
    }
    let server = st["server"].clone();
    let id = server["id"].as_str().unwrap_or_default().to_string();
    let editor = server["role"] != "viewer" && server["readOnly"]["kind"].as_str().is_none_or(|k| k == "lockLost");
    heading(ui, "Version history");
    muted(
        ui,
        crate::i18n::fmt(
            tl!("On TuraOffice as {name}, version {version}."),
            &[("name", server["name"].as_str().unwrap_or_default()), ("version", &server["base"].to_string())],
        ),
    );
    // Asked once per version of the presentation: a Save makes a new one.
    let asked = (id.clone(), server["base"].as_i64().unwrap_or(0));
    if app.cloud.asked_versions.as_ref() != Some(&asked) {
        app.cloud.asked_versions = Some(asked);
        let _ = app.run("share.versions", json!({}));
    }
    let st = status(app);
    if Button::new(tl!("Refresh")).id_salt("versions-refresh").show(ui).clicked() {
        let _ = app.run("share.versions", json!({}));
    }
    waiting(ui, &st);
    if let Some(e) = error_of(&st, &["versions", "restore"]) {
        error_line(ui, &e);
    }
    let versions = st["versions"].as_array().cloned().unwrap_or_default();
    let current = server["version"].as_i64();
    let dirty = app.session.active().is_some_and(|d| d.is_dirty());
    let mut action = None;
    for v in &versions {
        let n = v["version"].as_i64().unwrap_or(0);
        let author = v["author"]["name"].as_str().filter(|s| !s.is_empty()).or(v["author"]["email"].as_str()).unwrap_or_default();
        Row::new().gap(Gap::Tight).wrap(true).show(ui, |ui, _| {
            let label = crate::i18n::fmt(
                tl!("Version {n} · {who} · {when}"),
                &[("n", &n.to_string()), ("who", author), ("when", &when(v["created_at"].as_i64().unwrap_or(0)))],
            );
            Text::new(label).show(ui);
            if Some(n) == current {
                Text::new(tl!("(current)")).shade(Shade::Muted).show(ui);
            }
            if Button::new(tl!("Open"))
                .id_salt(("version-open", n))
                .tooltip(crate::i18n::fmt(tl!("Open version {n} to view"), &[("n", &n.to_string())]))
                .show(ui)
                .clicked()
            {
                action = Some(("share.versions.open", n));
            }
            if editor
                && Some(n) != current
                && Button::new(tl!("Restore"))
                    .id_salt(("version-restore", n))
                    .tooltip(crate::i18n::fmt(tl!("Restore version {n}"), &[("n", &n.to_string())]))
                    .show(ui)
                    .clicked()
            {
                action = Some(("share.restore", n));
            }
        });
    }
    if dirty && editor && versions.len() > 1 {
        muted(ui, tl!("Save your changes first to restore a version: restoring would replace them.").to_string());
    }
    if let Some((command, n)) = action {
        let _ = app.run(command, json!({"version": n}));
    }
}
