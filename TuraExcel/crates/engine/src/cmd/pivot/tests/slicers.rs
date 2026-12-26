//! Slicers on PivotTables: they filter the report, and they are kept in `.xlsx`.

use super::{TOTAL, find_row, pt, sales, val};
use serde_json::json;
use turaexcel_core::{CellRef, Value};

fn row_value(s: &crate::Session, label: &str) -> Value {
    let r = find_row(s, label).unwrap_or_else(|| panic!("no row {label}"));
    val(s, &CellRef::new(r, 1).a1())
}

fn part_text(bytes: &[u8], name: &str) -> String {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap_or_else(|_| panic!("no part {name}")).read_to_string(&mut s).unwrap();
    s
}

/// A PivotTable of Sales by Region with a slicer on Product (a field in no area).
fn with_slicer() -> (crate::Session, u64) {
    let mut s = sales();
    s.execute("insert.pivotTable", json!({"rows": ["Region"], "values": ["Sales"]})).unwrap();
    s.execute("selection.set", json!({"range": "A4"})).unwrap();
    let r = s.execute("insert.slicer", json!({"column": "Product"})).unwrap();
    (s, r["slicer"].as_u64().unwrap())
}

#[test]
fn a_slicer_on_a_field_in_no_area_filters_the_report_without_a_report_filter() {
    let (mut s, id) = with_slicer();
    let sl = s.doc().unwrap().wb.active().unwrap().slicers[0].clone();
    assert_eq!((sl.pivot.as_deref(), sl.column.as_str()), (Some("PivotTable1"), "Product"));
    assert!(sl.anchor.cell.col >= 3, "placed beside the report, not over it");
    let items = crate::cmd::slicer::slicer_items(&s.doc().unwrap().wb, 1, &sl);
    assert_eq!(items, [("Apples".to_string(), true), ("Pears".to_string(), true), ("Plums".to_string(), true)]);

    s.execute("slicer.toggle", json!({"slicer": id, "value": "Apples"})).unwrap();
    assert_eq!(row_value(&s, "East"), Value::Number(160.0));
    assert_eq!(row_value(&s, "West"), Value::Number(170.0));
    assert_eq!(row_value(&s, "Grand Total"), Value::Number(420.0));
    let p = pt(&s);
    assert_eq!(p.slicer_filters, ["Product"]);
    assert_eq!(p.anchor, CellRef::parse("A3").unwrap(), "no report filter row is added above the report");
    let l = s.execute("pivot.list", json!({})).unwrap();
    assert_eq!(l[0]["filters"][0]["report"], false);
    let sl = s.doc().unwrap().wb.active().unwrap().slicers[0].clone();
    let items = crate::cmd::slicer::slicer_items(&s.doc().unwrap().wb, 1, &sl);
    assert_eq!(items[0], ("Apples".to_string(), true));
    assert_eq!(items[1], ("Pears".to_string(), false));

    // Ctrl-click adds an item; Clear Filter shows all again; undo goes back one step.
    s.execute("slicer.toggle", json!({"slicer": id, "value": "Plums", "multi": true})).unwrap();
    assert_eq!(row_value(&s, "Grand Total"), Value::Number(565.0));
    s.execute("slicer.selectAll", json!({"slicer": id})).unwrap();
    assert_eq!(row_value(&s, "Grand Total"), Value::Number(TOTAL));
    assert!(pt(&s).slicer_filters.is_empty() && pt(&s).filters.is_empty());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(row_value(&s, "Grand Total"), Value::Number(565.0));

    // Deleting the slicer takes its filter away.
    s.execute("slicer.delete", json!({"slicer": id})).unwrap();
    assert_eq!(row_value(&s, "Grand Total"), Value::Number(TOTAL));
}

