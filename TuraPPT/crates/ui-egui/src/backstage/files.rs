use std::borrow::Cow;

use craft::behavior::{Selection, keyed};
use craft::ui::buttons::{Button, ControlPlace, Link};
use craft::ui::contract::{
    ActivateOn, Bind, BodyCx, CollectionEvent, LeastWidth, Props as _, SelectMode, Show as _, ShowCollection as _, ShowContainer as _, Sizing,
    clicked,
};
use craft::ui::display::{Divider, Picture, PictureSize, Shade, Text};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::list::{List, ListRow, ThumbAspect, ThumbSize};
use craft::ui::runtime::env::with_env;

use craft::ui::sections::{HeaderStrength, Section};
use craft::ui::shell::{RecentFile, RecentList, RecentRemove, StartAction};
use craft::ui::style::TypeRole;
use craft::ui::text::TextField;
use craft::ui::tile_grid::{CaptionPlace, CaptionType, GridZoom, Tile, TileGrid};

use super::{Backstage, Icon, Outcome, Page, SlideApp, Ui, Value, json};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum NewChoice {
    Blank,
    Theme(String),
    Sample,
    Template(String),
    /// A file in the organization's templates folder.
    File(String),
}

struct NewTile {
    key: NewChoice,
    label: String,
    detail: String,
    theme: Option<turappt_model::Theme>,
}

impl NewTile {
    fn blank() -> Self {
        Self { key: NewChoice::Blank, label: tl!("Blank Presentation").into(), detail: String::new(), theme: None }
    }
}

fn theme_tiles(query: &str, limit: usize, blank: bool) -> Vec<NewTile> {
    let query = query.trim().to_lowercase();
    let mut tiles = Vec::new();
    if blank {
        tiles.push(NewTile::blank());
    }
    let themes = turappt_model::theme::builtin_themes();
    tiles.extend(themes.iter().filter(|theme| query.is_empty() || theme.name.to_lowercase().contains(&query)).take(limit).map(|theme| NewTile {
        key: NewChoice::Theme(theme.name.clone()),
        label: theme.name.clone(),
        detail: String::new(),
        theme: Some(theme.clone()),
    }));
    if (query.is_empty() || "sample deck northern lights".contains(&query)) && tiles.len() - usize::from(blank) < limit {
        tiles.push(NewTile {
            key: NewChoice::Sample,
            label: tl!("Sample deck: Northern Lights").into(),
            detail: String::new(),
            theme: themes.into_iter().find(|theme| theme.name == "TuraPPT"),
        });
    }
    tiles
}

fn template_tiles(query: &str, limit: usize) -> Vec<NewTile> {
    let themes = turappt_model::theme::builtin_themes();
    turappt_engine::templates::matching(query)
        .into_iter()
        .take(limit)
        .map(|starter| NewTile {
            key: NewChoice::Template(starter.name.to_owned()),
            label: starter.name.to_owned(),
            detail: starter.summary.to_owned(),
            theme: themes.iter().find(|theme| theme.name == starter.theme).cloned(),
        })
        .collect()
}

/// The organization's templates matching `query`, at most `limit`.
fn organization_tiles(app: &SlideApp, query: &str, limit: usize) -> Vec<NewTile> {
    let query = query.trim().to_lowercase();
    app.policy
        .templates
        .iter()
        .map(|path| (crate::policy::template_name(path), path))
        .filter(|(name, _)| query.is_empty() || name.to_lowercase().contains(&query))
        .take(limit)
        .map(|(name, path)| NewTile { key: NewChoice::File(path.to_string_lossy().into_owned()), label: name, detail: String::new(), theme: None })
        .collect()
}

/// "Turacoz templates", or "Organization templates" when the policy names no organization.
fn organization_heading(app: &SlideApp) -> String {
    if app.policy.organization.is_empty() {
        tl!("Organization templates").to_owned()
    } else {
        crate::i18n::fmt(tl!("{organization} templates"), &[("organization", &app.policy.organization)])
    }
}

