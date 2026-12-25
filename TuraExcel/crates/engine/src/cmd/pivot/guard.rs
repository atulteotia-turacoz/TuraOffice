//! Keeping a PivotTable's report whole through edits of the sheet it is on. The report with its
//! filters above moves as one block or goes as one; an edit of a part of it is refused, as in Excel,
//! which doesn't open a file whose PivotTable was cut through.

use std::collections::HashSet;

use turaexcel_calc::Key;
use turaexcel_core::{CellRef, RangeRef};
use turaexcel_formula::adjust::Edit;
use turaexcel_model::{Chart, PivotTable, Sheet, Workbook};

use super::super::{same_content, sheet::map_range, whatif::shifts_part};
use super::{EngineError, Result, other, pv};

const REPORT_PART: &str = "These cells can't be changed this way because they belong to a PivotTable. Select the whole report with its filters to move or delete it, or use the PivotTable commands.";

fn refuse<T>() -> Result<T> {
    Err(EngineError::Other(REPORT_PART.into()))
}

/// Refuses a sort or Remove Duplicates that would move the cells of a report about.
pub(crate) fn refuse_rearranging(sh: &Sheet, area: RangeRef) -> Result<()> {
    if sh.pivots.iter().any(|pt| pt.last_range.is_some_and(|b| b.intersects(&area))) { refuse() } else { Ok(()) }
}

/// Points the PivotCharts of `pivot` on `sheet` to the link `to`, or makes them ordinary charts.
pub(super) fn relink_charts(wb: &mut Workbook, sheet: &str, pivot: &str, to: Option<&str>) {
    let linked = |c: &Chart| c.pivot.as_deref().is_some_and(|l| pv::links_to(l, sheet, pivot));
    for i in 0..wb.sheets.len() {
        // Only a sheet holding such a chart is copied.
        if wb.sheet(i).is_some_and(|sh| sh.charts.iter().any(linked))
            && let Some(sh) = wb.sheet_mut(i)
        {
            sh.charts.iter_mut().filter(|c| linked(c)).for_each(|c| c.pivot = to.map(str::to_string));
        }
    }
}

/// Where a report at `block` is after `e` on its sheet: `None` when the edit takes all of it away.
fn block_after(block: RangeRef, e: &Edit) -> Result<Option<RangeRef>> {
    if let Edit::Move { from, to_row, to_col } = *e {
        return if from.contains_range(&block) { Ok(map_range(block, e)) } else { uncover(block, from, Some((to_row, to_col))) };
    }
    match map_range(block, e) {
        None => Ok(None),
        Some(b) if b.width() != block.width() || b.height() != block.height() || shifts_part(block, e) => refuse(),
        b => Ok(b),
    }
}

/// A report at `block` that stays where it is while the cells `from` are cut, and land at `to`.
fn uncover(block: RangeRef, from: RangeRef, to: Option<(u32, u32)>) -> Result<Option<RangeRef>> {
    let landing = to.map(|(row, col)| {
        let start = CellRef::new(row, col);
        RangeRef::new(start, start.offset_clamped(i64::from(from.height()) - 1, i64::from(from.width()) - 1))
    });
    match landing {
        Some(l) if l.contains_range(&block) => Ok(None),
        Some(l) if l.intersects(&block) => refuse(),
        _ if from.intersects(&block) => refuse(),
        _ => Ok(Some(block)),
    }
}

/// The cell of a report at `to` that `c` is in the same report at `from`.
fn counterpart(c: CellRef, from: RangeRef, to: RangeRef) -> CellRef {
    c.offset_clamped(i64::from(to.start.row) - i64::from(from.start.row), i64::from(to.start.col) - i64::from(from.start.col))
}

/// `pt` with its report, which was at `from`, at `to`.
fn place(pt: &mut PivotTable, from: RangeRef, to: RangeRef) {
    pt.anchor = counterpart(pt.anchor, from, to);
    pt.last_range = Some(to);
}

