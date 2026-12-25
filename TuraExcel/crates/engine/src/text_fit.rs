//! Where a cell's text wraps and whether it fits its cell, by the widths of the fonts the cell
//! names: one rule for the grid and for printing. The substitutes that draw the text are often
//! wider, so by their widths a word that has room would be broken or lose its last letter. A
//! substitute wider than the room left is squeezed into it, as numbers are (see `number_fit`).

use std::ops::Range;

use turaexcel_model::{Font, RichText, VertAlign};
use unicode_segmentation::UnicodeSegmentation;

/// Pixels of a column left free beside a line of wrapped text: the paddings.
const FREE: f32 = 4.0;

/// How much narrower a column can be here than it was where its text was laid out. Files store
/// widths in digits, and on a scaled display a digit takes up fewer pixels than its share: a
/// column stored as 80 pixels is drawn 86 wide at 250 %.
const NARROWED: f32 = 0.92;

/// Size of raised and lowered text next to the text around it.
const SCRIPT_SCALE: f32 = 0.66;

/// A line of wrapped text: its bytes in the cell's text and its width in the named fonts.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub range: Range<usize>,
    pub width: f32,
}

/// A cell's text by the advance widths of the fonts it names.
#[derive(Clone, Debug)]
pub struct NamedText<'a> {
    text: &'a str,
    /// The byte each character starts at and its width.
    advances: Vec<(usize, f32)>,
    /// The fonts are ones whose fit was measured in Excel.
    measured: bool,
}

impl<'a> NamedText<'a> {
    /// `text` set in `font`, its formatted words (`rich`) in their own, in sheet pixels at 100 %
    /// zoom. `None` when a width isn't known.
    pub fn of(font: &Font, rich: Option<&RichText>, text: &'a str) -> Option<NamedText<'a>> {
        let mut named = NamedText { text, advances: Vec::with_capacity(text.len()), measured: turaexcel_pdf::has_measured_fit(&font.name) };
        // Line breaks of the runs may be shown as spaces.
        let plain = |c: char| if matches!(c, '\n' | '\r') { ' ' } else { c };
        let rich = rich.filter(|r| r.runs.iter().flat_map(|r| r.text.chars()).map(plain).eq(text.chars().map(plain)));
        let mut run_fonts = rich.into_iter().flat_map(|r| r.runs.iter().flat_map(|run| run.text.chars().map(|_| run.font.as_ref())));
        let mut buffer = [0; 4];
        for (at, c) in text.char_indices() {
            let run = run_fonts.next().flatten();
            let f = run.unwrap_or(font);
            let ems = if matches!(c, '\n' | '\r') { 0.0 } else { turaexcel_pdf::named_width(&f.name, f.bold, c.encode_utf8(&mut buffer))? };
            let script = if run.is_some_and(|f| f.vert != VertAlign::Baseline) { SCRIPT_SCALE } else { 1.0 };
            named.measured &= run.is_none_or(|f| turaexcel_pdf::has_measured_fit(&f.name));
            named.advances.push((at, ems * f.size * script * 96.0 / 72.0));
        }
        Some(named)
    }

    /// The same at another zoom or in another unit.
    #[must_use]
    pub fn scaled(mut self, by: f32) -> NamedText<'a> {
        for (_, width) in &mut self.advances {
            *width *= by;
        }
        self
    }

    /// The width on one line.
    pub fn width(&self) -> f32 {
        self.advances.iter().map(|(_, w)| w).sum()
    }

    /// Whether text `width` wide is shown whole in `room`, paddings included; `unit` is a sheet
    /// pixel.
    fn fits(&self, width: f32, room: f32, unit: f32) -> bool {
        let needed = if self.measured { width.min(width * NARROWED + FREE * unit) } else { width };
        needed <= room + 0.01 * unit
    }

    /// The width to draw the text at on one line when that shows it whole in `room`, or `None` when
    /// the cell cuts it. `drawn` is its width in the fonts that draw it, `inner` the room between the
    /// paddings.
    pub fn fitted_width(&self, drawn: f32, inner: f32, room: f32, unit: f32) -> Option<f32> {
        let width = self.width();
        self.fits(width, room, unit).then(|| line_width(width, drawn, inner, room))
    }

