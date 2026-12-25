//! What-If data tables (`{=TABLE()}`), calculated after the formulas. Each result is a what-if
//! substitution: an edge value is put into the input cell on a working copy of the workbook, what
//! depends on the cell is recalculated, and the formula on the edge is read. A table that can't be
//! calculated keeps its results and is marked out of date ([`TableStale`]), so they are never
//! presented as current.

use std::sync::Arc;

use turaexcel_core::{CellError, CellRef, RangeRef, Value};
use turaexcel_model::{CalcMode, Cell, DataTable, MAX_DATA_TABLE_CELLS, TableInput, TableStale, TableTrial, Workbook};

use super::graph::{HashMap, HashSet, Key};
use super::{Calc, components};

/// Cells (edges and results) of the tables one refresh looks at. A hostile file can't hang a
/// recalculation: tables past the budget are marked out of date.
const MAX_REFRESH_CELLS: u64 = 2_000_000;

/// Formula evaluations one refresh may spend on data tables, over all tables and passes: each
/// substitution recalculates the formulas that depend on the input cells. A refresh that spends
/// all of it takes some seconds.
const MAX_REFRESH_WORK: u64 = 25_000_000;

/// Most passes of [`Calc::refresh_tables`]: a table whose formulas read another table's results is
/// calculated after it, in the next pass when it comes first.
const MAX_TABLE_PASSES: usize = 64;

/// Most tables calculated one inside another's substitutions. Each level takes stack.
const MAX_TABLE_DEPTH: usize = 8;

/// A data table by its sheet and range.
type TableId = (usize, RangeRef);

/// What a calculation knows about the data tables it runs for.
#[derive(Clone, Debug, Default)]
pub(super) struct TableScope {
    /// Inside a substitution of a table: the tables its formulas read, the only ones to
    /// calculate. Two tables over the same input cell would otherwise calculate each other in
    /// every substitution. `None`: every table.
    only: Option<Arc<HashSet<TableId>>>,
    depth: usize,
    /// Formula evaluations left for this refresh.
    work: u64,
    /// Why a table the substitution reads could not be calculated in it.
    missed: Option<TableStale>,
}

/// What a recalculation changed: cells whose content or value may have changed, and the areas
/// dynamic arrays spilled over before and after it (changed without being formulas).
pub(super) struct Changes {
    cells: HashSet<Key>,
    spills: Vec<(usize, RangeRef)>,
}

impl Changes {
    fn contains(&self, si: usize, c: CellRef) -> bool {
        self.cells.contains(&(si, c)) || self.spills.iter().any(|(s, r)| *s == si && r.contains(c))
    }

    /// Whether a change is on `t`'s top row or left column.
    fn touches(&self, si: usize, t: &DataTable) -> bool {
        let r = t.range;
        let edges = [RangeRef::new(r.start, CellRef::new(r.start.row, r.end.col)), RangeRef::new(r.start, CellRef::new(r.end.row, r.start.col))];
        let cells = if (self.cells.len() as u64) < edges.iter().map(RangeRef::count).sum() {
            self.cells.iter().any(|(s, c)| *s == si && t.is_edge(*c))
        } else {
            edges.iter().any(|e| e.iter().any(|c| self.cells.contains(&(si, c))))
        };
        cells || self.spills.iter().any(|(s, a)| *s == si && edges.iter().any(|e| e.intersects(a)))
    }
}

/// A table a refresh may calculate.
struct Planned {
    si: usize,
    table: DataTable,
    /// Its edge cells depend on its own results, directly or through other tables.
    circular: bool,
    /// The other tables whose results its edges depend on, directly or through other tables.
    needs: Arc<HashSet<TableId>>,
    /// Past the budget: not calculated.
    skipped: bool,
}

fn set_stale(wb: &mut Workbook, (si, range): TableId, stale: Option<TableStale>) {
    let differs = |t: &DataTable| t.range == range && t.stale != stale;
    if wb.sheet(si).is_some_and(|sh| sh.data_tables.iter().any(differs))
        && let Some(sh) = wb.sheet_mut(si)
    {
        sh.data_tables.iter_mut().filter(|t| t.range == range).for_each(|t| t.stale = stale);
    }
}

