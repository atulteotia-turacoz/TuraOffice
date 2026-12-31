//! Infographic layouts that run along a path: processes, timelines, cycles and the clinical
//! layouts (patient journeys, mechanism-of-action flows and study design schematics).

use std::f64::consts::PI;

use turappt_model::text::Anchor;

use super::diagrams::hierarchy;
use super::kit::{anchor, clear, dark, headline, inset, plain, tint};
use super::layout::L;
use super::nodes::Item;
use super::paint::{deco, paint, text_shape};
use super::{Align, ColorRef, Fill, Geom, Line, SchemeSlot, Xfrm};

/// Draws layout `kind` when it is one of this module's; false otherwise.
pub(super) fn dispatch(kind: &str, l: &L, out: &mut Vec<Item>) -> bool {
    match kind {
        "arrowProcess" => arrow_process(l, out),
        "verticalChevronList" => vertical_chevron_list(l, out),
        "stepDown" => step_down(l, out),
        "numberedSteps" => numbered_steps(l, out),
        "circleProcess" => circle_process(l, out),
        "verticalArrowProcess" => vertical_arrow_process(l, out),
        "alternatingFlow" => alternating_flow(l, out),
        "snakeProcess" => snake_process(l, out),
        "phasedProcess" => phased_process(l, out),
        "growthSteps" => growth_steps(l, out),
        "convergingArrows" => converging(l, out, false),
        "divergingArrows" => converging(l, out, true),
        "hexagonProcess" => hexagon_process(l, out),
        "cascadeSteps" => cascade_steps(l, out),
        "verticalTimeline" => vertical_timeline(l, out),
        "milestoneTimeline" => milestone_timeline(l, out),
        "roadmap" => roadmap(l, out),
        "ganttPhases" => gantt_phases(l, out),
        "arrowTimeline" => arrow_timeline(l, out),
        "circleTimeline" => circle_timeline(l, out),
        "stemTimeline" => stem_timeline(l, out),
        "steppedTimeline" => stepped_timeline(l, out),
        "alternatingTimeline" => alternating_timeline(l, out),
        "ringCycle" => ring_cycle(l, out),
        "hubCycle" => hub_cycle(l, out),
        "hexagonCycle" => hexagon_cycle(l, out),
        "petalCycle" => petal_cycle(l, out),
        "arcSteps" => arc_steps(l, out),
        "patientJourney" => patient_journey(l, out),
        "journeyMap" => journey_map(l, out),
        "moaFlow" => moa_flow(l, out),
        "signalCascade" => signal_cascade(l, out),
        "parallelStudy" => parallel_study(l, out),
        "crossoverStudy" => crossover_study(&l.first(5), out),
        "singleArmStudy" => single_arm_study(l, out),
        "participantFlow" => participant_flow(l, out),
        "studyTimeline" => study_timeline(l, out),
        "treatmentAlgorithm" => treatment_algorithm(l, out),
        "dosingSchedule" => dosing_schedule(l, out),
        "developmentPipeline" => development_pipeline(l, out),
        _ => return false,
    }
    true
}

/// Chevron points (fractions of the box) for a chevron of point depth `f` (of the box width),
/// the first one flat at its back (`home`).
fn chevron_pts(f: f64, home: bool) -> Vec<(f64, f64)> {
    if home {
        vec![(0.0, 0.0), (1.0 - f, 0.0), (1.0, 0.5), (1.0 - f, 1.0), (0.0, 1.0)]
    } else {
        vec![(0.0, 0.0), (1.0 - f, 0.0), (1.0, 0.5), (1.0 - f, 1.0), (0.0, 1.0), (f, 0.5)]
    }
}

/// A row of `n` touching chevrons across `w` points starting at `x0`, `h` high: each one's box.
fn chevron_row(x0: f64, y: f64, w: f64, h: f64, n: usize) -> (Vec<Xfrm>, f64) {
    let nf = n.max(1) as f64;
    let point = (h * 0.35).min(w / nf * 0.35);
    let gap = point * 0.15;
    let step = (w - point + gap) / nf;
    let bw = step + point - gap;
    ((0..n).map(|i| Xfrm::new(x0 + i as f64 * step, y, bw, h)).collect(), point / bw)
}

fn arrow_process(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, .. } = *l;
    // Arrow Process: touching arrows across, each step's sub-points in a pale box below.
    let subs = gs.iter().any(|g| g.len() > 1);
    let h = if subs { area.h * 0.3 } else { (area.h * 0.45).min(area.w / n as f64 * 0.5) };
    let y = if subs { area.y } else { area.y + (area.h - h) / 2.0 };
    let (boxes, f) = chevron_row(area.x, y, area.w, h, n);
    for (i, g) in gs.iter().enumerate() {
        let x = boxes[i];
        let k = l.poly(out, &chevron_pts(f, i == 0), x, i, &g[..1]);
        inset(&mut out[k].0, if i == 0 { 6.0 } else { x.w * f + 2.0 }, 2.0, x.w * f * 0.6 + 2.0, 2.0);
        let step = if i + 1 < n { boxes[i + 1].x - x.x } else { x.w };
        l.pale(out, "rect", Xfrm::new(x.x + step * 0.05, y + h * 1.12, step * 0.85, (area.h - h * 1.12).max(1.0)), i, g);
    }
}

fn vertical_chevron_list(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Vertical Chevron List: downward chevrons down the left with the titles, each step's
    // sub-points in a box beside it.
    let f = 0.2;
    let step = area.h / (nf + 0.25);
    let hb = (step - step * 0.06) / (1.0 - f);
    let cw = (area.w * 0.22).min(hb * 1.4);
    for (i, g) in gs.iter().enumerate() {
        let y = area.y + i as f64 * step;
        let pts = [(0.0, 0.0), (0.5, f), (1.0, 0.0), (1.0, 1.0 - f), (0.5, 1.0), (0.0, 1.0 - f)];
        let k = l.poly(out, &pts, Xfrm::new(area.x, y, cw, hb), i, &g[..1]);
        inset(&mut out[k].0, 3.0, hb * f, 3.0, hb * f * 0.6);
        let bx = Xfrm::new(area.x + cw + area.w * 0.02, y + hb * f * 0.5, (area.w - cw - area.w * 0.02).max(1.0), step * 0.85);
        if let Some(k) = l.pale(out, "rect", bx, i, g) {
            anchor(&mut out[k].0, Anchor::Middle);
        }
    }
}

fn step_down(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, n, .. } = *l;
    // Step Down Process: each step lower and further right, joined by elbow arrows.
    let w = area.w / (nf * 0.85 + 0.15);
    let h = (area.h / nf * 0.78).min(w * 0.6);
    let (sx, sy) = ((area.w - w) / (nf - 1.0).max(1.0), (area.h - h) / (nf - 1.0).max(1.0));
    let boxes: Vec<Xfrm> = (0..n).map(|i| Xfrm::new(area.x + i as f64 * sx, area.y + i as f64 * sy, w, h)).collect();
    for i in 0..gs.len().saturating_sub(1) {
        let (a, b) = (boxes[i], boxes[i + 1]);
        let x = a.x + a.w * 0.25;
        l.link(out, (x, a.y + a.h), (x, b.y + b.h / 2.0), i, false);
        l.link(out, (x, b.y + b.h / 2.0), (b.x, b.y + b.h / 2.0), i, true);
    }
    for (i, g) in gs.iter().enumerate() {
        l.titled(out, "roundRect", boxes[i], i, g);
    }
}

