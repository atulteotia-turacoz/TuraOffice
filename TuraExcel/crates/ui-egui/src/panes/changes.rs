//! The Show Changes pane: for a workbook kept on the TuraOffice server, what each of the newest
//! versions changed (who saved it, when, and each cell's old and new value or formula), as
//! `review.showChanges` finds it by comparing every version with the one before it. The list can
//! be narrowed to one sheet and a range; clicking a change selects its cell. A workbook not on
//! the server lists the cell changes made since it was opened instead (`review.localChanges`).

use egui::{RichText, Ui};
use serde_json::{Value as Json, json};

use crate::SheetApp;

/// The pane's filters, kept for the frame after: the sheet (`None`: all) and the range as typed.
#[derive(Clone, Default)]
struct Filter {
    sheet: Option<String>,
    range: String,
}

/// Draws the pane: filters, Refresh and the changes of each version.
pub(super) fn changes(app: &mut SheetApp, ui: &mut Ui) {
    let lang = crate::i18n::current(ui.ctx());
    let t = crate::theme::Tokens::get(ui.ctx());
    let Some(d) = app.session.active() else { return };
    let Some(server) = app.session.cloud.doc(d.uid) else {
        return local(app, ui);
    };
    let id = server.document.id.clone();
    let sheets: Vec<String> = d.wb.sheets.iter().map(|s| s.name.clone()).collect();
    let busy = app.session.cloud.busy(Some("changes"));
    // The first look downloads the versions; a failure shows below and waits for Refresh.
    if app.session.cloud.changes(&id).is_none() && !busy && app.session.cloud.error(Some("changes")).is_none() {
        let _ = app.run("review.showChanges", json!({}));
    }
    let key = egui::Id::unique(("show_changes_filter", &id));
    let mut filter: Filter = ui.ctx().data(|m| m.get_temp(key)).unwrap_or_default();
    filters(ui, lang, &sheets, &mut filter);
    if ui.button(lang.tr("Refresh")).clicked() && !busy {
        let _ = app.run("review.showChanges", json!({"refresh": true}));
    }
    ui.ctx().data_mut(|m| m.insert_temp(key, filter.clone()));
    if busy {
        ui.label(RichText::new(lang.tr("Comparing the saved versions…")).color(t.text_dim));
    }
    if let Some(e) = app.session.cloud.error(Some("changes")) {
        ui.colored_label(t.danger, lang.tr(&e.to_string()));
    }
    let mut params = json!({});
    if let Some(s) = &filter.sheet {
        params["sheet"] = json!(s);
    }
    let range = filter.range.trim();
    if !range.is_empty() {
        match turaexcel_engine::core::RangeRef::parse(range) {
            Some(_) => params["range"] = json!(range),
            None => {
                ui.colored_label(t.danger, lang.tr("Type a range such as A1:D20."));
            }
        }
    }
    let Some(list) = app.session.cloud.changes(&id) else { return };
    let shown = turaexcel_engine::cloud::changes::json(
        list,
        params["sheet"].as_str(),
        params["range"].as_str().and_then(turaexcel_engine::core::RangeRef::parse),
    );
    ui.separator();
    if let Some(reference) = versions(ui, lang, &shown) {
        app.run_or_alert("edit.goTo", json!({"reference": reference}));
        app.grid.ensure_visible = true;
    }
}

/// A workbook not on the server: the cell changes made since it was opened (its undo history),
/// with the same filters, and a note that says where the list comes from.
fn local(app: &mut SheetApp, ui: &mut Ui) {
    let lang = crate::i18n::current(ui.ctx());
    let t = crate::theme::Tokens::get(ui.ctx());
    let Some(d) = app.session.active() else { return };
    let sheets: Vec<String> = d.wb.sheets.iter().map(|s| s.name.clone()).collect();
    let state = (d.uid, d.revision, d.undo.len());
    let key = egui::Id::unique(("show_changes_local", d.uid));
    let mut filter: Filter = ui.ctx().data(|m| m.get_temp(key)).unwrap_or_default();
    ui.label(RichText::new(lang.tr(turaexcel_engine::cmd::review::LOCAL_CHANGES_NOTE)).color(t.text_dim));
    ui.label(
        RichText::new(lang.tr("For each saved version's changes, share the workbook on the TuraOffice server (File › Share).")).color(t.text_dim),
    );
    filters(ui, lang, &sheets, &mut filter);
    ui.ctx().data_mut(|m| m.insert_temp(key, filter.clone()));
    let mut params = json!({});
    if let Some(s) = &filter.sheet {
        params["sheet"] = json!(s);
    }
    let range = filter.range.trim();
    if !range.is_empty() {
        match turaexcel_engine::core::RangeRef::parse(range) {
            Some(_) => params["range"] = json!(range),
            None => {
                ui.colored_label(t.danger, lang.tr("Type a range such as A1:D20."));
            }
        }
    }
    // Comparing the steps again only when the workbook or the filter changed.
    let cache = key.with("list");
    let wanted = (state, params.to_string());
    let list = match ui.ctx().data(|m| m.get_temp::<((u64, u64, usize), String, Json)>(cache)) {
        Some((s, p, list)) if (s, p.clone()) == wanted => list,
        _ => {
            let list = app.session.run("review.localChanges", params).unwrap_or_else(|e| json!({"error": e}));
            ui.ctx().data_mut(|m| m.insert_temp(cache, (wanted.0, wanted.1, list.clone())));
            list
        }
    };
    ui.separator();
    if let Some(e) = list["error"].as_str() {
        ui.colored_label(t.danger, lang.tr(e));
        return;
    }
    let steps = list["steps"].as_array().cloned().unwrap_or_default();
    if steps.is_empty() {
        ui.label(RichText::new(lang.tr("No cells have changed since this workbook was opened.")).italics());
    }
    let mut clicked = None;
    for step in &steps {
        let who = step["author"].as_str().filter(|s| !s.is_empty()).map_or_else(|| lang.tr("You").to_string(), str::to_string);
        let when = crate::turaoffice::when(step["at"].as_i64().unwrap_or(0));
        let what = lang.tr(step["label"].as_str().unwrap_or_default()).to_string();
        ui.label(RichText::new(lang.tr_fill("{what} · {who} · {when}", &[("what", &what), ("who", &who), ("when", &when)])).strong());
        if let Some(c) = change_lines(ui, lang, step) {
            clicked = Some(c);
        }
        ui.add_space(6.0);
    }
    if let Some(reference) = clicked {
        app.run_or_alert("edit.goTo", json!({"reference": reference}));
        app.grid.ensure_visible = true;
    }
}

