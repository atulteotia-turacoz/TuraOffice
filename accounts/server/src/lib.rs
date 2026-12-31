//! The TuraOffice server, one sign-in for TuraWord, TuraPPT and TuraExcel: register, sign in, sign
//! out, read and change the account over a small HTTP JSON API, roles (user, administrator,
//! superadmin) and the apps each account may use, and the website with the landing page, Sign in,
//! Sign up, the administration pages, the installers and the browser versions ([`site`], [`web`];
//! `docs/account-server.md`). Users and sessions
//! live in PostgreSQL ([`pg::PgStore`]); passwords are hashed with argon2id; a session is a random
//! token of which only the SHA-256 is stored. Shared documents ([`documents`], [`site_docs`];
//! `docs/shared-documents.md`) keep their metadata in PostgreSQL and their versions' bytes in
//! files ([`blobs`]).
//!
//! It speaks plain HTTP and is meant to listen on loopback behind a reverse proxy that does TLS.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod assist;
pub mod blobs;
pub mod canva;
pub mod cli;
pub mod config;
pub mod connector;
pub mod crypto;
pub mod documents;
pub mod grammar;
pub mod limiter;
pub mod pg;
pub mod site;
pub mod site_docs;
pub mod site_templates;
pub mod store;
pub mod templates;
pub mod validate;
pub mod web;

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

pub use blobs::Blobs;
pub use config::{Config, Signup};
use crypto::TokenHash;
use limiter::Limiter;
pub use store::{
    APPS, ASSIST_PROVIDERS, Access, Account, AssistKey, AssistOrg, AssistRecord, CanvaCredentials, CanvaOrg, CanvaRecord, CanvaTokens, Consent,
    DOC_APPS, DocLink, DocRole, Document, Grant, Invite, LinkScope, MemoryStore, NewGrant, NewInvite, NewTokens, NewUser, OAuthClient, OAuthCode,
    OrgSettings, Refreshed, Role, Store, StoreError, StoredFile, Template, TemplateFields, TemplateSettings, TemplateVisibility, User, all_apps,
    normalize_apps,
};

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
/// The answer to a change that would leave no superadmin who can sign in.
pub const LAST_SUPERADMIN: &str = "The server needs at least one superadmin who can sign in.";
/// The `code` of the answer to signing in to an app the account may not use.
pub const NO_APP_ACCESS_CODE: &str = "no_app_access";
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
    /// The apps an account made without an invite may use.
    pub default_apps: Vec<String>,
    /// The folder whose installers the landing page offers to signed-in users.
    pub downloads: Option<std::path::PathBuf>,
    /// The folder of browser versions (`<app id>/index.html`) served at `/app/<app id>/`.
    pub web: Option<std::path::PathBuf>,
    /// Where shared documents' versions are kept (memory unless [`App::with_blobs`] says otherwise).
    pub blobs: Blobs,
    /// The largest document accepted, in bytes.
    pub max_document: u64,
    /// How long an edit lock lasts without being renewed.
    pub lock_ttl: Duration,
    /// Where the organisation's templates are kept (memory unless [`App::with_templates`] says
    /// otherwise).
    pub templates: Blobs,
    /// The largest template accepted, in bytes.
    pub max_template: u64,
    /// Emails without an account tried when sharing, per account.
    pub(crate) share_misses: Limiter,
    /// The organisation's LanguageTool server for grammar checks, when one is set up.
    pub languagetool: Option<Arc<grammar::LanguageTool>>,
    /// Grammar checks per account.
    pub(crate) grammar_checks: Limiter,
    /// The AI writing assistant: its settings and per-account limit.
    pub assist: assist::Assist,
    /// The Claude connector: its settings and limits.
    pub connector: connector::Connector,
    /// Canva: its settings, the sign-ins under way and the per-account limit.
    pub canva: canva::Canva,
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
            default_apps: all_apps(),
            downloads: None,
            web: None,
            blobs: Blobs::memory(),
            max_document: documents::DEFAULT_MAX_DOCUMENT_MB * 1024 * 1024,
            lock_ttl: documents::LOCK_TTL,
            templates: Blobs::memory(),
            max_template: templates::DEFAULT_MAX_TEMPLATE_MB * 1024 * 1024,
            share_misses: Limiter::new(20, Duration::from_secs(15 * 60)),
            languagetool: None,
            grammar_checks: Limiter::new(grammar::CHECKS_PER_WINDOW, grammar::CHECK_WINDOW),
            assist: assist::Assist::new(assist::Settings::default()),
            connector: connector::Connector::new(connector::Settings::default()),
            canva: canva::Canva::new(canva::Settings::default()),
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

    /// The apps an account made without an invite may use.
    pub fn with_default_apps(mut self, apps: Vec<String>) -> App<S> {
        self.default_apps = apps;
        self
    }

    /// The folder of installers offered on the landing page.
    pub fn with_downloads(mut self, dir: Option<std::path::PathBuf>) -> App<S> {
        self.downloads = dir;
        self
    }

    /// The folder of browser versions served at `/app/<app id>/`.
    pub fn with_web(mut self, dir: Option<std::path::PathBuf>) -> App<S> {
        self.web = dir;
        self
    }

    /// Where shared documents' versions are kept.
    pub fn with_blobs(mut self, blobs: Blobs) -> App<S> {
        self.blobs = blobs;
        self
    }

    /// The largest document accepted, in bytes.
    pub fn with_max_document(mut self, bytes: u64) -> App<S> {
        self.max_document = bytes;
        self
    }

    /// Where the organisation's templates are kept.
    pub fn with_templates(mut self, blobs: Blobs) -> App<S> {
        self.templates = blobs;
        self
    }

    /// The largest template accepted, in bytes.
    pub fn with_max_template(mut self, bytes: u64) -> App<S> {
        self.max_template = bytes;
        self
    }

    /// The LanguageTool server grammar checks go to (`http://127.0.0.1:8010`); none answers 503.
    pub fn with_languagetool(mut self, url: Option<&str>) -> App<S> {
        self.languagetool = url.map(|u| Arc::new(grammar::LanguageTool::new(u)));
        self
    }

    /// The AI writing assistant's settings (`TURAOFFICE_ASSIST` and the rest).
    pub fn with_assist(mut self, settings: assist::Settings) -> App<S> {
        self.assist = assist::Assist::new(settings);
        self
    }

    /// The Claude connector's settings (`TURAOFFICE_PUBLIC_URL`).
    pub fn with_connector(mut self, settings: connector::Settings) -> App<S> {
        self.connector = connector::Connector::new(settings);
        self
    }

    /// Canva's settings (`TURAOFFICE_CANVA_CLIENT_ID` and the rest).
    pub fn with_canva(mut self, settings: canva::Settings) -> App<S> {
        self.canva = canva::Canva::new(settings);
        self
    }

    /// How long an edit lock lasts (tests shorten it).
    pub fn with_lock_ttl(mut self, ttl: Duration) -> App<S> {
        self.lock_ttl = ttl;
        self
    }
}

