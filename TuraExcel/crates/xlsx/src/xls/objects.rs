//! What `craft-xls` reads beyond cells that this module puts on the sheet: cell comments
//! (notes), pictures with their cell anchors, conditional formats ("cell value is" and
//! "formula is" rules with their differential formats) and the AutoFilter range.

use turaexcel_core::RangeRef;
use turaexcel_model::drawn::{FileCorner, FileSpot};
use turaexcel_model::{
    Anchor, AnchorMode, AutoFilter, CfOperator, CfRule, Color, Comment, CondFormat, Fill, Image, NumFmt, PatternType, Sheet, Style,
};

use super::{cell_ref, color, line, pattern, range};
use craft_xls as x;

/// Cell comments: author, text, and whether the note is always shown.
pub(super) fn notes(s: &x::Sheet, sheet: &mut Sheet) {
    for n in &s.notes {
        sheet.comments.insert(
            cell_ref(n.cell),
            Comment {
                uid: Default::default(),
                author: n.author.clone(),
                text: n.text.clone(),
                replies: vec![],
                other_threads: vec![],
                threaded: false,
                resolved: false,
                visible: n.visible,
                dates: vec![],
                note_box: None,
                preserved_note_text: None,
            },
        );
    }
}

/// Pictures, anchored from cell to cell as the file places them. `next_id` gives each its id.
pub(super) fn pictures(s: &x::Sheet, sheet: &mut Sheet, next_id: &mut u32) {
    for p in &s.pictures {
        let a = p.anchor;
        let col_off = |col: u16, dx: u16| emu(sheet.col_width(u32::from(col)), f64::from(dx.min(1024)) / 1024.0);
        let row_off = |row: u16, dy: u16| emu(sheet.row_height(u32::from(row)), f64::from(dy.min(256)) / 256.0);
        let from = FileCorner { col: u32::from(a.col1), col_off: col_off(a.col1, a.dx1), row: u32::from(a.row1), row_off: row_off(a.row1, a.dy1) };
        let to = FileCorner { col: u32::from(a.col2), col_off: col_off(a.col2, a.dx2), row: u32::from(a.row2), row_off: row_off(a.row2, a.dy2) };
        let id = *next_id;
        *next_id = next_id.saturating_add(1);
        let anchor = Anchor::from_file(sheet, id, FileSpot::TwoCell { from, to, stated: false }, AnchorMode::MoveAndSize);
        sheet.images.push(Image {
            id,
            anchor,
            data: p.data.clone(),
            mime: p.mime.to_string(),
            alt: String::new(),
            link: None,
            file: Default::default(),
        });
    }
}

/// A fraction of a line `px` pixels long, in EMU.
fn emu(px: f32, fraction: f64) -> i64 {
    (f64::from(px) * fraction * crate::tables::EMU_PER_PX).round() as i64
}

/// Conditional formats, in priority order (the first in the file comes first).
pub(super) fn conditional_formats(s: &x::Sheet, sheet: &mut Sheet) {
    for (i, cf) in s.conditional_formats.iter().enumerate() {
        let ranges: Vec<RangeRef> = cf.ranges.iter().map(|r| range(*r)).collect();
        if ranges.is_empty() {
            continue;
        }
        let style = Box::new(dxf_style(&cf.format));
        let rule = match &cf.rule {
            x::ConditionRule::CellIs { operator, formula1, formula2 } => {
                CfRule::CellIs { op: operator_of(*operator), a: formula1.clone(), b: formula2.clone(), style }
            }
            x::ConditionRule::Expression { formula } => CfRule::Expression { formula: formula.clone(), style },
        };
        sheet.cond_formats.push(CondFormat { ranges, rule, priority: u32::try_from(i + 1).unwrap_or(u32::MAX), stop_if_true: false });
    }
}

pub(super) fn operator_of(op: x::Operator) -> CfOperator {
    match op {
        x::Operator::NotBetween => CfOperator::NotBetween,
        x::Operator::Equal => CfOperator::Equal,
        x::Operator::NotEqual => CfOperator::NotEqual,
        x::Operator::Greater => CfOperator::Greater,
        x::Operator::Less => CfOperator::Less,
        x::Operator::GreaterOrEqual => CfOperator::GreaterOrEqual,
        x::Operator::LessOrEqual => CfOperator::LessOrEqual,
        x::Operator::Between => CfOperator::Between,
    }
}