fn numbered_steps(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Numbered Steps: a numbered disc per step on a line, the title and sub-points below.
    let w = area.w / nf;
    let dc = (w * 0.45).min(area.h * 0.28);
    let cy = area.y + dc / 2.0;
    l.link(out, (area.x + w / 2.0, cy), (area.x + area.w - w / 2.0, cy), 0, false);
    for (i, g) in gs.iter().enumerate() {
        let cx = area.x + w * (i as f64 + 0.5);
        l.badge(out, "ellipse", Xfrm::new(cx - dc / 2.0, cy - dc / 2.0, dc, dc), i, &(i + 1).to_string(), false);
        l.text(out, Xfrm::new(cx - w * 0.47, area.y + dc * 1.15, w * 0.94, area.h - dc * 1.15), i, g, Align::Center, Anchor::Top);
    }
}

fn circle_process(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Circle Process: circles joined by arrows, each step's sub-points under its circle.
    let w = area.w / nf;
    let subs = gs.iter().any(|g| g.len() > 1);
    let dc = (w * 0.7).min(area.h * if subs { 0.5 } else { 0.8 });
    let cy = if subs { area.y + dc / 2.0 } else { area.y + area.h / 2.0 };
    for i in 0..gs.len().saturating_sub(1) {
        let (a, b) = (area.x + w * (i as f64 + 0.5), area.x + w * (i as f64 + 1.5));
        l.link(out, (a + dc / 2.0, cy), (b - dc / 2.0, cy), i, true);
    }
    for (i, g) in gs.iter().enumerate() {
        let cx = area.x + w * (i as f64 + 0.5);
        l.head(out, "ellipse", Xfrm::new(cx - dc / 2.0, cy - dc / 2.0, dc, dc), i, g);
        l.notes(
            out,
            Xfrm::new(cx - w * 0.47, cy + dc * 0.55, w * 0.94, (area.y + area.h - cy - dc * 0.55).max(1.0)),
            i,
            g,
            Align::Center,
            Anchor::Top,
        );
    }
}

fn vertical_arrow_process(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Vertical Arrow Process: full-width bars pointing down, stacked, each with its sub-points.
    let f = 0.22;
    let step = area.h / (nf + f);
    let hb = (step - step * 0.06) / (1.0 - f);
    for (i, g) in gs.iter().enumerate() {
        let x = Xfrm::new(area.x, area.y + i as f64 * step, area.w, hb);
        let top = if i == 0 { vec![(0.0, 0.0), (1.0, 0.0)] } else { vec![(0.0, 0.0), (0.5, f), (1.0, 0.0)] };
        let mut pts = top;
        pts.extend([(1.0, 1.0 - f), (0.5, 1.0), (0.0, 1.0 - f)]);
        let k = l.poly(out, &pts, x, i, g);
        inset(&mut out[k].0, area.w * 0.08, if i == 0 { 2.0 } else { hb * f }, area.w * 0.08, hb * f * 0.6);
    }
}

fn alternating_flow(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, n, .. } = *l;
    // Alternating Flow: boxes up and down in turn, arrows zigzagging between them.
    let bw = (area.w / (nf * 0.6 + 0.4)).min(area.w);
    let bh = area.h * 0.4;
    let step = if n > 1 { (area.w - bw) / (nf - 1.0) } else { 0.0 };
    let boxes: Vec<Xfrm> = (0..n)
        .map(|i| {
            Xfrm::new(
                area.x + if n > 1 { i as f64 * step } else { (area.w - bw) / 2.0 },
                if i % 2 == 0 { area.y } else { area.y + area.h - bh },
                bw,
                bh,
            )
        })
        .collect();
    for i in 0..gs.len().saturating_sub(1) {
        let (a, b) = (boxes[i], boxes[i + 1]);
        let (ya, yb) = if i % 2 == 0 { (a.y + a.h, b.y) } else { (a.y, b.y + b.h) };
        l.link(out, (a.x + a.w * 0.65, ya), (b.x + b.w * 0.35, yb), i, true);
    }
    for (i, g) in gs.iter().enumerate() {
        l.titled(out, "roundRect", boxes[i], i, g);
    }
}

fn snake_process(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, nf, .. } = *l;
    // Snake Process: rows read left to right, then right to left, joined at the ends.
    let cols = ((nf * area.w / area.h.max(1.0) / 1.5).sqrt().ceil() as usize).clamp(1, n);
    let rows = n.div_ceil(cols);
    let (cw, rh) = (area.w / cols as f64, area.h / rows as f64);
    let (bw, bh) = (cw * 0.74, (rh * 0.62).min(cw * 0.5));
    let place = |i: usize| {
        let (r, c) = (i / cols, i % cols);
        let c = if r % 2 == 1 { cols - 1 - c } else { c };
        Xfrm::new(area.x + c as f64 * cw + (cw - bw) / 2.0, area.y + r as f64 * rh + (rh - bh) / 2.0, bw, bh)
    };
    for i in 0..gs.len().saturating_sub(1) {
        let (a, b) = (place(i), place(i + 1));
        if (a.y - b.y).abs() < 1e-6 {
            let (from, to) = if b.x > a.x { (a.x + a.w, b.x) } else { (a.x, b.x + b.w) };
            l.link(out, (from, a.y + a.h / 2.0), (to, b.y + b.h / 2.0), i, true);
        } else {
            l.link(out, (a.x + a.w / 2.0, a.y + a.h), (b.x + b.w / 2.0, b.y), i, true);
        }
    }
    for (i, g) in gs.iter().enumerate() {
        l.titled(out, "roundRect", place(i), i, g);
    }
}

fn phased_process(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Phased Process: one broad arrow carrying the phase names, each phase's details in a box
    // hanging below it.
    let band = area.h * 0.24;
    l.plate(out, "rightArrow", Xfrm::new(area.x, area.y, area.w, band), 0, true);
    let w = area.w * 0.92 / nf;
    for (i, g) in gs.iter().enumerate() {
        let x = area.x + i as f64 * w;
        l.head(out, "roundRect", Xfrm::new(x + w * 0.06, area.y + band * 0.22, w * 0.88, band * 0.56), i, g);
        if g.len() > 1 {
            let cx = x + w / 2.0;
            l.link(out, (cx, area.y + band * 0.78), (cx, area.y + band * 1.25), i, false);
        }
        l.pale(out, "rect", Xfrm::new(x + w * 0.04, area.y + band * 1.25, w * 0.92, (area.h - band * 1.25).max(1.0)), i, g);
    }
}

