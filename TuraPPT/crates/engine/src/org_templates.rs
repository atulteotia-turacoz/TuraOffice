//! The organisation's template library on the TuraOffice server (`docs/templates.md` at the
//! repository root), for the `templates.org.*` commands (`cmd::org_templates`).
//!
//! File › New lists the TuraPPT templates the account may use, grouped by client, with their
//! thumbnails; choosing one downloads it and starts a new untitled presentation from it, so the
//! template itself is never saved over. Template managers publish the active presentation as a
//! template (with a thumbnail of its first slide).
//!
//! The host sets an offline cache folder ([`OrgTemplates::set_cache_dir`]; never a path a command
//! names): the last list, the thumbnails and every template opened are kept there by id and
//! SHA-256, so the list and those templates still work without the server, and a template whose
//! SHA-256 hasn't changed is not downloaded again (`If-None-Match`).
//!
//! As with [`crate::cloud`], requests run off the UI thread in the window and the browser and
//! their results wait for the next `templates.org.tick`; elsewhere they finish before the command
//! returns.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use turappt_account::docs::{self, DocError, Transport};
use turappt_account::templates::{Download, Library, Publish, Template, Templates};

use crate::{EngineError, Result, Session};

pub use crate::cloud::{Notify, TransportFactory};

/// The list kept in the cache folder.
const LIBRARY_FILE: &str = "library.json";
/// The most events kept between two ticks.
const MAX_EVENTS: usize = 50;

/// A request to the library.
pub(crate) enum Job {
    /// The list, then the thumbnails.
    List,
    /// Template `id`'s file; `have` is the SHA-256 of the cached copy.
    Fetch {
        id: String,
        name: String,
        have: Option<String>,
    },
    Publish {
        meta: Box<Publish>,
        bytes: Vec<u8>,
        thumbnail: Option<Vec<u8>>,
    },
}

impl Job {
    fn name(&self) -> &'static str {
        match self {
            Job::List => "list",
            Job::Fetch { .. } => "open",
            Job::Publish { .. } => "publish",
        }
    }
}

/// What a request found.
pub(crate) enum Done {
    Listed(std::result::Result<(Library, Vec<(String, Vec<u8>)>), DocError>),
    Fetched { id: String, name: String, result: std::result::Result<Download, DocError> },
    Published(std::result::Result<Template, DocError>),
}

/// The session's view of the template library.
#[derive(Default)]
pub struct OrgTemplates {
    factory: Option<TransportFactory>,
    background: Option<Notify>,
    cache: Option<PathBuf>,
    library: Option<Library>,
    /// The list came from the cache because the server couldn't be reached.
    offline: bool,
    thumbnails: HashMap<String, Arc<Vec<u8>>>,
    busy: Vec<&'static str>,
    error: Option<String>,
    inbox: Arc<Mutex<Vec<Done>>>,
    events: Vec<Value>,
    /// Goes up whenever the list or the thumbnails change (the window's pictures follow it).
    revision: u64,
}

impl OrgTemplates {
    /// Requests go through `factory` (tests); `None` is the signed-in account's server.
    pub fn set_transport(&mut self, factory: Option<TransportFactory>) {
        self.factory = factory;
    }

    /// Requests run off the UI thread and call `notify` when done (`Some`: the window).
    pub fn set_background(&mut self, notify: Option<Notify>) {
        self.background = notify;
    }

    /// The offline cache folder (the host's; `None`: no cache).
    pub fn set_cache_dir(&mut self, dir: Option<PathBuf>) {
        self.cache = dir;
    }

    /// The last list, from the server or (offline) the cache.
    pub fn library(&self) -> Option<&Library> {
        self.library.as_ref()
    }

    pub fn offline(&self) -> bool {
        self.offline
    }

    /// Template `id`'s thumbnail (PNG bytes), when known.
    pub fn thumbnail(&self, id: &str) -> Option<Arc<Vec<u8>>> {
        self.thumbnails.get(id).cloned()
    }

