use super::files::in_places;
use super::info::{SAVE_TYPES, task_row};
use super::{Backstage, ExportTask, Icon, PrintScope, SlideApp, Ui, Value, json};
use crate::thumb_source::{DeckThumbs, ThumbKey, paint, thumbnails};
use craft::behavior::{ColumnWidth, Selection, SelectionChange, keyed};
use craft::ui::buttons::{Arrangement, Button, Link};
use craft::ui::choice::Checkbox;
use craft::ui::contract::{
    Bind, BodyCx, CollectionEvent, Entry, Gap, LeastWidth, Props as _, SelectMode, Show as _, ShowCollection as _, ShowContainer as _, Sizing,
    WrapWidth,
};
use craft::ui::display::{Divider, Picture, PictureSize, Shade, Text};
use craft::ui::fonts::FontRef;
use craft::ui::form::{Field, FieldGroup};
use craft::ui::layout::CellAlign;
use craft::ui::layout_components::{Grid, Row, Stack};
use craft::ui::list::{List, ListRow, ThumbAspect};
use craft::ui::patterns::form_dialogs::{PagerStep, PagerUnit, PanePager};
use craft::ui::pickers::Select;
use craft::ui::primitives::{ContentPainterCx, DocRun, DocText, PaintShape};
use craft::ui::style::{Corners, DataColor, SurfaceKind, TypeRole};
use craft::ui::text::{NumberField, StepArrows, TextField};
use egui::{Color32, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use std::sync::Arc;

/// The slides the Print page prints, in order (0-based).
pub fn print_slides(doc: &turappt_model::Presentation, bs: &Backstage, current: usize) -> Result<Vec<usize>, String> {
    let n = doc.slides.len();
    let mut v: Vec<usize> = match bs.print_scope {
        PrintScope::All => (0..n).collect(),
        PrintScope::Current => vec![current.min(n.saturating_sub(1))],
        PrintScope::Custom => turappt_engine::cmd::file::parse_slide_range(&bs.print_range, n).map_err(|e| e.to_string())?,
    };
    if !bs.print_hidden && bs.print_scope != PrintScope::Current {
        v.retain(|i| doc.slides.get(*i).is_some_and(|s| !s.hidden));
    }
    Ok(v)
}

/// Handout slides per page for a `print_layout` id (`h3` → 3).
fn per_page(layout: &str) -> usize {
    layout.strip_prefix('h').and_then(|n| n.parse::<usize>().ok()).filter(|n| matches!(n, 1 | 2 | 3 | 4 | 6 | 9)).unwrap_or(1)
}

/// The `file.export` / `app.print` params for the Print page's settings.
pub fn print_params(bs: &Backstage, slides: &[usize]) -> Value {
    let (layout, per) = match bs.print_layout {
        "notes" => ("notes", 0),
        "outline" => ("outline", 0),
        l if l.starts_with('h') => ("handouts", per_page(l)),
        _ => ("slides", 0),
    };
    // The list is already filtered for hidden slides, so the PDF takes it as it is.
    json!({
        "layout": layout,
        "perPage": per,
        "slides": slides,
        "includeHidden": true,
        "frame": bs.print_frame,
        "paper": bs.print_paper,
        "orientation": if bs.print_landscape { "landscape" } else { "portrait" },
        "grayscale": bs.print_color == "grayscale",
        "blackAndWhite": bs.print_color == "bw",
        "comments": bs.print_comments,
        "scaleToFit": bs.print_scale_to_fit && bs.print_layout == "slides",
        "highQuality": bs.print_high_quality,
    })
}

/// The Print page's Color choices, by id.
pub(crate) const COLORS: [(&str, &str); 3] = [("color", "Color"), ("grayscale", "Grayscale"), ("bw", "Pure Black and White")];

/// Whether the chosen paper applies: notes, handouts and the outline, and full-page slides scaled
/// to fit it.
fn uses_paper(bs: &Backstage) -> bool {
    bs.print_layout != "slides" || bs.print_scale_to_fit
}

/// The `file.print` params for the Print page's settings: the pages as [`print_params`], and the
/// printer, copies, collation and sides.
pub fn printer_params(bs: &Backstage, slides: &[usize]) -> Value {
    let mut p = print_params(bs, slides);
    if let Some(o) = p.as_object_mut() {
        o.insert("printer".into(), json!(bs.print_printer));
        o.insert("copies".into(), json!(bs.print_copies.clamp(1, 999)));
        o.insert("collate".into(), json!(bs.print_collate));
        if bs.print_sides != "default" {
            o.insert("sides".into(), json!(bs.print_sides));
        }
    }
    p
}

/// Two-sided printing choices, by `file.print` `sides` (`default` leaves it to the printer).
pub(crate) const SIDES: [(&str, &str); 4] = [
    ("default", "Printer Default"),
    ("one", "Print One Sided"),
    ("long", "Print on Both Sides (Flip on Long Edge)"),
    ("short", "Print on Both Sides (Flip on Short Edge)"),
];

/// Reads the system's printers once (`file.printers`) and picks the default printer, if there is
/// one, the first time.
fn load_printers(app: &mut SlideApp, bs: &mut Backstage) {
    if bs.printers.is_some() {
        return;
    }
    let list: Vec<(String, String, bool)> = app
        .session
        .execute("file.printers", &json!({}))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|p| {
            let name = p.get("name")?.as_str()?.to_string();
            let description = p.get("description").and_then(Value::as_str).unwrap_or("");
            let label = if description.is_empty() { name.clone() } else { description.to_string() };
            Some((name, label, p.get("default").and_then(Value::as_bool).unwrap_or(false)))
        })
        .collect();
    if bs.print_printer.is_empty()
        && let Some((name, ..)) = list.iter().find(|p| p.2)
    {
        bs.print_printer = name.clone();
    }
    bs.printers = Some(list);
}

