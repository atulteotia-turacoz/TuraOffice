//! Live What-If data tables: making them, keeping them whole through edits, moving them with
//! structural edits, and telling when their results are out of date. The calculation is in
//! `turaexcel_calc`. (Adapted from PR #1195.)

use std::collections::HashSet;

use serde_json::{Value as Json, json};
use turaexcel_calc::Key;
use turaexcel_core::{CellRef, RangeRef, Value};
use turaexcel_formula::adjust::{Axis, Edit};
use turaexcel_formula::{Anchor, Expr, RefKind, Reference, SheetSel, print};
use turaexcel_model::{CalcMode, Cell, DataTable, MAX_DATA_TABLE_CELLS, Sheet, TableInput, TableStale, Workbook};

use super::super::{same_content, sheet::map_range};
use super::{EngineError, Result, Session, bad, bool_param, cell_arg, data_table_static, edit, range_arg};

/// Excel's message for an edit of some, not all, of a data table's results.
pub(crate) const TABLE_PART: &str = "Cannot change part of a data table.";
/// Excel's message for an input cell that can't be used.
const BAD_INPUT: &str = "Input cell reference is not valid.";
/// Data tables a message names one by one before it only counts the rest.
const MAX_NAMED: usize = 5;

fn refuse<T>(message: &str) -> Result<T> {
    Err(EngineError::Other(message.into()))
}

pub(super) fn data_table(s: &mut Session, p: &Json) -> Result<Json> {
    const CMD: &str = "data.dataTable";
    if bool_param(p, "static").unwrap_or(false) {
        return data_table_static(s, p);
    }
    let (si, r) = range_arg(s, p, "range", CMD)?;
    let input = |key: &str| -> Result<Option<TableInput>> {
        if p.get(key).and_then(Json::as_str).is_none_or(|t| t.trim().is_empty()) {
            return Ok(None);
        }
        let (isi, c) = cell_arg(s, p, key, CMD)?;
        // A live table substitutes into a cell of its own sheet, outside the table.
        if isi != si || r.contains(c) { refuse(BAD_INPUT) } else { Ok(Some(TableInput::Cell(c))) }
    };
    let table = DataTable::new(r, input("rowInput")?, input("columnInput")?);
    let mode = match (table.row_input, table.col_input) {
        (Some(_), Some(_)) => "twoVariable",
        (Some(_), None) => "row",
        (None, Some(_)) => "column",
        (None, None) => return Err(bad(CMD, "give `rowInput`, `columnInput` or both")),
    };
    let Some(body) = table.body() else {
        return Err(bad(CMD, "the table needs at least two rows and two columns"));
    };
    if body.count() > MAX_DATA_TABLE_CELLS {
        return Err(bad(CMD, format!("the table body is too large ({MAX_DATA_TABLE_CELLS} cells max)")));
    }
    let d = s.doc()?;
    let sh = d.wb.sheet(si).ok_or(EngineError::NoDocument)?;
    if sh.merges.iter().any(|m| !m.is_single() && m.intersects(&body)) {
        return refuse("Cannot change part of a merged cell.");
    }
    if sh.data_tables.iter().any(|t| t.range != r && t.range.intersects(&r)) {
        return refuse(TABLE_PART);
    }
    let formula = format!("{{={}}}", table.formula_text());
    // Outside automatic calculation the edit alone wouldn't calculate the new table.
    let full = d.wb.calc.mode != CalcMode::Automatic;
    edit(s, |cx| {
        let sh = cx.sheet_mut(si)?;
        // Data Table over a table's own range replaces that table.
        sh.data_tables.retain(|t| t.range != r);
        sh.data_tables.push(table);
        // The results replace what the body held.
        for c in body.iter() {
            let style = sh.style_id(c);
            sh.set_cell(c, Cell::styled(Value::Empty, style));
        }
        for c in r.iter() {
            cx.touch(si, c);
        }
        cx.recalc_all = full;
        Ok(())
    })?;
    Ok(json!({"range": body.a1(), "cells": body.count(), "mode": mode, "formula": formula, "static": false}))
}

