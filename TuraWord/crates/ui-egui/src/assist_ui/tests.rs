//! The AI assistant pane and its menu items, against the in-memory assistant.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use turaword_account::fake_assist::FakeAssist;
use turaword_doc::{Document, Pos, StoryRef};
use turaword_engine::{Selection, Session, assist};

use crate::WordApp;

fn app(text: &str, server: &FakeAssist) -> WordApp {
    let mut s = Session::new(Document::from_text(text));
    let fake = server.clone();
    assist::set_transport(&mut s, Some(Arc::new(move || Box::new(fake.clone()))));
    s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, text.find('\n').unwrap_or(text.len())) };
    WordApp::new(s, crate::Services::default())
}

type H<'a> = egui_kittest::Harness<'a, WordApp>;

fn harness<'a>(app: WordApp) -> H<'a> {
    crate::test_harness::builder().with_size(egui::vec2(1600.0, 1000.0)).build_eframe(|_| app)
}

fn button(h: &H<'_>, name: &str) -> bool {
    h.query_all_by_label(name).any(|n| n.accesskit_node().role() == Role::Button)
}

fn click(h: &mut H<'_>, name: &str) {
    h.query_all_by_label(name).find(|n| n.accesskit_node().role() == Role::Button).unwrap_or_else(|| panic!("no button {name}")).click();
    h.run_steps(3);
}

/// Steps the window until the server's status has come (it is asked on a thread).
fn settle(h: &mut H<'_>) {
    for _ in 0..200 {
        h.run_steps(1);
        if assist::state_code(&h.state().session) != "starting" {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the status never came");
}

/// Steps the window until the request running has its reply (the request runs on a thread).
fn until_replied(h: &mut H<'_>) {
    for _ in 0..200 {
        h.run_steps(1);
        if !assist::running(&h.state().session) && assist::last(&h.state().session).is_some() {
            h.run_steps(2);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("no reply came");
}

/// Opening the pane shows the server's data notice first; once agreed, Improve Writing sends the selection, the
/// reply is shown, and Replace Selection puts it in the document as one undoable edit.
#[test]
fn the_pane_asks_for_the_notice_then_improves_and_replaces_the_selection() {
    let server = FakeAssist::new().reply("improve", "A clearer sentence.");
    let mut h = harness(app("A unclear sentence.\nNext.", &server));
    h.run_steps(2);
    h.state_mut().run("ui.assist", json!({"action": "open"})).unwrap();
    settle(&mut h);
    assert!(crate::panes::open(h.state()).contains(&crate::panes::Pane::Assistant));
    assert!(button(&h, "Agree and Continue"), "the notice comes first");
    assert!(!button(&h, "Improve Writing"), "no request before agreeing");
    click(&mut h, "Agree and Continue");
    assert!(h.state().session.prefs.assist_notice);
    click(&mut h, "Improve Writing");
    until_replied(&mut h);
    assert_eq!(server.asked()[0]["text"], "A unclear sentence.");
    assert!(h.query_all_by_label("A clearer sentence.").next().is_some(), "the reply is shown");
    for b in ["Replace Selection", "Insert Below", "Copy", "Retry"] {
        assert!(button(&h, b), "{b}");
    }
    click(&mut h, "Replace Selection");
    assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "A clearer sentence.\nNext.");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "A unclear sentence.\nNext.");
}

/// Without a key saved, the pane says where to add one and offers the account page; nothing else is offered.
#[test]
fn without_a_key_the_pane_points_to_the_account_page() {
    let server = FakeAssist::new().with_providers(&[]);
    let mut h = harness(app("Text", &server));
    h.run_steps(2);
    h.state_mut().run("ui.assist", json!({"action": "open"})).unwrap();
    settle(&mut h);
    assert!(button(&h, "Open My Account Page"));
    assert!(!button(&h, "Improve Writing"));
}

/// With keys for both providers, the pane offers the picker; the one picked goes with the request.
#[test]
fn the_provider_picked_goes_with_the_request() {
    let server = FakeAssist::new().with_providers(&["claude", "openai"]);
    let mut a = app("Some words here.", &server);
    a.session.prefs.assist_notice = true;
    let mut h = harness(a);
    h.run_steps(2);
    h.state_mut().run("ui.assist", json!({"action": "open"})).unwrap();
    settle(&mut h);
    assert!(h.query_all_by_label("Provider:").next().is_some(), "the picker is shown");
    h.state_mut().run("ui.assist", json!({"action": "provider", "provider": "openai"})).unwrap();
    click(&mut h, "Summarize");
    until_replied(&mut h);
    assert_eq!(server.asked()[0]["provider"], "openai");
    assert!(h.state_mut().run("ui.assist", json!({"action": "provider", "provider": "other"})).is_err());
}

/// The text menu offers the assistant on a selection; choosing an item opens the pane and sends the request.
#[test]
fn the_context_menu_offers_the_assistant_on_a_selection() {
    let server = FakeAssist::new();
    let mut a = app("Words to paraphrase.", &server);
    a.session.prefs.assist_notice = true;
    let mut h = harness(a);
    h.run_steps(4);
    h.state_mut().run("ui.contextMenu", json!({})).unwrap();
    h.run_steps(4);
    let row = |h: &H<'_>, name: &str| h.query_all_by_label(name).any(|n| n.accesskit_node().role() == Role::MenuItem);
    for name in ["AI: Improve", "AI: Paraphrase", "AI: Summarize"] {
        assert!(row(&h, name), "{name}");
    }
    h.query_all_by_label("AI: Paraphrase").find(|n| n.accesskit_node().role() == Role::MenuItem).expect("the row").click();
    h.run_steps(3);
    assert!(h.state().assistant.pane, "the pane opens with the reply");
    until_replied(&mut h);
    assert_eq!(server.asked()[0]["action"], "paraphrase");
}

/// Minutes of Meeting without the assistant ready make the template, with the transcript under Discussion, in a
/// new document; the Voice group offers it beside Transcribe Recording.
#[test]
fn minutes_of_meeting_without_the_assistant_make_the_template() {
    let server = FakeAssist::new().with_providers(&[]);
    let mut h = harness(app("We agreed on the plan.", &server));
    h.run_steps(4);
    assert!(h.query_all_by_label("Transcribe Recording…").next().is_some());
    assert!(h.query_all_by_label("Minutes of Meeting").next().is_some());
    let before = h.state().session.documents().len();
    h.state_mut().run("ui.assist", json!({"action": "minutes"})).unwrap();
    h.run_steps(2);
    assert_eq!(h.state().session.documents().len(), before + 1);
    let text = h.state().session.doc.plain_text(StoryRef::Body);
    assert!(text.find("Discussion").unwrap() < text.find("We agreed on the plan.").unwrap(), "{text}");
    assert!(server.asked().is_empty());
}
