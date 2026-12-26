use std::borrow::Cow;

use turaexcel_model::{AxisTicks, DisplayUnits, LabelPosition, TickMark};

use super::legend::cat_label;
use super::{AXIS, AXIS_TITLE_SIZE, Chart, ChartData, Ctx, DARK_TEXT, Fmt, GRID, HAlign, LABEL_SIZE, PI, Prim, Rgba, Scale, TEXT, VAlign, WHITE};

#[derive(Clone, Copy, Debug)]
pub(super) struct Bx {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) w: f32,
    pub(super) h: f32,
}

impl Bx {
    pub(super) fn right(&self) -> f32 {
        self.x + self.w
    }
    pub(super) fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub(super) fn ok(&self) -> bool {
        self.w.is_finite() && self.h.is_finite() && self.w > 4.0 && self.h > 4.0
    }
    pub(super) fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub(super) fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

/// Text colour readable on `fill`.
pub(super) fn on(fill: Rgba) -> Rgba {
    let l = 0.299 * fill[0] as f32 + 0.587 * fill[1] as f32 + 0.114 * fill[2] as f32;
    if l < 150.0 { WHITE } else { DARK_TEXT }
}

pub(super) fn chart_title(chart: &Chart, data: &ChartData) -> Option<String> {
    match &chart.title {
        Some(t) => Some(t.trim().to_string()).filter(|t| !t.is_empty()),
        None if data.series.len() == 1 => data.series.first().map(|s| s.name.clone()).filter(|t| !t.is_empty()),
        None => None,
    }
}

pub(super) fn axis_titles(ctx: &mut Ctx, chart: &Chart, mut area: Bx) -> Bx {
    let lh = AXIS_TITLE_SIZE * 1.4 + 2.0;
    if let Some(t) = chart.x_title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        let t = ctx.fit(t, AXIS_TITLE_SIZE, area.w);
        ctx.text(area.cx(), area.bottom(), &t, AXIS_TITLE_SIZE, TEXT, (HAlign::Center, VAlign::Bottom));
        area.h -= lh;
    }
    if let Some(t) = chart.y_title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        let t = ctx.fit(t, AXIS_TITLE_SIZE, area.h);
        if !t.is_empty() {
            ctx.out.push(Prim::Text {
                x: area.x,
                y: area.cy(),
                text: t,
                size: AXIS_TITLE_SIZE,
                color: TEXT,
                bold: false,
                align: HAlign::Center,
                valign: VAlign::Top,
                rotation: -PI / 2.0,
            });
        }
        area.x += lh;
        area.w -= lh;
    }
    area
}

// ---------------------------------------------------------------- axes frame

/// The labels of a category axis, one per slot. Only the labels the axis measures or draws are
/// built, so a long series does not format or copy a label for every category.
#[derive(Clone, Copy)]
pub(super) enum Labels<'a> {
    /// A list of labels (histogram bins, sorted Pareto categories, box-and-whisker series).
    List(&'a [String]),
    /// `slots` slots: `data`'s category labels for the first `cats`, then `tail` (empty after a
    /// trendline forecast, "Total" for a waterfall's added total column).
    Cats { data: &'a ChartData, cats: usize, slots: usize, tail: &'a str },
    /// A date axis' slots (the list, then empty slots up to the count): only the non-empty
    /// labels are drawn, each where it doesn't overlap the one before.
    Sparse(&'a [String], usize),
}

impl<'a> Labels<'a> {
    /// The first `n` category labels of `data`.
    pub(super) fn cats(data: &'a ChartData, n: usize) -> Self {
        Labels::Cats { data, cats: n, slots: n, tail: "" }
    }
    pub(super) fn len(&self) -> usize {
        match self {
            Labels::List(l) => l.len(),
            Labels::Cats { slots, .. } => *slots,
            Labels::Sparse(l, slots) => l.len().max(*slots),
        }
    }
    /// Label of slot `j`.
    pub(super) fn get(&self, j: usize) -> Cow<'a, str> {
        match *self {
            Labels::List(l) | Labels::Sparse(l, _) => Cow::Borrowed(l.get(j).map_or("", String::as_str)),
            Labels::Cats { data, cats, tail, .. } => {
                if j < cats {
                    cat_label(data, j)
                } else {
                    Cow::Borrowed(tail)
                }
            }
        }
    }
    /// Widest of the first 2,000 labels at `size`.
    fn is_sparse(&self) -> bool {
        matches!(self, Labels::Sparse(..))
    }
    fn widest(&self, ctx: &Ctx, size: f32) -> f32 {
        (0..self.len().min(2000)).map(|j| ctx.tw(&self.get(j), size)).fold(0.0f32, f32::max)
    }
}

