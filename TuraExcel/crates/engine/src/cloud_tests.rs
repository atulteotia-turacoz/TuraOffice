//! Workbooks on the TuraOffice server (`cloud`, `share.*`) against the in-memory server.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use turaexcel_account::docs::{DocRole, LOCK_SECS, RENEW_SECS, Transport};
use turaexcel_account::fake_docs::FakeDocsServer;

use crate::Session;
use crate::cloud::{Problem, ReadOnly};

const ADA: &str = "ada@example.com";
const GRACE: &str = "grace@example.com";

fn server() -> FakeDocsServer {
    let server = FakeDocsServer::new();
    server.add_account("Ada Lovelace", ADA);
    server.add_account("Grace Hopper", GRACE);
    server
}

/// A session of `email` on `server`, its clock the server's, requests finishing before commands return.
fn session_of(server: &FakeDocsServer, email: &str) -> Session {
    let mut s = new_session();
    let client = server.client(email);
    s.cloud.set_transport(Some(Arc::new(move || Arc::new(client.clone()) as Arc<dyn Transport>)));
    let clock = server.clone();
    s.cloud.set_clock(Some(Arc::new(move || clock.now())));
    s
}

fn status(s: &mut Session) -> Value {
    s.execute("share.status", json!({})).unwrap()
}

fn uid(s: &Session) -> u64 {
    s.active().unwrap().uid
}

fn dirty(s: &Session) -> bool {
    s.active().unwrap().is_dirty()
}

/// How many cells the active sheet has (each edit below adds one).
fn slides(s: &Session) -> usize {
    s.active().unwrap().wb.active().unwrap().cells.len()
}

/// A session with one blank workbook.
fn new_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s
}

/// An edit: a value in the next row of column A.
fn add_row(s: &mut Session) -> crate::Result<Value> {
    let n = slides(s);
    s.execute("cell.set", json!({"cell": format!("A{}", n + 1), "input": "x"}))
}

/// A blank workbook as the server keeps it.
fn blank_xlsx() -> Vec<u8> {
    crate::io::save_bytes_as(&new_session().active().unwrap().wb, "Book.xlsx", crate::io::FileKind::Xlsx).unwrap()
}

/// Shares the active workbook as `Plan.xlsx`; its server id.
fn upload(s: &mut Session) -> String {
    s.execute("share.upload", json!({"name": "Plan"})).unwrap();
    status(s)["server"]["id"].as_str().unwrap().to_string()
}

fn tick_events(s: &mut Session) -> Vec<Value> {
    s.execute("share.tick", json!({})).unwrap()["events"].as_array().cloned().unwrap_or_default()
}

#[test]
fn sharing_uploads_a_xlsx_takes_the_lock_and_becomes_the_file() {
    let server = server();
    let mut s = session_of(&server, ADA);
    add_row(&mut s).unwrap();
    let id = upload(&mut s);
    assert_eq!(server.versions(&id), 1);
    assert_eq!(turaexcel_xlsx::sniff(&server.bytes(&id, 1).unwrap()), turaexcel_xlsx::Format::Xlsx, "the server keeps a .xlsx");
    assert_eq!(server.lock_holder(&id).as_deref(), Some(ADA));
    assert!(!dirty(&s), "what was uploaded is saved");
    assert_eq!(s.active().unwrap().display_title(), "Plan.xlsx");
    assert_eq!(s.active().unwrap().path, None);
    let st = status(&mut s);
    assert_eq!(st["server"]["role"], "owner");
    assert_eq!(st["server"]["holdsLock"], true);
    assert_eq!(st["people"].as_array().unwrap().len(), 1, "the owner is listed");
    // Sharing twice is refused: Save goes there already.
    assert!(s.execute("share.upload", json!({})).is_err());
}

