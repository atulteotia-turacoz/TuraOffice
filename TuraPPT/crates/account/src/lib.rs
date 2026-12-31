//! TuraPPT's account client.
//!
//! The app never talks to a database: it signs in through the Tura account server (the one
//! TuraWord uses; `docs/accounts.md`) over HTTPS (plain HTTP only to this computer). This crate has:
//!
//! * [`check_server`]: the server address rules;
//! * [`Api`]: the server's API, over HTTP ([`HttpApi`]) or, for tests, in memory
//!   (`fake::FakeApi`, feature `test-support`);
//! * [`access`]: the rule for when the app may be used (signed in, or offline for up to seven
//!   days after the server last confirmed the sign-in);
//! * [`Vault`]: where the session token is kept between runs: the operating system's keychain
//!   ([`KeychainVault`]) or memory ([`MemoryVault`]). The token is never written to a file or a log.
//!
//! * [`docs`]: presentations kept on the TuraOffice server (upload, open, save with the edit lock,
//!   versions, sharing), over HTTP on the desktop and `fetch` in the browser.
//! * [`grammar`]: grammar and style checks through the organisation's LanguageTool behind the
//!   TuraOffice server, over the same transports.
//! * [`assist`]: the AI assistant through the TuraOffice server (consent, the administrator's
//!   switches, the prompt), over the same transports. The person's own ChatGPT sign-in is the
//!   engine's (`turappt_engine::chatgpt`): this crate depends on no other workspace crate.
//!
//! * [`online`]: openly licensed pictures and icons from Openverse, Wikimedia Commons and Iconify
//!   (no API key), with each result's licence and credit line.
//!
//! * [`claude_desktop`]: the app's entry in Claude Desktop's configuration file (desktop only).
//!
//! In the browser there is no HTTP client for the account calls: every one answers
//! [`Error::Unavailable`]. The documents API works there, with the website's session.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};
use zeroize::Zeroizing;

pub mod access;
pub mod assist;
pub mod canva;
#[cfg(not(target_arch = "wasm32"))]
pub mod claude_desktop;
pub mod docs;
#[cfg(not(target_arch = "wasm32"))]
mod docs_http;
#[cfg(target_arch = "wasm32")]
mod docs_web;
#[cfg(feature = "test-support")]
pub mod fake;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_assist;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_canva;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_docs;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_grammar;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_templates;
pub mod grammar;
#[cfg(not(target_arch = "wasm32"))]
mod http;
#[cfg(not(target_arch = "wasm32"))]
mod keychain;
pub mod online;
pub mod templates;

#[cfg(not(target_arch = "wasm32"))]
pub use docs_http::HttpDocs;
#[cfg(target_arch = "wasm32")]
pub use docs_web::{WebDocs, send_on_leave};
#[cfg(not(target_arch = "wasm32"))]
pub use http::HttpApi;
#[cfg(not(target_arch = "wasm32"))]
pub use keychain::{KeychainVault, SERVICE};

pub use access::{Access, Blocked, Check, Decision, OFFLINE_GRACE_SECS, Refusal, StoredSession, Verified, decide};

/// The server used when none is set: TuraOffice's account server.
pub const DEFAULT_SERVER: &str = "https://turaoffice.turacoz.com";
/// The environment variable, shared by the Tura apps, that overrides the server address.
pub const SERVER_ENV: &str = "TURA_ACCOUNT_SERVER";
/// TuraPPT's own environment variable for the server address; it wins over [`SERVER_ENV`].
pub const SERVER_ENV_APP: &str = "TURAPPT_ACCOUNT_SERVER";
/// The app this client signs in to, as the server names it (`"app"` in `POST /v1/login`).
pub const APP: &str = "turappt";
/// The apps an account can be allowed to use: (the server's id, the name shown).
pub const APPS: [(&str, &str); 2] = [("turaword", "TuraWord"), ("turappt", "TuraPPT")];
/// How long one request may take before it gives up.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// The shortest password the server accepts, in characters.
pub const MIN_PASSWORD_CHARS: usize = 8;

