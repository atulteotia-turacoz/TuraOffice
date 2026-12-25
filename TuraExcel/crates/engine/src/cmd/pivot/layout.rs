use super::create::source_param;
use super::fields::{canonical, in_axes, shift_values, stored_name, update};
use super::guard::relink_charts;
use super::params::{group_param, layout_name};
use super::{
    Json, PivotDateGroup, PivotField, PivotFilter, PivotLayout, PivotSort, PivotTable, Result, Session, bad, bool_param, edit, find_pivot, json,
    other, pv, str_param,
};

pub(super) fn filter(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "pivot.filter";
    let field = str_param(p, "field").ok_or_else(|| bad(C, "missing `field`"))?.to_string();
    let selected: Option<Vec<String>> = match p.get("selected") {
        None | Some(Json::Null) => None,
        Some(Json::Array(a)) => {
            if a.len() > 100_000 {
                return Err(bad(C, "too many items"));
            }
            let v: Vec<String> = a
                .iter()
                .map(|x| match x {
                    Json::String(s) => s.clone(),
                    Json::Null => "(blank)".into(),
                    other => other.to_string(),
                })
                .collect();
            if v.is_empty() {
                return Err(other("You must select at least one item."));
            }
            Some(v)
        }
        Some(Json::String(s)) => Some(vec![s.clone()]),
        Some(_) => return Err(bad(C, "`selected` is a list of item labels or null")),
    };
    update(s, p, |pt, src, _| {
        let field = canonical(C, src, &field)?;
        let i = pt.filters.iter().position(|f| f.source_col.eq_ignore_ascii_case(&field));
        match (i, selected) {
            (Some(i), None) => {
                if in_axes(pt, &field) {
                    pt.filters.remove(i);
                } else if let Some(f) = pt.filters.get_mut(i) {
                    f.selected = None;
                }
            }
            (Some(i), Some(sel)) => {
                if let Some(f) = pt.filters.get_mut(i) {
                    f.selected = Some(sel);
                }
            }
            (None, Some(sel)) => pt.filters.push(PivotFilter { source_col: field.clone(), selected: Some(sel) }),
            (None, None) => {}
        }
        Ok(json!({"field": field}))
    })
}

/// An operand of a filter as text: a string as given, a number in its shortest form.
fn operand(p: &Json, key: &str) -> Option<String> {
    match p.get(key)? {
        Json::String(s) => Some(s.clone()),
        Json::Number(n) => n.as_f64().map(turaexcel_core::number_to_text),
        _ => None,
    }
}

/// A date filter's operand as a date serial: a number, or a `yyyy-mm-dd` date.
fn date_operand(wb: &turaexcel_model::Workbook, text: &str) -> Option<String> {
    let t = text.trim();
    if let Ok(n) = t.parse::<f64>() {
        return Some(turaexcel_core::number_to_text(n.floor()));
    }
    let mut parts = t.split('-').map(|x| x.trim().parse::<i64>());
    let (Some(Ok(y)), Some(Ok(m)), Some(Ok(d)), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return None };
    turaexcel_core::date::serial_from_ymd(wb.date_system, y, m, d).map(turaexcel_core::number_to_text)
}

