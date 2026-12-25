//! Edits of the rows, columns and cells of a PivotTable: the report with its filters moves as one
//! block or goes as one, and an edit of a part of it changes nothing, as in Excel.

use std::collections::BTreeMap;

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};

use crate::saved_objects::{attrs, consistent, run};

/// Sheet "Pivot" has `FeePivot` in A4:E9 with its filter in row 2, "Pivot2" `HoursPivot` in
/// A3:C24 without one, and "Data" what they summarize.
fn pivots() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Data"}));
    let head = json!(["Group", "Status", "Region", "Person", "Fee", "Hours"]);
    let row = |i: usize| {
        let of = |all: &[&str]| all[i % all.len()].to_string();
        json!([of(&["A", "B", "C"]), of(&["done", "late", "open", "open"]), of(&["East", "West"]), format!("P{:02}", i % 20), 10 * i, i])
    };
    let rows: Vec<Json> = std::iter::once(head).chain((0..60).map(row)).collect();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": rows}));
    for (sheet, name, at, fields) in [
        ("Pivot", "FeePivot", "A4", json!({"rows": ["Group"], "columns": ["Status"], "values": ["Fee"], "filters": ["Region"]})),
        ("Pivot2", "HoursPivot", "A3", json!({"rows": ["Person"], "values": ["Fee", "Hours"]})),
    ] {
        run(&mut s, "home.insertSheet", json!({"name": sheet}));
        let mut params = json!({"source": "Data!A1:F61", "destination": format!("{sheet}!{at}"), "name": name});
        params.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        run(&mut s, "insert.pivotTable", params);
    }
    assert_eq!((block(&s, "Pivot"), block(&s, "Pivot2")), (some("A4", "A2:E9"), some("A3", "A3:C24")));
    s
}

/// The first cell of the table of the sheet's PivotTable, and its report with the filters.
fn block(s: &Session, sheet: &str) -> Option<(String, String)> {
    let wb = &s.doc().unwrap().wb;
    let pt = wb.sheet(wb.sheet_index(sheet)?)?.pivots.first()?;
    Some((pt.anchor.a1(), pt.last_range?.a1()))
}

fn some(anchor: &str, range: &str) -> Option<(String, String)> {
    Some((anchor.into(), range.into()))
}

/// The report as it reads, from its first cell on.
fn report(s: &Session, sheet: &str) -> Vec<String> {
    let wb = &s.doc().unwrap().wb;
    let sh = wb.sheet(wb.sheet_index(sheet).unwrap()).unwrap();
    sh.pivots.first().and_then(|pt| pt.last_range).map(|r| r.iter().map(|c| sh.value(c).display()).collect()).unwrap_or_default()
}

/// Each PivotTable's name and place in a saved package, with room above it for its filters.
pub(crate) fn places(parts: &BTreeMap<String, String>) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (name, xml) in parts.iter().filter(|(name, _)| name.starts_with("xl/pivotTables/pivotTable")) {
        let location = xml.split("<location").nth(1).unwrap().split('>').next().unwrap();
        let place = turaexcel_core::RangeRef::parse(attrs(location, "ref")[0]).unwrap();
        let filters: u32 = attrs(location, "rowPageCount").first().map_or(0, |n| n.parse().unwrap());
        assert!(filters == 0 || place.start.row > filters, "{name}: no room for the filters: {location}");
        found.push((attrs(xml, "name")[0].to_string(), place.a1()));
    }
    found.sort();
    found
}

/// The PivotTables of the saved file, which opens again with the same ones.
fn saved(s: &mut Session) -> Vec<(String, String)> {
    let file = run(s, "file.saveBytes", json!({"format": "xlsx"}));
    let file = base64_decode(file["base64"].as_str().unwrap()).unwrap();
    let found = places(&consistent(&file));
    let mut again = Session::new();
    run(&mut again, "file.open", json!({"name": "book.xlsx", "base64": base64_encode(&file)}));
    let pivots = again.doc().unwrap().wb.sheets.iter().map(|sh| sh.pivots.len()).sum::<usize>();
    assert_eq!(pivots, found.len());
    found
}

