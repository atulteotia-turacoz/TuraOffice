//! Charts read from a file are saved by changing their original XML where the model changed, so
//! that what the model doesn't hold (axis limits and number formats, line dashes, the labels of
//! one series, error bars, fonts…) survives edits of the chart, of its cells and of its sheets.
//!
//! A changed part is read back before it is used: one that doesn't say what the model says is
//! given up, and the model writes the chart ([`keeps_formatting`] tells the user).

mod options;
mod series;
mod stored;
mod tree;

use craft_xml::{El, Local, Node};
use turaexcel_model::{AxisCross, AxisScale, CellLabels, Chart, ChartKind, Color, LegendPos, PreservedChart, Trendline, Workbook};

pub(crate) use stored::{remember, unchanged};
pub(crate) use tree::{kid, named, place, put, take};

use self::series::{Cx, continued, group_name, has_cell_labels, has_trendlines, regroup, update_list};
use self::tree::{
    AXIS, CHART, CHART_SPACE, DATA_TABLE, GROUP, LABELS, LEGEND, Names, SCALING, SERIES, has, is_axis, is_group, plot_mut, plot_of, set_flag,
    set_text, set_title_text, set_val,
};
use super::{
    ChartReadBudget, chart_ref_to_file, dlbls, is_defined_name, is_ref, literal_text, plot_axes, read_chart_with_budget, strip_book, title_xml,
};
use crate::drawing::from_craft_el;
use crate::passthrough::{same_part, unplaced};
use crate::xml::esc;

fn chart_tree(k: &PreservedChart) -> Option<El> {
    craft_xml::parse(&k.parts.iter().find(|q| same_part(&q.name, &k.part))?.data).ok()
}

/// Sets (or with `None` removes) the title under `parent`.
fn set_title(parent: &mut El, text: Option<&str>, order: &[&str], names: &Names) -> Option<()> {
    let Some(text) = text else {
        take(parent, "title");
        return Some(());
    };
    match parent.child_mut(Local("title")) {
        Some(t) => set_title_text(t, text),
        None => place(parent, names.element(&title_xml(text))?, order),
    }
    Some(())
}

/// The axes that hold the chart's axis titles (across, up), as places among the plot area's
/// elements.
fn title_axes(root: &El, kind: ChartKind) -> (Option<usize>, Option<usize>) {
    let Some(plot) = plot_of(root).map(from_craft_el) else { return (None, None) };
    let axes = plot_axes(Some(&plot), kind);
    let at = |a: Option<&crate::xml::El>| a.and_then(|a| plot.children.iter().position(|c| std::ptr::eq(c, a)));
    (at(axes.across), at(axes.up))
}

/// Writes an axis' order (`c:orientation`).
fn set_orientation(axis: &mut El, reverse: bool, names: &Names) -> Option<()> {
    if axis.child_mut(Local("scaling")).is_none() {
        place(axis, names.element("<c:scaling><c:orientation val=\"minMax\"/></c:scaling>")?, AXIS);
    }
    let scaling = axis.child_mut(Local("scaling"))?;
    set_val(scaling, "orientation", if reverse { "maxMin" } else { "minMax" }, SCALING);
    Some(())
}

/// Writes where an axis crosses the other one; `None` is automatic (at zero).
fn set_crossing(axis: &mut El, cross: Option<AxisCross>) {
    take(axis, "crosses");
    take(axis, "crossesAt");
    match cross {
        Some(AxisCross::At(v)) if v.is_finite() => set_val(axis, "crossesAt", &crate::xml::num(v), AXIS),
        Some(AxisCross::Max) => set_val(axis, "crosses", "max", AXIS),
        _ => set_val(axis, "crosses", "autoZero", AXIS),
    }
}

