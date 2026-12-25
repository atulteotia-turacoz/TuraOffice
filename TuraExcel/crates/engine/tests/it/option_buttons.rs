//! Option buttons another program linked to a cell: a spreadsheet application that opens the file
//! puts the number of the button stored as chosen into the cell, so the stored choice has to
//! follow the cell, wherever the cell's value came from and wherever the cell went.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde_json::{Value as Json, json};
use turaexcel_core::{CellRef, Value};
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};

use crate::saved_objects::{attrs, consistent, parts, run, zipped};

const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const NS_X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";

/// A control of the test file. `anchor` is its cells: left, top, right and bottom.
#[derive(Clone)]
pub(crate) struct Control {
    pub shape: u32,
    pub kind: &'static str,
    pub link: Option<&'static str>,
    pub first: bool,
    pub checked: bool,
    pub anchor: [u32; 4],
    /// The group of the drawing it is in.
    pub group: Option<u32>,
}

fn radio(shape: u32, link: Option<&'static str>, first: bool, checked: bool, row: u32) -> Control {
    Control { shape, kind: "Radio", link, first, checked, anchor: [5, row, 7, row + 1], group: None }
}

fn group_box(shape: u32, anchor: [u32; 4]) -> Control {
    Control { shape, kind: "GBox", link: None, first: false, checked: false, anchor, group: None }
}

