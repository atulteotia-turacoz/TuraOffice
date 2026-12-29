//! Insert › Icons: the gallery shows the icon set in categories, a search narrows it, and a click
//! inserts the icon (PEND-07).

use egui::Event;
use egui::os::OperatingSystem;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::model::ShapeKind;

#[test]
fn the_icon_gallery_searches_and_inserts() {
    let mut s = Session::new();
    s.new_workbook();
    let mut h = crate::common::os_harness(s, OperatingSystem::Nix);
    h.state_mut().run("ui.ribbonTab", json!({"tab": "Insert"})).unwrap();
    h.run_steps(4);
    h.get_by_label("Icons").click();
    h.run_steps(4);
    assert!(h.query_by_label("Interface").is_some() && h.query_by_label("Arrows").is_some(), "the gallery shows its categories");
    assert!(h.query_by_label("heart").is_some());
    // The search narrows the gallery to the icons whose names or keywords match.
    h.get_by_label("Search icons").click();
    h.run_steps(2);
    for c in "plane".chars() {
        h.input_mut().events.push(Event::Text(c.to_string()));
    }
    h.run_steps(4);
    assert!(h.query_by_label("heart").is_none(), "the search hides the others");
    assert!(h.query_by_label("send").is_some(), "keywords count: the paper plane");
    h.get_by_label("airplane").click();
    h.run_steps(4);
    let shapes = h.state().session.doc().unwrap().wb.active().unwrap().shapes.clone();
    assert_eq!(shapes.iter().map(|x| (x.kind, x.text.as_str())).collect::<Vec<_>>(), [(ShapeKind::Icon, "airplane")]);
    assert!(h.query_by_label("Search icons").is_none(), "the gallery closes after a pick");
}
