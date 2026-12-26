//! Chart sheets of a file: TuraExcel doesn't show them, so a save has to bring them back in their
//! place, reading the cells they read as those are called now, and one that can't be kept is told.

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};

use crate::saved_objects::{attrs, consistent, parts, run, zipped};

const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CT: &str = "application/vnd.openxmlformats-officedocument";
const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const CHARTEX: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";

/// A bar chart of Data with a title from a cell, a limit on its axis and a colour.
fn chart() -> String {
    let text = |cells: &str, text: &str| {
        format!(r#"<c:strRef><c:f>{cells}</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{text}</c:v></c:pt></c:strCache></c:strRef>"#)
    };
    let (title, name) = (text("Data!$A$1", "Answers"), text("Data!$B$4", "Count"));
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="{CHART}" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{NS_R}"><c:chart><c:title><c:tx>{title}</c:tx></c:title><c:plotArea><c:layout/><c:barChart><c:barDir val="bar"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx>{name}</c:tx><c:spPr><a:solidFill><a:srgbClr val="FFC000"/></a:solidFill></c:spPr><c:cat><c:strRef><c:f>Data!$A$5:$A$7</c:f><c:strCache><c:ptCount val="3"/><c:pt idx="0"><c:v>Low</c:v></c:pt><c:pt idx="1"><c:v>High</c:v></c:pt><c:pt idx="2"><c:v>Unclear</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Data!$B$5:$B$7</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt><c:pt idx="2"><c:v>4</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling/><c:delete val="0"/><c:axPos val="l"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:max val="77"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="1"/></c:valAx></c:plotArea><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#
    )
}

