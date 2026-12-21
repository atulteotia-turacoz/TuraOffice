//! Text Options: reflection, soft edges, dashed outlines, the text's own 3-D, Keep text flat and
//! Do not rotate text, each an undoable command.

use serde_json::json;
use turappt_model::text::{BodyProps, RunProps};

use crate::Session;

fn shape() -> Session {
    let mut s = Session::with_new();
    s.execute("shape.insert", &json!({"preset": "rect", "rect": [40.0, 40.0, 240.0, 80.0], "text": "Hello"})).unwrap();
    s
}

fn text(s: &Session) -> turappt_model::text::TextBody {
    s.doc().unwrap().selected_shapes().first().and_then(|sh| sh.text.clone()).unwrap()
}

fn props(s: &Session) -> RunProps {
    text(s).paragraphs[0].runs[0].props.clone()
}

fn body(s: &Session) -> BodyProps {
    text(s).body
}

#[test]
fn reflection_and_soft_edges_on_text_set_adjust_and_reset() {
    let mut s = shape();
    s.execute("format.textEffects", &json!({"reflection": "half"})).unwrap();
    assert_eq!(props(&s).reflection.map(|r| (r.end_pos, r.dist)), Some((0.55, 4.0)));
    s.execute("format.textEffects", &json!({"reflectionProps": {"transparency": 0.2, "size": 0.4, "blur": 2.0}})).unwrap();
    let r = props(&s).reflection.unwrap();
    assert_eq!((r.start_alpha, r.end_pos, r.blur), (0.8, 0.4, 2.0));
    s.execute("format.textEffects", &json!({"softEdges": 5.0})).unwrap();
    assert_eq!(props(&s).soft_edge, Some(5.0));
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(props(&s).soft_edge, None, "one undo step");
    s.execute("format.textEffects", &json!({"softEdges": 5.0})).unwrap();
    s.execute("format.textEffects", &json!({"softEdges": null, "reflection": "none"})).unwrap();
    assert_eq!((props(&s).soft_edge, props(&s).reflection), (None, None));
    s.execute("format.textEffects", &json!({"reflection": "full", "softEdges": 3.0})).unwrap();
    s.execute("format.textEffects", &json!({"reset": true})).unwrap();
    assert_eq!((props(&s).soft_edge, props(&s).reflection), (None, None));
    assert!(s.execute("format.textEffects", &json!({"reflection": "huge"})).is_err());
    assert!(s.execute("format.textEffects", &json!({"softEdges": "soft"})).is_err());
    assert!(s.execute("format.textEffects", &json!({"reflectionProps": {"transparency": "half"}})).is_err());
}

#[test]
fn a_text_outline_takes_a_dash_and_solid_clears_it() {
    let mut s = shape();
    s.execute("format.textOutline", &json!({"color": "#ff0000", "dash": "dash"})).unwrap();
    let dash = |s: &Session| props(s).outline.and_then(|l| l.dash);
    assert_eq!(dash(&s), Some(turappt_model::style::Dash::Preset { name: "dash".into() }));
    // A dash alone keeps the colour.
    s.execute("format.textOutline", &json!({"dash": "sysDot"})).unwrap();
    assert!(matches!(props(&s).outline.and_then(|l| l.fill), Some(turappt_model::Fill::Solid { .. })));
    s.execute("format.textOutline", &json!({"dash": "solid"})).unwrap();
    assert_eq!(dash(&s), None);
    assert!(s.execute("format.textOutline", &json!({"dash": "wiggly"})).is_err());
}

