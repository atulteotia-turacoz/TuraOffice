//! Slicers: on-sheet widgets that filter one column of a table by clicking value tiles.
//!
//! A slicer is a thin front-end over the existing filter machinery: its selection is written as a
//! [`FilterCriterion::Values`] into the sheet's [`AutoFilter`] (over the table's range) and
//! [`super::data::apply_filter`] hides the rows. Creating a slicer (`insert.slicer` /
//! `table.insertSlicer`) selects everything, i.e. applies no filter.

use serde_json::{Value as Json, json};
use turaexcel_core::CellRef;
use turaexcel_model::{Anchor, AnchorMode, AutoFilter, FilterCriterion, Slicer, Workbook};

mod pivot_slicer;

use super::{
    CommandSpec, EngineError, Result, Session, bad, bool_param, cell_param_on, cmd, edit, f64_param, has_doc, str_param, target_sheet, u32_param,
};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "insert.slicer",
            "Slicer",
            ["Insert", "Filters"],
            None,
            "{table?, pivot?: name (a PivotTable's slicer; default when the active cell is in a PivotTable report and not in a table), column?: \"Region\" (a table column or PivotTable field), columns?: 1, at?: \"H2\", width?, height?}",
            has_doc,
            insert_slicer
        ),
        cmd!(
            "table.insertSlicer",
            "Insert Slicer",
            ["Table", "Tools"],
            None,
            "{table?, column?: \"Region\", columns?: 1, at?, width?, height?}",
            has_doc,
            insert_slicer
        ),
        cmd!("slicer.toggle", "Toggle Slicer Value", [], None, "{slicer?: id, value: \"East\", multi?: false}", has_doc, slicer_toggle),
        cmd!("slicer.selectAll", "Clear Slicer Filter", [], None, "{slicer?: id}", has_doc, slicer_select_all),
        cmd!("slicer.clear", "Clear Slicer Filter", [], None, "{slicer?: id}", has_doc, slicer_select_all),
        cmd!("slicer.delete", "Delete Slicer", [], None, "{slicer?: id}", has_doc, slicer_delete),
    ]
}

/// The sheet a slicer's table is on: the slicer's own, or another one a workbook file put the
/// slicer apart from.
fn table_sheet(wb: &Workbook, sheet: usize, table: &str) -> Option<usize> {
    let here = wb.sheet(sheet)?.tables.iter().any(|t| t.name.eq_ignore_ascii_case(table));
    if here { Some(sheet) } else { wb.table(table).map(|(si, _)| si) }
}

/// Distinct, non-blank display values of a table column, in first-seen order. Used to populate a
/// slicer's tiles and to detect "everything selected".
pub fn column_values(wb: &Workbook, sheet: usize, table: &str, column: &str) -> Vec<String> {
    let Some(sh) = table_sheet(wb, sheet, table).and_then(|si| wb.sheet(si)) else { return vec![] };
    let Some(t) = sh.tables.iter().find(|t| t.name.eq_ignore_ascii_case(table)) else { return vec![] };
    let Some(ci) = t.column_index(column) else { return vec![] };
    let Some(dr) = t.data_range() else { return vec![] };
    let col = dr.start.col + ci as u32;
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for row in dr.start.row..=dr.end.row {
        let Some(tile) = super::data::slicer_tile_text(wb, sh, CellRef::new(row, col)) else {
            continue;
        };
        if seen.insert(tile.to_lowercase()) {
            out.push(tile);
        }
    }
    out
}

/// A slicer's tiles as `(value, selected)`, for the UI. `selected` is true for every tile when the
/// slicer has no filter (`selected == None`).
pub fn slicer_items(wb: &Workbook, sheet: usize, sl: &Slicer) -> Vec<(String, bool)> {
    let selected = if sl.pivot.is_some() { pivot_slicer::selected(wb, sheet, sl) } else { sl.selected.clone() };
    slicer_values(wb, sheet, sl)
        .into_iter()
        .map(|v| {
            let on = match &selected {
                None => true,
                Some(set) => set.iter().any(|x| x.trim().to_lowercase() == v.trim().to_lowercase()),
            };
            (v, on)
        })
        .collect()
}

/// A slicer's tiles: its table column's values, or its PivotTable field's items.
pub fn slicer_values(wb: &Workbook, sheet: usize, sl: &Slicer) -> Vec<String> {
    if sl.pivot.is_some() { pivot_slicer::values(wb, sheet, sl) } else { column_values(wb, sheet, &sl.table, &sl.column) }
}

