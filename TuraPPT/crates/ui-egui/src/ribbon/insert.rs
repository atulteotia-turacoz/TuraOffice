use super::galleries::{Fl, kurbo_flatten, layout_gallery, shapes_gallery};
use super::view::zoom_menu;
use super::{Icon, SlideApp, states};
use craft::keymap::CommandRef;
use craft::menu::ribbon::{RibbonGroup, RibbonRow};
use craft::pages::ui::TableSizePicker;
use craft::ui::buttons::{Arrangement, Button, SplitButton, SplitMenu};
use craft::ui::contract::{Bind, BodyCx, Entry, MemoKey, MemoProps, Props as _, Show as _, ShowContainer as _, TooltipSpec, Trigger};
use craft::ui::display::Divider;
use craft::ui::layout_components::Stack;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::pickers::{IconPicker, IconPickerGroup, IconPickerGroups, IconPickerItem, IconPickerSearch};
use craft::ui::popover::Popover;
use craft::ui::primitives::{Glyph, IconSpec};
use craft::ui::runtime::access::PopupKind;
use craft::ui::runtime::commands;
use craft::ui::style::UiTokens;
use craft::ui::text::TextField;
use egui::{Color32, Rect, Ui, pos2};
use serde_json::json;
use std::sync::OnceLock;
use turappt_engine::ToolKind;

fn photo_album_button(app: &mut SlideApp, ui: &mut Ui) {
    let entries = [
        Entry::new("insert.photoAlbum", tl!("New Photo Album…")).enabled(commands::resolve(ui.ctx(), "insert.photoAlbum").enabled),
        Entry::new("insert.photoAlbumEdit", tl!("Edit Photo Album…")).enabled(commands::resolve(ui.ctx(), "insert.photoAlbumEdit").enabled),
    ];
    let picked = SplitButton::command("insert.photoAlbum", SplitMenu::Entries(&entries))
        .label(tl!("Photo Album"))
        .icon(Icon::Picture.id())
        .arrangement(Arrangement::Stacked)
        .arrow_label(tl!("Photo Album options"))
        .show(ui);
    if let Some(id) = picked.chosen {
        let _ = app.run(id, json!({}));
    }
}