#[test]
fn people_are_added_and_removed_with_the_servers_words_for_failures() {
    let server = server();
    server.add_account_without_app("Word Only", "word@example.com");
    let mut s = session_of(&server, ADA);
    let id = upload(&mut s);
    let people = s.execute("share.add", json!({"email": GRACE, "role": "editor"})).unwrap();
    assert_eq!(people["people"].as_array().unwrap().len(), 2);
    assert_eq!(server.shares(&id), vec![(GRACE.to_string(), DocRole::Editor)]);
    let e = s.execute("share.add", json!({"email": "nobody@example.com", "role": "viewer"})).unwrap_err();
    assert!(e.to_string().contains("no TuraOffice account with that email"), "{e}");
    assert_eq!(status(&mut s)["errorKind"], "noAccount");
    let e = s.execute("share.add", json!({"email": "word@example.com", "role": "viewer"})).unwrap_err();
    assert!(e.to_string().contains("can't use TuraExcel"), "{e}");
    assert!(s.execute("share.add", json!({"email": "x@example.com", "role": "owner"})).is_err());
    s.execute("share.remove", json!({"userId": 2})).unwrap();
    assert!(server.shares(&id).is_empty());
}

#[test]
fn save_uploads_a_new_version_from_the_one_it_started_from() {
    let server = server();
    let mut s = session_of(&server, ADA);
    let id = upload(&mut s);
    add_row(&mut s).unwrap();
    assert!(dirty(&s));
    let r = s.execute("share.save", json!({})).unwrap();
    assert_eq!(r["version"], 2);
    assert!(!dirty(&s));
    assert_eq!(server.versions(&id), 2);
    assert_eq!(server.requests().last().map(|r| r.2.clone()).as_deref(), Some(format!("/v1/documents/{id}/content").as_str()));
    assert_eq!(status(&mut s)["server"]["base"], 2);
    assert!(tick_events(&mut s).iter().any(|e| e["kind"] == "saved"));
}

#[test]
fn a_newer_version_is_never_overwritten_and_a_copy_keeps_the_changes() {
    let server = server();
    let mut s = session_of(&server, ADA);
    let id = upload(&mut s);
    server.save_elsewhere(&id, GRACE, b"theirs".to_vec());
    add_row(&mut s).unwrap();
    let e = s.execute("share.save", json!({})).unwrap_err();
    assert!(e.to_string().contains("newer version"), "{e}");
    assert_eq!(server.versions(&id), 2, "nothing was saved over their version");
    assert_eq!(server.bytes(&id, 2).unwrap(), b"theirs");
    assert!(dirty(&s), "the changes are kept");
    assert_eq!(s.cloud.doc(uid(&s)).unwrap().problem, Some(Problem::Conflict));
    // Save again keeps refusing until a copy is made.
    assert!(s.execute("share.save", json!({})).is_err());
    assert_eq!(server.versions(&id), 2);
    s.execute("share.saveCopy", json!({})).unwrap();
    let copy = status(&mut s)["server"]["id"].as_str().unwrap().to_string();
    assert_ne!(copy, id);
    assert_eq!(server.versions(&copy), 1);
    assert!(!dirty(&s));
    assert_eq!(s.active().unwrap().display_title(), "Plan (copy).xlsx");
    assert_eq!(server.lock_holder(&copy).as_deref(), Some(ADA));
    assert_eq!(server.lock_holder(&id), None, "the original's lock went back");
    assert!(status(&mut s)["server"]["problem"].is_null());
}

