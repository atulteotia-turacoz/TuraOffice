//! Reveal shapes of entrance and exit effects that a rectangle can't express: circles, diamonds,
//! plus signs, wedges, wheel spokes, blinds, checkerboards, random bars, dissolve cells and
//! diagonal strips. A [`Mask`] is small and `Copy` (it rides in [`crate::AnimState`]); the
//! renderer asks [`Mask::polygons`] for the outline in the shape's unit box.

use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

/// Most cells a patterned reveal (dissolve, random bars) draws.
const DISSOLVE_CELLS: usize = 16;
const RANDOM_BARS: usize = 40;
const BLINDS: usize = 6;
const CHECKER: usize = 8;

/// What a reveal looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MaskKind {
    /// A circle growing from the middle, or (`inward`) closing in from the edges.
    Circle {
        inward: bool,
    },
    Diamond {
        inward: bool,
    },
    Box {
        inward: bool,
    },
    Plus {
        inward: bool,
    },
    /// Two edges meeting in the middle (`inward`) or opening out from it, along a horizontal
    /// (`horizontal`) or vertical split line.
    Split {
        horizontal: bool,
        inward: bool,
    },
    /// A wedge opening both ways from the top.
    Wedge,
    /// `spokes` sectors sweeping clockwise from the top.
    Wheel {
        spokes: u8,
    },
    /// Strips each wiped from its top (`horizontal`) or left edge.
    Blinds {
        horizontal: bool,
    },
    /// Staggered cells wiped across (or down).
    Checkerboard {
        down: bool,
    },
    /// Thin bars appearing in a scattered order.
    RandomBars {
        horizontal: bool,
    },
    /// Small cells appearing in a scattered order.
    Dissolve,
    /// A diagonal wipe from a corner: the one at the right (`right`) or left, bottom (`bottom`)
    /// or top.
    Strips {
        right: bool,
        bottom: bool,
    },
}

/// A reveal: its shape and how far it has gone (0 hides everything, 1 shows everything).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    pub kind: MaskKind,
    pub progress: f64,
}

type Poly = Vec<(f64, f64)>;

fn rect(l: f64, t: f64, r: f64, b: f64) -> Poly {
    vec![(l, t), (r, t), (r, b), (l, b)]
}

/// The unit box, wound against the shapes inside it so that, filled non-zero, they cut holes.
fn frame() -> Poly {
    vec![(-0.01, -0.01), (-0.01, 1.01), (1.01, 1.01), (1.01, -0.01)]
}

/// A sector around the middle of the box, from angle `a0` to `a1` (radians, clockwise from the
/// top), reaching past the corners.
fn sector(a0: f64, a1: f64) -> Poly {
    let mut p = vec![(0.5, 0.5)];
    let steps = (((a1 - a0).abs() / TAU) * 64.0).ceil().clamp(1.0, 64.0) as usize;
    for k in 0..=steps {
        let a = a0 + (a1 - a0) * k as f64 / steps as f64;
        p.push((0.5 + 0.75 * a.sin(), 0.5 - 0.75 * a.cos()));
    }
    p
}

