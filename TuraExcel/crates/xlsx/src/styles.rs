//! `styles.xml`: reading cell formats and differential formats into model styles, and writing
//! the workbook's style table.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

use turaexcel_model::named_styles::{CellStyleInfo, CellStyleInfos, NormalStyle, PARTS};
use turaexcel_model::style::{DxfStated, Protection};
use turaexcel_model::{
    Alignment, Applied, BorderLine, BorderStyle, Borders, Color, Fill, Font, HAlign, NumFmt, PatternType, ReadingOrder, Style, ThemeFace, Underline,
    VAlign, VertAlign, Workbook,
};

use crate::tables::{INDEXED, builtin_format, builtin_id};
use crate::xml::{El, esc_attr, num};

// ---------------------------------------------------------------- reading

/// Longest font name kept, in characters (Excel's own limit is 31).
pub const MAX_FONT_NAME_CHARS: usize = 255;

/// Styles read from a file.
#[derive(Debug, Default)]
pub struct StylesIn {
    /// Cell formats (`cellXfs`) in file order.
    pub xfs: Vec<Style>,
    /// Differential formats (`dxfs`) in file order.
    pub dxfs: Vec<Style>,
    pub palette: Vec<u32>,
    /// Named cell styles (`cellStyles` with their `cellStyleXfs`).
    pub named: Vec<(String, Style)>,
    /// What the file says about them beside their formats, and the style of plain cells.
    pub info: CellStyleInfos,
    pub normal: Option<NormalStyle>,
    /// Custom number formats (`numFmts`) by id.
    pub num_fmts: HashMap<u32, String>,
}

pub fn read_color(e: &El, palette: &[u32]) -> Color {
    if e.flag("auto", false) {
        return Color::Auto;
    }
    if let Some(rgb) = e.attr("rgb") {
        return Color::from_hex(rgb).unwrap_or(Color::Auto);
    }
    if let Some(t) = e.attr_u32("theme") {
        if t > 11 {
            return Color::Auto;
        }
        let tint = e.attr_f64("tint").map(|v| (v * 1000.0).round().clamp(-1000.0, 1000.0) as i16).unwrap_or(0);
        return Color::Theme(t as u8, tint);
    }
    if let Some(i) = e.attr_u32("indexed") {
        return palette.get(i as usize).map(|&c| Color::Rgb(c)).unwrap_or(Color::Auto);
    }
    Color::Auto
}

fn opt_color(e: Option<&El>, palette: &[u32]) -> Color {
    e.map(|e| read_color(e, palette)).unwrap_or(Color::Auto)
}

const DEFAULT_FONT_FAMILY: u8 = 2;
const MAX_FONT_FAMILY: u8 = 14;
/// The longest value of an alignment's attribute, `centerContinuous`, with room to spare.
const MAX_ALIGNMENT_VALUE: usize = 32;

pub fn read_font(e: &El, palette: &[u32]) -> Font {
    model_font(&craft_xlsx::Font::read(&crate::chart::to_craft_el(e)), palette)
}

/// The format reader owns SpreadsheetML spelling and presence; the app owns its font limits,
/// palette and theme defaults, and conversion to the model's enums.
pub fn model_font(f: &craft_xlsx::Font, palette: &[u32]) -> Font {
    let def = Font::default();
    let color = match f.color.map(|c| (c.source, c.tint)) {
        Some((craft_xlsx::ColorSource::Theme(t), tint)) if t <= 11 => Color::Theme(t as u8, (tint * 1000.0).round().clamp(-1000.0, 1000.0) as i16),
        Some((craft_xlsx::ColorSource::Rgb(v), _)) => Color::Rgb(v & 0xFF_FFFF),
        Some((craft_xlsx::ColorSource::Indexed(i), _)) => palette.get(i as usize).copied().map(Color::Rgb).unwrap_or(Color::Auto),
        _ => Color::Auto,
    };
    Font {
        name: f.name.as_ref().map(|n| n.chars().take(MAX_FONT_NAME_CHARS).collect()).unwrap_or(def.name),
        size: f.size.map(|s| s.clamp(1.0, 409.0) as f32).unwrap_or(def.size),
        bold: f.bold == Some(true),
        italic: f.italic == Some(true),
        strike: f.strike == Some(true),
        outline: f.outline == Some(true),
        shadow: f.shadow == Some(true),
        condense: f.condense == Some(true),
        extend: f.extend == Some(true),
        underline: match f.underline {
            Some(craft_xlsx::Underline::Single) => Underline::Single,
            Some(craft_xlsx::Underline::Double) => Underline::Double,
            Some(craft_xlsx::Underline::SingleAccounting) => Underline::SingleAccounting,
            Some(craft_xlsx::Underline::DoubleAccounting) => Underline::DoubleAccounting,
            _ => Underline::None,
        },
        vert: match f.vert_align {
            Some(craft_xlsx::Script::Superscript) => VertAlign::Superscript,
            Some(craft_xlsx::Script::Subscript) => VertAlign::Subscript,
            _ => VertAlign::Baseline,
        },
        charset: f.charset.and_then(|v| u8::try_from(v).ok()),
        family: f.family.and_then(|v| u8::try_from(v).ok()).filter(|v| *v <= MAX_FONT_FAMILY && *v != DEFAULT_FONT_FAMILY),
        minor: f.scheme == Some(craft_xlsx::FontScheme::Minor),
        theme_face: (f.scheme == Some(craft_xlsx::FontScheme::Major)).then_some(ThemeFace::Major),
        // Text 1 (dk1) is what automatic font colour means in practice.
        color: if color == Color::Theme(1, 0) { Color::Auto } else { color },
    }
}

fn pattern_from(s: &str) -> PatternType {
    match s {
        "solid" => PatternType::Solid,
        "mediumGray" => PatternType::Gray50,
        "darkGray" => PatternType::Gray75,
        "lightGray" => PatternType::Gray25,
        "gray125" => PatternType::Gray125,
        "gray0625" => PatternType::Gray0625,
        "darkHorizontal" => PatternType::DarkHorizontal,
        "darkVertical" => PatternType::DarkVertical,
        "darkDown" => PatternType::DarkDown,
        "darkUp" => PatternType::DarkUp,
        "darkGrid" => PatternType::DarkGrid,
        "darkTrellis" => PatternType::DarkTrellis,
        "lightHorizontal" => PatternType::LightHorizontal,
        "lightVertical" => PatternType::LightVertical,
        "lightDown" => PatternType::LightDown,
        "lightUp" => PatternType::LightUp,
        "lightGrid" => PatternType::LightGrid,
        "lightTrellis" => PatternType::LightTrellis,
        _ => PatternType::None,
    }
}

