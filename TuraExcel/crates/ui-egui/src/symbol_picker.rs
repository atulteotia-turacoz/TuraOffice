//! Insert › Symbol: a picker for any character. The Symbols tab has a font to view the characters
//! in, the Unicode subset (block) list, a scrolling grid of characters, the recently used symbols,
//! a character code box (Unicode, hexadecimal or decimal) and a search over the names of common
//! symbols; Special Characters lists dashes, spaces, quotes and marks by name. Insert runs
//! `insert.symbol`, so CLI and MCP callers insert the same way.

use egui::{FontId, Sense, Stroke, StrokeKind, Ui, vec2};
use serde_json::{Value as Json, json};

use crate::SheetApp;
use crate::dialogs::Dialog;
use crate::theme::{self, Tokens};

/// The Unicode blocks the subset list offers: name, first and last code point.
pub(crate) const BLOCKS: &[(&str, u32, u32)] = &[
    ("Basic Latin", 0x0020, 0x007E),
    ("Latin-1 Supplement", 0x00A0, 0x00FF),
    ("Latin Extended-A", 0x0100, 0x017F),
    ("Latin Extended-B", 0x0180, 0x024F),
    ("IPA Extensions", 0x0250, 0x02AF),
    ("Spacing Modifier Letters", 0x02B0, 0x02FF),
    ("Combining Diacritical Marks", 0x0300, 0x036F),
    ("Greek and Coptic", 0x0370, 0x03FF),
    ("Cyrillic", 0x0400, 0x04FF),
    ("Armenian", 0x0530, 0x058F),
    ("Hebrew", 0x0590, 0x05FF),
    ("Arabic", 0x0600, 0x06FF),
    ("Devanagari", 0x0900, 0x097F),
    ("Bengali", 0x0980, 0x09FF),
    ("Gurmukhi", 0x0A00, 0x0A7F),
    ("Gujarati", 0x0A80, 0x0AFF),
    ("Tamil", 0x0B80, 0x0BFF),
    ("Telugu", 0x0C00, 0x0C7F),
    ("Kannada", 0x0C80, 0x0CFF),
    ("Malayalam", 0x0D00, 0x0D7F),
    ("Thai", 0x0E00, 0x0E7F),
    ("Georgian", 0x10A0, 0x10FF),
    ("Latin Extended Additional", 0x1E00, 0x1EFF),
    ("Greek Extended", 0x1F00, 0x1FFF),
    ("General Punctuation", 0x2000, 0x206F),
    ("Superscripts and Subscripts", 0x2070, 0x209F),
    ("Currency Symbols", 0x20A0, 0x20CF),
    ("Letterlike Symbols", 0x2100, 0x214F),
    ("Number Forms", 0x2150, 0x218F),
    ("Arrows", 0x2190, 0x21FF),
    ("Mathematical Operators", 0x2200, 0x22FF),
    ("Miscellaneous Technical", 0x2300, 0x23FF),
    ("Enclosed Alphanumerics", 0x2460, 0x24FF),
    ("Box Drawing", 0x2500, 0x257F),
    ("Block Elements", 0x2580, 0x259F),
    ("Geometric Shapes", 0x25A0, 0x25FF),
    ("Miscellaneous Symbols", 0x2600, 0x26FF),
    ("Dingbats", 0x2700, 0x27BF),
    ("Supplemental Arrows-A", 0x27F0, 0x27FF),
    ("Supplemental Arrows-B", 0x2900, 0x297F),
    ("Supplemental Mathematical Operators", 0x2A00, 0x2AFF),
    ("Miscellaneous Symbols and Arrows", 0x2B00, 0x2BFF),
    ("CJK Symbols and Punctuation", 0x3000, 0x303F),
    ("Hiragana", 0x3040, 0x309F),
    ("Katakana", 0x30A0, 0x30FF),
    ("Alphabetic Presentation Forms", 0xFB00, 0xFB4F),
    ("Halfwidth and Fullwidth Forms", 0xFF00, 0xFFEF),
];

