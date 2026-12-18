//! Evaluation of one animation effect at a progress value.

use std::f64::consts::PI;

use turappt_model::{AnimClass, Rgba, Xfrm};

use crate::AnimState;
use crate::easing::{bounce_out, ease, smooth};
use crate::mask::{Mask, MaskKind};
use crate::path::{MotionPath, default_path};

/// Everything an effect needs besides its progress.
#[derive(Clone, Debug)]
pub(crate) struct EffectSpec {
    pub class: AnimClass,
    /// Base effect id (exit ids mapped to their entrance counterpart).
    pub effect: String,
    pub option: String,
    pub accel: f64,
    pub decel: f64,
    pub bounce: f64,
    pub amount: Option<f64>,
    pub color: Option<Rgba>,
    pub path: Option<MotionPath>,
    /// The shape shows text (a text box, or a text body with content as in a title or body
    /// placeholder or an autoshape), so Desaturate grays the text.
    pub has_text: bool,
    /// A shape other than a text box with a solid fill of its own, which Desaturate grays even
    /// when it shows text. A text box keeps its fill.
    pub grays_own_fill: bool,
    /// Shape box in points (sanitized).
    pub xf: Xfrm,
    pub slide_w: f64,
    pub slide_h: f64,
}

/// Map an exit effect id to the entrance effect it mirrors.
pub(crate) fn exit_base(effect: &str) -> &str {
    match effect {
        "disappear" => "appear",
        "fadeOut" => "fade",
        "flyOut" => "fly",
        "floatOut" => "float",
        "splitOut" => "split",
        "wipeOut" => "wipe",
        "shapeOut" => "shape",
        "wheelOut" => "wheel",
        "randomBarsOut" => "randomBars",
        "shrinkTurn" => "grow",
        "zoomOut" => "zoom",
        "swivelOut" => "swivel",
        "bounceOut" => "bounce",
        "dissolveOut" => "dissolve",
        "blindsOut" => "blinds",
        "boxOut" => "box",
        "checkerboardOut" => "checkerboard",
        "diamondOut" => "diamond",
        "peekOut" => "peek",
        "stripsOut" => "strips",
        "sinkDown" => "rise",
        "spinnerOut" => "spinner",
        "contract" => "expand",
        "plusOut" => "plus",
        "wedgeOut" => "wedge",
        "basicZoomOut" => "basicZoom",
        "centerRevolveOut" => "centerRevolve",
        "collapse" => "compress",
        "stretchy" => "stretch",
        "basicSwivelOut" => "basicSwivel",
        "boomerangOut" => "boomerang",
        "creditsOut" => "credits",
        "curveDown" => "curveUp",
        "flipOut" => "flip",
        "floatEffectOut" => "floatEffect",
        "pinwheelOut" => "pinwheel",
        "spiralOut" => "spiralIn",
        "whipOut" => "whip",
        "dropOut" => "drop",
        other => other,
    }
}

/// Emphasis effects whose end state persists after they finish (PowerPoint keeps the spun angle,
/// the new size, the new colour and transparency).
pub(crate) fn emphasis_persists(effect: &str) -> bool {
    matches!(
        effect,
        "spin"
            | "growShrink"
            | "desaturate"
            | "darken"
            | "lighten"
            | "transparency"
            | "objectColor"
            | "complementaryColor"
            | "lineColor"
            | "fillColor"
            | "fontColor"
            | "complementaryColor2"
            | "contrastingColor"
            | "growWithColor"
            | "brushColor"
    )
}

fn uses_default_smoothing(effect: &str) -> bool {
    matches!(effect, "fly" | "float" | "rise" | "peek" | "lines" | "arcs" | "turns" | "shapes" | "loops" | "customPath")
        || turappt_model::anim::preset_path(effect).is_some()
}

impl EffectSpec {
    /// Eased progress.
    pub fn eased(&self, p: f64) -> f64 {
        if self.accel <= 0.0 && self.decel <= 0.0 && self.bounce <= 0.0 && uses_default_smoothing(&self.effect) {
            smooth(p)
        } else {
            ease(p, self.accel, self.decel, self.bounce)
        }
    }

    /// The state delta at linear progress `p` (0..1) while the effect plays. `cur` is the shape's
    /// current fill colour (for colour emphasis).
    pub fn eval(&self, p: f64, cur: Rgba) -> AnimState {
        let p = crate::clampf(p, 0.0, 1.0, 0.0);
        let s = match self.class {
            AnimClass::Entrance => self.entrance(p, false),
            AnimClass::Exit => self.entrance(1.0 - p, true),
            AnimClass::Emphasis => self.emphasis(p, cur),
            AnimClass::Path => self.motion(p),
            AnimClass::Media => AnimState::default(),
        };
        s.sanitized()
    }

