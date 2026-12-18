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

/// A text box of two words in black, 60 pt, on the left of the slide.
fn words() -> Presentation {
    let mut p = Presentation::default();
    let mut t = turappt_model::TextBody::from_text("HHH HHH");
    t.paragraphs[0].runs[0].props.size = Some(60.0);
    t.paragraphs[0].runs[0].props.fill = Some(Fill::solid(ColorRef::rgb(turappt_color::Rgba::BLACK)));
    std::sync::Arc::make_mut(&mut p.slides[0]).shapes.push(Shape {
        id: ShapeId(42),
        xfrm: Some(Xfrm::new(20.0, 20.0, 600.0, 120.0)),
        text_box: true,
        text: Some(t),
        ..Default::default()
    });
    p
}

/// The leftmost and rightmost columns with ink in `color`.
fn ink_columns(img: &crate::Image, color: &dyn Fn([u8; 4]) -> bool) -> Option<(u32, u32)> {
    let cols: Vec<u32> = (0..img.width).filter(|&x| (0..img.height).any(|y| color(img.pixel(x, y)))).collect();
    Some((*cols.first()?, *cols.last()?))
}

/// Text animated by word: a word that hasn't come in yet isn't drawn, and a word turned red by
/// Font Color is red while its neighbour keeps its own colour.
#[test]
fn words_animate_and_recolour_on_their_own() {
    use crate::{ParaState, TextUnitState};
    use turappt_model::anim::TextUnit;
    let p = words();
    let dark = |px: [u8; 4]| px[0] < 80 && px[1] < 80 && px[2] < 80;
    let plain = render_slide(&p, 0, &RenderOpts { scale: 1.0, ..Default::default() });
    let (left, right) = ink_columns(&plain, &dark).expect("ink");
    let unit = |index, state| TextUnitState { para: 0, unit: TextUnit::Word, index, state, scale: (1.0, 1.0), rotate: 0.0 };
    let second_hidden = |_: ShapeId| ShapeState { units: vec![unit(1, ParaState { visible: false, ..Default::default() })], ..Default::default() };
    let img = render_slide(&p, 0, &RenderOpts { scale: 1.0, state: Some(&second_hidden), ..Default::default() });
    let (l2, r2) = ink_columns(&img, &dark).expect("the first word still shows");
    assert_eq!(l2, left);
    assert!(r2 < left + (right - left) / 2, "the second word is gone: ink to {r2} of {left}..{right}");
    let red_second = |_: ShapeId| ShapeState {
        units: vec![unit(1, ParaState { text_color: Some((turappt_color::Rgba::rgb(255, 0, 0), 1.0)), ..Default::default() })],
        ..Default::default()
    };
    let img = render_slide(&p, 0, &RenderOpts { scale: 1.0, state: Some(&red_second), ..Default::default() });
    let (rl, _) = ink_columns(&img, &|px| red(px)).expect("red ink");
    let (_, dr) = ink_columns(&img, &dark).expect("black ink");
    assert!(rl > dr, "red only right of the black word: red from {rl}, black to {dr}");
}

/// Font Color on the whole text recolours the letters, each from its own colour.
#[test]
fn a_shape_text_colour_recolours_every_letter() {
    let p = words();
    let state = |_: ShapeId| ShapeState { text_color: Some((turappt_color::Rgba::rgb(255, 0, 0), 1.0)), ..Default::default() };
    let img = render_slide(&p, 0, &RenderOpts { scale: 1.0, state: Some(&state), ..Default::default() });
    assert!(ink_columns(&img, &|px| red(px)).is_some());
    assert!(ink_columns(&img, &|px| px[0] < 80 && px[1] < 80 && px[2] < 80).is_none(), "no black letter is left");
}
