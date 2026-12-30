//! Server documents against the in-memory server: saving, conflicts, a lost lock, no network,
//! read-only documents, the lock's renewal and release, sharing and versions.

use std::sync::Arc;

use serde_json::json;
use turaword_account::Api as _;
use turaword_account::fake::FakeApi;
use turaword_account::fake_documents::FakeDocuments;
use turaword_doc::StoryRef;

use super::{ReadOnly, TransportFactory, set_transport, tick};
use crate::Session;

const ADA: &str = "ada@example.com";
const BOB: &str = "bob@example.com";

fn accounts() -> (FakeApi, FakeDocuments) {
    let api = FakeApi::new();
    api.add_user(ADA, "correct horse", "Ada Lovelace", false);
    api.add_user(BOB, "correct horse", "Bob Builder", false);
    let docs = FakeDocuments::new(api.clone());
    (api, docs)
}

/// A session signed in to the fake server as `email`.
fn session_as(api: &FakeApi, docs: &FakeDocuments, email: &str) -> Session {
    let token = api.login(email, "correct horse").unwrap().0;
    let docs = docs.clone();
    let factory: TransportFactory = Arc::new(move || Box::new(docs.transport(Some(token.clone()))));
    let mut s = Session::new(crate::blank_document(&Default::default()));
    set_transport(&mut s, Some(factory));
    s
}

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

fn type_text(s: &mut Session, t: &str) {
    s.run("text.insert", &json!({"text": t})).unwrap();
}

/// Ada uploads a document with `t` in it; returns the session and the server id.
fn shared_doc(api: &FakeApi, docs: &FakeDocuments, t: &str) -> (Session, String) {
    let mut s = session_as(api, docs, ADA);
    type_text(&mut s, t);
    let st = s.run("file.shareToServer", &json!({"name": "Plan"})).unwrap();
    assert_eq!(st["name"], "Plan.docx");
    let id = st["id"].as_str().unwrap().to_string();
    (s, id)
}

#[test]
fn a_shared_document_saves_to_the_server_as_a_new_version() {
    let (api, docs) = accounts();
    let (mut s, id) = shared_doc(&api, &docs, "First draft");
    let st = s.run("file.serverStatus", &json!({})).unwrap();
    assert_eq!((st["editing"].as_bool(), st["role"].as_str(), st["version"].as_u64()), (Some(true), Some("owner"), Some(1)));
    assert!(!s.dirty, "the upload is the document's saved state");
    assert!(st["people"].as_array().is_some_and(|p| p.len() == 1), "the owner is listed");
    type_text(&mut s, " and more");
    assert!(s.dirty);
    let r = s.run("file.save", &json!({})).unwrap();
    assert_eq!((r["saved"].as_bool(), r["version"].as_u64()), (Some(true), Some(2)));
    assert!(!s.dirty);
    assert_eq!(docs.version_count(&id), 2);
    // What the server keeps opens as what was saved.
    let mut bob = session_as(&api, &docs, BOB);
    s.run("file.shareAdd", &json!({"email": BOB, "role": "viewer"})).unwrap();
    bob.run("file.openFromServer", &json!({"id": id})).unwrap();
    assert!(text(&bob).contains("First draft and more"));
}

#[test]
fn a_newer_version_on_the_server_is_never_overwritten() {
    let (api, docs) = accounts();
    let (mut s, id) = shared_doc(&api, &docs, "Mine");
    // The lock runs out unrenewed; Bob saves meanwhile.
    docs.advance(300);
    docs.save_as_someone_else(&id, BOB, b"bob's bytes");
    type_text(&mut s, " edited");
    let e = s.run("file.save", &json!({})).unwrap_err().to_string();
    assert!(e.contains("copy"), "the failure offers a copy: {e}");
    let st = s.run("file.serverStatus", &json!({})).unwrap();
    assert!(st["problem"].as_str().is_some(), "{st}");
    assert_eq!(docs.current_bytes(&id).as_deref(), Some(&b"bob's bytes"[..]), "Bob's version stays");
    assert!(s.dirty && text(&s).contains("Mine edited"), "the changes are kept");
    // A second Save is refused the same way, without a request that could overwrite.
    let before = docs.version_count(&id);
    assert!(s.run("file.save", &json!({})).is_err());
    assert_eq!(docs.version_count(&id), before);
    // Save as a copy on the server: a new document that this one now saves to.
    let st = s.run("file.saveCopyToServer", &json!({})).unwrap();
    assert_ne!(st["id"].as_str(), Some(id.as_str()));
    assert_eq!((st["readOnly"].is_null(), st["problem"].is_null(), st["editing"].as_bool()), (true, true, Some(true)));
    assert!(!s.dirty);
}

