//! Shapes, text boxes, lines and pictures another program drew: a save brings back their look and
//! name as they were, an edit changes only what it is about, and what can't be kept is told.

use std::collections::BTreeMap;

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};
use turaexcel_engine::model::Sheet;

use crate::drawn_objects::{FILLING, FORMATS, PICTURE, RECT, anchors, id_of, one_cell, open, package, part, saved, shape, theme, two_cell};
use crate::saved_objects::{attrs, parts, run, zipped};

const DRAWING: &str = "xl/drawings/drawing1.xml";
const XFRM: &str = r#"<a:xfrm><a:off x="609600" y="0"/><a:ext cx="1219200" cy="762000"/></a:xfrm>"#;
const PLAIN: &str = r#"macro="" textlink="""#;

/// What a shape drawn without further choices has.
const STYLE: &str = r#"<xdr:style><a:lnRef idx="2"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></xdr:style>"#;

const STAR: &str = r#"<xdr:sp macro="[0]!Macro1" textlink=""><xdr:nvSpPr><xdr:cNvPr id="2" name="Star &lt;1&gt;" descr="A &quot;star&quot;" title="Title"/><xdr:cNvSpPr><a:spLocks noChangeAspect="1" noRot="1"/></xdr:cNvSpPr></xdr:nvSpPr><xdr:spPr><a:xfrm rot="1800000" flipH="1"><a:off x="609600" y="0"/><a:ext cx="1219200" cy="762000"/></a:xfrm><a:prstGeom prst="star5"><a:avLst><a:gd name="adj" fmla="val 30000"/></a:avLst></a:prstGeom><a:solidFill><a:schemeClr val="accent2"><a:lumMod val="40000"/><a:lumOff val="60000"/><a:alpha val="45000"/></a:schemeClr></a:solidFill><a:ln w="38100" cmpd="dbl"><a:solidFill><a:schemeClr val="accent6"><a:lumMod val="75000"/></a:schemeClr></a:solidFill><a:prstDash val="dash"/><a:headEnd type="oval"/></a:ln><a:effectLst><a:glow rad="63500"><a:schemeClr val="accent4"><a:satMod val="175000"/><a:alpha val="40000"/></a:schemeClr></a:glow></a:effectLst><a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d><a:bevelT w="38100"/></a:sp3d></xdr:spPr><xdr:txBody><a:bodyPr vertOverflow="clip" wrap="none" lIns="36000" anchor="b"><a:spAutoFit/></a:bodyPr><a:lstStyle/><a:p><a:pPr marL="171450" indent="-171450" algn="r"><a:spcBef><a:spcPts val="600"/></a:spcBef><a:buFont typeface="Arial"/><a:buChar char="•"/></a:pPr><a:r><a:rPr lang="en-GB" sz="1400" b="1" u="sng"><a:solidFill><a:schemeClr val="tx2"/></a:solidFill><a:latin typeface="Georgia"/></a:rPr><a:t>Bold </a:t></a:r><a:r><a:rPr lang="en-GB" sz="900" i="1"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></a:rPr><a:t>and small</a:t></a:r></a:p><a:p><a:pPr lvl="1" algn="ctr"/><a:r><a:rPr lang="en-GB"/><a:t>second</a:t></a:r><a:endParaRPr lang="en-GB"/></a:p></xdr:txBody></xdr:sp>"#;

const PHOTO: &str = r#"<xdr:pic macro=""><xdr:nvPicPr><xdr:cNvPr id="17" name="Site photo" descr="The site"/><xdr:cNvPicPr><a:picLocks noChangeAspect="1" noChangeArrowheads="1"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill rotWithShape="1"><a:blip r:embed="rId1" cstate="print"><a:grayscl/><a:lum bright="20000" contrast="-10000"/><a:extLst><a:ext uri="{28A0092B-C50C-407E-A947-70E740481C1C}"><a14:useLocalDpi xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" val="0"/></a:ext></a:extLst></a:blip><a:srcRect l="10000" t="5000" r="20000" b="1000"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr bwMode="auto"><a:xfrm rot="900000"><a:off x="609600" y="0"/><a:ext cx="1219200" cy="762000"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom><a:ln w="25400"><a:solidFill><a:schemeClr val="accent3"/></a:solidFill></a:ln><a:effectLst><a:softEdge rad="12700"/></a:effectLst></xdr:spPr></xdr:pic>"#;

