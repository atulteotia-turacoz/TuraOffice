//! What the drawing says of a chart beside the chart itself: the description, the flags and the
//! locks of its frame. A save keeps them, and hidden objects and those that don't print are left out
//! where they should be.

use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::io::base64_decode;

use crate::drawn_objects::{RECT, id_of, open, package, part, plain, saved, shape, stacked, two_cell};
use crate::option_buttons::{Control, with_controls};
use crate::saved_objects::{parts, run, zipped};

const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const MACRO: &str = r#"macro="[0]!Report" fPublished="1""#;
/// What `xdr:cNvPr` has after its id, and what is in it.
const SAID: &str = r#"name="Costs" descr="Costs &amp; &quot;gains&quot;" title="By month" hidden="1""#;
const DECORATIVE: &str = r#"<a:extLst><a:ext uri="{C183D7F6-B498-43B3-948B-1728B52AA6E4}"><adec:decorative xmlns:adec="http://schemas.microsoft.com/office/drawing/2017/decorative" val="1"/></a:ext></a:extLst>"#;
const LOCKS: &str = r#"<xdr:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1" noMove="1"/></xdr:cNvGraphicFramePr>"#;
const CLIENT: &str = r#" fLocksWithSheet="0" fPrintsWithSheet="0""#;
const ABSOLUTE: &str = r#" editAs="absolute""#;

