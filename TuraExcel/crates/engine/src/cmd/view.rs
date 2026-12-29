//! View tab (sheet view state that's saved with the file) and Page Layout settings.

use serde_json::{Value as Json, json};
use turaexcel_core::RangeRef;
use turaexcel_model::{Orientation, Workbook};

use super::{
    CommandSpec, EngineError, Result, Session, always, bad, bool_param, cell_param, cell_param_on, cmd, edit, f64_param, has_doc, split_sheet,
    str_param, target_range, target_sheet, u32_param,
};

/// Register view, application-region and page-layout commands with their undo and query behavior.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "view.freezePanes",
            "Freeze Panes",
            ["View", "Window", "Freeze Panes"],
            None,
            "{sheet?, cell?: \"B2\" (rows above and columns left of it freeze); without `cell`, unfreezes a frozen sheet}",
            has_doc,
            freeze_panes
        ),
        cmd!("view.freezeTopRow", "Freeze Top Row", ["View", "Window", "Freeze Panes"], None, "{sheet?}", has_doc, |s, p| set_freeze(
            s,
            target_sheet(s, p)?,
            Some((1, 0))
        )),
        cmd!("view.freezeFirstColumn", "Freeze First Column", ["View", "Window", "Freeze Panes"], None, "{sheet?}", has_doc, |s, p| set_freeze(
            s,
            target_sheet(s, p)?,
            Some((0, 1))
        )),
        cmd!("view.unfreezePanes", "Unfreeze Panes", ["View", "Window", "Freeze Panes"], None, "{sheet?}", has_doc, |s, p| set_freeze(
            s,
            target_sheet(s, p)?,
            None
        )),
        cmd!("view.gridlines", "Gridlines", ["View", "Show"], None, "{on?}", has_doc, |s, p| sheet_flag(s, p, "gridlines")),
        cmd!("view.headings", "Headings", ["View", "Show"], None, "{on?}", has_doc, |s, p| sheet_flag(s, p, "headings")),
        cmd!("view.showZeros", "Show Zeros", [], None, "{on?}", has_doc, |s, p| sheet_flag(s, p, "zeros")),
        cmd!(
            noundo "view.showPageBreaks",
            "Show Page Breaks",
            [],
            None,
            "{sheet?, on?} → {on}: dashed page boundaries in Normal view (a display option, not saved with the file)",
            has_doc,
            show_page_breaks
        ),
        cmd!("view.showOutlineSymbols", "Show Outline Symbols", [], Some("Ctrl+8"), "{on?}", has_doc, |s, p| sheet_flag(s, p, "outlineSymbols")),
        cmd!("view.showObjects", "Show Objects", [], Some("Ctrl+6"), "{on?}", has_doc, show_objects),
        cmd!(
            "view.showSheetTabs",
            "Show Sheet Tabs",
            [],
            None,
            "{on?} (File › Options › Advanced, this workbook; toggles without `on`)",
            has_doc,
            |s, p| { workbook_view_flag(s, p, "sheetTabs") }
        ),
        cmd!(
            "view.showHorizontalScrollBar",
            "Show Horizontal Scroll Bar",
            [],
            None,
            "{on?} (this workbook; toggles without `on`)",
            has_doc,
            |s, p| { workbook_view_flag(s, p, "horizontal") }
        ),
        cmd!("view.showVerticalScrollBar", "Show Vertical Scroll Bar", [], None, "{on?} (this workbook; toggles without `on`)", has_doc, |s, p| {
            workbook_view_flag(s, p, "vertical")
        }),
        cmd!("view.rightToLeft", "Sheet Right-to-Left", ["Page Layout", "Sheet Options"], None, "{on?}", has_doc, |s, p| sheet_flag(s, p, "rtl")),
        cmd!(noundo "view.zoom", "Zoom", ["View", "Zoom"], None, "{percent: 10..400}", has_doc, zoom),
        cmd!(
            query "view.defaultZoom",
            "Default Zoom for New Workbooks",
            ["File", "Options", "General"],
            None,
            "{percent?: 10..400} → {percent} (application preference for new blank workbooks)",
            always,
            default_zoom
        ),
        cmd!(noundo "view.zoom100", "100%", ["View", "Zoom"], None, "{}", has_doc, |s, _| zoom(s, &json!({"percent": 100}))),
        cmd!(
            query "options.defaultAccounting",
            "Default Accounting Currency",
            [],
            None,
            "{currency?: auto|USD|EUR|GBP|CHF|INR, position?: auto|before|after} → {currency, position, symbol} (auto: the regional format's currency, the default)",
            always,
            default_accounting
        ),
        cmd!(query "view.formulaBar", "Formula Bar", ["View", "Show"], None, "{on?: bool}", always, |s, p| {
            s.prefs.formula_bar = bool_param(p, "on").unwrap_or(!s.prefs.formula_bar);
            Ok(json!({"on": s.prefs.formula_bar}))
        }),
        cmd!(
            noundo "app.region",
            "Region",
            [],
            None,
            "{region?: string} — sets the display and date-text region by tag or \"auto\" (host default); recalculates open workbooks without changing their dirty state. Refresh PivotTables separately. Machine input stays canonical; independent of interface language and not saved in XLSX. Without a region reports the current one → {region, name, decimal, group, dateOrder, shortDate, longDate, available: [tags]}",
            always,
            region
        ),
        cmd!(
            query "view.statusBar",
            "Customize Status Bar",
            [],
            None,
            "{average?, count?, numericalCount?, minimum?, maximum?, sum?: bool (the statistics shown for a selection; returns all six)}",
            always,
            status_bar
        ),
        cmd!(noundo "view.zoomToSelection", "Zoom to Selection", ["View", "Zoom"], None, "{viewWidth?, viewHeight?, fitZoomMultiplier?: a factor in (0,1] applied after fitting}", has_doc, zoom_selection),
        cmd!("pageLayout.orientation", "Orientation", ["Page Layout", "Page Setup"], None, "{orientation: portrait|landscape}", has_doc, orientation),
        CommandSpec {
            params: super::print::PAPER_COMMAND_PARAMS.size.as_str(),
            ..cmd!("pageLayout.size", "Size", ["Page Layout", "Page Setup"], None, "", has_doc, paper)
        },
        cmd!(
            "pageLayout.margins",
            "Margins",
            ["Page Layout", "Page Setup"],
            None,
            "{preset?: normal|wide|narrow, left?, right?, top?, bottom?, header?, footer? (inches)}",
            has_doc,
            margins
        ),
        cmd!(
            "pageLayout.printArea",
            "Set Print Area",
            ["Page Layout", "Page Setup", "Print Area"],
            None,
            "{sheet?: name or zero-based index, range?: A1:B2 or Sheet!A1:B2 (required when setting an inactive sheet), clear?: bool}",
            has_doc,
            print_area
        ),
        cmd!(
            "pageLayout.printTitles",
            "Print Titles",
            ["Page Layout", "Page Setup"],
            None,
            "{rows?: \"1:1\", cols?: \"A:A\"}",
            has_doc,
            print_titles
        ),
        cmd!(
            "pageLayout.scaleToFit",
            "Scale to Fit",
            ["Page Layout", "Scale to Fit"],
            None,
            "{scale?: 100, width?: pages, height?: pages}",
            has_doc,
            scale_fit
        ),
        cmd!("pageLayout.printGridlines", "Print Gridlines", ["Page Layout", "Sheet Options"], None, "{on?}", has_doc, |s, p| sheet_flag(
            s,
            p,
            "printGridlines"
        )),
        cmd!("pageLayout.printHeadings", "Print Headings", ["Page Layout", "Sheet Options"], None, "{on?}", has_doc, |s, p| sheet_flag(
            s,
            p,
            "printHeadings"
        )),
        cmd!(
            "pageLayout.breaks",
            "Breaks",
            ["Page Layout", "Page Setup"],
            None,
            "{insert?: bool, remove?: bool, reset?: bool, cell?}",
            has_doc,
            breaks
        ),
        cmd!(
            "pageLayout.headerFooter",
            "Header & Footer",
            ["Insert", "Text"],
            None,
            "{sheet?, header?: \"&C&P\", footer?: \"&CPage &P of &N\", differentFirst?: bool, differentOddEven?: bool, scaleWithDoc?: bool, alignWithMargins?: bool, firstHeader?, firstFooter?, evenHeader?, evenFooter?} or one section: {sheet?, page?: odd|even|first, part: header|footer, section: left|center|right, text: \"Page &[Page] of &[Pages]\"} (field names or codes) → {header, footer, differentFirst, differentOddEven, scaleWithDoc, alignWithMargins, firstHeader, firstFooter, evenHeader, evenFooter}",
            has_doc,
            header_footer
        ),
        cmd!(
            "pageLayout.headerPicture",
            "Picture",
            ["Header & Footer", "Header & Footer Elements"],
            None,
            "{sheet?, page?: odd|even|first, part?: header|footer, section?: left|center|right, path? | base64?, width?: points, height?: points, title?, at?: character in the section's text for &G} puts a picture in a header or footer section, adding &G to its text when it has none; {…, remove: true} takes it out with its &G → {page, part, section, width, height}",
            has_doc,
            header_picture
        ),
        cmd!(
            "pageLayout.theme",
            "Themes",
            ["Page Layout", "Themes"],
            None,
            "{name?: Craft|Slate|Meadow|Ember|Ocean|Orchid|Graphite, colors?: [12 hex], majorFont?, minorFont?} (without `name`, only the colors and fonts given change)",
            has_doc,
            theme
        ),
    ]
}