fn growth_steps(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Growth Steps: circles growing as they climb from lower left to upper right along an arrow.
    let w = area.w / nf;
    let size = |i: usize| (w * 0.55).min(area.h * 0.38) * (0.65 + 0.35 * (i as f64 + 1.0) / nf);
    let pos = |i: usize| {
        let t = if nf > 1.0 { i as f64 / (nf - 1.0) } else { 0.5 };
        (area.x + w * (i as f64 + 0.5), area.y + area.h * 0.62 - t * area.h * 0.42)
    };
    if gs.len() > 1 {
        let (a, b) = (pos(0), pos(gs.len() - 1));
        l.link(out, (a.0, a.1 + size(0) * 0.6), (b.0 + w * 0.45, b.1 - size(gs.len() - 1) * 0.1), 0, true);
    }
    for (i, g) in gs.iter().enumerate() {
        let (cx, cy) = pos(i);
        let s = size(i);
        l.head(out, "ellipse", Xfrm::new(cx - s / 2.0, cy - s / 2.0, s, s), i, g);
        l.notes(out, Xfrm::new(cx - w * 0.48, cy + s * 0.55, w * 0.96, (area.y + area.h - cy - s * 0.55).max(1.0)), i, g, Align::Center, Anchor::Top);
    }
}

fn converging(l: &L, out: &mut Vec<Item>, diverging: bool) {
    let L { area, gs, .. } = *l;
    // Converging Arrows: the inputs down one side, arrows meeting at the last node. Diverging
    // Arrows: the first node branching out to the others.
    let (hub, rest): (&Vec<usize>, &[Vec<usize>]) = if diverging {
        match gs.split_first() {
            Some((h, r)) => (h, r),
            None => return,
        }
    } else {
        match gs.split_last() {
            Some((h, r)) => (h, r),
            None => return,
        }
    };
    let m = rest.len().max(1) as f64;
    let rh = area.h / m;
    let (bw, bh) = (area.w * 0.32, (rh * 0.75).min(area.w * 0.2));
    let dc = area.h.min(area.w * 0.32) * 0.8;
    let (bx, hx) = if diverging { (area.x + area.w - bw, area.x) } else { (area.x, area.x + area.w - dc) };
    let hc = (hx + dc / 2.0, area.y + area.h / 2.0);
    let hub_i = if diverging { 0 } else { gs.len() - 1 };
    for k in 0..rest.len() {
        let y = area.y + rh * (k as f64 + 0.5);
        if diverging {
            l.link(out, (hc.0 + dc / 2.0, hc.1), (bx, y), k + 1, true);
        } else {
            l.link(out, (bx + bw, y), (hc.0 - dc / 2.0, hc.1), k, true);
        }
    }
    for (k, g) in rest.iter().enumerate() {
        let i = if diverging { k + 1 } else { k };
        l.titled(out, "roundRect", Xfrm::new(bx, area.y + rh * (k as f64 + 0.5) - bh / 2.0, bw, bh), i, g);
    }
    l.titled(out, "ellipse", Xfrm::new(hx, hc.1 - dc / 2.0, dc, dc), hub_i, hub);
}

fn hexagon_process(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Hexagon Process: hexagons side by side, every other one lower, like a strip of honeycomb.
    let w = (area.w / (nf * 0.78 + 0.22)).min(area.h / 1.5 / 0.87);
    let h = w * 0.87;
    let span = w * (nf * 0.78 + 0.22);
    let x0 = area.x + (area.w - span) / 2.0;
    let y0 = area.y + (area.h - h * 1.5) / 2.0;
    for (i, g) in gs.iter().enumerate() {
        let x = Xfrm::new(x0 + i as f64 * w * 0.78, y0 + if i % 2 == 1 { h * 0.5 } else { 0.0 }, w, h);
        let k = l.poly(out, &[(0.25, 0.0), (0.75, 0.0), (1.0, 0.5), (0.75, 1.0), (0.25, 1.0), (0.0, 0.5)], x, i, g);
        inset(&mut out[k].0, w * 0.18, 2.0, w * 0.18, 2.0);
    }
}

fn cascade_steps(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Cascade Steps: bars stepping in from the left, each led by a numbered disc.
    let rh = area.h / nf;
    let bh = rh * 0.8;
    let dx = (area.w * 0.25) / nf;
    for (i, g) in gs.iter().enumerate() {
        let x = area.x + dx * i as f64;
        let y = area.y + rh * i as f64 + (rh - bh) / 2.0;
        let k = l.titled_left(out, Xfrm::new(x + bh * 0.5, y, (area.x + area.w - x - bh * 0.5).max(1.0), bh), i, g);
        inset(&mut out[k].0, bh * 0.65, 2.0, 6.0, 2.0);
        l.badge(out, "ellipse", Xfrm::new(x, y - bh * 0.05, bh * 1.1, bh * 1.1), i, &(i + 1).to_string(), true);
    }
}

impl L<'_> {
    /// A titled rounded bar with its text left-aligned.
    fn titled_left(&self, out: &mut Vec<Item>, x: Xfrm, i: usize, g: &[usize]) -> usize {
        self.titled(out, "roundRect", x, i, g);
        let k = out.len() - 1;
        super::kit::align(&mut out[k].0, Align::Left);
        k
    }

    /// The group's title as clear text in accent `i`'s dark shade, bold.
    fn caption(&self, out: &mut Vec<Item>, x: Xfrm, i: usize, g: &[usize], a: Align, at: Anchor) -> usize {
        let k = self.text(out, x, i, &g[..1.min(g.len())], a, at);
        headline(&mut out[k].0, 16.0, Some(dark(self.d, i, 75)));
        k
    }
}

fn vertical_timeline(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Vertical Timeline: a line down the page with a dot per entry, the date (title) on the
    // left and what happened (sub-points) on the right.
    let lx = area.x + area.w * 0.28;
    let rh = area.h / nf;
    l.link(out, (lx, area.y), (lx, area.y + area.h), 0, false);
    for (i, g) in gs.iter().enumerate() {
        let cy = area.y + rh * (i as f64 + 0.5);
        let dot = (rh * 0.3).min(14.0);
        l.plate(out, "ellipse", Xfrm::new(lx - dot / 2.0, cy - dot / 2.0, dot, dot), i, false);
        if g.len() > 1 {
            l.caption(out, Xfrm::new(area.x, cy - rh * 0.45, lx - area.x - dot, rh * 0.9), i, g, Align::Right, Anchor::Middle);
            l.notes(out, Xfrm::new(lx + dot, cy - rh * 0.45, area.x + area.w - lx - dot, rh * 0.9), i, g, Align::Left, Anchor::Middle);
        } else {
            l.caption(out, Xfrm::new(lx + dot, cy - rh * 0.45, area.x + area.w - lx - dot, rh * 0.9), i, g, Align::Left, Anchor::Middle);
        }
    }
}

