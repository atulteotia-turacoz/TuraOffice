//! Infographic layouts about structure: hierarchies, relationships (Venn diagrams, hubs,
//! clusters), matrices, pyramids and funnels, and comparisons.

use std::f64::consts::PI;

use turappt_model::text::Anchor;

use super::diagrams::hierarchy;
use super::kit::{clear, headline, ink, inset, polygon, text_dark, tint};
use super::layout::L;
use super::nodes::Item;
use super::paint::{deco, paint, text_shape};
use super::{Align, ColorTransform, Fill, Geom, MAX_SHAPES, Xfrm};

/// Draws layout `kind` when it is one of this module's; false otherwise.
pub(super) fn dispatch(kind: &str, l: &L, out: &mut Vec<Item>) -> bool {
    match kind {
        "hierarchyList" => hierarchy_list(l, out),
        "circleOrgChart" => circle_org_chart(l, out),
        "indentedTree" => indented_tree(l, out),
        "bracketTree" => bracket_tree(l, out),
        "tableHierarchy" => table_hierarchy(l, out),
        "venn2" => venn_sets(&l.first(3), out, 2),
        "venn3" => venn_sets(&l.first(4), out, 3),
        "venn4" => venn_four(&l.first(4), out),
        "hubSpoke" => hub_spoke(l, out),
        "radialCluster" => radial_cluster(l, out),
        "divergingRadial" => radial_arrows(l, out, false),
        "convergingRadial" => radial_arrows(l, out, true),
        "concentricCircles" => concentric(l, out),
        "gearRow" => gear_row(l, out),
        "equation" => equation(l, out),
        "swot" => swot(&l.first(4), out),
        "quadrantAxes" => quadrant_axes(&l.first(6), out),
        "grid3x3" => grid(&l.first(9), out, false),
        "riskGrid" => grid(&l.first(9), out, true),
        "pyramidList" => banded_list(l, out, false),
        "funnelList" => banded_list(l, out, true),
        "layeredFunnel" => layered_funnel(l, out),
        "steppedPyramid" => stepped_pyramid(l, out),
        "prosCons" => two_columns(&l.first(2), out, Pair::ProsCons),
        "versus" => two_columns(&l.first(2), out, Pair::Versus),
        "beforeAfter" => two_columns(&l.first(2), out, Pair::BeforeAfter),
        "comparisonColumns" => comparison_columns(l, out),
        "balance" => balance(&l.first(2), out),
        "opposingArrows" => opposing_arrows(&l.first(2), out),
        _ => return false,
    }
    true
}

impl L<'_> {
    /// A pale card with the whole group (its title centred, sub-points as bullets).
    fn card(&self, out: &mut Vec<Item>, preset: &str, x: Xfrm, i: usize, g: &[usize]) -> usize {
        let mut sh = text_shape(preset, x, &self.nodes(g), true);
        paint(self.d, &mut sh, i, true);
        out.push((sh, g.to_vec()));
        out.len() - 1
    }
}

/// The outline as a tree: each node's parent, depth, leaf count and first leaf.
struct Tree {
    parent: Vec<Option<usize>>,
    depth: Vec<usize>,
    leaves: Vec<usize>,
    left: Vec<usize>,
}

impl Tree {
    fn new(levels: &[u8]) -> Self {
        let n = levels.len();
        let mut parent = vec![None; n];
        let mut stack: Vec<usize> = vec![];
        for (i, lv) in levels.iter().enumerate() {
            while stack.last().is_some_and(|&p| levels[p] >= *lv) {
                stack.pop();
            }
            parent[i] = stack.last().copied();
            stack.push(i);
        }
        let depth: Vec<usize> = (0..n)
            .map(|i| {
                let (mut d, mut p) = (0, parent[i]);
                while let Some(q) = p {
                    d += 1;
                    p = parent[q];
                }
                d
            })
            .collect();
        let mut leaves = vec![1usize; n];
        for i in (0..n).rev() {
            let kids: usize = (0..n).filter(|&k| parent[k] == Some(i)).map(|k| leaves[k]).sum();
            if kids > 0 {
                leaves[i] = kids;
            }
        }
        let mut left = vec![0usize; n];
        let mut next_root = 0;
        let mut next_child: Vec<usize> = vec![0; n];
        for i in 0..n {
            match parent[i] {
                None => {
                    left[i] = next_root;
                    next_root += leaves[i];
                }
                Some(p) => {
                    left[i] = left[p] + next_child[p];
                    next_child[p] += leaves[i];
                }
            }
            next_child[i] = 0;
        }
        Tree { parent, depth, leaves, left }
    }
}

