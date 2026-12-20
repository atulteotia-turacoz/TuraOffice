//! Text effects and placement the Format Shape pane sets: reflection, soft edges, a dashed
//! outline, Do not rotate text, Keep text flat, the text's own 3-D; and the shape 3-D settings
//! lighting angle, perspective and colour transforms on depth colours.

use super::{Fill, RenderOpts, render_slide};
use turappt_model::style::{ColorRef, Dash, Line, Reflection};
use turappt_model::text::RunProps;
use turappt_model::{Effects, Presentation, Shape, ShapeId, TextBody, Xfrm};

const BLACK: turappt_color::Rgba = turappt_color::Rgba::BLACK;

/// A slide holding one unfilled, unoutlined shape at `xfrm` with "HHHH" in black at 60 pt, its
/// first run's props and the shape changed by `edit`.
fn deck(xfrm: Xfrm, edit: impl FnOnce(&mut Shape)) -> Presentation {
    let mut p = Presentation::default();
    let mut t = TextBody::from_text("HHHH");
    t.paragraphs[0].runs[0].props =
        RunProps { size: Some(60.0), fill: Some(Fill::solid(ColorRef::rgb(BLACK))), ..t.paragraphs[0].runs[0].props.clone() };
    let mut sh = Shape { id: ShapeId(42), xfrm: Some(xfrm), fill: Some(Fill::None), line: Some(Line::none()), text: Some(t), ..Default::default() };
    edit(&mut sh);
    std::sync::Arc::make_mut(&mut p.slides[0]).shapes.push(sh);
    p
}

fn props(sh: &mut Shape) -> &mut RunProps {
    &mut sh.text.as_mut().expect("text").paragraphs[0].runs[0].props
}

fn render(p: &Presentation) -> crate::Image {
    render_slide(p, 0, &RenderOpts { scale: 1.0, ..Default::default() })
}

/// Pixels darker than mid grey (the text) and their bounding box.
fn ink(img: &crate::Image, keep: impl Fn(u32, u32) -> bool) -> (usize, Option<(u32, u32, u32, u32)>) {
    let mut n = 0;
    let mut bb: Option<(u32, u32, u32, u32)> = None;
    for y in 0..img.height {
        for x in 0..img.width {
            let px = img.pixel(x, y);
            if keep(x, y) && px[3] > 0 && u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2]) < 3 * 128 {
                n += 1;
                bb = Some(bb.map_or((x, y, x, y), |(a, b, c, d)| (a.min(x), b.min(y), c.max(x), d.max(y))));
            }
        }
    }
    (n, bb)
}

/// Pixels neither white nor black: blurred or faded edges.
fn soft(img: &crate::Image) -> usize {
    (0..img.height).flat_map(|y| (0..img.width).map(move |x| (x, y))).filter(|(x, y)| (40..215).contains(&img.pixel(*x, *y)[0])).count()
}

#[test]
fn a_text_reflection_mirrors_the_letters_below_them() {
    let at = Xfrm::new(40.0, 40.0, 400.0, 100.0);
    let plain = render(&deck(at, |_| {}));
    let (_, bb) = ink(&plain, |_, _| true);
    let bottom = bb.expect("text").3;
    let below = |x: u32, y: u32| y > bottom + 2 && x < 500;
    assert_eq!(ink(&plain, below).0, 0, "nothing below the text without a reflection");
    let reflected = render(&deck(at, |sh| {
        props(sh).reflection = Some(Reflection { start_alpha: 1.0, end_pos: 0.9, dist: 0.0, blur: 0.0, ..Default::default() });
    }));
    let mirrored =
        (0..reflected.width).flat_map(|x| (bottom + 2..bottom + 40).map(move |y| (x, y))).filter(|(x, y)| reflected.pixel(*x, *y)[0] < 200).count();
    assert!(mirrored > 200, "the letters show mirrored below: {mirrored} pixels");
}

#[test]
fn soft_edges_on_text_soften_the_letters() {
    let at = Xfrm::new(40.0, 40.0, 400.0, 100.0);
    let crisp = soft(&render(&deck(at, |_| {})));
    let softened = soft(&render(&deck(at, |sh| props(sh).soft_edge = Some(6.0))));
    assert!(softened > crisp * 2, "soft edges: {softened} grey pixels against {crisp}");
}

#[test]
fn a_dashed_text_outline_leaves_gaps() {
    let at = Xfrm::new(40.0, 40.0, 400.0, 100.0);
    let outline = |dash: Option<Dash>| {
        render(&deck(at, |sh| {
            let p = props(sh);
            p.fill = Some(Fill::None);
            p.outline = Some(Line { dash, ..Line::solid(ColorRef::rgb(BLACK), 3.0) });
        }))
    };
    let solid = ink(&outline(None), |_, _| true).0;
    let dashed = ink(&outline(Some(Dash::Preset { name: "dash".into() })), |_, _| true).0;
    assert!(solid > 0 && (dashed as f64) < solid as f64 * 0.85, "dashed {dashed} against solid {solid}");
}

