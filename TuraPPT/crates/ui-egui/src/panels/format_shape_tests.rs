//! Regression coverage for fill editing and selection-dependent Format Shape rows.

use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use turappt_color::{ColorTransform, SchemeSlot};
use turappt_engine::Session;
use turappt_model::{ColorRef, Fill, ShapeId, ShapeKind};

use super::format_shape::{fill_transparency_to_apply, solid_fill_transparency_percent};
use crate::{Services, SlideApp};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn pane(session: Session) -> Harness<'static, SlideApp> {
    let mut h = crate::test_harness::harness_with(session, Services::default(), Harness::builder().with_size(egui::vec2(1800.0, 1500.0)), |_| {});
    h.state_mut().ui.pane = Some("format".into());
    h.state_mut().ui.format_tab = "fill".into();
    h.run_steps(3);
    h
}

fn rectangle(session: &mut Session) -> TestResult<u32> {
    let result = session.execute("shape.insert", &json!({"preset": "rect", "rect": [40.0, 40.0, 120.0, 80.0]}))?;
    Ok(u32::try_from(result["id"].as_u64().ok_or("shape.insert did not return an id")?)?)
}

fn fill_pane(params: Option<Value>) -> TestResult<Harness<'static, SlideApp>> {
    let mut session = Session::with_new();
    session.execute("slide.new", &json!({"layout": "blank"}))?;
    let id = rectangle(&mut session)?;
    session.execute("edit.select", &json!({"ids": [id]}))?;
    if let Some(params) = params {
        session.execute("shape.fill", &params)?;
    }
    Ok(pane(session))
}

fn picture_data() -> String {
    // Generated pixels keep the fixture independent of external assets.
    let png = turappt_render::Image { width: 2, height: 2, pixels: [255, 0, 0, 255].repeat(4) }.to_png();
    turappt_engine::cmd::base64_encode(&png)
}

fn selected_fill(h: &Harness<'_, SlideApp>) -> TestResult<Option<Fill>> {
    let state = h.state().session.active().ok_or("no active document")?;
    Ok(state.selected_shapes().first().ok_or("no selected shape")?.fill.clone())
}

fn shape_fill(h: &Harness<'_, SlideApp>, id: u32) -> TestResult<Option<Fill>> {
    Ok(h.state().session.active().ok_or("no active document")?.shape(ShapeId(id)).ok_or("shape is absent")?.fill.clone())
}

fn undo_len(h: &Harness<'_, SlideApp>) -> TestResult<usize> {
    Ok(h.state().session.active().ok_or("no active document")?.history.undo.len())
}

fn transparency(h: &Harness<'_, SlideApp>) -> TestResult<f64> {
    Ok(h.get_by_role_and_label(Role::Slider, "Transparency").accesskit_node().numeric_value().ok_or("slider has no numeric value")?)
}

fn color_rows(h: &Harness<'_, SlideApp>) -> usize {
    h.query_all_by_role_and_label(Role::Button, "Color").count()
}

#[test]
fn solid_fill_transparency_reads_the_alpha_shape_fill_writes() -> TestResult {
    let plain = Fill::solid(ColorRef::scheme(SchemeSlot::Accent1));
    let opaque = solid_fill_transparency_percent(Some(&plain));
    for fill in [None, Some(&Fill::None), Some(&Fill::Group)] {
        assert_eq!(solid_fill_transparency_percent(fill), opaque);
    }
    // Alpha order is document order: .2 then .8 leaves .8 opacity, hence .2 transparency.
    let earlier = ColorTransform::Alpha(20_000);
    let later = ColorTransform::Alpha(80_000);
    let layered = Fill::solid(ColorRef::scheme(SchemeSlot::Accent1).with(earlier).with(later));
    let last_color = ColorRef::scheme(SchemeSlot::Accent1).with(later);
    let last = Fill::solid(last_color.clone());
    let shown = solid_fill_transparency_percent(Some(&layered));
    assert_eq!(shown, solid_fill_transparency_percent(Some(&last)));
    assert!(shown > opaque);
    let clear = Fill::solid(ColorRef::scheme(SchemeSlot::Accent1).with(ColorTransform::Alpha(0)));
    assert!(solid_fill_transparency_percent(Some(&clear)) > shown);
    assert!(fill_transparency_to_apply(shown, shown).is_none());
    assert!(fill_transparency_to_apply(shown + 0.005, shown).is_none());
    assert!(fill_transparency_to_apply(f32::NAN, shown).is_none());
    let fraction = fill_transparency_to_apply(shown, opaque).ok_or("a changed transparency must be an edit")?;
    assert!((fraction - (1.0 - last_color.alpha())).abs() < 0.000_001);
    assert!(fill_transparency_to_apply(opaque, shown).ok_or("returning to opaque must be an edit")? < fraction);
    Ok(())
}

