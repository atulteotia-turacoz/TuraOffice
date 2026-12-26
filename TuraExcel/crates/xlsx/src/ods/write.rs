//! Saving a workbook as an OpenDocument spreadsheet (OASIS ODF 1.3): sheets, values, formulas
//! (OpenFormula), cell and number formats, merged cells, column widths, row heights, hidden rows,
//! columns and sheets, and defined names. Charts, pictures, comments, conditional formats, data
//! validation, tables and PivotTables are not written; [`write_ods`] says so in its warnings.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use turaexcel_core::{CellError, CellRef, DateSystem, Value};
use turaexcel_model::{BorderLine, BorderStyle, Cell, Color, HAlign, Sheet, Style, StyleId, Underline, VAlign, Visibility, Workbook};

use crate::IoError;
use crate::xml::{esc, esc_attr};

const NS: &str = concat!(
    " xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\"",
    " xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\"",
    " xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\"",
    " xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\"",
    " xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\"",
    " xmlns:number=\"urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0\"",
    " xmlns:of=\"urn:oasis:names:tc:opendocument:xmlns:of:1.2\"",
    " xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\"",
    " office:version=\"1.3\""
);
const MIMETYPE: &str = "application/vnd.oasis.opendocument.spreadsheet";

/// The `.ods` file of `wb`, with what it leaves out.
pub fn write_ods(wb: &Workbook) -> Result<(Vec<u8>, Vec<String>), IoError> {
    let mut warnings = Vec::new();
    let content = content_xml(wb, &mut warnings);
    let manifest = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\"><manifest:file-entry manifest:full-path=\"/\" manifest:version=\"1.3\" manifest:media-type=\"{MIMETYPE}\"/><manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"styles.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"meta.xml\" manifest:media-type=\"text/xml\"/></manifest:manifest>"
    );
    let styles = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-styles{NS}><office:styles><style:default-style style:family=\"table-cell\"><style:text-properties fo:font-family=\"{}\" fo:font-size=\"{}pt\"/></style:default-style><style:style style:name=\"Default\" style:family=\"table-cell\"/></office:styles></office:document-styles>",
        esc_attr(&wb.styles.get(StyleId::DEFAULT).font.name),
        crate::xml::num(f64::from(wb.styles.get(StyleId::DEFAULT).font.size))
    );
    let meta = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-meta{NS}><office:meta><meta:generator>TuraExcel</meta:generator></office:meta></office:document-meta>"
    );
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let zerr = |e: zip::result::ZipError| IoError::Zip(e.to_string());
    // The mimetype comes first and uncompressed, so the type can be told from the file's start.
    z.start_file("mimetype", stored).map_err(zerr)?;
    z.write_all(MIMETYPE.as_bytes()).map_err(|e| IoError::Zip(e.to_string()))?;
    for (name, body) in [("content.xml", content), ("styles.xml", styles), ("meta.xml", meta), ("META-INF/manifest.xml", manifest)] {
        z.start_file(name, deflated).map_err(zerr)?;
        z.write_all(body.as_bytes()).map_err(|e| IoError::Zip(e.to_string()))?;
    }
    let bytes = z.finish().map_err(zerr)?.into_inner();
    Ok((bytes, warnings))
}

/// Automatic styles as they are written: column, row and cell styles and data styles, by key.
#[derive(Default)]
struct Auto {
    xml: String,
    columns: HashMap<u32, String>,
    rows: HashMap<u32, String>,
    cells: HashMap<StyleId, String>,
    data: HashMap<String, String>,
}

impl Auto {
    fn column(&mut self, px: f32) -> String {
        let key = (px * 100.0).round() as u32;
        let n = self.columns.len() + 1;
        let xml = &mut self.xml;
        self.columns
            .entry(key)
            .or_insert_with(|| {
                let name = format!("co{n}");
                let _ = write!(xml, "<style:style style:name=\"{name}\" style:family=\"table-column\"><style:table-column-properties fo:break-before=\"auto\" style:column-width=\"{}cm\"/></style:style>", cm(px));
                name
            })
            .clone()
    }

