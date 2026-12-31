//! The template library API in memory, for tests here and in the engine and the window (feature
//! `test-support`). It follows the server's rules that the apps see: managers (administrators
//! and the accounts made managers here) publish; everyone who may use the app lists the
//! templates shared with the organisation or with them; a template the caller can't see is 404.
//! Accounts and sessions are a [`FakeApi`]'s. The "SHA-256" it gives files is a stand-in hash.

use std::future::ready;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use crate::documents::{Body, DocError, Method, Reply, Request, Response, Transport, percent_decode};
use crate::fake::FakeApi;
use crate::{Api as _, Token, User};

struct Entry {
    meta: Value,
    bytes: Vec<u8>,
    thumbnail: Option<Vec<u8>>,
    /// Who may see a `people` template.
    people: Vec<String>,
}

/// A template being added.
struct NewEntry<'a> {
    app: &'a str,
    name: &'a str,
    client: &'a str,
    category: &'a str,
    description: &'a str,
    file_name: &'a str,
    bytes: Vec<u8>,
    visibility: &'a str,
    people: Vec<String>,
    thumbnail: Option<Vec<u8>>,
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    managers: Vec<String>,
    next: u64,
}

/// A shared in-memory template library: clones see the same templates.
#[derive(Clone)]
pub struct FakeTemplates {
    api: FakeApi,
    state: Arc<Mutex<State>>,
    down: Arc<AtomicBool>,
    downloads: Arc<AtomicUsize>,
}

/// The fake library as one caller reaches it.
pub struct FakeTemplatesTransport {
    server: FakeTemplates,
    token: Option<Token>,
}

impl Transport for FakeTemplatesTransport {
    fn send(&self, request: Request) -> Reply<'_> {
        Box::pin(ready(self.server.answer(self.token.as_ref(), &request)))
    }
}

