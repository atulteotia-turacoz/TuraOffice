//! Chart Styles and Change Colors: the app's own numbered looks for a chart, and its colour
//! palettes. A look is applied as ordinary chart formatting (series fills, outlines and shadows,
//! the chart and plot area, gridlines, data labels and text colour), so it draws and saves as any
//! formatted chart does; the look's number and the palette are kept beside it.

use craft_drawingml::chart::styleparts;
use turappt_color::{ColorTransform, SchemeSlot};

use crate::chart::{Chart, ChartType, Series};
use crate::style::{ColorRef, Dash, Fill, Gradient, GradientShape, GradientStop, Line, Shadow};

/// The colour palettes of Change Colors: four of several accents, then one per accent.
pub const PALETTES: [(&str, &str); 10] = [
    ("colorful1", "Colorful Palette 1"),
    ("colorful2", "Colorful Palette 2"),
    ("colorful3", "Colorful Palette 3"),
    ("colorful4", "Colorful Palette 4"),
    ("monochrome1", "Monochromatic Palette 1"),
    ("monochrome2", "Monochromatic Palette 2"),
    ("monochrome3", "Monochromatic Palette 3"),
    ("monochrome4", "Monochromatic Palette 4"),
    ("monochrome5", "Monochromatic Palette 5"),
    ("monochrome6", "Monochromatic Palette 6"),
];

/// Whether `key` names one of [`PALETTES`].
pub fn is_palette(key: &str) -> bool {
    PALETTES.iter().any(|(k, _)| *k == key)
}

/// The theme accents a palette uses, in series order (the swatches of its menu row).
pub fn palette_slots(key: &str) -> Vec<SchemeSlot> {
    styleparts::palette_slots(key).unwrap_or_default()
}

/// The colour palette `palette` gives series (or, in a chart coloured by point, point) `i`: its
/// accents in turn, then each again a shade darker or a tint lighter. An unknown palette is the
/// first colourful one.
pub fn palette_color(palette: &str, i: usize) -> ColorRef {
    let c = styleparts::palette_color(palette, i);
    let slot = match c.base {
        craft_drawingml::style::ColorBase::Scheme { slot } => slot,
        _ => SchemeSlot::Accent1,
    };
    c.mods.into_iter().fold(ColorRef::scheme(slot), ColorRef::with)
}

/// The looks of the Chart Styles gallery, numbered from 1.
pub const STYLES: [(u32, &str); 14] = [
    (1, "Plain"),
    (2, "White Outline"),
    (3, "Dark Outline"),
    (4, "Shadow"),
    (5, "Gradient"),
    (6, "Soft Tint"),
    (7, "Hollow"),
    (8, "Data Labels"),
    (9, "Dashed Gridlines"),
    (10, "Fine Grid"),
    (11, "Shaded Plot Area"),
    (12, "Dark"),
    (13, "Dark Gradient"),
    (14, "Tinted Background"),
];

/// How a look fills a series' bars, areas or slices.
#[derive(Clone, Copy, PartialEq)]
enum Body {
    Solid,
    Gradient,
    Tint,
    Hollow,
}

/// How a look outlines them.
#[derive(Clone, Copy, PartialEq)]
enum Edge {
    None,
    White,
    Darker,
    Same,
}

#[derive(Clone, Copy, PartialEq)]
enum Grid {
    Light,
    Off,
    Dashed,
    Fine,
    White,
    OnDark,
}

#[derive(Clone, Copy, PartialEq)]
enum Ground {
    Clear,
    Dark,
    Tinted,
    ShadedPlot,
}

struct Look {
    body: Body,
    edge: Edge,
    shadow: bool,
    labels: bool,
    grid: Grid,
    ground: Ground,
}

fn look(n: u32) -> Option<Look> {
    let plain = Look { body: Body::Solid, edge: Edge::None, shadow: false, labels: false, grid: Grid::Light, ground: Ground::Clear };
    Some(match n {
        1 => plain,
        2 => Look { edge: Edge::White, ..plain },
        3 => Look { edge: Edge::Darker, ..plain },
        4 => Look { shadow: true, ..plain },
        5 => Look { body: Body::Gradient, ..plain },
        6 => Look { body: Body::Tint, edge: Edge::Same, ..plain },
        7 => Look { body: Body::Hollow, edge: Edge::Same, ..plain },
        8 => Look { labels: true, grid: Grid::Off, ..plain },
        9 => Look { grid: Grid::Dashed, ..plain },
        10 => Look { grid: Grid::Fine, ..plain },
        11 => Look { grid: Grid::White, ground: Ground::ShadedPlot, ..plain },
        12 => Look { grid: Grid::OnDark, ground: Ground::Dark, ..plain },
        13 => Look { body: Body::Gradient, grid: Grid::OnDark, ground: Ground::Dark, ..plain },
        14 => Look { edge: Edge::White, ground: Ground::Tinted, ..plain },
        _ => return None,
    })
}

