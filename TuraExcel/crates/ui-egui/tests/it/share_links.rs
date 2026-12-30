//! File › Share's link settings and File › Open's "Open a link someone sent you", against the
//! in-memory documents server.

use std::sync::Arc;

use egui_kittest::kittest::Queryable as _;
use serde_json::json;
use turaexcel_account::docs::{DocRole, LinkScope, Transport};
use turaexcel_account::fake_docs::FakeDocsServer;
use turaexcel_ui_egui::backstage::{Backstage, Page};

fn session_of(server: &FakeDocsServer, email: &str) -> turaexcel_engine::Session {
    let mut s = crate::support::blank_session();
    let client = server.client(email);
    s.cloud.set_transport(Some(Arc::new(move || Arc::new(client.clone()) as Arc<dyn Transport>)));
    let clock = server.clone();
    s.cloud.set_clock(Some(Arc::new(move || clock.now())));
    s
}

/// Frames until `done` (requests run off the UI thread and arrive in later frames).
fn until(h: &mut crate::common::Harness, mut done: impl FnMut(&crate::common::Harness) -> bool) -> bool {
    for _ in 0..300 {
        crate::support::frames(h, 1);
        if done(h) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

#[test]
fn file_share_says_what_the_link_gives_and_the_owner_narrows_it_and_stops_sharing() {
    let server = FakeDocsServer::new();
    server.add_account("Ada Lovelace", "ada@example.com");
    server.add_account("Grace Hopper", "grace@example.com");
    let mut s = session_of(&server, "ada@example.com");
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    s.execute("share.upload", json!({"name": "Plan"})).unwrap();
    let id = server.ids().pop().unwrap();
    // Grace opens the link before Ada looks at the page.
    session_of(&server, "grace@example.com").execute("share.openLink", json!({"link": format!("https://turaoffice.example/d/{id}")})).unwrap();
    let mut h = crate::support::harness(s, 3);
    h.state_mut().backstage = Some(Backstage::new(Page::Share));
    assert!(until(&mut h, |h| h.query_by_label_contains("Everyone in your organisation with the link can edit.").is_some()));
    // The people were fetched with the upload, before Grace came: fetched again here.
    h.state_mut().run("share.people", json!({})).unwrap();
    assert!(until(&mut h, |h| h.query_by_label_contains("(opened the link)").is_some()), "Grace came through the link");
    h.get_by_label("Copy link").click();
    assert!(until(&mut h, |h| h.query_by_label_contains("Link copied").is_some()), "Copy link says so on the page");
    // Only people I choose.
    h.get_by_label("Only people I choose").click();
    crate::support::frames(&mut h, 2);
    h.get_by_label("Apply link settings").click();
    assert!(until(&mut h, |h| h.query_by_label_contains("Only the people listed below can open this workbook.").is_some()));
    assert!(until(&mut h, |h| h.query_by_label_contains("(opened the link)").is_none()), "narrowing the link forgets who came through it");
    // Stop sharing removes named people too.
    server.share(&id, "grace@example.com", DocRole::Viewer);
    h.state_mut().run("share.people", json!({})).unwrap();
    assert!(until(&mut h, |h| h.query_by_label_contains("Grace Hopper").is_some()));
    h.get_by_label("Stop sharing").click();
    assert!(until(&mut h, |_| server.shares(&id).is_empty()));
}

#[test]
fn file_open_opens_a_pasted_link() {
    let server = FakeDocsServer::new();
    server.add_account("Ada Lovelace", "ada@example.com");
    server.add_account("Grace Hopper", "grace@example.com");
    let mut grace = session_of(&server, "grace@example.com");
    grace.execute("cell.set", json!({"cell": "A1", "input": "7"})).unwrap();
    grace.execute("share.upload", json!({"name": "Theirs"})).unwrap();
    let id = server.ids().pop().unwrap();
    server.set_link(&id, LinkScope::Org, DocRole::Viewer);
    let mut h = crate::support::harness(session_of(&server, "ada@example.com"), 3);
    h.state_mut().backstage = Some(Backstage::new(Page::Open));
    assert!(until(&mut h, |h| h.query_by_label("Open link").is_some()));
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Open a link someone sent you").click();
    crate::support::frames(&mut h, 2);
    h.input_mut().events.push(egui::Event::Text(format!("https://turaoffice.example/d/{id}")));
    crate::support::frames(&mut h, 2);
    h.get_by_label("Open link").click();
    assert!(until(&mut h, |h| h.state().session.active().is_some_and(|d| h.state().session.cloud.doc(d.uid).is_some_and(|sd| sd.document.id == id))));
    let uid = h.state().session.active().unwrap().uid;
    assert_eq!(h.state().session.cloud.doc(uid).unwrap().read_only, Some(turaexcel_engine::cloud::ReadOnly::Viewer));
}