pub(super) enum CatAxis<'a> {
    /// Category labels and, for a multi-level axis, the outer levels (nearest the labels first;
    /// one entry per category, non-empty where a group starts; a missing entry counts as empty).
    Labels(Labels<'a>, &'a [&'a [String]]),
    /// A data table supplies the labels below a vertical chart. Its stub must clear the plot.
    Table(Labels<'a>, f32),
    Numeric(Scale, &'a Fmt),
}

/// Groups of an outer category level: `(first, end)` index pairs, a group starting at every
/// non-empty entry (and at the first category).
pub(super) fn level_groups(level: &[String], n: usize) -> Vec<(usize, usize)> {
    let mut starts: Vec<usize> = (0..n).filter(|&j| j == 0 || level.get(j).is_some_and(|t| !t.is_empty())).collect();
    starts.push(n);
    starts.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?))).collect()
}

pub(super) struct ValAxis<'a> {
    pub(super) scale: Scale,
    pub(super) fmt: &'a Fmt,
}

impl ValAxis<'_> {
    /// Tick values with their labels, the values divided by `div` (display units).
    fn labels(&self, div: f64) -> Vec<(f64, String)> {
        let div = if div.is_finite() && div > 0.0 { div } else { 1.0 };
        self.scale.ticks().into_iter().map(|v| (v, self.fmt.format(v / div, Some(self.scale.step / div)))).collect()
    }
}

/// Gridlines, tick marks and display units of a chart's axes (Format Axis).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Grid {
    /// Major gridlines across the value axis.
    pub(super) major: bool,
    /// Minor gridlines across the value axis.
    pub(super) minor: bool,
    /// The value axis' minor unit; `None` = a fifth of the major unit.
    pub(super) minor_step: Option<f64>,
    pub(super) value_ticks: AxisTicks,
    pub(super) cat_ticks: AxisTicks,
    /// The primary value axis' display units and whether their label shows.
    pub(super) units: Option<DisplayUnits>,
    pub(super) units_label: bool,
}

impl Grid {
    pub(super) fn of(chart: &Chart) -> Grid {
        let a = &chart.axes;
        Grid {
            major: chart.gridlines,
            minor: a.minor_gridlines,
            minor_step: a.value_minor,
            value_ticks: a.value_ticks,
            cat_ticks: a.category_ticks,
            units: a.display_units.filter(|u| u.divisor().is_finite() && u.divisor() > 0.0),
            units_label: !a.hide_units_label,
        }
    }
    fn divisor(&self) -> f64 {
        self.units.map_or(1.0, DisplayUnits::divisor)
    }
    /// Minor values of `scale` between its major ticks (none on a logarithmic axis; at most 500).
    fn minor_values(&self, scale: &Scale) -> Vec<f64> {
        let step = self.minor_step.filter(|m| m.is_finite() && *m > 0.0).unwrap_or(scale.step / 5.0);
        let span = scale.max - scale.min;
        if scale.log.is_some() || !(step > 0.0 && span.is_finite() && span > 0.0) || span / step > 500.0 {
            return Vec::new();
        }
        let n = (span / step + 1e-9).floor() as usize;
        let on_major = |v: f64| {
            let k = (v - scale.min) / scale.step;
            (k - k.round()).abs() < 1e-6
        };
        (1..=n).map(|i| scale.min + i as f64 * step).filter(|v| *v <= scale.max + step * 1e-9 && !on_major(*v)).collect()
    }
}

