//! Format Chart › Axis Options, continued: display units, minor units, minor gridlines, tick
//! marks, the category axis' type and date units; and a line chart's up/down bars, drop lines and
//! high-low lines.

use egui::Ui;
use serde_json::{Value as Json, json};
use turaexcel_engine::model::{CategoryAxisType, Chart, ChartKind, DisplayUnits, TickMark, TimeUnit};

use super::{axis_param, axis_text};
use crate::SheetApp;

const UNITS: [(&str, Option<&str>); 10] = [
    ("None", None),
    ("Hundreds", Some("hundreds")),
    ("Thousands", Some("thousands")),
    ("10000", Some("tenThousands")),
    ("100000", Some("hundredThousands")),
    ("Millions", Some("millions")),
    ("10000000", Some("tenMillions")),
    ("100000000", Some("hundredMillions")),
    ("Billions", Some("billions")),
    ("Trillions", Some("trillions")),
];
const TICKS: [(&str, &str); 4] = [("None", "none"), ("Inside", "inside"), ("Outside", "outside"), ("Cross", "cross")];
const TIME: [(&str, Option<&str>); 4] = [("Automatic", None), ("Days", Some("days")), ("Months", Some("months")), ("Years", Some("years"))];

fn tick_name(t: Option<TickMark>) -> &'static str {
    match t {
        Some(TickMark::Inside) => "Inside",
        Some(TickMark::Outside) => "Outside",
        Some(TickMark::Cross) => "Cross",
        _ => "None",
    }
}

fn time_name(t: Option<TimeUnit>) -> &'static str {
    match t {
        Some(TimeUnit::Days) => "Days",
        Some(TimeUnit::Months) => "Months",
        Some(TimeUnit::Years) => "Years",
        None => "Automatic",
    }
}

fn is_scatter(chart: &Chart) -> bool {
    matches!(chart.kind, ChartKind::Scatter | ChartKind::ScatterLines | ChartKind::Bubble)
}

fn is_line(chart: &Chart) -> bool {
    chart.series_kinds().iter().zip(&chart.series).any(|(k, s)| {
        !s.secondary
            && matches!(
                k,
                ChartKind::Line | ChartKind::LineMarkers | ChartKind::LineStacked | ChartKind::LineStacked100 | ChartKind::LineStacked100Markers
            )
    })
}

/// A drop-down of `items` (label, value) with the label `current` chosen; runs `chart.set` with
/// `key` set to the value picked.
fn choice(app: &mut SheetApp, ui: &mut Ui, id: u32, key: &str, current: &str, items: &[(&str, Json)]) {
    let lang = crate::i18n::current(ui.ctx());
    egui::ComboBox::from_id_salt(("turaexcel.chart_axis_choice", key, id)).selected_text(lang.tr(current)).show_ui(ui, |ui| {
        for (label, v) in items {
            if ui.selectable_label(*label == current, lang.tr(label)).clicked() {
                app.run_or_alert("chart.set", json!({"chart": id, key: v}));
            }
        }
    });
}

/// A number field running `chart.set` with `key` when committed (empty is automatic).
fn number(app: &mut SheetApp, ui: &mut Ui, id: u32, key: &str, current: Option<f64>) {
    let field = egui::Id::unique(("turaexcel.chart_axis_more", key, id));
    if let Some(text) = crate::widgets::committed_text(ui, field, &axis_text(current), None) {
        app.run_or_alert("chart.set", json!({"chart": id, key: axis_param(&text)}));
    }
}

/// The value axis' display units, minor unit, minor gridlines and tick marks.
pub(super) fn value_axis(app: &mut SheetApp, ui: &mut Ui, chart: &Chart) {
    let lang = crate::i18n::current(ui.ctx());
    let (id, a) = (chart.id, &chart.axes);
    let unit_name = match a.display_units {
        None => "None",
        Some(DisplayUnits::Custom(_)) => "Custom",
        Some(u) => UNITS.iter().find(|(_, v)| *v == u.xml_name()).map_or("None", |(l, _)| *l),
    };
    let units: Vec<(&str, Json)> = UNITS.iter().map(|(l, v)| (*l, v.map_or(Json::Null, |v| json!(v)))).collect();
    let ticks: Vec<(&str, Json)> = TICKS.iter().map(|(l, v)| (*l, json!(v))).collect();
    let mut minor = a.minor_gridlines;
    if ui.checkbox(&mut minor, lang.tr("Minor gridlines")).changed() {
        app.run_or_alert("chart.set", json!({"chart": id, "minorGridlines": minor}));
    }
    egui::Grid::new(("turaexcel.chart_axis_more", id)).num_columns(2).show(ui, |ui| {
        ui.label(lang.tr("Display units:"));
        choice(app, ui, id, "displayUnits", unit_name, &units);
        ui.end_row();
        ui.label(lang.tr("Value axis minor unit:"));
        number(app, ui, id, "minorUnit", a.value_minor);
        ui.end_row();
        if is_scatter(chart) {
            ui.label(lang.tr("Horizontal axis minor unit:"));
            number(app, ui, id, "xMinorUnit", a.x_minor);
            ui.end_row();
        }
        for (label, key, t) in [
            ("Major tick marks:", "majorTickMark", a.value_ticks.major),
            ("Minor tick marks:", "minorTickMark", a.value_ticks.minor),
            ("Horizontal axis major tick marks:", "categoryMajorTickMark", a.category_ticks.major),
            ("Horizontal axis minor tick marks:", "categoryMinorTickMark", a.category_ticks.minor),
        ] {
            ui.label(lang.tr(label));
            choice(app, ui, id, key, tick_name(t), &ticks);
            ui.end_row();
        }
    });
    if a.display_units.is_some() {
        let mut show = !a.hide_units_label;
        if ui.checkbox(&mut show, lang.tr("Show display units label on chart")).changed() {
            app.run_or_alert("chart.set", json!({"chart": id, "showDisplayUnitsLabel": show}));
        }
    }
}

