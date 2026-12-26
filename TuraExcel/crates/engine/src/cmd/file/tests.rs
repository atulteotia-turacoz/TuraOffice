//! The Save As file types: .xlsm, .xltx, .xltm, .ods, CSV in both encodings and tab-delimited text.

use serde_json::json;
use turaexcel_core::{CellRef, Value};

use crate::Session;
use crate::io::base64_decode;

fn session_with(cells: &[(&str, &str)]) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    for (cell, input) in cells {
        s.execute("cell.set", json!({"cell": cell, "input": input})).unwrap();
    }
    s
}

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("turaexcel-save-types-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn value(s: &Session, cell: &str) -> Value {
    s.doc().unwrap().wb.sheet(0).unwrap().value(CellRef::parse(cell).unwrap())
}

#[test]
fn every_workbook_type_reads_back_as_xlsx_with_its_content_type() {
    for (ext, content_type) in [
        ("xlsx", "spreadsheetml.sheet.main+xml"),
        ("xlsm", "application/vnd.ms-excel.sheet.macroEnabled.main+xml"),
        ("xltx", "spreadsheetml.template.main+xml"),
        ("xltm", "application/vnd.ms-excel.template.macroEnabled.main+xml"),
    ] {
        let mut s = session_with(&[("A1", "42"), ("A2", "=A1*2")]);
        let path = temp(&format!("Book.{ext}"));
        s.execute("file.saveAs", json!({"path": path.to_str().unwrap()})).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        let mut types = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("[Content_Types].xml").unwrap(), &mut types).unwrap();
        assert!(types.contains(content_type), "{ext}: {types}");
        let (wb, _) = turaexcel_xlsx::read_xlsx(&bytes).unwrap();
        let sh = wb.sheet(0).unwrap();
        assert_eq!(sh.value(CellRef::parse("A2").unwrap()), Value::Number(84.0), "{ext}");
        assert_eq!(sh.cell(CellRef::parse("A2").unwrap()).and_then(|c| c.formula.as_ref()).map(|f| f.text.as_str()), Some("A1*2"));
        // The workbook types become the workbook's file, as in Excel.
        assert_eq!(s.doc().unwrap().path.as_deref(), path.to_str(), "{ext}");
        let _ = std::fs::remove_file(&path);
    }
}

/// A workbook without macros saved as .xlsm is a valid macro-enabled workbook with no VBA part;
/// one with a VBA project keeps it byte for byte.
#[test]
fn xlsm_keeps_the_vba_project_byte_for_byte_and_is_valid_without_one() {
    let mut s = session_with(&[("A1", "1")]);
    let path = temp("NoMacros.xlsm");
    s.execute("file.saveAs", json!({"path": path.to_str().unwrap()})).unwrap();
    let (wb, _) = turaexcel_xlsx::read_xlsx(&std::fs::read(&path).unwrap()).unwrap();
    assert!(wb.vba_project.is_none());
    assert_eq!(wb.sheet(0).unwrap().value(CellRef::new(0, 0)), Value::Number(1.0));

    let project: Vec<u8> = (0..=255u8).cycle().take(3000).collect();
    let mut book = turaexcel_model::Workbook::new();
    book.vba_project = Some(project.clone().into());
    let bytes = turaexcel_xlsx::write_xlsx_named_with(&book, turaexcel_xlsx::XlsxKind::MacroWorkbook, "M.xlsm", crate::io::XLSX_FUNCTIONS).unwrap();
    let mut s = Session::new();
    s.execute("file.open", json!({"name": "M.xlsm", "base64": crate::io::base64_encode(&bytes)})).unwrap();
    let again = temp("Again.xlsm");
    s.execute("file.saveAs", json!({"path": again.to_str().unwrap()})).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(std::fs::read(&again).unwrap())).unwrap();
    let mut kept = Vec::new();
    std::io::Read::read_to_end(&mut zip.by_name("xl/vbaProject.bin").unwrap(), &mut kept).unwrap();
    assert_eq!(kept, project);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&again);
}

