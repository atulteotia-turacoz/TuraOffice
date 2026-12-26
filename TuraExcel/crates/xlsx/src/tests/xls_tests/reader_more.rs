//! `.xls` records read beyond cells: panes, view settings, hyperlinks, page setup, protection,
//! tab colours, comments, conditional formats, encrypted workbooks and Excel 5.0/95 files. Every
//! file is assembled from the [MS-XLS] and [MS-CFB] structures.

use turaexcel_core::{CellRef, RangeRef, Value};
use turaexcel_model::{CfOperator, CfRule, Color, ErrorPrintMode, NotePrintMode, Orientation, PageOrder, PasswordHash, SheetViewMode, Workbook};

use super::{bof, cat, cell, compound, eof, rec, u16s, xlstr};
use crate::{DecryptError, decrypt_xls, is_encrypted_xls, read_xls, read_xlsx, write_xlsx};

/// A Workbook stream: globals with `globals_extra` and one worksheet "Sheet1" holding
/// `sheet_records` and A1 = 7.
fn stream_with(globals_extra: &[u8], sheet_records: &[u8]) -> Vec<u8> {
    let globals = |pos: u32| cat(&[&bof(0x0005), globals_extra, &rec(0x0085, &cat(&[&pos.to_le_bytes(), &[0, 0, 6, 0], b"Sheet1"])), &eof()]);
    let sheet = cat(&[&bof(0x0010), sheet_records, &rec(0x0203, &cat(&[&cell(0, 0, 0), &7.0f64.to_le_bytes()])), &eof()]);
    cat(&[&globals(globals(0).len() as u32), &sheet])
}

fn book_with(globals_extra: &[u8], sheet_records: &[u8]) -> Vec<u8> {
    compound("Workbook", &stream_with(globals_extra, sheet_records))
}

fn f64s(v: f64) -> Vec<u8> {
    v.to_le_bytes().to_vec()
}

/// HyperlinkString: a count of UTF-16 units with the null, then the units.
fn hstr(s: &str) -> Vec<u8> {
    let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
    cat(&[&(units.len() as u32).to_le_bytes(), &u16s(&units)])
}

/// An HLink record: a URL moniker, or only a location in this workbook.
fn hlink(range: [u16; 4], url: Option<&str>, location: Option<&str>) -> Vec<u8> {
    const STD_LINK: [u8; 16] = [0xD0, 0xC9, 0xEA, 0x79, 0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0x00, 0xAA, 0x00, 0x4B, 0xA9, 0x0B];
    const URL_MONIKER: [u8; 16] = [0xE0, 0xC9, 0xEA, 0x79, 0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0x00, 0xAA, 0x00, 0x4B, 0xA9, 0x0B];
    let mut flags = 0u32;
    let mut body = vec![];
    if let Some(url) = url {
        flags |= 0x03;
        let units: Vec<u16> = url.encode_utf16().chain([0]).collect();
        body.extend(URL_MONIKER);
        body.extend(((units.len() * 2) as u32).to_le_bytes());
        body.extend(u16s(&units));
    }
    if let Some(loc) = location {
        flags |= 0x08;
        body.extend(hstr(loc));
    }
    rec(0x01B8, &cat(&[&u16s(&range), &STD_LINK, &2u32.to_le_bytes(), &flags.to_le_bytes(), &body]))
}

fn tooltip(range: [u16; 4], tip: &str) -> Vec<u8> {
    let units: Vec<u16> = tip.encode_utf16().chain([0]).collect();
    rec(0x0800, &cat(&[&0x0800u16.to_le_bytes(), &u16s(&range), &u16s(&units)]))
}