/// Sets or reports the formula date-text region; never opens a dialog.
fn region(s: &mut Session, p: &Json) -> Result<Json> {
    let r = match str_param(p, "region") {
        Some(tag) => s.set_region(tag)?,
        None if p.get("region").is_some_and(|v| !v.is_null()) => return Err(bad("app.region", "`region` must be a tag such as \"pt-BR\"")),
        None => s.region(),
    };
    let order = match r.date_order {
        turaexcel_core::region::DateOrder::Mdy => "MDY",
        turaexcel_core::region::DateOrder::Dmy => "DMY",
        turaexcel_core::region::DateOrder::Ymd => "YMD",
    };
    Ok(json!({
        "region": r.tag,
        "name": r.name,
        "decimal": r.decimal.to_string(),
        "group": if r.grouping == turaexcel_core::region::Grouping::None { String::new() } else { r.group.to_string() },
        "dateOrder": order,
        "shortDate": r.short_date,
        "longDate": r.long_date,
        "available": turaexcel_core::region::all().iter().map(|r| r.tag).collect::<Vec<_>>(),
    }))
}

fn freeze_panes(s: &mut Session, p: &Json) -> Result<Json> {
    let si = target_sheet(s, p)?;
    let d = s.doc()?;
    let sh = d.wb.sheet(si).ok_or(EngineError::NoDocument)?;
    if sh.freeze.is_some() && p.get("cell").is_none() {
        return set_freeze(s, si, None);
    }
    let at = match cell_param_on(s, p, "cell", si)? {
        Some(c) => c,
        None if si == d.wb.active_sheet() => d.selection.active,
        // The selection belongs to the active sheet.
        None => return Err(bad("view.freezePanes", "missing `cell`: the selection is on the active sheet")),
    };
    let top = sh.view_top_left;
    let rows = at.row.saturating_sub(top.row);
    let cols = at.col.saturating_sub(top.col);
    let _ = (rows, cols);
    let (rows, cols) = (at.row, at.col);
    set_freeze(s, si, if rows == 0 && cols == 0 { None } else { Some((rows, cols)) })
}

fn set_freeze(s: &mut Session, si: usize, f: Option<(u32, u32)>) -> Result<Json> {
    edit(s, |cx| {
        cx.sheet_mut(si)?.set_frozen_panes(f);
        Ok(json!({"freeze": f}))
    })
}

fn sheet_flag(s: &mut Session, p: &Json, which: &str) -> Result<Json> {
    edit(s, |cx| {
        let si = cx.sheet_index();
        let sh = cx.sheet_mut(si)?;
        let slot = match which {
            "gridlines" => &mut sh.show_gridlines,
            "headings" => &mut sh.show_headings,
            "zeros" => &mut sh.show_zeros,
            "outlineSymbols" => &mut sh.show_outline_symbols,
            "rtl" => &mut sh.right_to_left,
            "printGridlines" => &mut sh.print.gridlines,
            _ => &mut sh.print.headings,
        };
        *slot = bool_param(p, "on").unwrap_or(!*slot);
        Ok(json!({"on": *slot}))
    })
}

/// File › Options › Advanced › Display options for this workbook: the sheet tabs and the two
/// scroll bars, saved with the workbook (`<workbookView showSheetTabs … />`).
fn workbook_view_flag(s: &mut Session, p: &Json, which: &str) -> Result<Json> {
    edit(s, |cx| {
        let view = &mut cx.wb.view;
        let slot = match which {
            "sheetTabs" => &mut view.show_sheet_tabs,
            "horizontal" => &mut view.show_horizontal_scroll,
            _ => &mut view.show_vertical_scroll,
        };
        *slot = bool_param(p, "on").unwrap_or(!*slot);
        Ok(json!({"on": *slot}))
    })
}

/// Excel's Show page breaks: a display option of the sheet, so it neither records an undo step
/// nor marks a clean workbook as changed (like `set_view`).
fn show_page_breaks(s: &mut Session, p: &Json) -> Result<Json> {
    let si = target_sheet(s, p)?;
    let d = s.doc_mut()?;
    let dirty = d.is_dirty();
    let current = d.wb.sheet(si).is_some_and(|sh| sh.show_page_breaks);
    let on = bool_param(p, "on").unwrap_or(!current);
    if on != current {
        let wb = std::sync::Arc::make_mut(&mut d.wb);
        if let Some(sh) = wb.sheet_mut(si) {
            sh.show_page_breaks = on;
        }
        if !dirty {
            d.saved = d.wb.clone();
        }
    }
    Ok(json!({"on": on}))
}

/// Ctrl+6: hides every object, or shows them again. Placeholders (from a file) count as shown.
fn show_objects(s: &mut Session, p: &Json) -> Result<Json> {
    use turaexcel_model::ShowObjects;
    edit(s, |cx| {
        let on = bool_param(p, "on").unwrap_or(cx.wb.show_objects == ShowObjects::None);
        cx.wb.show_objects = if on { ShowObjects::All } else { ShowObjects::None };
        Ok(json!({"on": on}))
    })
}

