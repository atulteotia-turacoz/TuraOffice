use super::arrange::arrange_group;
use super::galleries::cref_param;
use super::picture_format::style_grid;
use super::states;
use crate::panels::color_row::{color_menu, take_color_answer};
use crate::{SlideApp, icons::Icon};
use craft::menu::ribbon::{Gallery, GalleryFace, GalleryItem, GalleryMore, RibbonGroup, RibbonRow};
use craft::ui::buttons::{Arrangement, Button, IconButton, SplitButton, SplitMenu, ToggleButton};
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, BodyCx, Entry, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::controls::disclosure::DisclosureGlyph;
use craft::ui::display::Divider;
use craft::ui::form::Field;
use craft::ui::layout_components::{Row, Stack};
use craft::ui::list::{ThumbAspect, ThumbSize};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::primitives::{ContentPainterCx, DataWidth, IconMark, IconSpec, PaintShape};
use craft::ui::runtime::access::PopupKind;
use craft::ui::runtime::commands::CommandRef;
use craft::ui::runtime::env::{LengthUnits, UnitKind};
use craft::ui::style::DataColor;
use craft::ui::text::{NumberField, StepArrows};
use craft::ui::tile_grid::{ColumnRule, TileGrid};
use egui::{Color32, CornerRadius, Rect, pos2, vec2};
use serde_json::{Value, json};
use turappt_model::{ColorRef, ShapeKind};

