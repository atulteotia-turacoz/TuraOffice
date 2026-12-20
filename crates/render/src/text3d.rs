//! How a shape's text sits in 3-D and on a rotated shape: Format Shape ▸ Text Box ▸ Do not rotate
//! text (`a:bodyPr upright`), 3-D Rotation ▸ Keep text flat (`a:bodyPr/a:flatTx`), and the text's
//! own 3-D (`a:bodyPr/a:scene3d` and `a:sp3d`, Text Effects ▸ 3-D Format and 3-D Rotation).
//!
//! Approximations, as for shapes ([`crate::camera`], [`crate::bevel`]): the text's camera turns
//! it by the best affine fit, and its depth is drawn as copies of the letters stepped back along
//! the camera's depth axis, farthest first. The copies cover the top bevel's height, the depth and
//! the bottom bevel's height: the bevels' in the letters' colour lit by their profile's slope, the
//! depth's in the depth colour lit once for the sides (the copies are not inset along the bevel's
//! profile). The top bevel is a band inside each letter's outline as wide as the bevel, lit per
//! pixel by the profile's normal against the light rig and material, as on shapes; the contour is
//! a band round each letter (and round each depth copy) in the contour colour, behind the face.

use kurbo::{Affine, Shape as _, Vec2};
use turappt_color::Rgba;
use turappt_geom::Xfrm;
use turappt_model::Shape;
use turappt_model::resolve::{self, Ctx};

use crate::canvas::RenderContext;
use crate::opts::ParaState;
use crate::{bevel, camera, extrude, light};

/// The transform of a shape's text and the parts it is made of.
pub(crate) struct TextFrame {
    /// What the text is drawn with.
    pub m: Affine,
    /// The text's own 3-D: its camera, and `m` without that camera's turn (`m = pre * turn`).
    pub own: Option<(camera::Camera, Affine, Affine)>,
}

/// Whether the shape's text stays upright when the shape turns (Do not rotate text).
fn upright(s: &Shape) -> bool {
    s.text.as_ref().is_some_and(|t| t.body.upright == Some(true))
}

/// The shape's placement for its text: `x`, unturned when its text stays upright.
pub fn text_xfrm(x: &Xfrm, s: &Shape) -> Xfrm {
    if upright(s) { Xfrm { rot: 0.0, ..*x } } else { *x }
}

/// The transform of the text of shape `s` (`w` × `h`, placed by `x`) that the shape itself is drawn
/// with `m`: upright when it doesn't rotate with the shape, unturned by the shape's camera when it
/// is kept flat or has a 3-D scene of its own, then turned by that scene's camera.
pub(crate) fn frame(rctx: &Ctx, s: &Shape, x: &Xfrm, m: Affine, w: f64, h: f64) -> TextFrame {
    let shape_turn = crate::camera_turn(rctx, s, w, h).filter(|t| t.determinant().abs() > 1e-9);
    let body = resolve::body(rctx, s);
    let raw = body.raw3d.as_deref();
    let flat = raw.is_some_and(|r| r.contains("flatTx"));
    let own = raw
        .filter(|r| r.contains("scene3d"))
        .and_then(camera::from_raw)
        .and_then(|c| camera::affine(&c, w, h).filter(|t| t.determinant().abs() > 1e-9).map(|t| (c, t)));
    let mut base = match shape_turn {
        Some(t) => m * t.inverse(),
        None => m,
    };
    if upright(s) && x.rot != 0.0 {
        base = base * x.affine().inverse() * text_xfrm(x, s).affine();
    }
    match (own, shape_turn) {
        (Some((c, t)), _) => TextFrame { m: base * t, own: Some((c, base, t)) },
        (None, Some(t)) if !flat => TextFrame { m: base * t, own: None },
        _ => TextFrame { m: base, own: None },
    }
}

/// The text's own 3-D XML when it is drawn in 3-D at all (PowerPoint needs a scene for that).
fn own_raw(rctx: &Ctx, s: &Shape) -> Option<String> {
    resolve::body(rctx, s).raw3d.filter(|r| r.contains("scene3d"))
}

/// A copy of `l` for drawing in 3-D: no effects, decorations, gradient or dashes, each run in
/// `paint(run)` with `outline` (a contour band) or filled.
fn plain_copy(l: &turappt_text::TextLayout, paint: impl Fn(&turappt_text::GlyphRun) -> Rgba, outline: Option<f64>) -> turappt_text::TextLayout {
    let mut copy = l.clone();
    for run in &mut copy.runs {
        let c = paint(run);
        run.gradient = None;
        run.outline_dash = None;
        run.effects = None;
        match outline {
            Some(w) => {
                run.alpha = 0.0;
                run.outline = Some((c.with_alpha(255), w));
            }
            None => {
                run.color = c;
                run.alpha = 1.0;
                run.outline = None;
            }
        }
    }
    copy.decos.clear();
    copy
}

