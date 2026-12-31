//! Documents on the TuraOffice server (File › Share, File › Open › TuraOffice, File › Info ›
//! Version history), as `docs/shared-documents.md` in TuraOffice sets them out. The requests are
//! [`turaword_account::documents`]'s; this module keeps what each open document knows of its copy
//! on the server ([`ServerLink`]) and what the session last fetched ([`Hub`]).
//!
//! Requests never hold up the window: there ([`set_notify`]) each runs on a thread of its own on
//! the desktop, and asynchronously in the browser, and its answer waits in the session's inbox
//! until [`poll`] applies it (the window calls it every frame). The CLI, MCP and tests set no
//! notifier: a request then finishes before its command returns, and the command answers with
//! what it found.
//!
//! A server document saves to the server: `PUT` with the version it was opened or last saved as
//! and the edit lock's token. A newer version on the server or a lost lock is never overwritten:
//! the document keeps its changes and offers a copy on the server or on this computer. A save the
//! network lost keeps the changes too and is tried again on the next Save. The lock is renewed
//! every [`RENEW_SECONDS`] ([`tick`]) and let go when the document closes; when it can't be
//! renewed for longer than it lasts, the document turns read-only.

use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use turaword_account::Token;
use turaword_account::documents::{
    Access, Client, Content, DocError, Document, LOCK_SECONDS, LinkScope, Lists, Lock, RENEW_SECONDS, Role, SharePerson, Sharing, Transport, Version,
};

use crate::{CmdError, Session};

/// The app id the server files TuraWord's documents under.
pub const APP: &str = turaword_account::APP_ID;
/// The format TuraWord keeps on the server.
pub const EXTENSION: &str = "docx";
/// How often a server document open read-only asks whether someone saved a newer version, in
/// seconds.
pub const WATCH_SECONDS: u64 = 30;

/// How long after a failed lock renewal (no network, a server error) the next one is tried, so a
/// failing server is not asked again on every frame while the lock still lasts.
pub const RENEW_RETRY_SECONDS: u64 = 10;

/// Called when an answer arrives (the window repaints).
pub type Notify = Arc<dyn Fn() + Send + Sync>;
/// Makes the transport requests go through (tests give the in-memory server).
pub type TransportFactory = Arc<dyn Fn() -> Box<dyn Transport> + Send + Sync>;

/// Why a server document can't be changed here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadOnly {
    /// The person may only view it.
    Viewer,
    /// Someone else holds the edit lock: their name.
    EditedBy(String),
    /// This app held the lock and lost it: the changes stay for a copy.
    LockLost,
    /// An earlier version opened to look at.
    OldVersion(u64),
}

impl ReadOnly {
    fn kind(&self) -> &'static str {
        match self {
            ReadOnly::Viewer => "viewer",
            ReadOnly::EditedBy(_) => "editedBy",
            ReadOnly::LockLost => "lockLost",
            ReadOnly::OldVersion(_) => "oldVersion",
        }
    }

    /// The bar's words (English keys; `{name}` and `{version}` filled in by the reader).
    pub fn message(&self) -> &'static str {
        match self {
            ReadOnly::Viewer => "You can view this document.",
            ReadOnly::EditedBy(_) => "{name} is editing this document. You can view it.",
            ReadOnly::LockLost => "The edit lock was lost, so this document is read-only now. Your changes are kept: save them as a copy.",
            ReadOnly::OldVersion(_) => "This is version {version}, read-only.",
        }
    }
}

/// What the last save to the server ran into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Someone saved a newer version meanwhile: the version on the server now.
    Conflict(u64),
    /// The edit lock was lost.
    LockLost,
    /// The network: the changes are kept and the next Save tries again.
    Offline,
}

impl Problem {
    fn kind(&self) -> &'static str {
        match self {
            Problem::Conflict(_) => "conflict",
            Problem::LockLost => "lockLost",
            Problem::Offline => "offline",
        }
    }
}

/// What an open document knows of its copy on the server.
#[derive(Clone, Debug)]
pub struct ServerLink {
    pub id: String,
    /// The file name on the server (`Report.docx`).
    pub name: String,
    /// The version it was opened or last saved as: the next save's `If-Match`.
    pub version: u64,
    pub role: Role,
    /// The link people send (`https://…/d/<id>`).
    pub link: String,
    /// What the link gives.
    pub sharing: Sharing,
    /// A newer version someone saved on the server since this one was opened (shown read-only
    /// documents only): its number and who saved it.
    pub newer: Option<(u64, String)>,
    /// When the server was last asked about a newer version (Unix seconds).
    watched_at: u64,
    watching: bool,
    /// The edit lock this app holds.
    lock: Option<Token>,
    /// When the lock was last taken or renewed (Unix seconds).
    renewed_at: u64,
    renewing: bool,
    /// When a renewal was last sent (Unix seconds, the clock [`tick`] is given); after one that
    /// failed, the next waits [`RENEW_RETRY_SECONDS`] from it.
    renew_tried_at: u64,
    saving: bool,
    pub read_only: Option<ReadOnly>,
    pub problem: Option<Problem>,
}

impl ServerLink {
    fn new(doc: &Document) -> ServerLink {
        ServerLink {
            id: doc.id.clone(),
            name: doc.name.clone(),
            version: doc.version,
            role: doc.role,
            link: doc.link.clone(),
            sharing: doc.sharing,
            newer: None,
            watched_at: crate::cmd::now_unix(),
            watching: false,
            lock: None,
            renewed_at: 0,
            renewing: false,
            renew_tried_at: 0,
            saving: false,
            read_only: None,
            problem: None,
        }
    }

