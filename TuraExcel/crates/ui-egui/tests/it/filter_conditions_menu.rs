//! The AutoFilter dropdown's condition entries (PEND-01): Number Filters opens Custom AutoFilter,
//! whose OK filters the column; Filter by Colour lists the column's colours; Clear Filter From
//! clears the column.

use egui::{Event, Key, Modifiers, PointerButton};
use egui_kittest::kittest::Queryable;
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_ui_egui::SheetApp;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn open_menu(rows: serde_json::Value, setup: impl FnOnce(&mut Session)) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    setup(&mut session);
    session.execute("data.filter", json!({"range": "A1:A5"})).unwrap();
    session.execute("selection.set", json!({"cell": "A1"})).unwrap();
    let mut h = crate::common::builder().with_size(egui::vec2(1200.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        crate::common::app(session),
    );
    h.run_steps(4);
    key(&mut h, Key::ArrowDown, Modifiers::ALT);
    assert!(h.state().grid.filter_menu.is_some(), "Alt+Down opens the filter menu");
    h
}

fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(2);
}

fn hover(h: &mut Harness, label: &str) {
    let at = h.get_by_label(label).rect().center();
    h.input_mut().events.push(Event::PointerMoved(at));
    h.run_steps(4);
}

fn click(h: &mut Harness, label: &str) {
    let at = h.get_by_label(label).rect().center();
    h.input_mut().events.push(Event::PointerMoved(at));
    h.run_steps(1);
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(3);
}

/// Rows 2..=5: which ones the filter hides.
fn hidden(h: &Harness) -> Vec<bool> {
    let sh = h.state().session.active().unwrap().wb.active().unwrap();
    (1..=4).map(|r| sh.is_row_hidden(r)).collect()
}

#[test]
fn number_filters_greater_than_opens_custom_autofilter_and_filters() {
    let mut h = open_menu(json!([["Qty"], [5], [12], [7], [20]]), |_| {});
    hover(&mut h, "Number Filters");
    click(&mut h, "Greater Than…");
    assert!(h.state().grid.filter_menu.is_none(), "choosing an entry closes the dropdown");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name().to_string()).as_deref(), Some("customAutoFilter"));
    assert_eq!(h.state().dialog.as_ref().unwrap().values["op"], ">", "the first condition starts as the entry chosen");
    // The value box is the dialog's own; type into it through the dialog's values, as `ui.dialog.set` does.
    h.state_mut().dialog.as_mut().unwrap().values.insert("value".into(), json!("10"));
    h.run_steps(2);
    click(&mut h, "   OK   ");
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    assert_eq!(hidden(&h), [true, false, true, false], "rows above 10 stay");

    // Clear Filter From "Qty" clears the column again.
    key(&mut h, Key::ArrowDown, Modifiers::ALT);
    click(&mut h, "Clear Filter From \u{201c}Qty\u{201d}");
    assert_eq!(hidden(&h), [false, false, false, false]);
}

#[test]
fn text_columns_offer_text_filters_and_filter_by_colour() {
    let mut h = open_menu(json!([["Fruit"], ["Apple"], ["Banana"], ["Cherry"], ["Date"]]), |s| {
        s.execute("home.fillColor", json!({"range": "A3", "color": "#FFFF00"})).unwrap();
    });
    assert!(h.query_by_label("Number Filters").is_none());
    hover(&mut h, "Text Filters");
    assert!(h.query_by_label("Begins With…").is_some());
    key(&mut h, Key::Escape, Modifiers::NONE);
    key(&mut h, Key::ArrowDown, Modifiers::ALT);
    hover(&mut h, "Filter by Colour");
    assert!(h.query_by_label("Filter by Cell Colour").is_some());
    click(&mut h, "No Fill");
    assert_eq!(hidden(&h), [false, true, false, false], "only the yellow Banana row is hidden");
}
