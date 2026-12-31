#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Read;

use serde_json::{Value, json};
use turappt_model::{LayoutType, PhType, Rgba, SchemeSlot, ShapeKind};

use super::{contrast, luminance};
use crate::Session;

/// A made-up client's palette: "Example Pharma".
fn example() -> Value {
    json!({
        "name": "Example Pharma",
        "client": "Example Pharma",
        "colors": {"dk1": "1B2A3A", "lt1": "FFFFFF", "dk2": "2E4057", "lt2": "EEF2F5", "accent1": "0B6E4F", "accent2": "C4512B",
                   "accent3": "6A4C93", "accent4": "1982C4", "accent5": "8A5A00", "accent6": "B0306A"},
        "headingFont": "Arial",
        "bodyFont": "Arial",
    })
}

fn png(w: u32, h: u32) -> String {
    let img = turappt_render::Image { width: w, height: h, pixels: vec![200; (w * h * 4) as usize] };
    crate::cmd::base64_encode(&img.to_png_at(turappt_render::dpi_for_scale(1.0)))
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("turappt-template-builder-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every XML part of a package parses.
fn check_xml(bytes: &[u8]) -> Vec<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    let mut names = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let name = f.name().to_string();
        if name.ends_with(".xml") || name.ends_with(".rels") {
            let mut text = String::new();
            f.read_to_string(&mut text).unwrap();
            turappt_pptx::parse_xml(text.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
        names.push(name);
    }
    names
}

#[test]
fn contrast_follows_wcag() {
    assert!((contrast(Rgba::BLACK, Rgba::WHITE) - 21.0).abs() < 0.01);
    assert!((contrast(Rgba::WHITE, Rgba::WHITE) - 1.0).abs() < 1e-9);
    assert!(luminance(Rgba::rgb(0x77, 0x77, 0x77)) < luminance(Rgba::rgb(0x88, 0x88, 0x88)));
}

#[test]
fn builds_a_master_layouts_and_theme() {
    let mut s = Session::default();
    let mut p = example();
    p["logo"] = json!({"data": png(200, 50), "placement": "topLeft", "onTitle": false});
    p["titleBackground"] = json!("1B2A3A");
    p["footer"] = json!("Example Pharma · Internal");
    p["confidentiality"] = json!("Confidential: for internal use only");
    p["date"] = json!(true);
    p["layouts"] = json!(["title", "titleAndContent", "sectionHeader", "blank"]);
    let out = s.execute("template.build", &p).unwrap();
    assert!(out["warnings"].as_array().unwrap().is_empty(), "{out}");
    let doc = s.active().unwrap();
    assert_eq!(doc.path, None);
    let deck = &doc.doc;
    assert!(deck.slides.is_empty());
    let master = &deck.masters[0];
    assert_eq!(master.theme.colors.get(SchemeSlot::Accent1), Rgba::rgb(0x0B, 0x6E, 0x4F));
    assert_eq!(master.theme.fonts.major.latin, "Arial");
    let kinds: Vec<LayoutType> = master.layouts.iter().map(|l| l.kind).collect();
    assert_eq!(kinds, vec![LayoutType::Title, LayoutType::TitleAndContent, LayoutType::SectionHeader, LayoutType::Blank]);
    let logo = master.shapes.iter().find(|s| s.name == "Logo").unwrap();
    let ShapeKind::Picture { fill } = &logo.kind else { panic!("the logo is a picture") };
    assert!(deck.media.iter().any(|m| m.id == fill.media && m.content_type == "image/png"));
    let x = logo.xfrm.unwrap();
    assert!(x.x < 40.0 && (x.w / x.h - 4.0).abs() < 0.01, "top left, at the picture's aspect: {x:?}");
    assert!(master.shapes.iter().any(|s| s.name == "Confidentiality"));
    let footer = master.shapes.iter().find(|s| s.ph_type() == Some(PhType::Footer)).unwrap();
    assert_eq!(footer.text.as_ref().unwrap().paragraphs[0].runs[0].text, "Example Pharma · Internal");
    let title = &master.layouts[0];
    assert!(title.background.is_some() && title.color_map.is_some(), "a dark title background swaps the text colours");
    assert!(!title.show_master_shapes, "no logo on the title slide");
    assert!(deck.header_footer.footer && deck.header_footer.slide_number && deck.header_footer.date);
}

#[test]
fn checks_contrast_and_fonts_and_previews_without_a_document() {
    let mut s = Session::default();
    let mut p = example();
    p["colors"]["accent2"] = json!("F4F4F4");
    p["headingFont"] = json!("Example Display Font Nobody Has");
    p["dryRun"] = json!(true);
    p["preview"] = json!(true);
    let out = s.execute("template.build", &p).unwrap();
    assert!(s.documents().is_empty(), "a dry run makes no presentation");
    let warnings: Vec<&str> = out["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(warnings.iter().any(|w| w.contains("accent 2")), "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("Example Display Font Nobody Has")), "{warnings:?}");
    let heading = &out["fonts"][0];
    assert_eq!((heading["installed"].as_bool(), heading["role"].as_str()), (Some(false), Some("heading")));
    for picture in out["preview"].as_array().unwrap() {
        let bytes = crate::cmd::base64_decode(picture.as_str().unwrap()).unwrap();
        assert!(bytes.starts_with(b"\x89PNG"));
    }
    assert!(s.execute("template.build", &json!({"name": ""})).is_err());
    assert!(s.execute("template.build", &json!({"name": "X", "colors": {"dk1": "nope"}})).is_err());
    assert!(s.execute("template.build", &json!({"name": "X", "layouts": ["wavy"]})).is_err());
    assert!(s.execute("template.build", &json!({"name": "X", "logo": {"data": crate::cmd::base64_encode(b"GIF89a")}})).is_err());
}

#[test]
fn the_written_template_is_valid_and_opens_as_a_new_presentation() {
    let dir = scratch("write");
    let path = dir.join("Example Pharma.potx");
    let mut s = Session::default();
    let mut p = example();
    p["path"] = json!(path.to_str().unwrap());
    p["sampleSlides"] = json!(true);
    p["layouts"] = json!(["title", "titleAndContent"]);
    p["logo"] = json!({"data": png(64, 64)});
    s.execute("template.build", &p).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let names = check_xml(&bytes);
    assert!(names.iter().any(|n| n.starts_with("ppt/media/")), "{names:?}");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
    let mut types = String::new();
    zip.by_name("[Content_Types].xml").unwrap().read_to_string(&mut types).unwrap();
    assert!(types.contains("presentationml.template.main+xml"));

    let opened = s.execute("file.open", &json!({"path": path.to_str().unwrap()})).unwrap();
    assert_eq!(opened["fromTemplate"], true);
    let deck = &s.active().unwrap().doc;
    assert_eq!(deck.slides.len(), 2);
    let master = &deck.masters[0];
    assert_eq!(master.theme.colors.get(SchemeSlot::Accent2), Rgba::rgb(0xC4, 0x51, 0x2B));
    assert_eq!(master.layouts.len(), 2);
    assert!(master.shapes.iter().any(|s| matches!(s.kind, ShapeKind::Picture { .. })), "the logo survives the round trip");
    assert!(s.execute("template.build", &json!({"name": "X", "path": dir.join("x.pptx").to_str().unwrap()})).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_template_from_a_presentation_keeps_the_design_without_the_content() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"title": "Example Pharma results"})).unwrap();
    s.execute("insert.picture", &json!({"data": png(32, 32), "name": "chart.png"})).unwrap();
    s.execute("insert.textBox", &json!({"text": "Made-up figures"})).unwrap();
    {
        let st = s.doc_mut().unwrap();
        let doc = std::sync::Arc::make_mut(&mut st.doc);
        doc.props.author = "Someone".into();
        doc.props.title = "Results".into();
    }
    let layouts = s.doc().unwrap().doc.masters[0].layouts.len();
    let media = s.doc().unwrap().doc.media.len();
    assert!(media >= 1);
    let out = s.execute("template.fromPresentation", &json!({"name": "Example Pharma"})).unwrap();
    assert_eq!((out["slides"].as_u64(), out["layouts"].as_u64()), (Some(0), Some(layouts as u64)));
    assert_eq!(out["removedMedia"].as_u64(), Some(media as u64));
    let deck = &s.active().unwrap().doc;
    assert!(deck.slides.is_empty() && deck.media.is_empty());
    assert_eq!((deck.props.author.as_str(), deck.props.title.as_str()), ("", "Example Pharma"));
    assert_eq!(s.active().unwrap().path, None);

    // Kept sample slides show their layouts: placeholders only, empty.
    let source = s.documents().iter().position(|d| d.doc.slides.len() == 2).unwrap();
    s.set_active(source);
    let out = s.execute("template.fromPresentation", &json!({"keepSlides": 2})).unwrap();
    assert_eq!(out["slides"].as_u64(), Some(2));
    let deck = &s.active().unwrap().doc;
    for slide in &deck.slides {
        assert!(slide.shapes.iter().all(|sh| sh.ph.is_some() && sh.text.as_ref().is_none_or(|t| t.paragraphs.is_empty())));
    }
}

#[test]
fn a_template_of_one_master_drops_the_others() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({})).unwrap();
    s.execute("design.theme", &json!({"name": turappt_model::theme::builtin_themes()[1].name, "apply": "selected"})).unwrap();
    let doc = &s.doc().unwrap().doc;
    assert_eq!(doc.masters.len(), 2, "a second master for the selected slide");
    let second = doc.masters[1].layouts.len();
    let out = s.execute("template.fromPresentation", &json!({"master": 1, "keepSlides": 5})).unwrap();
    assert_eq!((out["masters"].as_u64(), out["layouts"].as_u64()), (Some(1), Some(second as u64)));
    assert_eq!(out["slides"].as_u64(), Some(1), "only the slide on that master stays");
    let source = s.documents().iter().position(|d| d.doc.masters.len() == 2).unwrap();
    s.set_active(source);
    assert!(s.execute("template.fromPresentation", &json!({"master": 2})).is_err());
}
