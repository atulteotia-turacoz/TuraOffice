use super::draw::{Block, Look, rgb_of};
use super::{
    Baseline, CellRef, Font, HAlign, MAX_COLS, Page, Point, RangeRef, ReadingOrder, Sheet, Style, StyleTable, TextDirection, Underline, VAlign,
    Value, Workbook, rich,
};
use crate::number_fit::{self, NumberWidth, fitted_width, general_chars};
use crate::text_fit::{self, NamedText, Wrapping};
use turaexcel_model::ErrorPrintMode;
use unicode_segmentation::UnicodeSegmentation;

pub(super) const PAD_PX: f32 = 2.0;

/// Most lines [`wrap_lines`] returns (it may return one more, the rest of a paragraph).
const MAX_WRAP_LINES: usize = 2000;

pub(super) struct TextLine {
    pub(super) text: String,
    pub(super) direction: TextDirection,
}

/// Word-wraps `text` to `width` points, keeping each paragraph's base direction on every
/// continuation line.
///
/// Widths are kept as running sums of glyph widths (the sum `text_width` makes), so each
/// character is measured once: re-measuring the line for every word, or the rest of an
/// over-long word for every piece cut from it, made a long paragraph or word quadratic.
/// A paragraph whose width is not that sum is measured as drawn by [`wrap_measured_paragraph`].
pub(super) fn wrap_lines(text: &str, font: Font, size: f32, width: f32, direction: TextDirection) -> Vec<TextLine> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let direction = direction.resolve(para);
        if turaexcel_pdf::width_is_char_sum(font, para, direction) {
            wrap_summed_paragraph(para, font, size, width, direction, &mut out);
        } else {
            let fits = |s: &str| turaexcel_pdf::text_width_with_direction(font, size, s, direction) <= width;
            wrap_measured_paragraph(para, &fits, direction, &mut out);
        }
        if out.len() > MAX_WRAP_LINES {
            return out;
        }
    }
    out
}

fn wrap_summed_paragraph(para: &str, font: Font, size: f32, width: f32, direction: TextDirection, out: &mut Vec<TextLine>) {
    let units = |range: std::ops::Range<usize>| para.get(range).unwrap_or_default().chars().map(|c| f64::from(font.char_width(c))).sum();
    let fits = |units: f64| units as f32 * size / 1000.0 <= width;
    let mut lines = Vec::new();
    let rule = Wrapping { width: &units, line_fits: &fits, word_fits: &fits, at_hyphens: false };
    rule.wrap(para, MAX_WRAP_LINES.saturating_sub(out.len()), &mut lines);
    out.extend(lines.into_iter().map(|line| TextLine { text: para.get(line).unwrap_or_default().to_string(), direction }));
}

/// One paragraph of [`wrap_lines`] whose width is not a sum of character widths (shaped Arabic,
/// right-to-left reordering or bidi controls), measuring each candidate line as drawn.
fn wrap_measured_paragraph(para: &str, fits: &impl Fn(&str) -> bool, direction: TextDirection, out: &mut Vec<TextLine>) {
    let mut line = String::new();
    for word in para.split(' ') {
        if !line.is_empty() {
            let candidate = format!("{line} {word}");
            if fits(&candidate) {
                line = candidate;
                continue;
            }
            out.push(TextLine { text: std::mem::take(&mut line), direction });
        }
        line = if fits(word) { word.to_string() } else { break_measured_word(word, fits, direction, out) };
        if out.len() > MAX_WRAP_LINES {
            return;
        }
    }
    out.push(TextLine { text: line, direction });
}

