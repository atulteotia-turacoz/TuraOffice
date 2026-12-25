//! Renaming a sheet isn't an edit of the cells whose formulas follow it, so a protected sheet
//! doesn't refuse it; its locked cells and the workbook's protected structure still refuse theirs.

use serde_json::json;
use turaexcel_engine::Session;

use crate::saved_objects::run;

const LOCKED: &str = "on a protected sheet";

/// Data (protected, formulas on Planning and on itself) and Planning (not protected).
fn book() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Data"}));
    run(&mut s, "home.insertSheet", json!({"name": "Planning"}));
    run(&mut s, "range.setValues", json!({"sheet": "Planning", "range": "A1", "values": [[1], [2], [3]]}));
    run(&mut s, "range.setValues", json!({"sheet": "Data", "range": "A1", "values": [["=Planning!A3*2"], ["=SUM(Planning!A1:A3)"], ["=Data!A1+1"]]}));
    run(&mut s, "sheet.activate", json!({"sheet": "Data"}));
    run(&mut s, "review.protectSheet", json!({"password": "pw"}));
    s
}

fn formulas(s: &Session, sheet: &str) -> Vec<String> {
    let wb = &s.doc().unwrap().wb;
    let sh = wb.sheet(wb.sheet_index(sheet).unwrap()).unwrap();
    assert_eq!(sh.is_protected(), sheet != "Planning" && sheet != "Plan 2027", "{sheet}");
    sh.cells.iter().filter_map(|(_, c)| c.formula.as_ref().map(|f| f.text.to_string())).collect()
}

fn refused(s: &mut Session, id: &str, p: serde_json::Value) {
    let before = s.doc().unwrap().wb.clone();
    let e = s.execute(id, p).unwrap_err().to_string();
    assert!(e.contains(LOCKED), "{id}: {e}");
    assert!(std::sync::Arc::ptr_eq(&before, &s.doc().unwrap().wb), "{id} changed the workbook");
}

#[test]
fn formulas_on_a_protected_sheet_follow_a_renamed_sheet() {
    let mut s = book();
    run(&mut s, "sheet.rename", json!({"sheet": "Planning", "name": "Plan 2027"}));
    assert_eq!(formulas(&s, "Data"), ["'Plan 2027'!A3*2", "SUM('Plan 2027'!A1:A3)", "Data!A1+1"]);
    run(&mut s, "sheet.rename", json!({"sheet": "Data", "name": "Facts"}));
    assert_eq!(formulas(&s, "Facts"), ["'Plan 2027'!A3*2", "SUM('Plan 2027'!A1:A3)", "Facts!A1+1"]);
    // A row inserted in the open sheet moves them too.
    run(&mut s, "home.insertRows", json!({"sheet": "Plan 2027", "rows": "2:2"}));
    assert_eq!(formulas(&s, "Facts"), ["'Plan 2027'!A4*2", "SUM('Plan 2027'!A1:A4)", "Facts!A1+1"]);
    for _ in 0..3 {
        run(&mut s, "edit.undo", json!({}));
    }
    assert_eq!(formulas(&s, "Data"), ["Planning!A3*2", "SUM(Planning!A1:A3)", "Data!A1+1"]);
}

#[test]
fn two_protected_sheets_that_refer_to_each_other_can_both_be_renamed() {
    let mut s = book();
    run(&mut s, "home.insertSheet", json!({"name": "Report"}));
    run(&mut s, "range.setValues", json!({"sheet": "Report", "range": "A1", "values": [["=Data!A1"]]}));
    run(&mut s, "sheet.activate", json!({"sheet": "Report"}));
    run(&mut s, "review.protectSheet", json!({}));
    run(&mut s, "sheet.rename", json!({"sheet": "Data", "name": "Facts"}));
    assert_eq!(formulas(&s, "Report"), ["Facts!A1"]);
}

#[test]
fn renaming_opens_no_way_into_a_protected_sheet() {
    let mut s = book();
    run(&mut s, "sheet.rename", json!({"sheet": "Planning", "name": "Plan 2027"}));
    run(&mut s, "sheet.rename", json!({"sheet": "Data", "name": "Facts"}));
    refused(&mut s, "cell.set", json!({"sheet": "Facts", "cell": "A1", "input": "5"}));
    refused(&mut s, "cell.set", json!({"sheet": "Facts", "cell": "C9", "input": "5"}));
    refused(&mut s, "range.setValues", json!({"sheet": "Facts", "range": "A1", "values": [["='Plan 2027'!A3*2+1"]]}));
    refused(&mut s, "home.insertRows", json!({"sheet": "Facts", "rows": "1:1"}));
    assert!(s.execute("review.unprotectSheet", json!({"sheet": "Facts", "password": "no"})).is_err());

    run(&mut s, "review.protectWorkbook", json!({}));
    for sheet in ["Facts", "Plan 2027"] {
        assert!(s.execute("sheet.rename", json!({"sheet": sheet, "name": "Other"})).is_err(), "{sheet}");
    }
}
