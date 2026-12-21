//! Chart Design commands beyond the type: the data sheet cell by cell (Edit Data's grid, for the
//! CLI and MCP as much as the dialog) and the elements of Add Chart Element.

use turappt_model::chart::{ChartType, DataTable, ErrorBars, Trendline, TrendlineType};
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

/// Data labels as Add Chart Element sets them: on or off, at a place, or as callouts.
#[derive(Clone, Debug, PartialEq)]
enum Labels {
    Off,
    On,
    At(&'static str),
    Callout,
}

/// `dataLabels`: a bool, or a place by PowerPoint's name or the file's (`insideEnd`, `inEnd`).
fn labels_param(p: &Value, cmd: &str) -> Result<Option<Labels>> {
    let Some(v) = p.get("dataLabels") else { return Ok(None) };
    let named = |t: &str| -> Option<Labels> {
        Some(match t.to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
            "none" | "off" => Labels::Off,
            "show" | "on" => Labels::On,
            "center" | "centre" | "ctr" => Labels::At("ctr"),
            "insideend" | "inend" => Labels::At("inEnd"),
            "insidebase" | "inbase" => Labels::At("inBase"),
            "outsideend" | "outend" => Labels::At("outEnd"),
            "bestfit" => Labels::At("bestFit"),
            "above" | "t" | "top" => Labels::At("t"),
            "below" | "b" | "bottom" => Labels::At("b"),
            "left" | "l" => Labels::At("l"),
            "right" | "r" => Labels::At("r"),
            "callout" | "datacallout" => Labels::Callout,
            _ => return None,
        })
    };
    match v {
        Value::Bool(true) => Ok(Some(Labels::On)),
        Value::Bool(false) | Value::Null => Ok(Some(Labels::Off)),
        Value::String(t) => named(t).map(Some).ok_or_else(|| {
            bad(
                cmd,
                format!(
                    "`dataLabels` is true, false, center, insideEnd, insideBase, outsideEnd, bestFit, above, below, left, right or callout, not {t}"
                ),
            )
        }),
        v => Err(bad(cmd, format!("`dataLabels` is a bool or a place, not {v}"))),
    }
}

/// Error bars as Add Chart Element sets them: the kind, and the amount, direction and end style
/// (`None` keeps what the bars have, or the kind's default).
#[derive(Clone, Debug, Default)]
struct ErrorBarParams {
    /// `Some(None)` removes the bars.
    kind: Option<Option<&'static str>>,
    amount: Option<f64>,
    direction: Option<&'static str>,
    end_cap: Option<bool>,
    plus: Option<Vec<Option<f64>>>,
    minus: Option<Vec<Option<f64>>>,
}

impl ErrorBarParams {
    fn parse(p: &Value, cmd: &str) -> Result<ErrorBarParams> {
        let kind = match p.get("errorBars") {
            None => None,
            Some(Value::Null | Value::Bool(false)) => Some(None),
            Some(Value::String(t)) => Some(match t.to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
                "none" => None,
                "standarderror" | "stderr" => Some("stdErr"),
                "percentage" | "percent" => Some("percentage"),
                "standarddeviation" | "stddev" => Some("stdDev"),
                "fixed" | "fixedvalue" | "fixedval" => Some("fixedVal"),
                "custom" | "cust" => Some("cust"),
                _ => return Err(bad(cmd, format!("`errorBars` is none, standardError, percentage, standardDeviation, fixed or custom, not {t}"))),
            }),
            Some(v) => return Err(bad(cmd, format!("`errorBars` is a type name or null, not {v}"))),
        };
        let amount = match p.get("errorAmount") {
            None => None,
            Some(v) => Some(v.as_f64().filter(|a| a.is_finite() && *a >= 0.0).ok_or_else(|| bad(cmd, "`errorAmount` is a number of 0 or more"))?),
        };
        let direction = match p.get("errorDirection").map(|v| v.as_str().map(str::to_ascii_lowercase)) {
            None => None,
            Some(Some(d)) if d == "both" => Some("both"),
            Some(Some(d)) if d == "plus" => Some("plus"),
            Some(Some(d)) if d == "minus" => Some("minus"),
            Some(_) => return Err(bad(cmd, "`errorDirection` is both, plus or minus")),
        };
        let end_cap = match p.get("errorEndStyle").map(|v| v.as_str().map(|t| t.to_ascii_lowercase().replace(['-', '_', ' '], ""))) {
            None => None,
            Some(Some(t)) if t == "cap" => Some(true),
            Some(Some(t)) if t == "nocap" => Some(false),
            Some(_) => return Err(bad(cmd, "`errorEndStyle` is cap or noCap")),
        };
        let amounts = |key: &str| -> Result<Option<Vec<Option<f64>>>> {
            match p.get(key) {
                None => Ok(None),
                Some(Value::Array(a)) => {
                    Ok(Some(a.iter().take(turappt_model::chart_data::MAX_SHEET_ROWS).map(|v| v.as_f64().filter(|x| x.is_finite())).collect()))
                }
                Some(_) => Err(bad(cmd, format!("`{key}` is a list of amounts (null for none)"))),
            }
        };
        Ok(ErrorBarParams { kind, amount, direction, end_cap, plus: amounts("errorPlus")?, minus: amounts("errorMinus")? })
    }

    fn is_empty(&self) -> bool {
        self.kind.is_none()
            && self.amount.is_none()
            && self.direction.is_none()
            && self.end_cap.is_none()
            && self.plus.is_none()
            && self.minus.is_none()
    }

    /// `bars` as these params leave them; `None` when they remove them.
    fn applied(&self, bars: Option<&ErrorBars>) -> Option<ErrorBars> {
        let mut e = match self.kind {
            Some(None) => return None,
            // A new kind starts from PowerPoint's amount for it (5 %, one standard deviation, 1).
            Some(Some(k)) => {
                let keep = bars.cloned().unwrap_or_default();
                let value = match k {
                    "percentage" => 5.0,
                    _ => 1.0,
                };
                ErrorBars { val_type: k.to_string(), value, ..keep }
            }
            None => bars.cloned()?,
        };
        if let Some(a) = self.amount {
            e.value = a;
        }
        if let Some(d) = self.direction {
            e.bar_type = d.to_string();
        }
        if let Some(c) = self.end_cap {
            e.end_cap = c;
        }
        if let Some(v) = &self.plus {
            e.plus = v.clone();
        }
        if let Some(v) = &self.minus {
            e.minus = v.clone();
        }
        Some(e)
    }
}

