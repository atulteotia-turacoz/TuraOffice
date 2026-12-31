//! The template builder and Make a template from this document, on synthetic choices
//! ("Example Pharma", made-up colours).

use serde_json::{Value, json};
use turaword_doc::props::{Rgb, TextColor};
use turaword_doc::{Document, StoryRef};

use crate::Session;

const PRIMARY: Rgb = Rgb(0x1F, 0x5A, 0x7A);
const SECONDARY: Rgb = Rgb(0x8A, 0x3B, 0x5C);

fn b64(bytes: &[u8]) -> String {
    crate::cmd::insert::base64_encode(bytes)
}

fn full_choices() -> Value {
    json!({
        "name": "Example Pharma report",
        "client": "Example Pharma",
        "category": "Report",
        "colors": {"primary": "1F5A7A", "secondary": "#8A3B5C", "accent": "D9A441"},
        "fonts": {"heading": "Georgia", "body": "Arial"},
        "page": {"size": "A4", "margins": 72},
        "logo": {"data": b64(&crate::tests::tiny_png()), "width": 90, "pages": "first", "align": "right"},
        "header": "Example Pharma report",
        "footer": {"confidentiality": "Confidential: for internal use", "documentCode": "EP-REP-001", "pageNumbers": true},
        "headingNumbers": true,
        "starter": "imrad",
    })
}

fn part_text(doc: &Document, id: Option<u32>) -> String {
    id.map(|id| doc.plain_text(StoryRef::Part(id))).unwrap_or_default()
}

fn part_has_field(doc: &Document, id: Option<u32>, instr: &str) -> bool {
    let Some(story) = id.and_then(|id| doc.story(StoryRef::Part(id))) else { return false };
    story.iter().any(|b| {
        b.as_para().is_some_and(|p| p.objects.iter().any(|o| matches!(o, turaword_doc::InlineObject::Field { instr: i, .. } if i.trim() == instr)))
    })
}

fn style_color(doc: &Document, id: &str) -> Option<TextColor> {
    doc.styles.styles.iter().find(|st| st.id == id).and_then(|st| st.chr.color)
}

/// Everything the builder was asked for is in the template it makes.
fn check_built(doc: &Document) {
    assert_eq!(style_color(doc, "Heading1"), Some(TextColor::Rgb(PRIMARY)));
    assert_eq!(style_color(doc, "Title"), Some(TextColor::Rgb(PRIMARY)));
    assert_eq!(style_color(doc, "Subtitle"), Some(TextColor::Rgb(SECONDARY)));
    assert_eq!(doc.settings.theme_colors.get(4), Some(&PRIMARY), "accent 1 is the primary colour");
    assert_eq!(doc.settings.major_font, "Georgia");
    assert_eq!(doc.settings.minor_font, "Arial");
    let sect = &doc.last_section;
    assert!((sect.page_w - 595.3).abs() < 1.5 && (sect.page_h - 841.9).abs() < 1.5, "A4: {} × {}", sect.page_w, sect.page_h);
    assert_eq!((sect.margin_top, sect.margin_left), (72.0, 72.0));
    assert!(sect.title_page, "the cover page has its own header");
    assert!(!doc.media.is_empty(), "the logo");
    assert_eq!(part_text(doc, sect.headers.default), "Example Pharma report");
    for footer in [sect.footers.default, sect.footers.first] {
        let text = part_text(doc, footer);
        assert!(text.contains("Confidential: for internal use") && text.contains("EP-REP-001"), "{text}");
        assert!(part_has_field(doc, footer, "PAGE") && part_has_field(doc, footer, "NUMPAGES"));
    }
    let tags: Vec<String> = doc.control_ranges(StoryRef::Body).iter().map(|r| r.control.tag.clone()).collect();
    for tag in ["title", "subtitle", "version", "date", "author"] {
        assert!(tags.iter().any(|t| t == tag), "{tag}: {tags:?}");
    }
    let body = doc.plain_text(StoryRef::Body);
    for heading in ["Introduction", "Methods", "Statistical analysis", "Discussion"] {
        assert!(body.contains(heading), "{heading}");
    }
    let h1 = doc.styles.styles.iter().find(|st| st.id == "Heading1").unwrap();
    assert!(h1.para.numbering.is_some(), "numbered headings");
    assert!(doc.styles.styles.iter().any(|st| st.name == "Example Pharma report Table"), "the table style");
    assert!(doc.custom_props.iter().any(|p| p.name == "Client" && p.value == "Example Pharma"));
    assert_eq!(doc.core.title, "Example Pharma report");
}

#[test]
fn the_builder_makes_the_template_it_was_asked_for_and_it_survives_a_dotx_round_trip() {
    let mut s = Session::new(Document::new());
    let r = s.run("file.buildTemplate", &full_choices()).unwrap();
    assert_eq!(r["starter"], json!("imrad"));
    assert_eq!(s.documents().len(), 2, "it opens beside the open document");
    assert_eq!(s.path, None);
    assert!(s.dirty);
    check_built(&s.doc);

    // As a .dotx, then a new document from it.
    let dotx = crate::io::save_bytes("Example Pharma report.dotx", &s.doc).unwrap();
    let mut n = Session::new(Document::new());
    n.run("file.newFromTemplate", &json!({"path": "Example Pharma report.dotx", "data": b64(&dotx), "replaceBlank": true})).unwrap();
    check_built(&n.doc);
}