    /// Holds the edit lock.
    pub fn editing(&self) -> bool {
        self.lock.is_some()
    }

    fn take_lock(&mut self, lock: Lock) {
        self.lock = Some(lock.token);
        self.renewed_at = crate::cmd::now_unix();
        self.version = lock.document.version;
        self.read_only = None;
    }

    fn lose_lock(&mut self) {
        self.lock = None;
        self.renewing = false;
        self.read_only = Some(ReadOnly::LockLost);
    }
}

/// The session's side of server documents: how requests travel, the answers waiting to be
/// applied, and what was fetched last.
#[derive(Default)]
pub struct Hub {
    factory: Option<TransportFactory>,
    notify: Option<Notify>,
    inbox: Arc<Mutex<Vec<Arrival>>>,
    /// The requests running now, by name.
    running: Vec<&'static str>,
    lists: Option<Lists>,
    /// (document id on the server, people)
    people: Option<(String, Vec<SharePerson>)>,
    /// The organisation allows links that work for anyone (from the last people answer).
    anyone_links: bool,
    versions: Option<(String, Vec<Version>)>,
    /// How the last request failed, until the next one starts.
    error: Option<String>,
    /// Something to say about a request that worked.
    notice: Option<String>,
}

/// Makes requests go through `factory` (`None`: HTTP with the signed-in account on the desktop,
/// `fetch` in the browser).
pub fn set_transport(s: &mut Session, factory: Option<TransportFactory>) {
    s.server_hub.factory = factory;
}

/// Run requests in the background, calling `notify` as each answer arrives (`Some`: the window),
/// or finish them before the command returns (`None`).
pub fn set_notify(s: &mut Session, notify: Option<Notify>) {
    s.server_hub.notify = notify;
}

/// The notifier the window set ([`set_notify`]), which the template library's requests share.
pub(crate) fn notifier(s: &Session) -> Option<Notify> {
    s.server_hub.notify.clone()
}

/// A request and what it needs.
enum Op {
    List,
    /// Uploads the document as a new one on the server, takes its lock and asks who it's shared with.
    Upload {
        name: String,
        bytes: Vec<u8>,
        rev: u64,
    },
    /// Downloads a document (the current version, or `version` read-only) and, for an editor, takes the lock.
    Open {
        id: String,
        version: Option<u64>,
    },
    /// Downloads it again into the same open document (Open again).
    Reopen {
        id: String,
    },
    Save {
        id: String,
        bytes: Vec<u8>,
        if_match: u64,
        lock: Token,
        rev: u64,
    },
    Renew {
        id: String,
        lock: Token,
    },
    Release {
        id: String,
        lock: Token,
    },
    People {
        id: String,
    },
    Share {
        id: String,
        email: String,
        role: Role,
    },
    Unshare {
        id: String,
        user_id: i64,
    },
    /// Sets what the link gives.
    SetLink {
        id: String,
        scope: LinkScope,
        role: Role,
        expires_at: Option<i64>,
    },
    /// Stops sharing: only the owner keeps access.
    StopSharing {
        id: String,
    },
    /// Opens a link someone sent: joins it, then opens the document like [`Op::Open`].
    Join {
        id: String,
    },
    /// Asks whether someone saved a newer version of a document open read-only.
    Watch {
        id: String,
    },
    Versions {
        id: String,
    },
    Restore {
        id: String,
        version: u64,
        lock: Option<Token>,
    },
}

/// Who may edit a document just downloaded.
enum Editing {
    Mine(Box<Lock>),
    Viewer,
    HeldBy(String),
}

enum Outcome {
    Listed(Lists),
    Uploaded { doc: Box<Document>, lock: Option<Box<Lock>>, people: Vec<SharePerson>, rev: u64 },
    Opened { doc: Box<Document>, content: Content, editing: Editing, version: Option<u64> },
    Reopened { doc: Box<Document>, content: Content, editing: Editing },
    Saved { doc: Box<Document>, rev: u64 },
    Renewed,
    Released,
    People { id: String, people: Vec<SharePerson> },
    Access { id: String, access: Access },
    Stopped { id: String, access: Access },
    Linked { doc: Box<Document> },
    Watched { doc: Box<Document> },
    Versions { id: String, list: Vec<Version> },
    Restored { doc: Box<Document>, content: Content },
}

struct Arrival {
    name: &'static str,
    /// The open document the answer is for (`None`: the session's, or a new document).
    target: Option<u64>,
    result: Result<Outcome, DocError>,
}

/// After a download, an editor tries to take the lock.
async fn take_lock(c: &Client<'_>, doc: &Document) -> Result<Editing, DocError> {
    if !doc.role.may_edit() {
        return Ok(Editing::Viewer);
    }
    match c.lock(&doc.id).await {
        Ok(lock) => Ok(Editing::Mine(Box::new(lock))),
        Err(DocError::Locked(d)) => Ok(Editing::HeldBy(d.lock.map(|l| if l.name.is_empty() { l.email } else { l.name }).unwrap_or_default())),
        Err(e) => Err(e),
    }
}