fn pattern_name(p: PatternType) -> &'static str {
    match p {
        PatternType::None => "none",
        PatternType::Solid => "solid",
        PatternType::Gray50 => "mediumGray",
        PatternType::Gray75 => "darkGray",
        PatternType::Gray25 => "lightGray",
        PatternType::Gray125 => "gray125",
        PatternType::Gray0625 => "gray0625",
        PatternType::DarkHorizontal => "darkHorizontal",
        PatternType::DarkVertical => "darkVertical",
        PatternType::DarkDown => "darkDown",
        PatternType::DarkUp => "darkUp",
        PatternType::DarkGrid => "darkGrid",
        PatternType::DarkTrellis => "darkTrellis",
        PatternType::LightHorizontal => "lightHorizontal",
        PatternType::LightVertical => "lightVertical",
        PatternType::LightDown => "lightDown",
        PatternType::LightUp => "lightUp",
        PatternType::LightGrid => "lightGrid",
        PatternType::LightTrellis => "lightTrellis",
    }
}

/// A `<fill>`. In differential formats a solid fill's colour is the *background* colour and the
/// pattern type may be omitted.
pub fn read_fill(e: &El, palette: &[u32], dxf: bool) -> Fill {
    if let Some(p) = e.child("patternFill") {
        let fg = opt_color(p.child("fgColor"), palette);
        let bg = opt_color(p.child("bgColor"), palette);
        let pt = p.attr("patternType");
        if dxf && (pt.is_none() || pt == Some("solid")) {
            let c = if bg != Color::Auto { bg } else { fg };
            if c == Color::Auto && pt.is_none() {
                return Fill::default();
            }
            return Fill::solid(c);
        }
        let pattern = pattern_from(pt.unwrap_or("none"));
        if pattern == PatternType::None {
            return Fill::default();
        }
        return Fill { pattern, fg, bg };
    }
    if let Some(g) = e.child("gradientFill") {
        // Approximated by the first stop's colour.
        if let Some(c) = g.kids("stop").next().and_then(|s| s.child("color")) {
            return Fill::solid(read_color(c, palette));
        }
    }
    Fill::default()
}

fn border_style(s: &str) -> BorderStyle {
    match s {
        "thin" => BorderStyle::Thin,
        "medium" => BorderStyle::Medium,
        "thick" => BorderStyle::Thick,
        "dashed" => BorderStyle::Dashed,
        "dotted" => BorderStyle::Dotted,
        "double" => BorderStyle::Double,
        "hair" => BorderStyle::Hair,
        "mediumDashed" => BorderStyle::MediumDashed,
        "dashDot" => BorderStyle::DashDot,
        "mediumDashDot" => BorderStyle::MediumDashDot,
        "dashDotDot" => BorderStyle::DashDotDot,
        "mediumDashDotDot" => BorderStyle::MediumDashDotDot,
        "slantDashDot" => BorderStyle::SlantDashDot,
        _ => BorderStyle::None,
    }
}

fn border_style_name(s: BorderStyle) -> &'static str {
    match s {
        BorderStyle::None => "none",
        BorderStyle::Thin => "thin",
        BorderStyle::Medium => "medium",
        BorderStyle::Thick => "thick",
        BorderStyle::Dashed => "dashed",
        BorderStyle::Dotted => "dotted",
        BorderStyle::Double => "double",
        BorderStyle::Hair => "hair",
        BorderStyle::MediumDashed => "mediumDashed",
        BorderStyle::DashDot => "dashDot",
        BorderStyle::MediumDashDot => "mediumDashDot",
        BorderStyle::DashDotDot => "dashDotDot",
        BorderStyle::MediumDashDotDot => "mediumDashDotDot",
        BorderStyle::SlantDashDot => "slantDashDot",
    }
}

fn read_line(e: Option<&El>, palette: &[u32]) -> BorderLine {
    let Some(e) = e else { return BorderLine::default() };
    let style = border_style(e.attr("style").unwrap_or("none"));
    if style == BorderStyle::None {
        return BorderLine::default();
    }
    BorderLine { style, color: opt_color(e.child("color"), palette) }
}

pub fn read_border(e: &El, palette: &[u32]) -> Borders {
    let diag = read_line(e.child("diagonal"), palette);
    Borders {
        left: read_line(e.child("left").or_else(|| e.child("start")), palette),
        right: read_line(e.child("right").or_else(|| e.child("end")), palette),
        top: read_line(e.child("top"), palette),
        bottom: read_line(e.child("bottom"), palette),
        diag_down: if e.flag("diagonalDown", false) { diag } else { BorderLine::default() },
        diag_up: if e.flag("diagonalUp", false) { diag } else { BorderLine::default() },
    }
}

fn read_alignment(a: &El) -> Alignment {
    let mut al = Alignment {
        h: match a.attr("horizontal").unwrap_or("general") {
            "left" => HAlign::Left,
            "center" => HAlign::Center,
            "right" => HAlign::Right,
            "fill" => HAlign::Fill,
            "justify" => HAlign::Justify,
            "centerContinuous" => HAlign::CenterAcross,
            "distributed" => HAlign::Distributed,
            _ => HAlign::General,
        },
        v: match a.attr("vertical").unwrap_or("bottom") {
            "top" => VAlign::Top,
            "center" => VAlign::Center,
            "justify" => VAlign::Justify,
            "distributed" => VAlign::Distributed,
            _ => VAlign::Bottom,
        },
        wrap: a.flag("wrapText", false),
        shrink: a.flag("shrinkToFit", false),
        indent: a.attr_u32("indent").unwrap_or(0).min(250) as u8,
        rotation: 0,
        reading_order: match a.attr_u32("readingOrder") {
            Some(0) => Some(ReadingOrder::Context),
            Some(1) => Some(ReadingOrder::LeftToRight),
            Some(2) => Some(ReadingOrder::RightToLeft),
            _ => None,
        },
        padding: [None; 4],
    };
    if let Some(r) = a.attr_i64("textRotation") {
        al.rotation = match r {
            0..=90 => r as i16,
            91..=180 => -((r - 90) as i16),
            255 => 255,
            _ => 0,
        };
    }
    al
}

fn read_protection(p: &El) -> Protection {
    Protection { locked: p.flag("locked", true), hidden: p.flag("hidden", false) }
}

/// A number format by id. Custom formats are built once and shared (`NumFmt` is an `Arc`), so
/// many cell formats naming one long code don't each copy it.
fn num_fmt_code(id: u32, custom: &HashMap<u32, NumFmt>) -> NumFmt {
    if let Some(c) = custom.get(&id) {
        return c.clone();
    }
    NumFmt::new(builtin_format(id).unwrap_or("General"))
}

