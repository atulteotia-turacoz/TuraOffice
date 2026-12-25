//! Named cell styles (the Cell Styles gallery): what a file says about them beside their format,
//! and what their cells take from them.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::style::{Alignment, Applied, Font, NumFmt, Style, StyleId, ThemeFace};
use crate::workbook::Workbook;

/// The number of parts of a format that a style covers or not, see [`Style::applied`].
pub const PARTS: usize = 6;

/// What a file says about a named style beside its format.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellStyleInfo {
    /// `builtinId`: which of the spreadsheet's own styles it is, whatever its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builtin: Option<u32>,
    /// `iLevel`: the outline level a row or column style is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// A built-in style somebody changed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom: bool,
}

/// The style of cells without another, as a file has it: its name is in the file's language.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NormalStyle {
    pub name: String,
    pub style: Style,
    #[serde(default)]
    pub info: CellStyleInfo,
    /// How many of the workbook's other styles the file lists before it.
    #[serde(default)]
    pub before: usize,
}

/// The ids of the built-in styles, by their English names.
const BUILTIN: [(&str, u32); 29] = [
    ("Normal", 0),
    ("Comma", 3),
    ("Currency", 4),
    ("Percent", 5),
    ("Comma [0]", 6),
    ("Currency [0]", 7),
    ("Note", 10),
    ("Warning Text", 11),
    ("Title", 15),
    ("Heading 1", 16),
    ("Heading 2", 17),
    ("Heading 3", 18),
    ("Heading 4", 19),
    ("Input", 20),
    ("Output", 21),
    ("Calculation", 22),
    ("Check Cell", 23),
    ("Linked Cell", 24),
    ("Total", 25),
    ("Good", 26),
    ("Bad", 27),
    ("Neutral", 28),
    ("Accent1", 29),
    ("Accent2", 33),
    ("Accent3", 37),
    ("Accent4", 41),
    ("Accent5", 45),
    ("Accent6", 49),
    ("Explanatory Text", 53),
];

/// The id of the built-in style with this English name.
pub fn builtin_style_id(name: &str) -> Option<u32> {
    let id = |name: &str| BUILTIN.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, id)| *id);
    // The lighter ones follow their accent: 20%, 40% and 60%.
    match name.split_once("% - ") {
        Some((share, accent)) if accent.starts_with("Accent") => {
            let step = match share {
                "20" => 1,
                "40" => 2,
                "60" => 3,
                _ => return None,
            };
            Some(id(accent)? + step)
        }
        _ => id(name),
    }
}

impl Style {
    /// Whether a named style with this format covers each part, see [`Style::applied`].
    pub fn covers(&self) -> [bool; PARTS] {
        self.applied.map(|a| a != Applied::No)
    }

    /// Which parts are other than in `base`.
    pub fn parts_unlike(&self, base: &Style) -> [bool; PARTS] {
        [
            self.num_fmt != base.num_fmt,
            self.font != base.font,
            self.fill != base.fill,
            self.borders != base.borders,
            self.align != base.align,
            self.protection != base.protection,
        ]
    }

    /// Takes the parts marked in `parts` from `from`.
    pub fn take_parts(&mut self, from: &Style, parts: [bool; PARTS]) {
        let [number, font, fill, border, alignment, protection] = parts;
        if number {
            self.num_fmt = from.num_fmt.clone();
        }
        if font {
            self.font = from.font.clone();
        }
        if fill {
            self.fill = from.fill;
        }
        if border {
            self.borders = from.borders;
        }
        if alignment {
            self.align = from.align;
        }
        if protection {
            self.protection = from.protection;
        }
    }

    /// Which parts a file says are the cell's own when nothing else is noted: those unlike its
    /// style `named`, or unlike a plain cell (in the font `normal`) where the style covers nothing.
    pub fn needs_applying(&self, named: Option<&Style>, normal: &Font) -> [bool; PARTS] {
        let mut base = Style { font: normal.clone(), ..Style::default() };
        if let Some(named) = named {
            base.take_parts(named, named.covers());
        }
        // A checkbox is the General number format with a mark of its own; files have no padding.
        let plain = |s: &Style| Style {
            num_fmt: if s.num_fmt.as_str() == "checkbox" { NumFmt::default() } else { s.num_fmt.clone() },
            align: Alignment { padding: [None; 4], ..s.align },
            ..s.clone()
        };
        plain(self).parts_unlike(&plain(&base))
    }

    /// Which parts are the cell's own, so that they stay when its style changes.
    fn own_parts(&self, named: Option<&Style>, normal: &Font) -> [bool; PARTS] {
        let mut own = self.needs_applying(named, normal);
        for (own, said) in own.iter_mut().zip(self.applied) {
            match said {
                Applied::AsNeeded => {}
                Applied::Yes => *own = true,
                Applied::No | Applied::Unsaid => *own = false,
            }
        }
        own
    }

    /// The format alone, without the style it comes from and the mark.
    pub fn without_style(&self) -> Style {
        Style { named: None, applied: Default::default(), quote_prefix: false, ..self.clone() }
    }