/// Opens the groups for inserting slide content.
pub(crate) fn insert(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    row.group(RibbonGroup::new("slides", tl!("Slides"), Icon::NewSlide.id().into()), |ui| {
        SplitButton::<()>::command("slide.new", SplitMenu::Body(Box::new(|ui, cx| layout_gallery(app, ui, cx, "slide.new", 0.0))))
            .icon(Icon::NewSlide.id())
            .arrangement(Arrangement::Stacked)
            .arrow_label(crate::i18n::fmt(tl!("{name} options"), &[("name", crate::i18n::t_flat("New Slide").as_str())]))
            .show(ui);
    });
    row.group(RibbonGroup::new("tables", tl!("Tables"), Icon::Table.id().into()), |ui| {
        let button = Button::new(tl!("Table"))
            .icon(Icon::Table.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.table").enabled)
            .show(ui);
        Menu::new(crate::i18n::fmt(tl!("{name} options"), &[("name", tl!("Table"))])).opened_by(&button.response, Trigger::Click).show(
            ui,
            |ui, cx| {
                if let Some((rows, columns)) = TableSizePicker::new(tl!("Insert Table")).show(ui).picked {
                    let _ = app.run("insert.table", json!({"rows": rows, "cols": columns}));
                    cx.request_close();
                }
                Divider::horizontal().show(ui);
                if MenuItem::new(tl!("Insert Table…")).show(ui).ran {
                    app.open_dialog("table", json!({}));
                    cx.request_close();
                }
                MenuItem::command(states::tool_ref(&ToolKind::Shape { preset: turappt_engine::tools::DRAW_TABLE.into() }, false))
                    .label(tl!("Draw Table"))
                    .show(ui);
            },
        );
    });
    row.group(RibbonGroup::new("pictures", tl!("Images"), Icon::Picture.id().into()), |ui| {
        Button::command("app.insertPictureDialog").label(tl!("Pictures")).icon(Icon::Picture.id()).arrangement(Arrangement::Stacked).show(ui);
        photo_album_button(app, ui);
        Button::new(tl!("Screenshot"))
            .icon(Icon::Screenshot.id())
            .arrangement(Arrangement::Stacked)
            .enabled(false)
            .tooltip(TooltipSpec::new(tl!("Screenshot")).disabled_text(tl!("Screenshot (not available yet)")))
            .show(ui);
    });
    row.group(RibbonGroup::new("illustrations", "Illustrations", Icon::Shapes.id().into()), |ui| {
        let shapes = Button::new(tl!("Shapes"))
            .icon(Icon::Shapes.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "shape.insert").enabled)
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(tl!("Shapes")).opened_by(&shapes.response, Trigger::Click).show(ui, |ui, cx| {
            if let Some(preset) = shapes_gallery(ui, cx) {
                let tool = states::tool_ref(&ToolKind::Shape { preset: preset.into() }, false);
                let _ = app.run(&tool.id, tool.params);
                cx.request_close();
            }
        });
        let icons = Button::new(tl!("Icons"))
            .icon(Icon::Icons.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.icon").enabled)
            .popup(PopupKind::Dialog)
            .show(ui);
        Popover::new(tl!("Icons"), Bind::kept()).overlay(|overlay| overlay.opened_by(&icons.response, Trigger::Click)).show(ui, |ui, cx| {
            icons_popup(app, ui, cx);
        });
        for (provider, label, icon) in [("openverse", "Online Pictures", Icon::Picture), ("iconify", "Online Icons", Icon::Icons)] {
            if Button::new(tl!(label)).icon(icon.id()).arrangement(Arrangement::Stacked).show(ui).clicked() {
                app.online_ui.provider = provider.into();
                let _ = app.run("view.pane", json!({"pane": "online"}));
            }
        }
        let diagram = Button::new(tl!("Diagram"))
            .icon(Icon::SmartArt.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.smartArt").enabled)
            .popup(PopupKind::Dialog)
            .tooltip(TooltipSpec::new(tl!("Insert a diagram or infographic: lists, processes, timelines, cycles, hierarchies, matrices, comparisons, statistics and clinical layouts.")))
            .show(ui);
        Popover::new(tl!("Diagram"), Bind::kept()).overlay(|overlay| overlay.opened_by(&diagram.response, Trigger::Click)).show(ui, |ui, cx| {
            diagram_popup(app, ui, cx);
        });
        let chart = Button::new(tl!("Chart"))
            .icon(Icon::Chart.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.chart").enabled)
            .popup(PopupKind::Menu)
            .show(ui);
        let entries: Vec<_> = chart_menu_types()
            .into_iter()
            .map(|kind| match kind {
                Some(kind) => Entry::new(format!("{kind:?}"), kind.label()),
                None => Entry::separator(),
            })
            .collect();
        if let Some(kind) = Menu::new("Chart types").opened_by(&chart.response, Trigger::Click).pick(ui, &entries).picked {
            let _ = app.run("insert.chart", json!({"type": kind}));
        }
    });
    row.group(RibbonGroup::new("links", tl!("Links"), Icon::Link.id().into()), |ui| {
        let zoom = Button::new(tl!("Zoom"))
            .icon(Icon::Zoom.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.zoom").enabled)
            .popup(PopupKind::Dialog)
            .show(ui);
        Popover::new("Zoom destinations", Bind::kept()).overlay(|overlay| overlay.opened_by(&zoom.response, Trigger::Click)).show(ui, |ui, cx| {
            zoom_menu(app, ui, cx);
        });
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "hyperlink"})))
            .label(tl!("Link"))
            .icon(Icon::Link.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
        let action = Button::new(tl!("Action"))
            .icon(Icon::Action.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.actionButton").enabled)
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(crate::i18n::fmt(tl!("{name} options"), &[("name", tl!("Action"))])).opened_by(&action.response, Trigger::Click).show(
            ui,
            |ui, cx| {
                for kind in ["back", "forward", "beginning", "end", "home", "information", "return", "movie", "document", "sound", "help", "custom"] {
                    MenuItem::command(CommandRef::with_params("insert.actionButton", json!({"kind": kind})))
                        .label(crate::i18n::fmt(tl!("Action Button: {kind}"), &[("kind", kind)]))
                        .show(ui);
                }
                Divider::horizontal().show(ui);
                let has_selection = app.session.active().is_some_and(|s| !s.selection.shapes.is_empty());
                if MenuItem::new(tl!("Action Settings…")).enabled(has_selection).show(ui).ran {
                    app.open_dialog("action", json!({}));
                    cx.request_close();
                }
            },
        );
    });
    row.group(RibbonGroup::new("comments", tl!("Comments"), Icon::Comment.id().into()), |ui| {
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "comment"})))
            .label(tl!("Comment"))
            .icon(Icon::Comment.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
    row.group(RibbonGroup::new("text", tl!("Text"), Icon::TextBox.id().into()), |ui| {
        Button::command("insert.textBox").icon(Icon::TextBox.id()).arrangement(Arrangement::Stacked).show(ui);
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "headerFooter"})))
            .label(crate::i18n::t_flat("Header & Footer"))
            .icon(Icon::HeaderFooter.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
        let decorative = Button::new(tl!("Decorative Text"))
            .icon(Icon::WordArt.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.wordArt").enabled)
            .show(ui);
        Menu::new("Decorative Text styles").opened_by(&decorative.response, Trigger::Click).show(ui, |ui, _| {
            for style in 0..6 {
                MenuItem::command(CommandRef::with_params("insert.wordArt", json!({"style": style})))
                    .label(crate::i18n::fmt(tl!("Decorative Text style {n}"), &[("n", (style + 1).to_string().as_str())]))
                    .show(ui);
            }
        });
        Button::command("insert.dateTime").icon(Icon::DateTime.id()).arrangement(Arrangement::Stacked).show(ui);
        Button::command("insert.slideNumber").icon(Icon::SlideNumber.id()).arrangement(Arrangement::Stacked).show(ui);
    });
    row.group(RibbonGroup::new("symbols", tl!("Symbols"), Icon::Symbol.id().into()), |ui| {
        for (id, icon, label) in [("equation", Icon::Equation, "Equation"), ("symbol", Icon::Symbol, "Symbol")] {
            Button::command(CommandRef::with_params("app.dialog", json!({"id": id})))
                .label(tl!(label))
                .icon(icon.id())
                .arrangement(Arrangement::Stacked)
                .show(ui);
        }
    });
    row.group(RibbonGroup::new("media", tl!("Media"), Icon::Video.id().into()), |ui| {
        Button::command("app.insertVideoDialog").label(tl!("Video")).icon(Icon::Video.id()).arrangement(Arrangement::Stacked).show(ui);
        Button::command("app.insertAudioDialog").label(tl!("Audio")).icon(Icon::Audio.id()).arrangement(Arrangement::Stacked).show(ui);
    });
    row.group(RibbonGroup::new("citations", tl!("Citations"), Icon::Link.id().into()), |ui| {
        Button::command(CommandRef::with_params("view.pane", json!({"pane": "citations"})))
            .label(tl!("Insert Citation"))
            .icon(Icon::Link.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Stack::new().show(ui, |ui, _| {
            Button::command("cite.refresh").label(tl!("Refresh")).icon(Icon::ResetSlide.id()).show(ui);
            Button::command("cite.bibliography").label(tl!("Bibliography")).icon(Icon::Numbering.id()).show(ui);
        });
    });
    row.group(RibbonGroup::new("canva", tl!("Canva"), Icon::Share.id().into()), |ui| {
        if Button::new(tl!("Insert from Canva"))
            .icon(Icon::Picture.id())
            .arrangement(Arrangement::Stacked)
            .tooltip(TooltipSpec::new(tl!("Connect your own Canva account, then insert your designs as pictures or slides")))
            .show(ui)
            .clicked()
        {
            let _ = app.run("view.pane", json!({"pane": "canva"}));
        }
        Stack::new().show(ui, |ui, _| {
            for (label, command) in
                [("Open in Canva", "canva.open"), ("Create a Design in Canva", "canva.create"), ("Bring Back from Canva", "canva.bringBack")]
            {
                if Button::new(tl!(label)).icon(Icon::Share.id()).show(ui).clicked() {
                    let _ = app.run("view.pane", json!({"pane": "canva"}));
                    if let Err(e) = app.run(command, json!({})) {
                        app.set_status(e);
                    }
                }
            }
        });
    });
    row.group(RibbonGroup::new("meeting", tl!("Meeting"), Icon::Audio.id().into()), |ui| {
        Button::command(CommandRef::with_params("view.pane", json!({"pane": "minutes"})))
            .label(tl!("Minutes of Meeting"))
            .icon(Icon::Table.id())
            .arrangement(Arrangement::Stacked)
            .tooltip(TooltipSpec::new(tl!("Transcribe a recording and make minutes-of-meeting slides")))
            .show(ui);
    });
}