fn read_xf(xf: &El, fonts: &[Font], fills: &[Fill], borders: &[Borders], fmts: &HashMap<u32, NumFmt>, checkboxes: &[bool]) -> Style {
    let mut s = Style::default();
    if let Some(f) = xf.attr_u32("fontId").and_then(|i| fonts.get(i as usize)) {
        s.font = f.clone();
    } else if let Some(f) = fonts.first() {
        s.font = f.clone();
    }
    if let Some(f) = xf.attr_u32("fillId").and_then(|i| fills.get(i as usize)) {
        s.fill = *f;
    }
    if let Some(b) = xf.attr_u32("borderId").and_then(|i| borders.get(i as usize)) {
        s.borders = *b;
    }
    let num_fmt_id = xf.attr_u32("numFmtId").unwrap_or(0);
    s.num_fmt = fmts
        .get(&num_fmt_id)
        .cloned()
        .unwrap_or_else(|| NumFmt::new(builtin_format(num_fmt_id).unwrap_or("General")).with_xlsx_builtin_id(num_fmt_id));
    // A checkbox cell control (Insert › Checkbox) is a feature-property-bag complement on the xf.
    if crate::feature_bags::xf_is_checkbox(xf, checkboxes) {
        s.num_fmt = NumFmt::new("checkbox");
    }
    if let Some(a) = xf.child("alignment") {
        s.align = read_alignment(a);
    }
    if let Some(p) = xf.child("protection") {
        s.protection = read_protection(p);
    }
    s
}

/// `checkboxes`: for each `xfComplement` index, whether it is a checkbox (see
/// [`crate::feature_bags::checkbox_complements`]); empty when the file has no feature property bags.
/// `minor_font`: the theme's body font, which fonts with `<scheme val="minor"/>` follow.
pub fn read_styles(root: &El, checkboxes: &[bool], minor_font: &str) -> StylesIn {
    let mut palette: Vec<u32> = INDEXED.to_vec();
    if let Some(ix) = root.path(&["colors", "indexedColors"]) {
        let custom: Vec<u32> = ix
            .kids("rgbColor")
            .map(|c| match read_color(c, &INDEXED) {
                Color::Rgb(v) => v,
                _ => 0,
            })
            .collect();
        if !custom.is_empty() {
            palette = custom;
        }
    }
    let mut fmts = HashMap::new();
    if let Some(n) = root.child("numFmts") {
        for f in n.kids("numFmt") {
            if let (Some(id), Some(code)) = (f.attr_u32("numFmtId"), f.attr("formatCode")) {
                fmts.insert(id, code.to_string());
            }
        }
    }
    // One shared `NumFmt` per custom id a cell format or differential format refers to (`NumFmt`
    // is an `Arc`); declared but unused codes get no second copy.
    let mut used: HashSet<u32> = HashSet::new();
    for list in ["cellXfs", "cellStyleXfs"] {
        if let Some(x) = root.child(list) {
            used.extend(x.kids("xf").map(|xf| xf.attr_u32("numFmtId").unwrap_or(0)));
        }
    }
    if let Some(d) = root.child("dxfs") {
        used.extend(
            d.kids("dxf").filter_map(|x| x.child("numFmt")).filter(|n| n.attr("formatCode").is_none()).filter_map(|n| n.attr_u32("numFmtId")),
        );
    }
    let shared_fmts: HashMap<u32, NumFmt> = fmts.iter().filter(|(id, _)| used.contains(id)).map(|(&id, code)| (id, NumFmt::new(code))).collect();
    // The scheme link only means something on a font in the body face; elsewhere it stays as a new font has it.
    let body_font = |e: &El| {
        let mut f = read_font(e, &palette);
        if f.minor && f.name != minor_font {
            f.theme_face = Some(ThemeFace::Minor);
        }
        f.minor |= f.name != minor_font;
        f
    };
    let fonts: Vec<Font> = root.child("fonts").map(|f| f.kids("font").map(body_font).collect()).unwrap_or_default();
    let fills: Vec<Fill> = root.child("fills").map(|f| f.kids("fill").map(|e| read_fill(e, &palette, false)).collect()).unwrap_or_default();
    let borders: Vec<Borders> = root.child("borders").map(|f| f.kids("border").map(|e| read_border(e, &palette)).collect()).unwrap_or_default();
    let read_style_xf = |xf: &El| {
        let mut s = read_xf(xf, &fonts, &fills, &borders, &shared_fmts, &[]);
        s.applied = applied(xf).map(|said| match said {
            Some(true) => Applied::Yes,
            Some(false) => Applied::No,
            None => Applied::AsNeeded,
        });
        s
    };
    let style_xfs: Vec<Style> = root.child("cellStyleXfs").map(|x| x.kids("xf").map(read_style_xf).collect()).unwrap_or_default();
    let NamedIn { styles: named, info, normal, names } = read_cell_styles(root, &style_xfs);
    let by_name: HashMap<&str, &Style> = named.iter().rev().map(|(name, style)| (name.as_str(), style)).collect();
    let mut xfs: Vec<Style> = Vec::new();
    for xf in root.child("cellXfs").iter().flat_map(|x| x.kids("xf")) {
        let mut s = read_xf(xf, &fonts, &fills, &borders, &shared_fmts, checkboxes);
        s.quote_prefix = xf.flag("quotePrefix", false);
        s.named = names.get(&xf.attr_u32("xfId").unwrap_or(0)).cloned();
        let style = s.named.as_deref().and_then(|name| by_name.get(name)).copied();
        let needs = s.needs_applying(style, &xfs.first().unwrap_or(&s).font);
        for ((to, said), needs) in s.applied.iter_mut().zip(applied(xf)).zip(needs) {
            *to = match said {
                Some(true) if !needs => Applied::Yes,
                Some(false) => Applied::No,
                None if needs => Applied::Unsaid,
                _ => Applied::AsNeeded,
            };
        }
        xfs.push(s);
    }
    // Inline dxf format codes are interned: a code repeated by many dxfs is one allocation.
    let mut inline_fmts = HashMap::new();
    let dxfs: Vec<_> =
        root.child("dxfs").map(|d| d.kids("dxf").map(|x| read_dxf(x, &palette, &shared_fmts, &mut inline_fmts)).collect()).unwrap_or_default();
    StylesIn { xfs, dxfs, palette, named, info, normal, num_fmts: fmts }
}

/// The flags that say which parts a format applies, in the order of [`Style::applied`].
const APPLY: [&str; PARTS] = ["applyNumberFormat", "applyFont", "applyFill", "applyBorder", "applyAlignment", "applyProtection"];

