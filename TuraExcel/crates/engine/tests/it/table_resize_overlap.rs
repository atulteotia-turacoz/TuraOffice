use serde_json::json;
use turaexcel_engine::Session;

fn table() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range":"A1", "values":[["Item", "Qty"], ["x", "7"]]})).unwrap();
    s.execute("insert.table", json!({"range":"A1:B2", "header":true, "name":"T"})).unwrap();
    s
}

fn table_range(s: &Session) -> String {
    s.doc().unwrap().wb.active().unwrap().tables[0].range.a1()
}

#[test]
fn resize_to_disjoint_range_is_rejected_and_keeps_table() {
    let mut s = table();
    assert!(s.execute("table.resize", json!({"table":"T", "range":"D1:E2"})).is_err());
    assert_eq!(table_range(&s), "A1:B2");
    assert_eq!(s.doc().unwrap().wb.active().unwrap().tables[0].columns[1].name, "Qty");
}

#[test]
fn resize_to_overlapping_range_still_works() {
    let mut s = table();
    s.execute("table.resize", json!({"table":"T", "range":"B1:C2"})).unwrap();
    assert_eq!(table_range(&s), "B1:C2");
}

fn two_tables() -> Session {
    let mut s = table();
    s.execute("range.setValues", json!({"range":"D1", "values":[["P", "Q"], ["y", "8"]]})).unwrap();
    s.execute("insert.table", json!({"range":"D1:E2", "header":true, "name":"U"})).unwrap();
    s
}

fn ranges(s: &Session) -> Vec<String> {
    s.doc().unwrap().wb.active().unwrap().tables.iter().map(|t| t.range.a1()).collect()
}

#[test]
fn resize_over_another_table_is_rejected() {
    let mut s = two_tables();
    assert!(s.execute("table.resize", json!({"table":"T", "range":"A1:E2"})).is_err());
    assert_eq!(ranges(&s), ["A1:B2", "D1:E2"]);
    assert!(s.execute("table.resize", json!({"table":"U", "range":"A1:E2"})).is_err());
    assert_eq!(ranges(&s), ["A1:B2", "D1:E2"]);
}

#[test]
fn resize_next_to_another_table_still_works() {
    let mut s = two_tables();
    s.execute("table.resize", json!({"table":"T", "range":"A1:C3"})).unwrap();
    assert_eq!(ranges(&s), ["A1:C3", "D1:E2"]);
}

#[test]
fn resize_keeps_a_renamed_column_query_field() {
    let mut s = table();
    let d = s.doc_mut().unwrap();
    let si = d.wb.active_sheet();
    std::sync::Arc::make_mut(&mut d.wb).sheet_mut(si).unwrap().tables[0].columns[1].query_field_id = Some(7);
    s.execute("range.setValues", json!({"range":"B1", "values":[["Amount"]]})).unwrap();
    s.execute("table.resize", json!({"table":"T", "range":"A1:B3"})).unwrap();
    let col = &s.doc().unwrap().wb.active().unwrap().tables[0].columns[1];
    assert_eq!((col.name.as_str(), col.query_field_id), ("Amount", Some(7)));
}

#[test]
fn resize_over_a_new_row_fills_the_calculated_column_as_typing_below_does() {
    let grown = |command: &str, params: serde_json::Value| {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range":"A1", "values":[["Item", "Qty", "Double"], ["x", 7, "=B2*2"], ["y", 8, "=B3*2"]]})).unwrap();
        s.execute("insert.table", json!({"range":"A1:C3", "header":true, "name":"T"})).unwrap();
        s.execute(command, params).unwrap();
        let formula = s.execute("cell.get", json!({"cell":"C4"})).unwrap()["formula"].clone();
        (table_range(&s), formula)
    };
    let typed = grown("cell.set", json!({"cell":"A4", "input":"z"}));
    assert_eq!(typed, ("A1:C4".to_string(), json!("=B4*2")));
    assert_eq!(grown("table.resize", json!({"table":"T", "range":"A1:C4"})), typed);
}

