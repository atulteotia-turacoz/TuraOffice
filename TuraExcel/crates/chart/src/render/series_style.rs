//! Drawing a series' own formatting: its line (clipped at the plot area), markers, error bars and
//! data label text.

use std::collections::HashSet;

use turaexcel_model::{DataLabelOptions, MarkerSymbol};

use super::frame::Bx;
use super::lines::draw_runs;
use super::{Ctx, Fmt, Prim, Rgba, WHITE};
use crate::render::MAX_MARKERS;
use crate::{MarkerStyle, SeriesData};

/// The part of segment `a`–`b` inside `r` (Liang–Barsky), if any.
pub(super) fn clip_segment(a: [f32; 2], b: [f32; 2], r: Bx) -> Option<([f32; 2], [f32; 2])> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [(-dx, a[0] - r.x), (dx, r.right() - a[0]), (-dy, a[1] - r.y), (dy, r.bottom() - a[1])] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
            continue;
        }
        let t = q / p;
        if p < 0.0 {
            t0 = t0.max(t);
        } else {
            t1 = t1.min(t);
        }
        if t0 > t1 {
            return None;
        }
    }
    Some(([a[0] + t0 * dx, a[1] + t0 * dy], [a[0] + t1 * dx, a[1] + t1 * dy]))
}

/// The runs of a line through `pts` (`None` = a gap) cut at the edges of `plot`: a segment that
/// leaves the plot area stops at its edge and the line resumes where it comes back, as Excel
/// draws a line through points beyond a fixed axis bound.
pub(super) fn clip_runs(pts: &[Option<[f32; 2]>], plot: Bx) -> Vec<Option<[f32; 2]>> {
    let mut out: Vec<Option<[f32; 2]>> = Vec::with_capacity(pts.len() + 2);
    for w in pts.windows(2) {
        let (Some(Some(a)), Some(Some(b))) = (w.first(), w.get(1)) else {
            if out.last().is_some_and(Option::is_some) {
                out.push(None);
            }
            continue;
        };
        let Some((ca, cb)) = clip_segment(*a, *b, plot) else {
            if out.last().is_some_and(Option::is_some) {
                out.push(None);
            }
            continue;
        };
        let joined = out.last().copied().flatten().is_some_and(|l| (l[0] - ca[0]).abs() < 1e-3 && (l[1] - ca[1]).abs() < 1e-3);
        if !joined {
            if out.last().is_some_and(Option::is_some) {
                out.push(None);
            }
            out.push(Some(ca));
        }
        out.push(Some(cb));
    }
    out
}

/// Draws a series' line through `pts` in its own colour, width and dash, cut at the plot area
/// when `clip` is set. A series with no line draws nothing.
pub(super) fn series_line(ctx: &mut Ctx, pts: &[Option<[f32; 2]>], s: &SeriesData, width: f32, smooth: Option<Bx>, plot: Option<Bx>) {
    let st = &s.style;
    if st.no_line {
        return;
    }
    let color = st.line.unwrap_or(s.color);
    let width = st.line_width.map_or(width, |w| w.max(0.25));
    let clipped;
    let pts = match plot {
        Some(p) => {
            clipped = clip_runs(pts, p);
            &clipped[..]
        }
        None => pts,
    };
    let start = ctx.out.len();
    draw_runs(ctx, pts, color, width, smooth);
    if st.dashed {
        for p in ctx.out.iter_mut().skip(start) {
            if let Prim::Line { dash, .. } = p {
                *dash = true;
            }
        }
    }
}

