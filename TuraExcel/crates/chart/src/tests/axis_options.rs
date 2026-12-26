//! Display units, minor gridlines, tick marks, date axes and a line chart's up/down bars, drop
//! lines and high-low lines.

use turaexcel_model::{AxisTicks, CategoryAxisType, DateUnits, DisplayUnits, LineExtras, TickMark, TimeUnit};

use super::{chart, lines_of, series, texts};
use crate::*;

const COLOR: Rgba = [20, 96, 130, 255];
const MINOR_GRID: Rgba = [0xED, 0xED, 0xED, 0xFF];
const AXIS: Rgba = [0xBF, 0xBF, 0xBF, 0xFF];
const STOCK: Rgba = [0x40, 0x40, 0x40, 0xFF];

fn column(values: &[f64]) -> (Chart, ChartData) {
    let mut c = chart(ChartKind::ColumnClustered);
    c.data_labels = false;
    let d = ChartData {
        categories: (1..=values.len()).map(|i| format!("Q{i}")).collect(),
        series: vec![series("Sales", values, COLOR, ChartKind::ColumnClustered)],
        ..ChartData::default()
    };
    (c, d)
}

/// Excel divides the value axis' labels by the display unit and names it beside the axis
/// ("Thousands"; "x 10000" for the units without a name).
#[test]
fn display_units_divide_the_labels_and_name_the_unit() {
    let (mut c, d) = column(&[12000.0, 30000.0, 45000.0, 61870.0]);
    let plain = render(&c, &d, 640.0, 400.0, &ApproxMeasure);
    assert!(texts(&plain).contains(&"$70,000"), "{:?}", texts(&plain));
    c.axes.display_units = Some(DisplayUnits::Thousands);
    let prims = render(&c, &d, 640.0, 400.0, &ApproxMeasure);
    let t = texts(&prims);
    assert!(t.contains(&"$70") && t.contains(&"$10") && !t.contains(&"$70,000"), "{t:?}");
    assert!(t.contains(&"Thousands"), "{t:?}");
    c.axes.display_units = Some(DisplayUnits::TenThousands);
    c.axes.hide_units_label = true;
    let t2 = render(&c, &d, 640.0, 400.0, &ApproxMeasure);
    assert!(texts(&t2).contains(&"$7") && !texts(&t2).iter().any(|t| t.starts_with("x 1")), "{:?}", texts(&t2));
}

/// Minor gridlines stand at the minor unit (a fifth of the major unit when automatic) between
/// the major ones; tick marks stand at each label.
#[test]
fn minor_gridlines_and_tick_marks() {
    let (mut c, d) = column(&[12000.0, 30000.0, 45000.0, 61870.0]);
    c.axes.minor_gridlines = true;
    let prims = render(&c, &d, 640.0, 400.0, &ApproxMeasure);
    // 0 to 70,000 by 10,000: 7 intervals of 4 minor lines each.
    assert_eq!(lines_of(&prims, MINOR_GRID).len(), 28);
    c.axes.value_minor = Some(5000.0);
    let prims = render(&c, &d, 640.0, 400.0, &ApproxMeasure);
    assert_eq!(lines_of(&prims, MINOR_GRID).len(), 7);
    c.axes.minor_gridlines = false;
    let short = |prims: &[Prim], len: f32| {
        lines_of(prims, AXIS)
            .into_iter()
            .filter(|l| l.len() == 2 && (l[0][1] - l[1][1]).abs() < 1e-3 && ((l[0][0] - l[1][0]).abs() - len).abs() < 1e-3)
            .count()
    };
    let none = render(&c, &d, 640.0, 400.0, &ApproxMeasure);
    assert_eq!(short(&none, 4.0), 0, "no tick marks unless asked for");
    c.axes.value_ticks = AxisTicks { major: Some(TickMark::Outside), minor: Some(TickMark::Inside) };
    let prims = render(&c, &d, 640.0, 400.0, &ApproxMeasure);
    assert_eq!(short(&prims, 4.0), 8, "a major tick at each of the 8 labels");
    assert_eq!(short(&prims, 2.0), 7, "a minor tick at each 5,000 between them");
}

