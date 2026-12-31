//! The larger part of the icon set: drawings for medical writing (anatomy, conditions, cells,
//! laboratory, medicines, clinical trials, care settings) and for slides in general (data,
//! regulatory, meetings, process, geography, numbers). Most come in two styles from one drawing:
//! the drawing marks its solid parts as bodies and its details as cut-outs, and the pen turns them
//! into a filled silhouette with holes or into an outline with solid details.

use super::{IconDef, P, Pen, arc_pts, circle_pts, round_rect_pts};

mod anatomy;
mod data;
mod general;
mod medicine;
mod science;

/// Every icon this module adds, both styles.
pub(super) fn icons() -> impl Iterator<Item = IconDef> {
    [anatomy::TABLES, science::TABLES, medicine::TABLES, data::TABLES, general::TABLES]
        .into_iter()
        .flat_map(|tables| tables.iter().flat_map(|t| t.iter().copied()))
}

/// A table of drawings that come in both styles: `name` (filled) and `name outline` (line).
macro_rules! duals {
    ($table:ident; $($name:literal, $cat:ident, $kw:literal, $draw:expr;)*) => {
        static $table: &[IconDef] = &[$(
            IconDef { name: $name, category: IconCategory::$cat, keywords: $kw, style: IconStyle::Filled, draw: $draw },
            IconDef { name: concat!($name, " outline"), category: IconCategory::$cat, keywords: $kw, style: IconStyle::Line, draw: $draw },
        )*];
    };
}
pub(super) use duals;

/// A table of drawings that come in one style only.
macro_rules! solos {
    ($table:ident, $style:ident; $($name:literal, $cat:ident, $kw:literal, $draw:expr;)*) => {
        static $table: &[IconDef] = &[$(
            IconDef { name: $name, category: IconCategory::$cat, keywords: $kw, style: IconStyle::$style, draw: $draw },
        )*];
    };
}
pub(super) use solos;

/// Points from `(x, y)` pairs.
pub(super) fn pts(v: &[(f32, f32)]) -> Vec<P> {
    v.iter().map(|&(x, y)| [x, y]).collect()
}

/// A closed smooth curve through `v` (Catmull-Rom), for organic outlines.
pub(super) fn blob(v: &[(f32, f32)]) -> Vec<P> {
    let n = v.len();
    if n < 3 {
        return pts(v);
    }
    let mut out = Vec::with_capacity(n * 8);
    for i in 0..n {
        let p0 = v[(i + n - 1) % n];
        let p1 = v[i];
        let p2 = v[(i + 1) % n];
        let p3 = v[(i + 2) % n];
        for k in 0..8 {
            let t = k as f32 / 8.0;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3)
            };
            out.push([f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1)]);
        }
    }
    out
}

/// An open smooth curve through `v` (Catmull-Rom with its ends repeated).
pub(super) fn curve(v: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let n = v.len();
    if n < 3 {
        return v.to_vec();
    }
    let mut out = Vec::with_capacity(n * 6);
    for i in 0..n - 1 {
        let p0 = v[i.saturating_sub(1)];
        let p1 = v[i];
        let p2 = v[i + 1];
        let p3 = v[(i + 2).min(n - 1)];
        for k in 0..6 {
            let t = k as f32 / 6.0;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3)
            };
            out.push((f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1)));
        }
    }
    out.push(v[n - 1]);
    out
}

/// The part of circle 1 outside circle 2, then circle 2's arc inside circle 1: a crescent.
pub(super) fn crescent(c1: (f32, f32), r1: f32, c2: (f32, f32), r2: f32) -> Vec<P> {
    let n = 96;
    let on = |c: (f32, f32), r: f32, i: usize| {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        [c.0 + r * a.cos(), c.1 + r * a.sin()]
    };
    let inside = |p: P, c: (f32, f32), r: f32| (p[0] - c.0).hypot(p[1] - c.1) < r;
    // Start the outer arc just after it leaves circle 2, so its kept points run unbroken.
    let start = (0..n).find(|&i| inside(on(c1, r1, i), c2, r2) && !inside(on(c1, r1, (i + 1) % n), c2, r2)).unwrap_or(0);
    let mut ring: Vec<P> = (1..=n).map(|k| on(c1, r1, (start + k) % n)).filter(|p| !inside(*p, c2, r2)).collect();
    let start2 = (0..n).find(|&i| !inside(on(c2, r2, i), c1, r1) && inside(on(c2, r2, (i + 1) % n), c1, r1)).unwrap_or(0);
    let mut inner: Vec<P> = (1..=n).map(|k| on(c2, r2, (start2 + k) % n)).filter(|p| inside(*p, c1, r1)).collect();
    inner.reverse();
    ring.extend(inner);
    ring
}

