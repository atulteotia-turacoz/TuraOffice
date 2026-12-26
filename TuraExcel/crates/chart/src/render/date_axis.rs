//! A date axis (Format Axis › Axis Type › Date): each point stands in the slot of its date, one
//! slot per base unit (day, month or year) from the first date to the last, so dates without
//! data leave a gap, as Excel draws them. Labels go at the start of each major unit.

use turaexcel_core::DateSystem;
use turaexcel_core::date::datetime_from_serial;
use turaexcel_model::{CategoryAxisType, TimeUnit};

use super::{Chart, ChartData, Fmt};

/// Most slots a date axis spreads its points over; a longer span falls back to a text axis.
const MAX_SLOTS: i64 = 20_000;

/// A date's place counted in `unit`s: days since 1900, or months, or years.
fn count(sys: DateSystem, serial: f64, unit: TimeUnit) -> Option<i64> {
    match unit {
        TimeUnit::Days => Some(serial.floor() as i64),
        TimeUnit::Months | TimeUnit::Years => {
            let d = datetime_from_serial(sys, serial)?;
            let months = i64::from(d.year) * 12 + i64::from(d.month) - 1;
            Some(if unit == TimeUnit::Months { months } else { i64::from(d.year) })
        }
    }
}

/// Excel's automatic base unit: days when two dates are less than a month apart, months when
/// less than a year apart, else years.
fn auto_base(sys: DateSystem, dates: &[f64]) -> TimeUnit {
    let mut days: Vec<i64> = dates.iter().map(|d| d.floor() as i64).collect();
    days.sort_unstable();
    days.dedup();
    let months: Vec<i64> = {
        let mut m: Vec<i64> = dates.iter().filter_map(|d| count(sys, *d, TimeUnit::Months)).collect();
        m.sort_unstable();
        m.dedup();
        m
    };
    let same_day_of_month =
        dates.iter().filter_map(|d| datetime_from_serial(sys, *d)).map(|d| d.day).collect::<std::collections::HashSet<_>>().len() <= 1;
    if days.len() == months.len() && same_day_of_month || days.windows(2).all(|w| w.get(1).zip(w.first()).is_some_and(|(b, a)| b - a >= 28)) {
        let years: std::collections::HashSet<i64> = months.iter().map(|m| m.div_euclid(12)).collect();
        if years.len() == months.len() && months.iter().all(|m| m.rem_euclid(12) == months.first().map_or(0, |f| f.rem_euclid(12))) {
            return TimeUnit::Years;
        }
        return TimeUnit::Months;
    }
    TimeUnit::Days
}

/// The slot data of a date axis, or `None` when the axis is a text axis.
pub(super) struct DateGrid {
    pub(super) data: ChartData,
}

/// Whether the chart's category axis is a date axis over `data`.
pub(super) fn is_date_axis(chart: &Chart, data: &ChartData) -> bool {
    chart.axes.category_type != CategoryAxisType::Text && data.category_dates.as_ref().is_some_and(|d| d.iter().any(Option::is_some))
}