/// Filters a slicer's column by `selected` (`None` shows everything) in its table's filter, and
/// hides the rows. The filter is the sheet AutoFilter while that one is free or on the table's rows,
/// as for the filter buttons; with the AutoFilter on other rows, it is the table's own.
fn filter_column(wb: &mut Workbook, sheet: usize, table: &str, column: &str, selected: Option<Vec<String>>) {
    let Some(sheet) = table_sheet(wb, sheet, table) else { return };
    let Some(sh) = wb.sheet_mut(sheet) else { return };
    let Some(t) = sh.tables.iter_mut().find(|t| t.name.eq_ignore_ascii_case(table)) else { return };
    let Some(ci) = t.column_index(column).map(|c| c as u32) else { return };
    let range = t.range;
    let criterion = selected.map(|values| {
        let identities = values.iter().map(|v| super::data::slicer_identity_token(v)).collect();
        FilterCriterion::Values { values, blanks: false, identities }
    });
    if criterion.is_some() {
        // The criteria are saved with the table only while its filter buttons are on.
        t.filter_button = true;
    }
    if criterion.is_none() && sh.autofilter.is_none() && t.filter.iter().all(|(o, _)| *o != ci) {
        return;
    }
    t.filter.retain(|(o, _)| *o != ci);
    let end = t.data_range().map_or(range.end.row, |d| d.end.row);
    let hosted = sh
        .autofilter
        .as_ref()
        .is_none_or(|af| af.range.start.row == range.start.row && af.range.start.col <= range.start.col && af.range.end.row >= end);
    if hosted {
        let own = if sh.autofilter.is_none() { std::mem::take(&mut t.filter) } else { vec![] };
        // The totals row is no data to filter.
        let rows = turaexcel_core::RangeRef::new(range.start, turaexcel_core::CellRef::new(end, range.end.col));
        let af = sh.autofilter.get_or_insert(AutoFilter { range: rows, criteria: own });
        let off = (range.start.col + ci).saturating_sub(af.range.start.col);
        af.criteria.retain(|(o, _)| *o != off);
        af.criteria.extend(criterion.map(|c| (off, c)));
        super::data::apply_filter(wb, sheet);
    } else {
        t.filter.extend(criterion.map(|c| (ci, c)));
        let criteria = t.filter.clone();
        let range = t.data_range().map_or(range, |d| turaexcel_core::RangeRef::new(range.start, d.end));
        super::data::apply_criteria_range(wb, sheet, range, &criteria);
    }
}

/// Writes the slicer's current selection into its table's filter and re-applies it.
fn reapply_slicer(wb: &mut Workbook, sheet: usize, id: u32) {
    let slicer = wb.sheet(sheet).and_then(|sh| sh.slicers.iter().find(|s| s.id == id)).cloned();
    if let Some(sl) = slicer {
        if sl.pivot.is_some() {
            let selected = sl.selected.clone();
            // The slicer's PivotTable may be gone: then there is nothing left to filter.
            let _ = pivot_slicer::apply(wb, sheet, &sl, selected);
        } else {
            filter_column(wb, sheet, &sl.table, &sl.column, sl.selected);
        }
    }
}

/// The PivotTable a new slicer filters: `pivot` names it, else the active cell is in its report
/// (and in no table).
fn pivot_target(s: &Session, p: &Json) -> Result<Option<(usize, String)>> {
    let d = s.doc()?;
    if let Some(name) = str_param(p, "pivot") {
        let found = d.wb.sheets.iter().enumerate().find_map(|(si, sh)| {
            sh.pivots.iter().find(|pt| pt.name.eq_ignore_ascii_case(name) || pt.id.to_string() == name).map(|pt| (si, pt.name.clone()))
        });
        return found.map(Some).ok_or_else(|| bad("insert.slicer", format!("no PivotTable named `{name}`")));
    }
    if str_param(p, "table").is_some() {
        return Ok(None);
    }
    let at = d.selection.active;
    let si = d.wb.active_sheet();
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    if sh.table_at(at).is_some() {
        return Ok(None);
    }
    Ok(sh.pivots.iter().find(|pt| pt.last_range.is_some_and(|r| r.contains(at))).map(|pt| (si, pt.name.clone())))
}

