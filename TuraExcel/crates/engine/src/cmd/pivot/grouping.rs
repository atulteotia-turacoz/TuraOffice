//! Grouping a PivotTable's items (by dates, by number ranges, by hand), calculated items and the
//! GETPIVOTDATA formula of a report cell.

use super::fields::{in_axes, stored_name, update};
use super::params::group_param;
use super::{Json, PivotDateGroup, PivotField, PivotTable, Result, Session, bad, bool_param, f64_param, json, other, pv, str_param};
use turaexcel_core::{CellRef, Value};
use turaexcel_model::{PivotCalcItem, PivotGroupField, PivotItemGroup, PivotRangeGroup};

/// Most groups one group field may have, and most calculated items per PivotTable.
const MAX_GROUPS: usize = 10_000;

fn axis_field_mut<'a>(cmd: &str, pt: &'a mut PivotTable, field: &str) -> Result<&'a mut PivotField> {
    pt.rows
        .iter_mut()
        .chain(pt.columns.iter_mut())
        .find(|f| f.source_col.eq_ignore_ascii_case(field))
        .ok_or_else(|| bad(cmd, format!("`{field}` isn't in the rows or columns area")))
}

fn items_param(p: &Json) -> Option<Vec<String>> {
    p.get("items").and_then(Json::as_array).map(|a| {
        a.iter()
            .take(100_000)
            .map(|x| match x {
                Json::String(s) => s.clone(),
                Json::Null => "(blank)".into(),
                o => o.to_string(),
            })
            .collect()
    })
}

/// `pivot.group`: by dates (`by: months`…), by number ranges (`by: range`, `start`, `end`,
/// `interval`), or the selected `items` into a new group (Group Selection).
pub(super) fn group(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "pivot.group";
    let field = str_param(p, "field").ok_or_else(|| bad(C, "missing `field`"))?.to_string();
    if let Some(items) = items_param(p) {
        return group_items(s, p, field, items);
    }
    let raw = str_param(p, "by").filter(|b| b.parse::<f64>().is_err()).unwrap_or(if p.get("interval").is_some() { "range" } else { "months" });
    if raw.eq_ignore_ascii_case("range") || raw.eq_ignore_ascii_case("numbers") {
        return group_range(s, p, field);
    }
    let by = group_param(Some(raw)).ok_or_else(|| bad(C, format!("unknown grouping `{raw}` (years|quarters|months|days|range|none)")))?;
    update(s, p, |pt, src, _| {
        let field = stored_name(pt, &field, "axes");
        if by != PivotDateGroup::None {
            let c = src.col(&field).ok_or_else(|| bad(C, format!("no field `{field}` in the source data")))?;
            if !src.numeric.get(c).copied().unwrap_or(false) {
                return Err(other("Cannot group that selection."));
            }
        }
        let f = axis_field_mut(C, pt, &field)?;
        f.date_group = by;
        if by != PivotDateGroup::None {
            f.range_group = None;
        }
        f.collapsed_items.clear();
        Ok(json!({}))
    })
}

/// A number given as a number or as text (a dialog's field); empty text = not given.
fn num_param(p: &Json, key: &str) -> Option<f64> {
    f64_param(p, key).or_else(|| str_param(p, key).and_then(|t| t.trim().parse::<f64>().ok()))
}

