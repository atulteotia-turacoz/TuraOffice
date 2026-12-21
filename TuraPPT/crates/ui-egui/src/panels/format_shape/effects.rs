//! The shape's effects, edited through the registered commands.

use craft::i18n::Word;
use craft::ui::buttons::Button;
use craft::ui::choice::{Checkbox, Segmented};
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _};
use craft::ui::form::{Field, FieldDecimals, SliderField};
use craft::ui::pickers::Select;
use craft::ui::runtime::env::UnitKind;
use craft::ui::sections::Section;
use craft::ui::text::NumberField;
use egui::Ui;
use serde_json::json;
use turappt_engine::cmd::three_d::{BEVELS, CAMERAS, LIGHTS, MATERIALS, Shape3d, keeps_text_flat};

use crate::SlideApp;
use crate::panels::color_row::color_row;
use crate::panels::{cref_param, effect_presets, run};

/// Shows the Shadow, Reflection, Glow, Soft Edges and 3-D controls.
pub(super) fn tab(app: &mut SlideApp, ui: &mut Ui, sh: &turappt_model::Shape) {
    let fx = sh.effects.clone().unwrap_or_default();
    Section::fixed(Word::plain(tl!("Shadow"))).id_salt((sh.id.0, "shadow")).show(ui, |ui, _| {
        if let Some(value) = effect_presets::shadow_row(ui, effect_presets::shadow_preset_id(&fx)) {
            run(app, "shape.effects", json!({"shadow": value}));
        }
        if let Some(shadow) = fx.inner_shadow.as_ref().or(fx.outer_shadow.as_ref()) {
            color_row(app, ui, &format!("shape:{}:shadow", sh.id.0), "Color", None, |app, color| {
                run(app, "shape.effects", json!({"shadowProps": {"color": color.as_ref().map(cref_param)}}));
            });
            for (label, value, range, unit, key, scale) in [
                ("Transparency", (1.0 - shadow.color.alpha()) * 100.0, 0.0..=100.0, UnitKind::Percent, "transparency", 0.01),
                ("Size", shadow.sx * 100.0, 1.0..=200.0, UnitKind::Percent, "size", 0.01),
                ("Blur", shadow.blur, 0.0..=100.0, UnitKind::Points, "blur", 1.0),
                ("Angle", shadow.dir, 0.0..=359.0, UnitKind::Degrees, "dir", 1.0),
                ("Distance", shadow.dist, 0.0..=200.0, UnitKind::Points, "dist", 1.0),
            ] {
                if let Some(value) = slider(ui, label, value, range, unit) {
                    run(app, "shape.effects", json!({"shadowProps": {key: value * scale}}));
                }
            }
        }
    });
    Section::fixed(Word::plain(tl!("Reflection"))).id_salt((sh.id.0, "reflection")).show(ui, |ui, _| {
        let entries = [
            Entry::new("none", Word::plain("None")),
            Entry::new("tight", Word::plain("Tight")),
            Entry::new("half", Word::plain("Half")),
            Entry::new("full", Word::plain("Full")),
        ];
        let current = match fx.reflection.as_ref().map(|reflection| reflection.end_pos) {
            None => "none",
            Some(0.35) => "tight",
            Some(0.55) => "half",
            Some(0.9) => "full",
            Some(_) => "",
        };
        if let Some(value) = Segmented::new(Word::plain("Reflection"), Bind::given(current), &entries).show(ui).events.committed() {
            run(app, "shape.effects", json!({"reflection": value}));
        }
        if let Some(reflection) = &fx.reflection {
            for (label, value, range, unit, key, scale) in [
                ("Transparency", (1.0 - reflection.start_alpha) * 100.0, 0.0..=100.0, UnitKind::Percent, "transparency", 0.01),
                ("Size", reflection.end_pos * 100.0, 0.0..=100.0, UnitKind::Percent, "size", 0.01),
                ("Distance", reflection.dist, 0.0..=100.0, UnitKind::Points, "dist", 1.0),
                ("Blur", reflection.blur, 0.0..=100.0, UnitKind::Points, "blur", 1.0),
            ] {
                if let Some(value) = slider(ui, label, value, range, unit) {
                    run(app, "shape.effects", json!({"reflectionProps": {key: value * scale}}));
                }
            }
        }
    });
    Section::fixed(Word::plain(tl!("Glow"))).id_salt((sh.id.0, "glow")).show(ui, |ui, _| {
        let radius = fx.glow.as_ref().map_or(0.0, |glow| glow.radius);
        if let Some(value) = effect_presets::glow_row(ui, radius) {
            run(app, "shape.effects", json!({"glowProps": {"radius": value}}));
        }
        if let Some(value) = slider(ui, "Size", radius, 0.0..=150.0, UnitKind::Points) {
            run(app, "shape.effects", json!({"glowProps": {"radius": value}}));
        }
        if let Some(glow) = &fx.glow {
            color_row(app, ui, &format!("shape:{}:glow", sh.id.0), "Color", None, |app, color| {
                run(app, "shape.effects", json!({"glowProps": {"color": color.as_ref().map(cref_param)}}));
            });
            if let Some(value) = slider(ui, "Transparency", (1.0 - glow.color.alpha()) * 100.0, 0.0..=100.0, UnitKind::Percent) {
                run(app, "shape.effects", json!({"glowProps": {"transparency": value * 0.01}}));
            }
        }
    });
    Section::fixed(Word::plain(tl!("Soft Edges"))).id_salt((sh.id.0, "softEdges")).show(ui, |ui, _| {
        let radius = fx.soft_edge.unwrap_or(0.0);
        if let Some(value) = effect_presets::soft_edge_row(ui, radius) {
            run(app, "shape.effects", json!({"softEdges": value}));
        }
        if let Some(value) = slider(ui, "Size", radius, 0.0..=50.0, UnitKind::Points) {
            run(app, "shape.effects", json!({"softEdges": value}));
        }
    });
    three_d_options(app, ui, ThreeD::Shape, sh, fx.raw3d.as_deref());
    if Button::new(Word::plain(tl!("Reset Effects"))).show(ui).clicked() {
        run(app, "shape.effects", json!({"reset": true}));
    }
}