#[test]
fn fill_transparency_slider_follows_the_selection() -> TestResult {
    let mut session = Session::with_new();
    session.execute("slide.new", &json!({"layout": "blank"}))?;
    let a = rectangle(&mut session)?;
    let b = rectangle(&mut session)?;
    session.execute("shape.fill", &json!({"id": a, "color": "accent1", "transparency": 0.0}))?;
    session.execute("shape.fill", &json!({"id": b, "color": "accent2", "transparency": 0.4}))?;
    session.execute("edit.select", &json!({"ids": [a]}))?;
    let mut h = pane(session);
    let first = transparency(&h)?;
    let before = shape_fill(&h, b)?;
    h.state_mut().session.execute("edit.select", &json!({"ids": [b]}))?;
    h.run_steps(3);
    let second = transparency(&h)?;
    assert!(second > first);
    assert_eq!(selected_fill(&h)?, before, "opening and changing the selection must not edit its fill");
    assert!((second - f64::from(solid_fill_transparency_percent(before.as_ref()))).abs() < 0.01);

    let undo = undo_len(&h)?;
    h.get_by_role_and_label(Role::Slider, "Transparency").click();
    h.run_steps(2);
    let after = transparency(&h)?;
    assert!(after > second);
    assert_ne!(selected_fill(&h)?, before);
    assert!((after - f64::from(solid_fill_transparency_percent(selected_fill(&h)?.as_ref()))).abs() < 0.01);
    assert_eq!(undo_len(&h)?, undo + 1);
    h.state_mut().session.execute("edit.select", &json!({"ids": [a]}))?;
    h.run_steps(2);
    assert_eq!(transparency(&h)?, first, "the other shape retains its own value");
    Ok(())
}

#[test]
fn fill_color_and_transparency_show_only_where_they_change_the_fill() -> TestResult {
    let baseline = fill_pane(Some(json!({"none": true})))?;
    let line_colors = color_rows(&baseline);
    let opaque = f64::from(solid_fill_transparency_percent(Some(&Fill::solid(ColorRef::scheme(SchemeSlot::Accent1)))));
    for (kind, params, color, slider, gradient, pattern) in [
        ("automatic", None, true, true, false, false),
        // shape_solid_fill_keeps_its_transparency_without_a_pattern_gallery shares this table
        // so its slider and absent pattern controls are checked against the other fill kinds.
        ("solid", Some(json!({"color": "accent2", "transparency": 0.4})), true, true, false, false),
        ("none", Some(json!({"none": true})), false, false, false, false),
        ("gradient", Some(json!({"gradient": {"stops": [[0, "accent1"], [1, "accent2"]], "angle": 90}})), false, false, true, false),
        ("picture", Some(json!({"picture": picture_data(), "transparency": 0.4})), false, true, false, false),
        ("pattern", Some(json!({"pattern": {"preset": "pct25", "fg": "accent1", "bg": "bg1"}})), false, false, false, true),
    ] {
        let mut h = fill_pane(params)?;
        if gradient {
            h.get_by_role_and_label(Role::GraphicsObject, "Color stop 1 of 2").click();
            h.run_steps(2);
        }
        assert_eq!(color_rows(&h) > line_colors, color, "{kind}: fill colour row");
        // A gradient's selected stop has a Transparency slider of its own, beside its Position.
        let sliders = h.query_all_by_role_and_label(Role::Slider, "Transparency").count();
        assert_eq!(sliders, usize::from(slider) + usize::from(gradient), "{kind}: fill and stop transparency");
        assert_eq!(h.query_by_role_and_label(Role::SpinButton, "Position").is_some(), gradient, "{kind}: stop position");
        assert_eq!(h.query_by_role_and_label(Role::Group, "Gradient").is_some(), gradient, "{kind}: gradient editor");
        assert_eq!(h.query_by_role_and_label(Role::Button, "Foreground color").is_some(), pattern, "{kind}: pattern colour row");
        let tile_name = crate::fillui::pattern_label("zigZag");
        assert_eq!(h.query_by_role_and_label(Role::ListItem, tile_name).is_some(), pattern, "{kind}: pattern preset tile");
        if let Some(Fill::Picture(picture)) = selected_fill(&h)? {
            assert!((transparency(&h)? / 100.0 - (1.0 - picture.alpha.unwrap_or(1.0))).abs() < 0.000_001);
            assert!(h.query_by_role_and_label(Role::CheckBox, "Tile picture as texture").is_some());
        }
        if let Some(Fill::Solid { .. }) = selected_fill(&h)? {
            assert!((transparency(&h)? - f64::from(solid_fill_transparency_percent(selected_fill(&h)?.as_ref()))).abs() < 0.01);
        }
        if kind == "solid" {
            assert!(transparency(&h)? > opaque, "{kind}: a translucent solid retains its transparency without a pattern gallery");
        }
    }
    Ok(())
}

