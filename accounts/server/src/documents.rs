//! Shared documents over the API (`docs/shared-documents.md`): TuraWord documents, TuraPPT
//! presentations and TuraExcel workbooks kept on the server, shared by email with viewers and
//! editors, edited by one person at a time under an edit lock, every save kept as a version.
//!
//! The desktop apps authenticate with `Authorization: Bearer`; the browser versions with the
//! website's session cookie, and then every request that changes something carries `X-CSRF-Token`.
//! A document someone may not see is "not found" (404), never "forbidden", so ids can't be probed.
//! Document names and contents never reach the log.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::blobs::Blobs;
use crate::store::{
    DOC_APPS, DocLink, DocRole, DocVersion, Document, LinkScope, Locking, NewDocument, NewVersion, Person, Saved, Store, User, doc_extension,
};
use crate::{App, Early, SESSION_TTL, app_name, bad_json, crypto, error, site, store_error};

/// How long an edit lock lasts; the apps renew it every 30 seconds.
pub const LOCK_TTL: Duration = Duration::from_secs(120);
/// The largest document accepted when nothing says otherwise, in MB.
pub const DEFAULT_MAX_DOCUMENT_MB: u64 = 200;
/// The longest document name, in characters.
pub const MAX_NAME_CHARS: usize = 200;
/// The header the browser versions send the page's form token in.
pub const CSRF_HEADER: &str = "x-csrf-token";
/// The header a save, a renewal and a release carry the lock token in.
pub const LOCK_HEADER: &str = "x-lock-token";

const NOT_FOUND: &str = "There is no such document, or it isn't shared with you.";
const READ_ONLY: &str = "You can view this document but not change it.";
const OWNER_ONLY: &str = "Only the document's owner can do that.";

/// An answer with a `code` for the apps to act on.
fn coded(status: StatusCode, message: &str, code: &str) -> Response {
    (status, Json(json!({ "error": message, "code": code }))).into_response()
}

/// An answer with a `code` and the document as it is now.
fn coded_doc(status: StatusCode, message: &str, code: &str, doc: Value) -> Response {
    (status, Json(json!({ "error": message, "code": code, "document": doc }))).into_response()
}

fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, NOT_FOUND)
}

fn early(r: Response) -> Early {
    Box::new(r)
}

/// Who is asking: a bearer token (the desktop apps), or the website's session cookie (the browser
/// versions), which needs the form token in `X-CSRF-Token` and a same-site request for anything
/// that changes something.
pub(crate) async fn caller<S: Store>(app: &App<S>, method: &Method, headers: &HeaderMap) -> Result<User, Early> {
    if headers.contains_key(header::AUTHORIZATION) {
        return crate::authed(app, headers).await.map(|(u, _)| u);
    }
    let unauthorized = || early(error(StatusCode::UNAUTHORIZED, "You are not signed in, or the session has ended."));
    let token = site::cookie_token(headers).ok_or_else(unauthorized)?;
    let th = crypto::token_hash(&token).ok_or_else(unauthorized)?;
    let user = match app.store.session_user(th, SESSION_TTL).await {
        Ok(Some(u)) => u,
        Ok(None) => return Err(unauthorized()),
        Err(e) => return Err(early(store_error(e))),
    };
    let reads = matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS);
    if !reads {
        let sent = headers.get(CSRF_HEADER).and_then(|v| v.to_str().ok()).unwrap_or("");
        if !site::same_site(headers) || sent.is_empty() || sent != site::csrf_token(&token) {
            return Err(early(error(StatusCode::FORBIDDEN, "The request is missing this page's X-CSRF-Token. Reload the page and try again.")));
        }
    }
    Ok(user)
}

/// The document `id` when `me` may see it: it is theirs or shared with them and they may use its
/// app. 404 otherwise, whatever the reason.
pub(crate) async fn visible<S: Store>(app: &App<S>, me: &User, id: &str) -> Result<Document, Early> {
    if !crypto::valid_document_id(id) {
        return Err(early(not_found()));
    }
    match app.store.document(id, me.id).await {
        Ok(Some(d)) if me.may_use(&d.app) => Ok(d),
        Ok(_) => Err(early(not_found())),
        Err(e) => Err(early(store_error(e))),
    }
}

fn need_editor(d: &Document) -> Result<(), Early> {
    if d.role.may_edit() { Ok(()) } else { Err(early(error(StatusCode::FORBIDDEN, READ_ONLY))) }
}

fn need_owner(d: &Document) -> Result<(), Early> {
    if d.role == DocRole::Owner { Ok(()) } else { Err(early(error(StatusCode::FORBIDDEN, OWNER_ONLY))) }
}

/// The address the site is reached at, from the proxy's headers (`https://host`), for the links
/// people send. Empty when the host isn't plain, so the link stays a path on this site.
pub fn public_base(headers: &HeaderMap) -> String {
    let host = headers.get("x-forwarded-host").or_else(|| headers.get(header::HOST)).and_then(|v| v.to_str().ok()).unwrap_or("");
    let plain =
        !host.is_empty() && host.len() <= 255 && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'));
    if !plain {
        return String::new();
    }
    let https = headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).is_some_and(|v| v.eq_ignore_ascii_case("https"));
    format!("{}://{host}", if https { "https" } else { "http" })
}

/// The address links start with: `TURAOFFICE_PUBLIC_URL` when it is set (so a link made through an
/// internal address still works for everyone), else the proxy's headers ([`public_base`]).
pub fn base_url<S: Store>(app: &App<S>, headers: &HeaderMap) -> String {
    app.connector.base(headers).unwrap_or_default()
}