/// Cuts `word` into the longest grapheme prefixes that fit (at least one grapheme each), pushes
/// all but the last to `out` and returns the last. Each cut gallops from one grapheme, so it
/// measures prefixes about as long as the piece rather than the rest of the word.
fn break_measured_word(word: &str, fits: &impl Fn(&str) -> bool, direction: TextDirection, out: &mut Vec<TextLine>) -> String {
    let ends: Vec<usize> = word.grapheme_indices(true).map(|(i, g)| i + g.len()).collect();
    let (mut start, mut first) = (0, 0);
    loop {
        let len = ends.len().saturating_sub(first);
        let end = |count: usize| ends.get(first + count.saturating_sub(1)).copied().unwrap_or(word.len());
        let fits_prefix = |count: usize| fits(word.get(start..end(count)).unwrap_or_default());
        let (mut fit, mut over, mut probe) = (1, len + 1, 2);
        while fit < len {
            let count = probe.min(len);
            if fits_prefix(count) {
                fit = count;
                probe = count.saturating_mul(2);
            } else {
                over = count;
                break;
            }
        }
        if fit >= len {
            return word.get(start..).unwrap_or_default().to_string();
        }
        while over - fit > 1 {
            let mid = fit + (over - fit) / 2;
            if fits_prefix(mid) {
                fit = mid;
            } else {
                over = mid;
            }
        }
        let cut = end(fit);
        out.push(TextLine { text: word.get(start..cut).unwrap_or_default().to_string(), direction });
        start = cut;
        first += fit;
        if out.len() > MAX_WRAP_LINES {
            return word.get(start..).unwrap_or_default().to_string();
        }
    }
}

pub(super) fn font_for(style: &Style) -> Font {
    Font::styled(Font::family_for(&style.font.name), style.font.bold, style.font.italic)
}

fn text_direction(order: ReadingOrder) -> TextDirection {
    match order {
        ReadingOrder::Context => TextDirection::Context,
        ReadingOrder::LeftToRight => TextDirection::LeftToRight,
        ReadingOrder::RightToLeft => TextDirection::RightToLeft,
    }
}

/// The alignment a cell is laid out with before a right-to-left sheet is mirrored. Explicit Left
/// and Right are swapped there, as in the grid, so they print on the side the user chose.
fn text_align(align: HAlign, value: &Value, direction: TextDirection, right_to_left_sheet: bool) -> HAlign {
    match align {
        HAlign::General => match value {
            Value::Number(_) => HAlign::Right,
            Value::Bool(_) | Value::Error(_) => HAlign::Center,
            _ if direction == TextDirection::RightToLeft && !right_to_left_sheet => HAlign::Right,
            _ => HAlign::Left,
        },
        HAlign::Left if right_to_left_sheet => HAlign::Right,
        HAlign::Right if right_to_left_sheet => HAlign::Left,
        HAlign::CenterAcross | HAlign::Distributed => HAlign::Center,
        HAlign::Justify | HAlign::Fill => HAlign::Left,
        other => other,
    }
}

/// Is a cell free for text to overflow into?
pub(super) fn empty_for_overflow(sh: &Sheet, c: CellRef, merges: &[RangeRef]) -> bool {
    sh.value_ref(c).is_none_or(|v| v.is_empty()) && !merges.iter().any(|m| m.contains(c))
}

fn extend_text_bounds(sh: &Sheet, c: CellRef, free: impl Fn(CellRef) -> bool, k: f32, need: f32, align: HAlign, bounds: (f32, f32)) -> (f32, f32) {
    let (mut clip_l, mut clip_r) = bounds;
    let grow = |dir: i64, mut remaining: f32| -> f32 {
        let mut ext = 0.0;
        let mut col = c.col as i64 + dir;
        while remaining > 0.0 && col >= 0 && col < MAX_COLS as i64 {
            let nc = CellRef::new(c.row, col as u32);
            if !free(nc) {
                break;
            }
            let width = sh.col_width(nc.col) * k;
            ext += width;
            remaining -= width;
            col += dir;
            if ext > 20_000.0 {
                break;
            }
        }
        ext
    };
    match align {
        HAlign::Right => clip_l -= grow(-1, need),
        HAlign::Center => {
            clip_l -= grow(-1, need / 2.0);
            clip_r += grow(1, need / 2.0);
        }
        _ => clip_r += grow(1, need),
    }
    (clip_l, clip_r)
}