fn saved_at(fee: Option<&str>, hours: Option<&str>) -> Vec<(String, String)> {
    let at = |name: &str, place: Option<&str>| place.map(|place| (name.to_string(), place.to_string()));
    at("FeePivot", fee).into_iter().chain(at("HoursPivot", hours)).collect()
}

/// An edit of a part of a report says so and changes nothing.
fn refused(s: &mut Session, command: &str, params: Json) {
    let before = s.doc().unwrap().wb.clone();
    let error = s.execute(command, params.clone()).expect_err(&format!("{command} {params}")).to_string();
    assert!(error.contains("belong to a PivotTable"), "{command} {params}: {error}");
    assert!(std::sync::Arc::ptr_eq(&before, &s.doc().unwrap().wb), "{command} {params}");
}

#[test]
fn edits_that_cut_through_a_report_are_refused() {
    let mut s = pivots();
    for (command, lines) in [
        ("home.deleteRows", json!({"sheet": "Pivot", "rows": "2:2"})),
        ("home.deleteRows", json!({"sheet": "Pivot", "rows": "3:3"})),
        ("home.deleteRows", json!({"sheet": "Pivot", "rows": "2:3"})),
        ("home.deleteRows", json!({"sheet": "Pivot", "rows": "5:5"})),
        ("home.deleteRows", json!({"sheet": "Pivot", "rows": "9:12"})),
        ("home.deleteColumns", json!({"sheet": "Pivot", "cols": "A:A"})),
        ("home.deleteColumns", json!({"sheet": "Pivot", "cols": "B:B"})),
        ("home.deleteColumns", json!({"sheet": "Pivot2", "cols": "A:A"})),
        ("home.insertRows", json!({"sheet": "Pivot", "rows": "3:3"})),
        ("home.insertRows", json!({"sheet": "Pivot", "rows": "5:5"})),
        ("home.insertColumns", json!({"sheet": "Pivot", "cols": "C:C"})),
        ("sheet.moveColumns", json!({"sheet": "Pivot", "cols": "B:B", "before": 8})),
        ("sheet.moveColumns", json!({"sheet": "Pivot", "cols": "H:H", "before": 2})),
    ] {
        refused(&mut s, command, lines);
    }
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "range.setValues", json!({"range": "H1", "values": [[1, 2], [3, 4], [5, 6]]}));
    run(&mut s, "edit.copy", json!({"range": "H1:I3"}));
    for (command, cells) in [
        ("home.insertCells", json!({"range": "A1:B1", "shift": "down"})),
        ("home.insertCells", json!({"range": "B5:B6", "shift": "right"})),
        ("home.deleteCells", json!({"range": "A1:B1", "shift": "up"})),
        ("home.deleteCells", json!({"range": "B5:B6", "shift": "left"})),
        ("edit.clearContents", json!({"range": "A4"})),
        ("edit.clearContents", json!({"range": "A4:E9"})),
        ("edit.clearAll", json!({"range": "C1:E20"})),
        ("edit.paste", json!({"at": "D8"})),
        ("edit.paste", json!({"at": "B3"})),
        ("edit.fillRight", json!({"range": "B6:E6"})),
        ("range.setValues", json!({"range": "B6", "values": [[1]]})),
        ("data.sort", json!({"range": "A6:E8", "header": false, "keys": [{"column": "A", "order": "desc"}]})),
        ("data.sort", json!({"range": "A1:H40", "header": false, "keys": [{"column": "A", "order": "desc"}]})),
        ("edit.replace", json!({"what": "Grand Total", "with": "All"})),
        ("range.fill", json!({"range": "B6", "input": "5"})),
        ("cell.set", json!({"cell": "A6", "input": ""})),
    ] {
        refused(&mut s, command, cells);
    }
    // A value typed in a report stays until it is refreshed.
    run(&mut s, "cell.set", json!({"cell": "B6", "input": "5"}));
    assert_eq!(block(&s, "Pivot"), some("A4", "A2:E9"));
    // With rows that are the same in the report.
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    run(&mut s, "range.setValues", json!({"range": "B2", "values": vec![["done"]; 60]}));
    run(&mut s, "range.setValues", json!({"range": "E2", "values": vec![[7]; 60]}));
    run(&mut s, "data.refreshAll", json!({}));
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    refused(&mut s, "data.removeDuplicates", json!({"range": "B6:C8", "header": false}));
    assert_eq!(saved(&mut s), saved_at(Some("A4:C9"), Some("A3:C24")));
}

