use super::frame::{Bx, CatAxis, Grid, Labels, ValAxis, frame, on, point_label, value_range};
use super::lines::decimate_area;
use super::series_style::{clip_segment, error_bar, label_text, series_line, series_markers};
use super::trend::{draw_trend_labels, draw_trendlines, max_backward, max_forward, max_forward_slots, supports_trendline};
use super::{
    Chart, ChartData, ChartKind, Ctx, Fmt, HAlign, LABEL_SIZE, MAX_LABELS, MAX_LINE_PTS, MAX_MARKERS, MAX_POINTS, MIN_BAR_PX, Prim, Rgba, Scale,
    SeriesData, TEXT, VAlign, WHITE, clean, nice_scale,
};
use crate::axis::{fixed_scale, value_scale};

// ---------------------------------------------------------------- cartesian (column/bar/line/area/combo)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fam {
    Col,
    ColStack,
    Col100,
    Line,
    LineStack,
    Line100,
    Area,
    AreaStack,
    Area100,
}

/// Stack accumulator: (axis, family) key with positive and negative running sums.
type Stack = ((bool, Fam), Vec<f64>, Vec<f64>);

fn family(k: ChartKind) -> Fam {
    use ChartKind::*;
    match k {
        ColumnStacked | BarStacked => Fam::ColStack,
        ColumnStacked100 | BarStacked100 => Fam::Col100,
        Line | LineMarkers | Scatter | ScatterLines | Radar | Stock => Fam::Line,
        LineStacked => Fam::LineStack,
        LineStacked100 | LineStacked100Markers => Fam::Line100,
        Area => Fam::Area,
        AreaStacked => Fam::AreaStack,
        AreaStacked100 => Fam::Area100,
        _ => Fam::Col,
    }
}

/// Families stacked to 100%: each category's values are shares of its total.
fn is_100(f: Fam) -> bool {
    matches!(f, Fam::Col100 | Fam::Line100 | Fam::Area100)
}

fn is_col(f: Fam) -> bool {
    matches!(f, Fam::Col | Fam::ColStack | Fam::Col100)
}

fn is_line(f: Fam) -> bool {
    matches!(f, Fam::Line | Fam::LineStack | Fam::Line100)
}

/// Line kinds that draw a marker at each point.
fn has_markers(k: ChartKind) -> bool {
    matches!(k, ChartKind::LineMarkers | ChartKind::LineStacked100Markers)
}

/// Stroke widths for explicitly selected Excel chart styles.
fn line_style_width(style: u32) -> f32 {
    match style {
        1 => 3.0,
        9 => 5.0,
        _ => 2.25,
    }
}

/// Bars that fall into one pixel column, merged: extent along the category axis (`a0..=a1`, the
/// bars' start positions) and along the value axis (`lo..hi`).
struct BarRun {
    bucket: f32,
    a0: f32,
    a1: f32,
    lo: f32,
    hi: f32,
    /// More than one bar was merged.
    merged: bool,
}

impl BarRun {
    /// Starts a single-bar run at `pos` spanning `lo..hi`.
    fn new(pos: f32, lo: f32, hi: f32) -> Self {
        BarRun { bucket: pos.floor(), a0: pos, a1: pos, lo, hi, merged: false }
    }
    /// Whether `lo..hi` touches the run's value span; a disjoint bar would be joined by a filled gap.
    fn touches(&self, lo: f32, hi: f32) -> bool {
        lo <= self.hi && hi >= self.lo
    }
    /// Extends the merged run to cover `pos` and `lo..hi`.
    fn add(&mut self, pos: f32, lo: f32, hi: f32) {
        self.merged = true;
        self.a0 = self.a0.min(pos);
        self.a1 = self.a1.max(pos);
        self.lo = self.lo.min(lo);
        self.hi = self.hi.max(hi);
    }
    /// `band` is the part of the pixel column reserved for this series (`start`, `len`): in a
    /// clustered chart a merged run stays inside it, so the other series keep a visible strip.
    fn draw(&self, ctx: &mut Ctx, bw: f32, horizontal: bool, color: Rgba, band: Option<(f32, f32)>) {
        let (a0, along) = match band {
            Some((start, len)) if self.merged => (self.bucket + start, len),
            _ => (self.a0, self.a1 - self.a0 + bw),
        };
        if horizontal {
            ctx.rect(self.lo, a0, self.hi - self.lo, along, color, None);
        } else {
            ctx.rect(a0, self.lo, along, self.hi - self.lo, color, None);
        }
    }
}

/// Whether bars of width `bw` are merged per pixel column (never when they carry data labels).
fn merge_hairlines(bw: f32, labels_on: bool) -> bool {
    bw < MIN_BAR_PX && !labels_on
}

/// Draws the bars of one series: a rectangle each, or, for hairline bars, one merged [`BarRun`]
/// per pixel column.
struct BarSink {
    run: Option<BarRun>,
    bw: f32,
    horizontal: bool,
    color: Rgba,
    stroke: Option<(Rgba, f32)>,
    nslots: f32,
    k: f32,
}

