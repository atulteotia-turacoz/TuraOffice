//! Making templates: the template builder (`template.build`: a name, the client, colours, fonts,
//! a logo, the title background, footer, confidentiality line, slide numbers, date and the
//! layouts become a real slide master, layouts and theme) and "Make a template from this
//! presentation" (`template.fromPresentation`: the masters, layouts and theme of the active
//! presentation without its content). Both start a new untitled presentation that is the
//! template; File › Save as Template writes it as .potx, or `path` writes it at once.

use std::sync::Arc;

use serde_json::{Value, json};
use turappt_color::{ColorTransform, Rgba, SchemeSlot};
use turappt_model::style::{ColorRef, Fill, PictureFill};
use turappt_model::text::{Paragraph, RunProps};
use turappt_model::{Background, LayoutType, PhType, Presentation, Shape, ShapeId, ShapeKind, Size, Xfrm, defaults};

use super::{CommandSpec, always, bad, bool_or, cmd, has_doc, str_param};
use crate::{DocState, EngineError, Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(noundo "template.build", "Template Builder", ["Design"], None,
            "{name, client?, colors?: {dk1, lt1, dk2, lt2, accent1…accent6, hlink, folHlink} (hex RRGGBB; missing ones come from the default theme), headingFont?, bodyFont?, logo?: {data: base64 PNG/JPEG | path, placement?: topLeft|topRight|bottomLeft|bottomRight (default topRight), onTitle?: bool (default true)}, titleBackground?: hex, footer?: text, confidentiality?: text, slideNumbers?: bool, date?: bool, layouts?: [title|titleAndContent|sectionHeader|twoContent|comparison|titleOnly|blank|contentWithCaption|pictureWithCaption] (default all), size?: [w,h] pt, sampleSlides?: bool (a slide per layout), dryRun?: bool (only the checks and preview), preview?: bool (PNG pictures of the title and content layouts, base64), path?: .potx to write} → {document?, layouts, warnings: [text], fonts: [{font, role, installed, fallback}], contrast: [{pair, ratio, ok}], preview?, path?}",
            always, build),
        cmd!(noundo "template.fromPresentation", "Make a Template from This Presentation", ["Design"], None,
            "{master?: index (keep only that slide master and its layouts; default every master), keepSlides?: n (default 0: no slides; else the first n kept as samples), clearSlides?: bool (default true: kept slides lose their text and their own shapes, so they show the layouts), name?: the template's title, path?: .potx to write} → {document, layouts, masters, slides, removedMedia, path?} (a new untitled presentation with the active presentation's masters, layouts and theme, without its slides' content, notes, comments and document properties)",
            has_doc, from_presentation),
    ]
}

/// The layouts the builder can make, by parameter name.
pub const LAYOUTS: &[(&str, LayoutType)] = &[
    ("title", LayoutType::Title),
    ("titleAndContent", LayoutType::TitleAndContent),
    ("sectionHeader", LayoutType::SectionHeader),
    ("twoContent", LayoutType::TwoContent),
    ("comparison", LayoutType::Comparison),
    ("titleOnly", LayoutType::TitleOnly),
    ("blank", LayoutType::Blank),
    ("contentWithCaption", LayoutType::ContentWithCaption),
    ("pictureWithCaption", LayoutType::PictureWithCaption),
];

/// The colour slots in [`turappt_color::ColorScheme`] order, by parameter name.
pub const COLOR_SLOTS: &[(&str, SchemeSlot)] = &[
    ("dk1", SchemeSlot::Dk1),
    ("lt1", SchemeSlot::Lt1),
    ("dk2", SchemeSlot::Dk2),
    ("lt2", SchemeSlot::Lt2),
    ("accent1", SchemeSlot::Accent1),
    ("accent2", SchemeSlot::Accent2),
    ("accent3", SchemeSlot::Accent3),
    ("accent4", SchemeSlot::Accent4),
    ("accent5", SchemeSlot::Accent5),
    ("accent6", SchemeSlot::Accent6),
    ("hlink", SchemeSlot::Hlink),
    ("folHlink", SchemeSlot::FolHlink),
];

