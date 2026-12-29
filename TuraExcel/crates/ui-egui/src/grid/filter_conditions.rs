//! The AutoFilter dropdown's entries above its value checklist: Sort by Colour, Clear Filter From,
//! Filter by Colour, and the Number, Text or Date Filters submenu for the column's kind of data.
//! Every entry runs a registered command (`data.sort`, `data.filterBy`) or opens the Custom
//! AutoFilter or Top 10 dialog, which runs `data.filterBy` in turn.

use serde_json::{Value as Json, json};
use turaexcel_engine::model::{Color, FilterCriterion, Workbook};

use super::{FilterMenuInfo, SheetApp, col_to_letters};

/// Reads what the dropdown of `col` offers: its kind of data, header, colours and criterion.
pub(super) fn menu_info(wb: &Workbook, sheet: usize, col: u32) -> FilterMenuInfo {
    use turaexcel_engine::cmd::data::{filter_colors, filter_column_kind};
    let Some(sh) = wb.sheet(sheet) else { return FilterMenuInfo::default() };
    let Some(af) = sh.autofilter.as_ref().filter(|af| af.range.start.col <= col && col <= af.range.end.col) else {
        return FilterMenuInfo::default();
    };
    let off = col - af.range.start.col;
    let (fills, fonts) = filter_colors(wb, sheet, col);
    FilterMenuInfo {
        kind: filter_column_kind(wb, sheet, col),
        header: turaexcel_engine::display::cell_text(wb, sh, turaexcel_engine::core::CellRef::new(af.range.start.row, col)),
        fills,
        fonts,
        criterion: af.criteria.iter().find(|(o, _)| *o == off).map(|(_, c)| c.clone()),
        range: Some(af.range),
    }
}

/// Draws the entries; sets `close` when one ran.
pub(super) fn entries(app: &mut SheetApp, ui: &mut egui::Ui, info: &FilterMenuInfo, col: u32, close: &mut bool) {
    let lang = crate::i18n::current(ui.ctx());
    let colours = info.fills.len() > 1 || info.fonts.len() > 1;
    ui.add_enabled_ui(colours, |ui| {
        ui.menu_button(lang.tr("Sort by Colour"), |ui| {
            if let Some((by, color)) = colour_lists(ui, info, "Sort by Cell Colour", "Sort by Font Colour")
                && let Some(range) = info.range
            {
                let key = json!({"column": col_to_letters(col), "by": by, "color": color_param(color), "order": "asc"});
                app.run_or_alert("data.sort", json!({"range": range.a1(), "header": true, "keys": [key]}));
                *close = true;
            }
        });
    });
    ui.separator();
    let clear = format!("{} \u{201c}{}\u{201d}", lang.tr("Clear Filter From"), info.header);
    if ui.add_enabled(info.criterion.is_some(), egui::Button::new(clear)).clicked() {
        app.run_or_alert("data.filterBy", json!({"column": col_to_letters(col), "clear": true}));
        *close = true;
    }
    let by_colour = matches!(info.criterion, Some(FilterCriterion::FillColor(_) | FilterCriterion::FontColor(_)));
    ui.add_enabled_ui(colours, |ui| {
        ui.menu_button(checked(lang.tr("Filter by Colour"), by_colour), |ui| {
            if let Some((by, color)) = colour_lists(ui, info, "Filter by Cell Colour", "Filter by Font Colour") {
                let key = if by == "cellColor" { "fillColor" } else { "fontColor" };
                app.run_or_alert("data.filterBy", json!({"column": col_to_letters(col), key: color_param(color)}));
                *close = true;
            }
        });
    });
    let conditional = matches!(
        info.criterion,
        Some(FilterCriterion::Custom { .. } | FilterCriterion::Top10 { .. } | FilterCriterion::AboveAverage(_) | FilterCriterion::Dynamic { .. })
    );
    let title = match info.kind {
        "number" => "Number Filters",
        "date" => "Date Filters",
        _ => "Text Filters",
    };
    ui.menu_button(checked(lang.tr(title), conditional), |ui| {
        let picked = match info.kind {
            "number" => number_items(ui),
            "date" => date_items(ui),
            _ => text_items(ui),
        };
        if let Some(pick) = picked {
            run_pick(app, info, col, pick);
            *close = true;
        }
    });
}

