//! File › New › Template builder, and Make a template from this document.
//!
//! The builder makes a Word template from a few choices: a name and client, colours and fonts
//! (they drive the theme and the heading, title, subtitle, caption and table styles), page size
//! and margins, a logo in the header (on the first page only or on every page), a footer with a
//! confidentiality line, a document code and page numbers, a cover page whose title, subtitle,
//! version, date and author are content controls, numbered headings, and optional starter
//! content for common medical writing documents. It is built with the app's own commands in a
//! scratch session, so what it makes is what those commands make, and opens as a new document;
//! with `path` it is also saved there as a .dotx.
//!
//! Make a template from this document keeps the active document's styles, theme, numbering,
//! headers and footers, page setup and building blocks, and its cover page when it has one, and
//! (by default) leaves the rest of the body out.
//!
//! Nothing here holds any organisation's branding: colours, fonts, logo and wording all come
//! from the person building the template.

use std::sync::Arc;

use serde_json::{Value, json};
use turaword_doc::edit::Fragment;
use turaword_doc::props::{CharProps, Rgb};
use turaword_doc::{Block, Document, Paragraph, PartKind, Path, Pos, StoryRef, Table, para_block};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// Longest name, client, line of text or path taken from params.
const MAX_TEXT: usize = 1000;
/// Largest logo taken, in bytes of base64.
const MAX_LOGO_B64: usize = 16 << 20;

/// The starter content a template can begin with.
pub const STARTERS: &[(&str, &str)] = &[
    ("none", "None"),
    ("csr", "Clinical study report"),
    ("imrad", "Publication manuscript (IMRaD)"),
    ("minutes", "Meeting minutes"),
    ("abstract", "Abstract"),
    ("slideSummary", "Slide-to-document summary"),
];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("file.buildTemplate", "Template Builder", "File › New", build).params(
            r#"{"name": string, "client"?: string, "category"?: string, "colors"?: {"primary"?: "RRGGBB", "secondary"?: "RRGGBB", "accent"?: "RRGGBB"}, "fonts"?: {"heading"?: string, "body"?: string}, "page"?: {"size"?: "A4|Letter|…", "margins"?: pt}, "logo"?: {"data": base64 PNG or JPEG | "path": picture file, "width"?: pt (default 110), "pages"?: "first|all" (default first), "align"?: "left|center|right" (default right)}, "header"?: string (text in the running header), "footer"?: {"confidentiality"?: string, "documentCode"?: string, "pageNumbers"?: bool (default true)}, "cover"?: bool (default true; title, subtitle, version, date and author content controls), "headingNumbers"?: bool, "tableStyle"?: bool (default true), "starter"?: "none|csr|imrad|minutes|abstract|slideSummary", "path"?: string (also save it there as a .dotx)} → a new document holding the template: {"document": id, "path"?: string, "starter": string}"#,
        ),
        CommandSpec::new("file.templateFromDocument", "Make a Template from This Document", "File › New", from_document).params(
            r#"{"stripBody"?: bool (default true: leave the body out, keeping a cover page that ends in a page break), "path"?: string (also save it there as a .dotx)} → a new document holding the template: {"document": id, "path"?: string, "coverKept": bool}"#,
        ),
    ]
}

fn text_param(v: &Value, key: &str) -> Result<Option<String>, CmdError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(t)) if t.len() > MAX_TEXT || t.chars().any(|c| c.is_control() && c != '\t') => {
            Err(CmdError::Params(format!("`{key}` is too long or holds control characters")))
        }
        Some(Value::String(t)) => Ok(Some(t.trim().to_string()).filter(|t| !t.is_empty())),
        Some(_) => Err(CmdError::Params(format!("`{key}` must be a string"))),
    }
}

fn color_param(v: &Value, key: &str) -> Result<Option<Rgb>, CmdError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(c)) => {
            Rgb::parse(c.trim().trim_start_matches('#')).map(Some).ok_or_else(|| CmdError::Params(format!("`{key}` must be a colour as RRGGBB")))
        }
        Some(_) => Err(CmdError::Params(format!("`{key}` must be a colour as RRGGBB"))),
    }
}

fn hex(c: Rgb) -> String {
    format!("{:02X}{:02X}{:02X}", c.0, c.1, c.2)
}