#[test]
fn a_report_moves_with_edits_beside_it() {
    for (command, params, sheet, to, fee, hours) in [
        ("home.deleteRows", json!({"rows": "1:1"}), "Pivot", some("A3", "A1:E8"), "A3:E8", "A3:C24"),
        ("home.deleteRows", json!({"rows": "1:2"}), "Pivot2", some("A1", "A1:C22"), "A4:E9", "A1:C22"),
        ("home.insertRows", json!({"rows": "2:2"}), "Pivot", some("A5", "A3:E10"), "A5:E10", "A3:C24"),
        ("home.insertRows", json!({"rows": "10:10"}), "Pivot", some("A4", "A2:E9"), "A4:E9", "A3:C24"),
        ("home.insertColumns", json!({"cols": "A:B"}), "Pivot", some("C4", "C2:G9"), "C4:G9", "A3:C24"),
        ("home.insertCells", json!({"range": "A1:F1", "shift": "down"}), "Pivot", some("A5", "A3:E10"), "A5:E10", "A3:C24"),
        ("home.insertCells", json!({"range": "A1:A24", "shift": "right"}), "Pivot2", some("B3", "B3:D24"), "A4:E9", "B3:D24"),
        ("home.deleteCells", json!({"range": "A1:F1", "shift": "up"}), "Pivot", some("A3", "A1:E8"), "A3:E8", "A3:C24"),
        ("sheet.moveColumns", json!({"cols": "H:H", "before": 0}), "Pivot", some("B4", "B2:F9"), "B4:F9", "A3:C24"),
        ("sheet.moveColumns", json!({"cols": "A:E", "before": 8}), "Pivot", some("D4", "D2:H9"), "D4:H9", "A3:C24"),
        ("edit.clearContents", json!({"range": "A10:H40"}), "Pivot", some("A4", "A2:E9"), "A4:E9", "A3:C24"),
        ("edit.clearFormats", json!({"range": "A4"}), "Pivot", some("A4", "A2:E9"), "A4:E9", "A3:C24"),
    ] {
        let mut s = pivots();
        run(&mut s, "sheet.activate", json!({"sheet": if sheet == "Pivot" { 1 } else { 2 }}));
        let reader = json!({"cell": "Data!J1", "input": r#"=GETPIVOTDATA("Fee",Pivot!A4,"Group","B","Status","late")"#});
        run(&mut s, "cell.set", reader);
        let total = |s: &Session| s.doc().unwrap().wb.sheet(0).unwrap().value(turaexcel_core::CellRef::new(0, 9));
        let value = total(&s);
        assert!(value.as_f64().is_some_and(|n| n > 0.0), "{value:?}");
        let (before, read) = (block(&s, sheet), report(&s, sheet));
        run(&mut s, command, params.clone());
        assert_eq!(block(&s, sheet), to, "{command} {params}");
        assert_eq!((report(&s, sheet), total(&s)), (read.clone(), value), "{command} {params}");
        assert_eq!(saved(&mut s), saved_at(Some(fee), Some(hours)), "{command} {params}");
        // It is refreshed where it is now.
        run(&mut s, "data.refreshAll", json!({}));
        assert_eq!((block(&s, sheet), report(&s, sheet)), (to, read.clone()), "{command} {params}, refreshed");
        run(&mut s, "edit.undo", json!({"steps": 2}));
        assert_eq!((block(&s, sheet), report(&s, sheet)), (before, read), "{command} {params}, undone");
        assert_eq!(saved(&mut s), saved_at(Some("A4:E9"), Some("A3:C24")), "{command} {params}, undone");
    }
}

#[test]
fn a_report_deleted_or_written_over_as_a_whole_is_gone() {
    for (command, params, sheet) in [
        ("home.deleteRows", json!({"rows": "1:30"}), "Pivot"),
        ("home.deleteRows", json!({"rows": "2:9"}), "Pivot"),
        ("home.deleteColumns", json!({"cols": "A:F"}), "Pivot2"),
        ("home.deleteCells", json!({"range": "A1:E12", "shift": "up"}), "Pivot"),
        ("edit.clearContents", json!({"range": "A1:H40"}), "Pivot"),
        ("edit.clearAll", json!({"range": "A2:E9"}), "Pivot"),
        ("range.setValues", json!({"range": "A1", "values": vec![vec!["Grand Total"; 8]; 40]}), "Pivot"),
        ("range.setValues", json!({"range": "A1", "values": vec![vec![1; 8]; 40]}), "Pivot2"),
    ] {
        let mut s = pivots();
        let index = if sheet == "Pivot" { 1 } else { 2 };
        run(&mut s, "sheet.activate", json!({"sheet": index}));
        run(&mut s, "cell.set", json!({"cell": "J60", "input": "stays"}));
        run(&mut s, "insert.pivotChart", json!({}));
        let linked = |s: &Session| s.doc().unwrap().wb.sheet(index).unwrap().charts[0].pivot.clone();
        assert!(linked(&s).is_some());
        run(&mut s, command, params.clone());
        assert_eq!((block(&s, sheet), linked(&s)), (None, None), "{command} {params}");
        let left = if sheet == "Pivot" { saved_at(None, Some("A3:C24")) } else { saved_at(Some("A4:E9"), None) };
        assert_eq!(saved(&mut s), left, "{command} {params}");
        run(&mut s, "edit.undo", json!({}));
        assert!(block(&s, sheet).is_some() && linked(&s).is_some(), "{command} {params}, undone");
        assert_eq!(saved(&mut s), saved_at(Some("A4:E9"), Some("A3:C24")), "{command} {params}, undone");
    }
}

/// A report is cut and pasted whole, also to another sheet, with its PivotChart's link.
#[test]
fn a_report_is_cut_as_a_whole() {
    let mut s = pivots();
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "insert.pivotChart", json!({}));
    run(&mut s, "edit.cut", json!({"range": "A4:E9"}));
    refused(&mut s, "edit.paste", json!({"at": "H20"}));
    run(&mut s, "edit.cut", json!({"range": "A2:E9"}));
    run(&mut s, "edit.paste", json!({"at": "H20"}));
    assert_eq!(block(&s, "Pivot"), some("H22", "H20:L27"));
    assert_eq!(saved(&mut s), saved_at(Some("H22:L27"), Some("A3:C24")));
    // Not onto a part of the other report.
    run(&mut s, "edit.cut", json!({"range": "H20:L27"}));
    run(&mut s, "sheet.activate", json!({"sheet": 2}));
    refused(&mut s, "edit.paste", json!({"at": "B20"}));
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "edit.cut", json!({"range": "H20:L27"}));
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    run(&mut s, "edit.paste", json!({"at": "J3"}));
    assert_eq!((block(&s, "Pivot"), block(&s, "Data")), (None, some("J5", "J3:N10")));
    let chart = s.doc().unwrap().wb.sheet(1).unwrap().charts[0].pivot.clone();
    assert_eq!(chart.as_deref(), Some("Data!FeePivot"));
    run(&mut s, "data.refreshAll", json!({}));
    assert_eq!(saved(&mut s), saved_at(Some("J5:N10"), Some("A3:C24")));
    run(&mut s, "edit.undo", json!({"steps": 3}));
    assert_eq!((block(&s, "Pivot"), block(&s, "Data")), (some("A4", "A2:E9"), None));
}

/// A report started in the first row has its filters there, and its table below them.
#[test]
fn filters_of_a_report_in_the_first_row_have_room_in_the_file() {
    let mut s = pivots();
    run(&mut s, "home.insertSheet", json!({"name": "Top"}));
    let fields = json!({"source": "Data!A1:F61", "destination": "Top!A1", "name": "FeePivot2", "rows": ["Group"], "values": ["Fee"]});
    run(&mut s, "insert.pivotTable", fields);
    run(&mut s, "pivot.addField", json!({"pivot": "FeePivot2", "field": "Region", "area": "filters"}));
    let found = saved(&mut s);
    assert!(found.contains(&("FeePivot2".into(), "A3:B7".into())), "{found:?}");
}
