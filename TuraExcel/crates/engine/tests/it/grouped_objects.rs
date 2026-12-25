//! Groups of objects another program drew: TuraExcel doesn't show them, so a save has to bring
//! them back whole, following the workbook's edits, and what it can't keep has to be told.

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};

use crate::saved_objects::{attrs, consistent, parts, run, zipped};

const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n not really a picture";
const SOURCE: &str = "PROBAST summary";

/// A column chart of two separate areas of the second sheet, with a limit on its axis and a
/// colour the model doesn't hold.
fn chart(title: &str) -> String {
    let series = format!(
        r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:spPr><a:solidFill><a:srgbClr val="FFC000"/></a:solidFill></c:spPr><c:cat><c:strRef><c:f>('{SOURCE}'!$C$4:$D$4,'{SOURCE}'!$F$4)</c:f><c:strCache><c:ptCount val="3"/><c:pt idx="0"><c:v>Low</c:v></c:pt><c:pt idx="1"><c:v>High</c:v></c:pt><c:pt idx="2"><c:v>Unclear</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>('{SOURCE}'!$C$5:$D$5,'{SOURCE}'!$F$5)</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt><c:pt idx="2"><c:v>4</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>"#
    );
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{NS_R}"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>{title}</a:t></a:r></a:p></c:rich></c:tx></c:title><c:plotArea><c:layout/><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{series}<c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling/><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:max val="77"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:crossAx val="1"/></c:valAx></c:plotArea><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#
    )
}

fn frame(id: u32, rel: &str) -> String {
    format!(
        r#"<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="{id}" name="Chart {id}"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="{rel}"/></a:graphicData></a:graphic></xdr:graphicFrame>"#
    )
}

fn group(id: u32, members: &str) -> String {
    format!(
        r#"<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id="{id}" name="Group {id}"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="200" cy="200"/><a:chOff x="0" y="0"/><a:chExt cx="200" cy="200"/></a:xfrm></xdr:grpSpPr>{members}</xdr:grpSp>"#
    )
}

fn anchored(object: &str) -> String {
    format!(
        "<xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>9525</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>19050</xdr:rowOff></xdr:from><xdr:to><xdr:col>8</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>20</xdr:row><xdr:rowOff>38100</xdr:rowOff></xdr:to>{object}<xdr:clientData/></xdr:twoCellAnchor>"
    )
}

const TEXT_BOX: &str = r#"<xdr:sp macro="" textlink="'PROBAST summary'!$C$5"><xdr:nvSpPr><xdr:cNvPr id="3" name="TextBox 3"><a:hlinkClick r:id="rId5"/></xdr:cNvPr><xdr:cNvSpPr txBox="1"/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr/><a:p><a:r><a:t>Risk &amp; bias</a:t></a:r></a:p></xdr:txBody></xdr:sp>"#;
const PIC: &str = r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="6" name="Picture 6"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId3"/></xdr:blipFill><xdr:spPr/></xdr:pic>"#;

/// Two charts, a picture and a text box, the second chart and the picture in a group of their own.
fn nested() -> String {
    anchored(&group(2, &format!("{}{TEXT_BOX}{}", frame(4, "rId1"), group(5, &format!("{}{PIC}", frame(7, "rId2"))))))
}