fn applied(xf: &El) -> [Option<bool>; PARTS] {
    APPLY.map(|name| xf.attr(name).map(|_| xf.flag(name, false)))
}

/// The named styles of a file.
#[derive(Default)]
struct NamedIn {
    styles: Vec<(String, Style)>,
    info: CellStyleInfos,
    /// The style of plain cells, which isn't among `styles`.
    normal: Option<NormalStyle>,
    /// The other styles, by the index cell formats refer to them with.
    names: HashMap<u32, Arc<str>>,
}

fn read_cell_styles(root: &El, style_xfs: &[Style]) -> NamedIn {
    let mut read = NamedIn::default();
    let Some(list) = root.child("cellStyles") else { return read };
    let entries: Vec<(&El, &str, u32, &Style)> = list
        .kids("cellStyle")
        .filter_map(|c| c.attr_u32("xfId").and_then(|id| Some((c, c.attr("name")?, id, style_xfs.get(id as usize)?))))
        .collect();
    // Its name is in the language of the program that saved the file.
    let first = entries.iter().position(|(c, ..)| c.attr_u32("builtinId") == Some(0));
    let normal = first.or_else(|| entries.iter().position(|(_, name, ..)| *name == "Normal"));
    let normal_id = normal.and_then(|i| entries.get(i)).map(|(_, _, id, _)| *id);
    for (i, (c, name, id, style)) in entries.into_iter().enumerate() {
        let info = CellStyleInfo {
            builtin: c.attr_u32("builtinId"),
            level: c.attr_u32("iLevel"),
            hidden: c.flag("hidden", false),
            custom: c.flag("customBuiltin", false),
        };
        if normal == Some(i) {
            read.normal = Some(NormalStyle { name: name.to_string(), style: style.clone(), info, before: read.styles.len() });
            continue;
        }
        // Also one that says nothing: a style of the user's own can have a built-in one's name.
        read.info.entry(name.to_string()).or_insert(info);
        if normal_id != Some(id) {
            read.names.entry(id).or_insert_with(|| name.into());
        }
        read.styles.push((name.to_string(), style.clone()));
    }
    read
}

/// One differential format (`dxf`): the style it sets over a cell's own.
fn read_dxf<'a>(x: &'a El, palette: &[u32], fmts: &HashMap<u32, NumFmt>, inline_fmts: &mut HashMap<&'a str, NumFmt>) -> Style {
    let mut s = Style::default();
    if let Some(e) = x.child("font") {
        let shared = craft_xlsx::Font::read(&crate::chart::to_craft_el(e));
        let f = model_font(&shared, palette);
        // Differential fonts rarely name a face; unless stated, keep the default face and size.
        let has_size = shared.size.is_some();
        let has_name = shared.name.is_some();
        let name = if has_name { f.name.clone() } else { s.font.name.clone() };
        let size = if has_size { f.size } else { s.font.size };
        let def = Font::default();
        let st = &mut s.dxf_stated;
        st.bold = shared.bold == Some(false);
        st.italic = shared.italic == Some(false);
        st.strike = shared.strike == Some(false);
        st.outline = shared.outline == Some(false);
        st.shadow = shared.shadow == Some(false);
        st.condense = shared.condense == Some(false);
        st.extend = shared.extend == Some(false);
        st.baseline = shared.vert_align.is_some() && f.vert == VertAlign::Baseline;
        (st.family, st.charset) = (shared.family, shared.charset);
        st.underline = shared.underline == Some(craft_xlsx::Underline::None);
        st.size = has_size && size == def.size;
        st.name = has_name && name == def.name;
        // Text 1 named as such, which for a cell is the automatic colour, stays apart from that.
        let text_1 = shared.color.is_some_and(|c| c.source == craft_xlsx::ColorSource::Theme(1) && c.tint == 0.0);
        let color = if text_1 { Color::Theme(1, 0) } else { f.color };
        st.color = shared.color.is_some() && color == Color::Auto;
        // Keep the model's raw scheme statement, including a spelling it does not interpret.
        st.scheme = e.child_val("scheme").map(str::to_string);
        // A differential font's scheme is in `dxf_stated`.
        s.font = Font { name, size, minor: s.font.minor, color, theme_face: None, ..f };
    }
    if let Some(n) = x.child("numFmt") {
        if let Some(code) = n.attr("formatCode") {
            s.num_fmt = inline_fmts.entry(code).or_insert_with(|| NumFmt::new(code)).clone();
        } else if let Some(id) = n.attr_u32("numFmtId") {
            s.num_fmt = num_fmt_code(id, fmts);
        }
        s.dxf_stated.num_fmt = s.num_fmt.as_str() == "General";
    }
    if let Some(f) = x.child("fill") {
        s.fill = read_fill(f, palette, true);
        name_fill(&mut s, f);
    }
    if let Some(b) = x.child("border") {
        s.borders = read_border(b, palette);
        let empty = |names: [&str; 2]| names.iter().find_map(|n| b.child(n)).is_some_and(|e| read_line(Some(e), palette).is_none());
        s.dxf_stated.no_line = [["left", "start"], ["right", "end"], ["top"; 2], ["bottom"; 2]].map(empty);
        s.dxf_stated.inner = ["vertical", "horizontal"].map(|n| b.child(n).map(|e| read_line(Some(e), palette)));
    }
    if let Some(a) = x.child("alignment") {
        s.align = read_alignment(a);
        s.dxf_stated.alignment = stated_alignment(a).filter(|attrs| alignment_xml(&s.align) != Some(format!("<alignment{attrs}/>")));
    }
    if let Some(p) = x.child("protection") {
        s.protection = read_protection(p);
        s.dxf_stated.protection = s.protection == Protection::default();
    }
    s
}

/// Notes what the fill `f` of the differential format `s` names as none or automatic.
fn name_fill(s: &mut Style, f: &El) {
    let Some(p) = f.child("patternFill") else { return };
    let named = |color: &str| p.child(color).is_some();
    match s.fill.pattern {
        PatternType::None => s.dxf_stated.fill = p.attr("patternType").is_some() || named("bgColor"),
        PatternType::Solid => {}
        _ => {
            s.dxf_stated.pattern_fg = s.fill.fg == Color::Auto && named("fgColor");
            s.dxf_stated.pattern_bg = s.fill.bg == Color::Auto && named("bgColor");
        }
    }
}

