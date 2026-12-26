//! A line chart's up/down bars, drop lines and high-low lines (Add Chart Element › Lines and
//! Up/Down Bars), drawn under its lines.

use turaexcel_model::LineExtras;

use super::frame::Bx;
use super::{Ctx, STOCK, Scale, WHITE};

/// The line series of the primary axes at one category: each series' plotted value (its stack
/// top), `None` where it has no point.
pub(super) struct Lines<'a> {
    /// Per series, per category.
    pub(super) tops: Vec<&'a [Option<(f64, f64)>]>,
    pub(super) scale: Scale,
    pub(super) ncat: usize,
    /// Width of a category slot.
    pub(super) cw: f32,
}

/// Draws what `extras` turns on over the line series in `lines`; `center` places a category
/// along the axis and `vpos` a value, in a vertical chart.
pub(super) fn draw(ctx: &mut Ctx, extras: &LineExtras, lines: &Lines, plot: Bx, center: &dyn Fn(usize) -> f32, vpos: &dyn Fn(f64, &Scale) -> f32) {
    if extras.is_none() || lines.tops.is_empty() {
        return;
    }
    let sc = &lines.scale;
    let top = |i: usize, j: usize| lines.tops.get(i).and_then(|r| r.get(j)).copied().flatten().map(|(_, t)| t);
    let floor = vpos(sc.base(), sc).clamp(plot.y, plot.bottom());
    for j in 0..lines.ncat {
        let x = center(j);
        let values: Vec<f64> = (0..lines.tops.len()).filter_map(|i| top(i, j)).collect();
        if extras.drop_lines {
            for v in &values {
                ctx.vline(x, vpos(*v, sc).clamp(plot.y, plot.bottom()), floor, STOCK, 0.75);
            }
        }
        if extras.high_low_lines && values.len() >= 2 {
            let (lo, hi) = values.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)));
            ctx.vline(x, vpos(hi, sc).clamp(plot.y, plot.bottom()), vpos(lo, sc).clamp(plot.y, plot.bottom()), STOCK, 0.75);
        }
        if let Some(gap) = extras.up_down_bars
            && lines.tops.len() >= 2
            && let (Some(first), Some(last)) = (top(0, j), top(lines.tops.len() - 1, j))
        {
            // The bar is as wide as a slot less the gap, a share of the bar's own width.
            let w = lines.cw / (1.0 + f32::from(gap.min(500)) / 100.0);
            let (a, b) = (vpos(first, sc).clamp(plot.y, plot.bottom()), vpos(last, sc).clamp(plot.y, plot.bottom()));
            // Up bars (the last series above the first) are white, down bars dark, as Excel's default.
            let fill = if last >= first { WHITE } else { STOCK };
            ctx.rect(x - w / 2.0, a.min(b), w, (a - b).abs().max(0.75), fill, Some((STOCK, 0.75)));
        }
    }
}