/// Refuses a sort or Remove Duplicates that would move the results of a data table about: they
/// would end up as values that no longer change. The cells of a PivotTable don't move either.
pub(crate) fn refuse_rearranging(sh: &Sheet, area: RangeRef) -> Result<()> {
    crate::cmd::pivot::refuse_rearranging(sh, area)?;
    if sh.data_tables.iter().any(|t| t.body().is_some_and(|b| b.intersects(&area))) { refuse(TABLE_PART) } else { Ok(()) }
}

/// Refuses an edit that changed what some, not all, of a data table's result cells hold, or that
/// left two tables overlapping. An edit that empties all of a table's results, or enters something
/// in every one of them, removes the table. Tables the edit added, moved or replaced are the
/// command's own; so are all those of a sheet whose rows, columns or cells it shifted, which
/// [`adjust_data_tables`] checked.
pub(crate) fn check_data_tables(old: &Workbook, new: &mut Workbook, changed: &[Key], edits: &[(String, Edit)]) -> Result<()> {
    for si in 0..new.sheets.len() {
        let Some(after) = new.sheets.get(si).filter(|sh| !sh.data_tables.is_empty()) else { continue };
        let Some(before) = old.sheet_index(&after.name).and_then(|i| old.sheets.get(i)) else { continue };
        if std::sync::Arc::ptr_eq(before, after) {
            continue;
        }
        let tables = &after.data_tables;
        if *tables != before.data_tables && tables.iter().enumerate().any(|(i, t)| tables.iter().skip(i + 1).any(|u| u.range.intersects(&t.range))) {
            return refuse(TABLE_PART);
        }
        if edits.iter().any(|(sheet, _)| sheet.eq_ignore_ascii_case(&after.name)) {
            continue;
        }
        let differs: Vec<CellRef> = before.cells.diff(&after.cells).into_iter().filter(|c| !same_content(before.cell(*c), after.cell(*c))).collect();
        if differs.is_empty() {
            continue;
        }
        let mut gone: Vec<RangeRef> = Vec::new();
        for t in tables.iter().filter(|t| before.data_tables.contains(t)) {
            let Some(body) = t.body().filter(|b| differs.iter().any(|c| b.contains(*c))) else { continue };
            if after.cells.iter_range(body).any(|(_, x)| x.has_content()) {
                let written: HashSet<CellRef> = changed.iter().filter(|(s, c)| *s == si && body.contains(*c)).map(|(_, c)| *c).collect();
                if (written.len() as u64) < body.count() {
                    return refuse(TABLE_PART);
                }
            }
            gone.push(t.range);
        }
        if !gone.is_empty()
            && let Some(sh) = new.sheet_mut(si)
        {
            sh.data_tables.retain(|t| !gone.contains(&t.range));
        }
    }
    Ok(())
}

/// Moves the data tables of sheet `target` with a structural edit or a cut on it: their ranges
/// and input cells follow the cells. A table moves whole or is deleted whole; an edit that would
/// cut through one is refused. An input cell that is deleted, or cut to another sheet, leaves
/// `#REF!` results.
pub(crate) fn adjust_data_tables(wb: &mut Workbook, target: &str, e: &Edit) -> Result<()> {
    let Some(si) = wb.sheet_index(target).filter(|&i| wb.sheet(i).is_some_and(|s| !s.data_tables.is_empty())) else { return Ok(()) };
    let mut tables = wb.sheet(si).map(|s| s.data_tables.clone()).unwrap_or_default();
    let mut leaving: Vec<DataTable> = Vec::new();
    let mut failed = None;
    tables.retain_mut(|t| match adjusted(t, e) {
        Ok(Moved::Here(moved)) => {
            *t = moved;
            true
        }
        Ok(Moved::Away(moved)) => {
            leaving.push(moved);
            false
        }
        Ok(Moved::Deleted) => false,
        Err(e) => {
            failed = Some(e);
            true
        }
    });
    if let Some(e) = failed {
        return Err(e);
    }
    if wb.sheet(si).is_some_and(|s| s.data_tables != tables)
        && let Some(sh) = wb.sheet_mut(si)
    {
        sh.data_tables = tables;
    }
    if let Edit::MoveToSheet { to_sheet, .. } = e
        && !leaving.is_empty()
        && let Some(sh) = wb.sheet_index(to_sheet).and_then(|i| wb.sheet_mut(i))
    {
        sh.data_tables.extend(leaving);
    }
    Ok(())
}

