//! A slicer on a PivotTable: clicking one of its tiles filters the report.

use egui::{Event, Modifiers, PointerButton};
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::core::{CellRef, Value};
use turaexcel_engine::model::{ObjKind, ObjRef};
use turaexcel_ui_egui::{chartview, grid::Geo};

#[test]
fn clicking_a_pivot_slicer_tile_filters_the_report() {
    let mut session = Session::new();
    session.new_workbook();
    session
        .execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales"], ["East", 100], ["West", 80], ["North", 30], ["East", 5]]}))
        .unwrap();
    // Report at D3: D4 East, D5 North, D6 West, D7 Grand Total.
    session
        .execute("insert.pivotTable", json!({"source": "Sheet1!A1:B5", "destination": "Sheet1!D3", "rows": ["Region"], "values": ["Sales"]}))
        .unwrap();
    let r = session.execute("insert.slicer", json!({"pivot": "PivotTable1", "column": "Region", "at": "H3", "width": 140, "height": 140})).unwrap();
    let id = r["slicer"].as_u64().unwrap() as u32;
    session.execute("selection.set", json!({"cell": "A10"})).unwrap();
    let mut h = crate::support::stepped_harness(session);

    // The tiles are the field's items in order: East, North, West.
    let tile = {
        let app = h.state();
        let sh = app.session.active().unwrap().wb.active().unwrap();
        let geo = Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll);
        let r = chartview::object_rect(&geo, sh, ObjRef::new(ObjKind::Slicer, id)).unwrap();
        chartview::slicer_layout(r, geo.z, 3, 1).tiles[1]
    };
    let pos = tile.center();
    h.input_mut().events.push(Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    assert_eq!(sh.value(CellRef::parse("D4").unwrap()).display(), "North");
    assert_eq!(sh.value(CellRef::parse("E4").unwrap()), Value::Number(30.0));
    assert_eq!(sh.value(CellRef::parse("D5").unwrap()).display(), "Grand Total");
}
