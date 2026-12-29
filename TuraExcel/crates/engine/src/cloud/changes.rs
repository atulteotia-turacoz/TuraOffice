//! Show Changes for a workbook kept on the TuraOffice server: which cells each saved version
//! changed, found by comparing every version with the one before it on this computer. The server
//! keeps whole versions only, so nothing about edits is stored there.

use serde_json::{Value, json};
use turaexcel_account::docs::{DocVersion, Person};
use turaexcel_core::{CellRef, RangeRef};
use turaexcel_model::{Sheet, Workbook};

/// The most versions compared at once (the newest), each against the one before it.
pub const MAX_VERSIONS: usize = 20;
/// The most cells listed for one version; the rest are counted.
pub const MAX_CELLS: usize = 2000;

/// One cell a version changed: what it held before and after, as a formula (`=…`) or the value
/// as it was shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellChange {
    pub sheet: String,
    pub cell: CellRef,
    pub old: String,
    pub new: String,
}

/// What one saved version changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionChanges {
    pub version: i64,
    pub author: Person,
    /// When it was saved, in seconds since 1970.
    pub created_at: i64,
    /// The workbook's first version: there is nothing before it to compare with.
    pub first: bool,
    pub cells: Vec<CellChange>,
    /// Changed cells past [`MAX_CELLS`], not listed.
    pub more: usize,
    pub sheets_added: Vec<String>,
    pub sheets_removed: Vec<String>,
}

/// What `new` changed of `old`: cells whose value or formula differ, sheet by sheet (matched by
/// name), and the sheets added and removed. Formatting alone is not a change.
pub fn between(old: &Workbook, new: &Workbook) -> (Vec<CellChange>, usize, Vec<String>, Vec<String>) {
    let mut cells = Vec::new();
    let mut more = 0;
    let named = |wb: &Workbook, name: &str| wb.sheets.iter().find(|s| s.name.eq_ignore_ascii_case(name)).cloned();
    for sh in &new.sheets {
        let before = named(old, &sh.name);
        for change in sheet_changes(old, before.as_deref(), new, sh) {
            if cells.len() < MAX_CELLS {
                cells.push(change);
            } else {
                more += 1;
            }
        }
    }
    let added = new.sheets.iter().filter(|s| named(old, &s.name).is_none()).map(|s| s.name.clone()).collect();
    let removed = old.sheets.iter().filter(|s| named(new, &s.name).is_none()).map(|s| s.name.clone()).collect();
    (cells, more, added, removed)
}

/// Like [`between`], for two steps of one session's history: sheets the step didn't touch (the
/// same `Arc`) are skipped and a cell is formatted only when its content changed, so comparing
/// every step of a large workbook stays quick.
pub fn between_steps(old: &Workbook, new: &Workbook) -> (Vec<CellChange>, usize, Vec<String>, Vec<String>) {
    let mut cells = Vec::new();
    let mut more = 0;
    let named = |wb: &Workbook, name: &str| wb.sheets.iter().find(|s| s.name.eq_ignore_ascii_case(name)).cloned();
    for sh in &new.sheets {
        let before = named(old, &sh.name);
        if before.as_ref().is_some_and(|b| std::sync::Arc::ptr_eq(b, sh)) {
            continue;
        }
        let mut at: Vec<CellRef> =
            sh.cells.iter().filter(|(c, cell)| before.as_ref().and_then(|b| b.cell(*c)) != Some(*cell)).map(|(c, _)| c).collect();
        if let Some(b) = &before {
            at.extend(b.cells.iter().map(|(c, _)| c).filter(|c| sh.cell(*c).is_none()));
        }
        at.sort_by_key(|c| (c.row, c.col));
        for c in at {
            let was = before.as_deref().map(|b| shown(old, b, c)).unwrap_or_default();
            let now = shown(new, sh, c);
            if was == now {
                continue;
            }
            if cells.len() < MAX_CELLS {
                cells.push(CellChange { sheet: sh.name.clone(), cell: c, old: was, new: now });
            } else {
                more += 1;
            }
        }
    }
    let added = new.sheets.iter().filter(|s| named(old, &s.name).is_none()).map(|s| s.name.clone()).collect();
    let removed = old.sheets.iter().filter(|s| named(new, &s.name).is_none()).map(|s| s.name.clone()).collect();
    (cells, more, added, removed)
}