/// The link to a document people send: `/d/<id>`.
pub fn link_path(id: &str) -> String {
    format!("/d/{id}")
}

fn person_json(p: &Person) -> Value {
    json!({ "name": p.name, "email": p.email })
}

/// A document as the API shows it to account `me`.
pub fn document_json(d: &Document, me: i64, base: &str) -> Value {
    json!({
        "id": d.id,
        "app": d.app,
        "name": d.name,
        "version": d.version,
        "size": d.size,
        "owner": person_json(&d.owner),
        "role": d.role.name(),
        "created_at": d.created_at,
        "updated_at": d.updated_at,
        "updated_by": d.updated_by.as_ref().map_or_else(|| json!({ "name": "A deleted account", "email": "" }), person_json),
        "lock": d.lock.as_ref().map(|l| json!({
            "name": l.holder.name,
            "email": l.holder.email,
            "expires_at": l.expires_at,
            "mine": l.holder.id == me,
        })),
        "link": format!("{base}{}", link_path(&d.id)),
        "sharing": link_json(&d.link),
    })
}

/// What a document's link gives, as the API shows it.
pub fn link_json(l: &DocLink) -> Value {
    json!({ "scope": l.scope.name(), "role": l.role.name(), "expires_at": l.expires_at })
}

fn version_json(v: &DocVersion) -> Value {
    json!({
        "version": v.version,
        "size": v.size,
        "sha256": crypto::hex(&v.sha256),
        "author": v.author.as_ref().map_or_else(|| json!({ "name": "A deleted account", "email": "" }), person_json),
        "created_at": v.created_at,
    })
}

/// The document again after a change, as `me` sees it now, as JSON.
async fn fresh<S: Store>(app: &App<S>, me: &User, id: &str, base: &str) -> Result<Value, Early> {
    match app.store.document(id, me.id).await {
        Ok(Some(d)) => Ok(document_json(&d, me.id, base)),
        Ok(None) => Err(early(not_found())),
        Err(e) => Err(early(store_error(e))),
    }
}

/// A document's name as kept: trimmed, 1 to [`MAX_NAME_CHARS`] characters, no `/`, `\` or control
/// characters, ending in the app's extension (added when missing).
pub fn document_name(raw: &str, app: &str) -> Result<String, &'static str> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("Enter a name for the document.");
    }
    if name.chars().any(|c| c == '/' || c == '\\' || c.is_control()) {
        return Err("A document name can't contain /, \\ or control characters.");
    }
    let ext = doc_extension(app).unwrap_or("");
    let name = if name.to_ascii_lowercase().ends_with(ext) { name.to_string() } else { format!("{name}{ext}") };
    if name.chars().count() > MAX_NAME_CHARS {
        return Err("The document name is too long (200 characters at most).");
    }
    Ok(name)
}

/// The extension of a name, lowercased (`.docx`): a dot and 1 to 5 letters or digits at the end.
/// Empty when there is none (`v1.2 draft` has none).
fn extension(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if (2..=6).contains(&(name.len() - i)) && name[i + 1..].bytes().all(|b| b.is_ascii_alphanumeric()) => name[i..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// A name for `Content-Disposition`: a plain ASCII `filename` (anything else becomes `_`) and the
/// whole name percent-encoded in `filename*`.
pub fn content_disposition(name: &str) -> String {
    let plain: String =
        name.chars().map(|c| if c.is_ascii_graphic() && !matches!(c, '"' | '\\' | ';' | '%') || c == ' ' { c } else { '_' }).collect();
    let mut encoded = String::new();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(b));
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{encoded}")
}

fn content_type(name: &str) -> &'static str {
    match extension(name).as_str() {
        ".docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ".pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        ".xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => "application/octet-stream",
    }
}

fn lock_header(headers: &HeaderMap) -> String {
    headers.get(LOCK_HEADER).and_then(|v| v.to_str().ok()).unwrap_or("").trim().to_string()
}

/// The version in `If-Match` (`7`, `"7"` or `W/"7"`).
fn if_match(headers: &HeaderMap) -> Option<i32> {
    let v = headers.get(header::IF_MATCH)?.to_str().ok()?.trim();
    let v = v.strip_prefix("W/").unwrap_or(v).trim_matches('"');
    v.parse().ok().filter(|n| *n >= 1)
}

/// Why something that changes a document was refused, for the API and the website.
pub(crate) struct Refusal {
    pub status: StatusCode,
    pub message: String,
    pub code: Option<&'static str>,
}

impl Refusal {
    fn new(status: StatusCode, message: &str) -> Refusal {
        Refusal { status, message: message.to_string(), code: None }
    }

    fn coded(status: StatusCode, message: &str, code: &'static str) -> Refusal {
        Refusal { status, message: message.to_string(), code: Some(code) }
    }

    fn store(e: crate::StoreError) -> Refusal {
        let r = store_error(e);
        Refusal::new(r.status(), "The service is unavailable. Try again in a moment.")
    }

    fn response(self) -> Response {
        match self.code {
            Some(c) => coded(self.status, &self.message, c),
            None => error(self.status, &self.message),
        }
    }
}

/// The message when someone else holds the lock.
fn locked_message(d: &Document) -> String {
    match &d.lock {
        Some(l) => format!("{} is editing this document.", l.holder.name),
        None => "Someone else is editing this document.".to_string(),
    }
}