pub(crate) fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

pub(crate) fn store_error(e: StoreError) -> Response {
    match e {
        StoreError::Taken => error(StatusCode::CONFLICT, "An account with this email already exists."),
        StoreError::BadInvite => bad_invite(),
        StoreError::LastSuperadmin => error(StatusCode::CONFLICT, LAST_SUPERADMIN),
        StoreError::Unavailable(why) => {
            log::error!("database: {why}");
            error(StatusCode::SERVICE_UNAVAILABLE, "The account service is unavailable. Try again later.")
        }
    }
}

fn bad_invite() -> Response {
    (StatusCode::FORBIDDEN, Json(json!({ "error": BAD_INVITE, "code": BAD_INVITE_CODE }))).into_response()
}

pub(crate) fn internal(why: impl std::fmt::Display) -> Response {
    log::error!("{why}");
    error(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the account server.")
}

pub(crate) fn early_internal(why: impl std::fmt::Display) -> Early {
    Box::new(internal(why))
}

pub(crate) fn bad_json(r: JsonRejection) -> Response {
    if r.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return error(StatusCode::PAYLOAD_TOO_LARGE, "The request is too large.");
    }
    error(StatusCode::BAD_REQUEST, "The request is not valid JSON of the expected shape.")
}

fn user_json(u: &User) -> serde_json::Value {
    json!({
        "id": u.id,
        "email": u.email,
        "display_name": u.display_name,
        "initials": validate::initials(&u.display_name),
        "is_admin": u.is_admin(),
        "role": u.role.name(),
        "apps": u.usable_apps(),
    })
}

