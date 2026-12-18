//! Every effect of the gallery, with each of its options, survives a save as PowerPoint writes it
//! (`p:timing` with PowerPoint's preset ids and subtypes) and reads back as itself.

use std::io::{Cursor, Read};

use turappt_geom::Xfrm;
use turappt_model::anim::{ANIMATIONS, AnimClass, Animation};
use turappt_model::{ColorRef, Rgba, Shape, ShapeId, defaults};

fn deck(anims: impl Fn(ShapeId) -> Vec<Animation>) -> turappt_model::Presentation {
    let mut p = defaults::new_presentation(None);
    let id = ShapeId(p.alloc_id().expect("id"));
    let shape = Shape {
        id,
        name: "Box".into(),
        xfrm: Some(Xfrm::new(10.0, 10.0, 200.0, 100.0)),
        text: Some(turappt_model::TextBody::from_text("One")),
        ..Default::default()
    };
    let sl = std::sync::Arc::make_mut(&mut p.slides[0]);
    sl.shapes = vec![shape];
    sl.animations = anims(id);
    p
}

fn slide_xml(p: &turappt_model::Presentation) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(turappt_pptx::export(p).expect("export"))).expect("zip");
    let mut f = z.by_name("ppt/slides/slide1.xml").expect("slide");
    let mut s = String::new();
    f.read_to_string(&mut s).expect("read");
    s
}

fn round(p: &turappt_model::Presentation) -> Vec<Animation> {
    let q = turappt_pptx::import(&turappt_pptx::export(p).expect("export")).expect("import");
    q.slides[0].animations.clone()
}

/// Effects PowerPoint stores under one preset id and subtype, which read back as the first of them.
fn shared(effect: &str, option: &str) -> bool {
    effect == "circle" || (effect == "shape" && !option.starts_with("circle"))
}

#[test]
fn every_effect_and_option_reads_back_as_itself() {
    let mut want = vec![];
    for (effect, _, class, _, dur, opts) in ANIMATIONS {
        let opts: Vec<&str> = if opts.is_empty() { vec![""] } else { opts.to_vec() };
        for o in opts {
            if !shared(effect, o) && *class != AnimClass::Media {
                want.push((effect.to_string(), *class, o.to_string(), *dur));
            }
        }
    }
    let p = deck(|id| {
        want.iter()
            .map(|(effect, class, option, dur)| Animation {
                shape: id,
                class: *class,
                effect: effect.clone(),
                option: option.clone(),
                duration_ms: (*dur).max(1),
                ..Default::default()
            })
            .collect()
    });
    let got = round(&p);
    assert_eq!(got.len(), want.len());
    for ((effect, class, option, _), a) in want.iter().zip(&got) {
        // A turn's sign is all PowerPoint keeps of Spin's direction: clockwise is the default.
        let option = if effect == "spin" && option == "clockwise" { "" } else { option.as_str() };
        assert_eq!((a.effect.as_str(), a.class, a.option.as_str()), (effect.as_str(), *class, option), "{effect} {option}");
    }
}

#[test]
fn motion_paths_are_written_with_powerpoints_preset_per_direction() {
    let p = deck(|id| {
        [("lines", "left"), ("arcs", "up"), ("turns", "upRight"), ("shapes", "hexagon"), ("float", "d")]
            .into_iter()
            .map(|(effect, option)| Animation {
                shape: id,
                class: if effect == "float" { AnimClass::Entrance } else { AnimClass::Path },
                effect: effect.into(),
                option: option.into(),
                duration_ms: 1000,
                ..Default::default()
            })
            .collect()
    });
    let xml = slide_xml(&p);
    for (id, class) in [(35, "path"), (44, "path"), (57, "path"), (4, "path"), (47, "entr")] {
        assert!(xml.contains(&format!("presetID=\"{id}\" presetClass=\"{class}\" presetSubtype=\"0\"")), "preset {id} in {xml}");
    }
}

#[test]
fn effect_option_amounts_and_colours_survive() {
    let red = ColorRef::rgb(Rgba::rgb(0xFF, 0, 0));
    let p = deck(|id| {
        let e = |effect: &str, option: &str, amount: Option<f64>, color: Option<ColorRef>| Animation {
            shape: id,
            class: AnimClass::Emphasis,
            effect: effect.into(),
            option: option.into(),
            amount,
            color,
            duration_ms: 1000,
            ..Default::default()
        };
        vec![
            e("spin", "counterClockwise", Some(180.0), None),
            e("growShrink", "vert", Some(4.0), None),
            e("transparency", "", Some(0.25), None),
            e("brushColor", "", None, Some(red.clone())),
            e("growWithColor", "", None, Some(red.clone())),
        ]
    });
    let got = round(&p);
    let amounts: Vec<(String, Option<f64>)> = got.iter().take(3).map(|a| (a.option.clone(), a.amount)).collect();
    assert_eq!(amounts, [("counterClockwise".to_string(), Some(180.0)), ("vert".into(), Some(4.0)), ("".into(), Some(0.25))]);
    for a in &got[3..] {
        assert_eq!(a.color.as_ref(), Some(&red), "{}", a.effect);
    }
}

/// The model's effect table and the file format's are kept by hand in two crates: they must agree,
/// or an effect would save under another effect's preset id.
#[test]
fn the_model_and_file_format_effect_tables_agree() {
    let model: Vec<_> = ANIMATIONS.iter().map(|a| (a.0, a.1, a.2.xml(), a.3, a.4, a.5)).collect();
    let file: Vec<_> = craft_pptx::anim::ANIMATIONS.iter().map(|a| (a.0, a.1, a.2.xml(), a.3, a.4, a.5)).collect();
    assert_eq!(model, file);
    for a in ANIMATIONS {
        assert_eq!(turappt_model::anim::preset_path(a.0), craft_pptx::anim::preset_path(a.0), "{}", a.0);
    }
}
