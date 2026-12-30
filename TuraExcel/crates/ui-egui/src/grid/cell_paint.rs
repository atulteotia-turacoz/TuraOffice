use super::geo::Geo;
use super::{
    BorderLine, BorderStyle, CellRef, CfCache, CfLook, Color, Color32, FontId, HAlign, MAX_COLS, Painter, PatternType, Pos2, RangeRef, Rect, Sheet,
    Stroke, Style, Underline, VAlign, Value, Workbook, pos2, theme, vec2,
};
use turaexcel_engine::number_fit::{NumberWidth, fitted_width};

/// Resolved look of a cell for painting.
pub(super) struct Look {
    pub(super) style: Style,
    pub(super) fill: Option<Color32>,
    pub(super) text_color: Color32,
}

pub(super) fn col32(c: Color, wb: &Workbook, default: Color32) -> Color32 {
    c.resolve(&wb.theme).map(theme::color32).unwrap_or(default)
}

pub(super) fn numfmt_color(c: turaexcel_engine::numfmt::FormatColor) -> Color32 {
    c.rgb().map(|[r, g, b]| Color32::from_rgb(r, g, b)).unwrap_or(Color32::BLACK)
}

/// Last column of a Center Across Selection run starting at `start`: it extends over following columns (up to `limit`) while `continues` holds.
pub(super) fn center_across_end(start: u32, limit: u32, continues: impl Fn(u32) -> bool) -> u32 {
    let mut end = start;
    while end < limit && end + 1 < MAX_COLS && continues(end + 1) {
        end += 1;
    }
    end
}

pub(super) fn look(wb: &Workbook, si: usize, sh: &Sheet, c: CellRef, cf: &mut CfCache) -> (Look, Option<CfLook>) {
    let (style, cfl) = turaexcel_engine::cf::shown_style(wb, si, sh, c, cf);
    let mut fill = match style.fill.pattern {
        PatternType::None => None,
        PatternType::Solid => style.fill.fg.resolve(&wb.theme).map(theme::color32),
        _ => {
            // Patterns: approximate with a blend of foreground and background.
            let fg = style.fill.fg.resolve(&wb.theme).unwrap_or([0, 0, 0]);
            let bg = style.fill.bg.resolve(&wb.theme).unwrap_or([255, 255, 255]);
            Some(Color32::from_rgb(
                ((fg[0] as u16 + bg[0] as u16 * 3) / 4) as u8,
                ((fg[1] as u16 + bg[1] as u16 * 3) / 4) as u8,
                ((fg[2] as u16 + bg[2] as u16 * 3) / 4) as u8,
            ))
        }
    };
    if let Some(l) = &cfl
        && let Some(rgb) = l.scale_fill
    {
        fill = Some(theme::color32(rgb));
    }
    let text_color = col32(style.font.color, wb, Color32::BLACK);
    (Look { style, fill, text_color }, cfl)
}

/// Whether the cell shows its formula's text (Formulas › Show Formulas): then that text is drawn as
/// text, left aligned, overflowing and clipped like text, never as `####`.
pub(super) fn shows_formula(wb: &Workbook, sh: &Sheet, c: CellRef) -> bool {
    sh.show_formulas
        && (sh.cell(c).is_some_and(|x| x.formula.is_some()) || sh.data_table_at(c).is_some() && !turaexcel_engine::display::formula_hidden(wb, sh, c))
}

/// The value a cell is laid out as: its formula's text when it shows that (see [`shows_formula`]),
/// so the text is aligned, overflows and clips as text; otherwise the value itself.
pub(super) fn value_as_shown(wb: &Workbook, sh: &Sheet, c: CellRef, v: Value, text: &str) -> Value {
    if shows_formula(wb, sh, c) { Value::text(text) } else { v }
}

/// Whether a font or border colour is the automatic one: Automatic, or the theme's Text 1 untinted,
/// which files write for the default font. The dark grid draws it light; any other colour is drawn
/// as set.
pub(super) fn is_automatic_ink(c: Color) -> bool {
    matches!(c, Color::Auto | Color::Theme(1, 0))
}

/// The colour automatic text and lines take on the on-screen sheet: black in the light theme; in
/// the dark theme the grid's light text, or black or white against an explicit fill so it reads on
/// it. Display only: the file, printing and PDF keep black.
pub(super) fn automatic_ink(t: &theme::Tokens, fill: Option<Color32>) -> Option<Color32> {
    t.dark.then(|| fill.map_or(t.cell_text, ink_on))
}

