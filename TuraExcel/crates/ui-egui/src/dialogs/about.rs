use super::Dialog;

/// Where TuraExcel's source lives (the TuraOffice repository, folder `TuraExcel/`).
const SOURCE_URL: &str = "https://github.com/atulteotia-turacoz/TuraOffice/tree/main/TuraExcel";
/// The licence and the copyright of the original work and of this fork (NOTICE).
const COPYRIGHT: &str = "MIT OR Apache-2.0 · © 2026 ArtCraft Team and the GridCraft contributors · TuraExcel changes © 2026 Turacoz";

/// Help ▸ About TuraExcel: the app, its contributors and the AI models that helped. The credits
/// are compiled in (`crate::credits`, docs/contributors.md).
pub(super) fn about(ui: &mut egui::Ui, d: &mut Dialog) {
    ui.horizontal(|ui| {
        for tab in ["About", "Contributors", "Models"] {
            if ui.selectable_label(d.tab == tab, tab).clicked() {
                d.tab = tab.to_string();
            }
        }
    });
    ui.separator();
    match d.tab.as_str() {
        "Contributors" => crate::credits::contributors_ui(ui),
        "Models" => crate::credits::models_ui(ui),
        _ => {
            ui.heading(crate::channel::name());
            ui.label(format!("Version {}", crate::channel::version()));
            if let Some(commit) = crate::channel::commit() {
                ui.label(egui::RichText::new(format!("Built from {commit}")).small());
            }
            let lang = crate::i18n::current(ui.ctx());
            ui.add_space(4.0);
            ui.label(lang.tr("The spreadsheet app of TuraOffice, written in Rust. Derived from GridCraft."));
            ui.hyperlink_to(lang.tr("Source on GitHub"), SOURCE_URL);
            ui.label(egui::RichText::new(lang.tr(COPYRIGHT)).small());
        }
    }
}
