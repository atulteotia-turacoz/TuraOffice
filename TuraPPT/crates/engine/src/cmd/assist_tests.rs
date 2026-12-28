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
fn status_reads_the_server_and_consent_is_kept_by_the_server() {
    let fake = FakeAssist::new();
    fake.set_consent(false);
    let mut s = session(&fake);
    let v = s.execute("assist.status", &json!({"refresh": true})).unwrap();
    assert_eq!((v["known"].as_bool(), v["enabled"].as_bool(), v["hasKey"].as_bool()), (Some(true), Some(true), Some(true)));
    assert!(!v["notice"].as_str().unwrap().is_empty());
    assert_eq!(v["consent"]["given"], false);
    assert_eq!(v["noticeVersion"], 1);
    let v = s.execute("assist.consent", &json!({})).unwrap();
    assert_eq!(v["consent"]["given"], true);
    assert_eq!(fake.bodies_to("/v1/assist/consent")[0], json!({"accept": true, "version": 1}));
    // The older command name agrees too, and `accept: false` withdraws.
    let v = s.execute("assist.acceptNotice", &json!({"accept": false})).unwrap();
    assert_eq!(v["consent"]["given"], false);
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
    // Nothing is sent until the server's status (with the person's consent) is known.
    assert!(s.execute("assist.run", &json!({"task": "summarizeSlide"})).is_err());
    wait(&mut s, &woken, 1);
    assert!(fake.bodies().is_empty());
    let v = s.execute("assist.run", &json!({"task": "summarizeSlide"})).unwrap();
    assert_eq!(v["started"], true);
    let done = wait(&mut s, &woken, 2);
    assert_eq!(done["result"]["text"], "Short.");
    assert!(done.get("running").is_none());
    assert!(fake.bodies()[0]["text"].as_str().unwrap().contains("Title: Efficacy"), "the slide's text is sent");
    // A cancelled request's answer never shows.
    s.execute("assist.run", &json!({"action": "ask", "text": "later"})).unwrap();
    assert_eq!(s.execute("assist.cancel", &json!({})).unwrap()["cancelled"], true);
    let after = wait(&mut s, &woken, 3);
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
    let p = crate::Prefs { assist_provider: "chatgpt".into(), ..crate::Prefs::default() }.sanitized();
    assert_eq!(p.assist_provider, "chatgpt");
}

mod chatgpt {
    use super::*;
    use crate::chatgpt::Error;
    use crate::chatgpt::signin::fake::FakePlan;

    /// A session whose server allows only the ChatGPT sign-in, with `plan` as the person's ChatGPT.
    fn session_with(fake: &FakeAssist, plan: &FakePlan) -> Session {
        fake.set_modes(&["chatgpt_signin"]);
        let mut s = session(fake);
        s.assist.set_plan(Some(Arc::new(plan.clone())));
        s
    }

