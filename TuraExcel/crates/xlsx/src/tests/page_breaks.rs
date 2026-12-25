//! Manual page breaks that cross part of the sheet (`brk min`/`max`).

use super::minimal;
use crate::{read_xlsx, write_xlsx};

/// The `brk` elements saved for a sheet read with the row break `brk` and the column break `brk`.
fn round_trip(brk: &str) -> Vec<String> {
    let list = |name: &str| format!(r#"<{name} count="1" manualBreakCount="1"><brk id="14" {brk} man="1"/></{name}>"#);
    let (wb, _) = read_xlsx(&minimal(&format!("<sheetData/>{}{}", list("rowBreaks"), list("colBreaks")), &[], "", "")).unwrap();
    let bytes = write_xlsx(&wb).unwrap();
    let xml = String::from_utf8(crate::package::Package::open(&bytes).unwrap().read("xl/worksheets/sheet1.xml").unwrap().unwrap()).unwrap();
    xml.split("<brk id=\"14\" ").skip(1).filter_map(|b| b.split(" man=").next()).map(str::to_string).collect()
}

#[test]
fn a_break_keeps_the_part_of_the_sheet_it_crosses() {
    for brk in [r#"max="13""#, r#"min="1" max="3""#, r#"max="0""#] {
        assert_eq!(round_trip(brk), [brk, brk]);
    }
    // Without a usable part it crosses the whole sheet.
    for brk in ["", r#"min="5""#, r#"max="4294967295""#, r#"min="5" max="2""#] {
        assert_eq!(round_trip(brk), [r#"max="16383""#, r#"max="1048575""#], "{brk}");
    }
}