/// `data` (its first `ncat` categories) spread over date slots.
pub(super) fn regrid(chart: &Chart, data: &ChartData, ncat: usize) -> Option<DateGrid> {
    if !is_date_axis(chart, data) {
        return None;
    }
    let dates: Vec<Option<f64>> = data.category_dates.as_ref()?.iter().take(ncat).copied().collect();
    let sys = data.series.first().map(|s| s.date_system).unwrap_or_default();
    let present: Vec<f64> = dates.iter().flatten().copied().collect();
    let base = chart.axes.date_units.base.unwrap_or_else(|| auto_base(sys, &present));
    let counts: Vec<Option<i64>> = dates.iter().map(|d| d.and_then(|d| count(sys, d, base))).collect();
    let first = counts.iter().flatten().min().copied()?;
    let last = counts.iter().flatten().max().copied()?;
    let slots = last - first + 1;
    if !(1..=MAX_SLOTS).contains(&slots) {
        return None;
    }
    let slots = slots as usize;
    let slot_of: Vec<Option<usize>> = counts.iter().map(|c| c.and_then(|c| usize::try_from(c - first).ok())).collect();
    let mut out = data.clone();
    out.category_levels.clear();
    out.categories = slot_labels(chart, data, sys, base, first, slots);
    out.category_dates = None;
    for s in &mut out.series {
        let mut values = vec![None; slots];
        for (j, v) in s.values.iter().take(ncat).enumerate() {
            if let (Some(Some(k)), Some(v)) = (slot_of.get(j), v)
                && let Some(slot) = values.get_mut(*k)
            {
                *slot = Some(*v);
            }
        }
        s.values = values;
        if let Some(l) = &mut s.cell_labels {
            let mut texts = vec![String::new(); slots];
            for (j, t) in l.texts.iter().take(ncat).enumerate() {
                if let Some(Some(k)) = slot_of.get(j)
                    && let Some(x) = texts.get_mut(*k)
                {
                    x.clone_from(t);
                }
            }
            l.texts = texts;
        }
        for p in &mut s.style.points {
            p.index = slot_of.get(p.index).copied().flatten().unwrap_or(usize::MAX);
        }
        s.style.points.retain(|p| p.index != usize::MAX);
        for e in &mut s.style.error_bars {
            let spread = |v: &[Option<f64>]| {
                let mut out = vec![None; slots];
                for (j, x) in v.iter().take(ncat).enumerate() {
                    if let (Some(Some(k)), Some(x)) = (slot_of.get(j), x)
                        && let Some(o) = out.get_mut(*k)
                    {
                        *o = Some(*x);
                    }
                }
                out
            };
            e.low = spread(&e.low);
            e.high = spread(&e.high);
        }
    }
    Some(DateGrid { data: out })
}

/// The serial number of the start of slot `n` counted in `unit` (`n` as [`count`] gives it).
fn slot_start(sys: DateSystem, n: i64, unit: TimeUnit) -> Option<f64> {
    match unit {
        TimeUnit::Days => Some(n as f64),
        TimeUnit::Months => turaexcel_core::date::serial_from_ymd(sys, n.div_euclid(12), n.rem_euclid(12) + 1, 1),
        TimeUnit::Years => turaexcel_core::date::serial_from_ymd(sys, n, 1, 1),
    }
}

/// A label for each slot that starts a major unit, empty for the others. The labels show the
/// date in the categories' number format.
fn slot_labels(chart: &Chart, data: &ChartData, sys: DateSystem, base: TimeUnit, first: i64, slots: usize) -> Vec<String> {
    let code = data.series.first().map_or("General", |s| s.x_number_format.as_str());
    let code = if code.trim().is_empty() || code.eq_ignore_ascii_case("general") {
        match base {
            TimeUnit::Days => "d-mmm",
            TimeUnit::Months => "mmm-yy",
            TimeUnit::Years => "yyyy",
        }
    } else {
        code
    };
    let fmt = Fmt::dated(code, sys);
    let (every, unit) = chart.axes.date_units.major.filter(|(v, _)| v.is_finite() && *v >= 1.0).map_or((1, base), |(v, u)| (v.round() as i64, u));
    let unit = if unit_rank(unit) < unit_rank(base) { base } else { unit };
    let mut last: Option<i64> = None;
    (0..slots)
        .map(|i| {
            let Some(start) = slot_start(sys, first + i as i64, base) else { return String::new() };
            let Some(n) = count(sys, start, unit) else { return String::new() };
            let interval = n.div_euclid(every.max(1));
            if last == Some(interval) {
                return String::new();
            }
            last = Some(interval);
            fmt.format(start, None)
        })
        .collect()
}

fn unit_rank(u: TimeUnit) -> u8 {
    match u {
        TimeUnit::Days => 0,
        TimeUnit::Months => 1,
        TimeUnit::Years => 2,
    }
}
