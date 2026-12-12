//! TuraWord's account server: register, sign in, sign out, read and change the account, over a
//! small HTTP JSON API (`docs/account-server.md`). Users and sessions live in PostgreSQL
//! ([`pg::PgStore`]); passwords are hashed with argon2id; a session is a random bearer token of
//! which only the SHA-256 is stored.
//!
//! It speaks plain HTTP and is meant to listen on loopback behind a reverse proxy that does TLS.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod cli;
pub mod config;
pub mod crypto;
pub mod limiter;
pub mod pg;
pub mod store;
pub mod validate;

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

pub use config::{Config, Signup};
use crypto::TokenHash;
use limiter::Limiter;
pub use store::{Account, Invite, MemoryStore, NewInvite, Store, StoreError, User};

/// The largest request body accepted, in bytes.
pub const MAX_BODY: usize = 16 * 1024;
/// How long a session lasts without being used; each use moves its end this far again.
pub const SESSION_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The one answer to a sign-in that failed, whichever part was wrong.
pub const WRONG_LOGIN: &str = "The email or password is wrong.";
/// The one answer to an invite code that can't be used, whatever is wrong with it (unknown,
/// mistyped, revoked, expired, used up), so guessing learns nothing.
pub const BAD_INVITE: &str = "The invite code isn't valid. Check it, or ask for a new one.";
/// The `code` field of the [`BAD_INVITE`] answer, for clients to put the message by the code field.
pub const BAD_INVITE_CODE: &str = "invalid_invite";
/// The most uses one invite may allow.
pub const MAX_INVITE_USES: i32 = 1000;
/// The longest an invite may last, in days.
pub const MAX_INVITE_DAYS: u32 = 365;
/// The longest invite label kept, in characters.
pub const MAX_LABEL_CHARS: usize = 100;

/// Failure limits: (failures, window).
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Failed sign-ins per email.
    pub per_email: (u32, Duration),
    /// Failed sign-ins per client address.
    pub per_address: (u32, Duration),
    /// Accounts created per client address.
    pub registrations: (u32, Duration),
}

impl Default for Limits {
    fn default() -> Self {
        let quarter = Duration::from_secs(15 * 60);
        Limits { per_email: (5, quarter), per_address: (30, quarter), registrations: (20, Duration::from_secs(60 * 60)) }
    }
}

/// The server's state: the store, who may sign up and the failure counters.
pub struct App<S: Store> {
    pub store: S,
    pub signup: Signup,
    by_email: Limiter,
    by_address: Limiter,
    registrations: Limiter,
}

impl<S: Store> App<S> {
    /// A server whose sign-up needs an invite code (see [`App::with_signup`]).
    pub fn new(store: S, limits: Limits) -> App<S> {
        App {
            store,
            signup: Signup::Invite,
            by_email: Limiter::new(limits.per_email.0, limits.per_email.1),
            by_address: Limiter::new(limits.per_address.0, limits.per_address.1),
            registrations: Limiter::new(limits.registrations.0, limits.registrations.1),
        }
    }