/// Label Filters, Date Filters and Value Filters on a row or column field.
pub(super) fn field_filter(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "pivot.fieldFilter";
    let field = str_param(p, "field").ok_or_else(|| bad(C, "missing `field`"))?.to_string();
    let clear = match p.get("clear") {
        None | Some(Json::Null) | Some(Json::Bool(false)) => None,
        Some(Json::Bool(true)) => Some("all".to_string()),
        Some(Json::String(k)) => match k.to_ascii_lowercase().as_str() {
            k @ ("all" | "label" | "date" | "value") => Some(k.to_string()),
            k => return Err(bad(C, format!("unknown `clear` `{k}` (all|label|date|value)"))),
        },
        Some(_) => return Err(bad(C, "`clear` is true or all|label|date|value")),
    };
    let op = match (str_param(p, "type").filter(|t| !t.is_empty()), &clear) {
        (Some(t), _) => Some(match t.to_ascii_lowercase().as_str() {
            "top10" | "top" => turaexcel_model::PivotFilterOp::Count,
            _ => turaexcel_model::PivotFilterOp::parse(t).ok_or_else(|| bad(C, format!("unknown filter type `{t}`")))?,
        }),
        (None, Some(_)) => None,
        (None, None) => return Err(bad(C, "missing `type` (captionBeginsWith, valueGreaterThan, count, dateBetween, thisMonth, …) or `clear`")),
    };
    let given = |k: &str| str_param(p, k).filter(|v| !v.trim().is_empty());
    let op = match (op, given("by").map(str::to_ascii_lowercase).as_deref()) {
        (Some(o), Some("items")) if o.is_top10() => Some(turaexcel_model::PivotFilterOp::Count),
        (Some(o), Some("percent")) if o.is_top10() => Some(turaexcel_model::PivotFilterOp::Percent),
        (Some(o), Some("sum")) if o.is_top10() => Some(turaexcel_model::PivotFilterOp::Sum),
        (Some(o), Some(b)) if o.is_top10() => return Err(bad(C, format!("unknown `by` `{b}` (items|percent|sum)"))),
        (o, _) => o,
    };
    let value1 = operand(p, "value");
    let value2 = operand(p, "value2");
    let measure = given("measure").map(str::to_string);
    let top = match given("order") {
        None => true,
        Some(o) if o.eq_ignore_ascii_case("top") => true,
        Some(o) if o.eq_ignore_ascii_case("bottom") => false,
        Some(o) => return Err(bad(C, format!("unknown `order` `{o}` (top|bottom)"))),
    };
    update(s, p, |pt, src, wb| {
        let field = canonical(C, src, &field)?;
        let f = axis_field(C, pt, &field)?;
        if let Some(kind) = &clear {
            let is_date = f.label_filter.as_ref().is_some_and(|x| x.op.is_date());
            match kind.as_str() {
                "label" if !is_date => f.label_filter = None,
                "date" if is_date => f.label_filter = None,
                "value" => f.value_filter = None,
                "all" => {
                    f.label_filter = None;
                    f.value_filter = None;
                }
                _ => {}
            }
        }
        let Some(op) = op else { return Ok(json!({"field": field, "cleared": clear})) };
        let need =
            |v: &Option<String>, what: &str| v.clone().filter(|x| !x.trim().is_empty()).ok_or_else(|| bad(C, format!("this filter needs `{what}`")));
        let mut filter = turaexcel_model::PivotItemFilter { op, top, ..Default::default() };
        if op.is_value() {
            let measures: Vec<String> = pt.values.iter().map(|v| v.name.clone()).collect();
            let m = match &measure {
                Some(m) => measures
                    .iter()
                    .find(|n| n.eq_ignore_ascii_case(m))
                    .cloned()
                    .ok_or_else(|| bad(C, format!("`{m}` isn't a value field of the PivotTable")))?,
                None => measures.first().cloned().ok_or_else(|| other("Add a value field before filtering by value."))?,
            };
            filter.measure = Some(m);
            let n = need(&value1, "value")?;
            let x: f64 = n.trim().parse().map_err(|_| bad(C, "`value` must be a number"))?;
            if op.is_top10() && (x <= 0.0 || (op == turaexcel_model::PivotFilterOp::Percent && x > 100.0)) {
                return Err(bad(C, "Top 10 needs a positive `value` (a percent of at most 100)"));
            }
            if op == turaexcel_model::PivotFilterOp::Count && x.fract() != 0.0 {
                return Err(bad(C, "Top 10 by items needs a whole number of items"));
            }
            filter.value1 = turaexcel_core::number_to_text(x);
            if op.is_range() {
                let n2 = need(&value2, "value2")?;
                let y: f64 = n2.trim().parse().map_err(|_| bad(C, "`value2` must be a number"))?;
                filter.value2 = Some(turaexcel_core::number_to_text(y));
            }
        } else if op.is_date() {
            if !op.is_dynamic() {
                let a = need(&value1, "value")?;
                filter.value1 = date_operand(wb, &a).ok_or_else(|| bad(C, "`value` must be a date serial or yyyy-mm-dd"))?;
                if op.is_range() {
                    let b = need(&value2, "value2")?;
                    filter.value2 = Some(date_operand(wb, &b).ok_or_else(|| bad(C, "`value2` must be a date serial or yyyy-mm-dd"))?);
                }
            }
        } else {
            filter.value1 = need(&value1, "value")?;
            if op.is_range() {
                filter.value2 = Some(need(&value2, "value2")?);
            }
        }
        let f = axis_field(C, pt, &field)?;
        if op.is_value() {
            f.value_filter = Some(filter);
        } else {
            f.label_filter = Some(filter);
        }
        Ok(json!({"field": field, "type": op.as_str()}))
    })
}

