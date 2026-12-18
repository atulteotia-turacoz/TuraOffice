//! SVG and SVGZ pictures: recognised, measured and drawn through craft-svg (usvg + resvg), whose
//! preflight and memory checks refuse hostile files instead of exhausting memory.
//!
//! `<text>` is laid out with TuraPPT's own fonts (the faces document text uses, found by family,
//! weight, width and slant, with the same fallback for characters a face lacks). `<image>` draws
//! pictures embedded as `data:` URLs (PNG, JPEG, GIF, WebP, BMP, TIFF and SVG), within a pixel and
//! nesting budget per drawing; linked files and web addresses are never read.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use craft_svg::tree::{self, draw, usvg};
use turappt_fonts::{FaceRef, FontDb, FontFace};
use usvg::fontdb;

/// Largest RGBA drawing an SVG may need while it is drawn, target included (bytes).
const BUDGET: u64 = 512 << 20;
/// Pixels of all embedded pictures one drawing may decode.
const PICTURE_PIXELS: u64 = 48_000_000;
/// SVG documents embedded inside one another.
const NESTED_SVG_DEPTH: usize = 4;

/// Whether `bytes` are an SVG or a gzip-compressed SVGZ document.
pub fn is_svg(bytes: &[u8]) -> bool {
    craft_svg::sniff::is_svg(bytes) || craft_svg::sniff::is_svgz(bytes)
}

/// What the embedded pictures of one drawing have used.
#[derive(Default)]
struct PictureBudget {
    pixels: AtomicU64,
    depth: AtomicUsize,
    nested_bytes: AtomicUsize,
}

impl PictureBudget {
    fn charge(&self, pixels: u64) -> bool {
        self.pixels.try_update(Ordering::Relaxed, Ordering::Relaxed, |used| used.checked_add(pixels).filter(|n| *n <= PICTURE_PIXELS)).is_ok()
    }
}

/// A picture from an `<image>` data URL, checked against the drawing's budget. Formats resvg
/// decodes go through as they are; BMP and TIFF are decoded here and handed on as PNG.
fn picture(mime: &str, data: Arc<Vec<u8>>, options: &usvg::Options<'_>, budget: &PictureBudget, limits: &tree::Limits) -> Option<usvg::ImageKind> {
    if mime == "image/svg+xml" || (mime == "text/plain" && is_svg(&data)) {
        return nested_svg(&data, options, budget, limits);
    }
    let format = image::guess_format(&data).ok()?;
    let reader = image::ImageReader::with_format(std::io::Cursor::new(data.as_slice()), format);
    let (w, h) = reader.into_dimensions().ok()?;
    if !budget.charge(u64::from(w) * u64::from(h)) {
        log::warn!("an SVG's embedded picture of {w}×{h} px is over the drawing's picture budget; left out");
        return None;
    }
    match format {
        image::ImageFormat::Png => Some(usvg::ImageKind::PNG(data)),
        image::ImageFormat::Jpeg => Some(usvg::ImageKind::JPEG(data)),
        image::ImageFormat::Gif => Some(usvg::ImageKind::GIF(data)),
        image::ImageFormat::WebP => Some(usvg::ImageKind::WEBP(data)),
        _ => {
            let mut reader = image::ImageReader::with_format(std::io::Cursor::new(data.as_slice()), format);
            let mut l = image::Limits::default();
            l.max_image_width = Some(w);
            l.max_image_height = Some(h);
            l.max_alloc = Some(u64::from(w) * u64::from(h) * 16 + (1 << 20));
            reader.limits(l);
            let img = reader.decode().ok()?;
            let mut png = Vec::new();
            img.to_rgba8().write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
            Some(usvg::ImageKind::PNG(Arc::new(png)))
        }
    }
}

/// An SVG embedded in an SVG: the same checks as the outer one, nested at most
/// [`NESTED_SVG_DEPTH`] deep and within the limits' embedded-bytes allowance in all.
fn nested_svg(data: &[u8], options: &usvg::Options<'_>, budget: &PictureBudget, limits: &tree::Limits) -> Option<usvg::ImageKind> {
    let room = limits.embedded_bytes.saturating_sub(budget.nested_bytes.load(Ordering::Relaxed));
    let text = tree::text(data, &tree::Limits { bytes: room.min(limits.bytes), ..*limits }).ok()?;
    budget.nested_bytes.fetch_add(text.len(), Ordering::Relaxed);
    if budget.depth.fetch_add(1, Ordering::Relaxed) >= NESTED_SVG_DEPTH {
        budget.depth.fetch_sub(1, Ordering::Relaxed);
        return None;
    }
    let parsed = tree::parse_text(&text, limits, options);
    budget.depth.fetch_sub(1, Ordering::Relaxed);
    parsed.ok().map(usvg::ImageKind::SVG)
}

