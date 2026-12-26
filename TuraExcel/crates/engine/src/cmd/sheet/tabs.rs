use super::{Arc, Ctx, EngineError, Json, Result, Session, Sheet, Visibility, bad, bool_param, edit, json, ok, str_param, target_sheet};

pub(super) fn insert_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    if s.doc()?.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    let name = match str_param(p, "name") {
        Some(n) => n.to_string(),
        None => s.doc()?.wb.next_sheet_name(),
    };
    s.doc()?.wb.check_sheet_name(&name, None).map_err(EngineError::Other)?;
    let d = s.doc_mut()?;
    let before = p.get("before").and_then(Json::as_u64).map(|v| v as usize);
    let idx = edit_doc(d, |cx| {
        // Excel inserts before the active sheet; the "+" button appends after it.
        let at = before.unwrap_or(cx.wb.active_sheet() + 1).min(cx.wb.sheets.len());
        cx.wb.sheets.insert(at, Arc::new(Sheet::new(name.clone())));
        super::chart_sheets_follow(&mut cx.wb, None, Some(at));
        // Names scoped to later sheets shift.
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
    d.sheet_selections.insert(idx.min(d.sheet_selections.len()), crate::Selection::default());
    Ok(json!({"index": idx, "name": name}))
}

fn edit_doc<R>(d: &mut crate::DocState, f: impl FnOnce(&mut Ctx) -> Result<R>) -> Result<R> {
    crate::cmd::commit(d, f)
}

pub(super) fn delete_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    let i = target_sheet(s, p)?;
    let d = s.doc()?;
    if d.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    let visible_worksheets = d.wb.sheets.iter().enumerate().filter(|(j, s)| *j != i && s.visibility == Visibility::Visible && !s.chart_sheet).count();
    if d.wb.sheets.iter().filter(|s| s.visibility == Visibility::Visible).count() <= 1 || visible_worksheets == 0 {
        return Err(EngineError::Other("A workbook must contain at least one visible worksheet.".into()));
    }
    let name = d.wb.sheet(i).map(|s| s.name.clone()).unwrap_or_default();
    let order: Vec<String> = d.wb.sheets.iter().map(|s| s.name.clone()).collect();
    let d = s.doc_mut()?;
    edit_doc(d, |cx| {
        cx.wb.sheets.remove(i);
        cx.wb.names_mut().retain(|n| n.scope != Some(i));
        super::chart_sheets_follow(&mut cx.wb, Some(i), None);
        // Every reference into the deleted sheet becomes #REF!.
        cx.wb.rewrite_references(&|_, e| turaexcel_formula::adjust::delete_sheet(e, &name, &order));
        crate::cmd::edit::rewrite_python_refs(&mut cx.wb, &|_, e| turaexcel_formula::adjust::delete_sheet(e, &name, &order))?;
        for n in cx.wb.names_mut().iter_mut() {
            if let Some(sc) = n.scope.as_mut()
                && *sc > i
            {
                *sc -= 1;
            }
        }
        if cx.wb.active_sheet() >= cx.wb.sheets.len() || cx.wb.active_sheet() > i {
            cx.wb.set_active_sheet(cx.wb.active_sheet().saturating_sub(1).min(cx.wb.sheets.len().saturating_sub(1)));
        }
        *cx.sel = crate::Selection::default();
        cx.structural = true;
        Ok(())
    })?;
    if i < d.sheet_selections.len() {
        d.sheet_selections.remove(i);
    }
    ok()
}

