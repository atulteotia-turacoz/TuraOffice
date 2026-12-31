//! Canva (`docs/canva.md`): each person may connect their own Canva account and use it from
//! TuraPPT and TuraWord. The server holds the integration's client secret (it must never ship in a
//! desktop app), runs the OAuth sign-in (authorization code with PKCE), keeps each person's tokens
//! sealed with `TURAOFFICE_SECRET_KEY`, refreshes them, and passes the apps' requests on to Canva's
//! Connect API.
//!
//! Who may use it: the integration's credentials (entered by a superadmin on the Admin page or with
//! `turaoffice-admin canva credentials`, the secret sealed with `TURAOFFICE_SECRET_KEY`; or
//! `TURAOFFICE_CANVA_CLIENT_ID` and `_CLIENT_SECRET` in the server's environment, which win), the
//! server's `TURAOFFICE_SECRET_KEY`, the organisation-wide switch (the Admin page, `turaoffice-admin canva`;
//! off by default), each account's own switch, and the person's consent to [`NOTICE`] (version
//! [`NOTICE_VERSION`]), which every call that reaches Canva needs.
//!
//! - `GET /v1/canva`: whether it can be used, whether the account is connected, and the notice.
//! - `POST /v1/canva/consent`: agree to the notice, or withdraw (which also disconnects).
//! - `POST /v1/canva/connect`: the Canva sign-in address to open in the browser.
//! - `GET /oauth/canva/callback`: where Canva sends the browser back (registered with Canva).
//! - `POST /v1/canva/disconnect`: revokes the tokens at Canva and forgets them.
//! - `GET /v1/canva/designs`, `GET /v1/canva/designs/{id}`, `GET /v1/canva/designs/{id}/thumbnail`,
//!   `POST /v1/canva/designs`: list (search), one design, its thumbnail, create one of a size.
//! - `POST /v1/canva/imports`, `GET /v1/canva/imports/{job}`: a .pptx, .docx or .pdf becomes a design.
//! - `POST /v1/canva/exports`, `GET /v1/canva/exports/{job}`, `GET /v1/canva/exports/{job}/files/{n}`:
//!   a design as .pptx, .pdf, .png or .jpg, the file streamed through the server.
//!
//! Tokens never reach the apps, the log or any answer; files pass through without being stored.

pub mod api;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Form, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::limiter::Limiter;
use crate::site::{self, Fields, Visitor, esc, field};
use crate::store::{CanvaCredentials, CanvaOrg, CanvaRecord, CanvaTokens, Store, User};
use crate::{App, Early, documents};
use api::{Call, Failure};

/// The version of [`NOTICE`]. Raise it whenever the notice's meaning changes: everyone is then
/// asked to agree again before Canva works for them.
pub const NOTICE_VERSION: i32 = 1;

/// What a person agrees to before anything of theirs goes to Canva (plain text, paragraphs
/// separated by blank lines). `GET /v1/canva` returns it; the apps show it.
pub const NOTICE: &str = "Before you connect Canva to TuraPPT or TuraWord, please read this. Canva is an online design service \
outside TuraOffice, run by Canva under its own terms and privacy policy.

What is sent: only what you choose to send, each time you choose it: the presentation or document you open in Canva (the \
whole file, with its text, pictures and speaker notes), the title and size of a design you create, and which of your designs \
you ask to see, insert or bring back. Nothing is sent in the background.

Under whose account: your own Canva account, which you connect by signing in to Canva in your browser. The TuraOffice \
server keeps that connection (encrypted) so it can act for you when you ask; it never gives it to the apps or anyone else. \
You can disconnect at any time in the app, which ends the connection at Canva.

What TuraOffice keeps: the server passes files between the app and Canva without storing them. It records only that a \
request was made (your account, the kind of request, the size and the time) and when you agreed to this notice.

Your responsibility: medical documents can contain patient data and confidential sponsor or study information. Do not send \
patient-identifiable or confidential information to Canva unless your organisation and the study's agreements allow it. \
Designs stay in your Canva account until you delete them there.

Your choice: using Canva is voluntary. You can withdraw your consent at any time in the app; that also disconnects Canva. \
Withdrawing does not delete what was already sent to Canva.";

/// The scopes asked for: list and read designs, read their content (exports), create designs
/// (new designs and imports). Each must also be ticked in the integration's settings on canva.dev.
pub const SCOPES: &str = "design:meta:read design:content:read design:content:write";
/// The callback path registered with Canva as the redirect URL (after the public address).
pub const CALLBACK_PATH: &str = "/oauth/canva/callback";
/// How long a Canva sign-in started from an app may take.
pub const PENDING_TTL: Duration = Duration::from_secs(15 * 60);
/// Requests to Canva one account may make in [`WINDOW`] (job polling included).
pub const PER_WINDOW: u32 = 120;
pub const WINDOW: Duration = Duration::from_secs(60);
/// The largest file sent to Canva by default, in MB (`TURAOFFICE_CANVA_MAX_UPLOAD_MB`).
pub const DEFAULT_MAX_UPLOAD_MB: u64 = 100;
/// The largest `TURAOFFICE_CANVA_MAX_UPLOAD_MB` accepted.
pub const MAX_UPLOAD_MB_LIMIT: u64 = 1024;
/// The largest file brought back from Canva.
pub const MAX_DOWNLOAD: u64 = 500 * 1024 * 1024;
/// A token this close to its end is refreshed first.
const REFRESH_MARGIN: i64 = 120;
/// How long a design's thumbnail address from a list is used (Canva's last 15 minutes).
const THUMB_TTL: Duration = Duration::from_secs(10 * 60);
/// Canva's limits on a custom design's size, in pixels.
pub const MIN_SIDE: u32 = 40;
pub const MAX_SIDE: u32 = 8000;
pub const MAX_AREA: u64 = 25_000_000;
/// The longest design title Canva accepts on import, in characters.
const MAX_IMPORT_TITLE: usize = 50;
/// The file types the apps may send to Canva: (MIME type, extension).
pub const IMPORT_TYPES: [(&str, &str); 3] = [
    ("application/vnd.openxmlformats-officedocument.presentationml.presentation", "pptx"),
    ("application/vnd.openxmlformats-officedocument.wordprocessingml.document", "docx"),
    ("application/pdf", "pdf"),
];

/// What the sealed client secret saved on the Admin page is sealed for (with account 0).
const CLIENT_SECRET_PURPOSE: &str = "canva-client-secret";
/// The longest client secret accepted.
const MAX_SECRET_LEN: usize = 500;

/// Whether `id` looks like a Canva client ID.
fn valid_client_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && id.bytes().all(|b| b.is_ascii_graphic())
}

/// Whether `secret` looks like a Canva client secret.
fn valid_client_secret(secret: &str) -> bool {
    !secret.is_empty() && secret.len() <= MAX_SECRET_LEN && secret.bytes().all(|b| b.is_ascii_graphic())
}

/// Where the Canva credentials in use come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// `TURAOFFICE_CANVA_CLIENT_ID` and `_CLIENT_SECRET` in the server's environment (they win).
    Environment,
    /// Saved by a superadmin (the Admin page or the command line).
    Stored,
}

/// The Canva credentials in use. `Debug` hides the secret.
#[derive(Clone)]
pub struct Credentials {
    pub client_id: String,
    client_secret: String,
    pub source: Source,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials").field("client_id", &self.client_id).field("client_secret", &"<hidden>").field("source", &self.source).finish()
    }
}

/// The credentials in use: the environment's when set, otherwise the ones a superadmin saved (when
/// `TURAOFFICE_SECRET_KEY` opens them). `None`: Canva isn't set up.
pub async fn credentials<S: Store>(app: &App<S>) -> Result<Option<Credentials>, crate::store::StoreError> {
    if let Some((id, secret)) = app.canva.settings.credentials() {
        return Ok(Some(Credentials { client_id: id.into(), client_secret: secret.into(), source: Source::Environment }));
    }
    let Some(stored) = app.store.canva_credentials().await? else {
        return Ok(None);
    };
    Ok(open_stored(app.assist.settings.secret.as_ref(), &stored))
}

