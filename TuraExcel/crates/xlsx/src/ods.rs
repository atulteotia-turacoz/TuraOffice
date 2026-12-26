//! OpenDocument Spreadsheet (OASIS ODF 1.3) import and export. Cells, merges and sheets are read
//! by `craft-ods`; formulas (OpenFormula), cell and number formats, column widths and row heights
//! are read here from `content.xml` and `styles.xml`. [`write::write_ods`] saves a workbook.

mod formula;
mod styles;
pub mod write;

use std::io::{Cursor, Read};
use std::sync::Arc;

use turaexcel_core::{CellError, CellRef, RangeRef, Value};
use turaexcel_model::{Cell, NumFmt, Sheet, StyleId, Workbook};

use crate::package::MAX_ENTRIES;
use crate::read::SheetNames;
use crate::{IoError, ReadReport};

const MIME: &[u8] = b"application/vnd.oasis.opendocument.spreadsheet";
const MAX_SHEETS: usize = 1024;

/// Reads only the small, exact mimetype entry, including when the ZIP uses compression.
/// Looking at a filename or at arbitrary bytes inside the archive is not sufficient.
pub(crate) fn has_mimetype(bytes: &[u8]) -> bool {
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else { return false };
    if zip.len() > MAX_ENTRIES {
        return false;
    }
    let Ok(mut file) = zip.by_name("mimetype") else { return false };
    if file.size() != MIME.len() as u64 {
        return false;
    }
    let mut value = Vec::new();
    (&mut file).take(MIME.len() as u64 + 1).read_to_end(&mut value).is_ok() && value == MIME
}

/// Imports ODS sheets, typed values, formulas (with their cached results), cell and number formats,
/// merges, column widths and row heights. Charts, images, comments, conditional formats and
/// validation are not imported. Always inspect the returned warnings.
pub fn read_ods(bytes: &[u8]) -> Result<(Workbook, ReadReport), IoError> {
    // The exact mimetype, as `sniff` requires: craft-ods alone accepts some near misses.
    if !has_mimetype(bytes) {
        return Err(IoError::Format("missing or invalid ODS mimetype".into()));
    }
    let book = craft_ods::read(bytes, &craft_ods::Options::default()).map_err(map_error)?;
    if book.sheets.is_empty() {
        return Err(IoError::Format("ODS contains no worksheets".into()));
    }
    if book.sheets.len() > MAX_SHEETS {
        return Err(IoError::TooLarge("ODS contains more than 1024 sheets".into()));
    }

    // `Workbook::new` starts with an empty Sheet1; the ODS tables are the only sheets.
    let mut wb = Workbook::new();
    wb.sheets.clear();
    let mut names = SheetNames::default();
    let mut report = ReadReport::default();
    report.warn("ODS import: charts, images, comments, conditional formats and data validation are not imported.");
    let (ods_styles, lines) = read_styles(bytes, &mut report);
    let mut style_ids: std::collections::HashMap<String, StyleId> = std::collections::HashMap::new();

    let mut warned_rename = false;
    let mut warned_unavailable = false;
    let mut warned_formula = false;

    for (si, src_sheet) in book.sheets.into_iter().enumerate() {
        let mut name = names.unique(src_sheet.name.trim_matches('\''), wb.sheets.len());
        if wb.check_sheet_name(&name, None).is_err() {
            name = wb.next_sheet_name();
            names.insert(&name);
        }
        let mut sheet = Sheet::new(name);
        if !warned_rename && sheet.name != src_sheet.name {
            warned_rename = true;
            report.warn("Some ODS sheet names were shortened or renamed to valid, unique XLSX sheet names.");
        }

        for (coord, src_cell) in src_sheet.cells {
            // A typed value that cannot be read (an unparsable number or date, an error cache,
            // a formula without a result) keeps what the cell showed, else its raw value.
            let Some(value) = src_cell.value().map(map_value) else {
                if !warned_unavailable {
                    warned_unavailable = true;
                    report.warn("Some ODS values or formula caches were unsupported or missing; their displayed text (or raw value) was kept as text. A formula without either is marked [Unavailable ODS formula result].");
                }
                let text = if !src_cell.text.is_empty() {
                    src_cell.text.as_str()
                } else if let Some(raw) = src_cell.raw.as_deref() {
                    raw
                } else if src_cell.formula.is_some() {
                    "[Unavailable ODS formula result]"
                } else {
                    "[Unsupported ODS value]"
                };
                let mut cell = Cell::styled(Value::Text(Arc::from(text)), StyleId::DEFAULT);
                cell.formula = src_cell.formula.as_deref().and_then(formula::from_ods).map(|f| Arc::new(turaexcel_model::Formula::new(&f)));
                sheet.set_cell(CellRef::new(coord.row, coord.col), cell);
                continue;
            };

            let named = src_cell.style.as_deref().and_then(|n| ods_styles.cells.get(n).map(|st| (n, st)));
            let formula = src_cell.formula.as_deref().and_then(|f| {
                let a1 = formula::from_ods(f);
                if a1.is_none() && !warned_formula {
                    warned_formula = true;
                    report.warn("Some ODS formulas could not be read and were replaced by their saved results.");
                }
                a1
            });
            let format = match src_cell.value_type {
                Some(craft_ods::ValueType::Date) => {
                    let with_time = src_cell.raw.as_deref().and_then(craft_ods::date_serial).is_some_and(|(_, time)| time);
                    Some(if with_time { "yyyy-mm-dd hh:mm:ss.000" } else { "yyyy-mm-dd" })
                }
                Some(craft_ods::ValueType::Time) => Some("[h]:mm:ss.000"),
                Some(craft_ods::ValueType::Percentage) => Some("0.00%"),
                Some(craft_ods::ValueType::Currency) => Some("#,##0.00"),
                _ => None,
            };
            let style_id = match named {
                Some((name, st)) => {
                    let base = *style_ids.entry(name.to_string()).or_insert_with(|| wb.styles.intern(st.clone()));
                    match format.filter(|_| st.num_fmt.is_general()) {
                        Some(code) => wb.styles.derive(base, |s| s.num_fmt = NumFmt::new(code)),
                        None => base,
                    }
                }
                None => format.map_or(StyleId::DEFAULT, |code| wb.styles.derive(StyleId::DEFAULT, |s| s.num_fmt = NumFmt::new(code))),
            };

            let target_coord = CellRef::new(coord.row, coord.col);
            let mut cell = Cell::styled(value, style_id);
            cell.formula = formula.map(|f| Arc::new(turaexcel_model::Formula::new(&f)));
            sheet.set_cell(target_coord, cell);
        }
        if let Some(l) = lines.get(si) {
            apply_lines(&mut sheet, l, &ods_styles, &mut style_ids, &mut wb);
        }

        for m in src_sheet.merges {
            let range = RangeRef::new(CellRef::new(m.first.row, m.first.col), CellRef::new(m.last.row, m.last.col));
            sheet.merges.push(range);
        }
        wb.sheets.push(Arc::new(sheet));
    }

    Ok((wb, report))
}