const NO_LOCK: &str = "You don't hold the edit lock for this document any more.";
const CONFLICT: &str = "Someone saved a newer version of this document meanwhile.";

/// Renames a document (editors); the extension stays.
pub(crate) async fn rename<S: Store>(app: &App<S>, d: &Document, raw: &str) -> Result<(), Refusal> {
    if !d.role.may_edit() {
        return Err(Refusal::new(StatusCode::FORBIDDEN, READ_ONLY));
    }
    let typed = extension(raw.trim());
    if !typed.is_empty() && typed != extension(&d.name) {
        return Err(Refusal::new(StatusCode::BAD_REQUEST, "The name must keep the document's extension."));
    }
    // Without an extension, the app's is added.
    let name = document_name(raw, &d.app).map_err(|m| Refusal::new(StatusCode::BAD_REQUEST, m))?;
    if extension(&name) != extension(&d.name) {
        return Err(Refusal::new(StatusCode::BAD_REQUEST, "The name must keep the document's extension."));
    }
    match app.store.rename_document(&d.id, &name).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(Refusal::new(StatusCode::NOT_FOUND, NOT_FOUND)),
        Err(e) => Err(Refusal::store(e)),
    }
}

/// Makes version `n`'s bytes the newest version (editors), unless someone else holds the lock.
pub(crate) async fn restore<S: Store>(app: &App<S>, me: &User, d: &Document, n: i32) -> Result<i32, Refusal> {
    if !d.role.may_edit() {
        return Err(Refusal::new(StatusCode::FORBIDDEN, READ_ONLY));
    }
    match app.store.restore_document(&d.id, me.id, n).await {
        Ok(Saved::Done(v)) => {
            log::info!("document {} version {n} restored as {v} by account {}", d.id, me.id);
            Ok(v)
        }
        Ok(Saved::Locked) => Err(Refusal::coded(StatusCode::LOCKED, &locked_message(d), "locked")),
        Ok(Saved::NoVersion) => Err(Refusal::new(StatusCode::NOT_FOUND, "There is no such version.")),
        Ok(_) => Err(Refusal::new(StatusCode::NOT_FOUND, NOT_FOUND)),
        Err(e) => Err(Refusal::store(e)),
    }
}

/// Shares a document with the account `email` as `role` (the owner), or changes their role.
pub(crate) async fn share<S: Store>(app: &App<S>, me: &User, d: &Document, email: &str, role: &str) -> Result<(), Refusal> {
    if d.role != DocRole::Owner {
        return Err(Refusal::new(StatusCode::FORBIDDEN, OWNER_ONLY));
    }
    let Some(role) = DocRole::parse_share(role) else {
        return Err(Refusal::new(StatusCode::BAD_REQUEST, "The role must be viewer or editor."));
    };
    let email = crate::validate::email(email).map_err(|m| Refusal::new(StatusCode::BAD_REQUEST, m))?;
    // Looking up accounts that don't exist is limited, so emails can't be tried in bulk.
    let key = format!("s:{}", me.id);
    let now = Instant::now();
    if app.share_misses.blocked(&key, now) {
        return Err(Refusal::new(StatusCode::TOO_MANY_REQUESTS, "Too many emails without an account. Wait a while and try again."));
    }
    let target = match app.store.find_account(&email).await {
        Ok(Some(a)) if !a.disabled => a.user,
        Ok(_) => {
            app.share_misses.failed(&key, now);
            return Err(Refusal::coded(StatusCode::NOT_FOUND, "There is no TuraOffice account with that email.", "no_account"));
        }
        Err(e) => return Err(Refusal::store(e)),
    };
    if target.id == d.owner.id {
        return Err(Refusal::new(StatusCode::BAD_REQUEST, "That is the document's owner."));
    }
    if !target.may_use(&d.app) {
        let m = format!("That account can't use {}. Ask an administrator to give it access.", app_name(&d.app));
        return Err(Refusal::coded(StatusCode::CONFLICT, &m, crate::NO_APP_ACCESS_CODE));
    }
    app.store.share_document(&d.id, target.id, role).await.map_err(Refusal::store)?;
    log::info!("document {} shared with account {} as {} by account {}", d.id, target.id, role.name(), me.id);
    Ok(())
}

/// Stops sharing a document with account `user_id` (the owner).
pub(crate) async fn unshare<S: Store>(app: &App<S>, me: &User, d: &Document, user_id: i64) -> Result<(), Refusal> {
    if d.role != DocRole::Owner {
        return Err(Refusal::new(StatusCode::FORBIDDEN, OWNER_ONLY));
    }
    if user_id == d.owner.id {
        return Err(Refusal::new(StatusCode::BAD_REQUEST, "The owner can't be removed."));
    }
    app.store.unshare_document(&d.id, user_id).await.map_err(Refusal::store)?;
    log::info!("document {} no longer shared with account {user_id}, by account {}", d.id, me.id);
    Ok(())
}

/// Deletes a document and its files (the owner).
pub(crate) async fn delete<S: Store>(app: &App<S>, me: &User, d: &Document) -> Result<(), Refusal> {
    if d.role != DocRole::Owner {
        return Err(Refusal::new(StatusCode::FORBIDDEN, OWNER_ONLY));
    }
    app.store.delete_document(&d.id).await.map_err(Refusal::store)?;
    if let Err(e) = app.blobs.remove_document(&d.id).await {
        // The hourly sweep removes it later.
        log::warn!("couldn't remove the files of document {}: {e}", d.id);
    }
    log::info!("document {} deleted by account {}", d.id, me.id);
    Ok(())
}

