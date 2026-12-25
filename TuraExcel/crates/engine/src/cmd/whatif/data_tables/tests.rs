use super::*;
use crate::UiRequest;

fn run(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, p).unwrap()
}

fn refused(s: &mut Session, id: &str, p: Json) {
    let before = s.doc().unwrap().wb.clone();
    let e = s.execute(id, p).unwrap_err().to_string();
    assert_eq!(e, TABLE_PART, "{id}");
    assert!(std::sync::Arc::ptr_eq(&before, &s.doc().unwrap().wb), "{id}");
}

fn value(s: &Session, at: &str) -> Value {
    s.doc().unwrap().wb.active().unwrap().value(CellRef::parse(at).unwrap())
}

fn n(s: &Session, at: &str) -> f64 {
    value(s, at).as_f64().unwrap_or(f64::NAN)
}

/// The active sheet's tables: range and formula.
fn tables(s: &Session) -> Vec<(String, String)> {
    s.doc().unwrap().wb.active().unwrap().data_tables.iter().map(|t| (t.range.a1(), t.formula_text())).collect()
}

fn one(range: &str, formula: &str) -> Vec<(String, String)> {
    vec![(range.into(), formula.into())]
}

/// Factor B1, amount B2; amounts 1, 2, 3 down D3:D5, `=B2*B1` in E2 and a live table over D2:E5.
fn session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "range.setValues", json!({"range": "B1", "values": [[10], [1000]]}));
    run(&mut s, "range.setValues", json!({"range": "D2", "values": [[null, "=B2*B1"], [1], [2], [3]]}));
    run(&mut s, "cell.set", json!({"cell": "H1", "input": "=SUM(E3:E5)"}));
    let r = run(&mut s, "data.dataTable", json!({"range": "$D$2:$E$5", "columnInput": "$B$2"}));
    assert_eq!((&r["formula"], &r["static"]), (&json!("{=TABLE(,B2)}"), &json!(false)));
    assert_eq!(n(&s, "H1"), 60.0);
    s
}

#[test]
fn a_data_table_follows_its_inputs_and_undo() {
    let mut s = session();
    run(&mut s, "cell.set", json!({"cell": "B1", "input": "20"}));
    assert_eq!([n(&s, "E3"), n(&s, "H1")], [20.0, 120.0]);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!([n(&s, "E3"), n(&s, "H1")], [10.0, 60.0]);
    // The graph and the table still work after the undo.
    run(&mut s, "cell.set", json!({"cell": "D3", "input": "7"}));
    assert_eq!([n(&s, "E3"), n(&s, "H1")], [70.0, 120.0]);
    // A copy of the sheet has a live table of its own.
    run(&mut s, "sheet.move", json!({"sheet": 0, "to": 1, "copy": true}));
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "cell.set", json!({"cell": "B1", "input": "1"}));
    assert_eq!(n(&s, "E5"), 3.0);
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    assert_eq!(n(&s, "E5"), 30.0);
}

#[test]
fn part_of_a_data_table_cannot_be_changed() {
    let mut s = session();
    refused(&mut s, "cell.set", json!({"cell": "E4", "input": "5"}));
    refused(&mut s, "edit.clearContents", json!({"range": "E3:E4"}));
    for (id, p) in [
        ("home.insertRows", json!({"rows": "4:4"})),
        ("home.deleteRows", json!({"rows": "2:2"})),
        ("home.insertColumns", json!({"cols": "E:E"})),
        ("home.insertCells", json!({"range": "E1", "shift": "down"})),
        ("home.deleteCells", json!({"range": "A3:C3", "shift": "left"})),
        ("range.move", json!({"range": "E3:E5", "to": "J3"})),
    ] {
        refused(&mut s, id, p);
    }
    // The edges are ordinary cells; all the results together can be cleared, which removes it.
    run(&mut s, "cell.set", json!({"cell": "D4", "input": "4"}));
    assert_eq!(n(&s, "E4"), 40.0);
    run(&mut s, "edit.clearContents", json!({"range": "E3:E5"}));
    assert_eq!((tables(&s), value(&s, "E3")), (vec![], Value::Empty));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!((tables(&s), n(&s, "E4")), (one("D2:E5", "TABLE(,B2)"), 40.0));
}

#[test]
fn a_data_table_moves_with_its_cells_and_input() {
    let mut s = session();
    run(&mut s, "home.insertRows", json!({"rows": "1:2"}));
    run(&mut s, "home.insertColumns", json!({"cols": "C:C"}));
    assert_eq!(tables(&s), one("E4:F7", "TABLE(,B4)"));
    run(&mut s, "range.move", json!({"range": "B4", "to": "A9"}));
    run(&mut s, "range.move", json!({"range": "E4:F7", "to": "J1"}));
    assert_eq!(tables(&s), one("J1:K4", "TABLE(,A9)"));
    run(&mut s, "cell.set", json!({"cell": "B3", "input": "100"}));
    assert_eq!([n(&s, "K2"), n(&s, "K4"), n(&s, "I3")], [100.0, 300.0, 600.0]);
    // The results keep their place in a deleted row of another table above, and go with their own.
    run(&mut s, "home.deleteRows", json!({"rows": "1:4"}));
    assert_eq!(tables(&s), vec![]);
}

