//! Sizes of rows and columns as a worksheet part stores them. What nobody changed is written as it
//! was read; `x14ac:dyDescent` is not written at all. Excel trusts the automatic heights of a sheet
//! whose rows all have it, also ones that are out of date, and works them out again otherwise, from
//! the text and from the rows' marks for thick lines, which therefore have to be right.

use std::collections::BTreeMap;

use craft_xlsx::{Column, Row, SheetFormat};
use turaexcel_core::MAX_ROWS;
use turaexcel_model::{BorderStyle, FileMarks, FileSize, FileSizes, LineInfo, Sheet, StyleId, StyleTable};

use crate::tables::{col_width_to_px, pt_to_px, px_to_col_width, px_to_pt};

/// Widest column, in characters.
const MAX_WIDTH: f64 = 255.0;
/// Highest row, in points.
const MAX_HEIGHT: f64 = 409.5;

/// A column width from a file; one that can't be is the width it is shown with.
pub(crate) fn file_width(w: f64) -> f64 {
    if (0.0..=MAX_WIDTH).contains(&w) { w } else { px_to_col_width(col_width_to_px(w)).min(MAX_WIDTH) }
}

/// A row height from a file, likewise.
pub(crate) fn file_height(h: f64) -> f64 {
    if (0.0..=MAX_HEIGHT).contains(&h) { h } else { px_to_pt(pt_to_px(h)) }
}

/// The default column width that follows from `baseColWidth`.
pub(crate) fn base_width_px(base: u32) -> f32 {
    (((f64::from(base.min(255)) * 7.0 + 5.0) / 8.0).ceil() * 8.0) as f32
}

pub(crate) fn file_sizes(format: Option<&SheetFormat>) -> FileSizes {
    format.map_or_else(FileSizes::default, |f| FileSizes {
        base_col_width: f.base_col_width.map(|b| b.min(255)),
        default_row_height: f.default_row_height.map(file_height),
        custom_height: f.custom_height.unwrap_or(false),
        thick: [f.thick_top, f.thick_bottom].map(|t| t.unwrap_or(false)),
    })
}

/// The `<sheetFormatPr>` of a sheet. `None` when the sheet came without one and still has nothing
/// to say there.
pub(crate) fn sheet_format(sheet: &Sheet) -> Option<SheetFormat> {
    let file = sheet.file_sizes.unwrap_or_default();
    let outline = |lines: &BTreeMap<u32, LineInfo>| lines.values().map(|l| l.outline).max().filter(|l| *l > 0).map(u32::from);
    // The default width is left out where it follows from the rest.
    let follows = sheet.default_col_width == file.base_col_width.map_or(turaexcel_model::DEFAULT_COL_WIDTH, base_width_px);
    let default_col_width = match stated_default_width(sheet) {
        _ if sheet.cols_hidden_by_default => Some(0.0),
        None if follows => None,
        stated => Some(stated.unwrap_or_else(|| px_to_col_width(sheet.default_col_width))),
    };
    // A default height that shows as nothing is not used, but still the file's.
    let height = file.default_row_height.filter(|h| [0.0, sheet.default_row_height].contains(&pt_to_px(*h)));
    let custom_height = match height {
        Some(_) => file.custom_height,
        None => (sheet.default_row_height - turaexcel_model::DEFAULT_ROW_HEIGHT).abs() > 0.01,
    };
    let said = SheetFormat {
        base_col_width: file.base_col_width,
        default_col_width,
        custom_height: custom_height.then_some(true),
        zero_height: sheet.rows_hidden_by_default.then_some(true),
        thick_top: file.thick[0].then_some(true),
        thick_bottom: file.thick[1].then_some(true),
        outline_level_row: outline(&sheet.rows),
        outline_level_col: outline(&sheet.cols),
        ..Default::default()
    };
    if sheet.file_sizes == Some(FileSizes::default()) && said == SheetFormat::default() {
        return None;
    }
    Some(SheetFormat { default_row_height: Some(height.unwrap_or_else(|| px_to_pt(sheet.default_row_height))), ..said })
}

/// The default column width in characters where the file or a command states one.
fn stated_default_width(sheet: &Sheet) -> Option<f64> {
    sheet.xlsx_default_col_width.filter(|w| col_width_to_px(*w) == sheet.default_col_width)
}

/// The width in characters of a column that has none of its own.
fn default_width(sheet: &Sheet) -> f64 {
    stated_default_width(sheet).unwrap_or_else(|| px_to_col_width(sheet.default_col_width))
}

/// `width`, `customWidth` and `bestFit` of a column, with `default` as the width of one without.
fn column_size(info: &LineInfo, default: f64) -> FileSize {
    // A width TuraExcel has for the column, as Excel writes it: one that AutoFit or a number format
    // sized is bestFit too, so it keeps widening when the file is opened again; one set by hand is
    // customWidth only.
    info.file_size.unwrap_or_else(|| {
        let sized = info.size.is_some();
        FileSize { size: Some(info.size.map_or(default, px_to_col_width)), custom: sized, best_fit: sized && !info.custom }
    })
}