#[test]
fn opening_a_template_makes_an_untitled_copy() {
    let src = session_with(&[("A1", "7")]);
    let bytes = crate::io::save_bytes(&src.doc().unwrap().wb, "Budget.xltx").unwrap();
    let path = temp("Budget.xltx");
    std::fs::write(&path, &bytes).unwrap();
    let mut s = Session::new();
    let r = s.execute("file.open", json!({"path": path.to_str().unwrap()})).unwrap();
    assert_eq!(r["title"], "Budget1");
    let d = s.doc().unwrap();
    assert_eq!(d.path, None, "Save asks where to put it");
    assert_eq!(value(&s, "A1"), Value::Number(7.0));
    s.execute("file.open", json!({"name": "Budget.xltm", "base64": crate::io::base64_encode(&bytes)})).unwrap();
    assert_eq!(s.doc().unwrap().display_title(), "Budget2");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn ods_save_is_a_copy_that_reads_back() {
    let mut s = session_with(&[("A1", "12.5"), ("A2", "=A1*2"), ("B1", "text")]);
    let path = temp("Book.ods");
    let r = s.execute("file.saveAs", json!({"path": path.to_str().unwrap()})).unwrap();
    assert!(r.get("warnings").is_none(), "{r}");
    assert_eq!(s.doc().unwrap().path, None, "an .ods is a copy: the workbook keeps no file");
    let mut back = Session::new();
    back.execute("file.open", json!({"path": path.to_str().unwrap()})).unwrap();
    assert_eq!(value(&back, "A2"), Value::Number(25.0));
    assert_eq!(value(&back, "B1"), Value::text("text"));
    let a2 = back.doc().unwrap().wb.sheet(0).unwrap().cell(CellRef::parse("A2").unwrap()).and_then(|c| c.formula.clone());
    assert_eq!(a2.map(|f| f.text.clone()).as_deref(), Some("A1*2"));
    let b64 = s.execute("file.saveBytes", json!({"format": "ods"})).unwrap();
    let bytes = base64_decode(b64["base64"].as_str().unwrap()).unwrap();
    assert_eq!(turaexcel_xlsx::sniff(&bytes), turaexcel_xlsx::Format::Ods);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn ods_save_reports_what_it_cannot_keep() {
    let mut s = session_with(&[("A1", "1")]);
    s.execute("review.newComment", json!({"cell": "A1", "text": "note"})).ok();
    s.execute("data.validation", json!({"range": "A1", "type": "whole", "operator": "between", "formula1": "1", "formula2": "9"})).ok();
    let has_lost = !s.doc().unwrap().wb.sheet(0).unwrap().comments.is_empty() || !s.doc().unwrap().wb.sheet(0).unwrap().validations.is_empty();
    assert!(has_lost, "the test needs something .ods doesn't keep");
    let r = s.execute("file.saveBytes", json!({"format": "ods"})).unwrap();
    let warnings = r["warnings"].as_array().expect("warnings");
    assert!(!warnings.is_empty());
}

#[test]
fn csv_comma_delimited_is_windows_1252_and_csv_utf8_is_utf8() {
    let mut s = session_with(&[("A1", "café €5"), ("B1", "日本")]);
    let utf8 = temp("utf8.csv");
    s.execute("file.exportCsv", json!({"path": utf8.to_str().unwrap()})).unwrap();
    assert_eq!(std::fs::read_to_string(&utf8).unwrap(), "café €5,日本\r\n");
    let ansi = temp("ansi.csv");
    let r = s.execute("file.exportCsv", json!({"path": ansi.to_str().unwrap(), "encoding": "windows-1252"})).unwrap();
    assert_eq!(std::fs::read(&ansi).unwrap(), b"caf\xe9 \x805,??\r\n");
    assert!(r["warnings"][0].as_str().unwrap().contains("Windows-1252"));
    let r = s.execute("file.saveBytes", json!({"format": "csv", "encoding": "windows-1252"})).unwrap();
    assert_eq!(base64_decode(r["base64"].as_str().unwrap()).unwrap(), b"caf\xe9 \x805,??\r\n");
    assert!(s.execute("file.exportCsv", json!({"path": ansi.to_str().unwrap(), "encoding": "latin-9"})).is_err());
    let _ = std::fs::remove_file(&utf8);
    let _ = std::fs::remove_file(&ansi);
}

#[test]
fn text_tab_delimited_writes_a_txt_that_reads_back() {
    let mut s = session_with(&[("A1", "Region"), ("B1", "1.5"), ("A2", "East")]);
    let path = temp("Book.txt");
    let r = s.execute("file.exportText", json!({"path": path.with_extension("").to_str().unwrap()})).unwrap();
    assert_eq!(r["path"], path.to_str().unwrap());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Region\t1.5\r\nEast\t\r\n");
    let mut back = Session::new();
    back.execute("file.open", json!({"path": path.to_str().unwrap()})).unwrap();
    assert_eq!(value(&back, "B1"), Value::Number(1.5));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn windows_1252_maps_the_c1_range_and_replaces_the_rest() {
    assert_eq!(crate::io::windows_1252("a€‚ƒ„…Ÿ\u{a0}ÿ"), (vec![b'a', 0x80, 0x82, 0x83, 0x84, 0x85, 0x9F, 0xA0, 0xFF], false));
    assert_eq!(crate::io::windows_1252("\u{81}Ā"), (b"??".to_vec(), true));
}
