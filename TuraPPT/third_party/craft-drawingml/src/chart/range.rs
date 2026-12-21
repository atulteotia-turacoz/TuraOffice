//! Worksheet ranges a chart's formulas (`c:f`) name, such as `Sheet1!$B$2:$B$5`, and the block of
//! an embedded workbook a chart's data sits in.

use crate::chart::{Chart, ChartType, SeriesRefs};

/// Most columns and rows of an Excel sheet.
pub const MAX_COLUMNS: u32 = 16_384;
pub const MAX_ROWS: u32 = 1_048_576;

/// A rectangle of cells on one sheet, 0-based and inclusive: (`c0`, `r0`) to (`c1`, `r1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetRange {
    pub sheet: String,
    pub c0: u32,
    pub r0: u32,
    pub c1: u32,
    pub r1: u32,
}

/// Excel's column letters for a 0-based column (`0` → `A`, `26` → `AA`).
pub fn column_name(i: u32) -> String {
    let mut n = u64::from(i) + 1;
    let mut s = Vec::new();
    while n > 0 && s.len() < 4 {
        let r = ((n - 1) % 26) as u8;
        s.push(b'A' + r);
        n = (n - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// A cell reference's column and row (`$B$2`, `B2` → (1, 1)), 0-based.
pub fn parse_cell(s: &str) -> Option<(u32, u32)> {
    let s = s.trim().replace('$', "");
    let split = s.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = s.split_at(split);
    if letters.is_empty() || letters.len() > 3 || !letters.chars().all(|c| c.is_ascii_alphabetic()) || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let col = letters.chars().try_fold(0u32, |a, c| a.checked_mul(26)?.checked_add(u32::from(c.to_ascii_uppercase() as u8 - b'A') + 1))?;
    let row: u32 = digits.parse().ok()?;
    (col >= 1 && col <= MAX_COLUMNS && row >= 1 && row <= MAX_ROWS).then_some((col - 1, row - 1))
}

/// A cell reference with `$` signs (`$B$2`).
pub fn cell_name(c: u32, r: u32) -> String {
    format!("${}${}", column_name(c), u64::from(r) + 1)
}

/// A sheet name as a formula writes it: in single quotes (doubling any in the name) unless it is
/// letters, digits and underscores that don't start with a digit.
pub fn quote_sheet(name: &str) -> String {
    let plain = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_') && !name.starts_with(|c: char| c.is_ascii_digit());
    if plain { name.to_string() } else { format!("'{}'", name.replace('\'', "''")) }
}

impl SheetRange {
    /// `Sheet1!$A$1:$C$5`, `'My data'!$B$2` (a single cell is one corner), `Sheet1!A1:B2`.
    /// `None` for anything else: several areas, whole rows or columns, names, another workbook.
    pub fn parse(f: &str) -> Option<SheetRange> {
        let f = f.trim();
        let (sheet, cells) = f.rsplit_once('!')?;
        let sheet = match sheet.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
            Some(q) => q.replace("''", "'"),
            // Unquoted, a name has no spaces, quotes or separators (`A1,B1` is two areas).
            None if sheet.contains(['!', ',', ' ', '\'', '(', ')']) => return None,
            None => sheet.to_string(),
        };
        if sheet.is_empty() || sheet.contains(['[', ']']) || cells.contains(',') {
            return None;
        }
        let (a, b) = cells.split_once(':').unwrap_or((cells, cells));
        let (c0, r0) = parse_cell(a)?;
        let (c1, r1) = parse_cell(b)?;
        Some(SheetRange { sheet, c0: c0.min(c1), r0: r0.min(r1), c1: c0.max(c1), r1: r0.max(r1) })
    }

    /// The range as a formula: `Sheet1!$A$1:$C$5`, or one cell.
    pub fn formula(&self) -> String {
        let a = cell_name(self.c0, self.r0);
        if (self.c0, self.r0) == (self.c1, self.r1) {
            format!("{}!{a}", quote_sheet(&self.sheet))
        } else {
            format!("{}!{a}:{}", quote_sheet(&self.sheet), cell_name(self.c1, self.r1))
        }
    }

    /// The range without the sheet (`A1:C5`), as a table's `ref` writes it.
    pub fn plain(&self) -> String {
        format!("{}{}:{}{}", column_name(self.c0), u64::from(self.r0) + 1, column_name(self.c1), u64::from(self.r1) + 1)
    }

    pub fn contains(&self, c: u32, r: u32) -> bool {
        (self.c0..=self.c1).contains(&c) && (self.r0..=self.r1).contains(&r)
    }
}

/// The block of the embedded workbook a chart's series come from, when the sheet is laid out the
/// way PowerPoint lays out a new chart's: series names along one row, each series' values in the
/// column under its name, one after the other, and the categories (a scatter chart's X values) in
/// the column left of the first series. The range runs from the corner left of the first name to
/// the last value or category. `None` for any other layout (series in rows, gaps between series,
/// several sheets, values without formulas) and for bubble charts, whose sizes have columns too.
pub fn data_range(c: &Chart) -> Option<SheetRange> {
    if c.kind.is_chartex() || c.kind == ChartType::Bubble || c.series.is_empty() {
        return None;
    }
    let mut out: Option<SheetRange> = None;
    let mut cat: Option<SheetRange> = None;
    for (i, s) in c.series.iter().enumerate() {
        if s.kind == Some(ChartType::Bubble) {
            return None;
        }
        let SeriesRefs { name, categories, values, .. } = &s.refs;
        let name = SheetRange::parse(name.as_deref()?)?;
        let values = SheetRange::parse(values.as_deref()?)?;
        let cats = SheetRange::parse(categories.as_deref()?)?;
        // One name cell over a column of values that starts right under it.
        if (name.c0, name.r0) != (name.c1, name.r1) || values.c0 != values.c1 || values.c0 != name.c0 || values.r0 != name.r0 + 1 {
            return None;
        }
        if cats.c0 != cats.c1 || cats.r0 != values.r0 || name.sheet != values.sheet || cats.sheet != name.sheet {
            return None;
        }
        match &cat {
            None => cat = Some(cats.clone()),
            Some(first) if *first != cats => return None,
            Some(_) => {}
        }
        let corner = cats.c0;
        // Series `i` sits `i + 1` columns right of the categories.
        if u64::from(values.c0) != u64::from(corner) + 1 + i as u64 {
            return None;
        }
        out = Some(match out {
            None => SheetRange { sheet: name.sheet.clone(), c0: corner, r0: name.r0, c1: values.c0, r1: values.r1.max(cats.r1) },
            Some(r) if r.sheet == name.sheet && r.r0 == name.r0 => SheetRange { c1: r.c1.max(values.c0), r1: r.r1.max(values.r1).max(cats.r1), ..r },
            Some(_) => return None,
        });
    }
    out
}

/// The formulas of series `i` in a block whose corner is `corner` with `rows` categories:
/// (name, categories, values).
pub fn series_formulas(corner: &SheetRange, i: usize, rows: usize) -> SeriesRefs {
    let col = u32::try_from(i).ok().and_then(|i| corner.c0.checked_add(1)?.checked_add(i)).unwrap_or(MAX_COLUMNS - 1).min(MAX_COLUMNS - 1);
    let last = u32::try_from(rows).ok().and_then(|n| corner.r0.checked_add(n.max(1))).unwrap_or(MAX_ROWS - 1).min(MAX_ROWS - 1);
    let first = (corner.r0 + 1).min(MAX_ROWS - 1);
    let sheet = corner.sheet.clone();
    let range = |c: u32| SheetRange { sheet: sheet.clone(), c0: c, r0: first, c1: c, r1: last }.formula();
    SeriesRefs {
        name: Some(SheetRange { sheet: sheet.clone(), c0: col, r0: corner.r0, c1: col, r1: corner.r0 }.formula()),
        categories: Some(range(corner.c0)),
        values: Some(range(col)),
        sizes: None,
    }
}