/// A sheet with frozen panes, view settings, page setup, links, protection and a tab colour.
fn rich_sheet() -> Vec<u8> {
    let window2 = rec(0x023E, &u16s(&[0x0002 | 0x0004 | 0x0008 | 0x0010 | 0x0020 | 0x0080 | 0x0100, 0, 0, 64, 0, 0, 0, 0, 0]));
    let pane = rec(0x0041, &cat(&[&u16s(&[1, 2, 4, 3]), &[0, 0]]));
    let selection = rec(0x001D, &cat(&[&[0], &u16s(&[5, 3, 0, 1, 5, 5]), &[3, 3]]));
    let setup_flags: u16 = 0x0001 | 0x0020 | 0x0080 | (2 << 10);
    let setup = rec(0x00A1, &cat(&[&u16s(&[9, 80, 3, 1, 0, setup_flags, 600, 600]), &f64s(0.4), &f64s(0.3), &u16s(&[1])]));
    let breaks = rec(0x001B, &u16s(&[2, 10, 0, 255, 20, 0, 5]));
    let sheet_ext = rec(0x0862, &cat(&[&u16s(&[0x0862, 0]), &[0; 8], &0x14u32.to_le_bytes(), &10u32.to_le_bytes(), &[0; 4]]));
    cat(&[
        &rec(0x0081, &u16s(&[0x04C1 | 0x0100])),
        &rec(0x0055, &u16s(&[10])),
        &rec(0x0014, &xlstr("&CTitle")),
        &rec(0x0015, &xlstr("Page &P")),
        &rec(0x0026, &f64s(0.5)),
        &rec(0x0028, &f64s(1.25)),
        &setup,
        &rec(0x002B, &u16s(&[1])),
        &rec(0x002A, &u16s(&[1])),
        &rec(0x0083, &u16s(&[1])),
        &breaks,
        &rec(0x0012, &u16s(&[1])),
        &rec(0x0013, &u16s(&[0xCBEB])),
        &rec(0x0063, &u16s(&[1])),
        &window2,
        &pane,
        &selection,
        &rec(0x00A0, &u16s(&[3, 2])),
        &hlink([0, 0, 0, 1], Some("https://example.com/"), None),
        &tooltip([0, 0, 0, 1], "Go"),
        &hlink([1, 2, 2, 2], None, Some("Sheet1!A1")),
        &sheet_ext,
    ])
}

fn assert_view(wb: &Workbook) {
    let sh = &wb.sheets[0];
    assert_eq!(sh.freeze, Some((2, 1)));
    assert_eq!(sh.view_top_left, CellRef::new(4, 3));
    assert_eq!(sh.view_active, CellRef::new(5, 3));
    assert_eq!(sh.zoom, 150);
    assert!(sh.show_outline_symbols && sh.summary_below && sh.summary_right);
    assert_eq!(sh.tab_color, Some(Color::Rgb(0xFF0000)));
}

fn assert_print(wb: &Workbook) {
    let pr = &wb.sheets[0].print;
    assert_eq!(pr.margins, [0.5, 0.75, 1.25, 1.0, 0.4, 0.3]);
    assert_eq!((pr.header.as_str(), pr.footer.as_str()), ("&CTitle", "Page &P"));
    assert_eq!((pr.paper.as_str(), pr.orientation, pr.scale), ("A4", Orientation::Landscape, 80));
    assert_eq!(pr.fit_to, Some((1, 0)));
    assert_eq!((pr.page_order, pr.first_page_number, pr.error_print_mode), (PageOrder::OverThenDown, Some(3), Some(ErrorPrintMode::Dash)));
    assert_eq!(pr.note_print_mode, Some(NotePrintMode::AsDisplayed));
    assert!(pr.gridlines && pr.headings && pr.center_h && !pr.center_v);
    assert_eq!(pr.row_breaks, [10, 20]);
    assert_eq!(pr.row_break_extents.get(&20), Some(&(0, 5)));
    assert!(!pr.row_break_extents.contains_key(&10), "a break across the whole sheet has no extent");
}

fn assert_links_and_protection(wb: &Workbook) {
    let sh = &wb.sheets[0];
    let link = |a1: &str| sh.hyperlinks.get(&CellRef::parse(a1).unwrap()).cloned();
    let web = link("B1").unwrap();
    assert_eq!((web.target.as_str(), web.external, web.tooltip.as_deref()), ("https://example.com/", true, Some("Go")));
    assert_eq!(link("A1").unwrap().target, "https://example.com/");
    let inner = link("C3").unwrap();
    assert_eq!((inner.target.as_str(), inner.external), ("Sheet1!A1", false));
    assert!(link("C2").is_some() && link("D1").is_none());
    let p = sh.protection.as_ref().unwrap();
    assert_eq!(p.password, Some(PasswordHash::Legacy(0xCBEB)));
    assert!(p.select_locked && p.select_unlocked && !p.format_cells && !p.edit_objects && p.edit_scenarios);
}