    fn row(&mut self, px: f32) -> String {
        let key = (px * 100.0).round() as u32;
        let n = self.rows.len() + 1;
        let xml = &mut self.xml;
        self.rows
            .entry(key)
            .or_insert_with(|| {
                let name = format!("ro{n}");
                let _ = write!(
                    xml,
                    "<style:style style:name=\"{name}\" style:family=\"table-row\"><style:table-row-properties style:row-height=\"{}cm\" fo:break-before=\"auto\" style:use-optimal-row-height=\"false\"/></style:style>",
                    cm(px)
                );
                name
            })
            .clone()
    }

    fn cell(&mut self, wb: &Workbook, id: StyleId) -> Option<String> {
        if id == StyleId::DEFAULT {
            return None;
        }
        if let Some(n) = self.cells.get(&id) {
            return Some(n.clone());
        }
        let st = wb.styles.get(id);
        let data = self.data_style(st.num_fmt.as_str());
        let name = format!("ce{}", self.cells.len() + 1);
        let _ = write!(self.xml, "<style:style style:name=\"{name}\" style:family=\"table-cell\" style:parent-style-name=\"Default\"");
        if let Some(d) = data {
            let _ = write!(self.xml, " style:data-style-name=\"{d}\"");
        }
        self.xml.push('>');
        cell_properties(&mut self.xml, st);
        self.xml.push_str("</style:style>");
        self.cells.insert(id, name.clone());
        Some(name)
    }

    fn data_style(&mut self, code: &str) -> Option<String> {
        if let Some(n) = self.data.get(code) {
            return Some(n.clone());
        }
        let name = format!("N{}", self.data.len() + 1);
        let xml = data_style_xml(&name, code)?;
        self.xml.push_str(&xml);
        self.data.insert(code.to_string(), name.clone());
        Some(name)
    }
}

fn cm(px: f32) -> String {
    format!("{:.3}", f64::from(px) * 2.54 / 96.0)
}

fn rgb(c: Color) -> Option<String> {
    match c {
        Color::Rgb(v) => Some(format!("#{v:06x}")),
        _ => None,
    }
}

fn border(b: &BorderLine) -> String {
    let (width, kind) = match b.style {
        BorderStyle::None => return "none".into(),
        BorderStyle::Hair => ("0.26pt", "solid"),
        BorderStyle::Thin => ("0.74pt", "solid"),
        BorderStyle::Medium => ("1.76pt", "solid"),
        BorderStyle::Thick => ("2.49pt", "solid"),
        BorderStyle::Double => ("2.01pt", "double"),
        BorderStyle::Dotted => ("0.74pt", "dotted"),
        BorderStyle::Dashed | BorderStyle::DashDot | BorderStyle::DashDotDot => ("0.74pt", "dashed"),
        BorderStyle::MediumDashed | BorderStyle::MediumDashDot | BorderStyle::MediumDashDotDot | BorderStyle::SlantDashDot => ("1.76pt", "dashed"),
    };
    format!("{width} {kind} {}", rgb(b.color).unwrap_or_else(|| "#000000".into()))
}