fn hierarchy_list(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Hierarchy List: a column per top-level item, its sub-points as boxes hanging from it.
    let w = area.w / nf;
    let hh = area.h * 0.2;
    let deepest = gs.iter().map(|g| g.len() - 1).max().unwrap_or(0).max(3) as f64;
    let sh = (area.h - hh * 1.2) / deepest;
    for (i, g) in gs.iter().enumerate() {
        let x = area.x + w * i as f64;
        let lx = x + w * 0.12;
        if g.len() > 1 {
            l.link(out, (lx, area.y + hh), (lx, area.y + hh * 1.2 + sh * (g.len() as f64 - 1.5)), i, false);
        }
        for j in 1..g.len() {
            let y = area.y + hh * 1.2 + sh * (j as f64 - 0.5);
            l.link(out, (lx, y), (lx + w * 0.1, y), i, false);
        }
        l.head(out, "roundRect", Xfrm::new(x + w * 0.04, area.y, w * 0.92, hh), i, g);
        for (j, k) in g.iter().enumerate().skip(1) {
            let y = area.y + hh * 1.2 + sh * (j as f64 - 1.0);
            l.card(out, "roundRect", Xfrm::new(lx + w * 0.1, y + sh * 0.08, w * 0.74, sh * 0.84), i, &[*k]);
        }
    }
}

fn circle_org_chart(l: &L, out: &mut Vec<Item>) {
    // Circle Organization Chart: the hierarchy with each person in a circle.
    for (mut sh, map) in hierarchy(l.d, l.area, false) {
        if !map.is_empty()
            && let Some(x) = &mut sh.xfrm
        {
            let s = x.w.min(x.h * 1.25);
            *x = Xfrm::new(x.x + (x.w - s) / 2.0, x.y + (x.h - s.min(x.h * 1.25)) / 2.0, s, s.min(x.h * 1.25));
            sh.geom = Geom::preset("ellipse");
        }
        out.push((sh, map));
    }
}

fn indented_tree(l: &L, out: &mut Vec<Item>) {
    let L { d, area, .. } = *l;
    // Indented Tree: every item on its own row, indented by its level, joined to its parent by
    // an elbow line.
    let nodes = &d.nodes[..d.nodes.len().min(MAX_SHAPES)];
    if nodes.is_empty() {
        return;
    }
    let t = Tree::new(&nodes.iter().map(|n| n.level).collect::<Vec<_>>());
    let rh = area.h / nodes.len() as f64;
    let ind = (area.w * 0.08).min(28.0);
    let bh = rh * 0.78;
    let bx = |i: usize| {
        Xfrm::new(area.x + ind * t.depth[i] as f64, area.y + rh * i as f64 + (rh - bh) / 2.0, (area.w - ind * t.depth[i] as f64).max(1.0) * 0.6, bh)
    };
    for i in 0..nodes.len() {
        if let Some(p) = t.parent[i] {
            let (a, b) = (bx(p), bx(i));
            let x = a.x + ind * 0.5;
            l.link(out, (x, a.y + a.h), (x, b.y + b.h / 2.0), t.depth[p], false);
            l.link(out, (x, b.y + b.h / 2.0), (b.x, b.y + b.h / 2.0), t.depth[p], false);
        }
    }
    for i in 0..nodes.len() {
        let k = if t.depth[i] == 0 { l.head(out, "roundRect", bx(i), 0, &[i]) } else { l.card(out, "roundRect", bx(i), t.depth[i], &[i]) };
        super::kit::align(&mut out[k].0, Align::Left);
    }
}

