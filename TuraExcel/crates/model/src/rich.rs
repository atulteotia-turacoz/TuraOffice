//! Formatting of parts of a cell's text (rich text): a bold word, the superscript of 10⁹ kept as
//! `109` with a raised 9, the lowered 2 of CO2.

use serde::{Deserialize, Serialize};
use turaexcel_core::Value;

use crate::cell::Cell;
use crate::style::Font;

/// The formatted runs of a text cell, in order. They carry their own text, so runs left on a cell
/// whose text has since changed format nothing (see [`Cell::rich_text`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RichText {
    pub runs: Vec<TextRun>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextRun {
    pub text: String,
    /// `None`: the cell's own font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<Font>,
}

/// What an edit of a cell's text leaves of its formatted runs.
#[derive(Clone, Debug, PartialEq)]
pub struct EditedRuns {
    pub rich: Option<RichText>,
    /// New text took the place of formatted text without taking its formatting.
    pub lost: bool,
}

impl RichText {
    /// Most runs kept for one cell.
    pub const MAX_RUNS: usize = 4096;

    /// Runs with empty ones left out and neighbours in the same font joined; `None` when no run has
    /// a font of its own, or there are more than [`RichText::MAX_RUNS`].
    pub fn new(runs: impl IntoIterator<Item = TextRun>) -> Option<RichText> {
        let mut out: Vec<TextRun> = Vec::new();
        for run in runs.into_iter().filter(|r| !r.text.is_empty()) {
            if let Some(last) = out.last_mut()
                && last.font == run.font
            {
                last.text.push_str(&run.text);
            } else if out.len() < Self::MAX_RUNS {
                out.push(run);
            } else {
                return None;
            }
        }
        out.iter().any(|r| r.font.is_some()).then_some(RichText { runs: out })
    }

    /// Whether the runs, put together, are exactly `text`.
    pub fn describes(&self, text: &str) -> bool {
        let mut rest = text;
        self.runs.len() <= Self::MAX_RUNS
            && self.runs.iter().all(|r| match rest.strip_prefix(r.text.as_str()) {
                Some(tail) => {
                    rest = tail;
                    true
                }
                None => false,
            })
            && rest.is_empty()
    }

    /// The runs after their text was edited in place to `text`: what the edit left alone keeps its
    /// formatting. Text typed inside a run, or over part of one, takes that run's font; text typed
    /// between two runs, or over several, takes the cell's.
    pub fn edited(&self, text: &str) -> EditedRuns {
        let old: Vec<(char, usize)> = self.runs.iter().enumerate().flat_map(|(i, r)| r.text.chars().map(move |c| (c, i))).collect();
        let new: Vec<char> = text.chars().collect();
        let prefix = old.iter().zip(&new).take_while(|((a, _), b)| a == *b).count();
        let (old_rest, new_rest) = (old.get(prefix..).unwrap_or_default(), new.get(prefix..).unwrap_or_default());
        let suffix = old_rest.iter().rev().zip(new_rest.iter().rev()).take_while(|((a, _), b)| a == *b).count();
        let replaced = old_rest.get(..old_rest.len() - suffix).unwrap_or_default();
        let typed = new_rest.get(..new_rest.len() - suffix).unwrap_or_default();
        let run = match (replaced.first(), prefix.checked_sub(1).and_then(|i| old.get(i)), old.get(prefix)) {
            (Some((_, first)), _, _) => replaced.iter().all(|(_, i)| i == first).then_some(*first),
            (None, Some((_, before)), Some((_, after))) if before == after => Some(*before),
            _ => None,
        };
        let font = |i: usize| self.runs.get(i).and_then(|r| r.font.clone());
        let typed_font = run.and_then(font);
        let lost = !typed.is_empty() && typed_font.is_none() && replaced.iter().any(|(_, i)| font(*i).is_some());
        let mut runs: Vec<TextRun> = Vec::new();
        let mut last = None;
        let kept_head = old.iter().take(prefix).map(|(c, i)| (*c, Some(*i)));
        let kept_tail = old.iter().skip(old.len() - suffix).map(|(c, i)| (*c, Some(*i)));
        for (c, i) in kept_head.chain(typed.iter().map(|c| (*c, run))).chain(kept_tail) {
            match runs.last_mut() {
                Some(r) if last == Some(i) => r.text.push(c),
                _ => runs.push(TextRun { text: c.into(), font: i.and_then(font) }),
            }
            last = Some(i);
        }
        EditedRuns { rich: RichText::new(runs), lost }
    }

    /// The runs after the cell's own font changed from `old` to `new`: a change made to the whole
    /// cell (bold, a colour, a size) is made to its formatted words too, and what it left alone
    /// stays as it was in each run.
    pub fn restyled(&self, old: &Font, new: &Font) -> Option<RichText> {
        RichText::new(self.runs.iter().map(|r| TextRun { text: r.text.clone(), font: r.font.as_ref().map(|f| changed(f, old, new)) }))
    }
}

