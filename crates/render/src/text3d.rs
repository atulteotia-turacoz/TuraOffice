//! How a shape's text sits in 3-D and on a rotated shape: Format Shape ▸ Text Box ▸ Do not rotate
//! text (`a:bodyPr upright`), 3-D Rotation ▸ Keep text flat (`a:bodyPr/a:flatTx`), and the text's
//! own 3-D (`a:bodyPr/a:scene3d` and `a:sp3d`, Text Effects ▸ 3-D Format and 3-D Rotation).
//!
//! Approximations, as for shapes ([`crate::camera`]): the text's camera turns it by the best
//! affine fit, and its depth is drawn as copies of the letters stepped back along the camera's
//! depth axis in the depth colour, lit once for the sides. Bevels and contours on text are not
//! drawn.

use kurbo::{Affine, Vec2};
use turappt_color::Rgba;
use turappt_geom::Xfrm;
use turappt_model::Shape;
use turappt_model::resolve::{self, Ctx};

use crate::canvas::RenderContext;
use crate::opts::ParaState;
use crate::{camera, extrude, light};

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

/// Draws the depth of text with 3-D of its own: the letters of `l` stepped back along the camera's
/// depth axis, farthest first, in the depth colour (or the first run's) lit as a side. `fix` is
/// what the text space adds to the frame (a group's child scale), `w` × `h` the shape's size.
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
    w: f64,
    h: f64,
) {
    let Some((cam, pre, turn)) = &frame.own else { return };
    let body = resolve::body(rctx, s);
    let Some(raw) = body.raw3d.as_deref() else { return };
    let Some(ex) = extrude::from_raw(raw) else { return };
    let back = extrude::back_offset(cam, ex.depth, w, h);
    let px = crate::geometry::scale_of(*pre) * back.hypot();
    if !(px.is_finite() && px > 0.25) {
        return;
    }
    let face = l.runs.first().map_or(Rgba::rgb(0x80, 0x80, 0x80), |r| r.color.with_alpha(255));
    let base = extrude::side_color(rctx, &ex, Some(face));
    let lit = light::Lighting::from_raw(raw);
    // A side under the letters, facing down and towards the viewer, as the camera sees it.
    let side = lit.shade(base, camera::rotate(cam, [0.0, std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2]));
    let mut copy = l.clone();
    for run in &mut copy.runs {
        run.color = side;
        run.alpha = 1.0;
        run.gradient = None;
        run.outline = None;
        run.outline_dash = None;
        run.effects = None;
    }
    copy.decos.clear();
    let steps = (px / 1.5).ceil().clamp(2.0, 48.0) as usize;
    for k in (1..=steps).rev() {
        let t = k as f64 / steps as f64;
        let m = *pre * Affine::translate(Vec2::new(back.x * t, back.y * t)) * *turn * fix;
        crate::text_draw::draw_animated_layout(ctx, &copy, tr, m, paras, 0.0);
    }
}
