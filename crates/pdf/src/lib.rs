//! PDF export.
//!
//! Each slide is drawn by the TuraPPT renderer as vector paths, gradients and pictures (so the PDF
//! stays sharp at any zoom); effects that exist only as pixels (shadows, glows, soft edges) are
//! pictures at print resolution, and a slide the vector form can't hold is drawn whole at print
//! resolution. It is overlaid with an invisible layer of real text from the text
//! layout engine with embedded font subsets, so the text can be searched, selected and copied.
//! Hyperlinks and shape actions become link annotations, slide titles become bookmarks.
//!
//! Layouts: one slide per page, notes pages (slide above its speaker notes), handouts (1, 2, 3,
//! 4, 6 or 9 slides per page) and the outline (titles and body text, no pictures).

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

use std::collections::HashMap;

use craft_pdf::write::{self, Metadata, Writer, backend as krilla};

use krilla::action::{Action, LinkAction};
use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::destination::XyzDestination;
use krilla::geom::{Point, Size, Transform};
use krilla::image::Image;
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::Fill;
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph, TextDirection};
use kurbo::{Affine, Rect};
use serde::{Deserialize, Serialize};
use turappt_fonts::FontDb;
use turappt_model::Presentation;
use turappt_model::text::{Action as ClickAction, safe_url};
use turappt_render::{PlacedText, RenderOpts};

mod bw;
mod vector;

pub use bw::pure_black_and_white;

#[derive(Debug, thiserror::Error)]
pub enum PdfError {
    #[error("nothing to export (no slides in range)")]
    NoPages,
    #[error("PDF writer: {0}")]
    Write(String),
}

