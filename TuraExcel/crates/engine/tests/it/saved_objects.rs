//! A sheet with a chart from another program, a picture and a slicer: the parts of the saved
//! package fit together, whatever happened to the sheet, and what can't be kept is told.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};

const STYLE: &str = "xl/charts/style1.xml";

pub(crate) fn run(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

pub(crate) fn parts(package: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(package)).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        assert!(out.insert(name.clone(), data).is_none(), "{name} is there twice");
    }
    out
}

/// The values of attribute `name` in `xml`, in order.
pub(crate) fn attrs<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    xml.split(&format!(" {name}=\"")).skip(1).filter_map(|rest| rest.split('"').next()).collect()
}

fn assert_distinct(values: &[&str], what: &str) {
    assert_eq!(values.iter().collect::<BTreeSet<_>>().len(), values.len(), "{what}: {values:?}");
}

/// Every prefix in the XML parts is declared where it is used, those that `Requires` and `Ignorable`
/// list too, and no element has an attribute twice: what a parser that knows namespaces refuses.
pub(crate) fn assert_namespaces(parts: &BTreeMap<String, String>) {
    let is_xml = |name: &str| [".xml", ".rels", ".vml"].iter().any(|end| name.ends_with(end));
    for (name, text) in parts.iter().filter(|(name, _)| is_xml(name)) {
        // The open elements, and the prefixes each declares.
        let mut open: Vec<(&str, Vec<&str>)> = vec![];
        let mut rest = text.as_str();
        while let Some(start) = rest.find('<') {
            rest = &rest[start..];
            let skip = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>"), ("<!", ">")].into_iter().find(|(from, _)| rest.starts_with(from));
            if let Some((_, to)) = skip {
                rest = &rest[rest.find(to).unwrap() + to.len()..];
                continue;
            }
            let mut quote = None;
            let end = rest.find(|c| {
                match quote {
                    Some(q) if q == c => quote = None,
                    None if matches!(c, '"' | '\'') => quote = Some(c),
                    _ => {}
                }
                c == '>' && quote.is_none()
            });
            let (tag, after) = rest.split_at(end.unwrap_or_else(|| panic!("{name}: {rest}")) + 1);
            rest = after;
            if let Some(close) = tag.strip_prefix("</") {
                let close = close.trim_end_matches('>').trim_end();
                // VML has HTML in it, which need not close what it opens.
                while open.pop().unwrap_or_else(|| panic!("{name}: {tag}")).0 != close {
                    assert!(name.ends_with(".vml"), "{name}: {tag}");
                }
                continue;
            }
            let inside = tag[1..tag.len() - 1].trim_end_matches('/');
            let (element, mut said) = inside.split_once(|c: char| c.is_whitespace()).unwrap_or((inside, ""));
            let mut own = vec![];
            while let Some((key, value)) = said.split_once('=') {
                let value = value.trim_start();
                let (value, more) = value[1..].split_once(&value[..1]).unwrap();
                own.push((key.trim(), value));
                said = more;
            }
            let keys: Vec<&str> = own.iter().map(|(key, _)| *key).collect();
            assert_distinct(&keys, &format!("{name}: {tag}"));
            open.push((element, keys.iter().filter_map(|key| key.strip_prefix("xmlns:")).collect()));
            let listed = own.iter().filter(|(key, _)| *key == "Requires" || key.ends_with(":Ignorable")).flat_map(|(_, value)| value.split(' '));
            let named = keys.iter().copied().chain([element]).filter_map(|of| Some(of.split_once(':')?.0));
            for prefix in named.chain(listed).filter(|p| !matches!(*p, "xmlns" | "xml" | "")) {
                assert!(open.iter().any(|(_, declared)| declared.contains(&prefix)), "{name}: nothing declares {prefix}: {tag}");
            }
            if tag.ends_with("/>") {
                open.pop();
            }
        }
    }
}