#[test]
fn a_lost_lock_makes_the_document_read_only_and_keeps_the_changes() {
    let (api, docs) = accounts();
    let (mut s, id) = shared_doc(&api, &docs, "Mine");
    docs.advance(300);
    docs.lock_as_someone_else(&id, BOB);
    type_text(&mut s, " edited");
    assert!(s.run("file.save", &json!({})).is_err());
    let st = s.run("file.serverStatus", &json!({})).unwrap();
    assert_eq!(st["readOnly"]["reason"], "lockLost");
    assert_eq!(st["editing"].as_bool(), Some(false));
    // Read-only now: edits are refused, the changes stay.
    assert!(s.run("text.insert", &json!({"text": "x"})).is_err());
    assert!(s.why_disabled("text.insert").is_some());
    assert!(text(&s).contains("Mine edited"));
    assert_eq!(docs.lock_holder(&id).as_deref(), Some(BOB));
}

#[test]
fn a_save_the_network_lost_keeps_the_changes_and_the_next_save_retries() {
    let (api, docs) = accounts();
    let (mut s, id) = shared_doc(&api, &docs, "Draft");
    type_text(&mut s, " two");
    docs.set_down(true);
    let e = s.run("file.save", &json!({})).unwrap_err().to_string();
    assert!(e.contains("failed"), "{e}");
    assert_eq!(s.run("file.serverStatus", &json!({})).unwrap()["problem"], "offline");
    assert!(s.dirty);
    docs.set_down(false);
    let r = s.run("file.save", &json!({})).unwrap();
    assert_eq!(r["version"].as_u64(), Some(2));
    assert!(!s.dirty);
    assert_eq!(docs.version_count(&id), 2);
    assert!(s.run("file.serverStatus", &json!({})).unwrap()["problem"].is_null());
}

#[test]
fn a_viewer_and_someone_else_editing_open_read_only() {
    let (api, docs) = accounts();
    let (mut ada, id) = shared_doc(&api, &docs, "Shared text");
    ada.run("file.shareAdd", &json!({"email": BOB, "role": "viewer"})).unwrap();
    let mut bob = session_as(&api, &docs, BOB);
    let lists = bob.run("file.serverDocuments", &json!({})).unwrap();
    assert_eq!(lists["shared"][0]["id"].as_str(), Some(id.as_str()));
    assert!(lists["owned"].as_array().is_some_and(Vec::is_empty));
    let st = bob.run("file.openFromServer", &json!({"id": id})).unwrap();
    assert_eq!(st["readOnly"]["reason"], "viewer");
    assert!(bob.run("text.insert", &json!({"text": "x"})).is_err());
    assert!(bob.run("file.save", &json!({})).is_err());
    // As an editor, while Ada edits: read-only, naming her.
    ada.run("file.shareAdd", &json!({"email": BOB, "role": "editor"})).unwrap();
    let mut bob = session_as(&api, &docs, BOB);
    let st = bob.run("file.openFromServer", &json!({"id": id})).unwrap();
    assert_eq!((st["readOnly"]["reason"].as_str(), st["readOnly"]["name"].as_str()), (Some("editedBy"), Some("Ada Lovelace")));
    // Ada closes it (letting the lock go); Open again gives Bob the lock.
    let doc = ada.document_id();
    ada.close_document(doc).unwrap();
    assert_eq!(docs.lock_holder(&id), None, "closing let the lock go");
    let st = bob.run("file.reopenFromServer", &json!({})).unwrap();
    assert_eq!((st["readOnly"].is_null(), st["editing"].as_bool()), (true, Some(true)));
    assert!(bob.run("text.insert", &json!({"text": "Bob: "})).is_ok());
}

#[test]
fn the_lock_is_renewed_and_a_document_that_cant_renew_turns_read_only() {
    let (api, docs) = accounts();
    let (mut s, id) = shared_doc(&api, &docs, "Text");
    let start = crate::cmd::now_unix();
    let before = docs.requests();
    tick(&mut s, start + 5);
    assert_eq!(docs.requests(), before, "nothing is due yet");
    tick(&mut s, start + super::RENEW_SECONDS + 1);
    assert_eq!(docs.requests(), before + 1, "the lock was renewed");
    // No network for longer than the lock lasts.
    docs.set_down(true);
    tick(&mut s, crate::cmd::now_unix() + super::LOCK_SECONDS + 5);
    assert_eq!(super::link(&s).and_then(|l| l.read_only.clone()), Some(ReadOnly::LockLost));
    assert!(s.run("text.insert", &json!({"text": "x"})).is_err());
    let _ = id;
}

