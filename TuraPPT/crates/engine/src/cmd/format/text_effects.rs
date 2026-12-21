use super::{
    Line, Result, Session, Value, bad, color_param, current_run, ed, edit_shapes, f64_param, format_body, format_run, json, ok, on_param, str_param,
};

pub(super) fn text_shadow(s: &mut Session, p: &Value) -> Result<Value> {
    let v = on_param(p, Some(current_run(s).shadow.is_some()));
    let sh = default_text_shadow();
    format_run(s, &move |r| r.shadow = if v { Some(sh.clone()) } else { None })
}

/// The shadow Text Shadow and Format Shape › Text Effects › Shadow › Outer give text.
fn default_text_shadow() -> turappt_model::style::Shadow {
    turappt_model::style::Shadow {
        color: turappt_model::ColorRef::rgb(turappt_color::Rgba::BLACK).with(turappt_color::ColorTransform::Alpha(43000)),
        blur: 3.0,
        dist: 2.0,
        dir: 45.0,
        inner: false,
        sx: 1.0,
        sy: 1.0,
        kx: 0.0,
        ky: 0.0,
        align: String::new(),
        rotate_with_shape: false,
    }
}

/// `c` with its alpha set to `a` (0–1); fully opaque drops the transform.
fn with_alpha(mut c: turappt_model::ColorRef, a: f64) -> turappt_model::ColorRef {
    c.mods.retain(|m| !matches!(m, turappt_color::ColorTransform::Alpha(_)));
    if a < 1.0 {
        c.mods.push(turappt_color::ColorTransform::Alpha((a.clamp(0.0, 1.0) * 100_000.0).round() as i32));
    }
    c
}

/// A transparency param (0–1), refusing what isn't a number.
fn transparency_param(id: &str, p: &Value, key: &str) -> Result<Option<f64>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|t| t.is_finite())
            .map(|t| Some(t.clamp(0.0, 1.0)))
            .ok_or_else(|| bad(id, format!("`{key}` must be a number from 0 to 1"))),
    }
}

/// Text Outline: `{color}` outlines the text (keeping a width it has), `{}`, `{color: null}` or
/// `{none: true}` removes the outline, and `width` or `transparency` alone edit the outline the
/// text has (giving it the text colour's dark 1 outline when it has none).
pub(super) fn text_outline(s: &mut Session, p: &Value) -> Result<Value> {
    let c = color_param(p, "color");
    let width = f64_param(p, "width").map(|w| w.clamp(0.0, 1584.0));
    let transparency = transparency_param("format.textOutline", p, "transparency")?;
    let dash = match str_param(p, "dash") {
        None => None,
        Some(d) if turappt_model::style::Dash::PRESETS.contains(&d) => {
            Some((d != "solid").then(|| turappt_model::style::Dash::Preset { name: d.to_string() }))
        }
        Some(d) => return Err(bad("format.textOutline", format!("unknown dash `{d}`"))),
    };
    let remove = p.get("none").and_then(Value::as_bool) == Some(true)
        || p.get("color").is_some_and(Value::is_null)
        || c.is_none() && width.is_none() && transparency.is_none() && dash.is_none();
    format_run(s, &move |r| {
        if remove {
            r.outline = None;
            return;
        }
        let mut line = r.outline.clone().unwrap_or_else(|| Line::solid(turappt_model::ColorRef::scheme(turappt_model::SchemeSlot::Tx1), 0.75));
        if let Some(c) = &c {
            // A new colour keeps the transparency the outline had.
            let alpha = match &line.fill {
                Some(turappt_model::Fill::Solid { color }) => color.alpha(),
                _ => 1.0,
            };
            line.fill = Some(turappt_model::Fill::solid(with_alpha(c.clone(), alpha.min(c.alpha()))));
        }
        if let Some(w) = width {
            line.width = Some(w);
        }
        if let Some(d) = &dash {
            line.dash.clone_from(d);
        }
        if let Some(t) = transparency
            && let Some(turappt_model::Fill::Solid { color }) = &mut line.fill
        {
            *color = with_alpha(color.clone(), 1.0 - t);
        }
        r.outline = Some(line);
    })
}