#[test]
fn meeting_minutes_get_an_action_table_in_the_template_s_style() {
    let mut s = Session::new(Document::new());
    s.run("file.buildTemplate", &json!({"name": "Minutes", "colors": {"primary": "335577"}, "starter": "minutes", "cover": false})).unwrap();
    let style = crate::cmd::table_style::table_style_id(&s, "Minutes Table").expect("table style");
    let table = s.doc.body.iter().find_map(|b| b.as_table()).expect("the action table");
    assert_eq!(table.props.style.as_deref(), Some(style.as_str()));
    assert!(s.doc.plain_text(StoryRef::Body).contains("Owner"));
    // No cover: no cover controls, and the first page shares every page's header.
    assert!(s.doc.control_ranges(StoryRef::Body).is_empty());
    assert!(!s.doc.last_section.title_page);
}

#[test]
fn a_logo_on_every_page_goes_in_the_running_header() {
    let mut s = Session::new(Document::new());
    let png = b64(&crate::tests::tiny_png());
    s.run("file.buildTemplate", &json!({"name": "Logo", "cover": false, "logo": {"data": png, "pages": "all"}})).unwrap();
    let sect = &s.doc.last_section;
    assert!(!sect.title_page);
    let header = sect.headers.default.and_then(|id| s.doc.story(StoryRef::Part(id))).expect("header");
    assert!(header.iter().any(|b| b.as_para().is_some_and(|p| !p.objects.is_empty())), "the picture is in it");
}

#[test]
fn bad_choices_are_refused_and_open_nothing() {
    let mut s = Session::new(Document::new());
    for bad in [
        json!({}),
        json!({"name": "  "}),
        json!({"name": "x", "colors": {"primary": "blue"}}),
        json!({"name": "x", "starter": "novel"}),
        json!({"name": "x", "page": {"margins": 2}}),
        json!({"name": "x", "logo": {"data": 5}}),
        json!({"name": "x", "logo": {"data": "AAAA", "pages": "odd"}}),
        json!({"name": "x\u{7}"}),
    ] {
        assert!(s.run("file.buildTemplate", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.documents().len(), 1);
}

#[test]
fn with_a_path_the_template_is_saved_as_dotx_and_becomes_that_file() {
    let d = std::env::temp_dir().join(format!("tw-template-builder-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut s = Session::new(Document::new());
    // The logo can come from a picture file too.
    let logo = d.join("logo.png");
    std::fs::write(&logo, crate::tests::tiny_png()).unwrap();
    let r = s
        .run("file.buildTemplate", &json!({"name": "Saved", "path": d.join("Saved").to_string_lossy(), "logo": {"path": logo.to_string_lossy()}}))
        .unwrap();
    let saved = d.join("Saved.dotx");
    assert_eq!(r["path"], json!(saved.to_string_lossy()));
    assert!(saved.is_file());
    assert_eq!(s.path.as_deref(), Some(saved.as_path()));
    assert!(!s.dirty);
    let back = crate::io::open_path(&saved).unwrap();
    assert!(back.control_ranges(StoryRef::Body).iter().any(|c| c.control.tag == "title"));
    assert!(!back.media.is_empty(), "the logo from the file");
    let _ = std::fs::remove_dir_all(&d);
}

/// A document with a cover page, body text, a header and its own heading colour.
fn report() -> Session {
    let mut s = Session::new(Document::new());
    s.run("styles.modify", &json!({"style": "Heading1", "chr": {"color": "1F5A7A"}})).unwrap();
    s.run("text.insert", &json!({"text": "Results of the study\nMore findings", "paragraphs": true})).unwrap();
    s.run("insert.coverPage", &json!({"title": "Example Pharma report", "subtitle": "Draft"})).unwrap();
    s.run("insert.header", &json!({"text": "Running header"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.doc.settings.attached_template = Some("/elsewhere/Old.dotx".into());
    s
}

#[test]
fn a_template_from_a_document_keeps_its_look_and_cover_but_not_its_body() {
    let mut s = report();
    let r = s.run("file.templateFromDocument", &json!({})).unwrap();
    assert_eq!(r["coverKept"], json!(true));
    assert_eq!(s.documents().len(), 2);
    let body = s.doc.plain_text(StoryRef::Body);
    assert!(body.contains("Example Pharma report") && body.contains("Draft"), "the cover: {body}");
    assert!(!body.contains("Results of the study") && !body.contains("More findings"), "{body}");
    assert_eq!(style_color(&s.doc, "Heading1"), Some(TextColor::Rgb(PRIMARY)));
    assert_eq!(part_text(&s.doc, s.doc.last_section.headers.default), "Running header");
    assert_eq!(s.doc.settings.attached_template, None, "a template isn't attached to another");
    // And it saves and opens as a template.
    let dotx = crate::io::save_bytes("t.dotx", &s.doc).unwrap();
    let back = crate::io::open_bytes("t.dotx", &dotx).unwrap();
    assert_eq!(part_text(&back, back.last_section.headers.default), "Running header");
}

#[test]
fn a_template_from_a_document_can_keep_the_body_and_needs_no_cover() {
    let mut s = report();
    s.run("file.templateFromDocument", &json!({"stripBody": false})).unwrap();
    assert!(s.doc.plain_text(StoryRef::Body).contains("More findings"));

    let mut plain = Session::new(Document::from_text("Just text\nMore text"));
    let r = plain.run("file.templateFromDocument", &json!({})).unwrap();
    assert_eq!(r["coverKept"], json!(false));
    assert_eq!(plain.doc.plain_text(StoryRef::Body).trim(), "");
    // The original document is untouched.
    let first = plain.documents()[0].id;
    plain.switch_document(first).unwrap();
    assert!(plain.doc.plain_text(StoryRef::Body).contains("Just text"));
}
