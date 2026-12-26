//! Pictures in headers and footers (`&G`). A sheet's header and footer pictures are a VML drawing
//! of their own, named by the sheet's `<legacyDrawingHF r:id>`: one picture shape per section,
//! named for it (`LH`, `CH`, `RH` in the header, `LF`, `CF`, `RF` in the footer, with `FIRST` or
//! `EVEN` after for the first-page and even-page pairs), sized in points and showing an image part
//! through `<v:imagedata o:relid>`.
//!
//! A drawing that holds anything else (another shape, a picture of a kind that can't be read) is
//! left to pass-through, which keeps it unchanged.

use std::fmt::Write as _;
use std::sync::Arc;

use turaexcel_model::{HfPicture, Sheet};

use crate::package::Rel;
use crate::read::Ctx;
use crate::write::{Out, Rels};
use crate::xml::El;

/// Most bytes of one header or footer picture read from a file.
const MAX_PICTURE_BYTES: usize = 16 * 1024 * 1024;

/// Reads the header and footer pictures of the sheet whose root element is `root` into
/// `sheet.print.hf_pictures`. False, with nothing read, when there are none or the drawing holds
/// something they can't stand for (pass-through then keeps it).
pub fn read(cx: &mut Ctx<'_>, root: &El, rels: &[Rel], sheet: &mut Sheet) -> bool {
    let Some(id) = root.child("legacyDrawingHF").and_then(|e| e.attr("id")) else { return false };
    if root.child("legacyDrawing").and_then(|e| e.attr("id")) == Some(id) {
        return false;
    }
    let Some(rel) = rels.iter().find(|r| r.id == id && r.kind == "vmlDrawing" && !r.external) else { return false };
    let Some(bytes) = cx.pkg.read(&rel.target).ok().flatten() else { return false };
    let xml = crate::controls::vml_as_xml(&String::from_utf8_lossy(&crate::xml::to_utf8(&bytes)));
    let Ok(vml) = crate::xml::parse(xml.as_bytes()) else { return false };
    let Ok(vml_rels) = cx.pkg.rels(&rel.target) else { return false };
    let mut pictures = vec![];
    for e in &vml.children {
        match e.name.as_str() {
            "shapelayout" | "shapetype" => {}
            "shape" => match picture(cx, e, &vml_rels) {
                Some(p) if !pictures.iter().any(|q: &HfPicture| (q.page, q.footer, q.section) == (p.page, p.footer, p.section)) => pictures.push(p),
                _ => return false,
            },
            _ => return false,
        }
    }
    if pictures.is_empty() {
        return false;
    }
    sheet.print.hf_pictures = pictures;
    true
}

/// One picture shape: its section from its name, its size from its style, its image.
fn picture(cx: &mut Ctx<'_>, shape: &El, rels: &[Rel]) -> Option<HfPicture> {
    let (page, footer, section) = HfPicture::parse_shape_name(shape.attr("id")?)?;
    let image = shape.child("imagedata")?;
    let rel = rels.iter().find(|r| Some(r.id.as_str()) == image.attr("relid") && r.kind == "image" && !r.external)?;
    let data = cx.pkg.read(&rel.target).ok().flatten().filter(|d| !d.is_empty() && d.len() <= MAX_PICTURE_BYTES)?;
    let mime = mime_of(&data)?;
    let style = shape.attr("style").unwrap_or("");
    let width = style_points(style, "width")?;
    let height = style_points(style, "height")?;
    let title = image.attr("title").unwrap_or("").chars().take(255).collect();
    Some(HfPicture { page, footer, section, data: Arc::new(data), mime: mime.into(), width, height, title })
}

/// The kinds of picture that print and show: PNG, JPEG, GIF and BMP.
fn mime_of(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG") {
        Some("image/png")
    } else if data.starts_with(&[0xFF, 0xD8]) {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF8") {
        Some("image/gif")
    } else if data.starts_with(b"BM") {
        Some("image/bmp")
    } else {
        None
    }
}

