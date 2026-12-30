//! EndNote citation fields through the commands, as the ribbon and agents drive them. All
//! references here are made up.

use serde_json::json;
use turaword_doc::props::VertAlign;
use turaword_doc::{Document, InlineObject, Path, StoryRef};

use super::*;
use crate::Session;

const RIS: &str = "TY  - JOUR\nAU  - Rivera, Alex B.\nAU  - Mei, Chris\nTI  - Sleep and memory\nT2  - Journal of Sleep Research\nJ2  - J Sleep Res\nPY  - 2019\nVL  - 28\nIS  - 3\nSP  - 112\nEP  - 119\nID  - 7\nER  - \nTY  - JOUR\nAU  - Okafor, Ngozi\nTI  - Statins and the heart\nT2  - Heart Journal\nJ2  - Heart J\nPY  - 2020\nVL  - 4\nSP  - 10\nEP  - 19\nID  - 8\nER  - \n";
const NBIB: &str =
    "PMID- 31234567\nTI  - Exercise in the elderly.\nFAU - Park, Jin\nDP  - 2018 May\nTA  - Age Ageing\nVI  - 47\nIP  - 2\nPG  - 20-29\n";
const BIB: &str = "@book{lee, author = {Dana Lee}, title = {Clinical Trials}, publisher = {Example Press}, address = {Boston}, year = {2021}}";
const ENXML: &str = r#"<xml><records><record><rec-number>9</rec-number><ref-type name="Journal Article">17</ref-type><contributors><authors><author>Zhou, Wei</author></authors></contributors><titles><title>Diet and diabetes</title><secondary-title>Diabetes Care</secondary-title></titles><dates><year>2017</year></dates><volume>40</volume><pages>1-9</pages></record></records></xml>"#;

fn session() -> Session {
    let mut s = Session::new(Document::new());
    // EndNote XML first: its record keeps number 9; the RIS file has 7 and 8; the others get 10 and 11.
    for (text, format) in [(ENXML, "xml"), (RIS, "ris"), (NBIB, "auto"), (BIB, "bib")] {
        s.run("endnote.import", &json!({"text": text, "format": format})).unwrap();
    }
    s
}

fn body(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

fn para(s: &Session, i: usize) -> String {
    s.doc.para(StoryRef::Body, &Path::top(i)).map(|p| p.plain_text()).unwrap_or_default()
}

#[test]
fn each_format_imports_into_the_library() {
    let mut s = session();
    assert_eq!(s.reflib.records.len(), 5);
    let r = s.run("endnote.library", &json!({"query": "sleep"})).unwrap();
    assert_eq!(r["matches"], 1);
    assert_eq!(r["records"][0]["id"], 7);
    // The same file again adds nothing.
    let again = s.run("endnote.import", &json!({"text": RIS})).unwrap();
    assert_eq!((again["added"].as_u64(), again["skipped"].as_u64()), (Some(0), Some(2)));
    assert!(s.run("endnote.import", &json!({"text": "not references"})).is_err());
    let undo = s.undo_depth();
    s.run("endnote.libraryRemove", &json!({"ids": [9]})).unwrap();
    assert_eq!(s.reflib.records.len(), 4);
    assert_eq!(s.undo_depth(), undo, "the library is not the document: no undo step");
}

#[test]
fn citations_number_in_order_of_appearance() {
    let mut s = session();
    s.run("text.insert", &json!({"text": "Sleep matters"})).unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [7]})).unwrap();
    s.run("text.insert", &json!({"text": " and statins help"})).unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [8]})).unwrap();
    s.run("text.insert", &json!({"text": " but sleep"})).unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [7]})).unwrap();
    assert_eq!(para(&s, 0), "Sleep matters(1) and statins help(2) but sleep(1)");
    // The bibliography went in at the end, Vancouver, in order of first citation.
    assert_eq!(para(&s, 1), "1.\tRivera AB, Mei C. Sleep and memory. J Sleep Res. 2019;28(3):112-119.");
    assert_eq!(para(&s, 2), "2.\tOkafor N. Statins and the heart. Heart J. 2020;4:10-19.");
    let fields = citation_fields(&s.doc);
    assert_eq!(fields.len(), 3);
    assert!(
        fields[0].instr.starts_with("ADDIN EN.CITE <EndNote><Cite><Author>Rivera</Author><Year>2019</Year><RecNum>7</RecNum>"),
        "{}",
        fields[0].instr
    );
    assert!(fields[0].instr.contains("<DisplayText>(1)</DisplayText>"));
    assert!(reflist(&s.doc).is_some());
    // A citation of the second reference before the first renumbers both.
    s.sel = Selection::caret(Pos::new(StoryRef::Body, Path::top(0), 0));
    s.run("endnote.insertCitation", &json!({"ids": [8]})).unwrap();
    assert!(para(&s, 0).starts_with("(1)Sleep matters(2) and statins help(1) but sleep(2)"), "{}", para(&s, 0));
    assert!(para(&s, 1).starts_with("1.\tOkafor N."), "{}", para(&s, 1));
}

