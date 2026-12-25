//! A series' own formatting in a chart part: its line and outline (`c:spPr`), markers
//! (`c:marker`), points formatted apart (`c:dPt`), data label options (`c:dLbls`) and error bars
//! (`c:errBars`).

use std::fmt::Write as _;

use turaexcel_model::{
    ChartKind, ChartShapeFormat, Color, DataLabelOptions, ErrorBarDirection, ErrorBarKind, ErrorBarSides, ErrorBars, LabelPosition, MarkerFormat,
    MarkerSymbol, PointFormat, SeriesFormat, Workbook,
};

use super::{DASHES, EMU_PER_PT, G, chart_ref_from_file, num_data};
use crate::drawing::{dml_color, srgb};
use crate::xml::{El, esc_attr};

/// Most points formatted apart that are read or written.
const MAX_POINTS: usize = 4_096;

// ---------------------------------------------------------------- reading

fn width_pt(ln: &El) -> Option<f32> {
    ln.attr_f64("w").map(|w| (w / EMU_PER_PT) as f32).filter(|w| w.is_finite() && *w >= 0.0)
}

fn dash(ln: &El) -> Option<turaexcel_model::LineDash> {
    ln.child("prstDash").and_then(|d| d.attr("val")).and_then(|v| DASHES.iter().find(|(_, n)| *n == v).map(|(d, _)| *d))
}

/// A shape's fill and outline as read from its `spPr`. `line_like`: the outline is the series'
/// line, whose colour is the series colour (kept in `Series::color`, not here).
fn shape(props: Option<&El>, line_like: bool) -> ChartShapeFormat {
    let Some(p) = props else { return ChartShapeFormat::default() };
    let ln = p.child("ln");
    let mut f = ChartShapeFormat {
        fill: if line_like { None } else { p.child("solidFill").and_then(dml_color) },
        no_fill: !line_like && p.child("noFill").is_some(),
        line: None,
        no_line: ln.is_some_and(|l| l.child("noFill").is_some()),
        line_width: ln.and_then(width_pt),
        line_dash: ln.and_then(dash).filter(|d| *d != turaexcel_model::LineDash::Solid),
    };
    if !line_like {
        f.line = ln.and_then(|l| l.child("solidFill")).and_then(dml_color);
    }
    f
}

fn marker(m: &El) -> MarkerFormat {
    let props = m.child("spPr");
    MarkerFormat {
        symbol: m.child("symbol").and_then(|s| s.attr("val")).and_then(MarkerSymbol::parse).unwrap_or_default(),
        size: m.child("size").and_then(|s| s.attr("val")).and_then(|v| v.trim().parse::<u8>().ok()).map(|v| v.clamp(2, 72)),
        fill: props.and_then(|p| p.child("solidFill")).and_then(dml_color),
        line: props.and_then(|p| p.path(&["ln", "solidFill"])).and_then(dml_color),
    }
}

const POSITIONS: &[(&str, LabelPosition)] = &[
    ("t", LabelPosition::Above),
    ("b", LabelPosition::Below),
    ("l", LabelPosition::Left),
    ("r", LabelPosition::Right),
    ("ctr", LabelPosition::Center),
    ("inEnd", LabelPosition::InsideEnd),
    ("inBase", LabelPosition::InsideBase),
    ("outEnd", LabelPosition::OutsideEnd),
    ("bestFit", LabelPosition::BestFit),
];

fn flag(e: &El, name: &str) -> bool {
    e.child(name).is_some_and(|c| c.flag("val", true))
}

/// A series' label options from its `dLbls`; `None` when it has none of its own or they show
/// nothing while the chart's labels are off.
pub(super) fn labels(l: &El, chart_labels: bool) -> Option<DataLabelOptions> {
    if flag(l, "delete") {
        return (chart_labels).then(|| DataLabelOptions { value: false, ..DataLabelOptions::default() });
    }
    let o = DataLabelOptions {
        value: flag(l, "showVal"),
        category: flag(l, "showCatName"),
        series_name: flag(l, "showSerName"),
        percentage: flag(l, "showPercent"),
        position: l
            .child("dLblPos")
            .and_then(|p| p.attr("val"))
            .and_then(|v| POSITIONS.iter().find(|(n, _)| *n == v).map(|(_, p)| *p))
            .unwrap_or_default(),
        number_format: l
            .child("numFmt")
            .filter(|f| !f.flag("sourceLinked", false))
            .and_then(|f| f.attr("formatCode"))
            .filter(|c| !c.trim().is_empty())
            .map(str::to_string),
        separator: l.child("separator").map(|s| s.text.clone()).filter(|s| s != ", "),
    };
    let shows = o.value || o.category || o.series_name || o.percentage;
    if !shows && !chart_labels {
        return None;
    }
    // Plain value labels are what the chart's switch gives (a series with them turns it on).
    if o == DataLabelOptions::default() {
        return None;
    }
    Some(o)
}

