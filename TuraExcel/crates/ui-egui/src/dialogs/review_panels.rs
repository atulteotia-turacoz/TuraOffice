//! Review › Workbook Statistics and Check Accessibility, drawn as lists rather than the
//! commands' JSON (which the CLI and MCP keep getting).

use turaexcel_engine::model::{ObjKind, ObjRef};

use super::{Dialog, Json, SheetApp, json};

/// The statistics Excel lists, by the key `review.workbookStatistics` gives them under.
const STATISTICS: [(&str, &str); 10] = [
    ("cellsWithData", "Cells with data"),
    ("tables", "Tables"),
    ("pivotTables", "PivotTables"),
    ("formulas", "Formulas"),
    ("charts", "Charts"),
    ("images", "Images"),
    ("formControls", "Form controls"),
    ("objects", "Objects"),
    ("comments", "Comments"),
    ("notes", "Notes"),
];

/// Workbook Statistics: each count for the current sheet and the whole workbook, side by side.
pub(super) fn statistics(ui: &mut egui::Ui, d: &Dialog) {
    let lang = crate::i18n::current(ui.ctx());
    let Some(r) = d.result.as_ref() else {
        ui.label(lang.tr("The statistics couldn't be counted."));
        return;
    };
    let (sheet, book) = (&r["sheet"], &r["workbook"]);
    let count = |v: &Json| v.as_u64().map(|n| n.to_string()).unwrap_or_default();
    egui::Grid::new("workbook_statistics").num_columns(3).striped(true).spacing([24.0, 6.0]).show(ui, |ui| {
        ui.label("");
        ui.strong(lang.tr("Current sheet"));
        ui.strong(lang.tr("Workbook"));
        ui.end_row();
        ui.label(lang.tr("Sheet"));
        ui.label(sheet["name"].as_str().unwrap_or_default());
        ui.label(lang.tr("{n} sheets").replace("{n}", &count(&book["sheets"])));
        ui.end_row();
        ui.label(lang.tr("End of sheet"));
        ui.label(sheet["endOfSheet"].as_str().unwrap_or("A1"));
        ui.label("");
        ui.end_row();
        for (key, label) in STATISTICS {
            ui.label(lang.tr(label));
            ui.label(count(&sheet[key]));
            ui.label(count(&book[key]));
            ui.end_row();
        }
        ui.label(lang.tr("Defined names"));
        ui.label("");
        ui.label(count(&book["names"]));
        ui.end_row();
    });
}

/// Where an issue is, as the list shows it: `Sheet1!B2:C3`, or the sheet alone.
fn location(issue: &Json) -> String {
    let sheet = issue["sheet"].as_str().unwrap_or_default();
    match issue["range"].as_str() {
        Some(r) => format!("{sheet}!{r}"),
        None => sheet.to_string(),
    }
}

/// Check Accessibility: the issues as Errors, Warnings and Tips, each with where it is. Clicking
/// one goes there (its sheet, its cells, its picture) and shows why and how to fix it.
pub(super) fn accessibility(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog) {
    let lang = app.ui.language;
    let issues: Vec<Json> = d.result.as_ref().and_then(Json::as_array).cloned().unwrap_or_default();
    if issues.is_empty() {
        ui.label(lang.tr("No accessibility issues found. People with disabilities should not have trouble reading this workbook."));
    }
    let mut picked = None;
    egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
        for (severity, heading) in [("error", "Errors"), ("warning", "Warnings"), ("tip", "Tips")] {
            let group: Vec<(usize, &Json)> = issues.iter().enumerate().filter(|(_, i)| i["severity"] == severity).collect();
            if group.is_empty() {
                continue;
            }
            ui.add_space(4.0);
            ui.strong(format!("{} ({})", lang.tr(heading), group.len()));
            for (i, issue) in group {
                let text = format!("{} — {}", lang.tr(issue["issue"].as_str().unwrap_or_default()), location(issue));
                if ui.selectable_label(d.list_index == i, text).clicked() {
                    picked = Some(i);
                }
            }
        }
    });
    if let Some((i, issue)) = picked.and_then(|i| Some((i, issues.get(i)?))) {
        d.list_index = i;
        go_to_issue(app, issue);
    }
    if let Some(issue) = issues.get(d.list_index) {
        ui.separator();
        ui.strong(lang.tr("Why fix:"));
        ui.add(egui::Label::new(lang.tr(issue["why"].as_str().unwrap_or_default())).wrap());
        ui.strong(lang.tr("How to fix:"));
        ui.add(egui::Label::new(lang.tr(issue["how"].as_str().unwrap_or_default())).wrap());
    }
    ui.add_space(6.0);
    if ui.button(lang.tr("Check Again")).clicked() {
        d.result = app.session.run("review.checkAccessibility", json!({})).ok();
        d.list_index = 0;
    }
}

/// Shows an issue's place: its sheet, then its cells or its object.
fn go_to_issue(app: &mut SheetApp, issue: &Json) {
    let Some(sheet) = issue["sheet"].as_str() else { return };
    app.run_or_alert("sheet.activate", json!({"sheet": sheet}));
    if let Some(r) = issue["range"].as_str() {
        app.run_or_alert("selection.set", json!({"range": r}));
        app.grid.ensure_visible = true;
    }
    let kind = match issue["object"]["kind"].as_str() {
        Some("picture") => Some(ObjKind::Image),
        Some("control") => Some(ObjKind::Control),
        _ => None,
    };
    if let (Some(kind), Some(id)) = (kind, issue["object"]["id"].as_u64().and_then(|id| u32::try_from(id).ok())) {
        app.selected_object = Some(ObjRef::new(kind, id));
    }
}