/// Writes a value axis' fixed bounds, major unit, logarithmic base and order, taking away those
/// that became automatic.
fn set_scale(axis: &mut El, scale: &AxisScale, names: &Names) -> Option<()> {
    set_orientation(axis, scale.reverse, names)?;
    let scaling = axis.child_mut(Local("scaling"))?;
    for (name, v) in [("max", scale.max), ("min", scale.min), ("logBase", scale.log_base)] {
        match v {
            Some(v) => set_val(scaling, name, &crate::xml::num(v), SCALING),
            None => {
                take(scaling, name);
            }
        }
    }
    match scale.major {
        Some(u) => set_val(axis, "majorUnit", &crate::xml::num(u), AXIS),
        None => {
            take(axis, "majorUnit");
        }
    }
    Some(())
}

/// Writes a value axis' own number format, or with `None` links it to the cells' again.
fn set_axis_format(axis: &mut El, code: Option<&str>, names: &Names) -> Option<()> {
    let xml = format!("<c:numFmt formatCode=\"{}\" sourceLinked=\"{}\"/>", crate::xml::esc_attr(code.unwrap_or("General")), u8::from(code.is_none()));
    put(axis, names.element(&xml)?, AXIS);
    Some(())
}

/// Writes a changed Format Axis setup into the value axis (`up`) and the other axis (`across`):
/// a scatter's X axis, or the category axis, whose order and crossing are set there.
fn set_axes(root: &mut El, old: &Chart, new: &Chart, (across, up): (Option<usize>, Option<usize>), names: &Names) -> Option<()> {
    let (o, n) = (&old.axes, &new.axes);
    if let Some(up) = up {
        let axis = plot_mut(root)?.elements_mut().nth(up)?;
        if axis.local() == "valAx" {
            let scale = AxisScale { cross: None, ..n.value };
            if (AxisScale { cross: None, ..o.value }) != scale {
                set_scale(axis, &scale, names)?;
            }
            if o.value_format != n.value_format {
                set_axis_format(axis, n.value_format.as_deref(), names)?;
            }
            if o.x.cross != n.x.cross {
                set_crossing(axis, n.x.cross);
            }
        }
    }
    if let Some(across) = across {
        let axis = plot_mut(root)?.elements_mut().nth(across)?;
        if axis.local() == "valAx" {
            let scale = AxisScale { cross: None, ..n.x };
            if (AxisScale { cross: None, ..o.x }) != scale {
                set_scale(axis, &scale, names)?;
            }
        } else if o.category_reverse != n.category_reverse {
            set_orientation(axis, n.category_reverse, names)?;
        }
        if o.value.cross != n.value.cross {
            set_crossing(axis, n.value.cross);
        }
    }
    Some(())
}

fn set_style(root: &mut El, style: u32) {
    let wrapper = root.child_mut(Local("AlternateContent")).filter(|w| w.find(Local("style")).is_some());
    let wrapped = wrapper.is_some();
    for branch in wrapper.into_iter().flat_map(|w| w.elements_mut()) {
        // The newer element's styles are the old ones plus 100.
        let value = if branch.local() == "Choice" { style + 100 } else { style };
        if let Some(s) = branch.child_mut(Local("style")) {
            s.set_attr("val", value);
        }
    }
    if !wrapped || has(root, "style") {
        set_val(root, "style", &style.to_string(), CHART_SPACE);
    }
}

fn set_labels(root: &mut El, on: bool, names: &Names) -> Option<()> {
    let labels = names.element(&dlbls(on))?;
    for group in plot_mut(root)?.elements_mut().filter(|g| is_group(g)) {
        for ser in group.elements_mut().filter(|s| s.local() == "ser") {
            let cells = has_cell_labels(ser);
            match ser.child_mut(Local("dLbls")) {
                Some(_) if !on => {
                    take(ser, "dLbls");
                }
                // Labels with the text of cells go on showing that.
                Some(_) if cells => {}
                Some(d) if has(d, "delete") => put(ser, labels.clone(), SERIES),
                Some(d) => set_flag(d, "showVal", true, LABELS),
                None => {}
            }
        }
        match group.child_mut(Local("dLbls")).filter(|d| on && !has(d, "delete")) {
            Some(d) => set_flag(d, "showVal", true, LABELS),
            None => put(group, labels.clone(), GROUP),
        }
    }
    Some(())
}

