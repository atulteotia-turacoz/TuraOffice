//! The AI assistant through the TuraOffice server (`docs/ai-assistant.md`).
//!
//! - `GET /v1/assist` says whether it may be used, in which modes (`chatgpt_signin`: the person's
//!   own ChatGPT sign-in in the desktop app; `api_key`: keys saved on the website), and whether the
//!   person agreed to the current data notice.
//! - `POST /v1/assist/consent` records the person's agreement to the notice, or its withdrawal.
//!   Every AI request is refused with 428 `consent_required` until then.
//! - `POST /v1/assist/prepare` runs the server's checks (organisation and account switches,
//!   consent, sizes, rate limit) and gives the prompt, which the desktop app sends to OpenAI itself
//!   with the person's own ChatGPT token ([`crate::chatgpt`]). The server never sees the token or
//!   the answer.
//! - `POST /v1/assist` runs one action with a provider key saved on the website (when the
//!   administrator allows API keys). The apps never hold or send a provider key.
//!
//! The calls go through the same [`Transport`] as shared documents and grammar checks: the
//! signed-in account's bearer token on the desktop, the website's session in the browser, an
//! in-memory server in tests (`fake_assist::FakeAssist`). An answer can take up to about two
//! minutes, so callers run it off the UI thread. Text is never logged.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Error;
use crate::docs::{Method, Request, Transport};

/// The longest `text` the server takes, in bytes (it answers 413 `too_large` above).
pub const MAX_TEXT_BYTES: usize = 400_000;
/// The largest request body the server takes, in bytes.
pub const MAX_BODY_BYTES: usize = 960 * 1024;
/// The most chat turns sent back with a follow-up question (the server's limit).
pub const MAX_HISTORY: usize = 40;
/// The actions the server refuses without text.
pub const NEEDS_TEXT: [&str; 10] = ["improve", "paraphrase", "shorten", "expand", "formal", "simple", "fluent", "summarize", "continue", "mom"];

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

/// The providers the server can call with a saved API key: (id, the name shown).
pub const PROVIDERS: [(&str, &str); 2] = [("claude", "Claude"), ("openai", "OpenAI")];

/// The choice that sends requests with the person's own ChatGPT sign-in from this computer.
pub const CHATGPT: &str = "chatgpt";
/// The mode for the person's own ChatGPT sign-in (desktop only).
pub const MODE_CHATGPT: &str = "chatgpt_signin";
/// The mode for API keys saved on the website.
pub const MODE_API_KEY: &str = "api_key";
/// The mode that lets Claude Desktop, signed in with the person's own Claude plan, work on the
/// open document through the app's MCP server (`turappt-cli mcp --claude-desktop`).
pub const MODE_CLAUDE_DESKTOP: &str = "claude_desktop";
/// Where people review and manage their ChatGPT plan usage.
pub const MANAGE_USAGE_URL: &str = "https://chatgpt.com/settings/usage";
/// The ChatGPT usage-limit code.
pub const USAGE_LIMIT: &str = "subscription_sharing_usage_limit_exceeded";

/// Whether `action` is one the server knows.
pub fn known_action(action: &str) -> bool {
    ACTIONS.contains(&action)
}

/// Whether `provider` is one the server can call with an API key.
pub fn known_provider(provider: &str) -> bool {
    PROVIDERS.iter().any(|(id, _)| *id == provider)
}

/// Whether `choice` is a provider the pane offers: [`CHATGPT`] or one of [`PROVIDERS`].
pub fn known_choice(choice: &str) -> bool {
    choice == CHATGPT || known_provider(choice)
}

/// Which providers have a key saved.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnKeys {
    #[serde(default)]
    pub claude: bool,
    #[serde(default)]
    pub openai: bool,
}

