//! Dialogs can be dragged by their title bar, like Excel's, and stay where they are dropped.

use egui::{Event, Modifiers, PointerButton, vec2};
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_ui_egui::SheetApp;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = crate::common::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        crate::common::app(session),
    );
    h.run_steps(6);
    h
}

/// Returns the remembered egui area rect for a named dialog.
fn dialog_rect(h: &Harness, name: &str) -> egui::Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with(name))).unwrap()
}

fn button(h: &mut Harness, pos: egui::Pos2, pressed: bool) {
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn drag_title_bar(h: &mut Harness, name: &str, by: egui::Vec2) {
    let start = dialog_rect(h, name).center_top() + vec2(0.0, 10.0);
    h.input_mut().events.push(Event::PointerMoved(start));
    h.run_steps(2);
    button(h, start, true);
    for step in 1..=4 {
        h.input_mut().events.push(Event::PointerMoved(start + by * (step as f32 / 4.0)));
        h.run_steps(1);
    }
    button(h, start + by, false);
}

#[test]
fn dragging_the_find_and_replace_title_bar_moves_the_dialog_and_it_stays_there() {
    let mut h = harness();
    h.state_mut().open_dialog("find", json!({}));
    h.run_steps(6);
    let before = dialog_rect(&h, "find");
    drag_title_bar(&mut h, "find", vec2(120.0, 80.0));
    h.run_steps(10);
    let after = dialog_rect(&h, "find");
    assert_eq!(after.min - before.min, vec2(120.0, 80.0), "dialog went from {before:?} to {after:?}");
    assert!(h.state().dialog.is_some(), "the drag does not close the dialog");
}

#[test]
fn go_to_format_cells_and_sort_can_be_dragged_too() {
    for name in ["goTo", "formatCells", "sort"] {
        let mut h = harness();
        h.state_mut().open_dialog(name, json!({}));
        h.run_steps(6);
        let before = dialog_rect(&h, name);
        drag_title_bar(&mut h, name, vec2(-100.0, 60.0));
        h.run_steps(10);
        let after = dialog_rect(&h, name);
        assert_eq!(after.min - before.min, vec2(-100.0, 60.0), "{name} went from {before:?} to {after:?}");
    }
}

#[test]
fn a_dialog_taller_than_a_small_window_stays_inside_it_and_scrolls() {
    // BUG-07: on a 1456 × 819 screen the Forecast Sheet dialog's title bar was above the window.
    for size in [vec2(1456.0, 819.0), vec2(900.0, 420.0)] {
        let mut h = crate::common::harness_with(crate::common::builder().with_size(size), crate::common::app(crate::support::blank_session()), 4);
        h.state_mut().open_dialog("forecastSheet", json!({}));
        h.run_steps(6);
        let r = dialog_rect(&h, "forecastSheet");
        let screen = h.ctx.content_rect();
        assert!(screen.contains_rect(r), "{size:?}: the dialog {r:?} must fit in the window {screen:?}");
        // The OK button can still be reached.
        use egui_kittest::kittest::Queryable as _;
        assert!(h.query_by_label("   OK   ").is_some());
    }
}

#[test]
fn a_modal_dialog_keeps_the_ribbon_behind_it_from_acting() {
    // With the Chart Title dialog open, ribbon buttons behind it still acted.
    use egui_kittest::kittest::Queryable as _;
    let mut h = harness();
    h.state_mut().open_dialog("goTo", json!({}));
    h.run_steps(3);
    assert!(h.state().dialog.is_some());
    h.get_by_label("Conditional Formatting").click();
    h.run_steps(3);
    assert!(!egui::Popup::is_any_open(&h.ctx), "a ribbon menu behind a modal dialog must not open");
    assert!(h.state().dialog.is_some(), "the dialog stays open");
    // Find and Replace stays modeless, as in Excel.
    h.state_mut().dialog = None;
    h.state_mut().open_dialog("find", json!({}));
    h.run_steps(3);
    h.get_by_label("Conditional Formatting").click();
    h.run_steps(3);
    assert!(egui::Popup::is_any_open(&h.ctx), "the ribbon works beside Find and Replace");
}