/// Sets the application-wide Accounting preferences without needing a workbook.
fn default_accounting(s: &mut Session, p: &Json) -> Result<Json> {
    // An explicit null reads as "not given", as for the other optional parameters.
    if p.get("currency").is_some_and(|v| !v.is_null() && !v.as_str().is_some_and(|c| crate::ACCOUNTING_CURRENCIES.contains(&c))) {
        return Err(bad("options.defaultAccounting", "currency must be auto (the region's), USD, EUR, GBP, CHF or INR"));
    }
    if p.get("position").is_some_and(|v| !v.is_null() && !matches!(v.as_str(), Some("auto" | "before" | "after"))) {
        return Err(bad("options.defaultAccounting", "position must be auto, before or after"));
    }

    if let Some(currency) = str_param(p, "currency") {
        s.prefs.default_accounting_currency = currency.into();
        s.prefs.legacy_accounting_currency.clear();
    }
    if let Some(position) = str_param(p, "position") {
        s.prefs.accounting_symbol_position = position.into();
    }

    let (symbol, _) = crate::cmd::format::preferred_currency(&s.prefs, s.region());
    Ok(json!({
        "currency": s.prefs.accounting_currency(),
        "position": s.prefs.accounting_symbol_position,
        "symbol": symbol
    }))
}

fn status_bar(s: &mut Session, p: &Json) -> Result<Json> {
    let st = &mut s.prefs.status_bar;
    for (key, flag) in [
        ("average", &mut st.average),
        ("count", &mut st.count),
        ("numericalCount", &mut st.numerical_count),
        ("minimum", &mut st.minimum),
        ("maximum", &mut st.maximum),
        ("sum", &mut st.sum),
    ] {
        if let Some(on) = bool_param(p, key) {
            *flag = on;
        }
    }
    Ok(json!({
        "average": st.average,
        "count": st.count,
        "numericalCount": st.numerical_count,
        "minimum": st.minimum,
        "maximum": st.maximum,
        "sum": st.sum,
    }))
}

/// Read or change the default zoom without modifying an open workbook.
fn default_zoom(s: &mut Session, p: &Json) -> Result<Json> {
    if let Some(value) = p.get("percent") {
        let percent =
            value.as_u64().filter(|n| (10..=400).contains(n)).ok_or_else(|| bad("view.defaultZoom", "percent must be an integer from 10 to 400"))?;
        s.prefs.default_zoom = percent as u16;
        s.default_zoom_writes = s.default_zoom_writes.saturating_add(1);
    }
    // A stored value outside the range is read as new workbooks use it.
    Ok(json!({"percent": s.prefs.default_zoom.clamp(10, 400)}))
}

fn zoom(s: &mut Session, p: &Json) -> Result<Json> {
    let z = f64_param(p, "percent").ok_or_else(|| bad("view.zoom", "missing `percent`"))?.clamp(10.0, 400.0) as u16;
    let d = s.doc_mut()?;
    let dirty = d.is_dirty();
    let wb = std::sync::Arc::make_mut(&mut d.wb);
    let si = wb.active_sheet();
    if let Some(sh) = wb.sheet_mut(si) {
        sh.zoom = z;
        let remembered = &mut sh.view_zooms;
        if remembered.is_independent() {
            remembered.remember(sh.view, z);
        } else {
            // Shared zoom follows the active view, including when the file remembered another view.
            for saved in [&mut remembered.normal, &mut remembered.page_layout, &mut remembered.page_break_preview].into_iter().flatten() {
                *saved = z;
            }
        }
    }
    if !dirty {
        d.saved = d.wb.clone();
    }
    Ok(json!({"zoom": z}))
}

/// Zoom belongs to the window, not to the edits (Excel doesn't undo it, #2313): undo and redo keep
/// each sheet's current zoom when they swap in another snapshot of the workbook. Back at the saved
/// state, the zoom alone doesn't make the workbook dirty, as with `view.zoom`.
pub(crate) fn keep_zoom(d: &mut crate::DocState, now: &Workbook) {
    // Sheets have no stable id. A name missing from `now` is a rename being undone or redone, which
    // keeps the sheet count and position: the sheet is the one at the same index, under a name the
    // restored snapshot doesn't have.
    let renamed = |i: usize| {
        (now.sheets.len() == d.wb.sheets.len()).then(|| now.sheets.get(i)).flatten().filter(|sh| !d.wb.sheets.iter().any(|s| s.name == sh.name))
    };
    let current = |i: usize, name: &str| now.sheets.iter().find(|sh| sh.name == name).or_else(|| renamed(i)).map(|sh| (sh.zoom, sh.view_zooms));
    let changed: Vec<_> =
        d.wb.sheets
            .iter()
            .enumerate()
            .filter_map(|(i, sh)| current(i, &sh.name).filter(|zoom| *zoom != (sh.zoom, sh.view_zooms)).map(|zoom| (i, zoom)))
            .collect();
    if changed.is_empty() {
        return;
    }
    let saved = std::sync::Arc::ptr_eq(&d.wb, &d.saved);
    let wb = std::sync::Arc::make_mut(&mut d.wb);
    for (i, (zoom, remembered)) in changed {
        if let Some(sh) = wb.sheet_mut(i) {
            sh.zoom = zoom;
            sh.view_zooms = remembered;
        }
    }
    if saved {
        d.saved = d.wb.clone();
    }
}

fn zoom_selection(s: &mut Session, p: &Json) -> Result<Json> {
    let d = s.doc()?;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    let r = d.selection.current();
    let w = (sh.col_left(r.end.col + 1) - sh.col_left(r.start.col)).max(1.0);
    let h = (sh.row_top(r.end.row + 1) - sh.row_top(r.start.row)).max(1.0);
    let vw = f64_param(p, "viewWidth").unwrap_or(1200.0);
    let vh = f64_param(p, "viewHeight").unwrap_or(700.0);
    let z = ((vw / w).min(vh / h) * 100.0).clamp(10.0, 400.0).floor();
    // Apply display compensation after the fit clamp: a result capped at 400% used to
    // draw at 320% of a 1:1 grid. This input remains explicit when a command is replayed.
    let display = f64_param(p, "fitZoomMultiplier").filter(|v| *v > 0.0 && *v <= 1.0).unwrap_or(1.0);
    zoom(s, &json!({"percent": z * display}))
}

fn orientation(s: &mut Session, p: &Json) -> Result<Json> {
    let o = if str_param(p, "orientation") == Some("landscape") { Orientation::Landscape } else { Orientation::Portrait };
    edit(s, |cx| {
        let si = cx.sheet_index();
        cx.sheet_mut(si)?.print.orientation = o;
        Ok(Json::Null)
    })
}

fn paper(s: &mut Session, p: &Json) -> Result<Json> {
    // A known paper is stored under its table name; any other name is kept (it prints on Letter).
    let name = str_param(p, "paper").unwrap_or("Letter");
    let paper = turaexcel_model::paper::canonical(name).unwrap_or(name).to_string();
    edit(s, |cx| {
        let si = cx.sheet_index();
        cx.sheet_mut(si)?.print.paper = paper.clone();
        Ok(Json::Null)
    })
}

fn margins(s: &mut Session, p: &Json) -> Result<Json> {
    let preset = match str_param(p, "preset") {
        Some("wide") => Some([1.0, 1.0, 1.0, 1.0, 0.5, 0.5]),
        Some("narrow") => Some([0.25, 0.25, 0.75, 0.75, 0.3, 0.3]),
        Some("normal") => Some([0.7, 0.7, 0.75, 0.75, 0.3, 0.3]),
        _ => None,
    };
    edit(s, |cx| {
        let si = cx.sheet_index();
        let m = &mut cx.sheet_mut(si)?.print.margins;
        if let Some(pr) = preset {
            *m = pr;
        }
        for (i, k) in ["left", "right", "top", "bottom", "header", "footer"].iter().enumerate() {
            if let Some(v) = f64_param(p, k)
                && let Some(slot) = m.get_mut(i)
            {
                *slot = v.clamp(0.0, 20.0) as f32;
            }
        }
        Ok(Json::Null)
    })
}