    /// This format as it is when a cell with it is given the named style.
    pub fn with_named(&self, name: &str, style: &Style) -> Style {
        let mut new = self.clone();
        new.take_parts(style, style.covers());
        new.named = Some(name.into());
        for (said, covered) in new.applied.iter_mut().zip(style.covers()) {
            if covered {
                *said = Applied::AsNeeded;
            }
        }
        new
    }
}

impl Workbook {
    /// The format of the named style cells refer to as `name`.
    pub fn named_style(&self, name: &str) -> Option<&Style> {
        self.cell_styles.iter().find(|(n, _)| n == name).map(|(_, s)| s)
    }

    fn is_normal(&self, name: &str) -> bool {
        let own = self.normal_style.as_ref().is_some_and(|n| n.name.eq_ignore_ascii_case(name));
        own || name.eq_ignore_ascii_case("Normal")
    }

    /// The name the workbook has for the style somebody calls `name`: that, or the one the same
    /// built-in style has here. `Some(None)` is the style of plain cells.
    pub fn find_cell_style(&self, name: &str) -> Option<Option<&str>> {
        if self.is_normal(name) {
            return Some(None);
        }
        let called = self.cell_styles.iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
        let builtin = || {
            let id = builtin_style_id(name)?;
            self.cell_styles.iter().find(|(n, _)| self.cell_style_info.get(n).is_some_and(|i| i.builtin == Some(id)))
        };
        called.or_else(builtin).map(|(n, _)| Some(n.as_str()))
    }

    /// Whether the workbook has a style with exactly this name, the one of plain cells included.
    pub fn has_cell_style(&self, name: &str) -> bool {
        self.normal_style.as_ref().map_or("Normal", |n| n.name.as_str()) == name || self.named_style(name).is_some()
    }

    /// Adds the built-in style `name` with the format `style`.
    pub fn add_builtin_style(&mut self, name: &str, style: Style) {
        self.cell_style_info.insert(name.to_string(), CellStyleInfo { builtin: builtin_style_id(name), ..Default::default() });
        self.cell_styles.push((name.to_string(), style));
    }

    /// Makes `style` the format of the named style `name`, new or not. Cells that have the style
    /// follow in the parts that aren't their own.
    pub fn set_cell_style(&mut self, name: &str, style: &Style) {
        let new = style.without_style();
        let Some(at) = self.cell_styles.iter().position(|(n, _)| n.eq_ignore_ascii_case(name)) else {
            // Named as a built-in style, it is that one, changed.
            if let Some(id) = builtin_style_id(name) {
                self.cell_style_info.insert(name.to_string(), CellStyleInfo { builtin: Some(id), custom: true, ..Default::default() });
            }
            self.cell_styles.push((name.to_string(), new));
            return;
        };
        let Some((name, old)) = self.cell_styles.get_mut(at).map(|(n, s)| (n.clone(), std::mem::replace(s, new.clone()))) else { return };
        if let Some(info) = self.cell_style_info.get_mut(&name).filter(|i| i.builtin.is_some()) {
            info.custom = true;
        }
        let normal = self.styles.get(StyleId::DEFAULT).font.clone();
        self.styles.change_all(|s| {
            if s.named.as_deref() == Some(name.as_str()) {
                let own = s.own_parts(Some(&old), &normal);
                let mut follow = new.covers();
                for (follow, own) in follow.iter_mut().zip(own) {
                    *follow &= !own;
                }
                s.take_parts(&new, follow);
            }
        });
    }

    /// The format `id` of the workbook `from`, in this one, with the named style it comes from.
    pub fn adopt_style(&mut self, from: &Workbook, id: StyleId) -> StyleId {
        let mut style = from.styles.get(id).clone();
        if let Some(name) = style.named.clone() {
            style.named = self.adopt_cell_style(from, &name);
        }
        self.keep_theme_face(&mut style.font);
        self.styles.intern(style)
    }

