//! A workbook with objects another program drew, for the tests of what a save does with them
//! (`object_look`, `object_place`): how it is made, opened, saved and read back.

use std::collections::BTreeMap;

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};

use crate::saved_objects::{attrs, consistent, parts, run, zipped};

const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const THEME: &str = "xl/theme/theme1.xml";
pub(crate) const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n the picture itself";
pub(crate) const FILLING: &[u8] = b"\x89PNG\r\n\x1a\n the picture that fills a shape";
pub(crate) const RECT: &str = r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#;

/// Format scheme of a theme whose lines, second fill and third effect are its own.
pub(crate) const FORMATS: &str = r#"<a:fmtScheme name="Theirs"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"><a:tint val="67000"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"><a:shade val="90000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="22225" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln><a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst><a:outerShdw blurRad="57150" dist="19050" dir="5400000" algn="ctr" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="63000"/></a:srgbClr></a:outerShdw></a:effectLst></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme>"#;

/// A corner of an anchor: column, its offset, row, its offset.
pub(crate) type Corner = [i64; 4];

pub(crate) fn corner(tag: &str, [col, col_off, row, row_off]: Corner) -> String {
    format!(
        "<xdr:{tag}><xdr:col>{col}</xdr:col><xdr:colOff>{col_off}</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>{row_off}</xdr:rowOff></xdr:{tag}>"
    )
}

pub(crate) fn two_cell(attrs: &str, from: Corner, to: Corner, object: &str, client: &str) -> String {
    format!("<xdr:twoCellAnchor{attrs}>{}{}{object}<xdr:clientData{client}/></xdr:twoCellAnchor>", corner("from", from), corner("to", to))
}

