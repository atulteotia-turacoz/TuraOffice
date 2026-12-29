//! How a chart type arranges the series taken from the data: the combo presets (columns and
//! lines, lines on a secondary axis, stacked areas and a column) and per-series combo settings,
//! the stock chart variants (high-low-close and open-high-low-close, which need their columns in
//! that order) and a bubble chart's sizes (every second column after the X values).

use serde_json::Value as Json;
use turaexcel_model::{ChartKind, Series};

use super::super::{EngineError, Result, bad};
use super::chart::chart_kind;

/// The series a stock chart variant needs, in order.
fn stock_series(sub: &str) -> Option<(usize, &'static str)> {
    match sub {
        "hlc" => Some((3, "high, low, close")),
        "ohlc" => Some((4, "open, high, low, close")),
        _ => None,
    }
}

/// Arranges a new chart's series for its type. `per_series` (combo only) gives each series
/// `{type, subtype?, secondary?}`. A stock variant takes the first columns it needs and refuses
/// fewer; a bubble chart pairs each Y column with the sizes column after it.
pub(crate) fn arrange_new(kind: ChartKind, sub: &str, series: &mut Vec<Series>, per_series: Option<&Json>) -> Result<()> {
    match kind {
        ChartKind::Stock => {
            if let Some((n, order)) = stock_series(sub) {
                if series.len() < n {
                    return Err(EngineError::Other(format!("This stock chart needs {n} series, in this order: {order}.")));
                }
                series.truncate(n);
            }
        }
        ChartKind::Bubble => pair_bubble_sizes(series),
        ChartKind::Combo => combo(Some(sub), series, per_series)?,
        _ => {}
    }
    Ok(())
}

/// Arranges an existing chart's series for a new type (`chart.set`): the combo presets and
/// per-series settings apply (without a subtype the series keep their own); a stock variant
/// refuses a chart without exactly its series, since changing the type keeps the chart's data.
pub(crate) fn arrange_existing(kind: ChartKind, sub: Option<&str>, series: &mut [Series], per_series: Option<&Json>) -> Result<()> {
    match kind {
        ChartKind::Stock => {
            if let Some((n, order)) = stock_series(sub.unwrap_or(""))
                && series.len() != n
            {
                return Err(bad("chart.set", format!("this stock chart needs exactly {n} series ({order}); the chart has {}", series.len())));
            }
        }
        ChartKind::Combo => combo(sub, series, per_series)?,
        _ => {}
    }
    Ok(())
}

/// The combo presets: `""` a column then lines, `secondary` the lines on a secondary axis,
/// `stackedArea` stacked areas with the last series a column; then `per_series` overrides.
/// Without a subtype the series keep their settings.
fn combo(sub: Option<&str>, series: &mut [Series], per_series: Option<&Json>) -> Result<()> {
    let n = series.len();
    for (i, s) in series.iter_mut().enumerate() {
        let Some(sub) = sub else { break };
        match sub {
            "secondary" => {
                s.kind = None;
                s.secondary = i > 0;
            }
            "stackedArea" => {
                s.kind = Some(if i + 1 == n && n > 1 { ChartKind::ColumnClustered } else { ChartKind::AreaStacked });
                s.secondary = false;
            }
            "" => {
                s.kind = None;
                s.secondary = false;
            }
            // Another subtype keeps the series' own settings.
            _ => {}
        }
    }
    let Some(per) = per_series else { return Ok(()) };
    let list = per.as_array().ok_or_else(|| bad("chart", "`series` must be a list of {type, subtype?, secondary?}"))?;
    for (s, p) in series.iter_mut().zip(list) {
        if let Some(t) = p.get("type").and_then(Json::as_str) {
            let k = chart_kind(t, p.get("subtype").and_then(Json::as_str).unwrap_or(""));
            if !matches!(
                k,
                ChartKind::ColumnClustered
                    | ChartKind::ColumnStacked
                    | ChartKind::ColumnStacked100
                    | ChartKind::Line
                    | ChartKind::LineMarkers
                    | ChartKind::LineStacked
                    | ChartKind::LineStacked100
                    | ChartKind::LineStacked100Markers
                    | ChartKind::Area
                    | ChartKind::AreaStacked
                    | ChartKind::AreaStacked100
                    | ChartKind::BarClustered
                    | ChartKind::Scatter
                    | ChartKind::ScatterLines
            ) {
                return Err(bad("chart", format!("a combo chart's series can't be a `{t}` chart")));
            }
            s.kind = Some(k);
        }
        if let Some(sec) = p.get("secondary").and_then(Json::as_bool) {
            s.secondary = sec;
        }
    }
    Ok(())
}

/// A bubble chart from columns: X values first (unless the series have text categories), then
/// each Y column followed by its bubble sizes. A last Y column without sizes keeps even bubbles.
fn pair_bubble_sizes(series: &mut Vec<Series>) {
    if series.iter().any(|s| s.bubble_sizes.is_some()) || series.len() < 2 {
        return;
    }
    if series[0].categories.is_none() && series.len() >= 3 {
        let x = series.remove(0).values;
        for s in series.iter_mut() {
            s.categories = Some(x.clone());
        }
    }
    let mut out = Vec::with_capacity(series.len().div_ceil(2));
    let mut it = std::mem::take(series).into_iter();
    while let Some(mut y) = it.next() {
        y.bubble_sizes = it.next().map(|s| s.values);
        out.push(y);
    }
    *series = out;
}
