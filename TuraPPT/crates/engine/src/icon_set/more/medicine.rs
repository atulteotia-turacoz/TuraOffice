//! Medicines and drug forms; clinical trials; care settings and people.

use super::super::{IconCategory, IconDef, IconStyle, arc_pts};
use super::{blob, circ, cross, curve, drop, duals, heart, oval, page, pts, rot, rr, solos, star};

pub(super) static TABLES: &[&[IconDef]] = &[DUALS, SOLOS];

/// A calendar: its page with the binding rings on top.
fn calendar(p: &mut super::Pen) {
    p.body(rr(3.0, 5.0, 21.0, 21.5, 2.0));
    p.width(1.4).cut_line(&[(4.5, 9.5), (19.5, 9.5)]).width(2.0).line(&[(8.0, 2.5), (8.0, 6.5)]).line(&[(16.0, 2.5), (16.0, 6.5)]);
}

/// A clipboard with its clip.
fn clipboard(p: &mut super::Pen) {
    p.body(rr(4.0, 4.0, 20.0, 22.0, 2.0));
    p.solid(rr(8.5, 2.0, 15.5, 5.5, 1.0));
}

/// A house.
fn house(p: &mut super::Pen) {
    p.body(pts(&[(12.0, 2.5), (21.5, 11.0), (19.0, 11.0), (19.0, 21.0), (5.0, 21.0), (5.0, 11.0), (2.5, 11.0)]));
}

/// A map pin, its point at (`cx`, `cy` + 2.2 r).
fn pin(p: &mut super::Pen, cx: f32, cy: f32, r: f32) {
    let mut ring = arc_pts(cx, cy, r, r, 145.0, 395.0);
    ring.push([cx, cy + r * 2.0]);
    p.body(ring).cut(circ(cx, cy, r * 0.42));
}