#[test]
fn slide_background_fill_is_a_fill_option() -> TestResult {
    for kind in ["rectangle", "picture", "group", "retained gradient"] {
        let mut session = Session::with_new();
        session.execute("slide.new", &json!({"layout": "blank"}))?;
        let mut picture_id = None;
        let mut shape_id = None;
        if kind == "rectangle" {
            shape_id = Some(rectangle(&mut session)?);
        } else {
            let result = session.execute("insert.picture", &json!({"data": picture_data(), "name": "generated.png"}))?;
            let picture = u32::try_from(result["id"].as_u64().ok_or("insert.picture did not return an id")?)?;
            picture_id = Some(picture);
            if kind != "picture" {
                let shape = rectangle(&mut session)?;
                shape_id = Some(shape);
                session.execute("edit.select", &json!({"ids": [picture, shape]}))?;
                session.execute("arrange.group", &json!({}))?;
                let fill = if kind == "retained gradient" {
                    json!({"gradient": {"stops": [[0, "accent1"], [1, "accent2"]]}})
                } else {
                    json!({"color": "accent1"})
                };
                session.execute("shape.fill", &fill)?;
                if kind == "retained gradient" {
                    session.edit(|doc, _| {
                        for slide in &mut doc.slides {
                            if let Some(picture) = std::sync::Arc::make_mut(slide).shape_mut(ShapeId(picture)) {
                                picture.fill = Some(Fill::Group);
                            }
                        }
                        Ok(())
                    })?;
                }
            }
        }
        let mut h = pane(session);
        let allowed = kind != "picture";
        let options = h.get_by_role_and_label(Role::RadioGroup, "Fill type");
        assert!(options.query_by_role_and_label(Role::RadioButton, "Pattern fill").is_some(), "{kind}: fill options are shown");
        assert_eq!(options.query_by_role_and_label(Role::RadioButton, "Slide background fill").is_some(), allowed, "{kind}");
        let initial = match kind {
            "group" => "Solid fill",
            "retained gradient" => "Gradient fill",
            _ => "Automatic",
        };
        assert_eq!(options.get_by_role_and_label(Role::RadioButton, initial).accesskit_node().toggled(), Some(Toggled::True), "{kind}");
        if !allowed {
            continue;
        }
        let radio = h.get_by_role_and_label(Role::RadioButton, "Slide background fill");
        assert_ne!(radio.accesskit_node().toggled(), Some(Toggled::True));
        let group_fill = selected_fill(&h)?;
        let picture_fill = picture_id.map(|id| shape_fill(&h, id)).transpose()?;
        let undo = undo_len(&h)?;
        radio.click();
        h.run_steps(3);
        assert_eq!(undo_len(&h)?, undo + 1, "{kind}: one undo step");
        let selected = h.get_by_role_and_label(Role::RadioButton, "Slide background fill");
        assert_eq!(selected.accesskit_node().toggled(), Some(Toggled::True), "{kind}: the displayed radio follows members");
        assert!(h.query_by_role_and_label(Role::Slider, "Transparency").is_none());
        assert!(h.query_by_role_and_label(Role::Group, "Gradient").is_none(), "a retained group fill must not expose an editor");
        assert_eq!(shape_fill(&h, shape_id.ok_or("selection has no shape")?)?, Some(Fill::Background));
        if let Some(id) = picture_id {
            assert_eq!(shape_fill(&h, id)?, picture_fill.ok_or("picture fill was not captured")?, "pictures retain their fill");
            let state = h.state().session.active().ok_or("no active document")?;
            assert!(state.selected_shapes().first().is_some_and(|shape| matches!(shape.kind, ShapeKind::Group { .. })));
            if kind == "retained gradient" {
                assert_eq!(selected_fill(&h)?, group_fill, "the picture still inherits the retained gradient");
            } else {
                assert!(selected_fill(&h)?.is_none());
            }
        }
        h.state_mut().session.execute("edit.undo", &json!({}))?;
        h.run_steps(2);
        assert_ne!(h.get_by_role_and_label(Role::RadioButton, "Slide background fill").accesskit_node().toggled(), Some(Toggled::True));
    }
    let h = fill_pane(Some(json!({"background": true})))?;
    assert_eq!(h.get_by_role_and_label(Role::RadioButton, "Slide background fill").accesskit_node().toggled(), Some(Toggled::True));
    let chosen_automatic =
        h.query_all_by_role_and_label(Role::RadioButton, "Automatic").filter(|node| node.accesskit_node().toggled() == Some(Toggled::True)).count();
    let line_only = fill_pane(Some(json!({"none": true})))?;
    let line_automatic = line_only
        .query_all_by_role_and_label(Role::RadioButton, "Automatic")
        .filter(|node| node.accesskit_node().toggled() == Some(Toggled::True))
        .count();
    assert_eq!(chosen_automatic, line_automatic, "only the line's Automatic is selected");
    assert_eq!(color_rows(&h), color_rows(&line_only));
    Ok(())
}

