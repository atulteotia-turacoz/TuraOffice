//! Cells and molecules; laboratory and research.

use super::super::{IconCategory, IconDef, IconStyle, P, arc_pts};
use super::{band_arc, blob, circ, curve, drop, duals, ngon, oval, pts, rot, rr, solos, stroke};

pub(super) static TABLES: &[&[IconDef]] = &[DUALS, SOLOS];

/// A pipette standing upright, turned `deg` degrees about the centre.
fn pipette(deg: f32) -> Vec<P> {
    let mut ring = arc_pts(12.0, 4.0, 2.4, 2.4, 180.0, 360.0);
    ring.extend([[14.4, 7.5], [13.0, 8.2], [13.0, 18.0], [12.0, 22.0], [11.0, 18.0], [11.0, 8.2], [9.6, 7.5]]);
    rot(ring, 12.0, 12.0, deg)
}

/// A round-bottomed flask.
fn round_flask() -> Vec<P> {
    let mut ring = vec![[9.8, 2.0], [14.2, 2.0], [14.2, 8.8]];
    ring.extend(arc_pts(12.0, 15.0, 7.0, 7.0, -71.0, 251.0));
    ring.push([9.8, 8.8]);
    ring
}

/// A conical flask.
fn conical_flask() -> Vec<P> {
    pts(&[
        (9.0, 2.0),
        (15.0, 2.0),
        (15.0, 3.8),
        (14.2, 3.8),
        (14.2, 9.0),
        (20.5, 19.5),
        (19.5, 21.5),
        (4.5, 21.5),
        (3.5, 19.5),
        (9.8, 9.0),
        (9.8, 3.8),
        (9.0, 3.8),
    ])
}

