//! Shared documents on the TuraOffice server (`docs/shared-documents.md` in TuraOffice): the
//! documents API's requests and answers, independent of how they travel.
//!
//! A [`Transport`] carries one [`Request`] and hands back its [`Response`] as a future:
//!
//! * [`HttpTransport`] (desktop): ureq, the signed-in account's bearer token. Its future is
//!   already finished when it is returned, so the caller runs it on a thread of its own
//!   ([`block_on`]) to keep the window free;
//! * [`FetchTransport`] (browser): the page's `fetch`, the website's session cookie and the
//!   `X-CSRF-Token` from `<meta name="tura-csrf">`; its future finishes when the answer arrives
//!   ([`spawn`] runs it);
//! * `fake::FakeDocuments` (feature `test-support`): the server's rules in memory.
//!
//! [`Client`] builds the requests and reads the answers. Nothing here keeps state between calls.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::future::Future;
use std::pin::Pin;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::Token;

/// A person as the documents API names them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Person {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
}

/// Who holds a document's edit lock.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LockHolder {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub expires_at: i64,
    /// The caller holds it.
    #[serde(default)]
    pub mine: bool,
}

/// What the caller may do with a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Editor,
    Viewer,
}

impl Role {
    /// `owner`, `editor` or `viewer`.
    pub fn name(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Editor => "editor",
            Role::Viewer => "viewer",
        }
    }

    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "owner" => Some(Role::Owner),
            "editor" => Some(Role::Editor),
            "viewer" => Some(Role::Viewer),
            _ => None,
        }
    }

    /// May take the edit lock, save and restore a version.
    pub fn may_edit(self) -> bool {
        self != Role::Viewer
    }
}

/// Who a document's link (`https://…/d/<id>`) opens it for, besides the people it is shared with
/// by name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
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
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<LinkScope, D::Error> {
        let s: Option<String> = Option::deserialize(d)?;
        Ok(s.as_deref().and_then(LinkScope::parse).unwrap_or_default())
    }
}

fn viewer() -> Role {
    Role::Viewer
}

/// What a document's link gives: to whom, as what, until when.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Sharing {
    #[serde(default)]
    pub scope: LinkScope,
    /// What people who come through the link may do: [`Role::Viewer`] or [`Role::Editor`].
    #[serde(default = "viewer")]
    pub role: Role,
    /// Seconds since 1970 after which the link gives nothing; `None`: no end.
    #[serde(default)]
    pub expires_at: Option<i64>,
}

impl Default for Sharing {
    fn default() -> Self {
        Sharing { scope: LinkScope::People, role: Role::Viewer, expires_at: None }
    }
}

/// The people with access to a document, and whether the organisation allows links for anyone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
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
    let ok = |id: &str| !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if ok(t) {
        return Some(t.to_string());
    }
    let cut = |s: &str| s.split(['?', '#', '&', '/']).next().unwrap_or("").to_string();
    if let Some(i) = t.find("/d/") {
        let id = cut(&t[i + 3..]);
        return ok(&id).then_some(id);
    }
    if let Some(i) = t.find("doc=") {
        let id = cut(&t[i + 4..]);
        return ok(&id).then_some(id);
    }
    None
}

/// A document on the server.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Document {
    pub id: String,
    pub app: String,
    pub name: String,
    pub version: u64,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub owner: Person,
    pub role: Role,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub updated_by: Option<Person>,
    #[serde(default)]
    pub lock: Option<LockHolder>,
    #[serde(default)]
    pub link: String,
    /// What the link gives (servers before link sharing send none: only named people).
    #[serde(default)]
    pub sharing: Sharing,
}

/// The caller's documents: their own, and those shared with them, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Lists {
    #[serde(default)]
    pub owned: Vec<Document>,
    #[serde(default)]
    pub shared: Vec<Document>,
}

/// One saved version.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Version {
    pub version: u64,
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
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SharePerson {
    pub user_id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    pub role: Role,
    /// They opened the link rather than being added by name (their role is the link's).
    #[serde(default)]
    pub via_link: bool,
}

