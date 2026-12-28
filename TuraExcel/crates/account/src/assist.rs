//! The AI assistant behind the TuraOffice server (`GET /v1/assist`, `POST /v1/assist/consent`,
//! `POST /v1/assist/prepare`, `POST /v1/assist`).
//!
//! Two ways to get answers, as the organisation's administrator allows (`modes`):
//!
//! - `chatgpt_signin` (desktop only): the person signs in with their own ChatGPT account
//!   ([`crate::chatgpt`]). For each request the server checks it and builds the prompt
//!   (`POST /v1/assist/prepare`); the app then sends it from this computer to OpenAI with the
//!   person's own token. The server never sees the token or the answer.
//! - `api_key`: the server sends the request to the provider with the key the person saved on the
//!   TuraOffice website (`POST /v1/assist`). The apps never see, store or send a provider key.
//!
//! Nothing is sent before the person agreed to the server's notice (`consent`); the server refuses
//! every request with `428 consent_required` until then.
//!
//! The calls go through the same [`Transport`] as shared workbooks: the signed-in account's bearer
//! token on the desktop ([`crate::HttpDocs`]), the website's session cookie and CSRF token in the
//! browser (`WebDocs`), an in-memory server in tests (`fake_assist::FakeAssist`). The text sent and
//! the answers are never logged.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::docs::{Method, Request, Transport};
use crate::{APP, Error};

/// The most text the server takes in one request, in bytes: the text, the instruction and the
/// history together. Requests over it are refused before they are sent.
pub const MAX_TEXT_BYTES: usize = 400_000;
/// The largest request body the server takes, in bytes.
pub const MAX_BODY_BYTES: usize = 960 * 1024;
/// The most earlier messages a follow-up sends.
pub const MAX_HISTORY: usize = 40;
/// How long a request may take: the server gives a provider up to 170 seconds.
pub const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);

/// The actions the server knows. TuraExcel uses `ask`, `summarize`, `formula`, `explain`,
/// `improve` and `paraphrase`.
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

/// The way of using the assistant with one's own ChatGPT sign-in (desktop only).
pub const MODE_CHATGPT: &str = "chatgpt_signin";
/// The way of using the assistant with an API key saved on the website.
pub const MODE_API_KEY: &str = "api_key";
/// The way of using the open window from Claude Desktop (the person's own Claude plan) through
/// `turaexcel-cli mcp --claude-desktop`.
pub const MODE_CLAUDE_DESKTOP: &str = "claude_desktop";

/// The provider id of one's own ChatGPT plan (signed in on this computer).
pub const CHATGPT: &str = "chatgpt";

/// A provider the picker offers: its id and the name it shows. `chatgpt` is one's own ChatGPT
/// plan; the others go through the server with an API key saved on the website.
pub const PROVIDERS: [(&str, &str); 3] = [
    (CHATGPT, "ChatGPT (your ChatGPT plan)"),
    ("claude", "Claude (API key on your account page)"),
    ("openai", "OpenAI (API key on your account page)"),
];

/// The name the provider picker shows for provider `id` (the id itself when unknown).
pub fn provider_label(id: &str) -> &str {
    PROVIDERS.iter().find(|(p, _)| *p == id).map_or(id, |(_, label)| label)
}

/// Which providers the account saved its own key for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnKeys {
    #[serde(default)]
    pub claude: bool,
    #[serde(default)]
    pub openai: bool,
}

/// The person's consent to the server's notice.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consent {
    /// Given for the current notice version.
    #[serde(default)]
    pub given: bool,
    /// The notice version last agreed to, if any.
    #[serde(default)]
    pub version: Option<i64>,
    /// When, in Unix seconds.
    #[serde(default)]
    pub at: Option<i64>,
}

