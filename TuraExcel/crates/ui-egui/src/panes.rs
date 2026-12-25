//! Right-hand task panes: Comments, Watch Window, Selection Pane, Format Chart.

use egui::{Color32, Ui, vec2};
use serde_json::{Value as Json, json};

use turaexcel_engine::model::{ObjKind, ObjRef};

use crate::SheetApp;
use crate::theme::{self, Tokens};

pub fn show(app: &mut SheetApp, ui: &mut Ui) {
    // The Comments pane is engine state (`review.showComments`, so agents can drive it); the other
    // panes are UI state. One pane shows at a time: opening another one closes Comments.
    if app.grid.pane.as_deref() == Some("comments") {
        app.grid.pane = None;
        app.run_or_alert("review.showComments", json!({"on": true}));
    } else if app.grid.pane.is_some() && app.session.comments_pane {
        app.run_or_alert("review.showComments", json!({"on": false}));
    }
    let Some(pane) = app.grid.pane.clone().or_else(|| app.session.comments_pane.then(|| "comments".to_string())) else { return };
    let t = Tokens::get(ui.ctx());
    // Capped at half the window so a pane can never cover the sheet, whatever its content asks for.
    let max = (ui.available_width() / 2.0).max(300.0);
    let panel = egui::Panel::right("task_pane").default_size(300.0).max_size(max).resizable(true);
    panel.frame(egui::Frame::NONE.fill(t.ribbon).inner_margin(10)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let title = match pane.as_str() {
                "comments" => "Comments",
                "watch" => "Watch Window",
                "selection" => "Selection",
                "formatChart" => "Format Chart Area",
                _ => "",
            };
            ui.label(egui::RichText::new(title).font(theme::ui_bold(15.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::widgets::icon_button(ui, crate::icons::Icon::Close, t.text_dim, "Close", vec2(22.0, 22.0)).clicked() {
                    if pane == "comments" {
                        app.run_or_alert("review.showComments", json!({"on": false}));
                    }
                    app.grid.pane = None;
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| match pane.as_str() {
            "comments" => comments(app, ui),
            "watch" => watch(app, ui),
            "selection" => selection(app, ui),
            "formatChart" => format_chart(app, ui),
            _ => {}
        });
    });
}

/// Lists comments and replies, links each to its cell, and runs delete/resolve/reopen/reply commands.
fn comments(app: &mut SheetApp, ui: &mut Ui) {
    let Some(d) = app.session.active() else { return };
    let Some(sh) = d.wb.active() else { return };
    let sheet_key = (d.uid, sh.uid.get());
    let list: Vec<(String, turaexcel_engine::model::Comment)> = sh.comments.iter().map(|(c, m)| (c.a1(), m.clone())).collect();
    if list.is_empty() {
        ui.label(egui::RichText::new("No comments on this sheet yet. Select a cell and choose New Comment.").italics());
    }
    let t = crate::theme::Tokens::get(ui.ctx());
    for (cell, c) in list {
        egui::Frame::NONE
            .fill(if c.resolved { t.window } else { t.menu_bg })
            .corner_radius(6.0)
            .inner_margin(8.0)
            .stroke(egui::Stroke::new(1.0, t.separator))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut show_thread = |ui: &mut Ui, author: &str, text: &str, replies: &[(String, String)], resolved: bool| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.link(egui::RichText::new(&cell).strong()).clicked() {
                            let _ = app.run("selection.set", json!({"cell": cell}));
                            app.grid.ensure_visible = true;
                        }
                        ui.label(egui::RichText::new(author).color(t.text_dim));
                        if resolved {
                            ui.label(egui::RichText::new("Resolved").small().color(t.accent));
                        }
                    });
                    ui.label(text);
                    for (a, txt) in replies {
                        ui.label(egui::RichText::new(format!("↳ {a}: {txt}")).color(t.text));
                    }
                };
                for thread in &c.other_threads {
                    show_thread(ui, &thread.author, &thread.text, &thread.replies, thread.resolved);
                    ui.separator();
                }
                show_thread(ui, &c.author, &c.text, &c.replies, c.resolved);
                let key = egui::Id::unique(("comment_reply", sheet_key, &cell));
                let uid = c.uid.get();
                let mut draft = ui
                    .ctx()
                    .data(|m| m.get_temp::<(u64, String)>(key))
                    .filter(|(thread, _)| *thread == uid)
                    .map(|(_, text)| text)
                    .unwrap_or_default();
                // Buttons first, right to left, so the reply field gets exactly the width they leave:
                // a field sized by a guess wider than the row pushes the resizable pane wider every frame.
                ui.horizontal(|ui| {
                    // Promoting a thread changes the number of widgets above this row. Keep
                    // focus on the same controls when the card stays at the same cell.
                    let id = ui.make_persistent_id(("thread-controls", sheet_key, &cell));
                    let row = egui::UiBuilder::new().scope_id(id).layout(egui::Layout::right_to_left(egui::Align::Center));
                    ui.scope_builder(row, |ui| {
                        let delete = ui.small_button("Delete").clicked();
                        if ui.small_button(if c.resolved { "Reopen" } else { "Resolve" }).clicked() {
                            app.run_or_alert("review.resolveComment", json!({"cell": cell, "resolved": !c.resolved}));
                        }
                        let send = ui.small_button("Send").clicked();
                        let r = ui.add(egui::TextEdit::singleline(&mut draft).hint_text("Reply…").desired_width(ui.available_width()));
                        if delete {
                            match app.run("review.deleteComment", json!({"cell": cell, "primaryOnly": true})) {
                                // An earlier thread may now be primary at the same cell.
                                Ok(_) => draft.clear(),
                                Err(error) => app.alert(error),
                            }
                        } else if (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) || send) && !draft.is_empty() {
                            app.run_or_alert("review.replyComment", json!({"cell": cell, "text": draft}));
                            draft.clear();
                        }
                    });
                });
                ui.ctx().data_mut(|m| {
                    if draft.is_empty() {
                        m.remove::<(u64, String)>(key);
                    } else {
                        m.insert_temp(key, (uid, draft));
                    }
                });
            });
        ui.add_space(6.0);
    }
}

