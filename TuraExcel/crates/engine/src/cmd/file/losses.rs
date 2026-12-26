//! What saving the workbook would lose: the notice an interactive save asks about first, and the
//! `warnings` of a programmatic one.

use serde_json::{Value as Json, json};

use super::{Result, Session, str_param};
use crate::io::FileKind;

/// Sheet names a warning spells out before it only counts the rest.
const MAX_NAMES: usize = 10;

/// What a save would lose. Worksheet UIDs and imported chart-sheet IDs with their names
/// identify the exact sheets affected, regardless of tab order.
#[derive(Clone, Debug, Default)]
pub struct SaveLosses {
    /// The sheets left out of whole-workbook printing: their identity and name, in tab order.
    excluded: Vec<(u64, String)>,
    /// Source sheet id and name of each chart sheet the native format cannot retain.
    omitted_charts: Vec<(u64, String)>,
    /// Omitted chart sheets whose opaque graphs contain unsupported external relationships.
    unsupported_external_charts: Vec<(u64, String)>,
    native_alternative: bool,
    /// What says that data tables would be saved with results that are out of date.
    stale_tables: Vec<String>,
    /// The charts whose formatting from the file can't all be kept: their id, and where they are.
    charts: Vec<(u32, String)>,
    /// The slicers whose table or column is gone: their object id and caption.
    slicers: Vec<(u32, String)>,
    /// The cells that option buttons from the file change back when it is opened in Excel.
    option_cells: Vec<String>,
    /// The cells linked to such buttons with content that no button stands for.
    unchosen_cells: Vec<String>,
    /// The objects of the file that can't be kept, and where they were.
    objects: Vec<String>,
    /// The links on drawn objects of the file that can't be kept, and where they were.
    links: Vec<String>,
    /// The drawn objects of the file whose look can't all be kept, and where they are.
    looks: Vec<String>,
}

impl PartialEq for SaveLosses {
    fn eq(&self, other: &SaveLosses) -> bool {
        let sheets = |l: &SaveLosses| l.excluded.iter().map(|(uid, _)| *uid).collect::<std::collections::BTreeSet<_>>();
        let charts = |l: &SaveLosses| l.charts.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        let slicers = |l: &SaveLosses| l.slicers.iter().map(|(id, _)| *id).collect::<std::collections::BTreeSet<_>>();
        sheets(self) == sheets(other)
            && self.omitted_charts.iter().collect::<std::collections::BTreeSet<_>>()
                == other.omitted_charts.iter().collect::<std::collections::BTreeSet<_>>()
            && self.unsupported_external_charts.iter().collect::<std::collections::BTreeSet<_>>()
                == other.unsupported_external_charts.iter().collect::<std::collections::BTreeSet<_>>()
            && self.stale_tables == other.stale_tables
            && charts(self) == charts(other)
            && slicers(self) == slicers(other)
            && self.option_cells == other.option_cells
            && self.unchosen_cells == other.unchosen_cells
            && self.objects == other.objects
            && self.links == other.links
            && self.looks == other.looks
    }
}

impl SaveLosses {
    pub fn is_empty(&self) -> bool {
        self.excluded.is_empty()
            && self.omitted_charts.is_empty()
            && self.unsupported_external_charts.is_empty()
            && self.stale_tables.is_empty()
            && self.charts.is_empty()
            && self.slicers.is_empty()
            && self.option_cells.is_empty()
            && self.unchosen_cells.is_empty()
            && self.objects.is_empty()
            && self.links.is_empty()
            && self.looks.is_empty()
    }

    /// Whether a native copy avoids this XLSX loss without omitting chart sheets.
    pub fn offers_native_alternative(&self) -> bool {
        self.native_alternative
    }

