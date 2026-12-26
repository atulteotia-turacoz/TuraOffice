//! Grouping by number ranges and by hand, calculated items and Generate GetPivotData.

use super::{TOTAL, find_row, pt, sales, text, val};
use serde_json::json;
use turaexcel_core::{CellRef, Value};

fn row_value(s: &crate::Session, label: &str, col: u32) -> Value {
    let r = find_row(s, label).unwrap_or_else(|| panic!("no row {label}"));
    val(s, &CellRef::new(r, col).a1())
}

#[test]
fn numbers_group_into_ranges_and_ungroup() {
    let mut s = sales();
    s.execute("insert.pivotTable", json!({"rows": ["Units"], "values": ["Sales"]})).unwrap();
    let r = s.execute("pivot.group", json!({"field": "Units", "by": "range", "start": 0, "end": 14, "interval": 5})).unwrap();
    assert_eq!(r["interval"], 5.0);
    assert_eq!(text(&s, "A4"), "0-4");
    assert_eq!(text(&s, "A5"), "5-9");
    assert_eq!(text(&s, "A6"), "10-14");
    assert_eq!(val(&s, "B4"), Value::Number(150.0));
    assert_eq!(val(&s, "B5"), Value::Number(465.0));
    assert_eq!(val(&s, "B6"), Value::Number(220.0));
    assert_eq!(val(&s, "B7"), Value::Number(TOTAL));
    // Values outside the start and end fall in `<start` and `>end`, sorted first and last.
    s.execute("pivot.group", json!({"field": "Units", "start": 3, "end": 9, "interval": 3})).unwrap();
    assert_eq!(text(&s, "A4"), "<3");
    assert_eq!(text(&s, "A7"), "9-11");
    assert_eq!(text(&s, "A8"), ">9");
    assert_eq!(row_value(&s, ">9", 1), Value::Number(220.0));
    // Default start and end: the smallest and largest value.
    s.execute("pivot.group", json!({"field": "Units", "by": "range", "interval": 4})).unwrap();
    let f = pt(&s).rows[0].range_group.unwrap();
    assert!(f.auto_start && f.auto_end && f.start == 1.0 && f.end == 12.0);
    assert_eq!(text(&s, "A4"), "1-4");
    let l = s.execute("pivot.list", json!({})).unwrap();
    assert_eq!(l[0]["rows"][0]["group"], "range");
    s.execute("pivot.ungroup", json!({"field": "Units"})).unwrap();
    assert!(pt(&s).rows[0].range_group.is_none());
    assert_eq!(pt(&s).last_range.unwrap().height(), 13, "11 distinct unit counts");
    // Text fields can't be grouped by ranges; a bad interval is refused.
    assert!(s.execute("pivot.group", json!({"field": "Units", "by": "range", "interval": 0})).is_err());
    s.execute("pivot.addField", json!({"field": "Region", "area": "rows"})).unwrap();
    assert!(s.execute("pivot.group", json!({"field": "Region", "by": "range", "interval": 2})).is_err());
}

#[test]
fn selected_items_group_into_a_new_outer_field() {
    let mut s = sales();
    s.execute("insert.pivotTable", json!({"rows": ["Region"], "values": ["Sales"]})).unwrap();
    let r = s.execute("pivot.group", json!({"field": "Region", "items": ["East", "West"]})).unwrap();
    assert_eq!(r["field"], "Region2");
    assert_eq!(r["group"], "Group1");
    let p = pt(&s);
    assert_eq!(p.rows.iter().map(|f| f.source_col.as_str()).collect::<Vec<_>>(), ["Region2", "Region"]);
    assert_eq!(row_value(&s, "Group1", 1), Value::Number(700.0));
    assert_eq!(row_value(&s, "East", 1), Value::Number(415.0));
    // North is in no group: it is its own item of the new field, with itself inside.
    let north = find_row(&s, "North").unwrap();
    assert_eq!(val(&s, &CellRef::new(north, 1).a1()), Value::Number(135.0));
    assert_eq!(val(&s, &CellRef::new(north + 1, 0).a1()).display(), "North");
    // A second group; then renaming by name, and the field shows in the field list.
    s.execute("pivot.group", json!({"field": "Region", "items": ["North"], "name": "Up"})).unwrap();
    assert_eq!(row_value(&s, "Up", 1), Value::Number(135.0));
    let f = s.execute("pivot.fields", json!({})).unwrap();
    assert!(f["fields"].as_array().unwrap().iter().any(|x| x["name"] == "Region2"), "{f}");
    // Ungrouping one group keeps the field; ungrouping the last removes it.
    s.execute("pivot.ungroup", json!({"field": "Region2", "items": ["Group1"]})).unwrap();
    assert_eq!(pt(&s).group_fields[0].groups.len(), 1);
    assert_eq!(row_value(&s, "East", 1), Value::Number(415.0));
    s.execute("pivot.ungroup", json!({"field": "Region2"})).unwrap();
    let p = pt(&s);
    assert!(p.group_fields.is_empty());
    assert_eq!(p.rows.len(), 1);
    assert_eq!(text(&s, "A4"), "East");
    // Undo brings the group field back.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(pt(&s).group_fields.len(), 1);
}

