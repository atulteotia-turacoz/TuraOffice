use super::show::ok_cancel;
use super::{Color32, Dialog, Icon, Json, Sense, SheetApp, Stroke, StrokeKind, icons, json, vec2};

/// Every chart type the All Charts tab and Change Chart Type offer: `(type, subtype, label)` for
/// `insert.chart` and `chart.set`.
pub(crate) const ALL_CHARTS: [(&str, &str, &str); 32] = [
    ("column", "", "Clustered Column"),
    ("column", "stacked", "Stacked Column"),
    ("column", "stacked100", "100% Stacked Column"),
    ("bar", "", "Clustered Bar"),
    ("bar", "stacked", "Stacked Bar"),
    ("bar", "stacked100", "100% Stacked Bar"),
    ("line", "", "Line"),
    ("line", "markers", "Line with Markers"),
    ("line", "stacked", "Stacked Line"),
    ("line", "stacked100", "100% Stacked Line"),
    ("line", "stacked100Markers", "100% Stacked Line with Markers"),
    ("pie", "", "Pie"),
    ("doughnut", "", "Doughnut"),
    ("area", "", "Area"),
    ("area", "stacked", "Stacked Area"),
    ("area", "stacked100", "100% Stacked Area"),
    ("scatter", "", "Scatter"),
    ("scatter", "lines", "Scatter with Lines"),
    ("bubble", "", "Bubble"),
    ("radar", "", "Radar"),
    ("stock", "hlc", "Stock: High, Low, Close"),
    ("stock", "ohlc", "Stock: Open, High, Low, Close"),
    ("histogram", "", "Histogram"),
    ("pareto", "", "Pareto"),
    ("boxWhisker", "", "Box and Whisker"),
    ("waterfall", "", "Waterfall"),
    ("funnel", "", "Funnel"),
    ("treemap", "", "Treemap"),
    ("sunburst", "", "Sunburst"),
    ("combo", "", "Combo: Columns and Lines"),
    ("combo", "secondary", "Combo: Columns, Lines on a Secondary Axis"),
    ("combo", "stackedArea", "Combo: Stacked Areas and a Column"),
];

/// The chart types listed on the dialog's current tab.
fn chart_choices(d: &Dialog) -> Vec<(String, String, String)> {
    if d.tab == "All Charts" {
        return ALL_CHARTS.iter().map(|(t, s, l)| (t.to_string(), s.to_string(), l.to_string())).collect();
    }
    let field = |x: &Json, k: &str| x.get(k).and_then(Json::as_str).unwrap_or("").to_string();
    d.result
        .as_ref()
        .and_then(Json::as_array)
        .map(|a| a.iter().map(|x| (field(x, "type"), field(x, "subtype"), field(x, "label"))).collect())
        .unwrap_or_default()
}

/// Selects entry `i` of the current tab: OK inserts it.
pub(super) fn select_chart(d: &mut Dialog, i: usize) {
    let Some((t, sub, _)) = chart_choices(d).into_iter().nth(i) else { return };
    d.list_index = i;
    d.values.insert("type".into(), json!(t));
    d.values.insert("subtype".into(), json!(sub));
    // A new type starts from its own series settings.
    d.values.remove("series");
}

/// The `insert.chart` parameters of the dialog's choice, with a combo's per-series types.
fn insert_params(d: &Dialog) -> Json {
    let mut p =
        json!({"type": d.values.get("type").cloned().unwrap_or(Json::Null), "subtype": d.values.get("subtype").cloned().unwrap_or(Json::Null)});
    if let Some(series) = d.values.get("series").filter(|_| p["type"] == "combo") {
        p["series"] = series.clone();
    }
    p
}

/// The chart types a combo's series can take: `(type, subtype, label)`.
const COMBO_SERIES_TYPES: [(&str, &str, &str); 6] = [
    ("column", "", "Clustered Column"),
    ("column", "stacked", "Stacked Column"),
    ("line", "", "Line"),
    ("line", "markers", "Line with Markers"),
    ("area", "", "Area"),
    ("area", "stacked", "Stacked Area"),
];

fn combo_series_type(k: turaexcel_engine::model::ChartKind) -> usize {
    use turaexcel_engine::model::ChartKind as K;
    match k {
        K::ColumnStacked | K::ColumnStacked100 => 1,
        K::Line | K::LineStacked | K::LineStacked100 => 2,
        K::LineMarkers | K::LineStacked100Markers => 3,
        K::Area => 4,
        K::AreaStacked | K::AreaStacked100 => 5,
        _ => 0,
    }
}

