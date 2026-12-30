//! Presentations on the TuraOffice server in the window: File › Share, File › Open › TuraOffice,
//! Info's Version history, Save and the read-only bar, against the in-memory server with requests
//! finishing before `run` returns.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use craft::host::ScriptedFiles;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::json;
use turappt_account::docs::{DocRole, LOCK_SECS, RENEW_SECS, Transport};
use turappt_account::fake_docs::FakeDocsServer;
use turappt_engine::Session;

use crate::{Services, SlideApp};

const ADA: &str = "ada@example.com";
const GRACE: &str = "grace@example.com";

fn server() -> FakeDocsServer {
    let server = FakeDocsServer::new();
    server.add_account("Ada Lovelace", ADA);
    server.add_account("Grace Hopper", GRACE);
    server
}

/// A window of `email` on `server` (its clock the server's) whose file service is `files`.
fn window(server: &FakeDocsServer, email: &str, files: Arc<ScriptedFiles>) -> Harness<'static, SlideApp> {
    let mut h = crate::test_harness::harness_with(
        Session::with_new(),
        Services::default(),
        Harness::builder().with_size(egui::vec2(1400.0, 900.0)).with_step_dt(1.0 / 60.0),
        |platform| platform.host = platform.host.with_files(files),
    );
    let app = h.state_mut();
    // The window would move requests off its thread on its first frame.
    app.cloud.background = true;
    app.session.cloud.set_background(None);
    let client = server.client(email);
    app.session.cloud.set_transport(Some(Arc::new(move || Arc::new(client.clone()) as Arc<dyn Transport>)));
    let clock = server.clone();
    app.session.cloud.set_clock(Some(Arc::new(move || clock.now())));
    h.run_steps(3);
    h
}

fn page(h: &mut Harness<'_, SlideApp>, id: &str) {
    h.state_mut().run("app.backstage", json!({"page": id})).unwrap();
    h.run_steps(4);
}

fn page_has(h: &Harness<'_, SlideApp>, label: &str) -> bool {
    h.query_all_by_label_contains(label).next().is_some()
}

/// The File view's buttons named `label`, in order, without the side menu's.
fn page_buttons<'a>(h: &'a Harness<'_, SlideApp>, label: &'a str) -> Vec<egui_kittest::Node<'a>> {
    h.get_by_role_and_label(Role::Group, "File view")
        .query_all_by_role_and_label(Role::Button, label)
        .filter(|node| {
            let mut parent = node.parent();
            while let Some(p) = parent {
                if p.accesskit_node().label().as_deref() == Some("File navigation") {
                    return false;
                }
                parent = p.parent();
            }
            true
        })
        .collect()
}

fn pptx() -> Vec<u8> {
    turappt_engine::cmd::file::save_bytes(&Session::with_new().active().unwrap().doc, "pptx").unwrap()
}

fn type_into(h: &mut Harness<'_, SlideApp>, field: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, field).click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, field).type_text(text);
    h.run_steps(2);
}

#[test]
fn file_share_uploads_then_lists_people_and_adds_one() {
    let server = server();
    let mut h = window(&server, ADA, Arc::new(ScriptedFiles::new()));
    page(&mut h, "share");
    assert!(page_has(&h, "Name on TuraOffice"));
    h.get_by_role_and_label(Role::Button, "Upload and share").click();
    h.run_steps(4);
    let id = server.ids().pop().expect("uploaded");
    assert_eq!(server.lock_holder(&id).as_deref(), Some(ADA));
    // The people panel: the link with Copy, the owner, and the form to add someone.
    assert!(page_has(&h, &format!("/d/{id}")));
    h.get_by_role_and_label(Role::Button, "Copy link");
    assert!(page_has(&h, "Ada Lovelace (ada@example.com)"));
    type_into(&mut h, "Email", GRACE);
    h.get_by_role_and_label(Role::Button, "Add").click();
    h.run_steps(4);
    assert_eq!(server.shares(&id), vec![(GRACE.to_string(), DocRole::Viewer)]);
    assert!(page_has(&h, "Grace Hopper (grace@example.com)"));
    // A server failure is said in words.
    type_into(&mut h, "Email", "nobody@example.com");
    h.get_by_role_and_label(Role::Button, "Add").click();
    h.run_steps(4);
    assert!(page_has(&h, "There is no TuraOffice account with that email."));
    // Removing someone.
    h.get_by_role_and_label(Role::Button, "Remove").click();
    h.run_steps(4);
    assert!(server.shares(&id).is_empty());
}

