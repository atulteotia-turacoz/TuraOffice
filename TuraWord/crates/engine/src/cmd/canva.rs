//! Canva through the TuraOffice server (`/v1/canva`, [`turaword_account::canva`], `docs/canva.md`
//! at the repository root): the person connects their own Canva account (the server holds the
//! integration's secret and the tokens), then Insert from Canva puts a page of one of their designs
//! into the document as a picture, and Open in Canva sends the document (as .docx or PDF) to Canva,
//! where it becomes a new design to edit in the browser.
//!
//! Requests travel as the server documents' do ([`crate::server_docs`]): the same transport and
//! sign-in, on a thread of their own in the window (answers wait in the [`Hub`]'s inbox until
//! [`poll`] applies them), to their end before the command returns in the CLI, MCP and tests.
//! Canva's import and export jobs are polled with a growing pause (one second up to five, as
//! Canva recommends backing off). The picture goes in through `insert.picture`, one undoable
//! step; nothing here touches the file system. The browser version doesn't offer Canva yet.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use turaword_account::canva::{CanvaError, Client, DOCX, Design, Designs, Job, PDF, Status};
use turaword_account::documents::Transport;

use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// The longest pause between two polls of a Canva job.
const MAX_POLL: Duration = Duration::from_secs(5);
/// The most polls of one job.
const MAX_POLLS: u32 = 100;
/// Most thumbnails fetched with one page of designs.
const MAX_THUMBNAILS: usize = 50;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("canva.status", "Connection to Canva", "Insert › Canva", status_cmd)
            .params(r#"{"refresh"?: bool (ask the server; default only when nothing is known yet)} → {"loaded", "available", "reason" (not_configured|organisation|account|no_apps), "message", "connected", "consentGiven", "noticeVersion", "notice" (what is sent to Canva: show it before canva.consent), "busy", "error": {"code", "message"}|null, "opened": {"id", "title", "editUrl"}|null}"#)
            .pure(),
        CommandSpec::new("canva.consent", "Agree to Send Content to Canva", "Insert › Canva", consent)
            .params(r#"{"accept": bool (true agrees to the notice canva.status shows; false withdraws, which also disconnects Canva)} → like canva.status"#)
            .pure(),
        CommandSpec::new("canva.connect", "Connect to Canva", "Insert › Canva", connect)
            .params(r#"{} → {"url"} (Canva's sign-in: open it in a browser; when the person has allowed TuraOffice there, canva.status says connected)"#)
            .pure(),
        CommandSpec::new("canva.disconnect", "Disconnect from Canva", "Insert › Canva", disconnect)
            .params(r#"{} → like canva.status (the server revokes the connection at Canva)"#)
            .pure(),
        CommandSpec::new("canva.designs", "Insert from Canva", "Insert › Canva", designs)
            .params(r#"{"query"?: string (search; default your designs, last changed first), "more"?: bool (the next page of the last list)} → {"query", "designs": [{"id", "title", "pages", "editUrl", "thumbnail": bool}], "more", "busy"}"#)
            .pure(),
        CommandSpec::new("canva.insert", "Insert a Design from Canva", "Insert › Canva", insert)
            .params(r#"{"design": id, "page"?: n (from 1, default 1)} → exports the page as PNG and inserts it at the caret as a picture (one undoable step); {"inserted": bool, "busy": bool} (in the window it goes in when the picture arrives)"#)
            .pure(),
        CommandSpec::new("canva.open", "Open in Canva", "Insert › Canva", open)
            .params(r#"{"format"?: "docx"|"pdf" (default docx)} → {"design": {"id", "title", "editUrl"}|null, "busy"} (sends the document to Canva, where it becomes a new design: open editUrl in a browser)"#)
            .pure(),
    ]
}

/// What a request brought back.
enum Outcome {
    Status(Status),
    Connect(String),
    Listed { page: Designs, more: bool, thumbs: Vec<(String, Vec<u8>)> },
    Picture { title: String, png: Vec<u8> },
    Opened(Design),
}

struct Arrival {
    name: &'static str,
    result: Result<Outcome, CanvaError>,
}

/// Canva as the session knows it.
pub struct Hub {
    inbox: Arc<Mutex<Vec<Arrival>>>,
    running: Vec<&'static str>,
    status: Option<Status>,
    designs: Vec<Design>,
    continuation: Option<String>,
    query: String,
    thumbs: HashMap<String, Arc<Vec<u8>>>,
    /// Goes up whenever the designs or thumbnails change.
    revision: u64,
    /// The last failure: (code, message).
    error: Option<(String, String)>,
    /// The design the document was last opened in Canva as.
    opened: Option<Design>,
    /// Addresses for the window to open in the browser (Canva's sign-in, a design's editor).
    urls: Vec<String>,
    /// Said once by the window: a picture went in, the document is open in Canva.
    notice: Option<String>,
    /// The first pause between polls of a job (tests make it zero).
    poll: Duration,
}

impl Default for Hub {
    fn default() -> Self {
        Hub {
            inbox: Arc::default(),
            running: Vec::new(),
            status: None,
            designs: Vec::new(),
            continuation: None,
            query: String::new(),
            thumbs: HashMap::new(),
            revision: 0,
            error: None,
            opened: None,
            urls: Vec::new(),
            notice: None,
            poll: Duration::from_secs(1),
        }
    }
}

/// The first pause between polls of a Canva job.
pub fn set_poll(s: &mut Session, first: Duration) {
    s.canva.poll = first;
}

pub fn status(s: &Session) -> Option<&Status> {
    s.canva.status.as_ref()
}

pub fn designs_list(s: &Session) -> &[Design] {
    &s.canva.designs
}

pub fn has_more(s: &Session) -> bool {
    s.canva.continuation.is_some()
}

pub fn thumbnail(s: &Session, id: &str) -> Option<Arc<Vec<u8>>> {
    s.canva.thumbs.get(id).cloned()
}

pub fn revision(s: &Session) -> u64 {
    s.canva.revision
}

/// Whether a request named `name` (`status`, `consent`, `connect`, `disconnect`, `list`,
/// `insert`, `open`) is running; `None`: any.
pub fn busy(s: &Session, name: Option<&str>) -> bool {
    match name {
        Some(n) => s.canva.running.contains(&n),
        None => !s.canva.running.is_empty(),
    }
}

/// The last failure's code and message.
pub fn error(s: &Session) -> Option<(&str, &str)> {
    s.canva.error.as_ref().map(|(c, m)| (c.as_str(), m.as_str()))
}

pub fn opened(s: &Session) -> Option<&Design> {
    s.canva.opened.as_ref()
}

/// The addresses to open in the browser since the last call.
pub fn take_urls(s: &mut Session) -> Vec<String> {
    std::mem::take(&mut s.canva.urls)
}

/// The notice to say since the last call.
pub fn take_notice(s: &mut Session) -> Option<String> {
    s.canva.notice.take()
}

// ---------------------------------------------------------------------------------------------
// Requests

enum Op {
    Status,
    Consent(Option<i32>),
    Connect,
    Disconnect,
    List { query: String, more: Option<String> },
    Insert { design: String, title: String, page: u32 },
    Open { title: String, mime: &'static str, bytes: Vec<u8> },
}

/// A pause between two polls: requests run on a thread of their own in the window and block the
/// command elsewhere, so sleeping the thread is right.
fn pause(d: Duration) {
    #[cfg(not(target_arch = "wasm32"))]
    if !d.is_zero() {
        std::thread::sleep(d);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = d;
}

/// Polls a job with `get` until it is done; its failure as an error.
async fn wait<F, Fut>(first: Duration, mut get: F) -> Result<Job, CanvaError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<Job, CanvaError>>,
{
    let mut delay = first;
    for _ in 0..MAX_POLLS {
        let job = get().await?;
        if job.done() {
            return match job.failure() {
                Some(e) => Err(e),
                None => Ok(job),
            };
        }
        pause(delay);
        delay = (delay * 2).min(MAX_POLL).max(first);
    }
    Err(CanvaError::Invalid("Canva is taking too long. Try again later.".into()))
}

async fn perform(t: &dyn Transport, op: Op, poll: Duration) -> Result<Outcome, CanvaError> {
    let c = Client::new(t);
    match op {
        Op::Status => Ok(Outcome::Status(c.status().await?)),
        Op::Consent(v) => Ok(Outcome::Status(c.consent(v).await?)),
        Op::Disconnect => Ok(Outcome::Status(c.disconnect().await?)),
        Op::Connect => Ok(Outcome::Connect(c.connect().await?)),
        Op::List { query, more } => {
            let page = c.designs(&query, more.as_deref()).await?;
            let mut thumbs = Vec::new();
            for d in page.designs.iter().filter(|d| d.thumbnail.is_some()).take(MAX_THUMBNAILS) {
                // A thumbnail that fails to come leaves the row without a picture.
                if let Ok(png) = c.thumbnail(&d.id).await {
                    thumbs.push((d.id.clone(), png));
                }
            }
            Ok(Outcome::Listed { page, more: more.is_some(), thumbs })
        }
        Op::Insert { design, title, page } => {
            let started = c.export(&design, "png", &[page]).await?;
            let job = if started.done() && started.failure().is_none() { started } else { wait(poll, || c.export_job(&started.id)).await? };
            if job.count == 0 {
                return Err(CanvaError::Invalid("Canva gave no picture for the design.".into()));
            }
            Ok(Outcome::Picture { title, png: c.export_file(&job.id, 0).await? })
        }
        Op::Open { title, mime, bytes } => {
            let started = c.import(&title, mime, bytes).await?;
            let job = if started.done() { started } else { wait(poll, || c.import_job(&started.id)).await? };
            if let Some(e) = job.failure() {
                return Err(e);
            }
            job.designs.into_iter().next().map(Outcome::Opened).ok_or_else(|| CanvaError::Invalid("Canva made no design from the document.".into()))
        }
    }
}

async fn run(
    transport: Box<dyn Transport>,
    op: Op,
    poll: Duration,
    name: &'static str,
    inbox: Arc<Mutex<Vec<Arrival>>>,
    notify: Option<crate::server_docs::Notify>,
) {
    let result = perform(transport.as_ref(), op, poll).await;
    inbox.lock().unwrap_or_else(PoisonError::into_inner).push(Arrival { name, result });
    if let Some(n) = notify {
        n();
    }
}

fn start(s: &mut Session, name: &'static str, op: Op) -> Result<(), CmdError> {
    if cfg!(target_arch = "wasm32") {
        return Err(CmdError::Failed("Canva isn't available in the browser version yet. Use the desktop app.".into()));
    }
    if busy(s, Some(name)) {
        return Err(CmdError::Failed("Canva is still working on the last request.".into()));
    }
    let transport = crate::server_docs::transport_or(s, "Sign in to your TuraOffice account to use Canva.")?;
    let inbox = s.canva.inbox.clone();
    let notify = crate::server_docs::notifier(s);
    let poll = s.canva.poll;
    s.canva.running.push(name);
    s.canva.error = None;
    #[cfg(not(target_arch = "wasm32"))]
    match notify {
        Some(notify) => {
            let spawned = std::thread::Builder::new()
                .name("canva".into())
                .spawn(move || turaword_account::documents::block_on(run(transport, op, poll, name, inbox, Some(notify))));
            if let Err(e) = spawned {
                s.canva.running.retain(|n| *n != name);
                return Err(CmdError::Failed(format!("Couldn't start the request: {e}")));
            }
        }
        None => turaword_account::documents::block_on(run(transport, op, poll, name, inbox, None)),
    }
    #[cfg(target_arch = "wasm32")]
    turaword_account::documents::spawn(run(transport, op, poll, name, inbox, notify));
    poll_answers(s);
    Ok(())
}

/// Applies the answers that arrived; returns whether any did. The window calls it every frame.
pub fn poll(s: &mut Session) -> bool {
    poll_answers(s)
}

fn poll_answers(s: &mut Session) -> bool {
    let arrived = std::mem::take(&mut *s.canva.inbox.lock().unwrap_or_else(PoisonError::into_inner));
    let any = !arrived.is_empty();
    for a in arrived {
        if let Some(at) = s.canva.running.iter().position(|n| *n == a.name) {
            s.canva.running.remove(at);
        }
        match a.result {
            Ok(outcome) => apply(s, outcome),
            Err(e) => failed(s, &e),
        }
    }
    any
}

fn apply(s: &mut Session, outcome: Outcome) {
    match outcome {
        Outcome::Status(st) => s.canva.status = Some(st),
        Outcome::Connect(url) => s.canva.urls.push(url),
        Outcome::Listed { page, more, thumbs } => {
            let c = &mut s.canva;
            if !more {
                c.designs.clear();
                c.thumbs.clear();
            }
            for (id, png) in thumbs {
                c.thumbs.insert(id, Arc::new(png));
            }
            c.designs.extend(page.designs);
            c.continuation = page.continuation;
            c.revision += 1;
            if let Some(st) = c.status.as_mut() {
                st.connected = true;
            }
        }
        Outcome::Picture { title, png } => {
            let alt = if title.is_empty() { "Canva design".to_string() } else { title };
            match s.run("insert.picture", &json!({"data": super::insert::base64_encode(&png), "alt": alt})) {
                Ok(_) => s.canva.notice = Some("Inserted from Canva.".into()),
                Err(e) => s.canva.error = Some(("invalid".into(), e.to_string())),
            }
        }
        Outcome::Opened(d) => {
            if let Some(url) = d.edit_url.clone() {
                s.canva.urls.push(url);
            }
            s.canva.notice = Some("The document is open in Canva in your browser.".into());
            s.canva.opened = Some(d);
        }
    }
}

fn failed(s: &mut Session, e: &CanvaError) {
    // The server says more than the request did: refresh what is shown.
    if let Some(st) = s.canva.status.as_mut() {
        match e.code() {
            "not_connected" => st.connected = false,
            "consent_required" => st.consent.given = false,
            "canva_disabled" | "canva_not_configured" => st.available = false,
            _ => {}
        }
    }
    s.canva.error = Some((e.code().to_string(), e.to_string()));
}

// ---------------------------------------------------------------------------------------------
// Commands

fn design_json(d: &Design) -> Value {
    json!({"id": d.id, "title": d.title, "pages": d.page_count, "editUrl": d.edit_url, "thumbnail": d.thumbnail.is_some()})
}

/// What `canva.status` answers.
pub fn summary(s: &Session) -> Value {
    let st = s.canva.status.as_ref();
    json!({
        "loaded": st.is_some(),
        "available": st.is_some_and(|s| s.available),
        "reason": st.and_then(|s| s.reason.clone()),
        "message": st.and_then(|s| s.message.clone()),
        "connected": st.is_some_and(|s| s.connected),
        "consentGiven": st.is_some_and(|s| s.consent.given),
        "noticeVersion": st.map(|s| s.notice_version),
        "notice": st.map(|s| s.notice.clone()),
        "busy": !s.canva.running.is_empty(),
        "error": s.canva.error.as_ref().map(|(c, m)| json!({"code": c, "message": m})),
        "opened": s.canva.opened.as_ref().map(design_json),
    })
}

fn list_json(s: &Session) -> Value {
    json!({
        "query": s.canva.query,
        "designs": s.canva.designs.iter().map(design_json).collect::<Vec<_>>(),
        "more": s.canva.continuation.is_some(),
        "busy": busy(s, Some("list")),
    })
}

/// The command's error when the request it started (and finished) failed.
fn finished(s: &Session, name: &str) -> Result<(), CmdError> {
    match &s.canva.error {
        Some((_, m)) if !busy(s, Some(name)) => Err(CmdError::Failed(m.clone())),
        _ => Ok(()),
    }
}

fn status_cmd(s: &mut Session, v: &Value) -> CmdResult {
    if (p::bool(v, "refresh") == Some(true) || s.canva.status.is_none()) && !busy(s, Some("status")) {
        start(s, "status", Op::Status)?;
        finished(s, "status")?;
    }
    Ok(summary(s))
}

fn consent(s: &mut Session, v: &Value) -> CmdResult {
    let accept = p::bool(v, "accept").ok_or_else(|| CmdError::Params("missing `accept` (true or false)".into()))?;
    let version = if accept {
        match s.canva.status.as_ref().map(|st| st.notice_version) {
            Some(n) if n > 0 => Some(n),
            _ => return Err(CmdError::Failed("Read the Canva notice first (canva.status).".into())),
        }
    } else {
        None
    };
    start(s, "consent", Op::Consent(version))?;
    finished(s, "consent")?;
    Ok(summary(s))
}

fn connect(s: &mut Session, _v: &Value) -> CmdResult {
    start(s, "connect", Op::Connect)?;
    finished(s, "connect")?;
    Ok(json!({"url": s.canva.urls.last(), "busy": busy(s, Some("connect"))}))
}

fn disconnect(s: &mut Session, _v: &Value) -> CmdResult {
    start(s, "disconnect", Op::Disconnect)?;
    finished(s, "disconnect")?;
    Ok(summary(s))
}

fn designs(s: &mut Session, v: &Value) -> CmdResult {
    let op = if p::bool(v, "more") == Some(true) {
        let Some(c) = s.canva.continuation.clone() else { return Ok(list_json(s)) };
        Op::List { query: s.canva.query.clone(), more: Some(c) }
    } else {
        let query = p::str(v, "query").unwrap_or("").trim().to_string();
        if query.chars().count() > 255 {
            return Err(CmdError::Params("the search is longer than 255 characters".into()));
        }
        s.canva.query = query.clone();
        Op::List { query, more: None }
    };
    start(s, "list", op)?;
    finished(s, "list")?;
    Ok(list_json(s))
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let design = p::req_str(v, "design")?.trim().to_string();
    let page = match v.get("page") {
        None | Some(Value::Null) => 1,
        Some(n) => n.as_u64().filter(|n| (1..=500).contains(n)).ok_or_else(|| CmdError::Params("`page` is a page number from 1".into()))? as u32,
    };
    let title = s.canva.designs.iter().find(|d| d.id == design).map(|d| d.title.clone()).unwrap_or_default();
    let before = s.doc.clone();
    start(s, "insert", Op::Insert { design, title, page })?;
    finished(s, "insert")?;
    Ok(json!({"inserted": s.doc != before, "busy": busy(s, Some("insert"))}))
}

fn open(s: &mut Session, v: &Value) -> CmdResult {
    let (ext, mime) = match p::str(v, "format").unwrap_or("docx") {
        "docx" => ("docx", DOCX),
        "pdf" => ("pdf", PDF),
        _ => return Err(CmdError::Params("`format` is docx or pdf".into())),
    };
    let bytes = crate::io::save_bytes(&format!("document.{ext}"), &s.doc).map_err(CmdError::Failed)?;
    let title = Some(s.doc.core.title.trim().to_string())
        .filter(|t| !t.is_empty())
        .or_else(|| s.path.as_ref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "TuraWord document".into());
    start(s, "open", Op::Open { title, mime, bytes })?;
    finished(s, "open")?;
    Ok(json!({"design": s.canva.opened.as_ref().map(design_json), "busy": busy(s, Some("open"))}))
}

#[cfg(test)]
mod tests;
