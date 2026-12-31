//! The TuraOffice server's Canva API (`/v1/canva`) in memory, for tests here, in the engine and in
//! the window (feature `test-support`). It answers as the server does: 403 `canva_disabled` when
//! turned off, 428 `consent_required` before consent, 412 `not_connected` before the person has
//! connected ([`FakeCanva::finish_connect`] plays the browser coming back from Canva), and import
//! and export jobs that are `in_progress` for a set number of polls.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use crate::Error;
use crate::docs::{Method, Pending, Request, Response, Transport};

/// A file sent to Canva: its title, type and bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub title: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Default)]
struct State {
    enabled: bool,
    consent: bool,
    connected: bool,
    connect_started: usize,
    designs: Vec<Value>,
    /// The files each design exports to, by (design, format).
    exports: HashMap<(String, String), Vec<Vec<u8>>>,
    imported: Vec<Imported>,
    /// Export requests: (design, format, pages).
    exported: Vec<(String, String, Vec<u32>)>,
    created: Vec<(String, u32, u32)>,
    /// Polls a job answers `in_progress` before it is done.
    slow_polls: u32,
    /// Jobs: id → (polls left, the finished job).
    jobs: HashMap<String, (u32, Value)>,
    next: u64,
}

/// A shared in-memory Canva API: clones see the same state.
#[derive(Clone, Default)]
pub struct FakeCanva {
    state: Arc<Mutex<State>>,
}

fn error(status: u16, code: &str, message: &str) -> Response {
    Response::json(status, &json!({"error": code, "code": code, "message": message}))
}

/// A design as the server lists it.
pub fn design(id: &str, title: &str) -> Value {
    json!({"id": id, "title": title, "page_count": 1, "updated_at": 1_700_000_000,
           "edit_url": format!("https://www.canva.com/design/{id}/edit"), "view_url": format!("https://www.canva.com/design/{id}/view"),
           "thumbnail": {"width": 4, "height": 3, "path": format!("/v1/canva/designs/{id}/thumbnail")}})
}

/// A tiny PNG (one transparent pixel), for thumbnails and exported pictures.
pub const PIXEL_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0b, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x00, 0x02, 0x00,
    0x00, 0x05, 0x00, 0x01, 0x7a, 0x5e, 0xab, 0x3f, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn query(path: &str, key: &str) -> Option<String> {
    let q = path.split_once('?')?.1;
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| v.replace("%20", " "))
    })
}