/// Moves the PivotTables of sheet `target` with a structural edit or a cut on it; one whose whole
/// report is deleted or replaced goes with it.
pub(crate) fn adjust_pivots(wb: &mut Workbook, target: &str, e: &Edit) -> Result<()> {
    let Some(si) = wb.sheet_index(target) else { return Ok(()) };
    if let Edit::MoveToSheet { from, to_sheet, to_row, to_col } = e
        && let Some(to) = wb.sheet_index(to_sheet)
    {
        let there = Edit::Move { from: *from, to_row: *to_row, to_col: *to_col };
        adjust_each(wb, to, &|block| uncover(block, *from, Some((*to_row, *to_col))))?;
        while let Some((pi, block)) = wb.sheet(si).and_then(|sh| {
            let mut blocks = sh.pivots.iter().enumerate().filter_map(|(pi, pt)| Some((pi, pt.last_range?)));
            blocks.find(|(_, block)| from.contains_range(block))
        }) {
            let Some(mut pt) = wb.sheet_mut(si).map(|sh| sh.pivots.remove(pi)) else { break };
            // A source named without its sheet is on the one the report leaves.
            let source = pv::resolve_source(wb, &pt.source, si).ok();
            if let Some((sheet, range)) = source.filter(|s| pv::resolve_source(wb, &pt.source, to).ok() != Some(*s))
                && let Some(sh) = wb.sheet(sheet)
            {
                pt.source = format!("{}!{}", turaexcel_core::addr::quote_sheet(&sh.name), range.a1());
            }
            place(&mut pt, block, map_range(block, &there).unwrap_or(block));
            relink_charts(wb, target, &pt.name, Some(&pv::chart_link(to_sheet, &pt.name)));
            if let Some(sh) = wb.sheet_mut(to) {
                sh.pivots.push(pt);
            }
        }
        return adjust_each(wb, si, &|block| uncover(block, *from, None));
    }
    adjust_each(wb, si, &|block| block_after(block, e))
}

/// Puts the report of every PivotTable on sheet `si` where `after` says.
fn adjust_each(wb: &mut Workbook, si: usize, after: &dyn Fn(RangeRef) -> Result<Option<RangeRef>>) -> Result<()> {
    let Some(sh) = wb.sheet(si).filter(|sh| !sh.pivots.is_empty()) else { return Ok(()) };
    let name = sh.name.clone();
    let mut kept = Vec::new();
    let mut gone = Vec::new();
    for pt in &sh.pivots {
        let mut pt = pt.clone();
        match pt.last_range.map(|block| Ok::<_, EngineError>((block, after(block)?))).transpose()? {
            Some((_, None)) => {
                gone.push(pt.name);
                continue;
            }
            Some((from, Some(to))) => place(&mut pt, from, to),
            // One whose report isn't drawn has only its first cell to move.
            None => {
                if let Ok(Some(cell)) = after(RangeRef::cell(pt.anchor)) {
                    pt.anchor = cell.start;
                }
            }
        }
        kept.push(pt);
    }
    if sh.pivots != kept
        && let Some(sh) = wb.sheet_mut(si)
    {
        sh.pivots = kept;
    }
    gone.iter().for_each(|pivot| relink_charts(wb, &name, pivot, None));
    Ok(())
}

/// Refuses an edit that changed the cells of a part of a report (formats aside), and lets a
/// PivotTable go whose whole report was cleared or written over.
pub(crate) fn check_pivots(old: &Workbook, new: &mut Workbook, changed: &[Key], structural: bool) -> Result<()> {
    for si in 0..new.sheets.len() {
        let Some(after) = new.sheets.get(si).filter(|sh| !sh.pivots.is_empty()) else { continue };
        let Some(before) = old.sheet_index(&after.name).and_then(|i| old.sheets.get(i)) else { continue };
        if std::sync::Arc::ptr_eq(before, after) {
            continue;
        }
        let touched = if structural { None } else { Some(before.cells.diff(&after.cells)) };
        let mut gone = Vec::new();
        for pt in &after.pivots {
            let Some(to) = pt.last_range else { continue };
            let Some(from) = before.pivots.iter().find(|p| p.id == pt.id && p.name == pt.name).and_then(|p| p.last_range) else { continue };
            let mut differs: HashSet<CellRef> = match &touched {
                Some(touched) => touched.iter().copied().filter(|c| to.contains(*c)).collect(),
                None => {
                    let cells = before.cells.iter_range(from).map(|(c, _)| counterpart(c, from, to));
                    cells.chain(after.cells.iter_range(to).map(|(c, _)| c)).collect()
                }
            };
            differs.retain(|c| !same_content(before.cell(counterpart(*c, to, from)), after.cell(*c)));
            if differs.is_empty() {
                continue;
            }
            let written: HashSet<CellRef> = changed.iter().filter(|(s, c)| *s == si && to.contains(*c)).map(|(_, c)| *c).collect();
            let held = before.cells.iter_range(from).filter(|(_, x)| x.has_content());
            if held.map(|(c, _)| counterpart(c, from, to)).any(|c| !differs.contains(&c) && !written.contains(&c)) {
                return refuse();
            }
            gone.push((pt.id, pt.name.clone()));
        }
        if gone.is_empty() {
            continue;
        }
        let name = after.name.clone();
        let sh = new.sheet_mut(si).ok_or_else(|| other("There's no such sheet."))?;
        sh.pivots.retain(|pt| !gone.iter().any(|(id, name)| *id == pt.id && *name == pt.name));
        gone.iter().for_each(|(_, pivot)| relink_charts(new, &name, pivot, None));
    }
    Ok(())
}