#[test]
fn a_renewal_that_fails_is_not_tried_again_every_frame() {
    let (api, docs) = accounts();
    let (mut s, _id) = shared_doc(&api, &docs, "Text");
    docs.set_down(true);
    let due = crate::cmd::now_unix() + super::RENEW_SECONDS + 1;
    let before = docs.refused();
    tick(&mut s, due);
    let after_first = docs.refused();
    assert!(after_first > before, "the due renewal was tried");
    // A minute of frames at 60 a second, shorter than the retry wait: no more requests.
    for frame in 0..60 {
        tick(&mut s, due + frame * (super::RENEW_RETRY_SECONDS - 1) / 60);
    }
    assert_eq!(docs.refused(), after_first, "a failed renewal waits before the next");
    tick(&mut s, crate::cmd::now_unix() + super::RENEW_SECONDS + super::RENEW_RETRY_SECONDS + 1);
    assert!(docs.refused() > after_first, "it is tried again after the wait");
}

#[test]
fn versions_can_be_listed_opened_read_only_and_restored() {
    let (api, docs) = accounts();
    let (mut s, id) = shared_doc(&api, &docs, "One");
    type_text(&mut s, " two");
    s.run("file.save", &json!({})).unwrap();
    let st = s.run("file.serverVersions", &json!({})).unwrap();
    let list: Vec<u64> = st["versions"].as_array().unwrap().iter().filter_map(|v| v["version"].as_u64()).collect();
    assert_eq!(list, vec![2, 1]);
    let home = s.document_id();
    let st = s.run("file.openServerVersion", &json!({"version": 1})).unwrap();
    assert_eq!(st["readOnly"]["reason"], "oldVersion");
    assert_ne!(s.document_id(), home, "the version opens beside the document");
    assert!(text(&s).contains("One") && !text(&s).contains("two"));
    assert!(s.run("text.insert", &json!({"text": "x"})).is_err());
    s.activate(home).unwrap();
    let st = s.run("file.restoreServerVersion", &json!({"version": 1})).unwrap();
    assert_eq!(st["version"].as_u64(), Some(3));
    assert!(!text(&s).contains("two"));
    assert_eq!(st["editing"].as_bool(), Some(true), "the editor keeps the lock");
    assert_eq!(docs.version_count(&id), 3);
}

#[test]
fn only_accounts_that_exist_can_be_added_and_people_can_be_removed() {
    let (api, docs) = accounts();
    let (mut s, _) = shared_doc(&api, &docs, "Text");
    assert!(s.run("file.shareAdd", &json!({"email": "nobody@example.com", "role": "editor"})).is_err());
    assert!(s.run("file.shareAdd", &json!({"email": BOB, "role": "owner"})).is_err());
    let st = s.run("file.shareAdd", &json!({"email": BOB, "role": "editor"})).unwrap();
    let people = st["people"].as_array().unwrap();
    assert_eq!(people.len(), 2);
    let bob = people.iter().find(|p| p["email"] == BOB).unwrap()["userId"].as_i64().unwrap();
    let st = s.run("file.shareRemove", &json!({"userId": bob})).unwrap();
    assert_eq!(st["people"].as_array().map(Vec::len), Some(1));
}