fn icons_popup(app: &mut SlideApp, ui: &mut Ui, cx: &mut BodyCx<'_>) {
    static GLYPHS: OnceLock<Vec<IconGlyph>> = OnceLock::new();
    static SET_KEYS: OnceLock<Vec<String>> = OnceLock::new();
    let glyphs = GLYPHS.get_or_init(|| turappt_engine::icons::icons().iter().map(|icon| IconGlyph { name: icon.name, filled: false }).collect());
    // The filled set's keys carry its prefix: a few of its names are also stroke icons' labels.
    let set_keys = SET_KEYS.get_or_init(|| turappt_engine::icon_set::ICONS.iter().map(|icon| format!("{SET_PREFIX}{}", icon.name)).collect());
    let mut groups: Vec<IconPickerGroup<&'static str>> = Vec::new();
    let mut push = |category: &str, item: IconPickerItem<&'static str>| {
        let at = match groups.iter().position(|group| group.name == category) {
            Some(at) => at,
            None => {
                groups.push(IconPickerGroup::new(category.to_string(), Vec::new()));
                groups.len() - 1
            }
        };
        groups[at].items.push(item);
    };
    for (icon, glyph) in turappt_engine::icons::icons().iter().zip(glyphs) {
        push(icon.category, IconPickerItem::new(icon.name, icon.label).keywords(vec![icon.label.to_lowercase()]).icon(IconSpec::glyph(glyph)));
    }
    static SET_GLYPHS: OnceLock<Vec<IconGlyph>> = OnceLock::new();
    let set_glyphs =
        SET_GLYPHS.get_or_init(|| turappt_engine::icon_set::ICONS.iter().map(|icon| IconGlyph { name: icon.name, filled: true }).collect());
    for ((icon, glyph), key) in turappt_engine::icon_set::ICONS.iter().zip(set_glyphs).zip(set_keys) {
        let mut words: Vec<String> = icon.keywords.split_whitespace().map(str::to_string).collect();
        words.push(icon.name.to_string());
        words.push(icon.style.id().to_string());
        if icon.style == turappt_engine::icon_set::IconStyle::Line {
            words.push("outline".to_string());
        }
        push(tl!(icon.category.label()), IconPickerItem::new(key.as_str(), tl!(icon.name)).keywords(words).icon(IconSpec::glyph(glyph)));
    }
    // The library scrolls its own rows under the search field, showing as many rows as production's 420-point list.
    if let Some(name) = IconPicker::new(tl!("Icons"), Bind::given(None), &groups)
        .group_display(IconPickerGroups::FlatWhileSearching)
        .search(IconPickerSearch::KeepsQuery)
        .empty(tl!("No icons match."))
        .max_rows(12)
        .columns(9)
        .show(ui)
        .picked
    {
        let params = match name.strip_prefix(SET_PREFIX) {
            Some(set_name) => json!({"name": set_name, "set": "tura"}),
            None => json!({"name": name}),
        };
        let _ = app.run("insert.icon", params);
        cx.request_close();
    }
}