/// The areas the formulas in `keys` spill over now.
fn spill_areas<'a>(wb: &'a Workbook, keys: impl IntoIterator<Item = &'a Key> + 'a) -> impl Iterator<Item = (usize, RangeRef)> + 'a {
    keys.into_iter().filter_map(|(si, c)| Some((*si, *wb.sheet(*si)?.spill_ranges.get(c)?)))
}

impl Calc {
    /// Whether a calculation of `wb` has data tables to look after.
    fn has_tables(&self, wb: &Workbook) -> bool {
        self.tables.only.as_ref().is_none_or(|only| !only.is_empty()) && wb.sheets.iter().any(|s| !s.data_tables.is_empty())
    }

    /// The tables of `wb` this calculation looks after, in sheet order.
    fn scoped_tables<'a>(&'a self, wb: &'a Workbook) -> impl Iterator<Item = (usize, &'a DataTable)> + 'a {
        wb.sheets
            .iter()
            .enumerate()
            .flat_map(|(si, sh)| sh.data_tables.iter().map(move |t| (si, t)))
            .filter(|(si, t)| t.is_valid() && self.tables.only.as_ref().is_none_or(|only| only.contains(&(*si, t.range))))
    }

    /// Runs an incremental pass over `dirty` after an edit of `changed`, then brings the tables
    /// it reaches up to date, or marks them when the mode leaves them for Calculate Now. `areas`
    /// are those dynamic arrays spilled over before the edit.
    pub(super) fn run_with_tables(&mut self, wb: &mut Workbook, changed: &[Key], dirty: Vec<Key>, mut areas: Vec<(usize, RangeRef)>) {
        if !self.has_tables(wb) {
            self.run_and_resolve(wb, dirty, false, None);
            return;
        }
        areas.extend(spill_areas(wb, &dirty));
        let evaluated = self.run_and_resolve(wb, dirty, false, None);
        areas.extend(self.standing.areas.iter().map(|(k, r)| (k.0, *r)));
        areas.extend(spill_areas(wb, &evaluated));
        let changes = Changes { cells: changed.iter().copied().chain(evaluated).collect(), spills: areas };
        if wb.calc.mode == CalcMode::AutomaticExceptTables {
            self.tables_wait(wb, changes);
        } else {
            self.refresh_tables(wb, Some(changes));
        }
    }

    /// In manual mode, marks the tables that an edit of `changed` would recalculate out of date.
    pub(super) fn tables_wait_for(&self, wb: &mut Workbook, changed: &[Key], cleared: Vec<(usize, RangeRef)>) {
        if self.has_tables(wb) {
            let waits = self.dirty_closure(wb, changed, &cleared);
            self.tables_wait(wb, Changes { cells: changed.iter().copied().chain(waits).collect(), spills: cleared });
        }
    }

    /// Marks the tables that `changes` reaches out of date, for a calculation mode that leaves
    /// them for Calculate Now.
    fn tables_wait(&self, wb: &mut Workbook, mut changes: Changes) {
        let mut waiting: Vec<TableId> =
            self.scoped_tables(wb).filter(|(_, t)| t.stale != Some(TableStale::Waiting)).map(|(si, t)| (si, t.range)).collect();
        loop {
            let (reached, rest): (Vec<TableId>, Vec<TableId>) = waiting.into_iter().partition(|(si, r)| {
                wb.sheet(*si).and_then(|sh| sh.data_tables.iter().find(|t| t.range == *r)).is_some_and(|t| changes.touches(*si, t))
            });
            if reached.is_empty() {
                return;
            }
            for id in &reached {
                set_stale(wb, *id, Some(TableStale::Waiting));
            }
            // What reads their results waits with them.
            let next = self.closure(wb, &[], &reached, false);
            changes = Changes { cells: next.into_iter().collect(), spills: reached };
            waiting = rest;
        }
    }

    /// The tables in this calculation's scope and how they depend on one another. Dependencies
    /// through references only known while evaluating (INDIRECT, OFFSET) aren't followed here;
    /// [`MAX_TABLE_PASSES`] bounds those loops.
    fn table_plan(&mut self, wb: &Workbook) -> Vec<Planned> {
        let mut cells = MAX_REFRESH_CELLS;
        let mut plan: Vec<Planned> = self
            .scoped_tables(wb)
            .map(|(si, t)| {
                let fits = t.body().filter(|b| b.count() <= MAX_DATA_TABLE_CELLS).and_then(|_| cells.checked_sub(t.range.count()));
                cells = fits.unwrap_or(cells);
                Planned { si, table: t.clone(), circular: false, needs: Arc::default(), skipped: fits.is_none() }
            })
            .collect();
        if plan.len() < 2 && !plan.iter().any(|p| self.reads_itself(wb, p)) {
            return plan;
        }
        let mut edges: HashMap<Key, Vec<usize>> = HashMap::default();
        for (i, p) in plan.iter().enumerate().filter(|(_, p)| !p.skipped) {
            let r = p.table.range;
            let left = (r.start.row + 1..=r.end.row).map(|row| CellRef::new(row, r.start.col));
            for c in (r.start.col..=r.end.col).map(|col| CellRef::new(r.start.row, col)).chain(left) {
                edges.entry((p.si, c)).or_default().push(i);
            }
        }
        // feeds[i]: the tables with an edge that depends on table i's results.
        let mut feeds: Vec<Vec<usize>> = vec![Vec::new(); plan.len()];
        for (p, out) in plan.iter_mut().zip(feeds.iter_mut()) {
            let Some(body) = p.table.body().filter(|_| !p.skipped) else { continue };
            let reach = self.closure(wb, &[], &[(p.si, body)], false);
            match self.tables.work.checked_sub(reach.len() as u64) {
                Some(rest) => self.tables.work = rest,
                None => p.skipped = true,
            }
            out.extend(reach.iter().filter_map(|k| edges.get(k)).flatten());
            out.extend(body.iter().filter_map(|c| edges.get(&(p.si, c))).flatten());
            out.sort_unstable();
            out.dedup();
        }
        let (comp, size) = components(&feeds);
        let mut fed_by: Vec<Vec<usize>> = vec![Vec::new(); plan.len()];
        for (i, out) in feeds.iter().enumerate() {
            for j in out {
                if let Some(v) = fed_by.get_mut(*j) {
                    v.push(i);
                }
            }
        }
        let ids: Vec<TableId> = plan.iter().map(|p| (p.si, p.table.range)).collect();
        for (i, p) in plan.iter_mut().enumerate() {
            p.circular = feeds.get(i).is_some_and(|f| f.contains(&i)) || comp.get(i).and_then(|c| size.get(*c)).is_some_and(|n| *n > 1);
            if p.circular || p.skipped {
                continue;
            }
            let mut seen: HashSet<usize> = HashSet::default();
            let mut stack = fed_by.get(i).cloned().unwrap_or_default();
            while let Some(j) = stack.pop() {
                if seen.insert(j) {
                    stack.extend(fed_by.get(j).into_iter().flatten());
                }
            }
            match self.tables.work.checked_sub(seen.len() as u64) {
                Some(rest) => self.tables.work = rest,
                None => p.skipped = true,
            }
            p.needs = Arc::new(seen.iter().filter_map(|j| ids.get(*j)).copied().collect());
        }
        plan
    }

    fn reads_itself(&self, wb: &Workbook, p: &Planned) -> bool {
        let Some(body) = p.table.body().filter(|_| !p.skipped) else { return false };
        self.closure(wb, &[], &[(p.si, body)], false).iter().any(|(s, c)| *s == p.si && p.table.is_edge(*c))
    }

    /// Calculates data tables: all of them (`changes` is `None`), or those with an edge cell in
    /// `changes`. A changed formula, or a changed precedent of one, calculates the whole table
    /// again; a changed input value only its own row, column or cells. Results are written as
    /// values and what reads them is recalculated, tables over other tables' results in later
    /// passes.
    pub(super) fn refresh_tables(&mut self, wb: &mut Workbook, mut changes: Option<Changes>) {
        if !self.has_tables(wb) || changes.as_ref().is_some_and(|ch| !self.scoped_tables(wb).any(|(si, t)| ch.touches(si, t))) {
            return;
        }
        let nested = self.tables.only.is_some();
        if !nested {
            self.tables.work = MAX_REFRESH_WORK;
            self.tables.depth = 0;
        }
        // It keeps counting the workbook's formulas, not those of the last table pass.
        let counted = self.last_recalc_cells;
        let plan = self.table_plan(wb);
        // The formulas that read the last pass's results for certain, not by a reference only known
        // while evaluating: a volatile formula is evaluated in every pass, so a table over one
        // would never settle.
        let mut readers: HashSet<Key> = HashSet::default();
        let limit = plan.len().min(MAX_TABLE_PASSES);
        for pass in 0..=limit {
            let mut written: Vec<Key> = Vec::new();
            let mut areas: Vec<(usize, RangeRef)> = Vec::new();
            for p in &plan {
                let (si, id) = (p.si, (p.si, p.table.range));
                let Some(body) = p.table.body() else { continue };
                let touched = changes.as_ref().is_none_or(|ch| ch.touches(si, &p.table));
                // Whether a table is in a loop can change with an edit of another table's
                // formulas: these are checked whenever a refresh runs.
                let circ = Value::Error(CellError::Circ);
                let was_circular = pass == 0 && !p.skipped && wb.sheet(si).is_some_and(|sh| sh.value(body.start) == circ);
                if !touched && !p.circular && !was_circular {
                    continue;
                }
                if pass == limit {
                    if touched && !p.circular && readers.iter().any(|(s, c)| *s == si && p.table.is_edge(*c)) {
                        self.give_up(wb, id, TableStale::TooLarge, nested);
                    }
                    continue;
                }
                let filled = |v: CellError| body.iter().map(|c| (c, Value::Error(v))).collect::<Vec<_>>();
                let results = if p.skipped {
                    Err(TableStale::TooLarge)
                } else if p.circular {
                    Ok(filled(CellError::Circ))
                } else if p.table.input_deleted() {
                    Ok(filled(CellError::Ref))
                } else {
                    let mut trials = p.table.trials();
                    let current = wb.sheet(si).and_then(|sh| sh.data_tables.iter().find(|t| t.range == id.1)).is_some_and(|t| t.stale.is_none());
                    if let Some(ch) = changes.as_ref().filter(|_| current && !was_circular)
                        && !p.table.formulas().is_some_and(|f| f.iter().any(|c| ch.contains(si, c)))
                    {
                        trials.retain(|t| t.inputs.iter().any(|(_, from)| ch.contains(si, *from)));
                    }
                    self.compute_table(wb, p, &trials)
                };
                let results = match results {
                    Ok(r) => r,
                    Err(why) => {
                        self.give_up(wb, id, why, nested);
                        continue;
                    }
                };
                set_stale(wb, id, None);
                let mut precision = wb.calc.precision_as_displayed.then(crate::DisplayedPrecision::new);
                let before = written.len();
                for (c, v) in results {
                    let v = match &mut precision {
                        Some(p) => p.round_value(wb, si, c, v),
                        None => v,
                    };
                    let Some(sh) = wb.sheet_mut(si) else { continue };
                    if sh.value(c) != v || sh.cell(c).is_some_and(|x| x.formula.is_some() || x.py.is_some()) {
                        let style = sh.style_id(c);
                        sh.set_cell(c, Cell::styled(v, style));
                        written.push((si, c));
                    }
                }
                if written.len() > before {
                    areas.push((si, body));
                }
            }
            if written.is_empty() {
                break;
            }
            readers = self.closure(wb, &written, &[], false).into_iter().chain(written.iter().copied()).collect();
            let dirty = self.closure(wb, &written, &[], true);
            areas.extend(spill_areas(wb, &dirty));
            let seen = self.run(wb, dirty, false, None);
            areas.extend(self.standing.areas.iter().map(|(k, r)| (k.0, *r)));
            areas.extend(spill_areas(wb, &seen));
            changes = Some(Changes { cells: written.into_iter().chain(seen).collect(), spills: areas });
        }
        self.last_recalc_cells = counted;
    }

    /// Leaves a table's results as they are, marked out of date.
    fn give_up(&mut self, wb: &mut Workbook, id: TableId, why: TableStale, nested: bool) {
        set_stale(wb, id, Some(why));
        if nested {
            self.tables.missed = Some(why);
        }
    }

    /// Calculates some of a table's substitutions: `(cell, value)` for each of their result cells,
    /// or why it can't. They all set the same input cells, so they run one after another on a
    /// single working copy of the workbook. Input cells that hold constants, the usual case, leave
    /// the dependency graph as it is, so this calculation's own graph serves them; an input cell
    /// with a formula takes it out of the graph, and then a copy of the calculation is used.
    fn compute_table(&mut self, wb: &Workbook, p: &Planned, trials: &[TableTrial]) -> Result<Vec<(CellRef, Value)>, TableStale> {
        let (si, t) = (p.si, &p.table);
        let Some(sh) = wb.sheet(si).filter(|_| !trials.is_empty()) else { return Ok(Vec::new()) };
        let inputs: Vec<Key> = [t.row_input, t.col_input].into_iter().flatten().filter_map(TableInput::cell).map(|c| (si, c)).collect();
        let reach = self.closure(wb, &inputs, &[], true);
        if !p.needs.is_empty() && self.tables.depth >= MAX_TABLE_DEPTH {
            return Err(TableStale::TooLarge);
        }
        let cost = (trials.len() as u64).saturating_mul(reach.len() as u64 + 1);
        self.tables.work = self.tables.work.checked_sub(cost).ok_or(TableStale::TooLarge)?;
        // A formula that keeps the result its file had (an unavailable workbook or function)
        // gives that one result whatever is substituted.
        let saved: Vec<Key> = reach.iter().filter(|k| self.saved_formulas.contains_key(k)).copied().collect();
        if !saved.is_empty() && self.closure(wb, &saved, &[], false).iter().any(|(s, c)| *s == si && t.formulas().is_some_and(|f| f.contains(*c))) {
            return Err(TableStale::Unavailable);
        }
        let mut work = wb.clone();
        // What-if analysis always recalculates, even in manual mode.
        work.calc.mode = CalcMode::Automatic;
        let has_formula =
            |c: CellRef| sh.cell(c).is_some_and(|x| x.formula.is_some() || x.py.is_some()) || sh.spill_ranges.values().any(|r| r.contains(c));
        let mut copy;
        // A substitution also leaves the graph changed when it first indexes a PivotTable report.
        let calc = if inputs.iter().any(|(_, c)| has_formula(*c)) || Self::unindexed_reports(wb) > 0 {
            copy = self.clone();
            &mut copy
        } else {
            &mut *self
        };
        // The substitutions leave no trace in this calculation's state.
        let saved =
            (calc.rng, std::mem::take(&mut calc.circular), calc.last_recalc_cells, calc.spill_errors.clone(), std::mem::take(&mut calc.standing));
        let scope = TableScope { only: Some(p.needs.clone()), depth: calc.tables.depth + 1, work: calc.tables.work, missed: None };
        let outer = std::mem::replace(&mut calc.tables, scope);
        let mut out = Vec::with_capacity(trials.iter().map(|t| t.outputs.len()).sum());
        for trial in trials {
            for (input, from) in &trial.inputs {
                if let Some(target) = work.sheet_mut(si) {
                    let style = target.style_id(*input);
                    target.set_cell(*input, Cell::styled(sh.value(*from), style));
                }
            }
            calc.cells_changed(&mut work, &inputs);
            if calc.tables.missed.is_some() {
                break;
            }
            let read = |c: CellRef| work.sheet(si).map(|s| s.value(c)).unwrap_or_default();
            out.extend(trial.outputs.iter().map(|(formula, result)| (*result, read(*formula))));
        }
        let TableScope { work: left, missed, .. } = std::mem::replace(&mut calc.tables, outer);
        (calc.rng, calc.circular, calc.last_recalc_cells, calc.spill_errors, calc.standing) = saved;
        self.tables.work = left;
        missed.map_or(Ok(out), Err)
    }
}