/// Font bytes shared with usvg without a copy: loaded faces live for the rest of the process.
struct FaceBytes(FaceRef);

impl AsRef<[u8]> for FaceBytes {
    fn as_ref(&self) -> &[u8] {
        self.0.get().data()
    }
}

/// The faces this drawing has handed to usvg, by TuraPPT face id.
#[derive(Default)]
struct LoadedFaces(Mutex<HashMap<u32, fontdb::ID>>);

impl LoadedFaces {
    fn id(&self, face: &Arc<FontFace>, db: &mut Arc<fontdb::Database>) -> Option<fontdb::ID> {
        let mut map = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(id) = map.get(&face.id()) {
            return Some(*id);
        }
        let ids = Arc::make_mut(db).load_font_source(fontdb::Source::Binary(Arc::new(FaceBytes(FaceRef::of(face)))));
        let id = ids.iter().copied().find(|id| db.face(*id).is_some_and(|f| f.index == face.index())).or_else(|| ids.first().copied())?;
        map.insert(face.id(), id);
        Some(id)
    }

    fn face_of(&self, id: fontdb::ID) -> Option<u32> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|(_, v)| **v == id).map(|(k, _)| *k)
    }
}

/// The style name TuraPPT's font database matches by weight and slant (`SemiBold Italic`).
fn style_name(weight: u16, italic: bool) -> String {
    let w = match weight {
        0..=149 => "Thin",
        150..=249 => "ExtraLight",
        250..=349 => "Light",
        350..=449 => "Regular",
        450..=549 => "Medium",
        550..=649 => "SemiBold",
        650..=749 => "Bold",
        750..=849 => "ExtraBold",
        _ => "Black",
    };
    match (w, italic) {
        ("Regular", true) => "Italic".into(),
        (w, true) => format!("{w} Italic"),
        (w, false) => w.into(),
    }
}

/// The family TuraPPT draws for a CSS generic family.
fn generic_family(f: &usvg::FontFamily) -> &str {
    match f {
        usvg::FontFamily::Serif => "Times New Roman",
        usvg::FontFamily::SansSerif => "Arial",
        usvg::FontFamily::Monospace => "Courier New",
        usvg::FontFamily::Cursive => "Comic Sans MS",
        usvg::FontFamily::Fantasy => "Impact",
        usvg::FontFamily::Named(n) => n,
    }
}

/// The face for an SVG font request: the first listed family TuraPPT has, else the first one
/// through the stand-ins document text uses (Carlito for Calibri…). A condensed or expanded width
/// picks a family's width variant (`Arial Narrow`) when one is installed.
fn select_face(font: &usvg::Font) -> Arc<FontFace> {
    let db = FontDb::global();
    let style = style_name(font.weight(), !matches!(font.style(), usvg::FontStyle::Normal));
    let width = match font.stretch() {
        usvg::FontStretch::UltraCondensed | usvg::FontStretch::ExtraCondensed => Some("Compressed"),
        usvg::FontStretch::Condensed | usvg::FontStretch::SemiCondensed => Some("Narrow"),
        usvg::FontStretch::Normal => None,
        _ => Some("Wide"),
    };
    let families: Vec<&str> = font.families().iter().map(generic_family).collect();
    for family in &families {
        if let Some(w) = width {
            for variant in [format!("{family} {w}"), format!("{family} Condensed")] {
                if db.has_family(&variant) {
                    return db.document_face(&variant, &style);
                }
            }
        }
        if db.has_family(family) {
            return db.document_face(family, &style);
        }
    }
    db.document_face(families.first().copied().unwrap_or("Times New Roman"), &style)
}

fn font_resolver() -> usvg::FontResolver<'static> {
    let loaded = Arc::new(LoadedFaces::default());
    let fallback = Arc::clone(&loaded);
    usvg::FontResolver {
        select_font: Box::new(move |font, db| loaded.id(&select_face(font), db)),
        select_fallback: Box::new(move |c, used, db| {
            let exclude = used.first().and_then(|id| fallback.face_of(*id)).unwrap_or(u32::MAX);
            let face = FontDb::global().fallback_for(c, exclude)?;
            fallback.id(&face, db).filter(|id| !used.contains(id))
        }),
    }
}