fn cell_properties(s: &mut String, st: &Style) {
    let d = Style::default();
    let mut cell = String::new();
    if st.fill != d.fill
        && let Some(c) = rgb(st.fill.fg)
    {
        let _ = write!(cell, " fo:background-color=\"{c}\"");
    }
    let b = &st.borders;
    for (attr, line) in [("border-left", &b.left), ("border-right", &b.right), ("border-top", &b.top), ("border-bottom", &b.bottom)] {
        if line.style != BorderStyle::None {
            let _ = write!(cell, " fo:{attr}=\"{}\"", border(line));
        }
    }
    if b.diag_down.style != BorderStyle::None {
        let _ = write!(cell, " style:diagonal-tl-br=\"{}\"", border(&b.diag_down));
    }
    if b.diag_up.style != BorderStyle::None {
        let _ = write!(cell, " style:diagonal-bl-tr=\"{}\"", border(&b.diag_up));
    }
    if st.align.wrap {
        cell.push_str(" fo:wrap-option=\"wrap\"");
    }
    if st.align.shrink {
        cell.push_str(" style:shrink-to-fit=\"true\"");
    }
    match st.align.v {
        VAlign::Top => cell.push_str(" style:vertical-align=\"top\""),
        VAlign::Center => cell.push_str(" style:vertical-align=\"middle\""),
        _ => {}
    }
    if st.align.rotation != 0 && st.align.rotation != 255 {
        let _ = write!(cell, " style:rotation-angle=\"{}\"", i32::from(st.align.rotation).rem_euclid(360));
    }
    if !st.protection.locked {
        cell.push_str(" style:cell-protect=\"none\"");
    }
    if !cell.is_empty() {
        let _ = write!(s, "<style:table-cell-properties{cell}/>");
    }
    let align = match st.align.h {
        HAlign::Left => Some("start"),
        HAlign::Center | HAlign::CenterAcross => Some("center"),
        HAlign::Right => Some("end"),
        HAlign::Justify | HAlign::Distributed => Some("justify"),
        _ => None,
    };
    if align.is_some() || st.align.indent > 0 {
        s.push_str("<style:paragraph-properties");
        if let Some(a) = align {
            let _ = write!(s, " fo:text-align=\"{a}\"");
        }
        if st.align.indent > 0 {
            let _ = write!(s, " fo:margin-left=\"{}cm\"", cm(f32::from(st.align.indent) * 9.0));
        }
        s.push_str("/>");
    }
    let f = &st.font;
    let mut text = String::new();
    if f.name != d.font.name && !f.name.is_empty() {
        let _ = write!(text, " fo:font-family=\"{}\"", esc_attr(&f.name));
    }
    if (f.size - d.font.size).abs() > f32::EPSILON {
        let _ = write!(text, " fo:font-size=\"{}pt\"", crate::xml::num(f64::from(f.size)));
    }
    if f.bold {
        text.push_str(" fo:font-weight=\"bold\"");
    }
    if f.italic {
        text.push_str(" fo:font-style=\"italic\"");
    }
    match f.underline {
        Underline::None => {}
        Underline::Double | Underline::DoubleAccounting => text.push_str(" style:text-underline-style=\"solid\" style:text-underline-type=\"double\" style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\""),
        _ => text.push_str(" style:text-underline-style=\"solid\" style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\""),
    }
    if f.strike {
        text.push_str(" style:text-line-through-style=\"solid\"");
    }
    if let Some(c) = rgb(f.color) {
        let _ = write!(text, " fo:color=\"{c}\"");
    }
    if !text.is_empty() {
        let _ = write!(s, "<style:text-properties{text}/>");
    }
}

/// The first section of a format code split into its tokens: literal text (quoted, escaped or
/// bracketed currency) apart from the code letters.
fn code_tokens(code: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    let mut chars = code.chars().peekable();
    let push = |out: &mut Vec<(bool, String)>, literal: bool, c: &str| match out.last_mut() {
        Some((l, s)) if *l == literal => s.push_str(c),
        _ => out.push((literal, c.to_string())),
    };
    while let Some(c) = chars.next() {
        match c {
            ';' => break,
            '"' => {
                let mut t = String::new();
                for q in chars.by_ref() {
                    if q == '"' {
                        break;
                    }
                    t.push(q);
                }
                push(&mut out, true, &t);
            }
            '\\' => {
                if let Some(n) = chars.next() {
                    push(&mut out, true, &n.to_string());
                }
            }
            '[' => {
                let mut t = String::new();
                for q in chars.by_ref() {
                    if q == ']' {
                        break;
                    }
                    t.push(q);
                }
                if let Some(sym) = t.strip_prefix('$') {
                    let sym = sym.split('-').next().unwrap_or("");
                    out.push((true, format!("\u{0}{sym}")));
                } else if matches!(t.to_ascii_lowercase().as_str(), "h" | "hh" | "m" | "mm" | "s" | "ss") {
                    push(&mut out, false, &format!("[{t}]"));
                }
            }
            '_' | '*' => {
                chars.next();
            }
            _ => push(&mut out, false, &c.to_string()),
        }
    }
    out
}