/// A combo chart's series: each one's chart type and whether it is drawn on the secondary axis.
/// An edit stores every series' settings in the dialog's `series` value, which OK passes on.
fn combo_series_editor(
    ui: &mut egui::Ui,
    d: &mut Dialog,
    wb: &turaexcel_engine::model::Workbook,
    sheet: usize,
    chart: &turaexcel_engine::model::Chart,
) {
    let lang = crate::i18n::current(ui.ctx());
    let names = turaexcel_chart::resolve(wb, sheet, chart).series.into_iter().map(|s| s.name).collect::<Vec<_>>();
    let mut rows: Vec<(usize, bool)> =
        (0..chart.series.len()).map(|i| (combo_series_type(chart.series_kind(i)), chart.series[i].secondary)).collect();
    let mut changed = false;
    ui.add_space(6.0);
    ui.strong(lang.tr("Chart type and axis for each series:"));
    egui::Grid::new("combo_series").num_columns(3).show(ui, |ui| {
        for (i, (kind, secondary)) in rows.iter_mut().enumerate() {
            ui.label(names.get(i).cloned().unwrap_or_else(|| format!("{} {}", lang.tr("Series"), i + 1)));
            egui::ComboBox::from_id_salt(("combo_series_type", i)).selected_text(lang.tr(COMBO_SERIES_TYPES[*kind].2)).width(150.0).show_ui(
                ui,
                |ui| {
                    for (j, (_, _, label)) in COMBO_SERIES_TYPES.iter().enumerate() {
                        if ui.selectable_label(*kind == j, lang.tr(label)).clicked() && *kind != j {
                            *kind = j;
                            changed = true;
                        }
                    }
                },
            );
            changed |= ui.checkbox(secondary, lang.tr("Secondary axis")).changed();
            ui.end_row();
        }
    });
    if changed {
        let series: Vec<Json> =
            rows.iter().map(|(k, sec)| json!({"type": COMBO_SERIES_TYPES[*k].0, "subtype": COMBO_SERIES_TYPES[*k].1, "secondary": sec})).collect();
        d.values.insert("series".into(), Json::Array(series));
    }
}

fn chart_icon(t: &str) -> Icon {
    match t {
        "column" | "bar" | "histogram" | "pareto" | "waterfall" | "funnel" | "combo" | "boxWhisker" => Icon::ChartBar,
        "line" | "area" | "radar" | "stock" => Icon::ChartLine,
        "sunburst" => Icon::ChartPie,
        "pie" | "doughnut" => Icon::ChartPie,
        "scatter" | "bubble" => Icon::ChartScatter,
        _ => Icon::Chart,
    }
}

pub(super) fn recommended_charts(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    ui.horizontal(|ui| {
        for tab in ["Recommended Charts", "All Charts"] {
            if ui.selectable_label(d.tab == tab, tab).clicked() && d.tab != tab {
                d.tab = tab.to_string();
                select_chart(d, 0);
            }
        }
    });
    ui.separator();
    let choices = chart_choices(d);
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(190.0);
            egui::ScrollArea::vertical().id_salt("chart_choices").max_height(300.0).show(ui, |ui| {
                for (i, (kind, _, label)) in choices.iter().enumerate() {
                    let resp = ui
                        .horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                            icons::paint(ui.painter(), r.shrink(2.0), chart_icon(kind), t.text);
                            ui.selectable_label(i == d.list_index, crate::i18n::current(ui.ctx()).tr(label))
                        })
                        .inner;
                    if resp.clicked() {
                        select_chart(d, i);
                    }
                    if resp.double_clicked() {
                        select_chart(d, i);
                        *confirm = true;
                    }
                }
            });
        });
        ui.add_space(12.0);
        ui.vertical(|ui| {
            let label = choices.get(d.list_index).map(|c| c.2.clone()).unwrap_or_default();
            ui.strong(crate::i18n::current(ui.ctx()).tr(&label));
            let (rect, _) = ui.allocate_exact_size(vec2(360.0, 216.0), Sense::hover());
            ui.painter().rect_filled(rect, 2.0, Color32::WHITE);
            ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0, t.separator), StrokeKind::Inside);
            let params = insert_params(d);
            if let Some(doc) = app.session.active() {
                match turaexcel_engine::cmd::insert::build_chart(&app.session, &params) {
                    Ok((sheet, chart)) => {
                        crate::chartview::paint_chart(ui.painter(), rect, &doc.wb, sheet, &chart);
                        if chart.kind == turaexcel_engine::model::ChartKind::Combo {
                            let wb = doc.wb.clone();
                            combo_series_editor(ui, d, &wb, sheet, &chart);
                        }
                    }
                    // Why this type can't show the selection (a stock chart needs its columns).
                    Err(e) => {
                        ui.label(egui::RichText::new(crate::clean_error(&e.to_string())).color(t.danger));
                    }
                }
            }
        });
    });
    ok_cancel(ui, confirm, open);
    if *confirm {
        *confirm = false;
        let params = insert_params(d);
        match app.run("insert.chart", params) {
            Ok(r) => {
                // The new chart is selected, as after inserting any object.
                app.select_object_id(r.get("chart").and_then(Json::as_u64).and_then(|id| u32::try_from(id).ok()));
                *open = false;
            }
            Err(e) => app.message = Some((d.title.clone(), crate::clean_error(&e))),
        }
    }
}

