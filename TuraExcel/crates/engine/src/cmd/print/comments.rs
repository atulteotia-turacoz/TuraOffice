//! Page Setup › Sheet › Comments and notes: what prints of a sheet's notes and threaded comments.
//!
//! - **At end of sheet**: after the sheet's own pages, pages that list each note and each
//!   threaded comment of the printed area (its cell, who wrote it, the text, then every reply),
//!   numbered and with headers and footers like the sheet's pages.
//! - **As displayed on sheet**: notes shown on the sheet (Show/Hide Note) print in their boxes
//!   over the cells. Threaded comments are never shown on a sheet, so they print only at the end,
//!   as in Excel.
//! - **None** (and no setting): neither prints.

use turaexcel_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef};
use turaexcel_model::{Comment, NoteBox, NoteCorner, NotePrintMode, Sheet};

use super::draw::Block;
use super::text::wrap_lines;
use super::{Font, Page, Point, TextDirection};

/// Text size of the comment pages and of printed note boxes, in points (before page scaling for
/// the boxes).
const SIZE: f32 = 10.0;
/// Line advance of the comment pages.
const LINE: f32 = SIZE * 1.3;
/// Indent of a comment's text under its heading.
const INDENT: f32 = 18.0;
/// Most lines one comment adds to the end pages: a comment pasted with a whole book in it must
/// not print thousands of pages.
const MAX_LINES_PER_COMMENT: usize = 400;
/// The fill of a printed note box (the sheet's note yellow).
const NOTE_FILL: [u8; 3] = [0xFF, 0xFF, 0xE1];

/// One line of a comment page.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CommentLine {
    pub(crate) text: String,
    pub(crate) bold: bool,
    /// Indented under its heading.
    pub(crate) indent: bool,
    pub(crate) direction: TextDirection,
}

/// The note box a note made here gets (as saved: one column right of its cell, about 144 x 79
/// pixels), for notes without a box from their file.
const DEFAULT_BOX: NoteBox = NoteBox {
    from: NoteCorner { col: 1, col_px: 15, row: 0, row_px: 2 },
    to: NoteCorner { col: 3, col_px: 15, row: 4, row_px: 16 },
    size_pt: Some((108.0, 59.25)),
};

/// The entries of one comment, as heading and text pairs: the note, or the thread and each reply,
/// for every thread on the cell.
fn entries(c: &Comment) -> Vec<(String, String)> {
    if !c.threaded {
        return vec![(format!("Note — {}", c.author), c.text.clone())];
    }
    let mut out = Vec::new();
    let threads = c
        .other_threads
        .iter()
        .map(|t| (&t.author, &t.text, &t.replies, t.resolved))
        .chain(std::iter::once((&c.author, &c.text, &c.replies, c.resolved)));
    for (author, text, replies, resolved) in threads {
        let state = if resolved { " (resolved)" } else { "" };
        out.push((format!("Comment — {author}{state}"), text.clone()));
        out.extend(replies.iter().map(|(who, reply)| (format!("Reply — {who}"), reply.clone())));
    }
    out
}

