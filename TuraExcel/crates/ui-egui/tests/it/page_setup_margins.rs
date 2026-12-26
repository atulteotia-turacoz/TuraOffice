//! Page Setup opens on the active sheet's saved margins, so OK without edits keeps them (issue #524).

use serde_json::{Value, json};
use turaexcel_engine::Session;
use turaexcel_ui_egui::SheetApp;

fn margins(app: &SheetApp) -> [f32; 6] {
    app.session.active().and_then(|d| d.wb.active()).map(|s| s.print.margins).unwrap_or_default()
}

/// Applies six custom page margins and asserts the engine stored them.
fn app_with_custom_margins() -> SheetApp {
    let mut session = Session::new();
    session.new_workbook();
    let mut app = crate::common::app(session);
    app.run("pageLayout.margins", json!({"left": 2.0, "right": 2.5, "top": 3.0, "bottom": 0.25, "header": 0.1, "footer": 0.2})).unwrap();
    assert_eq!(margins(&app), [2.0, 2.5, 3.0, 0.25, 0.1, 0.2]);
    app
}

#[test]
fn page_setup_ok_without_edits_keeps_custom_margins() {
    // Custom Margins / File > Page Setup open it bare; Print Titles opens it on the Sheet tab.
    for params in [json!({}), json!({"tab": "Sheet"})] {
        let mut app = app_with_custom_margins();
        app.open_dialog("pageSetup", params);
        let d = app.dialog.take().unwrap();
        let shown = json!({"left": 2.0, "right": 2.5, "top": 3.0, "bottom": 0.25, "header": 0.1, "footer": 0.2,
            "orientation": "portrait", "pageOrder": "downThenOver", "draft": false, "firstPageNumber": "Auto", "firstPageAuto": "Auto", "comments": "none"});
        assert_eq!(Value::Object(d.values.clone()), shown);
        app.run(d.command.unwrap(), Value::Object(d.values)).unwrap();
        assert_eq!(margins(&app), [2.0, 2.5, 3.0, 0.25, 0.1, 0.2]);
    }
}

#[test]
fn page_setup_one_edited_field_keeps_the_other_margins() {
    let mut app = app_with_custom_margins();
    app.open_dialog("pageSetup", json!({}));
    let mut d = app.dialog.take().unwrap();
    d.values.insert("left".into(), json!(1.5));
    app.run(d.command.unwrap(), Value::Object(d.values)).unwrap();
    assert_eq!(margins(&app), [1.5, 2.5, 3.0, 0.25, 0.1, 0.2]);
}

/// Page Setup's First page number box: a number sets it, Auto (or an empty box) clears it, and
/// a number out of range is refused.
#[test]
fn page_setup_sets_and_clears_the_first_page_number() {
    use egui_kittest::kittest::Queryable as _;
    let first =
        |h: &egui_kittest::Harness<'static, SheetApp>| h.state().session.active().and_then(|d| d.wb.active()).and_then(|s| s.print.first_page_number);
    let mut h = crate::support::services_harness(turaexcel_ui_egui::Services::default(), 4);
    h.state_mut().run_or_alert("file.new", json!({}));
    let submit = |h: &mut egui_kittest::Harness<'static, SheetApp>, text: &str| {
        h.state_mut().open_dialog("pageSetup", json!({}));
        h.run_steps(3);
        h.state_mut().dialog.as_mut().unwrap().values.insert("firstPageNumber".into(), json!(text));
        h.get_by_label("   OK   ").click();
        h.run_steps(3);
    };
    submit(&mut h, "5");
    assert_eq!(first(&h), Some(5));
    h.state_mut().open_dialog("pageSetup", json!({}));
    assert_eq!(h.state().dialog.as_ref().unwrap().values["firstPageNumber"], "5");
    h.state_mut().dialog = None;
    submit(&mut h, "auto");
    assert_eq!(first(&h), None);
    submit(&mut h, "7");
    submit(&mut h, " ");
    assert_eq!(first(&h), None);
    h.state_mut().message = None;
    submit(&mut h, "0");
    assert_eq!(first(&h), None, "out of range is refused");
}
