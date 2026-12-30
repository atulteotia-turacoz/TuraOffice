//! Workbooks kept on the TuraOffice server (`docs/shared-documents.md` at the repository
//! root), for the `share.*` commands (`cmd::share`).
//!
//! A workbook opened from the server or shared to it is a *server document*: the session
//! keeps its server id, the version its contents are ([`ServerDoc::base`]), the account's role and
//! the edit lock's token. Save uploads a new version with `If-Match` and the lock token and never
//! overwrites someone else's newer version; a lost lock or a conflict turns into a
//! [`Problem`] the window offers to solve by saving a copy. The lock is renewed every
//! [`RENEW_SECS`] by `share.tick` and released when the workbook closes. When someone else
//! holds the lock, for a viewer, after the lock was lost and for an older version the workbook
//! is read-only ([`ReadOnly`]): `Session::execute`, `Session::pointer` and `Session::key` put back
//! any change to it.
//!
//! Requests never wait on the UI thread: in the window ([`Cloud::set_background`]) and in the
//! browser they run off it and their results wait in an inbox until the next `share.tick`, which
//! applies them and reports what happened as events (`saved`, `saveFailed`, `opened`…). Elsewhere
//! (the CLI, MCP, tests) a request finishes before its command returns.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use turaexcel_account::Token;
use turaexcel_account::docs::{
    self, Access, DocError, DocList, DocRole, DocVersion, Docs, Document, LOCK_SECS, LinkScope, LockGrant, Person, RENEW_SECS, SharePerson, Transport,
};
use turaexcel_model::Workbook;

use crate::{DocState, EngineError, Result, Session};

pub use turaexcel_account::docs::{check_name, default_name};

pub mod changes;

/// How often a read-only server document (a viewer's, or one someone else is editing) asks
/// whether a newer version was saved, in seconds.
pub const WATCH_SECS: i64 = 30;
/// The longest a link may work for, in days (as the server allows).
pub const MAX_LINK_DAYS: i64 = 366;

/// The most events kept between two `share.tick`s.
const MAX_EVENTS: usize = 100;

/// Called when a request finishes off the UI thread (the window repaints).
pub type Notify = Arc<dyn Fn() + Send + Sync>;
/// Makes the transport requests go through (tests give a fake server).
pub type TransportFactory = Arc<dyn Fn() -> Arc<dyn Transport> + Send + Sync>;
/// The time now, in seconds since 1970 UTC (tests set their own).
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// Why a server document can't be changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadOnly {
    /// The account is one of its viewers.
    Viewer,
    /// Someone else holds the edit lock.
    EditedBy(Person),
    /// The lock ended (renewals failed, or someone else took it): unsaved changes wait for a copy.
    LockLost,
    /// An earlier version, opened to look at.
    OldVersion(i64),
}

impl ReadOnly {
    /// `viewer`, `editedBy`, `lockLost` or `oldVersion`.
    pub fn kind(&self) -> &'static str {
        match self {
            ReadOnly::Viewer => "viewer",
            ReadOnly::EditedBy(_) => "editedBy",
            ReadOnly::LockLost => "lockLost",
            ReadOnly::OldVersion(_) => "oldVersion",
        }
    }

    /// What the read-only bar says (an English key with `{name}` or `{version}` to fill in).
    pub fn message(&self) -> &'static str {
        match self {
            ReadOnly::Viewer => "You can view this workbook.",
            ReadOnly::EditedBy(_) => "{name} is editing this workbook. You can view it; choose Open again when they are done.",
            ReadOnly::LockLost => "The edit lock was lost, so this workbook is read-only. Save a copy to keep your changes.",
            ReadOnly::OldVersion(_) => "This is version {version}, opened to view.",
        }
    }

    /// [`Self::message`] with its blanks filled in.
    pub fn text(&self) -> String {
        match self {
            ReadOnly::EditedBy(p) => self.message().replace("{name}", p.shown()),
            ReadOnly::OldVersion(n) => self.message().replace("{version}", &n.to_string()),
            _ => self.message().to_string(),
        }
    }

    fn json(&self) -> Value {
        let mut v = json!({"kind": self.kind(), "message": self.text()});
        match self {
            ReadOnly::EditedBy(p) => {
                v["name"] = json!(p.name);
                v["email"] = json!(p.email);
            }
            ReadOnly::OldVersion(n) => v["version"] = json!(n),
            _ => {}
        }
        v
    }
}

/// Why the last Save to the server didn't happen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Someone saved a newer version meanwhile: never overwritten.
    Conflict,
    /// The edit lock was lost.
    LockLost,
    /// The server couldn't be reached or refused; its message. Save tries again.
    Failed { message: String, offline: bool },
}

impl Problem {
    pub fn kind(&self) -> &'static str {
        match self {
            Problem::Conflict => "conflict",
            Problem::LockLost => "lockLost",
            Problem::Failed { offline: true, .. } => "offline",
            Problem::Failed { offline: false, .. } => "failed",
        }
    }

    /// What the window says (an English key, except a failure's server message after the colon).
    pub fn text(&self) -> String {
        match self {
            Problem::Conflict => {
                "Someone saved a newer version of this workbook meanwhile, so your changes weren't saved over it. Save a copy on the server or to this computer.".into()
            }
            Problem::LockLost => "The edit lock was lost, so your changes weren't saved. Save a copy on the server or to this computer.".into(),
            Problem::Failed { message, .. } => format!("Saving to the TuraOffice server failed: {message} Your changes are kept; Save tries again."),
        }
    }

    /// Saving a copy is the way out (Save would only fail again).
    pub fn needs_copy(&self) -> bool {
        matches!(self, Problem::Conflict | Problem::LockLost)
    }
}

/// What the session knows of a workbook on the server.
#[derive(Clone, Debug)]
pub struct ServerDoc {
    /// The document as the server last described it.
    pub document: Document,
    /// The version these contents are: `If-Match` of the next Save.
    pub base: i64,
    lock: Option<Token>,
    pub read_only: Option<ReadOnly>,
    pub problem: Option<Problem>,
    /// When the server last confirmed the lock.
    confirmed: i64,
    renew_at: i64,
    renewing: bool,
    /// A Save is on its way.
    pub saving: bool,
    /// While read-only: a newer version someone saved since these contents (its number and who
    /// saved it). Open again shows it.
    pub newer: Option<(i64, Option<Person>)>,
    watch_at: i64,
    watching: bool,
}

impl ServerDoc {
    fn new(document: Document, base: i64, grant: Option<LockGrant>, read_only: Option<ReadOnly>, now: i64) -> ServerDoc {
        let document = grant.as_ref().map_or(document, |g| g.document.clone());
        ServerDoc {
            document,
            base,
            lock: grant.map(|g| g.token),
            read_only,
            problem: None,
            confirmed: now,
            renew_at: now + RENEW_SECS,
            renewing: false,
            saving: false,
            newer: None,
            watch_at: now + WATCH_SECS,
            watching: false,
        }
    }

