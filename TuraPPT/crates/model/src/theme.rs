//! Themes: colour scheme, font scheme and format scheme (the fill/line/effect "style matrix").

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use turappt_color::{ColorScheme, ColorTransform, Rgba, SchemeSlot};

use crate::style::{ColorRef, Effects, Fill, Glow, Gradient, GradientShape, GradientStop, Line, Shadow};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FontSet {
    pub latin: String,
    pub ea: String,
    pub cs: String,
    /// Per-script typefaces (`a:font script="Arab" typeface="…"`), in document order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scripts: Vec<ScriptFont>,
}

/// A theme font for one script (ISO 15924 tag, e.g. `Arab`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScriptFont {
    pub script: String,
    pub typeface: String,
}

impl FontSet {
    /// The typeface the theme gives `script` (`"Arab"`), if any.
    pub fn script(&self, script: &str) -> Option<&str> {
        self.scripts.iter().find(|f| f.script.eq_ignore_ascii_case(script) && !f.typeface.is_empty()).map(|f| f.typeface.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FontScheme {
    pub name: String,
    /// Headings.
    pub major: FontSet,
    /// Body.
    pub minor: FontSet,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FormatScheme {
    pub name: String,
    /// Subtle, moderate, intense (style index 1–3).
    pub fills: Vec<Fill>,
    pub lines: Vec<Line>,
    pub effects: Vec<Effects>,
    /// Background fills (index 1001–1003).
    pub bg_fills: Vec<Fill>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Theme {
    pub name: String,
    pub colors: ColorScheme,
    pub fonts: FontScheme,
    pub format: FormatScheme,
    /// Raw theme XML extras kept for round-trip (object defaults, extra colour lists).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_extra: Option<String>,
}

impl Default for Theme {
    fn default() -> Self {
        builtin_themes().into_iter().next().unwrap_or_else(|| Theme {
            name: "TuraPPT".into(),
            colors: ColorScheme::new("TuraPPT", [Rgba::BLACK; 12]),
            fonts: FontScheme::default(),
            format: FormatScheme::default(),
            raw_extra: None,
        })
    }
}

impl Theme {
    /// Resolve a theme font reference (`+mj-lt`, `+mn-ea`…) to a family name.
    pub fn font(&self, name: &str) -> String {
        match name {
            "+mj-lt" => self.fonts.major.latin.clone(),
            "+mn-lt" => self.fonts.minor.latin.clone(),
            "+mj-ea" => self.fonts.major.ea.clone(),
            "+mn-ea" => self.fonts.minor.ea.clone(),
            "+mj-cs" => self.fonts.major.cs.clone(),
            "+mn-cs" => self.fonts.minor.cs.clone(),
            other => other.to_string(),
        }
    }
}

fn hex(s: &str) -> Rgba {
    Rgba::from_hex(s).unwrap_or(Rgba::BLACK)
}

fn scheme(name: &str, c: [&str; 12]) -> ColorScheme {
    ColorScheme::new(name, c.map(hex))
}

fn ph() -> ColorRef {
    ColorRef::scheme(SchemeSlot::PhClr)
}

/// Our default format scheme: flat solid fills, a soft gradient, and a gentle shadow for "intense".
pub fn default_format() -> FormatScheme {
    let grad = |a: i32, b: i32| {
        Fill::Gradient(Gradient {
            tile: [0.0; 4],
            stops: vec![
                GradientStop { pos: 0.0, color: ph().with(ColorTransform::LumMod(a)).with(ColorTransform::SatMod(103000)) },
                GradientStop { pos: 1.0, color: ph().with(ColorTransform::LumMod(b)) },
            ],
            shape: GradientShape::Linear { angle: 90.0, scaled: false },
            rotate_with_shape: true,
            flip: None,
        })
    };
    FormatScheme {
        name: "TuraPPT".into(),
        fills: vec![Fill::solid(ph()), grad(110000, 92000), grad(105000, 80000)],
        lines: vec![Line::solid(ph(), 0.75), Line::solid(ph(), 1.0), Line::solid(ph(), 1.5)],
        effects: vec![
            Effects::default(),
            Effects::default(),
            Effects {
                outer_shadow: Some(Shadow {
                    color: ColorRef::rgb(Rgba::BLACK).with(ColorTransform::Alpha(40000)),
                    blur: 6.0,
                    dist: 3.0,
                    dir: 90.0,
                    inner: false,
                    sx: 1.0,
                    sy: 1.0,
                    kx: 0.0,
                    ky: 0.0,
                    align: "t".into(),
                    rotate_with_shape: false,
                }),
                ..Default::default()
            },
        ],
        bg_fills: vec![
            Fill::solid(ph()),
            Fill::solid(ph().with(ColorTransform::Tint(95000)).with(ColorTransform::SatMod(170000))),
            grad(102000, 85000),
        ],
    }
}

/// Design ▸ Variants: four colour variations of `t`, built from its built-in colours when it is
/// a built-in theme (so picking one variant after another doesn't drift), else from its own.
/// 1: as designed; 2 and 3: the accents rotated; 4: dark (light and dark colours swapped).
pub fn theme_variants(t: &Theme) -> Vec<ColorScheme> {
    let base = builtin_themes().into_iter().find(|b| b.name == t.name).map_or_else(|| t.colors.clone(), |b| b.colors);
    let rotate = |by: usize| {
        let mut c = base.clone();
        let accents: Vec<_> = base.colors.get(4..10).map(<[_]>::to_vec).unwrap_or_default();
        for (i, slot) in c.colors.iter_mut().skip(4).take(6).enumerate() {
            if let Some(a) = accents.get((i + by) % accents.len().max(1)) {
                *slot = *a;
            }
        }
        c
    };
    let mut dark = base.clone();
    dark.colors.swap(0, 1);
    dark.colors.swap(2, 3);
    let mut out = vec![base.clone(), rotate(1), rotate(3), dark];
    for (i, c) in out.iter_mut().enumerate().skip(1) {
        c.name = format!("{} {}", base.name, i + 1);
    }
    out
}

/// Our original built-in themes (shown in Design ▸ Themes). Colours and names are our own.
pub fn builtin_themes() -> Vec<Theme> {
    let t = |name: &str, colors: ColorScheme, major: &str, minor: &str| Theme {
        name: name.into(),
        colors,
        fonts: FontScheme {
            name: name.into(),
            major: FontSet { latin: major.into(), ..Default::default() },
            minor: FontSet { latin: minor.into(), ..Default::default() },
        },
        format: default_format(),
        raw_extra: None,
    };
    vec![
        t(
            "TuraPPT",
            scheme(
                "TuraPPT",
                ["000000", "FFFFFF", "1E2B3C", "EDEBE7", "2E6FD8", "F26B1D", "2EA36F", "8A5CD8", "D83F6B", "E3B21C", "2E6FD8", "7A5BA6"],
            ),
            "Inter",
            "Inter",
        ),
        t(
            "Harbor",
            scheme(
                "Harbor",
                ["0B1F2A", "FFFFFF", "12384D", "E4EEF2", "1B7FA6", "36B3A8", "F2C14E", "F78154", "5D576B", "8AA29E", "1B7FA6", "5D576B"],
            ),
            "Merriweather",
            "Open Sans",
        ),
        t(
            "Ember",
            scheme("Ember", ["1A1A1A", "FFFCF7", "3D2B1F", "F6EDE3", "D9480F", "F59F00", "A61E4D", "5C940D", "1971C2", "862E9C", "D9480F", "862E9C"]),
            "Montserrat",
            "Lato",
        ),
        t(
            "Meadow",
            scheme(
                "Meadow",
                ["14281D", "FFFFFF", "2D4A37", "EEF5EE", "4C9A2A", "A4C639", "2F6F4E", "E9B44C", "9B2915", "50A2A7", "2F6F4E", "9B2915"],
            ),
            "Merriweather",
            "Open Sans",
        ),
        t(
            "Nocturne",
            scheme(
                "Nocturne",
                ["FFFFFF", "121826", "F2F4F8", "1E2638", "7C5CFF", "00C2A8", "FF6B9A", "FFC53D", "4DA3FF", "B2F35F", "7C5CFF", "FF6B9A"],
            ),
            "Inter",
            "Inter",
        ),
        t(
            "Paper",
            scheme("Paper", ["262626", "FFFFFF", "404040", "F2F2F2", "595959", "8C8C8C", "C0504D", "4F81BD", "9BBB59", "F79646", "4F81BD", "8064A2"]),
            "Playfair Display",
            "Lato",
        ),
        t(
            "Coral Reef",
            scheme(
                "Coral Reef",
                ["0F2A33", "FFFFFF", "0E4D64", "FDF1EC", "FF6F59", "254441", "43AA8B", "B2B09B", "EF3054", "3F88C5", "3F88C5", "EF3054"],
            ),
            "Poppins",
            "Nunito Sans",
        ),
        t(
            "Slate",
            scheme("Slate", ["111827", "FFFFFF", "374151", "F3F4F6", "6366F1", "0EA5E9", "10B981", "F59E0B", "EF4444", "8B5CF6", "6366F1", "8B5CF6"]),
            "Roboto",
            "Roboto",
        ),
        t(
            "Clinical",
            scheme(
                "Clinical",
                ["1B2733", "FFFFFF", "0D4F73", "EAF3F8", "0077B6", "00A6A6", "5BC0EB", "F4A259", "8E7DBE", "E05263", "0077B6", "5F6CAF"],
            ),
            "Roboto",
            "Open Sans",
        ),
        t(
            "Pulse",
            scheme("Pulse", ["231F20", "FFFFFF", "8C1C13", "FBEFEF", "C1121F", "F28F3B", "588B8B", "FFD5C2", "2E4057", "8D99AE", "C1121F", "6D597A"]),
            "Montserrat",
            "Open Sans",
        ),
        t(
            "Helix",
            scheme("Helix", ["10243E", "FFFFFF", "1D3557", "EEF4FA", "457B9D", "2A9D8F", "E9C46A", "F4A261", "E76F51", "8AB17D", "457B9D", "6D6875"]),
            "Poppins",
            "Inter",
        ),
        t(
            "Vital",
            scheme("Vital", ["13291F", "FFFFFF", "1B4332", "EEF7F1", "2D6A4F", "52B788", "95D5B2", "F4A261", "E76F51", "264653", "2D6A4F", "6C584C"]),
            "Figtree",
            "Figtree",
        ),
        t(
            "Cohort",
            scheme(
                "Cohort",
                ["1F2430", "FFFFFF", "2F3E46", "EEF1F3", "354F52", "52796F", "84A98C", "CAD2C5", "E07A5F", "3D405B", "354F52", "81667A"],
            ),
            "Merriweather",
            "Lato",
        ),
        t(
            "Lumen",
            scheme("Lumen", ["1A1A2E", "FFFFFF", "16213E", "F1F3F9", "0F4C75", "3282B8", "BBE1FA", "F9A826", "EE6C4D", "6A4C93", "3282B8", "6A4C93"]),
            "Inter",
            "Inter",
        ),
        t(
            "Apex",
            scheme("Apex", ["111111", "FFFFFF", "222831", "F2F2F2", "FF5722", "393E46", "00ADB5", "FFC107", "8BC34A", "9C27B0", "00ADB5", "9C27B0"]),
            "Montserrat",
            "Roboto",
        ),
        t(
            "Sage",
            scheme("Sage", ["2B2D2F", "FBFAF7", "4A5D4E", "EEF0E9", "6B8F71", "A3B18A", "DDA15E", "BC6C25", "7F5539", "588157", "6B8F71", "7F5539"]),
            "Playfair Display",
            "Lato",
        ),
        t(
            "Tidal",
            scheme("Tidal", ["0B2027", "FFFFFF", "0E3B43", "E8F4F5", "40798C", "70A9A1", "CFD7C7", "F6AE2D", "F26419", "33658A", "40798C", "86BBD8"]),
            "Nunito Sans",
            "Nunito Sans",
        ),
        t(
            "Aurora",
            scheme(
                "Aurora",
                ["FFFFFF", "0F1724", "EAF0FF", "1B2436", "5EEAD4", "A78BFA", "F472B6", "FBBF24", "60A5FA", "34D399", "5EEAD4", "A78BFA"],
            ),
            "Poppins",
            "Inter",
        ),
        t(
            "Granite",
            scheme(
                "Granite",
                ["212529", "FFFFFF", "343A40", "F1F3F5", "495057", "868E96", "1C7ED6", "F59F00", "37B24D", "E03131", "1C7ED6", "7048E8"],
            ),
            "Roboto",
            "Roboto",
        ),
        t(
            "Saffron",
            scheme(
                "Saffron",
                ["2D1E0F", "FFFDF7", "7A4100", "FFF4DE", "E09F3E", "9E2A2B", "540B0E", "335C67", "FFF3B0", "6A994E", "9E2A2B", "335C67"],
            ),
            "Playfair Display",
            "Open Sans",
        ),
        t(
            "Indigo",
            scheme(
                "Indigo",
                ["14142B", "FFFFFF", "272757", "EEEEFB", "3F37C9", "4361EE", "4CC9F0", "F72585", "7209B7", "FFB703", "4361EE", "7209B7"],
            ),
            "Inter",
            "Inter",
        ),
        t(
            "Orchid",
            scheme(
                "Orchid",
                ["2A1B2E", "FFFFFF", "5B2A5E", "F8EEF8", "9D4EDD", "C77DFF", "E0AAFF", "F15BB5", "00BBF9", "FEE440", "9D4EDD", "F15BB5"],
            ),
            "Poppins",
            "Nunito Sans",
        ),
        t(
            "Citrus",
            scheme(
                "Citrus",
                ["1E2B12", "FFFFFF", "3A5A40", "F3F9E9", "80B918", "FFBA08", "F48C06", "2B9348", "007F5F", "D00000", "2B9348", "F48C06"],
            ),
            "Figtree",
            "Lato",
        ),
        t(
            "Glacier",
            scheme(
                "Glacier",
                ["102A43", "FFFFFF", "243B53", "F0F4F8", "2680C2", "47A3F3", "9FB3C8", "F0B429", "DE911D", "3EBD93", "2680C2", "627D98"],
            ),
            "Lato",
            "Lato",
        ),
        t(
            "Terracotta",
            scheme(
                "Terracotta",
                ["2E1F1A", "FFFBF8", "6B2D1F", "F8ECE6", "C8553D", "F28F3B", "FFD5C2", "588B8B", "2D3047", "93B7BE", "C8553D", "588B8B"],
            ),
            "Merriweather",
            "Open Sans",
        ),
        t(
            "Mint",
            scheme("Mint", ["123524", "FFFFFF", "1E5F4A", "EAF8F1", "3EB489", "20A4F3", "FFB400", "FF6F59", "6A4C93", "A0C4FF", "20A4F3", "6A4C93"]),
            "Nunito Sans",
            "Nunito Sans",
        ),
        t(
            "Midnight",
            scheme(
                "Midnight",
                ["F5F7FA", "0B132B", "E6ECF5", "1C2541", "5BC0BE", "3A86FF", "FFBE0B", "FB5607", "FF006E", "8338EC", "5BC0BE", "8338EC"],
            ),
            "Montserrat",
            "Open Sans",
        ),
        t(
            "Scholar",
            scheme(
                "Scholar",
                ["1C1C1C", "FFFEFA", "3B3024", "F5EFE6", "7B2D26", "A4753B", "3E6259", "5C6F91", "9B8F7F", "2F4858", "7B2D26", "5C6F91"],
            ),
            "Caladea",
            "Carlito",
        ),
        t(
            "Summit",
            scheme(
                "Summit",
                ["1F2933", "FFFFFF", "3E4C59", "F5F7FA", "0B6E4F", "08A045", "6BBF59", "DDB771", "E3655B", "2C7DA0", "0B6E4F", "2C7DA0"],
            ),
            "Montserrat",
            "Lato",
        ),
        t(
            "Prism",
            scheme("Prism", ["202124", "FFFFFF", "3C4043", "F1F3F4", "1A73E8", "D93025", "F9AB00", "188038", "A142F4", "12B5CB", "1A73E8", "A142F4"]),
            "Roboto",
            "Roboto",
        ),
        t(
            "Cobalt",
            scheme(
                "Cobalt",
                ["0A1931", "FFFFFF", "150E56", "EEF1FA", "1E56A0", "163172", "D6E4F0", "F6C90E", "EF476F", "06D6A0", "1E56A0", "7B2869"],
            ),
            "Inter",
            "Open Sans",
        ),
        t(
            "Dune",
            scheme("Dune", ["3D2C1E", "FFFDF9", "6F4E37", "F6EEE3", "C08552", "8C5E58", "DAB49D", "5E6472", "A3B18A", "D4A373", "8C5E58", "5E6472"]),
            "Playfair Display",
            "Nunito Sans",
        ),
        t(
            "Medical Blue",
            scheme(
                "Medical Blue",
                ["14213D", "FFFFFF", "1D3461", "EDF2FA", "1F7A8C", "2A6F97", "61A5C2", "F2A541", "D1495B", "00798C", "1F7A8C", "2A6F97"],
            ),
            "Open Sans",
            "Open Sans",
        ),
        t(
            "Evidence",
            scheme(
                "Evidence",
                ["212121", "FFFFFF", "263238", "ECEFF1", "00897B", "3949AB", "FB8C00", "8E24AA", "43A047", "E53935", "3949AB", "8E24AA"],
            ),
            "Roboto",
            "Roboto",
        ),
    ]
}

/// Named colour schemes for Design ▸ Variants ▸ Colors.
pub fn builtin_color_schemes() -> Vec<ColorScheme> {
    let mut v: Vec<ColorScheme> = builtin_themes().into_iter().map(|t| t.colors).collect();
    v.push(scheme(
        "Grayscale",
        ["000000", "FFFFFF", "000000", "F8F8F8", "DDDDDD", "B2B2B2", "969696", "808080", "5F5F5F", "4D4D4D", "5F5F5F", "919191"],
    ));
    v.push(scheme("Ocean", ["000000", "FFFFFF", "13293D", "E8F1F2", "006494", "247BA0", "1B98E0", "6CC1E8", "13293D", "0B3954", "1B98E0", "6CC1E8"]));
    v.push(scheme(
        "Sunset",
        ["2B2118", "FFFFFF", "6F1A07", "FFF3E6", "FF9F1C", "FFBF69", "CB997E", "E76F51", "F4A261", "2A9D8F", "E76F51", "2A9D8F"],
    ));
    v.push(scheme(
        "Forest",
        ["1B1B1B", "FFFFFF", "283618", "FEFAE0", "606C38", "DDA15E", "BC6C25", "283618", "8A9A5B", "4F772D", "606C38", "BC6C25"],
    ));
    v.push(scheme("Berry", ["1F0A1D", "FFFFFF", "4A1942", "F7E8F3", "893168", "C6426E", "EB6A8F", "4A1942", "7D7ABC", "56A3A6", "893168", "56A3A6"]));
    v
}

/// Whether `colors` has the six accents and the hyperlink colour of a built-in theme, one of its
/// variants or a built-in colour scheme. Another deck's theme does not, whatever its name, and
/// neither does a built-in scheme whose hyperlink colour was picked by someone else.
pub(crate) fn has_builtin_accents(colors: &ColorScheme) -> bool {
    static BUILT_IN: LazyLock<Vec<ColorScheme>> =
        LazyLock::new(|| builtin_themes().iter().flat_map(theme_variants).chain(builtin_color_schemes()).collect());
    BUILT_IN.iter().any(|b| b.colors.get(4..11) == colors.colors.get(4..11))
}

/// Named font pairs for Design ▸ Variants ▸ Fonts.
pub fn builtin_font_schemes() -> Vec<FontScheme> {
    let f = |name: &str, major: &str, minor: &str| FontScheme {
        name: name.into(),
        major: FontSet { latin: major.into(), ..Default::default() },
        minor: FontSet { latin: minor.into(), ..Default::default() },
    };
    vec![
        f("Inter", "Inter", "Inter"),
        f("Classic", "Merriweather", "Open Sans"),
        f("Geometric", "Montserrat", "Lato"),
        f("Editorial", "Playfair Display", "Lato"),
        f("Humanist", "Merriweather", "Open Sans"),
        f("Friendly", "Poppins", "Nunito Sans"),
        f("Neutral", "Roboto", "Roboto"),
        f("Office Compatible", "Carlito", "Carlito"),
        f("Times / Arial", "Liberation Serif", "Liberation Sans"),
    ]
}

fn shadow(blur: f64, dist: f64, alpha: i32) -> Effects {
    Effects {
        outer_shadow: Some(Shadow {
            color: ColorRef::rgb(Rgba::BLACK).with(ColorTransform::Alpha(alpha)),
            blur,
            dist,
            dir: 90.0,
            inner: false,
            sx: 1.0,
            sy: 1.0,
            kx: 0.0,
            ky: 0.0,
            align: "b".into(),
            rotate_with_shape: false,
        }),
        ..Default::default()
    }
}

fn glow(radius: f64) -> Effects {
    Effects { glow: Some(Glow { color: ph().with(ColorTransform::Alpha(60_000)), radius }), ..Default::default() }
}

/// Named effect schemes for Design ▸ Effects. Each one replaces the theme's format scheme
/// (subtle, moderate and intense fills, lines and effects) and leaves the colour and font schemes.
pub fn builtin_format_schemes() -> Vec<FormatScheme> {
    let mut soft = default_format();
    soft.name = "Soft".into();
    soft.lines = vec![Line::solid(ph(), 0.5), Line::solid(ph(), 0.75), Line::solid(ph(), 1.0)];
    soft.effects = vec![shadow(16.0, 1.0, 18_000), shadow(12.0, 2.0, 22_000), shadow(10.0, 3.0, 28_000)];

    let mut crisp = default_format();
    crisp.name = "Crisp".into();
    crisp.fills = vec![Fill::solid(ph()), Fill::solid(ph()), Fill::solid(ph())];
    crisp.lines = vec![Line::solid(ph(), 1.0), Line::solid(ph(), 1.5), Line::solid(ph(), 2.25)];
    crisp.effects = vec![Effects::default(), Effects::default(), shadow(0.0, 2.0, 55_000)];

    let mut lift = default_format();
    lift.name = "Lift".into();
    lift.effects = vec![Effects::default(), shadow(8.0, 6.0, 28_000), shadow(12.0, 10.0, 35_000)];

    let mut glow_scheme = default_format();
    glow_scheme.name = "Glow".into();
    glow_scheme.effects = vec![Effects::default(), glow(6.0), glow(12.0)];

    let mut plain = default_format();
    plain.name = "Plain".into();
    plain.fills = vec![Fill::solid(ph()), Fill::solid(ph()), Fill::solid(ph())];
    plain.lines = vec![Line::solid(ph(), 0.75), Line::solid(ph(), 0.75), Line::solid(ph(), 0.75)];
    plain.effects = vec![Effects::default(), Effects::default(), Effects::default()];

    vec![default_format(), soft, crisp, lift, glow_scheme, plain]
}