/// The sheets Data, Summary (a chart sheet with `chart`) and Notes, and what else the chart sheet
/// refers to.
fn package(chart: &str, more: Option<(&str, &str, &str)>) -> Vec<u8> {
    let newer = chart.contains(CHARTEX);
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Data"}));
    run(&mut s, "range.setValues", json!({"range": "A4", "values": [["Answer", "Count"], ["Low", 1], ["High", 2], ["Unclear", 4]]}));
    run(&mut s, "cell.set", json!({"cell": "A1", "input": "Answers"}));
    run(&mut s, "home.insertSheet", json!({"name": "Notes"}));
    let saved = run(&mut s, "file.saveBytes", json!({"format": "xlsx"}));
    let mut parts = parts(&base64_decode(saved["base64"].as_str().unwrap()).unwrap());
    let mut edit = |name: &str, before: &str, add: &str| {
        let text = String::from_utf8(parts.remove(name).unwrap()).unwrap();
        assert_eq!(text.matches(before).count(), 1, "{before}: {text}");
        parts.insert(name.into(), text.replace(before, &format!("{add}{before}")).into_bytes());
    };
    let chart_type = if newer { "application/vnd.ms-office.chartex+xml".to_string() } else { format!("{CT}.drawingml.chart+xml") };
    edit(
        "[Content_Types].xml",
        "</Types>",
        &format!(
            r#"<Default Extension="vml" ContentType="{CT}.vmlDrawing"/><Override PartName="/xl/chartsheets/sheet1.xml" ContentType="{CT}.spreadsheetml.chartsheet+xml"/><Override PartName="/xl/drawings/drawing1.xml" ContentType="{CT}.drawing+xml"/><Override PartName="/xl/charts/chart1.xml" ContentType="{chart_type}"/>"#
        ),
    );
    edit("xl/workbook.xml", "<sheet name=\"Notes\"", r#"<sheet name="Summary" sheetId="77" r:id="rId77"/>"#);
    if newer {
        edit(
            "xl/workbook.xml",
            "<calcPr",
            r#"<definedNames><definedName name="_xlchart.v1.7" hidden="1">Data!$B$5:$B$7</definedName></definedNames>"#,
        );
    }
    edit(
        "xl/_rels/workbook.xml.rels",
        "</Relationships>",
        &format!(r#"<Relationship Id="rId77" Type="{NS_R}/chartsheet" Target="chartsheets/sheet1.xml"/>"#),
    );
    let rels = |list: &str| format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#);
    let (id, uri) = if newer {
        ("http://schemas.microsoft.com/office/2014/relationships/chartEx".to_string(), CHARTEX)
    } else {
        (format!("{NS_R}/chart"), CHART)
    };
    let (kind, target, data) = more.unwrap_or_default();
    let other = more.map(|_| format!(r#"<Relationship Id="rId2" Type="{NS_R}/{kind}" Target="/{target}"/>"#)).unwrap_or_default();
    let mut add = |name: &str, data: String| assert!(parts.insert(name.into(), data.into_bytes()).is_none(), "{name}");
    add(
        "xl/chartsheets/sheet1.xml",
        format!(
            r#"<chartsheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_R}"><sheetViews><sheetView workbookViewId="0"/></sheetViews><drawing r:id="rId1"/></chartsheet>"#
        ),
    );
    add(
        "xl/chartsheets/_rels/sheet1.xml.rels",
        rels(&format!(r#"<Relationship Id="rId1" Type="{NS_R}/drawing" Target="../drawings/drawing1.xml"/>{other}"#)),
    );
    add(
        "xl/drawings/drawing1.xml",
        format!(
            r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><xdr:absoluteAnchor><xdr:pos x="0" y="0"/><xdr:ext cx="9000000" cy="6000000"/><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart 1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm/><a:graphic><a:graphicData uri="{uri}"><c:chart xmlns:c="{uri}" xmlns:r="{NS_R}" r:id="rId1"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:absoluteAnchor></xdr:wsDr>"#
        ),
    );
    add("xl/drawings/_rels/drawing1.xml.rels", rels(&format!(r#"<Relationship Id="rId1" Type="{id}" Target="../charts/chart1.xml"/>"#)));
    add("xl/charts/chart1.xml", chart.to_string());
    if more.is_some() {
        add(target, data.to_string());
    }
    zipped(parts)
}

fn told(answer: &Json) -> String {
    answer["warnings"].as_array().into_iter().flatten().filter_map(Json::as_str).collect::<Vec<_>>().join("\n")
}

/// The opened workbook, and what opening it told.
fn open(package: &[u8]) -> (Session, String) {
    let mut s = Session::new();
    let opened = run(&mut s, "file.open", json!({"name": "summary.xlsx", "base64": base64_encode(package)}));
    (s, told(&opened))
}

/// A saved package: the names of its tabs, the chart sheet's chart, the workbook part and what
/// was told.
struct Saved {
    package: Vec<u8>,
    tabs: Vec<String>,
    chart: String,
    book: String,
    told: String,
}

fn saved(s: &mut Session) -> Saved {
    let saved = run(s, "file.saveBytes", json!({"format": "xlsx"}));
    let package = base64_decode(saved["base64"].as_str().unwrap()).unwrap();
    let parts = consistent(&package);
    let book = parts["xl/workbook.xml"].clone();
    let sheets = &book[book.find("<sheets>").unwrap()..book.find("</sheets>").unwrap()];
    let chart = parts.iter().find(|(n, _)| n.starts_with("xl/charts/") && n.ends_with(".xml")).map(|(_, x)| x.clone()).unwrap_or_default();
    Saved { package, tabs: attrs(sheets, "name").into_iter().map(str::to_string).collect(), chart, told: told(&saved), book }
}

/// The formulas of the title, the series' name, its categories and its values.
fn formulas(chart: &str) -> Vec<&str> {
    chart.split("<c:f>").skip(1).map(|f| &f[..f.find("</c:f>").unwrap()]).collect()
}

#[test]
fn a_chart_sheet_follows_its_source_sheet() {
    let (mut s, _) = open(&package(&chart(), None));
    let file = saved(&mut s);
    assert_eq!((file.tabs, file.chart, file.told.as_str()), (["Data", "Summary", "Notes"].map(String::from).to_vec(), chart(), ""));

    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Lists"}));
    let file = saved(&mut s);
    assert_eq!((file.tabs, file.told.as_str()), (["Lists", "Summary", "Notes"].map(String::from).to_vec(), ""));
    assert_eq!(file.chart.replace("Lists!", "Data!").split_once("?>").unwrap().1.trim(), chart().split_once("?>").unwrap().1);
    assert_eq!(formulas(&file.chart), ["Lists!$A$1", "Lists!$B$4", "Lists!$A$5:$A$7", "Lists!$B$5:$B$7"]);

    // Lines of the source sheet come and go, also within the ranges.
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    run(&mut s, "home.insertRows", json!({"rows": "2:3"}));
    run(&mut s, "home.insertColumns", json!({"columns": "A:A"}));
    run(&mut s, "home.deleteRows", json!({"rows": "8:8"}));
    run(&mut s, "cell.set", json!({"cell": "C8", "input": "9"}));
    // The second save starts from the saved file.
    let mut file = saved(&mut s);
    for _ in 0..2 {
        assert_eq!(formulas(&file.chart), ["Lists!$B$1", "Lists!$C$6", "Lists!$B$7:$B$8", "Lists!$C$7:$C$8"]);
        assert!(file.chart.contains("<c:v>9</c:v>") && !file.chart.contains("<c:v>High</c:v>"), "{}", file.chart);
        assert!(file.chart.contains(r#"<c:max val="77"/>"#) && file.chart.contains("FFC000"), "{}", file.chart);
        file = saved(&mut open(&file.package).0);
    }
    run(&mut s, "edit.undo", json!({"steps": 5}));
    assert_eq!(saved(&mut s).chart, chart(), "undone");
}

#[test]
fn a_chart_sheet_outlives_the_sheet_it_reads() {
    let (mut s, _) = open(&package(&chart(), None));
    run(&mut s, "home.deleteSheet", json!({"sheet": 0}));
    // The second save starts from the saved file.
    for _ in 0..2 {
        let file = saved(&mut s);
        assert_eq!((file.tabs.len(), file.told.as_str()), (2, ""), "{:?}", file.tabs);
        assert!(file.tabs.contains(&"Summary".to_string()));
        assert!(file.chart.contains("FFC000") && file.chart.contains("Answers"), "{}", file.chart);
        assert!(formulas(&file.chart).iter().all(|f| *f == "#REF!"), "{}", file.chart);
        s = open(&file.package).0;
    }
}

/// B31: a chart sheet keeps its place among the tabs when a sheet before it is deleted or one is
/// inserted before it, and undo puts it back.
#[test]
fn a_chart_sheet_keeps_its_place_among_the_tabs() {
    let (mut s, _) = open(&package(&chart(), None));
    run(&mut s, "home.deleteSheet", json!({"sheet": 0}));
    for _ in 0..2 {
        let file = saved(&mut s);
        assert_eq!(file.tabs, ["Summary", "Notes"].map(String::from).to_vec(), "after the delete");
        s = open(&file.package).0;
    }
    let (mut s, _) = open(&package(&chart(), None));
    run(&mut s, "home.insertSheet", json!({"name": "First", "before": 0}));
    assert_eq!(saved(&mut s).tabs, ["First", "Data", "Summary", "Notes"].map(String::from).to_vec(), "after the insert");
    run(&mut s, "home.deleteSheet", json!({"sheet": 1}));
    assert_eq!(saved(&mut s).tabs, ["First", "Summary", "Notes"].map(String::from).to_vec(), "after the delete");
    run(&mut s, "edit.undo", json!({"steps": 2}));
    assert_eq!(saved(&mut s).tabs, ["Data", "Summary", "Notes"].map(String::from).to_vec(), "undone");
}

#[test]
fn a_pivot_chart_on_a_chart_sheet_names_its_tables_sheet() {
    let pivot = chart().replace("<c:chart>", r#"<c:pivotSource><c:name>[Old.xlsx]Data!Table 1</c:name><c:fmtId val="3"/></c:pivotSource><c:chart>"#);
    let (mut s, _) = open(&package(&pivot, None));
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Lists"}));
    let chart = saved(&mut s).chart;
    assert!(chart.contains(r#"<c:name>[Old.xlsx]Lists!Table 1</c:name><c:fmtId val="3"/>"#), "{chart}");
}

/// The newer kinds of chart name their cells through hidden names of the workbook.
#[test]
fn a_waterfall_chart_on_a_chart_sheet_keeps_its_cells() {
    let chart = format!(
        r#"<cx:chartSpace xmlns:cx="{CHARTEX}"><cx:chartData><cx:data id="0"><cx:numDim type="val"><cx:f>_xlchart.v1.7</cx:f><cx:lvl ptCount="3"><cx:pt idx="0">1</cx:pt></cx:lvl></cx:numDim></cx:data></cx:chartData><cx:chart><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="waterfall"><cx:dataId val="0"/></cx:series></cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>"#
    );
    let (mut s, _) = open(&package(&chart, None));
    for (rename, cells) in [(None, "Data!$B$5:$B$7"), (Some("Lists"), "Lists!$B$5:$B$7")] {
        if let Some(name) = rename {
            run(&mut s, "sheet.rename", json!({"sheet": 0, "name": name}));
        }
        let file = saved(&mut s);
        assert!(file.tabs.contains(&"Summary".to_string()));
        let name = file.chart.split(['>', '<']).find(|t| t.starts_with("_xlchart")).unwrap();
        let at = file.book.find(&format!("\"{name}\"")).unwrap_or_else(|| panic!("{name}: {}", file.book));
        assert_eq!(file.book[at..].split(['>', '<']).nth(1), Some(cells));
        assert!(file.chart.contains("<cx:lvl "), "{}", file.chart);
    }
}

#[test]
fn a_chart_sheet_that_cannot_be_kept_is_told_on_opening_and_saving() {
    let (mut s, opening) = open(&package(&chart(), Some(("vmlDrawing", "xl/drawings/vmlDrawing1.vml", "<xml/>"))));
    assert!(opening.contains("chart sheet \"Summary\" was dropped"), "{opening}");
    let file = saved(&mut s);
    assert_eq!(file.tabs, ["Data", "Notes"]);
    assert!(file.told.contains("chart sheet \"Summary\""), "{}", file.told);
}

#[test]
fn a_chart_sheets_name_is_taken() {
    let (mut s, _) = open(&package(&chart(), None));
    for (id, p) in [("sheet.rename", json!({"sheet": 0, "name": "summary"})), ("home.insertSheet", json!({"name": "Summary"}))] {
        let refused = s.execute(id, p).unwrap_err().to_string();
        assert!(refused.contains("chart sheet"), "{id}: {refused}");
    }
    let file = saved(&mut s);
    assert_eq!((file.tabs.len(), file.chart), (3, chart()));
}

/// A chart sheet of one chart opens as a tab of its own holding that chart, which the chart
/// commands edit; the save writes the edit into the file's own chart XML.
#[test]
fn a_chart_sheet_opens_as_a_tab_with_its_chart_and_is_edited_like_one() {
    let (mut s, told) = open(&package(&chart(), None));
    assert_eq!(told, "");
    let wb = &s.doc().unwrap().wb;
    assert_eq!(wb.sheets.iter().map(|sh| sh.name.as_str()).collect::<Vec<_>>(), ["Data", "Summary", "Notes"]);
    let sheet = wb.sheet(1).unwrap();
    assert!(sheet.chart_sheet && sheet.charts.len() == 1 && sheet.cells.is_empty());
    assert_eq!(sheet.charts[0].series[0].values, "Data!$B$5:$B$7");
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "chart.set", json!({"legend": "right"}));
    let file = saved(&mut s);
    assert!(file.chart.contains(r#"<c:legendPos val="r"/>"#), "{}", file.chart);
    // What the model doesn't hold stays as the file had it.
    assert!(file.chart.contains(r#"<c:max val="77"/>"#) && file.chart.contains("FFC000"), "{}", file.chart);
    assert!(file.book.contains(r#"<sheet name="Summary""#), "{}", file.book);
}