/// Custom error amounts: a reference, or the literal list.
fn amounts(e: Option<&El>) -> Option<String> {
    let e = e?;
    if let Some(f) = e.path(&["numRef", "f"]).map(|f| f.text.trim()).filter(|f| !f.is_empty()) {
        return Some(chart_ref_from_file(f));
    }
    let lit = e.child("numLit")?;
    let n = lit.child("ptCount").and_then(|c| c.attr("val")).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(MAX_POINTS);
    let mut items = vec![String::from("0"); n];
    for pt in lit.kids("pt") {
        if let (Some(i), Some(v)) = (pt.attr("idx").and_then(|i| i.parse::<usize>().ok()), pt.child("v"))
            && let Some(slot) = items.get_mut(i)
        {
            *slot = v.text.trim().to_string();
        }
    }
    Some(format!("{{{}}}", items.join(",")))
}

fn error_bars(e: &El) -> ErrorBars {
    let v = |n: &str| e.child(n).and_then(|c| c.attr("val"));
    ErrorBars {
        direction: if v("errDir") == Some("x") { ErrorBarDirection::X } else { ErrorBarDirection::Y },
        sides: match v("errBarType") {
            Some("plus") => ErrorBarSides::Plus,
            Some("minus") => ErrorBarSides::Minus,
            _ => ErrorBarSides::Both,
        },
        kind: match v("errValType") {
            Some("percentage") => ErrorBarKind::Percentage,
            Some("stdDev") => ErrorBarKind::StdDev,
            Some("stdErr") => ErrorBarKind::StdErr,
            Some("cust") => ErrorBarKind::Custom,
            _ => ErrorBarKind::Fixed,
        },
        value: v("val").and_then(|x| x.trim().parse::<f64>().ok()).filter(|x| x.is_finite()).unwrap_or(0.0),
        plus: amounts(e.child("plus")),
        minus: amounts(e.child("minus")),
        no_end_cap: e.child("noEndCap").is_some_and(|c| c.flag("val", true)),
        line: e.path(&["spPr", "ln", "solidFill"]).and_then(dml_color),
    }
}

/// Whether a series of kind `k` is drawn as a line.
pub(super) fn is_line_kind(k: ChartKind) -> bool {
    matches!(k, ChartKind::Line | ChartKind::LineMarkers | ChartKind::LineStacked | ChartKind::LineStacked100 | ChartKind::LineStacked100Markers)
        || matches!(k, ChartKind::Radar | ChartKind::ScatterLines | ChartKind::Stock)
}

fn has_markers(k: ChartKind) -> bool {
    matches!(k, ChartKind::LineMarkers | ChartKind::LineStacked100Markers | ChartKind::Scatter | ChartKind::ScatterLines | ChartKind::Radar)
}

/// A series' formatting as read from its `c:ser`, drawn as kind `drawn`, filled with `color`.
/// What TuraExcel writes for every series of that kind (a markers-only scatter's hidden line, a
/// line without markers' `none` marker, a scatter's default circle) is not formatting of its own.
pub(super) fn read(ser: &El, drawn: ChartKind, color: Option<&Color>, chart_labels: bool, has_cell_labels: bool) -> SeriesFormat {
    let line_like = is_line_kind(drawn) || drawn == ChartKind::Scatter;
    let mut shape = shape(ser.child("spPr"), line_like);
    // The series' fill is its colour (`Series::color`).
    shape.fill = None;
    if drawn == ChartKind::Scatter || drawn == ChartKind::Stock {
        // Markers alone: the line is hidden by the chart type.
        shape.no_line = false;
        shape.line_width = None;
    }
    if line_like && shape.line_width.is_some_and(|w| (w - 2.25).abs() < 0.01) {
        shape.line_width = None;
    }
    let marker = ser.child("marker").map(marker).map(|mut m| {
        // A fill of the series' own colour is its automatic fill.
        if m.fill.is_some() && m.fill.as_ref() == color {
            m.fill = None;
        }
        m
    });
    let marker = marker.filter(|m| {
        let plain_none = m.symbol == MarkerSymbol::None && m.size.is_none() && m.fill.is_none() && m.line.is_none() && !has_markers(drawn);
        let plain_dot = m.symbol == MarkerSymbol::Circle && m.size == Some(5) && m.line.is_none() && m.fill.is_none() && drawn == ChartKind::Scatter;
        let empty = *m == MarkerFormat::default();
        !(plain_none || plain_dot || empty)
    });
    let points = ser
        .kids("dPt")
        .take(MAX_POINTS)
        .filter_map(|p| {
            let index = p.child("idx")?.attr("val")?.trim().parse::<u32>().ok()?;
            let shape = self::shape(p.child("spPr"), line_like);
            let marker = p.child("marker").map(self::marker);
            (!shape.is_default() || marker.is_some()).then_some(PointFormat { index, shape, marker })
        })
        .collect();
    let labels = if has_cell_labels { None } else { ser.child("dLbls").and_then(|l| labels(l, chart_labels)) };
    let mut error_bars: Vec<ErrorBars> = ser.kids("errBars").take(2).map(error_bars).collect();
    error_bars.dedup_by_key(|e| e.direction);
    SeriesFormat { shape, marker, points, labels, error_bars }
}