/// A `number:*-style` element for `code`, `None` for General and codes it can't say.
fn data_style_xml(name: &str, code: &str) -> Option<String> {
    if code.eq_ignore_ascii_case("general") || code.is_empty() {
        return None;
    }
    if code == "@" {
        return Some(format!("<number:text-style style:name=\"{name}\"><number:text-content/></number:text-style>"));
    }
    let toks = code_tokens(code);
    let letters: String = toks.iter().filter(|(l, _)| !l).map(|(_, s)| s.to_ascii_lowercase()).collect();
    if letters.contains(['y', 'd']) || letters.contains(['h', 's']) || letters.contains("[h]") {
        return Some(date_style_xml(name, &toks));
    }
    let percent = letters.contains('%');
    let currency = toks.iter().find_map(|(l, s)| if *l { s.strip_prefix('\u{0}') } else { None });
    let number = number_xml(&letters)?;
    let mut body = String::new();
    let mut placed = false;
    for (literal, s) in &toks {
        if *literal {
            if let Some(sym) = s.strip_prefix('\u{0}') {
                let _ = write!(body, "<number:currency-symbol>{}</number:currency-symbol>", esc(sym));
            } else {
                let _ = write!(body, "<number:text>{}</number:text>", esc(s));
            }
        } else {
            let lead: String = s.chars().take_while(|c| !matches!(c, '0' | '#' | '?' | ',' | '.')).collect();
            let tail: String =
                s.chars().rev().take_while(|c| !matches!(c, '0' | '#' | '?' | ',' | '.')).collect::<Vec<_>>().into_iter().rev().collect();
            if !lead.is_empty() && lead.len() < s.len() {
                let _ = write!(body, "<number:text>{}</number:text>", esc(&lead));
            }
            if !placed && s.contains(['0', '#']) {
                body.push_str(&number);
                placed = true;
            }
            if !tail.is_empty() && tail.len() < s.len() {
                let _ = write!(body, "<number:text>{}</number:text>", esc(&tail));
            }
        }
    }
    if !placed {
        return None;
    }
    let kind = if percent {
        "percentage-style"
    } else if currency.is_some() {
        "currency-style"
    } else {
        "number-style"
    };
    Some(format!("<number:{kind} style:name=\"{name}\">{body}</number:{kind}>"))
}

fn number_xml(letters: &str) -> Option<String> {
    let num: String = letters.chars().filter(|c| matches!(c, '0' | '#' | '?' | ',' | '.' | 'e' | '+' | '-')).collect();
    if !num.contains(['0', '#']) {
        return None;
    }
    let (int, frac) = num.split_once('.').unwrap_or((&num, ""));
    let decimals = frac.chars().filter(|c| *c == '0' || *c == '#').count();
    let min_int = int.chars().filter(|c| *c == '0').count();
    let grouping = int.contains(',');
    if num.contains('e') {
        return Some(format!(
            "<number:scientific-number number:decimal-places=\"{decimals}\" number:min-integer-digits=\"{min_int}\" number:min-exponent-digits=\"2\"/>"
        ));
    }
    Some(format!(
        "<number:number number:decimal-places=\"{decimals}\" number:min-decimal-places=\"{decimals}\" number:min-integer-digits=\"{min_int}\"{}/>",
        if grouping { " number:grouping=\"true\"" } else { "" }
    ))
}