/// The cells of `after` that differ from `before` (none: an added sheet, compared with blanks).
fn sheet_changes(old: &Workbook, before: Option<&Sheet>, new: &Workbook, after: &Sheet) -> Vec<CellChange> {
    let mut at: Vec<CellRef> = after.cells.iter().map(|(c, _)| c).collect();
    if let Some(b) = before {
        at.extend(b.cells.iter().map(|(c, _)| c).filter(|c| after.cell(*c).is_none()));
    }
    at.sort_by_key(|c| (c.row, c.col));
    at.into_iter()
        .filter_map(|c| {
            let was = before.map(|b| shown(old, b, c)).unwrap_or_default();
            let now = shown(new, after, c);
            (was != now).then(|| CellChange { sheet: after.name.clone(), cell: c, old: was, new: now })
        })
        .collect()
}

/// A cell as Show Changes lists it: its formula, or its value as shown; empty for a blank.
fn shown(wb: &Workbook, sh: &Sheet, c: CellRef) -> String {
    match sh.cell(c) {
        Some(cell) => match &cell.formula {
            Some(f) => format!("={}", f.text),
            None => crate::display::value_text(wb, sh, c),
        },
        None => String::new(),
    }
}

/// What each version changed, newest first, from `versions` (newest first) and their workbooks.
/// The oldest one given is compared with nothing unless it is the first version, so it is left
/// out then.
pub fn of_versions(versions: &[DocVersion], books: &[Workbook]) -> Vec<VersionChanges> {
    let mut out = Vec::new();
    for (i, v) in versions.iter().enumerate() {
        let Some(new) = books.get(i) else { break };
        let entry = |first, (cells, more, sheets_added, sheets_removed)| VersionChanges {
            version: v.version,
            author: v.author.clone(),
            created_at: v.created_at,
            first,
            cells,
            more,
            sheets_added,
            sheets_removed,
        };
        match books.get(i + 1) {
            Some(old) => out.push(entry(false, between(old, new))),
            None if v.version <= 1 => out.push(entry(true, (Vec::new(), 0, Vec::new(), Vec::new()))),
            None => {}
        }
    }
    out
}

/// `list` as JSON, keeping only the cells on `sheet` (by name, any case) and inside `range`.
/// A version with no cell left still shows, with its sheets added and removed.
pub fn json(list: &[VersionChanges], sheet: Option<&str>, range: Option<RangeRef>) -> Value {
    let keep = |c: &CellChange| sheet.is_none_or(|s| c.sheet.eq_ignore_ascii_case(s)) && range.is_none_or(|r| r.contains(c.cell));
    let versions: Vec<Value> = list
        .iter()
        .map(|v| {
            let cells: Vec<Value> =
                v.cells.iter().filter(|c| keep(c)).map(|c| json!({"sheet": c.sheet, "cell": c.cell.a1(), "old": c.old, "new": c.new})).collect();
            json!({
                "version": v.version, "author": {"name": v.author.name, "email": v.author.email}, "createdAt": v.created_at,
                "first": v.first, "changes": cells, "more": v.more, "sheetsAdded": v.sheets_added, "sheetsRemoved": v.sheets_removed,
            })
        })
        .collect();
    json!({"versions": versions})
}

#[cfg(test)]
mod tests {
    use super::*;
    use turaexcel_core::Value as CellValue;

    fn book(cells: &[(&str, &str, CellValue)]) -> Workbook {
        let mut wb = Workbook::new();
        for (sheet, at, v) in cells {
            if wb.sheet_index(sheet).is_none() {
                if wb.sheets.len() == 1 && wb.sheets[0].cells.is_empty() && wb.sheets[0].name == "Sheet1" && *sheet != "Sheet1" {
                    std::sync::Arc::make_mut(&mut wb.sheets[0]).name = (*sheet).to_string();
                } else {
                    wb.sheets.push(std::sync::Arc::new(Sheet::new(*sheet)));
                }
            }
            let i = wb.sheet_index(sheet).unwrap();
            wb.sheet_mut(i).unwrap().set_value(CellRef::parse(at).unwrap(), v.clone());
        }
        wb
    }

