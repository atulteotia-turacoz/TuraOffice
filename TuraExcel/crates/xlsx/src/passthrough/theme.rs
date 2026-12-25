//! The theme part, kept as its file has it together with its pictures.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use turaexcel_model::{PreservedRel, Theme, ThemeSource, Workbook};

use super::read::{KeptReader, raw_rels};
use super::write::{NameMap, part_rels_xml};
use super::{Ctx, in_place, normalize, rels_part_name};
use crate::theme::kept;
use crate::write::Out;

const PART: &str = "xl/theme/theme1.xml";
const CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.theme+xml";

/// Most relationships a theme can have.
const MAX_RELATIONS: usize = 256;

/// The theme part of the workbook being read.
pub struct ThemeIn {
    pub part: String,
    pub bytes: Vec<u8>,
    /// It fills objects with pictures.
    pub pictures: bool,
    /// It has something that TuraExcel doesn't write itself.
    pub more: bool,
}

/// Whether `r` leads to no part of the file.
pub(crate) fn leads_outside(r: &PreservedRel) -> bool {
    r.external || in_place(r)
}

/// What a part's name is compared by.
pub(crate) fn part_key(name: &str) -> String {
    normalize(name)
}

impl KeptReader {
    /// Keeps the theme part of `wb`. Tells about, and notes, what can't be kept of it.
    pub fn theme(&mut self, cx: &mut Ctx<'_>, wb: &mut Workbook) {
        let Some(read) = cx.theme.take() else { return };
        let kept = self.theme_source(cx, &read);
        let lost = match &kept {
            Some((_, whole)) => (!whole).then_some("the pictures that the theme fills objects with"),
            None if read.more => Some("parts of the theme"),
            None => read.pictures.then_some("the pictures that the theme fills objects with"),
        };
        if let Some((source, _)) = kept {
            // A plain fill can stand for a picture now.
            wb.theme.formats = kept::used(&source.xml).and_then(|t| t.formats);
            wb.theme.file = source.into();
        }
        if let Some(what) = lost {
            cx.warn(format!("{what} can't be kept on save"));
            let mut p = wb.preserved.as_deref().cloned().unwrap_or_default();
            p.lost.push(what.to_string());
            wb.preserved = Some(Arc::new(p));
        }
    }

    /// The theme part with what it refers to, and whether that is all of it: a picture that can't
    /// be kept gives way to a plain fill.
    fn theme_source(&mut self, cx: &mut Ctx<'_>, read: &ThemeIn) -> Option<(ThemeSource, bool)> {
        if !self.keeps() {
            return None;
        }
        let xml = kept::sound(&read.bytes)?;
        let ids = kept::relations(xml);
        if ids.len() > MAX_RELATIONS {
            return None;
        }
        self.budget = self.budget.checked_sub(xml.len())?;
        let mut all: HashMap<String, PreservedRel> = HashMap::new();
        if !ids.is_empty() {
            for r in raw_rels(cx, &read.part).unwrap_or_default() {
                all.entry(r.id.clone()).or_insert(r);
            }
        }
        let (mut rels, mut parts, mut gone) = (vec![], vec![], BTreeSet::new());
        for id in ids {
            let part = match all.remove(&id) {
                Some(r) if leads_outside(&r) => Some((r, None)),
                Some(r) => self.leaf(cx, &r).map(|p| (r, Some(p))),
                None => None,
            };
            match part {
                Some((rel, part)) => {
                    rels.push(rel);
                    parts.extend(part);
                }
                None => {
                    gone.insert(id);
                }
            }
        }
        if gone.is_empty() {
            return Some((ThemeSource { xml: xml.to_string(), rels, parts }, true));
        }
        let xml = kept::without_pictures(xml, &gone)?;
        let needed = kept::relations(&xml);
        if !needed.is_disjoint(&gone) {
            return None;
        }
        rels.retain(|r| needed.contains(&r.id));
        parts.retain(|p| rels.iter().any(|r| normalize(&r.target) == normalize(&p.name)));
        Some((ThemeSource { xml, rels, parts }, false))
    }
}

/// Writes the theme part with its pictures.
pub fn write_theme_part(out: &mut Out, theme: &Theme) {
    let (xml, source) = crate::theme::stored(theme);
    out.part(PART, Some(CONTENT_TYPE), xml.into_bytes());
    let Some(source) = source.filter(|s| !s.rels.is_empty()) else { return };
    let names: NameMap = source.parts.iter().map(|p| (normalize(&p.name), out.leaf_part(p))).collect();
    out.part(&rels_part_name(PART), None, part_rels_xml(&source.rels, &names).into_bytes());
}
