//! The window's side of documents on the TuraOffice server ([`turaword_engine::server_docs`]):
//! requests run in the background and repaint the window, their answers are applied every frame,
//! the edit lock is renewed, what failed is said on the status bar and to screen readers, and the
//! bar under the ribbon says why a server document is read-only or wasn't saved, with what to do.

use std::sync::Arc;

use craft::theme::variant::Tone;
use craft::ui::contract::ShowContainer as _;
use craft::ui::contract::{BodyCx, Props as _, Show as _};
use craft::ui::layout_components::Row;
use craft::ui::notices::{Notice, NoticeAction};
use egui::Ui;
use serde_json::json;
use turaword_engine::server_docs::{self, Problem, ReadOnly};

use crate::WordApp;

/// What the window keeps about server documents between frames.
#[derive(Default)]
pub(crate) struct Runtime {
    /// Requests run in the background from now on.
    notify: bool,
    /// File › Open asked for a document: File closes once it opens.
    pub(crate) opening: bool,
    /// File › Open › TuraOffice asked for the lists on this visit.
    pub(crate) asked_list: bool,
    /// The server document whose people (Share) and versions (Info) were asked for.
    pub(crate) asked_people: Option<String>,
    pub(crate) asked_versions: Option<String>,
    /// The Share panel's fields.
    pub(crate) email: String,
    /// 0 viewer, 1 editor.
    pub(crate) role: u8,
    pub(crate) name: String,
    /// The owner's link settings being changed (`None`: as on the server).
    pub(crate) link_scope: Option<turaword_account::documents::LinkScope>,
    /// 0 view, 1 edit.
    pub(crate) link_role: Option<u8>,
    /// Days the link works (0: no end).
    pub(crate) link_days: u16,
    /// When Copy link was last pressed (egui time), for "Link copied".
    pub(crate) copied_at: Option<f64>,
    /// File › Open › TuraOffice's "Open a link" field.
    pub(crate) paste_link: String,
    /// The error and notice last said, so each is said once.
    said: Option<String>,
}

/// Once per frame.
pub(crate) fn tick(app: &mut WordApp, ctx: &egui::Context) {
    if !app.server_rt.notify {
        app.server_rt.notify = true;
        let repaint = ctx.clone();
        server_docs::set_notify(&mut app.session, Some(Arc::new(move || repaint.request_repaint())));
        turaword_engine::cmd::org_templates::set_cache_dir(&mut app.session, app.services.template_cache_dir.clone());
    }
    if turaword_engine::cmd::org_templates::poll(&mut app.session) {
        ctx.request_repaint();
    }
    // Canva: answers that arrived, the addresses to open (Canva's sign-in, a design's editor), and
    // what to say.
    if turaword_engine::cmd::canva::poll(&mut app.session) {
        ctx.request_repaint();
    }
    for url in turaword_engine::cmd::canva::take_urls(&mut app.session) {
        ctx.open_url(egui::OpenUrl::new_tab(url));
    }
    if let Some(notice) = turaword_engine::cmd::canva::take_notice(&mut app.session) {
        app.status(tl!(&notice).to_string());
    }
    if server_docs::poll(&mut app.session) {
        ctx.request_repaint();
        if app.server_rt.opening && !server_docs::busy(&app.session, "open") {
            app.server_rt.opening = false;
            if server_docs::error(&app.session).is_none() {
                app.ui.backstage = false;
                app.canvas.focus_page_after_pass();
            }
        }
        let words =
            server_docs::error(&app.session).map(str::to_string).or_else(|| server_docs::status(&app.session)["notice"].as_str().map(str::to_string));
        if words != app.server_rt.said {
            app.server_rt.said = words.clone();
            if let Some(w) = words {
                let text = tl!(&w).to_string();
                app.status_long(text.clone());
                crate::announce::say(app, text, ctx);
            }
        }
    }
    server_docs::tick(&mut app.session, turaword_engine::cmd::now_unix());
    if server_docs::running(&app.session) {
        // An answer that arrives without a wake-up (the browser's first request) is still picked up.
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    } else if server_docs::holds_locks(&mut app.session) {
        // The lock is renewed every 30 seconds even when nothing else wakes the window.
        ctx.request_repaint_after(std::time::Duration::from_secs(5));
    }
}