/// Families tried, in order, for a font that isn't installed.
const FALLBACKS: &[&str] = &["Arial", "Helvetica", "Liberation Sans", "Noto Sans", "DejaVu Sans", "Carlito", "Inter"];

/// WCAG relative luminance of `c`.
pub fn luminance(c: Rgba) -> f64 {
    let lin = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// WCAG contrast ratio of two colours (1 to 21).
pub fn contrast(a: Rgba, b: Rgba) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Where the logo goes on the master.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

struct Logo {
    bytes: Vec<u8>,
    content_type: &'static str,
    width: u32,
    height: u32,
    corner: Corner,
    on_title: bool,
}

/// What `template.build` was asked for.
struct Spec {
    name: String,
    client: String,
    colors: [Rgba; 12],
    heading: String,
    body: String,
    logo: Option<Logo>,
    title_background: Option<Rgba>,
    footer: String,
    confidentiality: String,
    slide_numbers: bool,
    date: bool,
    layouts: Vec<LayoutType>,
    size: Size,
    sample_slides: bool,
}

fn text(p: &Value, key: &str) -> String {
    str_param(p, key).map(str::trim).unwrap_or_default().to_string()
}

fn color(p: &Value, key: &str) -> Result<Option<Rgba>> {
    match str_param(p, key).map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => {
            Rgba::from_hex(s).map(|c| Some(c.with_alpha(255))).ok_or_else(|| bad("template.build", format!("`{key}` is not a colour (RRGGBB)")))
        }
    }
}

fn logo(p: &Value) -> Result<Option<Logo>> {
    let Some(l) = p.get("logo").filter(|l| !l.is_null()) else { return Ok(None) };
    let bytes = if let Some(data) = str_param(l, "data") {
        super::base64_decode(data).ok_or_else(|| bad("template.build", "the logo's `data` is not base64"))?
    } else if let Some(path) = str_param(l, "path") {
        crate::io::read_file(path).map_err(EngineError::Other)?
    } else {
        return Err(bad("template.build", "the logo needs `data` or `path`"));
    };
    let content_type = if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else {
        return Err(bad("template.build", "the logo must be a PNG or JPEG picture"));
    };
    let image = turappt_render::decode_image(&bytes).ok_or_else(|| bad("template.build", "the logo picture can't be read"))?;
    let corner = match str_param(l, "placement").unwrap_or("topRight") {
        "topLeft" => Corner::TopLeft,
        "topRight" => Corner::TopRight,
        "bottomLeft" => Corner::BottomLeft,
        "bottomRight" => Corner::BottomRight,
        other => return Err(bad("template.build", format!("unknown logo placement `{other}`"))),
    };
    Ok(Some(Logo { bytes, content_type, width: image.width(), height: image.height(), corner, on_title: bool_or(l, "onTitle", true) }))
}