pub(super) fn rename_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    if s.doc()?.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    let i = target_sheet(s, p)?;
    let Some(name) = str_param(p, "name").map(|n| n.trim().to_string()) else { return Err(bad("sheet.rename", "missing `name`")) };
    s.doc()?.wb.check_sheet_name(&name, Some(i)).map_err(EngineError::Other)?;
    edit(s, |cx| {
        let old = cx.wb.sheet(i).map(|s| s.name.clone()).unwrap_or_default();
        // The only cells a rename changes are formulas following the name, also on a protected
        // sheet: none of them is edited. A protected workbook structure was refused above.
        cx.protection_checked = true;
        cx.sheet_mut(i)?.name = name.clone();
        // Every reference the workbook holds follows the sheet.
        cx.wb.rewrite_references(&|_, e| turaexcel_formula::adjust::rename_sheet(e, &old, &name));
        // A PivotChart follows its PivotTable's sheet. Only a sheet holding such a chart is
        // copied, so the others stay shared with undo snapshots.
        let on_old = |link: Option<&str>| link.and_then(crate::pivot::parse_chart_link).is_some_and(|(sheet, _)| sheet.eq_ignore_ascii_case(&old));
        let follow = |ch: &mut turaexcel_model::Chart| {
            if let Some((sheet, pivot)) = ch.pivot.as_deref().and_then(crate::pivot::parse_chart_link)
                && sheet.eq_ignore_ascii_case(&old)
            {
                ch.pivot = Some(crate::pivot::chart_link(&name, &pivot));
            }
        };
        // A chart inside a kept group or on a kept chart sheet (id 0) has no chart of a sheet to follow.
        let grouped = |k: &turaexcel_model::PreservedChart| k.id == 0 && on_old(k.chart.pivot.as_deref());
        if let Some(p) = cx.wb.preserved.as_mut().filter(|p| p.charts.iter().any(grouped)) {
            Arc::make_mut(p).charts.iter_mut().for_each(|k| follow(&mut k.chart));
        }
        for si in 0..cx.wb.sheets.len() {
            let Some(sh) = cx.wb.sheets.get(si) else { continue };
            let in_group = sh.preserved.as_ref().is_some_and(|p| p.charts.iter().any(grouped));
            if !in_group && !sh.charts.iter().any(|ch| on_old(ch.pivot.as_deref())) {
                continue;
            }
            let Some(sh) = cx.wb.sheet_mut(si) else { continue };
            sh.charts.iter_mut().for_each(follow);
            if let Some(p) = sh.preserved.as_mut().filter(|_| in_group) {
                Arc::make_mut(p).charts.iter_mut().filter(|k| k.id == 0).for_each(|k| follow(&mut k.chart));
            }
        }
        crate::cmd::edit::rewrite_python_refs(&mut cx.wb, &|_, e| turaexcel_formula::adjust::rename_sheet(e, &old, &name))?;
        cx.structural = true;
        Ok(Json::Null)
    })
}