#[test]
fn reads_panes_view_page_setup_links_protection_and_tab_colour() {
    let (wb, report) = read_xls(&book_with(&[], &rich_sheet())).unwrap();
    assert_eq!(report.warnings.len(), 1, "only the overview: {:?}", report.warnings);
    assert_view(&wb);
    assert_print(&wb);
    assert_links_and_protection(&wb);
    assert_eq!(wb.sheets[0].default_col_width, crate::sizes::base_width_px(10));
    // Saved as .xlsx and read back, the same.
    let (back, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    assert_view(&back);
    assert_print(&back);
    assert_links_and_protection(&back);
}

#[test]
fn reads_split_panes_and_page_break_preview() {
    let window2 = rec(0x023E, &u16s(&[0x0002 | 0x0004 | 0x0800, 0, 0, 64, 0, 0, 0, 0, 0]));
    let pane = rec(0x0041, &cat(&[&u16s(&[1200, 900, 3, 2]), &[1, 0]]));
    let (wb, _) = read_xls(&book_with(&[], &cat(&[&window2, &pane]))).unwrap();
    let sh = &wb.sheets[0];
    assert_eq!(sh.freeze, None);
    let split = sh.split_pane.as_ref().unwrap();
    assert_eq!(
        (split.x, split.y, split.top_left, split.active_pane.as_deref()),
        (Some(1200.0), Some(900.0), Some(CellRef::new(3, 2)), Some("topRight"))
    );
    assert_eq!(sh.view, SheetViewMode::PageBreakPreview);
    // Without page setup records a sheet has Excel's default margins.
    assert_eq!(sh.print.margins, [0.75, 0.75, 1.0, 1.0, 0.5, 0.5]);
}

#[test]
fn reads_workbook_structure_protection() {
    let (wb, _) = read_xls(&book_with(&cat(&[&rec(0x0012, &u16s(&[1])), &rec(0x0013, &u16s(&[0x1234]))]), &[])).unwrap();
    assert!(wb.protected_structure);
    assert_eq!(wb.structure_password, Some(PasswordHash::Legacy(0x1234)));
    let (wb, _) = read_xls(&book_with(&[], &[])).unwrap();
    assert!(!wb.protected_structure);
}

#[test]
fn damaged_extra_records_are_skipped_not_fatal() {
    let damaged = cat(&[
        &rec(0x0041, &[1]),
        &rec(0x00A1, &u16s(&[9])),
        &rec(0x01B8, &[0; 10]),
        &rec(0x0014, &[5, 0]),
        &rec(0x001B, &u16s(&[500, 1])),
        &rec(0x00A0, &u16s(&[1, 0])),
        &rec(0x0862, &[0; 4]),
    ]);
    let (wb, report) = read_xls(&book_with(&[], &damaged)).unwrap();
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 0)), Value::Number(7.0));
    assert!(report.warnings.iter().any(|w| w.contains("hyperlinks") && w.contains("skipped")), "{:?}", report.warnings);
    assert_eq!(wb.sheets[0].zoom, 100);
}

/// Obj (a comment object), TxO with its text, then the Note naming the cell and author.
fn note(row: u16, col: u16, id: u16, author: &str, text: &str, shown: bool) -> Vec<u8> {
    let obj = rec(0x005D, &cat(&[&u16s(&[0x15, 18, 0x19, id, 0]), &[0; 12], &u16s(&[0, 0])]));
    let txo = cat(&[
        &rec(0x01B6, &cat(&[&[0; 10], &(text.len() as u16).to_le_bytes(), &[0; 6]])),
        &rec(0x003C, &cat(&[&[0], text.as_bytes()])),
        &rec(0x003C, &[0; 16]),
    ]);
    let note = rec(0x001C, &cat(&[&u16s(&[row, col, if shown { 2 } else { 0 }, id]), &xlstr(author), &[0]]));
    cat(&[&obj, &txo, &note])
}

