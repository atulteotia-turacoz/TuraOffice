#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use turappt_account::fake_assist::FakeAssist;

use crate::Session;

fn session(fake: &FakeAssist) -> Session {
    let mut s = Session::with_new();
    let f = fake.clone();
    s.assist.set_transport(Some(Arc::new(move || Arc::new(f.clone()))));
    s
}

/// A text box on a blank slide holding `text`, being edited with `sel` selected.
fn editing(s: &mut Session, text: &str, sel: ((usize, usize), (usize, usize))) -> u64 {
    s.execute("slide.layout", &json!({"layout": "blank"})).unwrap();
    let id = s.execute("insert.textBox", &json!({"rect": [100, 100, 400, 100]})).unwrap()["id"].as_u64().unwrap();
    s.execute("text.edit", &json!({"id": id})).unwrap();
    s.execute("text.insert", &json!({"text": text})).unwrap();
    s.execute("text.select", &json!({"anchor": [sel.0.0, sel.0.1], "caret": [sel.1.0, sel.1.1]})).unwrap();
    id
}

fn text_of(s: &mut Session, id: u64) -> String {
    s.execute("text.get", &json!({"id": id})).unwrap()["text"].as_str().unwrap().to_string()
}

fn undo_depth(s: &Session) -> usize {
    s.active().unwrap().history.undo.len()
}

#[test]
fn improve_sends_the_selected_text_and_replace_is_one_undo_step() {
    let fake = FakeAssist::new();
    fake.reply_with("improve", "The results were significant.");
    let mut s = session(&fake);
    let id = editing(&mut s, "Intro\nthe results was significant", ((1, 0), (1, 27)));
    let v = s.execute("assist.run", &json!({"action": "improve"})).unwrap();
    assert_eq!(v["text"], "The results were significant.");
    assert_eq!(fake.bodies()[0]["text"], "the results was significant", "only the selected characters go");
    assert_eq!(fake.bodies()[0]["app"], "turappt");
    let before = undo_depth(&s);
    s.execute("assist.replace", &json!({"text": v["text"]})).unwrap();
    assert_eq!(text_of(&mut s, id), "Intro\nThe results were significant.");
    assert_eq!(undo_depth(&s), before + 1);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(text_of(&mut s, id), "Intro\nthe results was significant");
}

#[test]
fn insert_adds_a_paragraph_after_the_selection() {
    let fake = FakeAssist::new();
    let mut s = session(&fake);
    let id = editing(&mut s, "First\nSecond", ((0, 0), (0, 5)));
    s.execute("assist.insert", &json!({"text": "Summary line"})).unwrap();
    assert_eq!(text_of(&mut s, id), "First\nSummary line\nSecond");
    // Nothing selected and no text being edited: a new text box.
    s.execute("text.exit", &json!({})).unwrap();
    s.execute("edit.select", &json!({"ids": []})).unwrap();
    let v = s.execute("assist.insert", &json!({"text": "Boxed"})).unwrap();
    let new_id = v["id"].as_u64().unwrap();
    assert_eq!(text_of(&mut s, new_id), "Boxed");
}

#[test]
fn shape_selection_is_the_text_and_replace_sets_the_shape_text() {
    let fake = FakeAssist::new();
    let mut s = session(&fake);
    let id = editing(&mut s, "Old words", ((0, 0), (0, 0)));
    s.execute("text.exit", &json!({})).unwrap();
    s.execute("edit.select", &json!({"ids": [id]})).unwrap();
    let v = s.execute("assist.run", &json!({"action": "paraphrase"})).unwrap();
    assert_eq!(v["text"], "paraphrase: Old words");
    s.execute("assist.replace", &json!({"text": "New words"})).unwrap();
    assert_eq!(text_of(&mut s, id), "New words");
}

#[test]
fn translate_carries_the_language_and_the_provider_choice() {
    let fake = FakeAssist::new();
    let mut s = session(&fake);
    editing(&mut s, "Hello", ((0, 0), (0, 5)));
    s.execute("assist.provider", &json!({"value": "openai"})).unwrap();
    s.execute("assist.run", &json!({"action": "translate", "language": "de-DE"})).unwrap();
    let b = &fake.bodies()[0];
    assert_eq!((b["action"].as_str(), b["language"].as_str(), b["provider"].as_str()), (Some("translate"), Some("de-DE"), Some("openai")));
    assert!(s.execute("assist.provider", &json!({"value": "mystery"})).is_err());
}

