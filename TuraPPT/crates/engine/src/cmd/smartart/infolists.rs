//! Infographic lists (numbered, icon, card, checklist, agenda layouts) and statistics layouts
//! (big numbers, percentage rings, progress bars, pictograms, gauges) that read their figures
//! from the node text.

use turappt_model::text::Anchor;

use super::kit::{align, anchor, clear, dark, figure, headline, ink, inset, plain, share, tint};
use super::layout::L;
use super::nodes::Item;
use super::paint::{accent, paint, text_shape};
use super::{Align, ColorRef, Fill, Geom, Line, SchemeSlot, Xfrm};

/// Draws layout `kind` when it is one of this module's; false otherwise.
pub(super) fn dispatch(kind: &str, l: &L, out: &mut Vec<Item>) -> bool {
    match kind {
        "numberedList" => numbered_list(l, out),
        "iconList" => icon_list(l, out),
        "cardList" => card_list(l, out),
        "checklist" => checklist(l, out),
        "circleList" => circle_list(l, out),
        "agenda" => agenda(l, out),
        "agendaTabs" => agenda_tabs(l, out),
        "staggeredList" => staggered_list(l, out),
        "pillList" => pill_list(l, out),
        "hexagonList" => hexagon_list(l, out),
        "bracketList" => bracket_list(l, out),
        "accentBarList" => accent_bar_list(l, out),
        "twoColumnList" => two_column_list(l, out),
        "bigNumbers" => big_numbers(l, out),
        "percentRings" => percent_rings(l, out),
        "progressBars" => progress_bars(l, out),
        "peopleChart" => people_chart(l, out),
        "statCards" => stat_cards(l, out),
        "gauges" => gauges(l, out),
        "barInfographic" => bar_infographic(l, out),
        "percentPie" => percent_pie(l, out),
        "numberCircles" => number_circles(l, out),
        "statHighlights" => stat_highlights(l, out),
        _ => return false,
    }
    true
}

/// A row per group: `(y, h)` of row `i` of `n` in `area`.
fn row(area: Xfrm, i: usize, nf: f64) -> (f64, f64) {
    let h = area.h / nf;
    (area.y + h * i as f64, h)
}

impl L<'_> {
    /// A pale card with the whole group, text left-aligned and centred vertically.
    fn left_card(&self, out: &mut Vec<Item>, preset: &str, x: Xfrm, i: usize, g: &[usize]) -> usize {
        let mut sh = text_shape(preset, x, &self.nodes(g), true);
        paint(self.d, &mut sh, i, true);
        align(&mut sh, Align::Left);
        out.push((sh, g.to_vec()));
        out.len() - 1
    }

    /// Clear left-aligned text for the whole group, its title bold in the accent's dark shade.
    fn entry(&self, out: &mut Vec<Item>, x: Xfrm, i: usize, g: &[usize], size: f64) -> usize {
        let k = self.text(out, x, i, g, Align::Left, Anchor::Middle);
        headline(&mut out[k].0, size, Some(dark(self.d, i, 75)));
        k
    }

    /// The group's title as a figure: large, bold, in the accent, centred.
    fn figure_text(&self, out: &mut Vec<Item>, x: Xfrm, i: usize, g: &[usize], size: f64) -> usize {
        let k = self.text(out, x, i, &g[..1.min(g.len())], Align::Center, Anchor::Middle);
        headline(&mut out[k].0, size, Some(ColorRef::scheme(accent(self.d, i))));
        k
    }
}

fn numbered_list(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Numbered List: a numbered square before each item's card.
    for (i, g) in gs.iter().enumerate() {
        let (y, h) = row(area, i, nf);
        let s = (h * 0.85).min(area.w * 0.15);
        l.badge(out, "roundRect", Xfrm::new(area.x, y + (h - s) / 2.0, s, s), i, &(i + 1).to_string(), false);
        l.left_card(out, "rect", Xfrm::new(area.x + s * 1.1, y + (h - s) / 2.0, area.w - s * 1.1, s), i, g);
    }
}