#[test]
fn resize_over_several_rows_continues_formulas_formats_and_lists_but_keeps_entries() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range":"A1", "values":[["Item", "Qty", "Double"], ["x", 7, "=B2*2"], ["y", 8, "=B3*2"]]})).unwrap();
    s.execute("insert.table", json!({"range":"A1:C3", "header":true, "name":"T"})).unwrap();
    s.execute("home.numberFormat", json!({"range":"B2:B3", "code":"0.00"})).unwrap();
    s.execute("data.validation", json!({"range":"A2:A3", "type":"list", "formula1":"x,y"})).unwrap();
    // Something already stands two rows below the table, out of reach of its growth by typing.
    s.execute("cell.set", json!({"cell":"C5", "input":"kept"})).unwrap();
    s.execute("table.resize", json!({"table":"T", "range":"A1:C6"})).unwrap();
    let mut input = |cell: &str| s.execute("cell.get", json!({"cell":cell})).unwrap()["input"].as_str().unwrap_or_default().to_string();
    assert_eq!([input("C4"), input("C5"), input("C6")], ["=B4*2", "kept", "=B6*2"]);
    let sh = sheet(&s);
    let at = |a: &str| turaexcel_core::CellRef::parse(a).unwrap();
    assert_eq!(sh.style_id(at("B6")), sh.style_id(at("B3")));
    assert_eq!(sh.validations[0].ranges, [turaexcel_core::RangeRef::parse("A2:A6").unwrap()]);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(table_range(&s), "A1:C3");
    assert_eq!(sheet(&s).validations[0].ranges, [turaexcel_core::RangeRef::parse("A2:A3").unwrap()]);
}

#[test]
fn resize_preserves_query_fields_only_for_surviving_addresses() {
    let mut s = table();
    let d = s.doc_mut().unwrap();
    let si = d.wb.active_sheet();
    let columns = &mut std::sync::Arc::make_mut(&mut d.wb).sheet_mut(si).unwrap().tables[0].columns;
    columns[0].query_field_id = Some(3);
    columns[1].query_field_id = Some(7);
    s.execute("table.resize", json!({"table":"T", "range":"B1:C3"})).unwrap();
    let cols = &s.doc().unwrap().wb.active().unwrap().tables[0].columns;
    assert_eq!(cols.iter().map(|c| c.query_field_id).collect::<Vec<_>>(), [Some(7), None]);
}

fn sheet(s: &Session) -> &turaexcel_engine::model::Sheet {
    s.doc().unwrap().wb.active().unwrap()
}

fn names(s: &Session, table: usize) -> Vec<String> {
    sheet(s).tables[table].columns.iter().map(|c| c.name.clone()).collect()
}

fn headers(s: &Session, table: usize) -> Vec<String> {
    let sh = sheet(s);
    let r = sh.tables[table].range;
    (r.start.col..=r.end.col).map(|c| sh.value(turaexcel_core::CellRef::new(r.start.row, c)).display()).collect()
}

fn with_headers(range: &str, row: &[&str]) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let rows = vec![row.iter().map(|h| json!(h)).collect::<Vec<_>>(), row.iter().map(|_| json!(1)).collect(), row.iter().map(|_| json!(2)).collect()];
    s.execute("range.setValues", json!({"range": range, "values": rows})).unwrap();
    s.execute("insert.table", json!({"range": range, "header": true, "name": "T"})).unwrap();
    s
}