// ---------------------------------------------------------------- writing

fn fill_xml(c: Option<&Color>, wb: &Workbook) -> Option<String> {
    c.and_then(|c| srgb(c, &wb.theme)).map(|c| format!("<a:solidFill>{c}</a:solidFill>"))
}

/// `<a:ln>` for an outline: its width (`default_w` EMU when it has none), colour and dash.
fn ln_xml(f: &ChartShapeFormat, color: Option<&Color>, default_w: Option<i64>, wb: &Workbook) -> String {
    let mut x = String::from("<a:ln");
    let w = f.line_width.filter(|w| w.is_finite()).map(|w| (f64::from(w) * EMU_PER_PT).round().clamp(0.0, 20_116_800.0) as i64).or(default_w);
    if let Some(w) = w {
        let _ = write!(x, " w=\"{w}\"");
    }
    if default_w.is_some() {
        x.push_str(" cap=\"rnd\"");
    }
    x.push('>');
    if f.no_line {
        x.push_str("<a:noFill/>");
    } else if let Some(fill) = fill_xml(color, wb) {
        x.push_str(&fill);
    }
    if let Some(d) = f.line_dash.and_then(|d| DASHES.iter().find(|(k, _)| *k == d)) {
        let _ = write!(x, "<a:prstDash val=\"{}\"/>", d.1);
    }
    if default_w.is_some() {
        x.push_str("<a:round/>");
    }
    x.push_str("</a:ln>");
    x
}

/// The `c:spPr` of a series with formatting of its own; `fill` is the series colour.
pub(super) fn series_props(f: &ChartShapeFormat, fill: Option<&Color>, line_like: bool, wb: &Workbook) -> String {
    if line_like {
        return format!("<c:spPr>{}</c:spPr>", ln_xml(f, fill, Some(28_575), wb));
    }
    shape_props(f, fill, wb)
}

/// The `spPr` of a filled shape (a column, a slice, a point).
fn shape_props(f: &ChartShapeFormat, fill: Option<&Color>, wb: &Workbook) -> String {
    let mut x = String::from("<c:spPr>");
    if f.no_fill {
        x.push_str("<a:noFill/>");
    } else if let Some(fill) = fill_xml(f.fill.as_ref().or(fill), wb) {
        x.push_str(&fill);
    }
    if f.line.is_some() || f.no_line || f.line_width.is_some() || f.line_dash.is_some() {
        // With its width written, an outline is read back as the outline, not as the colour.
        let w = f.line_width.is_none().then_some(9_525);
        let mut ln = ln_xml(f, f.line.as_ref(), None, wb);
        if let Some(w) = w {
            ln = ln.replacen("<a:ln", &format!("<a:ln w=\"{w}\""), 1);
        }
        x.push_str(&ln);
    }
    x.push_str("</c:spPr>");
    x
}

