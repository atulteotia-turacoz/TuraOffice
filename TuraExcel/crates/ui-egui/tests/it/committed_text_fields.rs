//! Text fields over workbook values (chart titles, table name) keep what the user types until they commit it.

use egui::{Event, Key, Modifiers, accesskit::Role};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_ui_egui::SheetApp;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(session: Session) -> Harness {
    crate::support::harness(session, 4)
}

fn session() -> Session {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Qty"], ["a", 1], ["b", 2]]})).unwrap();
    session
}

/// Clicks the field, replaces its text with `text` and presses Enter.
fn retype(h: &mut Harness, field: egui::Rect, text: &str) {
    h.input_mut().events.push(Event::PointerMoved(field.center()));
    h.run_steps(1);
    h.get_all_by_role(Role::TextInput).find(|n| n.rect() == field).unwrap().click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(1);
    // One keystroke per frame, as a person types: each must survive the next frame.
    for c in text.chars() {
        h.input_mut().events.push(Event::Text(c.to_string()));
        h.run_steps(2);
    }
    h.key_press(Key::Enter);
    h.run_steps(2);
}

#[test]
/// Editing the Format Chart title field sets the chart title.
fn typing_a_chart_title_in_format_chart_area_sets_it() {
    let mut session = session();
    session.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    let chart = session.execute("insert.chart", json!({"type": "column", "at": "D3"})).unwrap();
    let id = chart["chart"].as_u64().unwrap() as u32;
    let mut h = harness(session);
    h.state_mut().select_object_id(Some(id));
    h.state_mut().grid.pane = Some("formatChart".into());
    h.run_steps(2);
    h.get_by_role_and_label(Role::DisclosureTriangle, "Chart Title").click();
    h.run_steps(2);
    // The pane sits on the right; the formula bar and name box are further left.
    let field = h.get_all_by_role(Role::TextInput).map(|n| n.rect()).find(|r| r.left() > 850.0).unwrap();
    retype(&mut h, field, "Sales");
    let title = h.state().session.active().unwrap().wb.active().unwrap().charts.iter().find(|c| c.id == id).unwrap().title.clone();
    assert_eq!(title.as_deref(), Some("Sales"));
}

#[test]
fn typing_a_table_name_on_the_table_design_tab_renames_the_table() {
    let mut session = session();
    session.execute("insert.table", json!({"range": "A1:B3", "header": true})).unwrap();
    session.execute("selection.set", json!({"range": "A2"})).unwrap();
    let mut h = harness(session);
    h.state_mut().ui.ribbon_tab = "Table Design".into();
    h.run_steps(2);
    let label = h.get_by_label("Table Name:").rect();
    let below_label = |r: &egui::Rect| r.top() >= label.bottom() - 2.0 && (r.left() - label.left()).abs() < 20.0;
    let field = h.get_all_by_role(Role::TextInput).map(|n| n.rect()).find(below_label).unwrap();
    retype(&mut h, field, "Sales");
    let name = h.state().session.active().unwrap().wb.active().unwrap().tables[0].name.clone();
    assert_eq!(name, "Sales");
}

#[test]
/// Format Chart › Axis Options: the value axis minimum, maximum and major unit fields fix the
/// axis; emptying a field makes it automatic again.
fn typing_axis_bounds_in_format_chart_fixes_the_value_axis() {
    let mut session = session();
    session.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    let chart = session.execute("insert.chart", json!({"type": "column", "at": "D3"})).unwrap();
    let id = chart["chart"].as_u64().unwrap() as u32;
    let mut h = harness(session);
    h.state_mut().select_object_id(Some(id));
    h.state_mut().grid.pane = Some("formatChart".into());
    h.run_steps(2);
    h.get_by_role_and_label(Role::DisclosureTriangle, "Axis Options").click();
    h.run_steps(2);
    let field_beside = |h: &Harness, label: &str| {
        let l = h.get_by_label(label).rect();
        h.get_all_by_role(Role::TextInput).map(|n| n.rect()).find(|r| r.left() > l.left() && (r.center().y - l.center().y).abs() < 8.0).unwrap()
    };
    let axes = |h: &Harness| h.state().session.active().unwrap().wb.active().unwrap().charts.iter().find(|c| c.id == id).unwrap().axes.clone();
    let field = field_beside(&h, "Value axis maximum:");
    retype(&mut h, field, "5");
    let field = field_beside(&h, "Value axis major unit:");
    retype(&mut h, field, "0.5");
    assert_eq!((axes(&h).value.max, axes(&h).value.major), (Some(5.0), Some(0.5)));
    let field = field_beside(&h, "Value axis maximum:");
    h.input_mut().events.push(Event::PointerMoved(field.center()));
    h.run_steps(1);
    h.get_all_by_role(Role::TextInput).find(|n| n.rect() == field).unwrap().click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.run_steps(1);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(axes(&h).value.max, None, "an emptied box is automatic");
}

#[test]
/// Format Chart › Axis Options: a logarithmic base, reverse order and the crossing; Series ›
/// Format Data Series: the line width.
fn axis_scale_and_series_format_fields_in_format_chart() {
    let mut session = session();
    session.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    let chart = session.execute("insert.chart", json!({"type": "line", "at": "D3"})).unwrap();
    let id = chart["chart"].as_u64().unwrap() as u32;
    let mut h = harness(session);
    h.state_mut().select_object_id(Some(id));
    h.state_mut().grid.pane = Some("formatChart".into());
    h.run_steps(2);
    h.get_by_role_and_label(Role::DisclosureTriangle, "Axis Options").click();
    h.run_steps(2);
    let field_beside = |h: &Harness, label: &str| {
        let l = h.get_by_label(label).rect();
        h.get_all_by_role(Role::TextInput).map(|n| n.rect()).find(|r| r.left() > l.left() && (r.center().y - l.center().y).abs() < 8.0).unwrap()
    };
    let chart = |h: &Harness| h.state().session.active().unwrap().wb.active().unwrap().charts.iter().find(|c| c.id == id).unwrap().clone();
    let field = field_beside(&h, "Logarithmic scale base:");
    retype(&mut h, field, "10");
    let field = field_beside(&h, "Horizontal axis crosses at:");
    retype(&mut h, field, "2");
    h.get_by_label("Values in reverse order").click();
    h.run_steps(2);
    h.get_by_label("Categories in reverse order").click();
    h.run_steps(2);
    let a = chart(&h).axes;
    assert_eq!(
        (a.value.log_base, a.value.cross, a.value.reverse, a.category_reverse),
        (Some(10.0), Some(turaexcel_engine::model::AxisCross::At(2.0)), true, true)
    );
    h.get_by_role_and_label(Role::DisclosureTriangle, "Axis Options").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::DisclosureTriangle, "Series").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::DisclosureTriangle, "Format Data Series").click();
    h.run_steps(2);
    let field = field_beside(&h, "Line width (pt):");
    retype(&mut h, field, "3");
    assert_eq!(chart(&h).series[0].format.shape.line_width, Some(3.0));
}