/// What a series draws, for applying a look.
#[derive(Clone, Copy, PartialEq)]
enum Family {
    /// Bars, columns, areas and filled radars: a filled body with an outline.
    Filled,
    /// Lines, scatter points, radar lines and stock series: a stroke.
    Stroke,
}

fn family(k: ChartType) -> Family {
    match k {
        ChartType::Line
        | ChartType::LineMarkers
        | ChartType::StackedLine
        | ChartType::Scatter
        | ChartType::Radar
        | ChartType::Stock
        | ChartType::Surface => Family::Stroke,
        _ => Family::Filled,
    }
}

fn scheme(slot: SchemeSlot) -> ColorRef {
    ColorRef::scheme(slot)
}

fn with_mods(c: &ColorRef, mods: &[ColorTransform]) -> ColorRef {
    mods.iter().cloned().fold(c.clone(), ColorRef::with)
}

/// The fill a look gives a body coloured `c`.
fn body_fill(body: Body, c: &ColorRef) -> Fill {
    match body {
        Body::Solid => Fill::solid(c.clone()),
        Body::Tint => Fill::solid(with_mods(c, &[ColorTransform::Tint(45000)])),
        Body::Hollow => Fill::None,
        Body::Gradient => Fill::Gradient(Gradient {
            stops: vec![
                GradientStop { pos: 0.0, color: with_mods(c, &[ColorTransform::Tint(55000)]) },
                GradientStop { pos: 0.6, color: c.clone() },
                GradientStop { pos: 1.0, color: with_mods(c, &[ColorTransform::Shade(70000)]) },
            ],
            shape: GradientShape::Linear { angle: 90.0, scaled: true },
            flip: None,
            rotate_with_shape: true,
            tile: [0.0; 4],
        }),
    }
}

/// The outline a look gives a body coloured `c`.
fn body_line(edge: Edge, c: &ColorRef) -> Option<Line> {
    match edge {
        Edge::None => None,
        Edge::White => Some(Line::solid(scheme(SchemeSlot::Bg1), 1.0)),
        Edge::Darker => Some(Line::solid(with_mods(c, &[ColorTransform::Shade(50000)]), 1.0)),
        Edge::Same => Some(Line::solid(c.clone(), 1.5)),
    }
}

/// The soft drop shadow of the Shadow look.
fn drop_shadow() -> Shadow {
    Shadow {
        color: scheme(SchemeSlot::Tx1).with(ColorTransform::Alpha(40000)),
        blur: 4.0,
        dist: 2.0,
        dir: 45.0,
        inner: false,
        sx: 1.0,
        sy: 1.0,
        kx: 0.0,
        ky: 0.0,
        align: "tl".into(),
        rotate_with_shape: false,
    }
}

/// Series `i`'s formatting under `l`, coloured from `palette`.
fn style_series(s: &mut Series, i: usize, kind: ChartType, by_point: usize, palette: &str, l: &Look) {
    let c = palette_color(palette, i);
    s.data_labels = None;
    s.shadow = l.shadow.then(drop_shadow);
    match family(kind) {
        Family::Stroke => {
            let (width, dash) = match (l.body, l.edge) {
                (Body::Hollow, _) => (1.5, Some(Dash::Preset { name: "dash".into() })),
                (_, Edge::Darker) => (3.0, None),
                (Body::Tint, _) => (2.25, None),
                _ => (2.25, None),
            };
            let colour = if l.body == Body::Tint { with_mods(&c, &[ColorTransform::Tint(70000)]) } else { c };
            s.fill = None;
            s.line = Some(Line { dash, ..Line::solid(colour, width) });
            s.point_fills.clear();
        }
        Family::Filled => {
            if by_point > 0 {
                // Coloured by point (pie slices, or one series that varies its colours): each point
                // takes the palette's next colour.
                s.fill = None;
                s.point_fills = (0..by_point).map(|p| (p, body_fill(l.body, &palette_color(palette, p)))).collect();
                let edge = if l.edge == Edge::None && matches!(kind, ChartType::Pie | ChartType::Doughnut) { Edge::White } else { l.edge };
                s.line = body_line(edge, &scheme(SchemeSlot::Tx1).with(ColorTransform::LumMod(65000)).with(ColorTransform::LumOff(35000)))
                    .map(|line| if l.edge == Edge::Same { Line::solid(scheme(SchemeSlot::Bg1), 1.5) } else { line });
            } else {
                s.fill = Some(body_fill(l.body, &c));
                s.line = body_line(l.edge, &c);
                s.point_fills.clear();
            }
        }
    }
}

