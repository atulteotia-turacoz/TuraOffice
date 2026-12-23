//! Grammar and style checking through the organisation's own server (`docs/grammar-check.md` in
//! TuraOffice): `GET /v1/grammar` says whether it is set up, `POST /v1/grammar/check` checks a
//! text. The requests travel over the documents API's [`Transport`]: the signed-in account's bearer
//! token on the desktop, the website's session cookie and CSRF token in the browser.
//!
//! Offsets and lengths in the answers count Unicode scalar values (Rust `char`s) of the text sent.
//! [`GrammarClient::check`] drops a match that points outside the text and keeps at most
//! [`MAX_REPLACEMENTS`] replacements, so callers can map what they get without checking again.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde::Deserialize;
use serde_json::{Value, json};

use crate::documents::{DocError, Method, Request, Response, Transport};

/// The longest text one check takes, in characters (the server refuses longer ones).
pub const MAX_TEXT_CHARS: usize = 20_000;
/// The most replacements a match offers.
pub const MAX_REPLACEMENTS: usize = 5;
/// The longest message kept, in characters.
const MAX_MESSAGE_CHARS: usize = 1_000;
/// The longest language code sent.
const MAX_LANGUAGE_CHARS: usize = 20;

/// A language the server checks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Language {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub name: String,
}

/// What `GET /v1/grammar` says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Status {
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub languages: Vec<Language>,
}

/// The rule a match broke.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Rule {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub issue_type: String,
}

/// One problem found: `length` characters from character `offset` of the text sent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Match {
    pub offset: usize,
    pub length: usize,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub short_message: Option<String>,
    #[serde(default)]
    pub replacements: Vec<String>,
    #[serde(default)]
    pub rule: Rule,
}

/// A check's answer: the language it was checked in and what was found, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Checked {
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub matches: Vec<Match>,
}

/// Why grammar checking failed. The messages are English keys the window translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrammarError {
    /// The server has no grammar checking set up, or it doesn't answer (503, or an older server).
    Unavailable,
    /// More checks than the server takes a minute for this account (429).
    RateLimited,
    /// No connection, or no answer in time.
    Offline,
    /// No session, or it ended.
    NotSignedIn,
    /// The account may use none of the apps.
    Forbidden,
    /// The text is longer than [`MAX_TEXT_CHARS`].
    TooLong,
    /// The server refused the request (a bad language); its message.
    Rejected(String),
    /// The server failed or answered something unexpected.
    Server(String),
}

impl std::fmt::Display for GrammarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GrammarError::Unavailable => f.write_str("Grammar checking isn't set up on the TuraOffice server, or it isn't answering."),
            GrammarError::RateLimited => f.write_str("Too many grammar checks for now. Checking goes on in a minute."),
            GrammarError::Offline => f.write_str("Can't reach the TuraOffice server to check grammar."),
            GrammarError::NotSignedIn => f.write_str("Sign in to your TuraOffice account to check grammar with the organisation's server."),
            GrammarError::Forbidden => f.write_str("Your account can't use grammar checking on the TuraOffice server."),
            GrammarError::TooLong => f.write_str("The text is too long to check: at most 20,000 characters."),
            GrammarError::Rejected(m) | GrammarError::Server(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for GrammarError {}

impl GrammarError {
    /// A short name for scripts: `unavailable`, `rateLimited`, `offline`, `notSignedIn`,
    /// `forbidden`, `tooLong`, `rejected` or `server`.
    pub fn code(&self) -> &'static str {
        match self {
            GrammarError::Unavailable => "unavailable",
            GrammarError::RateLimited => "rateLimited",
            GrammarError::Offline => "offline",
            GrammarError::NotSignedIn => "notSignedIn",
            GrammarError::Forbidden => "forbidden",
            GrammarError::TooLong => "tooLong",
            GrammarError::Rejected(_) => "rejected",
            GrammarError::Server(_) => "server",
        }
    }
}

