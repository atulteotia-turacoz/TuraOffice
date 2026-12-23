//! Documents on the TuraOffice server in the window: File › Share's panel, File › Open's
//! TuraOffice lists and the read-only bar, against the in-memory server.

use super::*;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use turaword_account::Api as _;
use turaword_account::fake::FakeApi;
use turaword_account::fake_documents::FakeDocuments;

const ADA: &str = "ada@example.com";
const BOB: &str = "bob@example.com";

fn server() -> (FakeApi, FakeDocuments) {
    let api = FakeApi::new();
    api.add_user(ADA, "correct horse", "Ada Lovelace", false);
    api.add_user(BOB, "correct horse", "Bob Builder", false);
    let docs = FakeDocuments::new(api.clone());
    (api, docs)
}

/// A window signed in (as the browser version is, through the website) as `email`, whose
/// requests reach the fake server.
fn app_as(api: &FakeApi, docs: &FakeDocuments, email: &str, name: &str) -> WordApp {
    let token = api.login(email, "correct horse").unwrap().0;
    let docs = docs.clone();
    let mut a = app().with_browser_account(Some(crate::BrowserAccount { name: name.into(), email: email.into() }));
    turaword_engine::server_docs::set_transport(&mut a.session, Some(Arc::new(move || Box::new(docs.transport(Some(token.clone()))))));
    a
}

/// File › Share uploads the document, then lists its people with the link, and the owner adds
/// someone as an editor.
#[test]
fn the_share_panel_uploads_and_adds_people() {
    let (api, docs) = server();
    let mut a = app_as(&api, &docs, ADA, "Ada Lovelace");
    a.run("text.insert", json!({"text": "Quarterly plan"})).unwrap();
    a.run("ui.backstage", json!({"value": true, "page": "share"})).unwrap();
    let mut h = crate::test_harness::builder().with_size(egui::vec2(1440.0, 1400.0)).build_eframe(|_| a);
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Save to TuraOffice and share").click();
    assert!(step_until(&mut h, |h| h.query_by_role_and_label(Role::Button, "Copy link").is_some()), "the link shows once it is uploaded");
    assert!(step_until(&mut h, |h| h.query_by_label_contains("Ada Lovelace (ada@example.com)").is_some()), "the owner is listed");
    assert!(h.query_by_label_contains("/d/").is_some(), "the link is shown");
    h.get_by_role_and_label(Role::RadioButton, "Edit").click();
    h.run_steps(2);
    h.state_mut().server_rt.email = BOB.into();
    h.run_steps(1);
    h.get_by_role_and_label(Role::Button, "Add person").click();
    assert!(step_until(&mut h, |h| h.query_by_label_contains("Bob Builder (bob@example.com)").is_some()), "Bob is listed");
    assert!(h.query_by_role_and_label(Role::Button, "Remove Bob Builder").is_some());
    let lists = {
        let token = api.login(BOB, "correct horse").unwrap().0;
        let t = docs.transport(Some(token));
        turaword_account::documents::block_on(turaword_account::documents::Client::new(&t, "turaword").list()).unwrap()
    };
    assert_eq!(lists.shared.first().map(|d| d.role), Some(turaword_account::documents::Role::Editor), "Bob may edit");
    // An account that doesn't exist: said in words, nobody added.
    h.state_mut().server_rt.email = "nobody@example.com".into();
    h.run_steps(1);
    h.get_by_role_and_label(Role::Button, "Add person").click();
    assert!(step_until(&mut h, |h| h.query_all_by_label_contains("No account has this email").next().is_some()), "the server's reason is shown");
}

/// File › Open lists My documents and Shared with me; opening one shared as a viewer shows it
/// read-only with the bar.
#[test]
fn the_open_page_lists_server_documents_and_a_viewer_gets_the_bar() {
    let (api, docs) = server();
    // Ada shares a document with Bob as a viewer.
    let id = {
        let token = api.login(ADA, "correct horse").unwrap().0;
        let t = docs.transport(Some(token));
        let c = turaword_account::documents::Client::new(&t, "turaword");
        let mut s = Session::new(turaword_doc::Document::new());
        s.run("text.insert", &json!({"text": "Shared words"})).unwrap();
        let bytes = turaword_engine::io::save_bytes("Notes.docx", &s.doc).unwrap();
        let d = turaword_account::documents::block_on(c.create("Notes.docx", bytes)).unwrap();
        turaword_account::documents::block_on(c.share(&d.id, BOB, turaword_account::documents::Role::Viewer)).unwrap();
        d.id
    };
    let mut a = app_as(&api, &docs, BOB, "Bob Builder");
    a.run("ui.backstage", json!({"value": true, "page": "open"})).unwrap();
    let mut h = harness(a);
    assert!(step_until(&mut h, |h| h.query_by_label_contains("Notes.docx").is_some()), "the shared document is listed");
    assert!(h.query_by_label("My documents").is_some() && h.query_by_label("Shared with me").is_some());
    assert!(h.query_by_label_contains("Documents you share from TuraWord").is_some(), "Bob owns none");
    h.get_by_label_contains("Notes.docx").click();
    assert!(step_until(&mut h, |h| !h.state().ui.backstage), "File closes once it opens");
    assert!(step_until(&mut h, |h| h.query_by_label_contains("You can view this document.").is_some()), "the read-only bar");
    assert!(h.state().session.doc.plain_text(turaword_doc::StoryRef::Body).contains("Shared words"));
    assert!(h.query_by_label_contains("Open again").is_some(), "the bar offers Open again");
    assert!(h.state_mut().run("text.insert", json!({"text": "x"})).is_err(), "a viewer can't edit");
    let _ = id;
}

/// The browser version starts on the Start screen (no document) and then opens `?doc=<id>`, the
/// `/d/<id>` link: the open must not be refused for want of a document, and the lists of File ›
/// Open › TuraOffice load from the Start screen too.
#[test]
fn a_shared_link_opens_from_the_start_screen() {
    let (api, docs) = server();
    let id = {
        let token = api.login(ADA, "correct horse").unwrap().0;
        let t = docs.transport(Some(token));
        let c = turaword_account::documents::Client::new(&t, "turaword");
        let mut s = Session::new(turaword_doc::Document::new());
        s.run("text.insert", &json!({"text": "Linked words"})).unwrap();
        let bytes = turaword_engine::io::save_bytes("Linked.docx", &s.doc).unwrap();
        let d = turaword_account::documents::block_on(c.create("Linked.docx", bytes)).unwrap();
        turaword_account::documents::block_on(c.share(&d.id, BOB, turaword_account::documents::Role::Editor)).unwrap();
        d.id
    };
    let mut a = app_as(&api, &docs, BOB, "Bob Builder");
    assert!(a.start_screen() && !a.has_document(), "the browser starts with no document");
    assert!(a.run("file.serverDocuments", json!({})).is_ok(), "File › Open › TuraOffice lists from the Start screen");
    a.open_server_document(&id);
    assert!(a.has_document(), "the linked document is open");
    assert!(a.session.doc.plain_text(turaword_doc::StoryRef::Body).contains("Linked words"));
    assert_eq!(turaword_engine::server_docs::status(&a.session)["editing"], true, "an editor takes the lock");
}