#[test]
fn a_lost_lock_turns_the_workbook_read_only_and_keeps_the_changes() {
    let server = server();
    let mut s = session_of(&server, ADA);
    let id = upload(&mut s);
    s.execute("share.add", json!({"email": GRACE, "role": "editor"})).unwrap();
    add_row(&mut s).unwrap();
    let before = slides(&s);
    // The lock runs out on the server (this computer slept) and Grace takes it before the next
    // renewal reaches the server.
    let t0 = server.now();
    server.advance(LOCK_SECS + 1);
    server.take_lock(&id, GRACE);
    s.cloud.set_clock(Some(Arc::new(move || t0 + RENEW_SECS)));
    let events = tick_events(&mut s);
    assert!(events.iter().any(|e| e["kind"] == "lockLost"), "{events:?}");
    let sd = s.cloud.doc(uid(&s)).unwrap();
    assert_eq!(sd.read_only, Some(ReadOnly::LockLost));
    assert!(!sd.holds_lock());
    assert!(dirty(&s), "the unsaved changes are kept for a copy");
    // Nothing changes it now.
    let e = add_row(&mut s).unwrap_err();
    assert!(e.to_string().contains("edit lock was lost"), "{e}");
    assert_eq!(slides(&s), before);
    assert!(s.execute("share.save", json!({})).is_err());
    assert_eq!(server.versions(&id), 1);
    // A copy on the server keeps the changes and can be edited again.
    s.execute("share.saveCopy", json!({"name": "Plan mine"})).unwrap();
    assert!(s.cloud.doc(uid(&s)).unwrap().read_only.is_none());
    assert_eq!(slides(&s), before);
    add_row(&mut s).unwrap();
}

#[test]
fn a_save_that_finds_someone_else_holding_the_lock_names_them() {
    let server = server();
    let mut s = session_of(&server, ADA);
    let id = upload(&mut s);
    server.advance(LOCK_SECS + 1);
    server.share(&id, GRACE, DocRole::Editor);
    server.take_lock(&id, GRACE);
    add_row(&mut s).unwrap();
    assert!(s.execute("share.save", json!({})).is_err());
    match &s.cloud.doc(uid(&s)).unwrap().read_only {
        Some(ReadOnly::EditedBy(p)) => assert_eq!(p.email, GRACE),
        other => panic!("{other:?}"),
    }
    assert_eq!(server.versions(&id), 1);
}

#[test]
fn offline_a_save_keeps_the_changes_and_the_next_save_tries_again() {
    let server = server();
    let mut s = session_of(&server, ADA);
    let id = upload(&mut s);
    add_row(&mut s).unwrap();
    server.set_down(true);
    let e = s.execute("share.save", json!({})).unwrap_err();
    assert!(e.to_string().contains("Saving to the TuraOffice server failed"), "{e}");
    assert!(dirty(&s));
    assert_eq!(status(&mut s)["server"]["problem"]["kind"], "offline");
    assert!(tick_events(&mut s).iter().any(|e| e["kind"] == "saveFailed"));
    server.set_down(false);
    s.execute("share.save", json!({})).unwrap();
    assert!(!dirty(&s));
    assert_eq!(server.versions(&id), 2);
    assert!(status(&mut s)["server"]["problem"].is_null());
}

#[test]
fn renewals_keep_the_lock_and_offline_renewals_give_it_up_only_when_it_ran_out() {
    let server = server();
    let mut s = session_of(&server, ADA);
    let id = upload(&mut s);
    tick_events(&mut s);
    assert!(!s.cloud.wants_tick(), "nothing is due right after the lock was taken");
    server.advance(RENEW_SECS);
    assert!(s.cloud.wants_tick(), "a renewal is due");
    tick_events(&mut s);
    assert!(server.requests().iter().any(|r| r.2.ends_with("/lock/renew")));
    // Renewed: the lock lasts past the first 120 seconds.
    server.advance(LOCK_SECS - RENEW_SECS);
    tick_events(&mut s);
    assert_eq!(server.lock_holder(&id).as_deref(), Some(ADA));
    assert!(s.cloud.doc(uid(&s)).unwrap().holds_lock());
    // Offline: renewals fail, the lock is kept until it ran out, then the workbook is read-only.
    server.set_down(true);
    server.advance(RENEW_SECS);
    tick_events(&mut s);
    assert!(s.cloud.doc(uid(&s)).unwrap().read_only.is_none());
    server.advance(LOCK_SECS);
    let events = tick_events(&mut s);
    assert!(events.iter().any(|e| e["kind"] == "lockLost"), "{events:?}");
    assert_eq!(s.cloud.doc(uid(&s)).unwrap().read_only, Some(ReadOnly::LockLost));
}

