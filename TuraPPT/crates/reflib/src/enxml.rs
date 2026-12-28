//! EndNote's XML record format: what its File › Export writes as "XML" (`<xml><records><record>…`)
//! and what its citation fields embed for each cited reference (the traveling library). Text
//! values may be wrapped in `<style>` elements (exports) or plain (fields); both read the same.

use craft_xml::{El, esc};

use crate::text::{bare_doi, squash, year_of};
use crate::{MAX_LIST, Record};

/// EndNote's reference type numbers for the type names RIS, MEDLINE and BibTeX map to.
pub const TYPES: &[(&str, u16)] = &[
    ("Generic", 13),
    ("Journal Article", 17),
    ("Book", 6),
    ("Book Section", 5),
    ("Edited Book", 28),
    ("Conference Proceedings", 10),
    ("Conference Paper", 47),
    ("Report", 27),
    ("Thesis", 32),
    ("Web Page", 12),
    ("Electronic Article", 43),
    ("Magazine Article", 19),
    ("Newspaper Article", 23),
    ("Patent", 25),
    ("Dataset", 59),
    ("Government Document", 46),
    ("Manuscript", 36),
];

/// EndNote's number for a type name (Generic's when unknown).
pub fn type_number(name: &str) -> u16 {
    TYPES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map_or(13, |(_, k)| *k)
}

/// The text of an element, `<style>` wrappers and line breaks taken out.
fn val(e: Option<&El>) -> String {
    e.map(|e| squash(&e.deep_text())).unwrap_or_default()
}

fn list(e: Option<&El>, child: &str) -> Vec<String> {
    e.map(|e| e.find_all(child).map(|c| squash(&c.deep_text())).filter(|s| !s.is_empty()).take(MAX_LIST).collect()).unwrap_or_default()
}

/// One `<record>` element as a [`Record`].
pub fn record_from(r: &El) -> Record {
    let titles = r.child("titles");
    let periodical = r.child("periodical");
    let ref_type = r.child("ref-type");
    let mut rec = Record {
        rec_number: val(r.child("rec-number")).trim().parse().unwrap_or(0),
        db_id: r.child("foreign-keys").and_then(|k| k.child("key")).and_then(|k| k.attr("db-id")).unwrap_or("").to_string(),
        ref_type: ref_type.and_then(|t| t.attr("name")).unwrap_or("").to_string(),
        ref_type_num: val(ref_type).trim().parse().unwrap_or(0),
        authors: list(r.child("contributors").and_then(|c| c.child("authors")), "author"),
        editors: list(r.child("contributors").and_then(|c| c.child("secondary-authors")), "author"),
        title: val(titles.and_then(|t| t.child("title"))),
        journal: [val(periodical.and_then(|p| p.child("full-title"))), val(titles.and_then(|t| t.child("secondary-title")))]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or_default(),
        journal_abbr: [val(periodical.and_then(|p| p.child("abbr-1"))), val(titles.and_then(|t| t.child("alt-title")))]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or_default(),
        year: val(r.child("dates").and_then(|d| d.child("year"))),
        date: val(r.child("dates").and_then(|d| d.child("pub-dates")).and_then(|p| p.child("date"))),
        volume: val(r.child("volume")),
        issue: val(r.child("number")),
        pages: val(r.child("pages")),
        edition: val(r.child("edition")),
        publisher: val(r.child("publisher")),
        place: val(r.child("pub-location")),
        isbn: val(r.child("isbn")),
        doi: String::new(),
        urls: list(r.child("urls"), "url"),
        keywords: list(r.child("keywords"), "keyword"),
        abstract_text: val(r.child("abstract")),
        accession: val(r.child("accession-num")),
        language: val(r.child("language")),
        label: val(r.child("label")),
        zotero_key: String::new(),
    };
    let doi_text = val(r.child("electronic-resource-num"));
    rec.doi = bare_doi(&doi_text);
    if rec.doi.is_empty() {
        rec.doi = doi_text;
    }
    if rec.ref_type.is_empty() {
        rec.ref_type = crate::enxml::TYPES.iter().find(|(_, k)| *k == rec.ref_type_num).map_or("Generic", |(n, _)| n).to_string();
    }
    if rec.ref_type_num == 0 {
        rec.ref_type_num = type_number(&rec.ref_type);
    }
    if rec.year.len() > 4 {
        let y = year_of(&rec.year);
        if !y.is_empty() {
            rec.year = y;
        }
    }
    rec.bound();
    rec
}

