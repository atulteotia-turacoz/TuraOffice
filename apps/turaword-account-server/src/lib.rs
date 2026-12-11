//! TuraWord's account server: register, sign in, sign out, read and change the account, over a
//! small HTTP JSON API (`docs/account-server.md`). Users and sessions live in PostgreSQL
//! ([`pg::PgStore`]); passwords are hashed with argon2id; a session is a random bearer token of
//! which only the SHA-256 is stored.
//!
//! It speaks plain HTTP and is meant to listen on loopback behind a reverse proxy that does TLS.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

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
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

pub use config::Config;
use crypto::TokenHash;
use limiter::Limiter;
pub use store::{MemoryStore, Store, StoreError, User};

/// The largest request body accepted, in bytes.
pub const MAX_BODY: usize = 16 * 1024;
/// How long a session lasts without being used; each use moves its end this far again.
pub const SESSION_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The one answer to a sign-in that failed, whichever part was wrong.
pub const WRONG_LOGIN: &str = "The email or password is wrong.";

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

/// The server's state: the store and the failure counters.
pub struct App<S: Store> {
    pub store: S,
    by_email: Limiter,
    by_address: Limiter,
    registrations: Limiter,
}

impl<S: Store> App<S> {
    pub fn new(store: S, limits: Limits) -> App<S> {
        App {
            store,
            by_email: Limiter::new(limits.per_email.0, limits.per_email.1),
            by_address: Limiter::new(limits.per_address.0, limits.per_address.1),
            registrations: Limiter::new(limits.registrations.0, limits.registrations.1),
        }
    }
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn store_error(e: StoreError) -> Response {
    match e {
        StoreError::Taken => error(StatusCode::CONFLICT, "An account with this email already exists."),
        StoreError::Unavailable(why) => {
            log::error!("database: {why}");
            error(StatusCode::SERVICE_UNAVAILABLE, "The account service is unavailable. Try again later.")
        }
    }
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
    json!({ "id": u.id, "email": u.email, "display_name": u.display_name, "initials": validate::initials(&u.display_name) })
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

#[derive(Deserialize)]
struct RegisterReq {
    email: String,
    password: String,
    display_name: String,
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
    if app.registrations.blocked(&address, now) {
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
    app.registrations.failed(&address, now);
    let h = match hash(req.password).await {
        Ok(h) => h,
        Err(r) => return *r,
    };
    match app.store.create_user(&email, &name, &h).await {
        Ok(u) => {
            log::info!("account {} created", u.id);
            (StatusCode::CREATED, Json(json!({ "user": user_json(&u) }))).into_response()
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
    let stored = found.as_ref().map_or_else(|| crypto::decoy_hash().to_string(), |(_, h)| h.clone());
    let ok = match verify(req.password, stored).await {
        Ok(ok) => ok && found.is_some(),
        Err(r) => return *r,
    };
    let Some((user, _)) = found.filter(|_| ok) else {
        app.by_email.failed(&by_email, now);
        app.by_address.failed(&by_address, now);
        return error(StatusCode::UNAUTHORIZED, WRONG_LOGIN);
    };
    app.by_email.clear(&by_email);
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
    match app.store.set_password(u.id, &h, th).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => store_error(e),
    }
}

async fn healthz<S: Store>(State(app): State<Arc<App<S>>>) -> Response {
    match app.store.ping().await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(StoreError::Unavailable(why)) => {
            log::warn!("health check: database unavailable: {why}");
            (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "ok": false }))).into_response()
        }
        Err(StoreError::Taken) => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "ok": false }))).into_response(),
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
/// store inside that runtime. Stops when the [`Running`] is dropped.
pub fn start_in_background<S, F, Fut>(make: F, limits: Limits) -> Result<Running, String>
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
            let _ = serve(listener, Arc::new(App::new(store, limits)), async {
                let _ = stop_rx.await;
            })
            .await;
        });
    });
    let addr = ready_rx.recv().map_err(|e| e.to_string())??;
    Ok(Running { addr, stop: Some(stop_tx), thread: Some(thread) })
}