/// Text Fill: `{none: true}` (No Fill), `{color}` (Solid Fill) or `{gradient}` (Gradient Fill, as
/// `shape.fill` takes it), on the selected text or the selected shapes' text.
pub(super) fn text_fill(s: &mut Session, p: &Value) -> Result<Value> {
    let fill = if p.get("none").and_then(Value::as_bool) == Some(true) {
        turappt_model::Fill::None
    } else if let Some(g) = p.get("gradient").filter(|v| !v.is_null()) {
        let g = crate::cmd::shape::gradient_param(g)
            .ok_or_else(|| bad("format.textFill", "`gradient` needs at least two stops: {stops: [[pos, color], …]}"))?;
        turappt_model::Fill::Gradient(g)
    } else if let Some(c) = color_param(p, "color") {
        turappt_model::Fill::solid(c)
    } else {
        return Err(bad("format.textFill", "give `none: true`, `color` or `gradient`"));
    };
    format_run(s, &move |r| r.fill = Some(fill.clone()))
}

/// Format Shape › Text Options › Text Effects: the text's outer shadow, glow, reflection and soft
/// edges.
pub(super) fn text_effects(s: &mut Session, p: &Value) -> Result<Value> {
    let id = "format.textEffects";
    let keys = ["shadow", "shadowProps", "glow", "glowProps", "reflection", "reflectionProps", "softEdges", "reset"];
    if !keys.iter().any(|k| p.get(*k).is_some()) {
        return Err(bad(id, "give `shadow`, `shadowProps`, `glow`, `glowProps`, `reflection`, `reflectionProps`, `softEdges` or `reset`"));
    }
    let reflection = match p.get("reflection") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(v)) => Some(match v.as_str() {
            "none" => None,
            "tight" => Some(text_reflection(0.35, 0.0)),
            "half" => Some(text_reflection(0.55, 4.0)),
            "full" => Some(text_reflection(0.9, 4.0)),
            other => return Err(bad(id, format!("`reflection` {other} isn't none, tight, half or full"))),
        }),
        Some(v) => return Err(bad(id, format!("`reflection` {v} isn't none, tight, half or full"))),
    };
    let soft_edges = match p.get("softEdges") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(v) => match v.as_f64().filter(|r| r.is_finite()) {
            Some(r) => Some((r > 0.0).then(|| r.min(100.0))),
            None => return Err(bad(id, "`softEdges` is a size in points or null")),
        },
    };
    let refl_props = p.get("reflectionProps").filter(|v| v.is_object()).cloned();
    if let Some(props) = &refl_props {
        transparency_param(id, props, "transparency")?;
    }
    let reset = p.get("reset").and_then(Value::as_bool) == Some(true);
    let shadow = match p.get("shadow") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(v)) if v == "none" => Some(None),
        Some(Value::String(v)) if v == "outer" => Some(Some(default_text_shadow())),
        Some(v) => return Err(bad(id, format!("`shadow` {v} isn't none or outer"))),
    };
    let glow = match p.get("glow") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(v)) if v == "none" => Some(None),
        Some(Value::Object(o)) => Some(Some(turappt_model::style::Glow {
            color: o.get("color").and_then(crate::cmd::color_value).unwrap_or_else(default_glow_color),
            radius: o.get("radius").and_then(Value::as_f64).filter(|r| r.is_finite()).unwrap_or(5.0).clamp(0.0, 150.0),
        })),
        Some(v) => return Err(bad(id, format!("`glow` {v} isn't none or {{color, radius}}"))),
    };
    let shadow_props = p.get("shadowProps").filter(|v| v.is_object()).cloned();
    let glow_props = p.get("glowProps").filter(|v| v.is_object()).cloned();
    for props in [&shadow_props, &glow_props].into_iter().flatten() {
        transparency_param(id, props, "transparency")?;
    }
    let num = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite());
    format_run(s, &move |r| {
        if reset {
            r.shadow = None;
            r.glow = None;
            r.reflection = None;
            r.soft_edge = None;
        }
        if let Some(x) = &reflection {
            r.reflection.clone_from(x);
        }
        if let Some(x) = soft_edges {
            r.soft_edge = x;
        }
        if let Some(v) = &refl_props {
            let mut x = r.reflection.clone().unwrap_or_else(|| text_reflection(0.55, 4.0));
            if let Some(t) = num(v, "transparency") {
                x.start_alpha = (1.0 - t).clamp(0.0, 1.0);
            }
            if let Some(z) = num(v, "size") {
                x.end_pos = z.clamp(0.0, 1.0);
            }
            if let Some(d) = num(v, "dist") {
                x.dist = d.clamp(0.0, 100.0);
            }
            if let Some(b) = num(v, "blur") {
                x.blur = b.clamp(0.0, 100.0);
            }
            r.reflection = Some(x);
        }
        if let Some(sh) = &shadow {
            r.shadow.clone_from(sh);
        }
        if let Some(g) = &glow {
            r.glow = g.clone().filter(|g| g.radius > 0.0);
        }
        if let Some(v) = &shadow_props {
            let mut x = r.shadow.clone().filter(|x| !x.inner).unwrap_or_else(default_text_shadow);
            if let Some(c) = v.get("color").and_then(crate::cmd::color_value) {
                let a = x.color.alpha();
                x.color = with_alpha(c, a);
            }
            if let Some(t) = num(v, "transparency") {
                x.color = with_alpha(x.color.clone(), 1.0 - t.clamp(0.0, 1.0));
            }
            if let Some(b) = num(v, "blur") {
                x.blur = b.clamp(0.0, 100.0);
            }
            if let Some(d) = num(v, "dist") {
                x.dist = d.clamp(0.0, 200.0);
            }
            if let Some(d) = num(v, "dir") {
                x.dir = d.rem_euclid(360.0);
            }
            r.shadow = Some(x);
        }
        if let Some(v) = &glow_props {
            let mut g = r.glow.clone().unwrap_or(turappt_model::style::Glow { color: default_glow_color(), radius: 5.0 });
            if let Some(c) = v.get("color").and_then(crate::cmd::color_value) {
                let a = g.color.alpha();
                g.color = with_alpha(c, a);
            }
            if let Some(t) = num(v, "transparency") {
                g.color = with_alpha(g.color.clone(), 1.0 - t.clamp(0.0, 1.0));
            }
            if let Some(radius) = num(v, "radius") {
                g.radius = radius.clamp(0.0, 150.0);
            }
            r.glow = (g.radius > 0.0).then_some(g);
        }
    })
}

