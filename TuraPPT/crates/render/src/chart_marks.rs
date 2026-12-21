//! Chart marks Add Chart Element adds: data labels at their place (`c:dLblPos`), data callouts,
//! and a line chart's drop lines, high-low lines and up/down bars.

use kurbo::{Affine, BezPath, Point, Rect, Shape as _};
use turappt_color::Rgba;
use turappt_model::chart::{Chart, ChartType};
use turappt_model::resolve::Ctx;
use turappt_model::text::{Align, Anchor};

use crate::canvas::RenderContext;
use crate::chart::{LabelStyle, label};
use crate::color;

/// Where a label goes: its box, alignment and anchor in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LabelBox {
    pub rect: Rect,
    pub align: Align,
    pub anchor: Anchor,
}

/// A bar's value label at `pos` (`c:dLblPos`; `None` past the end, as the labels have always
/// been drawn). `r` is the bar, `horiz` a horizontal bar chart's, `negative` a bar that runs
/// down (or left) from the axis.
pub(crate) fn bar_label_box(r: Rect, horiz: bool, negative: bool, pos: Option<&str>, base: f64) -> LabelBox {
    let h = base * 1.4;
    // Labels don't wrap: a box this wide only places them.
    let reach = 40.0;
    if horiz {
        // Along x: the end is the right edge (left for a negative bar).
        let (end, start) = if negative { (r.x0, r.x1) } else { (r.x1, r.x0) };
        let dir = if negative { -1.0 } else { 1.0 };
        let span = |a: f64, b: f64| Rect::new(a.min(b), r.y0, a.max(b), r.y1);
        let (rect, align) = match pos {
            Some("ctr") => (Rect::new(r.center().x - reach, r.y0, r.center().x + reach, r.y1), Align::Center),
            Some("inEnd") => (span(end - dir * 2.0, end - dir * reach), if negative { Align::Left } else { Align::Right }),
            Some("inBase") => (span(start + dir * 2.0, start + dir * reach), if negative { Align::Right } else { Align::Left }),
            Some(_) => (span(end + dir * 2.0, end + dir * reach), if negative { Align::Right } else { Align::Left }),
            // Without a place, right of the bar as the labels have always been drawn.
            None => (Rect::new(r.x1 + 2.0, r.y0, r.x1 + reach, r.y1), Align::Left),
        };
        return LabelBox { rect, align, anchor: Anchor::Middle };
    }
    // Along y: the end is the top edge (bottom for a negative bar).
    let (end, start) = if negative { (r.y1, r.y0) } else { (r.y0, r.y1) };
    let wide = |y0: f64, y1: f64| Rect::new(r.x0 - 10.0, y0.min(y1), r.x1 + 10.0, y0.max(y1));
    let (rect, anchor) = match (pos, negative) {
        (Some("ctr"), _) => (wide(r.center().y - h / 2.0, r.center().y + h / 2.0), Anchor::Middle),
        (Some("inEnd"), false) => (wide(end, end + h), Anchor::Top),
        (Some("inEnd"), true) => (wide(end - h, end), Anchor::Bottom),
        (Some("inBase"), false) => (wide(start - h, start), Anchor::Bottom),
        (Some("inBase"), true) => (wide(start, start + h), Anchor::Top),
        // Past the end; the old default is kept for a bar without a place: above its top.
        (Some(_), true) => (wide(end, end + h), Anchor::Top),
        _ => (wide(r.y0 - h, r.y0), Anchor::Bottom),
    };
    LabelBox { rect, align: Align::Center, anchor }
}

/// A line or scatter point's label at `pos` (`ctr`, `l`, `r`, `t`, `b`; above when `None`).
pub(crate) fn point_label_box(q: Point, pos: Option<&str>, base: f64) -> LabelBox {
    let gap = base * 0.3 + 3.5;
    let h = base * 1.4;
    let w = 40.0;
    match pos {
        Some("ctr") => LabelBox { rect: Rect::new(q.x - w, q.y - h / 2.0, q.x + w, q.y + h / 2.0), align: Align::Center, anchor: Anchor::Middle },
        Some("b") => LabelBox { rect: Rect::new(q.x - w, q.y + gap, q.x + w, q.y + gap + h), align: Align::Center, anchor: Anchor::Top },
        Some("l") => {
            LabelBox { rect: Rect::new(q.x - gap - 2.0 * w, q.y - h / 2.0, q.x - gap, q.y + h / 2.0), align: Align::Right, anchor: Anchor::Middle }
        }
        Some("r") => {
            LabelBox { rect: Rect::new(q.x + gap, q.y - h / 2.0, q.x + gap + 2.0 * w, q.y + h / 2.0), align: Align::Left, anchor: Anchor::Middle }
        }
        _ => LabelBox { rect: Rect::new(q.x - w, q.y - gap - h, q.x + w, q.y - gap), align: Align::Center, anchor: Anchor::Bottom },
    }
}

