//! Review › Show Changes: the pane lists what each saved version of a server workbook changed and
//! a click selects the changed cell.

use std::sync::Arc;

use egui_kittest::kittest::Queryable as _;
use serde_json::json;
use turaexcel_account::docs::Transport;
use turaexcel_account::fake_docs::FakeDocsServer;
use turaexcel_engine::core::CellRef;

/// A workbook shared by Ada, then saved with B2 and D7 filled in.
fn shared_session(server: &FakeDocsServer) -> turaexcel_engine::Session {
    server.add_account("Ada Lovelace", "ada@example.com");
    let mut s = crate::support::blank_session();
    let client = server.client("ada@example.com");
    s.cloud.set_transport(Some(Arc::new(move || Arc::new(client.clone()) as Arc<dyn Transport>)));
    let clock = server.clone();
    s.cloud.set_clock(Some(Arc::new(move || clock.now())));
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    s.execute("share.upload", json!({"name": "Plan"})).unwrap();
    s.execute("cell.set", json!({"cell": "B2", "input": "5"})).unwrap();
    s.execute("cell.set", json!({"cell": "D7", "input": "=B2*2"})).unwrap();
    s.execute("file.save", json!({})).unwrap();
    s
}

#[test]
fn the_pane_lists_each_versions_changes_and_a_click_selects_the_cell() {
    let server = FakeDocsServer::new();
    let mut h = crate::support::harness(shared_session(&server), 3);
    h.state_mut().run("cell.set", json!({"cell": "A1", "input": "1"})).ok();
    h.state_mut().grid.pane = Some("changes".into());
    // The versions download off the UI thread; frames apply them when they arrive.
    let mut found = false;
    for _ in 0..300 {
        crate::support::frames(&mut h, 1);
        if h.query_by_label_contains("Sheet1!B2: (blank) → 5").is_some() {
            found = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(found, "the pane lists version 2's changes");
    assert!(h.query_by_label_contains("Version 2 · Ada Lovelace").is_some());
    assert!(h.query_by_label_contains("Sheet1!D7: (blank) → =B2*2").is_some());
    h.get_by_label_contains("Sheet1!D7: (blank) → =B2*2").click();
    crate::support::frames(&mut h, 3);
    assert_eq!(h.state().session.active().unwrap().selection.active, CellRef::parse("D7").unwrap());
}

#[test]
fn a_local_workbook_lists_the_changes_made_since_it_was_opened() {
    // PEND-06: an unshared workbook said only that Show Changes needs the server.
    let mut h = crate::support::blank_harness(3);
    h.state_mut().run("account.author", json!({"name": "Grace Hopper"})).ok();
    h.state_mut().run("cell.set", json!({"cell": "B2", "input": "5"})).unwrap();
    h.state_mut().run("cell.set", json!({"cell": "B2", "input": "7"})).unwrap();
    h.state_mut().run("cell.set", json!({"cell": "C3", "input": "=B2*2"})).unwrap();
    h.state_mut().run("home.bold", json!({"range": "A1"})).ok();
    h.state_mut().grid.pane = Some("changes".into());
    crate::support::frames(&mut h, 3);
    assert!(h.query_by_label_contains("since this workbook was opened").is_some(), "the pane says where the list comes from");
    assert!(h.query_by_label_contains("Sheet1!B2: (blank) → 5").is_some());
    assert!(h.query_by_label_contains("Sheet1!B2: 5 → 7").is_some());
    assert!(h.query_all_by_label_contains("Grace Hopper").next().is_some(), "who made the change");
    h.get_by_label_contains("Sheet1!C3: (blank) → =B2*2").click();
    crate::support::frames(&mut h, 3);
    assert_eq!(h.state().session.active().unwrap().selection.active, CellRef::parse("C3").unwrap());
    // Undone changes aren't listed (the first undo takes back the bold, the second C3).
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.state_mut().run("edit.undo", json!({})).unwrap();
    crate::support::frames(&mut h, 3);
    assert!(h.query_by_label_contains("Sheet1!C3").is_none(), "an undone change is gone from the list");
    assert!(h.query_by_label_contains("Sheet1!B2: 5 → 7").is_some());
}