#[test]
fn several_references_in_one_citation_and_editing_it() {
    let mut s = session();
    s.run("text.insert", &json!({"text": "Many studies"})).unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [7, 8, 9]})).unwrap();
    assert_eq!(para(&s, 0), "Many studies(1-3)");
    // The caret right after the citation is outside it; put it inside to edit.
    let f = citation_fields(&s.doc).remove(0);
    s.sel = Selection::caret(f.content_start());
    let listed = s.run("endnote.citations", &json!({})).unwrap();
    assert_eq!(listed["current"], 0);
    assert_eq!(listed["citations"][0]["items"].as_array().map(Vec::len), Some(3));
    // Remove #8 and reorder: two references left.
    s.run("endnote.editCitation", &json!({"items": [{"id": 9}, {"id": 7, "pages": "113"}]})).unwrap();
    assert_eq!(para(&s, 0), "Many studies(1, 2)");
    let items = &citation_fields(&s.doc)[0].items;
    assert_eq!(items.iter().map(|i| i.record.rec_number).collect::<Vec<_>>(), [9, 7]);
    assert_eq!(items[1].pages, "113");
    assert!(para(&s, 1).contains("Zhou W"), "numbered by order in the citation: {}", para(&s, 1));
    // Author-date: exclude the author.
    s.run("endnote.style", &json!({"style": "APA 7th"})).unwrap();
    let f = citation_fields(&s.doc).remove(0);
    s.sel = Selection::caret(f.content_start());
    s.run("endnote.editCitation", &json!({"items": [{"id": 7, "excludeAuthor": true, "prefix": "see "}]})).unwrap();
    assert_eq!(para(&s, 0), "Many studies(see 2019)");
    // No references left: the citation and the bibliography go.
    let f = citation_fields(&s.doc).remove(0);
    s.sel = Selection::caret(f.content_start());
    s.run("endnote.editCitation", &json!({"items": []})).unwrap();
    assert_eq!(body(&s).trim(), "Many studies");
    assert!(reflist(&s.doc).is_none());
}

