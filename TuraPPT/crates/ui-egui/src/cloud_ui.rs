//! The window's side of presentations on the TuraOffice server (`turappt_engine::cloud`): the
//! requests run off the UI thread and repaint the window, `share.tick` runs whenever something
//! finished or a lock renewal is due, Save's outcome reaches the closing guard, and the bar above
//! the slides says when a server presentation is read-only or its last Save didn't happen, with
//! the ways out. File › Share, File › Open › TuraOffice and File › Info › Version history
//! (`backstage::share`) keep their drafts here. Every change runs a `share.*` command through
//! [`SlideApp::run`].

use std::sync::Arc;

use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::contract::{Gap, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::Text;
use craft::ui::layout_components::Row;
use serde_json::{Value, json};

use crate::SlideApp;
use crate::app::files::SaveOutcome;

/// What the window keeps between frames.
#[derive(Default)]
pub(crate) struct CloudUi {
    /// Requests run off the UI thread from now on (set on the first frame; tests set it first).
    pub(crate) background: bool,
    /// File › Share: the name to upload under, while the presentation isn't on the server.
    pub(crate) name: String,
    /// File › Share: the email to add and whether as an editor.
    pub(crate) email: String,
    pub(crate) as_editor: bool,
    /// The server id whose people were asked for, so they are asked once per visit.
    pub(crate) asked_people: Option<String>,
    /// The server id and version whose versions were asked for.
    pub(crate) asked_versions: Option<(String, i64)>,
    /// File › Open › TuraOffice was asked for the list.
    pub(crate) asked_list: bool,
    /// File › Open shows the TuraOffice place.
    pub(crate) open_turaoffice: bool,
    /// File › Share's link settings being changed (`None`: as on the server).
    pub(crate) link_scope: Option<turappt_account::docs::LinkScope>,
    pub(crate) link_editor: Option<bool>,
    /// Days the link works (0: no end).
    pub(crate) link_days: u16,
    /// When Copy link was last pressed (egui time), for "Link copied".
    pub(crate) copied_at: Option<f64>,
    /// File › Open › TuraOffice's "Open a link" field.
    pub(crate) paste_link: String,
}

/// Once per frame: requests run off the UI thread, finished ones are applied, and the window
/// wakes for the next lock renewal.
pub(crate) fn tick(app: &mut SlideApp, ctx: &egui::Context) {
    if !app.cloud.background {
        app.cloud.background = true;
        let wake = ctx.clone();
        app.session.cloud.set_background(Some(Arc::new(move || wake.request_repaint())));
    }
    if app.session.cloud.wants_tick()
        && let Ok(v) = app.run("share.tick", json!({}))
    {
        for e in v["events"].as_array().cloned().unwrap_or_default() {
            event(app, &e);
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

/// What a finished request means for the window.
fn event(app: &mut SlideApp, e: &Value) {
    let uid = e["document"].as_u64();
    let message = e["message"].as_str().unwrap_or_default().to_string();
    match e["kind"].as_str().unwrap_or_default() {
        "saved" => {
            if let Some(uid) = uid {
                app.save_settled(uid, SaveOutcome::Saved);
            }
            app.set_status(tl!("Saved to TuraOffice"));
        }
        "saveFailed" => {
            if let Some(uid) = uid {
                app.save_settled(uid, SaveOutcome::Failed(message.clone()));
            }
            app.set_status(tl!(&message).to_string());
        }
        "opened" => {
            app.replace_start_document();
            if app.backstage.is_some() {
                app.close_backstage();
            }
        }
        "uploaded" => app.set_status(tl!("The presentation is on TuraOffice. Save keeps it there.")),
        "restored" => app.set_status(tl!("The version is restored as the newest one.")),
        "failed" => app.set_status(tl!(&message).to_string()),
        "shared" if e["op"] == "link" => app.set_status(tl!("The link settings are saved.")),
        "shared" if e["op"] == "stop" => app.set_status(tl!("The presentation is no longer shared.")),
        "newer" => app.set_status(tl!("A newer version of the presentation was saved. Open again to see it.")),
        _ => {}
    }
}

impl SlideApp {
    /// Saves server presentation `uid` to the server: pending until `share.tick` reports how it
    /// ended (at once when requests don't run in the background).
    pub(crate) fn save_to_server(&mut self, uid: u64) -> SaveOutcome {
        match self.run("share.save", json!({"document": uid})) {
            Ok(v) if v.get("started").is_some() => SaveOutcome::Pending,
            Ok(_) => {
                let outcome = SaveOutcome::Saved;
                self.save_settled(uid, outcome.clone());
                outcome
            }
            Err(reason) => {
                let outcome = SaveOutcome::Failed(reason);
                self.save_settled(uid, outcome.clone());
                outcome
            }
        }
    }

    /// Whether presentation `uid` is kept on the TuraOffice server.
    pub(crate) fn on_server(&self, uid: u64) -> bool {
        self.session.cloud.doc(uid).is_some()
    }

    /// The browser version opened with `?doc=<id>` (the link people send): an empty presentation
    /// while the server's downloads, which then takes its place.
    pub fn open_server_document_on_start(&mut self, id: &str) -> Result<(), String> {
        self.run("file.new", json!({}))?;
        self.host_start = self.session.active().map(|d| d.uid);
        self.run("share.open", json!({"id": id})).map(|_| ())
    }

    /// The empty presentation the browser started with gives way to the one just opened, if it is
    /// still untitled and unchanged.
    pub(crate) fn replace_start_document(&mut self) {
        let Some(blank) = self.host_start.take() else { return };
        let opened = self.session.active().map(|d| d.uid);
        if opened == Some(blank) {
            return;
        }
        if let Some(i) = self.session.documents().iter().position(|d| d.uid == blank && d.path.is_none() && !d.is_dirty()) {
            self.session.close_document(i);
            if let Some(i) = self.session.documents().iter().position(|d| Some(d.uid) == opened) {
                self.session.set_active(i);
            }
        }
    }
}

/// Whether the active presentation needs the bar: read-only, or its last Save to the server failed.
pub(crate) fn bar_shown(app: &SlideApp) -> bool {
    app.session.active().and_then(|d| app.session.cloud.doc(d.uid)).is_some_and(|sd| sd.read_only.is_some() || sd.problem.is_some())
}

/// The bar above the slides: why the presentation can't be changed or wasn't saved, and Open
/// again, Save a copy on the server and Save to this computer where they help.
pub(crate) fn bar(app: &mut SlideApp, ui: &mut egui::Ui) {
    let Some(uid) = app.session.active().map(|d| d.uid) else { return };
    let Some(sd) = app.session.cloud.doc(uid) else { return };
    let read_only = sd.read_only.clone();
    let problem = sd.problem.clone();
    let dirty = app.session.active().is_some_and(|d| d.is_dirty());
    let busy = app.session.cloud.busy(None);
    let mut lines: Vec<(String, Tone)> = Vec::new();
    if let Some(r) = &read_only {
        let text = match r {
            turappt_engine::cloud::ReadOnly::EditedBy(p) => crate::i18n::fmt(tl!(r.message()), &[("name", p.shown())]),
            turappt_engine::cloud::ReadOnly::OldVersion(n) => crate::i18n::fmt(tl!(r.message()), &[("version", &n.to_string())]),
            _ => tl!(r.message()).to_string(),
        };
        lines.push((text, Tone::Warn));
    }
    if let Some((version, by)) = &sd.newer {
        let who = by.as_ref().map_or_else(|| tl!("Someone").to_string(), |p| p.shown().to_string());
        lines.push((
            crate::i18n::fmt(
                tl!("{name} saved a newer version (version {version}). Open again to see it."),
                &[("name", &who), ("version", &version.to_string())],
            ),
            Tone::Info,
        ));
    }
    if let Some(p) = &problem
        && !(read_only.is_some() && *p == turappt_engine::cloud::Problem::LockLost)
    {
        lines.push((tl!(&p.text()).to_string(), Tone::Bad));
    }
    let old_version = matches!(read_only, Some(turappt_engine::cloud::ReadOnly::OldVersion(_)));
    let offer_copy = problem.as_ref().is_some_and(|p| p.needs_copy()) || (read_only.is_some() && dirty);
    let offer_reopen = read_only.is_some() && !old_version;
    let mut clicked = None;
    Row::new().gap(Gap::Tight).wrap(true).show(ui, |ui, _| {
        for (text, tone) in &lines {
            // Words, not only colour, say what is wrong.
            Text::new(text.clone()).tone(*tone).show(ui);
        }
        if offer_reopen && Button::new(tl!("Open again")).id_salt("cloud-bar-reopen").enabled(!busy).show(ui).clicked() {
            clicked = Some("reopen");
        }
        if offer_copy {
            if Button::new(tl!("Save a copy on the server")).id_salt("cloud-bar-copy").enabled(!busy).show(ui).clicked() {
                clicked = Some("copy");
            }
            if Button::new(tl!("Save to this computer")).id_salt("cloud-bar-local").show(ui).clicked() {
                clicked = Some("local");
            }
        }
    });
    match clicked {
        Some("reopen") => {
            // Unsaved changes are kept unless the person saves a copy first: Open again then
            // replaces them with the server's version only when there are none.
            if dirty {
                app.set_status(tl!("Save a copy first: Open again would replace your unsaved changes."));
            } else {
                let _ = app.run("share.reopen", json!({}));
            }
        }
        Some("copy") => {
            let _ = app.run("share.saveCopy", json!({}));
        }
        Some("local") => app.save_as_dialog("pptx"),
        _ => {}
    }
}