/// `<c:marker>`.
/// `<c:marker>`; an automatic fill is written as `series` (the series' colour), which a marker
/// that carries the colour of a scatter series needs.
pub(super) fn marker_xml(m: &MarkerFormat, series: Option<&Color>, wb: &Workbook) -> String {
    let mut x = format!("<c:marker><c:symbol val=\"{}\"/>", m.symbol.as_str());
    if let Some(s) = m.size {
        let _ = write!(x, "<c:size val=\"{}\"/>", s.clamp(2, 72));
    }
    let fill = fill_xml(m.fill.as_ref().or(series), wb);
    let line = fill_xml(m.line.as_ref(), wb);
    if fill.is_some() || line.is_some() {
        x.push_str("<c:spPr>");
        x.push_str(fill.as_deref().unwrap_or(""));
        if let Some(l) = line {
            let _ = write!(x, "<a:ln w=\"9525\">{l}</a:ln>");
        }
        x.push_str("</c:spPr>");
    }
    x.push_str("</c:marker>");
    x
}

/// Whether a series of group `g` has markers in the file format.
pub(super) fn takes_markers(g: G) -> bool {
    matches!(g, G::Line { .. } | G::Scatter { .. } | G::Radar)
}

/// `<c:dPt>` of a point.
pub(super) fn point_xml(p: &PointFormat, g: G, wb: &Workbook) -> String {
    let line_like = matches!(g, G::Line { .. } | G::Radar | G::Scatter { .. });
    let mut x = format!("<c:dPt><c:idx val=\"{}\"/>", p.index);
    if matches!(g, G::Bar { .. } | G::Bubble) {
        x.push_str("<c:invertIfNegative val=\"0\"/>");
    }
    if let Some(m) = p.marker.as_ref().filter(|_| takes_markers(g)) {
        x.push_str(&marker_xml(m, None, wb));
    }
    if matches!(g, G::Bar { .. } | G::Bubble | G::Pie | G::Doughnut) {
        x.push_str("<c:bubble3D val=\"0\"/>");
    }
    if !p.shape.is_default() {
        if line_like {
            let _ = write!(x, "<c:spPr>{}</c:spPr>", ln_xml(&p.shape, p.shape.line.as_ref().or(p.shape.fill.as_ref()), Some(28_575), wb));
        } else {
            x.push_str(&shape_props(&p.shape, None, wb));
        }
    }
    x.push_str("</c:dPt>");
    x
}

/// The label place written for group `g`, where the file format allows it there: Excel refuses a
/// part whose labels stand where the chart type has no such place.
fn position_for(p: LabelPosition, g: G) -> Option<&'static str> {
    let name = POSITIONS.iter().find(|(_, q)| *q == p).map(|(n, _)| *n)?;
    let allowed: &[&str] = match g {
        G::Bar { grouping: "clustered", .. } => &["ctr", "inEnd", "inBase", "outEnd"],
        G::Bar { .. } => &["ctr", "inEnd", "inBase"],
        G::Line { .. } | G::Scatter { .. } | G::Bubble | G::Stock => &["t", "b", "l", "r", "ctr"],
        G::Pie => &["bestFit", "ctr", "inEnd", "outEnd"],
        G::Doughnut | G::Area { .. } | G::Radar => &[],
    };
    allowed.contains(&name).then_some(name)
}

/// A series' `<c:dLbls>` for options `o`.
pub(super) fn labels_xml(o: &DataLabelOptions, g: G) -> String {
    let mut x = String::from("<c:dLbls>");
    if let Some(code) = &o.number_format {
        let _ = write!(x, "<c:numFmt formatCode=\"{}\" sourceLinked=\"0\"/>", esc_attr(code));
    }
    x.push_str("<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>");
    if let Some(p) = position_for(o.position, g) {
        let _ = write!(x, "<c:dLblPos val=\"{p}\"/>");
    }
    let _ = write!(
        x,
        "<c:showLegendKey val=\"0\"/><c:showVal val=\"{}\"/><c:showCatName val=\"{}\"/><c:showSerName val=\"{}\"/><c:showPercent val=\"{}\"/><c:showBubbleSize val=\"0\"/>",
        u8::from(o.value),
        u8::from(o.category),
        u8::from(o.series_name),
        u8::from(o.percentage)
    );
    if let Some(s) = &o.separator {
        let _ = write!(x, "<c:separator>{}</c:separator>", crate::xml::esc(s));
    }
    x.push_str("</c:dLbls>");
    x
}

