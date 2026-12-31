//! File › New › Organisation: the organisation's template library on the TuraOffice server
//! (`/v1/templates`, [`turaword_account::templates`]): the Word templates an administrator or
//! template manager uploaded, listed by client with search and thumbnails, opened as new
//! documents ("New from template"), and for template managers, Publish to organisation
//! templates.
//!
//! Requests travel as the server documents' do ([`crate::server_docs`]): the same transport and
//! sign-in, on a thread of their own in the window (answers wait in the [`Hub`]'s inbox until
//! [`poll`] applies them), to their end before the command returns in the CLI, MCP and tests.
//!
//! Offline: with a cache folder ([`set_cache_dir`], the window gives the app's), the last list,
//! the thumbnails and each template opened are kept there, a file under its id and SHA-256, so the
//! gallery still shows and a template opened before opens again without the network. A cached
//! file whose SHA-256 is no longer the list's is stale and is downloaded again. Templates are
//! client material: they live only in that cache, never in the app.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use turaword_account::documents::{DocError, Transport};
use turaword_account::templates::{Client, Download, Library, Publish, Template};

use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// The app id the library files TuraWord's templates under.
pub const APP: &str = turaword_account::APP_ID;
/// Most thumbnails fetched with one list.
const MAX_THUMBNAILS: usize = 200;
/// Largest cached list read back, in bytes.
const MAX_LIST_FILE: u64 = 16 << 20;
/// Largest cached template read back, in bytes.
const MAX_TEMPLATE_FILE: u64 = 200 << 20;
/// Largest cached thumbnail read back.
const MAX_THUMB_FILE: u64 = 4 << 20;
/// The page-1 picture's scale when publishing (1 = 72 dpi).
const THUMB_SCALE: f32 = 0.5;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("file.orgTemplates", "Organisation Templates", "File › New", list)
            .params(r#"{"client"?: string (only this client's), "q"?: string (search name, client, category, description), "refresh"?: bool (ask the server again)} → {"templates": [{"id", "name", "client", "category", "description", "fileName", "kind", "version", "thumbnail": bool, "cached": bool}], "clients": [string], "canManage": bool, "offline": bool (the list is the cached one), "busy": bool, "error": string|null, "notice": string|null}"#)
            .pure(),
        CommandSpec::new("file.newFromOrgTemplate", "New from Organisation Template", "File › New", new_from)
            .params(r#"{"id": string (a template of the last list)} → a new, untitled document from the template (downloaded, or the cached copy when it is current or the server can't be reached), attached to it; in the window it opens when the download arrives"#)
            .pure(),
        CommandSpec::new("file.publishTemplate", "Publish to Organisation Templates", "File › Share", publish)
            .params(r#"{"name": string, "client"?: string, "category"?: string, "description"?: string, "people"?: [email] (only these people; default: everyone in the organisation who uses TuraWord), "thumbnail"?: bool (default true: a picture of page 1)} → uploads the active document as a .dotx template (template managers); the answer is file.orgTemplates's, with the new template listed"#)
            .pure(),
    ]
}

/// What a request brought back.
enum Outcome {
    Listed { library: Library, thumbs: Vec<(String, String, Vec<u8>)> },
    Downloaded { template: Box<Template>, bytes: Vec<u8>, offline: bool },
    Published { template: Box<Template>, thumbnail: Option<Vec<u8>> },
}

struct Arrival {
    name: &'static str,
    result: Result<Outcome, DocError>,
}

/// The library as the session knows it.
#[derive(Default)]
pub struct Hub {
    inbox: Arc<Mutex<Vec<Arrival>>>,
    running: Vec<&'static str>,
    library: Option<Library>,
    /// The list shown came from the cache: the server couldn't be reached.
    offline: bool,
    error: Option<String>,
    notice: Option<String>,
    cache_dir: Option<PathBuf>,
    /// Thumbnails by template id: (its SHA-256, PNG bytes).
    thumbs: HashMap<String, (String, Arc<Vec<u8>>)>,
}

/// Keep the list, thumbnails and opened templates in `dir` for offline use (`None`: keep nothing).
pub fn set_cache_dir(s: &mut Session, dir: Option<PathBuf>) {
    s.org_templates.cache_dir = dir;
}

/// The last list, if any.
pub fn library(s: &Session) -> Option<&Library> {
    s.org_templates.library.as_ref()
}

/// Template `id`'s thumbnail (PNG), when one has arrived or was cached.
pub fn thumbnail(s: &Session, id: &str) -> Option<Arc<Vec<u8>>> {
    s.org_templates.thumbs.get(id).map(|(_, png)| png.clone())
}

/// Whether a request named `name` (`list`, `open`, `publish`) is running.
pub fn busy(s: &Session, name: &str) -> bool {
    s.org_templates.running.contains(&name)
}

pub fn error(s: &Session) -> Option<&str> {
    s.org_templates.error.as_deref()
}

// ---------------------------------------------------------------------------------------------
// The cache

fn cache_file(s: &Session, name: &str) -> Option<String> {
    let dir = s.org_templates.cache_dir.as_ref()?;
    Some(dir.join(name).to_string_lossy().into_owned())
}

fn list_cache_name() -> String {
    format!("library-{APP}.json")
}

/// A cache file name made from server values: only safe characters.
fn safe(part: &str) -> String {
    part.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).take(80).collect()
}