/// A tick mark across an axis line at `at` (along the axis), the axis line at `line`; `outward`
/// is the direction away from the plot (+1 or -1), `vertical` that the axis runs up and down.
fn tick(ctx: &mut Ctx, mark: Option<TickMark>, at: f32, line: f32, outward: f32, vertical: bool, len: f32) {
    let (a, b) = match mark {
        Some(TickMark::Outside) => (0.0, len),
        Some(TickMark::Inside) => (-len, 0.0),
        Some(TickMark::Cross) => (-len, len),
        _ => return,
    };
    let (p, q) = (line + a * outward, line + b * outward);
    if vertical {
        ctx.hline(p.min(q), p.max(q), at, AXIS, 0.75);
    } else {
        ctx.vline(at, p.min(q), p.max(q), AXIS, 0.75);
    }
}

const MAJOR_TICK: f32 = 4.0;
const MINOR_TICK: f32 = 2.0;
/// Minor gridlines: lighter than the major ones.
const MINOR_GRID: Rgba = [0xED, 0xED, 0xED, 0xFF];

/// The value axis' minor gridlines and its major and minor tick marks; `pos` places a value along
/// the axis, `line` is where the axis line stands and `outward` points away from the plot.
fn value_marks(ctx: &mut Ctx, g: &Grid, y: &ValAxis, plot: Bx, vertical: bool, ylabels: &[(f64, String)]) {
    let pos = |v: f64| if vertical { plot.bottom() - y.scale.frac(v) * plot.h } else { plot.x + y.scale.frac(v) * plot.w };
    let minors = if g.minor || g.value_ticks.minor.is_some() { g.minor_values(&y.scale) } else { Vec::new() };
    let (line, outward) = if vertical { (plot.x, -1.0) } else { (plot.bottom(), 1.0) };
    for v in &minors {
        let p = pos(*v);
        if g.minor {
            if vertical {
                ctx.hline(plot.x, plot.right(), p, MINOR_GRID, 0.5);
            } else {
                ctx.vline(p, plot.y, plot.bottom(), MINOR_GRID, 0.5);
            }
        }
        tick(ctx, g.value_ticks.minor, p, line, outward, vertical, MINOR_TICK);
    }
    for (v, _) in ylabels {
        tick(ctx, g.value_ticks.major, pos(*v), line, outward, vertical, MAJOR_TICK);
    }
}

/// A bar chart's units label below its value labels, and the value axis' marks.
fn horizontal_marks(ctx: &mut Ctx, g: &Grid, y: &ValAxis, plot: Bx, ylabels: &[(f64, String)], units: Option<&str>) {
    if let Some(u) = units {
        ctx.text(plot.right(), plot.bottom() + LABEL_SIZE * 1.4 + 4.0, u, LABEL_SIZE, TEXT, (HAlign::Right, VAlign::Top));
    }
    value_marks(ctx, g, y, plot, false, ylabels);
}

/// The units label ("Thousands") beside a vertical value axis, rotated, at the top of `area`;
/// returns the width it takes.
fn units_label(ctx: &mut Ctx, g: &Grid, area: Bx) -> f32 {
    let Some(u) = g.units.filter(|_| g.units_label) else { return 0.0 };
    ctx.out.push(Prim::Text {
        x: area.x,
        y: area.y + ctx.tw(&u.label(), LABEL_SIZE) / 2.0 + 2.0,
        text: u.label(),
        size: LABEL_SIZE,
        color: TEXT,
        bold: false,
        align: HAlign::Center,
        valign: VAlign::Top,
        rotation: -PI / 2.0,
    });
    LABEL_SIZE * 1.4
}