/// Prints with the Print page's settings: straight to the chosen printer, or through the PDF
/// viewer when no printer is chosen (or the system has none).
fn print_now(app: &mut SlideApp, bs: &Backstage, slides: &[usize]) {
    if bs.print_printer.is_empty() || !app.direct_printing {
        app.print_pdf(print_params(bs, slides));
        return;
    }
    if let Ok(r) = app.run("file.print", printer_params(bs, slides)) {
        let pages = r.get("pages").and_then(Value::as_u64).unwrap_or(0);
        let label = bs.printers.iter().flatten().find(|p| p.0 == bs.print_printer).map_or(bs.print_printer.as_str(), |p| p.1.as_str());
        let text = crate::i18n::tn(pages, "{n} page sent to {printer}", "{n} pages sent to {printer}");
        app.set_status(text.replace("{printer}", label));
    }
}

/// The printed page size in points: the slide size for full-page slides (unless they are scaled
/// to fit the paper), else the chosen paper.
pub fn print_page_size(bs: &Backstage, doc: &turappt_model::Presentation) -> (f32, f32) {
    if !uses_paper(bs) {
        return (doc.slide_size.width as f32, doc.slide_size.height as f32);
    }
    let (w, h) = turappt_engine::cmd::file::paper_size(bs.print_paper, bs.print_landscape).unwrap_or((612.0, 792.0));
    (w as f32, h as f32)
}

/// Print layouts shared with the control channel.
pub(crate) const LAYOUTS: [(&str, &str); 9] = [
    ("slides", "Full Page Slides"),
    ("notes", "Notes Pages"),
    ("outline", "Outline"),
    ("h1", "Handouts (1 slide per page)"),
    ("h2", "Handouts (2 slides per page)"),
    ("h3", "Handouts (3 slides per page)"),
    ("h4", "Handouts (4 slides per page)"),
    ("h6", "Handouts (6 slides per page)"),
    ("h9", "Handouts (9 slides per page)"),
];

