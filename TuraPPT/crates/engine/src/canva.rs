//! Canva through the TuraOffice server (`docs/canva.md` at the repository root), for the
//! `canva.*` commands (`cmd::canva`). The person connects their own Canva account (the server
//! holds the integration's secret and the tokens), then: Open in Canva (the presentation as .pptx
//! becomes a Canva design), Insert from Canva (a design as pictures on the slide, or its pages as
//! new slides), Create a Canva design the size of the slide, and Bring back from Canva (the design
//! opened earlier, as slides that replace or follow the presentation's).
//!
//! Requests that only talk to the server are queries; what changes the presentation is
//! `canva.place`, one undoable step. A fetched design waits in the session ([`Ready`]) until it is
//! placed or dropped. As with [`crate::org_templates`], requests run off the UI thread in the window
//! (results wait for `canva.tick`) and finish before the command returns elsewhere. Canva's import
//! and export jobs are polled with a growing pause (one second up to five, as Canva recommends
//! backing off). Nothing here touches the file system: files go from memory to the server and back.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use turappt_account::canva::{Canva, CanvaError, Design, Designs, Job as CanvaJob, PPTX, Status};
use turappt_account::docs::{self, Transport};

use crate::{EngineError, Result, Session};

pub use crate::cloud::{Notify, TransportFactory};

/// The most events kept between two ticks.
const MAX_EVENTS: usize = 50;
/// The longest pause between two polls of a Canva job.
const MAX_POLL: Duration = Duration::from_secs(5);
/// The most polls of one job (about eight minutes at the longest pause).
const MAX_POLLS: u32 = 100;
/// The most designs kept ready to place.
const MAX_READY: usize = 8;

/// What a fetched design becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum As {
    /// Pictures (PNG), one per page asked for, on the current slide.
    Pictures,
    /// Slides, from the design exported as .pptx.
    Slides,
}

impl As {
    pub fn name(self) -> &'static str {
        match self {
            As::Pictures => "pictures",
            As::Slides => "slides",
        }
    }

    pub fn parse(s: &str) -> Option<As> {
        match s {
            "pictures" | "picture" => Some(As::Pictures),
            "slides" => Some(As::Slides),
            _ => None,
        }
    }
}

/// A design fetched from Canva, waiting for `canva.place`.
#[derive(Clone)]
pub struct Ready {
    pub id: u64,
    pub design: String,
    pub title: String,
    pub kind: As,
    /// `insert` or `bringBack`.
    pub purpose: &'static str,
    pub files: Vec<Vec<u8>>,
}

/// A request to the server.
pub(crate) enum Job {
    Status,
    Consent(Option<i32>),
    Connect,
    Disconnect,
    List { query: String, more: Option<String> },
    Create { title: String, width: u32, height: u32 },
    Open { title: String, bytes: Vec<u8>, uid: u64 },
    Fetch { design: String, title: String, kind: As, pages: Vec<u32>, purpose: &'static str },
}

impl Job {
    fn name(&self) -> &'static str {
        match self {
            Job::Status => "status",
            Job::Consent(_) => "consent",
            Job::Connect => "connect",
            Job::Disconnect => "disconnect",
            Job::List { .. } => "list",
            Job::Create { .. } => "create",
            Job::Open { .. } => "open",
            Job::Fetch { .. } => "fetch",
        }
    }
}

type Answer<T> = std::result::Result<T, CanvaError>;