/// `package` with `controls` on its first sheet, as a spreadsheet application writes them: a
/// properties part and a `<control>` each, a shape in the drawing and one in the VML drawing.
pub(crate) fn with_controls(package: &[u8], controls: &[Control]) -> Vec<u8> {
    let mut parts = parts(package);
    let mut entries = String::new();
    let mut rels = String::new();
    let mut types = String::new();
    let mut vml = String::new();
    let mut loose = String::new();
    let mut groups: Vec<(u32, String)> = vec![];
    for c in controls {
        let (n, [left, top, right, bottom]) = (c.shape, c.anchor);
        let mut attrs = format!("objectType=\"{}\"", c.kind);
        let mut data = String::new();
        if c.checked {
            attrs.push_str(" checked=\"Checked\"");
            data.push_str("<x:Checked>1</x:Checked>");
        }
        if c.first {
            attrs.push_str(" firstButton=\"1\"");
            data.push_str("<x:FirstButton/>");
        }
        if let Some(link) = c.link {
            let link = link.replace('&', "&amp;");
            write!(attrs, " fmlaLink=\"{link}\"").unwrap();
            write!(data, "<x:FmlaLink>{link}</x:FmlaLink>").unwrap();
        }
        if matches!(c.kind, "Drop" | "List") {
            attrs.push_str(" fmlaRange=\"$H$2:$H$6\"");
            data.push_str("<x:FmlaRange>$H$2:$H$6</x:FmlaRange>");
        }
        parts.insert(
            format!("xl/ctrlProps/ctrlProp{n}.xml"),
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><formControlPr xmlns="{NS_X14}" {attrs} lockText="1" noThreeD="1"/>"#)
                .into(),
        );
        write!(types, r#"<Override PartName="/xl/ctrlProps/ctrlProp{n}.xml" ContentType="application/vnd.ms-excel.controlproperties+xml"/>"#)
            .unwrap();
        write!(rels, r#"<Relationship Id="rIdC{n}" Type="{NS_R}/ctrlProp" Target="../ctrlProps/ctrlProp{n}.xml"/>"#).unwrap();
        let corner = |tag: &str, col: u32, row: u32| {
            format!("<{tag}><xdr:col>{col}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></{tag}>")
        };
        let (from, to) = (corner("from", left, top), corner("to", right, bottom));
        let pr =
            format!(r#"<controlPr defaultSize="0" autoFill="0" autoLine="0" autoPict="0"><anchor moveWithCells="1">{from}{to}</anchor></controlPr>"#);
        write!(
            entries,
            r#"<mc:AlternateContent><mc:Choice Requires="x14"><control shapeId="{n}" r:id="rIdC{n}" name="Control {n}">{pr}</control></mc:Choice></mc:AlternateContent>"#
        )
        .unwrap();
        let shape = format!(
            r##"<v:shape id="_x0000_s{n}" type="#_x0000_t201" style="position:absolute" o:insetmode="auto"><v:textbox><div>Choice {n}<br></div></v:textbox><x:ClientData ObjectType="{}"><x:Anchor>{left}, 0, {top}, 0, {right}, 0, {bottom}, 0</x:Anchor>{data}<x:NoThreeD/></x:ClientData></v:shape>"##,
            c.kind
        );
        let sp = format!(
            r#"<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="{n}" name="Control {n}" hidden="1"><a:extLst><a:ext uri="{{63B3BB69-23CF-44E3-9099-C40C66FF867C}}"><a14:compatExt spid="_x0000_s{n}"/></a:ext></a:extLst></xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr/></xdr:sp>"#
        );
        match c.group {
            None => {
                vml.push_str(&shape);
                write!(
                    loose,
                    r#"<mc:AlternateContent xmlns:mc="{NS_MC}"><mc:Choice xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" Requires="a14"><xdr:twoCellAnchor editAs="oneCell">{}{}{sp}<xdr:clientData/></xdr:twoCellAnchor></mc:Choice><mc:Fallback/></mc:AlternateContent>"#,
                    corner("xdr:from", left, top),
                    corner("xdr:to", right, bottom)
                )
                .unwrap();
            }
            Some(g) => {
                vml.push_str(&shape);
                match groups.iter_mut().find(|(x, _)| *x == g) {
                    Some((_, list)) => list.push_str(&sp),
                    None => groups.push((g, sp)),
                }
            }
        }
    }
    let corners = "<xdr:from><xdr:col>5</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>7</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>9</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>";
    for (g, members) in &groups {
        write!(
            loose,
            r#"<mc:AlternateContent xmlns:mc="{NS_MC}"><mc:Choice xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" Requires="a14"><xdr:twoCellAnchor>{corners}<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id="{}" name="Group {g}"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr/>{members}</xdr:grpSp><xdr:clientData/></xdr:twoCellAnchor></mc:Choice><mc:Fallback/></mc:AlternateContent>"#,
            500 + g
        )
        .unwrap();
    }
    parts.insert("xl/drawings/drawing9.xml".into(), format!(r#"<xdr:wsDr xmlns:xdr="{NS_XDR}" xmlns:a="{NS_A}">{loose}</xdr:wsDr>"#).into());
    parts.insert(
        "xl/drawings/vmlDrawing9.vml".into(),
        format!(
            r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout>{vml}</xml>"#
        )
        .into(),
    );
    write!(types, r#"<Override PartName="/xl/drawings/drawing9.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>"#)
        .unwrap();
    types.push_str(r#"<Default Extension="vml" ContentType="application/vnd.openxmlformats-officedocument.vmlDrawing"/>"#);
    write!(rels, r#"<Relationship Id="rIdD" Type="{NS_R}/drawing" Target="../drawings/drawing9.xml"/>"#).unwrap();
    write!(rels, r#"<Relationship Id="rIdV" Type="{NS_R}/vmlDrawing" Target="../drawings/vmlDrawing9.vml"/>"#).unwrap();
    let mut edit = |name: &str, before: &str, add: &str| {
        let text = String::from_utf8(parts.remove(name).unwrap()).unwrap();
        assert_eq!(text.matches(before).count(), 1, "{before}: {text}");
        parts.insert(name.into(), text.replace(before, &format!("{add}{before}")).into_bytes());
    };
    edit("[Content_Types].xml", "</Types>", &types);
    let sheet = format!(
        r#"<drawing xmlns:r="{NS_R}" r:id="rIdD"/><legacyDrawing xmlns:r="{NS_R}" r:id="rIdV"/><mc:AlternateContent xmlns:mc="{NS_MC}" xmlns:x14="{NS_X14}" xmlns:r="{NS_R}" xmlns:xdr="{NS_XDR}"><mc:Choice Requires="x14"><controls>{entries}</controls></mc:Choice></mc:AlternateContent>"#
    );
    edit("xl/worksheets/sheet1.xml", "</worksheet>", &sheet);
    let name = "xl/worksheets/_rels/sheet1.xml.rels";
    parts
        .entry(name.into())
        .or_insert_with(|| br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#.to_vec());
    let text = String::from_utf8(parts.remove(name).unwrap()).unwrap();
    parts.insert(name.into(), text.replace("</Relationships>", &format!("{rels}</Relationships>")).into_bytes());
    zipped(parts)
}

/// Sheet "Data" with `cells`, sheet "SUMMARY", and the controls, opened from a file.
fn opened(cells: &[(&str, &str)], controls: &[Control]) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Data"}));
    run(&mut s, "home.insertSheet", json!({"name": "SUMMARY"}));
    for (cell, input) in cells {
        let (sheet, cell) = cell.split_once('!').map_or((0, *cell), |(_, cell)| (1, cell));
        run(&mut s, "sheet.activate", json!({"sheet": sheet}));
        run(&mut s, "cell.set", json!({"cell": cell, "input": input}));
    }
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    let saved = run(&mut s, "file.saveBytes", json!({"format": "xlsx"}));
    let package = with_controls(&base64_decode(saved["base64"].as_str().unwrap()).unwrap(), controls);
    run(&mut s, "file.open", json!({"name": "buttons.xlsx", "base64": base64_encode(&package)}));
    s
}

/// Saves the workbook: the shapes stored as chosen, which both places must agree on, the links of
/// the controls, and what the save told.
fn saved(s: &mut Session) -> (Vec<u32>, Vec<String>, Json) {
    let saved = run(s, "file.saveBytes", json!({"format": "xlsx"}));
    let package = base64_decode(saved["base64"].as_str().unwrap()).unwrap();
    let parts = consistent(&package);
    let sheet = &parts["xl/worksheets/sheet1.xml"];
    let rels = &parts["xl/worksheets/_rels/sheet1.xml.rels"];
    let (mut chosen, mut links, mut listed) = (vec![], vec![], BTreeSet::new());
    for control in sheet.split("<control ").skip(1) {
        let control = format!(" {control}");
        let (shape, id) = (attrs(&control, "shapeId")[0], attrs(&control, "r:id")[0]);
        if !listed.insert(shape.to_string()) {
            continue; // the same control for programs that can't read the first
        }
        let rel = rels.split("<Relationship ").find(|r| r.contains(&format!("Id=\"{id}\""))).unwrap();
        let props = &parts[attrs(&format!(" {rel}"), "Target")[0].replace("../", "/xl/").trim_start_matches('/')];
        if props.contains("checked=\"Checked\"") {
            chosen.push(shape.parse().unwrap());
        }
        links.extend(attrs(props, "fmlaLink").into_iter().map(str::to_string));
    }
    let vml = parts.iter().find(|(name, _)| name.ends_with(".vml")).unwrap().1;
    let (mut chosen_vml, mut links_vml) = (vec![], vec![]);
    for shape in vml.split("<v:shape ").skip(1) {
        let shape = &shape[..shape.find("</v:shape>").unwrap()];
        if shape.contains("<x:Checked>1</x:Checked>") {
            chosen_vml.push(attrs(&format!(" {shape}"), "id")[0].trim_start_matches("_x0000_s").parse().unwrap());
        }
        links_vml.extend(shape.split("<x:FmlaLink>").skip(1).map(|t| t[..t.find('<').unwrap()].to_string()));
    }
    assert_eq!((&chosen, &links), (&chosen_vml, &links_vml), "the two places agree");
    // The drawing has each grouped control, and no loose one a second time as a shape.
    let drawings: String = parts.iter().filter(|(name, _)| name.starts_with("xl/drawings/drawing")).map(|(_, xml)| xml.as_str()).collect();
    assert_eq!(drawings.matches("<xdr:sp ").count(), attrs(&drawings, "spid").len(), "{drawings}");
    assert!(s.doc().unwrap().wb.sheets.iter().all(|sh| sh.shapes.is_empty()));
    (chosen, links, saved["warnings"].clone())
}

fn set(s: &mut Session, cell: &str, input: &str) {
    run(s, "cell.set", json!({"cell": cell, "input": input}));
}

/// Two sets of five buttons, each in a group of the drawing, linked to D15 and D16.
fn grouped() -> Vec<Control> {
    let mut v = vec![];
    for (g, link) in [(0, "$D$15"), (1, "$D$16")] {
        for i in 0..5 {
            let c = radio(1025 + g * 10 + i, (i == 0).then_some(link), i == 0, i == g, 1 + i);
            v.push(Control { group: Some(g), ..c });
        }
    }
    v
}

#[test]
fn the_button_chosen_in_a_group_follows_a_value_typed_into_its_cell() {
    let mut s = opened(&[("D15", "1"), ("D16", "2"), ("B1", "=D15*10")], &grouped());
    assert_eq!(saved(&mut s).0, [1025, 1036], "nothing changed, nothing moves");
    set(&mut s, "D15", "3");
    let (chosen, links, told) = saved(&mut s);
    assert_eq!(chosen, [1027, 1036], "the third button, and the other set as it was");
    assert_eq!(links, ["$D$15", "$D$16"]);
    assert_eq!(told, Json::Null);
    // A number between two buttons chooses the first of them, TRUE the first of all.
    for (input, button) in [("2.6", 1026), ("TRUE", 1025), ("=1+1", 1026)] {
        set(&mut s, "D15", input);
        let (chosen, _, told) = saved(&mut s);
        assert_eq!((chosen, told), (vec![button, 1036], Json::Null), "{input:?}");
    }
    // For the rest no button is chosen. Excel leaves 0, 0.5, FALSE and an empty cell as they are.
    for (input, stays) in [
        ("0", true),
        ("7", false),
        ("-1", false),
        ("0.5", true),
        ("other", false),
        ("=NA()", false),
        ("=1-1", true),
        ("FALSE", true),
        ("=\"\"", false),
        ("", true),
    ] {
        set(&mut s, "D15", input);
        let (chosen, _, told) = saved(&mut s);
        assert_eq!(chosen, [1036], "{input:?}");
        let told = told[0].as_str().unwrap_or_default();
        assert!(told.is_empty() == stays && told.contains("Data!D15") != stays, "{input:?}: {told}");
    }
    run(&mut s, "edit.undo", json!({"steps": 13}));
    assert_eq!(saved(&mut s).0, [1027, 1036], "undone to 3");
}

/// Excel saves a text typed into the cell beside the choice it had, and puts the choice's number
/// into the cell when it opens the file again. A save without edits doesn't change that.
#[test]
fn a_text_the_file_has_beside_a_choice_stays_and_is_told() {
    let mut s = opened(&[("D15", "other"), ("D16", "2")], &grouped());
    let (chosen, _, told) = saved(&mut s);
    assert_eq!(chosen, [1025, 1036]);
    assert!(told[0].as_str().unwrap().contains("Data!D15"), "{told}");
    set(&mut s, "D15", "3");
    let (chosen, _, told) = saved(&mut s);
    assert_eq!((chosen, told), (vec![1027, 1036], Json::Null));
}

/// Only the first button of a set has the link, the sets being told apart by the group boxes.
#[test]
fn the_button_chosen_in_a_group_box_follows_its_cell() {
    let loose = [
        group_box(1030, [5, 1, 8, 5]),
        radio(1031, Some("$D$15"), true, true, 1),
        radio(1032, None, false, false, 2),
        radio(1033, None, false, false, 3),
        group_box(1040, [5, 10, 8, 14]),
        radio(1041, Some("$D$16"), true, false, 10),
        radio(1042, None, false, true, 11),
        radio(1043, None, false, false, 12),
    ];
    // The first three buttons of both sets, then the rest: their order in the file doesn't mix them.
    let mixed: Vec<Control> = [0, 4, 1, 5, 2, 6, 3, 7].iter().map(|i| loose[*i].clone()).collect();
    for controls in [loose.to_vec(), mixed] {
        let mut s = opened(&[("D15", "1"), ("D16", "2")], &controls);
        let sorted = |s: &mut Session| {
            let mut chosen = saved(s).0;
            chosen.sort_unstable();
            chosen
        };
        assert_eq!(sorted(&mut s), [1031, 1042]);
        set(&mut s, "D15", "3");
        assert_eq!(sorted(&mut s), [1033, 1042]);
        set(&mut s, "D16", "nothing");
        assert_eq!(sorted(&mut s), [1033]);
    }
}

#[test]
fn the_choice_follows_a_formula_a_paste_a_sort_and_the_cell_itself() {
    let mut s = opened(&[("D15", "=B15+1"), ("B15", "0"), ("D16", "2"), ("D14", "4")], &grouped());
    set(&mut s, "B15", "4");
    assert_eq!(saved(&mut s).0, [1029, 1036], "a formula's result");
    run(&mut s, "data.sort", json!({"range": "D14:D16", "keys": [{"col": "D", "descending": true}]}));
    let value = |s: &Session, cell: &str| match s.doc().unwrap().wb.sheet(0).unwrap().value(CellRef::parse(cell).unwrap()) {
        Value::Number(n) => n as u32,
        other => panic!("{cell}: {other:?}"),
    };
    let (d15, d16) = (value(&s, "D15"), value(&s, "D16"));
    assert_eq!(saved(&mut s).0, [1024 + d15, 1034 + d16]);
    // The link goes down and up with its cell.
    run(&mut s, "home.insertRows", json!({"rows": "3:4"}));
    let (chosen, links, _) = saved(&mut s);
    assert_eq!((chosen, links.join(" ")), (vec![1024 + d15, 1034 + d16], "$D$17 $D$18".into()));
    set(&mut s, "D17", "2");
    assert_eq!(saved(&mut s).0, [1026, 1034 + d16]);
    run(&mut s, "home.deleteRows", json!({"rows": "1:2"}));
    assert_eq!(saved(&mut s).1, ["$D$15", "$D$16"]);
    // Without its cell a set keeps the choice it has; nothing changes back.
    run(&mut s, "home.deleteRows", json!({"rows": "15:15"}));
    let (chosen, links, told) = saved(&mut s);
    assert_eq!(chosen[0], 1025, "as the file had it");
    assert_eq!(links, ["#REF!", "$D$15"]);
    assert_eq!(told, Json::Null);
}

/// A link that names its sheet, with a relative row, for buttons in a group and loose ones.
#[test]
fn a_link_to_another_sheet_follows_its_name_and_rows() {
    for group in [None, Some(0)] {
        let controls: Vec<Control> =
            (0..3).map(|i| Control { group, ..radio(1025 + i, (i == 0).then_some("SUMMARY!$B8"), i == 0, i == 1, 1 + i) }).collect();
        let mut s = opened(&[("SUMMARY!B8", "2")], &controls);
        run(&mut s, "sheet.rename", json!({"sheet": 1, "name": "Overview"}));
        let (chosen, links, _) = saved(&mut s);
        assert_eq!((chosen, links.join(" ")), (vec![1026], "Overview!$B8".into()));
        run(&mut s, "sheet.activate", json!({"sheet": 1}));
        run(&mut s, "home.insertRows", json!({"rows": "2:2"}));
        set(&mut s, "B9", "3");
        let (chosen, links, _) = saved(&mut s);
        assert_eq!((chosen, links.join(" ")), (vec![1027], "Overview!$B9".into()));
    }
}

/// The same from a protected sheet, whose formulas and controls only follow the new name.
#[test]
fn a_link_from_a_protected_sheet_follows_the_name_of_the_other() {
    let mut s =
        opened(&[("SUMMARY!B8", "2"), ("B1", "=SUMMARY!B8")], &[radio(1025, Some("SUMMARY!$B8"), true, false, 1), radio(1026, None, false, true, 2)]);
    run(&mut s, "review.protectSheet", json!({}));
    run(&mut s, "sheet.rename", json!({"sheet": 1, "name": "Overview"}));
    run(&mut s, "cell.set", json!({"sheet": 1, "cell": "B8", "input": "1"}));
    let (chosen, links, told) = saved(&mut s);
    assert_eq!((chosen, links.join(" "), told), (vec![1025], "Overview!$B8".into(), Json::Null));
}

/// Buttons whose order the file leaves open keep their stored choice, and the save names the cell
/// that will change back.
#[test]
fn a_set_that_cannot_follow_is_told_on_saving() {
    // The button marked as the first one is the last in the file, and two others come before it.
    let controls = [radio(1026, None, false, false, 2), radio(1027, None, false, false, 3), radio(1025, Some("$D$15"), true, true, 1)];
    let mut s = opened(&[("D15", "1")], &controls);
    assert_eq!(saved(&mut s).2, Json::Null, "the cell and the stored choice agree");
    set(&mut s, "D15", "3");
    let (chosen, _, told) = saved(&mut s);
    assert_eq!(chosen, [1025], "left as it was");
    let told = told[0].as_str().unwrap();
    assert!(told.contains("option buttons") && told.contains("Data!D15"), "{told}");
    set(&mut s, "D15", "1.5");
    assert_eq!(saved(&mut s).2, Json::Null);
    // The choice in the file settles the order: the cell holds 2 and the second one is chosen.
    let controls = [radio(1026, None, false, true, 2), radio(1027, None, false, false, 3), radio(1025, Some("$D$15"), true, false, 1)];
    let mut s = opened(&[("D15", "2")], &controls);
    set(&mut s, "D15", "3");
    let (chosen, _, told) = saved(&mut s);
    assert_eq!((chosen, told), (vec![1027], Json::Null));
}

/// Older files have their controls in the VML drawing alone, where a group holds each set.
#[test]
fn buttons_only_the_vml_drawing_has_follow_their_cells() {
    let mut s = opened(&[("D15", "1"), ("D16", "2")], &grouped());
    let saved = run(&mut s, "file.saveBytes", json!({"format": "xlsx"}));
    let mut parts = parts(&base64_decode(saved["base64"].as_str().unwrap()).unwrap());
    let sheet = String::from_utf8(parts.remove("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    let from = sheet.find("<mc:AlternateContent").unwrap();
    let to =
        from + sheet[from..].find("</controls></mc:Choice></mc:AlternateContent>").unwrap() + "</controls></mc:Choice></mc:AlternateContent>".len();
    parts.insert("xl/worksheets/sheet1.xml".into(), format!("{}{}", &sheet[..from], &sheet[to..]).into());
    let name = parts.keys().find(|n| n.ends_with(".vml")).unwrap().clone();
    let vml = String::from_utf8(parts.remove(&name).unwrap()).unwrap();
    let vml = vml.replacen("<v:shape ", "<v:group><v:shape ", 1).replacen(
        "<v:shape id=\"_x0000_s1035\"",
        "</v:group><v:group><v:shape id=\"_x0000_s1035\"",
        1,
    );
    parts.insert(name, vml.replace("</xml>", "</v:group></xml>").into());
    run(&mut s, "file.open", json!({"name": "old.xlsx", "base64": base64_encode(&zipped(parts))}));
    set(&mut s, "D15", "3");
    let saved = run(&mut s, "file.saveBytes", json!({"format": "xlsx"}));
    let parts = consistent(&base64_decode(saved["base64"].as_str().unwrap()).unwrap());
    let vml = parts.iter().find(|(name, _)| name.ends_with(".vml")).unwrap().1;
    let chosen: Vec<&str> = vml.split("<v:shape ").skip(1).filter(|s| s.contains("<x:Checked>")).map(|s| s.split('"').nth(1).unwrap()).collect();
    assert_eq!(chosen, ["_x0000_s1027", "_x0000_s1036"]);
}

/// Other controls leave the cell alone; their links follow it too.
#[test]
fn the_links_of_other_kept_controls_follow_their_cells() {
    let controls = [Control { kind: "Checkbox", ..radio(1025, Some("$D$15"), false, true, 1) }];
    let mut s = opened(&[("D15", "TRUE")], &controls);
    set(&mut s, "D15", "FALSE");
    run(&mut s, "home.insertRows", json!({"rows": "1:1"}));
    assert_eq!(saved(&mut s), (vec![1025], vec!["$D$16".to_string()], Json::Null));
}

/// Four sets of option buttons, a check box, two lists and a spinner, each with its own cell in
/// E2:E9 and some in groups, when a row is inserted among those cells. A second save of the saved
/// file has the same controls.
#[test]
fn every_kind_of_control_keeps_its_cell_when_a_row_is_inserted() {
    const LINKS: [&str; 8] = ["$E$2", "$E$3", "$E$4", "$E$5", "$E$6", "$E$7", "$E$8", "$E$9"];
    for in_groups in &[false, true] {
        let mut controls = vec![];
        for (set, link) in (0u32..4).zip(LINKS) {
            let (id, row) = (1030 + set * 10, 1 + set * 5);
            let group = (set >= 2 && *in_groups).then_some(set);
            controls.push(Control { group, ..group_box(id, [5, row, 8, row + 4]) });
            for i in 0..3 {
                controls.push(Control { group, ..radio(id + 1 + i, (i == 0).then_some(link), i == 0, i == 0, row + i) });
            }
        }
        for (i, kind) in ["Checkbox", "Drop", "List", "Spin"].into_iter().enumerate() {
            let group = in_groups.then_some(7);
            controls.push(Control { kind, group, ..radio(1080 + i as u32, Some(LINKS[4 + i]), false, false, 25 + i as u32) });
        }
        let cells = [("E2", "1"), ("E3", "1"), ("E4", "1"), ("E5", "1"), ("E6", "TRUE"), ("E7", "1"), ("E8", "1"), ("E9", "5")];
        let mut s = opened(&cells, &controls);
        let links = |s: &mut Session| {
            let mut links = saved(s).1;
            links.sort_by_key(|l| l.trim_start_matches("$E$").parse::<u32>().unwrap());
            links
        };
        assert_eq!(links(&mut s), LINKS);
        run(&mut s, "home.insertRows", json!({"rows": "4:4"}));
        set(&mut s, "E5", "3");
        set(&mut s, "E6", "2");
        for _ in 0..2 {
            assert_eq!(links(&mut s), ["$E$2", "$E$3", "$E$5", "$E$6", "$E$7", "$E$8", "$E$9", "$E$10"]);
            let (mut chosen, _, told) = saved(&mut s);
            chosen.sort_unstable();
            assert_eq!((chosen, told), (vec![1031, 1041, 1053, 1062], Json::Null));
            let saved = run(&mut s, "file.saveBytes", json!({"format": "xlsx"}));
            let parts = consistent(&base64_decode(saved["base64"].as_str().unwrap()).unwrap());
            let lists = |text: &str| parts.values().map(|p| p.matches(text).count()).sum::<usize>();
            assert_eq!((lists("$H$2:$H$7"), lists("$H$2:$H$6")), (4, 0), "both lists, in both places");
            assert_eq!(attrs(&parts["xl/worksheets/sheet1.xml"], "shapeId").into_iter().collect::<BTreeSet<_>>().len(), controls.len());
            run(&mut s, "file.open", json!({"name": "again.xlsx", "base64": saved["base64"]}));
        }
    }
}

/// The drawing keeps the group, the sheet and the VML drawing its controls, and all three move with
/// the rows. A push button is no exception, though TuraExcel has a button of its own.
#[test]
fn a_group_of_controls_stays_a_group() {
    let mut controls = grouped();
    controls.push(Control { kind: "Button", group: Some(1), ..radio(1050, None, false, false, 7) });
    let mut s = opened(&[("D15", "1"), ("D16", "2")], &controls);
    run(&mut s, "home.insertRows", json!({"rows": "1:2"}));
    set(&mut s, "D17", "3");
    for _ in 0..2 {
        assert_eq!(saved(&mut s).0, [1027, 1036]);
        let saved = run(&mut s, "file.saveBytes", json!({"format": "xlsx"}));
        let parts = consistent(&base64_decode(saved["base64"].as_str().unwrap()).unwrap());
        let drawing = &parts["xl/drawings/drawing1.xml"];
        let groups: Vec<&str> = drawing.split("<xdr:grpSp>").skip(1).collect();
        assert_eq!(groups.iter().map(|g| attrs(g, "spid").len()).collect::<Vec<_>>(), [5, 6]);
        assert_eq!(drawing.matches("<xdr:row>3</xdr:row>").count(), 2, "both start two rows lower: {drawing}");
        let sheet = &parts["xl/worksheets/sheet1.xml"];
        assert_eq!(attrs(sheet, "shapeId").len(), 11);
        assert!(sheet.contains("<from><xdr:col>5</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>9</xdr:row>"), "the button: {sheet}");
        let vml = parts.iter().find(|(name, _)| name.ends_with(".vml")).unwrap().1;
        assert!(vml.contains("<x:Anchor>5, 0, 9, 0, 7, 0, 10, 0</x:Anchor>"), "{vml}");
        run(&mut s, "file.open", json!({"name": "again.xlsx", "base64": saved["base64"]}));
    }
}