    /// The lines the text wraps to in `room`, at most about `max` of them.
    pub fn lines(&self, room: f32, unit: f32, max: usize) -> Vec<Line> {
        let line_fits = |width: f64| {
            let width = width as f32;
            (if self.measured { width * NARROWED } else { width }) + FREE * unit <= room + 0.01 * unit
        };
        let word_fits = |width: f64| line_fits(width) || self.measured && self.fits(width as f32, room, unit);
        let widths = |range: Range<usize>| {
            let first = self.advances.partition_point(|(at, _)| *at < range.start);
            let last = self.advances.partition_point(|(at, _)| *at < range.end);
            self.advances.get(first..last).unwrap_or_default().iter().map(|(_, w)| f64::from(*w)).sum::<f64>()
        };
        let mut lines = Vec::new();
        let mut start = 0;
        for paragraph in self.text.split('\n') {
            let mut out = Vec::new();
            let rule = Wrapping {
                width: &|r: Range<usize>| widths(start + r.start..start + r.end),
                line_fits: &line_fits,
                word_fits: &word_fits,
                at_hyphens: true,
            };
            rule.wrap(paragraph, max.saturating_sub(lines.len()), &mut out);
            lines.extend(out.into_iter().map(|r| start + r.start..start + r.end).map(|range| Line { width: widths(range.clone()) as f32, range }));
            if lines.len() > max {
                break;
            }
            start += paragraph.len() + 1;
        }
        lines
    }
}

/// The letters of a stacked text, with the marks that belong to each.
pub fn letters(text: &str) -> Vec<&str> {
    text.graphemes(true).filter(|c| !matches!(*c, "\n" | "\r" | "\r\n")).collect()
}

/// The width to draw a line at that is `named` wide in the fonts it names and fits.
pub fn line_width(named: f32, drawn: f32, inner: f32, room: f32) -> f32 {
    drawn.min(inner.max(named.min(room)))
}

/// The texts of a cell's `runs` (or its whole text as the only one) with a line break between
/// `lines` and without the spaces and breaks the lines leave out.
pub fn with_breaks<'a>(lines: &[Line], runs: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut lines = lines.iter().map(|l| &l.range);
    let mut line = lines.next();
    let mut ahead = lines.next();
    let mut at = 0;
    for run in runs {
        let mut broken = String::with_capacity(run.len() + 2);
        for c in run.chars() {
            while let Some(next) = ahead.filter(|next| at >= next.start) {
                broken.push('\n');
                (line, ahead) = (Some(next), lines.next());
            }
            if line.is_some_and(|l| l.contains(&at)) {
                broken.push(c);
            }
            at += c.len_utf8();
        }
        out.push(broken);
    }
    if let Some(last) = out.last_mut() {
        last.extend(ahead.into_iter().chain(lines).map(|_| '\n'));
    }
    out
}

/// How one paragraph is wrapped.
pub(crate) struct Wrapping<'a> {
    /// The width of some of the paragraph's bytes; the widths of its parts add up.
    pub(crate) width: &'a dyn Fn(Range<usize>) -> f64,
    pub(crate) line_fits: &'a dyn Fn(f64) -> bool,
    /// Whether a word too wide for a line is still left whole.
    pub(crate) word_fits: &'a dyn Fn(f64) -> bool,
    /// A word that has to be broken is broken after a hyphen if it has one.
    pub(crate) at_hyphens: bool,
}