fn axis_field<'a>(cmd: &str, pt: &'a mut PivotTable, field: &str) -> Result<&'a mut PivotField> {
    pt.rows
        .iter_mut()
        .chain(pt.columns.iter_mut())
        .find(|f| f.source_col.eq_ignore_ascii_case(field))
        .ok_or_else(|| bad(cmd, format!("`{field}` isn't in the rows or columns area")))
}

pub(super) fn sort(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "pivot.sort";
    let field = str_param(p, "field").ok_or_else(|| bad(C, "missing `field`"))?.to_string();
    let order = match str_param(p, "order").unwrap_or("asc").to_ascii_lowercase().as_str() {
        "asc" | "ascending" | "a-z" => PivotSort::Asc,
        "desc" | "descending" | "z-a" => PivotSort::Desc,
        "none" | "manual" | "source" => PivotSort::None,
        o => return Err(bad(C, format!("unknown order `{o}` (asc|desc|none)"))),
    };
    // Sort by a value field (its caption or source field) instead of by the item labels.
    let by = str_param(p, "by").map(str::to_string);
    update(s, p, |pt, _, _| {
        let by = match by {
            Some(b) => Some(
                pt.values
                    .iter()
                    .find(|v| v.name.eq_ignore_ascii_case(&b))
                    .or_else(|| pt.values.iter().find(|v| v.source_col.eq_ignore_ascii_case(&b)))
                    .map(|v| v.name.clone())
                    .ok_or_else(|| bad(C, format!("`{b}` isn't in the values area")))?,
            ),
            None => None,
        };
        let field = stored_name(pt, &field, "axes");
        let f = axis_field(C, pt, &field)?;
        f.sort = order;
        f.sort_by = by;
        f.sort_scope.clear();
        Ok(json!({}))
    })
}

pub(super) fn group(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "pivot.group";
    let field = str_param(p, "field").ok_or_else(|| bad(C, "missing `field`"))?.to_string();
    let raw = str_param(p, "by").unwrap_or("months");
    let by = group_param(Some(raw)).ok_or_else(|| bad(C, format!("unknown grouping `{raw}` (years|quarters|months|days|none)")))?;
    update(s, p, |pt, src, _| {
        let field = stored_name(pt, &field, "axes");
        if by != PivotDateGroup::None {
            let c = src.col(&field).ok_or_else(|| bad(C, format!("no field `{field}` in the source data")))?;
            if !src.numeric.get(c).copied().unwrap_or(false) {
                return Err(other("Cannot group that selection."));
            }
        }
        let f = axis_field(C, pt, &field)?;
        f.date_group = by;
        f.collapsed_items.clear();
        Ok(json!({}))
    })
}

