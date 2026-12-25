//! Drawn objects are stacked in the order the drawing has them: later ones cover earlier ones. A
//! save keeps that order, whatever the objects are, and the names charts have.

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;

use crate::drawn_objects::{RECT, id_of, open, package, part, saved, shape, stacked, two_cell};
use crate::option_buttons::{Control, with_controls};
use crate::saved_objects::{attrs, parts, run, zipped};

const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

/// An anchor with the object called `name`: a picture, a chart, a group, a shape in an alternate
/// anchor, or else a shape.
fn object(n: i64, name: &str) -> String {
    let properties = format!(r#"id="{}" name="{name}""#, n + 2);
    let plain = |properties: &str| shape(r#"macro="" textlink="""#, properties, "/>", RECT, "");
    let xml = match name.split(' ').next().unwrap() {
        "Picture" => format!(
            r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr {properties}/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId1"/><a:stretch/></xdr:blipFill><xdr:spPr>{RECT}</xdr:spPr></xdr:pic>"#
        ),
        "Chart" => format!(
            r#"<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr {properties}/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="{CHART}"><c:chart xmlns:c="{CHART}" r:id="rId4"/></a:graphicData></a:graphic></xdr:graphicFrame>"#
        ),
        "Group" => format!(
            r#"<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr {properties}/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr/>{}</xdr:grpSp>"#,
            plain(&format!(r#"id="{}" name="In it""#, n + 50))
        ),
        _ => plain(&properties),
    };
    let anchor = two_cell("", [1, 0, 2 + 3 * n, 0], [4, 0, 4 + 3 * n, 0], &xml, "");
    if name.starts_with("Alternate") {
        return format!(
            r#"<mc:AlternateContent xmlns:mc="{NS_MC}"><mc:Choice xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" Requires="a14">{anchor}</mc:Choice><mc:Fallback/></mc:AlternateContent>"#
        );
    }
    anchor
}

fn drawing(names: &[&str]) -> String {
    (0..).zip(names).map(|(n, name)| object(n, name)).collect()
}

fn opened(names: &[&str]) -> Session {
    open(&package(&drawing(names))).0
}

/// The names of the objects in drawing `n` of the saved workbook, back to front.
fn order(s: &mut Session, n: usize) -> Vec<String> {
    stacked(&saved(s).package, n).into_iter().map(|(name, _)| name).collect()
}

/// Runs an `object.*` or `arrange.*` command on the object called `name`.
fn on(s: &mut Session, command: &str, name: &str, with: Json) {
    let (kind, id) = id_of(s, name);
    let mut params = json!({"kind": kind, "id": id});
    params.as_object_mut().unwrap().extend(with.as_object().unwrap().clone());
    run(s, command, params);
}

const MIXED: [&str; 7] = ["Box A", "Picture B", "Box C", "Group D", "Chart of costs", "Alternate F", "Box G"];

/// The drawing with these.
pub(crate) fn mixed() -> String {
    drawing(&MIXED)
}

#[test]
fn a_save_keeps_the_order_of_objects_of_every_kind_and_the_names_of_charts() {
    for names in [&MIXED[..], &["Chart of costs", "Picture B"], &["Group D", "Picture B", "Box C", "Picture E"], &["Box C", "Chart 7", "Group D"]] {
        let mut s = opened(names);
        assert_eq!(order(&mut s, 1), names);
        let mut again = open(&saved(&mut s).package).0;
        assert_eq!(order(&mut again, 1), names);
    }
}

#[test]
fn a_chart_of_a_newer_kind_keeps_its_name_and_its_place() {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": [["Step", "Cost"], ["One", 4], ["Two", -1]]}));
    run(&mut s, "insert.chart", json!({"range": "A1:B3", "type": "waterfall", "at": "D2"}));
    run(&mut s, "insert.chart", json!({"range": "A1:B3", "type": "funnel", "at": "D22"}));
    let mut parts = parts(&saved(&mut s).package);
    let drawing = String::from_utf8(parts.remove("xl/drawings/drawing1.xml").unwrap()).unwrap();
    let named = drawing.replace(r#"name="Chart 1""#, r#"name="Costs &amp; gains""#).replace(r#"name="Chart 2""#, r#"name="Funnel""#);
    let named = named.replace("</xdr:wsDr>", &format!("{}</xdr:wsDr>", object(8, "Box Z")));
    parts.insert("xl/drawings/drawing1.xml".into(), named.into_bytes());
    let mut s = open(&zipped(parts)).0;
    let names = ["Costs &amp; gains", "Funnel", "Box Z"];
    assert_eq!(order(&mut s, 1), names);
    let (_, chart) = id_of(&mut s, "Costs & gains");
    run(&mut s, "chart.changeType", json!({"chart": chart, "type": "column"}));
    assert_eq!(order(&mut s, 1), names);
    run(&mut s, "chart.changeType", json!({"chart": chart, "type": "treemap"}));
    assert_eq!(order(&mut s, 1), names);
}

#[test]
fn a_copied_sheet_has_its_objects_in_the_same_order() {
    let mut s = opened(&MIXED);
    // An order that isn't the one the objects were read in.
    on(&mut s, "arrange.sendBackward", "Box G", json!({"toBack": true}));
    let first = order(&mut s, 1);
    assert_eq!(first, ["Box G", "Box A", "Picture B", "Box C", "Group D", "Chart of costs", "Alternate F"]);
    run(&mut s, "sheet.move", json!({"sheet": 0, "copy": true, "to": 2}));
    assert_eq!(order(&mut s, 1), first);
    // A group isn't copied, which the copying tells.
    let copied: Vec<String> = first.iter().filter(|name| *name != "Group D").cloned().collect();
    assert_eq!(order(&mut s, 2), copied);
    run(&mut s, "sheet.activate", json!({"sheet": 2}));
    on(&mut s, "arrange.bringForward", "Box A", json!({"toFront": true}));
    assert_eq!(order(&mut s, 1), first);
    assert_eq!(order(&mut s, 2).last().unwrap(), "Box A");
}

#[test]
fn edits_of_an_object_keep_its_place_among_the_others() {
    let mut s = opened(&MIXED);
    for name in ["Box A", "Picture B", "Chart of costs"] {
        on(&mut s, "object.move", name, json!({"at": "H3", "width": 70, "height": 50}));
    }
    let (_, shape) = id_of(&mut s, "Box C");
    run(&mut s, "chart.shapeOutline", json!({"kind": "shape", "id": shape, "color": "#FF0000"}));
    let (_, chart) = id_of(&mut s, "Chart of costs");
    run(&mut s, "chart.changeType", json!({"chart": chart, "type": "line"}));
    run(&mut s, "home.insertRows", json!({"rows": "1:2"}));
    run(&mut s, "home.deleteColumns", json!({"cols": "A:A"}));
    assert_eq!(order(&mut s, 1), MIXED);
    for at in [0, 3, 4] {
        let mut s = opened(&MIXED);
        let mut names = MIXED.to_vec();
        let name = names.remove(at);
        if name.starts_with("Group") {
            continue;
        }
        on(&mut s, "object.delete", name, json!({}));
        assert_eq!(order(&mut s, 1), names);
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(order(&mut s, 1), MIXED);
        run(&mut s, "edit.redo", json!({}));
        assert_eq!(order(&mut s, 1), names);
    }
}

#[test]
fn new_objects_come_last_also_after_one_was_deleted() {
    let mut s = opened(&["Box A", "Picture B", "Chart of costs", "Box C"]);
    on(&mut s, "arrange.sendBackward", "Box C", json!({"toBack": true}));
    on(&mut s, "object.delete", "Box C", json!({}));
    // Each new object goes over all there are, whatever their kinds.
    let new = [
        ("insert.picture", json!({"mime": "image/png", "base64": "iVBORw0KGgo=", "at": "M2"}), "<xdr:pic>"),
        ("insert.shape", json!({"kind": "ellipse", "at": "M8"}), r#"prst="ellipse""#),
        ("insert.chart", json!({"range": "A1:B4", "type": "column", "at": "M12"}), "/chart\""),
        ("insert.picture", json!({"mime": "image/png", "base64": "iVBORw0KGgo=", "at": "M32"}), "<xdr:pic>"),
        ("insert.shape", json!({"kind": "triangle", "at": "M42"}), r#"prst="triangle""#),
    ];
    let mut was = order(&mut s, 1);
    assert_eq!(was, ["Box A", "Picture B", "Chart of costs"]);
    for (command, params, has) in new {
        run(&mut s, command, params);
        let now = stacked(&saved(&mut s).package, 1);
        assert!(now.last().unwrap().1.contains(has), "{command}: {now:?}");
        let names: Vec<String> = now.into_iter().map(|(name, _)| name).collect();
        assert_eq!(names[..was.len()], was, "{command}");
        was = names;
    }
    // A workbook that was never in a file keeps its own order too.
    let mut back = open(&saved(&mut s).package).0;
    assert_eq!(order(&mut back, 1), was);
}

#[test]
fn arranging_is_relative_to_objects_of_every_kind() {
    let mut s = opened(&MIXED);
    let mut steps = vec![MIXED.map(str::to_string).to_vec()];
    let arrangements = [
        ("arrange.bringForward", "Box A", json!({"toFront": true}), 6),
        ("arrange.bringForward", "Picture B", json!({}), 1),
        ("arrange.sendBackward", "Chart of costs", json!({}), 2),
        ("arrange.sendBackward", "Alternate F", json!({"toBack": true}), 0),
        ("arrange.sendBackward", "Alternate F", json!({}), 0),
        ("arrange.bringForward", "Chart of costs", json!({"toFront": true}), 6),
        ("arrange.bringForward", "Picture B", json!({}), 3),
        ("arrange.sendBackward", "Box A", json!({"toBack": true}), 0),
    ];
    for (command, name, how, to) in arrangements {
        let mut want = steps.last().unwrap().clone();
        want.retain(|n| n != name);
        want.insert(to, name.to_string());
        on(&mut s, command, name, how);
        assert_eq!(order(&mut s, 1), want, "{command} {name}");
        steps.push(want);
    }
    // The selection pane lists them so, but for the group, which it can't show.
    let shown = |s: &mut Session| -> Vec<String> {
        run(s, "arrange.selectionPane", json!({})).as_array().unwrap().iter().map(|o| o["name"].as_str().unwrap().to_string()).collect()
    };
    let visible = |names: &[String]| names.iter().filter(|n| *n != "Group D").cloned().collect::<Vec<_>>();
    assert_eq!(shown(&mut s), visible(steps.last().unwrap()));
    // The front one is on top after opening the file again, and in the JSON form.
    let json = run(&mut s, "file.saveBytes", json!({"format": "json"}));
    let mut back = Session::new();
    run(&mut back, "file.open", json!({"name": "drawn.json", "base64": json["base64"]}));
    assert_eq!(order(&mut back, 1), visible(steps.last().unwrap()));
    let changes = steps.windows(2).filter(|w| w[0] != w[1]).count();
    steps.dedup();
    for want in steps.iter().rev().skip(1) {
        while order(&mut s, 1) != *want {
            run(&mut s, "edit.undo", json!({}));
        }
    }
    assert_eq!(steps.len(), changes + 1);
    assert_eq!(order(&mut s, 1), MIXED);
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(order(&mut s, 1), steps[1]);
}

#[test]
fn a_chart_moved_to_another_sheet_comes_last_there() {
    let mut s = opened(&MIXED);
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "insert.shape", json!({"kind": "ellipse", "at": "B2"}));
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    let (_, chart) = id_of(&mut s, "Chart of costs");
    run(&mut s, "chart.move", json!({"chart": chart, "sheet": "Text", "at": "B4"}));
    assert_eq!(order(&mut s, 2).last().unwrap(), "Chart of costs");
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "chart.move", json!({"chart": chart, "sheet": "Home", "at": "B4"}));
    let mut want: Vec<&str> = MIXED.to_vec();
    want.retain(|name| *name != "Chart of costs");
    want.push("Chart of costs");
    assert_eq!(order(&mut s, 1), want);
}

/// A workbook with a check box, which TuraExcel keeps without showing it, and a spin button, which
/// it has: their twins in the drawing are between the shapes.
pub(crate) fn with_two_controls() -> Vec<u8> {
    let mut s = Session::new();
    s.new_workbook();
    let control =
        |shape, kind, row| Control { shape, kind, link: Some("$D$9"), first: false, checked: false, anchor: [5, row, 7, row + 1], group: None };
    let package = with_controls(&saved(&mut s).package, &[control(1025, "Checkbox", 4), control(1026, "Spin", 8), control(1027, "Drop", 12)]);
    let mut parts = parts(&package);
    let drawing = String::from_utf8(parts.remove("xl/drawings/drawing9.xml").unwrap()).unwrap();
    // The sheet lists the controls in another order than the drawing.
    let sheet = String::from_utf8(parts.remove("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    let (start, rest) = sheet.split_once("<controls>").unwrap();
    let (entries, end) = rest.split_once("</controls>").unwrap();
    let entries: Vec<&str> = entries.split_inclusive("</mc:AlternateContent>").collect();
    let sheet = format!("{start}<controls>{}</controls>{end}", entries.into_iter().rev().collect::<String>());
    parts.insert("xl/worksheets/sheet1.xml".into(), sheet.into_bytes());
    let (root, twins) = drawing.split_at(drawing.find("<mc:AlternateContent").unwrap());
    let twins: Vec<&str> = twins.trim_end_matches("</xdr:wsDr>").split_inclusive("</mc:AlternateContent>").collect();
    assert_eq!(twins.len(), 3, "{drawing}");
    let boxes = ["Box A", "Box B", "Box C"].map(|name| object(name.len() as i64, name));
    let boxes: Vec<String> = boxes.iter().enumerate().map(|(i, b)| b.replace("id=\"7\"", &format!("id=\"{}\"", i + 2))).collect();
    let drawing = format!("{root}{}{}{}{}{}{}</xdr:wsDr>", twins[0], boxes[0], twins[1], boxes[1], twins[2], boxes[2]);
    parts.insert("xl/drawings/drawing9.xml".into(), drawing.into_bytes());
    zipped(parts)
}

const WITH_CONTROLS: [&str; 6] = ["Control 1025", "Box A", "Control 1026", "Box B", "Control 1027", "Box C"];

/// The drawing's twins of controls: hidden, and each naming the shape of the control of the same
/// name, which the sheet and the VML drawing have once.
fn assert_twins(package: &[u8], names: &[&str]) {
    let (sheet, vml) = (part(package, "xl/worksheets/sheet1.xml"), part(package, "xl/drawings/vmlDrawing1.vml"));
    for name in names {
        let control = sheet.split("<control ").find(|c| c.contains(&format!("name=\"{name}\""))).unwrap_or_else(|| panic!("{name}: {sheet}"));
        let control = format!(" {control}");
        let number = attrs(&control, "shapeId")[0];
        assert_eq!(vml.matches(&format!("id=\"_x0000_s{number}\"")).count(), 1, "{name}: {vml}");
        let twins: Vec<String> = stacked(package, 1).into_iter().filter(|(n, _)| n == name).map(|(_, xml)| xml).collect();
        assert_eq!(twins.len(), 1, "{name}");
        assert!(twins[0].contains(r#"hidden="1""#), "{}", twins[0]);
        assert_eq!(attrs(&twins[0], "spid"), [format!("_x0000_s{number}")], "{}", twins[0]);
        assert!(twins[0].contains(&format!("<xdr:cNvPr id=\"{number}\"")), "{}", twins[0]);
    }
}

#[test]
fn controls_hold_their_place_among_the_objects() {
    let controls = ["Control 1025", "Control 1026", "Control 1027"];
    let mut s = open(&with_two_controls()).0;
    let first = saved(&mut s).package;
    assert_eq!(order(&mut s, 1), WITH_CONTROLS);
    assert_twins(&first, &controls);
    let mut again = open(&first).0;
    assert_eq!(again.doc().unwrap().wb.sheet(0).unwrap().shapes.len(), 3, "a control is no shape");
    assert_eq!(order(&mut again, 1), WITH_CONTROLS);
    // The place of the twins goes with their rows, and notes take shape numbers of their own.
    run(&mut s, "home.insertRows", json!({"rows": "1:2"}));
    run(&mut s, "review.newComment", json!({"cell": "A1", "text": "Note"}));
    let moved = saved(&mut s).package;
    assert_twins(&moved, &controls);
    let rows = |package: &[u8]| -> Vec<i64> {
        let found = stacked(package, 1);
        found.iter().map(|(_, xml)| xml.split("<xdr:row>").nth(1).unwrap().split('<').next().unwrap().parse().unwrap()).collect()
    };
    assert_eq!(rows(&moved), rows(&first).iter().map(|row| row + 2).collect::<Vec<_>>());
    on(&mut s, "arrange.bringForward", "Control 1026", json!({"toFront": true}));
    on(&mut s, "arrange.sendBackward", "Box C", json!({"toBack": true}));
    assert_eq!(order(&mut s, 1), ["Box C", "Control 1025", "Box A", "Box B", "Control 1027", "Control 1026"]);
    on(&mut s, "object.delete", "Control 1026", json!({}));
    let without = saved(&mut s).package;
    assert_eq!(order(&mut s, 1), ["Box C", "Control 1025", "Box A", "Box B", "Control 1027"]);
    assert_twins(&without, &["Control 1025", "Control 1027"]);
}

#[test]
fn a_slicer_and_a_button_of_turaexcels_own_keep_their_place() {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": [["Region", "Qty"], ["East", 10], ["West", 20]]}));
    run(&mut s, "insert.table", json!({"range": "A1:B3", "header": true, "name": "Sales"}));
    run(&mut s, "insert.shape", json!({"kind": "ellipse", "at": "D2"}));
    run(&mut s, "insert.slicer", json!({"table": "Sales", "column": "Region", "at": "D8"}));
    run(&mut s, "insert.button", json!({"at": "D20"}));
    run(&mut s, "insert.picture", json!({"mime": "image/png", "base64": "iVBORw0KGgo=", "at": "D30"}));
    let kinds = |s: &mut Session| -> Vec<&'static str> {
        let kind = |xml: &str| {
            let known = [("<sle:slicer", "slicer"), ("compatExt", "button"), ("<xdr:pic>", "picture"), (r#"prst="ellipse""#, "shape")];
            known.iter().find(|(has, _)| xml.contains(has)).unwrap_or_else(|| panic!("{xml}")).1
        };
        stacked(&saved(s).package, 1).iter().map(|(_, xml)| kind(xml)).collect()
    };
    let want = ["shape", "slicer", "button", "picture"];
    assert_eq!(kinds(&mut s), want);
    let mut back = open(&saved(&mut s).package).0;
    assert_eq!(kinds(&mut back), want);
    let listed = run(&mut back, "arrange.selectionPane", json!({}));
    let slicer = listed.as_array().unwrap().iter().find(|o| o["kind"] == "slicer").unwrap()["id"].clone();
    run(&mut back, "arrange.bringForward", json!({"kind": "slicer", "id": slicer, "toFront": true}));
    assert_eq!(kinds(&mut back), ["shape", "button", "picture", "slicer"]);
    run(&mut back, "sheet.move", json!({"sheet": 0, "copy": true, "to": 1}));
    assert_eq!(kinds(&mut back), ["shape", "button", "picture", "slicer"]);
}

#[test]
fn two_slicers_and_two_buttons_keep_their_order_whatever_their_parts_say() {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": [["Region", "Qty"], ["East", 10], ["West", 20]]}));
    run(&mut s, "insert.table", json!({"range": "A1:B3", "header": true, "name": "Sales"}));
    for (column, at) in [("Region", "D8"), ("Qty", "G8")] {
        run(&mut s, "insert.slicer", json!({"table": "Sales", "column": column, "at": at}));
        run(&mut s, "insert.button", json!({"at": at, "text": column}));
    }
    let names = order(&mut s, 1);
    assert_eq!(names.len(), 4);
    // The drawing in reverse, with the parts of the slicers and controls as they were.
    let mut parts = parts(&saved(&mut s).package);
    let drawing = String::from_utf8(parts.remove("xl/drawings/drawing1.xml").unwrap()).unwrap();
    let mut pieces: Vec<String> = vec![];
    let (mut rest, mut depth, mut piece) = (&drawing[drawing.find("<xdr:wsDr").unwrap()..], 0, String::new());
    let mut root = String::new();
    while let Some(end) = rest.find('>') {
        let tag = &rest[..=end];
        let text = rest[end + 1..].find('<').map_or(rest.len(), |next| end + 1 + next);
        depth -= i32::from(tag.starts_with("</"));
        if root.is_empty() {
            root = tag.to_string();
        } else if depth > 0 {
            piece.push_str(&rest[..text]);
        }
        depth += i32::from(!tag.starts_with("</") && !tag.ends_with("/>"));
        if depth == 1 && !piece.is_empty() {
            pieces.push(std::mem::take(&mut piece));
        }
        rest = &rest[text..];
    }
    assert_eq!(pieces.len(), 4, "{drawing}");
    pieces.reverse();
    parts.insert("xl/drawings/drawing1.xml".into(), format!("{root}{}</xdr:wsDr>", pieces.concat()).into_bytes());
    let mut back = open(&zipped(parts)).0;
    let reversed: Vec<String> = names.into_iter().rev().collect();
    assert_eq!(order(&mut back, 1), reversed);
}

#[test]
fn twins_that_lead_nowhere_and_controls_listed_twice_do_no_harm() {
    let mut parts = parts(&with_two_controls());
    let edit = |data: &mut Vec<u8>, f: &dyn Fn(&str) -> String| {
        let text = String::from_utf8(std::mem::take(data)).unwrap();
        let new = f(&text);
        assert_ne!(new, text);
        *data = new.into_bytes();
    };
    // The spin button a second time, and a twin of a control the workbook hasn't.
    edit(parts.get_mut("xl/worksheets/sheet1.xml").unwrap(), &|x| {
        let entry = x.split_inclusive("</mc:AlternateContent>").find(|e| e.contains("shapeId=\"1026\"")).unwrap();
        let entry = &entry[entry.rfind("<mc:AlternateContent").unwrap()..];
        x.replace(entry, &entry.repeat(2))
    });
    edit(parts.get_mut("xl/drawings/drawing9.xml").unwrap(), &|x| x.replace("1027", "9999"));
    let mut s = open(&zipped(parts)).0;
    let ids: Vec<u32> = s.doc().unwrap().wb.sheet(0).unwrap().controls.iter().map(|c| c.id).collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    let now = order(&mut s, 1);
    assert_eq!(now[..4], ["Control 1025", "Box A", "Control 1026", "Box B"]);
    assert_eq!(now[4..], ["Box C", "Control 1026"], "the second spin button has no place of its own");
}
