use serde_json::json;
use turaexcel_core::{CellRef, RangeRef, Value};
use turaexcel_engine::Session;
use turaexcel_engine::model::Sheet;

fn sheet(s: &Session) -> &Sheet {
    s.doc().unwrap().wb.active().unwrap()
}

fn at(a: &str) -> CellRef {
    CellRef::parse(a).unwrap()
}

fn text(s: &Session, a: &str) -> String {
    sheet(s).value(at(a)).display()
}

fn formula(s: &mut Session, a: &str) -> String {
    s.execute("cell.get", json!({"cell": a})).unwrap()["input"].as_str().unwrap_or_default().to_string()
}

/// A1:C6 holds a table with a calculated column and a totals row at 7, with cells below it.
fn table() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let rows = json!([["Key", "Qty", "Double"], ["a", 1, "=B2*2"], ["b", 2, "=B3*2"], ["a", 3, "=B4*2"], ["c", 4, "=B5*2"], ["b", 5, "=B6*2"]]);
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    s.execute("insert.table", json!({"range": "A1:C6", "header": true, "name": "T"})).unwrap();
    s.execute("table.totalRow", json!({"table": "T", "on": true})).unwrap();
    s.execute("cell.set", json!({"cell": "B7", "input": "=SUM(B2:B6)"})).unwrap();
    s.execute("range.setValues", json!({"range": "A10", "values": [["below"], [42]]})).unwrap();
    s.execute("range.setValues", json!({"range": "F1", "values": [["=B7"], ["=A11"], ["=SUM(T[Qty])"], ["=SUM(B2:B6)"]]})).unwrap();
    s
}

#[test]
fn the_totals_row_moves_up_and_what_follows_the_table_stays() {
    let mut s = table();
    s.execute("data.validation", json!({"range": "A2:A6", "type": "list", "formula1": "a,b,c"})).unwrap();
    let before = s.doc().unwrap().wb.clone();
    s.execute("selection.set", json!({"range": "A2"})).unwrap();
    let out = s.execute("table.removeDuplicates", json!({"columns": ["A"]})).unwrap();
    assert_eq!((out["removed"].as_u64(), out["remaining"].as_u64()), (Some(2), Some(3)));
    assert_eq!(sheet(&s).tables[0].range, RangeRef::parse("A1:C5").unwrap());
    assert_eq!(["A2", "A3", "A4"].map(|a| text(&s, a)), ["a", "b", "c"]);
    // Each formula still reads its own row, and the totals are those of the rows left.
    assert_eq!(["C2", "C3", "C4"].map(|a| text(&s, a)), ["2", "4", "8"]);
    assert_eq!(text(&s, "B5"), "7");
    for (a, want) in [("F1", "7"), ("F2", "42"), ("F3", "7"), ("F4", "7")] {
        assert_eq!(text(&s, a), want, "{a} {}", formula(&mut s, a));
    }
    assert_eq!(sheet(&s).value(at("A10")), Value::text("below"));
    for a in ["A6", "B6", "C6", "A7", "B7", "C7"] {
        assert!(sheet(&s).cell(at(a)).is_none(), "{a}");
    }
    assert_eq!(sheet(&s).validations[0].ranges, [RangeRef::parse("A2:A4").unwrap()]);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(sheet(&s).cells, before.active().unwrap().cells);
    assert_eq!(sheet(&s).tables, before.active().unwrap().tables);
    assert_eq!(sheet(&s).validations, before.active().unwrap().validations);
}

#[test]
fn a_filtered_table_hides_the_rows_its_filter_leaves_out_afterwards() {
    let mut s = table();
    s.execute("selection.set", json!({"range": "A2"})).unwrap();
    s.execute("data.filter", json!({})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "values": ["a", "c"]})).unwrap();
    let hidden = |s: &Session| (2..=12).filter(|r| sheet(s).is_row_hidden(r - 1)).collect::<Vec<u32>>();
    assert_eq!(hidden(&s), [3, 6]);
    s.execute("table.removeDuplicates", json!({"columns": ["A"]})).unwrap();
    assert_eq!(["A2", "A3", "A4"].map(|a| text(&s, a)), ["a", "b", "c"]);
    assert_eq!(hidden(&s), [3]);
}

