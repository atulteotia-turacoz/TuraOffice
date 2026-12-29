//! All Charts offers combo, histogram, box and whisker, sunburst, stock and bubble charts
//! (PEND-08), and a combo shows each series' type and axis, which OK passes to `insert.chart`.

use egui_kittest::kittest::Queryable;
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::model::ChartKind;

#[test]
fn a_combo_series_moves_to_the_secondary_axis_from_the_dialog() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Quarter", "North", "South"], ["Q1", 10, 300], ["Q2", 30, 100]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:C3"})).unwrap();
    let mut h = crate::support::harness(s, 4);
    h.state_mut().open_dialog("recommendedCharts", json!({"tab": "All Charts"}));
    h.run_steps(4);
    let d = h.state_mut().dialog.as_mut().unwrap();
    d.values.insert("type".into(), json!("combo"));
    d.values.insert("subtype".into(), json!(""));
    h.run_steps(4);
    let boxes = h.query_all_by_label("Secondary axis").count();
    assert_eq!(boxes, 2, "one axis choice per series");
    h.query_all_by_label("Secondary axis").nth(1).unwrap().click();
    h.run_steps(4);
    assert!(h.state().dialog.as_ref().unwrap().values.contains_key("series"));
    h.get_by_label("   OK   ").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none());
    let c = h.state().session.active().unwrap().wb.active().unwrap().charts.last().unwrap().clone();
    assert_eq!(c.kind, ChartKind::Combo);
    assert_eq!(c.series.iter().map(|x| x.secondary).collect::<Vec<_>>(), [false, true]);
}

#[test]
fn a_stock_type_without_its_columns_says_why() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Day", "High", "Low"], ["Mon", 10, 8], ["Tue", 11, 9]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:C3"})).unwrap();
    let mut h = crate::support::harness(s, 4);
    h.state_mut().open_dialog("recommendedCharts", json!({"tab": "All Charts"}));
    h.run_steps(4);
    let d = h.state_mut().dialog.as_mut().unwrap();
    d.values.insert("type".into(), json!("stock"));
    d.values.insert("subtype".into(), json!("hlc"));
    h.run_steps(4);
    assert!(h.query_by_label_contains("in this order: high, low, close").is_some());
}
