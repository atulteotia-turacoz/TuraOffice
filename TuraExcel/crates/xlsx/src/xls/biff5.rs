//! Excel 5.0/95 workbooks (BIFF5 and BIFF7, a `Book` or `Workbook` stream whose BOF says
//! version 0x0500). The records are those of BIFF8 before Unicode: text is in the workbook's
//! code page (Windows-1252 is decoded; another code page is read as Latin-1 with a warning),
//! strings sit in the cells (LABEL, RSTRING) rather than a shared table, fonts, formats and cell
//! formats (XF) have their older layouts, and there are no merged cells.
//!
//! Read: cell values (formulas keep their saved results as values: their tokens are not decoded),
//! number formats, fonts, fills, borders, alignment, protection flags, column widths, row
//! heights, hidden rows, columns and sheets, outline levels, comments, the sheet the workbook
//! opens on, the 1904 date system, and through [`super::extras`] the panes, zoom and page setup.
//! Defined names, charts and pictures are not read, and say so.

use std::collections::HashMap;
use std::sync::Arc;

use turaexcel_core::{CellError, CellRef, DateSystem, Value};
use turaexcel_model::style::Protection;
use turaexcel_model::{
    Alignment, BorderLine, BorderStyle, Borders, Cell, Color, Comment, Fill, Font, HAlign, LineInfo, NumFmt, PatternType, Sheet, Style, StyleId,
    StyleTable, Underline, VAlign, VertAlign, Visibility, Workbook,
};

use super::biff::{self, Cur, Rec};
use super::{extras, invalid};
use crate::tables::{col_width_to_px, pt_to_px};
use crate::{IoError, ReadReport};

/// Stored cells read from one workbook at most.
const MAX_CELLS: usize = 4_000_000;
/// The last BIFF5 row and column.
const LAST_ROW: u32 = 65_535;
const LAST_COL: u32 = 255;

/// Windows-1252's characters for bytes 0x80 to 0x9F (the rest is Latin-1); unassigned bytes
/// keep their Latin-1 control character.
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}',
    '\u{0152}', '\u{8D}', '\u{017D}', '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{9D}', '\u{017E}', '\u{0178}',
];

/// Bytes in Windows-1252.
pub(super) fn decode_1252(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| if (0x80..0xA0).contains(&b) { CP1252_HIGH[usize::from(b - 0x80)] } else { char::from(b) }).collect()
}

/// A BIFF5 Font record, as the model's font.
fn font(c: &mut Cur<'_>, palette: &[u32]) -> Option<Font> {
    let (height, flags, icv, weight, script) = (c.u16()?, c.u16()?, c.u16()?, c.u16()?, c.u16()?);
    let (uls, family, charset) = (c.u8()?, c.u8()?, c.u8()?);
    c.skip(1)?;
    let n = usize::from(c.u8()?);
    let name = decode_1252(c.bytes(n.min(c.remaining()))?);
    let mut f = Font::default();
    if !name.trim().is_empty() {
        f.name = name;
    }
    if height > 0 {
        f.size = f32::from(height) / 20.0;
    }
    f.bold = weight >= 700;
    f.italic = flags & 0x0002 != 0;
    f.strike = flags & 0x0008 != 0;
    f.underline = match uls {
        1 => Underline::Single,
        2 => Underline::Double,
        0x21 => Underline::SingleAccounting,
        0x22 => Underline::DoubleAccounting,
        _ => Underline::None,
    };
    f.vert = match script {
        1 => VertAlign::Superscript,
        2 => VertAlign::Subscript,
        _ => VertAlign::Baseline,
    };
    f.color = icv_color(icv, palette);
    f.family = Some(family);
    f.charset = Some(charset);
    Some(f)
}

/// A palette index as a colour; the automatic and system colours are `Auto`.
fn icv_color(icv: u16, palette: &[u32]) -> Color {
    if icv >= 0x40 {
        return Color::Auto;
    }
    biff::palette_color(icv, palette).map_or(Color::Auto, Color::Rgb)
}

