//! Header and footer pictures (`&G`): read from the sheet's `<legacyDrawingHF>` VML drawing into
//! the model, and written from it as Excel writes them.

use std::sync::Arc;

use turaexcel_model::{HfPage, HfPicture, Sheet, Workbook};

use super::passthrough_tests::{HF_VML, LOGO, SIGNATURE, Unpacked, attr_of, header_picture_package_with, sheet_part};
use crate::{read_xlsx, write_xlsx};

#[test]
fn header_and_footer_pictures_are_read_into_the_sheet_and_written_back_from_it() {
    let (wb, rep) = read_xlsx(&header_picture_package_with(HF_VML)).unwrap();
    assert!(!rep.warnings.iter().any(|w| w.contains("header and footer")), "{:?}", rep.warnings);
    let sheet = wb.sheet(0).unwrap();
    let places: Vec<(HfPage, bool, u8)> = sheet.print.hf_pictures.iter().map(|p| (p.page, p.footer, p.section)).collect();
    assert_eq!(places, [(HfPage::Odd, false, 0), (HfPage::Odd, true, 1)]);
    let looks: Vec<(f32, f32, &str)> = sheet.print.hf_pictures.iter().map(|p| (p.width, p.height, p.title.as_str())).collect();
    assert_eq!(looks, [(120.0, 40.0, "logo"), (80.0, 20.0, "signature")]);
    let data: Vec<&[u8]> = sheet.print.hf_pictures.iter().map(|p| p.data.as_slice()).collect();
    assert_eq!(data, [LOGO, SIGNATURE]);
    assert!(sheet.preserved.as_ref().is_none_or(|p| !p.elements.iter().any(|e| e.slot == "legacyDrawingHF")), "not kept as well");

    let saved = write_xlsx(&wb).unwrap();
    let u = Unpacked::new(&saved);
    u.assert_valid();
    let part = sheet_part(&u, "Invoice");
    let sx = u.text(&part);
    let (ty, vml_part) = u.target(&part, &attr_of(&sx, "legacyDrawingHF", "r:id"));
    assert!(ty.ends_with("/vmlDrawing"), "{ty}");
    // CT_Worksheet: legacyDrawing, then legacyDrawingHF.
    assert!(sx.find("<legacyDrawing ").unwrap() < sx.find("<legacyDrawingHF ").unwrap(), "{sx}");
    let vml = u.text(&vml_part);
    for t in [r#"<v:shape id="LH""#, "width:120pt;height:40pt", r#"o:title="logo""#, r#"<v:shape id="CF""#, "width:80pt;height:20pt"] {
        assert!(vml.contains(t), "{t} in {vml}");
    }
    let images: Vec<Vec<u8>> = u.rels(&vml_part).into_iter().map(|r| u.parts[&r.2].clone()).collect();
    assert_eq!(images, [LOGO.to_vec(), SIGNATURE.to_vec()]);
    // Its shape numbers are in a block of its own, not the notes'.
    let notes = u.text(&u.target(&part, &attr_of(&sx, "legacyDrawing", "r:id")).1);
    let block = |x: &str| attr_of(&x[x.find("<o:idmap").unwrap()..], "o:idmap", "data");
    assert_ne!(block(&vml), block(&notes));

    let (back, rep) = read_xlsx(&saved).unwrap();
    assert!(rep.warnings.is_empty(), "{:?}", rep.warnings);
    assert_eq!(back.sheet(0).unwrap().print.hf_pictures, sheet.print.hf_pictures);
}

#[test]
fn first_and_even_page_pictures_keep_their_pair() {
    let pic = |page, footer, section, data: &[u8]| HfPicture {
        page,
        footer,
        section,
        data: Arc::new(data.to_vec()),
        mime: "image/png".into(),
        width: 36.5,
        height: 18.0,
        title: "mark".into(),
    };
    let mut sheet = Sheet::new("Report");
    sheet.print.different_first = true;
    sheet.print.different_odd_even = true;
    sheet.print.first_header = "&R&G".into();
    sheet.print.even_footer = "&L&G".into();
    sheet.print.hf_pictures = vec![pic(HfPage::First, false, 2, LOGO), pic(HfPage::Even, true, 0, SIGNATURE)];
    let wb = Workbook { sheets: vec![Arc::new(sheet.clone())], ..Default::default() };
    let saved = write_xlsx(&wb).unwrap();
    let u = Unpacked::new(&saved);
    u.assert_valid();
    let part = sheet_part(&u, "Report");
    let vml = u.text(&u.target(&part, &attr_of(&u.text(&part), "legacyDrawingHF", "r:id")).1);
    assert!(vml.contains(r#"id="RHFIRST""#) && vml.contains(r#"id="LFEVEN""#) && vml.contains("width:36.5pt"), "{vml}");
    let (back, _) = read_xlsx(&saved).unwrap();
    assert_eq!(back.sheet(0).unwrap().print.hf_pictures, sheet.print.hf_pictures);
}
