//! `chart.set`'s Format Axis options beyond bounds and scale: minor units, display units, minor
//! gridlines, tick marks, the category axis' type and date units, and a line chart's up/down
//! bars, drop lines and high-low lines.

use turaexcel_model::{AxisTicks, CategoryAxisType, Chart, ChartAxes, ChartKind, DisplayUnits, TickMark, TimeUnit};

use super::{Json, Result, bad};

const CMD: &str = "chart.set";

/// A number above 0 or automatic: `None` when not given, `Some(None)` for `null` / `"auto"`.
fn positive(p: &Json, key: &str) -> Result<Option<Option<f64>>> {
    match p.get(key) {
        None => Ok(None),
        Some(Json::Null) => Ok(Some(None)),
        Some(Json::String(t)) if t.eq_ignore_ascii_case("auto") => Ok(Some(None)),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.0)
            .map(|n| Some(Some(n)))
            .ok_or_else(|| bad(CMD, format!("`{key}` must be a number above 0 or null (automatic)"))),
    }
}

fn flag(p: &Json, key: &str) -> Result<Option<bool>> {
    p.get(key).map(|v| v.as_bool().ok_or_else(|| bad(CMD, format!("`{key}` must be true or false")))).transpose()
}

fn display_units(v: &Json) -> Result<Option<DisplayUnits>> {
    let names = ["hundreds", "thousands", "tenThousands", "hundredThousands", "millions", "tenMillions", "hundredMillions", "billions", "trillions"];
    match v {
        Json::Null => Ok(None),
        Json::String(t) if t.eq_ignore_ascii_case("none") => Ok(None),
        Json::String(t) => DisplayUnits::from_xml(names.iter().find(|n| n.eq_ignore_ascii_case(t)).copied().unwrap_or(""))
            .map(Some)
            .ok_or_else(|| bad(CMD, format!("`displayUnits` must be none, {} or a number above 0", names.join(", ")))),
        v => v
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.0)
            .map(|n| Some(DisplayUnits::Custom(n)))
            .ok_or_else(|| bad(CMD, "`displayUnits` must be a unit name or a number above 0")),
    }
}

fn tick(p: &Json, key: &str) -> Result<Option<Option<TickMark>>> {
    let Some(v) = p.get(key) else { return Ok(None) };
    let t = match v.as_str().map(str::to_ascii_lowercase).as_deref() {
        None if v.is_null() => None,
        Some("none") => None,
        Some("inside" | "in") => Some(TickMark::Inside),
        Some("outside" | "out") => Some(TickMark::Outside),
        Some("cross") => Some(TickMark::Cross),
        _ => return Err(bad(CMD, format!("`{key}` must be none, inside, outside or cross"))),
    };
    Ok(Some(t))
}

fn time_unit(v: &Json, key: &str) -> Result<Option<TimeUnit>> {
    match v {
        Json::Null => Ok(None),
        Json::String(t) if t.eq_ignore_ascii_case("auto") => Ok(None),
        Json::String(t) => {
            TimeUnit::from_xml(&t.to_ascii_lowercase()).map(Some).ok_or_else(|| bad(CMD, format!("`{key}` must be days, months or years")))
        }
        _ => Err(bad(CMD, format!("`{key}` must be days, months or years"))),
    }
}

fn set_ticks(t: &mut AxisTicks, p: &Json, [major, minor]: [&str; 2]) -> Result<()> {
    if let Some(v) = tick(p, major)? {
        t.major = v;
    }
    if let Some(v) = tick(p, minor)? {
        t.minor = v;
    }
    Ok(())
}

/// A date axis unit (`dateMajorUnit` with `dateMajorUnitScale`): the scale defaults to the base
/// unit, else days.
fn date_unit(p: &Json, key: &str, scale_key: &str, base: Option<TimeUnit>, now: Option<(f64, TimeUnit)>) -> Result<Option<(f64, TimeUnit)>> {
    let scale = p.get(scale_key).map(|v| time_unit(v, scale_key)).transpose()?.flatten();
    match positive(p, key)? {
        Some(None) => Ok(None),
        Some(Some(n)) => Ok(Some((n, scale.or(now.map(|(_, u)| u)).or(base).unwrap_or_default()))),
        None => Ok(now.map(|(n, u)| (n, scale.unwrap_or(u)))),
    }
}