fn bracket_tree(l: &L, out: &mut Vec<Item>) {
    // Bracket Tree: the horizontal hierarchy with square brackets joining each parent to its
    // children.
    for (sh, map) in hierarchy(l.d, l.area, true) {
        if !map.is_empty() {
            out.push((sh, map));
            continue;
        }
        let Some(x) = sh.xfrm else { continue };
        let (ay, by) = if x.flip_h { (x.y + x.h, x.y) } else { (x.y, x.y + x.h) };
        let (ax, bx) = (x.x, x.x + x.w);
        let mx = (ax + bx) / 2.0;
        l.link(out, (ax, ay), (mx, ay), 0, false);
        l.link(out, (mx, ay), (mx, by), 0, false);
        l.link(out, (mx, by), (bx, by), 0, true);
    }
}

fn table_hierarchy(l: &L, out: &mut Vec<Item>) {
    let L { d, area, .. } = *l;
    // Table Hierarchy: a row per level, each item a block as wide as everything under it.
    let nodes = &d.nodes[..d.nodes.len().min(MAX_SHAPES)];
    if nodes.is_empty() {
        return;
    }
    let t = Tree::new(&nodes.iter().map(|n| n.level).collect::<Vec<_>>());
    let rows = t.depth.iter().max().copied().unwrap_or(0) + 1;
    let total: usize = (0..nodes.len()).filter(|&i| t.parent[i].is_none()).map(|i| t.leaves[i]).sum::<usize>().max(1);
    let (cw, rh) = (area.w / total as f64, area.h / rows as f64);
    for i in 0..nodes.len() {
        let x = Xfrm::new(area.x + cw * t.left[i] as f64 + 2.0, area.y + rh * t.depth[i] as f64 + 2.0, cw * t.leaves[i] as f64 - 4.0, rh - 4.0);
        if t.depth[i] == 0 {
            l.head(out, "rect", x, 0, &[i]);
        } else {
            l.card(out, "rect", x, t.depth[i], &[i]);
        }
    }
}

fn venn_sets(l: &L, out: &mut Vec<Item>, sets: usize) {
    let L { d, area, gs, .. } = *l;
    // Two- and Three-Set Venn: see-through circles; the next node, when there is one, names
    // the overlap in the middle.
    let s = area.h.min(area.w);
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let k = gs.len().min(sets);
    let (dc, r) = if sets == 2 { ((area.w / 1.65).min(area.h), (area.w / 1.65).min(area.h) * 0.32) } else { (s * 0.62, s * 0.21) };
    for (i, g) in gs.iter().take(k).enumerate() {
        let a = if sets == 2 { if i == 0 { PI } else { 0.0 } } else { (i as f64 / 3.0 * 360.0 - 90.0).to_radians() };
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin() * if sets == 2 { 0.0 } else { 1.12 });
        let mut sh = text_shape("ellipse", Xfrm::new(x - dc / 2.0, y - dc / 2.0, dc, dc), &l.nodes(g), true);
        paint(d, &mut sh, i, false);
        if let Some(Fill::Solid { color: c }) = &mut sh.fill {
            *c = c.clone().with(ColorTransform::Alpha(55_000));
        }
        let p = dc * 0.34;
        inset(&mut sh, 7.2 + a.cos() * p, 3.6 + a.sin() * p, 7.2 - a.cos() * p, 3.6 - a.sin() * p);
        out.push((sh, g.clone()));
    }
    if let Some(g) = gs.get(sets) {
        let w = dc * 0.4;
        let k = l.text(
            out,
            Xfrm::new(cx - w / 2.0, cy + if sets == 3 { r * 0.15 } else { 0.0 } - w * 0.3, w, w * 0.6),
            sets,
            g,
            Align::Center,
            Anchor::Middle,
        );
        headline(&mut out[k].0, 14.0, Some(text_dark()));
    }
}

