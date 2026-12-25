//! Formatting of parts of a cell's text through open and save.

use std::io::Read;

use turaexcel_core::{CellRef, RangeRef, Value};
use turaexcel_model::{Cell, Color, Font, RichText, Table, TableColumn, TextRun, TotalsFn, VertAlign, Workbook};

use super::minimal;
use crate::{read_xlsx, write_xlsx};

const SST_REL: &str = r#"<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#;

fn package(cells: &str, strings: &str) -> Vec<u8> {
    let sst = format!(r#"<?xml version="1.0"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{strings}</sst>"#);
    minimal(&format!("<sheetData>{cells}</sheetData>"), &[("xl/sharedStrings.xml", &sst)], SST_REL, "")
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut text = String::new();
    zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap().by_name(name).unwrap().read_to_string(&mut text).unwrap();
    text
}

fn cell<'a>(wb: &'a Workbook, a: &str) -> &'a Cell {
    wb.sheets[0].cell(CellRef::parse(a).unwrap()).unwrap()
}

/// The cell's runs as text and font.
fn runs(wb: &Workbook, a: &str) -> Vec<(String, Option<Font>)> {
    cell(wb, a).rich_text().map(|r| r.runs.iter().map(|r| (r.text.clone(), r.font.clone())).collect()).unwrap_or_default()
}

#[test]
fn formatted_runs_survive_a_save_in_shared_and_inline_strings() {
    let bytes = package(
        concat!(
            r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c></row>"#,
            r#"<row r="2"><c r="A2" t="inlineStr"><is><r><t>CO</t></r><r><rPr><vertAlign val="subscript"/><sz val="11"/><rFont val="Arial"/></rPr><t>2</t></r><r><t xml:space="preserve"> rise </t></r></is></c></row>"#,
        ),
        concat!(
            r#"<si><r><t>10</t></r><r><rPr><vertAlign val="superscript"/></rPr><t>9</t></r></si>"#,
            // The same text with no formatting is another string.
            r#"<si><t>109</t></si>"#,
            "<si><r><rPr><i/><sz val=\"14\"/><color theme=\"4\" tint=\"0.5\"/><rFont val=\"Georgia\"/></rPr><t xml:space=\"preserve\">two\nlines </t></r>",
            r#"<r><t>東</t></r><rPh sb="10" eb="11"><t>ヒガシ</t></rPh><phoneticPr fontId="1"/></si>"#,
        ),
    );
    let check = |wb: &Workbook| {
        let cell_font = wb.styles.get(cell(wb, "A1").style).font.clone();
        // A run that only says it is raised is in the cell's own font otherwise.
        let raised = Font { vert: VertAlign::Superscript, ..cell_font };
        assert_eq!(cell(wb, "A1").value, Value::text("109"));
        let read = runs(wb, "A1");
        assert_eq!(read.iter().map(|(t, f)| (t.as_str(), f.is_some())).collect::<Vec<_>>(), [("10", false), ("9", true)]);
        let font = read[1].1.clone().unwrap();
        assert_eq!((font.vert, font.size, &font.name), (raised.vert, raised.size, &raised.name));
        assert_eq!((cell(wb, "B1").value.clone(), runs(wb, "B1").len()), (Value::text("109"), 0));
        let read = runs(wb, "C1");
        assert_eq!(read.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(), ["two\nlines ", "東"]);
        let font = read[0].1.clone().unwrap();
        assert_eq!((font.italic, font.size, font.color, font.name.as_str()), (true, 14.0, Color::Theme(4, 500), "Georgia"));
        let read = runs(wb, "A2");
        assert_eq!(read.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(), ["CO", "2", " rise "]);
        assert_eq!(read[1].1.as_ref().map(|f| (f.vert, f.name.clone())), Some((VertAlign::Subscript, "Arial".into())));
    };
    let (wb, report) = read_xlsx(&bytes).unwrap();
    assert!(!report.warnings.iter().any(|w| w.contains("formatting")), "{:?}", report.warnings);
    check(&wb);
    let saved = write_xlsx(&wb).unwrap();
    let (again, report) = read_xlsx(&saved).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    check(&again);
    // Phonetic readings stay next to a formatted text, as they do next to a plain one.
    assert!(part(&saved, "xl/sharedStrings.xml").contains(r#"<rPh sb="10" eb="11">"#));
}

/// Runs that don't add up to the string's text can't be placed: the text stays, and the user is told.
#[test]
fn runs_that_cannot_be_placed_leave_the_text_plain_and_are_reported() {
    let strings = r#"<si><r><t>_x00</t></r><r><rPr><b/></rPr><t>41_</t></r></si>"#;
    let (wb, report) = read_xlsx(&package(r#"<row r="1"><c r="A1" t="s"><v>0</v></c></row>"#, strings)).unwrap();
    assert_eq!(cell(&wb, "A1").value, Value::text("A"));
    assert!(cell(&wb, "A1").rich.is_none());
    assert!(report.warnings.iter().any(|w| w.contains("formatting")), "{:?}", report.warnings);
}

/// A table writes its header cells from the column names; units in them keep their superscripts.
#[test]
fn a_table_header_keeps_its_formatted_runs() {
    let at = |a: &str| CellRef::parse(a).unwrap();
    let raised = Font { vert: VertAlign::Superscript, ..Font::default() };
    let rich = RichText { runs: vec![TextRun { text: "Area m".into(), font: None }, TextRun { text: "2".into(), font: Some(raised) }] };
    let mut wb = Workbook::new();
    let sheet = wb.sheet_mut(0).unwrap();
    sheet.set_cell(at("A1"), Cell { rich: Some(std::sync::Arc::new(rich)), ..Cell::value(Value::text("Area m2")) });
    sheet.set_cell(at("A2"), Cell::value(Value::Number(4.0)));
    sheet.tables.push(Table {
        id: 1,
        name: "Plots".into(),
        range: RangeRef::parse("A1:A2").unwrap(),
        header_row: true,
        totals_row: false,
        columns: vec![TableColumn {
            name: "Area m2".into(),
            totals: TotalsFn::None,
            totals_label: None,
            formula: None,
            unique_name: None,
            query_field_id: None,
            xml: None,
            formats: Default::default(),
        }],
        style: "TableStyleLight9".into(),
        banded_rows: true,
        banded_cols: false,
        first_col: false,
        last_col: false,
        filter_button: true,
        filter: Vec::new(),
        table_type: None,
        connection_id: None,
        query_table: None,
        formats: Default::default(),
    });
    let (back, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    assert_eq!(back.sheets[0].tables.len(), 1);
    assert_eq!(runs(&back, "A1").iter().map(|(t, f)| (t.as_str(), f.is_some())).collect::<Vec<_>>(), [("Area m", false), ("2", true)]);
}