    /// Who may create an account.
    pub fn with_signup(mut self, signup: Signup) -> App<S> {
        self.signup = signup;
        self
    }
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn store_error(e: StoreError) -> Response {
    match e {
        StoreError::Taken => error(StatusCode::CONFLICT, "An account with this email already exists."),
        StoreError::BadInvite => bad_invite(),
        StoreError::LastAdmin => error(StatusCode::CONFLICT, "The server needs at least one administrator who can sign in."),
        StoreError::Unavailable(why) => {
            log::error!("database: {why}");
            error(StatusCode::SERVICE_UNAVAILABLE, "The account service is unavailable. Try again later.")
        }
    }
}

fn bad_invite() -> Response {
    (StatusCode::FORBIDDEN, Json(json!({ "error": BAD_INVITE, "code": BAD_INVITE_CODE }))).into_response()
}

fn internal(why: impl std::fmt::Display) -> Response {
    log::error!("{why}");
    error(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the account server.")
}

fn bad_json(r: JsonRejection) -> Response {
    if r.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return error(StatusCode::PAYLOAD_TOO_LARGE, "The request is too large.");
    }
    error(StatusCode::BAD_REQUEST, "The request is not valid JSON of the expected shape.")
}

fn user_json(u: &User) -> serde_json::Value {
    json!({ "id": u.id, "email": u.email, "display_name": u.display_name, "initials": validate::initials(&u.display_name), "is_admin": u.is_admin })
}

fn account_json(a: &Account) -> serde_json::Value {
    json!({
        "id": a.user.id,
        "email": a.user.email,
        "display_name": a.user.display_name,
        "is_admin": a.user.is_admin,
        "disabled": a.disabled,
        "created_at": a.created_at,
    })
}

/// An invite as the admin API shows it: never the code, which the server doesn't have.
pub fn invite_json(i: &Invite) -> serde_json::Value {
    json!({
        "id": i.id,
        "label": i.label,
        "created_by": i.created_by,
        "created_at": i.created_at,
        "expires_at": i.expires_at,
        "max_uses": i.max_uses,
        "uses": i.uses,
        "status": i.status(),
    })
}

/// An answer that ends a handler early (boxed: a `Response` is large).
type Early = Box<Response>;

async fn hash(password: String) -> Result<String, Early> {
    match tokio::task::spawn_blocking(move || crypto::hash_password(&password)).await {
        Ok(Ok(h)) => Ok(h),
        Ok(Err(e)) => Err(Box::new(internal(format!("hashing failed: {e}")))),
        Err(e) => Err(Box::new(internal(format!("hashing task failed: {e}")))),
    }
}

async fn verify(password: String, hash: String) -> Result<bool, Early> {
    tokio::task::spawn_blocking(move || crypto::verify_password(&password, &hash))
        .await
        .map_err(|e| Box::new(internal(format!("verify task failed: {e}"))))
}

/// The session's user and token hash from `Authorization: Bearer …`.
async fn authed<S: Store>(app: &App<S>, headers: &HeaderMap) -> Result<(User, TokenHash), Early> {
    let unauthorized = || Box::new(error(StatusCode::UNAUTHORIZED, "You are not signed in, or the session has ended."));
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
        .map(str::trim)
        .ok_or_else(unauthorized)?;
    let th = crypto::token_hash(token).ok_or_else(unauthorized)?;
    match app.store.session_user(th, SESSION_TTL).await {
        Ok(Some(u)) => Ok((u, th)),
        Ok(None) => Err(unauthorized()),
        Err(e) => Err(Box::new(store_error(e))),
    }
}

/// The session's user when they are an administrator; 403 otherwise.
async fn admin<S: Store>(app: &App<S>, headers: &HeaderMap) -> Result<User, Early> {
    let (u, _) = authed(app, headers).await?;
    if u.is_admin { Ok(u) } else { Err(Box::new(error(StatusCode::FORBIDDEN, "This needs an administrator of the account server."))) }
}

#[derive(Deserialize)]
struct RegisterReq {
    email: String,
    password: String,
    display_name: String,
    #[serde(default)]
    invite_code: Option<String>,
}

async fn register<S: Store>(
    State(app): State<Arc<App<S>>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    body: Result<Json<RegisterReq>, JsonRejection>,
) -> Response {
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    let now = Instant::now();
    let address = format!("r:{}", peer.ip());
    // Wrong invite codes count with failed sign-ins, so codes can't be guessed quickly.
    let guesses = format!("i:{}", peer.ip());
    if app.signup == Signup::Closed {
        return error(StatusCode::FORBIDDEN, "This account server isn't accepting new accounts.");
    }
    if app.registrations.blocked(&address, now) || app.by_address.blocked(&guesses, now) {
        return error(StatusCode::TOO_MANY_REQUESTS, "Too many attempts. Wait a while and try again.");
    }
    let email = match validate::email(&req.email) {
        Ok(e) => e,
        Err(m) => return error(StatusCode::BAD_REQUEST, m),
    };
    let name = match validate::display_name(&req.display_name) {
        Ok(n) => n,
        Err(m) => return error(StatusCode::BAD_REQUEST, m),
    };
    if let Err(m) = validate::password(&req.password) {
        return error(StatusCode::BAD_REQUEST, m);
    }
    let invite = match app.signup {
        Signup::Invite => {
            // A quick look first, so a wrong code costs no slow password hash.
            let usable = match req.invite_code.as_deref().and_then(crypto::typed_invite_hash) {
                Some(code) => match app.store.invite_usable(code).await {
                    Ok(ok) => ok.then_some(code),
                    Err(e) => return store_error(e),
                },
                None => None,
            };
            let Some(code) = usable else {
                app.by_address.failed(&guesses, now);
                return bad_invite();
            };
            Some(code)
        }
        _ => None,
    };
    app.registrations.failed(&address, now);
    let h = match hash(req.password).await {
        Ok(h) => h,
        Err(r) => return *r,
    };
    match app.store.create_user(&email, &name, &h, invite, false).await {
        Ok(u) => {
            log::info!("account {} created", u.id);
            (StatusCode::CREATED, Json(json!({ "user": user_json(&u) }))).into_response()
        }
        Err(StoreError::BadInvite) => {
            // Used up by someone else a moment ago.
            app.by_address.failed(&guesses, now);
            bad_invite()
        }
        Err(e) => store_error(e),
    }
}

#[derive(Deserialize)]
struct LoginReq {
    email: String,
    password: String,
}

async fn login<S: Store>(
    State(app): State<Arc<App<S>>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    body: Result<Json<LoginReq>, JsonRejection>,
) -> Response {
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    let now = Instant::now();
    let email = req.email.trim().to_lowercase();
    let (by_email, by_address) = (format!("e:{email}"), format!("i:{}", peer.ip()));
    if app.by_email.blocked(&by_email, now) || app.by_address.blocked(&by_address, now) {
        return error(StatusCode::TOO_MANY_REQUESTS, "Too many failed sign-ins. Wait a while and try again.");
    }
    let found = match validate::email(&email) {
        Ok(e) => match app.store.find_login(&e).await {
            Ok(f) => f,
            Err(e) => return store_error(e),
        },
        Err(_) => None,
    };
    // An unknown email is checked against a decoy hash, so it takes as long as a wrong password.
    let stored = found.as_ref().map_or_else(|| crypto::decoy_hash().to_string(), |l| l.password_hash.clone());
    let ok = match verify(req.password, stored).await {
        Ok(ok) => ok && found.is_some(),
        Err(r) => return *r,
    };
    let Some(login) = found.filter(|_| ok) else {
        app.by_email.failed(&by_email, now);
        app.by_address.failed(&by_address, now);
        return error(StatusCode::UNAUTHORIZED, WRONG_LOGIN);
    };
    app.by_email.clear(&by_email);
    // Said only to someone who knows the password.
    if login.disabled {
        return error(StatusCode::FORBIDDEN, "This account is disabled. Ask the account server's administrator.");
    }
    let user = login.user;
    let (token, th) = match crypto::new_token() {
        Ok(t) => t,
        Err(e) => return internal(e),
    };
    if let Err(e) = app.store.create_session(th, user.id, SESSION_TTL).await {
        return store_error(e);
    }
    Json(json!({ "token": token, "user": user_json(&user), "expires_in": SESSION_TTL.as_secs() })).into_response()
}

async fn logout<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap) -> Response {
    let (_, th) = match authed(&app, &headers).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    match app.store.delete_session(th).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => store_error(e),
    }
}