/// Opens table style options, shading, borders and drawing tools.
pub(crate) fn table_design(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    let table = app.session.active().and_then(|doc| {
        doc.selected_shapes().into_iter().find_map(|shape| match &shape.kind {
            ShapeKind::Table(table) => Some(table.clone()),
            _ => None,
        })
    });
    row.group(RibbonGroup::new("table.options", "Table Style Options", Icon::Borders.id().into()), |ui| {
        let flags = table.as_ref().map(|t| [t.first_row, t.first_col, t.last_row, t.last_col, t.band_row, t.band_col]).unwrap_or_default();
        let options = [
            ("Header Row", "headerRow", flags[0]),
            ("First Column", "firstColumn", flags[1]),
            ("Total Row", "totalRow", flags[2]),
            ("Last Column", "lastColumn", flags[3]),
            ("Banded Rows", "bandedRows", flags[4]),
            ("Banded Columns", "bandedColumns", flags[5]),
        ];
        Stack::new().show(ui, |ui, _| {
            for pair in options.chunks(2) {
                Row::new().show(ui, |ui, _| {
                    for &(label, key, flag) in pair {
                        if let Some(&value) = Checkbox::new(Bind::given(flag)).label(tl!(label)).show(ui).value() {
                            let _ = app.run("table.options", json!({(key): value}));
                        }
                    }
                });
            }
        });
    });
    row.group(RibbonGroup::new("table.styles", "Table Styles", Icon::QuickStyles.id().into()), |ui| {
        let styles = turappt_model::table::table_styles();
        let sc = app.color_scheme();
        let current = table.as_ref().map(|t| t.style.clone()).unwrap_or_default();
        let quick: Vec<_> = styles.iter().filter(|(id, _)| id.starts_with("medium2") || id == "none" || id == "grid").take(8).collect();
        let paints: Vec<_> = quick
            .iter()
            .map(|(id, _)| {
                let sc = &sc;
                move |cx: &ContentPainterCx<'_>, rect| paint_table_style(cx, rect, id, sc)
            })
            .collect();
        let items: Vec<_> = quick
            .iter()
            .zip(&paints)
            .map(|((id, label), paint)| GalleryItem { key: id.clone(), label: label.clone().into(), face: GalleryFace::Paint(paint) })
            .collect();
        let mut more_pick = None;
        let mut body = |ui: &mut egui::Ui, cx: &mut BodyCx<'_>| {
            // Every style as a grid of swatches the size of the ribbon's, six to a row.
            let grid =
                TileGrid::new("Table Styles").card_columns(6).column_rule(ColumnRule::Exactly(6)).thumb_size(ThumbSize::Large).natural_height(true);
            if let Some(style) =
                style_grid(ui, grid, &styles, Some(&current), ThumbAspect::new(48, 36), |cx, rect, id| paint_table_style(cx, rect, id, &sc))
            {
                more_pick = Some(style);
                cx.request_close();
            }
        };
        let out = Gallery::<String>::new("Table Styles", &items, Some(&current))
            .tiles(8, 4)
            .aspect(ThumbAspect::new(48, 40))
            .more(GalleryMore::Body(&mut body))
            .show(ui);
        if let Some(style) = out.picked.or(more_pick) {
            let _ = app.run("table.style", json!({"style": style}));
        }
    });
    let shading_key = "ribbon.tableDesign.shading";
    // Answers outlive the menu body. Taking them outside group measurement consumes each once across repeated passes.
    if let Some(pick) = take_color_answer(app, shading_key) {
        apply_shading(app, pick);
    }
    row.group(RibbonGroup::new("table.shading", "Shading", Icon::Shading.id().into()), |ui| {
        let accent = app.color_scheme().get(turappt_color::SchemeSlot::Accent1);
        let accent = Color32::from_rgb(accent.r, accent.g, accent.b);
        // A small swatch split on the group's top row, as the font colour's.
        Stack::new().show(ui, |ui, _| {
            SplitButton::<()>::command(
                CommandRef::with_params("table.cellFill", json!({"color": "accent1"})),
                SplitMenu::Body(Box::new(|ui, cx| {
                    if let Some(pick) = color_menu(app, ui, cx, shading_key, Some("No Fill")) {
                        apply_shading(app, pick);
                    }
                })),
            )
            .label(tl!("Shading"))
            .icon(IconSpec::svg(Icon::Shading.id()).with_mark(IconMark::bar(DataColor::from(accent))))
            .icon_only()
            .show(ui);
        });
    });
    let pen_key = "ribbon.tableDesign.penColor";
    if let Some(Some(color)) = take_color_answer(app, pen_key) {
        app.table_pen["color"] = cref_param(&color);
    }
    row.group(RibbonGroup::new("table.borders", "Borders", Icon::Borders.id().into()), |ui| {
        let opener = Button::new(tl!("Borders"))
            .icon(Icon::Borders.id())
            .arrangement(Arrangement::Stacked)
            .trailing_icon(DisclosureGlyph::menu_button())
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(tl!("Borders")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
            let pen = app.table_pen.clone();
            for (label, which) in [
                ("No Border", "none"),
                ("All Borders", "all"),
                ("Outside Borders", "outside"),
                ("Inside Borders", "inside"),
                ("Top Border", "top"),
                ("Bottom Border", "bottom"),
                ("Left Border", "left"),
                ("Right Border", "right"),
                ("Inside Horizontal Border", "insideH"),
                ("Inside Vertical Border", "insideV"),
                ("Diagonal Down Border", "diagDown"),
                ("Diagonal Up Border", "diagUp"),
            ] {
                let mut params = pen.clone();
                params["which"] = json!(which);
                if MenuItem::command(CommandRef::with_params("table.borders", params)).icon(Icon::Borders.id()).label(tl!(label)).show(ui).ran {
                    cx.request_close();
                }
            }
        });
    });
    row.group(RibbonGroup::new("table.draw", "Draw Borders", Icon::Pencil.id().into()), |ui| {
        pen_controls(app, ui, pen_key);
        for (icon, label, kind) in draw_borders() {
            ToggleButton::command(states::tool_ref(&kind, true)).icon(icon.id()).label(tl!(label)).arrangement(Arrangement::Stacked).show(ui);
        }
    });
    text_effects_group(app, row);
}