fn date_style_xml(name: &str, toks: &[(bool, String)]) -> String {
    let mut body = String::new();
    let mut date = false;
    let mut elapsed = false;
    for (literal, s) in toks {
        if *literal {
            if !s.starts_with('\u{0}') {
                let _ = write!(body, "<number:text>{}</number:text>", esc(s));
            }
            continue;
        }
        let lower = s.to_ascii_lowercase();
        let chars: Vec<char> = lower.chars().collect();
        let mut i = 0;
        let mut last_hour = false;
        while let Some(&c) = chars.get(i) {
            let run = chars.get(i..).unwrap_or_default().iter().take_while(|x| **x == c).count().max(1);
            let long = if run >= 2 { " number:style=\"long\"" } else { "" };
            match c {
                'y' => {
                    date = true;
                    let _ = write!(body, "<number:year{}/>", if run >= 3 { " number:style=\"long\"" } else { "" });
                }
                'd' if run >= 3 => {
                    date = true;
                    let _ = write!(body, "<number:day-of-week{}/>", if run >= 4 { " number:style=\"long\"" } else { "" });
                }
                'd' => {
                    date = true;
                    let _ = write!(body, "<number:day{long}/>");
                }
                'm' => {
                    let rest: String = chars.get(i + run..).unwrap_or_default().iter().collect();
                    let minutes = last_hour || rest.trim_start_matches([':', ' ']).starts_with('s');
                    if minutes && run <= 2 {
                        let _ = write!(body, "<number:minutes{long}/>");
                    } else if run >= 3 {
                        date = true;
                        let _ = write!(body, "<number:month number:textual=\"true\"{}/>", if run >= 4 { " number:style=\"long\"" } else { "" });
                    } else {
                        date = true;
                        let _ = write!(body, "<number:month{long}/>");
                    }
                }
                'h' => {
                    let _ = write!(body, "<number:hours{long}/>");
                }
                's' => {
                    let _ = write!(body, "<number:seconds{long}/>");
                }
                '[' => {
                    elapsed = true;
                    let inner: String = chars.get(i + 1..).unwrap_or_default().iter().take_while(|x| **x != ']').collect();
                    let tag = match inner.chars().next() {
                        Some('h') => "hours",
                        Some('m') => "minutes",
                        _ => "seconds",
                    };
                    let _ = write!(body, "<number:{tag}{}/>", if inner.len() >= 2 { " number:style=\"long\"" } else { "" });
                    i += inner.len() + 2;
                    continue;
                }
                'a' if lower.get(i..).is_some_and(|r| r.starts_with("am/pm") || r.starts_with("a/p")) => {
                    body.push_str("<number:am-pm/>");
                    i += if lower.get(i..).is_some_and(|r| r.starts_with("am/pm")) { 5 } else { 3 };
                    continue;
                }
                '0' if body.ends_with("<number:seconds number:style=\"long\"/>") || body.ends_with("<number:seconds/>") => {}
                _ => {
                    let _ = write!(body, "<number:text>{}</number:text>", esc(&c.to_string()));
                }
            }
            last_hour = c == 'h' || (last_hour && matches!(c, ':' | ' '));
            i += run.max(1);
        }
    }
    let kind = if date { "date-style" } else { "time-style" };
    let truncate = if elapsed { " number:truncate-on-overflow=\"false\"" } else { "" };
    format!("<number:{kind} style:name=\"{name}\"{truncate}>{body}</number:{kind}>")
}

/// Whether a format code shows a date or time (and which), from its letters.
fn date_kind(code: &str) -> Option<bool> {
    let letters: String = code_tokens(code).iter().filter(|(l, _)| !l).map(|(_, s)| s.to_ascii_lowercase()).collect();
    if letters.contains("[h]") || letters.contains("[m]") || letters.contains("[s]") {
        return Some(false);
    }
    let date = letters.contains(['y', 'd']) || (letters.contains('m') && !letters.contains(['h', 's']));
    let time = letters.contains(['h', 's']);
    if date {
        Some(true)
    } else if time {
        Some(false)
    } else {
        None
    }
}

fn error_text(e: CellError) -> String {
    Value::Error(e).display()
}