/// The saved credentials opened with the server's secret.
fn open_stored(secret: Option<&crate::assist::secret::SecretKey>, stored: &CanvaCredentials) -> Option<Credentials> {
    match secret?.open_for(CLIENT_SECRET_PURPOSE, 0, &stored.sealed_secret) {
        Some(client_secret) => Some(Credentials { client_id: stored.client_id.clone(), client_secret, source: Source::Stored }),
        None => {
            log::warn!("canva: the saved client secret can't be opened (has TURAOFFICE_SECRET_KEY changed?); enter it again on the Admin page");
            None
        }
    }
}

/// Checks a client ID and secret and seals the secret with `secret` for the store.
pub fn seal_credentials(secret: Option<&crate::assist::secret::SecretKey>, client_id: &str, client_secret: &str) -> Result<Vec<u8>, String> {
    if !valid_client_id(client_id) {
        return Err("That isn't a Canva client ID (letters, digits and punctuation, no spaces, at most 200 characters).".into());
    }
    if !valid_client_secret(client_secret) {
        return Err(format!("That isn't a Canva client secret (no spaces, at most {MAX_SECRET_LEN} characters)."));
    }
    let secret = secret.ok_or("The client secret can't be saved: TURAOFFICE_SECRET_KEY is not set in the server's environment.")?;
    secret.seal_for(CLIENT_SECRET_PURPOSE, 0, client_secret)
}

/// The server's Canva settings. `Debug` hides the secret.
#[derive(Clone)]
pub struct Settings {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    /// Canva's REST API ([`api::API_URL`]; tests point it at a fake).
    pub api_url: String,
    /// Canva's sign-in page ([`api::AUTHORIZE_URL`]).
    pub authorize_url: String,
    /// The largest file sent to Canva, in bytes.
    pub max_upload: u64,
    /// Tests only: download addresses may be plain HTTP on loopback.
    pub allow_http_downloads: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            client_id: None,
            client_secret: None,
            api_url: api::API_URL.into(),
            authorize_url: api::AUTHORIZE_URL.into(),
            max_upload: DEFAULT_MAX_UPLOAD_MB * 1024 * 1024,
            allow_http_downloads: false,
        }
    }
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("client_id", &self.client_id)
            .field("client_secret", &if self.client_secret.is_some() { "<set>" } else { "<not set>" })
            .field("api_url", &self.api_url)
            .field("authorize_url", &self.authorize_url)
            .field("max_upload", &self.max_upload)
            .finish_non_exhaustive()
    }
}

impl Settings {
    /// The settings from the configuration's lookup `get` (file, then environment).
    pub fn from_lookup(get: &dyn Fn(&str) -> Option<String>) -> Result<Settings, String> {
        let mut s = Settings::default();
        let id = get("TURAOFFICE_CANVA_CLIENT_ID").map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let secret = get("TURAOFFICE_CANVA_CLIENT_SECRET").map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        match (&id, &secret) {
            (Some(_), None) => return Err("TURAOFFICE_CANVA_CLIENT_ID is set but TURAOFFICE_CANVA_CLIENT_SECRET is not".into()),
            (None, Some(_)) => return Err("TURAOFFICE_CANVA_CLIENT_SECRET is set but TURAOFFICE_CANVA_CLIENT_ID is not".into()),
            _ => {}
        }
        if let Some(i) = &id
            && !valid_client_id(i)
        {
            return Err("TURAOFFICE_CANVA_CLIENT_ID is not a client ID".into());
        }
        s.client_id = id;
        s.client_secret = secret;
        if let Some(v) = get("TURAOFFICE_CANVA_MAX_UPLOAD_MB") {
            let mb = v
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|n| (1..=MAX_UPLOAD_MB_LIMIT).contains(n))
                .ok_or_else(|| format!("TURAOFFICE_CANVA_MAX_UPLOAD_MB must be a number of MB from 1 to {MAX_UPLOAD_MB_LIMIT}"))?;
            s.max_upload = mb * 1024 * 1024;
        }
        Ok(s)
    }

    fn credentials(&self) -> Option<(&str, &str)> {
        Some((self.client_id.as_deref()?, self.client_secret.as_deref()?))
    }
}

/// A Canva sign-in started from an app, waiting for Canva to send the browser back.
struct Pending {
    user_id: i64,
    verifier: String,
    redirect_uri: String,
    started: Instant,
}

/// Canva as the server runs it: its settings, the sign-ins under way, the per-account limit and the
/// HTTP client.
pub struct Canva {
    pub settings: Settings,
    pending: Mutex<HashMap<String, Pending>>,
    /// One refresh at a time per account: Canva's refresh tokens work once.
    refreshing: Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>,
    /// Thumbnail addresses from the last lists: (account, design) → (address, when).
    thumbs: Mutex<HashMap<(i64, String), (String, Instant)>>,
    pub(crate) limiter: Limiter,
    http: OnceLock<Result<reqwest::Client, String>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Canva {
    pub fn new(settings: Settings) -> Canva {
        Canva {
            settings,
            pending: Mutex::new(HashMap::new()),
            refreshing: Mutex::new(HashMap::new()),
            thumbs: Mutex::new(HashMap::new()),
            limiter: Limiter::new(PER_WINDOW, WINDOW),
            http: OnceLock::new(),
        }
    }

    fn http(&self) -> Result<&reqwest::Client, Early> {
        self.http.get_or_init(api::client).as_ref().map_err(crate::early_internal)
    }

    fn api<'a>(&'a self, creds: &'a Credentials) -> Result<api::Api<'a>, Early> {
        Ok(api::Api { http: self.http()?, api_url: &self.settings.api_url, client_id: &creds.client_id, client_secret: &creds.client_secret })
    }

    fn refresh_lock(&self, user_id: i64) -> Arc<tokio::sync::Mutex<()>> {
        lock(&self.refreshing).entry(user_id).or_default().clone()
    }

    fn remember_thumb(&self, user_id: i64, design: &str, url: &str) {
        let mut t = lock(&self.thumbs);
        let now = Instant::now();
        if t.len() > 20_000 {
            t.retain(|_, (_, at)| now.saturating_duration_since(*at) < THUMB_TTL);
        }
        t.insert((user_id, design.to_string()), (url.to_string(), now));
    }

    fn thumb(&self, user_id: i64, design: &str) -> Option<String> {
        let t = lock(&self.thumbs);
        t.get(&(user_id, design.to_string())).filter(|(_, at)| at.elapsed() < THUMB_TTL).map(|(u, _)| u.clone())
    }
}

/// Why Canva can't be used by an account, if it can't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Off {
    /// No Canva client ID and secret (saved or in the environment), or no `TURAOFFICE_SECRET_KEY`.
    Server,
    /// The organisation-wide switch.
    Organisation,
    /// An administrator turned it off for the account.
    Account,
    /// The account may use neither TuraPPT nor TuraWord.
    NoApps,
}

impl Off {
    fn code(self) -> &'static str {
        match self {
            Off::Server => "not_configured",
            Off::Organisation => "organisation",
            Off::Account => "account",
            Off::NoApps => "no_apps",
        }
    }

    fn message(self) -> &'static str {
        match self {
            Off::Server => "Canva isn't set up on this TuraOffice server. Ask your TuraOffice administrator.",
            Off::Organisation => "Canva is turned off for everyone in your organisation. Ask your TuraOffice administrator.",
            Off::Account => "Canva is turned off for your account. Ask your TuraOffice administrator.",
            Off::NoApps => "Your account may use neither TuraPPT nor TuraWord.",
        }
    }
}

fn configured<S: Store>(app: &App<S>, creds: Option<&Credentials>) -> bool {
    creds.is_some() && app.assist.settings.secret.is_some()
}

pub(crate) fn off_for<S: Store>(app: &App<S>, org: CanvaOrg, creds: Option<&Credentials>, me: &User, rec: &CanvaRecord) -> Option<Off> {
    if !configured(app, creds) {
        Some(Off::Server)
    } else if !org.enabled {
        Some(Off::Organisation)
    } else if rec.disabled {
        Some(Off::Account)
    } else if !me.may_use("turappt") && !me.may_use("turaword") {
        Some(Off::NoApps)
    } else {
        None
    }
}

/// An error answer: `{"error": code, "code": code, "message": …}`.
fn error_json(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": code, "code": code, "message": message }))).into_response()
}

fn err(status: StatusCode, off: Off) -> Response {
    let code = if off == Off::Server { "canva_not_configured" } else { "canva_disabled" };
    (status, Json(json!({ "error": code, "code": code, "reason": off.code(), "message": off.message() }))).into_response()
}

fn bad(message: &str) -> Early {
    Box::new(error_json(StatusCode::BAD_REQUEST, "bad_request", message))
}