/// The pages listing the comments and notes of `area` for At end of sheet, each a list of lines
/// that fits `avail` (width and height in points); `area: None` lists the whole sheet's. Empty for
/// any other setting or without comments.
pub(crate) fn end_pages(
    sh: &Sheet,
    mode: Option<NotePrintMode>,
    area: Option<RangeRef>,
    avail: (f32, f32),
    max_pages: usize,
) -> Vec<Vec<CommentLine>> {
    if mode != Some(NotePrintMode::AtEnd) || max_pages == 0 {
        return vec![];
    }
    let per_page = ((avail.1 / LINE).floor() as usize).max(1);
    let mut lines: Vec<CommentLine> = Vec::new();
    let line = |text: String, bold: bool, indent: bool| CommentLine { direction: TextDirection::Auto.resolve(&text), text, bold, indent };
    for (cell, c) in sh.comments.iter().filter(|(cell, _)| area.is_none_or(|a| a.contains(**cell))) {
        if lines.len() / per_page >= max_pages {
            break;
        }
        let mut block = vec![line(format!("Cell: {}", cell.a1()), true, false)];
        for (heading, text) in entries(c) {
            block.push(line(heading, true, true));
            let wrapped = wrap_lines(&text, Font::Helvetica, SIZE, (avail.0 - 2.0 * INDENT).max(36.0), TextDirection::Auto);
            block.extend(wrapped.into_iter().map(|l| CommentLine { text: l.text, bold: false, indent: true, direction: l.direction }));
        }
        block.truncate(MAX_LINES_PER_COMMENT);
        // A comment that fits on a page starts on a new page rather than being split.
        let room = per_page - lines.len() % per_page;
        if block.len() > room && block.len() <= per_page && room < per_page {
            lines.extend(std::iter::repeat_n(line(String::new(), false, false), room));
        }
        lines.extend(block);
        lines.push(line(String::new(), false, false));
    }
    let mut pages: Vec<Vec<CommentLine>> = lines.chunks(per_page).map(<[CommentLine]>::to_vec).collect();
    // The blank line after the last comment never makes a page of its own.
    if pages.last().is_some_and(|p| p.iter().all(|l| l.text.is_empty())) {
        pages.pop();
    }
    pages.truncate(max_pages);
    pages
}

/// Draws one comment page's lines inside the margins (`left`, `top`).
pub(super) fn draw_end_page(pg: &mut Page, lines: &[CommentLine], left: f32, top: f32) {
    for (i, l) in lines.iter().enumerate() {
        if l.text.is_empty() {
            continue;
        }
        let font = if l.bold { Font::HelveticaBold } else { Font::Helvetica };
        let x = left + if l.indent { INDENT } else { 0.0 };
        let y = top + SIZE + i as f32 * LINE;
        pg.text_with_direction(Point::new(x, y), SIZE, font, [0, 0, 0], &l.text, l.direction);
    }
}

/// A note box's rectangle in sheet pixels: from its file, else the default box beside the cell.
fn box_rect(sh: &Sheet, cell: CellRef, b: Option<&NoteBox>) -> (f64, f64, f64, f64) {
    let b = b.unwrap_or(&DEFAULT_BOX);
    let col = |d: i64| u32::try_from((i64::from(cell.col) + d).clamp(0, i64::from(MAX_COLS) - 1)).unwrap_or(0);
    let row = |d: i64| u32::try_from((i64::from(cell.row) + d).clamp(0, i64::from(MAX_ROWS) - 1)).unwrap_or(0);
    let x0 = sh.col_left(col(b.from.col)) + f64::from(b.from.col_px);
    let y0 = sh.row_top(row(b.from.row)) + f64::from(b.from.row_px);
    let x1 = sh.col_left(col(b.to.col)) + f64::from(b.to.col_px);
    let y1 = sh.row_top(row(b.to.row)) + f64::from(b.to.row_px);
    let (w, h) = match b.size_pt {
        Some((w, h)) if w > 0.0 && h > 0.0 => (w / 0.75, h / 0.75),
        _ => ((x1 - x0).max(40.0), (y1 - y0).max(20.0)),
    };
    (x0, y0, w.min(2000.0), h.min(2000.0))
}

/// As displayed on sheet: the cells each shown note and its box cover, which print with the sheet.
pub(super) fn shown_note_extents(sh: &Sheet) -> Vec<RangeRef> {
    if sh.print.note_print_mode != Some(NotePrintMode::AsDisplayed) {
        return vec![];
    }
    sh.comments
        .iter()
        .filter(|(_, c)| c.visible && !c.threaded)
        .map(|(cell, c)| {
            let (x, y, w, h) = box_rect(sh, *cell, c.note_box.as_ref());
            let end = CellRef::new(sh.row_at(y + h), sh.col_at(x + w));
            RangeRef::new(*cell, *cell).union(&RangeRef::new(CellRef::new(sh.row_at(y), sh.col_at(x)), end))
        })
        .collect()
}

