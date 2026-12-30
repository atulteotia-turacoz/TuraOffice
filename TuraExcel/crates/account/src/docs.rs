//! Workbooks kept on the TuraOffice server (`docs/shared-documents.md` at the repository root):
//! upload, list, download, save with the edit lock, versions and the people a workbook is
//! shared with.
//!
//! The calls are `async` so the same code runs on the desktop and in the browser:
//!
//! * a [`Transport`] sends one request and brings back the answer. On the desktop that is
//!   [`HttpDocs`] (ureq, the signed-in account's bearer token), whose answers are ready at once, so
//!   [`block_on`] finishes a call on the calling thread; in the browser it is `WebDocs`
//!   (same-origin `fetch` with the website's session cookie and the page's `tura-csrf` token);
//!   tests use `fake_docs::FakeDocs` (feature `test-support`), an in-memory server;
//! * [`Docs`] builds the requests and reads the answers, the same for every transport;
//! * [`spawn`] runs a call off the UI thread: a thread on the desktop, a browser task in the
//!   browser.
//!
//! Lock tokens are [`Token`]s: hidden in `Debug` and wiped from memory when dropped.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use crate::{APP, Error, Token};

/// The extension of a workbook stored on the server.
pub const EXTENSION: &str = ".xlsx";
/// How long an edit lock lasts on the server, in seconds.
pub const LOCK_SECS: i64 = 120;
/// How often the app renews the edit lock while the workbook is open, in seconds.
pub const RENEW_SECS: i64 = 30;
/// The longest document name the server accepts, in characters.
pub const MAX_NAME_CHARS: usize = 200;

/// A person as the server names them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
}

impl Person {
    /// The name, or the email when the server sent no name.
    pub fn shown(&self) -> &str {
        if self.name.trim().is_empty() { &self.email } else { &self.name }
    }
}

/// What the signed-in account may do with a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DocRole {
    Owner,
    Editor,
    Viewer,
}

impl DocRole {
    /// `owner`, `editor` or `viewer`.
    pub fn name(self) -> &'static str {
        match self {
            DocRole::Owner => "owner",
            DocRole::Editor => "editor",
            DocRole::Viewer => "viewer",
        }
    }

    pub fn parse(s: &str) -> Option<DocRole> {
        [DocRole::Owner, DocRole::Editor, DocRole::Viewer].into_iter().find(|r| r.name() == s.trim())
    }

    /// May take the edit lock, save and restore a version.
    pub fn can_edit(self) -> bool {
        self != DocRole::Viewer
    }
}

/// A role this client doesn't know is the least: a viewer.
impl<'de> Deserialize<'de> for DocRole {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<DocRole, D::Error> {
        let s: Option<String> = Option::deserialize(d)?;
        Ok(s.as_deref().and_then(DocRole::parse).unwrap_or(DocRole::Viewer))
    }
}

/// Who holds a document's edit lock, and until when.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocLock {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    /// Seconds since 1970 (UTC).
    #[serde(default)]
    pub expires_at: i64,
    /// The signed-in account holds it.
    #[serde(default)]
    pub mine: bool,
}

impl DocLock {
    /// The holder as a [`Person`].
    pub fn person(&self) -> Person {
        Person { name: self.name.clone(), email: self.email.clone() }
    }
}

/// Who a document's link (`https://…/d/<id>`) opens it for, besides the people it is shared with
/// by name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkScope {
    /// Only the people it is shared with by name.
    #[default]
    People,
    /// Everyone in the organisation (every TuraOffice account that may use the app) with the link.
    Org,
    /// Also people without an account (view and download only), when the organisation allows it.
    Anyone,
}

impl LinkScope {
    /// `people`, `org` or `anyone`, as the server says it.
    pub fn name(self) -> &'static str {
        match self {
            LinkScope::People => "people",
            LinkScope::Org => "org",
            LinkScope::Anyone => "anyone",
        }
    }

    pub fn parse(s: &str) -> Option<LinkScope> {
        [LinkScope::People, LinkScope::Org, LinkScope::Anyone].into_iter().find(|l| l.name() == s.trim())
    }
}

