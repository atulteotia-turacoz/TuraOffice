use std::sync::{Arc, Mutex};

use craft::i18n::Word;
use craft::table::ui::grid::{CellAt, CellGrid, GridModel, GridState, LineIndex};
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, PaintUi, Props as _, Show as _, ShowContainer as _, clicked};
use craft::ui::dialog::DialogHost;
use craft::ui::layout_components::{Row, Stack};
use craft::ui::patterns::form_dialogs::{DialogFields, FieldValue, HostedParamDialog, Param, ParamDialog, ParamKind, ParamLayout, ParamResult};
use craft::ui::primitives::TextRun;
use craft::ui::runtime::env::Env;
use craft::ui::style::TypeRole;
use serde_json::{Value, json};

fn grid_value(fields: &DialogFields) -> Result<Vec<Vec<String>>, String> {
    fields
        .get("grid")
        .and_then(|value| serde_json::to_value(value).ok())
        .and_then(|value| serde_json::from_value(value).ok())
        .ok_or_else(|| "Chart data must be rows of text cells".to_owned())
}

struct ChartGrid {
    cells: Vec<Vec<String>>,
    rows: LineIndex,
    columns: LineIndex,
    pad: f32,
}

impl ChartGrid {
    fn new(cells: Vec<Vec<String>>, env: &Env) -> Self {
        let rows = cells.len() as u32;
        let columns = cells.iter().map(Vec::len).max().unwrap_or_default() as u32;
        Self {
            cells,
            rows: LineIndex::uniform(env.tokens.typography.body.line_height, rows),
            columns: LineIndex::uniform(env.tokens.size.length.number.sm, columns),
            pad: env.tokens.space.gap.inline,
        }
    }
}

impl GridModel for ChartGrid {
    fn rows(&self) -> &LineIndex {
        &self.rows
    }

    fn columns(&self) -> &LineIndex {
        &self.columns
    }

    fn last_used(&self) -> CellAt<u32> {
        CellAt::new(self.rows.count().saturating_sub(1), self.columns.count().saturating_sub(1))
    }

    fn paint_cell(&self, ui: &mut PaintUi<'_>, rect: egui::Rect, cell: CellAt<u32>, zoom: f32) {
        let text = self.cell_text(cell);
        let inner = rect.shrink2(egui::vec2(self.pad * zoom, 0.0));
        ui.draw().text(inner, &TextRun::new(text.as_str()).role(TypeRole::Body).elide());
    }

    fn cell_text(&self, cell: CellAt<u32>) -> String {
        self.cells.get(cell.row as usize).and_then(|row| row.get(cell.column as usize)).cloned().unwrap_or_default()
    }
}

/// Opens the selected chart's categories and series as an editable sheet.
pub(crate) fn open(app: &crate::SlideApp, ctx: &egui::Context, _params: &Value) -> HostedParamDialog {
    let selected = app.session.active().and_then(|doc| {
        doc.selected_shapes().into_iter().find_map(|shape| match &shape.kind {
            turappt_model::ShapeKind::Chart(chart) => Some((chart.as_ref(), shape.id)),
            _ => None,
        })
    });
    let Some((chart, id)) = selected else {
        return HostedParamDialog::new(ctx, "chartData", DialogFields::new(), |fields| {
            let note = Param::read_only_text("note", "", Word::plain(tl!("Select a chart first."))).full_width();
            ParamDialog::new("chartData", Word::plain(tl!("Chart Data")), vec![note])
                .values(Bind::bound(fields))
                .layout(ParamLayout::Document)
                .caption_column(true)
                .close_unchanged(true)
        });
    };
    let cells = chart.sheet();
    // Each column's series before the edit, so a series keeps its formatting wherever it moves.
    let origin: Vec<Option<usize>> = (0..chart.series.len()).map(Some).collect();
    let fields = DialogFields::from_pairs([
        ("id", FieldValue::Int(i64::from(id.0))),
        ("grid", FieldValue::Json(json!(cells))),
        ("origin", FieldValue::Json(json!(origin))),
        ("x", FieldValue::Bool(chart.sheet_has_x_values())),
    ]);
    let state = Arc::new(Mutex::new(GridState::default()));
    let grid = Param::custom("grid", Word::plain("Chart data"), move |ui, fields, custom| {
        Stack::new()
            .show(ui, |ui, _| {
                let Ok(cells) = grid_value(fields) else {
                    custom.unparsed(true);
                    return;
                };
                let mut model = ChartGrid::new(cells, &Env::of(ui));
                let mut changed = false;
                let mut state = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                // Every row shows, as the dialog's other rows do; the dialog's body scrolls a long sheet.
                let out = CellGrid::new(Word::plain("Chart data"), &model, &mut state).headings(false).natural_height(true).show_sheet(ui);
                if let Some(edit) = out.committed
                    && let Some(cell) = model.cells.get_mut(edit.cell.row as usize).and_then(|row| row.get_mut(edit.cell.column as usize))
                {
                    changed |= *cell != edit.text;
                    *cell = edit.text;
                }
                let mut origin = origin_value(fields);
                let active = state.selection.active().copied();
                Row::new().show(ui, |ui, _| {
                    if clicked(&Button::new(Word::plain(tl!("+ Row"))).show(ui)) {
                        model.cells.push(vec![String::new(); model.columns.count() as usize]);
                        changed = true;
                    }
                    if clicked(&Button::new(Word::plain(tl!("+ Series"))).show(ui)) {
                        changed |= !model.cells.is_empty();
                        for row in &mut model.cells {
                            row.push(String::new());
                        }
                        origin.push(None);
                    }
                    // The row or series of the selected cell; the header row and the category
                    // column stay.
                    let row = active.map(|a| a.row as usize).filter(|r| *r > 0 && *r < model.cells.len());
                    if clicked(&Button::new(Word::plain(tl!("Delete Row"))).enabled(row.is_some()).show(ui))
                        && let Some(r) = row
                    {
                        model.cells.remove(r);
                        changed = true;
                    }
                    let column = active.map(|a| a.column as usize).filter(|c| *c > 0 && *c <= origin.len());
                    if clicked(&Button::new(Word::plain(tl!("Delete Series"))).enabled(column.is_some()).show(ui))
                        && let Some(c) = column
                    {
                        for row in &mut model.cells {
                            if c < row.len() {
                                row.remove(c);
                            }
                        }
                        origin.remove(c - 1);
                        changed = true;
                    }
                });
                if changed {
                    fields.set("grid", FieldValue::Json(json!(model.cells)));
                    fields.set("origin", FieldValue::Json(json!(origin)));
                }
            })
            .output
    })
    .full_width();
    // The rows are built on each pass, so their translated labels follow a language switch.
    HostedParamDialog::new(ctx, "chartData", fields, move |fields| {
        let rows = vec![
            Param::new("id", "", ParamKind::int(None, None, i64::from(id.0))).shown(false),
            Param::read_only_text("hint", "", Word::plain(tl!("Edit the data: first row = series names, first column = categories."))).full_width(),
            grid.clone(),
        ];
        ParamDialog::new("chartData", Word::plain(tl!("Chart Data")), rows)
            .values(Bind::bound(fields))
            .layout(ParamLayout::Document)
            .caption_column(true)
    })
}