/// What the bar shows, when it shows.
enum Bar {
    /// Read-only, with Open again (not for an earlier version).
    ReadOnly { message: String, reopen: bool },
    /// Someone saved a newer version of this read-only document: Open again shows it.
    Newer(String),
    /// Not saved over the server's version: a copy here or on the server.
    Copy(String),
    /// The network lost a save: Save again.
    Offline,
}

fn bar_of(app: &WordApp) -> Option<Bar> {
    if !app.has_document() {
        return None;
    }
    let link = server_docs::link(&app.session)?;
    if let Some((version, by)) = &link.newer
        && link.problem.is_none()
    {
        let who = if by.is_empty() { tl!("Someone").to_string() } else { by.clone() };
        return Some(Bar::Newer(
            crate::i18n::fmt(
                tl!("{name} saved a newer version (version {version}). Open again to see it."),
                &[("name", &who), ("version", &version.to_string())],
            )
            .to_string(),
        ));
    }
    match (&link.read_only, &link.problem) {
        (Some(ReadOnly::LockLost), _) | (_, Some(Problem::Conflict(_) | Problem::LockLost)) => Some(Bar::Copy(match &link.problem {
            Some(Problem::Conflict(_)) => {
                tl!("Someone saved a newer version of this document on the server, so yours wasn't saved over it. Save your changes as a copy.")
                    .to_string()
            }
            _ => tl!(ReadOnly::LockLost.message()).to_string(),
        })),
        (Some(r), _) => {
            let message = match r {
                ReadOnly::EditedBy(name) => crate::i18n::fmt(tl!(r.message()), &[("name", name)]).to_string(),
                ReadOnly::OldVersion(n) => crate::i18n::fmt(tl!(r.message()), &[("version", &n.to_string())]).to_string(),
                _ => tl!(r.message()).to_string(),
            };
            Some(Bar::ReadOnly { message, reopen: !matches!(r, ReadOnly::OldVersion(_)) })
        }
        (None, Some(Problem::Offline)) => Some(Bar::Offline),
        (None, None) => None,
    }
}

/// Whether the bar shows.
pub(crate) fn bar_visible(app: &mut WordApp) -> bool {
    bar_of(app).is_some()
}

/// The bar under the ribbon.
pub(crate) fn bar(ui: &mut Ui, _cx: &mut BodyCx<'_>, app: &mut WordApp) {
    let Some(bar) = bar_of(app) else { return };
    let (tone, message, actions): (Tone, String, Vec<&str>) = match &bar {
        Bar::ReadOnly { message, reopen } => (Tone::Info, message.clone(), if *reopen { vec!["Open again"] } else { vec![] }),
        Bar::Newer(message) => (Tone::Info, message.clone(), vec!["Open again"]),
        Bar::Copy(message) => (Tone::Warn, message.clone(), vec!["Save a copy on the server", "Save to this computer"]),
        Bar::Offline => (Tone::Warn, tl!("Saving to the TuraOffice server failed. Your changes are kept.").to_string(), vec!["Save again"]),
    };
    let shown = Row::new().show(ui, |ui, _| {
        let mut notice = Notice::new(tone, message.clone()).id_salt("server-document");
        for a in &actions {
            notice = notice.action(NoticeAction::new(tl!(a).to_string()));
        }
        notice.show(ui).action
    });
    let Some(i) = shown.inner.flatten() else { return };
    match actions.get(i).copied() {
        Some("Open again") => {
            let _ = app.run("file.reopenFromServer", json!({}));
        }
        Some("Save a copy on the server") => {
            let _ = app.run("file.saveCopyToServer", json!({}));
        }
        Some("Save to this computer") => save_here(app),
        Some("Save again") => {
            let _ = app.run("file.save", json!({}));
        }
        _ => {}
    }
}

/// Save to this computer: the Save As dialog on the desktop, a download in the browser. Either
/// way the document then belongs to that file, not the server.
pub(crate) fn save_here(app: &mut WordApp) {
    if app.browser_saves() {
        let name = app.default_save_name();
        let _ = app.run("file.saveAs", json!({"path": name}));
    } else {
        app.save_as_dialog();
    }
}

impl WordApp {
    /// Opens server document `id` (the browser version's `?doc=<id>`): File closes once it opens.
    pub fn open_server_document(&mut self, id: &str) {
        self.server_rt.opening = true;
        if let Err(e) = self.run("file.openFromServer", json!({"id": id})) {
            self.server_rt.opening = false;
            self.status_long(e);
        }
    }
}