/// Adds the active cell, lists watch values and formulas, and removes watched entries.
fn watch(app: &mut SheetApp, ui: &mut Ui) {
    if ui.button("Add Watch (active cell)").clicked()
        && let Some(d) = app.session.active()
        && let Some(sh) = d.wb.active()
    {
        let r = format!("{}!{}", turaexcel_engine::formula::quote_sheet(&sh.name), d.selection.active.a1());
        let _ = app.session.run("formulas.watchWindow", json!({"add": r}));
    }
    let list = app.session.run("formulas.watchWindow", json!({})).unwrap_or(Json::Null);
    egui::Grid::new("watch_grid").striped(true).num_columns(4).show(ui, |ui| {
        ui.strong("Cell");
        ui.strong("Value");
        ui.strong("Formula");
        ui.label("");
        ui.end_row();
        for w in list.as_array().cloned().unwrap_or_default() {
            let cell = w["cell"].as_str().unwrap_or("").to_string();
            ui.label(&cell);
            ui.label(w["value"].as_str().unwrap_or(""));
            ui.label(w["formula"].as_str().unwrap_or(""));
            if crate::widgets::icon_button(ui, crate::icons::Icon::Close, Tokens::get(ui.ctx()).text_dim, "Delete", vec2(18.0, 18.0)).clicked() {
                let _ = app.session.run("formulas.watchWindow", json!({"remove": cell}));
            }
            ui.end_row();
        }
    });
}

/// Lists the sheet's objects and dispatches select, bring-forward, send-backward and delete.
fn selection(app: &mut SheetApp, ui: &mut Ui) {
    let list = app.session.run("arrange.selectionPane", json!({})).unwrap_or(Json::Null);
    let items = list.as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        ui.label(egui::RichText::new("There are no shapes, pictures or charts on this sheet.").italics());
    }
    for it in items.iter().rev() {
        let kind = it["kind"].as_str().unwrap_or("").to_string();
        let id = it["id"].as_u64().unwrap_or(0) as u32;
        let obj = ObjKind::parse(&kind).map(|k| ObjRef::new(k, id));
        ui.horizontal(|ui| {
            let sel = obj.is_some() && app.selected_object == obj;
            if ui.selectable_label(sel, it["name"].as_str().unwrap_or("")).clicked() {
                app.selected_object = obj;
            }
            if ui.small_button("▲").on_hover_text("Bring Forward").clicked() {
                app.run_or_alert("arrange.bringForward", json!({"kind": kind, "id": id}));
            }
            if ui.small_button("▼").on_hover_text("Send Backward").clicked() {
                app.run_or_alert("arrange.sendBackward", json!({"kind": kind, "id": id}));
            }
            if crate::widgets::icon_button(ui, crate::icons::Icon::Close, Tokens::get(ui.ctx()).text_dim, "Delete", vec2(18.0, 18.0)).clicked() {
                app.run_or_alert("object.delete", json!({"kind": kind, "id": id}));
            }
        });
    }
}