fn error(status: u16, code: Option<&str>, message: &str) -> Response {
    let mut v = json!({"error": message});
    if let Some(c) = code {
        v["code"] = json!(c);
    }
    Response::json(status, &v)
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

fn extension_ok(app: &str, file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    let exts: &[&str] = match app {
        "turaword" => &[".dotx", ".docx", ".dotm", ".docm"],
        "turappt" => &[".potx", ".pptx", ".potm", ".pptm"],
        "turaexcel" => &[".xltx", ".xlsx", ".xltm", ".xlsm"],
        _ => &[],
    };
    exts.iter().any(|e| lower.ends_with(e))
}

impl FakeTemplates {
    /// A library whose accounts and sessions are `api`'s.
    pub fn new(api: FakeApi) -> FakeTemplates {
        FakeTemplates {
            api,
            state: Arc::new(Mutex::new(State::default())),
            down: Arc::new(AtomicBool::new(false)),
            downloads: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// The library as the account whose session is `token` reaches it.
    pub fn transport(&self, token: Option<Token>) -> FakeTemplatesTransport {
        FakeTemplatesTransport { server: self.clone(), token }
    }

    /// Every request fails as though the network were down (`true`), or is answered again.
    pub fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    /// Makes the account `email` a template manager.
    pub fn add_manager(&self, email: &str) {
        self.lock().managers.push(email.to_ascii_lowercase());
    }

    /// File downloads answered with bytes so far (not counting "unchanged").
    pub fn downloads(&self) -> usize {
        self.downloads.load(Ordering::SeqCst)
    }

    /// Adds a template shared with the organisation, as an administrator would upload it; returns its id.
    pub fn add(&self, app: &str, name: &str, client: &str, file_name: &str, bytes: &[u8], thumbnail: Option<&[u8]>) -> String {
        self.insert(NewEntry {
            app,
            name,
            client,
            category: "",
            description: "",
            file_name,
            bytes: bytes.to_vec(),
            visibility: "org",
            people: Vec::new(),
            thumbnail: thumbnail.map(<[u8]>::to_vec),
        })
    }

    /// Replaces template `id`'s file (its version goes up).
    pub fn replace(&self, id: &str, bytes: &[u8]) {
        let mut s = self.lock();
        if let Some(e) = s.entries.iter_mut().find(|e| e.meta["id"] == json!(id)) {
            e.meta["sha256"] = json!(fake_sha(bytes));
            e.meta["size"] = json!(bytes.len());
            e.meta["version"] = json!(e.meta["version"].as_u64().unwrap_or(1) + 1);
            e.bytes = bytes.to_vec();
        }
    }

    /// The bytes and thumbnail of template `id`, as stored.
    pub fn stored(&self, id: &str) -> Option<(Value, Vec<u8>, Option<Vec<u8>>)> {
        self.lock().entries.iter().find(|e| e.meta["id"] == json!(id)).map(|e| (e.meta.clone(), e.bytes.clone(), e.thumbnail.clone()))
    }

    fn insert(&self, n: NewEntry) -> String {
        let NewEntry { app, name, client, category, description, file_name, bytes, visibility, people, thumbnail } = n;
        let mut s = self.lock();
        s.next += 1;
        let id = format!("tpl{:019}", s.next);
        let kind =
            if file_name.to_ascii_lowercase().contains(".dot") || file_name.to_ascii_lowercase().contains(".pot") { "template" } else { "document" };
        let meta = json!({
            "id": id, "app": app, "name": name, "client": client, "category": category, "description": description,
            "file_name": file_name, "kind": kind, "macro_enabled": file_name.to_ascii_lowercase().ends_with('m'), "version": 1,
            "size": bytes.len(), "sha256": fake_sha(&bytes), "thumbnail_sha256": thumbnail.as_deref().map(fake_sha),
            "visibility": visibility, "people": [], "created_at": 1_800_000_000, "updated_at": 1_800_000_000,
            "file_url": format!("/v1/templates/{id}/file"),
            "thumbnail_url": thumbnail.as_ref().map(|_| format!("/v1/templates/{id}/thumbnail")),
        });
        s.entries.push(Entry { meta, bytes, thumbnail, people });
        id
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_manager(&self, me: &User) -> bool {
        let s = self.lock();
        self.is_manager_locked(&s, me)
    }

    fn answer(&self, token: Option<&Token>, r: &Request) -> Result<Response, DocError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(DocError::Offline("the fake library is down".into()));
        }
        let Some(me) = token.and_then(|t| self.api.me(t).ok()) else { return Ok(error(401, None, "Sign in first.")) };
        let parts: Vec<&str> = r.route().trim_start_matches('/').split('/').collect();
        Ok(match (r.method, parts.as_slice()) {
            (Method::Get, ["v1", "templates"]) => self.list(&me, r),
            (Method::Post, ["v1", "templates"]) => self.publish(&me, r),
            (m, ["v1", "templates", id, rest @ ..]) => self.on_template(&me, m, &percent_decode(id), rest, r),
            _ => error(404, None, "Not found."),
        })
    }

    fn list(&self, me: &User, r: &Request) -> Response {
        let app = r.query("app").unwrap_or_default();
        let client = r.query("client").map(|c| c.to_lowercase());
        let q = r.query("q").map(|q| q.to_lowercase());
        let manager = self.is_manager(me);
        let s = self.lock();
        let visible: Vec<&Entry> = s.entries.iter().filter(|e| e.meta["app"] == json!(app)).filter(|e| self.sees_locked(me, e, manager)).collect();
        let mut clients: Vec<String> =
            visible.iter().filter_map(|e| e.meta["client"].as_str()).filter(|c| !c.is_empty()).map(str::to_string).collect();
        clients.sort();
        clients.dedup();
        let field = |e: &Entry, k: &str| e.meta[k].as_str().unwrap_or("").to_lowercase();
        let mut templates: Vec<&Entry> = visible
            .into_iter()
            .filter(|e| client.as_ref().is_none_or(|c| &field(e, "client") == c))
            .filter(|e| q.as_ref().is_none_or(|q| ["name", "client", "category", "description"].iter().any(|k| field(e, k).contains(q.as_str()))))
            .collect();
        templates.sort_by_key(|e| (field(e, "client"), field(e, "name")));
        Response::json(
            200,
            &json!({"templates": templates.iter().map(|e| e.meta.clone()).collect::<Vec<_>>(), "clients": clients, "can_manage": manager, "allow_macros": false, "max_mb": 100}),
        )
    }

    /// [`FakeTemplates::sees`] with the state already locked.
    fn sees_locked(&self, me: &User, e: &Entry, manager: bool) -> bool {
        let app = e.meta["app"].as_str().unwrap_or("");
        me.may_use(app) && (manager || e.meta["visibility"] == json!("org") || e.people.contains(&me.email.to_ascii_lowercase()))
    }

    fn publish(&self, me: &User, r: &Request) -> Response {
        if !self.is_manager(me) {
            return error(403, Some("not_manager"), "Only template managers can publish templates.");
        }
        let q = |k: &str| r.query(k).unwrap_or_default();
        let (app, name, file_name) = (q("app"), q("name"), q("file_name"));
        if !me.may_use(&app) {
            return error(403, Some("no_app_access"), "Your account can't use this app.");
        }
        if name.trim().is_empty() || name.chars().count() > 200 {
            return error(400, None, "Give the template a name of 1-200 characters.");
        }
        let Body::Bytes(bytes) = &r.body else { return error(400, Some("bad_type"), "Send the template's file.") };
        if !extension_ok(&app, &file_name) || !bytes.starts_with(b"PK") {
            return error(400, Some("bad_type"), "That isn't a template or document of this app.");
        }
        if file_name.to_ascii_lowercase().ends_with('m') {
            return error(400, Some("macro_off"), "Macro-enabled templates aren't allowed.");
        }
        let visibility = q("visibility");
        let visibility = if visibility == "people" { "people" } else { "org" };
        let people: Vec<String> = q("people").split(',').map(|p| p.trim().to_ascii_lowercase()).filter(|p| !p.is_empty()).collect();
        let (client, category, description) = (q("client"), q("category"), q("description"));
        let id = self.insert(NewEntry {
            app: &app,
            name: name.trim(),
            client: client.trim(),
            category: category.trim(),
            description: description.trim(),
            file_name: file_name.trim(),
            bytes: bytes.clone(),
            visibility,
            people,
            thumbnail: None,
        });
        let meta = self.stored(&id).map(|(m, _, _)| m).unwrap_or_default();
        Response::json(201, &json!({"template": meta}))
    }

    fn on_template(&self, me: &User, m: Method, id: &str, rest: &[&str], r: &Request) -> Response {
        let manager = self.is_manager(me);
        let visible = self.lock().entries.iter().find(|e| e.meta["id"] == json!(id)).map(|e| self.sees_locked(me, e, manager));
        if visible != Some(true) {
            return error(404, None, "No such template.");
        }
        let mut s = self.lock();
        let Some(e) = s.entries.iter_mut().find(|e| e.meta["id"] == json!(id)) else { return error(404, None, "No such template.") };
        match (m, rest) {
            (Method::Get, []) => Response::json(200, &json!({"template": e.meta})),
            (Method::Get, ["file"]) => {
                let sha = e.meta["sha256"].as_str().unwrap_or("").to_string();
                if r.header_value("If-None-Match").is_some_and(|v| v.trim_matches('"') == sha) {
                    return Response { status: 304, headers: Vec::new(), body: Vec::new() };
                }
                self.downloads.fetch_add(1, Ordering::SeqCst);
                Response { status: 200, headers: vec![("ETag".into(), format!("\"{sha}\""))], body: e.bytes.clone() }
            }
            (Method::Get, ["thumbnail"]) => match &e.thumbnail {
                Some(png) => Response { status: 200, headers: vec![("Content-Type".into(), "image/png".into())], body: png.clone() },
                None => error(404, None, "No thumbnail."),
            },
            (Method::Put, ["thumbnail"]) => {
                if !manager {
                    return error(403, Some("not_manager"), "Only template managers can change templates.");
                }
                let Body::Bytes(png) = &r.body else { return error(400, None, "Send a PNG.") };
                if !png.starts_with(b"\x89PNG") {
                    return error(400, None, "A thumbnail is a PNG.");
                }
                e.meta["thumbnail_sha256"] = json!(fake_sha(png));
                e.meta["thumbnail_url"] = json!(format!("/v1/templates/{id}/thumbnail"));
                e.thumbnail = Some(png.clone());
                Response::json(200, &json!({"template": e.meta}))
            }
            _ => error(404, None, "Not found."),
        }
    }

    fn is_manager_locked(&self, s: &State, me: &User) -> bool {
        me.is_admin || me.role == "superadmin" || s.managers.contains(&me.email.to_ascii_lowercase())
    }
}