/// What an account may do on the account server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Uses the apps it is allowed.
    #[default]
    User,
    /// Also makes invites, enables and disables accounts and picks regular users' apps.
    Admin,
    /// Controls everything: also every account's apps and every role.
    Superadmin,
}

impl Role {
    pub const ALL: [Role; 3] = [Role::User, Role::Admin, Role::Superadmin];

    /// `user`, `admin` or `superadmin`.
    pub fn name(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Admin => "admin",
            Role::Superadmin => "superadmin",
        }
    }

    pub fn parse(s: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|r| r.name() == s.trim())
    }

    /// An administrator (admin or superadmin).
    pub fn is_admin(self) -> bool {
        self != Role::User
    }
}

/// A role as the server sends it: missing (an older server) or unknown is a regular user, which
/// [`settle_role`] corrects from `is_admin`.
fn lenient_role<'de, D: Deserializer<'de>>(d: D) -> Result<Role, D::Error> {
    let s: Option<String> = Option::deserialize(d)?;
    Ok(s.as_deref().and_then(Role::parse).unwrap_or_default())
}

/// A role and an `is_admin` that agree: an older server only says `is_admin`.
fn settle_role(role: &mut Role, is_admin: &mut bool) {
    if *is_admin && *role == Role::User {
        *role = Role::Admin;
    }
    *is_admin = role.is_admin();
}

/// A signed-in user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: i64,
    pub email: String,
    pub display_name: String,
    #[serde(default)]
    pub initials: String,
    /// An administrator of the account server (an admin or a superadmin).
    #[serde(default)]
    pub is_admin: bool,
    #[serde(default, deserialize_with = "lenient_role")]
    pub role: Role,
    /// The apps the account may use (`turaword`, `turappt`); empty when the server doesn't say.
    #[serde(default)]
    pub apps: Vec<String>,
    /// The account is disabled (a server that says so; the account server answers 401 instead).
    #[serde(default)]
    pub disabled: bool,
    /// The organisation's switch for online pictures and icons (Insert › Online Pictures, Online
    /// Icons): `Some(false)` turns them off for this account; `None` when the server doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online_resources: Option<bool>,
}

impl User {
    /// Makes `role` and `is_admin` agree (see [`settle_role`]).
    pub fn settled(mut self) -> User {
        settle_role(&mut self.role, &mut self.is_admin);
        self
    }
}

/// Who may create an account on a server (`GET /v1/signup`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignupMode {
    /// With an invite code.
    Invite,
    /// Anyone.
    Open,
    /// Nobody.
    Closed,
}

impl SignupMode {
    /// `invite`, `open` or `closed`.
    pub fn name(self) -> &'static str {
        match self {
            SignupMode::Invite => "invite",
            SignupMode::Open => "open",
            SignupMode::Closed => "closed",
        }
    }

    pub fn parse(s: &str) -> Option<SignupMode> {
        match s {
            "invite" => Some(SignupMode::Invite),
            "open" => Some(SignupMode::Open),
            "closed" => Some(SignupMode::Closed),
            _ => None,
        }
    }
}

/// An invite as administrators see it; the code itself is shown only once ([`CreatedInvite`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    pub id: i64,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub created_by: Option<i64>,
    /// Seconds since 1970 (UTC).
    pub created_at: i64,
    #[serde(default)]
    pub expires_at: Option<i64>,
    pub max_uses: i32,
    pub uses: i32,
    /// `active`, `revoked`, `expired` or `used`.
    pub status: String,
}

/// An account as administrators see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminUser {
    pub id: i64,
    pub email: String,
    pub display_name: String,
    #[serde(default)]
    pub is_admin: bool,
    #[serde(default, deserialize_with = "lenient_role")]
    pub role: Role,
    /// The apps the account may use; empty when the server doesn't say.
    #[serde(default)]
    pub apps: Vec<String>,
    #[serde(default)]
    pub disabled: bool,
    /// Seconds since 1970 (UTC).
    #[serde(default)]
    pub created_at: i64,
}

impl AdminUser {
    /// Makes `role` and `is_admin` agree (see [`settle_role`]).
    pub fn settled(mut self) -> AdminUser {
        settle_role(&mut self.role, &mut self.is_admin);
        self
    }
}