/// The text of an axis setting: its number, or empty for automatic.
fn axis_text(v: Option<f64>) -> String {
    v.map(|v| v.to_string()).unwrap_or_default()
}

/// What an edited axis field sends: a number, `null` (automatic) when emptied, else the text as
/// typed, which `chart.set` refuses with a message.
fn axis_param(text: &str) -> Json {
    let t = text.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("auto") {
        Json::Null
    } else {
        t.parse::<f64>().ok().filter(|v| v.is_finite()).map_or_else(|| json!(t), |v| json!(v))
    }
}

/// Format Axis › Axis Options: the value axis' bounds, major unit and number format, and a
/// scatter or bubble chart's horizontal bounds. An empty field is automatic.
fn axis_options(app: &mut SheetApp, ui: &mut Ui, chart: &turaexcel_engine::model::Chart) {
    let lang = crate::i18n::current(ui.ctx());
    let id = chart.id;
    let scatter =
        matches!(chart.kind, turaexcel_chart::ChartKind::Scatter | turaexcel_chart::ChartKind::ScatterLines | turaexcel_chart::ChartKind::Bubble);
    ui.label(egui::RichText::new(lang.tr("Leave a box empty for automatic.")).italics());
    let mut rows: Vec<(&str, &str, String)> = vec![
        ("Value axis minimum:", "axisMin", axis_text(chart.axes.value.min)),
        ("Value axis maximum:", "axisMax", axis_text(chart.axes.value.max)),
        ("Value axis major unit:", "majorUnit", axis_text(chart.axes.value.major)),
    ];
    if scatter {
        rows.extend([
            ("Horizontal axis minimum:", "xAxisMin", axis_text(chart.axes.x.min)),
            ("Horizontal axis maximum:", "xAxisMax", axis_text(chart.axes.x.max)),
            ("Horizontal axis major unit:", "xMajorUnit", axis_text(chart.axes.x.major)),
        ]);
    }
    egui::Grid::new(("turaexcel.chart_axis_options", id)).num_columns(2).show(ui, |ui| {
        for (label, key, current) in rows {
            ui.label(lang.tr(label));
            let field = egui::Id::unique(("turaexcel.chart_axis", key, id));
            if let Some(text) = crate::widgets::committed_text(ui, field, &current, None) {
                app.run_or_alert("chart.set", json!({"chart": id, key: axis_param(&text)}));
            }
            ui.end_row();
        }
        ui.label(lang.tr("Value axis number format:"));
        let field = egui::Id::unique(("turaexcel.chart_axis_format", id));
        if let Some(code) = crate::widgets::committed_text(ui, field, chart.axes.value_format.as_deref().unwrap_or(""), None) {
            let code = code.trim();
            app.run_or_alert("chart.set", json!({"chart": id, "axisFormat": if code.is_empty() { Json::Null } else { json!(code) }}));
        }
        ui.end_row();
        ui.label(lang.tr("Logarithmic scale base:"));
        let field = egui::Id::unique(("turaexcel.chart_axis_log", id));
        if let Some(text) = crate::widgets::committed_text(ui, field, &axis_text(chart.axes.value.log_base), None) {
            app.run_or_alert("chart.set", json!({"chart": id, "logBase": axis_param(&text)}));
        }
        ui.end_row();
        ui.label(lang.tr("Horizontal axis crosses at:"));
        let cross = match chart.axes.value.cross {
            Some(turaexcel_engine::model::AxisCross::At(v)) => v.to_string(),
            Some(turaexcel_engine::model::AxisCross::Max) => "max".to_string(),
            None => String::new(),
        };
        let field = egui::Id::unique(("turaexcel.chart_axis_cross", id));
        if let Some(text) = crate::widgets::committed_text(ui, field, &cross, None) {
            app.run_or_alert("chart.set", json!({"chart": id, "horizontalAxisCrosses": axis_param(&text)}));
        }
        ui.end_row();
    });
    let mut reverse = chart.axes.value.reverse;
    if ui.checkbox(&mut reverse, lang.tr("Values in reverse order")).changed() {
        app.run_or_alert("chart.set", json!({"chart": id, "axisReverse": reverse}));
    }
    if scatter {
        let mut reverse = chart.axes.x.reverse;
        if ui.checkbox(&mut reverse, lang.tr("Horizontal values in reverse order")).changed() {
            app.run_or_alert("chart.set", json!({"chart": id, "xAxisReverse": reverse}));
        }
    } else {
        let mut reverse = chart.axes.category_reverse;
        if ui.checkbox(&mut reverse, lang.tr("Categories in reverse order")).changed() {
            app.run_or_alert("chart.set", json!({"chart": id, "categoryReverse": reverse}));
        }
    }
}