/// Names of common symbols, for the name line under the grid and for search.
pub(crate) const NAMED: &[(char, &str)] = &[
    ('!', "Exclamation Mark"),
    ('"', "Quotation Mark"),
    ('#', "Number Sign"),
    ('$', "Dollar Sign"),
    ('%', "Percent Sign"),
    ('&', "Ampersand"),
    ('\'', "Apostrophe"),
    ('*', "Asterisk"),
    ('+', "Plus Sign"),
    ('-', "Hyphen-Minus"),
    ('/', "Solidus"),
    ('<', "Less-Than Sign"),
    ('=', "Equals Sign"),
    ('>', "Greater-Than Sign"),
    ('?', "Question Mark"),
    ('@', "Commercial At"),
    ('\\', "Reverse Solidus"),
    ('^', "Circumflex Accent"),
    ('_', "Low Line"),
    ('`', "Grave Accent"),
    ('|', "Vertical Line"),
    ('~', "Tilde"),
    ('\u{A0}', "No-Break Space"),
    ('¡', "Inverted Exclamation Mark"),
    ('¢', "Cent Sign"),
    ('£', "Pound Sign"),
    ('¤', "Currency Sign"),
    ('¥', "Yen Sign"),
    ('¦', "Broken Bar"),
    ('§', "Section Sign"),
    ('¨', "Diaeresis"),
    ('©', "Copyright Sign"),
    ('ª', "Feminine Ordinal Indicator"),
    ('«', "Left-Pointing Double Angle Quotation Mark"),
    ('¬', "Not Sign"),
    ('\u{AD}', "Soft Hyphen"),
    ('®', "Registered Sign"),
    ('¯', "Macron"),
    ('°', "Degree Sign"),
    ('±', "Plus-Minus Sign"),
    ('²', "Superscript Two"),
    ('³', "Superscript Three"),
    ('´', "Acute Accent"),
    ('µ', "Micro Sign"),
    ('¶', "Pilcrow Sign"),
    ('·', "Middle Dot"),
    ('¹', "Superscript One"),
    ('º', "Masculine Ordinal Indicator"),
    ('»', "Right-Pointing Double Angle Quotation Mark"),
    ('¼', "Vulgar Fraction One Quarter"),
    ('½', "Vulgar Fraction One Half"),
    ('¾', "Vulgar Fraction Three Quarters"),
    ('¿', "Inverted Question Mark"),
    ('×', "Multiplication Sign"),
    ('÷', "Division Sign"),
    ('Æ', "Latin Capital Letter AE"),
    ('Ø', "Latin Capital Letter O with Stroke"),
    ('ß', "Latin Small Letter Sharp S"),
    ('æ', "Latin Small Letter AE"),
    ('ø', "Latin Small Letter O with Stroke"),
    ('Œ', "Latin Capital Ligature OE"),
    ('œ', "Latin Small Ligature OE"),
    ('ƒ', "Latin Small Letter F with Hook"),
    ('ˆ', "Modifier Letter Circumflex Accent"),
    ('˜', "Small Tilde"),
    ('Α', "Greek Capital Letter Alpha"),
    ('Β', "Greek Capital Letter Beta"),
    ('Γ', "Greek Capital Letter Gamma"),
    ('Δ', "Greek Capital Letter Delta"),
    ('Θ', "Greek Capital Letter Theta"),
    ('Λ', "Greek Capital Letter Lamda"),
    ('Π', "Greek Capital Letter Pi"),
    ('Σ', "Greek Capital Letter Sigma"),
    ('Φ', "Greek Capital Letter Phi"),
    ('Ψ', "Greek Capital Letter Psi"),
    ('Ω', "Greek Capital Letter Omega"),
    ('α', "Greek Small Letter Alpha"),
    ('β', "Greek Small Letter Beta"),
    ('γ', "Greek Small Letter Gamma"),
    ('δ', "Greek Small Letter Delta"),
    ('ε', "Greek Small Letter Epsilon"),
    ('ζ', "Greek Small Letter Zeta"),
    ('η', "Greek Small Letter Eta"),
    ('θ', "Greek Small Letter Theta"),
    ('ι', "Greek Small Letter Iota"),
    ('κ', "Greek Small Letter Kappa"),
    ('λ', "Greek Small Letter Lamda"),
    ('μ', "Greek Small Letter Mu"),
    ('ν', "Greek Small Letter Nu"),
    ('ξ', "Greek Small Letter Xi"),
    ('π', "Greek Small Letter Pi"),
    ('ρ', "Greek Small Letter Rho"),
    ('σ', "Greek Small Letter Sigma"),
    ('τ', "Greek Small Letter Tau"),
    ('υ', "Greek Small Letter Upsilon"),
    ('φ', "Greek Small Letter Phi"),
    ('χ', "Greek Small Letter Chi"),
    ('ψ', "Greek Small Letter Psi"),
    ('ω', "Greek Small Letter Omega"),
    ('\u{2002}', "En Space"),
    ('\u{2003}', "Em Space"),
    ('\u{2005}', "Four-Per-Em Space"),
    ('\u{2009}', "Thin Space"),
    ('\u{200B}', "Zero Width Space"),
    ('\u{200C}', "Zero Width Non-Joiner"),
    ('\u{200D}', "Zero Width Joiner"),
    ('\u{200E}', "Left-to-Right Mark"),
    ('\u{200F}', "Right-to-Left Mark"),
    ('‐', "Hyphen"),
    ('\u{2011}', "Non-Breaking Hyphen"),
    ('–', "En Dash"),
    ('—', "Em Dash"),
    ('‖', "Double Vertical Line"),
    ('‘', "Left Single Quotation Mark"),
    ('’', "Right Single Quotation Mark"),
    ('‚', "Single Low-9 Quotation Mark"),
    ('“', "Left Double Quotation Mark"),
    ('”', "Right Double Quotation Mark"),
    ('„', "Double Low-9 Quotation Mark"),
    ('†', "Dagger"),
    ('‡', "Double Dagger"),
    ('•', "Bullet"),
    ('…', "Horizontal Ellipsis"),
    ('‰', "Per Mille Sign"),
    ('′', "Prime"),
    ('″', "Double Prime"),
    ('‹', "Single Left-Pointing Angle Quotation Mark"),
    ('›', "Single Right-Pointing Angle Quotation Mark"),
    ('‼', "Double Exclamation Mark"),
    ('⁄', "Fraction Slash"),
    ('⁰', "Superscript Zero"),
    ('⁴', "Superscript Four"),
    ('ⁿ', "Superscript Latin Small Letter N"),
    ('₀', "Subscript Zero"),
    ('₁', "Subscript One"),
    ('₂', "Subscript Two"),
    ('₃', "Subscript Three"),
    ('₣', "French Franc Sign"),
    ('₤', "Lira Sign"),
    ('₦', "Naira Sign"),
    ('₩', "Won Sign"),
    ('₪', "New Sheqel Sign"),
    ('₫', "Dong Sign"),
    ('€', "Euro Sign"),
    ('₭', "Kip Sign"),
    ('₱', "Peso Sign"),
    ('₴', "Hryvnia Sign"),
    ('₹', "Indian Rupee Sign"),
    ('₺', "Turkish Lira Sign"),
    ('₽', "Ruble Sign"),
    ('₿', "Bitcoin Sign"),
    ('℃', "Degree Celsius"),
    ('℉', "Degree Fahrenheit"),
    ('№', "Numero Sign"),
    ('℗', "Sound Recording Copyright"),
    ('℠', "Service Mark"),
    ('™', "Trade Mark Sign"),
    ('Ω', "Ohm Sign"),
    ('℮', "Estimated Symbol"),
    ('⅓', "Vulgar Fraction One Third"),
    ('⅔', "Vulgar Fraction Two Thirds"),
    ('⅛', "Vulgar Fraction One Eighth"),
    ('⅜', "Vulgar Fraction Three Eighths"),
    ('⅝', "Vulgar Fraction Five Eighths"),
    ('⅞', "Vulgar Fraction Seven Eighths"),
    ('Ⅰ', "Roman Numeral One"),
    ('Ⅴ', "Roman Numeral Five"),
    ('Ⅹ', "Roman Numeral Ten"),
    ('←', "Leftwards Arrow"),
    ('↑', "Upwards Arrow"),
    ('→', "Rightwards Arrow"),
    ('↓', "Downwards Arrow"),
    ('↔', "Left Right Arrow"),
    ('↕', "Up Down Arrow"),
    ('↵', "Downwards Arrow with Corner Leftwards"),
    ('⇐', "Leftwards Double Arrow"),
    ('⇑', "Upwards Double Arrow"),
    ('⇒', "Rightwards Double Arrow"),
    ('⇓', "Downwards Double Arrow"),
    ('⇔', "Left Right Double Arrow"),
    ('∀', "For All"),
    ('∂', "Partial Differential"),
    ('∃', "There Exists"),
    ('∅', "Empty Set"),
    ('∆', "Increment"),
    ('∇', "Nabla"),
    ('∈', "Element Of"),
    ('∉', "Not an Element Of"),
    ('∏', "N-Ary Product"),
    ('∑', "N-Ary Summation"),
    ('−', "Minus Sign"),
    ('∓', "Minus-or-Plus Sign"),
    ('∕', "Division Slash"),
    ('∙', "Bullet Operator"),
    ('√', "Square Root"),
    ('∛', "Cube Root"),
    ('∝', "Proportional To"),
    ('∞', "Infinity"),
    ('∠', "Angle"),
    ('∧', "Logical And"),
    ('∨', "Logical Or"),
    ('∩', "Intersection"),
    ('∪', "Union"),
    ('∫', "Integral"),
    ('∴', "Therefore"),
    ('∵', "Because"),
    ('∼', "Tilde Operator"),
    ('≅', "Approximately Equal To"),
    ('≈', "Almost Equal To"),
    ('≠', "Not Equal To"),
    ('≡', "Identical To"),
    ('≤', "Less-Than or Equal To"),
    ('≥', "Greater-Than or Equal To"),
    ('≪', "Much Less-Than"),
    ('≫', "Much Greater-Than"),
    ('⊂', "Subset Of"),
    ('⊃', "Superset Of"),
    ('⊆', "Subset of or Equal To"),
    ('⊇', "Superset of or Equal To"),
    ('⊕', "Circled Plus"),
    ('⊗', "Circled Times"),
    ('⊥', "Up Tack"),
    ('⋅', "Dot Operator"),
    ('⌀', "Diameter Sign"),
    ('⌘', "Place of Interest Sign"),
    ('⌚', "Watch"),
    ('⌛', "Hourglass"),
    ('⏎', "Return Symbol"),
    ('①', "Circled Digit One"),
    ('②', "Circled Digit Two"),
    ('③', "Circled Digit Three"),
    ('─', "Box Drawings Light Horizontal"),
    ('│', "Box Drawings Light Vertical"),
    ('█', "Full Block"),
    ('░', "Light Shade"),
    ('■', "Black Square"),
    ('□', "White Square"),
    ('▪', "Black Small Square"),
    ('▲', "Black Up-Pointing Triangle"),
    ('△', "White Up-Pointing Triangle"),
    ('▶', "Black Right-Pointing Triangle"),
    ('▼', "Black Down-Pointing Triangle"),
    ('◀', "Black Left-Pointing Triangle"),
    ('◆', "Black Diamond"),
    ('◇', "White Diamond"),
    ('○', "White Circle"),
    ('●', "Black Circle"),
    ('◎', "Bullseye"),
    ('☀', "Black Sun with Rays"),
    ('☁', "Cloud"),
    ('☂', "Umbrella"),
    ('★', "Black Star"),
    ('☆', "White Star"),
    ('☎', "Black Telephone"),
    ('☐', "Ballot Box"),
    ('☑', "Ballot Box with Check"),
    ('☒', "Ballot Box with X"),
    ('☕', "Hot Beverage"),
    ('☚', "Black Left Pointing Index"),
    ('☛', "Black Right Pointing Index"),
    ('☹', "White Frowning Face"),
    ('☺', "White Smiling Face"),
    ('☻', "Black Smiling Face"),
    ('♀', "Female Sign"),
    ('♂', "Male Sign"),
    ('♠', "Black Spade Suit"),
    ('♣', "Black Club Suit"),
    ('♥', "Black Heart Suit"),
    ('♦', "Black Diamond Suit"),
    ('♪', "Eighth Note"),
    ('♫', "Beamed Eighth Notes"),
    ('⚠', "Warning Sign"),
    ('⚡', "High Voltage Sign"),
    ('✂', "Black Scissors"),
    ('✈', "Airplane"),
    ('✉', "Envelope"),
    ('✎', "Lower Right Pencil"),
    ('✓', "Check Mark"),
    ('✔', "Heavy Check Mark"),
    ('✕', "Multiplication X"),
    ('✖', "Heavy Multiplication X"),
    ('✗', "Ballot X"),
    ('✘', "Heavy Ballot X"),
    ('✱', "Heavy Asterisk"),
    ('❤', "Heavy Black Heart"),
    ('❶', "Dingbat Negative Circled Digit One"),
    ('➔', "Heavy Wide-Headed Rightwards Arrow"),
    ('⟵', "Long Leftwards Arrow"),
    ('⟶', "Long Rightwards Arrow"),
    ('⬅', "Leftwards Black Arrow"),
    ('⬆', "Upwards Black Arrow"),
    ('⬇', "Downwards Black Arrow"),
    ('〒', "Postal Mark"),
    ('ﬁ', "Latin Small Ligature FI"),
    ('ﬂ', "Latin Small Ligature FL"),
];