/// The attributes of a differential format's alignment, `None` without any.
fn stated_alignment(a: &El) -> Option<String> {
    let names = ["horizontal", "vertical", "textRotation", "wrapText", "indent", "relativeIndent", "justifyLastLine", "shrinkToFit", "readingOrder"];
    let mut attrs = String::new();
    for name in names {
        if let Some(value) = a.attr(name).filter(|v| v.len() <= MAX_ALIGNMENT_VALUE) {
            let _ = write!(attrs, " {name}=\"{}\"", esc_attr(value));
        }
    }
    (!attrs.is_empty()).then_some(attrs)
}

/// An inline Excel 2010 `x14:dxf` differential format, resolving `numFmtId` against `cx.num_fmts`.
pub fn read_x14_dxf(x: &El, palette: &[u32], fmts: &HashMap<u32, String>) -> Style {
    let shared: HashMap<u32, NumFmt> =
        x.child("numFmt").and_then(|n| n.attr_u32("numFmtId")).and_then(|id| fmts.get(&id).map(|c| (id, NumFmt::new(c)))).into_iter().collect();
    let mut inline_fmts = HashMap::new();
    read_dxf(x, palette, &shared, &mut inline_fmts)
}

// ---------------------------------------------------------------- writing

pub fn color_attrs(c: &Color) -> String {
    match *c {
        Color::Auto => "auto=\"1\"".into(),
        Color::Rgb(v) => format!("rgb=\"FF{:06X}\"", v & 0xFFFFFF),
        Color::Theme(i, t) => {
            if t == 0 {
                format!("theme=\"{i}\"")
            } else {
                format!("theme=\"{i}\" tint=\"{}\"", num(t as f64 / 1000.0))
            }
        }
    }
}

/// `minor`: the font follows the theme's body font (`<scheme val="minor"/>`). `dxf`: a
/// differential format's font, which writes only what it states.
fn font_xml(f: &Font, dxf: Option<&DxfStated>, minor: bool) -> String {
    let shared = craft_font(f, dxf, minor);
    let mut font = shared.to_el("font", false);
    // The model preserves an unrecognized differential scheme as opaque text.
    if shared.scheme.is_none()
        && let Some(raw) = dxf.and_then(|stated| stated.scheme.as_ref())
    {
        font.push(craft_xml::El::new("scheme").with_attr("val", raw));
    }
    let mut s = String::new();
    font.write_xml(&mut s);
    s
}

/// The format library's form of a font, as [`font_xml`] and a formatted run in a cell's text
/// write it.
pub fn craft_font(f: &Font, dxf: Option<&DxfStated>, minor: bool) -> craft_xlsx::Font {
    let stated = dxf.cloned().unwrap_or_default();
    let flag = |on: bool, off: bool| if on { Some(true) } else { off.then_some(false) };
    let def = Font::default();
    let color = match f.color {
        Color::Auto if dxf.is_some() => stated.color.then_some(craft_xlsx::Color { source: craft_xlsx::ColorSource::Auto, tint: 0.0 }),
        Color::Auto => Some(craft_xlsx::Color { source: craft_xlsx::ColorSource::Theme(1), tint: 0.0 }),
        Color::Rgb(v) => Some(craft_xlsx::Color { source: craft_xlsx::ColorSource::Rgb(0xFF00_0000 | v), tint: 0.0 }),
        Color::Theme(i, tint) => Some(craft_xlsx::Color { source: craft_xlsx::ColorSource::Theme(u32::from(i)), tint: f64::from(tint) / 1000.0 }),
    };
    let scheme = if dxf.is_none() {
        match f.theme_face {
            Some(ThemeFace::Major) => Some(craft_xlsx::FontScheme::Major),
            Some(ThemeFace::Minor) => Some(craft_xlsx::FontScheme::Minor),
            None => minor.then_some(craft_xlsx::FontScheme::Minor),
        }
    } else {
        match stated.scheme.as_deref() {
            Some("major") => Some(craft_xlsx::FontScheme::Major),
            Some("minor") => Some(craft_xlsx::FontScheme::Minor),
            Some("none") => Some(craft_xlsx::FontScheme::None),
            _ => None,
        }
    };
    craft_xlsx::Font {
        bold: flag(f.bold, stated.bold),
        italic: flag(f.italic, stated.italic),
        strike: flag(f.strike, stated.strike),
        outline: flag(f.outline, stated.outline),
        shadow: flag(f.shadow, stated.shadow),
        condense: flag(f.condense, stated.condense),
        extend: flag(f.extend, stated.extend),
        underline: (f.underline != Underline::None || stated.underline).then_some(match f.underline {
            Underline::None => craft_xlsx::Underline::None,
            Underline::Single => craft_xlsx::Underline::Single,
            Underline::Double => craft_xlsx::Underline::Double,
            Underline::SingleAccounting => craft_xlsx::Underline::SingleAccounting,
            Underline::DoubleAccounting => craft_xlsx::Underline::DoubleAccounting,
        }),
        vert_align: match f.vert {
            VertAlign::Baseline => stated.baseline.then_some(craft_xlsx::Script::Baseline),
            VertAlign::Superscript => Some(craft_xlsx::Script::Superscript),
            VertAlign::Subscript => Some(craft_xlsx::Script::Subscript),
        },
        size: (dxf.is_none() || stated.size || f.size != def.size).then_some(f64::from(f.size)),
        color,
        name: (dxf.is_none() || stated.name || f.name != def.name).then(|| f.name.clone()),
        family: if dxf.is_none() {
            Some(u32::from(f.family.filter(|v| *v <= MAX_FONT_FAMILY).unwrap_or(DEFAULT_FONT_FAMILY)))
        } else {
            stated.family
        },
        charset: if dxf.is_none() { f.charset.map(u32::from) } else { stated.charset },
        scheme,
    }
}

/// The fill of a differential format, with the colours it names.
fn dxf_fill_xml(d: &Style) -> String {
    let (f, stated) = (&d.fill, &d.dxf_stated);
    let solid = f.pattern == PatternType::Solid;
    let colors = [("fgColor", f.fg, stated.pattern_fg), ("bgColor", if solid { f.fg } else { f.bg }, stated.pattern_bg)];
    let mut pattern = craft_xml::El::new("patternFill").with_attr("patternType", pattern_name(f.pattern));
    if f.pattern != PatternType::None {
        for (name, color, _) in colors.into_iter().filter(|(_, color, named)| solid || *named || *color != Color::Auto) {
            pattern.push(craft_color(name, &color));
        }
    }
    craft_xml::El::new("fill").with_child(pattern).to_xml()
}

