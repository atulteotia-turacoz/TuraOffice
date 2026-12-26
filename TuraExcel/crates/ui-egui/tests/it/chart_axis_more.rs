//! Format Chart: display units, minor units and gridlines, and a line chart's up/down bars, drop
//! lines and high-low lines.

use egui::{Event, Key, Modifiers, accesskit::Role};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::model::{Chart, DisplayUnits, LineExtras};
use turaexcel_ui_egui::SheetApp;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> (Harness, u32) {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Month", "Open", "Close"], ["Jan", 10, 20], ["Feb", 30, 15]]})).unwrap();
    session.execute("selection.set", json!({"range": "A1:C3"})).unwrap();
    let id = session.execute("insert.chart", json!({"type": "line", "at": "E3"})).unwrap()["chart"].as_u64().unwrap() as u32;
    let mut h = crate::support::harness(session, 4);
    h.state_mut().select_object_id(Some(id));
    h.state_mut().grid.pane = Some("formatChart".into());
    h.run_steps(2);
    (h, id)
}

fn chart(h: &Harness, id: u32) -> Chart {
    h.state().session.active().unwrap().wb.active().unwrap().charts.iter().find(|c| c.id == id).unwrap().clone()
}

#[test]
/// Lines and Up/Down Bars: the check boxes turn each on and off.
fn the_lines_and_bars_section_turns_on_up_down_bars_drop_lines_and_high_low_lines() {
    let (mut h, id) = harness();
    h.get_by_role_and_label(Role::DisclosureTriangle, "Lines and Up/Down Bars").click();
    h.run_steps(2);
    for label in ["Up/down bars", "Drop lines", "High-low lines"] {
        h.get_by_label(label).click();
        h.run_steps(2);
    }
    assert_eq!(chart(&h, id).axes.lines, LineExtras { up_down_bars: Some(150), drop_lines: true, high_low_lines: true });
    h.get_by_label("Drop lines").click();
    h.run_steps(2);
    assert!(!chart(&h, id).axes.lines.drop_lines);
}

#[test]
/// Axis Options: the display units drop-down, the minor unit box and the minor gridlines box.
fn axis_options_set_display_units_minor_unit_and_minor_gridlines() {
    let (mut h, id) = harness();
    h.get_by_role_and_label(Role::DisclosureTriangle, "Axis Options").click();
    h.run_steps(2);
    let label = h.get_by_label("Value axis minor unit:").rect();
    let field = h
        .get_all_by_role(Role::TextInput)
        .map(|n| n.rect())
        .find(|r| r.left() > label.left() && (r.center().y - label.center().y).abs() < 8.0)
        .unwrap();
    h.input_mut().events.push(Event::PointerMoved(field.center()));
    h.run_steps(1);
    h.get_all_by_role(Role::TextInput).find(|n| n.rect() == field).unwrap().click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.input_mut().events.push(Event::Text("2".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(chart(&h, id).axes.value_minor, Some(2.0));
    h.get_by_label("Minor gridlines").click();
    h.run_steps(2);
    assert!(chart(&h, id).axes.minor_gridlines);
    let units = h.get_by_label("Display units:").rect();
    let combo = h
        .get_all_by_role(Role::ComboBox)
        .map(|n| n.rect())
        .find(|r| r.left() > units.left() && (r.center().y - units.center().y).abs() < 8.0)
        .unwrap();
    h.get_all_by_role(Role::ComboBox).find(|n| n.rect() == combo).unwrap().click();
    h.run_steps(2);
    h.get_by_label("Thousands").click();
    h.run_steps(2);
    assert_eq!(chart(&h, id).axes.display_units, Some(DisplayUnits::Thousands));
}
