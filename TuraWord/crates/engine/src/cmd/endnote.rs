//! Citing with EndNote's citation fields (References › Citations, provider EndNote): the
//! commands behind the buttons EndNote's word-processor add-in offers, working on the fields that
//! add-in reads and writes, so a document goes back and forth with Word and EndNote.
//!
//! - Citations are range fields `ADDIN EN.CITE <EndNote>…</EndNote>` holding each cited
//!   reference's whole record (the document's "traveling library"); the bibliography is a range
//!   field `ADDIN EN.REFLIST` around its entries ([`turaword_reflib::field`]).
//! - References come from the user's library ([`Session::reflib`]: files imported from EndNote,
//!   PubMed, RIS or BibTeX, kept between runs by the front end) or from the citations already in
//!   the document.
//! - Typed citations (`{Rivera, 2019 #7}`) are formatted by Update, and Convert to Unformatted
//!   turns citations back into them ([`turaword_reflib::temp`]).
//! - The document's choices (style, instant formatting, the bibliography's layout) are kept in
//!   the custom document property [`LAYOUT_PROP`]. A Word document's own EndNote settings
//!   (document variables `EN.Layout`…) are kept as they are but not read.
//!
//! EndNote itself is not involved: TuraWord formats with its own styles
//! ([`turaword_reflib::style`]); EndNote, when it next updates the document in Word, formats it
//! with its own.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use turaword_doc::edit::Fragment;
use turaword_doc::para::OBJ;
use turaword_doc::props::{Align, LineSpacing, TabAlign, TabLeader, TabStop, VertAlign};
use turaword_doc::{Block, CharProps, Document, InlineObject, Paragraph, Path, Pos, Run, StoryRef};
use turaword_reflib::field::{self, CiteItem};
use turaword_reflib::import::Format;
use turaword_reflib::style::{self, CiteRef, Style};
use turaword_reflib::{Library, Record, temp};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// The custom document property holding the document's EndNote citation settings (JSON).
pub const LAYOUT_PROP: &str = "TuraWord EndNote Layout";

/// The typed citation delimiters (EndNote's defaults).
const OPEN: char = '{';
const CLOSE: char = '}';

/// Most citations formatted in one document.
const MAX_CITATIONS: usize = 20_000;

/// A document's citation settings: the style, instant formatting, and the bibliography's layout
/// (Configure Bibliography). Sizes in points.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Layout {
    pub style: String,
    /// Format typed citations and update the bibliography as the document changes.
    pub instant: bool,
    /// The bibliography's title (none when empty).
    pub title: String,
    /// The bibliography's font and size; empty / 0 keep the text's.
    pub font: String,
    pub size: f32,
    /// First-line and hanging indents of each entry.
    pub first_indent: f32,
    pub hanging: f32,
    /// Line spacing as a multiple of single, and space after each entry.
    pub line_spacing: f32,
    pub space_after: f32,
    /// The first entry's number in numbered styles.
    pub start_number: u32,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            style: style::default_style().name.to_string(),
            instant: true,
            title: String::new(),
            font: String::new(),
            size: 0.0,
            first_indent: 0.0,
            hanging: 36.0,
            line_spacing: 1.0,
            space_after: 0.0,
            start_number: 1,
        }
    }
}

impl Layout {
    pub fn style(&self) -> &'static Style {
        style::find(&self.style).unwrap_or_else(style::default_style)
    }
}

/// The document's citation settings (the defaults when it has none).
pub fn layout(doc: &Document) -> Layout {
    doc.custom_prop(LAYOUT_PROP).and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default()
}

fn set_layout(s: &mut Session, l: &Layout) {
    if let Ok(v) = serde_json::to_string(l) {
        s.doc.set_custom_prop(LAYOUT_PROP, &v);
        s.touch();
    }
}

/// A citation field in the main text.
#[derive(Clone, Debug)]
pub struct CiteField {
    pub start: Pos,
    pub end: Pos,
    pub instr: String,
    pub data: String,
    pub items: Vec<CiteItem>,
}

impl CiteField {
    fn content_start(&self) -> Pos {
        Pos { off: self.start.off + OBJ.len_utf8(), ..self.start.clone() }
    }
    fn after(&self) -> Pos {
        Pos { off: self.end.off + OBJ.len_utf8(), ..self.end.clone() }
    }
    fn contains(&self, p: &Pos) -> bool {
        p.story == self.start.story && (&self.start.path, self.start.off) < (&p.path, p.off) && (&p.path, p.off) <= (&self.end.path, self.end.off)
    }
}

fn field_data(doc: &Document, at: &Pos) -> String {
    match doc.para_at(at).and_then(|p| p.object_at(at.off)) {
        Some(InlineObject::FieldStart { data, .. }) => data.clone(),
        _ => String::new(),
    }
}

/// The citation fields of the main text, in document order. A citation whose code can't be read
/// is left out (it is kept in the document untouched).
pub fn citation_fields(doc: &Document) -> Vec<CiteField> {
    doc.field_ranges(StoryRef::Body)
        .into_iter()
        .filter(|r| field::is_cite(&r.instr))
        .take(MAX_CITATIONS)
        .filter_map(|r| {
            let data = field_data(doc, &r.start);
            let items = field::parse(&r.instr, &data)?;
            Some(CiteField { start: r.start, end: r.end, instr: r.instr, data, items })
        })
        .collect()
}

/// The bibliography field's (start, end) in the main text.
fn reflist(doc: &Document) -> Option<(Pos, Pos)> {
    doc.field_ranges(StoryRef::Body).into_iter().find(|r| field::is_reflist(&r.instr)).map(|r| (r.start, r.end))
}

/// The records cited in the document (the traveling library), one per work, in order of first
/// citation.
pub fn traveling_library(doc: &Document) -> Vec<Record> {
    let mut out: Vec<Record> = Vec::new();
    for f in citation_fields(doc) {
        for it in f.items {
            if !out.iter().any(|r| same_ref(r, &it.record)) {
                out.push(it.record);
            }
        }
    }
    out
}

