//! Buttons, scroll bars and spin buttons of another program: a file has each of them in its VML
//! drawing, in a properties part, in the sheet's list and as a hidden shape in the drawing. What
//! nobody edited is saved as it was in all of them, and an edit changes only what it is about.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;

use crate::drawn_objects::{self, plain, saved};
use crate::saved_objects::{assert_namespaces, attrs, consistent, parts, run, zipped};

const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_A14: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const NS_X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const VML_ROOT: &str = r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel">"#;

/// A control as the file has it. `at` is its corners: column, pixels into it, row, pixels into it.
#[derive(Clone, Default)]
struct Control {
    number: u32,
    name: &'static str,
    kind: &'static str,
    at: [i64; 8],
    /// More attributes of the VML shape, what it holds before its client data, and the rest of that.
    shape: &'static str,
    inside: String,
    data: &'static str,
    /// More attributes of the properties part, and of the sheet's entry.
    prop: &'static str,
    entry: &'static str,
    /// The macro, description and text of the twin.
    action: &'static str,
    descr: &'static str,
    body: &'static str,
}

/// Bold, red and in Arial; its caption goes over two lines of the VML.
fn rich() -> Control {
    Control {
        number: 1025,
        name: "Rich",
        kind: "Button",
        at: [1, 5, 1, 2, 3, 10, 3, 6],
        shape: r#" o:button="t" fillcolor="buttonFace [67]" strokecolor="windowText [64]""#,
        inside: "<v:fill color2=\"buttonFace [67]\" o:detectmouseclick=\"t\"/>\r\n  <o:lock v:ext=\"edit\" rotation=\"t\"/>\r\n  <v:textbox style='mso-direction-alt:auto' o:singleclick=\"f\">\r\n   <div style='text-align:center'><font face=\"Arial\" size=\"280\" color=\"10\"><b>Bold\r\n  red</b></font></div>\r\n  </v:textbox>".into(),
        data: "<x:PrintObject>False</x:PrintObject>\r\n   <x:AutoFill>False</x:AutoFill>\r\n   <x:FmlaMacro>[0]!Go</x:FmlaMacro>\r\n   <x:TextHAlign>Center</x:TextHAlign>\r\n   <x:TextVAlign>Center</x:TextVAlign>",
        prop: r#" lockText="1""#,
        entry: r#" print="0" autoFill="0" macro="[0]!Go""#,
        action: "[0]!Go",
        descr: "",
        body: r#"<a:bodyPr vertOverflow="clip" wrap="square" lIns="27432" tIns="22860" rIns="27432" bIns="22860" anchor="ctr" upright="1"/><a:lstStyle/><a:p><a:pPr algn="ctr" rtl="0"><a:defRPr sz="1000"/></a:pPr><a:r><a:rPr lang="en-US" sz="1400" b="1" i="0" u="none" strike="noStrike" baseline="0"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:latin typeface="Arial"/><a:cs typeface="Arial"/></a:rPr><a:t>Bold red</a:t></a:r></a:p>"#,
    }
}

/// One word in blue among plain ones, at the top left, with a description of its own.
fn mixed() -> Control {
    Control {
        number: 1026,
        name: "Mixed",
        kind: "Button",
        at: [1, 0, 5, 0, 3, 0, 7, 0],
        shape: r#" alt="Ends it" o:button="t" fillcolor="buttonFace [67]" strokecolor="windowText [64]""#,
        inside: "<v:textbox style='mso-direction-alt:auto' o:singleclick=\"f\">\r\n   <div style='text-align:left'><font face=\"Aptos Narrow\" size=\"220\" color=\"#000000\">Stop </font><font face=\"Aptos Narrow\" size=\"220\" color=\"#0000FF\"><i>the</i></font><font\r\n   face=\"Aptos Narrow\" size=\"220\" color=\"#000000\"> run</font></div>\r\n  </v:textbox>".into(),
        data: "<x:AutoFill>False</x:AutoFill>",
        prop: r#" textHAlign="left" textVAlign="top" lockText="1""#,
        entry: r#" autoFill="0" altText="Ends it""#,
        action: "",
        descr: "Ends it",
        body: r#"<a:bodyPr vertOverflow="clip" wrap="square" anchor="t" upright="1"/><a:lstStyle/><a:p><a:pPr algn="l" rtl="0"><a:defRPr sz="1000"/></a:pPr><a:r><a:rPr lang="en-US" sz="1100" b="0" i="0"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="Aptos Narrow"/></a:rPr><a:t>Stop </a:t></a:r><a:r><a:rPr lang="en-US" sz="1100" b="0" i="1"><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill><a:latin typeface="Aptos Narrow"/></a:rPr><a:t>the</a:t></a:r><a:r><a:rPr lang="en-US" sz="1100" b="0" i="0"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="Aptos Narrow"/></a:rPr><a:t> run</a:t></a:r></a:p>"#,
    }
}

/// Its description says what its caption does.
fn repeated() -> Control {
    Control {
        number: 1027,
        name: "Repeated",
        kind: "Button",
        at: [1, 0, 9, 0, 3, 0, 10, 0],
        shape: r#" alt="Save" o:button="t" fillcolor="buttonFace [67]""#,
        inside: "<v:textbox><div style='text-align:center'><font face=\"Aptos Narrow\" size=\"220\" color=\"#000000\"><u>Save</u></font></div></v:textbox>".into(),
        data: "<x:TextHAlign>Center</x:TextHAlign><x:TextVAlign>Center</x:TextVAlign>",
        prop: r#" lockText="1""#,
        entry: r#" altText="Save""#,
        action: "",
        descr: "Save",
        body: r#"<a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="1100" u="sng"/><a:t>Save</a:t></a:r></a:p>"#,
    }
}

fn scroll() -> Control {
    Control {
        number: 1028,
        name: "Scroll",
        kind: "Scroll",
        at: [4, 0, 1, 0, 7, 0, 2, 0],
        shape: r#" fillcolor="window [65]" strokecolor="windowText [64]""#,
        inside: "<v:stroke dashstyle=\"1 1\"/>".into(),
        data: "<x:FmlaLink>$B$20</x:FmlaLink><x:Val>30</x:Val><x:Min>0</x:Min><x:Max>100</x:Max><x:Inc>5</x:Inc><x:Page>15</x:Page><x:Horiz/><x:Dx>48</x:Dx>",
        prop: r#" dx="48" fmlaLink="$B$20" horiz="1" inc="5" max="100" page="15" val="30""#,
        entry: r#" autoPict="0""#,
        ..Control::default()
    }
}