/// A cell's look as the on-screen sheet shows it in the current theme (see [`automatic_ink`]).
/// Explicit fills and font colours stay as set.
pub(super) fn on_screen(mut lk: Look, t: &theme::Tokens) -> Look {
    if let Some(ink) = automatic_ink(t, lk.fill)
        && is_automatic_ink(lk.style.font.color)
    {
        lk.text_color = ink;
    }
    lk
}

/// Text for a value with General narrowing to the available width.
pub(super) fn display_text(
    wb: &Workbook,
    sh: &Sheet,
    c: CellRef,
    v: &Value,
    st: &Style,
    general_chars: impl FnOnce() -> usize,
) -> (String, Option<Color32>, bool, Option<(char, usize)>) {
    if sh.show_formulas
        && let Some(f) = sh.cell(c).and_then(|x| x.formula.as_ref())
    {
        return (format!("={}", f.text), None, false, None);
    }
    if sh.show_formulas
        && let Some(t) = sh.data_table_at(c)
        && !turaexcel_engine::display::formula_hidden(wb, sh, c)
    {
        return (format!("={}", t.formula_text()), None, false, None);
    }
    if !sh.show_zeros && v.as_f64() == Some(0.0) {
        return (String::new(), None, false, None);
    }
    let code = st.num_fmt.as_str();
    // A checkbox cell draws TRUE/FALSE (and empty) as a box; other values show as General.
    if code == "checkbox" && matches!(v, Value::Bool(_) | Value::Empty) {
        return (String::new(), None, false, None);
    }
    if code == "General"
        && let Value::Number(n) = v
    {
        let max_chars = general_chars();
        let text = turaexcel_engine::numfmt::format_general_fit_in(*n, max_chars, wb.region);
        return (text.unwrap_or_else(|| "#".repeat(max_chars)), None, true, None);
    }
    let f = turaexcel_engine::display::format(v, code, wb);
    (f.text, f.color.map(numfmt_color), f.numeric, f.fill)
}

pub(crate) fn wrapped_cell_text_y(valign: VAlign, rect: Rect, gh: f32, z: f32) -> f32 {
    let y_top = rect.top() + 1.5 * z;
    // Not clamped to `y_top`: text taller than the row overflows upward (Bottom) or both ways
    // (Center), and the cell's clip rect trims it, so Middle and Bottom stay distinct from Top.
    let y_bottom = rect.bottom() - gh - 0.5 * z;
    match valign {
        VAlign::Top => y_top,
        VAlign::Center | VAlign::Justify | VAlign::Distributed => (y_top + y_bottom) / 2.0,
        VAlign::Bottom => y_bottom,
    }
}

/// Bounds of the primary font's line boxes, excluding extra row height added only for fallbacks.
/// Centered fallbacks do not identify that baseline; empty or centered-only rows use their layout bounds.
pub(crate) fn galley_baseline_bounds(galley: &egui::Galley) -> (f32, f32) {
    let row_bounds = |row: &egui::epaint::text::PlacedRow| {
        row.glyphs
            .iter()
            .find(|glyph| {
                glyph.font_face_align == egui::epaint::text::FallbackAlign::Baseline
                    || (glyph.font_face_ascent == glyph.font_ascent && glyph.font_face_height == glyph.font_height)
            })
            .map_or((row.rect().top(), row.rect().bottom()), |glyph| {
                let top = row.pos.y + glyph.pos.y - glyph.font_ascent;
                (top, top + glyph.font_height)
            })
    };
    let first = galley.rows.first().map(|row| row_bounds(row).0);
    let last = galley.rows.last().map(|row| row_bounds(row).1);
    first.zip(last).unwrap_or((0.0, galley.size().y))
}

pub(crate) fn cell_text_y(valign: VAlign, rect: Rect, gh: f32, z: f32) -> f32 {
    let y_top = wrapped_cell_text_y(VAlign::Top, rect, gh, z);
    wrapped_cell_text_y(valign, rect, gh, z).max(y_top)
}

