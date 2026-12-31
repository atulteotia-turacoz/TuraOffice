//! Building blocks shared by the infographic layouts: clear text boxes, pale sub-point boxes,
//! numbered badges, polygons with upright text, arrowed connectors and figures read from text.

use turappt_model::style::LineEnd;
use turappt_model::text::Anchor;

use super::layout::L;
use super::nodes::Item;
use super::paint::{accent, deco, line_shape, paint, text_shape};
use super::{Align, ColorRef, ColorTransform, Diagram, Fill, Geom, Line, SchemeSlot, Shape, Xfrm};

/// The shape without fill, outline or effects: only its text shows.
pub(super) fn clear(sh: &mut Shape) {
    sh.fill = Some(Fill::None);
    sh.line = Some(Line::none());
    sh.effects = None;
}

/// Accent `i` lightened by `pct` percent towards white.
pub(super) fn tint(d: &Diagram, i: usize, pct: i32) -> ColorRef {
    ColorRef::scheme(accent(d, i)).with(ColorTransform::LumMod(100_000 - pct * 1000)).with(ColorTransform::LumOff(pct * 1000))
}

/// Accent `i` darkened to `pct` percent of its lightness.
pub(super) fn dark(d: &Diagram, i: usize, pct: i32) -> ColorRef {
    ColorRef::scheme(accent(d, i)).with(ColorTransform::LumMod(pct * 1000))
}

/// The first number in `text` ("85%", "1,200", "3.5x"), with whether a per cent sign follows it.
pub(super) fn figure(text: &str) -> Option<(f64, bool)> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let rest = &text[start..];
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(rest.len());
    let v: f64 = rest[..end].replace(',', "").trim_end_matches('.').parse().ok()?;
    Some((v, rest[end..].trim_start().starts_with('%')))
}

/// The share (0 to 1) node texts stand for: a per cent figure is read as such, others against the
/// largest figure in `all`. Text without a figure counts as half.
pub(super) fn share(text: &str, all: &[&str]) -> f64 {
    let max = all.iter().filter_map(|t| figure(t)).map(|(v, _)| v).fold(0.0_f64, f64::max);
    match figure(text) {
        Some((v, true)) => v / 100.0,
        Some((v, false)) if max > 100.0 => v / max,
        Some((v, false)) if v <= 1.0 && max <= 1.0 => v,
        Some((v, false)) => v / 100.0,
        None => 0.5,
    }
    .clamp(0.0, 1.0)
}

/// A polygon through `pts` (fractions of the box `x`) as custom geometry.
pub(super) fn polygon(pts: &[(f64, f64)], x: Xfrm) -> Geom {
    let mut d = String::new();
    for (k, (px, py)) in pts.iter().enumerate() {
        d.push_str(if k == 0 { "M " } else { " L " });
        d.push_str(&format!("{:.2} {:.2}", px * x.w, py * x.h));
    }
    d.push_str(" Z");
    Geom::Custom {
        paths: vec![turappt_model::CustomPath { w: x.w.max(0.01), h: x.h.max(0.01), d, fill: turappt_geom::preset::FillMode::Norm, stroke: true }],
    }
}

/// Sets the text insets (points) of a shape with text.
pub(super) fn inset(sh: &mut Shape, l: f64, t: f64, r: f64, b: f64) {
    if let Some(body) = &mut sh.text {
        body.body.inset_l = Some(l.max(0.0));
        body.body.inset_t = Some(t.max(0.0));
        body.body.inset_r = Some(r.max(0.0));
        body.body.inset_b = Some(b.max(0.0));
    }
}

/// Anchors a shape's text.
pub(super) fn anchor(sh: &mut Shape, a: Anchor) {
    if let Some(body) = &mut sh.text {
        body.body.anchor = Some(a);
    }
}

/// Aligns every paragraph of a shape's text.
pub(super) fn align(sh: &mut Shape, a: Align) {
    if let Some(body) = &mut sh.text {
        for p in &mut body.paragraphs {
            p.props.align = Some(a);
        }
    }
}

/// Sets the size of the first paragraph (the title) and colours it.
pub(super) fn headline(sh: &mut Shape, size: f64, color: Option<ColorRef>) {
    if let Some(p) = sh.text.as_mut().and_then(|b| b.paragraphs.first_mut()) {
        for r in &mut p.runs {
            r.props.size = Some(size);
            r.props.bold = Some(true);
            if let Some(c) = &color {
                r.props.fill = Some(Fill::solid(c.clone()));
            }
        }
        p.end_props.size = Some(size);
    }
}

/// Drops the bullets of a shape's text and centres it (captions under a title).
pub(super) fn plain(sh: &mut Shape, a: Align) {
    if let Some(body) = &mut sh.text {
        for p in &mut body.paragraphs {
            p.props.bullet = Some(turappt_model::text::Bullet::None);
            p.props.margin_left = Some(0.0);
            p.props.indent = Some(0.0);
            p.props.align = Some(a);
        }
    }
}

/// Colours every run of a shape's text.
pub(super) fn ink(sh: &mut Shape, c: &ColorRef) {
    if let Some(body) = &mut sh.text {
        for p in &mut body.paragraphs {
            for r in &mut p.runs {
                r.props.fill = Some(Fill::solid(c.clone()));
            }
        }
    }
}