duals! { DUALS;
    // ---------------------------------------------------------------- cells and molecules
    "cell", Cells, "cell biology cytology nucleus organelle", |p| {
        p.body(circ(12.0, 12.0, 9.5)).cut(circ(10.5, 11.0, 3.4)).cut(rot(oval(16.0, 7.5, 1.8, 1.0), 16.0, 7.5, 30.0)).cut(rot(oval(15.5, 16.0, 2.2, 1.2), 15.5, 16.0, -20.0)).cut(circ(7.0, 16.5, 1.2));
    };
    "red blood cell", Cells, "red blood cell erythrocyte haematology anaemia", |p| {
        p.body(oval(12.0, 12.0, 9.8, 7.2)).cut(oval(12.0, 12.0, 4.4, 2.6));
    };
    "blood cells", Cells, "blood cells erythrocytes haematology", |p| {
        p.body(oval(8.0, 8.5, 6.2, 4.6)).cut(oval(8.0, 8.5, 2.6, 1.5));
        p.body(oval(16.0, 16.0, 6.2, 4.6)).cut(oval(16.0, 16.0, 2.6, 1.5));
    };
    "white blood cell", Cells, "white blood cell leukocyte lymphocyte immune", |p| {
        p.body(blob(&[(12.0, 2.5), (15.5, 3.8), (19.5, 4.5), (20.5, 9.0), (21.5, 13.0), (19.0, 17.5), (15.5, 21.0), (11.0, 20.5), (6.5, 21.0), (3.5, 16.5), (2.8, 12.0), (4.0, 7.0), (7.5, 4.0)]));
        p.cut(blob(&[(8.0, 9.0), (11.0, 7.5), (13.0, 10.0), (16.0, 9.0), (17.0, 12.5), (14.5, 15.5), (11.5, 14.0), (8.5, 15.0), (6.8, 12.0)]));
    };
    "platelets", Cells, "platelets thrombocytes clotting coagulation", |p| {
        p.body(blob(&[(4.0, 7.0), (8.0, 4.5), (11.0, 6.5), (9.0, 10.0), (5.0, 10.5)]));
        p.body(blob(&[(14.0, 5.0), (19.5, 4.5), (20.5, 8.5), (16.0, 9.5)]));
        p.body(blob(&[(7.0, 15.0), (12.0, 13.5), (16.5, 16.0), (13.0, 20.0), (8.0, 19.5)]));
    };
    "cell division", Cells, "cell division mitosis proliferation growth stem cell", |p| {
        p.body(circ(7.2, 12.0, 5.6)).cut(circ(7.2, 12.0, 2.0));
        p.body(circ(16.8, 12.0, 5.6)).cut(circ(16.8, 12.0, 2.0));
    };
    "bacteriophage", Cells, "phage virus bacteriophage microbiology", |p| {
        p.body(ngon(12.0, 7.0, 5.2, 6, 0.0)).cut(ngon(12.0, 7.0, 2.2, 6, 0.0));
        p.width(1.8).line(&[(12.0, 12.0), (12.0, 18.0)]).width(1.4).line(&[(12.0, 18.0), (7.0, 21.5)]).line(&[(12.0, 18.0), (17.0, 21.5)]).line(&[(12.0, 18.0), (12.0, 22.0)]);
    };
    "chromosome", Cells, "chromosome gene genetics karyotype dna", |p| {
        p.body(blob(&[(7.5, 2.5), (10.3, 2.8), (12.0, 9.8), (13.7, 2.8), (16.5, 2.5), (14.2, 11.0), (14.2, 13.0), (16.5, 21.5), (13.7, 21.2), (12.0, 14.2), (10.3, 21.2), (7.5, 21.5), (9.8, 13.0), (9.8, 11.0)]));
    };
    "mitochondrion", Cells, "mitochondria mitochondrion energy metabolism organelle", |p| {
        p.body(rot(oval(12.0, 12.0, 10.0, 6.0), 12.0, 12.0, -30.0));
        let wave: Vec<(f32, f32)> = curve(&[(5.0, 13.0), (7.0, 10.0), (9.0, 14.5), (11.5, 9.5), (13.5, 14.0), (15.5, 9.0), (17.5, 12.5), (19.0, 10.0)]);
        let tilted: Vec<(f32, f32)> = rot(wave.iter().map(|&(x, y)| [x, y]).collect(), 12.0, 12.0, -30.0).into_iter().map(|[x, y]| (x, y)).collect();
        p.width(1.3).cut_line(&tilted);
    };
    "coronavirus", Cells, "coronavirus virus covid sars spike pathogen", |p| {
        p.body(circ(12.0, 12.0, 6.2)).cut(circ(10.0, 10.5, 1.3)).cut(circ(14.2, 11.0, 1.1)).cut(circ(11.5, 14.6, 1.2));
        for k in 0..10 {
            let a = (k as f32 * 36.0).to_radians();
            let (c, s) = (a.cos(), a.sin());
            p.width(1.5).line(&[(12.0 + 6.0 * c, 12.0 + 6.0 * s), (12.0 + 8.6 * c, 12.0 + 8.6 * s)]).solid(circ(12.0 + 9.5 * c, 12.0 + 9.5 * s, 1.4));
        }
    };
    "cocci", Cells, "bacteria cocci staphylococcus cluster microbiology", |p| {
        for (x, y) in [(7.0, 8.0), (13.0, 6.5), (17.5, 11.0), (10.5, 13.0), (6.5, 17.5), (15.0, 17.0)] {
            p.body(circ(x, y, 3.2));
        }
    };
    "immune cell", Cells, "immune cell t cell lymphocyte immunology", |p| {
        p.body(circ(12.0, 12.0, 7.0)).cut(circ(12.0, 12.0, 3.0));
        for k in 0..8 {
            let a = (k as f32 * 45.0 + 22.5).to_radians();
            p.solid(circ(12.0 + 9.2 * a.cos(), 12.0 + 9.2 * a.sin(), 1.5));
        }
    };
    "plasmid", Cells, "plasmid dna ring vector gene therapy", |p| {
        p.body_rings(vec![circ(12.0, 12.0, 9.0), circ(12.0, 12.0, 6.0)]);
        p.solid(band_arc(12.0, 12.0, 5.0, 10.0, -30.0, 10.0)).solid(band_arc(12.0, 12.0, 5.0, 10.0, 120.0, 150.0));
    };
    "enzyme", Cells, "enzyme substrate catalyst protein binding", |p| {
        p.body(super::sector(10.0, 12.0, 8.5, 35.0, 325.0)).solid(rot(rr(16.0, 9.5, 21.0, 14.5, 1.0), 18.5, 12.0, 45.0));
    };
    "lipid droplet", Cells, "lipid fat cholesterol droplet metabolism", |p| {
        p.body(circ(9.0, 10.0, 6.5)).cut(circ(7.5, 8.5, 1.6));
        p.body(circ(17.5, 16.5, 4.2)).cut(circ(16.6, 15.6, 1.0));
    };
    // ---------------------------------------------------------------- laboratory
    "beaker", Laboratory, "beaker lab laboratory chemistry glass measure", |p| {
        p.body(pts(&[(4.5, 3.0), (19.5, 3.0), (18.0, 5.0), (18.0, 21.0), (6.0, 21.0), (6.0, 5.0)]));
        p.width(1.4).cut_line(&[(9.0, 9.0), (12.0, 9.0)]).cut_line(&[(9.0, 13.0), (12.0, 13.0)]).cut_line(&[(9.0, 17.0), (12.0, 17.0)]);
    };
    "round flask", Laboratory, "flask chemistry lab round bottom experiment", |p| {
        p.body(round_flask()).cut(arc_pts(12.0, 15.0, 5.0, 5.0, 15.0, 165.0));
    };
    "experiment", Laboratory, "experiment chemistry reaction conical flask bubbles research", |p| {
        p.body(conical_flask()).cut(pts(&[(7.2, 15.0), (16.8, 15.0), (18.5, 19.0), (5.5, 19.0)]));
        p.solid(circ(12.0, 11.5, 0.9)).solid(circ(17.5, 3.5, 1.2)).solid(circ(20.0, 6.5, 0.9));
    };
    "pipette", Laboratory, "pipette lab liquid sample transfer", |p| {
        p.width(1.4).body(pipette(40.0));
    };
    "dropper", Laboratory, "dropper drops eye drops liquid dose", |p| {
        p.width(1.4).body(rot(pipette(0.0), 12.0, 12.0, 0.0).into_iter().map(|[x, y]| [x, y - 2.0]).collect());
        p.solid(drop(12.0, 21.5, 1.2));
    };
    "test tube rack", Laboratory, "test tubes rack samples lab laboratory", |p| {
        for x in [5.0f32, 10.5, 16.0] {
            let mut ring = vec![[x, 3.0], [x + 3.0, 3.0], [x + 3.0, 17.5]];
            ring.extend(arc_pts(x + 1.5, 17.5, 1.5, 1.5, 0.0, 180.0));
            p.width(1.4).body(ring);
        }
        p.solid(rr(2.0, 12.0, 22.0, 14.0, 0.5)).width(1.6).line(&[(3.0, 14.0), (3.0, 21.0)]).line(&[(21.0, 14.0), (21.0, 21.0)]);
    };
    "centrifuge", Laboratory, "centrifuge spin lab sample separation", |p| {
        p.body(circ(12.0, 12.0, 9.5)).cut(circ(12.0, 12.0, 1.8));
        for k in 0..6 {
            let a = (k as f32 * 60.0).to_radians();
            p.cut(circ(12.0 + 5.6 * a.cos(), 12.0 + 5.6 * a.sin(), 1.6));
        }
    };
    "blood sample", Laboratory, "blood sample tube vacutainer specimen draw", |p| {
        p.body(rr(8.5, 2.0, 15.5, 6.2, 1.0));
        let mut tube = vec![[9.5, 7.0], [14.5, 7.0], [14.5, 19.0]];
        tube.extend(arc_pts(12.0, 19.0, 2.5, 2.5, 0.0, 180.0));
        p.body(tube).cut(rr(11.0, 12.5, 13.0, 19.5, 1.0));
    };
    "research", Laboratory, "research search magnifier investigate discovery", |p| {
        p.body_rings(vec![circ(10.0, 10.0, 7.8), circ(10.0, 10.0, 5.0)]);
        p.body(stroke(&[(15.6, 15.6), (21.0, 21.0)], 3.4));
        p.width(1.2).line(&curve(&[(7.5, 7.0), (10.0, 9.0), (12.5, 13.0)])).line(&curve(&[(12.5, 7.0), (10.0, 11.0), (7.5, 13.0)]));
    };
    "well plate", Laboratory, "well plate assay microplate screening elisa", |p| {
        p.body(rr(2.0, 5.0, 22.0, 19.0, 2.0));
        for r in 0..3 {
            for c in 0..5 {
                p.cut(circ(5.5 + c as f32 * 3.25, 8.5 + r as f32 * 3.5, 1.15));
            }
        }
    };
    "gel electrophoresis", Laboratory, "gel electrophoresis western blot bands protein", |p| {
        p.body(rr(3.0, 2.0, 21.0, 22.0, 1.5));
        p.width(1.4);
        for (c, ys) in [(0, [5.0f32, 9.0, 15.0]), (1, [6.5, 12.0, 18.0]), (2, [5.0, 10.5, 16.5]), (3, [7.5, 13.5, 19.0])] {
            let x = 6.0 + c as f32 * 4.0;
            for y in ys {
                p.cut_line(&[(x, y), (x + 2.0, y)]);
            }
        }
    };
    "lab freezer", Laboratory, "freezer cold storage sample biobank refrigerator", |p| {
        p.body(rr(5.0, 2.0, 19.0, 22.0, 2.0));
        p.width(1.3).cut_line(&[(7.0, 9.0), (17.0, 9.0)]).cut_line(&[(8.0, 4.5), (8.0, 7.0)]).cut_line(&[(8.0, 11.5), (8.0, 15.0)]);
    };
    "reagent bottle", Laboratory, "reagent bottle chemical solution lab", |p| {
        p.body(rr(9.5, 2.0, 14.5, 5.0, 0.8));
        p.body(pts(&[(10.0, 5.5), (14.0, 5.5), (14.0, 7.0), (18.0, 10.0), (18.0, 22.0), (6.0, 22.0), (6.0, 10.0), (10.0, 7.0)]));
        p.cut(rr(8.0, 13.0, 16.0, 18.5, 0.8));
    };
    "radiation", Laboratory, "radiation radioactive nuclear radiology hazard", |p| {
        for a in [-120.0f32, 0.0, 120.0] {
            p.body(band_arc(12.0, 12.0, 3.6, 10.0, a - 30.0 - 90.0 + 60.0, a + 30.0 - 90.0 + 60.0));
        }
        p.solid(circ(12.0, 12.0, 2.2));
    };
    "microscope slide", Laboratory, "microscope slide specimen histology pathology sample", |p| {
        p.body(rot(rr(2.0, 8.0, 22.0, 16.0, 1.0), 12.0, 12.0, -20.0)).cut(rot(oval(14.0, 12.0, 3.0, 2.0), 12.0, 12.0, -20.0));
    };
}

