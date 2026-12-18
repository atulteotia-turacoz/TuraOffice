use super::{Result, Session, Value, bool_or, bool_param, edit_geometry, edit_shapes, f64_param, json, require_any};

pub(super) fn crop(s: &mut Session, p: &Value) -> Result<Value> {
    let c = [f64_param(p, "left"), f64_param(p, "top"), f64_param(p, "right"), f64_param(p, "bottom")];
    edit_geometry(s, p, "picture.crop", |sh| {
        if let turappt_model::ShapeKind::Picture { fill } = &mut sh.kind {
            for (i, v) in c.iter().enumerate() {
                if let (Some(v), Some(slot)) = (v, fill.crop.get_mut(i)) {
                    *slot = v.clamp(-10.0, 0.95);
                }
            }
        }
        Ok(())
    })
}

pub(super) fn picture_adjust(s: &mut Session, p: &Value) -> Result<Value> {
    require_any(p, "picture.adjust", &["brightness", "contrast", "saturation", "grayscale", "transparency", "reset"])?;
    edit_shapes(s, p, "picture.adjust", |sh| {
        if let turappt_model::ShapeKind::Picture { fill } = &mut sh.kind {
            let a = &mut fill.adjust;
            if bool_or(p, "reset", false) {
                *a = Default::default();
            }
            if let Some(v) = f64_param(p, "brightness") {
                a.brightness = v.clamp(-1.0, 1.0);
            }
            if let Some(v) = f64_param(p, "contrast") {
                a.contrast = v.clamp(-1.0, 1.0);
            }
            if let Some(v) = f64_param(p, "saturation") {
                a.saturation = Some(v.clamp(0.0, 4.0));
            }
            if let Some(v) = bool_param(p, "grayscale") {
                a.grayscale = v;
            }
            if let Some(v) = f64_param(p, "transparency") {
                fill.alpha = Some((1.0 - v).clamp(0.0, 1.0));
            }
        }
        Ok(())
    })
}

/// A picture's original size in points: its image's own size (as inserted at 100 %), of the part
/// its crop shows. Size ▸ Relative to original picture size scales against it; `None` for
/// anything else, and for an image whose size can't be read.
pub fn original_size(doc: &turappt_model::Presentation, sh: &turappt_model::Shape) -> Option<(f64, f64)> {
    let turappt_model::ShapeKind::Picture { fill } = &sh.kind else { return None };
    let id = fill.artistic.as_ref().map_or(fill.media, |a| a.original);
    let bytes = fill.svg.and_then(|svg| doc.media(svg)).or_else(|| doc.media(id))?;
    let (w, h) = crate::cmd::insert::natural_size(&bytes.data)?;
    let [l, t, r, b] = fill.crop.map(|v| if v.is_finite() { v.clamp(-10.0, 0.99) } else { 0.0 });
    let (w, h) = (w * (1.0 - l - r).max(0.01), h * (1.0 - t - b).max(0.01));
    (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then_some((w, h))
}

/// Size ▸ Reset: a picture back to its original size (of the part its crop shows), unturned, its
/// top-left corner where it was.
pub(super) fn picture_reset_size(s: &mut Session, p: &Value) -> Result<Value> {
    let sizes: std::collections::HashMap<turappt_model::ShapeId, (f64, f64)> = {
        let st = s.doc()?;
        super::targets(s, p)?.into_iter().filter_map(|id| st.shape(id).and_then(|sh| original_size(&st.doc, sh)).map(|z| (id, z))).collect()
    };
    if sizes.is_empty() {
        return Err(super::bad("picture.resetSize", "select a picture whose size can be read"));
    }
    edit_geometry(s, p, "picture.resetSize", |sh| {
        if let (Some((w, h)), Some(x)) = (sizes.get(&sh.id), sh.xfrm.as_mut()) {
            x.w = super::clamp_side(*w);
            x.h = super::clamp_side(*h);
            x.rot = 0.0;
        }
        Ok(())
    })
}

pub(super) fn picture_reset(s: &mut Session, p: &Value) -> Result<Value> {
    edit_shapes(s, p, "picture.reset", |sh| {
        if let turappt_model::ShapeKind::Picture { fill } = &mut sh.kind {
            fill.adjust = Default::default();
            fill.crop = [0.0; 4];
            fill.alpha = None;
            if let Some(a) = fill.artistic.take() {
                fill.media = a.original;
            }
        }
        sh.effects = None;
        sh.line = None;
        Ok(())
    })
}

pub(super) fn picture_change(s: &mut Session, p: &Value) -> Result<Value> {
    let (name, bytes) = crate::cmd::insert::media_bytes(p, "picture.change")?;
    let parts = crate::cmd::insert::PictureParts::new(name, bytes, "picture.change")?;
    let (media, svg) = s.edit(|doc, _| parts.add_to(doc, "picture.change"))?;
    edit_shapes(s, p, "picture.change", |sh| {
        if let turappt_model::ShapeKind::Picture { fill } = &mut sh.kind {
            fill.media = media;
            fill.svg = svg;
            fill.crop = [0.0; 4];
            fill.artistic = None;
        }
        Ok(())
    })
}

pub(super) fn media_options(s: &mut Session, p: &Value) -> Result<Value> {
    edit_shapes(s, p, "media.options", |sh| {
        if let turappt_model::ShapeKind::Media(m) = &mut sh.kind {
            if let Some(v) = bool_param(p, "autoplay") {
                m.autoplay = v;
            }
            if let Some(v) = bool_param(p, "loop") {
                m.loop_play = v;
            }
            if let Some(v) = bool_param(p, "rewind") {
                m.rewind = v;
            }
            if let Some(v) = bool_param(p, "acrossSlides") {
                m.play_across_slides = v;
            }
            if let Some(v) = bool_param(p, "hide") {
                m.hide_while_not_playing = v;
            }
            if let Some(v) = bool_param(p, "fullScreen") {
                m.full_screen = v;
            }
            if let Some(v) = f64_param(p, "volume") {
                m.volume = v.clamp(0.0, 1.0);
            }
            let ms = |k: &str| p.get(k).and_then(Value::as_u64).map(|v| v.min(u32::MAX as u64) as u32);
            if let Some(v) = ms("trimStart") {
                m.trim_start_ms = v;
            }
            if let Some(v) = ms("trimEnd") {
                m.trim_end_ms = v;
            }
            if let Some(v) = ms("fadeIn") {
                m.fade_in_ms = v;
            }
            if let Some(v) = ms("fadeOut") {
                m.fade_out_ms = v;
            }
        }
        Ok(())
    })?;
    Ok(json!({}))
}
