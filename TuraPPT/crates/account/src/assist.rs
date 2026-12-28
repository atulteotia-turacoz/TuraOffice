//! The AI assistant through the TuraOffice server: `GET /v1/assist` says whether it may be used
//! and with which providers, `POST /v1/assist` runs one action (improve, paraphrase, summarize,
//! translate, ask, minutes of meeting…) on a text with the provider key the user saved on the
//! website. The apps never hold or send a provider key.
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

/// The providers the server can use: (id, the name shown).
pub const PROVIDERS: [(&str, &str); 2] = [("claude", "Claude"), ("openai", "ChatGPT (OpenAI)")];

/// Whether `action` is one the server knows.
pub fn known_action(action: &str) -> bool {
    ACTIONS.contains(&action)
}

/// Whether `provider` is one the server knows.
pub fn known_provider(provider: &str) -> bool {
    PROVIDERS.iter().any(|(id, _)| *id == provider)
}

/// Which providers have a key saved.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnKeys {
    #[serde(default)]
    pub claude: bool,
    #[serde(default)]
    pub openai: bool,
}

/// `GET /v1/assist`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssistStatus {
    /// The organisation lets this account use the assistant.
    #[serde(default)]
    pub enabled: bool,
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
    /// A short notice about where the text goes, shown before first use.
    #[serde(default)]
    pub notice: String,
}

impl AssistStatus {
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

/// Why the assistant didn't answer. The messages are English keys the UI translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssistError {
    /// The server couldn't be reached or didn't answer.
    Offline,
    /// No session, or it ended (`401`).
    SignedOut,
    /// The organisation turned the assistant off for this account (`403 assist_disabled`), or the
    /// account may not use the apps.
    Disabled,
    /// The user saved no provider key (`412 no_key`).
    NoKey,
    /// The text is too large for one request (`413`).
    TooLarge,
    /// Too many requests (`429`).
    RateLimited,
    /// The provider failed (`502 provider_error`); its message.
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
            AssistError::Disabled => f.write_str("The AI assistant is turned off for your account. Ask your administrator."),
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
            AssistError::Rejected(m) | AssistError::Server(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for AssistError {}

impl AssistError {
    /// A short name for automation: `offline`, `signedOut`, `assist_disabled`, `no_key`,
    /// `tooLarge`, `rateLimited`, `provider_error`, `rejected` or `server`.
    pub fn kind(&self) -> &'static str {
        match self {
            AssistError::Offline => "offline",
            AssistError::SignedOut => "signedOut",
            AssistError::Disabled => "assist_disabled",
            AssistError::NoKey => "no_key",
            AssistError::TooLarge => "tooLarge",
            AssistError::RateLimited => "rateLimited",
            AssistError::Provider(_) => "provider_error",
            AssistError::Rejected(_) => "rejected",
            AssistError::Server(_) => "server",
        }
    }

    fn of_transport(e: Error) -> AssistError {
        match e {
            Error::Unreachable(_) | Error::Timeout => AssistError::Offline,
            Error::NotSignedIn | Error::Unavailable => AssistError::SignedOut,
            Error::NoAppAccess => AssistError::Disabled,
            other => AssistError::Server(other.to_string()),
        }
    }
}

const UNEXPECTED: &str = "The TuraOffice server answered something unexpected.";

/// The error an answer means, or `None` for a success.
fn error_of(status: u16, v: &Value) -> Option<AssistError> {
    let message = || v.get("message").or_else(|| v.get("error")).and_then(Value::as_str).unwrap_or_default().to_string();
    let code = v.get("error").and_then(Value::as_str).unwrap_or_default();
    Some(match status {
        200..=299 => return None,
        401 => AssistError::SignedOut,
        403 if code == "forbidden" => {
            AssistError::Rejected(if message().is_empty() { "The TuraOffice server refused the AI request.".into() } else { message() })
        }
        403 => AssistError::Disabled,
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

    /// `POST /v1/assist`: runs `request` (an unknown action or provider is refused before
    /// sending; history is cut to the last [`MAX_HISTORY`] turns).
    pub async fn run(&self, mut request: AssistRequest) -> Result<AssistReply, AssistError> {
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
        let mut req = Request::new(Method::Post, "/v1/assist").json(&body);
        // Up to about two minutes: the long timeout.
        req.large = true;
        let v = self.value(req).await?;
        let reply: AssistReply = serde_json::from_value(v).map_err(|_| AssistError::Server(UNEXPECTED.into()))?;
        Ok(reply)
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
}
