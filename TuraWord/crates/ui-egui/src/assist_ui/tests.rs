//! The AI assistant pane and its menu items, against the in-memory assistant and the in-memory ChatGPT: the
//! consent screen, ChatGPT sign-in and its states, and the usage limit.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use turaword_account::chatgpt::signin::fake::FakePlan;
use turaword_account::chatgpt::{Account, Answer, Error as PlanError, Model, Plan, ResponseRequest, SignInKind, SignedOut};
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

/// Steps the window until the server has the person's consent (it is sent on a thread).
fn until_consented(h: &mut H<'_>, server: &FakeAssist, want: bool) {
    for _ in 0..200 {
        h.run_steps(1);
        if server.consent().is_some() == want && assist::consented(&h.state().session) == want {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the consent never changed");
}

/// Opening the pane shows the server's data notice first; once agreed, Improve Writing sends the selection, the
/// reply is shown, and Replace Selection puts it in the document as one undoable edit.
#[test]
fn the_pane_asks_for_the_notice_then_improves_and_replaces_the_selection() {
    let server = FakeAssist::new().with_modes(&["api_key"]).reply("improve", "A clearer sentence.");
    let mut h = harness(app("A unclear sentence.\nNext.", &server));
    h.run_steps(2);
    h.state_mut().run("ui.assist", json!({"action": "open"})).unwrap();
    settle(&mut h);
    assert!(crate::panes::open(h.state()).contains(&crate::panes::Pane::Assistant));
    assert!(button(&h, "I agree"), "the notice comes first");
    assert!(!button(&h, "Improve Writing"), "no request before agreeing");
    click(&mut h, "I agree");
    until_consented(&mut h, &server, true);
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
    let server = FakeAssist::new().with_providers(&[]).with_modes(&["api_key"]).consented();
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
    let server = FakeAssist::new().with_providers(&["claude", "openai"]).consented();
    let a = app("Some words here.", &server);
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
    let server = FakeAssist::new().consented();
    let a = app("Words to paraphrase.", &server);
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

/// The consent screen: the notice's paragraphs and version, "I agree" and "Not now", nothing else; "Not now" closes the
/// pane and sends nothing; "Withdraw consent" brings the screen back.
#[test]
fn the_consent_screen_shows_the_notice_and_its_choices() {
    let server = FakeAssist::new();
    let mut h = harness(app("Patient notes.", &server));
    h.run_steps(2);
    h.state_mut().run("ui.assist", json!({"action": "open"})).unwrap();
    settle(&mut h);
    assert!(h.query_all_by_label("Nothing is sent before you agree.").next().is_some(), "each paragraph is shown");
    assert!(h.query_all_by_label("Notice version 1").next().is_some());
    assert!(button(&h, "I agree") && button(&h, "Not now"));
    for b in ["Improve Writing", "Continue with ChatGPT", "Ask", "Withdraw consent"] {
        assert!(!button(&h, b), "{b} before agreeing");
    }
    click(&mut h, "Not now");
    assert!(!h.state().assistant.pane, "Not now closes the pane");
    assert_eq!(server.consent(), None);
    h.state_mut().run("ui.assist", json!({"action": "open"})).unwrap();
    h.run_steps(3);
    click(&mut h, "I agree");
    until_consented(&mut h, &server, true);
    click(&mut h, "Withdraw consent");
    until_consented(&mut h, &server, false);
    assert!(button(&h, "I agree"), "the notice is asked for again");
}

/// A plan whose sign-in waits for the browser until it is cancelled.
struct WaitingPlan;

impl Plan for WaitingPlan {
    fn account(&self) -> Option<Account> {
        None
    }
    fn sign_in(&self, _: SignInKind, cancel: &AtomicBool) -> Result<Account, PlanError> {
        while !cancel.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Err(PlanError::Cancelled)
    }
    fn sign_out(&self) -> Result<SignedOut, PlanError> {
        Ok(SignedOut { revoked: true })
    }
    fn models(&self) -> Result<Vec<Model>, PlanError> {
        Err(PlanError::NotSignedIn)
    }
    fn respond(&self, _: &ResponseRequest, _: &AtomicBool, _: &mut dyn FnMut(&str)) -> Result<Answer, PlanError> {
        Err(PlanError::NotSignedIn)
    }
}

fn chatgpt_app(text: &str, server: &FakeAssist, plan: Arc<dyn Plan>) -> WordApp {
    let mut a = app(text, server);
    assist::set_plan(&mut a.session, Some(plan));
    a
}

fn enabled(h: &H<'_>, name: &str) -> bool {
    h.query_all_by_label(name).find(|n| n.accesskit_node().role() == Role::Button).is_some_and(|n| !n.accesskit_node().is_disabled())
}

fn until(h: &mut H<'_>, what: &str, done: impl Fn(&H<'_>) -> bool) {
    for _ in 0..300 {
        h.run_steps(1);
        if done(h) {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("{what} never happened");
}

/// "Continue with ChatGPT" is offered while signed out, disabled while the browser is open (with a way to cancel), and
/// once signed in the pane shows the account with Disconnect, "Using ChatGPT plan" with "Manage usage", and the
/// one-time message.
#[test]
fn the_chatgpt_sign_in_button_follows_the_sign_in() {
    let server = FakeAssist::new().consented();
    let mut h = harness(chatgpt_app("Words.", &server, Arc::new(WaitingPlan)));
    h.run_steps(2);
    h.state_mut().run("ui.assist", json!({"action": "open"})).unwrap();
    settle(&mut h);
    assert!(h.query_all_by_label("Use your ChatGPT plan").next().is_some());
    assert!(enabled(&h, "Continue with ChatGPT"));
    assert!(!button(&h, "Improve Writing"), "nothing to ask before signing in");
    click(&mut h, "Continue with ChatGPT");
    until(&mut h, "the wait for the browser", |h| button(h, "Cancel Sign-in"));
    assert!(!enabled(&h, "Continue with ChatGPT"), "disabled while the browser is open");
    click(&mut h, "Cancel Sign-in");
    until(&mut h, "the cancel", |h| enabled(h, "Continue with ChatGPT"));

    let plan = FakePlan::new();
    assist::set_plan(&mut h.state_mut().session, Some(Arc::new(plan.clone())));
    h.run_steps(2);
    click(&mut h, "Continue with ChatGPT");
    until(&mut h, "the sign-in", |h| button(h, "Got it"));
    assert!(h.query_all_by_label("You're using your ChatGPT plan").next().is_some());
    assert!(!button(&h, "Improve Writing"), "the message comes first");
    click(&mut h, "Got it");
    assert!(h.state().session.prefs.assist_chatgpt_welcomed);
    assert!(h.query_all_by_label("Connected to ChatGPT as writer@example.com").next().is_some());
    assert!(button(&h, "Disconnect"));
    assert!(h.query_all_by_label("Using ChatGPT plan").next().is_some());
    assert!(h.query_all_by_label("Manage usage").any(|n| n.accesskit_node().role() == Role::Link), "a link beside the prompt box");
    assert!(button(&h, "Improve Writing"));
    click(&mut h, "Disconnect");
    until(&mut h, "the disconnect", |h| button(h, "Continue with ChatGPT"));
    assert_eq!(plan.counts(), (1, 1));
}

/// A usage limit says so with ChatGPT named, and "Manage usage" (the main action) opens ChatGPT's usage settings.
#[test]
fn a_usage_limit_offers_manage_usage() {
    let server = FakeAssist::new().consented();
    let plan = FakePlan::new().signed_in();
    plan.set_fail(Some(PlanError::UsageLimit));
    let mut a = chatgpt_app("Some words.", &server, Arc::new(plan.clone()));
    a.session.prefs.assist_chatgpt_welcomed = true;
    let mut h = harness(a);
    h.run_steps(2);
    h.state_mut().run("ui.assist", json!({"action": "open"})).unwrap();
    settle(&mut h);
    click(&mut h, "Summarize");
    until_replied(&mut h);
    assert!(h.query_all_by_label("ChatGPT: Usage limit reached").next().is_some());
    h.query_all_by_label("Manage usage").find(|n| n.accesskit_node().role() == Role::Button).expect("the main action").click();
    h.run_steps(1);
    let opened = h
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::OpenUrl(u) if u.url == "https://chatgpt.com/settings/usage"));
    assert!(opened, "ChatGPT's usage settings open");
    assert_eq!(plan.requests().len(), 1);
}
