//! Formulas › AI Assistant: nothing works before the person agrees to the server's notice; the pane
//! writes a formula and inserts it as one undo step, explains a formula from the cell menu,
//! previews and applies cleaned-up text, and says what to do when no key is saved. With ChatGPT it
//! offers Continue with ChatGPT (turned off while the browser is open), shows the connected account,
//! "Using ChatGPT plan" with Manage usage, the one-time plan message, and Manage usage when the
//! limit is reached. The server is the in-memory `FakeAssist`, ChatGPT the in-memory `FakePlan`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;
use turaexcel_account::chatgpt::signin::Error as PlanErr;
use turaexcel_account::chatgpt::signin::fake::FakePlan;
use turaexcel_account::docs::Transport;
use turaexcel_account::fake_assist::FakeAssist;
use turaexcel_engine::core::CellRef;
use turaexcel_ui_egui::grid;
use turaexcel_ui_egui::panes::assist::{Mode, open};

type Harness = crate::common::Harness;

fn session(fake: &FakeAssist) -> turaexcel_engine::Session {
    let mut s = crate::support::blank_session();
    let f = fake.clone();
    s.assist.set_transport(Some(Arc::new(move || Arc::new(f.clone()) as Arc<dyn Transport>)));
    s
}

fn shown(h: &Harness, cell: &str) -> String {
    let d = h.state().session.active().unwrap();
    turaexcel_engine::display::value_text(&d.wb, d.wb.active().unwrap(), CellRef::parse(cell).unwrap())
}

/// Runs frames until a label containing `text` shows (answers arrive off the UI thread).
fn wait_for(h: &mut Harness, text: &str) {
    for _ in 0..300 {
        crate::support::frames(h, 1);
        if h.query_by_label_contains(text).is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("{text:?} never showed");
}

fn open_pane(h: &mut Harness, mode: Mode) {
    let ctx = h.ctx.clone();
    open(h.state_mut(), &ctx, mode, false);
    // The server's answer (modes, consent) arrives off the UI thread.
    for _ in 0..300 {
        crate::support::frames(h, 1);
        if !h.state().session.assist.busy() && h.state_mut().session.execute("assist.status", json!({})).unwrap()["server"].is_object() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    crate::support::frames(h, 3);
}

fn type_text(h: &mut Harness, text: &str) {
    h.input_mut().events.push(Event::Text(text.to_string()));
    crate::support::frames(h, 2);
}

#[test]
fn a_formula_is_written_after_the_notice_is_agreed_to_and_inserted_as_one_undo_step() {
    let fake = FakeAssist::new();
    fake.set_consent(false);
    fake.reply_with("=SUM(A1:A3)\nAdds the three numbers.");
    let mut s = session(&fake);
    for (c, v) in [("A1", "1"), ("A2", "2"), ("A3", "3")] {
        s.execute("cell.set", json!({"cell": c, "input": v})).unwrap();
    }
    s.execute("selection.set", json!({"range": "A4"})).unwrap();
    let mut h = crate::support::harness(s, 3);
    open_pane(&mut h, Mode::Formula);
    // The notice comes first, in paragraphs with its version; nothing else is offered.
    wait_for(&mut h, "Text you send goes to the AI provider you connect.");
    assert!(h.query_by_label_contains("You can withdraw your consent at any time.").is_some());
    assert!(h.query_by_label("Notice version 1").is_some());
    assert!(h.query_by_label("Write formula").is_none());
    h.get_by_label("Not now").click();
    crate::support::frames(&mut h, 2);
    assert!(h.query_by_label_contains("stays off until you agree").is_some());
    assert!(!fake.consented());
    h.get_by_label("Read the notice again").click();
    crate::support::frames(&mut h, 2);
    h.get_by_label("I agree").click();
    wait_for(&mut h, "The formula goes in A4.");
    assert!(fake.consented());
    assert!(fake.bodies().is_empty(), "agreeing sends no data");
    h.get_by_label("Describe the formula you need:").click();
    crate::support::frames(&mut h, 2);
    type_text(&mut h, "total of column A");
    h.get_by_label("Write formula").click();
    wait_for(&mut h, "Adds the three numbers.");
    assert_eq!(fake.bodies()[0]["action"], "formula");
    assert!(fake.bodies()[0]["instruction"].as_str().unwrap().starts_with("total of column A"));
    let undo = h.state().session.active().unwrap().undo.len();
    h.get_by_label("Insert in active cell").click();
    crate::support::frames(&mut h, 3);
    assert_eq!(shown(&h, "A4"), "6");
    assert_eq!(h.state().session.active().unwrap().undo.len(), undo + 1);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(shown(&h, "A4"), "");
}

#[test]
fn a_reply_formula_that_doesnt_parse_cant_be_inserted() {
    let fake = FakeAssist::new();
    fake.reply_with("=SUM(A1:\nOops.");
    let s = session(&fake);
    let mut h = crate::support::harness(s, 3);
    open_pane(&mut h, Mode::Formula);
    h.get_by_label("Describe the formula you need:").click();
    crate::support::frames(&mut h, 2);
    type_text(&mut h, "x");
    h.get_by_label("Write formula").click();
    wait_for(&mut h, "This formula can't be inserted");
    h.get_by_label("Insert in active cell").click();
    crate::support::frames(&mut h, 3);
    assert_eq!(shown(&h, "A1"), "", "the disabled button inserts nothing");
}

fn right_click(h: &mut Harness, cell: &str) {
    let pos: Pos2 = {
        let app = h.state();
        let sh = app.session.active().unwrap().wb.active().unwrap();
        grid::Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll).cell_rect(sh, CellRef::parse(cell).unwrap()).center()
    };
    h.input_mut().events.push(Event::PointerMoved(pos));
    crate::support::frames(h, 1);
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        crate::support::frames(h, 1);
    }
    crate::support::frames(h, 3);
}

