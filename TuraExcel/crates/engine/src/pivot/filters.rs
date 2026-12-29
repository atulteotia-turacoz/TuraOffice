//! Label, date and value filters on a PivotTable's row and column fields.
//!
//! They decide which source records a report summarizes, as Excel does for a PivotTable that is
//! not on a data model: the items a filter hides leave the subtotals and grand totals too. Label
//! and date filters test each record's item; a value filter (a comparison or Top 10) sums the
//! records of each item, within its parent item (an inner field's items are ranked under each
//! outer item, against the item's grand total across the other axis), and drops the records of
//! the items it hides. Filters run outer field first, rows before columns, a field's label filter
//! before its value filter, each on the records the earlier ones kept.

use super::items::{Acc, record_label};
use super::output::ValSrc;
use super::{CalcSet, HashMap, PivotField, PivotFunc, PivotValue, Source, Value, Workbook, datetime_from_serial, number_to_text};
use turaexcel_model::{PivotFilterOp, PivotItemFilter};

/// One axis field: its source column, its settings and the number format of its labels.
pub(super) struct AxisField<'a> {
    pub column: usize,
    pub field: &'a PivotField,
    pub format: &'a str,
    /// Per record: the source cell has a date format (an ungrouped field only).
    pub dates: &'a [bool],
}

pub(super) struct FilterInput<'a> {
    pub wb: &'a Workbook,
    pub src: &'a Source,
    pub rows: &'a [AxisField<'a>],
    pub cols: &'a [AxisField<'a>],
    pub vals: &'a [(ValSrc, &'a PivotValue)],
    pub calc: &'a CalcSet,
    /// Today's date serial, for the date filters that are relative to today.
    pub today: f64,
}

/// Whether any axis field has a label, date or value filter.
pub(super) fn any(rows: &[(usize, &PivotField)], cols: &[(usize, &PivotField)]) -> bool {
    rows.iter().chain(cols).any(|(_, f)| f.label_filter.is_some() || f.value_filter.is_some())
}

/// Which records (by index) the field filters keep, given the records `keep` already lets
/// through (the item and report filters).
pub(super) fn apply(input: &FilterInput<'_>, keep: &mut [bool]) {
    for fields in [input.rows, input.cols] {
        for (level, af) in fields.iter().enumerate() {
            if let Some(filter) = &af.field.label_filter {
                for (ri, rec) in input.src.rows.iter().enumerate() {
                    if keep.get(ri).copied().unwrap_or(false)
                        && !label_passes(input, af, ri, rec, filter)
                        && let Some(k) = keep.get_mut(ri)
                    {
                        *k = false;
                    }
                }
            }
            if let Some(filter) = &af.field.value_filter {
                value_filter(input, fields, level, filter, keep);
            }
        }
    }
}

fn label_of(input: &FilterInput<'_>, af: &AxisField<'_>, ri: usize, rec: &[Value]) -> String {
    let v = rec.get(af.column).unwrap_or(&Value::Empty);
    record_label(input.wb, v, super::items::Grouping::of(af.field), af.format, af.dates.get(ri).copied().unwrap_or(false))
}

/// The label a label filter tests: the item's custom name, else its label.
fn shown_label(af: &AxisField<'_>, label: String, v: &Value) -> String {
    let raw = match v {
        Value::Number(n) => Some(number_to_text(*n)),
        _ => None,
    };
    af.field
        .item_captions
        .iter()
        .find(|(l, _)| l.eq_ignore_ascii_case(&label) || raw.as_deref().is_some_and(|r| l.eq_ignore_ascii_case(r)))
        .map(|(_, c)| c.clone())
        .unwrap_or(label)
}

fn label_passes(input: &FilterInput<'_>, af: &AxisField<'_>, ri: usize, rec: &[Value], filter: &PivotItemFilter) -> bool {
    let v = rec.get(af.column).unwrap_or(&Value::Empty);
    if filter.op.is_date() {
        return date_passes(input, v, filter);
    }
    let label = shown_label(af, label_of(input, af, ri, rec), v);
    caption_passes(&label, filter)
}

