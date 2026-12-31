//! The AI assistant, Citations and Meeting Minutes panes driven like a person, against in-memory
//! servers (`FakeAssist`) and the engine.

use std::sync::Arc;

use egui::accesskit::Role;
use egui::{Event, Modifiers, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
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

/// Steps while background work (status, consent, sign-in) finishes.
fn settle(h: &mut Harness<'_, SlideApp>) {
    for _ in 0..40 {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.run_steps(2);
}

#[test]
fn improve_from_the_review_tab_asks_once_then_replaces_the_selection() {
    let fake = FakeAssist::new();
    fake.reply_with("improve", "The data were robust.");
    fake.set_consent(false);
    let (mut h, id) = editing(&fake, "the data was robust", (0, 19));
    h.state_mut().ui.tab = "Review".into();
    h.run_steps(3);
    h.get_by_label("Improve").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.pane.as_deref(), Some("assistant"));
    // The server's data notice comes first; nothing is sent before the person agrees.
    settle(&mut h);
    assert!(h.query_by_label_contains("Before you use the AI assistant").is_some());
    assert!(fake.bodies().is_empty());
    h.get_by_label("I agree").click();
    wait_for_answer(&mut h);
    assert_eq!(fake.bodies_to("/v1/assist/consent")[0], json!({"accept": true, "version": 1}));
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

mod chatgpt {
    use std::sync::atomic::{AtomicBool, Ordering};

    use turappt_engine::chatgpt::signin::fake::FakePlan;
    use turappt_engine::chatgpt::{Account, Answer, Error, Model, Plan, ResponseRequest, SignInKind, SignedOut};

    use super::*;

    /// A pane open on a deck whose server allows only the ChatGPT sign-in, with `plan`.
    fn pane(fake: &FakeAssist, plan: Arc<dyn Plan>) -> Harness<'static, SlideApp> {
        fake.set_modes(&["chatgpt_signin"]);
        let mut s = Session::with_new();
        let f = fake.clone();
        s.assist.set_transport(Some(Arc::new(move || Arc::new(f.clone()))));
        s.assist.set_plan(Some(plan));
        let mut h = crate::test_harness::harness(s, Services::default());
        let _ = h.state_mut().run("view.pane", json!({"pane": "assistant"}));
        settle(&mut h);
        h
    }

    fn disabled(h: &Harness<'_, SlideApp>, label: &str) -> bool {
        h.get_by_role_and_label(Role::Button, label).accesskit_node().is_disabled()
    }

    /// A browser sign-in nobody finishes: waits until cancelled.
    struct NeverSignedIn;

    impl Plan for NeverSignedIn {
        fn account(&self) -> Option<Account> {
            None
        }
        fn sign_in(&self, _: SignInKind, cancel: &AtomicBool) -> Result<Account, Error> {
            while !cancel.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            Err(Error::Cancelled)
        }
        fn sign_out(&self) -> Result<SignedOut, Error> {
            Ok(SignedOut { revoked: true })
        }
        fn models(&self) -> Result<Vec<Model>, Error> {
            Err(Error::NotSignedIn)
        }
        fn respond(&self, _: &ResponseRequest, _: &AtomicBool, _: &mut dyn FnMut(&str)) -> Result<Answer, Error> {
            Err(Error::NotSignedIn)
        }
    }

    #[test]
    fn the_consent_screen_shows_the_servers_notice_and_not_now_sends_nothing() {
        let fake = FakeAssist::new();
        fake.set_consent(false);
        let plan = FakePlan::new().signed_in();
        let mut h = pane(&fake, Arc::new(plan.clone()));
        let paragraphs = h.state().session.assist.status().unwrap().notice_paragraphs().iter().map(|p| p.to_string()).collect::<Vec<_>>();
        assert!(paragraphs.len() >= 2);
        for p in &paragraphs {
            assert!(h.query_by_label(p).is_some(), "paragraph shown: {p}");
        }
        assert!(h.query_by_label("Notice version 1").is_some());
        assert!(h.query_by_label("Continue with ChatGPT").is_none(), "nothing else before consent");
        h.get_by_label("Not now").click();
        settle(&mut h);
        assert!(fake.bodies_to("/v1/assist/consent").is_empty());
        assert!(plan.requests().is_empty());
        assert_ne!(h.state().ui.pane.as_deref(), Some("assistant"));
    }

    #[test]
    fn continue_with_chatgpt_waits_for_the_browser_and_can_be_cancelled() {
        let fake = FakeAssist::new();
        let mut h = pane(&fake, Arc::new(NeverSignedIn));
        assert_eq!(h.state().session.assist.choice("").as_deref(), Some("chatgpt"), "the plan is the default");
        assert!(!disabled(&h, "Continue with ChatGPT"));
        h.get_by_role_and_label(Role::Button, "Continue with ChatGPT").click();
        h.run_steps(3);
        assert!(disabled(&h, "Continue with ChatGPT"), "disabled while the browser is open");
        assert!(h.query_by_label("Waiting for the browser…").is_some());
        h.get_by_role_and_label(Role::Button, "Cancel").click();
        settle(&mut h);
        assert!(h.query_by_label("Waiting for the browser…").is_none());
        assert!(!disabled(&h, "Continue with ChatGPT"));
    }

    #[test]
    fn after_signing_in_the_account_model_and_plan_usage_show() {
        let fake = FakeAssist::new();
        let plan = FakePlan::new();
        let mut h = pane(&fake, Arc::new(plan.clone()));
        h.get_by_role_and_label(Role::Button, "Continue with ChatGPT").click();
        settle(&mut h);
        // The one-time message, then the connected account.
        assert!(h.query_by_label("You're using your ChatGPT plan").is_some());
        h.get_by_label("Got it").click();
        settle(&mut h);
        assert!(h.state().session.prefs.assist_chatgpt_welcomed);
        assert!(h.query_by_label("Connected to ChatGPT as writer@example.com").is_some());
        assert!(h.query_by_label("Using ChatGPT plan").is_some());
        assert!(h.query_by_label("Manage usage").is_some());
        assert!(h.query_by_label("Model").is_some());
        h.get_by_label("Disconnect").click();
        settle(&mut h);
        assert_eq!(plan.counts(), (1, 1));
        assert!(h.query_by_label("Continue with ChatGPT").is_some());
    }

    #[test]
    fn a_usage_limit_offers_manage_usage_first() {
        let fake = FakeAssist::new();
        let plan = FakePlan::new().signed_in();
        plan.set_fail(Some(Error::UsageLimit));
        let mut h = pane(&fake, Arc::new(plan.clone()));
        h.state_mut().session.prefs.assist_chatgpt_welcomed = true;
        h.state_mut().assist_ui.ask = "Shorten this".into();
        h.run_steps(2);
        crate::panels::assistant::start(h.state_mut(), json!({"action": "ask", "instruction": "Shorten this"}));
        for _ in 0..200 {
            h.run_steps(1);
            if h.state().assist_ui.error.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        h.run_steps(3);
        assert!(h.query_by_label("ChatGPT: Usage limit reached").is_some());
        h.get_by_role_and_label(Role::Button, "Manage usage").click();
        let mut opened = false;
        for _ in 0..4 {
            h.step();
            opened |= h
                .output()
                .platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::OpenUrl(open) if open.url == turappt_account::assist::MANAGE_USAGE_URL));
        }
        assert!(opened, "Manage usage opens ChatGPT's usage settings");
        assert!(h.query_by_label("Retry").is_some());
    }
}