fn account_json(a: &Account) -> serde_json::Value {
    json!({
        "id": a.user.id,
        "email": a.user.email,
        "display_name": a.user.display_name,
        "is_admin": a.user.is_admin(),
        "role": a.user.role.name(),
        "apps": a.user.usable_apps(),
        "disabled": a.disabled,
        "created_at": a.created_at,
        "last_login_at": a.last_login_at,
    })
}

/// The name of an app id, `TuraWord` for `turaword`.
pub fn app_name(id: &str) -> &str {
    APPS.iter().find(|(a, _)| *a == id).map_or(id, |(_, n)| n)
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
        "apps": i.apps,
    })
}

/// An answer that ends a handler early (boxed: a `Response` is large).
pub(crate) type Early = Box<Response>;

pub(crate) async fn hash(password: String) -> Result<String, Early> {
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
pub(crate) async fn authed<S: Store>(app: &App<S>, headers: &HeaderMap) -> Result<(User, TokenHash), Early> {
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
    if u.is_admin() { Ok(u) } else { Err(Box::new(error(StatusCode::FORBIDDEN, "This needs an administrator of the account server."))) }
}

/// The session's user when they are a superadmin; 403 otherwise.
async fn superadmin<S: Store>(app: &App<S>, headers: &HeaderMap) -> Result<User, Early> {
    let u = admin(app, headers).await?;
    if u.is_superadmin() { Ok(u) } else { Err(Box::new(error(StatusCode::FORBIDDEN, "This needs a superadmin of the account server."))) }
}

/// The account `id` when `me` may manage it: 404 when there is none, 403 when it isn't theirs to
/// manage.
async fn managed<S: Store>(app: &App<S>, me: &User, id: i64) -> Result<Account, Early> {
    match app.store.account(id).await {
        Ok(Some(a)) if me.may_manage(&a.user) => Ok(a),
        Ok(Some(_)) => Err(Box::new(error(StatusCode::FORBIDDEN, "Only a superadmin can change an administrator's account."))),
        Ok(None) => Err(Box::new(error(StatusCode::NOT_FOUND, "There is no such account."))),
        Err(e) => Err(Box::new(store_error(e))),
    }
}

#[derive(Deserialize)]
struct RegisterReq {
    email: String,
    password: String,
    display_name: String,
    #[serde(default)]
    invite_code: Option<String>,
}

/// Why registering failed: the status, the message and whether it is about the invite code.
pub(crate) struct Refused {
    pub status: StatusCode,
    pub message: String,
    pub bad_invite: bool,
}

impl Refused {
    fn new(status: StatusCode, message: &str) -> Refused {
        Refused { status, message: message.to_string(), bad_invite: false }
    }

    fn invite() -> Refused {
        Refused { status: StatusCode::FORBIDDEN, message: BAD_INVITE.to_string(), bad_invite: true }
    }

    fn from_store(e: StoreError) -> Refused {
        let r = store_error(e);
        let status = r.status();
        let message = match status {
            StatusCode::CONFLICT => "An account with this email already exists.",
            StatusCode::SERVICE_UNAVAILABLE => "The account service is unavailable. Try again later.",
            _ => "Something went wrong on the account server.",
        };
        Refused::new(status, message)
    }

    fn response(self) -> Response {
        if self.bad_invite { bad_invite() } else { error(self.status, &self.message) }
    }
}

/// Creates an account after the sign-up mode, limit, field and invite checks. Shared by the API
/// and the website.
pub(crate) async fn do_register<S: Store>(
    app: &App<S>,
    peer: SocketAddr,
    email: &str,
    password: String,
    display_name: &str,
    invite_code: Option<&str>,
) -> Result<User, Refused> {
    let now = Instant::now();
    let address = format!("r:{}", peer.ip());
    // Wrong invite codes count with failed sign-ins, so codes can't be guessed quickly.
    let guesses = format!("i:{}", peer.ip());
    if app.signup == Signup::Closed {
        return Err(Refused::new(StatusCode::FORBIDDEN, "This account server isn't accepting new accounts."));
    }
    if app.registrations.blocked(&address, now) || app.by_address.blocked(&guesses, now) {
        return Err(Refused::new(StatusCode::TOO_MANY_REQUESTS, "Too many attempts. Wait a while and try again."));
    }
    let email = validate::email(email).map_err(|m| Refused::new(StatusCode::BAD_REQUEST, m))?;
    let name = validate::display_name(display_name).map_err(|m| Refused::new(StatusCode::BAD_REQUEST, m))?;
    validate::password(&password).map_err(|m| Refused::new(StatusCode::BAD_REQUEST, m))?;
    let invite = match app.signup {
        Signup::Invite => {
            // A quick look first, so a wrong code costs no slow password hash.
            let usable = match invite_code.and_then(crypto::typed_invite_hash) {
                Some(code) => app.store.invite_usable(code).await.map_err(Refused::from_store)?.then_some(code),
                None => None,
            };
            let Some(code) = usable else {
                app.by_address.failed(&guesses, now);
                return Err(Refused::invite());
            };
            Some(code)
        }
        _ => None,
    };
    app.registrations.failed(&address, now);
    let h = hash(password).await.map_err(|_| Refused::new(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the account server."))?;
    let new = NewUser { email, display_name: name, password_hash: h, invite, role: Role::User, apps: app.default_apps.clone() };
    match app.store.create_user(new).await {
        Ok(u) => {
            log::info!("account {} created", u.id);
            Ok(u)
        }
        Err(StoreError::BadInvite) => {
            // Used up by someone else a moment ago.
            app.by_address.failed(&guesses, now);
            Err(Refused::invite())
        }
        Err(e) => Err(Refused::from_store(e)),
    }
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
    match do_register(&app, peer, &req.email, req.password, &req.display_name, req.invite_code.as_deref()).await {
        Ok(u) => (StatusCode::CREATED, Json(json!({ "user": user_json(&u) }))).into_response(),
        Err(r) => r.response(),
    }
}

#[derive(Deserialize)]
struct LoginReq {
    email: String,
    password: String,
    /// The app signing in (`turaword`, `turappt`, `turaexcel`); the account must be allowed to use it.
    #[serde(default)]
    app: Option<String>,
}

/// What signing in found.
pub(crate) enum SignIn {
    Ok(User),
    Blocked,
    Wrong,
    Disabled,
    NoApp(String),
    Failed(Response),
}

/// Checks an email and password (with the failure limits) and, for `app`, that the account may use
/// it. Shared by the API and the website.
pub(crate) async fn check_sign_in<S: Store>(app: &App<S>, peer: SocketAddr, email: &str, password: String, for_app: Option<&str>) -> SignIn {
    let now = Instant::now();
    let email = email.trim().to_lowercase();
    let (by_email, by_address) = (format!("e:{email}"), format!("i:{}", peer.ip()));
    if app.by_email.blocked(&by_email, now) || app.by_address.blocked(&by_address, now) {
        return SignIn::Blocked;
    }
    let found = match validate::email(&email) {
        Ok(e) => match app.store.find_login(&e).await {
            Ok(f) => f,
            Err(e) => return SignIn::Failed(store_error(e)),
        },
        Err(_) => None,
    };
    // An unknown email is checked against a decoy hash, so it takes as long as a wrong password.
    let stored = found.as_ref().map_or_else(|| crypto::decoy_hash().to_string(), |l| l.password_hash.clone());
    let ok = match verify(password, stored).await {
        Ok(ok) => ok && found.is_some(),
        Err(r) => return SignIn::Failed(*r),
    };
    let Some(login) = found.filter(|_| ok) else {
        app.by_email.failed(&by_email, now);
        app.by_address.failed(&by_address, now);
        return SignIn::Wrong;
    };
    app.by_email.clear(&by_email);
    // Said only to someone who knows the password.
    if login.disabled {
        return SignIn::Disabled;
    }
    if let Some(a) = for_app
        && !login.user.may_use(a)
    {
        return SignIn::NoApp(format!("Your account can't use {}. Ask an administrator for access.", app_name(a)));
    }
    if let Err(e) = app.store.record_login(login.user.id).await {
        return SignIn::Failed(store_error(e));
    }
    SignIn::Ok(login.user)
}

/// A new session for `user`: the token to hand out.
pub(crate) async fn new_session<S: Store>(app: &App<S>, user: &User) -> Result<String, Early> {
    let (token, th) = crypto::new_token().map_err(|e| Box::new(internal(e)))?;
    app.store.create_session(th, user.id, SESSION_TTL).await.map_err(|e| Box::new(store_error(e)))?;
    Ok(token)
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
    if let Some(a) = req.app.as_deref()
        && !APPS.iter().any(|(id, _)| *id == a)
    {
        return error(StatusCode::BAD_REQUEST, "`app` must be turaword, turappt or turaexcel.");
    }
    let user = match check_sign_in(&app, peer, &req.email, req.password, req.app.as_deref()).await {
        SignIn::Ok(u) => u,
        SignIn::Blocked => {
            return error(StatusCode::TOO_MANY_REQUESTS, "Too many failed sign-ins. Wait a while and try again.");
        }
        SignIn::Wrong => return error(StatusCode::UNAUTHORIZED, WRONG_LOGIN),
        SignIn::Disabled => {
            return error(StatusCode::FORBIDDEN, "This account is disabled. Ask the account server's administrator.");
        }
        SignIn::NoApp(m) => {
            return (StatusCode::FORBIDDEN, Json(json!({ "error": m, "code": NO_APP_ACCESS_CODE }))).into_response();
        }
        SignIn::Failed(r) => return r,
    };
    let token = match new_session(&app, &user).await {
        Ok(t) => t,
        Err(r) => return *r,
    };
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
        Ok(None) => {
            return error(StatusCode::UNAUTHORIZED, "You are not signed in, or the session has ended.");
        }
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
    /// The apps the accounts made with it may use; every app when missing.
    #[serde(default)]
    apps: Option<Vec<String>>,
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
    let apps = match req.apps.as_deref().map(normalize_apps).unwrap_or_else(|| Ok(all_apps())) {
        Ok(a) => a,
        Err(m) => return error(StatusCode::BAD_REQUEST, &m),
    };
    let (code, code_hash) = match crypto::new_invite_code() {
        Ok(c) => c,
        Err(e) => return internal(e),
    };
    match app.store.create_invite(NewInvite { code_hash, label, created_by: Some(me.id), expires_in, max_uses, apps }).await {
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
    if let Err(r) = managed(&app, &me, id).await {
        return *r;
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

#[derive(Deserialize)]
struct AppsReq {
    apps: Vec<String>,
}

async fn set_user_apps<S: Store>(
    State(app): State<Arc<App<S>>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: Result<Json<AppsReq>, JsonRejection>,
) -> Response {
    let me = match admin(&app, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    let apps = match normalize_apps(&req.apps) {
        Ok(a) => a,
        Err(m) => return error(StatusCode::BAD_REQUEST, &m),
    };
    if let Err(r) = managed(&app, &me, id).await {
        return *r;
    }
    match app.store.set_apps(id, &apps).await {
        Ok(Some(a)) => {
            log::info!("account {} may use {:?}, set by account {}", a.user.id, apps, me.id);
            Json(json!({ "user": account_json(&a) })).into_response()
        }
        Ok(None) => error(StatusCode::NOT_FOUND, "There is no such account."),
        Err(e) => store_error(e),
    }
}

#[derive(Deserialize)]
struct RoleReq {
    role: String,
}

async fn set_user_role<S: Store>(
    State(app): State<Arc<App<S>>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: Result<Json<RoleReq>, JsonRejection>,
) -> Response {
    let me = match superadmin(&app, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    let Some(role) = Role::parse(&req.role) else {
        return error(StatusCode::BAD_REQUEST, "`role` must be user, admin or superadmin.");
    };
    match app.store.set_role(id, role).await {
        Ok(Some(a)) => {
            log::info!("account {} is now {}, set by account {}", a.user.id, role.name(), me.id);
            Json(json!({ "user": account_json(&a) })).into_response()
        }
        Ok(None) => error(StatusCode::NOT_FOUND, "There is no such account."),
        Err(e) => store_error(e),
    }
}

#[derive(Deserialize)]
struct ResetReq {
    password: String,
}

async fn reset_user_password<S: Store>(
    State(app): State<Arc<App<S>>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: Result<Json<ResetReq>, JsonRejection>,
) -> Response {
    let me = match admin(&app, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    if let Err(m) = validate::password(&req.password) {
        return error(StatusCode::BAD_REQUEST, m);
    }
    if let Err(r) = managed(&app, &me, id).await {
        return *r;
    }
    let h = match hash(req.password).await {
        Ok(h) => h,
        Err(r) => return *r,
    };
    match app.store.set_password(id, &h, None).await {
        Ok(true) => {
            log::info!("password of account {id} set by account {}", me.id);
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => error(StatusCode::NOT_FOUND, "There is no such account."),
        Err(e) => store_error(e),
    }
}

async fn delete_user<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let me = match superadmin(&app, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    if id == me.id {
        return error(StatusCode::CONFLICT, "You can't delete your own account.");
    }
    match app.store.delete_user(id).await {
        Ok(true) => {
            log::info!("account {id} deleted by account {}", me.id);
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => error(StatusCode::NOT_FOUND, "There is no such account."),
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
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "ok": false }))).into_response(),
    }
}

pub(crate) async fn not_found() -> Response {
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
        .route("/v1/admin/users/{id}/apps", post(set_user_apps::<S>))
        .route("/v1/admin/users/{id}/role", post(set_user_role::<S>))
        .route("/v1/admin/users/{id}/password", post(reset_user_password::<S>))
        .route("/v1/admin/users/{id}/delete", post(delete_user::<S>))
        .merge(documents::routes::<S>())
        .merge(templates::routes::<S>())
        .merge(site_templates::routes::<S>())
        .merge(grammar::routes::<S>())
        .merge(assist::routes::<S>())
        .merge(connector::routes::<S>())
        .merge(canva::routes::<S>())
        .merge(site::routes::<S>())
        .merge(site_docs::routes::<S>())
        .merge(web::routes::<S>())
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(app)
}

/// Serves the API on `listener` until `shutdown` finishes, dropping expired sessions every hour and
/// the stored files of documents that are gone.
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
            match purger.store.purge_oauth().await {
                Ok(0) => {}
                Ok(n) => log::info!("dropped {n} expired Claude connector codes, tokens and connections"),
                Err(e) => log::warn!("couldn't drop expired Claude connector tokens: {e:?}"),
            }
            match purger.store.document_ids().await {
                Ok(ids) => match purger.blobs.sweep(&ids.into_iter().collect()).await {
                    0 => {}
                    n => log::info!("removed the files of {n} documents that are gone"),
                },
                Err(e) => log::warn!("couldn't list the documents: {e:?}"),
            }
            match purger.store.template_ids().await {
                Ok(ids) => match purger.templates.sweep(&ids.into_iter().collect()).await {
                    0 => {}
                    n => log::info!("removed the files of {n} templates that are gone"),
                },
                Err(e) => log::warn!("couldn't list the templates: {e:?}"),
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
    start_with(make, limits, signup, None)
}

/// [`start_in_background`] with a folder of installers for the website.
pub fn start_with<S, F, Fut>(make: F, limits: Limits, signup: Signup, downloads: Option<std::path::PathBuf>) -> Result<Running, String>
where
    S: Store,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = Result<S, String>>,
{
    start_with_web(make, limits, signup, downloads, None)
}

/// [`start_with`] with a folder of browser versions too.
pub fn start_with_web<S, F, Fut>(
    make: F,
    limits: Limits,
    signup: Signup,
    downloads: Option<std::path::PathBuf>,
    web: Option<std::path::PathBuf>,
) -> Result<Running, String>
where
    S: Store,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = Result<S, String>>,
{
    start_configured(make, limits, signup, move |app| app.with_downloads(downloads).with_web(web))
}

/// Starts a server like [`start_in_background`], with `configure` setting up the [`App`] (folders,
/// document storage and limits).
pub fn start_configured<S, F, Fut, C>(make: F, limits: Limits, signup: Signup, configure: C) -> Result<Running, String>
where
    S: Store,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = Result<S, String>>,
    C: FnOnce(App<S>) -> App<S> + Send + 'static,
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
            let _ = serve(listener, Arc::new(configure(App::new(store, limits).with_signup(signup))), async {
                let _ = stop_rx.await;
            })
            .await;
        });
    });
    let addr = ready_rx.recv().map_err(|e| e.to_string())??;
    Ok(Running { addr, stop: Some(stop_tx), thread: Some(thread) })
}