impl BarSink {
    /// Creates a bar emitter for series slot `k` of `nslots`.
    fn new(bw: f32, horizontal: bool, color: Rgba, stroke: Option<(Rgba, f32)>, nslots: f32, k: f32) -> Self {
        BarSink { run: None, bw, horizontal, color, stroke, nslots, k }
    }
    /// Start of this series' slot along the category axis, for the category centered at `c`.
    fn pos(&self, c: f32) -> f32 {
        if self.horizontal { c + self.nslots * self.bw / 2.0 - (self.k + 1.0) * self.bw } else { c - self.nslots * self.bw / 2.0 + self.k * self.bw }
    }
    /// This series' strip of a pixel column (offset, length) when the columns hold several
    /// clustered series, in the direction the slots run.
    fn band(&self) -> Option<(f32, f32)> {
        (self.nslots > 1.0).then(|| {
            let idx = if self.horizontal { self.nslots - 1.0 - self.k } else { self.k };
            (idx / self.nslots, 1.0 / self.nslots)
        })
    }
    /// Draws the bar at category center `c` spanning `lo..lo + len` on the value axis, or, when
    /// `merge` is set, adds it to the current run.
    fn bar(&mut self, ctx: &mut Ctx, merge: bool, c: f32, lo: f32, len: f32) {
        let pos = self.pos(c);
        let band = self.band();
        if !merge {
            let (x, y, w, h) = if self.horizontal { (lo, pos, len, self.bw) } else { (pos, lo, self.bw, len) };
            // Omit the outline when a bar is no wider/taller than the stroke, so the inner fill never disappears.
            let stroke = self.stroke.filter(|(_, sw)| w > *sw && h > *sw);
            ctx.rect(x, y, w, h, self.color, stroke);
            return;
        }
        match &mut self.run {
            Some(m) if m.bucket == pos.floor() && m.touches(lo, lo + len) => m.add(pos, lo, lo + len),
            run => {
                if let Some(m) = run.replace(BarRun::new(pos, lo, lo + len)) {
                    m.draw(ctx, self.bw, self.horizontal, self.color, band);
                }
            }
        }
    }
    /// Flushes any pending hairline bar run at the end of the series.
    fn finish(self, ctx: &mut Ctx) {
        let band = self.band();
        if let Some(m) = self.run {
            m.draw(ctx, self.bw, self.horizontal, self.color, band);
        }
    }
}

fn series_spans(data: &ChartData, fams: &[Fam], sec: &[bool], ncat: usize) -> Vec<Vec<Option<(f64, f64)>>> {
    // Totals for 100% stacking, per axis and family (100% columns, lines and areas stack apart).
    let mut totals: Vec<((bool, Fam), Vec<f64>)> = Vec::new();
    for (i, s) in data.series.iter().enumerate() {
        let fam = fams.get(i).copied().unwrap_or(Fam::Col);
        if is_100(fam) {
            let key = (sec.get(i).copied().unwrap_or(false), fam);
            let p = match totals.iter().position(|(k, _)| *k == key) {
                Some(p) => p,
                None => {
                    totals.push((key, vec![0.0; ncat]));
                    totals.len() - 1
                }
            };
            for (j, v) in s.values.iter().take(ncat).enumerate() {
                if let (Some(v), Some(t)) = (v, totals.get_mut(p).and_then(|(_, t)| t.get_mut(j))) {
                    *t += v.abs();
                }
            }
        }
    }
    // A value's share of its category's total, for the 100% families.
    let share = |key: (bool, Fam), j: usize, v: f64| {
        let t = totals.iter().find(|(k, _)| *k == key).and_then(|(_, t)| t.get(j)).copied().unwrap_or(0.0);
        if t > 0.0 { v / t } else { 0.0 }
    };
    // Stack accumulators keyed by (axis, family): positive and negative running sums.
    let mut stacks: Vec<Stack> = Vec::new();
    let mut spans: Vec<Vec<Option<(f64, f64)>>> = Vec::with_capacity(data.series.len());
    for (i, s) in data.series.iter().enumerate() {
        let fam = fams.get(i).copied().unwrap_or(Fam::Col);
        let a = sec.get(i).copied().unwrap_or(false);
        let stacked = matches!(fam, Fam::ColStack | Fam::Col100 | Fam::LineStack | Fam::Line100 | Fam::AreaStack | Fam::Area100);
        let key = (a, fam);
        let si = if stacked {
            match stacks.iter().position(|(k, _, _)| *k == key) {
                Some(p) => Some(p),
                None => {
                    stacks.push((key, vec![0.0; ncat], vec![0.0; ncat]));
                    Some(stacks.len() - 1)
                }
            }
        } else {
            None
        };
        // A series without values has no spans: 255 empty series over 20,000 categories would
        // otherwise fill ~5 million entries.
        let n = if s.values.is_empty() { 0 } else { ncat };
        let mut row = Vec::with_capacity(n);
        for j in 0..n {
            let v = s.values.get(j).copied().flatten();
            let span = match (si.and_then(|p| stacks.get_mut(p)), fam) {
                (Some((_, pos, neg)), Fam::ColStack | Fam::Col100) => v.and_then(|v| {
                    let v = if fam == Fam::Col100 { share(key, j, v) } else { v };
                    let acc = if v >= 0.0 { pos.get_mut(j) } else { neg.get_mut(j) }?;
                    let base = *acc;
                    *acc += v;
                    Some((base, *acc))
                }),
                (Some((_, pos, _)), _) => {
                    let v = v.unwrap_or(0.0);
                    let v = if is_100(fam) { share(key, j, v) } else { v };
                    pos.get_mut(j).map(|acc| {
                        let base = *acc;
                        *acc = clean(*acc + v);
                        (base, *acc)
                    })
                }
                (None, _) => v.map(|v| (0.0, v)),
            };
            row.push(span);
        }
        spans.push(row);
    }

    spans
}

