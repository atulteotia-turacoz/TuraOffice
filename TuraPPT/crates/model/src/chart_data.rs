//! A chart's data sheet, as Edit Data shows it: row 0 holds the series names, column 0 the
//! categories (a scatter or bubble chart's X values), and the cell at row `r`, column `c` is
//! value `r - 1` of series `c - 1`. Rows and series are inserted and removed here so that each
//! series' values, X values, bubble sizes, point colours, outer category levels, waterfall totals
//! and custom error amounts stay on the row they belong to.

use crate::chart::{Chart, ChartType, Series};

/// Most category rows the sheet grows to (Excel's points per series in a chart).
pub const MAX_SHEET_ROWS: usize = 32_000;
/// Most series the sheet grows to (Excel's series per chart).
pub const MAX_SHEET_SERIES: usize = 255;

/// Why a sheet edit was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetError {
    /// The row or column lies past the sheet's limits, or names nothing to remove.
    OutOfRange,
    /// A value cell got text that is not a number.
    NotANumber(String),
}

impl std::fmt::Display for SheetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SheetError::OutOfRange => f.write_str("no such row or column"),
            SheetError::NotANumber(t) => write!(f, "`{t}` is not a number"),
        }
    }
}

/// A sheet cell's number: blank is no value; `1,234.5` and `12%` read as Excel reads them.
pub fn parse_cell(text: &str) -> Result<Option<f64>, SheetError> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let (body, scale) = match t.strip_suffix('%') {
        Some(b) => (b.trim_end(), 0.01),
        None => (t, 1.0),
    };
    let plain: String = body.chars().filter(|c| *c != ',').collect();
    plain.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| Some(v * scale)).ok_or_else(|| SheetError::NotANumber(t.to_string()))
}

fn pad<T: Clone>(v: &mut Vec<T>, n: usize, fill: T) {
    if v.len() < n {
        v.resize(n, fill);
    }
}

fn insert_at<T>(v: &mut Vec<T>, at: usize, item: T) {
    let at = at.min(v.len());
    v.insert(at, item);
}

fn remove_at<T>(v: &mut Vec<T>, at: usize) {
    if at < v.len() {
        v.remove(at);
    }
}

/// Point indices (colours, totals) after a row is inserted at `at`.
fn shift_up(i: usize, at: usize) -> usize {
    if i >= at { i + 1 } else { i }
}

impl Chart {
    /// Whether column 0 holds X values (scatter and bubble charts) rather than category names.
    pub fn sheet_has_x_values(&self) -> bool {
        matches!(self.kind, ChartType::Scatter | ChartType::Bubble)
    }

    /// The sheet's category rows: the categories, or the longest series when that is longer.
    pub fn sheet_rows(&self) -> usize {
        self.series
            .iter()
            .map(|s| s.values.len().max(s.x_values.len()))
            .chain(std::iter::once(self.categories.len()))
            .chain(self.category_levels.iter().map(Vec::len))
            .max()
            .unwrap_or(0)
    }

    /// The sheet as text, header row first: what Edit Data shows.
    pub fn sheet(&self) -> Vec<Vec<String>> {
        let rows = self.sheet_rows();
        let x = self.sheet_has_x_values();
        let mut out = Vec::with_capacity(rows + 1);
        out.push(std::iter::once(String::new()).chain(self.series.iter().map(|s| s.name.clone())).collect());
        let first_x = self.series.first().map(|s| s.x_values.as_slice()).unwrap_or_default();
        for r in 0..rows {
            let head = if x && !first_x.is_empty() {
                first_x.get(r).copied().flatten().map(|v| v.to_string()).unwrap_or_default()
            } else {
                self.categories.get(r).cloned().unwrap_or_default()
            };
            let values = self.series.iter().map(|s| s.values.get(r).copied().flatten().map(|v| v.to_string()).unwrap_or_default());
            out.push(std::iter::once(head).chain(values).collect());
        }
        out
    }

    /// Inserts an empty category row named `name` before row `at` (past the end appends).
    /// Returns the row's index, or `None` when the sheet is full.
    pub fn insert_category(&mut self, at: usize, name: &str) -> Option<usize> {
        let n = self.sheet_rows();
        if n >= MAX_SHEET_ROWS {
            return None;
        }
        let at = at.min(n);
        let x = self.sheet_has_x_values();
        if !x || !self.categories.is_empty() || !name.is_empty() {
            pad(&mut self.categories, n, String::new());
            insert_at(&mut self.categories, at, name.to_string());
        }
        for level in self.category_levels.iter_mut().filter(|l| !l.is_empty()) {
            pad(level, n, String::new());
            insert_at(level, at, String::new());
        }
        let x_value = if x { crate::chart_data::parse_cell(name).ok().flatten() } else { None };
        for s in &mut self.series {
            pad(&mut s.values, n, None);
            insert_at(&mut s.values, at, None);
            if !s.x_values.is_empty() || x_value.is_some() {
                pad(&mut s.x_values, n, None);
                insert_at(&mut s.x_values, at, x_value);
            }
            if !s.sizes.is_empty() {
                pad(&mut s.sizes, n, None);
                insert_at(&mut s.sizes, at, None);
            }
            for (i, _) in &mut s.point_fills {
                *i = shift_up(*i, at);
            }
            if let Some(e) = &mut s.error_bars {
                for v in [&mut e.plus, &mut e.minus] {
                    if v.len() > at {
                        v.insert(at, None);
                    }
                }
            }
        }
        for t in &mut self.subtotals {
            *t = shift_up(*t, at);
        }
        Some(at)
    }