#[test]
fn text_3d_keep_text_flat_and_do_not_rotate_text_edit_the_body() {
    let mut s = shape();
    s.execute("format.text3d", &json!({"camera": "isometricTopUp", "depth": 10.0, "depthColor": "accent2"})).unwrap();
    let raw = body(&s).raw3d.unwrap();
    assert!(raw.contains(r#"prst="isometricTopUp""#) && raw.contains(r#"extrusionH="127000""#) && raw.contains("extrusionClr"), "{raw}");
    s.execute("format.text3d", &json!({"reset": true})).unwrap();
    assert_eq!(body(&s).raw3d, None, "reset removes the text's 3-D");
    assert!(s.execute("format.text3d", &json!({})).is_err());

    // Keep text flat is part of the shape's 3-D Rotation, saved on the text body.
    s.execute("shape.effects", &json!({"threeD": {"camera": "perspectiveLeft", "keepTextFlat": true}})).unwrap();
    assert!(crate::cmd::three_d::keeps_text_flat(body(&s).raw3d.as_deref()));
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(!crate::cmd::three_d::keeps_text_flat(body(&s).raw3d.as_deref()), "one undo step with the shape's 3-D");
    s.execute("shape.effects", &json!({"threeD": {"keepTextFlat": true}})).unwrap();
    s.execute("shape.effects", &json!({"threeD": {"keepTextFlat": false}})).unwrap();
    assert_eq!(body(&s).raw3d, None);

    s.execute("format.upright", &json!({})).unwrap();
    assert_eq!(body(&s).upright, Some(true));
    s.execute("format.upright", &json!({"on": false})).unwrap();
    assert_eq!(body(&s).upright, None);
    assert!(s.execute("format.upright", &json!({"on": 1})).is_err());
}

/// Text Effects ▸ 3-D Format's bevels and contour on the text: each pane control's key sets its
/// part of the body's `a:sp3d`, keeps the others, and undoes in one step.
#[test]
fn text_3d_bevels_and_contour_are_set_by_their_keys() {
    use crate::cmd::three_d::Shape3d;
    let mut s = shape();
    s.execute("format.text3d", &json!({"bevelTop": "artDeco", "bevelTopW": 4.0, "bevelTopH": 2.0})).unwrap();
    s.execute("format.text3d", &json!({"bevelBottom": "riblet", "bevelBottomW": 3.0, "bevelBottomH": 1.5})).unwrap();
    s.execute("format.text3d", &json!({"contour": 1.5, "contourColor": "#00B050", "material": "metal", "lighting": "harsh", "lightAngle": 30.0}))
        .unwrap();
    let raw = body(&s).raw3d.unwrap();
    assert!(raw.contains(r#"<a:bevelT w="50800" h="25400" prst="artDeco"/>"#), "{raw}");
    assert!(raw.contains(r#"<a:bevelB w="38100" h="19050" prst="riblet"/>"#), "{raw}");
    assert!(raw.contains(r#"contourW="19050""#) && raw.contains(r#"<a:contourClr><a:srgbClr val="00B050"/></a:contourClr>"#), "{raw}");
    let s3 = Shape3d::parse(&raw);
    assert_eq!((s3.material.as_str(), s3.light.as_str(), s3.light_angle), ("metal", "harsh", 30.0));
    // A width alone adjusts the current bevel; an unknown preset changes nothing.
    s.execute("format.text3d", &json!({"bevelTopW": 6.0, "bevelTop": "noSuchBevel"})).unwrap();
    let top = Shape3d::parse(&body(&s).raw3d.unwrap()).top.unwrap();
    assert_eq!((top.preset.as_str(), top.w, top.h), ("artDeco", 6.0, 2.0));
    // The contour colour back to Automatic, the top bevel off; the bottom one stays.
    s.execute("format.text3d", &json!({"contourColor": null, "bevelTop": "none"})).unwrap();
    let s3 = Shape3d::parse(&body(&s).raw3d.unwrap());
    assert_eq!((s3.top, s3.contour_color, s3.contour), (None, None, 1.5));
    assert_eq!(s3.bottom.map(|b| b.preset), Some("riblet".to_string()));
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(Shape3d::parse(&body(&s).raw3d.unwrap()).top.is_some(), "one undo step");
    // The text's 3-D is its own: the shape keeps none.
    let sh = s.doc().unwrap().selected_shapes().first().map(|sh| sh.effects.clone()).unwrap();
    assert!(sh.as_ref().is_none_or(|e| e.raw3d.is_none()), "{sh:?}");
}