    #[test]
    fn edited_added_and_cleared_cells_are_changes() {
        let old = book(&[("Sheet1", "A1", CellValue::Number(1.0)), ("Sheet1", "B2", CellValue::text("gone"))]);
        let new = book(&[("Sheet1", "A1", CellValue::Number(2.0)), ("Sheet1", "C3", CellValue::text("new"))]);
        let (cells, more, added, removed) = between(&old, &new);
        let got: Vec<(String, &str, &str)> = cells.iter().map(|c| (c.cell.a1(), c.old.as_str(), c.new.as_str())).collect();
        assert_eq!(got, vec![("A1".into(), "1", "2"), ("B2".into(), "gone", ""), ("C3".into(), "", "new")]);
        assert_eq!((more, added.len(), removed.len()), (0, 0, 0));
        assert!(between(&old, &old).0.is_empty(), "no change, nothing listed");
    }

    #[test]
    fn formulas_show_as_formulas_and_sheets_added_and_removed_are_named() {
        let old = book(&[("Data", "A1", CellValue::Number(1.0))]);
        let mut new = book(&[("Data", "A1", CellValue::Number(1.0)), ("Totals", "A1", CellValue::Number(1.0))]);
        let ti = new.sheet_index("Totals").unwrap();
        let mut cell = new.sheets[ti].cell(CellRef::new(0, 0)).unwrap().clone();
        cell.formula = Some(std::sync::Arc::new(turaexcel_model::Formula::new("Data!A1")));
        new.sheet_mut(ti).unwrap().set_cell(CellRef::new(0, 0), cell);
        let (cells, _, added, removed) = between(&old, &new);
        assert_eq!(added, vec!["Totals".to_string()]);
        assert!(removed.is_empty());
        assert_eq!(cells.len(), 1);
        assert_eq!((cells[0].sheet.as_str(), cells[0].new.as_str()), ("Totals", "=Data!A1"));
        let (_, _, added, removed) = between(&new, &old);
        assert_eq!((added.len(), removed), (0, vec!["Totals".to_string()]));
    }

    #[test]
    fn json_filters_by_sheet_and_range() {
        let old = book(&[("Sheet1", "A1", CellValue::Number(1.0))]);
        let new = book(&[("Sheet1", "A1", CellValue::Number(2.0)), ("Sheet1", "D9", CellValue::Number(3.0))]);
        let (cells, more, sheets_added, sheets_removed) = between(&old, &new);
        let list =
            vec![VersionChanges { version: 2, author: Person::default(), created_at: 0, first: false, cells, more, sheets_added, sheets_removed }];
        let all = json(&list, None, None);
        assert_eq!(all["versions"][0]["changes"].as_array().unwrap().len(), 2);
        let ranged = json(&list, Some("sheet1"), RangeRef::parse("A1:B5"));
        assert_eq!(ranged["versions"][0]["changes"][0]["cell"], "A1");
        assert_eq!(ranged["versions"][0]["changes"].as_array().unwrap().len(), 1);
        assert!(json(&list, Some("Other"), None)["versions"][0]["changes"].as_array().unwrap().is_empty());
    }

    #[test]
    fn a_long_list_is_cut_and_counted() {
        let old = Workbook::new();
        let cells: Vec<(String, CellValue)> = (0..MAX_CELLS + 5).map(|i| (format!("A{}", i + 1), CellValue::Number(i as f64))).collect();
        let refs: Vec<(&str, &str, CellValue)> = cells.iter().map(|(a, v)| ("Sheet1", a.as_str(), v.clone())).collect();
        let (listed, more, _, _) = between(&old, &book(&refs));
        assert_eq!((listed.len(), more), (MAX_CELLS, 5));
    }
}

/// `review.showChanges` against the in-memory server.
#[cfg(test)]
mod command_tests {
    use std::sync::Arc;

    use serde_json::json;
    use turaexcel_account::docs::Transport;
    use turaexcel_account::fake_docs::FakeDocsServer;

    use crate::Session;

    const ADA: &str = "ada@example.com";
    const GRACE: &str = "grace@example.com";

    fn session_of(server: &FakeDocsServer, email: &str) -> Session {
        let mut s = Session::new();
        s.new_workbook();
        let client = server.client(email);
        s.cloud.set_transport(Some(Arc::new(move || Arc::new(client.clone()) as Arc<dyn Transport>)));
        let clock = server.clone();
        s.cloud.set_clock(Some(Arc::new(move || clock.now())));
        s
    }