impl From<DocError> for GrammarError {
    fn from(e: DocError) -> GrammarError {
        match e {
            DocError::Offline(_) => GrammarError::Offline,
            DocError::NotSignedIn => GrammarError::NotSignedIn,
            DocError::Unavailable | DocError::NotFound => GrammarError::Unavailable,
            DocError::Forbidden(_) => GrammarError::Forbidden,
            DocError::Rejected(m) => GrammarError::Rejected(m),
            other => GrammarError::Server(other.to_string()),
        }
    }
}

/// The error an answer that didn't succeed means.
fn failure(r: &Response) -> GrammarError {
    let v = r.value();
    let message = v.get("error").and_then(Value::as_str).map(str::to_string);
    match r.status {
        401 => GrammarError::NotSignedIn,
        403 => GrammarError::Forbidden,
        // An older server has no grammar API at all.
        404 | 501 | 502 | 503 | 504 => GrammarError::Unavailable,
        429 => GrammarError::RateLimited,
        413 => GrammarError::TooLong,
        400 | 422 => GrammarError::Rejected(message.unwrap_or_else(|| "The server refused the text or its language.".into())),
        status => GrammarError::Server(message.unwrap_or_else(|| format!("The server answered with status {status}."))),
    }
}

/// A language code the server takes: `auto`, or letters, digits and `-` (`en-US`).
pub fn valid_language(code: &str) -> bool {
    code == "auto"
        || (!code.is_empty()
            && code.len() <= MAX_LANGUAGE_CHARS
            && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && code.chars().next().is_some_and(|c| c.is_ascii_alphabetic()))
}

/// `m` made safe to use against a text of `chars` characters: `None` when it points outside it;
/// its message and replacements trimmed to what is shown.
fn sanitize(mut m: Match, chars: usize) -> Option<Match> {
    let end = m.offset.checked_add(m.length)?;
    if end > chars {
        return None;
    }
    m.replacements.truncate(MAX_REPLACEMENTS);
    m.replacements.retain(|r| r.chars().count() <= MAX_TEXT_CHARS);
    if m.message.chars().count() > MAX_MESSAGE_CHARS {
        m.message = m.message.chars().take(MAX_MESSAGE_CHARS).collect();
    }
    Some(m)
}

/// The grammar API over a transport.
pub struct GrammarClient<'a> {
    transport: &'a dyn Transport,
}

impl<'a> GrammarClient<'a> {
    pub fn new(transport: &'a dyn Transport) -> GrammarClient<'a> {
        GrammarClient { transport }
    }

    async fn json(&self, request: Request) -> Result<Value, GrammarError> {
        let r = self.transport.send(request).await?;
        if (200..300).contains(&r.status) { Ok(r.value()) } else { Err(failure(&r)) }
    }

    /// Whether the server checks grammar, and in which languages.
    pub async fn status(&self) -> Result<Status, GrammarError> {
        let v = self.json(Request::new(Method::Get, "/v1/grammar".into())).await?;
        serde_json::from_value(v).map_err(|_| GrammarError::Server("The server answered something unexpected.".into()))
    }

    /// Checks `text` in `language` (a code such as `en-US`, or `auto`).
    pub async fn check(&self, text: &str, language: &str) -> Result<Checked, GrammarError> {
        let chars = text.chars().count();
        if chars > MAX_TEXT_CHARS {
            return Err(GrammarError::TooLong);
        }
        if !valid_language(language) {
            return Err(GrammarError::Rejected(format!("{language:?} isn't a language code such as en-US, or auto.")));
        }
        let request =
            Request::new(Method::Post, "/v1/grammar/check".into()).body(crate::documents::Body::Json(json!({"text": text, "language": language})));
        let v = self.json(request).await?;
        let mut checked: Checked = serde_json::from_value(v).map_err(|_| GrammarError::Server("The server answered something unexpected.".into()))?;
        checked.matches = checked.matches.into_iter().filter_map(|m| sanitize(m, chars)).collect();
        Ok(checked)
    }
}

#[cfg(test)]
mod tests;