#[test]
fn a_viewer_opens_read_only_and_can_still_look_around() {
    let server = server();
    let id = server.put(GRACE, "Theirs.xlsx", blank_xlsx());
    server.share(&id, ADA, DocRole::Viewer);
    let mut s = session_of(&server, ADA);
    let r = s.execute("share.open", json!({"id": id})).unwrap();
    assert_eq!(r["server"]["readOnly"]["kind"], "viewer");
    assert_eq!(s.active().unwrap().display_title(), "Theirs.xlsx");
    assert_eq!(s.read_only_reason().as_deref(), Some("You can view this workbook."));
    assert_eq!(server.lock_holder(&id), None, "a viewer takes no lock");
    let before = slides(&s);
    assert!(add_row(&mut s).is_err());
    assert_eq!(slides(&s), before);
    assert!(!dirty(&s));
    // Looking around changes nothing and is allowed.
    s.execute("window.list", json!({})).unwrap();
    s.execute("selection.set", json!({"range": "B2"})).unwrap();
}

#[test]
fn someone_else_editing_opens_read_only_until_open_again_takes_the_lock() {
    let server = server();
    let bytes = blank_xlsx();
    let id = server.put(GRACE, "Theirs.xlsx", bytes);
    server.share(&id, ADA, DocRole::Editor);
    server.take_lock(&id, GRACE);
    let mut s = session_of(&server, ADA);
    let r = s.execute("share.open", json!({"id": id})).unwrap();
    assert_eq!(r["server"]["readOnly"]["kind"], "editedBy");
    assert_eq!(r["server"]["readOnly"]["name"], "Grace Hopper");
    assert!(s.read_only_reason().unwrap().starts_with("Grace Hopper is editing"));
    // Opening it again shows the same window.
    let again = s.execute("share.open", json!({"id": id})).unwrap();
    assert_eq!(again["alreadyOpen"], true);
    // Grace finishes (her lock runs out) and saves a new version first.
    server.save_elsewhere(&id, GRACE, blank_xlsx());
    server.advance(LOCK_SECS + 1);
    let before = s.documents().len();
    s.execute("share.reopen", json!({})).unwrap();
    assert_eq!(s.documents().len(), before, "in the same window");
    let sd = s.cloud.doc(uid(&s)).unwrap();
    assert!(sd.read_only.is_none() && sd.holds_lock());
    assert_eq!(sd.base, 2, "the newest version");
    add_row(&mut s).unwrap();
    s.execute("share.save", json!({})).unwrap();
    assert_eq!(server.versions(&id), 3);
}

#[test]
fn versions_open_read_only_and_restore_makes_a_new_version() {
    let server = server();
    let mut s = session_of(&server, ADA);
    let id = upload(&mut s);
    let first = slides(&s);
    let original = uid(&s);
    add_row(&mut s).unwrap();
    s.execute("share.save", json!({})).unwrap();
    let list = s.execute("share.versions", json!({})).unwrap();
    assert_eq!(list["versions"].as_array().unwrap().iter().map(|v| v["version"].as_i64().unwrap()).collect::<Vec<_>>(), [2, 1]);
    s.execute("share.versions.open", json!({"version": 1})).unwrap();
    assert_ne!(uid(&s), original, "beside the workbook");
    assert_eq!(s.active().unwrap().display_title(), "Plan (version 1).xlsx");
    assert_eq!(slides(&s), first);
    assert!(matches!(s.read_only_reason(), Some(r) if r.contains("version 1")));
    s.execute("file.close", json!({})).unwrap();
    assert_eq!(uid(&s), original);
    assert_eq!(server.lock_holder(&id).as_deref(), Some(ADA), "closing a version leaves the lock alone");
    // Unsaved changes are never thrown away silently.
    add_row(&mut s).unwrap();
    assert!(s.execute("share.restore", json!({"version": 1})).is_err());
    let r = s.execute("share.restore", json!({"version": 1, "discard": true})).unwrap();
    assert_eq!(r["version"], 3);
    assert_eq!(slides(&s), first);
    assert!(!dirty(&s));
    assert_eq!(server.versions(&id), 3);
    assert_eq!(status(&mut s)["versions"].as_array().unwrap().len(), 3);
    add_row(&mut s).unwrap();
    assert_eq!(s.execute("share.save", json!({})).unwrap()["version"], 4);
}

