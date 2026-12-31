//! TuraWord's account client.
//!
//! The app never talks to the database: it signs in through the account server
//! (`../accounts/server` in TuraOffice, `../docs/account-server.md`) over HTTPS (plain HTTP only to this
//! computer). This crate has:
//!
//! * [`check_server`]: the server address rules;
//! * [`Api`]: the server's API, over HTTP ([`HttpApi`]) or, for tests, in memory
//!   (`fake::FakeApi`, feature `test-support`);
//! * [`Vault`]: where the session is kept between runs: the operating system's keychain
//!   ([`KeychainVault`]) or memory ([`MemoryVault`]). The token, whose account it is and when the
//!   server last confirmed it ([`SessionRecord`]) are never written to a file or a log;
//! * [`access`]: the desktop app's sign-in rule (sign-in required, 7 days offline);
//! * [`documents`]: shared documents on the server (desktop over HTTP, browser over `fetch`);
//! * [`assist`]: the AI assistant through the server (consent, prepare, API-key requests), and
//!   `chatgpt` (desktop): signing in with one's own ChatGPT account and sending prepared requests
//!   from this computer.
//!
//! In the browser the account calls answer [`Error::Unavailable`] (the website signs people in);
//! the documents API goes through the page's `fetch` there.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

pub mod access;
pub mod assist;
pub mod canva;
#[cfg(not(target_arch = "wasm32"))]
pub mod chatgpt;
#[cfg(not(target_arch = "wasm32"))]
pub mod claude_desktop;
pub mod documents;
#[cfg(any(test, feature = "test-support"))]
pub mod fake;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_assist;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_canva;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_documents;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_grammar;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_templates;
pub mod grammar;
#[cfg(not(target_arch = "wasm32"))]
mod http;
#[cfg(not(target_arch = "wasm32"))]
mod keychain;
pub mod templates;

#[cfg(not(target_arch = "wasm32"))]
pub use http::HttpApi;
#[cfg(not(target_arch = "wasm32"))]
pub use keychain::KeychainVault;

pub use access::{Access, Blocked, Check, Decision, Refusal, SessionRecord, decide};

/// The server used when none is set: TuraOffice's.
pub const DEFAULT_SERVER: &str = "https://turaoffice.turacoz.com";
/// The environment variable that overrides the server address.
pub const SERVER_ENV: &str = "TURAWORD_ACCOUNT_SERVER";
/// [`SERVER_ENV`]'s name before the rename to TuraWord, still read when it is unset.
pub const LEGACY_SERVER_ENV: &str = "WORDCRAFT_ACCOUNT_SERVER";
/// The variable every TuraOffice app reads (TuraPPT too), used when neither of TuraWord's own is set.
pub const SHARED_SERVER_ENV: &str = "TURA_ACCOUNT_SERVER";
/// How long one request may take before it gives up.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// The shortest password the server accepts, in characters.
pub const MIN_PASSWORD_CHARS: usize = 8;

/// A signed-in user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: i64,
    pub email: String,
    pub display_name: String,
    #[serde(default)]
    pub initials: String,
    /// An administrator of the account server: may make invites and disable accounts.
    #[serde(default)]
    pub is_admin: bool,
    /// `user`, `admin` or `superadmin` (empty from a server that predates roles).
    #[serde(default)]
    pub role: String,
    /// The apps the account may use: `turaword`, `turappt`.
    #[serde(default)]
    pub apps: Vec<String>,
    /// The account is disabled (a server that says so; the TuraOffice server ends a disabled
    /// account's sessions instead).
    #[serde(default)]
    pub disabled: bool,
}

impl User {
    /// Whether the account may use the app `app` (an id such as [`APP_ID`]).
    pub fn may_use(&self, app: &str) -> bool {
        self.apps.iter().any(|a| a == app)
    }
}

/// The id this app gives the account server when it signs in.
pub const APP_ID: &str = "turaword";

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
    pub is_admin: bool,
    pub disabled: bool,
    /// Seconds since 1970 (UTC).
    pub created_at: i64,
    /// `user`, `admin` or `superadmin`.
    #[serde(default)]
    pub role: String,
    /// The apps the account may use.
    #[serde(default)]
    pub apps: Vec<String>,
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