/// Draws chart range, series keep/remove and category-range controls and runs `chart.selectData` when something changed.
pub(super) fn select_data(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    let text = |d: &Dialog, k: &str| d.values.get(k).and_then(Json::as_str).unwrap_or("").to_string();
    let edit = |ui: &mut egui::Ui, d: &mut Dialog, key: &str, label: &str| {
        let label = ui.label(label);
        let mut v = text(d, key);
        if ui.add(egui::TextEdit::singleline(&mut v).desired_width(420.0)).labelled_by(label.id).changed() {
            d.values.insert(key.into(), json!(v));
        }
    };
    edit(ui, d, "range", "Chart data range:");
    ui.add_space(6.0);
    ui.strong("Legend Entries (Series)");
    let names: Vec<String> =
        d.values.get("names").and_then(Json::as_array).map(|a| a.iter().map(|n| n.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
    let mut remove: Vec<u64> =
        d.values.get("remove").and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_u64).collect()).unwrap_or_default();
    let kept = names.len().saturating_sub(remove.len());
    egui::ScrollArea::vertical().id_salt("series").max_height(160.0).show(ui, |ui| {
        for (i, name) in names.iter().enumerate() {
            let i = i as u64;
            let removed = remove.contains(&i);
            ui.horizontal(|ui| {
                let label = if name.is_empty() { format!("Series{}", i + 1) } else { name.clone() };
                ui.label(if removed { egui::RichText::new(label).strikethrough().weak() } else { egui::RichText::new(label) });
                if removed {
                    if ui.small_button("Keep").clicked() {
                        remove.retain(|x| *x != i);
                    }
                } else if ui.add_enabled(kept > 1, egui::Button::new("Remove").small()).clicked() {
                    remove.push(i);
                }
            });
        }
    });
    d.values.insert("remove".into(), json!(remove));
    ui.add_space(6.0);
    edit(ui, d, "categories", "Horizontal (Category) Axis Labels:");
    ok_cancel(ui, confirm, open);
    if *confirm {
        *confirm = false;
        let mut params = serde_json::Map::new();
        params.insert("chart".into(), d.values.get("chart").cloned().unwrap_or(Json::Null));
        let range_changed = text(d, "range") != text(d, "range0");
        if range_changed {
            params.insert("range".into(), json!(text(d, "range")));
        } else if !remove.is_empty() {
            // A new range rebuilds the series; removals only apply to the current ones.
            params.insert("removeSeries".into(), json!(remove));
        }
        if text(d, "categories") != text(d, "categories0") || (range_changed && !text(d, "categories").is_empty()) {
            params.insert("categories".into(), json!(text(d, "categories")));
        }
        if params.len() == 1 {
            *open = false;
            return;
        }
        match app.run("chart.selectData", Json::Object(params)) {
            Ok(_) => *open = false,
            Err(e) => app.message = Some((d.title.clone(), crate::clean_error(&e))),
        }
    }
}

#[cfg(test)]
mod all_charts_tests {
    use super::ALL_CHARTS;
    use turaexcel_engine::cmd::insert::chart_kind;
    use turaexcel_engine::model::ChartKind;

    #[test]
    fn all_charts_and_change_chart_type_offer_every_chart_type() {
        use ChartKind::*;
        let offered: Vec<ChartKind> = ALL_CHARTS.iter().map(|(t, s, _)| chart_kind(t, s)).collect();
        for k in [
            ColumnClustered,
            ColumnStacked,
            ColumnStacked100,
            BarClustered,
            BarStacked,
            BarStacked100,
            Line,
            LineMarkers,
            LineStacked,
            LineStacked100,
            LineStacked100Markers,
            Pie,
            Doughnut,
            Area,
            AreaStacked,
            AreaStacked100,
            Scatter,
            ScatterLines,
            Bubble,
            Radar,
            Histogram,
            Pareto,
            Waterfall,
            Funnel,
            Treemap,
            Sunburst,
            BoxWhisker,
            Stock,
            Combo,
        ] {
            assert!(offered.contains(&k), "{k:?} is offered");
        }
    }
}
