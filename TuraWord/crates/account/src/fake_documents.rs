//! The documents API in memory, for tests here and in the engine and the window (feature
//! `test-support`). It follows `docs/shared-documents.md`: owners, editors and viewers, one edit
//! lock per document that lasts [`LOCK_SECONDS`] on a clock the test moves ([`FakeDocuments::advance`]),
//! a version per save, and 404 (never 403) for a document the caller can't see. Accounts and
//! sessions are a [`FakeApi`]'s.

use std::future::ready;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use crate::documents::{Body, LOCK_SECONDS, LinkScope, Method, Reply, Request, Response, Role, Transport};
use crate::fake::FakeApi;
use crate::{Api as _, Token, User};

struct Saved {
    bytes: Vec<u8>,
    author: i64,
    at: i64,
}

struct Doc {
    id: String,
    app: String,
    name: String,
    owner: i64,
    created: i64,
    versions: Vec<Saved>,
    shares: Vec<(i64, Role)>,
    /// (holder, token, expires at)
    lock: Option<(i64, String, i64)>,
    /// What the link gives: scope, role, end.
    link: (LinkScope, Role, Option<i64>),
    /// Who opened the link (listed while it works).
    joined: Vec<i64>,
}

impl Doc {
    fn link_open(&self, now: i64) -> bool {
        self.link.0 != LinkScope::People && self.link.2.is_none_or(|t| t > now)
    }
}

#[derive(Default)]
struct State {
    docs: Vec<Doc>,
    now: i64,
    next: u64,
}

/// A shared in-memory documents server: clones see the same documents.
#[derive(Clone)]
pub struct FakeDocuments {
    api: FakeApi,
    state: Arc<Mutex<State>>,
    down: Arc<AtomicBool>,
    /// Requests answered so far.
    requests: Arc<AtomicUsize>,
    /// Requests refused while the server was down.
    refused: Arc<AtomicUsize>,
}

/// The fake server as one caller reaches it.
pub struct FakeTransport {
    server: FakeDocuments,
    token: Option<Token>,
}

impl Transport for FakeTransport {
    fn send(&self, request: Request) -> Reply<'_> {
        Box::pin(ready(self.server.answer(self.token.as_ref(), &request)))
    }
}

fn error(status: u16, message: &str) -> Response {
    Response::json(status, &json!({"error": message}))
}

fn coded(status: u16, code: &str, message: &str, extra: Option<(&str, Value)>) -> Response {
    let mut v = json!({"error": message, "code": code});
    if let Some((k, x)) = extra {
        v[k] = x;
    }
    Response::json(status, &v)
}

fn person(u: Option<&User>) -> Value {
    u.map_or_else(|| json!({"name": "", "email": ""}), |u| json!({"name": u.display_name, "email": u.email}))
}

