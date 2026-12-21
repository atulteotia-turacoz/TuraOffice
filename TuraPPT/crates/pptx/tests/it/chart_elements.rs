//! Add Chart Element's data label positions, callouts, error bars, lines and up/down bars, a
//! combo chart's secondary axis and hidden Office 2016 axes, as the chart part writes and reads them.
use craft_drawingml::chart::read::read_chart_xml;
use craft_drawingml::chart::write::{build_chartex, chart_xml, chart_xml_with_workbook_at};
use craft_drawingml::chart::{Chart, ChartType, ErrorBars};

fn round(c: &Chart) -> (String, Chart) {
    let xml = String::from_utf8(chart_xml(c).0).unwrap_or_default();
    let back = read_chart_xml(xml.as_bytes()).unwrap_or_default();
    (xml, back)
}

/// Data label positions are written where the chart type takes them, in schema order (after
/// `c:txPr`, before `c:showLegendKey`), and read back; a type without that position gets none.
#[test]
fn label_positions_round_trip_where_the_type_takes_them() {
    for (kind, pos) in [(ChartType::Column, "inBase"), (ChartType::Column, "outEnd"), (ChartType::Line, "t"), (ChartType::Pie, "bestFit")] {
        let mut c = Chart::sample(kind);
        c.data_labels = true;
        c.label_pos = Some(pos.into());
        let (xml, back) = round(&c);
        assert!(xml.contains(&format!(r#"<c:dLblPos val="{pos}"/><c:showLegendKey val="0"/>"#)), "{xml}");
        assert_eq!(back.label_pos.as_deref(), Some(pos), "{kind:?}");
        assert!(back.data_labels);
    }
    // A stacked column has no outside end, an area chart no positions at all.
    for kind in [ChartType::StackedColumn, ChartType::Area] {
        let mut c = Chart::sample(kind);
        c.data_labels = true;
        c.label_pos = Some("outEnd".into());
        let (xml, back) = round(&c);
        assert!(!xml.contains("c:dLblPos"), "{xml}");
        assert_eq!(back.label_pos, None);
    }
}

/// PowerPoint's Data Callout: category name and value in a callout shape, kept in `c15:spPr`.
#[test]
fn data_callouts_round_trip() {
    let mut c = Chart::sample(ChartType::Column);
    c.data_labels = true;
    c.label_callout = true;
    let (xml, back) = round(&c);
    assert!(xml.contains(r#"<c:showCatName val="1"/>"#) && xml.contains(r#"<a:prstGeom prst="wedgeRectCallout">"#), "{xml}");
    assert!(xml.contains(r#"<c:showBubbleSize val="0"/><c:extLst><c:ext uri="{CE6537A1-D6FC-4f65-9D91-7224C49458BB}""#), "{xml}");
    assert!(back.label_callout && back.data_labels);
    c.label_callout = false;
    assert!(!round(&c).1.label_callout);
}

/// A line chart's drop lines, high-low lines and up/down bars, in the order `c:lineChart`
/// takes them; an area chart takes drop lines only.
#[test]
fn line_chart_lines_and_up_down_bars_round_trip() {
    let mut c = Chart::sample(ChartType::Line);
    c.drop_lines = true;
    c.hi_low_lines = true;
    c.up_down_bars = true;
    let (xml, back) = round(&c);
    assert!(xml.contains("<c:dropLines/><c:hiLowLines/><c:upDownBars><c:gapWidth val=\"150\"/>"), "{xml}");
    assert!(xml.find("</c:upDownBars>") < xml.find("<c:marker val=\"1\"/>"), "{xml}");
    assert!(back.drop_lines && back.hi_low_lines && back.up_down_bars);
    assert_eq!(back.kind, ChartType::Line);
    let mut a = Chart::sample(ChartType::Area);
    a.drop_lines = true;
    a.hi_low_lines = true;
    let (xml, back) = round(&a);
    assert!(xml.contains("<c:dropLines/>") && !xml.contains("hiLowLines"), "{xml}");
    assert!(back.drop_lines && !back.hi_low_lines);
    // A line chart without them writes none.
    let (xml, back) = round(&Chart::sample(ChartType::Line));
    assert!(!xml.contains("dropLines") && !xml.contains("hiLowLines") && !xml.contains("upDownBars"), "{xml}");
    assert!(!back.drop_lines && !back.up_down_bars);
}

/// Error bars of every kind PowerPoint offers keep their type, amount, direction and end style.
#[test]
fn error_bar_kinds_round_trip() {
    for (val_type, bar_type, value, end_cap) in
        [("stdErr", "both", 1.0, true), ("percentage", "plus", 5.0, true), ("stdDev", "minus", 1.0, false), ("fixedVal", "both", 2.5, true)]
    {
        let mut c = Chart::sample(ChartType::Column);
        c.series[0].error_bars = Some(ErrorBars { bar_type: bar_type.into(), val_type: val_type.into(), value, end_cap, ..Default::default() });
        let back = round(&c).1;
        assert_eq!(back.series[0].error_bars, c.series[0].error_bars, "{val_type}");
    }
    let mut c = Chart::sample(ChartType::Line);
    let custom = ErrorBars { val_type: "cust".into(), plus: vec![Some(1.0), Some(2.0)], minus: vec![Some(0.5), None], ..Default::default() };
    c.series[1].error_bars = Some(custom.clone());
    assert_eq!(round(&c).1.series[1].error_bars, Some(custom));
    // A pie series takes none: `c:errBars` is not in its schema.
    let mut p = Chart::sample(ChartType::Pie);
    p.series[0].error_bars = Some(ErrorBars::default());
    assert!(!round(&p).0.contains("errBars"));
}

/// A combo chart's series on the secondary axis are saved in their own plot group on a second
/// pair of axes (the value axis on the right, crossing at the maximum), with its scale, and read
/// back on that axis.
#[test]
fn combo_secondary_axis_is_written() {
    let mut c = Chart::sample(ChartType::Combo);
    c.series[2].secondary_axis = true;
    c.y2_max = Some(10.0);
    c.y2_min = Some(0.0);
    c.y2_major = Some(2.0);
    c.y2_format = Some("0.0".into());
    c.y_major = Some(1.0);
    let (xml, back) = round(&c);
    assert_eq!(xml.matches("<c:valAx>").count(), 2, "{xml}");
    assert!(xml.contains(r#"<c:axId val="50003"/><c:axId val="50004"/></c:lineChart>"#), "{xml}");
    assert!(xml.contains(r#"<c:axPos val="r"/>"#) && xml.contains(r#"<c:crosses val="max"/>"#), "{xml}");
    assert_eq!(back.kind, ChartType::Combo);
    let secondary: Vec<bool> = back.series.iter().map(|s| s.secondary_axis).collect();
    assert_eq!(secondary, [false, false, true]);
    assert_eq!((back.y2_min, back.y2_max, back.y2_major, back.y2_format.as_deref()), (Some(0.0), Some(10.0), Some(2.0), Some("0.0")));
    assert_eq!(back.y_major, Some(1.0));
    let kinds: Vec<ChartType> = back.series.iter().map(|s| back.series_kind(s)).collect();
    assert_eq!(kinds, [ChartType::Column, ChartType::Column, ChartType::Line]);
    // Two line series on two axes stay a combo chart.
    let mut l = Chart::sample(ChartType::Combo);
    for s in &mut l.series {
        s.kind = Some(ChartType::Line);
    }
    l.series[0].secondary_axis = true;
    let back = round(&l).1;
    assert_eq!(back.kind, ChartType::Combo);
    assert_eq!(back.series.iter().map(|s| s.secondary_axis).collect::<Vec<_>>(), [true, false, false]);
}

/// Hidden axes of an Office 2016 chart (`cx:axis hidden="1"`) round-trip.
#[test]
fn chartex_hidden_axes_round_trip() {
    let mut c = Chart::sample(ChartType::Waterfall);
    c.x_hidden = true;
    let xml = String::from_utf8(build_chartex(&c)).unwrap_or_default();
    assert!(xml.contains(r#"<cx:axis id="0" hidden="1">"#) && xml.contains(r#"<cx:axis id="1">"#), "{xml}");
    let back = craft_drawingml::chart::chartex::read_chartex_xml(xml.as_bytes()).unwrap_or_default();
    assert!(back.x_hidden && !back.y_hidden);
    c.x_hidden = false;
    c.y_hidden = true;
    let back = craft_drawingml::chart::chartex::read_chartex_xml(&build_chartex(&c)).unwrap_or_default();
    assert!(!back.x_hidden && back.y_hidden);
}

/// A chart read from a workbook laid out from another corner keeps that block, and a rebuild
/// against it points the formulas there.
#[test]
fn the_data_block_is_read_and_formulas_follow_a_corner() {
    let mut c = Chart::sample(ChartType::Column);
    c.data_labels = false;
    let corner = craft_drawingml::chart::range::SheetRange { sheet: "Data 1".into(), c0: 2, r0: 4, c1: 2, r1: 4 };
    let xml = String::from_utf8(chart_xml_with_workbook_at(&c, "rId1", Some(&corner))).unwrap_or_default();
    assert!(xml.contains("<c:f>'Data 1'!$D$5</c:f>") && xml.contains("<c:f>'Data 1'!$C$6:$C$9</c:f>"), "{xml}");
    let back = read_chart_xml(xml.as_bytes()).unwrap_or_default();
    assert_eq!(back.data_range.as_deref(), Some("'Data 1'!$C$5:$F$9"));
}

mod ranges {
    use craft_drawingml::chart::range::{SheetRange, column_name, data_range, parse_cell, series_formulas};
    use craft_drawingml::chart::{Chart, Series, SeriesRefs};

    #[test]
    fn ranges_parse_and_print() {
        let r = SheetRange::parse("Sheet1!$B$2:$B$5").unwrap();
        assert_eq!((r.sheet.as_str(), r.c0, r.r0, r.c1, r.r1), ("Sheet1", 1, 1, 1, 4));
        assert_eq!(r.formula(), "Sheet1!$B$2:$B$5");
        let q = SheetRange::parse("'It''s data'!$AA$10").unwrap();
        assert_eq!((q.sheet.as_str(), q.c0, q.r0), ("It's data", 26, 9));
        assert_eq!(q.formula(), "'It''s data'!$AA$10");
        assert_eq!(q.plain(), "AA10:AA10");
        assert!(SheetRange::parse("Sheet1!$A:$A").is_none());
        assert!(SheetRange::parse("[1]Sheet1!$A$1").is_none());
        assert!(SheetRange::parse("Sheet1!$A$1,Sheet1!$B$1").is_none());
        assert_eq!(column_name(701), "ZZ");
        assert_eq!(parse_cell("XFD1048576"), Some((16_383, 1_048_575)));
        assert_eq!(parse_cell("XFE1"), None);
    }

    fn series(i: usize, col: &str) -> Series {
        Series {
            name: format!("S{i}"),
            refs: SeriesRefs {
                name: Some(format!("'Data'!${col}$3")),
                categories: Some("'Data'!$C$4:$C$7".into()),
                values: Some(format!("'Data'!${col}$4:${col}$7")),
                sizes: None,
            },
            ..Default::default()
        }
    }

    #[test]
    fn the_data_block_is_found_from_the_series_formulas() {
        let c = Chart { series: vec![series(0, "D"), series(1, "E")], ..Default::default() };
        assert_eq!(data_range(&c).map(|r| r.formula()).as_deref(), Some("Data!$C$3:$E$7"));
        let corner = data_range(&c).unwrap();
        let f = series_formulas(&corner, 2, 5);
        assert_eq!(f.name.as_deref(), Some("Data!$F$3"));
        assert_eq!(f.values.as_deref(), Some("Data!$F$4:$F$8"));
        assert_eq!(f.categories.as_deref(), Some("Data!$C$4:$C$8"));
        // A gap between series, or series in rows: not a block we can rewrite.
        let gap = Chart { series: vec![series(0, "D"), series(1, "F")], ..Default::default() };
        assert!(data_range(&gap).is_none());
        let mut rows = series(0, "D");
        rows.refs.values = Some("'Data'!$D$3:$G$3".into());
        assert!(data_range(&Chart { series: vec![rows], ..Default::default() }).is_none());
    }
}

/// Through the commands and a PPTX save and reopen: label places and callouts, error bars, a
/// line chart's lines and up/down bars, a combo chart's secondary axis, a funnel's hidden axis.
#[test]
fn chart_elements_survive_a_save_through_the_model() {
    use turappt_engine::Session;
    use turappt_model::{Presentation, ShapeKind};
    let chart = |d: &Presentation| -> turappt_model::Chart {
        d.slides
            .iter()
            .flat_map(|s| s.shapes.iter())
            .find_map(|sh| match &sh.kind {
                ShapeKind::Chart(c) => Some((**c).clone()),
                _ => None,
            })
            .expect("a chart")
    };
    let saved = |ty: &str, opts: &[serde_json::Value]| {
        let mut s = Session::with_new();
        s.execute("slide.new", &serde_json::json!({"layout": "blank"})).unwrap();
        s.execute("insert.chart", &serde_json::json!({"type": ty})).unwrap();
        let id = s.doc().unwrap().selection.shapes[0].0;
        for o in opts {
            let mut o = o.clone();
            o["id"] = serde_json::json!(id);
            s.execute("chart.options", &o).unwrap();
        }
        let before = chart(&s.doc().unwrap().doc);
        let after = chart(&turappt_pptx::import(&turappt_pptx::export(&s.doc().unwrap().doc).unwrap()).unwrap());
        (before, after)
    };
    let (_, c) = saved("column", &[serde_json::json!({"dataLabels": "insideEnd", "errorBars": "percentage", "errorDirection": "plus"})]);
    assert!(c.data_labels && c.label_pos.as_deref() == Some("inEnd"));
    let e = c.series[0].error_bars.clone().unwrap();
    assert_eq!((e.val_type.as_str(), e.value, e.bar_type.as_str()), ("percentage", 5.0, "plus"));
    let (_, c) = saved("line", &[serde_json::json!({"dataLabels": "callout", "highLowLines": true, "dropLines": true, "upDownBars": true})]);
    assert!(c.label_callout && c.hi_low_lines && c.drop_lines && c.up_down_bars);
    let (before, c) = saved("combo", &[serde_json::json!({"secondaryAxis": true, "series": 2})]);
    assert_eq!(c.kind, turappt_model::chart::ChartType::Combo);
    assert_eq!(c.series.iter().map(|s| s.secondary_axis).collect::<Vec<_>>(), [false, false, true]);
    assert_eq!(
        c.series.iter().map(|s| c.series_kind(s)).collect::<Vec<_>>(),
        before.series.iter().map(|s| before.series_kind(s)).collect::<Vec<_>>()
    );
    let (_, c) = saved("funnel", &[serde_json::json!({"categoryAxis": false})]);
    assert!(c.x_hidden);
}