fn template_cache_name(t: &Template) -> String {
    let ext =
        std::path::Path::new(&t.file_name).extension().and_then(|e| e.to_str()).map(safe).filter(|e| !e.is_empty()).unwrap_or_else(|| "dotx".into());
    format!("{}-{}.{}", safe(&t.id), safe(&t.sha256), ext)
}

fn thumb_cache_name(id: &str, sha: &str) -> String {
    format!("{}-{}.png", safe(id), safe(sha))
}

fn cache_read(s: &Session, name: &str, max: u64) -> Option<Vec<u8>> {
    let path = cache_file(s, name)?;
    crate::io::read_file_capped(&path, max, "cached template").ok()
}

/// Writes a cache file; a cache that can't be written only loses the offline copy.
fn cache_write(s: &Session, name: &str, bytes: &[u8]) {
    let Some(path) = cache_file(s, name) else { return };
    if let Some(dir) = s.org_templates.cache_dir.as_ref()
        && let Err(e) = crate::io::create_dir_all(dir)
    {
        log::debug!("template cache: {e}");
        return;
    }
    if let Err(e) = crate::io::write_file(&path, bytes) {
        log::debug!("template cache: {e}");
    }
}

fn cached_template(s: &Session, t: &Template) -> Option<Vec<u8>> {
    cache_read(s, &template_cache_name(t), MAX_TEMPLATE_FILE)
}

// ---------------------------------------------------------------------------------------------
// Requests

enum Op {
    List,
    Download { template: Box<Template>, cached: Option<Vec<u8>> },
    Publish { meta: Box<Publish>, bytes: Vec<u8>, thumbnail: Option<Vec<u8>> },
}