    /// What to tell the user, one message for each kind of loss.
    pub fn messages(&self) -> Vec<String> {
        let mut messages = self.stale_tables.clone();
        if !self.charts.is_empty() {
            let list = listed(self.charts.iter().map(|(_, at)| at.as_str()));
            messages
                .push(format!("Some of the formatting that these charts had in the file doesn't fit what they are now and is not saved: {list}."));
        }
        if !self.excluded.is_empty() {
            let list = sheet_list(&self.excluded);
            let alternative = if self.native_alternative {
                "A TuraExcel workbook (.json) keeps it."
            } else {
                "A TuraExcel workbook (.json) would keep it but would leave out chart sheets that it cannot retain."
            };
            messages.push(format!(
                "An .xlsx file can't keep that a sheet is left out of whole-workbook printing. Once the file is opened again, these sheets print with the others: {list}. {alternative}"
            ));
        }
        if !self.omitted_charts.is_empty() {
            let unsupported_ids = self.unsupported_external_charts.iter().map(|(id, _)| *id).collect::<std::collections::BTreeSet<_>>();
            if !self.unsupported_external_charts.is_empty() {
                let list = sheet_list(&self.unsupported_external_charts);
                messages.push(format!("These chart sheets contain unsupported external relationships and will be omitted from the TuraExcel workbook: {list}. Other valid chart sheets and workbook content are kept. Keep the original .xlsx file to retain them."));
            }
            let remaining = self.omitted_charts.iter().filter(|(id, _)| !unsupported_ids.contains(id)).cloned().collect::<Vec<_>>();
            if !remaining.is_empty() {
                let list = sheet_list(&remaining);
                messages
                    .push(format!("The native workbook format cannot keep these chart sheets: {list}. Keep the original .xlsx file to retain them."));
            }
        }
        if !self.slicers.is_empty() {
            let list = listed(self.slicers.iter().map(|(_, caption)| caption.as_str()));
            messages.push(format!(
                "These slicers are left out of the .xlsx file, because the table or column they filter is gone or the table shows no header row: {list}."
            ));
        }
        if !self.option_cells.is_empty() {
            let list = listed(self.option_cells.iter().map(String::as_str));
            messages.push(format!(
                "These cells are linked to option buttons whose choice can't be updated, because the file doesn't make clear which button is which. Excel changes the cells back to the old choice when it opens the file: {list}."
            ));
        }
        if !self.unchosen_cells.is_empty() {
            let list = listed(self.unchosen_cells.iter().map(String::as_str));
            messages.push(format!(
                "These cells are linked to option buttons, and no button stands for what they hold. Excel replaces it, usually with 0, when it opens the file: {list}."
            ));
        }
        if !self.objects.is_empty() {
            let list = listed(self.objects.iter().map(String::as_str));
            messages.push(format!("These objects in the file can't be kept and are not saved: {list}."));
        }
        if !self.links.is_empty() {
            let list = listed(self.links.iter().map(String::as_str));
            messages.push(format!("The links on these drawn objects in the file can't be kept and are not saved: {list}."));
        }
        if !self.looks.is_empty() {
            let list = listed(self.looks.iter().map(String::as_str));
            messages.push(format!("Some of the look that these drawn objects had in the file can't be kept and is not saved: {list}."));
        }
        messages
    }
}

/// The names of these sheets, as [`listed`] gives them.
fn sheet_list(entries: &[(u64, String)]) -> String {
    listed(entries.iter().map(|(_, name)| name.as_str()))
}

/// The first [`MAX_NAMES`] names, and how many more there are.
fn listed<'a>(names: impl ExactSizeIterator<Item = &'a str>) -> String {
    let more = names.len().saturating_sub(MAX_NAMES);
    let mut list = names.take(MAX_NAMES).collect::<Vec<_>>().join(", ");
    if more > 0 {
        list.push_str(&format!(" (and {more} more)"));
    }
    list
}

/// What the save command `id` (`file.save`, `file.saveAs`) with these params would lose; nothing
/// when the format keeps everything, and when the command would ask for a file first (Save As
/// with no path always does, so nothing is known about what it writes). CSV and HTML are copies
/// that never become the workbook's file, so only workbook formats are asked about.
pub fn save_losses(s: &Session, id: &str, p: &Json) -> SaveLosses {
    let Some(d) = s.active() else { return SaveLosses::default() };
    let own = d.path.as_deref().filter(|_| id != "file.saveAs");
    let Some(path) = str_param(p, "path").or(own) else { return SaveLosses::default() };
    let kind = super::save_kind(d, path);
    if kind == Some(FileKind::Json)
        && let Some(rebased) = crate::io::source_dir(path).and_then(|dir| turaexcel_xlsx::rebase_links(&d.wb, &dir))
    {
        return format_losses(&rebased, kind);
    }
    format_losses(&d.wb, kind)
}

/// What encoding the active workbook as .xlsx (a download) would lose.
pub fn xlsx_save_losses(s: &Session) -> SaveLosses {
    s.active().map(|d| xlsx_losses(&d.wb)).unwrap_or_default()
}

fn xlsx_losses(wb: &turaexcel_model::Workbook) -> SaveLosses {
    let excluded: Vec<_> = wb.sheets.iter().filter(|sh| sh.print.excluded).map(|sh| (sh.uid.get(), sh.name.clone())).collect();
    let native_alternative = !excluded.is_empty() && native_losses(wb).omitted_charts.is_empty();
    let slicers = wb.sheets.iter().flat_map(|sh| &sh.slicers).filter(|sl| wb.slicer_source(sl).is_none());
    let changing = turaexcel_xlsx::cells_option_buttons_change(wb);
    let cells = |list: Vec<(usize, turaexcel_core::CellRef)>| {
        let named = |(si, cell)| Some(format!("{}!{cell}", turaexcel_core::quote_sheet(&wb.sheet(si)?.name)));
        list.into_iter().filter_map(named).collect()
    };
    SaveLosses {
        excluded,
        native_alternative,
        stale_tables: crate::cmd::whatif::out_of_date(wb),
        charts: turaexcel_xlsx::charts_losing_formatting(wb)
            .into_iter()
            .filter_map(|(si, id)| {
                let sheet = wb.sheet(si)?;
                let title = sheet.charts.iter().find(|c| c.id == id)?.title.as_deref().unwrap_or_default();
                Some((id, if title.is_empty() { sheet.name.clone() } else { format!("{title} ({})", sheet.name) }))
            })
            .collect(),
        slicers: slicers.map(|sl| (sl.id, sl.caption.clone())).collect(),
        option_cells: cells(changing.back),
        unchosen_cells: cells(changing.replaced),
        objects: wb
            .sheets
            .iter()
            .filter_map(|sh| Some((sh, sh.preserved.as_deref()?)))
            .flat_map(|(sh, p)| p.lost.iter().map(|what| format!("{what} ({})", sh.name)))
            .chain(turaexcel_xlsx::chart_sheets_lost(wb))
            .collect(),
        links: lost(wb, |p| &p.lost_links),
        looks: lost(wb, |p| &p.lost_looks).into_iter().chain(edited_looks(wb)).collect(),
        ..SaveLosses::default()
    }
}

