//! Advance widths of the fonts workbooks name most, so whether a number fits its column can be
//! decided for the font the column was sized in, not for whichever substitute draws it.
//!
//! Source of the Calibri widths: the advance widths of Carlito Regular and Carlito Bold (SIL Open
//! Font License 1.1, from storytold/craft-fonts), whose advances match Calibri's by design, in
//! 1/1000 em. Only these numbers are here; no font file is included. Aptos Narrow has no such
//! twin: its digits measure 0.511 em against Calibri's 0.507 (inferred from printed output, see
//! turaexcel PR #2437), so it gets that width for its digits and Calibri's for the rest, adjusted so
//! that `15-May-2026` and `96%` come out as wide as they measure in Excel.
use crate::{Font, drawn, metrics, needs_cid};

/// Carlito Regular, chars 32..=126.
const CALIBRI: [u16; 95] = [
    226, 326, 401, 498, 507, 715, 682, 221, 303, 303, 498, 498, 250, 306, 252, 386, // ' '..'/'
    507, 507, 507, 507, 507, 507, 507, 507, 507, 507, // '0'..'9'
    268, 268, 498, 498, 498, 463, 894, // ':'..'@'
    579, 544, 533, 615, 488, 459, 631, 623, 252, 319, 520, 420, 855, // 'A'..'M'
    646, 662, 517, 673, 543, 459, 487, 642, 567, 890, 519, 487, 468, // 'N'..'Z'
    307, 386, 307, 498, 498, 291, // '['..'`'
    479, 525, 423, 525, 498, 305, 471, 525, 229, 239, 455, 229, 799, // 'a'..'m'
    525, 527, 525, 525, 349, 391, 335, 525, 452, 715, 433, 453, 395, // 'n'..'z'
    314, 460, 314, 498, // '{'..'~'
];

/// Carlito Bold, chars 32..=126.
const CALIBRI_BOLD: [u16; 95] = [
    226, 326, 438, 498, 507, 729, 705, 233, 312, 312, 498, 498, 258, 306, 267, 430, // ' '..'/'
    507, 507, 507, 507, 507, 507, 507, 507, 507, 507, // '0'..'9'
    276, 276, 498, 498, 498, 463, 898, // ':'..'@'
    606, 561, 529, 630, 488, 459, 637, 631, 267, 331, 547, 423, 874, // 'A'..'M'
    659, 676, 532, 686, 563, 473, 495, 653, 591, 906, 551, 520, 478, // 'N'..'Z'
    325, 430, 325, 498, 498, 300, // '['..'`'
    494, 537, 418, 537, 503, 316, 474, 537, 246, 255, 480, 246, 813, // 'a'..'m'
    537, 538, 537, 537, 355, 399, 347, 537, 473, 745, 459, 474, 397, // 'n'..'z'
    344, 475, 344, 498, // '{'..'~'
];

/// The widths a font name stands for.
enum Widths {
    Table(&'static [u16; 95]),
    AptosNarrow(&'static [u16; 95]),
    Standard(Font),
}

fn calibri(bold: bool) -> &'static [u16; 95] {
    if bold { &CALIBRI_BOLD } else { &CALIBRI }
}

/// Whether the narrowest column for a number in the font called `name` was measured in Excel.
pub fn has_measured_fit(name: &str) -> bool {
    matches!(name.trim().to_ascii_lowercase().as_str(), "calibri" | "carlito" | "aptos narrow")
}

fn widths_of(name: &str, bold: bool) -> Option<Widths> {
    let standard = |regular, heavy| Some(Widths::Standard(if bold { heavy } else { regular }));
    match name.trim().to_ascii_lowercase().as_str() {
        "calibri" | "calibri light" | "carlito" => Some(Widths::Table(calibri(bold))),
        "aptos narrow" => Some(Widths::AptosNarrow(calibri(bold))),
        "arial" | "helvetica" | "liberation sans" | "arimo" => standard(Font::Helvetica, Font::HelveticaBold),
        "times new roman" | "times" | "liberation serif" | "tinos" => standard(Font::TimesRoman, Font::TimesBold),
        "courier new" | "courier" | "liberation mono" | "cousine" => standard(Font::Courier, Font::CourierBold),
        _ => None,
    }
}

/// Width of `text` in ems set in the font called `name`, by that font's own advance widths, or
/// `None` for a font or a character whose widths aren't known here.
pub fn named_width(name: &str, bold: bool, text: &str) -> Option<f32> {
    let widths = widths_of(name, bold)?;
    let mut units = 0u64;
    for c in text.chars() {
        units += u64::from(match &widths {
            Widths::Table(table) => table_width(table, c)?,
            Widths::AptosNarrow(_) if c.is_ascii_digit() || drawn::code(c).is_some() => 511,
            Widths::AptosNarrow(_) if c == '%' => 840,
            Widths::AptosNarrow(table) => (u32::from(table_width(table, c)?) * 95 / 100) as u16,
            Widths::Standard(_) if needs_cid(c) => return None,
            Widths::Standard(font) => font.char_width(c),
        });
    }
    Some(units as f32 / 1000.0)
}

fn table_width(table: &[u16; 95], c: char) -> Option<u16> {
    let ascii = |c: char| table.get((c as u32).checked_sub(32)? as usize).copied();
    match c {
        '—' => Some(905),
        // As wide as `=` and `+`.
        '–' | '\u{2212}' => ascii('='),
        // A no-break space in all its widths: French and others group digits with it.
        '\u{202f}' => ascii(' '),
        _ if drawn::code(c).is_some() => ascii('0'),
        _ => ascii(c).or_else(|| metrics::fold(c).and_then(ascii)),
    }
}

#[cfg(test)]
mod tests {
    use super::named_width;

    #[test]
    fn every_month_of_a_date_fits_the_column_autofit_gives_it() {
        // 80 px at 96 dpi holds these dates in Calibri 11 (14.67 px), and barely: the substitute
        // Helvetica is wider than the column.
        let px = |name, text: &str| named_width(name, false, text).unwrap() * 11.0 * 96.0 / 72.0;
        for month in ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug"] {
            let date = format!("28-{month}-2026");
            assert!(px("Calibri", &date) <= 80.0 && px("Aptos Narrow", &date) <= 80.0, "{date}");
        }
        assert!(px("Arial", "28-May-2026") > 80.0);
        assert!(named_width("Calibri", true, "28-May-2026") > named_width("Calibri", false, "28-May-2026"));
    }

    #[test]
    fn unknown_fonts_and_characters_have_no_named_width() {
        assert_eq!(named_width("Some Other Font", false, "1"), None);
        assert_eq!(named_width("Calibri", false, "परि"), None);
        assert_eq!(named_width("Arial", false, "परि"), None);
        assert_eq!(named_width("calibri", false, "₹1"), named_width("Calibri", false, "11"));
    }
}