impl From<write::WriteError> for PdfError {
    fn from(error: write::WriteError) -> Self {
        Self::Write(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, PdfError>;

/// What each page shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PageLayout {
    /// One slide per page at the slide size.
    #[default]
    Slides,
    /// Portrait page: the slide above its notes.
    Notes,
    /// Portrait page with `per_page` slides (1, 2, 3, 4, 6 or 9).
    Handouts { per_page: u8 },
    /// The slides' titles and body text (as Outline view shows them, no pictures), flowing from
    /// page to page on the chosen paper.
    Outline,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PdfOptions {
    pub layout: PageLayout,
    /// Raster resolution of slide artwork (dots per inch), lowered for a slide whose raster would pass 64M pixels.
    pub dpi: f64,
    /// Slide indices to export (0-based); `None` = all.
    pub slides: Option<Vec<usize>>,
    pub include_hidden: bool,
    /// Invisible real-text layer (search, select, copy).
    pub text_layer: bool,
    /// Thin frame around each slide (notes/handouts).
    pub frame_slides: bool,
    /// Document title (defaults to the presentation title).
    pub title: Option<String>,
    /// Handout/notes page size in points (default US Letter portrait; see [`paper_size`]).
    pub paper: (f64, f64),
    /// Slides in shades of grey (the Print page's Grayscale), weighed as PowerPoint weighs colours.
    pub grayscale: bool,
    /// Slide artwork as vector graphics where it can be (`false`: every slide a picture at `dpi`).
    pub vector: bool,
    /// Print › Pure Black and White: black text and lines, white fills and backgrounds, pictures
    /// in grey (see [`pure_black_and_white`]).
    pub black_and_white: bool,
    /// Print Comments: after each page, a page (or more) listing the comments on its slides.
    pub comments: bool,
    /// Scale to Fit Paper: full-page slides go on `paper`, as large as fits inside its margins,
    /// instead of on a page the slide's own size.
    pub scale_to_fit: bool,
}

impl Default for PdfOptions {
    fn default() -> Self {
        PdfOptions {
            layout: PageLayout::Slides,
            dpi: 200.0,
            slides: None,
            include_hidden: false,
            text_layer: true,
            frame_slides: true,
            title: None,
            paper: (612.0, 792.0),
            grayscale: false,
            vector: true,
            black_and_white: false,
            comments: false,
            scale_to_fit: false,
        }
    }
}

/// The margin round a full-page slide scaled to fit the paper (points): a printer's usual
/// unprintable edge.
pub const FIT_MARGIN: f64 = 18.0;

/// The page a full-page slide prints on: the slide's own size, or `opts.paper` when the slides
/// are scaled to fit it.
pub fn slide_page_size(pres: &Presentation, opts: &PdfOptions) -> (f64, f64) {
    if opts.scale_to_fit { opts.paper } else { (pres.slide_size.width.max(1.0), pres.slide_size.height.max(1.0)) }
}

/// Where a full-page slide sits on its page: the whole page, or centred on the paper as large as
/// fits within [`FIT_MARGIN`] when the slides are scaled to fit.
pub fn slide_box(pres: &Presentation, opts: &PdfOptions) -> Rect {
    let (sw, sh) = (pres.slide_size.width.max(1.0), pres.slide_size.height.max(1.0));
    if !opts.scale_to_fit {
        return Rect::new(0.0, 0.0, sw, sh);
    }
    let (pw, ph) = opts.paper;
    let room = ((pw - 2.0 * FIT_MARGIN).max(1.0), (ph - 2.0 * FIT_MARGIN).max(1.0));
    let k = (room.0 / sw).min(room.1 / sh);
    Rect::from_center_size((pw / 2.0, ph / 2.0), (sw * k, sh * k))
}

/// One printed sheet: slides in their boxes, or part of a slide's comments.
#[derive(Clone, Debug, PartialEq)]
pub enum Sheet {
    Slides(Vec<(usize, Rect)>),
    Comments(Vec<OutlineLine>),
}

/// The page size of every sheet of a slide layout (full-page slides, notes pages, handouts).
fn sheet_size(pres: &Presentation, opts: &PdfOptions) -> (f64, f64) {
    match opts.layout {
        PageLayout::Slides => slide_page_size(pres, opts),
        _ => opts.paper,
    }
}

/// Type sizes of comment pages (points).
const COMMENT_TITLE: f64 = 14.0;
const COMMENT_HEAD: f64 = 10.0;
const COMMENT_BODY: f64 = 11.0;

/// The comments on slide `i` laid out on pages of `page` points, as Print Comments prints them:
/// the slide's number, then each comment's author and date above its text, replies indented
/// under it. Empty when the slide has no comments.
pub fn comment_plan(pres: &Presentation, i: usize, page: (f64, f64)) -> Vec<Vec<OutlineLine>> {
    let Some(slide) = pres.slides.get(i) else { return Vec::new() };
    if slide.comments.is_empty() {
        return Vec::new();
    }
    let face = FontDb::global().face(turappt_fonts::DEFAULT_FAMILY, "Regular");
    let measure = |text: &str, size: f64| text.chars().map(|c| face.advance(face.glyph_for(c))).sum::<f64>() * size / face.upem.max(1.0);
    let margin = OUTLINE_MARGIN.min(page.0 / 8.0).min(page.1 / 8.0);
    let mut lines =
        vec![OutlineLine { slide: i, size: COMMENT_TITLE, x: margin, baseline: 0.0, text: format!("Slide {}: comments", i + 1), first: true }];
    let push = |lines: &mut Vec<OutlineLine>, c: &turappt_model::Comment, depth: f64| {
        let x = margin + OUTLINE_INDENT * depth;
        let avail = (page.0 - margin - x).max(36.0);
        let date: String = c.date.replace('T', " ").chars().take(16).collect();
        let mut head = c.author.trim().to_string();
        if head.is_empty() {
            head = c.initials.trim().to_string();
        }
        if !date.trim().is_empty() {
            head = format!("{head}  {date}").trim().to_string();
        }
        if c.resolved {
            head.push_str("  (resolved)");
        }
        for (n, piece) in wrap_lines(&head, avail, |t| measure(t, COMMENT_HEAD)).into_iter().enumerate() {
            lines.push(OutlineLine { slide: i, size: COMMENT_HEAD, x, baseline: 0.0, text: piece, first: n == 0 });
        }
        for para in c.text.replace('\t', "    ").split('\n') {
            for piece in wrap_lines(para, avail, |t| measure(t, COMMENT_BODY)) {
                lines.push(OutlineLine { slide: i, size: COMMENT_BODY, x, baseline: 0.0, text: piece, first: false });
            }
        }
    };
    for c in &slide.comments {
        push(&mut lines, c, 0.0);
        for r in &c.replies {
            push(&mut lines, r, 1.0);
        }
    }
    paginate(lines, page.1, margin)
}

/// The sheets `opts` prints of `slides` (not the outline, which flows by text): the slide pages,
/// each followed by its slides' comment pages when `opts.comments` asks for them.
pub fn sheets(pres: &Presentation, opts: &PdfOptions, slides: &[usize]) -> Vec<Sheet> {
    let (sw, sh) = (pres.slide_size.width.max(1.0), pres.slide_size.height.max(1.0));
    let page = sheet_size(pres, opts);
    let mut out = Vec::new();
    for v in plan_pages(pres, opts, slides, sw, sh) {
        let on_page: Vec<usize> = v.iter().map(|(i, _)| *i).collect();
        out.push(Sheet::Slides(v));
        if opts.comments {
            for i in on_page {
                out.extend(comment_plan(pres, i, page).into_iter().map(Sheet::Comments));
            }
        }
    }
    out
}

/// Paper sizes the Print page offers, as (id, label, width × height in points, portrait).
pub const PAPERS: [(&str, &str, (f64, f64)); 4] = [
    ("letter", "Letter (8.5 × 11 in)", (612.0, 792.0)),
    ("a4", "A4 (210 × 297 mm)", (595.28, 841.89)),
    ("legal", "Legal (8.5 × 14 in)", (612.0, 1008.0)),
    ("a3", "A3 (297 × 420 mm)", (841.89, 1190.55)),
];

/// The page size in points for a paper id from [`PAPERS`] (case-insensitive), turned on its side
/// when `landscape`. `None` for an unknown id.
pub fn paper_size(id: &str, landscape: bool) -> Option<(f64, f64)> {
    let (_, _, (w, h)) = PAPERS.iter().find(|p| p.0.eq_ignore_ascii_case(id.trim()))?;
    Some(if landscape { (*h, *w) } else { (*w, *h) })
}

/// The slide box on a notes page of `paper`: an inch of margin at the sides and the slide at most
/// half the page tall, so landscape paper still leaves room for the notes.
pub fn notes_slide_box(paper: (f64, f64), aspect: f64) -> Rect {
    let (pw, ph) = paper;
    let mut w = (pw - 2.0 * 72.0).max(1.0);
    let mut h = w / aspect.max(0.01);
    let max_h = (ph * 0.5 - 54.0).max(1.0);
    if h > max_h {
        h = max_h;
        w = h * aspect;
    }
    let x = (pw - w) / 2.0;
    Rect::new(x, 54.0, x + w, 54.0 + h)
}

/// Export `pres` as PDF bytes.
pub fn export(pres: &Presentation, opts: &PdfOptions) -> Result<Vec<u8>> {
    write::guard(|| {
        if opts.black_and_white {
            // Pure Black and White is the rewritten deck through the grayscale pass.
            let bw = pure_black_and_white(pres);
            let opts = PdfOptions { grayscale: true, ..opts.clone() };
            return export_inner(&bw, &opts);
        }
        export_inner(pres, opts)
    })
}

fn plan_pages(pres: &Presentation, opts: &PdfOptions, slides: &[usize], sw: f64, sh: f64) -> Vec<Vec<(usize, Rect)>> {
    match opts.layout {
        PageLayout::Slides => {
            let b = slide_box(pres, opts);
            slides.iter().map(|&i| vec![(i, b)]).collect()
        }
        PageLayout::Notes => {
            let b = notes_frames(pres, opts.paper).0;
            slides.iter().map(|&i| vec![(i, b)]).collect()
        }
        PageLayout::Handouts { per_page } => {
            let boxes = handout_boxes(per_page, opts.paper, sw / sh);
            slides.chunks(boxes.len()).map(|c| c.iter().zip(&boxes).map(|(i, b)| (*i, *b)).collect()).collect()
        }
        // Text only: laid out by `Exporter::outline_pages`.
        PageLayout::Outline => Vec::new(),
    }
}

/// Page margin, title and body type sizes, and indent per outline level of printed outlines (pt).
const OUTLINE_MARGIN: f64 = 72.0;
const OUTLINE_TITLE: f64 = 14.0;
const OUTLINE_BODY: f64 = 12.0;
const OUTLINE_INDENT: f64 = 22.0;

/// `text` broken into lines no wider than `max` by `width`: at spaces, and inside a word that is
/// wider than a whole line. Always at least one line.
fn wrap_lines(text: &str, max: f64, width: impl Fn(&str) -> f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if width(&cand) <= max || cand.is_empty() {
            line = cand;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        // A word longer than a line is cut where it reaches the edge.
        for c in word.chars() {
            let mut next = line.clone();
            next.push(c);
            if width(&next) > max && !line.is_empty() {
                lines.push(std::mem::replace(&mut line, c.to_string()));
            } else {
                line = next;
            }
        }
    }
    lines.push(line);
    lines
}

/// One printed outline line, placed on its page (points, y down): the slide it belongs to, its
/// type size, left edge, baseline and text, and whether it begins its slide (the title).
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineLine {
    pub slide: usize,
    pub size: f64,
    pub x: f64,
    pub baseline: f64,
    pub text: String,
    pub first: bool,
}

/// The printed outline of `slides` on `paper`, page by page: each slide's number and title, then
/// its body text indented by level and wrapped, flowing from page to page. A title never ends a
/// page without the line after it. The PDF and the Print page's preview both draw this plan.
pub fn outline_plan(pres: &Presentation, slides: &[usize], paper: (f64, f64)) -> Vec<Vec<OutlineLine>> {
    let (pw, ph) = paper;
    let face = FontDb::global().face(turappt_fonts::DEFAULT_FAMILY, "Regular");
    let measure = |text: &str, size: f64| text.chars().map(|c| face.advance(face.glyph_for(c))).sum::<f64>() * size / face.upem.max(1.0);
    let mut lines = Vec::new();
    for &i in slides.iter().filter(|i| **i < pres.slides.len()) {
        for (k, (depth, text)) in pres.slides[i].outline_lines().into_iter().enumerate() {
            let (size, x, text) = if depth == 0 {
                (OUTLINE_TITLE, OUTLINE_MARGIN, format!("{}  {}", i + 1, text.trim()).trim_end().to_string())
            } else {
                (OUTLINE_BODY, OUTLINE_MARGIN + OUTLINE_INDENT * depth.min(9) as f64, text.replace('\t', "    "))
            };
            let avail = (pw - OUTLINE_MARGIN - x).max(36.0);
            for (n, piece) in wrap_lines(&text, avail, |t| measure(t, size)).into_iter().enumerate() {
                lines.push(OutlineLine { slide: i, size, x, baseline: 0.0, text: piece, first: k == 0 && n == 0 });
            }
        }
    }
    paginate(lines, ph, OUTLINE_MARGIN)
}

/// `lines` set on pages `ph` points tall with `margin` top and bottom. A line goes on the next
/// page when it would pass the bottom margin; a `first` line (a heading) moves on with the line
/// after it, and has a gap above it.
fn paginate(lines: Vec<OutlineLine>, ph: f64, margin: f64) -> Vec<Vec<OutlineLine>> {
    let gap = |l: &OutlineLine| if l.first { l.size * 0.8 } else { 0.0 };
    let lh = |l: &OutlineLine| l.size * 1.35;
    let bottom = ph - margin;
    let keeps: Vec<f64> =
        (0..lines.len()).map(|n| if lines[n].first { lines.get(n + 1).filter(|next| !next.first).map_or(0.0, lh) } else { 0.0 }).collect();
    let mut pages: Vec<Vec<OutlineLine>> = Vec::new();
    let mut page: Vec<OutlineLine> = Vec::new();
    let mut y = margin;
    for (mut l, keep) in lines.into_iter().zip(keeps) {
        if !page.is_empty() && y + gap(&l) + lh(&l) + keep > bottom {
            pages.push(std::mem::take(&mut page));
            y = margin;
        }
        if !page.is_empty() {
            y += gap(&l);
        }
        l.baseline = y + l.size;
        y += lh(&l);
        page.push(l);
    }
    if !page.is_empty() {
        pages.push(page);
    }
    pages
}

fn build_outline(pres: &Presentation, pages: &[Sheet]) -> Outline {
    let mut outline = Outline::new();
    for (p, sheet) in pages.iter().enumerate() {
        let Sheet::Slides(v) = sheet else { continue };
        for (i, _) in v {
            let t = pres.slides[*i].title();
            let t = t.lines().next().unwrap_or("").trim().to_string();
            let label = if t.is_empty() { format!("Slide {}", i + 1) } else { format!("{}. {t}", i + 1) };
            outline.push_child(OutlineNode::new(label, XyzDestination::new(p, Point::from_xy(0.0, 0.0))));
        }
    }
    outline
}

/// The slides `opts` exports, in order.
fn chosen_slides(pres: &Presentation, opts: &PdfOptions) -> Vec<usize> {
    match &opts.slides {
        Some(v) => v.iter().copied().filter(|i| *i < pres.slides.len()).collect(),
        None => (0..pres.slides.len()).filter(|i| opts.include_hidden || !pres.slides[*i].hidden).collect(),
    }
}

/// How many pages [`export`] makes of `pres` with `opts`, without drawing them.
pub fn page_count(pres: &Presentation, opts: &PdfOptions) -> usize {
    let slides = chosen_slides(pres, opts);
    if opts.layout == PageLayout::Outline {
        return outline_plan(pres, &slides, opts.paper).len();
    }
    sheets(pres, opts, &slides).len()
}

fn export_inner(pres: &Presentation, opts: &PdfOptions) -> Result<Vec<u8>> {
    let slides = chosen_slides(pres, opts);
    if slides.is_empty() {
        return Err(PdfError::NoPages);
    }
    let title = opts.title.clone().unwrap_or_else(|| pres.props.title.clone());
    let metadata = Metadata {
        creator: "TuraPPT".into(),
        producer: "TuraPPT".into(),
        title: (!title.trim().is_empty()).then_some(title),
        authors: if pres.props.author.trim().is_empty() { Vec::new() } else { vec![pres.props.author.clone()] },
        ..Default::default()
    };
    let mut writer = Writer::new(Default::default(), metadata);
    let pdf = writer.document_mut();

    let mut ex = Exporter { pres, opts, fonts: HashMap::new(), backdrops: Backdrops::default(), pictures: vector::Pictures::default() };
    if opts.layout == PageLayout::Outline {
        ex.outline_pages(pdf, &slides)?;
        return writer.finish().map_err(Into::into);
    }
    // Page plan: per page, the slides on it with their boxes (page points), or comments.
    let pages = sheets(pres, opts, &slides);
    // Bookmarks and slide → page lookup for internal links.
    let page_of: HashMap<usize, usize> = pages
        .iter()
        .enumerate()
        .flat_map(|(p, sheet)| match sheet {
            Sheet::Slides(v) => v.iter().map(|(i, _)| (*i, p)).collect::<Vec<_>>(),
            Sheet::Comments(_) => Vec::new(),
        })
        .collect();
    pdf.set_outline(build_outline(pres, &pages));
    let (pw, ph) = sheet_size(pres, opts);
    let size = Size::from_wh(pw as f32, ph as f32).ok_or(PdfError::NoPages)?;

    // A handout's page number counts slide pages only, as before comment pages existed.
    let mut slide_pages = 0;
    for sheet in &pages {
        let v = match sheet {
            Sheet::Comments(lines) => {
                ex.comment_page(pdf, size, lines)?;
                continue;
            }
            Sheet::Slides(v) => v,
        };
        slide_pages += 1;
        let mut page = pdf.start_page_with(PageSettings::new(size));
        let mut annots = Vec::new();
        {
            let mut s = page.surface();
            for (i, b) in v {
                ex.slide(&mut s, *i, *b)?;
                annots.extend(ex.links(*i, *b, &page_of));
            }
            match opts.layout {
                PageLayout::Notes => {
                    if let Some((i, _)) = v.first() {
                        let notes = pres.slides[*i].notes_text();
                        ex.paragraphs(&mut s, &notes, notes_frames(pres, opts.paper).1, 12.0)?;
                    }
                    ex.page_texts(&mut s, pres.notes_master.as_deref(), pw, ph, v.first().map(|x| x.0 + 1).unwrap_or(1))?;
                }
                PageLayout::Handouts { per_page } => {
                    if per_page == 3 {
                        for (_, b) in v {
                            ex.note_lines(&mut s, Rect::new(b.x1 + 24.0, b.y0, pw - 54.0, b.y1));
                        }
                    }
                    ex.page_texts(&mut s, pres.handout_master.as_deref(), pw, ph, slide_pages)?;
                }
                PageLayout::Slides | PageLayout::Outline => {}
            }
            s.finish();
        }
        for a in annots {
            page.add_annotation(a);
        }
        page.finish();
    }
    writer.finish().map_err(Into::into)
}

/// A notes-size master's rect of placeholder `kind`, scaled to a page of `paper` points.
fn master_rect(pres: &Presentation, m: &turappt_model::Master, kind: turappt_model::PhType, paper: (f64, f64)) -> Option<Rect> {
    let x = m.shapes.iter().find(|s| s.ph_type() == Some(kind))?.xfrm?;
    let (kx, ky) = (paper.0 / pres.notes_size.width.max(1.0), paper.1 / pres.notes_size.height.max(1.0));
    let r = Rect::new(x.x * kx, x.y * ky, (x.x + x.w) * kx, (x.y + x.h) * ky);
    (r.width() > 1.0 && r.height() > 1.0).then_some(r)
}

/// A notes page's slide box and notes area on `paper`: where the notes master puts its slide image
/// and body placeholders, or the default layout when it has none.
pub fn notes_frames(pres: &Presentation, paper: (f64, f64)) -> (Rect, Rect) {
    let (pw, ph) = paper;
    let aspect = pres.slide_size.width.max(1.0) / pres.slide_size.height.max(1.0);
    let nm = pres.notes_master.as_deref();
    let slide = match nm.and_then(|m| master_rect(pres, m, turappt_model::PhType::SlideImage, paper)) {
        // The slide keeps its own shape, centred in the frame.
        Some(f) => {
            let (w, h) = if f.width() / f.height() > aspect { (f.height() * aspect, f.height()) } else { (f.width(), f.width() / aspect) };
            Rect::from_center_size(f.center(), (w, h))
        }
        None => notes_slide_box(paper, aspect),
    };
    let notes = nm
        .and_then(|m| master_rect(pres, m, turappt_model::PhType::Body, paper))
        .unwrap_or_else(|| Rect::new(72.0, slide.y1 + 36.0, pw - 72.0, ph - 54.0));
    (slide, notes)
}

/// How a master's header, date, footer or page number is printed: its own resolved formatting.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub family: String,
    /// Points, before scaling to the paper.
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub color: turappt_model::Rgba,
}

/// The resolved style of placeholder `sh`'s first run (or its paragraph's end properties) on
/// master `m`: run, list style, master text styles, theme fonts and colours.
pub fn master_text_style(pres: &Presentation, m: &turappt_model::Master, sh: &turappt_model::Shape) -> TextStyle {
    use turappt_model::resolve::{self, Ctx};
    let ctx = Ctx::for_master(pres, m);
    let para = sh.text.as_ref().and_then(|t| t.paragraphs.first()).cloned().unwrap_or_default();
    let own = para.runs.first().map(|r| r.props.clone()).unwrap_or_else(|| para.end_props.clone());
    let r = resolve::run(&ctx, sh, &para, &own);
    let family = r.font.as_deref().map(|f| if f.starts_with('+') { m.theme.font(f) } else { f.to_string() }).unwrap_or_default();
    let color = match &r.fill {
        Some(turappt_model::Fill::Solid { color }) => ctx.color(color, None),
        _ => turappt_model::Rgba::rgb(0x60, 0x60, 0x60),
    };
    TextStyle { family, size: r.size.unwrap_or(12.0).clamp(1.0, 400.0), bold: r.bold == Some(true), italic: r.italic == Some(true), color }
}

/// One laid-out piece of master text on a page of `paper` points: a run's text on one line, its
/// baseline start and its size, colour, weight and slant.
#[derive(Clone, Debug, PartialEq)]
pub struct TextPiece {
    pub at: (f64, f64),
    pub text: String,
    pub size: f64,
    pub color: turappt_model::Rgba,
    pub bold: bool,
    pub italic: bool,
}

/// The header, date, footer and page number of `m` for page `n`, laid out by the text engine
/// (wrapped, mixed formatting) and scaled to `paper`, for drawing without glyph access (the
/// Notes Page view).
pub fn master_text_pieces(pres: &Presentation, m: &turappt_model::Master, paper: (f64, f64), n: usize) -> Vec<TextPiece> {
    let (kx, ky) = (paper.0 / pres.notes_size.width.max(1.0), paper.1 / pres.notes_size.height.max(1.0));
    let mut out = vec![];
    for pt in turappt_render::place_master_texts(pres, m, n) {
        let mut para_chars: HashMap<usize, Vec<char>> = HashMap::new();
        for run in &pt.layout.runs {
            let Some(g) = run.glyphs.first() else { continue };
            let chars = para_chars.entry(run.para).or_insert_with(|| {
                pt.body.paragraphs.get(run.para).map(|p| p.runs.iter().flat_map(|r| r.content().chars()).collect()).unwrap_or_default()
            });
            let (a, b) = (run.chars.0.min(chars.len()), run.chars.1.min(chars.len()));
            let text: String = chars.get(a..b.max(a)).unwrap_or_default().iter().collect();
            if text.trim().is_empty() {
                continue;
            }
            let p = pt.transform * kurbo::Point::new(g.1, g.2);
            out.push(TextPiece {
                at: (p.x * kx, p.y * ky),
                text,
                size: run.size * ky,
                color: run.color,
                bold: run.fake_bold || run.face.weight >= 600.0,
                italic: run.fake_italic || run.face.italic,
            });
        }
    }
    out
}

/// The header, date, footer and page-number text a master puts on page `n`, with where it goes,
/// whether it's right-aligned and its style. Placeholders with no text are left out; the page
/// number is always `n`.
pub fn master_texts(pres: &Presentation, m: &turappt_model::Master, paper: (f64, f64), n: usize) -> Vec<(Rect, String, bool, TextStyle)> {
    use turappt_model::PhType;
    let mut out = vec![];
    for kind in [PhType::Header, PhType::Date, PhType::Footer, PhType::SlideNum] {
        let Some(r) = master_rect(pres, m, kind, paper) else { continue };
        let Some(sh) = m.shapes.iter().find(|s| s.ph_type() == Some(kind)) else { continue };
        let text = if kind == PhType::SlideNum { n.to_string() } else { sh.text.as_ref().map(|t| t.text()).unwrap_or_default().trim().to_string() };
        if text.is_empty() {
            continue;
        }
        let right = sh
            .text
            .as_ref()
            .and_then(|t| t.paragraphs.first())
            .and_then(|p| p.props.align)
            .map_or(matches!(kind, PhType::Date | PhType::SlideNum), |a| a == turappt_model::text::Align::Right);
        let mut style = master_text_style(pres, m, sh);
        // Sizes scale with the page, as the placeholders do.
        style.size *= paper.1 / pres.notes_size.height.max(1.0);
        out.push((r, text, right, style));
    }
    out
}

/// Slide boxes for a handout page (portrait paper, half-inch-ish margins).
pub fn handout_boxes(per_page: u8, paper: (f64, f64), aspect: f64) -> Vec<Rect> {
    let (pw, ph) = paper;
    let (mx, top, bottom) = (54.0, 54.0, 54.0);
    let (cols, rows, notes) = match per_page {
        0 | 1 => (1, 1, false),
        2 => (1, 2, false),
        3 => (1, 3, true),
        4 => (2, 2, false),
        6 => (2, 3, false),
        _ => (3, 3, false),
    };
    let gap = 18.0;
    let aw = if notes { (pw - 2.0 * mx) * 0.5 } else { pw - 2.0 * mx };
    let ah = ph - top - bottom - 18.0;
    let cw = (aw - gap * (cols as f64 - 1.0)) / cols as f64;
    let ch = (ah - gap * (rows as f64 - 1.0)) / rows as f64;
    let (w, h) = if cw / ch > aspect { (ch * aspect, ch) } else { (cw, cw / aspect) };
    let mut out = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let cx = mx + c as f64 * (cw + gap) + (cw - w) / 2.0;
            let cy = top + r as f64 * (ch + gap) + (ch - h) / 2.0;
            let cx = if notes { mx } else { cx };
            out.push(Rect::new(cx, cy, cx + w, cy + h));
        }
    }
    out
}

