//! Anatomy and organs; diseases and conditions.

use super::super::{IconCategory, IconDef, IconStyle, P, arc_pts};
use super::{blob, circ, crescent, cross, curve, drop, duals, flip, heart, oval, pts, rot, rr, scale, solos, star};

pub(super) static TABLES: &[&[IconDef]] = &[DUALS, SOLOS];

/// A head in profile, facing right.
pub(super) fn head_ring() -> Vec<P> {
    blob(&[
        (7.0, 21.0),
        (7.2, 16.5),
        (5.0, 12.5),
        (5.5, 7.0),
        (9.5, 3.2),
        (15.0, 3.0),
        (18.5, 6.5),
        (19.0, 10.0),
        (20.8, 13.2),
        (18.8, 14.0),
        (18.8, 17.0),
        (16.0, 17.8),
        (15.2, 21.0),
    ])
}

/// A brain seen from the side.
pub(super) fn brain_ring() -> Vec<P> {
    blob(&[
        (3.5, 11.5),
        (4.5, 7.0),
        (8.5, 3.8),
        (13.5, 3.5),
        (18.0, 5.0),
        (20.8, 8.8),
        (20.5, 13.0),
        (17.5, 15.8),
        (13.5, 16.2),
        (12.5, 19.5),
        (10.2, 20.0),
        (9.8, 16.4),
        (5.8, 15.5),
    ])
}

/// A thermometer: a stem with a round end at the foot.
pub(super) fn thermo_ring(cx: f32) -> Vec<P> {
    let mut ring = arc_pts(cx, 4.5, 2.2, 2.2, 180.0, 360.0);
    ring.push([cx + 2.2, 14.2]);
    ring.extend(arc_pts(cx, 17.8, 4.2, 4.2, -58.0, 238.0));
    ring
}

/// A lung lobe on the left; mirror it for the right.
fn lobe() -> Vec<P> {
    blob(&[(10.2, 8.0), (10.5, 14.0), (10.0, 19.5), (7.0, 21.0), (3.5, 19.5), (2.8, 13.5), (5.0, 8.0), (8.2, 6.0)])
}

/// A kidney on the left; mirror it for the right.
fn kidney_ring() -> Vec<P> {
    blob(&[(7.5, 3.5), (10.5, 5.0), (10.2, 9.0), (8.8, 12.0), (10.2, 15.0), (10.0, 18.8), (6.8, 20.5), (3.6, 17.0), (3.0, 11.0), (4.2, 6.0)])
}

/// An eye: the lens shape between two arcs.
pub(super) fn eye_ring() -> Vec<P> {
    let mut r = arc_pts(12.0, 20.5, 12.5, 12.5, 222.0, 318.0);
    r.extend(arc_pts(12.0, 3.5, 12.5, 12.5, 42.0, 138.0));
    r
}

/// An ear facing left.
fn ear_ring() -> Vec<P> {
    blob(&[(6.5, 9.0), (8.5, 4.0), (13.0, 2.2), (17.5, 4.5), (18.5, 9.5), (16.0, 13.5), (14.5, 17.5), (11.5, 21.0), (8.0, 20.0)])
}