fn group_range(s: &mut Session, p: &Json, field: String) -> Result<Json> {
    const C: &str = "pivot.group";
    let interval = num_param(p, "interval").or_else(|| num_param(p, "by")).unwrap_or(10.0);
    if !(interval > 0.0 && interval.is_finite()) {
        return Err(bad(C, "`interval` must be a number greater than zero"));
    }
    let start = num_param(p, "start");
    let end = num_param(p, "end");
    update(s, p, |pt, src, _| {
        let field = stored_name(pt, &field, "axes");
        let c = src.col(&field).ok_or_else(|| bad(C, format!("no field `{field}` in the source data")))?;
        if !src.numeric.get(c).copied().unwrap_or(false) {
            return Err(other("Cannot group that selection."));
        }
        let nums = src.rows.iter().filter_map(|r| r.get(c).and_then(Value::as_f64));
        let (min, max) = nums.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), n| (a.min(n), b.max(n)));
        let g = PivotRangeGroup {
            start: start.unwrap_or(if min.is_finite() { min } else { 0.0 }),
            end: end.unwrap_or(if max.is_finite() { max } else { 0.0 }),
            by: interval,
            auto_start: start.is_none(),
            auto_end: end.is_none(),
        };
        if g.end < g.start {
            return Err(other("The Ending at number must be greater than the Starting at number."));
        }
        if (g.end - g.start) / g.by > 100_000.0 {
            return Err(other("Too many groups: use a larger By value."));
        }
        let f = axis_field_mut(C, pt, &field)?;
        f.date_group = PivotDateGroup::None;
        f.range_group = Some(g);
        f.collapsed_items.clear();
        f.item_order.clear();
        Ok(json!({"start": g.start, "end": g.end, "interval": g.by}))
    })
}

fn group_items(s: &mut Session, p: &Json, field: String, items: Vec<String>) -> Result<Json> {
    const C: &str = "pivot.group";
    if items.is_empty() {
        return Err(other("Cannot group that selection."));
    }
    let name = str_param(p, "name").map(str::to_string);
    update(s, p, move |pt, src, _| {
        let field = stored_name(pt, &field, "axes");
        if pt.group_fields.iter().any(|g| g.name.eq_ignore_ascii_case(&field)) {
            return Err(other("Cannot group that selection: the field is already a group of another field."));
        }
        let base =
            src.col(&field).and_then(|c| src.headers.get(c).cloned()).ok_or_else(|| bad(C, format!("no field `{field}` in the source data")))?;
        if !in_axes(pt, &base) {
            return Err(bad(C, format!("`{base}` isn't in the rows or columns area")));
        }
        let gi = match pt.group_fields.iter().position(|g| g.base.eq_ignore_ascii_case(&base)) {
            Some(i) => i,
            None => {
                let new_name = (2..10_000).map(|k| format!("{base}{k}")).find(|n| src.col(n).is_none()).unwrap_or_else(|| format!("{base}_group"));
                pt.group_fields.push(PivotGroupField { name: new_name.clone(), base: base.clone(), groups: vec![] });
                // The new field goes just outside its base field, on the same axis.
                let inner = PivotField { source_col: new_name, ..PivotField::default() };
                if let Some(at) = pt.rows.iter().position(|f| f.source_col.eq_ignore_ascii_case(&base)) {
                    pt.rows.insert(at, inner);
                } else if let Some(at) = pt.columns.iter().position(|f| f.source_col.eq_ignore_ascii_case(&base)) {
                    pt.columns.insert(at, inner);
                }
                pt.group_fields.len() - 1
            }
        };
        let gf = pt.group_fields.get_mut(gi).ok_or_else(|| other("Cannot group that selection."))?;
        if gf.groups.len() >= MAX_GROUPS {
            return Err(other("Too many groups."));
        }
        // Items already in a group move to the new one; a group left empty goes away.
        for g in &mut gf.groups {
            g.items.retain(|x| !items.iter().any(|i| i.eq_ignore_ascii_case(x)));
        }
        gf.groups.retain(|g| !g.items.is_empty());
        let group_name = match name {
            Some(n) if !n.trim().is_empty() => n,
            _ => (1..).map(|k| format!("Group{k}")).find(|n| !gf.groups.iter().any(|g| g.name.eq_ignore_ascii_case(n))).unwrap_or_default(),
        };
        gf.groups.push(PivotItemGroup { name: group_name.clone(), items });
        Ok(json!({"field": gf.name, "group": group_name}))
    })
}

