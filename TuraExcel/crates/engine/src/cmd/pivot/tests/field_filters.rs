//! Label, date and value filters on row and column fields (Excel's Label Filters, Date Filters
//! and Value Filters), checked against what Excel shows for the same data.

use super::{find_row, pt, sales, text, val};
use crate::Session;
use serde_json::json;
use turaexcel_core::{CellRef, Value};

/// Sales by Region (rows) with the given extra row fields; East 415, West 285, North 135.
fn by_region(rows: &[&str]) -> Session {
    let mut s = sales();
    s.execute("insert.pivotTable", json!({})).unwrap();
    for f in rows {
        s.execute("pivot.addField", json!({"field": f, "area": "rows"})).unwrap();
    }
    s.execute("pivot.addField", json!({"field": "Sales", "area": "values"})).unwrap();
    s
}

/// The value next to the row labelled `label` in the report's first column.
fn value_of(s: &Session, label: &str) -> Option<Value> {
    let r = find_row(s, label)?;
    let c = pt(s).last_range.unwrap().start.col + 1;
    Some(val(s, &CellRef::new(r, c).a1()))
}

fn grand(s: &Session) -> f64 {
    value_of(s, "Grand Total").and_then(|v| v.as_f64()).unwrap()
}

#[test]
fn top_10_by_items_keeps_the_largest_and_totals_only_them() {
    let mut s = by_region(&["Region"]);
    s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "top10", "value": 2})).unwrap();
    assert_eq!(value_of(&s, "East"), Some(Value::Number(415.0)));
    assert_eq!(value_of(&s, "West"), Some(Value::Number(285.0)));
    assert_eq!(find_row(&s, "North"), None);
    assert_eq!(grand(&s), 700.0, "hidden items leave the grand total");
    // Bottom 1.
    s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "top10", "value": 1, "order": "bottom"})).unwrap();
    assert_eq!(find_row(&s, "East"), None);
    assert_eq!(grand(&s), 135.0);
    // Clearing shows everything again.
    s.execute("pivot.fieldFilter", json!({"field": "Region", "clear": true})).unwrap();
    assert_eq!(grand(&s), 835.0);
}

#[test]
fn top_10_by_percent_and_by_sum() {
    let mut s = by_region(&["Region"]);
    // 40% of 835 is 334: East (415) alone reaches it.
    s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "top10", "by": "percent", "value": 40})).unwrap();
    assert_eq!(grand(&s), 415.0);
    // 60% is 501: East then West.
    s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "top10", "by": "percent", "value": 60})).unwrap();
    assert_eq!(grand(&s), 700.0);
    // Sum 500: East (415) then West.
    s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "top10", "by": "sum", "value": 500})).unwrap();
    assert_eq!(grand(&s), 700.0);
    assert!(s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "top10", "by": "percent", "value": 120})).is_err());
    assert!(s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "top10", "value": 1.5})).is_err());
}

#[test]
fn value_comparisons_test_each_items_total() {
    let mut s = by_region(&["Region"]);
    s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "valueGreaterThan", "value": 200})).unwrap();
    assert_eq!(grand(&s), 700.0);
    s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "valueBetween", "value": 100, "value2": 300})).unwrap();
    assert_eq!(grand(&s), 420.0);
    assert_eq!(find_row(&s, "East"), None);
    s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "valueNotBetween", "value": 300, "value2": 100})).unwrap();
    assert_eq!(grand(&s), 415.0);
    assert!(s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "valueEqual", "value": "x"})).is_err());
    assert!(s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "valueEqual", "value": 1, "measure": "Nope"})).is_err());
}

#[test]
fn a_value_filter_on_an_inner_field_ranks_within_each_outer_item() {
    let mut s = by_region(&["Region", "Product"]);
    s.execute("pivot.fieldFilter", json!({"field": "Product", "type": "top10", "value": 1})).unwrap();
    // East: Pears 195; West: Apples 170; North: Apples 90.
    assert_eq!(value_of(&s, "East"), Some(Value::Number(195.0)), "the subtotal follows the filter");
    assert_eq!(grand(&s), 455.0);
    assert!(find_row(&s, "Plums").is_none());
}

#[test]
fn label_filters_match_captions_with_wildcards() {
    let mut s = by_region(&["Product"]);
    s.execute("pivot.fieldFilter", json!({"field": "Product", "type": "captionBeginsWith", "value": "p"})).unwrap();
    assert_eq!(grand(&s), 415.0);
    assert!(find_row(&s, "Apples").is_none());
    s.execute("pivot.fieldFilter", json!({"field": "Product", "type": "captionEqual", "value": "?ears"})).unwrap();
    assert_eq!(grand(&s), 270.0);
    s.execute("pivot.fieldFilter", json!({"field": "Product", "type": "captionNotContains", "value": "um"})).unwrap();
    assert_eq!(grand(&s), 690.0);
    s.execute("pivot.fieldFilter", json!({"field": "Product", "type": "captionBetween", "value": "B", "value2": "Pz"})).unwrap();
    assert_eq!(grand(&s), 415.0, "Pears and Plums sort between B and Pz");
    // A label filter and a value filter on one field both apply.
    s.execute("pivot.fieldFilter", json!({"field": "Product", "type": "valueGreaterThan", "value": 200})).unwrap();
    assert_eq!(grand(&s), 270.0);
    s.execute("pivot.fieldFilter", json!({"field": "Product", "clear": "label"})).unwrap();
    assert_eq!(grand(&s), 690.0);
    assert!(s.execute("pivot.fieldFilter", json!({"field": "Product", "type": "captionContains"})).is_err());
    assert!(s.execute("pivot.fieldFilter", json!({"field": "Units", "type": "captionContains", "value": "1"})).is_err(), "not on an axis");
}

