//! A chart sheet: its tab shows the chart filling the window, always selected, so the chart tabs
//! act on it; Move Chart takes it back onto a worksheet.

use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::model::{ObjKind, ObjRef};
use turaexcel_ui_egui::SheetApp;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> (Harness, u32) {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Month", "Sales"], ["Jan", 10], ["Feb", 30]]})).unwrap();
    session.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    let id = session.execute("insert.chartSheet", json!({})).unwrap()["chart"].as_u64().unwrap() as u32;
    let mut h = crate::support::harness(session, 4);
    h.run_steps(2);
    (h, id)
}

fn names(h: &Harness) -> Vec<String> {
    h.state().session.active().unwrap().wb.sheets.iter().map(|s| s.name.clone()).collect()
}

#[test]
fn the_chart_sheet_shows_its_chart_selected_and_move_chart_puts_it_on_a_worksheet() {
    let (mut h, id) = harness();
    assert_eq!(names(&h), ["Chart1", "Sheet1"]);
    assert_eq!(h.state().selected_object, Some(ObjRef::new(ObjKind::Chart, id)), "the chart sheet's chart is selected");
    h.state_mut().ui.ribbon_tab = "Chart Design".into();
    h.run_steps(2);
    assert_eq!(h.state().ui.ribbon_tab, "Chart Design");
    assert!(h.query_by_label("Delete Chart").is_none(), "a chart sheet's chart goes with its sheet");
    h.get_by_label("Move Chart").click();
    h.run_steps(2);
    assert!(h.query_by_label("New Sheet").is_none(), "already on a chart sheet");
    h.get_by_label("Sheet1").click();
    h.run_steps(2);
    assert_eq!(names(&h), ["Sheet1"]);
    let wb = &h.state().session.active().unwrap().wb;
    assert_eq!(wb.sheet(0).unwrap().charts.iter().map(|c| c.id).collect::<Vec<_>>(), [id]);
}

#[test]
fn ctrl_page_down_leaves_the_chart_sheet() {
    let (mut h, _) = harness();
    let cmd = if cfg!(target_os = "macos") { Modifiers::MAC_CMD | Modifiers::COMMAND } else { Modifiers::CTRL | Modifiers::COMMAND };
    h.input_mut().events.push(Event::Key { key: Key::PageDown, physical_key: None, pressed: true, repeat: false, modifiers: cmd });
    h.run_steps(2);
    assert_eq!(h.state().session.active().unwrap().wb.active_sheet(), 1);
}
