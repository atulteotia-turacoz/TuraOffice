//! The AI assistant through the TuraOffice server: `GET /v1/assist` says whether it is set up for
//! the signed-in account, in which ways (`modes`), and whether the person agreed to the current data
//! notice; `POST /v1/assist/consent` records the agreement or its withdrawal. Nothing is sent before
//! the person agrees: the server refuses AI requests with 428 `consent_required` until then.
//!
//! Two ways of asking:
//! - `chatgpt_signin` (desktop): `POST /v1/assist/prepare` makes the server's checks and returns the
//!   prompt (`instructions`, `input`, `history`); the app then sends it to OpenAI itself with the
//!   person's own ChatGPT sign-in ([`crate::chatgpt`]). The server never sees that sign-in or the answer.
//! - `api_key` (when the administrator allows it): `POST /v1/assist` sends one request to the provider
//!   the person's own key is saved for on the website. The apps never see or send a key.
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

/// The providers the server can use with an API key (`POST /v1/assist`).
pub const PROVIDERS: [&str; 2] = ["claude", "openai"];
/// The provider name of the ChatGPT plan, used from this computer after `POST /v1/assist/prepare`.
pub const CHATGPT: &str = "chatgpt";
/// The `modes` value of signing in with one's own ChatGPT account (desktop apps).
pub const MODE_CHATGPT: &str = "chatgpt_signin";
/// The `modes` value of API keys saved on the website.
pub const MODE_API_KEY: &str = "api_key";
/// The `modes` value of working on the open document from Claude Desktop (the person's own Claude
/// plan, through the app's MCP server; `turaword-cli mcp --claude-desktop`).
pub const MODE_CLAUDE_DESKTOP: &str = "claude_desktop";

/// The person's agreement to the data notice, as the server keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Consent {
    /// Agreed to the current notice version.
    #[serde(default)]
    pub given: bool,
    /// The version last agreed to (may be an older one).
    #[serde(default)]
    pub version: Option<i64>,
    /// When, in Unix seconds.
    #[serde(default)]
    pub at: Option<i64>,
}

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
    /// The notice shown before the first request: what is sent, to whom, what is kept. Paragraphs
    /// are separated by blank lines.
    #[serde(default)]
    pub notice: String,
    /// Why the assistant is off: `server`, `organisation`, `account` or `no_apps`.
    #[serde(default)]
    pub disabled_reason: Option<String>,
    /// The ways the administrator allows (`chatgpt_signin`, `api_key`); empty when it is off.
    #[serde(default)]
    pub modes: Vec<String>,
    #[serde(default)]
    pub consent: Consent,
    /// The current notice's version, sent back when agreeing.
    #[serde(default)]
    pub notice_version: i64,
}

impl Status {
    /// The providers that can answer: the server's list, keeping only names this client knows.
    pub fn usable(&self) -> Vec<String> {
        self.providers.iter().filter(|p| PROVIDERS.contains(&p.as_str())).cloned().collect()
    }

    /// Signing in with one's own ChatGPT account is allowed.
    pub fn chatgpt_allowed(&self) -> bool {
        self.enabled && self.modes.iter().any(|m| m == MODE_CHATGPT)
    }

    /// Claude Desktop may work on the open document (the administrator allows `claude_desktop`).
    pub fn claude_desktop_allowed(&self) -> bool {
        self.enabled && self.modes.iter().any(|m| m == MODE_CLAUDE_DESKTOP)
    }

    /// The server can ask a provider itself (API keys): it lists the providers it can use now.
    pub fn api_key_allowed(&self) -> bool {
        self.enabled && !self.usable().is_empty()
    }

    /// The person agreed to the current notice: the server says so, and the version agreed to is the
    /// notice's version now (`notice_version`), so a new notice asks again even before the server's
    /// own `given` catches up.
    pub fn consented(&self) -> bool {
        self.consent.given && (self.notice_version == 0 || self.consent.version.is_none_or(|v| v == self.notice_version))
    }

    /// The notice's paragraphs.
    pub fn notice_paragraphs(&self) -> Vec<&str> {
        self.notice.split("\n\n").map(str::trim).filter(|p| !p.is_empty()).collect()
    }
}