/// The people panel: the owner first, then everyone it is shared with by name, then those who
/// came through the link; and whether "Anyone with the link" may be chosen.
async fn people_json<S: Store>(app: &App<S>, id: &str) -> Result<Value, Early> {
    let people = app.store.document_people(id).await.map_err(|e| early(store_error(e)))?;
    let org = app.store.org_settings().await.map_err(|e| early(store_error(e)))?;
    let list: Vec<Value> = people
        .iter()
        .map(|a| json!({ "user_id": a.person.id, "name": a.person.name, "email": a.person.email, "role": a.role.name(), "via_link": a.via_link }))
        .collect();
    Ok(json!({ "people": list, "anyone_links": org.anyone_links }))
}

/// Seconds since 1970, now.
fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// The longest a link may be set to last: a year.
pub const MAX_LINK_DAYS: i64 = 366;

/// Checks what an owner asks the link to give: a known scope, viewer or editor, an end in the
/// future (at most [`MAX_LINK_DAYS`] ahead), and "anyone" only when the organisation allows it.
pub(crate) fn link_request(scope: &str, role: &str, expires_at: Option<i64>, anyone_allowed: bool) -> Result<DocLink, Refusal> {
    let Some(scope) = LinkScope::parse(scope) else {
        return Err(Refusal::new(StatusCode::BAD_REQUEST, "The link's scope must be people, org or anyone."));
    };
    let Some(role) = DocRole::parse_share(role) else {
        return Err(Refusal::new(StatusCode::BAD_REQUEST, "The link's role must be viewer or editor."));
    };
    if scope == LinkScope::Anyone && !anyone_allowed {
        return Err(Refusal::coded(
            StatusCode::FORBIDDEN,
            "Links that work without signing in are turned off for this organisation. Ask a superadmin.",
            "anyone_off",
        ));
    }
    let now = unix_now();
    if let Some(t) = expires_at {
        if t <= now {
            return Err(Refusal::new(StatusCode::BAD_REQUEST, "The link's end must be in the future."));
        }
        if t > now + MAX_LINK_DAYS * 86_400 {
            return Err(Refusal::new(StatusCode::BAD_REQUEST, "A link can last a year at most."));
        }
    }
    Ok(DocLink { scope, role, expires_at })
}

/// Sets what document `d`'s link gives (the owner).
pub(crate) async fn set_link<S: Store>(app: &App<S>, me: &User, d: &Document, link: DocLink) -> Result<(), Refusal> {
    if d.role != DocRole::Owner {
        return Err(Refusal::new(StatusCode::FORBIDDEN, OWNER_ONLY));
    }
    match app.store.set_document_link(&d.id, link).await {
        Ok(true) => {
            log::info!("document {} link set to {} ({}) by account {}", d.id, link.scope.name(), link.role.name(), me.id);
            Ok(())
        }
        Ok(false) => Err(Refusal::new(StatusCode::NOT_FOUND, NOT_FOUND)),
        Err(e) => Err(Refusal::store(e)),
    }
}

/// Stops sharing document `d` with everyone (the owner).
pub(crate) async fn stop_sharing<S: Store>(app: &App<S>, me: &User, d: &Document) -> Result<(), Refusal> {
    if d.role != DocRole::Owner {
        return Err(Refusal::new(StatusCode::FORBIDDEN, OWNER_ONLY));
    }
    app.store.stop_sharing(&d.id).await.map_err(Refusal::store)?;
    log::info!("document {} no longer shared, by account {}", d.id, me.id);
    Ok(())
}

/// Nobody's account id: documents seen as nobody show only what their link gives.
const NOBODY: i64 = 0;

/// Document `id` when its link works for anyone without signing in: the link says so, it hasn't
/// ended, and the organisation allows such links. Seen as nobody (a viewer).
pub(crate) async fn anyone_document<S: Store>(app: &App<S>, id: &str) -> Option<Document> {
    if !crypto::valid_document_id(id) {
        return None;
    }
    let allowed = app.store.org_settings().await.ok()?.anyone_links;
    let mut d = app.store.document(id, NOBODY).await.ok()??;
    if !allowed || d.link.scope != LinkScope::Anyone || !d.link.open_at(unix_now()) {
        return None;
    }
    d.role = DocRole::Viewer;
    Some(d)
}

/// What opening a document's link came to for a signed-in account.
pub(crate) enum Joined {
    /// They may open it (recorded when they came through the link).
    Open(Box<Document>),
    /// The link would open it, but the account may not use the document's app.
    NoAppAccess(String),
    /// No such document, or nothing gives them access.
    NotFound,
}

/// Opens document `id`'s link for `me`: their access as it is, or the link's, recorded so the
/// document shows in their "Shared with me" list.
pub(crate) async fn join<S: Store>(app: &App<S>, me: &User, id: &str) -> Result<Joined, crate::StoreError> {
    if !crypto::valid_document_id(id) {
        return Ok(Joined::NotFound);
    }
    let Some(d) = app.store.document(id, me.id).await? else {
        return Ok(Joined::NotFound);
    };
    if !me.may_use(&d.app) {
        return Ok(Joined::NoAppAccess(d.app));
    }
    if d.role != DocRole::Owner && d.link.open_at(unix_now()) {
        app.store.join_document(id, me.id).await?;
    }
    Ok(Joined::Open(Box::new(d)))
}

