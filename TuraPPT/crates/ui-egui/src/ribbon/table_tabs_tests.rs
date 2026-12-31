//! The table's contextual tabs, Table Design and Table Layout under a "Table Tools" header: they
//! come up for a new table, a clicked cell, a table read from a .pptx and a table in a
//! placeholder, and carry PowerPoint's groups.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use turappt_engine::Session;
use turappt_model::{ShapeId, ShapeKind};

use super::{TABLE_DESIGN_TAB, TABLE_LAYOUT_TAB, contextual};
use crate::{Services, SlideApp};

fn harness(session: Session) -> Harness<'static, SlideApp> {
    let mut h = crate::test_harness::harness_with(
        session,
        Services::default(),
        Harness::builder().with_size(egui::vec2(1600.0, 900.0)).with_step_dt(1.0 / 60.0),
        |_| {},
    );
    h.run_steps(3);
    h
}

fn table_tabs_show(h: &Harness<'_, SlideApp>) -> bool {
    let tabs = contextual(h.state());
    tabs.contains(&TABLE_DESIGN_TAB) && tabs.contains(&TABLE_LAYOUT_TAB)
}

fn blank() -> Session {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    s
}

fn table_id(h: &Harness<'_, SlideApp>) -> ShapeId {
    h.state().session.active().unwrap().shapes().iter().find(|x| matches!(x.kind, ShapeKind::Table(_))).unwrap().id
}

/// Insert › Table leaves the new table selected and brings Table Design to the front, as
/// PowerPoint does; before, the tabs appeared but the ribbon stayed on Insert.
#[test]
fn a_new_table_brings_up_table_design_at_once() {
    let mut h = harness(blank());
    h.state_mut().ui.tab = "Insert".into();
    h.run_steps(2);
    h.state_mut().run("insert.table", json!({"rows": 3, "cols": 4})).unwrap();
    h.run_steps(3);
    assert!(table_tabs_show(&h));
    assert_eq!(h.state().ui.tab, TABLE_DESIGN_TAB);
    let tab = h.get_by_role_and_label(egui::accesskit::Role::Tab, "Table Design");
    assert_eq!(tab.accesskit_node().is_selected(), Some(true), "Table Design is the shown tab");
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Tab, "Table Layout").is_some(), "the second tab is named Table Layout");
    assert!(h.query_by_label("Table Tools").is_some(), "the contextual tabs carry their Table Tools header");
}

#[test]
fn clicking_into_a_cell_keeps_the_tabs() {
    let mut s = blank();
    s.execute("insert.table", &json!({"rows": 2, "cols": 2, "rect": [100, 100, 400, 100]})).unwrap();
    s.execute("edit.deselect", &json!({})).unwrap();
    let mut h = harness(s);
    assert!(!table_tabs_show(&h), "nothing selected: no table tabs");
    use turappt_engine::tools::{Mods, PointerEvent, PointerKind};
    for _ in 0..2 {
        for kind in [PointerKind::Down, PointerKind::Up] {
            h.state_mut().session.pointer(PointerEvent { kind, x: 150.0, y: 120.0, mods: Mods::default(), tol: 4.0, pressure: None }).unwrap();
        }
        h.run_steps(2);
        assert!(table_tabs_show(&h), "a click on the table, then into its cell");
    }
    let st = h.state().session.active().unwrap();
    assert!(st.selection.text.as_ref().is_some_and(|t| t.cell.is_some()) || !st.selection.shapes.is_empty());
}

/// A table read from a .pptx (here one saved by us, with a table in a content placeholder and one
/// on its own) brings up the tabs when it is selected, cell range and placeholder alike.
#[test]
fn tables_read_from_a_pptx_and_in_placeholders_bring_up_the_tabs() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "titleAndContent"})).unwrap();
    let ph = s.doc().unwrap().current_slide().unwrap().shapes.iter().find(|x| x.ph_type() == Some(turappt_model::PhType::Obj)).unwrap().id;
    s.execute("edit.select", &json!({"ids": [ph.0]})).unwrap();
    s.execute("insert.table", &json!({"rows": 2, "cols": 3})).unwrap();
    s.execute("insert.table", &json!({"rows": 2, "cols": 2, "rect": [500, 400, 200, 60]})).unwrap();
    let bytes = turappt_engine::cmd::file::save_bytes(&s.doc().unwrap().doc, "pptx").unwrap();
    let mut opened = Session::with_new();
    opened.execute("file.openBytes", &json!({"name": "example.pptx", "data": turappt_engine::cmd::base64_encode(&bytes)})).unwrap();
    let slide = opened.doc().unwrap().doc.slides.len() - 1;
    opened.execute("slide.go", &json!({"index": slide})).unwrap();
    let tables: Vec<(ShapeId, bool)> =
        opened.doc().unwrap().shapes().iter().filter(|x| matches!(x.kind, ShapeKind::Table(_))).map(|x| (x.id, x.ph.is_some())).collect();
    assert_eq!(tables.len(), 2, "both tables come back");
    assert!(tables.iter().any(|t| t.1), "one is still in its placeholder");
    let mut h = harness(opened);
    assert!(!table_tabs_show(&h));
    for (id, _) in tables {
        h.state_mut().run("edit.select", json!({"ids": [id.0]})).unwrap();
        h.run_steps(2);
        assert!(table_tabs_show(&h), "table {id:?} selected");
        h.state_mut().run("table.selectCells", json!({"id": id.0, "from": [0, 0], "to": [1, 1]})).unwrap();
        h.run_steps(2);
        assert!(table_tabs_show(&h), "a cell range of {id:?}");
    }
}