/// Unscaled width of the empty Center Across Selection cells right of `c`, which its text is centred over too.
pub(super) fn center_across_width(styles: &StyleTable, sh: &Sheet, c: CellRef, merges: &[RangeRef]) -> f32 {
    let mut ext = 0.0;
    let mut col = c.col + 1;
    while col < MAX_COLS && ext < 20_000.0 {
        let nc = CellRef::new(c.row, col);
        if !empty_for_overflow(sh, nc, merges) || styles.get(sh.style_id(nc)).align.h != HAlign::CenterAcross {
            break;
        }
        ext += sh.col_width(col);
        col += 1;
    }
    ext
}

#[cfg(test)]
thread_local! {
    /// How often this thread formatted a cell value for print (tests check each cell is formatted once).
    pub(super) static FORMAT_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A printed cell's value through the look's number format `code`.
fn format_for_print(v: &Value, code: &str, wb: &turaexcel_model::Workbook) -> turaexcel_numfmt::Formatted {
    #[cfg(test)]
    FORMAT_CALLS.with(|n| n.set(n.get() + 1));
    crate::display::format(v, code, wb)
}

/// `text` with a single space where a `*x` repeat fill would expand (at byte `fill.1`), as
/// [`crate::display::value_text_as`] gives it.
fn with_fill_space(mut text: String, fill: Option<(char, usize)>) -> String {
    if let Some((_, pos)) = fill
        && pos <= text.len()
        && text.is_char_boundary(pos)
    {
        text.insert(pos, ' ');
    }
    text
}

/// `text` without the space [`with_fill_space`] put in it.
fn without_fill_space(text: &str, fill: Option<(char, usize)>) -> String {
    let mut text = text.to_string();
    if let Some((_, pos)) = fill
        && text.get(pos..).is_some_and(|rest| rest.starts_with(' '))
    {
        text.remove(pos);
    }
    text
}

pub(super) struct TextPlacement<'a> {
    pub cell: CellRef,
    pub look: &'a Look,
    pub rect: (f32, f32, f32, f32),
    pub merged: bool,
    pub merges: &'a [RangeRef],
    pub limits: (f32, f32),
}

/// Text that replaces the formatted value when printing or previewing a cell.
pub fn cell_print_text_override(wb: &Workbook, sh: &Sheet, c: CellRef, value: &Value) -> Option<String> {
    let error_text = match (value, sh.print.error_print_mode) {
        (Value::Error(_), Some(ErrorPrintMode::Blank)) => Some(""),
        (Value::Error(_), Some(ErrorPrintMode::Dash)) => Some("--"),
        (Value::Error(_), Some(ErrorPrintMode::Na)) => Some("#N/A"),
        _ => None,
    };
    if sh.show_formulas
        && (error_text.is_none() || sh.cell(c).is_some_and(|cell| cell.formula.is_some()) && !crate::display::formula_hidden(wb, sh, c))
    {
        return Some(crate::display::cell_text(wb, sh, c));
    }
    error_text.map(str::to_owned)
}

fn text_for_print(
    b: &Block,
    placement: &TextPlacement<'_>,
    value: &Value,
    formatted: turaexcel_numfmt::Formatted,
    size: f32,
    room: f32,
    stacked: bool,
) -> String {
    if let Some(text) = cell_print_text_override(b.wb, b.sh, placement.cell, value) {
        return text;
    }
    if placement.look.style.num_fmt.as_str() == "General"
        && let Value::Number(n) = value
    {
        let max_chars = if stacked {
            number_fit::stacked_chars(room, size).min(11)
        } else {
            general_chars(&placement.look.style.font, turaexcel_pdf::text_width(font_for(&placement.look.style), size, "0"), room, b.k)
        };
        return turaexcel_numfmt::format_general_fit_in(*n, max_chars, b.wb.region).unwrap_or_else(|| "#".repeat(max_chars));
    }
    // The look's code, which a conditional format can override (#1163), formatted once by the caller.
    with_fill_space(formatted.text, formatted.fill)
}