#[test]
fn do_not_rotate_text_keeps_the_letters_upright_in_a_turned_shape() {
    let at = Xfrm { rot: 90.0, ..Xfrm::new(100.0, 100.0, 400.0, 100.0) };
    let size = |upright: bool| {
        let (_, bb) = ink(
            &render(&deck(at, |sh| {
                sh.text.as_mut().expect("text").body.upright = upright.then_some(true);
            })),
            |_, _| true,
        );
        let (x0, y0, x1, y1) = bb.expect("text");
        (x1 - x0, y1 - y0)
    };
    let (w, h) = size(false);
    assert!(h > w, "turned with the shape: {w} x {h}");
    let (w, h) = size(true);
    assert!(w > h, "upright: {w} x {h}");
}

const TURNED: &str = r#"<a:scene3d><a:camera prst="perspectiveLeft"/><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d/>"#;

#[test]
fn keep_text_flat_draws_the_text_as_on_a_flat_shape() {
    let at = Xfrm::new(40.0, 40.0, 400.0, 100.0);
    let flat_shape = render(&deck(at, |_| {}));
    let turned = |flat: bool| {
        render(&deck(at, |sh| {
            sh.effects = Some(Effects { raw3d: Some(TURNED.into()), ..Default::default() });
            if flat {
                sh.text.as_mut().expect("text").body.raw3d = Some("<a:flatTx/>".into());
            }
        }))
    };
    assert_ne!(turned(false).pixels, flat_shape.pixels, "the camera turns the text with the shape");
    assert_eq!(turned(true).pixels, flat_shape.pixels, "kept flat, the text isn't turned");
}