#[test]
fn closing_and_quitting_give_the_lock_back() {
    let server = server();
    let mut s = session_of(&server, ADA);
    let id = upload(&mut s);
    s.execute("file.close", json!({})).unwrap();
    assert_eq!(server.lock_holder(&id), None);
    let mut s = session_of(&server, ADA);
    s.execute("share.open", json!({"id": id})).unwrap();
    assert_eq!(server.lock_holder(&id).as_deref(), Some(ADA));
    assert_eq!(s.execute("share.release", json!({"wait": true})).unwrap()["released"], 1);
    assert_eq!(server.lock_holder(&id), None);
}

#[test]
fn the_list_has_my_documents_and_those_shared_with_me() {
    let server = server();
    let theirs = server.put(GRACE, "Theirs.xlsx", b"x".to_vec());
    server.share(&theirs, ADA, DocRole::Viewer);
    let mut s = session_of(&server, ADA);
    let mine = upload(&mut s);
    let list = s.execute("share.list", json!({})).unwrap();
    assert_eq!(list["owned"][0]["id"], mine);
    assert_eq!(list["shared"][0]["id"], theirs);
    assert_eq!(s.cloud.list().unwrap().shared.len(), 1);
    // A workbook the server can't read doesn't open, and says why.
    let e = s.execute("share.open", json!({"id": theirs})).unwrap_err();
    assert!(e.to_string().contains("couldn't be read"), "{e}");
    assert!(s.execute("share.open", json!({"id": "../etc"})).is_err());
}

#[test]
fn in_the_background_results_wait_for_the_tick() {
    let server = server();
    let mut s = session_of(&server, ADA);
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    s.cloud.set_background(Some(Arc::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
    })));
    let r = s.execute("share.upload", json!({"name": "Plan"})).unwrap();
    assert_eq!(r["started"], true);
    for _ in 0..500 {
        if calls.load(Ordering::SeqCst) > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1, "the window is told");
    assert!(s.cloud.doc(uid(&s)).is_none(), "nothing changes before the tick");
    assert!(s.cloud.wants_tick());
    let events = tick_events(&mut s);
    assert!(events.iter().any(|e| e["kind"] == "uploaded"), "{events:?}");
    assert!(s.cloud.doc(uid(&s)).is_some());
    assert!(!s.cloud.busy(None));
}

#[test]
fn without_a_sign_in_the_desktop_has_no_server_documents() {
    let mut s = new_session();
    let e = s.execute("share.upload", json!({})).unwrap_err();
    assert!(e.to_string().contains("sign in to TuraOffice"), "{e}");
    assert_eq!(s.execute("share.status", json!({})).unwrap()["available"], false);
}