fn venn_four(l: &L, out: &mut Vec<Item>) {
    let L { d, area, gs, .. } = *l;
    // Four-Set Venn: four see-through circles overlapping in the middle, each one's text in its
    // outer corner.
    let s = area.h.min(area.w);
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let dc = s * 0.64;
    let off = s / 2.0 - dc / 2.0;
    for (i, g) in gs.iter().enumerate() {
        let (sx, sy) = ([-1.0, 1.0, -1.0, 1.0][i], [-1.0, -1.0, 1.0, 1.0][i]);
        let mut sh = text_shape("ellipse", Xfrm::new(cx + sx * off - dc / 2.0, cy + sy * off - dc / 2.0, dc, dc), &l.nodes(g), true);
        paint(d, &mut sh, i, false);
        if let Some(Fill::Solid { color: c }) = &mut sh.fill {
            *c = c.clone().with(ColorTransform::Alpha(55_000));
        }
        let p = dc * 0.25;
        inset(&mut sh, 7.2 + sx * p, 3.6 + sy * p, 7.2 - sx * p, 3.6 - sy * p);
        out.push((sh, g.clone()));
    }
}

fn hub_spoke(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, .. } = *l;
    // Hub and Spoke: the first node in the middle, the others round it, each joined by a spoke.
    let Some((hub, rest)) = gs.split_first() else { return };
    let m = rest.len().max(1) as f64;
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let (bw, bh) = ((area.w * 0.22).min(area.w / (m / 2.0 + 1.0)), (area.h * 0.2).min(area.h / (m / 2.0 + 1.0) * 1.2));
    let (rx, ry) = (area.w / 2.0 - bw / 2.0, area.h / 2.0 - bh / 2.0);
    let pos = |k: usize| {
        let a = (k as f64 / m * 360.0 - 90.0).to_radians();
        (cx + rx * a.cos(), cy + ry * a.sin())
    };
    for k in 0..rest.len() {
        l.link(out, (cx, cy), pos(k), k + 1, false);
    }
    for (k, g) in rest.iter().enumerate() {
        let (x, y) = pos(k);
        l.titled(out, "roundRect", Xfrm::new(x - bw / 2.0, y - bh / 2.0, bw, bh), k + 1, g);
    }
    let (hw, hh) = (area.w * 0.26, area.h * 0.28);
    l.titled(out, "roundRect", Xfrm::new(cx - hw / 2.0, cy - hh / 2.0, hw, hh), 0, hub);
}

fn radial_cluster(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, .. } = *l;
    // Radial Cluster: a large circle with smaller ones round it on short stems.
    let Some((hub, rest)) = gs.split_first() else { return };
    let m = rest.len().max(1) as f64;
    let s = area.h.min(area.w);
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let hc = s * 0.38;
    let r = s * 0.35;
    let dd = (s * 0.3).min(2.0 * PI * r / m * 0.85);
    for k in 0..rest.len() {
        let a = (k as f64 / m * 360.0 - 90.0).to_radians();
        l.link(out, (cx + hc / 2.0 * a.cos(), cy + hc / 2.0 * a.sin()), (cx + (r - dd / 2.0) * a.cos(), cy + (r - dd / 2.0) * a.sin()), k + 1, false);
    }
    for (k, g) in rest.iter().enumerate() {
        let a = (k as f64 / m * 360.0 - 90.0).to_radians();
        l.titled(out, "ellipse", Xfrm::new(cx + r * a.cos() - dd / 2.0, cy + r * a.sin() - dd / 2.0, dd, dd), k + 1, g);
    }
    l.titled(out, "ellipse", Xfrm::new(cx - hc / 2.0, cy - hc / 2.0, hc, hc), 0, hub);
}