/// A reflection variation for text: half transparent at the text, faded out after `size` of its
/// height, `dist` points below it.
fn text_reflection(size: f64, dist: f64) -> turappt_model::style::Reflection {
    turappt_model::style::Reflection { blur: 0.5, start_alpha: 0.5, end_alpha: 0.0, end_pos: size, dist, ..Default::default() }
}

/// Text Effects ▸ 3-D Format and 3-D Rotation for the text (`a:bodyPr`'s `a:scene3d` and
/// `a:sp3d`). Text with 3-D of its own is no longer kept flat; removing it keeps a Keep text flat.
pub(super) fn text_3d(s: &mut Session, p: &Value) -> Result<Value> {
    if !p.as_object().is_some_and(|o| !o.is_empty()) {
        return Err(bad("format.text3d", "give a 3-D setting (camera, depth, bevelTop…) or `reset`"));
    }
    let p = p.clone();
    format_body(s, &move |b| {
        use crate::cmd::three_d::{Shape3d, keeps_text_flat};
        let flat = keeps_text_flat(b.raw3d.as_deref());
        let mut s3 = b.raw3d.as_deref().map(Shape3d::parse).unwrap_or_default();
        if p.get("reset").and_then(Value::as_bool) == Some(true) {
            s3 = Shape3d::default();
        }
        s3.apply(&p);
        b.raw3d = s3.to_xml().or_else(|| flat.then(|| "<a:flatTx/>".to_string()));
    })
}

/// Format Shape ▸ Text Box ▸ Do not rotate text (`a:bodyPr upright`).
pub(super) fn upright(s: &mut Session, p: &Value) -> Result<Value> {
    let on = match p.get("on") {
        None | Some(Value::Null) => true,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(bad("format.upright", "`on` must be true or false")),
    };
    // Off is the file format's default: leave the attribute out.
    format_body(s, &move |b| b.upright = on.then_some(true))
}

/// Accent 1 at 60% transparency, PowerPoint's first glow variation.
fn default_glow_color() -> turappt_model::ColorRef {
    turappt_model::ColorRef::scheme(turappt_model::SchemeSlot::Accent1).with(turappt_color::ColorTransform::Alpha(40000))
}

