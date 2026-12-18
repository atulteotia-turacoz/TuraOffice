//! The effect gallery played: every entrance, exit and emphasis does something visible midway and
//! ends where PowerPoint leaves the shape.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use turappt_model::anim::ANIMATIONS;
use turappt_model::{AnimClass, AnimStart, Animation, Shape, ShapeId, Slide, Xfrm};

use crate::{AnimState, Mask, MaskKind, Timeline};

const W: f64 = 960.0;
const H: f64 = 540.0;

fn slide(a: Animation) -> Slide {
    let shape = Shape { id: ShapeId(1), name: "S".into(), xfrm: Some(Xfrm::new(300.0, 200.0, 200.0, 100.0)), ..Default::default() };
    Slide { shapes: vec![shape], animations: vec![a], ..Default::default() }
}

fn state(effect: &str, class: AnimClass, option: &str, t: f64) -> AnimState {
    let a = Animation {
        shape: ShapeId(1),
        class,
        effect: effect.into(),
        option: option.into(),
        start: AnimStart::OnClick,
        duration_ms: 1000,
        ..Default::default()
    };
    Timeline::new(&slide(a), W, H).state(ShapeId(1), None, 0, t)
}

/// Does the state differ from the shape at rest in a way the audience sees?
fn visible_change(s: &AnimState) -> bool {
    !s.visible
        || (s.opacity - 1.0).abs() > 1e-3
        || s.offset_x.abs() > 1e-3
        || s.offset_y.abs() > 1e-3
        || (s.scale_x - 1.0).abs() > 1e-3
        || (s.scale_y - 1.0).abs() > 1e-3
        || s.rotate.abs() > 1e-3
        || s.clip.is_some()
        || s.mask.is_some()
        || s.tint.is_some()
        || s.text_desaturation > 0.0
}

#[test]
fn every_effect_and_option_changes_the_shape_midway() {
    for (id, _, class, _, _, opts) in ANIMATIONS {
        if matches!(class, AnimClass::Media | AnimClass::Path) || matches!(*id, "appear" | "disappear") {
            continue;
        }
        let opts: Vec<&str> = if opts.is_empty() { vec![""] } else { opts.to_vec() };
        for o in opts {
            for t in [0.3, 0.6] {
                let s = state(id, *class, o, t);
                assert!(visible_change(&s), "{id} {o} at {t}: {s:?}");
            }
        }
    }
}

#[test]
fn entrances_end_at_rest_and_exits_end_hidden() {
    for (id, _, class, _, _, opts) in ANIMATIONS.iter().filter(|a| matches!(a.2, AnimClass::Entrance | AnimClass::Exit)) {
        for o in opts.iter().copied().chain([""]) {
            let a = Animation { shape: ShapeId(1), class: *class, effect: id.to_string(), option: o.into(), duration_ms: 1000, ..Default::default() };
            let tl = Timeline::new(&slide(a), W, H);
            let end = tl.state(ShapeId(1), None, 1, 0.0);
            match class {
                AnimClass::Entrance => assert!(end.is_identity(), "{id} {o} ends at rest: {end:?}"),
                _ => assert!(!end.visible, "{id} {o} ends hidden"),
            }
            // As it starts, an entrance's shape isn't yet where it rests; an exit's still is.
            let start = tl.state(ShapeId(1), None, 0, 0.0);
            if *class == AnimClass::Exit {
                let whole = start.visible && (start.opacity - 1.0).abs() < 1e-9 && start.offset_x.abs() < 1e-9 && start.offset_y.abs() < 1e-9;
                assert!(whole && start.mask.is_none(), "{id} {o} at the start: {start:?}");
            } else {
                assert!(!start.is_identity(), "{id} {o} at the start: {start:?}");
            }
        }
    }
}

#[test]
fn reveal_effects_use_their_shapes() {
    let mask = |effect: &str, class, o: &str| state(effect, class, o, 0.5).mask.map(|m| m.kind);
    assert_eq!(mask("wedge", AnimClass::Entrance, ""), Some(MaskKind::Wedge));
    assert_eq!(mask("plus", AnimClass::Entrance, "out"), Some(MaskKind::Plus { inward: false }));
    assert_eq!(mask("plus", AnimClass::Entrance, "in"), Some(MaskKind::Plus { inward: true }));
    assert_eq!(mask("circle", AnimClass::Entrance, "out"), Some(MaskKind::Circle { inward: false }));
    assert_eq!(mask("shape", AnimClass::Entrance, "diamondIn"), Some(MaskKind::Diamond { inward: true }));
    assert_eq!(mask("wheel", AnimClass::Entrance, "4"), Some(MaskKind::Wheel { spokes: 4 }));
    assert_eq!(mask("blindsOut", AnimClass::Exit, "vert"), Some(MaskKind::Blinds { horizontal: false }));
    assert_eq!(mask("dissolveOut", AnimClass::Exit, ""), Some(MaskKind::Dissolve));
    assert_eq!(mask("split", AnimClass::Entrance, "horzIn"), Some(MaskKind::Split { horizontal: true, inward: true }));
    // An exit plays its reveal backwards: less shows as it goes on.
    let shown = |t| state("wedgeOut", AnimClass::Exit, "", t).mask.map(|m: Mask| m.progress).unwrap_or(0.0);
    assert!(shown(0.2) > shown(0.8));
}

#[test]
fn credits_rise_from_below_the_slide_and_leave_over_its_top() {
    let enter = state("credits", AnimClass::Entrance, "", 0.01);
    assert!(enter.offset_y > H - 200.0 - 10.0, "starts below the bottom edge: {enter:?}");
    let leave = state("creditsOut", AnimClass::Exit, "", 0.99);
    assert!(leave.offset_y < -(200.0 + 100.0) + 10.0, "ends above the top edge: {leave:?}");
}

#[test]
fn amounts_and_colours_drive_the_emphasis() {
    let a = Animation {
        shape: ShapeId(1),
        class: AnimClass::Emphasis,
        effect: "spin".into(),
        amount: Some(90.0),
        duration_ms: 1000,
        ..Default::default()
    };
    let tl = Timeline::new(&slide(a), W, H);
    assert!((tl.state(ShapeId(1), None, 1, 0.0).rotate - 90.0).abs() < 1e-6, "a quarter spin stays turned a quarter");
    // Blink hides the shape while it plays and shows it again after.
    assert!(!state("blink", AnimClass::Emphasis, "", 0.5).visible);
    let a = Animation { shape: ShapeId(1), class: AnimClass::Emphasis, effect: "blink".into(), duration_ms: 1000, ..Default::default() };
    assert!(Timeline::new(&slide(a), W, H).state(ShapeId(1), None, 1, 0.0).visible);
    // Contrasting Colour turns the hue half way round.
    let c = crate::effects::turn_hue(turappt_model::Rgba::rgb(255, 0, 0), 180.0);
    assert_eq!((c.r, c.g, c.b), (0, 255, 255));
}
