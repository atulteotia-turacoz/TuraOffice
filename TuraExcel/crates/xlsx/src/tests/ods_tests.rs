//! Original ODS packages assembled in Rust, not files from another spreadsheet application.

use turaexcel_core::{CellRef, RangeRef, Value};

use super::make_zip;
use crate::{Format, IoError, read_ods, read_xlsx, sniff, write_xlsx};

const MIME: &[u8] = b"application/vnd.oasis.opendocument.spreadsheet";
const MANIFEST: &[u8] = br#"<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#;

fn content(tables: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2"><office:body><office:spreadsheet>{tables}</office:spreadsheet></office:body></office:document-content>"#
    )
}
fn ods(tables: &str) -> Vec<u8> {
    make_zip(&[("mimetype", MIME), ("META-INF/manifest.xml", MANIFEST), ("content.xml", content(tables).as_bytes())])
}
fn row(cells: &str) -> Vec<u8> {
    ods(&format!(r#"<table:table table:name="Data"><table:table-row>{cells}</table:table-row></table:table>"#))
}
fn text(s: &str) -> Value {
    Value::Text(s.into())
}

/// A start tag with thousands of `xmlns:` declarations is refused instead of allocated
/// (RUSTSEC-2026-0195: the resolver kept a binding per declaration, with no cap).
#[test]
fn ods_namespace_declaration_bomb_is_rejected() {
    let bomb = |n: usize| -> String { (0..n).map(|i| format!(" xmlns:p{i}=\"urn:p{i}\"")).collect() };
    let doc = |decls: &str| {
        format!(
            r#"<?xml version="1.0"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"{decls}><office:body><office:spreadsheet><table:table table:name="Data"><table:table-row><table:table-cell office:value-type="float" office:value="1"><text:p>1</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#
        )
    };
    let build = |decls: &str| make_zip(&[("mimetype", MIME), ("META-INF/manifest.xml", MANIFEST), ("content.xml", doc(decls).as_bytes())]);
    let ok = read_ods(&build(&bomb(8)));
    assert!(ok.is_ok(), "a handful of namespaces still reads: {:?}", ok.err());
    assert!(read_ods(&build(&bomb(10_000))).is_err(), "a tag with thousands of declarations is refused");
}

#[test]
fn ods_typed_values_formulas_and_their_caches_survive_xlsx() {
    let bytes = row(r#"
        <table:table-cell office:value-type="float" office:value="42.5"/>
        <table:table-cell office:value-type="boolean" office:boolean-value="true"/>
        <table:table-cell office:value-type="percentage" office:value="0.25"/>
        <table:table-cell office:value-type="currency" office:currency="USD" office:value="19.99"/>
        <table:table-cell office:value-type="string" office:string-value="literal =1+1"/>
        <table:table-cell table:formula="of:=A1*2" office:value-type="float" office:value="85"><text:p>85</text:p></table:table-cell>
        <table:table-cell table:formula="of:=1/0" office:value-type="string"><text:p>#DIV/0!</text:p></table:table-cell>
        <table:table-cell table:formula="of:=UNKNOWN()"/>
        <table:table-cell office:value-type="float" office:value="NaN"><text:p>unavailable</text:p></table:table-cell>
        <table:table-cell office:value-type="boolean" office:boolean-value="0"/>
    "#);
    let (wb, report) = read_ods(&bytes).unwrap();
    assert!(report.warnings.iter().any(|w| w.contains("ODS import:")));
    assert!(report.warnings.iter().any(|w| w.contains("unsupported or missing")));
    let expected = [
        Value::Number(42.5),
        Value::Bool(true),
        Value::Number(0.25),
        Value::Number(19.99),
        text("literal =1+1"),
        Value::Number(85.0),
        text("#DIV/0!"),
        text("[Unavailable ODS formula result]"),
        text("unavailable"),
        Value::Bool(false),
    ];
    // OpenFormula formulas are read as formulas, with their saved results as values.
    let formulas = [None, None, None, None, None, Some("A1*2"), Some("1/0"), Some("UNKNOWN()"), None, None];
    for (c, value) in expected.iter().enumerate() {
        assert_eq!(&wb.sheets[0].value(CellRef::new(0, c as u32)), value);
        let f = wb.sheets[0].cell(CellRef::new(0, c as u32)).unwrap().formula.as_ref().map(|f| f.text.clone());
        assert_eq!(f.as_deref(), formulas[c], "column {c}");
    }
    let (reopened, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    for (c, value) in expected.iter().enumerate() {
        assert_eq!(&reopened.sheets[0].value(CellRef::new(0, c as u32)), value);
    }
}

#[test]
fn ods_ordered_text_preserves_paragraphs_runs_entities_spaces_tabs_and_breaks() {
    let bytes = row(
        r#"<table:table-cell office:value-type="string"><text:p>one <text:span>two &amp; three</text:span> four<text:s text:c="3"/><text:a>five</text:a><text:tab/>six<text:line-break/>seven&#33;<![CDATA[<eight>]]></text:p><text:p>nine</text:p><office:annotation><text:p>not cell text</text:p></office:annotation></table:table-cell>"#,
    );
    let (wb, _) = read_ods(&bytes).unwrap();
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 0)), text("one two & three four   five\tsix\nseven!<eight>\nnine"));
    let bytes = row(r#"<table:table-cell office:value-type="string"><text:p>  one
        <text:span> two  </text:span>  three <text:s text:c="0"/>four<text:s text:c="2"/>  </text:p><text:p><text:s/>  five  </text:p></table:table-cell>"#);
    assert_eq!(read_ods(&bytes).unwrap().0.sheets[0].value(CellRef::new(0, 0)), text("one two three four  \n  five"));
}

#[test]
fn ods_repeats_merges_sheet_names_and_empty_tail_remain_sparse() {
    let bytes = ods(r#"
      <table:table table:name="First &amp; Second">
        <table:table-header-rows><table:table-row><table:table-cell table:number-columns-spanned="2" table:number-rows-spanned="2" office:value-type="string"><text:p>merged</text:p></table:table-cell><table:covered-table-cell office:value-type="float" office:value="99"/></table:table-row></table:table-header-rows>
        <table:table-row><table:covered-table-cell table:number-columns-repeated="2"/></table:table-row>
        <table:table-row-group><table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="3" office:value-type="float" office:value="7"/></table:table-row></table:table-row-group>
        <table:table-row table:number-rows-repeated="1048572"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>
      </table:table>
      <table:table table:name="Another"><table:table-row><table:table-cell office:value-type="string" office:string-value="second sheet"/></table:table-row></table:table>
    "#);
    let (wb, _) = read_ods(&bytes).unwrap();
    assert_eq!(wb.sheets.len(), 2);
    assert_eq!(wb.sheets[0].name, "First & Second");
    assert_eq!(wb.sheets[0].cells.len(), 8);
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 1)), Value::Number(99.0));
    assert_eq!(wb.sheets[0].merges, vec![RangeRef::new(CellRef::new(0, 0), CellRef::new(1, 1))]);
    assert_eq!(wb.sheets[0].value(CellRef::new(3, 2)), Value::Number(7.0));
    assert_eq!(wb.sheets[1].value(CellRef::new(0, 0)), text("second sheet"));
}

