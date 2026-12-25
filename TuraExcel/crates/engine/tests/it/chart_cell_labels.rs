//! Chart labels taken from cells, and dates along the horizontal axis of a scatter chart.

use serde_json::{Value as Json, json};
use turaexcel_chart::{ApproxMeasure, Prim, render, resolve};
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};

use crate::saved_objects::{parts, run, zipped};

const CHART: &str = "xl/charts/chart1.xml";
const C15: &str = r#"xmlns:c15="http://schemas.microsoft.com/office/drawing/2012/chart""#;
const NAMES: [&str; 4] = ["Kick-off", "Design", "Review", "Launch"];

fn bytes_of(result: &Json) -> Vec<u8> {
    base64_decode(result["base64"].as_str().unwrap()).unwrap()
}

fn saved(s: &mut Session) -> Vec<u8> {
    bytes_of(&run(s, "file.saveBytes", json!({"format": "xlsx"})))
}

fn saved_chart(s: &mut Session) -> String {
    String::from_utf8(parts(&saved(s))[CHART].clone()).unwrap()
}

fn open(package: &[u8]) -> Session {
    let mut s = Session::new();
    run(&mut s, "file.open", json!({"name": "labels.xlsx", "base64": base64_encode(package)}));
    s
}

fn replaced(xml: &str, what: &str, with: &str) -> String {
    assert_eq!(xml.matches(what).count(), 1, "{what}: {xml}");
    xml.replace(what, with)
}

/// What every label says about itself, and that it shows its cell.
fn settings(extra: &str) -> String {
    format!(
        r#"<c:dLblPos val="r"/><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/><c:extLst><c:ext uri="{{CE6537A1-D6FC-4f65-9D91-7224C49458BB}}" {C15}>{extra}<c15:showDataLabelsRange val="1"/></c:ext></c:extLst>"#
    )
}

