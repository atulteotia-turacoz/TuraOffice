//! Geography and maps; numbers and badges.

use super::super::{IconCategory, IconDef, IconStyle, P, Pen, arc_pts};
use super::{blob, circ, curve, duals, oval, pts, rr, solos};

pub(super) static TABLES: &[&[IconDef]] = &[DUALS, BADGES, SOLOS];

/// A stroke of a digit on its 6 × 10 box: a line through points, or an elliptic band.
enum Stroke {
    Line(Vec<(f32, f32)>),
    Band(f32, f32, f32, f32),
    /// Two bands one above the other, merged where they meet: the figure eight.
    Eight,
    /// A filled outline with holes, already as wide as a stroke.
    Shape(Vec<Vec<(f32, f32)>>),
}

/// The strokes of the digit `d`.
fn digit(d: u32) -> Vec<Stroke> {
    let joined = |a: &[(f32, f32)], b: &[(f32, f32)]| -> Vec<(f32, f32)> {
        let mut v = a.to_vec();
        v.extend(curve(b).into_iter().skip(1));
        v
    };
    match d {
        0 => vec![Stroke::Band(3.0, 5.0, 3.0, 5.0)],
        1 => vec![Stroke::Line(vec![(1.0, 2.2), (3.6, 0.0), (3.6, 10.0)])],
        2 => {
            let mut v = curve(&[(0.4, 2.4), (1.5, 0.4), (3.0, 0.0), (4.6, 0.5), (5.5, 2.4), (4.8, 4.6), (0.4, 10.0)]);
            v.push((5.8, 10.0));
            vec![Stroke::Line(v)]
        }
        3 => {
            vec![Stroke::Line(curve(&[(0.4, 1.2), (2.8, 0.0), (5.0, 1.0), (5.2, 2.9), (3.2, 4.8), (5.3, 6.6), (5.0, 9.0), (3.0, 10.0), (0.4, 9.0)]))]
        }
        4 => vec![Stroke::Shape(vec![
            vec![
                (3.2, 0.0),
                (5.4, 0.0),
                (5.4, 6.0),
                (6.3, 6.0),
                (6.3, 8.0),
                (5.4, 8.0),
                (5.4, 10.0),
                (3.4, 10.0),
                (3.4, 8.0),
                (-0.3, 8.0),
                (-0.3, 6.2),
            ],
            vec![(3.4, 3.0), (3.4, 6.0), (1.6, 6.0)],
        ])],
        5 => vec![Stroke::Line(joined(
            &[(5.5, 0.0), (1.2, 0.0), (0.8, 4.6)],
            &[(0.8, 4.6), (3.0, 3.9), (5.2, 5.2), (5.6, 7.5), (4.0, 9.7), (2.0, 9.9), (0.4, 9.0)],
        ))],
        6 => vec![Stroke::Line(curve(&[
            (5.0, 0.8),
            (3.0, 0.0),
            (1.0, 1.6),
            (0.3, 5.0),
            (0.5, 8.0),
            (2.5, 10.0),
            (4.6, 9.6),
            (5.6, 7.6),
            (5.0, 5.4),
            (3.4, 4.5),
            (2.45, 4.7),
        ]))],
        7 => vec![Stroke::Line(vec![(0.3, 0.0), (5.8, 0.0), (2.2, 10.0)])],
        8 => vec![Stroke::Eight],
        _ => digit(6)
            .into_iter()
            .map(|s| match s {
                Stroke::Line(v) => Stroke::Line(v.into_iter().map(|(x, y)| (6.0 - x, 10.0 - y)).collect()),
                other => other,
            })
            .collect(),
    }
}

