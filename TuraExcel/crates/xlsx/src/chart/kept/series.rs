//! Writing a chart's series, and the groups they are drawn in, into its kept XML.

use std::collections::HashSet;

use craft_xml::{El, Local, Node};
use turaexcel_core::Value;
use turaexcel_model::{CellLabels, Chart, ChartKind, Color, Series, Trendline, Workbook};

use super::tree::{
    AXIS, GROUP, Names, SERIES, TRENDLINE, axis_ids, base, has, is_axis, is_group, kid, named, place, plot_mut, plot_of, put, series_at,
    series_at_mut, series_places, set_text, set_val, take, val,
};
use crate::chart::{
    G, cat_data, cell_labels, format, group_for, name_xml, num_data, plot_axes, ref_values, series_xml, trendline_xml, write_chart, x_data,
};
use crate::drawing::{from_craft_el, srgb};

const FILLS: &[&str] = &["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];
const SHAPE: &[&str] = &["xfrm", "custGeom", "prstGeom", "ln", "effectLst", "effectDag", "scene3d", "sp3d", "extLst"];

/// The chart's workbook and sheet, and what its XML calls things.
pub(super) struct Cx<'a> {
    pub wb: &'a Workbook,
    pub si: usize,
    pub names: &'a Names,
}

/// Which old series each new one continues: the same one, one with the same values, or the next
/// one left.
pub(super) fn continued(old: &[Series], new: &[Series]) -> Vec<Option<usize>> {
    type Fits = fn(&Series, &Series) -> bool;
    let same: Fits = |a, b| a == b;
    let same_values: Fits = |a, b| a.values == b.values && !a.values.is_empty();
    let any: Fits = |_, _| true;
    let mut left: Vec<Option<&Series>> = old.iter().map(Some).collect();
    let mut out: Vec<Option<usize>> = vec![None; new.len()];
    for (fits, in_place) in [(same, true), (same, false), (same_values, true), (same_values, false), (any, false)] {
        for (j, (n, slot)) in new.iter().zip(&mut out).enumerate().filter(|(_, (_, slot))| slot.is_none()) {
            let free = |s: &Option<&Series>| s.is_some_and(|o| fits(o, n));
            let found = if in_place { left.get(j).is_some_and(free).then_some(j) } else { left.iter().position(free) };
            if let Some(i) = found {
                if let Some(s) = left.get_mut(i) {
                    *s = None;
                }
                *slot = Some(i);
            }
        }
    }
    out
}

/// The group element a series of kind `k` is drawn in.
pub(super) fn group_name(k: ChartKind) -> &'static str {
    match group_for(k) {
        G::Bar { .. } => "barChart",
        G::Line { .. } => "lineChart",
        G::Pie => "pieChart",
        G::Doughnut => "doughnutChart",
        G::Area { .. } => "areaChart",
        G::Scatter { .. } => "scatterChart",
        G::Bubble => "bubbleChart",
        G::Radar => "radarChart",
        G::Stock => "stockChart",
    }
}

pub(super) fn has_trendlines(group: &str) -> bool {
    matches!(group, "barChart" | "lineChart" | "areaChart" | "scatterChart" | "bubbleChart")
}

/// Whether a series is drawn as a line, whose colour is its outline's.
fn is_line(group: &str, ser: &El) -> bool {
    matches!(group, "lineChart" | "radarChart" | "scatterChart") && !ser.path(&["spPr", "ln"].map(Local)).is_some_and(|l| has(l, "noFill"))
}

/// Replaces the fill among the properties of a shape (or of a line, where it comes first).
fn set_fill(props: &mut El, fill: Option<&El>) {
    let is_fill = |c: &Node| matches!(c, Node::El(x) if FILLS.contains(&x.local()));
    let geometry = |c: &Node| matches!(c, Node::El(x) if matches!(x.local(), "xfrm" | "custGeom" | "prstGeom"));
    let at = props.children.iter().position(is_fill).or_else(|| props.children.iter().rposition(geometry).map(|i| i + 1)).unwrap_or(0);
    props.children.retain(|c| !is_fill(c));
    if let Some(fill) = fill {
        props.children.insert(at.min(props.children.len()), Node::El(fill.clone()));
    }
}

fn is_filled(props: &El) -> bool {
    props.elements().any(|e| FILLS.contains(&e.local()))
}