#[test]
fn styles_change_citations_and_bibliography() {
    let mut s = session();
    s.run("text.insert", &json!({"text": "A"})).unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [8]})).unwrap();
    s.run("text.insert", &json!({"text": " B"})).unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [7]})).unwrap();
    s.run("endnote.style", &json!({"style": "APA 7th"})).unwrap();
    assert_eq!(para(&s, 0), "A(Okafor, 2020) B(Rivera & Mei, 2019)");
    // Author-date bibliographies are alphabetical, without numbers.
    assert!(para(&s, 1).starts_with("Okafor, N. (2020)."), "{}", para(&s, 1));
    assert!(para(&s, 2).starts_with("Rivera, A. B., & Mei, C. (2019)."), "{}", para(&s, 2));
    s.run("endnote.style", &json!({"style": "AMA 11th"})).unwrap();
    assert_eq!(para(&s, 0), "A1 B2");
    let p = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
    let one = p.text.find('1').unwrap();
    assert_eq!(p.props_of_char(one).vert_align, Some(VertAlign::Superscript), "AMA numbers are raised");
    assert_ne!(p.props_of_char(0).vert_align, Some(VertAlign::Superscript));
    s.run("endnote.style", &json!({"style": "Vancouver"})).unwrap();
    let p = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
    assert_ne!(p.props_of_char(p.text.find('(').unwrap()).vert_align, Some(VertAlign::Superscript), "back on the line");
    assert!(s.run("endnote.style", &json!({"style": "No Such Style"})).is_err());
    assert_eq!(layout(&s.doc).style, "Vancouver", "kept in the document");
}

#[test]
fn unformatted_citations_both_ways() {
    let mut s = session();
    s.run("text.insert", &json!({"text": "Sleep"})).unwrap();
    s.run("endnote.insertCitation", &json!({"items": [{"id": 7, "pages": "112", "prefix": "see "}]})).unwrap();
    s.run("endnote.unformat", &json!({})).unwrap();
    assert_eq!(body(&s).trim(), "Sleep{see \\Rivera, 2019 #7@112}");
    assert!(citation_fields(&s.doc).is_empty());
    assert!(reflist(&s.doc).is_none(), "the bibliography goes with the formatting");
    s.run("endnote.update", &json!({})).unwrap();
    assert_eq!(para(&s, 0), "Sleep(see 1, p. 112)");
    let it = &citation_fields(&s.doc)[0].items[0];
    assert_eq!((it.prefix.as_str(), it.pages.as_str(), it.record.rec_number), ("see ", "112", 7));
}

#[test]
fn typed_citations_are_formatted_and_unknown_ones_left() {
    let mut s = session();
    s.run("text.insert", &json!({"text": "Exercise {Park, 2018} and diet {Zhou, 2017 #9; Lee, 2021} and {Nobody, 1900 #999} {not a citation}."}))
        .unwrap();
    let r = s.run("endnote.update", &json!({})).unwrap();
    assert_eq!(r["unmatched"], json!(["{Nobody, 1900 #999}"]));
    assert_eq!(para(&s, 0), "Exercise (1) and diet (2, 3) and {Nobody, 1900 #999} {not a citation}.");
    assert_eq!(citation_fields(&s.doc).len(), 2);
    assert!(has_typed_citations(&s.doc), "the unknown one is still typed");
}

#[test]
fn instant_formatting_off_inserts_typed_citations() {
    let mut s = session();
    s.run("endnote.instantFormatting", &json!({"on": false})).unwrap();
    s.run("text.insert", &json!({"text": "Sleep "})).unwrap();
    let r = s.run("endnote.insertCitation", &json!({"ids": [7]})).unwrap();
    assert_eq!(r["formatted"], false);
    assert_eq!(body(&s).trim(), "Sleep {Rivera, 2019 #7}");
    s.run("endnote.instantFormatting", &json!({"on": true})).unwrap();
    assert_eq!(para(&s, 0), "Sleep (1)", "turning it on formats what is waiting");
}

#[test]
fn plain_text_keeps_the_text_without_fields() {
    let mut s = session();
    s.run("text.insert", &json!({"text": "Sleep"})).unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [7]})).unwrap();
    let before = body(&s);
    s.run("endnote.plainText", &json!({})).unwrap();
    assert_eq!(body(&s), before);
    assert!(s.doc.field_ranges(StoryRef::Body).is_empty());
    assert!(s.run("endnote.plainText", &json!({})).is_err(), "nothing left to convert");
}