/// The pen the Borders menu and the Draw Table tool draw with: its style, weight and colour, as
/// three menus stacked in the Draw Borders group.
fn pen_controls(app: &mut SlideApp, ui: &mut egui::Ui, pen_key: &str) {
    let pen = app.table_pen.clone();
    Stack::new().show(ui, |ui, _| {
        let dash_now = pen.get("dash").and_then(Value::as_str).unwrap_or("solid").to_owned();
        let styles = [("Solid", "solid"), ("Dash", "dash"), ("Dot", "sysDot"), ("Dash Dot", "dashDot"), ("Long Dash", "lgDash")];
        let shown = styles.iter().find(|(_, d)| *d == dash_now).map_or("Solid", |(l, _)| l);
        let opener = Button::new(tl!(shown))
            .tooltip(tl!("Pen Style"))
            .description(tl!("Pen Style"))
            .trailing_icon(DisclosureGlyph::menu_button())
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(tl!("Pen Style")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
            let entries: Vec<_> = styles.into_iter().map(|(label, dash)| Entry::new(dash.to_owned(), tl!(label)).checked(dash_now == dash)).collect();
            if let Some(dash) = Menu::inline(tl!("Pen Style")).values().pick(ui, &entries).picked {
                app.table_pen["dash"] = json!(dash);
                cx.request_close();
            }
        });
        let width_now = pen.get("width").and_then(Value::as_f64).unwrap_or(1.0);
        let opener = Button::new(format!("{width_now} pt"))
            .tooltip(tl!("Pen Weight"))
            .description(tl!("Pen Weight"))
            .trailing_icon(DisclosureGlyph::menu_button())
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(tl!("Pen Weight")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
            let entries: Vec<_> = [0.25, 0.5, 0.75, 1.0, 1.5, 2.25, 3.0, 4.5, 6.0]
                .into_iter()
                .map(|width| Entry::new(width, format!("{width} pt")).checked(width_now == width))
                .collect();
            if let Some(width) = Menu::inline(tl!("Pen Weight")).values().pick(ui, &entries).picked {
                app.table_pen["width"] = json!(width);
                cx.request_close();
            }
        });
        let opener = Button::new(tl!("Pen Color"))
            .icon(IconSpec::svg(Icon::FontColor.id()))
            .trailing_icon(DisclosureGlyph::menu_button())
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(tl!("Pen Color")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
            if let Some(Some(color)) = color_menu(app, ui, cx, pen_key, None) {
                app.table_pen["color"] = cref_param(&color);
            }
        });
    });
}

/// Table Design › Text Effects: fill, outline and effects for the text of the selected cells (the
/// whole table when no cells are selected), through the text formatting commands.
fn text_effects_group(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    for (key, command) in [("ribbon.tableDesign.textFill", "format.color"), ("ribbon.tableDesign.textOutline", "format.textOutline")] {
        if let Some(pick) = take_color_answer(app, key) {
            let _ = app.run(command, json!({"color": pick.as_ref().map(cref_param)}));
        }
    }
    row.group(RibbonGroup::new("table.textEffects", "Text Effects", Icon::TextEffects.id().into()), |ui| {
        Stack::new().show(ui, |ui, _| {
            for (label, icon, key, command, none) in [
                ("Text Fill", Icon::TextFill, "ribbon.tableDesign.textFill", "format.color", None),
                ("Text Outline", Icon::TextOutline, "ribbon.tableDesign.textOutline", "format.textOutline", Some("No Outline")),
            ] {
                let opener = Button::new(tl!(label)).icon(icon.id()).trailing_icon(DisclosureGlyph::menu_button()).popup(PopupKind::Menu).show(ui);
                Menu::new(tl!(label)).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
                    if let Some(pick) = color_menu(app, ui, cx, key, none) {
                        let _ = app.run(command, json!({"color": pick.as_ref().map(cref_param)}));
                    }
                });
            }
            let opener = Button::new(tl!("Text Effects"))
                .icon(Icon::TextEffects.id())
                .trailing_icon(DisclosureGlyph::menu_button())
                .popup(PopupKind::Menu)
                .show(ui);
            Menu::new(tl!("Text Effects")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
                for (heading, rows) in TEXT_EFFECTS {
                    MenuItem::heading(tl!(heading)).show(ui);
                    for (label, params) in rows {
                        let params: Value = serde_json::from_str(params).unwrap_or(Value::Null);
                        if MenuItem::command(CommandRef::with_params("format.textEffects", params)).label(tl!(label)).show(ui).ran {
                            cx.request_close();
                        }
                    }
                }
            });
        });
    });
}