/// `font` with every property that differs between `old` and `new` set as in `new`.
fn changed(font: &Font, old: &Font, new: &Font) -> Font {
    fn pick<T: Clone + PartialEq>(own: &T, old: &T, new: &T) -> T {
        if old == new { own.clone() } else { new.clone() }
    }
    // The face and what describes it go together.
    let face = if old.name == new.name { font } else { new };
    Font {
        name: face.name.clone(),
        charset: face.charset,
        family: face.family,
        minor: face.minor,
        theme_face: face.theme_face,
        size: pick(&font.size, &old.size, &new.size),
        bold: pick(&font.bold, &old.bold, &new.bold),
        italic: pick(&font.italic, &old.italic, &new.italic),
        underline: pick(&font.underline, &old.underline, &new.underline),
        strike: pick(&font.strike, &old.strike, &new.strike),
        color: pick(&font.color, &old.color, &new.color),
        vert: pick(&font.vert, &old.vert, &new.vert),
        outline: pick(&font.outline, &old.outline, &new.outline),
        shadow: pick(&font.shadow, &old.shadow, &new.shadow),
        condense: pick(&font.condense, &old.condense, &new.condense),
        extend: pick(&font.extend, &old.extend, &new.extend),
    }
}

impl Cell {
    /// The formatted runs of the cell's text, when it is a text constant they describe.
    pub fn rich_text(&self) -> Option<&RichText> {
        let rich = self.rich.as_deref()?;
        let Value::Text(text) = &self.value else { return None };
        (self.formula.is_none() && self.py.is_none() && rich.describes(text)).then_some(rich)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{Color, VertAlign};

    fn run(text: &str, font: Option<Font>) -> TextRun {
        TextRun { text: text.into(), font }
    }

    fn red() -> Font {
        Font { bold: true, color: Color::Rgb(0xFF0000), ..Font::default() }
    }

    fn raised() -> Font {
        Font { vert: VertAlign::Superscript, ..Font::default() }
    }

    fn pay() -> RichText {
        RichText { runs: vec![run("Pay ", None), run("urgent", Some(red())), run(" invoices", None)] }
    }

    /// The formatted parts of what an edit leaves.
    fn formatted(e: &EditedRuns) -> Vec<&str> {
        e.rich.iter().flat_map(|r| &r.runs).filter(|r| r.font.is_some()).map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn runs_describe_only_their_own_text() {
        let cell = |text: &str| Cell { rich: Some(std::sync::Arc::new(pay())), ..Cell::value(Value::text(text)) };
        assert!(cell("Pay urgent invoices").rich_text().is_some());
        for other in ["Pay overdue invoices", "Pay urgent invoice", "Pay urgent invoices!", ""] {
            assert!(cell(other).rich_text().is_none(), "{other}");
        }
        assert!(RichText::new([run("plain", None), run("", Some(red()))]).is_none());
        assert_eq!(RichText::new([run("a", Some(red())), run("b", Some(red()))]).map(|r| r.runs.len()), Some(1));
        assert!(RichText::new((0..=RichText::MAX_RUNS).map(|i| run("x", (i % 2 == 0).then(red)))).is_none());
    }

    #[test]
    fn an_edit_keeps_the_formatting_of_the_text_it_leaves_alone() {
        for (text, kept, lost) in [
            ("Pay urgent invoices today", vec!["urgent"], false),
            ("Please pay urgent invoices", vec!["urgent"], false),
            // Inside the word, and over it, its formatting applies; next to it, it doesn't.
            ("Pay urgently urgent invoices", vec!["urgent"], false),
            ("Pay urXgent invoices", vec!["urXgent"], false),
            ("Pay overdue invoices", vec!["overdue"], false),
            ("Pay  invoices", vec![], false),
            // Over the word and its neighbours: plain, and said so.
            ("Pay all bills", vec![], true),
            ("Nothing here", vec![], true),
        ] {
            let e = pay().edited(text);
            assert_eq!((formatted(&e), e.lost), (kept, lost), "{text}");
            assert!(e.rich.is_none_or(|r| r.describes(text)), "{text}");
        }
        let power = RichText { runs: vec![run("10", None), run("9", Some(raised())), run(" cells", None)] };
        assert_eq!(formatted(&power.edited("10 cells")), Vec::<&str>::new());
        assert_eq!(formatted(&power.edited("1012 cells")), ["12"], "a new exponent stays raised");
    }

    #[test]
    fn a_change_to_the_whole_cells_font_reaches_its_words() {
        let old = Font::default();
        let blue = Font { color: Color::Rgb(0x0000FF), ..old.clone() };
        let power = RichText { runs: vec![run("10", None), run("9", Some(raised()))] };
        let after = power.restyled(&old, &blue).unwrap();
        assert_eq!(after.runs[1].font, Some(Font { vert: VertAlign::Superscript, ..blue.clone() }));
        // Nothing about the font changed (a fill, a border): nothing changes in the runs.
        assert_eq!(pay().restyled(&blue, &blue), Some(pay()));
    }
}