/// An invite to make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewInvite {
    /// How many accounts it may create, 1 to 1000.
    pub uses: i32,
    /// Days until it expires (1 to 365); `None` never.
    pub expires_days: Option<u32>,
    pub label: String,
}

/// A new invite and its code, which the server shows this once. `Debug` hides the code.
#[derive(Clone, PartialEq, Eq)]
pub struct CreatedInvite {
    pub code: Zeroizing<String>,
    pub invite: Invite,
}

impl std::fmt::Debug for CreatedInvite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreatedInvite").field("code", &"<hidden>").field("invite", &self.invite).finish()
    }
}

/// The one answer to an invite code the server can't use (the same words as the server's).
pub const BAD_INVITE: &str = "The invite code isn't valid. Check it, or ask for a new one.";
/// The answer when the account may not use TuraPPT.
pub const NO_APP_ACCESS: &str = "Your account can't use TuraPPT. Ask an administrator.";

/// A session token. Its `Debug` hides it, and its memory is wiped when it is dropped.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(Zeroizing<String>);

impl Token {
    pub fn new(s: impl Into<String>) -> Token {
        Token(Zeroizing::new(s.into()))
    }
    /// The token itself, for the `Authorization` header and the keychain only.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(<hidden>)")
    }
}

/// Why an account request failed. The messages are English keys the UI translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// No connection to the server (refused, no route, a name that doesn't resolve).
    Unreachable(String),
    /// The server didn't answer in [`TIMEOUT`].
    Timeout,
    /// Sign-in refused: the email or the password is wrong (the server doesn't say which).
    WrongLogin,
    /// The session ended or there is none.
    NotSignedIn,
    /// The account may not use TuraPPT (`no_app_access`).
    NoAppAccess,
    /// Too many attempts; the server's message.
    RateLimited(String),
    /// The server refused the request; its message (a password too short, an email taken…).
    Rejected(String),
    /// The invite code is unknown, mistyped, revoked, expired or used up (the server doesn't say
    /// which).
    BadInvite,
    /// The server failed or answered something unexpected.
    Server(String),
    /// The address or the input is not acceptable before anything is sent.
    Invalid(String),
    /// Accounts are not available here (the browser).
    Unavailable,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unreachable(_) => f.write_str("Can't reach the account server. Check the address and your connection, and try again."),
            Error::Timeout => f.write_str("The account server didn't answer in time. Try again later."),
            Error::WrongLogin => f.write_str("The email or password is wrong."),
            Error::BadInvite => f.write_str(BAD_INVITE),
            Error::NoAppAccess => f.write_str(NO_APP_ACCESS),
            Error::NotSignedIn => f.write_str("You are not signed in, or the session has ended. Sign in again."),
            Error::RateLimited(m) | Error::Rejected(m) | Error::Server(m) | Error::Invalid(m) => f.write_str(m),
            Error::Unavailable => f.write_str("Accounts aren't available in the browser."),
        }
    }
}

impl std::error::Error for Error {}

/// The account server's API.
pub trait Api: Send + Sync {
    /// Who may create an account on the server.
    fn signup_mode(&self) -> Result<SignupMode, Error>;
    /// Creates an account; `invite_code` is needed when the server's sign-up is by invite.
    fn register(&self, email: &str, password: &str, display_name: &str, invite_code: Option<&str>) -> Result<User, Error>;
    /// Signs in to TuraPPT ([`APP`]); [`Error::NoAppAccess`] when the account may not use it.
    fn login(&self, email: &str, password: &str) -> Result<(Token, User), Error>;
    fn logout(&self, token: &Token) -> Result<(), Error>;
    fn me(&self, token: &Token) -> Result<User, Error>;
    fn update(&self, token: &Token, display_name: &str) -> Result<User, Error>;
    fn change_password(&self, token: &Token, old: &str, new: &str) -> Result<(), Error>;
    /// Administrators: makes an invite; its code is in the answer and nowhere else.
    fn create_invite(&self, token: &Token, invite: &NewInvite) -> Result<CreatedInvite, Error>;
    /// Administrators: every invite, newest first.
    fn list_invites(&self, token: &Token) -> Result<Vec<Invite>, Error>;
    /// Administrators: revokes an invite.
    fn revoke_invite(&self, token: &Token, id: i64) -> Result<Invite, Error>;
    /// Administrators: every account.
    fn list_users(&self, token: &Token) -> Result<Vec<AdminUser>, Error>;
    /// Administrators: disables an account (ending its sessions) or enables it again.
    fn set_user_disabled(&self, token: &Token, id: i64, disabled: bool) -> Result<(), Error>;
    /// Administrators: the apps an account may use (an admin changes regular users; a superadmin
    /// anyone).
    fn set_user_apps(&self, token: &Token, id: i64, apps: &[String]) -> Result<(), Error>;
    /// Superadmins: an account's role; refused when it would leave no superadmin.
    fn set_user_role(&self, token: &Token, id: i64, role: Role) -> Result<(), Error>;
}

