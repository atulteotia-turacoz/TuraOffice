//! Text Options: the text's fill and outline, and its shadow and glow, through the registered
//! text commands (`format.textFill`, `format.color`, `format.textTransparency`,
//! `format.textOutline`, `format.textEffects`).

use craft::i18n::Word;
use craft::ui::choice::Segmented;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _};
use craft::ui::form::FieldDecimals;
use craft::ui::runtime::env::UnitKind;
use craft::ui::sections::Section;
use egui::Ui;
use serde_json::json;
use turappt_model::text::RunProps;
use turappt_model::{Fill, Shape};

use super::{TRANSPARENCY_DECIMALS, fill_transparency_to_apply, number, radios, slider, slider_named, text_transparency_slider};
use crate::SlideApp;
use crate::panels::color_row::color_row;
use crate::panels::{cref_param, effect_presets, run};

/// The text outline's dash types: the shape outline's.
const TEXT_DASHES: &[(&str, &str)] =
    &[("Solid", "solid"), ("Round dot", "sysDot"), ("Dash", "dash"), ("Dash dot", "dashDot"), ("Long dash", "lgDash")];

/// The props of the shape's first run (its first paragraph's end props when it has no run).
pub(crate) fn first_run_props(sh: &Shape) -> RunProps {
    let Some(para) = sh.text.as_ref().and_then(|text| text.paragraphs.first()) else { return RunProps::default() };
    para.runs.first().map_or_else(|| para.end_props.clone(), |r| r.props.clone())
}

/// The text fill's kind as Text Fill's radio buttons name it.
pub(crate) fn text_fill_kind(props: &RunProps) -> &'static str {
    match props.fill {
        Some(Fill::None) => "none",
        Some(Fill::Gradient(_)) => "gradient",
        _ => "solid",
    }
}

/// Text Fill & Outline: No Fill, Solid Fill (colour, transparency) or Gradient Fill (stops,
/// angle); and No Line or Solid Line (colour, width, transparency) round the letters.
pub(super) fn fill_and_outline(app: &mut SlideApp, ui: &mut Ui, sh: &Shape) {
    let props = first_run_props(sh);
    Section::fixed(Word::plain(tl!("Text Fill"))).id_salt((sh.id.0, "text-fill")).show(ui, |ui, _| {
        let kind = text_fill_kind(&props);
        if let Some(picked) = radios(ui, "Text fill type", kind, &[("No fill", "none"), ("Solid fill", "solid"), ("Gradient fill", "gradient")]) {
            let params = match picked.as_str() {
                "none" => json!({"none": true}),
                "gradient" => json!({"gradient": {"stops": [[0, "accent1"], [1, {"scheme": "accent1", "lumMod": 50000}]], "angle": 90}}),
                _ => json!({"color": "tx1"}),
            };
            run(app, "format.textFill", params);
        }
        match &props.fill {
            Some(Fill::Gradient(gradient)) => {
                if let Some(changed) = crate::fillui::gradient_editor(app, ui, "Text gradient", gradient) {
                    run(app, "format.textFill", json!({"gradient": crate::fillui::gradient_json(&changed)}));
                }
            }
            Some(Fill::None) => {}
            _ => {
                color_row(app, ui, &format!("shape:{}:text-fill", sh.id.0), "Color", None, |app, pick| {
                    if let Some(color) = pick {
                        run(app, "format.color", json!({"color": cref_param(&color)}));
                    }
                });
                text_transparency_slider(app, ui, sh);
            }
        }
    });
    Section::fixed(Word::plain(tl!("Text Outline"))).id_salt((sh.id.0, "text-outline")).show(ui, |ui, _| {
        let outline = props.outline.as_ref().filter(|line| !matches!(line.fill, Some(Fill::None)));
        let kind = if outline.is_some() { "solid" } else { "none" };
        if let Some(picked) = radios(ui, "Text outline type", kind, &[("No line", "none"), ("Solid line", "solid")]) {
            let params = if picked == "solid" { json!({"color": "tx1", "width": 0.75}) } else { json!({"none": true}) };
            run(app, "format.textOutline", params);
        }
        let Some(line) = outline else { return };
        color_row(app, ui, &format!("shape:{}:text-outline", sh.id.0), "Color", Some("No Outline"), |app, pick| {
            let params = pick.map_or_else(|| json!({"none": true}), |color| json!({"color": cref_param(&color)}));
            run(app, "format.textOutline", params);
        });
        let seed = super::line_transparency_percent(Some(line));
        if let Some(shown) = slider_named(ui, "Transparency", "Outline transparency", seed, 0.0..=100.0, UnitKind::Percent, TRANSPARENCY_DECIMALS)
            && let Some(value) = fill_transparency_to_apply(shown as f32, seed as f32)
        {
            run(app, "format.textOutline", json!({"transparency": value}));
        }
        if let Some(width) = number(ui, "Width", line.width.unwrap_or(0.75), 0.25, UnitKind::Points) {
            run(app, "format.textOutline", json!({"width": width.max(0.0)}));
        }
        let dash = match &line.dash {
            Some(turappt_model::style::Dash::Preset { name }) => name.as_str(),
            Some(turappt_model::style::Dash::Custom { .. }) => "",
            None => "solid",
        };
        if let Some(dash) = super::select(ui, "Dash type", dash, TEXT_DASHES) {
            run(app, "format.textOutline", json!({"dash": dash}));
        }
    });
}

