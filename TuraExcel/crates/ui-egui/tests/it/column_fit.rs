//! Numbers in columns AutoFit sized for them: shown in full although the font that draws them is
//! wider than the Calibri the column was measured with, and as #### when that font doesn't fit either.

use egui::Shape;
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::core::CellRef;
use turaexcel_ui_egui::{SheetApp, grid::Geo};

#[test]
fn numbers_show_in_full_in_columns_autofitted_to_their_own_font() {
    let mut s = Session::new();
    s.new_workbook();
    // The widest date of the year in Calibri 11, an amount and a percentage, each in the column
    // width AutoFit gives it, and the date in a column 10 pixels narrower.
    s.execute("range.setValues", json!({"range": "A1:D1", "values": [[46157, 62345.5, 0.96, 46157]]})).unwrap();
    for (cell, width, code) in [("A", 80, "dd-mmm-yyyy"), ("B", 89, "_-[$₹-4009]* #,##0.00_-"), ("C", 31, "0%"), ("D", 70, "dd-mmm-yyyy")] {
        s.execute("home.numberFormat", json!({"range": format!("{cell}1"), "code": code})).unwrap();
        s.execute("home.columnWidth", json!({"cols": format!("{cell}:{cell}"), "width": width})).unwrap();
    }
    s.execute("selection.set", json!({"range": "H20"})).unwrap();
    let mut h = crate::common::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        crate::common::app(s),
    );
    for percent in [100, 60, 170] {
        h.state_mut().run("view.zoom", json!({"percent": percent})).unwrap();
        h.run_steps(4);
        let app = h.state();
        let sheet = app.session.active().unwrap().wb.active().unwrap();
        let geo = Geo::new(sheet, app.grid.rect.unwrap(), app.view().scroll);
        for (col, shown) in [(0, "15-May-2026"), (1, "62,345.50"), (2, "96%"), (3, "###")] {
            let cell = geo.cell_rect(sheet, CellRef::new(0, col));
            let inside = h.output().shapes.iter().any(|s| match &s.shape {
                Shape::Text(t) if t.galley.job.text.contains(shown) => {
                    let (left, right) = (t.pos.x, t.pos.x + t.galley.size().x);
                    left >= cell.left() - 0.5 && right <= cell.right() + 0.5 && cell.y_range().contains(t.pos.y + t.galley.size().y / 2.0)
                }
                _ => false,
            });
            assert!(inside, "{shown} in column {col} at {percent} %");
        }
    }
}

