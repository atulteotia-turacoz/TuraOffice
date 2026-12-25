//! Arabic and Devanagari shaping and subset Type3 fonts. Outlines use the same variation coordinates as the
//! shaper; ActualText preserves the logical source independently of visual glyph order.
use std::{borrow::Cow, collections::BTreeMap, fmt::Write as _, sync::OnceLock};

use harfrust::{Direction, ShaperData, ShaperInstance, UnicodeBuffer};
use skrifa::{
    FontRef, MetadataProvider,
    instance::Size,
    outline::{DrawSettings, OutlinePen},
};
use unicode_bidi::BidiInfo;

use crate::{
    CID_FONT, DRAWN_FONT, EXT_FONT, Error, FONT_COUNT, Font, Run, TextDirection, drawn, n, pdf_ext_string, pdf_string, pdf_utf16_string, run_kind,
};

include!(concat!(env!("OUT_DIR"), "/script_fonts.rs"));

const MAX_TEXT_BYTES: usize = 128 * 1024;
const MAX_OUTLINE_BYTES: usize = 256 * 1024;
const MAX_SUBSET_BYTES: usize = 64 * 1024 * 1024;
const MAX_SUBSET_GLYPHS: usize = 16_384;
const SYNTHETIC_BOLD_STROKE: f32 = 30.0;

/// A script that is shaped and drawn from a face of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Script {
    Arabic,
    Devanagari,
}

impl Script {
    const ALL: [Script; 2] = [Script::Arabic, Script::Devanagari];

    /// The script a character needs; digits, punctuation and Latin belong to no script here.
    fn of(ch: char) -> Option<Script> {
        if is_arabic(ch) {
            return Some(Script::Arabic);
        }
        matches!(ch as u32, 0x0900..=0x097f | 0x1cd0..=0x1cff | 0xa8e0..=0xa8ff | 0x11b00..=0x11b5f).then_some(Script::Devanagari)
    }

    fn name(self) -> &'static str {
        match self {
            Script::Arabic => "Arabic",
            Script::Devanagari => "Devanagari",
        }
    }

    /// Characters a face must have to be used for the script.
    fn sample(self) -> &'static str {
        match self {
            Script::Arabic => "العربية١٢٣",
            Script::Devanagari => "परिणामक्ष१२३",
        }
    }
}

/// How `text` set in `font` is drawn. Symbol keeps its own one-run encoding, and a script without
/// an installed or bundled face falls back to the standard fonts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shaping {
    Plain,
    Shaped,
    NoFont,
}

pub(crate) fn shaping(font: Font, text: &str) -> Shaping {
    if font == Font::Symbol || !needed(text) {
        return Shaping::Plain;
    }
    let has_face = |script| !matches!(face(script, bold(font)), Ok(None));
    if scripts(text).any(has_face) { Shaping::Shaped } else { Shaping::NoFont }
}

/// The scripts `text` has characters of.
fn scripts(text: &str) -> impl Iterator<Item = Script> {
    Script::ALL.into_iter().filter(|script| text.chars().any(|ch| Script::of(ch) == Some(*script)))
}

/// Whether `text` holds Arabic that no face was found for.
pub(crate) fn lacks_arabic_face(font: Font, text: &str) -> bool {
    font != Font::Symbol && text.chars().any(is_arabic) && matches!(face(Script::Arabic, bold(font)), Ok(None))
}

pub(crate) fn shaped(font: Font, text: &str) -> bool {
    shaping(font, text) == Shaping::Shaped
}

pub(crate) fn needed(text: &str) -> bool {
    text.chars().any(|ch| Script::of(ch).is_some())
}

pub(crate) fn is_arabic(ch: char) -> bool {
    matches!(ch as u32, 0x0600..=0x06ff | 0x0750..=0x077f | 0x0870..=0x089f | 0x08a0..=0x08ff | 0xfb50..=0xfdff | 0xfe70..=0xfefc | 0x10e60..=0x10e7f | 0x1ee00..=0x1eeff)
}

pub(crate) fn bold(font: Font) -> bool {
    matches!(
        font,
        Font::HelveticaBold | Font::HelveticaBoldOblique | Font::TimesBold | Font::TimesBoldItalic | Font::CourierBold | Font::CourierBoldOblique
    )
}

pub(crate) fn italic(font: Font) -> bool {
    matches!(
        font,
        Font::HelveticaOblique
            | Font::HelveticaBoldOblique
            | Font::TimesItalic
            | Font::TimesBoldItalic
            | Font::CourierOblique
            | Font::CourierBoldOblique
    )
}

struct Face {
    script: Script,
    bytes: Cow<'static, [u8]>,
    data: ShaperData,
    instance: ShaperInstance,
    synthetic_bold: bool,
}

