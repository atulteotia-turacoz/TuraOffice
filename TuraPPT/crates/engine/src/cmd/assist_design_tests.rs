#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use serde_json::{Value, json};
use turappt_account::fake_assist::FakeAssist;
use turappt_model::ShapeKind;

use super::{diagram_kind, icon_name, json_in};
use crate::Session;

fn session(fake: &FakeAssist) -> Session {
    let mut s = Session::with_new();
    let f = fake.clone();
    s.assist.set_transport(Some(Arc::new(move || Arc::new(f.clone()))));
    s
}

fn undo_depth(s: &Session) -> usize {
    s.active().unwrap().history.undo.len()
}

/// A Title and Content slide with these bullets, its body selected; the body's id.
fn bulleted(s: &mut Session, lines: &str) -> u64 {
    s.execute("slide.new", &json!({"layout": "titleAndContent", "title": "Study design", "body": lines})).unwrap();
    let st = s.active().unwrap();
    let slide = &st.doc.slides[st.selection.slide];
    let id = slide.shapes.iter().find(|sh| sh.ph.is_some() && !sh.ph_type().is_some_and(|k| k.is_title())).unwrap().id.0;
    s.execute("edit.select", &json!({"ids": [id]})).unwrap();
    u64::from(id)
}

fn diagrams_on(s: &Session, slide: usize) -> Vec<String> {
    s.active().unwrap().doc.slides[slide].shapes.iter().filter_map(|sh| sh.diagram.as_ref().map(|d| d.kind.clone())).collect()
}

fn icons_on(s: &Session, slide: usize) -> usize {
    s.active().unwrap().doc.slides[slide].shapes.iter().filter(|sh| crate::icons::is_inserted_icon(sh)).count()
}

#[test]
fn the_prompts_list_our_diagrams_and_icons_read_from_their_registries() {
    let p = super::generate_instruction();
    for (id, _) in super::LAYOUTS {
        assert!(p.contains(&format!("{id}: ")), "{id} is offered");
    }
    for i in crate::icon_set::search("") {
        assert!(p.contains(i.name), "{} is offered", i.name);
    }
    assert!(super::ideas_instruction().contains("intense"), "styles are offered");
    assert!(super::diagram_instruction().contains("timeline"));
    let cat = Session::with_new().execute("assist.designCatalog", &json!({})).unwrap();
    assert_eq!(cat["diagrams"].as_array().unwrap().len(), super::LAYOUTS.len());
    assert_eq!(cat["icons"].as_array().unwrap().len(), crate::icon_set::search("").count());
}

#[test]
fn json_is_found_around_fences_and_names_are_mapped_to_ours() {
    assert_eq!(json_in("```json\n{\"a\": 1}\n```").unwrap()["a"], 1);
    assert_eq!(json_in("Here you are: {\"a\": [1]} Enjoy").unwrap()["a"][0], 1);
    assert!(json_in("no json here").is_none());
    assert!(json_in("[1, 2]").is_none());
    assert_eq!(diagram_kind("Basic Cycle"), Some("cycle"));
    assert_eq!(diagram_kind("CHEVRON"), Some("chevron"));
    assert_eq!(diagram_kind("SWOT analysis"), Some("swot"), "the catalogue's own SWOT layout");
    assert_eq!(diagram_kind("a swot grid"), Some("swot"));
    assert_eq!(diagram_kind("project roadmap"), Some("roadmap"));
    assert_eq!(diagram_kind("quadrant chart"), Some("matrix"));
    assert_eq!(diagram_kind("dragon"), None);
    assert_eq!(icon_name("syringe"), Some(("tura", "syringe")));
    assert_eq!(icon_name("arrow-right").map(|i| i.1), Some("arrow right"));
    assert!(icon_name("zzzz-no-such").is_none());
}

