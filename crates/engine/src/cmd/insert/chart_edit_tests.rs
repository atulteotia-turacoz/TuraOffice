use turappt_model::chart::{ChartType, DataTable, TrendlineType};

use super::*;

fn chart_of(s: &Session, id: u64) -> Chart {
    match s.doc().ok().and_then(|d| d.shape(ShapeId(id as u32))).map(|sh| &sh.kind) {
        Some(ShapeKind::Chart(c)) => (**c).clone(),
        k => panic!("not a chart: {k:?}"),
    }
}

fn chart(kind: &str) -> (Session, u64) {
    let mut s = Session::with_new();
    let id = s.execute("insert.chart", &json!({"type": kind})).unwrap()["id"].as_u64().unwrap();
    (s, id)
}

/// Edit Data's grid through commands: each change is one undo step, and `chart.sheet` reads it.
#[test]
fn the_data_sheet_edits_cell_by_cell_and_undoes() {
    let (mut s, id) = chart("column");
    s.execute("chart.cell", &json!({"id": id, "row": 0, "column": 1, "value": "North"})).unwrap();
    s.execute("chart.cell", &json!({"id": id, "row": 2, "column": 1, "value": 12.5})).unwrap();
    s.execute("chart.insertCategory", &json!({"id": id, "at": 0, "name": "Q0"})).unwrap();
    s.execute("chart.deleteSeries", &json!({"id": id, "at": 2})).unwrap();
    s.execute("chart.insertSeries", &json!({"id": id, "name": "South"})).unwrap();
    let rows = s.execute("chart.sheet", &json!({"id": id})).unwrap()["rows"].clone();
    assert_eq!(rows[0], json!(["", "North", "Series 2", "South"]));
    assert_eq!(rows[1], json!(["Q0", "", "", ""]));
    assert_eq!(rows[3], json!(["Q2", "12.5", "4.1", ""]));
    let c = chart_of(&s, id);
    assert_eq!(c.categories.len(), 5);
    assert!(c.series.iter().all(|x| x.values.len() == 5));
    s.execute("chart.deleteCategory", &json!({"id": id, "at": 0})).unwrap();
    assert_eq!(chart_of(&s, id).categories, ["Q1", "Q2", "Q3", "Q4"]);
    for _ in 0..3 {
        s.execute("edit.undo", &json!({})).unwrap();
    }
    assert_eq!(chart_of(&s, id).series.len(), 3, "the deleted series is back");
    assert_eq!(chart_of(&s, id).series[2].name, "Series 3");
    // Refusals change nothing.
    let before = chart_of(&s, id);
    assert!(s.execute("chart.cell", &json!({"id": id, "row": 1, "column": 1, "value": "lots"})).is_err());
    assert!(s.execute("chart.deleteSeries", &json!({"id": id, "at": 9})).is_err());
    assert!(s.execute("chart.cell", &json!({"id": id, "row": 1})).is_err());
    assert_eq!(chart_of(&s, id), before);
}

/// The dialog's whole-sheet commit keeps each series' formatting by where it came from.
#[test]
fn whole_sheet_edits_keep_series_formatting_by_origin() {
    let (mut s, id) = chart("column");
    s.execute("chart.options", &json!({"id": id, "trendline": "linear", "series": 2})).unwrap();
    s.execute(
        "chart.data",
        &json!({"id": id, "categories": ["A", "B"], "series": [
            {"name": "Third", "values": [1, 2], "from": 2},
            {"name": "New", "values": [3, null], "from": null}
        ]}),
    )
    .unwrap();
    let c = chart_of(&s, id);
    assert_eq!(c.series[0].name, "Third");
    assert_eq!(c.series[0].trendlines.len(), 1, "the moved series keeps its trendline");
    assert!(c.series[1].trendlines.is_empty());
    assert_eq!(c.series[1].values, [Some(3.0), None]);
}

/// Add Chart Element: axes, axis titles, data table, gridlines, legend and trendlines.
#[test]
fn chart_elements_are_set_and_refused() {
    let (mut s, id) = chart("column");
    s.execute(
        "chart.options",
        &json!({"id": id, "categoryAxis": false, "valueAxis": false, "categoryAxisTitle": "Quarter", "valueAxisTitle": true,
                "dataTable": "noKeys", "minorGridlines": true, "legend": "tr", "trendline": "movingAvg"}),
    )
    .unwrap();
    let c = chart_of(&s, id);
    assert!(c.x_hidden && c.y_hidden && c.minor_gridlines);
    assert_eq!(c.axis_titles, (Some("Quarter".into()), Some("Axis Title".into())));
    assert_eq!(c.data_table, Some(DataTable { show_keys: false, ..Default::default() }));
    assert_eq!(c.legend.as_deref(), Some("tr"));
    assert!(
        c.series.iter().all(|x| x.trendlines.len() == 1 && x.trendlines[0].kind == TrendlineType::MovingAvg && x.trendlines[0].period == Some(2))
    );
    s.execute("chart.options", &json!({"id": id, "categoryAxisTitle": null, "dataTable": false, "trendline": "none", "categoryAxis": true})).unwrap();
    let c = chart_of(&s, id);
    assert!(!c.x_hidden && c.axis_titles.0.is_none() && c.data_table.is_none());
    assert!(c.series.iter().all(|x| x.trendlines.is_empty()));
    // A legend place that isn't one, a trendline on a pie, an unknown trendline: refused, unchanged.
    let before = chart_of(&s, id);
    assert!(s.execute("chart.options", &json!({"id": id, "legend": "middle"})).is_err());
    assert!(s.execute("chart.options", &json!({"id": id, "trendline": "cubic"})).is_err());
    assert_eq!(chart_of(&s, id), before);
    let (mut p, pie) = chart("pie");
    assert!(p.execute("chart.options", &json!({"id": pie, "trendline": "linear"})).is_err());
    assert_eq!(chart_of(&p, pie).kind, ChartType::Pie);
}

