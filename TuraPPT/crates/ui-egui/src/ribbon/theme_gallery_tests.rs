//! Design › Themes: the gallery shows the current slide's theme, offers the deck's own theme
//! first, and applies a theme to all or to the selected slides.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use turappt_engine::Session;

use crate::{Services, SlideApp};

fn design_tab(s: Session) -> Harness<'static, SlideApp> {
    let mut h = crate::test_harness::harness_with(s, Services::default(), Harness::builder().with_size(egui::vec2(1600.0, 900.0)), |_| {});
    h.state_mut().ui.tab = "Design".into();
    h.run_steps(4);
    h
}

fn chosen(h: &Harness<'_, SlideApp>, label: &str) -> bool {
    h.query_all_by_role_and_label(Role::RadioButton, label).any(|n| n.accesskit_node().toggled() == Some(Toggled::True))
}

fn master_theme_of(h: &Harness<'_, SlideApp>, slide: usize) -> String {
    let doc = &h.state().session.active().unwrap().doc;
    doc.masters.iter().find(|m| m.layout(doc.slides[slide].layout).is_some()).unwrap().theme.name.clone()
}

/// Right-click › Apply to Selected Slides themes only the current slide; the gallery then shows
/// the theme of the slide shown, not the deck's first master.
#[test]
fn a_theme_applies_to_the_selected_slide_from_its_context_menu() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "titleAndContent", "title": "Second"})).unwrap();
    s.execute("slide.go", &json!({"index": 1})).unwrap();
    let mut h = design_tab(s);
    let tile = h.query_all_by_role_and_label(Role::RadioButton, "Ember").next().unwrap().rect().center();
    h.hover_at(tile);
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: tile, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: tile, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
    h.run_steps(3);
    h.get_by_label("Apply to Selected Slides").click();
    h.run_steps(4);
    assert_eq!(master_theme_of(&h, 1), "Ember");
    assert_ne!(master_theme_of(&h, 0), "Ember", "the other slide keeps its theme");
    assert!(chosen(&h, "Ember"), "the gallery shows the current slide's theme");
    h.state_mut().run("slide.go", json!({"index": 0})).unwrap();
    h.run_steps(3);
    assert!(!chosen(&h, "Ember"), "slide 1 is on another theme");
}

/// A deck whose theme is not one of the built-in ones shows it first as This Presentation,
/// chosen.
#[test]
fn the_decks_own_theme_leads_the_gallery() {
    let mut s = Session::with_new();
    s.edit(|doc, _| {
        std::sync::Arc::make_mut(&mut doc.masters[0]).theme.name = "Company".into();
        Ok(())
    })
    .unwrap();
    let h = design_tab(s);
    assert!(chosen(&h, "This Presentation: Company"));
}