/// Every relationship leads to a part and every `r:` attribute to a relationship, each part has a
/// content type, and no id or name that must be unique is used twice. The parts as text.
pub(crate) fn consistent(package: &[u8]) -> BTreeMap<String, String> {
    let parts: BTreeMap<String, String> =
        parts(package).into_iter().map(|(name, data)| (name, String::from_utf8_lossy(&data).into_owned())).collect();
    assert_namespaces(&parts);
    for (name, xml) in parts.iter().filter(|(name, _)| name.ends_with(".rels")) {
        let source = name.replace("_rels/", "");
        let source = source.trim_end_matches(".rels");
        let folder: Vec<&str> = source.split('/').rev().skip(1).collect::<Vec<_>>().into_iter().rev().collect();
        assert!(source.is_empty() || parts.contains_key(source), "{name} belongs to no part");
        let relations: Vec<&str> = xml.split("<Relationship ").skip(1).collect();
        for relation in &relations {
            let relation = format!(" {relation}");
            let target = attrs(&relation, "Target")[0];
            // A link to a place in this workbook (`#Summary!A1`) leads to no part.
            if relation.contains("TargetMode=\"External\"") || (relation.contains("/hyperlink\"") && target.starts_with('#')) {
                continue;
            }
            let mut path = if target.starts_with('/') { vec![] } else { folder.clone() };
            for step in target.split('/') {
                match step {
                    ".." => drop(path.pop()),
                    "" | "." => {}
                    _ => path.push(step),
                }
            }
            assert!(parts.contains_key(&path.join("/")), "{name}: {target}");
        }
        let ids = attrs(xml, "Id");
        assert_eq!(ids.len(), relations.len(), "{name}");
        assert_distinct(&ids, name);
        let Some(text) = parts.get(source) else { continue };
        for attr in ["r:id", "r:embed", "r:link", "r:pict"] {
            for id in attrs(text, attr) {
                assert!(ids.contains(&id), "{source}: {attr}={id}");
            }
        }
    }
    let types = &parts["[Content_Types].xml"];
    let overrides = attrs(types, "PartName");
    assert_distinct(&overrides, "content types");
    let defaults = attrs(types, "Extension");
    assert_distinct(&defaults, "default content types");
    for part in &overrides {
        assert!(parts.contains_key(part.trim_start_matches('/')), "{part} has a content type but isn't there");
    }
    for name in parts.keys().filter(|n| *n != "[Content_Types].xml") {
        let known = overrides.contains(&format!("/{name}").as_str()) || defaults.contains(&name.rsplit('.').next().unwrap());
        assert!(known, "{name} has no content type");
    }
    let all = |folder: &str, element: &str, attr: &str| -> Vec<&str> {
        let texts = parts.iter().filter(|(name, _)| name.starts_with(folder) && name.ends_with(".xml")).map(|(_, text)| text.as_str());
        let open = format!("<{element} ");
        texts
            .flat_map(|text| text.split(open.as_str()).skip(1))
            .filter_map(|rest| {
                let start = rest.find(&format!("{attr}=\"")).filter(|at| rest.find('>').is_some_and(|end| *at < end))?;
                rest[start..].split('"').nth(1)
            })
            .collect()
    };
    assert_distinct(&all("xl/tables/", "table", "id"), "table ids");
    assert_distinct(&all("xl/slicers/", "slicer", "name"), "slicer names");
    assert_distinct(&all("xl/slicerCaches/", "slicerCacheDefinition", "name"), "slicer cache names");
    for (name, text) in parts.iter().filter(|(name, _)| name.starts_with("xl/drawings/drawing") && name.ends_with(".xml")) {
        let ids: Vec<&str> = text.split("cNvPr id=\"").skip(1).filter_map(|rest| rest.split('"').next()).filter(|id| *id != "0").collect();
        assert_distinct(&ids, name);
    }
    parts
}