/// A circle as a ring.
pub(super) fn circ(cx: f32, cy: f32, r: f32) -> Vec<P> {
    circle_pts(cx, cy, r, r)
}

/// An ellipse as a ring.
pub(super) fn oval(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<P> {
    circle_pts(cx, cy, rx, ry)
}

/// A rectangle with corners rounded by `r`, as a ring.
pub(super) fn rr(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Vec<P> {
    round_rect_pts(x0, y0, x1, y1, r)
}

/// `ring` turned `deg` degrees (clockwise on screen) about (`cx`, `cy`).
pub(super) fn rot(ring: Vec<P>, cx: f32, cy: f32, deg: f32) -> Vec<P> {
    let (s, c) = deg.to_radians().sin_cos();
    ring.into_iter()
        .map(|[x, y]| {
            let (dx, dy) = (x - cx, y - cy);
            [cx + dx * c - dy * s, cy + dx * s + dy * c]
        })
        .collect()
}

/// `ring` mirrored about the vertical line `x = cx`.
pub(super) fn flip(ring: Vec<P>, cx: f32) -> Vec<P> {
    ring.into_iter().rev().map(|[x, y]| [2.0 * cx - x, y]).collect()
}

/// `ring` scaled by `k` about (`cx`, `cy`).
pub(super) fn scale(ring: Vec<P>, cx: f32, cy: f32, k: f32) -> Vec<P> {
    ring.into_iter().map(|[x, y]| [cx + (x - cx) * k, cy + (y - cy) * k]).collect()
}

/// A plus sign centred on (`cx`, `cy`): arms reach `s` from the centre and are `2 t` thick.
pub(super) fn cross(cx: f32, cy: f32, s: f32, t: f32) -> Vec<P> {
    pts(&[
        (cx - t, cy - s),
        (cx + t, cy - s),
        (cx + t, cy - t),
        (cx + s, cy - t),
        (cx + s, cy + t),
        (cx + t, cy + t),
        (cx + t, cy + s),
        (cx - t, cy + s),
        (cx - t, cy + t),
        (cx - s, cy + t),
        (cx - s, cy - t),
        (cx - t, cy - t),
    ])
}

/// A heart `2 s` wide with its point at the bottom.
pub(super) fn heart(cx: f32, cy: f32, s: f32) -> Vec<P> {
    let r = s * 0.52;
    let mut ring = arc_pts(cx - s * 0.48, cy - s * 0.3, r, r, 140.0, 320.0);
    ring.extend(arc_pts(cx + s * 0.48, cy - s * 0.3, r, r, 220.0, 400.0));
    ring.push([cx, cy + s * 0.9]);
    ring
}

/// A drop with its point up, its round part `r` wide about (`cx`, `cy`).
pub(super) fn drop(cx: f32, cy: f32, r: f32) -> Vec<P> {
    let mut ring = vec![[cx, cy - r * 2.2]];
    ring.extend(arc_pts(cx, cy, r, r, -35.0, 215.0));
    ring
}

/// A star of `n` points.
pub(super) fn star(cx: f32, cy: f32, r: f32, inner: f32, n: usize) -> Vec<P> {
    (0..2 * n)
        .map(|i| {
            let a = (-90.0 + 180.0 * i as f32 / n as f32).to_radians();
            let rr = if i % 2 == 0 { r } else { r * inner };
            [cx + rr * a.cos(), cy + rr * a.sin()]
        })
        .collect()
}

/// A regular polygon of `n` corners, the first straight up (or rotated by `deg`).
pub(super) fn ngon(cx: f32, cy: f32, r: f32, n: usize, deg: f32) -> Vec<P> {
    (0..n)
        .map(|i| {
            let a = (-90.0 + deg + 360.0 * i as f32 / n as f32).to_radians();
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}

/// A page with its top right corner folded by `f`.
pub(super) fn page(x0: f32, y0: f32, x1: f32, y1: f32, f: f32) -> Vec<P> {
    pts(&[(x0, y0), (x1 - f, y0), (x1, y0 + f), (x1, y1), (x0, y1)])
}

/// A sector from `a0` to `a1` degrees (0 is right, turning clockwise).
pub(super) fn sector(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<P> {
    let mut ring = vec![[cx, cy]];
    ring.extend(arc_pts(cx, cy, r, r, a0, a1));
    ring
}

/// A band of a circle between radii `r0` and `r1`, from `a0` to `a1` degrees.
pub(super) fn band_arc(cx: f32, cy: f32, r0: f32, r1: f32, a0: f32, a1: f32) -> Vec<P> {
    let mut ring = arc_pts(cx, cy, r1, r1, a0, a1);
    let mut inner = arc_pts(cx, cy, r0, r0, a0, a1);
    inner.reverse();
    ring.extend(inner);
    ring
}

/// The outline of a line `w` wide through `v`, with round ends and mitred corners, as one ring.
pub(super) fn stroke(v: &[(f32, f32)], w: f32) -> Vec<P> {
    let mut v: Vec<(f32, f32)> = v.to_vec();
    v.dedup_by(|a, b| (a.0 - b.0).hypot(a.1 - b.1) < 1e-3);
    let h = w / 2.0;
    let n = v.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return circ(v[0].0, v[0].1, h);
    }
    let normal = |a: (f32, f32), b: (f32, f32)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx.hypot(dy).max(1e-6);
        (-dy / l, dx / l)
    };
    let side = |sign: f32| -> Vec<P> {
        (0..n)
            .map(|i| {
                let n0 = if i > 0 { normal(v[i - 1], v[i]) } else { normal(v[0], v[1]) };
                let n1 = if i + 1 < n { normal(v[i], v[i + 1]) } else { n0 };
                let (mx, my) = (n0.0 + n1.0, n0.1 + n1.1);
                let ml = mx.hypot(my).max(1e-6);
                let (mx, my) = (mx / ml, my / ml);
                let cos = (mx * n1.0 + my * n1.1).max(0.35);
                let d = h / cos * sign;
                [v[i].0 + mx * d, v[i].1 + my * d]
            })
            .collect()
    };
    let left = side(1.0);
    let mut right = side(-1.0);
    right.reverse();
    let a_end = {
        let (dx, dy) = (v[n - 1].0 - v[n - 2].0, v[n - 1].1 - v[n - 2].1);
        dy.atan2(dx).to_degrees()
    };
    let a_start = {
        let (dx, dy) = (v[1].0 - v[0].0, v[1].1 - v[0].1);
        dy.atan2(dx).to_degrees()
    };
    let mut ring = left;
    ring.extend(arc_pts(v[n - 1].0, v[n - 1].1, h, h, a_end + 90.0, a_end - 90.0));
    ring.extend(right);
    ring.extend(arc_pts(v[0].0, v[0].1, h, h, a_start - 90.0, a_start - 270.0));
    ring
}

/// `ring` moved outwards by `d` (inwards when negative), corners mitred within a limit.
pub(super) fn offset(ring: &[P], d: f32) -> Vec<P> {
    let mut r: Vec<P> = ring.to_vec();
    r.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3);
    while r.len() > 2 && (r[0][0] - r[r.len() - 1][0]).hypot(r[0][1] - r[r.len() - 1][1]) < 1e-3 {
        r.pop();
    }
    let n = r.len();
    if n < 3 {
        return r;
    }
    let area: f32 = (0..n).map(|i| r[i][0] * r[(i + 1) % n][1] - r[(i + 1) % n][0] * r[i][1]).sum();
    // Outwards is to the left of travel for a clockwise ring on screen (positive area, y down).
    let sign = if area > 0.0 { -1.0 } else { 1.0 };
    let normal = |a: P, b: P| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy).max(1e-6);
        (-dy / l * sign, dx / l * sign)
    };
    let mut out = Vec::with_capacity(n + 8);
    for i in 0..n {
        let n0 = normal(r[(i + n - 1) % n], r[i]);
        let n1 = normal(r[i], r[(i + 1) % n]);
        let (mx, my) = (n0.0 + n1.0, n0.1 + n1.1);
        let ml = mx.hypot(my);
        let cos = if ml < 1e-4 { 0.0 } else { (mx / ml) * n1.0 + (my / ml) * n1.1 };
        let a = [r[i][0] + n0.0 * d, r[i][1] + n0.1 * d];
        let b = [r[i][0] + n1.0 * d, r[i][1] + n1.1 * d];
        let c = cos.max(0.3);
        let m = if ml < 1e-4 { b } else { [r[i][0] + mx / ml * d / c, r[i][1] + my / ml * d / c] };
        // The incoming edge's direction: the mitre point lies ahead of `a` on the outer side of a
        // corner and behind it on the inner side, where the offset edges cross before the corner.
        let prev = r[(i + n - 1) % n];
        let (ex, ey) = (r[i][0] - prev[0], r[i][1] - prev[1]);
        let ahead = (m[0] - a[0]) * ex + (m[1] - a[1]) * ey > 0.0;
        if cos < 0.8 && ahead {
            // A sharp outer corner: bevel it rather than mitre it far out.
            out.push(a);
            out.push(b);
        } else {
            out.push(m);
        }
    }
    out
}

