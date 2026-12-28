//! The AI assistant through the TuraOffice server: `GET /v1/assist` says whether it is set up for
//! the signed-in account and with which providers, `POST /v1/assist` sends one request (improve,
//! paraphrase, summarize, translate, continue, meeting minutes, or a question) to the provider the
//! person's own key is saved for on the website. The apps never see or send a key.
//!
//! The requests travel over the documents API's [`Transport`], like grammar checks: the signed-in
//! account's bearer token on the desktop, the website's session cookie and CSRF token in the
//! browser. A reply can take minutes, so the request asks for the longer time allowance
//! ([`Request::slow`]) and callers run it off the window's thread.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde::Deserialize;
use serde_json::{Value, json};

use crate::documents::{Body, DocError, Method, Request, Response, Transport};

/// The most bytes of text, instruction and history one request sends; the server takes about 400 KB.
pub const MAX_REQUEST_BYTES: usize = 380_000;
/// The longest reply kept, in bytes.
pub const MAX_REPLY_BYTES: usize = 1 << 20;
/// The most history turns sent with a follow-up.
pub const MAX_HISTORY: usize = 40;
/// The app id sent with every request.
pub const APP: &str = "turaword";

/// The actions the server knows.
pub const ACTIONS: [&str; 14] = [
    "ask",
    "improve",
    "paraphrase",
    "shorten",
    "expand",
    "formal",
    "simple",
    "fluent",
    "summarize",
    "translate",
    "continue",
    "mom",
    "formula",
    "explain",
];

/// The providers the server can use.
pub const PROVIDERS: [&str; 2] = ["claude", "openai"];

/// Whether the person has a key saved, per provider.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct OwnKeys {
    #[serde(default)]
    pub claude: bool,
    #[serde(default)]
    pub openai: bool,
}

/// What `GET /v1/assist` says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Status {
    #[serde(default)]
    pub enabled: bool,
    /// The providers this account can use now, in the server's order.
    #[serde(default)]
    pub providers: Vec<String>,
    #[serde(default)]
    pub preferred: Option<String>,
    #[serde(default)]
    pub own_keys: OwnKeys,
    /// The organisation pays for a key everyone may use.
    #[serde(default)]
    pub org_key: bool,
    /// The short notice shown before the first request: where the text goes.
    #[serde(default)]
    pub notice: String,
}

impl Status {
    /// The providers that can answer: the server's list, keeping only names this client knows.
    pub fn usable(&self) -> Vec<String> {
        self.providers.iter().filter(|p| PROVIDERS.contains(&p.as_str())).cloned().collect()
    }
}

/// One turn of a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    /// `user` or `assistant`.
    pub role: String,
    pub content: String,
}

/// One request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ask {
    /// One of [`ACTIONS`].
    pub action: String,
    pub instruction: Option<String>,
    /// The selected text or context (may be empty).
    pub text: String,
    pub history: Vec<Turn>,
    /// `claude` or `openai`; `None`: the person's preferred one.
    pub provider: Option<String>,
    /// A BCP-47 tag (the language to translate into, or to answer in).
    pub language: Option<String>,
}

/// A reply.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Reply {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    /// The provider stopped before the reply was complete (its length limit).
    #[serde(default)]
    pub truncated: bool,
}

/// Why the assistant failed. The messages are English keys the window translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssistError {
    /// No session, or it ended (401).
    NotSignedIn,
    /// The organisation turned the assistant off, or the account may not use it (403).
    Disabled,
    /// The person saved no key for any provider (412).
    NoKey,
    /// The text is more than the server takes (413, or checked before sending).
    TooLarge,
    /// Too many requests for now (429).
    RateLimited,
    /// The provider failed or refused; its message, when the server gave one (502).
    Provider(String),
    /// No connection, or no answer in time.
    Offline,
    /// The server has no assistant (an older server: 404, 501, 503).
    Unavailable,
    /// The request is wrong (an unknown action or provider); what is wrong.
    Rejected(String),
    /// The server failed or answered something unexpected.
    Server(String),
}

