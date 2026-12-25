//! A saved drawing declares every prefix it uses, whatever the file it comes from declared where:
//! a parser that knows namespaces reads none of a drawing with one that isn't.

use serde_json::json;
use turaexcel_engine::Session;

use crate::drawn_objects::{open, package, saved};
use crate::option_buttons::{Control, with_controls};
use crate::saved_objects::{assert_namespaces, parts, run, zipped};

fn declared(package: &[u8]) {
    assert_namespaces(&parts(package).into_iter().map(|(name, data)| (name, String::from_utf8_lossy(&data).into_owned())).collect());
}

/// `package` with drawings that declare only `xdr` at the root, and the rest on each anchor.
fn sparse(package: &[u8]) -> Vec<u8> {
    let mut parts = parts(package);
    let mut changed = false;
    for (_, data) in parts.iter_mut().filter(|(name, _)| name.starts_with("xl/drawings/drawing")) {
        let text = String::from_utf8(data.clone()).unwrap();
        let start = text.find("<xdr:wsDr").unwrap() + "<xdr:wsDr".len();
        let end = start + text[start..].find('>').unwrap();
        let (own, rest): (Vec<&str>, Vec<&str>) = text[start..end].split_whitespace().partition(|d| d.starts_with("xmlns:xdr="));
        changed |= !rest.is_empty();
        let body = ["twoCellAnchor", "oneCellAnchor", "absoluteAnchor"].iter().fold(text[end..].to_string(), |body, tag| {
            [' ', '>'].iter().fold(body, |body, next| body.replace(&format!("<xdr:{tag}{next}"), &format!("<xdr:{tag} {}{next}", rest.join(" "))))
        });
        // Alternatives of whole anchors are outside them.
        let body = body.replace("<mc:AlternateContent>", &format!("<mc:AlternateContent {}>", rest.join(" ")));
        *data = format!("{} {}{body}", &text[..start], own.join(" ")).into_bytes();
    }
    assert!(changed);
    let package = zipped(parts);
    declared(&package);
    package
}

/// Saves `package` as it is, after edits and with copies of its first sheet; each file is right.
fn check(package: &[u8]) {
    let mut s = open(package).0;
    let first = saved(&mut s).package;
    declared(&first);
    declared(&saved(&mut open(&first).0).package);
    let listed = run(&mut s, "arrange.selectionPane", json!({}));
    for object in listed.as_array().unwrap() {
        let (kind, id) = (&object["kind"], &object["id"]);
        run(&mut s, "object.move", json!({"kind": kind, "id": id, "at": "K3", "width": 70, "height": 50}));
        if kind == "shape" {
            // Not every shape has a fill and an outline to change.
            let _ = s.execute("chart.shapeFill", json!({"kind": kind, "id": id, "color": "#00FF00"}));
            let _ = s.execute("chart.shapeOutline", json!({"kind": kind, "id": id, "color": "#FF0000"}));
            let _ = s.execute("shape.setText", json!({"id": id, "text": "Typed"}));
        }
    }
    run(&mut s, "sheet.move", json!({"sheet": 0, "copy": true, "to": 1}));
    let edited = saved(&mut s).package;
    declared(&edited);
    declared(&saved(&mut open(&sparse_or_same(&edited)).0).package);
}

fn sparse_or_same(package: &[u8]) -> Vec<u8> {
    let bare = parts(package).iter().filter(|(name, _)| name.starts_with("xl/drawings/drawing")).all(|(_, data)| {
        let text = String::from_utf8_lossy(data);
        text.split("<xdr:wsDr").nth(1).unwrap().split('>').next().unwrap().matches("xmlns:").count() < 2
    });
    if bare { package.to_vec() } else { sparse(package) }
}

#[test]
fn a_control_beside_grouped_option_buttons_is_written_with_its_names() {
    let control =
        |shape, kind, row, group| Control { shape, kind, link: Some("$D$9"), first: false, checked: false, anchor: [5, row, 7, row + 1], group };
    let mut s = Session::new();
    s.new_workbook();
    let controls =
        [control(1025, "Radio", 2, Some(1)), control(1026, "Radio", 4, Some(1)), control(1027, "Spin", 12, None), control(1028, "Button", 14, None)];
    let package = with_controls(&saved(&mut s).package, &controls);
    check(&package);
    check(&sparse(&package));
}