fn axis_scales(chart: &Chart, data: &ChartData, fams: &[Fam], sec: &[bool], spans: &[Vec<Option<(f64, f64)>>]) -> Vec<(Scale, Fmt)> {
    // Axis scales.
    let mut axes: Vec<(Scale, Fmt)> = Vec::new();
    for axis in [false, true] {
        let members: Vec<usize> = (0..data.series.len()).filter(|i| sec.get(*i).copied().unwrap_or(false) == axis).collect();
        if members.is_empty() {
            continue;
        }
        let force_zero = members.iter().any(|i| fams.get(*i).is_some_and(|f| !is_line(*f)));
        let all100 = members.iter().all(|i| fams.get(*i).is_some_and(|f| is_100(*f)));
        let range = value_range(members.iter().flat_map(|i| {
            let line = fams.get(*i).is_some_and(|f| is_line(*f));
            // Lines contribute only their top value, bars both ends (no per-point `Vec`).
            spans.get(*i).into_iter().flatten().flatten().flat_map(move |(b, t)| [*b, *t].into_iter().skip(usize::from(line)))
        }));
        let (lo, hi) = range.unwrap_or((0.0, 0.0));
        let (scale, fmt) = if all100 {
            let s = Scale::linear(if lo < -1e-9 { -1.0 } else { 0.0 }, if hi > 1e-9 || lo >= -1e-9 { 1.0 } else { 0.0 }, 0.2);
            (if axis { s } else { fixed_scale(s, &chart.axes.value) }, Fmt::new("0%"))
        } else {
            let code = members.first().and_then(|i| data.series.get(*i)).map(|s| s.number_format.as_str()).unwrap_or("General");
            // The primary value axis' own bounds, major unit, scale and order (Format Axis).
            (if axis { nice_scale(lo, hi, force_zero) } else { value_scale(lo, hi, force_zero, &chart.axes.value) }, Fmt::new(code))
        };
        let fmt = if axis { fmt } else { chart.axes.value_format.as_deref().map_or(fmt, Fmt::new) };
        axes.push((scale, fmt));
        if !axis && sec.iter().all(|s| !s) {
            break;
        }
    }
    axes
}

fn column_slots(fams: &[Fam], sec: &[bool]) -> (Vec<usize>, f32) {
    // Column slots: each clustered series gets one, each stack group shares one.
    let mut slot_keys: Vec<(bool, Fam, usize)> = Vec::new();
    let mut slot_of = vec![0usize; fams.len()];
    for (i, f) in fams.iter().enumerate() {
        if !is_col(*f) {
            continue;
        }
        let a = sec.get(i).copied().unwrap_or(false);
        let key = if *f == Fam::Col { (a, *f, i) } else { (a, *f, usize::MAX) };
        let k = match slot_keys.iter().position(|k| *k == key) {
            Some(p) => p,
            None => {
                slot_keys.push(key);
                slot_keys.len() - 1
            }
        };
        if let Some(s) = slot_of.get_mut(i) {
            *s = k;
        }
    }
    (slot_of, slot_keys.len().max(1) as f32)
}