/// Where to put a `TextShape` holding a galley of `size` turned by `angle` (egui radians, so
/// negative for upward text) for it to sit in `rect` per the cell's alignment. egui turns the
/// galley about `pos`, its top-left corner, so the turned box is placed first and `pos` follows.
/// General keeps the text at the left. Bottom (the default) puts upward text at the bottom, but
/// downward text at the top, where it starts reading.
pub(crate) fn rotated_text_pos(rect: Rect, size: egui::Vec2, angle: f32, h: HAlign, v: VAlign, pad: f32, indent: f32) -> Pos2 {
    let rot = egui::emath::Rot2::from_angle(angle);
    let turned = Rect::from_points(&[vec2(0.0, 0.0), vec2(size.x, 0.0), vec2(0.0, size.y), size].map(|c| (rot * c).to_pos2()));
    let x = match h {
        HAlign::Center | HAlign::CenterAcross | HAlign::Distributed => rect.center().x - turned.width() / 2.0,
        HAlign::Right => rect.right() - pad - indent - turned.width(),
        _ => rect.left() + pad + indent,
    };
    let y = match v {
        VAlign::Center | VAlign::Justify | VAlign::Distributed => rect.center().y - turned.height() / 2.0,
        VAlign::Bottom if angle < 0.0 => rect.bottom() - pad - turned.height(),
        _ => rect.top() + pad,
    };
    pos2(x, y) - turned.min.to_vec2()
}

/// A merged range, where it is drawn, and the visible rows and columns.
#[derive(Clone, Copy)]
pub(super) struct MergedArea {
    pub(super) m: RangeRef,
    pub(super) rect: Rect,
    pub(super) rows: (u32, u32),
    pub(super) cols: (u32, u32),
}

/// The outline segments of merged area `m` drawn at `rect`: the top and left edges come from the
/// first row's and first column's cells, the bottom and right edges from the last row's and last
/// column's cells, one segment per visible cell (limited to the visible `rows` × `cols`).
pub(super) fn merged_edges(wb: &Workbook, si: usize, sh: &Sheet, geo: &Geo, area: MergedArea, cf: &mut CfCache) -> Vec<(BorderLine, [Pos2; 2])> {
    let MergedArea { m, rect, rows, cols } = area;
    let mut out = Vec::new();
    let (cs, ce) = (m.start.col.max(cols.0), m.end.col.min(cols.1));
    for col in cs..=ce {
        if sh.col_width(col) == 0.0 {
            continue;
        }
        let (x0, x1) = (geo.x(sh, col), geo.x_end(sh, col));
        let top = look(wb, si, sh, CellRef::new(m.start.row, col), cf).0.style.borders.top;
        let bottom = look(wb, si, sh, CellRef::new(m.end.row, col), cf).0.style.borders.bottom;
        out.push((top, [pos2(x0, rect.top()), pos2(x1, rect.top())]));
        out.push((bottom, [pos2(x0, rect.bottom()), pos2(x1, rect.bottom())]));
    }
    let (rs, re) = (m.start.row.max(rows.0), m.end.row.min(rows.1));
    for row in rs..=re {
        if sh.row_height(row) == 0.0 {
            continue;
        }
        let (y0, y1) = (geo.y(sh, row), geo.y_end(sh, row));
        let left = look(wb, si, sh, CellRef::new(row, m.start.col), cf).0.style.borders.left;
        let right = look(wb, si, sh, CellRef::new(row, m.end.col), cf).0.style.borders.right;
        out.push((left, [pos2(rect.left(), y0), pos2(rect.left(), y1)]));
        out.push((right, [pos2(rect.right(), y0), pos2(rect.right(), y1)]));
    }
    out
}

/// One cell's text as a layout job, wrapped at `wrap` (`f32::INFINITY`: one line). `slant` draws it
/// oblique, for an italic cell whose font has no italic face (see [`crate::fonts::is_slanted`]).
pub(super) fn cell_job(text: String, font: FontId, color: Color32, wrap: f32, slant: bool) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple(text, font, color, wrap);
    for section in &mut job.sections {
        section.format.italics = slant;
    }
    job
}

/// How the formatted words of a cell's text are drawn next to the rest of it.
pub(super) struct RunLook<'a> {
    pub(super) wb: &'a Workbook,
    /// The cell's font, its text colour and whether its italic is imitated: what a run without a
    /// font of its own takes.
    pub(super) cell: &'a turaexcel_engine::model::Font,
    pub(super) color: Color32,
    pub(super) slant: bool,
    /// A conditional format colours the whole cell, over the runs' own colours.
    pub(super) one_color: bool,
    /// What a run's automatic colour is drawn in on the dark grid ([`automatic_ink`]).
    pub(super) auto_ink: Option<Color32>,
}

