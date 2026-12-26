//! Slicers on PivotTables: a slicer's tiles are the items of a PivotTable field, and clicking them
//! sets that field's item filter (`PivotTable::filters`) and refreshes the report. A field that is
//! in no area is filtered too, without becoming a report filter (`PivotTable::slicer_filters`), as
//! in Excel.

use turaexcel_model::{PivotFilter, Slicer, Workbook};

use crate::pivot as pv;

/// The item labels of a PivotTable slicer's field, sorted as the field list shows them.
pub fn values(wb: &Workbook, sheet: usize, sl: &Slicer) -> Vec<String> {
    let Some((si, pi)) = wb.slicer_pivot(sl, sheet) else { return vec![] };
    let Some(pt) = wb.sheet(si).and_then(|s| s.pivots.get(pi)) else { return vec![] };
    let Ok(src) = pv::read_pivot_source(wb, pt, si) else { return vec![] };
    let Some(col) = src.col(&sl.column) else { return vec![] };
    let grouping =
        pt.rows.iter().chain(pt.columns.iter()).find(|f| f.source_col.eq_ignore_ascii_case(&sl.column)).map(pv::Grouping::of).unwrap_or_default();
    pv::distinct_labels(wb, &src, col, grouping, 100_000)
}

/// The items the PivotTable shows of the slicer's field (`None` = all).
pub fn selected(wb: &Workbook, sheet: usize, sl: &Slicer) -> Option<Vec<String>> {
    let (si, pi) = wb.slicer_pivot(sl, sheet)?;
    let pt = wb.sheet(si)?.pivots.get(pi)?;
    pt.filters.iter().find(|f| f.source_col.eq_ignore_ascii_case(&sl.column)).and_then(|f| f.selected.clone())
}

/// Sets the field's item filter to `selected` (`None` = all items) and refreshes the report.
pub fn apply(wb: &mut Workbook, sheet: usize, sl: &Slicer, selected: Option<Vec<String>>) -> Result<(), String> {
    let (si, pi) = wb.slicer_pivot(sl, sheet).ok_or("The slicer's PivotTable is gone.")?;
    let sh = wb.sheet_mut(si).ok_or("The slicer's PivotTable is gone.")?;
    let pt = sh.pivots.get_mut(pi).ok_or("The slicer's PivotTable is gone.")?;
    let field = sl.column.clone();
    let same = |s: &str| s.eq_ignore_ascii_case(&field);
    let on_axis = pt.rows.iter().chain(pt.columns.iter()).any(|f| same(&f.source_col));
    let at = pt.filters.iter().position(|f| same(&f.source_col));
    match (selected, at) {
        (Some(sel), Some(i)) => {
            if let Some(f) = pt.filters.get_mut(i) {
                f.selected = Some(sel);
            }
        }
        (Some(sel), None) => {
            pt.filters.push(PivotFilter { source_col: field.clone(), selected: Some(sel) });
            if !on_axis && !pt.slicer_filters.iter().any(|s| same(s)) {
                pt.slicer_filters.push(field.clone());
            }
        }
        (None, Some(i)) => {
            let slicer_only = pt.slicer_filters.iter().any(|s| same(s));
            if on_axis || slicer_only {
                pt.filters.remove(i);
                pt.slicer_filters.retain(|s| !same(s));
            } else if let Some(f) = pt.filters.get_mut(i) {
                f.selected = None;
            }
        }
        (None, None) => {}
    }
    pv::refresh(wb, si, pi, true).map(|_| ())
}