#[test]
fn resize_onto_another_table_is_rejected() {
    // From the sales sample, growing Table2 over Table1 used to leave two overlapping tables.
    let mut s = Session::new();
    s.execute("file.new", json!({"sample": "sales"})).unwrap();
    s.execute("insert.table", json!({"header": true, "range": "M2:N5"})).unwrap();
    s.execute("insert.table", json!({"header": true, "range": "P2:Q5"})).unwrap();
    let e = s.execute("table.resize", json!({"range": "M2:Q5", "table": "Table2"})).unwrap_err().to_string();
    assert!(e.contains("overlap another table"), "{e}");
    let ranges: Vec<String> = sheet(&s).tables.iter().map(|t| t.range.a1()).collect();
    assert!(ranges.contains(&"M2:N5".to_string()) && ranges.contains(&"P2:Q5".to_string()), "{ranges:?}");
    // Down over a table below, or around a whole table, is refused too; next to it is fine.
    let mut s = table();
    s.execute("range.setValues", json!({"range": "A5", "values": [["c"], ["1"]]})).unwrap();
    s.execute("insert.table", json!({"range": "A5:A6", "header": true, "name": "U"})).unwrap();
    assert!(s.execute("table.resize", json!({"table": "T", "range": "A1:B5"})).is_err());
    assert!(s.execute("table.resize", json!({"table": "T", "range": "A1:C9"})).is_err());
    s.execute("table.resize", json!({"table": "T", "range": "A1:B4"})).unwrap();
    assert_eq!(table_range(&s), "A1:B4");
}

#[test]
fn resize_onto_merged_cells_pivot_or_array_is_rejected() {
    let mut s = table();
    s.execute("home.mergeCenter", json!({"range": "D2:E2"})).unwrap();
    let e = s.execute("table.resize", json!({"table": "T", "range": "A1:D2"})).unwrap_err().to_string();
    assert!(e.contains("merged"), "{e}");
    assert_eq!(table_range(&s), "A1:B2");

    let mut s = table();
    s.execute("selection.set", json!({"range": "D1:D2"})).unwrap();
    s.execute("cell.set", json!({"cell": "D1", "input": "=ROW(1:2)", "array": true})).unwrap();
    let e = s.execute("table.resize", json!({"table": "T", "range": "A1:D2"})).unwrap_err().to_string();
    assert!(e.contains("array"), "{e}");
    assert_eq!(table_range(&s), "A1:B2");

    let mut s = table();
    s.execute("range.setValues", json!({"range": "H1", "values": [["k", "v"], ["x", "1"], ["y", "2"]]})).unwrap();
    s.execute("insert.pivotTable", json!({"source": "Sheet1!$H$1:$I$3", "destination": "Sheet1!D3", "filters": ["k"], "values": ["v"]})).unwrap();
    assert!(!sheet(&s).pivots.is_empty());
    let e = s.execute("table.resize", json!({"table": "T", "range": "A1:E2"})).unwrap_err().to_string();
    assert!(e.contains("PivotTable"), "{e}");
    assert_eq!(table_range(&s), "A1:B2");
}

#[test]
fn resize_onto_a_spill_is_allowed() {
    // Excel lets a table take in a spilled formula (the spill then shows #SPILL!).
    let mut s = table();
    s.execute("cell.set", json!({"cell": "D2", "input": "=SEQUENCE(1,2)"})).unwrap();
    s.execute("table.resize", json!({"table": "T", "range": "A1:D2"})).unwrap();
    assert_eq!(table_range(&s), "A1:D2");
}