fn parse(bytes: &[u8]) -> Option<usvg::Tree> {
    if !is_svg(bytes) {
        return None;
    }
    let limits = tree::Limits::default();
    let budget = Arc::new(PictureBudget::default());
    let image_href_resolver = usvg::ImageHrefResolver {
        resolve_data: Box::new(move |mime, data, options| picture(mime, data, options, &budget, &limits)),
        // A linked file or web address is never read.
        resolve_string: Box::new(|_, _| None),
    };
    let options = usvg::Options { image_href_resolver, font_resolver: font_resolver(), ..Default::default() };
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

    /// Dark pixels: how much ink a drawing put down.
    fn ink(img: &image::RgbaImage) -> usize {
        img.pixels().filter(|p| p[3] > 128 && p[0] < 100).count()
    }

    fn text_svg(attrs: &str) -> Vec<u8> {
        format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="80"><text x="10" y="60" font-size="56" fill="#000" {attrs}>Hamburg</text></svg>"##).into_bytes()
    }

    #[test]
    fn text_is_drawn_in_the_apps_fonts_by_weight() {
        let regular = ink(&rasterize(&text_svg(r#"font-family="Inter""#), 400).expect("drawn"));
        assert!(regular > 500, "the text is drawn: {regular} dark pixels");
        let semibold = ink(&rasterize(&text_svg(r#"font-family="Inter" font-weight="600""#), 400).expect("drawn"));
        let bold = ink(&rasterize(&text_svg(r#"font-family="Inter" font-weight="bold""#), 400).expect("drawn"));
        assert!(regular < semibold && semibold < bold, "heavier weights pick heavier faces: {regular} < {semibold} < {bold}");
        // A family the app doesn't have, and a generic family, still draw.
        assert!(ink(&rasterize(&text_svg(r#"font-family="No Such Family, sans-serif""#), 400).expect("drawn")) > 500);
        assert!(ink(&rasterize(&text_svg(r#"font-family="serif" font-style="italic""#), 400).expect("drawn")) > 500);
    }

    fn data_url(mime: &str, bytes: &[u8]) -> String {
        let mut s = format!("data:{mime},");
        for b in bytes {
            s.push_str(&format!("%{b:02X}"));
        }
        s
    }

    fn red(format: image::ImageFormat) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img).to_rgb8().write_to(&mut std::io::Cursor::new(&mut out), format).expect("encode");
        out
    }

    fn image_svg(href: &str) -> Vec<u8> {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="20" height="10"><image x="0" y="0" width="10" height="10" xlink:href="{href}"/></svg>"#).into_bytes()
    }

    fn left_is_red(img: &image::RgbaImage) -> bool {
        let p = img.get_pixel(img.width() / 4, img.height() / 2);
        p[0] > 200 && p[1] < 60 && p[3] > 200
    }

    #[test]
    fn embedded_pictures_are_drawn() {
        for (mime, format) in
            [("image/png", image::ImageFormat::Png), ("image/jpeg", image::ImageFormat::Jpeg), ("image/bmp", image::ImageFormat::Bmp)]
        {
            let img = rasterize(&image_svg(&data_url(mime, &red(format))), 200).expect("drawn");
            assert!(left_is_red(&img), "{mime} picture drawn: {:?}", img.get_pixel(img.width() / 4, img.height() / 2));
            assert!(img.get_pixel(img.width() * 3 / 4, img.height() / 2)[3] < 20, "nothing beside it");
        }
        // An SVG inside the SVG.
        let inner = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#f00"/></svg>"##;
        assert!(left_is_red(&rasterize(&image_svg(&data_url("image/svg+xml", inner)), 200).expect("drawn")));
    }

    #[test]
    fn linked_pictures_are_never_read() {
        let path = std::env::temp_dir().join(format!("turappt-svg-link-{}.png", std::process::id()));
        std::fs::write(&path, red(image::ImageFormat::Png)).expect("write");
        let shown = path.display().to_string();
        for href in [shown.clone(), format!("file://{shown}"), "https://example.com/red.png".to_string()] {
            let img = rasterize(&image_svg(&href), 200).expect("drawn");
            assert!(!left_is_red(&img), "{href} must not be read");
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn embedded_pictures_share_a_pixel_budget() {
        // A picture claiming more pixels than one drawing may decode is left out.
        let mut huge = Vec::new();
        image::DynamicImage::new_luma8(8000, 7000).write_to(&mut std::io::Cursor::new(&mut huge), image::ImageFormat::Png).expect("encode");
        let img = rasterize(&image_svg(&data_url("image/png", &huge)), 64).expect("drawn");
        assert!(img.pixels().all(|p| p[3] == 0), "over-budget picture left out");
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
