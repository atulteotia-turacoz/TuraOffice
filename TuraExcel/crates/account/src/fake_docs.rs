//! The documents API in memory, for tests in this crate, the engine and the window (feature
//! `test-support`). It follows `docs/shared-documents.md`: owners, editors and viewers, one edit
//! lock per document that lasts [`LOCK_SECS`], `If-Match` on save, a version per save, and 404 for
//! a document the caller may not see. A document's link works for everyone with the app by default
//! (as on the server, "Everyone in my organisation with the link", as editors); the owner may
//! narrow it to named people, give viewing only, or end it on a date. "Anyone with the link" is
//! refused, as on a server whose organisation hasn't allowed it. Its clock only moves when a test
//! moves it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use crate::docs::{DocRole, LOCK_SECS, LinkScope, Method, Pending, Request, Response, Transport};
use crate::{APP, Error};

struct Account {
    id: i64,
    name: String,
    email: String,
    /// May use TuraExcel.
    app: bool,
}

struct Version {
    bytes: Vec<u8>,
    author: i64,
    at: i64,
}

struct Doc {
    id: String,
    name: String,
    owner: i64,
    created_at: i64,
    versions: Vec<Version>,
    /// (account, editor or viewer)
    shares: Vec<(i64, DocRole)>,
    /// (holder, token, expires at)
    lock: Option<(i64, String, i64)>,
    /// What the link gives: (scope, role, end).
    link: (LinkScope, DocRole, Option<i64>),
    /// Accounts that came through the link (not named in `shares`).
    joined: Vec<i64>,
}

/// What a new upload's link gives unless the request says otherwise.
const NEW_LINK: (LinkScope, DocRole, Option<i64>) = (LinkScope::Org, DocRole::Editor, None);

#[derive(Default)]
struct State {
    accounts: Vec<Account>,
    docs: Vec<Doc>,
    now: i64,
    next: u64,
    /// (account, method and path) of every request, oldest first.
    log: Vec<(i64, Request)>,
}

/// A shared in-memory documents server: every client of it sees the same documents.
#[derive(Clone, Default)]
pub struct FakeDocsServer {
    state: Arc<Mutex<State>>,
    down: Arc<AtomicBool>,
}

/// One account's connection to a [`FakeDocsServer`].
#[derive(Clone)]
pub struct FakeDocs {
    server: FakeDocsServer,
    account: i64,
}

