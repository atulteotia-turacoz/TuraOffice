//! Insert › Icons: TuraExcel's own icon set in categories, with a search box over names and
//! keywords. A click inserts the icon through `insert.icons`.

use egui::{Sense, Ui, vec2};
use turaexcel_engine::model::icon_set::{self, IconCategory};

use crate::theme::Tokens;

const CELL: f32 = 34.0;

fn search_id() -> egui::Id {
    egui::Id::unique("insert_icons_search")
}

/// Draws the gallery; returns the name of the icon clicked.
pub(super) fn show(ui: &mut Ui) -> Option<&'static str> {
    let lang = crate::i18n::current(ui.ctx());
    let t = Tokens::get(ui.ctx());
    let mut picked = None;
    ui.set_width(CELL * 9.0 + 24.0);
    let mut query = ui.ctx().data(|d| d.get_temp::<String>(search_id())).unwrap_or_default();
    let edit = ui.add(egui::TextEdit::singleline(&mut query).hint_text(lang.tr("Search icons")).desired_width(CELL * 9.0));
    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Search icons"));
    if edit.changed() {
        ui.ctx().data_mut(|d| d.insert_temp(search_id(), query.clone()));
    }
    let found: Vec<&'static icon_set::IconDef> = icon_set::search(&query).collect();
    if found.is_empty() {
        ui.label(lang.tr("No icon matches the search."));
    }
    egui::ScrollArea::vertical().max_height(420.0).auto_shrink([false, true]).show(ui, |ui| {
        for cat in IconCategory::ALL {
            let icons: Vec<&&icon_set::IconDef> = found.iter().filter(|i| i.category == cat).collect();
            if icons.is_empty() {
                continue;
            }
            ui.label(egui::RichText::new(lang.tr(cat.label())).strong());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                for icon in icons {
                    let (r, resp) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 3.0, t.hover);
                    }
                    let inner = r.shrink(6.0);
                    crate::preset_paint::paint_pieces(
                        ui.painter(),
                        &icon_set::placed(icon, inner.left(), inner.top(), inner.width(), inner.height()),
                        t.text,
                    );
                    let name = icon.name;
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                    if resp.on_hover_text(name).clicked() {
                        picked = Some(name);
                    }
                }
            });
            ui.add_space(4.0);
        }
    });
    picked
}