async fn me<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap) -> Response {
    match authed(&app, &headers).await {
        Ok((u, _)) => Json(user_json(&u)).into_response(),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
struct UpdateReq {
    display_name: String,
}

async fn update_me<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, body: Result<Json<UpdateReq>, JsonRejection>) -> Response {
    let (u, _) = match authed(&app, &headers).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    let name = match validate::display_name(&req.display_name) {
        Ok(n) => n,
        Err(m) => return error(StatusCode::BAD_REQUEST, m),
    };
    match app.store.set_display_name(u.id, &name).await {
        Ok(Some(u)) => Json(user_json(&u)).into_response(),
        Ok(None) => error(StatusCode::UNAUTHORIZED, "You are not signed in, or the session has ended."),
        Err(e) => store_error(e),
    }
}

#[derive(Deserialize)]
struct PasswordReq {
    old: String,
    new: String,
}

async fn change_password<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, body: Result<Json<PasswordReq>, JsonRejection>) -> Response {
    let (u, th) = match authed(&app, &headers).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    let now = Instant::now();
    let key = format!("u:{}", u.id);
    if app.by_email.blocked(&key, now) {
        return error(StatusCode::TOO_MANY_REQUESTS, "Too many failed attempts. Wait a while and try again.");
    }
    if let Err(m) = validate::password(&req.new) {
        return error(StatusCode::BAD_REQUEST, m);
    }
    let stored = match app.store.password_hash(u.id).await {
        Ok(Some(h)) => h,
        Ok(None) => return error(StatusCode::UNAUTHORIZED, "You are not signed in, or the session has ended."),
        Err(e) => return store_error(e),
    };
    match verify(req.old, stored).await {
        Ok(true) => app.by_email.clear(&key),
        Ok(false) => {
            app.by_email.failed(&key, now);
            return error(StatusCode::FORBIDDEN, "The current password is wrong.");
        }
        Err(r) => return *r,
    }
    let h = match hash(req.new).await {
        Ok(h) => h,
        Err(r) => return *r,
    };
    match app.store.set_password(u.id, &h, Some(th)).await {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => store_error(e),
    }
}

