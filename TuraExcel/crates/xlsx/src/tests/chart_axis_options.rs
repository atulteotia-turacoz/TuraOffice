//! Display units, minor units, minor gridlines, tick marks, date axes and a line chart's up/down
//! bars, drop lines and high-low lines in saved charts.

use std::sync::Arc;

use turaexcel_model::{
    Anchor, AxisTicks, CategoryAxisType, Chart, ChartAxes, ChartKind, DateUnits, DisplayUnits, LegendPos, LineExtras, Series, Sheet, TickMark,
    TimeUnit, Workbook,
};

use crate::{read_xlsx, write_xlsx};

pub(super) fn line_chart(axes: ChartAxes) -> Chart {
    let series = |v: &str| Series { categories: Some("Data!$A$2:$A$5".into()), values: v.into(), ..Default::default() };
    Chart {
        id: 1,
        kind: ChartKind::Line,
        anchor: Anchor { width: 480.0, height: 300.0, ..Anchor::default() },
        title: Some("Leads".into()),
        series: vec![series("Data!$B$2:$B$5"), series("Data!$C$2:$C$5")],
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

fn round_trip(chart: Chart) -> (Chart, String) {
    let mut wb = Workbook::default();
    let mut s = Sheet::new("Data");
    s.charts = vec![chart];
    wb.sheets = vec![Arc::new(s)];
    let bytes = write_xlsx(&wb).unwrap();
    let xml = super::passthrough_tests::Unpacked::new(&bytes).text("xl/charts/chart1.xml");
    let (back, _) = read_xlsx(&bytes).unwrap();
    (back.sheets[0].charts[0].clone(), xml)
}

/// The places of `names` in `xml`, which must rise: the schema's order.
fn in_order(xml: &str, names: &[&str]) {
    let at: Vec<usize> = names.iter().map(|n| xml.find(n).unwrap_or_else(|| panic!("{n} in {xml}"))).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{names:?} out of order in {xml}");
}

#[test]
fn axis_options_and_line_extras_round_trip_in_schema_order() {
    let axes = ChartAxes {
        value_minor: Some(5.0),
        display_units: Some(DisplayUnits::Millions),
        minor_gridlines: true,
        value_ticks: AxisTicks { major: Some(TickMark::Cross), minor: Some(TickMark::Outside) },
        category_ticks: AxisTicks { major: Some(TickMark::Inside), minor: None },
        category_type: CategoryAxisType::Date,
        date_units: DateUnits { base: Some(TimeUnit::Months), major: Some((3.0, TimeUnit::Months)), minor: Some((1.0, TimeUnit::Months)) },
        lines: LineExtras { up_down_bars: Some(80), drop_lines: true, high_low_lines: true },
        ..Default::default()
    };
    let (back, xml) = round_trip(line_chart(axes.clone()));
    assert_eq!(back.axes, axes);
    // CT_LineChart, CT_DateAx and CT_ValAx sequences.
    in_order(&xml, &["</c:ser><c:dLbls>", "<c:dropLines/>", "<c:hiLowLines/>", "<c:upDownBars>", "<c:marker val"]);
    in_order(
        &xml,
        &[
            "<c:dateAx>",
            "<c:majorTickMark val=\"in\"/>",
            "<c:crossAx",
            "<c:auto val=\"0\"/>",
            "<c:baseTimeUnit val=\"months\"/>",
            "<c:majorUnit val=\"3\"/>",
            "<c:minorTimeUnit val=\"months\"/>",
            "</c:dateAx>",
        ],
    );
    in_order(
        &xml,
        &[
            "<c:valAx>",
            "<c:majorGridlines/>",
            "<c:minorGridlines/>",
            "<c:majorTickMark val=\"cross\"/>",
            "<c:minorTickMark val=\"out\"/>",
            "<c:crossBetween",
            "<c:minorUnit val=\"5\"/>",
            "<c:dispUnits>",
            "</c:valAx>",
        ],
    );
    // An automatic axis over dates with units is a date axis that Excel may turn into a text axis.
    let (back, xml) =
        round_trip(line_chart(ChartAxes { date_units: DateUnits { base: Some(TimeUnit::Days), ..Default::default() }, ..Default::default() }));
    assert!(xml.contains("<c:dateAx>") && xml.contains("<c:auto val=\"1\"/>"), "{xml}");
    assert_eq!((back.axes.category_type, back.axes.date_units.base), (CategoryAxisType::Automatic, Some(TimeUnit::Days)));
    // A text axis.
    let (back, xml) = round_trip(line_chart(ChartAxes { category_type: CategoryAxisType::Text, ..Default::default() }));
    assert!(xml.contains("<c:catAx>") && xml.contains("<c:auto val=\"0\"/>"), "{xml}");
    assert_eq!(back.axes.category_type, CategoryAxisType::Text);
    // Defaults: no tick marks, as drawn; nothing else written.
    let (back, xml) = round_trip(line_chart(ChartAxes::default()));
    assert!(back.axes.is_auto(), "{:?}", back.axes);
    assert!(
        xml.contains("<c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/>") && !xml.contains("dispUnits") && !xml.contains("upDownBars"),
        "{xml}"
    );
}