/// `c` mixed with white: `keep` of the colour (0..=1).
fn tint(c: Rgb, keep: f32) -> Rgb {
    let mix = |x: u8| (f32::from(x) * keep + 255.0 * (1.0 - keep)).round().clamp(0.0, 255.0) as u8;
    Rgb(mix(c.0), mix(c.1), mix(c.2))
}

/// The save path for `path`: a template name keeps its extension, anything else gets `.dotx`.
fn template_path(path: &str) -> Result<String, CmdError> {
    let path = path.trim();
    if path.is_empty() || path.len() > 32 * 1024 {
        return Err(CmdError::Params("`path` is empty or too long".into()));
    }
    Ok(if super::user_templates::is_template_name(path) { path.to_string() } else { format!("{path}.dotx") })
}

/// Opens `doc` as a new document; with `path`, saves it there first and makes that its file.
fn open_built(s: &mut Session, doc: Document, path: Option<&str>) -> Result<Value, CmdError> {
    let saved = match path {
        Some(p) => {
            let p = template_path(p)?;
            crate::io::save_path(std::path::Path::new(&p), &doc).map_err(CmdError::Failed)?;
            Some(p)
        }
        None => None,
    };
    let id = s.add_document(doc);
    match &saved {
        Some(p) => {
            s.path = Some(p.into());
            s.dirty = false;
        }
        None => s.dirty = true,
    }
    Ok(json!({"document": id, "path": saved}))
}

// ---------------------------------------------------------------------------------------------
// The builder

/// What a paragraph of the built document is.
struct Line {
    style: &'static str,
    text: String,
    /// A content control at the paragraph's end: (kind, tag, title, placeholder).
    control: Option<(&'static str, &'static str, &'static str, &'static str)>,
}

fn line(style: &'static str, text: &str) -> Line {
    Line { style, text: text.to_string(), control: None }
}

fn control(style: &'static str, label: &str, kind: &'static str, tag: &'static str, title: &'static str, placeholder: &'static str) -> Line {
    Line { style, text: label.to_string(), control: Some((kind, tag, title, placeholder)) }
}

/// The cover page: title, subtitle, version, date and author, each a content control.
fn cover_lines() -> Vec<Line> {
    vec![
        control("Title", "", "text", "title", "Title", "Document title"),
        control("Subtitle", "", "text", "subtitle", "Subtitle", "Document subtitle"),
        line("Normal", ""),
        control("Normal", "Version: ", "text", "version", "Version", "1.0"),
        control("Normal", "Date: ", "date", "date", "Date", "Choose a date"),
        control("Normal", "Author: ", "text", "author", "Author", "Author name"),
    ]
}

const TEXT: &str = "[Text]";

/// Starter content: (heading level, heading) pairs, each followed by a text placeholder.
fn starter_outline(starter: &str) -> &'static [(u8, &'static str)] {
    match starter {
        "csr" => &[
            (1, "Synopsis"),
            (1, "List of abbreviations"),
            (1, "Ethics"),
            (1, "Investigators and study administration"),
            (1, "Introduction"),
            (1, "Study objectives"),
            (1, "Investigational plan"),
            (2, "Overall study design"),
            (2, "Selection of the study population"),
            (2, "Treatments"),
            (2, "Efficacy and safety variables"),
            (2, "Statistical methods"),
            (1, "Study participants"),
            (1, "Efficacy evaluation"),
            (1, "Safety evaluation"),
            (1, "Discussion and overall conclusions"),
            (1, "References"),
            (1, "Appendices"),
        ],
        "imrad" => &[
            (1, "Abstract"),
            (1, "Introduction"),
            (1, "Methods"),
            (2, "Study design"),
            (2, "Participants"),
            (2, "Outcomes"),
            (2, "Statistical analysis"),
            (1, "Results"),
            (1, "Discussion"),
            (1, "Conclusions"),
            (1, "Acknowledgements"),
            (1, "Funding"),
            (1, "Conflicts of interest"),
            (1, "References"),
        ],
        "minutes" => {
            &[(1, "Meeting details"), (1, "Attendees"), (1, "Agenda"), (1, "Discussion"), (1, "Decisions"), (1, "Action items"), (1, "Next meeting")]
        }
        "abstract" => &[(1, "Background"), (1, "Objectives"), (1, "Methods"), (1, "Results"), (1, "Conclusions"), (1, "Keywords")],
        "slideSummary" => {
            &[(1, "Purpose"), (1, "Key messages"), (1, "Slide-by-slide summary"), (1, "Data highlights"), (1, "Conclusions"), (1, "References")]
        }
        _ => &[(1, "[Section heading]")],
    }
}