fn spec(p: &Value) -> Result<Spec> {
    let name = text(p, "name");
    if name.is_empty() {
        return Err(bad("template.build", "missing `name`"));
    }
    let base = turappt_model::Theme::default();
    let mut colors = base.colors.colors;
    if let Some(c) = p.get("colors").filter(|c| !c.is_null()) {
        if !c.is_object() {
            return Err(bad("template.build", "`colors` is an object of hex colours"));
        }
        for (i, (key, _)) in COLOR_SLOTS.iter().enumerate() {
            if let Some(v) = color(c, key)?
                && let Some(slot) = colors.get_mut(i)
            {
                *slot = v;
            }
        }
    }
    let layouts = match p.get("layouts").and_then(Value::as_array) {
        None => LAYOUTS.iter().map(|(_, k)| *k).collect(),
        Some(list) => {
            let mut out = Vec::new();
            for v in list {
                let n = v.as_str().unwrap_or_default();
                let kind =
                    LAYOUTS.iter().find(|(k, _)| *k == n).map(|(_, k)| *k).ok_or_else(|| bad("template.build", format!("unknown layout `{n}`")))?;
                if !out.contains(&kind) {
                    out.push(kind);
                }
            }
            if out.is_empty() {
                return Err(bad("template.build", "choose at least one layout"));
            }
            out
        }
    };
    Ok(Spec {
        client: text(p, "client"),
        colors,
        heading: Some(text(p, "headingFont")).filter(|f| !f.is_empty()).unwrap_or_else(|| base.fonts.major.latin.clone()),
        body: Some(text(p, "bodyFont")).filter(|f| !f.is_empty()).unwrap_or_else(|| base.fonts.minor.latin.clone()),
        logo: logo(p)?,
        title_background: color(p, "titleBackground")?,
        footer: text(p, "footer"),
        confidentiality: text(p, "confidentiality"),
        slide_numbers: bool_or(p, "slideNumbers", true),
        date: bool_or(p, "date", false),
        layouts,
        size: super::file::slide_size(p),
        sample_slides: bool_or(p, "sampleSlides", false),
        name,
    })
}

/// The contrast checks: (pair, ratio, needed).
fn contrast_checks(sp: &Spec) -> Vec<(String, f64, f64)> {
    let c = |slot: SchemeSlot| sp.colors[COLOR_SLOTS.iter().position(|(_, s)| *s == slot).unwrap_or(0)];
    let mut out = vec![
        ("text (dk1) on background (lt1)".to_string(), contrast(c(SchemeSlot::Dk1), c(SchemeSlot::Lt1)), 4.5),
        ("dk2 on lt2".to_string(), contrast(c(SchemeSlot::Dk2), c(SchemeSlot::Lt2)), 4.5),
    ];
    for (i, slot) in [SchemeSlot::Accent1, SchemeSlot::Accent2, SchemeSlot::Accent3, SchemeSlot::Accent4, SchemeSlot::Accent5, SchemeSlot::Accent6]
        .iter()
        .enumerate()
    {
        out.push((format!("accent {} on background (lt1)", i + 1), contrast(c(*slot), c(SchemeSlot::Lt1)), 3.0));
    }
    if let Some(bg) = sp.title_background {
        let fg = title_text_color(sp, bg);
        out.push(("title text on the title background".to_string(), contrast(fg, bg), 4.5));
    }
    out
}

/// The title slide's text colour on background `bg`: the light colour on a dark background.
fn title_text_color(sp: &Spec, bg: Rgba) -> Rgba {
    if title_is_dark(bg) { sp.colors[1] } else { sp.colors[0] }
}

fn title_is_dark(bg: Rgba) -> bool {
    luminance(bg) < 0.25
}

/// Whether `family` is installed or bundled, and what stands in for it when not.
fn font_check(family: &str) -> (bool, Option<String>) {
    let db = turappt_fonts::FontDb::global();
    if db.has_family(family) {
        return (true, None);
    }
    (false, FALLBACKS.iter().find(|f| db.has_family(f)).map(|f| (*f).to_string()))
}

/// A swapped colour map for a dark layout: light text on the dark background.
fn dark_map() -> Vec<(String, String)> {
    [("bg1", "dk1"), ("tx1", "lt1"), ("bg2", "dk2"), ("tx2", "lt2")]
        .iter()
        .map(|(a, b)| ((*a).to_string(), (*b).to_string()))
        .chain(
            ["accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"]
                .iter()
                .map(|a| ((*a).to_string(), (*a).to_string())),
        )
        .collect()
}