/// The Special Characters tab: dashes, spaces, quotes and marks, by name.
pub(crate) const SPECIAL: &[(char, &str)] = &[
    ('—', "Em Dash"),
    ('–', "En Dash"),
    ('\u{2011}', "Nonbreaking Hyphen"),
    ('\u{AD}', "Optional Hyphen"),
    ('\u{2003}', "Em Space"),
    ('\u{2002}', "En Space"),
    ('\u{2005}', "1/4 Em Space"),
    ('\u{A0}', "Nonbreaking Space"),
    ('©', "Copyright"),
    ('®', "Registered"),
    ('™', "Trademark"),
    ('§', "Section"),
    ('¶', "Paragraph"),
    ('…', "Ellipsis"),
    ('‘', "Single Opening Quote"),
    ('’', "Single Closing Quote"),
    ('“', "Double Opening Quote"),
    ('”', "Double Closing Quote"),
    ('\u{200B}', "Zero Width Space"),
    ('\u{200C}', "Zero Width Non-Joiner"),
    ('\u{200D}', "Zero Width Joiner"),
    ('\u{200E}', "Left-to-Right Mark"),
    ('\u{200F}', "Right-to-Left Mark"),
    ('•', "Bullet"),
    ('°', "Degree"),
    ('±', "Plus-Minus"),
    ('†', "Dagger"),
    ('‡', "Double Dagger"),
];