/// The icon (from the icon set) a title suggests: the first of its words that names or
/// describes an icon, else a star.
fn icon_for(title: &str) -> Option<&'static crate::icon_set::IconDef> {
    title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .find_map(|w| crate::icon_set::search(w).next())
        .or_else(|| crate::icon_set::icon("star"))
}

fn icon_list(l: &L, out: &mut Vec<Item>) {
    let L { d, area, gs, nf, .. } = *l;
    // Icon List: a disc with an icon chosen from each item's title, the text beside it.
    for (i, g) in gs.iter().enumerate() {
        let (y, h) = row(area, i, nf);
        let s = (h * 0.8).min(area.w * 0.15);
        let disc = Xfrm::new(area.x, y + (h - s) / 2.0, s, s);
        l.plate(out, "ellipse", disc, i, false);
        let k = l.plate(out, "rect", Xfrm::new(disc.x + s * 0.22, disc.y + s * 0.22, s * 0.56, s * 0.56), i, false);
        let icon = &mut out[k].0;
        icon.name = "Diagram icon".into();
        match icon_for(l.title_of(g)) {
            Some(def) => icon.geom = Geom::Custom { paths: crate::icon_set::custom_paths(def) },
            None => icon.geom = Geom::preset("star5"),
        }
        icon.fill = Some(Fill::solid(ColorRef::scheme(SchemeSlot::Lt1)));
        icon.line = Some(Line::none());
        icon.effects = None;
        let _ = d;
        l.entry(out, Xfrm::new(area.x + s * 1.15, y, area.w - s * 1.15, h), i, g, 18.0);
    }
}

fn card_list(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, nf, .. } = *l;
    // Cards: a card per item in rows, a coloured strip along its top.
    let cols = ((nf * area.w / area.h.max(1.0) / 1.3).sqrt().ceil() as usize).clamp(1, n);
    let rows = n.div_ceil(cols);
    let (w, h) = (area.w / cols as f64, area.h / rows as f64);
    for (i, g) in gs.iter().enumerate() {
        let (c, r) = (i % cols, i / cols);
        let x = Xfrm::new(area.x + c as f64 * w + w * 0.04, area.y + r as f64 * h + h * 0.05, w * 0.92, h * 0.9);
        let k = l.left_card(out, "rect", x, i, g);
        align(&mut out[k].0, Align::Center);
        anchor(&mut out[k].0, Anchor::Top);
        inset(&mut out[k].0, 7.2, x.h * 0.14, 7.2, 4.0);
        l.plate(out, "rect", Xfrm::new(x.x, x.y, x.w, x.h * 0.08), i, false);
    }
}

fn checklist(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Checklist: a tick before each item.
    for (i, g) in gs.iter().enumerate() {
        let (y, h) = row(area, i, nf);
        let s = (h * 0.6).min(area.w * 0.1);
        let x = Xfrm::new(area.x, y + (h - s) / 2.0, s, s);
        let k = l.plate(out, "rect", x, i, false);
        out[k].0.geom = super::kit::polygon(&[(0.0, 0.55), (0.18, 0.37), (0.38, 0.6), (0.82, 0.08), (1.0, 0.26), (0.38, 0.98)], x);
        l.entry(out, Xfrm::new(area.x + s * 1.4, y, area.w - s * 1.4, h), i, g, 18.0);
    }
}

fn circle_list(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Circle List: a circle per item with its title, its points in a pale box underneath.
    let w = area.w / nf;
    let dc = (w * 0.75).min(area.h * 0.42);
    for (i, g) in gs.iter().enumerate() {
        let cx = area.x + w * (i as f64 + 0.5);
        if let Some(k) = l.pale(out, "roundRect", Xfrm::new(cx - w * 0.45, area.y + dc * 0.6, w * 0.9, area.h - dc * 0.6), i, g) {
            inset(&mut out[k].0, 6.0, dc * 0.5, 6.0, 4.0);
        }
        l.head(out, "ellipse", Xfrm::new(cx - dc / 2.0, area.y, dc, dc), i, g);
    }
}

