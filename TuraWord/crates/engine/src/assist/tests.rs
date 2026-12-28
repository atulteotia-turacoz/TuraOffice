//! The AI assistant's commands against the in-memory assistant: the data notice, requests on the
//! selection, inserting replies as undoable edits, follow-ups, failures, background requests and
//! Cancel, and meeting minutes with and without the model.

use std::sync::Arc;

use serde_json::json;
use turaword_account::fake_assist::FakeAssist;
use turaword_doc::{Block, Document, StoryRef};

use super::{poll, set_notify, set_transport};
use crate::Session;
use crate::server_docs::TransportFactory;

fn session(text: &str, server: &FakeAssist) -> Session {
    let mut s = Session::new(Document::from_text(text));
    let server = server.clone();
    let factory: TransportFactory = Arc::new(move || Box::new(server.clone()));
    set_transport(&mut s, Some(factory));
    s
}

fn body(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

#[test]
fn nothing_is_sent_before_the_data_notice_is_agreed_to() {
    let server = FakeAssist::new();
    let mut s = session("Some text", &server);
    s.run("select.all", &json!({})).unwrap();
    assert!(s.run("assist.run", &json!({"action": "improve"})).is_err());
    assert!(server.asked().is_empty());
    let st = s.run("assist.status", &json!({})).unwrap();
    assert_eq!(st["state"], "ready");
    assert!(!st["server"]["notice"].as_str().unwrap().is_empty(), "the notice to show comes from the server");
    s.run("assist.acceptNotice", &json!({})).unwrap();
    assert!(s.run("assist.run", &json!({"action": "improve"})).is_ok());
    assert_eq!(server.asked().len(), 1);
}

#[test]
fn a_reply_on_the_selection_replaces_it_in_one_undo_step() {
    let server = FakeAssist::new().reply("improve", "Much better words.");
    let mut s = session("Bad words here.\nSecond line.", &server);
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 15}})).unwrap();
    let r = s.run("assist.run", &json!({"action": "improve", "acceptNotice": true})).unwrap();
    assert_eq!(r["text"], "Much better words.");
    assert_eq!(server.asked()[0]["text"], "Bad words here.", "the selection is what is sent");
    assert_eq!(body(&s), "Bad words here.\nSecond line.", "asking changes nothing in the document");
    s.run("assist.insert", &json!({"mode": "replace"})).unwrap();
    assert_eq!(body(&s), "Much better words.\nSecond line.");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(body(&s), "Bad words here.\nSecond line.");
}

#[test]
fn insert_below_adds_a_paragraph_after_the_selection() {
    let server = FakeAssist::new().reply("summarize", "In short: two lines.");
    let mut s = session("First line.\nSecond line.", &server);
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 5}})).unwrap();
    s.run("assist.run", &json!({"action": "summarize", "acceptNotice": true})).unwrap();
    s.run("assist.insert", &json!({"mode": "below"})).unwrap();
    assert_eq!(body(&s), "First line.\nIn short: two lines.\nSecond line.");
}

#[test]
fn a_follow_up_sends_the_conversation_and_continue_sends_the_text_before_the_caret() {
    let server = FakeAssist::new();
    let mut s = session("Background of the study. The aim", &server);
    s.run("assist.acceptNotice", &json!({})).unwrap();
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 32}, "focus": {"block": 0, "off": 32}})).unwrap();
    s.run("assist.run", &json!({"action": "continue"})).unwrap();
    assert_eq!(server.asked()[0]["text"], "Background of the study. The aim");
    s.run("assist.run", &json!({"action": "ask", "instruction": "Shorter please", "followUp": true})).unwrap();
    let history = server.asked()[1]["history"].as_array().cloned().unwrap_or_default();
    assert_eq!(history.len(), 2, "the first question and its answer");
    assert_eq!(history[1]["role"], "assistant");
    assert_eq!(s.run("assist.status", &json!({})).unwrap()["history"].as_array().map(Vec::len), Some(4));
    s.run("assist.clear", &json!({})).unwrap();
    assert!(super::history(&s).is_empty());
}

#[test]
fn failures_say_what_to_do_and_leave_the_document_alone() {
    let server = FakeAssist::new().with_providers(&[]);
    let mut s = session("Text", &server);
    s.run("select.all", &json!({})).unwrap();
    assert_eq!(s.run("assist.status", &json!({})).unwrap()["state"], "no_key");
    let e = s.run("assist.run", &json!({"action": "summarize", "acceptNotice": true})).unwrap_err().to_string();
    assert!(e.contains("account page"), "{e}");
    server.fail_with(Some((403, "assist_disabled")));
    assert!(s.run("assist.run", &json!({"action": "summarize"})).is_err());
    assert_eq!(s.run("assist.status", &json!({})).unwrap()["state"], "assist_disabled");
    assert!(s.run("assist.insert", &json!({})).is_err(), "no reply to insert");
    assert_eq!(body(&s), "Text");
    let e = s.run("assist.run", &json!({"action": "improve", "text": ""}));
    assert!(e.is_err(), "nothing selected, nothing to improve");
}