/// Flat, with a page that TuraExcel has no use for, linked to a cell of the other sheet.
fn spin() -> Control {
    Control {
        number: 1029,
        name: "Spin",
        kind: "Spin",
        at: [4, 3, 4, 4, 4, 23, 7, 6],
        shape: r#" fillcolor="window [65]""#,
        data: "<x:FmlaLink>Text!$C$3</x:FmlaLink><x:NoThreeD/><x:Val>7</x:Val><x:Min>0</x:Min><x:Max>30000</x:Max><x:Inc>1</x:Inc><x:Page>10</x:Page><x:Dx>22</x:Dx>",
        prop: r#" dx="22" fmlaLink="Text!$C$3" max="30000" noThreeD="1" page="10" val="7""#,
        entry: r#" autoPict="0""#,
        ..Control::default()
    }
}

/// TuraExcel keeps these without having them.
fn check_box() -> Control {
    Control {
        number: 1030,
        name: "Check",
        kind: "Checkbox",
        at: [4, 0, 9, 0, 6, 0, 10, 0],
        shape: r#" filled="f" stroked="f""#,
        inside: "<v:textbox><div style='text-align:left'>Paid</div></v:textbox>".into(),
        data: "<x:TextVAlign>Center</x:TextVAlign><x:NoThreeD/>",
        prop: r#" lockText="1" noThreeD="1""#,
        ..Control::default()
    }
}

fn all() -> Vec<Control> {
    vec![rich(), mixed(), repeated(), scroll(), spin(), check_box()]
}

/// Those that TuraExcel has.
const NAMES: [&str; 5] = ["Mixed", "Repeated", "Rich", "Scroll", "Spin"];

impl Control {
    fn vml(&self) -> String {
        let Control { number, kind, at, shape, inside, data, .. } = self;
        let at: Vec<String> = at.iter().map(i64::to_string).collect();
        format!(
            "<v:shape id=\"_x0000_s{number}\" type=\"#_x0000_t201\" style='position:absolute;margin-left:53.25pt;margin-top:16.5pt;width:99.75pt;height:33pt;z-index:{}'{shape} o:insetmode=\"auto\">\r\n  {inside}\r\n  <x:ClientData ObjectType=\"{kind}\">\r\n   <x:Anchor>\r\n    {}</x:Anchor>\r\n   {data}\r\n  </x:ClientData>\r\n </v:shape>",
            number - 1024,
            at.join(", ")
        )
    }

    fn corners(&self, prefix: &str) -> String {
        let corner = |tag: &str, at: &[i64]| {
            format!(
                "<{prefix}{tag}><xdr:col>{}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>{}</xdr:rowOff></{prefix}{tag}>",
                at[0],
                at[1] * 9525,
                at[2],
                at[3] * 9525
            )
        };
        corner("from", &self.at[..4]) + &corner("to", &self.at[4..])
    }

    fn entry(&self) -> String {
        format!(
            r#"<mc:AlternateContent xmlns:mc="{NS_MC}"><mc:Choice Requires="x14"><control shapeId="{0}" r:id="rIdC{0}" name="{1}"><controlPr defaultSize="0"{2}><anchor moveWithCells="1" sizeWithCells="1">{3}</anchor></controlPr></control></mc:Choice></mc:AlternateContent>"#,
            self.number,
            self.name,
            self.entry,
            self.corners("")
        )
    }

    fn twin(&self) -> String {
        let Control { number, name, action, descr, body, .. } = self;
        let descr = if descr.is_empty() { String::new() } else { format!(" descr=\"{descr}\"") };
        let body = if body.is_empty() { String::new() } else { format!("<xdr:txBody>{body}</xdr:txBody>") };
        let print = if self.entry.contains("print=\"0\"") { " fPrintsWithSheet=\"0\"" } else { "" };
        format!(
            r#"<mc:AlternateContent xmlns:mc="{NS_MC}"><mc:Choice xmlns:a14="{NS_A14}" Requires="a14"><xdr:twoCellAnchor>{}<xdr:sp macro="{action}" textlink=""><xdr:nvSpPr><xdr:cNvPr id="{number}" name="{name}"{descr} hidden="1"><a:extLst><a:ext uri="{{63B3BB69-23CF-44E3-9099-C40C66FF867C}}"><a14:compatExt spid="_x0000_s{number}"/></a:ext><a:ext uri="{{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}}"><a16:creationId xmlns:a16="http://schemas.microsoft.com/office/drawing/2014/main" id="{{00000000-0008-0000-0000-00000{number}000}}"/></a:ext></a:extLst></xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr bwMode="auto"><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln w="9525"><a:miter lim="800000"/><a:headEnd/><a:tailEnd/></a:ln></xdr:spPr>{body}</xdr:sp><xdr:clientData{print}/></xdr:twoCellAnchor></mc:Choice><mc:Fallback/></mc:AlternateContent>"#,
            self.corners("xdr:")
        )
    }
}

/// Opens a file: what that tells beside the check box, which TuraExcel never shows.
fn open(package: &[u8]) -> (Session, Vec<String>) {
    let (s, mut told) = drawn_objects::open(package);
    told.retain(|t| !t.contains("form controls are not shown"));
    (s, told)
}

/// `text` with `add` before the one place that says `before`.
fn inserted(text: &str, before: &str, add: &str) -> String {
    assert_eq!(text.matches(before).count(), 1, "{before}: {text}");
    text.replace(before, &format!("{add}{before}"))
}