pub(super) fn text_warp(s: &mut Session, p: &Value) -> Result<Value> {
    let preset = str_param(p, "preset").ok_or_else(|| bad("format.textWarp", "missing `preset`"))?;
    let clear = preset == "none" || preset == "textNoShape";
    if !clear && !turappt_geom::warp::is_supported(preset) {
        return Err(bad("format.textWarp", format!("unknown text transform `{preset}`")));
    }
    let adj = match p.get("adj") {
        None => Vec::new(),
        Some(Value::Array(arr)) => {
            if arr.len() > 8 {
                return Err(bad("format.textWarp", "at most 8 adjust values"));
            }
            let mut v = Vec::with_capacity(arr.len());
            for a in arr {
                let Some(n) = a.as_f64().filter(|n| n.is_finite()) else {
                    return Err(bad("format.textWarp", "adjust values must be finite numbers"));
                };
                v.push(n.clamp(-2.0e9, 2.0e9));
            }
            v
        }
        Some(_) => return Err(bad("format.textWarp", "`adj` must be an array of numbers")),
    };
    let stored = if clear { None } else { Some(preset.to_string()) };
    format_body(s, &|b| {
        b.warp.clone_from(&stored);
        b.warp_adj.clone_from(&adj);
    })
}

pub(super) fn case(s: &mut Session, p: &Value) -> Result<Value> {
    let mode = str_param(p, "mode").unwrap_or("cycle").to_string();
    let st = s.doc()?;
    if let Some(t) = st.selection.text.clone() {
        let (mut a, mut b) = t.ordered();
        let body = crate::cmd::text::body_of(st, &t).cloned().unwrap_or_default();
        let collapsed = a == b;
        if collapsed {
            // Shift+F3 with a bare caret changes the word it is in and puts the caret at its start.
            let (wa, wb) = ed::word_at(&body, a);
            let is_word = ed::text_range(&body, wa, wb).chars().any(char::is_alphanumeric);
            if !(is_word && wa.1 <= a.1 && a.1 < wb.1) {
                return ok();
            }
            (a, b) = (wa, wb);
        }
        let m = if mode == "cycle" { ed::next_case(&ed::text_range(&body, a, b)).to_string() } else { mode.clone() };
        crate::cmd::text::edit_text(s, move |body, t| {
            let last = body.paragraphs.len().saturating_sub(1);
            for pi in a.0..=b.0.min(last) {
                let Some(para) = body.paragraphs.get_mut(pi) else { continue };
                let n = para.char_len();
                let from = if pi == a.0 { a.1 } else { 0 };
                let to = if pi == b.0 { b.1 } else { n };
                let mut pos = 0;
                let mut pieces = Vec::new();
                for (ri, r) in para.runs.iter().enumerate() {
                    // Breaks and fields are read for context (a break ends a word) but not rewritten.
                    let len = r.char_len();
                    let rs = from.max(pos).saturating_sub(pos);
                    let re = to.min(pos + len).saturating_sub(pos);
                    if re > rs {
                        pieces.push((ri, rs, re));
                    }
                    pos += len;
                }
                let mids: Vec<String> = pieces
                    .iter()
                    .map(|&(ri, rs, re)| para.runs.get(ri).map(|r| r.content().chars().skip(rs).take(re - rs).collect()).unwrap_or_default())
                    .collect();
                let changed = ed::change_case_parts(&mids.iter().map(String::as_str).collect::<Vec<_>>(), &m);
                for (&(ri, rs, re), new) in pieces.iter().zip(changed) {
                    let Some(r) = para.runs.get_mut(ri).filter(|r| r.kind == turappt_model::text::RunKind::Text) else { continue };
                    let pre: String = r.text.chars().take(rs).collect();
                    let post: String = r.text.chars().skip(re).collect();
                    r.text = format!("{pre}{new}{post}");
                }
            }
            if collapsed {
                t.anchor = a;
                t.caret = a;
            }
        })?;
        return ok();
    }
    let mode = if mode == "cycle" {
        let all: String =
            st.selection.shapes.iter().filter_map(|id| st.shape(*id)).filter_map(|sh| sh.text.as_ref()).map(|t| t.text()).collect::<Vec<_>>().join(
                "
",
            );
        ed::next_case(&all).to_string()
    } else {
        mode
    };
    edit_shapes(s, &json!({}), "format.case", |sh| {
        if let Some(t) = sh.text.as_mut() {
            for para in &mut t.paragraphs {
                // Breaks and fields are read for context (a break ends a word) but not rewritten.
                let texts: Vec<&str> = para.runs.iter().map(|r| r.content()).collect();
                let changed = ed::change_case_parts(&texts, &mode);
                for (r, new) in para.runs.iter_mut().zip(changed) {
                    if r.kind == turappt_model::text::RunKind::Text {
                        r.text = new;
                    }
                }
            }
        }
        Ok(())
    })
}

#[cfg(test)]
#[path = "text_effects_tests.rs"]
mod tests;
