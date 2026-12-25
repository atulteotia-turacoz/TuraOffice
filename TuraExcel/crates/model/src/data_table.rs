//! What-If data tables (`{=TABLE(row_input, column_input)}`).

use serde::{Deserialize, Serialize};
use turaexcel_core::{CellRef, RangeRef};

/// Most result cells of a What-If data table that is calculated.
pub const MAX_DATA_TABLE_CELLS: u64 = 100_000;

/// An input cell of a data table: the cell its edge values are substituted into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TableInput {
    /// On the table's sheet, outside the table.
    Cell(CellRef),
    /// The cell was deleted: every result is `#REF!`.
    Deleted,
}

impl TableInput {
    pub fn cell(self) -> Option<CellRef> {
        match self {
            TableInput::Cell(c) => Some(c),
            TableInput::Deleted => None,
        }
    }

    pub fn text(self) -> String {
        self.cell().map_or_else(|| "#REF!".into(), |c| c.a1())
    }
}

/// Why the results a data table holds may not be what its inputs give now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TableStale {
    /// The calculation mode leaves data tables (or everything) for Calculate Now.
    Waiting,
    /// The table needs more calculation than one recalculation may spend.
    TooLarge,
    /// Its formulas use a saved result of a formula that can't be calculated here.
    Unavailable,
}

/// A What-If data table, a multi-cell formula over its results. The range's top row and left
/// column are its edges: input values along one or both of them, and the formulas along the other
/// (for a two-variable table, one formula in the top-left corner). The rest of the range is the
/// body: each body cell holds, as a plain value, a formula's result with the edge value
/// substituted into the input cell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataTable {
    pub range: RangeRef,
    /// Receives the values across the top row.
    pub row_input: Option<TableInput>,
    /// Receives the values down the left column.
    pub col_input: Option<TableInput>,
    /// Set by the calculation while the results are out of date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale: Option<TableStale>,
}

/// One substitution of a data table: each `(input, value_cell)` input takes the value of
/// `value_cell`, then each `(formula, result)` formula's value is copied into `result`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableTrial {
    pub inputs: Vec<(CellRef, CellRef)>,
    pub outputs: Vec<(CellRef, CellRef)>,
}

impl DataTable {
    pub fn new(range: RangeRef, row_input: Option<TableInput>, col_input: Option<TableInput>) -> DataTable {
        DataTable { range, row_input, col_input, stale: None }
    }

    /// The results area: the range without its top row and left column.
    pub fn body(&self) -> Option<RangeRef> {
        let r = self.range;
        (r.height() >= 2 && r.width() >= 2).then(|| RangeRef::new(CellRef::new(r.start.row + 1, r.start.col + 1), r.end))
    }

    /// The input cells that still exist.
    pub fn input_cells(&self) -> impl Iterator<Item = CellRef> {
        [self.row_input, self.col_input].into_iter().flatten().filter_map(TableInput::cell)
    }

    pub fn input_deleted(&self) -> bool {
        [self.row_input, self.col_input].contains(&Some(TableInput::Deleted))
    }

    /// Whether the table has a body and at least one input cell, none inside its range.
    pub fn is_valid(&self) -> bool {
        self.body().is_some() && (self.row_input.is_some() || self.col_input.is_some()) && self.input_cells().all(|c| !self.range.contains(c))
    }

    /// Whether `c` is on the top row or the left column (the cells the results depend on).
    pub fn is_edge(&self, c: CellRef) -> bool {
        self.range.contains(c) && (c.row == self.range.start.row || c.col == self.range.start.col)
    }

    /// The table's formula: `TABLE(B1,B2)`, with an absent input left blank (`TABLE(,B2)`).
    pub fn formula_text(&self) -> String {
        let text = |i: Option<TableInput>| i.map(TableInput::text).unwrap_or_default();
        format!("TABLE({},{})", text(self.row_input), text(self.col_input))
    }

    /// The edge cells that hold the table's formulas. Every result in their row, column or (two
    /// variables) the whole body depends on them.
    pub fn formulas(&self) -> Option<RangeRef> {
        let body = self.body()?;
        let (r0, c0) = (self.range.start.row, self.range.start.col);
        match (self.row_input, self.col_input) {
            (None, Some(_)) => Some(RangeRef::new(CellRef::new(r0, body.start.col), CellRef::new(r0, body.end.col))),
            (Some(_), None) => Some(RangeRef::new(CellRef::new(body.start.row, c0), CellRef::new(body.end.row, c0))),
            (Some(_), Some(_)) => Some(RangeRef::cell(self.range.start)),
            (None, None) => None,
        }
    }

    /// The substitutions that fill the body, each computed once. Empty for a table that isn't
    /// [valid](Self::is_valid), is past [`MAX_DATA_TABLE_CELLS`] or has lost an input cell.
    pub fn trials(&self) -> Vec<TableTrial> {
        let Some(body) = self.body().filter(|b| self.is_valid() && b.count() <= MAX_DATA_TABLE_CELLS) else { return vec![] };
        let (r0, c0) = (self.range.start.row, self.range.start.col);
        match (self.row_input, self.col_input) {
            // Values down the left column, formulas across the top row.
            (None, Some(TableInput::Cell(ci))) => (body.start.row..=body.end.row)
                .map(|row| TableTrial {
                    inputs: vec![(ci, CellRef::new(row, c0))],
                    outputs: (body.start.col..=body.end.col).map(|col| (CellRef::new(r0, col), CellRef::new(row, col))).collect(),
                })
                .collect(),
            // Values across the top row, formulas down the left column.
            (Some(TableInput::Cell(ri)), None) => (body.start.col..=body.end.col)
                .map(|col| TableTrial {
                    inputs: vec![(ri, CellRef::new(r0, col))],
                    outputs: (body.start.row..=body.end.row).map(|row| (CellRef::new(row, c0), CellRef::new(row, col))).collect(),
                })
                .collect(),
            // One formula in the corner; every body cell is its own substitution.
            (Some(TableInput::Cell(ri)), Some(TableInput::Cell(ci))) => body
                .iter()
                .map(|c| TableTrial {
                    inputs: vec![(ri, CellRef::new(r0, c.col)), (ci, CellRef::new(c.row, c0))],
                    outputs: vec![(self.range.start, c)],
                })
                .collect(),
            _ => vec![],
        }
    }
}