fn starter_lines(starter: &str) -> Vec<Line> {
    let mut out = Vec::new();
    for (level, heading) in starter_outline(starter) {
        out.push(line(if *level == 1 { "Heading1" } else { "Heading2" }, heading));
        out.push(line("Normal", TEXT));
    }
    out
}

/// Runs `id` in the scratch session, naming the step in an error.
fn step(b: &mut Session, id: &str, params: Value) -> Result<Value, CmdError> {
    b.run(id, &params).map_err(|e| CmdError::Failed(format!("building the template ({id}): {e}")))
}

fn caret_in(b: &mut Session, story: StoryRef, path: &Path, end: bool) {
    let off = if end { b.doc.para(story, path).map_or(0, |p| p.len()) } else { 0 };
    b.sel = Selection::caret(Pos::new(story, path.clone(), off));
}

/// Makes a new header (or footer) for the first page or every page, with the caret in it.
fn edit_slot(b: &mut Session, header: bool, first: bool) -> StoryRef {
    let style = if header { "Header" } else { "Footer" };
    let id = b.doc.add_part(if header { PartKind::Header } else { PartKind::Footer }, vec![para_block(Paragraph::new().styled(style))]);
    let sect = &mut b.doc.last_section;
    let set = if header { &mut sect.headers } else { &mut sect.footers };
    if first {
        set.first = Some(id);
    } else {
        set.default = Some(id);
    }
    b.sel = Selection::caret(b.doc.start_of(StoryRef::Part(id)));
    StoryRef::Part(id)
}

/// Sets a style's character formatting, if the document has the style.
fn style_chr(b: &mut Session, style: &str, chr: Value) -> Result<(), CmdError> {
    if b.doc.styles.styles.iter().any(|st| st.id == style) {
        step(b, "styles.modify", json!({"style": style, "chr": chr}))?;
    }
    Ok(())
}

struct Choices {
    name: String,
    client: Option<String>,
    category: Option<String>,
    primary: Option<Rgb>,
    secondary: Option<Rgb>,
    accent: Option<Rgb>,
    heading_font: Option<String>,
    body_font: Option<String>,
    size: Option<String>,
    margins: Option<f32>,
    /// `{"data": base64}` or `{"path": file}`, as Insert › Pictures takes it.
    logo: Option<Value>,
    logo_width: f32,
    logo_all_pages: bool,
    logo_align: &'static str,
    header: Option<String>,
    confidentiality: Option<String>,
    code: Option<String>,
    page_numbers: bool,
    cover: bool,
    heading_numbers: bool,
    table_style: bool,
    starter: &'static str,
}