/// How far out from a pie's centre its labels sit, as a fraction of the radius.
pub(crate) fn pie_label_radius(pos: Option<&str>) -> f64 {
    match pos {
        Some("ctr") => 0.5,
        Some("inEnd") => 0.8,
        Some("outEnd") => 1.15,
        _ => 0.65,
    }
}

/// A data callout's text: the category and the value, as PowerPoint's Data Callout shows them.
pub(crate) fn callout_text(c: &Chart, category: usize, value: &str) -> String {
    match c.categories.get(category).filter(|t| !t.is_empty()) {
        Some(cat) => format!("{cat}, {value}"),
        None => value.to_string(),
    }
}

/// A data callout: its text and the point it reaches, from above (from below when `below`).
pub(crate) struct Callout<'a> {
    pub text: &'a str,
    pub at: Point,
    pub below: bool,
}

/// A data callout: the text in a white box with a grey outline and a pointer to its point.
pub(crate) fn draw_callout(ctx: &mut RenderContext, rctx: &Ctx, m: Affine, call: &Callout<'_>, base: f64, col: Rgba) {
    let Callout { text, at, below } = *call;
    let size = base * 0.9;
    let w = text.chars().count() as f64 * size * 0.6 + size * 1.4;
    let h = size * 1.6;
    let gap = size * 0.8;
    let (y0, y1) = if below { (at.y + gap, at.y + gap + h) } else { (at.y - gap - h, at.y - gap) };
    let r = Rect::new(at.x - w / 2.0, y0, at.x + w / 2.0, y1);
    let mut p = BezPath::new();
    let wedge = (w * 0.12).min(size * 0.6);
    let edge = if below { r.y0 } else { r.y1 };
    p.move_to((r.x0, r.y0));
    if below {
        p.line_to((at.x - wedge, edge));
        p.line_to(at);
        p.line_to((at.x + wedge, edge));
    }
    p.line_to((r.x1, r.y0));
    p.line_to((r.x1, r.y1));
    if !below {
        p.line_to((at.x + wedge, edge));
        p.line_to(at);
        p.line_to((at.x - wedge, edge));
    }
    p.line_to((r.x0, r.y1));
    p.close_path();
    ctx.set_transform(m);
    ctx.set_paint(color(Rgba::WHITE, 1.0));
    ctx.fill_path(&p);
    ctx.set_paint(color(Rgba::rgb(0xBF, 0xBF, 0xBF), 1.0));
    ctx.set_stroke(kurbo::Stroke::new(0.75));
    ctx.stroke_path(&p);
    label(ctx, rctx, m, text, r, LabelStyle { size, align: Align::Center, anchor: Anchor::Middle, col, bold: false });
}

fn is_line(k: ChartType) -> bool {
    matches!(k, ChartType::Line | ChartType::LineMarkers | ChartType::StackedLine)
}

/// The plotted positions of a line chart's series at each category: (series index, y per
/// category), stacked lines as running totals, each series on its own value axis.
fn line_ys(c: &Chart, ncat: usize, to_axis: &dyn Fn(bool, f64) -> f64) -> Vec<(usize, Vec<Option<f64>>)> {
    let mut acc = vec![0.0; ncat];
    let mut out = vec![];
    for (si, s) in c.series.iter().enumerate() {
        let kind = c.series_kind(s);
        if !is_line(kind) {
            continue;
        }
        let sec = c.on_secondary(s);
        let ys = (0..ncat)
            .map(|i| {
                let v = s.values.get(i).copied().flatten().filter(|v| v.is_finite())?;
                let v = if kind.stacked() {
                    let a = acc.get_mut(i)?;
                    *a += v;
                    *a
                } else {
                    v
                };
                Some(to_axis(sec, v))
            })
            .collect();
        out.push((si, ys));
    }
    out
}

/// What [`draw_line_extras`] needs of the plot.
pub(crate) struct LineExtras<'a> {
    pub plot: Rect,
    pub band: f64,
    pub ncat: usize,
    pub slot: &'a dyn Fn(usize) -> f64,
    pub to_axis: &'a dyn Fn(bool, f64) -> f64,
    /// Where the category axis crosses: drop lines end there.
    pub zero: f64,
}