duals! { DUALS;
    // ---------------------------------------------------------------- anatomy
    "heart anatomy", Anatomy, "heart organ cardiac cardiology cardiovascular anatomical", |p| {
        p.body(blob(&[(12.0, 7.5), (15.5, 5.8), (19.0, 7.5), (20.0, 11.5), (18.0, 16.0), (13.0, 21.0), (9.0, 19.0), (5.0, 15.0), (4.2, 10.5), (7.0, 7.0)]));
        p.width(1.5).cut_line(&curve(&[(12.0, 9.5), (11.2, 14.0), (13.5, 18.5)]));
        p.width(2.6).line(&[(9.6, 7.5), (9.6, 2.5)]).line(&[(13.0, 6.8), (13.6, 3.5), (17.5, 2.8)]);
    };
    "brain anatomy", Anatomy, "brain neurology mind cns cerebrum nervous", |p| {
        p.body(brain_ring());
        p.width(1.4)
            .cut_line(&curve(&[(7.5, 7.5), (9.8, 9.5), (8.5, 12.0)]))
            .cut_line(&curve(&[(12.5, 6.2), (12.2, 9.8), (15.0, 11.5)]))
            .cut_line(&curve(&[(16.5, 7.5), (18.5, 10.5)]));
    };
    "lungs anatomy", Anatomy, "lungs respiratory pulmonary breathing chest copd asthma", |p| {
        p.body(lobe()).body(flip(lobe(), 12.0));
        p.width(2.0).line(&[(12.0, 2.0), (12.0, 9.5)]).width(1.6).line(&[(12.0, 9.0), (8.0, 12.0)]).line(&[(12.0, 9.0), (16.0, 12.0)]);
    };
    "liver", Anatomy, "liver hepatic hepatology organ", |p| {
        p.body(blob(&[(3.0, 9.0), (9.0, 6.0), (16.0, 5.5), (21.0, 7.0), (20.0, 10.5), (15.0, 15.0), (10.0, 18.0), (5.8, 17.0), (3.2, 13.0)]));
        p.width(1.4).cut_line(&curve(&[(13.5, 8.0), (12.6, 11.5), (11.0, 14.5)]));
    };
    "stomach", Anatomy, "stomach gastric digestion gastroenterology gi", |p| {
        p.body(blob(&[(9.0, 4.0), (11.5, 4.0), (11.5, 7.0), (16.5, 7.0), (20.0, 10.5), (19.0, 16.0), (14.0, 20.0), (8.0, 20.5), (5.0, 18.0), (7.5, 16.2), (11.0, 15.0), (12.8, 12.0), (9.5, 10.0), (8.4, 6.5)]));
        p.width(2.2).line(&[(10.2, 1.5), (10.2, 4.5)]);
    };
    "kidneys", Anatomy, "kidney renal nephrology urology organ", |p| {
        p.body(kidney_ring()).body(flip(kidney_ring(), 12.0));
        p.width(1.4).line(&[(9.6, 12.0), (11.0, 21.5)]).line(&[(14.4, 12.0), (13.0, 21.5)]);
    };
    "intestines", Anatomy, "intestine bowel gut colon digestion gastroenterology", |p| {
        p.body(rr(3.0, 3.5, 21.0, 20.5, 5.0));
        p.width(1.6)
            .cut_line(&curve(&[(6.5, 8.5), (9.0, 7.0), (12.0, 8.5), (15.0, 7.0), (17.5, 8.5)]))
            .cut_line(&curve(&[(6.5, 12.0), (9.0, 13.5), (12.0, 12.0), (15.0, 13.5), (17.5, 12.0)]))
            .cut_line(&curve(&[(6.5, 15.8), (9.0, 17.2), (12.0, 15.8), (15.0, 17.2), (17.5, 15.8)]));
    };
    "bladder", Anatomy, "bladder urinary urology incontinence", |p| {
        p.body(blob(&[(5.0, 10.0), (12.0, 6.0), (19.0, 10.0), (18.0, 16.0), (12.0, 19.0), (6.0, 16.0)]));
        p.width(1.5).line(&[(7.0, 2.0), (8.0, 7.5)]).line(&[(17.0, 2.0), (16.0, 7.5)]).width(2.0).line(&[(12.0, 18.5), (12.0, 22.0)]);
    };
    "pancreas", Anatomy, "pancreas diabetes insulin endocrine organ", |p| {
        p.body(blob(&[(3.0, 14.0), (5.5, 10.5), (11.0, 10.5), (15.0, 8.0), (19.0, 6.5), (21.2, 8.8), (18.5, 11.5), (14.0, 13.5), (10.0, 16.0), (5.0, 17.0)]));
        p.width(1.2).cut_line(&curve(&[(6.0, 13.8), (11.0, 13.0), (15.5, 10.6), (18.5, 9.0)]));
    };
    "thyroid", Anatomy, "thyroid endocrine gland hormone neck", |p| {
        let lobe = blob(&[(11.0, 12.5), (9.0, 6.5), (6.8, 5.0), (4.8, 8.0), (5.2, 15.0), (7.8, 18.5), (10.8, 16.5)]);
        p.body(lobe.clone()).body(flip(lobe, 12.0)).body(rr(9.5, 12.0, 14.5, 15.5, 1.5));
    };
    "spine", Anatomy, "spine vertebrae back orthopaedic skeleton column", |p| {
        p.width(1.3);
        for k in 0..5 {
            let y = 2.0 + k as f32 * 4.1;
            p.body(pts(&[(8.0, y), (16.0, y), (16.0, y + 0.8), (18.5, y + 1.1), (18.5, y + 2.0), (16.0, y + 2.3), (16.0, y + 3.0), (8.0, y + 3.0), (8.0, y + 2.3), (5.5, y + 2.0), (5.5, y + 1.1), (8.0, y + 0.8)]));
        }
    };
    "skull", Anatomy, "skull skeleton head bone toxic", |p| {
        p.body(blob(&[(12.0, 2.5), (18.0, 4.5), (20.0, 10.0), (17.8, 14.8), (16.0, 15.5), (15.5, 20.5), (8.5, 20.5), (8.0, 15.5), (6.2, 14.8), (4.0, 10.0), (6.0, 4.5)]));
        p.cut(circ(8.8, 10.5, 2.3)).cut(circ(15.2, 10.5, 2.3)).cut(pts(&[(12.0, 13.2), (13.3, 15.6), (10.7, 15.6)]));
        p.width(1.0).cut_line(&[(10.6, 17.5), (10.6, 19.4)]).cut_line(&[(13.4, 17.5), (13.4, 19.4)]);
    };
    "ear", Anatomy, "ear hearing audiology ent", |p| {
        p.body(ear_ring());
        p.width(1.5).cut_line(&curve(&[(10.0, 9.5), (12.0, 6.5), (15.0, 8.0), (14.5, 11.0), (12.0, 12.0), (12.0, 15.0)]));
    };
    "lips", Anatomy, "mouth lips oral dental", |p| {
        p.body(blob(&[(2.0, 12.0), (7.0, 8.0), (12.0, 9.5), (17.0, 8.0), (22.0, 12.0), (17.0, 16.5), (12.0, 17.5), (7.0, 16.5)]));
        p.width(1.4).cut_line(&curve(&[(5.0, 12.2), (12.0, 13.0), (19.0, 12.2)]));
    };
    "muscle", Anatomy, "muscle fibre myology strength", |p| {
        p.body(rot(oval(12.0, 12.0, 10.0, 4.8), 12.0, 12.0, -35.0));
        p.width(1.2);
        for d in [-2.2f32, 0.0, 2.2] {
            let (s, c) = (-35f32).to_radians().sin_cos();
            let (nx, ny) = (-s * d, c * d);
            let len = 6.5 - d.abs() * 0.8;
            p.cut_line(&[(12.0 - c * len + nx, 12.0 - s * len + ny), (12.0 + c * len + nx, 12.0 + s * len + ny)]);
        }
    };
    "knee joint", Anatomy, "knee joint bone orthopaedic arthritis", |p| {
        p.body(blob(&[(9.0, 2.0), (15.0, 2.0), (15.0, 8.0), (16.5, 10.0), (12.0, 11.5), (7.5, 10.0), (9.0, 8.0)]));
        p.body(blob(&[(7.8, 14.0), (12.0, 13.0), (16.2, 14.0), (15.0, 16.0), (15.0, 22.0), (9.0, 22.0), (9.0, 16.0)]));
        p.solid(oval(18.6, 12.2, 1.8, 2.2));
    };
    "uterus", Anatomy, "uterus womb reproductive gynaecology fertility women's health", |p| {
        p.body(blob(&[(12.0, 7.0), (16.0, 5.0), (19.0, 4.2), (20.5, 6.2), (18.5, 7.8), (16.0, 9.5), (15.0, 14.0), (13.6, 17.0), (13.6, 21.0), (10.4, 21.0), (10.4, 17.0), (9.0, 14.0), (8.0, 9.5), (5.5, 7.8), (3.5, 6.2), (5.0, 4.2), (8.0, 5.0)]));
        p.solid(circ(3.6, 10.2, 1.9)).solid(circ(20.4, 10.2, 1.9));
    };
    "artery", Anatomy, "artery blood vessel vascular circulation cross section", |p| {
        p.body_rings(vec![circ(12.0, 12.0, 9.5), circ(12.0, 12.0, 6.0)]);
        p.solid(rot(oval(10.0, 10.5, 2.0, 1.3), 10.0, 10.5, 30.0)).solid(rot(oval(14.0, 13.5, 2.0, 1.3), 14.0, 13.5, -20.0)).solid(oval(10.5, 14.5, 1.4, 1.0));
    };
    "neuron", Anatomy, "neuron nerve cell neurology synapse brain", |p| {
        p.body(blob(&[(8.0, 4.5), (10.2, 6.8), (13.0, 7.2), (11.2, 10.0), (11.8, 13.2), (8.5, 12.0), (5.2, 13.2), (5.5, 10.0), (3.2, 7.2), (6.0, 6.8)]));
        p.cut(circ(8.2, 9.4, 1.4));
        p.width(1.6).line(&[(11.0, 11.5), (18.5, 18.5)]).width(1.3).line(&[(18.5, 18.5), (21.5, 17.5)]).line(&[(18.5, 18.5), (20.0, 21.5)]).line(&[(18.5, 18.5), (17.0, 21.5)]);
        p.line(&[(8.0, 5.0), (8.0, 2.0)]).line(&[(3.6, 7.4), (1.8, 6.0)]).line(&[(12.6, 7.4), (15.0, 5.8)]);
    };
    "human body", Anatomy, "body figure person whole body systemic", |p| {
        p.body(circ(12.0, 3.8, 2.4));
        p.body(pts(&[(8.0, 7.2), (16.0, 7.2), (19.6, 14.0), (17.8, 14.9), (15.5, 10.8), (15.5, 22.0), (12.9, 22.0), (12.0, 15.5), (11.1, 22.0), (8.5, 22.0), (8.5, 10.8), (6.2, 14.9), (4.4, 14.0)]));
    };
    "head profile", Anatomy, "head face side profile neurology", |p| {
        p.body(head_ring());
    };
    "skin", Anatomy, "skin layers dermatology epidermis dermis", |p| {
        let mut ring: Vec<P> = curve(&[(2.0, 8.0), (7.0, 6.0), (12.0, 8.0), (17.0, 6.0), (22.0, 8.0)]).into_iter().map(|(x, y)| [x, y]).collect();
        ring.extend([[22.0, 21.0], [2.0, 21.0]]);
        p.body(ring);
        p.width(1.3).cut_line(&[(4.5, 12.5), (19.5, 12.5)]).cut_line(&[(4.5, 16.8), (19.5, 16.8)]);
    };
    "eye anatomy", Anatomy, "eye vision ophthalmology retina", |p| {
        p.body(eye_ring()).cut(circ(12.0, 12.0, 4.0));
        p.solid(circ(12.0, 12.0, 1.8));
    };
    "tooth anatomy", Anatomy, "tooth dental dentist oral molar", |p| {
        p.body(blob(&[(12.0, 5.0), (16.0, 3.0), (19.5, 5.0), (19.0, 10.0), (17.0, 15.0), (16.0, 21.0), (14.0, 21.0), (12.5, 15.0), (11.5, 15.0), (10.0, 21.0), (8.0, 21.0), (7.0, 15.0), (5.0, 10.0), (4.5, 5.0), (8.0, 3.0)]));
    };
    "foot", Anatomy, "foot podiatry diabetic foot step", |p| {
        p.body(blob(&[(8.0, 9.0), (12.5, 8.5), (15.0, 12.0), (15.5, 17.0), (13.0, 21.5), (9.5, 21.0), (8.5, 16.0), (7.0, 12.5)]));
        for (x, y, r) in [(7.5, 6.0, 1.6), (10.5, 4.6, 1.4), (13.2, 4.8, 1.25), (15.4, 6.0, 1.1), (17.0, 8.0, 1.0)] {
            p.body(circ(x, y, r));
        }
    };
    "hand", Anatomy, "hand palm touch rheumatology", |p| {
        p.width(1.3).body(pts(&[(6.0, 12.0), (6.0, 5.0), (8.0, 5.0), (8.0, 11.0), (9.0, 11.0), (9.0, 3.0), (11.0, 3.0), (11.0, 11.0), (12.0, 11.0), (12.0, 2.5), (14.0, 2.5), (14.0, 11.0), (15.0, 11.0), (15.0, 4.5), (17.0, 4.5), (17.0, 14.0), (19.5, 10.5), (21.0, 11.5), (17.0, 19.5), (13.5, 21.5), (9.5, 21.5), (6.5, 18.0)]));
    };
    "stomach and gut", Anatomy, "digestive system gastrointestinal tract gi gut", |p| {
        p.body(blob(&[(7.0, 3.0), (10.0, 3.5), (11.0, 6.0), (14.5, 7.5), (14.0, 10.5), (10.0, 11.0), (6.0, 9.5), (5.5, 5.5)]));
        p.width(1.8).wave(&[(14.0, 9.5), (18.5, 12.0), (17.0, 14.5), (8.0, 14.0), (6.0, 16.5), (8.0, 19.0), (17.0, 18.5), (19.0, 21.0)]);
    };
    // ---------------------------------------------------------------- conditions
    "fever", Conditions, "fever temperature thermometer pyrexia hot", |p| {
        p.body(thermo_ring(9.0));
        p.width(1.6).cut_line(&[(9.0, 6.0), (9.0, 15.5)]).cut(circ(9.0, 17.8, 2.2));
        p.width(1.5).wave(&[(16.0, 4.0), (17.5, 6.0), (16.0, 8.0), (17.5, 10.0)]).wave(&[(19.5, 7.0), (21.0, 9.0), (19.5, 11.0), (21.0, 13.0)]);
    };
    "cough", Conditions, "cough cold flu respiratory symptom sneeze", |p| {
        p.body(scale(head_ring(), 3.0, 12.0, 0.82));
        for (x, y, r) in [(19.0, 10.5, 1.0), (21.0, 13.0, 1.2), (18.8, 14.5, 0.9), (21.2, 16.8, 0.8)] {
            p.solid(circ(x, y, r));
        }
    };
    "headache", Conditions, "headache migraine pain head neurology", |p| {
        p.body(head_ring());
        p.width(1.6).cut_line(&[(9.0, 6.0), (12.5, 9.0), (10.0, 10.5), (13.5, 13.5)]);
    };
    "pain", Conditions, "pain ache burst acute symptom", |p| {
        p.body(star(12.0, 12.0, 10.5, 0.62, 9));
        p.width(2.0).cut_line(&[(12.0, 7.5), (12.0, 12.3)]).cut(circ(12.0, 15.6, 1.3));
    };
    "glucose meter", Conditions, "diabetes blood sugar glucose glucometer test", |p| {
        p.body(rr(5.0, 2.0, 19.0, 22.0, 3.0));
        p.cut(rr(7.8, 5.0, 16.2, 11.5, 1.0)).cut(circ(12.0, 16.5, 2.2));
    };
    "tumour", Conditions, "tumour tumor cancer oncology cell malignant", |p| {
        p.body(blob(&[(12.0, 2.5), (16.0, 4.0), (20.0, 3.5), (20.5, 8.0), (19.0, 12.0), (21.5, 16.0), (17.0, 20.0), (12.0, 19.5), (7.0, 21.0), (3.5, 17.0), (4.5, 12.0), (2.5, 8.0), (6.5, 4.0)]));
        p.cut(blob(&[(11.0, 9.0), (14.0, 8.5), (15.5, 11.5), (13.5, 14.5), (10.0, 14.0), (8.5, 11.5)]));
    };
    "mental health", Conditions, "mental health psychology psychiatry wellbeing mind depression anxiety", |p| {
        p.body(head_ring()).cut(heart(11.8, 10.2, 3.6));
    };
    "sleep", Conditions, "sleep insomnia night rest moon fatigue", |p| {
        p.body(crescent((10.5, 13.5), 8.5, (16.0, 9.0), 7.0));
        p.width(1.4).line(&[(15.5, 2.5), (19.0, 2.5), (15.5, 6.5), (19.0, 6.5)]).line(&[(19.5, 8.5), (22.0, 8.5), (19.5, 11.5), (22.0, 11.5)]);
    };
    "pregnancy", Conditions, "pregnancy pregnant maternal obstetrics woman expecting", |p| {
        p.body(circ(10.5, 3.8, 2.4));
        p.body(blob(&[(9.0, 7.2), (12.5, 7.4), (13.5, 10.2), (17.6, 13.0), (16.8, 17.0), (13.2, 17.6), (13.5, 22.0), (9.0, 22.0), (8.8, 15.0), (7.8, 10.5)]));
    };
    "smoking", Conditions, "smoking cigarette tobacco nicotine lung risk", |p| {
        p.body(rr(2.0, 14.0, 22.0, 18.0, 0.8)).cut(rr(16.8, 15.2, 17.8, 16.8, 0.2));
        p.width(1.4).wave(&[(19.0, 11.5), (18.0, 9.0), (20.0, 6.5), (19.0, 3.5)]).wave(&[(15.5, 11.5), (14.8, 9.5), (16.2, 7.5)]);
    };
    "stroke", Conditions, "stroke brain cerebrovascular neurology seizure epilepsy", |p| {
        p.body(brain_ring());
        p.width(1.7).cut_line(&[(13.5, 5.5), (10.5, 9.0), (14.0, 10.0), (11.0, 13.5)]);
    };
    "heart rhythm", Conditions, "heart attack arrhythmia cardiac cardiovascular ecg pulse", |p| {
        p.body(heart(12.0, 11.5, 10.0));
        p.width(1.5).cut_line(&[(5.5, 10.0), (8.5, 10.0), (10.0, 7.0), (12.0, 13.5), (14.0, 8.5), (15.2, 10.0), (18.5, 10.0)]);
    };
    "vision loss", Conditions, "blind vision loss eye disease ophthalmology", |p| {
        p.body(eye_ring()).cut(circ(12.0, 12.0, 3.6));
        p.width(2.0).slash(&[(4.0, 20.0), (20.0, 4.0)]);
    };
    "hearing loss", Conditions, "deaf hearing loss ear audiology", |p| {
        p.body(ear_ring());
        p.width(1.5).cut_line(&curve(&[(10.0, 9.5), (12.0, 6.5), (15.0, 8.0), (14.5, 11.0), (12.0, 12.0), (12.0, 15.0)]));
        p.width(2.0).slash(&[(3.0, 21.0), (21.0, 3.0)]);
    };
    "inflammation", Conditions, "inflammation flame burn swelling fire", |p| {
        p.body(blob(&[(12.0, 2.0), (16.0, 7.0), (18.5, 12.0), (17.0, 17.5), (12.0, 21.5), (7.0, 17.5), (5.8, 12.0), (8.5, 8.5), (10.0, 11.0), (10.8, 6.0)]));
        p.cut(blob(&[(12.0, 11.5), (14.5, 15.0), (12.0, 19.0), (9.5, 15.5)]));
    };
    "immunity", Conditions, "immunity immune system protection shield defence", |p| {
        p.body(pts(&[(12.0, 2.0), (16.5, 3.8), (20.0, 4.8), (19.8, 10.5), (17.5, 16.0), (12.0, 21.5), (6.5, 16.0), (4.2, 10.5), (4.0, 4.8), (7.5, 3.8)]));
        p.cut(cross(12.0, 11.0, 4.5, 1.5));
    };
    "dehydration", Conditions, "dehydration water loss drop fluid", |p| {
        p.body(drop(12.0, 14.5, 7.0)).cut(rr(8.0, 13.5, 16.0, 15.8, 1.0));
    };
    "low energy", Conditions, "fatigue tired exhaustion battery low energy", |p| {
        p.body(rr(2.0, 7.0, 19.0, 17.0, 2.0)).cut(rr(4.6, 9.6, 8.2, 14.4, 0.6));
        p.solid(rr(19.6, 10.0, 22.0, 14.0, 0.8));
    };
    "allergy", Conditions, "allergy pollen hay fever allergen", |p| {
        p.body(star(12.0, 12.0, 10.0, 0.74, 14));
        p.cut(circ(9.5, 10.0, 1.6)).cut(circ(14.2, 9.6, 1.3)).cut(circ(11.8, 14.6, 1.8));
    };
    "fungus", Conditions, "fungus fungal infection mushroom mycology", |p| {
        let mut cap = arc_pts(12.0, 12.0, 9.5, 8.5, 180.0, 360.0);
        cap.push([2.5, 12.0]);
        p.body(cap).cut(circ(8.5, 7.5, 1.3)).cut(circ(14.5, 6.2, 1.1)).cut(circ(16.5, 9.6, 1.2));
        p.body(rr(9.4, 13.5, 14.6, 21.5, 1.5));
    };
    "blood pressure", Conditions, "blood pressure hypertension sphygmomanometer gauge", |p| {
        p.body(circ(10.0, 11.0, 8.0));
        p.width(1.6).cut_line(&[(10.0, 11.0), (13.6, 7.4)]).cut(circ(10.0, 11.0, 1.4));
        p.width(1.4).wave(&[(15.5, 16.5), (18.0, 18.5), (19.0, 21.0)]).solid(oval(20.5, 21.0, 2.0, 1.6));
    };
    "weight scale", Conditions, "weight scale obesity bmi body mass", |p| {
        p.body(rr(3.0, 3.5, 21.0, 21.0, 4.0)).cut(super::sector(12.0, 12.0, 5.6, 180.0, 360.0));
        p.width(1.4).line(&[(12.0, 12.0), (14.6, 8.4)]);
    };
    "rash", Conditions, "rash skin dermatitis eczema dermatology spots", |p| {
        p.body(rr(3.0, 3.0, 21.0, 21.0, 3.0));
        for (x, y, r) in [(7.5, 8.0, 1.5), (13.0, 7.0, 1.1), (17.0, 10.5, 1.6), (9.5, 13.5, 1.2), (14.5, 15.5, 1.5), (7.0, 17.5, 1.0)] {
            p.cut(circ(x, y, r));
        }
    };
    "joint pain", Conditions, "arthritis joint pain rheumatology knee", |p| {
        p.body(blob(&[(9.0, 2.0), (15.0, 2.0), (15.0, 8.0), (16.5, 10.0), (12.0, 11.0), (7.5, 10.0), (9.0, 8.0)]));
        p.body(blob(&[(7.8, 14.0), (12.0, 13.0), (16.2, 14.0), (15.0, 16.0), (15.0, 22.0), (9.0, 22.0), (9.0, 16.0)]));
        p.width(1.4).line(&[(18.0, 12.0), (21.5, 12.0)]).line(&[(17.5, 9.0), (20.5, 7.0)]).line(&[(17.5, 15.0), (20.5, 17.0)]);
        p.line(&[(6.0, 12.0), (2.5, 12.0)]).line(&[(6.5, 9.0), (3.5, 7.0)]).line(&[(6.5, 15.0), (3.5, 17.0)]);
    };
    "obesity", Conditions, "obesity overweight metabolic body weight", |p| {
        p.body(circ(12.0, 4.0, 2.6));
        p.body(blob(&[(8.5, 8.0), (15.5, 8.0), (19.0, 13.5), (17.5, 18.0), (15.0, 18.5), (15.0, 22.0), (9.0, 22.0), (9.0, 18.5), (6.5, 18.0), (5.0, 13.5)]));
    };
    "elderly", Conditions, "elderly older adult geriatric ageing senior cane", |p| {
        p.body(circ(10.0, 3.8, 2.4));
        p.body(pts(&[(8.0, 7.5), (12.0, 7.5), (13.5, 12.5), (12.0, 14.0), (13.5, 22.0), (11.0, 22.0), (9.8, 16.0), (8.6, 22.0), (6.2, 22.0), (7.2, 14.0), (6.8, 10.5)]));
        p.width(1.4).line(&[(13.5, 11.0), (16.5, 12.5), (17.0, 22.0)]);
    };
    "breathing difficulty", Conditions, "asthma copd breathlessness dyspnoea lungs wind", |p| {
        p.body(lobe()).body(flip(lobe(), 12.0));
        p.width(1.3).cut_line(&curve(&[(9.0, 11.0), (6.5, 13.0), (5.0, 17.0)])).width(2.0).line(&[(12.0, 2.0), (12.0, 9.5)]);
    };
}