fn not_connected() -> Early {
    Box::new(error_json(
        StatusCode::PRECONDITION_FAILED,
        "not_connected",
        "Your Canva account isn't connected, or Canva ended the connection. Connect to Canva again.",
    ))
}

fn store_err(e: crate::store::StoreError) -> Early {
    Box::new(crate::store_error(e))
}

/// The credentials in use, or the "not set up" answer.
async fn need_credentials<S: Store>(app: &App<S>) -> Result<Credentials, Early> {
    credentials(app).await.map_err(store_err)?.ok_or_else(|| Box::new(err(StatusCode::SERVICE_UNAVAILABLE, Off::Server)))
}

/// The caller, with this API's error shape for "not signed in" and a missing form token.
async fn caller<S: Store>(app: &App<S>, method: &Method, headers: &HeaderMap) -> Result<User, Early> {
    documents::caller(app, method, headers).await.map_err(|r| match r.status() {
        StatusCode::UNAUTHORIZED => {
            Box::new(error_json(StatusCode::UNAUTHORIZED, "not_signed_in", "You are not signed in, or the session has ended."))
        }
        _ => r,
    })
}

/// The checks every call that reaches Canva passes, in order: signed in, Canva on for the account,
/// consent to the current notice, and the per-account limit.
async fn gate<S: Store>(app: &App<S>, method: &Method, headers: &HeaderMap) -> Result<(User, CanvaRecord), Early> {
    let me = caller(app, method, headers).await?;
    let rec = app.store.canva_of(me.id).await.map_err(store_err)?;
    let org = app.store.canva_org().await.map_err(store_err)?;
    let creds = credentials(app).await.map_err(store_err)?;
    if let Some(off) = off_for(app, org, creds.as_ref(), &me, &rec) {
        let status = if off == Off::Server { StatusCode::SERVICE_UNAVAILABLE } else { StatusCode::FORBIDDEN };
        return Err(Box::new(err(status, off)));
    }
    if !rec.consent.is_some_and(|c| c.version == NOTICE_VERSION) {
        let message = if rec.consent.is_some() {
            "The Canva notice has changed. Read it and agree again before using Canva."
        } else {
            "Read the Canva notice and agree to it before using Canva."
        };
        return Err(Box::new(
            (
                StatusCode::PRECONDITION_REQUIRED,
                Json(json!({ "error": "consent_required", "code": "consent_required", "notice_version": NOTICE_VERSION, "message": message })),
            )
                .into_response(),
        ));
    }
    let now = Instant::now();
    let key = format!("canva:{}", me.id);
    if app.canva.limiter.blocked(&key, now) {
        return Err(Box::new(error_json(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many Canva requests. Wait a minute and try again.")));
    }
    app.canva.limiter.failed(&key, now);
    Ok((me, rec))
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// The tokens sealed for `user_id`.
fn seal<S: Store>(app: &App<S>, user_id: i64, t: &api::Tokens) -> Result<CanvaTokens, Early> {
    let secret = app.assist.settings.secret.as_ref().ok_or_else(|| Box::new(err(StatusCode::SERVICE_UNAVAILABLE, Off::Server)))?;
    let s = |purpose: &str, v: &str| secret.seal_for(purpose, user_id, v).map_err(|e| crate::early_internal(&e));
    Ok(CanvaTokens {
        sealed_access: s("canva-access", &t.access)?,
        sealed_refresh: s("canva-refresh", &t.refresh)?,
        expires_at: unix_now() + t.expires_in.clamp(60, 60 * 60 * 24 * 30),
        scope: t.scope.clone(),
        connected_at: unix_now(),
    })
}

/// The person's access token, refreshed first when it is about to end (or `force`d after Canva
/// refused it). Tokens that can't be opened or refreshed are forgotten: the person connects again.
async fn access_token<S: Store>(app: &App<S>, user_id: i64, rec: &CanvaRecord, force: bool) -> Result<String, Early> {
    let secret = app.assist.settings.secret.as_ref().ok_or_else(|| Box::new(err(StatusCode::SERVICE_UNAVAILABLE, Off::Server)))?;
    let t = rec.tokens.as_ref().ok_or_else(not_connected)?;
    if !force && t.expires_at > unix_now() + REFRESH_MARGIN {
        return match secret.open_for("canva-access", user_id, &t.sealed_access) {
            Some(a) => Ok(a),
            None => forget(app, user_id, "its tokens can't be opened (has TURAOFFICE_SECRET_KEY changed?)").await,
        };
    }
    let guard = app.canva.refresh_lock(user_id);
    let _held = guard.lock().await;
    // Another request may have refreshed while this one waited.
    let now = app.store.canva_of(user_id).await.map_err(store_err)?;
    let Some(t) = now.tokens else {
        return Err(not_connected());
    };
    if t.sealed_access != rec.tokens.as_ref().map_or_else(Vec::new, |o| o.sealed_access.clone()) && t.expires_at > unix_now() + REFRESH_MARGIN {
        return match secret.open_for("canva-access", user_id, &t.sealed_access) {
            Some(a) => Ok(a),
            None => forget(app, user_id, "its tokens can't be opened").await,
        };
    }
    let Some(refresh) = secret.open_for("canva-refresh", user_id, &t.sealed_refresh) else {
        return forget(app, user_id, "its tokens can't be opened (has TURAOFFICE_SECRET_KEY changed?)").await;
    };
    let creds = need_credentials(app).await?;
    match app.canva.api(&creds)?.refresh(&refresh).await {
        Ok(new) => {
            let sealed = seal(app, user_id, &new)?;
            app.store.save_canva_tokens(user_id, &sealed).await.map_err(store_err)?;
            Ok(new.access)
        }
        Err(Failure::Unauthorized | Failure::Refused(400..=403, _, _)) => forget(app, user_id, "Canva refused to refresh its tokens").await,
        Err(f) => Err(failure(f)),
    }
}

async fn forget<T, S: Store>(app: &App<S>, user_id: i64, why: &str) -> Result<T, Early> {
    log::warn!("canva: account {user_id} disconnected: {why}");
    app.store.delete_canva_tokens(user_id).await.map_err(store_err)?;
    Err(not_connected())
}

/// A failure at Canva as an answer.
fn failure(f: Failure) -> Early {
    Box::new(match f {
        Failure::Unauthorized => return not_connected(),
        Failure::RateLimited(retry, _) => {
            let mut r = error_json(StatusCode::TOO_MANY_REQUESTS, "canva_rate_limited", "Canva is limiting requests for now. Wait a minute and try again.");
            if let Some(s) = retry
                && let Ok(v) = HeaderValue::from_str(&s.min(3600).to_string())
            {
                r.headers_mut().insert(header::RETRY_AFTER, v);
            }
            r
        }
        Failure::Refused(404, code, _) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "not_found", "code": "not_found", "canva_code": code, "message": "Canva doesn't have that design or job (or its result has expired)." })),
        )
            .into_response(),
        Failure::Refused(status, code, message) => {
            log::warn!("canva: Canva answered {status} {code}: {message}");
            let text = if message.is_empty() { format!("Canva refused the request ({code}).") } else { format!("Canva refused the request: {message}") };
            (StatusCode::BAD_GATEWAY, Json(json!({ "error": "canva_error", "code": "canva_error", "canva_status": status, "canva_code": code, "message": text })))
                .into_response()
        }
        Failure::Unreachable(m) => {
            log::warn!("canva: {m}");
            error_json(StatusCode::BAD_GATEWAY, "canva_unreachable", &m)
        }
    })
}

/// Runs a REST call for the person: with their token, once more with a refreshed token when Canva
/// refuses the first.
async fn call_canva<S: Store>(app: &App<S>, me: &User, rec: &CanvaRecord, call: &Call) -> Result<Value, Early> {
    let token = access_token(app, me.id, rec, false).await?;
    let creds = need_credentials(app).await?;
    match app.canva.api(&creds)?.send(&token, call).await {
        Err(Failure::Unauthorized) => {
            let token = access_token(app, me.id, rec, true).await?;
            app.canva.api(&creds)?.send(&token, call).await.map_err(failure)
        }
        other => other.map_err(failure),
    }
}