fn agenda(l: &L, out: &mut Vec<Item>) {
    let L { d, area, gs, nf, .. } = *l;
    // Agenda: a large number for each item, the item and its points beside it, rules between.
    for (i, g) in gs.iter().enumerate() {
        let (y, h) = row(area, i, nf);
        let nw = (area.w * 0.14).min(h * 1.6);
        let k = l.badge(out, "rect", Xfrm::new(area.x, y, nw, h), i, &format!("{:02}", i + 1), false);
        clear(&mut out[k].0);
        ink(&mut out[k].0, &ColorRef::scheme(accent(d, i)));
        l.entry(out, Xfrm::new(area.x + nw, y, area.w - nw, h), i, g, 20.0);
        if i + 1 < gs.len() {
            let mut rule = super::paint::line_shape((area.x, y + h), (area.x + area.w, y + h));
            rule.line = Some(Line::solid(tint(d, 0, 60), 0.75));
            out.push((rule, vec![]));
        }
    }
}

fn agenda_tabs(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Agenda Tabs: each item's title on a coloured tab, its points in the bar beside it.
    for (i, g) in gs.iter().enumerate() {
        let (y, h) = row(area, i, nf);
        let bh = h * 0.86;
        let tw = area.w * 0.32;
        if let Some(k) = l.pale(out, "rect", Xfrm::new(area.x + tw * 0.9, y + (h - bh) / 2.0, area.w - tw * 0.9, bh), i, g) {
            inset(&mut out[k].0, tw * 0.15, 3.0, 6.0, 3.0);
            anchor(&mut out[k].0, Anchor::Middle);
        }
        let k = l.head(out, "homePlate", Xfrm::new(area.x, y + (h - bh) / 2.0, tw, bh), i, g);
        inset(&mut out[k].0, 6.0, 2.0, bh * 0.4, 2.0);
    }
}

fn staggered_list(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Staggered List: cards to the left and right in turn, overlapping down the page.
    let w = area.w * 0.62;
    for (i, g) in gs.iter().enumerate() {
        let (y, h) = row(area, i, nf);
        let x = if i % 2 == 0 { area.x } else { area.x + area.w - w };
        l.titled(out, "roundRect", Xfrm::new(x, y + h * 0.06, w, h * 0.88), i, g);
    }
}

fn pill_list(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Pill List: a capsule per item with a numbered disc at its start.
    for (i, g) in gs.iter().enumerate() {
        let (y, h) = row(area, i, nf);
        let bh = h * 0.8;
        let x = Xfrm::new(area.x, y + (h - bh) / 2.0, area.w, bh);
        let k = l.left_card(out, "roundRect", x, i, g);
        out[k].0.geom = Geom::Preset { name: "roundRect".into(), adj: vec![50_000.0] };
        inset(&mut out[k].0, bh * 1.2, 2.0, bh * 0.5, 2.0);
        let s = bh * 0.8;
        l.badge(out, "ellipse", Xfrm::new(x.x + bh * 0.1, x.y + bh * 0.1, s, s), i, &(i + 1).to_string(), false);
    }
}

