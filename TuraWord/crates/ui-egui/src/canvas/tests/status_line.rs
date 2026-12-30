//! The status bar the review asked for: the proofing status in words, and Ctrl+wheel zoom over the page.

use egui::{Modifiers, PointerButton};
use egui_kittest::kittest::Queryable;

use super::window_rig::*;
use super::*;

/// The status bar says whether the document has proofing errors, in words, and goes to the next one when clicked.
#[test]
fn the_status_bar_shows_the_proofing_status() {
    let mut h = window("Lanterns glow at dusk");
    h.state_mut().run("review.proofing", json!({"value": true})).unwrap();
    steps(&mut h, 3);
    assert!(h.query_all_by_label("No proofing errors").next().is_some(), "a clean document");
    h.state_mut().run("caret.docEnd", json!({})).unwrap();
    h.state_mut().run("text.insert", json!({"text": " qzxv lantren."})).unwrap();
    steps(&mut h, 3);
    let item = h.query_all_by_label("Proofing errors found").next().map(|n| n.rect().center()).expect("errors are reported");
    h.state_mut().run("caret.docStart", json!({})).unwrap();
    steps(&mut h, 2);
    click(&mut h, item, PointerButton::Primary);
    steps(&mut h, 3);
    assert!(!h.state().session.sel.is_collapsed(), "the click selected the next error");
    h.state_mut().run("review.proofing", json!({"value": false})).unwrap();
    steps(&mut h, 3);
    assert!(h.query_all_by_label_contains("proofing errors").next().is_none() && h.query_all_by_label("Proofing errors found").next().is_none());
}

/// Ctrl+mouse wheel over the page zooms, as in Word; the plain wheel scrolls.
#[test]
fn ctrl_wheel_zooms_the_page() {
    let mut h = window(&long_text());
    let at = h.state().canvas.shown.rect.center();
    let before = h.state().session.view.zoom;
    let ctrl = if cfg!(target_os = "macos") { Modifiers::MAC_CMD } else { Modifiers::CTRL };
    wheel(&h, at, 120.0, Modifiers { command: true, ..ctrl });
    steps(&mut h, 30);
    let after = h.state().session.view.zoom;
    assert!(after > before, "Ctrl+wheel up zoomed in: {before} → {after}");
    wheel(&h, at, -240.0, Modifiers { command: true, ..ctrl });
    steps(&mut h, 30);
    assert!(h.state().session.view.zoom < after, "Ctrl+wheel down zoomed out");
}