impl FakeDocuments {
    /// A documents server whose accounts and sessions are `api`'s.
    pub fn new(api: FakeApi) -> FakeDocuments {
        FakeDocuments {
            api,
            state: Arc::new(Mutex::new(State { now: 1_800_000_000, ..State::default() })),
            down: Arc::new(AtomicBool::new(false)),
            requests: Arc::new(AtomicUsize::new(0)),
            refused: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// The server as the account whose session is `token` reaches it.
    pub fn transport(&self, token: Option<Token>) -> FakeTransport {
        FakeTransport { server: self.clone(), token }
    }

    /// Every request fails as though the network were down (`true`), or is answered again.
    pub fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    /// Sets the server's clock (seconds since 1970), for tests whose client reads the system clock.
    pub fn set_now(&self, now: i64) {
        self.lock().now = now;
    }

    /// Moves the server's clock on (locks expire).
    pub fn advance(&self, seconds: i64) {
        self.lock().now += seconds;
    }

    /// Requests answered so far.
    pub fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }

    /// Requests refused so far because the server was down ([`FakeDocuments::set_down`]).
    pub fn refused(&self) -> usize {
        self.refused.load(Ordering::SeqCst)
    }

    /// How many versions document `id` has.
    pub fn version_count(&self, id: &str) -> usize {
        self.lock().docs.iter().find(|d| d.id == id).map_or(0, |d| d.versions.len())
    }

    /// The bytes of document `id`'s current version.
    pub fn current_bytes(&self, id: &str) -> Option<Vec<u8>> {
        self.lock().docs.iter().find(|d| d.id == id).and_then(|d| d.versions.last()).map(|v| v.bytes.clone())
    }

    /// The email of whoever holds document `id`'s lock now.
    pub fn lock_holder(&self, id: &str) -> Option<String> {
        let s = self.lock();
        let now = s.now;
        let holder = s.docs.iter().find(|d| d.id == id).and_then(|d| d.lock.as_ref()).filter(|(_, _, exp)| *exp > now).map(|(h, _, _)| *h)?;
        drop(s);
        self.api.user_by_id(holder).map(|u| u.email)
    }

    /// As though `email` saved `bytes` from another computer, holding the lock meanwhile and
    /// letting it go after.
    pub fn save_as_someone_else(&self, id: &str, email: &str, bytes: &[u8]) {
        let Some(user) = self.api.user_by_email(email) else { return };
        let mut s = self.lock();
        let now = s.now;
        if let Some(d) = s.docs.iter_mut().find(|d| d.id == id) {
            d.versions.push(Saved { bytes: bytes.to_vec(), author: user.id, at: now });
            d.lock = None;
        }
    }

    /// As though `email` took the edit lock on another computer.
    pub fn lock_as_someone_else(&self, id: &str, email: &str) {
        let Some(user) = self.api.user_by_email(email) else { return };
        let mut s = self.lock();
        let now = s.now;
        if let Some(d) = s.docs.iter_mut().find(|d| d.id == id) {
            d.lock = Some((user.id, format!("other-lock-{}", user.id), now + LOCK_SECONDS as i64));
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn role_of(d: &Doc, user: i64, now: i64) -> Option<Role> {
        if d.owner == user {
            return Some(Role::Owner);
        }
        match d.shares.iter().find(|(u, _)| *u == user) {
            Some((_, r)) => Some(*r),
            None if d.link_open(now) => Some(d.link.1),
            None => None,
        }
    }

    fn doc_json(&self, d: &Doc, me: i64, now: i64) -> Value {
        let owner = self.api.user_by_id(d.owner);
        let last = d.versions.last();
        let by = last.and_then(|v| self.api.user_by_id(v.author));
        let lock = d.lock.as_ref().filter(|(_, _, exp)| *exp > now).map(|(h, _, exp)| {
            let u = self.api.user_by_id(*h);
            json!({"name": u.as_ref().map(|u| u.display_name.clone()), "email": u.as_ref().map(|u| u.email.clone()), "expires_at": exp, "mine": *h == me})
        });
        json!({
            "id": d.id, "app": d.app, "name": d.name, "version": d.versions.len(),
            "size": last.map_or(0, |v| v.bytes.len()),
            "owner": person(owner.as_ref()),
            "role": Self::role_of(d, me, now).map_or("viewer", Role::name),
            "created_at": d.created, "updated_at": last.map_or(d.created, |v| v.at),
            "updated_by": person(by.as_ref()),
            "lock": lock,
            "link": format!("https://turaoffice.example/d/{}", d.id),
            "sharing": {"scope": d.link.0.name(), "role": d.link.1.name(), "expires_at": d.link.2},
        })
    }

    fn people_json(&self, d: &Doc, now: i64) -> Value {
        let mut people = vec![(d.owner, Role::Owner, false)];
        people.extend(d.shares.iter().map(|(u, r)| (*u, *r, false)));
        if d.link_open(now) {
            people.extend(d.joined.iter().filter(|u| !d.shares.iter().any(|(s, _)| s == *u)).map(|u| (*u, d.link.1, true)));
        }
        let list: Vec<Value> = people
            .into_iter()
            .filter_map(|(id, role, via_link)| {
                self.api
                    .user_by_id(id)
                    .map(|u| json!({"user_id": u.id, "name": u.display_name, "email": u.email, "role": role.name(), "via_link": via_link}))
            })
            .collect();
        json!({"people": list, "anyone_links": false})
    }

    /// Who the link of document `id` gives access to, as the owner would set it.
    pub fn set_link(&self, id: &str, scope: LinkScope, role: Role) {
        if let Some(d) = self.lock().docs.iter_mut().find(|d| d.id == id) {
            d.link = (scope, role, None);
        }
    }

    fn answer(&self, token: Option<&Token>, r: &Request) -> Result<Response, crate::documents::DocError> {
        if self.down.load(Ordering::SeqCst) || self.api.is_down() {
            self.refused.fetch_add(1, Ordering::SeqCst);
            return Err(crate::documents::DocError::Offline("connection refused".into()));
        }
        self.requests.fetch_add(1, Ordering::SeqCst);
        let Some(me) = token.and_then(|t| self.api.me(t).ok()) else { return Ok(error(401, "Sign in first.")) };
        Ok(self.route(&me, r))
    }

    fn route(&self, me: &User, r: &Request) -> Response {
        let parts: Vec<&str> = r.route().trim_start_matches('/').split('/').collect();
        match (r.method, parts.as_slice()) {
            (Method::Post, ["v1", "documents"]) => self.create(me, r),
            (Method::Get, ["v1", "documents"]) => self.list(me, r),
            (m, ["v1", "documents", id, rest @ ..]) => self.on_document(me, m, &crate::documents::percent_decode(id), rest, r),
            _ => error(404, "Not found."),
        }
    }

    fn create(&self, me: &User, r: &Request) -> Response {
        let app = r.query("app").unwrap_or_default();
        let name = r.query("name").unwrap_or_default();
        if app != "turaword" && app != "turappt" {
            return error(400, "Unknown app.");
        }
        if crate::documents::check_name(&name).is_err() {
            return error(400, "Bad name.");
        }
        if !me.may_use(&app) {
            return error(403, "Your account can't use this app.");
        }
        let Body::Bytes(bytes) = &r.body else { return error(400, "The document is empty.") };
        if bytes.is_empty() {
            return error(400, "The document is empty.");
        }
        let mut s = self.lock();
        s.next += 1;
        let now = s.now;
        let id = format!("doc{:019}", s.next);
        s.docs.push(Doc {
            id: id.clone(),
            app,
            name,
            owner: me.id,
            created: now,
            versions: vec![Saved { bytes: bytes.clone(), author: me.id, at: now }],
            shares: Vec::new(),
            lock: None,
            link: match r.query("link").as_deref() {
                Some("people") => (LinkScope::People, Role::Viewer, None),
                _ => (LinkScope::Org, Role::Editor, None),
            },
            joined: Vec::new(),
        });
        let v = s.docs.last().map(|d| self.doc_json(d, me.id, now)).unwrap_or_default();
        Response::json(201, &json!({"document": v}))
    }

    fn list(&self, me: &User, r: &Request) -> Response {
        let app = r.query("app");
        let s = self.lock();
        let pick = |owned: bool| {
            let mut v: Vec<&Doc> = s
                .docs
                .iter()
                .filter(|d| app.as_deref().is_none_or(|a| a == d.app) && me.may_use(&d.app))
                .filter(|d| {
                    if owned {
                        d.owner == me.id
                    } else {
                        d.shares.iter().any(|(u, _)| *u == me.id) || (d.joined.contains(&me.id) && d.link_open(s.now))
                    }
                })
                .collect();
            v.reverse();
            Value::Array(v.into_iter().map(|d| self.doc_json(d, me.id, s.now)).collect())
        };
        Response::json(200, &json!({"owned": pick(true), "shared": pick(false)}))
    }

    fn on_document(&self, me: &User, m: Method, id: &str, rest: &[&str], r: &Request) -> Response {
        let mut s = self.lock();
        let now = s.now;
        let Some(at) = s.docs.iter().position(|d| d.id == id && Self::role_of(d, me.id, now).is_some()) else {
            return error(404, "Not found.");
        };
        if !me.may_use(&s.docs[at].app) {
            if m == Method::Post && rest == ["join"] {
                return coded(403, "no_app_access", "Your account can't use this app.", None);
            }
            return error(404, "Not found.");
        }
        let role = Self::role_of(&s.docs[at], me.id, now).unwrap_or(Role::Viewer);
        let lock_token = r.header_value("X-Lock-Token").map(str::to_string);
        let held_by_other = |d: &Doc| d.lock.as_ref().is_some_and(|(h, _, exp)| *h != me.id && *exp > now);
        let holds = |d: &Doc| d.lock.as_ref().is_some_and(|(h, t, exp)| *h == me.id && *exp > now && Some(t) == lock_token.as_ref());
        match (m, rest) {
            (Method::Get, []) => Response::json(200, &json!({"document": self.doc_json(&s.docs[at], me.id, now)})),
            (Method::Get, ["content"]) => {
                let d = &s.docs[at];
                let n = r.query("version").and_then(|v| v.parse::<usize>().ok()).unwrap_or(d.versions.len());
                match n.checked_sub(1).and_then(|i| d.versions.get(i)) {
                    Some(v) => Response { status: 200, headers: vec![("X-Document-Version".into(), n.to_string())], body: v.bytes.clone() },
                    None => error(404, "No such version."),
                }
            }
            (Method::Put, ["content"]) => {
                if !role.may_edit() {
                    return error(403, "Viewers can't save.");
                }
                let d = &s.docs[at];
                if held_by_other(d) {
                    return coded(423, "locked", "Someone else is editing.", Some(("document", self.doc_json(d, me.id, now))));
                }
                if !holds(d) {
                    return coded(423, "no_lock", "You don't hold the edit lock.", None);
                }
                let current = d.versions.len().to_string();
                if r.header_value("If-Match") != Some(current.as_str()) {
                    return coded(409, "conflict", "A newer version exists.", Some(("document", self.doc_json(d, me.id, now))));
                }
                let Body::Bytes(bytes) = &r.body else { return error(400, "The document is empty.") };
                let d = &mut s.docs[at];
                d.versions.push(Saved { bytes: bytes.clone(), author: me.id, at: now });
                Response::json(200, &json!({"document": self.doc_json(&s.docs[at], me.id, now)}))
            }
            (Method::Post, ["lock"]) => {
                if !role.may_edit() {
                    return error(403, "Viewers can't edit.");
                }
                if held_by_other(&s.docs[at]) {
                    return coded(423, "locked", "Someone else is editing.", Some(("document", self.doc_json(&s.docs[at], me.id, now))));
                }
                let token = match &s.docs[at].lock {
                    Some((h, t, exp)) if *h == me.id && *exp > now => t.clone(),
                    _ => {
                        s.next += 1;
                        format!("lock-{}", s.next)
                    }
                };
                s.docs[at].lock = Some((me.id, token.clone(), now + LOCK_SECONDS as i64));
                Response::json(200, &json!({"lock_token": token, "expires_in": LOCK_SECONDS, "document": self.doc_json(&s.docs[at], me.id, now)}))
            }
            (Method::Post, ["lock", "renew"]) => {
                if !holds(&s.docs[at]) && s.docs[at].lock.as_ref().is_some_and(|(h, t, _)| *h != me.id || Some(t) != lock_token.as_ref()) {
                    return coded(423, "no_lock", "The edit lock was lost.", None);
                }
                if s.docs[at].lock.is_none() {
                    return coded(423, "no_lock", "The edit lock was lost.", None);
                }
                if let Some(l) = s.docs[at].lock.as_mut() {
                    l.2 = now + LOCK_SECONDS as i64;
                }
                Response::json(200, &json!({"expires_in": LOCK_SECONDS}))
            }
            (Method::Delete, ["lock"]) => {
                if s.docs[at].lock.as_ref().is_some_and(|(h, t, _)| *h == me.id && Some(t) == lock_token.as_ref()) {
                    s.docs[at].lock = None;
                }
                Response { status: 204, ..Response::default() }
            }
            (Method::Get, ["versions"]) => {
                let d = &s.docs[at];
                let list: Vec<Value> = d
                    .versions
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(i, v)| {
                        json!({"version": i + 1, "size": v.bytes.len(), "sha256": "", "author": person(self.api.user_by_id(v.author).as_ref()), "created_at": v.at})
                    })
                    .collect();
                Response::json(200, &json!({"versions": list}))
            }
            (Method::Post, ["versions", n, "restore"]) => {
                if !role.may_edit() {
                    return error(403, "Viewers can't restore.");
                }
                if held_by_other(&s.docs[at]) {
                    return coded(423, "locked", "Someone else is editing.", Some(("document", self.doc_json(&s.docs[at], me.id, now))));
                }
                let Some(bytes) =
                    n.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| s.docs[at].versions.get(i)).map(|v| v.bytes.clone())
                else {
                    return error(404, "No such version.");
                };
                s.docs[at].versions.push(Saved { bytes, author: me.id, at: now });
                Response::json(200, &json!({"document": self.doc_json(&s.docs[at], me.id, now)}))
            }
            (Method::Get, ["shares"]) => Response::json(200, &self.people_json(&s.docs[at], now)),
            (Method::Post, ["shares"]) => {
                if role != Role::Owner {
                    return error(403, "Only the owner can share.");
                }
                let Body::Json(v) = &r.body else { return error(400, "Bad request.") };
                let email = v.get("email").and_then(Value::as_str).unwrap_or("");
                let Some(new_role) = v.get("role").and_then(Value::as_str).and_then(Role::parse).filter(|r| *r != Role::Owner) else {
                    return error(400, "Bad role.");
                };
                let Some(user) = self.api.user_by_email(email) else { return coded(404, "no_account", "No account has this email.", None) };
                if !user.may_use(&s.docs[at].app) {
                    return coded(409, "no_app_access", "That account can't use this app.", None);
                }
                let d = &mut s.docs[at];
                if user.id != d.owner {
                    match d.shares.iter_mut().find(|(u, _)| *u == user.id) {
                        Some(x) => x.1 = new_role,
                        None => d.shares.push((user.id, new_role)),
                    }
                }
                Response::json(200, &self.people_json(&s.docs[at], now))
            }
            (Method::Delete, ["shares", uid]) => {
                if role != Role::Owner {
                    return error(403, "Only the owner can share.");
                }
                let uid: i64 = uid.parse().unwrap_or(-1);
                s.docs[at].shares.retain(|(u, _)| *u != uid);
                Response::json(200, &self.people_json(&s.docs[at], now))
            }
            (Method::Post, ["join"]) => {
                let d = &mut s.docs[at];
                if d.owner != me.id && !d.joined.contains(&me.id) && d.link_open(now) {
                    d.joined.push(me.id);
                }
                Response::json(200, &json!({"document": self.doc_json(&s.docs[at], me.id, now)}))
            }
            (Method::Put, ["link"]) => {
                if role != Role::Owner {
                    return error(403, "Only the owner can change the link.");
                }
                let Body::Json(v) = &r.body else { return error(400, "Bad request.") };
                let scope = v.get("scope").and_then(Value::as_str).and_then(LinkScope::parse);
                let link_role = v.get("role").and_then(Value::as_str).and_then(Role::parse).filter(|r| *r != Role::Owner);
                let (Some(scope), Some(link_role)) = (scope, link_role) else { return error(400, "Bad link.") };
                if scope == LinkScope::Anyone {
                    return coded(403, "anyone_off", "Links for anyone are turned off for this organisation.", None);
                }
                let expires = v.get("expires_at").and_then(Value::as_i64);
                if expires.is_some_and(|t| t <= now) {
                    return error(400, "The link's end must be in the future.");
                }
                let d = &mut s.docs[at];
                d.link = (scope, link_role, expires);
                if scope == LinkScope::People {
                    d.joined.clear();
                }
                Response::json(200, &json!({"document": self.doc_json(&s.docs[at], me.id, now)}))
            }
            (Method::Delete, ["shares"]) => {
                if role != Role::Owner {
                    return error(403, "Only the owner can share.");
                }
                let d = &mut s.docs[at];
                d.shares.clear();
                d.joined.clear();
                d.link.0 = LinkScope::People;
                Response::json(200, &self.people_json(&s.docs[at], now))
            }
            (Method::Patch, []) => {
                if !role.may_edit() {
                    return error(403, "Viewers can't rename.");
                }
                let name = match &r.body {
                    Body::Json(v) => v.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                    _ => String::new(),
                };
                if crate::documents::check_name(&name).is_err() {
                    return error(400, "Bad name.");
                }
                s.docs[at].name = name;
                Response::json(200, &json!({"document": self.doc_json(&s.docs[at], me.id, now)}))
            }
            (Method::Delete, []) => {
                if role != Role::Owner {
                    return error(403, "Only the owner can delete.");
                }
                s.docs.remove(at);
                Response { status: 204, ..Response::default() }
            }
            _ => error(404, "Not found."),
        }
    }
}