struct Exporter<'a> {
    pres: &'a Presentation,
    opts: &'a PdfOptions,
    fonts: HashMap<u32, Font>,
    backdrops: Backdrops,
    pictures: vector::Pictures,
}

fn tf(a: Affine) -> Transform {
    let c = a.as_coeffs();
    Transform::from_row(c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32, c[4] as f32, c[5] as f32)
}

fn grey(v: u8, opacity: f32) -> Fill {
    Fill {
        paint: krilla::color::rgb::Color::new(v, v, v).into(),
        opacity: NormalizedF32::new(opacity.clamp(0.0, 1.0)).unwrap_or(NormalizedF32::ONE),
        ..Default::default()
    }
}

/// Premultiplied RGBA (the renderer's pixels) to the straight RGBA the writer stores. Runs of
/// pixels that are all fully transparent or fully opaque, most of a slide, are skipped in blocks.
fn straight(rgba: &mut [u8]) {
    let (blocks, rest) = rgba.as_chunks_mut::<64>();
    for block in blocks {
        if block.as_chunks::<4>().0.iter().fold(false, |m, px| m | (px[3].wrapping_sub(1) < 254)) {
            straight_px(block);
        }
    }
    straight_px(rest);
}

fn straight_px(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = (((*c as u32 * 255 + a / 2) / a).min(255)) as u8;
            }
        }
    }
}

