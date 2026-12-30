//! Shared documents (`docs/shared-documents.md`) over real HTTP: uploads and downloads, sharing
//! and the permission table, edit locks, saves and conflicts, versions, the browser versions'
//! cookie and form token, body limits and the website's pages. The core scenario runs against
//! memory always and against PostgreSQL when a test database is given (see `main.rs`).

use std::collections::HashMap;
use std::time::Duration;

use serde_json::{Value, json};
use turaoffice_server::{App, Blobs, MemoryStore, Running, Signup, Store, start_configured};

use super::roles_site::{Browser, agent, json_call, login, roomy, token_of};
use super::{ROOT, ROOT_PASSWORD, seed};

/// An answer: status, headers (lowercase names) and body.
pub(super) struct Res {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Res {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }
}

/// A request with `headers` and an optional body; a broken connection (the server refusing a body
/// before reading all of it) comes back as status 0.
pub(super) fn call(method: &str, url: &str, headers: &[(&str, &str)], body: Option<Vec<u8>>) -> Res {
    let a = agent();
    let result = match method {
        "GET" | "DELETE" => {
            let mut q = if method == "GET" { a.get(url) } else { a.delete(url) };
            for (k, v) in headers {
                q = q.header(*k, *v);
            }
            q.call()
        }
        _ => {
            let mut q = match method {
                "POST" => a.post(url),
                "PUT" => a.put(url),
                _ => a.patch(url),
            };
            for (k, v) in headers {
                q = q.header(*k, *v);
            }
            q.send(body.unwrap_or_default())
        }
    };
    let Ok(mut r) = result else {
        return Res { status: 0, headers: HashMap::new(), body: Vec::new() };
    };
    let headers = r.headers().iter().map(|(k, v)| (k.as_str().to_ascii_lowercase(), v.to_str().unwrap_or("").to_string())).collect();
    let body = r.body_mut().with_config().limit(64 * 1024 * 1024).read_to_vec().unwrap_or_default();
    Res { status: r.status().as_u16(), headers, body }
}

/// The calls of one account (a bearer token) against one server.
pub(super) struct Client {
    base: String,
    auth: String,
}

impl Client {
    fn new(base: &str, token: &str) -> Client {
        Client { base: base.to_string(), auth: format!("Bearer {token}") }
    }

    pub(super) fn req(&self, method: &str, path: &str, extra: &[(&str, &str)], body: Option<Vec<u8>>) -> Res {
        let mut h = vec![("Authorization", self.auth.as_str())];
        h.extend_from_slice(extra);
        call(method, &format!("{}{path}", self.base), &h, body)
    }

    pub(super) fn get(&self, path: &str) -> Res {
        self.req("GET", path, &[], None)
    }

    pub(super) fn json(&self, method: &str, path: &str, body: Value) -> Res {
        self.req(method, path, &[("Content-Type", "application/json")], Some(body.to_string().into_bytes()))
    }

    pub(super) fn upload(&self, app: &str, name: &str, bytes: &[u8]) -> Res {
        self.upload_with(app, name, bytes, "")
    }

    /// An upload with more of the query (`&link=people`).
    pub(super) fn upload_with(&self, app: &str, name: &str, bytes: &[u8], more: &str) -> Res {
        let encoded: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
        let path = format!("/v1/documents?app={app}&name={encoded}{more}");
        self.req("POST", &path, &[("Content-Type", "application/octet-stream")], Some(bytes.to_vec()))
    }

    pub(super) fn lock(&self, id: &str) -> Res {
        self.req("POST", &format!("/v1/documents/{id}/lock"), &[], None)
    }

    fn save(&self, id: &str, base: i32, token: &str, bytes: &[u8]) -> Res {
        let base = base.to_string();
        self.req("PUT", &format!("/v1/documents/{id}/content"), &[("If-Match", &base), ("X-Lock-Token", token)], Some(bytes.to_vec()))
    }
}

/// A new account with open sign-up, signed in: its client and id.
pub(super) fn account(base: &str, email: &str, name: &str) -> (Client, i64) {
    let a = agent();
    let (s, v) =
        json_call(&a, "POST", &format!("{base}/v1/register"), None, Some(json!({"email": email, "password": "long enough", "display_name": name})));
    assert_eq!(s, 201, "{v}");
    let (s, v) = login(&a, base, email, "long enough", None);
    assert_eq!(s, 200, "{v}");
    (Client::new(base, &token_of(&v)), v["user"]["id"].as_i64().unwrap())
}

