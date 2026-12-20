//! A chart's style and colour parts (`cs:chartStyle`, `cs:colorStyle`), as Office 2013 and later
//! keep them beside the chart part. The chart part itself carries the formatting that is drawn;
//! these record the look and the colour palette the chart was given, and what an application
//! applies to elements added later. The content here is written from the chart's own formatting.

use craft_xml::{El, Local, Writer};

use crate::chart::Chart;
use crate::color::{ColorTransform, SchemeSlot};
use crate::style::{ColorBase, ColorRef, Fill, Line};
use crate::write as dml;

/// The chart style namespace (both parts).
pub const NS_CS: &str = "http://schemas.microsoft.com/office/drawing/2012/chartStyle";
/// Content type of a chart style part.
pub const CT_CHART_STYLE: &str = "application/vnd.ms-office.chartstyle+xml";
/// Content type of a chart colour style part.
pub const CT_CHART_COLORS: &str = "application/vnd.ms-office.chartcolorstyle+xml";
/// Relationship type from a chart to its style part.
pub const RT_CHART_STYLE: &str = "http://schemas.microsoft.com/office/2011/relationships/chartStyle";
/// Relationship type from a chart to its colour style part.
pub const RT_CHART_COLORS: &str = "http://schemas.microsoft.com/office/2011/relationships/chartColorStyle";

/// `cs:chartStyle/@id` of the app's own looks: look `n` is written as `STYLE_ID_BASE + n`, a range
/// apart from the ids of other applications' built-in styles.
pub const STYLE_ID_BASE: u32 = 9000;
/// The most looks the app numbers.
pub const MAX_STYLE: u32 = 99;

/// The theme accents of a colour palette (`colorful1`…`colorful4`, `monochrome1`…`monochrome6`),
/// in the order series take them; `None` for a name that is not a palette.
pub fn palette_slots(palette: &str) -> Option<Vec<SchemeSlot>> {
    use SchemeSlot::{Accent1, Accent2, Accent3, Accent4, Accent5, Accent6};
    let all = [Accent1, Accent2, Accent3, Accent4, Accent5, Accent6];
    Some(match palette {
        "colorful1" => all.to_vec(),
        "colorful2" => vec![Accent1, Accent3, Accent5],
        "colorful3" => vec![Accent2, Accent4, Accent6],
        "colorful4" => all.iter().rev().copied().collect(),
        p => {
            let n: usize = p.strip_prefix("monochrome")?.parse().ok()?;
            vec![*all.get(n.checked_sub(1)?)?]
        }
    })
}

/// The colour variations a palette steps through once each of its accents has been used (the
/// first is the accent itself).
pub fn palette_variations() -> [Vec<ColorTransform>; 7] {
    [
        vec![],
        vec![ColorTransform::Shade(60000)],
        vec![ColorTransform::Tint(60000)],
        vec![ColorTransform::Shade(80000)],
        vec![ColorTransform::Tint(80000)],
        vec![ColorTransform::Shade(40000)],
        vec![ColorTransform::Tint(40000)],
    ]
}

/// The colour palette `palette` gives series or point `i`: its accents in turn, each round of
/// them in the next variation (`meth="cycle"`). An unknown palette is `colorful1`.
pub fn palette_color(palette: &str, i: usize) -> ColorRef {
    let slots = palette_slots(palette).unwrap_or_else(|| palette_slots("colorful1").unwrap_or_default());
    let n = slots.len().max(1);
    let slot = slots.get(i % n).copied().unwrap_or(SchemeSlot::Accent1);
    let vars = palette_variations();
    let mut c = ColorRef::scheme(slot);
    for m in vars[(i / n) % vars.len()].iter().cloned() {
        c = c.with(m);
    }
    c
}

/// The colour style part for `palette`: its accents and variations. The `id` is the palette's
/// place among Office's palettes (10–13 the colourful ones, 14–19 one accent each).
pub fn color_style_xml(palette: &str) -> Vec<u8> {
    let key = if palette_slots(palette).is_some() { palette } else { "colorful1" };
    let id = match key {
        "colorful1" => 10,
        "colorful2" => 11,
        "colorful3" => 12,
        "colorful4" => 13,
        p => 13 + p.strip_prefix("monochrome").and_then(|n| n.parse::<u32>().ok()).unwrap_or(1),
    };
    let mut w = Writer::document();
    w.tag("cs:colorStyle").attr("xmlns:cs", NS_CS).attr("xmlns:a", crate::ns::NS_A).attr("meth", "cycle").attr("id", id).open();
    for slot in palette_slots(key).unwrap_or_default() {
        dml::color(&mut w, &ColorRef::scheme(slot));
    }
    for v in palette_variations() {
        if v.is_empty() {
            w.empty("cs:variation", &[]);
            continue;
        }
        w.open("cs:variation", &[]);
        for m in v {
            if let Some(val) = m.value() {
                w.tag(&format!("a:{}", m.xml_name())).attr("val", val).empty();
            }
        }
        w.close();
    }
    w.close();
    w.into_bytes()
}