/// The edit lock the caller took: its token (sent with every save), how long it lasts, and the
/// document as it is now. `Debug` hides the token.
#[derive(Clone, PartialEq, Eq)]
pub struct Lock {
    pub token: Token,
    pub expires_in: u64,
    pub document: Document,
}

impl std::fmt::Debug for Lock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lock").field("token", &self.token).field("expires_in", &self.expires_in).field("document", &self.document).finish()
    }
}

/// A document's bytes and the version they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    pub bytes: Vec<u8>,
    pub version: u64,
}

/// How long a lock lasts on the server, in seconds.
pub const LOCK_SECONDS: u64 = 120;
/// How often the app renews a lock it holds, in seconds.
pub const RENEW_SECONDS: u64 = 30;
/// The largest JSON answer read, in bytes.
pub const MAX_JSON: u64 = 4 * 1024 * 1024;
/// The largest document read or sent, in bytes (the server's default limit).
pub const MAX_DOCUMENT: u64 = 200 * 1024 * 1024;

/// Why a documents request failed. The messages are English keys the window translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocError {
    /// No connection, or no answer in time: nothing reached the server, or nothing came back.
    Offline(String),
    /// The session ended or there is none.
    NotSignedIn,
    /// No such document, or the caller has no access to it (the server doesn't say which).
    NotFound,
    /// The caller may not do this (a viewer saving, an editor sharing, no access to the app).
    Forbidden(String),
    /// Someone saved a newer version since this one (409 `conflict`): the document as it is now.
    Conflict(Box<Document>),
    /// Someone else holds the edit lock (423 `locked`): the document, naming them.
    Locked(Box<Document>),
    /// The caller holds no edit lock (423 `no_lock`): it expired and may be someone else's.
    NoLock,
    /// No TuraOffice account has this email (404 `no_account`).
    NoAccount(String),
    /// That account may not use the app (409 `no_app_access`).
    NoAppAccess(String),
    /// The document is larger than the server takes.
    TooLarge(String),
    /// The server refused the request; its message.
    Rejected(String),
    /// The server failed or answered something unexpected.
    Server(String),
    /// Server documents are not available here.
    Unavailable,
}

impl std::fmt::Display for DocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DocError::Offline(_) => f.write_str("Can't reach the TuraOffice server. Check your connection and try again."),
            DocError::NotSignedIn => f.write_str("You are not signed in, or the session has ended. Sign in again."),
            DocError::NotFound => f.write_str("The document isn't on the server, or you don't have access to it."),
            DocError::Forbidden(m)
            | DocError::NoAccount(m)
            | DocError::NoAppAccess(m)
            | DocError::TooLarge(m)
            | DocError::Rejected(m)
            | DocError::Server(m) => f.write_str(m),
            DocError::Conflict(_) => f.write_str("Someone saved a newer version of this document on the server."),
            DocError::Locked(_) => f.write_str("Someone else is editing this document."),
            DocError::NoLock => f.write_str("The edit lock for this document was lost."),
            DocError::Unavailable => f.write_str("Server documents aren't available here."),
        }
    }
}

impl std::error::Error for DocError {}

impl DocError {
    /// Nothing reached the server, or nothing came back: worth trying again later.
    pub fn is_offline(&self) -> bool {
        matches!(self, DocError::Offline(_))
    }
}

/// A request method.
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

    /// Changes something on the server (the browser sends the CSRF token with it).
    pub fn changes(self) -> bool {
        self != Method::Get
    }
}

/// What is sent with a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    None,
    Json(Value),
    /// A document's bytes (`application/octet-stream`).
    Bytes(Vec<u8>),
}

/// One request: the path (with its query) under the server's address, the headers the call
/// needs (authentication is the transport's), and the body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Body,
    /// The answer is a document's bytes rather than JSON (a larger size and time allowance).
    pub download: bool,
    /// The answer can take minutes to come (an AI assistant's reply): the longer time allowance,
    /// with the JSON size limit.
    pub slow: bool,
}