pub(super) fn move_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    if s.doc()?.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    let i = target_sheet(s, p)?;
    let copy = bool_param(p, "copy").unwrap_or(false);
    let to = p.get("to").and_then(Json::as_u64).map(|v| v as usize).ok_or_else(|| bad("sheet.move", "missing `to`"))?;
    edit(s, |cx| {
        let n = cx.wb.sheets.len();
        let Some(src) = cx.wb.sheets.get(i).cloned() else { return Err(bad("sheet.move", "no such sheet")) };
        let mut left_out: Option<String> = None;
        if copy {
            let mut sh = (*src).clone();
            // The copy is a sheet of its own, not the one it was copied from.
            sh.uid = turaexcel_model::SheetUid::fresh();
            let base = sh.name.clone();
            // `Name (2)`: the name is shortened so the suffix fits in Excel's 31 characters.
            let name = (2..)
                .map(|k| {
                    let suffix = format!(" ({k})");
                    let keep = 31usize.saturating_sub(suffix.chars().count());
                    format!("{}{suffix}", base.chars().take(keep).collect::<String>().trim_end())
                })
                .find(|nm| cx.wb.sheet_index(nm).is_none() && !cx.wb.is_chart_sheet(nm))
                .unwrap_or(base.clone());
            sh.name = name;
            // A copied sheet's charts plot the copy's own data, as Excel's do (its formulas keep
            // what they name).
            // Text that names no other sheet is kept as written (a leading `=` included).
            let copy = sh.name.clone();
            let fix = |t: &mut String| {
                let Ok(e) = turaexcel_formula::parse(t.trim_start_matches('=')) else { return };
                let before = turaexcel_formula::print(&e);
                let after = turaexcel_formula::print(&turaexcel_formula::adjust::rename_sheet(e, &base, &copy));
                if after != before {
                    *t = if t.starts_with('=') { format!("={after}") } else { after };
                }
            };
            let fix_series = |ch: &mut turaexcel_model::Chart| {
                for se in &mut ch.series {
                    fix(&mut se.values);
                    for t in [&mut se.categories, &mut se.name, &mut se.bubble_sizes].into_iter().flatten() {
                        fix(t);
                    }
                    if let Some(l) = &mut se.cell_labels {
                        fix(&mut l.cells);
                    }
                }
            };
            for ch in &mut sh.charts {
                fix_series(ch);
                if let Some(t) = ch.source.as_mut() {
                    fix(t);
                }
            }
            // A shape that shows the text of a cell of the sheet shows the copy's.
            for c in sh.shapes.iter_mut().filter_map(|s| s.file.get_mut()?.cell.as_mut()) {
                fix(&mut c.formula);
            }
            // The copied charts keep the formatting they had in the file.
            let mut kept_charts = sh.preserved.as_ref().map(|p| p.charts.clone()).unwrap_or_default();
            // Kept file content (groups, form controls, OLE objects…) stays with the original.
            kept_charts.retain(|k| k.id != 0);
            if let Some(p) = &sh.preserved {
                let controls = p.elements.iter().any(|e| e.slot == "controls" || e.slot == "oleObjects");
                left_out = match (p.groups.iter().any(|g| !g.control), controls) {
                    (true, true) => Some(
                        "The copy doesn't have the sheet's groups of objects, form controls and embedded objects: TuraExcel keeps them for the original sheet only.",
                    ),
                    (true, false) => Some("The copy doesn't have the sheet's groups of objects: TuraExcel keeps them for the original sheet only."),
                    (false, true) => {
                        Some("The copy doesn't have the sheet's form controls and embedded objects that TuraExcel keeps without showing them.")
                    }
                    (false, false) => None,
                }
                .map(str::to_string);
                if let Some(text) = left_out.as_mut().filter(|_| p.groups.iter().any(|g| !g.control && g.xml.contains("hlinkClick"))) {
                    text.push_str(" The links on the objects in those groups are not copied either.");
                }
            }
            for k in &mut kept_charts {
                fix_series(&mut k.chart);
                k.sources.iter_mut().for_each(|s| fix(&mut s.formula));
            }
            // The copy has the tables' cells without the tables (their names must be unique), so
            // its formulas read those cells, not the tables left on the original.
            let mut plain = cx.wb.clone();
            for t in std::mem::take(&mut sh.tables) {
                for (_, c, e) in crate::cmd::insert::plain_table_refs(&plain, i, &t).into_iter().filter(|(si, ..)| *si == i) {
                    if let Some(f) = plain.sheet_mut(i).and_then(|s| s.cells.get_mut(c)).and_then(|cell| cell.formula.as_mut()) {
                        *f = Arc::new(turaexcel_model::Formula { array: f.array, dynamic: f.dynamic, ..turaexcel_model::Formula::from_expr(e) });
                    }
                }
                if let Some(s) = plain.sheet(i) {
                    sh.cells = s.cells.clone();
                }
            }
            let order: Vec<u32> = sh.stacked().into_iter().map(|(id, _)| id).collect();
            let [mut lost_links, mut lost_looks] = sh.preserved.as_ref().map(|p| [p.lost_links.clone(), p.lost_looks.clone()]).unwrap_or_default();
            sh.preserved = None;
            // Object ids are unique across the workbook (selection and the `{kind, id}` commands
            // rely on it), so the copied objects get fresh ones (free ones, even when a file used
            // the largest id).
            let count = sh.charts.len() + sh.images.len() + sh.shapes.len() + sh.slicers.len() + sh.controls.len();
            let ids = cx.wb.free_object_ids(count);
            if ids.len() < count {
                return Err(bad("sheet.move", "no free object ids are left for the copied objects"));
            }
            let mut ids = ids.into_iter();
            let mut fresh = || ids.next().unwrap_or(u32::MAX);
            let mut renumbered = std::collections::HashMap::new();
            let drawn = sh.charts.iter_mut().map(|o| &mut o.id);
            let drawn = drawn.chain(sh.images.iter_mut().map(|o| &mut o.id)).chain(sh.shapes.iter_mut().map(|o| &mut o.id));
            let drawn = drawn.chain(sh.slicers.iter_mut().map(|o| &mut o.id)).chain(sh.controls.iter_mut().map(|o| &mut o.id));
            for id in drawn {
                let new = fresh();
                renumbered.insert(std::mem::replace(id, new), new);
            }
            let follow = |id: &mut u32| renumbered.get(id).map(|new| *id = *new).is_some();
            kept_charts.iter_mut().for_each(|k| {
                follow(&mut k.id);
            });
            // The copied objects lack the same links and looks the originals do.
            lost_links.retain_mut(|l| l.object.as_mut().is_some_and(follow));
            lost_looks.retain_mut(|l| l.object.as_mut().is_some_and(follow));
            if !kept_charts.is_empty() || !lost_links.is_empty() || !lost_looks.is_empty() {
                sh.preserved = Some(Arc::new(turaexcel_model::Preserved { charts: kept_charts, lost_links, lost_looks, ..Default::default() }));
            }
            sh.restack(order.iter().filter_map(|id| renumbered.get(id).copied()).collect());
            let at = to.min(n);
            // The copy gets its own copies of the sheet's names, referring to the copy.
            let copies: Vec<turaexcel_model::DefinedName> = cx
                .wb
                .names
                .iter()
                .filter(|nm| nm.scope == Some(i))
                .map(|nm| {
                    let formula = turaexcel_formula::parse_name(&nm.formula)
                        .map(|e| turaexcel_formula::print(&turaexcel_formula::adjust::rename_sheet(e, &base, &sh.name)))
                        .unwrap_or_else(|_| nm.formula.clone());
                    turaexcel_model::DefinedName { scope: Some(at), formula, ..nm.clone() }
                })
                .collect();
            let mut names = cx.wb.names_mut();
            for nm in names.iter_mut() {
                if let Some(sc) = nm.scope.as_mut()
                    && *sc >= at
                {
                    *sc += 1;
                }
            }
            names.extend(copies);
            drop(names);
            cx.wb.sheets.insert(at, Arc::new(sh));
            super::chart_sheets_follow(&mut cx.wb, None, Some(at));
            cx.wb.set_active_sheet(at);
        } else {
            let sh = cx.wb.sheets.remove(i);
            let at = to.min(n - 1);
            cx.wb.sheets.insert(at, sh);
            super::chart_sheets_follow(&mut cx.wb, Some(i), Some(at));
            cx.wb.set_active_sheet(at);
            // Sheet-level names follow their sheet.
            for nm in cx.wb.names_mut().iter_mut() {
                if let Some(sc) = nm.scope.as_mut() {
                    *sc = match *sc {
                        x if x == i => at,
                        x if i < x && x <= at => x - 1,
                        x if at <= x && x < i => x + 1,
                        x => x,
                    };
                }
            }
        }
        cx.structural = true;
        Ok(left_out.map_or(Json::Null, |w| json!({"warnings": [w]})))
    })
}