impl FakeDocsServer {
    pub fn new() -> FakeDocsServer {
        let server = FakeDocsServer::default();
        server.lock().now = 1_800_000_000;
        server
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds an account that may use TuraExcel; its id.
    pub fn add_account(&self, name: &str, email: &str) -> i64 {
        self.add(name, email, true)
    }

    /// Adds an account that may not use TuraExcel; its id.
    pub fn add_account_without_app(&self, name: &str, email: &str) -> i64 {
        self.add(name, email, false)
    }

    fn add(&self, name: &str, email: &str, app: bool) -> i64 {
        let mut s = self.lock();
        let id = i64::try_from(s.accounts.len()).unwrap_or(i64::MAX - 1) + 1;
        s.accounts.push(Account { id, name: name.into(), email: email.to_ascii_lowercase(), app });
        id
    }

    /// The connection of the account with `email`.
    pub fn client(&self, email: &str) -> FakeDocs {
        let account = self.lock().accounts.iter().find(|a| a.email.eq_ignore_ascii_case(email)).map_or(0, |a| a.id);
        FakeDocs { server: self.clone(), account }
    }

    /// While down, every request fails as if the server couldn't be reached.
    pub fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    /// Moves the server's clock on by `secs`.
    pub fn advance(&self, secs: i64) {
        self.lock().now += secs;
    }

    /// The server's clock, in seconds since 1970.
    pub fn now(&self) -> i64 {
        self.lock().now
    }

    /// How many versions document `id` has (0 when there is none).
    pub fn versions(&self, id: &str) -> usize {
        self.lock().docs.iter().find(|d| d.id == id).map_or(0, |d| d.versions.len())
    }

    /// The bytes of version `n` (from 1) of document `id`.
    pub fn bytes(&self, id: &str, n: usize) -> Option<Vec<u8>> {
        self.lock().docs.iter().find(|d| d.id == id).and_then(|d| d.versions.get(n.checked_sub(1)?)).map(|v| v.bytes.clone())
    }

    /// The email of whoever holds document `id`'s lock now (an expired lock is free).
    pub fn lock_holder(&self, id: &str) -> Option<String> {
        let s = self.lock();
        let d = s.docs.iter().find(|d| d.id == id)?;
        let (holder, _, expires) = d.lock.as_ref()?;
        (s.now < *expires).then(|| s.accounts.iter().find(|a| a.id == *holder).map(|a| a.email.clone())).flatten()
    }

    /// The ids of every document, oldest first.
    pub fn ids(&self) -> Vec<String> {
        self.lock().docs.iter().map(|d| d.id.clone()).collect()
    }

    /// The people document `id` is shared with: (email, role), the owner not included.
    pub fn shares(&self, id: &str) -> Vec<(String, DocRole)> {
        let s = self.lock();
        let Some(d) = s.docs.iter().find(|d| d.id == id) else { return Vec::new() };
        d.shares.iter().filter_map(|(a, r)| Some((s.accounts.iter().find(|x| x.id == *a)?.email.clone(), *r))).collect()
    }

    /// Sets what document `id`'s link gives, as its owner would (no end).
    pub fn set_link(&self, id: &str, scope: LinkScope, role: DocRole) {
        let mut s = self.lock();
        if let Some(d) = s.docs.iter_mut().find(|d| d.id == id) {
            d.link = (scope, role, None);
            if scope == LinkScope::People {
                d.joined.clear();
            }
        }
    }

    /// Stores a document directly, as `owner_email` saving it elsewhere would; its id. Its link
    /// works only for the people it is shared with by name.
    pub fn put(&self, owner_email: &str, name: &str, bytes: Vec<u8>) -> String {
        let client = self.client(owner_email);
        let mut s = self.lock();
        let id = next_id(&mut s);
        let at = s.now;
        s.docs.push(Doc {
            id: id.clone(),
            name: name.into(),
            owner: client.account,
            created_at: at,
            versions: vec![Version { bytes, author: client.account, at }],
            shares: Vec::new(),
            lock: None,
            link: (LinkScope::People, DocRole::Viewer, None),
            joined: Vec::new(),
        });
        id
    }

    /// Shares document `id` with `email` as `role`, as its owner would.
    pub fn share(&self, id: &str, email: &str, role: DocRole) {
        let who = self.client(email).account;
        let mut s = self.lock();
        if let Some(d) = s.docs.iter_mut().find(|d| d.id == id) {
            d.shares.retain(|(a, _)| *a != who);
            d.shares.push((who, role));
        }
    }

    /// Adds a version of document `id` as `email` saving it elsewhere would (ignoring the lock).
    pub fn save_elsewhere(&self, id: &str, email: &str, bytes: Vec<u8>) {
        let who = self.client(email).account;
        let mut s = self.lock();
        let at = s.now;
        if let Some(d) = s.docs.iter_mut().find(|d| d.id == id) {
            d.versions.push(Version { bytes, author: who, at });
        }
    }

    /// Gives document `id`'s lock to `email`, as that account opening it elsewhere would.
    pub fn take_lock(&self, id: &str, email: &str) {
        let who = self.client(email).account;
        let mut s = self.lock();
        let until = s.now + LOCK_SECS;
        let token = format!("lock-{}", next_id(&mut s));
        if let Some(d) = s.docs.iter_mut().find(|d| d.id == id) {
            d.lock = Some((who, token, until));
        }
    }

    /// Every request so far: (the account's email, method, path).
    pub fn requests(&self) -> Vec<(String, Method, String)> {
        let s = self.lock();
        s.log
            .iter()
            .map(|(a, r)| (s.accounts.iter().find(|x| x.id == *a).map(|x| x.email.clone()).unwrap_or_default(), r.method, r.path.clone()))
            .collect()
    }

    /// The last request's header `name`, if it had one.
    pub fn last_header(&self, name: &str) -> Option<String> {
        self.lock().log.last().and_then(|(_, r)| r.header_value(name).map(str::to_string))
    }
}

fn next_id(s: &mut State) -> String {
    s.next += 1;
    // 22 URL-safe characters, as the server's.
    format!("doc{:019}", s.next)
}

fn error(status: u16, message: &str, code: Option<&str>) -> Response {
    let mut v = json!({"error": message});
    if let Some(c) = code {
        v["code"] = json!(c);
    }
    Response::json(status, &v)
}

fn with_document(status: u16, message: &str, code: &str, document: Value) -> Response {
    Response::json(status, &json!({"error": message, "code": code, "document": document}))
}

impl State {
    fn account(&self, id: i64) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    fn person(&self, id: i64) -> Value {
        self.account(id).map_or(json!({"name": "", "email": ""}), |a| json!({"name": a.name, "email": a.email}))
    }

