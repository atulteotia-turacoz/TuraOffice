//! The template library API in memory, for tests here, in the engine and in the window (feature
//! `test-support`). One caller reaches it; [`FakeTemplates::set_manager`] says whether that caller
//! may publish. It follows the server's answers the app relies on: 404 for an unknown template,
//! `304` for an `If-None-Match` that matches, 403 `not_manager` for a publish by someone else. The
//! "SHA-256" it gives files is a stand-in hash.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use crate::Error;
use crate::docs::{Method, Pending, Request, Response, Transport};

struct Entry {
    meta: Value,
    bytes: Vec<u8>,
    thumbnail: Option<Vec<u8>>,
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    next: u64,
    manager: bool,
}

/// A shared in-memory template library: clones see the same templates.
#[derive(Clone, Default)]
pub struct FakeTemplates {
    state: Arc<Mutex<State>>,
    down: Arc<AtomicBool>,
    downloads: Arc<AtomicUsize>,
}

/// A stand-in for a file's SHA-256: 64 hex digits that change with the bytes.
pub fn fake_sha(bytes: &[u8]) -> String {
    let mut out = String::new();
    for seed in 0..4u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ seed;
        for b in bytes {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        out.push_str(&format!("{h:016x}"));
    }
    out
}

fn error(status: u16, code: &str, message: &str) -> Response {
    Response::json(status, &json!({"error": message, "code": code}))
}