pub(super) fn root(base: &str) -> Client {
    let (s, v) = login(&agent(), base, ROOT, ROOT_PASSWORD, None);
    assert_eq!(s, 200, "{v}");
    Client::new(base, &token_of(&v))
}

/// Bytes that look like a document and are larger than the 16 KiB limit of the other routes.
fn doc_bytes(seed: u8, len: usize) -> Vec<u8> {
    let mut v = b"PK\x03\x04".to_vec();
    v.extend((0..len.saturating_sub(4)).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)));
    v
}

/// A server on memory with document storage configured by `configure`.
pub(super) fn server_with(configure: impl FnOnce(App<MemoryStore>) -> App<MemoryStore> + Send + 'static) -> Running {
    start_configured(|| async { seed(MemoryStore::new()).await }, roomy(), Signup::Open, configure).unwrap()
}

/// A server on `store` (made in the server's runtime) with a short edit lock, for the scenario.
pub(super) fn scenario_server<S, F, Fut>(make: F) -> Running
where
    S: Store,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<S, String>>,
{
    start_configured(make, roomy(), Signup::Open, |app| app.with_lock_ttl(Duration::from_millis(1500))).unwrap()
}

/// The scenario every store must pass, on a server seeded with the superadmin, open sign-up and a
/// 1.5-second edit lock.
pub(super) fn shared_documents(base: &str) {
    let (ada, _) = account(base, "ada@example.com", "Ada");
    let (bob, bob_id) = account(base, "bob@example.com", "Bob");
    let (carol, _) = account(base, "carol@example.com", "Carol");
    let (dan, _) = account(base, "dan@example.com", "Dan");

    let (id, v1) = upload_and_download(&ada);
    sharing(&ada, &bob, &id);
    permission_table(&bob, bob_id, &carol, &dan, &id, &v1);

    // Rename (editors) keeps the extension.
    let r = carol.json("PATCH", &format!("/v1/documents/{id}"), json!({"name": "Q3 report"}));
    assert_eq!((r.status, r.json()["document"]["name"].as_str()), (200, Some("Q3 report.docx")));
    assert_eq!(carol.json("PATCH", &format!("/v1/documents/{id}"), json!({"name": "Q3 report.pptx"})).status, 400);
    assert_eq!(carol.json("PATCH", &format!("/v1/documents/{id}"), json!({"name": "a/b"})).status, 400);

    locks_and_saves(&ada, &carol, &id, &v1);
    versions_and_restore(&ada, &bob, &carol, &id, &v1);
    workbooks(&ada, &carol);

    // Changing a role is the same call; removing someone takes their access.
    let r = ada.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "bob@example.com", "role": "editor"}));
    assert_eq!(r.json()["people"][1]["role"], "editor");
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).json()["document"]["role"], "editor");
    let r = ada.req("DELETE", &format!("/v1/documents/{id}/shares/{bob_id}"), &[], None);
    assert_eq!((r.status, r.json()["people"].as_array().unwrap().len()), (200, 2));
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).status, 404);

    // Only the owner deletes; then it is gone for everyone.
    assert_eq!(ada.req("DELETE", &format!("/v1/documents/{id}"), &[], None).status, 204);
    assert_eq!(ada.get(&format!("/v1/documents/{id}")).status, 404);
    assert_eq!(carol.get(&format!("/v1/documents/{id}/content")).status, 404);
    assert!(carol.get("/v1/documents").json()["shared"].as_array().unwrap().is_empty());
}

/// Upload (version 1, owned by the uploader, the extension added, larger than the 16 KiB limit)
/// and download: (the id, the bytes).
fn upload_and_download(ada: &Client) -> (String, Vec<u8>) {
    let v1 = doc_bytes(1, 100_000);
    // Shared with named people only: the permission table below is theirs.
    let r = ada.upload_with("turaword", "Quarterly report", &v1, "&link=people");
    assert_eq!(r.status, 201, "{}", r.json());
    let doc = r.json()["document"].clone();
    let id = doc["id"].as_str().unwrap().to_string();
    assert_eq!(id.len(), 22);
    assert_eq!((doc["name"].as_str(), doc["version"].as_i64(), doc["size"].as_i64()), (Some("Quarterly report.docx"), Some(1), Some(100_000)));
    assert_eq!(
        (doc["role"].as_str(), doc["owner"]["email"].as_str(), doc["updated_by"]["name"].as_str()),
        (Some("owner"), Some("ada@example.com"), Some("Ada"))
    );
    assert!(doc["lock"].is_null());
    assert!(doc["link"].as_str().unwrap().ends_with(&format!("/d/{id}")), "{doc}");

    // Download: the bytes, with the headers the apps need.
    let r = ada.get(&format!("/v1/documents/{id}/content"));
    assert_eq!(r.status, 200);
    assert_eq!(r.body, v1);
    assert_eq!(r.header("x-document-version"), "1");
    assert_eq!(r.header("cache-control"), "no-store");
    assert!(r.header("content-disposition").starts_with("attachment; filename=\"Quarterly report.docx\""), "{}", r.header("content-disposition"));
    (id, v1)
}