pub(crate) fn one_cell(from: Corner, [cx, cy]: [i64; 2], object: &str) -> String {
    format!(r#"<xdr:oneCellAnchor>{}<xdr:ext cx="{cx}" cy="{cy}"/>{object}<xdr:clientData/></xdr:oneCellAnchor>"#, corner("from", from))
}

/// A shape: the attributes of `xdr:sp` and `xdr:cNvPr`, the rest of `xdr:cNvSpPr` from its name on,
/// what its `xdr:spPr` holds and what follows it.
pub(crate) fn shape(attrs: &str, properties: &str, own: &str, look: &str, body: &str) -> String {
    format!(r#"<xdr:sp {attrs}><xdr:nvSpPr><xdr:cNvPr {properties}/><xdr:cNvSpPr{own}</xdr:nvSpPr><xdr:spPr>{look}</xdr:spPr>{body}</xdr:sp>"#)
}

/// A workbook with the sheets "Home", which has the drawing `anchors` with a picture, a picture
/// fill, ink and a chart as relations `rId1` to `rId4`, and "Text".
pub(crate) fn package(anchors: &str) -> Vec<u8> {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Home"}));
    run(&mut s, "home.insertSheet", json!({"name": "Text"}));
    run(&mut s, "cell.set", json!({"cell": "A1", "input": "Enrolled"}));
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    run(&mut s, "cell.set", json!({"cell": "H2", "input": "Here"}));
    run(&mut s, "insert.chart", json!({"range": "A1:B4", "type": "column", "at": "H8"}));
    let mut parts = parts(&saved(&mut s).package);
    let mut edit = |name: &str, f: &dyn Fn(String) -> String| {
        let text = String::from_utf8(parts.remove(name).unwrap()).unwrap();
        let new = f(text.clone());
        assert_ne!(new, text, "{name}");
        parts.insert(name.into(), new.into_bytes());
    };
    let types =
        r#"<Default Extension="png" ContentType="image/png"/><Override PartName="/xl/ink/ink1.xml" ContentType="application/inkml+xml"/></Types>"#;
    edit("[Content_Types].xml", &|x| x.replace("</Types>", types));
    edit(THEME, &|x| {
        let (head, rest) = x.split_once("<a:fmtScheme").unwrap();
        format!("{head}{FORMATS}{}", rest.split_once("</a:fmtScheme>").unwrap().1)
    });
    let drawn = [
        ("rId1", "image", "media/image1.png"),
        ("rId2", "image", "media/image2.png"),
        ("rId3", "customXml", "ink/ink1.xml"),
        ("rId4", "chart", "charts/chart1.xml"),
    ];
    let rels: String =
        drawn.iter().map(|(id, kind, target)| format!(r#"<Relationship Id="{id}" Type="{NS_R}/{kind}" Target="../{target}"/>"#)).collect();
    edit("xl/drawings/_rels/drawing1.xml.rels", &|_| {
        format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#)
    });
    edit("xl/drawings/drawing1.xml", &|_| {
        format!(
            r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{NS_R}">{anchors}</xdr:wsDr>"#
        )
    });
    let mut add = |name: &str, data: &[u8]| assert!(parts.insert(name.into(), data.to_vec()).is_none(), "{name}");
    add("xl/media/image1.png", PICTURE);
    add("xl/media/image2.png", FILLING);
    add("xl/ink/ink1.xml", br#"<inkml:ink xmlns:inkml="http://www.w3.org/2003/InkML"><inkml:trace>1 1, 2 2</inkml:trace></inkml:ink>"#);
    zipped(parts)
}

/// The opened workbook, and what opening it told.
pub(crate) fn open(package: &[u8]) -> (Session, Vec<String>) {
    let mut s = Session::new();
    let opened = run(&mut s, "file.open", json!({"name": "drawn.xlsx", "base64": base64_encode(package)}));
    (s, told(&opened))
}

fn told(result: &Json) -> Vec<String> {
    result["warnings"].as_array().into_iter().flatten().filter_map(Json::as_str).map(str::to_string).collect()
}

pub(crate) struct Saved {
    pub package: Vec<u8>,
    pub told: Vec<String>,
}

pub(crate) fn saved(s: &mut Session) -> Saved {
    let saved = run(s, "file.saveBytes", json!({"format": "xlsx"}));
    Saved { package: base64_decode(saved["base64"].as_str().unwrap()).unwrap(), told: told(&saved) }
}

/// XML without namespace declarations, and with one spelling of an empty element.
pub(crate) fn plain(xml: &str) -> String {
    let mut out = String::new();
    for (i, piece) in xml.split(" xmlns:").enumerate() {
        out.push_str(if i == 0 { piece } else { piece.splitn(3, '"').nth(2).unwrap() });
    }
    let mut from = 0;
    while let Some(at) = out[from..].find("></").map(|at| from + at) {
        let open = out[..at].rfind('<').unwrap();
        let name = out[open + 1..at].split(' ').next().unwrap();
        let close = format!("></{name}>");
        if out[at..].starts_with(&close) {
            out.replace_range(at..at + close.len(), "/>");
        }
        from = at + 1;
    }
    out
}

/// A part of `package` as text, `""` without it.
pub(crate) fn part(package: &[u8], name: &str) -> String {
    parts(package).remove(name).map(|data| String::from_utf8_lossy(&data).into_owned()).unwrap_or_default()
}

pub(crate) fn theme(package: &[u8]) -> String {
    plain(&part(package, THEME))
}

/// The anchors of drawing `n` by the name of their (first) object, with what a relation leads to
/// in place of its id. The package is checked first.
pub(crate) fn anchors(package: &[u8], n: usize) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (name, anchor) in stacked(package, n) {
        assert!(out.insert(name.clone(), anchor).is_none(), "{name} is there twice");
    }
    out
}

/// [`anchors`] in the order the drawing has them, which is the one they are stacked in.
pub(crate) fn stacked(package: &[u8], n: usize) -> Vec<(String, String)> {
    consistent(package);
    let parts = parts(package);
    let text = |name: String| parts.get(&name).map(|d| String::from_utf8_lossy(d).into_owned()).unwrap_or_default();
    let mut xml = plain(&text(format!("xl/drawings/drawing{n}.xml")));
    let rels = text(format!("xl/drawings/_rels/drawing{n}.xml.rels"));
    for rel in rels.split("<Relationship ").skip(1).map(|r| format!(" {r}")) {
        let target = attrs(&rel, "Target")[0];
        let path = target.strip_prefix('/').map_or_else(|| target.replace("../", "xl/"), str::to_string);
        let leads = match parts.get(&path) {
            Some(data) if !target.contains("/charts/") => String::from_utf8_lossy(data).replace('"', "'"),
            _ => target.rsplit('/').next().unwrap().to_string(),
        };
        for attr in ["embed", "id", "link"] {
            xml = xml.replace(&format!("r:{attr}=\"{}\"", attrs(&rel, "Id")[0]), &format!("r:{attr}=({leads})"));
        }
    }
    let mut out = vec![];
    let mut rest = xml.as_str();
    while let Some(start) = ["<xdr:twoCellAnchor", "<xdr:oneCellAnchor", "<xdr:absoluteAnchor"].iter().filter_map(|t| rest.find(t)).min() {
        let tag = rest[start + 1..].split([' ', '>']).next().unwrap();
        let close = format!("</{tag}>");
        let end = start + rest[start..].find(&close).unwrap() + close.len();
        let anchor = &rest[start..end];
        let name = attrs(&anchor[anchor.find("cNvPr ").unwrap()..], "name")[0].to_string();
        out.push((name, anchor.to_string()));
        rest = &rest[end..];
    }
    out
}

/// The kind and the id of the object the selection pane calls `name`.
pub(crate) fn id_of(s: &mut Session, name: &str) -> (String, u32) {
    let listed = run(s, "arrange.selectionPane", json!({}));
    let object = listed.as_array().unwrap().iter().find(|o| o["name"] == name).unwrap_or_else(|| panic!("{name}: {listed}"));
    (object["kind"].as_str().unwrap().to_string(), u32::try_from(object["id"].as_u64().unwrap()).unwrap())
}
