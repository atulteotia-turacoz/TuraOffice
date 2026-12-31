//! The documents client: the requests it builds (recorded exchanges) and the answers it reads,
//! against the in-memory server.
//! Desktop only: the tests drive the client with `block_on`, which the browser build has no use for.
#![cfg(not(target_arch = "wasm32"))]

use std::sync::Mutex;

use serde_json::json;

use super::{Body, Client, DocError, Method, Reply, Request, Response, Role, Transport, block_on, percent_decode, percent_encode, with_extension};
use crate::fake::FakeApi;
use crate::fake_documents::FakeDocuments;
use crate::{Api as _, Token};

/// Answers each request with the next canned response and keeps what was asked.
struct Recorder {
    answers: Mutex<Vec<Response>>,
    seen: Mutex<Vec<Request>>,
}

impl Recorder {
    fn new(answers: Vec<Response>) -> Recorder {
        Recorder { answers: Mutex::new(answers.into_iter().rev().collect()), seen: Mutex::new(Vec::new()) }
    }
    fn seen(&self) -> Vec<Request> {
        self.seen.lock().unwrap().clone()
    }
}

impl Transport for Recorder {
    fn send(&self, request: Request) -> Reply<'_> {
        self.seen.lock().unwrap().push(request);
        let answer = self.answers.lock().unwrap().pop().ok_or(DocError::Offline("no more answers".into()));
        Box::pin(std::future::ready(answer))
    }
}

fn doc_json(version: u64, role: &str) -> serde_json::Value {
    json!({"id": "abc", "app": "turaword", "name": "Report.docx", "version": version, "size": 3,
           "owner": {"name": "Ada", "email": "ada@example.com"}, "role": role, "created_at": 0, "updated_at": 0,
           "updated_by": {"name": "Ada", "email": "ada@example.com"}, "lock": null, "link": "https://x.example/d/abc"})
}

#[test]
fn a_save_sends_the_version_it_started_from_and_the_lock_token() {
    let t = Recorder::new(vec![Response::json(200, &json!({"document": doc_json(8, "owner")}))]);
    let saved = block_on(Client::new(&t, "turaword").save("abc", b"new".to_vec(), 7, &Token::new("tok"))).unwrap();
    assert_eq!(saved.version, 8);
    let r = &t.seen()[0];
    assert_eq!((r.method, r.path.as_str()), (Method::Put, "/v1/documents/abc/content"));
    assert_eq!(r.header_value("if-match"), Some("7"));
    assert_eq!(r.header_value("X-Lock-Token"), Some("tok"));
    assert_eq!(r.body, Body::Bytes(b"new".to_vec()));
}

#[test]
fn conflict_lost_lock_and_someone_elses_lock_are_told_apart() {
    let t = Recorder::new(vec![
        Response::json(409, &json!({"error": "newer", "code": "conflict", "document": doc_json(9, "editor")})),
        Response::json(423, &json!({"error": "gone", "code": "no_lock"})),
        Response::json(423, &json!({"error": "held", "code": "locked", "document": doc_json(9, "editor")})),
    ]);
    let c = Client::new(&t, "turaword");
    let tok = Token::new("tok");
    assert!(matches!(block_on(c.save("abc", vec![1], 7, &tok)), Err(DocError::Conflict(d)) if d.version == 9));
    assert_eq!(block_on(c.save("abc", vec![1], 7, &tok)), Err(DocError::NoLock));
    assert!(matches!(block_on(c.save("abc", vec![1], 7, &tok)), Err(DocError::Locked(_))));
}

#[test]
fn the_name_and_app_go_in_the_query_encoded() {
    let t = Recorder::new(vec![Response::json(201, &json!({"document": doc_json(1, "owner")}))]);
    block_on(Client::new(&t, "turaword").create("Q1 report & notes.docx", vec![1, 2])).unwrap();
    let r = &t.seen()[0];
    assert_eq!(r.route(), "/v1/documents");
    assert_eq!(r.query("app").as_deref(), Some("turaword"));
    assert_eq!(r.query("name").as_deref(), Some("Q1 report & notes.docx"));
    assert!(!r.path.contains(' ') && !r.path.contains("& "));
    assert_eq!(percent_decode(&percent_encode("a/b ü%")), "a/b ü%");
}

