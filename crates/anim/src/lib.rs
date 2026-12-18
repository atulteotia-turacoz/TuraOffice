//! Slide show timing for TuraPPT.
//!
//! - [`Timeline`]: a slide's animation list grouped into click steps, with per-shape (and
//!   per-paragraph) [`AnimState`] at any point of the show.
//! - [`transition_layers`]: a slide transition frame as textured quads of the old/new slide images.
//! - [`morph_frame`]: a Morph transition frame (shapes matched by [`morph_pairs`], moved by
//!   [`morph_xfrm`]).
//! - [`ShowState`]: slide show navigation (hidden slides, custom shows, loop, timings), what was
//!   played on each visited slide, and what a click does ([`ShowState::click`]).
//!
//! Pure logic: no rendering, no UI toolkit. Every function accepts hostile numbers (NaN, huge or
//! negative times) and never panics.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

mod easing;
mod effects;
mod interact;
mod mask;
mod mesh;
mod morph;
mod path;
mod show;
mod timeline;
mod transition;
mod transition_fx;
mod transition_geom;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_effects;
#[cfg(test)]
mod tests_interact;
#[cfg(test)]
mod transition_tests;

use serde::{Deserialize, Serialize};
pub use turappt_model::Rgba;

pub use easing::ease;
pub use effects::desaturate_color;
pub use interact::{Click, HitShape, Target};
pub use mask::{Mask, MaskKind};
pub use mesh::{MeshVertex, layer_mesh};
pub use morph::{MorphFrame, MorphPath, MorphText, morph_crop, morph_frame, morph_pairs, morph_xfrm};
pub use path::{MotionPath, default_path};
pub use show::{LinkJump, ShowAction, ShowState, looping, safe_url, show_order};
pub use timeline::{EffectTiming, Sequence, StepStamp, Timeline, TriggerPlay, UnitState};
pub use transition::{DEFAULT_ASPECT, Layer, Source, transition_frame, transition_layers, uses_slide_parts};

/// Animation state of one shape (or one paragraph of a shape's text) at one moment of the show.
///
/// Same meaning as the renderer's `ShapeState`: translation in points, scale and rotation (degrees)
/// around the shape's centre, a reveal clip in shape-local unit space `[l, t, r, b]`, and a fill
/// colour override or a reduction in the saturation of text colours.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimState {
    pub visible: bool,
    pub opacity: f64,
    pub offset_x: f64,
    pub offset_y: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub rotate: f64,
    pub clip: Option<[f64; 4]>,
    pub tint: Option<Rgba>,
    #[serde(default)]
    pub text_desaturation: f64,
    /// A reveal shape on top of `clip` (circle, plus, wedge, wheel, blinds…), see [`Mask`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<Mask>,
    /// The text's colour moving toward a colour: (colour, share of the way from each run's own
    /// colour). Font Color, Brush Color and Grow With Color act on the letters, not the fill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_color: Option<(Rgba, f64)>,
    /// The text drawn bold (from 0.5): Bold Reveal and Bold Flash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_bold: Option<f64>,
}

impl Default for AnimState {
    fn default() -> Self {
        AnimState {
            visible: true,
            opacity: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotate: 0.0,
            clip: None,
            tint: None,
            text_desaturation: 0.0,
            mask: None,
            text_color: None,
            text_bold: None,
        }
    }
}