/// What `GET /v1/canva` (and the consent and disconnect calls) answer.
async fn status_json<S: Store>(app: &App<S>, me: &User) -> Result<Value, Early> {
    let rec = app.store.canva_of(me.id).await.map_err(store_err)?;
    let org = app.store.canva_org().await.map_err(store_err)?;
    let creds = credentials(app).await.map_err(store_err)?;
    let off = off_for(app, org, creds.as_ref(), me, &rec);
    Ok(json!({
        "available": off.is_none(),
        "reason": off.map(Off::code),
        "message": off.map(Off::message),
        "connected": rec.tokens.is_some(),
        "connected_at": rec.tokens.as_ref().map(|t| t.connected_at),
        "consent": {
            "given": rec.consent.is_some_and(|c| c.version == NOTICE_VERSION),
            "version": rec.consent.map(|c| c.version),
            "at": rec.consent.map(|c| c.at),
        },
        "notice_version": NOTICE_VERSION,
        "notice": NOTICE,
        "max_upload_bytes": app.canva.settings.max_upload,
        "import_types": IMPORT_TYPES.iter().map(|(_, e)| *e).collect::<Vec<_>>(),
    }))
}

async fn status<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(me) => me,
        Err(r) => return *r,
    };
    match status_json(&app, &me).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
struct ConsentReq {
    accept: bool,
    #[serde(default)]
    version: Option<i32>,
}

/// `POST /v1/canva/consent`: agree to the notice shown (its version must be the current one) or
/// withdraw, which also disconnects Canva.
async fn consent<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    body: Result<Json<ConsentReq>, JsonRejection>,
) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(me) => me,
        Err(r) => return *r,
    };
    let Ok(Json(req)) = body else {
        return *bad("Send {\"accept\": true, \"version\": <notice_version>} to agree, or {\"accept\": false} to withdraw.");
    };
    if req.accept {
        match req.version {
            Some(NOTICE_VERSION) => {}
            Some(_) => {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({ "error": "notice_changed", "code": "notice_changed", "notice_version": NOTICE_VERSION,
                        "message": "The notice has changed since it was shown. Read the current notice and agree again." })),
                )
                    .into_response();
            }
            None => return *bad("`version` must be the notice_version that was shown."),
        }
        if let Err(e) = app.store.set_canva_consent(me.id, Some(NOTICE_VERSION)).await {
            return crate::store_error(e);
        }
        log::info!("canva: account {} agreed to notice version {NOTICE_VERSION}", me.id);
    } else {
        if let Err(e) = app.store.set_canva_consent(me.id, None).await {
            return crate::store_error(e);
        }
        log::info!("canva: account {} withdrew consent", me.id);
        if let Err(r) = disconnect_account(&app, me.id).await {
            return *r;
        }
    }
    match status_json(&app, &me).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

/// Revokes the account's tokens at Canva (as far as Canva can be reached) and forgets them.
pub(crate) async fn disconnect_account<S: Store>(app: &App<S>, user_id: i64) -> Result<bool, Early> {
    let rec = app.store.canva_of(user_id).await.map_err(store_err)?;
    let Some(t) = rec.tokens else {
        return Ok(false);
    };
    let creds = credentials(app).await.ok().flatten();
    if let (Some(secret), Some(creds)) = (app.assist.settings.secret.as_ref(), creds.as_ref())
        && let Ok(api) = app.canva.api(creds)
    {
        for (purpose, sealed) in [("canva-refresh", &t.sealed_refresh), ("canva-access", &t.sealed_access)] {
            if let Some(token) = secret.open_for(purpose, user_id, sealed)
                && let Err(f) = api.revoke(&token).await
            {
                log::warn!("canva: revoking account {user_id}'s {purpose} token failed: {f:?}");
            }
        }
    }
    let had = app.store.delete_canva_tokens(user_id).await.map_err(store_err)?;
    log::info!("canva: account {user_id} disconnected");
    Ok(had)
}

/// `POST /v1/canva/disconnect`.
async fn disconnect<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(me) => me,
        Err(r) => return *r,
    };
    if let Err(r) = disconnect_account(&app, me.id).await {
        return *r;
    }
    match status_json(&app, &me).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

/// `POST /v1/canva/connect`: a new Canva sign-in for the caller; answers the address to open in the
/// browser. The PKCE verifier stays here; Canva gets its challenge.
async fn connect<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap) -> Response {
    let me = match gate(&app, &method, &headers).await {
        Ok((me, _)) => me,
        Err(r) => return *r,
    };
    let Some(base) = app.connector.base(&headers) else {
        return error_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "canva_not_configured",
            "The server doesn't know its public address (TURAOFFICE_PUBLIC_URL).",
        );
    };
    let (Ok(state), Ok((verifier, challenge))) = (api::random_state(), api::pkce_pair()) else {
        return crate::internal("canva: no random numbers");
    };
    let redirect_uri = format!("{base}{CALLBACK_PATH}");
    {
        let mut p = lock(&app.canva.pending);
        p.retain(|_, v| v.started.elapsed() < PENDING_TTL && v.user_id != me.id);
        if p.len() > 10_000 {
            return error_json(StatusCode::SERVICE_UNAVAILABLE, "busy", "Too many Canva sign-ins are under way. Try again in a few minutes.");
        }
        p.insert(state.clone(), Pending { user_id: me.id, verifier, redirect_uri: redirect_uri.clone(), started: Instant::now() });
    }
    let creds = match need_credentials(&app).await {
        Ok(c) => c,
        Err(r) => return *r,
    };
    let client_id = creds.client_id.as_str();
    let Ok(mut url) = url::Url::parse(&app.canva.settings.authorize_url) else {
        return crate::internal("canva: the authorize address is not a URL");
    };
    url.query_pairs_mut()
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("scope", SCOPES)
        .append_pair("response_type", "code")
        .append_pair("client_id", client_id)
        .append_pair("state", &state)
        .append_pair("redirect_uri", &redirect_uri);
    log::info!("canva: account {} started connecting", me.id);
    Json(json!({ "url": url.as_str(), "expires_in": PENDING_TTL.as_secs(), "redirect_uri": redirect_uri })).into_response()
}