/// TuraExcel workbooks (`.xlsx`) work like the other apps' documents: upload, the app filter,
/// sharing, the edit lock, a save, a conflict and the download's type.
fn workbooks(ada: &Client, carol: &Client) {
    let v1 = doc_bytes(7, 30_000);
    let r = ada.upload("turaexcel", "Budget", &v1);
    assert_eq!(r.status, 201, "{}", r.json());
    let doc = r.json()["document"].clone();
    assert_eq!((doc["app"].as_str(), doc["name"].as_str()), (Some("turaexcel"), Some("Budget.xlsx")));
    let id = doc["id"].as_str().unwrap().to_string();
    let only_excel = ada.get("/v1/documents?app=turaexcel").json();
    let names: Vec<&str> = only_excel["owned"].as_array().unwrap().iter().map(|d| d["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Budget.xlsx"], "{only_excel}");
    assert_eq!(ada.json("PATCH", &format!("/v1/documents/{id}"), json!({"name": "Budget.docx"})).status, 400);

    let r = ada.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "carol@example.com", "role": "editor"}));
    assert_eq!(r.status, 200, "{}", r.json());
    let r = carol.lock(&id);
    assert_eq!(r.status, 200, "{}", r.json());
    let token = r.json()["lock_token"].as_str().unwrap().to_string();
    assert_eq!(ada.lock(&id).status, 423);
    let v2 = doc_bytes(8, 30_000);
    let r = carol.save(&id, 1, &token, &v2);
    assert_eq!((r.status, r.json()["document"]["version"].as_i64()), (200, Some(2)), "{}", r.json());
    let r = carol.save(&id, 1, &token, b"stale");
    assert_eq!((r.status, r.json()["code"].as_str()), (409, Some("conflict")));
    assert_eq!(carol.req("DELETE", &format!("/v1/documents/{id}/lock"), &[("X-Lock-Token", &token)], None).status, 204);

    let r = ada.get(&format!("/v1/documents/{id}/content"));
    assert_eq!((r.status, r.body.as_slice()), (200, v2.as_slice()));
    assert_eq!(r.header("content-type"), "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet");
    assert_eq!(ada.get(&format!("/v1/documents/{id}/content?version=1")).body, v1);
    assert_eq!(ada.req("DELETE", &format!("/v1/documents/{id}"), &[], None).status, 204);
}

/// Sharing by email (Bob views, Carol edits; the owner comes first) and the lists.
fn sharing(ada: &Client, bob: &Client, id: &str) {
    let r = ada.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "BOB@example.com", "role": "viewer"}));
    assert_eq!(r.status, 200, "{}", r.json());
    let r = ada.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "carol@example.com", "role": "editor"}));
    let people = r.json()["people"].clone();
    let roles: Vec<(&str, &str)> = people.as_array().unwrap().iter().map(|p| (p["email"].as_str().unwrap(), p["role"].as_str().unwrap())).collect();
    assert_eq!(roles, vec![("ada@example.com", "owner"), ("bob@example.com", "viewer"), ("carol@example.com", "editor")]);
    assert_eq!(
        ada.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "nobody@example.com", "role": "viewer"})).json()["code"],
        "no_account"
    );
    assert_eq!(ada.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "bob@example.com", "role": "owner"})).status, 400);
    assert_eq!(ada.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "ada@example.com", "role": "editor"})).status, 400);

    // The lists.
    let list = bob.get("/v1/documents?app=turaword").json();
    assert_eq!((list["owned"].as_array().unwrap().len(), list["shared"][0]["role"].as_str()), (0, Some("viewer")), "{list}");
    assert_eq!(ada.get("/v1/documents").json()["owned"][0]["id"].as_str(), Some(id));
    assert!(ada.get("/v1/documents?app=turappt").json()["owned"].as_array().unwrap().is_empty());
    assert_eq!(ada.get("/v1/documents?app=excel").status, 400);
}