/// The lines a differential format names, `""` without any.
fn dxf_border_xml(d: &Style) -> String {
    let b = &d.borders;
    let mut border = craft_xml::El::new("border");
    for (name, line) in [("diagonalUp", b.diag_up), ("diagonalDown", b.diag_down)] {
        if !line.is_none() {
            border.set_attr(name, "1");
        }
    }
    let diagonal = if b.diag_down.is_none() { b.diag_up } else { b.diag_down };
    let sides =
        ["left", "right", "top", "bottom"].into_iter().zip(b.sides()).zip(d.names_sides()).map(|((name, line), named)| (name, named.then_some(line)));
    let [vertical, horizontal] = d.dxf_stated.inner;
    let more = [("diagonal", Some(diagonal).filter(|l| !l.is_none())), ("vertical", vertical), ("horizontal", horizontal)];
    for (name, line) in sides.chain(more).filter_map(|(name, line)| Some((name, line?))) {
        let mut side = craft_xml::El::new(name);
        if !line.is_none() {
            side.set_attr("style", border_style_name(line.style));
            side.push(craft_color("color", &line.color));
        }
        border.push(side);
    }
    if border.children.is_empty() { String::new() } else { border.to_xml() }
}

fn craft_color(name: &str, color: &Color) -> craft_xml::El {
    let e = craft_xml::El::new(name);
    match *color {
        Color::Auto => e.with_attr("auto", "1"),
        Color::Rgb(v) => e.with_attr("rgb", format!("FF{:06X}", v & 0xFF_FFFF)),
        Color::Theme(i, 0) => e.with_attr("theme", i.to_string()),
        Color::Theme(i, t) => e.with_attr("theme", i.to_string()).with_attr("tint", num(f64::from(t) / 1000.0)),
    }
}

fn fill_xml(f: &Fill) -> String {
    if f.pattern == PatternType::None {
        return "<fill><patternFill patternType=\"none\"/></fill>".into();
    }
    let mut s = format!("<fill><patternFill patternType=\"{}\">", pattern_name(f.pattern));
    if f.fg != Color::Auto {
        let _ = write!(s, "<fgColor {}/>", color_attrs(&f.fg));
    } else if f.pattern != PatternType::Gray125 {
        s.push_str("<fgColor indexed=\"64\"/>");
    }
    if f.bg != Color::Auto {
        let _ = write!(s, "<bgColor {}/>", color_attrs(&f.bg));
    } else {
        s.push_str("<bgColor indexed=\"64\"/>");
    }
    s.push_str("</patternFill></fill>");
    s
}

fn line_xml(tag: &str, l: &BorderLine) -> String {
    if l.is_none() {
        return format!("<{tag}/>");
    }
    let color = if l.color == Color::Auto { "<color indexed=\"64\"/>".to_string() } else { format!("<color {}/>", color_attrs(&l.color)) };
    format!("<{tag} style=\"{}\">{color}</{tag}>", border_style_name(l.style))
}

fn border_xml(b: &Borders) -> String {
    let mut s = String::from("<border");
    if !b.diag_up.is_none() {
        s.push_str(" diagonalUp=\"1\"");
    }
    if !b.diag_down.is_none() {
        s.push_str(" diagonalDown=\"1\"");
    }
    s.push('>');
    s.push_str(&line_xml("left", &b.left));
    s.push_str(&line_xml("right", &b.right));
    s.push_str(&line_xml("top", &b.top));
    s.push_str(&line_xml("bottom", &b.bottom));
    let diag = if !b.diag_down.is_none() { b.diag_down } else { b.diag_up };
    s.push_str(&line_xml("diagonal", &diag));
    s.push_str("</border>");
    s
}

fn alignment_xml(a: &Alignment) -> Option<String> {
    // SpreadsheetML has no cell padding: it is not written, and a style that differs from the
    // default only by padding writes no `<alignment>`.
    if (Alignment { padding: [None; 4], ..*a }) == Alignment::default() {
        return None;
    }
    let mut s = String::from("<alignment");
    let h = match a.h {
        HAlign::General => None,
        HAlign::Left => Some("left"),
        HAlign::Center => Some("center"),
        HAlign::Right => Some("right"),
        HAlign::Fill => Some("fill"),
        HAlign::Justify => Some("justify"),
        HAlign::CenterAcross => Some("centerContinuous"),
        HAlign::Distributed => Some("distributed"),
    };
    if let Some(h) = h {
        let _ = write!(s, " horizontal=\"{h}\"");
    }
    let v = match a.v {
        VAlign::Bottom => None,
        VAlign::Top => Some("top"),
        VAlign::Center => Some("center"),
        VAlign::Justify => Some("justify"),
        VAlign::Distributed => Some("distributed"),
    };
    if let Some(v) = v {
        let _ = write!(s, " vertical=\"{v}\"");
    }
    let rot = match a.rotation {
        255 => 255,
        r if (0..=90).contains(&r) => r,
        r if (-90..0).contains(&r) => 90 - r,
        _ => 0,
    };
    if rot != 0 {
        let _ = write!(s, " textRotation=\"{rot}\"");
    }
    if a.wrap {
        s.push_str(" wrapText=\"1\"");
    }
    if a.indent > 0 {
        let _ = write!(s, " indent=\"{}\"", a.indent);
    }
    if a.shrink {
        s.push_str(" shrinkToFit=\"1\"");
    }
    match a.reading_order {
        None => {}
        Some(ReadingOrder::Context) => s.push_str(" readingOrder=\"0\""),
        Some(ReadingOrder::LeftToRight) => s.push_str(" readingOrder=\"1\""),
        Some(ReadingOrder::RightToLeft) => s.push_str(" readingOrder=\"2\""),
    }
    s.push_str("/>");
    Some(s)
}

fn protection_xml(p: &Protection) -> Option<String> {
    if *p == Protection::default() {
        return None;
    }
    Some(format!("<protection locked=\"{}\" hidden=\"{}\"/>", p.locked as u8, p.hidden as u8))
}

/// Interns `items` into a deduplicated list, returning the index.
fn intern<T: Clone + Eq + std::hash::Hash>(list: &mut Vec<T>, map: &mut HashMap<T, u32>, item: &T) -> u32 {
    if let Some(&i) = map.get(item) {
        return i;
    }
    let i = list.len() as u32;
    list.push(item.clone());
    map.insert(item.clone(), i);
    i
}

/// Number format ids assigned while writing. Worksheets that carry inline differential formats
/// (`x14:dxf`) assign ids first, through [`crate::write::Out`]; `styles.xml` lists them all.
#[derive(Default)]
pub struct NumFmts {
    custom: Vec<(u32, String)>,
    map: HashMap<String, u32>,
}

impl NumFmts {
    fn xf_id(&mut self, format: &NumFmt) -> u32 {
        format.xlsx_builtin_id().unwrap_or_else(|| self.id(format.as_str()))
    }

