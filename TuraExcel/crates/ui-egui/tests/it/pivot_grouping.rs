//! Generate GetPivotData (clicking a PivotTable value cell while typing a formula inserts
//! GETPIVOTDATA) and Group / Ungroup from a report label's cell menu.

use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::core::CellRef;
use turaexcel_ui_egui::{SheetApp, grid::Geo};

fn harness() -> egui_kittest::Harness<'static, SheetApp> {
    let mut session = Session::new();
    session.new_workbook();
    session
        .execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales"], ["East", 100], ["West", 80], ["North", 30], ["East", 5]]}))
        .unwrap();
    // Report at D3: D4 East, D5 North, D6 West; E4 East's Sum of Sales.
    session
        .execute("insert.pivotTable", json!({"source": "Sheet1!A1:B5", "destination": "Sheet1!D3", "rows": ["Region"], "values": ["Sales"]}))
        .unwrap();
    session.execute("selection.set", json!({"cell": "H10"})).unwrap();
    crate::support::stepped_harness(session)
}

fn center(h: &egui_kittest::Harness<'_, SheetApp>, cell: &str) -> Pos2 {
    let app = h.state();
    let sheet = app.session.active().unwrap().wb.active().unwrap();
    let geo = Geo::new(sheet, app.grid.rect.unwrap(), app.view().scroll);
    geo.cell_rect(sheet, CellRef::parse(cell).unwrap()).center()
}

fn click(h: &mut egui_kittest::Harness<'_, SheetApp>, cell: &str, button: PointerButton) {
    let pos = center(h, cell);
    h.input_mut().events.push(Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
}

fn editor_text(h: &egui_kittest::Harness<'_, SheetApp>) -> String {
    h.state().editor.as_ref().map(|e| e.text.clone()).unwrap_or_default()
}

#[test]
fn clicking_a_value_cell_while_typing_a_formula_inserts_getpivotdata() {
    let mut h = harness();
    h.state_mut().begin_edit(Some("=".into()), false);
    h.run_steps(2);
    click(&mut h, "E4", PointerButton::Primary);
    assert_eq!(editor_text(&h), "=GETPIVOTDATA(\"Sales\",$D$3,\"Region\",\"East\")");
    assert!(h.state_mut().commit_edit(0, 0, false, false));
    h.run_steps(2);
    let v = h.state().session.active().unwrap().wb.active().unwrap().value(CellRef::parse("H10").unwrap());
    assert_eq!(v.display(), "105");
    // With the option off, the click inserts a plain reference.
    h.state_mut().run_or_alert("options.generateGetPivotData", json!({"on": false}));
    h.state_mut().session.execute("selection.set", json!({"cell": "H11"})).unwrap();
    h.state_mut().begin_edit(Some("=".into()), false);
    h.run_steps(2);
    click(&mut h, "E4", PointerButton::Primary);
    assert_eq!(editor_text(&h), "=E4");
}

#[test]
fn group_and_ungroup_from_a_labels_cell_menu() {
    let mut h = harness();
    // East and North selected: Group puts them in Group1 of a new Region2 field.
    h.state_mut().session.execute("selection.set", json!({"range": "D4:D5"})).unwrap();
    h.run_steps(2);
    let pos = center(&h, "D4");
    h.input_mut().events.push(Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
    assert!(h.state().grid.context_menu.is_some());
    h.get_by_label("Group…").click();
    h.run_steps(2);
    let pt = h.state().session.active().unwrap().wb.active().unwrap().pivots[0].clone();
    assert_eq!(pt.group_fields.len(), 1, "{pt:?}");
    assert_eq!(pt.group_fields[0].groups[0].items, ["East", "North"]);
    // The group's own label: Ungroup dissolves it and removes the field.
    h.state_mut().session.execute("selection.set", json!({"cell": "D4"})).unwrap();
    h.run_steps(2);
    click(&mut h, "D4", PointerButton::Secondary);
    h.get_by_label("Ungroup").click();
    h.run_steps(2);
    let pt = h.state().session.active().unwrap().wb.active().unwrap().pivots[0].clone();
    assert!(pt.group_fields.is_empty());
    assert_eq!(pt.rows.len(), 1);
}