enum Moved {
    Here(DataTable),
    /// To the sheet of an [`Edit::MoveToSheet`].
    Away(DataTable),
    Deleted,
}

/// Where `t` is after `e`, or why the edit can't be made.
fn adjusted(t: &DataTable, e: &Edit) -> Result<Moved> {
    let tr = t.range;
    let follow = |i: Option<TableInput>, e: &Edit| {
        i.map(|i| match i.cell().and_then(|c| map_range(RangeRef::cell(c), e)) {
            Some(r) => TableInput::Cell(r.start),
            None => TableInput::Deleted,
        })
    };
    // A cut takes a table only with both its edges and all its results: the results alone would
    // arrive as values that no longer change.
    if let Edit::Move { from, .. } | Edit::MoveToSheet { from, .. } = e
        && t.body().is_some_and(|b| from.intersects(&b))
        && !from.contains_range(&tr)
    {
        return refuse(TABLE_PART);
    }
    let moved = match e {
        Edit::MoveToSheet { from, to_row, to_col, .. } => {
            if from.contains_range(&tr) {
                if !t.input_cells().all(|c| from.contains(c)) {
                    return refuse("A data table can only be moved to another sheet together with its input cells.");
                }
                let there = Edit::Move { from: *from, to_row: *to_row, to_col: *to_col };
                let Some(range) = map_range(tr, &there) else { return refuse(TABLE_PART) };
                let (row_input, col_input) = (follow(t.row_input, &there), follow(t.col_input, &there));
                return Ok(Moved::Away(DataTable { range, row_input, col_input, stale: t.stale }));
            }
            let cut = |i: Option<TableInput>| i.map(|i| if i.cell().is_some_and(|c| from.contains(c)) { TableInput::Deleted } else { i });
            DataTable { range: tr, row_input: cut(t.row_input), col_input: cut(t.col_input), stale: t.stale }
        }
        _ => {
            let Some(range) = map_range(tr, e) else { return Ok(Moved::Deleted) };
            if range.width() != tr.width() || range.height() != tr.height() || shifts_part(tr, e) {
                return refuse(TABLE_PART);
            }
            DataTable { range, row_input: follow(t.row_input, e), col_input: follow(t.col_input, e), stale: t.stale }
        }
    };
    // An input cell moved into the table, or the table moved over it.
    if moved.is_valid() { Ok(Moved::Here(moved)) } else { refuse(BAD_INPUT) }
}

/// Whether Insert or Delete Cells moves some, not all, of the cells of `tr`.
pub(crate) fn shifts_part(tr: RangeRef, e: &Edit) -> bool {
    match *e {
        Edit::InsertCells { axis: Axis::Rows, range: r } | Edit::DeleteCells { axis: Axis::Rows, range: r } => {
            tr.end.row >= r.start.row
                && tr.start.col <= r.end.col
                && tr.end.col >= r.start.col
                && (r.start.col > tr.start.col || r.end.col < tr.end.col)
        }
        Edit::InsertCells { axis: Axis::Cols, range: r } | Edit::DeleteCells { axis: Axis::Cols, range: r } => {
            tr.end.col >= r.start.col
                && tr.start.row <= r.end.row
                && tr.end.row >= r.start.row
                && (r.start.row > tr.start.row || r.end.row < tr.end.row)
        }
        Edit::EmptyRows { range: r, end } => RangeRef::new(r.start, CellRef::new(end, r.end.col)).intersects(&tr),
        _ => false,
    }
}

// ---------------------------------------------------------------- telling what isn't current

/// What keeps a table's results from being what its inputs give now.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Trouble {
    Stale(TableStale),
    InputDeleted,
}

fn trouble(t: &DataTable) -> Option<Trouble> {
    if t.input_deleted() { Some(Trouble::InputDeleted) } else { t.stale.map(Trouble::Stale) }
}