async fn perform(t: &dyn Transport, op: Op, have_thumbs: Vec<(String, String)>) -> Result<Outcome, DocError> {
    let c = Client::new(t);
    match op {
        Op::List => {
            let library = c.list(APP, None, None).await?;
            let mut thumbs = Vec::new();
            for tpl in library.templates.iter().take(MAX_THUMBNAILS) {
                let Some(sha) = tpl.thumbnail_sha256.clone() else { continue };
                if have_thumbs.iter().any(|(id, s)| id == &tpl.id && s == &sha) {
                    continue;
                }
                // A thumbnail that fails to come leaves the tile with its page picture.
                if let Ok(Some(png)) = c.thumbnail(&tpl.id).await {
                    thumbs.push((tpl.id.clone(), sha, png));
                }
            }
            Ok(Outcome::Listed { library, thumbs })
        }
        Op::Download { template, cached } => {
            let have = cached.as_ref().map(|_| template.sha256.as_str());
            match c.file(&template.id, have).await {
                Ok(Download::Bytes(bytes)) => Ok(Outcome::Downloaded { template, bytes, offline: false }),
                Ok(Download::Unchanged) => match cached {
                    Some(bytes) => Ok(Outcome::Downloaded { template, bytes, offline: false }),
                    None => Err(DocError::Server("The server sent no template.".into())),
                },
                Err(e) if e.is_offline() && cached.is_some() => {
                    Ok(Outcome::Downloaded { template, bytes: cached.unwrap_or_default(), offline: true })
                }
                Err(e) => Err(e),
            }
        }
        Op::Publish { meta, bytes, thumbnail } => {
            let mut template = c.publish(APP, &meta, bytes).await?;
            let mut sent = None;
            if let Some(png) = thumbnail {
                // The template is up either way; a refused picture leaves it without one.
                if let Ok(t) = c.set_thumbnail(&template.id, png.clone()).await {
                    template = t;
                    sent = Some(png);
                }
            }
            Ok(Outcome::Published { template: Box::new(template), thumbnail: sent })
        }
    }
}

async fn run(
    transport: Box<dyn Transport>,
    op: Op,
    have: Vec<(String, String)>,
    name: &'static str,
    inbox: Arc<Mutex<Vec<Arrival>>>,
    notify: Option<crate::server_docs::Notify>,
) {
    let result = perform(transport.as_ref(), op, have).await;
    inbox.lock().unwrap_or_else(PoisonError::into_inner).push(Arrival { name, result });
    if let Some(n) = notify {
        n();
    }
}

fn start(s: &mut Session, name: &'static str, op: Op) -> Result<(), CmdError> {
    let transport = crate::server_docs::transport_or(s, "Sign in to your TuraOffice account to see your organisation's templates.")?;
    let inbox = s.org_templates.inbox.clone();
    let notify = crate::server_docs::notifier(s);
    let have: Vec<(String, String)> = s.org_templates.thumbs.iter().map(|(id, (sha, _))| (id.clone(), sha.clone())).collect();
    s.org_templates.running.push(name);
    s.org_templates.error = None;
    s.org_templates.notice = None;
    #[cfg(not(target_arch = "wasm32"))]
    match notify {
        Some(notify) => {
            let spawned = std::thread::Builder::new()
                .name("org-templates".into())
                .spawn(move || turaword_account::documents::block_on(run(transport, op, have, name, inbox, Some(notify))));
            if let Err(e) = spawned {
                s.org_templates.running.retain(|n| *n != name);
                return Err(CmdError::Failed(format!("Couldn't start the request: {e}")));
            }
        }
        None => turaword_account::documents::block_on(run(transport, op, have, name, inbox, None)),
    }
    #[cfg(target_arch = "wasm32")]
    turaword_account::documents::spawn(run(transport, op, have, name, inbox, notify));
    poll(s);
    Ok(())
}

/// Applies the answers that arrived; returns whether any did. The window calls it every frame.
pub fn poll(s: &mut Session) -> bool {
    let arrived = std::mem::take(&mut *s.org_templates.inbox.lock().unwrap_or_else(PoisonError::into_inner));
    let any = !arrived.is_empty();
    for a in arrived {
        if let Some(at) = s.org_templates.running.iter().position(|n| *n == a.name) {
            s.org_templates.running.remove(at);
        }
        match a.result {
            Ok(outcome) => apply(s, outcome),
            Err(e) => failed(s, a.name, e),
        }
    }
    any
}