fn choices(v: &Value) -> Result<Choices, CmdError> {
    let name = text_param(v, "name")?.ok_or_else(|| CmdError::Params("the template needs a `name`".into()))?;
    let empty = json!({});
    let colors = v.get("colors").unwrap_or(&empty);
    let fonts = v.get("fonts").unwrap_or(&empty);
    let page = v.get("page").unwrap_or(&empty);
    let footer = v.get("footer").unwrap_or(&empty);
    let logo_v = v.get("logo").filter(|l| !l.is_null());
    let logo = match logo_v.map(|l| (l.get("data"), l.get("path"))) {
        None => None,
        Some((Some(Value::String(d)), _)) if d.len() <= MAX_LOGO_B64 && !d.is_empty() => Some(json!({"data": d})),
        Some((None, Some(Value::String(path)))) if !path.trim().is_empty() && path.len() <= MAX_TEXT => Some(json!({"path": path.trim()})),
        Some(_) => {
            return Err(CmdError::Params("`logo` needs `data` (the picture's bytes, base64, at most 16 MB) or `path` (a picture file)".into()));
        }
    };
    let starter_name = p::str(v, "starter").unwrap_or("none");
    let starter = STARTERS.iter().find(|(id, _)| *id == starter_name).map(|(id, _)| *id).ok_or_else(|| {
        CmdError::Params(format!("unknown starter `{starter_name}`: one of {}", STARTERS.iter().map(|(id, _)| *id).collect::<Vec<_>>().join(", ")))
    })?;
    let margins = match page.get("margins") {
        None | Some(Value::Null) => None,
        Some(m) => {
            Some(m.as_f64().filter(|m| (18.0..=216.0).contains(m)).ok_or_else(|| CmdError::Params("`page.margins` must be 18–216 pt".into()))? as f32)
        }
    };
    let logo_align = match logo_v.and_then(|l| p::str(l, "align")).unwrap_or("right") {
        "left" => "para.alignLeft",
        "center" => "para.alignCenter",
        "right" => "para.alignRight",
        other => return Err(CmdError::Params(format!("`logo.align`: `{other}` isn't left, center or right"))),
    };
    let logo_pages = logo_v.and_then(|l| p::str(l, "pages")).unwrap_or("first");
    if !matches!(logo_pages, "first" | "all") {
        return Err(CmdError::Params("`logo.pages` must be first or all".into()));
    }
    Ok(Choices {
        name,
        client: text_param(v, "client")?,
        category: text_param(v, "category")?,
        primary: color_param(colors, "primary")?,
        secondary: color_param(colors, "secondary")?,
        accent: color_param(colors, "accent")?,
        heading_font: text_param(fonts, "heading")?,
        body_font: text_param(fonts, "body")?,
        size: text_param(page, "size")?,
        margins,
        logo,
        logo_width: logo_v.and_then(|l| p::f32(l, "width")).filter(|w| w.is_finite()).map_or(110.0, |w| w.clamp(12.0, 400.0)),
        logo_all_pages: logo_pages == "all",
        logo_align,
        header: text_param(v, "header")?,
        confidentiality: text_param(footer, "confidentiality")?,
        code: text_param(footer, "documentCode")?,
        page_numbers: p::bool(footer, "pageNumbers").unwrap_or(true),
        cover: p::bool(v, "cover").unwrap_or(true),
        heading_numbers: p::bool(v, "headingNumbers").unwrap_or(false),
        table_style: p::bool(v, "tableStyle").unwrap_or(true),
        starter,
    })
}

fn build(s: &mut Session, v: &Value) -> CmdResult {
    let c = choices(v)?;
    let path = text_param(v, "path")?;
    let mut b = Session::new(super::file::normal_document(s));
    b.author = s.author.clone();
    build_into(&mut b, &c)?;
    let mut doc = b.doc.clone();
    doc.core.created.clear();
    let mut out = open_built(s, doc, path.as_deref())?;
    if let Some(o) = out.as_object_mut() {
        o.insert("starter".into(), json!(c.starter));
    }
    Ok(out)
}

/// Builds the template described by `c` into `b`'s (blank) document.
fn build_into(b: &mut Session, c: &Choices) -> Result<(), CmdError> {
    // Page.
    if let Some(size) = &c.size {
        step(b, "layout.size", json!({"name": size}))?;
    }
    if let Some(m) = c.margins {
        step(b, "layout.margins", json!({"top": m, "bottom": m, "left": m, "right": m}))?;
    }
    // Fonts and colours: the theme, then the styles that show them.
    if c.heading_font.is_some() || c.body_font.is_some() {
        let heading = c.heading_font.clone().or_else(|| c.body_font.clone()).unwrap_or_default();
        let body = c.body_font.clone().unwrap_or_else(|| heading.clone());
        step(b, "design.themeFonts", json!({"heading": heading, "body": body}))?;
    }
    let colors = [c.primary, c.secondary, c.accent];
    for (i, col) in colors.iter().enumerate() {
        if let (Some(col), Some(slot)) = (col, b.doc.settings.theme_colors.get_mut(4 + i)) {
            *slot = *col;
        }
    }
    b.doc.settings.theme_name = c.name.clone();
    if let Some(primary) = c.primary {
        for st in ["Heading1", "Heading2", "Heading3", "Title"] {
            style_chr(b, st, json!({"color": hex(primary)}))?;
        }
    }
    if let Some(second) = c.secondary.or(c.primary) {
        for st in ["Subtitle", "Caption", "Heading4"] {
            style_chr(b, st, json!({"color": hex(second)}))?;
        }
    }
    let table_style = if c.table_style { Some(table_style(b, c)?) } else { None };

    // The text: cover, then the starter content.
    let mut lines = if c.cover { cover_lines() } else { Vec::new() };
    let body_start = lines.len();
    lines.extend(starter_lines(c.starter));
    let text = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
    step(b, "text.insert", json!({"text": text, "paragraphs": true}))?;
    let paths = b.doc.para_paths(StoryRef::Body);
    for (l, path) in lines.iter().zip(&paths) {
        caret_in(b, StoryRef::Body, path, false);
        step(b, "para.style", json!({"style": l.style}))?;
    }
    if c.cover
        && let Some(path) = paths.get(body_start)
    {
        caret_in(b, StoryRef::Body, path, false);
        step(b, "para.pageBreakBefore", json!({"value": true}))?;
    }
    // The cover's content controls, each at the end of its paragraph.
    for (l, path) in lines.iter().zip(&paths) {
        let Some((kind, tag, title, placeholder)) = l.control else { continue };
        caret_in(b, StoryRef::Body, path, true);
        match kind {
            "date" => step(b, "developer.datePicker", json!({"title": title, "tag": tag, "format": "d MMMM yyyy"}))?,
            _ => step(b, "developer.plainText", json!({"title": title, "tag": tag}))?,
        };
        step(b, "developer.properties", json!({"control": tag, "placeholder": placeholder}))?;
    }
    if c.heading_numbers
        && let Some(i) = lines.iter().position(|l| l.style == "Heading1")
        && let Some(path) = paths.get(i)
    {
        caret_in(b, StoryRef::Body, path, false);
        step(b, "list.multilevelPreset", json!({"preset": "headings"}))?;
    }
    if c.starter == "minutes"
        && let Some(style) = &table_style
    {
        action_table(b, style)?;
    }
    headers_and_footers(b, c)?;
    b.doc.core.title = c.name.clone();
    if let Some(cat) = &c.category {
        b.doc.core.category = cat.clone();
    }
    if let Some(client) = &c.client {
        b.doc.custom_props.retain(|p| p.name != "Client");
        b.doc.custom_props.push(turaword_doc::CustomProp {
            name: "Client".into(),
            kind: "lpwstr".into(),
            value: client.clone(),
            ..Default::default()
        });
    }
    b.sel = Selection::caret(b.doc.start_of(StoryRef::Body));
    Ok(())
}

