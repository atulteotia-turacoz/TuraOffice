//! Manual page breaks stay with the rows and columns they stand before.

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};

use crate::saved_objects::{parts, run, zipped};

fn breaks(s: &Session) -> (Vec<u32>, Vec<u32>) {
    let p = &s.doc().unwrap().wb.active().unwrap().print;
    (p.row_breaks.iter().map(|r| r + 1).collect(), p.col_breaks.iter().map(|c| c + 1).collect())
}

fn book(rows: Json, cols: Json) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "pageLayout.pageSetup", json!({"rowBreaks": rows, "colBreaks": cols}));
    s
}

#[test]
fn page_breaks_move_with_inserted_and_deleted_rows_and_columns() {
    let mut s = book(json!([30, 60]), json!(["E"]));
    let mut step = |id: &str, p: Json, rows: &[u32], cols: &[u32]| {
        run(&mut s, id, p.clone());
        assert_eq!(breaks(&s), (rows.to_vec(), cols.to_vec()), "{id} {p}");
    };
    step("home.insertRows", json!({"rows": "4:4"}), &[31, 61], &[5]);
    step("home.insertRows", json!({"rows": "31:31"}), &[32, 62], &[5]);
    step("edit.undo", json!({}), &[31, 61], &[5]);
    step("edit.redo", json!({}), &[32, 62], &[5]);
    step("home.deleteRows", json!({"rows": "32:32"}), &[61], &[5]);
    step("home.deleteRows", json!({"rows": "10:12"}), &[58], &[5]);
    step("home.deleteRows", json!({"rows": "50:70"}), &[], &[5]);
    step("home.insertColumns", json!({"cols": "B:B"}), &[], &[6]);
    step("home.insertCells", json!({"range": "A5:C5", "shift": "down"}), &[], &[6]);
    step("home.deleteColumns", json!({"cols": "F:F"}), &[], &[]);
}

#[test]
fn no_page_break_is_left_before_the_first_row_or_past_the_last() {
    let mut s = book(json!([5, 1_048_576]), json!(["C"]));
    run(&mut s, "home.deleteRows", json!({"rows": "1:4"}));
    run(&mut s, "home.deleteColumns", json!({"cols": "A:B"}));
    assert_eq!(breaks(&s), (vec![1_048_572], vec![]));
    run(&mut s, "home.insertRows", json!({"rows": "2:9"}));
    assert_eq!(breaks(&s), (vec![], vec![]));
}

/// The saved `brk` elements of the first sheet.
fn saved(s: &mut Session) -> (Vec<u8>, Vec<String>) {
    let bytes = base64_decode(run(s, "file.saveBytes", json!({"format": "xlsx"}))["base64"].as_str().unwrap()).unwrap();
    let xml = String::from_utf8(parts(&bytes)["xl/worksheets/sheet1.xml"].clone()).unwrap();
    let list = xml.split("<brk ").skip(1).map(|b| b.split("/>").next().unwrap().to_string()).collect();
    (bytes, list)
}

#[test]
fn a_page_break_across_part_of_the_sheet_stays_one() {
    let (bytes, whole) = saved(&mut book(json!([30, 60]), json!(["E"])));
    assert!(whole.iter().all(|b| b.contains("max=\"16383\"") || b.contains("max=\"1048575\"")), "{whole:?}");
    let mut package = parts(&bytes);
    let sheet = package.get_mut("xl/worksheets/sheet1.xml").unwrap();
    let xml = String::from_utf8(std::mem::take(sheet)).unwrap();
    *sheet = xml.replacen("max=\"16383\"", "max=\"13\"", 1).replacen("max=\"1048575\"", "min=\"2\" max=\"79\"", 1).into_bytes();
    let mut s = Session::new();
    run(&mut s, "file.open", json!({"name": "breaks.xlsx", "base64": base64_encode(&zipped(package))}));

    let list = |s: &mut Session| {
        let of = |b: &String| {
            let attr = |n: &str| b.split(&format!("{n}=\"")).nth(1).and_then(|v| v.split('"').next()).map(|v| v.parse::<u32>().unwrap());
            (attr("id").unwrap(), attr("min").unwrap_or(0), attr("max").unwrap())
        };
        saved(s).1.iter().map(of).collect::<Vec<_>>()
    };
    assert_eq!(list(&mut s), [(29, 0, 13), (59, 0, 16383), (4, 2, 79)], "not edited");
    // The part of the sheet a break crosses moves and grows with its rows and columns.
    run(&mut s, "home.insertRows", json!({"rows": "4:4"}));
    run(&mut s, "home.deleteColumns", json!({"cols": "B:B"}));
    assert_eq!(list(&mut s), [(30, 0, 12), (60, 0, 16383), (3, 2, 80)]);
    // Taken away and set again, a break crosses the whole sheet.
    run(&mut s, "pageLayout.breaks", json!({"cell": "A31", "remove": true}));
    run(&mut s, "pageLayout.breaks", json!({"cell": "A31", "insert": true}));
    assert_eq!(list(&mut s)[0], (30, 0, 16383));
}