/// A scope this client doesn't know counts as the narrowest: only named people.
impl<'de> Deserialize<'de> for LinkScope {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<LinkScope, D::Error> {
        let s: Option<String> = Option::deserialize(d)?;
        Ok(s.as_deref().and_then(LinkScope::parse).unwrap_or_default())
    }
}

fn viewer() -> DocRole {
    DocRole::Viewer
}

/// What a document's link gives: to whom, as what, until when.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sharing {
    #[serde(default)]
    pub scope: LinkScope,
    /// What people who come through the link may do: viewer or editor.
    #[serde(default = "viewer")]
    pub role: DocRole,
    /// Seconds since 1970 after which the link gives nothing; `None`: no end.
    #[serde(default)]
    pub expires_at: Option<i64>,
}

impl Default for Sharing {
    fn default() -> Self {
        Sharing { scope: LinkScope::People, role: DocRole::Viewer, expires_at: None }
    }
}

/// The people with access to a document, and whether the organisation allows links for anyone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    #[serde(default)]
    pub people: Vec<SharePerson>,
    #[serde(default)]
    pub anyone_links: bool,
}

/// The document id in what someone pasted: a link (`https://…/d/<id>`, `…/app/<app>/?doc=<id>`)
/// or the id itself. `None` when there is none.
pub fn id_from_link(text: &str) -> Option<String> {
    let t = text.trim();
    let ok = |id: &str| check_id(id).is_ok();
    if ok(t) {
        return Some(t.to_string());
    }
    let cut = |s: &str| s.split(['?', '#', '&', '/']).next().unwrap_or("").to_string();
    for marker in ["/d/", "doc="] {
        if let Some(i) = t.find(marker) {
            let id = cut(&t[i + marker.len()..]);
            return ok(&id).then_some(id);
        }
    }
    None
}

/// A document as the server describes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    pub id: String,
    #[serde(default)]
    pub app: String,
    pub name: String,
    /// The current version number, from 1.
    pub version: i64,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub owner: Person,
    pub role: DocRole,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub updated_by: Option<Person>,
    #[serde(default)]
    pub lock: Option<DocLock>,
    /// The link people send (`https://…/d/<id>`).
    #[serde(default)]
    pub link: String,
    /// What the link gives (servers before link sharing send none: only named people).
    #[serde(default)]
    pub sharing: Sharing,
}

impl Document {
    /// The lock when someone else holds it.
    pub fn held_by_other(&self) -> Option<&DocLock> {
        self.lock.as_ref().filter(|l| !l.mine)
    }
}

/// `GET /v1/documents`: the signed-in account's documents and those shared with it, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocList {
    #[serde(default)]
    pub owned: Vec<Document>,
    #[serde(default)]
    pub shared: Vec<Document>,
}

/// One saved version of a document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocVersion {
    pub version: i64,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub author: Person,
    #[serde(default)]
    pub created_at: i64,
}

/// Someone a document is shared with (the owner first, role `owner`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharePerson {
    pub user_id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    pub role: DocRole,
    /// They opened the link rather than being added by name (their role is the link's).
    #[serde(default)]
    pub via_link: bool,
}

/// The edit lock the server granted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockGrant {
    pub token: Token,
    /// Seconds until it ends unless renewed.
    pub expires_in: i64,
    pub document: Document,
}

/// A version's bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Content {
    pub bytes: Vec<u8>,
    /// `X-Document-Version`, when the server sent it.
    pub version: Option<i64>,
}

impl std::fmt::Debug for Content {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Content").field("bytes", &self.bytes.len()).field("version", &self.version).finish()
    }
}