/// An [`Api`] for a place with no HTTP client (the browser): every call is [`Error::Unavailable`].
pub struct NoApi;

impl Api for NoApi {
    fn signup_mode(&self) -> Result<SignupMode, Error> {
        Err(Error::Unavailable)
    }
    fn register(&self, _: &str, _: &str, _: &str, _: Option<&str>) -> Result<User, Error> {
        Err(Error::Unavailable)
    }
    fn login(&self, _: &str, _: &str) -> Result<(Token, User), Error> {
        Err(Error::Unavailable)
    }
    fn logout(&self, _: &Token) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
    fn me(&self, _: &Token) -> Result<User, Error> {
        Err(Error::Unavailable)
    }
    fn update(&self, _: &Token, _: &str) -> Result<User, Error> {
        Err(Error::Unavailable)
    }
    fn change_password(&self, _: &Token, _: &str, _: &str) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
    fn create_invite(&self, _: &Token, _: &NewInvite) -> Result<CreatedInvite, Error> {
        Err(Error::Unavailable)
    }
    fn list_invites(&self, _: &Token) -> Result<Vec<Invite>, Error> {
        Err(Error::Unavailable)
    }
    fn revoke_invite(&self, _: &Token, _: i64) -> Result<Invite, Error> {
        Err(Error::Unavailable)
    }
    fn list_users(&self, _: &Token) -> Result<Vec<AdminUser>, Error> {
        Err(Error::Unavailable)
    }
    fn set_user_disabled(&self, _: &Token, _: i64, _: bool) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
    fn set_user_apps(&self, _: &Token, _: i64, _: &[String]) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
    fn set_user_role(&self, _: &Token, _: i64, _: Role) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

/// The API of the server at `server` (an address [`check_server`] accepted).
pub fn http_api(server: &str) -> Box<dyn Api> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Box::new(HttpApi::new(server))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = server;
        Box::new(NoApi)
    }
}

/// Where the session is kept between runs, one per server address: the token and when the server
/// last confirmed it ([`StoredSession`]).
pub trait Vault: Send + Sync {
    fn get(&self, server: &str) -> Result<Option<StoredSession>, String>;
    fn put(&self, server: &str, session: &StoredSession) -> Result<(), String>;
    /// Already gone is success.
    fn remove(&self, server: &str) -> Result<(), String>;
}

/// Sessions in memory only: for tests, and for a run that should not stay signed in.
#[derive(Default)]
pub struct MemoryVault {
    sessions: Mutex<HashMap<String, StoredSession>>,
}

impl MemoryVault {
    pub fn new() -> MemoryVault {
        MemoryVault::default()
    }
    /// How many sessions are held.
    pub fn len(&self) -> usize {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner).len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Vault for MemoryVault {
    fn get(&self, server: &str) -> Result<Option<StoredSession>, String> {
        Ok(self.sessions.lock().unwrap_or_else(PoisonError::into_inner).get(server).cloned())
    }
    fn put(&self, server: &str, session: &StoredSession) -> Result<(), String> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner).insert(server.to_string(), session.clone());
        Ok(())
    }
    fn remove(&self, server: &str) -> Result<(), String> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner).remove(server);
        Ok(())
    }
}

