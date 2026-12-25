//! Links on drawn objects (`a:hlinkClick` in an object's `xdr:cNvPr`). The target is untrusted
//! text: it is kept as the file has it, and nothing here resolves, opens or fetches it.

use std::collections::HashMap;
use std::sync::Arc;

use turaexcel_model::{LostLink, ObjectLink, PreservedRel, Sheet};

use crate::passthrough::{is_kind, raw_rels};
use crate::read::Ctx;
use crate::write::Rels;
use crate::xml::El;

/// Most bytes of targets and screen tips kept for one drawing: objects can share one relation, so
/// their links can take far more room than the file.
const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Longest object name a message repeats, in characters.
const MAX_NAME: usize = 60;
/// Most objects the message on opening names.
const MAX_NAMED: usize = 10;

// ---------------------------------------------------------------- reading

/// Reads the links of one drawing part.
pub(super) struct LinksIn<'a> {
    part: &'a str,
    /// The part's relations by id, once a link needs them.
    rels: Option<HashMap<String, PreservedRel>>,
    bytes: usize,
}

/// The links found on an object.
pub(super) struct Found {
    /// The one TuraExcel keeps.
    pub link: Option<ObjectLink>,
    pub name: String,
    /// The object has a link that can't be read.
    unreadable: bool,
    /// Links TuraExcel has no place for: on the object's text, and for pointing at the object. They
    /// can only be kept with the look of the object.
    text: bool,
    hover: bool,
}

/// The properties every kind of object has (`xdr:cNvPr`).
pub(super) fn properties(obj: &El) -> Option<&El> {
    obj.children.iter().find_map(|c| c.child("cNvPr"))
}

fn has_link(e: &El) -> bool {
    matches!(e.name.as_str(), "hlinkClick" | "hlinkHover" | "hlinkMouseOver") || e.children.iter().any(has_link)
}

pub(super) fn name_of(properties: Option<&El>) -> String {
    let name = properties.and_then(|p| p.attr("name")).unwrap_or("").trim();
    if name.is_empty() { "an object".into() } else { format!("\"{}\"", name.chars().take(MAX_NAME).collect::<String>()) }
}