async fn perform(c: &Client<'_>, op: Op) -> Result<Outcome, DocError> {
    match op {
        Op::List => c.list().await.map(Outcome::Listed),
        Op::Upload { name, bytes, rev } => {
            let doc = c.create(&name, bytes).await?;
            let lock = c.lock(&doc.id).await.ok().map(Box::new);
            let people = c.people(&doc.id).await.unwrap_or_default();
            Ok(Outcome::Uploaded { doc: Box::new(doc), lock, people, rev })
        }
        Op::Open { id, version } => {
            let doc = c.get(&id).await?;
            let content = c.content(&id, version).await?;
            let editing = if version.is_some() { Editing::Viewer } else { take_lock(c, &doc).await? };
            Ok(Outcome::Opened { doc: Box::new(doc), content, editing, version })
        }
        Op::Reopen { id } => {
            let doc = c.get(&id).await?;
            let content = c.content(&id, None).await?;
            let editing = take_lock(c, &doc).await?;
            Ok(Outcome::Reopened { doc: Box::new(doc), content, editing })
        }
        Op::Save { id, bytes, if_match, lock, rev } => {
            c.save(&id, bytes, if_match, &lock).await.map(|doc| Outcome::Saved { doc: Box::new(doc), rev })
        }
        Op::Renew { id, lock } => c.renew(&id, &lock).await.map(|_| Outcome::Renewed),
        Op::Release { id, lock } => c.release(&id, &lock).await.map(|()| Outcome::Released),
        Op::People { id } => c.access(&id).await.map(|access| Outcome::Access { id, access }),
        Op::SetLink { id, scope, role, expires_at } => {
            c.set_link(&id, scope, role, expires_at).await.map(|doc| Outcome::Linked { doc: Box::new(doc) })
        }
        Op::StopSharing { id } => c.stop_sharing(&id).await.map(|access| Outcome::Stopped { id, access }),
        Op::Join { id } => {
            let doc = c.join(&id).await?;
            let content = c.content(&id, None).await?;
            let editing = take_lock(c, &doc).await?;
            Ok(Outcome::Opened { doc: Box::new(doc), content, editing, version: None })
        }
        Op::Watch { id } => c.get(&id).await.map(|doc| Outcome::Watched { doc: Box::new(doc) }),
        Op::Share { id, email, role } => c.share(&id, &email, role).await.map(|people| Outcome::People { id, people }),
        Op::Unshare { id, user_id } => c.unshare(&id, user_id).await.map(|people| Outcome::People { id, people }),
        Op::Versions { id } => c.versions(&id).await.map(|list| Outcome::Versions { id, list }),
        Op::Restore { id, version, lock } => {
            let doc = c.restore(&id, version, lock.as_ref()).await?;
            let content = c.content(&id, None).await?;
            Ok(Outcome::Restored { doc: Box::new(doc), content })
        }
    }
}

async fn run(
    transport: Box<dyn Transport>,
    op: Op,
    name: &'static str,
    target: Option<u64>,
    inbox: Arc<Mutex<Vec<Arrival>>>,
    notify: Option<Notify>,
) {
    let result = perform(&Client::new(transport.as_ref(), APP), op).await;
    inbox.lock().unwrap_or_else(PoisonError::into_inner).push(Arrival { name, target, result });
    if let Some(n) = notify {
        n();
    }
}

/// The transport for the session: the factory's, else HTTP as the signed-in account (desktop) or
/// the page's `fetch` (browser).
fn transport(s: &Session) -> Result<Box<dyn Transport>, CmdError> {
    transport_or(s, "Sign in to your TuraOffice account to use documents on the server.")
}

/// [`transport`], saying `signed_out` when nobody is signed in (desktop).
pub(crate) fn transport_or(s: &Session, signed_out: &str) -> Result<Box<dyn Transport>, CmdError> {
    if let Some(f) = &s.server_hub.factory {
        return Ok(f());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let server = crate::account::server(s).map_err(CmdError::Failed)?;
        let token = crate::account::token(&server).ok_or_else(|| CmdError::Failed(signed_out.into()))?;
        Ok(Box::new(turaword_account::documents::HttpTransport::new(&server, Some(token))))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = signed_out;
        Ok(Box::new(turaword_account::documents::FetchTransport::from_page()))
    }
}