fn milestone_timeline(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Milestone Timeline: diamonds on a line, the milestone above and its details below.
    let mid = area.y + area.h * 0.45;
    let bar = (area.h * 0.025).max(2.0);
    l.plate(out, "rect", Xfrm::new(area.x, mid - bar / 2.0, area.w, bar), 0, true);
    let w = area.w / nf;
    for (i, g) in gs.iter().enumerate() {
        let cx = area.x + w * (i as f64 + 0.5);
        let s = (w * 0.3).min(area.h * 0.12);
        l.plate(out, "diamond", Xfrm::new(cx - s / 2.0, mid - s / 2.0, s, s), i, false);
        l.caption(out, Xfrm::new(cx - w * 0.48, area.y, w * 0.96, mid - s * 0.6 - area.y), i, g, Align::Center, Anchor::Bottom);
        l.notes(out, Xfrm::new(cx - w * 0.48, mid + s * 0.6, w * 0.96, area.y + area.h - mid - s * 0.6), i, g, Align::Center, Anchor::Top);
    }
}

fn roadmap(l: &L, out: &mut Vec<Item>) {
    let L { d, area, gs, nf, .. } = *l;
    // Roadmap: a road across the middle with numbered stops, a card for each stop above and
    // below in turn.
    let road = area.h * 0.16;
    let mid = area.y + area.h / 2.0;
    let mut r = deco("roundRect", Xfrm::new(area.x, mid - road / 2.0, area.w, road), 0.0);
    paint(d, &mut r, 0, false);
    r.fill = Some(Fill::solid(
        ColorRef::scheme(SchemeSlot::Tx1).with(turappt_model::ColorTransform::LumMod(65_000)).with(turappt_model::ColorTransform::LumOff(35_000)),
    ));
    r.line = Some(Line::none());
    r.effects = None;
    out.push((r, vec![]));
    let mut lane = super::paint::line_shape((area.x + road * 0.3, mid), (area.x + area.w - road * 0.3, mid));
    lane.line =
        Some(Line { dash: Some(turappt_model::style::Dash::Preset { name: "dash".into() }), ..Line::solid(ColorRef::scheme(SchemeSlot::Lt1), 1.5) });
    out.push((lane, vec![]));
    let w = area.w / nf;
    for (i, g) in gs.iter().enumerate() {
        let cx = area.x + w * (i as f64 + 0.5);
        let s = road * 0.8;
        l.badge(out, "ellipse", Xfrm::new(cx - s / 2.0, mid - s / 2.0, s, s), i, &(i + 1).to_string(), false);
        let ch = area.h / 2.0 - road * 0.75;
        let y = if i % 2 == 0 { area.y } else { mid + road * 0.75 };
        l.titled(out, "roundRect", Xfrm::new(cx - w * 0.47, y, w * 0.94, ch), i, g);
    }
}

fn gantt_phases(l: &L, out: &mut Vec<Item>) {
    let L { d, area, gs, nf, .. } = *l;
    // Phase Plan: a row per phase, its name on the left and a bar along the time axis, each
    // bar starting before the last one ends.
    let lw = area.w * 0.24;
    let (tx, tw) = (area.x + lw, area.w - lw);
    for k in 0..=gs.len() + 1 {
        let x = tx + tw * k as f64 / (nf + 1.0);
        let mut g = super::paint::line_shape((x, area.y), (x, area.y + area.h));
        g.line = Some(Line::solid(tint(d, 0, 75), 0.75));
        out.push((g, vec![]));
    }
    let rh = area.h / nf;
    for (i, g) in gs.iter().enumerate() {
        let y = area.y + rh * i as f64;
        l.caption(out, Xfrm::new(area.x, y, lw * 0.95, rh), i, g, Align::Right, Anchor::Middle);
        let x = Xfrm::new(tx + tw * i as f64 / (nf + 1.0), y + rh * 0.18, tw * 2.0 / (nf + 1.0), rh * 0.64);
        if g.len() > 1 {
            let mut sh = text_shape("roundRect", x, &l.nodes(&g[1..]), false);
            paint(d, &mut sh, i, false);
            plain(&mut sh, Align::Left);
            anchor(&mut sh, Anchor::Middle);
            out.push((sh, g[1..].to_vec()));
        } else {
            l.plate(out, "roundRect", x, i, false);
        }
    }
}

fn arrow_timeline(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, .. } = *l;
    // Arrow Timeline: a band of touching arrows with the dates, the events above and below in
    // turn.
    let h = area.h * 0.2;
    let y = area.y + (area.h - h) / 2.0;
    let (boxes, f) = chevron_row(area.x, y, area.w, h, n);
    for (i, g) in gs.iter().enumerate() {
        let x = boxes[i];
        let k = l.poly(out, &chevron_pts(f, i == 0), x, i, &g[..1]);
        inset(&mut out[k].0, if i == 0 { 4.0 } else { x.w * f + 2.0 }, 1.0, x.w * f * 0.6 + 2.0, 1.0);
        let up = i % 2 == 0;
        let ty = if up { area.y } else { y + h * 1.1 };
        l.notes(out, Xfrm::new(x.x, ty, x.w, (area.h - h * 1.1) / 2.0), i, g, Align::Center, if up { Anchor::Bottom } else { Anchor::Top });
    }
}

fn circle_timeline(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Circle Timeline: dated circles on a line, the events above and below in turn.
    let mid = area.y + area.h / 2.0;
    let w = area.w / nf;
    let dc = (w * 0.6).min(area.h * 0.3);
    l.link(out, (area.x, mid), (area.x + area.w, mid), 0, false);
    for (i, g) in gs.iter().enumerate() {
        let cx = area.x + w * (i as f64 + 0.5);
        l.head(out, "ellipse", Xfrm::new(cx - dc / 2.0, mid - dc / 2.0, dc, dc), i, g);
        let up = i % 2 == 0;
        let th = area.h / 2.0 - dc * 0.6;
        l.notes(
            out,
            Xfrm::new(cx - w * 0.6, if up { area.y } else { mid + dc * 0.6 }, w * 1.2, th),
            i,
            g,
            Align::Center,
            if up { Anchor::Bottom } else { Anchor::Top },
        );
    }
}

fn stem_timeline(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Stem Timeline: entries on stems of two lengths, above and below a line in turn.
    let mid = area.y + area.h / 2.0;
    let w = area.w / nf;
    l.link(out, (area.x, mid), (area.x + area.w, mid), 0, true);
    for (i, g) in gs.iter().enumerate() {
        let cx = area.x + w * (i as f64 + 0.5);
        let up = i % 2 == 0;
        let len = area.h * if (i / 2) % 2 == 0 { 0.18 } else { 0.3 };
        let end = if up { mid - len } else { mid + len };
        l.link(out, (cx, mid), (cx, end), i, false);
        let dot = (area.h * 0.04).max(5.0);
        l.plate(out, "ellipse", Xfrm::new(cx - dot / 2.0, end - dot / 2.0, dot, dot), i, false);
        let th = (area.h / 2.0 - len - dot).max(area.h * 0.12);
        let ty = if up { end - dot - th } else { end + dot };
        l.text(out, Xfrm::new(cx - w * 0.75, ty, w * 1.5, th), i, g, Align::Center, if up { Anchor::Bottom } else { Anchor::Top });
    }
}