/// Draws one marker of `m` at `p`; `color` is the series' colour for automatic parts.
pub(super) fn marker(ctx: &mut Ctx, p: [f32; 2], m: &MarkerStyle, color: Rgba) {
    let r = m.size / 2.0;
    let fill = m.fill.unwrap_or(color);
    let line = m.line.unwrap_or(match m.symbol {
        MarkerSymbol::X | MarkerSymbol::Plus | MarkerSymbol::Star | MarkerSymbol::Dash => color,
        _ => WHITE,
    });
    let [x, y] = p;
    let stroke = Some((line, 0.75));
    match m.symbol {
        MarkerSymbol::None => {}
        MarkerSymbol::Auto | MarkerSymbol::Circle => ctx.out.push(Prim::Circle { cx: x, cy: y, r, fill: Some(fill), stroke }),
        MarkerSymbol::Dot => ctx.out.push(Prim::Circle { cx: x, cy: y, r: r * 0.5, fill: Some(fill), stroke: None }),
        MarkerSymbol::Square => ctx.out.push(Prim::Rect { x: x - r, y: y - r, w: 2.0 * r, h: 2.0 * r, fill: Some(fill), stroke, radius: 0.0 }),
        MarkerSymbol::Diamond => ctx.out.push(Prim::Polygon { pts: vec![[x, y - r], [x + r, y], [x, y + r], [x - r, y]], fill, stroke }),
        MarkerSymbol::Triangle => ctx.out.push(Prim::Polygon { pts: vec![[x, y - r], [x + r, y + r], [x - r, y + r]], fill, stroke }),
        MarkerSymbol::Dash => ctx.line(vec![[x - r, y], [x + r, y]], line, 1.5),
        MarkerSymbol::Plus => {
            ctx.line(vec![[x - r, y], [x + r, y]], line, 1.0);
            ctx.line(vec![[x, y - r], [x, y + r]], line, 1.0);
        }
        MarkerSymbol::X => {
            ctx.line(vec![[x - r, y - r], [x + r, y + r]], line, 1.0);
            ctx.line(vec![[x - r, y + r], [x + r, y - r]], line, 1.0);
        }
        MarkerSymbol::Star => {
            ctx.line(vec![[x - r, y - r], [x + r, y + r]], line, 1.0);
            ctx.line(vec![[x - r, y + r], [x + r, y - r]], line, 1.0);
            ctx.line(vec![[x, y - r], [x, y + r]], line, 1.0);
        }
    }
}

/// The automatic marker: a circle 7 points across in the series' colour.
fn auto_marker() -> MarkerStyle {
    MarkerStyle { symbol: MarkerSymbol::Circle, size: 7.0, fill: None, line: None }
}

/// Draws the markers of a series at `pts` (point `j` at `pts[j]`): its own, a point's own, or with
/// `auto` the chart type's circles. Markers outside `plot` are left out.
pub(super) fn series_markers(ctx: &mut Ctx, pts: &[Option<[f32; 2]>], s: &SeriesData, auto: bool, plot: Bx) {
    let own = s.style.marker.clone();
    if own.is_none() && !auto && s.style.points.iter().all(|p| p.marker.is_none()) {
        return;
    }
    let inside = |p: [f32; 2]| p[0] >= plot.x - 0.5 && p[0] <= plot.right() + 0.5 && p[1] >= plot.y - 0.5 && p[1] <= plot.bottom() + 0.5;
    let mut seen = HashSet::new();
    for (j, p) in pts.iter().enumerate() {
        let Some(p) = p.filter(|p| inside(*p)) else { continue };
        if seen.len() >= MAX_MARKERS {
            break;
        }
        let m = match s.style.point(j).and_then(|pt| pt.marker.clone()) {
            Some(m) => m,
            None => match &own {
                Some(m) => m.clone(),
                None if auto => auto_marker(),
                None => continue,
            },
        };
        let m = if m.symbol == MarkerSymbol::Auto { MarkerStyle { symbol: MarkerSymbol::Circle, ..m } } else { m };
        if seen.insert(((p[0] * 0.5) as i32, (p[1] * 0.5) as i32)) {
            marker(ctx, p, &m, s.color);
        }
    }
}

/// An error bar from `a` to `b`, with end caps across it when `cap` is set.
pub(super) fn error_bar(ctx: &mut Ctx, a: [f32; 2], b: [f32; 2], cap: bool, color: Rgba) {
    ctx.line(vec![a, b], color, 0.75);
    if !cap {
        return;
    }
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-3 {
        return;
    }
    // Caps 6 points wide, square to the bar.
    let (nx, ny) = (-dy / len * 3.0, dx / len * 3.0);
    for e in [a, b] {
        ctx.line(vec![[e[0] - nx, e[1] - ny], [e[0] + nx, e[1] + ny]], color, 0.75);
    }
}

/// The text of a data label that shows what `o` asks for: the series name, the category, the
/// value (in the label's number format or `fmt`) and the share of `total`, in that order, joined
/// by the separator (", " unless set).
pub(super) fn label_text(o: &DataLabelOptions, v: f64, category: &str, series: &str, total: f64, fmt: &Fmt) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(4);
    if o.series_name {
        parts.push(series.to_string());
    }
    if o.category {
        parts.push(category.to_string());
    }
    if o.value {
        parts.push(match o.number_format.as_deref() {
            Some(code) => Fmt::new(code).format(v, None),
            None => fmt.format(v, None),
        });
    }
    if o.percentage {
        let share = if total != 0.0 && total.is_finite() { v / total } else { 0.0 };
        parts.push(Fmt::new("0%").format(share, None));
    }
    parts.join(o.separator.as_deref().unwrap_or(", "))
}