/// A viewer reads, nothing more; an editor doesn't share or delete; someone the document isn't
/// shared with finds nothing.
fn permission_table(bob: &Client, bob_id: i64, carol: &Client, dan: &Client, id: &str, v1: &[u8]) {
    // The permission table: a viewer reads, nothing more.
    assert_eq!(bob.get(&format!("/v1/documents/{id}/content")).body, v1);
    assert_eq!(bob.get(&format!("/v1/documents/{id}/versions")).status, 200);
    assert_eq!(bob.get(&format!("/v1/documents/{id}/shares")).status, 200);
    for r in [
        bob.lock(id),
        bob.save(id, 1, "x", b"nope"),
        bob.json("PATCH", &format!("/v1/documents/{id}"), json!({"name": "Mine.docx"})),
        bob.req("POST", &format!("/v1/documents/{id}/versions/1/restore"), &[], None),
        bob.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "dan@example.com", "role": "viewer"})),
        bob.req("DELETE", &format!("/v1/documents/{id}"), &[], None),
        carol.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "dan@example.com", "role": "viewer"})),
        carol.req("DELETE", &format!("/v1/documents/{id}/shares/{bob_id}"), &[], None),
        carol.req("DELETE", &format!("/v1/documents/{id}"), &[], None),
    ] {
        assert_eq!(r.status, 403, "{}", r.json());
    }
    // Someone it isn't shared with finds nothing, whatever they try.
    for r in [
        dan.get(&format!("/v1/documents/{id}")),
        dan.get(&format!("/v1/documents/{id}/content")),
        dan.get(&format!("/v1/documents/{id}/versions")),
        dan.lock(id),
        dan.req("DELETE", &format!("/v1/documents/{id}"), &[], None),
        dan.get("/v1/documents/AAAAAAAAAAAAAAAAAAAAAA"),
        dan.get("/v1/documents/..%2F..%2Fetc"),
    ] {
        assert_eq!(r.status, 404, "{}", r.json());
    }
}

/// The edit lock and saves: contention, renewal, expiry, conflicts.
fn locks_and_saves(ada: &Client, carol: &Client, id: &str, v1: &[u8]) {
    let r = ada.lock(id);
    assert_eq!(r.status, 200, "{}", r.json());
    let token = r.json()["lock_token"].as_str().unwrap().to_string();
    assert!(r.json()["expires_in"].as_u64().is_some());
    assert_eq!(r.json()["document"]["lock"]["mine"], true);
    // Asking again keeps the same token.
    assert_eq!(ada.lock(id).json()["lock_token"].as_str(), Some(token.as_str()));
    // Someone else is refused while it lasts, and told who holds it.
    let r = carol.lock(id);
    assert_eq!((r.status, r.json()["code"].as_str()), (423, Some("locked")));
    assert_eq!((r.json()["document"]["lock"]["name"].as_str(), r.json()["document"]["lock"]["mine"].as_bool()), (Some("Ada"), Some(false)));
    assert_eq!(carol.get(&format!("/v1/documents/{id}")).json()["document"]["lock"]["email"], "ada@example.com");
    let r = carol.save(id, 1, "made-up", b"carol's");
    assert_eq!((r.status, r.json()["code"].as_str()), (423, Some("locked")));

    // Saves: If-Match is the version the save started from; the lock token is needed.
    let v2 = doc_bytes(2, 50_000);
    let r = ada.save(id, 1, &token, &v2);
    assert_eq!(r.status, 200, "{}", r.json());
    assert_eq!((r.json()["document"]["version"].as_i64(), r.json()["document"]["size"].as_i64()), (Some(2), Some(50_000)));
    let r = ada.save(id, 1, &token, b"stale");
    assert_eq!((r.status, r.json()["code"].as_str(), r.json()["document"]["version"].as_i64()), (409, Some("conflict"), Some(2)));
    let r = ada.save(id, 2, "", b"no token");
    assert_eq!((r.status, r.json()["code"].as_str()), (423, Some("no_lock")));
    let r = ada.req("PUT", &format!("/v1/documents/{id}/content"), &[("X-Lock-Token", &token)], Some(b"no if-match".to_vec()));
    assert_eq!(r.status, 400);
    assert_eq!(ada.save(id, 2, &token, b"").status, 400);
    assert_eq!(ada.get(&format!("/v1/documents/{id}/content")).body, v2);
    assert_eq!(ada.get(&format!("/v1/documents/{id}/content?version=1")).body, v1);

    // Two saves from the same version at once: exactly one wins.
    let token_ref = &token;
    let results: Vec<u16> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..4u8).map(|n| s.spawn(move || ada.save(id, 2, token_ref, &doc_bytes(10 + n, 20_000)).status)).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(results.iter().filter(|s| **s == 200).count(), 1, "{results:?}");
    assert!(results.iter().all(|s| *s == 200 || *s == 409), "{results:?}");

    // Renewal keeps it; once it expires it counts as free and someone else may take it.
    assert_eq!(ada.req("POST", &format!("/v1/documents/{id}/lock/renew"), &[("X-Lock-Token", &token)], None).status, 200);
    std::thread::sleep(Duration::from_millis(1700));
    assert!(carol.get(&format!("/v1/documents/{id}")).json()["document"]["lock"].is_null());
    let r = carol.lock(id);
    assert_eq!(r.status, 200, "{}", r.json());
    let carol_token = r.json()["lock_token"].as_str().unwrap().to_string();
    assert_ne!(carol_token, token);
    let r = ada.req("POST", &format!("/v1/documents/{id}/lock/renew"), &[("X-Lock-Token", &token)], None);
    assert_eq!((r.status, r.json()["code"].as_str()), (423, Some("no_lock")));
    assert_eq!(ada.save(id, 3, &token, b"late").json()["code"], "locked");
    // Releasing: only with the token; again is fine.
    assert_eq!(ada.req("DELETE", &format!("/v1/documents/{id}/lock"), &[("X-Lock-Token", &token)], None).status, 204);
    assert!(!ada.get(&format!("/v1/documents/{id}")).json()["document"]["lock"].is_null());
    for _ in 0..2 {
        assert_eq!(carol.req("DELETE", &format!("/v1/documents/{id}/lock"), &[("X-Lock-Token", &carol_token)], None).status, 204);
    }
    assert!(ada.get(&format!("/v1/documents/{id}")).json()["document"]["lock"].is_null());
}