/// An effect amount reads in whole units, so a preset's half-point blur reads "0 pt".
fn slider(ui: &mut Ui, label: &'static str, value: f64, range: std::ops::RangeInclusive<f64>, unit: UnitKind) -> Option<f64> {
    SliderField::new(Word::plain(label), Bind::given(value), range)
        .unit_kind(unit)
        .field_decimals(FieldDecimals::Fixed(0))
        .show(ui)
        .events
        .committed()
        .copied()
}

/// Camel-case preset ids are file-format names; the field presents readable words.
fn preset_label(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if i == 0 {
            out.extend(c.to_uppercase());
        } else if c.is_uppercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Where the 3-D controls write: a shape's own 3-D (`shape.effects {threeD}`) or its text's
/// (`format.text3d`, Text Effects).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ThreeD {
    Shape,
    Text,
}

impl ThreeD {
    fn run(self, app: &mut SlideApp, key: &str, value: serde_json::Value) {
        match self {
            ThreeD::Shape => run(app, "shape.effects", json!({"threeD": {key: value}})),
            ThreeD::Text => run(app, "format.text3d", json!({key: value})),
        }
    }
}

fn three_d_combo(app: &mut SlideApp, ui: &mut Ui, target: ThreeD, label: &'static str, key: &str, current: &str, options: &[&str]) {
    let entries: Vec<_> = options.iter().map(|&option| Entry::new(option.to_owned(), preset_label(option))).collect();
    let mut output = Field::new(Word::plain(label))
        .id_salt((key, target == ThreeD::Text))
        .show(ui, |ui, _| Select::new(Word::plain(label), Bind::given(current.to_owned()), &entries).show(ui));
    if let Some(value) = output.settle(|_, out| out.events.committed().cloned()).flatten() {
        target.run(app, key, json!(value));
    }
}

#[allow(clippy::too_many_arguments)]
fn three_d_number(app: &mut SlideApp, ui: &mut Ui, target: ThreeD, label: &'static str, value: f64, unit: UnitKind, key: &str, enabled: bool) {
    let mut output = Field::new(Word::plain(label))
        .id_salt((key, target == ThreeD::Text))
        .enabled(enabled)
        .show(ui, |ui, _| NumberField::new(Word::plain(label), Bind::given(Some(value))).unit_kind(unit).show(ui));
    if let Some(value) = output.settle(|_, out| out.events.committed().copied().flatten()).flatten() {
        target.run(app, key, json!(value));
    }
}