/// Why a document request failed. The messages are English keys the UI translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocError {
    /// The connection, the session or the server itself ([`Error`]).
    Account(Error),
    /// The document doesn't exist, or the account has no access to it (the server doesn't say which).
    NotFound,
    /// Someone saved a newer version since this one (`409 conflict`); the server's document.
    Conflict(Box<Document>),
    /// Someone else holds the edit lock (`423 locked`); the server's document when it sent one.
    Locked(Option<Box<Document>>),
    /// The account holds no edit lock (`423 no_lock`): it ended and may be someone else's now.
    NoLock,
    /// The account may not do this (a viewer saving, an editor sharing); the server's message.
    Forbidden(String),
    /// No TuraOffice account has that email (`404 no_account`).
    NoAccount,
    /// That account may not use TuraExcel (`409 no_app_access`).
    NoAppAccess,
    /// The workbook is larger than the server accepts.
    TooBig,
    /// The server refused the request; its message.
    Rejected(String),
    /// The input is not acceptable before anything is sent.
    Invalid(String),
}

impl std::fmt::Display for DocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DocError::Account(Error::Unreachable(_)) => f.write_str("Can't reach the TuraOffice server. Check your connection and try again."),
            DocError::Account(Error::Timeout) => f.write_str("The TuraOffice server didn't answer in time. Try again later."),
            DocError::Account(Error::NotSignedIn) => f.write_str("Sign in to TuraOffice to use documents on the server."),
            DocError::Account(e) => e.fmt(f),
            DocError::NotFound => f.write_str("The workbook isn't on the TuraOffice server, or it isn't shared with you."),
            DocError::Conflict(_) => f.write_str("Someone saved a newer version of this workbook meanwhile."),
            DocError::Locked(Some(d)) => match d.held_by_other() {
                Some(l) => write!(f, "{} is editing this workbook.", l.person().shown()),
                None => f.write_str("Someone else is editing this workbook."),
            },
            DocError::Locked(None) => f.write_str("Someone else is editing this workbook."),
            DocError::NoLock => f.write_str("The edit lock was lost: someone else may be editing this workbook now."),
            DocError::Forbidden(m) | DocError::Rejected(m) | DocError::Invalid(m) => f.write_str(m),
            DocError::NoAccount => f.write_str("There is no TuraOffice account with that email."),
            DocError::NoAppAccess => f.write_str("That account can't use TuraExcel. Ask an administrator."),
            DocError::TooBig => f.write_str("The workbook is too large for the TuraOffice server."),
        }
    }
}

impl std::error::Error for DocError {}

impl DocError {
    /// The server couldn't be reached or didn't answer: the request may work later.
    pub fn is_offline(&self) -> bool {
        matches!(self, DocError::Account(Error::Unreachable(_) | Error::Timeout))
    }

    /// A short name for automation: `offline`, `signedOut`, `notFound`, `conflict`, `locked`,
    /// `noLock`, `forbidden`, `noAccount`, `noAppAccess`, `tooBig`, `rejected`, `invalid` or `server`.
    pub fn kind(&self) -> &'static str {
        match self {
            e if e.is_offline() => "offline",
            DocError::Account(Error::NotSignedIn) => "signedOut",
            DocError::Account(Error::Unavailable) => "unavailable",
            DocError::Account(_) => "server",
            DocError::NotFound => "notFound",
            DocError::Conflict(_) => "conflict",
            DocError::Locked(_) => "locked",
            DocError::NoLock => "noLock",
            DocError::Forbidden(_) => "forbidden",
            DocError::NoAccount => "noAccount",
            DocError::NoAppAccess => "noAppAccess",
            DocError::TooBig => "tooBig",
            DocError::Rejected(_) => "rejected",
            DocError::Invalid(_) => "invalid",
        }
    }
}

/// An HTTP method of the documents API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    pub fn name(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        }
    }

    /// Changes something on the server (the browser then sends the CSRF token).
    pub fn changes(self) -> bool {
        self != Method::Get
    }
}

/// One request to the documents API. The transport adds the address and the authentication.
#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    /// From `/v1/…`, with the query.
    pub path: String,
    /// Extra headers (`If-Match`, `X-Lock-Token`, `Content-Type`).
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Vec<u8>>,
    /// The body or the answer may be a whole workbook (longer time, larger answer).
    pub large: bool,
    /// The answer may take minutes (an AI assistant request): the longer timeout of
    /// [`crate::assist::TIMEOUT`].
    pub slow: bool,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the lock token.
        f.debug_struct("Request")
            .field("method", &self.method)
            .field("path", &self.path)
            .field("headers", &self.headers.iter().map(|(k, _)| *k).collect::<Vec<_>>())
            .field("body", &self.body.as_ref().map(Vec::len))
            .finish()
    }
}