/// Draws a point's label `gap` away from `p`, moved back into `area` where it would stick out.
pub(super) fn point_label(ctx: &mut Ctx, area: Bx, p: [f32; 2], gap: f32, at: LabelPosition, text: &str) {
    let lines: Vec<String> = text.lines().map(|l| ctx.fit(l, LABEL_SIZE, area.w)).collect();
    let w = lines.iter().map(|l| ctx.tw(l, LABEL_SIZE)).fold(0.0f32, f32::max);
    let lh = LABEL_SIZE * 1.2;
    let h = lh * lines.len() as f32;
    let (dx, dy) = match at {
        LabelPosition::Auto | LabelPosition::Right | LabelPosition::BestFit => (gap + w / 2.0, 0.0),
        LabelPosition::Left => (-gap - w / 2.0, 0.0),
        // A point has no inside: the ends of a column are above and below it.
        LabelPosition::Above | LabelPosition::OutsideEnd | LabelPosition::InsideEnd => (0.0, -gap - h / 2.0),
        LabelPosition::Below | LabelPosition::InsideBase => (0.0, gap + h / 2.0),
        LabelPosition::Center => (0.0, 0.0),
    };
    // A label larger than the area starts at its edge.
    let x = (p[0] + dx).min(area.right() - w / 2.0).max(area.x + w / 2.0);
    let top = (p[1] + dy - h / 2.0).min(area.bottom() - h).max(area.y);
    for (i, line) in lines.iter().enumerate() {
        ctx.text(x, top + lh * (i as f32 + 0.5), line, LABEL_SIZE, TEXT, (HAlign::Center, VAlign::Middle));
    }
}

/// The category labels below a vertical chart's plot: every `k`th, or a date axis' labels.
fn category_labels(ctx: &mut Ctx, l: &Labels, plot: Bx, cw: f32, k: usize) {
    if l.is_sparse() {
        return sparse_labels(ctx, l, plot, cw);
    }
    for j in (0..l.len()).step_by(k.max(1)) {
        let t = ctx.fit(&l.get(j), LABEL_SIZE, cw * k as f32 - 2.0);
        ctx.text(plot.x + (j as f32 + 0.5) * cw, plot.bottom() + 3.0, &t, LABEL_SIZE, TEXT, (HAlign::Center, VAlign::Top));
    }
}

/// A date axis' labels below the plot: each non-empty one centred on its slot, left out where it
/// would overlap the label before.
fn sparse_labels(ctx: &mut Ctx, l: &Labels, plot: Bx, cw: f32) {
    let mut right = f32::NEG_INFINITY;
    for j in 0..l.len() {
        let t = l.get(j);
        if t.is_empty() {
            continue;
        }
        let w = ctx.tw(&t, LABEL_SIZE);
        let x = plot.x + (j as f32 + 0.5) * cw;
        if x - w / 2.0 < right + 4.0 {
            continue;
        }
        ctx.text(x, plot.bottom() + 3.0, &t, LABEL_SIZE, TEXT, (HAlign::Center, VAlign::Top));
        right = x + w / 2.0;
    }
}