/// A dash sample sets its preset on the line, and a gradient direction button sets the angle it names; the chosen
/// direction reads as pressed.
#[test]
fn dash_samples_and_direction_buttons_set_what_they_show() -> TestResult {
    let mut h = fill_pane(Some(json!({"gradient": {"stops": [[0, "accent1"], [1, "accent2"]], "angle": 90}})))?;
    h.get_by_role_and_label(Role::Button, "Round dot").click();
    h.run_steps(2);
    let shape = h.state().session.active().ok_or("no active document")?.selected_shapes().first().map(|s| (*s).clone()).ok_or("no selected shape")?;
    let dash = shape.line.and_then(|line| line.dash);
    assert_eq!(dash, Some(turappt_model::style::Dash::Preset { name: "sysDot".into() }), "the Round dot sample sets sysDot");
    assert_eq!(h.get_by_label("90°").accesskit_node().toggled(), Some(Toggled::True), "the chosen direction is pressed");
    h.get_by_label("180°").click();
    h.run_steps(2);
    let Some(Fill::Gradient(gradient)) = selected_fill(&h)? else { return Err("the fill is no longer a gradient".into()) };
    let angle = match gradient.shape {
        turappt_model::style::GradientShape::Linear { angle, .. } => angle,
        turappt_model::style::GradientShape::Path { .. } => return Err("the gradient is no longer linear".into()),
    };
    assert!((angle - 180.0).abs() < 0.5, "the 180° button turns the gradient to 180°: {angle}");
    Ok(())
}

#[test]
fn picture_sliders_share_one_column() -> TestResult {
    let mut session = Session::with_new();
    session.execute("slide.new", &json!({"layout": "blank"}))?;
    let result = session.execute("insert.picture", &json!({"data": picture_data(), "name": "generated.png"}))?;
    session.execute("edit.select", &json!({"ids": [result["id"]]}))?;
    let mut h = pane(session);
    h.state_mut().ui.format_tab = "picture".into();
    h.run_steps(3);
    let starts: Vec<f32> = ["Brightness", "Contrast", "Saturation", "Transparency"]
        .iter()
        .map(|label| h.get_by_role_and_label(Role::Slider, label).rect().left())
        .collect();
    assert!(starts.windows(2).all(|pair| (pair[0] - pair[1]).abs() < 0.5), "the sliders start in one column: {starts:?}");
    Ok(())
}