#[test]
fn reads_comments_and_keeps_them_in_xlsx() {
    let (wb, _) = read_xls(&book_with(&[], &cat(&[&note(1, 1, 1, "Ann", "Check this", true), &note(2, 0, 2, "Bo", "Later", false)]))).unwrap();
    let c = &wb.sheets[0].comments[&CellRef::new(1, 1)];
    assert_eq!((c.author.as_str(), c.text.as_str(), c.visible), ("Ann", "Check this", true));
    assert_eq!(wb.sheets[0].comments[&CellRef::new(2, 0)].text, "Later");
    let (back, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    assert_eq!(back.sheets[0].comments[&CellRef::new(1, 1)].text, "Check this");
}

#[test]
fn reads_conditional_formats() {
    // CondFmt over A1:A2, then a CF "cell value > 5" with a solid red fill (palette index 10).
    let condfmt = rec(0x01B0, &u16s(&[1, 0, 0, 1, 0, 0, 1, 0, 1, 0, 0]));
    let flags: u32 = (1 << 29) | (1 << 17) | 0x3FF;
    let cf = rec(0x01B1, &cat(&[&[1, 5], &u16s(&[3, 0]), &flags.to_le_bytes(), &u16s(&[0]), &u16s(&[1 << 10, 10 << 7]), &[0x1E, 5, 0]]));
    let (wb, report) = read_xls(&book_with(&[], &cat(&[&condfmt, &cf]))).unwrap();
    let sh = &wb.sheets[0];
    assert_eq!(sh.cond_formats.len(), 1, "{:?}", report.warnings);
    assert_eq!(sh.cond_formats[0].ranges, [RangeRef::parse("A1:A2").unwrap()]);
    let CfRule::CellIs { op, a, b, style } = &sh.cond_formats[0].rule else { panic!("{:?}", sh.cond_formats[0].rule) };
    assert_eq!((*op, a.as_str(), b), (CfOperator::Greater, "5", &None));
    assert_eq!(style.fill.fg, Color::Rgb(0xFF0000));
    assert_eq!(report.warnings.len(), 1, "only the overview: {:?}", report.warnings);
}

/// The same stream encrypted with RC4 and RC4 CryptoAPI, by `craft-xls`'s own encoder: the
/// password opens it, a wrong one or none does not, and the records read from the decrypted
/// stream (panes, links) come through as from a plain file.
#[test]
fn opens_rc4_encrypted_workbooks_with_their_password() {
    let plain = stream_with(&[], &rich_sheet());
    let rc4 = craft_xls::testing::encrypt_rc4(&plain, "secret").unwrap();
    let cryptoapi = craft_xls::testing::encrypt_cryptoapi(&plain, "secret", 128).unwrap();
    for stream in [rc4, cryptoapi] {
        let file = compound("Workbook", &stream);
        assert!(is_encrypted_xls(&file));
        assert!(read_xls(&file).unwrap_err().to_string().contains("password-protected"));
        assert_eq!(decrypt_xls(&file, Some("wrong")), Err(DecryptError::WrongPassword));
        assert_eq!(decrypt_xls(&file, None), Err(DecryptError::WrongPassword));
        let opened = decrypt_xls(&file, Some("secret")).unwrap();
        assert!(!is_encrypted_xls(&opened));
        let (wb, _) = read_xls(&opened).unwrap();
        assert_eq!(wb.sheets[0].value(CellRef::new(0, 0)), Value::Number(7.0));
        assert_view(&wb);
        assert_links_and_protection(&wb);
    }
    assert!(!is_encrypted_xls(&compound("Workbook", &plain)));
}

/// Excel encrypts a workbook protected only against changes with its default password; it
/// opens without asking.
#[test]
fn a_workbook_encrypted_with_the_default_password_opens_without_one() {
    let stream = craft_xls::testing::encrypt_rc4(&stream_with(&[], &rich_sheet()), "VelvetSweatshop").unwrap();
    let (wb, _) = read_xls(&compound("Workbook", &stream)).unwrap();
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 0)), Value::Number(7.0));
    assert_eq!(wb.sheets[0].freeze, Some((2, 1)));
}

