//! The Animations and Transitions galleries: picking an effect, what they show as chosen, and
//! the preview that plays when one is applied (AutoPreview).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use turappt_engine::Session;

use crate::{Services, SlideApp};

/// A blank slide with two rectangles, the first selected, on the given tab.
fn two_shapes(tab: &str) -> (Harness<'static, SlideApp>, [u64; 2]) {
    let mut s = Session::with_new();
    s.execute("slide.layout", &json!({"layout": "blank"})).unwrap();
    let a = s.execute("shape.insert", &json!({"preset": "rect", "rect": [80, 80, 200, 120]})).unwrap()["id"].as_u64().unwrap();
    let b = s.execute("shape.insert", &json!({"preset": "ellipse", "rect": [400, 200, 200, 120]})).unwrap()["id"].as_u64().unwrap();
    s.execute("edit.select", &json!({"ids": [a]})).unwrap();
    let mut h = crate::test_harness::harness_with(s, Services::default(), Harness::builder().with_size(egui::vec2(1600.0, 900.0)), |_| {});
    h.state_mut().ui.tab = tab.into();
    h.run_steps(4);
    (h, [a, b])
}

fn effects(h: &Harness<'_, SlideApp>) -> Vec<String> {
    h.state().session.active().unwrap().current_slide().unwrap().animations.iter().map(|a| a.effect.clone()).collect()
}

fn chosen(h: &Harness<'_, SlideApp>, label: &str) -> bool {
    h.query_all_by_role_and_label(Role::RadioButton, label).any(|n| n.accesskit_node().toggled() == Some(Toggled::True))
}

fn click_tile(h: &mut Harness<'static, SlideApp>, label: &str) {
    h.query_all_by_role_and_label(Role::RadioButton, label).next().unwrap_or_else(|| panic!("no {label} tile")).click();
    h.run_steps(3);
}

/// The gallery starts with None: chosen for an object without animation, and it takes an
/// object's animation away (there was no None tile, so an effect could only be removed from
/// the Animation Pane).
#[test]
fn the_animation_gallery_offers_none() {
    let (mut h, _) = two_shapes("Animations");
    assert!(chosen(&h, "None"), "an object without animation shows None");
    click_tile(&mut h, "Fade");
    assert_eq!(effects(&h), ["fade"]);
    assert!(chosen(&h, "Fade") && !chosen(&h, "None"));
    click_tile(&mut h, "None");
    assert!(effects(&h).is_empty(), "None takes the effect away");
    assert!(chosen(&h, "None"));
}

/// Applying an effect plays it on the canvas, unless AutoPreview is off; picking the chosen
/// effect again plays it again.
#[test]
fn applying_an_effect_previews_it() {
    let (mut h, _) = two_shapes("Animations");
    click_tile(&mut h, "Fly In");
    assert_eq!(effects(&h), ["fly"]);
    assert!(h.state().anim_preview_active(), "the applied effect plays");
    let (_, _, duration) = h.state().anim_preview_report().unwrap();
    assert!(duration > 0.0);
    h.state_mut().stop_anim_preview();
    h.run_steps(2);
    click_tile(&mut h, "Fly In");
    assert!(h.state().anim_preview_active(), "picking the chosen effect plays it again");
    h.state_mut().stop_anim_preview();
    h.state_mut().ui.auto_preview = false;
    h.run_steps(2);
    click_tile(&mut h, "Zoom");
    assert_eq!(effects(&h), ["zoom"]);
    assert!(!h.state().anim_preview_active(), "AutoPreview off: nothing plays");
}

/// With an object's second effect picked in the Animation Pane, the gallery and the Timing
/// fields work on that effect: it is shown as chosen and a new effect replaces only it (the
/// gallery replaced all of the object's effects and always showed the first).
#[test]
fn the_gallery_works_on_the_effect_picked_in_the_pane() {
    let (mut h, [a, _]) = two_shapes("Animations");
    h.state_mut().run("animation.add", json!({"effect": "fade", "ids": [a]})).unwrap();
    h.state_mut().run("animation.add", json!({"effect": "spin", "class": "emphasis", "ids": [a], "start": "afterPrevious"})).unwrap();
    h.run_steps(3);
    assert!(chosen(&h, "Fade"), "without a pick the first effect shows");
    let (uid, slide) = {
        let d = h.state().session.active().unwrap();
        (d.uid, d.selection.slide)
    };
    h.state_mut().anim_pane.pick(uid, slide, 1);
    h.run_steps(3);
    assert!(chosen(&h, "Spin") && !chosen(&h, "Fade"), "the picked effect shows as chosen");
    click_tile(&mut h, "Pulse");
    assert_eq!(effects(&h), ["fade", "pulse"], "only the picked effect changed");
    let anims = h.state().session.active().unwrap().current_slide().unwrap().animations.clone();
    assert_eq!(anims[1].start, turappt_model::AnimStart::AfterPrevious, "it keeps its timing");
}

/// Picking a transition plays it (AutoPreview), and the preview closes when it has played.
#[test]
fn picking_a_transition_previews_it() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({})).unwrap();
    let mut h =
        crate::test_harness::harness_with(s, Services::default(), Harness::builder().with_size(egui::vec2(1600.0, 900.0)).with_step_dt(0.25), |_| {});
    h.state_mut().ui.tab = "Transitions".into();
    h.run_steps(4);
    click_tile(&mut h, "Push");
    let kind = h.state().session.active().unwrap().current_slide().unwrap().transition.as_ref().map(|t| t.kind.clone());
    assert_eq!(kind.as_deref(), Some("push"));
    assert!(h.state().show.as_ref().is_some_and(|s| s.preview_only), "the transition plays");
    h.run_steps(16);
    assert!(h.state().show.is_none(), "the preview closed after the push");
}