/// The browser version gives the lock back when its tab closes: the requests it sends then are
/// `DELETE /v1/documents/{id}/lock` with the token, and they release the lock on the server.
#[test]
fn leaving_sends_a_release_for_every_lock_held() {
    let server = server();
    let mut s = session_of(&server, ADA);
    assert!(s.cloud.leave_requests().is_empty(), "no lock, nothing to send");
    let id = upload(&mut s);
    assert_eq!(server.lock_holder(&id).as_deref(), Some(ADA));
    let requests = s.cloud.leave_requests();
    assert_eq!(requests.len(), 1);
    let r = &requests[0];
    assert_eq!(r.method, turaexcel_account::docs::Method::Delete);
    assert_eq!(r.path, format!("/v1/documents/{id}/lock"));
    assert!(r.header_value("X-Lock-Token").is_some_and(|t| !t.is_empty()));
    assert!(!format!("{r:?}").contains(r.header_value("X-Lock-Token").unwrap()), "the token stays out of logs");
    let client = server.client(ADA);
    let answer = turaexcel_account::docs::block_on(client.send(r.clone())).unwrap();
    assert!((200..300).contains(&answer.status), "{answer:?}");
    assert_eq!(server.lock_holder(&id), None, "Grace can edit at once");
    // A viewer's workbook holds no lock: nothing to send for it.
    let mut g = session_of(&server, GRACE);
    s.execute("share.add", json!({"email": GRACE, "role": "viewer"})).unwrap();
    g.execute("share.open", json!({"id": id})).unwrap();
    assert!(g.cloud.leave_requests().is_empty());
}

#[test]
fn file_save_goes_to_the_server_and_save_as_to_this_computer_lets_it_go() {
    let server = server();
    let mut s = session_of(&server, ADA);
    let id = upload(&mut s);
    add_row(&mut s).unwrap();
    let r = s.execute("file.save", json!({})).unwrap();
    assert_eq!(r["version"], 2, "Save of a server workbook is a new version there, not a Save As dialog");
    assert_eq!(server.versions(&id), 2);
    assert!(!dirty(&s));
    // Someone saves meanwhile (after a lost lock): File › Save never overwrites it.
    server.save_elsewhere(&id, GRACE, blank_xlsx());
    add_row(&mut s).unwrap();
    let e = s.execute("file.save", json!({})).unwrap_err();
    assert!(e.to_string().contains("newer version"), "{e}");
    assert_eq!(server.versions(&id), 3, "theirs stays the newest");
    assert!(dirty(&s), "the changes are kept");
    // Save As to this computer keeps the changes there and gives the lock back.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Local.xlsx");
    s.execute("file.saveAs", json!({"path": path.to_str().unwrap()})).unwrap();
    assert!(path.is_file());
    assert!(s.cloud.doc(uid(&s)).is_none());
    assert_eq!(server.lock_holder(&id), None);
    assert!(!dirty(&s));
}

#[test]
fn a_read_only_workbook_refuses_edits_and_keeps_its_contents() {
    let server = server();
    let id = server.put(GRACE, "Theirs.xlsx", blank_xlsx());
    server.share(&id, ADA, DocRole::Viewer);
    let mut s = session_of(&server, ADA);
    s.execute("share.open", json!({"id": id})).unwrap();
    for (cmd, params) in [
        ("cell.set", json!({"cell": "C3", "input": "1"})),
        ("home.bold", json!({})),
        ("home.insertSheet", json!({})),
        ("file.properties", json!({"title": "Mine"})),
    ] {
        let e = s.execute(cmd, params).unwrap_err();
        assert!(e.to_string().contains("You can view this workbook."), "{cmd}: {e}");
    }
    assert!(!dirty(&s));
    assert!(s.active().unwrap().undo.is_empty());
}

/// A comment as the active sheet has it: (cell, author, text, replies).
type Thread = (String, String, String, Vec<(String, String)>);

fn threads(s: &Session) -> Vec<Thread> {
    let sheet = s.active().unwrap().wb.active().unwrap().clone();
    sheet.comments.iter().map(|(at, c)| (at.a1(), c.author.clone(), c.text.clone(), c.replies.clone())).collect()
}