/// The organization's name and logo, as the policy gives them, on Home.
fn organization_banner(app: &SlideApp, ui: &mut Ui) {
    if app.policy.organization.is_empty() && app.policy.logo.is_none() {
        return;
    }
    Row::new().show(ui, |ui, _| {
        if let Some(logo) = app.policy.logo.clone() {
            let image = move || (*logo).clone();
            let _ = Picture::new(app.policy.organization.clone(), LOGO_TEXTURE, &image).extent(PictureSize::Thumb(ThumbSize::Small)).show(ui);
        }
        if !app.policy.organization.is_empty() {
            let _ = Text::new(app.policy.organization.clone()).role(TypeRole::Heading).show(ui);
        }
    });
}

/// The texture key of the organization's logo.
const LOGO_TEXTURE: u64 = 0x7475_7261_6c6f_676f;

/// Production's New and Home pages show a theme's picture 160 wide, against the card thumbnail's 128.
const THEME_ZOOM: f64 = 1.25;

/// The blank presentation's picture against the card thumbnail: production's New page shows it 200 wide.
const BLANK_ZOOM: f64 = 1.5625;

/// Shows `tiles` as pictures with their names under them in body text, on two lines before a long name is cut; `zoom`
/// scales the card thumbnail.
fn show_tiles(app: &mut SlideApp, ui: &mut Ui, label: &'static str, tiles: &[NewTile], zoom: f64) {
    let source = keyed(tiles, |tile: &NewTile| tile.key.clone()).with_text(|tile| Cow::Borrowed(tile.label.as_str()));
    let grid = TileGrid::<NewChoice>::new(tl!(label))
        .select(SelectMode::Single)
        .activate(ActivateOn::Click)
        .caption(CaptionPlace::BelowWrapped)
        .caption_type(CaptionType::Body)
        .zoom(GridZoom::Fixed(zoom))
        .aspect(16.0 / 9.0)
        .sizing(Sizing::FillWidth)
        .natural_height(true);
    let out = grid.show_items(ui, &source, &mut |key, _| {
        let Some(tile) = tiles.iter().find(|tile| &tile.key == key) else {
            return Tile::new("");
        };
        let theme = tile.theme.as_ref();
        let face = Tile::new(tile.label.clone()).thumb(ThumbAspect::new(16, 9), move |cx, rect| match theme {
            Some(theme) => crate::ribbon::paint_theme_tile(cx, rect, theme),
            None => {
                // The thumbnail depicts document paper, independently of the interface theme.
                cx.data_shapes([
                    egui::Shape::rect_filled(rect, 0.0, egui::Color32::WHITE),
                    egui::Shape::rect_stroke(rect, 0.0, egui::Stroke::new(1.0, egui::Color32::from_gray(200)), egui::StrokeKind::Inside),
                ]);
            }
        });
        if matches!(&tile.key, NewChoice::Template(_)) { face.tooltip(tile.detail.clone()) } else { face }
    });
    for event in out.response.events {
        if let CollectionEvent::Activate(choice) = event {
            match choice {
                NewChoice::Blank => {
                    let _ = app.run("file.new", json!({}));
                }
                NewChoice::Theme(name) => {
                    let _ = app.run("file.new", json!({"theme": name}));
                }
                NewChoice::Template(name) => {
                    let _ = app.run("file.new", json!({"template": name}));
                }
                NewChoice::File(path) => {
                    let _ = app.run("file.new", json!({"fromFile": path}));
                }
                NewChoice::Sample => {
                    if let Err(error) = turappt_engine::sample::open_sample(&mut app.session) {
                        app.set_status(error.to_string());
                    }
                }
            }
        }
    }
}

/// A template of the organisation's library on File › New.
pub(crate) struct OrgTile {
    pub id: String,
    pub label: String,
    /// Category and description, as the tooltip.
    pub detail: String,
    pub picture: Option<egui::TextureHandle>,
}

