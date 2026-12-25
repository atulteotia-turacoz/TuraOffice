//! Value-axis scaling ("nice numbers") and label formatting.

use turaexcel_core::{DateSystem, Value, number_to_text};
use turaexcel_numfmt::{NumberFormat, format_value};

/// Largest magnitude we plot; bigger values are clamped so ranges stay finite.
pub(crate) const MAX_ABS: f64 = 1e300;

/// An axis scale: `min..=max` with gridlines every `step` (linear), or at every power of `log`
/// (a logarithmic axis, whose `step` is the base); `reverse` runs it from `max` to `min`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    /// The base of a logarithmic axis.
    pub log: Option<f64>,
    /// Values in reverse order (from the top, or from the right).
    pub reverse: bool,
    /// Where the other axis crosses this one; `None` = at zero (or the end nearest zero).
    pub cross: Option<f64>,
}

impl Default for Scale {
    fn default() -> Self {
        Scale { min: 0.0, max: 1.0, step: 0.2, log: None, reverse: false, cross: None }
    }
}

impl Scale {
    /// A linear scale.
    pub fn linear(min: f64, max: f64, step: f64) -> Scale {
        Scale { min, max, step, ..Scale::default() }
    }
    /// Where the other axis crosses: the fixed value within the bounds, else zero or the bound
    /// nearest it (the lower bound of a logarithmic axis).
    pub fn base(&self) -> f64 {
        if let Some(c) = self.cross.filter(|c| c.is_finite()) {
            return c.clamp(self.min, self.max);
        }
        if self.log.is_some() {
            return self.min;
        }
        0.0f64.clamp(self.min.min(self.max), self.max.max(self.min))
    }
    /// Tick values from `min` to `max` (at most 51).
    pub fn ticks(&self) -> Vec<f64> {
        if let Some(b) = self.log {
            let mut out = vec![];
            let mut v = self.min;
            while v <= self.max * (1.0 + 1e-9) && out.len() <= 50 && v.is_finite() && v > 0.0 {
                out.push(v);
                v *= b;
            }
            return if out.is_empty() { vec![self.min] } else { out };
        }
        let span = self.max - self.min;
        if !(span.is_finite() && self.step.is_finite() && self.step > 0.0 && span > 0.0) {
            return vec![self.min];
        }
        // Whole steps that fit: a fixed major unit need not divide the span, and no tick goes past
        // `max` (a step wider than the span leaves `min` alone).
        let n = ((span / self.step + 1e-9).floor() as i64).clamp(0, 50);
        (0..=n)
            .map(|i| {
                let v = self.min + i as f64 * self.step;
                // Snap away accumulated float error, but only onto a multiple of the step that is
                // really that close: a `min` off the step grid must keep its own ticks.
                let snapped = (v / self.step).round() * self.step;
                let v = if (snapped - v).abs() < self.step * 1e-9 { snapped } else { v };
                if v.abs() < self.step * 1e-9 { 0.0 } else { v }
            })
            .collect()
    }
    /// Position of `v` along the axis, 0 at `min`, 1 at `max` (clamped to a sane band).
    pub fn frac(&self, v: f64) -> f32 {
        self.frac_unclamped(v).clamp(-0.5, 1.5) as f32
    }
    /// [`Scale::frac`] without the band: far beyond the axis for a value far beyond it (and
    /// below the start of a logarithmic axis for zero and less).
    pub fn frac_unclamped(&self, v: f64) -> f64 {
        let f = match self.log {
            Some(_) if v <= 0.0 => -1.0,
            Some(_) => {
                let (lo, hi) = (self.min.max(f64::MIN_POSITIVE).ln(), self.max.max(f64::MIN_POSITIVE).ln());
                let span = hi - lo;
                if !(span.is_finite() && span > 0.0 && v.is_finite()) {
                    return 0.0;
                }
                (v.ln() - lo) / span
            }
            None => {
                let span = self.max - self.min;
                if !(span.is_finite() && span > 0.0 && v.is_finite()) {
                    return 0.0;
                }
                (v - self.min) / span
            }
        };
        if self.reverse { 1.0 - f } else { f }
    }
}

pub(crate) fn clean(v: f64) -> f64 {
    if v.is_finite() { v.clamp(-MAX_ABS, MAX_ABS) } else { 0.0 }
}