/// The recently used symbols before any was used.
const FIRST_RECENT: [char; 20] = ['€', '£', '¥', '©', '®', '™', '±', '≠', '≤', '≥', '÷', '×', '∞', 'µ', 'α', 'β', 'π', 'Ω', '∑', '☺'];

/// How many recently used symbols are kept.
const RECENT_MAX: usize = 20;

/// The grid's columns.
const COLUMNS: usize = 16;

/// The name of `c`: its entry in [`NAMED`] or [`SPECIAL`], else its code point.
pub(crate) fn name_of(c: char) -> String {
    NAMED.iter().chain(SPECIAL).find(|(k, _)| *k == c).map_or_else(|| format!("U+{:04X}", c as u32), |(_, n)| (*n).to_string())
}

/// The characters of a block that can be inserted (no control characters, no unassigned code
/// points Rust knows of).
pub(crate) fn block_chars(block: usize) -> Vec<char> {
    let Some(&(_, start, end)) = BLOCKS.get(block) else { return Vec::new() };
    (start..=end).filter_map(char::from_u32).filter(|c| !c.is_control()).collect()
}

/// The block that holds `c`, if the list has one.
pub(crate) fn block_of(c: char) -> Option<usize> {
    BLOCKS.iter().position(|&(_, start, end)| (start..=end).contains(&(c as u32)))
}

