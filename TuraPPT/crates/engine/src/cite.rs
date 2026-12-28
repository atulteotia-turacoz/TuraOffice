//! Citations in slides, for the `cite.*` commands (`cmd::cite`, `docs/citations.md`).
//!
//! References come from Zotero (the desktop app's local API, `turappt-zotero`) or from the user's
//! EndNote library: files exported from EndNote or another reference manager (EndNote XML, RIS,
//! PubMed/MEDLINE, BibTeX) imported into one library per user ([`Cite::library`]), which the host
//! keeps between runs. Citations are formatted with TuraPPT's own styles (`turappt-reflib`).
//!
//! A citation is plain text in a text box (`[1]`, `(Rivera et al., 2019)`, a superscript `1`); what
//! it cites is kept in the presentation as PowerPoint add-in tags (`p:custDataLst`), which survive
//! a save in TuraPPT and in PowerPoint:
//!
//! * presentation tag [`DECK_TAG`]: `{"v": 1, "style", "title", "records": [the cited records]}`;
//! * shape tag [`SHAPE_TAG`]: `[{"id", "recs": [record numbers], "pages"?, "text"}]`, the shape's
//!   citations in text order, each with the text it shows;
//! * slide tag [`BIB_TAG`] (`"1"`): the bibliography slide.
//!
//! Refresh finds each citation by its shown text, in order, in the shape's text (its paragraphs, then
//! its table cells row by row). A citation whose text was edited away is dropped from the data and
//! reported, so typing over or deleting a citation removes it.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use turappt_model::edit as ed;
use turappt_model::text::{Bullet, Paragraph, Run, RunProps, TextBody};
use turappt_model::{Presentation, Shape, ShapeId, ShapeKind};
use turappt_reflib::style::{self, CiteRef, Style};
use turappt_reflib::{Library, Record};

/// The presentation tag with the deck's citation style and cited records.
pub const DECK_TAG: &str = "TURAPPT_CITATIONS";
/// The shape tag with the shape's citations.
pub const SHAPE_TAG: &str = "TURAPPT_CITES";
/// The slide tag marking the bibliography slide.
pub const BIB_TAG: &str = "TURAPPT_BIBLIOGRAPHY";
/// The bibliography slide's title when none was given.
pub const DEFAULT_TITLE: &str = "References";
/// The largest tag value read, in bytes (a hostile file can carry anything).
const MAX_DECK_TAG: usize = 8 << 20;
const MAX_SHAPE_TAG: usize = 256 << 10;
/// Most records a deck keeps, citations a shape holds and references one citation names.
const MAX_DECK_RECORDS: usize = 5000;
const MAX_SHAPE_CITES: usize = 1000;
const MAX_CITE_RECS: usize = 100;
/// The longest shown text kept for a citation, in chars.
const MAX_CITE_TEXT: usize = 2000;
/// The superscript baseline (as `format.superscript` sets it).
const SUPERSCRIPT: f64 = 0.3;

/// The citation providers: Zotero (the default) and EndNote.
pub const PROVIDERS: [&str; 2] = ["zotero", "endnote"];

/// The session's citation state: the user's EndNote library and the Zotero connection.
#[derive(Default)]
pub struct Cite {
    library: Library,
    generation: u64,
    zotero: Option<Arc<dyn turappt_zotero::Transport>>,
    #[cfg(not(target_arch = "wasm32"))]
    store: Option<std::path::PathBuf>,
}

impl Cite {
    /// The user's EndNote library.
    pub fn library(&self) -> &Library {
        &self.library
    }

    /// Moves whenever the library changes (the browser host saves it then).
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The library as JSON, to keep between runs.
    pub fn library_json(&self) -> String {
        serde_json::to_string(&self.library).unwrap_or_default()
    }

    /// Takes a library kept by [`Cite::library_json`]; damaged JSON leaves an empty library.
    pub fn load_library(&mut self, json: &str) {
        let mut lib: Library = serde_json::from_str(json).unwrap_or_default();
        lib.records.truncate(turappt_reflib::MAX_RECORDS);
        for r in &mut lib.records {
            r.bound();
        }
        self.library = lib;
        self.generation = self.generation.wrapping_add(1);
    }