fn is_line(k: ChartType) -> bool {
    matches!(k, ChartType::Line | ChartType::LineMarkers | ChartType::StackedLine)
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
    labels: Option<Labels>,
    error_bars: ErrorBarParams,
    high_low_lines: Option<bool>,
    drop_lines: Option<bool>,
    secondary_axis: Option<bool>,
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
            labels: labels_param(p, cmd)?,
            error_bars: ErrorBarParams::parse(p, cmd)?,
            high_low_lines: bool_param(p, "highLowLines"),
            drop_lines: bool_param(p, "dropLines"),
            secondary_axis: bool_param(p, "secondaryAxis"),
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
        self.apply_labels(c, cmd)?;
        self.apply_error_bars(c, cmd)?;
        self.apply_lines(c, cmd)?;
        self.apply_secondary_axis(c, cmd)?;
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

impl Elements {
    /// `dataLabels`: on, off, at a place the chart type takes, or as callouts.
    fn apply_labels(&self, c: &mut Chart, cmd: &str) -> Result<()> {
        let Some(l) = &self.labels else { return Ok(()) };
        if let Labels::At(pos) = l
            && !c.series.iter().any(|s| c.series_kind(s).label_positions().contains(pos))
        {
            return Err(bad(cmd, format!("a {} chart has no `{pos}` data label position", c.kind.label())));
        }
        c.data_labels = *l != Labels::Off;
        // The chart-wide setting wins over each series' own, as the menu means it.
        for s in &mut c.series {
            s.data_labels = None;
        }
        match l {
            Labels::Off => c.label_callout = false,
            Labels::On => {}
            Labels::At(pos) => {
                c.label_pos = Some((*pos).to_string());
                c.label_callout = false;
            }
            Labels::Callout => c.label_callout = true,
        }
        Ok(())
    }

    /// `errorBars` and the amount, direction and end style keys, on `series` or every series
    /// that takes error bars.
    fn apply_error_bars(&self, c: &mut Chart, cmd: &str) -> Result<()> {
        let e = &self.error_bars;
        if e.is_empty() {
            return Ok(());
        }
        if self.series.is_some_and(|i| i >= c.series.len()) {
            return Err(bad(cmd, "no such series"));
        }
        let kinds: Vec<ChartType> = c.series.iter().map(|s| c.series_kind(s)).collect();
        let mut touched = 0;
        for (i, s) in c.series.iter_mut().enumerate() {
            if self.series.is_some_and(|only| only != i) || !kinds.get(i).copied().is_some_and(ChartType::takes_error_bars) {
                continue;
            }
            if e.kind.is_none() && s.error_bars.is_none() {
                continue;
            }
            s.error_bars = e.applied(s.error_bars.as_ref());
            touched += 1;
        }
        if touched == 0 && e.kind != Some(None) {
            let why = if e.kind.is_none() { "the chart has no error bars to change" } else { "this chart type takes no error bars" };
            return Err(bad(cmd, why));
        }
        Ok(())
    }

    /// `secondaryAxis`: a combo chart's series `series` on the secondary value axis or back.
    fn apply_secondary_axis(&self, c: &mut Chart, cmd: &str) -> Result<()> {
        let Some(v) = self.secondary_axis else { return Ok(()) };
        if c.kind != ChartType::Combo {
            return Err(bad(cmd, "only a combo chart's series go on a secondary axis"));
        }
        let i = self.series.ok_or_else(|| bad(cmd, "`secondaryAxis` needs `series`"))?;
        c.series.get_mut(i).ok_or_else(|| bad(cmd, "no such series"))?.secondary_axis = v;
        Ok(())
    }

    /// `highLowLines` and `dropLines` (line charts; drop lines on area charts too).
    fn apply_lines(&self, c: &mut Chart, cmd: &str) -> Result<()> {
        let kinds: Vec<ChartType> = c.series.iter().map(|s| c.series_kind(s)).collect();
        if let Some(v) = self.high_low_lines {
            if v && !kinds.iter().any(|k| is_line(*k)) {
                return Err(bad(cmd, "high-low lines need a line chart"));
            }
            c.hi_low_lines = v;
        }
        if let Some(v) = self.drop_lines {
            if v && !kinds.iter().any(|k| is_line(*k) || matches!(k, ChartType::Area | ChartType::StackedArea)) {
                return Err(bad(cmd, "drop lines need a line or area chart"));
            }
            c.drop_lines = v;
        }
        Ok(())
    }
}