    pub fn id(&mut self, code: &str) -> u32 {
        if let Some(id) = builtin_id(code) {
            return id;
        }
        if let Some(&id) = self.map.get(code) {
            return id;
        }
        let id = 164 + self.custom.len() as u32;
        self.custom.push((id, code.to_string()));
        self.map.insert(code.to_string(), id);
        id
    }
}

/// `styles.xml` for the workbook: one cell format per model style, in `StyleId` order (so a
/// cell's `s` attribute is its style id), plus the given differential formats.
/// `extra_fmts` are number formats used outside cell styles (PivotTable value fields); `nf`
/// holds the ids worksheets already assigned. The returned map gives the id of every custom
/// format written.
pub fn write_styles(wb: &Workbook, dxfs: &[Style], extra_fmts: &[String], mut nf: NumFmts) -> (String, HashMap<String, u32>) {
    let mut fonts: Vec<Font> = vec![];
    let mut font_map = HashMap::new();
    let mut fills: Vec<Fill> = vec![Fill::default(), Fill { pattern: PatternType::Gray125, fg: Color::Auto, bg: Color::Auto }];
    let mut fill_map: HashMap<Fill, u32> = fills.iter().enumerate().map(|(i, f)| (*f, i as u32)).collect();
    let mut borders: Vec<Borders> = vec![Borders::default()];
    let mut border_map: HashMap<Borders, u32> = HashMap::from([(Borders::default(), 0)]);
    // The default style's font is font 0.
    intern(&mut fonts, &mut font_map, &wb.styles.get(turaexcel_model::StyleId::DEFAULT).font);

    let normal_font = &wb.styles.get(turaexcel_model::StyleId::DEFAULT).font;
    // Named cell styles, each with a format of its own; the one of plain cells comes first there.
    let (normal, before) = match &wb.normal_style {
        Some(normal) => (normal.clone(), normal.before),
        None => (
            NormalStyle {
                name: "Normal".into(),
                style: Style { font: normal_font.clone(), ..Style::default() },
                info: CellStyleInfo { builtin: Some(0), ..Default::default() },
                before: 0,
            },
            0,
        ),
    };
    let mut named: Vec<(&str, &Style, CellStyleInfo)> = wb
        .cell_styles
        .iter()
        .filter(|(name, _)| !name.is_empty() && *name != normal.name)
        .map(|(name, style)| (name.as_str(), style, cell_style_info(wb, name)))
        .collect();
    let before = before.min(named.len());
    named.insert(before, (&normal.name, &normal.style, normal.info));
    // The index of each style's format, by its place in the list.
    let xf_index = |place: usize| match place.cmp(&before) {
        std::cmp::Ordering::Less => place + 1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => place,
    };
    let by_name: HashMap<&str, (usize, &Style)> =
        named.iter().enumerate().rev().map(|(place, (name, style, _))| (*name, (xf_index(place), *style))).collect();

    let mut parts_of = |st: &Style| XfParts {
        font: intern(&mut fonts, &mut font_map, &st.font),
        fill: intern(&mut fills, &mut fill_map, &st.fill),
        border: intern(&mut borders, &mut border_map, &st.borders),
        // A checkbox is General plus the feature-property-bag complement (see `feature_bags`).
        number: if st.num_fmt.as_str() == "checkbox" { 0 } else { nf.xf_id(&st.num_fmt) },
    };
    let mut xfs = String::new();
    let mut count = 0;
    for (_, st) in wb.styles.iter() {
        let style = st.named.as_deref().and_then(|name| by_name.get(name)).copied();
        let needs = st.needs_applying(style.map(|(_, style)| style), normal_font);
        let mut flags = String::new();
        for ((name, said), needs) in APPLY.iter().zip(st.applied).zip(needs) {
            match said {
                Applied::AsNeeded if !needs => {}
                Applied::AsNeeded | Applied::Yes => flags.push_str(&format!(" {name}=\"1\"")),
                Applied::No => flags.push_str(&format!(" {name}=\"0\"")),
                Applied::Unsaid => {}
            }
        }
        let refers = format!(" xfId=\"{}\"{}", style.map_or(0, |(index, _)| index), if st.quote_prefix { " quotePrefix=\"1\"" } else { "" });
        xfs.push_str(&xf_xml(st, &parts_of(st), &format!("{refers}{flags}")));
        count += 1;
    }

    let mut style_xfs = vec![String::new(); named.len()];
    let mut cell_styles = String::new();
    for (place, (name, st, info)) in named.iter().enumerate() {
        let mut flags = String::new();
        for (flag, said) in APPLY.iter().zip(st.applied) {
            match said {
                Applied::Yes => flags.push_str(&format!(" {flag}=\"1\"")),
                Applied::No => flags.push_str(&format!(" {flag}=\"0\"")),
                Applied::AsNeeded | Applied::Unsaid => {}
            }
        }
        let index = xf_index(place);
        if let Some(xf) = style_xfs.get_mut(index) {
            *xf = xf_xml(st, &parts_of(st), &flags);
        }
        let _ = write!(cell_styles, "<cellStyle name=\"{}\" xfId=\"{index}\"", esc_attr(name));
        for (attr, value) in
            [("builtinId", info.builtin), ("iLevel", info.level), ("hidden", info.hidden.then_some(1)), ("customBuiltin", info.custom.then_some(1))]
        {
            if let Some(value) = value {
                let _ = write!(cell_styles, " {attr}=\"{value}\"");
            }
        }
        cell_styles.push_str("/>");
    }
    let (named, style_xfs) = (named.len(), style_xfs.concat());

    let mut dx = String::new();
    for d in dxfs {
        dx.push_str(&dxf_xml("dxf", d, &mut nf));
    }
    for f in extra_fmts {
        nf.id(f);
    }
    let table_styles = wb.preserved_table_styles.as_deref();
    if let Some(styles) = table_styles {
        crate::table_styles::write_dxfs(styles, &mut dx, &mut nf);
    }

    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
    );
    if !nf.custom.is_empty() {
        let _ = write!(s, "<numFmts count=\"{}\">", nf.custom.len());
        for (id, code) in &nf.custom {
            let _ = write!(s, "<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>", esc_attr(code));
        }
        s.push_str("</numFmts>");
    }
    let _ = write!(s, "<fonts count=\"{}\">", fonts.len());
    for (i, f) in fonts.iter().enumerate() {
        // A Normal font in the theme's body face follows the theme, as Excel writes it (#805); so
        // does every other body-face font that kept the scheme link (#2517).
        s.push_str(&font_xml(f, None, (i == 0 || f.minor) && f.name == wb.theme.minor_font));
    }
    let _ = write!(s, "</fonts><fills count=\"{}\">", fills.len());
    for f in &fills {
        s.push_str(&fill_xml(f));
    }
    let _ = write!(s, "</fills><borders count=\"{}\">", borders.len());
    for b in &borders {
        s.push_str(&border_xml(b));
    }
    let _ = write!(s, "</borders><cellStyleXfs count=\"{named}\">{style_xfs}</cellStyleXfs>");
    let _ = write!(s, "<cellXfs count=\"{count}\">{xfs}</cellXfs>");
    let _ = write!(s, "<cellStyles count=\"{named}\">{cell_styles}</cellStyles>");
    let dxf_count = dxfs.len() + table_styles.map_or(0, |styles| styles.dxfs.len());
    let _ = write!(s, "<dxfs count=\"{dxf_count}\"");
    if let Some(styles) = table_styles {
        for (prefix, uri) in &styles.dxf_namespaces {
            if craft_xml::is_name(prefix) && !prefix.contains(':') {
                let _ = write!(s, " xmlns:{prefix}=\"{}\"", esc_attr(uri));
            }
        }
    }
    let _ = write!(s, ">{dx}</dxfs>");
    if let Some(styles) = table_styles {
        crate::table_styles::write(styles, dxfs.len(), &mut s);
    } else {
        s.push_str("<tableStyles count=\"0\" defaultTableStyle=\"TableStyleMedium2\" defaultPivotStyle=\"PivotStyleLight16\"/>");
    }
    s.push_str("</styleSheet>");
    (s, nf.map)
}

