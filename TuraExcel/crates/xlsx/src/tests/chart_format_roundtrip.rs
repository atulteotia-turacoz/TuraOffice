//! Format Data Series, Format Data Point and Format Axis settings in saved charts.

use std::sync::Arc;
use turaexcel_model::{
    Anchor, AxisCross, AxisScale, Chart, ChartAxes, ChartKind, ChartShapeFormat, Color, DataLabelOptions, ErrorBarDirection, ErrorBarKind,
    ErrorBarSides, ErrorBars, LabelPosition, LegendPos, LineDash, MarkerFormat, MarkerSymbol, PointFormat, Series, SeriesFormat, Sheet, Workbook,
};

use crate::{read_xlsx, write_xlsx};

fn series(values: &str, color: u32, format: SeriesFormat) -> Series {
    Series {
        name: Some("Data!$B$1".into()),
        categories: Some("Data!$A$2:$A$5".into()),
        values: values.into(),
        color: Some(Color::Rgb(color)),
        format,
        ..Default::default()
    }
}

fn chart(id: u32, kind: ChartKind, series: Vec<Series>, axes: ChartAxes) -> Chart {
    Chart {
        id,
        kind,
        anchor: Anchor { cell: turaexcel_core::CellRef::new(id * 16, 3), width: 480.0, height: 300.0, ..Anchor::default() },
        title: Some(format!("Chart {id}")),
        series,
        legend: LegendPos::Bottom,
        data_labels: false,
        data_table: None,
        gridlines: true,
        style: 2,
        hole_size: 75,
        first_slice_angle: 0,
        x_title: None,
        y_title: None,
        source: None,
        by_rows: false,
        pivot: None,
        x_number_format: None,
        axes,
        link: None,
        file: Default::default(),
    }
}

fn charts() -> Vec<Chart> {
    let columns = SeriesFormat {
        shape: ChartShapeFormat { line: Some(Color::Rgb(0x20_3864)), line_width: Some(1.5), line_dash: Some(LineDash::Dash), ..Default::default() },
        points: vec![PointFormat { index: 1, shape: ChartShapeFormat { fill: Some(Color::Rgb(0xC0_0000)), ..Default::default() }, marker: None }],
        labels: Some(DataLabelOptions {
            category: true,
            position: LabelPosition::OutsideEnd,
            number_format: Some("0.0".into()),
            separator: Some("; ".into()),
            ..Default::default()
        }),
        error_bars: vec![ErrorBars { kind: ErrorBarKind::Percentage, value: 10.0, no_end_cap: true, ..Default::default() }],
        ..Default::default()
    };
    let lines = SeriesFormat {
        // A line's colour is the series' colour.
        shape: ChartShapeFormat { line_width: Some(3.0), line_dash: Some(LineDash::SysDot), ..Default::default() },
        marker: Some(MarkerFormat {
            symbol: MarkerSymbol::Square,
            size: Some(8),
            fill: Some(Color::Rgb(0xFF_C000)),
            line: Some(Color::Rgb(0x7F_7F7F)),
        }),
        labels: Some(DataLabelOptions { value: false, series_name: true, percentage: true, position: LabelPosition::Above, ..Default::default() }),
        error_bars: vec![ErrorBars {
            kind: ErrorBarKind::StdDev,
            value: 2.0,
            sides: ErrorBarSides::Plus,
            line: Some(Color::Rgb(0x40_4040)),
            ..Default::default()
        }],
        ..Default::default()
    };
    let scatter = SeriesFormat {
        marker: Some(MarkerFormat { symbol: MarkerSymbol::Diamond, size: Some(9), ..Default::default() }),
        error_bars: vec![
            ErrorBars { direction: ErrorBarDirection::X, kind: ErrorBarKind::Fixed, value: 0.5, ..Default::default() },
            ErrorBars {
                kind: ErrorBarKind::Custom,
                sides: ErrorBarSides::Both,
                plus: Some("Data!$C$2:$C$5".into()),
                minus: Some("{1,2,3,4}".into()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let log = ChartAxes {
        value: AxisScale { log_base: Some(10.0), reverse: true, cross: Some(AxisCross::At(5.0)), ..Default::default() },
        category_reverse: true,
        ..Default::default()
    };
    let scatter_axes = ChartAxes {
        value: AxisScale { cross: Some(AxisCross::Max), ..Default::default() },
        x: AxisScale { log_base: Some(2.0), reverse: true, cross: Some(AxisCross::At(1.5)), ..Default::default() },
        ..Default::default()
    };
    vec![
        chart(1, ChartKind::ColumnClustered, vec![series("Data!$B$2:$B$5", 0x44_72C4, columns)], log),
        chart(2, ChartKind::LineMarkers, vec![series("Data!$C$2:$C$5", 0xED_7D31, lines)], Default::default()),
        chart(3, ChartKind::Scatter, vec![series("Data!$B$2:$B$5", 0x5B_9BD5, scatter)], scatter_axes),
    ]
}

#[test]
fn series_point_label_error_bar_and_axis_formats_round_trip() {
    let mut wb = Workbook::default();
    let mut s = Sheet::new("Data");
    s.charts = charts();
    wb.sheets = vec![Arc::new(s)];
    let bytes = write_xlsx(&wb).unwrap();
    let (back, _) = read_xlsx(&bytes).unwrap();
    let got = &back.sheets[0].charts;
    for (want, got) in charts().iter().zip(got) {
        assert_eq!(got.series[0].format, want.series[0].format, "chart {}", want.id);
        assert_eq!(got.series[0].color, want.series[0].color, "chart {}", want.id);
        assert_eq!(got.axes, want.axes, "chart {}", want.id);
    }
    // Saved again, nothing changes.
    let (again, _) = read_xlsx(&write_xlsx(&back).unwrap()).unwrap();
    assert_eq!(again.sheets[0].charts, back.sheets[0].charts);
}

#[test]
fn format_settings_are_written_where_excel_reads_them() {
    let mut wb = Workbook::default();
    let mut s = Sheet::new("Data");
    s.charts = charts();
    wb.sheets = vec![Arc::new(s)];
    let u = super::passthrough_tests::Unpacked::new(&write_xlsx(&wb).unwrap());
    u.assert_valid();
    let c1 = u.text("xl/charts/chart1.xml");
    for part in [
        r#"<c:logBase val="10"/><c:orientation val="maxMin"/>"#,
        r#"<c:crossesAt val="5"/>"#,
        r#"<a:prstDash val="dash"/>"#,
        r#"<c:dLblPos val="outEnd"/>"#,
        r#"<c:errBarType val="both"/><c:errValType val="percentage"/><c:noEndCap val="1"/>"#,
    ] {
        assert!(c1.contains(part), "{part} in {c1}");
    }
    let c3 = u.text("xl/charts/chart3.xml");
    assert!(c3.contains(r#"<c:errDir val="x"/>"#) && c3.contains("<c:f>Data!$C$2:$C$5</c:f>"), "{c3}");
}
