//! Text animated by word or by letter, and text colour and weight changed by emphasis effects
//! (Font Color, Brush Color, Grow With Color, Bold Reveal, Bold Flash).

use std::collections::HashMap;

use turappt_model::anim::{TextUnit, paragraph_text, text_units};

use super::opts::{ShapeState, TextUnitState};
use super::{Affine, Rgba, TextBody, Vec2};

/// Recolour and embolden the laid-out runs as the shape's and its paragraphs' states ask: each
/// run's colour moves from its own toward the effect's colour.
pub(crate) fn animate_layout_text(layout: &mut turappt_text::TextLayout, state: &ShapeState) {
    if state.text_color.is_none() && state.text_bold.is_none() && state.paras.iter().all(|(_, p)| p.text_color.is_none() && p.text_bold.is_none()) {
        return;
    }
    for run in &mut layout.runs {
        let para = state.paras.iter().find(|(i, _)| *i == run.para).map(|(_, p)| *p);
        if let Some((c, a)) = para.and_then(|p| p.text_color).or(state.text_color) {
            run.color = toward(run.color, c, a);
        }
        if para.and_then(|p| p.text_bold).or(state.text_bold).is_some_and(|b| b >= 0.5) {
            run.fake_bold = true;
        }
    }
}

/// `from` moved `a` of the way to `to`, keeping `from`'s alpha.
pub(crate) fn toward(from: Rgba, to: Rgba, a: f64) -> Rgba {
    let a = if a.is_finite() { a.clamp(0.0, 1.0) } else { 0.0 };
    let mut c = from.lerp(Rgba::rgba(to.r, to.g, to.b, from.a), a);
    c.a = from.a;
    c
}

/// What one glyph's word or letter does: the states of every unit it belongs to, combined.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GlyphLook {
    pub visible: bool,
    pub opacity: f64,
    pub offset: Vec2,
    pub scale: (f64, f64),
    pub rotate: f64,
    pub color: Option<(Rgba, f64)>,
    pub bold: Option<f64>,
}

impl GlyphLook {
    /// The glyph's own move, size and turn about its middle, for a glyph of `run` with its pen at
    /// (`x`, `y`) in text space.
    pub fn place(&self, run: &turappt_text::GlyphRun, gid: u32, x: f64, y: f64) -> Affine {
        let adv = run.face.advance(gid) * run.size / run.face.upem.max(1.0);
        let c = Vec2::new(x + adv / 2.0, y - run.size * 0.35);
        let (sx, sy) = self.scale;
        let turn = if self.rotate.is_finite() { self.rotate.to_radians() } else { 0.0 };
        let sized = (sx - 1.0).abs() > 1e-9 || (sy - 1.0).abs() > 1e-9 || turn != 0.0;
        let around = if sized && c.is_finite() && sx.is_finite() && sy.is_finite() {
            Affine::translate(c) * Affine::rotate(turn) * Affine::scale_non_uniform(sx, sy) * Affine::translate(-c)
        } else {
            Affine::IDENTITY
        };
        Affine::translate(self.offset) * around
    }

    /// The colour and weight to draw the glyph with.
    pub fn paint(&self, run: &turappt_text::GlyphRun) -> (Rgba, bool) {
        let color = self.color.map_or(run.color, |(c, a)| toward(run.color, c, a));
        let bold = self.bold.map_or(run.fake_bold, |b| run.fake_bold || b >= 0.5);
        (color, bold)
    }
}

/// The words and letters of a text body animated on their own: which unit each character of a
/// paragraph is, and each unit's state.
pub(crate) struct GlyphUnits<'a> {
    /// Per kind of unit: per paragraph, the unit of each character.
    maps: Vec<(TextUnit, Vec<Vec<Option<u32>>>)>,
    states: HashMap<(usize, TextUnit, u32), &'a TextUnitState>,
}

impl<'a> GlyphUnits<'a> {
    /// `None` when nothing in `units` animates (the usual case).
    pub fn new(body: &TextBody, units: &'a [TextUnitState]) -> Option<GlyphUnits<'a>> {
        if units.is_empty() {
            return None;
        }
        let mut maps: Vec<(TextUnit, Vec<Vec<Option<u32>>>)> = Vec::new();
        for u in units {
            if !maps.iter().any(|(k, _)| *k == u.unit) {
                maps.push((u.unit, body.paragraphs.iter().map(|p| text_units(&paragraph_text(p), u.unit).0).collect()));
            }
        }
        let states = units.iter().map(|u| ((u.para, u.unit, u.index), u)).collect();
        Some(GlyphUnits { maps, states })
    }

    /// The look of glyph `gi` of `run` (`None`: no unit of it animates).
    pub fn look(&self, run: &turappt_text::GlyphRun, gi: usize) -> Option<GlyphLook> {
        self.look_at(run.para, run.cells.get(gi).map(|c| c.0))
    }

    /// The look of character `ci` of paragraph `para`. A bullet (no character) goes with its
    /// paragraph's first unit; white space with no unit draws as the paragraph does.
    pub fn look_at(&self, para: usize, ci: Option<usize>) -> Option<GlyphLook> {
        let mut look: Option<GlyphLook> = None;
        for (kind, paras) in &self.maps {
            let index = match ci {
                Some(ci) => paras.get(para).and_then(|p| p.get(ci)).copied().flatten(),
                None => Some(0),
            };
            let Some(u) = index.and_then(|i| self.states.get(&(para, *kind, i))) else { continue };
            let s = &u.state;
            let l = look.get_or_insert(GlyphLook {
                visible: true,
                opacity: 1.0,
                offset: Vec2::ZERO,
                scale: (1.0, 1.0),
                rotate: 0.0,
                color: None,
                bold: None,
            });
            l.visible &= s.visible;
            l.opacity *= s.opacity;
            l.offset += s.offset;
            l.scale = (l.scale.0 * u.scale.0, l.scale.1 * u.scale.1);
            l.rotate += u.rotate;
            l.color = s.text_color.or(l.color);
            l.bold = s.text_bold.or(l.bold);
        }
        look
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ParaState;

    #[test]
    fn toward_keeps_the_runs_alpha() {
        let c = toward(Rgba::rgba(0, 0, 0, 128), Rgba::rgb(255, 0, 0), 1.0);
        assert_eq!((c.r, c.a), (255, 128));
        assert_eq!(toward(Rgba::BLACK, Rgba::WHITE, f64::NAN), Rgba::BLACK);
    }

    #[test]
    fn a_glyph_takes_its_words_state() {
        let body = TextBody::from_text("ab cd");
        let hidden = TextUnitState {
            para: 0,
            unit: TextUnit::Word,
            index: 1,
            state: ParaState { visible: false, ..Default::default() },
            scale: (1.0, 1.0),
            rotate: 0.0,
        };
        let units = [hidden];
        let g = GlyphUnits::new(&body, &units).expect("units");
        assert!(g.look_at(0, Some(0)).is_none(), "the first word has no state");
        assert!(g.look_at(0, Some(3)).is_some_and(|l| !l.visible), "the second word is hidden");
        assert!(g.look_at(0, Some(2)).is_none(), "the space between them draws as the paragraph");
    }
}
