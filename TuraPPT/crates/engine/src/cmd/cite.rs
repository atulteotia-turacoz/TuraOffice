//! Citations with Zotero or an EndNote library (`crate::cite`, `docs/citations.md`): pick the
//! provider, import references, search, insert a citation into the text being edited, choose the
//! style, refresh, make the bibliography slide, unlink.

use serde_json::{Value, json};
use turappt_model::ShapeId;
use turappt_reflib::Record;
use turappt_reflib::import::{self, Format};
use turappt_reflib::style::{self, Kind};

use super::{CommandSpec, always, bad, cmd, has_doc, has_text, str_param};
use crate::cite::{self, Citation, DeckData};
use crate::{EngineError, Result, Session, Target};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            noundo "cite.provider",
            "Citation Provider",
            ["Insert", "Citations"],
            None,
            "{value?: zotero|endnote} → {value, providers} (kept in the preferences; without `value` it reports the current one)",
            always,
            provider
        ),
        cmd!(
            query "cite.styles",
            "Citation Styles",
            [],
            None,
            "{} → {current, styles: [{name, kind: numbered|superscript|authorDate}]}",
            always,
            styles
        ),
        cmd!(
            "cite.style",
            "Citation Style",
            ["Insert", "Citations"],
            None,
            "{style: name (cite.styles)} → {style, citations, references, missing, bibliography} (the deck's style; every citation and the bibliography are redone)",
            has_doc,
            set_style
        ),
        cmd!(
            noundo "cite.import",
            "Import References",
            ["Insert", "Citations"],
            None,
            "{path, format?: auto|xml|ris|nbib|bib} | {data: text, format?} → {added, skipped, format, total} (EndNote XML, RIS, PubMed/MEDLINE or BibTeX into your EndNote library; the same work already there is skipped)",
            always,
            import_refs
        ),
        cmd!(
            query "cite.library",
            "Reference Library",
            [],
            None,
            "{query?: words (author: year: title: journal: keyword: narrow a word), limit?} → {total, records: [record]} (your EndNote library)",
            always,
            library
        ),
        cmd!(
            noundo "cite.libraryRemove",
            "Remove References",
            [],
            None,
            "{recs: [record number]} → {removed}",
            always,
            library_remove
        ),
        cmd!(
            query "cite.zoteroStatus",
            "Zotero Status",
            [],
            None,
            "{} → {running, reason?: notRunning|apiOff|unavailable|protocol, message?} (whether Zotero runs and its local API answers)",
            always,
            zotero_status
        ),
        cmd!(
            query "cite.zoteroSearch",
            "Search Zotero",
            [],
            None,
            "{query} → {records: [record]} (Zotero's local library on this computer, at most 50; pass a record or its zoteroKey to cite.insert)",
            always,
            zotero_search
        ),
        cmd!(
            "cite.insert",
            "Insert Citation",
            ["Insert", "Citations"],
            None,
            "{recs: [record number] (your EndNote library), pages?} | {records: [record] (e.g. from cite.zoteroSearch), pages?} | {zoteroKeys: [key], pages?} → {id, text, citations, references, missing, bibliography} (at the caret of the text being edited, replacing selected text; one undo step; every citation is renumbered)",
            has_text,
            insert
        ),
        cmd!(
            "cite.refresh",
            "Refresh Citations",
            ["Insert", "Citations"],
            None,
            "{} → {citations, references, missing: [{slide, shape, text, recs}], bibliography} (renumbers by first appearance and redoes every citation and the bibliography; citations whose text was edited away are dropped and listed in missing)",
            has_doc,
            refresh
        ),
        cmd!(
            "cite.bibliography",
            "Bibliography",
            ["Insert", "Citations"],
            None,
            "{title?} → {slide, created, citations, references, missing, bibliography} (adds a References slide at the end, or updates it, from the citations in the deck; selects it)",
            has_doc,
            bibliography
        ),
        cmd!(
            query "cite.list",
            "Citations",
            [],
            None,
            "{} → {style, citations: [{slide, shape, id, text, recs, references, found, para?, start?, end?, pages?}], records: [record]}",
            has_doc,
            list
        ),
        cmd!(
            "cite.unlink",
            "Unlink Citations",
            ["Insert", "Citations"],
            None,
            "{} → {unlinked} (the citations become plain text; the deck's reference data is removed)",
            has_doc,
            unlink
        ),
    ]
}

fn provider(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(v) = p.get("value").filter(|v| !v.is_null()) {
        let v = v.as_str().map(str::trim).unwrap_or_default();
        if !cite::PROVIDERS.contains(&v) {
            return Err(bad("cite.provider", "`value` is zotero or endnote"));
        }
        s.prefs.citation_provider = v.to_string();
    }
    Ok(json!({"value": current_provider(s), "providers": cite::PROVIDERS}))
}