#[test]
fn file_open_lists_my_documents_and_shared_ones_and_opens_one() {
    let server = server();
    server.put(ADA, "Mine.pptx", pptx());
    let theirs = server.put(GRACE, "Theirs.pptx", pptx());
    server.share(&theirs, ADA, DocRole::Editor);
    let mut h = window(&server, ADA, Arc::new(ScriptedFiles::new()));
    page(&mut h, "open");
    h.get_by_label("TuraOffice").click();
    h.run_steps(4);
    assert!(page_has(&h, "My documents"));
    assert!(page_has(&h, "Shared with me"));
    assert!(page_has(&h, "Mine.pptx"));
    assert!(page_has(&h, "Owner: Grace Hopper"));
    // Mine first (My documents), then Theirs (Shared with me).
    page_buttons(&h, "Open")[1].click();
    h.run_steps(4);
    let app = h.state();
    assert!(app.backstage.is_none(), "the File view closes on opening");
    assert_eq!(app.session.active().unwrap().title(), "Theirs");
    assert_eq!(server.lock_holder(&theirs).as_deref(), Some(ADA));
}

#[test]
fn save_of_a_server_presentation_goes_to_the_server_not_a_file() {
    let server = server();
    let files = Arc::new(ScriptedFiles::new());
    let mut h = window(&server, ADA, files.clone());
    h.state_mut().run("share.upload", json!({"name": "Plan"})).unwrap();
    let id = server.ids().pop().unwrap();
    h.state_mut().run("slide.new", json!({})).unwrap();
    h.run_steps(2);
    h.state_mut().save();
    h.run_steps(3);
    assert_eq!(server.versions(&id), 2);
    assert!(files.requests().is_empty(), "no file picker or download");
    assert!(!h.state().session.active().unwrap().is_dirty());
    // File › Save in the side menu too.
    h.state_mut().run("slide.new", json!({})).unwrap();
    page(&mut h, "info");
    h.get_by_role_and_label(Role::Group, "File navigation").get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(4);
    assert_eq!(server.versions(&id), 3);
    assert!(h.state().backstage.is_none());
}

#[test]
fn a_viewer_sees_the_read_only_bar() {
    let server = server();
    let theirs = server.put(GRACE, "Theirs.pptx", pptx());
    server.share(&theirs, ADA, DocRole::Viewer);
    let mut h = window(&server, ADA, Arc::new(ScriptedFiles::new()));
    h.state_mut().run("share.open", json!({"id": theirs})).unwrap();
    h.run_steps(4);
    assert!(page_has(&h, "You can view this presentation."));
    h.get_by_role_and_label(Role::Button, "Open again");
    let slides = h.state().session.active().unwrap().doc.slides.len();
    assert!(h.state_mut().run("slide.new", json!({})).is_err());
    assert_eq!(h.state().session.active().unwrap().doc.slides.len(), slides);
}

#[test]
fn after_a_lost_lock_the_bar_offers_a_copy_that_keeps_the_changes() {
    let server = server();
    let mut h = window(&server, ADA, Arc::new(ScriptedFiles::new()));
    h.state_mut().run("share.upload", json!({"name": "Plan"})).unwrap();
    let id = server.ids().pop().unwrap();
    h.state_mut().run("slide.new", json!({})).unwrap();
    // Someone else takes the lock once it ran out; the next renewal finds out.
    let t0 = server.now();
    server.advance(LOCK_SECS + 1);
    server.share(&id, GRACE, DocRole::Editor);
    server.take_lock(&id, GRACE);
    h.state_mut().session.cloud.set_clock(Some(Arc::new(move || t0 + RENEW_SECS)));
    h.run_steps(4);
    assert!(page_has(&h, "The edit lock was lost"));
    h.get_by_role_and_label(Role::Button, "Save a copy on the server").click();
    h.run_steps(4);
    let copy = server.ids().pop().unwrap();
    assert_ne!(copy, id);
    assert_eq!(server.versions(&id), 1, "the original isn't overwritten");
    assert!(!page_has(&h, "The edit lock was lost"));
    assert!(!h.state().session.active().unwrap().is_dirty());
}