/// Renders Cartesian column, bar, line, area, and combination charts.
///
/// Resolves series families and their axes, calculates stacking and
/// category positions, and draws the corresponding primitives.
/// Explicit chart style 9 adds white outlines to column and bar
/// rectangles, including stacked and 100%-stacked variants.
pub(super) fn cartesian(ctx: &mut Ctx, chart: &Chart, data: &ChartData, area: Bx, horizontal: bool) {
    // `render` has cut every series and the category list to the chart's point budget.
    let ncat = data.categories.len().max(data.series.iter().map(|s| s.values.len()).max().unwrap_or(0));
    if ncat == 0 {
        return;
    }
    let (data, ncat, dated) = laid_out(chart, data, ncat);
    let data = data.as_ref();
    let kinds: Vec<ChartKind> = data.series.iter().map(|s| if horizontal { chart.kind } else { s.kind }).collect();
    let fams: Vec<Fam> = kinds.iter().map(|k| family(*k)).collect();
    let any_primary = data.series.iter().any(|s| !s.secondary);
    let sec: Vec<bool> = data.series.iter().map(|s| s.secondary && any_primary && !horizontal).collect();

    let spans = series_spans(data, &fams, &sec, ncat);

    let axes = axis_scales(chart, data, &fams, &sec, &spans);
    let Some((s1, f1)) = axes.first() else { return };
    let y1 = ValAxis { scale: *s1, fmt: f1 };
    let y2 = axes.get(1).map(|(s, f)| ValAxis { scale: *s, fmt: f });
    // A forward forecast on a category axis adds empty category slots after the data.
    let fwd = data
        .series
        .iter()
        .enumerate()
        .filter(|(i, _)| kinds.get(*i).is_some_and(|k| supports_trendline(*k)))
        .map(|(_, s)| max_forward(s))
        .fold(0.0, f64::max);
    let ncat_slots = ncat.saturating_add(fwd.min(max_forward_slots(ncat)).ceil() as usize).min(MAX_POINTS.max(ncat));
    // Forecast slots have no label; only the labels the axis draws are built.
    let labels = axis_labels(data, ncat, ncat_slots, dated);
    // Outer levels cut to the slots (forecast slots stay in the last group: a missing entry
    // starts no group).
    let outer: Vec<&[String]> = data.category_levels.iter().map(|l| l.get(..ncat_slots).unwrap_or(l)).collect();
    let (area, table) = super::table::reserve(ctx, chart, data, area, ncat_slots);
    let category_axis = super::table::category_axis(&table, labels, &outer);
    let plot = frame(ctx, area, category_axis, &y1, y2.as_ref(), horizontal, Grid::of(chart));
    if !plot.ok() {
        return;
    }
    let scale_of = |i: usize| -> Scale { if sec.get(i).copied().unwrap_or(false) { y2.as_ref().map(|a| a.scale).unwrap_or(*s1) } else { *s1 } };
    let cat_len = if horizontal { plot.h } else { plot.w };
    let cw = cat_len / ncat_slots as f32;
    let center = |j: usize| if horizontal { plot.bottom() - (j as f32 + 0.5) * cw } else { plot.x + (j as f32 + 0.5) * cw };
    // With fixed bounds, columns and areas beyond them stop at the plot area's edge, and lines
    // are cut there, as Excel clips them.
    let clip = !chart.axes.value.is_auto();
    let vpos_raw = |v: f64, sc: &Scale| {
        let f = sc.frac(v);
        if horizontal { plot.x + f * plot.w } else { plot.bottom() - f * plot.h }
    };
    let vpos = |v: f64, sc: &Scale| {
        let f = if clip { sc.frac(v).clamp(0.0, 1.0) } else { sc.frac(v) };
        if horizontal { plot.x + f * plot.w } else { plot.bottom() - f * plot.h }
    };
    let cat_names: Vec<String> = (0..ncat).map(|j| super::legend::cat_label(data, j).into_owned()).collect();

    let (slot_of, nslots) = column_slots(&fams, &sec);
    let bw = cw / (nslots + 1.5);
    // Area labels wait until every area is filled, so a later (stacked) area can't paint over them.
    let mut area_labels = Vec::new();

    // Areas first, then columns, then lines on top.
    for pass in 0..3 {
        if pass == 2 {
            // A line chart's up/down bars, drop lines and high-low lines, under the lines.
            line_extras(ctx, chart, (&fams, &sec, &spans), (*s1, ncat, cw, horizontal), plot, &center, &vpos);
        }
        for (i, s) in data.series.iter().enumerate() {
            let fam = fams.get(i).copied().unwrap_or(Fam::Col);
            let want = match pass {
                0 => matches!(fam, Fam::Area | Fam::AreaStack | Fam::Area100),
                1 => is_col(fam),
                _ => is_line(fam),
            };
            if !want {
                continue;
            }
            let sc = scale_of(i);
            let fmt = Fmt::new(&s.number_format);
            let own_labels = s.style.labels.as_ref();
            let labels_on = (chart.data_labels || s.cell_labels.is_some() || own_labels.is_some()) && ncat <= MAX_LABELS;
            let total: f64 = s.values.iter().flatten().sum();
            let label = |j: usize, v: f64| match (s.cell_label(j), own_labels) {
                (Some(t), _) => t.to_string(),
                (None, Some(o)) => label_text(o, v, cat_names.get(j).map_or("", String::as_str), &s.name, total, &fmt),
                (None, None) => fmt.format(v, None),
            };
            let row = match spans.get(i) {
                Some(r) => r,
                None => continue,
            };
            match pass {
                0 => {
                    let mut top = Vec::with_capacity(ncat * 2);
                    let mut base = Vec::with_capacity(ncat);
                    for (j, sp) in row.iter().enumerate() {
                        let (b, t) = sp.unwrap_or((0.0, 0.0));
                        let c = center(j);
                        top.push([c, vpos(t, &sc)]);
                        base.push([c, vpos(b, &sc)]);
                        // Source values (not stack totals), just above the top edge like the line labels.
                        if labels_on
                            && sp.is_some()
                            && let Some(v) = s.values.get(j).copied().flatten()
                        {
                            area_labels.push((c, vpos(t, &sc) - 5.0, label(j, v)));
                        }
                    }
                    if top.len() == 1 {
                        // A single point: give it some width.
                        if let (Some(t), Some(b)) = (top.first().copied(), base.first().copied()) {
                            top = vec![[t[0] - cw * 0.3, t[1]], [t[0] + cw * 0.3, t[1]]];
                            base = vec![[b[0] - cw * 0.3, b[1]], [b[0] + cw * 0.3, b[1]]];
                        }
                    }
                    let poly = decimate_area(top, base, MAX_LINE_PTS * 2);
                    if poly.len() >= 3 {
                        ctx.out.push(Prim::Polygon { pts: poly, fill: s.color, stroke: None });
                    }
                }
                1 => {
                    let k = slot_of.get(i).copied().unwrap_or(0) as f32;
                    // Hairline bars are merged per pixel column (their envelope is what shows).
                    let cull = merge_hairlines(bw, labels_on);
                    let stroke = (chart.style == 9).then_some((WHITE, 1.0));
                    let mut sink = BarSink::new(bw, horizontal, s.color, stroke, nslots, k);
                    let st = &s.style;
                    let styled = st.no_fill || st.line.is_some() || st.no_line || st.line_width.is_some() || !st.points.is_empty();
                    for (j, sp) in row.iter().enumerate() {
                        let Some((b, t)) = sp else { continue };
                        // A column grows from where the category axis crosses (Format Axis),
                        // the start of a logarithmic axis, or zero.
                        let b = if *b == 0.0 && (fam == Fam::Col || sc.log.is_some()) { sc.base() } else { *b };
                        let (pb, pt) = (vpos(b, &sc), vpos(*t, &sc));
                        let c = center(j);
                        let lo = pb.min(pt);
                        let len = (pb - pt).abs();
                        if styled && !cull {
                            let pos = sink.pos(c);
                            let rect = if horizontal { [lo, pos, len, bw] } else { [pos, lo, bw, len] };
                            styled_bar(ctx, s, j, rect, stroke);
                        } else {
                            sink.bar(ctx, cull, c, lo, len);
                        }
                        if labels_on && let Some(v) = s.values.get(j).copied().flatten() {
                            let t = label(j, v);
                            let stacked = fam != Fam::Col;
                            let mid = (pb + pt) / 2.0;
                            if horizontal {
                                let y = c + nslots * bw / 2.0 - (k + 0.5) * bw;
                                if stacked {
                                    ctx.text(mid, y, &t, LABEL_SIZE, on(s.color), (HAlign::Center, VAlign::Middle));
                                } else if v >= 0.0 {
                                    ctx.text(pb.max(pt) + 3.0, y, &t, LABEL_SIZE, TEXT, (HAlign::Left, VAlign::Middle));
                                } else {
                                    ctx.text(lo - 3.0, y, &t, LABEL_SIZE, TEXT, (HAlign::Right, VAlign::Middle));
                                }
                            } else {
                                let x = c - nslots * bw / 2.0 + (k + 0.5) * bw;
                                if stacked {
                                    ctx.text(x, mid, &t, LABEL_SIZE, on(s.color), (HAlign::Center, VAlign::Middle));
                                } else if v >= 0.0 {
                                    ctx.text(x, lo - 2.0, &t, LABEL_SIZE, TEXT, (HAlign::Center, VAlign::Bottom));
                                } else {
                                    ctx.text(x, lo + len + 2.0, &t, LABEL_SIZE, TEXT, (HAlign::Center, VAlign::Top));
                                }
                            }
                        }
                    }
                    // Error bars (if any) across each column's middle.
                    let mids: Vec<Option<f32>> =
                        s.style.error_bars.first().map_or_else(Vec::new, |_| (0..row.len()).map(|j| Some(sink.pos(center(j)) + bw / 2.0)).collect());
                    value_error_bars(ctx, s, &mids, &|v| vpos(v, &sc), horizontal);
                    sink.finish(ctx);
                }
                _ => {
                    // Values a logarithmic axis can't show (zero and below) leave a gap.
                    let shown = |t: f64| sc.log.is_none() || t > 0.0;
                    let pts: Vec<Option<[f32; 2]>> =
                        row.iter().enumerate().map(|(j, sp)| sp.filter(|(_, t)| shown(*t)).map(|(_, t)| [center(j), vpos_raw(t, &sc)])).collect();
                    let through = joined(&pts, dated);
                    series_line(ctx, &through, s, line_style_width(chart.style), s.smooth.then_some(plot), clip.then_some(plot));
                    let mids: Vec<Option<f32>> = pts.iter().map(|p| p.map(|p| if horizontal { p[1] } else { p[0] })).collect();
                    value_error_bars(ctx, s, &mids, &|v| vpos(v, &sc), horizontal);
                    let k = kinds.get(i).copied().unwrap_or(ChartKind::Line);
                    series_markers(ctx, &pts, s, has_markers(k) && cw >= 3.0, plot);
                    if labels_on {
                        line_labels(ctx, s, &pts, (area, plot), &label);
                    }
                }
            }
        }
        for (x, y, t) in area_labels.drain(..) {
            ctx.text(x, y, &t, LABEL_SIZE, TEXT, (HAlign::Center, VAlign::Bottom));
        }
    }
    // Trendlines on top: x is the category number 1..n.
    let mut trend_labels = Vec::new();
    for (i, s) in data.series.iter().enumerate() {
        if s.trendlines.is_empty() || !kinds.get(i).is_some_and(|k| supports_trendline(*k)) {
            continue;
        }
        let sc = scale_of(i);
        let pts: Vec<(f64, f64)> = s.values.iter().take(ncat).enumerate().filter_map(|(j, v)| v.map(|v| ((j + 1) as f64, v))).collect();
        let frac = |x: f64, y: f64| ((x - 0.5) / ncat_slots as f64, sc.frac_unclamped(y));
        let px = |(fx, fy): (f64, f64)| {
            if horizontal {
                [plot.x + fy as f32 * plot.w, plot.bottom() - fx as f32 * plot.h]
            } else {
                [plot.x + fx as f32 * plot.w, plot.bottom() - fy as f32 * plot.h]
            }
        };
        draw_trendlines(ctx, s, &pts, &frac, &px, &mut trend_labels, (0.5, ncat_slots as f64 + 0.5));
    }
    draw_trend_labels(ctx, plot, &trend_labels);
    super::table::draw(ctx, chart, data, plot, table.as_ref());
}