/// Print settings and a preview of the filtered pages, in their print order.
pub(super) fn print(app: &mut SlideApp, ui: &mut Ui, _cx: &mut BodyCx<'_>, bs: &mut Backstage) {
    let Some((doc, current)) = app.session.active().map(|state| (state.doc.clone(), state.selection.slide)) else {
        Text::new(tl!("No presentation is open.")).shade(Shade::Muted).show(ui);
        return;
    };
    const COLUMNS: [ColumnWidth; 2] = [ColumnWidth::Content, ColumnWidth::fill(1.0)];
    Grid::new(&COLUMNS).cells(CellAlign::Top).sizing(Sizing::FillWidth).show(ui, |ui, _| {
        let mut slides = print_slides(&doc, bs, current);
        let mut range_changed = false;
        Stack::new().wrap_width(WrapWidth::Column).show(ui, |ui, _| {
            let good_range = slides.as_ref().is_ok_and(|slides| !slides.is_empty());
            let picks_files = app.host.files().can_pick();
            let direct_printing = picks_files && app.direct_printing;
            if direct_printing {
                load_printers(app, bs);
            }
            let detail = if direct_printing && !bs.print_printer.is_empty() {
                "Sends the pages straight to the printer."
            } else if picks_files {
                "Opens the pages as a PDF in your PDF viewer, where you choose the printer."
            } else {
                "TuraPPT prints through a PDF: it downloads, ready to print from your browser or PDF viewer."
            };
            if task_row(ui, Icon::Print, "Print", "Print", detail, good_range)
                && let Ok(slides) = &slides
            {
                print_now(app, bs, slides);
            }
            if direct_printing {
                Text::new(tl!("Printer")).role(TypeRole::Heading).show(ui);
                FieldGroup::new(tl!("Printer")).show(ui, |ui, _| {
                    let mut printers = vec![Entry::new(String::new(), tl!("Open as PDF to Print").to_string())];
                    printers.extend(bs.printers.iter().flatten().map(|(name, label, _)| Entry::new(name.clone(), label.clone())));
                    Field::new(tl!("Printer")).show(ui, |ui, _| {
                        Select::new(tl!("Printer"), Bind::bound(&mut bs.print_printer), &printers).show(ui);
                    });
                    let direct = !bs.print_printer.is_empty();
                    Field::new(tl!("Copies")).show(ui, |ui, _| {
                        let copies = NumberField::new(tl!("Copies"), Bind::given(Some(f64::from(bs.print_copies))))
                            .range(1.0..=999.0)
                            .step(1.0)
                            .step_arrows(StepArrows::Trailing)
                            .enabled(direct)
                            .show(ui);
                        if let Some(n) = copies.events.committed().and_then(|v| *v) {
                            bs.print_copies = n.round().clamp(1.0, 999.0) as u32;
                        }
                    });
                    let sides: Vec<_> = SIDES.iter().map(|(id, label)| Entry::new(*id, *label)).collect();
                    Field::new(tl!("Sides")).show(ui, |ui, _| {
                        Select::new(tl!("Sides"), Bind::bound(&mut bs.print_sides), &sides).enabled(direct).show(ui);
                    });
                    let collation = [Entry::new(true, "Collated"), Entry::new(false, "Uncollated")];
                    Field::new(tl!("Collation")).show(ui, |ui, _| {
                        Select::new(tl!("Collation"), Bind::bound(&mut bs.print_collate), &collation).enabled(direct && bs.print_copies > 1).show(ui);
                    });
                });
            }
            Text::new(tl!("Settings")).role(TypeRole::Heading).show(ui);
            FieldGroup::new(tl!("Settings")).show(ui, |ui, _| {
                let scopes = [
                    Entry::new(PrintScope::All, "Print All Slides"),
                    Entry::new(PrintScope::Current, "Print Current Slide"),
                    Entry::new(PrintScope::Custom, "Custom Range"),
                ];
                Field::new(tl!("Print range")).show(ui, |ui, _| {
                    range_changed |= Select::new(tl!("Print range"), Bind::bound(&mut bs.print_scope), &scopes).show(ui).value().is_some();
                });
                Field::new(tl!("Slides")).show(ui, |ui, _| {
                    let edit = TextField::new(tl!("Slides"), Bind::bound(&mut bs.print_range)).placeholder(tl!("e.g. 1-3, 5")).show(ui);
                    if edit.value().is_some() {
                        bs.print_scope = if bs.print_range.trim().is_empty() { PrintScope::All } else { PrintScope::Custom };
                        range_changed = true;
                    }
                });
                let layouts: Vec<_> = LAYOUTS.iter().map(|(id, label)| Entry::new(*id, *label)).collect();
                Field::new(tl!("Print layout")).show(ui, |ui, _| {
                    Select::new(tl!("Print layout"), Bind::bound(&mut bs.print_layout), &layouts).show(ui);
                });
                let paper_on = uses_paper(bs);
                let paper: Vec<_> = turappt_engine::cmd::file::PAPERS.iter().map(|(id, label, _)| Entry::new(*id, *label)).collect();
                Field::new(tl!("Paper size")).show(ui, |ui, _| {
                    Select::new(tl!("Paper size"), Bind::bound(&mut bs.print_paper), &paper).enabled(paper_on).show(ui);
                });
                let orientations = [Entry::new(false, "Portrait Orientation"), Entry::new(true, "Landscape Orientation")];
                Field::new(tl!("Orientation")).show(ui, |ui, _| {
                    Select::new(tl!("Orientation"), Bind::bound(&mut bs.print_landscape), &orientations).enabled(paper_on).show(ui);
                });
                let colors: Vec<_> = COLORS.iter().map(|(id, label)| Entry::new(*id, *label)).collect();
                Field::new(tl!("Color")).show(ui, |ui, _| {
                    Select::new(tl!("Color"), Bind::bound(&mut bs.print_color), &colors).show(ui);
                });
            });
            range_changed |= Checkbox::new(Bind::bound(&mut bs.print_hidden)).label(tl!("Print Hidden Slides")).show(ui).value().is_some();
            Checkbox::new(Bind::bound(&mut bs.print_frame)).label(tl!("Frame Slides")).show(ui);
            Checkbox::new(Bind::bound(&mut bs.print_comments))
                .label(tl!("Print Comments"))
                .enabled(bs.print_layout != "outline")
                .tooltip(tl!("A page of each slide's comments follows the slide"))
                .show(ui);
            Checkbox::new(Bind::bound(&mut bs.print_scale_to_fit))
                .label(tl!("Scale to Fit Paper"))
                .enabled(bs.print_layout == "slides")
                .tooltip(tl!("Full-page slides fill the chosen paper instead of a page the slide's own size"))
                .show(ui);
            Checkbox::new(Bind::bound(&mut bs.print_high_quality))
                .label(tl!("High Quality"))
                .tooltip(tl!("Shadows, glows and soft edges at 300 dpi"))
                .show(ui);
            if Link::new("Edit Header & Footer").show(ui).clicked() {
                let _ = app.run("app.dialog", json!({"id": "headerFooter"}));
            }
        });
        if range_changed {
            slides = print_slides(&doc, bs, current);
        }
        Stack::new().sizing(Sizing::FillWidth).show(ui, |ui, _| match &slides {
            Err(reason) => {
                Text::new(crate::i18n::t(reason).to_string()).shade(Shade::Muted).show(ui);
                preview(ui, bs, doc.clone(), &[]);
            }
            Ok(slides) => {
                if slides.is_empty() {
                    Text::new(tl!("Nothing to print: every slide in the range is hidden.")).shade(Shade::Muted).show(ui);
                }
                preview(ui, bs, doc.clone(), slides);
            }
        });
    });
}

