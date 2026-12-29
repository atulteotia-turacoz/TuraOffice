//! Icons of TuraExcel's icon set are saved as custom geometry, so other applications show the
//! picture, and read back as the same icons (PEND-07). They used to be saved as a filled rectangle
//! with the icon's name as its text.

use std::io::Read;
use std::sync::Arc;

use turaexcel_model::{Anchor, Color, Shape, ShapeKind, Sheet, Workbook};

use crate::{read_xlsx, write_xlsx};

fn icon_book(names: &[&str]) -> Workbook {
    let mut sheet = Sheet::new("Sheet1");
    for (i, name) in names.iter().enumerate() {
        sheet.shapes.push(Shape {
            id: i as u32 + 1,
            kind: ShapeKind::Icon,
            anchor: Anchor { width: 48.0, height: 48.0, ..Default::default() },
            fill: Color::Rgb(0x2E75B6),
            line: Color::Auto,
            text: (*name).into(),
            format: Default::default(),
            rotation: 0.0,
            math: Default::default(),
            link: None,
            file: Default::default(),
        });
    }
    Workbook { sheets: vec![Arc::new(sheet)], ..Default::default() }
}

fn drawing(bytes: &[u8]) -> String {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    archive.by_name("xl/drawings/drawing1.xml").unwrap().read_to_string(&mut xml).unwrap();
    xml
}

#[test]
fn icons_are_saved_as_their_drawing_and_read_back() {
    let wb = icon_book(&["heart", "target", "rocket"]);
    let bytes = write_xlsx(&wb).unwrap();
    let xml = drawing(&bytes);
    assert_eq!(xml.matches("<a:custGeom>").count(), 3, "{xml}");
    assert!(xml.contains("name=\"Icon: heart\""), "{xml}");
    assert!(xml.contains("<a:srgbClr val=\"2E75B6\"/>"));
    assert!(!xml.contains("<a:t>heart</a:t>") && !xml.contains("txBody"), "the name is not written as text: {xml}");
    assert!(!xml.contains("prstGeom"), "no box under the drawing");
    // The target's rings: one path per piece, a hole as a second closed figure in it.
    assert!(xml.matches("<a:close/>").count() > 3);
    let (back, _) = read_xlsx(&bytes).unwrap();
    let shapes = &back.sheet(0).unwrap().shapes;
    let read: Vec<(ShapeKind, &str, Color)> = shapes.iter().map(|s| (s.kind, s.text.as_str(), s.fill)).collect();
    assert_eq!(
        read,
        [
            (ShapeKind::Icon, "heart", Color::Rgb(0x2E75B6)),
            (ShapeKind::Icon, "target", Color::Rgb(0x2E75B6)),
            (ShapeKind::Icon, "rocket", Color::Rgb(0x2E75B6))
        ]
    );
    // Saved again, the icons stay icons.
    let again = drawing(&write_xlsx(&back).unwrap());
    assert_eq!(again.matches("<a:custGeom>").count(), 3);
}