/// Compares an item label with a label filter's operand: numbers as numbers when both are, text
/// otherwise, ignoring case; equals, begins, ends and contains take `*` and `?` wildcards.
pub(super) fn caption_passes(label: &str, filter: &PivotItemFilter) -> bool {
    use std::cmp::Ordering;
    let l = label.to_lowercase();
    let a = filter.value1.to_lowercase();
    let b = filter.value2.as_deref().unwrap_or("").to_lowercase();
    let wild = |pat: &str| crate::cmd::edit::wildcard(&l, pat);
    let cmp = |x: &str| -> Ordering {
        match (l.trim().parse::<f64>(), x.trim().parse::<f64>()) {
            (Ok(p), Ok(q)) => p.total_cmp(&q),
            _ => turaexcel_core::compare_text(&l, x),
        }
    };
    let between = || {
        let (lo, hi) = if cmp_text(&a, &b) == Ordering::Greater { (&b, &a) } else { (&a, &b) };
        cmp(lo) != Ordering::Less && cmp(hi) != Ordering::Greater
    };
    match filter.op {
        PivotFilterOp::CaptionEqual => wild(&a),
        PivotFilterOp::CaptionNotEqual => !wild(&a),
        PivotFilterOp::CaptionBeginsWith => wild(&format!("{a}*")),
        PivotFilterOp::CaptionNotBeginsWith => !wild(&format!("{a}*")),
        PivotFilterOp::CaptionEndsWith => wild(&format!("*{a}")),
        PivotFilterOp::CaptionNotEndsWith => !wild(&format!("*{a}")),
        PivotFilterOp::CaptionContains => wild(&format!("*{a}*")),
        PivotFilterOp::CaptionNotContains => !wild(&format!("*{a}*")),
        PivotFilterOp::CaptionGreaterThan => cmp(&a) == Ordering::Greater,
        PivotFilterOp::CaptionGreaterThanOrEqual => cmp(&a) != Ordering::Less,
        PivotFilterOp::CaptionLessThan => cmp(&a) == Ordering::Less,
        PivotFilterOp::CaptionLessThanOrEqual => cmp(&a) != Ordering::Greater,
        PivotFilterOp::CaptionBetween => between(),
        PivotFilterOp::CaptionNotBetween => !between(),
        _ => true,
    }
}

fn cmp_text(a: &str, b: &str) -> std::cmp::Ordering {
    match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(p), Ok(q)) => p.total_cmp(&q),
        _ => turaexcel_core::compare_text(a, b),
    }
}

/// Tests a record's value with a date filter. A value that isn't a date (text, blank) is hidden by
/// every date filter, as in Excel; dates compare by day, the time of day ignored. Weeks start on
/// Sunday.
fn date_passes(input: &FilterInput<'_>, v: &Value, filter: &PivotItemFilter) -> bool {
    let Value::Number(n) = v else { return false };
    let num = |s: &str| s.trim().parse::<f64>().ok().map(f64::floor);
    let a = num(&filter.value1);
    let b = filter.value2.as_deref().and_then(num);
    date_op_passes(input.wb.date_system, input.today, *n, filter.op, a, b)
}

