//! Data and statistics; regulatory and quality; meetings and teams; process and flow.

use super::super::{IconCategory, IconDef, IconStyle, P, arc_pts};
use super::{band_arc, blob, circ, cross, curve, duals, ngon, page, pts, rot, rr, sector, solos, star, stroke};

pub(super) static TABLES: &[&[IconDef]] = &[DUALS, SOLOS];

/// A speech bubble over `x0..x1`, `y0..y1`, its tail at the bottom left (or right when `right`).
fn bubble(x0: f32, y0: f32, x1: f32, y1: f32, right: bool) -> Vec<P> {
    let r = ((y1 - y0) / 2.0).min(3.0);
    let mut ring = arc_pts(x1 - r, y0 + r, r, r, 270.0, 360.0);
    ring.extend(arc_pts(x1 - r, y1 - r, r, r, 0.0, 90.0));
    if right {
        let tx = x1 - r - 1.0;
        ring.extend([[tx, y1], [tx + 0.5, y1 + 3.5], [tx - 4.0, y1]]);
    } else {
        let tx = x0 + r + 1.0;
        ring.extend([[tx + 4.0, y1], [tx - 0.5, y1 + 3.5], [tx, y1]]);
    }
    ring.extend(arc_pts(x0 + r, y1 - r, r, r, 90.0, 180.0));
    ring.extend(arc_pts(x0 + r, y0 + r, r, r, 180.0, 270.0));
    ring
}

/// A gear of `teeth` teeth, radius `r` to the tips.
fn gear(cx: f32, cy: f32, r: f32, teeth: usize) -> Vec<P> {
    let n = teeth * 4;
    (0..n)
        .map(|i| {
            let a = (i as f32 / n as f32 * 360.0 - 90.0 + 180.0 / n as f32).to_radians();
            let rr = if (i / 2) % 2 == 0 { r } else { r * 0.76 };
            [cx + rr * a.cos(), cy + rr * a.sin()]
        })
        .collect()
}

/// An × of arms reaching `s` from the centre, `2 t` thick.
fn xmark(cx: f32, cy: f32, s: f32, t: f32) -> Vec<P> {
    rot(cross(cx, cy, s, t), cx, cy, 45.0)
}

/// An arrow pointing up: head `w` wide from `top` down to `mid`, shaft `2 t` thick down to `foot`.
fn up_arrow(cx: f32, top: f32, mid: f32, foot: f32, w: f32, t: f32) -> Vec<P> {
    pts(&[(cx, top), (cx + w / 2.0, mid), (cx + t, mid), (cx + t, foot), (cx - t, foot), (cx - t, mid), (cx - w / 2.0, mid)])
}

/// A small person (head `s`, shoulders under it) in two rings: head and shoulders.
fn little_person(cx: f32, cy: f32, s: f32) -> [Vec<P>; 2] {
    let top = cy + s * 1.4;
    let mut sh = arc_pts(cx, top + s * 2.0, s * 2.0, s * 2.0, 180.0, 360.0);
    sh.push([cx + s * 2.0, top + s * 2.6]);
    sh.push([cx - s * 2.0, top + s * 2.6]);
    [circ(cx, cy, s), sh]
}