duals! { DUALS;
    // ---------------------------------------------------------------- medicines
    "round tablet", Medicines, "tablet pill medicine drug dose oral scored", |p| {
        p.body(circ(12.0, 12.0, 9.0)).width(1.8).cut_line(&[(6.5, 12.0), (17.5, 12.0)]);
    };
    "oval tablet", Medicines, "tablet caplet pill medicine oral", |p| {
        p.body(rot(oval(12.0, 12.0, 10.0, 5.8), 12.0, 12.0, -30.0));
        let (s, c) = 60f32.to_radians().sin_cos();
        p.width(1.6).cut_line(&[(12.0 - c * 3.2, 12.0 - s * 3.2), (12.0 + c * 3.2, 12.0 + s * 3.2)]);
    };
    "capsule pill", Medicines, "capsule pill medicine drug oral gelcap", |p| {
        p.body(rot(rr(2.5, 7.5, 21.5, 16.5, 4.5), 12.0, 12.0, -40.0)).cut(rot(rr(13.0, 9.6, 19.4, 14.4, 2.4), 12.0, 12.0, -40.0));
    };
    "pills", Medicines, "pills tablets capsules medication drugs", |p| {
        p.body(circ(8.0, 15.5, 5.5)).width(1.5).cut_line(&[(4.8, 15.5), (11.2, 15.5)]);
        p.body(rot(rr(11.5, 4.0, 22.5, 10.0, 3.0), 17.0, 7.0, -35.0)).cut(rot(rr(17.5, 5.5, 21.0, 8.5, 1.5), 17.0, 7.0, -35.0));
    };
    "blister pack", Medicines, "blister pack tablets strip pills packaging", |p| {
        p.body(rr(4.0, 2.5, 20.0, 21.5, 2.0));
        for r in 0..3 {
            for c in 0..2 {
                p.cut(circ(8.6 + c as f32 * 6.8, 6.8 + r as f32 * 5.2, 1.9));
            }
        }
    };
    "liquid medicine", Medicines, "syrup bottle liquid oral solution suspension", |p| {
        p.body(rr(9.0, 2.0, 15.0, 5.0, 0.8));
        p.body(pts(&[(9.5, 5.5), (14.5, 5.5), (14.5, 7.5), (18.0, 10.0), (18.0, 22.0), (6.0, 22.0), (6.0, 10.0), (9.5, 7.5)]));
        p.cut(rr(8.2, 12.5, 15.8, 19.0, 1.0));
    };
    "dose cup", Medicines, "dose cup measure liquid dosing", |p| {
        p.body(pts(&[(5.0, 4.0), (19.0, 4.0), (17.0, 21.0), (7.0, 21.0)]));
        p.width(1.3).cut_line(&[(8.0, 9.0), (11.0, 9.0)]).cut_line(&[(8.5, 13.0), (11.0, 13.0)]).cut_line(&[(9.0, 17.0), (11.0, 17.0)]);
    };
    "ampoule", Medicines, "ampoule ampule injection glass vial", |p| {
        p.body(blob(&[(12.0, 2.0), (13.6, 4.5), (13.0, 7.5), (13.5, 9.0), (16.5, 12.0), (16.5, 21.0), (7.5, 21.0), (7.5, 12.0), (10.5, 9.0), (11.0, 7.5), (10.4, 4.5)]));
        p.width(1.3).cut_line(&[(10.0, 15.0), (14.0, 15.0)]);
    };
    "auto-injector", Medicines, "autoinjector pen injection self injection biologic device", |p| {
        p.body(rot(rr(9.0, 1.5, 15.0, 17.0, 2.5), 12.0, 12.0, 40.0)).cut(rot(rr(10.8, 6.0, 13.2, 11.0, 1.0), 12.0, 12.0, 40.0));
        p.body(rot(rr(9.8, 18.0, 14.2, 22.5, 1.5), 12.0, 12.0, 40.0));
    };
    "insulin pen", Medicines, "insulin pen diabetes injection dose dial", |p| {
        p.body(rot(rr(10.0, 4.0, 14.0, 20.0, 1.8), 12.0, 12.0, 45.0)).cut(rot(rr(11.0, 6.0, 13.0, 9.5, 0.6), 12.0, 12.0, 45.0));
        p.body(rot(rr(9.5, 1.0, 14.5, 3.5, 1.0), 12.0, 12.0, 45.0));
        p.width(1.2).line(&[(6.6, 17.4), (3.5, 20.5)]);
    };
    "dry powder inhaler", Medicines, "inhaler dry powder respiratory asthma copd device", |p| {
        p.body(circ(11.0, 10.0, 8.0)).cut(circ(11.0, 10.0, 3.0));
        p.body(rr(7.5, 17.0, 14.5, 22.0, 1.5));
    };
    "skin patch", Medicines, "transdermal patch skin plaster nicotine hormone", |p| {
        p.body(rot(rr(3.0, 5.5, 21.0, 18.5, 4.0), 12.0, 12.0, -12.0)).cut(rot(rr(7.0, 9.0, 17.0, 15.0, 2.0), 12.0, 12.0, -12.0));
    };
    "infusion bag", Medicines, "iv bag infusion intravenous drip saline", |p| {
        p.body(rr(6.0, 2.0, 18.0, 15.0, 3.0));
        p.width(1.3).cut_line(&[(9.0, 6.0), (12.0, 6.0)]).cut_line(&[(9.0, 9.0), (12.0, 9.0)]).cut_line(&[(9.0, 12.0), (12.0, 12.0)]);
        p.solid(rr(10.5, 15.5, 13.5, 18.5, 0.8)).width(1.4).line(&[(12.0, 18.5), (12.0, 22.0)]);
    };
    "ointment", Medicines, "ointment cream tube topical gel dermatology", |p| {
        p.body(pts(&[(4.0, 7.0), (18.0, 9.0), (18.0, 15.0), (4.0, 17.0)]));
        p.width(1.2).cut_line(&[(6.0, 9.0), (6.0, 15.0)]);
        p.body(rr(18.8, 10.0, 22.0, 14.0, 1.0));
    };
    "eye drops", Medicines, "eye drops ophthalmic dropper bottle", |p| {
        p.body(pts(&[(11.0, 2.0), (13.0, 2.0), (14.0, 6.0), (16.0, 7.0), (16.0, 10.0), (8.0, 10.0), (8.0, 7.0), (10.0, 6.0)]));
        p.body(rr(7.0, 10.5, 17.0, 21.5, 2.0)).cut(rr(9.5, 13.0, 14.5, 18.0, 0.8));
    };
    "nasal spray", Medicines, "nasal spray nose intranasal device", |p| {
        p.body(rr(10.5, 2.0, 13.5, 8.0, 1.2));
        p.body(rr(8.0, 8.5, 16.0, 11.0, 0.8));
        p.body(rr(7.0, 11.5, 17.0, 22.0, 2.0));
        p.solid(circ(17.0, 3.0, 0.9)).solid(circ(19.0, 5.0, 0.9)).solid(circ(16.5, 6.0, 0.8));
    };
    "mortar and pestle", Medicines, "mortar pestle pharmacy compounding pharmaceutical", |p| {
        let mut bowl = arc_pts(12.0, 11.0, 9.0, 9.0, 0.0, 180.0);
        bowl.push([3.0, 11.0]);
        p.body(bowl);
        p.width(3.0).line(&[(13.0, 9.0), (19.5, 2.5)]);
    };
    "pharmacy cross", Medicines, "pharmacy cross chemist drugstore health", |p| {
        p.body(cross(12.0, 12.0, 10.0, 3.8));
    };
    "medicine box", Medicines, "medicine box carton pack packaging drug", |p| {
        p.body(rr(4.0, 6.0, 20.0, 21.0, 1.5)).cut(cross(12.0, 14.0, 3.8, 1.3));
        p.body(pts(&[(4.5, 5.0), (19.5, 5.0), (17.5, 2.0), (6.5, 2.0)]));
    };
    "cold chain", Medicines, "cold chain storage temperature refrigerated shipping", |p| {
        p.body(rr(2.0, 9.0, 14.0, 21.0, 1.5)).width(1.4).cut_line(&[(2.5, 13.0), (13.5, 13.0)]);
        p.width(1.4).line(&[(18.0, 2.0), (18.0, 12.0)]).line(&[(13.7, 4.5), (22.3, 9.5)]).line(&[(13.7, 9.5), (22.3, 4.5)]);
    };
    "dosing schedule", Medicines, "dosing schedule calendar medication adherence regimen", |p| {
        calendar(p);
        p.cut(rot(rr(7.5, 12.5, 16.5, 17.5, 2.5), 12.0, 15.0, -30.0));
    };
    "pill organiser", Medicines, "pill organiser box weekly adherence", |p| {
        p.body(rr(2.0, 7.0, 22.0, 17.0, 2.0));
        for c in 0..4 {
            p.cut(rr(4.0 + c as f32 * 4.6, 9.0, 7.6 + c as f32 * 4.6, 15.0, 0.8));
        }
    };
    "split tablet", Medicines, "half tablet split dose scored pill", |p| {
        p.body(super::sector(10.5, 12.0, 8.0, 90.0, 270.0)).body(super::sector(13.5, 12.0, 8.0, -90.0, 90.0));
    };
    "medication time", Medicines, "medication time reminder clock dose adherence", |p| {
        p.body(circ(10.0, 10.0, 8.0)).width(1.6).cut_line(&[(10.0, 5.5), (10.0, 10.0), (13.5, 12.0)]);
        p.body(rot(rr(13.0, 15.0, 23.0, 20.5, 2.75), 18.0, 17.75, -35.0));
    };
    "infusion pump", Medicines, "infusion pump iv device dose controller", |p| {
        p.body(rr(3.0, 4.0, 17.0, 20.0, 2.0)).cut(rr(5.5, 6.5, 14.5, 11.0, 0.8)).cut(circ(7.5, 15.5, 1.4)).cut(circ(12.5, 15.5, 1.4));
        p.width(1.5).line(&[(17.0, 8.0), (20.0, 8.0), (20.0, 22.0)]);
    };
    "oxygen cylinder", Medicines, "oxygen cylinder tank gas respiratory o2", |p| {
        p.body(rr(7.5, 6.0, 16.5, 22.0, 4.0)).cut(rr(10.0, 12.0, 14.0, 17.0, 0.8));
        p.body(rr(10.5, 2.0, 13.5, 5.5, 0.8));
        p.width(1.4).line(&[(13.5, 3.5), (17.5, 3.5)]);
    };
    // ---------------------------------------------------------------- clinical trials
    "trial participant", ClinicalTrials, "participant subject volunteer patient enrolled", |p| {
        p.person(9.5, 5.5, 2.6);
        p.body(circ(17.5, 17.0, 4.6)).width(1.5).cut_line(&[(15.3, 17.0), (17.0, 18.7), (19.8, 15.6)]);
    };
    "patient cohort", ClinicalTrials, "cohort patient group population participants", |p| {
        p.person(4.8, 8.8, 1.8).person(19.2, 8.8, 1.8).person(12.0, 6.0, 2.4);
    };
    "dose escalation", ClinicalTrials, "dose escalation titration step up dose finding", |p| {
        p.body(pts(&[(2.0, 21.0), (2.0, 17.0), (7.0, 17.0), (7.0, 13.0), (12.0, 13.0), (12.0, 9.0), (17.0, 9.0), (17.0, 5.0), (22.0, 5.0), (22.0, 21.0)]));
    };
    "visit schedule", ClinicalTrials, "visit schedule calendar appointment study visit", |p| {
        calendar(p);
        p.width(1.8).cut_line(&[(8.0, 15.5), (11.0, 18.5), (16.5, 12.5)]);
    };
    "informed consent", ClinicalTrials, "informed consent signature form agreement ethics", |p| {
        p.body(page(4.0, 2.0, 20.0, 22.0, 4.0));
        p.width(1.3).cut_line(&[(7.0, 7.0), (14.0, 7.0)]).cut_line(&[(7.0, 10.5), (17.0, 10.5)]);
        p.width(1.4).cut_line(&curve(&[(7.0, 17.5), (9.0, 14.5), (10.0, 18.0), (12.5, 15.0), (13.0, 17.5), (17.0, 17.0)]));
    };
    "study protocol", ClinicalTrials, "protocol study plan clipboard procedures", |p| {
        clipboard(p);
        p.width(1.4).cut_line(&[(7.5, 9.5), (16.5, 9.5)]).cut_line(&[(7.5, 13.0), (16.5, 13.0)]).cut_line(&[(7.5, 16.5), (13.5, 16.5)]);
    };
    "case report form", ClinicalTrials, "crf case report form data entry checkbox", |p| {
        p.body(page(4.0, 2.0, 20.0, 22.0, 4.0));
        p.width(1.3);
        for y in [7.0f32, 12.0, 17.0] {
            p.cut(rr(6.8, y - 1.5, 9.8, y + 1.5, 0.5)).cut_line(&[(11.5, y), (17.0, y)]);
        }
    };
    "adverse event", ClinicalTrials, "adverse event side effect safety pharmacovigilance alert", |p| {
        p.body(pts(&[(12.0, 2.5), (22.5, 20.5), (1.5, 20.5)]));
        p.width(2.2).cut_line(&[(12.0, 9.0), (12.0, 14.0)]).cut(circ(12.0, 17.2, 1.3));
    };
    "safety monitoring", ClinicalTrials, "safety monitoring shield check dsmb protection", |p| {
        p.body(pts(&[(12.0, 2.0), (16.5, 3.8), (20.0, 4.8), (19.8, 10.5), (17.5, 16.0), (12.0, 21.5), (6.5, 16.0), (4.2, 10.5), (4.0, 4.8), (7.5, 3.8)]));
        p.width(2.0).cut_line(&[(8.0, 11.5), (11.0, 14.5), (16.0, 8.5)]);
    };
    "primary endpoint", ClinicalTrials, "endpoint target outcome objective goal", |p| {
        p.body_rings(vec![circ(11.0, 13.0, 9.0), circ(11.0, 13.0, 6.0)]).body_rings(vec![circ(11.0, 13.0, 3.6), circ(11.0, 13.0, 1.4)]);
        p.width(1.8).line(&[(11.0, 13.0), (19.5, 4.5)]).line(&[(19.5, 4.5), (19.5, 2.0)]).line(&[(19.5, 4.5), (22.0, 4.5)]);
    };
    "placebo", ClinicalTrials, "placebo control comparator sugar pill dummy", |p| {
        p.body(circ(7.5, 12.0, 5.5)).width(1.5).cut_line(&[(4.5, 12.0), (10.5, 12.0)]);
        p.width(1.6).o(17.0, 12.0, 4.8);
    };
    "blinded study", ClinicalTrials, "blinding blinded double blind mask masked", |p| {
        p.body(blob(&[(2.0, 9.0), (7.0, 7.5), (12.0, 9.0), (17.0, 7.5), (22.0, 9.0), (21.0, 14.5), (16.5, 16.5), (12.0, 14.0), (7.5, 16.5), (3.0, 14.5)]));
        p.cut(oval(7.5, 11.5, 2.6, 1.6)).cut(oval(16.5, 11.5, 2.6, 1.6));
    };
    "enrolment", ClinicalTrials, "enrolment enrollment recruitment screening register", |p| {
        clipboard(p);
        p.cut(circ(12.0, 11.0, 2.4));
        let mut sh = arc_pts(12.0, 19.0, 4.2, 3.6, 180.0, 360.0);
        sh.push([16.2, 19.6]);
        sh.push([7.8, 19.6]);
        p.cut(sh);
    };
    "follow-up", ClinicalTrials, "follow up follow-up visit next later continuation", |p| {
        calendar(p);
        p.width(1.8).cut_line(&[(7.5, 15.5), (13.2, 15.5)]).cut(pts(&[(14.2, 12.2), (17.5, 15.5), (14.2, 18.8)]));
    };
    "withdrawal", ClinicalTrials, "withdrawal dropout discontinued participant leave", |p| {
        p.person(9.5, 5.5, 2.6);
        p.body(circ(17.5, 17.0, 4.6)).cut(rr(15.0, 16.1, 20.0, 17.9, 0.6));
    };
    "eligibility criteria", ClinicalTrials, "inclusion exclusion criteria eligibility checklist screening", |p| {
        p.body(page(4.0, 2.0, 20.0, 22.0, 4.0));
        p.width(1.5).cut_line(&[(6.5, 8.0), (8.0, 9.5), (10.5, 6.5)]).cut_line(&[(6.5, 15.0), (8.0, 16.5), (10.5, 13.5)]);
        p.width(1.3).cut_line(&[(12.5, 8.0), (17.0, 8.0)]).cut_line(&[(12.5, 15.0), (17.0, 15.0)]);
    };
    "trial sites", ClinicalTrials, "trial sites multicentre locations centres map", |p| {
        pin(p, 6.0, 12.0, 3.4);
        pin(p, 18.0, 12.0, 3.4);
        pin(p, 12.0, 5.5, 3.4);
    };
    // ---------------------------------------------------------------- care settings and people
    "clinic", CareSettings, "clinic hospital health centre building medical", |p| {
        p.body(pts(&[(2.0, 21.0), (2.0, 9.0), (12.0, 3.0), (22.0, 9.0), (22.0, 21.0)]));
        p.cut(cross(12.0, 11.0, 3.4, 1.2)).cut(rr(10.0, 16.0, 14.0, 21.5, 0.5));
    };
    "hospital bed", CareSettings, "hospital bed inpatient ward admission", |p| {
        p.body(pts(&[(2.0, 4.0), (4.5, 4.0), (4.5, 12.0), (22.0, 12.0), (22.0, 20.5), (19.5, 20.5), (19.5, 17.0), (4.5, 17.0), (4.5, 20.5), (2.0, 20.5)]));
        p.body(rr(6.0, 8.0, 10.5, 11.2, 1.5)).body(rr(11.5, 8.5, 21.5, 11.2, 1.0));
    };
    "pharmacist", CareSettings, "pharmacist pharmacy chemist healthcare professional", |p| {
        p.person(12.0, 5.5, 3.0);
        p.cut(rot(rr(9.4, 14.2, 14.6, 16.9, 1.35), 12.0, 15.55, -30.0));
    };
    "surgeon", CareSettings, "surgeon surgery operation theatre mask", |p| {
        p.body(pts(&[(7.0, 5.0), (12.0, 2.0), (17.0, 5.0), (17.0, 7.0), (7.0, 7.0)]));
        p.body(circ(12.0, 10.5, 4.2)).cut(rr(8.6, 11.0, 15.4, 13.4, 1.0));
        let mut sh = arc_pts(12.0, 22.5, 8.5, 7.5, 180.0, 360.0);
        sh.push([20.5, 22.5]);
        p.body(sh);
    };
    "caregiver", CareSettings, "caregiver carer care support nurse family", |p| {
        p.person(12.0, 5.5, 3.0).cut(heart(12.0, 15.0, 2.4));
    };
    "key opinion leader", CareSettings, "kol key opinion leader expert speaker thought leader specialist", |p| {
        p.person(10.0, 6.0, 3.0);
        p.solid(star(19.0, 5.0, 4.2, 0.45, 5));
    };
    "advisory board", CareSettings, "advisory board meeting panel experts round table", |p| {
        p.body(oval(12.0, 12.5, 6.5, 3.8));
        for (x, y) in [(12.0, 4.5), (4.0, 8.0), (20.0, 8.0), (4.0, 17.0), (20.0, 17.0), (12.0, 20.5)] {
            p.body(circ(x, y, 2.0));
        }
    };
    "patient support", CareSettings, "patient support care heart hand compassion programme", |p| {
        p.body(heart(12.0, 8.5, 5.5));
        p.body(blob(&[(2.0, 15.0), (6.0, 14.8), (10.0, 16.2), (15.0, 15.8), (19.0, 13.5), (21.8, 14.2), (16.5, 19.5), (10.0, 21.2), (3.5, 20.8)]));
    };
    "telehealth", CareSettings, "telehealth telemedicine remote consultation virtual care screen", |p| {
        p.body(rr(2.0, 3.0, 22.0, 17.0, 2.0)).cut(cross(12.0, 10.0, 4.0, 1.4));
        p.width(1.8).line(&[(12.0, 17.0), (12.0, 20.5)]).line(&[(7.5, 21.0), (16.5, 21.0)]);
    };
    "home care", CareSettings, "home care house community at home", |p| {
        house(p);
        p.cut(heart(12.0, 14.5, 3.6));
    };
    "emergency", CareSettings, "emergency siren alarm urgent er a&e", |p| {
        let mut dome = arc_pts(12.0, 12.0, 6.0, 6.0, 180.0, 360.0);
        dome.extend([[18.0, 17.0], [6.0, 17.0]]);
        p.body(dome).body(rr(4.0, 18.0, 20.0, 21.5, 1.0));
        p.width(1.6).line(&[(12.0, 1.5), (12.0, 3.5)]).line(&[(3.0, 5.0), (4.5, 6.5)]).line(&[(21.0, 5.0), (19.5, 6.5)]).line(&[(1.5, 12.0), (3.5, 12.0)]).line(&[(20.5, 12.0), (22.5, 12.0)]);
    };
    "medical bag", CareSettings, "medical bag doctor kit house call", |p| {
        p.body(rr(2.5, 7.0, 21.5, 21.0, 2.5)).cut(cross(12.0, 14.0, 3.8, 1.3));
        p.width(1.8).line(&[(8.5, 7.0), (8.5, 4.0), (15.5, 4.0), (15.5, 7.0)]);
    };
    "hospital sign", CareSettings, "hospital sign h directions healthcare", |p| {
        p.body(rr(3.0, 3.0, 21.0, 21.0, 3.0)).cut(pts(&[(8.0, 7.0), (10.5, 7.0), (10.5, 10.8), (13.5, 10.8), (13.5, 7.0), (16.0, 7.0), (16.0, 17.0), (13.5, 17.0), (13.5, 13.2), (10.5, 13.2), (10.5, 17.0), (8.0, 17.0)]));
    };
    "patient profile", CareSettings, "patient profile id card record demographics", |p| {
        p.body(rr(2.0, 5.0, 22.0, 19.0, 2.0)).cut(circ(8.0, 10.0, 2.2));
        let mut sh = arc_pts(8.0, 16.6, 3.8, 3.0, 180.0, 360.0);
        sh.push([11.8, 17.0]);
        sh.push([4.2, 17.0]);
        p.cut(sh);
        p.width(1.4).cut_line(&[(14.0, 9.5), (19.0, 9.5)]).cut_line(&[(14.0, 13.0), (19.0, 13.0)]);
    };
    "baby", CareSettings, "baby infant paediatrics newborn neonatal child", |p| {
        p.body(circ(12.0, 13.0, 8.5)).cut(circ(9.0, 12.0, 1.2)).cut(circ(15.0, 12.0, 1.2));
        p.width(1.4).cut_line(&curve(&[(9.0, 16.0), (12.0, 17.8), (15.0, 16.0)]));
        p.width(1.6).wave(&[(12.0, 4.6), (13.5, 2.5), (11.5, 1.8)]);
    };
    "x-ray", CareSettings, "x-ray radiology imaging chest scan", |p| {
        p.body(rr(3.0, 2.0, 21.0, 22.0, 2.0));
        p.width(1.5).cut_line(&[(12.0, 5.0), (12.0, 19.0)]);
        p.width(1.3);
        for y in [7.5f32, 11.0, 14.5] {
            p.cut_line(&curve(&[(10.5, y), (8.0, y + 0.8), (6.5, y + 2.5)])).cut_line(&curve(&[(13.5, y), (16.0, y + 0.8), (17.5, y + 2.5)]));
        }
    };
    "mri scanner", CareSettings, "mri ct scanner imaging radiology scan", |p| {
        p.body_rings(vec![circ(12.0, 10.0, 8.5), circ(12.0, 10.0, 4.5)]);
        p.solid(rr(2.0, 17.0, 22.0, 19.0, 0.6)).width(1.6).line(&[(5.0, 19.0), (5.0, 22.0)]).line(&[(19.0, 19.0), (19.0, 22.0)]);
    };
    "appointment", CareSettings, "appointment booking calendar visit consultation", |p| {
        calendar(p);
        p.cut(cross(12.0, 15.5, 3.6, 1.3));
    };
    "nurse station", CareSettings, "nurse station reception desk ward", |p| {
        p.body(circ(12.0, 5.0, 2.8));
        p.body(pts(&[(2.0, 13.0), (22.0, 13.0), (22.0, 21.5), (2.0, 21.5)])).cut(cross(12.0, 17.2, 2.6, 0.9));
        let mut sh = arc_pts(12.0, 13.0, 5.0, 4.0, 180.0, 360.0);
        sh.push([17.0, 12.0]);
        sh.push([7.0, 12.0]);
        p.body(sh);
    };
    "drop of blood test", CareSettings, "finger prick blood test point of care", |p| {
        p.body(drop(12.0, 14.5, 7.0)).cut(cross(12.0, 14.5, 3.4, 1.2));
    };
}

