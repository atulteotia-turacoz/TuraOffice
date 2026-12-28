//! Formulas › AI Assistant: the pane writes a formula (after the first-use data notice) and inserts
//! it as one undo step, explains a formula from the cell menu, previews and applies cleaned-up
//! text, and says what to do when no key is saved. The server is the in-memory `FakeAssist`.

use std::sync::Arc;

use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;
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
    crate::support::frames(h, 3);
}

fn type_text(h: &mut Harness, text: &str) {
    h.input_mut().events.push(Event::Text(text.to_string()));
    crate::support::frames(h, 2);
}

#[test]
fn a_formula_is_written_after_the_data_notice_and_inserted_as_one_undo_step() {
    let fake = FakeAssist::new();
    fake.reply_with("=SUM(A1:A3)\nAdds the three numbers.");
    let mut s = session(&fake);
    for (c, v) in [("A1", "1"), ("A2", "2"), ("A3", "3")] {
        s.execute("cell.set", json!({"cell": c, "input": v})).unwrap();
    }
    s.execute("selection.set", json!({"range": "A4"})).unwrap();
    let mut h = crate::support::harness(s, 3);
    open_pane(&mut h, Mode::Formula);
    assert!(h.query_by_label_contains("The formula goes in A4.").is_some());
    h.get_by_label("Describe the formula you need:").click();
    crate::support::frames(&mut h, 2);
    type_text(&mut h, "total of column A");
    h.get_by_label("Write formula").click();
    crate::support::frames(&mut h, 2);
    // The first request waits for the notice; nothing is sent yet.
    assert!(h.query_by_label_contains("medical or patient information").is_some());
    assert!(fake.bodies().is_empty());
    h.get_by_label("I understand, send").click();
    wait_for(&mut h, "Adds the three numbers.");
    assert!(h.state().session.prefs.assist_notice_accepted);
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
    let mut s = session(&fake);
    s.prefs.assist_notice_accepted = true;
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
    s.prefs.assist_notice_accepted = true;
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
    s.prefs.assist_notice_accepted = true;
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
    s.prefs.assist_notice_accepted = true;
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    let mut h = crate::support::harness(s, 3);
    open_pane(&mut h, Mode::Summarize);
    wait_for(&mut h, "No key is saved for this provider.");
    h.get_by_label("Summarize").click();
    wait_for(&mut h, "No AI key is saved for your account.");
    assert!(h.query_all_by_label("Open your account page").count() >= 1);
    assert!(h.query_by_label("Retry").is_some());
}
