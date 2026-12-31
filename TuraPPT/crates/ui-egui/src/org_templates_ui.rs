//! File › New › Organisation templates: the TuraPPT templates the organisation keeps on the
//! TuraOffice server (`turappt_engine::org_templates`), grouped by client, with a client filter,
//! the page's search, thumbnails, and an offline copy. Everything goes through the
//! `templates.org.*` commands.

use std::collections::HashMap;
use std::sync::Arc;

use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Shade, Text};
use craft::ui::layout_components::Row;
use craft::ui::pickers::Select;
use craft::ui::style::TypeRole;
use serde_json::{Value, json};

use crate::SlideApp;

/// What File › New keeps between frames for the organisation's templates.
#[derive(Clone, Default)]
pub struct OrgTemplatesView {
    /// The client shown ("": every client).
    pub client: String,
    /// The list was asked for during this visit.
    pub asked: bool,
    /// Thumbnails as textures, by template id, with the library revision they were made at.
    pictures: HashMap<String, (u64, egui::TextureHandle)>,
}

impl std::fmt::Debug for OrgTemplatesView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrgTemplatesView").field("client", &self.client).field("asked", &self.asked).field("pictures", &self.pictures.len()).finish()
    }
}

/// Once per frame: applies finished requests and reports them.
pub(crate) fn tick(app: &mut SlideApp, ctx: &egui::Context) {
    if !app.org_templates_background {
        app.org_templates_background = true;
        let wake = ctx.clone();
        app.session.org_templates.set_background(Some(Arc::new(move || wake.request_repaint())));
    }
    if app.session.org_templates.wants_tick()
        && let Ok(v) = app.run("templates.org.tick", json!({}))
    {
        for e in v["events"].as_array().cloned().unwrap_or_default() {
            event(app, &e);
        }
    }
    if app.session.org_templates.busy(None) {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

fn event(app: &mut SlideApp, e: &Value) {
    match e["kind"].as_str().unwrap_or_default() {
        "opened" => {
            app.replace_start_document();
            if app.backstage.is_some() {
                app.close_backstage();
            }
        }
        "published" => app.set_status(tl!("The template is in the organisation's library.")),
        "failed" => app.set_status(tl!(e["message"].as_str().unwrap_or_default()).to_string()),
        _ => {}
    }
}

/// One template as the page shows it.
struct Shown {
    id: String,
    name: String,
    client: String,
    category: String,
    description: String,
}

fn shown(app: &SlideApp, query: &str, client: &str) -> Vec<Shown> {
    let query = query.trim().to_lowercase();
    let Some(lib) = app.session.org_templates.library() else { return Vec::new() };
    lib.templates
        .iter()
        .filter(|t| client.is_empty() || t.client == client)
        .filter(|t| query.is_empty() || [&t.name, &t.client, &t.category, &t.description].iter().any(|f| f.to_lowercase().contains(&query)))
        .map(|t| Shown {
            id: t.id.clone(),
            name: t.name.clone(),
            client: t.client.clone(),
            category: t.category.clone(),
            description: t.description.clone(),
        })
        .collect()
}

/// The texture of template `id`'s thumbnail, made once per library revision.
fn picture(app: &SlideApp, view: &mut OrgTemplatesView, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
    let revision = app.session.org_templates.revision();
    if let Some((r, tex)) = view.pictures.get(id)
        && *r == revision
    {
        return Some(tex.clone());
    }
    let png = app.session.org_templates.thumbnail(id)?;
    let image = turappt_render::decode_image(&png)?;
    let size = [image.width() as usize, image.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    let tex = ctx.load_texture(format!("org-template-{id}"), color, egui::TextureOptions::LINEAR);
    view.pictures.insert(id.to_string(), (revision, tex.clone()));
    Some(tex)
}

/// File › New's ways to make a template.
pub(crate) fn make_row(app: &mut SlideApp, ui: &mut egui::Ui) {
    let has_doc = app.session.active().is_some();
    let manager = app.session.org_templates.library().is_some_and(|l| l.can_manage);
    let _ = Text::new(tl!("Make a template")).role(TypeRole::Heading).show(ui);
    Row::new().show(ui, |ui, _| {
        if Button::new(tl!("Template Builder…")).show(ui).clicked() {
            app.open_dialog("templateBuilder", json!({}));
        }
        if Button::new(tl!("Make a Template from This Presentation…")).enabled(has_doc).show(ui).clicked() {
            app.open_dialog("templateFromPresentation", json!({}));
        }
        if manager && Button::new(tl!("Publish to Organisation Templates…")).enabled(has_doc).show(ui).clicked() {
            app.open_dialog("publishTemplate", json!({}));
        }
    });
}

/// The organisation's templates on File › New: nothing when the account can't reach the server
/// and nothing was kept from an earlier visit. Returns whether any template matched.
pub(crate) fn section(app: &mut SlideApp, ui: &mut egui::Ui, query: &str, view: &mut OrgTemplatesView) -> bool {
    let reachable = turappt_engine::cloud::available(&app.session).is_ok();
    if !view.asked && (reachable || app.session.org_templates.library().is_none()) {
        view.asked = true;
        // Asked without a word in the status bar: signed out, the page simply has no section.
        let _ = app.session.execute("templates.org.list", &json!({"refresh": true}));
    }
    let Some(lib) = app.session.org_templates.library() else {
        if app.session.org_templates.busy(Some("list")) {
            let _ = Text::new(tl!("Loading your organisation's templates…")).shade(Shade::Muted).show(ui);
        }
        return false;
    };
    if lib.templates.is_empty() {
        return false;
    }
    let clients = lib.clients.clone();
    let offline = app.session.org_templates.offline();
    let _ = Text::new(tl!("Organisation templates")).role(TypeRole::Heading).show(ui);
    Row::new().show(ui, |ui, _| {
        if !clients.is_empty() {
            let mut entries = vec![Entry::new(String::new(), tl!("Every client").to_string())];
            entries.extend(clients.iter().map(|c| Entry::new(c.clone(), c.clone())));
            if !view.client.is_empty() && !clients.contains(&view.client) {
                view.client.clear();
            }
            Select::new(tl!("Client"), Bind::bound(&mut view.client), &entries).show(ui);
        }
        let busy = app.session.org_templates.busy(Some("list"));
        if Button::new(tl!("Refresh")).enabled(!busy).show(ui).clicked() {
            let _ = app.run("templates.org.list", json!({"refresh": true}));
        }
    });
    if offline {
        let _ = Text::new(tl!("Offline: these are the templates kept from your last visit. Templates you haven't opened before need the server."))
            .shade(Shade::Muted)
            .show(ui);
    }
    let list = shown(app, query, &view.client);
    if list.is_empty() {
        return false;
    }
    // Grouped by client, the templates without one last.
    let mut groups: Vec<(String, Vec<&Shown>)> = Vec::new();
    for t in &list {
        match groups.iter_mut().find(|(c, _)| *c == t.client) {
            Some((_, v)) => v.push(t),
            None => groups.push((t.client.clone(), vec![t])),
        }
    }
    groups.sort_by_key(|(c, _)| (c.is_empty(), c.to_lowercase()));
    let ctx = ui.ctx().clone();
    for (client, items) in groups {
        let heading = if client.is_empty() { tl!("Other templates").to_string() } else { client.clone() };
        let _ = Text::new(heading).role(TypeRole::BodyStrong).show(ui);
        let tiles: Vec<crate::backstage::OrgTile> = items
            .iter()
            .map(|t| crate::backstage::OrgTile {
                id: t.id.clone(),
                label: t.name.clone(),
                detail: [t.category.as_str(), t.description.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · "),
                picture: picture(app, view, &ctx, &t.id),
            })
            .collect();
        if let Some(id) = crate::backstage::show_org_tiles(ui, &client, &tiles) {
            match app.run("templates.org.new", json!({"id": id})) {
                Ok(v) if v.get("started").is_some() => app.set_status(tl!("Opening the template…")),
                Ok(_) => {
                    app.replace_start_document();
                    app.close_backstage();
                }
                Err(e) => app.set_status(e),
            }
        }
    }
    true
}