    /// Desktop: keep the library in the file `path` in the app's settings folder (read now, written
    /// after each change; the folder must exist); `None` keeps it in memory only.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_store(&mut self, path: Option<std::path::PathBuf>) {
        // The app's own settings folder, never a path a command names: outside the automation roots.
        if let Some(p) = &path
            && let Ok(bytes) = crate::file_access::unconfined(|| crate::io::read_file(&p.to_string_lossy()))
        {
            self.load_library(&String::from_utf8_lossy(&bytes));
        }
        self.store = path;
    }

    pub(crate) fn library_mut(&mut self) -> &mut Library {
        &mut self.library
    }

    /// After a change to the library: moves the generation and writes the store.
    pub(crate) fn changed(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(p) = &self.store {
            let json = self.library_json();
            if crate::file_access::unconfined(|| crate::io::write_file(&p.to_string_lossy(), json.as_bytes())).is_err() {
                log::warn!("citations: the reference library couldn't be saved");
            }
        }
    }

    /// Zotero requests go through `transport` (tests); `None` is Zotero on this computer.
    pub fn set_zotero(&mut self, transport: Option<Arc<dyn turappt_zotero::Transport>>) {
        self.zotero = transport;
    }

    pub(crate) fn zotero(&self) -> turappt_zotero::Zotero {
        turappt_zotero::Zotero::new(self.zotero.clone().unwrap_or_else(turappt_zotero::default_transport))
    }
}

/// The presentation's citation data.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeckData {
    pub v: u32,
    /// The style's name (`style::find` reads it); empty: the default.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub style: String,
    /// The bibliography slide's title; empty: [`DEFAULT_TITLE`].
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The records the deck cites, numbered by `rec_number` (the deck's own numbers).
    pub records: Vec<Record>,
}

impl DeckData {
    pub fn style(&self) -> &'static Style {
        style::find(&self.style).unwrap_or_else(style::default_style)
    }

    /// Adds `r` unless the same work is here; returns its number in the deck.
    pub fn add(&mut self, mut r: Record) -> Option<u32> {
        if let Some(have) = self.records.iter().find(|x| x.same_work(&r)) {
            return Some(have.rec_number);
        }
        if self.records.len() >= MAX_DECK_RECORDS {
            return None;
        }
        r.rec_number = self.records.iter().map(|x| x.rec_number).max().unwrap_or(0).checked_add(1)?;
        r.bound();
        let n = r.rec_number;
        self.records.push(r);
        Some(n)
    }

    fn get(&self, n: u32) -> Option<&Record> {
        self.records.iter().find(|r| r.rec_number == n)
    }
}

/// One citation in a shape.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Citation {
    pub id: u32,
    pub recs: Vec<u32>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pages: String,
    pub text: String,
}

/// The value of tag `name` (any case).
pub fn tag<'a>(tags: &'a [(String, String)], name: &str) -> Option<&'a str> {
    tags.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

/// Sets tag `name` to `value` (removes it for `None`), dropping copies in other cases.
pub fn set_tag(tags: &mut Vec<(String, String)>, name: &str, value: Option<String>) {
    tags.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
    if let Some(v) = value {
        tags.push((name.to_string(), v));
    }
}

/// The deck's citation data (empty when it has none or it can't be read).
pub fn deck_data(doc: &Presentation) -> DeckData {
    let mut d: DeckData = tag(&doc.tags, DECK_TAG).filter(|v| v.len() <= MAX_DECK_TAG).and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default();
    d.records.truncate(MAX_DECK_RECORDS);
    for r in &mut d.records {
        r.bound();
    }
    d
}

pub fn set_deck_data(doc: &mut Presentation, d: &DeckData) {
    let empty = d.records.is_empty() && d.style.is_empty() && d.title.is_empty();
    let value = (!empty).then(|| serde_json::to_string(&DeckData { v: 1, ..d.clone() }).unwrap_or_default());
    set_tag(&mut doc.tags, DECK_TAG, value);
}

/// A shape's citations, bounded.
pub fn shape_cites(sh: &Shape) -> Vec<Citation> {
    let mut v: Vec<Citation> =
        tag(&sh.tags, SHAPE_TAG).filter(|v| v.len() <= MAX_SHAPE_TAG).and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default();
    v.truncate(MAX_SHAPE_CITES);
    for c in &mut v {
        c.recs.truncate(MAX_CITE_RECS);
        if c.text.chars().count() > MAX_CITE_TEXT {
            c.text = c.text.chars().take(MAX_CITE_TEXT).collect();
        }
    }
    v.retain(|c| !c.text.is_empty());
    v
}