    #[test]
    fn a_request_is_prepared_by_the_server_and_sent_with_the_persons_chatgpt() {
        let fake = FakeAssist::new();
        let plan = FakePlan::new().signed_in().reply("Shorter.");
        let mut s = session_with(&fake, &plan);
        let v = s.execute("assist.run", &json!({"action": "ask", "instruction": "Why?", "text": "the data", "followUp": true})).unwrap();
        assert_eq!((v["text"].as_str(), v["provider"].as_str(), v["model"].as_str()), (Some("Shorter."), Some("chatgpt"), Some("fake-flagship")));
        assert!(fake.bodies().is_empty(), "the server didn't call a provider");
        let prepared = fake.bodies_to("/v1/assist/prepare");
        assert_eq!(prepared.len(), 1);
        assert!(prepared[0].get("provider").is_none());
        let sent = plan.requests();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].instructions.contains("ask"), "the server's instructions");
        assert!(sent[0].input.contains("<document_text>") && sent[0].input.contains("the data"));
        assert!(sent[0].history.is_empty());
        // A follow-up carries the conversation, prepared by the server, before the new input.
        s.execute("assist.run", &json!({"action": "ask", "instruction": "And then?", "followUp": true})).unwrap();
        let sent = plan.requests();
        assert_eq!(sent[1].history.len(), 2);
        assert_eq!(sent[1].history[1].content, "Shorter.");
        assert_eq!(fake.bodies_to("/v1/assist/prepare")[1]["history"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn nothing_is_sent_before_consent() {
        let fake = FakeAssist::new();
        fake.set_consent(false);
        let plan = FakePlan::new().signed_in();
        let mut s = session_with(&fake, &plan);
        let e = s.execute("assist.run", &json!({"action": "summarize", "text": "patient data"})).unwrap_err().to_string();
        assert!(e.contains("agree"), "{e}");
        assert!(fake.bodies_to("/v1/assist/prepare").is_empty(), "no text reached the server");
        assert!(plan.requests().is_empty(), "nor ChatGPT");
        s.execute("assist.consent", &json!({"accept": true})).unwrap();
        s.execute("assist.run", &json!({"action": "summarize", "text": "x"})).unwrap();
        assert_eq!(plan.requests().len(), 1);
        // Withdrawn on the website meanwhile: the server's 428 shows the notice again.
        fake.set_consent(false);
        assert!(s.execute("assist.run", &json!({"action": "summarize", "text": "x"})).is_err());
        assert_eq!(s.execute("assist.poll", &json!({})).unwrap()["result"]["error"]["kind"], "consent_required");
        assert_eq!(s.execute("assist.status", &json!({})).unwrap()["consent"]["given"], false);
        assert_eq!(plan.requests().len(), 1);
    }

    #[test]
    fn turned_off_by_the_administrator_reaches_no_provider() {
        let fake = FakeAssist::new();
        let plan = FakePlan::new().signed_in();
        let mut s = session_with(&fake, &plan);
        s.execute("assist.status", &json!({"refresh": true})).unwrap();
        fake.set_enabled(false);
        let e = s.execute("assist.run", &json!({"action": "improve", "text": "x"})).unwrap_err().to_string();
        assert_eq!(e, "The AI assistant is turned off by your administrator.");
        let err = &s.execute("assist.poll", &json!({})).unwrap()["result"]["error"];
        assert_eq!(err["kind"], "assist_disabled");
        assert_eq!(err["detail"], "The AI assistant is turned off for your organisation.");
        assert!(plan.requests().is_empty());
    }

    #[test]
    fn chatgpt_errors_keep_their_codes_and_cancel_stops_the_answer() {
        let fake = FakeAssist::new();
        let plan = FakePlan::new().signed_in();
        let mut s = session_with(&fake, &plan);
        plan.set_fail(Some(Error::UsageLimit));
        let e = s.execute("assist.run", &json!({"action": "improve", "text": "x"})).unwrap_err().to_string();
        assert!(e.starts_with("Usage limit reached"), "{e}");
        assert_eq!(s.execute("assist.poll", &json!({})).unwrap()["result"]["error"]["kind"], "subscription_sharing_usage_limit_exceeded");
        plan.set_fail(Some(Error::NotEligible));
        s.execute("assist.run", &json!({"action": "improve", "text": "x"})).unwrap_err();
        assert_eq!(s.execute("assist.poll", &json!({})).unwrap()["result"]["error"]["kind"], "subscription_sharing_user_not_eligible");
        plan.set_fail(None);
        // In the window: Cancel sets the request's flag, so the stream is closed and its answer dropped.
        let woken = Arc::new(AtomicUsize::new(0));
        let w = woken.clone();
        s.assist.set_background(Some(Arc::new(move || {
            w.fetch_add(1, Ordering::SeqCst);
        })));
        let before = s.execute("assist.poll", &json!({})).unwrap()["result"].clone();
        s.execute("assist.run", &json!({"action": "ask", "text": "later"})).unwrap();
        assert_eq!(s.execute("assist.cancel", &json!({})).unwrap()["cancelled"], true);
        let after = wait(&mut s, &woken, 1);
        assert_eq!(after["result"], before, "the cancelled answer never shows");
    }

    #[test]
    fn sign_in_models_and_sign_out() {
        let fake = FakeAssist::new();
        let plan = FakePlan::new();
        let mut s = session_with(&fake, &plan);
        // Not signed in: refused before anything is sent.
        let e = s.execute("assist.run", &json!({"action": "improve", "text": "x"})).unwrap_err().to_string();
        assert!(e.contains("Continue with ChatGPT"), "{e}");
        assert!(fake.bodies_to("/v1/assist/prepare").is_empty());
        let v = s.execute("assist.signIn", &json!({})).unwrap();
        assert_eq!(v["chatgpt"]["signedIn"], true);
        assert_eq!(v["chatgpt"]["email"], "writer@example.com");
        assert_eq!(v["chatgpt"]["welcomePending"], true);
        s.execute("assist.dismissWelcome", &json!({})).unwrap();
        assert_eq!(s.execute("assist.status", &json!({})).unwrap()["chatgpt"]["welcomePending"], false);
        let m = s.execute("assist.models", &json!({"refresh": true})).unwrap();
        assert_eq!(m["models"].as_array().unwrap().len(), 2);
        assert_eq!(m["model"], "fake-flagship", "the first listed by default");
        s.execute("assist.setModel", &json!({"model": "fake-mini"})).unwrap();
        assert!(s.execute("assist.setModel", &json!({"model": "unlisted"})).is_err());
        s.execute("assist.run", &json!({"action": "improve", "text": "x"})).unwrap();
        assert_eq!(plan.requests()[0].model, "fake-mini");
        let v = s.execute("assist.signOut", &json!({})).unwrap();
        assert_eq!(v["chatgpt"]["signedIn"], false);
        assert_eq!(v["chatgpt"]["signedOutRevoked"], true);
        assert_eq!(plan.counts(), (1, 1));
        // A sign-in without plan usage keeps the sign-in but sends nothing.
        let plan2 = FakePlan::new().with_plan_usage(false);
        s.assist.set_plan(Some(Arc::new(plan2.clone())));
        s.execute("assist.signIn", &json!({})).unwrap();
        let e = s.execute("assist.run", &json!({"action": "improve", "text": "x"})).unwrap_err().to_string();
        assert!(e.contains("wasn't allowed"), "{e}");
        assert!(plan2.requests().is_empty());
    }

    #[test]
    fn without_chatgpt_here_the_api_key_way_is_used_when_allowed() {
        let fake = FakeAssist::new();
        fake.set_modes(&["chatgpt_signin", "api_key"]);
        let mut s = session(&fake);
        // No ChatGPT sign-in in this program (as in the CLI): the default is the website's choice.
        let v = s.execute("assist.run", &json!({"action": "improve", "text": "x"})).unwrap();
        assert_eq!(v["provider"], "claude");
        let e = s.execute("assist.signIn", &json!({})).unwrap_err().to_string();
        assert!(e.contains("desktop app"), "{e}");
        let e = s.execute("assist.run", &json!({"action": "improve", "text": "x", "provider": "chatgpt"})).unwrap_err().to_string();
        assert!(e.contains("desktop app"), "{e}");
        // ChatGPT the only way allowed: it stays the choice, so the reason is given.
        fake.set_modes(&["chatgpt_signin"]);
        s.execute("assist.status", &json!({"refresh": true})).unwrap();
        let e = s.execute("assist.run", &json!({"action": "improve", "text": "x"})).unwrap_err().to_string();
        assert!(e.contains("desktop app"), "{e}");
        assert!(fake.bodies_to("/v1/assist/prepare").is_empty());
    }
}

// `assist.context` reads the selection and the slide's text and notes, changes nothing and asks
// no server: what Claude Desktop reads before it edits.
#[test]
fn context_reads_the_selection_and_the_slide_without_changing_anything() {
    let fake = FakeAssist::new();
    let mut s = session(&fake);
    editing(&mut s, "Primary endpoint met", ((0, 0), (0, 7)));
    s.execute("slide.notes", &json!({"text": "Mention the p-value."})).unwrap();
    let depth = undo_depth(&s);
    let c = s.execute("assist.context", &json!({})).unwrap();
    assert_eq!(c["selection"], "Primary");
    assert!(c["slideText"].as_str().unwrap().contains("Primary endpoint met"), "{c}");
    assert_eq!(c["notes"], "Mention the p-value.");
    assert_eq!((c["slide"].as_u64(), c["slides"].as_u64()), (Some(0), Some(1)));
    assert_eq!(undo_depth(&s), depth, "a query adds no undo step");
    assert!(fake.requests().is_empty(), "nothing is sent");
    assert!(s.execute("assist.context", &json!({"slide": 9})).is_err());
}