/// Two citations of the same reference: the same record number and title, or the same work.
fn same_ref(a: &Record, b: &Record) -> bool {
    (a.rec_number == b.rec_number && a.rec_number != 0 && a.title == b.title) || a.same_work(b)
}

/// A record by its number: in the user's library, else among those the document cites.
fn find_record(s: &Session, n: u32) -> Option<Record> {
    s.reflib.get(n).cloned().or_else(|| traveling_library(&s.doc).into_iter().find(|r| r.rec_number == n))
}

/// Whether the document holds typed citations waiting to be formatted.
/// The typed (unformatted) citations of the main text, as typed, in order.
pub fn typed_citations(doc: &Document) -> Vec<String> {
    let mut out = Vec::new();
    for path in doc.para_paths(StoryRef::Body) {
        if let Some(p) = doc.para(StoryRef::Body, &path)
            && p.text.contains(OPEN)
        {
            out.extend(temp::find(&p.text, OPEN, CLOSE).into_iter().filter_map(|(r, _)| p.text.get(r).map(str::to_string)));
        }
    }
    out
}

pub fn has_typed_citations(doc: &Document) -> bool {
    doc.para_paths(StoryRef::Body)
        .iter()
        .any(|path| doc.para(StoryRef::Body, path).is_some_and(|p| p.text.contains(OPEN) && !temp::find(&p.text, OPEN, CLOSE).is_empty()))
}

// ---- formatting ----

/// Numbers of the references in order of first citation, and the records in that order.
fn numbering(fields: &[CiteField]) -> Vec<Record> {
    let mut order: Vec<Record> = Vec::new();
    for f in fields {
        for it in &f.items {
            if !order.iter().any(|r| same_ref(r, &it.record)) {
                order.push(it.record.clone());
            }
        }
    }
    order
}

fn number_of(order: &[Record], r: &Record, start: u32) -> usize {
    order.iter().position(|x| same_ref(x, r)).map_or(0, |i| i + start.max(1) as usize)
}

/// The text a citation shows in `style`.
fn display(style: &Style, items: &[CiteItem], order: &[Record], start: u32) -> String {
    let refs: Vec<CiteRef> = items
        .iter()
        .map(|it| CiteRef {
            record: &it.record,
            number: number_of(order, &it.record, start),
            prefix: &it.prefix,
            suffix: &it.suffix,
            pages: &it.pages,
            exclude_author: it.exclude_author,
            exclude_year: it.exclude_year,
            author_year: it.author_year,
            hidden: it.hidden,
        })
        .collect();
    style::citation(style, &refs)
}

/// The plain text between a field's start and end markers.
fn result_text(doc: &Document, f: &CiteField) -> String {
    let frag = doc.copy_range(&f.content_start(), &f.end);
    frag.blocks.iter().filter_map(Block::as_para).map(Paragraph::plain_text).collect::<Vec<_>>().join("\n")
}

/// Replace a citation's shown text; `superscript` raises it.
fn set_result(s: &mut Session, f: &CiteField, text: &str, superscript: bool) -> Result<(), CmdError> {
    let base = s.doc.para_at(&f.start).map(|p| p.props_of_char(f.start.off).clone()).unwrap_or_default();
    let props = CharProps { vert_align: superscript.then_some(VertAlign::Superscript), ..base };
    let at = s.doc.delete_range(&f.content_start(), &f.end)?;
    if !text.is_empty() {
        s.doc.insert_text(&at, text, &props)?;
    }
    Ok(())
}

/// Set the `<DisplayText>` a citation's code records, changing nothing else in the code (a code
/// written by EndNote keeps everything it holds). A code with its XML in field data is left alone.
fn set_display_in_code(s: &mut Session, f: &CiteField, text: &str) -> Result<(), CmdError> {
    if !f.data.is_empty() || field::display_text(&f.instr, "").as_deref() == Some(text) {
        return Ok(());
    }
    let Some(a) = f.instr.find("<DisplayText>") else { return Ok(()) };
    let Some(b) = f.instr[a..].find("</DisplayText>").map(|b| a + b) else { return Ok(()) };
    let instr = format!("{}<DisplayText>{}{}", &f.instr[..a], craft_xml_esc(text), &f.instr[b..]);
    set_code(s, &f.start, instr, None)
}

fn craft_xml_esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Replace the code of the range field starting at `at`; `data` replaces its kept data when given.
fn set_code(s: &mut Session, at: &Pos, code: String, data: Option<String>) -> Result<(), CmdError> {
    let p = s.doc.para_mut(at.story, &at.path)?;
    if let Some(InlineObject::FieldStart { instr, data: kept, .. }) = p.object_at_mut(at.off) {
        *instr = code;
        if let Some(d) = data {
            *kept = d;
        }
    }
    p.touch();
    Ok(())
}

/// Typed citations matched against the library, each turned into a citation field. Returns the
/// typed citations that matched nothing (left as they are).
fn convert_typed(s: &mut Session) -> Result<Vec<String>, CmdError> {
    let mut unmatched = Vec::new();
    let fields = s.doc.field_ranges(StoryRef::Body);
    let traveling = traveling_library(&s.doc);
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(para) = s.doc.para(StoryRef::Body, &path) else { continue };
        if !para.text.contains(OPEN) {
            continue;
        }
        let found = temp::find(&para.text, OPEN, CLOSE);
        // Last first, so earlier offsets stay valid.
        for (range, items) in found.into_iter().rev() {
            let at = Pos::new(StoryRef::Body, path.clone(), range.start);
            if fields.iter().any(|f| (&f.start.path, f.start.off) < (&at.path, at.off) && (&at.path, at.off) < (&f.end.path, f.end.off)) {
                continue;
            }
            let typed = s.doc.para(StoryRef::Body, &path).and_then(|p| p.text.get(range.clone()).map(str::to_string)).unwrap_or_default();
            let mut cites = Vec::new();
            for t in &items {
                match match_typed(&s.reflib, &traveling, t) {
                    Some(record) => cites.push(cite_from_typed(t, record)),
                    None => break,
                }
            }
            if cites.len() != items.len() {
                unmatched.push(typed);
                continue;
            }
            let end = Pos::new(StoryRef::Body, path.clone(), range.end);
            let props = s.doc.para_at(&at).map(|p| p.props_of_char(at.off).clone()).unwrap_or_default();
            let at = s.doc.delete_range(&at, &end)?;
            insert_field(s, &at, &cites, &typed, &props)?;
        }
    }
    Ok(unmatched)
}