/// The tiles of one client's templates; the id of the one chosen.
pub(crate) fn show_org_tiles(ui: &mut Ui, client: &str, tiles: &[OrgTile]) -> Option<String> {
    let source = keyed(tiles, |tile: &OrgTile| tile.id.clone()).with_text(|tile| Cow::Borrowed(tile.label.as_str()));
    let label = if client.is_empty() { tl!("Other templates").to_string() } else { client.to_string() };
    let grid = TileGrid::<String>::new(label)
        .select(SelectMode::Single)
        .activate(ActivateOn::Click)
        .caption(CaptionPlace::BelowWrapped)
        .caption_type(CaptionType::Body)
        .zoom(GridZoom::Fixed(THEME_ZOOM))
        .aspect(16.0 / 9.0)
        .sizing(Sizing::FillWidth)
        .natural_height(true);
    let out = grid.show_items(ui, &source, &mut |key, _| {
        let Some(tile) = tiles.iter().find(|tile| &tile.id == key) else {
            return Tile::new("");
        };
        let picture = tile.picture.clone();
        let face = Tile::new(tile.label.clone()).thumb(ThumbAspect::new(16, 9), move |cx, rect| {
            // The thumbnail depicts the slide, independently of the interface theme.
            let mut shapes = vec![egui::Shape::rect_filled(rect, 0.0, egui::Color32::WHITE)];
            if let Some(tex) = &picture {
                let [w, h] = tex.size();
                let (w, h) = (w.max(1) as f32, h.max(1) as f32);
                let k = (rect.width() / w).min(rect.height() / h);
                let fit = egui::Rect::from_center_size(rect.center(), egui::vec2(w * k, h * k));
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                shapes.push(egui::Shape::image(tex.id(), fit, uv, egui::Color32::WHITE));
            }
            shapes.push(egui::Shape::rect_stroke(rect, 0.0, egui::Stroke::new(1.0, egui::Color32::from_gray(200)), egui::StrokeKind::Inside));
            cx.data_shapes(shapes);
        });
        if tile.detail.is_empty() { face } else { face.tooltip(tile.detail.clone()) }
    });
    out.response.events.into_iter().find_map(|e| match e {
        CollectionEvent::Activate(id) => Some(id),
        _ => None,
    })
}

/// File name and folder of a recent path, split as text without reading the file.
pub fn split_path(path: &str) -> (String, String) {
    let p = std::path::Path::new(path);
    let name = p.file_name().and_then(std::ffi::OsStr::to_str).unwrap_or(path).to_string();
    let folder = p.parent().and_then(std::path::Path::to_str).unwrap_or("").to_string();
    (name, folder)
}

fn recent_files(app: &mut SlideApp, query: &str) -> Vec<RecentFile> {
    let query = query.trim().to_lowercase();
    // Filtering precedes RecentList's limit: alpha, beta, alpha2 with query alpha and limit two keeps both matches.
    let paths: Vec<String> =
        app.ui.recent.iter().filter(|path| query.is_empty() || split_path(path).0.to_lowercase().contains(&query)).cloned().collect();
    paths
        .into_iter()
        .map(|path| {
            let file = RecentFile::new(&path, split_path(&path).0);
            if app.recent_exists(&path) { file } else { file.note(tl!("(missing)")) }
        })
        .collect()
}

fn recent_empty(query: &str) -> String {
    if query.trim().is_empty() {
        tl!("Presentations you open show up here. Use Open to browse for one.").into()
    } else {
        crate::i18n::fmt(tl!("No recent presentations match “{query}”."), &[("query", query.trim())])
    }
}

/// Applies Recent-list actions and reports an immediate open, so the page can close itself
/// even when the active document is unchanged (#2661). Background opens close it on adoption.
fn recent_actions(app: &mut SlideApp, actions: Vec<StartAction>) -> bool {
    let mut opened = false;
    for action in actions {
        match action {
            StartAction::OpenRecent(path) => {
                opened |= app.request_path_open(&path.to_string_lossy());
            }
            StartAction::RemoveRecent(path) => {
                let _ = app.run("app.forgetRecent", json!({"path": path.to_string_lossy()}));
            }
            StartAction::ClearRecent => app.ui.recent.clear(),
            #[cfg(not(target_arch = "wasm32"))]
            StartAction::RevealRecent(path) if craft::platform::open::CAN_REVEAL => {
                // PLAN: assumed SlideApp::reveal_file(&mut self, path: std::path::PathBuf) (shell-w11)
                app.reveal_file(path);
            }
            _ => {}
        }
    }
    opened
}