impl std::fmt::Display for AssistError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AssistError::NotSignedIn => f.write_str("Sign in to your TuraOffice account to use the AI assistant."),
            AssistError::Disabled => f.write_str("The AI assistant is turned off for your account on the TuraOffice server."),
            AssistError::NoKey => f.write_str(
                "No AI key is saved for your account. Add your Claude or OpenAI key on your TuraOffice account page, in the AI assistant section.",
            ),
            AssistError::TooLarge => f.write_str("The text is too long for the AI assistant: select less text and try again."),
            AssistError::RateLimited => f.write_str("Too many AI requests for now. Try again in a minute."),
            AssistError::Provider(m) if m.is_empty() => f.write_str("The AI provider couldn't answer. Try again later."),
            AssistError::Provider(m) => write!(f, "The AI provider couldn't answer: {m}"),
            AssistError::Offline => f.write_str("Can't reach the TuraOffice server for the AI assistant."),
            AssistError::Unavailable => f.write_str("The TuraOffice server has no AI assistant yet."),
            AssistError::Rejected(m) | AssistError::Server(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for AssistError {}

impl AssistError {
    /// A short name for scripts: the server's codes where it has one (`no_key`, `assist_disabled`,
    /// `provider_error`), else `not_signed_in`, `too_large`, `rate_limited`, `offline`,
    /// `unavailable`, `rejected` or `server`.
    pub fn code(&self) -> &'static str {
        match self {
            AssistError::NotSignedIn => "not_signed_in",
            AssistError::Disabled => "assist_disabled",
            AssistError::NoKey => "no_key",
            AssistError::TooLarge => "too_large",
            AssistError::RateLimited => "rate_limited",
            AssistError::Provider(_) => "provider_error",
            AssistError::Offline => "offline",
            AssistError::Unavailable => "unavailable",
            AssistError::Rejected(_) => "rejected",
            AssistError::Server(_) => "server",
        }
    }
}

impl From<DocError> for AssistError {
    fn from(e: DocError) -> AssistError {
        match e {
            DocError::Offline(_) => AssistError::Offline,
            DocError::NotSignedIn => AssistError::NotSignedIn,
            DocError::Unavailable | DocError::NotFound => AssistError::Unavailable,
            DocError::Forbidden(_) => AssistError::Disabled,
            DocError::Rejected(m) => AssistError::Rejected(m),
            other => AssistError::Server(other.to_string()),
        }
    }
}

/// The error an answer that didn't succeed means.
fn failure(r: &Response) -> AssistError {
    let v = r.value();
    let code = v.get("error").and_then(Value::as_str).unwrap_or_default();
    let message = v.get("message").and_then(Value::as_str).map(|m| m.chars().take(500).collect::<String>());
    match (r.status, code) {
        (_, "no_key") | (412, _) => AssistError::NoKey,
        (_, "assist_disabled") => AssistError::Disabled,
        (401, _) => AssistError::NotSignedIn,
        // `no_app_access` or a refused CSRF token: the account, not the assistant.
        (403, _) => AssistError::Server(message.unwrap_or_else(|| "Your account can't use TuraWord on the TuraOffice server.".into())),
        (413, _) => AssistError::TooLarge,
        (429, _) => AssistError::RateLimited,
        (_, "provider_error") | (502, _) => AssistError::Provider(message.unwrap_or_default()),
        (404 | 501 | 503 | 504, _) => AssistError::Unavailable,
        (400 | 422, _) => AssistError::Rejected(message.unwrap_or_else(|| "The server refused the request.".into())),
        (status, _) => AssistError::Server(message.unwrap_or_else(|| format!("The server answered with status {status}."))),
    }
}