/// A backdrop raster composited onto white (slides are normally opaque, and opaque blocks are skipped).
fn opaque(rgba: &mut [u8]) {
    let (blocks, rest) = rgba.as_chunks_mut::<64>();
    for block in blocks {
        if !block.as_chunks::<4>().0.iter().fold(true, |m, px| m & (px[3] == 255)) {
            opaque_px(block);
        }
    }
    opaque_px(rest);
}

fn opaque_px(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let k = 255 - px[3];
        px[0] = px[0].saturating_add(k);
        px[1] = px[1].saturating_add(k);
        px[2] = px[2].saturating_add(k);
        px[3] = 255;
    }
}

/// Gives every fully transparent content pixel the backdrop's colour. The renderer leaves them
/// RGB 0,0,0; a viewer that smooths the image blends colour and mask separately, so the black
/// shows as a grey hairline around white pictures and shapes (#1455).
fn fill_clear(front: &mut [u8], back: &[u8]) {
    for (f, b) in front.as_chunks_mut::<4>().0.iter_mut().zip(back.as_chunks::<4>().0) {
        if f[3] == 0 {
            f[..3].copy_from_slice(&b[..3]);
        }
    }
}

/// RGBA pixels (straight or premultiplied: the weighing is linear) turned to their grey, with the
/// weights PowerPoint uses for grayscale (0.30 red, 0.59 green, 0.11 blue).
fn to_grey(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        let y = ((u32::from(p[0]) * 77 + u32::from(p[1]) * 151 + u32::from(p[2]) * 28 + 128) >> 8).min(255) as u8;
        p[..3].fill(y);
    }
}

