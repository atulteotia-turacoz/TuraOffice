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
        || s.text_color.is_some_and(|(_, a)| a > 0.0)
        || s.text_bold.is_some_and(|b| b > 0.0)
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

fn text_slide(text: &str, a: Animation) -> Slide {
    let mut s = slide(a);
    s.shapes[0].text = Some(turappt_model::TextBody::from_text(text));
    s
}

/// Drop falls in from a slide above, tilted, and lands level in place; its exit falls away.
#[test]
fn drop_falls_from_above_and_lands_level() {
    let start = state("drop", AnimClass::Entrance, "", 0.001);
    assert!(start.offset_y < -0.9 * H && (start.rotate + 45.0).abs() < 1e-9, "{start:?}");
    let end = state("drop", AnimClass::Entrance, "", 0.999);
    assert!(end.offset_y.abs() < 1.0 && end.rotate.abs() < 1.0, "{end:?}");
    let leaving = state("dropOut", AnimClass::Exit, "", 0.5);
    assert!(leaving.offset_y > 0.0 && leaving.rotate > 0.0, "{leaving:?}");
}

/// Zoom › Slide Center grows out of the middle of the slide; Object Center in place.
#[test]
fn zoom_slide_center_starts_at_the_slides_middle() {
    let s = state("zoom", AnimClass::Entrance, "slideCenter", 0.01);
    // The shape's centre is at (400, 250); the slide's at (480, 270).
    assert!(s.offset_x > 70.0 && s.offset_y > 15.0, "{s:?}");
    let o = state("zoom", AnimClass::Entrance, "objectCenter", 0.01);
    assert_eq!((o.offset_x, o.offset_y), (0.0, 0.0));
}

/// Font Color, Brush Color and Grow With Color recolour the letters of a shape with text, not
/// its fill; Bold Reveal makes them bold.
#[test]
fn text_emphasis_acts_on_the_letters() {
    for effect in ["fontColor", "brushColor", "growWithColor", "boldReveal"] {
        let a = Animation { shape: ShapeId(1), class: AnimClass::Emphasis, effect: effect.into(), duration_ms: 1000, ..Default::default() };
        let st = Timeline::new(&text_slide("Hello", a), W, H).state(ShapeId(1), None, 0, 0.5);
        assert!(st.tint.is_none(), "{effect} tints the fill: {st:?}");
        if effect == "boldReveal" {
            assert_eq!(st.text_bold, Some(1.0));
        } else {
            assert!(st.text_color.is_some_and(|(_, a)| a > 0.0), "{effect}: {st:?}");
        }
    }
}

/// By letter: each letter starts a tenth of the duration after the one before; the shape follows
/// the first letter in and the last letter out.
#[test]
fn text_by_letter_staggers_the_letters() {
    use turappt_model::anim::TextUnit;
    let a = Animation { shape: ShapeId(1), effect: "fade".into(), text_unit: TextUnit::Letter, duration_ms: 1000, ..Default::default() };
    let tl = Timeline::new(&text_slide("abcd e", a.clone()), W, H);
    // Five letters: 1 s, then four gaps of 0.1 s.
    assert!((tl.step_duration(0) - 1.4).abs() < 1e-9, "{}", tl.step_duration(0));
    let units = tl.unit_states(ShapeId(1), 0, 0.25, &[]);
    assert_eq!(units.len(), 5);
    assert!(units[0].state.visible && (units[0].state.opacity - 1.0).abs() < 1e-9, "the shape fades with the first letter");
    assert!(units[2].state.visible && units[2].state.opacity < 0.5);
    assert!(!units[4].state.visible, "the last letter starts at 0.4 s");
    assert!(tl.unit_states(ShapeId(1), 1, 0.0, &[]).iter().all(|u| u.state.visible && (u.state.opacity - 1.0).abs() < 1e-9));
    // Out: the shape stays until the last word has gone.
    let out = Animation { class: AnimClass::Exit, effect: "fadeOut".into(), text_unit: TextUnit::Word, ..a };
    let tl = Timeline::new(&text_slide("one two three", out), W, H);
    assert!(tl.state(ShapeId(1), None, 0, 1.05).visible);
    let units = tl.unit_states(ShapeId(1), 0, 1.05, &[]);
    assert!(!units[0].state.visible || units[0].state.opacity < 1e-6, "the first word has gone: {units:?}");
    assert!(units[2].state.visible && units[2].state.opacity > 0.9, "{units:?}");
}

/// Sequence › All at Once: every paragraph starts together, in one step.
#[test]
fn all_at_once_starts_every_paragraph_together() {
    use turappt_model::anim::TextBuild;
    let a = Animation { shape: ShapeId(1), effect: "fade".into(), text_build: TextBuild::AllAtOnce, duration_ms: 1000, ..Default::default() };
    let tl = Timeline::new(&text_slide("one\ntwo\nthree", a), W, H);
    assert_eq!(tl.steps(), 1);
    assert_eq!(tl.paragraph_targets(ShapeId(1)), [0, 1, 2]);
    let starts: Vec<f64> = tl.effects().iter().map(|e| e.start).collect();
    assert_eq!(starts, [0.0, 0.0, 0.0]);
    assert!(tl.state(ShapeId(1), None, 0, 0.0).visible, "the shape itself stays");
}