/// Each series column's place before the edit (`None` for a series the sheet added).
fn origin_value(fields: &DialogFields) -> Vec<Option<usize>> {
    fields.get("origin").and_then(|value| serde_json::to_value(value).ok()).and_then(|value| serde_json::from_value(value).ok()).unwrap_or_default()
}

/// The sheet as `chart.data` params: categories (or a scatter chart's X values) from the first
/// column, a series per further column with the series it came from, so it keeps its formatting.
/// A value cell that is not a number is refused.
pub(crate) fn sheet_params(id: i64, cells: &[Vec<String>], origin: &[Option<usize>], x: bool) -> Result<Value, String> {
    let number = |text: &str| turappt_model::chart_data::parse_cell(text).map_err(|e| e.to_string());
    let first: Vec<String> = cells.iter().skip(1).map(|row| row.first().cloned().unwrap_or_default()).collect();
    let mut series = Vec::new();
    for (at, name) in cells.first().into_iter().flatten().skip(1).enumerate() {
        let values = cells.iter().skip(1).map(|row| number(row.get(at + 1).map_or("", String::as_str))).collect::<Result<Vec<_>, _>>()?;
        // A column added outside the sheet's own buttons counts as new.
        let from = origin.get(at).copied().flatten();
        series.push(json!({"name": name, "values": values, "from": from}));
    }
    let mut params = json!({"id": id, "series": series});
    if x {
        params["xValues"] = json!(first.iter().map(|t| number(t)).collect::<Result<Vec<_>, _>>()?);
    } else {
        params["categories"] = json!(first);
    }
    Ok(params)
}

/// Applies the confirmed sheet to its chart, returning any command refusal to the held form.
pub(crate) fn finish(app: &mut crate::SlideApp, result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
    let Some(id) = result.fields.int("id") else { return Ok(()) };
    let cells = grid_value(&result.fields)?;
    let x = result.fields.bool("x") == Some(true);
    let params = sheet_params(id, &cells, &origin_value(&result.fields), x)?;
    app.run("chart.data", params).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter().map(|r| r.iter().map(ToString::to_string).collect()).collect()
    }

    #[test]
    fn the_sheet_becomes_chart_data_with_each_series_origin() {
        let sheet = cells(&[&["", "B", "New"], &["Q1", "1,000", ""], &["Q2", "50%", "3"]]);
        let p = sheet_params(7, &sheet, &[Some(1), None], false).unwrap();
        assert_eq!(p["categories"], json!(["Q1", "Q2"]));
        assert_eq!(p["series"][0], json!({"name": "B", "values": [1000.0, 0.5], "from": 1}));
        assert_eq!(p["series"][1], json!({"name": "New", "values": [null, 3.0], "from": null}));
        assert!(sheet_params(7, &cells(&[&["", "A"], &["Q1", "lots"]]), &[Some(0)], false).unwrap_err().contains("lots"));
        let scatter = sheet_params(7, &cells(&[&["", "Y"], &["1.5", "2"]]), &[Some(0)], true).unwrap();
        assert_eq!(scatter["xValues"], json!([1.5]));
        assert!(scatter.get("categories").is_none());
    }
}