fn stepped_timeline(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Stepped Timeline: a staircase climbing to the right, an entry on each tread.
    let w = area.w / nf;
    let rise = area.h * 0.55 / nf;
    let base = area.y + area.h;
    for (i, g) in gs.iter().enumerate() {
        let x0 = area.x + w * i as f64;
        let y = base - rise * (i as f64 + 1.0);
        l.link(out, (x0, y), (x0 + w, y), i, false);
        l.link(out, (x0, y + rise), (x0, y), i, false);
        let dot = (rise * 0.4).clamp(4.0, 12.0);
        l.plate(out, "ellipse", Xfrm::new(x0 - dot / 2.0, y - dot / 2.0, dot, dot), i, false);
        l.text(out, Xfrm::new(x0 + 2.0, area.y + (y - area.y) * 0.1, w - 4.0, (y - area.y) * 0.85), i, g, Align::Left, Anchor::Bottom);
    }
}

fn alternating_timeline(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Alternating Vertical Timeline: a spine down the middle, cards to the left and right in turn.
    let cx = area.x + area.w / 2.0;
    let rh = area.h / nf;
    l.link(out, (cx, area.y), (cx, area.y + area.h), 0, false);
    for (i, g) in gs.iter().enumerate() {
        let cy = area.y + rh * (i as f64 + 0.5);
        let dot = (rh * 0.25).min(14.0);
        l.plate(out, "ellipse", Xfrm::new(cx - dot / 2.0, cy - dot / 2.0, dot, dot), i, false);
        let cw = area.w * 0.42;
        let x = if i % 2 == 0 { cx - dot - cw } else { cx + dot };
        l.titled(out, "roundRect", Xfrm::new(x, cy - rh * 0.42, cw, rh * 0.84), i, g);
    }
}

fn ring_cycle(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Ring Cycle: a ring cut into coloured arcs, each one's text outside it.
    let s = area.h.min(area.w) * 0.72;
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    for (i, _) in gs.iter().enumerate() {
        let a0 = i as f64 / nf * 360.0 - 90.0 + 2.0;
        let a1 = (i as f64 + 1.0) / nf * 360.0 - 90.0 - 2.0;
        let k = l.plate(out, "blockArc", Xfrm::new(cx - s / 2.0, cy - s / 2.0, s, s), i, false);
        let ang = |a: f64| (a.rem_euclid(360.0) * 60_000.0).round();
        out[k].0.geom = Geom::Preset { name: "blockArc".into(), adj: vec![ang(a0), ang(a1), 14_000.0] };
    }
    let tw = (area.w - s) / 2.0 * 0.95;
    for (i, g) in gs.iter().enumerate() {
        let m = ((i as f64 + 0.5) / nf * 360.0 - 90.0).to_radians();
        let (px, py) = (cx + s * 0.55 * m.cos(), cy + s * 0.55 * m.sin());
        let th = area.h * 0.3;
        let (x, a) = if m.cos() > 0.15 {
            (px, Align::Left)
        } else if m.cos() < -0.15 {
            (px - tw, Align::Right)
        } else {
            (px - tw / 2.0, Align::Center)
        };
        let x = x.clamp(area.x, area.x + area.w - tw);
        let y = (py - th / 2.0 + m.sin() * th * 0.35).clamp(area.y, area.y + area.h - th);
        l.text(out, Xfrm::new(x, y, tw, th), i, g, a, Anchor::Middle);
    }
}

fn hub_cycle(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, .. } = *l;
    // Cycle with Centre: the first node in the middle, the others turning round it.
    let Some((hub, rest)) = gs.split_first() else { return };
    let m = rest.len().max(1) as f64;
    let r = area.h.min(area.w) * 0.36;
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let dd = (r * 0.72).min(2.0 * PI * r / m * 0.55);
    for (k, g) in rest.iter().enumerate() {
        let a = (k as f64 / m * 360.0 - 90.0).to_radians();
        l.titled(out, "ellipse", Xfrm::new(cx + r * a.cos() - dd / 2.0, cy + r * a.sin() - dd / 2.0, dd, dd), k + 1, g);
        if rest.len() > 1 {
            let mm = ((k as f64 + 0.5) / m * 360.0 - 90.0).to_radians();
            let s = (dd * 0.3).max(6.0);
            l.arrow(out, Xfrm::new(cx + r * mm.cos() - s / 2.0, cy + r * mm.sin() - s * 0.4, s, s * 0.8), (k as f64 + 0.5) / m * 360.0, k + 1);
        }
    }
    let hc = r * 0.85;
    l.titled(out, "ellipse", Xfrm::new(cx - hc / 2.0, cy - hc / 2.0, hc, hc), 0, hub);
}

fn hexagon_cycle(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Hexagon Cycle: hexagons round a circle.
    let r = area.h.min(area.w) * 0.34;
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let w = (r * 0.95).min(2.0 * PI * r / nf * 0.8);
    let h = w * 0.87;
    for (i, g) in gs.iter().enumerate() {
        let a = (i as f64 / nf * 360.0 - 90.0).to_radians();
        let x = Xfrm::new(cx + r * a.cos() - w / 2.0, cy + r * a.sin() - h / 2.0, w, h);
        let k = l.poly(out, &[(0.25, 0.0), (0.75, 0.0), (1.0, 0.5), (0.75, 1.0), (0.25, 1.0), (0.0, 0.5)], x, i, g);
        inset(&mut out[k].0, w * 0.16, 1.0, w * 0.16, 1.0);
    }
}

fn petal_cycle(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, .. } = *l;
    // Petal Cycle: overlapping see-through petals round the first node.
    let Some((hub, rest)) = gs.split_first() else { return };
    let m = rest.len().max(1) as f64;
    let s = area.h.min(area.w);
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let hc = s * 0.34;
    let r = s * 0.31;
    let dd = (s * 0.36).min(2.0 * PI * r / m * 0.85);
    for (k, g) in rest.iter().enumerate() {
        let a = (k as f64 / m * 360.0 - 90.0).to_radians();
        l.titled(out, "ellipse", Xfrm::new(cx + r * a.cos() - dd / 2.0, cy + r * a.sin() - dd / 2.0, dd, dd), k + 1, g);
        let j = out.len() - 1;
        if let Some(Fill::Solid { color: c }) = &mut out[j].0.fill {
            *c = c.clone().with(turappt_model::ColorTransform::Alpha(70_000));
        }
    }
    l.titled(out, "ellipse", Xfrm::new(cx - hc / 2.0, cy - hc / 2.0, hc, hc), 0, hub);
}