/// A BIFF5 XF record (16 bytes), as a style.
fn xf(data: &[u8], fonts: &[Font], formats: &HashMap<u16, String>, palette: &[u32]) -> Option<Style> {
    let mut c = Cur::new(data);
    let (ifnt, ifmt, prot, align, ori) = (c.u16()?, c.u16()?, c.u16()?, c.u8()?, c.u8()?);
    let (fill, lines) = (c.u32()?, c.u32()?);
    // Font 4 is never written: indexes from 4 on are one more than the font's place.
    let fi = usize::from(if ifnt >= 4 { ifnt - 1 } else { ifnt });
    let code = formats.get(&ifmt).cloned().or_else(|| crate::tables::builtin_format(u32::from(ifmt)).map(str::to_string));
    let color = |bits: u32| icv_color((bits & 0x7F) as u16, palette);
    let side = |style: u32, icv: u32| border_line(style & 7, color(icv));
    Some(Style {
        font: fonts.get(fi).cloned().unwrap_or_default(),
        num_fmt: code.filter(|c| !c.eq_ignore_ascii_case("General")).map(|c| NumFmt::new(&c)).unwrap_or_default(),
        protection: Protection { locked: prot & 1 != 0, hidden: prot & 2 != 0 },
        align: alignment(align, ori),
        borders: Borders {
            bottom: side(fill >> 22, fill >> 25),
            top: side(lines, lines >> 9),
            left: side(lines >> 3, lines >> 16),
            right: side(lines >> 6, lines >> 23),
            ..Borders::default()
        },
        fill: match fill_pattern((fill >> 16) & 0x3F) {
            PatternType::None => Fill::default(),
            PatternType::Solid => Fill::solid(color(fill)),
            p => Fill { pattern: p, fg: color(fill), bg: color(fill >> 7) },
        },
        ..Style::default()
    })
}

fn alignment(align: u8, ori: u8) -> Alignment {
    Alignment {
        h: match align & 7 {
            1 => HAlign::Left,
            2 => HAlign::Center,
            3 => HAlign::Right,
            4 => HAlign::Fill,
            5 => HAlign::Justify,
            6 => HAlign::CenterAcross,
            _ => HAlign::General,
        },
        v: match (align >> 4) & 7 {
            0 => VAlign::Top,
            1 => VAlign::Center,
            3 => VAlign::Justify,
            _ => VAlign::Bottom,
        },
        wrap: align & 0x08 != 0,
        rotation: match ori & 3 {
            1 => 255,
            2 => 90,
            3 => -90,
            _ => 0,
        },
        ..Alignment::default()
    }
}

fn border_line(style: u32, color: Color) -> BorderLine {
    let style = match style {
        1 => BorderStyle::Thin,
        2 => BorderStyle::Medium,
        3 => BorderStyle::Dashed,
        4 => BorderStyle::Dotted,
        5 => BorderStyle::Thick,
        6 => BorderStyle::Double,
        7 => BorderStyle::Hair,
        _ => return BorderLine::default(),
    };
    BorderLine { style, color }
}

fn fill_pattern(fls: u32) -> PatternType {
    use PatternType as P;
    const ORDER: [PatternType; 19] = [
        P::None,
        P::Solid,
        P::Gray50,
        P::Gray75,
        P::Gray25,
        P::DarkHorizontal,
        P::DarkVertical,
        P::DarkDown,
        P::DarkUp,
        P::DarkGrid,
        P::DarkTrellis,
        P::LightHorizontal,
        P::LightVertical,
        P::LightDown,
        P::LightUp,
        P::LightGrid,
        P::LightTrellis,
        P::Gray125,
        P::Gray0625,
    ];
    usize::try_from(fls).ok().and_then(|i| ORDER.get(i)).copied().unwrap_or(P::None)
}