/// What a native JSON save loses that an .xlsx save keeps. A chart sheet whose data sheet is gone
/// is left out of both.
fn native_losses(wb: &turaexcel_model::Workbook) -> SaveLosses {
    let named = |sheet: &turaexcel_model::PreservedSheet| (u64::from(sheet.sheet_id), sheet.name.clone());
    let mut losses =
        SaveLosses { omitted_charts: turaexcel_xlsx::native_chart_sheet_omissions(wb).into_iter().map(named).collect(), ..SaveLosses::default() };
    let native = turaexcel_xlsx::native_workbook(wb);
    if let Some(p) = native.as_ref().unwrap_or(wb).preserved.as_ref() {
        losses.omitted_charts.extend(p.native_chart_sheet_omissions().into_iter().map(named));
        losses.unsupported_external_charts = p.native_chart_sheet_unsupported_external_relationships().into_iter().map(named).collect();
    }
    losses
}

fn format_losses(wb: &turaexcel_model::Workbook, kind: Option<FileKind>) -> SaveLosses {
    match kind {
        Some(FileKind::Xlsx) => xlsx_losses(wb),
        Some(FileKind::Json) => native_losses(wb),
        _ => SaveLosses::default(),
    }
}

/// What `list` says is lost of the objects of each sheet. An object deleted since took it along.
fn lost(wb: &turaexcel_model::Workbook, list: fn(&turaexcel_model::Preserved) -> &Vec<turaexcel_model::LostLink>) -> Vec<String> {
    let there = |l: &turaexcel_model::LostLink| l.object.is_none_or(|id| wb.sheets.iter().any(|sh| sh.object_ref(id).is_some()));
    let on = |sh: &turaexcel_model::Sheet| {
        let lost = sh.preserved.as_deref().map(list).into_iter().flatten();
        lost.filter(|l| there(l)).map(|l| format!("{} ({})", l.at, sh.name)).collect::<Vec<_>>()
    };
    wb.sheets.iter().flat_map(|sh| on(sh)).collect()
}

/// Equations and ink of the file whose look doesn't outlast what was made of them.
fn edited_looks(wb: &turaexcel_model::Workbook) -> Vec<String> {
    let named = |(si, id): (usize, u32)| {
        let sheet = wb.sheet(si)?;
        let shape = sheet.shapes.iter().find(|s| s.id == id)?;
        Some(format!("{} ({})", shape.file.name().map_or_else(|| "an object".to_string(), |name| format!("\"{name}\"")), sheet.name))
    };
    turaexcel_xlsx::shapes_losing_look(wb).into_iter().filter_map(named).collect()
}

/// Runs a save and adds what it lost to the result as `warnings`. A save with no loss, and one
/// that only asked for a file, return what they did before.
pub(super) fn reported(s: &mut Session, id: &str, p: &Json, save: fn(&mut Session, &Json) -> Result<Json>) -> Result<Json> {
    let losses = save_losses(s, id, p);
    with_warnings(save(s, p)?, losses)
}

/// [`reported`] for `file.saveBytes`, whose format is named instead of a path.
pub(super) fn reported_bytes(s: &mut Session, p: &Json, save: fn(&mut Session, &Json) -> Result<Json>) -> Result<Json> {
    let name = format!("Book.{}", str_param(p, "format").unwrap_or("xlsx"));
    let losses = format_losses(&s.doc()?.wb, FileKind::from_path(&name));
    with_warnings(save(s, p)?, losses)
}

fn with_warnings(mut r: Json, losses: SaveLosses) -> Result<Json> {
    if let Some(o) = r.as_object_mut().filter(|_| !losses.is_empty()) {
        // Ahead of what the format itself reported (an .ods save's lost features).
        let mut warnings = losses.messages();
        if let Some(Json::Array(theirs)) = o.remove("warnings") {
            warnings.extend(theirs.into_iter().filter_map(|w| w.as_str().map(str::to_string)));
        }
        o.insert("warnings".into(), json!(warnings));
    }
    Ok(r)
}