/// The named symbols whose name holds every word of `query` (case ignored), in list order.
pub(crate) fn search(query: &str) -> Vec<char> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<char> = Vec::new();
    for (c, name) in NAMED.iter().chain(SPECIAL) {
        let name = name.to_lowercase();
        if words.iter().all(|w| name.contains(w.as_str())) && !out.contains(c) {
            out.push(*c);
        }
    }
    out
}

/// The character a character code names: hexadecimal (`from` is `hex`) or decimal.
pub(crate) fn from_code(text: &str, from: &str) -> Option<char> {
    let t = text.trim();
    let n = if from == "dec" { t.parse::<u32>().ok()? } else { u32::from_str_radix(t.trim_start_matches("U+").trim_start_matches("u+"), 16).ok()? };
    char::from_u32(n).filter(|c| !c.is_control())
}

fn recent_id() -> egui::Id {
    egui::Id::unique("insert_symbol_recent")
}

/// The recently used symbols, most recent first (kept for the session).
pub(crate) fn recent(ctx: &egui::Context) -> Vec<char> {
    ctx.data(|d| d.get_temp::<Vec<char>>(recent_id())).unwrap_or_else(|| FIRST_RECENT.to_vec())
}

/// Puts `c` first among the recently used symbols.
pub(crate) fn remember(ctx: &egui::Context, c: char) {
    let mut list = recent(ctx);
    list.retain(|x| *x != c);
    list.insert(0, c);
    list.truncate(RECENT_MAX);
    ctx.data_mut(|d| d.insert_temp(recent_id(), list));
}

