//! Calculated items: items of a row or column field whose values are a formula over the field's
//! other items (`='East'+'West'`, `=North*1.1`).
//!
//! As Excel documents, the formula works on each report cell's values: the value of `East+West`
//! for a column item is the value of East plus the value of West for that column item. Inner items
//! under a calculated item are computed the same way. Subtotals and grand totals include the
//! calculated item's values (Excel warns that this can count records twice).

use super::items::{Acc, FieldItems};
use super::output::AggMap;
use super::{HashMap, HashSet, PivotField, PivotFunc, PivotTable, Value, Workbook};
use crate::pivot_calc::{Compiled, compile, eval};

/// Parses a calculated item's formula: items of the field (`labels`) and the field's other
/// calculated items (`others`) are written bare or in single quotes.
pub fn compile_item_formula(formula: &str, labels: &[String], others: &[String]) -> Result<Compiled, String> {
    let lookup = |n: &str| -> Option<String> {
        let n = n.trim();
        labels.iter().chain(others.iter()).find(|l| l.trim().eq_ignore_ascii_case(n)).cloned()
    };
    compile(formula, &lookup).map_err(|e| e.replace("no field named", "no item named"))
}

/// Which axis a field is on: its paths are the first (rows) or second (columns) part of a key.
#[derive(Clone, Copy)]
pub(super) enum Axis {
    Rows,
    Cols,
}

impl Axis {
    fn path(self, key: &(Vec<u32>, Vec<u32>)) -> &Vec<u32> {
        match self {
            Axis::Rows => &key.0,
            Axis::Cols => &key.1,
        }
    }
    fn with(self, key: &(Vec<u32>, Vec<u32>), path: Vec<u32>) -> (Vec<u32>, Vec<u32>) {
        match self {
            Axis::Rows => (path, key.1.clone()),
            Axis::Cols => (key.0.clone(), path),
        }
    }
}

pub(super) struct CalcInput<'a> {
    pub wb: &'a Workbook,
    pub pt: &'a PivotTable,
    pub axis: Axis,
    pub fields: &'a [&'a PivotField],
    /// The function of each accumulator of an entry (value fields, then calculated-field sums).
    pub funcs: &'a [PivotFunc],
}

/// Adds the calculated items of one axis's fields: their items, their report entries and their
/// contribution to the totals above them, and their paths to `set` (the axis's leaf paths).
pub(super) fn apply(input: &CalcInput<'_>, items: &mut [FieldItems], aggs: &mut AggMap, set: &mut HashSet<Vec<u32>>) {
    if input.pt.calculated_items.is_empty() {
        return;
    }
    for (k, field) in input.fields.iter().enumerate() {
        let defs: Vec<_> = input.pt.calculated_items.iter().filter(|c| c.field.eq_ignore_ascii_case(&field.source_col)).collect();
        let Some(fi) = items.get_mut(k) else { continue };
        let mut earlier: Vec<String> = Vec::new();
        for def in defs {
            let labels = fi.labels();
            let Ok(compiled) = compile_item_formula(&def.formula, &labels, &earlier) else { continue };
            earlier.push(def.name.clone());
            let refs: Vec<Option<u32>> = compiled.refs.iter().map(|r| fi.find(r)).collect();
            let id = fi.intern_calc(&def.name);
            add_item(input, k, id, &compiled, &refs, aggs, set);
        }
    }
}

fn add_item(input: &CalcInput<'_>, k: usize, id: u32, compiled: &Compiled, refs: &[Option<u32>], aggs: &mut AggMap, set: &mut HashSet<Vec<u32>>) {
    let axis = input.axis;
    let referenced: HashSet<u32> = refs.iter().flatten().copied().collect();
    let targets: HashSet<(Vec<u32>, Vec<u32>)> = aggs
        .keys()
        .filter(|key| axis.path(key).get(k).is_some_and(|i| referenced.contains(i)))
        .map(|key| {
            let mut p = axis.path(key).clone();
            if let Some(slot) = p.get_mut(k) {
                *slot = id;
            }
            axis.with(key, p)
        })
        .collect();
    let width = aggs.values().next().map_or(input.funcs.len(), Vec::len);
    let mut made: HashMap<(Vec<u32>, Vec<u32>), Vec<Value>> = HashMap::with_capacity(targets.len());
    for target in targets {
        let values: Vec<Value> = (0..width)
            .map(|a| {
                let func = input.funcs.get(a).copied().unwrap_or(PivotFunc::Sum);
                let args: Vec<Value> = refs
                    .iter()
                    .map(|r| {
                        let Some(r) = r else { return Value::Empty };
                        let mut p = axis.path(&target).clone();
                        if let Some(slot) = p.get_mut(k) {
                            *slot = *r;
                        }
                        aggs.get(&axis.with(&target, p)).and_then(|accs| accs.get(a)).map_or(Value::Empty, |acc| acc.result(func))
                    })
                    .collect();
                eval(input.wb, compiled, &args)
            })
            .collect();
        made.insert(target, values);
    }
    for (key, values) in made {
        let path = axis.path(&key).clone();
        if path.len() == k + 1 {
            for j in 0..=k {
                let up = axis.with(&key, path.get(..j).map(<[u32]>::to_vec).unwrap_or_default());
                if let Some(accs) = aggs.get_mut(&up) {
                    for (acc, v) in accs.iter_mut().zip(&values) {
                        acc.add(v);
                    }
                }
            }
        }
        let empty_other = match axis {
            Axis::Rows => key.1.is_empty(),
            Axis::Cols => key.0.is_empty(),
        };
        if empty_other && path.len() == input.fields.len() {
            set.insert(path);
        }
        aggs.insert(key, values.into_iter().map(Acc::fixed).collect());
    }
}

/// The accumulator functions of a report's entries: one per value field, then a sum per source
/// column a calculated field uses.
pub(super) fn entry_funcs(vals: &[&turaexcel_model::PivotValue], extra: usize) -> Vec<PivotFunc> {
    vals.iter().map(|v| v.func).chain(std::iter::repeat_n(PivotFunc::Sum, extra)).collect()
}