/// `ht` and `customHeight` of a row.
pub(crate) fn row_size(info: &LineInfo) -> FileSize {
    info.file_size.unwrap_or_else(|| FileSize { size: info.size.map(px_to_pt), custom: info.size.is_some() && info.custom, best_fit: false })
}

/// Keeps what the file says of a column where the column itself doesn't already tell it.
pub(crate) fn keep_column_size(info: &mut LineInfo, file: FileSize, sheet: &Sheet) {
    if *info == LineInfo::default() || column_size(info, default_width(sheet)) != file {
        info.file_size = Some(file);
    }
}

/// The same of a row.
pub(crate) fn keep_row_size(info: &mut LineInfo, row: &Row) {
    let file = FileSize { size: row.height.map(file_height), custom: row.custom_height, best_fit: false };
    if row_size(info) != file {
        info.file_size = Some(file);
    }
}

/// The `<col>` elements, one for each run of equal columns.
pub(crate) fn columns(sheet: &Sheet, sid: &dyn Fn(StyleId) -> u32) -> Vec<Column> {
    let default = default_width(sheet);
    let mut runs: Vec<(u32, u32, LineInfo)> = Vec::new();
    for (&c, info) in sheet.cols.range(..turaexcel_core::MAX_COLS) {
        match runs.last_mut() {
            Some((_, last, i)) if *last + 1 == c && i == info => *last = c,
            _ => runs.push((c, c, *info)),
        }
    }
    let column = |(first, last, i): (u32, u32, LineInfo)| {
        let FileSize { size: width, custom: custom_width, best_fit } = column_size(&i, default);
        Column {
            first,
            last,
            width,
            custom_width,
            best_fit,
            hidden: i.hidden,
            outline_level: i.outline.min(7),
            collapsed: i.collapsed,
            style: i.style.map(sid),
        }
    };
    runs.into_iter().map(column).collect()
}

const MARKS: [&str; 2] = ["thickTop", "thickBot"];

/// The marks a row has in a file.
pub(crate) fn marks_of(row: &Row) -> [bool; 2] {
    MARKS.map(|mark| row.attrs.iter().any(|(name, value)| name == mark && matches!(value.trim(), "1" | "true" | "on")))
}

pub(crate) fn mark_attrs(marks: [bool; 2]) -> Vec<(String, String)> {
    MARKS.iter().zip(marks).filter(|(_, on)| *on).map(|(mark, _)| (mark.to_string(), "1".to_string())).collect()
}

/// The marks the borders of a sheet ask for, by row. A medium, thick or double line between two
/// rows, from either of them, marks the bottom of the upper one; a thick or double one also the
/// top of the lower one. Lines that only a column's format has are not counted.
pub(crate) fn border_marks(styles: &StyleTable, sheet: &Sheet) -> BTreeMap<u32, [bool; 2]> {
    let weight = |line: BorderStyle| match line {
        BorderStyle::Thick | BorderStyle::Double => 2u8,
        BorderStyle::Medium | BorderStyle::MediumDashed | BorderStyle::MediumDashDot | BorderStyle::MediumDashDotDot | BorderStyle::SlantDashDot => 1,
        _ => 0,
    };
    let lines: std::collections::HashMap<StyleId, [u8; 2]> =
        styles.iter().map(|(id, s)| (id, [&s.borders.top, &s.borders.bottom].map(|b| weight(b.style)))).filter(|(_, w)| *w != [0, 0]).collect();
    let mut marks: BTreeMap<u32, [bool; 2]> = BTreeMap::new();
    if lines.is_empty() {
        return marks;
    }
    let cells = sheet.cells.iter().map(|(c, cell)| (c.row, cell.style));
    let rows = sheet.rows.iter().filter_map(|(r, info)| Some((*r, info.style?)));
    for (row, style) in cells.chain(rows) {
        let Some(&[above, below]) = lines.get(&style) else { continue };
        for (line, weight) in [(Some(row), above), (row.checked_add(1), below)] {
            // `line` is the row under the line.
            let Some(lower) = line.filter(|_| weight > 0) else { continue };
            if let Some(upper) = lower.checked_sub(1) {
                marks.entry(upper).or_default()[1] = true;
            }
            if weight == 2 && lower < MAX_ROWS {
                marks.entry(lower).or_default()[0] = true;
            }
        }
    }
    marks
}

/// Keeps the marks of the file that are not the ones its borders ask for.
pub(crate) fn keep_marks(styles: &StyleTable, sheet: &mut Sheet, file: &BTreeMap<u32, [bool; 2]>) {
    let borders = border_marks(styles, sheet);
    let of = |marks: &BTreeMap<u32, [bool; 2]>, row: u32| marks.get(&row).copied().unwrap_or_default();
    for &row in file.keys().chain(borders.keys().filter(|r| !file.contains_key(r))) {
        let marks = FileMarks { file: of(file, row), borders: of(&borders, row) };
        if marks.file != marks.borders {
            sheet.line_entry(true, row).file_marks = Some(marks);
        }
    }
}

/// The marks to write for a row whose borders ask for `borders`.
pub(crate) fn marks_now(info: &LineInfo, borders: [bool; 2]) -> [bool; 2] {
    info.file_marks.filter(|m| m.borders == borders).map_or(borders, |m| m.file)
}