/// The person's agreement to the data notice, as the server keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consent {
    /// Agreed to the current notice version.
    #[serde(default)]
    pub given: bool,
    /// The version agreed to, if any (maybe an older one).
    #[serde(default)]
    pub version: Option<i64>,
    /// When, in Unix seconds.
    #[serde(default)]
    pub at: Option<i64>,
}

/// `GET /v1/assist`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssistStatus {
    /// The server, the organisation and the account let this person use the assistant.
    #[serde(default)]
    pub enabled: bool,
    /// Why not: `server`, `organisation`, `account` or `no_apps`.
    #[serde(default)]
    pub disabled_reason: Option<String>,
    /// The ways allowed: [`MODE_CHATGPT`], [`MODE_API_KEY`] (empty when turned off).
    #[serde(default)]
    pub modes: Vec<String>,
    /// The providers the server offers.
    #[serde(default)]
    pub providers: Vec<String>,
    /// The provider the user picked on the website, if any.
    #[serde(default)]
    pub preferred: Option<String>,
    #[serde(default)]
    pub own_keys: OwnKeys,
    /// The organisation has a key of its own.
    #[serde(default)]
    pub org_key: bool,
    /// The person's agreement to the notice.
    #[serde(default)]
    pub consent: Consent,
    /// The notice's current version (agreeing sends it back).
    #[serde(default)]
    pub notice_version: i64,
    /// The data notice, paragraphs separated by blank lines.
    #[serde(default)]
    pub notice: String,
}

impl AssistStatus {
    /// Whether the person agreed to the current notice.
    pub fn consented(&self) -> bool {
        self.consent.given
    }

    /// Whether signing in with ChatGPT is allowed.
    pub fn chatgpt_allowed(&self) -> bool {
        self.modes.iter().any(|m| m == MODE_CHATGPT)
    }

    /// Whether Claude Desktop may work on the open document ([`MODE_CLAUDE_DESKTOP`]).
    pub fn claude_desktop_allowed(&self) -> bool {
        self.modes.iter().any(|m| m == MODE_CLAUDE_DESKTOP)
    }

    /// The API-key providers the server can call now (in its order).
    pub fn key_providers(&self) -> Vec<String> {
        self.providers.iter().filter(|p| known_provider(p)).cloned().collect()
    }

    /// The notice's paragraphs.
    pub fn notice_paragraphs(&self) -> Vec<&str> {
        self.notice.split("\n\n").map(str::trim).filter(|p| !p.is_empty()).collect()
    }

    /// Whether a request can have a key to use: one of the user's own, or the organisation's.
    pub fn has_key(&self) -> bool {
        self.org_key || self.own_keys.claude || self.own_keys.openai
    }

    /// Whether `provider` has a key: the user's own, or the organisation's.
    pub fn has_key_for(&self, provider: &str) -> bool {
        self.org_key
            || match provider {
                "claude" => self.own_keys.claude,
                "openai" => self.own_keys.openai,
                _ => false,
            }
    }
}

/// One chat turn sent back with a follow-up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    /// `user` or `assistant`.
    pub role: String,
    pub content: String,
}

/// `POST /v1/assist` body.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssistRequest {
    pub app: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction: Option<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<Turn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

impl AssistRequest {
    /// A request from TuraPPT for `action` on `text`.
    pub fn new(action: &str, text: &str) -> AssistRequest {
        AssistRequest { app: crate::APP.into(), action: action.into(), text: text.into(), ..AssistRequest::default() }
    }
}

/// `POST /v1/assist` answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssistReply {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    /// The provider stopped before the end of its answer.
    #[serde(default)]
    pub truncated: bool,
}

/// `POST /v1/assist/prepare` answer: what the desktop app sends to OpenAI with the person's own
/// ChatGPT sign-in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prepared {
    /// The Responses API's `instructions`.
    #[serde(default)]
    pub instructions: String,
    /// The new user turn (the request and the text).
    #[serde(default)]
    pub input: String,
    /// The earlier turns, sent before `input`.
    #[serde(default)]
    pub history: Vec<Turn>,
    #[serde(default)]
    pub notice_version: i64,
    /// The most UTF-8 bytes of text the server takes.
    #[serde(default)]
    pub max_chars: usize,
}

