//! Custom AutoFilter (two conditions joined by And or Or, with `?` and `*` wildcards) and Top 10
//! AutoFilter, opened from a filter dropdown's Number, Text or Date Filters. OK runs
//! `data.filterBy`, so a script can do the same through `ui.dialog` or the command itself.

use super::show::ok_cancel;
use super::{Dialog, Json, json};

/// The operators the first and second condition offer, by the column's kind.
fn operators(kind: &str) -> &'static [(&'static str, &'static str)] {
    if kind == "date" {
        &[
            ("=", "equals"),
            ("<>", "does not equal"),
            (">", "is after"),
            (">=", "is after or equal to"),
            ("<", "is before"),
            ("<=", "is before or equal to"),
        ]
    } else {
        &[
            ("=", "equals"),
            ("<>", "does not equal"),
            (">", "is greater than"),
            (">=", "is greater than or equal to"),
            ("<", "is less than"),
            ("<=", "is less than or equal to"),
            ("beginsWith", "begins with"),
            ("notBeginsWith", "does not begin with"),
            ("endsWith", "ends with"),
            ("notEndsWith", "does not end with"),
            ("contains", "contains"),
            ("notContains", "does not contain"),
        ]
    }
}

/// Opens Custom AutoFilter: `column`, `header`, `kind` (number|text|date), `op`, `value`, `op2`,
/// `value2`, `join` (and|or).
pub(super) fn open_custom(params: &Json) -> Dialog {
    let s = |k: &str, default: &str| json!(params.get(k).and_then(Json::as_str).unwrap_or(default));
    let mut d = Dialog::custom(
        "customAutoFilter",
        "Custom AutoFilter",
        json!({
            "column": s("column", "A"),
            "header": s("header", ""),
            "kind": s("kind", "text"),
            "op": s("op", "="),
            "value": s("value", ""),
            "op2": s("op2", ""),
            "value2": s("value2", ""),
            "join": s("join", "and"),
        }),
    );
    d.command = Some("data.filterBy");
    d
}

/// Opens Top 10 AutoFilter: `column`, `header`, `order` (top|bottom), `count`, `by` (items|percent).
pub(super) fn open_top10(params: &Json) -> Dialog {
    let mut d = Dialog::custom(
        "top10AutoFilter",
        "Top 10 AutoFilter",
        json!({
            "column": params.get("column").and_then(Json::as_str).unwrap_or("A"),
            "header": params.get("header").and_then(Json::as_str).unwrap_or(""),
            "order": params.get("order").and_then(Json::as_str).unwrap_or("top"),
            "count": params.get("count").and_then(Json::as_u64).unwrap_or(10),
            "by": params.get("by").and_then(Json::as_str).unwrap_or("items"),
        }),
    );
    d.command = Some("data.filterBy");
    d
}

/// The `data.filterBy` parameters of Custom AutoFilter's values.
pub(super) fn custom_params(d: &Dialog) -> Json {
    let v = |k: &str| d.values.get(k).and_then(Json::as_str).unwrap_or("").to_string();
    let mut custom = json!({"op": v("op"), "value": v("value"), "and": v("join") != "or", "date": v("kind") == "date"});
    if !v("op2").is_empty() && !v("value2").trim().is_empty() {
        custom["op2"] = json!(v("op2"));
        custom["value2"] = json!(v("value2"));
    }
    json!({"column": v("column"), "custom": custom})
}

/// The `data.filterBy` parameters of Top 10 AutoFilter's values.
pub(super) fn top10_params(d: &Dialog) -> Json {
    let v = |k: &str| d.values.get(k).and_then(Json::as_str).unwrap_or("");
    let count = d.values.get("count").and_then(|c| c.as_u64().or_else(|| c.as_str().and_then(|s| s.trim().parse().ok()))).unwrap_or(10);
    json!({"column": v("column"), "top": {"count": count, "bottom": v("order") == "bottom", "percent": v("by") == "percent"}})
}

/// A stored condition as the dialog shows it: wildcard patterns Excel stores for the text
/// conditions read back as those conditions (`= ab*` is begins with `ab`), date serials as dates.
pub(crate) fn shown_condition(op: &str, v: &str, kind: &str) -> (&'static str, String) {
    let op: &'static str = operators("text").iter().find(|(o, _)| *o == op).map_or("=", |(o, _)| o);
    if kind == "date" {
        let shown = v
            .parse::<f64>()
            .ok()
            .and_then(|n| turaexcel_engine::core::date::datetime_from_serial(turaexcel_engine::core::date::DateSystem::D1900, n))
            .map_or_else(|| v.to_string(), |dt| format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day));
        return (op, shown);
    }
    let inner = |s: &str| !s.contains(['*', '?']);
    let starts = v.starts_with('*') && v.len() > 1;
    let ends = v.ends_with('*') && !v.ends_with("~*") && v.len() > 1;
    let (prefix, suffix) = match (op, starts, ends) {
        ("=", true, true) if inner(&v[1..v.len() - 1]) => ("contains", &v[1..v.len() - 1]),
        ("<>", true, true) if inner(&v[1..v.len() - 1]) => ("notContains", &v[1..v.len() - 1]),
        ("=", false, true) if inner(&v[..v.len() - 1]) => ("beginsWith", &v[..v.len() - 1]),
        ("<>", false, true) if inner(&v[..v.len() - 1]) => ("notBeginsWith", &v[..v.len() - 1]),
        ("=", true, false) if inner(&v[1..]) => ("endsWith", &v[1..]),
        ("<>", true, false) if inner(&v[1..]) => ("notEndsWith", &v[1..]),
        _ => (op, v),
    };
    (prefix, suffix.to_string())
}