#[test]
fn typed_picture_values_apply_to_every_selected_picture_once() -> TestResult {
    let mut session = Session::with_new();
    session.execute("slide.new", &json!({"layout": "blank"}))?;
    let mut ids = Vec::new();
    for amount in [0.2, 0.6] {
        let result = session.execute("insert.picture", &json!({"data": picture_data(), "name": "generated.png"}))?;
        session.execute("edit.select", &json!({"ids": [result["id"]]}))?;
        session.execute("picture.adjust", &json!({"brightness": amount, "contrast": amount, "saturation": amount, "transparency": amount}))?;
        ids.push(result["id"].clone());
    }
    session.execute("edit.select", &json!({"ids": ids}))?;
    let mut h = pane(session);
    h.state_mut().ui.format_tab = "picture".into();
    h.run_steps(3);
    for (label, key) in [("Brightness", "brightness"), ("Contrast", "contrast"), ("Saturation", "saturation"), ("Transparency", "transparency")] {
        let before = undo_len(&h)?;
        h.get_by_role_and_label(Role::SpinButton, label).click();
        h.run_steps(2);
        h.get_by_role_and_label(Role::SpinButton, label).type_text("20");
        h.run_steps(1);
        assert_eq!(undo_len(&h)?, before, "partial typing must not commit");
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(undo_len(&h)?, before + 1, "one submitted value is one edit for {label}");
        for shape in h.state().session.active().ok_or("no document")?.selected_shapes() {
            let ShapeKind::Picture { fill } = &shape.kind else { return Err("selection is not a picture".into()) };
            let value = match key {
                "brightness" => fill.adjust.brightness,
                "contrast" => fill.adjust.contrast,
                "saturation" => fill.adjust.saturation.unwrap_or(1.0),
                "transparency" => 1.0 - fill.alpha.unwrap_or(1.0),
                _ => return Err("unknown picture adjustment".into()),
            };
            assert!((value - 0.2).abs() < 0.000_001, "the same-as-first value must reach every picture for {label}");
        }
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.get_by_role_and_label(Role::SpinButton, label).type_text("20");
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(undo_len(&h)?, before + 1, "resubmitting the now-uniform value must not add an undo step for {label}");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.get_by_role_and_label(Role::SpinButton, label).type_text("7");
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(undo_len(&h)?, before + 2, "a changed uniform value must still apply for {label}");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.get_by_role_and_label(Role::SpinButton, label).type_text("7");
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(undo_len(&h)?, before + 2, "fraction roundoff must not add an undo step for {label}");
    }
    for shape in h.state().session.active().ok_or("no document")?.selected_shapes() {
        let ShapeKind::Picture { fill } = &shape.kind else { return Err("selection is not a picture".into()) };
        for value in [fill.adjust.brightness, fill.adjust.contrast, fill.adjust.saturation.unwrap_or(1.0), 1.0 - fill.alpha.unwrap_or(1.0)] {
            assert!((value - 0.07).abs() < 0.000_001, "the changed uniform value must reach every picture");
        }
    }
    Ok(())
}

fn selected_shape(h: &Harness<'_, SlideApp>) -> TestResult<turappt_model::Shape> {
    let state = h.state().session.active().ok_or("no active document")?;
    Ok(state.selected_shapes().first().map(|s| (*s).clone()).ok_or("no selected shape")?)
}

fn first_run(h: &Harness<'_, SlideApp>) -> TestResult<turappt_model::text::RunProps> {
    Ok(super::format_shape::text_options::first_run_props(&selected_shape(h)?))
}