/// Why the assistant didn't answer. The messages are English keys the UI translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssistError {
    /// The server couldn't be reached or didn't answer.
    Offline,
    /// No session, or it ended (`401`).
    SignedOut,
    /// The assistant is turned off for this account (`403 assist_disabled`), or the account may not
    /// use the apps; the server's own message (may be empty).
    Disabled(String),
    /// The person hasn't agreed to the current data notice (`428 consent_required`, or `409
    /// notice_changed` when agreeing to an older one); the current notice version.
    ConsentRequired(i64),
    /// The administrator doesn't allow this way of using the assistant (`403 mode_not_allowed`); the
    /// server's message.
    ModeNotAllowed(String),
    /// The user saved no provider key (`412 no_key`).
    NoKey,
    /// The text is too large for one request (`413`).
    TooLarge,
    /// Too many requests (`429`).
    RateLimited,
    /// The provider failed (`502 provider_error`); its message.
    Provider(String),
    /// ChatGPT (the person's own sign-in) failed: the sign-in crate's code and message
    /// (`subscription_sharing_usage_limit_exceeded`, `invalid_grant`…).
    Plan { code: String, message: String },
    /// The server refused the request (`400`); its message.
    Rejected(String),
    /// The server failed or answered something unexpected.
    Server(String),
}

/// The admin-off message.
pub const TURNED_OFF: &str = "The AI assistant is turned off by your administrator.";
/// The consent-required message.
pub const AGREE_FIRST: &str = "Read the AI assistant's notice and agree to it before using the assistant.";