/// `GET /v1/assist`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssistStatus {
    /// The assistant can be used by this account (server, organisation and account switches).
    #[serde(default)]
    pub enabled: bool,
    /// Why not: `server`, `organisation`, `account` or `no_apps`.
    #[serde(default)]
    pub disabled_reason: Option<String>,
    /// The ways the administrator allows ([`MODE_CHATGPT`], [`MODE_API_KEY`],
    /// [`MODE_CLAUDE_DESKTOP`], and `claude_connector` for Claude in the browser); empty when off.
    #[serde(default)]
    pub modes: Vec<String>,
    /// The providers the server can use.
    #[serde(default)]
    pub providers: Vec<String>,
    /// The provider the account prefers, if it chose one.
    #[serde(default)]
    pub preferred: Option<String>,
    #[serde(default)]
    pub own_keys: OwnKeys,
    /// The organisation saved a key every account may use.
    #[serde(default)]
    pub org_key: bool,
    /// The person's consent to the current notice.
    #[serde(default)]
    pub consent: Consent,
    /// The version of [`AssistStatus::notice`]; consent is for one version.
    #[serde(default)]
    pub notice_version: i64,
    /// What the person agrees to before anything is sent (paragraphs separated by blank lines).
    #[serde(default)]
    pub notice: String,
}

impl AssistStatus {
    /// Whether a request to `provider` has a key to use: the account's own or the organisation's.
    /// One's own ChatGPT plan needs none.
    pub fn has_key(&self, provider: &str) -> bool {
        provider == CHATGPT
            || self.org_key
            || match provider {
                "claude" => self.own_keys.claude,
                "openai" => self.own_keys.openai,
                _ => false,
            }
    }

    /// The administrator allows signing in with one's own ChatGPT account.
    pub fn chatgpt_allowed(&self) -> bool {
        self.enabled && self.modes.iter().any(|m| m == MODE_CHATGPT)
    }

    /// The server can send requests itself: API keys are allowed, or it lists a provider (an
    /// organisation key).
    pub fn api_key_allowed(&self) -> bool {
        self.enabled && (self.modes.iter().any(|m| m == MODE_API_KEY) || !self.providers.is_empty())
    }

    /// The providers behind the server's API keys the picker offers: those the server lists, else
    /// Claude when API keys are allowed (so the picker can say where to add a key).
    pub fn api_providers(&self) -> Vec<String> {
        if !self.api_key_allowed() {
            return Vec::new();
        }
        if self.providers.is_empty() { vec!["claude".into()] } else { self.providers.clone() }
    }

    /// Every provider the picker offers: one's own ChatGPT plan first when it is allowed and
    /// `chatgpt_here` (the desktop app), then the API-key providers.
    pub fn choices(&self, chatgpt_here: bool) -> Vec<String> {
        let mut out = Vec::new();
        if self.chatgpt_allowed() && chatgpt_here {
            out.push(CHATGPT.to_string());
        }
        out.extend(self.api_providers());
        out
    }

    /// The provider to use when the person picked none: one's own ChatGPT plan when it is offered,
    /// else the preferred API-key provider, else the first with a key, else the first listed.
    pub fn default_provider(&self, chatgpt_here: bool) -> Option<String> {
        if self.chatgpt_allowed() && chatgpt_here {
            return Some(CHATGPT.into());
        }
        let api = self.api_providers();
        self.preferred.clone().filter(|p| api.contains(p)).or_else(|| api.iter().find(|p| self.has_key(p)).cloned()).or_else(|| api.first().cloned())
    }

    /// The administrator allows Claude Desktop to work on the open window.
    pub fn claude_desktop_allowed(&self) -> bool {
        self.enabled && self.modes.iter().any(|m| m == MODE_CLAUDE_DESKTOP)
    }

    /// The person agreed to the current notice: the server says so, and the version agreed to (when
    /// it says which) is not older than the notice's, so a raised notice version asks again.
    pub fn consented(&self) -> bool {
        self.consent.given && self.consent.version.is_none_or(|v| v >= self.notice_version)
    }

    /// The notice as paragraphs.
    pub fn notice_paragraphs(&self) -> Vec<&str> {
        self.notice.split("\n\n").map(str::trim).filter(|p| !p.is_empty()).collect()
    }
}

/// One earlier message of a conversation, for follow-up questions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    /// `user` or `assistant`.
    pub role: String,
    pub content: String,
}

impl Turn {
    pub fn user(content: impl Into<String>) -> Turn {
        Turn { role: "user".into(), content: content.into() }
    }