    /// Read-only because of someone else (a viewer, or while they edit): watched for newer versions.
    fn watched(&self) -> bool {
        matches!(self.read_only, Some(ReadOnly::Viewer | ReadOnly::EditedBy(_)))
    }

    /// The account holds the edit lock.
    pub fn holds_lock(&self) -> bool {
        self.lock.is_some()
    }

    fn lose_lock(&mut self, why: ReadOnly) {
        self.lock = None;
        self.renewing = false;
        self.read_only = Some(why);
        self.problem = Some(Problem::LockLost);
    }

    fn json(&self) -> Value {
        let d = &self.document;
        json!({
            "id": d.id, "name": d.name, "version": d.version, "base": self.base, "role": d.role.name(), "link": d.link,
            "owner": d.owner, "updatedAt": d.updated_at, "updatedBy": d.updated_by,
            "lock": d.lock.as_ref().map(|l| json!({"name": l.name, "email": l.email, "expiresAt": l.expires_at, "mine": l.mine})),
            "holdsLock": self.lock.is_some(), "readOnly": self.read_only.as_ref().map(ReadOnly::json),
            "problem": self.problem.as_ref().map(|p| json!({"kind": p.kind(), "message": p.text(), "needsCopy": p.needs_copy()})),
            "saving": self.saving,
            "sharing": {"scope": d.sharing.scope.name(), "role": d.sharing.role.name(), "expiresAt": d.sharing.expires_at},
            "newer": self.newer.as_ref().map(|(v, by)| json!({"version": v, "by": by.as_ref().map(|p| p.shown().to_string())})),
        })
    }
}

/// A request to the server, with what it needs. `Changes` downloads the newest versions with
/// their contents, for Show Changes.
enum Job {
    Upload {
        uid: u64,
        name: String,
        bytes: Vec<u8>,
        snapshot: Arc<Workbook>,
        replaces: Option<(String, Option<Token>)>,
    },
    Save {
        uid: u64,
        id: String,
        bytes: Vec<u8>,
        base: i64,
        lock: Token,
        snapshot: Arc<Workbook>,
    },
    /// `join`: opened from a link (recorded on the server, so it shows under "Shared with me").
    Open {
        id: String,
        version: Option<i64>,
        into: Option<u64>,
        join: bool,
    },
    SetLink {
        id: String,
        scope: LinkScope,
        role: DocRole,
        expires_at: Option<i64>,
    },
    StopSharing {
        id: String,
    },
    Watch {
        uid: u64,
        id: String,
    },
    List,
    People {
        id: String,
    },
    Share {
        id: String,
        email: String,
        role: DocRole,
    },
    Unshare {
        id: String,
        user: i64,
    },
    Versions {
        id: String,
    },
    Changes {
        id: String,
        name: String,
    },
    Restore {
        uid: u64,
        id: String,
        n: i64,
        lock: Option<Token>,
    },
    Renew {
        uid: u64,
        id: String,
        lock: Token,
    },
    Release {
        id: String,
        lock: Token,
    },
}

impl Job {
    fn name(&self) -> &'static str {
        match self {
            Job::Upload { replaces: None, .. } => "upload",
            Job::Upload { replaces: Some(_), .. } => "saveCopy",
            Job::Save { .. } => "save",
            Job::Open { into: None, .. } => "open",
            Job::Open { into: Some(_), .. } => "reopen",
            Job::List => "list",
            Job::People { .. } => "people",
            Job::SetLink { .. } => "link",
            Job::StopSharing { .. } => "stop",
            Job::Watch { .. } => "watch",
            Job::Share { .. } => "add",
            Job::Unshare { .. } => "remove",
            Job::Versions { .. } => "versions",
            Job::Changes { .. } => "changes",
            Job::Restore { .. } => "restore",
            Job::Renew { .. } => "renew",
            Job::Release { .. } => "release",
        }
    }
}

/// A workbook downloaded to open.
struct Opened {
    document: Document,
    bytes: Vec<u8>,
    base: i64,
    lock: Option<LockGrant>,
    read_only: Option<ReadOnly>,
}

/// An upload's outcome: the document, its edit lock and its people.
type UploadResult = std::result::Result<(Document, Option<LockGrant>, Option<Vec<SharePerson>>), DocError>;
/// A restore's outcome: the document, its contents, the version restored and the versions.
type RestoreResult = std::result::Result<(Document, Vec<u8>, i64, Option<Vec<DocVersion>>), DocError>;

/// Show Changes' download: the newest versions, newest first, with their bytes.
type ChangesResult = std::result::Result<Vec<(DocVersion, Vec<u8>)>, DocError>;

/// What a request found.
enum Done {
    Uploaded {
        uid: u64,
        snapshot: Arc<Workbook>,
        copy: bool,
        result: UploadResult,
    },
    Saved {
        uid: u64,
        snapshot: Arc<Workbook>,
        result: std::result::Result<Document, DocError>,
    },
    Opened {
        id: String,
        into: Option<u64>,
        result: std::result::Result<Opened, DocError>,
    },
    Listed(std::result::Result<DocList, DocError>),
    People {
        id: String,
        op: &'static str,
        result: std::result::Result<Vec<SharePerson>, DocError>,
    },
    Versions {
        id: String,
        result: std::result::Result<Vec<DocVersion>, DocError>,
    },
    Changes {
        id: String,
        name: String,
        result: ChangesResult,
    },
    Restored {
        uid: u64,
        result: RestoreResult,
    },
    Renewed {
        uid: u64,
        result: std::result::Result<i64, DocError>,
    },
    Released,
    /// The people with access (and whether links for anyone may be chosen): `people` or `stop`.
    Access {
        id: String,
        op: &'static str,
        result: std::result::Result<Access, DocError>,
    },
    Linked {
        result: std::result::Result<Document, DocError>,
    },
    Watched {
        uid: u64,
        result: std::result::Result<Document, DocError>,
    },
}