    /// The name here of the style `name` of the workbook `from`, which is added when there is none.
    /// `None` when there is no such style, or it is that of plain cells here.
    pub fn adopt_cell_style(&mut self, from: &Workbook, name: &str) -> Option<Arc<str>> {
        let info = from.cell_style_info.get(name).copied();
        let same = info.and_then(|i| i.builtin).and_then(|id| {
            let is = |n: &str| self.cell_style_info.get(n).is_some_and(|i| i.builtin == Some(id) && i.level == info.and_then(|i| i.level));
            self.cell_styles.iter().find(|(n, _)| is(n)).map(|(n, _)| n.as_str())
        });
        if let Some(found) = same.or_else(|| self.cell_styles.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(n, _)| n.as_str())) {
            return Some(found.into());
        }
        if self.is_normal(name) {
            return None;
        }
        let mut style = from.named_style(name)?.clone();
        self.keep_theme_face(&mut style.font);
        if let Some(info) = info {
            self.cell_style_info.insert(name.to_string(), info);
        }
        self.cell_styles.push((name.to_string(), style));
        Some(name.into())
    }

    /// Drops the font's tie to the theme when this workbook's theme has another face.
    fn keep_theme_face(&self, font: &mut Font) {
        if font.theme_face == Some(ThemeFace::Minor) || font.name != self.theme.major_font {
            font.theme_face = None;
        }
    }

    /// Changes the theme's fonts for headings and the body. Fonts that follow the theme change
    /// with it, in cells, their formatted words and the named styles.
    pub fn set_theme_fonts(&mut self, major: Option<&str>, minor: Option<&str>) {
        let was = [self.theme.major_font.clone(), self.theme.minor_font.clone()];
        if let Some(name) = major {
            self.theme.major_font = name.to_string();
        }
        if let Some(name) = minor {
            self.theme.minor_font = name.to_string();
        }
        let [old_major, old_minor] = was;
        let (major, minor) = (self.theme.major_font.clone(), self.theme.minor_font.clone());
        if (&old_major, &old_minor) == (&major, &minor) {
            return;
        }
        let follow = |f: &mut Font| match f.theme_face {
            Some(ThemeFace::Major) if old_major != major => f.name.clone_from(&major),
            Some(ThemeFace::Major) => {}
            Some(ThemeFace::Minor) if old_minor != minor => (f.name, f.theme_face) = (minor.clone(), None),
            Some(ThemeFace::Minor) => {}
            None if f.minor && f.name == old_minor => f.name.clone_from(&minor),
            // Somebody chose this face before the theme had it.
            None if f.name == minor => f.minor = false,
            None => {}
        };
        self.styles.change_all(|s| follow(&mut s.font));
        for (_, style) in &mut self.cell_styles {
            follow(&mut style.font);
        }
        if let Some(normal) = &mut self.normal_style {
            follow(&mut normal.style.font);
        }
        for sheet in &mut self.sheets {
            let mut changed = Vec::new();
            for (at, rich) in sheet.cells.iter().filter_map(|(at, cell)| Some((at, cell.rich.as_ref()?))) {
                let mut new = rich.as_ref().clone();
                new.runs.iter_mut().filter_map(|run| run.font.as_mut()).for_each(&follow);
                if new != **rich {
                    changed.push((at, Arc::new(new)));
                }
            }
            if changed.is_empty() {
                continue;
            }
            let sheet = Arc::make_mut(sheet);
            for (at, rich) in changed {
                if let Some(cell) = sheet.cells.get_mut(at) {
                    cell.rich = Some(rich);
                }
            }
        }
    }
}

impl Font {
    /// Takes the face `name`, chosen by hand: the font no longer follows the theme.
    pub fn choose_face(&mut self, name: &str, body: &str) {
        self.name = name.to_string();
        (self.charset, self.family, self.theme_face) = (None, None, None);
        self.minor = name != body;
    }
}

/// What [`Workbook::cell_style_info`] holds.
pub type CellStyleInfos = BTreeMap<String, CellStyleInfo>;

/// A style that covers only the parts marked here: number format, font, fill and border.
pub fn covering(style: Style, parts: [bool; 4]) -> Style {
    let mut applied = [Applied::No; PARTS];
    for (said, covered) in applied.iter_mut().zip(parts) {
        if covered {
            *said = Applied::AsNeeded;
        }
    }
    Style { applied, ..style }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{Borders, Color, Fill, Protection};

    #[test]
    fn built_in_styles_have_ids_of_their_own() {
        let names = BUILTIN.iter().map(|(n, _)| n.to_string());
        let light = (1..=6).flat_map(|i| [20, 40, 60].map(|p| format!("{p}% - Accent{i}")));
        let ids: Vec<u32> = names.chain(light).map(|n| builtin_style_id(&n).unwrap()).collect();
        assert_eq!(ids.iter().collect::<std::collections::BTreeSet<_>>().len(), ids.len());
        assert_eq!(builtin_style_id("60% - Accent6"), Some(52));
        assert_eq!([builtin_style_id("Mine"), builtin_style_id("30% - Accent1")], [None, None]);
    }

    #[test]
    fn a_changed_part_of_a_styled_cell_is_its_own() {
        let mut wb = Workbook::new();
        wb.set_cell_style("Mine", &Style { fill: Fill::solid(Color::Rgb(1)), ..Style::default() });
        let mine = wb.named_style("Mine").unwrap().clone();
        let plain = wb.styles.intern(Style::default().with_named("Mine", &mine));
        let bold = wb.styles.derive(plain, |s| s.font.bold = true);
        assert_eq!(wb.styles.get(bold).applied.iter().filter(|a| **a == Applied::Yes).count(), 1);
        let new = Style { fill: Fill::solid(Color::Rgb(2)), borders: Borders::default(), protection: Protection::default(), ..Style::default() };
        wb.set_cell_style("mine", &new);
        assert_eq!((wb.styles.get(plain).fill, wb.styles.get(plain).font.bold), (new.fill, false));
        assert_eq!((wb.styles.get(bold).fill, wb.styles.get(bold).font.bold), (new.fill, true));
        // Without a style nothing is noted, so going back gives the plain format again.
        let own = wb.styles.derive(StyleId::DEFAULT, |s| s.font.bold = true);
        assert_eq!(wb.styles.derive(own, |s| s.font.bold = false), StyleId::DEFAULT);
    }
}