/// The provider in the preferences (Zotero when it holds anything else).
pub fn current_provider(s: &Session) -> &'static str {
    cite::PROVIDERS.into_iter().find(|p| *p == s.prefs.citation_provider).unwrap_or(cite::PROVIDERS[0])
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Numbered { .. } => "numbered",
        Kind::Superscript => "superscript",
        Kind::AuthorDate => "authorDate",
    }
}

fn styles(s: &mut Session, _p: &Value) -> Result<Value> {
    let current = s.active().map_or_else(|| style::default_style().name, |st| cite::deck_data(&st.doc).style().name);
    let list: Vec<Value> = style::STYLES.iter().map(|st| json!({"name": st.name, "kind": kind_name(st.kind)})).collect();
    Ok(json!({"current": current, "styles": list}))
}

/// Runs [`cite::refresh`] on the active deck as one edit and keeps the caret where it was in the text.
fn do_refresh(s: &mut Session) -> Result<cite::Report> {
    s.edit(|doc, sel| {
        let (report, fixes) = cite::refresh(doc);
        if sel.target == Target::Slides
            && let Some(t) = sel.text.as_mut()
            && !t.notes
        {
            let body = doc.slides.get(sel.slide).and_then(|sl| sl.shape(t.shape)).and_then(|sh| body_of_sel(sh, t.cell));
            let shift = |pos: (usize, usize)| {
                let d: isize = fixes
                    .iter()
                    .filter(|f| f.slide == sel.slide && f.shape == t.shape && Some(f.body) == body && f.para == pos.0 && f.at <= pos.1)
                    .map(|f| f.delta)
                    .sum();
                (pos.0, pos.1.saturating_add_signed(d))
            };
            t.caret = shift(t.caret);
            t.anchor = shift(t.anchor);
        }
        Ok(report)
    })
}

/// The text body index (as `cite` counts them) of the shape's own text or a table cell.
fn body_of_sel(sh: &turappt_model::Shape, cell: Option<(usize, usize)>) -> Option<usize> {
    cite::body_index(sh, cell)
}

fn set_style(s: &mut Session, p: &Value) -> Result<Value> {
    let name = str_param(p, "style").ok_or_else(|| bad("cite.style", "missing `style`"))?;
    let st = style::STYLES
        .iter()
        .find(|x| x.name.eq_ignore_ascii_case(name.trim()))
        .or_else(|| style::find(name))
        .ok_or_else(|| bad("cite.style", format!("no citation style `{name}` (see cite.styles)")))?;
    s.edit(|doc, _| {
        let mut d = cite::deck_data(doc);
        d.style = st.name.to_string();
        cite::set_deck_data(doc, &d);
        Ok(())
    })?;
    let mut r = do_refresh(s)?.json();
    r["style"] = json!(st.name);
    Ok(r)
}

fn import_refs(s: &mut Session, p: &Value) -> Result<Value> {
    let format = match str_param(p, "format").map(str::trim).filter(|f| !f.is_empty() && *f != "auto") {
        Some(f) => Some(Format::from_name(f).ok_or_else(|| bad("cite.import", format!("unknown format `{f}`: xml, ris, nbib or bib")))?),
        None => None,
    };
    let bytes = match (str_param(p, "data"), str_param(p, "path")) {
        (Some(d), _) => d.as_bytes().to_vec(),
        (None, Some(path)) => crate::io::read_file(path).map_err(|e| bad("cite.import", e))?,
        (None, None) => return Err(bad("cite.import", "give `path` or `data`")),
    };
    let (records, format) = import::read(&bytes, format).map_err(|e| bad("cite.import", e))?;
    if records.is_empty() {
        return Err(bad("cite.import", "the file has no references TuraPPT can read"));
    }
    let added = s.cite.library_mut().add(records);
    if added.added > 0 {
        s.cite.changed();
    }
    Ok(json!({"added": added.added, "skipped": added.skipped, "format": format.name(), "total": s.cite.library().records.len()}))
}

fn library(s: &mut Session, p: &Value) -> Result<Value> {
    let query = str_param(p, "query").unwrap_or_default();
    let limit = super::usize_param(p, "limit").unwrap_or(200).min(5000);
    let found = s.cite.library().search(query);
    let records: Vec<Value> = found.iter().take(limit).map(|r| record_json(r)).collect();
    Ok(json!({"total": found.len(), "records": records}))
}

/// A record as commands return it: the brief fields plus the whole record.
fn record_json(r: &Record) -> Value {
    let mut v = cite::record_brief(r);
    v["record"] = serde_json::to_value(r).unwrap_or(Value::Null);
    v
}

