//! File › New: a search field, the template builder, the built-in templates, the organisation's
//! templates from the TuraOffice server's library, then the personal templates of the user's
//! templates folder by category.

use std::borrow::Cow;

use craft::behavior::keyed;
use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::contract::{
    ActivateOn, Bind, Entry, Gap, Props as _, Remember as _, SelectMode, Show as _, ShowCollection as _, ShowContainer as _, Sizing, clicked,
};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::list::ThumbAspect;
use craft::ui::notices::Notice;
use craft::ui::pickers::Select;
use craft::ui::primitives::ContentPainterCx;
use craft::ui::runtime::env::Label;
use craft::ui::shell::{Template, ThumbKey};
use craft::ui::style::DataColor;
use craft::ui::text::TextField;
use craft::ui::tile_grid::{CaptionPlace, Tile, TileGrid};
use egui::{Color32, Rect, Shape, Ui, vec2};
use serde_json::json;

use super::home::template_cards;
use super::{PersonalListing, PersonalTemplate, activated, heading, label, matching_personal, matching_templates, open_personal, subheading, thumbs};
use crate::WordApp;

/// The aspect of a template's page picture (portrait, as a letter page).
const PAGE_WIDE: u16 = 3;
/// The height part of the page picture's aspect.
const PAGE_HIGH: u16 = 4;

/// A grid of template tiles, one per card, that reports the chosen key.
fn grid(name: Label, wide: u16, high: u16) -> TileGrid<'static, String> {
    TileGrid::<String>::new(name)
        .select(SelectMode::Single)
        .activate(ActivateOn::Click)
        .caption(CaptionPlace::Below)
        .card()
        .aspect(f32::from(wide) / f32::from(high))
        .sizing(Sizing::FillWidth)
        .natural_height(true)
}

/// The user templates folder and its templates (#2852), read from disk. A folder that isn't there
/// lists nothing.
fn read_listing(app: &WordApp) -> PersonalListing {
    let key = (app.session.prefs.user_templates_folder.clone(), app.services.templates_dir.clone());
    let folder = app.user_templates_dir();
    let templates = match &folder {
        Some(f) if f.is_dir() => {
            turaword_engine::cmd::user_templates::list_templates(&f.to_string_lossy()).map(|l| l.templates).unwrap_or_else(|e| {
                log::debug!("personal templates: {e}");
                Vec::new()
            })
        }
        _ => Vec::new(),
    };
    PersonalListing { key, folder, templates }
}

/// Paints a personal template card thumbnail: a white page surface with a centered 44×44 pt
/// `documentTemplate` icon (#7373).
pub(super) fn paint_personal_card(cx: &ContentPainterCx, rect: Rect) {
    cx.data_shapes([Shape::rect_filled(rect, 2.0, Color32::WHITE)]);
    let icon_rect = Rect::from_center_size(rect.center(), vec2(44.0, 44.0));
    cx.icon(icon_rect, &crate::icons::spec("documentTemplate").data_color(DataColor::new(Color32::from_gray(150))));
}