/// Starts `op`: in the background when a notifier is set, else to its end now (its answer is
/// applied before this returns). `quiet` requests (lock renewal and release) leave the last
/// error as it was.
fn start(s: &mut Session, name: &'static str, target: Option<u64>, op: Op, quiet: bool) -> Result<(), CmdError> {
    let transport = transport(s)?;
    let inbox = s.server_hub.inbox.clone();
    let notify = s.server_hub.notify.clone();
    s.server_hub.running.push(name);
    if !quiet {
        s.server_hub.error = None;
        s.server_hub.notice = None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    match notify {
        Some(notify) => {
            let spawned = std::thread::Builder::new()
                .name("server-documents".into())
                .spawn(move || turaword_account::documents::block_on(run(transport, op, name, target, inbox, Some(notify))));
            if let Err(e) = spawned {
                s.server_hub.running.retain(|n| *n != name);
                return Err(CmdError::Failed(format!("Couldn't start the request: {e}")));
            }
        }
        None => turaword_account::documents::block_on(run(transport, op, name, target, inbox, None)),
    }
    #[cfg(target_arch = "wasm32")]
    turaword_account::documents::spawn(run(transport, op, name, target, inbox, notify));
    poll(s);
    Ok(())
}

/// Whether requests finish before their command returns (no notifier: the CLI, MCP, tests).
fn finishes_now(s: &Session) -> bool {
    cfg!(not(target_arch = "wasm32")) && s.server_hub.notify.is_none()
}

/// Applies the answers that arrived. Returns whether any did. The window calls it every frame.
pub fn poll(s: &mut Session) -> bool {
    let arrived = std::mem::take(&mut *s.server_hub.inbox.lock().unwrap_or_else(PoisonError::into_inner));
    let any = !arrived.is_empty();
    for a in arrived {
        if let Some(at) = s.server_hub.running.iter().position(|n| *n == a.name) {
            s.server_hub.running.remove(at);
        }
        apply(s, a);
    }
    any
}

/// The document `target` names, active for `f`; nothing happens when it closed meanwhile.
fn on_document(s: &mut Session, target: Option<u64>, f: impl FnOnce(&mut Session)) {
    match target {
        Some(id) if s.is_open(id) => {
            let _ = s.with_document(id, f);
        }
        Some(_) => {}
        None => f(s),
    }
}

/// The name the title bar shows for server document `name`: without its extension.
fn stem(name: &str) -> String {
    std::path::Path::new(name).file_stem().map_or_else(|| name.to_string(), |s| s.to_string_lossy().to_string())
}

/// Puts downloaded bytes in the active document, or a new one beside it (an untouched blank
/// document gives way), named after the server document.
fn show_download(s: &mut Session, doc: &Document, content: &Content, in_place: bool) -> Result<(), String> {
    let (opened, _) = crate::io::open_bytes_in(&doc.name, &content.bytes, None, &s.region())?;
    if in_place || s.used_because().is_none() {
        s.set_document(opened);
    } else {
        s.add_opened_document(opened);
    }
    s.path = None;
    s.file_name = Some(stem(&doc.name));
    Ok(())
}

fn editing_into(link: &mut ServerLink, editing: Editing) {
    match editing {
        Editing::Mine(lock) => link.take_lock(*lock),
        Editing::Viewer => link.read_only = Some(ReadOnly::Viewer),
        Editing::HeldBy(name) => link.read_only = Some(ReadOnly::EditedBy(name)),
    }
}

fn apply(s: &mut Session, a: Arrival) {
    let target = a.target;
    match a.result {
        Ok(Outcome::Listed(lists)) => s.server_hub.lists = Some(lists),
        Ok(Outcome::Uploaded { doc, lock, people, rev }) => {
            s.server_hub.people = Some((doc.id.clone(), people));
            let message =
                if lock.is_some() { "Saved on the TuraOffice server. Save now goes to the server." } else { "Saved on the TuraOffice server." };
            s.server_hub.notice = Some(message.into());
            on_document(s, target, |s| {
                let mut link = ServerLink::new(&doc);
                if let Some(lock) = lock {
                    link.take_lock(*lock);
                }
                s.server = Some(Box::new(link));
                s.path = None;
                s.file_name = Some(stem(&doc.name));
                if s.rev() == rev {
                    s.dirty = false;
                }
                s.status = message.into();
            });
        }
        Ok(Outcome::Opened { doc, content, editing, version }) => {
            if let Err(e) = show_download(s, &doc, &content, false) {
                s.server_hub.error = Some(e);
                return;
            }
            let mut link = ServerLink::new(&doc);
            link.version = content.version;
            match version {
                Some(n) => {
                    link.read_only = Some(ReadOnly::OldVersion(n));
                    s.file_name = Some(format!("{} (version {n})", stem(&doc.name)));
                }
                None => editing_into(&mut link, editing),
            }
            s.server = Some(Box::new(link));
            s.status = format!("Opened {} from the TuraOffice server", doc.name);
        }
        Ok(Outcome::Reopened { doc, content, editing }) => on_document(s, target, |s| {
            if let Err(e) = show_download(s, &doc, &content, true) {
                s.server_hub.error = Some(e);
                return;
            }
            let mut link = ServerLink::new(&doc);
            link.version = content.version;
            editing_into(&mut link, editing);
            s.server = Some(Box::new(link));
        }),
        Ok(Outcome::Saved { doc, rev }) => on_document(s, target, |s| {
            if let Some(link) = s.server.as_mut() {
                link.saving = false;
                link.version = doc.version;
                link.name = doc.name.clone();
                link.problem = None;
            }
            if s.rev() == rev {
                s.dirty = false;
            }
            s.status = format!("Saved to the TuraOffice server (version {})", doc.version);
        }),
        Ok(Outcome::Renewed) => on_document(s, target, |s| {
            if let Some(link) = s.server.as_mut() {
                link.renewing = false;
                link.renewed_at = crate::cmd::now_unix();
            }
        }),
        Ok(Outcome::Released) => {}
        Ok(Outcome::People { id, people }) => s.server_hub.people = Some((id, people)),
        Ok(Outcome::Access { id, access }) => {
            s.server_hub.anyone_links = access.anyone_links;
            s.server_hub.people = Some((id, access.people));
        }
        Ok(Outcome::Stopped { id, access }) => {
            for (_, link) in s.server_links_mut() {
                if let Some(l) = link.as_mut().filter(|l| l.id == id) {
                    l.sharing.scope = LinkScope::People;
                }
            }
            s.server_hub.people = Some((id, access.people));
            s.server_hub.notice = Some("The document is no longer shared. Only you can open it.".into());
        }
        Ok(Outcome::Linked { doc }) => {
            for (_, link) in s.server_links_mut() {
                if let Some(l) = link.as_mut().filter(|l| l.id == doc.id) {
                    l.sharing = doc.sharing;
                }
            }
            s.server_hub.notice = Some("The link settings are saved.".into());
            // Who came through the link may have changed.
            let _ = start(s, "people", None, Op::People { id: doc.id.clone() }, true);
        }
        Ok(Outcome::Watched { doc }) => on_document(s, target, |s| {
            if let Some(l) = s.server.as_mut() {
                l.watching = false;
                l.watched_at = crate::cmd::now_unix();
                if doc.version > l.version {
                    let by = doc.updated_by.as_ref().map(|p| if p.name.is_empty() { p.email.clone() } else { p.name.clone() }).unwrap_or_default();
                    l.newer = Some((doc.version, by));
                }
            }
        }),
        Ok(Outcome::Versions { id, list }) => s.server_hub.versions = Some((id, list)),
        Ok(Outcome::Restored { doc, content }) => on_document(s, target, |s| {
            let kept = s.server.take();
            if let Err(e) = show_download(s, &doc, &content, true) {
                s.server = kept;
                s.server_hub.error = Some(e);
                return;
            }
            let mut link = kept.map_or_else(|| ServerLink::new(&doc), |k| *k);
            link.version = content.version;
            link.problem = None;
            s.server = Some(Box::new(link));
            s.server_hub.versions = None;
            s.status = format!("Restored as version {}", doc.version);
        }),
        Err(e) => failed(s, a.name, target, e),
    }
}

fn failed(s: &mut Session, name: &'static str, target: Option<u64>, e: DocError) {
    match name {
        "save" => on_document(s, target, |s| {
            let Some(link) = s.server.as_mut() else { return };
            link.saving = false;
            let message = match &e {
                DocError::Conflict(d) => {
                    link.problem = Some(Problem::Conflict(d.version));
                    "Someone saved a newer version of this document on the server, so yours wasn't saved over it. Save it as a copy on the server or to this computer."
                }
                DocError::NoLock | DocError::Locked(_) => {
                    link.lose_lock();
                    link.problem = Some(Problem::LockLost);
                    "The edit lock was lost, so this document wasn't saved over the server's version. Save it as a copy on the server or to this computer."
                }
                e if e.is_offline() => {
                    link.problem = Some(Problem::Offline);
                    "Saving to the TuraOffice server failed. Your changes are kept; Save again to try once more."
                }
                _ => "",
            };
            let message = if message.is_empty() { e.to_string() } else { message.to_string() };
            s.status = message.clone();
            s.server_hub.error = Some(message);
        }),
        "renew" => on_document(s, target, |s| {
            let Some(link) = s.server.as_mut() else { return };
            link.renewing = false;
            if matches!(e, DocError::NoLock | DocError::Locked(_)) {
                link.lose_lock();
                s.server_hub.error = Some(ReadOnly::LockLost.message().into());
            }
        }),
        "release" => {}
        "watch" => on_document(s, target, |s| {
            if let Some(l) = s.server.as_mut() {
                l.watching = false;
                l.watched_at = crate::cmd::now_unix();
            }
        }),
        _ => s.server_hub.error = Some(e.to_string()),
    }
    log::info!("server documents: {name} failed: {e}");
}

/// Why the active document can't change: it is a server document open read-only.
pub(crate) fn refusal(s: &Session) -> Option<&'static str> {
    s.server.as_ref().and_then(|l| l.read_only.as_ref()).map(|r| match r {
        ReadOnly::Viewer => "you can only view this document on the server",
        ReadOnly::EditedBy(_) => "someone else is editing this document on the server",
        ReadOnly::LockLost => "the edit lock for this document was lost (save a copy)",
        ReadOnly::OldVersion(_) => "this is an earlier version, open read-only",
    })
}

