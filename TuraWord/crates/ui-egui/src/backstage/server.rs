//! The File pages' parts for documents on the TuraOffice server: Share's people panel, Open's
//! TuraOffice lists and Info's version history. Every button runs a `file.*` server command
//! ([`turaword_engine::server_docs`]); the requests run in the background and the page shows
//! what came back on a later pass.

use craft::behavior::Mixed;
use craft::ui::buttons::Button;
use craft::ui::choice::{Radio, RadioGroup};
use craft::ui::contract::{Bind, Gap, Props as _, Show as _, ShowContainer as _, Sizing, clicked};
use craft::ui::display::Text;
use craft::ui::form::Field;
use craft::ui::layout_components::{Row, Stack};
use craft::ui::primitives::HAlign;
use craft::ui::text::TextField;
use egui::Ui;
use serde_json::json;
use turaword_account::documents::{Document, Role};
use turaword_engine::server_docs;

use super::{error_line, label, subheading};
use crate::WordApp;

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Owner => tl!("Owner"),
        Role::Editor => tl!("Editor"),
        Role::Viewer => tl!("Viewer"),
    }
}

/// The failure of the last request, and a line while one runs.
fn progress_and_error(ui: &mut Ui, app: &WordApp, running: &[&str]) {
    if running.iter().any(|r| server_docs::busy(&app.session, r)) {
        let _ = Text::new(label("Waiting for the TuraOffice server…")).show(ui);
    }
    if let Some(e) = server_docs::error(&app.session) {
        error_line(ui, tl!(e));
    }
}

/// Whether requests can go out: the desktop needs the TuraOffice account signed in (the browser
/// version uses the website's session). Says so, with Sign in, when they can't.
fn signed_in(ui: &mut Ui, app: &mut WordApp) -> bool {
    if app.browser_account.is_some() || cfg!(target_arch = "wasm32") {
        return true;
    }
    let server = turaword_engine::account::server(&app.session).ok();
    if server.as_deref().is_some_and(|s| turaword_engine::account::user(s).is_some() || turaword_engine::account::session_email(s).is_some()) {
        return true;
    }
    let _ = Text::new(label("Sign in to your TuraOffice account to share documents and open the ones shared with you.")).show(ui);
    if clicked(&Button::new(label("Sign in…")).id_salt("server-sign-in").show(ui)) {
        let _ = crate::dialogs::open(app, "signIn", &json!({}));
    }
    false
}

/// File › Share's TuraOffice part: upload the document, then its link and the people with access.
pub(super) fn share(ui: &mut Ui, app: &mut WordApp) {
    subheading(ui, "Share on TuraOffice");
    if !signed_in(ui, app) {
        return;
    }
    let Some(link) = server_docs::link(&app.session).cloned() else {
        upload(ui, app);
        return;
    };
    let _ = Text::new(crate::i18n::fmt(
        tl!("{name} is on the TuraOffice server (version {version})."),
        &[("name", &link.name), ("version", &link.version.to_string())],
    ))
    .show(ui);
    let _ = Row::new().gap(Gap::Tight).show(ui, |ui, _| {
        let _ = Text::new(link.link.clone()).show(ui);
        if clicked(&Button::new(label("Copy link")).id_salt("share-copy-link").show(ui)) {
            ui.ctx().copy_text(link.link.clone());
            let ctx = ui.ctx().clone();
            crate::announce::say(app, tl!("Link copied").to_string(), &ctx);
        }
    });
    if app.server_rt.asked_people.as_deref() != Some(link.id.as_str()) {
        app.server_rt.asked_people = Some(link.id.clone());
        let _ = app.run("file.sharePeople", json!({}));
    }
    subheading(ui, "People with access");
    let owner = link.role == Role::Owner;
    let people = server_docs::people_of(&app.session).map(<[_]>::to_vec).unwrap_or_default();
    for p in &people {
        let _ = Row::new().gap(Gap::Section).show(ui, |ui, _| {
            let who = if p.name.is_empty() { p.email.clone() } else { format!("{} ({})", p.name, p.email) };
            let _ = Text::new(who).show(ui);
            let _ = Text::new(role_name(p.role).to_string()).show(ui);
            if owner
                && p.role != Role::Owner
                && clicked(
                    &Button::new(Label::from(
                        crate::i18n::fmt(tl!("Remove {name}"), &[("name", if p.name.is_empty() { &p.email } else { &p.name })]).to_string(),
                    ))
                    .id_salt(("share-remove", p.user_id))
                    .enabled(!server_docs::busy(&app.session, "unshare"))
                    .show(ui),
                )
            {
                let _ = app.run("file.shareRemove", json!({"userId": p.user_id}));
            }
        });
    }
    if owner {
        add_person(ui, app);
    } else {
        let _ = Text::new(label("Only the owner can share this document with more people.")).show(ui);
    }
    progress_and_error(ui, app, &["people", "share", "unshare"]);
}