/// The template's table style: a header row in the primary colour, banded rows in a tint of it.
fn table_style(b: &mut Session, c: &Choices) -> Result<String, CmdError> {
    let primary = c.primary.unwrap_or(Rgb(0x40, 0x40, 0x40));
    let name = format!("{} Table", c.name);
    step(
        b,
        "table.newStyle",
        json!({
            "name": name,
            "basedOn": "TableGrid",
            "wholeTable": {"borders": {"edges": "all", "style": "single", "width": 0.5, "color": hex(tint(primary, 0.5))}},
            "headerRow": {"fill": hex(primary), "color": "FFFFFF", "bold": true},
            "bandedRows": {"fill": hex(tint(primary, 0.12))},
        }),
    )
    .or_else(|_| {
        // A document without Table Grid: the same style on its own.
        step(
            b,
            "table.newStyle",
            json!({
                "name": name,
                "wholeTable": {"borders": {"edges": "all", "style": "single", "width": 0.5, "color": hex(tint(primary, 0.5))}},
                "headerRow": {"fill": hex(primary), "color": "FFFFFF", "bold": true},
                "bandedRows": {"fill": hex(tint(primary, 0.12))},
            }),
        )
    })?;
    super::table_style::table_style_id(b, &name).ok_or_else(|| CmdError::Failed("building the template: the table style wasn't made".into()))
}

/// Meeting minutes' action items: a table in the template's style after the "Action items"
/// heading's text.
fn action_table(b: &mut Session, style: &str) -> Result<(), CmdError> {
    let paths = b.doc.para_paths(StoryRef::Body);
    let Some(i) = paths.iter().position(|p| b.doc.para(StoryRef::Body, p).is_some_and(|x| x.text == "Action items")) else { return Ok(()) };
    // After the heading's placeholder text.
    let Some(after) = paths.get(i + 1) else { return Ok(()) };
    let width = b.doc.last_section.text_width();
    let mut table = Table::new(3, 4, width);
    table.props.style = Some(style.to_string());
    for (cell, head) in table.rows[0].cells.iter_mut().zip(["No.", "Action", "Owner", "Due date"]) {
        cell.blocks = vec![para_block(Paragraph::with_text(head, CharProps::default()))];
    }
    let end = b.doc.para(StoryRef::Body, after).map_or(0, |p| p.len());
    let at = b.doc.split_paragraph(&Pos::new(StoryRef::Body, after.clone(), end)).map_err(|e| CmdError::Failed(e.to_string()))?;
    b.doc.insert_fragment(&at, &Fragment { blocks: vec![Block::Table(table)], ..Default::default() }).map_err(|e| CmdError::Failed(e.to_string()))?;
    Ok(())
}