#[test]
fn errors_are_the_contract_messages() {
    let fake = FakeAssist::new();
    let mut s = session(&fake);
    editing(&mut s, "Hello", ((0, 0), (0, 5)));
    fake.set_keys(false, false);
    let e = s.execute("assist.run", &json!({"action": "improve"})).unwrap_err().to_string();
    assert!(e.contains("key"), "{e}");
    assert_eq!(s.execute("assist.poll", &json!({})).unwrap()["result"]["error"]["kind"], "no_key");
    fake.set_keys(true, false);
    fake.set_enabled(false);
    let e = s.execute("assist.run", &json!({"action": "improve"})).unwrap_err().to_string();
    assert!(e.contains("turned off"), "{e}");
    fake.set_enabled(true);
    fake.set_down(true);
    let e = s.execute("assist.run", &json!({"action": "improve"})).unwrap_err().to_string();
    assert!(e.contains("can't reach"), "{e}");
    // Nothing to work on.
    fake.set_down(false);
    s.execute("text.exit", &json!({})).unwrap();
    s.execute("edit.select", &json!({"ids": []})).unwrap();
    assert!(s.execute("assist.run", &json!({"action": "improve"})).is_err());
    assert!(s.execute("assist.run", &json!({"action": "dance", "text": "x"})).is_err());
}

#[test]
fn status_reads_the_server_and_the_notice_is_remembered() {
    let fake = FakeAssist::new();
    let mut s = session(&fake);
    let v = s.execute("assist.status", &json!({"refresh": true})).unwrap();
    assert_eq!((v["known"].as_bool(), v["enabled"].as_bool(), v["hasKey"].as_bool()), (Some(true), Some(true), Some(true)));
    assert!(!v["notice"].as_str().unwrap().is_empty());
    assert_eq!(v["noticeAccepted"], false);
    s.execute("assist.acceptNotice", &json!({})).unwrap();
    assert!(s.prefs.assist_notice_accepted);
}

#[test]
fn follow_ups_send_the_chat_history() {
    let fake = FakeAssist::new();
    fake.reply_with("ask", "An answer.");
    let mut s = session(&fake);
    s.execute("assist.run", &json!({"action": "ask", "instruction": "What is an HR?", "followUp": true})).unwrap();
    s.execute("assist.run", &json!({"action": "ask", "instruction": "And a CI?", "followUp": true})).unwrap();
    let bodies = fake.bodies();
    assert!(bodies[0].get("history").is_none());
    assert_eq!(bodies[1]["history"], json!([{"role": "user", "content": "What is an HR?"}, {"role": "assistant", "content": "An answer."}]));
    assert_eq!(s.execute("assist.chat", &json!({})).unwrap().as_array().unwrap().len(), 4);
    s.execute("assist.clearChat", &json!({})).unwrap();
    assert!(s.execute("assist.chat", &json!({})).unwrap().as_array().unwrap().is_empty());
}

#[test]
fn in_the_window_a_request_runs_in_the_background_and_cancel_drops_it() {
    let fake = FakeAssist::new();
    fake.reply_with("summarize", "Short.");
    let mut s = session(&fake);
    let woken = Arc::new(AtomicUsize::new(0));
    let w = woken.clone();
    s.assist.set_background(Some(Arc::new(move || {
        w.fetch_add(1, Ordering::SeqCst);
    })));
    s.execute("slide.new", &json!({"layout": "titleAndContent", "title": "Efficacy", "body": "Point one"})).unwrap();
    let v = s.execute("assist.run", &json!({"task": "summarizeSlide"})).unwrap();
    assert_eq!(v["started"], true);
    let done = wait(&mut s, &woken, 1);
    assert_eq!(done["result"]["text"], "Short.");
    assert!(done.get("running").is_none());
    assert!(fake.bodies()[0]["text"].as_str().unwrap().contains("Title: Efficacy"), "the slide's text is sent");
    // A cancelled request's answer never shows.
    s.execute("assist.run", &json!({"action": "ask", "text": "later"})).unwrap();
    assert_eq!(s.execute("assist.cancel", &json!({})).unwrap()["cancelled"], true);
    let after = wait(&mut s, &woken, 2);
    assert_eq!(after["result"]["text"], "Short.", "still the earlier answer");
}