solos! { SOLOS, Line;
    "awareness ribbon", Conditions, "ribbon awareness cancer oncology support campaign", |p| {
        p.width(3.0).line(&curve(&[(8.5, 21.5), (12.0, 14.0), (15.0, 7.5), (12.0, 3.2)])).line(&curve(&[(12.0, 3.2), (9.0, 7.5), (12.0, 14.0), (15.5, 21.5)]));
    };
    "female symbol", Anatomy, "female woman sex gender venus", |p| {
        p.width(2.2).o(12.0, 8.5, 5.5).l(12.0, 14.0, 12.0, 22.0).l(8.5, 18.5, 15.5, 18.5);
    };
    "male symbol", Anatomy, "male man sex gender mars", |p| {
        p.width(2.2).o(10.0, 14.0, 6.0).l(14.3, 9.7, 20.5, 3.5).l(14.5, 3.5, 20.5, 3.5).l(20.5, 3.5, 20.5, 9.5);
    };
    "broken bone", Conditions, "fracture broken bone orthopaedic injury trauma", |p| {
        p.disc(4.5, 6.8, 2.4).disc(6.8, 4.5, 2.4).width(3.5).l(6.0, 6.0, 10.0, 10.0);
        p.disc(17.2, 19.5, 2.4).disc(19.5, 17.2, 2.4).width(3.5).l(14.0, 14.0, 18.0, 18.0);
    };
}
