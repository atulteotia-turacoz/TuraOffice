//! Chart Styles and Change Colors in PPTX: the look as ordinary chart formatting, its number in
//! the chart style part, the palette in the colour part, and `c14:style` with its fallback.

use std::io::{Cursor, Read};
use std::sync::Arc;

use turappt_geom::Xfrm;
use turappt_model::chart::{Chart, ChartType};
use turappt_model::chart_style::{apply_palette, apply_style, palette_color};
use turappt_model::style::Fill;
use turappt_model::{LayoutType, Presentation, Shape, ShapeId, ShapeKind, defaults};

fn deck(c: Chart) -> Presentation {
    let mut p = defaults::new_presentation(None);
    p.slides.clear();
    let layout = defaults::layout_of_kind(&p, LayoutType::Blank).unwrap_or_default();
    let mut slide = defaults::new_slide(&mut p, layout).expect("slide");
    let id = ShapeId(p.alloc_id().expect("id"));
    slide.shapes.push(Shape {
        id,
        name: "Chart".into(),
        xfrm: Some(Xfrm::new(40.0, 40.0, 400.0, 300.0)),
        kind: ShapeKind::Chart(Box::new(c)),
        ..Default::default()
    });
    p.slides.push(Arc::new(slide));
    p
}

fn chart_of(p: &Presentation) -> Chart {
    p.slides[0].shapes.iter().find_map(|s| if let ShapeKind::Chart(c) = &s.kind { Some(c.as_ref().clone()) } else { None }).expect("a chart")
}