/// A line chart's drop lines (each point to the category axis), high-low lines (each category's
/// lowest point to its highest) and up/down bars (between the first and last series: white where
/// the last is higher, dark where it is lower), drawn under the lines.
pub(crate) fn draw_line_extras(ctx: &mut RenderContext, c: &Chart, m: Affine, layout: &LineExtras<'_>) {
    if c.kind == ChartType::Stock || !(c.drop_lines || c.hi_low_lines || c.up_down_bars) {
        return;
    }
    let LineExtras { plot, band, ncat, slot, to_axis, zero } = *layout;
    let ys = line_ys(c, ncat, to_axis);
    if ys.is_empty() {
        return;
    }
    let ink = Rgba::rgb(0x40, 0x40, 0x40);
    let x_of = |i: usize| plot.x0 + band * (slot(i) + 0.5);
    let mut lines = BezPath::new();
    for i in 0..ncat {
        let at: Vec<f64> = ys.iter().filter_map(|(_, y)| y.get(i).copied().flatten()).collect();
        if at.is_empty() {
            continue;
        }
        let x = x_of(i);
        if c.drop_lines {
            for y in &at {
                lines.move_to((x, *y));
                lines.line_to((x, zero));
            }
        }
        if c.hi_low_lines && at.len() >= 2 {
            let top = at.iter().copied().fold(f64::INFINITY, f64::min);
            let bottom = at.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            lines.move_to((x, top));
            lines.line_to((x, bottom));
        }
    }
    ctx.set_transform(m);
    if !lines.elements().is_empty() {
        ctx.set_paint(color(ink, 1.0));
        ctx.set_stroke(kurbo::Stroke::new(0.75));
        ctx.stroke_path(&lines);
    }
    if !c.up_down_bars || ys.len() < 2 {
        return;
    }
    let (Some((_, first)), Some((_, last))) = (ys.first(), ys.last()) else { return };
    // Gap width 150 %: the bar is 1 / 2.5 of the category's band.
    let w = band * 0.4;
    for i in 0..ncat {
        let (Some(Some(open)), Some(Some(close))) = (first.get(i), last.get(i)) else { continue };
        let x = x_of(i);
        let r = Rect::new(x - w / 2.0, open.min(*close), x + w / 2.0, open.max(*close).max(open.min(*close) + 1.0));
        // Pixel y grows downwards: the last series is higher when its y is smaller.
        let up = close <= open;
        ctx.set_paint(color(if up { Rgba::WHITE } else { ink }, 1.0));
        ctx.fill_rect(&r);
        ctx.set_paint(color(ink, 1.0));
        ctx.set_stroke(kurbo::Stroke::new(0.75));
        ctx.stroke_path(&r.to_path(0.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_labels_sit_where_their_place_says() {
        let bar = Rect::new(10.0, 20.0, 30.0, 100.0);
        let at = |pos| bar_label_box(bar, false, false, pos, 10.0);
        // Past the top, just inside it, in the middle, at the base.
        assert!(at(Some("outEnd")).rect.y1 <= 20.0 && at(None).rect.y1 <= 20.0);
        assert!(at(Some("inEnd")).rect.y0 >= 20.0 && at(Some("inEnd")).rect.y1 <= 40.0);
        assert!((at(Some("ctr")).rect.center().y - 60.0).abs() < 1e-9);
        assert!(at(Some("inBase")).rect.y1 <= 100.0 && at(Some("inBase")).rect.y0 >= 80.0);
        // A horizontal bar's labels run along x.
        let h = |pos| bar_label_box(bar, true, false, pos, 10.0);
        assert!(h(Some("outEnd")).rect.x0 >= 30.0 && h(Some("inBase")).rect.x0 >= 10.0 && h(Some("inBase")).rect.x1 <= 60.0);
        assert!(h(Some("inEnd")).rect.x1 <= 30.0);
        // A negative bar's end is its bottom.
        assert!(bar_label_box(bar, false, true, Some("outEnd"), 10.0).rect.y0 >= 100.0);
    }

    #[test]
    fn point_labels_sit_around_the_point() {
        let q = Point::new(50.0, 50.0);
        assert!(point_label_box(q, None, 10.0).rect.y1 < 50.0);
        assert!(point_label_box(q, Some("b"), 10.0).rect.y0 > 50.0);
        assert!(point_label_box(q, Some("l"), 10.0).rect.x1 < 50.0);
        assert!(point_label_box(q, Some("r"), 10.0).rect.x0 > 50.0);
        assert!(point_label_box(q, Some("ctr"), 10.0).rect.contains(q));
        assert!(pie_label_radius(Some("outEnd")) > 1.0 && pie_label_radius(Some("ctr")) < pie_label_radius(None));
    }

    #[test]
    fn callouts_name_the_category() {
        let c = Chart::sample(ChartType::Column);
        assert_eq!(callout_text(&c, 1, "2.8"), "Q2, 2.8");
        assert_eq!(callout_text(&c, 9, "1"), "1");
    }
}