/// A number in its cell: its text and natural width as laid out so far, and the room it has.
struct NumberCell<'a> {
    text: &'a str,
    code: &'a str,
    width: f32,
    fill: Option<(char, usize)>,
    font: Font,
    size: f32,
    direction: TextDirection,
    /// Points per sheet pixel.
    k: f32,
    /// Shrink to Fit already made the text fit between the paddings.
    shrunk: bool,
    turned: bool,
    /// Between the paddings, and across the whole cell.
    inner: f32,
    room: f32,
}

/// A number changed to go in its cell.
struct FittedNumber {
    text: String,
    width: f32,
    /// How far it is squeezed across the page, or made smaller when it is turned.
    squeeze: f32,
    scale: f32,
    /// Space left beside it.
    inset: f32,
}

/// What to print for a number by the rule of [`fitted_width`]: its text without the fill space,
/// squeezed as far as needed, or `####`. `None` when it fits between the paddings as it is.
fn fit_number(cell: &NumberCell<'_>, style: &turaexcel_model::Font) -> Option<FittedNumber> {
    let measure = |text: &str| turaexcel_pdf::text_width_with_direction(cell.font, cell.size, text, cell.direction);
    let bare = without_fill_space(cell.text, cell.fill);
    let width = measure(&bare);
    let named = NumberWidth::of_value(style, &bare, cell.code).map(|n| n.scaled(cell.k));
    let fitted = if cell.shrunk { fitted_width(None, width, cell.inner, cell.inner) } else { fitted_width(named, width, cell.inner, cell.room) };
    let pad = (cell.room - cell.inner) / 2.0;
    let Some(fitted) = fitted else {
        let hash = turaexcel_pdf::text_width(cell.font, cell.size, "#").max(0.1);
        let text = "#".repeat(((cell.inner / hash).floor().max(1.0) as usize).min(255));
        return Some(FittedNumber { width: measure(&text), text, squeeze: 1.0, scale: 1.0, inset: pad });
    };
    if cell.width <= cell.inner + 0.01 {
        return None;
    }
    let factor = fitted / width.max(0.1);
    let (squeeze, scale) = if cell.turned { (1.0, factor) } else { (factor, 1.0) };
    Some(FittedNumber { text: bare, width, squeeze, scale, inset: pad.min(((cell.room - fitted) / 2.0).max(0.0)) })
}

/// Points a slanted number can reach over its neighbours.
const MAX_LEAN: f32 = 2000.0;

/// The width of line `i` as drawn, its formatted words in their own fonts.
fn line_drawn_width(rich: Option<&[Vec<rich::Piece>]>, i: usize, lines: &[TextLine], font: Font, size: f32) -> f32 {
    match (rich.and_then(|r| r.get(i)), lines.get(i)) {
        (Some(pieces), _) => rich::width(pieces),
        (None, Some(line)) => turaexcel_pdf::text_width_with_direction(font, size, &line.text, line.direction),
        (None, None) => 0.0,
    }
}

/// The scale and the space beside them of lines broken by the widths of the fonts their cell
/// names: all are squeezed alike, as far as the one that needs it most. `drawn` is the width of a
/// line as drawn.
fn fit_named_lines(lines: &[text_fit::Line], drawn: impl Fn(usize) -> f32, room: f32, pad: f32) -> (f32, f32) {
    let (mut squeeze, mut inset) = (1.0, pad);
    let inner = (room - 2.0 * pad).max(0.0);
    for (i, named) in lines.iter().enumerate() {
        let drawn = drawn(i);
        let shown = text_fit::line_width(named.width, drawn, inner, room);
        if drawn > 0.0 && shown < drawn {
            squeeze = f32::min(squeeze, shown / drawn);
        }
        inset = inset.min(((room - shown) / 2.0).max(0.0));
    }
    (squeeze, inset)
}

/// The same for one line, when it is drawn too wide for a room that it fits in the fonts its cell
/// names.
fn fit_named_line(named: &NamedText<'_>, drawn: f32, room: f32, pad: f32, k: f32) -> Option<(f32, f32)> {
    let inner = (room - 2.0 * pad).max(0.0);
    let shown = if drawn > inner { named.fitted_width(drawn, inner, room, k)? } else { return None };
    Some((shown / drawn, pad.min(((room - shown) / 2.0).max(0.0))))
}