fn radial_arrows(l: &L, out: &mut Vec<Item>, inward: bool) {
    let L { area, gs, .. } = *l;
    // Diverging Radial: arrows from the middle out to each node. Converging Radial: arrows
    // from each node into the middle.
    let Some((hub, rest)) = gs.split_first() else { return };
    let m = rest.len().max(1) as f64;
    let s = area.h.min(area.w);
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let hc = s * 0.32;
    let r = s * 0.38;
    let dd = (s * 0.24).min(2.0 * PI * r / m * 0.75);
    for (k, g) in rest.iter().enumerate() {
        let deg = k as f64 / m * 360.0 - 90.0;
        let a = deg.to_radians();
        let mid = (hc / 2.0 + r - dd / 2.0) / 2.0;
        let len = (r - dd / 2.0 - hc / 2.0) * 0.8;
        let (ax, ay) = (cx + mid * a.cos(), cy + mid * a.sin());
        l.arrow(out, Xfrm::new(ax - len / 2.0, ay - len * 0.25, len, len * 0.5), if inward { deg + 180.0 } else { deg }, k + 1);
        l.titled(out, "ellipse", Xfrm::new(cx + r * a.cos() - dd / 2.0, cy + r * a.sin() - dd / 2.0, dd, dd), k + 1, g);
    }
    l.titled(out, "ellipse", Xfrm::new(cx - hc / 2.0, cy - hc / 2.0, hc, hc), 0, hub);
}

fn concentric(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, nf, .. } = *l;
    // Concentric Circles: circles round one centre, each one's text in its band at the top.
    let s = area.h.min(area.w);
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let band = s / 2.0 / nf;
    for (i, _) in gs.iter().enumerate() {
        let dc = s - 2.0 * band * i as f64;
        l.plate(out, "ellipse", Xfrm::new(cx - dc / 2.0, cy - dc / 2.0, dc, dc), i, false);
    }
    for (i, g) in gs.iter().enumerate() {
        let dc = s - 2.0 * band * i as f64;
        let top = cy - dc / 2.0;
        let (h, w) = if i + 1 < n { (band, dc * 0.5) } else { (dc, dc * 0.75) };
        let mut t = text_shape("rect", Xfrm::new(cx - w / 2.0, top, w, h), &l.nodes(g), true);
        paint(l.d, &mut t, i, false);
        clear(&mut t);
        out.push((t, g.clone()));
    }
}

fn gear_row(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Gears in a Row: meshing gears, up and down in turn, each one's notes beside it.
    let w = area.w / (nf * 0.82 + 0.18);
    let s = w.min(area.h * 0.62);
    for (i, g) in gs.iter().enumerate() {
        let x = area.x + w * 0.82 * i as f64 + (w - s) / 2.0;
        let up = i % 2 == 0;
        let y = if up { area.y } else { area.y + area.h - s };
        l.head(out, "gear6", Xfrm::new(x, y, s, s), i, g);
        let ty = if up { area.y + s } else { area.y };
        l.notes(out, Xfrm::new(x - w * 0.1, ty, s + w * 0.2, area.h - s), i, g, Align::Center, if up { Anchor::Top } else { Anchor::Bottom });
    }
}

fn equation(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, nf, .. } = *l;
    // Equation: the parts added together, then an equals sign and the result.
    let unit = area.w / (nf + (nf - 1.0) * 0.45);
    let dc = unit.min(area.h * 0.8);
    let sign = unit * 0.45;
    let cy = area.y + area.h / 2.0;
    let mut x = area.x + (area.w - (dc * nf + sign * (nf - 1.0))) / 2.0;
    for (i, g) in gs.iter().enumerate() {
        l.titled(out, "ellipse", Xfrm::new(x, cy - dc / 2.0, dc, dc), i, g);
        x += dc;
        if i + 1 < n {
            let ss = sign * 0.8;
            l.plate(out, if i + 2 == n { "mathEqual" } else { "mathPlus" }, Xfrm::new(x + sign * 0.1, cy - ss / 2.0, ss, ss), i, true);
            x += sign;
        }
    }
}

