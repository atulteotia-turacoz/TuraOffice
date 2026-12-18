//! Chart Design commands beyond the type: the data sheet cell by cell (Edit Data's grid, for the
//! CLI and MCP as much as the dialog) and the elements of Add Chart Element.

use turappt_model::chart::{ChartType, DataTable, Trendline, TrendlineType};
use turappt_model::chart_data::SheetError;

use super::{Chart, Result, Session, ShapeKind, Value, bad, bool_param, edit_shapes, json, str_param, usize_param};
use crate::cmd::targets;

fn with_chart(s: &mut Session, p: &Value, cmd: &str, f: impl Fn(&mut Chart) -> Result<()>) -> Result<Value> {
    edit_shapes(s, p, cmd, |sh| match &mut sh.kind {
        ShapeKind::Chart(c) => {
            f(c)?;
            // The part read from the file no longer says what the chart shows.
            c.raw = None;
            Ok(())
        }
        _ => Err(bad(cmd, "not a chart")),
    })
}

fn sheet_error(cmd: &str, e: SheetError) -> crate::EngineError {
    bad(cmd, e.to_string())
}

/// The text a cell param holds: a string, a number, or null for a blank cell.
fn cell_text(p: &Value, cmd: &str) -> Result<String> {
    match p.get("value") {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(t)) => Ok(t.clone()),
        Some(Value::Number(n)) => Ok(n.to_string()),
        Some(v) => Err(bad(cmd, format!("`value` is a string, a number or null, not {v}"))),
    }
}

/// `chart.sheet`: the chart's data as Edit Data shows it.
pub(super) fn chart_sheet(s: &mut Session, p: &Value) -> Result<Value> {
    let ids = targets(s, p)?;
    let doc = s.doc()?;
    let chart = ids
        .iter()
        .find_map(|id| match doc.shape(*id).map(|sh| &sh.kind) {
            Some(ShapeKind::Chart(c)) => Some(c),
            _ => None,
        })
        .ok_or_else(|| bad("chart.sheet", "select a chart"))?;
    Ok(json!({"rows": chart.sheet(), "xValues": chart.sheet_has_x_values()}))
}

/// `chart.cell`: one cell of the sheet; row 0 names the series, column 0 the categories.
pub(super) fn chart_cell(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "chart.cell";
    let row = usize_param(p, "row").ok_or_else(|| bad(CMD, "`row` is required: 0 for the series names, 1… for the categories"))?;
    let column = usize_param(p, "column").ok_or_else(|| bad(CMD, "`column` is required: 0 for the categories, 1… for the series"))?;
    let text = cell_text(p, CMD)?;
    with_chart(s, p, CMD, |c| c.set_cell(row, column, &text).map_err(|e| sheet_error(CMD, e)))
}

/// `chart.insertCategory`: an empty row before `at` (else at the end).
pub(super) fn chart_insert_category(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "chart.insertCategory";
    let at = usize_param(p, "at").unwrap_or(usize::MAX);
    let name = str_param(p, "name").unwrap_or("").to_string();
    with_chart(s, p, CMD, |c| c.insert_category(at, &name).map(|_| ()).ok_or_else(|| bad(CMD, "the chart has the most rows it can")))
}

/// `chart.deleteCategory`: removes row `at` with its values.
pub(super) fn chart_delete_category(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "chart.deleteCategory";
    let at = usize_param(p, "at").ok_or_else(|| bad(CMD, "`at` is required"))?;
    with_chart(s, p, CMD, |c| c.remove_category(at).map_err(|e| sheet_error(CMD, e)))
}

/// `chart.insertSeries`: an empty series before `at` (else at the end).
pub(super) fn chart_insert_series(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "chart.insertSeries";
    let at = usize_param(p, "at").unwrap_or(usize::MAX);
    let name = str_param(p, "name").map(String::from);
    with_chart(s, p, CMD, |c| {
        let name = name.clone().unwrap_or_else(|| format!("Series {}", c.series.len() + 1));
        c.insert_series(at, &name).map(|_| ()).ok_or_else(|| bad(CMD, "the chart has the most series it can"))
    })
}

/// `chart.deleteSeries`: removes series `at`.
pub(super) fn chart_delete_series(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "chart.deleteSeries";
    let at = usize_param(p, "at").ok_or_else(|| bad(CMD, "`at` is required"))?;
    with_chart(s, p, CMD, |c| c.remove_series(at).map_err(|e| sheet_error(CMD, e)))
}

/// A trendline by its Add Chart Element name; `Some(None)` removes trendlines.
fn trendline_named(name: &str) -> Option<Option<Trendline>> {
    let line = |kind: TrendlineType| Trendline {
        kind,
        period: (kind == TrendlineType::MovingAvg).then_some(2),
        order: (kind == TrendlineType::Poly).then_some(2),
        ..Default::default()
    };
    Some(Some(match name.to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
        "none" => return Some(None),
        "linear" => line(TrendlineType::Linear),
        // Two periods on past the data, as PowerPoint's Linear Forecast.
        "linearforecast" => Trendline { forward: Some(2.0), ..line(TrendlineType::Linear) },
        "exp" | "exponential" => line(TrendlineType::Exp),
        "log" | "logarithmic" => line(TrendlineType::Log),
        "poly" | "polynomial" => line(TrendlineType::Poly),
        "power" => line(TrendlineType::Power),
        "movingavg" | "movingaverage" => line(TrendlineType::MovingAvg),
        _ => return None,
    }))
}