#[test]
fn bibliography_layout_applies() {
    let mut s = session();
    s.run("text.insert", &json!({"text": "Sleep"})).unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [7]})).unwrap();
    s.run(
        "endnote.bibliographyLayout",
        &json!({"title": "References", "font": "Arial", "size": 10, "hangingIndent": 18, "spaceAfter": 6, "lineSpacing": 1.5, "startNumber": 5}),
    )
    .unwrap();
    assert_eq!(para(&s, 1), "References");
    assert!(para(&s, 2).starts_with("5.\tRivera"), "{}", para(&s, 2));
    assert_eq!(para(&s, 0), "Sleep(5)");
    let p = s.doc.para(StoryRef::Body, &Path::top(2)).unwrap();
    assert_eq!(p.props.indent_left, Some(18.0));
    assert_eq!(p.props.space_after, Some(6.0));
    assert_eq!(p.props_of_char(4).font.as_deref(), Some("Arial"));
    assert!(s.run("endnote.bibliographyLayout", &json!({"size": -3})).is_err());
}

#[test]
fn citations_travel_with_the_document_through_docx() {
    let mut s = session();
    s.run("text.insert", &json!({"text": "Sleep"})).unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [7, 8]})).unwrap();
    let bytes = turaword_docx::write(&s.doc).unwrap();
    let doc = turaword_docx::read(&bytes).unwrap();
    let mut other = Session::new(doc);
    // No library here: the document's own records are enough to cite and update.
    assert!(other.reflib.records.is_empty());
    let recs = traveling_library(&other.doc);
    assert_eq!(recs.iter().map(|r| r.rec_number).collect::<Vec<_>>(), [7, 8]);
    assert_eq!(recs[0].journal_abbr, "J Sleep Res");
    let len = other.doc.para(StoryRef::Body, &Path::top(0)).unwrap().text.len();
    other.sel = Selection::caret(Pos::new(StoryRef::Body, Path::top(0), len));
    other.run("text.insert", &json!({"text": " again"})).unwrap();
    other.run("endnote.insertCitation", &json!({"ids": [8]})).unwrap();
    assert!(para(&other, 0).ends_with("(1, 2) again(2)"), "{}", para(&other, 0));
    let r = other.run("endnote.exportTraveling", &json!({})).unwrap();
    let xml = r["xml"].as_str().unwrap();
    assert_eq!(turaword_reflib::enxml::parse(xml.as_bytes()).unwrap().len(), 2);
    assert_eq!(layout(&other.doc).style, "Vancouver");
}

#[test]
fn a_word_citation_with_field_data_keeps_its_code() {
    use base64::Engine;
    let mut s = session();
    s.run("text.insert", &json!({"text": "Cited"})).unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [9]})).unwrap();
    // Make it look like the add-in's long form: the XML in field data.
    let f = citation_fields(&s.doc).remove(0);
    let xml = f.instr.strip_prefix("ADDIN EN.CITE ").unwrap().to_string();
    let b64 = base64::engine::general_purpose::STANDARD.encode(&xml);
    let data = format!(r#"<w:fldData xml:space="preserve">{b64}</w:fldData>"#);
    set_code(&mut s, &f.start, "ADDIN EN.CITE".into(), Some(data.clone())).unwrap();
    s.run("text.insert", &json!({"text": " x"})).unwrap();
    s.sel = Selection::caret(Pos::new(StoryRef::Body, Path::top(0), 0));
    s.run("endnote.insertCitation", &json!({"ids": [7]})).unwrap();
    let fields = citation_fields(&s.doc);
    assert_eq!(fields.len(), 2);
    assert_eq!(
        (fields[1].instr.as_str(), fields[1].data.as_str()),
        ("ADDIN EN.CITE", data.as_str()),
        "renumbering leaves the add-in's code as it was"
    );
    assert!(para(&s, 0).ends_with("Cited(2) x"), "{}", para(&s, 0));
    match s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().object_at(fields[1].start.off) {
        Some(InlineObject::FieldStart { data: d, .. }) => assert_eq!(d, &data),
        other => panic!("{other:?}"),
    }
}