// ---------------------------------------------------------------- scatter & bubble

/// The categories as the axis lays them out: spread over date slots on a date axis (one per day,
/// month or year), then in reverse order when Format Axis says so (the last category first).
/// Gives the data, its number of categories and whether the axis is a date axis.
fn laid_out<'a>(chart: &Chart, data: &'a ChartData, ncat: usize) -> (std::borrow::Cow<'a, ChartData>, usize, bool) {
    use std::borrow::Cow;
    let (data, ncat, dated) = match super::date_axis::regrid(chart, data, ncat) {
        Some(g) => {
            let n = g.data.categories.len();
            (Cow::Owned(g.data), n, true)
        }
        None => (Cow::Borrowed(data), ncat, false),
    };
    if chart.axes.category_reverse { (Cow::Owned(reverse_categories(&data, ncat)), ncat, dated) } else { (data, ncat, dated) }
}

/// The category axis' labels: a date axis' (one per major unit), else every category's.
fn axis_labels(data: &ChartData, ncat: usize, slots: usize, dated: bool) -> Labels<'_> {
    if dated { Labels::Sparse(&data.categories, slots) } else { Labels::Cats { data, cats: ncat, slots, tail: "" } }
}

/// The points a line runs through: on a date axis (`dated`) it runs on past dates without data.
fn joined(pts: &[Option<[f32; 2]>], dated: bool) -> Vec<Option<[f32; 2]>> {
    if dated { pts.iter().flatten().copied().map(Some).collect() } else { pts.to_vec() }
}