fn cite_from_typed(t: &temp::TempItem, record: Record) -> CiteItem {
    let suffix = t.suffix.strip_prefix(' ').unwrap_or(&t.suffix);
    CiteItem {
        record,
        prefix: field::unescape(&t.prefix),
        suffix: field::unescape(suffix),
        pages: t.pages.clone(),
        exclude_author: t.exclude_author,
        exclude_year: t.exclude_year,
        author_year: t.author_year,
        hidden: t.hidden,
    }
}

/// The record a typed citation names: by record number (the user's library first), else the one
/// record whose first author and year match.
fn match_typed(lib: &Library, traveling: &[Record], t: &temp::TempItem) -> Option<Record> {
    if let Some(n) = t.rec_number {
        return lib.get(n).or_else(|| traveling.iter().find(|r| r.rec_number == n)).cloned();
    }
    let author = t.author.to_lowercase();
    let hits: Vec<&Record> = lib
        .records
        .iter()
        .chain(traveling.iter())
        .filter(|r| r.first_author_last().to_lowercase().starts_with(&author) && (t.year.is_empty() || r.year == t.year))
        .collect();
    match hits.as_slice() {
        [one] => Some((*one).clone()),
        [first, rest @ ..] if rest.iter().all(|r| same_ref(r, first)) => Some((*first).clone()),
        _ => None,
    }
}

/// Insert a citation field for `items` at `at`, showing `shown` until the next update.
fn insert_field(s: &mut Session, at: &Pos, items: &[CiteItem], shown: &str, props: &CharProps) -> Result<Pos, CmdError> {
    let start = s.doc.insert_object(
        at,
        InlineObject::FieldStart { instr: field::to_instr(items, shown), locked: false, dirty: false, data: String::new() },
        props,
    )?;
    let cur = if shown.is_empty() { start } else { s.doc.insert_text(&start, shown, props)? };
    Ok(s.doc.insert_object(&cur, InlineObject::FieldEnd, props)?)
}

/// What [`update`] did.
#[derive(Debug, Default)]
pub struct Updated {
    pub citations: usize,
    pub references: usize,
    pub unmatched: Vec<String>,
}

/// Update Citations and Bibliography: format typed citations, number the references in order of
/// first citation, set every citation's text, and rebuild the bibliography (added at the end of
/// the document when there is none).
pub fn update(s: &mut Session) -> Result<Updated, CmdError> {
    let lay = layout(&s.doc);
    let st = lay.style();
    let unmatched = convert_typed(s)?;
    let fields = citation_fields(&s.doc);
    let order = numbering(&fields);
    // Last first: changing a result moves what follows it in its paragraph.
    for f in fields.iter().rev() {
        let text = display(st, &f.items, &order, lay.start_number);
        set_display_in_code(s, f, &text)?;
        let raised = s.doc.para_at(&f.content_start()).map(|p| p.props_of_char(f.content_start().off).vert_align == Some(VertAlign::Superscript));
        if result_text(&s.doc, f) != text || raised != Some(st.superscript()) || text.is_empty() {
            set_result(s, f, &text, st.superscript())?;
        }
    }
    let references = if order.is_empty() { remove_bibliography(s)? } else { write_bibliography(s, &lay, st, &order)? };
    s.touch();
    Ok(Updated { citations: fields.len(), references, unmatched })
}

/// The bibliography's paragraphs.
fn bibliography_blocks(lay: &Layout, st: &Style, order: &[Record], base: &CharProps) -> Vec<Block> {
    let mut props = base.clone();
    props.vert_align = None;
    if !lay.font.trim().is_empty() {
        props.font = Some(lay.font.trim().to_string());
    }
    if lay.size > 0.0 {
        props.size = Some(lay.size);
    }
    let mut out = Vec::new();
    if !lay.title.trim().is_empty() {
        let mut t = Paragraph::with_text(lay.title.trim(), CharProps { bold: Some(true), ..props.clone() });
        t.mark = props.clone();
        t.props.align = Some(Align::Center);
        t.props.space_after = Some(lay.space_after.max(6.0));
        out.push(Block::Para(t));
    }
    let mut refs: Vec<(usize, &Record)> = order.iter().enumerate().map(|(i, r)| (i + lay.start_number.max(1) as usize, r)).collect();
    if !st.numbered() {
        refs.sort_by_cached_key(|(_, r)| style::sort_key(r));
    }
    for (n, r) in refs {
        let mut para = Paragraph::new();
        para.mark = props.clone();
        let mut push = |text: &str, p: CharProps| {
            if text.is_empty() {
                return;
            }
            para.text.push_str(text);
            para.runs.push(Run { len: text.len(), props: p });
        };
        let label = st.label(n);
        if !label.is_empty() {
            push(&format!("{label}\t"), props.clone());
        }
        for seg in style::entry(st, r) {
            push(&seg.text, CharProps { italic: seg.italic.then_some(true), bold: seg.bold.then_some(true), ..props.clone() });
        }
        para.normalize();
        para.props.indent_left = Some(lay.hanging.max(0.0));
        para.props.indent_first = Some(lay.first_indent - lay.hanging.max(0.0));
        para.props.space_after = Some(lay.space_after.max(0.0));
        para.props.space_before = Some(0.0);
        para.props.line_spacing = Some(LineSpacing::Multiple(lay.line_spacing.clamp(0.5, 5.0)));
        if !label.is_empty() && lay.hanging > 0.0 {
            para.props.tabs = Some(vec![TabStop { pos: lay.hanging, align: TabAlign::Left, leader: TabLeader::None }]);
        }
        para.touch();
        out.push(Block::Para(para));
    }
    out
}