/// The category axis' type and a date axis' base, major and minor units.
pub(super) fn category_axis(app: &mut SheetApp, ui: &mut Ui, chart: &Chart) {
    if is_scatter(chart) {
        return;
    }
    let lang = crate::i18n::current(ui.ctx());
    let (id, a) = (chart.id, &chart.axes);
    let ty = match a.category_type {
        CategoryAxisType::Automatic => "Automatically select based on data",
        CategoryAxisType::Text => "Text axis",
        CategoryAxisType::Date => "Date axis",
    };
    let types = [("Automatically select based on data", json!("automatic")), ("Text axis", json!("text")), ("Date axis", json!("date"))];
    let times: Vec<(&str, Json)> = TIME.iter().map(|(l, v)| (*l, v.map_or(Json::Null, |v| json!(v)))).collect();
    let scales: Vec<(&str, Json)> = TIME.iter().skip(1).map(|(l, v)| (*l, json!(v))).collect();
    egui::Grid::new(("turaexcel.chart_date_axis", id)).num_columns(3).show(ui, |ui| {
        ui.label(lang.tr("Axis type:"));
        choice(app, ui, id, "categoryType", ty, &types);
        ui.end_row();
        if a.category_type == CategoryAxisType::Text {
            return;
        }
        ui.label(lang.tr("Base unit:"));
        choice(app, ui, id, "baseUnit", time_name(a.date_units.base), &times);
        ui.end_row();
        for (label, key, scale_key, unit) in [
            ("Major unit:", "dateMajorUnit", "dateMajorUnitScale", a.date_units.major),
            ("Minor unit:", "dateMinorUnit", "dateMinorUnitScale", a.date_units.minor),
        ] {
            ui.label(lang.tr(label));
            number(app, ui, id, key, unit.map(|(v, _)| v));
            if unit.is_some() {
                choice(app, ui, id, scale_key, time_name(unit.map(|(_, u)| u)), &scales);
            }
            ui.end_row();
        }
    });
    if a.category_type == CategoryAxisType::Automatic {
        ui.label(egui::RichText::new(lang.tr("Dates in the category cells make a date axis.")).italics());
    }
}

/// A line chart's "Lines and Bars" section.
pub(super) fn line_extras_section(app: &mut SheetApp, ui: &mut Ui, chart: &Chart) {
    if is_line(chart) {
        let lang = crate::i18n::current(ui.ctx());
        ui.collapsing(lang.tr("Lines and Up/Down Bars"), |ui| line_extras(app, ui, chart));
    }
}

/// A line chart's up/down bars, drop lines and high-low lines.
fn line_extras(app: &mut SheetApp, ui: &mut Ui, chart: &Chart) {
    let lang = crate::i18n::current(ui.ctx());
    let (id, l) = (chart.id, &chart.axes.lines);
    let mut bars = l.up_down_bars.is_some();
    if ui.checkbox(&mut bars, lang.tr("Up/down bars")).changed() {
        app.run_or_alert("chart.set", json!({"chart": id, "upDownBars": bars}));
    }
    if let Some(gap) = l.up_down_bars {
        ui.horizontal(|ui| {
            ui.label(lang.tr("Gap width (%):"));
            number(app, ui, id, "upDownBars", Some(f64::from(gap)));
        });
    }
    let mut drop = l.drop_lines;
    if ui.checkbox(&mut drop, lang.tr("Drop lines")).changed() {
        app.run_or_alert("chart.set", json!({"chart": id, "dropLines": drop}));
    }
    let mut high_low = l.high_low_lines;
    if ui.checkbox(&mut high_low, lang.tr("High-low lines")).changed() {
        app.run_or_alert("chart.set", json!({"chart": id, "highLowLines": high_low}));
    }
}
