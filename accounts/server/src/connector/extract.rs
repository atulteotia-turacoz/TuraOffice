//! Plain text from Office files, for Claude to read: a `.docx`'s paragraphs (headings marked with
//! `#`, list items with `-`), tables (rows as `| a | b |`) and comments; a `.pptx`'s slides in
//! order with their titles, text and speaker notes; an `.xlsx`'s sheets as tab-separated rows (at
//! most [`MAX_ROWS`] rows and [`MAX_COLS`] columns each).
//!
//! The files come from people's shared documents: every part read from the zip is limited to
//! [`MAX_PART`] bytes, so a crafted file can't make the server inflate gigabytes.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

/// The largest part of a file read, uncompressed.
pub const MAX_PART: u64 = 64 * 1024 * 1024;
/// The most rows of one sheet given.
pub const MAX_ROWS: usize = 1000;
/// The most columns of one sheet given.
pub const MAX_COLS: usize = 100;

/// Why a file's text can't be had.
#[derive(Debug, PartialEq, Eq)]
pub enum ExtractError {
    /// Not a zip, or a part is missing or broken.
    NotOffice(String),
    /// A part is larger than [`MAX_PART`].
    TooLarge,
}

impl std::fmt::Display for ExtractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExtractError::NotOffice(why) => write!(f, "the file can't be read as an Office document ({why})"),
            ExtractError::TooLarge => write!(f, "a part of the file is too large to read"),
        }
    }
}

type Zip = zip::ZipArchive<Cursor<Vec<u8>>>;

fn open(bytes: Vec<u8>) -> Result<Zip, ExtractError> {
    zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| ExtractError::NotOffice(e.to_string()))
}

/// The part `name` as text, `None` when the file has no such part.
fn part(z: &mut Zip, name: &str) -> Result<Option<String>, ExtractError> {
    let mut f = match z.by_name(name) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(ExtractError::NotOffice(e.to_string())),
    };
    if f.size() > MAX_PART {
        return Err(ExtractError::TooLarge);
    }
    let mut buf = Vec::new();
    (&mut f).take(MAX_PART + 1).read_to_end(&mut buf).map_err(|e| ExtractError::NotOffice(e.to_string()))?;
    if buf.len() as u64 > MAX_PART {
        return Err(ExtractError::TooLarge);
    }
    let text = String::from_utf8_lossy(&buf);
    Ok(Some(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string()))
}

fn required(z: &mut Zip, name: &str) -> Result<String, ExtractError> {
    part(z, name)?.ok_or_else(|| ExtractError::NotOffice(format!("{name} is missing")))
}

/// A tag's name without its namespace prefix.
fn local(e: &BytesStart<'_>) -> String {
    let q = e.name().0;
    q.rsplit(':').next().unwrap_or(q).to_string()
}

fn end_local(q: &str) -> &str {
    q.rsplit(':').next().unwrap_or(q)
}

/// The value of attribute `name`: exactly so named (`w:val`), else (for a prefixed name) one with
/// another prefix and the same local name, as files written with other prefixes have.
fn attr(e: &BytesStart<'_>, name: &str) -> Option<String> {
    let all: Vec<_> = e.attributes().with_checks(false).flatten().collect();
    let found = all
        .iter()
        .find(|a| a.key.0 == name)
        .or_else(|| name.split_once(':').and_then(|(_, l)| all.iter().find(|a| a.key.0.split_once(':').is_some_and(|(_, al)| al == l))))?;
    found.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok().map(|v| v.into_owned())
}