impl Face {
    fn new(bytes: Cow<'static, [u8]>, bold: bool) -> Result<Self, Error> {
        Self::open(Script::Arabic, bytes, bold)
    }

    /// The first face of a font file or collection, for `script`.
    fn open(script: Script, bytes: Cow<'static, [u8]>, bold: bool) -> Result<Self, Error> {
        let font = FontRef::from_index(&bytes, 0).map_err(|e| Error(format!("Invalid {} PDF font: {e}", script.name())))?;
        if !script.sample().chars().all(|ch| font.charmap().map(ch).is_some()) {
            return Err(Error(format!("The PDF font lacks {} glyphs", script.name())));
        }
        let data = ShaperData::new(&font);
        let instance = ShaperInstance::from_variations(&font, [("wght", if bold { 700.0 } else { 400.0 })]);
        Ok(Self { script, bytes, data, instance, synthetic_bold: false })
    }

    fn font(&self) -> Result<FontRef<'_>, Error> {
        FontRef::from_index(&self.bytes, 0).map_err(|e| Error(format!("Invalid {} PDF font: {e}", self.script.name())))
    }
}

#[cfg(test)]
pub(crate) fn bold_face_is_synthetic() -> bool {
    face(Script::Arabic, true).is_ok_and(|face| face.is_some_and(|face| face.synthetic_bold))
}

/// The face of a script for a weight, or `None` when none is bundled or installed. The search runs
/// once per script and weight, so measuring text never rescans the font directories.
fn face(script: Script, is_bold: bool) -> Result<Option<&'static Face>, Error> {
    type Found = OnceLock<Result<Option<Face>, Error>>;
    static ARABIC: [Found; 2] = [OnceLock::new(), OnceLock::new()];
    static DEVANAGARI: [Found; 2] = [OnceLock::new(), OnceLock::new()];
    let [regular, bold] = match script {
        Script::Arabic => &ARABIC,
        Script::Devanagari => &DEVANAGARI,
    };
    let cache = if is_bold { bold } else { regular };
    let find = || match script {
        Script::Arabic => find_face(ARABIC_FONTS, &system_font_dirs(), is_bold),
        Script::Devanagari => Ok(find_devanagari(DEVANAGARI_FONTS, &system_font_dirs(), is_bold)),
    };
    cache.get_or_init(find).as_ref().map(Option::as_ref).map_err(Error::clone)
}

fn loaded_face(script: Script, font: Font) -> Result<&'static Face, Error> {
    face(script, bold(font))?.ok_or_else(|| Error(format!("{0} PDF export needs a font with {0} letters", script.name())))
}

fn bundled_match(fonts: &[(&str, &'static [u8])], is_bold: bool) -> Option<&'static [u8]> {
    fonts
        .iter()
        .find(|(name, bytes)| if is_bold { name.ends_with(":Bold") || has_weight_axis(bytes) } else { !name.ends_with(":Bold") })
        .map(|&(_, bytes)| bytes)
}

#[cfg(not(target_arch = "wasm32"))]
fn system_font_dirs() -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    let mut dirs: Vec<PathBuf> = [
        "/usr/share/fonts/noto",
        "/usr/share/fonts/google-noto-vf",
        "/usr/share/fonts/truetype/noto",
        "/usr/share/fonts/TTF",
        "/usr/local/share/fonts",
        "/usr/local/share/fonts/noto",
        "/usr/local/share/fonts/TTF",
        "/usr/share/fonts/google-noto",
        "/usr/share/fonts/lohit-devanagari-fonts",
        "/usr/share/fonts/truetype",
        "/Library/Fonts",
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
    ]
    .into_iter()
    .map(Into::into)
    .collect();
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        dirs.extend([home.join(".local/share/fonts"), home.join(".fonts"), home.join("Library/Fonts")]);
    }
    if let Some(root) = std::env::var_os("WINDIR") {
        dirs.push(PathBuf::from(root).join("Fonts"));
    }
    if let Some(root) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(root).join("Microsoft/Windows/Fonts"));
    }
    dirs
}

#[cfg(target_arch = "wasm32")]
fn system_font_dirs() -> Vec<std::path::PathBuf> {
    Vec::new()
}

