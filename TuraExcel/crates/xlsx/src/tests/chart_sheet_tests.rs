//! Chart sheets of the model: written as `<chartsheet>` parts with one absolutely placed chart, and
//! read back as chart sheets with their tab colour, zoom and page settings.

use std::sync::Arc;

use turaexcel_model::{Chart, ChartKind, Color, Orientation, Series, Sheet, Visibility, Workbook};

use crate::{read_xlsx, write_xlsx};

fn chart() -> Chart {
    Chart {
        id: 7,
        kind: ChartKind::ColumnClustered,
        title: Some("Sales".into()),
        series: vec![Series { categories: Some("Data!$A$2:$A$4".into()), values: "Data!$B$2:$B$4".into(), ..Default::default() }],
        gridlines: true,
        style: 2,
        hole_size: 75,
        anchor: turaexcel_model::Anchor { width: 912.0, height: 632.0, mode: turaexcel_model::AnchorMode::Absolute, ..Default::default() },
        ..super::chart_axis_options::line_chart(Default::default())
    }
}

#[test]
fn a_chart_sheet_is_written_as_one_and_read_back_with_its_settings() {
    let mut cs = Sheet::new_chart_sheet("Overview", chart());
    cs.tab_color = Some(Color::Rgb(0x00_B0_50));
    cs.zoom = 85;
    cs.print.header = "&CQuarterly sales".into();
    cs.print.margins[0] = 0.5;
    cs.visibility = Visibility::Hidden;
    let wb = Workbook { sheets: vec![Arc::new(Sheet::new("Data")), Arc::new(cs.clone()), Arc::new(Sheet::new("Notes"))], ..Default::default() };
    let bytes = write_xlsx(&wb).unwrap();
    let u = super::passthrough_tests::Unpacked::new(&bytes);
    u.assert_valid();
    let part = u.text("xl/chartsheets/sheet1.xml");
    for t in [
        "<sheetPr><tabColor rgb=\"FF00B050\"/></sheetPr>",
        "zoomScale=\"85\"",
        "<pageMargins left=\"0.5\"",
        "orientation=\"landscape\"",
        "<headerFooter><oddHeader>&amp;CQuarterly sales</oddHeader></headerFooter><drawing r:id=",
    ] {
        assert!(part.contains(t), "{t} in {part}");
    }
    // Worksheets keep their own numbering.
    let types = u.text("[Content_Types].xml");
    assert!(types.contains("/xl/worksheets/sheet2.xml\"") && !types.contains("/xl/worksheets/sheet3.xml\""), "{types}");
    let book = u.text("xl/workbook.xml");
    assert!(book.contains("<sheet name=\"Overview\" sheetId=\"2\" state=\"hidden\""), "{book}");

    let (back, rep) = read_xlsx(&bytes).unwrap();
    assert!(rep.warnings.is_empty(), "{:?}", rep.warnings);
    assert_eq!(back.sheets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Data", "Overview", "Notes"]);
    let got = back.sheet(1).unwrap();
    assert!(got.chart_sheet && got.charts.len() == 1);
    assert_eq!((got.tab_color, got.zoom, got.visibility), (cs.tab_color, 85, Visibility::Hidden));
    assert_eq!((got.print.header.as_str(), got.print.margins[0], got.print.orientation), ("&CQuarterly sales", 0.5, Orientation::Landscape));
    assert_eq!(got.charts[0].series[0].values, "Data!$B$2:$B$4");
    assert_eq!((got.charts[0].anchor.width.round(), got.charts[0].anchor.height.round()), (912.0, 632.0));
    // Saved again, the same parts.
    let again = super::passthrough_tests::Unpacked::new(&write_xlsx(&back).unwrap());
    assert_eq!(again.text("xl/chartsheets/sheet1.xml"), part);
}
