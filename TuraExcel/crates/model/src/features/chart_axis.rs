//! Format Axis options beyond bounds and units: display units, minor units, tick marks, minor
//! gridlines, a date axis' base, major and minor units, and the lines and bars a line chart can
//! add between its series (up/down bars, drop lines, high-low lines).

use serde::{Deserialize, Serialize};

/// Display units of a value axis (`c:dispUnits`): the labels show values divided by them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum DisplayUnits {
    Hundreds,
    Thousands,
    TenThousands,
    HundredThousands,
    Millions,
    TenMillions,
    HundredMillions,
    Billions,
    Trillions,
    /// A unit of its own (`c:custUnit`), above 0.
    Custom(f64),
}

impl DisplayUnits {
    /// The built-in units, smallest first, as Format Axis lists them.
    pub const BUILT_IN: [DisplayUnits; 9] = [
        DisplayUnits::Hundreds,
        DisplayUnits::Thousands,
        DisplayUnits::TenThousands,
        DisplayUnits::HundredThousands,
        DisplayUnits::Millions,
        DisplayUnits::TenMillions,
        DisplayUnits::HundredMillions,
        DisplayUnits::Billions,
        DisplayUnits::Trillions,
    ];

    /// What the labels' values are divided by.
    pub fn divisor(self) -> f64 {
        match self {
            DisplayUnits::Hundreds => 1e2,
            DisplayUnits::Thousands => 1e3,
            DisplayUnits::TenThousands => 1e4,
            DisplayUnits::HundredThousands => 1e5,
            DisplayUnits::Millions => 1e6,
            DisplayUnits::TenMillions => 1e7,
            DisplayUnits::HundredMillions => 1e8,
            DisplayUnits::Billions => 1e9,
            DisplayUnits::Trillions => 1e12,
            DisplayUnits::Custom(v) => v,
        }
    }

    /// The `c:builtInUnit` value (`None` for a unit of its own).
    pub fn xml_name(self) -> Option<&'static str> {
        Some(match self {
            DisplayUnits::Hundreds => "hundreds",
            DisplayUnits::Thousands => "thousands",
            DisplayUnits::TenThousands => "tenThousands",
            DisplayUnits::HundredThousands => "hundredThousands",
            DisplayUnits::Millions => "millions",
            DisplayUnits::TenMillions => "tenMillions",
            DisplayUnits::HundredMillions => "hundredMillions",
            DisplayUnits::Billions => "billions",
            DisplayUnits::Trillions => "trillions",
            DisplayUnits::Custom(_) => return None,
        })
    }

    /// The unit a `c:builtInUnit` value names.
    pub fn from_xml(name: &str) -> Option<DisplayUnits> {
        DisplayUnits::BUILT_IN.into_iter().find(|u| u.xml_name() == Some(name))
    }

    /// The units label Excel shows beside the axis ("Thousands", "x 10000").
    pub fn label(self) -> String {
        match self {
            DisplayUnits::Hundreds => "Hundreds".into(),
            DisplayUnits::Thousands => "Thousands".into(),
            DisplayUnits::Millions => "Millions".into(),
            DisplayUnits::Billions => "Billions".into(),
            DisplayUnits::Trillions => "Trillions".into(),
            other => format!("x {}", plain(other.divisor())),
        }
    }
}

/// A number without exponent or trailing zeros (`10000`, `2.5`).
fn plain(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }
}

/// Where an axis' tick marks stand (`c:majorTickMark`, `c:minorTickMark`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TickMark {
    #[default]
    None,
    Inside,
    Outside,
    Cross,
}

impl TickMark {
    pub const ALL: [TickMark; 4] = [TickMark::None, TickMark::Inside, TickMark::Outside, TickMark::Cross];

    pub fn xml_name(self) -> &'static str {
        match self {
            TickMark::None => "none",
            TickMark::Inside => "in",
            TickMark::Outside => "out",
            TickMark::Cross => "cross",
        }
    }

    pub fn from_xml(v: &str) -> Option<TickMark> {
        TickMark::ALL.into_iter().find(|t| t.xml_name() == v)
    }
}

/// An axis' major and minor tick marks; `None` = none (TuraExcel's and Excel's default look).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AxisTicks {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub major: Option<TickMark>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minor: Option<TickMark>,
}

impl AxisTicks {
    pub fn is_default(&self) -> bool {
        self.major.is_none() && self.minor.is_none()
    }
}

/// What a category axis is (Format Axis › Axis Type).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CategoryAxisType {
    /// A date axis when the categories are dates, else a text axis (`c:auto val="1"`).
    #[default]
    Automatic,
    /// One evenly spaced slot per category (`c:catAx` with `c:auto val="0"`).
    Text,
    /// Points placed by their date, a slot per base unit (`c:dateAx`).
    Date,
}

impl CategoryAxisType {
    pub fn is_automatic(&self) -> bool {
        *self == CategoryAxisType::Automatic
    }
}

/// A date axis' time unit (`c:baseTimeUnit`, `c:majorTimeUnit`, `c:minorTimeUnit`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeUnit {
    #[default]
    Days,
    Months,
    Years,
}

impl TimeUnit {
    pub const ALL: [TimeUnit; 3] = [TimeUnit::Days, TimeUnit::Months, TimeUnit::Years];

    pub fn xml_name(self) -> &'static str {
        match self {
            TimeUnit::Days => "days",
            TimeUnit::Months => "months",
            TimeUnit::Years => "years",
        }
    }

    pub fn from_xml(v: &str) -> Option<TimeUnit> {
        TimeUnit::ALL.into_iter().find(|t| t.xml_name() == v)
    }
}

/// A date axis' units; `None` = automatic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DateUnits {
    /// The slot each point is placed in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<TimeUnit>,
    /// Distance between labels, in a number of time units.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub major: Option<(f64, TimeUnit)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minor: Option<(f64, TimeUnit)>,
}

impl DateUnits {
    pub fn is_auto(&self) -> bool {
        self.base.is_none() && self.major.is_none() && self.minor.is_none()
    }
}

/// Lines and bars a line chart draws between its series (Add Chart Element › Lines, Up/Down Bars).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LineExtras {
    /// Up/down bars from the first to the last series at each category, with this gap width
    /// (0–500, percent of a bar's width; Excel's default is 150).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub up_down_bars: Option<u16>,
    /// A line from each point down to the category axis.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub drop_lines: bool,
    /// A line from the highest to the lowest value at each category.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub high_low_lines: bool,
}

impl LineExtras {
    pub fn is_none(&self) -> bool {
        self.up_down_bars.is_none() && !self.drop_lines && !self.high_low_lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_units_follow_excels_names_divisors_and_labels() {
        assert_eq!(DisplayUnits::from_xml("tenThousands"), Some(DisplayUnits::TenThousands));
        assert_eq!(DisplayUnits::Thousands.divisor(), 1000.0);
        assert_eq!(DisplayUnits::Trillions.divisor(), 1e12);
        assert_eq!(DisplayUnits::Thousands.label(), "Thousands");
        assert_eq!(DisplayUnits::TenThousands.label(), "x 10000");
        assert_eq!(DisplayUnits::Custom(250.0).label(), "x 250");
        assert!(DisplayUnits::BUILT_IN.iter().all(|u| DisplayUnits::from_xml(u.xml_name().unwrap_or("")) == Some(*u)));
    }
}