fn numbers(p: &Value, key: &str) -> Option<Vec<u32>> {
    p.get(key)?.as_array()?.iter().map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok())).collect()
}

fn library_remove(s: &mut Session, p: &Value) -> Result<Value> {
    let recs = numbers(p, "recs").ok_or_else(|| bad("cite.libraryRemove", "`recs` is a list of record numbers"))?;
    let removed = s.cite.library_mut().remove(&recs);
    if removed > 0 {
        s.cite.changed();
    }
    Ok(json!({"removed": removed}))
}

fn zotero_status(s: &mut Session, _p: &Value) -> Result<Value> {
    let z = s.cite.zotero();
    Ok(match z.ping().and_then(|()| z.search("").map(|_| ())) {
        Ok(()) => json!({"running": true}),
        Err(e) => {
            json!({"running": !matches!(e, turappt_zotero::ZoteroError::NotRunning | turappt_zotero::ZoteroError::Unavailable), "reason": e.kind(), "message": e.to_string()})
        }
    })
}

fn zotero_search(s: &mut Session, p: &Value) -> Result<Value> {
    let q = str_param(p, "query").ok_or_else(|| bad("cite.zoteroSearch", "missing `query`"))?;
    let records = s.cite.zotero().search(q).map_err(|e| EngineError::Other(e.to_string()))?;
    Ok(json!({"records": records.iter().map(record_json).collect::<Vec<_>>()}))
}

/// The records a `cite.insert` names.
fn chosen(s: &Session, p: &Value) -> Result<Vec<Record>> {
    if let Some(recs) = numbers(p, "recs") {
        return recs
            .iter()
            .map(|n| s.cite.library().get(*n).cloned().ok_or_else(|| bad("cite.insert", format!("your library has no record {n}"))))
            .collect();
    }
    if let Some(list) = p.get("records").and_then(Value::as_array) {
        return list
            .iter()
            .map(|v| {
                let v = v.get("record").unwrap_or(v);
                let mut r: Record = serde_json::from_value(v.clone()).map_err(|_| bad("cite.insert", "a record in `records` can't be read"))?;
                r.bound();
                if r.title.is_empty() && r.authors.is_empty() {
                    return Err(bad("cite.insert", "a record in `records` has neither title nor authors"));
                }
                Ok(r)
            })
            .collect();
    }
    if let Some(keys) = p.get("zoteroKeys").and_then(Value::as_array) {
        let z = s.cite.zotero();
        return keys
            .iter()
            .map(|k| {
                let k = k.as_str().unwrap_or_default();
                z.item(k).map_err(|e| EngineError::Other(e.to_string()))
            })
            .collect();
    }
    Err(bad("cite.insert", "give `recs`, `records` or `zoteroKeys`"))
}

fn insert(s: &mut Session, p: &Value) -> Result<Value> {
    let records = chosen(s, p)?;
    if records.is_empty() || records.len() > 100 {
        return Err(bad("cite.insert", "cite from 1 to 100 references at once"));
    }
    let pages: String = str_param(p, "pages").unwrap_or_default().trim().chars().take(100).collect();
    let (slide, shape, cell, at) = {
        let st = s.doc()?;
        let t = st.selection.text.as_ref().ok_or_else(|| bad("cite.insert", crate::cmd::NO_TEXT_POINT))?;
        if t.notes || st.selection.target != Target::Slides {
            return Err(bad("cite.insert", "citations go in the text boxes of slides, not in notes or masters"));
        }
        if cite::is_bibliography(&st.doc, st.selection.slide) {
            return Err(bad("cite.insert", "this is the bibliography slide"));
        }
        (st.selection.slide, t.shape, t.cell, t.ordered().0)
    };
    // The deck's records, with the new ones (the same work is one record).
    let mut data: DeckData = cite::deck_data(&s.doc()?.doc);
    let mut recs = Vec::new();
    for r in records {
        let n = data.add(r).ok_or_else(|| bad("cite.insert", "the presentation cites as many references as it can hold"))?;
        if !recs.contains(&n) {
            recs.push(n);
        }
    }
    let superscript = data.style().superscript();
    let id = cite::next_id(&s.doc()?.doc);
    // The text goes in like typing (replacing selected text), marked until refresh formats it.
    let mut props = {
        let st = s.doc()?;
        let t = st.selection.text.as_ref().ok_or_else(|| bad("cite.insert", crate::cmd::NO_TEXT_POINT))?;
        crate::cmd::text::body_of(st, t).map(|b| turappt_model::edit::props_at(b, t.ordered().0)).unwrap_or_default()
    };
    props.baseline = superscript.then_some(0.3);
    crate::cmd::text::insert_text(s, cite::PENDING, Some(props))?;
    s.edit(|doc, _| {
        let sh = doc.slides.get(slide).and_then(|sl| sl.shape(shape)).ok_or_else(|| bad("cite.insert", "the text being edited is gone"))?;
        let (mut cites, _) = cite::insertion(sh, cell, at).ok_or_else(|| bad("cite.insert", "the text being edited is gone"))?;
        // The pending mark is now in the text: it goes in the list where locate finds it.
        let new = Citation { id, recs: recs.clone(), pages: pages.clone(), text: cite::PENDING.into() };
        let index = place(sh, cell, &cites, at);
        cites.insert(index.min(cites.len()), new);
        cite::store_shape_cites(doc, slide, shape, &cites);
        cite::set_deck_data(doc, &data);
        Ok(())
    })?;
    let report = do_refresh(s)?;
    let text = cite::list(&s.doc()?.doc).into_iter().find(|c| c["id"] == id).map(|c| c["text"].clone()).unwrap_or(Value::Null);
    let mut r = report.json();
    r["id"] = json!(id);
    r["text"] = text;
    Ok(r)
}