/// The palette a colour style part describes, from its colours: every accent in order (or one
/// in three, or backwards), or a single accent. `None` for any other part.
pub fn read_color_style(bytes: &[u8]) -> Option<String> {
    let root = crate::xmlx::parse(bytes).ok()?;
    if !root.is(Local("colorStyle")) {
        return None;
    }
    let slots: Vec<SchemeSlot> =
        root.elements().filter(|e| e.is(Local("schemeClr"))).filter_map(|e| e.attr_local("val").and_then(SchemeSlot::from_xml)).collect();
    let others = root.elements().any(|e| matches!(e.local(), "srgbClr" | "sysClr" | "prstClr" | "hslClr" | "scrgbClr"));
    if others || slots.is_empty() {
        return None;
    }
    let keys = [
        "colorful1",
        "colorful2",
        "colorful3",
        "colorful4",
        "monochrome1",
        "monochrome2",
        "monochrome3",
        "monochrome4",
        "monochrome5",
        "monochrome6",
    ];
    keys.iter().find(|k| palette_slots(k).as_deref() == Some(slots.as_slice())).map(|k| k.to_string())
}

/// The look number of a chart style part written by [`chart_style_xml`] (its id less
/// [`STYLE_ID_BASE`]); `None` for another application's style.
pub fn read_chart_style(bytes: &[u8]) -> Option<u32> {
    let root = crate::xmlx::parse(bytes).ok()?;
    if !root.is(Local("chartStyle")) {
        return None;
    }
    let id: u32 = root.attr_local("id")?.parse().ok()?;
    id.checked_sub(STYLE_ID_BASE).filter(|n| (1..=MAX_STYLE).contains(n))
}

/// `c` with the series colour as `phClr` (keeping its transforms), as a style part writes it.
fn placeholder(c: &ColorRef) -> ColorRef {
    match c.base {
        ColorBase::Scheme { .. } => ColorRef { base: ColorBase::Scheme { slot: SchemeSlot::PhClr }, mods: c.mods.clone() },
        _ => c.clone(),
    }
}

fn placeholder_fill(f: &Fill) -> Fill {
    match f {
        Fill::Solid { color } => Fill::Solid { color: placeholder(color) },
        Fill::Gradient(g) => {
            let mut g = g.clone();
            for s in &mut g.stops {
                s.color = placeholder(&s.color);
            }
            Fill::Gradient(g)
        }
        other => other.clone(),
    }
}

fn placeholder_line(l: &Line) -> Line {
    Line { fill: l.fill.as_ref().map(placeholder_fill), ..l.clone() }
}

/// The colour PowerPoint gives chart text without its own: the text colour at 65 %, plus 35 %.
fn default_text() -> ColorRef {
    ColorRef::scheme(SchemeSlot::Tx1).with(ColorTransform::LumMod(65000)).with(ColorTransform::LumOff(35000))
}

/// What one `cs:StyleEntry` carries beyond its references.
#[derive(Default)]
struct Entry<'a> {
    /// `fillRef idx="1"` with the automatic series colour (data points).
    series: bool,
    fill: Option<Fill>,
    line: Option<Line>,
    shadow: Option<&'a crate::style::Shadow>,
    /// Text size in hundredths of a point (`defRPr/@sz`).
    size: Option<u32>,
}

fn entry(w: &mut Writer, tag: &str, text: &ColorRef, e: Entry<'_>) {
    w.open(tag, &[]);
    w.tag("cs:lnRef").attr("idx", 0).empty();
    if e.series {
        w.tag("cs:fillRef").attr("idx", 1).open();
        w.tag("cs:styleClr").attr("val", "auto").empty();
        w.close();
    } else {
        w.tag("cs:fillRef").attr("idx", 0).empty();
    }
    w.tag("cs:effectRef").attr("idx", 0).empty();
    w.tag("cs:fontRef").attr("idx", "minor").open();
    dml::color(w, text);
    w.close();
    if e.fill.is_some() || e.line.is_some() || e.shadow.is_some() {
        w.open("cs:spPr", &[]);
        if let Some(f) = &e.fill {
            match f {
                Fill::None => w.empty("a:noFill", &[]),
                Fill::Solid { color } => dml::solid(w, color),
                Fill::Gradient(g) if !g.stops.is_empty() => dml::gradient(w, g),
                _ => {}
            }
        }
        if let Some(l) = &e.line {
            w.tag("a:ln").attr_opt("w", l.width.map(dml::emu_pos)).open();
            match &l.fill {
                Some(Fill::None) => w.empty("a:noFill", &[]),
                Some(Fill::Solid { color }) => dml::solid(w, color),
                _ => {}
            }
            if let Some(crate::style::Dash::Preset { name }) = &l.dash
                && crate::style::Dash::PRESETS.contains(&name.as_str())
            {
                w.tag("a:prstDash").attr("val", name).empty();
            }
            w.close();
        }
        if let Some(s) = e.shadow {
            dml::effects(w, &crate::style::Effects { outer_shadow: Some(s.clone()), ..Default::default() });
        }
        w.close();
    }
    if let Some(sz) = e.size {
        w.tag("cs:defRPr").attr("sz", sz).empty();
    }
    w.close();
}