/// Whether `host` (a name or an address, IPv6 without brackets) is this computer.
fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

const ADDRESS_EXAMPLE: &str = "Enter a server address like https://accounts.example.com";

/// Checks a server address and gives it back normalised (scheme and host lowercased, no trailing
/// `/`). `https://` is required, except plain `http://` to this computer (localhost, 127.0.0.0/8,
/// ::1). No user name, password, query or fragment.
pub fn check_server(url: &str) -> Result<String, String> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://").ok_or_else(|| "The server address must start with https://".to_string())?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return Err("The server address must start with https://".into());
    }
    let (authority, path) = match rest.find('/') {
        Some(i) => rest.split_at(i),
        None => (rest, ""),
    };
    if authority.is_empty() || authority.contains('@') || rest.contains(['?', '#']) || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ADDRESS_EXAMPLE.into());
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split_once(']').map(|(h, _)| h).ok_or_else(|| ADDRESS_EXAMPLE.to_string())?,
        None => authority.rsplit_once(':').map_or(authority, |(h, port)| if port.chars().all(|c| c.is_ascii_digit()) { h } else { authority }),
    };
    if host.is_empty() {
        return Err(ADDRESS_EXAMPLE.into());
    }
    if scheme == "http" && !is_loopback_host(host) {
        return Err("Use https:// for an account server on another computer; plain http:// is only for this computer.".into());
    }
    Ok(format!("{scheme}://{}{}", authority.to_ascii_lowercase(), path.trim_end_matches('/')))
}

/// The server address the environment sets: [`SERVER_ENV_APP`], else [`SERVER_ENV`] (an empty
/// value counts as unset). Always `None` in the browser.
pub fn env_server() -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let read = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        read(SERVER_ENV_APP).or_else(|| read(SERVER_ENV))
    }
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
}

/// The server to use: the environment's ([`env_server`], passed as `env`) when set, else the
/// setting, else [`DEFAULT_SERVER`].
pub fn resolve_server(setting: &str, env: Option<String>) -> Result<String, String> {
    let chosen = env.filter(|e| !e.trim().is_empty()).unwrap_or_else(|| setting.to_string());
    if chosen.trim().is_empty() { Ok(DEFAULT_SERVER.to_string()) } else { check_server(&chosen) }
}

/// The checks the server makes on an email, made first so a slip is caught without a round trip.
pub fn check_email(email: &str) -> Result<(), Error> {
    let e = email.trim();
    match e.split_once('@') {
        Some((local, domain)) if !local.is_empty() && !domain.is_empty() && !e.contains(char::is_whitespace) => Ok(()),
        _ => Err(Error::Invalid("Enter a valid email address.".into())),
    }
}

/// A new password: at least [`MIN_PASSWORD_CHARS`] characters.
pub fn check_new_password(password: &str) -> Result<(), Error> {
    if password.chars().count() < MIN_PASSWORD_CHARS { Err(Error::Invalid("The password must be at least 8 characters.".into())) } else { Ok(()) }
}

/// An invite's settings: 1 to 1000 uses, an expiry of 1 to 365 days, a label of at most 100
/// characters.
pub fn check_new_invite(invite: &NewInvite) -> Result<(), Error> {
    if !(1..=1000).contains(&invite.uses) {
        return Err(Error::Invalid("An invite allows 1 to 1000 uses.".into()));
    }
    if invite.expires_days.is_some_and(|d| d == 0 || d > 365) {
        return Err(Error::Invalid("An invite lasts 1 to 365 days.".into()));
    }
    if invite.label.trim().chars().count() > 100 {
        return Err(Error::Invalid("The label is too long.".into()));
    }
    Ok(())
}

/// A display name: not empty once trimmed, at most 100 characters.
pub fn check_display_name(name: &str) -> Result<(), Error> {
    let n = name.trim();
    if n.is_empty() {
        Err(Error::Invalid("Enter a display name.".into()))
    } else if n.chars().count() > 100 {
        Err(Error::Invalid("The display name is too long.".into()))
    } else {
        Ok(())
    }
}

