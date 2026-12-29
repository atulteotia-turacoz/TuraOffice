//! Combo, histogram, box and whisker, sunburst, stock and bubble charts (PEND-08): how each takes
//! its series from the data, that each draws, and that each comes back from .xlsx as Excel writes
//! it (classic `c:chart` for combo, bubble and stock; `cx:` chartex parts for the rest).

use serde_json::{Value as Json, json};
use turaexcel_engine::model::{Chart, ChartKind, Workbook};
use turaexcel_engine::{Session, io};

fn session(rows: Json) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    s
}

fn chart(s: &Session) -> Chart {
    s.doc().unwrap().wb.active().unwrap().charts.last().unwrap().clone()
}

fn sales() -> Session {
    session(json!([["Month", "Units", "Revenue", "Margin"], ["Jan", 10, 1200, 0.2], ["Feb", 14, 1500, 0.25], ["Mar", 9, 1100, 0.18]]))
}

fn prices(header: &[&str]) -> Session {
    let mut rows = vec![json!(std::iter::once("Day").chain(header.iter().copied()).collect::<Vec<_>>())];
    for (i, d) in ["Mon", "Tue", "Wed"].iter().enumerate() {
        let base = 10.0 + i as f64;
        let mut row = vec![json!(d)];
        for (k, _) in header.iter().enumerate() {
            row.push(json!(base + k as f64));
        }
        rows.push(Json::Array(row));
    }
    session(Json::Array(rows))
}

fn reopened(wb: &Workbook) -> (Workbook, Vec<String>) {
    let bytes = io::save_bytes(wb, "t.xlsx").unwrap();
    let zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
    let names = zip.file_names().filter_map(Result::ok).map(|n| n.to_string()).collect();
    (io::open_bytes("t.xlsx", &bytes).unwrap().0, names)
}

#[test]
fn combo_presets_and_per_series_settings() {
    let mut s = sales();
    s.execute("insert.chart", json!({"range": "A1:D4", "type": "combo", "subtype": "secondary"})).unwrap();
    let c = chart(&s);
    assert_eq!(c.kind, ChartKind::Combo);
    assert_eq!(c.series.iter().map(|x| x.secondary).collect::<Vec<_>>(), [false, true, true], "the lines go on the secondary axis");
    assert_eq!(c.series_kinds(), [ChartKind::ColumnClustered, ChartKind::Line, ChartKind::Line]);

    s.execute("insert.chart", json!({"range": "A1:D4", "type": "combo", "subtype": "stackedArea"})).unwrap();
    assert_eq!(chart(&s).series_kinds(), [ChartKind::AreaStacked, ChartKind::AreaStacked, ChartKind::ColumnClustered]);

    let per = json!([{"type": "column"}, {"type": "line", "subtype": "markers", "secondary": true}, {"type": "area"}]);
    s.execute("insert.chart", json!({"range": "A1:D4", "type": "combo", "series": per})).unwrap();
    let c = chart(&s);
    assert_eq!(c.series_kinds(), [ChartKind::ColumnClustered, ChartKind::LineMarkers, ChartKind::Area]);
    assert_eq!(c.series.iter().map(|x| x.secondary).collect::<Vec<_>>(), [false, true, false]);
    let (back, _) = reopened(&s.doc().unwrap().wb);
    let b = back.sheets[0].charts.last().unwrap();
    assert_eq!(b.kind, ChartKind::Combo);
    assert_eq!(b.series_kinds(), c.series_kinds(), "a combo's series types come back from .xlsx");
    assert_eq!(b.series.iter().map(|x| x.secondary).collect::<Vec<_>>(), [false, true, false], "and its secondary axis");

    // Change Chart Type to the secondary preset on an existing chart.
    let id = c.id;
    s.execute("chart.set", json!({"chart": id, "type": "combo", "subtype": "secondary"})).unwrap();
    assert_eq!(chart(&s).series.iter().map(|x| x.secondary).collect::<Vec<_>>(), [false, true, true]);
    assert!(s.execute("chart.set", json!({"chart": id, "type": "combo", "series": [{"type": "pie"}]})).is_err());
}

