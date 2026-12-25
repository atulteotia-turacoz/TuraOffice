//! Printed lines of a cell whose text has formatted words, each drawn in its own font.

use turaexcel_model::VertAlign;

use super::draw::{Block, rgb_of};
use super::text::TextLine;
use super::{CellRef, Color, Font, Page, Point, TextDirection, Underline, Value};

/// Size of raised and lowered text next to the text around it.
const SCRIPT_SCALE: f32 = 0.66;

/// A part of a line drawn in one font, with its baseline's distance from the line's.
pub(super) struct Piece {
    text: String,
    font: Font,
    size: f32,
    color: [u8; 3],
    drop: f32,
    underline: Underline,
    strike: bool,
}

/// How the cell itself is drawn: what a run without a font of its own takes.
pub(super) struct CellInk {
    pub(super) font: Font,
    pub(super) size: f32,
    pub(super) color: [u8; 3],
    /// A conditional format colours the whole cell, over the runs' own colours.
    pub(super) one_color: bool,
    /// The text isn't rotated.
    pub(super) upright: bool,
}

/// `lines` cut where the formatting of the cell's text changes, or `None` where one font draws
/// all of it: no formatted words, a text printed differently, or text that is rotated or runs
/// right to left.
pub(super) fn pieces(b: &Block, cell: CellRef, printed: &Value, lines: &[TextLine], ink: &CellInk) -> Option<Vec<Vec<Piece>>> {
    let Value::Text(printed) = printed else { return None };
    let stored = b.sh.cell(cell).filter(|_| ink.upright)?;
    let rich = stored.rich_text()?;
    let as_stored = |c: &char| !matches!(c, '\n' | '\r' | ' ');
    let same = |text: &str| rich.runs.iter().flat_map(|r| r.text.chars()).filter(as_stored).eq(text.chars().filter(as_stored));
    if !same(printed) || lines.iter().any(|l| l.direction != TextDirection::LeftToRight) {
        return None;
    }
    let own = &b.wb.styles.get(stored.style).font;
    // The size drawn, over the size the cell's font states.
    let scale = ink.size / own.size.clamp(1.0, 409.0);
    // Wrapping drops spaces and breaks but keeps the order of everything else.
    let mut source = rich.runs.iter().enumerate().flat_map(|(i, r)| r.text.chars().map(move |c| (i, c)));
    let mut current = 0;
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let mut cut: Vec<(usize, String)> = Vec::new();
        for ch in line.text.chars() {
            if as_stored(&ch) {
                current = source.by_ref().find(|(_, c)| *c == ch)?.0;
            }
            match cut.last_mut() {
                Some((run, text)) if *run == current => text.push(ch),
                _ => cut.push((current, ch.to_string())),
            }
        }
        let piece = |(run, text): (usize, String)| {
            let font = rich.runs.get(run).and_then(|r| r.font.as_ref());
            let f = font.unwrap_or(own);
            let mut piece = Piece { text, font: ink.font, size: ink.size, color: ink.color, drop: 0.0, underline: f.underline, strike: f.strike };
            if let Some(f) = font {
                piece.font = Font::styled(Font::family_for(&f.name), f.bold, f.italic);
                piece.size = f.size.clamp(1.0, 409.0) * scale;
                if !ink.one_color {
                    piece.color = if f.color == Color::Auto { [0, 0, 0] } else { rgb_of(f.color, b.wb).unwrap_or(ink.color) };
                }
                piece.drop = match f.vert {
                    VertAlign::Baseline => 0.0,
                    VertAlign::Superscript => -piece.size * 0.33,
                    VertAlign::Subscript => piece.size * 0.14,
                };
                if f.vert != VertAlign::Baseline {
                    piece.size *= SCRIPT_SCALE;
                }
            }
            piece
        };
        out.push(cut.into_iter().map(piece).collect());
    }
    Some(out)
}

impl Piece {
    fn width(&self) -> f32 {
        turaexcel_pdf::text_width_with_direction(self.font, self.size, &self.text, TextDirection::LeftToRight)
    }
}

pub(super) fn width(line: &[Piece]) -> f32 {
    line.iter().map(Piece::width).sum()
}

/// The width of a text of one line.
pub(super) fn only_width(lines: &[Vec<Piece>]) -> Option<f32> {
    let [line] = lines else { return None };
    Some(width(line))
}

pub(super) fn draw(pg: &mut Page, line: &[Piece], mut x: f32, y: f32) {
    for p in line {
        let (w, y) = (p.width(), y + p.drop);
        pg.text_with_direction(Point::new(x, y), p.size, p.font, p.color, &p.text, TextDirection::LeftToRight);
        let pen = (p.size * 0.06).max(0.2);
        let mut rule = |dy: f32| pg.stroke_line(x, y + p.size * dy, x + w, y + p.size * dy, pen, p.color);
        if p.underline != Underline::None {
            rule(0.12);
        }
        if matches!(p.underline, Underline::Double | Underline::DoubleAccounting) {
            rule(0.24);
        }
        if p.strike {
            rule(-0.3);
        }
        x += w;
    }
}