#[test]
fn resized_in_columns_get_excel_names_written_into_the_header_row() {
    // A resize whose new columns repeated a name left the header row and the column
    // names out of step ("Column3" in memory, "Column32" after reopening).
    let mut s = Session::new();
    s.execute("file.new", json!({"sample": "grades"})).unwrap();
    s.execute("home.formatAsTable", json!({"header": "x", "range": "I3:K9", "style": false})).unwrap();
    s.execute("table.resize", json!({"range": "K3:N7", "table": "Table1"})).unwrap();
    let ti = sheet(&s).tables.iter().position(|t| t.name == "Table1").unwrap();
    assert_eq!(names(&s, ti), headers(&s, ti));
    let mut seen = std::collections::HashSet::new();
    assert!(names(&s, ti).iter().all(|n| seen.insert(n.to_lowercase())), "{:?}", names(&s, ti));
    let bytes = turaexcel_engine::io::save_bytes(&s.doc().unwrap().wb, "t.xlsx").unwrap();
    let (back, _) = turaexcel_engine::io::open_bytes("t.xlsx", &bytes).unwrap();
    let t = back.active().unwrap().tables.iter().find(|t| t.name == "Table1").unwrap();
    assert_eq!(t.columns.iter().map(|c| c.name.clone()).collect::<Vec<_>>(), names(&s, ti));

    // Names Excel gives (observed): an empty header continues a ColumnN on its left, else takes
    // the lowest free ColumnN; a repeated header gets the next free suffix.
    let cases: [(&str, &[&str], &str, &[&str]); 5] = [
        ("A1:B3", &["a", "b"], "A1:E3", &["a", "b", "Column1", "Column2", "Column3"]),
        ("A1:C3", &["Column2", "b", "c"], "A1:F3", &["Column2", "b", "c", "Column1", "Column12", "Column13"]),
        ("A1:B3", &["Column3", "b"], "A1:E3", &["Column3", "b", "Column1", "Column2", "Column22"]),
        ("A1:B3", &["Column1", "b"], "A1:D3", &["Column1", "b", "Column2", "Column3"]),
        ("A1:C3", &["Column1", "Column2", "Column3"], "C1:F3", &["Column3", "Column4", "Column5", "Column6"]),
    ];
    for (range, row, to, want) in cases {
        let mut s = with_headers(range, row);
        s.execute("table.resize", json!({"table": "T", "range": to})).unwrap();
        assert_eq!(names(&s, 0), want.iter().map(|w| w.to_string()).collect::<Vec<_>>(), "{row:?} -> {to}");
        assert_eq!(headers(&s, 0), names(&s, 0), "{row:?} -> {to}");
    }

    // Headers already in the new columns are kept, made unique and turned into text.
    let mut s = with_headers("A1:B3", &["x", "y"]);
    s.execute("range.setValues", json!({"range": "C1", "values": [["X", "x", 5]]})).unwrap();
    s.execute("cell.set", json!({"cell": "F1", "input": "=1+1"})).unwrap();
    s.execute("table.resize", json!({"table": "T", "range": "A1:F3"})).unwrap();
    assert_eq!(names(&s, 0), ["x", "y", "X2", "x3", "5", "2"]);
    assert_eq!(headers(&s, 0), names(&s, 0));
    assert!(sheet(&s).cell(turaexcel_core::CellRef::new(0, 5)).is_some_and(|c| c.formula.is_none()));
}

#[test]
fn resizing_a_table_without_a_header_row_keeps_its_names_and_data() {
    let mut s = with_headers("A1:B3", &["a", "b"]);
    // As a file can have it: the table starts at its first data row (A2:B3), with no header row.
    {
        let wb = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb);
        let t = &mut std::sync::Arc::make_mut(&mut wb.sheets[0]).tables[0];
        t.header_row = false;
        t.range.start.row = 1;
    }
    let r = sheet(&s).tables[0].range;
    assert!(!sheet(&s).tables[0].header_row);
    let to = turaexcel_core::RangeRef::new(r.start, turaexcel_core::CellRef::new(r.end.row, r.end.col + 1));
    let first = sheet(&s).value(r.start).display();
    s.execute("table.resize", json!({"table": "T", "range": to.a1()})).unwrap();
    assert_eq!(names(&s, 0), ["a", "b", "Column1"]);
    assert_eq!(sheet(&s).value(r.start).display(), first);
}

#[test]
fn resized_formula_header_is_named_by_its_value_when_formulas_show() {
    // The formula goes in D1, not next to the table, so entering it doesn't grow the table and
    // the header is named by Resize Table itself.
    let mut s = with_headers("A1:B3", &["x", "y"]);
    s.execute("cell.set", json!({"cell": "D1", "input": "=1+1"})).unwrap();
    assert_eq!(sheet(&s).tables[0].range.a1(), "A1:B3");
    {
        let wb = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb);
        std::sync::Arc::make_mut(&mut wb.sheets[0]).show_formulas = true;
    }
    s.execute("table.resize", json!({"table": "T", "range": "A1:D3"})).unwrap();
    assert_eq!(names(&s, 0).last().map(String::as_str), Some("2"));
    assert_eq!(headers(&s, 0), names(&s, 0));
}