/// Where a format's parts are in the lists of the styles part.
struct XfParts {
    number: u32,
    font: u32,
    fill: u32,
    border: u32,
}

/// The `<xf>` of a format, with the attributes `more`.
fn xf_xml(st: &Style, at: &XfParts, more: &str) -> String {
    let checkbox = st.num_fmt.as_str() == "checkbox";
    let XfParts { number, font, fill, border } = at;
    let mut xf = format!("<xf numFmtId=\"{number}\" fontId=\"{font}\" fillId=\"{fill}\" borderId=\"{border}\"{more}");
    let (al, pr) = (alignment_xml(&st.align), protection_xml(&st.protection));
    if al.is_none() && pr.is_none() && !checkbox {
        xf.push_str("/>");
        return xf;
    }
    xf.push('>');
    xf.push_str(&al.unwrap_or_default());
    xf.push_str(&pr.unwrap_or_default());
    if checkbox {
        xf.push_str(&crate::feature_bags::checkbox_xf_ext());
    }
    xf.push_str("</xf>");
    xf
}

/// What the file says about a named style. One without a record that has the name of a built-in
/// style, such as from an older TuraExcel file, is that one, changed.
fn cell_style_info(wb: &Workbook, name: &str) -> CellStyleInfo {
    wb.cell_style_info.get(name).copied().unwrap_or_else(|| {
        let builtin = turaexcel_model::named_styles::builtin_style_id(name);
        CellStyleInfo { builtin, custom: builtin.is_some(), ..Default::default() }
    })
}

/// A differential format element named `tag` (`dxf`, or `x14:dxf` inline in a worksheet rule).
pub fn dxf_xml(tag: &str, d: &Style, nf: &mut NumFmts) -> String {
    let mut dx = format!("<{tag}>");
    let def = Style::default();
    let font = font_xml(&d.font, Some(&d.dxf_stated), false);
    if font != "<font/>" {
        dx.push_str(&font);
    }
    if d.names_num_fmt() {
        let id = nf.id(d.num_fmt.as_str());
        let _ = write!(dx, "<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>", esc_attr(d.num_fmt.as_str()));
    }
    if d.names_fill() {
        dx.push_str(&dxf_fill_xml(d));
    }
    match &d.dxf_stated.alignment {
        Some(attrs) => dx.push_str(&format!("<alignment{attrs}/>")),
        None => dx.push_str(&alignment_xml(&d.align).unwrap_or_default()),
    }
    dx.push_str(&dxf_border_xml(d));
    if d.dxf_stated.protection || d.protection != def.protection {
        let _ = write!(dx, "<protection locked=\"{}\" hidden=\"{}\"/>", d.protection.locked as u8, d.protection.hidden as u8);
    }
    let _ = write!(dx, "</{tag}>");
    dx
}

/// Index of a differential format, adding it when new.
pub fn dxf_id(dxfs: &mut Vec<Style>, s: &Style) -> u32 {
    if let Some(i) = dxfs.iter().position(|d| d == s) {
        return i as u32;
    }
    dxfs.push(s.clone());
    (dxfs.len() - 1) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_or_invalid_reading_order_is_unspecified() {
        for attribute in ["", " readingOrder=\"3\"", " readingOrder=\"-1\"", " readingOrder=\"rtl\"", " readingOrder=\"4294967296\""] {
            let xml = format!("<alignment{attribute}/>");
            let align = read_alignment(&crate::xml::parse(xml.as_bytes()).unwrap());
            assert_eq!(align, Alignment::default(), "{attribute}");
            assert_eq!(alignment_xml(&align), None);
        }
    }

    #[test]
    fn reading_order_survives_cell_named_and_differential_style_roundtrips() {
        for order in [0, 1, 2] {
            let xml = format!(
                r#"<styleSheet><cellXfs><xf/><xf><alignment readingOrder="{order}"/></xf></cellXfs>
                <cellStyleXfs><xf><alignment readingOrder="{order}"/></xf></cellStyleXfs>
                <cellStyles><cellStyle name="Directional" xfId="0"/></cellStyles>
                <dxfs><dxf><alignment readingOrder="{order}"/></dxf></dxfs></styleSheet>"#
            );
            let styles = read_styles(&crate::xml::parse(xml.as_bytes()).unwrap(), &[], "Calibri");
            let mut wb = Workbook::new();
            wb.styles.intern(styles.xfs[1].clone());
            wb.cell_styles = styles.named.clone();
            let (xml, _) = write_styles(&wb, &styles.dxfs, &[], NumFmts::default());
            let root = crate::xml::parse(xml.as_bytes()).unwrap();
            for section in ["dxfs", "cellXfs", "cellStyleXfs"] {
                let orders: Vec<_> = root
                    .child(section)
                    .unwrap()
                    .children
                    .iter()
                    .filter_map(|style| style.child("alignment").and_then(|a| a.attr_u32("readingOrder")))
                    .collect();
                assert_eq!(orders, [order], "{section}");
            }
            let reopened = read_styles(&root, &[], "Calibri");
            assert_eq!(reopened.xfs[1].align, styles.xfs[1].align);
            assert_eq!(reopened.named, styles.named);
            assert_eq!(reopened.dxfs, styles.dxfs);
        }
    }
}