#[test]
fn a_download_reads_its_version_from_the_header() {
    let t = Recorder::new(vec![Response { status: 200, headers: vec![("x-document-version".into(), "4".into())], body: b"PK".to_vec() }]);
    let c = block_on(Client::new(&t, "turaword").content("abc", None)).unwrap();
    assert_eq!((c.version, c.bytes.as_slice()), (4, &b"PK"[..]));
    assert!(t.seen()[0].download);
}

#[test]
fn bad_input_is_refused_before_anything_is_sent() {
    let t = Recorder::new(vec![]);
    let c = Client::new(&t, "turaword");
    assert!(block_on(c.create("a/b.docx", vec![1])).is_err());
    assert!(block_on(c.create("", vec![1])).is_err());
    assert!(block_on(c.create("ok.docx", vec![])).is_err());
    assert!(block_on(c.share("abc", "not an email", Role::Viewer)).is_err());
    assert!(block_on(c.share("abc", "b@example.com", Role::Owner)).is_err());
    assert!(t.seen().is_empty());
    assert_eq!(with_extension("Report", "docx"), "Report.docx");
    assert_eq!(with_extension("Report.DOCX", "docx"), "Report.DOCX");
}

/// The fake server with Ada (owner) and Bob, both signed in.
fn server() -> (FakeDocuments, Token, Token) {
    let api = FakeApi::new();
    api.add_user("ada@example.com", "correct horse", "Ada Lovelace", false);
    api.add_user("bob@example.com", "correct horse", "Bob Builder", false);
    let ada = api.login("ada@example.com", "correct horse").unwrap().0;
    let bob = api.login("bob@example.com", "correct horse").unwrap().0;
    (FakeDocuments::new(api), ada, bob)
}

#[test]
fn sharing_gives_the_other_account_the_role_it_was_given() {
    let (docs, ada, bob) = server();
    let (ta, tb) = (docs.transport(Some(ada)), docs.transport(Some(bob)));
    let (a, b) = (Client::new(&ta, "turaword"), Client::new(&tb, "turaword"));
    let d = block_on(a.create("Plan.docx", b"v1".to_vec())).unwrap();
    assert_eq!((d.role, d.version), (Role::Owner, 1));
    // A new document's link works for everyone in the organisation; this one is for named people.
    assert_eq!(d.sharing.scope, super::LinkScope::Org);
    block_on(a.set_link(&d.id, super::LinkScope::People, Role::Viewer, None)).unwrap();
    // Before sharing Bob can't see it: not found, not forbidden.
    assert_eq!(block_on(b.get(&d.id)), Err(DocError::NotFound));
    let people = block_on(a.share(&d.id, "BOB@example.com", Role::Viewer)).unwrap();
    assert_eq!(people.iter().map(|p| p.role).collect::<Vec<_>>(), vec![Role::Owner, Role::Viewer]);
    assert_eq!(block_on(b.list()).unwrap().shared.len(), 1);
    // A viewer reads but can't lock or share.
    assert_eq!(block_on(b.content(&d.id, None)).unwrap().bytes, b"v1");
    assert!(matches!(block_on(b.lock(&d.id)), Err(DocError::Forbidden(_))));
    assert!(matches!(block_on(b.share(&d.id, "ada@example.com", Role::Editor)), Err(DocError::Forbidden(_))));
    assert!(matches!(block_on(a.share(&d.id, "nobody@example.com", Role::Editor)), Err(DocError::NoAccount(_))));
    let people = block_on(a.unshare(&d.id, people[1].user_id)).unwrap();
    assert_eq!(people.len(), 1);
    assert_eq!(block_on(b.get(&d.id)), Err(DocError::NotFound));
}

