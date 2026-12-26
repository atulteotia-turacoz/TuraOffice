//! Chart sheets: a tab holding one chart that fills it. Insert › Chart Sheet (F11) makes one from
//! the selected data, Move Chart › New sheet moves a chart onto one, and moving a chart sheet's
//! chart onto a worksheet removes the chart sheet, as in Excel. A chart sheet is renamed, moved,
//! hidden and deleted like any sheet.

use std::sync::Arc;

use serde_json::{Value as Json, json};
use turaexcel_core::CellRef;
use turaexcel_model::{Anchor, AnchorMode, Chart, LostLink, ObjKind, ObjRef, PreservedChart, Sheet, Workbook};

use super::{EngineError, Result, Session, str_param};
use crate::cmd::Ctx;

/// A chart sheet's chart: the size Excel gives it (a landscape page less its margins), at A1.
pub(crate) fn page_anchor() -> Anchor {
    let (width, height) = turaexcel_xlsx::PAGE_CHART;
    Anchor { width, height, mode: AnchorMode::Absolute, ..Anchor::default() }
}

/// The first of Chart1, Chart2… no sheet has.
pub(crate) fn next_name(wb: &Workbook) -> String {
    (1..).map(|n| format!("Chart{n}")).find(|n| wb.sheet_index(n).is_none() && !wb.is_chart_sheet(n)).unwrap_or_else(|| "Chart".into())
}

fn refuse_if_protected(s: &Session) -> Result<()> {
    if s.doc()?.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    Ok(())
}

/// The name a new chart sheet takes: `name` if given and free, else the next ChartN.
fn new_name(s: &Session, p: &Json, key: &str) -> Result<String> {
    let wb = &s.doc()?.wb;
    let name = str_param(p, key).map_or_else(|| next_name(wb), str::to_string);
    wb.check_sheet_name(&name, None).map_err(EngineError::Other)?;
    Ok(name)
}

/// Insert › Chart Sheet (F11): a chart of the selected data (or `range`) on a new chart sheet
/// before the active sheet, which becomes active.
pub(super) fn insert_chart_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    refuse_if_protected(s)?;
    if s.doc()?.wb.active().is_some_and(|sh| sh.chart_sheet) {
        return Err(EngineError::Other("Select the chart's data on a worksheet first.".into()));
    }
    let name = new_name(s, p, "name")?;
    let (_, mut chart) = super::build_chart(s, p)?;
    chart.anchor = page_anchor();
    let id = chart.id;
    let at = s.doc()?.wb.active_sheet();
    let index = add(s, at, |_| Ok(Sheet::new_chart_sheet(name.clone(), chart)))?;
    Ok(json!({"index": index, "name": name, "chart": id}))
}

/// Inserts the sheet `make` gives (in the same step, so it can take a chart off a sheet) at `at`
/// and makes it the active sheet. Returns where it went.
fn add(s: &mut Session, at: usize, make: impl FnOnce(&mut Ctx) -> Result<Sheet>) -> Result<usize> {
    let d = s.doc_mut()?;
    let at = crate::cmd::commit(d, |cx| {
        let sheet = make(cx)?;
        let at = at.min(cx.wb.sheets.len());
        cx.wb.sheets.insert(at, Arc::new(sheet));
        crate::cmd::sheet::chart_sheets_follow(&mut cx.wb, None, Some(at));
        for n in cx.wb.names_mut().iter_mut() {
            if let Some(sc) = n.scope.as_mut()
                && *sc >= at
            {
                *sc += 1;
            }
        }
        cx.wb.set_active_sheet(at);
        *cx.sel = crate::Selection::default();
        cx.structural = true;
        Ok(at)
    })?;
    d.sheet_selections.insert(at.min(d.sheet_selections.len()), crate::Selection::default());
    Ok(at)
}

/// A chart taken off its sheet, with what the file had for it.
pub(crate) struct Taken {
    pub chart: Chart,
    kept: Option<PreservedChart>,
    lost_links: Vec<LostLink>,
}