impl Request {
    pub(crate) fn new(method: Method, path: impl Into<String>) -> Request {
        Request { method, path: path.into(), headers: Vec::new(), body: None, large: false, slow: false }
    }

    pub(crate) fn header(mut self, name: &'static str, value: impl Into<String>) -> Request {
        self.headers.push((name, value.into()));
        self
    }

    pub(crate) fn json(self, body: &Value) -> Request {
        let mut r = self.header("Content-Type", "application/json");
        r.body = Some(body.to_string().into_bytes());
        r
    }

    fn bytes(self, bytes: Vec<u8>) -> Request {
        let mut r = self.header("Content-Type", "application/octet-stream");
        r.body = Some(bytes);
        r.large = true;
        r
    }

    /// The value of header `name` (case ignored).
    pub fn header_value(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// The server's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// An answer with a JSON body.
    pub fn json(status: u16, body: &Value) -> Response {
        Response { status, headers: vec![("Content-Type".into(), "application/json".into())], body: body.to_string().into_bytes() }
    }

    /// The value of header `name` (case ignored).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// The body as JSON, or `null`.
    pub fn value(&self) -> Value {
        if self.body.is_empty() { Value::Null } else { serde_json::from_slice(&self.body).unwrap_or(Value::Null) }
    }
}

/// A call still running. Not `Send`: in the browser it holds JavaScript promises.
pub type Pending<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// Sends one request to the documents API, with the address and the authentication of the place
/// it runs in.
pub trait Transport: Send + Sync {
    fn send(&self, request: Request) -> Pending<'_, Result<Response, Error>>;
}

/// Finishes `future` on this thread. Meant for the desktop transports and the fake, whose answers
/// are ready when first asked; never for the browser's, which needs the browser's event loop.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = future.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

/// Runs the call `make` builds off the UI thread: on a thread of its own on the desktop, as a
/// browser task in the browser. The call is built where it runs, so it need not be `Send`.
pub fn spawn(make: impl FnOnce() -> Pending<'static, ()> + Send + 'static) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::Builder::new().name("documents".into()).spawn(move || block_on(make())).map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(target_arch = "wasm32")]
    {
        wasm_bindgen_futures::spawn_local(make());
        Ok(())
    }
}

/// Characters a document id may have: the server makes 22 URL-safe characters.
pub fn check_id(id: &str) -> Result<(), DocError> {
    let ok = !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok { Ok(()) } else { Err(DocError::Invalid("That isn't a TuraOffice document id.".into())) }
}

/// A workbook's name on the server: trimmed, 1 to 200 characters, no `/`, `\` or control
/// characters, ending in `.xlsx` (added when missing).
pub fn check_name(name: &str) -> Result<String, DocError> {
    let mut name = name.trim().to_string();
    if name.is_empty() {
        return Err(DocError::Invalid("Enter a name for the workbook.".into()));
    }
    if name.chars().any(|c| c == '/' || c == '\\' || c.is_control()) {
        return Err(DocError::Invalid("A name can't have / or \\ in it.".into()));
    }
    if !name.to_ascii_lowercase().ends_with(EXTENSION) {
        name.push_str(EXTENSION);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(DocError::Invalid("The name is too long.".into()));
    }
    Ok(name)
}

/// The name the server gets by default for a workbook titled `title`: the title with `.xlsx`.
pub fn default_name(title: &str) -> String {
    let stem: String = title.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { '-' } else { c }).collect();
    let stem = stem.trim();
    let stem = if stem.is_empty() { "Workbook" } else { stem };
    let stem = stem.strip_suffix(EXTENSION).unwrap_or(stem);
    let keep = MAX_NAME_CHARS - EXTENSION.len();
    let stem: String = stem.chars().take(keep).collect();
    format!("{stem}{EXTENSION}")
}