#[test]
fn a_document_saved_to_this_computer_stops_saving_to_the_server() {
    let (api, docs) = accounts();
    let (mut s, id) = shared_doc(&api, &docs, "Text");
    let dir = std::env::temp_dir().join(format!("turaword-server-docs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("local.docx");
    s.run("file.save", &json!({"path": path.to_string_lossy()})).unwrap();
    assert!(!s.run("file.serverStatus", &json!({})).unwrap()["onServer"].as_bool().unwrap());
    assert_eq!(docs.lock_holder(&id), None, "its lock went");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The browser lets go of its locks as the tab closes: `held_locks` lists each lock the open
/// documents hold (and only those), and the release request built from it frees the document for
/// someone else, without an answer being read.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_locks_a_closing_tab_lets_go_are_the_ones_held() {
    let (api, docs) = accounts();
    let (mut ada, id) = shared_doc(&api, &docs, "Shared text");
    ada.run("file.shareAdd", &json!({"email": BOB, "role": "viewer"})).unwrap();
    let held = super::held_locks(&mut ada);
    assert_eq!(held.iter().map(|(d, _)| d.as_str()).collect::<Vec<_>>(), vec![id.as_str()]);
    assert!(super::holds_locks(&mut ada), "listing them keeps them");
    // A viewer holds none.
    let mut bob = session_as(&api, &docs, BOB);
    bob.run("file.openFromServer", &json!({"id": id})).unwrap();
    assert!(super::held_locks(&mut bob).is_empty());
    // What the tab sends: the release, carried by the session's own transport here.
    let token = api.login(ADA, "correct horse").unwrap().0;
    let transport = docs.transport(Some(token));
    let (doc, lock) = &held[0];
    let request = turaword_account::documents::Client::release_request(doc, lock);
    let answer = turaword_account::documents::block_on(turaword_account::documents::Transport::send(&transport, request)).unwrap();
    assert!((200..300).contains(&answer.status), "{answer:?}");
    assert_eq!(docs.lock_holder(&id), None, "the lock went");
}

#[test]
fn a_link_opens_for_everyone_in_the_organisation_until_the_owner_narrows_it() {
    let (api, docs) = accounts();
    let (mut ada, id) = shared_doc(&api, &docs, "Linked text");
    let st = ada.run("file.serverStatus", &json!({})).unwrap();
    assert_eq!(st["sharing"]["scope"], "org", "a new document's link works for the organisation");
    let link = st["link"].as_str().unwrap().to_string();
    assert!(link.ends_with(&format!("/d/{id}")), "{link}");

    // Bob isn't named: the link he was sent opens it (read-only while Ada holds the edit lock),
    // and it shows under "Shared with me"; Ada sees him among the people with access.
    let mut bob = session_as(&api, &docs, BOB);
    let st = bob.run("file.openLink", &json!({"link": format!("  {link}  ")})).unwrap();
    assert_eq!((st["onServer"].as_bool(), st["readOnly"]["reason"].as_str()), (Some(true), Some("editedBy")), "{st}");
    assert!(text(&bob).contains("Linked text"));
    let lists = bob.run("file.serverDocuments", &json!({})).unwrap();
    assert_eq!(lists["shared"][0]["id"].as_str(), Some(id.as_str()));
    let st = ada.run("file.sharePeople", &json!({})).unwrap();
    assert_eq!((st["people"][1]["email"].as_str(), st["people"][1]["viaLink"].as_bool()), (Some(BOB), Some(true)), "{st}");

    // Only people I choose: the link no longer opens it for Bob.
    let st = ada.run("file.shareLink", &json!({"scope": "people", "role": "viewer"})).unwrap();
    assert_eq!(st["sharing"]["scope"], "people", "{st}");
    let mut carl = session_as(&api, &docs, BOB);
    assert!(carl.run("file.openLink", &json!({"link": link})).is_err());
    // Not a link at all, and "anyone" while the organisation doesn't allow it.
    assert!(carl.run("file.openLink", &json!({"link": "https://example.com/somewhere/else"})).is_err());
    assert!(ada.run("file.shareLink", &json!({"scope": "anyone"})).is_err());
    assert!(ada.run("file.shareLink", &json!({"scope": "org", "expiresInDays": 0})).is_err());
    // Back to the organisation for a week (the client counts the week from its own clock, so the
    // server's is set to it); then Stop sharing.
    docs.set_now(i64::try_from(crate::cmd::now_unix()).unwrap());
    let st = ada.run("file.shareLink", &json!({"scope": "org", "role": "editor", "expiresInDays": 7})).unwrap();
    assert!(st["sharing"]["expiresAt"].as_i64().is_some(), "{st}");
    let st = ada.run("file.shareStop", &json!({})).unwrap();
    assert_eq!(st["sharing"]["scope"], "people", "{st}");
    assert!(session_as(&api, &docs, BOB).run("file.openLink", &json!({"link": link})).is_err());
    // Only the owner changes the link.
    assert!(bob.run("file.shareLink", &json!({"scope": "org"})).is_err());
}

#[test]
fn someone_viewing_is_told_when_a_newer_version_is_saved_and_open_again_shows_it() {
    let (api, docs) = accounts();
    let (mut ada, id) = shared_doc(&api, &docs, "Version one");
    ada.run("file.shareAdd", &json!({"email": BOB, "role": "viewer"})).unwrap();
    let mut bob = session_as(&api, &docs, BOB);
    bob.run("file.openFromServer", &json!({"id": id})).unwrap();
    let now = crate::cmd::now_unix();
    tick(&mut bob, now + super::WATCH_SECONDS + 1);
    assert!(bob.run("file.serverStatus", &json!({})).unwrap()["newer"].is_null(), "nothing newer yet");
    // Ada saves version 2; Bob's next look says so, naming her, and nothing of his is lost.
    type_text(&mut ada, " and two");
    ada.run("file.save", &json!({})).unwrap();
    tick(&mut bob, now + 2 * super::WATCH_SECONDS + 2);
    let st = bob.run("file.serverStatus", &json!({})).unwrap();
    assert_eq!((st["newer"]["version"].as_u64(), st["newer"]["by"].as_str()), (Some(2), Some("Ada Lovelace")), "{st}");
    let st = bob.run("file.reopenFromServer", &json!({})).unwrap();
    assert!(st["newer"].is_null());
    assert_eq!(st["version"].as_u64(), Some(2));
    assert!(text(&bob).contains("and two"));
}