/// Insert › Diagram: every layout by category under a search field; a pick inserts it with its
/// sample outline and opens the Text Pane.
fn diagram_popup(app: &mut SlideApp, ui: &mut Ui, cx: &mut BodyCx<'_>) {
    TextField::new(tl!("Search diagrams"), Bind::bound(&mut app.ui.diagram_search)).placeholder(tl!("Search diagrams")).show(ui);
    let query = app.ui.diagram_search.clone();
    let pick = super::galleries::LayoutPick { cmd: "insert.smartArt", extra: json!({}), current: "", style: "", colors: "", nodes: None };
    super::galleries::smartart_gallery_matching(app, ui, cx, pick, &query);
    if Button::new(tl!("Diagram from items…")).show(ui).clicked() {
        let _ = app.run("app.dialog", json!({"id": "smartart"}));
        cx.request_close();
    }
}

/// The picker key prefix of an icon of the filled set.
const SET_PREFIX: &str = "tura:";

struct IconGlyph {
    name: &'static str,
    /// An icon of the filled set (`turappt_engine::icon_set`), not a stroke icon.
    filled: bool,
}

impl MemoProps for IconGlyph {
    fn key(&self, key: &mut MemoKey) {
        key.feed_hash(&(self.name, self.filled));
    }
}

impl Glyph for IconGlyph {
    fn paint(&self, painter: &egui::Painter, _tokens: &UiTokens, rect: Rect, color: Color32, _mirrored: bool) {
        if self.filled {
            paint_filled(painter, rect, self.name, color);
            return;
        }
        let Some(icon) = turappt_engine::icons::find(self.name) else { return };
        let Some(outline) = turappt_engine::icons::outline(self.name) else { return };
        let mut path = outline.clone();
        let view = turappt_engine::icons::VIEW;
        path.apply_affine(turappt_geom::Affine::scale_non_uniform(rect.width().max(1.0) as f64 / view, rect.height().max(1.0) as f64 / view));
        let width = (rect.width() * icon.stroke as f32 / view as f32).clamp(1.0, 3.5);
        let stroke_path = |points: Vec<egui::Pos2>, closed: bool| {
            if points.len() > 1 {
                if !closed {
                    painter.circle_filled(points[0], width / 2.0, color);
                    painter.circle_filled(points[points.len() - 1], width / 2.0, color);
                }
                painter.add(egui::Shape::Path(egui::epaint::PathShape {
                    points,
                    closed,
                    fill: Color32::TRANSPARENT,
                    stroke: egui::epaint::PathStroke::new(width, color),
                }));
            }
        };
        let mut points = Vec::new();
        kurbo_flatten(&path, |element| match element {
            Fl::Move(x, y) => {
                stroke_path(std::mem::take(&mut points), false);
                points.push(pos2(rect.min.x + x as f32, rect.min.y + y as f32));
            }
            Fl::Line(x, y) => points.push(pos2(rect.min.x + x as f32, rect.min.y + y as f32)),
            Fl::Close => stroke_path(std::mem::take(&mut points), true),
        });
        stroke_path(points, false);
    }
}

