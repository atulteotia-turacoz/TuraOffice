//! A Word template (.dotx/.dotm) used as File › New's starting point: what the template holds
//! comes along into the new document and survives its save and reopen, the new document is
//! attached to the template, and a macro template's project stays in the template.
//!
//! The templates are synthetic ("Example Pharma", made-up colours), made with the app's own
//! commands and kept in memory.

use serde_json::json;
use turaword_doc::StoryRef;
use turaword_doc::props::{Rgb, TextColor};
use turaword_engine::Session;
use turaword_engine::io::{open_bytes, save_bytes};

/// A made-up accent colour.
const ACCENT: Rgb = Rgb(0x2B, 0x6C, 0x8F);

fn b64(bytes: &[u8]) -> String {
    turaword_engine::cmd::insert::base64_encode(bytes)
}

/// A template with a heading colour, page setup, a cover page with content controls, a different
/// first page header and an every-page footer, and a building block of its own.
fn example_template() -> turaword_doc::Document {
    let mut t = Session::new(turaword_doc::Document::new());
    t.run("styles.modify", &json!({"style": "Heading1", "chr": {"color": "2B6C8F"}})).unwrap();
    t.run("layout.margins", &json!({"top": 90, "bottom": 80, "left": 70, "right": 60})).unwrap();
    t.run("text.insert", &json!({"text": "Body text"})).unwrap();
    t.run("insert.coverPage", &json!({"title": "Example Pharma report", "subtitle": "Draft"})).unwrap();
    // A plain-text control for the version, on the cover page.
    t.run("caret.docStart", &json!({})).unwrap();
    t.run("developer.plainText", &json!({"title": "Version", "tag": "version"})).unwrap();
    t.run("layout.differentFirstPage", &json!({"value": true})).unwrap();
    t.run("insert.editHeader", &json!({"page": 0})).unwrap();
    t.run("text.insert", &json!({"text": "First page header"})).unwrap();
    t.run("insert.closeHeader", &json!({})).unwrap();
    t.run("insert.editHeader", &json!({"page": 1})).unwrap();
    t.run("text.insert", &json!({"text": "Running header"})).unwrap();
    t.run("insert.closeHeader", &json!({})).unwrap();
    t.run("insert.editFooter", &json!({"page": 1})).unwrap();
    t.run("insert.pageNumber", &json!({"position": "current"})).unwrap();
    t.run("insert.closeHeader", &json!({})).unwrap();
    // A building block kept in the template.
    t.run("caret.docEnd", &json!({})).unwrap();
    t.run("text.newParagraph", &json!({})).unwrap();
    t.run("text.insert", &json!({"text": "Confidential: Example Pharma"})).unwrap();
    t.run("caret.home", &json!({"extend": true})).unwrap();
    t.run("insert.quickParts", &json!({"save": "Confidential line", "in": "document"})).unwrap();
    t.doc.clone()
}

fn header_text(doc: &turaword_doc::Document, id: Option<u32>) -> String {
    id.map(|id| doc.plain_text(StoryRef::Part(id))).unwrap_or_default()
}

/// A template's styles, page setup, cover page, content controls, headers and footers (first
/// page different) and building blocks come into a new document made from it, and survive that
/// document's save as .docx and reopen; the document is attached to the template throughout.
#[test]
fn a_template_s_parts_come_into_a_new_document_and_survive_its_save() {
    let template = example_template();
    assert!(!template.glossary.is_empty(), "the synthetic template holds a building block");
    let dotx = save_bytes("Example Pharma report.dotx", &template).unwrap();

    let mut s = Session::new(turaword_doc::Document::new());
    s.run("file.newFromTemplate", &json!({"path": "/templates/Example Pharma report.dotx", "data": b64(&dotx), "replaceBlank": true})).unwrap();
    let back = open_bytes("New.docx", &save_bytes("New.docx", &s.doc).unwrap()).unwrap();

    for doc in [&s.doc, &back] {
        assert_eq!(doc.settings.attached_template.as_deref(), Some("/templates/Example Pharma report.dotx"));
        let h1 = doc.styles.styles.iter().find(|st| st.id == "Heading1").expect("Heading 1");
        assert_eq!(h1.chr.color, Some(TextColor::Rgb(ACCENT)));
        let sect = &doc.last_section;
        assert_eq!((sect.margin_top, sect.margin_bottom, sect.margin_left, sect.margin_right), (90.0, 80.0, 70.0, 60.0));
        assert!(sect.title_page, "different first page");
        assert_eq!(header_text(doc, sect.headers.first), "First page header");
        assert_eq!(header_text(doc, sect.headers.default), "Running header");
        assert!(sect.footers.default.is_some_and(|id| doc.parts.contains_key(&id)), "the page number footer");
        let body = doc.plain_text(StoryRef::Body);
        assert!(body.contains("Example Pharma report") && body.contains("Draft") && body.contains("Body text"), "{body}");
        let controls: Vec<String> = doc.control_ranges(StoryRef::Body).iter().map(|c| c.control.tag.clone()).collect();
        assert!(controls.iter().any(|t| t == "version"), "{controls:?}");
        assert!(doc.glossary.iter().any(|b| b.name == "Confidential line"), "the building block");
    }
}

/// A document made from a macro template is a document, not a template: the macro project stays
/// in the template (as in Word), so neither a .docm saved from it nor its open copy carries the
/// template's macros. Nothing runs them either way.
#[test]
fn a_document_from_a_macro_template_leaves_the_macros_in_the_template() {
    let mut template = turaword_doc::Document::from_text("Macro template");
    template.passthrough.insert("word/vbaProject.bin".into(), std::sync::Arc::new(vec![0xD0, 0xCF, 0x11, 0xE0, 1, 2, 3]));
    template.passthrough.insert("word/vbaData.xml".into(), std::sync::Arc::new(b"<wne:vbaSuppData/>".to_vec()));
    let related = "http://schemas.microsoft.com/office/2006/relationships/wordVbaData\tword/vbaData.xml\tapplication/vnd.ms-word.vbaData+xml\n";
    template.passthrough.insert("wordcraft:vbaProject.related".into(), std::sync::Arc::new(related.as_bytes().to_vec()));
    let dotm = save_bytes("m.dotm", &template).unwrap();
    assert!(open_bytes("m.dotm", &dotm).unwrap().passthrough.contains_key("word/vbaProject.bin"), "the template has its project");

    let mut s = Session::new(turaword_doc::Document::new());
    s.run("file.newFromTemplate", &json!({"path": "m.dotm", "data": b64(&dotm), "replaceBlank": true})).unwrap();
    assert!(s.doc.plain_text(StoryRef::Body).contains("Macro template"));
    for part in ["word/vbaProject.bin", "word/vbaData.xml", "wordcraft:vbaProject.related"] {
        assert!(!s.doc.passthrough.contains_key(part), "{part}");
    }
    let docm = open_bytes("n.docm", &save_bytes("n.docm", &s.doc).unwrap()).unwrap();
    assert!(!docm.passthrough.contains_key("word/vbaProject.bin"));
}