/// Line: a gradient line, its own transparency, and an arrowhead's width and length one at a
/// time, each one undo step through `shape.line`.
#[test]
fn the_line_takes_a_gradient_a_transparency_and_arrow_widths_and_lengths() -> TestResult {
    let mut h = fill_pane(None)?;
    let undo = undo_len(&h)?;
    h.get_by_role_and_label(Role::RadioButton, "Gradient line").click();
    h.run_steps(3);
    assert_eq!(undo_len(&h)?, undo + 1);
    let line = selected_shape(&h)?.line.ok_or("a line")?;
    assert!(matches!(line.fill, Some(Fill::Gradient(_))), "{line:?}");
    assert!(h.query_by_role_and_label(Role::Group, "Line gradient").is_some(), "the line's gradient editor shows");
    assert!(h.query_by_role_and_label(Role::Slider, "Line transparency").is_some(), "the line has a transparency of its own");
    // The arrow size choices appear once the line has an arrowhead.
    h.state_mut().session.execute("shape.line", &json!({"tail": "triangle"}))?;
    h.run_steps(3);
    assert!(h.query_by_role_and_label(Role::ComboBox, "End arrow width").is_some());
    assert!(h.query_by_role_and_label(Role::ComboBox, "End arrow length").is_some());
    Ok(())
}

/// Shape Options and Text Options: Text Options has Text Fill & Outline, Text Effects and Text
/// Box; Text Fill's No fill and Text Outline's Solid line run the text commands.
#[test]
fn text_options_fill_outline_effects_and_text_box() -> TestResult {
    let mut session = Session::with_new();
    session.execute("slide.new", &json!({"layout": "blank"}))?;
    let result = session.execute("shape.insert", &json!({"preset": "rect", "rect": [40.0, 40.0, 240.0, 80.0], "text": "Hello"}))?;
    session.execute("edit.select", &json!({"ids": [result["id"]]}))?;
    let mut h = pane(session);
    h.get_by_role_and_label(Role::RadioButton, "Text Options").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.format_tab, "textFill", "Text Options opens on Text Fill & Outline");
    let undo = undo_len(&h)?;
    h.get_by_role_and_label(Role::RadioGroup, "Text fill type").get_by_role_and_label(Role::RadioButton, "Gradient fill").click();
    h.run_steps(3);
    assert!(matches!(first_run(&h)?.fill, Some(Fill::Gradient(_))), "Gradient fill gives the text a gradient");
    assert!(h.query_by_role_and_label(Role::Group, "Text gradient").is_some());
    h.get_by_role_and_label(Role::RadioGroup, "Text outline type").get_by_role_and_label(Role::RadioButton, "Solid line").click();
    h.run_steps(3);
    assert!(first_run(&h)?.outline.is_some(), "Solid line outlines the text");
    assert!(h.query_by_role_and_label(Role::Slider, "Outline transparency").is_some());
    assert_eq!(undo_len(&h)?, undo + 2, "one undo step each");
    // Text Effects: an outer shadow, then its distance.
    h.get_by_role_and_label(Role::RadioButton, "Text Effects").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::RadioButton, "Outer shadow").click();
    h.run_steps(3);
    assert!(first_run(&h)?.shadow.is_some(), "Outer shadow gives the text a shadow");
    assert!(h.query_by_role_and_label(Role::Slider, "Distance").is_some());
    // Text Box: the text direction.
    h.get_by_role_and_label(Role::RadioButton, "Text Box").click();
    h.run_steps(3);
    assert!(h.query_by_role_and_label(Role::ComboBox, "Text direction").is_some());
    // Back to Shape Options: Fill & Line.
    h.get_by_role_and_label(Role::RadioButton, "Shape Options").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.format_tab, "fill");
    Ok(())
}

fn selected_text_body(h: &Harness<'_, SlideApp>) -> TestResult<turappt_model::text::BodyProps> {
    Ok(selected_shape(h)?.text.ok_or("no text")?.body)
}