/// Whether `chart` has a category axis (not a scatter, bubble, pie, doughnut or the chart types
/// laid out without one).
fn has_category_axis(chart: &Chart) -> bool {
    !matches!(
        chart.kind,
        ChartKind::Scatter
            | ChartKind::ScatterLines
            | ChartKind::Bubble
            | ChartKind::Pie
            | ChartKind::Doughnut
            | ChartKind::Radar
            | ChartKind::Treemap
            | ChartKind::Sunburst
            | ChartKind::Funnel
    )
}

/// Whether `chart` draws a series as a line on its primary axes (where Excel offers up/down bars,
/// drop lines and high-low lines).
fn has_lines(chart: &Chart) -> bool {
    chart.series_kinds().iter().zip(&chart.series).any(|(k, s)| {
        !s.secondary
            && matches!(
                k,
                ChartKind::Line | ChartKind::LineMarkers | ChartKind::LineStacked | ChartKind::LineStacked100 | ChartKind::LineStacked100Markers
            )
    }) || (chart.series.is_empty()
        && matches!(
            chart.kind,
            ChartKind::Line | ChartKind::LineMarkers | ChartKind::LineStacked | ChartKind::LineStacked100 | ChartKind::LineStacked100Markers
        ))
}

/// Applies the options of `p` to `axes` of `chart`; refused values change nothing.
pub(super) fn apply(axes: &mut ChartAxes, chart: &Chart, p: &Json) -> Result<()> {
    let mut next = axes.clone();
    if let Some(v) = positive(p, "minorUnit")? {
        next.value_minor = v;
    }
    if let Some(v) = positive(p, "xMinorUnit")? {
        next.x_minor = v;
    }
    if let Some(v) = p.get("displayUnits") {
        next.display_units = display_units(v)?;
    }
    if let Some(v) = flag(p, "showDisplayUnitsLabel")? {
        next.hide_units_label = !v;
    }
    if let Some(v) = flag(p, "minorGridlines")? {
        next.minor_gridlines = v;
    }
    set_ticks(&mut next.value_ticks, p, ["majorTickMark", "minorTickMark"])?;
    set_ticks(&mut next.category_ticks, p, ["categoryMajorTickMark", "categoryMinorTickMark"])?;
    apply_date_axis(&mut next, chart, p)?;
    apply_lines(&mut next, chart, p)?;
    *axes = next;
    Ok(())
}

fn apply_date_axis(next: &mut ChartAxes, chart: &Chart, p: &Json) -> Result<()> {
    let keys = ["categoryType", "baseUnit", "dateMajorUnit", "dateMajorUnitScale", "dateMinorUnit", "dateMinorUnitScale"];
    if !keys.iter().any(|k| p.get(*k).is_some()) {
        return Ok(());
    }
    if !has_category_axis(chart) {
        return Err(bad(CMD, "this chart has no category axis: its type and date units can't be set"));
    }
    if let Some(v) = p.get("categoryType") {
        next.category_type = match v.as_str().map(str::to_ascii_lowercase).as_deref() {
            Some("automatic" | "auto") => CategoryAxisType::Automatic,
            Some("text") => CategoryAxisType::Text,
            Some("date") => CategoryAxisType::Date,
            _ => return Err(bad(CMD, "`categoryType` must be automatic, text or date")),
        };
    }
    if let Some(v) = p.get("baseUnit") {
        next.date_units.base = time_unit(v, "baseUnit")?;
    }
    let base = next.date_units.base;
    next.date_units.major = date_unit(p, "dateMajorUnit", "dateMajorUnitScale", base, next.date_units.major)?;
    next.date_units.minor = date_unit(p, "dateMinorUnit", "dateMinorUnitScale", base, next.date_units.minor)?;
    // A text axis has no date units (a file keeps them only on a date axis).
    if next.category_type == CategoryAxisType::Text {
        next.date_units = Default::default();
    }
    Ok(())
}

