//! Insert › Shapes: the gallery shows the shapes in groups and a click inserts one (PEND-07).

use egui::os::OperatingSystem;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::model::{PresetShape, ShapeKind};

#[test]
fn the_shapes_gallery_shows_its_groups_and_inserts_a_preset_shape() {
    let mut s = Session::new();
    s.new_workbook();
    let mut h = crate::common::os_harness(s, OperatingSystem::Nix);
    h.state_mut().run("ui.ribbonTab", json!({"tab": "Insert"})).unwrap();
    h.run_steps(4);
    h.get_by_label("Shapes").click();
    h.run_steps(4);
    for group in ["Lines", "Rectangles", "Basic Shapes", "Block Arrows"] {
        assert!(h.query_by_label(group).is_some(), "the gallery shows the {group} group");
    }
    // The shapes TuraExcel had before stay, in their groups.
    for shape in ["Line Arrow", "Rounded Rectangle", "Oval", "Isosceles Triangle", "Elbow Connector", "Cylinder", "Right Arrow"] {
        assert!(h.query_by_label(shape).is_some(), "the gallery offers {shape}");
    }
    h.get_by_label("Cylinder").click();
    h.run_steps(4);
    let shapes = h.state().session.doc().unwrap().wb.active().unwrap().shapes.clone();
    assert_eq!(shapes.iter().map(|x| x.kind).collect::<Vec<_>>(), [ShapeKind::Preset(PresetShape::Can)]);
    assert!(h.query_by_label("Basic Shapes").is_none(), "the gallery closes after a pick");
}
