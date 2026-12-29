//! Insert › Symbol: the dialog picks any character by its code or from Special Characters and
//! inserts it through `insert.symbol`; the recently used symbols follow (PEND-07).

use egui::Event;
use egui::os::OperatingSystem;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::core::CellRef;

type Harness = egui_kittest::Harness<'static, turaexcel_ui_egui::SheetApp>;

fn a1(h: &Harness) -> String {
    h.state().session.doc().unwrap().wb.active().unwrap().cell(CellRef::new(0, 0)).map(|c| c.input_text()).unwrap_or_default()
}

#[test]
fn the_symbol_dialog_inserts_by_code_and_from_special_characters() {
    let mut s = Session::new();
    s.new_workbook();
    // Wide enough that the Symbols group, at the end of the Insert tab, is on screen.
    let builder = crate::common::builder().with_os(OperatingSystem::Nix).with_size(egui::vec2(2000.0, 900.0));
    let mut h = crate::common::harness_with(builder, crate::common::app(s), 4);
    h.state_mut().run("ui.ribbonTab", json!({"tab": "Insert"})).unwrap();
    h.run_steps(4);
    h.get_by_label("Symbol").click();
    h.run_steps(4);
    h.get_by_label("More Symbols...").click();
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("symbol"));
    for part in ["Symbols", "Special Characters", "Recently used symbols:", "Character code:"] {
        assert!(h.query_by_label(part).is_some(), "the dialog shows {part}");
    }
    // A character code picks the character; Insert puts it in the active cell.
    h.get_by_label("Character code").click();
    h.run_steps(2);
    for c in "00A9".chars() {
        h.input_mut().events.push(Event::Text(c.to_string()));
    }
    h.run_steps(3);
    assert!(h.query_by_label("Copyright Sign (U+00A9)").is_some(), "the name line names the character");
    h.get_by_label("Insert Symbol").click();
    h.run_steps(3);
    assert_eq!(a1(&h), "©");
    assert!(h.state().dialog.is_some(), "the dialog stays open for the next symbol, as Excel's does");
    // Special Characters: the em dash.
    h.get_by_label("Special Characters").click();
    h.run_steps(3);
    h.get_by_label("Em Dash").click();
    h.run_steps(2);
    h.get_by_label("Insert Symbol").click();
    h.run_steps(3);
    assert_eq!(a1(&h), "©—");
    assert!(h.state().session.journal.iter().filter(|(id, _)| id == "insert.symbol").count() == 2);
    // Close; the gallery now offers the last symbols first.
    h.get_by_label("Close").click();
    h.run_steps(3);
    assert!(h.state().dialog.is_none());
    h.get_by_label("Symbol").click();
    h.run_steps(4);
    assert!(h.query_by_label("Insert —").is_some() || h.query_by_label("—").is_some(), "the em dash is among the recently used symbols");
}