/// Home is also the start screen when no presentation is open.
pub(super) fn home(app: &mut SlideApp, ui: &mut Ui, _cx: &mut BodyCx<'_>, bs: &mut Backstage, out: &mut Outcome) {
    Row::new().show(ui, |ui, _| {
        // PLAN: assumed assets/app-icon/turappt-mark.svg (dialogs-w18)
        let _ = Picture::svg(tl!("TuraPPT"), include_bytes!("../../../../assets/app-icon/turappt-mark.svg"))
            .extent(PictureSize::Thumb(ThumbSize::Medium))
            .show(ui);
        let _ = Text::new(tl!("TuraPPT")).role(TypeRole::Display).show(ui);
    });
    organization_banner(app, ui);
    // Plain page headings, as the New page's, with the link to the rest at their end.
    let heading = |title: &'static str| Section::fixed(tl!(title)).strength(HeaderStrength::Heading).quiet_header();
    let organization = organization_tiles(app, "", 5);
    if !organization.is_empty() {
        let title = organization_heading(app);
        Section::fixed(title)
            .strength(HeaderStrength::Heading)
            .quiet_header()
            .controls(|ui, _| {
                if clicked(&Link::new(tl!("More templates")).show(ui)) {
                    out.page = Some(Page::New);
                }
            })
            .show(ui, |ui, _| show_tiles(app, ui, "Organization templates", &organization, THEME_ZOOM));
    }
    heading("New")
        .controls(|ui, _| {
            if clicked(&Link::new(tl!("More themes")).show(ui)) {
                out.page = Some(Page::New);
            }
        })
        .show(ui, |ui, _| show_tiles(app, ui, "New presentations", &theme_tiles("", 5, true), THEME_ZOOM));
    heading("Templates")
        .controls(|ui, _| {
            if clicked(&Link::new(tl!("More templates")).show(ui)) {
                out.page = Some(Page::New);
            }
        })
        .show(ui, |ui, _| show_tiles(app, ui, "Starter templates", &template_tiles("", 3), THEME_ZOOM));
    let files = recent_files(app, &bs.query);
    let empty = recent_empty(&bs.query);
    let shown = RecentList::new(&files)
        .remove(RecentRemove::Always)
        .max_recent(8)
        .empty(empty)
        .controls(|ui, _| {
            let _ = TextField::search(tl!("Search for a file"), Bind::bound(&mut bs.query)).placeholder(tl!("Search for a file")).show(ui);
        })
        .show(ui);
    if recent_actions(app, shown.actions) {
        out.close = true;
    }
    if app.ui.recent.len() > 8 && clicked(&Link::new(tl!("More presentations")).show(ui)) {
        out.page = Some(Page::Open);
    }
    let _ = Link::new(tl!("Report an issue")).url(turappt_engine::links::DISCORD).show(ui);
}