/// Add Chart Element › Data Labels: a place the chart type takes, callouts, and off again.
#[test]
fn data_label_positions_and_callouts() {
    let (mut s, id) = chart("column");
    s.execute("chart.options", &json!({"id": id, "dataLabels": "insideBase"})).unwrap();
    let c = chart_of(&s, id);
    assert!(c.data_labels && !c.label_callout);
    assert_eq!(c.label_pos.as_deref(), Some("inBase"));
    s.execute("chart.options", &json!({"id": id, "dataLabels": "callout"})).unwrap();
    let c = chart_of(&s, id);
    assert!(c.data_labels && c.label_callout);
    s.execute("chart.options", &json!({"id": id, "dataLabels": false})).unwrap();
    let c = chart_of(&s, id);
    assert!(!c.data_labels && !c.label_callout);
    // A column chart has no "above"; a line chart has no "inside end"; unknown names are refused.
    assert!(s.execute("chart.options", &json!({"id": id, "dataLabels": "above"})).is_err());
    assert!(s.execute("chart.options", &json!({"id": id, "dataLabels": "middle"})).is_err());
    let (mut l, line) = chart("line");
    assert!(l.execute("chart.options", &json!({"id": line, "dataLabels": "insideEnd"})).is_err());
    l.execute("chart.options", &json!({"id": line, "dataLabels": "below"})).unwrap();
    assert_eq!(chart_of(&l, line).label_pos.as_deref(), Some("b"));
    let (mut p, pie) = chart("pie");
    p.execute("chart.options", &json!({"id": pie, "dataLabels": "bestFit"})).unwrap();
    assert_eq!(chart_of(&p, pie).label_pos.as_deref(), Some("bestFit"));
}

/// Add Chart Element › Error Bars: each kind with its default amount, then the amount,
/// direction and end style; one series only; none on a pie.
#[test]
fn error_bars_are_set_changed_and_refused() {
    let (mut s, id) = chart("column");
    s.execute("chart.options", &json!({"id": id, "errorBars": "percentage"})).unwrap();
    let c = chart_of(&s, id);
    assert!(c.series.iter().all(|x| x.error_bars.as_ref().is_some_and(|e| e.val_type == "percentage" && e.value == 5.0 && e.end_cap)));
    s.execute("chart.options", &json!({"id": id, "errorAmount": 10, "errorDirection": "plus", "errorEndStyle": "noCap", "series": 1})).unwrap();
    let c = chart_of(&s, id);
    let e = c.series[1].error_bars.clone().unwrap();
    assert_eq!((e.value, e.bar_type.as_str(), e.end_cap), (10.0, "plus", false));
    assert_eq!(c.series[0].error_bars.as_ref().map(|e| e.value), Some(5.0));
    s.execute("chart.options", &json!({"id": id, "errorBars": "standardDeviation"})).unwrap();
    let c = chart_of(&s, id);
    assert!(c.series.iter().all(|x| x.error_bars.as_ref().is_some_and(|e| e.val_type == "stdDev" && e.value == 1.0)));
    assert_eq!(c.series[1].error_bars.as_ref().map(|e| e.bar_type.as_str()), Some("plus"), "the direction stays");
    s.execute("chart.options", &json!({"id": id, "errorBars": "custom", "errorPlus": [1, 2, null, 4], "errorMinus": [0.5], "series": 0})).unwrap();
    let e = chart_of(&s, id).series[0].error_bars.clone().unwrap();
    assert_eq!((e.val_type.as_str(), e.plus.len(), e.minus), ("cust", 4, vec![Some(0.5)]));
    s.execute("chart.options", &json!({"id": id, "errorBars": "none"})).unwrap();
    assert!(chart_of(&s, id).series.iter().all(|x| x.error_bars.is_none()));
    // Nothing to change, a bad amount or direction, a pie: refused.
    assert!(s.execute("chart.options", &json!({"id": id, "errorAmount": 2})).is_err());
    assert!(s.execute("chart.options", &json!({"id": id, "errorBars": "fixed", "errorAmount": -1})).is_err());
    assert!(s.execute("chart.options", &json!({"id": id, "errorBars": "fixed", "errorDirection": "up"})).is_err());
    let (mut p, pie) = chart("pie");
    assert!(p.execute("chart.options", &json!({"id": pie, "errorBars": "standardError"})).is_err());
}