fn apply(s: &mut Session, outcome: Outcome) {
    match outcome {
        Outcome::Listed { library, thumbs } => {
            for (id, sha, png) in thumbs {
                cache_write(s, &thumb_cache_name(&id, &sha), &png);
                s.org_templates.thumbs.insert(id, (sha, Arc::new(png)));
            }
            if let Ok(json) = serde_json::to_vec(&library) {
                cache_write(s, &list_cache_name(), &json);
            }
            load_cached_thumbs(s, &library);
            s.org_templates.library = Some(library);
            s.org_templates.offline = false;
        }
        Outcome::Downloaded { template, bytes, offline } => {
            let name = template_cache_name(&template);
            if !offline {
                cache_write(s, &name, &bytes);
            }
            // The document is attached to the cached copy when there is one (Update styles can
            // read it), else it is named by its file name.
            let attached = cache_file(s, &name).filter(|_| s.org_templates.cache_dir.is_some()).unwrap_or_else(|| template.file_name.clone());
            match super::file::new_from_template_bytes(s, &attached, &bytes) {
                Ok(_) => {
                    if offline {
                        s.org_templates.notice = Some("Opened the copy of the template kept on this computer: the server can't be reached.".into());
                    }
                }
                Err(e) => s.org_templates.error = Some(e.to_string()),
            }
        }
        Outcome::Published { template, thumbnail } => {
            if let (Some(png), Some(sha)) = (thumbnail, template.thumbnail_sha256.clone()) {
                s.org_templates.thumbs.insert(template.id.clone(), (sha, Arc::new(png)));
            }
            s.org_templates.notice = Some(format!("Published \u{201C}{}\u{201D} to the organisation's templates.", template.name));
            let lib = s.org_templates.library.get_or_insert_with(Library::default);
            lib.templates.retain(|t| t.id != template.id);
            if !template.client.is_empty() && !lib.clients.contains(&template.client) {
                lib.clients.push(template.client.clone());
                lib.clients.sort();
            }
            lib.templates.push(*template);
        }
    }
}

/// Thumbnails kept from an earlier visit, for the templates of `library` whose picture hasn't
/// changed.
fn load_cached_thumbs(s: &mut Session, library: &Library) {
    for t in &library.templates {
        let Some(sha) = &t.thumbnail_sha256 else { continue };
        if s.org_templates.thumbs.get(&t.id).is_some_and(|(have, _)| have == sha) {
            continue;
        }
        if let Some(png) = cache_read(s, &thumb_cache_name(&t.id, sha), MAX_THUMB_FILE) {
            s.org_templates.thumbs.insert(t.id.clone(), (sha.clone(), Arc::new(png)));
        }
    }
}

fn failed(s: &mut Session, name: &'static str, e: DocError) {
    if name == "list" && e.is_offline() {
        // The list kept from the last visit, when there is one.
        let cached = cache_read(s, &list_cache_name(), MAX_LIST_FILE).and_then(|b| serde_json::from_slice::<Library>(&b).ok());
        if let Some(library) = cached {
            load_cached_thumbs(s, &library);
            s.org_templates.library = Some(library);
            s.org_templates.offline = true;
            s.org_templates.notice = Some("The server can't be reached: these are the templates kept on this computer.".into());
            return;
        }
    }
    s.org_templates.error = Some(e.to_string());
}

// ---------------------------------------------------------------------------------------------
// Commands

fn template_json(s: &Session, t: &Template) -> Value {
    json!({
        "id": t.id, "name": t.name, "client": t.client, "category": t.category, "description": t.description,
        "fileName": t.file_name, "kind": t.kind, "version": t.version,
        "thumbnail": s.org_templates.thumbs.contains_key(&t.id),
        "cached": s.org_templates.cache_dir.is_some() && cached_exists(s, t),
    })
}

fn cached_exists(s: &Session, t: &Template) -> bool {
    cache_file(s, &template_cache_name(t)).is_some_and(|p| crate::io::is_regular_file(std::path::Path::new(&p)))
}