/// One page of the print preview: slides (a chunk of the filtered order, never slide identities)
/// or lines of text (the outline, a slide's comments).
enum PreviewPage<'a> {
    Slides(&'a [usize]),
    Lines(Vec<turappt_engine::cmd::file::OutlineLine>),
}

/// The preview's pages in print order: the outline's own plan, or the slide pages, each followed
/// by its slides' comment pages when Print Comments is on.
fn preview_pages<'a>(bs: &Backstage, doc: &turappt_model::Presentation, slides: &'a [usize], page: (f32, f32)) -> Vec<PreviewPage<'a>> {
    let page = (f64::from(page.0), f64::from(page.1));
    let layout = bs.print_layout;
    if layout == "outline" {
        // The outline flows by text height, so its pages are the PDF's own plan.
        return turappt_engine::cmd::file::outline_plan(doc, slides, page).into_iter().map(PreviewPage::Lines).collect();
    }
    let per = if matches!(layout, "slides" | "notes") { 1 } else { per_page(layout) };
    let mut out = Vec::new();
    // [4, 0, 2, 3] at two per page gives [4, 0], [2, 3].
    for chunk in slides.chunks(per) {
        out.push(PreviewPage::Slides(chunk));
        if bs.print_comments {
            for &i in chunk {
                out.extend(turappt_engine::cmd::file::comment_plan(doc, i, page).into_iter().map(PreviewPage::Lines));
            }
        }
    }
    out
}

/// The deck the preview draws: Pure Black and White rewrites it (kept while it is unchanged).
fn preview_doc(bs: &mut Backstage, doc: Arc<turappt_model::Presentation>) -> Arc<turappt_model::Presentation> {
    if bs.print_color != "bw" {
        return doc;
    }
    let key = Arc::as_ptr(&doc) as usize;
    match &bs.print_bw_doc {
        Some((k, bw)) if *k == key => bw.clone(),
        _ => {
            let bw = Arc::new(turappt_engine::cmd::file::pure_black_and_white(&doc));
            bs.print_bw_doc = Some((key, bw.clone()));
            bw
        }
    }
}