    /// The state the effect leaves behind once done.
    pub fn end_state(&self, cur: Rgba) -> AnimState {
        match self.class {
            AnimClass::Entrance | AnimClass::Media => AnimState::default(),
            AnimClass::Exit => AnimState::hidden(),
            AnimClass::Emphasis if emphasis_persists(&self.effect) => self.emphasis(1.0, cur).sanitized(),
            AnimClass::Emphasis => AnimState::default(),
            AnimClass::Path => self.motion(1.0).sanitized(),
        }
    }

    fn entrance(&self, p: f64, exit: bool) -> AnimState {
        let e = self.eased(p);
        let q = 1.0 - e;
        let o = self.option.as_str();
        let Xfrm { x, y, w, h, .. } = self.xf;
        let (sw, sh) = (self.slide_w, self.slide_h);
        let mut st = AnimState::default();
        let center_clip = |f: f64, horz: bool, vert: bool| {
            let f = f.clamp(0.0, 1.0) / 2.0;
            let (l, r) = if horz { (0.5 - f, 0.5 + f) } else { (0.0, 1.0) };
            let (t, b) = if vert { (0.5 - f, 0.5 + f) } else { (0.0, 1.0) };
            Some([l, t, r, b])
        };
        match self.effect.as_str() {
            "appear" => st.visible = p > 0.0,
            "fade" => st.opacity = e,
            "dissolve" => st.mask = Some(Mask::new(MaskKind::Dissolve, e)),
            "randomBars" => st.mask = Some(Mask::new(MaskKind::RandomBars { horizontal: o != "vert" }, e)),
            "blinds" => st.mask = Some(Mask::new(MaskKind::Blinds { horizontal: o != "vert" }, e)),
            "checkerboard" => st.mask = Some(Mask::new(MaskKind::Checkerboard { down: o == "down" }, e)),
            "wheel" => st.mask = Some(Mask::new(MaskKind::Wheel { spokes: o.parse().unwrap_or(1) }, e)),
            "wedge" => st.mask = Some(Mask::new(MaskKind::Wedge, e)),
            "fly" => {
                let o = if o.is_empty() { "b" } else { o };
                if o.contains('l') {
                    st.offset_x = -(x + w) * q;
                }
                if o.contains('r') {
                    st.offset_x = (sw - x) * q;
                }
                if o.contains('t') {
                    st.offset_y = -(y + h) * q;
                }
                if o.contains('b') {
                    st.offset_y = (sh - y) * q;
                }
            }
            "float" | "rise" => {
                // Float Up enters from below and leaves upward; Float Down the reverse.
                let down = o == "d";
                let dir = if down { -1.0 } else { 1.0 };
                let dir = if exit { -dir } else { dir };
                st.offset_y = dir * 0.1 * sh * q;
                st.opacity = e;
            }
            "split" => {
                let horz = o.starts_with("horz");
                if o.ends_with("In") {
                    // The two edges close in on the middle.
                    st.mask = Some(Mask::new(MaskKind::Split { horizontal: horz, inward: true }, e));
                } else {
                    st.clip = if horz { center_clip(e, false, true) } else { center_clip(e, true, false) };
                }
            }
            "wipe" => {
                st.clip = Some(match o {
                    "l" => [0.0, 0.0, e, 1.0],
                    "t" => [0.0, 0.0, 1.0, e],
                    "r" => [1.0 - e, 0.0, 1.0, 1.0],
                    _ => [0.0, 1.0 - e, 1.0, 1.0],
                });
            }
            "shape" | "circle" | "box" | "diamond" | "plus" => {
                // Shape's options name the shape and the way it goes ("circleIn"); the others' just
                // the way ("in"). In closes from the edges toward the middle; Out opens from it.
                let inward = o.ends_with("In") || o == "in";
                let name = if self.effect == "shape" { o.trim_end_matches("In").trim_end_matches("Out") } else { self.effect.as_str() };
                let kind = match name {
                    "box" => MaskKind::Box { inward },
                    "diamond" => MaskKind::Diamond { inward },
                    "plus" => MaskKind::Plus { inward },
                    _ => MaskKind::Circle { inward },
                };
                st.mask = Some(Mask::new(kind, e));
            }
            "grow" => {
                st.scale_x = e;
                st.scale_y = e;
                st.rotate = -90.0 * q;
                st.opacity = e;
            }
            "zoom" => {
                // Object Center grows in place; Slide Center grows out of the slide's middle.
                // ("out" is an older documents' Zoom, shrinking from four times the size.)
                let s = if o == "out" { 1.0 + 3.0 * q } else { e };
                st.scale_x = s;
                st.scale_y = s;
                st.opacity = e;
                if o == "slideCenter" {
                    st.offset_x = (sw / 2.0 - (x + w / 2.0)) * q;
                    st.offset_y = (sh / 2.0 - (y + h / 2.0)) * q;
                }
            }
            // Drop leaves tilting and falling off the bottom of the slide.
            "drop" if exit => {
                let t = 1.0 - p;
                st.rotate = 45.0 * t;
                st.offset_y = (sh - y) * t * t;
            }
            // Drop falls in from a slide above, tilted, swings level and bounces once.
            "drop" => {
                st.offset_y = -drop_fall(p) * sh;
                st.rotate = drop_tilt(p);
            }
            "swivel" => {
                let s = e * (q * 2.5 * PI).cos();
                if o == "vert" {
                    st.scale_y = s;
                } else {
                    st.scale_x = s;
                }
                st.opacity = e.min(1.0);
            }
            "bounce" => {
                let b = bounce_out(p);
                st.offset_y = -(0.25 * sh) * (1.0 - b);
                st.offset_x = -0.1 * sw * (1.0 - p);
                st.opacity = (p * 4.0).min(1.0);
            }
            "peek" => match o {
                "l" => {
                    st.offset_x = -w * q;
                    st.clip = Some([q, 0.0, 1.0, 1.0]);
                }
                "r" => {
                    st.offset_x = w * q;
                    st.clip = Some([0.0, 0.0, e, 1.0]);
                }
                "t" => {
                    st.offset_y = -h * q;
                    st.clip = Some([0.0, q, 1.0, 1.0]);
                }
                _ => {
                    st.offset_y = h * q;
                    st.clip = Some([0.0, 0.0, 1.0, e]);
                }
            },
            "strips" => {
                // A diagonal wipe from the corner opposite the direction it moves in.
                let (right, bottom) = match o {
                    "ru" => (false, true),
                    "ld" => (true, false),
                    "rd" => (false, false),
                    _ => (true, true),
                };
                st.mask = Some(Mask::new(MaskKind::Strips { right, bottom }, e));
            }
            "expand" => {
                st.scale_x = 0.3 + 0.7 * e;
                st.opacity = e;
            }
            "spinner" => {
                st.rotate = 360.0 * q;
                st.scale_x = 0.5 + 0.5 * e;
                st.scale_y = 0.5 + 0.5 * e;
                st.opacity = e;
            }
            "basicZoom" => {
                // From nothing, from four times the size, or a little smaller or larger; two
                // options start at the slide's centre or below its bottom edge.
                let s = match o {
                    "out" | "outBottom" => 1.0 + 3.0 * q,
                    "inSlightly" => 1.0 - 0.3 * q,
                    "outSlightly" => 1.0 + 0.3 * q,
                    _ => e,
                };
                st.scale_x = s;
                st.scale_y = s;
                if o == "inCenter" {
                    st.offset_x = (sw / 2.0 - (x + w / 2.0)) * q;
                    st.offset_y = (sh / 2.0 - (y + h / 2.0)) * q;
                }
                if o == "outBottom" {
                    st.offset_y = (sh - y + h) * q;
                }
            }
            "centerRevolve" => {
                // Round a point below the shape into place.
                let a = PI * q;
                st.offset_x = -0.6 * w * a.sin();
                st.offset_y = 0.6 * h * (1.0 - a.cos());
                st.opacity = e;
            }
            "compress" => {
                st.scale_x = 1.0 + q;
                st.opacity = e;
            }
            "stretch" => match o {
                "t" | "b" => {
                    st.scale_y = e;
                    st.offset_y = if o == "t" { -h / 2.0 * q } else { h / 2.0 * q };
                }
                "l" | "r" => {
                    st.scale_x = e;
                    st.offset_x = if o == "l" { -w / 2.0 * q } else { w / 2.0 * q };
                }
                _ => st.scale_x = e,
            },
            "basicSwivel" => {
                let s = (2.5 * PI * q).cos();
                if o == "vert" {
                    st.scale_y = s;
                } else {
                    st.scale_x = s;
                }
            }
            "boomerang" => {
                st.offset_x = 0.3 * sw * q * (PI * e / 2.0).cos();
                st.offset_y = -0.1 * sh * (PI * e).sin();
                st.rotate = -90.0 * q;
                st.scale_x = e;
                st.opacity = e;
            }
            // The closing credits of a film: up from below the slide, and on up off its top.
            "credits" => st.offset_y = if exit { -(y + h) * q } else { (sh - y) * q },
            "curveUp" => {
                st.offset_x = -0.15 * sw * q;
                st.offset_y = 0.2 * sh * q * q;
                st.scale_x = 1.0 + 0.5 * q;
                st.scale_y = st.scale_x;
                st.opacity = e;
            }
            "flip" => {
                st.scale_y = (PI * q).cos();
                st.opacity = e;
            }
            "floatEffect" => {
                st.offset_y = 0.15 * sh * q;
                st.rotate = -15.0 * q;
                st.opacity = e;
            }
            "pinwheel" => {
                st.rotate = 720.0 * q;
                st.scale_x = e;
                st.scale_y = e;
                st.opacity = e;
            }
            "spiralIn" => {
                let (r, a) = (0.6 * q, 2.5 * PI * q);
                st.offset_x = r * sw * a.cos();
                st.offset_y = -r * sh * a.sin();
                st.scale_x = e;
                st.scale_y = e;
            }
            "whip" => {
                st.offset_x = 0.6 * sw * q * q - 0.05 * sw * (PI * e).sin();
                st.scale_x = 0.3 + 0.7 * e;
                st.opacity = e;
            }
            _ => st.opacity = e,
        }
        st
    }