solos! { SOLOS, Line;
    "antibody", Cells, "antibody immunoglobulin monoclonal mab biologic immune", |p| {
        p.width(2.2).l(12.0, 12.0, 12.0, 21.5).l(12.0, 12.0, 6.0, 4.0).l(12.0, 12.0, 18.0, 4.0);
        p.width(1.6).l(9.0, 13.2, 4.0, 6.5).l(15.0, 13.2, 20.0, 6.5);
    };
    "protein", Cells, "protein folding peptide structure biologic", |p| {
        p.width(1.8);
        let c = curve(&[(3.0, 18.0), (5.0, 8.0), (8.0, 5.0), (10.0, 10.0), (7.0, 13.0), (10.5, 16.0), (14.0, 12.0), (13.0, 6.0), (17.0, 4.0), (20.0, 8.0), (17.0, 12.0), (19.5, 17.0), (21.0, 20.0)]);
        p.pl(&c);
    };
    "receptor", Cells, "receptor ligand binding membrane signalling target", |p| {
        p.width(2.0).l(2.0, 18.0, 22.0, 18.0).width(1.4).l(2.0, 21.0, 22.0, 21.0);
        p.width(2.0).l(12.0, 18.0, 12.0, 11.0).pl(&[(8.5, 6.0), (8.5, 10.0), (15.5, 10.0), (15.5, 6.0)]);
        p.disc(12.0, 5.0, 2.2);
    };
    "benzene ring", Cells, "benzene ring chemistry molecule aromatic compound", |p| {
        let h: Vec<(f32, f32)> = ngon(12.0, 12.0, 9.0, 6, 0.0).into_iter().map(|[x, y]| (x, y)).collect();
        p.width(1.8).pg(&h).o(12.0, 12.0, 4.8);
    };
    "peptide chain", Cells, "peptide amino acids chain protein sequence", |p| {
        p.width(1.4).pl(&[(4.0, 16.0), (8.0, 9.0), (12.0, 15.0), (16.0, 8.0), (20.0, 14.0)]);
        for (x, y) in [(4.0, 16.0), (8.0, 9.0), (12.0, 15.0), (16.0, 8.0), (20.0, 14.0)] {
            p.disc(x, y, 2.4);
        }
    };
    "dna helix", Cells, "dna helix genetics genome genomics gene", |p| {
        p.width(1.8);
        let a: Vec<(f32, f32)> = (0..=24).map(|i| (12.0 + 6.0 * (i as f32 * 0.52).sin(), 2.0 + i as f32 * (20.0 / 24.0))).collect();
        let b: Vec<(f32, f32)> = (0..=24).map(|i| (12.0 - 6.0 * (i as f32 * 0.52).sin(), 2.0 + i as f32 * (20.0 / 24.0))).collect();
        p.pl(&a).pl(&b).width(1.2);
        for i in [2, 4, 8, 10, 14, 16, 20, 22] {
            let x = 6.0 * (i as f32 * 0.52).sin();
            let y = 2.0 + i as f32 * (20.0 / 24.0);
            p.l(12.0 - x, y, 12.0 + x, y);
        }
    };
    "rna strand", Cells, "rna mrna strand nucleotide vaccine", |p| {
        p.width(1.8);
        let a: Vec<(f32, f32)> = (0..=20).map(|i| (2.0 + i as f32, 9.0 + 3.0 * (i as f32 * 0.6).sin())).collect();
        p.pl(&a).width(1.3);
        for i in (1..20).step_by(3) {
            let (x, y) = (2.0 + i as f32, 9.0 + 3.0 * (i as f32 * 0.6).sin());
            p.l(x, y, x, y + 7.0);
        }
    };
}
