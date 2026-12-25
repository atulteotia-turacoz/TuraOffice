//! Table slicers through edits, save and reopen.

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;

/// Two tables one above the other, with a slicer each.
fn session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Qty"], ["East", 2], ["West", 5]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B3", "name": "Sales"})).unwrap();
    s.execute("range.setValues", json!({"range": "A6", "values": [["Site", "Beds"], ["North", 1], ["South", 4]]})).unwrap();
    s.execute("insert.table", json!({"range": "A6:B8", "name": "Sites"})).unwrap();
    s.execute("insert.slicer", json!({"table": "Sales", "column": "Region", "at": "D1"})).unwrap();
    s.execute("insert.slicer", json!({"table": "Sites", "column": "Site", "at": "D9"})).unwrap();
    s
}

fn reopen(s: &mut Session) -> Json {
    let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let opened = s.execute("file.open", json!({"name": "slicers.xlsx", "base64": saved["base64"]})).unwrap();
    assert!(opened["warnings"].as_array().is_none_or(|w| w.is_empty()), "{}", opened["warnings"]);
    saved
}

/// Each slicer's table, column and selection.
fn slicers(s: &Session) -> Vec<(String, String, Option<Vec<String>>)> {
    let sheet = s.doc().unwrap().wb.active().unwrap();
    sheet.slicers.iter().map(|sl| (sl.table.clone(), sl.column.clone(), sl.selected.clone())).collect()
}

fn toggle(s: &mut Session, slicer: usize, value: &str) {
    let id = s.doc().unwrap().wb.active().unwrap().slicers[slicer].id;
    s.execute("slicer.toggle", json!({"slicer": id, "value": value})).unwrap();
}

fn hidden(s: &Session) -> Vec<u32> {
    let sheet = s.doc().unwrap().wb.active().unwrap();
    (0..9).filter(|r| sheet.is_row_hidden(*r)).map(|r| r + 1).collect()
}

#[test]
fn slicers_follow_renames_and_keep_their_selection_after_reopening() {
    let mut s = session();
    s.execute("table.rename", json!({"table": "Sales", "name": "Turnover"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "Area"})).unwrap();
    s.execute("sheet.rename", json!({"sheet": 0, "name": "Numbers"})).unwrap();
    toggle(&mut s, 0, "East");
    toggle(&mut s, 1, "South");
    assert_eq!(hidden(&s), [3, 7], "each slicer filters its own table");
    let saved = reopen(&mut s);
    assert!(saved["warnings"].is_null(), "{}", saved["warnings"]);
    let only = |v: &str| Some(vec![v.to_string()]);
    assert_eq!(slicers(&s), [("Turnover".into(), "Area".into(), only("East")), ("Sites".into(), "Site".into(), only("South"))]);
    assert_eq!(hidden(&s), [3, 7]);
    // A selection read from the file is cleared and changed like any other.
    toggle(&mut s, 0, "East");
    toggle(&mut s, 1, "North");
    assert_eq!(hidden(&s), [8]);
    reopen(&mut s);
    assert_eq!(slicers(&s).into_iter().map(|x| x.2).collect::<Vec<_>>(), [None, only("North")]);
}

#[test]
fn a_save_tells_which_slicers_lost_their_table() {
    let mut s = session();
    s.execute("table.convertToRange", json!({"table": "Sales"})).unwrap();
    let saved = reopen(&mut s);
    let told = saved["warnings"].to_string();
    assert!(told.contains("slicer") && told.contains("Region") && !told.contains("Site"), "{told}");
    assert_eq!(slicers(&s), [("Sites".into(), "Site".into(), None)]);
}

#[test]
fn a_slicer_beside_a_filtered_range_is_saved_with_its_table() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["one"], ["two"]]})).unwrap();
    s.execute("range.setValues", json!({"range": "F1", "values": [["Region"], ["East"], ["West"]]})).unwrap();
    s.execute("insert.table", json!({"range": "F1:F3", "name": "Other"})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A3"})).unwrap();
    s.execute("insert.slicer", json!({"table": "Other", "column": "Region"})).unwrap();
    toggle(&mut s, 0, "East");
    reopen(&mut s);
    assert_eq!(slicers(&s), [("Other".into(), "Region".into(), Some(vec!["East".to_string()]))]);
    let filter = s.doc().unwrap().wb.active().unwrap().autofilter.clone().unwrap();
    assert!(filter.range.a1() == "A1:A3" && filter.criteria.is_empty(), "{filter:?}");
    assert_eq!(hidden(&s), [3]);
}
