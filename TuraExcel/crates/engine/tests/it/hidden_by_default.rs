//! Sheets whose rows and columns are hidden unless the file lists them.

use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};

use crate::saved_objects::{consistent, parts, run, zipped};

/// A sheet that shows A1:C3 and row 120, where row 2 has nothing in it, and nothing else. Row 9
/// has a value and is hidden itself.
fn opened() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let saved = run(&mut s, "file.saveBytes", json!({"format": "xlsx"}));
    let mut parts = parts(&base64_decode(saved["base64"].as_str().unwrap()).unwrap());
    let name = "xl/worksheets/sheet1.xml";
    let sheet = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetFormatPr defaultColWidth="0" defaultRowHeight="15" zeroHeight="1"/><cols><col min="1" max="1" width="20.7109375" customWidth="1"/><col min="2" max="3" width="9.140625"/><col min="4" max="4" width="9.140625" hidden="1"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2"/><row r="3"><c r="A3"><v>3</v></c></row><row r="9" hidden="1"><c r="A9"><v>9</v></c></row><row r="120"><c r="A120"><v>120</v></c></row></sheetData><rowBreaks count="1" manualBreakCount="1"><brk id="119" max="2" man="1"/></rowBreaks></worksheet>"#;
    parts.insert(name.into(), sheet.into());
    run(&mut s, "file.open", json!({"name": "hidden.xlsx", "base64": base64_encode(&zipped(parts))}));
    s
}

fn shown(s: &Session) -> (Vec<u32>, Vec<u32>) {
    let sh = s.doc().unwrap().wb.active().unwrap();
    let rows = (0..turaexcel_core::MAX_ROWS).filter(|r| !sh.is_row_hidden(*r)).map(|r| r + 1).take(200).collect();
    let cols = (0..turaexcel_core::MAX_COLS).filter(|c| !sh.is_col_hidden(*c) && sh.col_width(*c) > 0.0).map(|c| c + 1).take(200).collect();
    (rows, cols)
}

/// Saves and opens the workbook again; the sheet as it was written.
fn again(s: &mut Session) -> String {
    let saved = run(s, "file.saveBytes", json!({"format": "xlsx"}));
    let sheet = consistent(&base64_decode(saved["base64"].as_str().unwrap()).unwrap()).remove("xl/worksheets/sheet1.xml").unwrap();
    run(s, "file.open", json!({"name": "again.xlsx", "base64": saved["base64"]}));
    sheet
}

#[test]
fn unlisted_rows_and_columns_stay_hidden() {
    let mut s = opened();
    let want = (vec![1, 2, 3, 120], vec![1, 2, 3]);
    assert_eq!(shown(&s), want, "opened");
    let sheet = again(&mut s);
    assert!(sheet.contains(r#"zeroHeight="1""#) && sheet.contains(r#"defaultColWidth="0""#), "{sheet}");
    assert_eq!(shown(&s), want, "saved and opened again");
    // Typing, formatting and sizing lines that are hidden don't show them.
    run(&mut s, "cell.set", json!({"cell": "F50", "input": "x"}));
    run(&mut s, "home.bold", json!({"range": "60:60", "value": true}));
    run(&mut s, "home.bold", json!({"range": "H:H", "value": true}));
    run(&mut s, "home.autofitRowHeight", json!({"rows": "50:50"}));
    run(&mut s, "home.autofitColumnWidth", json!({"cols": "F:F"}));
    assert_eq!(shown(&s), want);
    let sheet = again(&mut s);
    assert!(sheet.contains(r#"<row r="50" hidden="1""#), "{sheet}");
    assert_eq!(shown(&s), want, "saved again");
}

#[test]
fn the_selection_stays_among_the_lines_that_show() {
    let mut s = opened();
    run(&mut s, "selection.set", json!({"range": "A120"}));
    for (keys, want) in [
        (json!({"dr": 1}), "A120"),
        (json!({"dr": 1, "jump": true}), "A120"),
        (json!({"dc": 5}), "C120"),
        (json!({"dc": 1, "jump": true}), "C120"),
        (json!({"dr": -1}), "C3"),
        (json!({"dr": 500}), "C120"),
    ] {
        run(&mut s, "selection.move", keys.clone());
        assert_eq!(s.doc().unwrap().selection.active.a1(), want, "{keys}");
    }
}

#[test]
fn lines_inserted_among_visible_ones_are_visible() {
    let mut s = opened();
    run(&mut s, "home.insertRows", json!({"rows": "2:2"}));
    run(&mut s, "home.insertRows", json!({"rows": "1:1"}));
    run(&mut s, "home.insertColumns", json!({"cols": "A:A"}));
    run(&mut s, "home.insertRows", json!({"rows": "50:50"}));
    let want = (vec![1, 2, 3, 4, 5, 123], vec![1, 2, 3, 4]);
    assert_eq!(shown(&s), want);
    let sheet = again(&mut s);
    assert_eq!(shown(&s), want);
    // The page break stays before the row it stands before, across the cells it crossed.
    assert!(sheet.contains(r#"<brk id="122" min="1" max="3" man="1"/>"#), "{sheet}");
    run(&mut s, "home.deleteRows", json!({"rows": "1:2"}));
    assert_eq!(shown(&s).0, [1, 2, 3, 121]);
}

#[test]
fn unhiding_shows_the_selected_lines_or_ends_the_default() {
    let mut s = opened();
    run(&mut s, "home.unhideRows", json!({"rows": "10:12"}));
    run(&mut s, "home.unhideColumns", json!({"cols": "F:G"}));
    let want = (vec![1, 2, 3, 10, 11, 12, 120], vec![1, 2, 3, 6, 7]);
    assert_eq!(shown(&s), want);
    again(&mut s);
    assert_eq!(shown(&s), want);
    run(&mut s, "home.unhideRows", json!({"rows": "1:1048576"}));
    run(&mut s, "home.unhideColumns", json!({"cols": "A:XFD"}));
    let sheet = again(&mut s);
    assert!(!sheet.contains("zeroHeight") && !sheet.contains(r#"defaultColWidth="0""#), "{sheet}");
    assert_eq!(shown(&s), ((1..=200).collect(), (1..=200).collect()));
}