/// The lit normal, in the text's plane before the camera turns it, of the stepped copies `z`
/// points behind the face: the top bevel's side for the first `top` points (from facing the viewer
/// at the face to the profile's steepest at the outline), then the depth's side, then the bottom
/// bevel's (turning away from the viewer towards the back).
fn side_normal(z: f64, top: Option<&bevel::Bevel>, depth: f64, bottom: Option<&bevel::Bevel>) -> [f64; 3] {
    let tilt = |b: &bevel::Bevel, u: f64, back: bool| {
        let s = bevel::slope(&b.preset, u) * b.h / b.w.max(1e-6);
        let len = (s * s + 1.0).sqrt();
        [0.0, s / len, if back { -1.0 } else { 1.0 } / len]
    };
    let th = top.map_or(0.0, |b| b.h);
    match (top, bottom) {
        (Some(b), _) if z < th => tilt(b, 1.0 - z / th.max(1e-9), false),
        (_, Some(b)) if z > th + depth => tilt(b, ((z - th - depth) / b.h.max(1e-9)).clamp(0.0, 1.0), true),
        _ => [0.0, std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2],
    }
}

/// Draws what lies behind the letters of text with 3-D of its own: under a turned camera, its
/// depth (the top bevel's height, the extrusion and the bottom bevel's height) as the letters of
/// `l` stepped back along the camera's depth axis, farthest first, each lit for its part; then its
/// contour as a band round the letters (and round each depth copy) in the contour colour, lit as
/// facing the viewer. `fix` is what the text space adds to the frame (a group's child scale), `w` ×
/// `h` the shape's size, `units` the words and letters animated on their own.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_depth(
    ctx: &mut RenderContext,
    rctx: &Ctx,
    s: &Shape,
    l: &turappt_text::TextLayout,
    tr: kurbo::Rect,
    frame: &TextFrame,
    fix: Affine,
    paras: &[(usize, ParaState)],
    units: Option<&crate::text_units::GlyphUnits>,
    w: f64,
    h: f64,
) {
    let Some(raw) = own_raw(rctx, s) else { return };
    let lit = light::Lighting::from_raw(&raw);
    let contour = extrude::contour_from_raw(&raw);
    // The contour's colour on a run: its own, or the run's colour (Automatic).
    let contour_paint = |run: &turappt_text::GlyphRun| {
        let face = run.color.with_alpha(255);
        let c = contour.as_ref().and_then(|c| c.color.as_ref()).map_or(face, |k| rctx.color(k, Some(face)));
        lit.shade(c, [0.0, 0.0, 1.0])
    };
    let contour_copy = contour.as_ref().map(|c| plain_copy(l, contour_paint, Some(2.0 * c.width)));
    if let Some((cam, pre, turn)) = &frame.own {
        let top = bevel::from_raw(&raw).filter(|b| b.w > 0.0 && b.h > 0.0);
        let bottom = bevel::bottom_from_raw(&raw).filter(|b| b.h > 0.0);
        let ex = extrude::from_raw(&raw);
        let depth = ex.as_ref().map_or(0.0, |e| e.depth);
        let total = top.as_ref().map_or(0.0, |b| b.h) + depth + bottom.as_ref().map_or(0.0, |b| b.h);
        let back = extrude::back_offset(cam, total, w, h);
        let px = crate::geometry::scale_of(*pre) * back.hypot();
        if px.is_finite() && px > 0.25 {
            let face = l.runs.first().map_or(Rgba::rgb(0x80, 0x80, 0x80), |r| r.color.with_alpha(255));
            let depth_color = ex.as_ref().map_or(face, |e| extrude::side_color(rctx, e, Some(face)));
            let steps = (px / 1.5).ceil().clamp(2.0, 48.0) as usize;
            let at = |k: usize| {
                let t = k as f64 / steps as f64;
                *pre * Affine::translate(Vec2::new(back.x * t, back.y * t)) * *turn * fix
            };
            // The contour round the depth, behind all of it.
            if let Some(c) = &contour_copy {
                for k in (1..=steps).rev() {
                    crate::text_draw::draw_animated_layout(ctx, c, tr, at(k), paras, 0.0);
                }
            }
            for k in (1..=steps).rev() {
                let z = k as f64 / steps as f64 * total;
                let th = top.as_ref().map_or(0.0, |b| b.h);
                // The bevels are the letters' own colour; the depth between them the depth colour.
                let in_depth = z >= th && z <= th + depth;
                let n = camera::rotate(cam, side_normal(z, top.as_ref(), depth, bottom.as_ref()));
                let copy = plain_copy(l, |run| lit.shade(if in_depth { depth_color } else { run.color.with_alpha(255) }, n), None);
                crate::text_draw::draw_animated_layout(ctx, &copy, tr, at(k), paras, 0.0);
            }
        }
    }
    if let Some(c) = &contour_copy {
        crate::text_draw::draw_animated_layout_units(ctx, c, tr, frame.m * fix, paras, 0.0, units);
    }
}