type SpanRow = Vec<Option<(f64, f64)>>;
type Placer<'a> = &'a dyn Fn(usize) -> f32;
type ValuePlacer<'a> = &'a dyn Fn(f64, &Scale) -> f32;

/// Up/down bars, drop lines and high-low lines over the primary axes' line series.
fn line_extras(
    ctx: &mut Ctx,
    chart: &Chart,
    (fams, sec, spans): (&[Fam], &[bool], &[SpanRow]),
    (scale, ncat, cw, horizontal): (Scale, usize, f32, bool),
    plot: Bx,
    center: Placer,
    vpos: ValuePlacer,
) {
    if chart.axes.lines.is_none() || horizontal {
        return;
    }
    let members = (0..spans.len()).filter(|i| fams.get(*i).is_some_and(|f| is_line(*f)) && !sec.get(*i).copied().unwrap_or(false));
    let lines = super::line_extras::Lines { tops: members.filter_map(|i| spans.get(i).map(Vec::as_slice)).collect(), scale, ncat, cw };
    super::line_extras::draw(ctx, &chart.axes.lines, &lines, plot, center, vpos);
}

/// A column or bar of series `s` at point `j` over `rect` (x, y, w, h), with the series' and
/// the point's own fill and outline.
fn styled_bar(ctx: &mut Ctx, s: &SeriesData, j: usize, rect: [f32; 4], stroke: Option<(Rgba, f32)>) {
    let [x, y, w, h] = rect;
    let st = &s.style;
    let own = st.point(j);
    let fill = if own.is_some_and(|p| p.no_fill) || (st.no_fill && own.and_then(|p| p.fill).is_none()) {
        None
    } else {
        Some(own.and_then(|p| p.fill).unwrap_or(s.color))
    };
    let outline = own.and_then(|p| p.line).or(st.line).filter(|_| !st.no_line);
    let stroke = outline.map(|c| (c, st.line_width.unwrap_or(0.75))).or(stroke);
    ctx.out.push(Prim::Rect { x, y, w, h, fill, stroke, radius: 0.0 });
}

/// The value-axis error bars of series `s`: point `j`'s at `mids[j]` along the category axis,
/// `vpos` placing values.
fn value_error_bars(ctx: &mut Ctx, s: &SeriesData, mids: &[Option<f32>], vpos: &dyn Fn(f64) -> f32, horizontal: bool) {
    for e in s.style.error_bars.iter().filter(|e| !e.x) {
        for (j, m) in mids.iter().enumerate() {
            let (Some(m), Some(Some(lo)), Some(Some(hi))) = (m, e.low.get(j), e.high.get(j)) else { continue };
            let (a, b) = (vpos(*lo), vpos(*hi));
            if horizontal {
                error_bar(ctx, [a, *m], [b, *m], e.cap, e.color);
            } else {
                error_bar(ctx, [*m, a], [*m, b], e.cap, e.color);
            }
        }
    }
}