/// Size of raised and lowered text next to the text around it.
const SCRIPT_SCALE: f32 = 0.66;

/// [`cell_job`] for a text with formatted runs: each in its own font, size, colour, underline and
/// strikethrough, superscripts raised and subscripts lowered. `font` is the cell's font as drawn,
/// which carries the zoom (and Shrink to fit) the runs' sizes take too. `one_line` leaves out the
/// line breaks, as a cell without Wrap Text does.
pub(super) fn rich_job(
    rich: &turaexcel_engine::model::RichText,
    look: &RunLook<'_>,
    font: &FontId,
    one_line: bool,
    wrap: f32,
) -> egui::text::LayoutJob {
    use turaexcel_engine::model::VertAlign;
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap;
    let scale = font.size / look.cell.size.clamp(1.0, 409.0);
    for run in &rich.runs {
        let text = if one_line { run.text.replace(['\n', '\r'], "") } else { run.text.clone() };
        let own = run.font.as_ref();
        let f = own.unwrap_or(look.cell);
        let color = own.filter(|_| !look.one_color).map_or(look.color, |f| match look.auto_ink {
            Some(ink) if is_automatic_ink(f.color) => ink,
            _ => col32(f.color, look.wb, Color32::BLACK),
        });
        let mut format = egui::TextFormat { font_id: font.clone(), color, italics: look.slant, ..Default::default() };
        if let Some(f) = own {
            let size = if f.size.is_finite() { f.size.clamp(1.0, 409.0) * scale } else { font.size };
            format.font_id = FontId::new(size, theme::cell_family(&f.name, f.bold, f.italic));
            format.italics = f.italic && crate::fonts::is_slanted(&f.name, f.bold);
            if f.vert != VertAlign::Baseline {
                format.font_id.size *= SCRIPT_SCALE;
                format.valign = if f.vert == VertAlign::Superscript { egui::Align::TOP } else { egui::Align::BOTTOM };
            }
        }
        if f.underline != Underline::None {
            format.underline = Stroke::new(1.0, color);
        }
        if f.strike {
            format.strikethrough = Stroke::new(1.0, color);
        }
        job.append(&text, 0.0, format);
    }
    job
}

/// Paints one cell's text; `bold_dx` > 0 paints it again that far right, to thicken a bold cell
/// whose font has no bold face (see [`crate::fonts::is_emboldened`]).
pub(super) fn paint_cell_galley(p: &Painter, pos: Pos2, galley: std::sync::Arc<egui::Galley>, color: Color32, bold_dx: f32) {
    if bold_dx > 0.0 {
        p.galley(pos + egui::vec2(bold_dx, 0.0), galley.clone(), color);
    }
    p.galley(pos, galley, color);
}

/// The most letters are drawn closer together to squeeze a number, in ems; past it the font shrinks.
const MAX_TIGHTENING: f32 = 0.08;

/// A line that is squeezed from its natural width `drawn` to `width`.
pub(super) struct Squeezed {
    pub(super) chars: usize,
    pub(super) drawn: f32,
    pub(super) width: f32,
}

/// Lays out text squeezed as far as the one of its `lines` that needs it most: the letters close up
/// and, where that would set them on top of each other, get smaller too. `layout` lays the text out
/// in a font with extra letter spacing.
pub(super) fn squeezed_galley(
    lines: &[Squeezed],
    font: &FontId,
    layout: impl Fn(FontId, f32) -> std::sync::Arc<egui::Galley>,
) -> std::sync::Arc<egui::Galley> {
    let gaps = |line: &Squeezed| line.chars.saturating_sub(1).max(1) as f32;
    let tightest = MAX_TIGHTENING * font.size;
    let needed = lines.iter().map(|l| (l.drawn - l.width) / gaps(l)).fold(0.0, f32::max);
    if needed <= tightest {
        return layout(font.clone(), -needed);
    }
    // Spacing and advances both scale with the size.
    let scale = lines.iter().map(|l| l.width / (l.drawn - tightest * gaps(l)).max(1.0)).fold(1.0, f32::min).max(0.05);
    layout(FontId::new(font.size * scale, font.family.clone()), -tightest * scale)
}