fn apply_lines(next: &mut ChartAxes, chart: &Chart, p: &Json) -> Result<()> {
    let keys = ["upDownBars", "dropLines", "highLowLines"];
    if !keys.iter().any(|k| p.get(*k).is_some()) {
        return Ok(());
    }
    if !has_lines(chart) {
        return Err(bad(CMD, "up/down bars, drop lines and high-low lines are for line charts"));
    }
    match p.get("upDownBars") {
        None => {}
        Some(Json::Bool(false) | Json::Null) => next.lines.up_down_bars = None,
        Some(Json::Bool(true)) => next.lines.up_down_bars = Some(next.lines.up_down_bars.unwrap_or(150)),
        Some(v) => match v.as_u64().filter(|g| *g <= 500) {
            Some(g) => next.lines.up_down_bars = Some(g as u16),
            None => return Err(bad(CMD, "`upDownBars` must be true, false or a gap width from 0 to 500")),
        },
    }
    if let Some(v) = flag(p, "dropLines")? {
        next.lines.drop_lines = v;
    }
    if let Some(v) = flag(p, "highLowLines")? {
        next.lines.high_low_lines = v;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use turaexcel_model::{AxisTicks, CategoryAxisType, Chart, DateUnits, DisplayUnits, LineExtras, TickMark, TimeUnit};

    use crate::Session;

    fn chart(s: &Session) -> Chart {
        s.active().unwrap().wb.active().unwrap().charts[0].clone()
    }

    fn part(bytes: &[u8]) -> String {
        use std::io::Read as _;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
        let mut xml = String::new();
        zip.by_name("xl/charts/chart1.xml").unwrap().read_to_string(&mut xml).unwrap();
        xml
    }

    fn session() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["Day", "Open", "Close"], [45658, 10, 20], [45659, 30, 15], [45662, 20, 25]]}))
            .unwrap();
        s.execute("insert.chart", json!({"range": "A1:C4", "type": "line"})).unwrap();
        s
    }

    /// Format Axis: display units, minor unit, minor gridlines, tick marks, a date axis' units, and
    /// a line chart's up/down bars, drop lines and high-low lines, saved as Excel writes them
    /// (`c:dispUnits`, `c:minorUnit`, `c:minorGridlines`, `c:majorTickMark`, `c:dateAx`,
    /// `c:upDownBars`, `c:dropLines`, `c:hiLowLines`) and read back.
    #[test]
    fn display_units_minor_units_ticks_date_axis_and_line_extras() {
        let mut s = session();
        let opts = json!({
            "displayUnits": "thousands", "minorUnit": 2.5, "minorGridlines": true, "majorTickMark": "outside", "minorTickMark": "inside",
            "categoryMajorTickMark": "cross", "categoryType": "date", "baseUnit": "days", "dateMajorUnit": 1, "dateMajorUnitScale": "months",
            "upDownBars": 120, "dropLines": true, "highLowLines": true
        });
        s.execute("chart.set", opts).unwrap();
        let axes = chart(&s).axes;
        assert_eq!(axes.display_units, Some(DisplayUnits::Thousands));
        assert_eq!(axes.value_minor, Some(2.5));
        assert!(axes.minor_gridlines && !axes.hide_units_label);
        assert_eq!(axes.value_ticks, AxisTicks { major: Some(TickMark::Outside), minor: Some(TickMark::Inside) });
        assert_eq!(axes.category_ticks.major, Some(TickMark::Cross));
        assert_eq!(axes.category_type, CategoryAxisType::Date);
        assert_eq!(axes.date_units, DateUnits { base: Some(TimeUnit::Days), major: Some((1.0, TimeUnit::Months)), minor: None });
        assert_eq!(axes.lines, LineExtras { up_down_bars: Some(120), drop_lines: true, high_low_lines: true });
        let before = s.active().unwrap().wb.clone();
        for bad in [
            json!({"displayUnits": "lakhs"}),
            json!({"minorUnit": 0}),
            json!({"majorTickMark": "up"}),
            json!({"categoryType": "number"}),
            json!({"baseUnit": "weeks"}),
            json!({"upDownBars": 900}),
            json!({"dropLines": "yes"}),
        ] {
            assert!(s.execute("chart.set", bad.clone()).is_err(), "{bad}");
            assert_eq!(s.active().unwrap().wb, before, "{bad}");
        }
        let bytes = turaexcel_xlsx::write_xlsx(&s.active().unwrap().wb).unwrap();
        let xml = part(&bytes);
        for piece in [
            "<c:dispUnits><c:builtInUnit val=\"thousands\"/><c:dispUnitsLbl/></c:dispUnits>",
            "<c:minorUnit val=\"2.5\"/>",
            "<c:minorGridlines/>",
            "<c:majorTickMark val=\"out\"/><c:minorTickMark val=\"in\"/>",
            "<c:majorTickMark val=\"cross\"/>",
            "<c:dateAx>",
            "<c:auto val=\"0\"/><c:lblOffset val=\"100\"/><c:baseTimeUnit val=\"days\"/><c:majorUnit val=\"1\"/><c:majorTimeUnit val=\"months\"/>",
            "<c:dropLines/><c:hiLowLines/><c:upDownBars><c:gapWidth val=\"120\"/><c:upBars/><c:downBars/></c:upDownBars><c:marker",
        ] {
            assert!(xml.contains(piece), "{piece} in {xml}");
        }
        let (reopened, _) = turaexcel_xlsx::read_xlsx(&bytes).unwrap();
        assert_eq!(reopened.active().unwrap().charts[0].axes, axes);

        // Opened again (the chart keeps its file XML) and edited: the edit is written into it.
        let mut s2 = Session::new();
        s2.execute("file.open", json!({"name": "axes.xlsx", "base64": crate::io::base64_encode(&bytes)})).unwrap();
        s2.execute(
            "chart.set",
            json!({"displayUnits": 250, "showDisplayUnitsLabel": false, "minorUnit": null, "minorGridlines": false, "categoryType": "text", "upDownBars": false, "dropLines": false}),
        )
        .unwrap();
        let expected = chart(&s2).axes;
        // The edit fits the file's own chart XML: nothing of its formatting is lost.
        assert!(turaexcel_xlsx::charts_losing_formatting(&s2.active().unwrap().wb).is_empty());
        let bytes = turaexcel_xlsx::write_xlsx(&s2.active().unwrap().wb).unwrap();
        let xml = part(&bytes);
        assert!(xml.contains("<c:dispUnits><c:custUnit val=\"250\"/></c:dispUnits>"), "{xml}");
        assert!(!xml.contains("minorGridlines") && !xml.contains("<c:minorUnit") && !xml.contains("dateAx") && !xml.contains("upDownBars"), "{xml}");
        assert!(xml.contains("<c:auto val=\"0\"/>") && xml.contains("<c:hiLowLines/>"), "{xml}");
        let (reopened, _) = turaexcel_xlsx::read_xlsx(&bytes).unwrap();
        assert_eq!(reopened.active().unwrap().charts[0].axes, expected);
    }

    /// Up/down bars and the like are for line charts, and a date axis needs a category axis.
    #[test]
    fn options_a_chart_type_has_no_place_for_are_refused() {
        let mut s = session();
        s.execute("chart.set", json!({"type": "column"})).unwrap();
        assert!(s.execute("chart.set", json!({"upDownBars": true})).is_err());
        s.execute("chart.set", json!({"type": "scatter"})).unwrap();
        assert!(s.execute("chart.set", json!({"categoryType": "date"})).is_err());
        assert!(s.execute("chart.set", json!({"xMinorUnit": 0.5, "displayUnits": "millions"})).is_ok());
        assert_eq!(chart(&s).axes.x_minor, Some(0.5));
    }
}