fn dated_line(dates: &[f64], format: &str) -> (Chart, ChartData) {
    let mut c = chart(ChartKind::Line);
    c.data_labels = false;
    let mut s = series("Leads", &[10.0, 20.0, 30.0][..dates.len()], COLOR, ChartKind::Line);
    s.x = None;
    s.x_number_format = format.into();
    let d = ChartData {
        categories: dates.iter().map(|d| d.to_string()).collect(),
        category_dates: Some(dates.iter().map(|d| Some(*d)).collect()),
        series: vec![s],
        ..ChartData::default()
    };
    (c, d)
}

/// The x positions of the plotted line's points.
fn xs(prims: &[Prim]) -> Vec<f32> {
    lines_of(prims, COLOR).into_iter().filter(|l| l.iter().all(|p| p[1] < 370.0)).flat_map(|l| l.iter().map(|p| p[0])).collect()
}

/// On a date axis, points stand at their dates: 1, 2 and 5 January leave two empty days, so the
/// second gap is three times the first; a text axis spaces them evenly. Months are the base unit
/// when the dates are a month or more apart.
#[test]
fn a_date_axis_places_points_by_date() {
    // 2025-01-01, 02 and 05.
    let (mut c, d) = dated_line(&[45658.0, 45659.0, 45662.0], "d-mmm");
    let x = xs(&render(&c, &d, 640.0, 400.0, &ApproxMeasure));
    assert_eq!(x.len(), 3, "{x:?}");
    let (a, b) = (x[1] - x[0], x[2] - x[1]);
    assert!((b / a - 3.0).abs() < 0.01, "{x:?}");
    let t = texts(&render(&c, &d, 640.0, 400.0, &ApproxMeasure)).join("|");
    assert!(t.contains("1-Jan") && t.contains("5-Jan"), "{t}");
    c.axes.category_type = CategoryAxisType::Text;
    let x = xs(&render(&c, &d, 640.0, 400.0, &ApproxMeasure));
    assert!(((x[2] - x[1]) - (x[1] - x[0])).abs() < 0.01, "{x:?}");
    // 2025-01-01, 2025-02-01 and 2025-04-01: monthly slots, March empty.
    let (c, d) = dated_line(&[45658.0, 45689.0, 45748.0], "mmm-yy");
    let x = xs(&render(&c, &d, 640.0, 400.0, &ApproxMeasure));
    assert!(((x[2] - x[1]) / (x[1] - x[0]) - 2.0).abs() < 0.01, "{x:?}");
    // A base unit of days for the same dates: 31 and 59 days apart.
    let (mut c, d) = dated_line(&[45658.0, 45689.0, 45748.0], "mmm-yy");
    c.axes.date_units = DateUnits { base: Some(TimeUnit::Days), major: Some((1.0, TimeUnit::Months)), minor: None };
    let x = xs(&render(&c, &d, 640.0, 400.0, &ApproxMeasure));
    assert!(((x[2] - x[1]) / (x[1] - x[0]) - 59.0 / 31.0).abs() < 0.01, "{x:?}");
}

fn two_lines() -> (Chart, ChartData) {
    let mut c = chart(ChartKind::Line);
    c.data_labels = false;
    c.gridlines = false;
    let d = ChartData {
        categories: vec!["Jan".into(), "Feb".into(), "Mar".into()],
        series: vec![
            series("Open", &[10.0, 30.0, 20.0], COLOR, ChartKind::Line),
            series("Close", &[20.0, 15.0, 25.0], [200, 80, 40, 255], ChartKind::Line),
        ],
        ..ChartData::default()
    };
    (c, d)
}