/// Most bytes of opaque backdrop rasters kept to recognise a backdrop seen before.
const BACKDROP_CACHE_BYTES: usize = 32 << 20;

/// Backdrops already handed to the writer, most recent first, with their pixels. Slides that
/// share a layout render the same backdrop; reusing its image skips hashing and compressing the
/// raster again, and the writer stores it once either way (#845).
#[derive(Default)]
struct Backdrops(Vec<(Vec<u8>, u32, u32, Image)>);

impl Backdrops {
    fn image(&mut self, mut img: turappt_render::Image) -> Image {
        opaque(&mut img.pixels);
        let (w, h) = (img.width, img.height);
        if let Some(i) = self.0.iter().position(|(px, pw, ph, _)| (*pw, *ph) == (w, h) && *px == img.pixels) {
            let hit = self.0.remove(i);
            let image = hit.3.clone();
            self.0.insert(0, hit);
            return image;
        }
        if img.pixels.len() > BACKDROP_CACHE_BYTES {
            return Image::from_rgba8(img.pixels, w, h);
        }
        let image = Image::from_rgba8(img.pixels.clone(), w, h);
        self.0.insert(0, (img.pixels, w, h, image.clone()));
        let mut total = 0;
        self.0.retain(|(px, ..)| {
            total += px.len();
            total <= BACKDROP_CACHE_BYTES
        });
        image
    }
}