/// A length of a VML style (`width:96pt;height:48pt`) in points: `pt`, `in`, `cm`, `mm`, `px` (at
/// 96 to the inch) or a bare number of pixels.
fn style_points(style: &str, key: &str) -> Option<f32> {
    let value = style.split(';').filter_map(|d| d.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case(key))?.1.trim().to_ascii_lowercase();
    let (number, factor) = [("pt", 1.0), ("in", 72.0), ("cm", 72.0 / 2.54), ("mm", 72.0 / 25.4), ("px", 0.75)]
        .iter()
        .find_map(|(unit, f)| value.strip_suffix(unit).map(|n| (n.trim().to_string(), *f)))
        .unwrap_or((value.clone(), 0.75));
    let v = number.parse::<f32>().ok()? * factor;
    (v.is_finite() && v > 0.0).then_some(v.min(22.0 * 72.0))
}

/// Writes the sheet's header and footer pictures as a VML drawing with its images, and returns
/// the `<legacyDrawingHF>` element that names it, or nothing when the sheet has none.
/// `block` is the drawing's shape number block (`o:idmap`).
pub fn write(sheet: &Sheet, block: u64, rels: &mut Rels, out: &mut Out) -> String {
    let pictures = &sheet.print.hf_pictures;
    if pictures.is_empty() {
        return String::new();
    }
    out.vmls += 1;
    let v = out.vmls;
    out.default_type("vml", "application/vnd.openxmlformats-officedocument.vmlDrawing");
    let mut vrels = Rels::default();
    let mut shapes = String::new();
    for (k, p) in pictures.iter().enumerate() {
        let ext = crate::drawing::image_ext(&p.mime, &p.data);
        out.default_type(ext, crate::drawing::image_content_type(ext));
        let file = out.image_part(ext, &p.data);
        let rid = vrels.add("image", &format!("../media/{file}"));
        let number = block.saturating_mul(1024).saturating_add(1).saturating_add(k as u64);
        let _ = write!(
            shapes,
            "<v:shape id=\"{}\" o:spid=\"_x0000_s{number}\" type=\"#_x0000_t75\" style=\"position:absolute;margin-left:0;margin-top:0;width:{}pt;height:{}pt;z-index:{}\"><v:imagedata o:relid=\"{rid}\" o:title=\"{}\"/><o:lock v:ext=\"edit\" rotation=\"t\"/></v:shape>",
            p.shape_name(),
            points(p.width),
            points(p.height),
            k + 1,
            crate::xml::esc_attr(&p.title),
        );
    }
    let xml = format!(
        "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\"><o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"{block}\"/></o:shapelayout>{PICTURE_TYPE}{shapes}</xml>"
    );
    let name = format!("xl/drawings/vmlDrawing{v}.vml");
    out.part(&name, None, xml.into_bytes());
    out.part(&crate::passthrough::rels_part_name(&name), None, vrels.xml().into_bytes());
    let rid = rels.add("vmlDrawing", &format!("../drawings/vmlDrawing{v}.vml"));
    format!("<legacyDrawingHF xmlns:r=\"{}\" r:id=\"{rid}\"/>", crate::write::NS_REL)
}

/// A length in points as VML writes it, to two decimals at most.
fn points(v: f32) -> String {
    let v = if v.is_finite() { v.clamp(0.75, 22.0 * 72.0) } else { 72.0 };
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The VML shape type of a picture (shape type 75, a frame for an image).
const PICTURE_TYPE: &str = "<v:shapetype id=\"_x0000_t75\" coordsize=\"21600,21600\" o:spt=\"75\" o:preferrelative=\"t\" path=\"m@4@5l@4@11@9@11@9@5xe\" filled=\"f\" stroked=\"f\"><v:stroke joinstyle=\"miter\"/><v:formulas><v:f eqn=\"if lineDrawn pixelLineWidth 0\"/><v:f eqn=\"sum @0 1 0\"/><v:f eqn=\"sum 0 0 @1\"/><v:f eqn=\"prod @2 1 2\"/><v:f eqn=\"prod @3 21600 pixelWidth\"/><v:f eqn=\"prod @3 21600 pixelHeight\"/><v:f eqn=\"sum @0 0 1\"/><v:f eqn=\"prod @6 1 2\"/><v:f eqn=\"prod @7 21600 pixelWidth\"/><v:f eqn=\"sum @8 21600 0\"/><v:f eqn=\"prod @7 21600 pixelHeight\"/><v:f eqn=\"sum @10 21600 0\"/></v:formulas><v:path o:extrusionok=\"f\" gradientshapeok=\"t\" o:connecttype=\"rect\"/><o:lock v:ext=\"edit\" aspectratio=\"t\"/></v:shapetype>";
