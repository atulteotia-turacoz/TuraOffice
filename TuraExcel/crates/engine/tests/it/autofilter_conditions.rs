//! AutoFilter condition filters: number, text and date conditions, Top 10, above and below average,
//! filter and sort by colour, and how they are stored in .xlsx the way Excel writes them.

use serde_json::{Value as Json, json};
use turaexcel_engine::model::{Color, FilterCriterion, Workbook};
use turaexcel_engine::{Session, io};

fn session(rows: Json) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    s
}

/// The 1-based numbers of the data rows (from row 2) the filter shows, up to `last`.
fn visible(s: &Session, last: u32) -> Vec<u32> {
    let sh = s.doc().unwrap().wb.active().unwrap();
    (1..last).filter(|r| !sh.is_row_hidden(*r)).map(|r| r + 1).collect()
}

fn criterion(s: &Session, off: u32) -> FilterCriterion {
    let af = s.doc().unwrap().wb.active().unwrap().autofilter.clone().unwrap();
    af.criteria.into_iter().find(|(o, _)| *o == off).map(|(_, c)| c).unwrap()
}

fn reopened(wb: &Workbook) -> (Workbook, String) {
    let bytes = io::save_bytes(wb, "t.xlsx").unwrap();
    let xml = sheet_xml(&bytes);
    let (back, _) = io::open_bytes("t.xlsx", &bytes).unwrap();
    (back, xml)
}

fn sheet_xml(bytes: &[u8]) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut f = zip.by_name("xl/worksheets/sheet1.xml").unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut f, &mut s).unwrap();
    s
}

fn numbers() -> Session {
    let mut s = session(json!([["N"], [5], [12], [7], [20], [1], ["x"]]));
    s.execute("data.filter", json!({"range": "A1:A7"})).unwrap();
    s
}

#[test]
fn number_conditions_compare_numbers_only() {
    let mut s = numbers();
    s.execute("data.filterBy", json!({"column": "A", "custom": {"op": "greaterThan", "value": 6}})).unwrap();
    assert_eq!(visible(&s, 7), vec![3, 4, 5]);
    // Between is two conditions joined by And.
    s.execute("data.filterBy", json!({"column": "A", "custom": {"op": ">=", "value": 5, "op2": "<=", "value2": 12}})).unwrap();
    assert_eq!(visible(&s, 7), vec![2, 3, 4]);
    // Or keeps rows passing either condition.
    s.execute("data.filterBy", json!({"column": "A", "custom": {"op": "<", "value": 2, "op2": ">", "value2": 15, "and": false}})).unwrap();
    assert_eq!(visible(&s, 7), vec![5, 6]);
    s.execute("data.filterBy", json!({"column": "A", "top": {"count": 2}})).unwrap();
    assert_eq!(visible(&s, 7), vec![3, 5]);
    s.execute("data.filterBy", json!({"column": "A", "dynamic": "belowAverage"})).unwrap();
    assert_eq!(visible(&s, 7), vec![2, 4, 6]);
    assert!(s.execute("data.filterBy", json!({"column": "A", "custom": {"op": "about", "value": 1}})).is_err());
    assert!(s.execute("data.filterBy", json!({"column": "A"})).is_err(), "a criterion or `clear` is required");
}

#[test]
fn text_conditions_are_stored_as_wildcard_patterns() {
    let mut s = session(json!([["Name"], ["Apple"], ["Banana"], ["apricot"], ["Cherry pie"], ["Grape"]]));
    s.execute("data.filter", json!({"range": "A1:A6"})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "custom": {"op": "beginsWith", "value": "ap"}})).unwrap();
    assert_eq!(visible(&s, 6), vec![2, 4]);
    assert_eq!(criterion(&s, 0), FilterCriterion::Custom { a: ("=".into(), "ap*".into()), b: None, and: true });
    s.execute("data.filterBy", json!({"column": "A", "custom": {"op": "notContains", "value": "an"}})).unwrap();
    assert_eq!(visible(&s, 6), vec![2, 4, 5, 6]);
    s.execute("data.filterBy", json!({"column": "A", "custom": {"op": "endsWith", "value": "e"}})).unwrap();
    assert_eq!(visible(&s, 6), vec![2, 5, 6]);
    // ? stands for one character, * for any run, as in the Custom AutoFilter dialog.
    s.execute("data.filterBy", json!({"column": "A", "custom": {"op": "=", "value": "gr?pe"}})).unwrap();
    assert_eq!(visible(&s, 6), vec![6]);
    let (back, xml) = reopened(&s.doc().unwrap().wb);
    assert!(xml.contains("<customFilters><customFilter val=\"gr?pe\"/></customFilters>"), "{xml}");
    let af = back.sheets[0].autofilter.clone().unwrap();
    assert_eq!(af.criteria, vec![(0, FilterCriterion::Custom { a: ("=".into(), "gr?pe".into()), b: None, and: true })]);
}