fn print_area(s: &mut Session, p: &Json) -> Result<Json> {
    const CMD: &str = "pageLayout.printArea";
    let clear = bool_param(p, "clear").unwrap_or(false);
    let range = str_param(p, "range").or_else(|| str_param(p, "cell"));
    let explicit_sheet = p.get("sheet").filter(|v| !v.is_null());
    if let Some(sheet) = explicit_sheet
        && !sheet.is_string()
        && !sheet.as_u64().is_some_and(|i| usize::try_from(i).is_ok())
    {
        return Err(bad(CMD, "`sheet` must be a sheet name or zero-based index"));
    }
    let si = target_sheet(s, p)?;
    let wb = &s.doc()?.wb;
    // The shared resolver gives an explicit sheet precedence. Require agreement before editing.
    if explicit_sheet.is_some()
        && let Some((Some(name), _)) = range.map(split_sheet)
        && wb.sheet_index(&name) != Some(si)
    {
        return Err(bad(CMD, format!("range names sheet `{name}`, which does not match `sheet`")));
    }
    if !clear && range.is_none() && si != wb.active_sheet() {
        return Err(bad(CMD, "`range` is required when setting the print area of an inactive sheet"));
    }
    let r = target_range(s, p)?;
    edit(s, |cx| {
        cx.sheet_mut(si)?.print.print_area = if clear { None } else { Some(r) };
        Ok(Json::Null)
    })
}

fn print_titles(s: &mut Session, p: &Json) -> Result<Json> {
    // An absent key leaves that axis alone, and an empty or null value clears it — the same
    // reading `pageLayout.pageSetup` gives `titleRows`/`titleCols`. Assigning `None` for a
    // key that was never sent used to wipe the other axis.
    let axis = |key: &str, is_cols: bool| -> Result<Option<Option<(u32, u32)>>> {
        match p.get(key) {
            None => Ok(None),
            Some(Json::Null) => Ok(Some(None)),
            Some(Json::String(t)) if t.trim().is_empty() => Ok(Some(None)),
            Some(Json::String(t)) => match RangeRef::parse(t) {
                Some(r) => Ok(Some(Some(if is_cols { (r.start.col, r.end.col) } else { (r.start.row, r.end.row) }))),
                None => Err(bad("pageLayout.printTitles", format!("`{key}` is not a range: `{t}`"))),
            },
            Some(_) => Err(bad("pageLayout.printTitles", format!("`{key}` must be text like \"1:2\" or \"A:A\""))),
        }
    };
    let (rows, cols) = (axis("rows", false)?, axis("cols", true)?);
    edit(s, |cx| {
        let si = cx.sheet_index();
        let pr = &mut cx.sheet_mut(si)?.print;
        if let Some(t) = rows {
            pr.title_rows = t;
        }
        if let Some(t) = cols {
            pr.title_cols = t;
        }
        Ok(Json::Null)
    })
}

fn scale_fit(s: &mut Session, p: &Json) -> Result<Json> {
    edit(s, |cx| {
        let si = cx.sheet_index();
        let pr = &mut cx.sheet_mut(si)?.print;
        if let Some(sc) = f64_param(p, "scale") {
            pr.scale = sc.clamp(10.0, 400.0) as u16;
            pr.fit_to = None;
        }
        if p.get("width").is_some() || p.get("height").is_some() {
            pr.fit_to = Some((u32_param(p, "width").unwrap_or(0).min(32767) as u16, u32_param(p, "height").unwrap_or(0).min(32767) as u16));
        }
        Ok(Json::Null)
    })
}

fn breaks(s: &mut Session, p: &Json) -> Result<Json> {
    let at = cell_param(s, p, "cell")?.unwrap_or(s.doc()?.selection.active);
    let insert = bool_param(p, "insert").unwrap_or(false);
    let remove = bool_param(p, "remove").unwrap_or(false);
    let reset = bool_param(p, "reset").unwrap_or(false);
    edit(s, |cx| {
        let si = cx.sheet_index();
        let pr = &mut cx.sheet_mut(si)?.print;
        if reset {
            pr.row_breaks.clear();
            pr.col_breaks.clear();
            pr.row_break_extents.clear();
            pr.col_break_extents.clear();
        } else if insert || !remove {
            if at.row > 0 && !pr.row_breaks.contains(&at.row) {
                pr.row_breaks.push(at.row);
                pr.row_breaks.sort_unstable();
            }
            if at.col > 0 && !pr.col_breaks.contains(&at.col) {
                pr.col_breaks.push(at.col);
                pr.col_breaks.sort_unstable();
            }
        } else {
            pr.row_breaks.retain(|r| *r != at.row);
            pr.col_breaks.retain(|c| *c != at.col);
            // A break set here again crosses the whole sheet.
            pr.row_break_extents.remove(&at.row);
            pr.col_break_extents.remove(&at.col);
        }
        Ok(Json::Null)
    })
}

/// Excel keeps at most 255 characters per header or footer.
const MAX_HEADER_FOOTER: usize = 255;

fn header_footer(s: &mut Session, p: &Json) -> Result<Json> {
    const CMD: &str = "pageLayout.headerFooter";
    let si = target_sheet(s, p)?;
    let cap = |t: &str| t.chars().take(MAX_HEADER_FOOTER).collect::<String>();
    // One section edited in place (Page Layout view).
    let section = match (str_param(p, "part"), str_param(p, "section")) {
        (None, None) => None,
        _ => {
            let (page, footer, idx) = hf_section(CMD, p)?;
            Some((page, footer, idx, super::print::fields_to_codes(str_param(p, "text").unwrap_or(""))))
        }
    };
    edit(s, |cx| {
        let pr = &mut cx.sheet_mut(si)?.print;
        if let Some(h) = str_param(p, "header") {
            pr.header = cap(h);
        }
        if let Some(f) = str_param(p, "footer") {
            pr.footer = cap(f);
        }
        for (key, slot) in [
            ("firstHeader", &mut pr.first_header),
            ("firstFooter", &mut pr.first_footer),
            ("evenHeader", &mut pr.even_header),
            ("evenFooter", &mut pr.even_footer),
        ] {
            if let Some(t) = str_param(p, key) {
                *slot = cap(t);
            }
        }
        if let Some(on) = bool_param(p, "differentFirst") {
            pr.different_first = on;
        }
        if let Some(on) = bool_param(p, "differentOddEven") {
            pr.different_odd_even = on;
        }
        if let Some(on) = bool_param(p, "scaleWithDoc") {
            pr.hf_scale_with_doc = on;
        }
        if let Some(on) = bool_param(p, "alignWithMargins") {
            pr.hf_align_with_margins = on;
        }
        if let Some((page, footer, idx, text)) = &section {
            let spec = pr.hf_mut(*page, *footer);
            let mut parts = super::print::split_header_footer(spec);
            if let Some(slot) = parts.get_mut(*idx) {
                *slot = text.clone();
            }
            *spec = cap(&super::print::join_header_footer(&parts));
        }
        drop_unshown_pictures(pr);
        Ok(json!({
            "header": pr.header,
            "footer": pr.footer,
            "differentFirst": pr.different_first,
            "differentOddEven": pr.different_odd_even,
            "scaleWithDoc": pr.hf_scale_with_doc,
            "alignWithMargins": pr.hf_align_with_margins,
            "firstHeader": pr.first_header,
            "firstFooter": pr.first_footer,
            "evenHeader": pr.even_header,
            "evenFooter": pr.even_footer,
        }))
    })
}