/// The active document's server document, if it is one.
pub fn link(s: &Session) -> Option<&ServerLink> {
    s.server.as_deref()
}

/// The document's bytes as the server keeps them (.docx), with fresh save stamps.
fn docx_bytes(s: &mut Session, name: &str) -> Result<Vec<u8>, CmdError> {
    s.stamp_save();
    let copy = crate::cmd::insert::saved_copy(s);
    let password = s.password.as_ref().map(crate::io::Password::as_str);
    let opts = crate::cmd::file::export_options(s, &Value::Null);
    crate::io::save_bytes_with(name, copy.as_ref().unwrap_or(&s.doc), password, &opts).map_err(CmdError::Failed)
}

/// The name a document gets on the server: `name`, else its title, with `.docx`.
fn upload_name(s: &Session, name: Option<&str>) -> String {
    let base = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => n.to_string(),
        None => s.documents().into_iter().find(|d| d.active).map_or_else(|| "Document".into(), |d| d.title),
    };
    turaword_account::documents::with_extension(&base, EXTENSION)
}

/// File › Share: uploads the active document (unless it is on the server already), which then
/// saves to the server.
pub(crate) fn share_to_server(s: &mut Session, name: Option<&str>) -> Result<Value, CmdError> {
    if s.server.is_some() {
        return Ok(status(s));
    }
    upload(s, name)
}

/// Uploads the active document as a new server document (Save as a copy on the server too).
pub(crate) fn upload(s: &mut Session, name: Option<&str>) -> Result<Value, CmdError> {
    let name = upload_name(s, name);
    turaword_account::documents::check_name(&name).map_err(|e| CmdError::Params(e.to_string()))?;
    let bytes = docx_bytes(s, &name)?;
    let target = Some(s.document_id());
    let rev = s.rev();
    start(s, "upload", target, Op::Upload { name, bytes, rev }, false)?;
    finished(s)
}

/// The status, or the failure when the request finished now and failed.
fn finished(s: &Session) -> Result<Value, CmdError> {
    if finishes_now(s)
        && let Some(e) = &s.server_hub.error
    {
        return Err(CmdError::Failed(e.clone()));
    }
    Ok(status(s))
}