/// The logo, running header text and footer.
fn headers_and_footers(b: &mut Session, c: &Choices) -> Result<(), CmdError> {
    // The first page has its own header and footer when the logo is on it alone or there is a cover.
    let first_own = c.cover || (c.logo.is_some() && !c.logo_all_pages);
    if first_own {
        step(b, "layout.differentFirstPage", json!({"value": true}))?;
    }
    let logo = |b: &mut Session| -> Result<(), CmdError> {
        if let Some(source) = &c.logo {
            let mut params = source.clone();
            params["width"] = json!(c.logo_width);
            params["alt"] = json!(format!("{} logo", c.client.as_deref().unwrap_or(&c.name)));
            step(b, "insert.picture", params)?;
            step(b, c.logo_align, json!({}))?;
        }
        Ok(())
    };
    // Every page's header (after the first, when it has its own).
    edit_slot(b, true, false);
    if c.logo_all_pages {
        logo(b)?;
    }
    if let Some(text) = &c.header {
        if c.logo.is_some() && c.logo_all_pages {
            step(b, "caret.docEnd", json!({}))?;
            step(b, "text.newParagraph", json!({}))?;
        }
        step(b, "text.insert", json!({"text": text}))?;
    }
    if first_own {
        edit_slot(b, true, true);
        logo(b)?;
    }
    // Footers: the same on every page, the first included.
    let slots: &[bool] = if first_own { &[false, true] } else { &[false] };
    for &first in slots {
        edit_slot(b, false, first);
        footer(b, c)?;
    }
    Ok(())
}

fn footer(b: &mut Session, c: &Choices) -> Result<(), CmdError> {
    let mut wrote = false;
    if let Some(conf) = &c.confidentiality {
        step(b, "text.insert", json!({"text": conf}))?;
        wrote = true;
    }
    if c.code.is_some() || c.page_numbers {
        if wrote {
            step(b, "text.newParagraph", json!({}))?;
        }
        if let Some(code) = &c.code {
            step(b, "text.insert", json!({"text": code}))?;
            if c.page_numbers {
                step(b, "text.insert", json!({"text": "\t\t"}))?;
            }
        }
        if c.page_numbers {
            step(b, "text.insert", json!({"text": "Page "}))?;
            step(b, "insert.field", json!({"instr": "PAGE", "result": "1"}))?;
            step(b, "text.insert", json!({"text": " of "}))?;
            step(b, "insert.field", json!({"instr": "NUMPAGES", "result": "1"}))?;
            if c.code.is_none() {
                step(b, "para.alignRight", json!({}))?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Make a template from this document

/// The body blocks up to and including a cover page at the document's start: the paragraphs
/// before the first one that starts a new page (a page break in a paragraph, or Page break
/// before), within the first 80 blocks. `None` when there is no such break.
fn cover_end(doc: &Document) -> Option<usize> {
    const MAX_COVER_BLOCKS: usize = 80;
    for (i, block) in doc.body.iter().take(MAX_COVER_BLOCKS).enumerate() {
        let Block::Para(para) = block.as_ref() else { continue };
        if i > 0 && para.props.page_break_before == Some(true) {
            return Some(i);
        }
        if para.text.contains('\u{000C}') {
            return Some(i + 1);
        }
    }
    None
}

fn from_document(s: &mut Session, v: &Value) -> CmdResult {
    let strip = p::bool(v, "stripBody").unwrap_or(true);
    let path = text_param(v, "path")?;
    let mut doc = s.doc.clone();
    let mut cover_kept = false;
    if strip {
        let keep = cover_end(&doc).unwrap_or(0);
        cover_kept = keep > 0;
        let mut blocks: Vec<Arc<Block>> = doc.body.iter().take(keep).cloned().collect();
        blocks.push(para_block(Paragraph::new()));
        doc.set_story(StoryRef::Body, blocks).map_err(|e| CmdError::Failed(e.to_string()))?;
    }
    doc.settings.attached_template = None;
    super::file::drop_macro_project(&mut doc);
    doc.core.created.clear();
    let mut out = open_built(s, doc, path.as_deref())?;
    if let Some(o) = out.as_object_mut() {
        o.insert("coverKept".into(), json!(cover_kept));
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