#[test]
fn comments_by_two_accounts_keep_their_authors_through_server_saves() {
    let server = server();
    let mut ada = session_of(&server, ADA);
    ada.execute("account.author", json!({"name": "Ada Lovelace"})).unwrap();
    ada.execute("review.newComment", json!({"cell": "B2", "text": "Please check the totals"})).unwrap();
    ada.execute("review.newNote", json!({"cell": "C3", "text": "Source: Q3 report"})).unwrap();
    let id = upload(&mut ada);
    s_share_with_grace(&mut ada);
    ada.execute("file.close", json!({})).unwrap();

    let mut grace = session_of(&server, GRACE);
    grace.execute("account.author", json!({"name": "Grace Hopper"})).unwrap();
    grace.execute("share.open", json!({"id": id})).unwrap();
    assert_eq!(server.lock_holder(&id).as_deref(), Some(GRACE));
    grace.execute("review.replyComment", json!({"cell": "B2", "text": "Checked, they add up"})).unwrap();
    // New Comment on Ada's comment answers it rather than rewriting it under her name.
    grace.execute("review.newComment", json!({"cell": "B2", "text": "One more thing"})).unwrap();
    grace.execute("review.newComment", json!({"cell": "D4", "text": "New row needed?"})).unwrap();
    grace.execute("share.save", json!({})).unwrap();
    grace.execute("file.close", json!({})).unwrap();

    let mut ada = session_of(&server, ADA);
    ada.execute("account.author", json!({"name": "Ada Lovelace"})).unwrap();
    ada.execute("share.open", json!({"id": id})).unwrap();
    let grace_said = |t: &str| ("Grace Hopper".to_string(), t.to_string());
    assert_eq!(
        threads(&ada),
        vec![
            (
                "B2".into(),
                "Ada Lovelace".into(),
                "Please check the totals".into(),
                vec![grace_said("Checked, they add up"), grace_said("One more thing")]
            ),
            ("C3".into(), "Ada Lovelace".into(), "Source: Q3 report".into(), vec![]),
            ("D4".into(), "Grace Hopper".into(), "New row needed?".into(), vec![]),
        ],
        "each comment, reply and note once, under the name of who wrote it"
    );
    let sheet = ada.active().unwrap().wb.active().unwrap().clone();
    assert!(!sheet.comments[&turaexcel_core::CellRef::parse("C3").unwrap()].threaded, "the note stays a note");
    ada.execute("review.replyComment", json!({"cell": "D4", "text": "Yes"})).unwrap();
    ada.execute("share.save", json!({})).unwrap();
    let (latest, _) = turaexcel_xlsx::read_xlsx(&server.bytes(&id, server.versions(&id)).unwrap()).unwrap();
    let d4 = &latest.sheets[0].comments[&turaexcel_core::CellRef::parse("D4").unwrap()];
    assert_eq!((d4.author.as_str(), d4.replies.clone()), ("Grace Hopper", vec![("Ada Lovelace".to_string(), "Yes".to_string())]));
}

fn s_share_with_grace(s: &mut Session) {
    s.execute("share.add", json!({"email": GRACE, "role": "editor"})).unwrap();
}