/// `s` for a query string: unreserved characters as they are, everything else as `%XX` of its UTF-8.
pub fn query_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

const UNEXPECTED: &str = "The TuraOffice server answered something unexpected.";

fn parse<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, DocError> {
    serde_json::from_value(v.clone()).map_err(|_| DocError::Account(Error::Server(UNEXPECTED.into())))
}

/// The document in an answer: under `document`, or the answer itself.
fn document_in(v: &Value) -> Result<Document, DocError> {
    match v.get("document") {
        Some(d) if d.is_object() => parse(d),
        _ => parse(v),
    }
}

/// The error an answer means, or `None` for a success.
pub fn error_of(status: u16, v: &Value) -> Option<DocError> {
    let message = || v.get("error").and_then(Value::as_str).map(str::to_string);
    let code = v.get("code").and_then(Value::as_str);
    let document = || v.get("document").and_then(|d| serde_json::from_value::<Document>(d.clone()).ok()).map(Box::new);
    Some(match status {
        200..=299 => return None,
        401 => DocError::Account(Error::NotSignedIn),
        403 if code == Some("no_app_access") => DocError::Account(Error::NoAppAccess),
        403 => DocError::Forbidden(message().unwrap_or_else(|| "You can't do that with this workbook.".into())),
        404 if code == Some("no_account") => DocError::NoAccount,
        404 => DocError::NotFound,
        409 if code == Some("no_app_access") => DocError::NoAppAccess,
        409 if code == Some("conflict") => match document() {
            Some(d) => DocError::Conflict(d),
            None => DocError::Rejected(message().unwrap_or_else(|| "Someone saved a newer version of this workbook meanwhile.".into())),
        },
        413 => DocError::TooBig,
        423 if code == Some("no_lock") => DocError::NoLock,
        423 => DocError::Locked(document()),
        429 => DocError::Account(Error::RateLimited(message().unwrap_or_else(|| "Too many requests. Wait a while and try again.".into()))),
        400..=499 => DocError::Rejected(message().unwrap_or_else(|| "The TuraOffice server refused the request.".into())),
        _ => DocError::Account(Error::Server(message().unwrap_or_else(|| format!("The TuraOffice server answered with status {status}.")))),
    })
}

/// The request that gives document `id`'s edit lock back: `DELETE /v1/documents/{id}/lock` with
/// the lock token. The browser version also sends it, with `keepalive`, when its tab closes.
pub fn release_request(id: &str, lock: &Token) -> Result<Request, DocError> {
    check_id(id)?;
    Ok(Request::new(Method::Delete, format!("/v1/documents/{id}/lock")).header("X-Lock-Token", lock.expose()))
}

/// The documents API over a [`Transport`].
#[derive(Clone)]
pub struct Docs {
    transport: Arc<dyn Transport>,
}

impl Docs {
    pub fn new(transport: Arc<dyn Transport>) -> Docs {
        Docs { transport }
    }

    async fn call(&self, request: Request) -> Result<Response, DocError> {
        let r = self.transport.send(request).await.map_err(DocError::Account)?;
        match error_of(r.status, &r.value()) {
            Some(e) => Err(e),
            None => Ok(r),
        }
    }

    async fn value(&self, request: Request) -> Result<Value, DocError> {
        Ok(self.call(request).await?.value())
    }

    /// `POST /v1/documents`: stores `bytes` as a new TuraExcel document named `name` (version 1).
    pub async fn upload(&self, name: &str, bytes: Vec<u8>) -> Result<Document, DocError> {
        let name = check_name(name)?;
        if bytes.is_empty() {
            return Err(DocError::Invalid("The workbook is empty.".into()));
        }
        let path = format!("/v1/documents?app={APP}&name={}", query_escape(&name));
        document_in(&self.value(Request::new(Method::Post, path).bytes(bytes)).await?)
    }

    /// `GET /v1/documents?app=turaexcel`.
    pub async fn list(&self) -> Result<DocList, DocError> {
        parse(&self.value(Request::new(Method::Get, format!("/v1/documents?app={APP}"))).await?)
    }