fn preview(ui: &mut Ui, bs: &mut Backstage, doc: Arc<turappt_model::Presentation>, slides: &[usize]) {
    let layout = bs.print_layout;
    let per = if matches!(layout, "slides" | "notes" | "outline") { 1 } else { per_page(layout) };
    let (pw, ph) = print_page_size(bs, &doc);
    let pages = preview_pages(bs, &doc, slides, (pw, ph));
    let count = pages.len();
    let last = count.saturating_sub(1);
    bs.preview_page = bs.preview_page.min(last);
    let index = bs.preview_page;
    let (on_page, text_page): (&[usize], Option<&[turappt_engine::cmd::file::OutlineLine]>) = match pages.get(index) {
        Some(PreviewPage::Slides(v)) => (v, None),
        Some(PreviewPage::Lines(lines)) => (&[], Some(lines)),
        None => (&[], None),
    };
    let fit = layout == "slides" && bs.print_scale_to_fit;
    let frame = bs.print_frame || layout != "slides";
    let thumbs = thumbnails(ui.ctx());
    let shown = preview_doc(bs, doc.clone());
    let source = DeckThumbs::new(shown, bs.print_color != "color");
    let paint_page = |cx: &ContentPainterCx<'_>, area: Rect| {
        cx.surface(area, SurfaceKind::Canvas, Corners::All);
        if on_page.is_empty() && text_page.is_none() {
            return;
        }
        let shadow_offset = vec2(2.0, 3.0);
        let room = (area.size() - shadow_offset).max(vec2(0.0, 0.0));
        let scale = (room.x / pw.max(1.0)).min(room.y / ph.max(1.0));
        let page = Rect::from_center_size(area.min + room / 2.0, vec2(pw * scale, ph * scale));
        cx.with_draw(|draw| {
            draw.fill(&PaintShape::Rect(page.translate(shadow_offset), egui::CornerRadius::ZERO), draw.role(|color| color.surface.shadow));
        });
        cx.data_shapes([Shape::rect_filled(page, 0.0, Color32::WHITE)]);
        let aspect = (doc.slide_size.height / doc.slide_size.width.max(1.0)) as f32;
        let draw_slide = |i: usize, rect: Rect| {
            if let Some(slide) = doc.slides.get(i) {
                paint(cx, rect, ThumbKey::Slide(slide.id), &thumbs, &source);
                if frame {
                    cx.data_shapes([Shape::rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(120)), StrokeKind::Outside)]);
                }
            }
        };
        if let Some(lines) = text_page {
            for line in lines {
                let size = line.size as f32 * scale;
                let runs = [DocRun::new(line.text.clone(), FontRef::proportional(), size.max(1.0), DataColor::new(Color32::from_gray(30)))];
                let galley = cx.layout(&DocText::new(&runs));
                let at = page.min + vec2(line.x as f32 * scale, (line.baseline - line.size) as f32 * scale);
                cx.clipped(page, |cx| cx.with_draw(|draw| draw.galley(at, &galley)));
            }
            return;
        }
        match layout {
            // The outline's pages are all text pages.
            "outline" => {}
            "slides" => {
                if let Some(i) = on_page.first() {
                    // Scaled to fit: the slide on the paper inside its margin, as the PDF places it.
                    let rect = if fit {
                        let margin = turappt_engine::cmd::file::FIT_MARGIN as f32 * scale;
                        let room = page.shrink(margin);
                        let width = room.width().min(room.height() / aspect.max(0.01));
                        Rect::from_center_size(page.center(), vec2(width, width * aspect))
                    } else {
                        page
                    };
                    draw_slide(*i, rect);
                }
            }
            "notes" => {
                if let Some(i) = on_page.first() {
                    let width = page.width() * 0.75;
                    let rect =
                        Rect::from_min_size(pos2(page.center().x - width / 2.0, page.top() + page.height() * 0.08), vec2(width, width * aspect));
                    draw_slide(*i, rect);
                    let notes = doc.slides.get(*i).map(|slide| slide.notes_text()).unwrap_or_default();
                    let text_rect = Rect::from_min_max(
                        pos2(page.left() + page.width() * 0.12, rect.bottom() + 20.0 * scale),
                        page.max - vec2(page.width() * 0.12, 30.0 * scale),
                    );
                    let runs = [DocRun::new(notes, FontRef::proportional(), (11.0 * scale).clamp(5.0, 13.0), DataColor::new(Color32::from_gray(30)))];
                    let mut text = DocText::new(&runs);
                    text.wrap = Some(text_rect.width());
                    let galley = cx.layout(&text);
                    cx.clipped(text_rect, |cx| cx.with_draw(|draw| draw.galley(text_rect.min, &galley)));
                }
            }
            _ => {
                let (cols, rows) = match per {
                    1 => (1, 1),
                    2 => (1, 2),
                    3 => (1, 3),
                    4 => (2, 2),
                    6 => (2, 3),
                    _ => (3, 3),
                };
                let inner = page.shrink2(vec2(page.width() * 0.08, page.height() * 0.07));
                let slide_area = if per == 3 { Rect::from_min_size(inner.min, vec2(inner.width() * 0.5, inner.height())) } else { inner };
                let cell = vec2(slide_area.width() / cols as f32, slide_area.height() / rows as f32);
                for (k, i) in on_page.iter().enumerate() {
                    let (column, row) = ((k % cols) as f32, (k / cols) as f32);
                    let rect = Rect::from_min_size(slide_area.min + vec2(column * cell.x, row * cell.y), cell).shrink(cell.x.min(cell.y) * 0.08);
                    let width = rect.width().min(rect.height() / aspect.max(0.01));
                    let slide_rect = Rect::from_center_size(rect.center(), vec2(width, width * aspect));
                    draw_slide(*i, slide_rect);
                    if per == 3 {
                        for line in 1..=5 {
                            let y = slide_rect.top() + slide_rect.height() * line as f32 / 6.0;
                            cx.data_shapes([Shape::line_segment(
                                [pos2(inner.center().x + 10.0, y), pos2(inner.right(), y)],
                                Stroke::new(0.8, Color32::from_gray(150)),
                            )]);
                        }
                    }
                }
            }
        }
    };
    Stack::new().sizing(Sizing::FillWidth).gap(Gap::Row).show(ui, |ui, _| {
        Picture::painter("Print preview", ThumbAspect::from_ratio(pw / ph.max(1.0)), paint_page).extent(PictureSize::Fit).show(ui);
        // PanePager reports only the input delivered to this pass; a second pass cannot repeat its step.
        match (PanePager {
            shown: if count == 0 { 0 } else { index + 1 },
            count,
            shown_label: None,
            back: index > 0,
            next: index < last,
            unit: PagerUnit::Page,
        })
        .show(ui)
        {
            Some(PagerStep::Back) => bs.preview_page = index.saturating_sub(1),
            Some(PagerStep::Next) => bs.preview_page = (index + 1).min(last),
            None => {}
        }
    });
}