/// `pivot.ungroup`: a field grouped by dates or ranges goes back to one item per value; for a
/// field grouped by hand, the named `items` (groups) are dissolved, or the whole field without
/// them.
pub(super) fn ungroup(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "pivot.ungroup";
    let field = str_param(p, "field").ok_or_else(|| bad(C, "missing `field`"))?.to_string();
    let items = items_param(p);
    update(s, p, move |pt, _, _| {
        let field = stored_name(pt, &field, "any");
        if let Some(gi) = pt.group_fields.iter().position(|g| g.name.eq_ignore_ascii_case(&field)) {
            let remove_all = match (&items, pt.group_fields.get_mut(gi)) {
                (Some(list), Some(gf)) => {
                    gf.groups.retain(|g| !list.iter().any(|i| i.eq_ignore_ascii_case(&g.name)));
                    gf.groups.is_empty()
                }
                _ => true,
            };
            if remove_all {
                let gf = pt.group_fields.remove(gi);
                let gone = |n: &str| n.eq_ignore_ascii_case(&gf.name);
                pt.rows.retain(|f| !gone(&f.source_col));
                pt.columns.retain(|f| !gone(&f.source_col));
                pt.filters.retain(|f| !gone(&f.source_col));
                pt.calculated_items.retain(|c| !gone(&c.field));
            }
            return Ok(json!({"field": field, "removed": remove_all}));
        }
        let f = axis_field_mut(C, pt, &field)?;
        if f.date_group == PivotDateGroup::None && f.range_group.is_none() {
            return Err(other("Cannot ungroup that selection."));
        }
        f.date_group = PivotDateGroup::None;
        f.range_group = None;
        f.collapsed_items.clear();
        Ok(json!({"field": field, "removed": false}))
    })
}

/// `pivot.calculatedItem`: adds, changes or deletes a calculated item of a row or column field.
pub(super) fn calculated_item(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "pivot.calculatedItem";
    let field = str_param(p, "field").ok_or_else(|| bad(C, "missing `field`"))?.to_string();
    let name = str_param(p, "name").ok_or_else(|| bad(C, "missing `name`"))?.trim().to_string();
    let delete = bool_param(p, "delete").unwrap_or(false);
    let formula = str_param(p, "formula").map(str::to_string);
    if name.is_empty() {
        return Err(bad(C, "the item needs a name"));
    }
    if !delete && formula.as_deref().is_none_or(|f| f.trim().trim_start_matches('=').trim().is_empty()) {
        return Err(bad(C, "missing `formula`"));
    }
    update(s, p, move |pt, src, wb| {
        let field = stored_name(pt, &field, "axes");
        if !in_axes(pt, &field) {
            return Err(bad(C, format!("`{field}` isn't in the rows or columns area")));
        }
        let at = pt.calculated_items.iter().position(|c| c.field.eq_ignore_ascii_case(&field) && c.name.eq_ignore_ascii_case(&name));
        if delete {
            let i = at.ok_or_else(|| bad(C, format!("no calculated item `{name}` in `{field}`")))?;
            pt.calculated_items.remove(i);
            return Ok(json!({"calculatedItems": items_json(pt)}));
        }
        let af = pt.rows.iter().chain(pt.columns.iter()).find(|f| f.source_col.eq_ignore_ascii_case(&field));
        if af.is_some_and(|f| !pv::Grouping::of(f).is_none()) {
            return Err(other("Calculated items can't be added to a grouped field."));
        }
        let formula = formula.unwrap_or_default();
        let col = src.col(&field).ok_or_else(|| bad(C, format!("no field `{field}` in the source data")))?;
        let labels = pv::distinct_labels(wb, src, col, pv::Grouping::NONE, 100_000);
        if labels.iter().any(|l| l.eq_ignore_ascii_case(&name)) {
            return Err(other("An item with that name already exists in the field."));
        }
        let others: Vec<String> = pt.calculated_items.iter().filter(|c| c.field.eq_ignore_ascii_case(&field)).map(|c| c.name.clone()).collect();
        pv::compile_item_formula(&formula, &labels, &others).map_err(other)?;
        let item = PivotCalcItem { field: field.clone(), name: name.clone(), formula: normalized(&formula) };
        match at {
            Some(i) => {
                if let Some(slot) = pt.calculated_items.get_mut(i) {
                    *slot = item;
                }
            }
            None => {
                if pt.calculated_items.len() >= MAX_GROUPS {
                    return Err(other("Too many calculated items."));
                }
                pt.calculated_items.push(item);
            }
        }
        Ok(json!({"calculatedItems": items_json(pt)}))
    })
}