    /// `GET /v1/documents/{id}`.
    pub async fn get(&self, id: &str) -> Result<Document, DocError> {
        check_id(id)?;
        document_in(&self.value(Request::new(Method::Get, format!("/v1/documents/{id}"))).await?)
    }

    /// `GET /v1/documents/{id}/content`: version `version`, else the current one.
    pub async fn content(&self, id: &str, version: Option<i64>) -> Result<Content, DocError> {
        check_id(id)?;
        let path = match version {
            Some(n) => format!("/v1/documents/{id}/content?version={n}"),
            None => format!("/v1/documents/{id}/content"),
        };
        let mut request = Request::new(Method::Get, path);
        request.large = true;
        let r = self.call(request).await?;
        let version = r.header("X-Document-Version").and_then(|v| v.trim().parse().ok());
        Ok(Content { bytes: r.body, version })
    }

    /// `PUT /v1/documents/{id}/content` with `If-Match: from` and the lock token: a new version.
    pub async fn save(&self, id: &str, bytes: Vec<u8>, from: i64, lock: &Token) -> Result<Document, DocError> {
        check_id(id)?;
        let request = Request::new(Method::Put, format!("/v1/documents/{id}/content"))
            .header("If-Match", from.to_string())
            .header("X-Lock-Token", lock.expose())
            .bytes(bytes);
        document_in(&self.value(request).await?)
    }