async fn perform(docs: Docs, job: Job) -> Done {
    match job {
        Job::Upload { uid, name, bytes, snapshot, replaces } => {
            let result = async {
                let made = docs.upload(&name, bytes).await?;
                let grant = docs.lock(&made.id).await.ok();
                let people = docs.people(&made.id).await.ok();
                if let Some((old, Some(lock))) = &replaces {
                    // The workbook is the copy from now on: the original's lock goes.
                    let _ = docs.release(old, lock).await;
                }
                Ok((made, grant, people))
            }
            .await;
            Done::Uploaded { uid, snapshot, copy: replaces.is_some(), result }
        }
        Job::Save { uid, id, bytes, base, lock, snapshot } => Done::Saved { uid, snapshot, result: docs.save(&id, bytes, base, &lock).await },
        Job::Open { id, version, into, join } => {
            let result = async {
                let document = if join { docs.join(&id).await? } else { docs.get(&id).await? };
                let mut content = docs.content(&id, version).await?;
                let (lock, read_only) = match version {
                    Some(n) => (None, Some(ReadOnly::OldVersion(n))),
                    None if !document.role.can_edit() => (None, Some(ReadOnly::Viewer)),
                    None => match docs.lock(&id).await {
                        Ok(grant) => (Some(grant), None),
                        Err(DocError::Locked(d)) => {
                            let holder =
                                d.as_deref().and_then(Document::held_by_other).or(document.held_by_other()).map(|l| l.person()).unwrap_or_default();
                            (None, Some(ReadOnly::EditedBy(holder)))
                        }
                        Err(DocError::Forbidden(_)) => (None, Some(ReadOnly::Viewer)),
                        Err(e) => return Err(e),
                    },
                };
                // Someone may have saved between the download and the lock: the lock's version wins.
                if let Some(g) = &lock
                    && content.version != Some(g.document.version)
                {
                    content = docs.content(&id, None).await?;
                }
                let base = content.version.or(version).unwrap_or(document.version);
                let document = lock.as_ref().map_or(document, |g| g.document.clone());
                Ok(Opened { document, bytes: content.bytes, base, lock, read_only })
            }
            .await;
            Done::Opened { id, into, result }
        }
        Job::List => Done::Listed(docs.list().await),
        Job::People { id } => {
            let result = docs.access(&id).await;
            Done::Access { id, op: "people", result }
        }
        Job::SetLink { id, scope, role, expires_at } => Done::Linked { result: docs.set_link(&id, scope, role, expires_at).await },
        Job::StopSharing { id } => {
            let result = docs.stop_sharing(&id).await;
            Done::Access { id, op: "stop", result }
        }
        Job::Watch { uid, id } => Done::Watched { uid, result: docs.get(&id).await },
        Job::Share { id, email, role } => {
            let result = docs.share(&id, &email, role).await;
            Done::People { id, op: "add", result }
        }
        Job::Unshare { id, user } => {
            let result = docs.unshare(&id, user).await;
            Done::People { id, op: "remove", result }
        }
        Job::Versions { id } => {
            let result = docs.versions(&id).await;
            Done::Versions { id, result }
        }
        Job::Changes { id, name } => {
            let result = async {
                let versions = docs.versions(&id).await?;
                let mut out = Vec::new();
                // One more than are listed: the oldest listed is compared with the one before it.
                for v in versions.into_iter().take(changes::MAX_VERSIONS + 1) {
                    let bytes = docs.content(&id, Some(v.version)).await?.bytes;
                    out.push((v, bytes));
                }
                Ok(out)
            }
            .await;
            Done::Changes { id, name, result }
        }
        Job::Restore { uid, id, n, lock } => {
            let result = async {
                let document = docs.restore(&id, n, lock.as_ref()).await?;
                let content = docs.content(&id, None).await?;
                let versions = docs.versions(&id).await.ok();
                let base = content.version.unwrap_or(document.version);
                Ok((document, content.bytes, base, versions))
            }
            .await;
            Done::Restored { uid, result }
        }
        Job::Renew { uid, id, lock } => Done::Renewed { uid, result: docs.renew(&id, &lock).await },
        Job::Release { id, lock } => {
            let _ = docs.release(&id, &lock).await;
            Done::Released
        }
    }
}

/// The session's server documents and what the server last said.
#[derive(Default)]
pub struct Cloud {
    factory: Option<TransportFactory>,
    background: Option<Notify>,
    clock: Option<Clock>,
    docs: HashMap<u64, ServerDoc>,
    list: Option<DocList>,
    people: HashMap<String, Vec<SharePerson>>,
    /// Whether the organisation lets links work for anyone, as the server last said.
    anyone_links: bool,
    versions: HashMap<String, Vec<DocVersion>>,
    /// What each version changed (Show Changes), newest first, by document id.
    changes: HashMap<String, Vec<changes::VersionChanges>>,
    /// The requests running now, by name.
    busy: Vec<&'static str>,
    /// The last failure of a request other than Save: (its name, why).
    error: Option<(&'static str, DocError)>,
    /// Results of requests that ran off the UI thread, for the next `share.tick`.
    inbox: Arc<Mutex<Vec<Done>>>,
    /// What happened since the last `share.tick`.
    events: Vec<Value>,
}

impl Cloud {
    /// Requests go through `factory` (tests); `None` is the real server.
    pub fn set_transport(&mut self, factory: Option<TransportFactory>) {
        self.factory = factory;
    }

    /// Requests run off the UI thread and call `notify` when done (`Some`: the window); `None`
    /// finishes them before the command returns (except in the browser, which can't wait).
    pub fn set_background(&mut self, notify: Option<Notify>) {
        self.background = notify;
    }

    /// Uses `clock` for the time (tests); `None` is the system clock.
    pub fn set_clock(&mut self, clock: Option<Clock>) {
        self.clock = clock;
    }

    pub fn now(&self) -> i64 {
        self.clock.as_ref().map_or_else(system_now, |c| c())
    }

    /// The server document behind workbook `uid`, if it is one.
    pub fn doc(&self, uid: u64) -> Option<&ServerDoc> {
        self.docs.get(&uid)
    }

    /// Why workbook `uid` can't be changed now, if it can't.
    pub fn read_only(&self, uid: u64) -> Option<&ReadOnly> {
        self.docs.get(&uid).and_then(|d| d.read_only.as_ref())
    }

    /// `My documents` and `Shared with me` as last fetched.
    pub fn list(&self) -> Option<&DocList> {
        self.list.as_ref()
    }

    /// The people document `id` is shared with, as last fetched.
    pub fn people(&self, id: &str) -> Option<&[SharePerson]> {
        self.people.get(id).map(Vec::as_slice)
    }

    /// Document `id`'s versions, as last fetched.
    pub fn versions(&self, id: &str) -> Option<&[DocVersion]> {
        self.versions.get(id).map(Vec::as_slice)
    }

    /// What the newest versions of document `id` changed, as last compared (Show Changes).
    pub fn changes(&self, id: &str) -> Option<&[changes::VersionChanges]> {
        self.changes.get(id).map(Vec::as_slice)
    }

    /// Whether the organisation lets "Anyone with the link" be chosen, as the server last said.
    pub fn anyone_links(&self) -> bool {
        self.anyone_links
    }

    /// Whether request `name` (or any, for `None`) is running.
    pub fn busy(&self, name: Option<&str>) -> bool {
        name.map_or(!self.busy.is_empty(), |n| self.busy.contains(&n))
    }

    /// The last failure of request `name` (or of any).
    pub fn error(&self, name: Option<&str>) -> Option<&DocError> {
        self.error.as_ref().filter(|(op, _)| name.is_none_or(|n| n == *op)).map(|(_, e)| e)
    }

    /// Whether `share.tick` has something to do now: results to apply, events to report, a lock
    /// to renew or one that ran out.
    pub fn wants_tick(&self) -> bool {
        if !self.events.is_empty() || !self.inbox.lock().unwrap_or_else(PoisonError::into_inner).is_empty() {
            return true;
        }
        let now = self.now();
        self.docs.values().any(|d| {
            (d.lock.is_some() && ((!d.renewing && now >= d.renew_at) || now - d.confirmed >= LOCK_SECS))
                || (d.watched() && !d.watching && now >= d.watch_at)
        })
    }