/// The data labels of a line series at `pts` that are inside the plot: its cells' text, its own
/// options' text where it has some, else the value above the point.
fn line_labels(ctx: &mut Ctx, s: &SeriesData, pts: &[Option<[f32; 2]>], (area, plot): (Bx, Bx), label: &dyn Fn(usize, f64) -> String) {
    let inside = |p: &[f32; 2]| p[1] >= plot.y - 0.5 && p[1] <= plot.bottom() + 0.5 && p[0] >= plot.x - 0.5 && p[0] <= plot.right() + 0.5;
    for (j, p) in pts.iter().enumerate() {
        let Some(p) = p.filter(inside) else { continue };
        if let Some(l) = &s.cell_labels {
            point_label(ctx, area, p, POINT_LABEL_GAP, l.position, s.cell_label(j).unwrap_or_default());
        } else if let Some(v) = s.values.get(j).copied().flatten() {
            match &s.style.labels {
                Some(o) => point_label(ctx, area, p, POINT_LABEL_GAP, o.position, &label(j, v)),
                None => ctx.text(p[0], p[1] - 5.0, &label(j, v), LABEL_SIZE, TEXT, (HAlign::Center, VAlign::Bottom)),
            }
        }
    }
}

/// `data` with its categories in reverse order: values, labels, outer levels (each group's label
/// moved to its new first category), point formats and error bars.
fn reverse_categories(data: &ChartData, ncat: usize) -> ChartData {
    let flip = |v: &[Option<f64>]| -> Vec<Option<f64>> { (0..ncat).rev().map(|j| v.get(j).copied().flatten()).collect() };
    let mut d = data.clone();
    d.categories = (0..ncat).rev().map(|j| super::legend::cat_label(data, j).into_owned()).collect();
    d.category_levels = data
        .category_levels
        .iter()
        .map(|level| {
            let mut out = vec![String::new(); ncat];
            for (a, b) in super::frame::level_groups(level, ncat) {
                if let (Some(slot), Some(name)) = (out.get_mut(ncat - b), level.get(a)) {
                    slot.clone_from(name);
                }
            }
            out
        })
        .collect();
    for s in &mut d.series {
        s.values = flip(&s.values);
        if let Some(l) = &mut s.cell_labels {
            l.texts = (0..ncat).rev().map(|j| l.texts.get(j).cloned().unwrap_or_default()).collect();
        }
        for p in &mut s.style.points {
            p.index = ncat.saturating_sub(1).saturating_sub(p.index);
        }
        for e in &mut s.style.error_bars {
            e.low = flip(&e.low);
            e.high = flip(&e.high);
        }
    }
    d
}

/// From a point to the label beside it: past its marker.
const POINT_LABEL_GAP: f32 = 6.0;