#[test]
fn a_slicer_on_a_row_field_hides_its_items() {
    let mut s = sales();
    s.execute("insert.pivotTable", json!({"rows": ["Region"], "values": ["Sales"]})).unwrap();
    let r = s.execute("insert.slicer", json!({"pivot": "PivotTable1", "column": "region"})).unwrap();
    let id = r["slicer"].as_u64().unwrap();
    s.execute("slicer.toggle", json!({"slicer": id, "value": "North"})).unwrap();
    assert_eq!(row_value(&s, "North"), Value::Number(135.0));
    assert!(find_row(&s, "East").is_none());
    assert!(pt(&s).slicer_filters.is_empty(), "a field on an axis is filtered there");
    assert!(s.execute("insert.slicer", json!({"pivot": "PivotTable1", "column": "Nope"})).is_err());
    assert!(s.execute("insert.slicer", json!({"pivot": "Nope"})).is_err());
}

#[test]
fn pivot_slicers_are_kept_in_xlsx() {
    let (mut s, id) = with_slicer();
    s.execute("slicer.toggle", json!({"slicer": id, "value": "Pears"})).unwrap();
    let bytes = crate::io::save_bytes(&s.doc().unwrap().wb, "t.xlsx").unwrap();
    let workbook = part_text(&bytes, "xl/workbook.xml");
    assert!(workbook.contains("{BBE1A952-AA13-448e-AADC-164F8A28A991}"), "{workbook}");
    assert!(workbook.contains("<definedName name=\"Slicer_Product\">#N/A</definedName>"), "{workbook}");
    let cache = part_text(&bytes, "xl/slicerCaches/slicerCache1.xml");
    assert!(cache.contains("sourceName=\"Product\""), "{cache}");
    // `tabId` is the `sheetId` of the PivotTable's sheet.
    let needle = "<sheet name=\"Sheet2\" sheetId=\"";
    let at = workbook.find(needle).unwrap() + needle.len();
    let tab: String = workbook[at..].chars().take_while(char::is_ascii_digit).collect();
    assert!(cache.contains(&format!("<pivotTables><pivotTable tabId=\"{tab}\" name=\"PivotTable1\"/></pivotTables>")), "{cache}");
    assert!(cache.contains("<tabular pivotCacheId=\"1\"><items count=\"3\"><i x=\"0\"/><i x=\"1\" s=\"1\"/><i x=\"2\"/></items>"), "{cache}");
    let pcache = part_text(&bytes, "xl/pivotCache/pivotCacheDefinition1.xml");
    assert!(pcache.contains("<x14:pivotCacheDefinition pivotCacheId=\"1\"/>"), "{pcache}");
    let si = s.doc().unwrap().wb.sheet_index("Sheet2").unwrap();
    let sheet = part_text(&bytes, &format!("xl/worksheets/sheet{}.xml", si + 1));
    assert!(sheet.contains("{A8765BA9-456A-4dab-B4F3-ACF838C121DE}"), "{sheet}");
    let table = part_text(&bytes, "xl/pivotTables/pivotTable1.xml");
    assert!(!table.contains("pageFields"), "a slicer's filter isn't a report filter: {table}");
    assert!(table.contains("h=\"1\""), "the items the slicer leaves out are hidden: {table}");

    super::reopen(&mut s);
    let wb = &s.doc().unwrap().wb;
    let sh = wb.active().unwrap();
    assert_eq!(sh.slicers.len(), 1);
    let sl = &sh.slicers[0];
    assert_eq!((sl.pivot.as_deref(), sl.column.as_str(), sl.caption.as_str()), (Some("PivotTable1"), "Product", "Product"));
    let p = pt(&s);
    assert_eq!(p.slicer_filters, ["Product"]);
    assert_eq!(p.filters[0].selected.as_deref(), Some(&["Pears".to_string()][..]));
    s.execute("pivot.refresh", json!({})).unwrap();
    assert_eq!(row_value(&s, "Grand Total"), Value::Number(270.0));
    // Saved again, it is the same slicer.
    let again = crate::io::save_bytes(&s.doc().unwrap().wb, "t.xlsx").unwrap();
    assert!(part_text(&again, "xl/slicerCaches/slicerCache1.xml").contains("name=\"PivotTable1\""));
}