fn set_shape_cites(sh: &mut Shape, cites: &[Citation]) {
    let value = (!cites.is_empty()).then(|| serde_json::to_string(cites).unwrap_or_default());
    set_tag(&mut sh.tags, SHAPE_TAG, value);
}

/// Whether slide `i` is a bibliography slide.
pub fn is_bibliography(doc: &Presentation, i: usize) -> bool {
    doc.slides.get(i).is_some_and(|s| tag(&s.tags, BIB_TAG).is_some())
}

/// Where a citation's text is: text body (the shape's own, then its table cells row by row),
/// paragraph and char range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Loc {
    pub body: usize,
    pub para: usize,
    pub start: usize,
    pub end: usize,
}

/// A shape's text bodies in reading order: its own text, then its table cells row by row.
pub fn bodies(sh: &Shape) -> Vec<&TextBody> {
    let mut v: Vec<&TextBody> = sh.text.iter().collect();
    if let ShapeKind::Table(t) = &sh.kind {
        for row in &t.rows {
            v.extend(row.cells.iter().filter(|c| !c.is_covered()).map(|c| &c.text));
        }
    }
    v
}

fn body_mut(sh: &mut Shape, i: usize) -> Option<&mut TextBody> {
    let own = usize::from(sh.text.is_some());
    if i < own {
        return sh.text.as_mut();
    }
    if let ShapeKind::Table(t) = &mut sh.kind {
        return t.rows.iter_mut().flat_map(|r| r.cells.iter_mut().filter(|c| !c.is_covered())).nth(i - own).map(|c| &mut c.text);
    }
    None
}

/// The text body index of the shape's own text (`None`) or of table cell `cell`.
pub fn body_index(sh: &Shape, cell: Option<(usize, usize)>) -> Option<usize> {
    let own = usize::from(sh.text.is_some());
    match (cell, &sh.kind) {
        (None, _) => (own == 1).then_some(0),
        (Some((r, c)), ShapeKind::Table(t)) => {
            let mut i = own;
            for (ri, row) in t.rows.iter().enumerate() {
                for (ci, _) in row.cells.iter().enumerate().filter(|(_, x)| !x.is_covered()) {
                    if (ri, ci) == (r, c) {
                        return Some(i);
                    }
                    i += 1;
                }
            }
            None
        }
        _ => None,
    }
}

fn find_from(hay: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| hay.get(i..i + needle.len()) == Some(needle))
}

/// Each citation's place in `bodies`, found in order by its shown text; `None` when it isn't there
/// (the search goes on from the last one found).
pub fn locate(bodies: &[&TextBody], cites: &[Citation]) -> Vec<Option<Loc>> {
    let paras: Vec<Vec<Vec<char>>> = bodies.iter().map(|b| b.paragraphs.iter().map(|p| p.text().chars().collect()).collect()).collect();
    let mut cursor = (0usize, 0usize, 0usize);
    let mut out = Vec::with_capacity(cites.len());
    for c in cites {
        let needle: Vec<char> = c.text.chars().collect();
        let mut found = None;
        'search: for (b, ps) in paras.iter().enumerate().skip(cursor.0) {
            for (p, chars) in ps.iter().enumerate() {
                if (b, p) < (cursor.0, cursor.1) {
                    continue;
                }
                let from = if (b, p) == (cursor.0, cursor.1) { cursor.2 } else { 0 };
                if let Some(at) = find_from(chars, &needle, from) {
                    found = Some(Loc { body: b, para: p, start: at, end: at + needle.len() });
                    break 'search;
                }
            }
        }
        if let Some(l) = found {
            cursor = (l.body, l.para, l.end);
        }
        out.push(found);
    }
    out
}

/// A shape's citations and where they are.
pub struct Found {
    pub slide: usize,
    pub shape: ShapeId,
    pub cites: Vec<Citation>,
    pub locs: Vec<Option<Loc>>,
}

/// Every shape with citations, in reading order: slides in order (bibliography slides left out),
/// shapes in tree order.
pub fn gather(doc: &Presentation) -> Vec<Found> {
    let mut out = Vec::new();
    for (i, sl) in doc.slides.iter().enumerate() {
        if is_bibliography(doc, i) {
            continue;
        }
        turappt_model::walk(&sl.shapes, &mut |sh, _| {
            let cites = shape_cites(sh);
            if !cites.is_empty() {
                let locs = locate(&bodies(sh), &cites);
                out.push(Found { slide: i, shape: sh.id, cites, locs });
            }
        });
    }
    out
}