pub(super) fn collapse(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "pivot.collapse";
    let field = str_param(p, "field").ok_or_else(|| bad(C, "missing `field`"))?.to_string();
    let on = bool_param(p, "collapse").unwrap_or(true);
    let items: Option<Vec<String>> =
        p.get("items").and_then(Json::as_array).map(|a| a.iter().take(100_000).filter_map(|x| x.as_str().map(str::to_string)).collect());
    update(s, p, |pt, src, wb| {
        let field = stored_name(pt, &field, "axes");
        let all = match &items {
            Some(v) => v.clone(),
            None => {
                let f = pt.rows.iter().chain(pt.columns.iter()).find(|f| f.source_col.eq_ignore_ascii_case(&field));
                let g = f.map(|f| f.date_group).unwrap_or_default();
                match src.col(&field) {
                    Some(c) => pv::distinct_labels(wb, src, c, g, 100_000),
                    None => vec![],
                }
            }
        };
        let f = axis_field(C, pt, &field)?;
        if on {
            for it in all {
                if !f.collapsed_items.iter().any(|x| x.eq_ignore_ascii_case(&it)) {
                    f.collapsed_items.push(it);
                }
            }
        } else if items.is_none() {
            f.collapsed_items.clear();
        } else {
            f.collapsed_items.retain(|x| !all.iter().any(|a| a.eq_ignore_ascii_case(x)));
        }
        Ok(json!({"collapsed": f.collapsed_items}))
    })
}

pub(super) fn layout(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "pivot.layout";
    let lay = match str_param(p, "layout").map(|x| x.to_ascii_lowercase()) {
        Some(l) if l == "compact" => Some(PivotLayout::Compact),
        Some(l) if l == "outline" => Some(PivotLayout::Outline),
        Some(l) if l == "tabular" => Some(PivotLayout::Tabular),
        Some(l) => return Err(bad(C, format!("unknown layout `{l}` (compact|outline|tabular)"))),
        None => None,
    };
    let subtotals: Option<(bool, Option<bool>)> = match p.get("subtotals") {
        Some(Json::Bool(b)) => Some((*b, None)),
        Some(Json::String(m)) => match m.to_ascii_lowercase().as_str() {
            "top" => Some((true, Some(true))),
            "bottom" => Some((true, Some(false))),
            "none" | "off" => Some((false, None)),
            o => return Err(bad(C, format!("unknown subtotals `{o}` (top|bottom|none)"))),
        },
        _ => None,
    };
    let style = str_param(p, "style").map(str::to_string);
    if style.as_ref().is_some_and(|s| s.len() > 64) {
        return Err(bad(C, "style name too long"));
    }
    let gr = bool_param(p, "grandTotalsRows");
    let gc = bool_param(p, "grandTotalsCols");
    let hd = bool_param(p, "showHeaders");
    update(s, p, |pt, _, _| {
        if let Some(l) = lay {
            pt.layout = l;
            if l == PivotLayout::Tabular {
                pt.subtotals_top = false;
            }
        }
        if let Some((on, top)) = subtotals {
            // Design › Subtotals applies to every field, replacing per-field settings.
            pt.subtotals = on;
            for f in pt.rows.iter_mut().chain(pt.columns.iter_mut()) {
                f.subtotal = None;
            }
            if let Some(t) = top {
                pt.subtotals_top = t;
            }
        }
        if let Some(st) = &style {
            pt.style = st.clone();
        }
        if let Some(v) = gr {
            pt.grand_totals_rows = v;
        }
        if let Some(v) = gc {
            pt.grand_totals_cols = v;
        }
        if let Some(v) = hd {
            pt.show_headers = v;
        }
        Ok(json!({"layout": layout_name(pt.layout)}))
    })
}

