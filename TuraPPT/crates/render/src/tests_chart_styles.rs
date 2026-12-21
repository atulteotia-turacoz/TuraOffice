//! Chart Styles and Change Colors as drawn: a look's fills, outlines, shadows, gridlines and
//! backgrounds, and a palette's colours, change the chart's pixels.

use super::{Image, RenderOpts, render_slide};
use turappt_model::chart::{Chart, ChartType};
use turappt_model::chart_style::{apply_palette, apply_style};
use turappt_model::{Presentation, Shape, ShapeId, ShapeKind, Xfrm};

fn draw(c: &Chart) -> Image {
    let mut p = Presentation::default();
    let sh =
        Shape { id: ShapeId(700), xfrm: Some(Xfrm::new(0.0, 0.0, 960.0, 540.0)), kind: ShapeKind::Chart(Box::new(c.clone())), ..Default::default() };
    std::sync::Arc::make_mut(&mut p.slides[0]).shapes = vec![sh];
    render_slide(&p, 0, &RenderOpts { scale: 0.5, ..Default::default() })
}

/// Pixels that differ between two images of the same size.
fn changed(a: &Image, b: &Image) -> usize {
    (0..a.width).flat_map(|x| (0..a.height).map(move |y| (x, y))).filter(|(x, y)| a.pixel(*x, *y)[..3] != b.pixel(*x, *y)[..3]).count()
}

fn dark(img: &Image) -> usize {
    (0..img.width).flat_map(|x| (0..img.height).map(move |y| (x, y))).filter(|(x, y)| img.pixel(*x, *y)[..3].iter().all(|v| *v < 80)).count()
}

#[test]
fn every_look_changes_the_drawn_chart() {
    let plain = {
        let mut c = Chart::sample(ChartType::Column);
        apply_style(&mut c, 1);
        draw(&c)
    };
    for n in 2..=14 {
        let mut c = Chart::sample(ChartType::Column);
        apply_style(&mut c, n);
        let img = draw(&c);
        assert!(changed(&plain, &img) > 200, "look {n} changes {} pixels", changed(&plain, &img));
    }
}

#[test]
fn the_dark_look_paints_the_chart_area_and_hollow_bars_leave_it_showing() {
    let mut c = Chart::sample(ChartType::Column);
    apply_style(&mut c, 1);
    let light = dark(&draw(&c));
    apply_style(&mut c, 12);
    let img = draw(&c);
    assert!(dark(&img) > light + 50_000, "the dark background: {} vs {light}", dark(&img));
    // Hollow bars: only their outlines are coloured, so far fewer accent pixels than solid ones.
    let accent = |img: &Image| {
        (0..img.width)
            .flat_map(|x| (0..img.height).map(move |y| (x, y)))
            .filter(|(x, y)| {
                let p = img.pixel(*x, *y);
                p[2] > 150 && p[0] < 120
            })
            .count()
    };
    let mut solid = Chart::sample(ChartType::Column);
    apply_style(&mut solid, 1);
    let mut hollow = solid.clone();
    apply_style(&mut hollow, 7);
    assert!(accent(&draw(&hollow)) * 3 < accent(&draw(&solid)), "hollow {} vs solid {}", accent(&draw(&hollow)), accent(&draw(&solid)));
}

#[test]
fn change_colors_redraws_in_the_palette_and_pies_take_looks() {
    let c = Chart::sample(ChartType::Column);
    let mut mono = c.clone();
    apply_palette(&mut mono, "monochrome2");
    assert!(changed(&draw(&c), &draw(&mono)) > 2_000);
    let pie = Chart::sample(ChartType::Pie);
    let mut grad = pie.clone();
    apply_style(&mut grad, 5);
    assert!(changed(&draw(&pie), &draw(&grad)) > 2_000);
    let line = Chart::sample(ChartType::Line);
    let mut dashed = line.clone();
    apply_style(&mut dashed, 7);
    assert!(changed(&draw(&line), &draw(&dashed)) > 200);
}