/// The header or footer section a command names: `page` (odd, even, first), `part` (header,
/// footer) and `section` (left, center, right), each with its default.
fn hf_section(cmd: &str, p: &Json) -> Result<(turaexcel_model::HfPage, bool, usize)> {
    let footer = match str_param(p, "part").unwrap_or("header") {
        "header" => false,
        "footer" => true,
        other => return Err(bad(cmd, format!("`part` must be header or footer, not `{other}`"))),
    };
    let idx = match str_param(p, "section").unwrap_or("center") {
        "left" => 0usize,
        "center" | "centre" => 1,
        "right" => 2,
        other => return Err(bad(cmd, format!("`section` must be left, center or right, not `{other}`"))),
    };
    let page = match str_param(p, "page") {
        None => turaexcel_model::HfPage::Odd,
        Some(id) => turaexcel_model::HfPage::parse(id).ok_or_else(|| bad(cmd, format!("`page` must be odd, even or first, not `{id}`")))?,
    };
    Ok((page, footer, idx))
}

/// A picture shows only where its section's text has `&G`: one whose code was edited out goes,
/// as in Excel.
fn drop_unshown_pictures(pr: &mut turaexcel_model::PrintSettings) {
    let shown: Vec<bool> = pr
        .hf_pictures
        .iter()
        .map(|q| {
            super::print::split_header_footer(pr.hf(q.page, q.footer)).get(usize::from(q.section)).is_some_and(|t| super::print::has_picture_code(t))
        })
        .collect();
    let mut keep = shown.into_iter();
    pr.hf_pictures.retain(|_| keep.next().unwrap_or(false));
}

/// Most bytes of a header or footer picture.
const MAX_HF_PICTURE: usize = 16 * 1024 * 1024;
/// Largest side of a header or footer picture, in points (22 inches, Excel's largest page).
const MAX_HF_PICTURE_SIDE: f32 = 22.0 * 72.0;

/// The picture a `pageLayout.headerPicture` call gives, sized as asked or at its own size (96
/// pixels to the inch); `None` when it asks for none (a dialog then opens).
fn hf_picture_param(
    cmd: &str,
    p: &Json,
    (page, footer, section): (turaexcel_model::HfPage, bool, usize),
) -> Result<Option<turaexcel_model::HfPicture>> {
    let data = if let Some(b) = str_param(p, "base64") {
        crate::io::base64_decode(b).ok_or_else(|| bad(cmd, "invalid base64"))?
    } else if let Some(path) = str_param(p, "path").filter(|p| !p.is_empty()) {
        crate::io::read_file(path)?
    } else {
        return Ok(None);
    };
    if data.len() > MAX_HF_PICTURE {
        return Err(bad(cmd, "header and footer pictures must be at most 16 MiB"));
    }
    let mime = match image::guess_format(&data) {
        Ok(image::ImageFormat::Png) => "image/png",
        Ok(image::ImageFormat::Jpeg) => "image/jpeg",
        Ok(image::ImageFormat::Gif) => "image/gif",
        Ok(image::ImageFormat::Bmp) => "image/bmp",
        _ => return Err(bad(cmd, "choose a PNG, JPEG, GIF or BMP picture")),
    };
    let (w, h) = crate::io::image_size(&data).filter(|(w, h)| *w > 0 && *h > 0).ok_or_else(|| bad(cmd, "the picture could not be read"))?;
    let (nat_w, nat_h) = (w as f32 * 0.75, h as f32 * 0.75);
    let side = |key: &str| -> Result<Option<f32>> {
        match f64_param(p, key) {
            None => Ok(None),
            Some(v) if v.is_finite() && v > 0.0 => Ok(Some((v as f32).min(MAX_HF_PICTURE_SIDE))),
            Some(_) => Err(bad(cmd, format!("`{key}` must be a positive number of points"))),
        }
    };
    let (width, height) = match (side("width")?, side("height")?) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w * nat_h / nat_w),
        (None, Some(h)) => (h * nat_w / nat_h, h),
        (None, None) => (nat_w, nat_h),
    };
    let title = str_param(p, "title").or_else(|| str_param(p, "alt")).unwrap_or("").chars().take(255).collect();
    Ok(Some(turaexcel_model::HfPicture {
        page,
        footer,
        section: section as u8,
        data: data.into(),
        mime: mime.into(),
        width: width.clamp(0.75, MAX_HF_PICTURE_SIDE),
        height: height.clamp(0.75, MAX_HF_PICTURE_SIDE),
        title,
    }))
}

/// Header & Footer › Picture: a picture in one section of a header or footer, or none.
fn header_picture(s: &mut Session, p: &Json) -> Result<Json> {
    const CMD: &str = "pageLayout.headerPicture";
    let si = target_sheet(s, p)?;
    let (page, footer, idx) = hf_section(CMD, p)?;
    let remove = bool_param(p, "remove").unwrap_or(false);
    let picture = if remove { None } else { hf_picture_param(CMD, p, (page, footer, idx))? };
    if !remove && picture.is_none() {
        let mut params = p.clone();
        if let Some(o) = params.as_object_mut() {
            o.insert("sheet".into(), json!(si));
        }
        s.ui_requests.push(crate::UiRequest::Dialog("headerPicture".into(), params));
        return Ok(Json::Null);
    }
    let kept = s.doc()?.wb.sheet(si).and_then(|sh| sh.preserved.as_deref()).is_some_and(|k| k.elements.iter().any(|e| e.slot == "legacyDrawingHF"));
    if kept {
        return Err(EngineError::Other(
            "This sheet's header and footer pictures came from its file in a form TuraExcel keeps unchanged but can't edit, so no picture can be added or removed here.".into(),
        ));
    }
    let at = u32_param(p, "at").map(|n| n as usize);
    edit(s, |cx| {
        let pr = &mut cx.sheet_mut(si)?.print;
        pr.hf_pictures.retain(|q| !(q.page == page && q.footer == footer && usize::from(q.section) == idx));
        let spec = pr.hf_mut(page, footer);
        let mut parts = super::print::split_header_footer(spec);
        if let Some(text) = parts.get_mut(idx) {
            if remove {
                *text = super::print::without_picture_code(text);
            } else if !super::print::has_picture_code(text) {
                let at = text.char_indices().nth(at.unwrap_or(0)).map_or(text.len(), |(b, _)| b);
                text.insert_str(at, "&G");
            }
        }
        *spec = super::print::join_header_footer(&parts).chars().take(MAX_HEADER_FOOTER).collect();
        let size = picture.as_ref().map(|q| (q.width, q.height));
        if let Some(pic) = picture.clone() {
            pr.hf_pictures.push(pic);
        }
        drop_unshown_pictures(pr);
        let (width, height) = size.unwrap_or_default();
        let section = ["left", "center", "right"][idx.min(2)];
        Ok(json!({"page": page.id(), "part": if footer { "footer" } else { "header" }, "section": section, "width": width, "height": height}))
    })
}

