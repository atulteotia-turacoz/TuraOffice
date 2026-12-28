//! Sign in with ChatGPT, with ChatGPT plan usage, for open-source and locally run apps, and the
//! Responses API calls made with the person's own token from their own computer.
//!
//! This follows OpenAI's guide for open-source apps
//! (<https://developers.openai.com/siwc/token-sharing-open-source>):
//!
//! - The system browser opens the authorization page; a listener on `127.0.0.1` (any free port,
//!   fixed path `/auth/callback`) takes the answer ([`loopback`]).
//! - PKCE with S256, a fresh `state` and OIDC `nonce` for every attempt ([`pkce`], [`authorize`]).
//! - The first sign-in registers the app with `client_id=dynamic_agent_client`, the app's name as
//!   `agent_name_hint` and this computer's stable `ext_agent_host_id`; the issued `oaiapp_…` client
//!   id comes back on the callback and is kept for later sign-ins ([`callback`]).
//! - The code is exchanged for tokens; the ID token's signature (RS256, OpenAI's JWKS), issuer,
//!   audience, expiry and nonce are checked, and the granted scope must include
//!   `chatgpt.tokens.use.direct` ([`token`], [`idtoken`]).
//! - Tokens are kept only on this computer, in a file only its owner may read (`0600` on Unix;
//!   inside the person's own profile folder on Windows), written atomically ([`store`]). They are
//!   never logged and never sent anywhere but OpenAI.
//! - Access tokens are refreshed shortly before they expire; the replacement refresh token is
//!   saved with them, and refreshes are serialised across processes.
//! - Sign out revokes the refresh token and clears the tokens, keeping the client id and host id.
//! - Requests go to `POST /v1/responses` with `"store": false, "stream": true`; the event stream is
//!   read to `response.completed` ([`responses`], [`sse`]).
//!
//! [`ChatGpt`] puts it together behind the [`Plan`] trait; with the `fake` feature,
//! [`fake::FakePlan`] stands in for tests.
//!
//! Desktop only: OpenAI requires partner approval for hosted web apps, and the browser can't run a
//! loopback listener.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod authorize;
pub mod callback;
mod client;
mod error;
#[cfg(feature = "fake")]
pub mod fake;
mod http;
pub mod idtoken;
pub mod loopback;
pub mod pkce;
pub mod responses;
pub mod sse;
pub mod store;
pub mod token;

#[cfg(test)]
mod testserver;

use std::sync::atomic::AtomicBool;

pub use client::{BrowserOpener, ChatGpt, Config};
pub use error::Error;
pub use responses::{Answer, Model, ResponseRequest, Turn};

/// OpenAI's issuer.
pub const ISSUER: &str = "https://auth.openai.com";
/// The resource the tokens are for.
pub const RESOURCE: &str = "https://api.openai.com/v1";
/// The scopes asked for: identity, then ChatGPT plan usage.
pub const SCOPES: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// The scope without which the plan can't be used.
pub const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
/// The client id of a first sign-in (dynamic registration). Never saved.
pub const DYNAMIC_CLIENT: &str = "dynamic_agent_client";
/// The loopback callback's path. Only the port may change between sign-ins.
pub const CALLBACK_PATH: &str = "/auth/callback";
/// Where people review and manage their ChatGPT plan usage.
pub const MANAGE_USAGE_URL: &str = "https://chatgpt.com/settings/usage";

/// The addresses used. [`Endpoints::default`] is OpenAI's; tests point them at a local server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub issuer: String,
    pub authorize: String,
    pub token: String,
    pub revoke: String,
    pub jwks: String,
    /// The API base, `https://api.openai.com/v1`.
    pub api: String,
}

impl Default for Endpoints {
    fn default() -> Endpoints {
        Endpoints {
            issuer: ISSUER.into(),
            authorize: "https://auth.openai.com/api/accounts/authorize".into(),
            token: "https://auth.openai.com/api/accounts/oauth/token".into(),
            revoke: "https://auth.openai.com/api/accounts/oauth/revoke".into(),
            jwks: "https://auth.openai.com/.well-known/jwks.json".into(),
            api: RESOURCE.into(),
        }
    }
}

impl Endpoints {
    /// Every address under `base` (a test server), with `base` as the issuer.
    pub fn under(base: &str) -> Endpoints {
        let base = base.trim_end_matches('/');
        Endpoints {
            issuer: base.into(),
            authorize: format!("{base}/api/accounts/authorize"),
            token: format!("{base}/api/accounts/oauth/token"),
            revoke: format!("{base}/api/accounts/oauth/revoke"),
            jwks: format!("{base}/.well-known/jwks.json"),
            api: format!("{base}/v1"),
        }
    }
}

/// The signed-in ChatGPT account, as the app shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    /// From the validated ID token (may be empty).
    pub email: String,
    /// The validated ID token's subject.
    pub subject: String,
    /// The issued client id (`oaiapp_…`).
    pub client_id: String,
    /// The grant includes `chatgpt.tokens.use.direct`.
    pub plan_usage: bool,
}

/// How a sign-in starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignInKind {
    /// With the registration saved on this computer when there is one, else a new registration.
    #[default]
    Continue,
    /// A new registration (another ChatGPT account or workspace).
    NewRegistration,
}

/// What signing out did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignedOut {
    /// OpenAI confirmed the session was ended. When `false` the tokens were still cleared here; the
    /// person can disconnect the app in ChatGPT's settings.
    pub revoked: bool,
}

/// ChatGPT plan usage as the apps use it: sign in and out, list models, ask.
pub trait Plan: Send + Sync {
    /// The account signed in on this computer, if any (tokens present).
    fn account(&self) -> Option<Account>;
    /// Signs in through the system browser. Blocks until the browser comes back, `cancel` is set or
    /// the attempt times out.
    fn sign_in(&self, kind: SignInKind, cancel: &AtomicBool) -> Result<Account, Error>;
    /// Ends the session at OpenAI and clears the tokens on this computer.
    fn sign_out(&self) -> Result<SignedOut, Error>;
    /// The models this account may use, in OpenAI's order (only those meant to be listed).
    fn models(&self) -> Result<Vec<Model>, Error>;
    /// Sends `request` and reads the answer's stream to its end. `on_text` gets each piece of text
    /// as it arrives. Setting `cancel` stops reading and closes the connection.
    fn respond(&self, request: &ResponseRequest, cancel: &AtomicBool, on_text: &mut dyn FnMut(&str)) -> Result<Answer, Error>;
}

/// Seconds since the Unix epoch, now.
pub(crate) fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
