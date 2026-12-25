//! Conditional formats and validation that go along with copied cells: a paste, a fill or the
//! Format Painter gives the cells it writes the rules of the cells they come from.

use std::collections::BTreeSet;

use turaexcel_core::{CellRef, RangeRef};
use turaexcel_model::{CfRule, CondFormat, Validation};

use super::validation::{Rule, move_rule_formula, subtract_ranges};
use crate::{EngineError, Result};

/// Most rule areas one command writes (a rule on part of a small block repeated over a huge range
/// makes one area per repeat).
const MAX_RULE_AREAS: usize = 100_000;

/// A rule that can be told from others and joined to a like one.
pub(crate) trait Carried: Rule {
    /// Whether both have the same settings, leaving out where they apply and their formulas for a
    /// cell (which the caller compares moved to the same cell).
    fn same_settings(&self, other: &Self) -> bool;
    /// Whether the rule looks at each cell alone. One that compares the cells of its range with
    /// each other (a colour scale, a top ten) gives other results over a larger range.
    fn per_cell(&self) -> bool;
    /// The rule's place in the order the rules apply in, where there is one.
    fn priority(&mut self) -> Option<&mut u32>;
}

impl Carried for Validation {
    fn same_settings(&self, other: &Self) -> bool {
        let settings = |v: &Self| Validation { ranges: Vec::new(), f1: String::new(), f2: v.f2.as_ref().map(|_| String::new()), ..v.clone() };
        settings(self) == settings(other)
    }
    fn per_cell(&self) -> bool {
        true
    }
    fn priority(&mut self) -> Option<&mut u32> {
        None
    }
}

impl Carried for CondFormat {
    fn same_settings(&self, other: &Self) -> bool {
        let settings = |cf: &Self| {
            let mut rule = cf.rule.clone();
            rule.relative_formulas_mut().into_iter().for_each(String::clear);
            rule
        };
        self.stop_if_true == other.stop_if_true && settings(self) == settings(other)
    }
    fn per_cell(&self) -> bool {
        !matches!(
            self.rule,
            CfRule::Duplicate { .. }
                | CfRule::Unique { .. }
                | CfRule::Top10 { .. }
                | CfRule::AboveAverage { .. }
                | CfRule::ColorScale { .. }
                | CfRule::DataBar { .. }
                | CfRule::IconSet { .. }
        )
    }
    fn priority(&mut self) -> Option<&mut u32> {
        Some(&mut self.priority)
    }
}

/// How copied cells are laid out where they are written.
pub(crate) struct Spread<'a> {
    /// The copied block.
    pub src: RangeRef,
    /// The parts of `src` whose rules go along: all of it, or the cells that Skip Blanks pastes.
    pub held: Vec<RangeRef>,
    /// The cells written: copies of `src` side by side, cut off at the edges.
    pub dest: RangeRef,
    /// Where one of the copies starts (row, column); the others follow from it both ways.
    pub origin: (i64, i64),
    pub transpose: bool,
    /// Rows left as they are, because a filter hides them.
    pub skip_rows: &'a BTreeSet<u32>,
    /// Whether the cells come from the sheet they are written to.
    pub same_sheet: bool,
    /// Whether the cells are filled from the ones beside them, which makes one block of both.
    pub fill: bool,
}

impl Spread<'_> {
    /// A block copied once, or repeated, over `dest` from its top-left cell.
    pub(crate) fn over<'a>(src: RangeRef, dest: RangeRef, skip_rows: &'a BTreeSet<u32>, same_sheet: bool) -> Spread<'a> {
        let origin = (i64::from(dest.start.row), i64::from(dest.start.col));
        Spread { src, held: vec![src], dest, origin, transpose: false, skip_rows, same_sheet, fill: false }
    }

    /// Where the cells of `parts`, which lie inside the copied block, are written.
    fn place(&self, parts: &[RangeRef]) -> Result<Vec<RangeRef>> {
        let (h, w) = if self.transpose { (self.src.width(), self.src.height()) } else { (self.src.height(), self.src.width()) };
        let mut out = Vec::new();
        for p in parts {
            let rows = (p.start.row - self.src.start.row, p.end.row - self.src.start.row);
            let cols = (p.start.col - self.src.start.col, p.end.col - self.src.start.col);
            let (rows, cols) = if self.transpose { (cols, rows) } else { (rows, cols) };
            let rows = repeats(rows, h, (self.dest.start.row, self.dest.end.row), self.origin.0)?;
            let cols = repeats(cols, w, (self.dest.start.col, self.dest.end.col), self.origin.1)?;
            check_areas(out.len().saturating_add(rows.len().saturating_mul(cols.len())))?;
            for &(r0, r1) in &rows {
                for &(c0, c1) in &cols {
                    out.extend(super::super::edit::without_rows(RangeRef::new(CellRef::new(r0, c0), CellRef::new(r1, c1)), self.skip_rows));
                }
            }
            check_areas(out.len())?;
        }
        Ok(out)
    }

    /// A rule formula written for cell `from` of the source, as it reads at `to` in the
    /// destination.
    fn formula_at(&self, f: &str, from: CellRef, to: CellRef) -> String {
        if !self.transpose {
            return move_rule_formula(f, from, to);
        }
        // The source cell that is written to `to`: the formula there, turned as a cell's is.
        let (h, w) = (i64::from(self.src.width()), i64::from(self.src.height()));
        let (row, col) = ((i64::from(to.row) - self.origin.0).rem_euclid(h.max(1)), (i64::from(to.col) - self.origin.1).rem_euclid(w.max(1)));
        let cell = self.src.start.offset_clamped(col, row);
        let f = move_rule_formula(f, from, cell);
        let Ok(e) = turaexcel_formula::parse(f.trim_start_matches('=')) else { return f };
        if !turaexcel_formula::adjust::has_relative_refs(&e) {
            return f;
        }
        let eq = if f.starts_with('=') { "=" } else { "" };
        format!("{eq}{}", turaexcel_formula::print(&turaexcel_formula::adjust::transpose_relative(e, cell, to)))
    }
}