pub(super) fn tab_color(s: &mut Session, p: &Json) -> Result<Json> {
    let i = target_sheet(s, p)?;
    let c = crate::cmd::format::color_param(p.get("color"));
    edit(s, |cx| {
        cx.sheet_mut(i)?.tab_color = c.filter(|c| *c != turaexcel_model::Color::Auto);
        Ok(Json::Null)
    })
}

pub(super) fn hide_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    if s.doc()?.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    let i = target_sheet(s, p)?;
    let wb = &s.doc()?.wb;
    let visible_worksheets = wb.sheets.iter().enumerate().filter(|(j, s)| *j != i && s.visibility == Visibility::Visible && !s.chart_sheet).count();
    if wb.sheets.iter().filter(|s| s.visibility == Visibility::Visible).count() <= 1 || visible_worksheets == 0 {
        return Err(EngineError::Other("A workbook must contain at least one visible worksheet.".into()));
    }
    edit(s, |cx| {
        cx.sheet_mut(i)?.visibility = Visibility::Hidden;
        if cx.wb.active_sheet() == i {
            cx.wb.set_active_sheet(cx.wb.sheets.iter().position(|s| s.visibility == Visibility::Visible).unwrap_or(0));
        }
        Ok(Json::Null)
    })
}

pub(super) fn unhide_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    if s.doc()?.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    if p.get("sheet").is_none() {
        let hidden: Vec<String> = s.doc()?.wb.sheets.iter().filter(|s| s.visibility != Visibility::Visible).map(|s| s.name.clone()).collect();
        if hidden.is_empty() {
            return Err(EngineError::Other("No sheets are hidden.".into()));
        }
        s.ui_requests.push(crate::UiRequest::Dialog("unhideSheet".into(), json!({"sheets": hidden})));
        return ok();
    }
    let i = target_sheet(s, p)?;
    edit(s, |cx| {
        cx.sheet_mut(i)?.visibility = Visibility::Visible;
        cx.wb.set_active_sheet(i);
        Ok(Json::Null)
    })
}

pub(super) fn activate(s: &mut Session, p: &Json) -> Result<Json> {
    let i = target_sheet(s, p)?;
    let d = s.doc_mut()?;
    // Clicking the worksheet already shown after opening a chart-active file is an explicit
    // choice too, even though there is no grid selection to restore from another worksheet.
    d.wb.active_sheet.set_imported_chart(None);
    d.wb_switch_sheet(i);
    Ok(json!({"sheet": i, "name": d.wb.active().map(|s| s.name.clone())}))
}

pub(super) fn step_sheet(s: &mut Session, dir: isize) -> Result<Json> {
    let d = s.doc()?;
    let mut i = d.wb.active_sheet();
    while let Some(next) = i.checked_add_signed(dir) {
        let Some(sheet) = d.wb.sheet(next) else { break };
        if sheet.visibility == Visibility::Visible {
            s.doc_mut()?.wb_switch_sheet(next);
            return ok();
        }
        i = next;
    }
    // No visible sheet in this direction: keep the current sheet and its selection.
    ok()
}