    pub fn assistant(content: impl Into<String>) -> Turn {
        Turn { role: "assistant".into(), content: content.into() }
    }
}

/// What `POST /v1/assist` sends (the app is always TuraExcel).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssistRequest {
    /// One of [`ACTIONS`].
    pub action: String,
    /// What the person asked or described, if anything.
    pub instruction: Option<String>,
    /// The data or text the request is about (may be empty).
    pub text: String,
    /// The conversation so far, oldest first.
    pub history: Vec<Turn>,
    /// `claude` or `openai` (an API key on the server); `None` lets the server choose. Not sent
    /// for one's own ChatGPT plan (`POST /v1/assist/prepare`).
    pub provider: Option<String>,
    /// A BCP-47 language tag for the answer.
    pub language: Option<String>,
}

impl AssistRequest {
    pub fn new(action: &str, text: impl Into<String>) -> AssistRequest {
        AssistRequest { action: action.into(), text: text.into(), ..AssistRequest::default() }
    }

    /// The JSON body.
    pub fn body(&self) -> Value {
        let mut v = json!({"app": APP, "action": self.action, "text": self.text});
        if let Some(i) = self.instruction.as_deref().map(str::trim).filter(|i| !i.is_empty()) {
            v["instruction"] = json!(i);
        }
        let history = tidy_history(&self.history);
        if !history.is_empty() {
            v["history"] = json!(history);
        }
        if let Some(p) = self.provider.as_deref().filter(|p| !p.is_empty() && *p != CHATGPT) {
            v["provider"] = json!(p);
        }
        if let Some(l) = self.language.as_deref().filter(|l| check_language(l)) {
            v["language"] = json!(l);
        }
        v
    }
}

/// The longest part of `history` the server takes: at most [`MAX_HISTORY`] turns, alternating
/// `user` and `assistant`, starting with `user` and ending with `assistant`. Older turns before a
/// break in the alternation are dropped.
pub fn tidy_history(history: &[Turn]) -> Vec<Turn> {
    let mut end = history.len();
    // Ends with an answer: a question without one is dropped.
    while end > 0 && history[end - 1].role != "assistant" {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && end - start < MAX_HISTORY {
        let turn = &history[start - 1];
        let expected = if (end - start).is_multiple_of(2) { "assistant" } else { "user" };
        if turn.role != expected {
            break;
        }
        start -= 1;
    }
    // Starts with a question.
    if !(end - start).is_multiple_of(2) {
        start += 1;
    }
    history[start..end].to_vec()
}

/// `POST /v1/assist`: the provider's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssistReply {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    /// The provider stopped before the answer was complete.
    #[serde(default)]
    pub truncated: bool,
}

/// `POST /v1/assist/prepare`: the checked prompt the app sends to OpenAI itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prepared {
    /// The instructions (OpenAI's `instructions` field; never a system message).
    #[serde(default)]
    pub instructions: String,
    /// The new user message (the data inside `<document_text>` and the person's instruction).
    #[serde(default)]
    pub input: String,
    /// The earlier turns, oldest first.
    #[serde(default)]
    pub history: Vec<Turn>,
    #[serde(default)]
    pub notice_version: i64,
    /// The most text the server takes, in UTF-8 bytes.
    #[serde(default)]
    pub max_chars: usize,
}

/// A failure of one's own ChatGPT plan (sign-in, refresh or the request to OpenAI), as the
/// sign-in crate reported it (`craft_chatgpt_signin::Error`). Kept as text so the browser build,
/// which has no ChatGPT sign-in, has the same error type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanError {
    /// The sign-in crate's code (`subscription_sharing_usage_limit_exceeded`, `invalid_grant`…).
    pub code: String,
    /// Its English message (a translation key).
    pub message: String,
    /// The person must continue with ChatGPT (again) first.
    pub needs_sign_in: bool,
}

