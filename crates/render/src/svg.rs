//! SVG and SVGZ pictures: recognised, measured and drawn through craft-svg (usvg + resvg), whose
//! preflight and memory checks refuse hostile files instead of exhausting memory.
//!
//! Not drawn yet: `<text>` elements (the tree is built without a font database) and `<image>`
//! elements, embedded or linked (refused, so a picture never reads files beside it). Icons and
//! diagrams drawn as paths are complete.

use craft_svg::tree::{self, draw, usvg};

/// Largest RGBA drawing an SVG may need while it is drawn, target included (bytes).
const BUDGET: u64 = 512 << 20;

/// Whether `bytes` are an SVG or a gzip-compressed SVGZ document.
pub fn is_svg(bytes: &[u8]) -> bool {
    craft_svg::sniff::is_svg(bytes) || craft_svg::sniff::is_svgz(bytes)
}

fn parse(bytes: &[u8]) -> Option<usvg::Tree> {
    if !is_svg(bytes) {
        return None;
    }
    let limits = tree::Limits::default();
    // usvg's default resolver reads linked files from disk; refuse every image instead.
    let image_href_resolver = usvg::ImageHrefResolver { resolve_data: Box::new(|_, _, _| None), resolve_string: Box::new(|_, _| None) };
    let options = usvg::Options { image_href_resolver, ..Default::default() };
    tree::parse(bytes, &limits, &options).ok()
}

/// The SVG's own size in 96-dpi pixels (its root `width`/`height`, else its `viewBox`), as a
/// raster picture's [`crate::images::natural_size`] is.
pub fn natural_size(bytes: &[u8]) -> Option<(f64, f64)> {
    let size = parse(bytes)?.size();
    let (w, h) = (f64::from(size.width()), f64::from(size.height()));
    (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then_some((w, h))
}

/// The SVG drawn to straight RGBA with its longer side `side` px, keeping its aspect ratio.
pub fn rasterize(bytes: &[u8], side: u32) -> Option<image::RgbaImage> {
    let tree = parse(bytes)?;
    let size = tree.size();
    let (w, h) = (size.width(), size.height());
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return None;
    }
    let k = side.max(1) as f32 / w.max(h);
    let (pw, ph) = (((w * k).round() as u32).max(1), ((h * k).round() as u32).max(1));
    let ts = usvg::Transform::from_scale(pw as f32 / w, ph as f32 / h);
    let pixmap = draw::render(&tree, ts, pw, ph, 0, BUDGET).ok()?;
    let mut img = image::RgbaImage::new(pw, ph);
    for (out, px) in img.pixels_mut().zip(pixmap.pixels()) {
        let c = px.demultiply();
        *out = image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Some(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 20 10"><rect x="0" y="0" width="10" height="10" fill="#ff0000"/></svg>"##;

    #[test]
    fn an_svg_is_drawn_at_the_asked_size_with_its_shapes() {
        let img = rasterize(SQUARE, 400).expect("drawn");
        assert_eq!(img.width(), 2 * img.height(), "keeps the 2:1 aspect");
        assert!(img.width() >= 399 && img.width() <= 401);
        let left = img.get_pixel(img.width() / 4, img.height() / 2);
        let right = img.get_pixel(img.width() * 3 / 4, img.height() / 2);
        assert!(left[0] > 200 && left[3] > 200, "the red square fills the left half: {left:?}");
        assert!(right[3] < 20, "the right half stays transparent: {right:?}");
    }

    #[test]
    fn natural_size_follows_the_root_size() {
        let (w, h) = natural_size(SQUARE).expect("sized");
        assert!(w > h, "wider than tall");
    }

    #[test]
    fn not_svg_and_hostile_svg_are_refused() {
        assert!(!is_svg(b"\x89PNG\r\n\x1a\n"));
        assert!(rasterize(b"<html><body/></html>", 64).is_none());
        // A billion-laughs entity bomb stops at the preflight's entity budget.
        let mut bomb = String::from("<?xml version=\"1.0\"?><!DOCTYPE svg [<!ENTITY a \"aaaaaaaaaa\">");
        let mut prev = "a".to_string();
        for i in 0..9 {
            let name = format!("e{i}");
            bomb.push_str(&format!("<!ENTITY {name} \"{}\">", format!("&{prev};").repeat(10)));
            prev = name;
        }
        bomb.push_str(&format!("]><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"><text>&{prev};</text></svg>"));
        assert!(rasterize(bomb.as_bytes(), 64).is_none());
    }
}