fn check_areas(n: usize) -> Result<()> {
    if n > MAX_RULE_AREAS {
        return Err(EngineError::Other("Too many separate conditional formatting or validation areas to copy at once.".into()));
    }
    Ok(())
}

/// Where the lines `part` (offsets in a block `len` lines long) land when the block repeats over
/// `dest` with a copy starting at `origin`.
fn repeats(part: (u32, u32), len: u32, dest: (u32, u32), origin: i64) -> Result<Vec<(u32, u32)>> {
    if part.1 - part.0 + 1 >= len {
        return Ok(vec![dest]);
    }
    let (len, lo, hi) = (i64::from(len), i64::from(dest.0), i64::from(dest.1));
    let first = (lo - origin).div_euclid(len);
    let last = (hi - origin).div_euclid(len);
    check_areas(usize::try_from(last - first).unwrap_or(usize::MAX))?;
    Ok((first..=last)
        .filter_map(|k| {
            let at = origin + k * len;
            let (a, b) = ((at + i64::from(part.0)).max(lo), (at + i64::from(part.1)).min(hi));
            (a <= b).then_some((a as u32, b as u32))
        })
        .collect())
}

/// Joins areas that lie side by side or on top of each other, so that a rule spread cell by cell
/// keeps the short list a person would give it. The areas must not overlap.
pub(crate) fn coalesce(ranges: &mut Vec<RangeRef>) {
    loop {
        let before = ranges.len();
        ranges.sort_unstable_by_key(|r| (r.start.col, r.end.col, r.start.row));
        ranges.dedup_by(|b, a| {
            let joined = (a.start.col, a.end.col) == (b.start.col, b.end.col) && a.end.row.saturating_add(1) == b.start.row;
            if joined {
                a.end.row = b.end.row;
            }
            joined
        });
        ranges.sort_unstable_by_key(|r| (r.start.row, r.end.row, r.start.col));
        ranges.dedup_by(|b, a| {
            let joined = (a.start.row, a.end.row) == (b.start.row, b.end.row) && a.end.col.saturating_add(1) == b.start.col;
            if joined {
                a.end.col = b.end.col;
            }
            joined
        });
        if ranges.len() == before {
            return;
        }
    }
}

/// The text two formulas are compared by.
fn canonical(f: &str) -> String {
    let f = f.trim_start_matches('=');
    turaexcel_formula::parse(f).map_or_else(|_| f.to_string(), |e| turaexcel_formula::print(&e))
}

/// The rules of a sheet while others join them.
struct Existing<T> {
    rule: T,
    /// The cell its formulas are written for.
    host: CellRef,
    /// Where it applied before the cells were written.
    before: Vec<RangeRef>,
}