fn set_legend(root: &mut El, legend: LegendPos, names: &Names) -> Option<()> {
    let chart = root.child_mut(Local("chart"))?;
    let pos = match legend {
        LegendPos::None => {
            take(chart, "legend");
            return Some(());
        }
        LegendPos::Bottom => "b",
        LegendPos::Top => "t",
        LegendPos::Left => "l",
        LegendPos::Right => "r",
    };
    if let Some(l) = chart.child_mut(Local("legend")) {
        set_val(l, "legendPos", pos, LEGEND);
        // A place set by hand would win over the side.
        take(l, "layout");
    } else {
        place(chart, names.element(&format!(r#"<c:legend><c:legendPos val="{pos}"/><c:overlay val="0"/></c:legend>"#))?, CHART);
    }
    Some(())
}

fn set_data_table(root: &mut El, table: Option<&turaexcel_model::ChartDataTable>, names: &Names) -> Option<()> {
    let plot = plot_mut(root)?;
    let Some(t) = table else {
        take(plot, "dTable");
        return Some(());
    };
    if !has(plot, "dTable") {
        let at = plot.children.iter().rposition(|c| matches!(c, Node::El(x) if is_axis(x) || is_group(x))).map_or(0, |i| i + 1);
        plot.children.insert(at, Node::El(names.element("<c:dTable/>")?));
    }
    let e = plot.child_mut(Local("dTable"))?;
    for (n, on) in
        [("showHorzBorder", t.horizontal_border), ("showVertBorder", t.vertical_border), ("showOutline", t.outline), ("showKeys", t.show_keys)]
    {
        set_flag(e, n, on, DATA_TABLE);
    }
    Some(())
}

/// Links the chart to another PivotTable, or to none; the workbook's name in the link stays.
fn set_pivot(root: &mut El, link: Option<&str>, book: &str, names: &Names) -> Option<()> {
    let Some(link) = link.map(str::trim).filter(|l| !l.is_empty()).map(strip_book) else {
        take(root, "pivotSource");
        take(root.child_mut(Local("chart"))?, "pivotFmts");
        return Some(());
    };
    if let Some(name) = root.child_mut(Local("pivotSource")).and_then(|p| p.child_mut(Local("name"))) {
        let text = name.text().into_owned();
        let file = text.strip_suffix(strip_book(&text)).unwrap_or("");
        set_text(name, &format!("{file}{link}"));
        return Some(());
    }
    let xml = format!(r#"<c:pivotSource><c:name>[{}]{}</c:name><c:fmtId val="0"/></c:pivotSource>"#, esc(book), esc(link));
    place(root, names.element(&xml)?, CHART_SPACE);
    Some(())
}

/// Writes what differs between `old`, the chart as read, and `new`, the chart now, into the XML it
/// was read from. `lost` is set when formatting of a changed chart type is left behind.
fn patch(root: &mut El, old: &Chart, new: &Chart, wb: &Workbook, si: usize, book: &str, lost: &mut bool) -> Option<()> {
    let names = &Names::of(root);
    let cx = &Cx { wb, si, names };
    let from = continued(&old.series, &new.series);
    let (old_kinds, new_kinds) = (old.series_kinds(), new.series_kinds());
    let drawn = |c: &Chart, kinds: &[ChartKind], i: usize| Some((*kinds.get(i)?, c.series.get(i)?.secondary));
    let moved = from.iter().enumerate().any(|(j, i)| i.is_some_and(|i| drawn(old, &old_kinds, i) != drawn(new, &new_kinds, j)));
    let retyped = old.kind != new.kind && (old_kinds.is_empty() || new_kinds.is_empty());
    let mut listed = root.clone();
    if !moved && !retyped && update_list(&mut listed, old, new, &from, cx).is_some() {
        *root = listed;
    } else {
        regroup(root, old, new, &from, cx, lost)?;
    }
    if old.title != new.title {
        let chart = root.child_mut(Local("chart"))?;
        set_title(chart, new.title.as_deref().filter(|t| !t.is_empty()), CHART, names)?;
        // No title is the automatic one, an empty title one that was turned off.
        set_flag(chart, "autoTitleDeleted", new.title.as_deref() == Some(""), CHART);
    }
    let (across, up) = title_axes(root, new.kind);
    for (changed, text, at) in [(old.x_title != new.x_title, &new.x_title, across), (old.y_title != new.y_title, &new.y_title, up)] {
        if let Some(at) = at.filter(|_| changed) {
            set_title(plot_mut(root)?.elements_mut().nth(at)?, text.as_deref(), AXIS, names)?;
        }
    }
    if old.axes != new.axes {
        set_axes(root, old, new, (across, up), names)?;
        options::set_options(root, &old.axes, &new.axes, (across, up), names)?;
    }
    if let Some(up) = up.filter(|_| old.gridlines != new.gridlines) {
        let axis = plot_mut(root)?.elements_mut().nth(up)?;
        // Gridlines that are there but not drawn give way too.
        take(axis, "majorGridlines");
        if new.gridlines {
            place(axis, names.element("<c:majorGridlines/>")?, AXIS);
        }
    }
    if old.data_labels != new.data_labels {
        set_labels(root, new.data_labels, names)?;
    }
    let (hole, angle) = (new.hole_size.clamp(10, 90).to_string(), (new.first_slice_angle % 360).to_string());
    for group in plot_mut(root)?.elements_mut() {
        if old.hole_size != new.hole_size && group.local() == "doughnutChart" {
            set_val(group, "holeSize", &hole, GROUP);
        }
        if old.first_slice_angle != new.first_slice_angle && matches!(group.local(), "doughnutChart" | "pieChart") {
            set_val(group, "firstSliceAng", &angle, GROUP);
        }
    }
    if old.data_table != new.data_table {
        set_data_table(root, new.data_table.as_ref(), names)?;
    }
    if old.legend != new.legend {
        set_legend(root, new.legend, names)?;
    }
    if old.style != new.style {
        set_style(root, new.style);
    }
    if old.pivot != new.pivot {
        set_pivot(root, new.pivot.as_deref(), book, names)?;
    }
    Some(())
}

/// Whether the part, read back, gives the chart: what wasn't edited as it was (`raw`, what the
/// part gave before the edit), the rest as the model has it.
fn says(root: &El, raw: &Chart, old: &Chart, new: &Chart, wb: &Workbook, si: usize, budget: &mut ChartReadBudget) -> bool {
    let Some((back, _)) = read_chart_with_budget(&from_craft_el(root), budget) else { return false };
    let Some(plot) = plot_of(root) else { return false };
    let group = |names: &[&str]| plot.elements().any(|g| names.contains(&g.local()));
    fn pick<'a, T: PartialEq + ?Sized>(raw: &'a T, old: &T, new: &'a T) -> &'a T {
        if old == new { raw } else { new }
    }
    let clean = |t: &Option<String>| t.as_ref().map(|t| t.chars().filter(|c| !c.is_control() || *c == '\n').collect::<String>());
    let (lines, scatter) = (group(&["lineChart"]), group(&["scatterChart", "bubbleChart"]));
    let on_axes = || {
        back.gridlines == *pick(&raw.gridlines, &old.gridlines, &new.gridlines)
            && back.axes.value == pick(&raw.axes, &old.axes, &new.axes).value
            && back.axes.value_format == pick(&raw.axes, &old.axes, &new.axes).value_format
            && back.axes.category_reverse == pick(&raw.axes, &old.axes, &new.axes).category_reverse
            && (!group(&["scatterChart", "bubbleChart"]) || back.axes.x == pick(&raw.axes, &old.axes, &new.axes).x)
            && (!group(&["scatterChart", "bubbleChart"])
                || back.x_number_format == *pick(&raw.x_number_format, &old.x_number_format, &new.x_number_format))
            && options::comparable(&back.axes, lines, scatter) == options::comparable(pick(&raw.axes, &old.axes, &new.axes), lines, scatter)
            && clean(&back.x_title) == clean(pick(&raw.x_title, &old.x_title, &new.x_title))
            && clean(&back.y_title) == clean(pick(&raw.y_title, &old.y_title, &new.y_title))
    };
    let link = |c: &Option<String>| c.as_deref().map(|l| strip_book(l.trim()).to_string()).filter(|l| !l.is_empty());
    let same = clean(&back.title) == clean(pick(&raw.title, &old.title, &new.title))
        && back.legend == *pick(&raw.legend, &old.legend, &new.legend)
        && back.data_labels == *pick(&raw.data_labels, &old.data_labels, &new.data_labels)
        && back.data_table == *pick(&raw.data_table, &old.data_table, &new.data_table)
        && back.style == *pick(&raw.style, &old.style, &new.style)
        && link(&back.pivot) == link(pick(&raw.pivot, &old.pivot, &new.pivot))
        && (!plot.elements().any(is_axis) || on_axes())
        && (!group(&["doughnutChart"]) || back.hole_size == (*pick(&raw.hole_size, &old.hole_size, &new.hole_size)).clamp(10, 90))
        && (!group(&["doughnutChart", "pieChart"])
            || back.first_slice_angle % 360 == *pick(&raw.first_slice_angle, &old.first_slice_angle, &new.first_slice_angle) % 360);
    if !same || back.series.len() != new.series.len() {
        return false;
    }
    // Literal values are only known to be literal: they can be spelled in several ways.
    let reference = |f: &str| if f.trim().starts_with('{') { "{".to_string() } else { chart_ref_to_file(wb, si, f.trim()) };
    let name = |n: &Option<String>| {
        n.as_deref().map(|n| if is_ref(n) || is_defined_name(wb, si, n) { chart_ref_to_file(wb, si, n) } else { literal_text(n).into_owned() })
    };
    let data = |f: &Option<String>| f.as_deref().filter(|f| !f.trim().is_empty()).map(reference);
    // Where labels stand isn't compared: the chart's new type may have no such place.
    let labels = |l: &Option<CellLabels>| {
        l.as_ref().map(|l| CellLabels { cells: reference(&l.cells), separator: String::new(), position: Default::default(), ..l.clone() })
    };
    let rgb = |c: &Option<Color>| c.as_ref().and_then(|c| c.resolve(&wb.theme));
    let trend = |a: &Trendline, b: &Trendline| {
        let plain = |t: &Trendline| Trendline { color: None, width: None, ..t.clone() };
        // Widths are whole numbers of a small unit in the file.
        plain(a) == plain(b) && rgb(&a.color) == rgb(&b.color) && (a.width.unwrap_or(-1.0) - b.width.unwrap_or(-1.0)).abs() < 0.01
    };
    let kinds = back.series_kinds();
    let from = continued(&old.series, &new.series);
    back.series.iter().zip(&new.series).enumerate().all(|(j, (b, n))| {
        let group = kinds.get(j).map_or("", |k| group_name(*k));
        // A new series has no past: it is what the model has.
        let past = from.get(j).copied().flatten().and_then(|i| Some((raw.series.get(i)?, old.series.get(i)?)));
        let (r, o) = past.unwrap_or((n, n));
        let trendlines = pick(&r.trendlines, &o.trendlines, &n.trendlines);
        // An edited format reads back as the model has it (colours as the theme resolves them).
        let format = |f: &turaexcel_model::SeriesFormat| crate::chart::format::comparable(f, &wb.theme, &reference);
        let formatted = o.format == n.format || format(&b.format) == format(&n.format);
        formatted
            && name(&b.name) == name(pick(&r.name, &o.name, &n.name))
            && data(&b.categories) == data(pick(&r.categories, &o.categories, &n.categories))
            && reference(&b.values) == reference(pick(&r.values, &o.values, &n.values))
            && rgb(&b.color) == rgb(pick(&r.color, &o.color, &n.color))
            && labels(&b.cell_labels) == labels(pick(&r.cell_labels, &o.cell_labels, &n.cell_labels))
            && (!matches!(group, "lineChart" | "scatterChart") || b.smooth == *pick(&r.smooth, &o.smooth, &n.smooth))
            && (!has_trendlines(group) || (b.trendlines.len() == trendlines.len() && b.trendlines.iter().zip(trendlines).all(|(a, b)| trend(a, b))))
    })
}

/// How the kept original of a chart is saved.
pub(crate) enum Update {
    /// As it was: neither the chart nor its cells changed.
    Same,
    Changed {
        xml: Vec<u8>,
        /// Formatting was left out that the chart's new type has no place for, or no place
        /// TuraExcel knows of.
        lost: bool,
    },
}

/// The kept chart `k`, saying what chart `ch` of sheet `si` and its cells now say. `None` when the
/// model must write the chart.
pub(crate) fn update(wb: &Workbook, si: usize, k: &PreservedChart, ch: &Chart, book: &str, budget: &mut ChartReadBudget) -> Option<Update> {
    let original = chart_tree(k)?;
    let mut root = original.clone();
    stored::follow_cells(wb, si, k, &mut root);
    // The range a chart was made from is a note of the app's own.
    let plain = |c: &Chart| Chart { source: None, by_rows: false, ..unplaced(c) };
    let (old, new) = (plain(&k.chart), plain(ch));
    let mut lost = false;
    if old != new {
        let raw = read_chart_with_budget(&from_craft_el(&root), budget)?.0;
        patch(&mut root, &old, &new, wb, si, book, &mut lost)?;
        if !says(&root, &raw, &old, &new, wb, si, budget) {
            return None;
        }
    }
    if !stored::drop_missing_sheets(wb, &mut root) {
        return None;
    }
    if root == original {
        return Some(Update::Same);
    }
    Some(Update::Changed { xml: written(&root), lost })
}

/// The kept chart `k` of a group on sheet `si`, or of a chart sheet, following its cells and sheets; `None` when the
/// part stays as it is. Nothing but the part has this chart, so it is written whatever became of
/// its cells.
pub(crate) fn follow(wb: &Workbook, si: usize, k: &PreservedChart, book: &str) -> Option<Vec<u8>> {
    let original = chart_tree(k)?;
    let mut root = original.clone();
    stored::follow_cells(wb, si, k, &mut root);
    let link = |e: &El| e.child(Local("pivotSource")).and_then(|p| p.child(Local("name"))).map(|n| strip_book(&n.text()).to_string());
    if k.chart.pivot.as_deref().map(strip_book) != link(&root).as_deref() && k.chart.pivot.is_some() {
        let names = &Names::of(&root);
        set_pivot(&mut root, k.chart.pivot.as_deref(), book, names)?;
    }
    if root == original {
        return None;
    }
    stored::drop_missing_sheets(wb, &mut root);
    Some(written(&root))
}

/// The part a chart's tree is written as.
pub(crate) fn written(root: &El) -> Vec<u8> {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    xml.push_str(&root.to_xml());
    xml.into_bytes()
}

/// Whether a save keeps the formatting the file had for chart `ch` of sheet `si`.
pub(crate) fn keeps_formatting(wb: &Workbook, si: usize, ch: &Chart) -> bool {
    let kept = wb.sheet(si).and_then(|s| s.preserved.as_deref()).and_then(|p| p.charts.iter().find(|k| k.id == ch.id));
    let Some(k) = kept.filter(|k| k.chart != unplaced(ch) || k.sources.iter().any(|s| stored::names_missing_sheet(wb, &s.formula))) else {
        return true;
    };
    matches!(update(wb, si, k, ch, "", &mut ChartReadBudget::new()), Some(Update::Same | Update::Changed { lost: false, .. }))
}
