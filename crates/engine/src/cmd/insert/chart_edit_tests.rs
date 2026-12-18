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