#[test]
fn stock_variants_take_their_columns_in_order() {
    let mut s = prices(&["Open", "High", "Low", "Close"]);
    let recs = s.execute("insert.chartRecommendations", json!({"range": "A1:E4"})).unwrap();
    assert_eq!(recs[0]["type"], "stock");
    assert_eq!(recs[0]["subtype"], "ohlc");
    s.execute("insert.chart", json!({"range": "A1:E4", "type": "stock", "subtype": "ohlc"})).unwrap();
    assert_eq!(chart(&s).series.len(), 4);
    s.execute("insert.chart", json!({"range": "A1:E4", "type": "stock", "subtype": "hlc"})).unwrap();
    assert_eq!(chart(&s).series.len(), 3, "high-low-close takes the first three columns");
    let id = chart(&s).id;
    let err = s.execute("chart.set", json!({"chart": id, "type": "stock", "subtype": "ohlc"})).unwrap_err().to_string();
    assert!(err.contains("exactly 4 series"), "{err}");

    let mut s = prices(&["High", "Low"]);
    let err = s.execute("insert.chart", json!({"range": "A1:C4", "type": "stock", "subtype": "hlc"})).unwrap_err().to_string();
    assert!(err.contains("high, low, close"), "{err}");
}

#[test]
fn bubble_pairs_each_y_column_with_its_sizes() {
    let mut s = session(json!([["X", "Y", "Size"], [1, 10, 3], [2, 20, 5], [3, 15, 9]]));
    let recs = s.execute("insert.chartRecommendations", json!({"range": "A1:C4"})).unwrap();
    assert!(recs.as_array().unwrap().iter().any(|r| r["type"] == "bubble"), "{recs}");
    s.execute("insert.chart", json!({"range": "A1:C4", "type": "bubble"})).unwrap();
    let c = chart(&s);
    assert_eq!(c.series.len(), 1);
    assert_eq!(c.series[0].categories.as_deref(), Some("Sheet1!$A$2:$A$4"), "the first column is X");
    assert_eq!(c.series[0].values, "Sheet1!$B$2:$B$4");
    assert_eq!(c.series[0].bubble_sizes.as_deref(), Some("Sheet1!$C$2:$C$4"));
    let (back, _) = reopened(&s.doc().unwrap().wb);
    let b = back.sheets[0].charts.last().unwrap();
    assert_eq!(b.kind, ChartKind::Bubble);
    assert_eq!(b.series[0].bubble_sizes, c.series[0].bubble_sizes);
}

#[test]
fn statistic_and_hierarchy_charts_are_chartex_parts() {
    let mut s = session(json!([["Score"], [3], [7], [8], [5], [9], [4], [6], [7]]));
    let recs = s.execute("insert.chartRecommendations", json!({"range": "A1:A9"})).unwrap();
    let types: Vec<&str> = recs.as_array().unwrap().iter().filter_map(|r| r["type"].as_str()).collect();
    assert!(types.contains(&"histogram") && types.contains(&"boxWhisker"), "{types:?}");
    s.execute("insert.chart", json!({"range": "A1:A9", "type": "histogram"})).unwrap();
    s.execute("insert.chart", json!({"range": "A1:A9", "type": "boxWhisker"})).unwrap();
    s.execute("range.setValues", json!({"range": "C1", "values": [["Region", "Sales"], ["East", 5], ["West", 7], ["North", 2]]})).unwrap();
    s.execute("insert.chart", json!({"range": "C1:D4", "type": "sunburst"})).unwrap();
    let (back, names) = reopened(&s.doc().unwrap().wb);
    let kinds: Vec<ChartKind> = back.sheets[0].charts.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [ChartKind::Histogram, ChartKind::BoxWhisker, ChartKind::Sunburst]);
    assert_eq!(names.iter().filter(|n| n.starts_with("xl/charts/chartEx")).count(), 3, "{names:?}");
}

#[test]
fn every_new_type_draws_in_the_view_and_in_pdf() {
    let mut s = sales();
    for (t, sub) in [("combo", "secondary"), ("histogram", ""), ("boxWhisker", ""), ("sunburst", ""), ("bubble", "")] {
        s.execute("insert.chart", json!({"range": "A1:D4", "type": t, "subtype": sub})).unwrap();
    }
    let mut p = prices(&["Open", "High", "Low", "Close"]);
    p.execute("insert.chart", json!({"range": "A1:E4", "type": "stock", "subtype": "ohlc"})).unwrap();
    for s in [&s, &p] {
        let wb = &s.doc().unwrap().wb;
        for c in &wb.sheets[0].charts {
            let data = turaexcel_chart::resolve(wb, 0, c);
            let prims = turaexcel_chart::render(c, &data, 400.0, 300.0, &turaexcel_chart::ApproxMeasure);
            assert!(prims.len() > 10, "{:?} draws its data ({} shapes)", c.kind, prims.len());
        }
    }
    // The PDF export draws charts with the same renderer.
    let r = s.execute("file.exportPdf", json!({})).unwrap();
    let bytes = io::base64_decode(r["base64"].as_str().unwrap()).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
}