/// TuraExcel's own theme set (original palettes).
pub fn themes() -> Vec<(&'static str, [u32; 12])> {
    vec![
        ("Craft", [0xFFFFFF, 0x000000, 0xE8E8E8, 0x0E2841, 0x156082, 0xE97132, 0x196B24, 0x0F9ED5, 0xA02B93, 0x4EA72E, 0x467886, 0x96607D]),
        ("Slate", [0xFFFFFF, 0x1F2328, 0xEEF1F4, 0x3B4652, 0x4F6D8A, 0x8AA1B8, 0xC27C4C, 0x6F9A72, 0x9D6C9B, 0xD3B25A, 0x2F6FB0, 0x7A5C8F]),
        ("Meadow", [0xFFFFFF, 0x16241A, 0xEEF4EA, 0x2E4A33, 0x4D8B3F, 0x9BC53D, 0xE4B33A, 0x2E8C83, 0xC4643C, 0x7B6A9E, 0x2B7A57, 0x6E7F3A]),
        ("Ember", [0xFFFFFF, 0x2A1A14, 0xF6EEE8, 0x5A2E1E, 0xD9532B, 0xF2994A, 0xF2C94C, 0x8C3B2E, 0x4A6FA5, 0x6F8F4E, 0xB5472A, 0x8C6A5A]),
        ("Ocean", [0xFFFFFF, 0x0B1E2D, 0xE8F1F7, 0x123A5A, 0x1F78B4, 0x33A6CC, 0x52C7B8, 0x3B5BA5, 0xF2A65A, 0x8E6CB8, 0x1A6FA8, 0x6A7FB0]),
        ("Orchid", [0xFFFFFF, 0x24152B, 0xF3EDF6, 0x4B2C5E, 0x8E44AD, 0xC56CF0, 0xF78FB3, 0x3DC1D3, 0xF5CD79, 0x63CDDA, 0x7E3FA0, 0xB066B0]),
        ("Graphite", [0xFFFFFF, 0x111111, 0xEDEDED, 0x333333, 0x595959, 0x7F7F7F, 0xA5A5A5, 0x3C78D8, 0xCC4125, 0x6AA84F, 0x3C78D8, 0x8E7CC3]),
    ]
}

fn theme(s: &mut Session, p: &Json) -> Result<Json> {
    let (major, minor) = (str_param(p, "majorFont"), str_param(p, "minorFont"));
    let some = p.get("colors").is_some() || major.is_some() || minor.is_some();
    let name = str_param(p, "name").or((!some).then_some("Craft"));
    let colors = colors_param("pageLayout.theme", p, name)?;
    edit(s, |cx| {
        let theme = &mut cx.wb.theme;
        if let Some(name) = name {
            // TuraExcel's themes have no fonts of their own: those stay, under their name.
            theme.font_scheme = theme.font_scheme_name().to_string();
            (theme.name, theme.color_scheme) = (name.to_string(), String::new());
            if theme.font_scheme == theme.name {
                theme.font_scheme.clear();
            }
        }
        theme.colors = colors.unwrap_or(theme.colors);
        cx.wb.set_theme_fonts(major, minor);
        turaexcel_xlsx::refresh_look_colors(&mut cx.wb);
        Ok(Json::Null)
    })
}

/// The `colors` of `p`, or else those of TuraExcel's theme `name`; `None` when neither is given.
fn colors_param(cmd: &str, p: &Json, name: Option<&str>) -> Result<Option<[u32; 12]>> {
    let given = p.get("colors").and_then(Json::as_array).and_then(|a| {
        let v: Vec<u32> = a.iter().filter_map(|c| c.as_str().and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok())).collect();
        <[u32; 12]>::try_from(v).ok()
    });
    match (given, name) {
        (Some(colors), _) => Ok(Some(colors)),
        (None, Some(name)) => {
            let known = themes().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, c)| c);
            known.map(Some).ok_or_else(|| bad(cmd, format!("unknown theme `{name}`")))
        }
        (None, None) if p.get("colors").is_some() => Err(bad(cmd, "`colors` must be 12 colors like #1F78B4")),
        (None, None) => Ok(None),
    }
}