impl L<'_> {
    /// The layout with only its first `k` top-level groups (layouts drawing a fixed number).
    pub(super) fn first(&self, k: usize) -> Self {
        let gs = &self.gs[..self.gs.len().min(k)];
        Self { gs, n: gs.len().max(1), nf: gs.len().max(1) as f64, ..*self }
    }

    /// A clear text box for `g` (title and sub-points), dark text, aligned `a`.
    pub(super) fn text(&self, out: &mut Vec<Item>, x: Xfrm, i: usize, g: &[usize], a: Align, at: Anchor) -> usize {
        let mut sh = text_shape("rect", x, &self.nodes(g), true);
        paint(self.d, &mut sh, i, true);
        clear(&mut sh);
        plain(&mut sh, a);
        anchor(&mut sh, at);
        out.push((sh, g.to_vec()));
        out.len() - 1
    }

    /// The group's sub-points (`g` without its first node) as bullets in a pale box; nothing when
    /// it has none.
    pub(super) fn pale(&self, out: &mut Vec<Item>, preset: &str, x: Xfrm, i: usize, g: &[usize]) -> Option<usize> {
        if g.len() < 2 {
            return None;
        }
        let mut sh = text_shape(preset, x, &self.nodes(&g[1..]), false);
        paint(self.d, &mut sh, i, true);
        out.push((sh, g[1..].to_vec()));
        Some(out.len() - 1)
    }

    /// The group's sub-points as clear text, no bullets; nothing when it has none.
    pub(super) fn notes(&self, out: &mut Vec<Item>, x: Xfrm, i: usize, g: &[usize], a: Align, at: Anchor) -> Option<usize> {
        if g.len() < 2 {
            return None;
        }
        let mut sh = text_shape("rect", x, &self.nodes(&g[1..]), false);
        paint(self.d, &mut sh, i, true);
        clear(&mut sh);
        plain(&mut sh, a);
        anchor(&mut sh, at);
        out.push((sh, g[1..].to_vec()));
        Some(out.len() - 1)
    }

    /// A titled shape for the group's first node only.
    pub(super) fn head(&self, out: &mut Vec<Item>, preset: &str, x: Xfrm, i: usize, g: &[usize]) -> usize {
        self.titled(out, preset, x, i, &g[..1.min(g.len())]);
        out.len() - 1
    }

    /// A shape without text in accent `i` (pale when `light`).
    pub(super) fn plate(&self, out: &mut Vec<Item>, preset: &str, x: Xfrm, i: usize, light: bool) -> usize {
        let mut sh = deco(preset, x, 0.0);
        paint(self.d, &mut sh, i, light);
        out.push((sh, vec![]));
        out.len() - 1
    }

    /// A shape showing `word` (a number, a letter, a sign), not one of the nodes.
    pub(super) fn badge(&self, out: &mut Vec<Item>, preset: &str, x: Xfrm, i: usize, word: &str, light: bool) -> usize {
        let node = super::DiagramNode { text: word.into(), ..Default::default() };
        let mut sh = text_shape(preset, x, &[&node], true);
        paint(self.d, &mut sh, i, light);
        if let Some(b) = &mut sh.text {
            b.body.autofit = None;
        }
        inset(&mut sh, 1.0, 1.0, 1.0, 1.0);
        anchor(&mut sh, Anchor::Middle);
        headline(&mut sh, (x.h.min(x.w) * 0.42).clamp(6.0, 44.0), None);
        out.push((sh, vec![]));
        out.len() - 1
    }

    /// A polygon (points as fractions of `x`) with the group's text kept upright inside.
    pub(super) fn poly(&self, out: &mut Vec<Item>, pts: &[(f64, f64)], x: Xfrm, i: usize, g: &[usize]) -> usize {
        let mut sh = text_shape("rect", x, &self.nodes(g), true);
        sh.geom = polygon(pts, x);
        paint(self.d, &mut sh, i, false);
        out.push((sh, g.to_vec()));
        out.len() - 1
    }

    /// A connector from `a` to `b`, with an arrowhead at `b` when `arrow`.
    pub(super) fn link(&self, out: &mut Vec<Item>, a: (f64, f64), b: (f64, f64), i: usize, arrow: bool) {
        let mut sh = line_shape(a, b);
        // The path runs from `a` to `b` so the arrowhead (at the path's end) lands on `b`.
        if let Some(x) = &mut sh.xfrm {
            x.flip_h = b.0 < a.0;
            x.flip_v = b.1 < a.1;
        }
        let mut line = Line::solid(dark(self.d, i, 75), 1.5);
        if arrow {
            line.tail = Some(LineEnd { kind: "triangle".into(), w: "med".into(), len: "med".into() });
        }
        sh.line = Some(line);
        out.push((sh, vec![]));
    }

    /// The text of top-level group `i`'s first node.
    pub(super) fn title_of(&self, g: &[usize]) -> &str {
        g.first().and_then(|k| self.d.nodes.get(*k)).map_or("", |n| n.text.as_str())
    }

    /// The first-node texts of every group.
    pub(super) fn titles(&self) -> Vec<&str> {
        self.gs.iter().map(|g| self.title_of(g)).collect()
    }
}

/// The text colour on a pale fill.
pub(super) fn text_dark() -> ColorRef {
    ColorRef::scheme(SchemeSlot::Tx1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_are_read_from_text() {
        assert_eq!(figure("85% response"), Some((85.0, true)));
        assert_eq!(figure("n = 1,200 patients"), Some((1200.0, false)));
        assert_eq!(figure("3.5x faster"), Some((3.5, false)));
        assert_eq!(figure("none"), None);
        assert!((share("40%", &["40%"]) - 0.4).abs() < 1e-9);
        assert!((share("50", &["50", "200"]) - 0.25).abs() < 1e-9);
        assert!((share("0.3", &["0.3"]) - 0.3).abs() < 1e-9);
        assert!((share("Text", &["Text"]) - 0.5).abs() < 1e-9);
        assert!((share("250%", &["250%"]) - 1.0).abs() < 1e-9);
    }
}