fn query(path: &str, key: &str) -> Option<String> {
    let q = path.split_once('?')?.1;
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| decode(v))
    })
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl FakeTemplates {
    pub fn new() -> FakeTemplates {
        FakeTemplates::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The caller may publish (`true`) or not.
    pub fn set_manager(&self, on: bool) {
        self.lock().manager = on;
    }

    /// Every request fails as though the network were down (`true`), or is answered again.
    pub fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    /// File downloads answered with bytes so far (not counting "unchanged").
    pub fn downloads(&self) -> usize {
        self.downloads.load(Ordering::SeqCst)
    }

    /// Adds a TuraPPT template (as an administrator would): its id.
    pub fn add(&self, name: &str, client: &str, file_name: &str, bytes: &[u8], thumbnail: Option<&[u8]>) -> String {
        let mut s = self.lock();
        s.next += 1;
        let id = format!("tpl{:019}", s.next);
        let meta = json!({
            "id": id, "app": "turappt", "name": name, "client": client, "category": "", "description": "",
            "file_name": file_name, "kind": if file_name.ends_with(".potx") { "template" } else { "document" },
            "macro_enabled": false, "version": 1, "size": bytes.len(), "sha256": fake_sha(bytes),
            "thumbnail_sha256": thumbnail.map(fake_sha), "visibility": "org", "created_at": 0, "updated_at": 0,
        });
        s.entries.push(Entry { meta, bytes: bytes.to_vec(), thumbnail: thumbnail.map(<[u8]>::to_vec) });
        id
    }

    /// Replaces template `id`'s file with `bytes` (a new version).
    pub fn replace(&self, id: &str, bytes: &[u8]) {
        let mut s = self.lock();
        if let Some(e) = s.entries.iter_mut().find(|e| e.meta["id"] == json!(id)) {
            let version = e.meta["version"].as_u64().unwrap_or(1) + 1;
            e.meta["version"] = json!(version);
            e.meta["sha256"] = json!(fake_sha(bytes));
            e.meta["size"] = json!(bytes.len());
            e.bytes = bytes.to_vec();
        }
    }

    /// Template `id`'s description, file and thumbnail as stored.
    pub fn stored(&self, id: &str) -> Option<(Value, Vec<u8>, Option<Vec<u8>>)> {
        let s = self.lock();
        s.entries.iter().find(|e| e.meta["id"] == json!(id)).map(|e| (e.meta.clone(), e.bytes.clone(), e.thumbnail.clone()))
    }

    /// The ids of every stored template, oldest first.
    pub fn ids(&self) -> Vec<String> {
        self.lock().entries.iter().filter_map(|e| e.meta["id"].as_str().map(str::to_string)).collect()
    }

    fn answer(&self, r: &Request) -> Response {
        let path = r.path.split('?').next().unwrap_or_default().to_string();
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        match (r.method, parts.as_slice()) {
            (Method::Get, ["v1", "templates"]) => self.list(),
            (Method::Post, ["v1", "templates"]) => self.publish(r),
            (m, ["v1", "templates", id, rest @ ..]) => self.on_template(m, id, rest, r),
            _ => error(404, "not_found", "Not found."),
        }
    }

    fn list(&self) -> Response {
        let s = self.lock();
        let mut templates: Vec<Value> = s.entries.iter().map(|e| e.meta.clone()).collect();
        templates.sort_by_key(|t| (t["client"].as_str().unwrap_or_default().to_lowercase(), t["name"].as_str().unwrap_or_default().to_lowercase()));
        let mut clients: Vec<String> = templates.iter().filter_map(|t| t["client"].as_str()).filter(|c| !c.is_empty()).map(str::to_string).collect();
        clients.dedup();
        Response::json(200, &json!({"templates": templates, "clients": clients, "can_manage": s.manager, "allow_macros": false, "max_mb": 100}))
    }

    fn publish(&self, r: &Request) -> Response {
        if !self.lock().manager {
            return error(403, "not_manager", "Only template managers and superadmins can add templates.");
        }
        let Some(bytes) = r.body.clone().filter(|b| !b.is_empty()) else { return error(400, "invalid", "The file is empty.") };
        let name = query(&r.path, "name").unwrap_or_default();
        if name.trim().is_empty() {
            return error(400, "invalid", "The template needs a name.");
        }
        let file_name = query(&r.path, "file_name").unwrap_or_else(|| format!("{name}.potx"));
        let id = self.add(&name, &query(&r.path, "client").unwrap_or_default(), &file_name, &bytes, None);
        let mut s = self.lock();
        let Some(e) = s.entries.iter_mut().find(|e| e.meta["id"] == json!(id)) else { return error(500, "server", "Lost.") };
        e.meta["category"] = json!(query(&r.path, "category").unwrap_or_default());
        e.meta["description"] = json!(query(&r.path, "description").unwrap_or_default());
        e.meta["visibility"] = json!(query(&r.path, "visibility").unwrap_or_else(|| "org".into()));
        Response::json(201, &json!({"template": e.meta}))
    }

    fn on_template(&self, m: Method, id: &str, rest: &[&str], r: &Request) -> Response {
        let manager = self.lock().manager;
        let mut s = self.lock();
        let Some(e) = s.entries.iter_mut().find(|e| e.meta["id"] == json!(id)) else { return error(404, "not_found", "No such template.") };
        match (m, rest) {
            (Method::Get, []) => Response::json(200, &json!({"template": e.meta})),
            (Method::Get, ["file"]) => {
                let sha = format!("\"{}\"", e.meta["sha256"].as_str().unwrap_or_default());
                if r.header_value("If-None-Match") == Some(sha.as_str()) {
                    return Response { status: 304, headers: Vec::new(), body: Vec::new() };
                }
                self.downloads.fetch_add(1, Ordering::SeqCst);
                Response { status: 200, headers: vec![("ETag".into(), sha)], body: e.bytes.clone() }
            }
            (Method::Get, ["thumbnail"]) => match &e.thumbnail {
                Some(png) => Response { status: 200, headers: vec![("Content-Type".into(), "image/png".into())], body: png.clone() },
                None => error(404, "not_found", "No thumbnail."),
            },
            (Method::Put, ["thumbnail"]) if manager => {
                let png = r.body.clone().unwrap_or_default();
                e.meta["thumbnail_sha256"] = json!(fake_sha(&png));
                e.thumbnail = Some(png);
                Response::json(200, &json!({"template": e.meta}))
            }
            (Method::Put, ["thumbnail"]) => error(403, "not_manager", "Only template managers can change templates."),
            _ => error(404, "not_found", "Not found."),
        }
    }
}

impl Transport for FakeTemplates {
    fn send(&self, request: Request) -> Pending<'_, Result<Response, Error>> {
        let answer = if self.down.load(Ordering::SeqCst) { Err(Error::Unreachable("down".into())) } else { Ok(self.answer(&request)) };
        Box::pin(std::future::ready(answer))
    }
}