#[test]
fn calculated_items_follow_each_cell_and_count_in_the_totals() {
    let mut s = sales();
    s.execute("insert.pivotTable", json!({"rows": ["Region"], "columns": ["Product"], "values": ["Sales"]})).unwrap();
    let r = s.execute("pivot.calculatedItem", json!({"field": "Region", "name": "East and West", "formula": "=East+'West'"})).unwrap();
    assert_eq!(r["calculatedItems"][0]["formula"], "=East+'West'");
    // Apples: East 160 + West 170.
    assert_eq!(row_value(&s, "East and West", 1), Value::Number(330.0));
    assert_eq!(row_value(&s, "East and West", 4), Value::Number(700.0));
    // An ascending field sorts the calculated item among the others; the grand total includes it
    // (as Excel's does).
    assert_eq!(find_row(&s, "East and West").unwrap(), find_row(&s, "East").unwrap() + 1);
    assert_eq!(row_value(&s, "Grand Total", 4), Value::Number(TOTAL + 700.0));
    // A formula with a function and a constant; then delete.
    s.execute("pivot.calculatedItem", json!({"field": "Region", "name": "East and West", "formula": "=ROUND(North*1.5,0)"})).unwrap();
    assert_eq!(row_value(&s, "East and West", 4), Value::Number(203.0));
    assert!(s.execute("pivot.calculatedItem", json!({"field": "Region", "name": "Bad", "formula": "=Nowhere*2"})).is_err());
    assert!(s.execute("pivot.calculatedItem", json!({"field": "Region", "name": "East", "formula": "=West"})).is_err());
    s.execute("pivot.calculatedItem", json!({"field": "Region", "name": "East and West", "delete": true})).unwrap();
    assert!(find_row(&s, "East and West").is_none());
    assert_eq!(row_value(&s, "Grand Total", 4), Value::Number(TOTAL));
    // Column-field items too.
    s.execute("pivot.calculatedItem", json!({"field": "Product", "name": "Fruit gap", "formula": "=Apples-Pears"})).unwrap();
    let l = s.execute("pivot.list", json!({})).unwrap();
    assert_eq!(l[0]["calculatedItems"][0]["name"], "Fruit gap");
    // East: Apples 160 − Pears 195; sorted between Apples and Pears.
    assert_eq!(text(&s, "C4"), "Fruit gap");
    assert_eq!(val(&s, "C5"), Value::Number(-35.0));
}

#[test]
fn clicking_a_value_cell_makes_a_getpivotdata_formula() {
    let mut s = sales();
    s.execute("insert.pivotTable", json!({"rows": ["Region"], "columns": ["Product"], "values": ["Sales"]})).unwrap();
    let r = s.execute("pivot.getPivotDataFormula", json!({"cell": "B5"})).unwrap();
    assert_eq!(r["formula"], "=GETPIVOTDATA(\"Sales\",$A$3,\"Region\",\"East\",\"Product\",\"Apples\")");
    let g = s.execute("pivot.getPivotDataFormula", json!({"cell": "E8"})).unwrap();
    assert_eq!(g["formula"], "=GETPIVOTDATA(\"Sales\",$A$3)");
    // From another sheet the report is named with its sheet; the formula returns the cell's value.
    let sheet = s.doc().unwrap().wb.active().unwrap().name.clone();
    let f = s.execute("pivot.getPivotDataFormula", json!({"cell": format!("'{sheet}'!C6"), "from": "Other"})).unwrap();
    let formula = f["formula"].as_str().unwrap().to_string();
    assert!(formula.contains(&format!("{}!$A$3", turaexcel_core::quote_sheet(&sheet))), "{formula}");
    s.execute("cell.set", json!({"cell": "H20", "value": r["formula"]})).unwrap();
    assert_eq!(val(&s, "H20"), Value::Number(160.0));
    // A label cell isn't a value cell.
    assert!(s.execute("pivot.getPivotDataFormula", json!({"cell": "A5"})).is_err());
}