/// Whether slanted text may lean over `cell`: over an empty one, and one slanted the same way.
fn leans_over(b: &Block, cell: CellRef, merges: &[RangeRef], rotation: i16) -> bool {
    empty_for_overflow(b.sh, cell, merges) || b.wb.styles.get(b.sh.style_id(cell)).align.rotation == rotation
}

/// The ways a number fits along its own direction rather than in its column.
#[derive(Clone, Copy)]
struct Turned {
    upright: bool,
    slanted: bool,
    stacked: bool,
}

impl Turned {
    fn of(align: &crate::model::Alignment, number: bool) -> Self {
        // Shrink to Fit goes by the column.
        let along = number && (align.wrap || !align.shrink);
        let slanted = !matches!(align.rotation.abs(), 0 | 90 | 255);
        Self { upright: along && align.rotation.abs() == 90, slanted: along && slanted, stacked: number && align.rotation == 255 }
    }
    /// The points a number has for itself. It may take the padding too, see `number_fit`.
    fn room(self, b: &Block, at: &TextPlacement<'_>, indent: f32, size: f32) -> f32 {
        let (_, _, w, h) = at.rect;
        if self.upright || self.stacked {
            return h;
        }
        if !self.slanted {
            return (w - indent).max(0.0);
        }
        let rot = at.look.style.align.rotation;
        let turned = |width: f32| number_fit::turned_room(rot, width, h, size);
        let reach = turned(f32::INFINITY) * (f32::from(rot.unsigned_abs())).to_radians().cos() + size;
        let free = |cell: CellRef| leans_over(b, cell, at.merges, rot);
        let (_, right) = extend_text_bounds(b.sh, at.cell, free, b.k, reach.min(MAX_LEAN) - w, HAlign::Left, (0.0, w));
        turned(if at.merged { w } else { right })
    }
}

/// A cell's lines as laid out, ready to draw.
struct Laid<'a> {
    lines: &'a [TextLine],
    font: Font,
    size: f32,
    color: [u8; 3],
    direction: TextDirection,
    /// How far the letters reach above and below the baseline, when that was measured.
    extents: Option<(f32, f32)>,
    line_h: f32,
    pad: f32,
    inset: f32,
}