/// A depth or contour colour: a colour, or Automatic (the shape's own fill colour).
fn three_d_color(app: &mut SlideApp, ui: &mut Ui, target: ThreeD, shape_id: u32, label: &'static str, key: &'static str) {
    let id = format!("shape:{shape_id}:{key}:{}", if target == ThreeD::Text { "text" } else { "shape" });
    color_row(app, ui, &id, label, Some("Automatic"), |app, color| {
        target.run(app, key, color.as_ref().map_or(serde_json::Value::Null, cref_param));
    });
}

/// 3-D Format and 3-D Rotation for a shape (`ThreeD::Shape`, with Keep text flat) or for its text.
pub(super) fn three_d_options(app: &mut SlideApp, ui: &mut Ui, target: ThreeD, sh: &turappt_model::Shape, raw: Option<&str>) {
    let shape_id = sh.id.0;
    let shape = raw.map(Shape3d::parse).unwrap_or_default();
    let bevels: Vec<_> = std::iter::once("none").chain(BEVELS.iter().copied()).collect();
    let salt = |name: &'static str| (shape_id, name, target == ThreeD::Text);
    Section::fixed(Word::plain(tl!("3-D Format"))).id_salt(salt("threeDFormat")).show(ui, |ui, _| {
        for (label, key, bevel) in [("Top bevel", "bevelTop", &shape.top), ("Bottom bevel", "bevelBottom", &shape.bottom)] {
            three_d_combo(app, ui, target, label, key, bevel.as_ref().map_or("none", |bevel| bevel.preset.as_str()), &bevels);
            if let Some(bevel) = bevel {
                three_d_number(app, ui, target, "Width", bevel.w, UnitKind::Points, &format!("{key}W"), true);
                three_d_number(app, ui, target, "Height", bevel.h, UnitKind::Points, &format!("{key}H"), true);
            }
        }
        three_d_color(app, ui, target, shape_id, "Depth color", "depthColor");
        three_d_number(app, ui, target, "Depth", shape.depth, UnitKind::Points, "depth", true);
        three_d_color(app, ui, target, shape_id, "Contour color", "contourColor");
        three_d_number(app, ui, target, "Contour", shape.contour, UnitKind::Points, "contour", true);
        three_d_combo(app, ui, target, "Material", "material", &shape.material, MATERIALS);
        three_d_combo(app, ui, target, "Lighting", "lighting", &shape.light, LIGHTS);
        three_d_number(app, ui, target, "Angle", shape.light_angle, UnitKind::Degrees, "lightAngle", true);
    });
    Section::fixed(Word::plain(tl!("3-D Rotation"))).id_salt(salt("threeDRotation")).show(ui, |ui, _| {
        three_d_combo(app, ui, target, "Presets", "camera", &shape.camera, CAMERAS);
        let (rx, ry, rz) = shape.rot.unwrap_or((0.0, 0.0, 0.0));
        for (label, value, key) in [("X Rotation", rx, "rotX"), ("Y Rotation", ry, "rotY"), ("Z Rotation", rz, "rotZ")] {
            three_d_number(app, ui, target, label, value, UnitKind::Degrees, key, true);
        }
        // PowerPoint's default field of view for a perspective camera reads 45°.
        let perspective = shape.perspective();
        let fov = shape.fov.unwrap_or(if perspective { 45.0 } else { 0.0 });
        three_d_number(app, ui, target, "Perspective", fov, UnitKind::Degrees, "perspective", perspective);
        if target == ThreeD::Shape {
            let flat = keeps_text_flat(sh.text.as_ref().and_then(|t| t.body.raw3d.as_deref()));
            if let Some(on) = Checkbox::new(Bind::given(flat)).label(Word::plain(tl!("Keep text flat"))).show(ui).events.committed() {
                run(app, "shape.effects", json!({"threeD": {"keepTextFlat": *on}}));
            }
        }
        three_d_number(app, ui, target, "Distance from ground", shape.z, UnitKind::Points, "z", true);
        if Button::new(Word::plain(tl!("Reset 3-D"))).enabled(raw.is_some()).show(ui).clicked() {
            target.run(app, "reset", json!(true));
        }
    });
}
