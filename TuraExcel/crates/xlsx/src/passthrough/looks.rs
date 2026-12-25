//! The original XML of shapes and pictures, with the parts it refers to (the picture that fills a
//! shape, a drawing in ink…). It goes with the object, not with the sheet: copies have it too.

use std::collections::HashMap;
use std::sync::Arc;

use craft_xml::El;
use turaexcel_model::{FileLook, Look, LookPart, LookRead, LookSource, LostLink, PreservedRel, Sheet, TextCell};

use super::read::{KeptReader, raw_rels};
use super::{Ctx, MAX_FRAGMENT, in_place, is_kind, normalize};
use crate::drawing::{LookIn, cell_from_file, cut_links, each_relation};

/// Most objects the message on opening names.
const MAX_NAMED: usize = 10;

/// What an object's XML refers to.
type Needs = (String, Vec<PreservedRel>, Vec<LookPart>);

impl KeptReader {
    /// Keeps the look of the shapes and pictures read from the drawing of `sheet` (`Ctx::looks`).
    pub fn looks(&mut self, cx: &mut Ctx<'_>, sheet: &mut Sheet) {
        let read = std::mem::take(&mut cx.looks);
        if read.items.is_empty() && read.dropped.is_empty() && read.lost.is_empty() {
            return;
        }
        let mut rels: HashMap<String, PreservedRel> = HashMap::new();
        for r in raw_rels(cx, &read.part).unwrap_or_default() {
            rels.entry(r.id.clone()).or_insert(r);
        }
        let shapes: HashMap<u32, usize> = sheet.shapes.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
        let images: HashMap<u32, usize> = sheet.images.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
        let mut lost = read.lost;
        for mut item in read.items {
            let shape = shapes.get(&item.id).and_then(|i| sheet.shapes.get_mut(*i));
            let image = images.get(&item.id).and_then(|i| sheet.images.get_mut(*i));
            let (read, text, file): (LookRead, String, &mut FileLook) = match (shape, image) {
                (Some(s), _) => (LookRead::of_shape(s), s.text.clone(), &mut s.file),
                (None, Some(i)) => (LookRead::of_image(i), String::new(), &mut i.file),
                (None, None) => continue,
            };
            let original = item.original.take();
            let client = original.as_ref().map(|o| o.client.clone()).unwrap_or_default();
            let choice = original.as_ref().and_then(|o| o.choice.clone());
            let kept = original.and_then(|o| self.look(cx, &rels, &item, o.object));
            let whole = kept.is_some();
            if !whole || item.more {
                lost.push(LostLink { object: Some(item.id), at: item.at.clone() });
            }
            let (xml, rels, parts) = kept.unwrap_or_default();
            // A cell of another workbook can't be followed: the text stays as it is.
            let formula = item.cell.filter(|t| whole && !t.trim().is_empty()).map(|t| cell_from_file(t.trim())).filter(|f| !f.contains('['));
            let (name, title, descr) = (item.name, item.title, item.descr);
            let source = LookSource {
                xml,
                name,
                title,
                descr,
                hidden: item.hidden,
                client,
                choice,
                rels,
                picture: item.picture.filter(|_| whole),
                parts,
                read,
            };
            let cell = formula.map(|formula| TextCell { formula, seen: None, text });
            *file = Look { source: Arc::new(source), cell, colors: item.colors }.into();
        }
        if !lost.is_empty() {
            let mut named = lost.iter().take(MAX_NAMED).map(|l| l.at.as_str()).collect::<Vec<_>>().join(", ");
            if lost.len() > MAX_NAMED {
                named.push_str(&format!(" (and {} more)", lost.len() - MAX_NAMED));
            }
            cx.warn(format!("sheet \"{}\": parts of the look of these drawn objects can't be kept on save: {named}", sheet.name));
        }
        if !lost.is_empty() || !read.dropped.is_empty() {
            let mut p = sheet.preserved.as_deref().cloned().unwrap_or_default();
            p.lost_looks = lost;
            p.lost.extend(read.dropped);
            sheet.preserved = Some(Arc::new(p));
        }
    }

    /// The XML of an object with what it refers to, all or nothing. Links that lead nowhere in a
    /// saved file are taken out of it, and noted.
    fn look(&mut self, cx: &mut Ctx<'_>, rels: &HashMap<String, PreservedRel>, item: &LookIn, mut object: El) -> Option<Needs> {
        let useless = |id: &str| {
            !self.keeps() || rels.get(id).is_none_or(|r| !is_kind(r, &["hyperlink"]) || r.target.is_empty() || !(r.external || in_place(r)))
        };
        let before = links_beside(&object, item);
        // The object's own link was noted if it couldn't be read.
        cut_links(&mut object, &useless);
        let after = links_beside(&object, item);
        let needs = self.needs(cx, rels, item, object);
        let lost = before.into_iter().zip(after).filter(|((was, _), (is, _))| was > is || (needs.is_none() && *was > 0));
        cx.lost_links.extend(lost.map(|((_, at), _)| LostLink { object: Some(item.id), at }));
        needs
    }

    fn needs(&mut self, cx: &mut Ctx<'_>, rels: &HashMap<String, PreservedRel>, item: &LookIn, mut object: El) -> Option<Needs> {
        if !self.keeps() {
            return None;
        }
        let mut ids: Vec<String> = vec![];
        each_relation(&mut object, &mut |id| {
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        });
        let xml = object.to_xml();
        if xml.len() > MAX_FRAGMENT || ids.len() > MAX_RELATIONS {
            return None;
        }
        self.budget = self.budget.checked_sub(xml.len())?;
        let (mut kept, mut parts) = (vec![], vec![]);
        for id in ids.iter().filter(|id| item.picture.as_ref() != Some(id)) {
            let rel = rels.get(id)?;
            if !rel.external && !in_place(rel) {
                parts.push(self.leaf(cx, rel)?);
            }
            kept.push(rel.clone());
        }
        Some((xml, kept, parts))
    }

    /// The part `rel` leads to, if it needs no others.
    pub(super) fn leaf(&mut self, cx: &mut Ctx<'_>, rel: &PreservedRel) -> Option<LookPart> {
        let key = normalize(&rel.target);
        if let Some(part) = self.leaves.get(&key) {
            return part.clone();
        }
        let part = match self.closure(cx, rel, &Default::default(), &[]).ok().map(|mut parts| (parts.pop(), parts.is_empty())) {
            Some((Some(p), true)) if p.rels.is_empty() => {
                Some(LookPart { name: p.name, content_type: p.content_type, data: Arc::new(p.data.to_vec()) })
            }
            _ => None,
        };
        self.leaves.insert(key, part.clone());
        part
    }
}

/// Most relationships one object can have.
const MAX_RELATIONS: usize = 256;

/// How many links of an object doesn't show: on its text, and for pointing at it.
fn links_beside(object: &El, item: &LookIn) -> [(usize, String); 2] {
    let (mut text, mut hover) = (0, 0);
    fn visit(e: &El, own: bool, text: &mut usize, hover: &mut usize) {
        for c in e.elements() {
            match c.local() {
                "hlinkClick" if !own => *text += 1,
                "hlinkHover" if own => *hover += 1,
                "hlinkHover" | "hlinkMouseOver" => *text += 1,
                name => visit(c, name == "cNvPr", text, hover),
            }
        }
    }
    visit(object, false, &mut text, &mut hover);
    [(text, format!("the text of {}", item.at)), (hover, format!("{} (for pointing at it)", item.at))]
}
