//! Formatting of parts of a cell's text: where it goes with the cell, and what edits do to it.

use std::sync::Arc;

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::core::{CellRef, Value};
use turaexcel_engine::model::{Cell, Color, Font, RichText, TextRun, VertAlign, Workbook};

/// `text` with `word` in bold red.
fn note(text: &str, word: &str) -> Cell {
    let (before, after) = text.split_once(word).unwrap();
    let red = Font { bold: true, color: Color::Rgb(0xFF0000), ..Font::default() };
    styled(text, [(before, None), (word, Some(red)), (after, None)])
}

fn styled<const N: usize>(text: &str, runs: [(&str, Option<Font>); N]) -> Cell {
    let rich = RichText::new(runs.into_iter().map(|(text, font)| TextRun { text: text.into(), font })).unwrap();
    Cell { rich: Some(Arc::new(rich)), ..Cell::value(Value::text(text)) }
}

/// A saved and reopened workbook: a formatted note in A2 among plain ones, and 10⁹ as text in A4.
fn open() -> Session {
    let mut wb = Workbook::new();
    let sheet = wb.sheet_mut(0).unwrap();
    sheet.set_value(at("A1"), Value::text("Zebra"));
    sheet.set_cell(at("A2"), note("Pay urgent invoices", "urgent"));
    sheet.set_value(at("A3"), Value::text("Mango"));
    let raised = Font { vert: VertAlign::Superscript, ..Font::default() };
    sheet.set_cell(at("A4"), styled("109", [("10", None), ("9", Some(raised))]));
    let mut s = Session::new();
    s.new_workbook();
    s.active_mut().unwrap().wb = Arc::new(wb);
    let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    s.execute("file.open", json!({"name": "notes.xlsx", "base64": saved["base64"]})).unwrap();
    s
}

fn at(a: &str) -> CellRef {
    CellRef::parse(a).unwrap()
}

/// The text a cell shows in a font of its own, with that font.
fn words(s: &Session, a: &str) -> Vec<(String, Font)> {
    let sheet = s.doc().unwrap().wb.active().unwrap();
    let rich = sheet.cell(at(a)).and_then(Cell::rich_text);
    rich.iter().flat_map(|r| &r.runs).filter_map(|r| Some((r.text.clone(), r.font.clone()?))).collect()
}

fn word(s: &Session, a: &str) -> String {
    words(s, a).into_iter().map(|(text, _)| text).collect()
}

fn warned(result: &Json) -> bool {
    result["warnings"].as_array().is_some_and(|w| w.iter().any(|w| w.as_str().is_some_and(|w| w.contains("formatting"))))
}

#[test]
fn formatted_words_go_where_their_cell_goes() {
    let mut s = open();
    assert_eq!(word(&s, "A2"), "urgent");
    s.execute("data.sortAscending", json!({"range": "A1:A3"})).unwrap();
    assert_eq!((word(&s, "A1"), word(&s, "A2")), (String::new(), "urgent".into()), "Mango, Pay, Zebra");
    s.execute("home.insertRows", json!({"rows": "1:2"})).unwrap();
    assert_eq!(word(&s, "A4"), "urgent");
    s.execute("edit.copy", json!({"range": "A4"})).unwrap();
    s.execute("edit.paste", json!({"at": "C4"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "values", "at": "D4"})).unwrap();
    assert_eq!((word(&s, "C4"), word(&s, "D4")), ("urgent".into(), String::new()), "values are plain");
    s.execute("edit.cut", json!({"range": "C4"})).unwrap();
    s.execute("edit.paste", json!({"at": "E9"})).unwrap();
    assert_eq!((word(&s, "C4"), word(&s, "E9")), (String::new(), "urgent".into()));
    s.execute("edit.fillDown", json!({"range": "A4:A5"})).unwrap();
    assert_eq!(word(&s, "A5"), "urgent");
    for _ in 0..4 {
        s.execute("edit.undo", json!({})).unwrap();
    }
    assert_eq!((word(&s, "A4"), word(&s, "E9"), word(&s, "C4")), ("urgent".into(), String::new(), String::new()));
}

#[test]
fn new_text_never_takes_old_formatting_and_a_loss_is_reported() {
    let mut s = open();
    // Entered over the old text, words the two share are new words.
    let result = s.execute("cell.set", json!({"cell": "A2", "input": "Pay urgent bills"})).unwrap();
    assert!(words(&s, "A2").is_empty() && warned(&result), "{result}");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(word(&s, "A2"), "urgent");
    // The text it already has is no change.
    let result = s.execute("range.setValues", json!({"range": "A2", "values": [["Pay urgent invoices"]]})).unwrap();
    assert!(word(&s, "A2") == "urgent" && !warned(&result), "{result}");
    let result = s.execute("range.setValues", json!({"range": "A2", "values": [["Paid"], ["Kiwi"], ["109"]]})).unwrap();
    assert!(words(&s, "A2").is_empty() && words(&s, "A4").is_empty() && warned(&result), "{result}");
    s.execute("edit.undo", json!({})).unwrap();
    // Cleared, and the same text typed later: still plain, with nothing to report.
    let cleared = s.execute("cell.set", json!({"cell": "A2", "input": ""})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "Pay urgent invoices"})).unwrap();
    assert!(words(&s, "A2").is_empty() && !warned(&cleared), "{cleared}");
}

#[test]
fn an_edit_in_place_keeps_the_formatting_around_it() {
    let mut s = open();
    let result = s.execute("cell.set", json!({"cell": "A2", "input": "Pay urgent invoices today", "inPlace": true})).unwrap();
    assert!(word(&s, "A2") == "urgent" && !warned(&result), "{result}");
    let result = s.execute("edit.replace", json!({"what": "urgent", "with": "overdue"})).unwrap();
    assert!(word(&s, "A2") == "overdue" && !warned(&result), "{result}");
    let result = s.execute("edit.replace", json!({"what": "overdue invoices", "with": "bills"})).unwrap();
    assert!(words(&s, "A2").is_empty() && warned(&result), "{result}");
}

#[test]
fn formatting_the_cell_formats_its_words_too() {
    let mut s = open();
    let blue = Color::Rgb(0x0000FF);
    s.execute("home.fontColor", json!({"range": "A1:A4", "color": "#0000FF"})).unwrap();
    s.execute("home.fillColor", json!({"range": "A1:A4", "color": "#FFFF00"})).unwrap();
    let after = words(&s, "A2");
    assert_eq!(after.iter().map(|(t, f)| (t.as_str(), f.color, f.bold)).collect::<Vec<_>>(), [("urgent", blue, true)]);
    assert_eq!(words(&s, "A4").iter().map(|(t, f)| (t.as_str(), f.color, f.vert)).collect::<Vec<_>>(), [("9", blue, VertAlign::Superscript)]);
    s.execute("edit.clearFormats", json!({"range": "A1:A4"})).unwrap();
    assert!(words(&s, "A2").is_empty() && words(&s, "A4").is_empty());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(word(&s, "A2"), "urgent");
}