/// Each text in the narrowest column that shows it in Excel, and in one two pixels narrower; under
/// each, the same number calculated by a What-If data table and with a data bar.
#[test]
fn numbers_show_in_the_columns_that_show_them_in_excel() {
    let cases = [
        ("46157", "15-May-2026", "dd-mmm-yyyy", "Calibri", false, 0, 80),
        ("46157", "15-May-2026", "dd-mmm-yyyy", "Calibri", true, 0, 80),
        ("46157", "15-May-2026", "dd-mmm-yyyy", "Calibri", false, 1, 89),
        ("62345.5", "₹62,345.50", "\"₹\"#,##0.00", "Calibri", false, 0, 68),
        ("0.96", "96%", "0%", "Calibri", false, 0, 29),
        ("46157", "15-May-2026", "dd-mmm-yyyy", "Aptos Narrow", false, 0, 78),
        ("46157", "15-May-2026", "dd-mmm-yyyy", "Aptos Narrow", true, 0, 78),
        ("0.96", "96%", "0%", "Aptos Narrow", false, 0, 30),
    ];
    for narrower in [0, 2] {
        let mut s = Session::new();
        s.new_workbook();
        for (i, (number, _, code, font, bold, indent, width)) in cases.iter().enumerate() {
            let col = char::from(b'B' + i as u8);
            let cells = format!("{col}1:{col}2");
            s.execute("cell.set", json!({"cell": format!("{col}1"), "input": format!("={number}+A9")})).unwrap();
            s.execute("home.numberFormat", json!({"range": cells, "code": code})).unwrap();
            s.execute("home.fontName", json!({"range": cells, "name": font})).unwrap();
            s.execute("home.bold", json!({"range": cells, "on": bold})).unwrap();
            for _ in 0..*indent {
                s.execute("home.increaseIndent", json!({"range": cells})).unwrap();
            }
            s.execute("home.columnWidth", json!({"cols": format!("{col}:{col}"), "width": width - narrower})).unwrap();
        }
        s.execute("cell.set", json!({"cell": "A2", "input": "0"})).unwrap();
        s.execute("data.dataTable", json!({"range": "A1:I2", "columnInput": "A9"})).unwrap();
        s.execute("home.conditionalFormat", json!({"range": "B2:I2", "rule": {"type": "dataBar"}})).unwrap();
        s.execute("selection.set", json!({"range": "H20"})).unwrap();
        let mut h = crate::common::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
            |ui, app: &mut SheetApp| {
                app.logic(ui.ctx());
                app.ui(ui);
            },
            crate::common::app(s),
        );
        h.run_steps(4);
        let app = h.state();
        let sheet = app.session.active().unwrap().wb.active().unwrap();
        let geo = Geo::new(sheet, app.grid.rect.unwrap(), app.view().scroll);
        for (i, (_, text, _, font, bold, ..)) in cases.iter().enumerate() {
            for row in 0..2 {
                let cell = geo.cell_rect(sheet, CellRef::new(row, i as u32 + 1));
                let painted = h.output().shapes.iter().find_map(|s| match &s.shape {
                    Shape::Text(t) if cell.contains(t.pos + t.galley.size() / 2.0) => Some(t.galley.job.text.clone()),
                    _ => None,
                });
                let painted = painted.unwrap_or_default();
                assert_eq!(painted == *text, narrower == 0, "{text} in {font}, bold {bold}, row {row}: {painted}");
                assert!(narrower == 0 || painted.starts_with('#'), "{painted}");
            }
        }
    }
}

/// What a cell shows: B1 of a sheet of its own, in a column and a row of these pixels, with C1
/// beside it filled. `set` runs on the session before.
fn shown(width: f64, height: f64, set: &[(&str, serde_json::Value)]) -> Shown {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("cell.set", json!({"cell": "C1", "input": "next"})).unwrap();
    for (command, params) in set {
        s.execute(command, params.clone()).unwrap();
    }
    s.execute("home.columnWidth", json!({"cols": "B:B", "width": width})).unwrap();
    s.execute("home.rowHeight", json!({"rows": "1:1", "height": height})).unwrap();
    s.execute("selection.set", json!({"range": "H20"})).unwrap();
    let mut h = crate::common::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        crate::common::app(s),
    );
    h.run_steps(4);
    let app = h.state();
    let sheet = app.session.active().unwrap().wb.active().unwrap();
    let cell = Geo::new(sheet, app.grid.rect.unwrap(), app.view().scroll).cell_rect(sheet, CellRef::new(0, 1));
    let drawn = h.output().shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if cell.contains(t.visual_bounding_rect().intersect(s.clip_rect).center()) && !t.galley.job.text.is_empty() => {
            let inside = t.visual_bounding_rect().intersect(s.clip_rect).width() >= t.visual_bounding_rect().width() - 1.0;
            let rows = t.galley.rows.iter().map(|r| r.text().trim_end().to_string()).collect();
            Some(Shown { rows, whole: inside, width: t.galley.size().x })
        }
        _ => None,
    });
    drawn.expect("the cell is drawn")
}

#[derive(Debug)]
struct Shown {
    rows: Vec<String>,
    /// Nothing of it is cut off at the sides.
    whole: bool,
    width: f32,
}

fn cell(input: &str, code: &str, font: &str, bold: bool) -> Vec<(&'static str, serde_json::Value)> {
    vec![
        ("cell.set", json!({"cell": "B1", "input": input})),
        ("home.numberFormat", json!({"range": "B1", "code": code})),
        ("home.fontName", json!({"range": "B1", "name": font})),
        ("home.bold", json!({"range": "B1", "on": bold})),
    ]
}