fn arc_steps(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Arc Steps: circles along a rising half circle.
    let r = (area.w / 2.0 * 0.82).min(area.h * 0.78);
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h * 0.5 + r * 0.45);
    let dd = (r * 0.5).min(PI * r / nf * 0.8);
    let k = l.plate(out, "blockArc", Xfrm::new(cx - r, cy - r, 2.0 * r, 2.0 * r), 0, true);
    out[k].0.geom = Geom::Preset { name: "blockArc".into(), adj: vec![180.0 * 60_000.0, 0.0, 1_500.0] };
    for (i, g) in gs.iter().enumerate() {
        let t = if nf > 1.0 { i as f64 / (nf - 1.0) } else { 0.5 };
        let a = (180.0 + t * 180.0_f64).to_radians();
        let (px, py) = (cx + r * a.cos(), cy + r * a.sin());
        let y = py.min(area.y + area.h - dd).max(area.y);
        l.titled(
            out,
            "ellipse",
            Xfrm::new((px - dd / 2.0).clamp(area.x, area.x + area.w - dd), y - if py > area.y + dd / 2.0 { dd / 2.0 } else { 0.0 }, dd, dd),
            i,
            g,
        );
    }
}

fn patient_journey(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Patient Journey: a winding path through numbered stages, each stage's text on the outer
    // side of the bend.
    let w = area.w / nf;
    let mid = area.y + area.h / 2.0;
    let amp = area.h * 0.12;
    let pt = |i: usize| (area.x + w * (i as f64 + 0.5), mid + if i.is_multiple_of(2) { -amp } else { amp });
    for i in 0..gs.len().saturating_sub(1) {
        let (a, b) = (pt(i), pt(i + 1));
        l.link(out, a, b, i, false);
        let k = out.len() - 1;
        if let Some(line) = &mut out[k].0.line {
            line.width = Some(4.0);
        }
    }
    for (i, g) in gs.iter().enumerate() {
        let (cx, cy) = pt(i);
        let s = (w * 0.38).min(area.h * 0.18);
        l.badge(out, "ellipse", Xfrm::new(cx - s / 2.0, cy - s / 2.0, s, s), i, &(i + 1).to_string(), false);
        let up = i % 2 == 0;
        let th = if up { cy - s / 2.0 - area.y } else { area.y + area.h - cy - s / 2.0 }.max(1.0);
        let ty = if up { area.y } else { cy + s / 2.0 };
        l.text(out, Xfrm::new(cx - w * 0.55, ty, w * 1.1, th), i, g, Align::Center, if up { Anchor::Bottom } else { Anchor::Top });
    }
}

fn journey_map(l: &L, out: &mut Vec<Item>) {
    let L { d, area, gs, n, .. } = *l;
    // Journey Map: the stages as arrows across the top, each sub-point (a touchpoint) its own
    // card in the column below.
    let h = area.h * 0.2;
    let (boxes, f) = chevron_row(area.x, area.y, area.w, h, n);
    for (i, g) in gs.iter().enumerate() {
        let x = boxes[i];
        let k = l.poly(out, &chevron_pts(f, i == 0), x, i, &g[..1]);
        inset(&mut out[k].0, if i == 0 { 4.0 } else { x.w * f + 2.0 }, 1.0, x.w * f * 0.6 + 2.0, 1.0);
        let subs = &g[1..];
        let ch = (area.h - h * 1.1) / subs.len().max(3) as f64;
        let col = if i + 1 < n { boxes[i + 1].x - x.x } else { x.w };
        for (j, k) in subs.iter().enumerate() {
            let y = area.y + h * 1.1 + ch * j as f64;
            let node = l.nodes(&[*k]);
            let mut sh = text_shape("roundRect", Xfrm::new(x.x + col * 0.06, y + ch * 0.06, col * 0.82, ch * 0.88), &node, false);
            paint(d, &mut sh, i, true);
            plain(&mut sh, Align::Center);
            anchor(&mut sh, Anchor::Middle);
            out.push((sh, vec![*k]));
        }
    }
}

fn moa_flow(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, nf, .. } = *l;
    // Mechanism of Action: drug, target, pathway and effect as differently shaped steps joined
    // by arrows, each step's notes underneath.
    let gap = area.w * 0.05;
    let w = ((area.w - gap * (nf - 1.0)) / nf).max(1.0);
    let subs = gs.iter().any(|g| g.len() > 1);
    let h = (w * 0.75).min(area.h * if subs { 0.45 } else { 0.7 });
    let y = if subs { area.y } else { area.y + (area.h - h) / 2.0 };
    let shapes = ["ellipse", "hexagon", "roundRect", "octagon", "snip2DiagRect", "flowChartTerminator"];
    for (i, g) in gs.iter().enumerate() {
        let x = area.x + i as f64 * (w + gap);
        let k = l.head(out, shapes[i % shapes.len()], Xfrm::new(x, y, w, h), i, g);
        if shapes[i % shapes.len()] == "hexagon" {
            inset(&mut out[k].0, w * 0.15, 2.0, w * 0.15, 2.0);
        }
        if i + 1 < n {
            let a = gap * 0.8;
            l.arrow(out, Xfrm::new(x + w + gap * 0.1, y + h / 2.0 - a * 0.4, a, a * 0.8), 0.0, i);
        }
        l.notes(
            out,
            Xfrm::new(x - gap * 0.4, y + h * 1.05, w + gap * 0.8, (area.y + area.h - y - h * 1.05).max(1.0)),
            i,
            g,
            Align::Center,
            Anchor::Top,
        );
    }
}

fn signal_cascade(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, n, .. } = *l;
    // Signalling Cascade: each step below and right of the last, joined by bent arrows, notes
    // beside each step.
    let rh = area.h / nf;
    let bh = rh * 0.7;
    let bw = (area.w * 0.3).min(area.w / (nf * 0.5 + 0.6));
    let dx = if n > 1 { (area.w * 0.55 - bw * 0.2) / (nf - 1.0) } else { 0.0 };
    let boxes: Vec<Xfrm> = (0..n).map(|i| Xfrm::new(area.x + dx * i as f64, area.y + rh * i as f64 + (rh - bh) / 2.0, bw, bh)).collect();
    for i in 0..gs.len().saturating_sub(1) {
        let (a, b) = (boxes[i], boxes[i + 1]);
        let x = a.x + a.w * 0.3;
        l.link(out, (x, a.y + a.h), (x, b.y + b.h / 2.0), i, false);
        l.link(out, (x, b.y + b.h / 2.0), (b.x, b.y + b.h / 2.0), i, true);
    }
    for (i, g) in gs.iter().enumerate() {
        let b = boxes[i];
        l.head(out, "roundRect", b, i, g);
        l.notes(out, Xfrm::new(b.x + b.w + 4.0, b.y, (area.x + area.w - b.x - b.w - 4.0).max(1.0), b.h), i, g, Align::Left, Anchor::Middle);
    }
}