/// The records of an EndNote XML export.
pub fn parse(bytes: &[u8]) -> Result<Vec<Record>, String> {
    let root = craft_xml::parse(bytes).map_err(|e| format!("not readable as EndNote XML: {e}"))?;
    let records: Vec<Record> =
        if root.name == "record" { vec![record_from(&root)] } else { root.find_all("record").take(crate::MAX_RECORDS).map(record_from).collect() };
    Ok(records)
}

fn leaf(out: &mut String, name: &str, v: &str) {
    if !v.trim().is_empty() {
        out.push_str(&format!("<{name}>{}</{name}>", esc(v)));
    }
}

/// A record as EndNote's `<record>` element, values as plain text, elements in the order its
/// exports write them.
pub fn record_xml(r: &Record) -> String {
    let mut o = String::from("<record>");
    if r.rec_number > 0 {
        leaf(&mut o, "rec-number", &r.rec_number.to_string());
        if !r.db_id.is_empty() {
            o.push_str(&format!(r#"<foreign-keys><key app="EN" db-id="{}">{}</key></foreign-keys>"#, craft_xml::esc_attr(&r.db_id), r.rec_number));
        }
    }
    let ty = if r.ref_type.is_empty() { "Generic" } else { r.ref_type.as_str() };
    let num = if r.ref_type_num == 0 { type_number(ty) } else { r.ref_type_num };
    o.push_str(&format!(r#"<ref-type name="{}">{num}</ref-type>"#, craft_xml::esc_attr(ty)));
    if !r.authors.is_empty() || !r.editors.is_empty() {
        o.push_str("<contributors>");
        for (tag, names) in [("authors", &r.authors), ("secondary-authors", &r.editors)] {
            if !names.is_empty() {
                o.push_str(&format!("<{tag}>"));
                for a in names {
                    leaf(&mut o, "author", a);
                }
                o.push_str(&format!("</{tag}>"));
            }
        }
        o.push_str("</contributors>");
    }
    o.push_str("<titles>");
    leaf(&mut o, "title", &r.title);
    leaf(&mut o, "secondary-title", &r.journal);
    leaf(&mut o, "alt-title", &r.journal_abbr);
    o.push_str("</titles>");
    if !r.journal.is_empty() && ty == "Journal Article" {
        o.push_str("<periodical>");
        leaf(&mut o, "full-title", &r.journal);
        leaf(&mut o, "abbr-1", &r.journal_abbr);
        o.push_str("</periodical>");
    }
    leaf(&mut o, "pages", &r.pages);
    leaf(&mut o, "volume", &r.volume);
    leaf(&mut o, "number", &r.issue);
    leaf(&mut o, "edition", &r.edition);
    if !r.keywords.is_empty() {
        o.push_str("<keywords>");
        for k in &r.keywords {
            leaf(&mut o, "keyword", k);
        }
        o.push_str("</keywords>");
    }
    if !r.year.is_empty() || !r.date.is_empty() {
        o.push_str("<dates>");
        leaf(&mut o, "year", &r.year);
        if !r.date.is_empty() {
            o.push_str("<pub-dates>");
            leaf(&mut o, "date", &r.date);
            o.push_str("</pub-dates>");
        }
        o.push_str("</dates>");
    }
    leaf(&mut o, "pub-location", &r.place);
    leaf(&mut o, "publisher", &r.publisher);
    leaf(&mut o, "isbn", &r.isbn);
    leaf(&mut o, "accession-num", &r.accession);
    leaf(&mut o, "label", &r.label);
    if !r.urls.is_empty() {
        o.push_str("<urls><related-urls>");
        for u in &r.urls {
            leaf(&mut o, "url", u);
        }
        o.push_str("</related-urls></urls>");
    }
    leaf(&mut o, "electronic-resource-num", &r.doi);
    leaf(&mut o, "language", &r.language);
    o.push_str("</record>");
    o
}

/// Records as an EndNote XML file, which EndNote's File › Import reads (format "EndNote
/// generated XML").
pub fn export(records: &[&Record]) -> String {
    let mut o = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" ?><xml><records>");
    for r in records {
        let mut x = record_xml(r);
        // The abstract travels with an export, not with a citation field (EndNote's own rule).
        if !r.abstract_text.is_empty()
            && let Some(at) = x.rfind("</record>")
        {
            x.insert_str(at, &format!("<abstract>{}</abstract>", esc(&r.abstract_text)));
        }
        o.push_str(&x);
    }
    o.push_str("</records></xml>");
    o
}