/// Record numbers by first citation: the deck's record number → its citation number (1…).
fn numbering<'a>(cites: impl Iterator<Item = &'a Citation>) -> HashMap<u32, usize> {
    let mut map = HashMap::new();
    for c in cites {
        for r in &c.recs {
            let next = map.len() + 1;
            map.entry(*r).or_insert(next);
        }
    }
    map
}

/// A citation's text in the deck's style.
fn render(data: &DeckData, numbers: &HashMap<u32, usize>, c: &Citation) -> String {
    let st = data.style();
    let refs: Vec<CiteRef> = c
        .recs
        .iter()
        .filter_map(|n| {
            Some(CiteRef {
                record: data.get(*n)?,
                number: numbers.get(n).copied().unwrap_or(0),
                prefix: "",
                suffix: "",
                pages: &c.pages,
                exclude_author: false,
                exclude_year: false,
                author_year: false,
                hidden: false,
            })
        })
        .collect();
    let t = style::citation(st, &refs);
    if t.is_empty() { "[?]".into() } else { t }
}

/// The run properties for a citation's text: those of its first char, raised for superscript styles.
fn cite_props(body: &TextBody, para: usize, start: usize, superscript: bool) -> RunProps {
    let mut props = ed::props_at(body, (para, start + 1));
    if superscript {
        props.baseline = Some(SUPERSCRIPT);
    } else if props.baseline.is_some_and(|b| b > 0.0) {
        props.baseline = None;
    }
    props
}

/// What [`refresh`] did.
#[derive(Debug, Default)]
pub struct Report {
    pub citations: usize,
    pub references: usize,
    /// Citations whose text was edited away (dropped from the data).
    pub missing: Vec<Value>,
    pub bibliography: bool,
}

impl Report {
    pub fn json(&self) -> Value {
        json!({"citations": self.citations, "references": self.references, "missing": self.missing, "bibliography": self.bibliography})
    }
}

/// A caret moved by an edit at `loc` in text body `body` that changed its length by `delta`.
pub struct CaretFix {
    pub slide: usize,
    pub shape: ShapeId,
    pub body: usize,
    pub para: usize,
    pub at: usize,
    pub delta: isize,
}

/// Renumbers every citation, rewrites its text in the deck's style, drops the ones whose text is gone,
/// keeps only cited records and rewrites the bibliography slide. Returns the report and the text
/// edits made (for the caret).
pub fn refresh(doc: &mut Presentation) -> (Report, Vec<CaretFix>) {
    let mut data = deck_data(doc);
    let mut report = Report::default();
    let mut found = gather(doc);
    for f in &mut found {
        let mut kept = Vec::new();
        let mut locs = Vec::new();
        for (c, l) in f.cites.drain(..).zip(f.locs.drain(..)) {
            match l {
                Some(l) => {
                    kept.push(c);
                    locs.push(Some(l));
                }
                None => report.missing.push(json!({"slide": f.slide, "shape": f.shape, "text": c.text, "recs": c.recs})),
            }
        }
        f.cites = kept;
        f.locs = locs;
    }
    let numbers = numbering(found.iter().flat_map(|f| f.cites.iter()));
    let superscript = data.style().superscript();
    let mut fixes = Vec::new();
    for f in &mut found {
        let Some(slide) = doc.slides.get_mut(f.slide) else { continue };
        let Some(sh) = turappt_model::find_shape_mut(&mut Arc::make_mut(slide).shapes, f.shape) else { continue };
        for (c, l) in f.cites.iter_mut().zip(&f.locs).rev() {
            let Some(l) = l else { continue };
            let text = render(&data, &numbers, c);
            if let Some(body) = body_mut(sh, l.body) {
                let props = cite_props(body, l.para, l.start, superscript);
                ed::delete(body, (l.para, l.start), (l.para, l.end));
                ed::insert(body, (l.para, l.start), &text, Some(props));
                let delta = text.chars().count() as isize - (l.end - l.start) as isize;
                fixes.push(CaretFix { slide: f.slide, shape: f.shape, body: l.body, para: l.para, at: l.end, delta });
            }
            c.text = text;
        }
        set_shape_cites(sh, &f.cites);
        report.citations += f.cites.len();
    }
    // Shapes whose citations were all gone still carry the tag.
    for m in &report.missing {
        let (Some(slide), Some(id)) = (m["slide"].as_u64(), m["shape"].as_u64()) else { continue };
        if found.iter().any(|f| f.slide as u64 == slide && u64::from(f.shape.0) == id && !f.cites.is_empty()) {
            continue;
        }
        if let Some(sl) = doc.slides.get_mut(slide as usize)
            && let Some(sh) = turappt_model::find_shape_mut(&mut Arc::make_mut(sl).shapes, ShapeId(id as u32))
        {
            set_shape_cites(sh, &[]);
        }
    }
    data.records.retain(|r| numbers.contains_key(&r.rec_number));
    report.references = data.records.len();
    set_deck_data(doc, &data);
    report.bibliography = write_bibliography(doc, &data, &numbers);
    (report, fixes)
}