/// One condition row: an operator picker and its value box.
fn condition(ui: &mut egui::Ui, d: &mut Dialog, op_key: &str, value_key: &str, optional: bool) {
    let lang = crate::i18n::current(ui.ctx());
    let kind = d.values.get("kind").and_then(Json::as_str).unwrap_or("text").to_string();
    let ops = operators(&kind);
    let cur = d.values.get(op_key).and_then(Json::as_str).unwrap_or("").to_string();
    let shown = ops.iter().find(|(o, _)| *o == cur).map_or("", |(_, l)| lang.tr(l));
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt(("customAutoFilter", op_key)).selected_text(shown).width(200.0).show_ui(ui, |ui| {
            if optional && ui.selectable_label(cur.is_empty(), "").clicked() {
                d.set_value(op_key, json!(""));
            }
            for (o, label) in ops {
                if ui.selectable_label(cur == *o, lang.tr(label)).clicked() {
                    d.set_value(op_key, json!(o));
                }
            }
        });
        let mut text = d.values.get(value_key).and_then(Json::as_str).unwrap_or("").to_string();
        let hint = if kind == "date" { "yyyy-mm-dd" } else { "" };
        if ui.add(egui::TextEdit::singleline(&mut text).hint_text(hint).desired_width(180.0)).changed() {
            d.set_value(value_key, json!(text));
        }
    });
}

/// Draws Custom AutoFilter.
pub(super) fn custom_form(ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    let lang = crate::i18n::current(ui.ctx());
    ui.label(egui::RichText::new(lang.tr("Show rows where:")).strong());
    let header = d.values.get("header").and_then(Json::as_str).unwrap_or("").to_string();
    ui.label(header);
    condition(ui, d, "op", "value", false);
    let join = d.values.get("join").and_then(Json::as_str).unwrap_or("and").to_string();
    ui.horizontal(|ui| {
        if ui.radio(join != "or", lang.tr("And")).clicked() {
            d.set_value("join", json!("and"));
        }
        if ui.radio(join == "or", lang.tr("Or")).clicked() {
            d.set_value("join", json!("or"));
        }
    });
    condition(ui, d, "op2", "value2", true);
    ui.add_space(4.0);
    ui.label(egui::RichText::new(lang.tr("Use ? to represent any single character")).small());
    ui.label(egui::RichText::new(lang.tr("Use * to represent any series of characters")).small());
    let ready = d.values.get("value").and_then(Json::as_str).is_some_and(|v| !v.trim().is_empty());
    super::show::ok_cancel_enabled(ui, confirm, open, ready);
}

/// Draws Top 10 AutoFilter.
pub(super) fn top10_form(ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    let lang = crate::i18n::current(ui.ctx());
    ui.label(egui::RichText::new(lang.tr("Show")).strong());
    ui.horizontal(|ui| {
        let order = d.values.get("order").and_then(Json::as_str).unwrap_or("top").to_string();
        egui::ComboBox::from_id_salt("top10Order").selected_text(lang.tr(if order == "bottom" { "Bottom" } else { "Top" })).show_ui(ui, |ui| {
            for (v, l) in [("top", "Top"), ("bottom", "Bottom")] {
                if ui.selectable_label(order == v, lang.tr(l)).clicked() {
                    d.set_value("order", json!(v));
                }
            }
        });
        let mut count = d.values.get("count").and_then(Json::as_u64).unwrap_or(10);
        let percent = d.values.get("by").and_then(Json::as_str) == Some("percent");
        let max = if percent { 100 } else { 500 };
        if ui.add(egui::DragValue::new(&mut count).range(1..=max)).changed() {
            d.set_value("count", json!(count));
        }
        let by = if percent { "Percent" } else { "Items" };
        egui::ComboBox::from_id_salt("top10By").selected_text(lang.tr(by)).show_ui(ui, |ui| {
            for (v, l) in [("items", "Items"), ("percent", "Percent")] {
                if ui.selectable_label((v == "percent") == percent, lang.tr(l)).clicked() {
                    d.set_value("by", json!(v));
                }
            }
        });
    });
    ok_cancel(ui, confirm, open);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_wildcard_patterns_read_back_as_text_conditions() {
        assert_eq!(shown_condition("=", "ab*", "text"), ("beginsWith", "ab".into()));
        assert_eq!(shown_condition("<>", "*ab*", "text"), ("notContains", "ab".into()));
        assert_eq!(shown_condition("=", "*ab", "text"), ("endsWith", "ab".into()));
        assert_eq!(shown_condition("=", "a?c", "text"), ("=", "a?c".into()));
        assert_eq!(shown_condition("=", "a*b*", "text"), ("=", "a*b*".into()), "a pattern with inner wildcards stays a pattern");
        assert_eq!(shown_condition(">=", "46022", "date"), (">=", "2025-12-31".into()));
    }

    #[test]
    fn dialog_values_become_filter_by_parameters() {
        let mut d = open_custom(&json!({"column": "B", "kind": "number", "op": ">=", "op2": "<=", "join": "and"}));
        d.values.insert("value".into(), json!("5"));
        assert_eq!(custom_params(&d), json!({"column": "B", "custom": {"op": ">=", "value": "5", "and": true, "date": false}}));
        d.values.insert("value2".into(), json!("9"));
        d.values.insert("join".into(), json!("or"));
        assert_eq!(
            custom_params(&d),
            json!({"column": "B", "custom": {"op": ">=", "value": "5", "op2": "<=", "value2": "9", "and": false, "date": false}})
        );
        let mut t = open_top10(&json!({"column": "C"}));
        t.values.insert("order".into(), json!("bottom"));
        t.values.insert("by".into(), json!("percent"));
        assert_eq!(top10_params(&t), json!({"column": "C", "top": {"count": 10, "bottom": true, "percent": true}}));
    }
}