solos! { SOLOS, Line;
    "randomisation", ClinicalTrials, "randomisation randomization allocation arms split", |p| {
        p.width(2.0).l(2.5, 12.0, 8.5, 12.0).pl(&[(8.5, 12.0), (13.5, 6.0), (18.0, 6.0)]).head(21.5, 6.0, 0.0, 4.0).pl(&[(8.5, 12.0), (13.5, 18.0), (18.0, 18.0)]).head(21.5, 18.0, 0.0, 4.0);
        p.disc(8.5, 12.0, 2.2);
    };
    "study arms", ClinicalTrials, "arms treatment groups three arm study design", |p| {
        p.width(1.8).l(2.5, 12.0, 8.0, 12.0).pl(&[(8.0, 12.0), (13.0, 5.0), (18.0, 5.0)]).head(21.5, 5.0, 0.0, 3.6).l(8.0, 12.0, 18.0, 12.0).head(21.5, 12.0, 0.0, 3.6).pl(&[(8.0, 12.0), (13.0, 19.0), (18.0, 19.0)]).head(21.5, 19.0, 0.0, 3.6);
    };
    "study timeline", ClinicalTrials, "timeline study milestones schedule phases", |p| {
        p.width(1.8).l(2.0, 12.0, 22.0, 12.0);
        for x in [4.0f32, 10.0, 16.0] {
            p.disc(x, 12.0, 2.2);
        }
        p.head(22.5, 12.0, 0.0, 3.5).width(1.4).l(4.0, 5.0, 4.0, 9.0).l(10.0, 15.0, 10.0, 19.0).l(16.0, 5.0, 16.0, 9.0);
    };
    "crossover design", ClinicalTrials, "crossover design switch treatment periods", |p| {
        p.width(1.8).pl(&[(2.5, 6.0), (8.0, 6.0), (16.0, 18.0), (18.5, 18.0)]).head(22.0, 18.0, 0.0, 3.6).pl(&[(2.5, 18.0), (8.0, 18.0), (16.0, 6.0), (18.5, 6.0)]).head(22.0, 6.0, 0.0, 3.6);
    };
    "parallel design", ClinicalTrials, "parallel group design two arm study", |p| {
        p.width(1.8).l(2.5, 7.0, 18.5, 7.0).head(22.0, 7.0, 0.0, 3.6).l(2.5, 17.0, 18.5, 17.0).head(22.0, 17.0, 0.0, 3.6);
        p.disc(4.0, 7.0, 2.0).disc(4.0, 17.0, 2.0);
    };
    "crutches", CareSettings, "crutches injury mobility rehabilitation orthopaedic", |p| {
        p.width(1.6).l(5.0, 3.0, 9.5, 3.0).l(7.0, 3.0, 9.0, 21.5).l(6.0, 10.0, 8.5, 10.0);
        p.l(14.5, 3.0, 19.0, 3.0).l(17.0, 3.0, 15.0, 21.5).l(15.5, 10.0, 18.0, 10.0);
    };
}
