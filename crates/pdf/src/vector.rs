//! A slide's [`Recording`] replayed as PDF vector graphics: paths, gradients and pictures, so the
//! page stays sharp at any zoom. Effects the renderer can only draw as pixels (shadows, glows, soft
//! edges) arrive as pictures in the recording and are placed as such.

use std::collections::HashMap;

use craft_pdf::write::backend as krilla;
use krilla::color::rgb;
use krilla::geom::{Size, Transform};
use krilla::image::Image;
use krilla::num::NormalizedF32;
use krilla::paint::{
    Fill, FillRule, LineCap, LineJoin, LinearGradient, Paint, Pattern, RadialGradient, SpreadMethod, Stop, Stroke, StrokeDash, SweepGradient,
};
use krilla::surface::Surface;
use kurbo::{Affine, Cap, Join};
use turappt_render::canvas::{Blend, Color, Op, Paint as RecPaint, Picture, Recording, Spread};

use super::{tf, to_path};

/// Pictures already handed to the writer, by [`Picture::id`]: a picture shared by many slides
/// (a logo on the master) is converted and stored once.
#[derive(Default)]
pub(crate) struct Pictures(HashMap<(usize, bool), Image>);

impl Pictures {
    fn image(&mut self, p: &Picture, grey: bool) -> Image {
        self.0
            .entry((p.id(), grey))
            .or_insert_with(|| {
                let mut px = p.rgba8();
                if grey {
                    super::to_grey(&mut px);
                }
                Image::from_rgba8(px, p.width(), p.height())
            })
            .clone()
    }
}

/// Luma weights PowerPoint's Grayscale uses (as [`super::to_grey`]).
fn grey_of(c: Color) -> Color {
    let y = (c[0] * 77.0 + c[1] * 151.0 + c[2] * 28.0) / 256.0;
    [y, y, y, c[3]]
}

fn unit(v: f32) -> NormalizedF32 {
    NormalizedF32::new(if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }).unwrap_or(NormalizedF32::ONE)
}

fn byte(v: f32) -> u8 {
    (unit(v).get() * 255.0).round() as u8
}

fn rgb_of(c: Color) -> rgb::Color {
    rgb::Color::new(byte(c[0]), byte(c[1]), byte(c[2]))
}

fn stops(stops: &[(f32, Color)], grey: bool) -> Vec<Stop> {
    stops
        .iter()
        .map(|&(offset, c)| {
            let c = if grey { grey_of(c) } else { c };
            Stop { offset: unit(offset), color: rgb_of(c).into(), opacity: unit(c[3]) }
        })
        .collect()
}

fn spread(s: Spread) -> SpreadMethod {
    match s {
        Spread::Pad => SpreadMethod::Pad,
        Spread::Repeat => SpreadMethod::Repeat,
        Spread::Reflect => SpreadMethod::Reflect,
    }
}

fn blend(b: Blend) -> krilla::blend::BlendMode {
    use krilla::blend::BlendMode as B;
    match b {
        Blend::Normal => B::Normal,
        Blend::Multiply => B::Multiply,
        Blend::Screen => B::Screen,
        Blend::Overlay => B::Overlay,
        Blend::Darken => B::Darken,
        Blend::Lighten => B::Lighten,
        Blend::ColorDodge => B::ColorDodge,
        Blend::ColorBurn => B::ColorBurn,
        Blend::HardLight => B::HardLight,
        Blend::SoftLight => B::SoftLight,
        Blend::Difference => B::Difference,
        Blend::Exclusion => B::Exclusion,
        Blend::Hue => B::Hue,
        Blend::Saturation => B::Saturation,
        Blend::Color => B::Color,
        Blend::Luminosity => B::Luminosity,
    }
}

/// A PDF paint for `paint` in the user space `paint_transform` maps from, with its opacity; `None`
/// for a picture, which is drawn as an image instead (unless it tiles).
fn paint_of(s: &mut Surface, pictures: &mut Pictures, paint: &RecPaint, paint_transform: Affine, grey: bool) -> Option<(Paint, NormalizedF32)> {
    let transform = tf(paint_transform);
    Some(match paint {
        RecPaint::Solid(c) => {
            let c = if grey { grey_of(*c) } else { *c };
            (rgb_of(c).into(), unit(c[3]))
        }
        RecPaint::Linear { start, end, stops: st, spread: sp } => (
            LinearGradient {
                x1: start.x as f32,
                y1: start.y as f32,
                x2: end.x as f32,
                y2: end.y as f32,
                transform,
                spread_method: spread(*sp),
                stops: stops(st, grey),
                anti_alias: true,
            }
            .into(),
            NormalizedF32::ONE,
        ),
        RecPaint::Radial { start_center, start_radius, end_center, end_radius, stops: st, spread: sp } => (
            RadialGradient {
                fx: start_center.x as f32,
                fy: start_center.y as f32,
                fr: *start_radius,
                cx: end_center.x as f32,
                cy: end_center.y as f32,
                cr: *end_radius,
                transform,
                spread_method: spread(*sp),
                stops: stops(st, grey),
                anti_alias: true,
            }
            .into(),
            NormalizedF32::ONE,
        ),
        RecPaint::Sweep { center, start_angle, end_angle, stops: st, spread: sp } => (
            SweepGradient {
                cx: center.x as f32,
                cy: center.y as f32,
                start_angle: *start_angle,
                end_angle: *end_angle,
                transform,
                spread_method: spread(*sp),
                stops: stops(st, grey),
                anti_alias: true,
            }
            .into(),
            NormalizedF32::ONE,
        ),
        RecPaint::Image { picture, repeat: true, alpha } => {
            let image = pictures.image(picture, grey);
            let size = Size::from_wh(picture.width() as f32, picture.height() as f32)?;
            let mut builder = s.stream_builder();
            let mut tile = builder.surface();
            tile.draw_image(image, size);
            tile.finish();
            let stream = builder.finish();
            (Pattern { stream, transform, width: size.width(), height: size.height() }.into(), unit(*alpha))
        }
        RecPaint::Image { repeat: false, .. } => return None,
    })
}