/// Inserts `c` through `insert.symbol` and remembers it.
pub(crate) fn insert(app: &mut SheetApp, ctx: &egui::Context, c: char) {
    remember(ctx, c);
    app.run_or_alert("insert.symbol", json!({"char": c.to_string()}));
}

/// How a character shows in the grid: spaces and marks that draw nothing get a visible stand-in.
fn shown(c: char) -> String {
    match c as u32 {
        0x20 | 0xA0 | 0x2000..=0x200F | 0x2028..=0x202F | 0x205F..=0x206F | 0xAD | 0x3000 => "·".to_string(),
        0x0300..=0x036F => format!("◌{c}"),
        _ => c.to_string(),
    }
}

/// One character cell of a grid; its accessible name is the character's name.
fn char_cell(ui: &mut Ui, c: char, selected: bool, font: &FontId) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let t = Tokens::get(ui.ctx());
    let fill = if selected {
        t.accent
    } else if resp.hovered() {
        t.hover
    } else {
        t.window
    };
    ui.painter().rect_filled(r, 0.0, fill);
    ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, t.separator), StrokeKind::Inside);
    let color = if selected { t.on_accent } else { t.text };
    let has = ui.ctx().fonts_mut(|f| f.families().contains(&font.family));
    let font = if has { font.clone() } else { theme::ui_font(15.0) };
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, shown(c), font, color);
    let name = name_of(c);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    resp
}

/// The Symbol dialog, opened on the subset of the character `params` names in `char`, if any.
pub(crate) fn open(params: &Json) -> Dialog {
    let mut d = Dialog::custom("symbol", "Symbol", json!({"tab": "symbols", "block": 0, "from": "hex"}));
    if let Some(c) = params.get("char").and_then(Json::as_str).and_then(|s| s.chars().next()) {
        d.set_value("char", json!(c.to_string()));
        d.set_value("codeText", json!(format!("{:04X}", c as u32)));
        if let Some(b) = block_of(c) {
            d.set_value("block", json!(b));
        }
    }
    d
}