/// The workbook globals of a BIFF5 stream.
#[derive(Default)]
struct Globals {
    fonts: Vec<Font>,
    formats: HashMap<u16, String>,
    xfs: Vec<Vec<u8>>,
    palette: Vec<u32>,
    /// Position, name, visibility, sheet type.
    sheets: Vec<(usize, String, Visibility, u8)>,
    active: Option<usize>,
    date_1904: bool,
    names: bool,
    other_code_page: bool,
    encrypted: bool,
}

fn globals(stream: &[u8]) -> Globals {
    let mut g = Globals::default();
    let recs: Vec<Rec<'_>> = biff::records(stream, 0).skip(1).take_while(|r| r.id != biff::EOF).collect();
    // The palette comes before the fonts that use it in some files, after them in others.
    if let Some(p) = recs.iter().find(|r| r.id == 0x0092) {
        let mut c = Cur::new(p.data);
        let n = usize::from(c.u16().unwrap_or(0));
        g.palette = (0..n.min(56)).map_while(|_| c.bytes(4).map(|b| (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]))).collect();
    }
    for r in &recs {
        let mut c = Cur::new(r.data);
        match r.id {
            0x0031 => g.fonts.extend(font(&mut c, &g.palette)),
            0x041E => {
                if let (Some(i), Some(n)) = (c.u16(), c.u8()) {
                    g.formats.insert(i, decode_1252(c.bytes(usize::from(n).min(c.remaining())).unwrap_or_default()));
                }
            }
            0x00E0 => g.xfs.push(r.data.to_vec()),
            0x0085 => {
                let (pos, flags, n) = (c.u32(), c.u16(), c.u8());
                if let (Some(pos), Some(flags), Some(n)) = (pos.and_then(|p| usize::try_from(p).ok()), flags, n) {
                    let name = decode_1252(c.bytes(usize::from(n).min(c.remaining())).unwrap_or_default());
                    let vis = match flags & 3 {
                        0 => Visibility::Visible,
                        1 => Visibility::Hidden,
                        _ => Visibility::VeryHidden,
                    };
                    g.sheets.push((pos, name, vis, (flags >> 8) as u8));
                }
            }
            0x003D => g.active = c.skip(10).and_then(|()| c.u16()).map(usize::from),
            0x0022 => g.date_1904 = c.u16() == Some(1),
            0x0018 => g.names = true,
            0x0042 => g.other_code_page = !matches!(c.u16(), Some(1252 | 0x8001 | 437)),
            0x002F => g.encrypted = true,
            _ => {}
        }
    }
    g
}

/// Reads an Excel 5.0/95 Workbook stream.
pub(super) fn read(stream: &[u8]) -> Result<(Workbook, ReadReport), IoError> {
    let g = globals(stream);
    if g.encrypted {
        return Err(invalid(super::ENCRYPTED));
    }
    let mut report = ReadReport::default();
    let mut wb = Workbook::new();
    wb.sheets.clear();
    wb.date_system = if g.date_1904 { DateSystem::D1904 } else { DateSystem::D1900 };
    if let Some(f) = g.fonts.first() {
        wb.styles = StyleTable::with_default(Style { font: f.clone(), ..Style::default() });
    }
    let styles: Vec<StyleId> =
        g.xfs.iter().map(|d| xf(d, &g.fonts, &g.formats, &g.palette).map_or(StyleId::DEFAULT, |s| wb.styles.intern(s))).collect();
    let mut cells_left = MAX_CELLS;
    let mut formulas = false;
    let mut skipped = false;
    for (pos, name, vis, kind) in &g.sheets {
        let Some(recs) = biff::substream(stream, *pos).filter(|_| *kind == 0) else {
            skipped = true;
            continue;
        };
        wb.check_sheet_name(name, None).map_err(invalid)?;
        if wb.sheets.iter().any(|s| s.name.eq_ignore_ascii_case(name)) {
            return Err(invalid("That name is already taken. Try a different one."));
        }
        let mut sheet = Sheet::new(name);
        sheet.visibility = *vis;
        let more = extras::sheet(&recs, true);
        if let Some(px) = more.default_col_width().filter(|&px| px > 0.0) {
            sheet.default_col_width = px;
        }
        formulas |= sheet_records(&recs, &styles, &mut sheet, &mut cells_left);
        let mut links = 0;
        more.apply(&mut sheet, &g.palette, &mut links, &mut report);
        wb.sheets.push(Arc::new(sheet));
    }
    if wb.sheets.is_empty() {
        return Err(invalid("the Excel 5.0/95 workbook has no worksheets"));
    }
    let visible = |i: usize| wb.sheets.get(i).is_some_and(|s| s.visibility == Visibility::Visible);
    let active = g.active.filter(|&i| visible(i)).or_else(|| (0..wb.sheets.len()).find(|&i| visible(i))).unwrap_or(0);
    wb.set_active_sheet(active);
    report.warn(OVERVIEW);
    for (on, text) in [
        (formulas, "Formulas in Excel 5.0/95 workbooks are not read: their cells keep the results saved in the file, as values."),
        (g.names, "Defined names in Excel 5.0/95 workbooks were not read."),
        (skipped, "Chart sheets, macro sheets and modules in Excel 5.0/95 workbooks were skipped."),
        (g.other_code_page, "This Excel 5.0/95 workbook uses a code page other than Western European; some characters may be wrong."),
        (cells_left == 0, "The workbook has more than 4,000,000 cells; the rest were not read."),
    ] {
        if on {
            report.warn(text);
        }
    }
    Ok((wb, report))
}

