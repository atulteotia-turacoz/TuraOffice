//! Formulas › Show Formulas: each formula's text is shown as text.

use egui::Shape;
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::core::CellRef;
use turaexcel_ui_egui::grid::Geo;

/// BUG-08: a formula longer than its column, whose result is a number, shows its text in Show
/// Formulas mode, left aligned and running into the empty cells beside it as text does, never as
/// ########.
#[test]
fn long_formulas_show_as_text_not_hashes() {
    const FORMULA: &str = "=IF(A1>3,SUM(A1,A1,A1,A1,A1,A1),AVERAGE(A1,A1,A1))";
    let mut s = Session::new();
    s.new_workbook();
    s.execute("cell.set", json!({"cell": "A1", "input": "5"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": FORMULA})).unwrap();
    s.execute("formulas.showFormulas", json!({"on": true})).unwrap();
    let h = crate::support::stepped_harness(s);
    let texts: Vec<(String, egui::Rect, f32)> = h
        .output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => Some((t.galley.job.text.clone(), s.clip_rect, t.pos.x)),
            _ => None,
        })
        .collect();
    assert!(!texts.iter().any(|(t, _, _)| !t.is_empty() && t.chars().all(|c| c == '#')), "no ####: {texts:?}");
    let (_, clip, x) = texts.iter().find(|(t, _, _)| t == FORMULA).expect("the formula's text is painted");
    let app = h.state();
    let sheet = app.session.active().unwrap().wb.active().unwrap();
    let geo = Geo::new(sheet, app.grid.rect.unwrap(), app.view().scroll);
    let b1 = geo.cell_rect(sheet, CellRef::parse("B1").unwrap());
    assert!(*x < b1.left() + 8.0, "left aligned, as text: {x} in {b1:?}");
    assert!(clip.right() > b1.right() + 1.0, "runs into the empty cells to its right: {clip:?} past {b1:?}");
}