/// Gives the cells written the rules their source cells have in `source`, instead of the ones
/// they have in `rules`. A rule that is already on the sheet with the same settings takes the new
/// cells, rather than a copy of it being added.
pub(crate) fn spread_rules<T: Carried>(source: &[T], rules: &mut Vec<T>, spread: &Spread<'_>) -> Result<()> {
    let mut carried: Vec<(T, CellRef, Vec<RangeRef>)> = Vec::new();
    for rule in source {
        let mut rule = rule.clone();
        let ranges = std::mem::take(rule.parts().0);
        let Some(host) = RangeRef::top_left(&ranges) else { continue };
        let parts: Vec<RangeRef> = ranges.iter().flat_map(|r| spread.held.iter().filter_map(move |h| r.intersection(h))).collect();
        if !parts.is_empty() {
            carried.push((rule, host, parts));
        }
    }
    let written = spread.place(&spread.held)?;
    let covered = |rule: &mut T| rule.parts().0.iter().any(|r| r.intersects(&spread.dest));
    if carried.is_empty() && !rules.iter_mut().any(covered) {
        return Ok(());
    }
    carried.sort_by_key(|(rule, ..)| rule.clone().priority().map(|p| *p));
    rules.sort_by_key(|rule| rule.clone().priority().map(|p| *p));

    let mut existing: Vec<Existing<T>> = Vec::new();
    for mut rule in std::mem::take(rules) {
        let before = rule.parts().0.clone();
        let Some(host) = RangeRef::top_left(&before) else { continue };
        *rule.parts().0 = before.iter().flat_map(|r| subtract_ranges(*r, &written)).collect();
        let mut e = Existing { rule, host, before };
        e.rehost();
        existing.push(e);
    }
    // Rules apply in order, so the ones written must stay in theirs: each goes after the last.
    let mut next = 0;
    let mut added = false;
    for (mut rule, host, parts) in carried {
        let mut placed = spread.place(&parts)?;
        coalesce(&mut placed);
        let Some(to) = RangeRef::top_left(&placed) else { continue };
        for f in rule.parts().1 {
            *f = spread.formula_at(f, host, to);
        }
        let joined = existing.iter_mut().enumerate().skip(next).find_map(|(i, e)| {
            let fits = rule.per_cell() || (spread.same_sheet && e.continues(&parts, spread));
            (fits && e.join(&mut rule, to, &placed)).then_some(i)
        });
        next = match joined {
            Some(i) => i + 1,
            None => {
                *rule.parts().0 = placed.clone();
                existing.insert(next, Existing { rule, host: to, before: placed });
                added = true;
                next + 1
            }
        };
    }
    *rules = existing.into_iter().map(|e| e.rule).filter_map(|mut r| (!r.parts().0.is_empty()).then_some(r)).collect();
    if added {
        for (i, rule) in rules.iter_mut().enumerate() {
            if let Some(p) = rule.priority() {
                *p = i as u32 + 1;
            }
        }
    }
    Ok(())
}

impl<T: Carried> Existing<T> {
    /// Writes the formulas for the rule's top-left cell now; a rule with no cells left keeps them.
    fn rehost(&mut self) {
        let (ranges, formulas) = self.rule.parts();
        if let Some(to) = RangeRef::top_left(ranges) {
            for f in formulas {
                *f = move_rule_formula(f, self.host, to);
            }
            self.host = to;
        }
    }

    /// Whether this is the rule the copied cells have and they go on being part of its range: the
    /// cells beside a filled range, or cells copied from within a longer range. A whole range
    /// copied elsewhere is compared on its own there.
    fn continues(&self, parts: &[RangeRef], spread: &Spread<'_>) -> bool {
        let whole = || self.before.iter().all(|r| spread.src.contains_range(r));
        parts.first().is_some_and(|p| self.before.iter().any(|r| r.contains(p.start))) && (spread.fill || !whole())
    }

    /// Adds `placed` to the rule when `rule`, written for `at`, is the same rule.
    fn join(&mut self, rule: &mut T, at: CellRef, placed: &[RangeRef]) -> bool {
        if !self.rule.same_settings(rule) {
            return false;
        }
        let here = self.host;
        let theirs: Vec<String> = rule.parts().1.into_iter().map(|f| canonical(&move_rule_formula(f, at, here))).collect();
        let ours: Vec<String> = self.rule.parts().1.into_iter().map(|f| canonical(f)).collect();
        if theirs != ours {
            return false;
        }
        let mut joined = self.rule.clone();
        let (ranges, formulas) = joined.parts();
        ranges.extend_from_slice(placed);
        coalesce(ranges);
        let Some(to) = RangeRef::top_left(ranges) else { return false };
        for (f, was) in formulas.into_iter().zip(ours) {
            *f = move_rule_formula(f, here, to);
            // Written for a cell further up or left, a reference could fall off the sheet.
            if f.contains("#REF!") && !was.contains("#REF!") {
                return false;
            }
        }
        self.rule = joined;
        self.host = to;
        true
    }
}

/// Whether a block of `rules` holds formulas that calculate or read cells, rather than constants.
pub(crate) fn rules_calculate(rules: &[CondFormat], block: RangeRef) -> bool {
    let constant = |f: &str| {
        let f = f.trim_start_matches('=').trim();
        f.parse::<f64>().is_ok() || f.strip_prefix('"').and_then(|t| t.strip_suffix('"')).is_some_and(|t| !t.contains('"'))
    };
    rules.iter().any(|cf| cf.ranges.iter().any(|r| r.intersects(&block)) && cf.rule.formulas().into_iter().any(|f| !constant(f)))
}