const CONNECTOR: &str = r#"<xdr:cxnSp macro=""><xdr:nvCxnSpPr><xdr:cNvPr id="15" name="Connector 15"/><xdr:cNvCxnSpPr><a:cxnSpLocks/><a:stCxn id="2" idx="3"/><a:endCxn id="3" idx="1"/></xdr:cNvCxnSpPr></xdr:nvCxnSpPr><xdr:spPr><a:xfrm flipV="1"><a:off x="609600" y="0"/><a:ext cx="1219200" cy="762000"/></a:xfrm><a:prstGeom prst="bentConnector3"><a:avLst><a:gd name="adj1" fmla="val 50000"/></a:avLst></a:prstGeom><a:ln><a:headEnd type="triangle"/><a:tailEnd type="stealth" w="lg" len="lg"/></a:ln></xdr:spPr><xdr:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="0"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="tx1"/></a:fontRef></xdr:style></xdr:cxnSp>"#;

/// Ink as Excel has it: for programs that know ink, and a picture of it for the others.
const INK: &str = r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:xdr14="http://schemas.microsoft.com/office/excel/2010/spreadsheetDrawing" Requires="xdr14"><xdr:contentPart r:id="rId3"><xdr14:nvContentPartPr><xdr14:cNvPr id="23" name="Ink 23"/><xdr14:cNvContentPartPr/></xdr14:nvContentPartPr><xdr14:nvPr/><xdr14:xfrm><a:off x="0" y="0"/><a:ext cx="9525" cy="9525"/></xdr14:xfrm></xdr:contentPart></mc:Choice><mc:Fallback><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="0" name=""/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="9525" cy="9525"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic></mc:Fallback></mc:AlternateContent>"#;

fn placed(row: i64, object: &str) -> String {
    two_cell("", [1, 0, row, 0], [3, 0, row + 4, 0], object, "")
}

fn body(runs: &str) -> String {
    format!("<xdr:txBody><a:bodyPr/><a:lstStyle/><a:p>{runs}</a:p></xdr:txBody>")
}