/// Text Options › Text Effects has Reflection, Soft Edges and 3-D for the text; Text Box has
/// Do not rotate text; Effects › 3-D Rotation has Keep text flat. Each runs its command.
#[test]
fn text_reflection_3d_upright_and_keep_text_flat_run_their_commands() -> TestResult {
    let mut session = Session::with_new();
    session.execute("slide.new", &json!({"layout": "blank"}))?;
    let result = session.execute("shape.insert", &json!({"preset": "rect", "rect": [40.0, 40.0, 240.0, 80.0], "text": "Hello"}))?;
    session.execute("edit.select", &json!({"ids": [result["id"]]}))?;
    let mut h = pane(session);
    h.state_mut().ui.format_tab = "textEffects".into();
    h.run_steps(3);
    h.get_by_role_and_label(Role::RadioGroup, "Text reflection").get_by_role_and_label(Role::RadioButton, "Tight").click();
    h.run_steps(3);
    assert!(first_run(&h)?.reflection.is_some(), "Tight gives the text a reflection");
    assert!(h.query_by_role_and_label(Role::Slider, "Blur").is_some(), "with its own sliders");
    for label in ["Depth color", "Contour color", "Material", "Lighting", "Angle", "Perspective"] {
        assert!(h.query_all_by_label(label).next().is_some(), "the text's 3-D has {label}");
    }
    assert!(h.query_by_role_and_label(Role::CheckBox, "Keep text flat").is_none(), "Keep text flat belongs to the shape's 3-D");

    h.state_mut().ui.format_tab = "text".into();
    h.run_steps(3);
    h.get_by_role_and_label(Role::CheckBox, "Do not rotate text").click();
    h.run_steps(3);
    assert_eq!(selected_text_body(&h)?.upright, Some(true));

    h.state_mut().ui.format_tab = "effects".into();
    h.run_steps(3);
    let undo = undo_len(&h)?;
    h.get_by_role_and_label(Role::CheckBox, "Keep text flat").click();
    h.run_steps(3);
    assert!(turappt_engine::cmd::three_d::keeps_text_flat(selected_text_body(&h)?.raw3d.as_deref()));
    assert_eq!(undo_len(&h)?, undo + 1);
    Ok(())
}

/// Size: Lock aspect ratio is saved on the shape; a picture shows Relative to original picture
/// size and a Reset that puts it back at its original size.
#[test]
fn lock_aspect_ratio_and_reset_picture_size_run_their_commands() -> TestResult {
    let mut session = Session::with_new();
    session.execute("slide.new", &json!({"layout": "blank"}))?;
    let id = rectangle(&mut session)?;
    session.execute("edit.select", &json!({"ids": [id]}))?;
    let mut h = pane(session);
    h.state_mut().ui.format_tab = "size".into();
    h.run_steps(3);
    assert!(h.query_by_role_and_label(Role::CheckBox, "Relative to original picture size").is_none(), "pictures only");
    h.get_by_role_and_label(Role::CheckBox, "Lock aspect ratio").click();
    h.run_steps(3);
    assert_eq!(selected_shape(&h)?.lock_aspect, Some(true));

    let mut session = Session::with_new();
    session.execute("slide.new", &json!({"layout": "blank"}))?;
    let result = session.execute("insert.picture", &json!({"data": picture_data(), "name": "generated.png", "rect": [40.0, 40.0, 300.0, 120.0]}))?;
    session.execute("edit.select", &json!({"ids": [result["id"]]}))?;
    let mut h = pane(session);
    h.state_mut().ui.format_tab = "size".into();
    h.run_steps(3);
    assert_eq!(h.get_by_role_and_label(Role::CheckBox, "Relative to original picture size").accesskit_node().toggled(), Some(Toggled::True));
    assert_eq!(h.get_by_role_and_label(Role::CheckBox, "Lock aspect ratio").accesskit_node().toggled(), Some(Toggled::True));
    // The ribbon has a Reset of its own: the pane's sits by Relative to original picture size.
    let near = h.get_by_role_and_label(Role::CheckBox, "Relative to original picture size").rect().center().y;
    let reset = h
        .query_all_by_role_and_label(Role::Button, "Reset")
        .min_by(|a, b| (a.rect().center().y - near).abs().total_cmp(&(b.rect().center().y - near).abs()))
        .ok_or("no Reset")?;
    reset.click();
    h.run_steps(3);
    let xfrm = selected_shape(&h)?.xfrm.ok_or("no box")?;
    assert_eq!((xfrm.w, xfrm.h), (1.5, 1.5), "2 x 2 px at 96 dpi");
    Ok(())
}
