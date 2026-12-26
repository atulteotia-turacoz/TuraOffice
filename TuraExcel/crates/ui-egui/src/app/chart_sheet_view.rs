//! A chart sheet in the window: its chart fills the space the grid has on a worksheet, laid out
//! at the window's size as Excel's chart sheets are, and it is always the selected object, so the
//! Chart Design and Format tabs and the Format Chart pane act on it.

use egui::{Key, Rect, Sense, Stroke, StrokeKind};
use serde_json::json;
use turaexcel_engine::model::{ObjKind, ObjRef};

use crate::SheetApp;
use crate::theme::Tokens;

/// Space between the window's edges and the chart.
const MARGIN: f32 = 12.0;

/// Whether the active sheet of the active workbook is a chart sheet.
pub(crate) fn active(app: &SheetApp) -> bool {
    app.session.active().and_then(|d| d.wb.active()).is_some_and(|sh| sh.chart_sheet)
}

pub(crate) fn show(app: &mut SheetApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let rect = ui.available_rect_before_wrap();
    let resp = ui.allocate_rect(rect, Sense::click());
    let Some(d) = app.session.active() else { return };
    let wb = d.wb.clone();
    let si = wb.active_sheet();
    let Some(mut chart) = wb.sheet(si).and_then(|sh| sh.sheet_chart()).cloned() else { return };
    let obj = ObjRef::new(ObjKind::Chart, chart.id);
    if app.selected_object != Some(obj) {
        app.selected_object = Some(obj);
    }
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, t.desk);
    let area = chart_rect(rect);
    // Laid out at the size it has on screen: text keeps its size and the plot takes the space.
    chart.anchor.width = area.width();
    chart.anchor.height = area.height();
    p.rect_filled(area, 0.0, egui::Color32::WHITE);
    crate::chartview::paint_chart(&p, area, &wb, si, &chart);
    p.rect_stroke(area, 0.0, Stroke::new(1.0, t.accent), StrokeKind::Outside);
    if resp.double_clicked() {
        app.open_object(obj);
    }
    if !ui.ctx().egui_wants_keyboard_input() {
        keys(app, ui.ctx());
    }
}

/// Where the chart goes in `rect`, the space for the sheet.
pub(crate) fn chart_rect(rect: Rect) -> Rect {
    let inner = rect.shrink(MARGIN);
    if inner.width() < 1.0 || inner.height() < 1.0 { rect } else { inner }
}

/// The shortcuts that make sense on a chart sheet: the ones that run commands and open dialogs
/// (an edit of cells is refused by the engine there), and Ctrl+Page Up/Down to the other sheets.
fn keys(app: &mut SheetApp, ctx: &egui::Context) {
    let mac = ctx.os() == egui::os::OperatingSystem::Mac;
    let pressed: Vec<(Key, Option<Key>, egui::Modifiers)> = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } => Some((*key, *physical_key, *modifiers)),
                _ => None,
            })
            .collect()
    });
    for (key, physical, m) in pressed {
        if crate::keymap::altgr_text(ctx, m, mac) {
            continue;
        }
        match key {
            Key::PageDown if m.command => app.run_or_alert("sheet.next", json!({})),
            Key::PageUp if m.command => app.run_or_alert("sheet.previous", json!({})),
            _ => match crate::keymap::lookup(key, physical, m, mac) {
                Some(crate::keymap::Shortcut::Run(id, params)) => app.run_or_alert(id, params),
                Some(crate::keymap::Shortcut::Dialog(name, params)) => app.open_dialog(name, params),
                _ => {}
            },
        }
    }
}
