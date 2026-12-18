//! Entrance and exit reveals that aren't rectangles (circle, wedge, plus…) cut the shape to their
//! outline while they play.

use super::{Fill, RenderOpts, ShapeState, render_slide};
use turappt_anim::{Mask, MaskKind};
use turappt_model::style::ColorRef;
use turappt_model::{Presentation, Shape, ShapeId, Xfrm};

fn deck() -> Presentation {
    let mut p = Presentation::default();
    std::sync::Arc::make_mut(&mut p.slides[0]).shapes.push(Shape {
        id: ShapeId(41),
        xfrm: Some(Xfrm::new(100.0, 100.0, 200.0, 200.0)),
        fill: Some(Fill::solid(ColorRef::rgb(turappt_color::Rgba::rgb(200, 0, 0)))),
        ..Default::default()
    });
    p
}

fn red(px: [u8; 4]) -> bool {
    px[0] > 150 && px[1] < 60 && px[2] < 60
}

#[test]
fn a_circle_reveal_shows_the_middle_before_the_corners() {
    let p = deck();
    let state = |_: ShapeId| ShapeState { mask: Some(Mask::new(MaskKind::Circle { inward: false }, 0.5)), ..Default::default() };
    let img = render_slide(&p, 0, &RenderOpts { scale: 1.0, state: Some(&state), ..Default::default() });
    assert!(red(img.pixel(200, 200)), "the middle shows: {:?}", img.pixel(200, 200));
    assert!(!red(img.pixel(105, 105)), "a corner doesn't yet: {:?}", img.pixel(105, 105));
    // Closing in from the edges shows the corners first.
    let state = |_: ShapeId| ShapeState { mask: Some(Mask::new(MaskKind::Circle { inward: true }, 0.5)), ..Default::default() };
    let img = render_slide(&p, 0, &RenderOpts { scale: 1.0, state: Some(&state), ..Default::default() });
    assert!(!red(img.pixel(200, 200)), "the middle is still hidden: {:?}", img.pixel(200, 200));
    assert!(red(img.pixel(105, 105)), "a corner shows: {:?}", img.pixel(105, 105));
}

#[test]
fn a_wedge_opens_from_the_top() {
    let p = deck();
    let state = |_: ShapeId| ShapeState { mask: Some(Mask::new(MaskKind::Wedge, 0.25)), ..Default::default() };
    let img = render_slide(&p, 0, &RenderOpts { scale: 1.0, state: Some(&state), ..Default::default() });
    assert!(red(img.pixel(200, 120)), "above the middle shows");
    assert!(!red(img.pixel(200, 280)), "below it doesn't yet");
}