    /// The requests that give back every edit lock the session holds (`DELETE …/lock` with the
    /// lock token). The browser version sends them with `keepalive` when its tab closes, so the
    /// next person needn't wait for the lock to run out.
    pub fn leave_requests(&self) -> Vec<docs::Request> {
        let mut held: Vec<&ServerDoc> = self.docs.values().filter(|d| d.lock.is_some()).collect();
        held.sort_by(|a, b| a.document.id.cmp(&b.document.id));
        held.into_iter().filter_map(|d| docs::release_request(&d.document.id, d.lock.as_ref()?).ok()).collect()
    }

    /// Seconds until the next look for a newer version of a read-only server document is due.
    pub fn next_watch_in(&self) -> Option<i64> {
        let now = self.now();
        self.docs.values().filter(|d| d.watched()).map(|d| (d.watch_at - now).max(0)).min()
    }

    /// Seconds until the next lock renewal is due, while the session holds a lock.
    pub fn next_renewal_in(&self) -> Option<i64> {
        let now = self.now();
        self.docs.values().filter(|d| d.lock.is_some()).map(|d| (d.renew_at - now).max(0)).min()
    }
}

/// Seconds since 1970 UTC by the system clock.
pub(crate) fn system_now() -> i64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::UNIX_EPOCH.elapsed().map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
    }
    #[cfg(target_arch = "wasm32")]
    {
        // Whole seconds of the browser's clock (milliseconds as an f64).
        let secs = (js_sys::Date::now() / 1000.0).floor();
        if secs.is_finite() && (0.0..9.0e15).contains(&secs) { format!("{secs:.0}").parse().unwrap_or(0) } else { 0 }
    }
}

/// Whether documents on the server can be reached from here: in the browser (the website's
/// session), with a test's transport, or signed in to the account server.
pub fn available(s: &Session) -> std::result::Result<(), String> {
    if s.cloud.factory.is_some() || cfg!(target_arch = "wasm32") {
        return Ok(());
    }
    let server = crate::account::server(s)?;
    // The CLI and MCP haven't looked for the saved sign-in yet (the window has, at start).
    crate::account::restore_once(&server);
    if crate::account::token(&server).is_some() { Ok(()) } else { Err("sign in to TuraOffice first (File › Account)".into()) }
}

pub(crate) fn transport(s: &Session) -> std::result::Result<Arc<dyn Transport>, DocError> {
    if let Some(f) = &s.cloud.factory {
        return Ok(f());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let server = crate::account::server(s).map_err(DocError::Invalid)?;
        let token = crate::account::token(&server).ok_or(DocError::Account(turaexcel_account::Error::NotSignedIn))?;
        Ok(Arc::new(turaexcel_account::HttpDocs::new(&server, token)))
    }
    #[cfg(target_arch = "wasm32")]
    {
        Ok(Arc::new(turaexcel_account::WebDocs))
    }
}

fn failed(e: &DocError) -> EngineError {
    EngineError::Other(e.to_string())
}

/// Starts `job`: off the UI thread in the window and the browser (`{started: true}`), else now
/// (its result).
fn start(s: &mut Session, job: Job) -> Result<Value> {
    let transport = transport(s).map_err(|e| failed(&e))?;
    let name = job.name();
    if !matches!(job, Job::Renew { .. } | Job::Release { .. } | Job::Save { .. }) && s.cloud.error.as_ref().is_some_and(|(op, _)| *op == name) {
        s.cloud.error = None;
    }
    s.cloud.busy.push(name);
    let background = s.cloud.background.clone();
    if background.is_some() || cfg!(target_arch = "wasm32") {
        let inbox = s.cloud.inbox.clone();
        let spawned = docs::spawn(move || {
            Box::pin(async move {
                let done = perform(Docs::new(transport), job).await;
                inbox.lock().unwrap_or_else(PoisonError::into_inner).push(done);
                if let Some(notify) = background {
                    notify();
                }
            })
        });
        if let Err(e) = spawned {
            settle(s, name);
            return Err(EngineError::Other(format!("Couldn't start the request: {e}")));
        }
        return Ok(json!({"started": true}));
    }
    let done = docs::block_on(perform(Docs::new(transport), job));
    apply(s, done)
}

/// Request `name` ended.
fn settle(s: &mut Session, name: &'static str) {
    if let Some(i) = s.cloud.busy.iter().position(|b| *b == name) {
        s.cloud.busy.remove(i);
    }
}

fn event(s: &mut Session, kind: &str, uid: Option<u64>, extra: Value) {
    let mut v = json!({"kind": kind});
    if let Some(u) = uid {
        v["document"] = json!(u);
    }
    if let (Some(o), Value::Object(x)) = (v.as_object_mut(), extra) {
        o.extend(x);
    }
    // Kept for the next `share.tick`; a session nobody ticks (a long MCP run) keeps the latest.
    if s.cloud.events.len() >= MAX_EVENTS {
        s.cloud.events.remove(0);
    }
    s.cloud.events.push(v);
}

/// A failed request other than Save: remembered for its panel and reported.
fn fail(s: &mut Session, op: &'static str, e: DocError) -> Result<Value> {
    let err = failed(&e);
    event(s, "failed", None, json!({"op": op, "message": e.to_string(), "errorKind": e.kind()}));
    log::info!("documents: {op} failed: {}", e.kind());
    s.cloud.error = Some((op, e));
    Err(err)
}

/// `name` without the `.xlsx` the server keeps it with.
fn stem(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(docs::EXTENSION) { name[..name.len() - docs::EXTENSION.len()].to_string() } else { name.to_string() }
}

/// Reads a workbook the server sent (`.xlsx` bytes) in the session's region.
fn read_workbook(s: &Session, name: &str, bytes: &[u8]) -> Result<Workbook> {
    // The server keeps `.xlsx` packages: anything else is not read as some other format (text
    // would otherwise open as a one-cell CSV).
    if turaexcel_xlsx::sniff(bytes) != turaexcel_xlsx::Format::Xlsx {
        return Err(EngineError::Other("it isn't an .xlsx workbook".into()));
    }
    let (mut wb, _warnings) = crate::io::open_bytes_with(name, bytes, None, false)?;
    wb.region = s.region();
    // `CELL("filename")` reports the name it has on the server, with no folder.
    wb.source_path = Some(std::path::PathBuf::from(name));
    Ok(wb)
}

/// Encodes a workbook as the `.xlsx` the server keeps.
fn xlsx_bytes(wb: &Workbook) -> Result<Vec<u8>> {
    crate::io::save_bytes_as(wb, "Book.xlsx", crate::io::FileKind::Xlsx)
}

