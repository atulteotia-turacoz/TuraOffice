//! The AI assistant behind the TuraOffice server: `GET /v1/assist` says whether it is on and
//! which providers the account has a key for, `POST /v1/assist` sends one request (an action, an
//! instruction and the text it is about) to the provider the person picked, with the key they saved
//! on the TuraOffice website. The apps never see, store or send a provider key.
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

/// A provider the server can send requests to: its id and the name the picker shows.
pub const PROVIDERS: [(&str, &str); 2] = [("claude", "Claude"), ("openai", "ChatGPT (OpenAI)")];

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

/// `GET /v1/assist`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssistStatus {
    /// The organisation turned the assistant on.
    #[serde(default)]
    pub enabled: bool,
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
    /// A short notice about where the data goes, from the server.
    #[serde(default)]
    pub notice: String,
}

impl AssistStatus {
    /// Whether a request to `provider` has a key to use: the account's own or the organisation's.
    pub fn has_key(&self, provider: &str) -> bool {
        self.org_key
            || match provider {
                "claude" => self.own_keys.claude,
                "openai" => self.own_keys.openai,
                _ => false,
            }
    }

    /// The provider to use when the person picked none: the preferred one, else the first with a
    /// key, else the first listed.
    pub fn default_provider(&self) -> Option<&str> {
        let listed = |p: &&String| self.providers.is_empty() || self.providers.contains(p);
        self.preferred
            .as_ref()
            .filter(listed)
            .or_else(|| self.providers.iter().find(|p| self.has_key(p)))
            .or_else(|| self.providers.first())
            .map(String::as_str)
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
    /// `claude` or `openai`; `None` lets the server choose.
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
        if let Some(p) = self.provider.as_deref().filter(|p| !p.is_empty()) {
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

/// Why the assistant didn't answer. The messages are English keys the UI translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssistError {
    /// The server couldn't be reached or didn't answer.
    Offline,
    /// No session, or it ended (`401`).
    SignedOut,
    /// The account may not use the apps (`403` without `assist_disabled`).
    NoAccess,
    /// The organisation turned the assistant off (`403 assist_disabled`).
    Disabled,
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
            AssistError::Disabled => f.write_str("The AI assistant is turned off for your organisation."),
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
    /// A short name for automation: `offline`, `signedOut`, `noAccess`, `assistDisabled`, `noKey`,
    /// `tooLarge`, `rateLimited`, `providerError`, `rejected` or `server`.
    pub fn kind(&self) -> &'static str {
        match self {
            AssistError::Offline => "offline",
            AssistError::SignedOut => "signedOut",
            AssistError::NoAccess => "noAccess",
            AssistError::Disabled => "assistDisabled",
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

/// The error an answer means, or `None` for a success.
fn error_of(status: u16, v: &Value) -> Option<AssistError> {
    let code = v.get("error").and_then(Value::as_str).unwrap_or_default();
    let message = || v.get("message").and_then(Value::as_str).map(str::trim).filter(|m| !m.is_empty()).map(str::to_string);
    Some(match status {
        200..=299 => return None,
        401 => AssistError::SignedOut,
        403 if code == "assist_disabled" => AssistError::Disabled,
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

    /// `POST /v1/assist`. An unknown action or a body over [`MAX_BODY_BYTES`] is refused before
    /// anything is sent.
    pub async fn run(&self, request: &AssistRequest) -> Result<AssistReply, AssistError> {
        if !ACTIONS.contains(&request.action.as_str()) {
            return Err(AssistError::Rejected(format!("Unknown AI action `{}`.", request.action)));
        }
        let body = request.body();
        let history: usize = body["history"].as_array().map_or(0, |h| h.iter().map(|t| t["content"].as_str().map_or(0, str::len)).sum());
        let text = request.text.len() + request.instruction.as_deref().map_or(0, str::len) + history;
        if text > MAX_TEXT_BYTES || body.to_string().len() > MAX_BODY_BYTES {
            return Err(AssistError::TooLarge);
        }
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
        assert_eq!(s.providers, ["claude", "openai"]);
        assert!(s.has_key("claude") && !s.has_key("openai"));
        assert_eq!(s.default_provider(), Some("claude"));
        assert!(!s.notice.is_empty());
        fake.set_keys(false, true);
        let s = block_on(assist.status()).unwrap();
        assert_eq!(s.default_provider(), Some("openai"));
        assert_eq!(provider_label("openai"), "ChatGPT (OpenAI)");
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
        assert_eq!(block_on(assist.run(&req)).unwrap_err().kind(), "assistDisabled");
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