fn small_text_box(id: ShapeId, name: &str, rect: Xfrm, text: &str, size: f64, align: turappt_model::text::Align) -> Shape {
    let mut shape = super::insert::new_text_box(rect, text);
    shape.id = id;
    shape.name = name.into();
    if let Some(body) = shape.text.as_mut() {
        body.body.autofit = None;
        body.body.anchor = Some(turappt_model::text::Anchor::Middle);
        for para in &mut body.paragraphs {
            para.props.align = Some(align);
            for run in &mut para.runs {
                run.props = RunProps {
                    size: Some(size),
                    fill: Some(Fill::solid(ColorRef::scheme(SchemeSlot::Tx1).with(ColorTransform::Tint(75000)))),
                    ..Default::default()
                };
            }
        }
    }
    shape
}

/// The presentation `sp` describes.
fn make(sp: &Spec) -> Result<Presentation> {
    let mut theme =
        turappt_model::Theme { name: sp.name.clone(), colors: turappt_color::ColorScheme::new(sp.name.clone(), sp.colors), ..Default::default() };
    theme.fonts.name = sp.name.clone();
    theme.fonts.major.latin = sp.heading.clone();
    theme.fonts.minor.latin = sp.body.clone();
    let mut p = defaults::blank_presentation(sp.size, theme, false);
    p.props.title = sp.name.clone();
    p.props.category = sp.client.clone();
    p.header_footer.footer = !sp.footer.is_empty();
    p.header_footer.footer_text = sp.footer.clone();
    p.header_footer.slide_number = sp.slide_numbers;
    p.header_footer.date = sp.date;
    let (w, h) = (sp.size.width, sp.size.height);
    let (sx, sy) = (w / 960.0, h / 540.0);
    let logo_media = match &sp.logo {
        Some(l) => Some(
            p.add_media(if l.content_type == "image/png" { "logo.png" } else { "logo.jpeg" }, l.content_type, l.bytes.clone())
                .ok_or_else(|| EngineError::Other("The presentation has no room for the logo.".into()))?,
        ),
        None => None,
    };
    let mut extra: Vec<Shape> = Vec::new();
    if let (Some(l), Some(media)) = (&sp.logo, logo_media) {
        let lh = 40.0 * sy;
        let lw = (lh * f64::from(l.width) / f64::from(l.height.max(1))).min(w * 0.22);
        let lh = lw * f64::from(l.height.max(1)) / f64::from(l.width.max(1));
        let margin = 18.0 * sx;
        let x = if matches!(l.corner, Corner::TopLeft | Corner::BottomLeft) { margin } else { w - margin - lw };
        let y = if matches!(l.corner, Corner::TopLeft | Corner::TopRight) { margin * 0.8 } else { h - margin * 0.8 - lh - 28.0 * sy };
        let id = ShapeId(p.alloc_id().ok_or_else(|| EngineError::Other("The presentation has no room for the logo.".into()))?);
        extra.push(Shape {
            id,
            name: "Logo".into(),
            xfrm: Some(Xfrm::new(x, y, lw, lh)),
            kind: ShapeKind::Picture { fill: PictureFill { media, ..Default::default() } },
            ..Default::default()
        });
    }
    if !sp.confidentiality.is_empty() {
        let id = ShapeId(p.alloc_id().ok_or_else(|| EngineError::Other("The presentation has no room for more shapes.".into()))?);
        extra.push(small_text_box(
            id,
            "Confidentiality",
            Xfrm::new(60.0 * sx, h - 13.0 * sy, w - 120.0 * sx, 12.0 * sy),
            &sp.confidentiality,
            8.0,
            turappt_model::text::Align::Center,
        ));
    }
    let title_dark = sp.title_background.is_some_and(title_is_dark);
    let master = Arc::make_mut(p.masters.first_mut().ok_or_else(|| EngineError::Other("no slide master".into()))?);
    master.name = sp.name.clone();
    master.shapes.extend(extra);
    master.layouts.retain(|l| sp.layouts.contains(&l.kind));
    let footer = sp.footer.clone();
    let set_footer = |shapes: &mut Vec<Shape>| {
        for s in shapes.iter_mut().filter(|s| s.ph_type() == Some(PhType::Footer)) {
            if let Some(t) = s.text.as_mut() {
                t.paragraphs = if footer.is_empty() { Vec::new() } else { vec![Paragraph::new(&footer)] };
            }
        }
    };
    set_footer(&mut master.shapes);
    for layout in &mut master.layouts {
        set_footer(&mut layout.shapes);
        if layout.kind == LayoutType::Title {
            if let Some(bg) = sp.title_background {
                layout.background = Some(Background::Fill { fill: Fill::solid(ColorRef::rgb(bg)) });
                if title_dark {
                    layout.color_map = Some(dark_map());
                }
            }
            if sp.logo.as_ref().is_some_and(|l| !l.on_title) {
                layout.show_master_shapes = false;
            }
        }
    }
    if master.layouts.is_empty() {
        return Err(bad("template.build", "choose at least one layout"));
    }
    if sp.sample_slides {
        let ids: Vec<_> = p.masters.first().map(|m| m.layouts.iter().map(|l| l.id).collect()).unwrap_or_default();
        for id in ids {
            let slide = defaults::new_slide(&mut p, id).ok_or_else(|| EngineError::Other("The presentation has no room for more slides.".into()))?;
            p.slides.push(Arc::new(slide));
        }
    }
    Ok(p)
}