fn find_face(bundled: &[(&str, &'static [u8])], dirs: &[std::path::PathBuf], is_bold: bool) -> Result<Option<Face>, Error> {
    use std::io::Read as _;
    if let Some(bytes) = bundled_match(bundled, is_bold) {
        return Face::new(Cow::Borrowed(bytes), is_bold).map(Some);
    }
    let filename = if is_bold { "NotoSansArabic-Bold.ttf" } else { "NotoSansArabic-Regular.ttf" };
    for dir in dirs {
        for name in ["NotoSansArabic.ttf", "NotoSansArabic[wght].ttf", filename] {
            let path = dir.join(name);
            let file = match std::fs::File::open(&path) {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(Error(format!("Cannot read Arabic PDF font {}: {e}", path.display()))),
            };
            let mut bytes = Vec::new();
            file.take((64 << 20) + 1).read_to_end(&mut bytes).map_err(|e| Error(format!("Cannot read Arabic PDF font: {e}")))?;
            if bytes.len() > 64 << 20 {
                return Err(Error("Arabic PDF font exceeds 64 MiB".into()));
            }
            if is_bold && name != filename && !has_weight_axis(&bytes) {
                continue;
            }
            return Face::new(Cow::Owned(bytes), is_bold).map(Some);
        }
    }
    if let Some((name, bytes)) = bundled_fallback(bundled, is_bold) {
        let mut face = Face::new(Cow::Borrowed(bytes), is_bold)?;
        face.synthetic_bold = needs_synthetic_bold(name, bytes, is_bold);
        return Ok(Some(face));
    }
    Ok(None)
}

/// Installed fonts with Devanagari letters, best first: Noto, Windows' Nirmala UI and its older
/// Mangal, macOS's Kohinoor and Sangam MN, and Lohit.
const DEVANAGARI_FILES: [&str; 12] = [
    "NotoSansDevanagari.ttf",
    "NotoSansDevanagari[wght].ttf",
    "NotoSansDevanagari[wdth,wght].ttf",
    "NotoSansDevanagari-Regular.ttf",
    "Nirmala.ttc",
    "Nirmala.ttf",
    "mangal.ttf",
    "Kohinoor.ttc",
    "DevanagariSangamMN.ttc",
    "Devanagari Sangam MN.ttc",
    "lohit-devanagari/Lohit-Devanagari.ttf",
    "Lohit-Devanagari.ttf",
];

/// The bundled Devanagari face, else an installed one. A file that can't be read, isn't a usable
/// font or may not be embedded is passed over: the text is then reported, not the export failed.
fn find_devanagari(bundled: &[(&str, &'static [u8])], dirs: &[std::path::PathBuf], is_bold: bool) -> Option<Face> {
    use std::io::Read as _;
    let usable = |bytes: Cow<'static, [u8]>| {
        let weighted = has_weight_axis(&bytes);
        let mut face = Face::open(Script::Devanagari, bytes, is_bold).ok()?;
        face.synthetic_bold = is_bold && !weighted;
        Some(face)
    };
    if let Some(face) = bundled.iter().find_map(|(_, bytes)| usable(Cow::Borrowed(bytes))) {
        return Some(face);
    }
    DEVANAGARI_FILES.iter().flat_map(|name| dirs.iter().map(move |dir| dir.join(name))).find_map(|path| {
        let mut bytes = Vec::new();
        std::fs::File::open(path).ok()?.take((64 << 20) + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() <= 64 << 20 && may_embed(&bytes) { usable(Cow::Owned(bytes)) } else { None }
    })
}

/// Whether the font's licence bits let a document carry a subset of it: not the restricted,
/// no-subsetting or bitmap-only settings of its `OS/2` table's `fsType`.
fn may_embed(bytes: &[u8]) -> bool {
    use skrifa::raw::TableProvider as _;
    FontRef::from_index(bytes, 0).and_then(|font| font.os2().map(|os2| os2.fs_type())).is_ok_and(embeddable_bits)
}

pub(crate) fn embeddable_bits(fs_type: u16) -> bool {
    const USAGE: u16 = 0x000E;
    const PRINT_OR_EDIT: u16 = 0x0004 | 0x0008;
    const NO_SUBSET_OR_BITMAP_ONLY: u16 = 0x0100 | 0x0200;
    (fs_type & USAGE == 0 || fs_type & PRINT_OR_EDIT != 0) && fs_type & NO_SUBSET_OR_BITMAP_ONLY == 0
}

/// The bundled face to use when no face matches the requested weight: regular text never borrows a bold face.
fn bundled_fallback<'a>(fonts: &[(&'a str, &'static [u8])], is_bold: bool) -> Option<(&'a str, &'static [u8])> {
    fonts.iter().find(|(name, _)| is_bold || !name.ends_with(":Bold")).copied()
}

/// A bold request served by a static regular face is emboldened by stroking its outlines.
fn needs_synthetic_bold(name: &str, bytes: &[u8], is_bold: bool) -> bool {
    is_bold && !name.ends_with(":Bold") && !has_weight_axis(bytes)
}

fn has_weight_axis(bytes: &[u8]) -> bool {
    FontRef::from_index(bytes, 0).is_ok_and(|font| font.axes().iter().any(|axis| axis.tag() == skrifa::raw::types::Tag::new(b"wght")))
}

#[derive(Debug)]
pub(crate) enum Item {
    Glyph {
        script: Script,
        id: u32,
        x: f32,
        y: f32,
        source: String,
    },
    Latin {
        text: String,
        x: f32,
    },
    /// Latin Extended-A letters WinAnsiEncoding lacks, set in the face's extended font.
    Ext {
        text: String,
        x: f32,
    },
    Cid {
        text: String,
        x: f32,
    },
    /// Characters drawn in code ([`drawn`]), set in the face's drawn font.
    Drawn {
        text: String,
        x: f32,
    },
}

pub(crate) struct Layout {
    pub items: Vec<Item>,
    pub width: f32,
}

/// Positions are in 1/1000 em, matching the Type3 font matrix.
pub(crate) fn layout(font: Font, text: &str, direction: TextDirection) -> Result<Layout, Error> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(Error("Shaped PDF text exceeds the 128 KiB per-line limit".into()));
    }
    let direction = if direction == TextDirection::Context { direction.resolve(text) } else { direction };
    let mut faces = Vec::new();
    for script in scripts(text) {
        if let Some(face) = face(script, bold(font))? {
            faces.push((face, face.font()?));
        }
    }
    if faces.is_empty() {
        return Err(Error("No font was found for the script of this PDF text".into()));
    }
    let mut shapers = Vec::new();
    for (face, raw) in &faces {
        let shaper = face.data.shaper(raw).instance(Some(&face.instance)).build();
        let units = shaper.units_per_em();
        if units <= 0 {
            return Err(Error(format!("{} PDF font has invalid units per em", face.script.name())));
        }
        shapers.push((face.script, shaper, 1000.0 / units as f32));
    }
    let single_line: String = text.chars().map(|ch| if is_paragraph_break(ch) { ' ' } else { ch }).collect();
    let text = single_line.as_str();
    let bidi = BidiInfo::new(text, direction.level());
    let mut layout = Layout { items: Vec::new(), width: 0.0 };
    for para in &bidi.paragraphs {
        let (levels, runs) = bidi.visual_runs(para, para.range.clone());
        for run in runs {
            let rtl = levels.get(run.start).is_some_and(|level| level.is_rtl());
            let run_text = text.get(run.clone()).ok_or_else(|| Error("Invalid PDF text boundary".into()))?;
            let mut spans: Vec<(std::ops::Range<usize>, Option<usize>)> = Vec::new();
            for (i, ch) in run_text.char_indices() {
                let end = i + ch.len_utf8();
                let before = spans.last().and_then(|(_, face)| *face);
                let face = face_for(&faces, ch, before);
                match spans.last_mut() {
                    Some((span, known)) if *known == face => span.end = end,
                    _ => spans.push((i..end, face)),
                }
            }
            if rtl {
                spans.reverse();
            }
            for (span, face) in spans {
                let part = run_text.get(span.clone()).ok_or_else(|| Error("Invalid PDF text boundary".into()))?;
                let Some((script, shaper, scale)) = face.and_then(|i| shapers.get(i)) else {
                    let part = part.chars().map(|ch| if is_line_break(ch) { ' ' } else { ch });
                    let part: Vec<char> = if rtl { part.rev().map(mirror_ansi).collect() } else { part.collect() };
                    for run in part.chunk_by(|a, b| run_kind(*a) == run_kind(*b)) {
                        let (text, x) = (run.iter().collect(), layout.width);
                        layout.width += run.iter().map(|&ch| f32::from(font.char_width(ch))).sum::<f32>();
                        layout.items.push(match run.first().map(|&ch| run_kind(ch)) {
                            Some(Run::Cid) => Item::Cid { text, x },
                            Some(Run::Ext) => Item::Ext { text, x },
                            Some(Run::Drawn) => Item::Drawn { text, x },
                            _ => Item::Latin { text, x },
                        });
                    }
                    continue;
                };
                let mut buffer = UnicodeBuffer::new();
                buffer.push_str(part);
                buffer.set_pre_context(run_text.get(..span.start).unwrap_or_default());
                buffer.set_post_context(run_text.get(span.end..).unwrap_or_default());
                buffer.set_direction(if rtl { Direction::RightToLeft } else { Direction::LeftToRight });
                buffer.set_flags(harfrust::BufferFlags::REMOVE_DEFAULT_IGNORABLES);
                if needed(part) {
                    buffer.set_script(match script {
                        Script::Arabic => harfrust::script::ARABIC,
                        Script::Devanagari => harfrust::script::DEVANAGARI,
                    });
                }
                buffer.guess_segment_properties();
                let shaped = shaper.shape(buffer, harfrust::ShapeOptions::new());
                let mut clusters: Vec<_> = shaped.glyph_infos().iter().map(|g| g.cluster as usize).collect();
                clusters.push(part.len());
                clusters.sort_unstable();
                clusters.dedup();
                let mut previous_cluster = None;
                for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                    if info.glyph_id == 0 {
                        return Err(Error(format!("The {} PDF font produced a missing glyph", script.name())));
                    }
                    let cluster = info.cluster as usize;
                    let source = if previous_cluster == Some(cluster) {
                        String::new()
                    } else {
                        let index = clusters.binary_search(&cluster).map_err(|_| Error("Invalid PDF glyph cluster".into()))?;
                        let end = clusters.get(index + 1).copied().ok_or_else(|| Error("Invalid PDF glyph cluster".into()))?;
                        part.get(cluster..end).ok_or_else(|| Error("Invalid PDF glyph cluster".into()))?.to_string()
                    };
                    previous_cluster = Some(cluster);
                    layout.items.push(Item::Glyph {
                        script: *script,
                        id: info.glyph_id,
                        x: layout.width + pos.x_offset as f32 * scale,
                        y: pos.y_offset as f32 * scale,
                        source,
                    });
                    layout.width += pos.x_advance as f32 * scale;
                }
            }
        }
    }
    Ok(layout)
}