/// Text Effects: the outer shadow and the glow, the effects text draws.
pub(super) fn effects(app: &mut SlideApp, ui: &mut Ui, sh: &Shape) {
    let props = first_run_props(sh);
    Section::fixed(Word::plain(tl!("Shadow"))).id_salt((sh.id.0, "text-shadow")).show(ui, |ui, _| {
        let shadow = props.shadow.as_ref().filter(|shadow| !shadow.inner);
        let kind = if shadow.is_some() { "outer" } else { "none" };
        if let Some(picked) = radios(ui, "Text shadow", kind, &[("No shadow", "none"), ("Outer shadow", "outer")]) {
            run(app, "format.textEffects", json!({"shadow": picked}));
        }
        let Some(shadow) = shadow else { return };
        color_row(app, ui, &format!("shape:{}:text-shadow", sh.id.0), "Color", None, |app, color| {
            if let Some(color) = color {
                run(app, "format.textEffects", json!({"shadowProps": {"color": cref_param(&color)}}));
            }
        });
        for (label, value, range, unit, key, scale) in [
            ("Transparency", (1.0 - shadow.color.alpha()) * 100.0, 0.0..=100.0, UnitKind::Percent, "transparency", 0.01),
            ("Blur", shadow.blur, 0.0..=100.0, UnitKind::Points, "blur", 1.0),
            ("Angle", shadow.dir, 0.0..=359.0, UnitKind::Degrees, "dir", 1.0),
            ("Distance", shadow.dist, 0.0..=200.0, UnitKind::Points, "dist", 1.0),
        ] {
            if let Some(shown) = slider(ui, label, value, range, unit, FieldDecimals::Fixed(0))
                && (shown - value).abs() > 0.01
            {
                run(app, "format.textEffects", json!({"shadowProps": {key: shown * scale}}));
            }
        }
    });
    Section::fixed(Word::plain(tl!("Glow"))).id_salt((sh.id.0, "text-glow")).show(ui, |ui, _| {
        let radius = props.glow.as_ref().map_or(0.0, |glow| glow.radius);
        if let Some(value) = effect_presets::glow_row(ui, radius) {
            run(app, "format.textEffects", json!({"glowProps": {"radius": value}}));
        }
        if let Some(value) = slider(ui, "Size", radius, 0.0..=150.0, UnitKind::Points, FieldDecimals::Fixed(0))
            && (value - radius).abs() > 0.01
        {
            run(app, "format.textEffects", json!({"glowProps": {"radius": value}}));
        }
        if let Some(glow) = &props.glow {
            color_row(app, ui, &format!("shape:{}:text-glow", sh.id.0), "Color", None, |app, color| {
                if let Some(color) = color {
                    run(app, "format.textEffects", json!({"glowProps": {"color": cref_param(&color)}}));
                }
            });
            let seed = (1.0 - glow.color.alpha()) * 100.0;
            if let Some(value) = slider(ui, "Transparency", seed, 0.0..=100.0, UnitKind::Percent, FieldDecimals::Fixed(0))
                && (value - seed).abs() > 0.01
            {
                run(app, "format.textEffects", json!({"glowProps": {"transparency": value / 100.0}}));
            }
        }
    });
    Section::fixed(Word::plain(tl!("Reflection"))).id_salt((sh.id.0, "text-reflection")).show(ui, |ui, _| {
        let entries = [
            Entry::new("none", Word::plain("None")),
            Entry::new("tight", Word::plain("Tight")),
            Entry::new("half", Word::plain("Half")),
            Entry::new("full", Word::plain("Full")),
        ];
        let current = match props.reflection.as_ref().map(|reflection| reflection.end_pos) {
            None => "none",
            Some(0.35) => "tight",
            Some(0.55) => "half",
            Some(0.9) => "full",
            Some(_) => "",
        };
        if let Some(value) = Segmented::new(Word::plain("Text reflection"), Bind::given(current), &entries).show(ui).events.committed() {
            run(app, "format.textEffects", json!({"reflection": value}));
        }
        let Some(reflection) = &props.reflection else { return };
        for (label, value, range, unit, key, scale) in [
            ("Transparency", (1.0 - reflection.start_alpha) * 100.0, 0.0..=100.0, UnitKind::Percent, "transparency", 0.01),
            ("Size", reflection.end_pos * 100.0, 0.0..=100.0, UnitKind::Percent, "size", 0.01),
            ("Distance", reflection.dist, 0.0..=100.0, UnitKind::Points, "dist", 1.0),
            ("Blur", reflection.blur, 0.0..=100.0, UnitKind::Points, "blur", 1.0),
        ] {
            if let Some(shown) = slider(ui, label, value, range, unit, FieldDecimals::Fixed(0))
                && (shown - value).abs() > 0.01
            {
                run(app, "format.textEffects", json!({"reflectionProps": {key: shown * scale}}));
            }
        }
    });
    Section::fixed(Word::plain(tl!("Soft Edges"))).id_salt((sh.id.0, "text-soft-edges")).show(ui, |ui, _| {
        let radius = props.soft_edge.unwrap_or(0.0);
        if let Some(value) = effect_presets::soft_edge_row(ui, radius) {
            run(app, "format.textEffects", json!({"softEdges": value}));
        }
        if let Some(value) = slider(ui, "Size", radius, 0.0..=50.0, UnitKind::Points, FieldDecimals::Fixed(0))
            && (value - radius).abs() > 0.01
        {
            run(app, "format.textEffects", json!({"softEdges": value}));
        }
    });
    let raw = sh.text.as_ref().and_then(|text| text.body.raw3d.as_deref()).filter(|raw| raw.contains("scene3d") || raw.contains("sp3d"));
    super::effects::three_d_options(app, ui, super::effects::ThreeD::Text, sh, raw);
}
