//! The AI assistant's commands against the in-memory assistant and the in-memory ChatGPT: consent to
//! the server's notice, requests on the selection, inserting replies as undoable edits, follow-ups,
//! failures, background requests and Cancel, meeting minutes with and without the model, and ChatGPT
//! with the person's own sign-in (prepare, then the answer from ChatGPT).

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
    assert_eq!(st["state"], "consent_required");
    assert!(!st["server"]["notice"].as_str().unwrap().is_empty(), "the notice to show comes from the server");
    s.run("assist.consent", &json!({"accept": true})).unwrap();
    assert_eq!(server.consent(), Some(1), "the server keeps the consent");
    assert!(s.run("assist.run", &json!({"action": "improve"})).is_ok());
    assert_eq!(server.asked().len(), 1);
    // Withdrawn: nothing is sent again.
    s.run("assist.consent", &json!({"accept": false})).unwrap();
    assert!(s.run("assist.run", &json!({"action": "improve"})).is_err());
    assert_eq!(server.asked().len(), 1);
}

#[test]
fn a_notice_changed_since_it_was_shown_is_fetched_again() {
    let server = FakeAssist::new();
    let mut s = session("x", &server);
    s.run("assist.status", &json!({})).unwrap();
    server.set_notice_version(2);
    assert!(s.run("assist.consent", &json!({"accept": true})).is_err(), "the version shown is out of date");
    let st = s.run("assist.status", &json!({})).unwrap();
    assert_eq!(st["server"]["noticeVersion"], 2, "the new notice is there to show");
    assert_eq!(st["consentError"]["error"], "consent_required");
    s.run("assist.consent", &json!({"accept": true})).unwrap();
    assert_eq!(server.consent(), Some(2));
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
    let server = FakeAssist::new().with_providers(&[]).with_modes(&["api_key"]).consented();
    let mut s = session("Text", &server);
    s.run("select.all", &json!({})).unwrap();
    assert_eq!(s.run("assist.status", &json!({})).unwrap()["state"], "no_key");
    let e = s.run("assist.run", &json!({"action": "summarize", "acceptNotice": true})).unwrap_err().to_string();
    assert!(e.contains("account page"), "{e}");
    server.fail_with(Some((403, "assist_disabled")));
    let e = s.run("assist.run", &json!({"action": "summarize"})).unwrap_err().to_string();
    assert!(e.contains("turned off by your administrator"), "{e}");
    assert_eq!(s.run("assist.status", &json!({})).unwrap()["state"], "assist_disabled");
    assert!(s.run("assist.insert", &json!({})).is_err(), "no reply to insert");
    assert_eq!(body(&s), "Text");
    let e = s.run("assist.run", &json!({"action": "improve", "text": ""}));
    assert!(e.is_err(), "nothing selected, nothing to improve");
}