/// A required choice keeps its value when the list clears, while all selection changes use one mapping.
fn choose(
    ui: &mut Ui,
    label: &'static str,
    rows: &[(&'static str, &'static str, &'static str, Option<Icon>)],
    current: &'static str,
) -> &'static str {
    let source = keyed(rows, |row| row.0).with_text(|row| std::borrow::Cow::Borrowed(row.1));
    let output = List::new(tl!(label))
        .select(SelectMode::Single)
        .sizing(Sizing::Content)
        .natural_height(true)
        .selection(Bind::given(Selection::single(current)))
        .show_items(ui, &source, &mut |key, _| {
            let (_, label, detail, icon) = rows.iter().find(|row| row.0 == *key).copied().unwrap_or(("", "", "", None));
            let mut row = ListRow::new(label);
            if !detail.is_empty() {
                row = row.lines(detail);
            }
            if let Some(icon) = icon {
                row = row.icon(icon.id().into());
            }
            row
        });
    let mut selected = Some(current);
    for event in output.events {
        if let CollectionEvent::Selection { change, .. } = event {
            match change {
                SelectionChange::Set(keys) => selected = keys.last().copied(),
                SelectionChange::Toggle(key) => selected = if selected == Some(key) { None } else { Some(key) },
                SelectionChange::Clear => selected = None,
                _ => {}
            }
        }
    }
    selected.unwrap_or(current)
}

/// Export a copy as a PDF, handouts or a selected document or picture type.
pub(super) fn export(app: &mut SlideApp, ui: &mut Ui, _cx: &mut BodyCx<'_>, bs: &mut Backstage) {
    // The tasks stand as Open's places do: a side-menu-wide list, a rule, then the chosen task.
    Row::new().fill_width().show(ui, |ui, _| {
        let tasks = [
            ("pdf", "Create PDF Document", "", Some(Icon::File)),
            ("handouts", "Create Handouts", "", Some(Icon::Notes)),
            ("type", "Change File Type", "", Some(Icon::Export)),
        ];
        let current = match bs.export {
            ExportTask::Pdf => "pdf",
            ExportTask::Handouts => "handouts",
            ExportTask::FileType => "type",
        };
        Stack::new().least_width(LeastWidth::SideMenu).show(ui, |ui, _| {
            bs.export = match in_places(ui, |ui| choose(ui, "Export", &tasks, current)) {
                "handouts" => ExportTask::Handouts,
                "type" => ExportTask::FileType,
                _ => ExportTask::Pdf,
            };
        });
        let _ = Divider::vertical().show(ui);
        Stack::new().wrap_width(WrapWidth::Column).show(ui, |ui, _| match bs.export {
            ExportTask::Pdf => {
                Text::new(tl!("Create a PDF Document")).role(TypeRole::Heading).show(ui);
                Text::new(format!("• {}", tl!("Keeps the layout, fonts and pictures"))).show(ui);
                Text::new(format!("• {}", tl!("Opens on any device with a PDF viewer"))).show(ui);
                Text::new(format!("• {}", tl!("The presentation keeps its own file"))).show(ui);
                Checkbox::new(Bind::bound(&mut bs.pdf_hidden)).label(tl!("Include hidden slides")).show(ui);
                Checkbox::new(Bind::bound(&mut bs.pdf_comments))
                    .label(tl!("Include comments"))
                    .tooltip(tl!("A page of each slide's comments and replies after the slide"))
                    .show(ui);
                if Button::new("Create PDF").icon(Icon::File.id()).arrangement(Arrangement::Stacked).show(ui).clicked() {
                    app.export_as("pdf", json!({"includeHidden": bs.pdf_hidden, "comments": bs.pdf_comments}));
                }
            }
            ExportTask::Handouts => {
                Text::new(tl!("Create Handouts")).role(TypeRole::Heading).show(ui);
                Text::new(format!("• {}", tl!("Several slides on each page of a PDF"))).show(ui);
                Text::new(format!("• {}", tl!("Three a page leaves lines for notes"))).show(ui);
                Text::new(format!("• {}", tl!("Print them for your audience"))).show(ui);
                let entries: Vec<_> = LAYOUTS
                    .iter()
                    .filter(|(id, _)| id.starts_with('h'))
                    .map(|(id, _)| {
                        let per = per_page(id);
                        let label = if per == 1 { "1 slide per page".to_string() } else { format!("{per} slides per page") };
                        Entry::new(per as u8, label)
                    })
                    .collect();
                Field::new(tl!("Slides per page")).show(ui, |ui, _| {
                    Select::new(tl!("Slides per page"), Bind::bound(&mut bs.handouts_per_page), &entries).show(ui);
                });
                if Button::new("Create Handouts").icon(Icon::Notes.id()).arrangement(Arrangement::Stacked).show(ui).clicked() {
                    app.export_as("pdf", json!({"layout": "handouts", "perPage": bs.handouts_per_page, "comments": false}));
                }
            }
            ExportTask::FileType => {
                Text::new(tl!("Change File Type")).role(TypeRole::Heading).show(ui);
                let types: Vec<_> =
                    SAVE_TYPES.iter().copied().filter(|entry| entry.0 != "pdf").map(|(id, label, detail)| (id, label, detail, None)).collect();
                bs.file_type = choose(ui, "File type", &types, bs.file_type);
                let png = matches!(bs.file_type, "png" | "pngAll");
                if png {
                    Checkbox::new(Bind::bound(&mut bs.png_transparent))
                        .label(tl!("Transparent background"))
                        .tooltip(tl!("Leave the slide background out: only what is on the slide is drawn"))
                        .show(ui);
                }
                if Button::new("Save As")
                    .icon(Icon::SaveAs.id())
                    .arrangement(Arrangement::Stacked)
                    .enabled(types.iter().any(|entry| entry.0 == bs.file_type))
                    .show(ui)
                    .clicked()
                {
                    let extra = if png && bs.png_transparent { json!({"transparentBackground": true}) } else { json!({}) };
                    app.export_as(bs.file_type, extra);
                }
            }
        });
    });
}