/// The versions list and restoring (the document is at version 3 here).
fn versions_and_restore(ada: &Client, bob: &Client, carol: &Client, id: &str, v1: &[u8]) {
    let list = bob.get(&format!("/v1/documents/{id}/versions")).json();
    let numbers: Vec<i64> = list["versions"].as_array().unwrap().iter().map(|v| v["version"].as_i64().unwrap()).collect();
    assert_eq!(numbers, vec![3, 2, 1], "{list}");
    assert_eq!(list["versions"][2]["author"]["email"], "ada@example.com");
    assert_eq!(list["versions"][2]["size"], 100_000);
    assert_eq!(list["versions"][2]["sha256"].as_str().unwrap().len(), 64);

    // Restoring version 1 makes version 4 with its bytes.
    let r = carol.req("POST", &format!("/v1/documents/{id}/versions/1/restore"), &[], None);
    assert_eq!((r.status, r.json()["document"]["version"].as_i64()), (200, Some(4)), "{}", r.json());
    assert_eq!(r.json()["document"]["updated_by"]["name"], "Carol");
    let r = bob.get(&format!("/v1/documents/{id}/content"));
    assert_eq!((r.body.as_slice(), r.header("x-document-version")), (v1, "4"));
    assert_eq!(carol.req("POST", &format!("/v1/documents/{id}/versions/99/restore"), &[], None).status, 404);
    assert_eq!(bob.get(&format!("/v1/documents/{id}/content?version=99")).status, 404);
    assert_eq!(bob.get(&format!("/v1/documents/{id}/content?version=x")).status, 400);
    // Not while someone else holds the lock.
    let token = ada.lock(id).json()["lock_token"].as_str().unwrap().to_string();
    let r = carol.req("POST", &format!("/v1/documents/{id}/versions/2/restore"), &[], None);
    assert_eq!((r.status, r.json()["code"].as_str()), (423, Some("locked")));
    // The holder may (the token is optional).
    assert_eq!(ada.req("POST", &format!("/v1/documents/{id}/versions/2/restore"), &[], None).json()["document"]["version"], 5);
    assert_eq!(ada.req("DELETE", &format!("/v1/documents/{id}/lock"), &[("X-Lock-Token", &token)], None).status, 204);
}

#[test]
fn shared_documents_in_memory() {
    let server = scenario_server(|| async { seed(MemoryStore::new()).await });
    shared_documents(&server.url());
}