/// The sheets "Home", with `controls`, and "Text". With `vml_only` the sheet has nothing of them
/// but the VML drawing, as files of Excel 2007 and before.
fn file(controls: &[Control], vml_only: bool) -> Vec<u8> {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Home"}));
    run(&mut s, "home.insertSheet", json!({"name": "Text"}));
    run(&mut s, "cell.set", json!({"cell": "C3", "input": "7"}));
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    run(&mut s, "cell.set", json!({"cell": "B20", "input": "30"}));
    let mut parts = parts(&saved(&mut s).package);
    let mut types = r#"<Default Extension="vml" ContentType="application/vnd.openxmlformats-officedocument.vmlDrawing"/>"#.to_string();
    let mut rels = format!(r#"<Relationship Id="rIdV" Type="{NS_R}/vmlDrawing" Target="../drawings/vmlDrawing9.vml"/>"#);
    let shapes: String = controls.iter().map(Control::vml).collect();
    let map = "\r\n <o:shapelayout v:ext=\"edit\">\r\n  <o:idmap v:ext=\"edit\" data=\"1\"/>\r\n </o:shapelayout>";
    parts.insert("xl/drawings/vmlDrawing9.vml".into(), format!("{VML_ROOT}{map}{shapes}</xml>").into());
    let mut tail = format!(r#"<legacyDrawing xmlns:r="{NS_R}" r:id="rIdV"/>"#);
    if !vml_only {
        for c in controls {
            let name = format!("xl/ctrlProps/ctrlProp{}.xml", c.number);
            types += &format!(r#"<Override PartName="/{name}" ContentType="application/vnd.ms-excel.controlproperties+xml"/>"#);
            rels += &format!(r#"<Relationship Id="rIdC{0}" Type="{NS_R}/ctrlProp" Target="../ctrlProps/ctrlProp{0}.xml"/>"#, c.number);
            let head = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
            parts.insert(name, format!("{head}\r\n<formControlPr xmlns=\"{NS_X14}\" objectType=\"{}\"{}/>", c.kind, c.prop).into());
        }
        types += r#"<Override PartName="/xl/drawings/drawing9.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>"#;
        rels += &format!(r#"<Relationship Id="rIdD" Type="{NS_R}/drawing" Target="../drawings/drawing9.xml"/>"#);
        let twins: String = controls.iter().map(Control::twin).collect();
        parts.insert("xl/drawings/drawing9.xml".into(), format!(r#"<xdr:wsDr xmlns:xdr="{NS_XDR}" xmlns:a="{NS_A}">{twins}</xdr:wsDr>"#).into());
        let entries: String = controls.iter().map(Control::entry).collect();
        tail = format!(
            r#"<drawing xmlns:r="{NS_R}" r:id="rIdD"/>{tail}<mc:AlternateContent xmlns:mc="{NS_MC}"><mc:Choice xmlns:x14="{NS_X14}" xmlns:r="{NS_R}" xmlns:xdr="{NS_XDR}" Requires="x14"><controls>{entries}</controls></mc:Choice></mc:AlternateContent>"#
        );
    }
    let no_rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#;
    parts.entry("xl/worksheets/_rels/sheet1.xml.rels".into()).or_insert_with(|| no_rels.into());
    for (name, before, add) in [
        ("[Content_Types].xml", "</Types>", &types),
        ("xl/worksheets/_rels/sheet1.xml.rels", "</Relationships>", &rels),
        ("xl/worksheets/sheet1.xml", "</worksheet>", &tail),
    ] {
        edit_part(&mut parts, name, |text| inserted(&text, before, add));
    }
    zipped(parts)
}

fn edit_part(parts: &mut BTreeMap<String, Vec<u8>>, name: &str, edit: impl FnOnce(String) -> String) {
    let text = String::from_utf8(parts.remove(name).unwrap_or_else(|| panic!("{name}"))).unwrap();
    parts.insert(name.into(), edit(text).into_bytes());
}

/// XML with one spelling of everything that says the same.
fn same(xml: &str) -> String {
    let words: Vec<&str> = xml.split_whitespace().collect();
    let text = words.join(" ").replace('\'', "\"").replace("> <", "><").replace(" >", ">").replace(" />", "/>");
    plain(&text.replace(" </", "</").replace("<x:Anchor> ", "<x:Anchor>"))
}

/// The four places a file has a control in.
#[derive(Clone, Debug, PartialEq)]
struct Places {
    vml: String,
    prop: String,
    entry: String,
    twin: String,
}

impl Places {
    /// With `from` in one of them turned into `to`.
    fn with(mut self, of: fn(&mut Places) -> &mut String, from: &str, to: &str) -> Places {
        let text = of(&mut self);
        assert!(text.contains(from), "{from}: {text}");
        *text = text.replace(from, to);
        self
    }

    /// With the rows of the corners `by` further down, and the anchor of the VML as `vml` says.
    fn down(self, by: i64, vml: [&str; 2]) -> Places {
        let mut now = self.with(|p| &mut p.vml, vml[0], vml[1]);
        for text in [&mut now.entry, &mut now.twin] {
            let mut rows = text.split("<xdr:row>");
            let mut out = rows.next().unwrap().to_string();
            for rest in rows {
                let (row, rest) = rest.split_once('<').unwrap();
                out += &format!("<xdr:row>{}<{rest}", row.parse::<i64>().unwrap() + by);
            }
            *text = out;
        }
        now
    }
}

fn vml(p: &mut Places) -> &mut String {
    &mut p.vml
}

fn prop(p: &mut Places) -> &mut String {
    &mut p.prop
}

fn entry(p: &mut Places) -> &mut String {
    &mut p.entry
}

fn twin(p: &mut Places) -> &mut String {
    &mut p.twin
}

/// The part of `text` from `start` on up to the end of the next `end`.
fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = &text[text.find(start)?..];
    let after = start.len() + from[start.len()..].find(end)?;
    from.get(..after + end.len())
}

fn related(rels: &str, id: &str) -> String {
    let rel = rels.split("<Relationship ").find(|r| r.contains(&format!("Id=\"{id}\""))).unwrap_or_else(|| panic!("{id}: {rels}"));
    let target = attrs(&format!(" {rel}"), "Target")[0].to_string();
    target.strip_prefix('/').map_or_else(|| target.replace("../", "xl/"), str::to_string)
}

/// The controls of sheet `n` by name, with `N` for their numbers. The package is checked: its VML
/// is XML with one end for each start, and no two sheets have shapes of one number or block.
fn places(package: &[u8], n: usize) -> BTreeMap<String, Places> {
    let parts = consistent(package);
    let strict = parts.iter().filter(|(name, _)| name.ends_with(".vml")).map(|(name, text)| (format!("{name}.xml"), text.clone()));
    assert_namespaces(&strict.collect());
    assert_blocks(package);
    places_in(&parts, n)
}

fn places_in(parts: &BTreeMap<String, String>, n: usize) -> BTreeMap<String, Places> {
    let sheet = &parts[&format!("xl/worksheets/sheet{n}.xml")];
    let Some(rels) = parts.get(&format!("xl/worksheets/_rels/sheet{n}.xml.rels")) else { return BTreeMap::new() };
    let of = |element: &str| between(sheet, element, "/>").map(|tag| parts[&related(rels, attrs(tag, "r:id")[0])].clone()).unwrap_or_default();
    let (drawing, drawn) = (of("<drawing "), of("<legacyDrawing "));
    let mut out = BTreeMap::new();
    for choice in sheet.split("<mc:Choice").filter_map(|c| c.split("</mc:Choice>").next()).filter(|c| c.contains("</control>")) {
        let control = between(choice, "<control ", "</control>").unwrap();
        let [number, id, name] = ["shapeId", "r:id", "name"].map(|a| attrs(control, a)[0]);
        let spid = format!("_x0000_s{number}\"");
        let shape = drawn.split_inclusive("</v:shape>").find(|s| s.contains(&format!("id=\"{spid}"))).unwrap_or_else(|| panic!("{number}: {drawn}"));
        let shape = &shape[shape.rfind("<v:shape ").unwrap()..];
        let twin = drawing.split("<mc:AlternateContent").find(|t| t.contains(&spid)).unwrap_or_else(|| panic!("{number}: {drawing}"));
        let twin = between(twin, "<xdr:twoCellAnchor", "</xdr:twoCellAnchor>").unwrap_or_else(|| panic!("{twin}"));
        let props = &parts[&related(rels, id)];
        let place = |xml: &str| {
            let text = same(xml).replace(&spid, "_x0000_sN\"");
            let text = text.replace(&format!("shapeId=\"{number}\""), "shapeId=\"N\"").replace(&format!("r:id=\"{id}\""), "r:id=\"N\"");
            text.replace(&format!("cNvPr id=\"{number}\""), "cNvPr id=\"N\"")
        };
        let now =
            Places { vml: place(shape), prop: place(&props[props.find("<formControlPr").unwrap()..]), entry: place(control), twin: place(twin) };
        assert!(out.insert(name.to_string(), now).is_none(), "{name} is there twice");
    }
    out
}

/// The numbers of shapes that stand in `text`, VML or not.
fn numbers(text: &str) -> BTreeSet<u64> {
    let digits = |t: &str| t.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok();
    ["_x0000_s", "shapeId=\""].iter().flat_map(|before| text.split(before).skip(1)).filter_map(digits).collect()
}

/// The blocks of shape numbers a VML drawing claims.
fn claims(vml: &str) -> Vec<u64> {
    let map = between(vml, "<o:idmap", "/>").unwrap_or_else(|| panic!("{vml}"));
    attrs(map, "data")[0].split(',').map(|b| b.trim().parse().unwrap()).collect()
}

fn texts(package: &[u8]) -> BTreeMap<String, String> {
    parts(package).into_iter().map(|(name, data)| (name, String::from_utf8_lossy(&data).into_owned())).collect()
}

/// Each VML drawing claims the blocks of 1024 shape numbers it uses, and no other has them; the
/// shapes a sheet speaks of are in its own.
fn assert_blocks(package: &[u8]) {
    let parts = texts(package);
    let mut owner: BTreeMap<u64, &str> = BTreeMap::new();
    for (name, text) in parts.iter().filter(|(name, _)| name.ends_with(".vml")) {
        let claimed = claims(text);
        for number in numbers(text) {
            assert!(claimed.contains(&(number / 1024)), "{name} claims {claimed:?} and has shape {number}");
        }
        for block in claimed {
            if let Some(other) = owner.insert(block, name) {
                panic!("block {block} is claimed by {other} and {name}");
            }
        }
    }
    for (name, text) in parts.iter().filter(|(name, _)| name.starts_with("xl/worksheets/sheet")) {
        let Some(id) = between(text, "<legacyDrawing ", "/>").map(|tag| attrs(tag, "r:id")[0]) else { continue };
        let drawing = related(&parts[&name.replace("sheets/", "sheets/_rels/").replace(".xml", ".xml.rels")], id);
        let (said, there) = (numbers(text), numbers(&parts[&drawing]));
        assert!(said.is_subset(&there), "{name} speaks of {said:?}, {drawing} has {there:?}");
    }
}

/// The controls that TuraExcel has as the file has them.
fn original() -> BTreeMap<String, Places> {
    let mut all = places(&file(&all(), false), 1);
    assert!(all.remove("Check").is_some());
    all
}

fn ours(package: &[u8], n: usize) -> BTreeMap<String, Places> {
    let mut all = places(package, n);
    all.remove("Check");
    all
}

#[track_caller]
fn assert_same(now: &BTreeMap<String, Places>, want: &BTreeMap<String, Places>) {
    assert_eq!(now.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>());
    for (name, want) in want {
        let now = &now[name];
        assert_eq!(now.vml, want.vml, "{name}: VML");
        assert_eq!(now.prop, want.prop, "{name}: properties");
        assert_eq!(now.entry, want.entry, "{name}: entry");
        assert_eq!(now.twin, want.twin, "{name}: twin");
    }
}

/// The controls are saved as `want` has them, and again after opening the saved file.
#[track_caller]
fn assert_saves(s: &mut Session, want: &BTreeMap<String, Places>) {
    let first = saved(s);
    assert_eq!(first.told, Vec::<String>::new());
    assert_same(&ours(&first.package, 1), want);
    let (mut again, told) = open(&first.package);
    assert_eq!(told, Vec::<String>::new());
    assert_same(&ours(&saved(&mut again).package, 1), want);
}

fn edited(name: &str, edit: impl Fn(Places) -> Places) -> BTreeMap<String, Places> {
    let mut want = original();
    let now = edit(want.remove(name).unwrap());
    want.insert(name.into(), now);
    want
}

fn listed(s: &mut Session, key: &str, value: &str) -> Json {
    let list = run(s, "control.list", json!({}));
    list.as_array().unwrap().iter().find(|c| c[key] == value).unwrap_or_else(|| panic!("{value}: {list}")).clone()
}

fn format(s: &mut Session, name: &str, mut p: Json) {
    p["id"] = listed(s, "name", name)["id"].clone();
    run(s, "control.format", p);
}

fn caption(s: &mut Session, name: &str) -> String {
    listed(s, "name", name)["text"].as_str().unwrap().to_string()
}

fn opened() -> Session {
    let (s, told) = open(&file(&all(), false));
    assert_eq!(told, Vec::<String>::new());
    s
}

#[test]
fn untouched_controls_are_saved_as_they_were() {
    let mut s = opened();
    for (name, text) in [("Rich", "Bold red"), ("Mixed", "Stop the run"), ("Repeated", "Save")] {
        assert_eq!(caption(&mut s, name), text);
    }
    assert_saves(&mut s, &original());
    // Nor does anything else of the workbook change them: a note, which joins their drawing, other
    // objects, a number in a cell nothing is linked to.
    run(&mut s, "review.newComment", json!({"cell": "A1", "text": "Note"}));
    run(&mut s, "insert.shape", json!({"kind": "ellipse", "at": "J2"}));
    run(&mut s, "insert.button", json!({"at": "J9", "text": "New"}));
    run(&mut s, "cell.set", json!({"cell": "A2", "input": "5"}));
    let mut now = ours(&saved(&mut s).package, 1);
    assert_eq!(now.len(), NAMES.len() + 1);
    now.retain(|name, _| NAMES.contains(&name.as_str()));
    assert_same(&now, &original());
}

/// A sheet whose drawing has nothing but controls that TuraExcel has.
#[test]
fn controls_alone_on_a_sheet_keep_their_drawing() {
    for control in [rich(), scroll(), spin()] {
        let mut s = open(&file(std::slice::from_ref(&control), false)).0;
        let mut want = original();
        want.retain(|name, _| name == control.name);
        assert_saves(&mut s, &want);
    }
}

#[test]
fn rows_inserted_above_move_controls_and_change_nothing_else() {
    let mut s = opened();
    run(&mut s, "home.insertRows", json!({"rows": "1:2"}));
    let mut want = original();
    let anchors = [
        ("Rich", ["1, 5, 1, 2, 3, 10, 3, 6", "1, 5, 3, 2, 3, 10, 5, 6"]),
        ("Mixed", ["1, 0, 5, 0, 3, 0, 7, 0", "1, 0, 7, 0, 3, 0, 9, 0"]),
        ("Repeated", ["1, 0, 9, 0, 3, 0, 10, 0", "1, 0, 11, 0, 3, 0, 12, 0"]),
        ("Scroll", ["4, 0, 1, 0, 7, 0, 2, 0", "4, 0, 3, 0, 7, 0, 4, 0"]),
        ("Spin", ["4, 3, 4, 4, 4, 23, 7, 6", "4, 3, 6, 4, 4, 23, 9, 6"]),
    ];
    for (name, anchor) in anchors {
        let moved = want.remove(name).unwrap().down(2, anchor);
        want.insert(name.into(), moved);
    }
    // The linked cell moved as well.
    let link = want.remove("Scroll").unwrap().with(vml, "$B$20", "$B$22").with(prop, "$B$20", "$B$22");
    want.insert("Scroll".into(), link);
    assert_saves(&mut s, &want);
    run(&mut s, "edit.undo", json!({}));
    assert_saves(&mut s, &original());
}

/// The number, from 1, of the sheet called `name`.
fn sheet_called(s: &Session, name: &str) -> usize {
    1 + s.doc().unwrap().wb.sheets.iter().position(|sh| sh.name == name).unwrap_or_else(|| panic!("{name}"))
}

#[test]
fn a_copied_sheet_has_its_controls_with_their_whole_look() {
    let mut s = opened();
    run(&mut s, "sheet.move", json!({"sheet": 0, "to": 2, "copy": true}));
    let copy = sheet_called(&s, "Home (2)");
    let home = sheet_called(&s, "Home");
    let package = saved(&mut s).package;
    assert_same(&ours(&package, home), &original());
    assert_same(&ours(&package, copy), &original());
    // What is done to the copy isn't done to the other.
    run(&mut s, "sheet.activate", json!({"sheet": copy - 1}));
    format(&mut s, "Scroll", json!({"max": 90}));
    let want = edited("Scroll", |p| p.with(vml, "<x:Max>100<", "<x:Max>90<").with(prop, "max=\"100\"", "max=\"90\""));
    let package = saved(&mut s).package;
    let again = saved(&mut open(&package).0).package;
    for package in [package, again] {
        assert_same(&ours(&package, home), &original());
        assert_same(&ours(&package, copy), &want);
    }
}

#[test]
fn links_follow_a_renamed_and_a_deleted_sheet() {
    let mut s = opened();
    let to = |link: &'static str| edited("Spin", move |p| p.with(vml, "Text!$C$3", link).with(prop, "Text!$C$3", link));
    run(&mut s, "sheet.rename", json!({"sheet": 1, "name": "Other one"}));
    // `same` has one kind of quotes.
    assert_saves(&mut s, &to("\"Other one\"!$C$3"));
    run(&mut s, "sheet.rename", json!({"sheet": 1, "name": "Other"}));
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "First"}));
    assert_saves(&mut s, &to("Other!$C$3"));
    run(&mut s, "home.deleteSheet", json!({"sheet": 1}));
    let now = ours(&saved(&mut s).package, 1);
    let was = original();
    for name in NAMES.iter().filter(|name| **name != "Spin") {
        assert_eq!(now[*name], was[*name], "{name}");
    }
    let (now, was) = (&now["Spin"], &was["Spin"]);
    assert!(now.prop.contains("#REF!") && now.vml.contains("#REF!</x:FmlaLink>"), "{now:?}");
    assert!(now.prop.contains(r#"noThreeD="1" page="10""#) && now.vml.contains("<x:NoThreeD/>"), "{now:?}");
    assert_eq!((&now.entry, &now.twin), (&was.entry, &was.twin));
}

#[test]
fn a_deleted_sheet_comes_back_with_its_controls() {
    let mut s = opened();
    run(&mut s, "home.deleteSheet", json!({"sheet": 0}));
    let package = saved(&mut s).package;
    assert!(places(&package, 1).is_empty());
    assert!(!parts(&package).keys().any(|name| name.contains("ctrlProp") || name.ends_with(".vml")));
    run(&mut s, "edit.undo", json!({}));
    assert_saves(&mut s, &original());
}

#[test]
fn a_new_caption_takes_the_format_of_the_first_character() {
    let mut s = opened();
    format(&mut s, "Rich", json!({"text": "Go & see"}));
    let want = edited("Rich", |p| p.with(vml, "<b>Bold red</b>", "<b>Go &amp; see</b>").with(twin, "<a:t>Bold red</a:t>", "<a:t>Go &amp; see</a:t>"));
    assert_saves(&mut s, &want);
    run(&mut s, "edit.undo", json!({}));
    assert_saves(&mut s, &original());
    // Plain words around one in blue: all of it is plain. The description was somebody's own.
    format(&mut s, "Mixed", json!({"text": "Halt"}));
    let now = ours(&saved(&mut s).package, 1);
    let font = r##"<font face="Aptos Narrow" size="220" color="#000000">Halt</font></div>"##;
    assert!(now["Mixed"].vml.contains(&format!("<div style=\"text-align:left\">{font}")), "{}", now["Mixed"].vml);
    let run = r#"<a:r><a:rPr lang="en-US" sz="1100" b="0" i="0"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="Aptos Narrow"/></a:rPr><a:t>Halt</a:t></a:r></a:p></xdr:txBody>"#;
    assert!(now["Mixed"].twin.contains(run) && now["Mixed"].twin.matches("<a:r>").count() == 1, "{}", now["Mixed"].twin);
    let was = original();
    assert_eq!((&now["Mixed"].prop, &now["Mixed"].entry), (&was["Mixed"].prop, &was["Mixed"].entry));
    let around = |text: &str, inside: [&str; 2]| text.replace(between(text, inside[0], inside[1]).unwrap(), "");
    let inside = ["<v:textbox", "</v:textbox>"];
    assert_eq!(around(&now["Mixed"].vml, inside), around(&was["Mixed"].vml, inside));
    let inside = ["<a:r>", "</xdr:txBody>"];
    assert_eq!(around(&now["Mixed"].twin, inside), around(&was["Mixed"].twin, inside));
    assert_saves(&mut s, &now);
}

#[test]
fn a_description_that_repeats_the_caption_follows_it() {
    let mut s = opened();
    format(&mut s, "Repeated", json!({"text": "Keep"}));
    let want = edited("Repeated", |p| {
        let p =
            p.with(vml, "<u>Save</u>", "<u>Keep</u>").with(vml, "alt=\"Save\"", "alt=\"Keep\"").with(entry, "altText=\"Save\"", "altText=\"Keep\"");
        p.with(twin, "descr=\"Save\"", "descr=\"Keep\"").with(twin, "<a:t>Save<", "<a:t>Keep<")
    });
    assert_saves(&mut s, &want);
}

#[test]
fn a_caption_of_more_lines_is_read_back() {
    let mut s = opened();
    run(&mut s, "insert.button", json!({"at": "J9", "text": "One\nTwo"}));
    format(&mut s, "Rich", json!({"text": "First\n\nthird <3"}));
    let first = saved(&mut s).package;
    let now = places(&first, 1);
    assert!(now["Rich"].vml.contains("<b>First<br/><br/>third &lt;3</b>"), "{}", now["Rich"].vml);
    assert_eq!(now["Rich"].twin.matches("<a:p>").count(), 3, "{}", now["Rich"].twin);
    let mut again = open(&first).0;
    assert_eq!(caption(&mut again, "Rich"), "First\n\nthird <3");
    listed(&mut again, "text", "One\nTwo");
    assert_same(&places(&saved(&mut again).package, 1), &now);
}

#[test]
fn other_edits_change_only_what_they_are_about() {
    type Edit = (&'static str, &'static str, Json, fn(Places) -> Places);
    let edits: Vec<Edit> = vec![
        ("Scroll", "control.format", json!({"value": 45}), |p| p.with(vml, "<x:Val>30<", "<x:Val>45<").with(prop, "val=\"30\"", "val=\"45\"")),
        ("Scroll", "control.format", json!({"page": 20}), |p| p.with(vml, "<x:Page>15<", "<x:Page>20<").with(prop, " page=\"15\"", " page=\"20\"")),
        ("Scroll", "control.format", json!({"min": 10}), |p| {
            p.with(vml, "<x:Min>0<", "<x:Min>10<").with(prop, " val=\"30\"", " val=\"30\" min=\"10\"")
        }),
        ("Scroll", "control.format", json!({"horizontal": false}), |p| p.with(vml, "<x:Horiz/>", "").with(prop, " horiz=\"1\"", "")),
        ("Scroll", "control.format", json!({"link": ""}), |p| {
            p.with(vml, "<x:FmlaLink>$B$20</x:FmlaLink>", "").with(prop, " fmlaLink=\"$B$20\"", "")
        }),
        ("Spin", "control.format", json!({"value": 8}), |p| p.with(vml, "<x:Val>7<", "<x:Val>8<").with(prop, " val=\"7\"", " val=\"8\"")),
        ("Rich", "control.format", json!({"print": true}), |p| {
            let p = p.with(vml, "<x:PrintObject>False</x:PrintObject>", "").with(entry, " print=\"0\"", "");
            p.with(twin, " fPrintsWithSheet=\"0\"", "")
        }),
        ("Rich", "control.assign", json!({"macro": "Other"}), |p| {
            p.with(vml, "[0]!Go", "[0]!Other").with(entry, "[0]!Go", "[0]!Other").with(twin, "[0]!Go", "[0]!Other")
        }),
        ("Mixed", "control.format", json!({"name": "Mixed"}), |p| p),
    ];
    for (name, command, mut params, change) in edits {
        let mut s = opened();
        params["id"] = listed(&mut s, "name", name)["id"].clone();
        run(&mut s, command, params.clone());
        assert_saves(&mut s, &edited(name, change));
        if params.get("name").is_none() {
            run(&mut s, "edit.undo", json!({}));
            assert_saves(&mut s, &original());
        }
    }
}

/// What the file says by having or not having something.
#[test]
fn locks_and_how_a_control_moves_are_written_where_the_file_has_them() {
    let mut s = opened();
    format(&mut s, "Scroll", json!({"locked": false, "print": false}));
    let id = listed(&mut s, "name", "Scroll")["id"].clone();
    run(&mut s, "object.setAnchorMode", json!({"kind": "control", "id": id, "mode": "moveOnly"}));
    let (now, was) = (ours(&saved(&mut s).package, 1), original());
    let (now, was) = (&now["Scroll"], &was["Scroll"]);
    assert_eq!(now.prop, was.prop);
    let without = |text: &str, what: &[&str]| {
        what.iter().fold(text.to_string(), |text, what| {
            assert_eq!(text.matches(what).count(), 1, "{what}: {text}");
            text.replace(what, "")
        })
    };
    let added = ["<x:SizeWithCells/>", "<x:PrintObject>False</x:PrintObject>", "<x:Locked>False</x:Locked>"];
    assert_eq!(without(&now.vml, &added), was.vml);
    assert_eq!(without(&now.entry, &[" print=\"0\"", " locked=\"0\""]), without(&was.entry, &[" sizeWithCells=\"1\""]));
    assert_eq!(without(&now.twin, &[" editAs=\"oneCell\"", " fPrintsWithSheet=\"0\"", " fLocksWithSheet=\"0\""]), was.twin);
    let again = ours(&saved(&mut open(&saved(&mut s).package).0).package, 1);
    assert_eq!(&again["Scroll"], now);
}

#[test]
fn a_new_name_is_written_in_the_sheet_and_the_drawing() {
    let mut s = opened();
    format(&mut s, "Mixed", json!({"name": "Halt"}));
    let mut want = original();
    let p = want.remove("Mixed").unwrap().with(entry, "name=\"Mixed\"", "name=\"Halt\"").with(twin, "name=\"Mixed\"", "name=\"Halt\"");
    want.insert("Halt".into(), p);
    assert_saves(&mut s, &want);
}

/// The corners in the sheet's entry or the twin, offsets in pixels, as in the VML drawing.
fn corners(text: &str) -> Vec<i64> {
    let values =
        |tag: &str| -> Vec<i64> { text.split(&format!("<xdr:{tag}>")).skip(1).map(|n| n.split('<').next().unwrap().parse().unwrap()).collect() };
    let [col, dx, row, dy] = ["col", "colOff", "row", "rowOff"].map(values);
    (0..2).flat_map(|i| [col[i], (dx[i] + 4762) / 9525, row[i], (dy[i] + 4762) / 9525]).collect()
}

#[test]
fn a_moved_or_resized_control_keeps_its_look() {
    let mut s = opened();
    let spin = listed(&mut s, "name", "Spin")["id"].clone();
    run(&mut s, "object.move", json!({"kind": "control", "id": spin, "at": "J12", "dx": 4, "dy": 1}));
    let button = listed(&mut s, "name", "Rich")["id"].clone();
    run(&mut s, "object.move", json!({"kind": "control", "id": button, "width": 150, "height": 60}));
    let package = saved(&mut s).package;
    let (now, was) = (ours(&package, 1), original());
    for name in ["Mixed", "Repeated", "Scroll"] {
        assert_eq!(now[name], was[name], "{name}");
    }
    for (name, start) in [("Spin", [9, 4, 11, 1]), ("Rich", [1, 5, 1, 2])] {
        let (now, was) = (&now[name], &was[name]);
        assert_eq!(now.prop, was.prop);
        let anchor = between(&now.vml, "<x:Anchor>", "</x:Anchor>").unwrap();
        let at: Vec<i64> = anchor[10..].split([',', '<']).filter_map(|n| n.trim().parse().ok()).collect();
        assert_eq!(at[..4], start);
        assert_eq!((&corners(&now.entry), &corners(&now.twin)), (&at, &at), "the places agree");
        assert_ne!(now.vml, was.vml);
        // Nothing but the place changed.
        let rest = |text: &str, inside: [&str; 2]| text.replace(between(text, inside[0], inside[1]).unwrap(), "");
        let vml = |text: &str| rest(&rest(text, [" style=\"", "\""]), ["<x:Anchor>", "</x:Anchor>"]);
        assert_eq!(vml(&now.vml), vml(&was.vml), "{name}");
        assert_eq!(rest(&now.entry, ["<from>", "</to>"]), rest(&was.entry, ["<from>", "</to>"]));
        let twin = |text: &str| rest(&rest(text, ["<xdr:from>", "</xdr:to>"]), ["<a:xfrm>", "</a:xfrm>"]);
        assert_eq!(twin(&now.twin), twin(&was.twin));
    }
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    assert_saves(&mut s, &original());
}

/// The attributes of the one element of a properties part.
fn attributes(tag: &str) -> BTreeSet<String> {
    let (_, mut rest) = tag.split_once(' ').unwrap();
    let mut out = BTreeSet::new();
    while let Some((name, more)) = rest.split_once("=\"") {
        let (value, after) = more.split_once('"').unwrap();
        out.insert(format!("{}={value}", name.trim()));
        rest = after;
    }
    out
}

/// A file of an old Excel: the other places are made from the VML drawing and agree with it.
#[test]
fn a_file_that_has_the_vml_only_keeps_the_look() {
    let (mut s, told) = open(&file(&[rich(), mixed(), scroll(), spin()], true));
    assert_eq!(told, Vec::<String>::new());
    let package = saved(&mut s).package;
    let now = places(&package, 1);
    assert_eq!(now.len(), 4);
    let was = original();
    let of = |text: &str| now.values().find(|p| p.vml.contains(text)).unwrap_or_else(|| panic!("{text}: {now:?}"));
    for (name, text) in [("Rich", "Bold red"), ("Mixed", ">the<"), ("Scroll", "\"Scroll\""), ("Spin", "\"Spin\"")] {
        let (now, was) = (of(text), &was[name]);
        assert_eq!(now.vml, was.vml, "{name}");
        let (now, was) = (attributes(&now.prop), attributes(&was.prop));
        assert!(was.is_subset(&now), "{name}: {was:?} {now:?}");
    }
    let has = |twin: &str, all: &[&str]| all.iter().for_each(|text| assert!(twin.contains(text), "{text}: {twin}"));
    let rich = &of("Bold red").twin;
    has(rich, &["algn=\"ctr\"", "anchor=\"ctr\"", "sz=\"1400\"", "b=\"1\"", "typeface=\"Arial\"", "<a:srgbClr val=\"FF0000\"/>", ">Bold red</a:t>"]);
    let mixed = &of(">the<").twin;
    has(mixed, &["algn=\"l\"", "anchor=\"t\"", "sz=\"1100\"", "i=\"1\"", "<a:srgbClr val=\"0000FF\"/>", ">Stop</a:t>", ">the</a:t>", "> run</a:t>"]);
    assert_eq!(mixed.matches("<a:r>").count(), 3, "{mixed}");
    // It stays that way, and a new caption goes to both.
    let mut again = open(&package).0;
    assert_same(&places(&saved(&mut again).package, 1), &now);
    let id = listed(&mut again, "text", "Stop the run")["id"].clone();
    run(&mut again, "control.format", json!({"id": id, "text": "Halt"}));
    let now = places(&saved(&mut again).package, 1);
    let halt = now.values().find(|p| p.vml.contains("Halt")).unwrap();
    assert!(halt.vml.contains(r##"color="#000000">Halt</font></div>"##), "{}", halt.vml);
    assert!(halt.twin.contains(">Halt</a:t>") && halt.twin.matches("<a:r>").count() == 1, "{}", halt.twin);
}

/// HTML in VML need not be XML, but what is saved is.
#[test]
fn a_caption_with_html_in_it_is_saved_as_xml() {
    let mut html = rich();
    html.inside = "<v:textbox><div style='text-align:center'><font face=\"Arial\" size=\"280\" color=\"10\">One<br>two&nbsp;&amp; three</font></div></v:textbox>".into();
    let mut s = open(&file(&[html], false)).0;
    assert_eq!(caption(&mut s, "Rich").replace('\u{a0}', " "), "One\ntwo & three");
    let now = places(&saved(&mut s).package, 1);
    let vml = &now["Rich"].vml;
    assert!(vml.contains(r#"<font face="Arial" size="280" color="10">One<br/>two"#) && vml.contains("buttonFace [67]"), "{vml}");
}

#[test]
fn a_turaexcel_file_keeps_the_look() {
    let mut s = opened();
    let file = run(&mut s, "file.saveBytes", json!({"format": "json"}));
    let mut back = Session::new();
    run(&mut back, "file.open", json!({"name": "looks.json", "base64": file["base64"]}));
    assert_saves(&mut back, &original());
    format(&mut back, "Rich", json!({"text": "Go"}));
    let now = ours(&saved(&mut back).package, 1);
    assert!(now["Rich"].vml.contains("<b>Go</b>"), "{}", now["Rich"].vml);
}

/// Saves, checks the numbers of the shapes and that opening and saving again claims no more.
#[track_caller]
fn assert_numbered(s: &mut Session, drawings: usize) {
    let package = saved(s).package;
    let again = saved(&mut open(&package).0).package;
    let claimed = [&package, &again].map(|package| {
        assert_blocks(package);
        let parts = texts(package);
        let drawn: Vec<&String> = parts.iter().filter(|(name, _)| name.ends_with(".vml")).map(|(_, text)| text).collect();
        assert_eq!(drawn.len(), drawings);
        drawn.into_iter().map(|text| claims(text).len()).sum::<usize>()
    });
    assert_eq!(claimed[0], claimed[1]);
}

/// Excel shows the objects of a sheet twice when another has the same block of shape numbers.
#[test]
fn every_sheet_has_shape_numbers_of_its_own() {
    let mut s = opened();
    // The second sheet has a note and nothing else.
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "review.newComment", json!({"cell": "B2", "text": "Note"}));
    assert_numbered(&mut s, 2);
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    run(&mut s, "sheet.move", json!({"sheet": 0, "to": 2, "copy": true}));
    assert_numbered(&mut s, 3);
    run(&mut s, "home.insertSheet", json!({"name": "New"}));
    run(&mut s, "insert.slider", json!({"at": "B2"}));
    run(&mut s, "review.newComment", json!({"cell": "B9", "text": "Note"}));
    assert_numbered(&mut s, 4);
}

/// A copy alone: nothing but the first sheet's own buttons takes numbers.
#[test]
fn a_copy_has_shape_numbers_of_its_own() {
    let mut s = opened();
    run(&mut s, "sheet.move", json!({"sheet": 0, "to": 2, "copy": true}));
    assert_numbered(&mut s, 2);
}

/// Other programs number the shapes of every drawing alike.
#[test]
fn sheets_of_a_file_that_share_shape_numbers_get_their_own() {
    let mut parts = parts(&file(&all(), false));
    // The second sheet has the same controls, with the same numbers, and both have header pictures.
    let text = |parts: &BTreeMap<String, Vec<u8>>, name: &str| String::from_utf8(parts[name].clone()).unwrap();
    let first = text(&parts, "xl/worksheets/sheet1.xml");
    let tail = between(&first, "<drawing ", "</worksheet>").unwrap().replace("</worksheet>", "");
    edit_part(&mut parts, "xl/worksheets/sheet2.xml", |sheet| inserted(&sheet, "</worksheet>", &tail));
    let mut rels = text(&parts, "xl/worksheets/_rels/sheet1.xml.rels");
    for (from, to) in [("/drawing9.xml", "/drawing8.xml"), ("/vmlDrawing9.vml", "/vmlDrawing8.vml")] {
        let data = parts[&format!("xl/drawings{from}")].clone();
        parts.insert(format!("xl/drawings{to}"), data);
        rels = rels.replace(from, to);
    }
    parts.insert("xl/worksheets/_rels/sheet2.xml.rels".into(), rels.into_bytes());
    let drawing = r#"<Override PartName="/xl/drawings/drawing8.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>"#;
    edit_part(&mut parts, "[Content_Types].xml", |types| inserted(&types, "</Types>", drawing));
    let header = format!(
        r##"{VML_ROOT}<o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout><v:shape id="LH" o:spid="_x0000_s1025" type="#_x0000_t75" style="width:10pt;height:10pt"><v:fill opacity="1"/></v:shape></xml>"##
    );
    for n in [1, 2] {
        parts.insert(format!("xl/drawings/vmlDrawing{n}1.vml"), header.clone().into_bytes());
        let rel = format!(r#"<Relationship Id="rIdH" Type="{NS_R}/vmlDrawing" Target="../drawings/vmlDrawing{n}1.vml"/>"#);
        edit_part(&mut parts, &format!("xl/worksheets/_rels/sheet{n}.xml.rels"), |rels| inserted(&rels, "</Relationships>", &rel));
        edit_part(&mut parts, &format!("xl/worksheets/sheet{n}.xml"), |sheet| {
            let legacy = between(&sheet, "<legacyDrawing ", "/>").unwrap();
            sheet.replace(legacy, &format!(r#"{legacy}<legacyDrawingHF xmlns:r="{NS_R}" r:id="rIdH"/>"#))
        });
    }
    let mut s = open(&zipped(parts)).0;
    assert_numbered(&mut s, 4);
    // The check boxes too, with everything that speaks of them.
    let package = saved(&mut s).package;
    let want = places(&file(&all(), false), 1);
    assert_same(&places(&package, 1), &want);
    assert_same(&places(&package, 2), &want);
}

/// HTML with an element that isn't closed takes the rest of the drawing with it. The other places
/// still have their controls.
#[test]
fn a_damaged_caption_is_told_and_costs_nothing_but_the_vml() {
    let mut open_ended = rich();
    open_ended.inside = "<v:textbox><div><b>Bold red</div></v:textbox>".into();
    let (mut s, told) = open(&file(&[open_ended, spin()], false));
    let names_both = |told: &[String]| ["Rich", "Spin"].iter().all(|name| told.iter().any(|t| t.contains(name)));
    assert!(names_both(&told), "{told:?}");
    assert_eq!(caption(&mut s, "Rich"), "Bold red");
    let saved = saved(&mut s);
    assert!(names_both(&saved.told), "{:?}", saved.told);
    let (now, was) = (places(&saved.package, 1), original());
    assert!(now["Rich"].vml.contains("Bold red"), "{}", now["Rich"].vml);
    for name in ["Rich", "Spin"] {
        let (now, was) = (&now[name], &was[name]);
        assert_eq!((&now.prop, &now.entry, &now.twin), (&was.prop, &was.entry, &was.twin));
    }
}

/// A caption with more formats than are kept.
#[test]
fn a_look_that_cannot_be_kept_is_told() {
    let mut big = rich();
    big.inside = format!("<v:textbox><div>{}</div></v:textbox>", "<b>a</b>".repeat(400_000));
    let (mut s, told) = open(&file(&[big, spin()], false));
    assert!(told.iter().any(|t| t.contains("Rich") && !t.contains("Spin")), "{told:?}");
    let saved = saved(&mut s);
    assert!(saved.told.iter().any(|t| t.contains("Rich") && !t.contains("Spin")), "{:?}", saved.told);
    let now = places(&saved.package, 1);
    assert_eq!(now.len(), 2);
    assert_eq!(now["Spin"], original()["Spin"]);
}