/// Write the bibliography into its field, adding the field at the end of the document when there
/// is none. Returns the number of entries.
fn write_bibliography(s: &mut Session, lay: &Layout, st: &Style, order: &[Record]) -> Result<usize, CmdError> {
    let (start, end) = match reflist(&s.doc) {
        Some(r) => r,
        None => {
            // A new paragraph at the end of the main text, holding an empty bibliography field.
            let n = s.doc.body.len();
            s.doc.insert_block(StoryRef::Body, &Path::top(n), Block::Para(Paragraph::new()))?;
            let at = Pos::new(StoryRef::Body, Path::top(n), 0);
            let props = CharProps::default();
            let after = s.doc.insert_object(
                &at,
                InlineObject::FieldStart { instr: field::REFLIST.to_string(), locked: false, dirty: false, data: String::new() },
                &props,
            )?;
            let end = s.doc.insert_object(&after, InlineObject::FieldEnd, &props)?;
            (at, Pos { off: end.off - OBJ.len_utf8(), ..end })
        }
    };
    let base = s.doc.para_at(&start).map(|p| p.props_of_char(start.off).clone()).unwrap_or_default();
    let blocks = bibliography_blocks(lay, st, order, &base);
    let frag = Fragment { blocks: blocks.clone(), ..Default::default() };
    let content = Pos { off: start.off + OBJ.len_utf8(), ..start.clone() };
    let at = s.doc.delete_range(&content, &end)?;
    let last = s.doc.insert_fragment(&at, &frag)?;
    // Each paragraph takes its entry's layout (the first one keeps the field start in it).
    let paths = s.doc.paths_between(&start, &last);
    for (path, b) in paths.iter().zip(blocks.iter()) {
        if let (Ok(p), Some(src)) = (s.doc.para_mut(StoryRef::Body, path), b.as_para()) {
            p.props = src.props.clone();
            p.touch();
        }
    }
    Ok(order.len())
}

/// Take the bibliography out (nothing is cited). Returns 0.
fn remove_bibliography(s: &mut Session) -> Result<usize, CmdError> {
    if let Some((start, end)) = reflist(&s.doc) {
        s.doc.delete_range(&start, &Pos { off: end.off + OBJ.len_utf8(), ..end })?;
    }
    Ok(0)
}

// ---- commands ----

fn json_record(r: &Record) -> Value {
    json!({
        "id": r.rec_number,
        "author": r.authors.first().cloned().unwrap_or_default(),
        "authors": r.authors,
        "year": r.year,
        "title": r.title,
        "journal": if r.journal.is_empty() { &r.journal_abbr } else { &r.journal },
        "type": r.ref_type,
    })
}

fn update_result(s: &mut Session) -> CmdResult {
    let u = update(s)?;
    let st = layout(&s.doc).style;
    if !u.unmatched.is_empty() {
        s.status = format!("{} typed citation(s) matched no reference in your library and were left as typed", u.unmatched.len());
    }
    Ok(json!({"citations": u.citations, "references": u.references, "unmatched": u.unmatched, "style": st}))
}

fn library(s: &mut Session, v: &Value) -> CmdResult {
    let q = p::str(v, "query").unwrap_or("");
    let limit = p::u64(v, "limit").unwrap_or(200).min(5000) as usize;
    let hits = s.reflib.search(q);
    let mut traveling: Vec<Value> = Vec::new();
    if p::bool(v, "includeDocument").unwrap_or(true) {
        for r in traveling_library(&s.doc) {
            if r.matches(q) && !s.reflib.records.iter().any(|x| same_ref(x, &r)) {
                traveling.push(json_record(&r));
            }
        }
    }
    Ok(json!({
        "total": s.reflib.records.len(),
        "linked": s.reflib.linked.as_ref().map(|l| l.path.clone()),
        "matches": hits.len(),
        "records": hits.iter().take(limit).map(|r| json_record(r)).collect::<Vec<_>>(),
        "document": traveling,
    }))
}

fn import(s: &mut Session, v: &Value) -> CmdResult {
    let format = match p::str(v, "format").filter(|f| !f.eq_ignore_ascii_case("auto")) {
        Some(f) => Some(Format::from_name(f).ok_or_else(|| CmdError::Params("`format` is auto, xml, ris, nbib or bib".into()))?),
        None => None,
    };
    let bytes = match (p::str(v, "path"), p::str(v, "text")) {
        (_, Some(t)) => t.as_bytes().to_vec(),
        // A library file picked to import is opened and linked instead: its references are read directly.
        (Some(path), None) if path.to_ascii_lowercase().ends_with(".enl") => return link_library(s, v),
        (Some(path), None) => {
            let fmt = format.or_else(|| path.rsplit_once('.').and_then(|(_, e)| Format::from_name(e)));
            let b = crate::io::read_file_capped(path, turaword_reflib::import::MAX_FILE as u64, "reference file").map_err(CmdError::Failed)?;
            return finish_import(s, &b, fmt);
        }
        (None, None) => return Err(CmdError::Params("give `path` (a file) or `text` (its contents)".into())),
    };
    finish_import(s, &bytes, format)
}

fn finish_import(s: &mut Session, bytes: &[u8], format: Option<Format>) -> CmdResult {
    let (records, fmt) = turaword_reflib::import::read(bytes, format).map_err(CmdError::Failed)?;
    if records.is_empty() {
        return Err(CmdError::Failed("the file holds no references".into()));
    }
    let added = Arc::make_mut(&mut s.reflib).add(records);
    Ok(json!({"format": fmt.name(), "added": added.added, "skipped": added.skipped, "total": s.reflib.records.len()}))
}

fn library_remove(s: &mut Session, v: &Value) -> CmdResult {
    if p::bool(v, "all") == Some(true) {
        let n = s.reflib.records.len();
        s.reflib = Arc::new(Library::default());
        return Ok(json!({"removed": n, "total": 0}));
    }
    let ids = ids_of(v)?;
    let n = Arc::make_mut(&mut s.reflib).remove(&ids);
    Ok(json!({"removed": n, "total": s.reflib.records.len()}))
}