    fn set(s: &mut Session, cell: &str, input: &str) {
        s.execute("cell.set", json!({"cell": cell, "input": input})).unwrap();
    }

    /// Ada shares a workbook (version 1), then saves two versions; Grace saves a third.
    fn three_saves() -> (FakeDocsServer, Session) {
        let server = FakeDocsServer::new();
        server.add_account("Ada Lovelace", ADA);
        server.add_account("Grace Hopper", GRACE);
        let mut s = session_of(&server, ADA);
        set(&mut s, "A1", "10");
        s.execute("share.upload", json!({"name": "Plan"})).unwrap();
        let id = s.execute("share.status", json!({})).unwrap()["server"]["id"].as_str().unwrap().to_string();
        s.execute("share.add", json!({"email": GRACE, "role": "editor"})).unwrap();
        set(&mut s, "A1", "20");
        set(&mut s, "B2", "=A1*2");
        s.execute("file.save", json!({})).unwrap();
        s.execute("home.insertSheet", json!({"name": "Notes"})).unwrap();
        s.execute("file.save", json!({})).unwrap();
        s.execute("share.release", json!({"wait": true})).unwrap();
        let mut g = session_of(&server, GRACE);
        g.execute("share.open", json!({"id": id})).unwrap();
        g.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
        set(&mut g, "C3", "done");
        g.execute("file.save", json!({})).unwrap();
        (server, g)
    }

    #[test]
    fn each_version_lists_its_author_and_the_cells_it_changed() {
        let (_server, mut s) = three_saves();
        let r = s.execute("review.showChanges", json!({})).unwrap();
        let versions = r["versions"].as_array().unwrap();
        let numbers: Vec<i64> = versions.iter().map(|v| v["version"].as_i64().unwrap()).collect();
        assert_eq!(numbers, vec![4, 3, 2, 1], "newest first");
        assert_eq!(versions[0]["author"]["name"], "Grace Hopper");
        assert_eq!(versions[0]["changes"], json!([{"sheet": "Sheet1", "cell": "C3", "old": "", "new": "done"}]));
        assert_eq!(versions[1]["author"]["name"], "Ada Lovelace");
        assert_eq!(versions[1]["sheetsAdded"], json!(["Notes"]));
        assert!(versions[1]["changes"].as_array().unwrap().is_empty());
        assert_eq!(
            versions[2]["changes"],
            json!([{"sheet": "Sheet1", "cell": "A1", "old": "10", "new": "20"}, {"sheet": "Sheet1", "cell": "B2", "old": "", "new": "=A1*2"}])
        );
        assert_eq!(versions[3]["first"], true);
    }

    #[test]
    fn changes_filter_by_sheet_and_range_and_follow_a_new_save() {
        let (_server, mut s) = three_saves();
        let r = s.execute("review.showChanges", json!({"range": "B1:C3"})).unwrap();
        let cells: Vec<String> = r["versions"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|v| v["changes"].as_array().unwrap().iter().map(|c| c["cell"].as_str().unwrap().to_string()))
            .collect();
        assert_eq!(cells, vec!["C3", "B2"]);
        let r = s.execute("review.showChanges", json!({"sheet": "Notes"})).unwrap();
        assert!(r["versions"].as_array().unwrap().iter().all(|v| v["changes"].as_array().unwrap().is_empty()));
        assert!(s.execute("review.showChanges", json!({"range": "nonsense!"})).is_err());
        // A new save makes the list out of date: the next look downloads again.
        set(&mut s, "D4", "7");
        s.execute("file.save", json!({})).unwrap();
        let r = s.execute("review.showChanges", json!({})).unwrap();
        assert_eq!(r["versions"][0]["version"], 5);
        assert_eq!(r["versions"][0]["changes"][0]["cell"], "D4");
    }

    #[test]
    fn a_workbook_not_on_the_server_has_no_changes_to_show() {
        let mut s = Session::new();
        s.new_workbook();
        let r = s.execute("review.showChanges", json!({})).unwrap();
        assert_eq!((r["shared"].as_bool(), r["versions"].as_array().map(Vec::len)), (Some(false), Some(0)));
        assert!(r["note"].as_str().unwrap().contains("TuraOffice server"));
    }
}