/// A scattered but fixed order of `n` items (the same every frame and every run).
fn scattered(n: usize, seed: u64) -> Vec<usize> {
    let mut keyed: Vec<(u64, usize)> = (0..n)
        .map(|i| {
            let mut h = (i as u64).wrapping_add(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            h ^= h >> 29;
            h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            h ^= h >> 32;
            (h, i)
        })
        .collect();
    keyed.sort_unstable();
    let mut rank = vec![0; n];
    for (r, (_, i)) in keyed.into_iter().enumerate() {
        if let Some(slot) = rank.get_mut(i) {
            *slot = r;
        }
    }
    rank
}

/// The part of the unit box on the near side of the line `ax + by = c` (`ax + by <= c`).
fn half_plane(a: f64, b: f64, c: f64) -> Poly {
    let square = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let inside = |p: (f64, f64)| a * p.0 + b * p.1 <= c;
    let mut out = Vec::new();
    for (k, &cur) in square.iter().enumerate() {
        let next = square[(k + 1) % square.len()];
        if inside(cur) {
            out.push(cur);
        }
        if inside(cur) != inside(next) {
            let (fc, fn_) = (a * cur.0 + b * cur.1 - c, a * next.0 + b * next.1 - c);
            let t = if (fc - fn_).abs() > 1e-12 { fc / (fc - fn_) } else { 0.0 };
            out.push((cur.0 + (next.0 - cur.0) * t, cur.1 + (next.1 - cur.1) * t));
        }
    }
    out
}

impl Mask {
    pub fn new(kind: MaskKind, progress: f64) -> Mask {
        Mask { kind, progress }.sanitized()
    }

    /// Progress clamped to 0..1 (NaN hides).
    pub fn sanitized(self) -> Mask {
        let progress = if self.progress.is_nan() { 0.0 } else { self.progress.clamp(0.0, 1.0) };
        Mask { progress, ..self }
    }

    /// The revealed area in the shape's unit box (0..1 both ways, y down) as polygons filled
    /// with the non-zero rule: the shapes run clockwise, and an inward reveal adds a frame
    /// running the other way around them. Empty when nothing shows.
    pub fn polygons(&self) -> Vec<Poly> {
        let f = self.sanitized().progress;
        if f <= 0.0 {
            return vec![];
        }
        if f >= 1.0 {
            return vec![rect(0.0, 0.0, 1.0, 1.0)];
        }
        // A shape grown from the middle at size `s` (1 covers the box), or the frame around one
        // shrinking from full size.
        let centred = |inward: bool, shape: &dyn Fn(f64) -> Poly| -> Vec<Poly> {
            if inward {
                let hole = shape(1.0 - f);
                if hole.is_empty() { vec![rect(0.0, 0.0, 1.0, 1.0)] } else { vec![frame(), hole] }
            } else {
                vec![shape(f)]
            }
        };
        match self.kind {
            MaskKind::Circle { inward } => centred(inward, &|s| {
                let r = s * std::f64::consts::FRAC_1_SQRT_2;
                if r <= 0.0 {
                    return vec![];
                }
                (0..48).map(|k| (k as f64 / 48.0) * TAU).map(|a| (0.5 + r * a.sin(), 0.5 - r * a.cos())).collect()
            }),
            MaskKind::Diamond { inward } => centred(inward, &|s| {
                if s <= 0.0 {
                    return vec![];
                }
                vec![(0.5, 0.5 - s), (0.5 + s, 0.5), (0.5, 0.5 + s), (0.5 - s, 0.5)]
            }),
            MaskKind::Box { inward } => centred(inward, &|s| {
                if s <= 0.0 {
                    return vec![];
                }
                rect(0.5 - s / 2.0, 0.5 - s / 2.0, 0.5 + s / 2.0, 0.5 + s / 2.0)
            }),
            MaskKind::Plus { inward } => centred(inward, &|s| {
                if s <= 0.0 {
                    return vec![];
                }
                // Arms `s` long each way and `s` thick.
                let (a, t) = (s, s / 2.0);
                vec![
                    (0.5 - t, 0.5 - a),
                    (0.5 + t, 0.5 - a),
                    (0.5 + t, 0.5 - t),
                    (0.5 + a, 0.5 - t),
                    (0.5 + a, 0.5 + t),
                    (0.5 + t, 0.5 + t),
                    (0.5 + t, 0.5 + a),
                    (0.5 - t, 0.5 + a),
                    (0.5 - t, 0.5 + t),
                    (0.5 - a, 0.5 + t),
                    (0.5 - a, 0.5 - t),
                    (0.5 - t, 0.5 - t),
                ]
            }),
            MaskKind::Split { horizontal, inward } => {
                let h = f / 2.0;
                let bands = if inward { vec![(0.0, h), (1.0 - h, 1.0)] } else { vec![(0.5 - h, 0.5 + h)] };
                bands.into_iter().map(|(a, b)| if horizontal { rect(0.0, a, 1.0, b) } else { rect(a, 0.0, b, 1.0) }).collect()
            }
            MaskKind::Wedge => vec![sector(-PI * f, PI * f)],
            MaskKind::Wheel { spokes } => {
                let n = spokes.clamp(1, 8) as usize;
                let span = TAU / n as f64;
                (0..n).map(|k| sector(k as f64 * span, k as f64 * span + span * f)).collect()
            }
            MaskKind::Blinds { horizontal } => (0..BLINDS)
                .map(|k| {
                    let a = k as f64 / BLINDS as f64;
                    let b = a + f / BLINDS as f64;
                    if horizontal { rect(0.0, a, 1.0, b) } else { rect(a, 0.0, b, 1.0) }
                })
                .collect(),
            MaskKind::Checkerboard { down } => {
                let cell = 1.0 / CHECKER as f64;
                let mut out = Vec::new();
                for row in 0..CHECKER {
                    // Odd rows start half a cell early; each cell wipes over one and a half cells' time.
                    let shift = if row % 2 == 1 { -cell / 2.0 } else { 0.0 };
                    for k in 0..=CHECKER {
                        let a = (k as f64 * cell + shift).max(0.0);
                        let b = (k as f64 * cell + shift + cell * f).min(1.0);
                        if b <= a {
                            continue;
                        }
                        let (r0, r1) = (row as f64 * cell, (row + 1) as f64 * cell);
                        out.push(if down { rect(r0, a, r1, b) } else { rect(a, r0, b, r1) });
                    }
                }
                out
            }
            MaskKind::RandomBars { horizontal } => {
                let shown = (f * RANDOM_BARS as f64).round() as usize;
                scattered(RANDOM_BARS, if horizontal { 7 } else { 11 })
                    .into_iter()
                    .enumerate()
                    .filter(|&(_, rank)| rank < shown)
                    .map(|(i, _)| {
                        let (a, b) = (i as f64 / RANDOM_BARS as f64, (i + 1) as f64 / RANDOM_BARS as f64);
                        if horizontal { rect(0.0, a, 1.0, b) } else { rect(a, 0.0, b, 1.0) }
                    })
                    .collect()
            }
            MaskKind::Dissolve => {
                let n = DISSOLVE_CELLS * DISSOLVE_CELLS;
                let shown = (f * n as f64).round() as usize;
                let c = 1.0 / DISSOLVE_CELLS as f64;
                scattered(n, 3)
                    .into_iter()
                    .enumerate()
                    .filter(|&(_, rank)| rank < shown)
                    .map(|(i, _)| {
                        let (x, y) = ((i % DISSOLVE_CELLS) as f64 * c, (i / DISSOLVE_CELLS) as f64 * c);
                        rect(x, y, x + c, y + c)
                    })
                    .collect()
            }
            MaskKind::Strips { right, bottom } => {
                // Distance from the starting corner, measured along the diagonal (0..2).
                let (a, ca) = if right { (-1.0, -1.0) } else { (1.0, 0.0) };
                let (b, cb) = if bottom { (-1.0, -1.0) } else { (1.0, 0.0) };
                let p = half_plane(a, b, 2.0 * f + ca + cb);
                if p.len() < 3 { vec![] } else { vec![p] }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Area covered by the polygons under the non-zero rule, sampled on a grid.
    fn coverage(m: &Mask) -> f64 {
        let polys = m.polygons();
        let n = 60;
        let mut hit = 0;
        for i in 0..n {
            for j in 0..n {
                let (x, y) = ((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64);
                let mut wind = 0i32;
                for p in &polys {
                    for k in 0..p.len() {
                        let (a, b) = (p[k], p[(k + 1) % p.len()]);
                        if a.1 <= y && b.1 > y && (b.0 - a.0) * (y - a.1) - (x - a.0) * (b.1 - a.1) > 0.0 {
                            wind += 1;
                        } else if a.1 > y && b.1 <= y && (b.0 - a.0) * (y - a.1) - (x - a.0) * (b.1 - a.1) < 0.0 {
                            wind -= 1;
                        }
                    }
                }
                if wind != 0 {
                    hit += 1;
                }
            }
        }
        hit as f64 / (n * n) as f64
    }

    fn kinds() -> Vec<MaskKind> {
        let mut v = vec![MaskKind::Wedge, MaskKind::Dissolve];
        for b in [false, true] {
            v.extend([
                MaskKind::Circle { inward: b },
                MaskKind::Diamond { inward: b },
                MaskKind::Box { inward: b },
                MaskKind::Plus { inward: b },
                MaskKind::Split { horizontal: b, inward: b },
                MaskKind::Split { horizontal: !b, inward: b },
                MaskKind::Blinds { horizontal: b },
                MaskKind::Checkerboard { down: b },
                MaskKind::RandomBars { horizontal: b },
                MaskKind::Strips { right: b, bottom: b },
                MaskKind::Strips { right: !b, bottom: b },
            ]);
        }
        v.extend([1, 2, 3, 4, 8].map(|spokes| MaskKind::Wheel { spokes }));
        v
    }

    #[test]
    fn every_reveal_grows_from_nothing_to_everything() {
        for kind in kinds() {
            let at = |p| coverage(&Mask::new(kind, p));
            assert_eq!(at(0.0), 0.0, "{kind:?} starts hidden");
            assert_eq!(at(1.0), 1.0, "{kind:?} ends whole");
            let (a, b, c) = (at(0.25), at(0.5), at(0.75));
            assert!(a > 0.0 && c < 1.0, "{kind:?} is partly shown midway: {a} {c}");
            assert!(a <= b + 1e-9 && b <= c + 1e-9, "{kind:?} only grows: {a} {b} {c}");
        }
    }

    #[test]
    fn inward_reveals_start_at_the_edges() {
        let corner_shown = |kind| {
            let polys = Mask::new(kind, 0.3).polygons();
            // The frame is there: the outermost points reach past the box.
            polys.iter().flatten().any(|p| p.0 < 0.0 && p.1 < 0.0)
        };
        assert!(corner_shown(MaskKind::Circle { inward: true }));
        assert!(!corner_shown(MaskKind::Circle { inward: false }));
        // Split In: the top and bottom bands, not the middle.
        let polys = Mask::new(MaskKind::Split { horizontal: true, inward: true }, 0.5).polygons();
        assert_eq!(polys.len(), 2);
        assert!(polys.iter().flatten().all(|p| p.1 <= 0.25 + 1e-9 || p.1 >= 0.75 - 1e-9));
    }

    #[test]
    fn hostile_progress_is_safe() {
        for kind in kinds() {
            for p in [f64::NAN, f64::INFINITY, -1.0, 1e300] {
                let polys = Mask::new(kind, p).polygons();
                assert!(polys.iter().flatten().all(|q| q.0.is_finite() && q.1.is_finite()), "{kind:?} {p}");
            }
        }
    }
}
