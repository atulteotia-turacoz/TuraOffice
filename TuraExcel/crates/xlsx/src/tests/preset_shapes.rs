//! The preset shapes of Insert › Shapes (PEND-07) are saved under their DrawingML names, lines
//! with their arrowheads, and read back as the same shapes; a file's own adjustments are kept.

use std::io::Read;
use std::sync::Arc;

use turaexcel_core::CellRef;
use turaexcel_model::{Anchor, Color, PresetShape, Shape, ShapeKind, Sheet, Workbook};

use super::minimal;
use crate::{read_xlsx, write_xlsx};

fn written_drawing(wb: &Workbook) -> String {
    let bytes = write_xlsx(wb).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut drawing = String::new();
    archive.by_name("xl/drawings/drawing1.xml").unwrap().read_to_string(&mut drawing).unwrap();
    drawing
}

fn book(kinds: &[ShapeKind]) -> Workbook {
    let mut sheet = Sheet::new("Sheet1");
    for (i, kind) in kinds.iter().enumerate() {
        sheet.shapes.push(Shape {
            id: i as u32 + 1,
            kind: *kind,
            anchor: Anchor { cell: CellRef::new(i as u32 * 4, 1), width: 120.0, height: 60.0, ..Default::default() },
            fill: Color::Rgb(0x336699),
            line: Color::Rgb(0x112233),
            text: String::new(),
            format: Default::default(),
            rotation: 0.0,
            math: Default::default(),
            link: None,
            file: Default::default(),
        });
    }
    Workbook { sheets: vec![Arc::new(sheet)], ..Default::default() }
}

#[test]
fn every_preset_shape_survives_save_and_reopen() {
    let kinds: Vec<ShapeKind> = PresetShape::ALL.iter().copied().map(ShapeKind::Preset).collect();
    let wb = book(&kinds);
    let xml = written_drawing(&wb);
    for name in ["flowChartDecision", "star5", "wedgeRectCallout", "bentConnector3", "curvedConnector3", "can", "cube", "mathNotEqual"] {
        assert!(xml.contains(&format!("<a:prstGeom prst=\"{name}\">")), "{name} is saved under its preset name");
    }
    let (reopened, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    let after: Vec<ShapeKind> = reopened.sheet(0).unwrap().shapes.iter().map(|s| s.kind).collect();
    assert_eq!(after, kinds);
}

#[test]
fn connector_arrowheads_are_saved_at_the_right_ends() {
    let wb = book(&[ShapeKind::Preset(PresetShape::ElbowDoubleArrow)]);
    let xml = written_drawing(&wb);
    assert!(xml.contains("<a:headEnd type=\"triangle\"/><a:tailEnd type=\"triangle\"/>"), "{xml}");
    let wb = book(&[ShapeKind::Preset(PresetShape::CurvedArrow)]);
    let xml = written_drawing(&wb);
    assert!(xml.contains("<a:tailEnd type=\"triangle\"/>") && !xml.contains("headEnd"), "{xml}");
    let wb = book(&[ShapeKind::Preset(PresetShape::Elbow)]);
    let xml = written_drawing(&wb);
    assert!(!xml.contains("headEnd") && !xml.contains("tailEnd"), "{xml}");
}

const FROM_FILE: &str = r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
<xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>6</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>
<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="2" name="Star 1"/><xdr:cNvSpPr/></xdr:nvSpPr>
<xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="952500"/></a:xfrm><a:prstGeom prst="star5"><a:avLst><a:gd name="adj" fmla="val 30000"/></a:avLst></a:prstGeom><a:solidFill><a:srgbClr val="FFC000"/></a:solidFill></xdr:spPr>
</xdr:sp><xdr:clientData/></xdr:twoCellAnchor>
<xdr:twoCellAnchor><xdr:from><xdr:col>5</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>8</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>6</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>
<xdr:cxnSp macro=""><xdr:nvCxnSpPr><xdr:cNvPr id="3" name="Connector 2"/><xdr:cNvCxnSpPr/></xdr:nvCxnSpPr>
<xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="952500"/></a:xfrm><a:prstGeom prst="bentConnector3"><a:avLst/></a:prstGeom><a:ln w="9525"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:headEnd type="triangle"/><a:tailEnd type="arrow"/></a:ln></xdr:spPr>
</xdr:cxnSp><xdr:clientData/></xdr:twoCellAnchor>
<xdr:twoCellAnchor><xdr:from><xdr:col>9</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>12</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>6</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>
<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="4" name="Block Arrow 3"/><xdr:cNvSpPr/></xdr:nvSpPr>
<xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="952500"/></a:xfrm><a:prstGeom prst="rightArrow"><a:avLst/></a:prstGeom></xdr:spPr>
</xdr:sp><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>"#;

#[test]
fn preset_shapes_from_a_file_keep_their_adjustments() {
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#;
    let bytes = minimal(
        r#"<sheetData/><drawing r:id="rId1"/>"#,
        &[("xl/worksheets/_rels/sheet1.xml.rels", rels), ("xl/drawings/drawing1.xml", FROM_FILE)],
        "",
        "",
    );
    let (wb, _) = read_xlsx(&bytes).unwrap();
    let kinds: Vec<ShapeKind> = wb.sheet(0).unwrap().shapes.iter().map(|s| s.kind).collect();
    // A block arrow was read as a line arrow before the preset shapes.
    assert_eq!(
        kinds,
        [ShapeKind::Preset(PresetShape::Star5), ShapeKind::Preset(PresetShape::ElbowDoubleArrow), ShapeKind::Preset(PresetShape::RightArrow)]
    );
    let xml = written_drawing(&wb);
    assert!(xml.contains(r#"<a:gd name="adj" fmla="val 30000"/>"#), "the star keeps its adjustment: {xml}");
    assert!(xml.contains(r#"<a:tailEnd type="arrow"/>"#), "the connector keeps its own arrowhead: {xml}");
}
