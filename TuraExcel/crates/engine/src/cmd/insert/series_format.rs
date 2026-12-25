//! Format Data Series and Format Data Point: a series' (or one point's) fill, line, markers, data
//! label options and error bars (`chart.formatSeries`), and the Format Axis options of `chart.set`
//! beyond bounds and units: logarithmic scale, reverse order and where the axes cross.

use turaexcel_model::{
    AxisCross, ChartAxes, ChartKind, ChartShapeFormat, Color, DataLabelOptions, ErrorBarDirection, ErrorBarKind, ErrorBarSides, ErrorBars,
    LabelPosition, LineDash, MarkerFormat, MarkerSymbol, PointFormat,
};

use super::{Json, Result, Session, bad, edit, json};
use crate::cmd::format::color_param;

const CMD: &str = "chart.formatSeries";

fn err(msg: impl Into<String>) -> crate::EngineError {
    bad(CMD, msg.into())
}

fn boolean(p: &Json, key: &str) -> Result<Option<bool>> {
    match p.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v.as_bool().map(Some).ok_or_else(|| err(format!("`{key}` must be true or false"))),
    }
}

/// A colour setting: `None` when not given, `Some(None)` for automatic.
fn colour(p: &Json, key: &str) -> Result<Option<Option<Color>>> {
    match p.get(key) {
        None => Ok(None),
        Some(Json::Null) => Ok(Some(None)),
        Some(v) => match color_param(Some(v)) {
            Some(Color::Auto) => Ok(Some(None)),
            Some(c) => Ok(Some(Some(c))),
            None => Err(err(format!("`{key}` must be a colour (#RRGGBB, a theme colour or auto)"))),
        },
    }
}

fn dash(name: &str) -> Option<LineDash> {
    Some(match name {
        "solid" => LineDash::Solid,
        "dot" | "roundDot" => LineDash::SysDot,
        "squareDot" => LineDash::SysDash,
        "dash" => LineDash::Dash,
        "dashDot" => LineDash::DashDot,
        "longDash" => LineDash::LgDash,
        "longDashDot" => LineDash::LgDashDot,
        "longDashDotDot" => LineDash::LgDashDotDot,
        _ => return None,
    })
}

fn position(name: &str) -> Option<LabelPosition> {
    Some(match name {
        "auto" => LabelPosition::Auto,
        "above" => LabelPosition::Above,
        "below" => LabelPosition::Below,
        "left" => LabelPosition::Left,
        "right" => LabelPosition::Right,
        "center" => LabelPosition::Center,
        "insideEnd" => LabelPosition::InsideEnd,
        "insideBase" => LabelPosition::InsideBase,
        "outsideEnd" => LabelPosition::OutsideEnd,
        "bestFit" => LabelPosition::BestFit,
        _ => return None,
    })
}

/// Applies the fill and line settings of `p` to `shape` (`fill` only for points: a series' fill
/// is its colour).
fn apply_shape(shape: &mut ChartShapeFormat, p: &Json, point: bool) -> Result<()> {
    if point && let Some(c) = colour(p, "fill")? {
        shape.fill = c;
    }
    if let Some(v) = boolean(p, "noFill")? {
        shape.no_fill = v;
    }
    if let Some(c) = colour(p, "line")? {
        shape.line = c;
    }
    if let Some(v) = boolean(p, "noLine")? {
        shape.no_line = v;
    }
    match p.get("lineWidth") {
        None => {}
        Some(Json::Null) => shape.line_width = None,
        Some(v) => match v.as_f64().filter(|w| w.is_finite() && (0.0..=1584.0).contains(w)) {
            Some(w) => shape.line_width = Some(w as f32),
            None => return Err(err("`lineWidth` must be a width in points from 0 to 1584, or null")),
        },
    }
    match p.get("dash") {
        None => {}
        Some(Json::Null) => shape.line_dash = None,
        Some(v) => {
            shape.line_dash = Some(
                v.as_str()
                    .and_then(dash)
                    .ok_or_else(|| err("`dash` must be solid, roundDot, squareDot, dash, dashDot, longDash, longDashDot or longDashDotDot"))?,
            )
        }
    }
    Ok(())
}