#[test]
fn no_formula_loses_the_rows_that_are_freed() {
    let mut s = table();
    // A5 and A6 are freed, A7 holds the totals, and A11 stands below the table.
    let outside = json!([["=A5"], ["=A6"], ["=B7"], ["=COUNTA(A2:A6)"], ["=A6&\"!\""], ["=SUM(A5:B6)"], ["=A11"]]);
    s.execute("range.setValues", json!({"range": "H1", "values": outside})).unwrap();
    s.execute("formulas.defineName", json!({"name": "Last", "refersTo": "=Sheet1!$B$6"})).unwrap();
    s.execute("cell.set", json!({"cell": "H8", "input": "=Last"})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Other"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "=Sheet1!B6"})).unwrap();
    s.execute("sheet.activate", json!({"sheet": 0})).unwrap();
    s.execute("table.removeDuplicates", json!({"table": "T", "range": "A1:C7", "columns": ["A"]})).unwrap();
    let wb = &s.doc().unwrap().wb;
    let formulas = wb.sheets.iter().flat_map(|sh| sh.cells.iter().filter_map(|(_, c)| c.formula.as_ref()).map(|f| f.text.clone()));
    let texts: Vec<String> = formulas.chain(wb.names.iter().map(|n| n.formula.clone())).collect();
    assert!(texts.iter().all(|f| !f.contains("#REF!")), "{texts:?}");
    // The total is still read where it went, the freed rows read as empty, and the rest as before.
    assert_eq!(["H3", "H4", "H5", "H6", "H7", "H8"].map(|a| text(&s, a)), ["7", "3", "!", "0", "42", "0"]);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(["H1", "H2", "H4", "H8"].map(|a| text(&s, a)), ["c", "b", "5", "5"]);
}

#[test]
fn formatted_words_and_the_slicer_stay_with_the_rows_left() {
    use turaexcel_engine::model::{Cell, Font, RichText, TextRun};
    let mut s = table();
    let bold = Font { bold: true, ..Font::default() };
    let runs = vec![TextRun { text: "c".into(), font: Some(bold) }, TextRun { text: "!".into(), font: None }];
    let rich = std::sync::Arc::new(RichText::new(runs).unwrap());
    let cell = Cell { rich: Some(rich.clone()), ..Cell::value(Value::text("c!")) };
    std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb).sheet_mut(0).unwrap().set_cell(at("A5"), cell);
    s.execute("insert.slicer", json!({"table": "T", "column": "Key", "at": "J1"})).unwrap();
    let slicer = sheet(&s).slicers[0].id;
    s.execute("slicer.toggle", json!({"slicer": slicer, "value": "b"})).unwrap();
    s.execute("table.removeDuplicates", json!({"table": "T", "range": "A1:C7", "columns": ["A"]})).unwrap();
    assert_eq!(text(&s, "A4"), "c!");
    let runs = |s: &Session, a: &str| sheet(s).cell(at(a)).and_then(Cell::rich_text).cloned();
    assert_eq!((runs(&s, "A4"), runs(&s, "A2"), runs(&s, "A5")), (Some((*rich).clone()), None, None));
    assert_eq!((1..9).filter(|r| sheet(&s).is_row_hidden(*r)).collect::<Vec<_>>(), [1, 3], "only b passes; the totals show");
    let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    assert!(saved["warnings"].is_null(), "{}", saved["warnings"]);
    let opened = s.execute("file.open", json!({"name": "t.xlsx", "base64": saved["base64"]})).unwrap();
    assert!(opened["warnings"].as_array().is_none_or(|w| w.is_empty()), "{}", opened["warnings"]);
    assert_eq!((sheet(&s).slicers[0].column.as_str(), sheet(&s).slicers[0].selected.clone()), ("Key", Some(vec!["b".to_string()])));
    assert_eq!(sheet(&s).tables[0].range, RangeRef::parse("A1:C5").unwrap());
}