/// A blank presentation, every matching theme and the starter templates.
pub(super) fn new_page(app: &mut SlideApp, ui: &mut Ui, _cx: &mut BodyCx<'_>, bs: &mut Backstage) {
    show_tiles(app, ui, "Blank presentation", &[NewTile::blank()], BLANK_ZOOM);
    let _ = Divider::horizontal().show(ui);
    let _ = TextField::search(tl!("Search for themes and templates"), Bind::bound(&mut bs.query))
        .placeholder(tl!("Search for themes and templates"))
        .show(ui);
    let query = bs.query.clone();
    let library = crate::org_templates_ui::section(app, ui, &query, &mut bs.org_templates);
    crate::org_templates_ui::make_row(app, ui);
    let organization = organization_tiles(app, &bs.query, usize::MAX);
    if !organization.is_empty() {
        let _ = Text::new(organization_heading(app)).role(TypeRole::Heading).show(ui);
        show_tiles(app, ui, "Organization templates", &organization, THEME_ZOOM);
    }
    let themes = theme_tiles(&bs.query, usize::MAX, false);
    let templates = template_tiles(&bs.query, usize::MAX);
    show_tiles(app, ui, "Themes", &themes, THEME_ZOOM);
    if bs.query.trim().is_empty() || !templates.is_empty() {
        let _ = Text::new(tl!("Templates")).role(TypeRole::Heading).show(ui);
        show_tiles(app, ui, "Starter templates", &templates, THEME_ZOOM);
    }
    if themes.is_empty() && templates.is_empty() && organization.is_empty() && !library {
        let _ =
            Text::new(crate::i18n::fmt(tl!("No themes or templates match “{query}”."), &[("query", bs.query.trim())])).shade(Shade::Muted).show(ui);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Place {
    Recent,
    /// Presentations kept on the TuraOffice server.
    TuraOffice,
    Browse,
}

/// Shows `add` as a page's own list of places beside its content (Open's places, Export's tasks): its rows take the
/// side menu's large place rows.
pub(super) fn in_places<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    with_env(
        ui,
        |overrides| {
            overrides.values.set(ControlPlace::SideMenu);
        },
        add,
    )
}

/// The places to open from and the full list of matching recent presentations.
pub(super) fn open_page(app: &mut SlideApp, ui: &mut Ui, _cx: &mut BodyCx<'_>, bs: &mut Backstage, out: &mut Outcome) {
    Row::new().fill_width().show(ui, |ui, _| {
        Stack::new().least_width(LeastWidth::SideMenu).show(ui, |ui, _| {
            let places = [Place::Recent, Place::TuraOffice, Place::Browse];
            let source = keyed(&places, |place: &Place| *place);
            let shown_place = if app.cloud.open_turaoffice { Place::TuraOffice } else { Place::Recent };
            let shown = in_places(ui, |ui| {
                List::new(tl!("Open from"))
                    .select(SelectMode::Single)
                    .selection(Bind::given(Selection::single(shown_place)))
                    .activate(ActivateOn::Click)
                    .sizing(Sizing::FillWidth)
                    .natural_height(true)
                    .show_items(ui, &source, &mut |place, _| match place {
                        Place::Recent => ListRow::new(tl!("Recent")).icon(Icon::Recent.id().into()),
                        Place::TuraOffice => ListRow::new(tl!("TuraOffice")).icon(Icon::Share.id().into()),
                        Place::Browse => ListRow::new(tl!("Browse")).icon(Icon::OpenFolder.id().into()),
                    })
            });
            for event in shown.events {
                match event {
                    CollectionEvent::Activate(Place::Browse) => {
                        let _ = app.run("app.openDialog", json!({}));
                    }
                    CollectionEvent::Activate(Place::TuraOffice) => {
                        app.cloud.open_turaoffice = true;
                        // Fetched again each time the place is chosen.
                        app.cloud.asked_list = false;
                    }
                    CollectionEvent::Activate(Place::Recent) => app.cloud.open_turaoffice = false,
                    _ => {}
                }
            }
            if app.session.recovery_dir.is_some() && clicked(&Button::new(tl!("Recover Unsaved Presentations")).show(ui)) {
                match app.run("file.recovery.open", json!({})) {
                    Ok(value) if value.get("opened").and_then(Value::as_array).is_some_and(|opened| opened.is_empty()) => {
                        app.set_status(tl!("There are no unsaved presentations to recover"));
                    }
                    _ => {}
                }
            }
        });
        let _ = Divider::vertical().show(ui);
        Stack::new().fill_width().show(ui, |ui, _| {
            if app.cloud.open_turaoffice {
                super::share::open_list(app, ui);
                return;
            }
            // A search box keeps one width while its query changes, as production's does, not its text's.
            Row::new().show(ui, |ui, _| {
                Stack::new().least_width(LeastWidth::Palette).show(ui, |ui, _| {
                    let _ = TextField::search(tl!("Search for a file"), Bind::bound(&mut bs.query))
                        .placeholder(tl!("Search for a file"))
                        .sizing(Sizing::FillWidth)
                        .show(ui);
                });
            });
            let files = recent_files(app, &bs.query);
            let shown = RecentList::new(&files)
                .remove(RecentRemove::Always)
                .heading(tl!("Presentations"))
                .heading_sections()
                .empty(recent_empty(&bs.query))
                .show(ui);
            if recent_actions(app, shown.actions) {
                out.close = true;
            }
        });
    });
}