/// A picture of a slide on layout `kind` (or the first layout), base64 PNG.
fn layout_preview(p: &Presentation, kind: LayoutType) -> Option<String> {
    let mut copy = p.clone();
    copy.slides.clear();
    let master = copy.masters.first()?;
    let layout = master.layouts.iter().find(|l| l.kind == kind).or_else(|| master.layouts.first())?.id;
    let slide = defaults::new_slide(&mut copy, layout)?;
    copy.slides.push(Arc::new(slide));
    let (png, _, _) = super::file::render_png(&copy, 0, 320.0 / copy.slide_size.width.max(1.0), true);
    Some(super::base64_encode(&png))
}

/// Writes `p` as a .potx at `path`.
fn write_template(p: &Presentation, path: &str) -> Result<()> {
    if !super::file::is_template_path(path) {
        return Err(EngineError::Other(format!("{path}: a template is saved as .potx")));
    }
    let bytes = turappt_pptx::export_as(p, "potx").map_err(|e| EngineError::Other(e.to_string()))?;
    crate::io::write_file(path, &bytes).map_err(EngineError::Other)
}

fn adopt(s: &mut Session, p: Presentation, title: &str) -> usize {
    crate::fonts::install_embedded_fonts(&p);
    let missing = crate::fonts::missing_fonts(&p);
    let title = if title.is_empty() { s.next_untitled() } else { title.to_string() };
    let mut st = DocState::new(p, None, title);
    st.missing_fonts = missing;
    s.add_document(st)
}