    /// Removes category row `at` and every series' value on it.
    pub fn remove_category(&mut self, at: usize) -> Result<(), SheetError> {
        if at >= self.sheet_rows() {
            return Err(SheetError::OutOfRange);
        }
        remove_at(&mut self.categories, at);
        for level in &mut self.category_levels {
            remove_at(level, at);
        }
        for s in &mut self.series {
            remove_at(&mut s.values, at);
            remove_at(&mut s.x_values, at);
            remove_at(&mut s.sizes, at);
            s.point_fills.retain(|(i, _)| *i != at);
            for (i, _) in &mut s.point_fills {
                if *i > at {
                    *i -= 1;
                }
            }
            if let Some(e) = &mut s.error_bars {
                remove_at(&mut e.plus, at);
                remove_at(&mut e.minus, at);
            }
        }
        self.subtotals.retain(|t| *t != at);
        for t in &mut self.subtotals {
            if *t > at {
                *t -= 1;
            }
        }
        Ok(())
    }

    /// Inserts an empty series named `name` before series `at` (past the end appends). A
    /// scatter series shares the first series' X values; a combo series takes the type of the
    /// one before it. Returns its index, or `None` when the chart has the most series it can.
    pub fn insert_series(&mut self, at: usize, name: &str) -> Option<usize> {
        if self.series.len() >= MAX_SHEET_SERIES {
            return None;
        }
        let at = at.min(self.series.len());
        let rows = self.sheet_rows();
        let neighbour = at.checked_sub(1).and_then(|i| self.series.get(i)).or_else(|| self.series.first());
        let series = Series {
            name: name.to_string(),
            values: vec![None; rows],
            x_values: if self.sheet_has_x_values() { neighbour.map(|s| s.x_values.clone()).unwrap_or_default() } else { vec![] },
            kind: if self.kind == ChartType::Combo { neighbour.and_then(|s| s.kind) } else { None },
            ..Default::default()
        };
        self.series.insert(at, series);
        if self.series.len() > 1 {
            // One series colours its points; several colour by series, as PowerPoint switches.
            self.vary_colors &= matches!(self.kind, ChartType::Pie | ChartType::Doughnut);
        }
        Some(at)
    }

    /// Removes series `at`.
    pub fn remove_series(&mut self, at: usize) -> Result<(), SheetError> {
        if at >= self.series.len() {
            return Err(SheetError::OutOfRange);
        }
        self.series.remove(at);
        Ok(())
    }