/// Puts `wb` in place of workbook `uid`'s contents, as saved, with no undo history; the uid (and
/// with it the server document and the windows on it) stays.
fn replace_contents(s: &mut Session, uid: u64, wb: Workbook, title: String) -> bool {
    let Some(i) = index_of(s, uid) else { return false };
    let mut fresh = DocState::new(wb, None, title, crate::Trust::FromFile);
    fresh.uid = uid;
    if let Some(st) = s.docs.get_mut(i) {
        fresh.revision = st.revision.saturating_add(1);
        *st = fresh;
    }
    true
}

/// Opens a workbook the server sent as a new document; its index.
fn add_opened(s: &mut Session, wb: Workbook, title: String) -> usize {
    // Replace an untouched blank Book1, as opening a file does.
    if s.docs.len() == 1
        && s.active().is_some_and(|d| d.path.is_none() && !d.is_dirty() && d.undo.is_empty() && d.wb.sheets.iter().all(|sh| sh.cells.is_empty()))
        && s.cloud.docs.is_empty()
    {
        s.close_document(0);
    }
    s.add_document(DocState::new(wb, None, title, crate::Trust::FromFile))
}

/// Workbook `uid` is saved as `snapshot`: unchanged since, it reads as saved; changed since, the
/// changes stay unsaved.
fn mark_saved(s: &mut Session, uid: u64, snapshot: &Arc<Workbook>) {
    if let Some(st) = s.docs.iter_mut().find(|d| d.uid == uid) {
        st.saved = snapshot.clone();
    }
}

fn index_of(s: &Session, uid: u64) -> Option<usize> {
    s.docs.iter().position(|d| d.uid == uid)
}

/// Puts what a request found into the session; its result for a caller that waited.
fn apply(s: &mut Session, done: Done) -> Result<Value> {
    let now = s.cloud.now();
    match done {
        Done::Uploaded { uid, snapshot, copy, result } => {
            let op = if copy { "saveCopy" } else { "upload" };
            settle(s, op);
            match result {
                Ok((document, grant, people)) => {
                    let id = document.id.clone();
                    let base = document.version;
                    let locked = grant.is_some();
                    let read_only = (!locked).then_some(ReadOnly::LockLost);
                    if let Some(people) = people {
                        s.cloud.people.insert(id.clone(), people);
                    }
                    if index_of(s, uid).is_none() {
                        // Closed meanwhile: it is on the server, but nothing here holds it.
                        if let Some(g) = grant {
                            let _ = start(s, Job::Release { id: id.clone(), lock: g.token });
                        }
                        event(s, "uploaded", None, json!({"id": id}));
                        return Ok(json!({"id": id}));
                    }
                    let title = document.name.clone();
                    let mut sd = ServerDoc::new(document, base, grant, read_only, now);
                    if !locked {
                        sd.problem = Some(Problem::LockLost);
                    }
                    let value = sd.json();
                    s.cloud.docs.insert(uid, sd);
                    if let Some(st) = s.docs.iter_mut().find(|d| d.uid == uid) {
                        st.path = None;
                        st.title = title;
                    }
                    mark_saved(s, uid, &snapshot);
                    event(s, "uploaded", Some(uid), json!({"id": id, "copy": copy}));
                    Ok(json!({"document": value}))
                }
                Err(e) => fail(s, op, e),
            }
        }
        Done::Saved { uid, snapshot, result } => {
            settle(s, "save");
            let Some(sd) = s.cloud.docs.get_mut(&uid) else {
                return Err(EngineError::Other("the workbook is closed".into()));
            };
            sd.saving = false;
            match result {
                Ok(document) => {
                    sd.base = document.version;
                    sd.document = document;
                    sd.problem = None;
                    let version = sd.base;
                    let id = sd.document.id.clone();
                    s.cloud.versions.remove(&id);
                    s.cloud.changes.remove(&id);
                    mark_saved(s, uid, &snapshot);
                    event(s, "saved", Some(uid), json!({"version": version}));
                    Ok(json!({"saved": true, "version": version}))
                }
                Err(e) => {
                    match &e {
                        DocError::Conflict(d) => {
                            sd.problem = Some(Problem::Conflict);
                            sd.document.version = d.version;
                        }
                        DocError::NoLock => sd.lose_lock(ReadOnly::LockLost),
                        DocError::Locked(d) => match d.as_deref().and_then(Document::held_by_other) {
                            Some(l) => {
                                let who = l.person();
                                sd.lose_lock(ReadOnly::EditedBy(who));
                            }
                            None => sd.lose_lock(ReadOnly::LockLost),
                        },
                        other => sd.problem = Some(Problem::Failed { message: other.to_string(), offline: other.is_offline() }),
                    }
                    let message = sd.problem.as_ref().map(Problem::text).unwrap_or_else(|| e.to_string());
                    log::info!("documents: save failed: {}", e.kind());
                    event(s, "saveFailed", Some(uid), json!({"message": message, "errorKind": e.kind()}));
                    Err(EngineError::Other(message))
                }
            }
        }
        Done::Opened { id, into, result } => {
            settle(s, if into.is_some() { "reopen" } else { "open" });
            let op = if into.is_some() { "reopen" } else { "open" };
            let opened = match result {
                Ok(o) => o,
                Err(e) => return fail(s, op, e),
            };
            let workbook = match read_workbook(s, &opened.document.name, &opened.bytes) {
                Ok(wb) => wb,
                Err(e) => {
                    if let Some(g) = opened.lock {
                        let _ = start(s, Job::Release { id: id.clone(), lock: g.token });
                    }
                    return fail(s, op, DocError::Rejected(format!("The workbook on the server couldn't be read: {e}")));
                }
            };
            let title = match &opened.read_only {
                Some(ReadOnly::OldVersion(n)) => format!("{} (version {n}){}", stem(&opened.document.name), docs::EXTENSION),
                _ => opened.document.name.clone(),
            };
            let uid = match into.filter(|u| index_of(s, *u).is_some()) {
                Some(uid) => {
                    replace_contents(s, uid, workbook, title);
                    if let Some(i) = index_of(s, uid) {
                        s.set_active(i);
                    }
                    uid
                }
                None => {
                    let i = add_opened(s, workbook, title);
                    let Some(st) = s.docs.get(i) else { return Err(EngineError::Other("the workbook didn't open".into())) };
                    let uid = st.uid;
                    s.set_active(i);
                    uid
                }
            };
            let sd = ServerDoc::new(opened.document, opened.base, opened.lock, opened.read_only, now);
            let value = sd.json();
            s.cloud.docs.insert(uid, sd);
            event(s, "opened", Some(uid), json!({"id": id}));
            Ok(json!({"document": index_of(s, uid), "server": value}))
        }
        Done::Listed(result) => {
            settle(s, "list");
            match result {
                Ok(list) => {
                    let v = list_json(&list);
                    s.cloud.list = Some(list);
                    Ok(v)
                }
                Err(e) => fail(s, "list", e),
            }
        }
        Done::People { id, op, result } => {
            settle(s, op);
            match result {
                Ok(people) => {
                    let v = json!({"people": people});
                    s.cloud.people.insert(id, people);
                    if op != "people" {
                        event(s, "shared", None, json!({"op": op}));
                    }
                    Ok(v)
                }
                Err(e) => fail(s, op, e),
            }
        }
        Done::Versions { id, result } => {
            settle(s, "versions");
            match result {
                Ok(versions) => {
                    let v = json!({"versions": versions});
                    s.cloud.versions.insert(id, versions);
                    Ok(v)
                }
                Err(e) => fail(s, "versions", e),
            }
        }
        Done::Changes { id, name, result } => {
            settle(s, "changes");
            match result {
                Ok(found) => compared(s, id, &name, found),
                Err(e) => fail(s, "changes", e),
            }
        }
        Done::Restored { uid, result } => {
            settle(s, "restore");
            match result {
                Ok((document, bytes, base, versions)) => {
                    let workbook = match read_workbook(s, &document.name, &bytes) {
                        Ok(wb) => wb,
                        Err(e) => return fail(s, "restore", DocError::Rejected(format!("The restored version couldn't be read: {e}"))),
                    };
                    let id = document.id.clone();
                    if let Some(v) = versions {
                        s.cloud.versions.insert(id.clone(), v);
                    }
                    s.cloud.changes.remove(&id);
                    let title = document.name.clone();
                    replace_contents(s, uid, workbook, title);
                    if let Some(sd) = s.cloud.docs.get_mut(&uid) {
                        sd.base = base;
                        sd.document = document;
                        sd.problem = None;
                    }
                    event(s, "restored", Some(uid), json!({"version": base}));
                    Ok(json!({"restored": true, "version": base}))
                }
                Err(e) => fail(s, "restore", e),
            }
        }
        Done::Renewed { uid, result } => {
            settle(s, "renew");
            let Some(sd) = s.cloud.docs.get_mut(&uid) else { return Ok(Value::Null) };
            sd.renewing = false;
            if sd.lock.is_none() {
                return Ok(Value::Null);
            }
            match result {
                Ok(_) => {
                    sd.confirmed = now;
                    Ok(json!({"renewed": true}))
                }
                Err(e) if e.is_offline() || matches!(e, DocError::Account(_)) => {
                    // Tried again at the next renewal; the lock is given up only once it has run out.
                    if now - sd.confirmed >= LOCK_SECS {
                        sd.lose_lock(ReadOnly::LockLost);
                        lock_lost(s, uid);
                    }
                    Ok(json!({"renewed": false}))
                }
                Err(_) => {
                    sd.lose_lock(ReadOnly::LockLost);
                    lock_lost(s, uid);
                    Ok(json!({"renewed": false}))
                }
            }
        }
        Done::Released => {
            settle(s, "release");
            Ok(Value::Null)
        }
        Done::Access { id, op, result } => {
            settle(s, op);
            match result {
                Ok(access) => {
                    let v = json!({"people": access.people, "anyoneLinks": access.anyone_links});
                    s.cloud.anyone_links = access.anyone_links;
                    s.cloud.people.insert(id.clone(), access.people);
                    if op == "stop" {
                        for d in s.cloud.docs.values_mut().filter(|d| d.document.id == id) {
                            d.document.sharing = docs::Sharing::default();
                        }
                        event(s, "shared", None, json!({"op": op}));
                    }
                    Ok(v)
                }
                Err(e) => fail(s, op, e),
            }
        }
        Done::Linked { result } => {
            settle(s, "link");
            match result {
                Ok(document) => {
                    let id = document.id.clone();
                    let sharing = document.sharing;
                    for d in s.cloud.docs.values_mut().filter(|d| d.document.id == id) {
                        d.document.sharing = sharing;
                    }
                    event(s, "shared", None, json!({"op": "link"}));
                    // Who opened the link may have changed (back to named people forgets them).
                    let _ = start(s, Job::People { id });
                    Ok(json!({"sharing": {"scope": sharing.scope.name(), "role": sharing.role.name(), "expiresAt": sharing.expires_at}}))
                }
                Err(e) => fail(s, "link", e),
            }
        }
        Done::Watched { uid, result } => {
            settle(s, "watch");
            let Some(sd) = s.cloud.docs.get_mut(&uid) else { return Ok(Value::Null) };
            sd.watching = false;
            sd.watch_at = now + WATCH_SECS;
            // A failed look is tried again at the next one; it changes nothing here.
            let Ok(document) = result else { return Ok(Value::Null) };
            if !sd.watched() || document.version <= sd.base || sd.newer.as_ref().is_some_and(|(v, _)| *v >= document.version) {
                return Ok(Value::Null);
            }
            let version = document.version;
            let by = document.updated_by.clone();
            sd.newer = Some((version, by.clone()));
            sd.document.version = version;
            sd.document.updated_by = by.clone();
            event(s, "newer", Some(uid), json!({"version": version, "by": by.as_ref().map(|p| p.shown().to_string())}));
            Ok(json!({"newer": version}))
        }
    }
}