/// Picks a "nice" scale (steps of 1, 2 or 5 × 10ⁿ, 4–9 gridlines) covering `lo..=hi`.
///
/// `force_zero` always includes 0 (columns, bars, areas). Otherwise 0 is still included when the
/// data sits reasonably close to it (min below 5/6 of max), like common spreadsheet behaviour.
/// A little headroom is added past the data so the extreme value doesn't touch the frame.
pub fn nice_scale(lo: f64, hi: f64, force_zero: bool) -> Scale {
    let (mut lo, mut hi) = (clean(lo), clean(hi));
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    if force_zero || (lo > 0.0 && lo < hi * 5.0 / 6.0) || lo == hi {
        lo = lo.min(0.0);
    }
    if force_zero || (hi < 0.0 && hi > lo * 5.0 / 6.0) || lo == hi {
        hi = hi.max(0.0);
    }
    if lo == hi {
        // Both zero.
        return Scale::linear(0.0, 1.0, 0.2);
    }
    let range = hi - lo;
    if hi > 0.0 {
        hi += range * 0.05;
    }
    if lo < 0.0 {
        lo -= range * 0.05;
    }
    let range = hi - lo;
    if !range.is_finite() || range <= 0.0 {
        return Scale::linear(0.0, 1.0, 0.2);
    }
    let e = (range / 8.0).log10().floor();
    let mut chosen = None;
    'outer: for k in [e - 1.0, e, e + 1.0, e + 2.0] {
        let p = 10f64.powf(k);
        for m in [1.0, 2.0, 5.0] {
            let s = m * p;
            if !(s.is_finite() && s > 0.0) {
                continue;
            }
            let intervals = (hi / s - 1e-9).ceil() - (lo / s + 1e-9).floor();
            if intervals <= 8.0 {
                chosen = Some(s);
                break 'outer;
            }
        }
    }
    let step = chosen.unwrap_or(range);
    let mut min = (lo / step + 1e-9).floor() * step;
    let mut max = (hi / step - 1e-9).ceil() * step;
    if min.abs() < step * 1e-9 {
        min = 0.0;
    }
    if max.abs() < step * 1e-9 {
        max = 0.0;
    }
    if !(min.is_finite() && max.is_finite()) || max <= min {
        return Scale::linear(lo, hi, range);
    }
    Scale::linear(min, max, step)
}

/// A step of 1, 2 or 5 × 10ⁿ giving at most 8 intervals over `range`.
fn nice_step(range: f64) -> f64 {
    if !(range.is_finite() && range > 0.0) {
        return 1.0;
    }
    let e = (range / 8.0).log10().floor();
    for k in [e - 1.0, e, e + 1.0, e + 2.0] {
        for m in [1.0, 2.0, 5.0] {
            let s = m * 10f64.powf(k);
            if s.is_finite() && s > 0.0 && range / s <= 8.0 + 1e-9 {
                return s;
            }
        }
    }
    range
}

/// `auto` with an axis' fixed bounds and major unit (Format Axis › Axis Options), as Excel draws
/// them: a fixed bound replaces the automatic one, and the gridline step is the fixed major unit
/// or else a nice step for the new span. A fixed bound beyond the other, automatic one still gets
/// a span of five steps; at most 50 intervals are drawn.
pub fn fixed_scale(auto: Scale, fixed: &turaexcel_model::AxisScale) -> Scale {
    let orient = |s: Scale| Scale {
        reverse: fixed.reverse,
        cross: match fixed.cross {
            Some(turaexcel_model::AxisCross::At(v)) if v.is_finite() => Some(clean(v)),
            Some(turaexcel_model::AxisCross::Max) => Some(if s.reverse { s.min } else { s.max }),
            _ => None,
        },
        ..s
    };
    if let Some(base) = fixed.log_base.filter(|b| b.is_finite() && *b >= 2.0) {
        return orient(log_scale(auto.min, auto.max, fixed, base.min(1000.0)));
    }
    if !fixed.has_bounds() {
        return orient(auto);
    }
    let finite = |v: Option<f64>| v.filter(|v| v.is_finite()).map(clean);
    let major = fixed.major.filter(|s| s.is_finite() && *s > 0.0);
    let mut min = finite(fixed.min).unwrap_or(auto.min);
    let mut max = finite(fixed.max).unwrap_or(auto.max);
    if max <= min {
        let step = major.unwrap_or(auto.step);
        if finite(fixed.max).is_some() && finite(fixed.min).is_none() {
            min = max - step * 5.0;
        } else {
            max = min + step * 5.0;
        }
    }
    if !(max > min && (max - min).is_finite()) {
        return orient(auto);
    }
    let span = max - min;
    let step = major.unwrap_or_else(|| nice_step(span));
    orient(Scale::linear(min, max, if span / step > 50.0 { span / 50.0 } else { step }))
}