fn normalized(formula: &str) -> String {
    let f = formula.trim();
    if f.starts_with('=') { f.to_string() } else { format!("={f}") }
}

fn items_json(pt: &PivotTable) -> Json {
    json!(pt.calculated_items.iter().map(|c| json!({"field": c.field, "name": c.name, "formula": c.formula})).collect::<Vec<_>>())
}

/// `pivot.getPivotDataFormula`: the GETPIVOTDATA formula that returns a report value cell
/// (`cell`, default the active cell), as Excel's Generate GetPivotData writes it.
pub(super) fn getpivotdata_formula(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "pivot.getPivotDataFormula";
    let d = s.doc()?;
    let (si, at) = match str_param(p, "cell") {
        Some(t) => {
            let (sheet, a1) = match turaexcel_core::split_sheet(t) {
                (Some(sh), rest) => (d.wb.sheet_index(&sh).ok_or_else(|| bad(C, format!("no sheet `{sh}`")))?, rest.to_string()),
                (None, rest) => (d.wb.active_sheet(), rest.to_string()),
            };
            (sheet, CellRef::parse(&a1.replace('$', "")).ok_or_else(|| bad(C, format!("bad cell `{t}`")))?)
        }
        None => (d.wb.active_sheet(), d.selection.active),
    };
    let formula =
        pv::getpivotdata_formula(&d.wb, si, at, str_param(p, "from")).ok_or_else(|| other("That cell isn't a value cell of a PivotTable."))?;
    Ok(json!({"formula": formula}))
}

/// `pivot.itemAt`: the field and item a report label cell shows, and how that field can be
/// grouped.
pub(super) fn item_at(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "pivot.itemAt";
    let d = s.doc()?;
    let (si, at) = match str_param(p, "cell") {
        Some(t) => {
            let (sheet, a1) = match turaexcel_core::split_sheet(t) {
                (Some(sh), rest) => (d.wb.sheet_index(&sh).ok_or_else(|| bad(C, format!("no sheet `{sh}`")))?, rest.to_string()),
                (None, rest) => (d.wb.active_sheet(), rest.to_string()),
            };
            (sheet, CellRef::parse(&a1.replace('$', "")).ok_or_else(|| bad(C, format!("bad cell `{t}`")))?)
        }
        None => (d.wb.active_sheet(), d.selection.active),
    };
    let (pivot, field, item) = pv::item_at(&d.wb, si, at).ok_or_else(|| other("That cell isn't an item of a PivotTable."))?;
    let pt = d.wb.sheet(si).and_then(|sh| sh.pivots.iter().find(|x| x.name == pivot)).ok_or_else(|| other("There's no such PivotTable."))?;
    let group_field = pt.group_fields.iter().any(|g| g.name.eq_ignore_ascii_case(&field));
    let af = pt.rows.iter().chain(pt.columns.iter()).find(|f| f.source_col.eq_ignore_ascii_case(&field));
    let grouped = af.is_some_and(|f| !pv::Grouping::of(f).is_none());
    let (numeric, date) = match pv::read_pivot_source(&d.wb, pt, si) {
        Ok(src) => {
            src.col(&field).map_or((false, false), |c| (src.numeric.get(c).copied().unwrap_or(false), src.dates.get(c).copied().unwrap_or(false)))
        }
        Err(_) => (false, false),
    };
    Ok(json!({"pivot": pivot, "field": field, "item": item, "numeric": numeric, "date": date, "grouped": grouped, "groupField": group_field}))
}

#[cfg(test)]
mod tests {
    use super::normalized;

    #[test]
    fn formulas_start_with_equals() {
        assert_eq!(normalized(" East+West "), "=East+West");
        assert_eq!(normalized("='East'*2"), "='East'*2");
    }
}