/// A label with a tick in front when the column is filtered that way.
fn checked(label: &str, on: bool) -> String {
    if on { format!("\u{2713} {label}") } else { label.to_string() }
}

fn color_param(c: Color) -> Json {
    match c {
        Color::Rgb(v) => json!(format!("#{v:06X}")),
        _ => json!("none"),
    }
}

/// What a condition entry does.
enum Pick {
    /// Opens Custom AutoFilter with this first operator (and a second for Between).
    Dialog(&'static str, Option<&'static str>),
    Top10,
    /// Runs `data.filterBy` with this `dynamic` type at once.
    Dynamic(&'static str),
}

fn item(ui: &mut egui::Ui, label: &str) -> bool {
    let lang = crate::i18n::current(ui.ctx());
    ui.button(lang.tr(label)).clicked()
}

fn number_items(ui: &mut egui::Ui) -> Option<Pick> {
    let mut pick = None;
    for (label, op) in [
        ("Equals…", "="),
        ("Does Not Equal…", "<>"),
        ("Greater Than…", ">"),
        ("Greater Than Or Equal To…", ">="),
        ("Less Than…", "<"),
        ("Less Than Or Equal To…", "<="),
    ] {
        if item(ui, label) {
            pick = Some(Pick::Dialog(op, None));
        }
    }
    if item(ui, "Between…") {
        pick = Some(Pick::Dialog(">=", Some("<=")));
    }
    if item(ui, "Top 10…") {
        pick = Some(Pick::Top10);
    }
    if item(ui, "Above Average") {
        pick = Some(Pick::Dynamic("aboveAverage"));
    }
    if item(ui, "Below Average") {
        pick = Some(Pick::Dynamic("belowAverage"));
    }
    ui.separator();
    if item(ui, "Custom Filter…") {
        pick = Some(Pick::Dialog("=", None));
    }
    pick
}

fn text_items(ui: &mut egui::Ui) -> Option<Pick> {
    let mut pick = None;
    for (label, op) in [
        ("Equals…", "="),
        ("Does Not Equal…", "<>"),
        ("Begins With…", "beginsWith"),
        ("Ends With…", "endsWith"),
        ("Contains…", "contains"),
        ("Does Not Contain…", "notContains"),
    ] {
        if item(ui, label) {
            pick = Some(Pick::Dialog(op, None));
        }
    }
    ui.separator();
    if item(ui, "Custom Filter…") {
        pick = Some(Pick::Dialog("=", None));
    }
    pick
}

/// The relative date entries, in groups as the dropdown shows them.
const RELATIVE_DATES: &[&[(&str, &str)]] = &[
    &[("Tomorrow", "tomorrow"), ("Today", "today"), ("Yesterday", "yesterday")],
    &[("Next Week", "nextWeek"), ("This Week", "thisWeek"), ("Last Week", "lastWeek")],
    &[("Next Month", "nextMonth"), ("This Month", "thisMonth"), ("Last Month", "lastMonth")],
    &[("Next Quarter", "nextQuarter"), ("This Quarter", "thisQuarter"), ("Last Quarter", "lastQuarter")],
    &[("Next Year", "nextYear"), ("This Year", "thisYear"), ("Last Year", "lastYear")],
    &[("Year to Date", "yearToDate")],
];

const PERIODS: &[(&str, &str)] = &[
    ("Quarter 1", "Q1"),
    ("Quarter 2", "Q2"),
    ("Quarter 3", "Q3"),
    ("Quarter 4", "Q4"),
    ("January", "M1"),
    ("February", "M2"),
    ("March", "M3"),
    ("April", "M4"),
    ("May", "M5"),
    ("June", "M6"),
    ("July", "M7"),
    ("August", "M8"),
    ("September", "M9"),
    ("October", "M10"),
    ("November", "M11"),
    ("December", "M12"),
];

fn date_items(ui: &mut egui::Ui) -> Option<Pick> {
    let mut pick = None;
    for (label, op) in [("Equals…", "="), ("Before…", "<"), ("After…", ">")] {
        if item(ui, label) {
            pick = Some(Pick::Dialog(op, None));
        }
    }
    if item(ui, "Between…") {
        pick = Some(Pick::Dialog(">=", Some("<=")));
    }
    for group in RELATIVE_DATES {
        ui.separator();
        for (label, kind) in *group {
            if item(ui, label) {
                pick = Some(Pick::Dynamic(kind));
            }
        }
    }
    let lang = crate::i18n::current(ui.ctx());
    ui.menu_button(lang.tr("All Dates in the Period"), |ui| {
        for (i, (label, kind)) in PERIODS.iter().enumerate() {
            if i == 4 {
                ui.separator();
            }
            if item(ui, label) {
                pick = Some(Pick::Dynamic(kind));
            }
        }
    });
    ui.separator();
    if item(ui, "Custom Filter…") {
        pick = Some(Pick::Dialog("=", None));
    }
    pick
}

fn run_pick(app: &mut SheetApp, info: &FilterMenuInfo, col: u32, pick: Pick) {
    let column = col_to_letters(col);
    match pick {
        Pick::Dynamic(kind) => app.run_or_alert("data.filterBy", json!({"column": column, "dynamic": kind})),
        Pick::Top10 => {
            let mut p = json!({"column": column, "header": info.header, "order": "top", "count": 10, "by": "items"});
            if let Some(FilterCriterion::Top10 { bottom, percent, count }) = &info.criterion {
                p["order"] = json!(if *bottom { "bottom" } else { "top" });
                p["count"] = json!(count);
                p["by"] = json!(if *percent { "percent" } else { "items" });
            }
            app.open_dialog("top10AutoFilter", p);
        }
        Pick::Dialog(op, op2) => {
            let mut p = json!({"column": column, "header": info.header, "kind": info.kind, "op": op, "op2": op2.unwrap_or(""), "join": "and"});
            // Custom Filter… on a column with a custom criterion shows it for editing.
            if let Some(FilterCriterion::Custom { a, b, and }) = &info.criterion
                && op2.is_none()
                && op == "="
            {
                let (o, v) = crate::dialogs::autofilter::shown_condition(&a.0, &a.1, info.kind);
                p["op"] = json!(o);
                p["value"] = json!(v);
                if let Some(b) = b {
                    let (o, v) = crate::dialogs::autofilter::shown_condition(&b.0, &b.1, info.kind);
                    p["op2"] = json!(o);
                    p["value2"] = json!(v);
                }
                p["join"] = json!(if *and { "and" } else { "or" });
            }
            app.open_dialog("customAutoFilter", p);
        }
    }
}

/// The colour pickers of Sort by Colour and Filter by Colour: the cell colours, then the font
/// colours, of the column. Returns what was clicked: `cellColor` or `fontColor`, and the colour.
fn colour_lists(ui: &mut egui::Ui, info: &FilterMenuInfo, cell_title: &str, font_title: &str) -> Option<(&'static str, Color)> {
    let lang = crate::i18n::current(ui.ctx());
    let mut picked = None;
    for (title, list, by, auto) in [(cell_title, &info.fills, "cellColor", "No Fill"), (font_title, &info.fonts, "fontColor", "Automatic")] {
        if list.len() < 2 {
            continue;
        }
        ui.label(egui::RichText::new(lang.tr(title)).strong());
        for c in list.iter() {
            if colour_entry(ui, *c, lang.tr(auto), by == "fontColor").clicked() {
                picked = Some((by, *c));
            }
        }
    }
    picked
}

/// One colour of a colour list: a swatch, or the automatic colour's name.
fn colour_entry(ui: &mut egui::Ui, c: Color, auto: &str, font: bool) -> egui::Response {
    let t = crate::theme::Tokens::get(ui.ctx());
    match c {
        Color::Rgb(v) => {
            let rgb = [(v >> 16) as u8, (v >> 8) as u8, v as u8];
            let button = if font {
                egui::Button::new(egui::RichText::new("Abc").strong().color(crate::theme::color32(rgb)))
            } else {
                egui::Button::new("").fill(crate::theme::color32(rgb)).stroke(egui::Stroke::new(1.0, t.input_border))
            };
            ui.add(button.min_size(egui::vec2(96.0, 18.0))).on_hover_text(format!("#{v:06X}"))
        }
        _ => ui.add(egui::Button::new(auto).min_size(egui::vec2(96.0, 18.0))),
    }
}