/// Changes the colours of the theme: to `colors`, or to the set of TuraExcel's theme `name`.
pub(super) fn theme_colors(s: &mut Session, p: &Json) -> Result<Json> {
    let again = s.doc()?.wb.theme.color_scheme_name().to_string();
    let name = str_param(p, "name").or(p.get("colors").is_none().then_some(again.as_str()));
    let colors = colors_param("pageLayout.themeColors", p, name)?;
    edit(s, |cx| {
        let theme = &mut cx.wb.theme;
        if let Some(name) = name {
            theme.color_scheme = if name == theme.name { String::new() } else { name.to_string() };
        }
        theme.colors = colors.unwrap_or(theme.colors);
        turaexcel_xlsx::refresh_look_colors(&mut cx.wb);
        Ok(Json::Null)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use turaexcel_core::CellRef;

    #[test]
    fn imported_view_zooms_restore_across_switches_edits_and_reopen() {
        use turaexcel_model::{SheetViewMode, SheetViewZooms};

        let mut wb = Workbook::new();
        let sh = wb.sheet_mut(0).unwrap();
        sh.view = SheetViewMode::PageLayout;
        sh.zoom = 85;
        sh.view_zooms = SheetViewZooms { normal: Some(130), page_layout: Some(85), page_break_preview: Some(67) };
        let bytes = crate::io::save_bytes(&wb, "view.xlsx").unwrap();
        let mut s = Session::new();
        s.execute("file.open", json!({"name": "view.xlsx", "base64": crate::io::base64_encode(&bytes)})).unwrap();
        let zoom = |s: &Session| s.doc().unwrap().wb.active().unwrap().zoom;
        assert_eq!(zoom(&s), 85);
        for (id, want) in [("view.normal", 130), ("view.pageBreakPreview", 67), ("view.pageLayout", 85)] {
            s.execute(id, json!({})).unwrap();
            assert_eq!(zoom(&s), want);
        }
        assert!(!s.doc().unwrap().is_dirty());
        s.execute("cell.set", json!({"cell": "A1", "input": "Edit"})).unwrap();
        s.execute("view.zoom", json!({"percent": 92})).unwrap();
        s.execute("view.normal", json!({})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        assert!(!s.doc().unwrap().is_dirty());
        assert_eq!(zoom(&s), 130);
        s.execute("view.pageLayout", json!({})).unwrap();
        assert_eq!(zoom(&s), 92);
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(zoom(&s), 92);
        let saved = crate::io::save_bytes(&s.doc().unwrap().wb, "view.xlsx").unwrap();
        let (back, _) = crate::io::open_bytes("view.xlsx", &saved).unwrap();
        assert_eq!(back.active().unwrap().view_zooms, SheetViewZooms { normal: Some(130), page_layout: Some(92), page_break_preview: Some(67) });

        let mut fresh = Session::new();
        fresh.new_workbook();
        fresh.execute("view.zoom", json!({"percent": 115})).unwrap();
        fresh.execute("view.pageLayout", json!({})).unwrap();
        assert_eq!(zoom(&fresh), 115);
        fresh.execute("view.zoom", json!({"percent": 90})).unwrap();
        fresh.execute("view.normal", json!({})).unwrap();
        assert_eq!(zoom(&fresh), 90);
        assert!(!fresh.doc().unwrap().is_dirty());
    }

    #[test]
    fn shared_view_zoom_updates_the_saved_normal_zoom_without_adding_other_attributes() {
        use std::io::{Cursor, Read};
        use turaexcel_model::{SheetViewMode, SheetViewZooms};

        for (initial_zoom, normal) in [(130, Some(130)), (100, None)] {
            let mut wb = Workbook::new();
            let sh = wb.sheet_mut(0).unwrap();
            sh.zoom = initial_zoom;
            sh.view_zooms.normal = normal;
            let seed = crate::io::save_bytes(&wb, "shared.xlsx").unwrap();
            let mut s = Session::new();
            s.execute("file.open", json!({"name": "shared.xlsx", "base64": crate::io::base64_encode(&seed)})).unwrap();

            let view_state = |s: &Session| {
                let sh = s.doc().unwrap().wb.active().unwrap();
                (sh.view, sh.zoom, sh.view_zooms)
            };
            let before = SheetViewZooms { normal, ..Default::default() };
            assert_eq!(view_state(&s), (SheetViewMode::Normal, initial_zoom, before));
            s.execute("view.pageLayout", json!({})).unwrap();
            assert_eq!(view_state(&s), (SheetViewMode::PageLayout, initial_zoom, before));
            s.execute("view.zoom", json!({"percent": 90})).unwrap();
            let edited = view_state(&s);
            let doc = s.doc().unwrap();
            assert!(!doc.is_dirty());
            assert!(doc.undo.is_empty() && doc.redo.is_empty());

            let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
            let mut reopened = Session::new();
            reopened.execute("file.open", json!({"name": "saved.xlsx", "base64": saved["base64"]})).unwrap();
            let (mode, zoom, remembered) = view_state(&reopened);
            assert_eq!((mode, zoom), (SheetViewMode::PageLayout, 90));
            reopened.execute("view.normal", json!({})).unwrap();
            let (mode, zoom, _) = view_state(&reopened);
            assert_eq!((mode, zoom), (SheetViewMode::Normal, 90));
            assert!(!reopened.doc().unwrap().is_dirty());

            let expected = SheetViewZooms { normal: normal.map(|_| 90), ..Default::default() };
            assert_eq!(edited, (SheetViewMode::PageLayout, 90, expected));
            assert_eq!(remembered.normal, expected.normal);
            let bytes = crate::io::base64_decode(saved["base64"].as_str().unwrap()).unwrap();
            let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
            let mut xml = String::new();
            archive.by_name("xl/worksheets/sheet1.xml").unwrap().read_to_string(&mut xml).unwrap();
            assert!(xml.contains(r#" view="pageLayout""#), "{xml}");
            assert!(xml.contains(r#" zoomScale="90""#), "{xml}");
            if normal.is_some() {
                assert!(xml.contains(r#" zoomScaleNormal="90""#), "{xml}");
            } else {
                assert!(!xml.contains(" zoomScaleNormal="), "{xml}");
            }
            assert!(!xml.contains(" zoomScalePageLayoutView="), "{xml}");
            assert!(!xml.contains(" zoomScaleSheetLayoutView="), "{xml}");
        }
    }

    #[test]
    fn zoom_100_resets_the_active_sheet_zoom() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("view.zoom", json!({"percent": 150})).unwrap();
        assert_eq!(s.execute("view.zoom100", json!({})).unwrap()["zoom"], 100);
        assert_eq!(s.doc().unwrap().wb.active().unwrap().zoom, 100);
    }

    #[test]
    fn default_accounting_preferences_work_through_the_engine() {
        let mut s = Session::new();
        assert!(s.commands().iter().any(|c| c.id == "options.defaultAccounting"));

        // Headless, the region is en-US: the automatic currency is the dollar.
        let defaults = json!({"currency": "auto", "position": "auto", "symbol": "$"});
        assert_eq!(s.execute("options.defaultAccounting", json!({})).unwrap(), defaults);

        let changed = json!({"currency": "EUR", "position": "after"});
        assert_eq!(s.execute("options.defaultAccounting", changed).unwrap(), json!({"currency": "EUR", "position": "after", "symbol": "€"}));

        assert!(s.execute("options.defaultAccounting", json!({"currency": "JPY", "position": "before"})).is_err());
        assert!(s.execute("options.defaultAccounting", json!({"position": "invalid"})).is_err());
        // An explicit null is "not given".
        assert_eq!(
            s.execute("options.defaultAccounting", json!({"currency": null, "position": "before"})).unwrap(),
            json!({"currency": "EUR", "position": "before", "symbol": "€"})
        );
        s.execute("options.defaultAccounting", json!({"position": "after"})).unwrap();
        assert_eq!(s.prefs.default_accounting_currency, "EUR");
        assert_eq!(s.prefs.accounting_symbol_position, "after");
    }

    #[test]
    fn zoom_to_selection_applies_display_compensation_after_capping_fit() {
        let mut s = Session::new();
        s.new_workbook();
        for (params, expected) in [(json!({}), 400), (json!({"fitZoomMultiplier": 0.8}), 320), (json!({"fitZoomMultiplier": 1e308}), 400)] {
            assert_eq!(s.execute("view.zoomToSelection", params).unwrap()["zoom"], expected);
        }
        assert_eq!(s.execute("view.zoom", json!({"percent": 400})).unwrap()["zoom"], 400);
    }

    #[test]
    fn zooming_is_not_an_undo_step() {
        // Excel keeps zoom on the window, not in the edit history (#2313): wheel, slider, dialog,
        // 100% and Zoom to Selection leave Undo and Redo alone.
        let mut s = Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
        s.execute("cell.set", json!({"cell": "A2", "input": "y"})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        let (undo, redo) = s.doc().map(|d| (d.undo.len(), d.redo.len())).unwrap();
        for (id, params, zoom) in [
            ("view.zoom", json!({"percent": 150}), 150),
            ("view.zoomToSelection", json!({"viewWidth": 1200, "viewHeight": 700}), 400),
            ("view.zoom100", json!({}), 100),
        ] {
            s.execute(id, params).unwrap();
            let d = s.doc().unwrap();
            assert_eq!(d.wb.active().unwrap().zoom, zoom, "{id}");
            assert_eq!((d.undo.len(), d.redo.len()), (undo, redo), "{id} touched the history");
        }
        let a1 = CellRef::parse("A1").unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        assert!(s.doc().unwrap().wb.active().unwrap().value(a1).is_empty(), "Ctrl+Z after zooming undoes the last edit");
    }

    #[test]
    fn undo_and_redo_keep_the_current_zoom() {
        let mut s = Session::new();
        s.new_workbook();
        let zoom = |s: &Session| s.doc().unwrap().wb.active().unwrap().zoom;
        s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
        s.execute("view.zoom", json!({"percent": 200})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        assert!(s.doc().unwrap().wb.active().unwrap().value(CellRef::parse("A1").unwrap()).is_empty());
        assert_eq!(zoom(&s), 200, "undo keeps the zoom");
        // Back at the state on disk: the zoom alone doesn't make the workbook dirty, as in `zoom`.
        assert!(!s.doc().unwrap().is_dirty());
        s.execute("view.zoom", json!({"percent": 50})).unwrap();
        s.execute("edit.redo", json!({})).unwrap();
        assert!(!s.doc().unwrap().wb.active().unwrap().value(CellRef::parse("A1").unwrap()).is_empty());
        assert_eq!(zoom(&s), 50, "redo keeps the zoom");
    }

    #[test]
    fn undoing_a_rename_keeps_the_current_zoom() {
        let mut s = Session::new();
        s.new_workbook();
        let active = |s: &Session| {
            let sh = s.doc().unwrap().wb.active().unwrap();
            (sh.name.clone(), sh.zoom)
        };
        let before = active(&s).0;
        s.execute("sheet.rename", json!({"name": "Data"})).unwrap();
        s.execute("view.zoom", json!({"percent": 150})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(active(&s), (before, 150), "undoing the rename keeps the zoom");
        s.execute("view.zoom", json!({"percent": 75})).unwrap();
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(active(&s), ("Data".to_string(), 75), "redoing the rename keeps the zoom");
    }

    #[test]
    fn undoing_several_steps_keeps_each_sheet_its_own_zoom() {
        // Adding C then deleting B leaves as many sheets as before under other names: across both
        // steps at once, that looks like B renamed to C, and C's zoom used to land on B.
        let mut s = Session::new();
        s.new_workbook();
        let zoom = |s: &Session, name: &str| {
            let wb = &s.doc().unwrap().wb;
            wb.sheet(wb.sheet_index(name).unwrap()).unwrap().zoom
        };
        let names = |s: &Session| s.doc().unwrap().wb.sheets.iter().map(|sh| sh.name.clone()).collect::<Vec<_>>();
        let first = names(&s)[0].clone();
        s.execute("home.insertSheet", json!({"name": "B", "before": 1})).unwrap();
        s.execute("home.insertSheet", json!({"name": "C", "before": 2})).unwrap();
        s.execute("home.deleteSheet", json!({"sheet": "B"})).unwrap();
        s.execute("sheet.activate", json!({"sheet": "C"})).unwrap();
        s.execute("view.zoom", json!({"percent": 150})).unwrap();
        s.execute("edit.undo", json!({"steps": 2})).unwrap();
        assert_eq!(names(&s), [first.clone(), "B".to_string()]);
        assert_eq!(zoom(&s, "B"), 100, "B never had C's zoom");
        s.execute("sheet.activate", json!({"sheet": "B"})).unwrap();
        s.execute("view.zoom", json!({"percent": 80})).unwrap();
        s.execute("edit.redo", json!({"steps": 2})).unwrap();
        assert_eq!(names(&s), [first, "C".to_string()]);
        assert_eq!(zoom(&s, "C"), 150, "C gets its own zoom back, not B's");
    }

    #[test]
    fn formula_bar_toggles_without_a_workbook_and_defaults_to_shown() {
        let mut s = Session::new();
        assert!(s.prefs.formula_bar);
        assert_eq!(s.execute("view.formulaBar", json!({})).unwrap()["on"], false);
        assert_eq!(s.execute("view.formulaBar", json!({"on": true})).unwrap()["on"], true);
        // A prefs.json saved before the option existed keeps the formula bar shown.
        let old: crate::Prefs = serde_json::from_str(r#"{"userName": "Ann"}"#).unwrap();
        assert!(old.formula_bar);
    }

    /// New workbooks use the configured default without changing open workbooks.
    #[test]
    fn default_zoom_applies_only_to_new_workbooks() {
        let mut s = Session::new();
        s.new_workbook();

        assert_eq!(s.doc().unwrap().wb.active().unwrap().zoom, 100);

        let result = s.execute("view.defaultZoom", json!({"percent": 175})).unwrap();
        assert_eq!(result["percent"], 175);

        // Changing the preference must not alter the current workbook.
        assert_eq!(s.doc().unwrap().wb.active().unwrap().zoom, 100);

        s.prefs.sheets_in_new_workbook = 3;
        s.execute("file.new", json!({})).unwrap();

        let wb = &s.doc().unwrap().wb;
        assert_eq!(wb.sheets.len(), 3);
        assert!(wb.sheets.iter().all(|sh| sh.zoom == 175));

        // A sheet-specific zoom must not overwrite the default preference.
        s.execute("view.zoom", json!({"percent": 80})).unwrap();
        assert_eq!(s.doc().unwrap().wb.active().unwrap().zoom, 80);
        assert_eq!(s.prefs.default_zoom, 175);

        // Another new workbook still uses the preference.
        s.execute("file.new", json!({})).unwrap();
        assert!(s.doc().unwrap().wb.sheets.iter().all(|sh| sh.zoom == 175));
    }

    /// Validate the supported zoom range and compatibility with older preferences.
    #[test]
    fn default_zoom_validates_values_and_persists_with_old_prefs_compatibility() {
        let mut s = Session::new();

        assert_eq!(s.execute("view.defaultZoom", json!({})).unwrap()["percent"], 100);

        for invalid in [json!(9), json!(401), json!(-1), json!(125.5), json!("150"), Json::Null] {
            assert!(s.execute("view.defaultZoom", json!({"percent": invalid})).is_err());
            assert_eq!(s.prefs.default_zoom, 100);
        }

        for valid in [10, 150, 400] {
            assert_eq!(s.execute("view.defaultZoom", json!({"percent": valid})).unwrap()["percent"], valid);
        }

        let saved = serde_json::to_value(&s.prefs).unwrap();
        assert_eq!(saved["defaultZoom"], 400);

        let restored: crate::Prefs = serde_json::from_value(saved).unwrap();
        assert_eq!(restored.default_zoom, 400);

        // Settings files created before this preference existed remain valid.
        let old: crate::Prefs = serde_json::from_str(r#"{"userName":"Legacy User"}"#).unwrap();
        assert_eq!(old.default_zoom, 100);
    }

    /// A stored value outside the range reads back as new workbooks use it.
    #[test]
    fn default_zoom_reads_back_as_new_workbooks_use_it() {
        let mut s = Session::new();
        s.prefs.default_zoom = 5;
        let read = s.execute("view.defaultZoom", json!({})).unwrap()["percent"].as_u64().unwrap();
        s.new_workbook();
        assert_eq!(read, u64::from(s.doc().unwrap().wb.active().unwrap().zoom));
    }

    #[test]
    fn status_bar_statistics_default_to_average_count_and_sum_and_turn_on_one_at_a_time() {
        let mut s = Session::new();
        let all = json!({"average": true, "count": true, "numericalCount": false, "minimum": false, "maximum": false, "sum": true});
        assert_eq!(s.execute("view.statusBar", json!({})).unwrap(), all);
        let r = s.execute("view.statusBar", json!({"minimum": true, "sum": false, "count": "yes"})).unwrap();
        assert_eq!(r, json!({"average": true, "count": true, "numericalCount": false, "minimum": true, "maximum": false, "sum": false}));
        assert!(s.prefs.status_bar.minimum && !s.prefs.status_bar.sum);
        // A prefs.json saved before the option existed, or with only some of the six, keeps the defaults for the rest.
        let old: crate::Prefs = serde_json::from_str(r#"{"userName": "Ann"}"#).unwrap();
        assert_eq!(old.status_bar, crate::StatusBarStats::default());
        let part: crate::Prefs = serde_json::from_str(r#"{"statusBar": {"maximum": true}}"#).unwrap();
        assert!(part.status_bar.maximum && part.status_bar.average && part.status_bar.sum && !part.status_bar.minimum);
        let saved = serde_json::to_value(&s.prefs).unwrap();
        assert_eq!(saved["statusBar"]["minimum"], true);
        assert_eq!(saved["statusBar"]["numericalCount"], false);
    }
}