const OVERVIEW: &str = "Imported from an Excel 5.0/95 workbook: values, cell formatting, column widths, row heights, hidden rows, columns and sheets, comments, frozen panes and page setup were read. Saving keeps your changes in a new .xlsx file.";

/// Fills `sheet` from its records. Returns whether it had formulas (kept as their results).
fn sheet_records(recs: &[Rec<'_>], styles: &[StyleId], sheet: &mut Sheet, left: &mut usize) -> bool {
    let style = |xf: u16| styles.get(usize::from(xf)).copied().unwrap_or(StyleId::DEFAULT);
    let mut formulas = false;
    let mut pending_string: Option<CellRef> = None;
    for (i, r) in recs.iter().enumerate() {
        let mut c = Cur::new(r.data);
        if r.id == 0x0207 {
            if let (Some(at), Some(n)) = (pending_string.take(), c.u16()) {
                let text = decode_1252(c.bytes(usize::from(n).min(c.remaining())).unwrap_or_default());
                if let Some(cell) = sheet.cells.get_mut(at) {
                    cell.value = Value::from(text);
                }
            }
            continue;
        }
        pending_string = None;
        match r.id {
            0x0208 => row(&mut c, sheet, &style),
            0x007D => column(&mut c, sheet, &style),
            0x0225 => {
                if let (Some(_), Some(h)) = (c.u16(), c.u16()) {
                    sheet.default_row_height = pt_to_px(f64::from(h) / 20.0);
                }
            }
            0x001C => note(recs, i, sheet),
            0x0006 => {
                formulas = true;
                pending_string = formula(&mut c, sheet, &style, left);
            }
            _ => cells(r, sheet, &style, left),
        }
    }
    formulas
}

/// The value records: NUMBER, RK, MULRK, LABEL, RSTRING, BOOLERR, BLANK, MULBLANK.
fn cells(r: &Rec<'_>, sheet: &mut Sheet, style: &dyn Fn(u16) -> StyleId, left: &mut usize) {
    let mut c = Cur::new(r.data);
    let Some((row, col)) = c.u16().zip(c.u16()) else { return };
    let mut put = |col: u16, xf: u16, value: Value| set(sheet, row, col, style(xf), value, left);
    match r.id {
        0x0203 => {
            if let (Some(xf), Some(n)) = (c.u16(), c.f64()) {
                put(col, xf, Value::number(n));
            }
        }
        0x027E => {
            if let (Some(xf), Some(rk)) = (c.u16(), c.u32()) {
                put(col, xf, Value::number(rk_value(rk)));
            }
        }
        0x00BD => {
            let mut col = col;
            while c.remaining() >= 8 {
                let (Some(xf), Some(rk)) = (c.u16(), c.u32()) else { break };
                put(col, xf, Value::number(rk_value(rk)));
                col = col.saturating_add(1);
            }
        }
        0x0204 | 0x00D6 => {
            if let (Some(xf), Some(n)) = (c.u16(), c.u16()) {
                put(col, xf, Value::from(decode_1252(c.bytes(usize::from(n).min(c.remaining())).unwrap_or_default())));
            }
        }
        0x0205 => {
            if let (Some(xf), Some(v), Some(err)) = (c.u16(), c.u8(), c.u8()) {
                put(col, xf, if err == 1 { error_value(v) } else { Value::Bool(v != 0) });
            }
        }
        0x0201 => {
            if let Some(xf) = c.u16() {
                put(col, xf, Value::Empty);
            }
        }
        0x00BE => {
            let mut col = col;
            while c.remaining() >= 4 {
                let Some(xf) = c.u16() else { break };
                put(col, xf, Value::Empty);
                col = col.saturating_add(1);
            }
        }
        _ => {}
    }
}

fn set(sheet: &mut Sheet, row: u16, col: u16, style: StyleId, value: Value, left: &mut usize) {
    let (row, col) = (u32::from(row), u32::from(col));
    if row > LAST_ROW || col > LAST_COL || *left == 0 || (value == Value::Empty && style == StyleId::DEFAULT) {
        return;
    }
    *left -= 1;
    sheet.cells.set(CellRef::new(row, col), Cell { value, formula: None, style, py: None, rich: None });
}

/// A FORMULA record's saved result. Returns the cell when the result is text, which the next
/// STRING record holds.
fn formula(c: &mut Cur<'_>, sheet: &mut Sheet, style: &dyn Fn(u16) -> StyleId, left: &mut usize) -> Option<CellRef> {
    let (row, col, xf, result) = (c.u16()?, c.u16()?, c.u16()?, c.bytes(8)?);
    let special = result.get(6..8) == Some(&[0xFF, 0xFF]);
    let value = match result.first() {
        Some(0) if special => Value::Empty,
        Some(1) if special => Value::Bool(result.get(2).is_some_and(|&b| b != 0)),
        Some(2) if special => error_value(result.get(2).copied().unwrap_or(0x2A)),
        Some(3) if special => Value::from(""),
        _ if special => Value::Empty,
        _ => Value::number(f64::from_le_bytes(result.try_into().ok()?)),
    };
    let text = special && result.first() == Some(&0);
    set(sheet, row, col, style(xf), value, left);
    // A text result is set by the STRING record, even on a cell with the default format.
    if text && sheet.cells.get(CellRef::new(u32::from(row), u32::from(col))).is_none() && *left > 0 {
        *left -= 1;
        sheet.cells.set(
            CellRef::new(u32::from(row), u32::from(col)),
            Cell { value: Value::from(""), formula: None, style: style(xf), py: None, rich: None },
        );
    }
    text.then(|| CellRef::new(u32::from(row), u32::from(col)))
}

/// An RK number ([MS-XLS] 2.5.217, unchanged since BIFF3).
fn rk_value(rk: u32) -> f64 {
    let n = if rk & 2 != 0 { f64::from((rk as i32) >> 2) } else { f64::from_bits(u64::from(rk & 0xFFFF_FFFC) << 32) };
    if rk & 1 != 0 { n / 100.0 } else { n }
}

fn error_value(code: u8) -> Value {
    Value::Error(match code {
        0x00 => CellError::Null,
        0x07 => CellError::Div0,
        0x0F => CellError::Value,
        0x17 => CellError::Ref,
        0x1D => CellError::Name,
        0x24 => CellError::Num,
        _ => CellError::NA,
    })
}

/// ROW: height in twips (the top bit marks the default height), flags, default format.
fn row(c: &mut Cur<'_>, sheet: &mut Sheet, style: &dyn Fn(u16) -> StyleId) {
    let (Some(r), Some(_), Some(_), Some(height)) = (c.u16(), c.u16(), c.u16(), c.u16()) else { return };
    let (Some(_), Some(flags), Some(xf)) = (c.u32(), c.u16(), c.u16()) else { return };
    let custom = flags & 0x40 != 0;
    let px = pt_to_px(f64::from(height & 0x7FFF) / 20.0);
    let info = LineInfo {
        size: (custom || (px - sheet.default_row_height).abs() > 0.5).then_some(px),
        custom,
        hidden: flags & 0x20 != 0,
        outline: (flags & 7) as u8,
        collapsed: flags & 0x10 != 0,
        style: (flags & 0x80 != 0).then(|| style(xf & 0x0FFF)).filter(|&id| id != StyleId::DEFAULT),
        file_size: None,
        file_marks: None,
    };
    if info != LineInfo::default() {
        sheet.rows.insert(u32::from(r), info);
    }
}

/// COLINFO: a run of columns with one width (1/256 of a character), format and flags.
fn column(c: &mut Cur<'_>, sheet: &mut Sheet, style: &dyn Fn(u16) -> StyleId) {
    let (Some(first), Some(last), Some(width), Some(xf), Some(flags)) = (c.u16(), c.u16(), c.u16(), c.u16(), c.u16()) else { return };
    let px = col_width_to_px(f64::from(width) / 256.0);
    let info = LineInfo {
        size: (px != sheet.default_col_width).then_some(px),
        custom: px != sheet.default_col_width,
        hidden: flags & 1 != 0,
        outline: ((flags >> 8) & 7) as u8,
        collapsed: flags & 0x1000 != 0,
        style: Some(style(xf)).filter(|&id| id != StyleId::DEFAULT),
        file_size: None,
        file_marks: None,
    };
    if info == LineInfo::default() {
        return;
    }
    for col in u32::from(first)..=u32::from(last).min(LAST_COL) {
        sheet.cols.insert(col, info);
    }
}

/// NOTE: a comment's text in this record and the NOTE records after it whose row is 0xFFFF.
fn note(recs: &[Rec<'_>], i: usize, sheet: &mut Sheet) {
    let Some(r) = recs.get(i) else { return };
    let mut c = Cur::new(r.data);
    let (Some(row), Some(col), Some(_)) = (c.u16(), c.u16(), c.u16()) else { return };
    if row == 0xFFFF {
        return;
    }
    let mut text = decode_1252(c.bytes(c.remaining()).unwrap_or_default());
    for more in recs.iter().skip(i + 1).take_while(|m| m.id == 0x001C && m.data.get(..2) == Some(&[0xFF, 0xFF])) {
        text.push_str(&decode_1252(more.data.get(6..).unwrap_or_default()));
    }
    sheet.comments.insert(
        CellRef::new(u32::from(row), u32::from(col)),
        Comment {
            uid: Default::default(),
            author: String::new(),
            text: text.replace('\r', ""),
            replies: vec![],
            other_threads: vec![],
            threaded: false,
            resolved: false,
            visible: false,
            dates: vec![],
            note_box: None,
            preserved_note_text: None,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rk_numbers() {
        assert_eq!(rk_value((42 << 2) | 2), 42.0);
        assert_eq!(rk_value((150 << 2) | 3), 1.5);
        assert_eq!(rk_value(((1.5f64.to_bits() >> 32) as u32) & 0xFFFF_FFFC), 1.5);
        assert_eq!(rk_value(((-7i32 << 2) as u32) | 2), -7.0);
    }

    #[test]
    fn windows_1252_text() {
        assert_eq!(decode_1252(b"\x80 caf\xe9 \x93q\x94"), "\u{20AC} caf\u{e9} \u{201C}q\u{201D}");
    }
}
