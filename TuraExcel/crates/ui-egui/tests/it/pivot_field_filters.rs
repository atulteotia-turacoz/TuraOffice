//! The PivotTable field menu's Label, Date and Value Filters dialogs run `pivot.fieldFilter`.

use serde_json::{Value as Json, json};
use turaexcel_ui_egui::SheetApp;
use turaexcel_ui_egui::control::{Outcome, handle};

fn control(h: &mut egui_kittest::Harness<'static, SheetApp>, method: &str, params: Json) -> Json {
    let ctx = h.ctx.clone();
    match handle(h.state_mut(), &ctx, method, &params) {
        Outcome::Done(v) => v,
        Outcome::Screenshot { .. } => json!(null),
    }
}

fn pivot(h: &mut egui_kittest::Harness<'static, SheetApp>) {
    let app = h.state_mut();
    let rows = json!([["Region", "Sales"], ["East", 400], ["West", 300], ["North", 100]]);
    app.run("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    app.run("selection.set", json!({"range": "A1"})).unwrap();
    app.run("insert.pivotTable", json!({})).unwrap();
    app.run("pivot.addField", json!({"field": "Region", "area": "rows"})).unwrap();
    app.run("pivot.addField", json!({"field": "Sales", "area": "values"})).unwrap();
}

fn grand_total(h: &egui_kittest::Harness<'static, SheetApp>) -> f64 {
    let doc = h.state().session.active().unwrap();
    let sh = doc.wb.active().unwrap();
    let r = sh.pivots.last().unwrap().last_range.unwrap();
    sh.value(turaexcel_engine::core::CellRef::new(r.end.row, r.end.col)).as_f64().unwrap()
}

#[test]
fn the_value_filter_dialog_keeps_the_top_items() {
    let mut h = crate::support::blank_harness(6);
    pivot(&mut h);
    h.state_mut().open_dialog("pivotValueFilter", json!({"pivot": "PivotTable1", "field": "Region", "measure": "Sum of Sales"}));
    h.run_steps(4);
    control(&mut h, "ui.dialog.set", json!({"field": "type", "value": "top10"}));
    control(&mut h, "ui.dialog.set", json!({"field": "value", "value": "2"}));
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(grand_total(&h), 700.0);
}

#[test]
fn the_label_filter_dialog_filters_by_caption() {
    let mut h = crate::support::blank_harness(6);
    pivot(&mut h);
    h.state_mut().open_dialog("pivotLabelFilter", json!({"pivot": "PivotTable1", "field": "Region"}));
    h.run_steps(4);
    control(&mut h, "ui.dialog.set", json!({"field": "type", "value": "captionEndsWith"}));
    control(&mut h, "ui.dialog.set", json!({"field": "value", "value": "st"}));
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(grand_total(&h), 700.0, "East and West end with st");
}
