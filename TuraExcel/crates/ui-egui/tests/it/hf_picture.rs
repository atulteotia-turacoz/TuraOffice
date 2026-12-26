//! Header & Footer › Picture: the picture dialog for the section being edited puts the picture in
//! at the caret, and Page Layout view draws it.

use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::kittest::Queryable;
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_ui_egui::SheetApp;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn fixture() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    session.execute("pageLayout.headerFooter", json!({"header": "&LLeft"})).unwrap();
    session.execute("view.pageLayout", json!({})).unwrap();
    crate::common::harness_with(
        crate::common::builder().with_size(vec2(1200.0, 900.0)).with_step_dt(1.0 / 60.0).with_os(egui::os::OperatingSystem::Mac),
        crate::common::app(session),
        4,
    )
}

fn png() -> String {
    let mut out = std::io::Cursor::new(vec![]);
    image::RgbaImage::from_pixel(48, 24, image::Rgba([20, 90, 200, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    turaexcel_engine::io::base64_encode(&out.into_inner())
}

#[test]
fn the_picture_button_puts_a_picture_in_the_section_being_edited_at_the_caret() {
    let mut h = fixture();
    turaexcel_ui_egui::paper_view::start_editing(h.state_mut());
    h.run_steps(4);
    h.input_mut().events.push(Event::Text("Logo ".into()));
    h.run_steps(2);
    h.get_by_label("Picture").click();
    h.run_steps(3);
    {
        let d = h.state_mut().dialog.as_mut().expect("the picture dialog opens");
        assert_eq!((d.title.as_str(), d.command), ("Insert Picture", Some("pageLayout.headerPicture")));
        assert_eq!((d.values["part"].clone(), d.values["section"].clone(), d.values["at"].clone()), (json!("header"), json!("center"), json!(5)));
        d.values.insert("base64".into(), json!(png()));
        d.values.remove("path");
    }
    h.run_steps(1);
    h.input_mut().events.push(Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    assert!(h.state().dialog.is_none());
    let print = h.state().session.doc().unwrap().wb.active().unwrap().print.clone();
    assert_eq!(print.header, "&LLeft&CLogo &G", "typed text kept, the picture code at the caret");
    assert_eq!((print.hf_pictures.len(), print.hf_pictures[0].width, print.hf_pictures[0].height), (1, 36.0, 18.0));
    // Drawn on the page (and again on later frames from its texture).
    h.run_steps(4);
}