/// The model's differential style of a DXFN: what it names, and "off" where it turns a font
/// effect off.
fn dxf_style(d: &x::DifferentialFormat) -> Style {
    let mut s = Style::default();
    if let Some(code) = d.number_format.as_deref() {
        s.num_fmt = NumFmt::new(code);
        s.dxf_stated.num_fmt = true;
    }
    s.font.bold = d.bold.unwrap_or(false);
    s.font.italic = d.italic.unwrap_or(false);
    s.font.strike = d.strike.unwrap_or(false);
    s.dxf_stated.bold = d.bold == Some(false);
    s.dxf_stated.italic = d.italic == Some(false);
    s.dxf_stated.strike = d.strike == Some(false);
    if let Some(u) = d.underline {
        s.font.underline = super::underline(u);
        s.dxf_stated.underline = s.font.underline == turaexcel_model::Underline::None;
    }
    if let Some(c) = d.font_color {
        s.font.color = color(c);
        s.dxf_stated.color = s.font.color == Color::Auto;
    }
    for (side, l) in s.borders.sides_mut().into_iter().zip([d.left, d.right, d.top, d.bottom]) {
        if let Some(l) = l {
            *side = line(l);
        }
    }
    if let Some(f) = d.fill {
        s.fill = dxf_fill(f);
        s.dxf_stated.fill = true;
    }
    s
}

/// A differential fill: a solid one shows its background colour when it names one (as Excel
/// writes the fill of a conditional format), else its foreground.
fn dxf_fill(f: x::DxfFill) -> Fill {
    let p = f.pattern.map_or(PatternType::Solid, pattern);
    let (fg, bg) = (f.fg.map(color), f.bg.map(color));
    match p {
        PatternType::None => Fill::default(),
        PatternType::Solid => Fill::solid(bg.filter(|c| *c != Color::Auto).or(fg).unwrap_or(Color::Auto)),
        p => Fill { pattern: p, fg: fg.unwrap_or(Color::Auto), bg: bg.unwrap_or(Color::Auto) },
    }
}

/// The AutoFilter's range; its criteria are not in the file's model.
pub(super) fn autofilter(s: &x::Sheet, sheet: &mut Sheet) {
    if let Some(r) = s.autofilter {
        sheet.autofilter = Some(AutoFilter { range: range(r), criteria: vec![] });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use turaexcel_model::BorderLine;

    #[test]
    fn pictures_sit_at_their_cell_anchors_and_notes_on_their_cells() {
        let anchor = x::ClientAnchor { col1: 1, dx1: 512, row1: 2, dy1: 0, col2: 3, dx2: 0, row2: 5, dy2: 128 };
        let png = std::sync::Arc::new(vec![0x89, b'P', b'N', b'G']);
        let s = x::Sheet {
            pictures: vec![x::Picture { anchor, data: png.clone(), mime: "image/png" }],
            notes: vec![x::Note { cell: x::CellRef::new(0, 2), author: "Al".into(), text: "Hi".into(), visible: false }],
            autofilter: Some(x::Range::new(x::CellRef::new(0, 0), x::CellRef::new(9, 2))),
            ..Default::default()
        };
        let mut sheet = Sheet::new("S");
        let mut id = 7;
        pictures(&s, &mut sheet, &mut id);
        notes(&s, &mut sheet);
        autofilter(&s, &mut sheet);
        let img = &sheet.images[0];
        assert_eq!((img.id, id, img.mime.as_str(), img.data.as_ref()), (7, 8, "image/png", png.as_ref()));
        assert_eq!(img.anchor.cell, turaexcel_core::CellRef::new(2, 1));
        assert!((img.anchor.dx - sheet.col_width(1) / 2.0).abs() < 1.0, "{}", img.anchor.dx);
        let w = sheet.col_width(1) / 2.0 + sheet.col_width(2);
        assert!((img.anchor.width - w).abs() < 1.0, "{} vs {w}", img.anchor.width);
        assert_eq!(sheet.comments[&turaexcel_core::CellRef::new(0, 2)].author, "Al");
        assert_eq!(sheet.autofilter.as_ref().unwrap().range, RangeRef::parse("A1:C10").unwrap());
    }

    #[test]
    fn a_solid_conditional_fill_shows_its_background() {
        let f = dxf_fill(x::DxfFill { pattern: Some(x::Pattern::Solid), fg: Some(x::Color::Auto), bg: Some(x::Color::Rgb(0xFF0000)) });
        assert_eq!(f, Fill::solid(Color::Rgb(0xFF0000)));
        let f = dxf_fill(x::DxfFill { pattern: None, fg: Some(x::Color::Rgb(0x00FF00)), bg: None });
        assert_eq!(f, Fill::solid(Color::Rgb(0x00FF00)));
        let style = dxf_style(&x::DifferentialFormat { bold: Some(false), left: Some(x::BorderLine::default()), ..Default::default() });
        assert!(style.dxf_stated.bold && !style.font.bold);
        assert_eq!(style.borders.left, BorderLine::default());
    }
}