#[test]
fn shared_documents_on_disk() {
    let dir = std::env::temp_dir().join(format!("turaoffice-documents-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let blobs = Blobs::Disk(dir.clone());
    let server = start_configured(
        || async { seed(MemoryStore::new()).await },
        roomy(),
        Signup::Open,
        move |app| app.with_blobs(blobs).with_lock_ttl(Duration::from_millis(1500)),
    )
    .unwrap();
    shared_documents(&server.url());
    // The deleted document's folder went with it.
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn accounts_without_access_find_nothing() {
    let server = server_with(|app| app);
    let base = server.url();
    let root = root(&base);
    let (ada, _) = account(&base, "ada@example.com", "Ada");
    let (bob, bob_id) = account(&base, "bob@example.com", "Bob");
    let id = ada.upload_with("turappt", "Deck", b"PK deck", "&link=people").json()["document"]["id"].as_str().unwrap().to_string();
    assert_eq!(ada.get(&format!("/v1/documents/{id}")).json()["document"]["name"], "Deck.pptx");
    ada.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "bob@example.com", "role": "editor"}));
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).status, 200);

    // Without TuraPPT, Bob can't open its documents, nor be given them, nor upload one.
    assert_eq!(root.json("POST", &format!("/v1/admin/users/{bob_id}/apps"), json!({"apps": ["turaword"]})).status, 200);
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).status, 404);
    assert!(bob.get("/v1/documents").json()["shared"].as_array().unwrap().is_empty());
    let r = bob.upload("turappt", "Mine", b"PK");
    assert_eq!((r.status, r.json()["code"].as_str()), (403, Some("no_app_access")));
    let r = bob.upload("turaexcel", "Sheet", b"PK");
    assert_eq!((r.status, r.json()["code"].as_str()), (403, Some("no_app_access")));
    assert_eq!(bob.upload("turacalc", "Sheet", b"PK").status, 400);
    let r = ada.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "bob@example.com", "role": "viewer"}));
    assert_eq!((r.status, r.json()["code"].as_str()), (409, Some("no_app_access")));

    // A disabled account is signed out and can't come back.
    assert_eq!(root.json("POST", &format!("/v1/admin/users/{bob_id}/apps"), json!({"apps": ["turaword", "turappt"]})).status, 200);
    assert_eq!(root.req("POST", &format!("/v1/admin/users/{bob_id}/disable"), &[], None).status, 200);
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).status, 401);
    assert_eq!(login(&agent(), &base, "bob@example.com", "long enough", None).0, 403);
    // And can't be added to a document.
    let r = ada.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "bob@example.com", "role": "viewer"}));
    assert_eq!(r.json()["code"], "no_account");
    // No bearer token, a made-up one: not signed in.
    assert_eq!(call("GET", &format!("{base}/v1/documents"), &[], None).status, 401);
    assert_eq!(call("GET", &format!("{base}/v1/documents"), &[("Authorization", "Bearer nope")], None).status, 401);
    // Superadmins get no special access to other people's documents.
    assert_eq!(root.get(&format!("/v1/documents/{id}")).status, 404);
}

#[test]
fn bodies_are_limited_on_the_content_routes_only() {
    let server = server_with(|app| app.with_max_document(40 * 1024));
    let base = server.url();
    let (ada, _) = account(&base, "ada@example.com", "Ada");
    let r = ada.upload("turaword", "Exactly", &doc_bytes(3, 40 * 1024));
    assert_eq!(r.status, 201, "{}", r.json());
    let id = r.json()["document"]["id"].as_str().unwrap().to_string();
    let r = ada.upload("turaword", "Too big", &doc_bytes(3, 40 * 1024 + 1));
    assert!(matches!(r.status, 413 | 0), "{}", r.status);
    let token = ada.lock(&id).json()["lock_token"].as_str().unwrap().to_string();
    let r = ada.save(&id, 1, &token, &doc_bytes(4, 40 * 1024 + 10));
    assert!(matches!(r.status, 413 | 0), "{}", r.status);
    assert_eq!(ada.get(&format!("/v1/documents/{id}")).json()["document"]["version"], 1);
    // Every other route keeps the 16 KiB limit.
    let r = ada.json("PATCH", &format!("/v1/documents/{id}"), json!({"name": "x".repeat(20_000)}));
    assert_eq!(r.status, 413);
    let r = ada.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "x".repeat(20_000), "role": "viewer"}));
    assert_eq!(r.status, 413);
    // Nothing of the refused uploads is left listed.
    assert_eq!(ada.get("/v1/documents").json()["owned"].as_array().unwrap().len(), 1);
}