/// A workbook whose first sheet has `drawing`, and whose second the cells the charts read.
fn package(drawing: &str) -> Vec<u8> {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Charts"}));
    run(&mut s, "home.insertSheet", json!({"name": SOURCE}));
    run(&mut s, "range.setValues", json!({"range": "C4", "values": [["Low", "High", null, "Unclear"], [1, 2, null, 4]]}));
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    run(&mut s, "cell.set", json!({"cell": "A1", "input": "Report"}));
    let saved = run(&mut s, "file.saveBytes", json!({"format": "xlsx"}));
    let mut parts = parts(&base64_decode(saved["base64"].as_str().unwrap()).unwrap());
    let mut edit = |name: &str, before: &str, add: &str| {
        let text = String::from_utf8(parts.remove(name).unwrap()).unwrap();
        assert_eq!(text.matches(before).count(), 1, "{before}: {text}");
        parts.insert(name.into(), text.replace(before, &format!("{add}{before}")).into_bytes());
    };
    let chart_type = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
    let types = format!(
        r#"<Default Extension="png" ContentType="image/png"/><Override PartName="/xl/charts/chart1.xml" ContentType="{chart_type}"/><Override PartName="/xl/charts/chart2.xml" ContentType="{chart_type}"/><Override PartName="/xl/charts/style1.xml" ContentType="application/vnd.ms-office.chartstyle+xml"/><Override PartName="/xl/drawings/drawing1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>"#
    );
    edit("[Content_Types].xml", "</Types>", &types);
    edit("xl/worksheets/sheet1.xml", "</worksheet>", &format!(r#"<drawing xmlns:r="{NS_R}" r:id="rId1"/>"#));
    let rels = |list: &[(&str, &str, &str)]| {
        let list: String = list
            .iter()
            .map(|(id, kind, target)| {
                let kind = if kind.contains("://") { kind.to_string() } else { format!("{NS_R}/{kind}") };
                let mode = if target.contains("://") { r#" TargetMode="External""# } else { "" };
                format!(r#"<Relationship Id="{id}" Type="{kind}" Target="{target}"{mode}/>"#)
            })
            .collect();
        format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#).into_bytes()
    };
    let mut add = |name: &str, data: Vec<u8>| assert!(parts.insert(name.into(), data).is_none(), "{name}");
    add("xl/worksheets/_rels/sheet1.xml.rels", rels(&[("rId1", "drawing", "../drawings/drawing1.xml")]));
    add(
        "xl/drawings/_rels/drawing1.xml.rels",
        rels(&[
            ("rId1", "chart", "../charts/chart1.xml"),
            ("rId2", "chart", "../charts/chart2.xml"),
            ("rId3", "image", "../media/image1.png"),
            ("rId4", "chart", "../charts/missing.xml"),
            ("rId5", "hyperlink", "https://example.com/method"),
        ]),
    );
    add(
        "xl/drawings/drawing1.xml",
        format!(r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{NS_R}">{drawing}</xdr:wsDr>"#)
            .into_bytes(),
    );
    add("xl/charts/chart1.xml", chart("Development").into_bytes());
    add("xl/charts/chart2.xml", chart("Validation").into_bytes());
    let style = "http://schemas.microsoft.com/office/2011/relationships/chartStyle";
    add("xl/charts/_rels/chart1.xml.rels", rels(&[("rId1", style, "style1.xml")]));
    add("xl/charts/style1.xml", br#"<cs:chartStyle xmlns:cs="http://schemas.microsoft.com/office/drawing/2012/chartStyle" id="201"/>"#.to_vec());
    add("xl/media/image1.png", PICTURE.to_vec());
    zipped(parts)
}

/// The opened workbook, and what opening it told.
fn opened(drawing: &str) -> (Session, String) {
    open(&package(drawing))
}

fn open(package: &[u8]) -> (Session, String) {
    let mut s = Session::new();
    let opened = run(&mut s, "file.open", json!({"name": "groups.xlsx", "base64": base64_encode(package)}));
    let told = opened["warnings"].as_array().into_iter().flatten().filter_map(Json::as_str).collect::<Vec<_>>().join("\n");
    (s, told)
}

/// A saved package: its drawing, the charts the drawing leads to in order, and what was told.
struct Saved {
    package: Vec<u8>,
    drawing: String,
    charts: Vec<String>,
    told: Vec<String>,
}

fn saved(s: &mut Session) -> Saved {
    let saved = run(s, "file.saveBytes", json!({"format": "xlsx"}));
    let package = base64_decode(saved["base64"].as_str().unwrap()).unwrap();
    let parts = consistent(&package);
    let drawing = parts.get("xl/drawings/drawing1.xml").cloned().unwrap_or_default();
    let rels = parts.get("xl/drawings/_rels/drawing1.xml.rels").cloned().unwrap_or_default();
    let ids = drawing.split("<c:chart ").skip(1).map(|c| attrs(&format!(" {c}"), "r:id")[0].to_string());
    let charts = ids
        .map(|id| {
            let rel = rels.split("<Relationship ").find(|r| r.contains(&format!("Id=\"{id}\""))).unwrap();
            let target = attrs(&format!(" {rel}"), "Target")[0].rsplit('/').next().unwrap().to_string();
            parts[&format!("xl/charts/{target}")].clone()
        })
        .collect();
    let told = saved["warnings"].as_array().into_iter().flatten().filter_map(Json::as_str).map(str::to_string).collect();
    Saved { package, drawing, charts, told }
}

fn formulas(chart: &str) -> Vec<&str> {
    chart.split("<c:f>").skip(1).map(|f| &f[..f.find("</c:f>").unwrap()]).collect()
}

/// The rows of the top left and bottom right corners of the first anchor.
fn rows(drawing: &str) -> Vec<u32> {
    drawing.split("<xdr:row>").skip(1).take(2).map(|r| r[..r.find('<').unwrap()].parse().unwrap()).collect()
}

#[test]
fn a_group_nobody_edited_is_saved_with_everything_in_it() {
    let (mut s, told) = opened(&nested());
    for part in ["Charts", "group", "Development", "Validation", "kept"] {
        assert!(told.contains(part), "{part}: {told}");
    }
    // The second save starts from the saved file.
    for _ in 0..2 {
        let file = saved(&mut s);
        assert_eq!(file.told, Vec::<String>::new());
        // The group declares the namespaces that the drawing's root doesn't.
        let drawing = ["http://schemas.openxmlformats.org/drawingml/2006/main", NS_R]
            .iter()
            .zip(["a", "r"])
            .fold(file.drawing.clone(), |x, (ns, p)| x.replacen(&format!(" xmlns:{p}=\"{ns}\""), "", 1));
        assert!(drawing.contains(&nested()), "{drawing}");
        assert_eq!(file.charts, [chart("Development"), chart("Validation")]);
        let parts = parts(&file.package);
        assert!(parts.values().any(|data| data == PICTURE), "the picture");
        assert!(parts.values().any(|data| data.ends_with(b"id=\"201\"/>")), "the chart's style part");
        s = open(&file.package).0;
    }
}

#[test]
fn the_charts_in_a_group_follow_their_cells_and_sheet() {
    let (mut s, _) = opened(&nested());
    // A protected sheet holds the group; the edits are on the other one.
    run(&mut s, "review.protectSheet", json!({}));
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "cell.set", json!({"cell": "F5", "input": "9"}));
    run(&mut s, "home.insertRows", json!({"rows": "2:2"}));
    run(&mut s, "sheet.rename", json!({"sheet": 1, "name": "Risk"}));
    let file = saved(&mut s);
    assert_eq!(file.charts.len(), 2);
    for chart in &file.charts {
        assert_eq!(formulas(chart), ["(Risk!$C$5:$D$5,Risk!$F$5)", "(Risk!$C$6:$D$6,Risk!$F$6)"]);
        assert!(chart.contains("<c:v>9</c:v>") && !chart.contains("<c:v>4</c:v>"), "{chart}");
        assert!(chart.contains(r#"<c:max val="77"/>"#) && chart.contains("FFC000"), "{chart}");
    }
    assert!(file.drawing.contains("textlink=\"Risk!$C$6\""), "{}", file.drawing);
    run(&mut s, "edit.undo", json!({"steps": 3}));
    assert_eq!(saved(&mut s).charts[1], chart("Validation"), "undone");
    // Without their sheet the charts are still there.
    run(&mut s, "home.deleteSheet", json!({"sheet": 1}));
    let file = saved(&mut s);
    assert_eq!(file.charts.len(), 2);
    assert!(file.charts.iter().all(|c| formulas(c).iter().all(|f| f.contains("#REF!"))), "{:?}", file.charts);
}

/// The charts of a group on a protected sheet, whose formulas read the sheet that is renamed, with
/// labels taken from that sheet's cells. Those of the second chart are empty to begin with.
#[test]
fn labels_from_cells_in_a_group_follow_their_cells_and_sheet() {
    const C15: &str = "http://schemas.microsoft.com/office/drawing/2012/chart";
    let mut package = parts(&package(&nested()));
    let points: String = ["First", "Second"].iter().enumerate().map(|(i, t)| format!(r#"<c:pt idx="{i}"><c:v>{t}</c:v></c:pt>"#)).collect();
    for (name, cells, points) in [("chart1", "$C$8:$E$8", points.as_str()), ("chart2", "$C$9:$E$9", "")] {
        let name = format!("xl/charts/{name}.xml");
        let labels = format!(
            r#"<c:dLbls><c:showVal val="0"/><c:extLst><c:ext uri="{{CE6537A1-D6FC-4f65-9D91-7224C49458BB}}" xmlns:c15="{C15}"><c15:showDataLabelsRange val="1"/></c:ext></c:extLst></c:dLbls>"#
        );
        let range = format!(
            r#"<c:extLst><c:ext uri="{{02D57815-91ED-43cb-92C2-25804820EDAC}}" xmlns:c15="{C15}"><c15:datalabelsRange><c15:f>'{SOURCE}'!{cells}</c15:f><c15:dlblRangeCache><c:ptCount val="3"/>{points}</c15:dlblRangeCache></c15:datalabelsRange></c:ext></c:extLst>"#
        );
        let xml = String::from_utf8(package.remove(&name).unwrap()).unwrap();
        package.insert(name, xml.replace("<c:cat>", &format!("{labels}<c:cat>")).replace("</c:ser>", &format!("{range}</c:ser>")).into());
    }
    let (mut s, _) = open(&zipped(package));
    run(&mut s, "cell.set", json!({"cell": "A2", "input": format!("='{SOURCE}'!C5")}));
    run(&mut s, "cell.set", json!({"sheet": 1, "cell": "C8", "input": "First"}));
    run(&mut s, "cell.set", json!({"sheet": 1, "cell": "D8", "input": "Second"}));
    let mut s = open(&saved(&mut s).package).0;
    run(&mut s, "review.protectSheet", json!({}));
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "home.insertRows", json!({"rows": "2:2"}));
    run(&mut s, "sheet.rename", json!({"sheet": 1, "name": "Risk"}));
    run(&mut s, "cell.set", json!({"cell": "D9", "input": "Other"}));
    run(&mut s, "cell.set", json!({"cell": "C10", "input": "New"}));
    // The second save starts from the saved file.
    for _ in 0..2 {
        let file = saved(&mut s);
        let [one, two] = &file.charts[..] else { panic!("{:?}", file.charts) };
        assert!(one.contains("<c15:f>Risk!$C$9:$E$9</c15:f>") && two.contains("<c15:f>Risk!$C$10:$E$10</c15:f>"), "{one}\n{two}");
        assert!(one.contains("<c:v>First</c:v>") && one.contains("<c:v>Other</c:v>") && !one.contains("<c:v>Second</c:v>"), "{one}");
        assert!(two.contains(r#"<c:ptCount val="3"/><c:pt idx="0"><c:v>New</c:v></c:pt></c15:dlblRangeCache>"#), "{two}");
        assert_eq!(formulas(one)[1], "(Risk!$C$6:$D$6,Risk!$F$6)");
        assert_eq!(s.doc().unwrap().wb.sheet(0).unwrap().value(turaexcel_core::CellRef::new(1, 0)).display(), "1");
        s = open(&file.package).0;
    }
}

#[test]
fn a_group_moves_with_the_rows_it_is_on() {
    let (mut s, _) = opened(&nested());
    run(&mut s, "home.insertRows", json!({"rows": "2:4"}));
    assert_eq!(rows(&saved(&mut s).drawing), [7, 23]);
    run(&mut s, "home.insertRows", json!({"rows": "15:15"}));
    assert_eq!(rows(&saved(&mut s).drawing), [7, 24], "it grows with a row inside it");
    // The row under its top edge goes: it starts at the row that takes its place.
    run(&mut s, "home.deleteRows", json!({"rows": "8:8"}));
    let drawing = saved(&mut s).drawing;
    assert_eq!(rows(&drawing), [7, 23]);
    assert!(drawing.contains("<xdr:row>7</xdr:row><xdr:rowOff>0</xdr:rowOff>"), "{drawing}");
    // A group that moves without changing its size, and one that stays where it is.
    for (edit_as, want) in [("oneCell", [7, 23]), ("absolute", [4, 20])] {
        let (mut s, _) = opened(&nested().replacen("<xdr:twoCellAnchor>", &format!("<xdr:twoCellAnchor editAs=\"{edit_as}\">"), 1));
        run(&mut s, "home.insertRows", json!({"rows": "1:3"}));
        run(&mut s, "home.insertRows", json!({"rows": "15:15"}));
        assert_eq!(rows(&saved(&mut s).drawing), want, "{edit_as}");
    }
}

/// The objects TuraExcel writes itself share the drawing with the groups.
#[test]
fn a_group_and_other_objects_share_one_drawing() {
    let loose = anchored(&frame(2, "rId2"));
    let drawing =
        format!("{}{loose}", anchored(&group(3, &format!("{}{TEXT_BOX}", frame(4, "rId1"))).replace("id=\"3\" name=\"T", "id=\"9\" name=\"T")));
    let (mut s, _) = opened(&drawing);
    assert_eq!(s.doc().unwrap().wb.sheet(0).unwrap().charts.len(), 1);
    run(&mut s, "insert.chart", json!({"range": "A1:A3", "type": "column"}));
    run(&mut s, "insert.shape", json!({"kind": "rectangle", "at": "B2"}));
    let file = saved(&mut s);
    assert_eq!(file.charts.len(), 3);
    assert!(file.charts.iter().any(|c| *c == chart("Development")) && file.charts.iter().any(|c| *c == chart("Validation")));
    assert!(file.drawing.find("<xdr:grpSp>") < file.drawing.find("Chart 2\""), "the group is still behind the chart: {}", file.drawing);
}

#[test]
fn what_a_group_cannot_keep_is_told_on_opening_and_saving() {
    // A chart whose part isn't in the file.
    let (mut s, told) = opened(&anchored(&group(2, &format!("{}{}", frame(4, "rId1"), frame(5, "rId4")))));
    assert!(told.contains("group") && told.contains("dropped") && told.contains("Development"), "{told}");
    let file = saved(&mut s);
    assert!(!file.drawing.contains("grpSp"));
    assert!(file.told.len() == 1 && file.told[0].contains("Development") && file.told[0].contains("Charts"), "{:?}", file.told);
    // A slicer, which TuraExcel writes itself: the rest of the group stays.
    let slicer = r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:sle15="http://schemas.microsoft.com/office/drawing/2012/slicer" Requires="sle15"><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="8" name="Region"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/drawing/2010/slicer"><sle:slicer xmlns:sle="http://schemas.microsoft.com/office/drawing/2010/slicer" name="Region"/></a:graphicData></a:graphic></xdr:graphicFrame></mc:Choice><mc:Fallback/></mc:AlternateContent>"#;
    let (mut s, told) = opened(&anchored(&group(2, &format!("{}{slicer}", frame(4, "rId1")))));
    assert!(told.contains("slicer \"Region\""), "{told}");
    let file = saved(&mut s);
    assert_eq!(file.charts, [chart("Development")]);
    assert!(!file.drawing.contains("slicer"), "{}", file.drawing);
    assert!(file.told.len() == 1 && file.told[0].contains("slicer \"Region\""), "{:?}", file.told);
    // A copy of the sheet has no group, and says so.
    let copied = run(&mut s, "sheet.move", json!({"sheet": 0, "copy": true, "to": 1}));
    assert!(copied["warnings"][0].as_str().is_some_and(|w| w.contains("group")), "{copied}");
    assert_eq!(saved(&mut s).charts.len(), 1);
}

/// The newer kinds of chart name their cells through hidden names of the workbook.
#[test]
fn a_waterfall_chart_in_a_group_keeps_its_cells() {
    let uri = "http://schemas.microsoft.com/office/drawing/2014/chartex";
    let waterfall = frame(4, "rId1").replace("http://schemas.openxmlformats.org/drawingml/2006/chart", uri);
    let mut parts = parts(&package(&anchored(&group(2, &format!("{}{TEXT_BOX}", waterfall)))));
    let mut edit = |name: &str, from: &str, to: &str| {
        let text = String::from_utf8(parts.remove(name).unwrap()).unwrap();
        assert!(text.contains(from), "{from}: {text}");
        parts.insert(name.into(), text.replacen(from, to, 1).into_bytes());
    };
    edit("xl/drawings/_rels/drawing1.xml.rels", &format!("{NS_R}/chart"), "http://schemas.microsoft.com/office/2014/relationships/chartEx");
    edit("[Content_Types].xml", "application/vnd.openxmlformats-officedocument.drawingml.chart+xml", "application/vnd.ms-office.chartex+xml");
    edit(
        "xl/workbook.xml",
        "</sheets>",
        &format!("</sheets><definedNames><definedName name=\"_xlchart.v1.7\" hidden=\"1\">'{SOURCE}'!$C$5:$F$5</definedName></definedNames>"),
    );
    parts.insert(
        "xl/charts/chart1.xml".into(),
        format!(r#"<cx:chartSpace xmlns:cx="{uri}"><cx:chartData><cx:data id="0"><cx:numDim type="val"><cx:f dir="row">_xlchart.v1.7</cx:f><cx:lvl ptCount="4"><cx:pt idx="0">1</cx:pt></cx:lvl></cx:numDim></cx:data></cx:chartData><cx:chart><cx:title/><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="waterfall"><cx:dataId val="0"/></cx:series></cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>"#).into(),
    );
    let (mut s, told) = open(&zipped(parts));
    assert!(told.contains("\"Chart 4\""), "named by the drawing: {told}");
    let written = |s: &mut Session| {
        let parts = consistent(&saved(s).package);
        let chart = parts.iter().find(|(n, _)| n.starts_with("xl/charts/chartEx") && n.ends_with(".xml")).unwrap().1.clone();
        let name = chart[chart.find("_xlchart").unwrap()..].split('<').next().unwrap().to_string();
        let book = &parts["xl/workbook.xml"];
        let at = book.find(&format!("\"{name}\"")).unwrap();
        let cells = book[at..].split(['>', '<']).nth(1).unwrap().to_string();
        (cells, chart.contains("<cx:lvl "), chart.contains(r#"dir="row""#))
    };
    assert_eq!(written(&mut s), (format!("'{SOURCE}'!$C$5:$F$5"), true, true));
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "home.insertRows", json!({"rows": "2:2"}));
    run(&mut s, "sheet.rename", json!({"sheet": 1, "name": "Risk"}));
    assert_eq!(written(&mut s), ("Risk!$C$6:$F$6".into(), true, true));
    run(&mut s, "cell.set", json!({"cell": "F6", "input": "9"}));
    assert!(!written(&mut s).1, "values that are out of date are left out");
}