async fn signup_mode<S: Store>(State(app): State<Arc<App<S>>>) -> Response {
    Json(json!({ "mode": app.signup.name() })).into_response()
}

#[derive(Deserialize)]
struct InviteReq {
    #[serde(default)]
    uses: Option<i32>,
    #[serde(default)]
    expires_days: Option<u32>,
    #[serde(default)]
    label: Option<String>,
}

/// Checks an invite's settings: (uses, lifetime, label).
pub fn invite_settings(uses: Option<i32>, expires_days: Option<u32>, label: Option<&str>) -> Result<(i32, Option<Duration>, String), &'static str> {
    let uses = uses.unwrap_or(1);
    if !(1..=MAX_INVITE_USES).contains(&uses) {
        return Err("An invite allows 1 to 1000 uses.");
    }
    let expires = match expires_days {
        None | Some(0) => None,
        Some(d) if d <= MAX_INVITE_DAYS => Some(Duration::from_secs(u64::from(d) * 24 * 60 * 60)),
        Some(_) => return Err("An invite lasts at most 365 days."),
    };
    let label = label.unwrap_or("").trim().to_string();
    if label.chars().count() > MAX_LABEL_CHARS || label.chars().any(char::is_control) {
        return Err("The label is too long or has control characters.");
    }
    Ok((uses, expires, label))
}

async fn create_invite<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, body: Result<Json<InviteReq>, JsonRejection>) -> Response {
    let me = match admin(&app, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    let (max_uses, expires_in, label) = match invite_settings(req.uses, req.expires_days, req.label.as_deref()) {
        Ok(s) => s,
        Err(m) => return error(StatusCode::BAD_REQUEST, m),
    };
    let (code, code_hash) = match crypto::new_invite_code() {
        Ok(c) => c,
        Err(e) => return internal(e),
    };
    match app.store.create_invite(NewInvite { code_hash, label, created_by: Some(me.id), expires_in, max_uses }).await {
        Ok(i) => {
            log::info!("invite {} created by account {}", i.id, me.id);
            (StatusCode::CREATED, Json(json!({ "invite": invite_json(&i), "code": code }))).into_response()
        }
        Err(e) => store_error(e),
    }
}

async fn list_invites<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    match app.store.list_invites().await {
        Ok(list) => Json(json!({ "invites": list.iter().map(invite_json).collect::<Vec<_>>() })).into_response(),
        Err(e) => store_error(e),
    }
}

async fn revoke_invite<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let me = match admin(&app, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    match app.store.revoke_invite(id).await {
        Ok(Some(i)) => {
            log::info!("invite {} revoked by account {}", i.id, me.id);
            Json(json!({ "invite": invite_json(&i) })).into_response()
        }
        Ok(None) => error(StatusCode::NOT_FOUND, "There is no such invite."),
        Err(e) => store_error(e),
    }
}

async fn list_users<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    match app.store.list_accounts().await {
        Ok(list) => Json(json!({ "users": list.iter().map(account_json).collect::<Vec<_>>() })).into_response(),
        Err(e) => store_error(e),
    }
}