    fn role(&self, d: &Doc, who: i64) -> Option<DocRole> {
        if d.owner == who {
            return Some(DocRole::Owner);
        }
        let named = d.shares.iter().find(|(a, _)| *a == who).map(|(_, r)| *r);
        named.or_else(|| (self.link_open(d) && self.account(who).is_some_and(|a| a.app)).then_some(d.link.1))
    }

    /// The link opens the document for people with the app (not only named people, not ended).
    fn link_open(&self, d: &Doc) -> bool {
        d.link.0 != LinkScope::People && d.link.2.is_none_or(|end| self.now < end)
    }

    /// In the account's lists: owned, shared by name, or come through a link that still works.
    fn listed(&self, d: &Doc, who: i64) -> bool {
        d.owner == who || d.shares.iter().any(|(a, _)| *a == who) || (d.joined.contains(&who) && self.link_open(d))
    }

    fn live_lock<'a>(&self, d: &'a Doc) -> Option<&'a (i64, String, i64)> {
        d.lock.as_ref().filter(|(_, _, until)| self.now < *until)
    }

    fn document(&self, d: &Doc, who: i64) -> Value {
        let last = d.versions.last();
        let lock = self.live_lock(d).map(|(holder, _, until)| {
            let p = self.person(*holder);
            json!({"name": p["name"], "email": p["email"], "expires_at": until, "mine": *holder == who})
        });
        json!({
            "id": d.id, "app": APP, "name": d.name, "version": d.versions.len(),
            "size": last.map_or(0, |v| v.bytes.len()), "owner": self.person(d.owner),
            "role": self.role(d, who).map_or("viewer", DocRole::name),
            "created_at": d.created_at, "updated_at": last.map_or(d.created_at, |v| v.at),
            "updated_by": last.map(|v| self.person(v.author)), "lock": lock,
            "link": format!("https://turaoffice.example/d/{}", d.id),
            "sharing": {"scope": d.link.0.name(), "role": d.link.1.name(), "expires_at": d.link.2},
        })
    }

    fn people(&self, d: &Doc) -> Value {
        let mut people = vec![{
            let p = self.person(d.owner);
            json!({"user_id": d.owner, "name": p["name"], "email": p["email"], "role": "owner"})
        }];
        for (a, r) in &d.shares {
            let p = self.person(*a);
            people.push(json!({"user_id": a, "name": p["name"], "email": p["email"], "role": r.name(), "via_link": false}));
        }
        if self.link_open(d) {
            for a in d.joined.iter().filter(|a| !d.shares.iter().any(|(s, _)| s == *a)) {
                let p = self.person(*a);
                people.push(json!({"user_id": a, "name": p["name"], "email": p["email"], "role": d.link.1.name(), "via_link": true}));
            }
        }
        json!({"people": people, "anyone_links": false})
    }
}

/// The query parameter `key` of `query` (no unescaping beyond `%20` and UTF-8 `%XX`).
fn param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| unescape(v)))
}

