//! Format Axis options read from and written to a chart part: minor units, display units, tick
//! marks, minor gridlines, the category axis' type and a date axis' units, and a line chart's
//! up/down bars, drop lines and high-low lines.

use std::fmt::Write as _;

use turaexcel_model::{AxisTicks, CategoryAxisType, ChartAxes, DateUnits, DisplayUnits, LineExtras, TickMark, TimeUnit};

use crate::xml::{El, num};

fn number(v: Option<&str>) -> Option<f64> {
    v.and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite() && *v > 0.0)
}

/// Tick marks of axis `a`; "none" (what TuraExcel draws by default) is kept as automatic.
fn ticks(a: &El) -> AxisTicks {
    let mark = |name: &str| a.child_val(name).and_then(TickMark::from_xml).filter(|t| *t != TickMark::None);
    AxisTicks { major: mark("majorTickMark"), minor: mark("minorTickMark") }
}

/// A value axis' display units (`c:dispUnits`) and whether its label is hidden.
fn display_units(a: &El) -> (Option<DisplayUnits>, bool) {
    let Some(d) = a.child("dispUnits") else { return (None, false) };
    let unit = d.child_val("builtInUnit").and_then(DisplayUnits::from_xml).or_else(|| number(d.child_val("custUnit")).map(DisplayUnits::Custom));
    (unit, unit.is_some() && d.child("dispUnitsLbl").is_none())
}

fn date_units(a: &El) -> DateUnits {
    let unit = |name: &str| a.child_val(name).and_then(TimeUnit::from_xml);
    let base = unit("baseTimeUnit");
    let with = |n: &str, u: &str| number(a.child_val(n)).map(|v| (v, unit(u).or(base).unwrap_or_default()));
    DateUnits { base, major: with("majorUnit", "majorTimeUnit"), minor: with("minorUnit", "minorTimeUnit") }
}

/// The options of the value axis `up`, the other axis `across` and the plot area's first line
/// group, added to `axes`.
pub(crate) fn read(mut axes: ChartAxes, plot: Option<&El>, across: Option<&El>, up: Option<&El>) -> ChartAxes {
    if let Some(a) = up.filter(|a| a.name == "valAx") {
        axes.value_minor = number(a.child_val("minorUnit"));
        (axes.display_units, axes.hide_units_label) = display_units(a);
        axes.minor_gridlines = a.child("minorGridlines").is_some();
        axes.value_ticks = ticks(a);
    }
    if let Some(a) = across {
        axes.category_ticks = ticks(a);
        match a.name.as_str() {
            "valAx" => axes.x_minor = number(a.child_val("minorUnit")),
            "dateAx" => {
                axes.category_type =
                    if a.child("auto").is_some_and(|c| c.flag("val", false)) { CategoryAxisType::Automatic } else { CategoryAxisType::Date };
                axes.date_units = date_units(a);
            }
            _ if a.child("auto").is_some_and(|c| !c.flag("val", true)) => axes.category_type = CategoryAxisType::Text,
            _ => {}
        }
    }
    if let Some(g) = plot.and_then(|p| p.child("lineChart")) {
        axes.lines = LineExtras {
            up_down_bars: g.child("upDownBars").map(|u| u.child_val("gapWidth").and_then(|v| v.trim().parse::<u16>().ok()).unwrap_or(150).min(500)),
            drop_lines: g.child("dropLines").is_some(),
            high_low_lines: g.child("hiLowLines").is_some(),
        };
    }
    axes
}

/// `c:majorTickMark` and `c:minorTickMark` of an axis.
pub(crate) fn ticks_xml(t: AxisTicks) -> String {
    format!(
        "<c:majorTickMark val=\"{}\"/><c:minorTickMark val=\"{}\"/>",
        t.major.unwrap_or(TickMark::None).xml_name(),
        t.minor.unwrap_or(TickMark::None).xml_name()
    )
}

/// What a value axis has after its major unit: `c:minorUnit` and `c:dispUnits`.
pub(crate) fn value_tail(minor: Option<f64>, units: Option<DisplayUnits>, hide_label: bool) -> String {
    let mut s = String::new();
    if let Some(m) = minor.filter(|m| m.is_finite() && *m > 0.0) {
        let _ = write!(s, "<c:minorUnit val=\"{}\"/>", num(m));
    }
    if let Some(u) = units {
        s.push_str(&units_xml(u, hide_label));
    }
    s
}

/// `c:dispUnits` for `u`.
pub(crate) fn units_xml(u: DisplayUnits, hide_label: bool) -> String {
    let unit = match u.xml_name() {
        Some(n) => format!("<c:builtInUnit val=\"{n}\"/>"),
        None => format!("<c:custUnit val=\"{}\"/>", num(u.divisor())),
    };
    let label = if hide_label { "" } else { "<c:dispUnitsLbl/>" };
    format!("<c:dispUnits>{unit}{label}</c:dispUnits>")
}

/// What a date axis has after `c:crosses`: automatic flag, label offset and its units.
pub(crate) fn date_tail(auto: bool, d: &DateUnits) -> String {
    let mut s = format!("<c:auto val=\"{}\"/><c:lblOffset val=\"100\"/>", u8::from(auto));
    if let Some(b) = d.base {
        let _ = write!(s, "<c:baseTimeUnit val=\"{}\"/>", b.xml_name());
    }
    for (tag, unit) in [("major", d.major), ("minor", d.minor)] {
        if let Some((v, u)) = unit.filter(|(v, _)| v.is_finite() && *v > 0.0) {
            let _ = write!(s, "<c:{tag}Unit val=\"{}\"/><c:{tag}TimeUnit val=\"{}\"/>", num(v), u.xml_name());
        }
    }
    s
}

/// A line group's drop lines, high-low lines and up/down bars, in the schema's order.
pub(crate) fn line_extras_xml(l: &LineExtras) -> String {
    let mut s = String::new();
    if l.drop_lines {
        s.push_str("<c:dropLines/>");
    }
    if l.high_low_lines {
        s.push_str("<c:hiLowLines/>");
    }
    if let Some(gap) = l.up_down_bars {
        let _ = write!(s, "<c:upDownBars><c:gapWidth val=\"{}\"/><c:upBars/><c:downBars/></c:upDownBars>", gap.min(500));
    }
    s
}