/// See the test of the same name for PDF in `turaexcel-engine`: each column as wide as Excel drew
/// it and as wide as its stored width makes it here.
#[test]
fn dates_show_in_columns_sized_for_another_date_separator() {
    for (font, widths) in [("Aptos Narrow", [83.6, 77.0]), ("Calibri", [86.4, 80.0])] {
        for (input, text) in [("46160", "18/May/2026"), ("46083", "02/Mar/2026"), ("46177", "04/Jun/2026")] {
            for width in widths {
                let shown = shown(width, 20.0, &cell(input, "dd/mmm/yyyy", font, false));
                assert!(shown.rows == [text] && shown.whole, "{font} at {width}: {shown:?}");
            }
        }
        let narrow = shown(72.0, 20.0, &cell("46160", "dd/mmm/yyyy", font, false));
        assert!(narrow.rows[0].starts_with("##"), "{font}: {narrow:?}");
    }
    for (font, widths) in [("Aptos Narrow", [69.2, 64.0]), ("Calibri", [68.8, 63.0])] {
        for width in widths {
            let shown = shown(width, 20.0, &cell("2400", r"[$₹-4009]\ #,##0.00", font, false));
            assert!(shown.rows == ["₹ 2,400.00"] && shown.whole, "{font} at {width}: {shown:?}");
        }
    }
}

#[test]
fn turned_numbers_fit_along_the_way_they_run() {
    let turned = |input: &str, angle: serde_json::Value, width, height| {
        let mut set = cell(input, "d mmm", "Calibri", false);
        set.push(("home.orientation", json!({"range": "B1", "angle": angle})));
        shown(width, height, &set).rows.concat()
    };
    for angle in ["up", "down"] {
        assert_eq!(turned("46237", json!(angle), 27.2, 46.8), "3 Aug", "{angle}");
        assert_eq!(turned("46244", json!(angle), 27.2, 46.8), "10 Aug", "{angle}");
        let low = turned("46244", json!(angle), 120.0, 24.0);
        assert!(low.starts_with('#') && !low.contains('A'), "{angle}: the row is too low: {low}");
    }
    for angle in [30, 45, -45, 60] {
        assert_eq!(turned("46244", json!(angle), 80.0, 60.0), "10 Aug", "{angle}");
        assert!(turned("46244", json!(angle), 80.0, 18.0).starts_with('#'), "{angle} in a low row");
    }
    // One character on each line; the line of the space is empty.
    assert_eq!(turned("46244", json!("vertical"), 20.0, 100.0), "10Aug");
    let low = turned("46244", json!("vertical"), 120.0, 40.0);
    assert!(low.starts_with('#') && !low.contains('1'), "{low}");
}

#[test]
fn texts_show_whole_and_wrap_by_their_own_font() {
    for (input, widths) in [("PUB-001", [57.6, 53.0]), ("Client E", [52.4, 48.0]), ("Writer B", [52.8, 49.0])] {
        for width in widths {
            let shown = shown(width, 20.0, &cell(input, "General", "Aptos Narrow", false));
            assert!(shown.rows == [input] && shown.whole && shown.width <= width as f32 + 0.5, "{width}: {shown:?}");
        }
        let long = format!("{input} and more");
        let cut = shown(widths[0], 20.0, &cell(&long, "General", "Aptos Narrow", false));
        assert!(cut.rows == [long] && !cut.whole, "too long in Excel too: {cut:?}");
    }
    for font in ["Calibri", "Aptos Narrow"] {
        for bold in [false, true] {
            let mut set = cell("Working days", "General", font, bold);
            set.push(("home.wrapText", json!({"range": "B1"})));
            // "Working" is 47 to 51 pixels wide in these fonts.
            let shown = shown(52.0, 60.0, &set);
            assert!(shown.rows == ["Working", "days"] && shown.whole, "{font} {bold}: {shown:?}");
        }
    }
}
