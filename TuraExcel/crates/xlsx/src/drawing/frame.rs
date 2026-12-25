//! What a drawing says of a chart or slicer beside the chart or slicer itself: the properties and
//! locks of its `xdr:graphicFrame`, and how it goes with the sheet. All of it is the file's word,
//! which nothing here follows: a macro is only a name.

use craft_xml::El;
use turaexcel_model::{FileFrame, Frame, FrameExt};

use super::look::{declare, declared, each, each_relation, parse};
use crate::chart::kept::kid;
use crate::passthrough::undeclared;

/// Most bytes of one extension that are kept, and of all in a workbook.
const MAX_EXT: usize = 64 * 1024;
const MAX_EXTS: usize = 8 * 1024 * 1024;

const FRAME: &[&str] = &["macro", "fPublished"];
const LOCKS: &[&str] = &["noGrp", "noDrilldown", "noSelect", "noChangeAspect", "noMove", "noResize"];
const CLIENT: &[&str] = &["fLocksWithSheet", "fPrintsWithSheet"];

type Names = Vec<(String, String)>;

/// Reads the frames of a workbook's drawings.
#[derive(Default)]
pub struct FramesIn {
    /// The bytes of extensions kept so far.
    bytes: usize,
}

/// The attributes of `e` that are in `names`.
fn attrs(e: Option<&El>, names: &[&str]) -> Names {
    let has = |n: &&str| Some((n.to_string(), e?.attr(n)?.to_string()));
    names.iter().filter_map(has).collect()
}

fn set(e: &mut El, attrs: &Names, names: &[&str]) {
    for (k, v) in attrs.iter().filter(|(k, _)| names.contains(&k.as_str())) {
        e.set_attr(k, v);
    }
}

/// The frame in `object`: itself, or in the first of its forms that has one.
fn frame_of(object: &El, names: Names) -> Option<(&El, Names)> {
    let names = declared(object, names);
    match object.local() {
        "graphicFrame" => Some((object, names)),
        "AlternateContent" | "Choice" | "Fallback" => object.elements().find_map(|c| frame_of(c, names.clone())),
        _ => None,
    }
}

/// Whether a link is no more than a target and a tip, which is what the model has of it.
fn plain_link(link: &El) -> bool {
    let known = |k: &str| k == "tooltip" || k == "xmlns" || k.starts_with("xmlns:") || k.ends_with(":id");
    link.elements().next().is_none() && link.attrs.iter().all(|(k, v)| known(k) || v.is_empty())
}

impl FramesIn {
    /// What the anchor's `object` says with the attributes `client` of its `xdr:clientData`, and
    /// whether all of that can be kept.
    pub(super) fn read(&mut self, object: &El, client: &[(String, String)]) -> (FileFrame, bool) {
        let Some((frame, names)) = frame_of(object, vec![]) else { return (FileFrame::default(), true) };
        let properties = kid(frame, "nvGraphicFramePr");
        let part = |name: &str| properties.and_then(|p| kid(p, name));
        let names = properties.map_or_else(|| names.clone(), |p| declared(p, names.clone()));
        let (own, locking) = (part("cNvPr"), part("cNvGraphicFramePr"));
        let locks = locking.and_then(|l| kid(l, "graphicFrameLocks"));
        let text = |name: &str| own.and_then(|o| o.attr(name)).unwrap_or_default().to_string();
        let mut whole = locks.is_none_or(|l| kid(l, "extLst").is_none()) && own.and_then(|o| kid(o, "hlinkClick")).is_none_or(plain_link);
        let ext = self.extensions(own, &names, &mut whole);
        let lock_ext = self.extensions(locking, &names, &mut whole);
        let frame = Frame {
            name: text("name"),
            descr: text("descr"),
            title: text("title"),
            hidden: matches!(text("hidden").trim(), "1" | "true"),
            attrs: attrs(Some(frame), FRAME),
            locks: attrs(locks, LOCKS),
            client: client.iter().filter(|(k, _)| CLIENT.contains(&k.as_str())).cloned().collect(),
            ext,
            lock_ext,
        };
        (frame.into(), whole)
    }

    fn extensions(&mut self, e: Option<&El>, names: &Names, whole: &mut bool) -> Vec<FrameExt> {
        let Some((e, list)) = e.and_then(|e| Some((e, kid(e, "extLst")?))) else { return vec![] };
        let names = declared(list, declared(e, names.clone()));
        let mut kept = vec![];
        for ext in list.elements().filter(|c| c.local() == "ext") {
            let names = declared(ext, names.clone());
            let Some(xml) = extension(ext, &names).filter(|xml| self.bytes.saturating_add(xml.len()) <= MAX_EXTS) else {
                *whole = false;
                continue;
            };
            self.bytes = self.bytes.saturating_add(xml.len());
            kept.push(FrameExt { uri: ext.attr("uri").unwrap_or_default().to_string(), xml });
        }
        kept
    }
}