/// Receives an upload into a new file of document `id`: 413 past the limit, 400 when empty.
async fn receive<S: Store>(app: &App<S>, id: &str, headers: &HeaderMap, body: Body) -> Result<crate::blobs::Upload, Early> {
    let max = app.max_document;
    let too_big = || early(error(StatusCode::PAYLOAD_TOO_LARGE, &format!("The document is too large: at most {} MB.", max / (1024 * 1024))));
    let declared = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|n| n > max) {
        return Err(too_big());
    }
    let mut up = app.blobs.begin(id).await.map_err(|e| early(crate::internal(format!("can't store an upload: {e}"))))?;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(c) => c,
            Err(_) => {
                app.blobs.discard(up).await;
                return Err(early(error(StatusCode::BAD_REQUEST, "The upload broke off.")));
            }
        };
        if up.size().saturating_add(chunk.len() as u64) > max {
            app.blobs.discard(up).await;
            return Err(too_big());
        }
        if let Err(e) = up.write(&chunk).await {
            app.blobs.discard(up).await;
            return Err(early(crate::internal(format!("can't store an upload: {e}"))));
        }
    }
    if up.size() == 0 {
        app.blobs.discard(up).await;
        return Err(early(error(StatusCode::BAD_REQUEST, "The document is empty.")));
    }
    Ok(up)
}

/// Keeps a received upload as the file of version `version`: (the stored version's details).
async fn keep<S: Store>(app: &App<S>, up: crate::blobs::Upload, version: i32) -> Result<NewVersion, Early> {
    let size = i64::try_from(up.size()).unwrap_or(i64::MAX);
    let sha256 = up.sha256();
    let blob = match Blobs::new_name(version) {
        Ok(b) => b,
        Err(e) => {
            app.blobs.discard(up).await;
            return Err(early(crate::internal(e)));
        }
    };
    app.blobs.keep(up, &blob).await.map_err(|e| early(crate::internal(format!("can't store an upload: {e}"))))?;
    Ok(NewVersion { size, sha256, blob })
}

#[derive(Deserialize)]
struct CreateQuery {
    #[serde(default)]
    app: String,
    #[serde(default)]
    name: String,
    /// What the link gives from the start (`people`, `org`, `anyone`); default `org`.
    #[serde(default)]
    link: Option<String>,
    /// `viewer` or `editor`; default `editor`.
    #[serde(default)]
    link_role: Option<String>,
}

async fn create<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Query(q): Query<CreateQuery>, body: Body) -> Response {
    match create_inner(&app, &method, &headers, q, body).await {
        Ok(r) | Err(r) => *r,
    }
}

async fn create_inner<S: Store>(app: &App<S>, method: &Method, headers: &HeaderMap, q: CreateQuery, body: Body) -> Result<Early, Early> {
    let me = caller(app, method, headers).await?;
    if !DOC_APPS.iter().any(|(a, _)| *a == q.app) {
        return Err(early(error(StatusCode::BAD_REQUEST, "`app` must be turaword, turappt or turaexcel.")));
    }
    if !me.may_use(&q.app) {
        let m = format!("Your account can't use {}. Ask an administrator for access.", app_name(&q.app));
        return Err(early(coded(StatusCode::FORBIDDEN, &m, crate::NO_APP_ACCESS_CODE)));
    }
    let name = document_name(&q.name, &q.app).map_err(|m| early(error(StatusCode::BAD_REQUEST, m)))?;
    let default = DocLink::for_new_document();
    let link = if q.link.is_some() || q.link_role.is_some() {
        let org = app.store.org_settings().await.map_err(|e| early(store_error(e)))?;
        link_request(q.link.as_deref().unwrap_or(default.scope.name()), q.link_role.as_deref().unwrap_or(default.role.name()), None, org.anyone_links)
            .map_err(|r| early(r.response()))?
    } else {
        default
    };
    let id = crypto::new_document_id().map_err(|e| early(crate::internal(e)))?;
    let up = receive(app, &id, headers, body).await?;
    let first = keep(app, up, 1).await?;
    let new = NewDocument { id: id.clone(), app: q.app.clone(), name, owner_id: me.id, first, link };
    if let Err(e) = app.store.create_document(new).await {
        let _ = app.blobs.remove_document(&id).await;
        return Err(early(store_error(e)));
    }
    log::info!("document {id} ({}) created by account {}", q.app, me.id);
    let doc = fresh(app, &me, &id, &base_url(app, headers)).await?;
    Ok(early((StatusCode::CREATED, Json(json!({ "document": doc }))).into_response()))
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    app: Option<String>,
}

async fn list<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Query(q): Query<ListQuery>) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let filter = q.app.as_deref().map(str::trim).filter(|a| !a.is_empty());
    if let Some(a) = filter
        && !DOC_APPS.iter().any(|(id, _)| *id == a)
    {
        return error(StatusCode::BAD_REQUEST, "`app` must be turaword, turappt or turaexcel.");
    }
    let docs = match app.store.documents_of(me.id).await {
        Ok(d) => d,
        Err(e) => return store_error(e),
    };
    let base = base_url(&app, &headers);
    let (mut owned, mut shared) = (Vec::new(), Vec::new());
    for d in docs.iter().filter(|d| me.may_use(&d.app) && filter.is_none_or(|a| a == d.app)) {
        let j = document_json(d, me.id, &base);
        if d.role == DocRole::Owner { owned.push(j) } else { shared.push(j) }
    }
    Json(json!({ "owned": owned, "shared": shared })).into_response()
}

