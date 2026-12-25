//! Whether a number is shown in full in its column or as `####`: one rule for the grid and for
//! printing, which draw with different fonts.
//!
//! A column is as wide as the font the workbook names made it, often to the pixel (AutoFit). So
//! when that font's widths are known, they decide, whatever substitute draws the text. Excel
//! counts a digit as a whole number of pixels (7 in Calibri 11, whose digits are 7.4 wide) and
//! keeps a few pixels free beside the text, so 15-May-2026 needs 80 px, plain or bold, though it
//! is 79.8 or 80.6 px wide. A substitute wider than the room left is squeezed into it.

use std::borrow::Cow;

use turaexcel_model::Font;

/// Pixels of a column that the text of a number leaves free, as measured in Excel in whole pixels.
/// Amounts need the last tenth: `₹ 2,400.00` in Calibri 11 goes in the 63 pixels AutoFit gives it
/// on a scaled display.
const FREE: f32 = 3.92;

/// The same for Aptos Narrow. The columns that AutoFit sizes for its dates come out a pixel
/// narrower here than the narrowest one measured on screen.
const FREE_APTOS_NARROW: f32 = 3.0;

/// The font size the rule was measured at, in Calibri and Aptos Narrow. At other sizes, and in
/// other fonts, a number that fits its column by the width of its text alone is shown too.
const MEASURED_SIZE: f32 = 11.0;

/// One line of text by the advance widths of the font its cell names.
#[derive(Clone, Copy, Debug)]
pub struct NumberWidth {
    /// The width of the text itself.
    pub text: f32,
    /// The narrowest column that shows it as a number.
    pub column: f32,
}

impl NumberWidth {
    /// In sheet pixels (at 100 % zoom), or `None` when the font's widths aren't known.
    pub fn of(font: &Font, text: &str) -> Option<NumberWidth> {
        let px = |text: &str| turaexcel_pdf::named_width(&font.name, font.bold, text).map(|ems| ems * font.size * 96.0 / 72.0);
        let (text, digit) = (px(text)?, px("0")?);
        let free = if font.name.trim().eq_ignore_ascii_case("aptos narrow") { FREE_APTOS_NARROW } else { FREE };
        let counted = text * (digit.round() / digit.max(0.1)).min(1.0) + free;
        let measured = font.size == MEASURED_SIZE && turaexcel_pdf::has_measured_fit(&font.name);
        Some(NumberWidth { text, column: if measured { counted } else { counted.min(text) } })
    }

    /// The width of `text`, a value shown with the number format `code`. Excel draws the `/` of a
    /// date as the separator set in Windows, and columns were sized for that one, which isn't known
    /// here: the date counts with the narrowest that is in use, so that it isn't hidden for a
    /// separator that Excel didn't draw.
    pub fn of_value(font: &Font, text: &str, code: &str) -> Option<NumberWidth> {
        let is_date = || turaexcel_numfmt::NumberFormat::parse_cached(code).is_date();
        let text = if text.contains('/') && is_date() { Cow::Owned(text.replace('/', ".")) } else { Cow::Borrowed(text) };
        NumberWidth::of(font, &text)
    }

    /// The same at another zoom or in another unit.
    #[must_use]
    pub fn scaled(self, by: f32) -> NumberWidth {
        NumberWidth { text: self.text * by, column: self.column * by }
    }
}

/// The width to draw a number at, or `None` when the column is too narrow and shows `####`.
///
/// `named` is the text's [`NumberWidth`] and `drawn` its width in the font that draws it; `inner`
/// is the room between the cell's paddings and `room` the cell's whole width. The result is never
/// wider than `drawn` or, for a named font, the room.
pub fn fitted_width(named: Option<NumberWidth>, drawn: f32, inner: f32, room: f32) -> Option<f32> {
    let needed = named.map_or(drawn, |n| n.column);
    (needed <= room + 0.01).then(|| drawn.min(inner.max(named.map_or(drawn, |n| n.text.min(room)))))
}

/// How many characters a General number may have in `room`, at most the 11 the format ever shows.
/// `zero` is the width of a digit in the font that draws it, which counts when the widths of the
/// font the cell names aren't known; `scale` is that of the room against sheet pixels.
pub fn general_chars(font: &Font, zero: f32, room: f32, scale: f32) -> usize {
    let needed = |digits: usize| {
        NumberWidth::of(font, "00000000000".get(..digits).unwrap_or_default()).map_or(zero * digits as f32, |n| n.scaled(scale).column)
    };
    (2..=11).rev().find(|n| needed(*n) <= room + 0.01).unwrap_or(1)
}