#[test]
fn a_shared_link_opens_for_the_organisation_until_the_owner_narrows_or_stops_it() {
    let server = server();
    server.add_account_without_app("Word Only", "word@example.com");
    let mut ada = session_of(&server, ADA);
    let id = upload(&mut ada);
    let st = status(&mut ada);
    assert_eq!(st["server"]["sharing"]["scope"], "org", "a shared workbook's link works for the organisation");
    let link = st["server"]["link"].as_str().unwrap().to_string();
    assert!(link.ends_with(&format!("/d/{id}")), "{link}");
    // Grace isn't named: the link opens it, read-only while Ada holds the edit lock, and it is
    // listed under Shared with me; Ada sees that she came through the link.
    let mut grace = session_of(&server, GRACE);
    let r = grace.execute("share.openLink", json!({"link": format!("  {link} ")})).unwrap();
    assert_eq!(r["server"]["readOnly"]["kind"], "editedBy", "{r}");
    assert_eq!(grace.execute("share.list", json!({})).unwrap()["shared"][0]["id"], id);
    let people = ada.execute("share.people", json!({})).unwrap();
    assert_eq!((people["people"][1]["email"].as_str(), people["people"][1]["via_link"].as_bool()), (Some(GRACE), Some(true)), "{people}");
    assert_eq!(people["anyoneLinks"], false);
    // Someone without the app is told why, not "not found".
    let e = session_of(&server, "word@example.com").execute("share.openLink", json!({"link": link})).unwrap_err();
    assert!(e.to_string().contains("can't use"), "{e}");
    // Not a link; anyone while the organisation doesn't allow it; days out of range; not the owner.
    assert!(grace.execute("share.openLink", json!({"link": "https://example.com/elsewhere"})).is_err());
    assert!(ada.execute("share.link", json!({"scope": "anyone"})).is_err());
    assert!(ada.execute("share.link", json!({"scope": "org", "expiresInDays": 0})).is_err());
    assert!(ada.execute("share.link", json!({"scope": "galaxy"})).is_err());
    assert!(grace.execute("share.link", json!({"scope": "people"})).is_err());
    // Can view for a week.
    let r = ada.execute("share.link", json!({"scope": "org", "role": "viewer", "expiresInDays": 7})).unwrap();
    assert_eq!(r["sharing"]["role"], "viewer");
    assert_eq!(r["sharing"]["expiresAt"], server.now() + 7 * 86_400);
    assert_eq!(status(&mut ada)["server"]["sharing"]["role"], "viewer");
    // Only people I choose: the link stops opening it for Grace.
    ada.execute("share.link", json!({"scope": "people", "role": "viewer"})).unwrap();
    assert!(session_of(&server, GRACE).execute("share.openLink", json!({"link": link})).is_err());
    // Stop sharing: named people go too.
    ada.execute("share.link", json!({"scope": "org"})).unwrap();
    ada.execute("share.add", json!({"email": GRACE, "role": "viewer"})).unwrap();
    let r = ada.execute("share.stop", json!({})).unwrap();
    assert_eq!(r["people"].as_array().unwrap().len(), 1);
    assert_eq!(status(&mut ada)["server"]["sharing"]["scope"], "people");
    assert!(server.shares(&id).is_empty());
    assert!(session_of(&server, GRACE).execute("share.openLink", json!({"link": id})).is_err());
}

#[test]
fn someone_viewing_is_told_when_a_newer_version_is_saved_and_open_again_shows_it() {
    let server = server();
    let bytes = blank_xlsx();
    let id = server.put(GRACE, "Theirs.xlsx", bytes.clone());
    server.share(&id, ADA, DocRole::Viewer);
    let mut s = session_of(&server, ADA);
    s.execute("share.open", json!({"id": id})).unwrap();
    server.advance(crate::cloud::WATCH_SECS + 1);
    assert!(s.cloud.wants_tick(), "a look is due");
    tick_events(&mut s);
    assert!(status(&mut s)["server"]["newer"].is_null(), "nothing newer yet");
    // Grace saves version 2: the next look says so, naming her; nothing is replaced on its own.
    server.save_elsewhere(&id, GRACE, bytes);
    server.advance(crate::cloud::WATCH_SECS + 1);
    let events = tick_events(&mut s);
    assert!(events.iter().any(|e| e["kind"] == "newer" && e["version"] == 2 && e["by"] == "Grace Hopper"), "{events:?}");
    let st = status(&mut s);
    assert_eq!((st["server"]["newer"]["version"].as_i64(), st["server"]["base"].as_i64()), (Some(2), Some(1)));
    // Open again shows it.
    s.execute("share.reopen", json!({})).unwrap();
    let st = status(&mut s);
    assert!(st["server"]["newer"].is_null());
    assert_eq!(st["server"]["base"], 2);
}