/// `n` written in digits centred on (`cx`, `cy`), `h` tall, cut out of the last body.
fn number(p: &mut Pen, n: u32, cx: f32, cy: f32, h: f32) {
    let digits: Vec<u32> = n.to_string().chars().filter_map(|c| c.to_digit(10)).collect();
    let k = h / 10.0;
    let gap = 1.8;
    let w = digits.len() as f32 * 6.0 + (digits.len() as f32 - 1.0) * gap;
    let (x0, y0) = (cx - w * k / 2.0, cy - h / 2.0);
    for (i, d) in digits.iter().enumerate() {
        let ox = x0 + i as f32 * (6.0 + gap) * k;
        for s in digit(*d) {
            match s {
                Stroke::Line(v) => {
                    let v: Vec<(f32, f32)> = v.into_iter().map(|(x, y)| (ox + x * k, y0 + y * k)).collect();
                    p.cut_line(&v);
                }
                Stroke::Shape(rings) => {
                    let rings = rings.into_iter().map(|r| r.into_iter().map(|(x, y)| [ox + x * k, y0 + y * k]).collect()).collect();
                    p.cut_rings(rings);
                }
                Stroke::Eight => {
                    let h = p.w / 2.0;
                    let (top, bottom) = ((ox + 3.0 * k, y0 + 2.35 * k, 2.3 * k, 2.35 * k), (ox + 3.0 * k, y0 + 7.35 * k, 2.9 * k, 2.65 * k));
                    let cut_y = y0 + 4.75 * k;
                    let mut outer: Vec<P> = Vec::new();
                    let n = 64;
                    let at = |e: (f32, f32, f32, f32), i: usize| {
                        let t = i as f32 / n as f32 * std::f32::consts::TAU;
                        [e.0 + (e.2 + h) * t.cos(), e.1 + (e.3 + h) * t.sin()]
                    };
                    // The top band's outside from its left over the top to its right, then the
                    // bottom band's from its right under the bottom to its left.
                    outer.extend((0..n).map(|i| at(top, (i + n / 4) % n)).filter(|q| q[1] < cut_y));
                    outer.extend((0..n).map(|i| at(bottom, (i + 3 * n / 4) % n)).filter(|q| q[1] >= cut_y));
                    p.cut_rings(vec![outer, oval(top.0, top.1, top.2 - h, top.3 - h), oval(bottom.0, bottom.1, bottom.2 - h, bottom.3 - h)]);
                }
                Stroke::Band(bx, by, rx, ry) => {
                    let h = p.w / 2.0;
                    let (bx, by, rx, ry) = (ox + bx * k, y0 + by * k, rx * k, ry * k);
                    p.cut_rings(vec![oval(bx, by, rx + h, ry + h), oval(bx, by, rx - h, ry - h)]);
                }
            }
        }
    }
}

/// A round (or square) badge with `n` on it.
fn badge(p: &mut Pen, n: u32, square: bool) {
    if square {
        p.body(rr(2.0, 2.0, 22.0, 22.0, 3.5));
    } else {
        p.body(circ(12.0, 12.0, 10.0));
    }
    let two = n >= 10;
    p.width(if two { 1.8 } else { 2.1 });
    number(p, n, 12.0, 12.0, if two { 9.0 } else { 10.5 });
}

/// A map pin, its point at (`cx`, `cy` + 2 r).
fn pin(p: &mut Pen, cx: f32, cy: f32, r: f32) {
    let mut ring = arc_pts(cx, cy, r, r, 145.0, 395.0);
    ring.push([cx, cy + r * 2.0]);
    p.body(ring).cut(circ(cx, cy, r * 0.42));
}

/// `ring` drawn on a 24-unit grid, scaled by `k` and moved to (`x`, `y`).
fn placed(ring: Vec<P>, x: f32, y: f32, k: f32) -> Vec<P> {
    ring.into_iter().map(|[px, py]| [x + px * k, y + py * k]).collect()
}

fn africa() -> Vec<P> {
    blob(&[
        (7.0, 4.0),
        (11.0, 3.0),
        (14.0, 4.0),
        (15.0, 6.0),
        (18.0, 7.0),
        (20.0, 8.5),
        (21.0, 10.0),
        (18.5, 13.0),
        (17.5, 16.0),
        (15.5, 19.0),
        (14.0, 21.5),
        (12.5, 21.5),
        (11.5, 18.0),
        (11.0, 15.0),
        (9.5, 13.0),
        (7.0, 12.5),
        (4.5, 11.0),
        (3.5, 8.5),
        (5.0, 5.5),
    ])
}

fn south_america() -> Vec<P> {
    blob(&[
        (8.0, 2.5),
        (12.0, 3.0),
        (15.0, 4.5),
        (19.0, 7.0),
        (19.5, 9.5),
        (17.0, 12.0),
        (15.5, 14.5),
        (13.5, 17.0),
        (12.0, 20.0),
        (10.5, 22.0),
        (9.5, 21.0),
        (10.0, 17.0),
        (9.0, 13.0),
        (6.5, 10.0),
        (5.0, 7.0),
        (6.0, 4.0),
    ])
}

fn north_america() -> Vec<P> {
    blob(&[
        (3.0, 4.5),
        (8.0, 3.0),
        (13.0, 3.5),
        (15.5, 4.5),
        (18.5, 3.5),
        (21.0, 5.5),
        (19.0, 7.5),
        (16.5, 8.5),
        (15.0, 10.5),
        (15.5, 12.5),
        (12.5, 14.0),
        (11.5, 17.0),
        (13.0, 19.5),
        (11.0, 19.5),
        (8.0, 16.0),
        (6.0, 13.0),
        (4.0, 10.0),
        (2.5, 7.5),
    ])
}