    fn emphasis(&self, p: f64, cur: Rgba) -> AnimState {
        let e = self.eased(p);
        let bump = (p * PI).sin();
        let mut st = AnimState::default();
        let target = self.color.unwrap_or(Rgba::rgb(0xC0, 0x00, 0x00));
        match self.effect.as_str() {
            "pulse" => {
                st.scale_x = 1.0 + 0.1 * bump;
                st.scale_y = st.scale_x;
            }
            "colorPulse" => st.tint = Some(cur.lerp(target, bump)),
            "teeter" => st.rotate = 8.0 * (p * 4.0 * PI).sin() * (1.0 - p * 0.5),
            "spin" => {
                let amt = self.amount.filter(|a| a.is_finite()).unwrap_or(360.0).clamp(-36_000.0, 36_000.0);
                let sign = if self.option == "counterClockwise" { -1.0 } else { 1.0 };
                st.rotate = sign * amt * e;
            }
            "growShrink" => {
                let amt = self.amount.filter(|a| a.is_finite() && *a > 0.0).unwrap_or(1.5).clamp(0.0, 100.0);
                let s = 1.0 + (amt - 1.0) * e;
                match self.option.as_str() {
                    "horz" => st.scale_x = s,
                    "vert" => st.scale_y = s,
                    _ => {
                        st.scale_x = s;
                        st.scale_y = s;
                    }
                }
            }
            "desaturate" => {
                if self.has_text {
                    st.text_desaturation = e;
                }
                // Otherwise text gets no tint: without a fill it would paint a box behind the words.
                if !self.has_text || self.grays_own_fill {
                    st.tint = Some(desaturate_color(cur, e));
                }
            }
            "darken" => st.tint = Some(cur.lerp(Rgba::rgba(0, 0, 0, cur.a), 0.4 * e)),
            "lighten" => st.tint = Some(cur.lerp(Rgba::rgba(255, 255, 255, cur.a), 0.4 * e)),
            "transparency" => {
                // `amount` is the transparency (0.5 = 50 %).
                let a = self.amount.filter(|a| a.is_finite()).unwrap_or(0.5).clamp(0.0, 1.0);
                st.opacity = 1.0 - a * e;
            }
            // Font Color and Brush Color recolour the letters of a shape with text (each run from
            // its own colour); without text they tint the shape, as before.
            "fontColor" | "brushColor" if self.has_text => st.text_color = Some((target, e)),
            "objectColor" | "fillColor" | "lineColor" | "fontColor" | "brushColor" => st.tint = Some(cur.lerp(target, e)),
            "complementaryColor" => st.tint = Some(cur.lerp(Rgba::rgba(255 - cur.r, 255 - cur.g, 255 - cur.b, cur.a), e)),
            "underline" | "boldFlash" => {
                st.scale_x = 1.0 + 0.04 * bump;
                st.scale_y = st.scale_x;
                if self.effect == "boldFlash" {
                    // The letters flash bold; a shape without text darkens instead.
                    if self.has_text {
                        st.text_bold = Some(if bump > 0.5 { 1.0 } else { 0.0 });
                    } else {
                        st.tint = Some(cur.lerp(Rgba::rgba(0, 0, 0, cur.a), 0.3 * bump));
                    }
                }
            }
            "wave" => {
                st.offset_y = -0.02 * self.slide_h * bump;
                st.scale_y = 1.0 + 0.05 * bump;
            }
            // A third of the way round the colour wheel, or half of it.
            "complementaryColor2" => st.tint = Some(cur.lerp(turn_hue(cur, 120.0), e)),
            "contrastingColor" => st.tint = Some(cur.lerp(turn_hue(cur, 180.0), e)),
            "growWithColor" => {
                st.scale_x = 1.0 + 0.1 * bump;
                st.scale_y = st.scale_x;
                if self.has_text {
                    st.text_color = Some((target, e));
                } else {
                    st.tint = Some(cur.lerp(target, e));
                }
            }
            "shimmer" => {
                let w = (4.0 * PI * p).sin() * bump;
                st.scale_x = 1.0 + 0.05 * w;
                st.scale_y = 1.0 - 0.05 * w;
            }
            // Gone for the effect's length, back when it ends.
            "blink" => st.visible = !(p > 0.0 && p < 1.0),
            // The letters turn bold while it plays; a shape without text pulses darker.
            "boldReveal" if self.has_text => st.text_bold = Some(if p > 0.0 && p < 1.0 { 1.0 } else { 0.0 }),
            "boldReveal" => {
                st.scale_x = 1.0 + 0.03 * bump;
                st.scale_y = st.scale_x;
                st.tint = Some(cur.lerp(Rgba::rgba(0, 0, 0, cur.a), 0.2 * bump));
            }
            _ => {}
        }
        st
    }