/// The bibliography's paragraphs: each cited record in the style's order (citation order for
/// numbered styles, by author and year otherwise), with its label.
pub fn bibliography(data: &DeckData, numbers: &HashMap<u32, usize>, props: &RunProps) -> Vec<Paragraph> {
    let st = data.style();
    let mut recs: Vec<(&Record, usize)> = data.records.iter().filter_map(|r| Some((r, *numbers.get(&r.rec_number)?))).collect();
    if st.numbered() {
        recs.sort_by_key(|(_, n)| *n);
    } else {
        recs.sort_by_cached_key(|(r, _)| style::sort_key(r));
    }
    recs.iter()
        .map(|(r, n)| {
            let mut runs = Vec::new();
            let label = st.label(*n);
            if !label.is_empty() {
                runs.push(Run::with(format!("{label} "), props.clone()));
            }
            for seg in style::entry(st, r) {
                let mut p = props.clone();
                if seg.italic {
                    p.italic = Some(true);
                }
                if seg.bold {
                    p.bold = Some(true);
                }
                runs.push(Run::with(seg.text, p));
            }
            let mut para = Paragraph { runs, ..Paragraph::default() };
            para.props.bullet = Some(Bullet::None);
            para.props.indent = Some(0.0);
            para.props.margin_left = Some(0.0);
            para.normalize();
            para
        })
        .collect()
}

fn is_title_ph(sh: &Shape) -> bool {
    sh.ph_type().is_some_and(|k| k.is_title())
}

fn is_body_ph(sh: &Shape) -> bool {
    sh.ph.is_some() && sh.ph_type().is_some_and(|k| matches!(k, turappt_model::PhType::Body | turappt_model::PhType::Obj))
}

/// Rewrites the bibliography slide (when there is one) from the cited records. Returns whether
/// there is one.
fn write_bibliography(doc: &mut Presentation, data: &DeckData, numbers: &HashMap<u32, usize>) -> bool {
    let Some(i) = (0..doc.slides.len()).find(|&i| is_bibliography(doc, i)) else { return false };
    let title = if data.title.is_empty() { DEFAULT_TITLE } else { &data.title };
    let Some(slide) = doc.slides.get_mut(i) else { return false };
    let slide = Arc::make_mut(slide);
    if let Some(sh) = slide.shapes.iter_mut().find(|s| is_title_ph(s)) {
        let have = sh.text.as_ref().map(TextBody::text).unwrap_or_default();
        if have.trim().is_empty() {
            sh.text = Some(TextBody::from_text(title));
        }
    }
    if let Some(sh) = slide.shapes.iter_mut().find(|s| is_body_ph(s)) {
        let body = sh.text.get_or_insert_with(TextBody::default);
        let props = body.paragraphs.first().and_then(|p| p.runs.first()).map(|r| r.props.clone()).unwrap_or_default();
        let mut paras = bibliography(data, numbers, &props);
        if paras.is_empty() {
            paras.push(Paragraph::default());
        }
        body.paragraphs = paras;
        body.body.autofit = Some(turappt_model::text::AutoFit::Shrink { font_scale: Some(1.0), line_reduction: 0.0 });
    }
    true
}

/// A new bibliography slide (Title and Content) at the end of the deck, marked with [`BIB_TAG`];
/// [`refresh`] fills it. Returns its index, or `None` when the deck has no layout or ids left.
pub fn add_bibliography_slide(doc: &mut Presentation, title: &str) -> Option<usize> {
    use turappt_model::LayoutType;
    let layout = turappt_model::defaults::layout_of_kind(doc, LayoutType::TitleAndContent)
        .or_else(|| turappt_model::defaults::layout_of_kind(doc, LayoutType::TitleOnly))
        .or_else(|| doc.masters.first().and_then(|m| m.layouts.first()).map(|l| l.id))?;
    let mut slide = turappt_model::defaults::new_slide(doc, layout)?;
    if let Some(sh) = slide.shapes.iter_mut().find(|s| is_title_ph(s)) {
        sh.text = Some(TextBody::from_text(title));
    }
    set_tag(&mut slide.tags, BIB_TAG, Some("1".into()));
    doc.slides.push(Arc::new(slide));
    Some(doc.slides.len() - 1)
}