/// Takes chart `ci` off sheet `si`, with the chart's own XML from the file and its lost links.
pub(crate) fn take(cx: &mut Ctx, si: usize, ci: usize) -> Result<Taken> {
    let from = cx.sheet_mut(si)?;
    if ci >= from.charts.len() {
        return Err(EngineError::Other("no such chart".into()));
    }
    let mut chart = from.charts.remove(ci);
    let kept = from.preserved.as_ref().and_then(|p| p.charts.iter().find(|k| k.id == chart.id)).cloned();
    let mut lost_links = vec![];
    if let Some(p) = from.preserved.as_mut().filter(|p| p.lost_links.iter().any(|l| l.object == Some(chart.id))) {
        lost_links = Arc::make_mut(p).lost_links.extract_if(.., |l| l.object == Some(chart.id)).collect();
    }
    chart.anchor.forget_file_id();
    Ok(Taken { chart, kept, lost_links })
}

/// Puts a taken chart on `to`, in front of its other objects.
pub(crate) fn put(to: &mut Sheet, t: Taken) {
    let o = ObjRef::new(ObjKind::Chart, t.chart.id);
    to.charts.push(t.chart);
    to.arrange(o, true, true);
    if t.kept.is_some() || !t.lost_links.is_empty() {
        let mut p = to.preserved.as_deref().cloned().unwrap_or_default();
        p.charts.extend(t.kept);
        p.lost_links.extend(t.lost_links);
        to.preserved = Some(Arc::new(p));
    }
}

/// Move Chart › New sheet: chart `ci` of sheet `si` goes onto a new chart sheet (`newSheet`, or the
/// next ChartN) before its sheet.
pub(crate) fn move_to_new_sheet(s: &mut Session, si: usize, ci: usize, p: &Json) -> Result<Json> {
    refuse_if_protected(s)?;
    if s.doc()?.wb.sheet(si).is_some_and(|sh| sh.chart_sheet) {
        return Err(EngineError::Other("The chart is on a chart sheet already: rename the sheet to give it another name.".into()));
    }
    let name = new_name(s, p, "newSheet")?;
    let mut id = 0;
    // The new sheet goes in before the chart's sheet.
    let index = add(s, si, |cx| {
        let mut t = take(cx, si, ci)?;
        t.chart.anchor = page_anchor();
        id = t.chart.id;
        let mut sheet = Sheet::new_chart_sheet(name.clone(), t.chart.clone());
        sheet.charts.clear();
        put(&mut sheet, t);
        Ok(sheet)
    })?;
    Ok(json!({"index": index, "name": name, "chart": id}))
}