/// A list of apps for an account: each one the server knows ([`APPS`]), once, in [`APPS`]'s order.
pub fn check_apps<S: AsRef<str>>(apps: &[S]) -> Result<Vec<String>, Error> {
    for a in apps {
        if !APPS.iter().any(|(id, _)| *id == a.as_ref()) {
            return Err(Error::Invalid(format!("There is no app `{}`: use turaword or turappt.", a.as_ref())));
        }
    }
    Ok(APPS.iter().filter(|(id, _)| apps.iter().any(|a| a.as_ref() == *id)).map(|(id, _)| (*id).to_string()).collect())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn plain_http_only_reaches_this_computer() {
        for ok in [
            "http://127.0.0.1:8787",
            "http://localhost:8787/",
            "http://[::1]:8787",
            "https://accounts.example.com",
            "HTTPS://Accounts.Example.com/api/",
        ] {
            assert!(check_server(ok).is_ok(), "{ok}");
        }
        assert_eq!(check_server("HTTPS://Accounts.Example.com/api/").as_deref(), Ok("https://accounts.example.com/api"));
        for bad in [
            "http://accounts.example.com",
            "http://192.168.1.5:8787",
            "http://127.0.0.1.example.com",
            "ftp://localhost",
            "accounts.example.com",
            "https://user:pw@accounts.example.com",
            "https://accounts.example.com/?x=1",
            "https://",
        ] {
            assert!(check_server(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_environment_wins_over_the_setting() {
        assert_eq!(resolve_server("", None).as_deref(), Ok(DEFAULT_SERVER));
        assert_eq!(resolve_server("https://a.example", None).as_deref(), Ok("https://a.example"));
        assert_eq!(resolve_server("https://a.example", Some("https://b.example".into())).as_deref(), Ok("https://b.example"));
        assert_eq!(resolve_server("https://a.example", Some("  ".into())).as_deref(), Ok("https://a.example"));
        assert!(resolve_server("", Some("http://b.example".into())).is_err());
    }

    #[test]
    fn a_token_never_shows_in_debug_output() {
        let t = Token::new("very-secret-token");
        assert!(!format!("{t:?}").contains("very-secret"));
        let made = CreatedInvite {
            code: Zeroizing::new("TURA-SECRET".into()),
            invite: Invite {
                id: 1,
                label: String::new(),
                created_by: None,
                created_at: 0,
                expires_at: None,
                max_uses: 1,
                uses: 0,
                status: "active".into(),
            },
        };
        assert!(!format!("{made:?}").contains("SECRET"));
    }

    #[test]
    fn roles_and_apps_parse_from_new_and_older_servers() {
        let new = serde_json::from_str::<User>(
            r#"{"id":1,"email":"a@b.c","display_name":"A","is_admin":true,"role":"superadmin","apps":["turaword","turappt"]}"#,
        )
        .unwrap()
        .settled();
        assert_eq!(new.role, Role::Superadmin);
        assert!(new.is_admin);
        assert_eq!(new.apps, ["turaword", "turappt"]);
        // An older server: no role, no apps.
        let old = serde_json::from_str::<User>(r#"{"id":2,"email":"a@b.c","display_name":"A","is_admin":true}"#).unwrap().settled();
        assert_eq!(old.role, Role::Admin);
        assert!(old.apps.is_empty());
        // A role this client doesn't know is a regular user.
        let odd =
            serde_json::from_str::<AdminUser>(r#"{"id":3,"email":"a@b.c","display_name":"A","role":"owner","disabled":false}"#).unwrap().settled();
        assert_eq!(odd.role, Role::User);
        assert!(!odd.is_admin);
    }

    #[test]
    fn app_lists_are_checked_and_ordered() {
        assert_eq!(check_apps(&["turappt", "turaword", "turappt"]), Ok(vec!["turaword".to_string(), "turappt".to_string()]));
        assert_eq!(check_apps::<&str>(&[]), Ok(vec![]));
        assert!(check_apps(&["photoshop"]).is_err());
        assert_eq!(Role::parse("superadmin"), Some(Role::Superadmin));
        assert_eq!(Role::parse("root"), None);
        assert!(Role::Admin.is_admin() && !Role::User.is_admin());
    }
}