#[test]
fn the_cell_menu_explains_the_active_cells_formula() {
    let fake = FakeAssist::new();
    let mut s = session(&fake);
    s.execute("cell.set", json!({"cell": "A1", "input": "4"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=A1*2"})).unwrap();
    s.execute("selection.set", json!({"range": "B1"})).unwrap();
    let mut h = crate::support::harness(s, 3);
    right_click(&mut h, "B1");
    assert!(h.query_by_label("AI: Ask About Selection").is_some());
    h.get_by_label("AI: Explain Formula").click();
    wait_for(&mut h, "Fake answer (explain).");
    assert_eq!(h.state().grid.pane.as_deref(), Some("assist"));
    assert_eq!(fake.bodies()[0]["text"], "Sheet: Sheet1\nCell: B1\nFormula: =A1*2\nValue: 8\n");
}

#[test]
fn clean_up_text_previews_then_applies_the_chosen_cells() {
    let fake = FakeAssist::new();
    let mut s = session(&fake);
    s.execute("cell.set", json!({"cell": "A1", "input": "teh dose"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "side efects"})).unwrap();
    s.execute("selection.set", json!({"range": "A1:A2"})).unwrap();
    let mut h = crate::support::harness(s, 3);
    open_pane(&mut h, Mode::Clean);
    h.get_by_label("Suggest changes").click();
    wait_for(&mut h, "A2: side efects → side efects (improved)");
    assert_eq!(shown(&h, "A1"), "teh dose", "nothing changes before applying");
    // Untick A1: only A2 is applied.
    h.get_by_label_contains("A1: teh dose →").click();
    crate::support::frames(&mut h, 2);
    let undo = h.state().session.active().unwrap().undo.len();
    h.get_by_label("Apply selected changes").click();
    crate::support::frames(&mut h, 3);
    assert_eq!((shown(&h, "A1"), shown(&h, "A2")), ("teh dose".into(), "side efects (improved)".into()));
    assert_eq!(h.state().session.active().unwrap().undo.len(), undo + 1);
}

#[test]
fn without_a_key_the_pane_says_where_to_add_one() {
    let fake = FakeAssist::new();
    fake.set_keys(false, false);
    let mut s = session(&fake);
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    let mut h = crate::support::harness(s, 3);
    open_pane(&mut h, Mode::Summarize);
    wait_for(&mut h, "No key is saved for this provider.");
    h.get_by_label("Summarize").click();
    wait_for(&mut h, "No AI key is saved for your account.");
    assert!(h.query_all_by_label("Open your account page").count() >= 1);
    assert!(h.query_by_label("Retry").is_some());
}

/// A session whose AI assistant uses `plan` for ChatGPT.
fn plan_session(fake: &FakeAssist, plan: &FakePlan) -> turaexcel_engine::Session {
    let mut s = session(fake);
    s.assist.plan.set_plan(Some(Arc::new(plan.clone())));
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    s
}

#[test]
fn continue_with_chatgpt_signs_in_once_shows_the_plan_message_and_disconnects() {
    let fake = FakeAssist::new();
    let plan = FakePlan::new();
    let mut h = crate::support::harness(plan_session(&fake, &plan), 3);
    open_pane(&mut h, Mode::Summarize);
    wait_for(&mut h, "Use your ChatGPT plan");
    // The provider picker offers one's own plan first, picked by default.
    let status = h.state_mut().session.execute("assist.status", json!({})).unwrap();
    assert_eq!(status["provider"], "chatgpt");
    assert_eq!(status["server"]["providers"][0]["label"], "ChatGPT (your ChatGPT plan)");
    assert!(h.query_by_label("Summarize").is_none(), "no requests before signing in");
    h.get_by_label("Continue with ChatGPT").click();
    wait_for(&mut h, "You're using your ChatGPT plan");
    h.get_by_label("Got it").click();
    crate::support::frames(&mut h, 3);
    assert!(h.state().session.prefs.assist_welcome_seen);
    assert!(h.query_by_label("You're using your ChatGPT plan").is_none(), "shown once");
    assert!(h.query_by_label_contains("Connected to ChatGPT as writer@example.com").is_some());
    assert!(h.query_by_label("Using ChatGPT plan").is_some());
    assert!(h.query_by_label("Manage usage").is_some());
    h.get_by_label("Summarize").click();
    wait_for(&mut h, "reply: Summarize this data.");
    assert_eq!(plan.requests().len(), 1);
    assert_eq!(fake.bodies_to("/v1/assist/prepare").len(), 1);
    h.get_by_label("Disconnect").click();
    wait_for(&mut h, "Use your ChatGPT plan");
    assert_eq!(plan.counts(), (1, 1));
}

/// A ChatGPT sign-in whose browser never comes back: it waits until cancelled.
struct BrowserNeverAnswers;

impl turaexcel_account::chatgpt::Plan for BrowserNeverAnswers {
    fn account(&self) -> Option<turaexcel_account::chatgpt::Account> {
        None
    }
    fn sign_in(&self, _: turaexcel_account::chatgpt::SignInKind, cancel: &AtomicBool) -> Result<turaexcel_account::chatgpt::Account, PlanErr> {
        for _ in 0..2000 {
            if cancel.load(Ordering::Relaxed) {
                return Err(PlanErr::Cancelled);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Err(PlanErr::TimedOut)
    }
    fn sign_out(&self) -> Result<turaexcel_account::chatgpt::SignedOut, PlanErr> {
        Ok(turaexcel_account::chatgpt::SignedOut { revoked: true })
    }
    fn models(&self) -> Result<Vec<turaexcel_account::chatgpt::Model>, PlanErr> {
        Err(PlanErr::NotSignedIn)
    }
    fn respond(
        &self,
        _: &turaexcel_account::chatgpt::ResponseRequest,
        _: &AtomicBool,
        _: &mut dyn FnMut(&str),
    ) -> Result<turaexcel_account::chatgpt::Answer, PlanErr> {
        Err(PlanErr::NotSignedIn)
    }
}

#[test]
fn the_sign_in_button_waits_for_the_browser_and_can_be_cancelled() {
    let fake = FakeAssist::new();
    let mut s = session(&fake);
    s.assist.plan.set_plan(Some(Arc::new(BrowserNeverAnswers)));
    let mut h = crate::support::harness(s, 3);
    open_pane(&mut h, Mode::Summarize);
    wait_for(&mut h, "Use your ChatGPT plan");
    assert!(!h.get_by_label("Continue with ChatGPT").accesskit_node().is_disabled());
    let before: Vec<_> = h.query_all_by_label("Cancel").map(|n| n.accesskit_node().id()).collect();
    h.get_by_label("Continue with ChatGPT").click();
    wait_for(&mut h, "Waiting for the browser…");
    assert!(h.get_by_label("Continue with ChatGPT").accesskit_node().is_disabled(), "one sign-in at a time");
    // The pane's Cancel (the formula bar has its own).
    h.get_all_by_label("Cancel").find(|n| !before.contains(&n.accesskit_node().id())).unwrap().click();
    wait_for(&mut h, "Sign-in was cancelled.");
    assert!(!h.get_by_label("Continue with ChatGPT").accesskit_node().is_disabled());
    assert!(h.query_by_label("Waiting for the browser…").is_none());
}

#[test]
fn the_usage_limit_makes_manage_usage_the_main_action() {
    let fake = FakeAssist::new();
    let plan = FakePlan::new().signed_in();
    plan.set_fail(Some(PlanErr::UsageLimit));
    let mut s = plan_session(&fake, &plan);
    s.prefs.assist_welcome_seen = true;
    let mut h = crate::support::harness(s, 3);
    open_pane(&mut h, Mode::Summarize);
    wait_for(&mut h, "Using ChatGPT plan");
    h.get_by_label("Summarize").click();
    wait_for(&mut h, "Usage limit reached. Review your ChatGPT plan");
    assert!(h.query_by_label("ChatGPT: Usage limit reached").is_some());
    let buttons: Vec<_> = h.query_all_by_label("Manage usage").collect();
    assert!(!buttons.is_empty());
    h.get_all_by_label("Manage usage").last().unwrap().click();
    crate::support::frames(&mut h, 2);
    assert!(h.query_by_label("Retry").is_none(), "no retry loop on a usage limit");
}

#[test]
fn an_administrator_who_turned_it_off_is_named() {
    let fake = FakeAssist::new();
    fake.set_enabled(false);
    let mut h = crate::support::harness(session(&fake), 3);
    open_pane(&mut h, Mode::Ask);
    wait_for(&mut h, "The AI assistant is turned off by your administrator.");
}

#[test]
fn withdrawing_consent_brings_back_the_notice() {
    let fake = FakeAssist::new();
    let mut h = crate::support::harness(session(&fake), 3);
    open_pane(&mut h, Mode::Ask);
    wait_for(&mut h, "Withdraw consent");
    h.get_by_label("Withdraw consent").click();
    wait_for(&mut h, "I agree");
    assert!(!fake.consented());
}

#[test]
fn where_chatgpt_sign_in_cant_run_the_button_is_off_and_says_why() {
    // No ChatGPT sign-in in this build (as in the browser version): API keys still work.
    let fake = FakeAssist::new();
    let mut h = crate::support::harness(session(&fake), 3);
    open_pane(&mut h, Mode::Ask);
    wait_for(&mut h, "Signing in with ChatGPT works only in the TuraExcel desktop app");
    assert!(h.get_by_label("Continue with ChatGPT").accesskit_node().is_disabled());
    assert!(h.query_by_label("Send").is_some(), "the API-key provider is still offered");
}