fn build(s: &mut Session, p: &Value) -> Result<Value> {
    let sp = spec(p)?;
    let checks = contrast_checks(&sp);
    let mut warnings: Vec<String> = Vec::new();
    for (pair, ratio, needed) in &checks {
        if ratio < needed {
            warnings.push(format!("Low contrast: {pair} is {ratio:.1}:1; at least {needed}:1 is needed to read it easily."));
        }
    }
    let mut fonts = Vec::new();
    for (role, family) in [("heading", &sp.heading), ("body", &sp.body)] {
        let (installed, fallback) = font_check(family);
        if !installed {
            warnings.push(match &fallback {
                Some(f) => format!("The {role} font {family} isn't installed here: {f} stands in for it until it is."),
                None => format!("The {role} font {family} isn't installed here."),
            });
        }
        fonts.push(json!({"font": family, "role": role, "installed": installed, "fallback": fallback}));
    }
    let deck = make(&sp)?;
    let layouts: Vec<String> = deck.masters.first().map(|m| m.layouts.iter().map(|l| l.name.clone()).collect()).unwrap_or_default();
    let mut out = json!({
        "layouts": layouts,
        "warnings": warnings,
        "fonts": fonts,
        "contrast": checks.iter().map(|(pair, ratio, needed)| json!({"pair": pair, "ratio": (ratio * 10.0).round() / 10.0, "ok": ratio >= needed})).collect::<Vec<_>>(),
    });
    if bool_or(p, "preview", false) {
        out["preview"] = json!([layout_preview(&deck, LayoutType::Title), layout_preview(&deck, LayoutType::TitleAndContent)]);
    }
    if bool_or(p, "dryRun", false) {
        return Ok(out);
    }
    if let Some(path) = str_param(p, "path").filter(|x| !x.trim().is_empty()) {
        write_template(&deck, path)?;
        out["path"] = json!(path);
    }
    out["document"] = json!(adopt(s, deck, ""));
    Ok(out)
}

/// The active presentation's masters, layouts and theme, without its content.
fn template_of(doc: &Presentation, master: Option<usize>, keep: usize, clear: bool, name: &str) -> (Presentation, usize) {
    let mut p = doc.clone();
    if let Some(m) = master.and_then(|i| p.masters.get(i).cloned()) {
        let layouts: Vec<_> = m.layouts.iter().map(|l| l.id).collect();
        p.masters = vec![m];
        p.slides.retain(|s| layouts.contains(&s.layout));
    }
    p.slides.truncate(keep);
    for slide in &mut p.slides {
        let slide = Arc::make_mut(slide);
        slide.comments.clear();
        slide.notes = Default::default();
        slide.has_notes_slide = false;
        slide.animations.clear();
        if clear {
            slide.shapes.retain(|sh| sh.ph.is_some());
            for sh in &mut slide.shapes {
                if let Some(t) = sh.text.as_mut() {
                    t.paragraphs.clear();
                }
                if matches!(sh.kind, ShapeKind::Picture { .. } | ShapeKind::Table(_) | ShapeKind::Chart(_) | ShapeKind::Media(_)) {
                    sh.kind = ShapeKind::Shape;
                }
            }
        }
    }
    p.sections.clear();
    p.custom_shows.clear();
    p.tags.clear();
    p.kept_parts.clear();
    p.props = turappt_model::Properties { title: name.to_string(), ..Default::default() };
    let used = crate::media_refs::presentation_media(&p);
    let before = p.media.len();
    p.media.retain(|m| used.contains(&m.id));
    let removed = before - p.media.len();
    (p, removed)
}

fn from_presentation(s: &mut Session, p: &Value) -> Result<Value> {
    let keep = p.get("keepSlides").and_then(Value::as_u64).map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX));
    let clear = bool_or(p, "clearSlides", true);
    let name = text(p, "name");
    let doc = s.doc()?.doc.clone();
    let master = match p.get("master").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => {
            let i = v.as_u64().and_then(|n| usize::try_from(n).ok()).filter(|i| *i < doc.masters.len());
            Some(i.ok_or_else(|| bad("template.fromPresentation", format!("`master` is 0 to {}", doc.masters.len().saturating_sub(1))))?)
        }
    };
    let (deck, removed) = template_of(&doc, master, keep, clear, &name);
    let mut out = json!({
        "masters": deck.masters.len(),
        "layouts": deck.masters.iter().map(|m| m.layouts.len()).sum::<usize>(),
        "slides": deck.slides.len(),
        "removedMedia": removed,
    });
    if let Some(path) = str_param(p, "path").filter(|x| !x.trim().is_empty()) {
        write_template(&deck, path)?;
        out["path"] = json!(path);
    }
    out["document"] = json!(adopt(s, deck, &name));
    Ok(out)
}

#[cfg(test)]
mod tests;
