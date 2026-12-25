//! A chart series' own formatting: its line and marker, the points formatted apart, its data
//! label options and its error bars (Format Data Series, Format Data Point, Format Data Labels,
//! Format Error Bars).

use serde::{Deserialize, Serialize};

use super::{LabelPosition, LineDash};
use crate::style::Color;

/// A marker's shape (`c:marker/c:symbol`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarkerSymbol {
    /// The chart type's own: a marker for each series in turn.
    #[default]
    Auto,
    None,
    Circle,
    Square,
    Diamond,
    Triangle,
    X,
    Star,
    Dash,
    Dot,
    Plus,
}

impl MarkerSymbol {
    pub const ALL: &'static [MarkerSymbol] = &[
        MarkerSymbol::Auto,
        MarkerSymbol::None,
        MarkerSymbol::Circle,
        MarkerSymbol::Square,
        MarkerSymbol::Diamond,
        MarkerSymbol::Triangle,
        MarkerSymbol::X,
        MarkerSymbol::Star,
        MarkerSymbol::Dash,
        MarkerSymbol::Dot,
        MarkerSymbol::Plus,
    ];

    /// The name the file format uses (`ST_MarkerStyle`).
    pub fn as_str(self) -> &'static str {
        match self {
            MarkerSymbol::Auto => "auto",
            MarkerSymbol::None => "none",
            MarkerSymbol::Circle => "circle",
            MarkerSymbol::Square => "square",
            MarkerSymbol::Diamond => "diamond",
            MarkerSymbol::Triangle => "triangle",
            MarkerSymbol::X => "x",
            MarkerSymbol::Star => "star",
            MarkerSymbol::Dash => "dash",
            MarkerSymbol::Dot => "dot",
            MarkerSymbol::Plus => "plus",
        }
    }

    pub fn parse(s: &str) -> Option<MarkerSymbol> {
        Self::ALL.iter().copied().find(|m| m.as_str().eq_ignore_ascii_case(s))
    }
}

/// A marker's shape, size and colours; `None` = automatic.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarkerFormat {
    pub symbol: MarkerSymbol,
    /// Size in points (2–72).
    pub size: Option<u8>,
    pub fill: Option<Color>,
    pub line: Option<Color>,
}

/// Fill and outline of a series or a point; `None` = automatic.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChartShapeFormat {
    pub fill: Option<Color>,
    /// No fill (a hollow column, an invisible point).
    pub no_fill: bool,
    pub line: Option<Color>,
    /// No line (a line chart's series drawn by its markers alone; a column without outline).
    pub no_line: bool,
    /// Line width in points.
    pub line_width: Option<f32>,
    pub line_dash: Option<LineDash>,
}

impl ChartShapeFormat {
    pub fn is_default(&self) -> bool {
        *self == ChartShapeFormat::default()
    }
}

/// One point formatted apart from its series (`c:dPt`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PointFormat {
    /// The point's index (0 = the first value).
    pub index: u32,
    pub shape: ChartShapeFormat,
    pub marker: Option<MarkerFormat>,
}

/// What a series' data labels show and where (Format Data Labels).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DataLabelOptions {
    pub value: bool,
    pub category: bool,
    pub series_name: bool,
    /// The point's share of its series' total (pie and doughnut charts in Excel; any chart here).
    pub percentage: bool,
    pub position: LabelPosition,
    /// Number format of the values (`None` = the cells' format, "linked to source").
    pub number_format: Option<String>,
    /// Between the parts; `None` = Excel's ", ".
    pub separator: Option<String>,
}

impl Default for DataLabelOptions {
    fn default() -> Self {
        Self {
            value: true,
            category: false,
            series_name: false,
            percentage: false,
            position: LabelPosition::Auto,
            number_format: None,
            separator: None,
        }
    }
}

/// How long error bars are (`c:errValType`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorBarKind {
    /// The same amount at every point.
    #[default]
    Fixed,
    /// A percentage of each value.
    Percentage,
    /// A number of standard deviations of the series' values, drawn around their mean.
    StdDev,
    /// The standard error of the series' values.
    StdErr,
    /// Amounts from cells (or a list), for the plus and the minus side.
    Custom,
}

/// Which way error bars run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorBarDirection {
    /// Along the value axis (vertical in a column or line chart).
    #[default]
    Y,
    /// Along the X axis (scatter and bubble charts; the value axis of a bar chart is X too, but its
    /// bars are still `Y` in the file).
    X,
}

/// Which sides of the point error bars cover (`c:errBarType`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorBarSides {
    #[default]
    Both,
    Plus,
    Minus,
}

/// A series' error bars in one direction.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ErrorBars {
    pub direction: ErrorBarDirection,
    pub sides: ErrorBarSides,
    pub kind: ErrorBarKind,
    /// The amount: fixed value, percent or number of standard deviations (not used by StdErr and
    /// Custom).
    pub value: f64,
    /// Custom amounts on the plus side: a reference (`Sheet1!$D$2:$D$9`) or a list (`{1,2,3}`).
    pub plus: Option<String>,
    /// Custom amounts on the minus side.
    pub minus: Option<String>,
    /// Draw the bars without end caps.
    pub no_end_cap: bool,
    pub line: Option<Color>,
}

/// A series' own formatting; the default is Excel's automatic formatting.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeriesFormat {
    /// The series' line (a line or scatter series) or outline (columns, bars, areas, slices); its
    /// fill is `Series::color`.
    pub shape: ChartShapeFormat,
    pub marker: Option<MarkerFormat>,
    /// Points formatted apart, by index.
    pub points: Vec<PointFormat>,
    /// This series' data label options; `None` = the chart's data labels switch decides.
    pub labels: Option<DataLabelOptions>,
    /// At most one set per direction.
    pub error_bars: Vec<ErrorBars>,
}

impl SeriesFormat {
    pub fn is_default(&self) -> bool {
        *self == SeriesFormat::default()
    }
    /// The formatting of point `index`, if it has its own.
    pub fn point(&self, index: u32) -> Option<&PointFormat> {
        self.points.iter().find(|p| p.index == index)
    }
}

/// Where the other axis crosses a value axis (`c:crosses`, `c:crossesAt`); `None` in
/// [`super::AxisScale::cross`] = automatic (at zero, or at the minimum when zero is not on the
/// axis).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum AxisCross {
    /// At the axis' maximum.
    Max,
    /// At this value.
    At(f64),
}