/// Applies the marker settings of `p` to `marker` (`None` = automatic markers).
fn apply_marker(marker: &mut Option<MarkerFormat>, p: &Json) -> Result<()> {
    let keys = ["marker", "markerSize", "markerFill", "markerLine"];
    if !keys.iter().any(|k| p.get(k).is_some()) {
        return Ok(());
    }
    if p.get("marker").is_some_and(Json::is_null) {
        *marker = None;
        return Ok(());
    }
    let mut m = marker.clone().unwrap_or_default();
    if let Some(v) = p.get("marker") {
        m.symbol = v
            .as_str()
            .and_then(MarkerSymbol::parse)
            .ok_or_else(|| err("`marker` must be auto, none, circle, square, diamond, triangle, x, star, dash, dot or plus"))?;
    }
    match p.get("markerSize") {
        None => {}
        Some(Json::Null) => m.size = None,
        Some(v) => match v.as_u64().filter(|s| (2..=72).contains(s)) {
            Some(s) => m.size = Some(s as u8),
            None => return Err(err("`markerSize` must be a size in points from 2 to 72")),
        },
    }
    if let Some(c) = colour(p, "markerFill")? {
        m.fill = c;
    }
    if let Some(c) = colour(p, "markerLine")? {
        m.line = c;
    }
    *marker = (m != MarkerFormat::default()).then_some(m);
    Ok(())
}

fn labels(v: &Json) -> Result<Option<DataLabelOptions>> {
    match v {
        Json::Null | Json::Bool(false) => return Ok(None),
        Json::Bool(true) => return Ok(Some(DataLabelOptions::default())),
        Json::Object(_) => {}
        _ => return Err(err("`labels` must be an object, true, false or null")),
    }
    let mut l = DataLabelOptions::default();
    for (key, field) in
        [("value", &mut l.value), ("category", &mut l.category), ("seriesName", &mut l.series_name), ("percentage", &mut l.percentage)]
    {
        if let Some(b) = boolean(v, key)? {
            *field = b;
        }
    }
    if let Some(p) = v.get("position") {
        l.position = p
            .as_str()
            .and_then(position)
            .ok_or_else(|| err("`labels.position` must be auto, above, below, left, right, center, insideEnd, insideBase, outsideEnd or bestFit"))?;
    }
    match v.get("numberFormat") {
        None | Some(Json::Null) => {}
        Some(Json::String(code)) if code.trim().is_empty() => {}
        Some(Json::String(code)) => l.number_format = Some(code.clone()),
        Some(_) => return Err(err("`labels.numberFormat` must be a number format code")),
    }
    match v.get("separator") {
        None | Some(Json::Null) => {}
        Some(Json::String(t)) => l.separator = Some(t.clone()),
        Some(_) => return Err(err("`labels.separator` must be text")),
    }
    if !(l.value || l.category || l.series_name || l.percentage) {
        return Err(err("data labels need at least one of value, category, seriesName and percentage"));
    }
    Ok(Some(l))
}

fn error_bars(v: &Json) -> Result<ErrorBars> {
    let mut e = ErrorBars { value: 5.0, kind: ErrorBarKind::Percentage, ..Default::default() };
    if let Some(d) = v.get("direction") {
        e.direction = match d.as_str() {
            Some("y") => ErrorBarDirection::Y,
            Some("x") => ErrorBarDirection::X,
            _ => return Err(err("`errorBars.direction` must be y or x")),
        };
    }
    if let Some(s) = v.get("sides") {
        e.sides = match s.as_str() {
            Some("both") => ErrorBarSides::Both,
            Some("plus") => ErrorBarSides::Plus,
            Some("minus") => ErrorBarSides::Minus,
            _ => return Err(err("`errorBars.sides` must be both, plus or minus")),
        };
    }
    if let Some(k) = v.get("kind") {
        (e.kind, e.value) = match k.as_str() {
            Some("fixed") => (ErrorBarKind::Fixed, 1.0),
            Some("percentage") => (ErrorBarKind::Percentage, 5.0),
            Some("stdDev") => (ErrorBarKind::StdDev, 1.0),
            Some("stdErr") => (ErrorBarKind::StdErr, 0.0),
            Some("custom") => (ErrorBarKind::Custom, 0.0),
            _ => return Err(err("`errorBars.kind` must be fixed, percentage, stdDev, stdErr or custom")),
        };
    }
    if let Some(n) = v.get("value") {
        e.value = n.as_f64().filter(|n| n.is_finite() && *n >= 0.0).ok_or_else(|| err("`errorBars.value` must be a number of 0 or more"))?;
    }
    for (key, side) in [("plus", &mut e.plus), ("minus", &mut e.minus)] {
        match v.get(key) {
            None | Some(Json::Null) => {}
            Some(Json::String(t)) if !t.trim().is_empty() => *side = Some(t.trim().trim_start_matches('=').to_string()),
            Some(_) => return Err(err(format!("`errorBars.{key}` must be a reference or a list such as {{1,2,3}}"))),
        }
    }
    if e.kind == ErrorBarKind::Custom && e.plus.is_none() && e.minus.is_none() {
        return Err(err("custom error bars need `plus` or `minus` amounts"));
    }
    if let Some(cap) = boolean(v, "endCap")? {
        e.no_end_cap = !cap;
    }
    if let Some(c) = colour(v, "color")? {
        e.line = c;
    }
    Ok(e)
}

