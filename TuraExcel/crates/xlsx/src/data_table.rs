//! What-If data tables: `<f t="dataTable" ref="E3:E5" dt2D="0" dtr="0" r1="B2"/>` (ECMA-376
//! Part 1, 18.3.1.40) on the first result cell. `ref` is the results area; the edges are the row
//! above it and the column to its left. With `dt2D`, `r1` is the row input cell and `r2` the
//! column input cell, whatever `dtr` says (Excel sets it on two-variable tables). Otherwise `r1`
//! is the only input, a row input when `dtr` is set. `del1` and `del2` mark a deleted input cell.
//! Every result cell holds its last result as a value. (Adapted from PR #1195.)

use craft_xlsx::{Cell as CraftCell, CellFormula as CraftFormula, CellValue as CraftValue, FormulaKind as CraftFormulaKind};
use turaexcel_core::{CellRef, RangeRef, Value};
use turaexcel_model::{DataTable, Sheet, TableInput};

/// Most What-If data tables read per sheet.
const MAX_DATA_TABLES: usize = 1_000;

/// The table `f`, on the cell `pos`, describes, added to `tables`; or what to warn about.
pub(crate) fn read(f: &CraftFormula, body: Option<RangeRef>, pos: CellRef, tables: &mut Vec<DataTable>) -> Result<(), String> {
    let attr = |k: &str| f.attrs.iter().find(|(name, _)| name == k).map(|(_, v)| v.as_str());
    let flag = |k: &str| matches!(attr(k), Some("1" | "true" | "on"));
    let input =
        |k: &str, deleted: &str| if flag(deleted) { Some(TableInput::Deleted) } else { attr(k).and_then(CellRef::parse).map(TableInput::Cell) };
    let (first, second) = (input("r1", "del1"), input("r2", "del2"));
    let both = flag("dt2D");
    let (row_input, col_input) = match (both, flag("dtr")) {
        (true, _) => (first, second),
        (false, true) => (first, None),
        (false, false) => (None, first),
    };
    let table = body.filter(|b| b.start == pos).and_then(|b| {
        let start = CellRef::new(b.start.row.checked_sub(1)?, b.start.col.checked_sub(1)?);
        Some(DataTable::new(RangeRef::new(start, b.end), row_input, col_input))
    });
    let Some(table) = table.filter(|t| t.is_valid() && (!both || (row_input.is_some() && col_input.is_some()))) else {
        return Err("a what-if data table is damaged; kept its results as values, which no longer change".into());
    };
    if tables.len() >= MAX_DATA_TABLES {
        return Err(format!(
            "a sheet has more than {MAX_DATA_TABLES} what-if data tables; kept the results of the rest as values, which no longer change"
        ));
    }
    if tables.iter().any(|t| t.range.intersects(&table.range)) {
        return Err("what-if data tables overlap; kept the results of the later ones as values, which no longer change".into());
    }
    tables.push(table);
    Ok(())
}

/// The data table of `sheet` whose first result cell is `c`.
pub(crate) fn starting_at(sheet: &Sheet, c: CellRef) -> Option<&DataTable> {
    sheet.data_tables.iter().find(|t| t.is_valid() && t.body().is_some_and(|b| b.start == c))
}

/// Puts the formula of `table` on `cell`, its first result cell, written with its last `result`.
pub(crate) fn write(table: &DataTable, result: &Value, cell: &mut CraftCell) {
    let both = table.row_input.is_some() && table.col_input.is_some();
    let flag = |on: bool| String::from(if on { "1" } else { "0" });
    let mut attrs = vec![("dt2D".to_string(), flag(both)), ("dtr".to_string(), flag(table.row_input.is_some()))];
    for (i, input) in [table.row_input, table.col_input].into_iter().flatten().enumerate() {
        attrs.push(match input {
            TableInput::Cell(c) => (format!("r{}", i + 1), c.a1()),
            TableInput::Deleted => (format!("del{}", i + 1), flag(true)),
        });
    }
    cell.formula = Some(CraftFormula {
        kind: CraftFormulaKind::DataTable,
        text: String::new(),
        shared_index: None,
        range: table.body().map(crate::sheet_write::to_craft_range),
        attrs,
    });
    // A formula's text result is in its own cell, not a shared string.
    if let Value::Text(t) = result {
        cell.value = CraftValue::Text(t.as_ref().into());
    }
}