/// Most pixels one slide raster may have; it is RGBA, and the backdrop and the content are two rasters.
const MAX_RASTER_PIXELS: f64 = 64_000_000.0;

/// Most ruled note lines one handout area gets (a letter page holds about 30).
const MAX_NOTE_LINES: usize = 500;

/// Render scale for a slide of `slide` units drawn `box_width` points wide at `dpi`, with the total pixel count capped.
fn raster_scale(box_width: f64, slide: (f64, f64), dpi: f64) -> f64 {
    let scale = (box_width / 72.0 * dpi.clamp(36.0, 600.0)) / slide.0;
    let pixels = slide.0 * scale * slide.1 * scale;
    if pixels > MAX_RASTER_PIXELS { scale * (MAX_RASTER_PIXELS / pixels).sqrt() } else { scale }
}

/// A variable font's instance (Montserrat Light is the variable Montserrat at weight 300): its
/// axis settings, so PDF text uses that face and not the font's default one (#69). `None` for a
/// static font.
fn face_variations(face: &turappt_fonts::FontFace) -> Option<&[([u8; 4], f32)]> {
    (face.is_variable() && !face.coords.is_empty()).then_some(face.coords.as_slice())
}

impl Exporter<'_> {
    fn font(&mut self, face: &turappt_fonts::FontFace) -> Result<Font> {
        if let Some(font) = self.fonts.get(&face.id()) {
            return Ok(font.clone());
        }
        let font = write::font(face.data(), face.index(), face_variations(face))?;
        self.fonts.insert(face.id(), font.clone());
        Ok(font)
    }

    /// Slide `i` drawn into `b` (page points).
    fn slide(&mut self, s: &mut Surface, i: usize, b: Rect) -> Result<()> {
        let pres = self.pres;
        let (sw, sh) = (pres.slide_size.width.max(1.0), pres.slide_size.height.max(1.0));
        let k = b.width() / sw;
        // Raster at the requested dpi relative to the box size on paper.
        let scale = raster_scale(b.width(), (sw, sh), self.opts.dpi);
        // One clock reading for the raster and the text layer, so a date field cannot differ between them.
        let ropts = RenderOpts { scale, threads: 4, now: turappt_text::datetime::DateTime::now_local(), ..Default::default() };
        let recording = if self.opts.vector { turappt_render::record_slide(pres, i, &ropts) } else { None };
        if let Some(rec) = &recording
            && rec.width > 0
        {
            // Output pixels to page points; the slide's paper box clips what spills off the slide.
            let view = Affine::translate((b.x0, b.y0)) * Affine::scale(b.width() / f64::from(rec.width));
            let page = kurbo::Shape::to_path(&b, 0.1);
            if let Some(clip) = to_path(&page) {
                s.push_clip_path(&clip, &krilla::paint::FillRule::NonZero);
                vector::draw(s, &mut self.pictures, rec, view, self.opts.grayscale);
                s.pop();
            }
        }
        if recording.is_none() {
            // Two rasters per slide: the backdrop (background, master and layout graphics) is the same
            // on every slide that shares its layout, so the writer stores it once, and the slide's own
            // shapes draw over it (#845).
            let mut back = turappt_render::render_slide_part(pres, i, turappt_render::SlidePart::Backdrop, &ropts);
            opaque(&mut back.pixels);
            let mut front = turappt_render::render_slide_part(pres, i, turappt_render::SlidePart::Content, &ropts);
            if self.opts.grayscale {
                to_grey(&mut back.pixels);
                to_grey(&mut front.pixels);
            }
            let (w, h) = (back.width, back.height);
            if w > 0
                && h > 0
                && let Some(size) = Size::from_wh(b.width() as f32, b.height() as f32)
            {
                s.push_transform(&Transform::from_translate(b.x0 as f32, b.y0 as f32));
                // Taken, not copied: a print-resolution slide is ~16 MB.
                let mut rgba = front.pixels;
                let content = rgba.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
                if content {
                    fill_clear(&mut rgba, &back.pixels);
                    straight(&mut rgba);
                }
                s.draw_image(self.backdrops.image(back), size);
                if content {
                    s.draw_image(Image::from_rgba8(rgba, w, h), size);
                }
                s.pop();
            }
        }
        // A full-page slide gets its frame when it is on paper (scaled to fit), not at the page edge.
        if self.opts.frame_slides && (self.opts.layout != PageLayout::Slides || self.opts.scale_to_fit) {
            let p = kurbo::Shape::to_path(&b, 0.1);
            if let Some(path) = to_path(&p) {
                s.set_fill(None);
                s.set_stroke(Some(krilla::paint::Stroke {
                    paint: krilla::color::rgb::Color::new(0x80, 0x80, 0x80).into(),
                    width: 0.5,
                    ..Default::default()
                }));
                s.draw_path(&path);
                s.set_stroke(None);
            }
        }
        if self.opts.text_layer {
            let view = Affine::translate((b.x0, b.y0)) * Affine::scale(k);
            for pt in turappt_render::place_slide_with(pres, i, &ropts).texts {
                self.text_layer(s, &pt, view, false)?;
            }
            let _ = sh;
        }
        Ok(())
    }

    /// Invisible glyphs exactly over the rasterised text.
    fn text_layer(&mut self, s: &mut Surface, pt: &PlacedText, view: Affine, visible: bool) -> Result<()> {
        // Each paragraph's characters, gathered once: a long paragraph wraps into many runs.
        let mut para_chars: HashMap<usize, Vec<char>> = HashMap::new();
        for run in &pt.layout.runs {
            if run.glyphs.is_empty() || run.size <= 0.0 {
                continue;
            }
            let chars = para_chars.entry(run.para).or_insert_with(|| {
                pt.body.paragraphs.get(run.para).map(|p| p.runs.iter().flat_map(|r| r.content().chars()).collect()).unwrap_or_default()
            });
            let (a, b) = (run.chars.0.min(chars.len()), run.chars.1.min(chars.len()));
            let text: String = chars.get(a..b.max(a)).unwrap_or_default().iter().collect();
            if text.trim().is_empty() {
                continue;
            }
            let font = self.font(&run.face)?;
            let (x0, y0) = (run.glyphs[0].1, run.glyphs[0].2);
            let glyphs = text_layer_glyphs(run, &text, y0);
            s.push_transform(&tf(view * pt.transform * Affine::translate((x0, y0))));
            s.set_fill(Some(if visible {
                let c = run.color;
                Fill {
                    paint: krilla::color::rgb::Color::new(c.r, c.g, c.b).into(),
                    opacity: NormalizedF32::new((f64::from(c.a) / 255.0 * run.alpha) as f32).unwrap_or(NormalizedF32::ONE),
                    ..Default::default()
                }
            } else {
                grey(0, 0.0)
            }));
            s.draw_glyphs(Point::from_xy(0.0, 0.0), &glyphs, font, &text, run.size as f32, false);
            s.set_fill(None);
            s.pop();
        }
        Ok(())
    }

    fn links(&self, i: usize, b: Rect, page_of: &HashMap<usize, usize>) -> Vec<Annotation> {
        let pres = self.pres;
        let k = b.width() / pres.slide_size.width.max(1.0);
        let view = Affine::translate((b.x0, b.y0)) * Affine::scale(k);
        let mut out = Vec::new();
        for l in turappt_render::place_slide(pres, i).links {
            let r = view.transform_rect_bbox(l.rect).intersect(b);
            let Some(rect) = krilla::geom::Rect::from_ltrb(r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32) else { continue };
            let goto = |slide: Option<usize>| {
                slide.and_then(|s| page_of.get(&s)).map(|p| Target::Destination(XyzDestination::new(*p, Point::from_xy(0.0, 0.0)).into()))
            };
            let target = match &l.link.action {
                // Only the links the slide show opens (web and mail): a reader of the file gets the rest
                // as plain text.
                ClickAction::Url { url } if safe_url(url) => Some(Target::Action(Action::Link(LinkAction::new(url.clone())))),
                ClickAction::Slide { slide } => goto(pres.slides.iter().position(|x| x.id == *slide)),
                ClickAction::NextSlide => goto(Some(i + 1)),
                ClickAction::PreviousSlide => goto(i.checked_sub(1)),
                ClickAction::FirstSlide => goto(Some(0)),
                ClickAction::LastSlide => goto(pres.slides.len().checked_sub(1)),
                _ => None,
            };
            if let Some(t) = target {
                let alt = if l.link.tooltip.is_empty() { None } else { Some(l.link.tooltip.clone()) };
                out.push(Annotation::new_link(LinkAnnotation::new(rect, t), alt));
            }
        }
        out
    }

    fn ui_font(&mut self) -> Result<(Font, std::sync::Arc<turappt_fonts::FontFace>)> {
        let face = FontDb::global().face(turappt_fonts::DEFAULT_FAMILY, "Regular");
        let f = self.font(&face)?;
        Ok((f, face))
    }

    /// Outline pages for `slides` (see [`outline_plan`]) with a bookmark per slide and the handout
    /// master's header and footer.
    fn outline_pages(&mut self, pdf: &mut krilla::Document, slides: &[usize]) -> Result<()> {
        let (pw, ph) = self.opts.paper;
        let (font, _) = self.ui_font()?;
        let mut outline = Outline::new();
        let size = Size::from_wh(pw as f32, ph as f32).ok_or(PdfError::NoPages)?;
        for (p, placed) in outline_plan(self.pres, slides, self.opts.paper).iter().enumerate() {
            let mut page = pdf.start_page_with(PageSettings::new(size));
            {
                let mut s = page.surface();
                s.set_fill(Some(grey(0x20, 1.0)));
                for l in placed {
                    if l.first {
                        let t = self.pres.slides[l.slide].title();
                        let t = t.lines().next().unwrap_or("").trim().to_string();
                        let label = if t.is_empty() { format!("Slide {}", l.slide + 1) } else { format!("{}. {t}", l.slide + 1) };
                        outline.push_child(OutlineNode::new(label, XyzDestination::new(p, Point::from_xy(0.0, (l.baseline - l.size) as f32))));
                    }
                    s.draw_text(Point::from_xy(l.x as f32, l.baseline as f32), font.clone(), l.size as f32, &l.text, false, TextDirection::Auto);
                }
                s.set_fill(None);
                self.page_texts(&mut s, self.pres.handout_master.as_deref(), pw, ph, p + 1)?;
                s.finish();
            }
            page.finish();
        }
        pdf.set_outline(outline);
        Ok(())
    }

    /// A page of a slide's comments ([`comment_plan`]).
    fn comment_page(&mut self, pdf: &mut krilla::Document, size: Size, lines: &[OutlineLine]) -> Result<()> {
        let (font, _) = self.ui_font()?;
        let mut page = pdf.start_page_with(PageSettings::new(size));
        {
            let mut s = page.surface();
            s.set_fill(Some(grey(0x20, 1.0)));
            for l in lines {
                s.draw_text(Point::from_xy(l.x as f32, l.baseline as f32), font.clone(), l.size as f32, &l.text, false, TextDirection::Auto);
            }
            s.set_fill(None);
            s.finish();
        }
        page.finish();
        Ok(())
    }

    /// Wrapped plain text (notes).
    fn paragraphs(&mut self, s: &mut Surface, text: &str, area: Rect, size: f64) -> Result<()> {
        let (font, face) = self.ui_font()?;
        let k = size / face.upem.max(1.0);
        let width = |w: &str| w.chars().map(|c| face.advance(face.glyph_for(c)) * k).sum::<f64>();
        let lh = size * 1.3;
        let mut y = area.y0 + size;
        s.set_fill(Some(grey(0x20, 1.0)));
        let space = width(" ");
        'outer: for para in text.split('\n') {
            // The line's width is kept as words are added, not measured again for each word.
            let mut line = String::new();
            let mut line_w = 0.0;
            for word in para.split(' ') {
                let word_w = width(word);
                let cand_w = if line.is_empty() { word_w } else { line_w + space + word_w };
                if cand_w > area.width() && !line.is_empty() {
                    if y > area.y1 {
                        break 'outer;
                    }
                    s.draw_text(Point::from_xy(area.x0 as f32, y as f32), font.clone(), size as f32, &line, false, TextDirection::Auto);
                    y += lh;
                    line = word.to_string();
                    line_w = word_w;
                } else {
                    if !line.is_empty() {
                        line.push(' ');
                    }
                    line.push_str(word);
                    line_w = cand_w;
                }
            }
            if y > area.y1 {
                break;
            }
            if !line.is_empty() {
                s.draw_text(Point::from_xy(area.x0 as f32, y as f32), font.clone(), size as f32, &line, false, TextDirection::Auto);
            }
            y += lh;
        }
        s.set_fill(None);
        Ok(())
    }

    /// Ruled lines for handwritten notes (3-per-page handouts).
    fn note_lines(&self, s: &mut Surface, r: Rect) {
        // Counted, not stepped: at huge coordinates adding 22 leaves y unchanged, and a huge page
        // would want millions of rules.
        let first = r.y0 + 18.0;
        let count = ((r.y1 - first) / 22.0).floor() + 1.0;
        if count.is_nan() || count < 1.0 {
            return;
        }
        s.set_stroke(Some(krilla::paint::Stroke {
            paint: krilla::color::rgb::Color::new(0xB0, 0xB0, 0xB0).into(),
            width: 0.5,
            ..Default::default()
        }));
        for i in 0..(count.min(MAX_NOTE_LINES as f64) as usize) {
            let y = first + 22.0 * i as f64;
            let mut p = kurbo::BezPath::new();
            p.move_to((r.x0, y));
            p.line_to((r.x1, y));
            if let Some(path) = to_path(&p) {
                s.draw_path(&path);
            }
        }
        s.set_stroke(None);
    }

    /// A notes or handout page's header, date, footer and page number from its master; just the
    /// page number when the deck has no such master.
    fn page_texts(&mut self, s: &mut Surface, master: Option<&turappt_model::Master>, pw: f64, ph: f64, n: usize) -> Result<()> {
        let Some(m) = master else { return self.footer(s, pw, ph, n) };
        // Laid out by the text engine in the placeholders, scaled from the notes size to the page:
        // wrapping, alignment and mixed formatting as the master has them.
        let pres = self.pres;
        let view = Affine::scale_non_uniform(pw / pres.notes_size.width.max(1.0), ph / pres.notes_size.height.max(1.0));
        for pt in turappt_render::place_master_texts(pres, m, n) {
            self.text_layer(s, &pt, view, true)?;
        }
        Ok(())
    }
    fn footer(&mut self, s: &mut Surface, pw: f64, ph: f64, n: usize) -> Result<()> {
        let (font, _) = self.ui_font()?;
        s.set_fill(Some(grey(0x60, 1.0)));
        s.draw_text(Point::from_xy((pw - 72.0) as f32, (ph - 30.0) as f32), font, 9.0, &n.to_string(), false, TextDirection::Auto);
        s.set_fill(None);
        Ok(())
    }
}