/// `Sheet!A1:B5`, with the sheet's name quoted where a formula would quote it.
fn address(sh: &Sheet, r: RangeRef) -> String {
    let anchor = |c: CellRef| Anchor { row: c.row, col: c.col, row_abs: false, col_abs: false };
    print(&Expr::Ref(Reference { sheet: SheetSel::Named(sh.name.clone()), kind: RefKind::Range(anchor(r.start), anchor(r.end)) }))
}

/// One message for each kind of trouble among `tables`, `(sheet, table)`.
fn messages<'a>(tables: impl Iterator<Item = (&'a Sheet, &'a DataTable)> + Clone) -> Vec<String> {
    let kinds = [
        (Trouble::Stale(TableStale::Waiting), "The results of these data tables are out of date until you press F9 (Calculate Now)"),
        (
            Trouble::Stale(TableStale::TooLarge),
            "These data tables need too much calculation, so their results were not recalculated and may be out of date",
        ),
        (
            Trouble::Stale(TableStale::Unavailable),
            "These data tables depend on a formula that can't be calculated here, so their results were not recalculated and may be out of date",
        ),
        (Trouble::InputDeleted, "These data tables have lost an input cell, so their results are #REF!"),
    ];
    kinds
        .into_iter()
        .filter_map(|(kind, text)| {
            let names: Vec<String> = tables.clone().filter(|(_, t)| trouble(t) == Some(kind)).map(|(sh, t)| address(sh, t.range)).collect();
            let more = names.len().checked_sub(MAX_NAMED).filter(|n| *n > 0).map(|n| format!(" (and {n} more)")).unwrap_or_default();
            (!names.is_empty()).then(|| format!("{text}: {}{more}.", names.iter().take(MAX_NAMED).cloned().collect::<Vec<_>>().join(", ")))
        })
        .collect()
}

fn troubled(wb: &Workbook) -> impl Iterator<Item = (&Sheet, &DataTable)> + Clone {
    wb.sheets.iter().flat_map(|sh| sh.data_tables.iter().map(move |t| (&**sh, t))).filter(|(_, t)| trouble(t).is_some())
}

/// The data tables of `wb` whose results are out of date: one message per reason.
pub(crate) fn out_of_date(wb: &Workbook) -> Vec<String> {
    messages(troubled(wb).filter(|(_, t)| !t.input_deleted()))
}

/// What a command that took the workbook from `old` to `new` should tell: the tables whose
/// results stopped being current. The flag says whether it is worth a message box, not only the
/// command's `warnings`: a person who chose to leave tables for F9 isn't told at each edit.
pub(crate) fn newly_out_of_date(old: &Workbook, new: &Workbook) -> (Vec<String>, bool) {
    let known = |sh: &Sheet, t: &DataTable| {
        let before = old.sheets.iter().find(|b| b.uid.get() == sh.uid.get());
        before.is_some_and(|b| b.data_tables.iter().any(|u| u.range == t.range && trouble(u) == trouble(t)))
    };
    let fresh: Vec<(&Sheet, &DataTable)> = troubled(new).filter(|(sh, t)| !known(sh, t)).collect();
    let shown = fresh.iter().any(|(_, t)| trouble(t) != Some(Trouble::Stale(TableStale::Waiting)));
    (messages(fresh.iter().copied()), shown)
}

/// The notice for pasting a copy of `copied` from `sh`: the results of a data table arrive as
/// values. The flag says whether a whole table was copied, so that a live copy may be expected.
/// (Fill copies them in the same way.)
pub(crate) fn pasted_as_values(sh: &Sheet, copied: RangeRef) -> Option<(String, bool)> {
    let hit = || sh.data_tables.iter().filter(|t| t.body().is_some_and(|b| b.intersects(&copied)));
    hit().next()?;
    let text = "The results of a data table were copied as values, which no longer change. Use Data › What-If Analysis › Data Table to make the copy a data table.";
    Some((text.into(), hit().any(|t| copied.contains_range(&t.range))))
}

#[cfg(test)]
mod tests;