fn swot(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, .. } = *l;
    // SWOT Analysis: four quadrants, each led by the first letter of its title.
    let (w, h) = (area.w / 2.0, area.h / 2.0);
    let (cx, cy) = (area.x + w, area.y + h);
    let b = h.min(w) * 0.42;
    for (i, g) in gs.iter().enumerate() {
        let (c, r) = ((i % 2) as f64, (i / 2) as f64);
        let x = Xfrm::new(area.x + c * w + 2.0, area.y + r * h + 2.0, w - 4.0, h - 4.0);
        let k = l.card(out, "rect", x, i, g);
        let (il, ir) = if c == 0.0 { (8.0, b * 1.15) } else { (b * 1.15, 8.0) };
        let (it, ib) = if r == 0.0 { (4.0, b * 0.6) } else { (b * 0.6, 4.0) };
        inset(&mut out[k].0, il, it, ir, ib);
        headline(&mut out[k].0, 18.0, Some(super::kit::dark(l.d, i, 75)));
    }
    for (i, g) in gs.iter().enumerate() {
        let (sx, sy) = ([-1.0, 1.0, -1.0, 1.0][i], [-1.0, -1.0, 1.0, 1.0][i]);
        let letter: String = l.title_of(g).chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default();
        let x = Xfrm::new(cx + sx * b * 0.55 - b / 2.0, cy + sy * b * 0.55 - b / 2.0, b, b);
        l.badge(out, "ellipse", x, i, &letter, false);
    }
}

fn quadrant_axes(l: &L, out: &mut Vec<Item>) {
    let L { d, area, gs, .. } = *l;
    // Quadrant with Axes: four quadrants on two axes; the fifth and sixth nodes label the
    // horizontal and vertical axes.
    let lab = area.h.min(area.w) * 0.12;
    let (x0, y0, w, h) = (area.x + lab, area.y, area.w - lab, area.h - lab);
    for (i, g) in gs.iter().take(4).enumerate() {
        let (c, r) = ((i % 2) as f64, (i / 2) as f64);
        let x = Xfrm::new(x0 + c * w / 2.0 + 3.0, y0 + r * h / 2.0 + 3.0, w / 2.0 - 6.0, h / 2.0 - 6.0);
        let k = l.card(out, "roundRect", x, i, g);
        out[k].0.fill = Some(Fill::solid(tint(d, i, if i == 1 { 40 } else { 75 })));
    }
    l.link(out, (x0, y0 + h), (x0 + w, y0 + h), 0, true);
    l.link(out, (x0, y0 + h), (x0, y0), 0, true);
    if let Some(g) = gs.get(4) {
        l.text(out, Xfrm::new(x0, y0 + h, w, lab), 4, g, Align::Center, Anchor::Middle);
    }
    if let Some(g) = gs.get(5) {
        let k = l.text(out, Xfrm::new(area.x + lab / 2.0 - h / 2.0, y0 + h / 2.0 - lab / 2.0, h, lab), 5, g, Align::Center, Anchor::Middle);
        if let Some(x) = &mut out[k].0.xfrm {
            x.rot = 270.0;
        }
    }
}

fn grid(l: &L, out: &mut Vec<Item>, heat: bool) {
    let L { d, area, gs, .. } = *l;
    // 3 × 3 Grid: nine cells in rows. Heat Grid: the cells shade from pale at the lower left to
    // full colour at the upper right.
    let (w, h) = (area.w / 3.0, area.h / 3.0);
    for (i, g) in gs.iter().enumerate() {
        let (c, r) = (i % 3, i / 3);
        let x = Xfrm::new(area.x + c as f64 * w + 2.0, area.y + r as f64 * h + 2.0, w - 4.0, h - 4.0);
        if heat {
            let level = c + 2 - r;
            let k = l.card(out, "rect", x, 0, g);
            out[k].0.fill = Some(Fill::solid(tint(d, 0, [85, 65, 45, 20, 0][level])));
            if level >= 3 {
                ink(&mut out[k].0, &turappt_model::ColorRef::scheme(super::SchemeSlot::Lt1));
            }
        } else {
            l.titled(out, "roundRect", x, i, g);
        }
    }
}