/// The `office:value-type` and value attributes of a cell and the text it shows.
fn value_attrs(wb: &Workbook, v: &Value, style: &Style) -> (String, String) {
    match v {
        Value::Number(n) => {
            let n = *n;
            let code = style.num_fmt.as_str();
            match date_kind(code) {
                Some(true) => {
                    if let Some(d) = turaexcel_core::date::datetime_from_serial(wb.date_system, n) {
                        let iso = format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", d.year, d.month, d.day, d.hour, d.minute, d.second);
                        return (format!(" office:value-type=\"date\" office:date-value=\"{iso}\""), iso);
                    }
                }
                Some(false) if n >= 0.0 => {
                    let secs = (n * 86_400.0).round() as u64;
                    let dur = format!("PT{:02}H{:02}M{:02}S", secs / 3600, (secs / 60) % 60, secs % 60);
                    return (format!(" office:value-type=\"time\" office:time-value=\"{dur}\""), dur);
                }
                _ => {}
            }
            let text = crate::xml::num(n);
            let kind = if code.contains('%') { "percentage" } else { "float" };
            (format!(" office:value-type=\"{kind}\" office:value=\"{text}\""), text)
        }
        Value::Text(t) => (" office:value-type=\"string\"".into(), t.to_string()),
        Value::Bool(b) => (format!(" office:value-type=\"boolean\" office:boolean-value=\"{b}\""), if *b { "TRUE" } else { "FALSE" }.into()),
        Value::Error(e) => (" office:value-type=\"string\"".into(), error_text(*e)),
        _ => (String::new(), String::new()),
    }
}

fn cell_xml(s: &mut String, wb: &Workbook, auto: &mut Auto, cell: &Cell, span: Option<(u32, u32)>, warn_formula: &mut bool) {
    s.push_str("<table:table-cell");
    if let Some(name) = auto.cell(wb, cell.style) {
        let _ = write!(s, " table:style-name=\"{name}\"");
    }
    if let Some((rows, cols)) = span {
        let _ = write!(s, " table:number-columns-spanned=\"{cols}\" table:number-rows-spanned=\"{rows}\"");
    }
    if let Some(f) = &cell.formula {
        match super::formula::to_ods(&f.text) {
            Some(of) => {
                let _ = write!(s, " table:formula=\"{}\"", esc_attr(&of));
            }
            None => *warn_formula = true,
        }
    }
    let (attrs, text) = value_attrs(wb, &cell.value, wb.styles.get(cell.style));
    s.push_str(&attrs);
    if text.is_empty() {
        s.push_str("/>");
    } else {
        let _ = write!(s, "><text:p>{}</text:p></table:table-cell>", esc(&text));
    }
}

/// Merged areas by their first cell (rows, columns), and every other cell they cover.
fn merges(sh: &Sheet) -> (HashMap<CellRef, (u32, u32)>, std::collections::HashSet<CellRef>) {
    let mut first = HashMap::new();
    let mut covered = std::collections::HashSet::new();
    for m in &sh.merges {
        first.insert(m.start, (m.height(), m.width()));
        // A huge merged area (whole columns) covers only what is written: rows with cells.
        if u64::from(m.height()) * u64::from(m.width()) > 1_000_000 {
            continue;
        }
        for r in m.start.row..=m.end.row {
            for c in m.start.col..=m.end.col {
                if (r, c) != (m.start.row, m.start.col) {
                    covered.insert(CellRef::new(r, c));
                }
            }
        }
    }
    (first, covered)
}