/// Whether the date serial `n` passes the date filter `op` (`a` and `b` its day operands, whole
/// serials), with `today` the current serial. The time of day is ignored; weeks start on Sunday.
/// Shared by PivotTable date filters and AutoFilter date filters.
pub(crate) fn date_op_passes(sys: turaexcel_core::date::DateSystem, today: f64, n: f64, op: PivotFilterOp, a: Option<f64>, b: Option<f64>) -> bool {
    let day = n.floor();
    let today = today.floor();
    let ymd = |serial: f64| datetime_from_serial(sys, serial).map(|dt| (dt.year, dt.month));
    let Some((y, m)) = ymd(day) else { return false };
    let Some((ty, tm)) = ymd(today) else { return false };
    let quarter = |m: u32| (m - 1) / 3;
    let month_index = |y: i32, m: u32| i64::from(y) * 12 + i64::from(m) - 1;
    let months_from_now = month_index(y, m) - month_index(ty, tm);
    let quarters_from_now = (i64::from(y) * 4 + i64::from(quarter(m))) - (i64::from(ty) * 4 + i64::from(quarter(tm)));
    // Serial 1 (1900-01-01) counts as a Sunday; in the 1904 system serial 0 (1904-01-01) is a Friday.
    let weekday = |d: f64| -> i64 {
        let offset = if sys == turaexcel_core::date::DateSystem::D1904 { 6 } else { 0 };
        (d as i64 - 1 + offset).rem_euclid(7)
    };
    let week_start = |d: f64| d - weekday(d) as f64;
    let weeks_from_now = ((week_start(day) - week_start(today)) / 7.0).round() as i64;
    let between = |lo: f64, hi: f64| {
        let (lo, hi) = if lo > hi { (hi, lo) } else { (lo, hi) };
        day >= lo && day <= hi
    };
    match op {
        PivotFilterOp::DateEqual => a.is_some_and(|a| day == a),
        PivotFilterOp::DateNotEqual => a.is_some_and(|a| day != a),
        PivotFilterOp::DateOlderThan => a.is_some_and(|a| day < a),
        PivotFilterOp::DateOlderThanOrEqual => a.is_some_and(|a| day <= a),
        PivotFilterOp::DateNewerThan => a.is_some_and(|a| day > a),
        PivotFilterOp::DateNewerThanOrEqual => a.is_some_and(|a| day >= a),
        PivotFilterOp::DateBetween => matches!((a, b), (Some(a), Some(b)) if between(a, b)),
        PivotFilterOp::DateNotBetween => matches!((a, b), (Some(a), Some(b)) if !between(a, b)),
        PivotFilterOp::Tomorrow => day == today + 1.0,
        PivotFilterOp::Today => day == today,
        PivotFilterOp::Yesterday => day == today - 1.0,
        PivotFilterOp::NextWeek => weeks_from_now == 1,
        PivotFilterOp::ThisWeek => weeks_from_now == 0,
        PivotFilterOp::LastWeek => weeks_from_now == -1,
        PivotFilterOp::NextMonth => months_from_now == 1,
        PivotFilterOp::ThisMonth => months_from_now == 0,
        PivotFilterOp::LastMonth => months_from_now == -1,
        PivotFilterOp::NextQuarter => quarters_from_now == 1,
        PivotFilterOp::ThisQuarter => quarters_from_now == 0,
        PivotFilterOp::LastQuarter => quarters_from_now == -1,
        PivotFilterOp::NextYear => y == ty + 1,
        PivotFilterOp::ThisYear => y == ty,
        PivotFilterOp::LastYear => y == ty - 1,
        PivotFilterOp::YearToDate => y == ty && day <= today,
        PivotFilterOp::Q1 => quarter(m) == 0,
        PivotFilterOp::Q2 => quarter(m) == 1,
        PivotFilterOp::Q3 => quarter(m) == 2,
        PivotFilterOp::Q4 => quarter(m) == 3,
        op => {
            let s = op.as_str();
            match s.strip_prefix('M').and_then(|k| k.parse::<u32>().ok()) {
                Some(k) => m == k,
                None => true,
            }
        }
    }
}

/// An item's path (its labels and its parents') and its value, if it has a number.
type ItemValue = (Vec<String>, Option<f64>);

/// Sums of one value field (or the source columns of a calculated field) for one item.
struct Sums {
    acc: Acc,
    extra: Vec<Acc>,
}