fn set_color(ser: &mut El, group: &str, color: Option<&Color>, cx: &Cx<'_>) -> Option<()> {
    let fill = match color {
        Some(c) => Some(cx.names.element(&format!("<a:solidFill>{}</a:solidFill>", srgb(c, &cx.wb.theme)?))?),
        None => None,
    };
    let line = is_line(group, ser);
    let dots = !line && group == "scatterChart";
    if fill.is_some() && !dots && !has(ser, "spPr") {
        let props = El::new(named(ser, "spPr"));
        place(ser, props, SERIES);
    }
    if let Some(props) = ser.child_mut(Local("spPr")) {
        if is_filled(props) || !(line || dots) {
            set_fill(props, fill.as_ref());
        }
        if line && fill.is_some() && !has(props, "ln") {
            place(props, cx.names.element(r#"<a:ln w="28575" cap="rnd"/>"#)?, SHAPE);
        }
        // Without a fill, the colour of an outline is read as the series'.
        if let Some(ln) = props.child_mut(Local("ln")).filter(|ln| line || (fill.is_none() && has(ln, "solidFill"))) {
            set_fill(ln, fill.as_ref());
        }
    }
    if dots && fill.is_some() && !has(ser, "marker") {
        place(ser, cx.names.element(r#"<c:marker><c:symbol val="circle"/><c:size val="5"/></c:marker>"#)?, SERIES);
    }
    if let Some(marker) = ser.child_mut(Local("marker")) {
        if dots && fill.is_some() && !has(marker, "spPr") {
            let props = El::new(named(marker, "spPr"));
            place(marker, props, &["symbol", "size", "spPr", "extLst"]);
        }
        if let Some(props) = marker.child_mut(Local("spPr")).filter(|p| dots || has(p, "solidFill")) {
            set_fill(props, fill.as_ref());
        }
    }
    Some(())
}

/// Puts the model's trendlines in a series: unchanged ones stay as they were, a changed one keeps
/// the look of its line and its label.
fn set_trendlines(ser: &mut El, old: &[Trendline], new: &[Trendline], cx: &Cx<'_>) -> Option<()> {
    let read = |e: &El| val(e, "trendlineType").and_then(craft_drawingml::chart::TrendlineType::from_xml).is_some();
    let els: Vec<El> = take(ser, "trendline").into_iter().filter(read).collect();
    for (i, t) in new.iter().enumerate() {
        if let Some(same) = old.iter().position(|o| o == t).and_then(|i| els.get(i)) {
            place(ser, same.clone(), SERIES);
            continue;
        }
        let mut e = cx.names.element(&trendline_xml(t, cx.wb))?;
        // The one in its place, unless that one went elsewhere.
        if let (Some(was), Some(el)) = (old.get(i).filter(|o| !new.contains(o)), els.get(i)) {
            if (&was.color, was.width, was.dash) == (&t.color, t.width, t.dash) {
                take(&mut e, "spPr");
                kid(el, "spPr").into_iter().for_each(|p| place(&mut e, p.clone(), TRENDLINE));
            }
            if let Some(label) = kid(el, "trendlineLbl").filter(|_| has(&e, "trendlineLbl")) {
                put(&mut e, label.clone(), TRENDLINE);
            }
        }
        place(ser, e, SERIES);
    }
    Some(())
}

/// Replaces what `tags` (the name on category axes, and on value axes) of a series refers to.
fn set_data(ser: &mut El, s: &Series, tags: (&str, &str), cx: &Cx<'_>) -> Option<()> {
    let across = matches!(ser.local(), "ser") && (has(ser, "xVal") || has(ser, "yVal"));
    let old = [tags.0, tags.1].into_iter().find_map(|t| take(ser, t).into_iter().next());
    let xml = match tags.0 {
        "cat" => {
            let Some(f) = &s.categories else { return Some(()) };
            let numbers = ref_values(cx.wb, cx.si, f)
                .is_some_and(|values| values.iter().all(|v| matches!(v, Value::Number(_) | Value::Empty)) && values.iter().any(|v| !v.is_empty()));
            if across {
                x_data(f, cx.wb, cx.si)
            } else if numbers && old.as_ref().is_some_and(|o| has(o, "numRef")) {
                // Dates on a date axis.
                num_data("cat", Some(f), None, cx.wb, cx.si)
            } else {
                cat_data(f, &s.values, cx.wb, cx.si)
            }
        }
        "val" => num_data(if across { "yVal" } else { "val" }, Some(&s.values), s.number_format.as_deref(), cx.wb, cx.si),
        tag => num_data(tag, s.bubble_sizes.as_deref().or(Some(&s.values)), None, cx.wb, cx.si),
    };
    let mut new = cx.names.element(&xml)?;
    // The number format of the stored values is one the chart's axes and labels follow.
    let format = old.and_then(|o| o.path(&["numRef", "numCache", "formatCode"].map(Local)).map(|f| f.text().into_owned()));
    let code = new.child_mut(Local("numRef")).and_then(|r| r.child_mut(Local("numCache"))).and_then(|c| c.child_mut(Local("formatCode")));
    if let (Some(format), Some(code)) = (format, code) {
        set_text(code, &format);
    }
    place(ser, new, SERIES);
    Some(())
}

/// Whether a series takes its labels from cells.
pub(super) fn has_cell_labels(ser: &El) -> bool {
    cell_labels::read(&from_craft_el(ser)).is_some()
}

/// Labels that now show other cells keep their look; labels that show something else are written
/// anew.
fn set_cell_labels(ser: &mut El, group: &str, old: Option<&CellLabels>, new: &Series, cx: &Cx<'_>) -> Option<()> {
    let names_cells = |c: &Node| matches!(c, Node::El(x) if x.attr("uri").is_some_and(|u| u.eq_ignore_ascii_case(cell_labels::RANGE_URI)));
    let mut list = take(ser, "extLst").into_iter().next().unwrap_or_else(|| El::new(named(ser, "extLst")));
    list.children.retain(|c| !names_cells(c));
    let now = new.cell_labels.as_ref();
    let same_look = old.zip(now).is_some_and(|(a, b)| CellLabels { cells: b.cells.clone(), ..a.clone() } == *b);
    if !same_look {
        take(ser, "dLbls");
    }
    if let Some(l) = now {
        if !same_look {
            let g = match group {
                "lineChart" => G::Line { grouping: "standard", markers: false },
                "scatterChart" => G::Scatter { lines: false },
                "bubbleChart" => G::Bubble,
                // Labels that have no place of their own to write.
                _ => G::Pie,
            };
            let points = ref_values(cx.wb, cx.si, &new.values).map_or(0, |v| v.len());
            place(ser, cx.names.element(&cell_labels::labels_xml(l, points, g))?, SERIES);
        }
        list.push(cx.names.element(&cell_labels::range_xml(l, cx.wb, cx.si))?);
    }
    if list.elements().next().is_some() {
        place(ser, list, SERIES);
    }
    Some(())
}

/// Replaces the outline (`a:ln`) among a shape's properties, keeping its other properties.
fn set_outline(props: &mut El, ln: Option<El>) {
    take(props, "ln");
    if let Some(ln) = ln {
        place(props, ln, SHAPE);
    }
}

/// Writes a changed series format into `ser`, drawn in group `g`: the line or outline, the
/// markers, the points formatted apart, the label options and the error bars that changed.
fn set_format(ser: &mut El, g: G, old: &Series, new: &Series, cx: &Cx<'_>) -> Option<()> {
    let (o, n) = (&old.format, &new.format);
    let line_like = matches!(g, G::Line { .. } | G::Radar | G::Scatter { lines: true });
    if o.shape != n.shape && g != (G::Scatter { lines: false }) && g != G::Stock {
        let fresh = cx.names.element(&format::series_props(&n.shape, new.color.as_ref(), line_like, cx.wb))?;
        if !has(ser, "spPr") {
            place(ser, El::new(named(ser, "spPr")), SERIES);
        }
        let props = ser.child_mut(Local("spPr"))?;
        set_outline(props, kid(&fresh, "ln").cloned());
        if !line_like && o.shape.no_fill != n.shape.no_fill {
            let fill = fresh.elements().find(|e| FILLS.contains(&e.local())).cloned();
            set_fill(props, fill.as_ref());
        }
    }
    if o.marker != n.marker && format::takes_markers(g) {
        take(ser, "marker");
        if let Some(m) = &n.marker {
            place(ser, cx.names.element(&format::marker_xml(m, new.color.as_ref(), cx.wb))?, SERIES);
        }
    }
    if o.points != n.points && g != G::Stock {
        let changed: Vec<u32> = o.points.iter().chain(&n.points).map(|p| p.index).filter(|i| o.point(*i) != n.point(*i)).collect();
        ser.children.retain(|c| {
            !matches!(c, Node::El(x) if x.local() == "dPt" && kid(x, "idx").and_then(|i| i.attr("val")).and_then(|v| v.trim().parse::<u32>().ok()).is_some_and(|i| changed.contains(&i)))
        });
        for p in n.points.iter().filter(|p| changed.contains(&p.index)) {
            place(ser, cx.names.element(&format::point_xml(p, g, cx.wb))?, SERIES);
        }
    }
    if o.labels != n.labels && new.cell_labels.is_none() {
        take(ser, "dLbls");
        if let Some(l) = &n.labels {
            place(ser, cx.names.element(&format::labels_xml(l, g))?, SERIES);
        }
    }
    if o.error_bars != n.error_bars && format::takes_error_bars(g) {
        take(ser, "errBars");
        for e in format::written_error_bars(&n.error_bars, g) {
            place(ser, cx.names.element(&format::error_bars_xml(e, g, cx.wb, cx.si))?, SERIES);
        }
    }
    Some(())
}

/// Writes what differs between `old`, what `ser` holds, and `new` into a series of group `group`
/// (drawn as `g`).
fn update_series(ser: &mut El, group: &str, g: G, old: &Series, new: &Series, cx: &Cx<'_>) -> Option<()> {
    if old.name != new.name {
        take(ser, "tx");
        if let Some(n) = &new.name {
            place(ser, cx.names.element(&name_xml(n, cx.wb, cx.si))?, SERIES);
        }
    }
    if old.categories != new.categories {
        set_data(ser, new, ("cat", "xVal"), cx)?;
    }
    if old.values != new.values || old.number_format != new.number_format {
        set_data(ser, new, ("val", "yVal"), cx)?;
    }
    if old.bubble_sizes != new.bubble_sizes && group == "bubbleChart" {
        set_data(ser, new, ("bubbleSize", "bubbleSize"), cx)?;
    }
    if old.color != new.color {
        set_color(ser, group, new.color.as_ref(), cx)?;
    }
    if old.cell_labels != new.cell_labels {
        set_cell_labels(ser, group, old.cell_labels.as_ref(), new, cx)?;
    }
    if old.smooth != new.smooth && matches!(group, "lineChart" | "scatterChart") {
        set_val(ser, "smooth", if new.smooth { "1" } else { "0" }, SERIES);
    }
    if old.trendlines != new.trendlines && has_trendlines(group) {
        set_trendlines(ser, &old.trendlines, &new.trendlines, cx)?;
    }
    if old.format != new.format {
        set_format(ser, g, old, new, cx)?;
    }
    Some(())
}

/// Formatting indexes (`c:idx`) no series has; automatic colours go by them.
fn free_indexes(root: &El) -> impl Iterator<Item = usize> + use<> {
    let used: HashSet<usize> = series_places(root).into_iter().filter_map(|at| val(series_at(root, at)?.1, "idx")?.trim().parse().ok()).collect();
    (0..).filter(move |i| !used.contains(i))
}

/// Brings the series to the model's list: changed ones in place, removed ones taken out, new ones
/// beside the one before them. `None` when the chart's groups don't fit the new list.
pub(super) fn update_list(root: &mut El, old: &Chart, new: &Chart, from: &[Option<usize>], cx: &Cx<'_>) -> Option<()> {
    let places = series_places(root);
    if places.len() != old.series.len() {
        return None;
    }
    let renumber = from.len() != old.series.len() || from.iter().enumerate().any(|(j, i)| *i != Some(j));
    let new_kinds = new.series_kinds();
    for (j, (n, i)) in new.series.iter().zip(from).enumerate() {
        let Some(i) = *i else { continue };
        let (o, at) = (old.series.get(i)?, *places.get(i)?);
        let group = base(series_at(root, at)?.0.local());
        let g = group_for(*new_kinds.get(j)?);
        let ser = series_at_mut(root, at)?;
        update_series(ser, &group, g, o, n, cx)?;
        if renumber {
            set_val(ser, "order", &j.to_string(), SERIES);
        }
    }
    let kinds = new.series_kinds();
    let mut free = free_indexes(root);
    let mut added = vec![];
    for (j, n) in new.series.iter().enumerate().filter(|(j, _)| from.get(*j).is_some_and(Option::is_none)) {
        let beside = (0..j).rev().chain(j..from.len()).find_map(|k| from.get(k).copied().flatten())?;
        let at = *places.get(beside)?;
        let kind = *kinds.get(j)?;
        if base(series_at(root, at)?.0.local()) != group_name(kind) || old.series.get(beside)?.secondary != n.secondary {
            return None;
        }
        let mut ser = cx.names.element(&series_xml(n, free.next()?, group_for(kind), kind, cx.wb, cx.si))?;
        set_val(&mut ser, "order", &j.to_string(), SERIES);
        added.push((at, ser));
    }
    let gone: Vec<_> = places.iter().enumerate().filter(|(i, _)| !from.contains(&Some(*i))).map(|(_, at)| *at).collect();
    if added.is_empty() && gone.is_empty() {
        return Some(());
    }
    let plot = plot_mut(root)?;
    for (g, group) in plot.children.iter_mut().enumerate() {
        let Node::El(group) = group else { continue };
        let was = std::mem::take(&mut group.children);
        for (s, c) in was.into_iter().enumerate() {
            if !gone.contains(&(g, s)) {
                group.children.push(c);
            }
            group.children.extend(added.iter().filter(|(at, _)| *at == (g, s)).map(|(_, ser)| Node::El(ser.clone())));
        }
    }
    drop_empty_groups(plot);
    Some(())
}

/// Groups left without series go, with the axes only they used; a chart keeps one.
fn drop_empty_groups(plot: &mut El) {
    if !plot.elements().any(|g| is_group(g) && has(g, "ser")) {
        return;
    }
    let ids = |p: &El| p.elements().filter(|g| is_group(g)).flat_map(axis_ids).collect::<HashSet<_>>();
    let before = ids(plot);
    plot.children.retain(|c| !matches!(c, Node::El(g) if is_group(g) && !has(g, "ser")));
    let after = ids(plot);
    let unused = |id: &str| before.contains(id) && !after.contains(id);
    plot.children.retain(|c| !matches!(c, Node::El(a) if is_axis(a) && val(a, "axId").is_some_and(unused)));
}

// ---------------------------------------------------------------- another chart type

/// A place for labels that one chart type has can be invalid in another, which damages the file.
fn unplace_labels(e: &mut El) {
    if let Some(labels) = e.child_mut(Local("dLbls")) {
        take(labels, "dLblPos");
        labels.elements_mut().filter(|l| l.local() == "dLbl").for_each(|l| {
            take(l, "dLblPos");
        });
    }
}

/// Whether shape properties say more than a plain fill and line, which the model holds.
fn is_styled(props: &El) -> bool {
    props.descendants().any(|e| match e.local() {
        "prstDash" => e.attr("val") != Some("solid"),
        "gradFill" | "pattFill" | "blipFill" | "custDash" | "outerShdw" | "innerShdw" | "glow" | "softEdge" => true,
        _ => false,
    })
}

/// Gives `ser`, written for group `group`, the formatting `old` had in another kind of group, as
/// far as the new type has a place for it. `lost` is set when something is left behind.
fn restyle(ser: &mut El, group: &str, old: &El, old_group: &str, kinds: (ChartKind, ChartKind), lost: &mut bool) {
    let dots = kinds.0 == ChartKind::Scatter || kinds.1 == ChartKind::Scatter;
    let alike = !dots && is_line(old_group, old) == is_line(group, ser);
    let markers = |k: ChartKind| {
        use ChartKind::*;
        matches!(k, LineMarkers | LineStacked100Markers | LineStacked | Scatter | ScatterLines | Radar)
    };
    let marked = old.path(&["marker", "symbol"].map(Local)).and_then(|s| s.attr("val")).is_some_and(|s| s != "none");
    let bars = matches!(group, "barChart" | "lineChart" | "areaChart" | "scatterChart" | "bubbleChart");
    for (name, fits) in
        [("spPr", alike), ("marker", marked && markers(kinds.0) && markers(kinds.1)), ("dPt", alike), ("dLbls", true), ("errBars", bars)]
    {
        let els: Vec<El> = old.children(Local(name)).cloned().collect();
        if !fits {
            *lost |= match name {
                "spPr" => els.iter().any(is_styled),
                "marker" => marked && markers(kinds.1),
                _ => !els.is_empty(),
            };
            continue;
        }
        if !els.is_empty() {
            take(ser, name);
            els.into_iter().for_each(|e| place(ser, e, SERIES));
        }
    }
    unplace_labels(ser);
    if has_trendlines(group) && old.children(Local("trendline")).count() == ser.children(Local("trendline")).count() {
        take(ser, "trendline");
        old.children(Local("trendline")).for_each(|t| place(ser, t.clone(), SERIES));
    }
    // Only where both axes have values do error bars say which way they go.
    let directed = matches!(group, "scatterChart" | "bubbleChart");
    for mut bars in take(ser, "errBars") {
        let dir = take(&mut bars, "errDir").first().and_then(|d| d.attr("val")).unwrap_or("y").to_string();
        if directed {
            let e = El::new(named(&bars, "errDir")).with_attr("val", dir);
            place(&mut bars, e, &["errDir"]);
        } else if dir == "x" {
            *lost = true;
            continue;
        }
        place(ser, bars, SERIES);
    }
}

/// The plot area the model writes for the chart: groups, series and axes the kept one lacks.
fn written_plot(ch: &Chart, cx: &Cx<'_>) -> Option<El> {
    let root = craft_xml::parse(write_chart(cx.wb, cx.si, ch, "").as_bytes()).ok()?;
    let mut plot = plot_of(&root)?.clone();
    // Each of these may be moved to the kept part on its own.
    for part in plot.elements_mut() {
        for e in part.elements_mut() {
            e.elements_mut().for_each(|e| cx.names.declare(e));
            cx.names.declare(e);
        }
        cx.names.declare(part);
    }
    Some(plot)
}

/// Draws the chart in the groups the model now has (another type, another axis for a series),
/// keeping the axes that still fit, and the formatting of each series.
pub(super) fn regroup(root: &mut El, old: &Chart, new: &Chart, from: &[Option<usize>], cx: &Cx<'_>, lost: &mut bool) -> Option<()> {
    let fresh = written_plot(new, cx)?;
    let places = series_places(root);
    if places.len() != old.series.len() {
        return None;
    }
    let plot = plot_of(root)?;
    let groups: Vec<&El> = plot.elements().filter(|e| is_group(e)).collect();
    let (axes, ids) = fitted_axes(plot, &fresh, old.kind)?;
    let (old_kinds, new_kinds) = (old.series_kinds(), new.series_kinds());
    let mut free = free_indexes(root);
    let mut fresh_groups = vec![];
    for group in fresh.elements().filter(|e| is_group(e)) {
        let name = group.local().to_string();
        let mut group = group.clone();
        for a in group.elements_mut().filter(|a| a.local() == "axId") {
            if let Some((_, id)) = ids.iter().find(|(id, _)| a.attr("val") == Some(id)) {
                a.set_attr("val", id);
            }
        }
        for ser in group.elements_mut().filter(|s| s.local() == "ser") {
            // The writer numbers series by their place in the model.
            let j: usize = val(ser, "order")?.parse().ok()?;
            let n = new.series.get(j)?;
            let Some(i) = from.get(j).copied().flatten() else {
                set_val(ser, "idx", &free.next()?.to_string(), SERIES);
                continue;
            };
            let o = old.series.get(i)?;
            let (old_group, old_ser) = series_at(root, *places.get(i)?)?;
            let kinds = (*old_kinds.get(i)?, *new_kinds.get(j)?);
            let old_name = base(old_group.local());
            if old_name == name && (kinds.0 == kinds.1 || !matches!(name.as_str(), "lineChart" | "scatterChart")) {
                let mut mine = old_ser.clone();
                update_series(&mut mine, &name, group_for(kinds.1), o, n, cx)?;
                if kinds.0 != kinds.1 {
                    unplace_labels(&mut mine);
                }
                *ser = mine;
            } else {
                restyle(ser, &name, old_ser, &old_name, kinds, lost);
                if o.color != n.color {
                    set_color(ser, &name, n.color.as_ref(), cx)?;
                }
                // The same data, as the file had it.
                for (same, tags) in [(o.categories == n.categories, ["cat", "xVal"]), (o.values == n.values, ["val", "yVal"])] {
                    let now = tags.into_iter().find(|t| has(ser, t)).filter(|_| same);
                    if let (Some(now), Some(mine)) = (now, tags.into_iter().find_map(|t| kid(old_ser, t))) {
                        put(ser, El { name: named(mine, now), ..mine.clone() }, SERIES);
                    }
                }
                set_val(ser, "idx", val(old_ser, "idx")?, SERIES);
            }
            set_val(ser, "order", &j.to_string(), SERIES);
        }
        restyle_group(&mut group, &name, &groups);
        fresh_groups.push(group);
    }
    let plot = plot_mut(root)?;
    let drawn = |c: &Node| matches!(c, Node::El(e) if is_group(e) || is_axis(e));
    let at = plot.children.iter().position(drawn).unwrap_or(plot.children.len());
    plot.children.retain(|c| !drawn(c));
    plot.children.splice(at..at, fresh_groups.into_iter().chain(axes).map(Node::El));
    // The model's charts are flat.
    let chart = root.child_mut(Local("chart"))?;
    for n in ["view3D", "floor", "sideWall", "backWall"] {
        take(chart, n);
    }
    Some(())
}

/// Gives a group the settings of the one of its type the chart had; else only its labels.
fn restyle_group(group: &mut El, name: &str, had: &[&El]) {
    let Some(was) = had.iter().find(|w| base(w.local()) == name) else {
        if let Some(labels) = had.iter().find_map(|w| kid(w, "dLbls")) {
            put(group, labels.clone(), GROUP);
            unplace_labels(group);
        }
        return;
    };
    let alike = val(was, "grouping") == val(group, "grouping");
    for n in ["varyColors", "dLbls", "gapWidth", "overlap", "serLines", "dropLines", "hiLowLines", "upDownBars", "bubbleScale", "sizeRepresents"] {
        // How far bars overlap goes with how they are stacked.
        if let Some(e) = kid(was, n).filter(|_| alike || n != "overlap") {
            put(group, e.clone(), GROUP);
        }
    }
    if !alike {
        unplace_labels(group);
    }
}

/// Axes, and the id each of the written ones goes by now.
type FittedAxes = (Vec<El>, Vec<(String, String)>);

/// The axes of `fresh`, each replaced by the one `plot` had in its place when that shows the same
/// kind of scale.
fn fitted_axes(plot: &El, fresh: &El, kind: ChartKind) -> Option<FittedAxes> {
    let primary: Vec<String> = plot_axes(Some(&from_craft_el(plot)), kind).primary.iter().map(|id| (*id).to_string()).collect();
    let pairs = plot.elements().filter(|g| is_group(g)).map(axis_ids);
    let secondary = pairs.filter(|ids| ids.len() >= 2).find(|ids| *ids != primary).unwrap_or_default();
    let had: Vec<&El> = plot.elements().filter(|e| is_axis(e)).collect();
    let mut free = (500_000_001u32..).map(|n| n.to_string()).filter(|id| !had.iter().any(|a| val(a, "axId") == Some(id)));
    let (mut axes, mut ids) = (vec![], vec![]);
    // The writer's ids: across and up, of the primary and of the secondary pair.
    for (pair, was) in [(["1", "2"], &primary), (["3", "4"], &secondary)] {
        let mut kept = vec![];
        for (i, id) in pair.into_iter().enumerate() {
            let Some(written) = fresh.elements().find(|a| is_axis(a) && val(a, "axId") == Some(id)) else { continue };
            let mine = was.get(i).and_then(|id| had.iter().copied().find(|a| val(a, "axId") == Some(id)));
            let mut axis = match mine {
                Some(a) if (a.local() == "valAx") == (written.local() == "valAx") => a.clone(),
                mine => {
                    let mut a = written.clone();
                    for n in ["title", "spPr", "txPr"] {
                        if let Some(e) = mine.and_then(|m| kid(m, n)) {
                            put(&mut a, e.clone(), AXIS);
                        }
                    }
                    set_val(&mut a, "axId", &free.next()?, AXIS);
                    a
                }
            };
            set_val(&mut axis, "axPos", val(written, "axPos")?, AXIS);
            ids.push((id.to_string(), val(&axis, "axId")?.to_string()));
            kept.push(axis);
        }
        if let [a, b] = &mut kept[..] {
            let (x, y) = (val(a, "axId")?.to_string(), val(b, "axId")?.to_string());
            set_val(a, "crossAx", &y, AXIS);
            set_val(b, "crossAx", &x, AXIS);
        }
        axes.append(&mut kept);
    }
    Some((axes, ids))
}