async fn get_one<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    match visible(&app, &me, &id).await {
        Ok(d) => Json(json!({ "document": document_json(&d, me.id, &base_url(&app, &headers)) })).into_response(),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
struct VersionQuery {
    #[serde(default)]
    version: Option<String>,
}

/// Sends version `version` (the current one for `None`) of a document `me` may see.
pub(crate) async fn send_content<S: Store>(app: &App<S>, d: &Document, version: Option<i32>) -> Response {
    let v = match app.store.document_version(&d.id, version).await {
        Ok(Some(v)) => v,
        Ok(None) => return error(StatusCode::NOT_FOUND, "There is no such version."),
        Err(e) => return store_error(e),
    };
    let (body, len) = match app.blobs.open(&d.id, &v.blob).await {
        Ok(b) => b,
        Err(e) => return crate::internal(format!("can't read version {} of document {}: {e}", v.version, d.id)),
    };
    let mut r = body.into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type(&d.name)));
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("x-document-version", HeaderValue::from(v.version));
    if let Ok(cd) = HeaderValue::from_str(&content_disposition(&d.name)) {
        h.insert(header::CONTENT_DISPOSITION, cd);
    }
    r
}

async fn get_content<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<VersionQuery>,
) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let version = match q.version.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        None => None,
        Some(v) => match v.parse::<i32>() {
            Ok(n) if n >= 1 => Some(n),
            _ => return error(StatusCode::BAD_REQUEST, "`version` must be a version number."),
        },
    };
    match visible(&app, &me, &id).await {
        Ok(d) => send_content(&app, &d, version).await,
        Err(r) => *r,
    }
}

/// Why a save from `base` with `token` can't succeed, judged from the document before the upload
/// (the store judges again, atomically, after it).
fn save_refusal(d: &Document, me: i64, token: &str, base: i32, url: &str) -> Option<Response> {
    let doc = || document_json(d, me, url);
    match &d.lock {
        Some(l) if l.holder.id != me => return Some(coded_doc(StatusCode::LOCKED, &locked_message(d), "locked", doc())),
        Some(l) if l.token != token => return Some(coded_doc(StatusCode::LOCKED, NO_LOCK, "no_lock", doc())),
        // No lock that counts: one of the caller's that expired with nobody taking it may still be
        // theirs, which the store knows.
        _ => {}
    }
    if d.version != base {
        return Some(coded_doc(StatusCode::CONFLICT, CONFLICT, "conflict", doc()));
    }
    None
}

async fn put_content<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    match put_inner(&app, &method, &headers, &id, body).await {
        Ok(r) | Err(r) => *r,
    }
}

async fn put_inner<S: Store>(app: &App<S>, method: &Method, headers: &HeaderMap, id: &str, body: Body) -> Result<Early, Early> {
    let me = caller(app, method, headers).await?;
    let d = visible(app, &me, id).await?;
    need_editor(&d)?;
    let Some(base) = if_match(headers) else {
        return Err(early(error(StatusCode::BAD_REQUEST, "If-Match must give the version the save started from.")));
    };
    let token = lock_header(headers);
    let url = base_url(app, headers);
    if let Some(r) = save_refusal(&d, me.id, &token, base, &url) {
        return Err(early(r));
    }
    let up = receive(app, id, headers, body).await?;
    let new = keep(app, up, base.saturating_add(1)).await?;
    let blob = new.blob.clone();
    let outcome = app.store.save_document(id, me.id, base, &token, new, app.lock_ttl).await;
    if !matches!(outcome, Ok(Saved::Done(_))) {
        app.blobs.remove(id, &blob).await;
    }
    let (status, message, code) = match outcome {
        Ok(Saved::Done(v)) => {
            log::info!("document {id} version {v} saved by account {}", me.id);
            let doc = fresh(app, &me, id, &url).await?;
            return Ok(early(Json(json!({ "document": doc })).into_response()));
        }
        Ok(Saved::Conflict) => (StatusCode::CONFLICT, CONFLICT.to_string(), "conflict"),
        Ok(Saved::Locked) => {
            let msg = match app.store.document(id, me.id).await {
                Ok(Some(d)) => locked_message(&d),
                _ => "Someone else is editing this document.".to_string(),
            };
            (StatusCode::LOCKED, msg, "locked")
        }
        Ok(Saved::NoLock) => (StatusCode::LOCKED, NO_LOCK.to_string(), "no_lock"),
        Ok(Saved::NoVersion | Saved::Gone) => return Err(early(not_found())),
        Err(e) => return Err(early(store_error(e))),
    };
    let doc = fresh(app, &me, id, &url).await?;
    Err(early(coded_doc(status, &message, code, doc)))
}

async fn take_lock<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let d = match visible(&app, &me, &id).await.and_then(|d| need_editor(&d).map(|()| d)) {
        Ok(d) => d,
        Err(r) => return *r,
    };
    let token = match crypto::new_lock_token() {
        Ok(t) => t,
        Err(e) => return crate::internal(e),
    };
    let url = base_url(&app, &headers);
    match app.store.lock_document(&id, me.id, &token, app.lock_ttl).await {
        Ok(Locking::Held(token)) => match fresh(&app, &me, &id, &url).await {
            Ok(doc) => Json(json!({ "lock_token": token, "expires_in": app.lock_ttl.as_secs(), "document": doc })).into_response(),
            Err(r) => *r,
        },
        Ok(Locking::Locked) => match fresh(&app, &me, &id, &url).await {
            Ok(doc) => {
                let now = app.store.document(&id, me.id).await.ok().flatten().unwrap_or(d);
                coded_doc(StatusCode::LOCKED, &locked_message(&now), "locked", doc)
            }
            Err(r) => *r,
        },
        Ok(Locking::Gone) => not_found(),
        Err(e) => store_error(e),
    }
}

