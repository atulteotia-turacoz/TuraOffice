//! Table Layout commands: Select, Delete Table, Text Direction, Table Size, and a table inserted
//! into a selected content placeholder.

use serde_json::json;
use turappt_model::text::TextDir;
use turappt_model::{PhType, ShapeId, ShapeKind, Table};

use crate::Session;

fn with_table(rows: usize, cols: usize) -> (Session, ShapeId) {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    let id = s.execute("insert.table", &json!({"rows": rows, "cols": cols, "rect": [50, 50, 300, 120]})).unwrap()["id"].as_u64().unwrap();
    (s, ShapeId(u32::try_from(id).unwrap()))
}

fn table(s: &Session, id: ShapeId) -> Table {
    match &s.doc().unwrap().shape(id).unwrap().kind {
        ShapeKind::Table(t) => t.clone(),
        _ => panic!("not a table"),
    }
}

fn edit_cell(s: &mut Session, id: ShapeId, cell: (usize, usize)) {
    s.select(|_, sel| {
        sel.shapes = vec![id];
        sel.cells = None;
        sel.text = Some(crate::TextSel { shape: id, cell: Some(cell), ..Default::default() });
    })
    .unwrap();
}

#[test]
fn select_takes_the_cell_its_column_its_row_or_the_table() {
    let (mut s, id) = with_table(3, 4);
    edit_cell(&mut s, id, (1, 2));
    s.execute("table.select", &json!({"what": "cell"})).unwrap();
    assert_eq!(s.doc().unwrap().selection.cells, Some((id, (1, 2), (1, 2))));
    s.execute("table.select", &json!({"what": "column"})).unwrap();
    assert_eq!(s.doc().unwrap().selection.cells, Some((id, (0, 2), (2, 2))));
    // From the column range, Select Row takes every row the range covers.
    s.execute("table.select", &json!({"what": "row"})).unwrap();
    assert_eq!(s.doc().unwrap().selection.cells, Some((id, (0, 0), (2, 3))));
    edit_cell(&mut s, id, (2, 0));
    s.execute("table.select", &json!({"what": "row"})).unwrap();
    assert_eq!(s.doc().unwrap().selection.cells, Some((id, (2, 0), (2, 3))));
    s.execute("table.select", &json!({"what": "table"})).unwrap();
    assert_eq!(s.doc().unwrap().selection.cells, Some((id, (0, 0), (2, 3))));
    assert!(s.doc().unwrap().selection.text.is_none());
    assert!(s.execute("table.select", &json!({"what": "page"})).is_err());
}

/// Delete Table used to run Delete, which with the caret in a cell removes a character and with
/// cells selected clears their text: the table stayed.
#[test]
fn delete_table_removes_the_table_from_a_cell_or_a_cell_range() {
    let (mut s, id) = with_table(2, 2);
    edit_cell(&mut s, id, (0, 0));
    s.execute("table.delete", &json!({})).unwrap();
    assert!(s.doc().unwrap().shape(id).is_none(), "the table is gone");
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(s.doc().unwrap().shape(id).is_some(), "undo brings it back");
    s.execute("table.selectCells", &json!({"id": id.0, "from": [0, 0], "to": [1, 1]})).unwrap();
    s.execute("table.delete", &json!({})).unwrap();
    assert!(s.doc().unwrap().shape(id).is_none());
}

#[test]
fn text_direction_turns_the_selected_cells_and_saves() {
    let (mut s, id) = with_table(2, 3);
    s.execute("table.selectCells", &json!({"id": id.0, "from": [0, 1], "to": [1, 1]})).unwrap();
    s.execute("table.textDirection", &json!({"dir": "vertical270"})).unwrap();
    let t = table(&s, id);
    assert_eq!(t.cell(0, 1).unwrap().vertical, Some(TextDir::Vertical270));
    assert_eq!(t.cell(1, 1).unwrap().vertical, Some(TextDir::Vertical270));
    assert_eq!(t.cell(0, 0).unwrap().vertical, None, "cells outside the range stay");
    let bytes = turappt_pptx::export(&s.doc().unwrap().doc).unwrap();
    let back = turappt_pptx::import(&bytes).unwrap();
    let saved = back.slides.iter().flat_map(|sl| sl.shapes.iter()).find_map(|x| match &x.kind {
        ShapeKind::Table(t) => Some(t.clone()),
        _ => None,
    });
    assert_eq!(saved.unwrap().cell(1, 1).unwrap().vertical, Some(TextDir::Vertical270), "PowerPoint reads the direction");
    s.execute("table.textDirection", &json!({"dir": "horizontal"})).unwrap();
    assert_eq!(table(&s, id).cell(0, 1).unwrap().vertical, None);
    assert!(s.execute("table.textDirection", &json!({"dir": "diagonal"})).is_err());
}