/// `chart.formatSeries`: formats series `series` of a chart, or one of its points with `point`.
pub(super) fn format_series(s: &mut Session, p: &Json) -> Result<Json> {
    let (si, ci) = super::chart::find_chart(s, p)?;
    let index = p.get("series").and_then(Json::as_u64).ok_or_else(|| err("missing `series` (its number, from 0)"))? as usize;
    let point = match p.get("point") {
        None | Some(Json::Null) => None,
        Some(v) => Some(v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| err("`point` must be a point number, from 0"))?),
    };
    let chart = s.doc()?.wb.sheet(si).and_then(|sh| sh.charts.get(ci)).ok_or_else(|| err("no such chart"))?;
    let mut series = chart.series.get(index).cloned().ok_or_else(|| err(format!("the chart has no series {index}")))?;
    let line_like = matches!(
        chart.series_kind(index),
        ChartKind::Line
            | ChartKind::LineMarkers
            | ChartKind::LineStacked
            | ChartKind::LineStacked100
            | ChartKind::LineStacked100Markers
            | ChartKind::ScatterLines
            | ChartKind::Radar
    );
    let f = &mut series.format;
    match point {
        Some(i) => {
            if p.get("clear").and_then(Json::as_bool) == Some(true) {
                f.points.retain(|x| x.index != i);
            } else {
                let mut pf = f.point(i).cloned().unwrap_or(PointFormat { index: i, ..Default::default() });
                apply_shape(&mut pf.shape, p, true)?;
                apply_marker(&mut pf.marker, p)?;
                f.points.retain(|x| x.index != i);
                if !(pf.shape.is_default() && pf.marker.is_none()) {
                    f.points.push(pf);
                    f.points.sort_by_key(|x| x.index);
                }
            }
        }
        None => {
            if p.get("clear").and_then(Json::as_bool) == Some(true) {
                *f = Default::default();
            }
            apply_shape(&mut f.shape, p, false)?;
            apply_marker(&mut f.marker, p)?;
            if let Some(c) = colour(p, "fill")? {
                series.color = c;
            }
            // A line's colour is the series' colour.
            if line_like && let Some(c) = series.format.shape.line.take() {
                series.color = Some(c);
            }
            let f = &mut series.format;
            if let Some(v) = p.get("labels") {
                f.labels = labels(v)?;
            }
            match p.get("errorBars") {
                None => {}
                Some(Json::Null | Json::Bool(false)) => f.error_bars.clear(),
                Some(v @ Json::Object(_)) => {
                    let e = error_bars(v)?;
                    f.error_bars.retain(|x| x.direction != e.direction);
                    f.error_bars.push(e);
                }
                Some(_) => return Err(err("`errorBars` must be an object, false or null")),
            }
            if let Some(d) = p.get("removeErrorBars").and_then(Json::as_str) {
                let dir = if d == "x" { ErrorBarDirection::X } else { ErrorBarDirection::Y };
                f.error_bars.retain(|x| x.direction != dir);
            }
        }
    }
    edit(s, |cx| {
        let sh = cx.sheet_mut(si)?;
        if let Some(slot) = sh.charts.get_mut(ci).and_then(|c| c.series.get_mut(index)) {
            *slot = series.clone();
        }
        Ok(json!({"series": index}))
    })
}

/// A crossing setting: `None` when not given, `Some(None)` for automatic.
fn crossing(p: &Json, key: &str) -> Result<Option<Option<AxisCross>>> {
    match p.get(key) {
        None => Ok(None),
        Some(Json::Null) => Ok(Some(None)),
        Some(Json::String(t)) if t.eq_ignore_ascii_case("auto") => Ok(Some(None)),
        Some(Json::String(t)) if t.eq_ignore_ascii_case("max") => Ok(Some(Some(AxisCross::Max))),
        Some(v) => match v.as_f64().filter(|n| n.is_finite()) {
            Some(n) => Ok(Some(Some(AxisCross::At(n)))),
            None => Err(bad("chart.set", format!("`{key}` must be auto, max or a number"))),
        },
    }
}