/// The Text Effects menu: a heading and its rows, each a label and `format.textEffects` params.
pub(super) const TEXT_EFFECTS: [(&str, &[(&str, &str)]); 3] = [
    ("Shadow", &[("No Shadow", r#"{"shadow":"none"}"#), ("Outer Shadow", r#"{"shadow":"outer"}"#)]),
    (
        "Glow",
        &[
            ("No Glow", r#"{"glow":"none"}"#),
            ("Glow: 5 pt", r#"{"glow":{"color":"accent1","radius":5}}"#),
            ("Glow: 10 pt", r#"{"glow":{"color":"accent1","radius":10}}"#),
        ],
    ),
    (
        "Reflection",
        &[
            ("No Reflection", r#"{"reflection":"none"}"#),
            ("Tight Reflection", r#"{"reflection":"tight"}"#),
            ("Half Reflection", r#"{"reflection":"half"}"#),
        ],
    ),
];

/// The Draw Borders group's toggles.
pub(super) fn draw_borders() -> [(Icon, &'static str, turappt_engine::ToolKind); 2] {
    use turappt_engine::ToolKind;
    use turappt_engine::tools::{DRAW_TABLE, TABLE_ERASER};
    [
        (Icon::Pencil, "Draw Table", ToolKind::Shape { preset: DRAW_TABLE.into() }),
        (Icon::Eraser, "Eraser", ToolKind::Shape { preset: TABLE_ERASER.into() }),
    ]
}

fn apply_shading(app: &mut SlideApp, pick: Option<ColorRef>) {
    let params = pick.map_or_else(|| json!({"none": true}), |color| json!({"color": cref_param(&color)}));
    let _ = app.run("table.cellFill", params);
}

fn paint_table_style(cx: &ContentPainterCx<'_>, r: Rect, id: &str, sc: &turappt_color::ColorScheme) {
    let slot = match id.rsplit('-').next().unwrap_or("accent1") {
        "accent2" => turappt_color::SchemeSlot::Accent2,
        "accent3" => turappt_color::SchemeSlot::Accent3,
        "accent4" => turappt_color::SchemeSlot::Accent4,
        "accent5" => turappt_color::SchemeSlot::Accent5,
        "accent6" => turappt_color::SchemeSlot::Accent6,
        "tx1" => turappt_color::SchemeSlot::Dk1,
        _ => turappt_color::SchemeSlot::Accent1,
    };
    let accent = sc.get(slot);
    let a = Color32::from_rgb(accent.r, accent.g, accent.b);
    let kind = id.split('-').next().unwrap_or("");
    cx.with_draw(|d| {
        for row in 0..4 {
            let y = r.min.y + row as f32 * r.height() / 4.0;
            let rr = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), r.height() / 4.0));
            let c = match (kind, row) {
                ("none", _) | ("grid", _) => Color32::WHITE,
                ("light1", 0) | ("light2", _) => Color32::WHITE,
                ("dark1", 0) => Color32::BLACK,
                ("dark1", _) => a.lerp_to_gamma(Color32::BLACK, 0.3),
                (_, 0) => a,
                (_, k) if k % 2 == 1 => a.lerp_to_gamma(Color32::WHITE, 0.6),
                _ => a.lerp_to_gamma(Color32::WHITE, 0.8),
            };
            d.data_fill(&PaintShape::Rect(rr, CornerRadius::ZERO), DataColor::from(c));
            d.stroke(
                &PaintShape::Path(vec![rr.left_bottom(), rr.right_bottom()]),
                DataWidth::points(0.5),
                DataColor::from(if kind == "grid" { Color32::GRAY } else { Color32::WHITE }),
            );
        }
        if kind == "grid" || kind == "light2" {
            d.stroke(
                &PaintShape::Rect(r, CornerRadius::ZERO),
                DataWidth::points(0.8),
                DataColor::from(if kind == "grid" { Color32::GRAY } else { a }),
            );
        }
    });
}

/// What the Table Layout tab reads from the selection: the table, its current cell (the edited
/// one, the top-left of a selected range, or the first) and its drawn size.
struct LayoutState {
    cell: (usize, usize),
    row_height: f64,
    col_width: f64,
    size: (f64, f64),
}

fn layout_state(app: &SlideApp) -> Option<LayoutState> {
    let st = app.session.active()?;
    let id = st
        .selection
        .text
        .as_ref()
        .filter(|t| t.cell.is_some())
        .map(|t| t.shape)
        .or(st.selection.cells.map(|c| c.0))
        .or_else(|| st.selection.shapes.first().copied())?;
    let sh = st.shape(id)?;
    let ShapeKind::Table(t) = &sh.kind else { return None };
    let cell = st
        .selection
        .text
        .as_ref()
        .and_then(|t| t.cell)
        .or(st.selection.cells.filter(|c| c.0 == id).map(|(_, a, b)| (a.0.min(b.0), a.1.min(b.1))))
        .unwrap_or((0, 0));
    let frame = turappt_engine::cmd::table::table_frame(st, sh)?;
    Some(LayoutState {
        cell,
        row_height: frame.heights.get(cell.0).copied().unwrap_or_default(),
        col_width: t.cols.get(cell.1).copied().unwrap_or_default(),
        size: (frame.width(), frame.height()),
    })
}

fn lengths(app: &SlideApp) -> LengthUnits {
    let shown = match app.session.prefs.units {
        turappt_geom::Unit::Inches => UnitKind::Inches,
        turappt_geom::Unit::Centimeters => UnitKind::Centimetres,
        turappt_geom::Unit::Points => UnitKind::Points,
        turappt_geom::Unit::Pixels => UnitKind::Pixels,
    };
    LengthUnits::new(UnitKind::Points, shown, 72.0)
}

/// A length field of the ribbon: `label` (English, translated here) over the value in points;
/// the committed value in points.
fn length_field(ui: &mut egui::Ui, label: &'static str, salt: &'static str, value: Option<f64>, units: LengthUnits) -> Option<f64> {
    let label = tl!(label);
    let mut field = Field::new(label).id_salt(salt).show(ui, |ui, _| {
        NumberField::length(label, Bind::given(value), units)
            .step_arrows(StepArrows::Trailing)
            .enabled(value.is_some())
            .show(ui)
            .events
            .committed()
            .copied()
            .flatten()
    });
    field.settle(|_, value| value.take()).flatten().filter(|v| v.is_finite() && *v > 0.0)
}

/// The Table Layout tab's groups, as PowerPoint's: Table, Rows & Columns, Merge, Cell Size,
/// Alignment, Table Size and Arrange.
pub(crate) fn table_layout(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    let state = layout_state(app);
    let units = lengths(app);
    row.group(RibbonGroup::new("table.table", "Table", Icon::Table.id().into()), |ui| {
        let opener = Button::new(tl!("Select"))
            .icon(Icon::SelectionPane.id())
            .arrangement(Arrangement::Stacked)
            .trailing_icon(DisclosureGlyph::menu_button())
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(tl!("Select")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
            for (label, what) in [("Select Cell", "cell"), ("Select Column", "column"), ("Select Row", "row"), ("Select Table", "table")] {
                if MenuItem::command(CommandRef::with_params("table.select", json!({"what": what}))).label(tl!(label)).show(ui).ran {
                    cx.request_close();
                }
            }
        });
        ToggleButton::command("view.tableGridlines")
            .icon(Icon::Gridlines.id())
            .label(tl!("View\nGridlines"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
    row.group(RibbonGroup::new("table.rows", "Rows & Columns", Icon::InsertAbove.id().into()), |ui| {
        let opener = Button::new(tl!("Delete"))
            .icon(Icon::DeleteTable.id())
            .arrangement(Arrangement::Stacked)
            .trailing_icon(DisclosureGlyph::menu_button())
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(tl!("Delete")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
            for (label, id) in delete_menu() {
                if MenuItem::command(id).icon(Icon::DeleteTable.id()).label(tl!(label)).show(ui).ran {
                    cx.request_close();
                }
            }
        });
        for (icon, label, id) in [
            (Icon::InsertAbove, "Insert\nAbove", "table.insertRowAbove"),
            (Icon::InsertBelow, "Insert\nBelow", "table.insertRowBelow"),
            (Icon::InsertLeft, "Insert\nLeft", "table.insertColumnLeft"),
            (Icon::InsertRight, "Insert\nRight", "table.insertColumnRight"),
        ] {
            Button::command(id).icon(icon.id()).label(tl!(label)).arrangement(Arrangement::Stacked).show(ui);
        }
    });
    row.group(RibbonGroup::new("table.merge", "Merge", Icon::MergeCells.id().into()), |ui| {
        for (icon, label, id) in [(Icon::MergeCells, "Merge\nCells", "table.merge"), (Icon::SplitCells, "Split\nCells", "table.split")] {
            Button::command(id).icon(icon.id()).label(tl!(label)).arrangement(Arrangement::Stacked).show(ui);
        }
    });
    row.group(RibbonGroup::new("table.distribute", "Cell Size", Icon::DistributeV.id().into()), |ui| {
        Stack::new().show(ui, |ui, _| {
            let (r, c) = state.as_ref().map_or((0, 0), |s| s.cell);
            if let Some(h) = length_field(ui, "Height", "table.cellHeight", state.as_ref().map(|s| s.row_height), units) {
                let _ = app.run("table.rowHeight", json!({"row": r, "height": h}));
            }
            if let Some(w) = length_field(ui, "Width", "table.cellWidth", state.as_ref().map(|s| s.col_width), units) {
                let _ = app.run("table.columnWidth", json!({"col": c, "width": w}));
            }
        });
        Stack::new().show(ui, |ui, _| {
            Button::command("table.distributeRows").icon(Icon::DistributeV.id()).label(tl!("Distribute Rows")).show(ui);
            Button::command("table.distributeColumns").icon(Icon::DistributeH.id()).label(tl!("Distribute Columns")).show(ui);
        });
    });
    row.group(RibbonGroup::new("table.alignment", "Alignment", Icon::AlignLeft.id().into()), |ui| {
        Stack::new().show(ui, |ui, _| {
            Row::new().show(ui, |ui, _| {
                for (icon, label, id) in [
                    (Icon::AlignLeft, "Align Left", "format.alignLeft"),
                    (Icon::AlignCenter, "Center", "format.alignCenter"),
                    (Icon::AlignRight, "Align Right", "format.alignRight"),
                ] {
                    ToggleButton::command(id).icon(icon.id()).label(tl!(label)).icon_only().show(ui);
                }
            });
            Row::new().show(ui, |ui, _| {
                for (icon, label, anchor) in [
                    (Icon::AlignObjTop, "Align Top", "top"),
                    (Icon::AlignObjMiddle, "Center Vertically", "middle"),
                    (Icon::AlignObjBottom, "Align Bottom", "bottom"),
                ] {
                    IconButton::command(icon.id(), CommandRef::with_params("table.cellAlign", json!({"anchor": anchor}))).label(tl!(label)).show(ui);
                }
            });
        });
        let opener = Button::new(tl!("Text\nDirection"))
            .icon(Icon::TextDirection.id())
            .arrangement(Arrangement::Stacked)
            .trailing_icon(DisclosureGlyph::menu_button())
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(tl!("Text Direction")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
            for (label, dir) in TEXT_DIRECTIONS {
                if MenuItem::command(CommandRef::with_params("table.textDirection", json!({"dir": dir}))).label(tl!(label)).show(ui).ran {
                    cx.request_close();
                }
            }
        });
        let opener = Button::new(tl!("Cell\nMargins"))
            .icon(Icon::Borders.id())
            .arrangement(Arrangement::Stacked)
            .trailing_icon(DisclosureGlyph::menu_button())
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(tl!("Cell Margins")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
            for (label, preset) in [("Normal", "normal"), ("None", "none"), ("Narrow", "narrow"), ("Wide", "wide")] {
                if MenuItem::command(CommandRef::with_params("table.cellMargins", json!({"preset": preset}))).label(tl!(label)).show(ui).ran {
                    cx.request_close();
                }
            }
            Divider::horizontal().show(ui);
            if MenuItem::command(CommandRef::with_params("view.pane", json!({"pane": "format"}))).label(tl!("Custom Margins…")).show(ui).ran {
                cx.request_close();
            }
        });
    });
    row.group(RibbonGroup::new("table.size", "Table Size", Icon::SlideSize.id().into()), |ui| {
        Stack::new().show(ui, |ui, _| {
            let lock = app.ui.table_lock_aspect;
            if let Some(h) = length_field(ui, "Height", "table.height", state.as_ref().map(|s| s.size.1), units) {
                let _ = app.run("table.size", json!({"height": h, "lockAspect": lock}));
            }
            if let Some(w) = length_field(ui, "Width", "table.width", state.as_ref().map(|s| s.size.0), units) {
                let _ = app.run("table.size", json!({"width": w, "lockAspect": lock}));
            }
            Checkbox::new(Bind::given(lock)).command("table.lockAspect").label(tl!("Lock Aspect Ratio")).show(ui);
        });
    });
    arrange_group(app, row);
}

/// Table Layout › Delete: each row's label and command. Delete Table removes the table even with
/// the caret in a cell, where Delete would remove a character.
pub(super) fn delete_menu() -> [(&'static str, &'static str); 3] {
    [("Delete Columns", "table.deleteColumn"), ("Delete Rows", "table.deleteRow"), ("Delete Table", "table.delete")]
}

/// Table Layout › Text Direction: each label and its `table.textDirection` value.
pub(super) const TEXT_DIRECTIONS: [(&str, &str); 4] =
    [("Horizontal", "horizontal"), ("Rotate all text 90°", "vertical"), ("Rotate all text 270°", "vertical270"), ("Stacked", "stacked")];