/// What `POST /v1/assist/prepare` gives: the prompt to send to OpenAI from this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prepared {
    /// Sent as the Responses API's `instructions`.
    pub instructions: String,
    /// The new user turn (the selected text in `<document_text>` and the instruction).
    pub input: String,
    /// The earlier turns, in order.
    pub history: Vec<Turn>,
    pub notice_version: i64,
    /// The most UTF-8 bytes of text the server takes.
    pub max_chars: usize,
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
    /// `claude` or `openai` (the server asks, with an API key), `chatgpt` (prepared by the server, sent
    /// from this computer); `None`: the person's preferred API-key provider.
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
    /// The administrator turned the assistant off, for everyone or this account (403
    /// `assist_disabled`); the server's message, when it gave one.
    Disabled(String),
    /// The person hasn't agreed to the current data notice (428 `consent_required`, or 409
    /// `notice_changed` when agreeing to a notice that has since changed).
    ConsentRequired,
    /// The administrator doesn't allow this way of asking (403 `mode_not_allowed`); the server's message.
    ModeNotAllowed(String),
    /// ChatGPT (with the person's own sign-in) failed: the code (`subscription_sharing_usage_limit_exceeded`,
    /// `invalid_grant`, …) and the message.
    Plan { code: String, message: String },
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
            AssistError::Disabled(m) if m.is_empty() => f.write_str("The AI assistant is turned off by your administrator."),
            AssistError::Disabled(m) => write!(f, "The AI assistant is turned off by your administrator. {m}"),
            AssistError::ConsentRequired => {
                f.write_str("Read the AI assistant's notice and agree to it before using the assistant. Nothing is sent until you agree.")
            }
            AssistError::ModeNotAllowed(m) if m.is_empty() => f.write_str("Your administrator doesn't allow this way of using the AI assistant."),
            AssistError::ModeNotAllowed(m) => f.write_str(m),
            AssistError::Plan { message, .. } => f.write_str(message),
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
    /// `consent_required`, `mode_not_allowed`, `provider_error`), ChatGPT's for the plan
    /// (`subscription_sharing_usage_limit_exceeded`, `invalid_grant`, …), else `not_signed_in`,
    /// `too_large`, `rate_limited`, `offline`, `unavailable`, `rejected` or `server`.
    pub fn code(&self) -> &'static str {
        match self {
            AssistError::NotSignedIn => "not_signed_in",
            AssistError::Disabled(_) => "assist_disabled",
            AssistError::ConsentRequired => "consent_required",
            AssistError::ModeNotAllowed(_) => "mode_not_allowed",
            AssistError::Plan { code, .. } => known_plan_code(code),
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
            DocError::Forbidden(m) => AssistError::Disabled(m),
            DocError::Rejected(m) => AssistError::Rejected(m),
            other => AssistError::Server(other.to_string()),
        }
    }
}

/// The codes a ChatGPT failure can carry, as `'static` names (others are `chatgpt_error`).
fn known_plan_code(code: &str) -> &'static str {
    const CODES: [&str; 22] = [
        "cancelled",
        "timed_out",
        "access_denied",
        "state_mismatch",
        "registration_incomplete",
        "client_mismatch",
        "plan_not_allowed",
        "id_token_invalid",
        "chatgpt_not_signed_in",
        "invalid_grant",
        "invalid_client",
        "subscription_sharing_usage_limit_exceeded",
        "subscription_sharing_user_not_eligible",
        "subscription_sharing_route_not_supported",
        "subscription_sharing_unsupported_capability",
        "unauthorized",
        "temporarily_unavailable",
        "incomplete",
        "no_completion",
        "network",
        "storage",
        "protocol",
    ];
    CODES.iter().find(|c| **c == code).copied().unwrap_or("chatgpt_error")
}

#[cfg(not(target_arch = "wasm32"))]
impl From<craft_chatgpt_signin::Error> for AssistError {
    fn from(e: craft_chatgpt_signin::Error) -> AssistError {
        AssistError::Plan { code: e.code().to_string(), message: e.to_string() }
    }
}

/// The error an answer that didn't succeed means.
fn failure(r: &Response) -> AssistError {
    let v = r.value();
    let code = v.get("error").and_then(Value::as_str).unwrap_or_default();
    let message = v.get("message").and_then(Value::as_str).map(|m| m.chars().take(500).collect::<String>());
    match (r.status, code) {
        (_, "no_key") | (412, _) => AssistError::NoKey,
        (_, "assist_disabled") => AssistError::Disabled(message.unwrap_or_default()),
        (_, "consent_required" | "notice_changed") | (428, _) => AssistError::ConsentRequired,
        (_, "mode_not_allowed") => AssistError::ModeNotAllowed(message.unwrap_or_default()),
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
        && p != CHATGPT
    {
        return Err(AssistError::Rejected(format!("“{p}” isn't a provider: chatgpt, claude or openai")));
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

    /// Agrees to notice `version` (`accept`), or withdraws (`accept == false`). Answers with the
    /// status as it is now. A notice that changed since it was shown answers
    /// [`AssistError::ConsentRequired`]: show the new one.
    pub async fn consent(&self, accept: bool, version: i64) -> Result<Status, AssistError> {
        let body = if accept { json!({"accept": true, "version": version}) } else { json!({"accept": false}) };
        let v = self.json(Request::new(Method::Post, "/v1/assist/consent".into()).body(Body::Json(body))).await?;
        serde_json::from_value(v).map_err(|_| AssistError::Server("The server answered something unexpected.".into()))
    }

    /// The server's checks of `ask` and the prompt to send to OpenAI from this computer (the
    /// `chatgpt_signin` way). The provider isn't sent: the server only builds the prompt.
    pub async fn prepare(&self, ask: &Ask) -> Result<Prepared, AssistError> {
        check(ask)?;
        let mut b = body(ask);
        if let Some(o) = b.as_object_mut() {
            o.remove("provider");
        }
        let v = self.json(Request::new(Method::Post, "/v1/assist/prepare".into()).body(Body::Json(b))).await?;
        let unexpected = || AssistError::Server("The server answered something unexpected.".into());
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        let history = v
            .get("history")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|t| Turn {
                role: t.get("role").and_then(Value::as_str).unwrap_or("user").to_string(),
                content: t.get("content").and_then(Value::as_str).unwrap_or_default().to_string(),
            })
            .collect();
        Ok(Prepared {
            instructions: s("instructions").ok_or_else(unexpected)?,
            input: s("input").ok_or_else(unexpected)?,
            history,
            notice_version: v.get("notice_version").and_then(Value::as_i64).unwrap_or_default(),
            max_chars: v.get("max_chars").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()).unwrap_or(MAX_REQUEST_BYTES),
        })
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