/// Saves the active server document as a new version.
pub(crate) fn save(s: &mut Session) -> Result<Value, CmdError> {
    let Some(link) = s.server.as_deref() else { return Err(CmdError::Failed("this document isn't on the TuraOffice server".into())) };
    if let Some(r) = &link.read_only {
        let why = match r {
            ReadOnly::LockLost => {
                "The edit lock was lost, so this document can't be saved over the server's version. Save it as a copy on the server (file.saveCopyToServer) or to this computer (file.saveAs)."
            }
            ReadOnly::OldVersion(_) => "This is an earlier version, open read-only. Restore it, or save it as a copy.",
            ReadOnly::Viewer | ReadOnly::EditedBy(_) => {
                "You can't save this document on the server. Save it as a copy on the server or to this computer."
            }
        };
        return Err(CmdError::Failed(why.into()));
    }
    if let Some(Problem::Conflict(_)) = link.problem {
        return Err(CmdError::Failed(
            "Someone saved a newer version of this document on the server, so yours can't be saved over it. Save it as a copy on the server (file.saveCopyToServer) or to this computer (file.saveAs).".into(),
        ));
    }
    if link.saving {
        return Ok(json!({"saved": false, "pending": "server"}));
    }
    let Some(lock) = link.lock.clone() else {
        return Err(CmdError::Failed("This document doesn't hold the edit lock. Open it again to edit it.".into()));
    };
    let (id, name, if_match) = (link.id.clone(), link.name.clone(), link.version);
    let bytes = docx_bytes(s, &name)?;
    let rev = s.rev();
    if let Some(l) = s.server.as_mut() {
        l.saving = true;
    }
    let target = Some(s.document_id());
    start(s, "save", target, Op::Save { id, bytes, if_match, lock, rev }, false)?;
    if !finishes_now(s) {
        return Ok(json!({"saved": false, "pending": "server", "server": true}));
    }
    if let Some(e) = &s.server_hub.error {
        return Err(CmdError::Failed(e.clone()));
    }
    Ok(json!({"saved": true, "server": true, "version": s.server.as_ref().map(|l| l.version)}))
}

/// Starts fetching the lists for File › Open › TuraOffice.
pub(crate) fn list(s: &mut Session) -> Result<Value, CmdError> {
    start(s, "list", None, Op::List, false)?;
    finished(s)?;
    Ok(lists_json(s))
}

/// Opens server document `id` (its `version` read-only).
pub(crate) fn open(s: &mut Session, id: &str, version: Option<u64>) -> Result<Value, CmdError> {
    if version.is_none()
        && let Some(open) = find_open(s, id)
    {
        s.activate(open)?;
        return Ok(json!({"alreadyOpen": true, "id": open}));
    }
    start(s, "open", None, Op::Open { id: id.to_string(), version }, false)?;
    finished(s)
}

/// Open again: downloads the active server document's current version into it and tries the
/// lock again. Unsaved changes would go, so a changed document is refused.
pub(crate) fn reopen(s: &mut Session) -> Result<Value, CmdError> {
    let Some(link) = s.server.as_deref() else { return Err(CmdError::Failed("this document isn't on the TuraOffice server".into())) };
    if s.dirty && link.read_only != Some(ReadOnly::Viewer) {
        return Err(CmdError::Failed("This document has changes that would be lost. Save them as a copy first.".into()));
    }
    let id = link.id.clone();
    if let Some(lock) = s.server.as_mut().and_then(|l| l.lock.take()) {
        let _ = start(s, "release", None, Op::Release { id: id.clone(), lock }, true);
    }
    let target = Some(s.document_id());
    start(s, "reopen", target, Op::Reopen { id }, false)?;
    finished(s)
}

/// The open document showing server document `id` (not an earlier version of it).
fn find_open(s: &mut Session, id: &str) -> Option<u64> {
    let mut found = None;
    for (doc, link) in s.server_links_mut() {
        if link.as_ref().is_some_and(|l| l.id == id && !matches!(l.read_only, Some(ReadOnly::OldVersion(_)))) {
            found = Some(doc);
        }
    }
    found
}

fn active_id(s: &Session) -> Result<String, CmdError> {
    s.server
        .as_ref()
        .map(|l| l.id.clone())
        .ok_or_else(|| CmdError::Failed("this document isn't on the TuraOffice server: share it first (file.shareToServer)".into()))
}

/// Who the active server document is shared with.
pub(crate) fn people(s: &mut Session) -> Result<Value, CmdError> {
    let id = active_id(s)?;
    start(s, "people", None, Op::People { id }, false)?;
    finished(s)
}

pub(crate) fn share_with(s: &mut Session, email: &str, role: Role) -> Result<Value, CmdError> {
    let id = active_id(s)?;
    turaword_account::check_email(email).map_err(|e| CmdError::Params(e.to_string()))?;
    start(s, "share", None, Op::Share { id, email: email.trim().to_string(), role }, false)?;
    finished(s)
}

/// Sets what the active server document's link gives (the owner): `scope`, `role`, and an end
/// `expires_in_days` from now (`None`: no end).
pub(crate) fn set_link(s: &mut Session, scope: LinkScope, role: Role, expires_in_days: Option<u64>) -> Result<Value, CmdError> {
    let id = active_id(s)?;
    if s.server.as_ref().is_some_and(|l| l.role != Role::Owner) {
        return Err(CmdError::Failed("Only the document's owner can change the link.".into()));
    }
    let expires_at = expires_in_days.map(|d| i64::try_from(crate::cmd::now_unix().saturating_add(d.saturating_mul(86_400))).unwrap_or(i64::MAX));
    start(s, "link", None, Op::SetLink { id, scope, role, expires_at }, false)?;
    finished(s)
}

/// Stops sharing the active server document (the owner).
pub(crate) fn stop_sharing(s: &mut Session) -> Result<Value, CmdError> {
    let id = active_id(s)?;
    start(s, "stop", None, Op::StopSharing { id }, false)?;
    finished(s)
}