duals! { DUALS;
    // ---------------------------------------------------------------- data and statistics
    "bar chart", Data, "bar chart column graph statistics data results", |p| {
        p.body(rr(3.0, 12.0, 8.0, 21.0, 1.0)).body(rr(9.5, 5.0, 14.5, 21.0, 1.0)).body(rr(16.0, 9.0, 21.0, 21.0, 1.0));
    };
    "growth chart", Data, "growth chart increase rising bars arrow improvement", |p| {
        p.body(rr(3.0, 15.0, 7.0, 21.0, 0.8)).body(rr(10.0, 12.0, 14.0, 21.0, 0.8)).body(rr(17.0, 9.0, 21.0, 21.0, 0.8));
        p.width(1.8).line(&[(3.0, 10.5), (9.0, 6.5), (12.5, 8.0), (18.5, 3.0)]).solid(pts(&[(21.5, 1.5), (20.5, 6.0), (16.5, 2.0)]));
    };
    "horizontal bar chart", Data, "horizontal bar chart ranking comparison data", |p| {
        p.body(rr(3.0, 3.0, 14.0, 7.5, 1.0)).body(rr(3.0, 9.8, 21.0, 14.2, 1.0)).body(rr(3.0, 16.5, 17.0, 21.0, 1.0));
    };
    "stacked bar chart", Data, "stacked bar chart composition proportion data", |p| {
        p.width(1.2);
        p.body(rr(3.0, 8.0, 8.0, 21.0, 1.0)).cut_line(&[(4.2, 14.0), (6.8, 14.0)]);
        p.body(rr(9.5, 3.0, 14.5, 21.0, 1.0)).cut_line(&[(10.7, 9.5), (13.3, 9.5)]).cut_line(&[(10.7, 15.0), (13.3, 15.0)]);
        p.body(rr(16.0, 11.0, 21.0, 21.0, 1.0)).cut_line(&[(17.2, 16.0), (19.8, 16.0)]);
    };
    "pie slice", Data, "pie chart share proportion segment percentage", |p| {
        p.body(sector(10.5, 13.5, 8.5, 0.0, 270.0)).body(sector(12.5, 11.5, 8.5, -90.0, 0.0));
    };
    "donut chart", Data, "donut doughnut chart ring proportion share", |p| {
        p.width(1.4).body(band_arc(12.0, 12.0, 5.0, 9.5, -86.0, 120.0)).body(band_arc(12.0, 12.0, 5.0, 9.5, 126.0, 210.0)).body(band_arc(12.0, 12.0, 5.0, 9.5, 216.0, 268.0));
    };
    "percentage ring", Data, "percentage ring progress completion kpi rate", |p| {
        p.body(band_arc(12.0, 12.0, 6.2, 9.8, -90.0, 162.0));
        p.width(1.0).line(&arc_pts(12.0, 12.0, 8.0, 8.0, 166.0, 266.0).into_iter().map(|[x, y]| (x, y)).collect::<Vec<_>>());
    };
    "bell curve", Data, "bell curve normal distribution gaussian statistics", |p| {
        let mut ring: Vec<P> = (0..=40).map(|i| {
            let x = 2.0 + i as f32 * 0.5;
            let z = (x - 12.0) / 3.6;
            [x, 20.0 - 15.0 * (-0.5 * z * z).exp()]
        }).collect();
        ring.push([22.0, 20.5]);
        ring.push([2.0, 20.5]);
        p.body(ring).width(1.2).cut_line(&[(12.0, 8.5), (12.0, 18.5)]);
    };
    "histogram", Data, "histogram frequency distribution bins statistics", |p| {
        p.body(pts(&[(2.0, 21.0), (2.0, 15.0), (6.0, 15.0), (6.0, 9.0), (10.0, 9.0), (10.0, 4.0), (14.0, 4.0), (14.0, 8.0), (18.0, 8.0), (18.0, 14.0), (22.0, 14.0), (22.0, 21.0)]));
        p.width(1.0).cut_line(&[(6.0, 16.0), (6.0, 20.0)]).cut_line(&[(10.0, 10.0), (10.0, 20.0)]).cut_line(&[(14.0, 9.0), (14.0, 20.0)]).cut_line(&[(18.0, 15.0), (18.0, 20.0)]);
    };
    "dashboard", Data, "dashboard kpi overview report metrics", |p| {
        p.body(rr(2.0, 3.0, 22.0, 21.0, 2.0));
        p.cut(rr(4.5, 5.5, 11.0, 11.5, 0.8)).cut(rr(13.0, 5.5, 19.5, 11.5, 0.8)).cut(rr(4.5, 13.5, 19.5, 18.5, 0.8));
    };
    "speedometer", Data, "speedometer gauge performance meter kpi", |p| {
        let mut ring = arc_pts(12.0, 15.0, 10.0, 10.0, 180.0, 360.0);
        ring.push([22.0, 17.0]);
        ring.push([2.0, 17.0]);
        p.body(ring).width(1.8).cut_line(&[(12.0, 15.0), (16.5, 9.0)]).cut(circ(12.0, 15.0, 1.6));
    };
    "rising arrow", Data, "rising arrow growth increase improvement up", |p| {
        p.body(rot(up_arrow(12.0, 2.0, 9.5, 22.0, 13.0, 2.6), 12.0, 12.0, 45.0));
    };
    "falling arrow", Data, "falling arrow decline decrease reduction down", |p| {
        p.body(rot(up_arrow(12.0, 2.0, 9.5, 22.0, 13.0, 2.6), 12.0, 12.0, 135.0));
    };
    "analytics", Data, "analytics analysis insight magnifier data review", |p| {
        p.body_rings(vec![circ(10.0, 10.0, 8.2), circ(10.0, 10.0, 6.0)]);
        p.body(stroke(&[(16.0, 16.0), (21.0, 21.0)], 3.4));
        p.solid(rr(6.5, 10.0, 8.3, 13.5, 0.4)).solid(rr(9.1, 7.0, 10.9, 13.5, 0.4)).solid(rr(11.7, 8.5, 13.5, 13.5, 0.4));
    };
    "funnel chart", Data, "funnel chart conversion pipeline stages screening", |p| {
        p.body(pts(&[(2.0, 3.0), (22.0, 3.0), (19.6, 8.0), (4.4, 8.0)]));
        p.body(pts(&[(5.4, 10.0), (18.6, 10.0), (16.2, 15.0), (7.8, 15.0)]));
        p.body(pts(&[(8.8, 17.0), (15.2, 17.0), (13.8, 21.5), (10.2, 21.5)]));
    };
    "data table", Data, "data table grid rows columns results", |p| {
        p.body(rr(2.5, 4.0, 21.5, 20.0, 1.5));
        p.width(1.2).cut_line(&[(4.0, 9.0), (20.0, 9.0)]).cut_line(&[(4.0, 14.0), (20.0, 14.0)]).cut(rr(8.6, 9.8, 9.6, 18.5, 0.0)).cut(rr(14.6, 9.8, 15.6, 18.5, 0.0));
    };
    // ---------------------------------------------------------------- regulatory and quality
    "approved document", Regulatory, "approved document approval accepted signed off", |p| {
        p.body(page(4.0, 2.0, 20.0, 22.0, 4.0)).width(2.0).cut_line(&[(8.0, 13.0), (11.0, 16.0), (16.0, 10.0)]);
    };
    "rejected document", Regulatory, "rejected document refused declined error", |p| {
        p.body(page(4.0, 2.0, 20.0, 22.0, 4.0)).cut(xmark(12.0, 13.0, 4.5, 1.1));
    };
    "submission", Regulatory, "submission dossier upload filing regulatory send", |p| {
        p.body(page(4.0, 2.0, 20.0, 22.0, 4.0)).cut(up_arrow(12.0, 7.0, 12.0, 18.5, 8.0, 1.3));
    };
    "stamp", Regulatory, "stamp approval seal official authorise", |p| {
        p.body(blob(&[(12.0, 2.0), (15.0, 3.5), (14.5, 8.0), (14.0, 11.0), (12.0, 11.8), (10.0, 11.0), (9.5, 8.0), (9.0, 3.5)]));
        p.body(rr(3.0, 12.5, 21.0, 17.0, 1.5));
        p.solid(rr(4.0, 19.5, 20.0, 21.5, 0.6));
    };
    "certificate", Regulatory, "certificate accreditation diploma qualification award", |p| {
        p.body(rr(2.0, 3.0, 22.0, 16.0, 1.5));
        p.width(1.3).cut_line(&[(5.0, 7.0), (14.0, 7.0)]).cut_line(&[(5.0, 10.5), (11.0, 10.5)]);
        p.body(circ(17.0, 15.0, 3.6)).cut(circ(17.0, 15.0, 1.4));
        p.solid(pts(&[(14.8, 17.6), (14.0, 22.0), (16.0, 20.8), (17.0, 22.0), (17.0, 18.6)]));
    };
    "audit", Regulatory, "audit inspection review check verify", |p| {
        p.body_rings(vec![circ(10.0, 10.0, 8.2), circ(10.0, 10.0, 6.0)]);
        p.body(stroke(&[(16.0, 16.0), (21.0, 21.0)], 3.4));
        p.width(1.8).line(&[(6.8, 10.2), (9.0, 12.4), (13.2, 7.8)]);
    };
    "gavel", Regulatory, "gavel law legal court judgement ruling", |p| {
        p.body(rot(rr(4.0, 5.5, 14.0, 10.5, 1.2), 9.0, 8.0, -45.0));
        p.width(2.6).line(&[(11.0, 10.0), (19.5, 18.5)]);
        p.body(rr(3.0, 19.0, 13.0, 21.8, 1.0));
    };
    "contract", Regulatory, "contract agreement legal signed document", |p| {
        p.body(page(4.0, 2.0, 20.0, 22.0, 4.0));
        p.width(1.3).cut_line(&[(7.0, 7.0), (14.0, 7.0)]).cut_line(&[(7.0, 10.5), (17.0, 10.5)]).cut_line(&curve(&[(7.0, 17.5), (9.0, 15.0), (10.5, 18.0), (12.5, 16.0)])).cut(circ(16.0, 16.8, 2.0));
    };
    "intellectual property", Regulatory, "copyright intellectual property ip patent rights", |p| {
        p.body(circ(12.0, 12.0, 9.5)).width(2.0).cut_line(&arc_pts(12.0, 12.0, 4.2, 4.2, 40.0, 320.0).into_iter().map(|[x, y]| (x, y)).collect::<Vec<_>>());
    };
    "data privacy", Regulatory, "privacy gdpr data protection security confidential", |p| {
        p.body(pts(&[(12.0, 2.0), (16.5, 3.8), (20.0, 4.8), (19.8, 10.5), (17.5, 16.0), (12.0, 21.5), (6.5, 16.0), (4.2, 10.5), (4.0, 4.8), (7.5, 3.8)]));
        p.cut(rr(8.8, 10.5, 15.2, 15.5, 0.8)).width(1.4).cut_line(&arc_pts(12.0, 9.0, 2.2, 2.2, 180.0, 360.0).into_iter().map(|[x, y]| (x, y)).collect::<Vec<_>>());
    };
    "quality seal", Regulatory, "quality seal badge certified guarantee standard", |p| {
        p.solid(pts(&[(8.0, 15.0), (6.0, 22.0), (9.0, 20.5), (10.5, 22.5), (11.5, 16.5)])).solid(pts(&[(16.0, 15.0), (18.0, 22.0), (15.0, 20.5), (13.5, 22.5), (12.5, 16.5)]));
        p.body(star(12.0, 9.5, 8.0, 0.86, 16)).width(1.8).cut_line(&[(8.6, 9.6), (11.0, 12.0), (15.4, 7.4)]);
    };
    "quality standard", Regulatory, "iso standard quality gear process certified", |p| {
        p.body(gear(12.0, 12.0, 10.0, 8)).width(1.8).cut_line(&[(8.0, 12.0), (11.0, 15.0), (16.0, 9.0)]);
    };
    "procedure", Regulatory, "sop procedure standard operating steps document", |p| {
        p.body(page(4.0, 2.0, 20.0, 22.0, 4.0));
        p.width(1.3);
        for y in [8.0f32, 12.5, 17.0] {
            p.cut(circ(8.0, y, 1.2)).cut_line(&[(10.8, y), (16.5, y)]);
        }
    };
    "package leaflet", Regulatory, "package leaflet label insert patient information smpc", |p| {
        p.body(pts(&[(2.0, 4.0), (12.0, 6.0), (12.0, 21.0), (2.0, 19.0)])).body(pts(&[(12.0, 6.0), (22.0, 4.0), (22.0, 19.0), (12.0, 21.0)]));
        p.width(1.2).cut_line(&[(15.0, 9.0), (19.5, 8.0)]).cut_line(&[(15.0, 12.5), (19.5, 11.5)]).cut_line(&[(15.0, 16.0), (18.0, 15.4)]);
    };
    "safety report", Regulatory, "safety report pharmacovigilance psur adverse event report", |p| {
        p.body(page(4.0, 2.0, 20.0, 22.0, 4.0)).cut(pts(&[(12.0, 8.0), (17.0, 17.5), (7.0, 17.5)]));
    };
    "deadline", Regulatory, "deadline due date urgent timeline", |p| {
        p.body(rr(3.0, 5.0, 21.0, 21.5, 2.0));
        p.width(2.0).line(&[(8.0, 2.5), (8.0, 6.5)]).line(&[(16.0, 2.5), (16.0, 6.5)]);
        p.width(2.2).cut_line(&[(12.0, 9.5), (12.0, 14.5)]).cut(circ(12.0, 18.0, 1.4));
    };
    "document versions", Regulatory, "versions history revisions drafts document copies", |p| {
        p.width(1.6).line(&[(8.0, 5.0), (8.0, 2.0), (20.0, 2.0), (20.0, 16.5), (17.0, 16.5)]);
        p.width(2.0).body(rr(4.0, 6.0, 16.0, 22.0, 1.0));
        p.width(1.3).cut_line(&[(6.8, 11.0), (13.2, 11.0)]).cut_line(&[(6.8, 15.0), (13.2, 15.0)]);
    };
    "government", Regulatory, "government agency authority regulator institution", |p| {
        p.body(pts(&[(2.0, 8.0), (12.0, 2.5), (22.0, 8.0)]));
        for x in [4.5f32, 9.5, 14.5, 19.5] {
            p.body(rr(x - 1.2, 10.0, x + 1.2, 18.0, 0.0));
        }
        p.body(rr(2.0, 19.0, 22.0, 21.5, 0.0));
    };
    // ---------------------------------------------------------------- meetings and teams
    "colleagues", Meetings, "colleagues pair two people partners team", |p| {
        p.person(7.0, 6.0, 2.4).person(17.0, 6.0, 2.4);
    };
    "conference", Meetings, "conference meeting table people discussion", |p| {
        for x in [5.0f32, 12.0, 19.0] {
            let [h, s] = little_person(x, 5.0, 1.9);
            p.body(h).body(s);
        }
        p.body(rr(1.5, 14.5, 22.5, 17.5, 0.8));
        p.width(1.6).line(&[(4.0, 17.5), (4.0, 22.0)]).line(&[(20.0, 17.5), (20.0, 22.0)]);
    };
    "webinar", Meetings, "webinar online meeting laptop video presenter", |p| {
        p.body(rr(4.0, 3.0, 20.0, 15.0, 1.5)).cut(circ(12.0, 7.5, 1.8));
        let mut sh = arc_pts(12.0, 13.8, 3.4, 2.8, 180.0, 360.0);
        sh.push([15.4, 13.8]);
        p.cut(sh);
        p.body(pts(&[(2.0, 16.5), (22.0, 16.5), (20.5, 20.0), (3.5, 20.0)]));
    };
    "video conference", Meetings, "video conference call online meeting remote grid", |p| {
        p.body(rr(2.0, 3.0, 22.0, 17.0, 1.8));
        p.cut(rr(4.0, 5.0, 11.4, 9.6, 0.6)).cut(rr(12.6, 5.0, 20.0, 9.6, 0.6)).cut(rr(4.0, 10.4, 11.4, 15.0, 0.6)).cut(rr(12.6, 10.4, 20.0, 15.0, 0.6));
        p.width(1.8).line(&[(12.0, 17.0), (12.0, 20.5)]).line(&[(7.5, 21.0), (16.5, 21.0)]);
    };
    "agenda", Meetings, "agenda plan topics list meeting outline", |p| {
        p.body(rr(4.0, 4.0, 20.0, 22.0, 2.0)).width(1.3);
        for y in [9.0f32, 13.0, 17.0] {
            p.cut(rr(6.8, y - 1.0, 8.8, y + 1.0, 0.3)).cut_line(&[(10.8, y), (17.0, y)]);
        }
        p.solid(rr(8.5, 2.0, 15.5, 5.5, 1.0));
    };
    "meeting notes", Meetings, "notes minutes notepad meeting record", |p| {
        p.body(rr(4.0, 4.0, 20.0, 22.0, 1.5)).width(1.3).cut_line(&[(7.0, 10.0), (17.0, 10.0)]).cut_line(&[(7.0, 13.5), (17.0, 13.5)]).cut_line(&[(7.0, 17.0), (13.0, 17.0)]);
        for x in [7.5f32, 12.0, 16.5] {
            p.width(1.6).line(&[(x, 2.0), (x, 6.0)]);
        }
    };
    "discussion", Meetings, "discussion conversation dialogue chat talk", |p| {
        p.body(bubble(2.0, 3.0, 14.0, 11.0, false));
        p.body(bubble(10.0, 10.5, 22.0, 18.0, true));
    };
    "questions and answers", Meetings, "q&a questions answers faq ask help", |p| {
        p.body(bubble(2.5, 2.5, 21.5, 17.0, false));
        p.width(1.8).cut_line(&curve(&[(9.6, 7.6), (10.4, 5.6), (12.2, 5.0), (14.0, 5.8), (14.2, 7.8), (12.2, 9.4), (12.2, 11.0)])).cut(circ(12.2, 13.6, 1.2));
    };
    "brainstorm", Meetings, "brainstorm ideas thinking cloud creativity", |p| {
        p.body(blob(&[(4.0, 15.0), (3.0, 11.0), (6.0, 8.0), (9.0, 4.5), (14.0, 4.0), (17.0, 7.0), (20.5, 8.5), (21.5, 13.0), (19.0, 16.5), (12.0, 17.0)]));
        p.cut(circ(8.0, 12.0, 1.3)).cut(circ(12.0, 11.5, 1.3)).cut(circ(16.0, 12.0, 1.3));
        p.solid(circ(5.0, 19.5, 1.5)).solid(circ(2.5, 22.0, 0.9));
    };
    "flip chart", Meetings, "flip chart easel workshop training whiteboard", |p| {
        p.body(rr(3.0, 2.5, 21.0, 15.5, 1.0)).width(1.6).cut_line(&[(6.0, 12.0), (9.5, 8.5), (12.5, 10.5), (17.5, 6.0)]);
        p.width(1.6).line(&[(8.0, 15.5), (5.5, 22.0)]).line(&[(16.0, 15.5), (18.5, 22.0)]).line(&[(12.0, 15.5), (12.0, 20.0)]);
    };
    "medal", Meetings, "medal award winner recognition first prize", |p| {
        p.solid(pts(&[(6.0, 2.0), (10.0, 2.0), (13.0, 9.0), (10.5, 10.0)])).solid(pts(&[(18.0, 2.0), (14.0, 2.0), (11.0, 9.0), (13.5, 10.0)]));
        p.body(circ(12.0, 15.5, 6.5)).cut(star(12.0, 15.8, 3.8, 0.45, 5));
    };
    "name badge", Meetings, "name badge lanyard id delegate attendee pass", |p| {
        p.width(1.4).line(&[(8.0, 7.5), (10.0, 1.5)]).line(&[(16.0, 7.5), (14.0, 1.5)]);
        p.width(2.0).body(rr(5.0, 7.0, 19.0, 21.5, 2.0)).cut(circ(12.0, 12.0, 2.2));
        let mut sh = arc_pts(12.0, 18.6, 4.0, 3.2, 180.0, 360.0);
        sh.push([16.0, 19.0]);
        sh.push([8.0, 19.0]);
        p.cut(sh);
    };
    "event", Meetings, "event calendar special date congress", |p| {
        p.body(rr(3.0, 5.0, 21.0, 21.5, 2.0));
        p.width(2.0).line(&[(8.0, 2.5), (8.0, 6.5)]).line(&[(16.0, 2.5), (16.0, 6.5)]);
        p.cut(star(12.0, 14.0, 5.0, 0.45, 5));
    };
    "training", Meetings, "training seminar teaching lecture education board", |p| {
        p.body(rr(9.0, 3.0, 22.0, 14.0, 1.0)).width(1.3).cut_line(&[(12.0, 7.0), (19.0, 7.0)]).cut_line(&[(12.0, 10.5), (17.0, 10.5)]);
        p.person(5.0, 9.0, 1.9);
        p.width(1.4).line(&[(8.0, 13.5), (11.0, 11.5)]);
    };
    "team", Meetings, "team group people staff department", |p| {
        let [h, s] = little_person(5.0, 7.0, 1.8);
        p.body(h).body(s);
        let [h, s] = little_person(19.0, 7.0, 1.8);
        p.body(h).body(s);
        p.person(12.0, 5.5, 2.5);
    };
    // ---------------------------------------------------------------- process and flow
    "workflow", Process, "workflow process steps flow boxes sequence", |p| {
        p.body(rr(1.5, 9.0, 7.0, 15.0, 1.2)).body(rr(9.25, 9.0, 14.75, 15.0, 1.2)).body(rr(17.0, 9.0, 22.5, 15.0, 1.2));
        p.width(1.4).line(&[(7.0, 12.0), (9.25, 12.0)]).line(&[(14.75, 12.0), (17.0, 12.0)]);
    };
    "flowchart", Process, "flowchart decision process diagram algorithm", |p| {
        p.body(rr(7.0, 1.5, 17.0, 6.0, 1.0)).body(pts(&[(12.0, 8.5), (16.0, 12.0), (12.0, 15.5), (8.0, 12.0)])).body(rr(7.0, 18.0, 17.0, 22.5, 1.0));
        p.width(1.4).line(&[(12.0, 6.0), (12.0, 8.5)]).line(&[(12.0, 15.5), (12.0, 18.0)]).line(&[(16.0, 12.0), (20.5, 12.0), (20.5, 20.25), (17.0, 20.25)]);
    };
    "chevron steps", Process, "chevron steps process stages phases sequence", |p| {
        for x in [1.5f32, 8.5, 15.5] {
            p.body(pts(&[(x, 6.0), (x + 4.5, 6.0), (x + 7.5, 12.0), (x + 4.5, 18.0), (x, 18.0), (x + 3.0, 12.0)]));
        }
    };
    "milestone", Process, "milestone flag goal achievement summit", |p| {
        let mut hill = arc_pts(12.0, 26.0, 12.0, 9.5, 180.0, 360.0);
        hill.push([24.0, 22.0]);
        hill.push([0.0, 22.0]);
        p.body(hill.into_iter().map(|[x, y]| [x.clamp(1.0, 23.0), y.min(21.5)]).collect());
        p.width(1.6).line(&[(12.0, 16.5), (12.0, 2.5)]).solid(pts(&[(12.0, 2.5), (19.0, 5.0), (12.0, 7.5)]));
    };
    "roadmap", Process, "roadmap road journey path plan strategy", |p| {
        let c = curve(&[(4.5, 20.0), (6.5, 14.5), (16.0, 13.5), (17.5, 8.0), (10.5, 6.0), (12.0, 3.5)]);
        p.body(stroke(&c, 5.0));
        p.width(1.0);
        let n = c.len();
        for k in (2..n.saturating_sub(3)).step_by(5) {
            p.cut_line(&c[k..(k + 3).min(n)]);
        }
    };
    "decision", Process, "decision choice question diamond branch", |p| {
        p.body(pts(&[(12.0, 1.5), (22.5, 12.0), (12.0, 22.5), (1.5, 12.0)]));
        p.width(1.8).cut_line(&curve(&[(9.6, 9.4), (10.4, 7.4), (12.2, 6.8), (14.0, 7.6), (14.2, 9.6), (12.2, 11.2), (12.2, 12.8)])).cut(circ(12.2, 15.6, 1.2));
    };
    "gears", Process, "gears cogs mechanism process operations engineering", |p| {
        p.body(gear(9.0, 9.0, 7.5, 8)).cut(circ(9.0, 9.0, 2.4));
        p.body(gear(17.0, 17.0, 5.5, 6)).cut(circ(17.0, 17.0, 1.8));
    };
    "tree structure", Process, "tree hierarchy structure branches levels", |p| {
        p.body(rr(9.0, 2.0, 15.0, 6.5, 1.0)).body(rr(2.0, 16.0, 8.0, 20.5, 1.0)).body(rr(9.0, 16.0, 15.0, 20.5, 1.0)).body(rr(16.0, 16.0, 22.0, 20.5, 1.0));
        p.width(1.4).line(&[(12.0, 6.5), (12.0, 16.0)]).line(&[(5.0, 16.0), (5.0, 11.0), (19.0, 11.0), (19.0, 16.0)]);
    };
    "input output", Process, "input output process transformation system", |p| {
        p.body(rr(8.0, 6.0, 16.0, 18.0, 1.5)).cut(gear(12.0, 12.0, 3.0, 6));
        p.width(1.6).line(&[(1.5, 12.0), (5.0, 12.0)]).solid(pts(&[(7.5, 12.0), (4.5, 9.5), (4.5, 14.5)])).line(&[(16.0, 12.0), (19.5, 12.0)]).solid(pts(&[(22.5, 12.0), (19.5, 9.5), (19.5, 14.5)]));
    };
    "pyramid", Process, "pyramid hierarchy levels tiers priority", |p| {
        p.body(pts(&[(12.0, 2.0), (16.0, 8.5), (8.0, 8.5)])).body(pts(&[(7.0, 10.2), (17.0, 10.2), (19.8, 14.8), (4.2, 14.8)])).body(pts(&[(3.2, 16.5), (20.8, 16.5), (23.0, 21.5), (1.0, 21.5)]));
    };
    "matrix", Process, "matrix 2x2 quadrant grid four boxes", |p| {
        p.body(rr(2.5, 2.5, 11.0, 11.0, 1.2)).body(rr(13.0, 2.5, 21.5, 11.0, 1.2)).body(rr(2.5, 13.0, 11.0, 21.5, 1.2)).body(rr(13.0, 13.0, 21.5, 21.5, 1.2));
    };
    "kanban board", Process, "kanban board tasks columns agile project", |p| {
        p.body(rr(2.0, 3.0, 22.0, 21.0, 1.8));
        p.cut(rr(4.0, 5.5, 8.6, 9.5, 0.5)).cut(rr(4.0, 11.0, 8.6, 15.0, 0.5)).cut(rr(9.7, 5.5, 14.3, 9.5, 0.5)).cut(rr(15.4, 5.5, 20.0, 9.5, 0.5)).cut(rr(15.4, 11.0, 20.0, 15.0, 0.5)).cut(rr(15.4, 16.5, 20.0, 19.0, 0.5));
    };
    "target arrow", Process, "target goal objective aim arrow bullseye", |p| {
        p.body_rings(vec![circ(11.0, 13.0, 9.0), circ(11.0, 13.0, 6.0)]).body(circ(11.0, 13.0, 3.0));
        p.width(1.8).line(&[(11.0, 13.0), (19.0, 5.0)]).solid(pts(&[(18.0, 3.0), (21.5, 2.5), (21.0, 6.0), (19.5, 7.0), (17.0, 4.5)]));
    };
    "hexagon network", Process, "hexagon network structure connection cells honeycomb", |p| {
        p.body(ngon(12.0, 7.0, 4.8, 6, 0.0)).body(ngon(7.5, 16.0, 4.8, 6, 0.0)).body(ngon(16.5, 16.0, 4.8, 6, 0.0));
    };
}