#[test]
fn generated_slides_are_checked_and_built_in_one_undo_step() {
    let fake = FakeAssist::new();
    let plan = json!({"slides": [
        {"layout": "title", "title": "Phase III results", "subtitle": "Advisory meeting", "notes": "Welcome everyone."},
        {"layout": "content", "title": "Key findings", "bullets": ["Primary endpoint met", "  p < 0.001", "Well tolerated"],
         "icons": ["syringe", "no-such-icon", "capsule"], "notes": "Walk through the endpoint."},
        {"layout": "diagram", "title": "Study design", "diagram": {"kind": "Basic Timeline", "items": ["Screening", "Randomisation", "Treatment", "Follow-up"]}},
        {"layout": "diagram", "title": "Unknown kind", "bullets": ["a", "b"], "diagram": {"kind": "hyperspace", "items": ["x"]}},
        {"title": ""}
    ]});
    fake.reply_with("ask", &format!("```json\n{plan}\n```"));
    let mut s = session(&fake);
    let before_slides = s.active().unwrap().doc.slides.len();
    let reply = s.execute("assist.run", &json!({"task": "generateSlides", "instruction": "phase III results for an advisory meeting"})).unwrap();
    let b = &fake.bodies()[0];
    assert_eq!(b["action"], "ask");
    let instruction = b["instruction"].as_str().unwrap();
    assert!(instruction.contains("Request: phase III results") && instruction.contains("Icon names by category"));
    let depth = undo_depth(&s);
    let v = s.execute("assist.buildSlides", &json!({"text": reply["text"]})).unwrap();
    assert_eq!(undo_depth(&s), depth + 1, "one undo step");
    assert_eq!(v["slides"], 4, "the empty slide is left out");
    let dropped: Vec<&str> = v["dropped"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(dropped.contains(&"icon no-such-icon") && dropped.contains(&"diagram hyperspace"), "{dropped:?}");
    let first = v["first"].as_u64().unwrap() as usize;
    let st = s.active().unwrap();
    assert_eq!(st.doc.slides.len(), before_slides + 4);
    assert_eq!(st.selection.slide, first);
    assert_eq!(st.doc.slides[first].title(), "Phase III results");
    assert_eq!(st.doc.slides[first].notes_text(), "Welcome everyone.");
    assert_eq!(st.doc.slides[first + 1].title(), "Key findings");
    assert_eq!(icons_on(&s, first + 1), 2, "the two known icons");
    assert_eq!(diagrams_on(&s, first + 2), vec!["timeline".to_string()]);
    // A diagram kind we don't have: the slide keeps its bullets as text.
    assert!(diagrams_on(&s, first + 3).is_empty());
    let body = &s.active().unwrap().doc.slides[first + 1].shapes;
    let sub = body.iter().find_map(|sh| sh.text.as_ref().filter(|t| t.text().contains("p < 0.001"))).unwrap();
    assert_eq!(sub.paragraphs[1].level, 1, "sub-points keep their level");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.active().unwrap().doc.slides.len(), before_slides);
    assert!(s.execute("assist.buildSlides", &json!({"text": "Sorry, I can't."})).is_err());
}

#[test]
fn design_ideas_are_checked_filled_up_and_applied() {
    let fake = FakeAssist::new();
    let answer = json!({"ideas": [
        {"label": "Steps as chevrons", "diagram": "chevron", "style": "intense", "colors": "accent2"},
        {"label": "Nonsense", "diagram": "warp drive"},
        {"label": "Icons per point", "icons": ["clinical trial", "doctor", "dragon"]}
    ]});
    fake.reply_with("ask", &answer.to_string());
    let mut s = session(&fake);
    bulleted(&mut s, "Screening\nRandomisation\nTreatment\nFollow-up");
    let reply = s.execute("assist.run", &json!({"task": "designIdeas"})).unwrap();
    assert!(fake.bodies()[0]["text"].as_str().unwrap().contains("Randomisation"), "the slide's text goes");
    let depth = undo_depth(&s);
    let v = s.execute("assist.designIdeas", &json!({"text": reply["text"]})).unwrap();
    assert_eq!(undo_depth(&s), depth, "a query changes nothing");
    let ideas = v["ideas"].as_array().unwrap();
    assert!(ideas.len() >= super::MIN_IDEAS && ideas.len() <= super::MAX_IDEAS, "{ideas:?}");
    assert_eq!(ideas[0]["diagram"], "chevron");
    assert_eq!(ideas[0]["style"], "intense");
    assert_eq!(ideas[1]["icons"].as_array().unwrap().len(), 2, "the unknown icon is dropped");
    assert!(ideas[2]["offline"].as_bool().unwrap(), "filled up with one of ours");
    let slide = s.active().unwrap().selection.slide;
    s.execute("assist.applyDesignIdea", &json!({"idea": ideas[0]})).unwrap();
    assert_eq!(undo_depth(&s), depth + 1, "one undo step");
    let d = s.active().unwrap().doc.slides[slide].shapes.iter().find_map(|sh| sh.diagram.clone()).unwrap();
    assert_eq!((d.kind.as_str(), d.style.as_str(), d.colors.as_str(), d.nodes.len()), ("chevron", "intense", "accent2", 4));
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(diagrams_on(&s, slide).is_empty());
    s.execute("assist.applyDesignIdea", &json!({"idea": ideas[1]})).unwrap();
    assert_eq!(icons_on(&s, slide), 2);
    assert!(s.execute("assist.applyDesignIdea", &json!({"idea": {"label": "x", "diagram": "nope"}})).is_err());
}