/// Opens a link someone sent (`https://…/d/<id>`, or the id): the document opens here when the
/// link or a share lets this account open it.
pub(crate) fn open_link(s: &mut Session, link: &str) -> Result<Value, CmdError> {
    let id = turaword_account::documents::id_from_link(link)
        .ok_or_else(|| CmdError::Params("That isn't a TuraOffice document link. Paste the whole link, like https://…/d/….".into()))?;
    if let Some(open) = find_open(s, &id) {
        s.activate(open)?;
        return Ok(json!({"alreadyOpen": true, "id": open}));
    }
    start(s, "open", None, Op::Join { id }, false)?;
    finished(s)
}

pub(crate) fn unshare(s: &mut Session, user_id: i64) -> Result<Value, CmdError> {
    let id = active_id(s)?;
    start(s, "unshare", None, Op::Unshare { id, user_id }, false)?;
    finished(s)
}

pub(crate) fn versions(s: &mut Session) -> Result<Value, CmdError> {
    let id = active_id(s)?;
    start(s, "versions", None, Op::Versions { id }, false)?;
    finished(s)
}

/// Restores version `n` of the active server document: a new version with its bytes, shown here.
pub(crate) fn restore(s: &mut Session, version: u64) -> Result<Value, CmdError> {
    let link = s.server.as_deref().ok_or_else(|| CmdError::Failed("this document isn't on the TuraOffice server".into()))?;
    if !link.role.may_edit() {
        return Err(CmdError::Failed("Only the owner and editors can restore a version.".into()));
    }
    if matches!(link.read_only, Some(ReadOnly::EditedBy(_) | ReadOnly::LockLost)) {
        return Err(CmdError::Failed("Someone else is editing this document, or the edit lock was lost: a version can't be restored now.".into()));
    }
    if s.dirty {
        return Err(CmdError::Failed("This document has unsaved changes. Save them first, then restore the version.".into()));
    }
    let (id, lock) = (link.id.clone(), link.lock.clone());
    let target = Some(s.document_id());
    start(s, "restore", target, Op::Restore { id, version, lock }, false)?;
    finished(s)
}

/// Opens version `n` of the active server document read-only, beside it.
pub(crate) fn open_version(s: &mut Session, version: u64) -> Result<Value, CmdError> {
    let id = active_id(s)?;
    open(s, &id, Some(version))
}

/// The active document stops being a server document (it was saved to this computer): its lock
/// goes.
pub fn detach(s: &mut Session) {
    if let Some(link) = s.server.take()
        && let Some(lock) = link.lock
    {
        let _ = start(s, "release", None, Op::Release { id: link.id, lock }, true);
    }
}

/// Document `doc` is closing: its lock goes.
pub(crate) fn on_close(s: &mut Session, doc: u64) {
    let mut lock = None;
    for (id, link) in s.server_links_mut() {
        if id == doc
            && let Some(l) = link.as_mut()
            && let Some(t) = l.lock.take()
        {
            lock = Some((l.id.clone(), t));
        }
    }
    if let Some((id, lock)) = lock {
        let _ = start(s, "release", None, Op::Release { id, lock }, true);
    }
}

/// The app is quitting: every lock this session holds goes, before this returns on the desktop.
pub fn release_all(s: &mut Session) {
    let mut locks = Vec::new();
    for (_, link) in s.server_links_mut() {
        if let Some(l) = link.as_mut()
            && let Some(t) = l.lock.take()
        {
            locks.push((l.id.clone(), t));
        }
    }
    let notify = s.server_hub.notify.take();
    for (id, lock) in locks {
        let _ = start(s, "release", None, Op::Release { id, lock }, true);
    }
    s.server_hub.notify = notify;
}

/// Renews the locks that are due (every [`RENEW_SECONDS`]), and turns a document read-only when
/// its lock couldn't be renewed for longer than it lasts. `now` is Unix seconds. The window calls
/// it every frame; it does nothing most of the time.
pub fn tick(s: &mut Session, now: u64) {
    let mut due = Vec::new();
    let mut lost = false;
    for (doc, link) in s.server_links_mut() {
        let Some(l) = link.as_mut() else { continue };
        let Some(token) = l.lock.clone() else { continue };
        let age = now.saturating_sub(l.renewed_at);
        if age > LOCK_SECONDS {
            l.lose_lock();
            lost = true;
        } else if age >= RENEW_SECONDS && !l.renewing && now.saturating_sub(l.renew_tried_at) >= RENEW_RETRY_SECONDS {
            l.renewing = true;
            l.renew_tried_at = now;
            due.push((doc, l.id.clone(), token));
        }
    }
    let mut watch = Vec::new();
    for (doc, link) in s.server_links_mut() {
        let Some(l) = link.as_mut() else { continue };
        let shown_read_only = matches!(l.read_only, Some(ReadOnly::Viewer | ReadOnly::EditedBy(_)));
        if shown_read_only && l.newer.is_none() && !l.watching && now.saturating_sub(l.watched_at) >= WATCH_SECONDS {
            l.watching = true;
            watch.push((doc, l.id.clone()));
        }
    }
    for (doc, id) in watch {
        if start(s, "watch", Some(doc), Op::Watch { id }, true).is_err() {
            on_document(s, Some(doc), |s| {
                if let Some(l) = s.server.as_mut() {
                    l.watching = false;
                    l.watched_at = now;
                }
            });
        }
    }
    if lost {
        s.server_hub.error =
            Some("The edit lock couldn't be renewed, so the document is read-only now. Your changes are kept: save them as a copy.".into());
    }
    for (doc, id, lock) in due {
        if start(s, "renew", Some(doc), Op::Renew { id, lock }, true).is_err() {
            on_document(s, Some(doc), |s| {
                if let Some(l) = s.server.as_mut() {
                    l.renewing = false;
                }
            });
        }
    }
}