fn lock_lost(s: &mut Session, uid: u64) {
    let text = ReadOnly::LockLost.text();
    s.ui_requests.push(crate::UiRequest::Message(text.clone()));
    event(s, "lockLost", Some(uid), json!({"message": text}));
}

fn list_json(list: &DocList) -> Value {
    json!({"owned": list.owned, "shared": list.shared})
}

/// The workbook a command acts on: `document` (a uid) when given, else the active one.
pub(crate) fn target(s: &Session, p: &Value) -> Result<u64> {
    match p.get("document").and_then(Value::as_u64) {
        Some(uid) if index_of(s, uid).is_some() => Ok(uid),
        Some(_) => Err(EngineError::Other("there is no open workbook with that `document`".into())),
        None => s.active().map(|d| d.uid).ok_or(EngineError::NoDocument),
    }
}

/// The server document behind workbook `uid`, or the reason there is none.
fn server_doc(s: &Session, uid: u64) -> Result<&ServerDoc> {
    s.cloud.docs.get(&uid).ok_or_else(|| EngineError::Other("this workbook isn't on the TuraOffice server: share it first".into()))
}

/// Shares workbook `uid` to the server as `name` (`share.upload`), or saves a copy of it there
/// that it then is (`share.saveCopy`).
pub(crate) fn upload(s: &mut Session, uid: u64, name: Option<&str>, copy: bool) -> Result<Value> {
    let st = s.docs.iter().find(|d| d.uid == uid).ok_or(EngineError::NoDocument)?;
    let existing = s.cloud.docs.get(&uid);
    if existing.is_some() && !copy {
        return Err(EngineError::Other("this workbook is already on the TuraOffice server".into()));
    }
    let fallback = match existing {
        Some(sd) => format!("{} (copy)", stem(&sd.document.name)),
        None => st.display_title(),
    };
    let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => check_name(n).map_err(|e| failed(&e))?,
        None => default_name(&fallback),
    };
    let snapshot = st.wb.clone();
    let bytes = xlsx_bytes(&snapshot)?;
    let replaces = existing.map(|sd| (sd.document.id.clone(), sd.lock.clone()));
    start(s, Job::Upload { uid, name, bytes, snapshot, replaces })
}