fn hexagon_list(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, nf, .. } = *l;
    // Hexagon List: hexagons packed like honeycomb, rows offset by half a cell.
    let cols = ((nf * area.w / area.h.max(1.0)).sqrt().ceil() as usize).clamp(1, n);
    let rows = n.div_ceil(cols);
    let w = (area.w / (cols as f64 + 0.5)).min(area.h / (rows as f64 * 0.75 + 0.25) / 0.87);
    let h = w * 0.87;
    let span_w = w * (cols as f64 + if rows > 1 { 0.5 } else { 0.0 });
    let span_h = h * (rows as f64 * 0.75 + 0.25);
    let (x0, y0) = (area.x + (area.w - span_w) / 2.0, area.y + (area.h - span_h) / 2.0);
    for (i, g) in gs.iter().enumerate() {
        let (c, r) = (i % cols, i / cols);
        let x = Xfrm::new(x0 + w * (c as f64 + if r % 2 == 1 { 0.5 } else { 0.0 }), y0 + h * 0.75 * r as f64, w * 0.97, h * 0.97);
        let k = l.poly(out, &[(0.5, 0.0), (1.0, 0.25), (1.0, 0.75), (0.5, 1.0), (0.0, 0.75), (0.0, 0.25)], x, i, g);
        inset(&mut out[k].0, 4.0, h * 0.2, 4.0, h * 0.2);
    }
}

fn bracket_list(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Bracket List: each title on the left, a brace gathering its points on the right.
    let tw = area.w * 0.3;
    for (i, g) in gs.iter().enumerate() {
        let (y, h) = row(area, i, nf);
        let k = l.text(out, Xfrm::new(area.x, y, tw, h), i, &g[..1], Align::Right, Anchor::Middle);
        headline(&mut out[k].0, 18.0, Some(dark(l.d, i, 75)));
        let b = l.plate(out, "leftBrace", Xfrm::new(area.x + tw + 4.0, y + h * 0.08, (h * 0.12).max(6.0), h * 0.84), i, false);
        out[b].0.fill = Some(Fill::None);
        out[b].0.line = Some(Line::solid(ColorRef::scheme(accent(l.d, i)), 2.0));
        out[b].0.effects = None;
        l.notes(
            out,
            Xfrm::new(area.x + tw + 8.0 + (h * 0.12).max(6.0), y, area.w - tw - 8.0 - (h * 0.12).max(6.0), h),
            i,
            g,
            Align::Left,
            Anchor::Middle,
        );
    }
}

fn accent_bar_list(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Accent Bar List: a coloured bar beside each item's text.
    for (i, g) in gs.iter().enumerate() {
        let (y, h) = row(area, i, nf);
        let bw = (area.w * 0.015).max(4.0);
        l.plate(out, "rect", Xfrm::new(area.x, y + h * 0.1, bw, h * 0.8), i, false);
        l.entry(out, Xfrm::new(area.x + bw * 2.5, y, area.w - bw * 2.5, h), i, g, 18.0);
    }
}

fn two_column_list(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, .. } = *l;
    // Two-Column List: the items numbered, down the left column and then the right.
    let per = n.div_ceil(2).max(1);
    let w = area.w / 2.0;
    let h = area.h / per as f64;
    for (i, g) in gs.iter().enumerate() {
        let (c, r) = (i / per, i % per);
        let x = area.x + w * c as f64;
        let y = area.y + h * r as f64;
        let s = (h * 0.6).min(w * 0.18);
        l.badge(out, "ellipse", Xfrm::new(x, y + (h - s) / 2.0, s, s), i, &(i + 1).to_string(), false);
        l.entry(out, Xfrm::new(x + s * 1.2, y, w - s * 1.3, h), i, g, 16.0);
    }
}

fn big_numbers(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Big Numbers: each title (a figure) large in its accent, its sub-points as the caption.
    let w = area.w / nf;
    for (i, g) in gs.iter().enumerate() {
        let x = area.x + w * i as f64;
        l.figure_text(out, Xfrm::new(x, area.y, w, area.h * 0.5), i, g, 44.0);
        l.plate(out, "rect", Xfrm::new(x + w * 0.35, area.y + area.h * 0.52, w * 0.3, (area.h * 0.012).max(2.0)), i, false);
        l.notes(out, Xfrm::new(x, area.y + area.h * 0.56, w, area.h * 0.44), i, g, Align::Center, Anchor::Top);
    }
}