impl FakeCanva {
    /// Canva on for the account, no consent, not connected, no designs.
    pub fn new() -> FakeCanva {
        let f = FakeCanva::default();
        f.lock().enabled = true;
        f
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Canva on (`true`) or turned off by the organisation.
    pub fn set_enabled(&self, on: bool) {
        self.lock().enabled = on;
    }

    /// Agreed and connected, as after the whole sign-in.
    pub fn ready(&self) -> &FakeCanva {
        let mut s = self.lock();
        s.consent = true;
        s.connected = true;
        drop(s);
        self
    }

    /// The browser came back from Canva: the account is connected.
    pub fn finish_connect(&self) {
        self.lock().connected = true;
    }

    /// Connect was asked for so many times.
    pub fn connect_started(&self) -> usize {
        self.lock().connect_started
    }

    pub fn connected(&self) -> bool {
        self.lock().connected
    }

    pub fn consented(&self) -> bool {
        self.lock().consent
    }

    /// Adds design `id` that exports as `format` to `files`.
    pub fn add_design(&self, id: &str, title: &str, exports: &[(&str, Vec<Vec<u8>>)]) {
        let mut s = self.lock();
        s.designs.push(design(id, title));
        for (format, files) in exports {
            s.exports.insert((id.to_string(), (*format).to_string()), files.clone());
        }
    }

    /// Jobs answer `in_progress` this many times before they are done.
    pub fn set_slow_polls(&self, n: u32) {
        self.lock().slow_polls = n;
    }

    pub fn imported(&self) -> Vec<Imported> {
        self.lock().imported.clone()
    }

    pub fn exported(&self) -> Vec<(String, String, Vec<u32>)> {
        self.lock().exported.clone()
    }

    pub fn created(&self) -> Vec<(String, u32, u32)> {
        self.lock().created.clone()
    }

    fn status(s: &State) -> Response {
        Response::json(
            200,
            &json!({"available": s.enabled, "reason": if s.enabled { Value::Null } else { json!("organisation") },
                    "message": if s.enabled { Value::Null } else { json!("Canva is turned off for everyone in your organisation.") },
                    "connected": s.connected, "consent": {"given": s.consent, "version": if s.consent { json!(1) } else { Value::Null }},
                    "notice_version": 1, "notice": "Before you connect Canva, read this. What is sent: what you choose.", "max_upload_bytes": 100 << 20}),
        )
    }

    fn job(s: &mut State, finished: Value) -> Value {
        s.next += 1;
        let id = format!("job{}", s.next);
        let mut done = finished;
        done["id"] = json!(id);
        s.jobs.insert(id.clone(), (s.slow_polls, done));
        json!({"id": id, "status": "in_progress", "designs": [], "count": 0, "files": [], "error": null})
    }

    fn poll(s: &mut State, id: &str) -> Response {
        let Some((left, done)) = s.jobs.get_mut(id) else { return error(404, "not_found", "No such job.") };
        if *left > 0 {
            *left -= 1;
            return Response::json(200, &json!({"job": {"id": id, "status": "in_progress", "designs": [], "count": 0, "error": null}}));
        }
        Response::json(200, &json!({"job": done.clone()}))
    }

    fn answer(&self, r: &Request) -> Response {
        let path = r.path.split('?').next().unwrap_or_default().to_string();
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let mut s = self.lock();
        match (r.method, parts.as_slice()) {
            (Method::Get, ["v1", "canva"]) => return Self::status(&s),
            (Method::Post, ["v1", "canva", "consent"]) => {
                let body: Value = r.body.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or(Value::Null);
                s.consent = body["accept"] == json!(true) && body["version"] == json!(1);
                if !s.consent {
                    s.connected = false;
                }
                return Self::status(&s);
            }
            (Method::Post, ["v1", "canva", "disconnect"]) => {
                s.connected = false;
                return Self::status(&s);
            }
            _ => {}
        }
        if !s.enabled {
            return error(403, "canva_disabled", "Canva is turned off for everyone in your organisation.");
        }
        if !s.consent {
            return error(428, "consent_required", "Read the Canva notice and agree to it before using Canva.");
        }
        if matches!(parts.as_slice(), ["v1", "canva", "connect"]) {
            s.connect_started += 1;
            return Response::json(200, &json!({"url": "https://www.canva.com/api/oauth/authorize?client_id=test&state=s", "expires_in": 900}));
        }
        if !s.connected {
            return error(412, "not_connected", "Your Canva account isn't connected. Connect to Canva again.");
        }
        match (r.method, parts.as_slice()) {
            (Method::Get, ["v1", "canva", "designs"]) => {
                let q = query(&r.path, "query").unwrap_or_default().to_lowercase();
                let list: Vec<Value> = s
                    .designs
                    .iter()
                    .filter(|d| q.is_empty() || d["title"].as_str().unwrap_or_default().to_lowercase().contains(&q))
                    .cloned()
                    .collect();
                Response::json(200, &json!({"designs": list, "continuation": null}))
            }
            (Method::Get, ["v1", "canva", "designs", id, "thumbnail"]) if s.designs.iter().any(|d| d["id"] == json!(id)) => {
                Response { status: 200, headers: vec![("Content-Type".into(), "image/png".into())], body: PIXEL_PNG.to_vec() }
            }
            (Method::Post, ["v1", "canva", "designs"]) => {
                let body: Value = r.body.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or(Value::Null);
                let (w, h) = (body["width"].as_u64().unwrap_or(0) as u32, body["height"].as_u64().unwrap_or(0) as u32);
                if !(40..=8000).contains(&w) || !(40..=8000).contains(&h) {
                    return error(400, "bad_request", "Canva designs are 40 to 8000 pixels on each side.");
                }
                s.created.push((body["title"].as_str().unwrap_or_default().to_string(), w, h));
                s.next += 1;
                let d = design(&format!("DNEW{}", s.next), body["title"].as_str().unwrap_or("Untitled"));
                Response::json(200, &json!({"design": d}))
            }
            (Method::Post, ["v1", "canva", "imports"]) => {
                let bytes = r.body.clone().unwrap_or_default();
                let mime = r.header_value("Content-Type").unwrap_or_default().to_string();
                let title = query(&r.path, "title").unwrap_or_default();
                s.imported.push(Imported { title: title.clone(), mime, bytes });
                s.next += 1;
                let id = format!("DIMP{}", s.next);
                s.designs.push(design(&id, &title));
                let job = Self::job(&mut s, json!({"status": "success", "designs": [design(&id, &title)], "count": 0, "error": null}));
                Response::json(200, &json!({"job": job}))
            }
            (Method::Get, ["v1", "canva", "imports", id]) | (Method::Get, ["v1", "canva", "exports", id]) => Self::poll(&mut s, id),
            (Method::Post, ["v1", "canva", "exports"]) => {
                let body: Value = r.body.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or(Value::Null);
                let design = body["design_id"].as_str().unwrap_or_default().to_string();
                let format = body["format"].as_str().unwrap_or_default().to_string();
                let pages: Vec<u32> =
                    body["pages"].as_array().map(|a| a.iter().filter_map(Value::as_u64).map(|p| p as u32).collect()).unwrap_or_default();
                s.exported.push((design.clone(), format.clone(), pages.clone()));
                let Some(files) = s.exports.get(&(design, format)).cloned() else {
                    let job = Self::job(
                        &mut s,
                        json!({"status": "failed", "count": 0, "error": {"code": "license_required", "message": "premium content"}}),
                    );
                    return Response::json(200, &json!({"job": job}));
                };
                let files: Vec<Vec<u8>> =
                    if pages.is_empty() { files } else { pages.iter().filter_map(|p| files.get(*p as usize - 1).cloned()).collect() };
                let job = Self::job(&mut s, json!({"status": "success", "count": files.len(), "error": null}));
                if let Some(id) = job["id"].as_str() {
                    s.exports.insert((format!("job:{id}"), String::new()), files);
                }
                Response::json(200, &json!({"job": job}))
            }
            (Method::Get, ["v1", "canva", "exports", id, "files", n]) => {
                let n: usize = n.parse().unwrap_or(usize::MAX);
                match s.exports.get(&(format!("job:{id}"), String::new())).and_then(|f| f.get(n)) {
                    Some(b) => Response { status: 200, headers: Vec::new(), body: b.clone() },
                    None => error(404, "not_found", "The export has no such file."),
                }
            }
            _ => error(404, "not_found", "Not found."),
        }
    }
}

impl Transport for FakeCanva {
    fn send(&self, request: Request) -> Pending<'_, Result<Response, Error>> {
        Box::pin(std::future::ready(Ok(self.answer(&request))))
    }
}