/// The band `i` of `n` of a triangle (or a funnel cut off at `tip` of its width) as a polygon
/// in a box of the band's widest width.
fn band_pts(i: usize, n: usize, inverted: bool, tip: f64) -> (Vec<(f64, f64)>, f64, f64) {
    let nf = n.max(1) as f64;
    let width = |t: f64| tip + (1.0 - tip) * t;
    let (a, b) = (i as f64 / nf, (i as f64 + 1.0) / nf);
    let (wt, wb) = if inverted { (width(1.0 - a), width(1.0 - b)) } else { (width(a), width(b)) };
    let w = wt.max(wb).max(1e-6);
    let (it, ib) = ((w - wt) / 2.0 / w, (w - wb) / 2.0 / w);
    (vec![(it, 0.0), (1.0 - it, 0.0), (1.0 - ib, 1.0), (ib, 1.0)], w, (wt + wb) / 2.0)
}

fn banded_list(l: &L, out: &mut Vec<Item>, funnel: bool) {
    let L { area, gs, n, nf, .. } = *l;
    // Pyramid List / Funnel List: the bands on the left, each band's text in a card beside it
    // joined by a line.
    let pw = (area.w * 0.4).min(area.h * 1.1);
    let bh = area.h / nf;
    let cx = area.x + pw / 2.0;
    for (i, _) in gs.iter().enumerate() {
        let (pts, w, _) = band_pts(i, n, funnel, if funnel { 0.2 } else { 0.0 });
        let x = Xfrm::new(cx - pw * w / 2.0, area.y + bh * i as f64, pw * w, bh * 0.94);
        let k = l.plate(out, "rect", x, i, false);
        out[k].0.geom = polygon(&pts, x);
    }
    let tx = area.x + pw + area.w * 0.06;
    for (i, g) in gs.iter().enumerate() {
        let y = area.y + bh * (i as f64 + 0.47);
        let (_, _, mid) = band_pts(i, n, funnel, if funnel { 0.2 } else { 0.0 });
        l.link(out, (cx + pw * mid / 2.0, y), (tx, y), i, false);
        let k = l.card(out, "roundRect", Xfrm::new(tx, area.y + bh * i as f64 + bh * 0.06, area.x + area.w - tx, bh * 0.82), i, g);
        super::kit::align(&mut out[k].0, Align::Left);
    }
}

fn layered_funnel(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, nf, .. } = *l;
    // Layered Funnel: bands narrowing downwards, each with its text inside.
    let pw = area.w.min(area.h * 1.8);
    let bh = area.h / nf;
    let cx = area.x + area.w / 2.0;
    for (i, g) in gs.iter().enumerate() {
        let (pts, w, mid) = band_pts(i, n, true, 0.3);
        let x = Xfrm::new(cx - pw * w / 2.0, area.y + bh * i as f64, pw * w, bh * 0.94);
        let k = l.poly(out, &pts, x, i, g);
        let ins = (x.w - pw * mid) / 2.0 + 6.0;
        inset(&mut out[k].0, ins, 2.0, ins, 2.0);
    }
}

