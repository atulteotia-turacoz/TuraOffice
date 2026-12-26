//! Header and footer pictures in Page Layout view: decoded once into a texture and drawn at their
//! place on each page.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex, Weak};

use egui::{Color32, Painter, Rect, Stroke, StrokeKind, TextureHandle, pos2};
use turaexcel_engine::model::HfPicture;

/// Most encoded bytes of a picture decoded for the view.
const MAX_ENCODED: usize = 16 * 1024 * 1024;
/// Largest side a picture is decoded at.
const MAX_SIDE: u32 = 2048;
/// Pictures kept decoded; past it the cache starts again.
const MAX_ENTRIES: usize = 64;

/// Textures by picture bytes (the shared allocation is their identity: an undo step shares it).
type Textures = Arc<Mutex<HashMap<usize, (Weak<Vec<u8>>, Option<TextureHandle>)>>>;

/// Draws `pic` into `rect`, or a grey frame while it can't be shown.
pub fn paint(ctx: &egui::Context, p: &Painter, pic: &HfPicture, rect: Rect) {
    if !rect.is_positive() || !rect.is_finite() {
        return;
    }
    match texture(ctx, pic) {
        Some(t) => {
            p.image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(160)), StrokeKind::Inside);
        }
    }
}

fn texture(ctx: &egui::Context, pic: &HfPicture) -> Option<TextureHandle> {
    let cache: Textures = ctx.data_mut(|d| d.get_temp_mut_or_default::<Textures>(egui::Id::unique("turaexcel.hf_pictures")).clone());
    let mut map = cache.lock().ok()?;
    let key = Arc::as_ptr(&pic.data) as usize;
    if let Some((_, t)) = map.get(&key).filter(|(w, _)| w.strong_count() > 0) {
        return t.clone();
    }
    map.retain(|_, (w, _)| w.strong_count() > 0);
    if map.len() >= MAX_ENTRIES {
        map.clear();
    }
    let t = decode(&pic.data).map(|image| ctx.load_texture("header picture", image, egui::TextureOptions::LINEAR));
    map.insert(key, (Arc::downgrade(&pic.data), t.clone()));
    t
}

fn decode(data: &[u8]) -> Option<egui::ColorImage> {
    if data.len() > MAX_ENCODED {
        return None;
    }
    let mut reader = image::ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let rgba = reader.decode().ok()?.thumbnail(MAX_SIDE, MAX_SIDE).into_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}