/// The chart types in the Insert Chart and Change Chart Type menus: the main ones, a separator
/// (`None`), then the Office 2016 types not already listed.
pub(super) fn chart_menu_types() -> Vec<Option<turappt_model::chart::ChartType>> {
    use turappt_model::chart::ChartType;
    let mut v: Vec<Option<ChartType>> = ChartType::MAIN.iter().copied().map(Some).collect();
    v.push(None);
    v.extend(ChartType::OFFICE_2016.iter().copied().filter(|k| !ChartType::MAIN.contains(k)).map(Some));
    v
}

/// Paints the filled-set icon `name` into `rect`: each piece's triangles by the even-odd rule.
fn paint_filled(painter: &egui::Painter, rect: Rect, name: &str, color: Color32) {
    let Some(icon) = turappt_engine::icon_set::icon(name) else { return };
    let pieces = turappt_engine::icon_set::placed(icon, rect.min.x, rect.min.y, rect.width(), rect.height());
    let mut mesh = egui::epaint::Mesh::default();
    for piece in &pieces {
        for tri in turappt_engine::icon_set::fill_triangles(piece) {
            let base = mesh.vertices.len() as u32;
            for [x, y] in tri {
                mesh.colored_vertex(pos2(x, y), color);
            }
            mesh.add_triangle(base, base + 1, base + 2);
        }
    }
    if !mesh.is_empty() {
        painter.add(mesh);
    }
}
