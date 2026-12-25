//! Words with formatting of their own inside one cell are painted in it.

use std::sync::Arc;

use egui::{Align, Color32, Key, Shape};
use serde_json::json;
use turaexcel_engine::Session;
use turaexcel_engine::core::{CellRef, Value};
use turaexcel_engine::model::{Cell, Color, Font, RichText, TextRun, VertAlign, Workbook};

type Harness = egui_kittest::Harness<'static, turaexcel_ui_egui::SheetApp>;

fn cell(plain: &str, formatted: &str, font: Font) -> Cell {
    let runs = [(plain, None), (formatted, Some(font))].map(|(text, font)| TextRun { text: text.into(), font });
    Cell { rich: RichText::new(runs).map(Arc::new), ..Cell::value(Value::text(format!("{plain}{formatted}"))) }
}

fn harness() -> Harness {
    let mut wb = Workbook::new();
    let sheet = wb.sheet_mut(0).unwrap();
    let at = |a| CellRef::parse(a).unwrap();
    let red = Font { color: Color::Rgb(0xFF0000), size: 16.0, ..Font::default() };
    sheet.set_cell(at("A1"), cell("Grade ", "5.5", red.clone()));
    sheet.set_cell(at("A3"), cell("First\n", "Note", red));
    sheet.set_cell(at("A5"), cell("CO", "2", Font { vert: VertAlign::Subscript, ..Font::default() }));
    sheet.set_cell(at("A6"), cell("10", "9", Font { vert: VertAlign::Superscript, ..Font::default() }));
    let mut s = Session::new();
    s.new_workbook();
    s.active_mut().unwrap().wb = Arc::new(wb);
    s.execute("home.wrapText", json!({"range": "A3"})).unwrap();
    s.execute("home.rowHeight", json!({"rows": "3:3", "height": 60})).unwrap();
    s.execute("selection.set", json!({"range": "H20"})).unwrap();
    let mut h = crate::common::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut turaexcel_ui_egui::SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        crate::common::app(s),
    );
    h.run_steps(4);
    h
}

/// The sections (text and format) of the painted text whose whole text is `text`.
fn sections(h: &Harness, text: &str) -> Vec<(String, egui::TextFormat)> {
    let painted = h.output().shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.job.text == text => Some(t.galley.job.clone()),
        _ => None,
    });
    let job = painted.unwrap_or_else(|| panic!("`{text}` is painted as one text"));
    job.sections.iter().map(|s| (job.text[s.byte_range.start.0..s.byte_range.end.0].to_string(), s.format.clone())).collect()
}

#[test]
fn each_word_is_painted_in_its_own_font() {
    let h = harness();
    for (text, plain, word) in [("Grade 5.5", "Grade ", "5.5"), ("First\nNote", "First\n", "Note")] {
        let s = sections(&h, text);
        assert_eq!((s[0].0.as_str(), s[1].0.as_str()), (plain, word));
        assert_eq!(s[1].1.color, Color32::from_rgb(0xFF, 0, 0));
        assert!(s[0].1.color != s[1].1.color && s[1].1.font_id.size > s[0].1.font_id.size, "{text}");
    }
    for (text, align) in [("CO2", Align::BOTTOM), ("109", Align::TOP)] {
        let s = sections(&h, text);
        assert!(s[1].1.font_id.size < s[0].1.font_id.size, "{text}");
        assert_eq!(s[1].1.valign, align, "{text}");
    }
}

#[test]
fn underline_follows_the_words_that_have_it() {
    let mut h = harness();
    let red = Font { color: Color::Rgb(0xFF0000), underline: turaexcel_engine::model::Underline::Single, ..Font::default() };
    let mut wb = Workbook::new();
    wb.sheet_mut(0).unwrap().set_cell(CellRef::parse("A1").unwrap(), cell("Pay ", "now", red));
    h.state_mut().session.active_mut().unwrap().wb = Arc::new(wb);
    h.run_steps(4);
    let s = sections(&h, "Pay now");
    assert_eq!(s[0].1.underline.width, 0.0);
    assert!(s[1].1.underline.width > 0.0);
}

#[test]
fn editing_in_the_cell_keeps_the_words_left_alone_and_typing_over_it_does_not() {
    let formatted = |h: &Harness| {
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        let cell = sheet.cell(CellRef::parse("A1").unwrap()).unwrap();
        (cell.value.display(), cell.rich_text().is_some())
    };
    let mut h = harness();
    let mut enter = |open_editor: bool, typed: &str| {
        h.state_mut().session.execute("selection.set", json!({"range": "A1"})).unwrap();
        h.run_steps(2);
        if open_editor {
            h.key_press(Key::F2);
            h.run_steps(2);
        }
        h.event(egui::Event::Text(typed.into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(3);
        (formatted(&h), h.state().toast.is_some())
    };
    assert_eq!(enter(true, "!"), (("Grade 5.5!".into(), true), false));
    assert_eq!(enter(false, "New"), (("New".into(), false), true), "the loss is told");
}