fn properties(said: &str, inside: &str, locks: &str) -> String {
    format!(r#"<xdr:nvGraphicFramePr><xdr:cNvPr id="7" {said}>{inside}</xdr:cNvPr>{locks}</xdr:nvGraphicFramePr>"#)
}

/// An anchor with a chart, its frame and what says how it goes with the sheet.
fn chart(attrs: &str, properties: &str, client: &str) -> String {
    let frame = format!(
        r#"<xdr:graphicFrame {attrs}>{properties}<xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="{CHART}"><c:chart xmlns:c="{CHART}" r:id="rId4"/></a:graphicData></a:graphic></xdr:graphicFrame>"#
    );
    two_cell(ABSOLUTE, [1, 0, 2, 0], [4, 0, 12, 0], &frame, client)
}

/// What the only object called `name` in drawing `n` has around it: the start of its anchor, its
/// frame up to its size, without its id, and its client data.
fn around(s: &mut Session, n: usize, name: &str) -> [String; 3] {
    let found = stacked(&saved(s).package, n);
    let xml = &found.iter().find(|(is, _)| is == name).unwrap_or_else(|| panic!("{name}: {found:?}")).1;
    let frame = &xml[xml.find("<xdr:graphicFrame").unwrap()..];
    let frame = &frame[..frame.find("</xdr:nvGraphicFramePr>").unwrap()];
    let (before, after) = frame.split_once("<xdr:cNvPr id=\"").unwrap();
    let client = &xml[xml.find("<xdr:clientData").unwrap()..];
    [
        xml[..=xml.find('>').unwrap()].to_string(),
        format!("{before}<xdr:cNvPr{}", after.split_once('"').unwrap().1),
        client[..=client.find('>').unwrap()].to_string(),
    ]
}

fn expected() -> [String; 3] {
    let frame = plain(&format!("<xdr:graphicFrame {MACRO}><xdr:nvGraphicFramePr><xdr:cNvPr {SAID}>{DECORATIVE}</xdr:cNvPr>{LOCKS}"));
    [format!("<xdr:twoCellAnchor{ABSOLUTE}>"), frame, format!("<xdr:clientData{CLIENT}/>")]
}

#[test]
fn a_chart_keeps_its_description_flags_and_locks() {
    let mut s = open(&package(&chart(MACRO, &properties(SAID, DECORATIVE, LOCKS), CLIENT))).0;
    assert_eq!(around(&mut s, 1, "Costs"), expected());
    let (kind, id) = id_of(&mut s, "Costs");
    run(&mut s, "cell.set", json!({"cell": "A1", "input": "5"}));
    run(&mut s, "object.move", json!({"kind": kind, "id": id, "at": "H3", "width": 300, "height": 200}));
    for to in ["line", "waterfall", "funnel", "pie"] {
        run(&mut s, "chart.changeType", json!({"chart": id, "type": to}));
        assert_eq!(around(&mut s, 1, "Costs"), expected(), "{to}");
    }
    run(&mut s, "sheet.move", json!({"sheet": 0, "copy": true, "to": 2}));
    assert_eq!(around(&mut s, 2, "Costs"), expected(), "the copy");
    let mut again = open(&saved(&mut s).package).0;
    assert_eq!([1, 2].map(|n| around(&mut again, n, "Costs")), [expected(), expected()]);
}

#[test]
fn a_chart_of_a_newer_kind_and_a_slicer_keep_theirs() {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": [["Step", "Cost"], ["One", 4], ["Two", -1]]}));
    run(&mut s, "insert.table", json!({"range": "A1:B3", "header": true, "name": "Steps"}));
    run(&mut s, "insert.chart", json!({"range": "A1:B3", "type": "waterfall", "at": "D2"}));
    run(&mut s, "insert.slicer", json!({"table": "Steps", "column": "Step", "at": "D22"}));
    let mut parts = parts(&saved(&mut s).package);
    let mut drawing = String::from_utf8(parts.remove("xl/drawings/drawing1.xml").unwrap()).unwrap();
    let slicer = SAID.replace("Costs\"", "Step\"").replacen("Costs", "Step", 1);
    for said in [SAID, &slicer] {
        let start = drawing.find("<xdr:graphicFrame macro=\"\"").unwrap();
        let end = drawing.find("<xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>").unwrap();
        let rest =
            drawing[end..].split_once("</xdr:nvGraphicFramePr>").unwrap().1.replacen("<xdr:clientData/>", &format!("<xdr:clientData{CLIENT}/>"), 1);
        let id = drawing[start..].split("id=\"").nth(1).unwrap().split('"').next().unwrap();
        let own = properties(said, DECORATIVE, LOCKS).replace("id=\"7\"", &format!("id=\"{id}\""));
        drawing = format!("{}<xdr:graphicFrame {MACRO}>{own}{rest}", &drawing[..start]);
    }
    parts.insert("xl/drawings/drawing1.xml".into(), drawing.into_bytes());
    let mut s = open(&zipped(parts)).0;
    for n in 0..2 {
        assert_eq!(around(&mut s, 1, "Costs")[1..], expected()[1..], "{n}");
        let step = around(&mut s, 1, "Step");
        assert_eq!(step[1], expected()[1].replace(SAID, &slicer), "{n}");
        assert_eq!(step[2], expected()[2], "{n}");
        s = open(&saved(&mut s).package).0;
    }
}

#[test]
fn a_chart_that_says_nothing_of_itself_gets_nothing() {
    let mut s = open(&package(&chart(r#"macro="""#, &properties(r#"name="Plain""#, "", "<xdr:cNvGraphicFramePr/>"), ""))).0;
    let [_, frame, client] = around(&mut s, 1, "Plain");
    assert_eq!(frame, r#"<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr name="Plain"/><xdr:cNvGraphicFramePr/>"#);
    assert_eq!(client, "<xdr:clientData/>");
}

/// Names of the file's own, a link, an extension that refers to a part, one too large to keep.
#[test]
fn the_link_of_a_chart_stays_right_beside_extensions_of_any_kind() {
    let link = r#"<a:hlinkClick xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId9"/>"#;
    let inside = DECORATIVE.replace("<a:extLst>", &format!(r#"{link}<a:extLst><a:ext uri="{{PART}}"><t:t xmlns:t="urn:t" r:embed="rId1"/></a:ext>"#));
    let large = format!(r#"<a:ext uri="{{LARGE}}"><t:t xmlns:t="urn:t" v="{}"/></a:ext></a:extLst>"#, "x".repeat(2_000_000));
    let inside = inside.replace("</a:extLst>", &large);
    let mut parts = parts(&package(&chart(MACRO, &properties(SAID, &inside, LOCKS), CLIENT)));
    let rels = parts.get_mut("xl/drawings/_rels/drawing1.xml.rels").unwrap();
    let target = r#"<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/" TargetMode="External"/></Relationships>"#;
    *rels = String::from_utf8(rels.clone()).unwrap().replace("</Relationships>", target).into_bytes();
    let (mut s, opening) = open(&zipped(parts));
    for told in [opening, saved(&mut s).told] {
        assert!(told.iter().any(|t| t.contains("Costs") && t.contains("Home")), "{told:?}");
    }
    let frame = &around(&mut s, 1, "Costs")[1];
    assert!(frame.contains("hlinkClick") && frame.contains("decorative") && !frame.contains("urn:t") && !frame.contains("<t:t"), "{frame}");
    assert!(part(&saved(&mut s).package, "xl/drawings/_rels/drawing1.xml.rels").contains("https://example.com/"));
}

#[test]
fn what_is_hidden_or_does_not_print_is_left_out_of_a_pdf() {
    let text = r#"<xdr:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Readable</a:t></a:r></a:p></xdr:txBody>"#;
    let boxed = |client: &str| {
        let object = shape(r#"macro="" textlink="""#, r#"id="2" name="A""#, "/>", RECT, text);
        two_cell("", [1, 0, 2, 0], [4, 0, 12, 0], &object, client)
    };
    let photo = |client: &str| {
        let pic = format!(
            r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="3" name="B"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId1"/><a:stretch/></xdr:blipFill><xdr:spPr>{RECT}</xdr:spPr></xdr:pic>"#
        );
        two_cell("", [1, 0, 400, 0], [4, 0, 412, 0], &pic, client)
    };
    let drawn = |said: &str, client: &str| chart(r#"macro="""#, &properties(said, "", "<xdr:cNvGraphicFramePr/>"), client);
    // The pages and the text of a sheet with this drawing.
    let printed = |anchors: &str| {
        let mut s = open(&package(anchors)).0;
        run(&mut s, "range.setValues", json!({"range": "A1", "values": [["Month", "Cost"], ["May", 4], ["June", 3]]}));
        let done = run(&mut s, "file.exportPdf", json!({}));
        let pdf = String::from_utf8_lossy(&base64_decode(done["base64"].as_str().unwrap()).unwrap()).into_owned();
        (pdf.matches("/Type /Page\n").count() + pdf.matches("/Type /Page ").count() + pdf.matches("/Type /Page/").count(), pdf)
    };
    let stay = r#" fPrintsWithSheet="0""#;
    assert!(printed(&boxed("")).1.contains("(Readable) Tj"));
    assert!(printed(&boxed(r#" fLocksWithSheet="0" fPrintsWithSheet="1""#)).1.contains("(Readable) Tj"));
    assert!(!printed(&boxed(stay)).1.contains("(Readable) Tj"));
    let months = |pdf: &str| pdf.matches("(May) Tj").count();
    let none = months(&printed("").1);
    assert!(months(&printed(&drawn(r#"name="C""#, "")).1) > none);
    assert_eq!(months(&printed(&drawn(r#"name="C" hidden="1""#, "")).1), none);
    assert_eq!(months(&printed(&drawn(r#"name="C""#, stay)).1), none);
    // Far down, an object makes the sheet print as far as that only when it prints itself.
    assert!(printed(&photo("")).0 > printed("").0);
    assert_eq!(printed(&photo(stay)).0, printed("").0);
}

#[test]
fn a_control_keeps_its_description() {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "insert.shape", json!({"kind": "ellipse", "at": "D22"}));
    let control = Control { shape: 1026, kind: "Spin", link: Some("$D$9"), first: false, checked: false, anchor: [5, 8, 7, 9], group: None };
    let mut s = {
        let mut parts = parts(&with_controls(&saved(&mut s).package, &[control]));
        let sheet = parts.get_mut("xl/worksheets/sheet1.xml").unwrap();
        let with = String::from_utf8(sheet.clone()).unwrap().replace(r#"autoPict="0">"#, r#"autoPict="0" altText="Years &amp; months">"#);
        assert!(with.contains("altText"));
        *sheet = with.into_bytes();
        open(&zipped(parts)).0
    };
    run(&mut s, "home.insertRows", json!({"rows": "1:1"}));
    for copy in [false, true] {
        let n = if copy { "2" } else { "1" };
        let package = saved(&mut s).package;
        assert!(part(&package, &format!("xl/worksheets/sheet{n}.xml")).contains(r#" altText="Years &amp; months""#));
        run(&mut s, "sheet.move", json!({"sheet": 0, "copy": true, "to": 1}));
    }
    let twin = stacked(&saved(&mut s).package, 1).into_iter().find(|(_, xml)| xml.contains("compatExt"));
    assert!(twin.is_none_or(|(_, xml)| xml.contains(r#"descr="Years &amp; months""#)));
}

/// The settings of a link beside its target and tip, and another form of the chart for other programs.
#[test]
fn what_a_frame_cannot_keep_is_told_on_opening_and_on_saving() {
    const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
    let linked = |more: &str| chart(MACRO, &properties(SAID, &format!(r#"<a:hlinkClick r:id="rId9" tooltip="Go"{more}"#), LOCKS), CLIENT);
    let forms = |other: &str| {
        let anchor = chart(MACRO, &properties(SAID, "", LOCKS), CLIENT);
        format!(
            r#"<mc:AlternateContent xmlns:mc="{NS_MC}"><mc:Choice xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" Requires="a14">{anchor}</mc:Choice><mc:Fallback>{other}</mc:Fallback></mc:AlternateContent>"#
        )
    };
    let other = two_cell("", [1, 0, 2, 0], [4, 0, 12, 0], &shape(r#"macro="" textlink="""#, r#"id="9" name="Costs""#, "/>", RECT, ""), "");
    let cases = [(linked("/>"), false), (linked(r#" tgtFrame="_top"/>"#), true), (forms(""), false), (forms(&other), true)];
    for (anchors, lost) in cases {
        let mut parts = parts(&package(&anchors));
        let rels = parts.get_mut("xl/drawings/_rels/drawing1.xml.rels").unwrap();
        let target = r#"<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/" TargetMode="External"/></Relationships>"#;
        *rels = String::from_utf8(rels.clone()).unwrap().replace("</Relationships>", target).into_bytes();
        let (mut s, opening) = open(&zipped(parts));
        assert_eq!(around(&mut s, 1, "Costs")[2], expected()[2]);
        for told in [opening, saved(&mut s).told] {
            assert_eq!(told.iter().any(|t| t.contains("Costs")), lost, "{anchors}: {told:?}");
        }
    }
}