/// The groups and controls PowerPoint's two table tabs have.
#[test]
fn the_tabs_carry_powerpoints_groups() {
    let mut s = blank();
    s.execute("insert.table", &json!({"rows": 2, "cols": 2})).unwrap();
    let mut h = harness(s);
    h.state_mut().ui.tab = TABLE_DESIGN_TAB.into();
    h.run_steps(3);
    for label in [
        "Header Row",
        "Banded Columns",
        "Table Styles",
        "Shading",
        "Borders",
        "Pen Style",
        "Pen Weight",
        "Pen Color",
        "Draw Table",
        "Eraser",
        "Text Fill",
        "Text Outline",
        "Text Effects",
    ] {
        let found = h.query_all_by(|n| n.label().as_deref() == Some(label) || n.description().as_deref() == Some(label)).next().is_some();
        assert!(found, "Table Design shows {label}");
    }
    h.state_mut().ui.tab = TABLE_LAYOUT_TAB.into();
    h.run_steps(3);
    for label in [
        "Select",
        "View Gridlines",
        "Delete",
        "Insert Above",
        "Insert Right",
        "Merge Cells",
        "Split Cells",
        "Distribute Rows",
        "Distribute Columns",
        "Align Top",
        "Center Vertically",
        "Text Direction",
        "Cell Margins",
        "Lock Aspect Ratio",
        "Height",
        "Width",
        "Bring Forward",
    ] {
        assert!(h.query_all_by(|n| n.label().is_some_and(|l| l.replace('\n', " ") == label)).next().is_some(), "Table Layout shows {label}");
    }
}

/// Every menu row of the tabs runs: the Text Effects rows, the text directions, Select, the
/// Delete menu (whose Delete Table removes the table even from inside a cell), Table Size and
/// View Gridlines.
#[test]
fn the_menus_run_their_commands() {
    let mut s = blank();
    s.execute("insert.table", &json!({"rows": 2, "cols": 2, "rect": [100, 100, 300, 80], "data": [["a", "b"], ["c", "d"]]})).unwrap();
    let mut h = harness(s);
    let id = table_id(&h);
    for (_, rows) in super::table::TEXT_EFFECTS {
        for (label, params) in rows {
            let params: serde_json::Value = serde_json::from_str(params).unwrap();
            h.state_mut().run("format.textEffects", params).unwrap_or_else(|e| panic!("{label}: {e}"));
        }
    }
    for (label, dir) in super::table::TEXT_DIRECTIONS {
        h.state_mut().run("table.textDirection", json!({"dir": dir})).unwrap_or_else(|e| panic!("{label}: {e}"));
    }
    for what in ["cell", "column", "row", "table"] {
        h.state_mut().run("table.select", json!({"what": what})).unwrap();
        h.run_steps(1);
        assert!(table_tabs_show(&h), "Select {what} keeps the tabs");
    }
    h.state_mut().run("table.size", json!({"width": 500, "lockAspect": true})).unwrap();
    let gridlines = h.state().ui.table_gridlines;
    h.state_mut().run("view.tableGridlines", json!({})).unwrap();
    assert_ne!(h.state().ui.table_gridlines, gridlines);
    h.state_mut().run("table.lockAspect", json!({"on": true})).unwrap();
    assert!(h.state().ui.table_lock_aspect);
    assert_eq!(super::table::delete_menu()[2], ("Delete Table", "table.delete"));
    // From inside a cell, Delete Table removes the table, not a character.
    h.state_mut()
        .session
        .select(|_, sel| {
            sel.shapes = vec![id];
            sel.text = Some(turappt_engine::TextSel { shape: id, cell: Some((0, 0)), caret: (0, 1), anchor: (0, 1), ..Default::default() });
        })
        .unwrap();
    h.state_mut().run("table.delete", json!({})).unwrap();
    assert!(h.state().session.active().unwrap().shape(id).is_none());
    h.run_steps(2);
    assert!(!table_tabs_show(&h), "the tabs go with the table");
}