/// How many points of each series take their own colour: a pie's or doughnut's categories, or
/// those of a single series that varies its colours by point; 0 otherwise.
fn points_by_colour(c: &Chart) -> usize {
    let one = c.series.len() == 1;
    let pie = matches!(c.kind, ChartType::Pie | ChartType::Doughnut);
    if pie || (one && c.vary_colors && !matches!(c.kind, ChartType::Waterfall)) {
        c.categories.len().max(c.series.iter().map(|s| s.values.len()).max().unwrap_or(0))
    } else {
        0
    }
}

/// Apply look `n` of [`STYLES`] with the chart's palette. `false` (and nothing changed) for a
/// number that is not one.
pub fn apply_style(c: &mut Chart, n: u32) -> bool {
    let Some(l) = look(n) else { return false };
    let palette = if is_palette(&c.palette) { c.palette.clone() } else { "colorful1".to_string() };
    let by_point = points_by_colour(c);
    let kinds: Vec<ChartType> = c.series.iter().map(|s| c.series_kind(s)).collect();
    for (i, (s, kind)) in c.series.iter_mut().zip(kinds).enumerate() {
        style_series(s, i, kind, if matches!(family(kind), Family::Filled) { by_point } else { 0 }, &palette, &l);
    }
    let text_grey = scheme(SchemeSlot::Tx1).with(ColorTransform::LumMod(15000)).with(ColorTransform::LumOff(85000));
    let (chart_fill, text) = match l.ground {
        Ground::Dark => (
            Some(Fill::solid(scheme(SchemeSlot::Tx1).with(ColorTransform::LumMod(85000)).with(ColorTransform::LumOff(15000)))),
            Some(scheme(SchemeSlot::Bg1)),
        ),
        Ground::Tinted => {
            (Some(Fill::solid(scheme(SchemeSlot::Accent1).with(ColorTransform::LumMod(20000)).with(ColorTransform::LumOff(80000)))), None)
        }
        Ground::Clear | Ground::ShadedPlot => (None, None),
    };
    c.chart_fill = chart_fill;
    c.chart_line = None;
    c.text_color = text;
    c.legend_entries.iter_mut().for_each(|e| e.color = None);
    c.plot_fill = (l.ground == Ground::ShadedPlot).then(|| Fill::solid(scheme(SchemeSlot::Bg1).with(ColorTransform::LumMod(95000))));
    c.gridlines = l.grid != Grid::Off;
    c.minor_gridlines = l.grid == Grid::Fine;
    c.gridline_line = match l.grid {
        Grid::Off => None,
        Grid::Light | Grid::Fine => Some(Line::solid(text_grey, 0.75)),
        Grid::Dashed => Some(Line { dash: Some(Dash::Preset { name: "dash".into() }), ..Line::solid(text_grey, 0.75) }),
        Grid::White => Some(Line::solid(scheme(SchemeSlot::Bg1), 1.0)),
        Grid::OnDark => Some(Line::solid(scheme(SchemeSlot::Bg1).with(ColorTransform::LumMod(50000)), 0.75)),
    };
    c.data_labels = l.labels;
    c.y_hidden = l.labels;
    // The nearest Office 2007 style for readers without style parts: plain, outlined, with effects
    // or on a dark background.
    c.style = match n {
        12 | 13 => 42,
        4 | 5 => 26,
        2 | 3 | 6 | 7 | 14 => 10,
        _ => 2,
    };
    c.chart_style = Some(n);
    c.raw = None;
    true
}