fn stepped_pyramid(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Stepped Pyramid: blocks stacked, each wider than the one above it.
    let bh = area.h / nf;
    let cx = area.x + area.w / 2.0;
    for (i, g) in gs.iter().enumerate() {
        let w = area.w * (0.3 + 0.7 * (i as f64 + 1.0) / nf);
        l.titled(out, "rect", Xfrm::new(cx - w / 2.0, area.y + bh * i as f64 + 1.5, w, bh - 3.0), i, g);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pair {
    ProsCons,
    Versus,
    BeforeAfter,
}

fn two_columns(l: &L, out: &mut Vec<Item>, pair: Pair) {
    let L { area, gs, .. } = *l;
    // Pros and Cons, Versus, Before and After: two columns, each a heading over its points,
    // with a plus and minus, a "VS" disc or an arrow between them.
    let mid = area.w * if pair == Pair::ProsCons { 0.04 } else { 0.16 };
    let w = (area.w - mid) / 2.0;
    let hh = area.h * 0.2;
    for (i, g) in gs.iter().enumerate() {
        let x = area.x + i as f64 * (w + mid);
        let k = l.head(out, "roundRect", Xfrm::new(x, area.y, w, hh), i, g);
        if pair == Pair::ProsCons {
            inset(&mut out[k].0, hh * 0.9, 2.0, 6.0, 2.0);
            let s = hh * 0.6;
            l.plate(out, if i == 0 { "mathPlus" } else { "mathMinus" }, Xfrm::new(x + hh * 0.15, area.y + hh * 0.2, s, s), i, true);
        }
        l.pale(out, "rect", Xfrm::new(x, area.y + hh * 1.08, w, area.h - hh * 1.08), i, g);
    }
    let cx = area.x + w + mid / 2.0;
    match pair {
        Pair::Versus if gs.len() > 1 => {
            let s = mid * 0.9;
            l.badge(out, "ellipse", Xfrm::new(cx - s / 2.0, area.y + area.h * 0.55 - s / 2.0, s, s), 1, "VS", false);
        }
        Pair::BeforeAfter if gs.len() > 1 => {
            let s = mid * 0.8;
            l.arrow(out, Xfrm::new(cx - s / 2.0, area.y + area.h * 0.55 - s * 0.4, s, s * 0.8), 0.0, 0);
        }
        _ => {}
    }
}

fn comparison_columns(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Comparison Columns: a coloured heading per option over a pale column of its points.
    let w = area.w / nf;
    let hh = area.h * 0.2;
    for (i, g) in gs.iter().enumerate() {
        let x = area.x + w * i as f64 + w * 0.03;
        l.head(out, "round2SameRect", Xfrm::new(x, area.y, w * 0.94, hh), i, g);
        l.pale(out, "rect", Xfrm::new(x, area.y + hh, w * 0.94, area.h - hh), i, g);
    }
}

fn balance(l: &L, out: &mut Vec<Item>) {
    let L { d, area, gs, .. } = *l;
    // Balance: two weights on a beam over a pivot; the first side is the heavier.
    let cx = area.x + area.w / 2.0;
    let piv = area.h * 0.28;
    l.plate(out, "triangle", Xfrm::new(cx - piv * 0.6, area.y + area.h - piv, piv * 1.2, piv), 0, true);
    let beam_y = area.y + area.h - piv;
    let bw = area.w * 0.94;
    let mut beam = deco("rect", Xfrm::new(cx - bw / 2.0, beam_y - 3.0, bw, 6.0), -6.0);
    paint(d, &mut beam, 0, false);
    out.push((beam, vec![]));
    let rise = (bw / 2.0) * (6.0_f64).to_radians().sin();
    let bh = area.h * 0.5;
    for (i, g) in gs.iter().enumerate() {
        let side = if i == 0 { -1.0 } else { 1.0 };
        let ex = cx + side * bw * 0.32;
        let ey = beam_y - 3.0 - side * rise * 0.64;
        let w = area.w * 0.36;
        let bh = bh.min(ey - area.y);
        l.titled(out, "roundRect", Xfrm::new(ex - w / 2.0, ey - bh, w, bh), i, g);
    }
}

fn opposing_arrows(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, .. } = *l;
    // Opposing Arrows: two arrows meeting in the middle, each one's points below it.
    let w = area.w * 0.48;
    let h = area.h * 0.36;
    for (i, g) in gs.iter().enumerate() {
        let x = if i == 0 { area.x } else { area.x + area.w - w };
        let k = l.head(out, if i == 0 { "rightArrow" } else { "leftArrow" }, Xfrm::new(x, area.y, w, h), i, g);
        inset(&mut out[k].0, 4.0, 2.0, 4.0, 2.0);
        l.notes(out, Xfrm::new(x, area.y + h * 1.05, w, area.h - h * 1.05), i, g, Align::Center, Anchor::Top);
    }
}
