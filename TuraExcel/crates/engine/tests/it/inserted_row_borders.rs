//! The lines around a row or column inserted between two others, seen as a person sees them: a
//! line between two cells is there when either of them has it.

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::core::CellRef;

use crate::saved_objects::run;

/// B2:C5 with `borders` (`(range, preset)`), then a row inserted at 4 or a column at D.
fn inserted(across: bool, borders: &[(&str, &str)], count: u32) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    for (range, preset) in borders {
        run(&mut s, "home.borders", json!({"range": turned(across, range), "preset": turned_side(across, preset)}));
    }
    let id = if across { "home.insertColumns" } else { "home.insertRows" };
    let lines = if across { json!({"cols": format!("D:{}", char::from(b'C' + count as u8))}) } else { json!({"rows": format!("4:{}", 3 + count)}) };
    run(&mut s, id, lines);
    s
}

fn turn(across: bool, c: CellRef) -> CellRef {
    if across { CellRef::new(c.col, c.row) } else { c }
}

fn turned(across: bool, range: &str) -> String {
    range.split(':').map(|c| turn(across, CellRef::parse(c).unwrap()).to_string()).collect::<Vec<_>>().join(":")
}

fn turned_side(across: bool, preset: &str) -> Json {
    json!(match preset {
        "bottom" if across => "right",
        "top" if across => "left",
        p => p,
    })
}

/// Whether the cell itself has a line at its [start, end] (top and bottom, or left and right).
fn own(s: &Session, across: bool, cell: &str) -> [bool; 2] {
    let wb = &s.doc().unwrap().wb;
    let b = wb.styles.get(wb.active().unwrap().style_id(turn(across, CellRef::parse(cell).unwrap()))).borders;
    if across { [!b.left.is_none(), !b.right.is_none()] } else { [!b.top.is_none(), !b.bottom.is_none()] }
}

/// The lines seen above rows 4 and 5, the new row and the one it pushed down.
fn seen(s: &Session, across: bool) -> [bool; 2] {
    let line = |before: &str, after: &str| own(s, across, before)[1] || own(s, across, after)[0];
    [line("B3", "B4"), line("B4", "B5")]
}

fn each_row(side: &'static str) -> Vec<(&'static str, &'static str)> {
    ["B2:C2", "B3:C3", "B4:C4", "B5:C5"].map(|r| (r, side)).to_vec()
}

#[test]
fn an_inserted_line_continues_the_lines_around_it() {
    for across in [false, true] {
        let bottoms = inserted(across, &each_row("bottom"), 1);
        assert_eq!(seen(&bottoms, across), [true, true], "every row has a bottom line");
        assert_eq!(own(&bottoms, across, "B4"), [false, true], "and so does the new one, as the rows around it");
        let tops = inserted(across, &each_row("top"), 1);
        assert_eq!(seen(&tops, across), [true, true], "every row has a top line");
        assert_eq!(own(&tops, across, "B4"), [true, false]);
        assert_eq!(seen(&inserted(across, &[("B3:C3", "bottom")], 1), across), [true, false], "only the row above has one");
        assert_eq!(seen(&inserted(across, &[("B4:C4", "top")], 1), across), [false, true], "only the row below has one");
        let grid = inserted(across, &[("B2:C5", "all")], 1);
        let wb = &grid.doc().unwrap().wb;
        let b = wb.styles.get(wb.active().unwrap().style_id(turn(across, CellRef::parse("B4").unwrap()))).borders;
        assert!([b.top, b.bottom, b.left, b.right].iter().all(|l| !l.is_none()), "a grid: {b:?}");
        let boxed = inserted(across, &[("B2:C5", "outside")], 1);
        assert_eq!(seen(&boxed, across), [false, false], "a box goes around the new row");
    }
}

#[test]
fn several_inserted_lines_each_take_the_line_of_the_rows_around_them() {
    for across in [false, true] {
        let s = inserted(across, &each_row("bottom"), 3);
        for cell in ["B4", "C5", "B6", "B7"] {
            assert_eq!(own(&s, across, cell), [false, true], "{cell}");
        }
        let heading = inserted(across, &[("B3:C3", "bottom")], 3);
        for cell in ["B4", "B5", "B6"] {
            assert_eq!(own(&heading, across, cell), [false, false], "{cell}: the line stays under the heading alone");
        }
    }
}