/// Draws gridlines, axis labels and the category axis line; returns the plot rectangle.
pub(super) fn frame(ctx: &mut Ctx, area: Bx, cat: CatAxis, y: &ValAxis, y2: Option<&ValAxis>, horizontal: bool, g: Grid) -> Bx {
    let grid = g.major;
    let ls = LABEL_SIZE;
    let lh = ls * 1.4;
    let ylabels = y.labels(g.divisor());
    let stub = match &cat {
        CatAxis::Table(_, width) => *width,
        _ => 0.0,
    };
    let maxw = |ctx: &Ctx, l: &[(f64, String)]| l.iter().map(|(_, t)| ctx.tw(t, ls)).fold(0.0f32, f32::max);
    if !horizontal {
        let units_w = units_label(ctx, &g, area);
        let area = Bx { x: area.x + units_w, w: area.w - units_w, ..area };
        let left = (maxw(ctx, &ylabels) + 6.0).min(area.w * 0.4).max(stub);
        let y2labels = y2.map(|a| a.labels(1.0));
        let right = match (&y2labels, &cat) {
            (Some(l), _) => (maxw(ctx, l) + 6.0).min(area.w * 0.3),
            (None, CatAxis::Numeric(s, f)) => (ctx.tw(&f.format(s.max, Some(s.step)), ls) / 2.0).min(area.w * 0.2),
            _ => 4.0,
        };
        let levels = match &cat {
            CatAxis::Labels(_, o) => o.len() as f32,
            CatAxis::Numeric(..) | CatAxis::Table(..) => 0.0,
        };
        let plot = Bx { x: area.x + left, y: area.y + lh * 0.5, w: area.w - left - right, h: area.h - lh * 1.5 - 4.0 - lh * levels };
        if !plot.ok() {
            return plot;
        }
        value_marks(ctx, &g, y, plot, true, &ylabels);
        for (v, t) in &ylabels {
            let yy = plot.bottom() - y.scale.frac(*v) * plot.h;
            if grid {
                ctx.hline(plot.x, plot.right(), yy, GRID, 0.75);
            }
            ctx.text(plot.x - 4.0, yy, t, ls, TEXT, (HAlign::Right, VAlign::Middle));
        }
        if let (Some(a), Some(l)) = (y2, &y2labels) {
            for (v, t) in l {
                let yy = plot.bottom() - a.scale.frac(*v) * plot.h;
                ctx.text(plot.right() + 4.0, yy, t, ls, TEXT, (HAlign::Left, VAlign::Middle));
            }
        }
        // Where the category axis crosses the value axis (Format Axis), else at zero.
        let zero = y.scale.base();
        let y0 = plot.bottom() - y.scale.frac(zero) * plot.h;
        ctx.hline(plot.x, plot.right(), y0, AXIS, 0.75);
        match cat {
            CatAxis::Table(..) => {}
            CatAxis::Labels(l, outer) => {
                let n = l.len().max(1);
                let cw = plot.w / n as f32;
                let lw = l.widest(ctx, ls);
                let k = (((lw + 6.0) / cw.max(1e-3)).ceil() as usize).clamp(1, n);
                // Category tick marks stand between categories.
                for j in 0..=n.min(2000) {
                    tick(ctx, g.cat_ticks.major, plot.x + j as f32 * cw, y0, 1.0, false, MAJOR_TICK);
                }
                category_labels(ctx, &l, plot, cw, k);
                // Outer levels, one row each below the labels: a group's name centred under its
                // categories, and a separator at each group boundary down through the rows.
                for (i, level) in outer.iter().enumerate() {
                    let top = plot.bottom() + 3.0 + lh * (i as f32 + 1.0);
                    for (first, end) in level_groups(level, n) {
                        let (x0, x1) = (plot.x + first as f32 * cw, plot.x + end as f32 * cw);
                        if let Some(t) = level.get(first).filter(|t| !t.is_empty()) {
                            let t = ctx.fit(t, ls, x1 - x0 - 2.0);
                            ctx.text((x0 + x1) / 2.0, top, &t, ls, TEXT, (HAlign::Center, VAlign::Top));
                        }
                        if first > 0 {
                            ctx.vline(x0, plot.bottom(), top + lh - 2.0, AXIS, 0.75);
                        }
                    }
                    ctx.vline(plot.right(), plot.bottom(), top + lh - 2.0, AXIS, 0.75);
                }
            }
            CatAxis::Numeric(s, f) => {
                let ticks = s.ticks();
                let labels: Vec<String> = ticks.iter().map(|v| f.format(*v, Some(s.step))).collect();
                let lw = labels.iter().map(|t| ctx.tw(t, ls)).fold(0.0f32, f32::max);
                let slot = plot.w / ticks.len().max(1) as f32;
                let k = (((lw + 6.0) / slot.max(1e-3)).ceil() as usize).max(1);
                for v in &ticks {
                    tick(ctx, g.cat_ticks.major, plot.x + s.frac(*v) * plot.w, y0, 1.0, false, MAJOR_TICK);
                }
                for (v, t) in ticks.iter().zip(&labels).step_by(k) {
                    let xx = plot.x + s.frac(*v) * plot.w;
                    ctx.text(xx, plot.bottom() + 3.0, t, ls, TEXT, (HAlign::Center, VAlign::Top));
                }
                if s.min <= 0.0 && s.max >= 0.0 {
                    let xx = plot.x + s.frac(0.0) * plot.w;
                    ctx.vline(xx, plot.y, plot.bottom(), AXIS, 0.75);
                }
            }
        }
        plot
    } else {
        let (labels, outer): (Labels, &[&[String]]) = match cat {
            CatAxis::Labels(l, o) => (l, o),
            CatAxis::Table(l, _) => (l, &[]),
            CatAxis::Numeric(..) => (Labels::List(&[]), &[]),
        };
        let lw = (labels.widest(ctx, ls) + 6.0).min(area.w * 0.35);
        // Outer levels stand in columns left of the labels, each as wide as its longest name.
        let level_w: Vec<f32> =
            outer.iter().map(|l| (l.iter().take(2000).map(|t| ctx.tw(t, ls)).fold(0.0f32, f32::max) + 6.0).min(area.w * 0.15)).collect();
        let levels_w: f32 = level_w.iter().sum();
        let right = ylabels.last().map(|(_, t)| ctx.tw(t, ls) / 2.0).unwrap_or(0.0).min(area.w * 0.2) + 2.0;
        let left = (lw + levels_w).max(stub);
        let units = g.units.filter(|_| g.units_label).map(|u| u.label());
        let units_h = if units.is_some() { lh } else { 0.0 };
        let plot = Bx { x: area.x + left, y: area.y + 2.0, w: area.w - left - right, h: area.h - lh - 6.0 - units_h };
        if !plot.ok() {
            return plot;
        }
        horizontal_marks(ctx, &g, y, plot, &ylabels, units.as_deref());
        let vw = maxw(ctx, &ylabels);
        let slot = plot.w / ylabels.len().max(1) as f32;
        let k = (((vw + 6.0) / slot.max(1e-3)).ceil() as usize).max(1);
        for (i, (v, t)) in ylabels.iter().enumerate() {
            let xx = plot.x + y.scale.frac(*v) * plot.w;
            if grid {
                ctx.vline(xx, plot.y, plot.bottom(), GRID, 0.75);
            }
            if i % k == 0 {
                ctx.text(xx, plot.bottom() + 3.0, t, ls, TEXT, (HAlign::Center, VAlign::Top));
            }
        }
        // Where the category axis crosses the value axis (Format Axis), else at zero.
        let zero = y.scale.base();
        let x0 = plot.x + y.scale.frac(zero) * plot.w;
        ctx.vline(x0, plot.y, plot.bottom(), AXIS, 0.75);
        let n = labels.len().max(1);
        let ch = plot.h / n as f32;
        for j in 0..=n.min(2000) {
            tick(ctx, g.cat_ticks.major, plot.bottom() - j as f32 * ch, x0, -1.0, true, MAJOR_TICK);
        }
        let k = ((lh / ch.max(1e-3)).ceil() as usize).clamp(1, n);
        for j in (0..labels.len()).step_by(k) {
            let t = ctx.fit(&labels.get(j), ls, lw - 6.0);
            ctx.text(plot.x - 4.0, plot.bottom() - (j as f32 + 0.5) * ch, &t, ls, TEXT, (HAlign::Right, VAlign::Middle));
        }
        // Outer levels: a group's name centred beside its categories, separators at the
        // boundaries running right to the axis.
        let mut x1 = plot.x - lw;
        for (level, w) in outer.iter().zip(&level_w) {
            let x0 = x1 - w;
            for (first, end) in level_groups(level, n) {
                let (y0, y1) = (plot.bottom() - end as f32 * ch, plot.bottom() - first as f32 * ch);
                if let Some(t) = level.get(first).filter(|t| !t.is_empty()) {
                    let t = ctx.fit(t, ls, w - 4.0);
                    ctx.text((x0 + x1) / 2.0, (y0 + y1) / 2.0, &t, ls, TEXT, (HAlign::Center, VAlign::Middle));
                }
                if first > 0 {
                    ctx.hline(x0, plot.x, y1, AXIS, 0.75);
                }
            }
            ctx.hline(x0, plot.x, plot.y, AXIS, 0.75);
            x1 = x0;
        }
        plot
    }
}

pub(super) fn value_range(it: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    it.fold(None, |acc, v| match acc {
        None => Some((v, v)),
        Some((a, b)) => Some((a.min(v), b.max(v))),
    })
}