use craft::ui::runtime::env::Label;

/// The owner adds an account by email, as a viewer or an editor.
fn add_person(ui: &mut Ui, app: &mut WordApp) {
    let mut submit = false;
    let _ = Field::new(label("Email:")).show(ui, |ui, _| {
        submit |= TextField::new(label("Email:"), Bind::bound(&mut app.server_rt.email)).id_salt("share-email").show(ui).submitted;
    });
    let picked = RadioGroup::new(tl!("Can"), Bind::given(Mixed::Same(app.server_rt.role))).show(ui, |ui, _| {
        let _ = Row::new().gap(Gap::Tight).show(ui, |ui, _| {
            Radio::new(0u8).label(tl!("View")).show(ui);
            Radio::new(1u8).label(tl!("Edit")).show(ui);
        });
    });
    if let Some(r) = picked.output.events.committed().copied() {
        app.server_rt.role = r;
    }
    let ready = !app.server_rt.email.trim().is_empty() && !server_docs::busy(&app.session, "share");
    submit |= clicked(&Button::new(label("Add person")).id_salt("share-add").enabled(ready).show(ui));
    if submit && ready {
        let role = if app.server_rt.role == 1 { "editor" } else { "viewer" };
        let email = app.server_rt.email.trim().to_string();
        if app.run("file.shareAdd", json!({"email": email, "role": role})).is_ok() && server_docs::error(&app.session).is_none() {
            app.server_rt.email.clear();
        }
    }
}

/// A document not on the server yet: its name there, and Save to TuraOffice.
fn upload(ui: &mut Ui, app: &mut WordApp) {
    let _ = Text::new(label(
        "Put this document on the TuraOffice server to share it with other TuraOffice accounts. From then on, Save saves it there and keeps every version.",
    ))
    .show(ui);
    if app.server_rt.name.is_empty() {
        app.server_rt.name = format!("{}.docx", app.title_stem());
    }
    let mut submit = false;
    let _ = Field::new(label("Name:")).show(ui, |ui, _| {
        submit |= TextField::new(label("Name:"), Bind::bound(&mut app.server_rt.name)).id_salt("share-name").show(ui).submitted;
    });
    let busy = server_docs::busy(&app.session, "upload");
    submit |= clicked(&Button::new(label("Save to TuraOffice and share")).id_salt("share-upload").enabled(!busy).show(ui));
    if submit && !busy {
        let name = app.server_rt.name.trim().to_string();
        if app.run("file.shareToServer", json!({"name": name})).is_ok() {
            app.server_rt.name.clear();
        }
    }
    progress_and_error(ui, app, &["upload"]);
}

/// One document in File › Open's lists: a button that opens it, named by what a person needs to
/// pick it (its name, owner, last change, who is editing).
fn document_row(ui: &mut Ui, app: &mut WordApp, d: &Document) {
    let mut words = d.name.clone();
    if !d.owner.name.is_empty() {
        words.push_str(" · ");
        words.push_str(&d.owner.name);
    }
    if d.updated_at > 0 {
        words.push_str(" · ");
        words.push_str(&crate::local_time::unix_time(d.updated_at));
    }
    if let Some(l) = d.lock.as_ref().filter(|l| !l.mine) {
        words.push_str(" · ");
        words.push_str(&crate::i18n::fmt(tl!("{name} is editing"), &[("name", if l.name.is_empty() { &l.email } else { &l.name })]));
    }
    let row = Button::new(Label::from(words))
        .id_salt(("server-document", d.id.as_str()))
        .icon(crate::icons::spec("open"))
        .sizing(Sizing::FillWidth)
        .align(HAlign::Start)
        .enabled(!server_docs::busy(&app.session, "open"))
        .show(ui);
    if clicked(&row) {
        app.server_rt.opening = true;
        app.backstage_state.open_error = None;
        let _ = app.run("file.openFromServer", json!({"id": d.id}));
        // Done at once (no background): File closes now.
        if !server_docs::busy(&app.session, "open") && server_docs::error(&app.session).is_none() && app.server_rt.opening {
            app.server_rt.opening = false;
            app.ui.backstage = false;
            app.canvas.focus_page_after_pass();
        }
    }
}