fn entry(bytes: &[u8], name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut f = zip.by_name(name).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

#[test]
fn a_look_and_palette_save_as_formatting_and_style_parts_and_read_back() {
    let mut c = Chart::sample(ChartType::Column);
    assert!(apply_palette(&mut c, "monochrome2"));
    assert!(apply_style(&mut c, 5));
    let bytes = turappt_pptx::export(&deck(c.clone())).expect("export");

    let chart = entry(&bytes, "ppt/charts/chart1.xml").expect("chart part");
    // The look's formatting is in the chart part, where every reader draws it from.
    assert!(chart.contains("<a:gradFill"), "{chart}");
    assert!(chart.contains(r#"<mc:Choice Requires="c14""#) && chart.contains(r#"<c14:style val="126"/>"#), "{chart}");
    assert!(chart.contains(r#"<mc:Fallback><c:style val="26"/></mc:Fallback>"#), "{chart}");
    let rels = entry(&bytes, "ppt/charts/_rels/chart1.xml.rels").expect("chart rels");
    assert!(rels.contains("relationships/chartStyle") && rels.contains("style1.xml"), "{rels}");
    assert!(rels.contains("relationships/chartColorStyle") && rels.contains("colors1.xml"), "{rels}");
    let types = entry(&bytes, "[Content_Types].xml").expect("content types");
    assert!(types.contains("application/vnd.ms-office.chartstyle+xml") && types.contains("application/vnd.ms-office.chartcolorstyle+xml"), "{types}");
    let style = entry(&bytes, "ppt/charts/style1.xml").expect("style part");
    assert!(style.contains(r#"id="9005""#) && style.contains(r#"<a:schemeClr val="phClr">"#), "{style}");
    let colors = entry(&bytes, "ppt/charts/colors1.xml").expect("colour part");
    assert!(colors.contains(r#"meth="cycle" id="15""#) && colors.contains(r#"<a:schemeClr val="accent2"/>"#), "{colors}");

    let back = chart_of(&turappt_pptx::import(&bytes).expect("import"));
    assert_eq!(back.chart_style, Some(5));
    assert_eq!(back.palette, "monochrome2");
    assert_eq!(back.style, 26);
    assert_eq!(back.series[0].fill, c.series[0].fill);
    assert_eq!(back.gridline_line, c.gridline_line);

    // Saved again unchanged, the chart keeps its parts and still reads the same.
    let again = turappt_pptx::export(&turappt_pptx::import(&bytes).expect("import")).expect("export");
    let twice = chart_of(&turappt_pptx::import(&again).expect("import"));
    assert_eq!((twice.chart_style, twice.palette.as_str()), (Some(5), "monochrome2"));
}

#[test]
fn outlines_dashes_shadows_and_backgrounds_round_trip() {
    for n in [2, 4, 9, 12] {
        let mut c = Chart::sample(ChartType::Column);
        apply_style(&mut c, n);
        let back = chart_of(&turappt_pptx::import(&turappt_pptx::export(&deck(c.clone())).expect("export")).expect("import"));
        for (a, b) in c.series.iter().zip(&back.series) {
            assert_eq!(a.fill, b.fill, "look {n}");
            assert_eq!(a.line.as_ref().map(|l| (&l.fill, l.dash.clone())), b.line.as_ref().map(|l| (&l.fill, l.dash.clone())), "look {n}");
            assert_eq!(a.shadow.is_some(), b.shadow.is_some(), "look {n}");
        }
        assert_eq!(back.gridline_line.as_ref().map(|l| l.dash.clone()), c.gridline_line.as_ref().map(|l| l.dash.clone()), "look {n}");
        assert_eq!((back.chart_fill.clone(), back.text_color.clone()), (c.chart_fill.clone(), c.text_color.clone()), "look {n}");
        assert_eq!(back.chart_style, Some(n));
    }
}

#[test]
fn a_chart_without_a_look_saves_its_palette_only() {
    let mut c = Chart::sample(ChartType::Pie);
    apply_palette(&mut c, "colorful3");
    let bytes = turappt_pptx::export(&deck(c)).expect("export");
    assert!(entry(&bytes, "ppt/charts/style1.xml").is_none());
    assert!(entry(&bytes, "ppt/charts/colors1.xml").is_some());
    let back = chart_of(&turappt_pptx::import(&bytes).expect("import"));
    assert_eq!((back.chart_style, back.palette.as_str()), (None, "colorful3"));
    let slice = &back.series[0].point_fills;
    assert_eq!(slice.first().map(|(_, f)| f.clone()), Some(Fill::solid(palette_color("colorful3", 0))));
}

/// Office 2010 and later keep the style as `c14:style` (counting from 101) over `c:style`; read
/// as such it used to come back as 102 and be written as style 48, a dark background style.
#[test]
fn office_2010_style_numbers_read_as_their_fallback() {
    let xml = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:AlternateContent><mc:Choice Requires="c14" xmlns:c14="http://schemas.microsoft.com/office/drawing/2007/8/2/chart"><c14:style val="102"/></mc:Choice><mc:Fallback><c:style val="2"/></mc:Fallback></mc:AlternateContent><c:chart><c:plotArea><c:layout/><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numLit><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numLit></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
    let c = craft_drawingml::chart::read::read_chart_xml(xml.as_bytes()).expect("chart");
    assert_eq!(c.style, 2);
    let out = String::from_utf8(craft_drawingml::chart::write::chart_xml(&craft_drawingml::chart::Chart { raw: None, ..c }).0).unwrap_or_default();
    assert!(out.contains(r#"<c14:style val="102"/>"#) && out.contains(r#"<c:style val="2"/>"#), "{out}");
}

// The style and colour parts on their own (craft-drawingml's `chart::styleparts`).
mod parts {
    use craft_drawingml::chart::styleparts::*;
    use craft_drawingml::color::{ColorTransform, SchemeSlot};
    use craft_drawingml::style::ColorRef;
    #[test]
    fn palettes_read_back_from_their_colour_parts() {
        for p in ["colorful1", "colorful2", "colorful3", "colorful4", "monochrome1", "monochrome4", "monochrome6"] {
            assert_eq!(read_color_style(&color_style_xml(p)).as_deref(), Some(p), "{p}");
        }
        // An unknown palette is written as the first one.
        assert_eq!(read_color_style(&color_style_xml("rainbow")).as_deref(), Some("colorful1"));
        // A part with colours of its own is no palette of ours.
        let rgb = format!(
            r#"<cs:colorStyle xmlns:cs="{NS_CS}" xmlns:a="{}" meth="cycle" id="10"><a:srgbClr val="FF0000"/></cs:colorStyle>"#,
            craft_drawingml::ns::NS_A
        );
        assert_eq!(read_color_style(rgb.as_bytes()), None);
    }

    #[test]
    fn palette_colours_cycle_accents_then_variations() {
        assert_eq!(palette_color("colorful1", 0), ColorRef::scheme(SchemeSlot::Accent1));
        assert_eq!(palette_color("colorful1", 6), ColorRef::scheme(SchemeSlot::Accent1).with(ColorTransform::Shade(60000)));
        assert_eq!(palette_color("colorful2", 1), ColorRef::scheme(SchemeSlot::Accent3));
        assert_eq!(palette_color("colorful4", 0), ColorRef::scheme(SchemeSlot::Accent6));
        assert_eq!(palette_color("monochrome3", 2), ColorRef::scheme(SchemeSlot::Accent3).with(ColorTransform::Tint(60000)));
        assert_eq!(palette_slots("monochrome7"), None);
        assert_eq!(palette_slots("monochrome0"), None);
    }

    #[test]
    fn style_part_lists_every_element_in_schema_order_and_reads_its_number_back() {
        let c = craft_drawingml::chart::Chart::default();
        let xml = chart_style_xml(&c, 7);
        assert_eq!(read_chart_style(&xml), Some(7));
        let names = style_entries(&xml);
        let want = [
            "axisTitle",
            "categoryAxis",
            "chartArea",
            "dataLabel",
            "dataPoint",
            "dataPoint3D",
            "dataPointLine",
            "dataPointMarker",
            "dataPointMarkerLayout",
            "dataPointWireframe",
            "dataTable",
            "downBar",
            "dropLine",
            "errorBar",
            "floor",
            "gridlineMajor",
            "gridlineMinor",
            "hiLoLine",
            "leaderLine",
            "legend",
            "plotArea",
            "plotArea3D",
            "seriesAxis",
            "seriesLine",
            "title",
            "trendline",
            "trendlineLabel",
            "upBar",
            "valueAxis",
            "wall",
        ];
        assert_eq!(names, want);
        // Another application's style id is not one of our looks.
        let theirs = format!(r#"<cs:chartStyle xmlns:cs="{NS_CS}" id="201"/>"#);
        assert_eq!(read_chart_style(theirs.as_bytes()), None);
    }
}
