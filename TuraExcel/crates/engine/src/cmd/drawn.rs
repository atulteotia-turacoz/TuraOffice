//! What objects read from a file need after every edit: their place follows the columns and rows
//! under it, and a shape that shows a cell's text has the text the cell shows now.

use std::sync::Arc;

use turaexcel_core::CellRef;
use turaexcel_model::{Anchor, Shape, Sheet, TextCell, Workbook};

/// After an edit of `before` gave `wb`.
pub(crate) fn settle(before: &Workbook, wb: &mut Workbook) {
    for (si, shared) in wb.sheets.iter_mut().enumerate() {
        if before.sheets.get(si).is_some_and(|was| Arc::ptr_eq(was, shared)) {
            continue;
        }
        let sh: &Sheet = shared;
        let settled = |a: &Anchor| {
            let mut a = *a;
            a.settle(sh).then_some(a)
        };
        let anchors: Vec<Option<Anchor>> = sh.object_anchors().map(settled).collect();
        if anchors.iter().any(Option::is_some) {
            for (a, new) in Arc::make_mut(shared).object_anchors_mut().zip(anchors) {
                if let Some(new) = new {
                    *a = new;
                }
            }
        }
    }
    follow_cells(wb);
}

/// The cell `c` refers to, itself or through a defined name.
fn source(wb: &Workbook, host: usize, c: &TextCell) -> Option<(usize, CellRef)> {
    let target = |host, formula: &str| super::controls::link_target(wb, host, formula);
    target(host, &c.formula).or_else(|| {
        let (_, _, name) = wb.name_reference(host, &c.formula)?;
        let name = name?;
        target(name.scope.unwrap_or(host), &name.formula)
    })
}

fn text_cell(s: &Shape) -> Option<&TextCell> {
    s.file.get()?.cell.as_ref().filter(|c| !c.formula.is_empty())
}

/// Notes what the cells show whose text shapes have, before the workbook is calculated: the text
/// that came with the file stays until the cell shows another.
pub(crate) fn note_cells(wb: &mut Workbook) {
    update(wb, |shown, c| TextCell { seen: c.seen.clone().or(Some(shown)), ..c.clone() });
}

/// Gives shapes the text of their cells where that changed. One that was given a text of its own
/// no longer shows the cell's.
pub(crate) fn follow_cells(wb: &mut Workbook) {
    update(wb, |shown, c| {
        let text = if c.seen.as_ref().is_none_or(|seen| *seen == shown) { c.text.clone() } else { shown.clone() };
        TextCell { formula: c.formula.clone(), seen: Some(shown), text }
    });
}

fn update(wb: &mut Workbook, new: impl Fn(String, &TextCell) -> TextCell) {
    for si in 0..wb.sheets.len() {
        let Some(sh) = wb.sheet(si).filter(|sh| sh.shapes.iter().any(|s| text_cell(s).is_some())) else { continue };
        let now = |(i, s): (usize, &Shape)| {
            let c = text_cell(s)?;
            let new = if s.text != c.text {
                TextCell { formula: String::new(), seen: None, text: s.text.clone() }
            } else {
                // A cell that is gone leaves the text as it was last.
                let (at, cell) = source(wb, si, c)?;
                new(crate::display::shown_text(wb, wb.sheet(at)?, cell), c)
            };
            (new != *c).then_some((i, new))
        };
        let changes: Vec<(usize, TextCell)> = sh.shapes.iter().enumerate().filter_map(now).collect();
        if changes.is_empty() {
            continue;
        }
        let Some(sh) = wb.sheet_mut(si) else { continue };
        for (i, new) in changes {
            let Some(s) = sh.shapes.get_mut(i) else { continue };
            s.text.clone_from(&new.text);
            if let Some(look) = s.file.get_mut() {
                look.cell = Some(new);
            }
        }
    }
}