#[test]
fn the_browser_versions_use_the_cookie_and_the_form_token() {
    let server = server_with(|app| app);
    let base = server.url();
    let mut browser = Browser::new(&base);
    let form = [("display_name", "Ada"), ("email", "ada@example.com"), ("password", "long enough")];
    assert_eq!(browser.post("/signup", &form, None).0, 303);
    let cookie = browser.cookie.clone().unwrap();
    let csrf = Browser::csrf(&browser.get("/account").2);
    assert!(!csrf.is_empty());

    let url = format!("{base}/v1/documents?app=turaword&name=Web");
    // Reading needs only the cookie; changing needs the token too, from this site.
    assert_eq!(call("GET", &format!("{base}/v1/documents"), &[("Cookie", &cookie)], None).status, 200);
    assert_eq!(call("POST", &url, &[("Cookie", &cookie)], Some(b"PK".to_vec())).status, 403);
    assert_eq!(call("POST", &url, &[("Cookie", &cookie), ("X-CSRF-Token", "wrong")], Some(b"PK".to_vec())).status, 403);
    let cross = [("Cookie", cookie.as_str()), ("X-CSRF-Token", csrf.as_str()), ("Origin", "https://evil.example")];
    assert_eq!(call("POST", &url, &cross, Some(b"PK".to_vec())).status, 403);
    let ok = [("Cookie", cookie.as_str()), ("X-CSRF-Token", csrf.as_str())];
    let r = call("POST", &url, &ok, Some(b"PK web".to_vec()));
    assert_eq!(r.status, 201, "{}", r.json());
    let id = r.json()["document"]["id"].as_str().unwrap().to_string();
    let lock = format!("{base}/v1/documents/{id}/lock");
    assert_eq!(call("POST", &lock, &[("Cookie", &cookie)], None).status, 403);
    let r = call("POST", &lock, &ok, None);
    assert_eq!(r.status, 200);
    let token = r.json()["lock_token"].as_str().unwrap().to_string();
    let put = format!("{base}/v1/documents/{id}/content");
    let r = call("PUT", &put, &[("Cookie", &cookie), ("If-Match", "1"), ("X-Lock-Token", &token)], Some(b"PK v2".to_vec()));
    assert_eq!(r.status, 403);
    let r = call("PUT", &put, &[ok[0], ok[1], ("If-Match", "1"), ("X-Lock-Token", &token)], Some(b"PK v2".to_vec()));
    assert_eq!(r.status, 200, "{}", r.json());
    assert_eq!(call("GET", &put, &[("Cookie", &cookie)], None).body, b"PK v2");
    assert_eq!(call("DELETE", &format!("{base}/v1/documents/{id}"), &[("Cookie", &cookie)], None).status, 403);
    // After signing out the cookie is nothing.
    assert_eq!(browser.post("/signout", &[("csrf", &csrf)], None).0, 303);
    assert_eq!(call("GET", &format!("{base}/v1/documents"), &[("Cookie", &cookie)], None).status, 401);
}