/// The chart in `package` as another program writes it: fixed limits on an axis, a column in a
/// colour of its own, and a style part.
fn from_elsewhere(package: &[u8]) -> Vec<u8> {
    let mut parts = parts(package);
    let edit = |data: &mut Vec<u8>, after: &str, add: &str| {
        let text = String::from_utf8(std::mem::take(data)).unwrap();
        assert_eq!(text.matches(after).count(), 1, "{after}: {text}");
        *data = text.replace(after, &format!("{after}{add}")).into_bytes();
    };
    let scaling = r#"<c:axId val="2"/><c:scaling><c:orientation val="minMax"/>"#;
    edit(parts.get_mut("xl/charts/chart1.xml").unwrap(), scaling, r#"<c:max val="77"/><c:min val="5"/>"#);
    let point = r#"<c:dPt><c:idx val="1"/><c:invertIfNegative val="0"/><c:bubble3D val="0"/><c:spPr><a:solidFill><a:srgbClr val="FFC000"/></a:solidFill></c:spPr></c:dPt>"#;
    edit(parts.get_mut("xl/charts/chart1.xml").unwrap(), r#"<c:invertIfNegative val="0"/>"#, point);
    let types = parts.get_mut("[Content_Types].xml").unwrap();
    edit(
        types,
        r#"<Default Extension="xml" ContentType="application/xml"/>"#,
        r#"<Override PartName="/xl/charts/style1.xml" ContentType="application/vnd.ms-office.chartstyle+xml"/>"#,
    );
    parts.insert(STYLE.into(), br#"<cs:chartStyle xmlns:cs="http://schemas.microsoft.com/office/drawing/2012/chartStyle" id="201"/>"#.to_vec());
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.microsoft.com/office/2011/relationships/chartStyle" Target="style1.xml"/></Relationships>"#;
    assert!(parts.insert("xl/charts/_rels/chart1.xml.rels".into(), rels.into()).is_none());
    zipped(parts)
}

pub(crate) fn zipped(parts: BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in parts {
        out.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// The opened file: sheet "Data" with table Sales in A1:B4, a chart of B2:B4, a picture and a
/// slicer, and a second sheet.
fn opened() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Data"}));
    run(&mut s, "range.setValues", json!({"range": "A1", "values": [["Region", "Qty"], ["East", 10], ["West", 20], ["East", 30]]}));
    run(&mut s, "insert.table", json!({"range": "A1:B4", "header": true, "name": "Sales"}));
    run(&mut s, "insert.chart", json!({"range": "B1:B4", "type": "column"}));
    let mut png = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(4, 4).write_to(&mut png, image::ImageFormat::Png).unwrap();
    run(&mut s, "insert.picture", json!({"base64": base64_encode(&png.into_inner()), "at": "F20"}));
    run(&mut s, "insert.slicer", json!({"table": "Sales", "column": "Region", "at": "D1"}));
    run(&mut s, "home.insertSheet", json!({"name": "Second"}));
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    let saved = run(&mut s, "file.saveBytes", json!({"format": "xlsx"}));
    let package = from_elsewhere(&base64_decode(saved["base64"].as_str().unwrap()).unwrap());
    run(&mut s, "file.open", json!({"name": "objects.xlsx", "base64": base64_encode(&package)}));
    s
}

/// Saves the workbook, checks the package and reads it back: the charts that still have the
/// limits and the style part they came with, the pictures and the slicers, and what was told.
fn saved(s: &mut Session) -> ((usize, usize, usize, usize), Json) {
    let saved = run(s, "file.saveBytes", json!({"format": "xlsx"}));
    let package = base64_decode(saved["base64"].as_str().unwrap()).unwrap();
    let parts = consistent(&package);
    let limits = parts.iter().filter(|(name, text)| name.starts_with("xl/charts/chart") && text.contains(r#"<c:max val="77"/>"#)).count();
    let styles = parts.values().map(|text| text.matches("relationships/chartStyle\"").count()).sum();
    let mut back = Session::new();
    let opened = run(&mut back, "file.open", json!({"name": "back.xlsx", "base64": saved["base64"]}));
    assert!(opened["warnings"].as_array().is_none_or(|w| w.is_empty()), "{}", opened["warnings"]);
    let sheets = &back.doc().unwrap().wb.sheets;
    let count = |of: fn(&turaexcel_engine::model::Sheet) -> usize| sheets.iter().map(|sh| of(sh)).sum();
    assert_eq!(count(|sh| sh.charts.len()), limits, "every chart is the one from the file");
    ((limits, styles, count(|sh| sh.images.len()), count(|sh| sh.slicers.len())), saved["warnings"].clone())
}

#[test]
fn a_chart_a_picture_and_a_slicer_share_one_consistent_package() {
    let mut s = opened();
    assert_eq!(saved(&mut s), ((1, 1, 1, 1), Json::Null));
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "My data"}));
    assert_eq!(saved(&mut s), ((1, 1, 1, 1), Json::Null));
    // A second table and slicer, on the other sheet; the copy of the first one's objects.
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "range.setValues", json!({"range": "A1", "values": [["Region", "Beds"], ["North", 1]]}));
    run(&mut s, "insert.table", json!({"range": "A1:B2", "header": true, "name": "Sites"}));
    run(&mut s, "insert.slicer", json!({"table": "Sites", "column": "Region", "at": "D1"}));
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    run(&mut s, "sheet.move", json!({"sheet": 0, "copy": true, "to": 2}));
    assert_eq!(saved(&mut s), ((2, 2, 2, 3), Json::Null));
    run(&mut s, "sheet.rename", json!({"sheet": 2, "name": "Copied"}));
    run(&mut s, "home.insertRows", json!({"rows": "3:3"}));
    assert_eq!(saved(&mut s), ((2, 2, 2, 3), Json::Null));
    // Without the copy all is as before; without the original, the copy's slicer has no table.
    run(&mut s, "home.deleteSheet", json!({"sheet": 2}));
    assert_eq!(saved(&mut s), ((1, 1, 1, 2), Json::Null));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "home.deleteSheet", json!({"sheet": 0}));
    let (kept, told) = saved(&mut s);
    assert_eq!(kept, (1, 1, 1, 1));
    assert!(told.as_array().is_some_and(|w| w.len() == 1) && told[0].as_str().unwrap().contains("slicers"), "{told}");
}

#[test]
fn a_chart_without_its_source_keeps_its_formatting_or_the_save_tells() {
    let mut s = opened();
    let chart = s.doc().unwrap().wb.active().unwrap().charts[0].id;
    run(&mut s, "chart.move", json!({"chart": chart, "sheet": "Second", "at": "D4"}));
    run(&mut s, "home.deleteSheet", json!({"sheet": 0}));
    assert_eq!(saved(&mut s), ((1, 1, 0, 0), Json::Null));
    // A file whose chart names a sheet it hasn't: the chart is written anew.
    let saved = run(&mut opened(), "file.saveBytes", json!({"format": "xlsx"}));
    let mut parts = parts(&base64_decode(saved["base64"].as_str().unwrap()).unwrap());
    let xml = parts.get_mut("xl/charts/chart1.xml").unwrap();
    *xml = String::from_utf8(std::mem::take(xml)).unwrap().replace("<c:f>Data!", "<c:f>Gone!").into_bytes();
    let mut s = Session::new();
    run(&mut s, "file.open", json!({"name": "gone.xlsx", "base64": base64_encode(&zipped(parts))}));
    let told = run(&mut s, "file.saveBytes", json!({"format": "xlsx"}))["warnings"].clone();
    assert!(told.as_array().is_some_and(|w| w.len() == 1) && told[0].as_str().unwrap().contains("formatting"), "{told}");
}

/// Four kinds of loss in one save: each is told, once, and an agreement covers all of them.
#[test]
fn a_save_tells_every_kind_of_loss_once() {
    let mut s = opened();
    run(&mut s, "range.setValues", json!({"range": "H1", "values": [[null, "=K1*2"], [1], [2]]}));
    run(&mut s, "data.dataTable", json!({"range": "H1:I3", "columnInput": "K1"}));
    run(&mut s, "formulas.calculationOptions", json!({"mode": "manual"}));
    let chart = s.doc().unwrap().wb.active().unwrap().charts[0].id;
    run(&mut s, "chart.changeType", json!({"chart": chart, "type": "line"}));
    run(&mut s, "pageLayout.pageSetup", json!({"excluded": true}));
    run(&mut s, "table.convertToRange", json!({"table": "Sales"}));
    run(&mut s, "cell.set", json!({"cell": "K1", "input": "5"}));
    let told = run(&mut s, "file.saveBytes", json!({"format": "xlsx"}))["warnings"].clone();
    let told: Vec<&str> = told.as_array().unwrap().iter().map(|w| w.as_str().unwrap()).collect();
    assert_eq!(told.len(), 4, "{told:#?}");
    for (kind, place) in [("data table", "H1:I3"), ("charts", "Data"), ("whole-workbook printing", "Data"), ("slicers", "Region")] {
        assert_eq!(told.iter().filter(|w| w.contains(kind) && w.contains(place)).count(), 1, "{kind}: {told:#?}");
    }
}