/// Format Data Series: a series' line or outline, markers, data labels and error bars, and the
/// fill of one point.
fn series_options(app: &mut SheetApp, ui: &mut Ui, chart: &turaexcel_engine::model::Chart, i: usize, theme: &turaexcel_engine::model::Theme) {
    use turaexcel_engine::model::{ErrorBarKind, LabelPosition, LineDash, MarkerSymbol};
    let lang = crate::i18n::current(ui.ctx());
    let id = chart.id;
    let Some(s) = chart.series.get(i) else { return };
    let f = &s.format;
    let run = |app: &mut SheetApp, p: Json| {
        let mut p = p;
        p["chart"] = json!(id);
        p["series"] = json!(i);
        app.run_or_alert("chart.formatSeries", p);
    };
    egui::Grid::new(("turaexcel.series_format", id, i)).num_columns(2).show(ui, |ui| {
        ui.label(lang.tr("Line width (pt):"));
        let field = egui::Id::unique(("turaexcel.series_width", id, i));
        if let Some(text) = crate::widgets::committed_text(ui, field, &axis_text(f.shape.line_width.map(f64::from)), None) {
            run(app, json!({"lineWidth": axis_param(&text)}));
        }
        ui.end_row();
        ui.label(lang.tr("Dash:"));
        let dashes = [
            ("Automatic", None),
            ("Solid", Some("solid")),
            ("Round dot", Some("roundDot")),
            ("Square dot", Some("squareDot")),
            ("Dash", Some("dash")),
            ("Dash dot", Some("dashDot")),
            ("Long dash", Some("longDash")),
            ("Long dash dot", Some("longDashDot")),
            ("Long dash dot dot", Some("longDashDotDot")),
        ];
        let current = match f.shape.line_dash {
            None => 0,
            Some(LineDash::Solid) => 1,
            Some(LineDash::SysDot | LineDash::Dot) => 2,
            Some(LineDash::SysDash) => 3,
            Some(LineDash::Dash) => 4,
            Some(LineDash::DashDot | LineDash::SysDashDot) => 5,
            Some(LineDash::LgDash) => 6,
            Some(LineDash::LgDashDot) => 7,
            Some(LineDash::LgDashDotDot | LineDash::SysDashDotDot) => 8,
        };
        egui::ComboBox::from_id_salt(("turaexcel.series_dash", id, i)).selected_text(lang.tr(dashes[current].0)).show_ui(ui, |ui| {
            for (n, (label, v)) in dashes.iter().enumerate() {
                if ui.selectable_label(n == current, lang.tr(label)).clicked() {
                    run(app, json!({"dash": v}));
                }
            }
        });
        ui.end_row();
        ui.label(lang.tr("Outline or line:"));
        ui.horizontal(|ui| {
            ui.menu_button(lang.tr("Colour…"), |ui| {
                if let Some(c) = crate::widgets::color_palette_fixed(ui, &theme.colors, lang.tr("Automatic")) {
                    run(app, json!({"line": if c == "none" { json!("auto") } else { json!(c) }}));
                    ui.close();
                }
            });
            let mut none = f.shape.no_line;
            if ui.checkbox(&mut none, lang.tr("No line")).changed() {
                run(app, json!({"noLine": none}));
            }
            let mut hollow = f.shape.no_fill;
            if ui.checkbox(&mut hollow, lang.tr("No fill")).changed() {
                run(app, json!({"noFill": hollow}));
            }
        });
        ui.end_row();
        ui.label(lang.tr("Marker:"));
        let symbol = f.marker.as_ref().map(|m| m.symbol);
        let text = symbol.map_or_else(|| lang.tr("Automatic"), |m| lang.tr(m.as_str()));
        egui::ComboBox::from_id_salt(("turaexcel.series_marker", id, i)).selected_text(text).show_ui(ui, |ui| {
            if ui.selectable_label(symbol.is_none(), lang.tr("Automatic")).clicked() {
                run(app, json!({"marker": Json::Null}));
            }
            for m in MarkerSymbol::ALL.iter().filter(|m| **m != MarkerSymbol::Auto) {
                if ui.selectable_label(symbol == Some(*m), lang.tr(m.as_str())).clicked() {
                    run(app, json!({"marker": m.as_str()}));
                }
            }
        });
        ui.end_row();
        ui.label(lang.tr("Marker size (pt):"));
        let field = egui::Id::unique(("turaexcel.series_marker_size", id, i));
        let size = f.marker.as_ref().and_then(|m| m.size).map(|s| s.to_string()).unwrap_or_default();
        if let Some(text) = crate::widgets::committed_text(ui, field, &size, None) {
            let t = text.trim();
            run(app, json!({"markerSize": t.parse::<u64>().map_or_else(|_| if t.is_empty() { Json::Null } else { json!(t) }, |v| json!(v))}));
        }
        ui.end_row();
    });
    ui.separator();
    ui.label(lang.tr("Data labels"));
    let labels = f.labels.clone();
    let mut o = labels.clone().unwrap_or_default();
    let mut on = labels.is_some();
    let mut changed = ui.checkbox(&mut on, lang.tr("Labels of their own")).changed();
    if on {
        ui.horizontal_wrapped(|ui| {
            for (label, v) in
                [("Value", &mut o.value), ("Category name", &mut o.category), ("Series name", &mut o.series_name), ("Percentage", &mut o.percentage)]
            {
                changed |= ui.checkbox(v, lang.tr(label)).changed();
            }
        });
        let places = [
            ("Automatic", LabelPosition::Auto, "auto"),
            ("Center", LabelPosition::Center, "center"),
            ("Inside end", LabelPosition::InsideEnd, "insideEnd"),
            ("Inside base", LabelPosition::InsideBase, "insideBase"),
            ("Outside end", LabelPosition::OutsideEnd, "outsideEnd"),
            ("Above", LabelPosition::Above, "above"),
            ("Below", LabelPosition::Below, "below"),
            ("Left", LabelPosition::Left, "left"),
            ("Right", LabelPosition::Right, "right"),
            ("Best fit", LabelPosition::BestFit, "bestFit"),
        ];
        let current = places.iter().position(|p| p.1 == o.position).unwrap_or(0);
        ui.horizontal(|ui| {
            ui.label(lang.tr("Label position:"));
            egui::ComboBox::from_id_salt(("turaexcel.series_label_pos", id, i)).selected_text(lang.tr(places[current].0)).show_ui(ui, |ui| {
                for (n, p) in places.iter().enumerate() {
                    if ui.selectable_label(n == current, lang.tr(p.0)).clicked() {
                        o.position = p.1;
                        changed = true;
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label(lang.tr("Label number format:"));
            let field = egui::Id::unique(("turaexcel.series_label_format", id, i));
            if let Some(code) = crate::widgets::committed_text(ui, field, o.number_format.as_deref().unwrap_or(""), None) {
                o.number_format = Some(code.trim().to_string()).filter(|c| !c.is_empty());
                changed = true;
            }
        });
    }
    if changed {
        let position = places_key(o.position);
        let labels = if on {
            json!({"value": o.value, "category": o.category, "seriesName": o.series_name, "percentage": o.percentage, "position": position, "numberFormat": o.number_format})
        } else {
            json!(false)
        };
        run(app, json!({"labels": labels}));
    }
    ui.separator();
    let bars = f.error_bars.iter().find(|e| e.direction == turaexcel_engine::model::ErrorBarDirection::Y);
    let kinds = [
        ("None", None),
        ("Fixed value", Some((ErrorBarKind::Fixed, "fixed"))),
        ("Percentage", Some((ErrorBarKind::Percentage, "percentage"))),
        ("Standard deviation", Some((ErrorBarKind::StdDev, "stdDev"))),
        ("Standard error", Some((ErrorBarKind::StdErr, "stdErr"))),
    ];
    let current = bars.and_then(|e| kinds.iter().position(|k| k.1.is_some_and(|(kind, _)| kind == e.kind))).unwrap_or(0);
    ui.horizontal(|ui| {
        ui.label(lang.tr("Error bars:"));
        egui::ComboBox::from_id_salt(("turaexcel.series_error_bars", id, i)).selected_text(lang.tr(kinds[current].0)).show_ui(ui, |ui| {
            for (n, (label, k)) in kinds.iter().enumerate() {
                if ui.selectable_label(n == current, lang.tr(label)).clicked() {
                    match k {
                        Some((_, key)) => run(app, json!({"errorBars": {"kind": key}})),
                        None => run(app, json!({"removeErrorBars": "y"})),
                    }
                }
            }
        });
        if let Some(e) = bars.filter(|e| !matches!(e.kind, ErrorBarKind::StdErr | ErrorBarKind::Custom)) {
            let field = egui::Id::unique(("turaexcel.series_error_amount", id, i));
            if let Some(text) = crate::widgets::committed_text(ui, field, &e.value.to_string(), Some(60.0)) {
                let kind = kinds.get(current).and_then(|k| k.1).map_or("fixed", |k| k.1);
                run(app, json!({"errorBars": {"kind": kind, "value": axis_param(&text)}}));
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(lang.tr("Point:"));
        let draft = egui::Id::unique(("turaexcel.series_point", id, i));
        let mut point = ui.data_mut(|d| d.get_temp::<u32>(draft)).unwrap_or(1);
        if ui.add(egui::DragValue::new(&mut point).range(1..=100_000)).changed() {
            ui.data_mut(|d| d.insert_temp(draft, point));
        }
        ui.menu_button(lang.tr("Point fill…"), |ui| {
            if let Some(c) = crate::widgets::color_palette_fixed(ui, &theme.colors, lang.tr("Automatic")) {
                let p = point.saturating_sub(1);
                let params = if c == "none" { json!({"point": p, "clear": true}) } else { json!({"point": p, "fill": c}) };
                run(app, params);
                ui.close();
            }
        });
    });
}

/// The `chart.formatSeries` name of a label position.
fn places_key(p: turaexcel_engine::model::LabelPosition) -> &'static str {
    use turaexcel_engine::model::LabelPosition as P;
    match p {
        P::Auto => "auto",
        P::Above => "above",
        P::Below => "below",
        P::Left => "left",
        P::Right => "right",
        P::Center => "center",
        P::InsideEnd => "insideEnd",
        P::InsideBase => "insideBase",
        P::OutsideEnd => "outsideEnd",
        P::BestFit => "bestFit",
    }
}

/// Draws the chart format pane: title, type, legend, elements/axis titles, series colors, palettes/layouts and size.
fn format_chart(app: &mut SheetApp, ui: &mut Ui) {
    let Some(id) = app.selected_chart() else {
        ui.label(egui::RichText::new("Select a chart to format it.").italics());
        return;
    };
    let Some(chart) = app.session.active().and_then(|d| d.wb.active().and_then(|s| s.charts.iter().find(|c| c.id == id).cloned())) else {
        ui.label("The chart no longer exists.");
        return;
    };
    let theme = app.session.active().map(|d| d.wb.theme.clone()).unwrap_or_default();
    let lang = crate::i18n::current(ui.ctx());
    ui.collapsing("Chart Title", |ui| {
        let field = egui::Id::unique(("turaexcel.chart_title", id));
        if let Some(title) = crate::widgets::committed_text(ui, field, chart.title.as_deref().unwrap_or(""), None) {
            app.run_or_alert("chart.set", json!({"chart": id, "title": title}));
        }
    });
    ui.collapsing("Chart Type", |ui| {
        ui.horizontal_wrapped(|ui| {
            for (l, k, s) in [
                ("Column", "column", ""),
                ("Stacked Column", "column", "stacked"),
                ("100% Stacked Column", "column", "stacked100"),
                ("Bar", "bar", ""),
                ("Stacked Bar", "bar", "stacked"),
                ("100% Stacked Bar", "bar", "stacked100"),
                ("Line", "line", "markers"),
                ("Stacked Line", "line", "stacked"),
                ("100% Stacked Line", "line", "stacked100"),
                ("100% Stacked Line with Markers", "line", "stacked100Markers"),
                ("Area", "area", ""),
                ("Stacked Area", "area", "stacked"),
                ("100% Stacked Area", "area", "stacked100"),
                ("Pie", "pie", ""),
                ("Doughnut", "doughnut", ""),
                ("Scatter", "scatter", ""),
                ("Radar", "radar", ""),
                ("Pareto", "pareto", ""),
            ] {
                let cur = chart.kind == turaexcel_engine::cmd::insert::chart_kind(k, s);
                if ui.selectable_label(cur, l).clicked() {
                    app.run_or_alert("chart.set", json!({"chart": id, "type": k, "subtype": s}));
                }
            }
        });
        if matches!(chart.kind, turaexcel_chart::ChartKind::Pie | turaexcel_chart::ChartKind::Doughnut) {
            let draft = egui::Id::unique(("turaexcel.chart_first_slice_draft", id));
            let current = u32::from(chart.first_slice_angle);
            if let Some(angle) = chart_slider(ui, draft, current, 0..=359, lang.tr("First slice angle")) {
                app.run_or_alert("chart.set", json!({"chart": id, "firstSliceAngle": angle}));
            }
        }
        if chart.kind == turaexcel_chart::ChartKind::Doughnut {
            let draft = egui::Id::unique(("turaexcel.chart_hole_size_draft", id));
            let current = u32::from(chart.hole_size);
            if let Some(hole) = chart_slider(ui, draft, current, 10..=90, lang.tr("Doughnut hole size")) {
                app.run_or_alert("chart.set", json!({"chart": id, "holeSize": hole}));
            }
        }
    });
    ui.collapsing("Legend", |ui| {
        ui.horizontal(|ui| {
            for (l, v) in [("None", "none"), ("Bottom", "bottom"), ("Top", "top"), ("Left", "left"), ("Right", "right")] {
                let cur = format!("{:?}", chart.legend).eq_ignore_ascii_case(v);
                if ui.selectable_label(cur, l).clicked() {
                    app.run_or_alert("chart.set", json!({"chart": id, "legend": v}));
                }
            }
        });
    });
    ui.collapsing("Elements", |ui| {
        let mut dl = chart.shows_labels();
        if ui.checkbox(&mut dl, "Data Labels").changed() {
            app.run_or_alert("chart.set", json!({"chart": id, "dataLabels": dl}));
        }
        let mut gl = chart.gridlines;
        if ui.checkbox(&mut gl, "Gridlines").changed() {
            app.run_or_alert("chart.set", json!({"chart": id, "gridlines": gl}));
        }
        ui.horizontal(|ui| {
            ui.label("Horizontal axis title:");
            let field = egui::Id::unique(("turaexcel.chart_x_title", id));
            if let Some(xt) = crate::widgets::committed_text(ui, field, chart.x_title.as_deref().unwrap_or(""), None) {
                app.run_or_alert("chart.set", json!({"chart": id, "xTitle": if xt.is_empty() { Json::Null } else { json!(xt) }}));
            }
        });
        ui.horizontal(|ui| {
            ui.label("Vertical axis title:");
            let field = egui::Id::unique(("turaexcel.chart_y_title", id));
            if let Some(yt) = crate::widgets::committed_text(ui, field, chart.y_title.as_deref().unwrap_or(""), None) {
                app.run_or_alert("chart.set", json!({"chart": id, "yTitle": if yt.is_empty() { Json::Null } else { json!(yt) }}));
            }
        });
    });
    if !matches!(chart.kind, turaexcel_chart::ChartKind::Pie | turaexcel_chart::ChartKind::Doughnut) {
        ui.collapsing(lang.tr("Axis Options"), |ui| axis_options(app, ui, &chart));
    }
    ui.collapsing("Data Table", |ui| {
        let supported = chart.supports_data_table();
        let mut on = chart.data_table.is_some();
        if ui.add_enabled(supported, egui::Checkbox::new(&mut on, "Show Data Table")).changed() {
            app.run_or_alert("chart.set", json!({"chart": id, "dataTable": on}));
        }
        if !supported {
            ui.label("Available for column, bar, line, area and compatible combo charts.");
        }
        if let Some(table) = &chart.data_table {
            for (label, key, mut value) in [
                ("Show Legend Keys", "dataTableKeys", table.show_keys),
                ("Horizontal Borders", "dataTableHorizontalBorder", table.horizontal_border),
                ("Vertical Borders", "dataTableVerticalBorder", table.vertical_border),
                ("Outline", "dataTableOutline", table.outline),
            ] {
                if ui.checkbox(&mut value, label).changed() {
                    app.run_or_alert("chart.set", json!({"chart": id, key: value}));
                }
            }
        }
    });
    ui.collapsing("Series", |ui| {
        let data = app.session.active().map(|d| turaexcel_chart::resolve(&d.wb, d.wb.active_sheet(), &chart));
        for (i, s) in chart.series.iter().enumerate() {
            let name = data.as_ref().and_then(|d| d.series.get(i)).map(|x| x.name.clone()).unwrap_or_else(|| format!("Series {}", i + 1));
            let col =
                data.as_ref().and_then(|d| d.series.get(i)).map(|x| Color32::from_rgb(x.color[0], x.color[1], x.color[2])).unwrap_or(Color32::GRAY);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 2.0, col);
                ui.label(&name);
                ui.label(egui::RichText::new(&s.values).small().color(crate::theme::Tokens::get(ui.ctx()).text_dim));
                ui.menu_button("Fill…", |ui| {
                    if let Some(c) = crate::widgets::color_palette_fixed(ui, &theme.colors, "Automatic") {
                        app.run_or_alert(
                            "chart.formatSelection",
                            json!({"chart": id, "series": i, "color": if c == "none" { Json::Null } else { json!(c) }}),
                        );
                        ui.close();
                    }
                });
            });
            egui::CollapsingHeader::new(lang.tr("Format Data Series")).id_salt(("turaexcel.series_format_header", id, i)).show(ui, |ui| {
                series_options(app, ui, &chart, i, &theme);
            });
        }
    });
    ui.collapsing("Colors & Layout", |ui| {
        ui.horizontal_wrapped(|ui| {
            for p in ["colorful", "monochrome", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6"] {
                if ui.button(p).clicked() {
                    app.run_or_alert("chart.changeColors", json!({"chart": id, "palette": p}));
                }
            }
        });
        ui.horizontal(|ui| {
            for n in 1..=6 {
                if ui.button(format!("Layout {n}")).clicked() {
                    app.run_or_alert("chart.quickLayout", json!({"chart": id, "layout": n}));
                }
            }
        });
    });
    ui.collapsing("Size", |ui| {
        // Keep the value being typed or dragged between frames; reloading it from the chart every frame threw the edit away.
        let draft = egui::Id::unique(("turaexcel.chart_size_draft", id));
        let current = (chart.anchor.width, chart.anchor.height);
        let (mut w, mut h) = ui.data_mut(|d| d.get_temp::<(f32, f32)>(draft)).unwrap_or(current);
        // A file can make a chart larger than the 4,000 points a field otherwise reaches. The
        // range keeps such a size, so the field shows it instead of clamping it to 4,000.
        let range = |v: f32| 40.0..=v.max(4000.0);
        let a = ui.add(egui::DragValue::new(&mut w).prefix("Width ").range(range(current.0)));
        let b = ui.add(egui::DragValue::new(&mut h).prefix("Height ").range(range(current.1)));
        if a.drag_stopped() || a.lost_focus() || b.drag_stopped() || b.lost_focus() {
            ui.data_mut(|d| d.remove::<(f32, f32)>(draft));
            if !crate::framework::escape_pressed(ui.ctx()) {
                // Only an edited dimension is sent: the other keeps what the chart has, however
                // large a file made it.
                let mut params = serde_json::Map::new();
                params.insert("chart".into(), json!(id));
                if w != current.0 {
                    params.insert("width".into(), json!(w));
                }
                if h != current.1 {
                    params.insert("height".into(), json!(h));
                }
                if params.len() > 1 {
                    app.run_or_alert("chart.set", Json::Object(params));
                }
            }
        } else if a.dragged() || a.has_focus() || b.dragged() || b.has_focus() {
            ui.data_mut(|d| d.insert_temp(draft, (w, h)));
        } else {
            ui.data_mut(|d| d.remove::<(f32, f32)>(draft));
        }
    });
}

/// A chart slider that keeps the value being dragged in a per-chart draft and submits it once
/// through `chart.set` when the interaction ends, like the Size controls. Escape cancels, and a
/// value the chart already has is not sent again.
fn chart_slider(ui: &mut Ui, draft: egui::Id, value: u32, range: std::ops::RangeInclusive<u32>, label: &str) -> Option<u32> {
    let mut current = ui.data_mut(|d| d.get_temp::<u32>(draft)).unwrap_or(value);
    let r = ui.add(egui::Slider::new(&mut current, range).text(label));
    if r.drag_stopped() || r.clicked() || r.lost_focus() {
        ui.data_mut(|d| d.remove::<u32>(draft));
        if crate::framework::escape_pressed(ui.ctx()) || current == value { None } else { Some(current) }
    } else if r.dragged() || r.has_focus() {
        ui.data_mut(|d| d.insert_temp(draft, current));
        None
    } else {
        ui.data_mut(|d| d.remove::<u32>(draft));
        None
    }
}