/// The room a number has across its cell, or along it when it is upright.
pub(super) struct NumberRoom {
    /// The number's width in the font the cell names, where that is known.
    pub(super) named: Option<NumberWidth>,
    /// Between the paddings, and with them.
    pub(super) inner: f32,
    pub(super) full: f32,
}

/// What to paint for the number `text` by the rule of `number_fit`, and the space left beside it:
/// squeezed where the font that draws it is wider than the one its column was sized for, or
/// `####`. `None` when `galley`, its plain layout, fits between the paddings.
pub(super) fn fitted_number(
    text: &str,
    font: &FontId,
    galley: &std::sync::Arc<egui::Galley>,
    room: &NumberRoom,
    layout: impl Fn(String, FontId, f32) -> std::sync::Arc<egui::Galley>,
) -> Option<(std::sync::Arc<egui::Galley>, f32)> {
    let w = galley.size().x;
    let pad = (room.full - room.inner) / 2.0;
    let Some(width) = fitted_width(room.named, w, room.inner, room.full) else {
        // Measured on `#` itself: it is wider than `0` in some fonts, and #### must fit its cell.
        let hash_w = layout("#".to_string(), font.clone(), 0.0).size().x.max(1.0);
        let n = (room.inner / hash_w).floor().max(1.0) as usize;
        return Some((layout("#".repeat(n), font.clone(), 0.0), pad));
    };
    if w <= room.inner {
        return None;
    }
    let galley = if w > width {
        squeezed_galley(&[Squeezed { chars: text.chars().count(), drawn: w, width }], font, |font, spacing| layout(text.to_string(), font, spacing))
    } else {
        galley.clone()
    };
    let inset = pad.min((room.full - galley.size().x).max(0.0) / 2.0);
    Some((galley, inset))
}

/// The smaller font that makes `text` fit in `room` points of width (Shrink to fit), or `None`
/// when it already fits at its own size.
pub(super) fn shrink_font(p: &Painter, text: &str, font: &FontId, room: f32) -> Option<FontId> {
    let natural = p.layout_no_wrap(text.to_string(), font.clone(), Color32::PLACEHOLDER).size().x;
    let room = room.max(1.0);
    if natural.is_nan() || natural <= room {
        return None;
    }
    // Glyph advances don't scale exactly linearly (rounding), so leave a little slack.
    let size = (font.size * room / natural * 0.97).max(1.0);
    Some(FontId::new(size, font.family.clone()))
}

/// Worksheet edges use a tighter double line. Keep the center distance in whole pixels so
/// egui's snapping preserves it as the cell edge moves between pixels.
pub(super) fn paint_worksheet_edge(p: &Painter, pts: [Pos2; 2], style: BorderStyle, col: Color32) {
    if style == BorderStyle::Double {
        let pixels_per_point = p.ctx().pixels_per_point();
        let center_distance_px = (2.0 * pixels_per_point).round().max(2.0);
        paint_double_border(p, pts, 0.5 * center_distance_px / pixels_per_point, col);
    } else {
        paint_border(p, pts, style, col);
    }
}

/// A line `points` wide as a whole number of physical pixels (at least one), in points.
///
/// At 150 % a 1-point line is 1.5 pixels wide; egui centres it on a pixel edge, so it lands as two
/// half-covered pixels: grey, soft gridlines and borders that testers on Windows laptops at 125 %,
/// 150 % and 175 % saw as blur. A whole number of pixels lands on whole pixels and stays crisp.
pub(crate) fn device_width(points: f32, pixels_per_point: f32) -> f32 {
    let ppp = if pixels_per_point.is_finite() && pixels_per_point > 0.0 { pixels_per_point } else { 1.0 };
    // 1.5 pixels round down to one, as the hairline a 100 % display shows.
    (points * ppp - 0.05).round().max(1.0) / ppp
}

fn paint_double_border(p: &Painter, [a, b]: [Pos2; 2], offset: f32, col: Color32) {
    let horiz = (a.y - b.y).abs() < 0.5;
    let off = if horiz { vec2(0.0, offset) } else { vec2(offset, 0.0) };
    let stroke = Stroke::new(device_width(1.0, p.ctx().pixels_per_point()), col);
    p.line_segment([a - off, b - off], stroke);
    p.line_segment([a + off, b + off], stroke);
}