/// The label of point `i`: the fields it shows, one after the other.
fn label(i: usize, fields: &[&str]) -> String {
    let field = |f: &&str| format!(r#"<a:fld id="{{0000000{i}-0000-4000-8000-000000000000}}" type="{f}"><a:rPr/><a:pPr/><a:t>[{f}]</a:t></a:fld>"#);
    let fields = fields.iter().map(field).collect::<Vec<_>>().join("<a:r><a:rPr/><a:t>; </a:t></a:r>");
    format!(
        r#"<c:dLbl><c:idx val="{i}"/><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p>{fields}<a:endParaRPr lang="en-US"/></a:p></c:rich></c:tx>{}</c:dLbl>"#,
        settings("<c15:dlblFieldTable/>")
    )
}

/// A scatter chart of the steps of a plan, over dates, opened from a file where the labels of the
/// first three are the names in C2:C4; the label of the fourth was deleted. The horizontal axis
/// has the number format `format`, or that of its cells.
fn timeline(fields: &[&str], format: Option<&str>) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Plan"}));
    let days = [(45000, 10), (45100, 20), (45200, 15), (45300, 25)];
    let mut rows = vec![json!(["Day", "Height", "Step"])];
    rows.extend(days.iter().zip(NAMES).map(|((day, height), name)| json!([day, height, name])));
    run(&mut s, "range.setValues", json!({"range": "A1", "values": rows}));
    run(&mut s, "home.formatCells", json!({"range": "A2:A5", "style": {"numFmt": "yyyy-mm-dd"}}));
    run(&mut s, "insert.chart", json!({"range": "A1:B5", "type": "scatter", "at": "A8"}));

    let mut package = parts(&saved(&mut s));
    let mut xml = String::from_utf8(package[CHART].clone()).unwrap();
    let points: String = (0..3).map(|i| label(i, fields)).collect();
    let deleted = r#"<c:dLbl><c:idx val="3"/><c:delete val="1"/></c:dLbl>"#;
    xml = replaced(&xml, "<c:xVal>", &format!("<c:dLbls>{points}{deleted}{}</c:dLbls><c:xVal>", settings("")));
    let texts: String = NAMES.iter().enumerate().map(|(i, n)| format!(r#"<c:pt idx="{i}"><c:v>{n}</c:v></c:pt>"#)).collect();
    let range = format!(
        r#"<c15:datalabelsRange><c15:f>Plan!$C$2:$C$5</c15:f><c15:dlblRangeCache><c:ptCount val="4"/>{texts}</c15:dlblRangeCache></c15:datalabelsRange>"#
    );
    let range = format!(r#"<c:extLst><c:ext uri="{{02D57815-91ED-43cb-92C2-25804820EDAC}}" {C15}>{range}</c:ext></c:extLst></c:ser>"#);
    xml = replaced(&xml, "</c:ser>", &range);
    if let Some(format) = format {
        let linked = r#"<c:numFmt formatCode="General" sourceLinked="1"/>"#;
        assert!(xml.contains(linked), "{xml}");
        xml = xml.replacen(linked, &format!(r#"<c:numFmt formatCode="{format}" sourceLinked="0"/>"#), 1);
    }
    package.insert(CHART.into(), xml.into_bytes());
    open(&zipped(package))
}

fn prims(s: &Session) -> Vec<Prim> {
    let wb = &s.doc().unwrap().wb;
    let chart = &wb.sheet(0).unwrap().charts[0];
    render(chart, &resolve(wb, 0, chart), 600.0, 320.0, &ApproxMeasure)
}

fn texts(s: &Session) -> Vec<String> {
    let text = |p| if let Prim::Text { text, .. } = p { Some(text) } else { None };
    prims(s).into_iter().filter_map(text).collect()
}

/// The chart shows every text of `wanted` and none of `not`.
#[track_caller]
fn shows(s: &Session, wanted: &[&str], not: &[&str]) {
    let all = texts(s);
    for w in wanted {
        assert!(all.iter().any(|t| t == w), "{w} is missing: {all:?}");
    }
    for n in not {
        assert!(!all.iter().any(|t| t == n), "{n} is shown: {all:?}");
    }
}

#[test]
fn labels_show_their_cells_and_the_axis_shows_dates() {
    let mut s = timeline(&["CELLRANGE"], None);
    shows(&s, &["Kick-off", "Design", "Review", "2023-06-23"], &["Launch", "45100"]);
    // The names stand right of their points and the heights are only on the axis.
    let prims = prims(&s);
    let points: Vec<(f32, f32)> = prims.iter().filter_map(|p| if let Prim::Circle { cx, cy, .. } = p { Some((*cx, *cy)) } else { None }).collect();
    // (The legend's dot comes first.)
    assert_eq!(points.len(), 1 + NAMES.len());
    for (name, (px, py)) in NAMES.iter().zip(points.into_iter().skip(1)).take(3) {
        let place = prims.iter().find_map(|p| match p {
            Prim::Text { x, y, text, .. } if text == name => Some((*x, *y)),
            _ => None,
        });
        let (x, y) = place.unwrap();
        assert!(x > px && x - px < 60.0 && (y - py).abs() < 6.0, "{name} at {x}, {y}; its point at {px}, {py}");
    }
    // On paper as on screen: each name in its cell and beside its point, the last one only in its
    // cell.
    let pdf = bytes_of(&run(&mut s, "file.exportPdf", json!({})));
    let pdf = String::from_utf8_lossy(&pdf);
    let count = |t: &str| pdf.matches(&format!("({t}) Tj")).count();
    assert_eq!((count("Design"), count("Launch")), (2, 1));
    assert!(count("2023-06-23") == 2 && count("45100") == 0);
}

#[test]
fn an_axis_shows_dates_in_its_own_number_format() {
    shows(&timeline(&["CELLRANGE"], Some("d mmm")), &["23 Jun"], &["2023-06-23", "45100"]);
}

#[test]
fn dates_on_an_axis_count_from_the_first_day_of_the_workbook() {
    let mut package = parts(&saved(&mut timeline(&["CELLRANGE"], Some("yyyy-mm-dd"))));
    let book = String::from_utf8(package["xl/workbook.xml"].clone()).unwrap();
    let book = replaced(&book, "<workbookPr", r#"<workbookPr date1904="1""#);
    package.insert("xl/workbook.xml".into(), book.into_bytes());
    shows(&open(&zipped(package)), &["2027-06-24"], &["2023-06-23"]);
}

#[test]
fn a_label_can_show_the_values_after_the_text() {
    let s = timeline(&["CELLRANGE", "XVALUE", "YVALUE"], None);
    shows(&s, &["Kick-off; 2023-03-15; 10", "Design; 2023-06-23; 20"], &["Kick-off"]);
}

#[test]
fn labels_follow_their_cells_and_survive_a_save() {
    let mut s = timeline(&["CELLRANGE"], Some("d mmm"));
    run(&mut s, "cell.set", json!({"cell": "C3", "input": "Draft"}));
    shows(&s, &["Kick-off", "Draft"], &["Design"]);
    run(&mut s, "edit.undo", json!({}));
    shows(&s, &["Design"], &["Draft"]);
    run(&mut s, "edit.redo", json!({}));
    // The cells move, the sheet gets another name, and one cell is emptied.
    run(&mut s, "home.insertColumns", json!({"cols": "A:A"}));
    run(&mut s, "home.insertRows", json!({"rows": "1:1"}));
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Road map"}));
    run(&mut s, "cell.set", json!({"cell": "D5", "input": ""}));
    run(&mut s, "chart.set", json!({"title": "Steps"}));
    let wanted = ["Kick-off", "Draft", "23 Jun", "Steps"];
    shows(&s, &wanted, &["Review"]);
    let xml = saved_chart(&mut s);
    assert!(xml.contains("<c15:f>'Road map'!$D$3:$D$6</c15:f>"), "{xml}");
    assert!(xml.contains("<c:v>Draft</c:v>") && !xml.contains("<c:v>Design</c:v>"), "{xml}");
    assert_eq!(xml.matches("<a:rPr/><a:pPr/><a:t>[CELLRANGE]").count(), 3, "the labels are the ones of the file: {xml}");
    shows(&open(&saved(&mut s)), &wanted, &["Review"]);
}

#[test]
fn labels_are_written_without_the_chart_of_the_file() {
    let s = timeline(&["CELLRANGE", "YVALUE"], Some("d mmm"));
    let wanted = ["Kick-off; 10", "Design; 20", "Review; 15", "23 Jun"];
    shows(&s, &wanted, &["Launch; 25"]);
    let mut wb = (*s.doc().unwrap().wb).clone();
    wb.sheet_mut(0).unwrap().preserved = None;
    let bytes = turaexcel_engine::io::save_bytes(&wb, "labels.xlsx").unwrap();
    let xml = String::from_utf8(parts(&bytes)[CHART].clone()).unwrap();
    assert!(xml.contains("<c15:f>Plan!$C$2:$C$5</c15:f>") && xml.matches(r#"type="CELLRANGE""#).count() == 3, "{xml}");
    shows(&open(&bytes), &wanted, &["Launch; 25"]);
}

#[test]
fn labels_are_turned_off_and_on_like_others() {
    let mut s = timeline(&["CELLRANGE"], None);
    run(&mut s, "chart.set", json!({"dataLabels": true}));
    for s in [&open(&saved(&mut s)), &s] {
        shows(s, &["Kick-off", "Design"], &["Launch"]);
    }
    run(&mut s, "chart.set", json!({"dataLabels": false}));
    let xml = saved_chart(&mut s);
    assert!(!xml.contains("datalabelsRange") && !xml.contains("CELLRANGE"), "{xml}");
    for s in [&open(&saved(&mut s)), &s] {
        shows(s, &["2023-06-23"], &["Kick-off", "Design"]);
    }
    run(&mut s, "edit.undo", json!({}));
    shows(&s, &["Kick-off"], &[]);
}

#[test]
fn another_type_of_chart_keeps_the_labels() {
    let mut s = timeline(&["CELLRANGE"], None);
    for kind in ["column", "bar", "line", "area", "pie", "doughnut", "bubble"] {
        run(&mut s, "chart.set", json!({"type": kind}));
        for s in [&open(&saved(&mut s)), &s] {
            let all = texts(s);
            let shown = |name: &&str| all.iter().any(|t| t == name);
            assert!(NAMES.iter().take(3).all(shown) && !shown(&NAMES[3]), "{kind}: {all:?}");
        }
    }
}

#[test]
fn the_chart_of_a_copied_sheet_shows_the_cells_of_the_copy() {
    let mut s = timeline(&["CELLRANGE"], None);
    run(&mut s, "sheet.move", json!({"sheet": 0, "copy": true, "to": 0}));
    run(&mut s, "cell.set", json!({"sheet": 0, "cell": "C2", "input": "Start"}));
    shows(&s, &["Start"], &["Kick-off"]);
    let wb = &s.doc().unwrap().wb;
    let other = resolve(wb, 1, &wb.sheet(1).unwrap().charts[0]);
    assert_eq!(other.series[0].cell_labels.as_ref().unwrap().texts, ["Kick-off", "Design", "Review", ""]);
}