/// File › Open › TuraOffice: My documents and Shared with me.
pub(super) fn open(ui: &mut Ui, app: &mut WordApp) {
    subheading(ui, "TuraOffice");
    if !signed_in(ui, app) {
        return;
    }
    if !app.server_rt.asked_list {
        app.server_rt.asked_list = true;
        let _ = app.run("file.serverDocuments", json!({}));
    }
    if clicked(&Button::new(label("Refresh")).id_salt("server-refresh").enabled(!server_docs::busy(&app.session, "list")).show(ui)) {
        let _ = app.run("file.serverDocuments", json!({}));
    }
    progress_and_error(ui, app, &["list", "open"]);
    let Some(lists) = server_docs::lists(&app.session).cloned() else { return };
    let _ = Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
        let _ = Text::new(label("My documents")).show(ui);
        if lists.owned.is_empty() {
            let _ = Text::new(label("Documents you share from TuraWord show up here.")).show(ui);
        }
        for d in &lists.owned {
            document_row(ui, app, d);
        }
        let _ = Text::new(label("Shared with me")).show(ui);
        if lists.shared.is_empty() {
            let _ = Text::new(label("Nothing is shared with you yet.")).show(ui);
        }
        for d in &lists.shared {
            document_row(ui, app, d);
        }
    });
}

/// File › Info › Version history, for a server document.
pub(super) fn versions(ui: &mut Ui, app: &mut WordApp) {
    let Some(link) = server_docs::link(&app.session).cloned() else { return };
    subheading(ui, "Version history");
    if app.server_rt.asked_versions.as_deref() != Some(link.id.as_str()) {
        app.server_rt.asked_versions = Some(link.id.clone());
        let _ = app.run("file.serverVersions", json!({}));
    }
    let list = server_docs::versions_of(&app.session).map(<[_]>::to_vec).unwrap_or_default();
    let busy = ["versions", "restore", "open"].iter().any(|r| server_docs::busy(&app.session, r));
    for v in &list {
        let _ = Row::new().gap(Gap::Section).show(ui, |ui, _| {
            let author = if v.author.name.is_empty() { v.author.email.clone() } else { v.author.name.clone() };
            let words = crate::i18n::fmt(
                tl!("Version {version} · {author} · {time}"),
                &[("version", &v.version.to_string()), ("author", &author), ("time", &crate::local_time::unix_time(v.created_at))],
            );
            let _ = Text::new(words.to_string()).show(ui);
            let name = crate::i18n::fmt(tl!("Open version {version}"), &[("version", &v.version.to_string())]).to_string();
            if clicked(&Button::new(Label::from(name)).id_salt(("version-open", v.version)).enabled(!busy).show(ui)) {
                let _ = app.run("file.openServerVersion", json!({"version": v.version}));
            }
            if link.role.may_edit() && v.version != link.version {
                let name = crate::i18n::fmt(tl!("Restore version {version}"), &[("version", &v.version.to_string())]).to_string();
                if clicked(&Button::new(Label::from(name)).id_salt(("version-restore", v.version)).enabled(!busy).show(ui)) {
                    let _ = app.run("file.restoreServerVersion", json!({"version": v.version}));
                }
            }
        });
    }
    if clicked(&Button::new(label("Refresh")).id_salt("versions-refresh").enabled(!busy).show(ui)) {
        let _ = app.run("file.serverVersions", json!({}));
    }
    progress_and_error(ui, app, &["versions", "restore"]);
}
