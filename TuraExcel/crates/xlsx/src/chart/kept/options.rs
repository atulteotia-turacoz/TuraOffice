//! Writes changed Format Axis options (minor units, display units, tick marks, minor gridlines,
//! axis type and date units) and a line chart's up/down bars, drop lines and high-low lines into
//! a kept chart part.

use craft_xml::{El, Local};
use turaexcel_model::{AxisTicks, CategoryAxisType, ChartAxes, DateUnits, LineExtras, TickMark};

use super::tree::{AXIS, GROUP, Names, place, plot_mut, put, set_val, take};
use crate::chart::axis_options::{line_extras_xml, units_xml};

const BEFORE_CROSSES: &[&str] = &[
    "axId",
    "scaling",
    "delete",
    "axPos",
    "majorGridlines",
    "minorGridlines",
    "title",
    "numFmt",
    "majorTickMark",
    "minorTickMark",
    "tickLblPos",
    "spPr",
    "txPr",
    "crossAx",
    "crosses",
    "crossesAt",
];
const CAT_TAIL: &[&str] = &["auto", "lblAlgn", "lblOffset", "tickLblSkip", "tickMarkSkip", "noMultiLvlLbl", "extLst"];
const DATE_TAIL: &[&str] = &["auto", "lblOffset", "baseTimeUnit", "majorUnit", "majorTimeUnit", "minorUnit", "minorTimeUnit", "extLst"];

fn order(tail: &[&'static str]) -> Vec<&'static str> {
    BEFORE_CROSSES.iter().chain(tail).copied().collect()
}

fn set_number(axis: &mut El, name: &str, v: Option<f64>, order: &[&str]) {
    match v.filter(|v| v.is_finite() && *v > 0.0) {
        Some(v) => set_val(axis, name, &crate::xml::num(v), order),
        None => {
            take(axis, name);
        }
    }
}

fn set_ticks(axis: &mut El, t: AxisTicks, order: &[&str]) {
    set_val(axis, "majorTickMark", t.major.unwrap_or(TickMark::None).xml_name(), order);
    set_val(axis, "minorTickMark", t.minor.unwrap_or(TickMark::None).xml_name(), order);
}

/// The value axis' minor unit, display units, minor gridlines and tick marks.
fn set_value_axis(axis: &mut El, o: &ChartAxes, n: &ChartAxes, names: &Names) -> Option<()> {
    if o.value_minor != n.value_minor {
        set_number(axis, "minorUnit", n.value_minor, AXIS);
    }
    if (o.display_units, o.hide_units_label) != (n.display_units, n.hide_units_label) {
        match n.display_units {
            Some(u) => put(axis, names.element(&units_xml(u, n.hide_units_label))?, AXIS),
            None => {
                take(axis, "dispUnits");
            }
        }
    }
    if o.minor_gridlines != n.minor_gridlines {
        take(axis, "minorGridlines");
        if n.minor_gridlines {
            place(axis, names.element("<c:minorGridlines/>")?, AXIS);
        }
    }
    if o.value_ticks != n.value_ticks {
        set_ticks(axis, n.value_ticks, AXIS);
    }
    Some(())
}

/// Makes a category axis a date axis (or back), with its automatic flag and date units.
fn set_category_type(axis: &mut El, ty: CategoryAxisType, d: &DateUnits) {
    let date = ty == CategoryAxisType::Date || (ty == CategoryAxisType::Automatic && !d.is_auto());
    let prefix = axis.prefix().to_string();
    let local = if date { "dateAx" } else { "catAx" };
    axis.name = if prefix.is_empty() { local.to_string() } else { format!("{prefix}:{local}") };
    let tail = if date { DATE_TAIL } else { CAT_TAIL };
    let order = order(tail);
    // What the other kind of axis has and this one hasn't goes.
    for n in CAT_TAIL.iter().chain(DATE_TAIL).filter(|n| !tail.contains(n)) {
        take(axis, n);
    }
    set_val(axis, "auto", if ty == CategoryAxisType::Automatic { "1" } else { "0" }, &order);
    if !date {
        return;
    }
    for n in ["baseTimeUnit", "majorUnit", "majorTimeUnit", "minorUnit", "minorTimeUnit"] {
        take(axis, n);
    }
    if let Some(b) = d.base {
        set_val(axis, "baseTimeUnit", b.xml_name(), &order);
    }
    for (unit, time, v) in [("majorUnit", "majorTimeUnit", d.major), ("minorUnit", "minorTimeUnit", d.minor)] {
        if let Some((v, u)) = v.filter(|(v, _)| v.is_finite() && *v > 0.0) {
            set_val(axis, unit, &crate::xml::num(v), &order);
            set_val(axis, time, u.xml_name(), &order);
        }
    }
}

/// The other axis: its tick marks, a scatter's minor unit, a category axis' type and date units.
fn set_across_axis(axis: &mut El, o: &ChartAxes, n: &ChartAxes) {
    let tail = if axis.local() == "dateAx" { DATE_TAIL } else { CAT_TAIL };
    let order = if axis.local() == "valAx" { AXIS.to_vec() } else { self::order(tail) };
    if o.category_ticks != n.category_ticks {
        set_ticks(axis, n.category_ticks, &order);
    }
    if axis.local() == "valAx" {
        if o.x_minor != n.x_minor {
            set_number(axis, "minorUnit", n.x_minor, AXIS);
        }
    } else if (o.category_type, o.date_units) != (n.category_type, n.date_units) {
        set_category_type(axis, n.category_type, &n.date_units);
    }
}

/// The first line group's drop lines, high-low lines and up/down bars.
fn set_lines(root: &mut El, l: &LineExtras, names: &Names) -> Option<()> {
    let Some(group) = plot_mut(root)?.child_mut(Local("lineChart")) else { return Some(()) };
    for n in ["dropLines", "hiLowLines", "upDownBars"] {
        take(group, n);
    }
    let xml = line_extras_xml(l);
    if !xml.is_empty() {
        let wrapped = names.element(&format!("<c:x>{xml}</c:x>"))?;
        for e in wrapped.elements() {
            let mut e = e.clone();
            names.declare(&mut e);
            place(group, e, GROUP);
        }
    }
    Some(())
}

/// Writes the options that changed from `o` to `n` into the axes at `across` and `up` (places
/// among the plot area's elements) and the line group.
pub(super) fn set_options(root: &mut El, o: &ChartAxes, n: &ChartAxes, (across, up): (Option<usize>, Option<usize>), names: &Names) -> Option<()> {
    if let Some(up) = up {
        let axis = plot_mut(root)?.elements_mut().nth(up)?;
        if axis.local() == "valAx" {
            set_value_axis(axis, o, n, names)?;
        }
    }
    if let Some(across) = across {
        let axis = plot_mut(root)?.elements_mut().nth(across)?;
        set_across_axis(axis, o, n);
    }
    if o.lines != n.lines {
        set_lines(root, &n.lines, names)?;
    }
    Some(())
}

/// The options [`set_options`] writes, to compare a part read back with the model.
/// Line extras count only where there is a line group; a scatter chart has no category type and
/// only it has a horizontal minor unit.
pub(super) fn comparable(a: &ChartAxes, lines: bool, scatter: bool) -> ChartAxes {
    let mut c = ChartAxes { value: Default::default(), value_format: None, x: Default::default(), category_reverse: false, ..a.clone() };
    if !lines {
        c.lines = LineExtras::default();
    }
    if scatter {
        c.category_type = CategoryAxisType::Automatic;
        c.date_units = DateUnits::default();
    } else {
        c.x_minor = None;
    }
    c
}