fn part_text(bytes: &[u8], name: &str) -> String {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

#[test]
fn groups_and_calculated_items_are_kept_in_xlsx() {
    let mut s = sales();
    s.execute("insert.pivotTable", json!({"rows": ["Region", "Units"], "columns": ["Product"], "values": ["Sales"]})).unwrap();
    s.execute("pivot.group", json!({"field": "Units", "start": 0, "end": 14, "interval": 5})).unwrap();
    s.execute("pivot.group", json!({"field": "Region", "items": ["East", "West"], "name": "Coasts"})).unwrap();
    s.execute("pivot.calculatedItem", json!({"field": "Product", "name": "Gap", "formula": "=Apples-Pears"})).unwrap();
    let before: Vec<Value> = (0..40).map(|r| val(&s, &CellRef::new(r, 2).a1())).collect();
    let bytes = crate::io::save_bytes(&s.doc().unwrap().wb, "t.xlsx").unwrap();
    let cache = part_text(&bytes, "xl/pivotCache/pivotCacheDefinition1.xml");
    assert!(cache.contains("<rangePr autoStart=\"0\" autoEnd=\"0\" startNum=\"0\" endNum=\"14\" groupInterval=\"5\"/>"), "{cache}");
    assert!(
        cache.contains("<cacheField name=\"Region2\" numFmtId=\"0\" databaseField=\"0\"><fieldGroup base=\"0\"><discretePr count=\"3\">"),
        "{cache}"
    );
    assert!(cache.contains("<fieldGroup par=\"5\"/>"), "the base field names its group field: {cache}");
    assert!(cache.contains("<calculatedItem formula=\"Apples-Pears\">"), "{cache}");
    let table = part_text(&bytes, "xl/pivotTables/pivotTable1.xml");
    assert!(table.contains("f=\"1\""), "the calculated item is marked in its field's items: {table}");
    super::reopen(&mut s);
    s.execute("sheet.activate", json!({"sheet": "Sheet2"})).unwrap();
    let p = pt(&s);
    assert_eq!(p.rows.iter().map(|f| f.source_col.as_str()).collect::<Vec<_>>(), ["Region2", "Region", "Units"]);
    let g = p.rows[2].range_group.unwrap();
    assert_eq!((g.start, g.end, g.by, g.auto_start), (0.0, 14.0, 5.0, false));
    assert_eq!(p.group_fields.len(), 1);
    assert_eq!(p.group_fields[0].groups[0].name, "Coasts");
    assert_eq!(p.group_fields[0].groups[0].items, ["East", "West"]);
    assert_eq!(p.calculated_items[0].formula, "=Apples-Pears");
    s.execute("pivot.refresh", json!({})).unwrap();
    let after: Vec<Value> = (0..40).map(|r| val(&s, &CellRef::new(r, 2).a1())).collect();
    assert_eq!(before, after, "the reopened PivotTable refreshes to the same report");
}

#[test]
fn a_label_cell_names_its_field_and_item() {
    let mut s = sales();
    s.execute("insert.pivotTable", json!({"rows": ["Region", "Units"], "columns": ["Product"], "values": ["Sales"]})).unwrap();
    let east = find_row(&s, "East").unwrap();
    let r = s.execute("pivot.itemAt", json!({"cell": CellRef::new(east, 0).a1()})).unwrap();
    assert_eq!((r["field"].as_str(), r["item"].as_str(), r["numeric"].as_bool()), (Some("Region"), Some("East"), Some(false)));
    let r = s.execute("pivot.itemAt", json!({"cell": CellRef::new(east + 1, 0).a1()})).unwrap();
    assert_eq!((r["field"].as_str(), r["numeric"].as_bool()), (Some("Units"), Some(true)));
    let r = s.execute("pivot.itemAt", json!({"cell": "C4"})).unwrap();
    assert_eq!((r["field"].as_str(), r["item"].as_str()), (Some("Product"), Some("Pears")));
    assert!(s.execute("pivot.itemAt", json!({"cell": "B5"})).is_err(), "a value cell isn't an item");
    // Group by range through text parameters, as the Grouping dialog sends them.
    s.execute("pivot.group", json!({"field": "Units", "by": "range", "start": "", "end": "20", "interval": "10"})).unwrap();
    let g = pt(&s).rows[1].range_group.unwrap();
    assert!(g.auto_start && !g.auto_end && g.end == 20.0 && g.by == 10.0);
}