fn wait(s: &mut Session, woken: &AtomicUsize, n: usize) -> Value {
    for _ in 0..500 {
        if woken.load(Ordering::SeqCst) >= n {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s.execute("assist.poll", &json!({})).unwrap()
}

#[test]
fn draft_slide_fills_a_blank_slide_or_adds_one() {
    let fake = FakeAssist::new();
    fake.reply_with("ask", "# Key findings\n- Endpoint met\n  - p < 0.001\n- Well tolerated");
    let mut s = session(&fake);
    s.execute("slide.layout", &json!({"layout": "titleAndContent"})).unwrap();
    let slides = s.active().unwrap().doc.slides.len();
    let reply = s.execute("assist.run", &json!({"task": "draftSlide", "instruction": "key findings of the trial"})).unwrap();
    let b = &fake.bodies()[0];
    assert!(b["instruction"].as_str().unwrap().contains("key findings of the trial"));
    let v = s.execute("assist.draftSlide", &json!({"text": reply["text"]})).unwrap();
    assert_eq!(s.active().unwrap().doc.slides.len(), slides, "the empty slide was used");
    let st = s.active().unwrap();
    let slide = &st.doc.slides[v["index"].as_u64().unwrap() as usize];
    assert_eq!(slide.title(), "Key findings");
    let body = slide.shapes.iter().find(|sh| sh.ph.is_some() && !sh.ph_type().is_some_and(|k| k.is_title())).unwrap();
    let paras = &body.text.as_ref().unwrap().paragraphs;
    assert_eq!(paras.len(), 3);
    assert_eq!(paras[1].text(), "p < 0.001");
    assert_eq!(paras[1].level, 1);
    // The slide now has text: the next draft is a new slide after it, one undo step.
    let before = undo_depth(&s);
    s.execute("assist.draftSlide", &json!({"text": "Second\n- a"})).unwrap();
    assert_eq!(s.active().unwrap().doc.slides.len(), slides + 1);
    assert_eq!(undo_depth(&s), before + 1);
}

#[test]
fn speaker_notes_and_deck_summary_send_slide_text() {
    let fake = FakeAssist::new();
    let mut s = session(&fake);
    s.execute("slide.new", &json!({"layout": "titleAndContent", "title": "Safety", "body": "No new signals"})).unwrap();
    s.execute("assist.run", &json!({"task": "speakerNotes"})).unwrap();
    let b = &fake.bodies()[0];
    assert!(b["instruction"].as_str().unwrap().contains("speaker notes"));
    assert!(b["text"].as_str().unwrap().contains("No new signals"));
    s.execute("assist.run", &json!({"task": "summarizeDeck"})).unwrap();
    assert!(fake.bodies()[1]["text"].as_str().unwrap().contains("Slide 2\nTitle: Safety"));
}

#[test]
fn minutes_become_slides_with_an_action_table() {
    let mut s = Session::with_new();
    let reply = "## Meeting\nSteering committee\n## Date\n3 June\n## Attendees\n- Ana\n- Ben\n## Agenda\n- Budget\n## Discussion points\n- Costs up\n\
                 ## Decisions\n- Approve\n## Action items\n| Action | Owner | Due |\n|--|--|--|\n| Send minutes | Ana | Friday |\n## Next steps\n- Meet in July";
    let before = undo_depth(&s);
    let slides = s.active().unwrap().doc.slides.len();
    let v = s.execute("mom.slides", &json!({"text": reply})).unwrap();
    assert_eq!(v["slides"], 7);
    assert_eq!(undo_depth(&s), before + 1, "one undo step");
    let st = s.active().unwrap();
    assert_eq!(st.doc.slides.len(), slides + 7);
    let first = v["first"].as_u64().unwrap() as usize;
    let titles: Vec<String> = st.doc.slides[first..first + 7].iter().map(|x| x.title()).collect();
    assert_eq!(titles, ["Steering committee", "Attendees", "Agenda", "Discussion points", "Decisions", "Action items", "Next steps"]);
    let table = st.doc.slides[first + 5]
        .shapes
        .iter()
        .find_map(|sh| match &sh.kind {
            turappt_model::ShapeKind::Table(t) => Some(t.clone()),
            _ => None,
        })
        .unwrap();
    let cell = |r: usize, c: usize| crate::assist::body_text(&table.cell(r, c).unwrap().text);
    assert_eq!((cell(0, 0), cell(0, 1), cell(0, 2)), ("Action".into(), "Owner".into(), "Due".into()));
    assert_eq!((cell(1, 0), cell(1, 1), cell(1, 2)), ("Send minutes".into(), "Ana".into(), "Friday".into()));
    assert_eq!(v["minutes"]["date"], "3 June");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.active().unwrap().doc.slides.len(), slides);
}

#[test]
fn without_the_assistant_the_transcript_goes_to_the_notes_of_a_template() {
    let mut s = Session::with_new();
    let transcript = "Ana: let's start. Ben: the budget is fine.";
    let v = s.execute("mom.slides", &json!({"text": transcript, "parse": false, "title": "Budget call", "date": "4 June"})).unwrap();
    let st = s.active().unwrap();
    let first = v["first"].as_u64().unwrap() as usize;
    assert_eq!(st.doc.slides[first].title(), "Budget call");
    let discussion = &st.doc.slides[first + 3];
    assert_eq!(discussion.title(), "Discussion points");
    assert_eq!(crate::assist::body_text(&discussion.notes), transcript);
    assert!(s.execute("mom.slides", &json!({"text": "```\n```"})).is_err(), "nothing to read");
}

#[test]
fn many_items_continue_on_another_slide() {
    let mut s = Session::with_new();
    let points: String = (1..=11).map(|i| format!("- Point {i}\n")).collect();
    let v = s.execute("mom.slides", &json!({"text": format!("## Discussion points\n{points}")})).unwrap();
    assert_eq!(v["slides"], 8);
    let st = s.active().unwrap();
    let first = v["first"].as_u64().unwrap() as usize;
    assert_eq!(st.doc.slides[first + 4].title(), "Discussion points (cont.)");
}

#[test]
fn an_unknown_provider_in_the_preferences_file_is_dropped() {
    let p = crate::Prefs { assist_provider: "mystery".into(), ..crate::Prefs::default() }.sanitized();
    assert!(p.assist_provider.is_empty());
    let p = crate::Prefs { assist_provider: "openai".into(), ..crate::Prefs::default() }.sanitized();
    assert_eq!(p.assist_provider, "openai");
}