/// The body `ask` is sent as.
pub fn body(ask: &Ask) -> Value {
    let mut b = json!({"app": APP, "action": ask.action, "text": ask.text});
    if let Some(i) = ask.instruction.as_ref().filter(|i| !i.trim().is_empty()) {
        b["instruction"] = json!(i);
    }
    if !ask.history.is_empty() {
        let start = ask.history.len().saturating_sub(MAX_HISTORY);
        let turns: Vec<Value> = ask.history[start..].iter().map(|t| json!({"role": t.role, "content": t.content})).collect();
        b["history"] = Value::Array(turns);
    }
    if let Some(p) = &ask.provider {
        b["provider"] = json!(p);
    }
    if let Some(l) = &ask.language {
        b["language"] = json!(l);
    }
    b
}

/// Checks `ask` before it is sent: a known action and provider, a language code, and not too much text.
pub fn check(ask: &Ask) -> Result<(), AssistError> {
    if !ACTIONS.contains(&ask.action.as_str()) {
        return Err(AssistError::Rejected(format!("“{}” isn't an AI assistant action", ask.action)));
    }
    if let Some(p) = &ask.provider
        && !PROVIDERS.contains(&p.as_str())
    {
        return Err(AssistError::Rejected(format!("“{p}” isn't a provider: claude or openai")));
    }
    if let Some(l) = &ask.language
        && !crate::grammar::valid_language(l)
    {
        return Err(AssistError::Rejected(format!("“{l}” isn't a language code such as en-US")));
    }
    let size = ask.text.len()
        + ask.instruction.as_ref().map_or(0, String::len)
        + ask.history.iter().rev().take(MAX_HISTORY).map(|t| t.content.len()).sum::<usize>();
    if size > MAX_REQUEST_BYTES {
        return Err(AssistError::TooLarge);
    }
    let no_text = ask.text.trim().is_empty();
    if no_text && !matches!(ask.action.as_str(), "ask" | "translate" | "formula" | "explain") {
        return Err(AssistError::Rejected("Select some text first.".into()));
    }
    if ask.action == "translate" && ask.language.is_none() {
        return Err(AssistError::Rejected("Pick the language to translate into.".into()));
    }
    if ask.action == "formula" && ask.instruction.as_ref().is_none_or(|i| i.trim().is_empty()) {
        return Err(AssistError::Rejected("Say what the formula should do.".into()));
    }
    if ask.action == "ask" && ask.instruction.as_ref().is_none_or(|i| i.trim().is_empty()) && ask.text.trim().is_empty() {
        return Err(AssistError::Rejected("Type a question or instruction first.".into()));
    }
    Ok(())
}

/// The assistant API over a transport.
pub struct AssistClient<'a> {
    transport: &'a dyn Transport,
}

impl<'a> AssistClient<'a> {
    pub fn new(transport: &'a dyn Transport) -> AssistClient<'a> {
        AssistClient { transport }
    }

    async fn json(&self, request: Request) -> Result<Value, AssistError> {
        let r = self.transport.send(request).await?;
        if (200..300).contains(&r.status) { Ok(r.value()) } else { Err(failure(&r)) }
    }

    /// Whether the assistant is set up for this account, and with which providers.
    pub async fn status(&self) -> Result<Status, AssistError> {
        let v = self.json(Request::new(Method::Get, "/v1/assist".into())).await?;
        serde_json::from_value(v).map_err(|_| AssistError::Server("The server answered something unexpected.".into()))
    }

    /// Sends `ask` and waits for the reply.
    pub async fn run(&self, ask: &Ask) -> Result<Reply, AssistError> {
        check(ask)?;
        let request = Request::new(Method::Post, "/v1/assist".into()).body(Body::Json(body(ask))).slow();
        let v = self.json(request).await?;
        let mut reply: Reply = serde_json::from_value(v).map_err(|_| AssistError::Server("The server answered something unexpected.".into()))?;
        if reply.text.len() > MAX_REPLY_BYTES {
            let mut end = MAX_REPLY_BYTES;
            while !reply.text.is_char_boundary(end) {
                end -= 1;
            }
            reply.text.truncate(end);
            reply.truncated = true;
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests;