/// A picture `paint` filling `path` (both under the current transform), clipped to the path.
fn fill_with_picture(s: &mut Surface, pictures: &mut Pictures, path: &krilla::geom::Path, rule: FillRule, paint: &RecPaint, at: Affine, grey: bool) {
    let RecPaint::Image { picture, alpha, .. } = paint else { return };
    let Some(size) = Size::from_wh(picture.width() as f32, picture.height() as f32) else { return };
    s.push_clip_path(path, &rule);
    s.push_transform(&tf(at));
    s.push_opacity(unit(*alpha));
    s.draw_image(pictures.image(picture, grey), size);
    s.pop();
    s.pop();
    s.pop();
}

fn stroke_of(k: &kurbo::Stroke, paint: Paint, opacity: NormalizedF32) -> Stroke {
    let dash = (!k.dash_pattern.is_empty())
        .then(|| StrokeDash { array: k.dash_pattern.iter().map(|&d| d.max(0.0) as f32).collect(), offset: k.dash_offset as f32 });
    Stroke {
        paint,
        width: k.width as f32,
        miter_limit: k.miter_limit.max(1.0) as f32,
        line_cap: match k.start_cap {
            Cap::Butt => LineCap::Butt,
            Cap::Round => LineCap::Round,
            Cap::Square => LineCap::Square,
        },
        line_join: match k.join {
            Join::Bevel => LineJoin::Bevel,
            Join::Miter => LineJoin::Miter,
            Join::Round => LineJoin::Round,
        },
        opacity,
        dash,
    }
}

/// Draws `rec` with output pixels mapped to the page by `view`; `grey` draws it in shades of grey.
pub(crate) fn draw(s: &mut Surface, pictures: &mut Pictures, rec: &Recording, view: Affine, grey: bool) {
    s.push_transform(&tf(view));
    // How many surface pushes each open layer made.
    let mut layers: Vec<usize> = Vec::new();
    for op in &rec.ops {
        match op {
            Op::Fill { path, transform, even_odd, paint, paint_transform } => {
                let Some(p) = to_path(path) else { continue };
                let rule = if *even_odd { FillRule::EvenOdd } else { FillRule::NonZero };
                s.push_transform(&tf(*transform));
                match paint_of(s, pictures, paint, *paint_transform, grey) {
                    Some((paint, opacity)) => {
                        s.set_stroke(None);
                        s.set_fill(Some(Fill { paint, opacity, rule }));
                        s.draw_path(&p);
                    }
                    None => fill_with_picture(s, pictures, &p, rule, paint, *paint_transform, grey),
                }
                s.pop();
            }
            Op::Stroke { path, transform, stroke, paint, paint_transform } => {
                let Some(p) = to_path(path) else { continue };
                s.push_transform(&tf(*transform));
                match paint_of(s, pictures, paint, *paint_transform, grey) {
                    Some((paint, opacity)) => {
                        s.set_fill(None);
                        s.set_stroke(Some(stroke_of(stroke, paint, opacity)));
                        s.draw_path(&p);
                        s.set_stroke(None);
                    }
                    None => {
                        // A picture along a line: its outline filled with the picture.
                        let outline = kurbo::stroke(path.iter(), stroke, &kurbo::StrokeOpts::default(), 0.1);
                        if let Some(o) = to_path(&outline) {
                            fill_with_picture(s, pictures, &o, FillRule::NonZero, paint, *paint_transform, grey);
                        }
                    }
                }
                s.pop();
            }
            Op::Push { clip, blend: b, opacity } => {
                let mut pushes = 0;
                if let Some((path, even_odd)) = clip
                    && let Some(p) = to_path(path)
                {
                    s.push_clip_path(&p, if *even_odd { &FillRule::EvenOdd } else { &FillRule::NonZero });
                    pushes += 1;
                }
                if *b != Blend::Normal {
                    s.push_blend_mode(blend(*b));
                    s.push_isolated();
                    pushes += 2;
                }
                if *opacity < 1.0 {
                    s.push_opacity(unit(*opacity));
                    pushes += 1;
                }
                layers.push(pushes);
            }
            Op::Pop => {
                for _ in 0..layers.pop().unwrap_or(0) {
                    s.pop();
                }
            }
            Op::Picture { picture, at } => {
                let Some(size) = Size::from_wh(picture.width() as f32, picture.height() as f32) else { continue };
                s.push_transform(&Transform::from_translate(at.x as f32, at.y as f32));
                s.draw_image(pictures.image(picture, grey), size);
                s.pop();
            }
        }
    }
    for pushes in layers.into_iter().rev() {
        for _ in 0..pushes {
            s.pop();
        }
    }
    s.set_fill(None);
    s.pop();
}