/// A text box that shows a cell.
fn linked(id: u32, cell: &str, text: &str) -> String {
    let field = format!(
        r#"<xdr:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:fld id="{{0F6E7C6B-7A3E-4B5C-9F0B-00000000000{id:02}}}" type="TxLink"><a:rPr lang="en-US" sz="1600" b="1"><a:solidFill><a:srgbClr val="7030A0"/></a:solidFill></a:rPr><a:pPr/><a:t>{text}</a:t></a:fld><a:endParaRPr lang="en-US"/></a:p></xdr:txBody>"#
    );
    shape(
        &format!(r#"macro="" textlink="{cell}""#),
        &format!(r#"id="{id}" name="Linked {id}""#),
        r#" txBox="1"/>"#,
        &format!("{XFRM}{RECT}<a:noFill/>"),
        &field,
    )
}

/// An object of every kind.
pub(crate) fn objects() -> String {
    let custom = r#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:cubicBezTo><a:pt x="10" y="10"/><a:pt x="40" y="90"/><a:pt x="100" y="100"/></a:cubicBezTo><a:close/></a:path></a:pathLst></a:custGeom>"#;
    let gradient = r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="0" scaled="1"/></a:gradFill>"#;
    let pattern =
        r#"<a:pattFill prst="pct25"><a:fgClr><a:schemeClr val="accent5"/></a:fgClr><a:bgClr><a:schemeClr val="bg1"/></a:bgClr></a:pattFill>"#;
    let picture = r#"<a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rId2"/><a:srcRect/><a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl"/></a:blipFill>"#;
    let simple = |id: u32, name: &str, look: &str, rest: &str| shape(PLAIN, &format!(r#"id="{id}" name="{name}""#), "/>", look, rest);
    let text = body(r#"<a:r><a:rPr lang="en-US"/><a:t>White on blue</a:t></a:r>"#);
    let unformatted = body("<a:r><a:t>No format of its own</a:t></a:r>");
    [
        two_cell(r#" editAs="oneCell""#, [1, 0, 1, 0], [3, 0, 5, 0], STAR, r#" fLocksWithSheet="0" fPrintsWithSheet="0""#),
        placed(6, &simple(3, "Default blue", &format!("{XFRM}{RECT}"), &format!("{STYLE}{text}"))),
        placed(12, &shape(PLAIN, r#"id="5" name="Free form" hidden="1""#, "/>", &format!("{XFRM}{custom}{gradient}<a:ln><a:noFill/></a:ln>"), STYLE)),
        placed(18, &simple(7, "Pattern", &format!("{XFRM}{RECT}{pattern}"), "")),
        placed(24, &simple(9, "Filled", &format!("{XFRM}{RECT}{picture}"), "")),
        placed(30, &linked(11, "Text!$A$1", "Enrolled")),
        placed(36, &linked(13, "Home!$H$2", "Here")),
        placed(42, CONNECTOR),
        two_cell(r#" editAs="oneCell""#, [5, 0, 1, 0], [7, 0, 5, 0], PHOTO, ""),
        one_cell(
            [5, 12345, 6, 2345],
            [1_219_201, 762_001],
            &shape(PLAIN, r#"id="19" name="One cell""#, r#" txBox="1"/>"#, &format!("{XFRM}{RECT}<a:noFill/>"), &unformatted),
        ),
        two_cell("", [5, 9_186_333, 12, 0], [5, 100, 16, 0], &simple(21, "No width", &format!("{XFRM}{RECT}"), STYLE), ""),
        placed(50, INK),
    ]
    .concat()
}

fn opened(drawing: &str) -> Session {
    open(&package(drawing)).0
}

/// The objects as the file has them.
fn original() -> BTreeMap<String, String> {
    anchors(&package(&objects()), 1)
}

/// Checks that of the objects, as [`anchors`] gives them, only those `changed` aren't as in the file.
#[track_caller]
fn assert_only_changed(now: &BTreeMap<String, String>, changed: &[&str]) {
    let was = original();
    assert_eq!(now.keys().collect::<Vec<_>>(), was.keys().collect::<Vec<_>>());
    for (name, xml) in &was {
        if changed.contains(&name.as_str()) {
            assert_ne!(&now[name], xml, "{name}");
        } else {
            assert_eq!(&now[name], xml, "{name}");
        }
    }
}

fn home(s: &Session) -> &Sheet {
    s.doc().unwrap().wb.sheet(0).unwrap()
}

const ESCAPED: &str = "Star &lt;1&gt;";

#[test]
fn objects_come_back_as_they_were() {
    let (mut s, _) = open(&package(&objects()));
    for _ in 0..2 {
        let file = saved(&mut s);
        assert_eq!(file.told, Vec::<String>::new());
        assert_only_changed(&anchors(&file.package, 1), &[]);
        assert!(theme(&file.package).contains(FORMATS), "what a style refers to");
        s = open(&file.package).0;
    }
}

#[test]
fn edits_of_cells_and_sheets_leave_the_look_alone() {
    let mut s = opened(&objects());
    run(&mut s, "cell.set", json!({"cell": "A1", "input": "New"}));
    run(&mut s, "home.columnWidth", json!({"cols": "C:C", "width": 30}));
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "cell.set", json!({"cell": "B7", "input": "New"}));
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    run(&mut s, "home.insertRows", json!({"rows": "1:1"}));
    let now = anchors(&saved(&mut s).package, 1);
    let look = |x: &str| x.rsplit_once("</xdr:to>").or_else(|| x.rsplit_once("</xdr:from>")).unwrap().1.to_string();
    for (name, xml) in original() {
        assert_eq!(look(&now[&name]), look(&xml).replace("Home!$H$2", "Home!$H$3"), "{name}");
    }
}

#[test]
fn a_new_colour_replaces_only_the_colour() {
    let mut s = opened(&objects());
    let mut colour = |command: &str, name: &str, colour: &str| {
        let (_, id) = id_of(&mut s, name);
        run(&mut s, command, json!({"kind": "shape", "id": id, "color": colour}));
        anchors(&saved(&mut s).package, 1)
    };
    for name in ["Star <1>", "Default blue", "Linked 11"] {
        colour("chart.shapeFill", name, "#112233");
    }
    colour("chart.shapeOutline", "Star <1>", "#445566");
    let now = colour("chart.shapeOutline", "Connector 15", "#445566");
    assert_only_changed(&now, &[ESCAPED, "Default blue", "Linked 11", "Connector 15"]);
    let was = original();
    let fill = r#"<a:solidFill><a:srgbClr val="112233"/></a:solidFill>"#;
    let line = r#"<a:solidFill><a:srgbClr val="445566"/></a:solidFill>"#;
    let old_fill =
        r#"<a:solidFill><a:schemeClr val="accent2"><a:lumMod val="40000"/><a:lumOff val="60000"/><a:alpha val="45000"/></a:schemeClr></a:solidFill>"#;
    let old_line = r#"<a:solidFill><a:schemeClr val="accent6"><a:lumMod val="75000"/></a:schemeClr></a:solidFill>"#;
    let see_through = fill.replace("/></a:solidFill>", r#"><a:alpha val="45000"/></a:srgbClr></a:solidFill>"#);
    assert_eq!(now[ESCAPED], was[ESCAPED].replace(old_fill, &see_through).replace(old_line, line));
    assert_eq!(now["Default blue"], was["Default blue"].replace("</a:prstGeom>", &format!("</a:prstGeom>{fill}")));
    assert_eq!(now["Linked 11"], was["Linked 11"].replace("<a:noFill/>", fill));
    assert_eq!(now["Connector 15"], was["Connector 15"].replace("<a:ln>", &format!("<a:ln>{line}")));
    // A line that came from the style gets the colour and nothing else.
    let now = colour("chart.shapeOutline", "Default blue", "#445566");
    assert_eq!(now["Default blue"], was["Default blue"].replace("</a:prstGeom>", &format!("</a:prstGeom>{fill}<a:ln>{line}</a:ln>")));
}

/// Only text boxes take a new text, so the star is one here.
#[test]
fn a_new_text_has_the_format_the_old_one_began_with() {
    let star = STAR.replace("<xdr:cNvSpPr>", r#"<xdr:cNvSpPr txBox="1">"#);
    let white = body(r#"<a:r><a:rPr lang="en-US"/><a:t>White</a:t></a:r>"#);
    let white = shape(PLAIN, r#"id="4" name="By style""#, r#" txBox="1"/>"#, &format!("{XFRM}{RECT}"), &format!("{STYLE}{white}"));
    let file = package(&format!("{}{}", placed(1, &star), placed(7, &white)));
    let was = anchors(&file, 1);
    let mut s = open(&file).0;
    let (_, id) = id_of(&mut s, "Star <1>");
    let old = home(&s).shapes.iter().find(|x| x.id == id).unwrap().text.clone();
    assert_eq!(old, "Bold and small\nsecond");
    run(&mut s, "shape.setText", json!({"id": id, "text": old}));
    assert_eq!(anchors(&saved(&mut s).package, 1), was);
    run(&mut s, "shape.setText", json!({"id": id, "text": "Other"}));
    run(&mut s, "shape.setText", json!({"id": id, "text": "One\n\nthree & <four>"}));
    let (_, white) = id_of(&mut s, "By style");
    run(&mut s, "shape.setText", json!({"id": white, "text": "Still white"}));
    let now = anchors(&saved(&mut s).package, 1);
    assert_eq!(now["By style"], was["By style"].replace("<a:t>White<", "<a:t>Still white<"));
    let cut = |x: &str| x.split_once("<a:lstStyle/>").map(|(head, text)| (head.to_string(), text.to_string())).unwrap();
    let ((head, text), (new_head, new)) = (cut(&was[ESCAPED]), cut(&now[ESCAPED]));
    assert_eq!(head, new_head, "form, fill, line, effects and the properties of the text box");
    let between = |open: &str, close: &str| text.split_once(open).unwrap().1.split_once(close).unwrap().0;
    assert_eq!(new.matches(between("<a:pPr", "</a:pPr>")).count(), 3, "{new}");
    assert_eq!(new.matches(between("<a:rPr", "</a:rPr>")).count(), 3, "{new}");
    assert!(new.contains("<a:t>One</a:t>") && new.contains("<a:t>three &amp; &lt;four&gt;</a:t>"), "{new}");
    assert!(!new.contains(r#"i="1""#) && !new.contains("small"), "{new}");
}

#[test]
fn moving_and_resizing_change_only_the_place() {
    let mut s = opened(&objects());
    let names = ["Star <1>", "Site photo", "Connector 15", "Filled"];
    for name in names {
        let (kind, id) = id_of(&mut s, name);
        run(&mut s, "object.move", json!({"kind": kind, "id": id, "at": "J9", "width": 111}));
    }
    let now = anchors(&saved(&mut s).package, 1);
    let names = [ESCAPED, names[1], names[2], names[3]];
    assert_only_changed(&now, &names);
    let was = original();
    // What the anchor has after its corners, but for the place and size in it.
    let look = |x: &str| {
        let (head, rest) = x.split_once("</xdr:to>").unwrap().1.split_once("<a:off ").unwrap();
        (head.to_string(), rest.split_once("</a:xfrm>").unwrap().1.to_string())
    };
    for name in names {
        assert_eq!(look(&now[name]), look(&was[name]), "{name}");
        assert!(now[name].contains("<xdr:col>9</xdr:col>") && now[name].contains("<xdr:row>8</xdr:row>"), "{}", now[name]);
        assert!(now[name].contains(&format!("<a:ext cx=\"{}\" cy=\"762000\"/>", 111 * 9525)), "{}", now[name]);
    }
    assert!(now[ESCAPED].starts_with(r#"<xdr:twoCellAnchor editAs="oneCell">"#));
}

#[test]
fn a_new_rotation_keeps_the_flips() {
    let mut s = opened(&objects());
    let (kind, id) = id_of(&mut s, "Star <1>");
    run(&mut s, "object.move", json!({"kind": kind, "id": id, "rotation": 45}));
    let now = anchors(&saved(&mut s).package, 1);
    assert_only_changed(&now, &[ESCAPED]);
    assert_eq!(now[ESCAPED], original()[ESCAPED].replace(r#"rot="1800000""#, r#"rot="2700000""#));
}

/// The cell an object shows, and its text, in the saved file.
fn link(s: &mut Session, name: &str) -> (String, String) {
    let anchor = anchors(&saved(s).package, 1).remove(name).unwrap();
    let text = anchor.split("<a:t>").skip(1).filter_map(|t| t.split("</a:t>").next()).collect();
    (attrs(&anchor, "textlink")[0].replace("&apos;", "'").replace("&#39;", "'"), text)
}

fn is(cell: &str, text: &str) -> (String, String) {
    (cell.to_string(), text.to_string())
}

#[test]
fn a_text_from_a_cell_follows_the_cell() {
    let mut s = opened(&objects());
    let shown = |s: &Session, text: &str| home(s).shapes.iter().any(|x| x.text == text);
    assert!(shown(&s, "Enrolled"));
    assert_eq!(link(&mut s, "Linked 11"), is("Text!$A$1", "Enrolled"));
    run(&mut s, "sheet.rename", json!({"sheet": 1, "name": "It's text"}));
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "home.insertRows", json!({"rows": "1:1"}));
    assert_eq!(link(&mut s, "Linked 11"), is("'It''s text'!$A$2", "Enrolled"));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(link(&mut s, "Linked 11"), is("'It''s text'!$A$1", "Enrolled"));
    run(&mut s, "edit.redo", json!({}));
    // The text is what the cell shows, here through a formula and a number format.
    run(&mut s, "cell.set", json!({"cell": "A2", "input": "=B2/4"}));
    run(&mut s, "home.numberFormat", json!({"range": "A2", "format": "0.0%"}));
    run(&mut s, "cell.set", json!({"cell": "B2", "input": "1"}));
    assert!(shown(&s, "25.0%"));
    let now = anchors(&saved(&mut s).package, 1);
    assert_eq!(now["Linked 11"], original()["Linked 11"].replace("Text!$A$1", "'It''s text'!$A$2").replace("Enrolled", "25.0%"));
    run(&mut s, "edit.undo", json!({}));
    assert_ne!(link(&mut s, "Linked 11").1, "25.0%");
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(link(&mut s, "Linked 11"), is("'It''s text'!$A$2", "25.0%"));
}

#[test]
fn a_text_from_a_cell_waits_for_the_calculation() {
    let mut s = opened(&objects());
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "cell.set", json!({"cell": "A1", "input": "=B1&\" seats\""}));
    run(&mut s, "formulas.calculationOptions", json!({"mode": "manual"}));
    run(&mut s, "cell.set", json!({"cell": "B1", "input": "12"}));
    assert_eq!(link(&mut s, "Linked 11"), is("Text!$A$1", " seats"));
    run(&mut s, "formulas.calculateNow", json!({}));
    assert_eq!(link(&mut s, "Linked 11"), is("Text!$A$1", "12 seats"));
}

#[test]
fn a_text_stays_without_its_cell_and_one_typed_ends_the_connection() {
    let mut s = opened(&objects());
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "home.deleteRows", json!({"rows": "1:1"}));
    assert_eq!(link(&mut s, "Linked 11"), is("Text!#REF!", "Enrolled"));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "home.deleteSheet", json!({"sheet": 1}));
    assert_eq!(link(&mut s, "Linked 11"), is("#REF!", "Enrolled"));
    assert_eq!(link(&mut s, "Linked 13"), is("Home!$H$2", "Here"));
    let (_, id) = id_of(&mut s, "Linked 13");
    run(&mut s, "shape.setText", json!({"id": id, "text": "Typed"}));
    run(&mut s, "cell.set", json!({"cell": "H2", "input": "Elsewhere"}));
    assert_eq!(link(&mut s, "Linked 13"), is("", "Typed"));
    let anchor = anchors(&saved(&mut s).package, 1).remove("Linked 13").unwrap();
    assert!(!anchor.contains("a:fld") && anchor.contains(r#"sz="1600" b="1""#), "{anchor}");
}

#[test]
fn a_copied_sheet_has_the_objects_with_their_look() {
    let mut s = opened(&objects());
    run(&mut s, "sheet.move", json!({"sheet": 0, "copy": true, "to": 2}));
    let file = saved(&mut s).package;
    assert_only_changed(&anchors(&file, 1), &[]);
    let copy = anchors(&file, 2);
    assert_only_changed(&copy, &["Linked 13"]);
    assert_eq!(attrs(&copy["Linked 13"], "textlink")[0].replace("&apos;", "'").replace("&#39;", "'"), "'Home (2)'!$H$2");
    run(&mut s, "home.deleteSheet", json!({"sheet": 0}));
    assert_only_changed(&anchors(&saved(&mut s).package, 1), &["Linked 13"]);
}

#[test]
fn a_deleted_object_leaves_the_others_as_they_are() {
    let mut s = opened(&objects());
    let (kind, id) = id_of(&mut s, "Star <1>");
    run(&mut s, "object.delete", json!({"kind": kind, "id": id}));
    // A new object must not take the place of the one the connector was attached to.
    run(&mut s, "insert.shape", json!({"kind": "ellipse", "at": "M2"}));
    let without = anchors(&saved(&mut s).package, 1);
    let was = original();
    assert_eq!(without["Connector 15"], was["Connector 15"].replace(r#"<a:stCxn id="2" idx="3"/>"#, ""));
    for (name, xml) in was.iter().filter(|(name, _)| ![ESCAPED, "Connector 15"].contains(&name.as_str())) {
        assert_eq!(&without[name], xml, "{name}");
    }
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    assert_only_changed(&anchors(&saved(&mut s).package, 1), &[]);
    run(&mut s, "edit.redo", json!({}));
    assert!(!anchors(&saved(&mut s).package, 1).contains_key(ESCAPED));
}

#[test]
fn connectors_stay_attached_beside_new_objects_and_double_ids() {
    let double = shape(PLAIN, r#"id="3" name="Same id""#, "/>", RECT, "");
    let mut s = opened(&format!("{}{}", objects(), placed(60, &double)));
    run(&mut s, "insert.shape", json!({"kind": "ellipse", "at": "M2"}));
    let (kind, id) = id_of(&mut s, "Star <1>");
    run(&mut s, "arrange.bringForward", json!({"kind": kind, "id": id, "toFront": true}));
    let now = anchors(&saved(&mut s).package, 1);
    let first_id = |xml: &str| attrs(xml, "id")[0].to_string();
    let id = |name: &str| first_id(&now[name][now[name].find("cNvPr ").unwrap() + 5..]);
    let attached = |tag: &str| first_id(now["Connector 15"].split(tag).nth(1).unwrap());
    assert_eq!((attached("<a:stCxn"), attached("<a:endCxn")), (id(ESCAPED), id("Default blue")));
}

#[test]
fn pictures_that_objects_need_are_there_once() {
    let mut s = opened(&objects());
    let mut pictures = || {
        let found = parts(&saved(&mut s).package).into_iter().filter(|(name, _)| name.starts_with("xl/media/")).map(|(_, data)| data);
        let mut found: Vec<_> = found.collect();
        found.sort();
        found
    };
    let mut expected = vec![PICTURE.to_vec(), FILLING.to_vec()];
    expected.sort();
    assert_eq!(pictures(), expected);
    for name in ["Filled", "Ink 23"] {
        let (kind, id) = id_of(&mut s, name);
        run(&mut s, "object.delete", json!({"kind": kind, "id": id}));
    }
    let left: Vec<_> = parts(&saved(&mut s).package).into_iter().filter(|(name, _)| name.contains("media") || name.contains("ink")).collect();
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].1, PICTURE);
}

#[test]
fn a_turaexcel_workbook_has_the_look() {
    let mut s = opened(&objects());
    let file = run(&mut s, "file.saveBytes", json!({"format": "json"}));
    let mut back = Session::new();
    run(&mut back, "file.open", json!({"name": "look.json", "base64": file["base64"]}));
    let file = saved(&mut back);
    assert_only_changed(&anchors(&file.package, 1), &[]);
    assert!(theme(&file.package).contains(FORMATS));
    run(&mut back, "sheet.activate", json!({"sheet": 1}));
    run(&mut back, "cell.set", json!({"cell": "A1", "input": "Closed"}));
    assert_eq!(link(&mut back, "Linked 11"), is("Text!$A$1", "Closed"));
}

#[test]
fn what_cannot_be_kept_is_told_on_opening_and_on_saving() {
    let filling = format!(r#"{RECT}<a:blipFill><a:blip r:embed="rId77"/><a:stretch/></a:blipFill>"#);
    let lost = shape(PLAIN, r#"id="2" name="Lost filling""#, "/>", &filling, "");
    let outside = PHOTO.replace(r#"r:embed="rId1""#, r#"r:link="rId1""#).replace(r#"id="17" name="Site photo""#, r#"id="18" name="Elsewhere""#);
    let (mut s, opening) = open(&package(&[placed(1, &lost), placed(7, PHOTO), placed(13, &outside)].concat()));
    for told in [opening, saved(&mut s).told] {
        let told = told.join("\n");
        assert!(told.contains("Lost filling") && told.contains("Elsewhere") && told.contains("Home"), "{told}");
        assert!(!told.contains("Site photo"), "{told}");
    }
    let file = saved(&mut s).package;
    assert!(anchors(&file, 1).contains_key("Lost filling"), "its name stays: {}", part(&file, DRAWING));
    let (kind, id) = id_of(&mut s, "Lost filling");
    run(&mut s, "object.delete", json!({"kind": kind, "id": id}));
    assert!(!saved(&mut s).told.join("\n").contains("Lost filling"));
}

/// The page content of the PDF of a sheet with a shape that says "Readable".
fn printed(properties: &str, look: &str, style: &str) -> String {
    let text = body(r#"<a:r><a:rPr lang="en-US"/><a:t>Readable</a:t></a:r>"#);
    let object = shape(PLAIN, &format!(r#"id="2" name="A"{properties}"#), "/>", &format!("{XFRM}{RECT}{look}"), &format!("{style}{text}"));
    let mut s = opened(&placed(1, &object));
    let pdf = run(&mut s, "file.exportPdf", json!({}));
    String::from_utf8_lossy(&base64_decode(pdf["base64"].as_str().unwrap()).unwrap()).into_owned()
}

#[test]
fn a_pdf_has_the_colours_an_object_takes_from_its_style_and_the_theme() {
    const TEXT: &str = "(Readable) Tj";
    // A colour as a page sets it for fills and text (`rg`) and lines (`RG`).
    let set = |[r, g, b]: [u32; 3], how: &str| {
        let part = |v: u32| {
            let text = format!("{:.3}", f64::from(v) / 255.0);
            text.trim_end_matches('0').trim_end_matches('.').to_string()
        };
        format!("{} {} {} {how}", part(r), part(g), part(b))
    };
    let (_, seen) = open(&package("")).0.doc().map(|d| ((), d.wb.theme.colors[4])).unwrap();
    let accent = [seen >> 16 & 255, seen >> 8 & 255, seen & 255];
    let by_style = printed("", "", STYLE);
    let before_text = by_style.split(TEXT).next().unwrap();
    assert!(by_style.contains(&set(accent, "rg")), "the fill");
    let text_colour = before_text.rsplit(" rg").nth(1).unwrap().rsplit('\n').next().unwrap();
    assert_eq!(text_colour, "1 1 1", "white text");
    // Choices of the shape itself come first, with what they do to a colour of the theme.
    let half = r#"<a:solidFill><a:schemeClr val="accent1"><a:lumMod val="50000"/></a:schemeClr></a:solidFill><a:ln><a:noFill/></a:ln>"#;
    let own = printed("", half, STYLE);
    assert!(own.contains(TEXT) && !own.contains(&set(accent, "rg")), "a darker fill");
    assert!(!printed("", "<a:noFill/>", STYLE).contains(&set(accent, "rg")));
    assert!(!printed(r#" hidden="1""#, "", STYLE).contains(TEXT));
}

#[test]
fn new_formats_of_word_art_leave_the_rest_of_it() {
    let art = r#"<xdr:txBody><a:bodyPr wrap="none" lIns="91440"><a:prstTxWarp prst="textNoShape"><a:avLst/></a:prstTxWarp><a:spAutoFit/></a:bodyPr><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="5400" spc="50"><a:solidFill><a:schemeClr val="accent2"/></a:solidFill><a:effectLst><a:glow rad="38100"><a:schemeClr val="accent1"/></a:glow></a:effectLst></a:rPr><a:t>Art</a:t></a:r></a:p></xdr:txBody>"#;
    let object = shape(PLAIN, r#"id="2" name="Art""#, r#" txBox="1"/>"#, &format!("{XFRM}{RECT}<a:noFill/>"), art);
    let file = package(&placed(1, &object));
    let was = anchors(&file, 1);
    let mut s = open(&file).0;
    let (_, id) = id_of(&mut s, "Art");
    run(&mut s, "wordArt.set", json!({"id": id, "bold": true, "fontSize": 20, "fill": "#112233"}));
    let expected = was["Art"]
        .replace(r#" sz="5400" spc="50""#, r#" sz="2000" spc="50" b="1""#)
        .replace(r#"<a:solidFill><a:schemeClr val="accent2"/>"#, r#"<a:solidFill><a:srgbClr val="112233"/>"#);
    assert_eq!(anchors(&saved(&mut s).package, 1)["Art"], expected);
}

/// TuraExcel typesets an equation anew, so what the file had around another program's is gone.
#[test]
fn an_edited_equation_of_another_program_is_told() {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "insert.equation", json!({"latex": "x^2", "at": "B2"}));
    let edit = |mut s: Session| {
        let id = home(&s).shapes[0].id;
        run(&mut s, "equation.edit", json!({"id": id, "latex": "y^3"}));
        saved(&mut s)
    };
    let own = saved(&mut s).package;
    assert_eq!(edit(open(&own).0).told, Vec::<String>::new());
    let mut other = parts(&own);
    let drawing = part(&own, DRAWING).replace("gridcraft:latex:", "Squared ");
    other.insert(DRAWING.into(), drawing.into_bytes());
    let other = zipped(other);
    assert_eq!(saved(&mut open(&other).0).told, Vec::<String>::new());
    let file = edit(open(&other).0);
    assert!(file.told.join("\n").contains("Equation 1"), "{:?}", file.told);
    assert!(part(&file.package, DRAWING).contains(r#"name="Equation 1""#));
}

/// What a TuraExcel workbook says of an object can be anything: a save never writes what isn't a
/// drawn object, nor a relation that leads nowhere.
#[test]
fn a_look_that_is_no_look_is_not_written() {
    let mut s = opened(&objects());
    let file = run(&mut s, "file.saveBytes", json!({"format": "json"}));
    let text = String::from_utf8(base64_decode(file["base64"].as_str().unwrap()).unwrap()).unwrap();
    type Change<'a> = &'a dyn Fn(&str) -> String;
    let changes: [(&str, Change<'_>); 4] = [
        ("cut off", &|xml| xml.chars().take(300).collect()),
        ("something else", &|_| "<evil/>".into()),
        ("too deep", &|_| format!("{}{}", "<a>".repeat(100_000), "</a>".repeat(100_000))),
        ("a relation to nothing", &|xml| xml.replace("rId", "rIdOther")),
    ];
    for (what, change) in changes {
        let mut data = serde_json::from_str::<Json>(&text).unwrap();
        let count = each_xml(&mut data, change);
        assert!(count > 5, "{count}");
        let mut back = Session::new();
        run(&mut back, "file.open", json!({"name": "look.json", "base64": base64_encode(data.to_string().as_bytes())}));
        let file = saved(&mut back).package;
        assert_eq!(anchors(&file, 1).len(), original().len(), "{what}");
        assert!(!part(&file, DRAWING).contains("evil"));
    }
}

fn each_xml(data: &mut Json, change: &dyn Fn(&str) -> String) -> usize {
    match data {
        Json::Array(items) => items.iter_mut().map(|v| each_xml(v, change)).sum(),
        Json::Object(fields) => fields
            .iter_mut()
            .map(|(name, v)| match v {
                Json::String(xml) if name == "xml" => {
                    *xml = change(xml);
                    1
                }
                v => each_xml(v, change),
            })
            .sum(),
        _ => 0,
    }
}