async fn set_disabled<S: Store>(app: Arc<App<S>>, headers: HeaderMap, id: i64, disabled: bool) -> Response {
    let me = match admin(&app, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    if disabled && id == me.id {
        return error(StatusCode::CONFLICT, "You can't disable your own account.");
    }
    match app.store.set_disabled(id, disabled).await {
        Ok(Some(a)) => {
            log::info!("account {} {} by account {}", a.user.id, if disabled { "disabled" } else { "enabled" }, me.id);
            Json(json!({ "user": account_json(&a) })).into_response()
        }
        Ok(None) => error(StatusCode::NOT_FOUND, "There is no such account."),
        Err(e) => store_error(e),
    }
}

async fn disable_user<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    set_disabled(app, headers, id, true).await
}

async fn enable_user<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    set_disabled(app, headers, id, false).await
}

async fn healthz<S: Store>(State(app): State<Arc<App<S>>>) -> Response {
    match app.store.ping().await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(StoreError::Unavailable(why)) => {
            log::warn!("health check: database unavailable: {why}");
            (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "ok": false }))).into_response()
        }
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "ok": false }))).into_response(),
    }
}

async fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "There is nothing here.")
}

/// The API's routes.
pub fn router<S: Store>(app: Arc<App<S>>) -> Router {
    Router::new()
        .route("/healthz", get(healthz::<S>))
        .route("/v1/register", post(register::<S>))
        .route("/v1/login", post(login::<S>))
        .route("/v1/logout", post(logout::<S>))
        .route("/v1/me", get(me::<S>).patch(update_me::<S>))
        .route("/v1/password", post(change_password::<S>))
        .route("/v1/signup", get(signup_mode::<S>))
        .route("/v1/admin/invites", get(list_invites::<S>).post(create_invite::<S>))
        .route("/v1/admin/invites/{id}/revoke", post(revoke_invite::<S>))
        .route("/v1/admin/users", get(list_users::<S>))
        .route("/v1/admin/users/{id}/disable", post(disable_user::<S>))
        .route("/v1/admin/users/{id}/enable", post(enable_user::<S>))
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(app)
}

/// Serves the API on `listener` until `shutdown` finishes, dropping expired sessions every hour.
pub async fn serve<S: Store>(
    listener: tokio::net::TcpListener,
    app: Arc<App<S>>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let purger = app.clone();
    let purge = tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_secs(60 * 60));
        loop {
            every.tick().await;
            match purger.store.purge_expired().await {
                Ok(0) => {}
                Ok(n) => log::info!("dropped {n} expired sessions"),
                Err(e) => log::warn!("couldn't drop expired sessions: {e:?}"),
            }
        }
    });
    let r = axum::serve(listener, router(app).into_make_service_with_connect_info::<SocketAddr>()).with_graceful_shutdown(shutdown).await;
    purge.abort();
    r
}

/// A server running on a thread of its own (tests).
pub struct Running {
    pub addr: SocketAddr,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Running {
    /// The base URL, `http://127.0.0.1:PORT`.
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Starts a server on 127.0.0.1 at a free port, on a thread with its own runtime; `make` builds the
/// store inside that runtime; `signup` says who may create an account. Stops when the [`Running`]
/// is dropped.
pub fn start_in_background<S, F, Fut>(make: F, limits: Limits, signup: Signup) -> Result<Running, String>
where
    S: Store,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = Result<S, String>>,
{
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<SocketAddr, String>>();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let thread = std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() {
            Ok(rt) => rt,
            Err(e) => {
                let _ = ready_tx.send(Err(e.to_string()));
                return;
            }
        };
        rt.block_on(async move {
            let store = match make().await {
                Ok(s) => s,
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            let listener = match tokio::net::TcpListener::bind("127.0.0.1:0").await {
                Ok(l) => l,
                Err(e) => {
                    let _ = ready_tx.send(Err(e.to_string()));
                    return;
                }
            };
            let addr = listener.local_addr().map_err(|e| e.to_string());
            let _ = ready_tx.send(addr);
            let _ = serve(listener, Arc::new(App::new(store, limits).with_signup(signup)), async {
                let _ = stop_rx.await;
            })
            .await;
        });
    });
    let addr = ready_rx.recv().map_err(|e| e.to_string())??;
    Ok(Running { addr, stop: Some(stop_tx), thread: Some(thread) })
}