    fn motion(&self, p: f64) -> AnimState {
        let e = self.eased(p);
        let (fx, fy) = match &self.path {
            Some(mp) => mp.at(e),
            None => (0.0, 0.0),
        };
        AnimState { offset_x: fx * self.slide_w, offset_y: fy * self.slide_h, ..Default::default() }
    }
}

/// How far above its place Drop's shape is at progress `p`, in slide heights: a fall from a slide
/// above, a bounce of a twentieth of the slide, then rest (the PPTX writer keys the same curve).
pub(crate) fn drop_fall(p: f64) -> f64 {
    let p = if p.is_finite() { p.clamp(0.0, 1.0) } else { 1.0 };
    if p < 0.455 {
        let f = p / 0.455;
        1.0 - f * f
    } else if p < 0.767 {
        0.05 * (PI * (p - 0.455) / 0.312).sin()
    } else {
        0.0
    }
}

/// Drop's tilt in degrees at progress `p`: −45 while it falls, swung to 45 and back level.
pub(crate) fn drop_tilt(p: f64) -> f64 {
    let p = if p.is_finite() { p.clamp(0.0, 1.0) } else { 1.0 };
    if p < 0.455 {
        -45.0
    } else {
        let f = (p - 0.455) / 0.545;
        if f < 0.699 { -45.0 + 90.0 * f / 0.699 } else { 45.0 * (1.0 - (f - 0.699) / 0.301) }
    }
}

/// `c` with its hue turned by `degrees` (saturation, lightness and alpha kept).
pub(crate) fn turn_hue(c: Rgba, degrees: f64) -> Rgba {
    let (r, g, b) = (c.r as f64 / 255.0, c.g as f64 / 255.0, c.b as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d <= 1e-9 {
        return c;
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    let h = (h + if degrees.is_finite() { degrees } else { 0.0 }).rem_euclid(360.0) / 360.0;
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let channel = |t: f64| {
        let t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    Rgba::rgba(channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0), c.a)
}

/// Interpolate toward a gray of the same luma, retaining the source alpha.
pub fn desaturate_color(color: Rgba, amount: f64) -> Rgba {
    let gray = (0.299 * color.r as f64 + 0.587 * color.g as f64 + 0.114 * color.b as f64).round() as u8;
    color.lerp(Rgba::rgba(gray, gray, gray, color.a), amount)
}

/// The path for a motion-path animation: its own, or the preset default.
pub(crate) fn motion_path(effect: &str, option: &str, own: Option<&str>) -> MotionPath {
    match own {
        Some(s) if !s.trim().is_empty() => MotionPath::parse(s),
        _ => MotionPath::parse(&default_path(effect, option)),
    }
}