#[test]
fn rewrite_as_diagram_replaces_the_text_box_with_the_chosen_diagram() {
    let fake = FakeAssist::new();
    fake.reply_with("ask", r#"{"kind": "Basic Cycle", "items": ["Plan", "Do", "  small test", "Check", "Act"]}"#);
    let mut s = session(&fake);
    let id = bulleted(&mut s, "We plan the change, then do it on a small scale\nThen we check and act");
    let reply = s.execute("assist.run", &json!({"task": "rewriteDiagram"})).unwrap();
    assert!(fake.bodies()[0]["text"].as_str().unwrap().contains("We plan the change"));
    let depth = undo_depth(&s);
    let v = s.execute("assist.rewriteDiagram", &json!({"text": reply["text"]})).unwrap();
    assert_eq!(v["kind"], "cycle");
    assert_eq!(undo_depth(&s), depth + 1, "one undo step");
    let st = s.active().unwrap();
    let slide = &st.doc.slides[st.selection.slide];
    assert!(slide.shapes.iter().all(|sh| u64::from(sh.id.0) != id), "the text box is replaced");
    let d = slide.shapes.iter().find_map(|sh| sh.diagram.clone()).unwrap();
    let texts: Vec<(&str, u8)> = d.nodes.iter().map(|n| (n.text.as_str(), n.level)).collect();
    assert_eq!(texts, vec![("Plan", 0), ("Do", 0), ("small test", 1), ("Check", 0), ("Act", 0)]);
    assert!(slide.shapes.iter().any(|sh| matches!(sh.kind, ShapeKind::Group { .. })));
}

#[test]
fn nothing_is_sent_for_a_design_request_before_consent_or_when_turned_off() {
    use crate::chatgpt::signin::fake::FakePlan;
    let fake = FakeAssist::new();
    fake.set_consent(false);
    fake.set_modes(&["chatgpt_signin"]);
    let plan = FakePlan::new().signed_in();
    let mut s = session(&fake);
    s.assist.set_plan(Some(Arc::new(plan.clone())));
    bulleted(&mut s, "Confidential point one\nTwo");
    for task in ["designIdeas", "rewriteDiagram", "generateSlides"] {
        assert!(s.execute("assist.run", &json!({"task": task, "instruction": "x"})).is_err(), "{task}");
    }
    assert!(fake.bodies_to("/v1/assist/prepare").is_empty(), "no slide text reached the server");
    assert!(plan.requests().is_empty(), "nor ChatGPT");
    s.execute("assist.consent", &json!({"accept": true})).unwrap();
    fake.set_enabled(false);
    assert!(s.execute("assist.run", &json!({"task": "designIdeas"})).is_err());
    assert!(plan.requests().is_empty(), "turned off by the administrator: no provider is reached");
    fake.set_enabled(true);
    s.execute("assist.run", &json!({"task": "designIdeas"})).unwrap();
    assert_eq!(plan.requests().len(), 1, "with consent and the assistant on, the request goes");
}

#[test]
fn no_command_label_uses_another_products_feature_name() {
    for spec in crate::cmd::command_specs() {
        // Canva may be named only as the outside service its own commands connect to.
        let label = if spec.id.starts_with("canva.") {
            spec.label.replace(" to Canva", "").replace(" in Canva", "").replace(" from Canva", "")
        } else {
            spec.label.to_string()
        };
        for word in ["Designer", "Canva", "SmartArt", "Copilot"] {
            assert!(!label.contains(word), "{}: {}", spec.id, spec.label);
        }
    }
}

#[test]
fn generating_slides_needs_a_topic_and_sends_nothing_without_one() {
    let fake = FakeAssist::new();
    let mut s = session(&fake);
    assert!(s.execute("assist.run", &json!({"task": "generateSlides"})).is_err());
    assert!(s.execute("assist.run", &json!({"task": "generateSlides", "instruction": "  "})).is_err());
    assert!(fake.bodies().is_empty(), "nothing was sent");
    // An outline given as the text is enough.
    s.execute("assist.run", &json!({"task": "generateSlides", "text": "1. Background\n2. Methods"})).unwrap();
    assert!(fake.bodies()[0]["text"].as_str().unwrap().contains("Methods"));
}
