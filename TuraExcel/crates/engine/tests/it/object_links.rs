//! Links on drawn objects (shapes, pictures, connectors, charts, groups): they stay with their
//! object through a save and through edits, their targets are never rewritten, and a save tells
//! about those it can't keep.

use std::collections::BTreeMap;
use std::io::Cursor;

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};
use turaexcel_engine::model::{ObjKind, Sheet};

use crate::saved_objects::{attrs, consistent, parts, run, zipped};

const DRAWING: &str = "xl/drawings/drawing1.xml";
const RELS: &str = "xl/drawings/_rels/drawing1.xml.rels";
const HYPERLINK: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";

const GROUP: &str = "<xdr:grpSpPr>";
const MEMBER: &str = "In the group";
const CHART: &str = r#"uri="http://schemas.openxmlformats.org/drawingml/2006/chart""#;

/// Each linked object, by something only its own XML has: the target, whether it is outside the
/// workbook, and the screen tip.
const LINKS: [(&str, &str, bool, Option<&str>); 11] = [
    ("Go to data", "#'Site data'!B4", false, Some("Data & sites")),
    ("Summary page", "#Summary!A1", false, None),
    ("Print area", "#Home!A30:C32", false, None),
    ("Enrolled patients", "#Enrolled", false, None),
    (r#"prst="line""#, "https://example.org/a?x=1&y=2%20z#part", true, Some("Protocol \"v2\"")),
    ("r:embed", "mailto:trial@example.org?subject=Site%20visit", true, None),
    (CHART, "other-file.xlsx#'Data 1'!A1", true, Some("The other file")),
    (r#"uri="http://schemas.microsoft.com/office/drawing/2014/chartex""#, "#Summary!A1", false, Some("Same target")),
    ("<a:custGeom>", "#Enrolled", false, Some("Ink")),
    (GROUP, "#'Site data'!B4", false, Some("The whole group")),
    (MEMBER, "#Summary!A1", false, None),
];

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

fn unescaped(text: &str) -> String {
    text.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn text(parts: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
    String::from_utf8(parts[name].clone()).unwrap()
}

fn relation(id: &str, target: &str, external: bool) -> String {
    let mode = if external { r#" TargetMode="External""# } else { "" };
    format!(r#"<Relationship Id="{id}" Type="{HYPERLINK}" Target="{}"{mode}/>"#, escaped(target))
}

/// `package` with more relations of the drawing, and `edit` made to the drawing.
fn edited(package: &[u8], relations: &str, edit: impl FnOnce(String) -> String) -> Vec<u8> {
    let mut parts = parts(package);
    parts.insert(DRAWING.into(), edit(text(&parts, DRAWING)).into_bytes());
    parts.insert(RELS.into(), text(&parts, RELS).replace("</Relationships>", &format!("{relations}</Relationships>")).into_bytes());
    zipped(parts)
}

/// The drawing with `xml` in the properties of every object that has `marker`.
fn with_child(drawing: &str, marker: &str, xml: &str) -> String {
    let mut found = 0;
    let objects = drawing.split("<xdr:cNvPr ").enumerate().map(|(i, object)| {
        if i == 0 || !object.contains(marker) {
            return object.to_string();
        }
        found += 1;
        let (attrs, rest) = object.split_once("/>").unwrap();
        format!("{attrs}>{xml}</xdr:cNvPr>{rest}")
    });
    let out = objects.collect::<Vec<_>>().join("<xdr:cNvPr ");
    assert!(found > 0, "{marker}: {drawing}");
    out
}

fn anchored(object: &str) -> String {
    format!(
        "<xdr:twoCellAnchor><xdr:from><xdr:col>5</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>40</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>8</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>44</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>{object}<xdr:clientData/></xdr:twoCellAnchor>"
    )
}

/// A shape whose only text is `runs`.
fn shape(id: u32, properties: &str, runs: &str) -> String {
    format!(
        r#"<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="{id}" name="Box {id}">{properties}</xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr/><a:p>{runs}</a:p></xdr:txBody></xdr:sp>"#
    )
}

/// The opened workbook: sheet "Home" with one object of each kind, and sheets they lead to.
pub(crate) fn package() -> Vec<u8> {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Home"}));
    for name in ["Site data", "Summary"] {
        run(&mut s, "home.insertSheet", json!({"name": name}));
    }
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    run(&mut s, "formulas.defineName", json!({"name": "Enrolled", "refersTo": "='Site data'!$B$4"}));
    run(&mut s, "range.setValues", json!({"range": "A1", "values": [["Site", "Beds"], ["East", 10], ["West", 20], ["North", 30]]}));
    for (kind, label, at) in [
        ("textBox", "Go to data", "D2"),
        ("rectangle", "Summary page", "D8"),
        ("ellipse", "Print area", "D14"),
        ("roundedRectangle", "Enrolled patients", "D20"),
    ] {
        run(&mut s, "insert.shape", json!({"kind": kind, "text": label, "at": at}));
    }
    let mut png = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(4, 4).write_to(&mut png, image::ImageFormat::Png).unwrap();
    run(&mut s, "insert.picture", json!({"base64": base64_encode(&png.into_inner()), "at": "H2"}));
    run(&mut s, "insert.chart", json!({"range": "A1:B4", "type": "column", "at": "H8"}));
    run(&mut s, "insert.chart", json!({"range": "A1:B4", "type": "waterfall", "at": "P8"}));
    run(&mut s, "draw.stroke", json!({"points": [[10, 10], [60, 40], [90, 20]], "color": "#FF0000", "width": 2}));
    let file = saved(&mut s).0;
    let group = format!(
        r#"<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id="40" name="Group 40"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr><a:xfrm/></xdr:grpSpPr>{}</xdr:grpSp>"#,
        shape(41, "", &format!("<a:r><a:t>{MEMBER}</a:t></a:r>")).replace("></xdr:cNvPr>", "/>")
    );
    let connector = r#"<xdr:cxnSp macro=""><xdr:nvCxnSpPr><xdr:cNvPr id="42" name="Connector 42"/><xdr:cNvCxnSpPr/></xdr:nvCxnSpPr><xdr:spPr><a:prstGeom prst="line"><a:avLst/></a:prstGeom></xdr:spPr></xdr:cxnSp>"#;
    // The group's relations have the ids TuraExcel would give to its own.
    let id = |marker: &str, i: usize| match marker {
        GROUP => "rId6".to_string(),
        MEMBER => "rId9".to_string(),
        _ => format!("rId{}", 100 + i),
    };
    let relations: String = LINKS.iter().enumerate().map(|(i, (marker, target, external, _))| relation(&id(marker, i), target, *external)).collect();
    edited(&file, &relations, |drawing| {
        let drawing = drawing.replace("</xdr:wsDr>", &format!("{}{}</xdr:wsDr>", anchored(&group), anchored(connector)));
        LINKS.iter().enumerate().fold(drawing, |drawing, (i, (marker, _, _, tip))| {
            let tip = tip.map(|tip| format!(" tooltip=\"{}\"", escaped(tip))).unwrap_or_default();
            with_child(&drawing, marker, &format!(r#"<a:hlinkClick r:id="{}"{tip}/>"#, id(marker, i)))
        })
    })
}

fn open(package: &[u8]) -> (Session, Vec<String>) {
    let mut s = Session::new();
    let opened = run(&mut s, "file.open", json!({"name": "links.xlsx", "base64": base64_encode(package)}));
    (s, told(&opened))
}

fn told(result: &Json) -> Vec<String> {
    result["warnings"].as_array().into_iter().flatten().filter_map(Json::as_str).map(str::to_string).collect()
}

/// The saved package, and what saving told.
fn saved(s: &mut Session) -> (Vec<u8>, Vec<String>) {
    let saved = run(s, "file.saveBytes", json!({"format": "xlsx"}));
    (base64_decode(saved["base64"].as_str().unwrap()).unwrap(), told(&saved))
}

/// The links of the objects with `marker` in drawing `n` of a saved package: target, whether it is
/// outside the workbook, and screen tip. `None` for an object without a link.
fn links_of(parts: &BTreeMap<String, String>, n: usize, marker: &str) -> Vec<Option<(String, bool, Option<String>)>> {
    let rels = &parts[&format!("xl/drawings/_rels/drawing{n}.xml.rels")];
    let objects = parts[&format!("xl/drawings/drawing{n}.xml")].split("<xdr:cNvPr ").skip(1);
    objects
        .filter(|object| object.contains(marker))
        .map(|object| {
            let link = object.split_once("<a:hlinkClick")?.1.split('>').next().unwrap();
            let id = attrs(link, "r:id")[0];
            let rel = rels.split("<Relationship").find(|r| attrs(r, "Id") == [id]).unwrap();
            assert_eq!(attrs(rel, "Type"), [HYPERLINK], "{rel}");
            let tip = attrs(link, "tooltip").first().map(|tip| unescaped(tip));
            Some((unescaped(attrs(rel, "Target")[0]), attrs(rel, "TargetMode") == ["External"], tip))
        })
        .collect()
}

/// Checks that drawing `n` has every object of [`LINKS`] with its link, but for those `gone`, and
/// no relation that belongs to none.
fn check(package: &[u8], n: usize, gone: &[&str]) {
    let parts = consistent(package);
    for (marker, target, external, tip) in LINKS {
        let found = links_of(&parts, n, marker);
        assert_eq!(found.is_empty(), gone.contains(&marker), "{marker}");
        for link in found {
            assert_eq!(link, Some((target.to_string(), external, tip.map(str::to_string))), "{marker}");
        }
    }
    let rels = &parts[&format!("xl/drawings/_rels/drawing{n}.xml.rels")];
    assert_eq!(rels.matches(HYPERLINK).count(), LINKS.len() - gone.len(), "{rels}");
}

fn home(s: &Session) -> &Sheet {
    s.doc().unwrap().wb.sheet(0).unwrap()
}

fn labelled(s: &Session, label: &str) -> u32 {
    home(s).shapes.iter().find(|sh| sh.text == label).unwrap().id
}

#[test]
fn every_kind_of_object_keeps_its_link() {
    let (mut s, _) = open(&package());
    for protect in [false, true] {
        if protect {
            run(&mut s, "review.protectSheet", json!({}));
        }
        let (file, told) = saved(&mut s);
        check(&file, 1, &[]);
        assert_eq!(told, Vec::<String>::new());
        s = open(&file).0;
    }
}

#[test]
fn edits_of_the_workbook_leave_the_targets_as_they_are() {
    let (mut s, _) = open(&package());
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "home.insertRows", json!({"rows": "2:3"}));
    run(&mut s, "sheet.rename", json!({"sheet": 1, "name": "Centres"}));
    run(&mut s, "formulas.defineName", json!({"name": "Patients", "oldName": "Enrolled", "refersTo": "=Centres!$B$6"}));
    run(&mut s, "home.deleteSheet", json!({"sheet": 2}));
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    let at = |s: &Session| home(s).shapes[0].anchor.cell;
    let before = at(&s);
    run(&mut s, "home.insertRows", json!({"rows": "1:2"}));
    run(&mut s, "home.insertColumns", json!({"columns": "A:A"}));
    assert_eq!((at(&s).row, at(&s).col), (before.row + 2, before.col + 1));
    check(&saved(&mut s).0, 1, &[]);
}

#[test]
fn a_copied_sheet_has_the_links_of_the_copied_objects() {
    let (mut s, _) = open(&package());
    let copied = run(&mut s, "sheet.move", json!({"sheet": 0, "copy": true, "to": 3}));
    // The group stays behind, with its links.
    assert!(told(&copied).iter().any(|w| w.contains("groups") && w.contains("links")), "{copied}");
    let (file, _) = saved(&mut s);
    check(&file, 1, &[]);
    check(&file, 2, &[GROUP, MEMBER]);
    run(&mut s, "home.deleteSheet", json!({"sheet": 0}));
    check(&saved(&mut s).0, 1, &[GROUP, MEMBER]);
}

#[test]
fn a_deleted_object_takes_only_its_own_link_and_undo_brings_it_back() {
    let (mut s, _) = open(&package());
    let label = "Summary page";
    let id = labelled(&s, label);
    run(&mut s, "object.delete", json!({"kind": "shape", "id": id}));
    check(&saved(&mut s).0, 1, &[label]);
    run(&mut s, "edit.undo", json!({}));
    check(&saved(&mut s).0, 1, &[]);
    run(&mut s, "edit.redo", json!({}));
    check(&saved(&mut s).0, 1, &[label]);
    let chart = home(&s).charts[0].id;
    run(&mut s, "object.delete", json!({"kind": "chart", "id": chart}));
    check(&saved(&mut s).0, 1, &[label, CHART]);
}

#[test]
fn edits_of_an_object_keep_its_link() {
    let (mut s, _) = open(&package());
    let shape = labelled(&s, "Go to data");
    run(&mut s, "object.move", json!({"kind": "shape", "id": shape, "at": "B30", "width": 200, "height": 90, "rotation": 15}));
    run(&mut s, "shape.setText", json!({"id": shape, "text": "Go to data now"}));
    run(&mut s, "chart.shapeFill", json!({"kind": "shape", "id": shape, "color": "#00FF00"}));
    run(&mut s, "arrange.bringForward", json!({"kind": "shape", "id": shape, "toFront": true}));
    let image = home(&s).images[0].id;
    run(&mut s, "object.move", json!({"kind": "image", "id": image, "at": "B40"}));
    let chart = home(&s).charts[0].id;
    for edit in [
        json!({"title": "Beds"}),
        json!({"type": "line"}),
        json!({"type": "pie", "width": 300}),
        json!({"type": "column", "legend": "right", "dataLabels": true}),
    ] {
        let mut edit = edit;
        edit["chart"] = json!(chart);
        run(&mut s, "chart.set", edit.clone());
        check(&saved(&mut s).0, 1, &[]);
    }
    run(&mut s, "chart.selectData", json!({"chart": chart, "range": "A1:B3"}));
    check(&saved(&mut s).0, 1, &[]);
    // A chart written anew, as one of the newer kinds, and one on another sheet.
    run(&mut s, "chart.set", json!({"chart": chart, "type": "funnel"}));
    let parts = consistent(&saved(&mut s).0);
    let newer = links_of(&parts, 1, LINKS[7].0);
    assert!(newer.len() == 2 && newer.iter().flatten().any(|(target, ..)| target == LINKS[6].1), "{newer:?}");
    run(&mut s, "chart.set", json!({"chart": chart, "type": "column"}));
    run(&mut s, "chart.move", json!({"chart": chart, "sheet": "Summary", "at": "B2"}));
    let file = saved(&mut s).0;
    check(&file, 1, &[CHART]);
    let moved = links_of(&consistent(&file), 2, CHART);
    assert_eq!(moved, [Some((LINKS[6].1.to_string(), true, LINKS[6].3.map(str::to_string)))]);
}

/// An equation is in the file twice, for programs that know Office Math and for those that don't.
#[test]
fn both_forms_of_an_equation_have_its_link() {
    const EQUATION: &str = "gridcraft:latex";
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "insert.equation", json!({"latex": "x^2", "at": "B2"}));
    let mut parts = parts(&saved(&mut s).0);
    let drawing = with_child(
        &text(&parts, DRAWING),
        EQUATION,
        r#"<a:hlinkClick xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId7" tooltip="Why"/>"#,
    );
    parts.insert(DRAWING.into(), drawing.into_bytes());
    let relations = relation("rId7", "https://example.org/proof", true);
    let rels = format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{relations}</Relationships>"#);
    assert!(parts.insert(RELS.into(), rels.into_bytes()).is_none());
    let (mut s, _) = open(&zipped(parts));
    let id = s.doc().unwrap().wb.sheet(0).unwrap().shapes[0].id;
    run(&mut s, "equation.edit", json!({"id": id, "latex": "\\frac{a}{b}"}));
    let parts = crate::saved_objects::parts(&saved(&mut s).0);
    let parts = parts.into_iter().map(|(name, data)| (name, String::from_utf8_lossy(&data).into_owned())).collect();
    let link = Some(("https://example.org/proof".to_string(), true, Some("Why".to_string())));
    assert_eq!(links_of(&parts, 1, EQUATION), [link.clone(), link]);
}

#[test]
fn links_that_cannot_be_kept_are_told() {
    let click = r#"<a:hlinkClick r:id="rId200"/>"#;
    let run_link = format!(r#"<a:r><a:rPr lang="en-US">{click}</a:rPr><a:t>Part of it</a:t></a:r>"#);
    let hover = shape(52, &format!("{click}{}", click.replace("Click", "Hover")), "<a:r><a:t>Hover</a:t></a:r>");
    let objects = [
        shape(50, "", &run_link),
        shape(51, r#"<a:hlinkClick r:id="rId999"/>"#, "<a:r><a:t>No relation</a:t></a:r>"),
        hover,
        // A picture that is not in the file, which TuraExcel can't show or keep.
        format!(
            r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="53" name="Outside 53">{click}</xdr:cNvPr><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:link="rId200"/></xdr:blipFill><xdr:spPr/></xdr:pic>"#
        ),
    ];
    let anchors: String = objects.iter().map(|o| anchored(o)).collect();
    let file = edited(&package(), &relation("rId200", "https://example.org/lost", true), |drawing| {
        let click = drawing.split(CHART).next().unwrap().rfind("<a:hlinkClick").unwrap();
        let end = click + drawing[click..].find("/>").unwrap() + 2;
        let drawing = format!("{}{}{}", &drawing[..end], r#"<a:hlinkHover r:id="rId200"/>"#, &drawing[end..]);
        drawing.replace("</xdr:wsDr>", &format!("{anchors}</xdr:wsDr>"))
    });
    let (mut s, opening) = open(&file);
    let about = |told: &[String]| told.iter().filter(|w| w.contains("links")).cloned().collect::<Vec<_>>().join("\n");
    for told in [about(&opening), about(&saved(&mut s).1)] {
        for name in ["Box 51", "Outside 53", "Home"] {
            assert!(told.contains(name), "{name}: {told}");
        }
        // Links on the text of a shape and for pointing at it are kept with its look.
        assert!(!told.contains("Box 50") && !told.contains("Box 52"), "{told}");
    }
    // A link TuraExcel keeps stays, though another of the same object goes.
    let parts = consistent(&saved(&mut s).0);
    assert_eq!(links_of(&parts, 1, "Hover"), [Some(("https://example.org/lost".to_string(), true, None))]);
    // Without its object a link is no longer missed; what is told about the copy names the copy.
    for label in ["Part of it", "No relation", "Hover"] {
        let id = labelled(&s, label);
        run(&mut s, "object.delete", json!({"kind": "shape", "id": id}));
    }
    let told = about(&saved(&mut s).1);
    assert!(told.contains("Outside 53") && !told.contains("Box"), "{told}");
    let chart = home(&s).charts[0].id;
    run(&mut s, "chart.move", json!({"chart": chart, "sheet": "Summary"}));
    let told = about(&saved(&mut s).1);
    assert!(told.contains("(for pointing at it) (Summary)"), "{told}");
    for _ in 0..3 {
        run(&mut s, "edit.undo", json!({}));
    }
    run(&mut s, "sheet.move", json!({"sheet": 0, "copy": true, "to": 1}));
    run(&mut s, "home.deleteSheet", json!({"sheet": 0}));
    let told = about(&saved(&mut s).1);
    assert!(told.contains("Box 51") && told.contains("Home (2)"), "{told}");
}

/// TuraExcel's own format has the objects, so it has their links; a file from before has none.
#[test]
fn a_turaexcel_workbook_has_the_links() {
    let (mut s, _) = open(&package());
    let saved_json = run(&mut s, "file.saveBytes", json!({"format": "json"}));
    let data: Json = serde_json::from_slice(&base64_decode(saved_json["base64"].as_str().unwrap()).unwrap()).unwrap();
    let reopened = |data: &Json| {
        let mut s = Session::new();
        run(&mut s, "file.open", json!({"name": "links.json", "base64": base64_encode(data.to_string().as_bytes())}));
        s
    };
    check(&saved(&mut reopened(&data)).0, 1, &[GROUP, MEMBER]);
    fn each_link(data: &mut Json, f: &mut dyn FnMut(&mut serde_json::Map<String, Json>)) {
        match data {
            Json::Object(o) => {
                if o.contains_key("anchor") && o.contains_key("link") {
                    f(o);
                }
                o.values_mut().for_each(|v| each_link(v, f));
            }
            Json::Array(a) => a.iter_mut().for_each(|v| each_link(v, f)),
            _ => {}
        }
    }
    // A target that only an edited file can have: it must not become a missing part.
    let mut odd = data.clone();
    each_link(&mut odd, &mut |o| o["link"] = json!({"target": "../nowhere.xml"}));
    consistent(&saved(&mut reopened(&odd)).0);
    let (mut old, mut removed) = (data, 0);
    each_link(&mut old, &mut |o| removed += usize::from(o.remove("link").is_some()));
    assert_eq!(removed, LINKS.len() - 2);
    let mut s = reopened(&old);
    let sheet = home(&s);
    assert_eq!((sheet.shapes.len(), sheet.images.len(), sheet.charts.len()), (6, 1, 2));
    assert!(sheet.object_ref(sheet.images[0].id).is_some_and(|o| o.kind == ObjKind::Image));
    let parts = consistent(&saved(&mut s).0);
    assert!(!parts[DRAWING].contains("hlinkClick"));
}

/// `insert.link` with `kind` and `id` puts a link on a new shape or picture: a place in the
/// workbook is saved as `#Sheet!A1` inside the package, an address outside it, and both come back
/// on reopening; `remove` takes it away, and objects that can't carry one are refused.
#[test]
fn insert_link_links_a_shape_or_picture() {
    let mut s = Session::new();
    s.new_workbook();
    let shape = run(&mut s, "insert.shape", json!({"kind": "rectangle", "at": "C3", "width": 100, "height": 40}))["shape"].as_u64().unwrap();
    let chart = {
        run(&mut s, "range.setValues", json!({"range": "A1", "values": [["Qty"], [3], [5]]}));
        run(&mut s, "insert.chart", json!({"range": "A1:A3", "type": "column", "at": "H2"}))["chart"].as_u64().unwrap()
    };
    let done = run(&mut s, "insert.link", json!({"kind": "shape", "id": shape, "target": "Sheet1!B9", "tooltip": "Totals"}));
    assert_eq!(done["link"], json!("#Sheet1!B9"));
    let link =
        s.doc().unwrap().wb.active().unwrap().object_link(turaexcel_engine::model::ObjRef::new(ObjKind::Shape, shape as u32)).cloned().unwrap();
    assert_eq!((link.target.as_str(), link.external, link.tooltip.as_deref()), ("#Sheet1!B9", false, Some("Totals")));
    // Undo takes the link away again.
    run(&mut s, "edit.undo", json!({}));
    assert!(s.doc().unwrap().wb.active().unwrap().object_link(turaexcel_engine::model::ObjRef::new(ObjKind::Shape, shape as u32)).is_none());
    run(&mut s, "insert.link", json!({"kind": "shape", "id": shape, "target": "https://example.org/plan"}));
    let (bytes, _) = saved(&mut s);
    let parts = consistent(&bytes);
    assert!(parts[DRAWING].contains("hlinkClick"));
    assert!(parts[RELS].contains(r#"Target="https://example.org/plan" TargetMode="External""#), "{}", parts[RELS]);
    let (reopened, _) = open(&bytes);
    let sheet = reopened.doc().unwrap().wb.active().unwrap();
    let link = sheet.shapes.iter().find_map(|x| x.link.clone()).unwrap();
    assert_eq!((link.target.as_str(), link.external), ("https://example.org/plan", true));
    run(&mut s, "insert.link", json!({"kind": "shape", "id": shape, "remove": true}));
    assert!(s.doc().unwrap().wb.active().unwrap().shapes.iter().all(|x| x.link.is_none()));
    assert!(s.execute("insert.link", json!({"kind": "chart", "id": chart, "target": "Sheet1!A1"})).is_err());
    assert!(s.execute("insert.link", json!({"kind": "shape", "id": 9999, "target": "Sheet1!A1"})).is_err());
    assert!(s.execute("insert.link", json!({"kind": "shape", "id": shape})).is_err(), "a target is needed");
}