/// Up/down bars run from the first series to the last at each category: white where the last is
/// higher, dark where it is lower. Drop lines go from each point down to the axis, high-low lines
/// from the highest point to the lowest.
#[test]
fn up_down_bars_drop_lines_and_high_low_lines() {
    let (mut c, d) = two_lines();
    let none = render(&c, &d, 640.0, 400.0, &ApproxMeasure);
    assert!(lines_of(&none, STOCK).is_empty());
    c.axes.lines = LineExtras { up_down_bars: Some(150), ..Default::default() };
    let prims = render(&c, &d, 640.0, 400.0, &ApproxMeasure);
    let bars: Vec<Option<Rgba>> = prims
        .iter()
        .filter_map(|p| match p {
            Prim::Rect { fill, stroke: Some((s, _)), .. } if *s == STOCK => Some(*fill),
            _ => None,
        })
        .collect();
    assert_eq!(bars, [Some([255, 255, 255, 255]), Some(STOCK), Some([255, 255, 255, 255])]);
    c.axes.lines = LineExtras { up_down_bars: None, drop_lines: true, high_low_lines: false };
    let prims = render(&c, &d, 640.0, 400.0, &ApproxMeasure);
    assert_eq!(lines_of(&prims, STOCK).len(), 6, "a drop line for each of 2 x 3 points");
    c.axes.lines = LineExtras { up_down_bars: None, drop_lines: false, high_low_lines: true };
    let prims = render(&c, &d, 640.0, 400.0, &ApproxMeasure);
    let hl = lines_of(&prims, STOCK);
    assert_eq!(hl.len(), 3);
    // Each runs between the two series' points: its ends at their heights.
    assert!(hl.iter().all(|l| (l[0][1] - l[1][1]).abs() > 5.0));
}

/// Categories in cells with a date format make an automatic axis a date axis, as Excel picks
/// one; text categories, a text axis or a scatter chart don't.
#[test]
fn date_categories_are_found_in_cells_with_a_date_format() {
    use turaexcel_core::{CellRef, Value};
    use turaexcel_model::{Series, Style, Workbook};
    let mut wb = Workbook::new();
    let date = wb.styles.intern(Style { num_fmt: turaexcel_model::NumFmt::new("dd/mm/yyyy"), ..Style::default() });
    if let Some(s) = wb.sheet_mut(0) {
        for (i, d) in [45658.0, 45659.0, 45662.0].iter().enumerate() {
            s.set_value(CellRef::new(i as u32, 0), Value::Number(*d));
            s.set_style(CellRef::new(i as u32, 0), date);
            s.set_value(CellRef::new(i as u32, 1), Value::Number(i as f64 + 1.0));
            s.set_value(CellRef::new(i as u32, 2), Value::from("x"));
        }
    }
    let mut c = chart(ChartKind::Line);
    let one = |cats: &str| Series { categories: Some(cats.into()), values: "Sheet1!$B$1:$B$3".into(), ..Default::default() };
    c.series = vec![one("Sheet1!$A$1:$A$3")];
    let d = resolve(&wb, 0, &c);
    assert_eq!(d.category_dates, Some(vec![Some(45658.0), Some(45659.0), Some(45662.0)]));
    assert_eq!(d.series[0].x_number_format, "dd/mm/yyyy");
    c.axes.category_type = CategoryAxisType::Text;
    assert_eq!(resolve(&wb, 0, &c).category_dates, None);
    c.axes.category_type = CategoryAxisType::Automatic;
    c.series = vec![one("Sheet1!$C$1:$C$3")];
    assert_eq!(resolve(&wb, 0, &c).category_dates, None);
    // Numbers without a date format are dates only on an axis chosen to be one.
    c.series = vec![one("Sheet1!$B$1:$B$3")];
    assert_eq!(resolve(&wb, 0, &c).category_dates, None);
    c.axes.category_type = CategoryAxisType::Date;
    assert!(resolve(&wb, 0, &c).category_dates.is_some());
    c.kind = ChartKind::Scatter;
    assert_eq!(resolve(&wb, 0, &c).category_dates, None);
}