async fn renew_lock<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    if let Err(r) = visible(&app, &me, &id).await.and_then(|d| need_editor(&d)) {
        return *r;
    }
    let token = lock_header(&headers);
    match app.store.renew_lock(&id, me.id, &token, app.lock_ttl).await {
        Ok(true) => Json(json!({ "expires_in": app.lock_ttl.as_secs() })).into_response(),
        Ok(false) => match fresh(&app, &me, &id, &base_url(&app, &headers)).await {
            Ok(doc) => coded_doc(StatusCode::LOCKED, NO_LOCK, "no_lock", doc),
            Err(r) => *r,
        },
        Err(e) => store_error(e),
    }
}

async fn release_lock<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    if let Err(r) = visible(&app, &me, &id).await {
        return *r;
    }
    match app.store.release_lock(&id, me.id, &lock_header(&headers)).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => store_error(e),
    }
}

async fn versions<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    if let Err(r) = visible(&app, &me, &id).await {
        return *r;
    }
    match app.store.document_versions(&id).await {
        Ok(list) => Json(json!({ "versions": list.iter().map(version_json).collect::<Vec<_>>() })).into_response(),
        Err(e) => store_error(e),
    }
}

async fn restore_version<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    Path((id, n)): Path<(String, String)>,
) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let d = match visible(&app, &me, &id).await.and_then(|d| need_editor(&d).map(|()| d)) {
        Ok(d) => d,
        Err(r) => return *r,
    };
    let Some(n) = n.parse::<i32>().ok().filter(|n| *n >= 1) else {
        return error(StatusCode::NOT_FOUND, "There is no such version.");
    };
    let url = base_url(&app, &headers);
    match restore(&app, &me, &d, n).await {
        Ok(_) => match fresh(&app, &me, &id, &url).await {
            Ok(doc) => Json(json!({ "document": doc })).into_response(),
            Err(r) => *r,
        },
        Err(r) if r.code == Some("locked") => match fresh(&app, &me, &id, &url).await {
            Ok(doc) => coded_doc(r.status, &r.message, "locked", doc),
            Err(e) => *e,
        },
        Err(r) => r.response(),
    }
}

#[derive(Deserialize)]
struct RenameReq {
    name: String,
}

async fn patch_document<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Result<Json<RenameReq>, JsonRejection>,
) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let d = match visible(&app, &me, &id).await {
        Ok(d) => d,
        Err(r) => return *r,
    };
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    if let Err(r) = rename(&app, &d, &req.name).await {
        return r.response();
    }
    match fresh(&app, &me, &id, &base_url(&app, &headers)).await {
        Ok(doc) => Json(json!({ "document": doc })).into_response(),
        Err(r) => *r,
    }
}

async fn delete_document<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let d = match visible(&app, &me, &id).await.and_then(|d| need_owner(&d).map(|()| d)) {
        Ok(d) => d,
        Err(r) => return *r,
    };
    match delete(&app, &me, &d).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(r) => r.response(),
    }
}

async fn list_people<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    if let Err(r) = visible(&app, &me, &id).await {
        return *r;
    }
    match people_json(&app, &id).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
struct ShareReq {
    email: String,
    role: String,
}

async fn add_person<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Result<Json<ShareReq>, JsonRejection>,
) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let d = match visible(&app, &me, &id).await.and_then(|d| need_owner(&d).map(|()| d)) {
        Ok(d) => d,
        Err(r) => return *r,
    };
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    if let Err(r) = share(&app, &me, &d, &req.email, &req.role).await {
        return r.response();
    }
    match people_json(&app, &id).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

async fn remove_person<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    Path((id, user)): Path<(String, String)>,
) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let d = match visible(&app, &me, &id).await.and_then(|d| need_owner(&d).map(|()| d)) {
        Ok(d) => d,
        Err(r) => return *r,
    };
    let Ok(user_id) = user.parse::<i64>() else {
        return error(StatusCode::NOT_FOUND, "That person isn't on this document.");
    };
    if let Err(r) = unshare(&app, &me, &d, user_id).await {
        return r.response();
    }
    match people_json(&app, &id).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
struct LinkReq {
    scope: String,
    role: String,
    #[serde(default)]
    expires_at: Option<i64>,
}

/// `PUT /v1/documents/{id}/link`: what the link gives (the owner).
async fn put_link<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Result<Json<LinkReq>, JsonRejection>,
) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let d = match visible(&app, &me, &id).await.and_then(|d| need_owner(&d).map(|()| d)) {
        Ok(d) => d,
        Err(r) => return *r,
    };
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    let org = match app.store.org_settings().await {
        Ok(o) => o,
        Err(e) => return store_error(e),
    };
    let link = match link_request(&req.scope, &req.role, req.expires_at, org.anyone_links) {
        Ok(l) => l,
        Err(r) => return r.response(),
    };
    if let Err(r) = set_link(&app, &me, &d, link).await {
        return r.response();
    }
    match fresh(&app, &me, &id, &base_url(&app, &headers)).await {
        Ok(doc) => Json(json!({ "document": doc })).into_response(),
        Err(r) => *r,
    }
}