/// The citation index where a new one goes in a shape: after those that end at or before `at`
/// (text body, paragraph, char), with the citations whose text is gone left out.
pub fn insertion(sh: &Shape, cell: Option<(usize, usize)>, at: (usize, usize)) -> Option<(Vec<Citation>, usize)> {
    let b = body_index(sh, cell)?;
    let cites = shape_cites(sh);
    let locs = locate(&bodies(sh), &cites);
    let mut kept = Vec::new();
    let mut index = 0;
    for (c, l) in cites.into_iter().zip(locs) {
        let Some(l) = l else { continue };
        if (l.body, l.para, l.end) <= (b, at.0, at.1) {
            index += 1;
        }
        kept.push(c);
    }
    Some((kept, index))
}

/// Puts `cites` on shape `id` of slide `slide`.
pub fn store_shape_cites(doc: &mut Presentation, slide: usize, id: ShapeId, cites: &[Citation]) {
    if let Some(sl) = doc.slides.get_mut(slide)
        && let Some(sh) = turappt_model::find_shape_mut(&mut Arc::make_mut(sl).shapes, id)
    {
        set_shape_cites(sh, cites);
    }
}

/// The text a new citation shows until [`refresh`] formats it: a private-use character no one
/// types, so it is found where it was put.
pub const PENDING: &str = "\u{E000}";

/// The next citation id in the deck.
pub fn next_id(doc: &Presentation) -> u32 {
    gather(doc).iter().flat_map(|f| f.cites.iter().map(|c| c.id)).max().unwrap_or(0).saturating_add(1)
}

/// Every citation, for `cite.list`.
pub fn list(doc: &Presentation) -> Vec<Value> {
    let data = deck_data(doc);
    gather(doc)
        .iter()
        .flat_map(|f| {
            let data = &data;
            f.cites.iter().zip(&f.locs).map(move |(c, l)| {
                let refs: Vec<Value> = c.recs.iter().filter_map(|n| data.get(*n)).map(record_brief).collect();
                let mut v =
                    json!({"slide": f.slide, "shape": f.shape, "id": c.id, "text": c.text, "recs": c.recs, "references": refs, "found": l.is_some()});
                if !c.pages.is_empty() {
                    v["pages"] = json!(c.pages);
                }
                if let Some(l) = l {
                    v["para"] = json!(l.para);
                    v["start"] = json!(l.start);
                    v["end"] = json!(l.end);
                }
                v
            })
        })
        .collect()
}

/// A record in a short form for lists: number, authors, year, title, journal, keys.
pub fn record_brief(r: &Record) -> Value {
    let mut v = json!({"rec": r.rec_number, "authors": r.authors, "year": r.year, "title": r.title, "journal": r.journal, "type": r.ref_type});
    if !r.zotero_key.is_empty() {
        v["zoteroKey"] = json!(r.zotero_key);
    }
    if !r.doi.is_empty() {
        v["doi"] = json!(r.doi);
    }
    v
}

/// Removes every citation's data (the text stays) and the deck's records.
pub fn unlink(doc: &mut Presentation) -> usize {
    let mut n = 0;
    for i in 0..doc.slides.len() {
        let has = doc.slides.get(i).is_some_and(|sl| {
            let mut any = false;
            turappt_model::walk(&sl.shapes, &mut |sh, _| any |= tag(&sh.tags, SHAPE_TAG).is_some());
            any
        });
        if !has {
            continue;
        }
        if let Some(sl) = doc.slides.get_mut(i) {
            unlink_shapes(&mut Arc::make_mut(sl).shapes, &mut n);
        }
    }
    let style = deck_data(doc).style;
    set_deck_data(doc, &DeckData { style, ..DeckData::default() });
    n
}

fn unlink_shapes(shapes: &mut [Shape], n: &mut usize) {
    for sh in shapes {
        if tag(&sh.tags, SHAPE_TAG).is_some() {
            *n += shape_cites(sh).len();
            set_shape_cites(sh, &[]);
        }
        if let ShapeKind::Group { children, .. } = &mut sh.kind {
            unlink_shapes(children, n);
        }
    }
}
