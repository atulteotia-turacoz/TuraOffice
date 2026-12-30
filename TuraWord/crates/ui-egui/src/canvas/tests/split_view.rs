//! View › Split: two panes of the document in one window.

use egui::{Event, Modifiers, PointerButton};

use super::window_rig::*;
use super::*;

/// View › Split shows the document in two panes, one above the other: each scrolls on its own, typing lands once,
/// a click in the other pane makes it the active one, and the command again (Remove Split) or a double click on the
/// bar between them goes back to one pane.
#[test]
fn split_shows_two_panes_that_scroll_on_their_own() {
    let mut h = window(&long_text());
    let one = h.state().canvas.shown.rect;
    h.state_mut().run("view.split", json!({})).unwrap();
    steps(&mut h, 4);
    assert!(h.state().canvas.split.is_some(), "the window shows two panes");
    let bottom = h.state().canvas.shown.rect;
    assert!(bottom.height() < one.height() * 0.7 && bottom.min.y > one.min.y + 50.0, "the active pane is the bottom half: {bottom:?} of {one:?}");
    // The top pane scrolls; the bottom one stays.
    let top_at = egui::pos2(bottom.center().x, one.min.y + 60.0);
    let (top_before, bottom_before) = (h.state().canvas.split.as_ref().unwrap().other.offset.1, h.state().canvas.view.offset.1);
    for _ in 0..4 {
        wheel(&h, top_at, -120.0, Modifiers::default());
        steps(&mut h, 2);
    }
    steps(&mut h, 20);
    let (top_after, bottom_after) = (h.state().canvas.split.as_ref().unwrap().other.offset.1, h.state().canvas.view.offset.1);
    assert!(top_after > top_before + 50.0, "the top pane scrolled: {top_before} → {top_after}");
    assert!((bottom_after - bottom_before).abs() < 1.0, "the bottom pane stayed: {bottom_before} → {bottom_after}");
    // Typing goes into the document once.
    h.event(Event::Text("Zq".into()));
    steps(&mut h, 3);
    assert_eq!(h.state().session.doc.plain_text(turaword_doc::StoryRef::Body).matches("Zq").count(), 1);
    // A click in the top pane makes it the active one.
    click(&mut h, top_at, PointerButton::Primary);
    steps(&mut h, 4);
    assert!(h.state().canvas.split.as_ref().unwrap().top_active, "the top pane is active");
    assert!(h.state().canvas.shown.rect.max.y < bottom.min.y, "the window's page readouts follow the active pane");
    // Remove Split.
    h.state_mut().run("view.split", json!({})).unwrap();
    steps(&mut h, 3);
    assert!(h.state().canvas.split.is_none());
    assert!((h.state().canvas.shown.rect.height() - one.height()).abs() < 2.0, "one pane fills the area again");
    // The bar: a double click removes the split.
    h.state_mut().run("view.split", json!({"value": true})).unwrap();
    steps(&mut h, 3);
    let bar = h.state().canvas.split.as_ref().map(|s| s.bar.center()).unwrap();
    h.event(Event::PointerMoved(bar));
    h.app_frame();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos: bar, button: PointerButton::Primary, pressed, modifiers: Modifiers::default() });
            h.app_frame();
        }
    }
    steps(&mut h, 3);
    assert!(h.state().canvas.split.is_none(), "a double click on the bar removed the split");
}

/// Dragging the bar sizes the panes; dragged to the window's edge, the split goes, as in Word.
#[test]
fn dragging_the_split_bar_sizes_the_panes() {
    let mut h = window(&long_text());
    h.state_mut().run("view.split", json!({"value": true})).unwrap();
    steps(&mut h, 4);
    let bar_at = |h: &H| h.state().canvas.split.as_ref().map(|s| s.bar.center()).unwrap();
    let bar = bar_at(&h);
    let drag = |h: &mut H, bar: egui::Pos2, to: egui::Pos2| {
        h.event(Event::PointerMoved(bar));
        h.event(Event::PointerButton { pos: bar, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::default() });
        h.app_frame();
        for i in 1..=6 {
            h.event(Event::PointerMoved(bar + (to - bar) * (i as f32 / 6.0)));
            h.app_frame();
        }
        h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::default() });
        steps(h, 3);
    };
    drag(&mut h, bar, bar + egui::vec2(0.0, 150.0));
    let fraction = h.state().canvas.split.as_ref().map(|s| s.fraction).unwrap();
    assert!(fraction > 0.6, "the top pane grew: {fraction}");
    let pane = h.state().canvas.shown.rect;
    let bar = bar_at(&h);
    drag(&mut h, bar, egui::pos2(bar.x, pane.max.y - 2.0));
    assert!(h.state().canvas.split.is_none(), "dragged to the edge, the split went");
}