#[test]
fn info_lists_the_versions_and_opens_one_to_view() {
    let server = server();
    let mut h = window(&server, ADA, Arc::new(ScriptedFiles::new()));
    h.state_mut().run("share.upload", json!({"name": "Plan"})).unwrap();
    h.state_mut().run("slide.new", json!({})).unwrap();
    h.state_mut().run("share.save", json!({})).unwrap();
    page(&mut h, "info");
    assert!(page_has(&h, "Version history"));
    assert!(page_has(&h, "Version 2 · Ada Lovelace"));
    assert!(page_has(&h, "Version 1 · Ada Lovelace"));
    // Newest first: version 2, then version 1.
    page_buttons(&h, "Open")[1].click();
    h.run_steps(4);
    assert_eq!(h.state().session.documents().len(), 2);
    assert_eq!(h.state().session.active().unwrap().title(), "Plan (version 1)");
    assert!(page_has(&h, "This is version 1, opened to view."));
}

#[test]
fn every_page_includes_share() {
    let server = server();
    let mut h = window(&server, ADA, Arc::new(ScriptedFiles::new()));
    page(&mut h, "info");
    h.get_by_role_and_label(Role::Group, "File navigation").get_by_role_and_label(Role::Button, "Share").click();
    h.run_steps(3);
    assert_eq!(h.state().backstage.as_ref().map(|b| b.page), Some(crate::backstage::Page::Share));
    assert!(h.get_by_role_and_label(Role::Button, "Upload and share").accesskit_node().label().is_some());
}

#[test]
fn file_share_says_what_the_link_gives_changes_it_and_stops_sharing() {
    use turappt_account::docs::LinkScope;
    let server = server();
    let mut h = window(&server, ADA, Arc::new(ScriptedFiles::new()));
    page(&mut h, "share");
    h.get_by_role_and_label(Role::Button, "Upload and share").click();
    h.run_steps(4);
    let id = server.ids().pop().expect("uploaded");
    assert!(page_has(&h, "Everyone in your organisation with the link can edit."));
    // Copy link says so on the page, not only in the status bar.
    h.get_by_role_and_label(Role::Button, "Copy link").click();
    h.run_steps(3);
    assert!(page_has(&h, "Link copied"));
    // Grace opens the link: Ada sees her, marked as having come through it.
    let mut grace = turappt_engine::Session::with_new();
    let client = server.client(GRACE);
    grace.cloud.set_transport(Some(Arc::new(move || Arc::new(client.clone()) as Arc<dyn Transport>)));
    grace.execute("share.openLink", &json!({"link": format!("https://turaoffice.example/d/{id}")})).unwrap();
    h.state_mut().run("share.people", json!({})).unwrap();
    h.run_steps(3);
    assert!(page_has(&h, "(opened the link)"));
    // Only people I choose, through the panel's own Apply.
    h.state_mut().cloud.link_scope = Some(LinkScope::People);
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Apply link settings").click();
    h.run_steps(4);
    assert!(page_has(&h, "Only the people listed below can open this presentation."));
    assert!(!page_has(&h, "(opened the link)"), "narrowing the link forgets who came through it");
    // Stop sharing removes the people added by name too.
    server.share(&id, GRACE, DocRole::Viewer);
    h.state_mut().run("share.people", json!({})).unwrap();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Stop sharing").click();
    h.run_steps(4);
    assert!(server.shares(&id).is_empty());
}

#[test]
fn file_open_opens_a_pasted_link() {
    let server = server();
    let theirs = server.put(GRACE, "Theirs.pptx", pptx());
    server.set_link(&theirs, turappt_account::docs::LinkScope::Org, DocRole::Viewer);
    let mut h = window(&server, ADA, Arc::new(ScriptedFiles::new()));
    page(&mut h, "open");
    h.get_by_label("TuraOffice").click();
    h.run_steps(4);
    type_into(&mut h, "Open a link someone sent you", &format!("https://turaoffice.example/d/{theirs}"));
    h.get_by_role_and_label(Role::Button, "Open link").click();
    h.run_steps(6);
    let uid = h.state().session.active().unwrap().uid;
    let sd = h.state().session.cloud.doc(uid).expect("opened from the link");
    assert_eq!(sd.document.id, theirs);
    assert_eq!(sd.read_only, Some(turappt_engine::cloud::ReadOnly::Viewer));
    assert!(server.requests().iter().any(|(who, _, path)| who == ADA && path.ends_with("/join")));
}