/// Change Colors: colour the chart from `palette`. A chart with a look keeps it in the new
/// colours; otherwise each series' (or point's) solid fill, or a line series' line, takes the
/// palette's colour and the rest of its formatting stays. `false` for an unknown palette.
pub fn apply_palette(c: &mut Chart, palette: &str) -> bool {
    if !is_palette(palette) {
        return false;
    }
    c.palette = palette.to_string();
    if let Some(n) = c.chart_style
        && apply_style(c, n)
    {
        return true;
    }
    let by_point = points_by_colour(c);
    let kinds: Vec<ChartType> = c.series.iter().map(|s| c.series_kind(s)).collect();
    for (i, (s, kind)) in c.series.iter_mut().zip(kinds).enumerate() {
        let col = palette_color(palette, i);
        match family(kind) {
            Family::Stroke => {
                let mut line = s.line.clone().unwrap_or_else(|| Line { width: Some(2.25), ..Default::default() });
                if matches!(line.fill, None | Some(Fill::Solid { .. })) {
                    line.fill = Some(Fill::solid(col));
                }
                s.line = Some(line);
            }
            Family::Filled if by_point > 0 => {
                s.fill = None;
                let mut fills: Vec<(usize, Fill)> = (0..by_point).map(|p| (p, Fill::solid(palette_color(palette, p)))).collect();
                // A point's own fill that is not a plain colour (a pattern, a gradient, none) stays.
                for (p, f) in fills.iter_mut() {
                    if let Some((_, own)) = s.point_fills.iter().find(|(q, _)| q == p)
                        && !matches!(own, Fill::Solid { .. })
                    {
                        *f = own.clone();
                    }
                }
                s.point_fills = fills;
            }
            Family::Filled => {
                if matches!(s.fill, None | Some(Fill::Solid { .. })) {
                    s.fill = Some(Fill::solid(col));
                }
            }
        }
    }
    c.raw = None;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column() -> Chart {
        Chart::sample(ChartType::Column)
    }

    #[test]
    fn every_look_applies_and_records_its_number() {
        for (n, _) in STYLES {
            let mut c = column();
            assert!(apply_style(&mut c, n), "look {n}");
            assert_eq!(c.chart_style, Some(n));
            assert!(c.raw.is_none());
            assert!((1..=48).contains(&c.style));
        }
        let mut c = column();
        assert!(!apply_style(&mut c, 0) && !apply_style(&mut c, 15));
        assert_eq!(c, column(), "an unknown look changes nothing");
    }

    #[test]
    fn looks_set_concrete_formatting() {
        let mut c = column();
        apply_style(&mut c, 5);
        assert!(matches!(c.series[0].fill, Some(Fill::Gradient(_))));
        apply_style(&mut c, 4);
        assert!(c.series.iter().all(|s| s.shadow.is_some() && matches!(s.fill, Some(Fill::Solid { .. }))));
        apply_style(&mut c, 7);
        assert_eq!(c.series[1].fill, Some(Fill::None));
        assert_eq!(c.series[1].line.as_ref().and_then(|l| l.fill.clone()), Some(Fill::solid(palette_color("colorful1", 1))));
        apply_style(&mut c, 8);
        assert!(c.data_labels && !c.gridlines && c.y_hidden);
        apply_style(&mut c, 9);
        assert!(matches!(c.gridline_line.as_ref().and_then(|l| l.dash.clone()), Some(Dash::Preset { .. })));
        assert!(!c.data_labels && !c.y_hidden, "the next look takes the labels away again");
        apply_style(&mut c, 12);
        assert!(c.chart_fill.is_some() && c.text_color.is_some());
        apply_style(&mut c, 1);
        assert!(c.chart_fill.is_none() && c.text_color.is_none() && c.series.iter().all(|s| s.shadow.is_none() && s.line.is_none()));
    }

    #[test]
    fn pies_colour_each_slice_and_lines_their_strokes() {
        let mut p = Chart::sample(ChartType::Pie);
        apply_style(&mut p, 2);
        let s = &p.series[0];
        assert_eq!(s.point_fills.len(), 4);
        assert_eq!(s.point_fills[2].1, Fill::solid(palette_color("colorful1", 2)));
        let mut l = Chart::sample(ChartType::Line);
        apply_style(&mut l, 7);
        let line = l.series[0].line.clone().unwrap_or_default();
        assert!(line.dash.is_some() && l.series[0].fill.is_none());
    }

    #[test]
    fn change_colors_recolours_with_or_without_a_look() {
        let mut c = column();
        assert!(apply_palette(&mut c, "monochrome3"));
        assert_eq!(c.series[0].fill, Some(Fill::solid(scheme(SchemeSlot::Accent3))));
        assert_eq!(c.series[1].fill, Some(Fill::solid(scheme(SchemeSlot::Accent3).with(ColorTransform::Shade(60000)))));
        assert_eq!(c.chart_style, None);
        apply_style(&mut c, 5);
        assert!(apply_palette(&mut c, "colorful2"));
        let Some(Fill::Gradient(g)) = &c.series[1].fill else { panic!("a gradient") };
        assert_eq!(g.stops[1].color, scheme(SchemeSlot::Accent3), "the look stays in the new colours");
        assert!(!apply_palette(&mut c, "rainbow"));
        assert_eq!(c.palette, "colorful2");
    }

    #[test]
    fn a_pattern_fill_survives_change_colors_without_a_look() {
        let mut c = column();
        let pattern =
            Fill::Pattern(crate::style::PatternFill { preset: "ltUpDiag".into(), fg: scheme(SchemeSlot::Accent2), bg: scheme(SchemeSlot::Bg1) });
        c.series[0].fill = Some(pattern.clone());
        apply_palette(&mut c, "colorful3");
        assert_eq!(c.series[0].fill, Some(pattern));
        assert_eq!(c.series[1].fill, Some(Fill::solid(scheme(SchemeSlot::Accent4))));
    }
}