#[test]
fn date_conditions_and_relative_dates() {
    let today = turaexcel_engine::calc::now_serial().floor();
    let rows: Vec<Json> = [today - 1.0, today, today + 1.0, today + 400.0, today - 400.0].iter().map(|d| json!([d])).collect();
    let mut s = session(json!([["When"]]));
    s.execute("range.setValues", json!({"range": "A2", "values": rows})).unwrap();
    s.execute("home.numberFormat", json!({"range": "A2:A6", "format": "yyyy-mm-dd"})).unwrap();
    s.execute("range.setValues", json!({"range": "A7", "values": [["no date"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A7"})).unwrap();
    let info = s.execute("data.filterInfo", json!({"column": "A"})).unwrap();
    assert_eq!(info["kind"], "date");
    s.execute("data.filterBy", json!({"column": "A", "dynamic": "today"})).unwrap();
    assert_eq!(visible(&s, 7), vec![3]);
    s.execute("data.filterBy", json!({"column": "A", "dynamic": "yesterday"})).unwrap();
    assert_eq!(visible(&s, 7), vec![2]);
    s.execute("data.filterBy", json!({"column": "A", "dynamic": "tomorrow"})).unwrap();
    assert_eq!(visible(&s, 7), vec![4]);
    match criterion(&s, 0) {
        FilterCriterion::Dynamic { kind, val, max } => {
            assert_eq!(kind, "tomorrow");
            assert_eq!((val, max), (Some(today + 1.0), Some(today + 2.0)));
        }
        c => panic!("{c:?}"),
    }
    let (back, xml) = reopened(&s.doc().unwrap().wb);
    assert!(xml.contains(&format!("<dynamicFilter type=\"tomorrow\" val=\"{}\" maxVal=\"{}\"/>", today + 1.0, today + 2.0)), "{xml}");
    assert!(matches!(&back.sheets[0].autofilter.as_ref().unwrap().criteria[0].1, FilterCriterion::Dynamic { kind, .. } if kind == "tomorrow"));
    // A date condition takes a typed date and compares whole days.
    s.execute("range.setValues", json!({"range": "A3", "values": [[today + 0.5]]})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "custom": {"op": "=", "value": today, "date": true}})).unwrap();
    assert_eq!(visible(&s, 7), vec![3], "a time of day still equals its date");
    s.execute("data.filterBy", json!({"column": "A", "custom": {"op": "<=", "value": today, "date": true}})).unwrap();
    assert_eq!(visible(&s, 7), vec![2, 3, 6]);
    s.execute(
        "data.filterBy",
        json!({"column": "A", "custom": {"op": ">=", "value": today - 1.0, "op2": "<=", "value2": today + 1.0, "date": true}}),
    )
    .unwrap();
    assert_eq!(visible(&s, 7), vec![2, 3, 4], "between takes both end days");
    s.execute("data.filterBy", json!({"column": "A", "custom": {"op": ">", "value": today, "date": true}})).unwrap();
    assert_eq!(visible(&s, 7), vec![4, 5]);
    assert!(s.execute("data.filterBy", json!({"column": "A", "custom": {"op": ">", "value": "soon", "date": true}})).is_err());
    assert!(s.execute("data.filterBy", json!({"column": "A", "dynamic": "someday"})).is_err());
}

#[test]
fn dynamic_filters_from_excel_are_read() {
    let mut s = numbers();
    s.execute("data.filterBy", json!({"column": "A", "dynamic": "thisYear"})).unwrap();
    let (back, xml) = reopened(&s.doc().unwrap().wb);
    assert!(xml.contains("<dynamicFilter type=\"thisYear\" val=\""), "{xml}");
    let crit = &back.sheets[0].autofilter.as_ref().unwrap().criteria[0].1;
    assert!(matches!(crit, FilterCriterion::Dynamic { kind, val: Some(_), max: Some(_) } if kind == "thisYear"), "{crit:?}");
}

fn coloured() -> Session {
    let mut s = session(json!([["Item", "Qty"], ["a", 1], ["b", 2], ["c", 3], ["d", 4]]));
    s.execute("home.fillColor", json!({"range": "A3", "color": "#FF0000"})).unwrap();
    s.execute("home.fillColor", json!({"range": "A5", "color": "#FF0000"})).unwrap();
    s.execute("home.fontColor", json!({"range": "A4", "color": "#0000FF"})).unwrap();
    s.execute("data.filter", json!({"range": "A1:B5"})).unwrap();
    s
}

#[test]
fn filter_by_cell_and_font_colour() {
    let mut s = coloured();
    let info = s.execute("data.filterInfo", json!({"column": "A"})).unwrap();
    assert_eq!(info["fillColors"], json!(["none", "#FF0000"]));
    assert_eq!(info["fontColors"], json!(["none", "#0000FF"]));
    assert_eq!(info["kind"], "text");
    assert_eq!(info["header"], "Item");
    s.execute("data.filterBy", json!({"column": "A", "fillColor": "#FF0000"})).unwrap();
    assert_eq!(visible(&s, 5), vec![3, 5]);
    let (back, xml) = reopened(&s.doc().unwrap().wb);
    assert!(xml.contains("<colorFilter dxfId=\""), "{xml}");
    assert_eq!(back.sheets[0].autofilter.as_ref().unwrap().criteria[0].1, FilterCriterion::FillColor(Color::Rgb(0xFF0000)));
    s.execute("data.filterBy", json!({"column": "A", "fillColor": "none"})).unwrap();
    assert_eq!(visible(&s, 5), vec![2, 4]);
    s.execute("data.filterBy", json!({"column": "A", "fontColor": "#0000FF"})).unwrap();
    assert_eq!(visible(&s, 5), vec![4]);
    let (back, xml) = reopened(&s.doc().unwrap().wb);
    assert!(xml.contains("cellColor=\"0\""), "{xml}");
    assert_eq!(back.sheets[0].autofilter.as_ref().unwrap().criteria[0].1, FilterCriterion::FontColor(Color::Rgb(0x0000FF)));
    s.execute("data.filterBy", json!({"column": "A", "clear": true})).unwrap();
    assert_eq!(visible(&s, 5), vec![2, 3, 4, 5]);
}

#[test]
fn sort_by_colour_puts_the_colour_on_top_or_bottom() {
    let mut s = coloured();
    let keys = json!([{"column": "A", "by": "cellColor", "color": "#FF0000"}]);
    s.execute("data.sort", json!({"range": "A1:B5", "header": true, "keys": keys})).unwrap();
    let col = |s: &Session| -> Vec<String> {
        let sh = s.doc().unwrap().wb.active().unwrap();
        (1..5).map(|r| sh.value(turaexcel_engine::core::CellRef::new(r, 0)).display()).collect()
    };
    assert_eq!(col(&s), vec!["b", "d", "a", "c"], "red cells first, the rest in their order");
    let keys = json!([{"column": "A", "by": "cellColor", "color": "#FF0000", "order": "desc"}]);
    s.execute("data.sort", json!({"range": "A1:B5", "header": true, "keys": keys})).unwrap();
    assert_eq!(col(&s), vec!["a", "c", "b", "d"], "red cells last");
    let keys = json!([{"column": "A", "by": "fontColor", "color": "#0000FF"}]);
    s.execute("data.sort", json!({"range": "A1:B5", "header": true, "keys": keys})).unwrap();
    assert_eq!(col(&s), vec!["c", "a", "b", "d"]);
}
