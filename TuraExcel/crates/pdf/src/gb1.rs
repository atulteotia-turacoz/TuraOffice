//! Which characters the predefined, non-embedded Adobe-GB1 font can be trusted to show.

/// Punctuation and symbols of the GBK character set, outside the ranges of [`covers`].
const SYMBOLS: &str = "‐―‖‥′″‵※℃℅℉№℡←↑→↓↖↗↘↙∈∏∑∕√∝∞∟∠∣∥∧∨∩∪∫∮∴∵∶∷∽≈≌≒≠≡≤≥≦≧≮≯⊕⊙⊥⊿⌒■□▲△▼▽◆◇○◎●◢◣◤◥★☆☉♀♂ˇˉˊˋ˙";

/// Whether a reader with a Simplified Chinese font shows `c`. Text in another script (Devanagari,
/// Thai, Hebrew, Hangul…) and emoji set in that font print as blanks.
pub(crate) fn covers(c: char) -> bool {
    matches!(
        c,
        '\u{0391}'..='\u{03A9}' | '\u{03B1}'..='\u{03C9}' // Greek without accents
            | 'Ё' | 'А'..='я' | 'ё'
            | '\u{2000}'..='\u{200F}' | '\u{2028}'..='\u{202F}' | '\u{205F}'..='\u{206F}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' // no ink
            | '\u{2160}'..='\u{216B}' | '\u{2170}'..='\u{2179}' // Roman numerals
            | '\u{2460}'..='\u{249B}' // enclosed numbers
            | '\u{2500}'..='\u{2573}' | '\u{2581}'..='\u{2595}' // box drawing
            | '\u{2E80}'..='\u{312F}' // radicals, CJK punctuation, kana, Bopomofo
            | '\u{3220}'..='\u{33FF}'
            | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' // ideographs
            | '\u{FE30}'..='\u{FE4F}' | '\u{FF01}'..='\u{FF5E}' | '\u{FFE0}'..='\u{FFE5}'
    ) || SYMBOLS.contains(c)
}