fn unescape(s: &str) -> String {
    let mut bytes = Vec::new();
    let raw = s.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%'
            && let Some(hex) = s.get(i + 1..i + 3)
            && let Ok(b) = u8::from_str_radix(hex, 16)
        {
            bytes.push(b);
            i += 3;
        } else {
            bytes.push(raw[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

impl FakeDocs {
    fn answer(&self, r: &Request) -> Response {
        let mut s = self.server.lock();
        s.log.push((self.account, r.clone()));
        let who = self.account;
        if s.account(who).is_none() {
            return error(401, "Sign in.", None);
        }
        let (path, query) = r.path.split_once('?').unwrap_or((r.path.as_str(), ""));
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let body: Value = r.body.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or(Value::Null);
        match (r.method, parts.as_slice()) {
            (Method::Post, ["v1", "documents"]) => {
                if param(query, "app").as_deref() != Some(APP) {
                    return error(400, "Unknown app.", None);
                }
                if !s.account(who).is_some_and(|a| a.app) {
                    return error(403, "Your account can't use TuraExcel.", Some("no_app_access"));
                }
                let Some(name) = param(query, "name").filter(|n| !n.is_empty()) else { return error(400, "A name is needed.", None) };
                let Some(bytes) = r.body.clone().filter(|b| !b.is_empty()) else { return error(400, "The document is empty.", None) };
                let scope = param(query, "link").map_or(Some(NEW_LINK.0), |v| LinkScope::parse(&v));
                let link_role = param(query, "link_role").map_or(Some(NEW_LINK.1), |v| DocRole::parse(&v).filter(|r| *r != DocRole::Owner));
                let (Some(scope), Some(link_role)) = (scope, link_role) else { return error(400, "Unknown link settings.", None) };
                if scope == LinkScope::Anyone {
                    return error(403, "Links for anyone are off in this organisation.", Some("anyone_off"));
                }
                let id = next_id(&mut s);
                let at = s.now;
                s.docs.push(Doc {
                    id: id.clone(),
                    name,
                    owner: who,
                    created_at: at,
                    versions: vec![Version { bytes, author: who, at }],
                    shares: Vec::new(),
                    lock: None,
                    link: (scope, link_role, None),
                    joined: Vec::new(),
                });
                let v = s.docs.last().map(|d| s.document(d, who)).unwrap_or_default();
                Response::json(201, &json!({"document": v}))
            }
            (Method::Get, ["v1", "documents"]) => {
                let owned: Vec<Value> = s.docs.iter().rev().filter(|d| d.owner == who).map(|d| s.document(d, who)).collect();
                let shared: Vec<Value> = s.docs.iter().rev().filter(|d| d.owner != who && s.listed(d, who)).map(|d| s.document(d, who)).collect();
                Response::json(200, &json!({"owned": owned, "shared": shared}))
            }
            (method, ["v1", "documents", id, rest @ ..]) => {
                let Some(at) = s.docs.iter().position(|d| d.id == *id) else { return error(404, "Not found.", None) };
                // The link would open it, but the account may not use the app.
                if rest == ["join"] && s.link_open(&s.docs[at]) && !s.account(who).is_some_and(|a| a.app) {
                    return error(403, "Your account can't use TuraExcel. Ask an administrator.", Some("no_app_access"));
                }
                let Some(role) = s.role(&s.docs[at], who) else { return error(404, "Not found.", None) };
                let token = r.header_value("X-Lock-Token").map(str::to_string);
                route(&mut s, &Call { at, who, role, method, rest, query, r, body: &body, token })
            }
            _ => error(404, "Not found.", None),
        }
    }
}

/// A request about one document the caller may see.
struct Call<'a> {
    /// The document's index.
    at: usize,
    who: i64,
    role: DocRole,
    method: Method,
    /// The path after `/v1/documents/{id}`.
    rest: &'a [&'a str],
    query: &'a str,
    r: &'a Request,
    body: &'a Value,
    token: Option<String>,
}

fn route(s: &mut State, c: &Call<'_>) -> Response {
    let Call { at, who, role, method, rest, query, r, body, ref token } = *c;
    let now = s.now;
    let doc_value = |s: &State| s.document(&s.docs[at], who);
    let forbidden = || error(403, "You can only view this document.", None);
    match (method, rest) {
        (Method::Get, []) => Response::json(200, &json!({"document": doc_value(s)})),
        (Method::Get, ["content"]) => {
            let d = &s.docs[at];
            let n = param(query, "version").and_then(|v| v.parse::<usize>().ok()).unwrap_or(d.versions.len());
            match n.checked_sub(1).and_then(|i| d.versions.get(i)) {
                Some(v) => Response {
                    status: 200,
                    headers: vec![("X-Document-Version".into(), n.to_string()), ("Content-Type".into(), "application/octet-stream".into())],
                    body: v.bytes.clone(),
                },
                None => error(404, "No such version.", None),
            }
        }
        (Method::Put, ["content"]) => {
            if !role.can_edit() {
                return forbidden();
            }
            let live = s.live_lock(&s.docs[at]).cloned();
            match live {
                Some((holder, _, _)) if holder != who => return with_document(423, "Someone else is editing.", "locked", doc_value(s)),
                Some((_, t, _)) if Some(&t) == token.as_ref() => {}
                _ => return error(423, "You don't hold the edit lock.", Some("no_lock")),
            }
            let from = r.header_value("If-Match").and_then(|v| v.trim().parse::<usize>().ok());
            if from != Some(s.docs[at].versions.len()) {
                return with_document(409, "Someone saved a newer version.", "conflict", doc_value(s));
            }
            let Some(bytes) = r.body.clone().filter(|b| !b.is_empty()) else { return error(400, "The document is empty.", None) };
            s.docs[at].versions.push(Version { bytes, author: who, at: now });
            Response::json(200, &json!({"document": doc_value(s)}))
        }
        (Method::Post, ["lock"]) => {
            if !role.can_edit() {
                return forbidden();
            }
            let live = s.live_lock(&s.docs[at]).cloned();
            let token = match live {
                Some((holder, _, _)) if holder != who => return with_document(423, "Someone else is editing.", "locked", doc_value(s)),
                Some((_, t, _)) => t,
                None => format!("lock-{}", next_id(s)),
            };
            s.docs[at].lock = Some((who, token.clone(), now + LOCK_SECS));
            Response::json(200, &json!({"lock_token": token, "expires_in": LOCK_SECS, "document": doc_value(s)}))
        }
        (Method::Post, ["lock", "renew"]) => {
            let live = s.live_lock(&s.docs[at]).cloned();
            match live {
                Some((holder, t, _)) if holder == who && Some(&t) == token.as_ref() => {
                    s.docs[at].lock = Some((who, t, now + LOCK_SECS));
                    Response::json(200, &json!({"expires_in": LOCK_SECS}))
                }
                // Expired but nobody took it: renewing takes it again.
                None if s.docs[at].lock.as_ref().is_some_and(|(h, t, _)| *h == who && Some(t) == token.as_ref()) => {
                    if let Some(l) = s.docs[at].lock.as_mut() {
                        l.2 = now + LOCK_SECS;
                    }
                    Response::json(200, &json!({"expires_in": LOCK_SECS}))
                }
                _ => error(423, "The edit lock ended.", Some("no_lock")),
            }
        }
        (Method::Delete, ["lock"]) => {
            if s.docs[at].lock.as_ref().is_some_and(|(h, t, _)| *h == who && Some(t) == token.as_ref()) {
                s.docs[at].lock = None;
            }
            Response { status: 204, headers: Vec::new(), body: Vec::new() }
        }
        (Method::Get, ["versions"]) => {
            let d = &s.docs[at];
            let versions: Vec<Value> = d
                .versions
                .iter()
                .enumerate()
                .rev()
                .map(|(i, v)| json!({"version": i + 1, "size": v.bytes.len(), "sha256": "", "author": s.person(v.author), "created_at": v.at}))
                .collect();
            Response::json(200, &json!({"versions": versions}))
        }
        (Method::Post, ["versions", n, "restore"]) => {
            if !role.can_edit() {
                return forbidden();
            }
            let live = s.live_lock(&s.docs[at]).cloned();
            if let Some((holder, t, _)) = live
                && (holder != who || Some(&t) != token.as_ref())
            {
                return with_document(423, "Someone else is editing.", "locked", doc_value(s));
            }
            let Some(old) = n.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| s.docs[at].versions.get(i)).map(|v| v.bytes.clone())
            else {
                return error(404, "No such version.", None);
            };
            s.docs[at].versions.push(Version { bytes: old, author: who, at: now });
            Response::json(200, &json!({"document": doc_value(s)}))
        }
        (Method::Patch, []) => {
            if !role.can_edit() {
                return forbidden();
            }
            let Some(name) = body.get("name").and_then(Value::as_str) else { return error(400, "A name is needed.", None) };
            s.docs[at].name = name.into();
            Response::json(200, &json!({"document": doc_value(s)}))
        }
        (Method::Get, ["shares"]) => Response::json(200, &s.people(&s.docs[at])),
        (Method::Post, ["shares"]) => {
            if role != DocRole::Owner {
                return error(403, "Only the owner can share this document.", None);
            }
            let email = body.get("email").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            let Some(new_role) = body.get("role").and_then(Value::as_str).and_then(DocRole::parse).filter(|r| *r != DocRole::Owner) else {
                return error(400, "The role must be viewer or editor.", None);
            };
            let Some(target) = s.accounts.iter().find(|a| a.email == email) else {
                return error(404, "There is no account with that email.", Some("no_account"));
            };
            if !target.app {
                return error(409, "That account can't use TuraExcel.", Some("no_app_access"));
            }
            let id = target.id;
            if id != s.docs[at].owner {
                s.docs[at].shares.retain(|(a, _)| *a != id);
                s.docs[at].shares.push((id, new_role));
            }
            Response::json(200, &s.people(&s.docs[at]))
        }
        (Method::Delete, ["shares", user]) => {
            if role != DocRole::Owner {
                return error(403, "Only the owner can change who has this document.", None);
            }
            let user = user.parse::<i64>().unwrap_or(0);
            s.docs[at].shares.retain(|(a, _)| *a != user);
            Response::json(200, &s.people(&s.docs[at]))
        }
        (Method::Post, ["join"]) => {
            let d = &mut s.docs[at];
            if d.owner != who && !d.shares.iter().any(|(a, _)| *a == who) && !d.joined.contains(&who) {
                d.joined.push(who);
            }
            Response::json(200, &json!({"document": doc_value(s)}))
        }
        (Method::Put, ["link"]) => {
            if role != DocRole::Owner {
                return error(403, "Only the owner can change the link.", None);
            }
            let scope = body.get("scope").and_then(Value::as_str).and_then(LinkScope::parse);
            let link_role = body.get("role").and_then(Value::as_str).and_then(DocRole::parse).filter(|r| *r != DocRole::Owner);
            let end = body.get("expires_at").and_then(Value::as_i64);
            let (Some(scope), Some(link_role)) = (scope, link_role) else { return error(400, "Unknown link settings.", None) };
            if scope == LinkScope::Anyone {
                return error(403, "Links for anyone are off in this organisation.", Some("anyone_off"));
            }
            if end.is_some_and(|e| e <= now) {
                return error(400, "The link's end must be in the future.", None);
            }
            s.docs[at].link = (scope, link_role, end);
            if scope == LinkScope::People {
                s.docs[at].joined.clear();
            }
            Response::json(200, &json!({"document": doc_value(s)}))
        }
        (Method::Delete, ["shares"]) => {
            if role != DocRole::Owner {
                return error(403, "Only the owner can stop sharing this document.", None);
            }
            let d = &mut s.docs[at];
            d.shares.clear();
            d.joined.clear();
            d.link = (LinkScope::People, DocRole::Viewer, None);
            if d.lock.as_ref().is_some_and(|(h, _, _)| *h != d.owner) {
                d.lock = None;
            }
            Response::json(200, &s.people(&s.docs[at]))
        }
        (Method::Delete, []) => {
            if role != DocRole::Owner {
                return error(403, "Only the owner can delete this document.", None);
            }
            s.docs.remove(at);
            Response { status: 204, headers: Vec::new(), body: Vec::new() }
        }
        _ => error(404, "Not found.", None),
    }
}

impl Transport for FakeDocs {
    fn send(&self, request: Request) -> Pending<'_, Result<Response, Error>> {
        let answer = if self.server.down.load(Ordering::SeqCst) {
            Err(Error::Unreachable("the fake server is down".into()))
        } else {
            Ok(self.answer(&request))
        };
        Box::pin(std::future::ready(answer))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Arc;

    use super::*;
    use crate::Token;
    use crate::docs::{DocError, Docs, block_on};

    fn setup() -> (FakeDocsServer, Docs, Docs) {
        let server = FakeDocsServer::new();
        server.add_account("Ada Lovelace", "ada@example.com");
        server.add_account("Grace Hopper", "grace@example.com");
        let ada = Docs::new(Arc::new(server.client("ada@example.com")));
        let grace = Docs::new(Arc::new(server.client("grace@example.com")));
        (server, ada, grace)
    }

    #[test]
    fn upload_share_open_and_save_with_the_lock() {
        let (server, ada, grace) = setup();
        let d = block_on(ada.upload("Plan", b"v1".to_vec())).unwrap();
        // Only people I choose: not the organisation-wide link a new upload gets.
        assert_eq!(d.sharing.scope, LinkScope::Org);
        block_on(ada.set_link(&d.id, LinkScope::People, DocRole::Viewer, None)).unwrap();
        assert_eq!((d.name.as_str(), d.version, d.role), ("Plan.xlsx", 1, DocRole::Owner));
        // Not shared yet: Grace can't see it at all.
        assert_eq!(block_on(grace.get(&d.id)).unwrap_err(), DocError::NotFound);
        let people = block_on(ada.share(&d.id, "grace@example.com", DocRole::Editor)).unwrap();
        assert_eq!(people.len(), 2);
        assert_eq!(people[0].role, DocRole::Owner);
        let list = block_on(grace.list()).unwrap();
        assert!(list.owned.is_empty());
        assert_eq!(list.shared[0].id, d.id);
        // Ada takes the lock; Grace is told who is editing.
        let lock = block_on(ada.lock(&d.id)).unwrap();
        match block_on(grace.lock(&d.id)).unwrap_err() {
            DocError::Locked(Some(doc)) => assert_eq!(doc.held_by_other().unwrap().email, "ada@example.com"),
            other => panic!("{other:?}"),
        }
        let saved = block_on(ada.save(&d.id, b"v2".to_vec(), 1, &lock.token)).unwrap();
        assert_eq!(saved.version, 2);
        assert_eq!(server.bytes(&d.id, 2).unwrap(), b"v2");
        // A save from an old version is a conflict and changes nothing.
        assert!(matches!(block_on(ada.save(&d.id, b"v3".to_vec(), 1, &lock.token)).unwrap_err(), DocError::Conflict(_)));
        assert_eq!(server.versions(&d.id), 2);
        let content = block_on(grace.content(&d.id, None)).unwrap();
        assert_eq!((content.bytes.as_slice(), content.version), (b"v2".as_slice(), Some(2)));
        block_on(ada.release(&d.id, &lock.token)).unwrap();
        assert_eq!(server.lock_holder(&d.id), None);
    }

    #[test]
    fn a_lock_lost_to_someone_else_refuses_saves_and_renewals() {
        let (server, ada, grace) = setup();
        let d = block_on(ada.upload("Plan", b"v1".to_vec())).unwrap();
        block_on(ada.share(&d.id, "grace@example.com", DocRole::Editor)).unwrap();
        let lock = block_on(ada.lock(&d.id)).unwrap();
        server.advance(LOCK_SECS + 1);
        let theirs = block_on(grace.lock(&d.id)).unwrap();
        assert_eq!(block_on(ada.renew(&d.id, &lock.token)).unwrap_err(), DocError::NoLock);
        assert!(matches!(block_on(ada.save(&d.id, b"x".to_vec(), 1, &lock.token)).unwrap_err(), DocError::Locked(_)));
        assert_eq!(block_on(grace.renew(&d.id, &theirs.token)).unwrap(), LOCK_SECS);
        assert_eq!(block_on(grace.save(&d.id, b"x".to_vec(), 1, &Token::new("wrong"))).unwrap_err(), DocError::NoLock);
    }

    #[test]
    fn viewers_read_but_never_lock_and_owners_alone_share() {
        let (server, ada, grace) = setup();
        server.add_account_without_app("Word Only", "word@example.com");
        let d = block_on(ada.upload("Plan", b"v1".to_vec())).unwrap();
        server.set_link(&d.id, LinkScope::People, DocRole::Viewer);
        block_on(ada.share(&d.id, "grace@example.com", DocRole::Viewer)).unwrap();
        assert_eq!(block_on(grace.get(&d.id)).unwrap().role, DocRole::Viewer);
        assert!(matches!(block_on(grace.lock(&d.id)).unwrap_err(), DocError::Forbidden(_)));
        assert!(matches!(block_on(grace.share(&d.id, "ada@example.com", DocRole::Editor)).unwrap_err(), DocError::Forbidden(_)));
        assert_eq!(block_on(ada.share(&d.id, "nobody@example.com", DocRole::Viewer)).unwrap_err(), DocError::NoAccount);
        assert_eq!(block_on(ada.share(&d.id, "word@example.com", DocRole::Viewer)).unwrap_err(), DocError::NoAppAccess);
        let people = block_on(ada.unshare(&d.id, 2)).unwrap();
        assert_eq!(people.len(), 1);
        assert_eq!(block_on(grace.get(&d.id)).unwrap_err(), DocError::NotFound);
    }

    #[test]
    fn versions_list_newest_first_and_restore_adds_one() {
        let (server, ada, _) = setup();
        let d = block_on(ada.upload("Plan", b"v1".to_vec())).unwrap();
        let lock = block_on(ada.lock(&d.id)).unwrap();
        block_on(ada.save(&d.id, b"v2".to_vec(), 1, &lock.token)).unwrap();
        let versions = block_on(ada.versions(&d.id)).unwrap();
        assert_eq!(versions.iter().map(|v| v.version).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(versions[0].author.email, "ada@example.com");
        let restored = block_on(ada.restore(&d.id, 1, Some(&lock.token))).unwrap();
        assert_eq!(restored.version, 3);
        assert_eq!(server.bytes(&d.id, 3).unwrap(), b"v1");
        assert_eq!(server.last_header("X-Lock-Token").as_deref(), Some(lock.token.expose()));
    }

    #[test]
    fn the_link_opens_it_for_the_organisation_until_the_owner_narrows_or_stops_it() {
        let (server, ada, grace) = setup();
        server.add_account_without_app("Word Only", "word@example.com");
        let word = Docs::new(Arc::new(server.client("word@example.com")));
        let d = block_on(ada.upload("Plan", b"v1".to_vec())).unwrap();
        assert_eq!(block_on(grace.list()).unwrap().shared.len(), 0, "not listed before she opens the link");
        let joined = block_on(grace.join(&d.id)).unwrap();
        assert_eq!(joined.role, DocRole::Editor);
        assert_eq!(block_on(grace.list()).unwrap().shared[0].id, d.id);
        assert_eq!(block_on(word.join(&d.id)).unwrap_err(), DocError::Account(Error::NoAppAccess));
        let access = block_on(ada.access(&d.id)).unwrap();
        assert!(!access.anyone_links && access.people[1].via_link && access.people[1].email == "grace@example.com");
        // Can view, ending in an hour; then the hour passes.
        let end = server.now() + 3600;
        let d2 = block_on(ada.set_link(&d.id, LinkScope::Org, DocRole::Viewer, Some(end))).unwrap();
        assert_eq!((d2.sharing.role, d2.sharing.expires_at), (DocRole::Viewer, Some(end)));
        assert_eq!(block_on(grace.get(&d.id)).unwrap().role, DocRole::Viewer);
        assert!(matches!(block_on(grace.lock(&d.id)).unwrap_err(), DocError::Forbidden(_)));
        server.advance(3601);
        assert_eq!(block_on(grace.get(&d.id)).unwrap_err(), DocError::NotFound);
        assert!(block_on(grace.list()).unwrap().shared.is_empty());
        // Refused: anyone (off), an end in the past, a non-owner.
        assert!(matches!(block_on(ada.set_link(&d.id, LinkScope::Anyone, DocRole::Viewer, None)).unwrap_err(), DocError::Forbidden(_)));
        assert!(matches!(block_on(ada.set_link(&d.id, LinkScope::Org, DocRole::Viewer, Some(1))).unwrap_err(), DocError::Rejected(_)));
        block_on(ada.set_link(&d.id, LinkScope::Org, DocRole::Editor, None)).unwrap();
        assert!(matches!(block_on(grace.set_link(&d.id, LinkScope::People, DocRole::Viewer, None)).unwrap_err(), DocError::Forbidden(_)));
        // Stop sharing: Grace loses it and her edit lock ends.
        block_on(grace.lock(&d.id)).unwrap();
        let access = block_on(ada.stop_sharing(&d.id)).unwrap();
        assert_eq!(access.people.len(), 1);
        assert_eq!(server.lock_holder(&d.id), None);
        assert_eq!(block_on(grace.join(&d.id)).unwrap_err(), DocError::NotFound);
    }

    #[test]
    fn a_server_that_is_down_is_offline() {
        let (server, ada, _) = setup();
        server.set_down(true);
        assert!(block_on(ada.list()).unwrap_err().is_offline());
    }
}