fn value_filter(input: &FilterInput<'_>, fields: &[AxisField<'_>], level: usize, filter: &PivotItemFilter, keep: &mut [bool]) {
    let name = filter.measure.as_deref().unwrap_or("");
    let found =
        input.vals.iter().find(|(_, v)| v.name.eq_ignore_ascii_case(name)).or_else(|| if name.is_empty() { input.vals.first() } else { None });
    // A value filter whose value field has left the report filters nothing, as when Excel drops it.
    let Some((source, value)) = found else { return };
    let extra_cols: Vec<usize> = match source {
        ValSrc::Col(_) => Vec::new(),
        ValSrc::Calc(i) => input.calc.source_refs(*i).iter().filter_map(|n| input.src.col(n)).collect(),
    };
    // Item path (labels of the fields up to `level`) per kept record, and each path's sums.
    let mut paths: Vec<Option<Vec<String>>> = vec![None; input.src.rows.len()];
    let mut sums: HashMap<Vec<String>, Sums> = HashMap::new();
    for (ri, rec) in input.src.rows.iter().enumerate() {
        if !keep.get(ri).copied().unwrap_or(false) {
            continue;
        }
        let path: Vec<String> = fields.iter().take(level + 1).map(|af| label_of(input, af, ri, rec).to_lowercase()).collect();
        let entry =
            sums.entry(path.clone()).or_insert_with(|| Sums { acc: Acc::for_func(value.func), extra: vec![Acc::default(); extra_cols.len()] });
        if let ValSrc::Col(c) = source {
            entry.acc.add(rec.get(*c).unwrap_or(&Value::Empty));
        }
        for (acc, c) in entry.extra.iter_mut().zip(&extra_cols) {
            acc.add(rec.get(*c).unwrap_or(&Value::Empty));
        }
        if let Some(slot) = paths.get_mut(ri) {
            *slot = Some(path);
        }
    }
    let result = |s: &Sums| -> Option<f64> {
        let v = match source {
            ValSrc::Col(_) => s.acc.result(value.func),
            ValSrc::Calc(i) => {
                let sum = |n: &str| -> Value {
                    input
                        .src
                        .col(n)
                        .and_then(|c| extra_cols.iter().position(|x| *x == c))
                        .and_then(|j| s.extra.get(j))
                        .map(|a| a.result(PivotFunc::Sum))
                        .unwrap_or(Value::Number(0.0))
                };
                input.calc.value(input.wb, *i, &sum)
            }
        };
        v.as_f64()
    };
    // Items grouped under their parent path.
    let mut groups: HashMap<Vec<String>, Vec<ItemValue>> = HashMap::new();
    for (path, s) in &sums {
        let parent = path.get(..level).map(<[String]>::to_vec).unwrap_or_default();
        groups.entry(parent).or_default().push((path.clone(), result(s)));
    }
    let mut kept: std::collections::HashSet<Vec<String>> = std::collections::HashSet::new();
    for items in groups.values() {
        for p in kept_items(items, filter) {
            kept.insert(p);
        }
    }
    for (ri, path) in paths.into_iter().enumerate() {
        if let Some(path) = path
            && !kept.contains(&path)
            && let Some(k) = keep.get_mut(ri)
        {
            *k = false;
        }
    }
}

/// The items of one parent a value filter keeps. Items without a number are hidden. Top 10 by
/// items keeps the items tied with the last one; by percent it keeps the largest (or smallest)
/// items until they make up the percent of the parent's total; by sum, until they reach the sum.
pub(super) fn kept_items(items: &[ItemValue], filter: &PivotItemFilter) -> Vec<Vec<String>> {
    let n = filter.value1.trim().parse::<f64>().unwrap_or(0.0);
    let n2 = filter.value2.as_deref().and_then(|s| s.trim().parse::<f64>().ok());
    let numbered: Vec<(&Vec<String>, f64)> = items.iter().filter_map(|(p, v)| v.map(|v| (p, v))).collect();
    if filter.op.is_top10() {
        let mut sorted = numbered;
        if filter.top {
            sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
        } else {
            sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
        }
        let mut out = Vec::new();
        match filter.op {
            PivotFilterOp::Count => {
                let count = n.max(0.0).floor() as usize;
                if count == 0 {
                    return out;
                }
                let last = sorted.get(count.min(sorted.len()).saturating_sub(1)).map(|x| x.1);
                for (i, (p, v)) in sorted.iter().enumerate() {
                    if i < count || Some(*v) == last {
                        out.push((*p).clone());
                    }
                }
            }
            _ => {
                let target = if filter.op == PivotFilterOp::Percent {
                    let total: f64 = sorted.iter().map(|x| x.1).sum();
                    total * n / 100.0
                } else {
                    n
                };
                let mut running = 0.0;
                for (p, v) in &sorted {
                    if running >= target {
                        break;
                    }
                    running += v;
                    out.push((*p).clone());
                }
            }
        }
        return out;
    }
    let pass = |v: f64| match filter.op {
        PivotFilterOp::ValueEqual => v == n,
        PivotFilterOp::ValueNotEqual => v != n,
        PivotFilterOp::ValueGreaterThan => v > n,
        PivotFilterOp::ValueGreaterThanOrEqual => v >= n,
        PivotFilterOp::ValueLessThan => v < n,
        PivotFilterOp::ValueLessThanOrEqual => v <= n,
        PivotFilterOp::ValueBetween | PivotFilterOp::ValueNotBetween => {
            let m = n2.unwrap_or(n);
            let inside = v >= n.min(m) && v <= n.max(m);
            inside == (filter.op == PivotFilterOp::ValueBetween)
        }
        _ => true,
    };
    numbered.into_iter().filter(|(_, v)| pass(*v)).map(|(p, _)| p.clone()).collect()
}