fn table_xml(s: &mut String, wb: &Workbook, si: usize, auto: &mut Auto, warn_formula: &mut bool) {
    let Some(sh) = wb.sheet(si) else { return };
    let _ = write!(s, "<table:table table:name=\"{}\"", esc_attr(&sh.name));
    if sh.visibility != Visibility::Visible {
        s.push_str(" table:style-name=\"taHidden\"");
    }
    s.push('>');
    let used = sh.cells.used_range();
    let (first, covered) = merges(sh);
    let last_col = used
        .map_or(0, |u| u.end.col)
        .max(sh.merges.iter().map(|m| m.end.col).max().unwrap_or(0))
        .max(sh.cols.keys().copied().filter(|c| *c < 1024).max().unwrap_or(0));
    // Columns: one element per run of equal columns.
    let mut col = 0;
    while col <= last_col {
        let key = |c: u32| (sh.cols.get(&c).and_then(|i| i.size), sh.cols.get(&c).is_some_and(|i| i.hidden));
        let k = key(col);
        let mut n = 1;
        while col + n <= last_col && key(col + n) == k {
            n += 1;
        }
        let width = k.0.unwrap_or(sh.default_col_width);
        let _ = write!(s, "<table:table-column table:style-name=\"{}\"", auto.column(width));
        if n > 1 {
            let _ = write!(s, " table:number-columns-repeated=\"{n}\"");
        }
        if k.1 {
            s.push_str(" table:visibility=\"collapse\"");
        }
        s.push_str(" table:default-cell-style-name=\"Default\"/>");
        col += n;
    }
    let mut rows: BTreeMap<u32, Vec<(u32, &Cell)>> = BTreeMap::new();
    for (at, cell) in sh.cells.iter() {
        rows.entry(at.row).or_default().push((at.col, cell));
    }
    for (r, info) in &sh.rows {
        if info.size.is_some() || info.hidden {
            rows.entry(*r).or_default();
        }
    }
    for m in &sh.merges {
        for r in m.start.row..=m.end.row.min(m.start.row + 10_000) {
            rows.entry(r).or_default();
        }
    }
    let mut next_row = 0u32;
    for (r, mut cells) in rows {
        if r > next_row {
            let _ = write!(s, "<table:table-row table:number-rows-repeated=\"{}\"><table:table-cell/></table:table-row>", r - next_row);
        }
        next_row = r + 1;
        cells.sort_by_key(|(c, _)| *c);
        let info = sh.rows.get(&r);
        s.push_str("<table:table-row");
        if let Some(h) = info.and_then(|i| i.size) {
            let _ = write!(s, " table:style-name=\"{}\"", auto.row(h));
        }
        if info.is_some_and(|i| i.hidden) {
            s.push_str(" table:visibility=\"collapse\"");
        }
        s.push('>');
        let mut c = 0u32;
        let row_end = cells
            .last()
            .map_or(0, |(c, _)| c + 1)
            .max(sh.merges.iter().filter(|m| m.start.row <= r && r <= m.end.row).map(|m| m.end.col + 1).max().unwrap_or(0));
        let mut by_col = cells.into_iter().peekable();
        while c < row_end {
            let at = CellRef::new(r, c);
            if covered.contains(&at) {
                s.push_str("<table:covered-table-cell/>");
                if by_col.peek().is_some_and(|(x, _)| *x == c) {
                    by_col.next();
                }
                c += 1;
                continue;
            }
            match by_col.peek() {
                Some((x, cell)) if *x == c => {
                    cell_xml(s, wb, auto, cell, first.get(&at).copied(), warn_formula);
                    by_col.next();
                    c += 1;
                }
                _ => {
                    // Empty cells up to the next cell or covered cell.
                    let mut n = 1;
                    while c + n < row_end && !covered.contains(&CellRef::new(r, c + n)) && by_col.peek().is_none_or(|(x, _)| *x != c + n) {
                        n += 1;
                    }
                    if let Some(span) = first.get(&at) {
                        let _ = write!(s, "<table:table-cell table:number-columns-spanned=\"{}\" table:number-rows-spanned=\"{}\"/>", span.1, span.0);
                        n = 1;
                    } else if n > 1 {
                        let _ = write!(s, "<table:table-cell table:number-columns-repeated=\"{n}\"/>");
                    } else {
                        s.push_str("<table:table-cell/>");
                    }
                    c += n;
                }
            }
        }
        if row_end == 0 {
            s.push_str("<table:table-cell/>");
        }
        s.push_str("</table:table-row>");
    }
    if next_row == 0 {
        s.push_str("<table:table-row><table:table-cell/></table:table-row>");
    }
    s.push_str("</table:table>");
}