/// Saves workbook `uid` to the server (`share.save`).
pub(crate) fn save(s: &mut Session, uid: u64) -> Result<Value> {
    let sd = server_doc(s, uid)?;
    if let Some(why) = &sd.read_only {
        return Err(EngineError::Other(format!("{} Save a copy on the server or to this computer.", why.text())));
    }
    if sd.saving {
        return Ok(json!({"started": true, "saving": true}));
    }
    if let Some(p) = sd.problem.as_ref().filter(|p| p.needs_copy()) {
        return Err(EngineError::Other(p.text()));
    }
    let Some(lock) = sd.lock.clone() else {
        return Err(EngineError::Other(Problem::LockLost.text()));
    };
    let (id, base) = (sd.document.id.clone(), sd.base);
    let st = s.docs.iter().find(|d| d.uid == uid).ok_or(EngineError::NoDocument)?;
    let snapshot = st.wb.clone();
    let bytes = xlsx_bytes(&snapshot)?;
    if let Some(sd) = s.cloud.docs.get_mut(&uid) {
        sd.saving = true;
    }
    let r = start(s, Job::Save { uid, id, bytes, base, lock, snapshot });
    if r.is_err()
        && let Some(sd) = s.cloud.docs.get_mut(&uid)
    {
        // Not started at all (no transport): nothing is on its way.
        if !s.cloud.busy.contains(&"save") {
            sd.saving = false;
        }
    }
    r
}

/// Opens document `id` from the server (`share.open`); `version` opens that earlier version to view.
pub(crate) fn open(s: &mut Session, id: &str, version: Option<i64>) -> Result<Value> {
    docs::check_id(id).map_err(|e| failed(&e))?;
    if version.is_none()
        && let Some((&uid, _)) = s.cloud.docs.iter().find(|(_, d)| d.document.id == id && !matches!(d.read_only, Some(ReadOnly::OldVersion(_))))
        && let Some(i) = index_of(s, uid)
    {
        // Already open here: shown, not opened twice.
        s.set_active(i);
        return Ok(json!({"document": i, "alreadyOpen": true}));
    }
    start(s, Job::Open { id: id.to_string(), version, into: None, join: false })
}

/// Opens the document behind a link someone sent (`share.openLink`): `…/d/<id>`, `…?doc=<id>` or
/// the id itself. The server records that the account came through the link.
pub(crate) fn open_link(s: &mut Session, link: &str) -> Result<Value> {
    let id =
        docs::id_from_link(link).ok_or_else(|| EngineError::Other("That isn't a TuraOffice link. Paste the whole link someone sent you.".into()))?;
    if let Some((&uid, _)) = s.cloud.docs.iter().find(|(_, d)| d.document.id == id && !matches!(d.read_only, Some(ReadOnly::OldVersion(_))))
        && let Some(i) = index_of(s, uid)
    {
        s.set_active(i);
        return Ok(json!({"document": i, "alreadyOpen": true}));
    }
    start(s, Job::Open { id, version: None, into: None, join: true })
}

/// What the link of workbook `uid` gives (`share.link`, the owner): `scope`, `role`, and for how
/// many days from now (`None`: no end).
pub(crate) fn set_link(s: &mut Session, uid: u64, scope: LinkScope, role: DocRole, days: Option<i64>) -> Result<Value> {
    let sd = server_doc(s, uid)?;
    if sd.document.role != DocRole::Owner {
        return Err(EngineError::Other("only the workbook's owner can change what its link gives".into()));
    }
    if role == DocRole::Owner {
        return Err(EngineError::Other("a link gives viewing or editing".into()));
    }
    if days.is_some_and(|d| !(1..=MAX_LINK_DAYS).contains(&d)) {
        return Err(EngineError::Other(format!("a link works for 1 to {MAX_LINK_DAYS} days")));
    }
    let id = sd.document.id.clone();
    let expires_at = days.map(|d| s.cloud.now() + d * 86_400);
    start(s, Job::SetLink { id, scope, role, expires_at })
}

/// Stops sharing workbook `uid` (`share.stop`, the owner): only the owner keeps access, the link
/// gives nothing and anyone else's edit lock ends.
pub(crate) fn stop_sharing(s: &mut Session, uid: u64) -> Result<Value> {
    let sd = server_doc(s, uid)?;
    if sd.document.role != DocRole::Owner {
        return Err(EngineError::Other("only the workbook's owner can stop sharing it".into()));
    }
    let id = sd.document.id.clone();
    start(s, Job::StopSharing { id })
}

/// Downloads workbook `uid` again and tries the lock (`share.reopen`, the bar's Open again).
pub(crate) fn reopen(s: &mut Session, uid: u64, discard: bool) -> Result<Value> {
    let sd = server_doc(s, uid)?;
    let id = sd.document.id.clone();
    let lock = sd.lock.clone();
    if s.docs.iter().any(|d| d.uid == uid && d.is_dirty()) && !discard {
        return Err(EngineError::Other(
            "the workbook has unsaved changes: save a copy first, or pass {\"discard\": true} to open the server's version instead".into(),
        ));
    }
    if s.cloud.docs.iter().any(|(&other, d)| other != uid && d.document.id == id && !matches!(d.read_only, Some(ReadOnly::OldVersion(_)))) {
        return Err(EngineError::Other("this workbook is already open in another window".into()));
    }
    if let Some(sd) = s.cloud.docs.get_mut(&uid) {
        sd.lock = None;
    }
    if let Some(lock) = lock {
        let _ = start(s, Job::Release { id: id.clone(), lock });
    }
    start(s, Job::Open { id, version: None, into: Some(uid), join: false })
}

/// Fetches the account's documents (`share.list`).
pub(crate) fn list(s: &mut Session) -> Result<Value> {
    start(s, Job::List)
}

/// Fetches, adds to or removes from the people workbook `uid` is shared with.
pub(crate) fn people(s: &mut Session, uid: u64, change: Option<std::result::Result<(String, DocRole), i64>>) -> Result<Value> {
    let sd = server_doc(s, uid)?;
    let id = sd.document.id.clone();
    if change.is_some() && sd.document.role != DocRole::Owner {
        return Err(EngineError::Other("only the workbook's owner can change who it is shared with".into()));
    }
    match change {
        None => start(s, Job::People { id }),
        Some(Ok((email, role))) => start(s, Job::Share { id, email, role }),
        Some(Err(user)) => start(s, Job::Unshare { id, user }),
    }
}

/// Fetches workbook `uid`'s versions (`share.versions`).
pub(crate) fn versions(s: &mut Session, uid: u64) -> Result<Value> {
    let id = server_doc(s, uid)?.document.id.clone();
    start(s, Job::Versions { id })
}