    /// Writes `text` into the sheet cell at `row`, `column` (see the module notes), growing the
    /// sheet to reach it. The corner cell holds nothing and is left alone.
    pub fn set_cell(&mut self, row: usize, column: usize, text: &str) -> Result<(), SheetError> {
        if row > MAX_SHEET_ROWS || column > MAX_SHEET_SERIES {
            return Err(SheetError::OutOfRange);
        }
        if row > 0 && column > 0 {
            // Check first, so a refused value leaves the sheet as it was.
            parse_cell(text)?;
        }
        if row > 0 && column == 0 && self.sheet_has_x_values() && !text.trim().is_empty() {
            parse_cell(text)?;
        }
        while column > self.series.len() {
            let n = self.series.len();
            self.insert_series(n, &format!("Series {}", n + 1)).ok_or(SheetError::OutOfRange)?;
        }
        while row > self.sheet_rows() {
            let n = self.sheet_rows();
            self.insert_category(n, "").ok_or(SheetError::OutOfRange)?;
        }
        match (row, column) {
            (0, 0) => {}
            (0, c) => {
                if let Some(s) = self.series.get_mut(c - 1) {
                    s.name = text.to_string();
                }
            }
            (r, 0) if self.sheet_has_x_values() => {
                let v = parse_cell(text)?;
                for s in &mut self.series {
                    pad(&mut s.x_values, r, None);
                    s.x_values[r - 1] = v;
                }
            }
            (r, 0) => {
                pad(&mut self.categories, r, String::new());
                self.categories[r - 1] = text.to_string();
            }
            (r, c) => {
                let v = parse_cell(text)?;
                if let Some(s) = self.series.get_mut(c - 1) {
                    pad(&mut s.values, r, None);
                    s.values[r - 1] = v;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Fill;

    fn column() -> Chart {
        Chart::sample(ChartType::Column)
    }

    #[test]
    fn the_sheet_reads_names_categories_and_values() {
        let c = column();
        let sheet = c.sheet();
        assert_eq!(sheet[0], ["", "Series 1", "Series 2", "Series 3"]);
        assert_eq!(sheet[1], ["Q1", "4.2", "2.6", "2.1"]);
        assert_eq!(sheet.len(), 5);
    }

    #[test]
    fn cells_rename_series_and_categories_and_set_values() {
        let mut c = column();
        c.set_cell(0, 2, "North").unwrap();
        c.set_cell(1, 0, "Spring").unwrap();
        c.set_cell(2, 1, "1,250.5").unwrap();
        c.set_cell(3, 3, "").unwrap();
        c.set_cell(4, 1, "50%").unwrap();
        assert_eq!(c.series[1].name, "North");
        assert_eq!(c.categories[0], "Spring");
        assert_eq!(c.series[0].values[1], Some(1250.5));
        assert_eq!(c.series[2].values[2], None);
        assert_eq!(c.series[0].values[3], Some(0.5));
        // Text in a value cell is refused and changes nothing.
        let before = c.clone();
        assert_eq!(c.set_cell(1, 1, "lots"), Err(SheetError::NotANumber("lots".into())));
        assert_eq!(c, before);
    }

    #[test]
    fn a_cell_past_the_sheet_grows_it() {
        let mut c = column();
        c.set_cell(6, 5, "9").unwrap();
        assert_eq!(c.series.len(), 5);
        assert_eq!(c.series[4].name, "Series 5");
        assert_eq!(c.sheet_rows(), 6);
        assert_eq!(c.categories.len(), 6);
        assert_eq!(c.series[4].values[5], Some(9.0));
        assert!(c.series.iter().all(|s| s.values.len() == 6));
        assert_eq!(c.set_cell(MAX_SHEET_ROWS + 1, 1, "1"), Err(SheetError::OutOfRange));
    }

    #[test]
    fn rows_carry_their_point_colours_and_totals() {
        let mut c = Chart::sample(ChartType::Waterfall);
        c.subtotals = vec![3];
        c.series[0].point_fills = vec![(1, Fill::None), (3, Fill::None)];
        c.insert_category(1, "New").unwrap();
        assert_eq!(c.categories, ["Q1", "New", "Q2", "Q3", "Q4"]);
        assert_eq!(c.series[0].values[1], None);
        assert_eq!(c.series[0].values[2], Some(2.8));
        assert_eq!(c.subtotals, [4]);
        assert_eq!(c.series[0].point_fills.iter().map(|p| p.0).collect::<Vec<_>>(), [2, 4]);
        c.remove_category(2).unwrap();
        assert_eq!(c.categories, ["Q1", "New", "Q3", "Q4"]);
        assert_eq!(c.series[0].values, [Some(4.2), None, Some(3.6), Some(4.7)]);
        assert_eq!(c.series[0].point_fills.iter().map(|p| p.0).collect::<Vec<_>>(), [3]);
        assert_eq!(c.subtotals, [3]);
        assert_eq!(c.remove_category(9), Err(SheetError::OutOfRange));
    }

    #[test]
    fn series_are_inserted_and_removed_with_their_formatting() {
        let mut c = column();
        c.series[2].fill = Some(Fill::None);
        c.insert_series(1, "New").unwrap();
        assert_eq!(c.series.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Series 1", "New", "Series 2", "Series 3"]);
        assert_eq!(c.series[1].values, [None, None, None, None]);
        c.remove_series(0).unwrap();
        assert_eq!(c.series[2].fill, Some(Fill::None));
        assert_eq!(c.remove_series(3), Err(SheetError::OutOfRange));
    }

    #[test]
    fn scatter_rows_are_x_values() {
        let mut c = Chart::sample(ChartType::Scatter);
        c.set_cell(2, 0, "7.5").unwrap();
        assert!(c.series.iter().all(|s| s.x_values[1] == Some(7.5)));
        assert_eq!(c.sheet()[2][0], "7.5");
        c.insert_series(3, "S4").unwrap();
        assert_eq!(c.series[3].x_values, c.series[0].x_values);
        assert!(c.set_cell(1, 0, "abc").is_err());
    }

    #[test]
    fn hierarchy_levels_follow_their_rows() {
        let mut c = Chart::sample(ChartType::Treemap);
        c.insert_category(0, "Dec").unwrap();
        assert_eq!(c.category_levels[0][0], "");
        assert_eq!(c.category_levels[0][1], "Q1");
        c.remove_category(0).unwrap();
        assert_eq!(c.category_levels[0][0], "Q1");
        assert_eq!(c.category_levels[0].len(), c.categories.len());
    }
}