#[test]
fn ods_tables_are_the_only_sheets_with_unique_valid_names() {
    let cell = r#"<table:table-row><table:table-cell office:value-type="float" office:value="1"/></table:table-row>"#;
    let bytes = ods(&format!(
        r#"<table:table table:name="Data">{cell}</table:table><table:table table:name="data">{cell}</table:table><table:table table:name="a/b">{cell}</table:table>"#
    ));
    let (wb, report) = read_ods(&bytes).unwrap();
    let names: Vec<&str> = wb.sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Data", "data (2)", "ab"]);
    assert!(wb.sheets.iter().all(|s| s.value(CellRef::new(0, 0)) == Value::Number(1.0)));
    assert!(report.warnings.iter().any(|w| w.contains("renamed")));
}

#[test]
fn ods_dates_and_durations_use_formats_and_unsupported_values_stay_text() {
    let bytes = row(r#"
        <table:table-cell office:value-type="date" office:date-value="1900-02-28"/>
        <table:table-cell office:value-type="date" office:date-value="2026-10-07T18:30:00.125"/>
        <table:table-cell office:value-type="time" office:time-value="P1DT2H3M4.5S"/>
        <table:table-cell office:value-type="time" office:time-value="-PT2H"/>
        <table:table-cell office:value-type="date" office:date-value="1900-02-29"/>
        <table:table-cell office:value-type="date" office:date-value="2026-10-07T18:00:00Z"/>
        <table:table-cell office:value-type="time" office:time-value="P1M"/>
        <table:table-cell office:value-type="time" office:time-value="PT2M1H"/>
    "#);
    let (wb, report) = read_ods(&bytes).unwrap();
    let s = &wb.sheets[0];
    assert_eq!(s.value(CellRef::new(0, 0)), Value::Number(59.0));
    assert_eq!(s.value(CellRef::new(0, 1)), Value::Number(46302.0 + 66600.125 / 86400.0));
    assert_eq!(s.value(CellRef::new(0, 2)), Value::Number(1.0 + 7384.5 / 86400.0));
    assert_eq!(s.value(CellRef::new(0, 3)), Value::Number(-2.0 / 24.0));
    for (c, value) in [(4, "1900-02-29"), (5, "2026-10-07T18:00:00Z"), (6, "P1M"), (7, "PT2M1H")] {
        assert_eq!(s.value(CellRef::new(0, c)), text(value));
    }
    assert_eq!(wb.styles.get(s.cell(CellRef::new(0, 0)).unwrap().style).num_fmt.as_str(), "yyyy-mm-dd");
    assert_eq!(wb.styles.get(s.cell(CellRef::new(0, 2)).unwrap().style).num_fmt.as_str(), "[h]:mm:ss.000");
    assert_eq!(report.warnings.len(), 2);
}

#[test]
fn ods_namespaces_are_resolved_not_inferred_from_prefix_or_local_name() {
    let xml = content(r#"<table:table table:name="Actual"><table:table-row><table:table-cell office:value-type="float" office:value="9"/></table:table-row></table:table>"#)
        .replace("<office:", "<o:").replace("</office:", "</o:").replace(" office:", " o:").replace("xmlns:office=", "xmlns:o=")
        .replace("<table:", "<t:").replace("</table:", "</t:").replace(" table:", " t:").replace("xmlns:table=", "xmlns:t=");
    let bytes = make_zip(&[("mimetype", MIME), ("content.xml", xml.as_bytes())]);
    assert_eq!(read_ods(&bytes).unwrap().0.sheets[0].value(CellRef::new(0, 0)), Value::Number(9.0));
    let spoofed = xml.replace("urn:oasis:names:tc:opendocument:xmlns:table:1.0", "wrong-namespace");
    assert!(read_ods(&make_zip(&[("mimetype", MIME), ("content.xml", spoofed.as_bytes())])).is_err());
    let bytes =
        row(r#"<table:table-cell xmlns:fake="wrong-namespace" fake:value-type="float" fake:value="123"><text:p>kept</text:p></table:table-cell>"#);
    assert_eq!(read_ods(&bytes).unwrap().0.sheets[0].value(CellRef::new(0, 0)), text("kept"));
}

#[test]
fn ods_rejects_bad_packages_encryption_and_truncated_xml() {
    assert!(read_ods(b"not zip").is_err());
    let xml = content(r#"<table:table table:name="Data"/>"#);
    for mime in [b"application/zip".as_slice(), b"application/vnd.oasis.opendocument.spreadsheet "] {
        assert!(read_ods(&make_zip(&[("mimetype", mime), ("content.xml", xml.as_bytes())])).is_err());
    }
    // As LibreOffice writes it: the encryption data belongs to the encrypted file's entry.
    let encrypted = br#"<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"><manifest:encryption-data manifest:checksum-type="SHA1/1K" manifest:checksum="AAAA"/></manifest:file-entry></manifest:manifest>"#;
    assert!(
        read_ods(&make_zip(&[("mimetype", MIME), ("META-INF/manifest.xml", encrypted), ("content.xml", xml.as_bytes())]))
            .unwrap_err()
            .to_string()
            .contains("encrypted")
    );
    for bad in [
        xml.trim_end_matches("</office:document-content>").to_owned(),
        xml.replace("</office:spreadsheet>", "</office:wrong>"),
        "<root/>".to_owned(),
        format!("{xml}{xml}"),
    ] {
        assert!(read_ods(&make_zip(&[("mimetype", MIME), ("content.xml", bad.as_bytes())])).is_err(), "{bad}");
    }
    let deep = content(&format!("{}{}", "<x>".repeat(300), "</x>".repeat(300)));
    assert!(read_ods(&make_zip(&[("mimetype", MIME), ("content.xml", deep.as_bytes())])).is_err());
}

#[test]
fn ods_expansion_bounds_stop_small_repeat_bombs() {
    for cells in [
        r#"<table:table-cell table:number-columns-repeated="4294967296"/>"#,
        r#"<table:table-cell table:number-columns-repeated="4294967295" office:value-type="float" office:value="1"/>"#,
        r#"<table:table-cell table:number-columns-repeated="0"/>"#,
        r#"<table:table-cell table:number-columns-repeated="16384"/><table:table-cell office:value-type="float" office:value="1"/>"#,
        r#"<table:table-cell table:number-columns-repeated="16384"/><table:table-cell table:number-columns-spanned="2"/>"#,
        r#"<table:table-cell table:number-columns-repeated="16384" table:number-columns-spanned="2" office:value-type="float" office:value="1"/>"#,
        r#"<table:table-cell office:value-type="string"><text:p><text:s text:c="4294967295"/></text:p></table:table-cell>"#,
    ] {
        assert!(read_ods(&row(cells)).is_err(), "{cells}");
    }
    let cells = ods(
        r#"<table:table table:name="Data"><table:table-row table:number-rows-repeated="1048576"><table:table-cell office:value-type="float" office:value="1"/></table:table-row></table:table>"#,
    );
    assert!(matches!(read_ods(&cells), Err(IoError::TooLarge(_))));
    let text = format!(
        r#"<table:table table:name="Data"><table:table-row table:number-rows-repeated="100000"><table:table-cell office:value-type="string" office:string-value="{}"/></table:table-row></table:table>"#,
        "x".repeat(1024)
    );
    assert!(matches!(read_ods(&ods(&text)), Err(IoError::TooLarge(_))));
    // One row of cells each just under the 1 MiB cell limit, past 64 MiB in all: refused while
    // the row is read, before it holds them all. The row's end is never reached.
    let long = format!(r#"<table:table-cell office:value-type="string" office:string-value="{}"/>"#, "x".repeat(1024 * 1024 - 1));
    let cells = ods(&format!(r#"<table:table table:name="Data"><table:table-row>{}"#, long.repeat(65)));
    assert!(matches!(read_ods(&cells), Err(IoError::TooLarge(_))));
    // A row repeated once more than its cells' text allows is refused too, and one that fits reads.
    let cell = format!(r#"<table:table-cell office:value-type="string" office:string-value="{}"/>"#, "y".repeat(1024));
    let rows = |n: u32| {
        ods(&format!(r#"<table:table table:name="Data"><table:table-row table:number-rows-repeated="{n}">{cell}</table:table-row></table:table>"#))
    };
    assert!(read_ods(&rows(65_536)).is_ok());
    assert!(matches!(read_ods(&rows(65_537)), Err(IoError::TooLarge(_))));
}

#[test]
fn ods_sniff_requires_exact_bounded_mimetype() {
    assert_eq!(sniff(&row("")), Format::Ods);
    assert_eq!(sniff(&make_zip(&[("mimetype", b"application/zip")])), Format::Xlsx);
    assert_eq!(sniff(&make_zip(&[("elsewhere", MIME)])), Format::Xlsx);
    assert_eq!(sniff(&make_zip(&[("mimetype", &vec![b'x'; 1_000_000])])), Format::Xlsx);
    assert_eq!(sniff(b"a,b\n1,2"), Format::Csv);
}

#[test]
fn ods_invalid_sheet_names_are_made_safe_for_xlsx() {
    let long = "A".repeat(50);
    let bytes = ods(&format!(
        r#"<table:table table:name="{long}"/><table:table table:name="{long}"/><table:table table:name="'History'"/><table:table table:name="[]:*?"/>"#
    ));
    let (wb, report) = read_ods(&bytes).unwrap();
    for (i, sheet) in wb.sheets.iter().enumerate() {
        assert!(wb.check_sheet_name(&sheet.name, Some(i)).is_ok());
    }
    assert!(report.warnings.iter().any(|w| w.contains("sheet names")));
    assert_eq!(read_xlsx(&write_xlsx(&wb).unwrap()).unwrap().0.sheets.len(), 4);
}

#[test]
fn ods_extension_error_cache_never_imports_its_placeholder_zero() {
    let bytes = row(
        r#"<table:table-cell xmlns:calcext="urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0" calcext:value-type="error" office:value-type="float" office:value="0" table:formula="of:=1/0"><text:p>#DIV/0!</text:p></table:table-cell>"#,
    );
    let (wb, report) = read_ods(&bytes).unwrap();
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 0)), text("#DIV/0!"));
    assert!(report.warnings.iter().any(|w| w.contains("unsupported or missing")));
}

#[test]
fn ods_blank_repeats_past_the_sheet_edge_are_clipped() {
    // Writers with larger sheets pad to their own edge; blank padding past ours carries no data.
    let bytes = ods(r#"<table:table table:name="Data">
        <table:table-row><table:table-cell office:value-type="float" office:value="1"/><table:table-cell table:number-columns-repeated="4294967295"/><table:table-cell/></table:table-row>
        <table:table-row table:number-rows-repeated="16777215"><table:table-cell table:number-columns-repeated="16777216"/></table:table-row>
        <table:table-row table:number-rows-repeated="5"><table:table-cell/></table:table-row>
      </table:table>"#);
    let (wb, _) = read_ods(&bytes).unwrap();
    assert_eq!(wb.sheets[0].cells.len(), 1);
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 0)), Value::Number(1.0));
    // Data after the clipped edge is still an error, never silently dropped.
    let late = ods(
        r#"<table:table table:name="Data"><table:table-row table:number-rows-repeated="1048576"><table:table-cell/></table:table-row><table:table-row><table:table-cell office:value-type="float" office:value="1"/></table:table-row></table:table>"#,
    );
    assert!(matches!(read_ods(&late), Err(IoError::TooLarge(_))));
}

/// Cells styled in `content.xml`: a common style in `styles.xml` with a data style, and automatic
/// column, row and cell styles.
#[test]
fn ods_cell_formats_widths_heights_and_formulas_are_read() {
    let ns = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0" xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2""#;
    let styles = format!(
        r##"<office:document-styles {ns}><office:styles><number:number-style style:name="N4"><number:number number:decimal-places="2" number:min-integer-digits="1" number:grouping="true"/></number:number-style><style:style style:name="Money" style:family="table-cell" style:data-style-name="N4"><style:text-properties fo:color="#c00000"/></style:style></office:styles></office:document-styles>"##
    );
    let content = format!(
        r##"<office:document-content {ns}><office:automatic-styles><style:style style:name="co1" style:family="table-column"><style:table-column-properties style:column-width="5.08cm"/></style:style><style:style style:name="ro1" style:family="table-row"><style:table-row-properties style:row-height="1.27cm" style:use-optimal-row-height="false"/></style:style><style:style style:name="ce1" style:family="table-cell" style:parent-style-name="Money"><style:table-cell-properties fo:background-color="#ffff00" fo:border="0.74pt solid #000000" fo:wrap-option="wrap"/><style:paragraph-properties fo:text-align="center"/><style:text-properties fo:font-weight="bold" fo:font-size="14pt" style:font-name="Arial"/></style:style></office:automatic-styles><office:body><office:spreadsheet><table:table table:name="Data"><table:table-column table:style-name="co1"/><table:table-column/><table:table-row table:style-name="ro1"><table:table-cell table:style-name="ce1" office:value-type="float" office:value="1234.5"><text:p>1,234.50</text:p></table:table-cell><table:table-cell table:formula="of:=[.A1]*2" office:value-type="float" office:value="2469"/></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"##
    );
    let bytes =
        make_zip(&[("mimetype", MIME), ("META-INF/manifest.xml", MANIFEST), ("content.xml", content.as_bytes()), ("styles.xml", styles.as_bytes())]);
    let (wb, _) = read_ods(&bytes).unwrap();
    let sh = &wb.sheets[0];
    let st = wb.styles.get(sh.cell(CellRef::new(0, 0)).unwrap().style);
    assert_eq!(st.num_fmt.as_str(), "#,##0.00", "the parent's data style");
    assert_eq!(st.font.color, turaexcel_model::Color::Rgb(0xc00000), "the parent's text colour");
    assert!(st.font.bold && st.font.size == 14.0 && st.font.name == "Arial");
    assert_eq!(st.fill, turaexcel_model::Fill::solid(turaexcel_model::Color::Rgb(0xffff00)));
    assert_eq!(st.borders.top.style, turaexcel_model::BorderStyle::Thin);
    assert!(st.align.wrap);
    assert_eq!(st.align.h, turaexcel_model::HAlign::Center);
    assert!((sh.col_width(0) - 192.0).abs() < 0.5, "5.08 cm is 192 px: {}", sh.col_width(0));
    assert!((sh.row_height(0) - 48.0).abs() < 0.5, "1.27 cm is 48 px");
    assert_eq!(sh.cell(CellRef::new(0, 1)).unwrap().formula.as_ref().map(|f| f.text.as_str()), Some("A1*2"));
}

#[test]
fn a_workbook_saved_as_ods_reads_back_the_same() {
    use turaexcel_model::{BorderLine, Color, DefinedName, Fill, HAlign, NumFmt, Sheet, Visibility, Workbook};
    let mut wb = Workbook::new();
    let bold = wb.styles.derive(turaexcel_model::StyleId::DEFAULT, |s| {
        s.font.bold = true;
        s.font.color = Color::Rgb(0x1f4e79);
        s.fill = Fill::solid(Color::Rgb(0xddebf7));
        s.borders.bottom = BorderLine::thin();
        s.align.h = HAlign::Center;
    });
    let money = wb.styles.derive(turaexcel_model::StyleId::DEFAULT, |s| s.num_fmt = NumFmt::new("#,##0.00"));
    let pct = wb.styles.derive(turaexcel_model::StyleId::DEFAULT, |s| s.num_fmt = NumFmt::new("0.0%"));
    let date = wb.styles.derive(turaexcel_model::StyleId::DEFAULT, |s| s.num_fmt = NumFmt::new("dd/mm/yyyy"));
    {
        let sh = std::sync::Arc::make_mut(&mut wb.sheets[0]);
        sh.name = "Sales".into();
        sh.set_cell(CellRef::new(0, 0), turaexcel_model::Cell::styled(text("Region"), bold));
        sh.set_cell(CellRef::new(0, 1), turaexcel_model::Cell::styled(text("Amount"), bold));
        sh.set_cell(CellRef::new(1, 0), turaexcel_model::Cell::styled(text("East"), turaexcel_model::StyleId::DEFAULT));
        sh.set_cell(CellRef::new(1, 1), turaexcel_model::Cell::styled(Value::Number(1234.5), money));
        sh.set_cell(CellRef::new(2, 1), turaexcel_model::Cell::styled(Value::Number(0.125), pct));
        sh.set_cell(CellRef::new(3, 1), turaexcel_model::Cell::styled(Value::Number(46037.0), date));
        let mut f = turaexcel_model::Cell::styled(Value::Number(2469.0), money);
        f.formula = Some(std::sync::Arc::new(turaexcel_model::Formula::new("B2*2")));
        sh.set_cell(CellRef::new(4, 1), f);
        let mut g = turaexcel_model::Cell::styled(text("big"), turaexcel_model::StyleId::DEFAULT);
        g.formula = Some(std::sync::Arc::new(turaexcel_model::Formula::new("IF(Other!A1>1,\"big\",\"small\")")));
        sh.set_cell(CellRef::new(5, 1), g);
        sh.merges.push(RangeRef::new(CellRef::new(7, 0), CellRef::new(8, 2)));
        sh.set_cell(CellRef::new(7, 0), turaexcel_model::Cell::styled(text("Merged"), turaexcel_model::StyleId::DEFAULT));
        sh.line_entry(false, 0).size = Some(150.0);
        sh.line_entry(true, 0).size = Some(30.0);
        sh.line_entry(false, 3).hidden = true;
    }
    let mut other = Sheet::new("Other");
    other.set_cell(CellRef::new(0, 0), turaexcel_model::Cell::styled(Value::Number(5.0), turaexcel_model::StyleId::DEFAULT));
    other.visibility = Visibility::Hidden;
    wb.sheets.push(std::sync::Arc::new(other));
    wb.names.push(DefinedName { name: "Amounts".into(), scope: None, formula: "Sales!$B$2:$B$5".into(), comment: String::new(), hidden: false });

    let (bytes, warnings) = crate::write_ods(&wb).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(sniff(&bytes), Format::Ods);
    let (back, _) = read_ods(&bytes).unwrap();
    assert_eq!(back.sheets.len(), 2);
    let sh = &back.sheets[0];
    assert_eq!(sh.name, "Sales");
    for (at, v) in [
        ((0, 0), text("Region")),
        ((1, 1), Value::Number(1234.5)),
        ((2, 1), Value::Number(0.125)),
        ((3, 1), Value::Number(46037.0)),
        ((4, 1), Value::Number(2469.0)),
        ((7, 0), text("Merged")),
    ] {
        assert_eq!(sh.value(CellRef::new(at.0, at.1)), v, "{at:?}");
    }
    let style = |r, c| back.styles.get(sh.cell(CellRef::new(r, c)).unwrap().style).clone();
    let h = style(0, 0);
    assert!(h.font.bold && h.font.color == Color::Rgb(0x1f4e79) && h.fill == Fill::solid(Color::Rgb(0xddebf7)));
    assert_eq!(h.borders.bottom.style, turaexcel_model::BorderStyle::Thin);
    assert_eq!(h.align.h, HAlign::Center);
    assert_eq!(style(1, 1).num_fmt.as_str(), "#,##0.00");
    assert_eq!(style(2, 1).num_fmt.as_str(), "0.0%");
    assert_eq!(style(3, 1).num_fmt.as_str(), "dd/mm/yyyy");
    let formula = |r, c| sh.cell(CellRef::new(r, c)).and_then(|c| c.formula.as_ref()).map(|f| f.text.clone());
    assert_eq!(formula(4, 1).as_deref(), Some("B2*2"));
    assert_eq!(formula(5, 1).as_deref(), Some("IF(Other!A1>1,\"big\",\"small\")"));
    assert_eq!(sh.merges, vec![RangeRef::new(CellRef::new(7, 0), CellRef::new(8, 2))]);
    assert!((sh.col_width(0) - 150.0).abs() < 0.5, "{}", sh.col_width(0));
    assert!((sh.row_height(0) - 30.0).abs() < 0.5);
}