impl Wrapping<'_> {
    /// Adds the lines of `paragraph` to `out`, stopping once there are more than `max`. Each
    /// character is measured once, however long the paragraph or a word is.
    pub(crate) fn wrap(&self, paragraph: &str, max: usize, out: &mut Vec<Range<usize>>) {
        let space = |at: usize| (self.width)(at..at + 1);
        let (mut line, mut width) = (0..0, 0.0);
        let mut at = 0;
        for word in paragraph.split(' ') {
            let word = at..at + word.len();
            let word_width = (self.width)(word.clone());
            if line.is_empty() {
                (line, width) = (word.clone(), word_width);
            } else {
                let joined = width + space(at - 1) + word_width;
                if (self.line_fits)(joined) {
                    (line.end, width) = (word.end, joined);
                } else {
                    out.push(std::mem::replace(&mut line, word.clone()));
                    width = word_width;
                }
            }
            at = word.end + 1;
            if !(self.line_fits)(width) && !(self.word_fits)(width) {
                (line, width) = self.break_word(paragraph, line, max, out);
            }
            if out.len() > max {
                return;
            }
        }
        out.push(line);
    }

    /// Breaks an over-long word between letters, and returns its last piece and that one's width.
    fn break_word(&self, paragraph: &str, word: Range<usize>, max: usize, out: &mut Vec<Range<usize>>) -> (Range<usize>, f64) {
        let (mut start, mut width) = (word.start, 0.0);
        let mut hyphen: Option<(usize, f64)> = None;
        for (i, letter) in paragraph.get(word.clone()).unwrap_or_default().grapheme_indices(true) {
            let at = word.start + i;
            let end = at + letter.len();
            let letter_width = (self.width)(at..end);
            while start < at && !(self.line_fits)(width + letter_width) {
                let (cut, before) = hyphen.take().unwrap_or((at, width));
                out.push(start..cut);
                (start, width) = (cut, width - before);
                if out.len() > max {
                    return (start..word.end, width);
                }
            }
            width += letter_width;
            if self.at_hyphens && letter == "-" {
                hyphen = Some((end, width));
            }
        }
        (start..word.end, width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use turaexcel_model::TextRun;

    fn font(name: &str, bold: bool) -> Font {
        Font { name: name.into(), size: 11.0, bold, ..Font::default() }
    }

    fn lines<'a>(font: &Font, text: &'a str, room: f32) -> Vec<&'a str> {
        let named = NamedText::of(font, None, text).unwrap();
        named.lines(room, 1.0, 100).into_iter().map(|l| &text[l.range]).collect()
    }

    #[test]
    fn short_texts_fit_the_columns_that_show_them_in_excel() {
        for (text, points) in [("PUB-001", 43.2), ("Client E", 39.3), ("Writer B", 39.6)] {
            // As wide as Excel draws the column, and as wide as the file makes it here.
            for room in [points / 0.75, points / 0.75 * NARROWED] {
                let named = NamedText::of(&font("Aptos Narrow", false), None, text).unwrap();
                let width = named.fitted_width(80.0, room - 4.0, room, 1.0).unwrap();
                assert!(width <= room && width >= named.width().min(room), "{text}");
                assert_eq!(named.scaled(1.5).fitted_width(120.0, room * 1.5 - 6.0, room * 1.5, 1.5).map(|w| w.round()), Some((width * 1.5).round()));
                let long = format!("{text} {text}");
                assert_eq!(NamedText::of(&font("Aptos Narrow", false), None, &long).unwrap().fitted_width(160.0, room - 4.0, room, 1.0), None);
            }
        }
        assert!(NamedText::of(&font("Some Other Font", false), None, "a").is_none());
        assert!(NamedText::of(&font("Calibri", false), None, "परिणाम").is_none());
    }

    #[test]
    fn text_wraps_between_words_that_fit_in_the_named_font() {
        for name in ["Calibri", "Aptos Narrow"] {
            for bold in [false, true] {
                let font = font(name, bold);
                let word = NamedText::of(&font, None, "Working").unwrap().width();
                assert_eq!(lines(&font, "Working days", word + 1.0), ["Working", "days"], "{name} {bold}");
                assert_eq!(lines(&font, "Working days", word * 2.0), ["Working days"], "{name} {bold}");
                assert!(lines(&font, "Working days", word * 0.8).len() > 2, "{name} {bold}");
            }
        }
        let arial = font("Arial", false);
        let word = NamedText::of(&arial, None, "Working").unwrap().width();
        assert_eq!(lines(&arial, "Working days", word + 4.0), ["Working", "days"]);
        assert_eq!(lines(&arial, "Working days", word + 3.0), ["Workin", "g days"], "no more room than the paddings leave");
    }

    #[test]
    fn lines_cover_every_word_in_order() {
        let calibri = font("Calibri", false);
        assert_eq!(lines(&calibri, "a\n\nb c\n", 100.0), ["a", "", "b c", ""]);
        assert_eq!(lines(&calibri, "co-ordination", 66.0), ["co-", "ordination"]);
        let long = "₹500 and a-very-long-word-here then short ones";
        for room in 1..120 {
            let joined: String = lines(&calibri, long, room as f32).concat();
            assert_eq!(joined.replace(' ', ""), long.replace(' ', ""), "{room}");
        }
        assert!(NamedText::of(&calibri, None, &"ab ".repeat(5000)).unwrap().lines(10.0, 1.0, 50).len() <= 52);
    }

    #[test]
    fn broken_text_keeps_its_runs() {
        let font = font("Calibri", false);
        for (text, room) in [("Working days\nleft  over ", 55.0), ("\n", 55.0), ("", 55.0), ("a\n\nAbcdefghijk", 20.0)] {
            let lines = NamedText::of(&font, None, text).unwrap().lines(room, 1.0, 100);
            let whole: Vec<&str> = lines.iter().map(|l| &text[l.range.clone()]).collect();
            assert_eq!(with_breaks(&lines, [text]).concat(), whole.join("\n"), "{text:?}");
            for cut in (0..=text.len()).filter(|i| text.is_char_boundary(*i)) {
                let runs = with_breaks(&lines, [&text[..cut], &text[cut..]]);
                assert_eq!((runs.len(), runs.concat()), (2, whole.join("\n")), "{text:?} cut at {cut}");
            }
        }
    }

    #[test]
    fn formatted_words_count_in_their_own_font() {
        let calibri = font("Calibri", false);
        let run = |text: &str, font: Option<Font>| TextRun { text: text.into(), font };
        let width = |rich: Option<&RichText>| NamedText::of(&calibri, rich, "Pay now").map(|n| n.width());
        let big = RichText::new([run("Pay ", None), run("now", Some(Font { size: 22.0, ..calibri.clone() }))]);
        let other = RichText::new([run("Pay ", None), run("now", Some(font("Some Other Font", false)))]);
        let stale = RichText::new([run("Paid ", None), run("now", Some(font("Some Other Font", false)))]);
        assert!(width(big.as_ref()) > width(None));
        assert_eq!(width(other.as_ref()), None);
        assert_eq!(width(stale.as_ref()), width(None), "runs of another text don't count");
    }
}
