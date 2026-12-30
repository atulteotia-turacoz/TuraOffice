//! Thumbnail revisions follow the engine's copy-on-write slide and master allocations.

use crate::thumb_source::{DeckThumbs, ThumbKey};
use craft::ui::primitives::{Revision, ThumbRender, ThumbRequest, ThumbSource};
use serde_json::json;
use std::sync::Arc;
use turappt_engine::Session;

#[test]
fn a_thumbnail_is_rendered_again_only_when_its_slide_or_master_changes() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::with_new();
    session.execute("slide.new", &json!({}))?;
    let doc = Arc::clone(&session.doc()?.doc);
    let keys = [ThumbKey::Slide(doc.slides[0].id), ThumbKey::Slide(doc.slides[1].id)];
    let master_key = ThumbKey::Layout { master: 0, layout: None };
    let layout_key = ThumbKey::Layout { master: 0, layout: Some(0) };
    let request = ThumbRequest::for_cell(160.0, 1.0);
    let before = DeckThumbs::new(Arc::clone(&doc), false);
    let revisions = keys.map(|key| before.revision(&key, &request));
    let same = DeckThumbs::new(Arc::clone(&doc), false);
    assert_eq!(keys.map(|key| same.revision(&key, &request)), revisions, "a pass cloning the snapshot keeps its pictures");
    let larger = ThumbRequest::for_cell(320.0, 2.0);
    assert_eq!(before.revision(&keys[0], &larger), revisions[0], "the framework keys the requested side separately");
    let gray = DeckThumbs::new(Arc::clone(&doc), true);
    assert_ne!(gray.revision(&keys[0], &request), revisions[0], "grayscale changes the rendered pixels");

    session.execute("slide.rename", &json!({"index": 0, "name": "Revised slide"}))?;
    let edited = DeckThumbs::new(Arc::clone(&session.doc()?.doc), false);
    assert_ne!(edited.revision(&keys[0], &request), revisions[0], "an edited slide refreshes its thumbnail");
    assert_eq!(edited.revision(&keys[1], &request), revisions[1], "one slide edit cannot invalidate its neighbours");
    assert_eq!(edited.revision(&layout_key, &request), before.revision(&layout_key, &request));

    session.execute("master.renameLayout", &json!({"master": 0, "layout": 0, "name": "Revised layout"}))?;
    let master_edited = DeckThumbs::new(Arc::clone(&session.doc()?.doc), false);
    for key in keys {
        assert_ne!(master_edited.revision(&key, &request), edited.revision(&key, &request), "a master edit refreshes every slide using it");
    }
    for key in [master_key, layout_key] {
        assert_ne!(master_edited.revision(&key, &request), edited.revision(&key, &request), "layout pictures follow their master allocation");
    }

    session.execute("slide.delete", &json!({"index": 0}))?;
    let deleted = DeckThumbs::new(Arc::clone(&session.doc()?.doc), false);
    assert_eq!(deleted.revision(&keys[0], &request), Revision::default());
    assert!(matches!(deleted.render(&keys[0], &request), ThumbRender::Blank), "a stale slide key cannot render another slide at its former index");
    assert_eq!(
        deleted.revision(&keys[1], &request),
        master_edited.revision(&keys[1], &request),
        "reordering indices preserves a surviving slide's identity"
    );
    Ok(())
}

#[test]
fn a_slide_thumbnail_asks_for_exactly_the_pixels_it_is_drawn_at() {
    // Windows at 125 %: a 180 × 101.25-point cell is 225 pixels wide. Rounding up to 16 asked for 240
    // and shrank that picture into 225 pixels as it was drawn, which blurred its text.
    let cell = egui::Rect::from_min_size(egui::pos2(12.0, 40.0), egui::vec2(180.0, 101.25));
    assert_eq!(crate::thumb_source::request_for(cell, 1.25).side, 225);
    assert_eq!(crate::thumb_source::request_for(cell, 1.5).side, 270);
    assert_eq!(crate::thumb_source::request_for(cell, 1.75).side, 315);
    assert_eq!(crate::thumb_source::request_for(cell, 2.0).side, 360);
    // Off the pixel grid, the side is the rounded rect's: the one `Thumbnails::paint` draws into.
    let odd = egui::Rect::from_min_size(egui::pos2(0.3, 0.0), egui::vec2(100.3, 50.0));
    let drawn = egui::emath::GuiRounding::round_to_pixels(odd, 1.25);
    assert_eq!(crate::thumb_source::request_for(odd, 1.25).side, (drawn.width() * 1.25).round() as u32);
}