fn parallel_study(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, .. } = *l;
    // Parallel-Group Study Design: the population, randomisation, one box per arm side by side
    // in time, then follow-up. Nodes: population, randomisation, the arms, follow-up.
    let mid = area.y + area.h / 2.0;
    let cw = area.w * 0.18;
    let pop = Xfrm::new(area.x, mid - area.h * 0.2, cw, area.h * 0.4);
    let rs = (area.w * 0.12).min(area.h * 0.3);
    let rnd = Xfrm::new(area.x + cw + area.w * 0.05, mid - rs / 2.0, rs, rs);
    let follow = n >= 4;
    let arms: &[Vec<usize>] = if n > 2 { &gs[2..if follow { n - 1 } else { n }] } else { &[] };
    let ax = rnd.x + rs + area.w * 0.08;
    let aw = if follow { area.x + area.w - cw - area.w * 0.06 - ax } else { area.x + area.w - ax };
    let m = arms.len().max(1) as f64;
    let rh = area.h / m;
    let fu = Xfrm::new(area.x + area.w - cw, mid - area.h * 0.2, cw, area.h * 0.4);
    if n > 1 {
        l.link(out, (pop.x + pop.w, mid), (rnd.x, mid), 0, true);
    }
    let jx = rnd.x + rs + area.w * 0.04;
    for k in 0..arms.len() {
        let ay = area.y + rh * (k as f64 + 0.5);
        l.link(out, (rnd.x + rs, mid), (jx, mid), k + 2, false);
        l.link(out, (jx, mid), (jx, ay), k + 2, false);
        l.link(out, (jx, ay), (ax, ay), k + 2, true);
        if follow {
            l.link(out, (ax + aw, ay), (fu.x, mid), k + 2, true);
        }
    }
    if let Some(g) = gs.first() {
        l.titled(out, "roundRect", pop, 0, g);
    }
    if let Some(g) = gs.get(1) {
        l.titled(out, "ellipse", rnd, 1, g);
        let k = out.len() - 1;
        inset(&mut out[k].0, 1.0, 1.0, 1.0, 1.0);
    }
    for (k, g) in arms.iter().enumerate() {
        l.titled(out, "rect", Xfrm::new(ax, area.y + rh * k as f64 + rh * 0.12, aw, rh * 0.76), k + 2, g);
    }
    if follow {
        l.titled(out, "roundRect", fu, n - 1, &gs[n - 1]);
    }
}

fn crossover_study(l: &L, out: &mut Vec<Item>) {
    let L { d, area, gs, n, .. } = *l;
    // Crossover Study Design: the population splits into two arms that swap treatments after a
    // washout. Nodes: population, treatment A, treatment B, washout, follow-up.
    let cw = area.w * 0.15;
    let mid = area.y + area.h / 2.0;
    let pop = Xfrm::new(area.x, mid - area.h * 0.2, cw, area.h * 0.4);
    let fu = Xfrm::new(area.x + area.w - cw, mid - area.h * 0.2, cw, area.h * 0.4);
    let x1 = area.x + cw + area.w * 0.06;
    let end = if n >= 5 { fu.x - area.w * 0.05 } else { area.x + area.w };
    let ww = (end - x1) * 0.16;
    let pw = (end - x1 - ww) / 2.0 * 0.9;
    let x2 = end - pw;
    let wash = Xfrm::new(x1 + pw + ((x2 - x1 - pw) - ww) / 2.0, area.y, ww, area.h);
    let row = |r: usize| Xfrm::new(0.0, area.y + area.h * if r == 0 { 0.08 } else { 0.62 }, pw, area.h * 0.3);
    let at = |x: f64, r: usize| Xfrm { x, ..row(r) };
    if n >= 4 {
        l.titled(out, "rect", wash, 3, &gs[3]);
        let k = out.len() - 1;
        out[k].0.fill = Some(Fill::solid(tint(d, 3, 80)));
        out[k].0.line = Some(Line::none());
        if let Some(b) = &mut out[k].0.text {
            for p in &mut b.paragraphs {
                for r in &mut p.runs {
                    r.props.fill = Some(Fill::solid(ColorRef::scheme(SchemeSlot::Tx1)));
                }
            }
        }
    }
    for r in 0..2usize {
        let y = row(r).y + row(r).h / 2.0;
        if n > 1 {
            l.link(out, (pop.x + pop.w, mid), (x1, y), r, true);
        }
        if n > 2 {
            // The arms cross over between the periods.
            let y2 = row(1 - r).y + row(1 - r).h / 2.0;
            l.link(out, (x1 + pw, y), (x2, y2), r, true);
            if n >= 5 {
                l.link(out, (x2 + pw, y), (fu.x, mid), r, true);
            }
        }
    }
    if let Some(g) = gs.first() {
        l.titled(out, "roundRect", pop, 0, g);
    }
    for (r, gi) in [1usize, 2].into_iter().enumerate() {
        if let Some(g) = gs.get(gi) {
            l.titled(out, "rect", at(x1, r), gi, g);
            // Period 2: the other arm's treatment.
            let name = l.title_of(g).to_string();
            l.badge(out, "rect", at(x2, 1 - r), gi, &name, false);
            let k = out.len() - 1;
            headline(&mut out[k].0, 20.0, None);
            if let Some(b) = &mut out[k].0.text {
                b.body.autofit = Some(turappt_model::text::AutoFit::Shrink { font_scale: Some(1.0), line_reduction: 0.0 });
            }
        }
    }
    if n >= 5 {
        l.titled(out, "roundRect", fu, 4, &gs[4]);
    }
}

fn single_arm_study(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, .. } = *l;
    // Single-Arm Study: the population, then one arrow carrying the study periods, each
    // period's visits or notes below it.
    let Some((pop, rest)) = gs.split_first() else { return };
    let cw = area.w * 0.18;
    l.titled(out, "roundRect", Xfrm::new(area.x, area.y + area.h * 0.1, cw, area.h * 0.36), 0, pop);
    let ax = area.x + cw + area.w * 0.03;
    let aw = area.x + area.w - ax;
    let bh = area.h * 0.36;
    l.plate(out, "rightArrow", Xfrm::new(ax, area.y + area.h * 0.1, aw, bh), 1, true);
    let m = rest.len().max(1) as f64;
    let w = aw * 0.88 / m;
    for (k, g) in rest.iter().enumerate() {
        let x = ax + w * k as f64;
        l.head(out, "rect", Xfrm::new(x + w * 0.04, area.y + area.h * 0.1 + bh * 0.25, w * 0.92, bh * 0.5), k + 1, g);
        l.notes(out, Xfrm::new(x, area.y + area.h * 0.5, w, area.h * 0.5), k + 1, g, Align::Center, Anchor::Top);
    }
}