impl Laid<'_> {
    /// The baseline of the first line in a cell at `y`, `h` high.
    fn first_baseline(&self, align: VAlign, y: f32, h: f32) -> f32 {
        let Self { size, line_h, pad, .. } = *self;
        let n = self.lines.len().max(1) as f32;
        let middle = matches!(align, VAlign::Center | VAlign::Justify | VAlign::Distributed);
        if let Some((ascent, descent)) = self.extents {
            // Marks above the letters are tall: in a tight row the padding gives way before they are cut.
            let pad = pad.min((h - (n - 1.0) * line_h - ascent - descent).max(0.0));
            return match align {
                VAlign::Top => y + pad + ascent,
                _ if middle => y + (h - (n - 1.0) * line_h - ascent - descent) / 2.0 + ascent,
                _ => y + h - pad - descent - (n - 1.0) * line_h,
            };
        }
        match align {
            VAlign::Top => y + pad + size * 0.8,
            _ if middle => y + (h - n * line_h) / 2.0 + line_h * 0.5 + size * 0.33,
            _ => y + h - pad - size * 0.22 - (n - 1.0) * line_h,
        }
    }

    /// Rotated text: anchored at the bottom-left (upward) or top-left (downward) of the cell.
    /// Wrapped lines stack rightward for upward text and leftward for downward text, so
    /// downward text starts its first line far enough in for the last to end at the left pad.
    fn draw_turned(&self, pg: &mut Page, b: &Block, (x, y, _, h): (f32, f32, f32, f32), rot: i16, upright_number: bool) {
        let Self { font, size, color, extents, line_h, pad, inset, .. } = *self;
        let deg = f32::from(rot).clamp(-90.0, 90.0);
        let angle = -deg.to_radians();
        let last = self.lines.len().saturating_sub(1) as f32;
        let glyph_ascent = extents.map_or(size * 0.8, |e| e.0);
        // A downward upright number starts at the top pad. Glyph ascent extends sideways.
        let downward_inset = if upright_number { 0.0 } else { glyph_ascent };
        for (i, t) in self.lines.iter().enumerate() {
            let i = i as f32;
            let (ox, oy) = if deg > 0.0 {
                (x + pad + glyph_ascent * deg.to_radians().sin() + i * line_h, y + h - inset)
            } else {
                (x + pad + (last - i) * line_h, y + inset + downward_inset)
            };
            let tw = turaexcel_pdf::text_width_with_direction(font, size, &t.text, t.direction);
            let (sn, cs) = angle.sin_cos();
            let (ascent, descent) = extents.unwrap_or((size * 0.8, size * 0.22));
            let ox = if b.sh.right_to_left { b.mirror_axis - ox - tw * cs - (ascent - descent) * sn } else { ox };
            pg.text_rotated_with_direction(Baseline { origin: Point::new(ox, oy), angle }, size, font, color, &t.text, t.direction);
        }
    }

    /// Vertical stacked text.
    fn draw_stacked(&self, pg: &mut Page, b: &Block, (x, y, w, h): (f32, f32, f32, f32), is_num: bool) {
        let Self { font, size, color, .. } = *self;
        let stacked: String = self.lines.iter().map(|line| line.text.as_str()).collect();
        let chars: Vec<&str> = stacked.graphemes(true).take(500).collect();
        // In a low row a number's digits move together, and the padding gives way before the last is cut.
        let (pitch, pad) = if is_num {
            let pitch = number_fit::stack_pitch(chars.len(), h, size);
            (pitch, self.pad.min((h - size * 0.8 - pitch * chars.len().saturating_sub(1) as f32).max(0.0)))
        } else {
            (self.line_h, self.pad)
        };
        let mut yy = y + pad + self.extents.map_or(size * 0.8, |e| e.0);
        for ch in chars {
            let cw = turaexcel_pdf::text_width(font, size, ch);
            pg.text_with_direction(Point::new(b.text_x(x + (w - cw) / 2.0, cw), yy), size, font, color, ch, self.direction);
            yy += pitch;
            if yy > y + h + pitch {
                break;
            }
        }
    }

    /// One line from `at`, `width` wide, with the lines `style` draws under and through it.
    fn draw_line(&self, pg: &mut Page, style: &turaexcel_model::Font, line: &TextLine, at: Point, width: f32) {
        let Self { font, size, color, .. } = *self;
        pg.text_with_direction(at, size, font, color, &line.text, line.direction);
        let thin = (size * 0.06).max(0.2);
        let mut across = |y: f32| pg.stroke_line(at.x, y, at.x + width, y, thin, color);
        if style.underline != Underline::None {
            across(at.y + size * 0.12);
            if matches!(style.underline, Underline::Double | Underline::DoubleAccounting) {
                across(at.y + size * 0.24);
            }
        }
        if style.strike {
            across(at.y - size * 0.3);
        }
    }
}