/// Some writers put a BIFF8 workbook in a stream named `Book`, as Excel 5.0/95 named it.
#[test]
fn a_biff8_workbook_in_a_book_stream_is_read() {
    let (wb, _) = read_xls(&compound("Book", &stream_with(&[], &[]))).unwrap();
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 0)), Value::Number(7.0));
}

// ------------------------------------------------------------------------------------------
// Excel 5.0/95 (BIFF5)

fn bof5(dt: u16) -> Vec<u8> {
    rec(0x0809, &u16s(&[0x0500, dt, 0x0DBB, 0x07CC]))
}

/// A byte string with an 8-bit count.
fn str8(s: &[u8]) -> Vec<u8> {
    cat(&[&[s.len() as u8], s])
}

/// An Excel 5.0/95 workbook: two fonts, a currency format, cell formats, a visible and a hidden
/// sheet with values of each kind, a formula result, column and row records and a note.
fn biff5_book() -> Vec<u8> {
    let font = |height: u16, weight: u16, name: &[u8]| rec(0x0031, &cat(&[&u16s(&[height, 0x0002, 0x7FFF, weight, 0]), &[1, 0, 0, 0], &str8(name)]));
    // XF: font, format, protection (locked), alignment (centre, wrap), orientation, then a solid
    // yellow fill (icvFore 13) with a thin bottom border, and a medium left border.
    let xf = |ifnt: u16, ifmt: u16, fill: u32, lines: u32| {
        rec(0x00E0, &cat(&[&u16s(&[ifnt, ifmt, 0x0001]), &[0x0A, 0], &fill.to_le_bytes(), &lines.to_le_bytes()]))
    };
    let fill = 13 | (1 << 16) | (1 << 22) | (8 << 25);
    let lines = 2 << 3;
    let label = |r: u16, c: u16, xf: u16, s: &[u8]| rec(0x0204, &cat(&[&u16s(&[r, c, xf, s.len() as u16]), s]));
    let sheet1 = cat(&[
        &bof5(0x0010),
        &rec(0x0055, &u16s(&[12])),
        &rec(0x007D, &u16s(&[1, 2, 30 * 256, 0, 0x0001, 0])),
        &rec(0x0208, &u16s(&[3, 0, 1, 600, 0, 0, 0x0060, 0])),
        &label(0, 0, 16, b"Caf\xe9 \x80"),
        &rec(0x0203, &cat(&[&u16s(&[0, 1, 17]), &1234.5f64.to_le_bytes()])),
        &rec(0x027E, &cat(&[&u16s(&[1, 0, 0]), &((42u32 << 2) | 2).to_le_bytes()])),
        &rec(0x0205, &cat(&[&u16s(&[1, 1, 0]), &[1, 0]])),
        &rec(0x0205, &cat(&[&u16s(&[1, 2, 0]), &[0x07, 1]])),
        &rec(0x0006, &cat(&[&u16s(&[2, 0, 0]), &[0, 0, 0, 0, 0, 0, 0xFF, 0xFF], &[0; 6], &u16s(&[0])])),
        &rec(0x0207, &cat(&[&u16s(&[3]), b"abc"])),
        &rec(0x0006, &cat(&[&u16s(&[2, 1, 0]), &6.0f64.to_le_bytes(), &[0; 6], &u16s(&[0])])),
        &rec(0x001C, &cat(&[&u16s(&[0, 1, 5]), b"Hello"])),
        &rec(0x023E, &u16s(&[0x0002 | 0x0004 | 0x0008 | 0x0010 | 0x0080, 0, 0, 0, 0])),
        &rec(0x0041, &cat(&[&u16s(&[0, 1, 1, 0]), &[2, 0]])),
        &rec(0x0014, &str8(b"&CBudget")),
        &eof(),
    ]);
    let sheet2 = cat(&[&bof5(0x0010), &label(0, 0, 0, b"x"), &eof()]);
    let globals = |p1: u32, p2: u32| {
        cat(&[
            &bof5(0x0005),
            &rec(0x0042, &u16s(&[1252])),
            &font(200, 400, b"Arial"),
            &font(240, 700, b"Times New Roman"),
            &font(200, 400, b"Arial"),
            &font(200, 400, b"Arial"),
            &font(200, 400, b"Courier"),
            &rec(0x041E, &cat(&[&u16s(&[164]), &str8(b"#,##0.00 \"$\"")])),
            &(0..16).map(|_| xf(0, 0, 0, 0)).collect::<Vec<_>>().concat(),
            &xf(1, 0, fill, lines),
            &xf(5, 164, 0, 0),
            &rec(0x0085, &cat(&[&p1.to_le_bytes(), &u16s(&[0]), &str8(b"Budget")])),
            &rec(0x0085, &cat(&[&p2.to_le_bytes(), &u16s(&[1]), &str8(b"Hidden")])),
            &eof(),
        ])
    };
    let len = globals(0, 0).len() as u32;
    let stream = cat(&[&globals(len, len + sheet1.len() as u32), &sheet1, &sheet2]);
    compound("Book", &stream)
}