/// New: the whole template gallery with a search box, then the personal templates (#2852); no
/// Recent list (that is on Home and Open). The search covers both.
///
/// The personal listing is read on the first pass of each visit (the body's `appeared`), when the
/// folder setting differs from the one it was read for, and after Refresh; never on every pass,
/// as reading a big or synced folder would stall the window.
pub(super) fn show(ui: &mut Ui, app: &mut WordApp) {
    let ctx = ui.ctx().clone();
    heading(ui, "New");
    let mut query = std::mem::take(&mut app.backstage_state.query);
    let _ = TextField::search(label("Search for templates"), Bind::bound(&mut query)).placeholder(label("Search for templates")).show(ui);
    app.backstage_state.query = query.clone();
    let _ = Stack::new().gap(Gap::Section).fill_width().show(ui, |ui, cx| {
        let key = (app.session.prefs.user_templates_folder.clone(), app.services.templates_dir.clone());
        let stale = app.backstage_state.personal.as_ref().is_none_or(|l| l.key != key);
        if cx.appeared() || stale {
            app.backstage_state.personal = Some(read_listing(app));
        }
        let (folder, personal) = match &app.backstage_state.personal {
            Some(l) => (l.folder.clone(), l.templates.clone()),
            None => (None, Vec::new()),
        };
        make_templates(ui, app);
        let found = matching_templates(&query);
        let personal_found = matching_personal(&query, &personal);
        if cx.appeared() {
            // Asks the library once a visit when there is no list yet (Refresh asks again).
            app.backstage_state.org_unavailable = app.run("file.orgTemplates", json!({})).err();
        }
        let org = org_status(app, &query);
        let org_found = org["templates"].as_array().is_some_and(|t| !t.is_empty());
        if found.is_empty() && personal_found.is_empty() && !org_found && !query.trim().is_empty() {
            let _ = Notice::new(Tone::Neutral, label("No templates match your search.")).show(ui);
            return;
        }
        let store = thumbs::store(&ctx);
        let region = app.session.region();
        let (wide, high) = thumbs::page_aspect(&region);
        let source = thumbs::TemplateThumbs { region };
        if !found.is_empty() {
            let (store, source) = (&store, &source);
            let cards = template_cards(&found);
            let items = keyed(&cards, |t: &Template| t.id.clone()).with_text(|t| Cow::Borrowed(t.name.as_str()));
            let out = grid(label("Templates"), wide, high).show_items(ui, &items, &mut |id, _| {
                let Some(card) = cards.iter().find(|c| &c.id == id) else { return Tile::new(Label::Empty) };
                let thumb = ThumbKey::Template(card.id.clone());
                Tile::new(Label::from(card.name.clone()))
                    .thumb(ThumbAspect::new(wide, high), move |cx, rect| thumbs::paint(cx, rect, store, source, &thumb))
            });
            for id in activated(out.response.events) {
                let _ = app.run("file.new", json!({"template": id}));
                app.ui.backstage = false;
                app.canvas.focus_page_after_pass();
            }
        }
        organisation(ui, app, &org, &query, &ctx);
        // Personal: the user templates folder's templates; a folder per category, as in Word.
        let Some(folder) = folder else { return };
        if !query.trim().is_empty() && personal_found.is_empty() {
            return;
        }
        subheading(ui, "Personal");
        if clicked(&Button::new(label("Refresh")).id_salt("personal-refresh").tooltip(folder.to_string_lossy().into_owned()).show(ui)) {
            app.backstage_state.personal = Some(read_listing(app));
        }
        if let Some(error) = app.backstage_state.personal_error.clone() {
            super::error_line(ui, &error);
        }
        if personal.is_empty() {
            let _ = Notice::new(Tone::Neutral, label("Templates you save in your templates folder show up here.")).show(ui);
            let _ = Notice::new(Tone::Neutral, folder.to_string_lossy().into_owned()).show(ui);
            return;
        }
        let mut categories: Vec<&str> = Vec::new();
        for p in &personal_found {
            if !categories.contains(&p.category.as_str()) {
                categories.push(&p.category);
            }
        }
        for category in categories {
            let tiles: Vec<&PersonalTemplate> = personal_found.iter().filter(|p| p.category == category).collect();
            let items = keyed(&tiles, |p: &&PersonalTemplate| p.path.clone()).with_text(|p| Cow::Borrowed(p.label.as_str()));
            let name = if category.is_empty() { label("Personal templates") } else { Label::from(category.to_owned()) };
            let out = grid(name, PAGE_WIDE, PAGE_HIGH).id_salt(("personal-templates", category.to_owned())).show_items(ui, &items, &mut |path, _| {
                let Some(p) = tiles.iter().find(|p| &p.path == path) else { return Tile::new(Label::Empty) };
                Tile::new(Label::from(p.label.clone())).thumb(ThumbAspect::new(PAGE_WIDE, PAGE_HIGH), paint_personal_card).tooltip(p.path.clone())
            });
            for path in activated(out.response.events) {
                let failed = open_personal(app, &path).err();
                app.backstage_state.personal_error = failed;
            }
        }
    });
}

/// Template builder and Make a template from this document.
fn make_templates(ui: &mut Ui, app: &mut WordApp) {
    let _ = Row::new().gap(Gap::Item).show(ui, |ui, _| {
        if clicked(
            &Button::new(label("Template builder…"))
                .id_salt("template-builder")
                .tooltip(tl!("Make a Word template from your colours, fonts, logo, footer, cover page and starter content.").to_owned())
                .show(ui),
        ) {
            let _ = crate::dialogs::open(app, crate::dialogs::template_forms::BUILDER, &json!({}));
        }
        if clicked(
            &Button::new(label("Make a template from this document"))
                .id_salt("template-from-document")
                .tooltip(
                    tl!("Opens a copy with this document's styles, headers, footers, page setup and cover page, and without its body text.")
                        .to_owned(),
                )
                .show(ui),
        ) && app.run("file.templateFromDocument", json!({})).is_ok()
        {
            app.ui.backstage = false;
            app.canvas.focus_page_after_pass();
        }
    });
}

/// The library's templates for the client filter and the search.
fn org_status(app: &WordApp, query: &str) -> serde_json::Value {
    let client = app.backstage_state.org_client.clone();
    turaword_engine::cmd::org_templates::status(&app.session, Some(client.as_str()).filter(|c| !c.is_empty()), query)
}

/// Draws a library template's thumbnail from the PNG the server sent.
struct OrgThumbs {
    pngs: std::collections::HashMap<String, std::sync::Arc<Vec<u8>>>,
}

impl craft::ui::primitives::ThumbSource<ThumbKey> for OrgThumbs {
    fn revision(&self, key: &ThumbKey, _request: &craft::ui::primitives::ThumbRequest) -> craft::ui::primitives::Revision {
        match key {
            ThumbKey::Template(id) => craft::ui::primitives::Revision::of(&(id, self.pngs.get(id).map_or(0, |p| p.len()))),
            _ => craft::ui::primitives::Revision::new(0),
        }
    }