/// Whether series of this type can carry a trendline (PowerPoint offers none on stacked, pie,
/// doughnut, radar, stock or the Office 2016 types).
fn takes_trendline(k: ChartType) -> bool {
    matches!(
        k,
        ChartType::Column | ChartType::Bar | ChartType::Line | ChartType::LineMarkers | ChartType::Area | ChartType::Scatter | ChartType::Bubble
    )
}

/// The Add Chart Element keys of `chart.options`, applied to one chart.
pub(super) struct Elements {
    category_axis: Option<bool>,
    value_axis: Option<bool>,
    category_title: Option<Option<String>>,
    value_title: Option<Option<String>>,
    data_table: Option<Option<DataTable>>,
    minor_gridlines: Option<bool>,
    legend_overlay: Option<bool>,
    trendline: Option<Option<Trendline>>,
    series: Option<usize>,
}

/// An optional text key: absent is `None`, null or `""` clears, a string sets.
fn title_param(p: &Value, key: &str, cmd: &str) -> Result<Option<Option<String>>> {
    match p.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(t)) if t.is_empty() => Ok(Some(None)),
        Some(Value::String(t)) => Ok(Some(Some(t.clone()))),
        Some(Value::Bool(true)) => Ok(Some(Some("Axis Title".into()))),
        Some(Value::Bool(false)) => Ok(Some(None)),
        Some(v) => Err(bad(cmd, format!("`{key}` is a title, true, false or null, not {v}"))),
    }
}

impl Elements {
    pub(super) fn parse(p: &Value, cmd: &str) -> Result<Elements> {
        let data_table = match p.get("dataTable") {
            None => None,
            Some(Value::Null | Value::Bool(false)) => Some(None),
            Some(Value::Bool(true)) => Some(Some(DataTable::default())),
            Some(Value::String(t)) if t == "keys" => Some(Some(DataTable::default())),
            Some(Value::String(t)) if t == "noKeys" => Some(Some(DataTable { show_keys: false, ..DataTable::default() })),
            Some(Value::String(t)) if t == "none" => Some(None),
            Some(v) => return Err(bad(cmd, format!("`dataTable` is true, false, keys, noKeys or none, not {v}"))),
        };
        let trendline = match p.get("trendline") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(t)) => Some(trendline_named(t).ok_or_else(|| bad(cmd, format!("unknown trendline `{t}`")))?),
            Some(v) => return Err(bad(cmd, format!("`trendline` is a type name, not {v}"))),
        };
        Ok(Elements {
            category_axis: bool_param(p, "categoryAxis"),
            value_axis: bool_param(p, "valueAxis"),
            category_title: title_param(p, "categoryAxisTitle", cmd)?,
            value_title: title_param(p, "valueAxisTitle", cmd)?,
            data_table,
            minor_gridlines: bool_param(p, "minorGridlines"),
            legend_overlay: bool_param(p, "legendOverlay"),
            trendline,
            series: usize_param(p, "series"),
        })
    }

    pub(super) fn apply(&self, c: &mut Chart, cmd: &str) -> Result<()> {
        if let Some(v) = self.category_axis {
            c.x_hidden = !v;
        }
        if let Some(v) = self.value_axis {
            c.y_hidden = !v;
        }
        if let Some(t) = &self.category_title {
            c.axis_titles.0 = t.clone();
        }
        if let Some(t) = &self.value_title {
            c.axis_titles.1 = t.clone();
        }
        if let Some(t) = self.data_table {
            c.data_table = t;
        }
        if let Some(v) = self.minor_gridlines {
            c.minor_gridlines = v;
        }
        if let Some(v) = self.legend_overlay {
            c.legend_overlay = v;
        }
        if let Some(kind) = &self.trendline {
            if self.series.is_some_and(|i| i >= c.series.len()) {
                return Err(bad(cmd, "no such series"));
            }
            let stacked = c.kind.stacked() || c.kind.percent();
            let kinds: Vec<ChartType> = c.series.iter().map(|s| c.series_kind(s)).collect();
            let mut touched = 0;
            for (i, s) in c.series.iter_mut().enumerate() {
                if self.series.is_some_and(|only| only != i) {
                    continue;
                }
                match kind {
                    None => s.trendlines.clear(),
                    Some(t) if !stacked && kinds.get(i).copied().is_some_and(takes_trendline) => {
                        s.trendlines = vec![t.clone()];
                        touched += 1;
                    }
                    Some(_) => {}
                }
            }
            if kind.is_some() && touched == 0 {
                return Err(bad(cmd, "this chart type takes no trendline"));
            }
        }
        Ok(())
    }
}
