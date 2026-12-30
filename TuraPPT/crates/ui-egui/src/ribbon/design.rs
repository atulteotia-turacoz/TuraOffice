use crate::{SlideApp, icons::Icon, theme};
use craft::behavior::{Selection, SelectionChange, keyed};
use craft::keymap::CommandRef;
use craft::menu::ribbon::{Gallery, GalleryFace, GalleryItem, GalleryMore, RibbonGroup, RibbonRow};
use craft::ui::buttons::{Arrangement, Button};
use craft::ui::contract::{
    Bind, BodyCx, CollectionEvent, PopupKind, Props as _, SelectMode, Show as _, ShowCollection as _, ShowContainer as _, Sizing, Trigger,
};
use craft::ui::display::Divider;
use craft::ui::fonts::FontRef;
use craft::ui::list::{ThumbAspect, ThumbSize};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::primitives::{ContentPainterCx, DocRun, DocText, FacePaint, PaintShape};
use craft::ui::style::DataColor;
use craft::ui::tile_grid::{CaptionPlace, PictureEdge, Tile, TileGrid, TileGroup};
use egui::{Color32, CornerRadius, Rect, Ui, pos2, vec2};
use serde_json::json;

/// The theme of the master the current slide (or the master shown in Slide Master view) uses.
fn current_theme(app: &SlideApp) -> Option<turappt_model::Theme> {
    let d = app.session.active()?;
    let mi = match d.selection.target {
        turappt_engine::Target::Master { master } | turappt_engine::Target::Layout { master, .. } => master,
        _ => d.current_slide().and_then(|s| d.doc.masters.iter().position(|m| m.layout(s.layout).is_some())).unwrap_or(0),
    };
    d.doc.masters.get(mi).or_else(|| d.doc.masters.first()).map(|m| m.theme.clone())
}