#[test]
fn one_editor_at_a_time_and_a_lost_lock_cant_overwrite() {
    let (docs, ada, bob) = server();
    let (ta, tb) = (docs.transport(Some(ada)), docs.transport(Some(bob)));
    let (a, b) = (Client::new(&ta, "turaword"), Client::new(&tb, "turaword"));
    let d = block_on(a.create("Plan.docx", b"v1".to_vec())).unwrap();
    block_on(a.share(&d.id, "bob@example.com", Role::Editor)).unwrap();
    let lock = block_on(a.lock(&d.id)).unwrap();
    assert!(matches!(block_on(b.lock(&d.id)), Err(DocError::Locked(x)) if x.lock.as_ref().is_some_and(|l| l.name == "Ada Lovelace")));
    let saved = block_on(a.save(&d.id, b"v2".to_vec(), 1, &lock.token)).unwrap();
    assert_eq!(saved.version, 2);
    // The lock runs out, Bob takes it and saves; Ada's save from version 2 is refused.
    docs.advance(200);
    let bl = block_on(b.lock(&d.id)).unwrap();
    assert_eq!(block_on(a.renew(&d.id, &lock.token)), Err(DocError::NoLock));
    block_on(b.save(&d.id, b"bob".to_vec(), 2, &bl.token)).unwrap();
    assert!(matches!(block_on(a.save(&d.id, b"ada".to_vec(), 2, &lock.token)), Err(DocError::Locked(_))));
    block_on(b.release(&d.id, &bl.token)).unwrap();
    assert_eq!(block_on(a.save(&d.id, b"ada".to_vec(), 2, &lock.token)), Err(DocError::NoLock));
    let relock = block_on(a.lock(&d.id)).unwrap();
    assert!(matches!(block_on(a.save(&d.id, b"ada".to_vec(), 2, &relock.token)), Err(DocError::Conflict(x)) if x.version == 3));
    assert_eq!(docs.current_bytes(&d.id).as_deref(), Some(&b"bob"[..]));
}

#[test]
fn versions_are_listed_newest_first_and_restore_adds_one() {
    let (docs, ada, _) = server();
    let ta = docs.transport(Some(ada));
    let a = Client::new(&ta, "turaword");
    let d = block_on(a.create("Plan.docx", b"v1".to_vec())).unwrap();
    let lock = block_on(a.lock(&d.id)).unwrap();
    block_on(a.save(&d.id, b"v2".to_vec(), 1, &lock.token)).unwrap();
    let list = block_on(a.versions(&d.id)).unwrap();
    assert_eq!(list.iter().map(|v| v.version).collect::<Vec<_>>(), vec![2, 1]);
    let restored = block_on(a.restore(&d.id, 1, Some(&lock.token))).unwrap();
    assert_eq!(restored.version, 3);
    assert_eq!(block_on(a.content(&d.id, None)).unwrap().bytes, b"v1");
    assert_eq!(block_on(a.content(&d.id, Some(2))).unwrap().bytes, b"v2");
}

#[test]
fn no_network_and_no_session_are_their_own_errors() {
    let (docs, ada, _) = server();
    let t = docs.transport(None);
    assert_eq!(block_on(Client::new(&t, "turaword").list()), Err(DocError::NotSignedIn));
    docs.set_down(true);
    let t = docs.transport(Some(ada));
    assert!(block_on(Client::new(&t, "turaword").list()).is_err_and(|e| e.is_offline()));
}

/// The request a closing browser tab sends to let a lock go: DELETE on the lock with its token,
/// and the page's CSRF token and the session cookie added by the browser transport.
#[test]
fn the_release_sent_as_a_tab_closes_carries_the_lock_and_csrf_tokens() {
    let r = Client::release_request("a b/c", &Token::new("lock-tok"));
    assert_eq!((r.method, r.path.as_str()), (Method::Delete, "/v1/documents/a%20b%2Fc/lock"));
    let headers = super::browser_headers(&r, Some("csrf-tok"));
    let get = |n: &str| headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.as_str());
    assert_eq!(get("X-Lock-Token"), Some("lock-tok"));
    assert_eq!(get("X-CSRF-Token"), Some("csrf-tok"));
    // A request that changes nothing goes without the CSRF token; a page without one sends none.
    let list = Request::new(Method::Get, "/v1/documents".into());
    assert!(!super::browser_headers(&list, Some("csrf-tok")).iter().any(|(k, _)| k == "X-CSRF-Token"));
    assert!(!super::browser_headers(&r, Some(" ")).iter().any(|(k, _)| k == "X-CSRF-Token"));
    // The ordinary release sends the same request.
    let t = Recorder::new(vec![Response::json(200, &json!({}))]);
    block_on(Client::new(&t, "turaword").release("a b/c", &Token::new("lock-tok"))).unwrap();
    assert_eq!(t.seen()[0], r);
}