#[test]
fn text_with_its_own_3d_is_turned_and_given_depth() {
    let at = Xfrm::new(40.0, 40.0, 400.0, 100.0);
    let with = |raw: &str| {
        render(&deck(at, |sh| {
            sh.text.as_mut().expect("text").body.raw3d = Some(raw.into());
        }))
    };
    let flat = ink(&render(&deck(at, |_| {})), |_, _| true);
    let turned = ink(&with(r#"<a:scene3d><a:camera prst="isometricOffAxis2Left"/><a:lightRig rig="threePt" dir="t"/></a:scene3d>"#), |_, _| true);
    assert_ne!(turned.1, flat.1, "the text's camera turns it");
    let deep = with(
        r#"<a:scene3d><a:camera prst="isometricOffAxis2Left"/><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d extrusionH="254000"><a:extrusionClr><a:srgbClr val="C00000"/></a:extrusionClr></a:sp3d>"#,
    );
    let red = (0..deep.height)
        .flat_map(|y| (0..deep.width).map(move |x| (x, y)))
        .filter(|(x, y)| {
            let px = deep.pixel(*x, *y);
            px[0] > 80 && px[1] < 60 && px[2] < 60
        })
        .count();
    assert!(red > 100, "the depth shows in its colour: {red} pixels");
}

#[test]
fn the_lighting_angle_turns_the_lights_and_perspective_brings_the_camera_closer() {
    let lit =
        |rot: &str| crate::light::Lighting::from_raw(&format!(r#"<a:scene3d><a:lightRig rig="threePt" dir="t">{rot}</a:lightRig></a:scene3d>"#));
    let none = lit("");
    let half = lit(r#"<a:rot lat="0" lon="0" rev="10800000"/>"#);
    let (a, b) = (none.lights[0].0, half.lights[0].0);
    assert!((a[0] + b[0]).abs() < 1e-9 && (a[1] + b[1]).abs() < 1e-9 && (a[2] - b[2]).abs() < 1e-9, "turned half way round: {a:?} {b:?}");
    // A camera's own `a:rot` is not the light rig's.
    assert_eq!(lit("").lights, crate::light::Lighting::from_raw(r#"<a:scene3d><a:camera prst="orthographicFront"><a:rot lat="0" lon="0" rev="10800000"/></a:camera><a:lightRig rig="threePt" dir="t"/></a:scene3d>"#).lights);

    let cam = |fov: &str| crate::camera::from_raw(&format!(r#"<a:scene3d><a:camera prst="perspectiveLeft"{fov}/></a:scene3d>"#)).expect("turned");
    let (default, wide, none) = (cam(""), cam(r#" fov="5400000""#), cam(r#" fov="0""#));
    assert!(wide.dist < default.dist && wide.dist > 0.0, "90° sits closer than 45°: {} vs {}", wide.dist, default.dist);
    assert_eq!(cam(r#" fov="2700000""#).dist, default.dist, "45° is the preset's own");
    assert_eq!(none.dist, 0.0, "no perspective");
}

#[test]
fn a_depth_colour_keeps_its_theme_transform() {
    let ex = crate::extrude::from_raw(
        r#"<a:scene3d><a:camera prst="isometricTopUp"/></a:scene3d><a:sp3d extrusionH="12700"><a:extrusionClr><a:schemeClr val="accent1"><a:lumMod val="50000"/></a:schemeClr></a:extrusionClr></a:sp3d>"#,
    )
    .expect("depth");
    let c = ex.color.expect("colour");
    assert_eq!(c.mods, vec![turappt_color::ColorTransform::LumMod(50000)]);
}

/// A slide with "HHHH" at 96 pt in mid grey on a black box, its text given `raw` 3-D XML, drawn
/// with `threads` worker threads.
fn grey_text_3d(raw: Option<&str>, threads: u16) -> crate::Image {
    let p = deck(Xfrm::new(40.0, 40.0, 560.0, 160.0), |sh| {
        sh.fill = Some(Fill::solid(ColorRef::rgb(BLACK)));
        let grey = turappt_color::Rgba::rgb(0x80, 0x80, 0x80);
        props(sh).size = Some(96.0);
        props(sh).fill = Some(Fill::solid(ColorRef::rgb(grey)));
        sh.text.as_mut().expect("text").body.raw3d = raw.map(str::to_string);
    });
    render_slide(&p, 0, &RenderOpts { scale: 1.0, threads, ..Default::default() })
}

const FRONT: &str = r#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"/></a:scene3d>"#;

/// Pixels (lighter, darker) than `face` by more than 12 levels that are not the black box.
fn bands(img: &crate::Image, face: u8) -> (usize, usize) {
    let (mut light, mut dark) = (0, 0);
    for y in 0..img.height {
        for x in 0..img.width {
            let v = img.pixel(x, y)[0];
            if v > face.saturating_add(12) && v < 250 {
                light += 1;
            } else if u16::from(v) + 12 < u16::from(face) && v > 20 {
                dark += 1;
            }
        }
    }
    (light, dark)
}

#[test]
fn a_bevel_on_text_lights_one_side_of_each_letter_and_shades_the_other() {
    // A face lit by the three-point rig (no bevel): one colour, its edges blending into the box.
    let flat = grey_text_3d(Some(&format!("{FRONT}<a:sp3d/>")), 0);
    let face = crate::light::Lighting::from_raw(FRONT).shade(turappt_color::Rgba::rgb(0x80, 0x80, 0x80), [0.0, 0.0, 1.0]).r;
    let (fl, fd) = bands(&flat, face);
    let beveled = grey_text_3d(Some(&format!(r#"{FRONT}<a:sp3d><a:bevelT w="63500" h="63500" prst="circle"/></a:sp3d>"#)), 0);
    let (bl, bd) = bands(&beveled, face);
    assert!(bl > 400 && bl > fl * 4, "light band: {bl} pixels against {fl} flat");
    assert!(bd > 400 && bd > fd * 2, "dark band: {bd} pixels against {fd} flat");
    // The light comes from the upper left: a letter's top edge is lit, its bottom edge shaded.
    // Inside the black box only.
    let column = |img: &crate::Image, x: u32| (41..199).map(|y| img.pixel(x, y)[0]).collect::<Vec<_>>();
    let tall = |x: &u32| column(&beveled, *x).iter().filter(|v| **v > 60).count() > 40;
    // The middle of the first H's left stem.
    let x0 = (41..599).find(tall).expect("a stem");
    let x1 = (x0..599).take_while(tall).last().unwrap_or(x0);
    let stem = (x0 + x1) / 2;
    let col = column(&beveled, stem);
    let top = col.iter().position(|v| *v > 60).expect("top");
    let bottom = col.iter().rposition(|v| *v > 60).expect("bottom");
    assert!(col[top + 2] > col[bottom - 2], "lit at the top ({}), shaded at the foot ({})", col[top + 2], col[bottom - 2]);

    // Turning the light round turns the bands round.
    let turned = grey_text_3d(
        Some(
            r#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"><a:rot lat="0" lon="0" rev="10800000"/></a:lightRig></a:scene3d><a:sp3d><a:bevelT w="63500" h="63500" prst="circle"/></a:sp3d>"#,
        ),
        0,
    );
    let col = column(&turned, stem);
    assert!(col[top + 2] < col[bottom - 2], "lit from below: top {} foot {}", col[top + 2], col[bottom - 2]);

    // A material changes the shading: metal shines where warm matte doesn't.
    let metal = grey_text_3d(Some(&format!(r#"{FRONT}<a:sp3d prstMaterial="metal"><a:bevelT w="63500" h="63500"/></a:sp3d>"#)), 0);
    assert_ne!(metal.pixels, beveled.pixels, "the material lights the bevel");
    let flat_material = grey_text_3d(Some(&format!(r#"{FRONT}<a:sp3d prstMaterial="flat"><a:bevelT w="63500" h="63500"/></a:sp3d>"#)), 0);
    assert_eq!(bands(&flat_material, 0x80).0, 0, "the flat material draws no light band");
}

#[test]
fn a_contour_on_text_rings_the_letters_in_its_colour() {
    let green = |img: &crate::Image| {
        (0..img.height)
            .flat_map(|y| (0..img.width).map(move |x| (x, y)))
            .filter(|(x, y)| {
                let px = img.pixel(*x, *y);
                px[1] > 120 && px[0] < 60 && px[2] < 110
            })
            .count()
    };
    assert_eq!(green(&grey_text_3d(Some(&format!("{FRONT}<a:sp3d/>")), 0)), 0);
    let ringed =
        grey_text_3d(Some(&format!(r#"{FRONT}<a:sp3d contourW="38100"><a:contourClr><a:srgbClr val="00B050"/></a:contourClr></a:sp3d>"#)), 0);
    let n = green(&ringed);
    assert!(n > 500, "the contour shows in its colour round the letters: {n} pixels");
    // The face stays on top: the letters' own grey still shows.
    let grey = (0..ringed.height)
        .flat_map(|y| (0..ringed.width).map(move |x| (x, y)))
        .filter(|(x, y)| (120..160).contains(&ringed.pixel(*x, *y)[0]))
        .count();
    assert!(grey > 2000, "{grey} face pixels");
    // Under a turned camera with depth, the contour rings the depth too: more of it shows.
    let deep = grey_text_3d(
        Some(
            r#"<a:scene3d><a:camera prst="isometricOffAxis2Left"/><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d extrusionH="190500" contourW="38100"><a:contourClr><a:srgbClr val="00B050"/></a:contourClr></a:sp3d>"#,
        ),
        0,
    );
    assert!(green(&deep) > n, "{} against {n}", green(&deep));
}

#[test]
fn every_bevel_preset_draws_on_text_with_worker_threads() {
    let plain = grey_text_3d(Some(&format!("{FRONT}<a:sp3d/>")), 4);
    assert!(ink(&plain, |_, _| true).0 > 0 || plain.pixels.iter().any(|v| *v > 0), "drawn with threads");
    for preset in crate::bevel::PRESETS {
        let raw = format!(
            r#"{FRONT}<a:sp3d contourW="12700"><a:bevelT w="50800" h="38100" prst="{preset}"/><a:bevelB w="25400" h="25400" prst="{preset}"/></a:sp3d>"#
        );
        let img = grey_text_3d(Some(&raw), 4);
        let face = (0..img.height).flat_map(|y| (0..img.width).map(move |x| (x, y))).filter(|(x, y)| img.pixel(*x, *y)[0] > 40).count();
        assert!(face > 2000, "{preset}: the letters show with worker threads ({face} pixels)");
        assert_ne!(img.pixels, plain.pixels, "{preset}: the bevel changes the letters");
        assert_eq!(img.pixels, grey_text_3d(Some(&raw), 0).pixels, "{preset}: the same on one thread");
    }
}

#[test]
fn bevel_heights_give_turned_text_depth_without_an_extrusion() {
    let turned = r#"<a:scene3d><a:camera prst="isometricOffAxis2Left"/><a:lightRig rig="threePt" dir="t"/></a:scene3d>"#;
    let lit =
        |img: &crate::Image| (0..img.height).flat_map(|y| (0..img.width).map(move |x| (x, y))).filter(|(x, y)| img.pixel(*x, *y)[0] > 40).count();
    let none = lit(&grey_text_3d(Some(&format!("{turned}<a:sp3d/>")), 0));
    let top = lit(&grey_text_3d(Some(&format!(r#"{turned}<a:sp3d><a:bevelT w="38100" h="190500"/></a:sp3d>"#)), 0));
    let bottom = lit(&grey_text_3d(Some(&format!(r#"{turned}<a:sp3d><a:bevelB w="38100" h="190500"/></a:sp3d>"#)), 0));
    assert!(top > none + 300, "a tall top bevel shows its sides: {top} against {none}");
    assert!(bottom > none + 300, "so does a tall bottom bevel: {bottom} against {none}");
}