    pub fn busy(&self, name: Option<&str>) -> bool {
        match name {
            Some(n) => self.busy.contains(&n),
            None => !self.busy.is_empty(),
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Finished requests wait for `templates.org.tick`.
    pub fn wants_tick(&self) -> bool {
        !self.inbox.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
    }

    fn cached(&self, name: &str) -> Option<PathBuf> {
        self.cache.as_ref().map(|d| d.join(name))
    }

    /// The cached file of template `id` (any version): (its SHA-256, the path).
    fn cached_file(&self, id: &str) -> Option<(String, PathBuf)> {
        let dir = self.cache.as_ref()?;
        let prefix = format!("{id}.");
        std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let rest = name.strip_prefix(&prefix)?;
            let (sha, ext) = rest.split_once('.')?;
            matches!(ext, "potx" | "pptx" | "potm" | "pptm").then(|| (sha.to_string(), e.path()))
        })
    }

    fn load_cached_library(&mut self) -> bool {
        let Some(path) = self.cached(LIBRARY_FILE) else { return false };
        let Some(lib) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Library>(&b).ok()) else { return false };
        for t in &lib.templates {
            if let Some(sha) = &t.thumbnail_sha256
                && let Some(png) = self.cached(&format!("{}.{sha}.png", t.id)).and_then(|p| std::fs::read(p).ok())
            {
                self.thumbnails.insert(t.id.clone(), Arc::new(png));
            }
        }
        self.library = Some(lib);
        self.revision += 1;
        true
    }

    /// Writes `bytes` to cache file `name` (a temporary file renamed into place); a cache that
    /// can't be written only costs a later download.
    fn store(&self, name: &str, bytes: &[u8]) {
        let Some(dir) = &self.cache else { return };
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let tmp = dir.join(format!(".{name}.part"));
        if std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, dir.join(name))).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Removes cache files of template `id` other than `keep`, and of templates no longer listed.
    fn prune(&self, lib: &Library) {
        let Some(dir) = &self.cache else { return };
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let keep: Vec<String> = lib
            .templates
            .iter()
            .flat_map(|t| {
                let mut v = vec![format!("{}.{}.", t.id, t.sha256)];
                if let Some(sha) = &t.thumbnail_sha256 {
                    v.push(format!("{}.{sha}.png", t.id));
                }
                v
            })
            .collect();
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == LIBRARY_FILE || name.starts_with('.') {
                continue;
            }
            if !keep.iter().any(|k| name.starts_with(k.as_str())) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    fn event(&mut self, v: Value) {
        if self.events.len() >= MAX_EVENTS {
            self.events.remove(0);
        }
        self.events.push(v);
    }

    fn settle(&mut self, name: &'static str) {
        if let Some(i) = self.busy.iter().position(|b| *b == name) {
            self.busy.remove(i);
        }
    }

    /// What the window shows: the list, grouped by client.
    pub fn status(&self) -> Value {
        let templates: Vec<Value> = self
            .library
            .as_ref()
            .map(|l| {
                l.templates
                    .iter()
                    .map(|t| {
                        json!({
                            "id": t.id, "name": t.name, "client": t.client, "category": t.category,
                            "description": t.description, "fileName": t.file_name, "kind": t.kind,
                            "version": t.version, "size": t.size, "thumbnail": self.thumbnails.contains_key(&t.id),
                            "cached": self.cached_file(&t.id).is_some_and(|(sha, _)| sha == t.sha256),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        json!({
            "loaded": self.library.is_some(),
            "templates": templates,
            "clients": self.library.as_ref().map(|l| l.clients.clone()).unwrap_or_default(),
            "canManage": self.library.as_ref().is_some_and(|l| l.can_manage),
            "offline": self.offline,
            "busy": self.busy,
            "error": self.error,
        })
    }
}

fn transport(s: &Session) -> std::result::Result<Arc<dyn Transport>, DocError> {
    match &s.org_templates.factory {
        Some(f) => Ok(f()),
        None => crate::cloud::transport(s),
    }
}

async fn perform(t: Templates, job: Job) -> Done {
    match job {
        Job::List => {
            let result = async {
                let lib = t.list().await?;
                let mut pictures = Vec::new();
                for tpl in &lib.templates {
                    if tpl.thumbnail_sha256.is_some()
                        && let Ok(Some(png)) = t.thumbnail(&tpl.id).await
                    {
                        pictures.push((tpl.id.clone(), png));
                    }
                }
                Ok((lib, pictures))
            }
            .await;
            Done::Listed(result)
        }
        Job::Fetch { id, name, have } => {
            let result = t.file(&id, have.as_deref()).await;
            Done::Fetched { id, name, result }
        }
        Job::Publish { meta, bytes, thumbnail } => {
            let result = async {
                let made = t.publish(&meta, bytes).await?;
                match thumbnail {
                    Some(png) => t.set_thumbnail(&made.id, png).await,
                    None => Ok(made),
                }
            }
            .await;
            Done::Published(result)
        }
    }
}

/// Starts `job`: off the UI thread in the window and the browser (`{started: true}`), else now.
pub(crate) fn start(s: &mut Session, job: Job) -> Result<Value> {
    let name = job.name();
    let transport = match transport(s) {
        Ok(t) => t,
        Err(e) => return offline_fallback(s, job, e),
    };
    s.org_templates.busy.push(name);
    s.org_templates.error = None;
    let background = s.org_templates.background.clone();
    if background.is_some() || cfg!(target_arch = "wasm32") {
        let inbox = s.org_templates.inbox.clone();
        let spawned = docs::spawn(move || {
            Box::pin(async move {
                let done = perform(Templates::new(transport), job).await;
                inbox.lock().unwrap_or_else(PoisonError::into_inner).push(done);
                if let Some(notify) = background {
                    notify();
                }
            })
        });
        if let Err(e) = spawned {
            s.org_templates.settle(name);
            return Err(EngineError::Other(format!("Couldn't start the request: {e}")));
        }
        return Ok(json!({"started": true}));
    }
    let done = docs::block_on(perform(Templates::new(transport), job));
    apply(s, done)
}

/// Signed out or no server: the list and opened templates still come from the cache.
fn offline_fallback(s: &mut Session, job: Job, e: DocError) -> Result<Value> {
    match job {
        Job::List if s.org_templates.load_cached_library() => {
            s.org_templates.offline = true;
            Ok(s.org_templates.status())
        }
        Job::Fetch { id, name, .. } => match s.org_templates.cached_file(&id) {
            Some((_, path)) => open_cached(s, &id, &name, &path),
            None => Err(EngineError::Other(e.to_string())),
        },
        _ => Err(EngineError::Other(e.to_string())),
    }
}

fn open_cached(s: &mut Session, id: &str, name: &str, path: &Path) -> Result<Value> {
    let bytes = std::fs::read(path).map_err(|e| EngineError::Other(format!("The saved copy of the template can't be read: {e}")))?;
    new_from_template(s, id, name, &bytes, true)
}

/// A new untitled presentation from template bytes.
fn new_from_template(s: &mut Session, id: &str, name: &str, bytes: &[u8], from_cache: bool) -> Result<Value> {
    let mut out = crate::cmd::file::new_from_bytes(s, name, bytes)?;
    out["template"] = json!(id);
    out["fromCache"] = json!(from_cache);
    let ev = json!({"kind": "opened", "template": id, "document": out["document"].clone()});
    s.org_templates.event(ev);
    Ok(out)
}

/// The cache file name of template `t`'s file.
fn file_name_for(t: &Template) -> String {
    let ext = t.file_name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).filter(|e| matches!(e.as_str(), "potx" | "pptx" | "potm" | "pptm"));
    format!("{}.{}.{}", t.id, t.sha256, ext.unwrap_or_else(|| "potx".into()))
}

/// Puts what a request found into the session; its result for a caller that waited.
pub(crate) fn apply(s: &mut Session, done: Done) -> Result<Value> {
    match done {
        Done::Listed(result) => {
            s.org_templates.settle("list");
            match result {
                Ok((lib, pictures)) => {
                    let o = &mut s.org_templates;
                    o.offline = false;
                    o.thumbnails.retain(|id, _| lib.templates.iter().any(|t| &t.id == id));
                    for (id, png) in pictures {
                        if let Some(sha) = lib.templates.iter().find(|t| t.id == id).and_then(|t| t.thumbnail_sha256.clone()) {
                            o.store(&format!("{id}.{sha}.png"), &png);
                        }
                        o.thumbnails.insert(id, Arc::new(png));
                    }
                    if let Ok(json) = serde_json::to_vec(&lib) {
                        o.store(LIBRARY_FILE, &json);
                    }
                    o.prune(&lib);
                    o.library = Some(lib);
                    o.revision += 1;
                    o.event(json!({"kind": "listed"}));
                    Ok(o.status())
                }
                Err(e) if e.is_offline() && s.org_templates.load_cached_library() => {
                    s.org_templates.offline = true;
                    s.org_templates.event(json!({"kind": "listed", "offline": true}));
                    Ok(s.org_templates.status())
                }
                Err(e) => fail(s, "list", &e),
            }
        }
        Done::Fetched { id, name, result } => {
            s.org_templates.settle("open");
            let listed = s.org_templates.library.as_ref().and_then(|l| l.templates.iter().find(|t| t.id == id).cloned());
            match result {
                Ok(Download::Bytes(bytes)) => {
                    // Kept under the SHA-256 the list gave; a list that has since changed is
                    // fixed on the next refresh (the stale copy no longer matches).
                    if let Some(t) = &listed {
                        s.org_templates.store(&file_name_for(t), &bytes);
                    }
                    new_from_template(s, &id, &name, &bytes, false)
                }
                // Unchanged, or the server can't be reached: the copy kept here. A refusal (the
                // template was removed or is no longer shared) never falls back to it.
                Ok(Download::Unchanged) => match s.org_templates.cached_file(&id) {
                    Some((_, path)) => open_cached(s, &id, &name, &path),
                    None => fail(s, "open", &DocError::Invalid("The saved copy of the template is missing. Try again.".into())),
                },
                Err(e) if e.is_offline() => match s.org_templates.cached_file(&id) {
                    Some((_, path)) => open_cached(s, &id, &name, &path),
                    None => fail(s, "open", &e),
                },
                Err(e) => fail(s, "open", &e),
            }
        }
        Done::Published(result) => {
            s.org_templates.settle("publish");
            match result {
                Ok(t) => {
                    s.org_templates.event(json!({"kind": "published", "template": t.id, "name": t.name}));
                    // The new template shows on the next list.
                    s.org_templates.library = None;
                    Ok(json!({"published": true, "template": {"id": t.id, "name": t.name, "client": t.client, "version": t.version}}))
                }
                Err(e) => fail(s, "publish", &e),
            }
        }
    }
}

fn fail(s: &mut Session, op: &str, e: &DocError) -> Result<Value> {
    let message = e.to_string();
    log::info!("templates: {op} failed: {}", e.kind());
    s.org_templates.error = Some(message.clone());
    s.org_templates.event(json!({"kind": "failed", "op": op, "message": message, "errorKind": e.kind()}));
    Err(EngineError::Other(message))
}

/// `templates.org.tick`: applies finished requests; the events since the last tick.
pub(crate) fn tick(s: &mut Session) -> Result<Value> {
    let done: Vec<Done> = std::mem::take(&mut *s.org_templates.inbox.lock().unwrap_or_else(PoisonError::into_inner));
    for d in done {
        // A failure is already an event.
        let _ = apply(s, d);
    }
    let events = std::mem::take(&mut s.org_templates.events);
    Ok(json!({"events": events, "busy": s.org_templates.busy}))
}

/// The template the list names `id`, for a download.
pub(crate) fn fetch_job(s: &Session, id: &str) -> Job {
    let o = &s.org_templates;
    let listed = o.library.as_ref().and_then(|l| l.templates.iter().find(|t| t.id == id));
    let name = listed.map(|t| t.name.clone()).unwrap_or_default();
    let have = o.cached_file(id).map(|(sha, _)| sha);
    Job::Fetch { id: id.to_string(), name, have }
}