fn insert_pivot_slicer(s: &mut Session, p: &Json, sheet: usize, pivot: String) -> Result<Json> {
    const C: &str = "insert.slicer";
    let d = s.doc()?;
    let pt = d.wb.sheet(sheet).and_then(|sh| sh.pivots.iter().find(|x| x.name == pivot)).ok_or_else(|| bad(C, "no such PivotTable"))?;
    let src = crate::pivot::read_pivot_source(&d.wb, pt, sheet).map_err(EngineError::Other)?;
    let column = match str_param(p, "column") {
        Some(c) => src.col(c).and_then(|i| src.headers.get(i).cloned()).ok_or_else(|| bad(C, format!("the PivotTable has no field `{c}`")))?,
        None => crate::pivot::item_at(&d.wb, sheet, d.selection.active)
            .map(|(_, f, _)| f)
            .or_else(|| pt.rows.first().or(pt.columns.first()).map(|f| f.source_col.clone()))
            .or_else(|| src.headers.first().cloned())
            .ok_or_else(|| bad(C, "the PivotTable has no fields"))?,
    };
    let selected = pt.filters.iter().find(|f| f.source_col.eq_ignore_ascii_case(&column)).and_then(|f| f.selected.clone());
    let report = pt.last_range.unwrap_or_else(|| turaexcel_core::RangeRef::cell(pt.anchor));
    let id = d.wb.next_object_id();
    let at = cell_param_on(s, p, "at", sheet)?
        .unwrap_or_else(|| CellRef::new(report.start.row, report.end.col.saturating_add(2).min(turaexcel_core::MAX_COLS - 1)));
    let columns = u32_param(p, "columns").unwrap_or(1).clamp(1, 10);
    let width = f64_param(p, "width").unwrap_or(168.0).clamp(60.0, 10000.0) as f32;
    let height = f64_param(p, "height").unwrap_or(200.0).clamp(60.0, 10000.0) as f32;
    let slicer = Slicer {
        id,
        table: String::new(),
        column: column.clone(),
        caption: column,
        anchor: Anchor { cell: at, dx: 4.0, dy: 4.0, width, height, mode: AnchorMode::MoveOnly, file: Default::default() },
        selected,
        columns,
        file: None,
        pivot: Some(pivot),
    };
    edit(s, |cx| {
        cx.sheet_mut(sheet)?.slicers.push(slicer);
        Ok(json!({"slicer": id}))
    })
}

fn insert_slicer(s: &mut Session, p: &Json) -> Result<Json> {
    if let Some((sheet, pivot)) = pivot_target(s, p)? {
        return insert_pivot_slicer(s, p, sheet, pivot);
    }
    // A table named by `table` is found on any sheet, as the other table commands find it, and the slicer goes on that
    // table's sheet. Looked up on the active sheet only, a named table on another sheet gave "Select a cell inside a
    // table first, or pass `table`" although `table` was passed.
    let named = match str_param(p, "table") {
        Some(name) => Some(s.doc()?.wb.table(name).ok_or_else(|| bad("insert.slicer", format!("no table named `{name}`")))?),
        None => None,
    };
    let sheet = match named {
        Some((si, _)) => si,
        None => target_sheet(s, p)?,
    };
    let d = s.doc()?;
    let sh = d.wb.sheet(sheet).ok_or(EngineError::NoDocument)?;
    let t = match named {
        Some((_, ti)) => sh.tables.get(ti),
        None => sh.table_at(d.selection.active),
    }
    .ok_or_else(|| EngineError::Other("Select a cell inside a table first, or pass `table`.".into()))?;
    let column = match str_param(p, "column") {
        Some(c) => t
            .columns
            .iter()
            .find(|tc| tc.name.eq_ignore_ascii_case(c))
            .map(|tc| tc.name.clone())
            .ok_or_else(|| bad("insert.slicer", format!("table has no column `{c}`")))?,
        None => {
            // Default to the active cell's column within the table, else the first column.
            let idx = d.selection.active.col.checked_sub(t.range.start.col).map(|o| o as usize).filter(|o| *o < t.columns.len()).unwrap_or(0);
            t.columns.get(idx).map(|tc| tc.name.clone()).ok_or_else(|| bad("insert.slicer", "the table has no columns"))?
        }
    };
    let table = t.name.clone();
    let at = cell_param_on(s, p, "at", sheet)?
        .unwrap_or_else(|| CellRef::new(t.range.start.row, t.range.end.col.saturating_add(2).min(turaexcel_core::MAX_COLS - 1)));
    let columns = u32_param(p, "columns").unwrap_or(1).clamp(1, 10);
    let width = f64_param(p, "width").unwrap_or(168.0).clamp(60.0, 10000.0) as f32;
    let height = f64_param(p, "height").unwrap_or(200.0).clamp(60.0, 10000.0) as f32;
    let id = d.wb.next_object_id();
    let slicer = Slicer {
        id,
        table,
        column: column.clone(),
        caption: column,
        anchor: Anchor { cell: at, dx: 4.0, dy: 4.0, width, height, mode: AnchorMode::MoveOnly, file: Default::default() },
        selected: None,
        columns,
        file: None,
        pivot: None,
    };
    edit(s, |cx| {
        cx.sheet_mut(sheet)?.slicers.push(slicer);
        Ok(json!({"slicer": id}))
    })
}