#[test]
fn table_size_scales_columns_and_rows() {
    let (mut s, id) = with_table(3, 2);
    let before = table(&s, id);
    s.execute("table.size", &json!({"id": id.0, "width": 600})).unwrap();
    let t = table(&s, id);
    assert!((t.width() - 600.0).abs() < 1e-6, "{}", t.width());
    assert!((t.height() - before.height()).abs() < 1e-6, "the height stays without the lock");
    s.execute("table.size", &json!({"id": id.0, "height": before.height() * 2.0, "lockAspect": true})).unwrap();
    let t = table(&s, id);
    assert!((t.height() - before.height() * 2.0).abs() < 1e-6);
    assert!((t.width() - 1200.0).abs() < 1e-6, "the width follows: {}", t.width());
    let x = s.doc().unwrap().shape(id).unwrap().xfrm.unwrap();
    assert!((x.w - 1200.0).abs() < 1e-6, "the frame follows the table");
    assert!(s.execute("table.size", &json!({"id": id.0})).is_err());
    assert!(s.execute("table.size", &json!({"id": id.0, "width": -3})).is_err());
}

#[test]
fn a_table_inserted_with_an_empty_content_placeholder_selected_takes_its_place() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "titleAndContent"})).unwrap();
    let (ph, n_before) = {
        let slide = s.doc().unwrap().current_slide().unwrap();
        (slide.shapes.iter().find(|x| x.ph_type() == Some(PhType::Obj)).unwrap().id, slide.shapes.len())
    };
    s.execute("edit.select", &json!({"ids": [ph.0]})).unwrap();
    let r = s.execute("insert.table", &json!({"rows": 3, "cols": 3})).unwrap();
    assert_eq!(r["id"].as_u64(), Some(u64::from(ph.0)), "the placeholder becomes the table");
    let st = s.doc().unwrap();
    let sh = st.shape(ph).unwrap();
    assert!(matches!(sh.kind, ShapeKind::Table(_)));
    assert_eq!(sh.ph_type(), Some(PhType::Obj), "it keeps its placeholder link");
    assert_eq!(st.current_slide().unwrap().shapes.len(), n_before, "no second shape");
    assert_eq!(st.selection.shapes, vec![ph], "the table is selected, so its tabs show");
    // A placeholder with text is left alone: the table goes on the slide beside it.
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "titleAndContent", "body": "Kept"})).unwrap();
    let ph = s.doc().unwrap().current_slide().unwrap().shapes.iter().find(|x| x.ph_type() == Some(PhType::Obj)).unwrap().id;
    s.execute("edit.select", &json!({"ids": [ph.0]})).unwrap();
    let r = s.execute("insert.table", &json!({"rows": 2, "cols": 2})).unwrap();
    assert_ne!(r["id"].as_u64(), Some(u64::from(ph.0)));
}

/// Table Design › Text Effects runs the text commands on the selected table: every cell's text
/// takes the glow, or only the selected cells' when a range is selected.
#[test]
fn text_effects_reach_the_cells_of_a_selected_table() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    let id = s.execute("insert.table", &json!({"rows": 2, "cols": 2, "rect": [50, 50, 300, 120], "data": [["a", "b"], ["c", "d"]]})).unwrap()["id"]
        .as_u64()
        .unwrap();
    let id = ShapeId(u32::try_from(id).unwrap());
    s.execute("table.selectCells", &json!({"id": id.0, "from": [1, 0], "to": [1, 1]})).unwrap();
    s.execute("format.textEffects", &json!({"glow": {"radius": 5}})).unwrap();
    let t = table(&s, id);
    let glow = |r, c| t.cell(r, c).unwrap().text.paragraphs[0].runs.iter().all(|run| run.props.glow.is_some());
    assert!(glow(1, 0) && glow(1, 1), "the selected cells glow");
    assert!(!glow(0, 0), "the others do not");
}

#[test]
fn gridlines_go_where_a_table_draws_no_line() {
    let (mut s, id) = with_table(2, 2);
    assert!(super::borderless_edges(&table(&s, id)).is_empty(), "a styled table draws its lines");
    s.execute("table.style", &json!({"id": id.0, "style": "none"})).unwrap();
    assert_eq!(super::borderless_edges(&table(&s, id)).len(), 16, "no style: every side of every cell");
    s.execute("table.borders", &json!({"id": id.0, "which": "outside", "cells": [[0, 0]], "color": "#000000", "width": 1})).unwrap();
    let edges = super::borderless_edges(&table(&s, id));
    assert!(!edges.contains(&(0, 0, 1)) && !edges.contains(&(0, 1, 0)), "the bordered edge shows from both sides: {edges:?}");
    assert!(edges.contains(&(0, 1, 1)));
}