/// Draws the top bevel of text with 3-D of its own over its letters (already drawn in `l` with
/// `m`): each letter's face and a band inside its outline as wide as the bevel, lit by the light
/// rig and material for the profile's normal (as [`bevel::draw`] lights a shape), and the text
/// outline stroked again over it. A 3-D text without a bevel has its face lit. Letters filled with
/// a gradient or drawn translucent get the band's light and shade as veils instead.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_bevel(
    ctx: &mut RenderContext,
    rctx: &Ctx,
    s: &Shape,
    l: &turappt_text::TextLayout,
    tr: kurbo::Rect,
    m: Affine,
    paras: &[(usize, ParaState)],
    units: Option<&crate::text_units::GlyphUnits>,
) {
    let Some(raw) = own_raw(rctx, s) else { return };
    let Some(bv) = bevel::from_raw(&raw) else { return };
    let para = |i: usize| paras.iter().find(|(p, _)| *p == i).map(|(_, s)| *s).unwrap_or_default();
    let m = crate::text_draw::text_transform(m, tr, l.rotation);
    for run in &l.runs {
        let ps = para(run.para);
        if run.alpha <= 0.0 || run.color.a == 0 || run.face.is_color() || !ps.visible || ps.opacity <= 0.001 {
            continue;
        }
        let k = run.size / run.face.upem.max(1.0);
        if !(k.is_finite() && k > 0.0) {
            continue;
        }
        // The glyphs are drawn in font units: the bevel too.
        let bv = bevel::Bevel { w: bv.w / k, h: bv.h / k, ..bv.clone() };
        let skew = if run.fake_italic { Affine::new([1.0, 0.0, -0.2, 1.0, 0.0, 0.0]) } else { Affine::IDENTITY };
        let solid = run.gradient.as_ref().is_none_or(|g| g.stops.is_empty());
        for (gi, (gid, x, y)) in run.glyphs.iter().enumerate() {
            let look = units.and_then(|u| u.look(run, gi));
            if look.is_some_and(|l| !l.visible || l.opacity <= 0.001) {
                continue;
            }
            let path = crate::text_draw::glyph(&run.face, *gid);
            if path.elements().is_empty() {
                continue;
            }
            let own = look.map_or(Affine::IDENTITY, |l| l.place(run, *gid, *x, *y));
            let at = m * Affine::translate(ps.offset) * own * crate::text_draw::glyph_place(run, *gid, *x, *y) * skew * Affine::scale(k);
            let opacity = ps.opacity * look.map_or(1.0, |l| l.opacity);
            let paint = look.map_or(run.color, |l| l.paint(run).0);
            let alpha = run.alpha * opacity * f64::from(paint.a) / 255.0;
            let (fill, a) = if solid && alpha >= 0.999 { (Some(paint), 1.0) } else { (None, alpha) };
            bevel::draw(ctx, &bv, fill, &path, path.bounding_box(), at, a);
            if let Some((oc, ow)) = run.outline {
                ctx.set_transform(at);
                ctx.set_paint(crate::color(oc, opacity));
                ctx.set_stroke(crate::text_draw::outline_stroke(run, ow / k, &path));
                ctx.stroke_path(&path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copies_turn_from_the_face_through_the_depth_to_the_back() {
        let b = |preset: &str| bevel::Bevel { w: 4.0, h: 4.0, preset: preset.into(), lighting: light::Lighting::from_raw("") };
        let (top, bottom) = (b("circle"), b("angle"));
        // Just behind the face the round top bevel faces the viewer; at the outline it is steep.
        let near = side_normal(0.01, Some(&top), 10.0, Some(&bottom));
        let far = side_normal(3.99, Some(&top), 10.0, Some(&bottom));
        assert!(near[2] > 0.99 && far[1] > 0.9, "{near:?} {far:?}");
        // The depth's side; then the bottom bevel faces away.
        assert_eq!(side_normal(8.0, Some(&top), 10.0, Some(&bottom)), [0.0, std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2]);
        assert!(side_normal(16.0, Some(&top), 10.0, Some(&bottom))[2] < 0.0);
        assert!(side_normal(1.0, None, 10.0, None)[2] > 0.0);
    }
}