/// Most bytes of `content.xml` or `styles.xml` read for formats (the cells themselves are read
/// by `craft-ods` within its own limits).
const MAX_STYLE_PART: u64 = 256 << 20;

fn part_el(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<crate::xml::El> {
    let file = zip.by_name(name).ok()?;
    if file.size() > MAX_STYLE_PART {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_STYLE_PART).read_to_end(&mut bytes).ok()?;
    crate::xml::parse(&bytes).ok()
}

/// The cell styles and each sheet's columns and rows; none, with a warning, when the parts
/// can't be read (too large for a whole-part read, say).
fn read_styles(bytes: &[u8], report: &mut ReadReport) -> (styles::OdsStyles, Vec<styles::Lines>) {
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else { return Default::default() };
    let Some(content) = part_el(&mut zip, "content.xml") else {
        report.warn("The formats, column widths and row heights of this ODS file could not be read; its values were.");
        return Default::default();
    };
    let common = part_el(&mut zip, "styles.xml");
    let st = styles::OdsStyles::read(common.as_ref(), &content);
    let lines = st.lines(&content);
    (st, lines)
}

fn apply_lines(
    sheet: &mut Sheet,
    l: &styles::Lines,
    st: &styles::OdsStyles,
    ids: &mut std::collections::HashMap<String, StyleId>,
    wb: &mut Workbook,
) {
    for (first, count, width, style) in &l.columns {
        let style = style.as_deref().and_then(|n| {
            let s = st.cells.get(n)?;
            Some(*ids.entry(n.to_string()).or_insert_with(|| wb.styles.intern(s.clone())))
        });
        // A run of thousands of identical columns is the rest of the sheet, which keeps Excel's
        // default width.
        if *count > 1000 {
            continue;
        }
        for col in *first..first.saturating_add(*count) {
            let info = sheet.line_entry(false, col);
            if let Some(w) = width {
                info.size = Some(*w);
                info.custom = true;
            }
            info.style = style.filter(|s| *s != StyleId::DEFAULT);
        }
    }
    for (first, count, height) in &l.rows {
        // Likewise a run of thousands of rows: Excel's default height there.
        if *count > 1000 {
            continue;
        }
        for row in *first..first.saturating_add(*count) {
            let info = sheet.line_entry(true, row);
            info.size = Some(*height);
            info.custom = true;
        }
    }
}

fn map_error(e: craft_ods::Error) -> IoError {
    match e {
        craft_ods::Error::Encrypted => IoError::Format("encrypted ODS files are not supported".into()),
        craft_ods::Error::Xml(msg) => IoError::Xml(format!("ODS: {msg}")),
        craft_ods::Error::TooLarge(msg) => IoError::TooLarge(msg),
        craft_ods::Error::Invalid(msg) => IoError::Format(msg),
        other => IoError::Format(other.to_string()),
    }
}

fn map_value(v: craft_ods::Value) -> Value {
    match v {
        craft_ods::Value::Empty => Value::Empty,
        craft_ods::Value::Number(n) => Value::Number(n),
        craft_ods::Value::Text(s) => Value::Text(s),
        craft_ods::Value::Bool(b) => Value::Bool(b),
        craft_ods::Value::Error(e) => Value::Error(map_cell_error(e)),
    }
}

fn map_cell_error(e: craft_ods::CellError) -> CellError {
    match e {
        craft_ods::CellError::Null => CellError::Null,
        craft_ods::CellError::Div0 => CellError::Div0,
        craft_ods::CellError::Value => CellError::Value,
        craft_ods::CellError::Ref => CellError::Ref,
        craft_ods::CellError::Name => CellError::Name,
        craft_ods::CellError::Num => CellError::Num,
        craft_ods::CellError::NA => CellError::NA,
        craft_ods::CellError::GettingData => CellError::GettingData,
        craft_ods::CellError::Spill => CellError::Spill,
        craft_ods::CellError::Calc => CellError::Calc,
        craft_ods::CellError::Blocked => CellError::Blocked,
        _ => CellError::Value,
    }
}