fn wait_for_reply(s: &mut Session) {
    for _ in 0..200 {
        poll(s);
        if super::last(s).is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn in_the_window_requests_run_in_the_background_and_cancel_drops_the_reply() {
    let server = FakeAssist::new().reply("ask", "Background answer.");
    let mut s = session("x", &server);
    set_notify(&mut s, Some(Arc::new(|| {})));
    s.run("assist.acceptNotice", &json!({})).unwrap();
    let r = s.run("assist.run", &json!({"action": "ask", "instruction": "Why?"})).unwrap();
    assert_eq!(r["started"], true);
    wait_for_reply(&mut s);
    assert_eq!(super::last_text(&s), Some("Background answer."));
    assert!(!super::running(&s));

    s.run("assist.clear", &json!({})).unwrap();
    s.run("assist.run", &json!({"action": "ask", "instruction": "Again?"})).unwrap();
    assert!(super::running(&s));
    assert_eq!(s.run("assist.cancel", &json!({})).unwrap()["cancelled"], true);
    std::thread::sleep(std::time::Duration::from_millis(200));
    poll(&mut s);
    assert!(super::last(&s).is_none(), "the cancelled request's reply is dropped");
}

fn headings(d: &Document) -> Vec<String> {
    d.body
        .iter()
        .filter_map(|b| match &**b {
            Block::Para(p) if p.props.style.as_deref() == Some("Heading1") => Some(p.text.clone()),
            _ => None,
        })
        .collect()
}

fn table_rows(d: &Document) -> Vec<Vec<String>> {
    d.body
        .iter()
        .find_map(|b| match &**b {
            Block::Table(t) => Some(
                t.rows
                    .iter()
                    .map(|r| {
                        r.cells
                            .iter()
                            .map(|c| {
                                c.blocks
                                    .iter()
                                    .filter_map(|b| if let Block::Para(p) = &**b { Some(p.text.clone()) } else { None })
                                    .collect::<String>()
                            })
                            .collect()
                    })
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default()
}

#[test]
fn minutes_from_the_model_get_real_headings_and_an_action_table() {
    let reply = "TITLE: Weekly sync\nATTENDEES:\n- Ann\nDECISIONS:\n- Go ahead\nACTION ITEMS:\n- Send draft | Ann | Monday\nNEXT MEETING: Friday";
    let server = FakeAssist::new().reply("mom", reply);
    let mut s = session("Ann: let's go ahead. I'll send the draft Monday.", &server);
    let before = s.documents().len();
    s.run("select.all", &json!({})).unwrap();
    let r = s.run("assist.mom", &json!({"useAi": true, "acceptNotice": true})).unwrap();
    assert_eq!((r["ai"].as_bool(), r["structured"].as_bool()), (Some(true), Some(true)));
    assert_eq!(s.documents().len(), before + 1, "a new document");
    assert_eq!(server.asked()[0]["action"], "mom");
    assert!(server.asked()[0]["instruction"].as_str().unwrap().contains("ACTION ITEMS"));
    let h = headings(&s.doc);
    for want in ["Attendees", "Agenda", "Discussion", "Decisions", "Action items", "Next meeting"] {
        assert!(h.iter().any(|x| x == want), "{want} in {h:?}");
    }
    let rows = table_rows(&s.doc);
    assert_eq!(rows[0], vec!["Action", "Owner", "Due date"]);
    assert_eq!(rows[1], vec!["Send draft", "Ann", "Monday"]);
    assert!(body(&s).contains("Weekly sync"));
}

#[test]
fn without_the_model_the_template_holds_the_transcript_under_discussion() {
    let server = FakeAssist::new();
    let mut s = session("Intro\nWe discussed the endpoints.\nEnd", &server);
    s.run("select.range", &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 27}})).unwrap();
    let r = s.run("assist.mom", &json!({"useAi": false, "newDocument": false})).unwrap();
    assert_eq!(r["ai"], false);
    assert!(server.asked().is_empty(), "nothing is sent");
    let text = body(&s);
    let discussion = text.find("Discussion").unwrap();
    let said = text.find("We discussed the endpoints.").unwrap();
    assert!(said > discussion && text.starts_with("Intro"), "{text}");
    assert_eq!(table_rows(&s.doc).first().cloned(), Some(vec!["Action".to_string(), "Owner".into(), "Due date".into()]));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(body(&s), "Intro\nWe discussed the endpoints.\nEnd", "one Undo takes the minutes out");
}

#[test]
fn an_unstructured_reply_goes_in_as_the_minutes_text() {
    let server = FakeAssist::new().reply("mom", "They agreed on everything quickly.");
    let mut s = session("transcript words", &server);
    let r = s.run("assist.mom", &json!({"transcript": "transcript words", "useAi": true, "acceptNotice": true})).unwrap();
    assert_eq!(r["structured"], false);
    assert!(body(&s).contains("They agreed on everything quickly."));
}