fn participant_flow(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, .. } = *l;
    // Participant Flow: assessed, excluded to the side, randomised, then a column per group
    // with a box per stage (its sub-points) joined by arrows.
    let bw = area.w * 0.34;
    let bh = area.h * 0.12;
    let cx = area.x + area.w * 0.4;
    let top = Xfrm::new(cx - bw / 2.0, area.y, bw, bh);
    let excl = Xfrm::new(area.x + area.w - bw * 0.85, area.y + bh * 1.4, bw * 0.85, bh);
    let rnd = Xfrm::new(cx - bw / 2.0, area.y + bh * 2.8, bw, bh);
    let arms: &[Vec<usize>] = if n > 3 { &gs[3..] } else { &[] };
    let m = arms.len().max(1) as f64;
    let colw = area.w / m;
    let stages = arms.iter().map(|g| g.len()).max().unwrap_or(1).max(1) as f64;
    let y0 = area.y + bh * 4.2;
    let sh = (area.y + area.h - y0) / stages;
    if n > 2 {
        l.link(out, (cx, top.y + top.h), (cx, rnd.y), 0, true);
    }
    if n > 1 {
        let y = excl.y + excl.h / 2.0;
        l.link(out, (cx, y), (excl.x, y), 1, true);
    }
    for (k, g) in arms.iter().enumerate() {
        let acx = area.x + colw * (k as f64 + 0.5);
        let jy = rnd.y + rnd.h + bh * 0.35;
        l.link(out, (cx, rnd.y + rnd.h), (cx, jy), k + 3, false);
        l.link(out, (cx, jy), (acx, jy), k + 3, false);
        l.link(out, (acx, jy), (acx, y0), k + 3, true);
        for j in 1..g.len() {
            let y = y0 + sh * j as f64;
            l.link(out, (acx, y - sh * 0.25), (acx, y), k + 3, true);
        }
    }
    for (gi, x) in [(0usize, top), (1, excl), (2, rnd)] {
        if let Some(g) = gs.get(gi) {
            l.titled(out, "rect", x, gi, g);
            let k = out.len() - 1;
            headline(&mut out[k].0, 14.0, None);
        }
    }
    for (k, g) in arms.iter().enumerate() {
        let acx = area.x + colw * (k as f64 + 0.5);
        let w = colw * 0.86;
        for (j, node) in g.iter().enumerate() {
            let x = Xfrm::new(acx - w / 2.0, y0 + sh * j as f64, w, sh * 0.75);
            let k2 = l.head(out, "rect", x, k + 3, &[*node]);
            headline(&mut out[k2].0, 14.0, None);
            if j > 0 {
                out[k2].0.fill = Some(Fill::solid(tint(l.d, k + 3, 80)));
                super::kit::ink(&mut out[k2].0, &ColorRef::scheme(SchemeSlot::Tx1));
            }
        }
    }
}

fn study_timeline(l: &L, out: &mut Vec<Item>) {
    let L { d, area, gs, .. } = *l;
    // Clinical Study Timeline: the study periods as a band (each as wide as its visits need),
    // a marker per visit (sub-point) on the axis below with its label.
    let weight: Vec<f64> = gs.iter().map(|g| g.len().max(2) as f64 - 0.5).collect();
    let total: f64 = weight.iter().sum::<f64>().max(1.0);
    let band = area.h * 0.24;
    let axis = area.y + band * 1.5;
    l.link(out, (area.x, axis), (area.x + area.w, axis), 0, true);
    let mut x = area.x;
    for (i, g) in gs.iter().enumerate() {
        let w = area.w * weight[i] / total;
        l.head(out, "rect", Xfrm::new(x + 1.0, area.y, w - 2.0, band), i, g);
        let subs = &g[1..];
        let step = w / subs.len().max(1) as f64;
        for (j, k) in subs.iter().enumerate() {
            let mx = x + step * (j as f64 + 0.5);
            let s = (band * 0.4).min(step * 0.5);
            l.plate(out, "flowChartMerge", Xfrm::new(mx - s / 2.0, axis - s, s, s), i, false);
            let node = l.nodes(&[*k]);
            let mut t = text_shape("rect", Xfrm::new(mx - step * 0.5, axis + 4.0, step, area.y + area.h - axis - 4.0), &node, false);
            paint(d, &mut t, i, true);
            clear(&mut t);
            plain(&mut t, Align::Center);
            out.push((t, vec![*k]));
        }
        x += w;
    }
}

fn treatment_algorithm(l: &L, out: &mut Vec<Item>) {
    let L { d, area, .. } = *l;
    // Treatment Algorithm: the outline as a decision tree; a node with branches is a decision
    // diamond, the others outcomes, joined by arrows.
    let nodes = &d.nodes;
    for (sh, map) in hierarchy(d, area, false) {
        let mut sh = sh;
        match map.first() {
            Some(&i) if nodes.get(i + 1).is_some_and(|nx| nx.level > nodes[i].level) => {
                sh.geom = Geom::preset("flowChartDecision");
                let w = sh.xfrm.map_or(0.0, |x| x.w);
                inset(&mut sh, w * 0.18, 2.0, w * 0.18, 2.0);
            }
            Some(_) => {}
            None => {
                if let Some(line) = &mut sh.line {
                    line.tail = Some(turappt_model::style::LineEnd { kind: "triangle".into(), w: "med".into(), len: "med".into() });
                }
            }
        }
        out.push((sh, map));
    }
}

fn dosing_schedule(l: &L, out: &mut Vec<Item>) {
    let L { d, area, gs, nf, .. } = *l;
    // Dosing Schedule: a row per arm or drug, a dose marker per sub-point along its time line.
    let lw = area.w * 0.22;
    let rh = area.h / nf;
    let (tx, tw) = (area.x + lw, area.w - lw);
    for (i, g) in gs.iter().enumerate() {
        let y = area.y + rh * i as f64;
        let k = l.head(out, "roundRect", Xfrm::new(area.x, y + rh * 0.2, lw * 0.92, rh * 0.6), i, g);
        headline(&mut out[k].0, 16.0, None);
        let ly = y + rh * 0.4;
        l.link(out, (tx, ly), (tx + tw, ly), i, true);
        let subs = &g[1..];
        let step = tw * 0.95 / subs.len().max(1) as f64;
        for (j, node) in subs.iter().enumerate() {
            let mx = tx + step * (j as f64 + 0.5);
            let s = (rh * 0.3).min(step * 0.5);
            l.plate(out, "ellipse", Xfrm::new(mx - s / 2.0, ly - s / 2.0, s, s), i, false);
            let nn = l.nodes(&[*node]);
            let mut t = text_shape("rect", Xfrm::new(mx - step / 2.0, ly + s / 2.0, step, rh * 0.6 - s / 2.0), &nn, false);
            paint(d, &mut t, i, true);
            clear(&mut t);
            plain(&mut t, Align::Center);
            anchor(&mut t, Anchor::Top);
            out.push((t, vec![*node]));
        }
    }
}

fn development_pipeline(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, nf, .. } = *l;
    // Development Pipeline: tapering arrows from discovery to approval, each phase's notes
    // below.
    let hmax = area.h * 0.42;
    let (boxes, f) = chevron_row(area.x, area.y, area.w, hmax, n);
    for (i, g) in gs.iter().enumerate() {
        let t = if nf > 1.0 { i as f64 / (nf - 1.0) } else { 0.0 };
        let h = hmax * (1.0 - 0.4 * t);
        let mut x = boxes[i];
        x.y = area.y + (hmax - h) / 2.0;
        x.h = h;
        let k = l.poly(out, &chevron_pts(f, i == 0), x, i, &g[..1]);
        inset(&mut out[k].0, if i == 0 { 4.0 } else { x.w * f + 2.0 }, 1.0, x.w * f * 0.6 + 2.0, 1.0);
        let col = if i + 1 < n { boxes[i + 1].x - x.x } else { x.w };
        l.notes(out, Xfrm::new(x.x, area.y + hmax * 1.08, col, area.h - hmax * 1.08), i, g, Align::Center, Anchor::Top);
    }
}