pub(super) fn scatter(ctx: &mut Ctx, chart: &Chart, data: &ChartData, area: Bx) {
    let pts_of = |s: &SeriesData| -> Vec<Option<(f64, f64)>> {
        s.values
            .iter()
            .enumerate()
            .map(|(j, v)| {
                let x = match &s.x {
                    Some(xs) => xs.get(j).copied().flatten(),
                    None => Some((j + 1) as f64),
                };
                match (x, v) {
                    (Some(x), Some(y)) => Some((x, *y)),
                    _ => None,
                }
            })
            .collect()
    };
    let all: Vec<Vec<Option<(f64, f64)>>> = data.series.iter().map(pts_of).collect();
    let Some((mut xlo, mut xhi)) = value_range(all.iter().flatten().flatten().map(|p| p.0)) else { return };
    // Forecasts extend the x axis to the trendline's ends.
    for (s, pts) in data.series.iter().zip(&all) {
        if let Some((lo, hi)) = value_range(pts.iter().flatten().map(|p| p.0)).filter(|_| !s.trendlines.is_empty()) {
            xlo = xlo.min(lo - max_backward(s));
            xhi = xhi.max(hi + max_forward(s));
        }
    }
    let Some((ylo, yhi)) = value_range(all.iter().flatten().flatten().map(|p| p.1)) else { return };
    let xs = value_scale(xlo, xhi, false, &chart.axes.x);
    let ys = value_scale(ylo, yhi, false, &chart.axes.value);
    let dates = data.series.first().map(|s| s.date_system).unwrap_or_default();
    // The first series with X values of its own says how they are shown.
    let x_format = data.series.iter().find(|s| s.x.is_some()).map_or("General", |s| s.x_number_format.as_str());
    let fx = Fmt::dated(x_format, dates);
    let fy = Fmt::dated(chart.axes.value_format.as_deref().or(data.series.first().map(|s| s.number_format.as_str())).unwrap_or("General"), dates);
    let plot = frame(ctx, area, CatAxis::Numeric(xs, &fx), &ValAxis { scale: ys, fmt: &fy }, None, false, Grid::of(chart));
    if !plot.ok() {
        return;
    }
    let map = |(x, y): (f64, f64)| [plot.x + xs.frac(x) * plot.w, plot.bottom() - ys.frac(y) * plot.h];
    // Points beyond a fixed bound are not drawn, as Excel leaves them out of the plot area.
    let within = |v: f64, sc: &Scale| v >= sc.min - (sc.max - sc.min) * 1e-9 && v <= sc.max + (sc.max - sc.min) * 1e-9;
    let inside = |(x, y): (f64, f64)| (chart.axes.x.is_auto() || within(x, &xs)) && (chart.axes.value.is_auto() || within(y, &ys));
    let bubble = chart.kind == ChartKind::Bubble;
    let rmax = plot.w.min(plot.h) * 0.12;
    for (s, pts) in data.series.iter().zip(&all) {
        let px: Vec<Option<[f32; 2]>> = pts.iter().map(|p| p.filter(|p| inside(*p)).map(map)).collect();
        // A line runs through every point a logarithmic axis can show, cut at the plot area.
        let shown = |(x, y): (f64, f64)| (xs.log.is_none() || x > 0.0) && (ys.log.is_none() || y > 0.0);
        let line_pts: Vec<Option<[f32; 2]>> = pts.iter().map(|p| p.filter(|p| shown(*p)).map(map)).collect();
        let sizes = s.sizes.as_deref().unwrap_or(&[]);
        let smax = if sizes.is_empty() { 1.0 } else { sizes.iter().flatten().fold(0.0f64, |a, b| a.max(*b)) };
        let radius = |size: f64| ((size / smax).sqrt() as f32 * rmax).max(1.0);
        if bubble {
            let mut bubbles: Vec<([f32; 2], f64)> = px
                .iter()
                .enumerate()
                .filter_map(|(j, p)| {
                    let sz = if sizes.is_empty() { Some(1.0) } else { sizes.get(j).copied().flatten() };
                    match (p, sz) {
                        (Some(p), Some(sz)) if sz > 0.0 => Some((*p, sz)),
                        _ => None,
                    }
                })
                .take(MAX_MARKERS)
                .collect();
            bubbles.sort_by(|a, b| b.1.total_cmp(&a.1));
            let fill = [s.color[0], s.color[1], s.color[2], 0xC0];
            for (p, sz) in bubbles {
                let r = radius(sz);
                ctx.out.push(Prim::Circle { cx: p[0], cy: p[1], r, fill: Some(fill), stroke: Some((WHITE, 0.75)) });
            }
        } else {
            let lines = s.kind == ChartKind::ScatterLines;
            if lines {
                series_line(ctx, &line_pts, s, 2.0, s.smooth.then_some(plot), Some(plot));
            }
            for e in &s.style.error_bars {
                for (j, p) in pts.iter().enumerate() {
                    let (Some((x, y)), Some(Some(lo)), Some(Some(hi))) = (p, e.low.get(j), e.high.get(j)) else { continue };
                    let (a, b) = if e.x { (map((*lo, *y)), map((*hi, *y))) } else { (map((*x, *lo)), map((*x, *hi))) };
                    if let Some((a, b)) = clip_segment(a, b, plot) {
                        error_bar(ctx, a, b, e.cap, e.color);
                    }
                }
            }
            series_markers(ctx, &px, s, !lines || px.len() <= 500, plot);
        }
        if let Some(l) = s.cell_labels.as_ref().filter(|_| pts.len() <= MAX_LABELS) {
            for (j, (p, text)) in px.iter().zip(&l.texts).enumerate() {
                let Some(p) = p else { continue };
                let size = if sizes.is_empty() { Some(1.0) } else { sizes.get(j).copied().flatten() };
                let gap = size.filter(|z| bubble && *z > 0.0).map_or(POINT_LABEL_GAP, |z| radius(z) + 2.0);
                point_label(ctx, area, *p, gap, l.position, text);
            }
        } else if let Some(o) = s.style.labels.as_ref().filter(|_| pts.len() <= MAX_LABELS) {
            let total: f64 = pts.iter().flatten().map(|p| p.1).sum();
            for (p, raw) in px.iter().zip(pts) {
                if let (Some(p), Some((x, y))) = (p, raw) {
                    // A scatter chart's category is the X value.
                    point_label(ctx, area, *p, POINT_LABEL_GAP, o.position, &label_text(o, *y, &fx.format(*x, None), &s.name, total, &fy));
                }
            }
        } else if chart.data_labels && pts.len() <= MAX_LABELS {
            for (p, raw) in px.iter().zip(pts) {
                if let (Some(p), Some((_, y))) = (p, raw) {
                    ctx.text(p[0], p[1] - 6.0, &fy.format(*y, None), LABEL_SIZE, TEXT, (HAlign::Center, VAlign::Bottom));
                }
            }
        }
    }
    let mut trend_labels = Vec::new();
    for (s, pts) in data.series.iter().zip(&all) {
        if s.trendlines.is_empty() {
            continue;
        }
        let pts: Vec<(f64, f64)> = pts.iter().flatten().copied().collect();
        let frac = |x: f64, y: f64| (xs.frac_unclamped(x), ys.frac_unclamped(y));
        let px = |(fx, fy): (f64, f64)| [plot.x + fx as f32 * plot.w, plot.bottom() - fy as f32 * plot.h];
        draw_trendlines(ctx, s, &pts, &frac, &px, &mut trend_labels, (xs.min, xs.max));
    }
    draw_trend_labels(ctx, plot, &trend_labels);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_series_get_no_span_entries() {
        let empty = SeriesData::default();
        let full = SeriesData { values: vec![Some(1.0); 3], ..SeriesData::default() };
        let data = ChartData { series: vec![empty.clone(), full, empty], ..ChartData::default() };
        let fams = [Fam::Col; 3];
        let spans = series_spans(&data, &fams, &[false; 3], 20_000);
        assert_eq!(spans.iter().map(Vec::len).collect::<Vec<_>>(), [0, 20_000, 0]);
    }
}