impl PlanError {
    /// ChatGPT sign-in isn't possible in this build (the browser).
    pub fn desktop_only() -> PlanError {
        PlanError {
            code: "chatgpt_desktop_only".into(),
            message: "Signing in with ChatGPT works only in the TuraExcel desktop app: OpenAI requires partner approval for web apps.".into(),
            needs_sign_in: false,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<craft_chatgpt_signin::Error> for PlanError {
    fn from(e: craft_chatgpt_signin::Error) -> PlanError {
        PlanError { code: e.code().into(), message: e.to_string(), needs_sign_in: e.needs_sign_in() }
    }
}

/// Why the assistant didn't answer. The messages are English keys the UI translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssistError {
    /// The server couldn't be reached or didn't answer.
    Offline,
    /// No session, or it ended (`401`).
    SignedOut,
    /// The account may not use the apps (`403` without `assist_disabled`).
    NoAccess,
    /// The administrator turned the assistant off (`403 assist_disabled`); the server's message.
    Disabled(String),
    /// The administrator doesn't allow this way of using it (`403 mode_not_allowed`); the server's
    /// message.
    ModeNotAllowed(String),
    /// The person hasn't agreed to the current notice (`428 consent_required`).
    ConsentRequired,
    /// The notice changed since it was shown (`409 notice_changed` on consent).
    NoticeChanged,
    /// One's own ChatGPT plan failed.
    Plan(PlanError),
    /// The account saved no key for the provider (`412 no_key`).
    NoKey,
    /// The request is larger than the server takes (`413`, or checked before sending).
    TooLarge,
    /// Too many requests for now (`429`).
    RateLimited,
    /// The provider failed or refused (`502 provider_error`); its message.
    Provider(String),
    /// The server refused the request (`400`); its message.
    Rejected(String),
    /// The server failed or answered something unexpected.
    Server(String),
}

impl std::fmt::Display for AssistError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AssistError::Offline => f.write_str("The AI assistant can't reach the TuraOffice server. Check your connection and try again."),
            AssistError::SignedOut => f.write_str("Sign in to TuraOffice to use the AI assistant."),
            AssistError::NoAccess => f.write_str("This account can't use the AI assistant."),
            AssistError::Disabled(m) if m.is_empty() => f.write_str(DISABLED),
            AssistError::Disabled(m) => write!(f, "{DISABLED} {m}"),
            AssistError::ModeNotAllowed(m) if m.is_empty() => f.write_str("Your administrator doesn't allow this way of using the AI assistant."),
            AssistError::ModeNotAllowed(m) => f.write_str(m),
            AssistError::ConsentRequired => f.write_str("Read the AI assistant's notice and agree to it before using the assistant."),
            AssistError::NoticeChanged => f.write_str("The AI assistant's notice has changed. Read it and agree again."),
            AssistError::Plan(p) => f.write_str(&p.message),
            AssistError::NoKey => f.write_str(
                "No AI key is saved for your account. Add your Claude or OpenAI key on the TuraOffice website, in the AI assistant section of your account page.",
            ),
            AssistError::TooLarge => f.write_str("Too much data for one AI request. Select fewer cells and try again."),
            AssistError::RateLimited => f.write_str("Too many AI requests for now. Wait a minute and try again."),
            AssistError::Provider(m) | AssistError::Rejected(m) | AssistError::Server(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for AssistError {}

impl AssistError {
    /// A short name for automation: `offline`, `signedOut`, `noAccess`, `assistDisabled`,
    /// `modeNotAllowed`, `consentRequired`, `noticeChanged`, `noKey`, `tooLarge`, `rateLimited`,
    /// `providerError`, `rejected`, `server`, and for one's own ChatGPT plan `usageLimit`,
    /// `notEligible`, `routeNotSupported`, `chatgptSignIn` (continue with ChatGPT again),
    /// `cancelled`, `desktopOnly` or `chatgptError`.
    pub fn kind(&self) -> &'static str {
        match self {
            AssistError::Offline => "offline",
            AssistError::SignedOut => "signedOut",
            AssistError::NoAccess => "noAccess",
            AssistError::Disabled(_) => "assistDisabled",
            AssistError::ModeNotAllowed(_) => "modeNotAllowed",
            AssistError::ConsentRequired => "consentRequired",
            AssistError::NoticeChanged => "noticeChanged",
            AssistError::Plan(p) => match p.code.as_str() {
                "subscription_sharing_usage_limit_exceeded" => "usageLimit",
                "subscription_sharing_user_not_eligible" => "notEligible",
                "subscription_sharing_route_not_supported" => "routeNotSupported",
                "cancelled" => "cancelled",
                "chatgpt_desktop_only" => "desktopOnly",
                _ if p.needs_sign_in => "chatgptSignIn",
                _ => "chatgptError",
            },
            AssistError::NoKey => "noKey",
            AssistError::TooLarge => "tooLarge",
            AssistError::RateLimited => "rateLimited",
            AssistError::Provider(_) => "providerError",
            AssistError::Rejected(_) => "rejected",
            AssistError::Server(_) => "server",
        }
    }

    /// The error a transport failure means.
    pub fn of_transport(e: Error) -> AssistError {
        match e {
            Error::Unreachable(_) | Error::Timeout => AssistError::Offline,
            Error::NotSignedIn => AssistError::SignedOut,
            Error::NoAppAccess => AssistError::NoAccess,
            other => AssistError::Server(other.to_string()),
        }
    }
}

/// Whether `tag` looks like a BCP-47 language tag: letters, digits and `-`, at most 35 characters,
/// starting with a letter.
pub fn check_language(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 35
        && tag.starts_with(|c: char| c.is_ascii_alphabetic())
        && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

const UNEXPECTED: &str = "The TuraOffice server answered something unexpected.";
/// What the person reads when the administrator turned the assistant off.
pub const DISABLED: &str = "The AI assistant is turned off by your administrator.";

/// The error an answer means, or `None` for a success.
fn error_of(status: u16, v: &Value) -> Option<AssistError> {
    let code = v.get("error").and_then(Value::as_str).unwrap_or_default();
    let message = || v.get("message").and_then(Value::as_str).map(str::trim).filter(|m| !m.is_empty()).map(str::to_string);
    Some(match status {
        200..=299 => return None,
        401 => AssistError::SignedOut,
        403 if code == "assist_disabled" => AssistError::Disabled(message().unwrap_or_default()),
        403 if code == "mode_not_allowed" => AssistError::ModeNotAllowed(message().unwrap_or_default()),
        428 => AssistError::ConsentRequired,
        409 if code == "notice_changed" => AssistError::NoticeChanged,
        403 if code == "forbidden" => {
            AssistError::Rejected(message().unwrap_or_else(|| "The TuraOffice website refused the request. Reload the page and try again.".into()))
        }
        403 => AssistError::NoAccess,
        412 => AssistError::NoKey,
        413 => AssistError::TooLarge,
        429 => AssistError::RateLimited,
        502 => AssistError::Provider(message().unwrap_or_else(|| "The AI provider didn't answer. Try again later.".into())),
        400..=499 => AssistError::Rejected(message().unwrap_or_else(|| "The TuraOffice server refused the AI request.".into())),
        _ => AssistError::Server(message().unwrap_or_else(|| format!("The TuraOffice server answered with status {status}."))),
    })
}

/// `request`'s body, after the checks made before anything is sent: a known action, at most
/// [`MAX_TEXT_BYTES`] of text and [`MAX_BODY_BYTES`] of body.
fn checked_body(request: &AssistRequest) -> Result<Value, AssistError> {
    if !ACTIONS.contains(&request.action.as_str()) {
        return Err(AssistError::Rejected(format!("Unknown AI action `{}`.", request.action)));
    }
    let body = request.body();
    let history: usize = body["history"].as_array().map_or(0, |h| h.iter().map(|t| t["content"].as_str().map_or(0, str::len)).sum());
    let text = request.text.len() + request.instruction.as_deref().map_or(0, str::len) + history;
    if text > MAX_TEXT_BYTES || body.to_string().len() > MAX_BODY_BYTES {
        return Err(AssistError::TooLarge);
    }
    Ok(body)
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

    /// `POST /v1/assist/consent`: agree to notice `version` (the one shown), or withdraw. The new
    /// status; [`AssistError::NoticeChanged`] when the notice changed since it was shown.
    pub async fn consent(&self, accept: bool, version: i64) -> Result<AssistStatus, AssistError> {
        let body = if accept { json!({"accept": true, "version": version}) } else { json!({"accept": false}) };
        let v = self.value(Request::new(Method::Post, "/v1/assist/consent").json(&body)).await?;
        serde_json::from_value(v).map_err(|_| AssistError::Server(UNEXPECTED.into()))
    }

    /// `POST /v1/assist/prepare`: the server's checks and the prompt, for sending to OpenAI with
    /// one's own ChatGPT sign-in. Refused before sending like [`Assist::run`].
    pub async fn prepare(&self, request: &AssistRequest) -> Result<Prepared, AssistError> {
        let body = checked_body(request)?;
        let v = self.value(Request::new(Method::Post, "/v1/assist/prepare").json(&body)).await?;
        serde_json::from_value(v).map_err(|_| AssistError::Server(UNEXPECTED.into()))
    }

    /// `POST /v1/assist`. An unknown action or a body over [`MAX_BODY_BYTES`] is refused before
    /// anything is sent.
    pub async fn run(&self, request: &AssistRequest) -> Result<AssistReply, AssistError> {
        let body = checked_body(request)?;
        let mut r = Request::new(Method::Post, "/v1/assist").json(&body);
        // A provider can take minutes: the assistant's own timeout.
        r.slow = true;
        let v = self.value(r).await?;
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
    fn a_request_sends_the_app_action_text_history_and_provider() {
        let fake = FakeAssist::new();
        fake.reply_with("=SUM(B2:B9)\nAdds the sales.");
        fake.set_keys(false, true);
        let assist = Assist::new(Arc::new(fake.clone()));
        let mut req = AssistRequest::new("formula", "Sheet: Sales");
        req.instruction = Some("  total of column B ".into());
        req.history = vec![Turn::user("hi"), Turn::assistant("hello")];
        req.provider = Some("openai".into());
        req.language = Some("en US".into());
        let reply = block_on(assist.run(&req)).unwrap();
        assert_eq!(reply.text, "=SUM(B2:B9)\nAdds the sales.");
        assert_eq!(reply.provider, "openai");
        let sent = fake.requests();
        assert_eq!(sent.len(), 1);
        assert_eq!((sent[0].method, sent[0].path.as_str()), (Method::Post, "/v1/assist"));
        assert!(sent[0].slow && !sent[0].large, "the assistant's timeout");
        let body: Value = serde_json::from_slice(sent[0].body.as_deref().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"app": "turaexcel", "action": "formula", "text": "Sheet: Sales", "instruction": "total of column B",
                "history": [{"role": "user", "content": "hi"}, {"role": "assistant", "content": "hello"}], "provider": "openai"})
        );
    }

    #[test]
    fn status_reads_keys_and_picks_a_default_provider() {
        let fake = FakeAssist::new();
        let assist = Assist::new(Arc::new(fake.clone()));
        let s = block_on(assist.status()).unwrap();
        assert!(s.enabled);
        assert_eq!(s.providers, ["claude"]);
        assert!(s.has_key("claude") && !s.has_key("openai") && s.has_key("chatgpt"));
        // One's own ChatGPT plan comes first where it can be used (the desktop app).
        assert_eq!(s.default_provider(true).as_deref(), Some("chatgpt"));
        assert_eq!(s.choices(true), ["chatgpt", "claude"]);
        assert_eq!(s.default_provider(false).as_deref(), Some("claude"));
        assert_eq!(s.choices(false), ["claude"]);
        assert_eq!(s.notice_paragraphs().len(), 2);
        assert!(s.consented());
        assert_eq!(s.notice_version, 1);
        fake.set_keys(false, true);
        let s = block_on(assist.status()).unwrap();
        assert_eq!(s.default_provider(false).as_deref(), Some("openai"));
        assert_eq!(provider_label("chatgpt"), "ChatGPT (your ChatGPT plan)");
        assert_eq!(provider_label("claude"), "Claude (API key on your account page)");
        // API keys allowed but none saved: Claude is offered, to say where to add a key.
        fake.set_keys(false, false);
        let s = block_on(assist.status()).unwrap();
        assert_eq!(s.choices(false), ["claude"]);
        // Only ChatGPT sign-in allowed: no API-key provider at all.
        fake.set_modes(&[MODE_CHATGPT]);
        let s = block_on(assist.status()).unwrap();
        assert_eq!(s.choices(true), ["chatgpt"]);
        assert!(s.choices(false).is_empty());
    }

    #[test]
    fn server_errors_become_kinds() {
        let fake = FakeAssist::new();
        let assist = Assist::new(Arc::new(fake.clone()));
        let req = AssistRequest::new("ask", "x");
        fake.set_keys(false, false);
        assert_eq!(block_on(assist.run(&req)).unwrap_err(), AssistError::NoKey);
        fake.set_keys(true, false);
        fake.set_enabled(false);
        let e = block_on(assist.run(&req)).unwrap_err();
        assert_eq!(e.kind(), "assistDisabled");
        assert!(e.to_string().starts_with("The AI assistant is turned off by your administrator."), "{e}");
        fake.set_enabled(true);
        for (status, kind) in
            [(401, "signedOut"), (403, "noAccess"), (413, "tooLarge"), (429, "rateLimited"), (502, "providerError"), (500, "server")]
        {
            fake.answer_with(Some(status));
            assert_eq!(block_on(assist.run(&req)).unwrap_err().kind(), kind, "{status}");
        }
        fake.answer_with(None);
        fake.set_down(true);
        assert_eq!(block_on(assist.run(&req)).unwrap_err(), AssistError::Offline);
    }

    #[test]
    fn nothing_is_answered_before_consent_and_consent_follows_the_notice_version() {
        let fake = FakeAssist::new();
        fake.set_consent(false);
        let assist = Assist::new(Arc::new(fake.clone()));
        let req = AssistRequest::new("ask", "x");
        assert_eq!(block_on(assist.run(&req)).unwrap_err(), AssistError::ConsentRequired);
        assert_eq!(block_on(assist.prepare(&req)).unwrap_err(), AssistError::ConsentRequired);
        let s = block_on(assist.status()).unwrap();
        assert!(!s.consented());
        // An old version is refused: the notice changed since it was shown.
        assert_eq!(block_on(assist.consent(true, 0)).unwrap_err(), AssistError::NoticeChanged);
        let s = block_on(assist.consent(true, s.notice_version)).unwrap();
        assert!(s.consented() && fake.consented());
        assert_eq!(s.consent.version, Some(1));
        assert!(s.consent.at.is_some());
        assert_eq!(fake.bodies_to("/v1/assist/consent")[1], json!({"accept": true, "version": 1}));
        assert!(block_on(assist.prepare(&req)).is_ok());
        // Withdrawing stops the assistant again.
        let s = block_on(assist.consent(false, 1)).unwrap();
        assert!(!s.consented());
        assert_eq!(fake.bodies_to("/v1/assist/consent")[2], json!({"accept": false}));
        assert_eq!(block_on(assist.run(&req)).unwrap_err().kind(), "consentRequired");
    }

    #[test]
    fn prepare_returns_the_prompt_and_never_names_a_provider() {
        let fake = FakeAssist::new();
        let assist = Assist::new(Arc::new(fake.clone()));
        let mut req = AssistRequest::new("summarize", "Sheet: Sales");
        req.instruction = Some("Summarize this data.".into());
        req.history = vec![Turn::user("q"), Turn::assistant("a")];
        req.provider = Some(CHATGPT.into());
        let p = block_on(assist.prepare(&req)).unwrap();
        assert!(p.instructions.contains("summarize"));
        assert!(p.input.contains("<document_text>\nSheet: Sales"));
        assert_eq!(p.history, vec![Turn::user("q"), Turn::assistant("a")]);
        assert_eq!(p.max_chars, MAX_TEXT_BYTES);
        let body = &fake.bodies_to("/v1/assist/prepare")[0];
        assert!(body.get("provider").is_none(), "{body}");
        assert!(fake.bodies().is_empty(), "the server was not asked to answer");
    }

    #[test]
    fn an_administrator_can_turn_off_either_way() {
        let fake = FakeAssist::new();
        let assist = Assist::new(Arc::new(fake.clone()));
        let req = AssistRequest::new("ask", "x");
        fake.set_modes(&[MODE_API_KEY]);
        let e = block_on(assist.prepare(&req)).unwrap_err();
        assert_eq!(e, AssistError::ModeNotAllowed("Your administrator doesn't allow this.".into()));
        assert_eq!(e.kind(), "modeNotAllowed");
        fake.set_modes(&[MODE_CHATGPT]);
        assert_eq!(block_on(assist.run(&req)).unwrap_err().kind(), "modeNotAllowed");
        fake.set_enabled(false);
        let e = block_on(assist.prepare(&req)).unwrap_err();
        assert!(matches!(&e, AssistError::Disabled(m) if m.contains("turned the AI assistant off")), "{e:?}");
        let s = block_on(assist.status()).unwrap();
        assert!(s.modes.is_empty() && !s.chatgpt_allowed() && !s.api_key_allowed());
        assert_eq!(s.disabled_reason.as_deref(), Some("organisation"));
    }

    #[test]
    fn plan_errors_keep_their_codes() {
        let e = AssistError::Plan(craft_chatgpt_signin::Error::UsageLimit.into());
        assert_eq!(e.kind(), "usageLimit");
        assert!(e.to_string().starts_with("Usage limit reached"));
        assert_eq!(AssistError::Plan(craft_chatgpt_signin::Error::NotEligible.into()).kind(), "notEligible");
        assert_eq!(AssistError::Plan(craft_chatgpt_signin::Error::RouteNotSupported.into()).kind(), "routeNotSupported");
        assert_eq!(AssistError::Plan(craft_chatgpt_signin::Error::SignInAgain.into()).kind(), "chatgptSignIn");
        assert_eq!(AssistError::Plan(craft_chatgpt_signin::Error::NoCompletion.into()).kind(), "chatgptError");
        assert_eq!(AssistError::Plan(PlanError::desktop_only()).kind(), "desktopOnly");
    }

    #[test]
    fn history_is_trimmed_to_alternating_turns_from_a_question_to_an_answer() {
        let u = |n: usize| Turn::user(format!("q{n}"));
        let a = |n: usize| Turn::assistant(format!("a{n}"));
        // A trailing question and a leading answer go.
        assert_eq!(tidy_history(&[a(0), u(1), a(1), u(2)]), vec![u(1), a(1)]);
        // A break in the alternation keeps only what follows it.
        assert_eq!(tidy_history(&[u(1), u(2), a(2)]), vec![u(2), a(2)]);
        // At most 40 turns, the newest.
        let long: Vec<Turn> = (0..30).flat_map(|n| [u(n), a(n)]).collect();
        let kept = tidy_history(&long);
        assert_eq!(kept.len(), MAX_HISTORY);
        assert_eq!(kept[0], u(10));
        assert_eq!(kept.last(), Some(&a(29)));
        assert!(tidy_history(&[u(1)]).is_empty());
    }

    #[test]
    fn a_forbidden_page_session_is_not_a_missing_app_access() {
        let v = json!({"error": "forbidden", "code": "forbidden", "message": "Reload the page."});
        assert_eq!(error_of(403, &v), Some(AssistError::Rejected("Reload the page.".into())));
        assert_eq!(error_of(403, &json!({"error": "no_app_access"})), Some(AssistError::NoAccess));
    }

    #[test]
    fn unknown_actions_and_oversized_bodies_are_refused_before_sending() {
        let fake = FakeAssist::new();
        let assist = Assist::new(Arc::new(fake.clone()));
        assert!(matches!(block_on(assist.run(&AssistRequest::new("dance", ""))), Err(AssistError::Rejected(_))));
        let big = "x".repeat(MAX_TEXT_BYTES + 1);
        assert_eq!(block_on(assist.run(&AssistRequest::new("ask", big))).unwrap_err(), AssistError::TooLarge);
        assert!(fake.requests().is_empty());
    }
}