impl AnimState {
    /// A hidden state.
    pub fn hidden() -> Self {
        AnimState { visible: false, ..Default::default() }
    }
    /// Is this the identity (nothing to apply)?
    pub fn is_identity(&self) -> bool {
        *self == AnimState::default()
    }
    /// Apply `d` on top of `self`: opacities and scales multiply, offsets and rotations add, clips
    /// intersect, a tint replaces.
    pub fn compose(&self, d: &AnimState) -> AnimState {
        let clip = match (self.clip, d.clip) {
            (Some(a), Some(b)) => Some([a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]),
            (a, None) => a,
            (None, b) => b,
        };
        AnimState {
            visible: self.visible && d.visible,
            opacity: self.opacity * d.opacity,
            offset_x: self.offset_x + d.offset_x,
            offset_y: self.offset_y + d.offset_y,
            scale_x: self.scale_x * d.scale_x,
            scale_y: self.scale_y * d.scale_y,
            rotate: self.rotate + d.rotate,
            clip,
            tint: d.tint.or(self.tint),
            text_desaturation: self.text_desaturation + (1.0 - self.text_desaturation) * d.text_desaturation,
            // Two reveal shapes at once can't be intersected as polygons: the later effect's wins.
            mask: d.mask.or(self.mask),
            text_color: d.text_color.or(self.text_color),
            text_bold: d.text_bold.or(self.text_bold),
        }
    }
    /// Replace any non-finite number with its neutral value and clamp opacity and clip.
    pub fn sanitized(mut self) -> AnimState {
        let f = |v: f64, d: f64| if v.is_finite() { v } else { d };
        self.opacity = f(self.opacity, 1.0).clamp(0.0, 1.0);
        self.text_desaturation = f(self.text_desaturation, 0.0).clamp(0.0, 1.0);
        self.offset_x = f(self.offset_x, 0.0);
        self.offset_y = f(self.offset_y, 0.0);
        self.scale_x = f(self.scale_x, 1.0);
        self.scale_y = f(self.scale_y, 1.0);
        self.rotate = f(self.rotate, 0.0);
        self.clip = self.clip.map(|c| {
            let l = f(c[0], 0.0).clamp(0.0, 1.0);
            let t = f(c[1], 0.0).clamp(0.0, 1.0);
            let r = f(c[2], 1.0).clamp(0.0, 1.0);
            let b = f(c[3], 1.0).clamp(0.0, 1.0);
            [l, t, r.max(l), b.max(t)]
        });
        self.text_color = self.text_color.map(|(c, a)| (c, f(a, 0.0).clamp(0.0, 1.0)));
        self.text_bold = self.text_bold.map(|b| f(b, 0.0).clamp(0.0, 1.0));
        // A reveal that shows everything is no reveal.
        self.mask = self.mask.map(Mask::sanitized).filter(|m| m.progress < 1.0);
        self
    }
}

impl AnimState {
    /// What a word or letter does on top of `body`, the state of its shape (or paragraph) under the
    /// same effect: the difference of their moves, turns and sizes, the share of the opacity left,
    /// and its own text colour and weight. Reveal clips and masks stay with the shape.
    pub fn relative_to(&self, body: &AnimState) -> AnimState {
        let ratio = |x: f64, y: f64| if y.abs() > 1e-6 { x / y } else { 1.0 };
        let per = |y: f64| if y.abs() > 1e-6 { y } else { 1.0 };
        AnimState {
            visible: self.visible,
            opacity: if body.opacity > 1e-6 { (self.opacity / body.opacity).clamp(0.0, 1.0) } else { self.opacity },
            offset_x: (self.offset_x - body.offset_x) / per(body.scale_x),
            offset_y: (self.offset_y - body.offset_y) / per(body.scale_y),
            scale_x: ratio(self.scale_x, body.scale_x),
            scale_y: ratio(self.scale_y, body.scale_y),
            rotate: self.rotate - body.rotate,
            clip: None,
            tint: None,
            text_desaturation: 0.0,
            mask: None,
            // A unit that hasn't started yet keeps the text's own colour and weight.
            text_color: self.text_color.or(body.text_color.map(|(c, _)| (c, 0.0))),
            text_bold: self.text_bold.or(body.text_bold.map(|_| 0.0)),
        }
        .sanitized()
    }
}

/// Clamp a hostile number into `[lo, hi]`, mapping NaN to `nan`.
pub(crate) fn clampf(v: f64, lo: f64, hi: f64, nan: f64) -> f64 {
    if v.is_nan() { nan } else { v.clamp(lo, hi) }
}