#[test]
fn resized_picture_header_is_replaced_and_its_picture_removed() {
    let mut s = with_headers("A1:B3", &["x", "y"]);
    {
        let wb = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb);
        let picture = turaexcel_engine::model::CellPicture { data: vec![1, 2, 3], mime: "image/png".into(), alt: String::new() };
        std::sync::Arc::make_mut(&mut wb.sheets[0]).set_picture(turaexcel_core::CellRef::new(0, 2), std::sync::Arc::new(picture));
    }
    s.execute("table.resize", json!({"table": "T", "range": "A1:C3"})).unwrap();
    assert!(!sheet(&s).cell_pictures.contains_key(&turaexcel_core::CellRef::new(0, 2)));
    assert_eq!(headers(&s, 0), names(&s, 0));
}

fn cf_ranges(s: &Session) -> Vec<String> {
    let all: Vec<_> = sheet(s).cond_formats.iter().map(|cf| cf.ranges.iter().map(|r| r.a1()).collect::<Vec<_>>().join(" ")).collect();
    all
}

#[test]
fn new_rows_take_the_conditional_formats_of_whole_columns() {
    let over = |v: i32| json!({"type": "cellIs", "operator": "greater", "value": v, "style": {"fill": "#FFFF00"}});
    let table = |rules: &[&str]| {
        let mut s = with_headers("A1:B3", &["a", "b"]);
        for (i, range) in rules.iter().rev().enumerate() {
            s.execute("home.conditionalFormat", json!({"range": range, "rule": over(i as i32)})).unwrap();
        }
        assert_eq!(cf_ranges(&s), rules);
        s
    };
    for (command, params, last) in
        [("table.resize", json!({"table": "T", "range": "A1:B6"}), 6), ("cell.set", json!({"cell": "A4", "input": "3"}), 4)]
    {
        // All the data of a column, a part of it, and more columns than the table has.
        let before = ["A2:A3", "B3", "B2:D3"];
        let mut s = table(&before);
        s.execute(command, params.clone()).unwrap();
        let added = turaexcel_core::RangeRef::parse(&format!("B4:B{last}")).unwrap().a1();
        assert_eq!(cf_ranges(&s), [format!("A2:A{last}"), "B3".into(), format!("B2:D3 {added}")], "{command}");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(cf_ranges(&s), before);
        // Cells that have a rule already keep to that one.
        let mut s = table(&["A2:A3", "A4:A9"]);
        s.execute(command, params).unwrap();
        assert_eq!(cf_ranges(&s), ["A2:A3", "A4:A9"], "{command}");
    }
}

#[test]
fn a_totals_row_moves_below_the_new_rows() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Item", "Qty", "Double"], ["x", 7, "=B2*2"], ["y", 8, "=B3*2"]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:C3", "header": true, "name": "T"})).unwrap();
    s.execute("table.totalRow", json!({"table": "T", "on": true})).unwrap();
    s.execute("cell.set", json!({"cell": "B4", "input": "=SUBTOTAL(109,T[Qty])"})).unwrap();
    s.execute("cell.set", json!({"cell": "E1", "input": "=B4"})).unwrap();
    s.execute(
        "home.conditionalFormat",
        json!({"range": "B2:B3", "rule": {"type": "cellIs", "operator": "greater", "value": 7, "style": {"fill": "#FFFF00"}}}),
    )
    .unwrap();
    s.execute("insert.slicer", json!({"table": "T", "column": "Item", "at": "J1"})).unwrap();
    let before = s.doc().unwrap().wb.clone();
    let input = |s: &mut Session, cell: &str| s.execute("cell.get", json!({"cell": cell})).unwrap()["input"].as_str().unwrap_or_default().to_string();

    // Over something below it, the table stays as it was and the user is told why.
    s.execute("cell.set", json!({"cell": "B6", "input": "note"})).unwrap();
    let e = s.execute("table.resize", json!({"table": "T", "range": "A1:C6"})).unwrap_err().to_string();
    assert!(e.contains("total row") && table_range(&s) == "A1:C4", "{e}");
    assert_eq!(input(&mut s, "B4"), "=SUBTOTAL(109,T[Qty])");
    s.execute("edit.undo", json!({})).unwrap();
    // Nor does a row of data become the total row.
    let e = s.execute("table.resize", json!({"table": "T", "range": "A1:C3"})).unwrap_err().to_string();
    assert!(e.contains("total row") && table_range(&s) == "A1:C4", "{e}");

    s.execute("table.resize", json!({"table": "T", "range": "A1:C6"})).unwrap();
    assert_eq!(table_range(&s), "A1:C6");
    assert_eq!(["B4", "C4", "C5", "B6", "E1"].map(|c| input(&mut s, c)), ["", "=B4*2", "=B5*2", "=SUBTOTAL(109,T[Qty])", "=B6"]);
    assert_eq!(cf_ranges(&s), ["B2:B5"]);
    s.execute("cell.set", json!({"cell": "B5", "input": "5"})).unwrap();
    let value = |s: &Session, c: &str| sheet(s).value(turaexcel_core::CellRef::parse(c).unwrap()).display();
    assert_eq!([value(&s, "E1"), value(&s, "C5")], ["20", "10"]);
    let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    assert!(saved["warnings"].is_null(), "the slicer keeps its table: {}", saved["warnings"]);
    for _ in 0..2 {
        s.execute("edit.undo", json!({})).unwrap();
    }
    assert_eq!(sheet(&s).cells, before.active().unwrap().cells);
    assert_eq!(sheet(&s).tables, before.active().unwrap().tables);
}

