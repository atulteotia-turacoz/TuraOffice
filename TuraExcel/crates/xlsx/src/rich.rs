//! Formatting of parts of a cell's text: the runs of a string item (ECMA-376 part 1, 18.4.4 `r`
//! and 18.4.7 `rPr`), in the shared strings or inline in a cell.

use std::sync::Arc;

use craft_xlsx::StringItem;
use turaexcel_model::{Font, PhoneticString, RichText, TextRun};

use crate::styles::{craft_font, model_font};
use crate::xml::{El, decode_xstring};

/// The most formatted runs kept from one workbook. Each holds a font, many times the size of the
/// few bytes that ask for it.
const MAX_WORKBOOK_RUNS: usize = 1_000_000;

/// A string's text is kept but its formatting is not: too many runs, or runs whose text doesn't
/// add up to the string's (an escape split between two of them).
#[derive(Debug)]
pub struct NotKept;

/// What to tell the user when [`NotKept`].
pub const NOT_KEPT: &str = "the formatting of parts of the text in some cells could not be kept; their text was";

/// The formatted runs of a shared string item whose text is `text`; `None` when no run has
/// formatting of its own. `used` counts the workbook's runs so far.
pub fn read_runs(item: &El, text: &str, palette: &[u32], used: &mut usize) -> Result<Option<RichText>, NotKept> {
    let parts = item.children.iter().filter_map(|c| match c.name.as_str() {
        "t" => Some((decode_xstring(&c.text), None)),
        "r" => Some((
            decode_xstring(&c.kids("t").map(|t| t.text.as_str()).collect::<String>()),
            c.child("rPr").map(|p| craft_xlsx::Font::read(&crate::chart::to_craft_el(p))),
        )),
        _ => None,
    });
    keep(item.children.len(), parts, text, palette, used)
}

/// [`read_runs`] for a string written in its cell.
pub fn inline_runs(item: &StringItem, palette: &[u32], used: &mut usize) -> Result<Option<RichText>, NotKept> {
    keep(item.runs.len(), item.runs.iter().map(|r| (r.text.clone(), r.font.clone())), &item.text, palette, used)
}

fn keep(
    count: usize,
    parts: impl Iterator<Item = (String, Option<craft_xlsx::Font>)>,
    text: &str,
    palette: &[u32],
    used: &mut usize,
) -> Result<Option<RichText>, NotKept> {
    let total = used.saturating_add(count);
    if count > RichText::MAX_RUNS || total > MAX_WORKBOOK_RUNS {
        return Err(NotKept);
    }
    let Some(rich) = RichText::new(parts.map(|(text, font)| TextRun { text, font: font.map(|f| run_font(&f, palette)) })) else {
        return Ok(None);
    };
    if !rich.describes(text) {
        return Err(NotKept);
    }
    *used = total;
    Ok(Some(rich))
}

/// A run's font. A typeface or size the run doesn't state stays empty until the cell that uses
/// the string is known ([`for_cell`]).
fn run_font(f: &craft_xlsx::Font, palette: &[u32]) -> Font {
    let mut font = model_font(f, palette);
    if f.name.is_none() {
        font.name.clear();
    }
    if f.size.is_none() {
        font.size = 0.0;
    }
    font
}

/// The runs as a cell in the font `cell` shows them: what a run's font leaves out is the cell's.
pub fn for_cell(rich: &Arc<RichText>, cell: &Font) -> Arc<RichText> {
    let partial = |f: &Font| f.name.is_empty() || f.size == 0.0;
    if !rich.runs.iter().filter_map(|r| r.font.as_ref()).any(partial) {
        return rich.clone();
    }
    let mut rich = RichText::clone(rich);
    for font in rich.runs.iter_mut().filter_map(|r| r.font.as_mut()) {
        if font.name.is_empty() {
            (font.name, font.charset, font.family, font.minor) = (cell.name.clone(), cell.charset, cell.family, cell.minor);
            font.theme_face = cell.theme_face;
        }
        if font.size == 0.0 {
            font.size = cell.size;
        }
    }
    Arc::new(rich)
}

/// The `<si>` of a formatted string, with its phonetic data. `minor_font` is the theme's body
/// font, which a run's font follows as a cell's does.
pub fn si_xml(text: &str, rich: &RichText, phonetic: Option<&PhoneticString>, minor_font: &str) -> String {
    let runs = rich
        .runs
        .iter()
        .map(|r| craft_xlsx::TextRun { text: r.text.clone(), font: r.font.as_ref().map(|f| craft_font(f, None, f.minor && f.name == minor_font)) })
        .collect();
    let item = StringItem {
        text: text.into(),
        runs,
        phonetic_runs: phonetic
            .map(|p| p.runs.iter().map(|r| craft_xlsx::PhoneticRun { start: r.start, end: r.end, text: r.text.clone() }).collect())
            .unwrap_or_default(),
        phonetic: phonetic.and_then(|p| p.props.as_ref()).map(|p| craft_xlsx::PhoneticProps {
            font_id: p.font_id,
            kind: p.kind.clone(),
            alignment: p.alignment.clone(),
        }),
        dropped_phonetic_runs: 0,
    };
    let mut xml = String::new();
    item.to_el("si").write_xml(&mut xml);
    xml
}