/// Where a ring's track starts (degrees clockwise from 3 o'clock), how far it runs, and its
/// thickness (blockArc's third adjustment).
#[derive(Clone, Copy)]
struct Track {
    from: f64,
    span: f64,
    thick: f64,
}

/// A ring track and the arc of it standing for `share` (0 to 1).
fn ring(l: &L, out: &mut Vec<Item>, x: Xfrm, i: usize, share: f64, track: Track) {
    let Track { from, span, thick } = track;
    let ang = |a: f64| (a.rem_euclid(360.0) * 60_000.0).round();
    let k = l.plate(out, "blockArc", x, i, true);
    out[k].0.geom = Geom::Preset { name: "blockArc".into(), adj: vec![ang(from), ang(from + span.min(359.9)), thick] };
    out[k].0.fill = Some(Fill::solid(tint(l.d, i, 80)));
    out[k].0.line = Some(Line::none());
    let k = l.plate(out, "blockArc", x, i, false);
    let s = share.clamp(0.005, 0.999);
    out[k].0.geom = Geom::Preset { name: "blockArc".into(), adj: vec![ang(from), ang(from + span * s), thick] };
    out[k].0.line = Some(Line::none());
}

fn percent_rings(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Percentage Rings: a ring per item filled to its figure, the figure inside, the caption
    // below.
    let titles = l.titles();
    let w = area.w / nf;
    let s = (w * 0.8).min(area.h * 0.62);
    for (i, g) in gs.iter().enumerate() {
        let cx = area.x + w * (i as f64 + 0.5);
        let x = Xfrm::new(cx - s / 2.0, area.y, s, s);
        ring(l, out, x, i, share(l.title_of(g), &titles), Track { from: 270.0, span: 360.0, thick: 14_000.0 });
        l.figure_text(out, Xfrm::new(x.x + s * 0.15, x.y + s * 0.25, s * 0.7, s * 0.5), i, g, 28.0);
        l.notes(out, Xfrm::new(cx - w / 2.0, area.y + s * 1.04, w, area.h - s * 1.04), i, g, Align::Center, Anchor::Top);
    }
}

fn progress_bars(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Progress Bars: each item's text over a track filled to its figure.
    let titles = l.titles();
    for (i, g) in gs.iter().enumerate() {
        let (y, h) = row(area, i, nf);
        let k = l.text(out, Xfrm::new(area.x, y, area.w, h * 0.55), i, g, Align::Left, Anchor::Bottom);
        headline(&mut out[k].0, 16.0, None);
        let bh = (h * 0.25).max(4.0);
        let track = Xfrm::new(area.x, y + h * 0.6, area.w, bh);
        let k = l.plate(out, "roundRect", track, i, true);
        out[k].0.geom = Geom::Preset { name: "roundRect".into(), adj: vec![50_000.0] };
        out[k].0.line = Some(Line::none());
        let f = share(l.title_of(g), &titles).max(0.02);
        let k = l.plate(out, "roundRect", Xfrm { w: area.w * f, ..track }, i, false);
        out[k].0.geom = Geom::Preset { name: "roundRect".into(), adj: vec![50_000.0] };
        out[k].0.line = Some(Line::none());
    }
}

/// A person (head and shoulders) as custom geometry, on a 10 × 20 grid.
fn person() -> Geom {
    let mut d = String::new();
    for k in 0..16 {
        let a = k as f64 / 16.0 * std::f64::consts::TAU;
        d.push_str(&format!("{} {:.2} {:.2} ", if k == 0 { "M" } else { "L" }, 5.0 + 3.2 * a.cos(), 3.6 + 3.2 * a.sin()));
    }
    d.push_str("Z M 2 8 L 8 8 L 10 10 L 10 15 L 8.2 15 L 8.2 20 L 1.8 20 L 1.8 15 L 0 15 L 0 10 Z");
    Geom::Custom { paths: vec![turappt_model::CustomPath { w: 10.0, h: 20.0, d, fill: turappt_geom::preset::FillMode::Norm, stroke: false }] }
}