#[derive(Deserialize)]
struct CallbackQuery {
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

fn callback_page(status: StatusCode, title: &str, text: &str) -> Response {
    site::html(status, site::page(title, None, &format!("<section class=\"wrap narrow\"><h1>{}</h1><p>{}</p></section>", esc(title), esc(text))))
}

/// `GET /oauth/canva/callback`: Canva sends the browser back here with the code and the state.
async fn callback<S: Store>(State(app): State<Arc<App<S>>>, Query(q): Query<CallbackQuery>) -> Response {
    let pending = q.state.as_deref().and_then(|s| lock(&app.canva.pending).remove(s)).filter(|p| p.started.elapsed() < PENDING_TTL);
    let Some(p) = pending else {
        return callback_page(
            StatusCode::BAD_REQUEST,
            "Canva sign-in expired",
            "This Canva sign-in is unknown or has expired. Start again with Connect to Canva in TuraPPT or TuraWord.",
        );
    };
    if let Some(e) = q.error.as_deref() {
        log::info!("canva: account {} didn't connect: {}", p.user_id, api::clean(e));
        let text = if e == "access_denied" {
            "Canva wasn't connected: access was not allowed. You can close this tab."
        } else {
            "Canva wasn't connected: Canva reported an error. You can close this tab and try again from the app."
        };
        return callback_page(StatusCode::OK, "Canva not connected", text);
    }
    let Some(code) = q.code.as_deref().filter(|c| !c.is_empty() && c.len() <= 2048) else {
        return callback_page(StatusCode::BAD_REQUEST, "Canva not connected", "Canva sent no authorization code. Try again from the app.");
    };
    // The account must still be allowed now.
    let me = match app.store.account(p.user_id).await {
        Ok(Some(a)) if !a.disabled => a.user,
        Ok(_) => return callback_page(StatusCode::FORBIDDEN, "Canva not connected", "Your TuraOffice account can't use Canva."),
        Err(e) => return crate::store_error(e),
    };
    let (rec, org) = match (app.store.canva_of(me.id).await, app.store.canva_org().await) {
        (Ok(r), Ok(o)) => (r, o),
        (Err(e), _) | (_, Err(e)) => return crate::store_error(e),
    };
    let creds = match credentials(&app).await {
        Ok(c) => c,
        Err(e) => return crate::store_error(e),
    };
    if let Some(off) = off_for(&app, org, creds.as_ref(), &me, &rec) {
        return callback_page(StatusCode::FORBIDDEN, "Canva not connected", off.message());
    }
    let Some(creds) = creds else {
        return callback_page(StatusCode::FORBIDDEN, "Canva not connected", Off::Server.message());
    };
    let api = match app.canva.api(&creds) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let tokens = match api.exchange(code, &p.verifier, &p.redirect_uri).await {
        Ok(t) => t,
        Err(f) => {
            log::warn!("canva: account {}'s code exchange failed: {f:?}", me.id);
            return callback_page(StatusCode::BAD_GATEWAY, "Canva not connected", "Canva didn't accept the sign-in. Try again from the app.");
        }
    };
    let sealed = match seal(&app, me.id, &tokens) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    // A new connection replaces an old one (whose tokens Canva may still hold).
    if rec.tokens.is_some() {
        let _ = disconnect_account(&app, me.id).await;
    }
    if let Err(e) = app.store.save_canva_tokens(me.id, &sealed).await {
        return crate::store_error(e);
    }
    log::info!("canva: account {} connected (scopes: {})", me.id, api::clean(&tokens.scope));
    callback_page(
        StatusCode::OK,
        "Canva is connected",
        "Your Canva account is connected to TuraOffice. You can close this tab and go back to the app.",
    )
}

/// Whether `s` looks like one of Canva's ids (designs, jobs).
fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 200 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// A design as the apps see it.
fn design_json(d: &Value) -> Value {
    let id = d["id"].as_str().unwrap_or_default();
    json!({
        "id": id,
        "title": d["title"].as_str().unwrap_or_default(),
        "page_count": d["page_count"].as_u64(),
        "created_at": d["created_at"].as_i64(),
        "updated_at": d["updated_at"].as_i64(),
        "edit_url": d["urls"]["edit_url"].as_str(),
        "view_url": d["urls"]["view_url"].as_str(),
        "thumbnail": if d["thumbnail"]["url"].is_string() {
            json!({ "width": d["thumbnail"]["width"], "height": d["thumbnail"]["height"], "path": format!("/v1/canva/designs/{id}/thumbnail") })
        } else {
            Value::Null
        },
    })
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    continuation: Option<String>,
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    ownership: Option<String>,
    #[serde(default)]
    sort_by: Option<String>,
}

/// `GET /v1/canva/designs`: the person's designs (a search with `query`), a page at a time.
async fn list<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Query(q): Query<ListQuery>) -> Response {
    let (me, rec) = match gate(&app, &method, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let mut call = Call::get("/designs");
    if let Some(s) = q.query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if s.chars().count() > 255 {
            return *bad("The search is too long.");
        }
        call.query.push(("query".into(), s.into()));
    }
    if let Some(c) = q.continuation.filter(|c| !c.is_empty()) {
        if c.len() > 2048 {
            return *bad("`continuation` is not valid.");
        }
        call.query.push(("continuation".into(), c));
    }
    call.query.push(("limit".into(), q.limit.unwrap_or(25).clamp(1, 100).to_string()));
    match q.ownership.as_deref() {
        None | Some("") => {}
        Some(o @ ("any" | "owned" | "shared")) => call.query.push(("ownership".into(), o.into())),
        Some(_) => return *bad("`ownership` must be any, owned or shared."),
    }
    match q.sort_by.as_deref() {
        None | Some("") => {}
        Some(s @ ("relevance" | "modified_descending" | "modified_ascending" | "title_descending" | "title_ascending")) => {
            call.query.push(("sort_by".into(), s.into()));
        }
        Some(_) => return *bad("`sort_by` is not one Canva knows."),
    }
    let v = match call_canva(&app, &me, &rec, &call).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let items = v["items"].as_array().cloned().unwrap_or_default();
    for d in &items {
        if let (Some(id), Some(url)) = (d["id"].as_str(), d["thumbnail"]["url"].as_str()) {
            app.canva.remember_thumb(me.id, id, url);
        }
    }
    let designs: Vec<Value> = items.iter().map(design_json).collect();
    Json(json!({ "designs": designs, "continuation": v["continuation"] })).into_response()
}

/// `GET /v1/canva/designs/{id}`.
async fn design<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let (me, rec) = match gate(&app, &method, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if !valid_id(&id) {
        return *bad("That isn't a Canva design id.");
    }
    match call_canva(&app, &me, &rec, &Call::get(format!("/designs/{id}"))).await {
        Ok(v) => {
            if let Some(url) = v["design"]["thumbnail"]["url"].as_str() {
                app.canva.remember_thumb(me.id, &id, url);
            }
            Json(json!({ "design": design_json(&v["design"]) })).into_response()
        }
        Err(r) => *r,
    }
}