/// `<c:errBars>`. The direction is written in scatter and bubble charts only, where it can be X.
pub(super) fn error_bars_xml(e: &ErrorBars, g: G, wb: &Workbook, si: usize) -> String {
    let mut x = String::from("<c:errBars>");
    if matches!(g, G::Scatter { .. } | G::Bubble) {
        let _ = write!(x, "<c:errDir val=\"{}\"/>", if e.direction == ErrorBarDirection::X { "x" } else { "y" });
    }
    let sides = match e.sides {
        ErrorBarSides::Both => "both",
        ErrorBarSides::Plus => "plus",
        ErrorBarSides::Minus => "minus",
    };
    let kind = match e.kind {
        ErrorBarKind::Fixed => "fixedVal",
        ErrorBarKind::Percentage => "percentage",
        ErrorBarKind::StdDev => "stdDev",
        ErrorBarKind::StdErr => "stdErr",
        ErrorBarKind::Custom => "cust",
    };
    let _ = write!(x, "<c:errBarType val=\"{sides}\"/><c:errValType val=\"{kind}\"/><c:noEndCap val=\"{}\"/>", u8::from(e.no_end_cap));
    if e.kind == ErrorBarKind::Custom {
        for (tag, f) in [("plus", &e.plus), ("minus", &e.minus)] {
            if let Some(f) = f.as_deref().filter(|f| !f.trim().is_empty()) {
                x.push_str(&num_data(tag, Some(f), None, wb, si));
            }
        }
    } else if e.kind != ErrorBarKind::StdErr {
        let _ = write!(x, "<c:val val=\"{}\"/>", crate::xml::num(e.value));
    }
    if let Some(l) = fill_xml(e.line.as_ref(), wb) {
        let _ = write!(x, "<c:spPr><a:ln w=\"12700\">{l}</a:ln></c:spPr>");
    }
    x.push_str("</c:errBars>");
    x
}

/// Whether series of group `g` have error bars in the file format.
pub(super) fn takes_error_bars(g: G) -> bool {
    matches!(g, G::Bar { .. } | G::Line { .. } | G::Area { .. } | G::Scatter { .. } | G::Bubble)
}

/// `f` as a saved part gives it back: colours as RGB, widths to a hundredth of a point, custom
/// error amounts as `reference` spells them. For telling whether an edit was written.
pub(crate) fn comparable(f: &SeriesFormat, theme: &turaexcel_model::Theme, reference: &dyn Fn(&str) -> String) -> SeriesFormat {
    let rgb = |c: &Option<Color>| {
        c.as_ref().and_then(|c| c.resolve(theme)).map(|[r, g, b]| Color::Rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)))
    };
    let width = |w: Option<f32>| w.map(|w| (w * 100.0).round() / 100.0);
    let shape = |s: &ChartShapeFormat| ChartShapeFormat { fill: rgb(&s.fill), line: rgb(&s.line), line_width: width(s.line_width), ..s.clone() };
    let marker = |m: &MarkerFormat| MarkerFormat { fill: rgb(&m.fill), line: rgb(&m.line), ..m.clone() };
    SeriesFormat {
        shape: shape(&f.shape),
        marker: f.marker.as_ref().map(marker),
        points: f.points.iter().map(|p| PointFormat { index: p.index, shape: shape(&p.shape), marker: p.marker.as_ref().map(marker) }).collect(),
        labels: f.labels.clone(),
        error_bars: f
            .error_bars
            .iter()
            .map(|e| ErrorBars { line: rgb(&e.line), plus: e.plus.as_deref().map(reference), minus: e.minus.as_deref().map(reference), ..e.clone() })
            .collect(),
    }
}

/// The `c:dPt` elements of a series' points formatted apart (at most 4,096) and its own `c:dLbls`.
pub(super) fn points_and_labels_xml(s: &turaexcel_model::Series, g: G, wb: &Workbook) -> String {
    let mut x = String::new();
    if g != G::Stock {
        for p in s.format.points.iter().take(4_096) {
            x.push_str(&point_xml(p, g, wb));
        }
    }
    if let (None, Some(o)) = (&s.cell_labels, &s.format.labels) {
        x.push_str(&labels_xml(o, g));
    }
    x
}

/// The error bars a series of group `g` saves: none where the group has none, one set per
/// direction, and X bars only in scatter and bubble charts.
pub(super) fn written_error_bars(bars: &[ErrorBars], g: G) -> Vec<&ErrorBars> {
    if !takes_error_bars(g) {
        return vec![];
    }
    let both = matches!(g, G::Scatter { .. } | G::Bubble);
    let mut out: Vec<&ErrorBars> = Vec::new();
    for e in bars {
        if out.iter().any(|o| o.direction == e.direction) || (!both && e.direction == turaexcel_model::ErrorBarDirection::X) {
            continue;
        }
        out.push(e);
    }
    out
}
