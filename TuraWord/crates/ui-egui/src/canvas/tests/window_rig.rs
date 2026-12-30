//! A window for the review's page-view tests (#review: status bar, View › Split, right-click menus): the whole
//! app at 1440 × 900, frames 1/60 s apart, with clicks and wheel turns as a hand makes them. All text is made up.

use egui::{Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, TouchPhase, Vec2};

use super::*;
pub(super) use crate::table_resize::tests::{H, steps};

/// A window of `text` (paragraphs split at `\r`), 1440 × 900, frames 1/60 s apart (double-clicks count).
pub(super) fn window(text: &str) -> H {
    let mut a = WordApp::new(turaword_engine::Session::new(turaword_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": text})).unwrap();
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    a.run("caret.docStart", json!({})).unwrap();
    let mut h = crate::test_harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut WordApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        a,
    );
    steps(&mut h, 6);
    h
}

pub(super) fn long_text() -> String {
    (0..120).map(|i| format!("Paragraph {i} about lanterns and kites")).collect::<Vec<_>>().join("\r")
}

pub(super) fn wheel(h: &H, at: egui::Pos2, dy: f32, modifiers: Modifiers) {
    h.event(Event::PointerMoved(at));
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: Vec2::new(0.0, dy),
        phase: TouchPhase::Move,
        modifiers,
        source: MouseWheelSource::Wheel,
    });
}

/// A click as a hand makes it: the pointer gets there, the button goes down in one frame and up in the next.
pub(super) fn click(h: &mut H, at: egui::Pos2, button: PointerButton) {
    h.event(Event::PointerMoved(at));
    h.app_frame();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::default() });
        h.app_frame();
    }
}

pub(super) fn menu_role(role: egui::accesskit::Role) -> bool {
    use egui::accesskit::Role;
    matches!(role, Role::MenuItem | Role::MenuItemRadio | Role::MenuItemCheckBox)
}