fn europe() -> Vec<P> {
    blob(&[
        (4.0, 15.0),
        (5.0, 11.0),
        (8.0, 9.0),
        (10.0, 6.0),
        (12.0, 3.5),
        (15.0, 3.0),
        (18.0, 4.5),
        (20.5, 7.5),
        (21.0, 11.0),
        (19.0, 14.0),
        (16.0, 15.0),
        (14.5, 18.5),
        (12.5, 16.5),
        (10.0, 18.5),
        (8.0, 17.0),
        (6.0, 18.0),
    ])
}

fn asia() -> Vec<P> {
    blob(&[
        (2.0, 8.0),
        (6.0, 5.0),
        (11.0, 4.0),
        (16.0, 3.0),
        (21.0, 5.0),
        (22.0, 9.0),
        (20.0, 12.0),
        (18.0, 15.5),
        (16.0, 14.0),
        (14.0, 18.0),
        (12.0, 16.0),
        (10.0, 14.0),
        (8.0, 16.5),
        (6.0, 13.0),
        (3.0, 12.0),
    ])
}

fn australia() -> Vec<P> {
    blob(&[
        (3.0, 10.0),
        (7.0, 7.0),
        (10.0, 8.0),
        (12.0, 6.0),
        (14.0, 7.5),
        (17.0, 6.0),
        (19.0, 9.0),
        (21.0, 13.0),
        (20.0, 16.5),
        (16.0, 19.0),
        (12.0, 18.0),
        (9.0, 16.0),
        (5.0, 17.0),
        (3.0, 14.0),
    ])
}

duals! { DUALS;
    "map pin", Geography, "map pin location marker place site address", |p| {
        pin(p, 12.0, 9.0, 6.5);
    };
    "local area", Geography, "local area radius region nearby location", |p| {
        p.width(1.4).solid(oval(12.0, 19.5, 8.5, 2.6)).solid(oval(12.0, 19.5, 6.5, 1.4));
        p.width(2.0);
        pin(p, 12.0, 7.0, 5.0);
    };
    "world map", Geography, "world map global international continents countries", |p| {
        p.width(1.2);
        p.body(placed(north_america(), 0.5, 3.5, 0.42)).body(placed(south_america(), 4.5, 11.5, 0.42));
        p.body(placed(europe(), 9.8, 3.6, 0.27)).body(placed(africa(), 9.6, 8.2, 0.4));
        p.body(placed(asia(), 13.2, 2.8, 0.45)).body(placed(australia(), 16.8, 14.0, 0.27));
    };
    "africa", Geography, "africa continent region map", |p| {
        p.body(africa()).body(oval(19.6, 17.6, 0.9, 1.8));
    };
    "south america", Geography, "south america latin america latam continent region map", |p| {
        p.body(south_america());
    };
    "north america", Geography, "north america usa canada continent region map", |p| {
        p.body(north_america());
    };
    "europe", Geography, "europe eu continent region map", |p| {
        p.body(europe()).body(blob(&[(3.5, 5.5), (5.5, 4.0), (6.5, 7.5), (5.0, 10.0), (3.0, 9.0)]));
    };
    "asia", Geography, "asia apac asia pacific continent region map", |p| {
        p.body(asia()).body(oval(21.0, 15.0, 0.9, 2.0));
    };
    "australia", Geography, "australia oceania continent region map", |p| {
        p.body(australia()).body(oval(21.0, 20.5, 0.9, 1.6));
    };
    "city", Geography, "city skyline urban buildings town", |p| {
        p.body(rr(2.0, 10.0, 8.0, 21.5, 0.5)).body(rr(9.0, 3.0, 15.0, 21.5, 0.5)).body(rr(16.0, 7.5, 22.0, 21.5, 0.5));
        for y in [6.0f32, 9.5, 13.0, 16.5] {
            p.cut(rr(10.6, y, 11.8, y + 1.6, 0.0)).cut(rr(12.2, y, 13.4, y + 1.6, 0.0));
        }
    };
    "signpost", Geography, "signpost direction way finding guidance options", |p| {
        p.body(pts(&[(4.0, 4.0), (17.0, 4.0), (20.0, 6.5), (17.0, 9.0), (4.0, 9.0)]));
        p.body(pts(&[(7.0, 11.0), (20.0, 11.0), (20.0, 16.0), (7.0, 16.0), (4.0, 13.5)]));
        p.width(2.2).line(&[(11.5, 2.0), (11.5, 4.0)]).line(&[(11.5, 16.0), (11.5, 22.0)]);
    };
    "map pins", Geography, "locations sites multiple places countries markets", |p| {
        pin(p, 6.0, 12.0, 3.4);
        pin(p, 18.0, 9.0, 3.4);
        pin(p, 11.0, 5.0, 2.6);
    };
}

