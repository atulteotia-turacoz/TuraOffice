//! Chart Design ▸ Chart Styles: the gallery draws the selected chart in each look and a tile
//! applies it; Change Colors picks a palette.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use turappt_engine::Session;
use turappt_model::chart::Chart;

use crate::{Services, SlideApp};

/// A blank slide with one selected column chart, on the Chart Design tab.
fn chart_design() -> (Harness<'static, SlideApp>, u32) {
    let mut s = Session::with_new();
    s.execute("slide.layout", &json!({"layout": "blank"})).unwrap();
    let id = s.execute("insert.chart", &json!({"type": "column"})).unwrap()["id"].as_u64().unwrap() as u32;
    s.execute("edit.select", &json!({"ids": [id]})).unwrap();
    let mut h = crate::test_harness::harness_with(s, Services::default(), Harness::builder().with_size(egui::vec2(2200.0, 900.0)), |_| {});
    h.state_mut().ui.tab = "Chart Design".into();
    h.run_steps(4);
    (h, id)
}

fn chart(h: &Harness<'_, SlideApp>, id: u32) -> Chart {
    let state = h.state().session.active().unwrap();
    state.doc.slides[state.selection.slide]
        .shapes
        .iter()
        .find(|s| s.id.0 == id)
        .and_then(|s| if let turappt_model::ShapeKind::Chart(c) = &s.kind { Some(c.as_ref().clone()) } else { None })
        .unwrap()
}

#[test]
fn a_gallery_tile_applies_its_look_and_change_colors_its_palette() {
    let (mut h, id) = chart_design();
    for label in ["Plain", "White Outline", "Gradient"] {
        assert!(h.query_by_label(label).is_some(), "the {label} tile is in the ribbon");
    }
    h.get_by_label("Gradient").click();
    h.run_steps(3);
    assert_eq!(chart(&h, id).chart_style, Some(5), "the Gradient tile");
    h.get_by_label("Change Colors").click();
    h.run_steps(3);
    h.get_by_label("Monochromatic Palette 3").click();
    h.run_steps(3);
    let c = chart(&h, id);
    assert_eq!((c.palette.as_str(), c.chart_style), ("monochrome3", Some(5)), "Change Colors keeps the look");
}

#[test]
fn each_tile_draws_the_selected_chart_in_its_look() {
    use craft::ui::primitives::{ThumbRender, ThumbRequest, ThumbSource as _};
    let (h, id) = chart_design();
    let state = h.state().session.active().unwrap();
    let shape = state.doc.slides[state.selection.slide].shapes.iter().find(|s| s.id.0 == id).unwrap().clone();
    let c = chart(&h, id);
    let thumbs = super::chart_thumbs::ChartThumbs::new(&state.doc, state.selection.slide, &shape, &c);
    let request = ThumbRequest::for_cell(128.0, 1.0);
    let picture = |n: u32| match thumbs.render(&thumbs.key(n), &request) {
        ThumbRender::Ready(image) => image,
        _ => panic!("look {n} is drawn"),
    };
    let (plain, dark) = (picture(1), picture(12));
    assert_eq!(plain.size, dark.size);
    let differ = plain.pixels.iter().zip(&dark.pixels).filter(|(a, b)| a != b).count();
    assert!(differ > plain.pixels.len() / 3, "the dark look darkens the tile: {differ} of {}", plain.pixels.len());
    assert!(matches!(thumbs.render(&0, &request), ThumbRender::Blank), "a key of no look draws nothing");
}