#[test]
fn design_ideas_from_the_home_tab_show_in_the_pane_and_apply() {
    let fake = FakeAssist::new();
    fake.reply_with("ask", r#"{"ideas": [{"label": "Steps as chevrons", "diagram": "chevron"}, {"label": "A cycle", "diagram": "cycle"}]}"#);
    let mut s = Session::with_new();
    let f = fake.clone();
    s.assist.set_transport(Some(Arc::new(move || Arc::new(f.clone()))));
    s.execute("slide.new", &json!({"layout": "titleAndContent", "title": "Plan", "body": "Screening\nTreatment\nFollow-up"})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.state_mut().ui.tab = "Home".into();
    h.run_steps(3);
    assert!(h.query_by_label("AI Ideas").is_some(), "Home › Design Ideas offers the AI's ideas");
    let _ = h.state_mut().run("app.assist", json!({"task": "designIdeas"}));
    wait_for_answer(&mut h);
    assert!(fake.bodies()[0]["text"].as_str().unwrap().contains("Treatment"), "the slide's text went");
    assert_eq!(h.state().assist_ui.ideas.len(), 3, "two from the answer, one of ours to make three");
    assert!(h.query_by_label_contains("Steps as chevrons").is_some());
    h.get_all_by_label("Apply").next().unwrap().click();
    h.run_steps(3);
    let st = h.state().session.active().unwrap();
    let kinds: Vec<String> = st.doc.slides[st.selection.slide].shapes.iter().filter_map(|sh| sh.diagram.as_ref().map(|d| d.kind.clone())).collect();
    assert_eq!(kinds, vec!["chevron".to_string()]);
}

#[test]
fn generate_slides_builds_the_planned_slides_from_the_pane() {
    let fake = FakeAssist::new();
    fake.reply_with("ask", r#"{"slides": [{"layout": "title", "title": "Asthma update", "subtitle": "2027"}, {"layout": "content", "title": "Inhaler technique", "bullets": ["Shake", "Breathe out"], "icons": ["inhaler"]}]}"#);
    let mut s = Session::with_new();
    let f = fake.clone();
    s.assist.set_transport(Some(Arc::new(move || Arc::new(f.clone()))));
    let slides = s.active().unwrap().doc.slides.len();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.state_mut().ui.pane = Some("assistant".into());
    h.state_mut().assist_ui.ask = "An asthma update for nurses".into();
    settle(&mut h);
    h.get_by_label("Generate slides from prompt").click();
    wait_for_answer(&mut h);
    assert!(h.query_by_label_contains("slides planned:").is_some());
    h.get_by_label("Build slides").click();
    h.run_steps(3);
    let st = h.state().session.active().unwrap();
    assert_eq!(st.doc.slides.len(), slides + 2);
    assert!(st.doc.slides.iter().any(|sl| sl.title() == "Inhaler technique"));
}