/// `POST /v1/documents/{id}/join`: opens a document's link (the desktop apps' "Open a link").
async fn post_join<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    match join(&app, &me, &id).await {
        Ok(Joined::Open(d)) => Json(json!({ "document": document_json(&d, me.id, &base_url(&app, &headers)) })).into_response(),
        Ok(Joined::NoAppAccess(a)) => {
            let m = format!("This document was shared with a link, but your account can't use {}. Ask an administrator for access.", app_name(&a));
            coded(StatusCode::FORBIDDEN, &m, crate::NO_APP_ACCESS_CODE)
        }
        Ok(Joined::NotFound) => not_found(),
        Err(e) => store_error(e),
    }
}

/// `DELETE /v1/documents/{id}/shares`: stop sharing (the owner).
async fn delete_shares<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let d = match visible(&app, &me, &id).await.and_then(|d| need_owner(&d).map(|()| d)) {
        Ok(d) => d,
        Err(r) => return *r,
    };
    if let Err(r) = stop_sharing(&app, &me, &d).await {
        return r.response();
    }
    match people_json(&app, &id).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

/// `GET /v1/org`: the organisation-wide settings the apps follow.
async fn get_org<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap) -> Response {
    if let Err(r) = caller(&app, &method, &headers).await {
        return *r;
    }
    match app.store.org_settings().await {
        Ok(o) => Json(org_json(&o)).into_response(),
        Err(e) => store_error(e),
    }
}

/// The organisation-wide settings as the apps read them.
pub fn org_json(o: &crate::store::OrgSettings) -> Value {
    json!({ "anyone_links": o.anyone_links, "online_resources": o.online_resources })
}

/// The shared documents' API routes. The two content routes read their bodies themselves, up to
/// `TURAOFFICE_MAX_DOCUMENT_MB`; every other route keeps the 16 KiB limit.
pub fn routes<S: Store>() -> Router<Arc<App<S>>> {
    Router::new()
        .route("/v1/documents", get(list::<S>).post(create::<S>))
        .route("/v1/documents/{id}", get(get_one::<S>).patch(patch_document::<S>).delete(delete_document::<S>))
        .route("/v1/documents/{id}/content", get(get_content::<S>).put(put_content::<S>))
        .route("/v1/documents/{id}/lock", post(take_lock::<S>).delete(release_lock::<S>))
        .route("/v1/documents/{id}/lock/renew", post(renew_lock::<S>))
        .route("/v1/documents/{id}/versions", get(versions::<S>))
        .route("/v1/documents/{id}/versions/{n}/restore", post(restore_version::<S>))
        .route("/v1/documents/{id}/shares", get(list_people::<S>).post(add_person::<S>).delete(delete_shares::<S>))
        .route("/v1/documents/{id}/link", axum::routing::put(put_link::<S>))
        .route("/v1/documents/{id}/join", post(post_join::<S>))
        .route("/v1/org", get(get_org::<S>))
        .route("/v1/documents/{id}/shares/{user_id}", axum::routing::delete(remove_person::<S>))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_keep_the_apps_extension_and_no_path() {
        assert_eq!(document_name("  Report ", "turaword").unwrap(), "Report.docx");
        assert_eq!(document_name("Deck.PPTX", "turappt").unwrap(), "Deck.PPTX");
        assert_eq!(document_name("Deck.docx", "turappt").unwrap(), "Deck.docx.pptx");
        assert_eq!(document_name(" Budget ", "turaexcel").unwrap(), "Budget.xlsx");
        assert_eq!(document_name("Budget.XLSX", "turaexcel").unwrap(), "Budget.XLSX");
        assert_eq!(document_name("Budget.pptx", "turaexcel").unwrap(), "Budget.pptx.xlsx");
        for bad in ["", "   ", "a/b", "a\\b", "a\nb", "a\0b"] {
            assert!(document_name(bad, "turaword").is_err(), "{bad:?}");
        }
        assert!(document_name(&"a".repeat(196), "turaword").is_err());
        assert!(document_name(&"a".repeat(195), "turaword").is_ok());
        assert_eq!(extension("A.b.DOCX"), ".docx");
        assert_eq!(extension("plain"), "");
        assert_eq!(extension("v1.2 draft"), "");
        assert_eq!(extension("a."), "");
    }

    #[test]
    fn download_names_cant_break_the_header() {
        let cd = content_disposition("Q3 \"final\"; rëport\r\n.docx");
        assert!(
            cd.starts_with("attachment; filename=\"Q3 _final__ r_port__.docx\"; filename*=UTF-8''Q3%20%22final%22%3B%20r%C3%ABport%0D%0A.docx"),
            "{cd}"
        );
        assert!(HeaderValue::from_str(&cd).is_ok());
    }

    #[test]
    fn if_match_reads_plain_and_quoted_versions() {
        let mut h = HeaderMap::new();
        assert_eq!(if_match(&h), None);
        for (v, want) in [("7", Some(7)), ("\"7\"", Some(7)), ("W/\"3\"", Some(3)), ("0", None), ("x", None), ("-1", None)] {
            h.insert(header::IF_MATCH, HeaderValue::from_static(v));
            assert_eq!(if_match(&h), want, "{v}");
        }
    }

    #[test]
    fn links_use_the_proxys_address_when_it_is_plain() {
        let mut h = HeaderMap::new();
        assert_eq!(public_base(&h), "");
        h.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8787"));
        assert_eq!(public_base(&h), "http://127.0.0.1:8787");
        h.insert("x-forwarded-host", HeaderValue::from_static("turaoffice.example.com"));
        h.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        assert_eq!(public_base(&h), "https://turaoffice.example.com");
        h.insert("x-forwarded-host", HeaderValue::from_static("evil.com/<x>"));
        assert_eq!(public_base(&h), "");
    }
}