pub(super) fn draw_text(pg: &mut Page, b: &Block, placement: TextPlacement<'_>) {
    let TextPlacement { cell: c, look: l, rect, merged, merges, limits } = placement;
    let (x, y, w, h) = rect;
    let sh = b.sh;
    let wb = b.wb;
    let v = sh.value(c);
    if v.is_empty() || l.cf.as_ref().is_some_and(|cf| cf.hide_value) {
        return;
    }
    if !sh.show_zeros && v.as_f64() == Some(0.0) {
        return;
    }
    let st = &l.style;
    let mut size = st.font.size.clamp(1.0, 409.0) * b.scale;
    let font = font_for(st);
    let pad = PAD_PX * b.k;
    let indent = st.align.indent as f32 * 9.0 * b.k;
    let avail = (w - 2.0 * pad - indent).max(0.0);
    let upright_avail = (h - 2.0 * pad).max(0.0);
    let code = st.num_fmt.as_str();
    let formatted = format_for_print(&v, code, wb);
    let mut one_color = false;
    let mut color = formatted.color.and_then(turaexcel_numfmt::FormatColor::rgb).or_else(|| rgb_of(st.font.color, wb)).unwrap_or([0, 0, 0]);
    if l.cf.as_ref().and_then(|x| x.style.as_ref()).is_some_and(Style::names_color) {
        color = rgb_of(st.font.color, wb).unwrap_or([0, 0, 0]);
        one_color = true;
    }
    let is_num = matches!(v, Value::Number(_));
    let wrap = st.align.wrap && crate::display::cell_can_wrap(wb, sh, c, &v);
    let rot = st.align.rotation;
    let rotated = rot != 0 && rot != 255;
    let shown_number = is_num && !sh.show_formulas;
    let turned = Turned::of(&st.align, shown_number);
    let room = turned.room(b, &placement, indent, size);
    let fit_width = if turned.upright || turned.slanted { (room - 2.0 * pad).max(0.0) } else { avail };
    let fill = formatted.fill;
    let mut text = text_for_print(b, &placement, &v, formatted, size, room, rot == 255);
    if !wrap {
        text = text.replace(['\n', '\r'], " ");
    }
    if text.is_empty() {
        return;
    }
    let direction = text_direction(st.align.reading_order.unwrap_or_default()).resolve(&text);
    let mut tw = turaexcel_pdf::text_width_with_direction(font, size, &text, direction);
    let shrunk = st.align.shrink && !st.align.wrap && tw > fit_width && tw > 0.0;
    if shrunk {
        size = (size * fit_width / tw).max(1.0);
        tw = turaexcel_pdf::text_width_with_direction(font, size, &text, direction);
    }
    let (mut squeeze, mut inset) = (1.0, pad);
    let cell = NumberCell { text: &text, code, width: tw, fill, font, size, direction, k: b.k, shrunk, turned: rotated, inner: fit_width, room };
    if turned.stacked {
        text = without_fill_space(&text, fill);
        let most = number_fit::stacked_chars(h, size);
        if text.graphemes(true).nth(most).is_some() {
            text = "#".repeat(most.min(255));
        }
    } else if shown_number
        && !wrap
        && let Some(fit) = fit_number(&cell, &st.font)
    {
        (text, tw, squeeze, inset) = (fit.text, fit.width, fit.squeeze, fit.inset);
        size *= fit.scale;
    }
    let h_align = text_align(st.align.h, &v, direction, sh.right_to_left);
    // What fits and where text wraps goes by the fonts the cell names, see `text_fit`.
    let runs = sh.cell(c).and_then(turaexcel_model::Cell::rich_text);
    let named = NamedText::of(&st.font, runs, &text).filter(|_| !is_num && !shrunk && matches!(rot.abs(), 0 | 90)).map(|n| n.scaled(b.k));
    let text_room = if rotated { h } else { (w - indent).max(0.0) };
    let named_lines = named.as_ref().filter(|_| wrap).map(|n| n.lines(text_room.max(size), b.k, MAX_WRAP_LINES));
    // Rotated text wraps along its own direction: upright (±90°) text to the row height.
    let lines: Vec<TextLine> = match (wrap, rotated) {
        _ if let Some(named_lines) = &named_lines => {
            let line = |l: &text_fit::Line| text.get(l.range.clone()).unwrap_or_default().to_string();
            named_lines.iter().map(line).map(|text| TextLine { direction, text }).collect()
        }
        (true, false) => wrap_lines(&text, font, size, avail.max(size), direction),
        (true, true) if rot.abs() == 90 => wrap_lines(&text, font, size, upright_avail.max(size), direction),
        (true, true) => vec![TextLine { text: text.lines().next().unwrap_or_default().to_string(), direction }],
        (false, _) => vec![TextLine { text: text.clone(), direction }],
    };
    let rich = rich::pieces(b, c, &v, &lines, &rich::CellInk { font, size, color, one_color, upright: rot == 0 });
    tw = rich.as_deref().and_then(rich::only_width).unwrap_or(tw);
    if let Some(named_lines) = &named_lines {
        (squeeze, inset) = fit_named_lines(named_lines, |i| line_drawn_width(rich.as_deref(), i, &lines, font, size), text_room, pad);
        if rotated {
            size *= std::mem::replace(&mut squeeze, 1.0);
        }
    }
    let extents = lines
        .iter()
        .filter_map(|line| pg.text_vertical_extents_with_direction(font, size, &line.text, line.direction))
        .reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
        .map(|(ascent, descent)| (ascent.max(size * 0.8), descent.max(size * 0.22)));
    let line_h = extents.map_or(size * 1.2, |(ascent, descent)| (ascent + descent + size * 0.2).max(size * 1.2));
    let laid = Laid { lines: &lines, font, size, color, direction, extents, line_h, pad, inset };
    let first_baseline = laid.first_baseline(st.align.v, y, h);
    // Overflow into empty neighbours (single-line text, not merged).
    // Center Across Selection spans the empty Center Across cells to its right; the text stays within that run.
    let spans = st.align.h == HAlign::CenterAcross && !wrap && !merged && rot == 0;
    let across = if spans { center_across_width(&wb.styles, sh, c, merges) * b.k } else { 0.0 };
    let (mut clip_l, mut clip_r) = (x, x + w + across);
    let spills = !wrap && !merged && across <= 0.0;
    let one_line = named.as_ref().filter(|_| !wrap && !rotated);
    if spills && !is_num && rot.abs() != 90 && tw + 2.0 * pad + indent > w {
        let need = tw + 2.0 * pad + indent - w;
        (clip_l, clip_r) = extend_text_bounds(sh, c, |cell| empty_for_overflow(sh, cell, merges), b.k, need, h_align, (clip_l, clip_r));
    } else if spills && turned.slanted {
        let (sin, cos) = f32::from(rot.unsigned_abs()).to_radians().sin_cos();
        let need = pad + tw * cos + size * sin - w;
        (clip_l, clip_r) = extend_text_bounds(sh, c, |cell| leans_over(b, cell, merges, rot), b.k, need, HAlign::Left, (clip_l, clip_r));
    }
    let clip_l = clip_l.max(limits.0);
    let clip_r = clip_r.min(limits.1);
    if let Some(named) = one_line {
        let room = match h_align {
            HAlign::Center => 2.0 * (x + (w + across) / 2.0 - clip_l).min(clip_r - x - (w + across) / 2.0),
            _ => clip_r - clip_l - indent,
        };
        (squeeze, inset) = fit_named_line(named, tw, room, pad, b.k).unwrap_or((squeeze, inset));
    }
    pg.save();
    pg.clip_rect(b.text_x(clip_l, clip_r - clip_l), y, (clip_r - clip_l).max(0.0), h);
    if rotated {
        laid.draw_turned(pg, b, rect, rot, turned.upright);
        pg.restore();
        return;
    }
    if rot == 255 {
        laid.draw_stacked(pg, b, rect, is_num);
        pg.restore();
        return;
    }
    for (i, line) in lines.iter().enumerate() {
        let pieces = rich.as_ref().and_then(|r| r.get(i));
        let lw = line_drawn_width(rich.as_deref(), i, &lines, font, size);
        let shown_w = lw * squeeze;
        let lx = match h_align {
            HAlign::Right => x + w - inset - shown_w - indent,
            HAlign::Center => x + (w + across - shown_w) / 2.0,
            _ => x + inset + indent,
        };
        let ly = first_baseline + i as f32 * line_h;
        if ly - size > y + h || ly < y - line_h {
            continue;
        }
        let lx = b.text_x(lx, shown_w);
        // Each line is squeezed towards its own start.
        let squeezed = squeeze != 1.0;
        if squeezed {
            pg.save();
            pg.scale_x(lx, squeeze);
        }
        match pieces {
            Some(pieces) => rich::draw(pg, pieces, lx, ly),
            None => laid.draw_line(pg, &st.font, line, Point::new(lx, ly), lw),
        }
        if squeezed {
            pg.restore();
        }
    }
    pg.restore();
}