/// As displayed on sheet: draws the notes shown on the sheet whose box or cell overlaps the body
/// block of a page, each in its box with a line to its cell.
pub(super) fn draw_shown_notes(pg: &mut Page, sh: &Sheet, b: &Block) {
    if sh.print.note_print_mode != Some(NotePrintMode::AsDisplayed) {
        return;
    }
    let block = b.range();
    let (sx0, sy0) = (sh.col_left(block.start.col), sh.row_top(block.start.row));
    let (sx1, sy1) = (sh.col_left(block.end.col.saturating_add(1)), sh.row_top(block.end.row.saturating_add(1)));
    let (bx, by) = (b.xs.first().copied().unwrap_or(0.0), b.ys.first().copied().unwrap_or(0.0));
    let (bw, bh) = (b.xs.last().copied().unwrap_or(bx) - bx, b.ys.last().copied().unwrap_or(by) - by);
    let px = |x: f64| bx + ((x - sx0) as f32) * b.k;
    let py = |y: f64| by + ((y - sy0) as f32) * b.k;
    pg.save();
    pg.clip_rect(b.text_x(bx, bw), by, bw, bh);
    for (cell, c) in sh.comments.iter().filter(|(_, c)| c.visible && !c.threaded) {
        let r = box_rect(sh, *cell, c.note_box.as_ref());
        if r.0 >= sx1 || r.0 + r.2 <= sx0 || r.1 >= sy1 || r.1 + r.3 <= sy0 {
            continue;
        }
        let (x, y, w, h) = (px(r.0), py(r.1), r.2 as f32 * b.k, r.3 as f32 * b.k);
        let corner = (px(sh.col_left(cell.col.saturating_add(1))), py(sh.row_top(cell.row)));
        let x = b.text_x(x, w);
        let start = b.text_x(corner.0, 0.0);
        pg.stroke_line(start, corner.1, if sh.right_to_left { x + w } else { x }, y + 4.0 * b.k, 0.5, [0x40, 0x40, 0x40]);
        pg.fill_rect(x, y, w, h, NOTE_FILL);
        pg.rect_stroke(x, y, w, h, 0.5, [0x40, 0x40, 0x40]);
        let size = (SIZE * 0.9 * b.scale).max(2.0);
        let pad = 3.0 * b.k;
        pg.save();
        pg.clip_rect(x, y, w, h);
        let mut lines = vec![(format!("{}:", c.author), true)];
        lines.extend(wrap_lines(&c.text, Font::Helvetica, size, (w - 2.0 * pad).max(4.0), TextDirection::Auto).into_iter().map(|l| (l.text, false)));
        let fit = ((h - pad) / (size * 1.2)).floor().max(1.0) as usize;
        for (i, (text, bold)) in lines.into_iter().take(fit).enumerate() {
            let font = if bold { Font::HelveticaBold } else { Font::Helvetica };
            pg.text_with_direction(Point::new(x + pad, y + pad + size + i as f32 * size * 1.2), size, font, [0, 0, 0], &text, TextDirection::Auto);
        }
        pg.restore();
    }
    pg.restore();
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::{Value, json};

    use crate::Session;

    fn book() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "Sales"})).unwrap();
        s.execute("review.newNote", json!({"cell": "B2", "text": "Check the total", "author": "Ada Lovelace"})).unwrap();
        s.execute("review.newComment", json!({"cell": "C3", "text": "Is this final?", "author": "Grace Hopper"})).unwrap();
        s.execute("review.replyComment", json!({"cell": "C3", "text": "Yes, signed off", "author": "Ada Lovelace"})).unwrap();
        s
    }

    fn pdf(s: &mut Session) -> (Vec<u8>, u64) {
        let r = s.execute("file.exportPdf", json!({})).unwrap();
        (crate::io::base64_decode(r["base64"].as_str().unwrap()).unwrap(), r["pages"].as_u64().unwrap())
    }

    fn has(pdf: &[u8], text: &str) -> bool {
        pdf.windows(text.len()).any(|w| w == text.as_bytes())
    }

    fn setup(s: &mut Session, mode: &str) -> Value {
        s.execute("pageLayout.pageSetup", json!({"comments": mode})).unwrap()
    }

    #[test]
    fn without_the_setting_comments_and_notes_do_not_print() {
        let mut s = book();
        let (bytes, pages) = pdf(&mut s);
        assert_eq!(pages, 1);
        assert!(!has(&bytes, "Check the total") && !has(&bytes, "Is this final?"));
        // Choosing None leaves a workbook without the setting as it was.
        setup(&mut s, "none");
        assert_eq!(s.active().unwrap().wb.active().unwrap().print.note_print_mode, None);
        assert!(s.execute("pageLayout.pageSetup", json!({"comments": "sometimes"})).is_err());
    }

    #[test]
    fn at_end_of_sheet_lists_notes_comments_and_replies_on_numbered_pages() {
        let mut s = book();
        s.execute("pageLayout.pageSetup", json!({"footer": "&CPage &P of &N"})).unwrap();
        setup(&mut s, "atEnd");
        let (bytes, pages) = pdf(&mut s);
        assert_eq!(pages, 2, "the sheet, then a page of comments");
        for text in ["Cell: B2", "Note ", "Check the total", "Cell: C3", "Comment ", "Is this final?", "Reply ", "Yes, signed off", "Page 2 of 2"] {
            assert!(has(&bytes, text), "{text}");
        }
        let preview = s.execute("file.printPreview", json!({})).unwrap();
        assert_eq!(preview["total"], 2);
        assert_eq!(preview["pageList"][1]["comments"], true);
        // The comment page alone.
        let r = s.execute("file.exportPdf", json!({"from": 2, "to": 2})).unwrap();
        assert_eq!(r["pages"], 1);
        // The setting is saved with the workbook.
        let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
        let (back, _) = turaexcel_xlsx::read_xlsx(&crate::io::base64_decode(saved["base64"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(back.sheets[0].print.note_print_mode, Some(turaexcel_model::NotePrintMode::AtEnd));
    }

    #[test]
    fn at_end_of_sheet_keeps_to_the_print_area_and_runs_on_to_more_pages() {
        let mut s = book();
        setup(&mut s, "atEnd");
        s.execute("pageLayout.pageSetup", json!({"printArea": "A1:B2"})).unwrap();
        let (bytes, _) = pdf(&mut s);
        assert!(has(&bytes, "Check the total") && !has(&bytes, "Is this final?"), "only the printed cells' comments");
        s.execute("pageLayout.pageSetup", json!({"printArea": ""})).unwrap();
        let long = "word ".repeat(3000);
        s.execute("review.newComment", json!({"cell": "D4", "text": long, "author": "Ada Lovelace"})).unwrap();
        let (_, pages) = pdf(&mut s);
        assert!(pages >= 3, "{pages}");
    }

    #[test]
    fn as_displayed_prints_shown_notes_only() {
        let mut s = book();
        setup(&mut s, "asDisplayed");
        let (bytes, pages) = pdf(&mut s);
        assert_eq!(pages, 1);
        assert!(!has(&bytes, "Check the total"), "a hidden note doesn't print");
        s.execute("review.showNote", json!({"cell": "B2"})).unwrap();
        let (bytes, pages) = pdf(&mut s);
        assert_eq!(pages, 1);
        assert!(has(&bytes, "Check the total") && has(&bytes, "Ada Lovelace:"));
        assert!(!has(&bytes, "Is this final?"), "threaded comments print only at the end");
    }
}
