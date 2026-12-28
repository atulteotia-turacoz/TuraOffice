//! The AI assistant, Citations and Meeting Minutes panes driven like a person, against in-memory
//! servers (`FakeAssist`) and the engine.

use std::sync::Arc;

use egui::accesskit::Role;
use egui::{Event, Modifiers, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use turappt_account::fake_assist::FakeAssist;
use turappt_engine::Session;
use turappt_geom::Point;

use crate::{Services, SlideApp};

/// A deck whose blank slide has a text box being edited with `selected` chars of its one
/// paragraph selected, the assistant answered by `fake`.
fn editing(fake: &FakeAssist, text: &str, selected: (usize, usize)) -> (Harness<'static, SlideApp>, u64) {
    let mut s = Session::with_new();
    let f = fake.clone();
    s.assist.set_transport(Some(Arc::new(move || Arc::new(f.clone()))));
    s.execute("slide.layout", &json!({"layout": "blank"})).unwrap();
    let id = s.execute("insert.textBox", &json!({"rect": [100, 100, 500, 80]})).unwrap()["id"].as_u64().unwrap();
    s.execute("text.edit", &json!({"id": id})).unwrap();
    s.execute("text.insert", &json!({"text": text})).unwrap();
    s.execute("text.select", &json!({"anchor": [0, selected.0], "caret": [0, selected.1]})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.run_steps(3);
    (h, id)
}

fn text_of(h: &Harness<'_, SlideApp>, id: u64) -> String {
    let st = h.state().session.active().unwrap();
    st.shapes().iter().find(|x| u64::from(x.id.0) == id).and_then(|x| x.text.as_ref()).map(|t| t.paragraphs[0].text()).unwrap_or_default()
}

/// Steps until the assistant's answer has come back from its thread.
fn wait_for_answer(h: &mut Harness<'_, SlideApp>) {
    for _ in 0..200 {
        h.run_steps(1);
        if h.state().session.assist.running().is_none() && !h.state().assist_ui.answer.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.run_steps(2);
}

#[test]
fn improve_from_the_review_tab_asks_once_then_replaces_the_selection() {
    let fake = FakeAssist::new();
    fake.reply_with("improve", "The data were robust.");
    let (mut h, id) = editing(&fake, "the data was robust", (0, 19));
    h.state_mut().ui.tab = "Review".into();
    h.run_steps(3);
    h.get_by_label("Improve").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.pane.as_deref(), Some("assistant"));
    // The data notice comes first; nothing is sent before it is confirmed.
    assert!(h.query_by_label_contains("Before you use the AI assistant").is_some());
    assert!(fake.bodies().is_empty());
    h.get_by_label("Continue").click();
    wait_for_answer(&mut h);
    assert!(h.state().session.prefs.assist_notice_accepted);
    assert_eq!(fake.bodies()[0]["text"], "the data was robust");
    assert_eq!(h.state().assist_ui.answer, "The data were robust.");
    h.get_by_label("Replace").click();
    h.run_steps(3);
    assert_eq!(text_of(&h, id), "The data were robust.");
}

#[test]
fn a_missing_key_is_explained_in_the_pane() {
    let fake = FakeAssist::new();
    fake.set_keys(false, false);
    let (mut h, _) = editing(&fake, "some text", (0, 4));
    h.state_mut().session.prefs.assist_notice_accepted = true;
    let _ = h.state_mut().run("app.assist", json!({"action": "summarize"}));
    for _ in 0..200 {
        h.run_steps(1);
        if h.state().assist_ui.error.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.run_steps(2);
    assert!(h.query_by_label_contains("Claude or OpenAI key").is_some(), "the no_key message shows");
    assert!(h.query_by_label("Retry").is_some());
}

fn right_click(h: &mut Harness<'_, SlideApp>, pos: Pos2) {
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
}

#[test]
fn right_clicking_selected_text_offers_the_ai_rewrites() {
    let fake = FakeAssist::new();
    fake.reply_with("formal", "Formal words.");
    let (mut h, _) = editing(&fake, "some casual words here", (0, 11));
    h.state_mut().session.prefs.assist_notice_accepted = true;
    let at = h.state().canvas_view.to_screen(Point::new(140.0, 120.0));
    right_click(&mut h, at);
    assert!(h.query_by_role_and_label(Role::MenuItem, "AI Improve").is_some());
    assert!(h.query_by_role_and_label(Role::MenuItem, "AI Summarize").is_some());
    h.get_by_label("AI Paraphrase").hover();
    h.run_steps(3);
    h.get_by_role_and_label(Role::MenuItem, "Formal").click();
    wait_for_answer(&mut h);
    assert_eq!(fake.bodies().last().unwrap()["action"], "formal");
    assert_eq!(h.state().assist_ui.answer, "Formal words.");
}

#[test]
fn the_minutes_pane_makes_template_slides_from_a_transcript() {
    let mut h = crate::test_harness::harness(Session::with_new(), Services::default());
    let slides = h.state().session.active().unwrap().doc.slides.len();
    let _ = h.state_mut().run("view.pane", json!({"pane": "minutes"}));
    h.run_steps(3);
    h.state_mut().minutes_ui.transcript = "Ana: hello. Ben: the budget is fine.".into();
    h.state_mut().minutes_ui.title = "Budget call".into();
    h.run_steps(2);
    h.get_by_label("Minutes template with transcript").click();
    h.run_steps(3);
    let st = h.state().session.active().unwrap();
    assert_eq!(st.doc.slides.len(), slides + 7);
    assert!(st.doc.slides.iter().any(|s| s.title() == "Budget call"));
}

#[test]
fn the_citations_pane_cites_a_reference_from_the_endnote_library() {
    let fake = FakeAssist::new();
    let (mut h, id) = editing(&fake, "Efficacy shown ", (15, 15));
    let ris = "TY  - JOUR\nAU  - Smith, Jane\nTI  - A randomised trial\nT2  - Lancet\nPY  - 2021\nER  - \n";
    h.state_mut().run("cite.import", json!({"data": ris})).unwrap();
    h.state_mut().run("cite.provider", json!({"value": "endnote"})).unwrap();
    let _ = h.state_mut().run("view.pane", json!({"pane": "citations"}));
    h.run_steps(4);
    let row = h.state().cite_ui.results.first().map(crate::panels::citations::describe).unwrap();
    h.get_by_role_and_label(Role::ListItem, &row).click();
    h.run_steps(3);
    let text = text_of(&h, id);
    assert!(text.starts_with("Efficacy shown ") && text.len() > "Efficacy shown ".len(), "{text}");
    let list = h.state_mut().session.execute("cite.list", &json!({})).unwrap();
    assert_eq!(list["citations"].as_array().unwrap().len(), 1);
}