/// One step's or version's sheets added and removed and its changed cells, each cell a link;
/// returns the cell clicked, as `Sheet!A1`.
fn change_lines(ui: &mut Ui, lang: crate::i18n::Language, v: &Json) -> Option<String> {
    let t = crate::theme::Tokens::get(ui.ctx());
    for (key, words) in [("sheetsAdded", "Sheet added: {name}"), ("sheetsRemoved", "Sheet removed: {name}")] {
        for name in v[key].as_array().into_iter().flatten().filter_map(Json::as_str) {
            ui.label(lang.tr_fill(words, &[("name", name)]));
        }
    }
    let mut clicked = None;
    for c in v["changes"].as_array().into_iter().flatten() {
        let (sheet, cell) = (c["sheet"].as_str().unwrap_or_default(), c["cell"].as_str().unwrap_or_default());
        let blank = |s: &str| if s.is_empty() { lang.tr("(blank)").to_string() } else { s.to_string() };
        let text = format!("{sheet}!{cell}: {} → {}", blank(c["old"].as_str().unwrap_or_default()), blank(c["new"].as_str().unwrap_or_default()));
        if ui.link(text).on_hover_text(lang.tr("Select this cell")).clicked() {
            clicked = Some(format!("{}!{cell}", turaexcel_engine::formula::quote_sheet(sheet)));
        }
    }
    if let Some(more) = v["more"].as_u64().filter(|m| *m > 0) {
        ui.label(RichText::new(lang.tr_fill("…and {n} more cells", &[("n", &more.to_string())])).color(t.text_dim));
    }
    clicked
}

/// The sheet picker and the range field.
fn filters(ui: &mut Ui, lang: crate::i18n::Language, sheets: &[String], filter: &mut Filter) {
    ui.horizontal(|ui| {
        let label = ui.label(lang.tr("Sheet"));
        let all = lang.tr("All sheets").to_string();
        egui::ComboBox::from_id_salt("show_changes_sheet")
            .selected_text(filter.sheet.clone().unwrap_or_else(|| all.clone()))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut filter.sheet, None, all);
                for s in sheets {
                    ui.selectable_value(&mut filter.sheet, Some(s.clone()), s);
                }
            })
            .response
            .labelled_by(label.id);
    });
    ui.horizontal(|ui| {
        let label = ui.label(lang.tr("Range"));
        ui.add(egui::TextEdit::singleline(&mut filter.range).hint_text("A1:D20").desired_width(120.0)).labelled_by(label.id);
    });
}

/// Lists each version and its changes; returns the cell clicked, as `Sheet!A1`.
fn versions(ui: &mut Ui, lang: crate::i18n::Language, shown: &Json) -> Option<String> {
    let t = crate::theme::Tokens::get(ui.ctx());
    let list = shown["versions"].as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        ui.label(RichText::new(lang.tr("This workbook has no saved versions to compare yet.")).italics());
    }
    let mut clicked = None;
    for v in &list {
        let author = v["author"]["name"].as_str().filter(|s| !s.is_empty()).or(v["author"]["email"].as_str()).unwrap_or_default();
        let n = v["version"].as_i64().unwrap_or(0).to_string();
        let title = lang.tr_fill(
            "Version {n} · {who} · {when}",
            &[("n", &n), ("who", author), ("when", &crate::turaoffice::when(v["createdAt"].as_i64().unwrap_or(0)))],
        );
        ui.label(RichText::new(title).strong());
        if v["first"].as_bool() == Some(true) {
            ui.label(RichText::new(lang.tr("The first version: nothing before it to compare with.")).color(t.text_dim));
        }
        let cells = v["changes"].as_array().map_or(0, Vec::len);
        if cells == 0 && v["first"].as_bool() != Some(true) {
            ui.label(RichText::new(lang.tr("No cell changes here.")).color(t.text_dim));
        }
        if let Some(c) = change_lines(ui, lang, v) {
            clicked = Some(c);
        }
        ui.add_space(8.0);
    }
    clicked
}