/// The XML of what is in an extension, with the names it uses. `None` for more than one element,
/// one that refers to other parts, or too much.
fn extension(ext: &El, names: &Names) -> Option<String> {
    let mut inside = ext.elements();
    let mut e = inside.next()?.clone();
    if inside.next().is_some() {
        return None;
    }
    let mut used = std::collections::HashSet::new();
    each(&mut e, &mut |e| {
        let prefix = |name: &str| name.split_once(':').map(|(p, _)| p.to_string());
        used.insert(prefix(&e.name).map_or_else(|| "xmlns".to_string(), |p| format!("xmlns:{p}")));
        used.extend(e.attrs.iter().filter_map(|(k, _)| prefix(k)).map(|p| format!("xmlns:{p}")));
    });
    declare(&mut e, &names.iter().filter(|(k, _)| used.contains(k)).cloned().collect());
    let xml = e.to_xml();
    (xml.len() <= MAX_EXT && stands_alone(&mut e)).then_some(xml)
}

/// Whether `e` refers to no other part, declares the names it uses, and has none of a Strict file,
/// which the drawing hasn't.
fn stands_alone(e: &mut El) -> bool {
    let mut alone = undeclared(&e.to_xml(), &[]).is_empty();
    each_relation(e, &mut |_| alone = false);
    each(e, &mut |e| alone &= !e.ns_decls().any(|(_, ns)| ns.starts_with("http://purl.oclc.org/ooxml/")));
    alone
}

fn add_extensions(e: &mut El, list: &[FrameExt]) {
    let one = |ext: &FrameExt| {
        let inside = parse(&ext.xml).filter(|_| ext.xml.len() <= MAX_EXT).and_then(|mut e| stands_alone(&mut e).then_some(e))?;
        Some(El::new("a:ext").with_attr("uri", &ext.uri).with_child(inside))
    };
    let list: Vec<El> = list.iter().filter_map(one).collect();
    if !list.is_empty() {
        e.push(list.into_iter().fold(El::new("a:extLst"), El::with_child));
    }
}

/// Puts what the file said on the `anchor` written for a chart or slicer, with another `name` if
/// there is one.
pub(super) fn write(anchor: &mut craft_xlsx::Anchor, file: &FileFrame, name: Option<&str>) {
    let Some(frame) = file.get() else { return };
    each(&mut anchor.object, &mut |e| match e.local() {
        "graphicFrame" => set(e, &frame.attrs, FRAME),
        // The box other programs show in place of a newer chart has the id 0.
        "cNvPr" if e.attr("id") != Some("0") => {
            if let Some(name) = name {
                e.set_attr("name", name);
            }
            for (k, v) in [("descr", frame.descr.as_str()), ("title", &frame.title), ("hidden", if frame.hidden { "1" } else { "" })] {
                if !v.is_empty() {
                    e.set_attr(k, v);
                }
            }
            add_extensions(e, &frame.ext);
        }
        "cNvGraphicFramePr" => {
            if !frame.locks.is_empty() {
                let mut locks = El::new("a:graphicFrameLocks");
                set(&mut locks, &frame.locks, LOCKS);
                e.push(locks);
            }
            add_extensions(e, &frame.lock_ext);
        }
        _ => {}
    });
    anchor.client_data = client_data(&frame.client);
}

/// The `xdr:clientData` of an anchor with `attrs`, if it has any.
pub(super) fn client_data(attrs: &Names) -> Option<El> {
    (!attrs.is_empty()).then(|| El { attrs: attrs.clone(), ..El::new("xdr:clientData") })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A workbook in TuraExcel's own format could say anything of a frame.
    #[test]
    fn only_what_a_frame_can_have_is_written() {
        let pair = |k: &str, v: &str| (k.to_string(), v.to_string());
        let relation = r#"<t:t xmlns:t="urn:t" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId5"/>"#;
        let ext = [relation, "</a:ext>", "", r#"<t:strict xmlns:t="http://purl.oclc.org/ooxml/drawingml/main"/>"#, r#"<t:good xmlns:t="urn:t"/>"#]
            .map(|xml| FrameExt { uri: "\"<".into(), xml: xml.into() });
        let file: FileFrame = Frame {
            descr: "\"/><x>".into(),
            attrs: vec![pair("macro", "a\"b"), pair("x y", "1")],
            locks: vec![pair("noMove", "1"), pair("other", "1")],
            ext: ext.to_vec(),
            ..Default::default()
        }
        .into();
        let spot = craft_xlsx::Placement::Absolute { x: 0, y: 0, cx: 9525, cy: 9525 };
        let mut anchor = craft_xlsx::Anchor::chart(spot, 2, "Name", "rId1");
        write(&mut anchor, &file, None);
        let object = parse(&anchor.object.to_xml()).unwrap();
        let (read, whole) = FramesIn::default().read(&object, &[]);
        let read = read.get().unwrap();
        assert!(whole);
        assert_eq!((read.name.as_str(), read.descr.as_str()), ("Name", "\"/><x>"));
        assert_eq!((&read.attrs, &read.locks), (&vec![pair("macro", "a\"b")], &vec![pair("noMove", "1")]));
        assert_eq!(read.ext.iter().map(|e| e.uri.as_str()).collect::<Vec<_>>(), ["\"<"]);
        assert!(read.ext[0].xml.contains("good") && !anchor.object.to_xml().contains("rId5"));
    }
}