/// Streams a file from one of Canva's download addresses (from Canva's own answers).
async fn download<S: Store>(app: &App<S>, url: &str, fallback_type: &str) -> Response {
    let Ok(u) = url::Url::parse(url) else {
        return error_json(StatusCode::BAD_GATEWAY, "canva_error", "Canva gave a download address that isn't valid.");
    };
    let loopback = matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if !(u.scheme() == "https" || (app.canva.settings.allow_http_downloads && u.scheme() == "http" && loopback)) {
        return error_json(StatusCode::BAD_GATEWAY, "canva_error", "Canva gave a download address that isn't HTTPS.");
    }
    let http = match app.canva.http() {
        Ok(h) => h,
        Err(r) => return *r,
    };
    let r = match http.get(u).send().await {
        Ok(r) => r,
        Err(_) => return error_json(StatusCode::BAD_GATEWAY, "canva_unreachable", "The file can't be fetched from Canva."),
    };
    if !r.status().is_success() {
        let code = if r.status().as_u16() == 404 || r.status().as_u16() == 403 { "expired" } else { "canva_error" };
        return error_json(StatusCode::BAD_GATEWAY, code, "Canva didn't give the file (the address may have expired). Ask for it again.");
    }
    if r.content_length().is_some_and(|n| n > MAX_DOWNLOAD) {
        return error_json(StatusCode::BAD_GATEWAY, "too_large", "The file from Canva is too large.");
    }
    let content_type =
        r.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).filter(|v| v.len() < 200).unwrap_or(fallback_type).to_string();
    let length = r.content_length();
    let stream = futures_util::stream::unfold((r, 0u64), |(mut r, seen)| async move {
        match r.chunk().await {
            Ok(Some(c)) => {
                let seen = seen + c.len() as u64;
                if seen > MAX_DOWNLOAD {
                    return Some((Err(std::io::Error::other("too large")), (r, u64::MAX)));
                }
                Some((Ok::<Bytes, std::io::Error>(c), (r, seen)))
            }
            Ok(None) => None,
            Err(e) if seen != u64::MAX => Some((Err(std::io::Error::other(e.to_string())), (r, u64::MAX))),
            Err(_) => None,
        }
    });
    let mut resp = Response::new(Body::from_stream(stream));
    let h = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&content_type) {
        h.insert(header::CONTENT_TYPE, v);
    }
    if let Some(n) = length
        && let Ok(v) = HeaderValue::from_str(&n.to_string())
    {
        h.insert(header::CONTENT_LENGTH, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

/// `GET /v1/canva/designs/{id}/thumbnail`: the design's thumbnail image.
async fn thumbnail<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let (me, rec) = match gate(&app, &method, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if !valid_id(&id) {
        return *bad("That isn't a Canva design id.");
    }
    let url = match app.canva.thumb(me.id, &id) {
        Some(u) => u,
        None => match call_canva(&app, &me, &rec, &Call::get(format!("/designs/{id}"))).await {
            Ok(v) => match v["design"]["thumbnail"]["url"].as_str() {
                Some(u) => u.to_string(),
                None => return error_json(StatusCode::NOT_FOUND, "no_thumbnail", "Canva has no thumbnail for this design."),
            },
            Err(r) => return *r,
        },
    };
    download(&app, &url, "image/png").await
}

#[derive(Deserialize)]
struct CreateReq {
    #[serde(default)]
    title: Option<String>,
    width: u32,
    height: u32,
}

/// `POST /v1/canva/designs`: a new empty design of `width` × `height` pixels.
async fn create<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    body: Result<Json<CreateReq>, JsonRejection>,
) -> Response {
    let (me, rec) = match gate(&app, &method, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Ok(Json(req)) = body else {
        return *bad("Send {\"width\": px, \"height\": px, \"title\": \"…\"}.");
    };
    if let Err(m) = check_size(req.width, req.height) {
        return *bad(&m);
    }
    let mut b = json!({ "type": "type_and_asset", "design_type": { "type": "custom", "width": req.width, "height": req.height } });
    if let Some(t) = req.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        b["title"] = json!(t.chars().take(255).collect::<String>());
    }
    match call_canva(&app, &me, &rec, &Call::post("/designs", api::Body::Json(b))).await {
        Ok(v) => {
            log::info!("canva: account {} created a {}x{} design", me.id, req.width, req.height);
            Json(json!({ "design": design_json(&v["design"]) })).into_response()
        }
        Err(r) => *r,
    }
}

/// Whether a custom design of `w` × `h` pixels is within Canva's limits.
pub fn check_size(w: u32, h: u32) -> Result<(), String> {
    if !(MIN_SIDE..=MAX_SIDE).contains(&w) || !(MIN_SIDE..=MAX_SIDE).contains(&h) {
        return Err(format!("Canva designs are {MIN_SIDE} to {MAX_SIDE} pixels on each side."));
    }
    if u64::from(w) * u64::from(h) > MAX_AREA {
        return Err("Canva designs are at most 25,000,000 pixels in area.".into());
    }
    Ok(())
}

#[derive(Deserialize)]
struct ImportQuery {
    #[serde(default)]
    title: Option<String>,
}

/// `POST /v1/canva/imports?title=…`: the body (a .pptx, .docx or .pdf, its type in
/// `Content-Type`) becomes a new Canva design; answers the job to poll.
async fn import<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Query(q): Query<ImportQuery>, body: Body) -> Response {
    let (me, rec) = match gate(&app, &method, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let mime = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(|v| v.split(';').next().unwrap_or("").trim().to_ascii_lowercase());
    let Some((mime, ext)) = mime.and_then(|m| IMPORT_TYPES.iter().find(|(t, _)| *t == m).copied()) else {
        return *bad("Content-Type must be a .pptx, .docx or .pdf type.");
    };
    let max = usize::try_from(app.canva.settings.max_upload).unwrap_or(usize::MAX);
    let bytes = match axum::body::to_bytes(body, max).await {
        Ok(b) if b.is_empty() => return *bad("The file is empty."),
        Ok(b) => b,
        Err(_) => {
            return error_json(
                StatusCode::PAYLOAD_TOO_LARGE,
                "too_large",
                &format!("The file is larger than {} MB, the most this server sends to Canva.", app.canva.settings.max_upload / (1024 * 1024)),
            );
        }
    };
    if !looks_like(ext, &bytes) {
        return *bad("The file's content doesn't match its type.");
    }
    let title: String =
        q.title.as_deref().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("TuraOffice file").chars().take(MAX_IMPORT_TITLE).collect();
    let metadata = json!({ "title_base64": base64::engine::general_purpose::STANDARD.encode(title.as_bytes()), "mime_type": mime });
    let size = bytes.len();
    let call = Call::post("/imports", api::Body::File { bytes, header: "Import-Metadata", metadata });
    match call_canva(&app, &me, &rec, &call).await {
        Ok(v) => {
            log::info!("canva: account {} sent a {ext} of {size} bytes to Canva", me.id);
            Json(json!({ "job": import_job_json(&v["job"]) })).into_response()
        }
        Err(r) => *r,
    }
}

/// Whether `bytes` start like a file of `ext`: a zip for .pptx and .docx, `%PDF` for .pdf.
fn looks_like(ext: &str, bytes: &[u8]) -> bool {
    match ext {
        "pdf" => bytes.starts_with(b"%PDF"),
        _ => bytes.starts_with(b"PK\x03\x04"),
    }
}

fn job_error(j: &Value) -> Value {
    if j["error"].is_object() { json!({ "code": j["error"]["code"], "message": j["error"]["message"] }) } else { Value::Null }
}

fn import_job_json(j: &Value) -> Value {
    let designs: Vec<Value> = j["result"]["designs"].as_array().map(|a| a.iter().map(design_json).collect()).unwrap_or_default();
    json!({ "id": j["id"], "status": j["status"], "designs": designs, "error": job_error(j) })
}

/// `GET /v1/canva/imports/{job}`.
async fn import_status<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(job): Path<String>) -> Response {
    let (me, rec) = match gate(&app, &method, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if !valid_id(&job) {
        return *bad("That isn't a job id.");
    }
    match call_canva(&app, &me, &rec, &Call::get(format!("/imports/{job}"))).await {
        Ok(v) => Json(json!({ "job": import_job_json(&v["job"]) })).into_response(),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
struct ExportReq {
    design_id: String,
    format: String,
    #[serde(default)]
    pages: Option<Vec<u32>>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    quality: Option<u32>,
}

/// The `format` object Canva's export takes for a request.
fn export_format(req: &ExportReq) -> Result<Value, &'static str> {
    let mut f = match req.format.as_str() {
        "pptx" => json!({ "type": "pptx" }),
        "pdf" => json!({ "type": "pdf" }),
        "png" => json!({ "type": "png" }),
        "jpg" => json!({ "type": "jpg", "quality": req.quality.unwrap_or(90).clamp(1, 100) }),
        _ => return Err("`format` must be pptx, pdf, png or jpg."),
    };
    if let Some(p) = &req.pages {
        if p.is_empty() || p.len() > 500 || p.contains(&0) {
            return Err("`pages` are page numbers from 1.");
        }
        f["pages"] = json!(p);
    }
    for (k, v) in [("width", req.width), ("height", req.height)] {
        if let Some(n) = v {
            if !matches!(req.format.as_str(), "png" | "jpg") || !(40..=25_000).contains(&n) {
                return Err("`width` and `height` are for png and jpg, from 40 to 25000 pixels.");
            }
            f[k] = json!(n);
        }
    }
    Ok(f)
}

/// `POST /v1/canva/exports`: starts exporting a design; answers the job to poll.
async fn export<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    body: Result<Json<ExportReq>, JsonRejection>,
) -> Response {
    let (me, rec) = match gate(&app, &method, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Ok(Json(req)) = body else {
        return *bad("Send {\"design_id\": \"…\", \"format\": \"pptx\"}.");
    };
    if !valid_id(&req.design_id) {
        return *bad("That isn't a Canva design id.");
    }
    let format = match export_format(&req) {
        Ok(f) => f,
        Err(m) => return *bad(m),
    };
    let call = Call::post("/exports", api::Body::Json(json!({ "design_id": req.design_id, "format": format })));
    match call_canva(&app, &me, &rec, &call).await {
        Ok(v) => {
            log::info!("canva: account {} exports a design as {}", me.id, req.format);
            Json(json!({ "job": export_job_json(&v["job"]) })).into_response()
        }
        Err(r) => *r,
    }
}

fn export_job_json(j: &Value) -> Value {
    let id = j["id"].as_str().unwrap_or_default();
    let urls = j["urls"].as_array().cloned().unwrap_or_default();
    let files: Vec<String> = (0..urls.len()).map(|n| format!("/v1/canva/exports/{id}/files/{n}")).collect();
    json!({ "id": id, "status": j["status"], "count": urls.len(), "files": files, "urls": urls, "error": job_error(j) })
}

/// `GET /v1/canva/exports/{job}`: the job's state; once done, the files (through this server, or
/// Canva's own addresses, which work for 24 hours).
async fn export_status<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(job): Path<String>) -> Response {
    let (me, rec) = match gate(&app, &method, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if !valid_id(&job) {
        return *bad("That isn't a job id.");
    }
    match call_canva(&app, &me, &rec, &Call::get(format!("/exports/{job}"))).await {
        Ok(v) => Json(json!({ "job": export_job_json(&v["job"]) })).into_response(),
        Err(r) => *r,
    }
}

/// `GET /v1/canva/exports/{job}/files/{n}`: file `n` (from 0) of a finished export, streamed.
async fn export_file<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    Path((job, n)): Path<(String, usize)>,
) -> Response {
    let (me, rec) = match gate(&app, &method, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if !valid_id(&job) {
        return *bad("That isn't a job id.");
    }
    let v = match call_canva(&app, &me, &rec, &Call::get(format!("/exports/{job}"))).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if v["job"]["status"] != "success" {
        return error_json(StatusCode::CONFLICT, "not_ready", "The export hasn't finished.");
    }
    let Some(url) = v["job"]["urls"].get(n).and_then(Value::as_str) else {
        return error_json(StatusCode::NOT_FOUND, "not_found", "The export has no such file.");
    };
    download(&app, url, "application/octet-stream").await
}

pub fn routes<S: Store>() -> Router<Arc<App<S>>> {
    Router::new()
        .route("/v1/canva", get(status::<S>))
        .route("/v1/canva/consent", post(consent::<S>))
        .route("/v1/canva/connect", post(connect::<S>))
        .route("/v1/canva/disconnect", post(disconnect::<S>))
        .route(CALLBACK_PATH, get(callback::<S>))
        .route("/v1/canva/designs", get(list::<S>).post(create::<S>))
        .route("/v1/canva/designs/{id}", get(design::<S>))
        .route("/v1/canva/designs/{id}/thumbnail", get(thumbnail::<S>))
        .route("/v1/canva/imports", post(import::<S>).layer(DefaultBodyLimit::disable()))
        .route("/v1/canva/imports/{job}", get(import_status::<S>))
        .route("/v1/canva/exports", post(export::<S>))
        .route("/v1/canva/exports/{job}", get(export_status::<S>))
        .route("/v1/canva/exports/{job}/files/{n}", get(export_file::<S>))
        .route("/admin/canva", post(admin_action::<S>))
        .route("/admin/canva/credentials", post(admin_credentials::<S>))
        .route("/account/canva/disconnect", post(account_disconnect::<S>))
}

/// The Canva part of the Admin page: the credentials and the switch for superadmins, the state for
/// other administrators. The client secret is never shown, only whether and when it was set.
pub(crate) async fn admin_section<S: Store>(app: &App<S>, v: &Visitor) -> Result<String, Early> {
    let org = app.store.canva_org().await.map_err(|e| Box::new(site::unavailable(e)))?;
    let stored = app.store.canva_credentials().await.map_err(|e| Box::new(site::unavailable(e)))?;
    let env = app.canva.settings.credentials().is_some();
    let opened = if env { None } else { stored.as_ref().and_then(|c| open_stored(app.assist.settings.secret.as_ref(), c)) };
    let mut s = String::from(
        "<h2 id=\"canva\">Canva</h2><p>Whether people may connect their own Canva accounts to TuraPPT and TuraWord (Open in Canva, \
         Insert from Canva). Each person must also agree to the Canva notice in the app, and you can turn Canva off for one account in \
         the list above.</p>",
    );
    if app.assist.settings.secret.is_none() {
        s.push_str(&site::notice(
            "error",
            "Canva can't be used: TURAOFFICE_SECRET_KEY is not set in the server's environment (it seals the client secret and people's Canva connections; docs/canva.md).",
        ));
    } else if !env && opened.is_none() {
        let text = if stored.is_some() {
            "The saved Canva client secret can't be opened (has TURAOFFICE_SECRET_KEY changed?). Enter the credentials again below."
        } else {
            "Canva isn't set up yet: enter the integration's client ID and client secret from canva.dev below (docs/canva.md)."
        };
        s.push_str(&site::notice("error", text));
    }
    let state = if org.enabled { "On for everyone." } else { "Off for everyone." };
    let set_line = |c: &CanvaCredentials| {
        let when = chrono::DateTime::from_timestamp(c.set_at, 0).map(|d| d.format("%-d %b %Y").to_string()).unwrap_or_default();
        match &c.set_by {
            Some(by) => format!("set on {when} by {by}"),
            None => format!("set on {when} from the command line"),
        }
    };
    let secret_state = match &stored {
        Some(c) => set_line(c),
        None => "not set".to_string(),
    };
    if env {
        s.push_str(
            "<p><strong>Credentials: set in the server's environment</strong> (TURAOFFICE_CANVA_CLIENT_ID and TURAOFFICE_CANVA_CLIENT_SECRET). \
             They win over credentials saved here; remove them from the server's settings to use the ones below.</p>",
        );
    }
    if !v.user.is_superadmin() {
        if !env {
            let _ = write!(s, "<p>Credentials: {}.</p>", esc(&secret_state));
        }
        let _ = write!(s, "<p><strong>{state}</strong></p><p class=\"hint\">A superadmin can change this.</p>");
        return Ok(s);
    }
    let client_id = stored.as_ref().map(|c| c.client_id.as_str()).unwrap_or_default();
    let _ = write!(
        s,
        "<form method=\"post\" action=\"/admin/canva/credentials\" class=\"row-form\" autocomplete=\"off\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
         <fieldset><legend>Canva credentials (from canva.dev › Your integrations)</legend>\
         <label>Client ID <input type=\"text\" name=\"client_id\" value=\"{id}\" maxlength=\"200\" spellcheck=\"false\" autocomplete=\"off\"></label>\
         <label>Client secret <input type=\"password\" name=\"client_secret\" value=\"\" maxlength=\"{max}\" autocomplete=\"new-password\" \
         placeholder=\"{placeholder}\"></label>\
         <p class=\"hint\">Client secret: {state_text}. It is stored encrypted and never shown again; leave it empty to keep the saved one. \
         Changing the credentials keeps everyone's Canva connections.</p></fieldset>\
         <button class=\"button primary\" type=\"submit\" name=\"action\" value=\"save\">Save</button></form>",
        csrf = esc(&v.csrf),
        id = esc(client_id),
        max = MAX_SECRET_LEN,
        placeholder = if stored.is_some() { "saved (enter a new one to replace it)" } else { "" },
        state_text = esc(&secret_state),
    );
    if stored.is_some() {
        let _ = write!(
            s,
            "<form method=\"post\" action=\"/admin/canva/credentials\" class=\"inline\"><input type=\"hidden\" name=\"csrf\" value=\"{}\">\
             <button class=\"button\" type=\"submit\" name=\"action\" value=\"remove\">Remove credentials</button></form>",
            esc(&v.csrf)
        );
    }
    let checked = |on: bool| if on { " checked" } else { "" };
    let _ = write!(
        s,
        "<p><strong>{state}</strong></p><form method=\"post\" action=\"/admin/canva\" class=\"row-form\"><input type=\"hidden\" name=\"csrf\" value=\"{}\">\
         <fieldset><legend>Canva for everyone</legend><label class=\"check\"><input type=\"radio\" name=\"enabled\" value=\"yes\"{}> On</label>\
         <label class=\"check\"><input type=\"radio\" name=\"enabled\" value=\"no\"{}> Off</label></fieldset>\
         <button class=\"button primary\" type=\"submit\">Save</button></form>",
        esc(&v.csrf),
        checked(org.enabled),
        checked(!org.enabled)
    );
    Ok(s)
}

/// `POST /admin/canva/credentials`: a superadmin saves (`action=save`) or removes (`action=remove`)
/// the integration's credentials. An empty client secret keeps the saved one. People's Canva
/// connections are kept either way.
async fn admin_credentials<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Form(f): Form<Fields>) -> Response {
    let v = match site::posted(&app, &headers, &f, "/admin").await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if !v.user.is_admin() {
        return site::html(
            StatusCode::FORBIDDEN,
            site::page(
                "Not allowed",
                Some((&v.user, &v.csrf)),
                "<section class=\"wrap narrow\"><h1>Not allowed</h1><p>Only a superadmin can change the Canva credentials.</p></section>",
            ),
        );
    }
    if !v.user.is_superadmin() {
        return site::admin_error(&app, &v, StatusCode::FORBIDDEN, "Only a superadmin can change the Canva credentials.").await;
    }
    match field(&f, "action") {
        "remove" => {
            if let Err(e) = app.store.set_canva_credentials(None, Some(v.user.id)).await {
                return site::unavailable(e);
            }
            log::info!("canva: saved credentials removed by account {}", v.user.id);
            site::redirect("/admin?done=canva_credentials_removed#canva")
        }
        "save" => {
            let client_id = field(&f, "client_id").trim();
            let typed = field(&f, "client_secret").trim();
            let sealed = if typed.is_empty() {
                // Keep the saved secret (sealed for no particular client ID).
                match app.store.canva_credentials().await {
                    Ok(Some(c)) => {
                        if !valid_client_id(client_id) {
                            return site::admin_error(&app, &v, StatusCode::BAD_REQUEST, "That isn't a Canva client ID.").await;
                        }
                        c.sealed_secret
                    }
                    Ok(None) => return site::admin_error(&app, &v, StatusCode::BAD_REQUEST, "Enter the client secret too.").await,
                    Err(e) => return site::unavailable(e),
                }
            } else {
                match seal_credentials(app.assist.settings.secret.as_ref(), client_id, typed) {
                    Ok(s) => s,
                    Err(m) => return site::admin_error(&app, &v, StatusCode::BAD_REQUEST, &m).await,
                }
            };
            if let Err(e) = app.store.set_canva_credentials(Some((client_id, &sealed)), Some(v.user.id)).await {
                return site::unavailable(e);
            }
            log::info!("canva: credentials saved by account {}", v.user.id);
            site::redirect("/admin?done=canva_credentials#canva")
        }
        _ => site::admin_error(&app, &v, StatusCode::BAD_REQUEST, "Choose Save or Remove credentials.").await,
    }
}

/// `POST /admin/canva`: a superadmin sets the organisation-wide switch.
async fn admin_action<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Form(f): Form<Fields>) -> Response {
    let v = match site::posted(&app, &headers, &f, "/admin").await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if !v.user.is_superadmin() {
        return site::admin_error(&app, &v, StatusCode::FORBIDDEN, "Only a superadmin can change Canva for everyone.").await;
    }
    let enabled = match field(&f, "enabled") {
        "yes" => true,
        "no" => false,
        _ => return site::admin_error(&app, &v, StatusCode::BAD_REQUEST, "Choose on or off.").await,
    };
    if let Err(e) = app.store.set_canva_org(CanvaOrg { enabled }, Some(v.user.id)).await {
        return site::unavailable(e);
    }
    log::info!("canva: organisation switch {enabled} set by account {}", v.user.id);
    site::redirect("/admin?done=canva_org#canva")
}