impl<'a> LinksIn<'a> {
    pub fn new(part: &'a str) -> LinksIn<'a> {
        LinksIn { part, rels: None, bytes: 0 }
    }

    /// The links of `obj`. `whole` is the anchor's object: `obj` itself, or the
    /// `mc:AlternateContent` it is one form of.
    pub fn of(&mut self, cx: &mut Ctx<'_>, obj: &El, whole: &El) -> Found {
        let own = properties(obj);
        let click = own.and_then(|p| p.child("hlinkClick")).or_else(|| {
            let forms = whole.children.iter().filter(|_| whole.name == "AlternateContent").flat_map(|branch| &branch.children);
            forms.filter_map(properties).find_map(|p| p.child("hlinkClick"))
        });
        let link = click.and_then(|e| self.link(cx, e));
        Found {
            unreadable: click.is_some() && link.is_none(),
            link,
            name: name_of(own),
            text: obj.children.iter().filter(|c| c.child("cNvPr").is_none()).any(has_link),
            hover: own.is_some_and(|p| p.child("hlinkHover").is_some()),
        }
    }

    fn link(&mut self, cx: &mut Ctx<'_>, e: &El) -> Option<ObjectLink> {
        let part = self.part;
        let rels = self.rels.get_or_insert_with(|| {
            let mut by_id = HashMap::new();
            for r in raw_rels(cx, part).unwrap_or_default() {
                by_id.entry(r.id.clone()).or_insert(r);
            }
            by_id
        });
        let rel = rels.get(e.attr("id")?).filter(|r| is_kind(r, &["hyperlink"]))?;
        // A target inside the package that isn't a place in the workbook is one of the source's
        // parts, which a save names anew.
        if rel.target.is_empty() || !(rel.external || rel.target.starts_with('#')) {
            return None;
        }
        let tooltip = e.attr("tooltip").filter(|t| !t.is_empty());
        let bytes = self.bytes.saturating_add(rel.target.len()).saturating_add(tooltip.map_or(0, str::len));
        if bytes > MAX_BYTES {
            return None;
        }
        self.bytes = bytes;
        Some(ObjectLink { target: rel.target.clone(), external: rel.external, tooltip: tooltip.map(str::to_string) })
    }
}

impl Found {
    /// Notes the links that are lost, the object having been read as the one with `id` or not.
    /// `look`: its XML is there to keep, so [`crate::passthrough`] says what becomes of those in it.
    pub fn settle(self, cx: &mut Ctx<'_>, id: Option<u32>, look: bool) {
        let name = &self.name;
        let beside = id.is_some() && !look;
        let lost = [
            (self.unreadable || (id.is_none() && (self.link.is_some() || self.text || self.hover)), name.clone()),
            (beside && self.text, format!("the text of {name}")),
            (beside && self.hover, format!("{name} (for pointing at it)")),
        ];
        cx.lost_links.extend(lost.into_iter().filter(|(lost, _)| *lost).map(|(_, at)| LostLink { object: id, at }));
    }
}

/// Notes the links in part of a drawing that holds no object TuraExcel can read.
pub(super) fn unread(cx: &mut Ctx<'_>, e: &El) {
    fn first(e: &El) -> Option<&El> {
        if e.name == "cNvPr" { Some(e) } else { e.children.iter().find_map(first) }
    }
    if has_link(e) {
        cx.lost_links.push(LostLink { object: None, at: name_of(first(e)) });
    }
}

/// Tells about the links of the sheet's drawn objects that a save loses, and notes them.
pub(crate) fn note(cx: &mut Ctx<'_>, sheet: &mut Sheet) {
    let lost = std::mem::take(&mut cx.lost_links);
    if lost.is_empty() {
        return;
    }
    let mut named = lost.iter().take(MAX_NAMED).map(|l| l.at.as_str()).collect::<Vec<_>>().join(", ");
    if lost.len() > MAX_NAMED {
        named.push_str(&format!(" (and {} more)", lost.len() - MAX_NAMED));
    }
    cx.warn(format!("sheet \"{}\": the links on these drawn objects can't be kept on save: {named}", sheet.name));
    let mut p = sheet.preserved.as_deref().cloned().unwrap_or_default();
    p.lost_links = lost;
    sheet.preserved = Some(Arc::new(p));
}

// ---------------------------------------------------------------- writing

/// Puts `link` on the written `object`, in each of its forms, and adds its relation.
pub(super) fn write(object: &mut craft_xml::El, link: &ObjectLink, rels: &mut Rels) {
    write_as(object, link, rels, &|_| {});
}

/// [`write`] for an object that has other names than TuraExcel's: `name` declares those of the
/// new element.
pub(super) fn write_as(object: &mut craft_xml::El, link: &ObjectLink, rels: &mut Rels, name: &dyn Fn(&mut craft_xml::El)) {
    if link.target.is_empty() {
        return;
    }
    // Only a place in the workbook may be internal: any other target would name a part that
    // isn't there.
    let external = link.external || !link.target.starts_with('#');
    let id = if external { rels.add_external("hyperlink", &link.target) } else { rels.add("hyperlink", &link.target) };
    let mut click = craft_xml::El::new("a:hlinkClick").with_attr("r:id", &id);
    if let Some(tip) = &link.tooltip {
        click.set_attr("tooltip", tip);
    }
    name(&mut click);
    put(object, &click);
}

fn put(e: &mut craft_xml::El, click: &craft_xml::El) {
    // The box other programs show in place of a newer chart has the id 0: it stands for no object.
    if e.local() == "cNvPr" && e.attr("id") != Some("0") {
        e.children.insert(0, craft_xml::Node::El(click.clone()));
        return;
    }
    e.elements_mut().for_each(|c| put(c, click));
}
