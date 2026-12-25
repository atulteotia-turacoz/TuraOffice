//! A series' own formatting resolved for drawing: colours against the theme and error-bar
//! amounts worked out from the values.

use turaexcel_model::{ErrorBarDirection, ErrorBarKind, ErrorBarSides, ErrorBars, LineDash, MarkerFormat, Series, Workbook};

use crate::{ErrorBarData, MarkerStyle, PointStyle, Rgba, SeriesStyle};

fn rgba(wb: &Workbook, c: &Option<turaexcel_model::Color>) -> Option<Rgba> {
    c.as_ref().and_then(|c| c.resolve(&wb.theme)).map(|[r, g, b]| [r, g, b, 0xFF])
}

fn marker(wb: &Workbook, m: &MarkerFormat) -> MarkerStyle {
    MarkerStyle { symbol: m.symbol, size: f32::from(m.size.unwrap_or(5).clamp(2, 72)), fill: rgba(wb, &m.fill), line: rgba(wb, &m.line) }
}

/// The amounts of a series' error bars of kind fixed, percentage, standard deviation or standard
/// error, as Excel works them out (Format Error Bars): a fixed amount and a percentage of each
/// value around that value; `n` sample standard deviations around the series' mean; the
/// standard error, sqrt(Σy² / (n(n−1))), around each value.
pub(crate) fn error_bar_amounts(
    e: &ErrorBars,
    values: &[Option<f64>],
    custom: &dyn Fn(&str) -> Vec<Option<f64>>,
) -> (Vec<Option<f64>>, Vec<Option<f64>>) {
    let ys: Vec<f64> = values.iter().flatten().copied().filter(|v| v.is_finite()).collect();
    let n = ys.len() as f64;
    let mean = if n > 0.0 { ys.iter().sum::<f64>() / n } else { 0.0 };
    let sd = if n > 1.0 { (ys.iter().map(|y| (y - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt() } else { 0.0 };
    let se = if n > 1.0 { (ys.iter().map(|y| y * y).sum::<f64>() / (n * (n - 1.0))).sqrt() } else { 0.0 };
    let (plus, minus) = (e.sides != ErrorBarSides::Minus, e.sides != ErrorBarSides::Plus);
    let custom_plus = e.plus.as_deref().map(custom).unwrap_or_default();
    let custom_minus = e.minus.as_deref().map(custom).unwrap_or_default();
    // A list of one amount applies to every point.
    let nth = |list: &[Option<f64>], j: usize| if list.len() == 1 { list.first().copied().flatten() } else { list.get(j).copied().flatten() };
    let mut low = Vec::with_capacity(values.len());
    let mut high = Vec::with_capacity(values.len());
    for (j, v) in values.iter().enumerate() {
        let Some(v) = v.filter(|v| v.is_finite()) else {
            low.push(None);
            high.push(None);
            continue;
        };
        let (centre, up, down) = match e.kind {
            ErrorBarKind::Fixed => (v, e.value, e.value),
            ErrorBarKind::Percentage => (v, v.abs() * e.value / 100.0, v.abs() * e.value / 100.0),
            ErrorBarKind::StdDev => (mean, sd * e.value, sd * e.value),
            ErrorBarKind::StdErr => (v, se, se),
            ErrorBarKind::Custom => (v, nth(&custom_plus, j).unwrap_or(0.0), nth(&custom_minus, j).unwrap_or(0.0)),
        };
        high.push(Some(if plus { centre + up } else { centre }));
        low.push(Some(if minus { centre - down } else { centre }));
    }
    (low, high)
}

/// The style of series `s`, whose values are `values` (and X values `x`), drawn in `color`.
pub(crate) fn resolve_style(
    wb: &Workbook,
    s: &Series,
    values: &[Option<f64>],
    x: Option<&[Option<f64>]>,
    custom: &dyn Fn(&str) -> Vec<Option<f64>>,
) -> SeriesStyle {
    let f = &s.format;
    if f.is_default() {
        return SeriesStyle::default();
    }
    let error_bars = f
        .error_bars
        .iter()
        .take(2)
        .filter_map(|e| {
            let on_x = e.direction == ErrorBarDirection::X;
            let along = if on_x { x? } else { values };
            let (low, high) = error_bar_amounts(e, along, custom);
            Some(ErrorBarData { x: on_x, low, high, cap: !e.no_end_cap, color: rgba(wb, &e.line).unwrap_or([0x40, 0x40, 0x40, 0xFF]) })
        })
        .collect();
    SeriesStyle {
        line: rgba(wb, &f.shape.line),
        no_line: f.shape.no_line,
        no_fill: f.shape.no_fill,
        line_width: f.shape.line_width.filter(|w| w.is_finite() && *w >= 0.0).map(|w| w.min(20.0)),
        dashed: f.shape.line_dash.is_some_and(|d| d != LineDash::Solid),
        marker: f.marker.as_ref().map(|m| marker(wb, m)),
        points: f
            .points
            .iter()
            .map(|p| PointStyle {
                index: p.index as usize,
                fill: rgba(wb, &p.shape.fill),
                no_fill: p.shape.no_fill,
                line: rgba(wb, &p.shape.line),
                marker: p.marker.as_ref().map(|m| marker(wb, m)),
            })
            .collect(),
        labels: f.labels.clone(),
        error_bars,
    }
}