fn ids_of(v: &Value) -> Result<Vec<u32>, CmdError> {
    let arr = v.get("ids").and_then(Value::as_array).ok_or_else(|| CmdError::Params("give `ids`: record numbers".into()))?;
    arr.iter().map(|x| x.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| CmdError::Params("`ids` are record numbers".into()))).collect()
}

/// The citation items a command names: `items` ([{id, prefix, suffix, pages, excludeAuthor,
/// excludeYear, authorYear, hidden}]), `ids`, or whole `records`.
fn items_of(s: &Session, v: &Value, current: &[CiteItem]) -> Result<Vec<CiteItem>, CmdError> {
    let mut out = Vec::new();
    if let Some(recs) = v.get("records").and_then(Value::as_array) {
        for r in recs {
            let mut rec: Record = serde_json::from_value(r.clone()).map_err(|e| CmdError::Params(format!("a record: {e}")))?;
            rec.bound();
            out.push(CiteItem { record: rec, ..Default::default() });
        }
    }
    if let Some(items) = v.get("items").and_then(Value::as_array) {
        for it in items {
            let id = it
                .get("id")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| CmdError::Params("each item needs `id`, a record number".into()))?;
            let record = current
                .iter()
                .find(|c| c.record.rec_number == id)
                .map(|c| c.record.clone())
                .or_else(|| find_record(s, id))
                .ok_or_else(|| CmdError::Params(format!("no reference #{id} in the library or the document")))?;
            let text = |k: &str| it.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let flag = |k: &str| it.get(k).and_then(Value::as_bool).unwrap_or(false);
            out.push(CiteItem {
                record,
                prefix: text("prefix"),
                suffix: text("suffix"),
                pages: text("pages"),
                exclude_author: flag("excludeAuthor"),
                exclude_year: flag("excludeYear"),
                author_year: flag("authorYear"),
                hidden: flag("hidden"),
            });
        }
    } else if v.get("ids").is_some() {
        for id in ids_of(v)? {
            let record = find_record(s, id).ok_or_else(|| CmdError::Params(format!("no reference #{id} in the library or the document")))?;
            out.push(CiteItem { record, ..Default::default() });
        }
    }
    Ok(out)
}

/// The citation the caret is in (or the `index`th of the document).
fn current_citation(s: &Session, v: &Value) -> Option<(usize, CiteField)> {
    let fields = citation_fields(&s.doc);
    if let Some(i) = p::u64(v, "index") {
        return fields.into_iter().enumerate().nth(i as usize);
    }
    let caret = s.sel.ordered().0;
    fields.into_iter().enumerate().find(|(_, f)| f.contains(&caret) || f.start == caret)
}

fn insert_citation(s: &mut Session, v: &Value) -> CmdResult {
    let current = current_citation(s, &json!({}));
    let items = items_of(s, v, current.as_ref().map(|(_, f)| f.items.as_slice()).unwrap_or(&[]))?;
    if items.is_empty() {
        return Err(CmdError::Params("give `ids`, `items` or `records`: the references to cite".into()));
    }
    let lay = layout(&s.doc);
    // Which citation of the document the new or changed one is: the caret goes after it once the
    // update has changed the citations' text (and so the positions after them).
    let index = match current {
        // Inside a citation: the references join it, as the add-in does.
        Some((i, f)) => {
            let mut all = f.items.clone();
            all.extend(items.into_iter().filter(|n| !f.items.iter().any(|c| same_ref(&c.record, &n.record))));
            set_code(s, &f.start, field::to_instr(&all, ""), Some(String::new()))?;
            s.sel = Selection::caret(f.after());
            i
        }
        None => {
            let caret = crate::cmd::delete_selection(s)?;
            let caret = s.doc.past_field_ends(&caret);
            let props = CharProps { vert_align: None, ..s.typing_props() };
            if lay.instant {
                let end = insert_field(s, &caret, &items, "", &props)?;
                s.sel = Selection::caret(end);
                citation_fields(&s.doc).iter().position(|f| f.start == caret).unwrap_or(0)
            } else {
                // Instant formatting off: the citation goes in typed, formatted at the next update.
                let typed = temp::format(&items.iter().map(temp::from_cite).collect::<Vec<_>>(), OPEN, CLOSE);
                // Its references must be found again then: a whole record from `records` joins the library.
                for it in &items {
                    if s.reflib.get(it.record.rec_number).is_none_or(|r| !same_ref(r, &it.record)) {
                        Arc::make_mut(&mut s.reflib).add([it.record.clone()]);
                    }
                }
                let end = s.doc.insert_text(&caret, &typed, &props)?;
                s.sel = Selection::caret(end);
                return Ok(json!({"inserted": typed, "formatted": false}));
            }
        }
    };
    let r = update_result(s)?;
    if let Some(f) = citation_fields(&s.doc).get(index) {
        s.sel = Selection::caret(f.after());
    }
    Ok(json!({"formatted": true, "update": r}))
}