/// The target slicer: by `slicer` id, else the last one on the active sheet.
fn find_slicer(s: &Session, p: &Json) -> Result<(usize, u32)> {
    let d = s.doc()?;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    let idx = match u32_param(p, "slicer") {
        Some(id) => sh.slicers.iter().position(|x| x.id == id),
        None => sh.slicers.len().checked_sub(1),
    };
    idx.and_then(|i| sh.slicers.get(i).map(|x| (i, x.id))).ok_or_else(|| bad("slicer", "no slicer on this sheet"))
}

fn slicer_toggle(s: &mut Session, p: &Json) -> Result<Json> {
    let (idx, id) = find_slicer(s, p)?;
    let value = str_param(p, "value").ok_or_else(|| bad("slicer.toggle", "missing `value`"))?.to_string();
    let multi = bool_param(p, "multi").unwrap_or(false);
    let sheet = s.doc()?.wb.active_sheet();
    let (all, current, pivot) = {
        let d = s.doc()?;
        let sl = d.wb.active().and_then(|sh| sh.slicers.get(idx)).ok_or_else(|| bad("slicer.toggle", "no slicer"))?;
        let current = if sl.pivot.is_some() { pivot_slicer::selected(&d.wb, sheet, sl) } else { sl.selected.clone() };
        (slicer_values(&d.wb, sheet, sl), current, sl.pivot.is_some())
    };
    let trimmed_val = value.trim();
    if !all.iter().any(|v| v.trim().to_lowercase() == trimmed_val.to_lowercase()) {
        return Err(bad("slicer.toggle", "value is not in the column"));
    }
    let dedup_tiles = |items: Vec<String>| -> Vec<String> {
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for item in items {
            let t = item.trim();
            if !t.is_empty() && seen.insert(t.to_lowercase()) {
                out.push(t.to_string());
            }
        }
        out
    };
    let normalized_current = current.map(dedup_tiles);
    let new_selected: Option<Vec<String>> = if multi {
        let mut set: Vec<String> = normalized_current.unwrap_or_else(|| all.clone());
        let before = set.len();
        set.retain(|x| x.trim().to_lowercase() != trimmed_val.to_lowercase());
        if set.len() == before {
            set.push(trimmed_val.to_string());
        }
        // Everything selected is the same as no filter.
        if set.len() == all.len() && all.iter().all(|a| set.iter().any(|x| x.trim().to_lowercase() == a.trim().to_lowercase())) {
            None
        } else {
            Some(set)
        }
    } else {
        // Single click: show only this value; clicking the sole selected value clears the filter.
        match &normalized_current {
            Some(set) if set.len() == 1 && set.iter().any(|x| x.trim().to_lowercase() == trimmed_val.to_lowercase()) => None,
            _ => Some(vec![trimmed_val.to_string()]),
        }
    };
    edit(s, |cx| {
        cx.in_pivot = pivot;
        if let Some(sl) = cx.sheet_mut(sheet)?.slicers.get_mut(idx) {
            sl.selected = new_selected;
        }
        reapply_slicer(&mut cx.wb, sheet, id);
        cx.structural = true;
        Ok(Json::Null)
    })
}

fn slicer_select_all(s: &mut Session, p: &Json) -> Result<Json> {
    let (idx, id) = find_slicer(s, p)?;
    let sheet = s.doc()?.wb.active_sheet();
    let pivot = s.doc()?.wb.active().and_then(|sh| sh.slicers.get(idx)).is_some_and(|sl| sl.pivot.is_some());
    edit(s, |cx| {
        cx.in_pivot = pivot;
        if let Some(sl) = cx.sheet_mut(sheet)?.slicers.get_mut(idx) {
            sl.selected = None;
        }
        reapply_slicer(&mut cx.wb, sheet, id);
        cx.structural = true;
        Ok(Json::Null)
    })
}

fn slicer_delete(s: &mut Session, p: &Json) -> Result<Json> {
    let (idx, _) = find_slicer(s, p)?;
    let sheet = s.doc()?.wb.active_sheet();
    edit(s, |cx| {
        cx.in_pivot = true;
        let sh = cx.sheet_mut(sheet)?;
        if idx < sh.slicers.len() {
            let gone = sh.slicers.remove(idx);
            // Its filter goes with it.
            if gone.pivot.is_some() {
                let _ = pivot_slicer::apply(&mut cx.wb, sheet, &gone, None);
            } else {
                filter_column(&mut cx.wb, sheet, &gone.table, &gone.column, None);
            }
        }
        cx.structural = true;
        Ok(Json::Null)
    })
}