/// The Format Axis options of `chart.set` other than bounds, unit and number format.
pub(super) fn apply_axis_options(axes: &mut ChartAxes, p: &Json) -> Result<()> {
    let flag = |key: &str| -> Result<Option<bool>> {
        match p.get(key) {
            None => Ok(None),
            Some(v) => v.as_bool().map(Some).ok_or_else(|| bad("chart.set", format!("`{key}` must be true or false"))),
        }
    };
    for (key, scale) in [("logBase", &mut axes.value), ("xLogBase", &mut axes.x)] {
        match p.get(key) {
            None => {}
            Some(Json::Null | Json::Bool(false)) => scale.log_base = None,
            Some(v) => match v.as_f64().filter(|b| (2.0..=1000.0).contains(b)) {
                Some(b) => scale.log_base = Some(b),
                None => return Err(bad("chart.set", format!("`{key}` must be a base from 2 to 1000, or null"))),
            },
        }
        if scale.log_base.is_some() && scale.min.zip(scale.max).is_some_and(|(lo, _)| lo <= 0.0) {
            return Err(bad("chart.set", "a logarithmic axis needs bounds above 0"));
        }
    }
    if let Some(v) = flag("axisReverse")? {
        axes.value.reverse = v;
    }
    if let Some(v) = flag("xAxisReverse")? {
        axes.x.reverse = v;
    }
    if let Some(v) = flag("categoryReverse")? {
        axes.category_reverse = v;
    }
    if let Some(v) = crossing(p, "horizontalAxisCrosses")? {
        axes.value.cross = v;
    }
    if let Some(v) = crossing(p, "verticalAxisCrosses")? {
        axes.x.cross = v;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use turaexcel_model::{AxisCross, Color, ErrorBarDirection, ErrorBarKind, LabelPosition, LineDash, MarkerSymbol};

    use crate::Session;

    fn session(kind: &str) -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["Month", "Leads", "Err"], ["Jan", 40, 2], ["Feb", 55, 3], ["Mar", 70, 4]]}))
            .unwrap();
        s.execute("insert.chart", json!({"range": "A1:B4", "type": kind})).unwrap();
        s
    }

    fn chart(s: &Session) -> turaexcel_model::Chart {
        s.active().unwrap().wb.active().unwrap().charts[0].clone()
    }

    #[test]
    fn format_data_series_sets_lines_markers_labels_and_error_bars() {
        let mut s = session("line");
        s.execute(
            "chart.formatSeries",
            json!({"series": 0, "line": "#00B050", "lineWidth": 3, "dash": "longDash", "marker": "diamond", "markerSize": 9, "markerFill": "#FFC000",
                   "labels": {"value": true, "category": true, "position": "above", "numberFormat": "0.0"},
                   "errorBars": {"kind": "custom", "plus": "=Sheet1!$C$2:$C$4", "minus": "{1}", "endCap": false}}),
        )
        .unwrap();
        let c = chart(&s);
        let sr = &c.series[0];
        // A line's colour is the series' colour.
        assert_eq!((sr.color, sr.format.shape.line), (Some(Color::Rgb(0x00_B050)), None));
        assert_eq!((sr.format.shape.line_width, sr.format.shape.line_dash), (Some(3.0), Some(LineDash::LgDash)));
        let m = sr.format.marker.as_ref().unwrap();
        assert_eq!((m.symbol, m.size, m.fill), (MarkerSymbol::Diamond, Some(9), Some(Color::Rgb(0xFF_C000))));
        let l = sr.format.labels.as_ref().unwrap();
        assert!(l.value && l.category && !l.series_name && l.position == LabelPosition::Above && l.number_format.as_deref() == Some("0.0"));
        let e = &sr.format.error_bars[0];
        assert_eq!(
            (e.kind, e.plus.as_deref(), e.minus.as_deref(), e.no_end_cap),
            (ErrorBarKind::Custom, Some("Sheet1!$C$2:$C$4"), Some("{1}"), true)
        );
        // Saved and reopened as it was.
        let bytes = turaexcel_xlsx::write_xlsx(&s.active().unwrap().wb).unwrap();
        let (back, _) = turaexcel_xlsx::read_xlsx(&bytes).unwrap();
        assert_eq!(back.active().unwrap().charts[0].series[0].format, sr.format);
        // One point formatted apart, then cleared; error bars removed; undo brings them back.
        s.execute("chart.formatSeries", json!({"series": 0, "point": 1, "marker": "square", "markerFill": "#C00000"})).unwrap();
        assert_eq!(chart(&s).series[0].format.points[0].marker.as_ref().map(|m| m.symbol), Some(MarkerSymbol::Square));
        s.execute("chart.formatSeries", json!({"series": 0, "point": 1, "clear": true})).unwrap();
        assert!(chart(&s).series[0].format.points.is_empty());
        s.execute("chart.formatSeries", json!({"series": 0, "errorBars": false})).unwrap();
        assert!(chart(&s).series[0].format.error_bars.is_empty());
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(chart(&s).series[0].format.error_bars.len(), 1);
    }

    #[test]
    fn refused_series_formats_change_nothing() {
        let mut s = session("column");
        let before = s.active().unwrap().wb.clone();
        for bad in [
            json!({}),
            json!({"series": 3}),
            json!({"series": 0, "dash": "wavy"}),
            json!({"series": 0, "markerSize": 100}),
            json!({"series": 0, "lineWidth": -1}),
            json!({"series": 0, "labels": {"value": false}}),
            json!({"series": 0, "labels": {"position": "inside"}}),
            json!({"series": 0, "errorBars": {"kind": "custom"}}),
            json!({"series": 0, "errorBars": {"kind": "fixed", "value": -1}}),
            json!({"series": 0, "line": "teal-ish"}),
        ] {
            assert!(s.execute("chart.formatSeries", bad.clone()).is_err(), "{bad}");
            assert_eq!(s.active().unwrap().wb, before, "{bad}");
        }
        // A column's outline is its own; its fill is the series' colour; a point gets its own fill.
        s.execute("chart.formatSeries", json!({"series": 0, "line": "#203864", "fill": "#4472C4", "errorBars": {"kind": "stdDev", "value": 2}}))
            .unwrap();
        s.execute("chart.formatSeries", json!({"series": 0, "point": 2, "fill": "#C00000"})).unwrap();
        let c = chart(&s);
        assert_eq!((c.series[0].color, c.series[0].format.shape.line), (Some(Color::Rgb(0x44_72C4)), Some(Color::Rgb(0x20_3864))));
        assert_eq!(c.series[0].format.points[0].shape.fill, Some(Color::Rgb(0xC0_0000)));
        assert_eq!((c.series[0].format.error_bars[0].kind, c.series[0].format.error_bars[0].value), (ErrorBarKind::StdDev, 2.0));
        assert_eq!(c.series[0].format.error_bars[0].direction, ErrorBarDirection::Y);
    }

    #[test]
    fn format_axis_scale_order_and_crossing() {
        let mut s = session("column");
        s.execute("chart.set", json!({"logBase": 10, "axisReverse": true, "categoryReverse": true, "horizontalAxisCrosses": 20})).unwrap();
        let a = chart(&s).axes;
        assert_eq!((a.value.log_base, a.value.reverse, a.category_reverse, a.value.cross), (Some(10.0), true, true, Some(AxisCross::At(20.0))));
        let bytes = turaexcel_xlsx::write_xlsx(&s.active().unwrap().wb).unwrap();
        let (back, _) = turaexcel_xlsx::read_xlsx(&bytes).unwrap();
        assert_eq!(back.active().unwrap().charts[0].axes, a);
        s.execute("chart.set", json!({"horizontalAxisCrosses": "max"})).unwrap();
        assert_eq!(chart(&s).axes.value.cross, Some(AxisCross::Max));
        let before = s.active().unwrap().wb.clone();
        for bad in [json!({"logBase": 1}), json!({"logBase": 5000}), json!({"axisReverse": "yes"}), json!({"horizontalAxisCrosses": "middle"})] {
            assert!(s.execute("chart.set", bad.clone()).is_err(), "{bad}");
            assert_eq!(s.active().unwrap().wb, before, "{bad}");
        }
        // A logarithmic axis can't start at zero or below.
        assert!(s.execute("chart.set", json!({"axisMin": 0, "axisMax": 100})).is_err());
        s.execute("chart.set", json!({"logBase": null, "axisReverse": false, "categoryReverse": false, "horizontalAxisCrosses": "auto"})).unwrap();
        assert!(chart(&s).axes.is_auto());
    }
}