impl Request {
    pub(crate) fn new(method: Method, path: String) -> Request {
        Request { method, path, headers: Vec::new(), body: Body::None, download: false, slow: false }
    }

    /// Marks the request as one whose answer can take minutes ([`Request::slow`]).
    pub(crate) fn slow(mut self) -> Request {
        self.slow = true;
        self
    }

    pub(crate) fn header(mut self, name: &str, value: impl Into<String>) -> Request {
        self.headers.push((name.to_string(), value.into()));
        self
    }

    pub(crate) fn body(mut self, body: Body) -> Request {
        self.body = body;
        self
    }

    /// The value of header `name` (case-insensitive).
    pub fn header_value(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// The path without its query.
    pub fn route(&self) -> &str {
        self.path.split_once('?').map_or(self.path.as_str(), |(p, _)| p)
    }

    /// The query's value for `key`, decoded.
    pub fn query(&self, key: &str) -> Option<String> {
        let (_, q) = self.path.split_once('?')?;
        q.split('&').filter_map(|kv| kv.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| percent_decode(v))
    }
}

/// An answer: its status, headers and body.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// A JSON answer.
    pub fn json(status: u16, v: &Value) -> Response {
        Response { status, headers: vec![("Content-Type".into(), "application/json".into())], body: v.to_string().into_bytes() }
    }

    /// The value of header `name` (case-insensitive).
    pub fn header_value(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    pub(crate) fn value(&self) -> Value {
        if self.body.is_empty() { Value::Null } else { serde_json::from_slice(&self.body).unwrap_or(Value::Null) }
    }
}

/// An answer on its way.
pub type Reply<'a> = Pin<Box<dyn Future<Output = Result<Response, DocError>> + 'a>>;

/// Carries requests to the documents API.
pub trait Transport: Send + Sync {
    fn send(&self, request: Request) -> Reply<'_>;
}

/// Characters a query value keeps as they are.
fn unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
}