#[test]
fn a_data_table_cut_to_another_sheet_takes_its_input_along_or_stays() {
    let mut s = session();
    run(&mut s, "home.insertSheet", json!({"name": "Other"}));
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    let cut_to_other = |s: &mut Session, range: &str| {
        run(s, "sheet.activate", json!({"sheet": 0}));
        run(s, "edit.cut", json!({"range": range}));
        run(s, "sheet.activate", json!({"sheet": "Other"}));
        s.execute("edit.paste", json!({"at": "A1"}))
    };
    assert!(cut_to_other(&mut s, "D2:E5").unwrap_err().to_string().contains("input cells"));
    cut_to_other(&mut s, "B1:E5").unwrap();
    assert_eq!(tables(&s), one("C2:D5", "TABLE(,A2)"));
    run(&mut s, "cell.set", json!({"cell": "A1", "input": "3"}));
    assert_eq!(n(&s, "D5"), 9.0);
}

#[test]
fn a_deleted_input_cell_gives_ref_errors_and_says_so() {
    let mut s = session();
    s.take_ui_requests();
    let r = run(&mut s, "home.deleteCells", json!({"range": "B2", "shift": "up"}));
    assert_eq!(value(&s, "E4"), Value::Error(turaexcel_core::CellError::Ref));
    assert!(r["warnings"][0].as_str().unwrap().contains("Sheet1!D2:E5"), "{r}");
    assert!(matches!(s.take_ui_requests().as_slice(), [UiRequest::Message(m)] if m.contains("lost an input cell")));
}

/// In the modes that leave tables for F9 the results stay, marked: in the command's result, in
/// that of a save, and not in a message at each edit.
#[test]
fn results_left_for_f9_are_reported() {
    for mode in ["manual", "automaticExceptTables"] {
        let mut s = session();
        run(&mut s, "formulas.calculationOptions", json!({"mode": mode}));
        s.take_ui_requests();
        let r = run(&mut s, "cell.set", json!({"cell": "B1", "input": "20"}));
        assert_eq!(n(&s, "E3"), 10.0);
        assert!(r["warnings"][0].as_str().unwrap().contains("F9"), "{mode}: {r}");
        assert!(s.take_ui_requests().is_empty());
        let saved = run(&mut s, "file.saveBytes", json!({"format": "xlsx"}));
        assert!(saved["warnings"][0].as_str().unwrap().contains("Sheet1!D2:E5"), "{mode}");
        run(&mut s, "formulas.calculateNow", json!({}));
        assert_eq!(n(&s, "E3"), 20.0);
        assert!(run(&mut s, "file.saveBytes", json!({"format": "xlsx"})).get("warnings").is_none());
    }
}

/// Sorting the results, or removing duplicates among them, would leave values that never change.
#[test]
fn the_results_of_a_data_table_are_not_rearranged() {
    let mut s = session();
    refused(&mut s, "data.sort", json!({"range": "D3:E5", "keys": [{"column": "D", "order": "desc"}], "header": false}));
    run(&mut s, "cell.set", json!({"cell": "D4", "input": "1"}));
    refused(&mut s, "data.removeDuplicates", json!({"range": "D3:E5", "columns": ["D"], "header": false}));
    run(&mut s, "cell.set", json!({"cell": "B1", "input": "20"}));
    assert_eq!((tables(&s), n(&s, "E5")), (one("D2:E5", "TABLE(,B2)"), 60.0));
}

/// The rows a table gives up are in the columns of a data table that stands further down.
#[test]
fn a_data_table_below_a_table_stays_when_that_one_loses_rows() {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": [["Key", "Qty"], ["a", 1], ["a", 1], ["b", 2]]}));
    run(&mut s, "insert.table", json!({"range": "A1:B4", "header": true, "name": "T"}));
    run(&mut s, "range.setValues", json!({"range": "B8", "values": [[null, "=B4*F1"], [1], [2]]}));
    run(&mut s, "cell.set", json!({"cell": "F1", "input": "10"}));
    run(&mut s, "data.dataTable", json!({"range": "B8:C10", "columnInput": "F1"}));
    assert_eq!(n(&s, "C10"), 4.0);
    run(&mut s, "data.removeDuplicates", json!({"range": "A1:B4", "columns": ["A"], "header": true}));
    assert_eq!(tables(&s), one("B8:C10", "TABLE(,F1)"));
    // B4 was freed, so the results are those of an empty cell, and follow what is entered in it.
    assert_eq!(n(&s, "C10"), 0.0);
    run(&mut s, "cell.set", json!({"cell": "D9", "input": "=C9+C10"}));
    assert_eq!(n(&s, "D9"), 0.0);
}

#[test]
fn filled_results_of_a_data_table_are_values_with_a_notice() {
    let mut s = session();
    let r = run(&mut s, "edit.autoFill", json!({"source": "E3:E5", "target": "E3:F5", "mode": "copy"}));
    assert!(r["warnings"][0].as_str().unwrap().contains("as values"), "{r}");
    assert_eq!((n(&s, "F5"), tables(&s).len()), (30.0, 1));
    refused(&mut s, "edit.autoFill", json!({"source": "D3:D4", "target": "D3:E4", "mode": "copy"}));
    let r = run(&mut s, "edit.autoFill", json!({"source": "D3:D4", "target": "D3:D6"}));
    assert!(r.get("warnings").is_none(), "{r}");
}

#[test]
fn a_copied_data_table_is_pasted_as_values_with_a_notice() {
    let mut s = session();
    run(&mut s, "edit.copy", json!({"range": "D2:E5"}));
    s.take_ui_requests();
    let r = run(&mut s, "edit.paste", json!({"at": "J2"}));
    assert_eq!((n(&s, "K5"), tables(&s).len()), (30.0, 1));
    assert!(r["warnings"][0].as_str().unwrap().contains("as values"), "{r}");
    assert!(matches!(s.take_ui_requests().as_slice(), [UiRequest::Message(_)]));
}
