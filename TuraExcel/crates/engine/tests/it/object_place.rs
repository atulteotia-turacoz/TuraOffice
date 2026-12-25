//! The place of drawn objects (shapes, lines, pictures, charts, groups): one nobody moved keeps the
//! anchor the file has, whatever TuraExcel makes of the width of a column, and rows and columns
//! inserted or deleted shift it as Excel does.

use std::collections::BTreeMap;

use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::model::{ObjKind, ObjRef, Sheet};

use crate::drawn_objects::{Corner, RECT, anchors, one_cell, open, package, saved, shape, two_cell};
use crate::saved_objects::run;

const OBJECTS: [(&str, &str); 5] = [("Box", "shape"), ("Line", "shape"), ("Photo", "image"), ("Chart", "chart"), ("Group", "")];

fn object(name: &str) -> String {
    match name {
        "Box" => shape(r#"macro="" textlink="""#, r#"id="2" name="Box""#, "/>", RECT, ""),
        "Line" => r#"<xdr:cxnSp macro=""><xdr:nvCxnSpPr><xdr:cNvPr id="3" name="Line"/><xdr:cNvCxnSpPr/></xdr:nvCxnSpPr><xdr:spPr><a:prstGeom prst="line"><a:avLst/></a:prstGeom></xdr:spPr></xdr:cxnSp>"#.into(),
        "Photo" => format!(
            r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="4" name="Photo"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId1"/><a:stretch/></xdr:blipFill><xdr:spPr>{RECT}</xdr:spPr></xdr:pic>"#
        ),
        "Chart" => r#"<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="5" name="Chart 4"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId4"/></a:graphicData></a:graphic></xdr:graphicFrame>"#.into(),
        _ => format!(
            r#"<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id="6" name="Group"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr/>{}</xdr:grpSp>"#,
            shape(r#"macro="" textlink="""#, r#"id="7" name="Member""#, "/>", RECT, "")
        ),
    }
}

/// A workbook with one object of every kind, each anchored by `anchor`.
fn workbook(anchor: impl Fn(&str) -> String) -> Vec<u8> {
    package(&OBJECTS.iter().map(|(name, _)| anchor(&object(name))).collect::<String>())
}

/// The start tag of an object's anchor, and the columns, rows and offsets of its corners, its size
/// and its position, in the order they are in.
type Place = (String, Vec<i64>);

fn places_in(package: &[u8]) -> BTreeMap<String, Place> {
    let place = |xml: String| {
        let (start, rest) = xml.split_once('>').unwrap();
        // The object, by the element it is and not by its name, which isn't what this is about.
        let (object, tag) = ["sp", "cxnSp", "pic", "graphicFrame", "grpSp"]
            .iter()
            .flat_map(|tag| [(format!("<xdr:{tag}>"), tag), (format!("<xdr:{tag} "), tag)])
            .filter_map(|(open, tag)| Some((rest.find(&open)?, *tag)))
            .min()
            .unwrap();
        let name = match tag {
            "pic" => "Photo",
            "graphicFrame" => "Chart",
            "grpSp" => "Group",
            _ if rest.contains(r#"prst="line""#) => "Line",
            _ => "Box",
        };
        let numbers = rest[..object].split(|c: char| !c.is_ascii_digit() && c != '-').filter_map(|n| n.parse().ok()).collect();
        (name.to_string(), (start.to_string(), numbers))
    };
    anchors(package, 1).into_values().map(place).collect()
}

fn places(s: &mut Session) -> BTreeMap<String, Place> {
    places_in(&saved(s).package)
}

fn every(start: &str, numbers: &[i64]) -> BTreeMap<String, Place> {
    OBJECTS.iter().map(|(name, _)| (name.to_string(), (start.to_string(), numbers.to_vec()))).collect()
}

fn home(s: &Session) -> &Sheet {
    s.doc().unwrap().wb.sheet(0).unwrap()
}

fn id_of(s: &Session, name: &str) -> u32 {
    let sheet = home(s);
    match name {
        "Box" => sheet.shapes[0].id,
        "Line" => sheet.shapes[1].id,
        "Photo" => sheet.images[0].id,
        _ => sheet.charts[0].id,
    }
}

fn width(s: &Session, (kind, id): &(String, u32)) -> f32 {
    home(s).object_anchor(ObjRef::new(ObjKind::parse(kind).unwrap(), *id)).unwrap().width
}

fn shape_and_chart(s: &Session) -> [(String, u32); 2] {
    [("shape".to_string(), id_of(s, "Box")), ("chart".to_string(), id_of(s, "Chart"))]
}

/// An offset larger than its column, at either corner, as Excel writes it on a screen with larger
/// columns than TuraExcel's.
const FROM: Corner = [1, 9_186_333, 3, 12_345];
const TO: Corner = [5, 9_186_333, 9, 1_234_567];

fn numbers(from: Corner, to: Corner) -> Vec<i64> {
    [from, to].concat()
}

#[test]
fn an_object_nobody_moved_keeps_its_anchor() {
    for edit_as in ["", r#" editAs="twoCell""#, r#" editAs="oneCell""#, r#" editAs="absolute""#] {
        let mut s = open(&workbook(|object| two_cell(edit_as, FROM, TO, object, ""))).0;
        let expected = every(&format!("<xdr:twoCellAnchor{edit_as}"), &numbers(FROM, TO));
        assert_eq!(places(&mut s), expected);
        run(&mut s, "cell.set", json!({"cell": "A1", "input": "New"}));
        let again = saved(&mut s).package;
        assert_eq!(places_in(&again), expected);
        assert_eq!(places(&mut open(&again).0), expected);
    }
    let mut s = open(&workbook(|object| one_cell([2, 12_345, 3, 54_321], [1_234_567, 765_432], object))).0;
    assert_eq!(places(&mut s), every("<xdr:oneCellAnchor", &[2, 12_345, 3, 54_321, 1_234_567, 765_432]));
    let absolute = |object: &str| {
        format!(
            r#"<xdr:absoluteAnchor><xdr:pos x="1234567" y="765432"/><xdr:ext cx="1111111" cy="2222222"/>{object}<xdr:clientData/></xdr:absoluteAnchor>"#
        )
    };
    let mut s = open(&workbook(absolute)).0;
    assert_eq!(places(&mut s), every("<xdr:absoluteAnchor", &[1_234_567, 765_432, 1_111_111, 2_222_222]));
}

#[test]
fn the_width_of_a_column_is_no_part_of_an_anchor() {
    let (from, to) = ([1, 0, 3, 0], [5, 123_456, 9, 0]);
    let mut s = open(&workbook(|object| two_cell("", from, to, object, ""))).0;
    let before = places(&mut s);
    let objects = shape_and_chart(&s);
    let was = objects.each_ref().map(|o| width(&s, o));
    for (new, wider) in [(3.0, false), (200.0, true)] {
        run(&mut s, "home.columnWidth", json!({"cols": "D:D", "width": new}));
        assert_eq!(places(&mut s), before);
        for (object, was) in objects.iter().zip(was) {
            assert_eq!(width(&s, object) > was, wider, "what is seen follows the column");
            assert_ne!(width(&s, object), was);
        }
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(places(&mut s), before);
    }
    // One that keeps its size ends somewhere else.
    let mut s = open(&workbook(|object| two_cell(r#" editAs="oneCell""#, from, to, object, ""))).0;
    let was = shape_and_chart(&s).each_ref().map(|o| width(&s, o));
    run(&mut s, "home.columnWidth", json!({"cols": "D:D", "width": 200}));
    assert_eq!(shape_and_chart(&s).each_ref().map(|o| width(&s, o)), was);
    for (name, (_, now)) in places(&mut s) {
        assert_eq!(now[..4], from, "{name}");
        assert!(now[4] < to[0], "{name}: {now:?}");
    }
}

#[test]
fn inserted_and_deleted_columns_and_rows_shift_the_cells_only() {
    let mut s = open(&workbook(|object| two_cell("", FROM, TO, object, ""))).0;
    let [[c1, o1, r1, p1], [c2, o2, r2, p2]] = [FROM, TO];
    let is = |from: Corner, to: Corner| every("<xdr:twoCellAnchor", &numbers(from, to));
    run(&mut s, "home.insertColumns", json!({"cols": "A:A"}));
    assert_eq!(places(&mut s), is([c1 + 1, o1, r1, p1], [c2 + 1, o2, r2, p2]));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "home.insertColumns", json!({"cols": "D:D"}));
    assert_eq!(places(&mut s), is(FROM, [c2 + 1, o2, r2, p2]));
    run(&mut s, "home.insertRows", json!({"rows": "5:6"}));
    assert_eq!(places(&mut s), is(FROM, [c2 + 1, o2, r2 + 2, p2]));
    run(&mut s, "home.deleteColumns", json!({"cols": "D:D"}));
    run(&mut s, "home.deleteRows", json!({"rows": "1:1"}));
    assert_eq!(places(&mut s), is([c1, o1, r1 - 1, p1], [c2, o2, r2 + 1, p2]));
    // A corner whose own column goes is at the start of the one that takes its place.
    run(&mut s, "home.deleteColumns", json!({"cols": "F:F"}));
    assert_eq!(places(&mut s), is([c1, o1, r1 - 1, p1], [c2, 0, r2 + 1, p2]));
}

#[test]
fn an_object_that_only_moves_keeps_its_size_when_a_column_is_inserted_in_it() {
    let (from, to) = ([1, 1000, 3, 0], [5, 123_456, 9, 0]);
    let mut s = open(&workbook(|object| two_cell(r#" editAs="oneCell""#, from, to, object, ""))).0;
    let was = shape_and_chart(&s).each_ref().map(|o| width(&s, o));
    run(&mut s, "home.insertColumns", json!({"cols": "A:A"}));
    let shifted = every(r#"<xdr:twoCellAnchor editAs="oneCell""#, &numbers([2, 1000, 3, 0], [6, 123_456, 9, 0]));
    assert_eq!(places(&mut s), shifted);
    run(&mut s, "home.columnWidth", json!({"cols": "D:D", "width": 30}));
    run(&mut s, "home.insertColumns", json!({"cols": "D:D"}));
    assert_eq!(shape_and_chart(&s).each_ref().map(|o| width(&s, o)), was);
    for (name, (start, now)) in places(&mut s) {
        assert_eq!((start.as_str(), &now[..4]), (r#"<xdr:twoCellAnchor editAs="oneCell""#, &[2, 1000, 3, 0][..]), "{name}");
        assert!(now[4] < 7, "{name} ends where its size does: {now:?}");
    }
    // One anchored by a cell and a size has both still.
    let mut s = open(&workbook(|object| one_cell([2, 12_345, 3, 54_321], [4_234_567, 765_432], object))).0;
    run(&mut s, "home.insertColumns", json!({"cols": "A:A"}));
    run(&mut s, "home.insertColumns", json!({"cols": "E:E"}));
    assert_eq!(places(&mut s), every("<xdr:oneCellAnchor", &[3, 12_345, 3, 54_321, 4_234_567, 765_432]));
}

#[test]
fn only_the_object_that_was_moved_or_resized_gets_a_new_place() {
    let mut s = open(&workbook(|object| two_cell("", FROM, TO, object, ""))).0;
    let before = places(&mut s);
    for (name, kind) in OBJECTS.iter().filter(|(_, kind)| !kind.is_empty()) {
        let id = id_of(&s, name);
        for edit in [json!({"at": "K20"}), json!({"width": 333}), json!({"height": 77})] {
            let mut edit = edit;
            edit["kind"] = json!(kind);
            edit["id"] = json!(id);
            run(&mut s, "object.move", edit.clone());
            let now = places(&mut s);
            for (other, place) in &before {
                assert_eq!(&now[other] != place, other == name, "{other} after {edit}");
            }
            run(&mut s, "edit.undo", json!({}));
        }
    }
    // Down only: across, all is as it was. An anchor by cell and size stays one.
    let id = id_of(&s, "Box");
    run(&mut s, "object.move", json!({"kind": "shape", "id": id, "at": "B30"}));
    let (_, now) = places(&mut s).remove("Box").unwrap();
    assert_eq!((now[0], now[1], now[2], now[4], now[5]), (FROM[0], FROM[1], 29, TO[0], TO[1]));
    let mut s = open(&workbook(|object| one_cell([2, 12_345, 3, 54_321], [1_234_567, 765_432], object))).0;
    let id = id_of(&s, "Photo");
    run(&mut s, "object.move", json!({"kind": "image", "id": id, "at": "E5"}));
    let (start, now) = places(&mut s).remove("Photo").unwrap();
    assert_eq!((start.as_str(), &now[..]), ("<xdr:oneCellAnchor", &[4, 12_345, 4, 54_321, 1_234_567, 765_432][..]));
}