/// Add Chart Element › Lines and Up/Down Bars on a line chart; refused where they don't apply.
#[test]
fn line_chart_lines_and_up_down_bars() {
    let (mut s, id) = chart("line");
    s.execute("chart.options", &json!({"id": id, "highLowLines": true, "dropLines": true, "upDownBars": true})).unwrap();
    let c = chart_of(&s, id);
    assert!(c.hi_low_lines && c.drop_lines && c.up_down_bars);
    s.execute("chart.options", &json!({"id": id, "highLowLines": false, "upDownBars": false})).unwrap();
    let c = chart_of(&s, id);
    assert!(!c.hi_low_lines && c.drop_lines && !c.up_down_bars);
    let (mut col, cid) = chart("column");
    assert!(col.execute("chart.options", &json!({"id": cid, "highLowLines": true})).is_err());
    assert!(col.execute("chart.options", &json!({"id": cid, "upDownBars": true})).is_err());
    let (mut a, aid) = chart("area");
    a.execute("chart.options", &json!({"id": aid, "dropLines": true})).unwrap();
    assert!(a.execute("chart.options", &json!({"id": aid, "highLowLines": true})).is_err());
}

/// A combo chart's series goes on the secondary axis and back; other charts refuse.
#[test]
fn combo_series_move_to_the_secondary_axis() {
    let (mut s, id) = chart("combo");
    s.execute("chart.options", &json!({"id": id, "secondaryAxis": true, "series": 2})).unwrap();
    assert_eq!(chart_of(&s, id).series.iter().map(|x| x.secondary_axis).collect::<Vec<_>>(), [false, false, true]);
    s.execute("chart.options", &json!({"id": id, "secondaryAxis": false, "series": 2})).unwrap();
    assert!(chart_of(&s, id).series.iter().all(|x| !x.secondary_axis));
    assert!(s.execute("chart.options", &json!({"id": id, "secondaryAxis": true})).is_err());
    let (mut c, col) = chart("column");
    assert!(c.execute("chart.options", &json!({"id": col, "secondaryAxis": true, "series": 0})).is_err());
}

/// Chart Styles and Change Colors: each is one undo step, refuses what is not a look or a
/// palette, and is offered only with a chart selected.
#[test]
fn chart_styles_and_colors_apply_undo_and_refuse_bad_values() {
    let (mut s, id) = chart("column");
    let enabled = |s: &Session, cmd: &str| crate::find_command(cmd).is_some_and(|spec| spec.info(s).enabled);
    assert!(enabled(&s, "chart.style") && enabled(&s, "chart.colors"));
    let before = chart_of(&s, id);
    s.execute("chart.style", &json!({"id": id, "style": 5})).unwrap();
    let styled = chart_of(&s, id);
    assert_eq!(styled.chart_style, Some(5));
    assert!(matches!(styled.series[0].fill, Some(Fill::Gradient(_))));
    s.execute("chart.colors", &json!({"id": id, "palette": "monochrome4"})).unwrap();
    let recoloured = chart_of(&s, id);
    assert_eq!((recoloured.palette.as_str(), recoloured.chart_style), ("monochrome4", Some(5)));
    assert_ne!(recoloured.series[0].fill, styled.series[0].fill);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(chart_of(&s, id), styled, "undo takes the colours back");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(chart_of(&s, id), before, "and then the style");
    for bad in [json!({"id": id, "style": 0}), json!({"id": id, "style": 15}), json!({"id": id, "style": "gradient"}), json!({"id": id})] {
        assert!(s.execute("chart.style", &bad).is_err(), "{bad}");
    }
    for bad in [json!({"id": id, "palette": "rainbow"}), json!({"id": id, "palette": "monochrome7"}), json!({"id": id})] {
        assert!(s.execute("chart.colors", &bad).is_err(), "{bad}");
    }
    assert!(s.execute("chart.options", &json!({"id": id, "palette": "plaid"})).is_err());
    s.execute("chart.options", &json!({"id": id, "palette": "colorful2"})).unwrap();
    assert_eq!(chart_of(&s, id).series[1].fill, Some(Fill::solid(ColorRef::scheme(SchemeSlot::Accent3))));
    // Not offered for anything but a chart.
    let mut t = Session::with_new();
    t.execute("insert.textBox", &json!({"rect": [50, 50, 400, 40], "text": "x"})).unwrap();
    assert!(!enabled(&t, "chart.style") && !enabled(&t, "chart.colors"));
    // Named by id (as from the CLI or MCP), a chart takes its look whatever is selected.
    let (mut u, chart_id) = chart("pie");
    u.execute("insert.textBox", &json!({"rect": [50, 50, 400, 40], "text": "x"})).unwrap();
    assert!(u.execute("chart.style", &json!({"style": 3})).is_err(), "the text box is no chart");
    u.execute("chart.style", &json!({"id": chart_id, "style": 3})).unwrap();
    assert_eq!(chart_of(&u, chart_id).chart_style, Some(3));
}