#[test]
fn objects_of_every_kind_are_written_with_their_names() {
    for drawing in [crate::object_look::objects(), crate::object_order::mixed()] {
        let package = package(&drawing);
        check(&package);
        check(&sparse(&package));
    }
    for package in [crate::object_links::package(), crate::object_order::with_two_controls()] {
        check(&package);
        check(&sparse(&package));
    }
}

#[test]
fn objects_turaexcel_draws_are_written_with_their_names() {
    let mut all = Session::new();
    all.new_workbook();
    let table = json!({"range": "A1", "values": [["Region", "Qty"], ["East", 10], ["West", 20]]});
    let objects = [
        ("insert.shape", json!({"kind": "ellipse", "at": "D2"})),
        ("insert.textBox", json!({"at": "D6", "text": "Text"})),
        ("insert.equation", json!({"latex": "a^2", "cell": "D9"})),
        ("insert.chart", json!({"range": "A1:B3", "type": "column", "at": "D12"})),
        ("insert.chart", json!({"range": "A1:B3", "type": "funnel", "at": "D32"})),
        ("insert.slicer", json!({"table": "Sales", "column": "Region", "at": "D52"})),
        ("insert.picture", json!({"mime": "image/png", "base64": "iVBORw0KGgo=", "at": "D62"})),
    ];
    let prepare = |s: &mut Session| {
        run(s, "range.setValues", table.clone());
        run(s, "insert.table", json!({"range": "A1:B3", "header": true, "name": "Sales"}));
    };
    prepare(&mut all);
    // Each with a button and nothing else in the drawing, then all of them together.
    for (command, params) in objects {
        let mut s = Session::new();
        s.new_workbook();
        prepare(&mut s);
        for s in [&mut s, &mut all] {
            run(s, command, params.clone());
            run(s, "insert.button", json!({"at": "H2", "text": "Go"}));
        }
        check(&saved(&mut s).package);
    }
    check(&saved(&mut all).package);
}

/// Names a file uses without saying what they mean: no parser that knows namespaces reads it, but
/// what is saved from it can be read.
#[test]
fn names_the_file_left_undeclared_are_declared_or_told() {
    let odd = r#"<a:extLst><a:ext uri="{ODD}"><odd:one two:three="4"/></a:ext></a:extLst></xdr:cNvPr>"#;
    let drawing = crate::object_order::mixed();
    let marked: String = drawing
        .split_inclusive("/>")
        .map(|tag| if tag.contains("<xdr:cNvPr ") { tag.replace("/>", &format!(">{odd}")) } else { tag.to_string() })
        .collect();
    assert_ne!(marked, drawing);
    let mut s = open(&package(&marked)).0;
    let file = saved(&mut s);
    declared(&file.package);
    assert!(file.told.iter().any(|t| t.contains("Chart of costs")), "{:?}", file.told);
    assert_eq!(crate::drawn_objects::stacked(&file.package, 1).len(), 7);
}

/// Notes join the kept drawing of the controls, which here declares the names where it uses them.
#[test]
fn a_note_beside_controls_is_written_with_its_names() {
    let mut parts = parts(&crate::object_order::with_two_controls());
    let vml = parts.get_mut("xl/drawings/vmlDrawing9.vml").unwrap();
    let text = String::from_utf8(vml.clone()).unwrap();
    let names = [("o", "urn:schemas-microsoft-com:office:office"), ("x", "urn:schemas-microsoft-com:office:excel")]
        .map(|(p, ns)| format!(r#" xmlns:{p}="{ns}""#));
    let root = names.iter().fold(text.clone(), |text, name| text.replace(name, ""));
    assert_ne!(root, text);
    let inner = ["<v:shape ", "<o:shapelayout "].iter().fold(root, |text, tag| text.replace(tag, &format!("{}{} ", tag.trim_end(), names.concat())));
    *vml = inner.into_bytes();
    let package = zipped(parts);
    declared(&package);
    let mut s = open(&package).0;
    run(&mut s, "review.newComment", json!({"cell": "A1", "text": "Note"}));
    let package = saved(&mut s).package;
    declared(&package);
    let vml = crate::drawn_objects::part(&package, "xl/drawings/vmlDrawing1.vml");
    assert!(vml.contains(r#"ObjectType="Note""#) && vml.contains(r#"ObjectType="Drop""#), "{vml}");
}