/// Which of `faces` draws `ch`, after a character drawn by `before`; `None` leaves it to the
/// standard fonts. The Arabic face also draws the digits, spaces and Latin it has, the Devanagari
/// face only its own letters, so amounts beside Hindi words match the amounts around them.
fn face_for(faces: &[(&Face, FontRef<'_>)], ch: char, before: Option<usize>) -> Option<usize> {
    // Joiners belong to the letters before them.
    if matches!(ch, '\u{200c}' | '\u{200d}') && before.is_some() {
        return before;
    }
    let script = Script::of(ch).unwrap_or(Script::Arabic);
    faces.iter().position(|(face, raw)| face.script == script && embeddable(raw.charmap().map(ch).is_some(), ch))
}

pub(crate) fn vertical_extents(font: Font, text: &str, direction: TextDirection) -> Result<(f32, f32), Error> {
    let layout = layout(font, text, direction)?;
    let (mut ascent, mut descent) = (0.0_f32, 0.0_f32);
    for item in layout.items {
        match item {
            Item::Glyph { script, id, y, .. } => {
                let face = loaded_face(script, font)?;
                let raw = face.font()?;
                let metrics = raw.glyph_metrics(Size::new(1000.0), skrifa::instance::LocationRef::new(face.instance.coords()));
                let (bottom, top) = if let Some(bounds) = metrics.bounds(id.into()) {
                    (bounds.y_min, bounds.y_max)
                } else {
                    let glyph = raw.outline_glyphs().get(id.into()).ok_or_else(|| Error("Missing PDF glyph outline".into()))?;
                    let mut pen = Pen::default();
                    glyph
                        .draw(DrawSettings::unhinted(Size::new(1000.0), skrifa::instance::LocationRef::new(face.instance.coords())), &mut pen)
                        .map_err(|e| Error(format!("Cannot measure PDF glyph: {e}")))?;
                    if pen.full {
                        return Err(Error("PDF glyph exceeds the outline size limit".into()));
                    }
                    (pen.bounds[1], pen.bounds[3])
                };
                ascent = ascent.max(y + top);
                descent = descent.max(-y - bottom);
            }
            Item::Latin { .. } | Item::Ext { .. } | Item::Cid { .. } | Item::Drawn { .. } => {
                ascent = ascent.max(800.0);
                descent = descent.max(220.0);
            }
        }
    }
    Ok((ascent, descent))
}

/// Whether standard-font `text` is drawn in its logical order, unchanged.
pub(crate) fn is_logical_order(text: &str, direction: TextDirection) -> bool {
    direction != TextDirection::RightToLeft && !text.chars().any(is_control)
}

/// Bidi reordering for standard-font text requires no optional Arabic font.
pub(crate) fn latin_visual(text: &str, direction: TextDirection) -> Result<Cow<'_, str>, Error> {
    if is_logical_order(text, direction) {
        return Ok(Cow::Borrowed(text));
    }
    if text.len() > MAX_TEXT_BYTES {
        return Err(Error("Bidirectional PDF text exceeds the 128 KiB per-line limit".into()));
    }
    let single_line: String = text.chars().map(|ch| if is_paragraph_break(ch) { ' ' } else { ch }).collect();
    let text = single_line.as_str();
    let bidi = BidiInfo::new(text, direction.level());
    let mut out = String::with_capacity(text.len());
    for para in &bidi.paragraphs {
        let (levels, runs) = bidi.visual_runs(para, para.range.clone());
        for run in runs {
            let part = text.get(run.clone()).unwrap_or_default();
            if levels.get(run.start).is_some_and(|level| level.is_rtl()) {
                out.extend(part.chars().rev().filter(|ch| !is_control(*ch)).map(mirror_ansi));
            } else {
                out.extend(part.chars().filter(|ch| !is_control(*ch)));
            }
        }
    }
    Ok(Cow::Owned(out))
}

fn mirror_ansi(ch: char) -> char {
    match ch {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        '‹' => '›',
        '›' => '‹',
        other => other,
    }
}

/// Whether a character is drawn from an embedded face. Line breaks never are, so the
/// fallback path draws them as spaces even when the face maps them.
fn embeddable(mapped: bool, ch: char) -> bool {
    (mapped || is_control(ch)) && !is_line_break(ch)
}

fn is_line_break(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Bidi paragraph separators (class B). A drawn line is one paragraph: left in, they would split it
/// into paragraphs laid out left to right, swapping the parts of a right-to-left line.
fn is_paragraph_break(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\u{1C}'..='\u{1E}' | '\u{85}' | '\u{2029}')
}

fn is_control(ch: char) -> bool {
    matches!(ch, '\u{061c}' | '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[derive(Default)]
pub(crate) struct Subset {
    keys: BTreeMap<(Script, u32, bool, bool, String), usize>,
    glyphs: Vec<Glyph>,
    bytes: usize,
    /// Some text on the page set a run in the CJK CID font, so the page must declare it.
    pub(crate) uses_cid: bool,
    /// The faces (by [`Font::index`]) whose Latin Extended-A font some text on the page used.
    pub(crate) uses_ext: [bool; FONT_COUNT],
    /// The faces (by [`Font::index`]) whose drawn font some text on the page used.
    pub(crate) uses_drawn: [bool; FONT_COUNT],
    /// Text set in the CID font since the page last took it, to report what a reader can't show.
    pub(crate) undrawn: String,
}

struct Glyph {
    path: String,
    width: f32,
    source: String,
    bounds: [f32; 4],
    emboldened: bool,
}

/// The Type3 glyph procedure: a filled outline, also stroked in the text colour when emboldened.
fn glyph_procedure(glyph: &Glyph) -> String {
    if glyph.emboldened {
        format!("{} 0 d0\n{} w 1 j\n{}B\n", n(glyph.width), n(SYNTHETIC_BOLD_STROKE), glyph.path)
    } else {
        format!("{} 0 d0\n{}f\n", n(glyph.width), glyph.path)
    }
}

impl Subset {
    fn insert(&mut self, script: Script, font: Font, id: u32, source: String) -> Result<usize, Error> {
        let key = (script, id, bold(font), italic(font), source.clone());
        if let Some(index) = self.keys.get(&key) {
            return Ok(*index);
        }
        if self.glyphs.len() >= MAX_SUBSET_GLYPHS {
            return Err(Error("PDF page has too many distinct shaped glyphs".into()));
        }
        let face = loaded_face(script, font)?;
        let raw = face.font()?;
        let location = skrifa::instance::LocationRef::new(face.instance.coords());
        let glyph = raw.outline_glyphs().get(id.into()).ok_or_else(|| Error("Missing PDF glyph outline".into()))?;
        let width = raw.glyph_metrics(Size::new(1000.0), location).advance_width(id.into()).ok_or_else(|| Error("Missing PDF glyph width".into()))?;
        let mut pen = Pen { shear: if italic(font) { 0.212_556_56 } else { 0.0 }, ..Default::default() };
        glyph.draw(DrawSettings::unhinted(Size::new(1000.0), location), &mut pen).map_err(|e| Error(format!("Cannot draw PDF glyph: {e}")))?;
        if pen.full || self.bytes.saturating_add(pen.path.len()).saturating_add(source.len().saturating_mul(2)) > MAX_SUBSET_BYTES {
            return Err(Error("PDF glyph outlines exceed the page size limit".into()));
        }
        let index = self.glyphs.len();
        self.bytes += pen.path.len() + source.len() * 2;
        let emboldened = face.synthetic_bold;
        let grow = if emboldened { SYNTHETIC_BOLD_STROKE / 2.0 } else { 0.0 };
        let [x0, y0, x1, y1] = pen.bounds;
        self.glyphs.push(Glyph { path: pen.path, width, source, bounds: [x0 - grow, y0 - grow, x1 + grow, y1 + grow], emboldened });
        self.keys.insert(key, index);
        Ok(index)
    }

    pub(crate) fn text(&mut self, font: Font, text: &str, size: f32, direction: TextDirection) -> Result<String, Error> {
        let layout = layout(font, text, direction)?;
        let mut out = format!("/Span << /ActualText {} >> BDC\nBT\n", unicode_string(text, true));
        for item in layout.items {
            match item {
                Item::Glyph { script, id, x, y, source } => {
                    let index = self.insert(script, font, id, source)?;
                    let _ = writeln!(
                        out,
                        "/A{} {} Tf 1 0 0 1 {} {} Tm <{:02X}> Tj",
                        index / 255 + 1,
                        n(size),
                        n(x * size / 1000.0),
                        n(y * size / 1000.0),
                        index % 255 + 1
                    );
                }
                Item::Latin { text, x } => {
                    let _ = writeln!(out, "/F{} {} Tf 1 0 0 1 {} 0 Tm {} Tj", font.index() + 1, n(size), n(x * size / 1000.0), pdf_string(&text));
                }
                Item::Ext { text, x } => {
                    if let Some(used) = self.uses_ext.get_mut(font.index()) {
                        *used = true;
                    }
                    let _ = writeln!(
                        out,
                        "/F{} {} Tf 1 0 0 1 {} 0 Tm {} Tj",
                        EXT_FONT + font.index() + 1,
                        n(size),
                        n(x * size / 1000.0),
                        pdf_ext_string(&text)
                    );
                }
                Item::Drawn { text, x } => {
                    if let Some(used) = self.uses_drawn.get_mut(font.index()) {
                        *used = true;
                    }
                    let _ = writeln!(
                        out,
                        "/F{} {} Tf 1 0 0 1 {} 0 Tm {} Tj",
                        DRAWN_FONT + font.index() + 1,
                        n(size),
                        n(x * size / 1000.0),
                        drawn::pdf_string(&text)
                    );
                }
                Item::Cid { text, x } => {
                    self.uses_cid = true;
                    self.undrawn.push_str(&text);
                    let _ = writeln!(out, "/F{} {} Tf 1 0 0 1 {} 0 Tm {} Tj", CID_FONT + 1, n(size), n(x * size / 1000.0), pdf_utf16_string(&text));
                }
            }
        }
        out.push_str("ET\nEMC");
        Ok(out)
    }

    /// Writes the subset fonts into `out` and returns their page resource entries.
    pub(crate) fn write_objects(&self, next: &mut u32, out: &mut craft_pdf::classic::Writer) -> Result<String, Error> {
        let mut resources = String::new();
        for (batch, glyphs) in self.glyphs.chunks(255).enumerate() {
            let id = *next;
            let cmap_id = id + 1;
            *next += 2;
            let mut procs = String::new();
            let mut names = String::new();
            let mut widths = String::new();
            let mut mappings = Vec::new();
            let mut bounds = [0.0_f32; 4];
            for (i, glyph) in glyphs.iter().enumerate() {
                let code = i + 1;
                let _ = write!(procs, "/g{code} {} 0 R ", *next);
                let _ = write!(names, "/g{code} ");
                let _ = write!(widths, "{} ", n(glyph.width));
                let body = glyph_procedure(glyph);
                out.stream(*next, "", body.as_bytes())?;
                *next += 1;
                bounds[0] = bounds[0].min(glyph.bounds[0]);
                bounds[1] = bounds[1].min(glyph.bounds[1]);
                bounds[2] = bounds[2].max(glyph.bounds[2]);
                bounds[3] = bounds[3].max(glyph.bounds[3]);
                if !glyph.source.is_empty() {
                    mappings.push(format!("<{code:02X}> {}\n", unicode_string(&glyph.source, false)));
                }
            }
            let mut cmap = "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /TuraExcelArabicUnicode def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n".to_string();
            for group in mappings.chunks(100) {
                let _ = writeln!(cmap, "{} beginbfchar", group.len());
                for mapping in group {
                    cmap.push_str(mapping);
                }
                cmap.push_str("endbfchar\n");
            }
            cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
            out.stream(cmap_id, "", cmap.as_bytes())?;
            out.object(id,
                &format!(
                    "<< /Type /Font /Subtype /Type3 /Name /TuraExcelShaped /FontBBox [{} {} {} {}] /FontMatrix [0.001 0 0 0.001 0 0] /CharProcs << {procs}>> /Encoding << /Type /Encoding /Differences [1 {names}] >> /FirstChar 1 /LastChar {} /Widths [{widths}] /Resources << >> /ToUnicode {cmap_id} 0 R >>",
                    n(bounds[0]),
                    n(bounds[1]),
                    n(bounds[2]),
                    n(bounds[3]),
                    glyphs.len()
                ),
            )?;
            let _ = write!(resources, "/A{} {id} 0 R ", batch + 1);
        }
        Ok(resources)
    }
}

pub(crate) fn unicode_string(text: &str, bom: bool) -> String {
    let mut out = if bom { "<FEFF".to_string() } else { "<".to_string() };
    for unit in text.encode_utf16() {
        let _ = write!(out, "{unit:04X}");
    }
    out.push('>');
    out
}

#[derive(Default)]
struct Pen {
    path: String,
    point: [f32; 2],
    bounds: [f32; 4],
    shear: f32,
    full: bool,
}

impl Pen {
    fn point(&mut self, x: f32, y: f32) -> [f32; 2] {
        let x = x + self.shear * y;
        self.bounds[0] = self.bounds[0].min(x);
        self.bounds[1] = self.bounds[1].min(y);
        self.bounds[2] = self.bounds[2].max(x);
        self.bounds[3] = self.bounds[3].max(y);
        [x, y]
    }
    fn op(&mut self, value: &str) {
        if self.path.len().saturating_add(value.len()) > MAX_OUTLINE_BYTES {
            self.full = true;
        }
        if !self.full {
            self.path.push_str(value);
        }
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let [px, py] = self.point(x, y);
        self.op(&format!("{} {} m\n", n(px), n(py)));
        self.point = [x, y];
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let [px, py] = self.point(x, y);
        self.op(&format!("{} {} l\n", n(px), n(py)));
        self.point = [x, y];
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.curve_to(
            self.point[0] + (cx - self.point[0]) * 2.0 / 3.0,
            self.point[1] + (cy - self.point[1]) * 2.0 / 3.0,
            x + (cx - x) * 2.0 / 3.0,
            y + (cy - y) * 2.0 / 3.0,
            x,
            y,
        );
    }
    fn curve_to(&mut self, cx: f32, cy: f32, dx: f32, dy: f32, x: f32, y: f32) {
        let [cx, cy] = self.point(cx, cy);
        let [dx, dy] = self.point(dx, dy);
        let [px, py] = self.point(x, y);
        self.op(&format!("{} {} {} {} {} {} c\n", n(cx), n(cy), n(dx), n(dy), n(px), n(py)));
        self.point = [x, y];
    }
    fn close(&mut self) {
        self.op("h\n");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fallback_mirrors_only_paired_ansi_punctuation() {
        let visual: String = "(مرحبا)".chars().rev().map(super::mirror_ansi).collect();
        assert_eq!(visual, "(ابحرم)");
        assert_eq!("[(<«‹abc›»>)]".chars().rev().map(super::mirror_ansi).collect::<String>(), "[(<«‹cba›»>)]");
    }

    #[test]
    fn a_bold_request_served_by_a_static_regular_face_is_emboldened() {
        assert!(super::needs_synthetic_bold("craft:Noto Sans Arabic:Regular", b"static", true));
        assert!(!super::needs_synthetic_bold("craft:Noto Sans Arabic:Regular", b"static", false));
        assert!(!super::needs_synthetic_bold("craft:Noto Sans Arabic:Bold", b"static", true));
        let glyph =
            |emboldened| super::Glyph { path: "0 0 m 10 0 l 10 10 l h\n".into(), width: 500.0, source: String::new(), bounds: [0.0; 4], emboldened };
        assert_eq!(super::glyph_procedure(&glyph(false)), "500 0 d0\n0 0 m 10 0 l 10 10 l h\nf\n");
        assert_eq!(super::glyph_procedure(&glyph(true)), "500 0 d0\n30 w 1 j\n0 0 m 10 0 l 10 10 l h\nB\n");
    }

    #[test]
    fn line_breaks_never_use_the_embedded_face() {
        for ch in ['\n', '\r', '\u{2028}', '\u{2029}'] {
            assert!(!super::embeddable(true, ch), "{ch:?}");
        }
        assert!(super::embeddable(true, 'م'));
        assert!(super::embeddable(false, '\u{200f}'));
        assert!(!super::embeddable(false, 'A'));
    }

    #[test]
    fn no_bundled_or_installed_face_is_not_an_error() {
        for bold in [false, true] {
            assert!(matches!(super::find_face(&[], &[], bold), Ok(None)));
            assert!(matches!(super::find_face(&[], &[std::env::temp_dir().join("turaexcel-no-fonts-here")], bold), Ok(None)));
        }
    }

    #[test]
    fn bundled_faces_match_the_requested_weight() {
        const REGULAR: &[u8] = b"regular";
        const BOLD: &[u8] = b"bold";
        let bold_first = [("Noto Sans Arabic:Bold", BOLD), ("Noto Sans Arabic", REGULAR)];
        assert_eq!(super::bundled_match(&bold_first, false), Some(REGULAR));
        assert_eq!(super::bundled_match(&bold_first, true), Some(BOLD));
        assert_eq!(super::bundled_match(&[("Noto Sans Arabic", REGULAR)], true), None);
        assert_eq!(super::bundled_match(&[], false), None);
        assert_eq!(super::bundled_fallback(&[("Noto Sans Arabic:Bold", BOLD)], false), None);
        assert_eq!(super::bundled_fallback(&[("Noto Sans Arabic:Regular", REGULAR)], true), Some(("Noto Sans Arabic:Regular", REGULAR)));
    }
}