impl std::fmt::Display for AssistError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AssistError::Offline => f.write_str("The AI assistant can't reach the TuraOffice server. Check your connection and try again."),
            AssistError::SignedOut => f.write_str("Sign in to TuraOffice to use the AI assistant."),
            AssistError::Disabled(_) => f.write_str(TURNED_OFF),
            AssistError::ConsentRequired(_) => f.write_str(AGREE_FIRST),
            AssistError::ModeNotAllowed(m) if !m.is_empty() => f.write_str(m),
            AssistError::ModeNotAllowed(_) => f.write_str("Your administrator doesn't allow this way of using the AI assistant."),
            AssistError::NoKey => f.write_str(
                "Add your Claude or OpenAI key on the TuraOffice website (Account › AI assistant) to use the AI assistant. TuraPPT never stores keys.",
            ),
            AssistError::TooLarge => f.write_str("The text is too long for the AI assistant. Select less text and try again."),
            AssistError::RateLimited => f.write_str("Too many AI requests. Wait a minute and try again."),
            AssistError::Provider(m) => {
                if m.is_empty() {
                    f.write_str("The AI provider didn't answer. Try again later.")
                } else {
                    write!(f, "The AI provider didn't answer: {m}")
                }
            }
            AssistError::Plan { message, .. } => f.write_str(message),
            AssistError::Rejected(m) | AssistError::Server(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for AssistError {}

impl AssistError {
    /// A short name for automation: `offline`, `signedOut`, `assist_disabled`, `consent_required`,
    /// `mode_not_allowed`, `no_key`, `tooLarge`, `rateLimited`, `provider_error`, `rejected`,
    /// `server`, or a ChatGPT code (`subscription_sharing_usage_limit_exceeded`,
    /// `subscription_sharing_user_not_eligible`, `invalid_grant`, `chatgpt_not_signed_in`…).
    pub fn kind(&self) -> &str {
        match self {
            AssistError::Offline => "offline",
            AssistError::SignedOut => "signedOut",
            AssistError::Disabled(_) => "assist_disabled",
            AssistError::ConsentRequired(_) => "consent_required",
            AssistError::ModeNotAllowed(_) => "mode_not_allowed",
            AssistError::NoKey => "no_key",
            AssistError::TooLarge => "tooLarge",
            AssistError::RateLimited => "rateLimited",
            AssistError::Provider(_) => "provider_error",
            AssistError::Plan { code, .. } => code,
            AssistError::Rejected(_) => "rejected",
            AssistError::Server(_) => "server",
        }
    }

    /// The server's own words, when it said more than the message (why the assistant is off).
    pub fn detail(&self) -> Option<&str> {
        match self {
            AssistError::Disabled(m) if !m.is_empty() && m != TURNED_OFF => Some(m),
            _ => None,
        }
    }

    fn of_transport(e: Error) -> AssistError {
        match e {
            Error::Unreachable(_) | Error::Timeout => AssistError::Offline,
            Error::NotSignedIn | Error::Unavailable => AssistError::SignedOut,
            Error::NoAppAccess => AssistError::Disabled(String::new()),
            other => AssistError::Server(other.to_string()),
        }
    }
}

const UNEXPECTED: &str = "The TuraOffice server answered something unexpected.";

/// The error an answer means, or `None` for a success.
fn error_of(status: u16, v: &Value) -> Option<AssistError> {
    let message = || v.get("message").or_else(|| v.get("error")).and_then(Value::as_str).unwrap_or_default().to_string();
    let code = v.get("error").or_else(|| v.get("code")).and_then(Value::as_str).unwrap_or_default();
    let version = || v.get("notice_version").and_then(Value::as_i64).unwrap_or_default();
    Some(match status {
        200..=299 => return None,
        401 => AssistError::SignedOut,
        403 if code == "forbidden" => {
            AssistError::Rejected(if message().is_empty() { "The TuraOffice server refused the AI request.".into() } else { message() })
        }
        403 if code == "mode_not_allowed" => AssistError::ModeNotAllowed(v.get("message").and_then(Value::as_str).unwrap_or_default().into()),
        403 => AssistError::Disabled(v.get("message").and_then(Value::as_str).unwrap_or_default().into()),
        428 => AssistError::ConsentRequired(version()),
        409 if code == "notice_changed" => AssistError::ConsentRequired(version()),
        412 => AssistError::NoKey,
        413 => AssistError::TooLarge,
        429 => AssistError::RateLimited,
        502 => AssistError::Provider(if code == "provider_error" {
            v.get("message").and_then(Value::as_str).unwrap_or_default().to_string()
        } else {
            message()
        }),
        400..=499 => {
            let m = message();
            AssistError::Rejected(if m.is_empty() { "The TuraOffice server refused the AI request.".into() } else { m })
        }
        _ => {
            let m = message();
            AssistError::Server(if m.is_empty() { format!("The TuraOffice server answered with status {status}.") } else { m })
        }
    })
}

/// History as the server takes it: at most [`MAX_HISTORY`] turns of `user` and `assistant` in
/// turn, starting with a question and ending with an answer (the newest turns are kept).
fn settled_history(turns: Vec<Turn>) -> Vec<Turn> {
    let mut out: Vec<Turn> = Vec::new();
    for t in turns.into_iter().filter(|t| (t.role == "user" || t.role == "assistant") && !t.content.trim().is_empty()) {
        if out.last().is_some_and(|l| l.role == t.role) {
            // Two in a row: the newer one wins.
            out.pop();
        }
        if out.is_empty() && t.role != "user" {
            continue;
        }
        out.push(t);
    }
    if out.last().is_some_and(|l| l.role == "user") {
        out.pop();
    }
    while out.len() > MAX_HISTORY || out.first().is_some_and(|f| f.role != "user") {
        out.remove(0);
    }
    out
}

/// The assistant API over a [`Transport`].
#[derive(Clone)]
pub struct Assist {
    transport: Arc<dyn Transport>,
}

impl Assist {
    pub fn new(transport: Arc<dyn Transport>) -> Assist {
        Assist { transport }
    }

    async fn value(&self, request: Request) -> Result<Value, AssistError> {
        let r = self.transport.send(request).await.map_err(AssistError::of_transport)?;
        let v = r.value();
        match error_of(r.status, &v) {
            Some(e) => Err(e),
            None => Ok(v),
        }
    }

    /// `GET /v1/assist`.
    pub async fn status(&self) -> Result<AssistStatus, AssistError> {
        let v = self.value(Request::new(Method::Get, "/v1/assist")).await?;
        serde_json::from_value(v).map_err(|_| AssistError::Server(UNEXPECTED.into()))
    }

    /// The checks before sending, and the body (an unknown action is refused, an unknown provider
    /// dropped, history cut to the last [`MAX_HISTORY`] turns).
    fn body(mut request: AssistRequest) -> Result<Value, AssistError> {
        if !known_action(&request.action) {
            return Err(AssistError::Rejected(format!("The AI assistant has no action “{}”.", request.action)));
        }
        if request.provider.as_deref().is_some_and(|p| !known_provider(p)) {
            request.provider = None;
        }
        if NEEDS_TEXT.contains(&request.action.as_str()) && request.text.trim().is_empty() {
            return Err(AssistError::Rejected("Select some text for the AI assistant first.".into()));
        }
        if request.action == "translate" && request.language.as_deref().is_none_or(|l| l.trim().is_empty()) {
            return Err(AssistError::Rejected("Choose the language to translate into.".into()));
        }
        if request.action == "formula" && request.instruction.as_deref().is_none_or(|i| i.trim().is_empty()) {
            return Err(AssistError::Rejected("Describe the formula you need.".into()));
        }
        request.history = settled_history(std::mem::take(&mut request.history));
        if request.text.len() > MAX_TEXT_BYTES {
            return Err(AssistError::TooLarge);
        }
        let body = serde_json::to_value(&request).unwrap_or_else(|_| json!({}));
        if body.to_string().len() > MAX_BODY_BYTES {
            return Err(AssistError::TooLarge);
        }
        Ok(body)
    }

    /// `POST /v1/assist`: runs `request` with a provider key saved on the website.
    pub async fn run(&self, request: AssistRequest) -> Result<AssistReply, AssistError> {
        let body = Self::body(request)?;
        let mut req = Request::new(Method::Post, "/v1/assist").json(&body);
        // Up to about two minutes: the long timeout.
        req.large = true;
        let v = self.value(req).await?;
        let reply: AssistReply = serde_json::from_value(v).map_err(|_| AssistError::Server(UNEXPECTED.into()))?;
        Ok(reply)
    }

    /// `POST /v1/assist/prepare`: the server's checks for `request` and the prompt to send to
    /// OpenAI with the person's own ChatGPT sign-in (no provider is named).
    pub async fn prepare(&self, mut request: AssistRequest) -> Result<Prepared, AssistError> {
        request.provider = None;
        let body = Self::body(request)?;
        let v = self.value(Request::new(Method::Post, "/v1/assist/prepare").json(&body)).await?;
        let p: Prepared = serde_json::from_value(v).map_err(|_| AssistError::Server(UNEXPECTED.into()))?;
        if p.input.is_empty() {
            return Err(AssistError::Server(UNEXPECTED.into()));
        }
        Ok(p)
    }

    /// `POST /v1/assist/consent`: agrees to notice `version` (`accept`), or withdraws. The server
    /// answers with the new status; `ConsentRequired` when the notice changed since it was shown.
    pub async fn consent(&self, accept: bool, version: i64) -> Result<AssistStatus, AssistError> {
        let body = if accept { json!({"accept": true, "version": version}) } else { json!({"accept": false}) };
        let v = self.value(Request::new(Method::Post, "/v1/assist/consent").json(&body)).await?;
        serde_json::from_value(v).map_err(|_| AssistError::Server(UNEXPECTED.into()))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::docs::block_on;
    use crate::fake_assist::FakeAssist;

    #[test]
    fn a_run_sends_the_contract_body_and_reads_the_reply() {
        let fake = FakeAssist::new();
        fake.reply_with("improve", "Better text.");
        let assist = Assist::new(Arc::new(fake.clone()));
        let mut req = AssistRequest::new("improve", "bad text");
        req.provider = Some("claude".into());
        req.language = Some("en-GB".into());
        let r = block_on(assist.run(req)).unwrap();
        assert_eq!(r.text, "Better text.");
        assert_eq!(r.provider, "claude");
        let sent = fake.requests();
        assert_eq!(sent.len(), 1);
        assert_eq!((sent[0].method, sent[0].path.as_str()), (Method::Post, "/v1/assist"));
        assert!(sent[0].large, "long answers use the long timeout");
        let body: Value = serde_json::from_slice(sent[0].body.as_deref().unwrap()).unwrap();
        assert_eq!(body, json!({"app": "turappt", "action": "improve", "text": "bad text", "provider": "claude", "language": "en-GB"}));
    }

    #[test]
    fn status_reads_providers_keys_and_notice() {
        let fake = FakeAssist::new();
        let assist = Assist::new(Arc::new(fake.clone()));
        let s = block_on(assist.status()).unwrap();
        assert!(s.enabled && s.has_key() && s.has_key_for("claude") && !s.has_key_for("openai"));
        assert_eq!(s.providers, vec!["claude".to_string(), "openai".to_string()]);
        assert!(!s.notice.is_empty());
    }

    #[test]
    fn errors_map_to_the_contract_codes() {
        let fake = FakeAssist::new();
        let assist = Assist::new(Arc::new(fake.clone()));
        let run = || block_on(assist.run(AssistRequest::new("summarize", "x")));
        for (status, code, kind) in [
            (403, "assist_disabled", "assist_disabled"),
            (403, "no_app_access", "assist_disabled"),
            (403, "forbidden", "rejected"),
            (412, "no_key", "no_key"),
            (413, "too_large", "tooLarge"),
            (429, "rate_limited", "rateLimited"),
            (502, "provider_error", "provider_error"),
            (401, "not_signed_in", "signedOut"),
            (403, "mode_not_allowed", "mode_not_allowed"),
            (428, "consent_required", "consent_required"),
            (500, "boom", "server"),
        ] {
            fake.fail_with(Some((status, code)));
            assert_eq!(run().unwrap_err().kind(), kind, "{status}");
        }
        fake.fail_with(None);
        fake.set_down(true);
        assert_eq!(run().unwrap_err(), AssistError::Offline);
        assert!(AssistError::NoKey.to_string().contains("key"));
    }

    #[test]
    fn bad_input_is_refused_or_fixed_before_sending() {
        let fake = FakeAssist::new();
        let assist = Assist::new(Arc::new(fake.clone()));
        assert_eq!(block_on(assist.run(AssistRequest::new("dance", "x"))).unwrap_err().kind(), "rejected");
        assert_eq!(block_on(assist.run(AssistRequest::new("ask", &"x".repeat(MAX_TEXT_BYTES + 1)))).unwrap_err(), AssistError::TooLarge);
        assert_eq!(block_on(assist.run(AssistRequest::new("improve", " "))).unwrap_err().kind(), "rejected");
        assert_eq!(block_on(assist.run(AssistRequest::new("translate", "x"))).unwrap_err().kind(), "rejected");
        assert!(fake.requests().is_empty());
        let mut req = AssistRequest::new("ask", "x");
        req.provider = Some("mystery".into());
        let role = |i: usize| if i.is_multiple_of(2) { "user" } else { "assistant" };
        req.history = (0..51).map(|i| Turn { role: role(i).into(), content: i.to_string() }).collect();
        block_on(assist.run(req)).unwrap();
        let body: Value = serde_json::from_slice(fake.requests()[0].body.as_deref().unwrap()).unwrap();
        assert!(body.get("provider").is_none());
        assert_eq!(body["history"].as_array().unwrap().len(), MAX_HISTORY);
        assert_eq!(body["history"][0]["content"], "10", "the oldest turns go; the trailing question too");
        assert_eq!(body["history"][0]["role"], "user");
        assert_eq!(body["history"][MAX_HISTORY - 1]["role"], "assistant");
    }

    #[test]
    fn status_reads_modes_consent_and_notice_paragraphs() {
        let fake = FakeAssist::new();
        fake.set_modes(&["chatgpt_signin"]);
        fake.set_consent(false);
        let assist = Assist::new(Arc::new(fake.clone()));
        let s = block_on(assist.status()).unwrap();
        assert!(s.chatgpt_allowed() && !s.consented());
        assert!(s.key_providers().is_empty(), "no API keys without the api_key mode");
        assert_eq!(s.notice_version, 1);
        assert_eq!(s.notice_paragraphs().len(), 2);
        fake.set_enabled(false);
        let s = block_on(assist.status()).unwrap();
        assert!(s.modes.is_empty() && s.disabled_reason.as_deref() == Some("organisation"));
    }

    #[test]
    fn consent_is_recorded_withdrawn_and_refused_for_an_old_notice() {
        let fake = FakeAssist::new();
        fake.set_consent(false);
        let assist = Assist::new(Arc::new(fake.clone()));
        let s = block_on(assist.consent(true, 1)).unwrap();
        assert!(s.consented());
        assert_eq!(s.consent.version, Some(1));
        assert!(s.consent.at.is_some());
        assert_eq!(fake.bodies_to("/v1/assist/consent")[0], json!({"accept": true, "version": 1}));
        assert_eq!(block_on(assist.consent(true, 0)).unwrap_err(), AssistError::ConsentRequired(1), "409 notice_changed");
        let s = block_on(assist.consent(false, 1)).unwrap();
        assert!(!s.consented());
        assert_eq!(fake.bodies_to("/v1/assist/consent")[2], json!({"accept": false}));
    }

    #[test]
    fn prepare_gives_the_prompt_after_the_servers_checks() {
        let fake = FakeAssist::new();
        fake.set_modes(&["chatgpt_signin"]);
        let assist = Assist::new(Arc::new(fake.clone()));
        let mut req = AssistRequest::new("ask", "the text");
        req.instruction = Some("Why?".into());
        req.provider = Some("claude".into());
        req.history = vec![Turn { role: "user".into(), content: "q".into() }, Turn { role: "assistant".into(), content: "a".into() }];
        let p = block_on(assist.prepare(req.clone())).unwrap();
        assert!(p.instructions.contains("ask"));
        assert!(p.input.contains("<document_text>") && p.input.contains("the text"));
        assert_eq!(p.history.len(), 2);
        assert_eq!(p.max_chars, 400_000);
        let sent = &fake.bodies_to("/v1/assist/prepare")[0];
        assert!(sent.get("provider").is_none(), "no provider: ChatGPT is called from this computer");
        // Consent, the administrator's switch and the mode are checked by the server.
        fake.set_consent(false);
        assert_eq!(block_on(assist.prepare(req.clone())).unwrap_err(), AssistError::ConsentRequired(1));
        fake.set_consent(true);
        fake.set_modes(&["api_key"]);
        assert_eq!(block_on(assist.prepare(req.clone())).unwrap_err().kind(), "mode_not_allowed");
        fake.set_enabled(false);
        let e = block_on(assist.prepare(req)).unwrap_err();
        assert_eq!(e.to_string(), TURNED_OFF);
        assert_eq!(e.detail(), Some("The AI assistant is turned off for your organisation."));
    }
}