#[test]
fn links_people_paste_give_the_document_id() {
    use super::id_from_link;
    let id = "AbC-_0123456789abcdefgh";
    for t in [
        id.to_string(),
        format!("https://turaoffice.turacoz.com/d/{id}"),
        format!("  https://turaoffice.turacoz.com/d/{id}?x=1 "),
        format!("https://turaoffice.turacoz.com/app/turaword/?doc={id}"),
        format!("https://turaoffice.turacoz.com/app/turaword/?doc={id}&y=2"),
        format!("https://turaoffice.turacoz.com/d/{id}/download"),
    ] {
        assert_eq!(id_from_link(&t).as_deref(), Some(id), "{t}");
    }
    for bad in ["", "https://example.com/somewhere/else", "https://x/d/", "a b", "https://x/d/../etc"] {
        assert_eq!(id_from_link(bad), None, "{bad}");
    }
}

#[test]
fn the_link_settings_requests_and_answers() {
    use super::{LinkScope, Sharing};
    let doc = json!({"document": {"id": "abc", "app": "turaword", "name": "R.docx", "version": 1, "role": "owner",
        "sharing": {"scope": "org", "role": "editor", "expires_at": 99}}});
    let t = Recorder::new(vec![
        Response::json(200, &doc),
        Response::json(200, &doc),
        Response::json(
            200,
            &json!({"people": [{"user_id": 1, "name": "Ada", "email": "a@x", "role": "owner"},
            {"user_id": 2, "name": "Bob", "email": "b@x", "role": "editor", "via_link": true}], "anyone_links": true}),
        ),
        Response::json(200, &json!({"people": [{"user_id": 1, "name": "Ada", "email": "a@x", "role": "owner"}], "anyone_links": false})),
    ]);
    let c = Client::new(&t, "turaword");
    let d = block_on(c.set_link("abc", LinkScope::Org, Role::Editor, Some(99))).unwrap();
    assert_eq!(d.sharing, Sharing { scope: LinkScope::Org, role: Role::Editor, expires_at: Some(99) });
    block_on(c.join("abc")).unwrap();
    let a = block_on(c.access("abc")).unwrap();
    assert!(a.anyone_links && a.people[1].via_link && !a.people[0].via_link);
    assert_eq!(block_on(c.stop_sharing("abc")).unwrap().people.len(), 1);
    assert!(block_on(c.set_link("abc", LinkScope::Org, Role::Owner, None)).is_err(), "never sent");
    let seen = t.seen();
    assert_eq!((seen[0].method, seen[0].route()), (Method::Put, "/v1/documents/abc/link"));
    assert!(matches!(&seen[0].body, Body::Json(v) if v == &json!({"scope": "org", "role": "editor", "expires_at": 99})));
    assert_eq!((seen[1].method, seen[1].route()), (Method::Post, "/v1/documents/abc/join"));
    assert_eq!((seen[2].method, seen[2].route()), (Method::Get, "/v1/documents/abc/shares"));
    assert_eq!((seen[3].method, seen[3].route()), (Method::Delete, "/v1/documents/abc/shares"));
    assert_eq!(seen.len(), 4);
    // A server from before link sharing sends no `sharing`: only named people.
    let old: super::Document =
        serde_json::from_value(json!({"id": "a", "app": "turaword", "name": "A.docx", "version": 1, "role": "viewer"})).unwrap();
    assert_eq!(old.sharing.scope, LinkScope::People);
}

/// A file sent with its own type (a Canva import) keeps that type, once.
#[test]
fn bytes_with_their_own_type_keep_it() {
    let typed = Request::new(Method::Post, "/v1/canva/imports".into()).header("Content-Type", "application/pdf").body(Body::Bytes(b"%PDF".to_vec()));
    let types: Vec<String> =
        super::browser_headers(&typed, None).into_iter().filter(|(k, _)| k.eq_ignore_ascii_case("Content-Type")).map(|(_, v)| v).collect();
    assert_eq!(types, ["application/pdf"]);
    let plain = Request::new(Method::Post, "/v1/documents".into()).body(Body::Bytes(b"x".to_vec()));
    assert!(super::browser_headers(&plain, None).iter().any(|(k, v)| k == "Content-Type" && v == "application/octet-stream"));
}