/// What a request found.
pub(crate) enum Done {
    Status(&'static str, Answer<Status>),
    Connect(Answer<String>),
    Listed { more: bool, result: Answer<(Designs, Vec<(String, Vec<u8>)>)> },
    Created(Answer<Design>),
    Opened { uid: u64, result: Answer<Design> },
    Fetched { design: String, title: String, kind: As, purpose: &'static str, result: Answer<Vec<Vec<u8>>> },
}

/// The session's view of Canva.
pub struct CanvaState {
    factory: Option<TransportFactory>,
    background: Option<Notify>,
    status: Option<Status>,
    designs: Vec<Design>,
    continuation: Option<String>,
    query: String,
    thumbnails: HashMap<String, Arc<Vec<u8>>>,
    busy: Vec<&'static str>,
    /// The last failure: (code, message).
    error: Option<(String, String)>,
    inbox: Arc<Mutex<Vec<Done>>>,
    events: Vec<Value>,
    /// Goes up whenever the designs or thumbnails change.
    revision: u64,
    ready: Vec<Ready>,
    next_ready: u64,
    /// The design each open presentation was opened in Canva as, by presentation uid.
    opened: HashMap<u64, Design>,
    /// The first pause between two polls of a job (tests make it zero).
    poll: Duration,
}

impl Default for CanvaState {
    fn default() -> Self {
        CanvaState {
            factory: None,
            background: None,
            status: None,
            designs: Vec::new(),
            continuation: None,
            query: String::new(),
            thumbnails: HashMap::new(),
            busy: Vec::new(),
            error: None,
            inbox: Arc::default(),
            events: Vec::new(),
            revision: 0,
            ready: Vec::new(),
            next_ready: 0,
            opened: HashMap::new(),
            poll: Duration::from_secs(1),
        }
    }
}

impl CanvaState {
    /// Requests go through `factory` (tests); `None` is the signed-in account's server.
    pub fn set_transport(&mut self, factory: Option<TransportFactory>) {
        self.factory = factory;
    }

    /// Requests run off the UI thread and call `notify` when done (`Some`: the window).
    pub fn set_background(&mut self, notify: Option<Notify>) {
        self.background = notify;
    }

    /// The first pause between polls of a Canva job.
    pub fn set_poll(&mut self, first: Duration) {
        self.poll = first;
    }

    pub fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    pub fn designs(&self) -> &[Design] {
        &self.designs
    }

    pub fn has_more(&self) -> bool {
        self.continuation.is_some()
    }

    pub fn thumbnail(&self, id: &str) -> Option<Arc<Vec<u8>>> {
        self.thumbnails.get(id).cloned()
    }

    pub fn busy(&self, name: Option<&str>) -> bool {
        match name {
            Some(n) => self.busy.contains(&n),
            None => !self.busy.is_empty(),
        }
    }

    /// The last failure's code and message.
    pub fn error(&self) -> Option<(&str, &str)> {
        self.error.as_ref().map(|(c, m)| (c.as_str(), m.as_str()))
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The designs fetched and waiting to be placed.
    pub fn ready(&self) -> &[Ready] {
        &self.ready
    }

    /// The design presentation `uid` was opened in Canva as.
    pub fn opened(&self, uid: u64) -> Option<&Design> {
        self.opened.get(&uid)
    }

    /// Whether `canva.tick` has something to apply or report: a request that finished in the
    /// background, or events of requests that finished in the command itself.
    pub fn wants_tick(&self) -> bool {
        !self.events.is_empty() || !self.inbox.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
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

    /// Drops ready design `id`; whether it was there.
    pub(crate) fn take_ready(&mut self, id: u64) -> Option<Ready> {
        let i = self.ready.iter().position(|r| r.id == id)?;
        Some(self.ready.remove(i))
    }

    /// What `canva.status` answers.
    pub fn summary(&self, uid: Option<u64>) -> Value {
        let st = self.status.as_ref();
        json!({
            "loaded": st.is_some(),
            "available": st.is_some_and(|s| s.available),
            "reason": st.and_then(|s| s.reason.clone()),
            "message": st.and_then(|s| s.message.clone()),
            "connected": st.is_some_and(|s| s.connected),
            "consentGiven": st.is_some_and(|s| s.consent.given),
            "noticeVersion": st.map(|s| s.notice_version),
            "notice": st.map(|s| s.notice.clone()),
            "busy": self.busy,
            "error": self.error.as_ref().map(|(c, m)| json!({"code": c, "message": m})),
            "opened": uid.and_then(|u| self.opened.get(&u)).map(design_json),
            "ready": self.ready.iter().map(ready_json).collect::<Vec<_>>(),
        })
    }

    /// What `canva.designs` answers.
    pub fn list_json(&self) -> Value {
        json!({
            "query": self.query,
            "designs": self.designs.iter().map(design_json).collect::<Vec<_>>(),
            "more": self.continuation.is_some(),
            "busy": self.busy,
        })
    }
}

pub(crate) fn design_json(d: &Design) -> Value {
    json!({"id": d.id, "title": d.title, "pages": d.page_count, "updatedAt": d.updated_at, "editUrl": d.edit_url, "viewUrl": d.view_url, "thumbnail": d.thumbnail.is_some()})
}

fn ready_json(r: &Ready) -> Value {
    json!({"result": r.id, "design": r.design, "title": r.title, "as": r.kind.name(), "purpose": r.purpose, "files": r.files.len()})
}

fn transport(s: &Session) -> std::result::Result<Arc<dyn Transport>, CanvaError> {
    match &s.canva.factory {
        Some(f) => Ok(f()),
        None => crate::cloud::transport(s).map_err(|e| match e {
            turappt_account::docs::DocError::Account(a) => CanvaError::Account(a),
            other => CanvaError::Invalid(other.to_string()),
        }),
    }
}

/// A pause between two polls. Requests run on a thread of their own in the window and block the
/// command elsewhere, so sleeping the thread is right; the browser version doesn't offer Canva.
fn pause(d: Duration) {
    #[cfg(not(target_arch = "wasm32"))]
    if !d.is_zero() {
        std::thread::sleep(d);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = d;
}

/// Polls a job with `get` until it is done; its failure as an error.
async fn wait<F, Fut>(first: Duration, mut get: F) -> Answer<CanvaJob>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Answer<CanvaJob>>,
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
        delay = (delay * 2).clamp(Duration::from_millis(0), MAX_POLL).max(first);
    }
    Err(CanvaError::Invalid("Canva is taking too long. Try again later.".into()))
}

async fn perform(c: Canva, job: Job, poll: Duration) -> Done {
    match job {
        Job::Status => Done::Status("status", c.status().await),
        Job::Consent(v) => Done::Status("consent", c.consent(v).await),
        Job::Disconnect => Done::Status("disconnect", c.disconnect().await),
        Job::Connect => Done::Connect(c.connect().await),
        Job::List { query, more } => {
            let result = async {
                let page = c.designs(&query, more.as_deref()).await?;
                let mut pictures = Vec::new();
                for d in page.designs.iter().filter(|d| d.thumbnail.is_some()) {
                    if let Ok(png) = c.thumbnail(&d.id).await {
                        pictures.push((d.id.clone(), png));
                    }
                }
                Ok((page, pictures))
            }
            .await;
            Done::Listed { more: more.is_some(), result }
        }
        Job::Create { title, width, height } => Done::Created(c.create(&title, width, height).await),
        Job::Open { title, bytes, uid } => {
            let result = async {
                let started = c.import(&title, PPTX, bytes).await?;
                let job = if started.done() { started } else { wait(poll, || c.import_job(&started.id)).await? };
                job.designs.into_iter().next().ok_or_else(|| CanvaError::Invalid("Canva made no design from the presentation.".into()))
            }
            .await;
            Done::Opened { uid, result }
        }
        Job::Fetch { design, title, kind, pages, purpose } => {
            let result = async {
                let format = match kind {
                    As::Pictures => "png",
                    As::Slides => "pptx",
                };
                let started = c.export(&design, format, &pages).await?;
                let job = if started.done() && started.failure().is_none() { started } else { wait(poll, || c.export_job(&started.id)).await? };
                let mut files = Vec::with_capacity(job.count);
                for n in 0..job.count {
                    files.push(c.export_file(&job.id, n).await?);
                }
                if files.is_empty() {
                    return Err(CanvaError::Invalid("Canva gave no file for the design.".into()));
                }
                Ok(files)
            }
            .await;
            Done::Fetched { design, title, kind, purpose, result }
        }
    }
}

/// Starts `job`: off the UI thread in the window (`{started: true}`), else now.
pub(crate) fn start(s: &mut Session, job: Job) -> Result<Value> {
    if cfg!(target_arch = "wasm32") {
        return Err(EngineError::Other("Canva isn't available in the browser version yet. Use the desktop app.".into()));
    }
    let name = job.name();
    let transport = match transport(s) {
        Ok(t) => t,
        Err(e) => return fail(s, name, &e),
    };
    if s.canva.busy(Some(name)) && !matches!(job, Job::Status) {
        return Err(EngineError::Other("Canva is still working on the last request.".into()));
    }
    s.canva.busy.push(name);
    s.canva.error = None;
    let poll = s.canva.poll;
    let background = s.canva.background.clone();
    if background.is_some() {
        let inbox = s.canva.inbox.clone();
        let spawned = docs::spawn(move || {
            Box::pin(async move {
                let done = perform(Canva::new(transport), job, poll).await;
                inbox.lock().unwrap_or_else(PoisonError::into_inner).push(done);
                if let Some(notify) = background {
                    notify();
                }
            })
        });
        if let Err(e) = spawned {
            s.canva.settle(name);
            return Err(EngineError::Other(format!("Couldn't start the request: {e}")));
        }
        return Ok(json!({"started": true}));
    }
    let done = docs::block_on(perform(Canva::new(transport), job, poll));
    apply(s, done)
}

fn fail(s: &mut Session, op: &str, e: &CanvaError) -> Result<Value> {
    let message = e.to_string();
    log::info!("canva: {op} failed: {}", e.code());
    // The server says more than the request did: refresh what is shown.
    if let Some(st) = s.canva.status.as_mut() {
        match e.code() {
            "not_connected" => st.connected = false,
            "consent_required" => st.consent.given = false,
            "canva_disabled" | "canva_not_configured" => st.available = false,
            _ => {}
        }
    }
    s.canva.error = Some((e.code().to_string(), message.clone()));
    s.canva.event(json!({"kind": "failed", "op": op, "code": e.code(), "message": message}));
    Err(EngineError::Other(message))
}

/// Puts what a request found into the session; its result for a caller that waited.
pub(crate) fn apply(s: &mut Session, done: Done) -> Result<Value> {
    match done {
        Done::Status(op, result) => {
            s.canva.settle(op);
            match result {
                Ok(st) => {
                    s.canva.status = Some(st);
                    s.canva.event(json!({"kind": "status", "op": op}));
                    let uid = s.active().map(|d| d.uid);
                    Ok(s.canva.summary(uid))
                }
                Err(e) => fail(s, op, &e),
            }
        }
        Done::Connect(result) => {
            s.canva.settle("connect");
            match result {
                Ok(url) => {
                    s.canva.event(json!({"kind": "connect", "url": url}));
                    Ok(json!({"url": url}))
                }
                Err(e) => fail(s, "connect", &e),
            }
        }
        Done::Listed { more, result } => {
            s.canva.settle("list");
            match result {
                Ok((page, pictures)) => {
                    let c = &mut s.canva;
                    if !more {
                        c.designs.clear();
                        c.thumbnails.clear();
                    }
                    for (id, png) in pictures {
                        c.thumbnails.insert(id, Arc::new(png));
                    }
                    c.designs.extend(page.designs);
                    c.continuation = page.continuation;
                    c.revision += 1;
                    if let Some(st) = c.status.as_mut() {
                        st.connected = true;
                    }
                    c.event(json!({"kind": "listed"}));
                    Ok(c.list_json())
                }
                Err(e) => fail(s, "list", &e),
            }
        }
        Done::Created(result) => {
            s.canva.settle("create");
            match result {
                Ok(d) => {
                    let v = design_json(&d);
                    s.canva.event(json!({"kind": "created", "design": v}));
                    Ok(json!({"design": v}))
                }
                Err(e) => fail(s, "create", &e),
            }
        }
        Done::Opened { uid, result } => {
            s.canva.settle("open");
            match result {
                Ok(d) => {
                    let v = design_json(&d);
                    s.canva.opened.insert(uid, d);
                    s.canva.event(json!({"kind": "opened", "design": v}));
                    Ok(json!({"design": v}))
                }
                Err(e) => fail(s, "open", &e),
            }
        }
        Done::Fetched { design, title, kind, purpose, result } => {
            s.canva.settle("fetch");
            match result {
                Ok(files) => {
                    let c = &mut s.canva;
                    c.next_ready += 1;
                    let r = Ready { id: c.next_ready, design, title, kind, purpose, files };
                    let v = ready_json(&r);
                    c.ready.push(r);
                    if c.ready.len() > MAX_READY {
                        c.ready.remove(0);
                    }
                    let mut ev = v.clone();
                    ev["kind"] = json!("ready");
                    c.event(ev);
                    Ok(v)
                }
                Err(e) => fail(s, "fetch", &e),
            }
        }
    }
}

/// `canva.tick`: applies finished requests; the events since the last tick.
pub(crate) fn tick(s: &mut Session) -> Result<Value> {
    let done: Vec<Done> = std::mem::take(&mut *s.canva.inbox.lock().unwrap_or_else(PoisonError::into_inner));
    for d in done {
        // A failure is already an event.
        let _ = apply(s, d);
    }
    let events = std::mem::take(&mut s.canva.events);
    Ok(json!({"events": events, "busy": s.canva.busy}))
}

/// Remembers the query of a new list.
pub(crate) fn set_query(s: &mut Session, query: &str) {
    s.canva.query = query.to_string();
}

pub(crate) fn continuation(s: &Session) -> Option<String> {
    s.canva.continuation.clone()
}