/// The chart style part for a chart given look `n` (see [`STYLE_ID_BASE`]): every element the
/// schema lists, the data points with the first series' fill, outline and shadow in the
/// automatic series colour, and the chart area, plot area, gridlines and text as the chart has them.
pub fn chart_style_xml(c: &Chart, n: u32) -> Vec<u8> {
    let text = c.text_color.clone().unwrap_or_else(default_text);
    let first = c.series.first();
    let point_fill = first.and_then(|s| s.fill.as_ref().or_else(|| s.point_fills.first().map(|(_, f)| f))).map(placeholder_fill);
    let point_line = first.and_then(|s| s.line.as_ref()).map(placeholder_line);
    let shadow = first.and_then(|s| s.shadow.as_ref());
    let grid = c.gridline_line.clone().unwrap_or_else(|| Line {
        fill: Some(Fill::Solid { color: ColorRef::scheme(SchemeSlot::Tx1).with(ColorTransform::LumMod(15000)).with(ColorTransform::LumOff(85000)) }),
        width: Some(0.75),
        ..Default::default()
    });
    let mut w = Writer::document();
    w.tag("cs:chartStyle").attr("xmlns:cs", NS_CS).attr("xmlns:a", crate::ns::NS_A).attr("id", STYLE_ID_BASE + n.clamp(1, MAX_STYLE)).open();
    let small = Some(1197);
    entry(&mut w, "cs:axisTitle", &text, Entry { size: Some(1330), ..Default::default() });
    entry(&mut w, "cs:categoryAxis", &text, Entry { size: small, ..Default::default() });
    entry(&mut w, "cs:chartArea", &text, Entry { fill: c.chart_fill.clone(), line: c.chart_line.clone(), size: Some(1330), ..Default::default() });
    entry(&mut w, "cs:dataLabel", &text, Entry { size: small, ..Default::default() });
    entry(&mut w, "cs:dataPoint", &text, Entry { series: true, fill: point_fill.clone(), line: point_line.clone(), shadow, size: None });
    entry(&mut w, "cs:dataPoint3D", &text, Entry { series: true, fill: point_fill.clone(), line: point_line.clone(), shadow, size: None });
    entry(&mut w, "cs:dataPointLine", &text, Entry { series: true, line: point_line.clone(), shadow, ..Default::default() });
    entry(&mut w, "cs:dataPointMarker", &text, Entry { series: true, fill: point_fill.clone(), line: point_line.clone(), ..Default::default() });
    w.tag("cs:dataPointMarkerLayout").attr("symbol", "circle").attr("size", 5).empty();
    entry(&mut w, "cs:dataPointWireframe", &text, Entry { series: true, line: point_line, ..Default::default() });
    entry(&mut w, "cs:dataTable", &text, Entry { size: small, ..Default::default() });
    for tag in ["cs:downBar", "cs:dropLine", "cs:errorBar", "cs:floor"] {
        entry(&mut w, tag, &text, Entry::default());
    }
    entry(&mut w, "cs:gridlineMajor", &text, Entry { line: Some(grid), ..Default::default() });
    for tag in ["cs:gridlineMinor", "cs:hiLoLine", "cs:leaderLine"] {
        entry(&mut w, tag, &text, Entry::default());
    }
    entry(&mut w, "cs:legend", &text, Entry { size: small, ..Default::default() });
    entry(&mut w, "cs:plotArea", &text, Entry { fill: c.plot_fill.clone(), ..Default::default() });
    for tag in ["cs:plotArea3D", "cs:seriesAxis", "cs:seriesLine"] {
        entry(&mut w, tag, &text, Entry::default());
    }
    entry(&mut w, "cs:title", &text, Entry { size: Some(1862), ..Default::default() });
    entry(&mut w, "cs:trendline", &text, Entry::default());
    entry(&mut w, "cs:trendlineLabel", &text, Entry { size: small, ..Default::default() });
    entry(&mut w, "cs:upBar", &text, Entry::default());
    entry(&mut w, "cs:valueAxis", &text, Entry { size: small, ..Default::default() });
    entry(&mut w, "cs:wall", &text, Entry::default());
    w.close();
    w.into_bytes()
}

/// The element names of a chart style part, in order (for tests).
pub fn style_entries(bytes: &[u8]) -> Vec<String> {
    crate::xmlx::parse(bytes).map(|root: El| root.elements().map(|e| e.local().to_string()).collect()).unwrap_or_default()
}
