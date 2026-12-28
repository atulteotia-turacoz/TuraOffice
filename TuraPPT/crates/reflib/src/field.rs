//! EndNote's citation fields in documents.
//!
//! A citation is a field whose code is `ADDIN EN.CITE` followed by `<EndNote>` XML: one `<Cite>`
//! per reference cited there (its first author, year, record number, the options the writer
//! chose, the text shown and the reference's whole `<record>`). When that XML is long the add-in
//! puts it base64-encoded in the field's custom data instead, inside a field `ADDIN EN.CITE.DATA`
//! nested in the code. The bibliography is a field `ADDIN EN.REFLIST` around its entries.

use base64::Engine;
use craft_xml::{El, esc};

use crate::Record;

pub const CITE: &str = "ADDIN EN.CITE";
pub const DATA: &str = "ADDIN EN.CITE.DATA";
pub const REFLIST: &str = "ADDIN EN.REFLIST";

/// One reference in a citation, with how this citation shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CiteItem {
    pub record: Record,
    /// Text before and after the reference inside the citation (`see `, `, Table 2`).
    pub prefix: String,
    pub suffix: String,
    /// The pages cited (shown by styles that print cited pages).
    pub pages: String,
    pub exclude_author: bool,
    pub exclude_year: bool,
    /// Shown as `Author (Year)` in the text.
    pub author_year: bool,
    /// Listed in the bibliography, not shown in the text.
    pub hidden: bool,
}

/// Whether a field code is a citation (`ADDIN EN.CITE`, not its nested `EN.CITE.DATA`).
pub fn is_cite(instr: &str) -> bool {
    instr.trim_start().strip_prefix(CITE).is_some_and(|rest| !rest.starts_with('.'))
}

/// Whether a field code is the bibliography.
pub fn is_reflist(instr: &str) -> bool {
    instr.trim_start().strip_prefix(REFLIST).is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

/// Text as written in `<Prefix>` and `<Suffix>`: a backquote marks the character after it as
/// literal in typed citations (`` `, `` keeps a comma), and does not show.
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '`' {
            if let Some(n) = chars.next() {
                out.push(n);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn decode_data(data: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = data;
    while let Some(i) = rest.find("<w:fldData") {
        let after = rest.get(i..).unwrap_or("");
        let Some(gt) = after.find('>') else { break };
        let body = after.get(gt + 1..).unwrap_or("");
        let end = body.find("</w:fldData>").unwrap_or(body.len());
        let b64: String = body.get(..end).unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim_end_matches('\0')) {
            out.push(bytes_to_text(&bytes));
        }
        rest = body.get(end..).unwrap_or("");
    }
    out
}

fn bytes_to_text(b: &[u8]) -> String {
    // UTF-16 with a byte order mark, else UTF-8.
    if let Some(rest) = b.strip_prefix(&[0xff, 0xfe]) {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(b).trim_end_matches('\0').to_string()
}

/// The `<EndNote>` XML of a citation field: in its code, or base64 in its kept field data.
pub fn xml_of(instr: &str, data: &str) -> Option<String> {
    let code = instr.trim_start().strip_prefix(CITE)?.trim();
    if code.starts_with('<') {
        return Some(code.to_string());
    }
    decode_data(data).into_iter().rev().find(|x| x.trim_start().starts_with("<EndNote"))
}

fn flag(e: &El, name: &str) -> bool {
    e.attr(name).is_some_and(|v| v.trim() == "1" || v.eq_ignore_ascii_case("true"))
}

/// The references of a citation field, in order. `None` when the code holds no citation XML.
pub fn parse(instr: &str, data: &str) -> Option<Vec<CiteItem>> {
    let xml = xml_of(instr, data)?;
    let root = craft_xml::parse(xml.as_bytes()).ok()?;
    let items = root
        .children("Cite")
        .take(crate::MAX_LIST)
        .map(|c| {
            let text = |n: &str| c.child(n).map(|e| e.deep_text().to_string()).unwrap_or_default();
            let mut record = c.child("record").map(crate::enxml::record_from).unwrap_or_default();
            if record.rec_number == 0 {
                record.rec_number = text("RecNum").trim().parse().unwrap_or(0);
            }
            if record.authors.is_empty() && !text("Author").trim().is_empty() {
                record.authors.push(text("Author").trim().to_string());
            }
            if record.year.is_empty() {
                record.year = text("Year").trim().to_string();
            }
            CiteItem {
                record,
                prefix: unescape(&text("Prefix")),
                suffix: unescape(&text("Suffix")),
                pages: unescape(&text("Pages")),
                exclude_author: flag(c, "ExcludeAuth"),
                exclude_year: flag(c, "ExcludeYear"),
                author_year: flag(c, "AuthorYear"),
                hidden: flag(c, "Hidden"),
            }
        })
        .collect();
    Some(items)
}

/// The text shown that a citation field's XML records (`<DisplayText>` of its first `Cite`).
pub fn display_text(instr: &str, data: &str) -> Option<String> {
    let xml = xml_of(instr, data)?;
    let root = craft_xml::parse(xml.as_bytes()).ok()?;
    root.children("Cite").find_map(|c| c.child("DisplayText").map(|d| d.deep_text().to_string()))
}

/// The field code of a citation of `items`, showing `display`: `ADDIN EN.CITE <EndNote>…`, the
/// form the add-in reads and writes.
pub fn to_instr(items: &[CiteItem], display: &str) -> String {
    let mut x = String::from("<EndNote>");
    for (i, it) in items.iter().enumerate() {
        x.push_str("<Cite");
        for (on, name) in
            [(it.exclude_author, "ExcludeAuth"), (it.exclude_year, "ExcludeYear"), (it.author_year, "AuthorYear"), (it.hidden, "Hidden")]
        {
            if on {
                x.push_str(&format!(" {name}=\"1\""));
            }
        }
        x.push('>');
        let r = &it.record;
        let author = r.first_author_last();
        for (name, v) in [("Author", author.as_str()), ("Year", r.year.as_str())] {
            if !v.is_empty() {
                x.push_str(&format!("<{name}>{}</{name}>", esc(v)));
            }
        }
        x.push_str(&format!("<RecNum>{}</RecNum>", r.rec_number));
        for (name, v) in [("Prefix", &it.prefix), ("Suffix", &it.suffix), ("Pages", &it.pages)] {
            if !v.is_empty() {
                x.push_str(&format!("<{name}>{}</{name}>", esc(v)));
            }
        }
        if i == 0 {
            x.push_str(&format!("<DisplayText>{}</DisplayText>", esc(display)));
        }
        x.push_str(&crate::enxml::record_xml(r));
        x.push_str("</Cite>");
    }
    x.push_str("</EndNote>");
    format!("{CITE} {x}")
}