/// The text of an entity or character reference (`amp`, `#x41`).
fn reference(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        n => {
            let n = n.strip_prefix('#')?;
            let code = match n.strip_prefix('x').or_else(|| n.strip_prefix('X')) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => n.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

/// One step of reading XML: a start (or empty) tag, an end tag, or text.
enum Step {
    Start(BytesStart<'static>, bool),
    End(String),
    Text(String),
    Eof,
}

struct Xml<'a> {
    r: Reader<&'a [u8]>,
}

impl<'a> Xml<'a> {
    fn new(s: &'a str) -> Xml<'a> {
        Xml { r: Reader::from_str(s) }
    }

    fn next(&mut self) -> Result<Step, ExtractError> {
        loop {
            let ev = self.r.read_event().map_err(|e| ExtractError::NotOffice(format!("XML: {e}")))?;
            return Ok(match ev {
                Event::Start(e) => Step::Start(e.into_owned(), false),
                Event::Empty(e) => Step::Start(e.into_owned(), true),
                Event::End(e) => Step::End(end_local(e.name().0).to_string()),
                Event::Text(t) => Step::Text(t.xml10_content().into_owned()),
                Event::CData(t) => Step::Text(t.xml10_content().into_owned()),
                Event::GeneralRef(r) => match reference(&r) {
                    Some(c) => Step::Text(c.to_string()),
                    None => continue,
                },
                Event::Eof => Step::Eof,
                _ => continue,
            });
        }
    }
}

/// The relationships of a part: id → target, resolved against `dir` (`ppt/`), and type.
fn relationships(xml: &str, dir: &str) -> Result<HashMap<String, (String, String)>, ExtractError> {
    let mut out = HashMap::new();
    let mut x = Xml::new(xml);
    loop {
        match x.next()? {
            Step::Start(e, _) if local(&e) == "Relationship" => {
                if let (Some(id), Some(target)) = (attr(&e, "Id"), attr(&e, "Target")) {
                    let kind = attr(&e, "Type").unwrap_or_default();
                    out.insert(id, (resolve(dir, &target), kind));
                }
            }
            Step::Eof => return Ok(out),
            _ => {}
        }
    }
}

/// A relationship target as a path in the zip: `slides/slide1.xml` in `ppt/` is
/// `ppt/slides/slide1.xml`, `../notesSlides/n.xml` in `ppt/slides/` is `ppt/notesSlides/n.xml`,
/// `/xl/a.xml` is `xl/a.xml`.
fn resolve(dir: &str, target: &str) -> String {
    let mut parts: Vec<&str> = if target.starts_with('/') { Vec::new() } else { dir.split('/').filter(|p| !p.is_empty()).collect() };
    for p in target.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// The text of a document file: which kind is told by `app` (`turaword`, `turappt`, `turaexcel`).
pub fn text_of(app: &str, bytes: Vec<u8>) -> Result<String, ExtractError> {
    match app {
        "turappt" => pptx(bytes),
        "turaexcel" => xlsx(bytes),
        _ => docx(bytes),
    }
}

// .docx

/// Heading levels by style id, from `word/styles.xml`: a style named `heading N` or `Title`, or one
/// with an outline level.
fn heading_styles(xml: &str) -> Result<HashMap<String, usize>, ExtractError> {
    let mut out = HashMap::new();
    let mut x = Xml::new(xml);
    let mut current: Option<String> = None;
    loop {
        match x.next()? {
            Step::Start(e, _) => match local(&e).as_str() {
                "style" => current = attr(&e, "w:styleId"),
                "name" => {
                    if let (Some(id), Some(name)) = (&current, attr(&e, "w:val")) {
                        let n = name.to_ascii_lowercase();
                        if n == "title" {
                            out.insert(id.clone(), 1);
                        } else if let Some(level) = n.strip_prefix("heading ").and_then(|l| l.trim().parse::<usize>().ok()) {
                            out.insert(id.clone(), level.clamp(1, 6));
                        }
                    }
                }
                "outlineLvl" => {
                    if let (Some(id), Some(level)) = (&current, attr(&e, "w:val").and_then(|v| v.parse::<usize>().ok())) {
                        out.entry(id.clone()).or_insert((level + 1).clamp(1, 6));
                    }
                }
                _ => {}
            },
            Step::End(n) if n == "style" => current = None,
            Step::Eof => return Ok(out),
            _ => {}
        }
    }
}

/// The level of a heading style id when styles.xml doesn't say (`Heading2`, `Title`).
fn heading_by_id(id: &str) -> Option<usize> {
    let l = id.to_ascii_lowercase();
    if l == "title" {
        return Some(1);
    }
    l.strip_prefix("heading").and_then(|n| n.trim().parse::<usize>().ok()).map(|n| n.clamp(1, 6))
}

#[derive(Default)]
struct Para {
    text: String,
    style: Option<String>,
    outline: Option<usize>,
    list: bool,
}

#[derive(Default)]
struct Table {
    rows: Vec<Vec<String>>,
    row: Vec<String>,
    cell: Vec<String>,
}

fn cell_text(s: &str) -> String {
    s.replace(['|', '\n', '\t'], " ").trim().to_string()
}

fn render_table(rows: &[Vec<String>]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        out.push(format!("| {} |", r.iter().map(|c| cell_text(c)).collect::<Vec<_>>().join(" | ")));
        if i == 0 && rows.len() > 1 {
            out.push(format!("|{}", " --- |".repeat(r.len().max(1))));
        }
    }
    out
}

/// The paragraphs and tables of a WordprocessingML body (document.xml, comments.xml).
fn word_body(xml: &str, headings: &HashMap<String, usize>) -> Result<Vec<String>, ExtractError> {
    let mut out: Vec<String> = Vec::new();
    let mut paras: Vec<Para> = Vec::new();
    let mut tables: Vec<Table> = Vec::new();
    let (mut in_t, mut runs) = (false, 0usize);
    let mut x = Xml::new(xml);
    loop {
        match x.next()? {
            Step::Start(e, empty) => {
                let name = local(&e);
                match name.as_str() {
                    "p" if !empty => paras.push(Para::default()),
                    "p" => emit(&mut out, &mut tables, String::new()),
                    "pStyle" => {
                        if let Some(p) = paras.last_mut() {
                            p.style = attr(&e, "w:val");
                        }
                    }
                    "outlineLvl" => {
                        if let Some(p) = paras.last_mut() {
                            p.outline = attr(&e, "w:val").and_then(|v| v.parse::<usize>().ok()).map(|l| (l + 1).clamp(1, 6));
                        }
                    }
                    "numPr" => {
                        if let Some(p) = paras.last_mut() {
                            p.list = true;
                        }
                    }
                    "r" if !empty => runs += 1,
                    "t" if !empty => in_t = true,
                    "tab" if runs > 0 => push(&mut paras, "\t"),
                    "br" | "cr" if runs > 0 => push(&mut paras, "\n"),
                    "noBreakHyphen" => push(&mut paras, "-"),
                    "tbl" if !empty => tables.push(Table::default()),
                    "tr" if !empty => {
                        if let Some(t) = tables.last_mut() {
                            t.row.clear();
                        }
                    }
                    "tc" if !empty => {
                        if let Some(t) = tables.last_mut() {
                            t.cell.clear();
                        }
                    }
                    _ => {}
                }
            }
            Step::End(name) => match name.as_str() {
                "t" => in_t = false,
                "r" => runs = runs.saturating_sub(1),
                "p" => {
                    if let Some(p) = paras.pop() {
                        let level = p.outline.or_else(|| p.style.as_deref().and_then(|s| headings.get(s).copied().or_else(|| heading_by_id(s))));
                        let text = p.text.trim_end().to_string();
                        let line = match level {
                            Some(l) if !text.is_empty() => format!("{} {text}", "#".repeat(l)),
                            _ if p.list && !text.is_empty() => format!("- {text}"),
                            _ => text,
                        };
                        emit(&mut out, &mut tables, line);
                    }
                }
                "tc" => {
                    if let Some(t) = tables.last_mut() {
                        let cell = t.cell.iter().filter(|c| !c.is_empty()).cloned().collect::<Vec<_>>().join(" ");
                        t.row.push(cell);
                        t.cell.clear();
                    }
                }
                "tr" => {
                    if let Some(t) = tables.last_mut() {
                        let row = std::mem::take(&mut t.row);
                        t.rows.push(row);
                    }
                }
                "tbl" => {
                    if let Some(t) = tables.pop() {
                        let lines = render_table(&t.rows);
                        match tables.last_mut() {
                            // A table in a table cell: its rows go into that cell's text.
                            Some(outer) => outer.cell.push(lines.join(" ")),
                            None => {
                                out.extend(lines);
                                out.push(String::new());
                            }
                        }
                    }
                }
                _ => {}
            },
            Step::Text(t) if in_t => push(&mut paras, &t),
            Step::Text(_) => {}
            Step::Eof => break,
        }
    }
    Ok(out)
}

fn push(paras: &mut [Para], s: &str) {
    if let Some(p) = paras.last_mut() {
        p.text.push_str(s);
    }
}

/// A finished paragraph goes into the table cell it is in, or the output.
fn emit(out: &mut Vec<String>, tables: &mut [Table], line: String) {
    match tables.last_mut() {
        Some(t) => t.cell.push(line),
        None => out.push(line),
    }
}

/// Lines with runs of blank lines squeezed to one, trimmed at both ends.
fn squeeze(lines: Vec<String>) -> String {
    let mut out = String::new();
    let mut blank = true;
    for l in lines {
        let empty = l.trim().is_empty();
        if empty && blank {
            continue;
        }
        out.push_str(if empty { "" } else { &l });
        out.push('\n');
        blank = empty;
    }
    out.trim_end().to_string()
}

fn docx(bytes: Vec<u8>) -> Result<String, ExtractError> {
    let mut z = open(bytes)?;
    let headings = match part(&mut z, "word/styles.xml")? {
        Some(s) => heading_styles(&s)?,
        None => HashMap::new(),
    };
    let body = required(&mut z, "word/document.xml")?;
    let mut text = squeeze(word_body(&body, &headings)?);
    if let Some(c) = part(&mut z, "word/comments.xml")? {
        let comments = comments(&c)?;
        if !comments.is_empty() {
            text.push_str("\n\nComments:\n");
            text.push_str(&comments.join("\n"));
        }
    }
    Ok(text)
}

/// `- Author: text` for each comment.
fn comments(xml: &str) -> Result<Vec<String>, ExtractError> {
    let mut out = Vec::new();
    let mut x = Xml::new(xml);
    let mut author: Option<String> = None;
    let mut text = String::new();
    let mut in_t = false;
    loop {
        match x.next()? {
            Step::Start(e, empty) => match local(&e).as_str() {
                "comment" if !empty => {
                    author = attr(&e, "w:author");
                    text.clear();
                }
                "t" if !empty => in_t = true,
                "p" if !text.is_empty() => text.push(' '),
                _ => {}
            },
            Step::End(n) => match n.as_str() {
                "t" => in_t = false,
                "comment" => {
                    let who = author.take().filter(|a| !a.trim().is_empty()).unwrap_or_else(|| "Someone".into());
                    out.push(format!("- {who}: {}", text.split_whitespace().collect::<Vec<_>>().join(" ")));
                }
                _ => {}
            },
            Step::Text(t) if in_t => text.push_str(&t),
            Step::Eof => return Ok(out),
            _ => {}
        }
    }
}

// .pptx

#[derive(Default)]
struct Slide {
    title: Vec<String>,
    body: Vec<String>,
}

/// The title and body paragraphs of a slide (or notes page). Placeholders of type `skip` are left
/// out (slide numbers, dates, footers).
fn slide_text(xml: &str, skip: &[&str]) -> Result<Slide, ExtractError> {
    let mut s = Slide::default();
    // For each open shape: (is a title, is skipped).
    let mut shapes: Vec<(bool, bool)> = Vec::new();
    let mut para: Option<String> = None;
    let mut in_t = false;
    let mut x = Xml::new(xml);
    loop {
        match x.next()? {
            Step::Start(e, empty) => match local(&e).as_str() {
                "sp" if !empty => shapes.push((false, false)),
                "ph" => {
                    let kind = attr(&e, "type").unwrap_or_default();
                    if let Some(top) = shapes.last_mut() {
                        top.0 = kind == "title" || kind == "ctrTitle";
                        top.1 = skip.contains(&kind.as_str());
                    }
                }
                "p" if !empty => para = Some(String::new()),
                "t" if !empty => in_t = true,
                "br" => {
                    if let Some(p) = para.as_mut() {
                        p.push(' ');
                    }
                }
                _ => {}
            },
            Step::End(n) => match n.as_str() {
                "t" => in_t = false,
                "sp" => {
                    shapes.pop();
                }
                "p" => {
                    if let Some(p) = para.take() {
                        let p = p.trim().to_string();
                        let (title, skipped) = shapes.last().copied().unwrap_or((false, false));
                        if !p.is_empty() && !skipped {
                            if title { s.title.push(p) } else { s.body.push(p) }
                        }
                    }
                }
                _ => {}
            },
            Step::Text(t) if in_t => {
                if let Some(p) = para.as_mut() {
                    p.push_str(&t);
                }
            }
            Step::Eof => return Ok(s),
            _ => {}
        }
    }
}

/// The slides' parts in presentation order.
fn slide_parts(z: &mut Zip) -> Result<Vec<String>, ExtractError> {
    let pres = required(z, "ppt/presentation.xml")?;
    let rels = relationships(&part(z, "ppt/_rels/presentation.xml.rels")?.unwrap_or_default(), "ppt")?;
    let mut out = Vec::new();
    let mut x = Xml::new(&pres);
    loop {
        match x.next()? {
            Step::Start(e, _) if local(&e) == "sldId" => {
                if let Some((target, _)) = attr(&e, "r:id").and_then(|id| rels.get(&id)) {
                    out.push(target.clone());
                }
            }
            Step::Eof => break,
            _ => {}
        }
    }
    if out.is_empty() {
        // No list: the slide parts by number.
        let mut found: Vec<(u32, String)> = z
            .file_names()
            .flatten()
            .filter_map(|n| {
                n.strip_prefix("ppt/slides/slide").and_then(|r| r.strip_suffix(".xml")).and_then(|d| d.parse().ok()).map(|d| (d, n.to_string()))
            })
            .collect();
        found.sort();
        out = found.into_iter().map(|(_, n)| n).collect();
    }
    Ok(out)
}

fn pptx(bytes: Vec<u8>) -> Result<String, ExtractError> {
    let mut z = open(bytes)?;
    let mut out = Vec::new();
    for (i, path) in slide_parts(&mut z)?.iter().enumerate() {
        let Some(xml) = part(&mut z, path)? else { continue };
        let s = slide_text(&xml, &["sldNum", "dt", "ftr", "hdr"])?;
        let title = s.title.join(" ");
        out.push(if title.is_empty() { format!("## Slide {}", i + 1) } else { format!("## Slide {}: {title}", i + 1) });
        out.extend(s.body);
        // The notes page, through the slide's relationships.
        let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
        let rels_path = format!("{dir}/_rels/{file}.rels");
        if let Some(rels) = part(&mut z, &rels_path)? {
            let notes = relationships(&rels, dir)?.into_values().find(|(_, kind)| kind.ends_with("/notesSlide")).map(|(t, _)| t);
            if let Some(xml) = match notes {
                Some(n) => part(&mut z, &n)?,
                None => None,
            } {
                let n = slide_text(&xml, &["sldNum", "dt", "ftr", "hdr", "sldImg"])?;
                let notes = n.title.into_iter().chain(n.body).collect::<Vec<_>>().join("\n");
                if !notes.is_empty() {
                    out.push(format!("Notes: {notes}"));
                }
            }
        }
        out.push(String::new());
    }
    Ok(squeeze(out))
}

// .xlsx

/// The shared strings: each `si`'s text runs joined, phonetic hints left out.
fn shared_strings(xml: &str) -> Result<Vec<String>, ExtractError> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    let (mut in_t, mut phonetic) = (false, 0usize);
    let mut x = Xml::new(xml);
    loop {
        match x.next()? {
            Step::Start(e, empty) => match local(&e).as_str() {
                "si" if !empty => cur = Some(String::new()),
                "si" => out.push(String::new()),
                "rPh" if !empty => phonetic += 1,
                "t" if !empty => in_t = true,
                _ => {}
            },
            Step::End(n) => match n.as_str() {
                "si" => out.push(cur.take().unwrap_or_default()),
                "rPh" => phonetic = phonetic.saturating_sub(1),
                "t" => in_t = false,
                _ => {}
            },
            Step::Text(t) if in_t && phonetic == 0 => {
                if let Some(c) = cur.as_mut() {
                    c.push_str(&t);
                }
            }
            Step::Eof => return Ok(out),
            _ => {}
        }
    }
}

/// The zero-based column of a cell reference (`C7` → 2).
fn column(r: &str) -> Option<usize> {
    let letters: String = r.chars().take_while(char::is_ascii_alphabetic).collect();
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let mut n = 0usize;
    for c in letters.chars() {
        n = n * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1);
    }
    Some(n - 1)
}

/// A column's letters (2 → `C`).
pub fn column_name(mut n: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(char::from(b'A' + u8::try_from(n % 26).unwrap_or(0)));
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    s.iter().rev().collect()
}

struct Sheet {
    /// (row number from 1, cells by column).
    rows: Vec<(usize, Vec<(usize, String)>)>,
    /// Rows seen in all (more than given when capped).
    total_rows: usize,
    max_col: usize,
}

fn sheet(xml: &str, strings: &[String]) -> Result<Sheet, ExtractError> {
    let mut s = Sheet { rows: Vec::new(), total_rows: 0, max_col: 0 };
    let mut row: Option<(usize, Vec<(usize, String)>)> = None;
    // The open cell: (column, type), its value and formula.
    let mut cell: Option<(usize, String)> = None;
    let (mut value, mut formula, mut inline) = (String::new(), String::new(), String::new());
    let mut in_v = false;
    let mut in_f = false;
    let mut in_t = false;
    let mut x = Xml::new(xml);
    let mut next_row = 1usize;
    loop {
        match x.next()? {
            Step::Start(e, empty) => match local(&e).as_str() {
                "row" => {
                    let n = attr(&e, "r").and_then(|r| r.parse::<usize>().ok()).unwrap_or(next_row);
                    next_row = n + 1;
                    if !empty {
                        row = Some((n, Vec::new()));
                    }
                }
                "c" if !empty => {
                    let col = attr(&e, "r").and_then(|r| column(&r)).unwrap_or_else(|| row.as_ref().map_or(0, |r| r.1.len()));
                    cell = Some((col, attr(&e, "t").unwrap_or_default()));
                    value.clear();
                    formula.clear();
                    inline.clear();
                }
                "v" if !empty => in_v = true,
                "f" if !empty => in_f = true,
                "t" if !empty => in_t = true,
                _ => {}
            },
            Step::End(n) => match n.as_str() {
                "v" => in_v = false,
                "f" => in_f = false,
                "t" => in_t = false,
                "c" => {
                    if let (Some((col, kind)), Some(r)) = (cell.take(), row.as_mut()) {
                        let shown = match kind.as_str() {
                            "s" => value.trim().parse::<usize>().ok().and_then(|i| strings.get(i)).cloned().unwrap_or_default(),
                            "inlineStr" => inline.clone(),
                            "b" => {
                                if value.trim() == "1" {
                                    "TRUE".into()
                                } else {
                                    "FALSE".into()
                                }
                            }
                            _ if value.is_empty() && !formula.is_empty() => format!("={formula}"),
                            _ => value.clone(),
                        };
                        if !shown.is_empty() && col < MAX_COLS {
                            s.max_col = s.max_col.max(col + 1);
                            r.1.push((col, shown.replace(['\t', '\n', '\r'], " ")));
                        }
                    }
                }
                "row" => {
                    if let Some(r) = row.take()
                        && !r.1.is_empty()
                    {
                        s.total_rows += 1;
                        if s.rows.len() < MAX_ROWS {
                            s.rows.push(r);
                        }
                    }
                }
                _ => {}
            },
            Step::Text(t) => {
                if in_v {
                    value.push_str(&t);
                } else if in_f {
                    formula.push_str(&t);
                } else if in_t && cell.is_some() {
                    inline.push_str(&t);
                }
            }
            Step::Eof => return Ok(s),
        }
    }
}

fn xlsx(bytes: Vec<u8>) -> Result<String, ExtractError> {
    let mut z = open(bytes)?;
    let book = required(&mut z, "xl/workbook.xml")?;
    let rels = relationships(&part(&mut z, "xl/_rels/workbook.xml.rels")?.unwrap_or_default(), "xl")?;
    let strings = match part(&mut z, "xl/sharedStrings.xml")? {
        Some(s) => shared_strings(&s)?,
        None => Vec::new(),
    };
    let mut sheets = Vec::new();
    let mut x = Xml::new(&book);
    loop {
        match x.next()? {
            Step::Start(e, _) if local(&e) == "sheet" => {
                let name = attr(&e, "name").unwrap_or_else(|| format!("Sheet{}", sheets.len() + 1));
                let hidden = attr(&e, "state").is_some_and(|s| s != "visible");
                if let Some((target, _)) = attr(&e, "r:id").and_then(|id| rels.get(&id)) {
                    sheets.push((name, hidden, target.clone()));
                }
            }
            Step::Eof => break,
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (name, hidden, path) in sheets {
        let Some(xml) = part(&mut z, &path)? else { continue };
        let s = sheet(&xml, &strings)?;
        let cols = if s.max_col == 0 { String::new() } else { format!(", columns A–{}", column_name(s.max_col - 1)) };
        let shown =
            if s.total_rows > s.rows.len() { format!("; the first {} of {} rows with data", s.rows.len(), s.total_rows) } else { String::new() };
        out.push(format!(
            "## Sheet: {name}{} ({} rows with data{cols}{shown}; tab-separated from column A, numbers and dates as stored)",
            if hidden { " (hidden)" } else { "" },
            s.total_rows
        ));
        let mut last = 0usize;
        for (n, cells) in &s.rows {
            let gap = n.saturating_sub(last + 1);
            if last > 0 && gap > 0 {
                if gap <= 3 {
                    out.extend(std::iter::repeat_n(String::new(), gap));
                } else {
                    out.push(format!("[rows {}–{} empty]", last + 1, n - 1));
                }
            }
            last = *n;
            let width = cells.iter().map(|(c, _)| c + 1).max().unwrap_or(0);
            let mut line = vec![String::new(); width];
            for (c, v) in cells {
                line[*c].clone_from(v);
            }
            out.push(line.join("\t"));
        }
        out.push(String::new());
    }
    Ok(out.join("\n").trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_resolve_inside_the_package() {
        assert_eq!(resolve("ppt", "slides/slide1.xml"), "ppt/slides/slide1.xml");
        assert_eq!(resolve("ppt/slides", "../notesSlides/notesSlide1.xml"), "ppt/notesSlides/notesSlide1.xml");
        assert_eq!(resolve("xl", "/xl/worksheets/sheet1.xml"), "xl/worksheets/sheet1.xml");
        assert_eq!(resolve("xl", "../../../etc/passwd"), "etc/passwd");
    }

    #[test]
    fn columns_and_references() {
        assert_eq!((column("A1"), column("C7"), column("AA10"), column("7")), (Some(0), Some(2), Some(26), None));
        assert_eq!((column_name(0), column_name(25), column_name(26), column_name(701)), ("A".into(), "Z".into(), "AA".into(), "ZZ".into()));
        assert_eq!((reference("amp"), reference("#x41"), reference("#66"), reference("nbsp")), (Some('&'), Some('A'), Some('B'), None));
    }

    #[test]
    fn not_a_zip_is_an_error() {
        assert!(matches!(text_of("turaword", b"plain text".to_vec()), Err(ExtractError::NotOffice(_))));
    }
}