fn text_layer_glyphs(run: &turappt_text::GlyphRun, text: &str, baseline: f64) -> Vec<KrillaGlyph> {
    let ranges = glyph_text_ranges(text, run.chars, &run.cells, run.glyphs.len());
    run.glyphs
        .iter()
        .enumerate()
        .map(|(gi, g)| {
            let next = run.glyphs.get(gi + 1).map_or(g.1 + run.face.advance(g.0) * run.size / run.face.upem.max(1.0), |nx| nx.1);
            let range = ranges.get(gi).cloned().unwrap_or(text.len()..text.len());
            // Layout y increases downward, while Krilla subtracts the offset from the baseline.
            let y_offset = ((baseline - g.2) / run.size) as f32;
            KrillaGlyph::new(GlyphId::new(g.0), ((next - g.1) / run.size) as f32, 0.0, y_offset, 0.0, range, None)
        })
        .collect()
}

/// Byte range in `text` (the run's characters `chars`) of each of `n` glyphs, for the ToUnicode map.
/// `cells` holds each glyph's shaping-cluster head (paragraph character index); a cluster runs to the
/// next head in the run, so a ligature maps to all its characters and every glyph of a cluster shares
/// its range (krilla then writes the text once).
fn glyph_text_ranges(text: &str, chars: (usize, usize), cells: &[(usize, char)], n: usize) -> Vec<std::ops::Range<usize>> {
    let starts: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
    let byte = |ci: usize| ci.checked_sub(chars.0).and_then(|i| starts.get(i).copied()).unwrap_or(text.len());
    let mut heads: Vec<usize> = cells.iter().map(|c| c.0).collect();
    heads.sort_unstable();
    heads.dedup();
    let end = |ci: usize| heads.get(heads.partition_point(|&h| h <= ci)).copied().unwrap_or(chars.1);
    (0..n).map(|gi| cells.get(gi).map_or(text.len()..text.len(), |&(ci, _)| byte(ci)..byte(end(ci)))).collect()
}

fn to_path(bp: &kurbo::BezPath) -> Option<krilla::geom::Path> {
    use kurbo::PathEl;
    let mut pb = krilla::geom::PathBuilder::new();
    for el in bp.elements() {
        match *el {
            PathEl::MoveTo(p) => pb.move_to(p.x as f32, p.y as f32),
            PathEl::LineTo(p) => pb.line_to(p.x as f32, p.y as f32),
            PathEl::QuadTo(a, p) => pb.quad_to(a.x as f32, a.y as f32, p.x as f32, p.y as f32),
            PathEl::CurveTo(a, b, p) => pb.cubic_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32, p.x as f32, p.y as f32),
            PathEl::ClosePath => pb.close(),
        }
    }
    pb.finish()
}

#[cfg(test)]
mod tests;