/// Moving a chart sheet's chart onto worksheet `dest` (at `at`) removes the chart sheet `si`, in
/// one step.
pub(crate) fn move_off_chart_sheet(s: &mut Session, si: usize, dest: usize, at: Option<CellRef>) -> Result<Json> {
    refuse_if_protected(s)?;
    if s.doc()?.wb.sheet(dest).is_some_and(|sh| sh.chart_sheet) {
        return Err(EngineError::Other("A chart sheet holds one chart. Move the chart to a worksheet or to a new sheet.".into()));
    }
    let wb = &s.doc()?.wb;
    let name = wb.sheet(si).map(|sh| sh.name.clone()).unwrap_or_default();
    let order: Vec<String> = wb.sheets.iter().map(|s| s.name.clone()).collect();
    let top = wb.sheet(dest).map(|sh| sh.view_top_left).unwrap_or_default();
    let d = s.doc_mut()?;
    let id = crate::cmd::commit(d, |cx| {
        let mut t = take(cx, si, 0)?;
        let (w, h) = (480.0, 288.0);
        t.chart.anchor = Anchor { cell: at.unwrap_or(CellRef::new(top.row + 1, top.col + 1)), width: w, height: h, ..Anchor::default() };
        let id = t.chart.id;
        put(cx.sheet_mut(dest)?, t);
        cx.wb.sheets.remove(si);
        cx.wb.names_mut().retain(|n| n.scope != Some(si));
        crate::cmd::sheet::chart_sheets_follow(&mut cx.wb, Some(si), None);
        cx.wb.rewrite_references(&|_, e| turaexcel_formula::adjust::delete_sheet(e, &name, &order));
        for n in cx.wb.names_mut().iter_mut() {
            if let Some(sc) = n.scope.as_mut()
                && *sc > si
            {
                *sc -= 1;
            }
        }
        cx.wb.set_active_sheet(if dest > si { dest - 1 } else { dest });
        *cx.sel = crate::Selection::default();
        cx.structural = true;
        Ok(id)
    })?;
    if si < d.sheet_selections.len() {
        d.sheet_selections.remove(si);
    }
    Ok(json!({"chart": id}))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::Session;

    fn book() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["Month", "Sales"], ["Jan", 10], ["Feb", 30], ["Mar", 20]]})).unwrap();
        s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
        s
    }

    fn names(s: &Session) -> Vec<String> {
        s.doc().unwrap().wb.sheets.iter().map(|sh| sh.name.clone()).collect()
    }

    /// The parts of a saved workbook by name.
    fn saved(s: &mut Session) -> (Vec<u8>, std::collections::BTreeMap<String, String>) {
        let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
        let bytes = crate::io::base64_decode(r["base64"].as_str().unwrap()).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
        let mut parts = std::collections::BTreeMap::new();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let name = f.name().unwrap().to_string();
            let mut text = String::new();
            if std::io::Read::read_to_string(&mut f, &mut text).is_ok() {
                parts.insert(name, text);
            }
        }
        (bytes, parts)
    }

    #[test]
    fn f11_makes_a_chart_sheet_that_is_saved_as_one_and_read_back() {
        let mut s = book();
        let made = s.execute("insert.chartSheet", json!({})).unwrap();
        assert_eq!((made["index"].as_u64(), made["name"].as_str()), (Some(0), Some("Chart1")));
        assert_eq!(names(&s), ["Chart1", "Sheet1"]);
        let wb = &s.doc().unwrap().wb;
        let sh = wb.active().unwrap();
        assert!(sh.chart_sheet && sh.charts.len() == 1 && sh.cells.is_empty(), "the new chart sheet is active");
        assert_eq!(sh.charts[0].series[0].values, "Sheet1!$B$2:$B$4");
        assert_eq!(sh.print.orientation, turaexcel_model::Orientation::Landscape, "printed across a landscape page, as in Excel");

        let (bytes, parts) = saved(&mut s);
        let book = &parts["xl/workbook.xml"];
        let first = &book[book.find("<sheet ").unwrap()..];
        assert!(first.starts_with("<sheet name=\"Chart1\""), "{book}");
        assert!(
            parts["[Content_Types].xml"]
                .contains("/xl/chartsheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml\"")
        );
        assert!(parts["xl/_rels/workbook.xml.rels"].contains("relationships/chartsheet\" Target=\"chartsheets/sheet1.xml\""));
        let cs = &parts["xl/chartsheets/sheet1.xml"];
        // CT_Chartsheet: sheetViews, pageMargins, pageSetup, drawing.
        let at = |t: &str| cs.find(t).unwrap_or_else(|| panic!("{t} in {cs}"));
        assert!(
            at("<sheetView tabSelected=\"1\"") < at("<pageMargins")
                && at("<pageMargins") < at("<pageSetup")
                && at("<pageSetup") < at("<drawing r:id=")
        );
        let drawing = parts.iter().find(|(n, _)| n.starts_with("xl/drawings/drawing")).unwrap().1;
        assert!(drawing.contains("<xdr:absoluteAnchor><xdr:pos x=\"0\" y=\"0\"/>") && drawing.contains("<c:chart "), "{drawing}");
        assert!(parts["xl/charts/chart1.xml"].contains("<c:f>Sheet1!$B$2:$B$4</c:f>"));
        assert!(parts.contains_key("xl/worksheets/sheet1.xml") && !parts.contains_key("xl/worksheets/sheet2.xml"));

        let mut again = Session::new();
        again.execute("file.open", json!({"name": "back.xlsx", "base64": crate::io::base64_encode(&bytes)})).unwrap();
        let wb = &again.doc().unwrap().wb;
        assert_eq!(names(&again), ["Chart1", "Sheet1"]);
        let back = wb.sheet(0).unwrap();
        assert!(back.chart_sheet && back.charts.len() == 1, "read back as a chart sheet");
        assert_eq!(back.charts[0].series[0].values, "Sheet1!$B$2:$B$4");
        assert_eq!(wb.active_sheet(), 0, "the chart sheet was the active tab");
    }

    #[test]
    fn cells_objects_and_its_chart_cannot_be_taken_from_a_chart_sheet() {
        let mut s = book();
        s.execute("insert.chartSheet", json!({})).unwrap();
        for (id, p) in [
            ("cell.set", json!({"cell": "A1", "input": "x"})),
            ("chart.delete", json!({})),
            ("insert.chartSheet", json!({})),
            ("insert.shape", json!({"kind": "rectangle"})),
        ] {
            let refused = s.execute(id, p).unwrap_err().to_string();
            assert!(refused.contains("chart"), "{id}: {refused}");
        }
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert!(sh.cells.is_empty() && sh.charts.len() == 1 && sh.shapes.is_empty());
        // The chart tools work on its chart.
        s.execute("chart.set", json!({"title": "Sales by month", "legend": "right"})).unwrap();
        assert_eq!(s.doc().unwrap().wb.active().unwrap().charts[0].title.as_deref(), Some("Sales by month"));
    }

    #[test]
    fn move_chart_to_a_new_sheet_and_back_onto_a_worksheet() {
        let mut s = book();
        let id = s.execute("insert.chart", json!({"type": "line"})).unwrap()["chart"].as_u64().unwrap();
        let moved = s.execute("chart.move", json!({"newSheet": "Sales chart"})).unwrap();
        assert_eq!((moved["index"].as_u64(), moved["chart"].as_u64()), (Some(0), Some(id)));
        assert_eq!(names(&s), ["Sales chart", "Sheet1"]);
        let wb = &s.doc().unwrap().wb;
        assert!(wb.sheet(1).unwrap().charts.is_empty());
        let chart = &wb.sheet(0).unwrap().charts[0];
        assert_eq!((chart.id, chart.anchor.width, chart.anchor.height), (id as u32, 912.0, 632.0));
        assert_eq!(wb.active_sheet(), 0);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(names(&s), ["Sheet1"]);
        assert_eq!(s.doc().unwrap().wb.sheet(0).unwrap().charts.len(), 1, "undone");
        s.execute("edit.redo", json!({})).unwrap();
        // Back onto a worksheet: the chart sheet goes, as in Excel.
        s.execute("chart.move", json!({"sheet": "Sheet1", "at": "D2"})).unwrap();
        assert_eq!(names(&s), ["Sheet1"]);
        let wb = &s.doc().unwrap().wb;
        let chart = &wb.sheet(0).unwrap().charts[0];
        assert_eq!((chart.id, chart.anchor.cell.a1()), (id as u32, "D2".to_string()));
        assert_eq!((chart.anchor.width, chart.anchor.height), (480.0, 288.0));
        // A chart sheet holds one chart.
        s.execute("chart.move", json!({"newSheet": true})).unwrap();
        s.execute("sheet.activate", json!({"sheet": 1})).unwrap();
        s.execute("insert.chart", json!({"range": "A1:B4"})).unwrap();
        let refused = s.execute("chart.move", json!({"sheet": "Chart1"})).unwrap_err().to_string();
        assert!(refused.contains("chart sheet"), "{refused}");
    }

    #[test]
    fn a_chart_sheet_is_renamed_moved_hidden_and_deleted_like_a_sheet() {
        let mut s = book();
        s.execute("insert.chartSheet", json!({"name": "Overview"})).unwrap();
        s.execute("sheet.rename", json!({"sheet": 0, "name": "Summary"})).unwrap();
        s.execute("sheet.move", json!({"sheet": 0, "to": 1})).unwrap();
        assert_eq!(names(&s), ["Sheet1", "Summary"]);
        let refused = s.execute("home.insertSheet", json!({"name": "summary"})).unwrap_err().to_string();
        assert!(refused.contains("chart sheet"), "{refused}");
        // The last visible worksheet stays.
        let refused = s.execute("home.deleteSheet", json!({"sheet": 0})).unwrap_err().to_string();
        assert!(refused.contains("at least one visible worksheet"), "{refused}");
        assert!(s.execute("sheet.hide", json!({"sheet": 0})).is_err());
        s.execute("sheet.hide", json!({"sheet": 1})).unwrap();
        s.execute("sheet.unhide", json!({"sheet": 1})).unwrap();
        s.execute("home.deleteSheet", json!({"sheet": 1})).unwrap();
        assert_eq!(names(&s), ["Sheet1"]);
    }
}