fn people_chart(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Pictogram: ten people per item, as many filled in as its figure is tenths of the whole.
    let titles = l.titles();
    let lw = area.w * 0.3;
    for (i, g) in gs.iter().enumerate() {
        let (y, h) = row(area, i, nf);
        l.entry(out, Xfrm::new(area.x, y, lw, h), i, g, 18.0);
        let filled = (share(l.title_of(g), &titles) * 10.0).round() as usize;
        let ph = h * 0.8;
        let pw = (ph / 2.0).min((area.w - lw) / 10.0 * 0.85);
        let step = (area.w - lw) / 10.0;
        for p in 0..10 {
            let x = Xfrm::new(area.x + lw + step * p as f64 + (step - pw) / 2.0, y + (h - pw * 2.0) / 2.0, pw, pw * 2.0);
            let k = l.plate(out, "rect", x, i, p >= filled);
            out[k].0.geom = person();
            out[k].0.line = Some(Line::none());
            out[k].0.effects = None;
        }
    }
}

fn stat_cards(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, n, nf, .. } = *l;
    // Stat Cards: a card per figure, a coloured strip on top, the figure large and the caption
    // under it.
    let cols = ((nf * area.w / area.h.max(1.0) / 1.1).sqrt().ceil() as usize).clamp(1, n);
    let rows = n.div_ceil(cols);
    let (w, h) = (area.w / cols as f64, area.h / rows as f64);
    for (i, g) in gs.iter().enumerate() {
        let (c, r) = (i % cols, i / cols);
        let x = Xfrm::new(area.x + c as f64 * w + w * 0.04, area.y + r as f64 * h + h * 0.05, w * 0.92, h * 0.9);
        let k = l.plate(out, "rect", x, i, true);
        out[k].0.fill = Some(Fill::solid(ColorRef::scheme(SchemeSlot::Lt1)));
        out[k].0.line = Some(Line::solid(tint(l.d, i, 50), 1.0));
        l.plate(out, "rect", Xfrm::new(x.x, x.y, x.w, x.h * 0.07), i, false);
        l.figure_text(out, Xfrm::new(x.x, x.y + x.h * 0.1, x.w, x.h * 0.45), i, g, 36.0);
        l.notes(out, Xfrm::new(x.x, x.y + x.h * 0.55, x.w, x.h * 0.43), i, g, Align::Center, Anchor::Top);
    }
}

fn gauges(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Gauges: a half-circle dial per item filled to its figure, the figure under the dial.
    let titles = l.titles();
    let w = area.w / nf;
    let s = (w * 0.88).min(area.h * 0.9);
    for (i, g) in gs.iter().enumerate() {
        let cx = area.x + w * (i as f64 + 0.5);
        let x = Xfrm::new(cx - s / 2.0, area.y, s, s);
        ring(l, out, x, i, share(l.title_of(g), &titles), Track { from: 180.0, span: 180.0, thick: 22_000.0 });
        l.figure_text(out, Xfrm::new(cx - s * 0.3, area.y + s * 0.24, s * 0.6, s * 0.26), i, g, 26.0);
        l.notes(out, Xfrm::new(cx - w / 2.0, area.y + s * 0.53, w, (area.h - s * 0.53).max(1.0)), i, g, Align::Center, Anchor::Top);
    }
}