fn names_xml(wb: &Workbook) -> String {
    let mut s = String::new();
    for n in wb.names.iter().filter(|n| n.scope.is_none()) {
        let Some(of) = super::formula::to_ods(&n.formula) else { continue };
        let expr = of.strip_prefix("of:=").unwrap_or(&of);
        // A plain reference is a named range; anything else a named expression.
        if let Some(r) = expr.strip_prefix('[').and_then(|x| x.strip_suffix(']')).filter(|r| !r.contains(['[', ']'])) {
            let base = r.split(':').next().unwrap_or(r);
            let _ = write!(
                s,
                "<table:named-range table:name=\"{}\" table:base-cell-address=\"{}\" table:cell-range-address=\"{}\"/>",
                esc_attr(&n.name),
                esc_attr(base),
                esc_attr(r)
            );
        } else {
            let _ = write!(
                s,
                "<table:named-expression table:name=\"{}\" table:base-cell-address=\"$'{}'.$A$1\" table:expression=\"{}\"/>",
                esc_attr(&n.name),
                esc_attr(&wb.sheets.first().map(|s| s.name.replace('\'', "''")).unwrap_or_default()),
                esc_attr(&of)
            );
        }
    }
    if s.is_empty() { s } else { format!("<table:named-expressions>{s}</table:named-expressions>") }
}

fn content_xml(wb: &Workbook, warnings: &mut Vec<String>) -> String {
    let mut auto = Auto::default();
    let mut tables = String::new();
    let mut warn_formula = false;
    for si in 0..wb.sheets.len() {
        table_xml(&mut tables, wb, si, &mut auto, &mut warn_formula);
    }
    if warn_formula {
        warnings.push("Some formulas have no OpenDocument form (structured references, ranges across sheets) and were saved as their values.".into());
    }
    let lost = wb.sheets.iter().any(|s| !s.charts.is_empty() || !s.images.is_empty() || !s.shapes.is_empty())
        || wb.sheets.iter().any(|s| {
            !s.tables.is_empty() || !s.pivots.is_empty() || !s.cond_formats.is_empty() || !s.validations.is_empty() || !s.comments.is_empty()
        });
    if lost {
        warnings.push("OpenDocument save keeps values, formulas, formats, merged cells, column widths and row heights; charts, pictures, shapes, comments, conditional formats, data validation, tables and PivotTables (their values stay) are not saved in .ods.".into());
    }
    let null_date = if wb.date_system == DateSystem::D1904 {
        "<table:calculation-settings><table:null-date table:date-value=\"1904-01-01\"/></table:calculation-settings>"
    } else {
        ""
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-content{NS}><office:automatic-styles><style:style style:name=\"taHidden\" style:family=\"table\"><style:table-properties table:display=\"false\"/></style:style>{}</office:automatic-styles><office:body><office:spreadsheet>{null_date}{tables}{}</office:spreadsheet></office:body></office:document-content>",
        auto.xml,
        names_xml(wb)
    )
}

#[cfg(test)]
mod tests {
    use super::{data_style_xml, date_kind};

    #[test]
    fn format_codes_become_data_styles() {
        assert_eq!(
            data_style_xml("N1", "#,##0.00").as_deref(),
            Some(
                "<number:number-style style:name=\"N1\"><number:number number:decimal-places=\"2\" number:min-decimal-places=\"2\" number:min-integer-digits=\"1\" number:grouping=\"true\"/></number:number-style>"
            )
        );
        assert!(data_style_xml("N1", "0.0%").unwrap().starts_with("<number:percentage-style"));
        assert!(data_style_xml("N1", "[$₹-4009]#,##0.00").unwrap().contains("<number:currency-symbol>₹</number:currency-symbol>"));
        let d = data_style_xml("N1", "dd/mm/yyyy").unwrap();
        assert!(d.starts_with("<number:date-style") && d.contains("<number:month number:style=\"long\"/>"), "{d}");
        let t = data_style_xml("N1", "h:mm AM/PM").unwrap();
        assert!(t.starts_with("<number:time-style") && t.contains("<number:minutes number:style=\"long\"/>") && t.contains("am-pm"), "{t}");
        assert_eq!(data_style_xml("N1", "General"), None);
        assert_eq!(date_kind("yyyy-mm-dd"), Some(true));
        assert_eq!(date_kind("[h]:mm:ss"), Some(false));
        assert_eq!(date_kind("0.00"), None);
        assert_eq!(date_kind("\"days\" 0"), None);
    }
}