/// The Canva part of the account page: connected or not, with Disconnect.
pub(crate) async fn account_section<S: Store>(app: &App<S>, v: &Visitor) -> Result<String, Early> {
    let rec = app.store.canva_of(v.user.id).await.map_err(|e| Box::new(site::unavailable(e)))?;
    let org = app.store.canva_org().await.map_err(|e| Box::new(site::unavailable(e)))?;
    let creds = credentials(app).await.map_err(|e| Box::new(site::unavailable(e)))?;
    if off_for(app, org, creds.as_ref(), &v.user, &rec).is_some() && rec.tokens.is_none() {
        return Ok(String::new());
    }
    let mut s = String::from("<h2 id=\"canva\">Canva</h2>");
    match &rec.tokens {
        Some(t) => {
            let when = chrono::DateTime::from_timestamp(t.connected_at, 0).map(|d| d.format("%-d %b %Y").to_string()).unwrap_or_default();
            let _ = write!(
                s,
                "<p>Your Canva account is connected (since {}). TuraPPT and TuraWord use it when you open, insert or create Canva designs.</p>\
                 <form method=\"post\" action=\"/account/canva/disconnect\" class=\"inline\"><input type=\"hidden\" name=\"csrf\" value=\"{}\">\
                 <button class=\"button\" type=\"submit\">Disconnect Canva</button></form>",
                esc(&when),
                esc(&v.csrf)
            );
        }
        None => s.push_str("<p>No Canva account is connected. Use Connect to Canva in TuraPPT or TuraWord.</p>"),
    }
    Ok(s)
}