fn bar_infographic(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Bar Infographic: a column per item as tall as its figure, the figure on top and the
    // caption under the base line.
    let titles = l.titles();
    let w = area.w / nf;
    let base = area.y + area.h * 0.72;
    let top = area.y + area.h * 0.14;
    l.link(out, (area.x, base), (area.x + area.w, base), 0, false);
    for (i, g) in gs.iter().enumerate() {
        let x = area.x + w * i as f64;
        let hgt = (base - top) * share(l.title_of(g), &titles).max(0.03);
        l.plate(out, "rect", Xfrm::new(x + w * 0.2, base - hgt, w * 0.6, hgt), i, false);
        l.figure_text(out, Xfrm::new(x, base - hgt - area.h * 0.14, w, area.h * 0.14), i, g, 20.0);
        l.notes(out, Xfrm::new(x, base + 2.0, w, area.y + area.h - base - 2.0), i, g, Align::Center, Anchor::Top);
    }
}

fn percent_pie(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, .. } = *l;
    // Percentage Pie: wedges as large as each item's figure (of their sum), a key beside it.
    let titles = l.titles();
    let vals: Vec<f64> = titles.iter().map(|t| figure(t).map_or(1.0, |(v, _)| v.max(0.0))).collect();
    let sum: f64 = vals.iter().sum::<f64>().max(1e-9);
    let s = area.h.min(area.w * 0.5);
    let (cx, cy) = (area.x + s / 2.0, area.y + area.h / 2.0);
    let ang = |a: f64| (a.rem_euclid(360.0) * 60_000.0).round();
    let mut a0 = -90.0;
    for (i, _) in gs.iter().enumerate() {
        let span = (vals[i] / sum * 360.0).max(0.5);
        let k = l.plate(out, "pie", Xfrm::new(cx - s / 2.0, cy - s / 2.0, s, s), i, false);
        out[k].0.geom = Geom::Preset { name: "pie".into(), adj: vec![ang(a0), ang(a0 + span.min(359.9))] };
        a0 += span;
    }
    let kx = area.x + s + area.w * 0.06;
    let rh = area.h / gs.len().max(1) as f64;
    for (i, g) in gs.iter().enumerate() {
        let y = area.y + rh * i as f64;
        let sq = (rh * 0.35).min(16.0);
        l.plate(out, "rect", Xfrm::new(kx, y + (rh - sq) / 2.0, sq, sq), i, false);
        let k = l.text(out, Xfrm::new(kx + sq * 1.6, y, area.x + area.w - kx - sq * 1.6, rh), i, g, Align::Left, Anchor::Middle);
        headline(&mut out[k].0, 16.0, None);
    }
}

fn number_circles(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Number Circles: each figure in a coloured circle, the caption under it.
    let w = area.w / nf;
    let s = (w * 0.8).min(area.h * 0.6);
    for (i, g) in gs.iter().enumerate() {
        let cx = area.x + w * (i as f64 + 0.5);
        let k = l.head(out, "ellipse", Xfrm::new(cx - s / 2.0, area.y, s, s), i, g);
        headline(&mut out[k].0, 30.0, None);
        l.notes(out, Xfrm::new(cx - w / 2.0, area.y + s * 1.05, w, area.h - s * 1.05), i, g, Align::Center, Anchor::Top);
    }
}

fn stat_highlights(l: &L, out: &mut Vec<Item>) {
    let L { area, gs, nf, .. } = *l;
    // Stat Highlights: a row per figure, the figure large on the left, a rule, the caption.
    let fw = area.w * 0.32;
    for (i, g) in gs.iter().enumerate() {
        let (y, h) = row(area, i, nf);
        let k = l.figure_text(out, Xfrm::new(area.x, y, fw, h), i, g, 36.0);
        align(&mut out[k].0, Align::Right);
        l.plate(out, "rect", Xfrm::new(area.x + fw + 6.0, y + h * 0.15, 3.0, h * 0.7), i, false);
        let k = l.notes(out, Xfrm::new(area.x + fw + 14.0, y, area.w - fw - 14.0, h), i, g, Align::Left, Anchor::Middle);
        if let Some(k) = k {
            plain(&mut out[k].0, Align::Left);
        }
    }
}