#[test]
fn a_filter_covers_the_resized_table() {
    let mut s = with_headers("A1:B3", &["a", "b"]);
    s.execute("selection.set", json!({"range": "A2"})).unwrap();
    s.execute("data.filter", json!({})).unwrap();
    s.execute("data.filterBy", json!({"column": "B", "values": ["1"]})).unwrap();
    let hidden = |s: &Session| (1..8).filter(|r| sheet(s).is_row_hidden(*r)).map(|r| r + 1).collect::<Vec<u32>>();
    assert_eq!(hidden(&s), [3]);
    s.execute("table.resize", json!({"table": "T", "range": "B1:C5"})).unwrap();
    s.execute("range.setValues", json!({"range": "B4", "values": [[1], [2]]})).unwrap();
    s.execute("data.reapply", json!({})).unwrap();
    assert_eq!(hidden(&s), [3, 5], "the criterion stays on its column and takes in the new rows");
    s.execute("table.resize", json!({"table": "T", "range": "C1:C5"})).unwrap();
    assert_eq!(hidden(&s), [] as [u32; 0], "no row stays hidden for a column that left");
}

#[test]
fn a_table_cannot_take_in_the_results_of_a_data_table() {
    let mut s = with_headers("A1:B3", &["a", "b"]);
    s.execute("range.setValues", json!({"range": "B5", "values": [["=E1*2"], [1], [2]]})).unwrap();
    s.execute("range.setValues", json!({"range": "A6", "values": [[1], [2]]})).unwrap();
    s.execute("cell.set", json!({"cell": "B5", "input": "=E1*2"})).unwrap();
    s.execute("edit.clearContents", json!({"range": "B6:B7"})).unwrap();
    s.execute("data.dataTable", json!({"range": "A5:B7", "columnInput": "E1"})).unwrap();
    let e = s.execute("table.resize", json!({"table": "T", "range": "A1:B6"})).unwrap_err().to_string();
    assert!(e.contains("What-If data table") && table_range(&s) == "A1:B3", "{e}");
    let e = s.execute("insert.table", json!({"range": "A5:B7", "header": true, "name": "U"})).unwrap_err().to_string();
    assert!(e.contains("What-If data table"), "{e}");
    // Nor does it grow over them by typing below it.
    s.execute("cell.set", json!({"cell": "A4", "input": "9"})).unwrap();
    s.execute("cell.set", json!({"cell": "A5", "input": "9"})).unwrap();
    assert_eq!(table_range(&s), "A1:B4");
    assert_eq!(sheet(&s).data_tables.len(), 1);
}