fn wait_for_status(s: &mut Session) {
    for _ in 0..200 {
        poll(s);
        if super::status(s).is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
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
    let server = FakeAssist::new().consented().reply("ask", "Background answer.");
    let mut s = session("x", &server);
    set_notify(&mut s, Some(Arc::new(|| {})));
    s.run("assist.status", &json!({})).unwrap();
    wait_for_status(&mut s);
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

// ChatGPT with the person's own sign-in.

/// ChatGPT sign-in runs on the desktop only.
#[cfg(not(target_arch = "wasm32"))]
mod chatgpt {
    use std::sync::Arc;

    use serde_json::json;
    use turaword_account::chatgpt::signin::fake::FakePlan;
    use turaword_account::chatgpt::{Error as PlanError, Plan};
    use turaword_account::fake_assist::FakeAssist;

    use super::{poll, session, set_notify, wait_for_status};
    use crate::Session;

    fn chatgpt_session(text: &str, server: &FakeAssist, plan: &FakePlan) -> Session {
        let mut s = session(text, server);
        let p: Arc<dyn Plan> = Arc::new(plan.clone());
        crate::assist::set_plan(&mut s, Some(p));
        s
    }

    #[test]
    fn chatgpt_requests_are_prepared_by_the_server_then_sent_from_here_with_the_history() {
        let server = FakeAssist::new().consented();
        let plan = FakePlan::new().signed_in().reply("Clearer words.");
        let mut s = chatgpt_session("Muddled words.", &server, &plan);
        s.run("select.all", &json!({})).unwrap();
        let st = s.run("assist.status", &json!({})).unwrap();
        assert_eq!(st["state"], "ready");
        assert_eq!(st["provider"], "chatgpt", "ChatGPT is the default where it is allowed");
        assert_eq!(st["chatgpt"]["email"], "writer@example.com");
        let r = s.run("assist.run", &json!({"action": "improve"})).unwrap();
        assert_eq!((r["text"].as_str(), r["provider"].as_str()), (Some("Clearer words."), Some("chatgpt")));
        assert_eq!(r["model"], "fake-flagship", "the first model listed");
        assert!(server.asked().is_empty(), "the server didn't ask a provider itself");
        assert_eq!(server.prepared()[0]["text"], "Muddled words.");
        let sent = &plan.requests()[0];
        assert_eq!(sent.instructions, "You help with improve.", "the server's instructions");
        assert!(sent.input.contains("<document_text>Muddled words.</document_text>"), "the server's input");
        // A follow-up: the conversation goes to the server, and its history to ChatGPT, in order.
        s.run("assist.run", &json!({"action": "ask", "instruction": "Shorter?", "followUp": true})).unwrap();
        let sent = &plan.requests()[1];
        assert_eq!(sent.history.len(), 2);
        assert_eq!((sent.history[0].role.as_str(), sent.history[1].role.as_str()), ("user", "assistant"));
        assert_eq!(sent.history[1].content, "Clearer words.");
        // The model picked is used.
        s.run("assist.models", &json!({})).unwrap();
        s.run("assist.setModel", &json!({"model": "fake-mini"})).unwrap();
        assert!(s.run("assist.setModel", &json!({"model": "nope"})).is_err());
        s.run("assist.run", &json!({"action": "summarize"})).unwrap();
        assert_eq!(plan.requests()[2].model, "fake-mini");
    }

    #[test]
    fn without_consent_nothing_reaches_chatgpt_or_the_server() {
        let server = FakeAssist::new();
        let plan = FakePlan::new().signed_in();
        let mut s = chatgpt_session("Patient text.", &server, &plan);
        s.run("select.all", &json!({})).unwrap();
        assert!(s.run("assist.run", &json!({"action": "summarize"})).is_err());
        assert!(plan.requests().is_empty() && server.prepared().is_empty());
        // Even when the status said yes but the server says the consent is gone (428).
        s.run("assist.consent", &json!({"accept": true})).unwrap();
        let _ = s.run("assist.status", &json!({}));
        server.fail_with(Some((428, "consent_required")));
        let e = s.run("assist.run", &json!({"action": "summarize"})).unwrap_err().to_string();
        assert!(e.contains("agree"), "{e}");
        assert!(plan.requests().is_empty());
        assert_eq!(crate::assist::status_json(&s)["state"], "consent_required");
    }

    #[test]
    fn the_administrator_can_turn_it_off_or_allow_only_api_keys() {
        let server = FakeAssist::new().consented();
        let plan = FakePlan::new().signed_in();
        let mut s = chatgpt_session("Text.", &server, &plan);
        s.run("select.all", &json!({})).unwrap();
        server.set_enabled(false);
        assert_eq!(s.run("assist.status", &json!({"refresh": true})).unwrap()["state"], "assist_disabled");
        assert!(s.run("assist.run", &json!({"action": "summarize"})).is_err());
        assert!(s.run("assist.signIn", &json!({})).is_err() || plan.counts().0 == 0);
        assert!(plan.requests().is_empty());
        server.set_enabled(true);
        let server2 = server.clone().with_modes(&["api_key"]);
        let st = s.run("assist.status", &json!({"refresh": true})).unwrap();
        assert_eq!(st["provider"], "claude", "only API keys are allowed now");
        assert_eq!(st["providers"], json!(["claude"]));
        s.run("assist.run", &json!({"action": "summarize"})).unwrap();
        assert_eq!(server2.asked().len(), 1);
        assert!(plan.requests().is_empty());
    }

    #[test]
    fn chatgpt_failures_keep_their_codes_and_a_usage_limit_says_so() {
        let server = FakeAssist::new().consented();
        let plan = FakePlan::new().signed_in();
        let mut s = chatgpt_session("Text.", &server, &plan);
        s.run("select.all", &json!({})).unwrap();
        plan.set_fail(Some(PlanError::UsageLimit));
        let e = s.run("assist.run", &json!({"action": "summarize"})).unwrap_err().to_string();
        assert!(e.contains("Usage limit reached"), "{e}");
        assert_eq!(crate::assist::status_json(&s)["result"]["reply"]["error"], "subscription_sharing_usage_limit_exceeded");
        plan.set_fail(Some(PlanError::NotEligible));
        let _ = s.run("assist.run", &json!({"action": "summarize"}));
        assert_eq!(crate::assist::status_json(&s)["result"]["reply"]["error"], "subscription_sharing_user_not_eligible");
        // A session that ended: sign in again.
        plan.set_fail(Some(PlanError::SignInAgain));
        let _ = s.run("assist.run", &json!({"action": "summarize"}));
        assert_eq!(crate::assist::status_json(&s)["chatgpt"]["signedIn"], false);
    }

    #[test]
    fn signing_in_and_out_and_the_one_time_message() {
        let server = FakeAssist::new().consented();
        let plan = FakePlan::new();
        let mut s = chatgpt_session("Text.", &server, &plan);
        s.run("select.all", &json!({})).unwrap();
        assert_eq!(s.run("assist.status", &json!({})).unwrap()["state"], "chatgpt_sign_in");
        let e = s.run("assist.run", &json!({"action": "summarize"})).unwrap_err().to_string();
        assert!(e.contains("Continue with ChatGPT"), "{e}");
        assert!(server.prepared().is_empty(), "nothing is prepared without a sign-in");
        let r = s.run("assist.signIn", &json!({})).unwrap();
        assert_eq!(r["planUsage"], true);
        let st = s.run("assist.status", &json!({})).unwrap();
        assert_eq!(st["state"], "ready");
        assert_eq!(st["chatgpt"]["welcomePending"], true);
        assert_eq!(st["chatgpt"]["models"].as_array().map(Vec::len), Some(2));
        s.run("assist.dismissWelcome", &json!({})).unwrap();
        assert!(s.prefs.assist_chatgpt_welcomed);
        let out = s.run("assist.signOut", &json!({})).unwrap();
        assert_eq!(out["revoked"], true);
        assert_eq!(plan.account(), None);
        s.run("assist.signIn", &json!({})).unwrap();
        assert_eq!(s.run("assist.status", &json!({})).unwrap()["chatgpt"]["welcomePending"], false, "shown only once");
        // A sign-in without plan usage is kept, but nothing is sent.
        s.run("assist.signOut", &json!({})).unwrap();
        let plan2 = plan.clone().with_plan_usage(false);
        s.run("assist.signIn", &json!({})).unwrap();
        assert!(s.run("assist.run", &json!({"action": "summarize"})).is_err());
        assert!(plan2.requests().is_empty());
    }

    #[test]
    fn cancel_stops_a_chatgpt_request_running_in_the_background() {
        let server = FakeAssist::new().consented();
        let plan = FakePlan::new().signed_in();
        let mut s = chatgpt_session("x", &server, &plan);
        set_notify(&mut s, Some(Arc::new(|| {})));
        s.run("assist.status", &json!({})).unwrap();
        wait_for_status(&mut s);
        assert_eq!(s.run("assist.run", &json!({"action": "ask", "instruction": "Why?"})).unwrap()["started"], true);
        assert_eq!(s.run("assist.cancel", &json!({})).unwrap()["cancelled"], true);
        std::thread::sleep(std::time::Duration::from_millis(200));
        poll(&mut s);
        assert!(crate::assist::last(&s).is_none(), "the cancelled request's reply is dropped");
        assert!(!crate::assist::running(&s));
    }

    #[test]
    fn the_provider_can_be_picked_among_those_allowed() {
        let server = FakeAssist::new().consented().with_providers(&["claude", "openai"]);
        let plan = FakePlan::new().signed_in();
        let mut s = chatgpt_session("Words.", &server, &plan);
        s.run("select.all", &json!({})).unwrap();
        assert_eq!(s.run("assist.status", &json!({})).unwrap()["providers"], json!(["chatgpt", "claude", "openai"]));
        s.run("assist.setProvider", &json!({"provider": "openai"})).unwrap();
        s.run("assist.run", &json!({"action": "summarize"})).unwrap();
        assert_eq!(server.asked()[0]["provider"], "openai");
        assert!(plan.requests().is_empty());
        assert!(s.run("assist.setProvider", &json!({"provider": "gemini"})).is_err());
    }

    /// A plain session (the CLI, the MCP server, a test running every command) never builds the real ChatGPT
    /// client: nothing opens a browser or keeps a sign-in, and the commands say it is for the desktop app.
    #[test]
    fn without_the_desktop_app_the_real_sign_in_is_never_built() {
        let mut s = Session::new(turaword_doc::Document::from_text("Words."));
        for (id, params) in [
            ("assist.signIn", json!({})),
            ("assist.signIn", json!({"newAccount": true})),
            ("assist.signOut", json!({})),
            ("assist.signInCancel", json!({})),
            ("assist.models", json!({"refresh": true})),
            ("assist.status", json!({"refresh": true})),
        ] {
            let started = std::time::Instant::now();
            let r = s.run(id, &params);
            assert!(started.elapsed() < std::time::Duration::from_secs(30), "{id} waited for something");
            if id == "assist.signIn" || id == "assist.signOut" {
                let e = r.expect_err(id).to_string();
                assert!(e.contains("desktop app"), "{id}: {e}");
            }
        }
        let st = crate::assist::status_json(&s);
        assert_eq!(st["chatgpt"]["available"], false);
        assert_eq!(st["chatgpt"]["signingIn"], false);
        assert_eq!(st["chatgpt"]["signedIn"], false);
    }
}