/// Show Changes: downloads the newest versions of workbook `uid` and compares each with the one
/// before it (`review.showChanges`).
pub(crate) fn fetch_changes(s: &mut Session, uid: u64) -> Result<Value> {
    let sd = server_doc(s, uid)?;
    let (id, name) = (sd.document.id.clone(), sd.document.name.clone());
    start(s, Job::Changes { id, name })
}

/// Reads the downloaded versions, compares them and keeps what each changed.
fn compared(s: &mut Session, id: String, name: &str, found: Vec<(DocVersion, Vec<u8>)>) -> Result<Value> {
    let mut versions = Vec::new();
    let mut books = Vec::new();
    for (v, bytes) in found {
        match read_workbook(s, name, &bytes) {
            Ok(wb) => books.push(wb),
            Err(e) => return fail(s, "changes", DocError::Rejected(format!("Version {} couldn't be read: {e}", v.version))),
        }
        versions.push(v);
    }
    let list = changes::of_versions(&versions, &books);
    let v = changes::json(&list, None, None);
    s.cloud.changes.insert(id, list);
    event(s, "changes", None, json!({}));
    Ok(v)
}

/// Opens version `n` of workbook `uid` to view, beside it (`share.versions.open`).
pub(crate) fn open_version(s: &mut Session, uid: u64, n: i64) -> Result<Value> {
    let id = server_doc(s, uid)?.document.id.clone();
    start(s, Job::Open { id, version: Some(n), into: None, join: false })
}

/// Restores version `n` of workbook `uid` as a new version and shows it (`share.restore`).
pub(crate) fn restore(s: &mut Session, uid: u64, n: i64, discard: bool) -> Result<Value> {
    let sd = server_doc(s, uid)?;
    if !sd.document.role.can_edit() {
        return Err(EngineError::Other("viewers can't restore a version".into()));
    }
    if matches!(sd.read_only, Some(ReadOnly::OldVersion(_) | ReadOnly::EditedBy(_))) {
        return Err(EngineError::Other("restore from the workbook itself, while you hold its edit lock".into()));
    }
    let (id, lock) = (sd.document.id.clone(), sd.lock.clone());
    if s.docs.iter().any(|d| d.uid == uid && d.is_dirty()) && !discard {
        return Err(EngineError::Other("the workbook has unsaved changes: save first, or pass {\"discard\": true} to throw them away".into()));
    }
    start(s, Job::Restore { uid, id, n, lock })
}

/// Workbook `uid` stops being a server document (Save As to this computer); its lock goes.
pub(crate) fn detach(s: &mut Session, uid: u64) -> Result<Value> {
    let Some(sd) = s.cloud.docs.remove(&uid) else { return Ok(json!({"detached": false})) };
    if let Some(lock) = sd.lock {
        let _ = start(s, Job::Release { id: sd.document.id, lock });
    }
    Ok(json!({"detached": true}))
}

/// Gives back every lock the session holds (quitting). With `wait` the desktop waits for the
/// server (each request gives up after its timeout).
pub(crate) fn release_all(s: &mut Session, wait: bool) -> Result<Value> {
    let held: Vec<(String, Token)> = s.cloud.docs.values_mut().filter_map(|d| Some((d.document.id.clone(), d.lock.take()?))).collect();
    let n = held.len();
    for (id, lock) in held {
        if wait && !cfg!(target_arch = "wasm32") {
            if let Ok(t) = transport(s) {
                let _ = docs::block_on(perform(Docs::new(t), Job::Release { id, lock }));
            }
        } else {
            let _ = start(s, Job::Release { id, lock });
        }
    }
    Ok(json!({"released": n}))
}

/// A workbook closed: its lock goes back to the server.
pub(crate) fn closed(s: &mut Session, uid: u64) {
    if let Some(sd) = s.cloud.docs.remove(&uid)
        && let Some(lock) = sd.lock
    {
        let _ = start(s, Job::Release { id: sd.document.id, lock });
    }
}

/// `share.tick`: applies finished requests, renews locks that are due, gives up locks that ran
/// out, and reports what happened since the last tick.
pub(crate) fn tick(s: &mut Session) -> Result<Value> {
    let arrived = std::mem::take(&mut *s.cloud.inbox.lock().unwrap_or_else(PoisonError::into_inner));
    for done in arrived {
        let _ = apply(s, done);
    }
    let now = s.cloud.now();
    let mut due = Vec::new();
    let mut lost = Vec::new();
    for (&uid, d) in &mut s.cloud.docs {
        let Some(lock) = d.lock.clone() else { continue };
        if now - d.confirmed >= LOCK_SECS {
            d.lose_lock(ReadOnly::LockLost);
            lost.push(uid);
        } else if !d.renewing && now >= d.renew_at {
            d.renewing = true;
            d.renew_at = now + RENEW_SECS;
            due.push((uid, d.document.id.clone(), lock));
        }
    }
    for uid in lost {
        lock_lost(s, uid);
    }
    for (uid, id, lock) in due {
        if start(s, Job::Renew { uid, id, lock }).is_err()
            && let Some(d) = s.cloud.docs.get_mut(&uid)
        {
            d.renewing = false;
        }
    }
    watch(s, now);
    Ok(json!({"events": std::mem::take(&mut s.cloud.events)}))
}

/// Asks, every [`WATCH_SECS`], whether someone saved a newer version of a read-only server
/// document; when they did, `newer` says so and the bar offers Open again. Nothing is replaced on
/// its own, so nothing anyone typed is lost.
fn watch(s: &mut Session, now: i64) {
    let mut due = Vec::new();
    for (&uid, d) in &mut s.cloud.docs {
        if d.watched() && !d.watching && now >= d.watch_at {
            d.watching = true;
            d.watch_at = now + WATCH_SECS;
            due.push((uid, d.document.id.clone()));
        }
    }
    for (uid, id) in due {
        if start(s, Job::Watch { uid, id }).is_err()
            && let Some(d) = s.cloud.docs.get_mut(&uid)
        {
            d.watching = false;
        }
    }
}

/// `share.status`: the server document behind workbook `uid` (if any) and what the server
/// last said. Never a token.
pub(crate) fn status(s: &Session, uid: Option<u64>) -> Value {
    let c = &s.cloud;
    let doc = uid.and_then(|u| c.docs.get(&u));
    let id = doc.map(|d| d.document.id.as_str());
    json!({
        "available": available(s).is_ok(),
        "unavailableReason": available(s).err(),
        "busy": c.busy,
        "error": c.error.as_ref().map(|(_, e)| e.to_string()),
        "errorOp": c.error.as_ref().map(|(op, _)| op),
        "errorKind": c.error.as_ref().map(|(_, e)| e.kind()),
        "server": doc.map(ServerDoc::json),
        "people": id.and_then(|i| c.people.get(i)),
        "anyoneLinks": c.anyone_links,
        "versions": id.and_then(|i| c.versions.get(i)),
        "list": c.list.as_ref().map(list_json),
    })
}