solos! { SOLOS, Line;
    "globe grid", Geography, "globe world earth global latitude longitude international", |p| {
        p.width(1.6).o(12.0, 12.0, 9.5).eo(12.0, 12.0, 4.0, 9.5).l(2.5, 12.0, 21.5, 12.0);
        p.width(1.2).arc(12.0, 1.0, 13.0, 55.0, 125.0).arc(12.0, 23.0, 13.0, 235.0, 305.0);
    };
    "route", Geography, "route path journey directions travel itinerary", |p| {
        p.disc(5.0, 19.0, 2.4).o(19.0, 5.0, 2.2);
        p.width(1.4);
        let c = curve(&[(5.0, 19.0), (13.0, 18.0), (9.0, 11.0), (13.5, 6.0), (19.0, 5.0)]);
        let n = c.len();
        for k in (2..n.saturating_sub(3)).step_by(4) {
            p.pl(&c[k..(k + 2).min(n)]);
        }
    };
}

duals! { BADGES;
"circled 0", Numbers, "number 0 badge step circle count numbered list", |p| badge(p, 0, false);
"circled 1", Numbers, "number 1 badge step circle count numbered list", |p| badge(p, 1, false);
"circled 2", Numbers, "number 2 badge step circle count numbered list", |p| badge(p, 2, false);
"circled 3", Numbers, "number 3 badge step circle count numbered list", |p| badge(p, 3, false);
"circled 4", Numbers, "number 4 badge step circle count numbered list", |p| badge(p, 4, false);
"circled 5", Numbers, "number 5 badge step circle count numbered list", |p| badge(p, 5, false);
"circled 6", Numbers, "number 6 badge step circle count numbered list", |p| badge(p, 6, false);
"circled 7", Numbers, "number 7 badge step circle count numbered list", |p| badge(p, 7, false);
"circled 8", Numbers, "number 8 badge step circle count numbered list", |p| badge(p, 8, false);
"circled 9", Numbers, "number 9 badge step circle count numbered list", |p| badge(p, 9, false);
"circled 10", Numbers, "number 10 badge step circle count numbered list", |p| badge(p, 10, false);
"circled 11", Numbers, "number 11 badge step circle count numbered list", |p| badge(p, 11, false);
"circled 12", Numbers, "number 12 badge step circle count numbered list", |p| badge(p, 12, false);
"circled 13", Numbers, "number 13 badge step circle count numbered list", |p| badge(p, 13, false);
"circled 14", Numbers, "number 14 badge step circle count numbered list", |p| badge(p, 14, false);
"circled 15", Numbers, "number 15 badge step circle count numbered list", |p| badge(p, 15, false);
"circled 16", Numbers, "number 16 badge step circle count numbered list", |p| badge(p, 16, false);
"circled 17", Numbers, "number 17 badge step circle count numbered list", |p| badge(p, 17, false);
"circled 18", Numbers, "number 18 badge step circle count numbered list", |p| badge(p, 18, false);
"circled 19", Numbers, "number 19 badge step circle count numbered list", |p| badge(p, 19, false);
"circled 20", Numbers, "number 20 badge step circle count numbered list", |p| badge(p, 20, false);
"squared 1", Numbers, "number 1 badge step square count numbered list", |p| badge(p, 1, true);
"squared 2", Numbers, "number 2 badge step square count numbered list", |p| badge(p, 2, true);
"squared 3", Numbers, "number 3 badge step square count numbered list", |p| badge(p, 3, true);
"squared 4", Numbers, "number 4 badge step square count numbered list", |p| badge(p, 4, true);
"squared 5", Numbers, "number 5 badge step square count numbered list", |p| badge(p, 5, true);
"squared 6", Numbers, "number 6 badge step square count numbered list", |p| badge(p, 6, true);
"squared 7", Numbers, "number 7 badge step square count numbered list", |p| badge(p, 7, true);
"squared 8", Numbers, "number 8 badge step square count numbered list", |p| badge(p, 8, true);
"squared 9", Numbers, "number 9 badge step square count numbered list", |p| badge(p, 9, true);
"squared 10", Numbers, "number 10 badge step square count numbered list", |p| badge(p, 10, true);}
