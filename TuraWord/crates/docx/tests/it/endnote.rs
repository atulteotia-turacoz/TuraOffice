//! Documents cited with EndNote's word-processor add-in: `ADDIN EN.CITE` fields with the record
//! XML in the code, the same with the XML base64 in `w:fldData` and a nested `ADDIN
//! EN.CITE.DATA` field, and the `ADDIN EN.REFLIST` bibliography. Opening and saving must keep
//! every piece, so the add-in still finds its citations. All markup here is synthetic, written
//! from ECMA-376 (§17.16.13 `fldData`) and the field codes as the add-in's users see them.

use base64::Engine;
use turaword_doc::{Document, InlineObject, Path, StoryRef};
use turaword_docx::{read, write};

const W_NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
const ROOT_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

const INLINE: &str = "<EndNote><Cite><Author>Rivera</Author><Year>2019</Year><RecNum>3</RecNum><DisplayText>[1]</DisplayText><record><rec-number>3</rec-number><ref-type name=\"Journal Article\">17</ref-type><contributors><authors><author>Rivera, Alex</author></authors></contributors><titles><title>Sleep &amp; memory</title></titles><dates><year>2019</year></dates></record></Cite></EndNote>";
const DATA_XML: &str = "<EndNote><Cite><Author>Mei</Author><Year>2021</Year><RecNum>8</RecNum><DisplayText>[2]</DisplayText><record><rec-number>8</rec-number><titles><title>A long abstract-bearing record</title></titles></record></Cite></EndNote>";

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = craft_zip::Writer::new();
    for (name, bytes) in entries {
        zw.add(name, bytes, craft_zip::Compression::Deflated).unwrap();
    }
    zw.finish().unwrap()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
fn fld(kind: &str) -> String {
    format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#)
}
fn begin_data(b64: &str) -> String {
    format!(r#"<w:r><w:fldChar w:fldCharType="begin"><w:fldData xml:space="preserve">{b64}</w:fldData></w:fldChar></w:r>"#)
}
fn instr(s: &str) -> String {
    format!(r#"<w:r><w:instrText xml:space="preserve">{}</w:instrText></w:r>"#, esc(s))
}
fn t(s: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{s}</w:t></w:r>"#)
}

fn b64() -> String {
    base64::engine::general_purpose::STANDARD.encode(DATA_XML)
}

/// A citation with its XML in the code (split over two code runs, as the add-in writes long
/// codes), one with its XML in field data, and a two-entry bibliography.
fn endnote_docx() -> Vec<u8> {
    let (head, tail) = INLINE.split_at(40);
    let p0 = [
        t("Sleep matters "),
        fld("begin"),
        instr(&format!(" ADDIN EN.CITE {head}")),
        instr(tail),
        fld("separate"),
        t("[1]"),
        fld("end"),
        t(" and so does diet "),
        begin_data(&b64()),
        instr(" ADDIN EN.CITE "),
        begin_data(&b64()),
        instr(" ADDIN EN.CITE.DATA "),
        fld("end"),
        fld("separate"),
        t("[2]"),
        fld("end"),
        t("."),
    ]
    .concat();
    let p1 = format!("<w:p>{}{}{}{}</w:p>", fld("begin"), instr(" ADDIN EN.REFLIST "), fld("separate"), t("1. Rivera A. Sleep &amp; memory. 2019."));
    let p2 = format!("<w:p>{}{}</w:p>", t("2. Mei A. A long abstract-bearing record. 2021."), fld("end"));
    let doc = format!(r#"<w:document {W_NS}><w:body><w:p>{p0}</w:p>{p1}{p2}<w:p>{}</w:p></w:body></w:document>"#, t("After"));
    zip(&[("_rels/.rels", ROOT_RELS.as_bytes()), ("word/document.xml", doc.as_bytes())])
}

fn document_xml(docx: &[u8]) -> String {
    let mut z = craft_zip::Archive::open(docx, craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
    String::from_utf8(z.read("word/document.xml", 16 << 20).unwrap().unwrap()).unwrap()
}

/// The range fields' code and kept data, in document order.
fn starts(d: &Document) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for path in d.para_paths(StoryRef::Body) {
        for o in &d.para(StoryRef::Body, &path).unwrap().objects {
            if let InlineObject::FieldStart { instr, data, .. } = o {
                out.push((instr.clone(), data.clone()));
            }
        }
    }
    out
}

fn check(d: &Document) {
    let s = starts(d);
    assert_eq!(s.len(), 3, "{s:?}");
    assert_eq!(s[0].0, format!("ADDIN EN.CITE {INLINE}"), "the record XML in the code is whole, entities decoded");
    assert!(s[0].1.is_empty());
    assert_eq!(s[1].0, "ADDIN EN.CITE", "the nested data field is not folded into the code's text");
    // The begin's own data, then the nested EN.CITE.DATA field with its data.
    assert!(s[1].1.starts_with("<w:fldData"), "{}", s[1].1);
    assert_eq!(s[1].1.matches(&b64()).count(), 2, "both copies of the record are kept: {}", s[1].1);
    assert!(s[1].1.contains("ADDIN EN.CITE.DATA"));
    assert_eq!(s[2].0, "ADDIN EN.REFLIST");
    let text = |i: usize| d.para(StoryRef::Body, &Path::top(i)).unwrap().plain_text();
    assert_eq!(text(0), "Sleep matters [1] and so does diet [2].");
    assert_eq!(text(1), "1. Rivera A. Sleep & memory. 2019.");
    assert_eq!(text(2), "2. Mei A. A long abstract-bearing record. 2021.");
    let r = d.field_ranges(StoryRef::Body);
    let bib = r.iter().find(|f| f.instr == "ADDIN EN.REFLIST").unwrap();
    assert_eq!((bib.start.path.clone(), bib.end.path.clone()), (Path::top(1), Path::top(2)), "the bibliography spans its entries");
}

#[test]
fn endnote_fields_are_read_with_their_data() {
    check(&read(&endnote_docx()).unwrap());
}

#[test]
fn endnote_fields_round_trip() {
    let d = read(&endnote_docx()).unwrap();
    let out = write(&d).unwrap();
    let xml = document_xml(&out);
    // The add-in reads the data from both begins: the outer field's and the nested one's.
    assert_eq!(xml.matches("<w:fldData").count(), 2, "{xml}");
    assert_eq!(xml.matches(&b64()).count(), 2);
    let data_code = xml.find("ADDIN EN.CITE.DATA").unwrap();
    let outer_code = xml.find("ADDIN EN.CITE </w:instrText>").unwrap();
    assert!(outer_code < data_code, "the data field is nested in the citation's code");
    // Its own begin and end come before the citation's separator.
    let sep_after = xml[data_code..].find(r#"w:fldCharType="separate""#).unwrap() + data_code;
    assert!(xml[data_code..sep_after].contains(r#"w:fldCharType="end""#), "the nested field closes before the separator");
    assert!(xml.contains("ADDIN EN.REFLIST"));
    let again = read(&out).unwrap();
    check(&again);
    assert_eq!(starts(&again), starts(&d), "a second save changes nothing");
}