/// The scale of a value axis over data from `lo` to `hi`: [`nice_scale`] with the axis' Format
/// Axis settings, or a logarithmic scale fitted to the data.
pub(crate) fn value_scale(lo: f64, hi: f64, force_zero: bool, fixed: &turaexcel_model::AxisScale) -> Scale {
    match fixed.log_base.filter(|b| b.is_finite() && *b >= 2.0) {
        Some(_) => fixed_scale(Scale::linear(lo, hi, 1.0), fixed),
        None => fixed_scale(nice_scale(lo, hi, force_zero), fixed),
    }
}

/// A logarithmic scale over data from `data_lo` to `data_hi`: from the power of `base` at or below the
/// smallest positive value to the power at or above the largest, unless fixed. Excel's automatic
/// logarithmic bounds are whole powers of the base; a fixed bound of 0 or less is ignored.
fn log_scale(data_lo: f64, data_hi: f64, fixed: &turaexcel_model::AxisScale, base: f64) -> Scale {
    let lb = base.ln();
    let pow_below = |v: f64| base.powf((v.ln() / lb + 1e-9).floor());
    let pow_above = |v: f64| base.powf((v.ln() / lb - 1e-9).ceil());
    let positive = |v: Option<f64>| v.filter(|v| v.is_finite() && *v > 0.0);
    let hi = positive(Some(data_hi)).unwrap_or(base);
    let lo = positive(Some(data_lo)).filter(|v| *v < hi).unwrap_or(hi / base);
    let mut min = positive(fixed.min).unwrap_or_else(|| pow_below(lo));
    let mut max = positive(fixed.max).unwrap_or_else(|| pow_above(hi));
    if max <= min {
        if positive(fixed.max).is_some() && positive(fixed.min).is_none() {
            min = max / base;
        } else {
            max = min * base;
        }
    }
    // At most 50 decades.
    if (max / min).ln() / lb > 50.0 {
        min = max / base.powi(50);
    }
    Scale { min, max, step: base, log: Some(base), reverse: false, cross: None }
}

/// A number format prepared once and reused for many labels.
pub(crate) struct Fmt {
    general: bool,
    fmt: NumberFormat,
    dates: DateSystem,
}

impl Fmt {
    pub fn new(code: &str) -> Fmt {
        Fmt::dated(code, DateSystem::D1900)
    }
    /// A format for dates that count as `dates` says.
    pub fn dated(code: &str, dates: DateSystem) -> Fmt {
        let t = code.trim();
        let general = t.is_empty() || t.eq_ignore_ascii_case("general");
        Fmt { general, fmt: NumberFormat::parse_cached(if general { "General" } else { t }), dates }
    }
    /// Formats `v`; `step` (axis labels) fixes the decimals for General.
    pub fn format(&self, v: f64, step: Option<f64>) -> String {
        let mut v = clean(v);
        if let Some(s) = step
            && s > 0.0
            && (v / s).abs() < 1e-9
        {
            v = 0.0;
        }
        if self.general {
            return general_text(v, step);
        }
        let mut t = format_value(&Value::Number(v), &self.fmt, self.dates).text;
        if t.chars().count() > 40 {
            t = t.chars().take(40).collect();
        }
        t
    }
}

fn general_text(v: f64, step: Option<f64>) -> String {
    if v == 0.0 {
        return "0".into();
    }
    match step {
        Some(s) if s.is_finite() && s > 0.0 && v.abs() < 1e11 && v.abs() >= 1e-9 => {
            let d = (-s.log10().floor()).clamp(0.0, 10.0) as usize;
            let t = format!("{:.*}", d, v);
            if t.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') { "0".into() } else { t }
        }
        _ => number_to_text(v),
    }
}

/// Formats a number with a format code (General shows up to the precision implied by `step`).
pub fn format_number(v: f64, code: &str, step: Option<f64>) -> String {
    Fmt::new(code).format(v, step)
}