/// Whether `t` matches the client filter and the search words (every word, anywhere in its
/// name, client, category or description; case ignored).
pub fn matches(t: &Template, client: Option<&str>, query: &str) -> bool {
    if let Some(c) = client.map(str::trim).filter(|c| !c.is_empty())
        && !t.client.trim().eq_ignore_ascii_case(c)
    {
        return false;
    }
    let hay = format!("{} {} {} {}", t.name, t.client, t.category, t.description).to_lowercase();
    query.split_whitespace().all(|w| hay.contains(&w.to_lowercase()))
}

/// The status `file.orgTemplates` answers with.
pub fn status(s: &Session, client: Option<&str>, query: &str) -> Value {
    let lib = s.org_templates.library.as_ref();
    let templates: Vec<Value> =
        lib.map(|l| l.templates.iter().filter(|t| matches(t, client, query)).map(|t| template_json(s, t)).collect()).unwrap_or_default();
    json!({
        "templates": templates,
        "clients": lib.map(|l| l.clients.clone()).unwrap_or_default(),
        "canManage": lib.is_some_and(|l| l.can_manage),
        "offline": s.org_templates.offline,
        "busy": !s.org_templates.running.is_empty(),
        "error": s.org_templates.error,
        "notice": s.org_templates.notice,
    })
}

fn list(s: &mut Session, v: &Value) -> CmdResult {
    let client = p::str(v, "client").map(str::to_string);
    let query = p::str(v, "q").unwrap_or("").to_string();
    if (p::bool(v, "refresh") == Some(true) || s.org_templates.library.is_none()) && !busy(s, "list") {
        start(s, "list", Op::List)?;
    }
    Ok(status(s, client.as_deref(), &query))
}

fn new_from(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "id")?;
    let template = s
        .org_templates
        .library
        .as_ref()
        .and_then(|l| l.templates.iter().find(|t| t.id == id))
        .cloned()
        .ok_or_else(|| CmdError::Params(format!("no template `{id}` in the organisation's list: run file.orgTemplates first")))?;
    let cached = cached_template(s, &template);
    let before = s.document_id();
    start(s, "open", Op::Download { template: Box::new(template), cached })?;
    if let Some(e) = s.org_templates.error.clone().filter(|_| s.document_id() == before) {
        return Err(CmdError::Failed(e));
    }
    Ok(json!({"opened": s.document_id() != before, "busy": busy(s, "open"), "notice": s.org_templates.notice}))
}

fn people_param(v: &Value) -> Result<Vec<String>, CmdError> {
    match v.get("people") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => list
            .iter()
            .map(|x| {
                x.as_str()
                    .map(|e| e.trim().to_string())
                    .filter(|e| e.contains('@') && e.len() <= 320)
                    .ok_or_else(|| CmdError::Params("`people` must be email addresses".into()))
            })
            .collect(),
        Some(_) => Err(CmdError::Params("`people` must be a list of email addresses".into())),
    }
}

fn publish(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?.trim().to_string();
    let field = |k: &str| p::str(v, k).unwrap_or("").trim().to_string();
    let people = people_param(v)?;
    let file_name = format!(
        "{}.dotx",
        name.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()).collect::<String>().trim()
    );
    let meta = Publish {
        name,
        client: field("client"),
        category: field("category"),
        description: field("description"),
        file_name,
        everyone: people.is_empty(),
        people,
    };
    // A .dotx: macros never go into the library from here.
    let mut doc = s.doc.clone();
    super::file::drop_macro_project(&mut doc);
    doc.settings.attached_template = None;
    let bytes = crate::io::save_bytes("template.dotx", &doc).map_err(CmdError::Failed)?;
    let thumbnail = if p::bool(v, "thumbnail") != Some(false) {
        crate::io_ext::render_png(&doc, 0, THUMB_SCALE, &crate::io::ExportOptions::default()).ok()
    } else {
        None
    };
    start(s, "publish", Op::Publish { meta: Box::new(meta), bytes, thumbnail })?;
    if let Some(e) = s.org_templates.error.clone() {
        return Err(CmdError::Failed(e));
    }
    Ok(status(s, None, ""))
}

#[cfg(test)]
mod tests;