#[test]
fn typing_after_an_author_date_citation_is_outside_it() {
    let mut s = session();
    s.run("endnote.style", &json!({"style": "APA 7th"})).unwrap();
    s.run("text.insert", &json!({"text": "A"})).unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [7, 8]})).unwrap();
    s.run("text.insert", &json!({"text": " B"})).unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [8]})).unwrap();
    assert_eq!(citation_fields(&s.doc).len(), 2, "{}", para(&s, 0));
    assert_eq!(para(&s, 0), "A(Rivera & Mei, 2019; Okafor, 2020) B(Okafor, 2020)");
}

/// A library file is opened directly and kept linked: its references come in once, citing one
/// works, and when the library changes a refresh replaces exactly the references it gave. The
/// library's files are only read. (The fixture databases are reflib's, made up.)
#[test]
fn a_linked_library_is_read_directly_and_followed() {
    let dir = std::env::temp_dir().join(format!("turaword-enl-{}", std::process::id()));
    let data = dir.join("My Refs.Data").join("sdb");
    std::fs::create_dir_all(&data).unwrap();
    let enl = dir.join("My Refs.enl");
    std::fs::write(&enl, b"library").unwrap();
    let db = data.join("sdb.eni");
    std::fs::write(&db, include_bytes!("../../../../reflib/fixtures/library.eni")).unwrap();
    let mut s = Session::new(Document::new());
    s.run("endnote.import", &json!({"text": ENXML, "format": "xml"})).unwrap();
    let path = enl.to_str().unwrap();
    // Picked through Import, the library file is linked.
    let r = s.run("endnote.import", &json!({"path": path})).unwrap();
    assert_eq!((r["read"].as_u64(), r["added"].as_u64()), (Some(43), Some(43)), "{r}");
    assert_eq!(s.run("endnote.library", &json!({})).unwrap()["linked"].as_str(), Some(path));
    let hit = s.run("endnote.library", &json!({"query": "rivera sleep"})).unwrap();
    let id = hit["records"][0]["id"].as_u64().unwrap();
    s.run("endnote.insertCitation", &json!({"ids": [id]})).unwrap();
    assert!(body(&s).contains('1') || body(&s).contains("Rivera"), "{}", body(&s));
    // Unchanged: nothing is read again.
    assert_eq!(s.run("endnote.refreshLibrary", &json!({})).unwrap()["refreshed"], false);
    // The library changes in EndNote: the refresh replaces its references and keeps the imported one.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&db, include_bytes!("../../../../reflib/fixtures/wal.eni")).unwrap();
    let r = s.run("endnote.refreshLibrary", &json!({})).unwrap();
    assert_eq!((r["refreshed"].as_bool(), r["replaced"].as_u64(), r["added"].as_u64()), (Some(true), Some(43), Some(1)), "{r}");
    let total = s.run("endnote.library", &json!({})).unwrap()["total"].as_u64();
    assert_eq!(total, Some(2), "the XML import stays, the library's one reference replaced its 43");
    // The citation still carries its reference (the document's own copy).
    assert!(!traveling_library(&s.doc).is_empty());
    assert_eq!(std::fs::read(&enl).unwrap(), b"library", "the library file is never written");
    let r = s.run("endnote.unlinkLibrary", &json!({"remove": true})).unwrap();
    assert_eq!(r["removed"].as_u64(), Some(1));
    assert!(s.run("endnote.linkLibrary", &json!({"path": dir.join("none.enl").to_str().unwrap()})).is_err());
    assert!(s.run("endnote.linkLibrary", &json!({"path": db.to_str().unwrap()})).is_err(), "only .enl files");
    let _ = std::fs::remove_dir_all(&dir);
}