/// The edit locks the open documents hold now: (document id on the server, lock token). The
/// browser version keeps this list so it can let them go as the tab closes (`pagehide`), when
/// there is no frame left to run [`release_all`] in. The locks stay held here.
pub fn held_locks(s: &mut Session) -> Vec<(String, Token)> {
    s.server_links_mut().into_iter().filter_map(|(_, l)| l.as_ref().and_then(|l| l.lock.clone().map(|t| (l.id.clone(), t)))).collect()
}

/// Whether any open document holds an edit lock, or is open read-only and watched for a newer
/// version (the window wakes up to renew or ask).
pub fn holds_locks(s: &mut Session) -> bool {
    s.server_links_mut().into_iter().any(|(_, l)| {
        l.as_ref().is_some_and(|l| l.lock.is_some() || (matches!(l.read_only, Some(ReadOnly::Viewer | ReadOnly::EditedBy(_))) && l.newer.is_none()))
    })
}

/// Whether the organisation allows links that work for anyone (as the last people answer said).
pub fn anyone_links(s: &Session) -> bool {
    s.server_hub.anyone_links
}

fn person_json(p: &turaword_account::documents::Person) -> Value {
    json!({"name": p.name, "email": p.email})
}

/// A server document as commands report it.
pub fn document_json(d: &Document) -> Value {
    json!({
        "id": d.id, "name": d.name, "version": d.version, "size": d.size, "role": d.role.name(),
        "owner": person_json(&d.owner), "updatedAt": d.updated_at, "updatedBy": d.updated_by.as_ref().map(person_json),
        "editing": d.lock.as_ref().map(|l| json!({"name": l.name, "email": l.email, "mine": l.mine})),
        "link": d.link,
        "sharing": sharing_json(&d.sharing),
    })
}

fn sharing_json(sh: &Sharing) -> Value {
    json!({"scope": sh.scope.name(), "role": sh.role.name(), "expiresAt": sh.expires_at})
}

/// File › Open › TuraOffice's lists as last fetched.
pub fn lists_json(s: &Session) -> Value {
    let list = |v: &[Document]| Value::Array(v.iter().map(document_json).collect());
    match &s.server_hub.lists {
        Some(l) => {
            json!({"owned": list(&l.owned), "shared": list(&l.shared), "busy": s.server_hub.running.contains(&"list"), "error": s.server_hub.error})
        }
        None => json!({"owned": null, "shared": null, "busy": s.server_hub.running.contains(&"list"), "error": s.server_hub.error}),
    }
}

/// The lists as last fetched.
pub fn lists(s: &Session) -> Option<&Lists> {
    s.server_hub.lists.as_ref()
}

/// The people of the active server document, as last fetched.
pub fn people_of(s: &Session) -> Option<&[SharePerson]> {
    let id = &s.server.as_ref()?.id;
    s.server_hub.people.as_ref().filter(|(of, _)| of == id).map(|(_, p)| p.as_slice())
}

/// The versions of the active server document, as last fetched.
pub fn versions_of(s: &Session) -> Option<&[Version]> {
    let id = &s.server.as_ref()?.id;
    s.server_hub.versions.as_ref().filter(|(of, _)| of == id).map(|(_, v)| v.as_slice())
}

/// How the last request failed.
pub fn error(s: &Session) -> Option<&str> {
    s.server_hub.error.as_deref()
}

/// Whether any request is running.
pub fn running(s: &Session) -> bool {
    !s.server_hub.running.is_empty()
}

/// Whether request `name` (`list`, `upload`, `open`, `save`, `people`, `share`, …) is running.
pub fn busy(s: &Session, name: &str) -> bool {
    s.server_hub.running.contains(&name)
}

/// The active document's server state as commands report it.
pub fn status(s: &Session) -> Value {
    let hub = &s.server_hub;
    let link = s.server.as_deref();
    let read_only = link.and_then(|l| l.read_only.as_ref()).map(|r| {
        let mut v = json!({"reason": r.kind(), "message": r.message()});
        match r {
            ReadOnly::EditedBy(n) => v["name"] = json!(n),
            ReadOnly::OldVersion(n) => v["version"] = json!(n),
            _ => {}
        }
        v
    });
    let people = people_of(s).map(|p| {
        Value::Array(
            p.iter().map(|p| json!({"userId": p.user_id, "name": p.name, "email": p.email, "role": p.role.name(), "viaLink": p.via_link})).collect(),
        )
    });
    let versions = versions_of(s).map(|v| {
        Value::Array(
            v.iter().map(|v| json!({"version": v.version, "size": v.size, "author": person_json(&v.author), "createdAt": v.created_at})).collect(),
        )
    });
    json!({
        "available": true,
        "onServer": link.is_some(),
        "id": link.map(|l| l.id.clone()),
        "name": link.map(|l| l.name.clone()),
        "version": link.map(|l| l.version),
        "role": link.map(|l| l.role.name()),
        "link": link.map(|l| l.link.clone()),
        "sharing": link.map(|l| sharing_json(&l.sharing)),
        "anyoneLinks": hub.anyone_links,
        "newer": link.and_then(|l| l.newer.as_ref()).map(|(v, by)| json!({"version": v, "by": by})),
        "editing": link.is_some_and(ServerLink::editing),
        "saving": link.is_some_and(|l| l.saving),
        "readOnly": read_only,
        "problem": link.and_then(|l| l.problem.as_ref()).map(Problem::kind),
        "dirty": s.dirty,
        "people": people,
        "versions": versions,
        "busy": hub.running,
        "error": hub.error,
        "notice": hub.notice,
    })
}

#[cfg(test)]
mod tests;