pub(super) fn grand_totals(s: &mut Session, p: &Json) -> Result<Json> {
    let (r, c) = match str_param(p, "mode").map(|m| m.to_ascii_lowercase()) {
        Some(m) if m == "off" => (Some(false), Some(false)),
        Some(m) if m == "on" => (Some(true), Some(true)),
        Some(m) if m == "rows" => (Some(true), Some(false)),
        Some(m) if m == "columns" || m == "cols" => (Some(false), Some(true)),
        Some(m) => return Err(bad("pivot.grandTotals", format!("unknown mode `{m}` (off|on|rows|columns)"))),
        None => (bool_param(p, "rows"), bool_param(p, "cols")),
    };
    let mut q = p.as_object().cloned().unwrap_or_default();
    if let Some(v) = r {
        q.insert("grandTotalsRows".into(), json!(v));
    }
    if let Some(v) = c {
        q.insert("grandTotalsCols".into(), json!(v));
    }
    layout(s, &Json::Object(q))
}

pub(super) fn refresh(s: &mut Session, p: &Json) -> Result<Json> {
    update(s, p, |_, src, _| Ok(json!({"records": src.rows.len()})))
}

pub(super) fn refresh_all(s: &mut Session, p: &Json) -> Result<Json> {
    let replace = bool_param(p, "replace").unwrap_or(false);
    edit(s, |cx| {
        cx.in_pivot = true;
        let mut n = 0;
        let mut errors = vec![];
        for si in 0..cx.wb.sheets.len() {
            let count = cx.wb.sheet(si).map(|sh| sh.pivots.len()).unwrap_or(0);
            for pi in 0..count {
                let name = cx.wb.sheet(si).and_then(|sh| sh.pivots.get(pi)).map(|p| p.name.clone()).unwrap_or_default();
                match pv::refresh(&mut cx.wb, si, pi, replace) {
                    Ok(_) => n += 1,
                    Err(e) => errors.push(json!({"pivot": name, "error": e})),
                }
            }
        }
        cx.structural = n > 0;
        Ok(json!({"refreshed": n, "errors": errors}))
    })
}

pub(super) fn change_source(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "pivot.changeSource";
    if str_param(p, "source").or_else(|| str_param(p, "range")).is_none() {
        return Err(bad(C, "missing `source`"));
    }
    let source = source_param(s, p)?;
    let (si, _) = find_pivot(s, p)?;
    let src = pv::read_source(&s.doc()?.wb, &source, si).map_err(other)?;
    update(s, p, move |pt, _, _| {
        pt.source = source.clone();
        let mut dropped: Vec<String> = vec![];
        let keep = |name: &str, dropped: &mut Vec<String>| {
            let ok = src.col(name).is_some();
            if !ok {
                dropped.push(name.to_string());
            }
            ok
        };
        // Axis fields leave one by one so Σ Values keeps its place among the rest.
        for rows in [true, false] {
            let mut i = 0;
            loop {
                let list = if rows { &mut pt.rows } else { &mut pt.columns };
                let Some(f) = list.get(i) else { break };
                if keep(&f.source_col, &mut dropped) {
                    i += 1;
                } else {
                    list.remove(i);
                    shift_values(pt, rows, i, false);
                }
            }
        }
        pt.values.retain(|f| keep(&f.source_col, &mut dropped));
        pt.filters.retain(|f| keep(&f.source_col, &mut dropped));
        Ok(json!({"source": source, "dropped": dropped}))
    })
}

pub(super) fn delete(s: &mut Session, p: &Json) -> Result<Json> {
    let (si, pi) = find_pivot(s, p)?;
    edit(s, |cx| {
        cx.in_pivot = true;
        // Its PivotCharts become ordinary charts.
        let link = cx.wb.sheet(si).and_then(|sh| sh.pivots.get(pi).map(|pt| (sh.name.clone(), pt.name.clone())));
        if let Some((sheet, name)) = link {
            relink_charts(&mut cx.wb, &sheet, &name, None);
        }
        pv::clear_output(&mut cx.wb, si, pi);
        let sh = cx.sheet_mut(si)?;
        if pi < sh.pivots.len() {
            sh.pivots.remove(pi);
        }
        cx.structural = true;
        Ok(json!({}))
    })
}