#[test]
fn date_filters_test_the_records_dates() {
    let mut s = by_region(&["Region"]);
    s.execute("pivot.addField", json!({"field": "Date", "area": "columns"})).unwrap();
    s.execute("pivot.group", json!({"field": "Date", "by": "months"})).unwrap();
    s.execute("pivot.fieldFilter", json!({"field": "Date", "type": "dateBetween", "value": "2026-03-01", "value2": "2026-06-30"})).unwrap();
    // Mar–Jun: East 120 + 60, North 30, West 70.
    let last = pt(&s).last_range.unwrap();
    let grand_total = val(&s, &CellRef::new(last.end.row, last.end.col).a1());
    assert_eq!(grand_total, Value::Number(280.0));
    s.execute("pivot.fieldFilter", json!({"field": "Date", "type": "M1"})).unwrap();
    let last = pt(&s).last_range.unwrap();
    assert_eq!(val(&s, &CellRef::new(last.end.row, last.end.col).a1()), Value::Number(100.0));
    s.execute("pivot.fieldFilter", json!({"field": "Date", "type": "Q4"})).unwrap();
    let last = pt(&s).last_range.unwrap();
    assert_eq!(val(&s, &CellRef::new(last.end.row, last.end.col).a1()), Value::Number(210.0));
    assert!(s.execute("pivot.fieldFilter", json!({"field": "Date", "type": "dateEqual", "value": "soon"})).is_err());
}

#[test]
fn dates_relative_to_today() {
    let today = turaexcel_calc::now_serial().floor();
    let mut s = Session::new();
    s.new_workbook();
    let rows = json!([["When", "N"], [today - 1.0, 1], [today, 10], [today + 1.0, 100], [today - 400.0, 1000]]);
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    s.execute("home.numberFormat", json!({"range": "A2:A5", "format": "yyyy-mm-dd"})).unwrap();
    s.execute("selection.set", json!({"range": "A1"})).unwrap();
    s.execute("insert.pivotTable", json!({})).unwrap();
    s.execute("pivot.addField", json!({"field": "When", "area": "rows"})).unwrap();
    s.execute("pivot.addField", json!({"field": "N", "area": "values"})).unwrap();
    for (ty, want) in [("yesterday", 1.0), ("today", 10.0), ("tomorrow", 100.0), ("lastYear", 1000.0)] {
        s.execute("pivot.fieldFilter", json!({"field": "When", "type": ty})).unwrap();
        assert_eq!(grand(&s), want, "{ty}");
    }
    s.execute("pivot.fieldFilter", json!({"field": "When", "type": "dateNewerThanOrEqual", "value": today})).unwrap();
    assert_eq!(grand(&s), 110.0);
}

#[test]
fn a_value_filter_follows_its_value_field() {
    let mut s = by_region(&["Region"]);
    s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "top10", "value": 1})).unwrap();
    s.execute("pivot.valueSettings", json!({"field": "Sum of Sales", "name": "Revenue"})).unwrap();
    assert_eq!(pt(&s).rows[0].value_filter.as_ref().unwrap().measure.as_deref(), Some("Revenue"));
    assert_eq!(grand(&s), 415.0);
    s.execute("pivot.removeField", json!({"field": "Revenue", "area": "values"})).unwrap();
    assert!(pt(&s).rows[0].value_filter.is_none(), "removing the value field removes its filter");
    let _ = text(&s, "A1");
}

#[test]
fn field_filters_are_kept_in_xlsx() {
    let mut s = by_region(&["Region", "Product"]);
    s.execute("pivot.fieldFilter", json!({"field": "Region", "type": "top10", "value": 2, "by": "items"})).unwrap();
    s.execute("pivot.fieldFilter", json!({"field": "Product", "type": "captionNotEqual", "value": "Plums"})).unwrap();
    let before = pt(&s);
    let wb = &s.doc().unwrap().wb;
    let (back, _) = turaexcel_xlsx::read_xlsx(&turaexcel_xlsx::write_xlsx(wb).unwrap()).unwrap();
    let after = back.sheets.iter().flat_map(|sh| sh.pivots.iter()).next().unwrap().clone();
    assert_eq!(after.rows[0].value_filter, before.rows[0].value_filter);
    assert_eq!(after.rows[1].label_filter, before.rows[1].label_filter);
}