/// The server's one answer to an invite code it can't use (the same words as the server's).
pub const BAD_INVITE: &str = "The invite code isn't valid. Check it, or ask for a new one.";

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
    /// The account may not use TuraWord (403 `no_app_access`); the server's message.
    NoAccess(String),
    /// The account is disabled (a sign-in with the right password answered 403); the server's message.
    Disabled(String),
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
            Error::NotSignedIn => f.write_str("You are not signed in, or the session has ended. Sign in again."),
            Error::NoAccess(_) => f.write_str(access::Blocked::NoAccess.message()),
            Error::Disabled(_) => f.write_str(access::Blocked::Disabled.message()),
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
    fn set_user_disabled(&self, token: &Token, id: i64, disabled: bool) -> Result<AdminUser, Error>;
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
    fn set_user_disabled(&self, _: &Token, _: i64, _: bool) -> Result<AdminUser, Error> {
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

/// Where the session is kept between runs, one per server address.
pub trait Vault: Send + Sync {
    fn get(&self, server: &str) -> Result<Option<SessionRecord>, String>;
    fn put(&self, server: &str, session: &SessionRecord) -> Result<(), String>;
    /// Already gone is success.
    fn remove(&self, server: &str) -> Result<(), String>;
}

/// Sessions in memory only: for tests, and for a run that should not stay signed in.
#[derive(Default)]
pub struct MemoryVault {
    tokens: Mutex<HashMap<String, SessionRecord>>,
}

impl MemoryVault {
    pub fn new() -> MemoryVault {
        MemoryVault::default()
    }
    /// How many tokens are held.
    pub fn len(&self) -> usize {
        self.tokens.lock().unwrap_or_else(PoisonError::into_inner).len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Vault for MemoryVault {
    fn get(&self, server: &str) -> Result<Option<SessionRecord>, String> {
        Ok(self.tokens.lock().unwrap_or_else(PoisonError::into_inner).get(server).cloned())
    }
    fn put(&self, server: &str, session: &SessionRecord) -> Result<(), String> {
        self.tokens.lock().unwrap_or_else(PoisonError::into_inner).insert(server.to_string(), session.clone());
        Ok(())
    }
    fn remove(&self, server: &str) -> Result<(), String> {
        self.tokens.lock().unwrap_or_else(PoisonError::into_inner).remove(server);
        Ok(())
    }
}

/// Whether `host` (a name or an address, IPv6 without brackets) is this computer.
fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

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
        return Err("Enter a server address like https://accounts.example.com".into());
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split_once(']').map(|(h, _)| h).ok_or_else(|| "Enter a server address like https://accounts.example.com".to_string())?,
        None => authority.rsplit_once(':').map_or(authority, |(h, port)| if port.chars().all(|c| c.is_ascii_digit()) { h } else { authority }),
    };
    if host.is_empty() {
        return Err("Enter a server address like https://accounts.example.com".into());
    }
    if scheme == "http" && !is_loopback_host(host) {
        return Err("Use https:// for an account server on another computer; plain http:// is only for this computer.".into());
    }
    Ok(format!("{scheme}://{}{}", authority.to_ascii_lowercase(), path.trim_end_matches('/')))
}

/// The server address the environment sets: [`SERVER_ENV`], else [`LEGACY_SERVER_ENV`], else
/// [`SHARED_SERVER_ENV`]. None in the browser.
pub fn server_env() -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        server_env_from(|k| std::env::var(k).ok())
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// [`server_env`] over `lookup` (the environment): the first of TuraWord's own variable, its former
/// name and the variable shared by every TuraOffice app that is set and not blank.
pub fn server_env_from(lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    [SERVER_ENV, LEGACY_SERVER_ENV, SHARED_SERVER_ENV].into_iter().find_map(|k| lookup(k).filter(|v| !v.trim().is_empty()))
}

/// The server to use: `TURAWORD_ACCOUNT_SERVER` when set (`env`), else the setting, else
/// [`DEFAULT_SERVER`].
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

#[cfg(test)]
mod tests {
    /// `TURA_ACCOUNT_SERVER` is the variable every TuraOffice app reads; TuraWord's own names win.
    #[test]
    fn the_shared_variable_sets_the_server_when_turawords_own_are_unset() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        assert_eq!(super::server_env_from(env(&[("TURA_ACCOUNT_SERVER", "https://shared.example")])).as_deref(), Some("https://shared.example"));
        let all = env(&[("TURA_ACCOUNT_SERVER", "https://shared.example"), ("WORDCRAFT_ACCOUNT_SERVER", "https://old.example")]);
        assert_eq!(super::server_env_from(all).as_deref(), Some("https://old.example"));
        let own = env(&[("TURA_ACCOUNT_SERVER", "https://shared.example"), ("TURAWORD_ACCOUNT_SERVER", "https://own.example")]);
        assert_eq!(super::server_env_from(own).as_deref(), Some("https://own.example"));
        assert_eq!(
            super::server_env_from(env(&[("TURAWORD_ACCOUNT_SERVER", "  "), ("TURA_ACCOUNT_SERVER", "https://shared.example")])).as_deref(),
            Some("https://shared.example")
        );
        assert_eq!(super::server_env_from(env(&[])), None);
    }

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
        assert!(resolve_server("", Some("http://b.example".into())).is_err());
    }

    #[test]
    fn a_token_never_shows_in_debug_output() {
        let t = Token::new("very-secret-token");
        assert!(!format!("{t:?}").contains("very-secret"));
    }
}
