//! Typing into a locked cell of a protected sheet warns before an editor opens, and the warning
//! leaves Undo, Save and typing in unlocked cells working (#2945).

use egui::{Event, Key, Modifiers};
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::core::{CellRef, Value};
use turaexcel_ui_egui::SheetApp;

type Harness = egui_kittest::Harness<'static, SheetApp>;

const PROTECTED: &str = "The cell or chart you're trying to change is on a protected sheet.";

/// A protected sheet whose C2 is unlocked and holds "keep"; A1 is locked and active.
fn harness() -> Harness {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("cell.set", json!({"cell": "C2", "input": "keep"})).unwrap();
    s.execute("home.formatCells", json!({"range": "C2", "style": {"protection": {"locked": false}}})).unwrap();
    s.execute("review.protectSheet", json!({})).unwrap();
    s.execute("selection.set", json!({"cell": "A1"})).unwrap();
    crate::support::harness(s, 4)
}

fn key(h: &mut Harness, k: Key) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

/// Types text the way a keyboard does (into whatever has focus).
fn type_text(h: &mut Harness, text: &str) {
    h.input_mut().events.push(Event::Text(text.into()));
    h.run_steps(2);
}

fn value(h: &Harness, a1: &str) -> Value {
    let at = CellRef::parse(a1).unwrap();
    h.state().session.active().and_then(|d| d.wb.sheet(0)).map(|sh| sh.value(at)).unwrap_or_default()
}

#[test]
fn typing_in_a_locked_cell_warns_without_a_stuck_draft() {
    let mut h = harness();
    let undo = h.state().session.active().unwrap().undo.len();

    type_text(&mut h, "locked");

    assert!(h.state().editor.is_none(), "no editor opened on the locked cell");
    let shown = h.state().message.as_ref().map(|(_, m)| m.clone()).unwrap_or_default();
    assert!(shown.starts_with(PROTECTED) && shown.contains("Unprotect Sheet"), "{shown:?}");
    assert_eq!(h.state().session.active().unwrap().undo.len(), undo, "the refused edit added no undo step");
    assert_eq!(value(&h, "A1"), Value::Empty);
    // No draft exists, so Save is not blocked while the warning is up.
    assert!(h.state_mut().run("file.saveBytes", json!({"format": "xlsx"})).is_ok());

    // Enter dismisses the warning and the keyboard goes back to the grid.
    key(&mut h, Key::Enter);
    assert!(h.state().message.is_none(), "Enter dismisses the warning");

    // An unlocked cell on the same sheet still edits, undoes and saves.
    h.state_mut().run("selection.set", json!({"cell": "C2"})).unwrap();
    h.run_steps(1);
    type_text(&mut h, "typed");
    assert_eq!(h.state().editor.as_ref().map(|e| e.text.as_str()), Some("typed"));
    key(&mut h, Key::Enter);
    assert_eq!(value(&h, "C2"), Value::text("typed"));
    assert!(h.state_mut().run("edit.undo", json!({})).is_ok());
    assert_eq!(value(&h, "C2"), Value::text("keep"), "Undo of the unlocked cell's edit still works");
    assert!(h.state_mut().run("file.saveBytes", json!({"format": "xlsx"})).is_ok());
}

#[test]
fn typing_after_protecting_from_the_dialog_warns_how_to_unprotect() {
    // The report's steps: Review › Protect Sheet › OK, type 99 in A1, Enter. The entry was
    // dropped with no message; Excel says the sheet is protected and how to change it.
    let mut h = crate::support::blank_harness(4);
    h.state_mut().open_dialog("protectSheet", json!({}));
    h.run_steps(3);
    use egui_kittest::kittest::Queryable as _;
    h.get_by_label("   OK   ").click();
    h.run_steps(3);
    assert!(h.state().active_sheet_protected());
    // Typed in one burst, as quick typing (or a test tool) delivers it: the Enter right after
    // the digits must not close the warning before it is seen.
    h.input_mut().events.push(Event::Text("99".into()));
    h.input_mut().events.push(Event::Key {
        key: Key::Enter,
        physical_key: Some(Key::Enter),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(1);
    h.input_mut().events.push(Event::Key {
        key: Key::Enter,
        physical_key: Some(Key::Enter),
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(1);
    assert!(h.state().editor.is_none(), "no edit starts on the locked cell");
    let shown = h.state().message.as_ref().map(|(_, m)| m.clone()).unwrap_or_default();
    assert!(shown.starts_with(PROTECTED), "the protected-sheet warning shows: {shown:?}");
    assert!(shown.contains("Unprotect Sheet") && shown.contains("password"), "it says how to make the change: {shown:?}");
    // A deliberate Enter afterwards closes it.
    key(&mut h, Key::Enter);
    assert!(h.state().message.is_none());
}