    fn render(&self, key: &ThumbKey, _request: &craft::ui::primitives::ThumbRequest) -> craft::ui::primitives::ThumbRender {
        let ThumbKey::Template(id) = key else { return craft::ui::primitives::ThumbRender::Blank };
        let Some(png) = self.pngs.get(id) else { return craft::ui::primitives::ThumbRender::Blank };
        match image::load_from_memory_with_format(png, image::ImageFormat::Png) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                craft::ui::primitives::ThumbRender::Ready(egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                ))
            }
            Err(_) => craft::ui::primitives::ThumbRender::Blank,
        }
    }
}

/// Organisation: the templates an administrator or template manager put in the organisation's
/// library, with a client filter; a click starts a new document from one.
fn organisation(ui: &mut Ui, app: &mut WordApp, org: &serde_json::Value, query: &str, ctx: &egui::Context) {
    use turaword_engine::cmd::org_templates;
    let templates = org["templates"].as_array().cloned().unwrap_or_default();
    let error = org["error"].as_str().map(str::to_string);
    let clients: Vec<String> =
        org["clients"].as_array().map(|c| c.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    if templates.is_empty() && clients.is_empty() && !query.trim().is_empty() {
        return;
    }
    subheading(ui, "Organisation");
    let _ = Row::new().gap(Gap::Item).show(ui, |ui, _| {
        if !clients.is_empty() {
            let mut entries = vec![Entry::new(String::new(), label("All clients"))];
            entries.extend(clients.iter().map(|c| Entry::new(c.clone(), Label::from(c.clone()))));
            let mut picked = app.backstage_state.org_client.clone();
            let _ = Select::new(label("Client"), Bind::bound(&mut picked), &entries).show(ui);
            app.backstage_state.org_client = picked;
        }
        if clicked(&Button::new(label("Refresh organisation templates")).id_salt("org-refresh").show(ui)) {
            app.backstage_state.org_unavailable = app.run("file.orgTemplates", json!({"refresh": true})).err();
        }
    });
    if org["busy"].as_bool() == Some(true) {
        let _ = Notice::new(Tone::Neutral, label("Getting the organisation's templates…")).show(ui);
    }
    if let Some(notice) = org["notice"].as_str() {
        let _ = Notice::new(Tone::Neutral, Label::from(tl!(notice).to_owned())).show(ui);
    }
    if let Some(e) = &error {
        super::error_line(ui, tl!(e));
    }
    // Not signed in, or no server: why there is no list.
    if let Some(why) = app.backstage_state.org_unavailable.clone() {
        let _ = Notice::new(Tone::Neutral, Label::from(tl!(&why).to_owned())).show(ui);
        return;
    }
    if templates.is_empty() {
        if error.is_none() && org["busy"].as_bool() != Some(true) {
            let _ = Notice::new(Tone::Neutral, label("Templates your organisation shares on the TuraOffice server show up here.")).show(ui);
        }
        return;
    }
    let pngs = templates
        .iter()
        .filter_map(|t| t["id"].as_str())
        .filter_map(|id| org_templates::thumbnail(&app.session, id).map(|png| (format!("org:{id}"), png)))
        .collect();
    let source = OrgThumbs { pngs };
    let store = thumbs::store(ctx);
    let items = keyed(&templates, |t: &serde_json::Value| t["id"].as_str().unwrap_or("").to_string())
        .with_text(|t| Cow::Owned(t["name"].as_str().unwrap_or("").to_string()));
    let out = grid(label("Organisation templates"), PAGE_WIDE, PAGE_HIGH).id_salt("org-templates").show_items(ui, &items, &mut |id, _| {
        let Some(t) = templates.iter().find(|t| t["id"].as_str() == Some(id.as_str())) else { return Tile::new(Label::Empty) };
        let name = t["name"].as_str().unwrap_or("").to_string();
        let tip = [t["client"].as_str().unwrap_or(""), t["category"].as_str().unwrap_or(""), t["description"].as_str().unwrap_or("")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let tile = Tile::new(Label::from(name)).tooltip(tip);
        if t["thumbnail"].as_bool() == Some(true) {
            let (store, source) = (&store, &source);
            let key = ThumbKey::Template(format!("org:{id}"));
            tile.thumb(ThumbAspect::new(PAGE_WIDE, PAGE_HIGH), move |cx, rect| thumbs::paint(cx, rect, store, source, &key))
        } else {
            tile.thumb(ThumbAspect::new(PAGE_WIDE, PAGE_HIGH), paint_personal_card)
        }
    });
    for id in activated(out.response.events) {
        if let Ok(r) = app.run("file.newFromOrgTemplate", json!({"id": id})) {
            if r["opened"].as_bool() == Some(true) {
                app.ui.backstage = false;
                app.canvas.focus_page_after_pass();
            } else {
                // The download is on its way: File closes when the document opens.
                app.backstage_state.org_opening = Some(app.session.document_id());
            }
        }
    }
    // A template that arrived while File was open.
    if let Some(before) = app.backstage_state.org_opening
        && !org_templates::busy(&app.session, "open")
    {
        app.backstage_state.org_opening = None;
        if app.session.document_id() != before {
            app.ui.backstage = false;
            app.canvas.focus_page_after_pass();
        }
    }
}