    /// `POST /v1/documents/{id}/lock`: takes the edit lock (or renews the one the account holds).
    pub async fn lock(&self, id: &str) -> Result<LockGrant, DocError> {
        check_id(id)?;
        let v = self.value(Request::new(Method::Post, format!("/v1/documents/{id}/lock"))).await?;
        let token = v
            .get("lock_token")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| DocError::Account(Error::Server(UNEXPECTED.into())))?;
        Ok(LockGrant {
            token: Token::new(token),
            expires_in: v.get("expires_in").and_then(Value::as_i64).unwrap_or(LOCK_SECS),
            document: document_in(&v)?,
        })
    }

    /// `POST /v1/documents/{id}/lock/renew`: seconds until the lock ends.
    pub async fn renew(&self, id: &str, lock: &Token) -> Result<i64, DocError> {
        check_id(id)?;
        let v = self.value(Request::new(Method::Post, format!("/v1/documents/{id}/lock/renew")).header("X-Lock-Token", lock.expose())).await?;
        Ok(v.get("expires_in").and_then(Value::as_i64).unwrap_or(LOCK_SECS))
    }

    /// `DELETE /v1/documents/{id}/lock` (already released is success).
    pub async fn release(&self, id: &str, lock: &Token) -> Result<(), DocError> {
        self.call(release_request(id, lock)?).await.map(|_| ())
    }

    /// `GET /v1/documents/{id}/versions`, newest first.
    pub async fn versions(&self, id: &str) -> Result<Vec<DocVersion>, DocError> {
        check_id(id)?;
        parse(&self.value(Request::new(Method::Get, format!("/v1/documents/{id}/versions"))).await?["versions"])
    }

    /// `POST /v1/documents/{id}/versions/{n}/restore`: a new version with version `n`'s bytes.
    pub async fn restore(&self, id: &str, n: i64, lock: Option<&Token>) -> Result<Document, DocError> {
        check_id(id)?;
        let mut request = Request::new(Method::Post, format!("/v1/documents/{id}/versions/{n}/restore"));
        if let Some(t) = lock {
            request = request.header("X-Lock-Token", t.expose());
        }
        document_in(&self.value(request).await?)
    }

    /// `PATCH /v1/documents/{id}`: a new name with the same extension.
    pub async fn rename(&self, id: &str, name: &str) -> Result<Document, DocError> {
        check_id(id)?;
        let name = check_name(name)?;
        document_in(&self.value(Request::new(Method::Patch, format!("/v1/documents/{id}")).json(&json!({"name": name}))).await?)
    }

    /// `GET /v1/documents/{id}/shares`: the owner first.
    pub async fn people(&self, id: &str) -> Result<Vec<SharePerson>, DocError> {
        check_id(id)?;
        parse(&self.value(Request::new(Method::Get, format!("/v1/documents/{id}/shares"))).await?["people"])
    }

    /// `POST /v1/documents/{id}/shares`: adds `email` as `role` (or changes their role).
    pub async fn share(&self, id: &str, email: &str, role: DocRole) -> Result<Vec<SharePerson>, DocError> {
        check_id(id)?;
        crate::check_email(email).map_err(|e| DocError::Invalid(e.to_string()))?;
        if role == DocRole::Owner {
            return Err(DocError::Invalid("Share as a viewer or an editor.".into()));
        }
        let body = json!({"email": email.trim(), "role": role.name()});
        parse(&self.value(Request::new(Method::Post, format!("/v1/documents/{id}/shares")).json(&body)).await?["people"])
    }

    /// `GET /v1/documents/{id}/shares`: the people with access and whether "Anyone with the link"
    /// may be chosen.
    pub async fn access(&self, id: &str) -> Result<Access, DocError> {
        check_id(id)?;
        parse(&self.value(Request::new(Method::Get, format!("/v1/documents/{id}/shares"))).await?)
    }

    /// `PUT /v1/documents/{id}/link` (the owner): what the link gives, as whom, until when.
    pub async fn set_link(&self, id: &str, scope: LinkScope, role: DocRole, expires_at: Option<i64>) -> Result<Document, DocError> {
        check_id(id)?;
        if role == DocRole::Owner {
            return Err(DocError::Invalid("A link gives viewing or editing.".into()));
        }
        let body = json!({"scope": scope.name(), "role": role.name(), "expires_at": expires_at});
        document_in(&self.value(Request::new(Method::Put, format!("/v1/documents/{id}/link")).json(&body)).await?)
    }

    /// `POST /v1/documents/{id}/join`: opens the link; the document when the account may open it
    /// (recorded, so it shows under "Shared with me").
    pub async fn join(&self, id: &str) -> Result<Document, DocError> {
        check_id(id)?;
        document_in(&self.value(Request::new(Method::Post, format!("/v1/documents/{id}/join"))).await?)
    }

    /// `DELETE /v1/documents/{id}/shares` (the owner): stop sharing; only the owner keeps access and
    /// the link gives nothing.
    pub async fn stop_sharing(&self, id: &str) -> Result<Access, DocError> {
        check_id(id)?;
        parse(&self.value(Request::new(Method::Delete, format!("/v1/documents/{id}/shares"))).await?)
    }

    /// `DELETE /v1/documents/{id}/shares/{user_id}`.
    pub async fn unshare(&self, id: &str, user_id: i64) -> Result<Vec<SharePerson>, DocError> {
        check_id(id)?;
        parse(&self.value(Request::new(Method::Delete, format!("/v1/documents/{id}/shares/{user_id}"))).await?["people"])
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn names_get_the_extension_and_lose_nothing_else() {
        assert_eq!(check_name(" Q3 review ").unwrap(), "Q3 review.xlsx");
        assert_eq!(check_name("Book.XLSX").unwrap(), "Book.XLSX");
        assert!(check_name("").is_err());
        assert!(check_name("a/b").is_err());
        assert!(check_name("a\\b").is_err());
        assert!(check_name("a\nb").is_err());
        assert!(check_name(&"x".repeat(200)).is_err());
        assert_eq!(check_name(&"x".repeat(195)).unwrap().chars().count(), 200);
        assert_eq!(default_name("Plan/2027"), "Plan-2027.xlsx");
        assert_eq!(default_name(""), "Workbook.xlsx");
        assert_eq!(default_name(&"y".repeat(300)).chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn ids_are_url_safe_only() {
        assert!(check_id("AbC-_0123456789abcdefgh").is_ok());
        for bad in ["", "../x", "a b", "a?b", "a/b"] {
            assert!(check_id(bad).is_err(), "{bad}");
        }
        assert_eq!(query_escape("Q3 review ü.xlsx"), "Q3%20review%20%C3%BC.xlsx");
    }

    #[test]
    fn statuses_map_to_document_errors() {
        let doc = json!({"id": "a", "name": "A.xlsx", "version": 3, "role": "editor",
            "lock": {"name": "Grace", "email": "g@example.com", "expires_at": 9, "mine": false}});
        assert_eq!(error_of(200, &Value::Null), None);
        assert_eq!(error_of(401, &Value::Null), Some(DocError::Account(Error::NotSignedIn)));
        assert_eq!(error_of(404, &Value::Null), Some(DocError::NotFound));
        assert_eq!(error_of(404, &json!({"error": "x", "code": "no_account"})), Some(DocError::NoAccount));
        assert_eq!(error_of(409, &json!({"error": "x", "code": "no_app_access"})), Some(DocError::NoAppAccess));
        assert!(matches!(error_of(409, &json!({"error": "x", "code": "conflict", "document": doc})), Some(DocError::Conflict(d)) if d.version == 3));
        assert_eq!(error_of(423, &json!({"error": "x", "code": "no_lock"})), Some(DocError::NoLock));
        let locked = error_of(423, &json!({"error": "x", "code": "locked", "document": doc})).unwrap();
        assert_eq!(locked.to_string(), "Grace is editing this workbook.");
        assert_eq!(error_of(413, &Value::Null), Some(DocError::TooBig));
        assert!(
            matches!(error_of(403, &json!({"error": "Only the owner can share."})), Some(DocError::Forbidden(m)) if m == "Only the owner can share.")
        );
        assert!(matches!(error_of(502, &Value::Null), Some(DocError::Account(Error::Server(_)))));
        assert!(DocError::Account(Error::Timeout).is_offline());
        assert_eq!(DocError::Account(Error::Unreachable("x".into())).kind(), "offline");
    }

    #[test]
    fn links_people_paste_give_the_document_id() {
        let id = "AbC-_0123456789abcdefgh";
        for t in [
            id.to_string(),
            format!("https://turaoffice.turacoz.com/d/{id}"),
            format!("  https://turaoffice.turacoz.com/d/{id}?x=1 "),
            format!("https://turaoffice.turacoz.com/app/{APP}/?doc={id}&y=2"),
            format!("https://turaoffice.turacoz.com/d/{id}/download"),
        ] {
            assert_eq!(id_from_link(&t).as_deref(), Some(id), "{t}");
        }
        for bad in ["", "https://example.com/somewhere/else", "https://x/d/", "a b", "https://x/d/../etc"] {
            assert_eq!(id_from_link(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_server_before_link_sharing_means_named_people_only() {
        let d: Document = serde_json::from_value(json!({"id": "a", "name": "A", "version": 1, "role": "owner"})).unwrap();
        assert_eq!(d.sharing, Sharing::default());
        let d: Document = serde_json::from_value(
            json!({"id": "a", "name": "A", "version": 1, "role": "owner", "sharing": {"scope": "galaxy", "role": "editor", "expires_at": 5}}),
        )
        .unwrap();
        assert_eq!(d.sharing, Sharing { scope: LinkScope::People, role: DocRole::Editor, expires_at: Some(5) });
        let p: SharePerson = serde_json::from_value(json!({"user_id": 2, "role": "editor", "via_link": true})).unwrap();
        assert!(p.via_link);
    }

    #[test]
    fn an_unknown_role_is_a_viewer() {
        let d: Document = serde_json::from_value(json!({"id": "a", "name": "A.xlsx", "version": 1, "role": "admin"})).unwrap();
        assert_eq!(d.role, DocRole::Viewer);
        assert!(!d.role.can_edit());
    }

    #[test]
    fn a_lock_token_never_shows_in_debug_output() {
        let request = Request::new(Method::Put, "/v1/documents/a/content").header("X-Lock-Token", "secret-lock");
        assert!(!format!("{request:?}").contains("secret-lock"));
        let grant = LockGrant {
            token: Token::new("secret-lock"),
            expires_in: 120,
            document: serde_json::from_value(json!({"id": "a", "name": "A.xlsx", "version": 1, "role": "owner"})).unwrap(),
        };
        assert!(!format!("{grant:?}").contains("secret-lock"));
    }
}