/// The convex hull of `v`, clockwise on screen.
pub(super) fn hull(v: &[P]) -> Vec<P> {
    let mut v: Vec<P> = v.iter().copied().filter(|p| p[0].is_finite() && p[1].is_finite()).collect();
    v.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    v.dedup();
    if v.len() < 3 {
        return v;
    }
    let cross = |o: P, a: P, b: P| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lower: Vec<P> = Vec::new();
    for &p in &v {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<P> = Vec::new();
    for &p in v.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// `subject` clipped to the convex polygon `clip` (Sutherland-Hodgman).
pub(super) fn clip_convex(subject: &[P], clip: &[P]) -> Vec<P> {
    let n = clip.len();
    if n < 3 {
        return Vec::new();
    }
    let area: f32 = (0..n).map(|i| clip[i][0] * clip[(i + 1) % n][1] - clip[(i + 1) % n][0] * clip[i][1]).sum();
    let sign = area.signum();
    let side = |a: P, b: P, p: P| ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) * sign >= 0.0;
    let mut out: Vec<P> = subject.to_vec();
    for i in 0..n {
        let (a, b) = (clip[i], clip[(i + 1) % n]);
        let input = std::mem::take(&mut out);
        for (j, &p) in input.iter().enumerate() {
            let q = input[(j + 1) % input.len()];
            let (pin, qin) = (side(a, b, p), side(a, b, q));
            if pin {
                out.push(p);
            }
            if pin != qin {
                let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
                let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
                let den = ex * dy - ey * dx;
                if den.abs() > 1e-9 {
                    let t = (ex * (a[1] - p[1]) - ey * (a[0] - p[0])) / den;
                    out.push([p[0] + dx * t, p[1] + dy * t]);
                }
            }
        }
        if out.is_empty() {
            break;
        }
    }
    out
}

impl Pen {
    /// A solid part: filled in the filled style, an outline `w` wide in the line style. Later
    /// cut-outs are made in it.
    pub(super) fn body(&mut self, ring: Vec<P>) -> &mut Self {
        self.body_rings(vec![ring])
    }

    /// A solid part of several rings (holes by the even-odd rule).
    pub(super) fn body_rings(&mut self, rings: Vec<Vec<P>>) -> &mut Self {
        if self.line {
            let h = self.w / 2.0;
            for ring in rings.iter().filter(|r| r.len() >= 3) {
                self.pieces.push(vec![offset(ring, h), offset(ring, -h)]);
            }
            self.body = None;
        } else {
            self.pieces.push(rings);
            self.body = Some(self.pieces.len() - 1);
        }
        self
    }

    /// A detail of the last body: a hole in the filled style, solid in the line style.
    pub(super) fn cut(&mut self, ring: Vec<P>) -> &mut Self {
        match (self.line, self.body) {
            (false, Some(at)) => {
                if let Some(piece) = self.pieces.get_mut(at) {
                    piece.push(ring);
                }
            }
            _ => self.pieces.push(vec![ring]),
        }
        self
    }

    /// A detail of several rings (holes by the even-odd rule): a hole in the filled style, solid
    /// in the line style.
    pub(super) fn cut_rings(&mut self, rings: Vec<Vec<P>>) -> &mut Self {
        match (self.line, self.body) {
            (false, Some(at)) => {
                if let Some(piece) = self.pieces.get_mut(at) {
                    piece.extend(rings);
                }
            }
            _ => self.pieces.push(rings),
        }
        self
    }

    /// A line cut-out through `v`, `w` wide.
    pub(super) fn cut_line(&mut self, v: &[(f32, f32)]) -> &mut Self {
        let ring = stroke(v, self.w);
        self.cut(ring)
    }

    /// A line through `v` drawn over the last body: in the filled style a gap is cut around it
    /// first, so that it shows on the silhouette.
    pub(super) fn slash(&mut self, v: &[(f32, f32)]) -> &mut Self {
        if !self.line
            && let Some(at) = self.body
        {
            let gap = stroke(v, self.w + 2.6);
            if let Some(piece) = self.pieces.get_mut(at) {
                // Keep the gap inside the body (its outer ring's hull), or its ends would fill.
                let gap = piece.first().map(|outer| clip_convex(&gap, &hull(outer))).unwrap_or_default();
                if gap.len() >= 3 {
                    piece.push(gap);
                }
            }
        }
        self.line(v)
    }

    /// A solid ring, the same in both styles.
    pub(super) fn solid(&mut self, ring: Vec<P>) -> &mut Self {
        self.pieces.push(vec![ring]);
        self
    }

    /// A line through `v`, `w` wide, as one solid piece, the same in both styles.
    pub(super) fn line(&mut self, v: &[(f32, f32)]) -> &mut Self {
        let ring = stroke(v, self.w);
        self.solid(ring)
    }

    /// A smooth line through `v`, `w` wide.
    pub(super) fn wave(&mut self, v: &[(f32, f32)]) -> &mut Self {
        let c = curve(v);
        self.line(&c)
    }

    /// A person: a head of radius `s` at (`cx`, `cy`) and shoulders below it.
    pub(super) fn person(&mut self, cx: f32, cy: f32, s: f32) -> &mut Self {
        self.body(circ(cx, cy, s));
        let top = cy + s * 1.45;
        let mut ring = arc_pts(cx, top + s * 2.1, s * 2.1, s * 2.1, 180.0, 360.0);
        ring.push([cx + s * 2.1, top + s * 3.1]);
        ring.push([cx - s * 2.1, top + s * 3.1]);
        self.body(ring)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stroke_and_an_offset_ring_keep_their_size() {
        let r = stroke(&[(2.0, 12.0), (22.0, 12.0)], 2.0);
        let ys: Vec<f32> = r.iter().map(|p| p[1]).collect();
        assert!(ys.iter().all(|y| (10.9..=13.1).contains(y)), "{ys:?}");
        let sq = rr(4.0, 4.0, 20.0, 20.0, 0.0);
        let out = offset(&sq, 1.0);
        let xs: Vec<f32> = out.iter().map(|p| p[0]).collect();
        assert!(xs.iter().any(|x| (*x - 3.0).abs() < 0.01) && xs.iter().any(|x| (*x - 21.0).abs() < 0.01), "{xs:?}");
        let inner = offset(&flip(sq, 12.0), -1.0);
        let xs: Vec<f32> = inner.iter().map(|p| p[0]).collect();
        assert!(xs.iter().all(|x| (4.9..=19.1).contains(x)), "either winding shrinks inwards: {xs:?}");
    }

    #[test]
    fn a_body_with_a_cut_is_a_hole_filled_and_two_pieces_outlined() {
        let draw = |line: bool| {
            let mut p = Pen { pieces: Vec::new(), w: 2.0, line, body: None };
            p.body(rr(2.0, 2.0, 22.0, 22.0, 2.0)).cut(cross(12.0, 12.0, 5.0, 1.5));
            p.pieces
        };
        let filled = draw(false);
        assert_eq!(filled.len(), 1);
        assert_eq!(filled[0].len(), 2, "the cross is a hole in the body");
        let line = draw(true);
        assert_eq!(line.len(), 2, "an outline band and a solid cross");
        assert_eq!(line[0].len(), 2);
    }
}