#[test]
fn links_and_the_documents_pages() {
    let server = server_with(|app| app);
    let base = server.url();
    let (ada_api, _) = account(&base, "ada@example.com", "Ada");
    let (_, bob_id) = account(&base, "bob@example.com", "Bob");
    account(&base, "dan@example.com", "Dan");
    let id = ada_api.upload_with("turaword", "Plan <b>", b"PK plan", "&link=people").json()["document"]["id"].as_str().unwrap().to_string();
    let link = format!("/d/{id}");

    // Signed out: to the sign-in page, which comes back to the link.
    let mut ada = Browser::new(&base);
    assert_eq!(ada.get(&link).1, format!("/signin?next=/d/{id}"));
    assert_eq!(ada.get("/documents").1, "/signin?next=/documents");
    assert_eq!(ada.get("/d/short").0, 404);
    let (s, loc, _) = ada.post("/signin", &[("email", "ada@example.com"), ("password", "long enough"), ("next", &link)], None);
    assert_eq!((s, loc.as_str()), (303, link.as_str()));
    // Signed in with access: into the app with the document.
    assert_eq!(ada.get(&link).1, format!("/app/turaword/?doc={id}"));

    // The list and the page, escaped; the owner shares from the page.
    let (s, _, page) = ada.get("/documents");
    assert_eq!(s, 200);
    assert!(page.contains("Plan &lt;b&gt;.docx") && !page.contains("Plan <b>"), "{page}");
    assert!(page.contains(&format!("/app/turaword/?doc={id}")) && page.contains(&format!("/v1/documents/{id}/content")));
    let (_, _, page) = ada.get(&format!("/documents/{id}"));
    let csrf = Browser::csrf(&page);
    assert!(page.contains("id=\"people\"") && page.contains(&format!("action=\"/documents/{id}/share\"")));
    let (s, loc, _) = ada.post(&format!("/documents/{id}/share"), &[("csrf", &csrf), ("email", "bob@example.com"), ("role", "viewer")], None);
    assert_eq!((s, loc), (303, format!("/documents/{id}?done=shared#people")));
    let (s, _, page) = ada.post(&format!("/documents/{id}/share"), &[("csrf", &csrf), ("email", "nobody@example.com"), ("role", "viewer")], None);
    assert!(s == 404 && page.contains("There is no TuraOffice account with that email."), "{s}");
    assert_eq!(ada.post(&format!("/documents/{id}/share"), &[("csrf", "wrong"), ("email", "dan@example.com"), ("role", "viewer")], None).0, 403);
    let (s, loc, _) = ada.post(&format!("/documents/{id}/rename"), &[("csrf", &csrf), ("name", "Plan 2")], None);
    assert_eq!((s, loc), (303, format!("/documents/{id}?done=renamed")));
    assert_eq!(ada_api.get(&format!("/v1/documents/{id}")).json()["document"]["name"], "Plan 2.docx");

    // Bob, a viewer: the page without the owner's and editors' forms.
    let mut bob = Browser::new(&base);
    bob.post("/signin", &[("email", "bob@example.com"), ("password", "long enough"), ("next", "/")], None);
    let (s, _, page) = bob.get(&format!("/documents/{id}"));
    assert_eq!(s, 200);
    assert!(!page.contains("/share\"") && !page.contains("/rename\"") && !page.contains("/delete\"") && !page.contains("/restore\""), "{page}");
    let (_, _, list) = bob.get("/documents");
    assert!(list.contains("Plan 2.docx") && list.contains("Ada"));
    let bob_csrf = Browser::csrf(&page);
    assert_eq!(bob.post(&format!("/documents/{id}/delete"), &[("csrf", &bob_csrf), ("confirm", "yes")], None).0, 403);
    assert_eq!(bob.get(&link).1, format!("/app/turaword/?doc={id}"));

    // Dan has no access: the link and the page are "not found", like an unknown id.
    let mut dan = Browser::new(&base);
    dan.post("/signin", &[("email", "dan@example.com"), ("password", "long enough"), ("next", "/")], None);
    assert_eq!(dan.get(&link).0, 404);
    assert_eq!(dan.get(&format!("/documents/{id}")).0, 404);
    assert_eq!(dan.get("/d/AAAAAAAAAAAAAAAAAAAAAA").0, 404);

    // Removing Bob, then deleting with the confirm step.
    let (s, _, _) = ada.post(&format!("/documents/{id}/people/{bob_id}/remove"), &[("csrf", &csrf)], None);
    assert_eq!(s, 303);
    assert_eq!(bob.get(&link).0, 404);
    let (_, _, confirm) = ada.get(&format!("/documents/{id}/delete"));
    assert!(confirm.contains("name=\"confirm\""));
    assert_eq!(ada.post(&format!("/documents/{id}/delete"), &[("csrf", &csrf)], None).0, 400);
    let (s, loc, _) = ada.post(&format!("/documents/{id}/delete"), &[("csrf", &csrf), ("confirm", "yes")], None);
    assert_eq!((s, loc.as_str()), (303, "/documents?done=deleted"));
    assert_eq!(ada.get(&link).0, 404);
    // The start page links to the documents.
    assert!(ada.get("/").2.contains("href=\"/documents\""));
}

#[test]
fn a_workbook_link_opens_turaexcel() {
    let server = server_with(|app| app);
    let base = server.url();
    let (ada_api, _) = account(&base, "ada@example.com", "Ada");
    let mut ada = Browser::new(&base);
    ada.post("/signin", &[("email", "ada@example.com"), ("password", "long enough"), ("next", "/")], None);
    // A TuraExcel workbook's link opens the browser version of TuraExcel.
    let sheet = ada_api.upload("turaexcel", "Budget", b"PK sheet").json()["document"]["id"].as_str().unwrap().to_string();
    assert_eq!(ada.get(&format!("/d/{sheet}")).1, format!("/app/turaexcel/?doc={sheet}"));
    let (_, _, list) = ada.get("/documents");
    assert!(list.contains("Budget.xlsx") && list.contains("TuraExcel") && list.contains(&format!("/app/turaexcel/?doc={sheet}")), "{list}");
}