#[test]
fn reads_excel_5_workbooks() {
    let (wb, report) = read_xls(&biff5_book()).unwrap();
    assert!(report.warnings[0].contains("Excel 5.0/95"), "{:?}", report.warnings);
    assert!(report.warnings.iter().any(|w| w.contains("Formulas")), "{:?}", report.warnings);
    assert_eq!(wb.sheets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Budget", "Hidden"]);
    assert_eq!(wb.sheets[1].visibility, turaexcel_model::Visibility::Hidden);
    let sh = &wb.sheets[0];
    let v = |a1: &str| sh.value(CellRef::parse(a1).unwrap());
    assert_eq!(v("A1"), Value::from("Caf\u{e9} \u{20AC}"));
    assert_eq!(v("B1"), Value::Number(1234.5));
    assert_eq!(v("A2"), Value::Number(42.0));
    assert_eq!(v("B2"), Value::Bool(true));
    assert_eq!(v("C2"), Value::Error(turaexcel_core::CellError::Div0));
    assert_eq!(v("A3"), Value::from("abc"));
    assert_eq!(v("B3"), Value::Number(6.0));
    let st = wb.styles.get(sh.style_id(CellRef::parse("A1").unwrap()));
    assert!(st.font.bold && st.font.italic && st.font.name == "Times New Roman" && st.font.size == 12.0);
    assert_eq!(st.fill, turaexcel_model::Fill::solid(Color::Rgb(0xFFFF00)));
    assert_eq!(st.borders.bottom.style, turaexcel_model::BorderStyle::Thin);
    assert_eq!(st.borders.left.style, turaexcel_model::BorderStyle::Medium);
    assert!(st.align.wrap && st.align.h == turaexcel_model::HAlign::Center);
    let money = wb.styles.get(sh.style_id(CellRef::parse("B1").unwrap()));
    assert_eq!(money.num_fmt.as_str(), "#,##0.00 \"$\"");
    assert_eq!(money.font.name, "Courier", "font index 4 is skipped");
    assert!(sh.cols[&1].hidden && sh.cols[&2].hidden && sh.cols[&1].size > Some(sh.default_col_width));
    assert!(sh.rows[&3].hidden && sh.rows[&3].custom);
    assert_eq!(sh.comments[&CellRef::new(0, 1)].text, "Hello");
    assert_eq!(sh.freeze, Some((1, 0)));
    assert_eq!(sh.print.header, "&CBudget");
    assert_eq!(sh.default_col_width, crate::sizes::base_width_px(12));
    // Saved as .xlsx and read back.
    let (back, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    assert_eq!(back.sheets[0].value(CellRef::parse("A1").unwrap()), v("A1"));
    assert_eq!(back.sheets[0].freeze, Some((1, 0)));
}

#[test]
fn hostile_excel_5_input_never_panics() {
    let good = biff5_book();
    let stream = book_stream(&good);
    for cut in (0..stream.len()).step_by(7) {
        let _ = read_xls(&compound("Book", &stream[..cut]));
    }
    let mut flipped = stream.clone();
    for i in (40..flipped.len()).step_by(13) {
        flipped[i] ^= 0xA5;
    }
    let _ = read_xls(&compound("Book", &flipped));
}

/// The Book stream of a compound file.
fn book_stream(file: &[u8]) -> Vec<u8> {
    let cf = craft_cfb::CompoundFile::open(file).unwrap();
    cf.read_path("Book").unwrap()
}