/// `POST /account/canva/disconnect`: the person disconnects Canva on the website.
async fn account_disconnect<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Form(f): Form<Fields>) -> Response {
    let v = match site::posted(&app, &headers, &f, "/account").await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match disconnect_account(&app, v.user.id).await {
        Ok(_) => site::redirect("/account?done=canva_disconnected#canva"),
        Err(r) => *r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_need_both_credentials_and_hide_the_secret() {
        let none = Settings::from_lookup(&|_| None).unwrap();
        assert!(none.credentials().is_none());
        let only_id = |k: &str| (k == "TURAOFFICE_CANVA_CLIENT_ID").then(|| "OC-abc".to_string());
        assert!(Settings::from_lookup(&only_id).is_err());
        let both = |k: &str| match k {
            "TURAOFFICE_CANVA_CLIENT_ID" => Some("OC-abc".to_string()),
            "TURAOFFICE_CANVA_CLIENT_SECRET" => Some("cnvca-very-secret".to_string()),
            "TURAOFFICE_CANVA_MAX_UPLOAD_MB" => Some("20".to_string()),
            _ => None,
        };
        let s = Settings::from_lookup(&both).unwrap();
        assert_eq!(s.credentials(), Some(("OC-abc", "cnvca-very-secret")));
        assert_eq!(s.max_upload, 20 * 1024 * 1024);
        assert!(!format!("{s:?}").contains("very-secret"));
        let bad_mb = |k: &str| (k == "TURAOFFICE_CANVA_MAX_UPLOAD_MB").then(|| "0".to_string());
        assert!(Settings::from_lookup(&bad_mb).is_err());
    }

    #[test]
    fn saved_credentials_are_sealed_checked_and_hidden() {
        use crate::assist::secret::SecretKey;
        let key = SecretKey::from_setting("a server secret that is long enough for the test").unwrap();
        let other = SecretKey::from_setting("another server secret, also long enough to use").unwrap();
        assert!(seal_credentials(None, "OC-EXAMPLE", "cnvca-EXAMPLE").unwrap_err().contains("TURAOFFICE_SECRET_KEY"));
        assert!(seal_credentials(Some(&key), "OC EXAMPLE", "cnvca-EXAMPLE").is_err());
        assert!(seal_credentials(Some(&key), "", "cnvca-EXAMPLE").is_err());
        assert!(seal_credentials(Some(&key), "OC-EXAMPLE", "").is_err());
        assert!(seal_credentials(Some(&key), "OC-EXAMPLE", "has space").is_err());
        assert!(seal_credentials(Some(&key), "OC-EXAMPLE", &"x".repeat(MAX_SECRET_LEN + 1)).is_err());
        let sealed = seal_credentials(Some(&key), "OC-EXAMPLE", "cnvca-EXAMPLE-secret").unwrap();
        assert!(!String::from_utf8_lossy(&sealed).contains("cnvca-EXAMPLE-secret"));
        let stored = CanvaCredentials { client_id: "OC-EXAMPLE".into(), sealed_secret: sealed, set_at: 1_800_000_000, set_by: Some("Root".into()) };
        let c = open_stored(Some(&key), &stored).unwrap();
        assert_eq!((c.client_id.as_str(), c.client_secret.as_str(), c.source), ("OC-EXAMPLE", "cnvca-EXAMPLE-secret", Source::Stored));
        assert!(!format!("{c:?}").contains("cnvca-EXAMPLE-secret"));
        assert!(!format!("{stored:?}").contains(&format!("{:?}", stored.sealed_secret)));
        // Another server secret, or none: not usable.
        assert!(open_stored(Some(&other), &stored).is_none());
        assert!(open_stored(None, &stored).is_none());
    }

    #[test]
    fn design_sizes_follow_canvas_limits() {
        assert!(check_size(1920, 1080).is_ok());
        assert!(check_size(40, 8000).is_ok());
        assert!(check_size(39, 100).is_err());
        assert!(check_size(8001, 100).is_err());
        assert!(check_size(8000, 8000).is_err(), "64 M px is over the area limit");
    }

    #[test]
    fn export_formats() {
        let req = |format: &str, pages: Option<Vec<u32>>, width: Option<u32>| ExportReq {
            design_id: "D1".into(),
            format: format.into(),
            pages,
            width,
            height: None,
            quality: None,
        };
        assert_eq!(export_format(&req("pptx", None, None)).unwrap(), json!({"type": "pptx"}));
        assert_eq!(export_format(&req("jpg", Some(vec![2]), Some(800))).unwrap(), json!({"type": "jpg", "quality": 90, "pages": [2], "width": 800}));
        assert!(export_format(&req("gif", None, None)).is_err());
        assert!(export_format(&req("pptx", Some(vec![0]), None)).is_err());
        assert!(export_format(&req("pdf", None, Some(800))).is_err());
    }

    #[test]
    fn file_types_are_checked_by_content() {
        assert!(looks_like("pdf", b"%PDF-1.7"));
        assert!(!looks_like("pdf", b"PK\x03\x04"));
        assert!(looks_like("pptx", b"PK\x03\x04rest"));
        assert!(!looks_like("docx", b"<html>"));
    }

    #[test]
    fn ids_are_plain() {
        assert!(valid_id("DAFxyz-12_3"));
        assert!(!valid_id(""));
        assert!(!valid_id("../x"));
        assert!(!valid_id("a?b"));
    }
}