/// Where the pending citation at `at` goes among the shape's other (located) citations.
fn place(sh: &turappt_model::Shape, cell: Option<(usize, usize)>, cites: &[Citation], at: (usize, usize)) -> usize {
    let Some(body) = body_of_sel(sh, cell) else { return cites.len() };
    cite::locate(&cite::bodies(sh), cites).iter().filter(|l| l.is_some_and(|l| (l.body, l.para, l.end) <= (body, at.0, at.1))).count()
}

fn refresh(s: &mut Session, _p: &Value) -> Result<Value> {
    Ok(do_refresh(s)?.json())
}

fn bibliography(s: &mut Session, p: &Value) -> Result<Value> {
    let title = str_param(p, "title").map(str::trim).filter(|t| !t.is_empty()).map(|t| t.chars().take(200).collect::<String>());
    let existing = {
        let st = s.doc()?;
        (0..st.doc.slides.len()).find(|&i| cite::is_bibliography(&st.doc, i))
    };
    let slide = s.edit(|doc, _| {
        let mut d = cite::deck_data(doc);
        if let Some(t) = &title {
            d.title.clone_from(t);
            cite::set_deck_data(doc, &d);
        }
        match existing {
            Some(i) => {
                // A new title replaces the old one.
                if let Some(t) = &title
                    && let Some(sl) = doc.slides.get_mut(i)
                    && let Some(sh) = std::sync::Arc::make_mut(sl).shapes.iter_mut().find(|x| x.ph_type().is_some_and(|k| k.is_title()))
                {
                    sh.text = Some(turappt_model::TextBody::from_text(t));
                }
                Ok(i)
            }
            None => {
                let t = if d.title.is_empty() { cite::DEFAULT_TITLE.to_string() } else { d.title.clone() };
                cite::add_bibliography_slide(doc, &t).ok_or_else(|| bad("cite.bibliography", crate::cmd::NO_ID_SPACE))
            }
        }
    })?;
    s.select(|doc, sel| {
        sel.target = Target::Slides;
        sel.slide = slide;
        sel.slides = doc.slides.get(slide).map(|x| vec![x.id]).unwrap_or_default();
        sel.shapes.clear();
        sel.text = None;
        sel.cells = None;
        sel.range_anchor = None;
    })?;
    let report = do_refresh(s)?;
    // Shrink the list to fit its box.
    let body: Option<ShapeId> =
        s.doc()?.current_slide().and_then(|sl| sl.shapes.iter().find(|x| x.ph.is_some() && x.ph_type().is_some_and(|k| !k.is_title())).map(|x| x.id));
    if let Some(id) = body {
        crate::cmd::text::fit_text_box(s, id)?;
    }
    let mut r = report.json();
    r["slide"] = json!(slide);
    r["created"] = json!(existing.is_none());
    Ok(r)
}

fn list(s: &mut Session, _p: &Value) -> Result<Value> {
    let st = s.doc()?;
    let d = cite::deck_data(&st.doc);
    Ok(json!({"style": d.style().name, "citations": cite::list(&st.doc), "records": d.records.iter().map(record_json).collect::<Vec<_>>()}))
}

fn unlink(s: &mut Session, _p: &Value) -> Result<Value> {
    let n = s.edit(|doc, _| Ok(cite::unlink(doc)))?;
    Ok(json!({"unlinked": n}))
}

#[cfg(test)]
#[path = "cite_tests.rs"]
mod tests;