/// `s` as a query value.
pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if unreserved(b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A query value decoded (`+` is a space); a malformed escape stays as it is.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(b) => {
                        out.push(b);
                        i += 3;
                    }
                    None => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A document name the server takes: 1–200 characters, no `/`, `\` or control characters.
pub fn check_name(name: &str) -> Result<(), DocError> {
    let n = name.trim();
    let count = n.chars().count();
    if count == 0 {
        return Err(DocError::Rejected("Enter a name for the document.".into()));
    }
    if count > 200 {
        return Err(DocError::Rejected("The name is too long: at most 200 characters.".into()));
    }
    if n.chars().any(|c| c == '/' || c == '\\' || c.is_control()) {
        return Err(DocError::Rejected("A document name can't contain / or \\.".into()));
    }
    Ok(())
}

/// `name` with the extension `ext` (`docx`): kept when it already ends so, else added.
pub fn with_extension(name: &str, ext: &str) -> String {
    let n = name.trim();
    let dotted = format!(".{ext}");
    if n.len() >= dotted.len() && n.get(n.len() - dotted.len()..).is_some_and(|tail| tail.eq_ignore_ascii_case(&dotted)) {
        n.to_string()
    } else {
        format!("{n}{dotted}")
    }
}

/// The error an answer that didn't succeed means.
pub(crate) fn failure(r: &Response) -> DocError {
    let v = r.value();
    let message = v.get("error").and_then(Value::as_str).map(str::to_string);
    let code = v.get("code").and_then(Value::as_str).unwrap_or("");
    let doc = || v.get("document").cloned().and_then(|d| serde_json::from_value::<Document>(d).ok());
    let or = |fallback: &str| message.clone().unwrap_or_else(|| fallback.to_string());
    match (r.status, code) {
        (401, _) => DocError::NotSignedIn,
        (404, "no_account") => DocError::NoAccount(or("No TuraOffice account has this email.")),
        (404, _) => DocError::NotFound,
        (409, "conflict") => match doc() {
            Some(d) => DocError::Conflict(Box::new(d)),
            None => DocError::Server(or("The server answered something unexpected.")),
        },
        (409, "no_app_access") => DocError::NoAppAccess(or("That account can't use this app.")),
        (423, "no_lock") => DocError::NoLock,
        (423, _) => match doc() {
            Some(d) => DocError::Locked(Box::new(d)),
            None => DocError::NoLock,
        },
        (403, _) => DocError::Forbidden(or("You don't have permission to do this.")),
        (413, _) => DocError::TooLarge(or("The document is too large for the server.")),
        (400 | 409 | 422, _) => DocError::Rejected(or("The server refused the request.")),
        (status, _) => DocError::Server(message.unwrap_or_else(|| format!("The server answered with status {status}."))),
    }
}

pub(crate) fn parse<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, DocError> {
    serde_json::from_value(v.clone()).map_err(|_| DocError::Server("The server answered something unexpected.".into()))
}

/// The documents API, over a transport, for one app (`turaword`).
pub struct Client<'a> {
    transport: &'a dyn Transport,
    app: &'a str,
}

impl<'a> Client<'a> {
    pub fn new(transport: &'a dyn Transport, app: &'a str) -> Client<'a> {
        Client { transport, app }
    }

    /// Sends `request` and reads a successful answer's JSON.
    async fn json(&self, request: Request) -> Result<Value, DocError> {
        let r = self.transport.send(request).await?;
        if (200..300).contains(&r.status) { Ok(r.value()) } else { Err(failure(&r)) }
    }

    fn doc_path(id: &str) -> String {
        format!("/v1/documents/{}", percent_encode(id))
    }

    /// Uploads a new document (version 1, the caller its owner).
    pub async fn create(&self, name: &str, bytes: Vec<u8>) -> Result<Document, DocError> {
        check_name(name)?;
        if bytes.is_empty() {
            return Err(DocError::Rejected("The document is empty.".into()));
        }
        let path = format!("/v1/documents?app={}&name={}", percent_encode(self.app), percent_encode(name.trim()));
        let v = self.json(Request::new(Method::Post, path).body(Body::Bytes(bytes))).await?;
        parse(&v["document"])
    }

    /// The caller's documents of this app.
    pub async fn list(&self) -> Result<Lists, DocError> {
        let v = self.json(Request::new(Method::Get, format!("/v1/documents?app={}", percent_encode(self.app)))).await?;
        parse(&v)
    }

    pub async fn get(&self, id: &str) -> Result<Document, DocError> {
        parse(&self.json(Request::new(Method::Get, Self::doc_path(id))).await?["document"])
    }

    /// The bytes of version `version` (the current one for `None`).
    pub async fn content(&self, id: &str, version: Option<u64>) -> Result<Content, DocError> {
        let mut path = format!("{}/content", Self::doc_path(id));
        if let Some(n) = version {
            path.push_str(&format!("?version={n}"));
        }
        let mut request = Request::new(Method::Get, path);
        request.download = true;
        let r = self.transport.send(request).await?;
        if !(200..300).contains(&r.status) {
            return Err(failure(&r));
        }
        let version = r
            .header_value("X-Document-Version")
            .and_then(|v| v.trim().parse().ok())
            .or(version)
            .ok_or_else(|| DocError::Server("The server sent no version with the document.".into()))?;
        Ok(Content { bytes: r.body, version })
    }

    /// Saves a new version: `if_match` is the version the save started from.
    pub async fn save(&self, id: &str, bytes: Vec<u8>, if_match: u64, lock: &Token) -> Result<Document, DocError> {
        let request = Request::new(Method::Put, format!("{}/content", Self::doc_path(id)))
            .header("If-Match", if_match.to_string())
            .header("X-Lock-Token", lock.expose())
            .body(Body::Bytes(bytes));
        parse(&self.json(request).await?["document"])
    }

    /// Takes (or renews, when the caller already holds it) the edit lock.
    pub async fn lock(&self, id: &str) -> Result<Lock, DocError> {
        let v = self.json(Request::new(Method::Post, format!("{}/lock", Self::doc_path(id)))).await?;
        let token = v
            .get("lock_token")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| DocError::Server("The server sent no lock.".into()))?;
        Ok(Lock {
            token: Token::new(token),
            expires_in: v.get("expires_in").and_then(Value::as_u64).unwrap_or(LOCK_SECONDS),
            document: parse(&v["document"])?,
        })
    }

    /// Renews the lock; the answer is how long it lasts now.
    pub async fn renew(&self, id: &str, lock: &Token) -> Result<u64, DocError> {
        let request = Request::new(Method::Post, format!("{}/lock/renew", Self::doc_path(id))).header("X-Lock-Token", lock.expose());
        let v = self.json(request).await?;
        Ok(v.get("expires_in").and_then(Value::as_u64).unwrap_or(LOCK_SECONDS))
    }

    /// Lets the lock go (already gone is success).
    pub async fn release(&self, id: &str, lock: &Token) -> Result<(), DocError> {
        self.json(Self::release_request(id, lock)).await.map(|_| ())
    }

    /// The request that lets document `id`'s lock go: also sent on its own as the browser tab
    /// closes ([`FetchTransport::send_keepalive`]), when no answer can be read.
    pub fn release_request(id: &str, lock: &Token) -> Request {
        Request::new(Method::Delete, format!("{}/lock", Self::doc_path(id))).header("X-Lock-Token", lock.expose())
    }

    /// Every version, newest first.
    pub async fn versions(&self, id: &str) -> Result<Vec<Version>, DocError> {
        parse(&self.json(Request::new(Method::Get, format!("{}/versions", Self::doc_path(id)))).await?["versions"])
    }

    /// Makes a new version with version `n`'s bytes.
    pub async fn restore(&self, id: &str, n: u64, lock: Option<&Token>) -> Result<Document, DocError> {
        let mut request = Request::new(Method::Post, format!("{}/versions/{n}/restore", Self::doc_path(id)));
        if let Some(t) = lock {
            request = request.header("X-Lock-Token", t.expose());
        }
        parse(&self.json(request).await?["document"])
    }

    pub async fn rename(&self, id: &str, name: &str) -> Result<Document, DocError> {
        check_name(name)?;
        let request = Request::new(Method::Patch, Self::doc_path(id)).body(Body::Json(json!({"name": name.trim()})));
        parse(&self.json(request).await?["document"])
    }

    pub async fn delete(&self, id: &str) -> Result<(), DocError> {
        self.json(Request::new(Method::Delete, Self::doc_path(id))).await.map(|_| ())
    }

    /// The people the document is shared with, the owner first.
    pub async fn people(&self, id: &str) -> Result<Vec<SharePerson>, DocError> {
        parse(&self.json(Request::new(Method::Get, format!("{}/shares", Self::doc_path(id)))).await?["people"])
    }

    /// Shares the document with the account `email` as `role` (or changes their role).
    pub async fn share(&self, id: &str, email: &str, role: Role) -> Result<Vec<SharePerson>, DocError> {
        crate::check_email(email).map_err(|e| DocError::Rejected(e.to_string()))?;
        if role == Role::Owner {
            return Err(DocError::Rejected("A document is shared as a viewer or an editor.".into()));
        }
        let request = Request::new(Method::Post, format!("{}/shares", Self::doc_path(id)))
            .body(Body::Json(json!({"email": email.trim(), "role": role.name()})));
        parse(&self.json(request).await?["people"])
    }

    /// The people with access and whether "Anyone with the link" may be chosen.
    pub async fn access(&self, id: &str) -> Result<Access, DocError> {
        parse(&self.json(Request::new(Method::Get, format!("{}/shares", Self::doc_path(id)))).await?)
    }

    /// Sets what the link gives (the owner): `scope`, `role` (viewer or editor), an optional end.
    pub async fn set_link(&self, id: &str, scope: LinkScope, role: Role, expires_at: Option<i64>) -> Result<Document, DocError> {
        if role == Role::Owner {
            return Err(DocError::Rejected("A link gives viewing or editing.".into()));
        }
        let request = Request::new(Method::Put, format!("{}/link", Self::doc_path(id)))
            .body(Body::Json(json!({"scope": scope.name(), "role": role.name(), "expires_at": expires_at})));
        parse(&self.json(request).await?["document"])
    }

    /// Opens document `id`'s link: the document when the caller may open it (recorded, so it
    /// shows under "Shared with me").
    pub async fn join(&self, id: &str) -> Result<Document, DocError> {
        parse(&self.json(Request::new(Method::Post, format!("{}/join", Self::doc_path(id)))).await?["document"])
    }

    /// Stops sharing the document: only the owner keeps access, the link gives nothing.
    pub async fn stop_sharing(&self, id: &str) -> Result<Access, DocError> {
        parse(&self.json(Request::new(Method::Delete, format!("{}/shares", Self::doc_path(id)))).await?)
    }

    /// Stops sharing the document with the account `user_id`.
    pub async fn unshare(&self, id: &str, user_id: i64) -> Result<Vec<SharePerson>, DocError> {
        parse(&self.json(Request::new(Method::Delete, format!("{}/shares/{user_id}", Self::doc_path(id)))).await?["people"])
    }
}

/// The headers the browser sends with `request` (its own, as JSON is asked for, and the page's
/// CSRF token on a request that changes something): what [`FetchTransport`] puts on the wire.
pub fn browser_headers(request: &Request, csrf: Option<&str>) -> Vec<(String, String)> {
    let mut out = vec![("Accept".to_string(), "application/json".to_string())];
    out.extend(request.headers.iter().cloned());
    if request.method.changes()
        && let Some(t) = csrf.filter(|t| !t.trim().is_empty())
    {
        out.push(("X-CSRF-Token".to_string(), t.to_string()));
    }
    match &request.body {
        Body::None => {}
        Body::Json(_) => out.push(("Content-Type".to_string(), "application/json".to_string())),
        // A request that names its file's type (a Canva import) keeps it.
        Body::Bytes(_) if request.header_value("Content-Type").is_some() => {}
        Body::Bytes(_) => out.push(("Content-Type".to_string(), "application/octet-stream".to_string())),
    }
    out
}

/// Runs `future` to its end on this thread. The desktop transport's answers are ready when they
/// are returned, so this never waits on them; it parks the thread for any future that isn't.
#[cfg(not(target_arch = "wasm32"))]
pub fn block_on<F: Future>(future: F) -> F::Output {
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let mut future = std::pin::pin!(future);
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => std::thread::park(),
        }
    }
}

/// Runs `future`: to its end now on the desktop ([`block_on`]), in the background in the browser.
pub fn spawn(future: impl Future<Output = ()> + 'static) {
    #[cfg(not(target_arch = "wasm32"))]
    block_on(future);
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(future);
}

#[cfg(not(target_arch = "wasm32"))]
pub use http::HttpTransport;

#[cfg(not(target_arch = "wasm32"))]
mod http {
    use std::time::Duration;

    use super::{Body, DocError, MAX_DOCUMENT, MAX_JSON, Method, Reply, Request, Response, Transport};
    use crate::{TIMEOUT, Token};

    /// How long a document's upload or download may take.
    const TRANSFER_TIMEOUT: Duration = Duration::from_secs(600);
    /// How long a slow answer (an AI assistant's reply; the server gives up after 170 s) may take.
    const SLOW_TIMEOUT: Duration = Duration::from_secs(180);

    /// The documents API over HTTP(S), with the signed-in account's bearer token.
    pub struct HttpTransport {
        base: String,
        token: Option<Token>,
        small: ureq::Agent,
        large: ureq::Agent,
        slow: ureq::Agent,
    }

    fn agent(base: &str, global: Duration) -> ureq::Agent {
        let builder = ureq::Agent::config_builder();
        // Plain http:// is only ever this computer ([`crate::check_server`]): never through a proxy.
        let builder = if base.starts_with("http://") { builder.proxy(None) } else { builder };
        let config = builder
            .http_status_as_error(false)
            .timeout_global(Some(global))
            .timeout_connect(Some(TIMEOUT))
            // A redirect could send the token or the document somewhere else.
            .max_redirects(0)
            .user_agent(concat!("TuraWord/", env!("CARGO_PKG_VERSION")))
            .build();
        ureq::Agent::new_with_config(config)
    }

    impl HttpTransport {
        /// The API at `base` (an address [`crate::check_server`] accepted), as the account whose
        /// session `token` is.
        pub fn new(base: &str, token: Option<Token>) -> HttpTransport {
            let base = base.trim_end_matches('/').to_string();
            HttpTransport { small: agent(&base, TIMEOUT), large: agent(&base, TRANSFER_TIMEOUT), slow: agent(&base, SLOW_TIMEOUT), base, token }
        }

        fn call(&self, request: &Request) -> Result<Response, DocError> {
            let url = format!("{}{}", self.base, request.path);
            let large = request.download || matches!(request.body, Body::Bytes(_));
            let agent = if large {
                &self.large
            } else if request.slow {
                &self.slow
            } else {
                &self.small
            };
            let auth = self.token.as_ref().map(|t| format!("Bearer {}", t.expose()));
            let result = match request.method {
                Method::Get | Method::Delete => {
                    let mut r = if request.method == Method::Get { agent.get(&url) } else { agent.delete(&url) };
                    if let Some(a) = &auth {
                        r = r.header("Authorization", a);
                    }
                    for (n, v) in &request.headers {
                        r = r.header(n, v);
                    }
                    r.call()
                }
                m => {
                    let mut r = match m {
                        Method::Put => agent.put(&url),
                        Method::Patch => agent.patch(&url),
                        _ => agent.post(&url),
                    };
                    if let Some(a) = &auth {
                        r = r.header("Authorization", a);
                    }
                    for (n, v) in &request.headers {
                        r = r.header(n, v);
                    }
                    match &request.body {
                        Body::None => r.send_empty(),
                        Body::Json(v) => r.header("Content-Type", "application/json").send(v.to_string().as_bytes()),
                        Body::Bytes(b) if request.header_value("Content-Type").is_some() => r.send(b.as_slice()),
                        Body::Bytes(b) => r.header("Content-Type", "application/octet-stream").send(b.as_slice()),
                    }
                }
            };
            let mut resp = result.map_err(offline)?;
            let status = resp.status().as_u16();
            let headers = resp.headers().iter().filter_map(|(n, v)| v.to_str().ok().map(|v| (n.as_str().to_string(), v.to_string()))).collect();
            let limit = if request.download { MAX_DOCUMENT } else { MAX_JSON };
            let body = resp.body_mut().with_config().limit(limit).read_to_vec().map_err(offline)?;
            Ok(Response { status, headers, body })
        }
    }

    fn offline(e: ureq::Error) -> DocError {
        match e {
            ureq::Error::Timeout(_) => DocError::Offline("The TuraOffice server didn't answer in time.".into()),
            other => DocError::Offline(other.to_string()),
        }
    }

    impl Transport for HttpTransport {
        fn send(&self, request: Request) -> Reply<'_> {
            let answer = self.call(&request);
            Box::pin(std::future::ready(answer))
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub use fetch::FetchTransport;

#[cfg(target_arch = "wasm32")]
mod fetch {
    use wasm_bindgen::JsCast as _;

    use super::{Body, DocError, Reply, Request, Response, Transport, browser_headers};

    /// The documents API from the page the website served: same-origin `fetch` with the session
    /// cookie, and the page's CSRF token on every request that changes something.
    pub struct FetchTransport {
        csrf: Option<String>,
    }

    impl FetchTransport {
        pub fn new(csrf: Option<String>) -> FetchTransport {
            FetchTransport { csrf }
        }

        /// With the token from the page's `<meta name="tura-csrf">`.
        pub fn from_page() -> FetchTransport {
            let csrf = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.query_selector("meta[name=\"tura-csrf\"]").ok().flatten())
                .and_then(|m| m.get_attribute("content"))
                .filter(|v| !v.trim().is_empty());
            FetchTransport { csrf }
        }

        /// Sends `request` with `keepalive`, so it still goes when the page is closing (`pagehide`),
        /// and doesn't wait for the answer: nothing is left to read it.
        pub fn send_keepalive(&self, request: &Request) -> Result<(), DocError> {
            let window = web_sys::window().ok_or(DocError::Unavailable)?;
            let req = build(self.csrf.as_deref(), request, true)?;
            // The promise is dropped: the browser finishes the request on its own.
            let _ = window.fetch_with_request(&req);
            Ok(())
        }
    }

    fn offline(e: wasm_bindgen::JsValue) -> DocError {
        DocError::Offline(format!("{e:?}"))
    }

    /// The browser's request for `request`: same-origin, with the session cookie and
    /// [`browser_headers`]; `keepalive` lets it outlive the page.
    fn build(csrf: Option<&str>, request: &Request, keepalive: bool) -> Result<web_sys::Request, DocError> {
        let init = web_sys::RequestInit::new();
        init.set_method(request.method.name());
        init.set_credentials(web_sys::RequestCredentials::SameOrigin);
        let headers = web_sys::Headers::new().map_err(offline)?;
        for (n, v) in browser_headers(request, csrf) {
            headers.set(&n, &v).map_err(offline)?;
        }
        match &request.body {
            Body::None => {}
            Body::Json(v) => init.set_body(&wasm_bindgen::JsValue::from_str(&v.to_string())),
            Body::Bytes(b) => init.set_body(&js_sys::Uint8Array::from(b.as_slice())),
        }
        init.set_headers(&headers);
        if keepalive {
            // `RequestInit::set_keepalive` isn't in this web-sys; the dictionary member is set as the
            // Fetch standard names it.
            js_sys::Reflect::set(&init, &wasm_bindgen::JsValue::from_str("keepalive"), &wasm_bindgen::JsValue::TRUE).map_err(offline)?;
        }
        web_sys::Request::new_with_str_and_init(&request.path, &init).map_err(offline)
    }

    async fn call(csrf: Option<String>, request: Request) -> Result<Response, DocError> {
        let window = web_sys::window().ok_or(DocError::Unavailable)?;
        let req = build(csrf.as_deref(), &request, false)?;
        let resp = wasm_bindgen_futures::JsFuture::from(window.fetch_with_request(&req)).await.map_err(offline)?;
        let resp: web_sys::Response = resp.dyn_into().map_err(offline)?;
        let mut out = Response { status: resp.status(), headers: Vec::new(), body: Vec::new() };
        for name in ["X-Document-Version", "Content-Type"] {
            if let Ok(Some(v)) = resp.headers().get(name) {
                out.headers.push((name.to_string(), v));
            }
        }
        let buffer = resp.array_buffer().map_err(offline)?;
        let buffer = wasm_bindgen_futures::JsFuture::from(buffer).await.map_err(offline)?;
        out.body = js_sys::Uint8Array::new(&buffer).to_vec();
        Ok(out)
    }

    impl Transport for FetchTransport {
        fn send(&self, request: Request) -> Reply<'_> {
            Box::pin(call(self.csrf.clone(), request))
        }
    }
}

/// A transport for a place with no server documents: every request is [`DocError::Unavailable`].
pub struct NoTransport;

impl Transport for NoTransport {
    fn send(&self, _: Request) -> Reply<'_> {
        Box::pin(std::future::ready(Err(DocError::Unavailable)))
    }
}

#[cfg(test)]
mod tests;