pub(crate) fn paint_border(p: &Painter, pts: [Pos2; 2], style: BorderStyle, col: Color32) {
    let w = device_width(style.width(), p.ctx().pixels_per_point());
    let (a, b) = (pts[0], pts[1]);
    match style {
        BorderStyle::Double => paint_double_border(p, pts, 1.5, col),
        BorderStyle::Dashed
        | BorderStyle::MediumDashed
        | BorderStyle::DashDot
        | BorderStyle::MediumDashDot
        | BorderStyle::DashDotDot
        | BorderStyle::MediumDashDotDot
        | BorderStyle::SlantDashDot => {
            p.extend(egui::Shape::dashed_line(&[a, b], Stroke::new(w, col), 4.0, 2.0));
        }
        BorderStyle::Dotted | BorderStyle::Hair => {
            p.extend(egui::Shape::dotted_line(&[a, b], col, 2.0, w * 0.5));
        }
        _ => {
            p.line_segment([a, b], Stroke::new(w, col));
        }
    }
}

pub(super) fn paint_cf_icon(p: &Painter, r: Rect, set: &str, idx: usize) {
    let n = turaexcel_engine::cf::icon_count(set);
    let palette3 = [Color32::from_rgb(0xD1, 0x3B, 0x2F), Color32::from_rgb(0xF2, 0xB8, 0x2E), Color32::from_rgb(0x2E, 0x9E, 0x4F)];
    let col = if n <= 3 {
        palette3.get(idx).copied().unwrap_or(Color32::GRAY)
    } else {
        let t = idx as f32 / (n - 1).max(1) as f32;
        Color32::from_rgb(
            (0xD1 as f32 * (1.0 - t) + 0x2E as f32 * t) as u8,
            (0x3B as f32 * (1.0 - t) + 0x9E as f32 * t) as u8,
            (0x2F as f32 * (1.0 - t) + 0x4F as f32 * t) as u8,
        )
    };
    let lower = set.to_ascii_lowercase();
    if lower.contains("arrow") {
        let c = r.center();
        let s = r.width() / 2.0;
        let pts = if idx + 1 == n {
            vec![pos2(c.x, c.y - s), pos2(c.x + s, c.y + 0.1 * s), pos2(c.x - s, c.y + 0.1 * s)]
        } else if idx == 0 {
            vec![pos2(c.x, c.y + s), pos2(c.x - s, c.y - 0.1 * s), pos2(c.x + s, c.y - 0.1 * s)]
        } else {
            vec![pos2(c.x + s, c.y), pos2(c.x - 0.1 * s, c.y - s), pos2(c.x - 0.1 * s, c.y + s)]
        };
        p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
    } else if lower.contains("rating") || lower.contains("quarter") {
        p.circle_stroke(r.center(), r.width() / 2.0 - 0.5, Stroke::new(1.0, Color32::GRAY));
        let frac = idx as f32 / (n - 1).max(1) as f32;
        p.rect_filled(
            Rect::from_min_size(pos2(r.left() + 2.0, r.bottom() - 2.0 - (r.height() - 4.0) * frac), vec2(r.width() - 4.0, (r.height() - 4.0) * frac)),
            1.0,
            Color32::from_rgb(0x2B, 0x7C, 0xD3),
        );
    } else {
        p.circle_filled(r.center(), r.width() / 2.0 - 0.5, col);
    }
}

/// Black or white, whichever reads on `fill` (the threshold chart labels use).
pub(super) fn ink_on(fill: Color32) -> Color32 {
    let l = 0.299 * fill.r() as f32 + 0.587 * fill.g() as f32 + 0.114 * fill.b() as f32;
    if l < 150.0 { Color32::WHITE } else { Color32::BLACK }
}

/// The horizontal alignment to paint with. Cells are painted left to right and a right-to-left
/// sheet is mirrored afterwards, so an explicit Left or Right is swapped first to end up on the
/// side the user chose: Align Right stays on the right in either sheet direction, as in Excel.
/// General alignment is resolved from the value before this and follows the sheet direction.
pub(super) fn painted_halign(h: HAlign, rtl: bool) -> HAlign {
    match h {
        HAlign::Left if rtl => HAlign::Right,
        HAlign::Right if rtl => HAlign::Left,
        h => h,
    }
}