fn list_citations(s: &mut Session, v: &Value) -> CmdResult {
    let fields = citation_fields(&s.doc);
    let current = current_citation(s, v).map(|(i, _)| i);
    let list: Vec<Value> = fields
        .iter()
        .enumerate()
        .map(|(i, f)| {
            json!({
                "index": i,
                "text": result_text(&s.doc, f),
                "items": f.items.iter().map(|it| json!({
                    "id": it.record.rec_number,
                    "author": it.record.first_author_last(),
                    "year": it.record.year,
                    "title": it.record.title,
                    "prefix": it.prefix,
                    "suffix": it.suffix,
                    "pages": it.pages,
                    "excludeAuthor": it.exclude_author,
                    "excludeYear": it.exclude_year,
                    "authorYear": it.author_year,
                    "hidden": it.hidden,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({"current": current, "citations": list}))
}

fn edit_citation(s: &mut Session, v: &Value) -> CmdResult {
    let (_, f) = current_citation(s, v).ok_or_else(|| CmdError::Disabled("put the caret in a citation (or give `index`)".into()))?;
    if v.get("items").is_none() {
        return Err(CmdError::Params("give `items`: the citation's references in order (leave one out to remove it)".into()));
    }
    let items = items_of(s, v, &f.items)?;
    if items.is_empty() {
        // Every reference removed: the citation goes.
        s.doc.delete_range(&f.start, &f.after())?;
        s.sel = Selection::caret(f.start.clone());
    } else {
        set_code(s, &f.start, field::to_instr(&items, ""), Some(String::new()))?;
    }
    update_result(s)
}

fn set_style(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "style")?;
    let st = style::find(name)
        .ok_or_else(|| CmdError::Params(format!("style must be one of {:?}", style::STYLES.iter().map(|x| x.name).collect::<Vec<_>>())))?;
    let mut lay = layout(&s.doc);
    lay.style = st.name.to_string();
    set_layout(s, &lay);
    if citation_fields(&s.doc).is_empty() {
        return Ok(json!({"style": st.name}));
    }
    update_result(s)
}

fn instant(s: &mut Session, v: &Value) -> CmdResult {
    let mut lay = layout(&s.doc);
    match v.get("on") {
        Some(Value::Bool(on)) => lay.instant = *on,
        None => return Ok(json!({"on": lay.instant})),
        Some(_) => return Err(CmdError::Params("`on` is true or false".into())),
    }
    set_layout(s, &lay);
    if lay.instant && has_typed_citations(&s.doc) {
        update(s)?;
    }
    Ok(json!({"on": lay.instant}))
}

fn bibliography_layout(s: &mut Session, v: &Value) -> CmdResult {
    let mut lay = layout(&s.doc);
    if let Some(t) = p::str(v, "title") {
        lay.title = t.chars().take(200).collect();
    }
    if let Some(f) = p::str(v, "font") {
        lay.font = f.chars().take(64).collect();
    }
    let num = |k: &str, lo: f32, hi: f32| -> Result<Option<f32>, CmdError> {
        match p::f32(v, k) {
            Some(x) if x.is_finite() && (lo..=hi).contains(&x) => Ok(Some(x)),
            Some(_) => Err(CmdError::Params(format!("`{k}` is {lo} to {hi}"))),
            None => Ok(None),
        }
    };
    if let Some(x) = num("size", 0.0, 144.0)? {
        lay.size = x;
    }
    if let Some(x) = num("firstIndent", -144.0, 144.0)? {
        lay.first_indent = x;
    }
    if let Some(x) = num("hangingIndent", 0.0, 144.0)? {
        lay.hanging = x;
    }
    if let Some(x) = num("lineSpacing", 0.5, 5.0)? {
        lay.line_spacing = x;
    }
    if let Some(x) = num("spaceAfter", 0.0, 144.0)? {
        lay.space_after = x;
    }
    if let Some(x) = num("startNumber", 1.0, 100_000.0)? {
        lay.start_number = x as u32;
    }
    if let Some(st) = p::str(v, "style") {
        lay.style = style::find(st).ok_or_else(|| CmdError::Params("unknown style".into()))?.name.to_string();
    }
    set_layout(s, &lay);
    if !citation_fields(&s.doc).is_empty() {
        update(s)?;
    }
    serde_json::to_value(&lay).map_err(|e| CmdError::Failed(e.to_string()))
}

/// Convert to Unformatted Citations: every citation becomes its typed form, its records joining
/// the user's library so Update can format them again; the bibliography goes.
fn unformat(s: &mut Session, _: &Value) -> CmdResult {
    let fields = citation_fields(&s.doc);
    let mut n = 0;
    for f in fields.iter().rev() {
        let mut typed = Vec::new();
        for it in &f.items {
            let lib = Arc::make_mut(&mut s.reflib);
            let found = lib.records.iter().find(|r| r.same_work(&it.record)).map(|r| r.rec_number);
            let number = match found {
                Some(k) => k,
                None => {
                    lib.add([it.record.clone()]);
                    lib.records.iter().find(|r| r.same_work(&it.record)).map_or(it.record.rec_number, |r| r.rec_number)
                }
            };
            let mut t = temp::from_cite(it);
            t.rec_number = Some(number);
            typed.push(t);
        }
        let props = s.doc.para_at(&f.start).map(|p| p.props_of_char(f.start.off).clone()).unwrap_or_default();
        let at = s.doc.delete_range(&f.start, &f.after())?;
        s.doc.insert_text(&at, &temp::format(&typed, OPEN, CLOSE), &CharProps { vert_align: None, ..props })?;
        n += 1;
    }
    remove_bibliography(s)?;
    s.touch();
    Ok(json!({"unformatted": n}))
}

/// Convert to Plain Text: citations and the bibliography keep their text and lose their fields
/// (done in this document, as one undo step; save a copy first to keep the fields).
fn plain_text(s: &mut Session, _: &Value) -> CmdResult {
    let mut ranges: Vec<_> =
        s.doc.field_ranges(StoryRef::Body).into_iter().filter(|r| field::is_cite(&r.instr) || field::is_reflist(&r.instr)).collect();
    ranges.sort_by(|a, b| (&b.start.path, b.start.off).cmp(&(&a.start.path, a.start.off)));
    let n = ranges.len();
    for r in ranges {
        s.doc.delete_range(&r.end, &Pos { off: r.end.off + OBJ.len_utf8(), ..r.end.clone() })?;
        s.doc.delete_range(&r.start, &Pos { off: r.start.off + OBJ.len_utf8(), ..r.start.clone() })?;
    }
    s.touch();
    Ok(json!({"converted": n}))
}

fn traveling(s: &mut Session, _: &Value) -> CmdResult {
    let recs = traveling_library(&s.doc);
    Ok(json!({"records": recs.iter().map(json_record).collect::<Vec<_>>()}))
}

/// Export to EndNote: the document's references as an EndNote XML file (EndNote's File › Import
/// reads it), and/or into the user's library.
fn export_traveling(s: &mut Session, v: &Value) -> CmdResult {
    let recs = traveling_library(&s.doc);
    if recs.is_empty() {
        return Err(CmdError::Failed("the document cites no references".into()));
    }
    let mut added = 0;
    if p::bool(v, "addToLibrary").unwrap_or(false) {
        added = Arc::make_mut(&mut s.reflib).add(recs.clone()).added;
    }
    let xml = turaword_reflib::enxml::export(&recs.iter().collect::<Vec<_>>());
    match p::str(v, "path") {
        Some(path) => {
            crate::io::write_file(path, xml.as_bytes()).map_err(CmdError::Failed)?;
            Ok(json!({"path": path, "records": recs.len(), "addedToLibrary": added}))
        }
        None => Ok(json!({"xml": xml, "records": recs.len(), "addedToLibrary": added})),
    }
}

fn styles(_: &mut Session, _: &Value) -> CmdResult {
    Ok(
        json!({"styles": style::STYLES.iter().map(|s| json!({"name": s.name, "numbered": s.numbered(), "superscript": s.superscript()})).collect::<Vec<_>>()}),
    )
}

fn get_layout(s: &mut Session, _: &Value) -> CmdResult {
    serde_json::to_value(layout(&s.doc)).map_err(|e| CmdError::Failed(e.to_string()))
}

fn has_citations(s: &Session) -> Option<&'static str> {
    if citation_fields(&s.doc).is_empty() { Some("The document has no EndNote citations") } else { None }
}

/// The modification stamp of library `enl`'s files: the newest of the database files that exist
/// (nanoseconds since the epoch, folded together); `None` when none can be read.
#[cfg(not(target_arch = "wasm32"))]
fn library_stamp(enl: &str) -> Option<u64> {
    let mut newest = None;
    for (db, wal) in turaword_reflib::enl::library_files(std::path::Path::new(enl)) {
        for f in [db, wal] {
            let Ok(meta) = std::fs::metadata(&f) else { continue };
            let at = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(1, |d| d.as_nanos() as u64);
            newest = Some(newest.map_or(at, |n: u64| n.max(at)) ^ meta.len());
        }
    }
    newest
}

/// The references of library `enl` and its files' stamp: the first of its database files that reads.
#[cfg(not(target_arch = "wasm32"))]
fn read_library(enl: &str) -> Result<(Vec<Record>, u64), CmdError> {
    crate::file_access::check_read(enl).map_err(CmdError::Failed)?;
    let stamp = library_stamp(enl).ok_or_else(|| CmdError::Failed(format!("{enl}: the library file isn't there")))?;
    let mut why = String::from("its database wasn't found");
    for (db, wal) in turaword_reflib::enl::library_files(std::path::Path::new(enl)) {
        let Some(db) = db.to_str() else { continue };
        let Ok(main) = crate::io::read_file_capped(db, turaword_reflib::import::MAX_FILE as u64 * 4, "library") else { continue };
        let log = wal.to_str().and_then(|w| crate::io::read_file_capped(w, turaword_reflib::import::MAX_FILE as u64, "library log").ok());
        match turaword_reflib::enl::read_refs(&main, log.as_deref()) {
            Ok(records) => return Ok((records, stamp)),
            Err(e) => why = e,
        }
    }
    Err(CmdError::Failed(format!("{enl}: {why}")))
}

#[cfg(target_arch = "wasm32")]
fn read_library(_: &str) -> Result<(Vec<Record>, u64), CmdError> {
    Err(CmdError::Disabled("library files are read by the desktop app; import an XML or RIS export here".into()))
}

#[cfg(target_arch = "wasm32")]
fn library_stamp(_: &str) -> Option<u64> {
    None
}

/// Puts the records of the linked library at `path` into the user's library in place of the ones
/// it gave before.
fn take_linked(s: &mut Session, path: &str, records: Vec<Record>, stamp: u64) -> Value {
    let lib = Arc::make_mut(&mut s.reflib);
    let old = lib.linked.take().filter(|l| l.path == path).map(|l| l.numbers).unwrap_or_default();
    let removed = lib.remove(&old);
    let before: std::collections::HashSet<u32> = lib.records.iter().map(|r| r.rec_number).collect();
    let read = records.len();
    let added = lib.add(records);
    let numbers = lib.records.iter().map(|r| r.rec_number).filter(|n| !before.contains(n)).collect();
    lib.linked = Some(turaword_reflib::Linked { path: path.to_string(), stamp, numbers });
    json!({"path": path, "read": read, "added": added.added, "skipped": added.skipped, "replaced": removed, "total": lib.records.len()})
}

/// `endnote.linkLibrary`: read a library file directly and keep it linked.
fn link_library(s: &mut Session, v: &Value) -> CmdResult {
    let path = p::str(v, "path").ok_or_else(|| CmdError::Params("give `path`, the library's .enl file".into()))?.to_string();
    if !path.to_ascii_lowercase().ends_with(".enl") {
        return Err(CmdError::Params("`path` is a library file (.enl); for XML, RIS, PubMed or BibTeX exports use endnote.import".into()));
    }
    let (records, stamp) = read_library(&path)?;
    if records.is_empty() {
        return Err(CmdError::Failed(format!("{path}: the library holds no references")));
    }
    Ok(take_linked(s, &path, records, stamp))
}

/// `endnote.refreshLibrary`: read the linked library again when its files changed (or always,
/// with `force`).
fn refresh_library(s: &mut Session, v: &Value) -> CmdResult {
    let Some(linked) = s.reflib.linked.clone() else { return Ok(json!({"linked": false})) };
    let now = library_stamp(&linked.path);
    if now.is_none() {
        return Ok(json!({"linked": true, "path": linked.path, "missing": true, "refreshed": false}));
    }
    if now == Some(linked.stamp) && p::bool(v, "force") != Some(true) {
        return Ok(json!({"linked": true, "path": linked.path, "refreshed": false}));
    }
    let (records, stamp) = read_library(&linked.path)?;
    let mut out = take_linked(s, &linked.path, records, stamp);
    out["linked"] = json!(true);
    out["refreshed"] = json!(true);
    Ok(out)
}

/// `endnote.unlinkLibrary`: stop following the linked library; its references stay unless `remove`.
fn unlink_library(s: &mut Session, v: &Value) -> CmdResult {
    let lib = Arc::make_mut(&mut s.reflib);
    let Some(linked) = lib.linked.take() else { return Ok(json!({"linked": false})) };
    let removed = if p::bool(v, "remove") == Some(true) { lib.remove(&linked.numbers) } else { 0 };
    Ok(json!({"unlinked": linked.path, "removed": removed, "total": lib.records.len()}))
}

/// Whether a library file is linked, which, and when it was read.
pub fn linked_library(s: &Session) -> Option<&turaword_reflib::Linked> {
    s.reflib.linked.as_ref()
}

pub fn specs() -> Vec<CommandSpec> {
    const AT: &str = "References › Citations › EndNote";
    vec![
        CommandSpec::new("endnote.library", "Reference Library", AT, library)
            .params(r#"{"query"?: string (words to find in author, year, title, journal, keywords; `author:` `year:` `title:` `journal:` `keyword:` narrow a word), "limit"?: number, "includeDocument"?: bool} → {"total", "matches", "records": [{"id", "author", "authors", "year", "title", "journal", "type"}], "document": the matching references cited in the document but not in the library}"#)
            .pure(),
        CommandSpec::new("endnote.import", "Import References", AT, import)
            .params(r#"{"path"?: file, "text"?: its contents, "format"?: "auto|xml (EndNote XML)|ris|nbib (PubMed/MEDLINE)|bib (BibTeX)"} → {"format", "added", "skipped" (already in the library), "total"}; into the user's library, not the document"#)
            .pure(),
        CommandSpec::new("endnote.linkLibrary", "Open Reference Library", AT, link_library)
            .params(r#"{"path": an EndNote library file (.enl, with its .Data folder beside it)} → {"path", "read", "added", "skipped", "replaced", "total"}; read only, the library file is never changed; kept linked and read again when it changes (endnote.refreshLibrary)"#)
            .pure(),
        CommandSpec::new("endnote.refreshLibrary", "Refresh Reference Library", AT, refresh_library)
            .params(r#"{"force"?: bool} → {"linked", "path", "refreshed", "missing"?: the file is gone, …endnote.linkLibrary's counts when read}"#)
            .pure(),
        CommandSpec::new("endnote.unlinkLibrary", "Unlink Reference Library", AT, unlink_library)
            .params(r#"{"remove"?: bool (also take its references out of the library)}"#)
            .pure(),
        CommandSpec::new("endnote.libraryRemove", "Remove References", AT, library_remove).params(r#"{"ids": [record numbers]} or {"all": true}"#).pure(),
        CommandSpec::new("endnote.insertCitation", "Insert Citation", AT, insert_citation)
            .params(r#"{"ids"?: [record numbers], "items"?: [{"id", "prefix"?, "suffix"?, "pages"?, "excludeAuthor"?, "excludeYear"?, "authorYear"?, "hidden"?}], "records"?: [whole records]} — at the caret (in a citation: added to it); formatted at once with instant formatting on, else inserted typed ({Author, Year #id})"#),
        CommandSpec::new("endnote.citations", "Citations", AT, list_citations)
            .params(r#"{"index"?: number} → {"current": the citation at the caret, "citations": [{"index", "text", "items": [{"id", "author", "year", "title", "prefix", "suffix", "pages", "excludeAuthor", "excludeYear", "authorYear", "hidden"}]}]}"#)
            .pure(),
        CommandSpec::new("endnote.editCitation", "Edit & Manage Citations", AT, edit_citation)
            .params(r#"{"index"?: number (default: the citation at the caret), "items": [{"id", "prefix"?, "suffix"?, "pages"?, "excludeAuthor"?, "excludeYear"?, "authorYear"?, "hidden"?}] in order (left out: removed; empty: the citation goes)}"#)
            .when(has_citations),
        CommandSpec::new("endnote.style", "Citation Style", AT, set_style).params(
            r#"{"style": "Vancouver|AMA 11th|NLM|APA 7th|Harvard|Chicago 17th Author-Date|Nature|Numbered (superscript)|Numbered [brackets]"} — updates the citations"#,
        ),
        CommandSpec::new("endnote.styles", "Citation Styles", AT, styles).params(r#"{} → {"styles": [{"name", "numbered", "superscript"}]}"#).pure(),
        CommandSpec::new("endnote.update", "Update Citations and Bibliography", AT, |s, _| update_result(s))
            .params(r#"{} → {"citations", "references", "unmatched": typed citations that matched nothing, "style"}"#),
        CommandSpec::new("endnote.instantFormatting", "Instant Formatting", AT, instant).params(r#"{"on"?: bool} (no value: read it)"#),
        CommandSpec::new("endnote.unformat", "Convert to Unformatted Citations", AT, unformat).when(has_citations),
        CommandSpec::new("endnote.plainText", "Convert to Plain Text", AT, plain_text).when(has_citations),
        CommandSpec::new("endnote.bibliographyLayout", "Configure Bibliography", AT, bibliography_layout).params(
            r#"{"title"?, "font"?, "size"?: points (0: the text's), "firstIndent"?, "hangingIndent"?: points, "lineSpacing"?: multiple, "spaceAfter"?: points, "startNumber"?, "style"?} → the layout"#,
        ),
        CommandSpec::new("endnote.layout", "Bibliography Layout", AT, get_layout).pure(),
        CommandSpec::new("endnote.travelingLibrary", "Document References", AT, traveling).params(r#"{} → {"records": the references the document's citations carry}"#).pure(),
        CommandSpec::new("endnote.exportTraveling", "Export to EndNote", AT, export_traveling)
            .params(r#"{"path"?: file to write (EndNote XML, for EndNote's File › Import), "addToLibrary"?: bool} → {"records", "addedToLibrary", "xml" when no path}"#)
            .pure(),
    ]
}

#[cfg(test)]
mod tests;