/// The room a number has along its text in a cell `width` by `height` that turns it by `rotation`
/// degrees, its font `size` high, all in one unit. Upright text has the height; slanted text must
/// leave room for its own height at the corners too.
pub fn turned_room(rotation: i16, width: f32, height: f32, size: f32) -> f32 {
    /// The height of digits, in ems.
    const DIGIT: f32 = 0.65;
    let (along_y, along_x) = f32::from(rotation.unsigned_abs().min(90)).to_radians().sin_cos();
    let within = |span: f32, along: f32, across: f32| if along < 0.001 { f32::INFINITY } else { (span - size * across) / along };
    within(width, along_x, along_y).min(within(height, along_y, along_x * DIGIT)).max(0.0)
}

/// The distance between the characters of stacked text, in ems: at most that of lines of text, and
/// closer in a low cell as far as the digits stay apart.
const STACK_PITCH: (f32, f32) = (0.95, 1.2);

/// The height of the first of them.
const STACK_TOP: f32 = 0.8;

/// How many characters of a number go below each other in a cell `height` high, its font `size` high.
pub fn stacked_chars(height: f32, size: f32) -> usize {
    1 + ((height / size.max(0.1) - STACK_TOP) / STACK_PITCH.0 + 0.001).max(0.0) as usize
}

/// How far below each other to draw `chars` stacked characters in a cell `height` high.
pub fn stack_pitch(chars: usize, height: f32, size: f32) -> f32 {
    let gaps = chars.saturating_sub(1).max(1) as f32;
    ((height - size * STACK_TOP) / gaps).clamp(size * STACK_PITCH.0, size * STACK_PITCH.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Font, text, bold, indent and the narrowest column that shows the text as a number,
    /// measured in Excel with 11 pt fonts.
    const MEASURED: [(&str, &str, bool, u8, f32); 8] = [
        ("Calibri", "15-May-2026", false, 0, 80.0),
        ("Calibri", "15-May-2026", true, 0, 80.0),
        ("Calibri", "15-May-2026", false, 1, 89.0),
        ("Calibri", "₹62,345.50", false, 0, 68.0),
        ("Calibri", "96%", false, 0, 29.0),
        ("Aptos Narrow", "15-May-2026", false, 0, 78.0),
        ("Aptos Narrow", "15-May-2026", true, 0, 78.0),
        ("Aptos Narrow", "96%", false, 0, 30.0),
    ];

    #[test]
    fn a_number_needs_the_column_excel_needs() {
        for (name, text, bold, indent, narrowest) in MEASURED {
            let font = Font { name: name.into(), size: 11.0, bold, ..Font::default() };
            let shows = |column: f32| {
                let room = column - f32::from(indent) * 9.0;
                fitted_width(NumberWidth::of(&font, text), 100.0, room - 5.0, room).is_some()
            };
            assert!(shows(narrowest), "{name} {text} {bold}");
            // Showing one a pixel early hides nothing, and Aptos Narrow has to.
            assert!(!shows(narrowest - 2.0), "{name} {text} {bold}");
            if text.contains("May") && name == "Calibri" {
                assert!(!shows(narrowest - 1.0), "{name} {text} {bold}");
            }
        }
    }

    #[test]
    fn elsewhere_a_number_as_wide_as_its_column_shows() {
        for (name, size) in [("Calibri", 9.0), ("Calibri", 20.0), ("Arial", 11.0)] {
            let font = Font { name: name.into(), size, ..Font::default() };
            let n = NumberWidth::of(&font, "96%").unwrap();
            assert!(n.column <= n.text && fitted_width(Some(n), 200.0, n.text - 5.0, n.text) == Some(n.text), "{name} {size}");
        }
        let unknown = Font { name: "Some Other Font".into(), ..Font::default() };
        assert!(NumberWidth::of(&unknown, "1").is_none() && fitted_width(None, 10.0, 5.0, 9.0).is_none());
    }

    #[test]
    fn a_general_number_is_shortened_to_characters_that_fit() {
        let font = Font { name: "Calibri".into(), size: 11.0, ..Font::default() };
        for room in 12..90 {
            let room = room as f32;
            let n = general_chars(&font, 7.4, room, 1.0);
            assert!(n == 1 || fitted_width(NumberWidth::of(&font, &"8".repeat(n)), 80.0, room - 5.0, room).is_some(), "{n} in {room}");
            assert_eq!(n, general_chars(&font, 7.4, room * 1.5, 1.5));
        }
        assert_eq!(general_chars(&font, 7.4, 64.0, 1.0), 8);
    }
}