solos! { SOLOS, Line;
    "line graph", Data, "line graph trend time series chart results", |p| {
        p.width(1.6).pl(&[(3.0, 3.0), (3.0, 21.0), (21.0, 21.0)]).width(2.0).pl(&[(5.5, 16.0), (10.0, 11.0), (13.5, 14.0), (19.5, 6.0)]);
        p.disc(10.0, 11.0, 1.6).disc(13.5, 14.0, 1.6).disc(19.5, 6.0, 1.6);
    };
    "box plot", Data, "box plot whisker distribution median statistics", |p| {
        p.width(1.4).l(7.0, 3.0, 7.0, 7.0).l(7.0, 15.0, 7.0, 20.0).l(5.0, 3.0, 9.0, 3.0).l(5.0, 20.0, 9.0, 20.0);
        p.width(1.6).bx(4.0, 7.0, 10.0, 15.0, 0.5).l(4.0, 11.0, 10.0, 11.0);
        p.width(1.4).l(17.0, 5.0, 17.0, 9.0).l(17.0, 16.0, 17.0, 21.0).l(15.0, 5.0, 19.0, 5.0).l(15.0, 21.0, 19.0, 21.0);
        p.width(1.6).bx(14.0, 9.0, 20.0, 16.0, 0.5).l(14.0, 12.0, 20.0, 12.0);
    };
    "survival curve", Data, "kaplan meier survival curve time to event oncology", |p| {
        p.width(1.4).pl(&[(3.0, 3.0), (3.0, 21.0), (21.0, 21.0)]);
        p.width(1.8).pl(&[(4.0, 4.5), (8.0, 4.5), (8.0, 8.0), (11.0, 8.0), (11.0, 11.0), (14.0, 11.0), (14.0, 13.5), (18.0, 13.5), (18.0, 15.5), (21.0, 15.5)]);
        p.width(1.2).pl(&[(4.0, 4.5), (6.0, 4.5), (6.0, 9.0), (9.5, 9.0), (9.5, 14.0), (13.0, 14.0), (13.0, 17.0), (21.0, 17.0)]);
    };
    "forest plot", Data, "forest plot meta analysis hazard ratio confidence interval subgroup", |p| {
        p.width(1.2).l(12.0, 2.0, 12.0, 22.0);
        for (y, a, b, m) in [(5.0f32, 7.0f32, 15.0f32, 10.5f32), (10.0, 9.0, 18.5, 13.5), (15.0, 4.0, 13.0, 8.0)] {
            p.width(1.4).l(a, y, b, y).rings(vec![vec![[m - 1.6, y - 1.6], [m + 1.6, y - 1.6], [m + 1.6, y + 1.6], [m - 1.6, y + 1.6]]]);
        }
        p.poly(&[(9.5, 20.0), (11.0, 18.5), (12.5, 20.0), (11.0, 21.5)]);
    };
    "pictogram", Data, "pictogram people chart proportion icon array population", |p| {
        for (k, x) in [3.0f32, 7.5, 12.0, 16.5, 21.0].iter().enumerate() {
            let [h, s] = little_person(*x, 8.0, 1.5);
            if k < 3 {
                p.rings(vec![h]).rings(vec![s]);
            } else {
                p.width(1.0).o(*x, 8.0, 1.5);
                let pts: Vec<(f32, f32)> = s.iter().map(|q| (q[0], q[1])).collect();
                p.pg(&pts);
            }
        }
    };
    "waterfall chart", Data, "waterfall chart bridge contribution change", |p| {
        p.fr(2.5, 9.0, 6.0, 21.0).fr(7.5, 5.0, 11.0, 9.0).fr(12.5, 9.0, 16.0, 13.0).fr(18.0, 13.0, 21.5, 21.0);
        p.width(1.0).l(6.0, 9.0, 7.5, 9.0).l(11.0, 9.0, 12.5, 9.0).l(16.0, 13.0, 18.0, 13.0);
    };
    "cycle arrows", Process, "cycle loop iterative continuous circular process", |p| {
        p.width(2.0).arc(12.0, 12.0, 8.0, -80.0, 20.0).head(19.0, 15.5, 110.0, 4.0).arc(12.0, 12.0, 8.0, 40.0, 140.0).head(4.0, 15.0, 230.0, 4.0).arc(12.0, 12.0, 8.0, 160.0, 260.0).head(11.0, 4.0, -15.0, 4.0);
    };
    "branching", Process, "branch split fork path options diverge", |p| {
        p.width(2.0).l(6.0, 22.0, 6.0, 2.0).pl(&[(6.0, 15.0), (16.0, 9.0), (16.0, 4.0)]);
        p.disc(6.0, 2.5, 2.2).disc(16.0, 3.5, 2.2).disc(6.0, 21.5, 2.2);
    };
    "merging", Process, "merge combine join converge integrate", |p| {
        p.width(2.0).pl(&[(4.0, 3.0), (12.0, 12.0)]).pl(&[(20.0, 3.0), (12.0, 12.0)]).l(12.0, 12.0, 12.0, 18.0).head(12.0, 22.0, 90.0, 4.5);
    };
    "venn diagram", Process, "venn diagram overlap intersection two sets", |p| {
        p.width(1.8).o(8.5, 12.0, 6.5).o(15.5, 12.0, 6.5);
    };
    "venn three", Process, "venn diagram three sets overlap intersection", |p| {
        p.width(1.6).o(12.0, 8.0, 5.5).o(8.5, 14.5, 5.5).o(15.5, 14.5, 5.5);
    };
    "hub and spoke", Process, "hub spoke central network radial connections", |p| {
        p.width(1.4);
        for k in 0..6 {
            let a = (k as f32 * 60.0 - 90.0).to_radians();
            p.l(12.0, 12.0, 12.0 + 8.5 * a.cos(), 12.0 + 8.5 * a.sin()).disc(12.0 + 8.5 * a.cos(), 12.0 + 8.5 * a.sin(), 2.0);
        }
        p.disc(12.0, 12.0, 3.6);
    };
    "four step cycle", Process, "cycle four steps pdca plan do check act", |p| {
        for k in 0..4 {
            let a = (k as f32 * 90.0 - 90.0).to_radians();
            p.disc(12.0 + 8.0 * a.cos(), 12.0 + 8.0 * a.sin(), 2.8);
            let b0 = k as f32 * 90.0 - 90.0 + 24.0;
            p.width(1.4).arc(12.0, 12.0, 8.0, b0, b0 + 42.0);
        }
    };
    "vertical timeline", Process, "vertical timeline history chronology steps", |p| {
        p.width(1.6).l(7.0, 2.0, 7.0, 22.0);
        for y in [4.5f32, 12.0, 19.5] {
            p.disc(7.0, y, 2.2).width(1.6).l(11.0, y, 20.0, y);
        }
    };
    "feedback loop", Process, "feedback loop return iterate review improve", |p| {
        p.width(2.0).l(2.5, 15.0, 17.0, 15.0).head(21.5, 15.0, 0.0, 4.0).pl(&[(15.0, 15.0), (15.0, 6.0), (7.0, 6.0), (7.0, 11.5)]).head(7.0, 13.5, 90.0, 3.6);
    };
}