/// Opens the document design controls in the ribbon.
pub(crate) fn design(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    let builtin = turappt_model::theme::builtin_themes();
    let this = current_theme(app);
    // This Presentation: the deck's own theme leads the gallery when it is not one of ours (a
    // theme from an opened file or from Browse for Themes), as in PowerPoint.
    let own = this.as_ref().filter(|t| !builtin.iter().any(|b| b.name == t.name)).cloned();
    let themes: Vec<turappt_model::Theme> = own.iter().cloned().chain(builtin.iter().cloned()).collect();
    let current = this.as_ref().map(|t| t.name.clone()).unwrap_or_default();
    let names: Vec<_> = themes.iter().map(|t| t.name.clone()).collect();
    let labels: Vec<String> = themes
        .iter()
        .enumerate()
        .map(|(i, t)| if i == 0 && own.is_some() { crate::i18n::fmt(tl!("This Presentation: {name}"), &[("name", &t.name)]) } else { t.name.clone() })
        .collect();
    let paints: Vec<Box<dyn Fn(&ContentPainterCx, Rect) + '_>> = themes
        .iter()
        .map(|th| Box::new(move |cx: &ContentPainterCx, r| paint_theme_tile(cx, r, th)) as Box<dyn Fn(&ContentPainterCx, Rect)>)
        .collect();
    let items: Vec<_> = labels
        .iter()
        .zip(&paints)
        .enumerate()
        .map(|(i, (name, paint))| GalleryItem { key: i, label: name.clone().into(), face: GalleryFace::Paint(&**paint) })
        .collect();
    let selected = names.iter().position(|n| *n == current);
    let is_builtin = |i: usize| !(i == 0 && own.is_some());
    row.group(RibbonGroup::new("themes", tl!("Themes"), Icon::Themes.id().into()), |ui| {
        let mut more_pick = None;
        let mut more = |ui: &mut Ui, cx: &mut BodyCx<'_>| {
            if let Some(i) = grid_pick(ui, TileGrid::new(tl!("Themes")).card_columns(4), themes.len(), selected, |i| {
                let th = &themes[i];
                Tile::new(labels[i].clone()).thumb(ThumbAspect::new(3, 2), move |cx, r| paint_theme_tile(cx, r, th))
            }) {
                more_pick = Some(i);
                cx.request_close();
            }
        };
        let output = Gallery::new(tl!("Themes"), &items, selected.as_ref())
            .tiles(5, 2)
            .aspect(ThumbAspect::new(3, 2))
            .caption(CaptionPlace::Below)
            .more(GalleryMore::Body(&mut more))
            .show(ui);
        if let Some(i) = output.picked.or(more_pick).filter(|&i| is_builtin(i)) {
            let _ = app.run("design.theme", json!({"name": names[i]}));
        }
        // Right-click on a theme: Apply to All Slides or Apply to Selected Slides. The gallery
        // reports the request once; the theme it was made on is kept while the menu is open.
        let menu_id = ui.scope_id().with("theme-menu");
        if let Some(request) = &output.menu {
            ui.data_mut(|d| d.insert_temp(menu_id, request.key));
        }
        let asked: Option<usize> = ui.data(|d| d.get_temp(menu_id));
        if let Some(name) = asked.filter(|&i| is_builtin(i)).and_then(|i| names.get(i).cloned()) {
            let shown = Menu::context(tl!("Themes"), &output.response).show(ui, |ui, _| {
                if MenuItem::new(tl!("Apply to All Slides")).show(ui).ran {
                    let _ = app.run("design.theme", json!({"name": name, "apply": "all"}));
                }
                if MenuItem::new(tl!("Apply to Selected Slides")).show(ui).ran {
                    let _ = app.run("design.theme", json!({"name": name, "apply": "selected"}));
                }
            });
            if shown.closed.is_some() {
                ui.data_mut(|d| d.remove::<usize>(menu_id));
            }
        }
        // PLAN: plan error: design.browseTheme requires import data; the picker command is app.browseThemeDialog.
        Button::command("app.browseThemeDialog").label(tl!("Browse for Themes…")).icon(Icon::Themes.id()).show(ui);
    });
    if let Some(th) = this {
        let variants = turappt_model::theme::theme_variants(&th);
        let tiles: Vec<_> = variants.iter().map(|c| turappt_model::Theme { colors: c.clone(), ..th.clone() }).collect();
        let current = variants.iter().position(|c| c.colors == th.colors.colors);
        let paints: Vec<Box<dyn Fn(&ContentPainterCx, Rect) + '_>> = tiles
            .iter()
            .map(|th| Box::new(move |cx: &ContentPainterCx, r| paint_theme_tile(cx, r, th)) as Box<dyn Fn(&ContentPainterCx, Rect)>)
            .collect();
        let items: Vec<_> = tiles
            .iter()
            .zip(&paints)
            .enumerate()
            .map(|(i, (th, paint))| GalleryItem { key: i, label: th.colors.name.clone().into(), face: GalleryFace::Paint(&**paint) })
            .collect();
        row.group(RibbonGroup::new("variants", tl!("Variants"), Icon::Themes.id().into()), |ui| {
            if let Some(index) = Gallery::new(tl!("Variants"), &items, current.as_ref())
                .tiles(4, 2)
                .aspect(ThumbAspect::new(3, 2))
                .caption(CaptionPlace::Below)
                .show(ui)
                .picked
            {
                let _ = app.run("design.variant", json!({"index": index}));
            }
        });
    }
    row.group(RibbonGroup::new("theme-options", "Customize", Icon::Colors.id().into()), |ui| {
        ui.horizontal(|ui| {
            let button = Button::new(tl!("Colors")).icon(Icon::Colors.id()).arrangement(Arrangement::Stacked).popup(PopupKind::Menu).show(ui);
            // With 39 palettes the list scrolls: the customize item comes first so it is never below the fold.
            Menu::new(tl!("Colors")).opened_by(&button.response, Trigger::Click).show(ui, |ui, _| {
                if MenuItem::new(tl!("Customize Colors…")).show(ui).ran {
                    let _ = app.run("design.colors", json!({}));
                }
                Divider::horizontal().show(ui);
                for (i, cs) in turappt_model::theme::builtin_color_schemes().into_iter().enumerate() {
                    let colors = cs.colors;
                    let sample = FacePaint::new(i as u64, move |cx, r| {
                        cx.with_draw(|draw| {
                            for (k, color) in colors.iter().take(10).skip(2).enumerate() {
                                let rect = Rect::from_min_size(r.min + vec2(k as f32 * 12.0, 3.0), vec2(11.0, 14.0));
                                draw.data_fill(&PaintShape::Rect(rect, CornerRadius::ZERO), DataColor::new(theme::to_color32(*color)));
                            }
                        })
                    });
                    // PLAN: plan error: the widget MenuItem::new takes a label; the two-argument signature belongs to cloud-ui.
                    if MenuItem::new(cs.name.clone()).sample(ThumbAspect::new(48, 10), sample).show(ui).ran {
                        let _ = app.run("design.colors", json!({"name": cs.name}));
                    }
                }
            });
            let button = Button::new(tl!("Fonts")).icon(Icon::Fonts.id()).arrangement(Arrangement::Stacked).popup(PopupKind::Menu).show(ui);
            Menu::new(tl!("Fonts")).opened_by(&button.response, Trigger::Click).show(ui, |ui, _| {
                if MenuItem::new(tl!("Customize Fonts…")).show(ui).ran {
                    let _ = app.run("design.fonts", json!({}));
                }
                Divider::horizontal().show(ui);
                for fs in turappt_model::theme::builtin_font_schemes() {
                    if MenuItem::new(fs.name.clone()).detail(format!("{} / {}", fs.major.latin, fs.minor.latin)).show(ui).ran {
                        let _ = app.run("design.fonts", json!({"name": fs.name}));
                    }
                }
            });
            let button = Button::new(tl!("Effects")).icon(Icon::ShapeEffects.id()).arrangement(Arrangement::Stacked).popup(PopupKind::Menu).show(ui);
            Menu::new(tl!("Effects")).opened_by(&button.response, Trigger::Click).show(ui, |ui, _| {
                for fs in turappt_model::theme::builtin_format_schemes() {
                    if MenuItem::new(fs.name.clone()).show(ui).ran {
                        let _ = app.run("design.effects", json!({"name": fs.name}));
                    }
                }
            });
            let button = Button::new(tl!("Background\nStyles"))
                .icon(Icon::BackgroundStyles.id())
                .arrangement(Arrangement::Stacked)
                .popup(PopupKind::Menu)
                .show(ui);
            Menu::new(crate::i18n::t_flat("Background Styles")).opened_by(&button.response, Trigger::Click).show(ui, |ui, cx| {
                let scheme = app.color_scheme();
                let slots =
                    [turappt_color::SchemeSlot::Lt1, turappt_color::SchemeSlot::Lt2, turappt_color::SchemeSlot::Dk2, turappt_color::SchemeSlot::Dk1];
                let grid = TileGrid::new(crate::i18n::t_flat("Background Styles"))
                    .natural_height(true)
                    .card_columns(4)
                    .thumb_size(ThumbSize::Large)
                    .aspect(12.0 / 7.0)
                    .picture_edge(PictureEdge::Framed)
                    .caption(CaptionPlace::None);
                if let Some(index) = grid_pick(ui, grid, 12, None, |i| {
                    let base = theme::to_color32(scheme.get(slots[i % 4]));
                    let shade = match i / 4 {
                        0 => base,
                        1 => base.lerp_to_gamma(Color32::GRAY, 0.15),
                        _ => base.lerp_to_gamma(Color32::BLACK, 0.12),
                    };
                    let style = crate::i18n::fmt(tl!("Style {n}"), &[("n", (i + 1).to_string().as_str())]);
                    Tile::new(style.clone()).tooltip(style).thumb(ThumbAspect::new(12, 7), move |cx, r| {
                        cx.with_draw(|draw| draw.data_fill(&PaintShape::Rect(r, CornerRadius::same(2)), DataColor::new(shade)));
                    })
                }) {
                    let _ = app.run("design.background", json!({"style": index + 1, "all": true}));
                    cx.request_close();
                }
                if MenuItem::new(tl!("Reset Slide Background")).show(ui).ran {
                    let _ = app.run("design.background", json!({"reset": true}));
                }
            });
        });
    });
    row.group(RibbonGroup::new("slide-size", tl!("Slide Size"), Icon::SlideSize.id().into()), |ui| {
        ui.horizontal(|ui| {
            let button = Button::new(tl!("Slide\nSize")).icon(Icon::SlideSize.id()).arrangement(Arrangement::Stacked).popup(PopupKind::Menu).show(ui);
            Menu::new(tl!("Slide Size")).opened_by(&button.response, Trigger::Click).show(ui, |ui, _| {
                for (label, preset) in [("Standard (4:3)", "standard"), ("Widescreen (16:9)", "widescreen")] {
                    if MenuItem::new(tl!(label)).show(ui).ran {
                        let _ = app.run("design.slideSize", json!({"preset": preset}));
                    }
                }
                if MenuItem::new(tl!("Page Setup…")).show(ui).ran {
                    app.open_dialog("slideSize", json!({}));
                }
            });
            Button::command(CommandRef::with_params("view.pane", json!({"pane": "background"})))
                .label(tl!("Format\nBackground"))
                .icon(Icon::FormatBackground.id())
                .arrangement(Arrangement::Stacked)
                .show(ui);
        });
    });
    row.group(RibbonGroup::new("designer", tl!("Design Ideas"), Icon::DesignIdeas.id().into()), |ui| {
        Button::command(CommandRef::with_params("view.pane", json!({"pane": "designer"})))
            .label(tl!("Design\nIdeas"))
            .icon(Icon::DesignIdeas.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
}

/// Paints a theme as its title slide looks: the background, the decoration of its design, "Aa"
/// in its heading colour and a strip of its accents, with the interface's border role.
pub fn paint_theme_tile(cx: &ContentPainterCx<'_>, r: Rect, th: &turappt_model::Theme) {
    use turappt_color::SchemeSlot;
    let slot = |s: SchemeSlot| match s {
        SchemeSlot::Bg1 => SchemeSlot::Lt1,
        SchemeSlot::Bg2 => SchemeSlot::Lt2,
        SchemeSlot::Tx1 => SchemeSlot::Dk1,
        SchemeSlot::Tx2 => SchemeSlot::Dk2,
        s => s,
    };
    let color = |s: SchemeSlot| theme::to_color32(th.colors.get(slot(s)));
    let design = turappt_model::theme_design::theme_design(&th.name);
    let bg = design.and_then(|d| d.title_bg.or(d.master_bg)).map_or(color(SchemeSlot::Lt1), |b| match b.to {
        Some(to) => color(b.from).lerp_to_gamma(color(to), 0.5),
        None => color(b.from),
    });
    let fg = DataColor::new(color(SchemeSlot::Dk1));
    cx.with_draw(|draw| {
        let outline = PaintShape::Rect(r, CornerRadius::same(2));
        draw.data_fill(&outline, DataColor::new(bg));
        if let Some(d) = design {
            let decos = d.title.iter().chain(d.master.iter().filter(|_| !d.title_hides_master));
            let (sx, sy) = (r.width() / 960.0, r.height() / 540.0);
            for deco in decos {
                let [x, y, w, h] = deco.rect.map(|v| v as f32);
                let fill = color(deco.slot).gamma_multiply((deco.alpha as f32 / 100_000.0).clamp(0.0, 1.0));
                let rect = Rect::from_min_size(r.min + vec2(x * sx, y * sy), vec2((w * sx).max(1.0), (h * sy).max(1.0))).intersect(r);
                if !rect.is_positive() {
                    continue;
                }
                let shape = if deco.preset == "ellipse" {
                    // Clipped to the tile, the circle of the design stands as its visible part.
                    let full = Rect::from_min_size(r.min + vec2(x * sx, y * sy), vec2(w * sx, h * sy));
                    let radius = full.width().min(full.height()) / 2.0;
                    let c = full.center();
                    let points: Vec<_> = (0..48)
                        .map(|k| {
                            let a = k as f32 / 48.0 * std::f32::consts::TAU;
                            let p = c + vec2(a.cos(), a.sin()) * radius;
                            pos2(p.x.clamp(r.min.x, r.max.x), p.y.clamp(r.min.y, r.max.y))
                        })
                        .collect();
                    PaintShape::Polygon(points)
                } else {
                    PaintShape::Rect(rect, CornerRadius::ZERO)
                };
                draw.data_fill(&shape, DataColor::new(fill));
            }
        }
        let runs = [DocRun::new("Aa", FontRef::proportional(), r.height() * 0.38, fg)];
        draw.doc(Rect::from_min_max(r.min + vec2(8.0, r.height() * 0.23), r.max), &DocText::new(&runs));
        let width = (r.width() - 16.0) / 6.0;
        for (k, color) in th.colors.colors.iter().skip(4).take(6).enumerate() {
            let bar = Rect::from_min_size(pos2(r.min.x + 8.0 + k as f32 * width, r.max.y - 11.0), vec2(width - 1.5, 5.0));
            draw.data_fill(&PaintShape::Rect(bar, CornerRadius::ZERO), DataColor::new(theme::to_color32(*color)));
        }
        draw.stroke(&outline, craft::ui::primitives::StrokeWidth::Thin, draw.role(|c| c.line.border));
    });
}

/// Shows a single-choice grid and returns only the choice made by this pass's input.
pub(super) fn grid_pick<'a>(
    ui: &mut Ui,
    grid: TileGrid<'a, usize>,
    count: usize,
    current: Option<usize>,
    mut tile: impl FnMut(usize) -> Tile<'a>,
) -> Option<usize> {
    let keys: Vec<_> = (0..count).collect();
    let source = keyed(&keys, |i| *i);
    let selection = Selection::new(current.into_iter().collect(), current, current);
    let output = grid
        .select(SelectMode::Single)
        .allow_empty(false)
        .slow_click_rename(false)
        .selection(Bind::given(selection))
        .sizing(Sizing::Content)
        .show_items(ui, &source, &mut |key, _| tile(*key));
    let mut picked = None;
    for event in output.response.events {
        match event {
            CollectionEvent::Activate(key) => picked = Some(key),
            CollectionEvent::Selection { change, .. } => match change {
                SelectionChange::Set(keys) => picked = keys.last().copied(),
                SelectionChange::Toggle(key) => picked = (current != Some(key)).then_some(key),
                SelectionChange::Clear => picked = None,
                _ => {}
            },
            _ => {}
        }
    }
    picked
}

/// Builds consecutive tile groups with header keys outside the tiles' index range.
pub(super) fn tile_groups(sections: &[(&str, usize)]) -> Vec<TileGroup<usize>> {
    let tile_count: usize = sections.iter().map(|(_, count)| count).sum();
    let mut start = 0;
    sections
        .iter()
        .enumerate()
        .map(|(i, (label, count))| {
            let group = TileGroup::new(tile_count + i, start, *count, *label);
            start += count;
            group
        })
        .collect()
}