/// The dialog's body.
pub(crate) fn dialog(app: &mut SheetApp, ui: &mut Ui, d: &mut Dialog, open: &mut bool) {
    let lang = crate::i18n::current(ui.ctx());
    let ctx = ui.ctx().clone();
    let tab = d.values.get("tab").and_then(Json::as_str).unwrap_or("symbols").to_string();
    ui.horizontal(|ui| {
        for (key, label) in [("symbols", "Symbols"), ("special", "Special Characters")] {
            if ui.selectable_label(tab == key, lang.tr(label)).clicked() {
                d.set_value("tab", json!(key));
            }
        }
    });
    ui.separator();
    let current = d.values.get("char").and_then(Json::as_str).and_then(|s| s.chars().next());
    let mut picked: Option<char> = None;
    let mut insert_now: Option<char> = None;
    if tab == "special" {
        egui::ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
            egui::Grid::new("special_chars").num_columns(2).striped(true).show(ui, |ui| {
                ui.label(egui::RichText::new(lang.tr("Character")).strong());
                ui.label(egui::RichText::new(lang.tr("Name")).strong());
                ui.end_row();
                for &(c, name) in SPECIAL {
                    let sel = current == Some(c);
                    let a = ui.selectable_label(sel, shown(c));
                    let b = ui.selectable_label(sel, lang.tr(name));
                    if a.clicked() || b.clicked() {
                        picked = Some(c);
                    }
                    if a.double_clicked() || b.double_clicked() {
                        insert_now = Some(c);
                    }
                    ui.end_row();
                }
            });
        });
    } else {
        let font_name = d.values.get("font").and_then(Json::as_str).unwrap_or("").to_string();
        let block = d.values.get("block").and_then(Json::as_u64).unwrap_or(0) as usize;
        let query = d.values.get("search").and_then(Json::as_str).unwrap_or("").to_string();
        ui.horizontal(|ui| {
            ui.label(lang.tr("Font:"));
            let normal = lang.tr("(normal text)").to_string();
            egui::ComboBox::from_id_salt("symbol_font")
                .width(150.0)
                .selected_text(if font_name.is_empty() { normal.as_str() } else { &font_name })
                .show_ui(ui, |ui| {
                    if ui.selectable_label(font_name.is_empty(), normal.as_str()).clicked() {
                        d.set_value("font", json!(""));
                    }
                    for f in crate::ribbon::FONTS {
                        if ui.selectable_label(font_name == *f, *f).clicked() {
                            d.set_value("font", json!(f));
                        }
                    }
                });
            ui.label(lang.tr("Subset:"));
            let name = BLOCKS.get(block).map_or("", |b| b.0);
            egui::ComboBox::from_id_salt("symbol_subset").width(190.0).selected_text(lang.tr(name)).height(320.0).show_ui(ui, |ui| {
                for (i, (n, ..)) in BLOCKS.iter().enumerate() {
                    if ui.selectable_label(i == block, lang.tr(n)).clicked() {
                        d.set_value("block", json!(i));
                        d.set_value("search", json!(""));
                    }
                }
            });
        });
        if !font_name.is_empty() {
            ui.label(egui::RichText::new(lang.tr("The font shows the characters; the symbol takes the cell's font.")).small().weak());
        }
        ui.horizontal(|ui| {
            ui.label(lang.tr("Search:"));
            let mut q = query.clone();
            let resp = ui.add(egui::TextEdit::singleline(&mut q).desired_width(220.0).hint_text(lang.tr("Symbol name, e.g. arrow, euro")));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Search symbols"));
            if q != query {
                d.set_value("search", json!(q));
            }
        });
        let chars = if query.trim().is_empty() { block_chars(block) } else { search(&query) };
        let family = if font_name.is_empty() { egui::FontFamily::Name(theme::CELL.into()) } else { theme::cell_family(&font_name, false, false) };
        let font = FontId::new(15.0, family);
        if chars.is_empty() {
            ui.label(lang.tr("No symbol has that name."));
        }
        let rows = chars.len().div_ceil(COLUMNS);
        egui::ScrollArea::vertical()
            .id_salt(("symbol_grid", block, query.clone()))
            .max_height(26.0 * 8.0 + 2.0)
            .auto_shrink([false, true])
            .show_rows(ui, 26.0, rows, |ui, range| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                for row in range {
                    ui.horizontal(|ui| {
                        for &c in chars.iter().skip(row * COLUMNS).take(COLUMNS) {
                            let resp = char_cell(ui, c, current == Some(c), &font);
                            if resp.clicked() {
                                picked = Some(c);
                            }
                            if resp.double_clicked() {
                                insert_now = Some(c);
                            }
                        }
                    });
                }
            });
        ui.add_space(4.0);
        ui.label(lang.tr("Recently used symbols:"));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for c in recent(&ctx) {
                let resp = char_cell(ui, c, false, &font);
                if resp.clicked() {
                    picked = Some(c);
                }
                if resp.double_clicked() {
                    insert_now = Some(c);
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let from = d.values.get("from").and_then(Json::as_str).unwrap_or("hex").to_string();
            ui.label(lang.tr("Character code:"));
            let mut code = d.values.get("codeText").and_then(Json::as_str).unwrap_or("").to_string();
            let resp = ui.add(egui::TextEdit::singleline(&mut code).desired_width(70.0));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Character code"));
            if resp.changed() {
                d.set_value("codeText", json!(code.clone()));
                if let Some(c) = from_code(&code, &from) {
                    d.set_value("char", json!(c.to_string()));
                    if let Some(b) = block_of(c) {
                        d.set_value("block", json!(b));
                    }
                    d.set_value("search", json!(""));
                }
            }
            ui.label(lang.tr("from:"));
            egui::ComboBox::from_id_salt("symbol_code_from")
                .selected_text(lang.tr(if from == "dec" { "Unicode (decimal)" } else { "Unicode (hex)" }))
                .show_ui(ui, |ui| {
                    for (key, label) in [("hex", "Unicode (hex)"), ("dec", "Unicode (decimal)")] {
                        if ui.selectable_label(from == key, lang.tr(label)).clicked() {
                            d.set_value("from", json!(key));
                            if let Some(c) = current {
                                let text = if key == "dec" { (c as u32).to_string() } else { format!("{:04X}", c as u32) };
                                d.set_value("codeText", json!(text));
                            }
                        }
                    }
                });
        });
    }
    if let Some(c) = picked.or(insert_now) {
        d.set_value("char", json!(c.to_string()));
        let from = d.values.get("from").and_then(Json::as_str).unwrap_or("hex");
        let text = if from == "dec" { (c as u32).to_string() } else { format!("{:04X}", c as u32) };
        d.set_value("codeText", json!(text));
    }
    let current = d.values.get("char").and_then(Json::as_str).and_then(|s| s.chars().next());
    ui.add_space(4.0);
    ui.label(current.map_or_else(String::new, |c| format!("{} (U+{:04X})", name_of(c), c as u32)));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(lang.tr("Close")).clicked() {
                *open = false;
            }
            let t = Tokens::get(ui.ctx());
            let button = egui::Button::new(egui::RichText::new(format!("  {}  ", lang.tr("Insert"))).color(t.on_accent)).fill(t.accent);
            let resp = ui.add_enabled(current.is_some(), button);
            // Named apart from the Insert tab, for screen readers and tests.
            let name = lang.tr("Insert Symbol");
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, current.is_some(), name));
            if resp.clicked()
                && let Some(c) = current
            {
                insert_now = Some(c);
            }
        });
    });
    if let Some(c) = insert_now {
        insert(app, &ctx, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_search_codes_and_blocks() {
        assert_eq!(name_of('€'), "Euro Sign");
        assert_eq!(name_of('\u{E000}'), "U+E000");
        assert!(search("euro").contains(&'€'));
        assert!(search("right arrow").contains(&'→'));
        assert!(search("  ").is_empty());
        assert_eq!(from_code("00A9", "hex"), Some('©'));
        assert_eq!(from_code("U+2014", "hex"), Some('—'));
        assert_eq!(from_code("169", "dec"), Some('©'));
        assert_eq!(from_code("0007", "hex"), None, "a control character is not inserted");
        assert_eq!(from_code("zz", "hex"), None);
        let latin1 = block_of('é').unwrap();
        assert!(block_chars(latin1).contains(&'é'));
        assert!(BLOCKS.iter().all(|(_, a, b)| a <= b));
        assert!(block_chars(0).iter().all(|c| !c.is_control()));
        // Every special character has its name in the list the name line reads.
        assert!(SPECIAL.iter().all(|(c, _)| !name_of(*c).starts_with("U+")));
    }
}
