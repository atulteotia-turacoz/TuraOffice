//! Grammar and style checking through the organisation's LanguageTool, behind the TuraOffice
//! server (`docs/grammar-check.md` at the repository root): `GET /v1/grammar` says whether it is
//! set up, `POST /v1/grammar/check` checks one text.
//!
//! The calls go through the same [`Transport`] as shared documents: the signed-in account's bearer
//! token on the desktop ([`crate::HttpDocs`]), the website's session cookie and CSRF token in the
//! browser (`WebDocs`), an in-memory server in tests (`fake_grammar::FakeGrammar`). Text is never
//! logged.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Error;
use crate::docs::{Method, Request, Transport};

/// The longest text the server checks at once, in characters (Rust `char`s).
pub const MAX_TEXT_CHARS: usize = 20_000;
/// The most replacements the server sends for one match.
pub const MAX_REPLACEMENTS: usize = 5;
/// The language code that lets LanguageTool pick the language.
pub const AUTO: &str = "auto";

/// A language the server's LanguageTool checks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrammarLanguage {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub name: String,
}

/// `GET /v1/grammar`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrammarStatus {
    /// LanguageTool is set up and answers.
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub languages: Vec<GrammarLanguage>,
}

/// The LanguageTool rule behind a match.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GrammarRule {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub issue_type: String,
}

/// One grammar or style finding. `offset` and `length` count `char`s of the checked text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrammarMatch {
    pub offset: usize,
    pub length: usize,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub short_message: Option<String>,
    #[serde(default)]
    pub replacements: Vec<String>,
    #[serde(default)]
    pub rule: GrammarRule,
}

/// `POST /v1/grammar/check`: the language LanguageTool used and what it found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrammarResult {
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub matches: Vec<GrammarMatch>,
}

/// Why grammar checking didn't happen. The messages are English keys the UI translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrammarError {
    /// The server couldn't be reached or didn't answer.
    Offline,
    /// No LanguageTool is set up on the server, or it doesn't answer (`503`).
    Unavailable,
    /// More than the server allows a minute for one account (`429`).
    RateLimited,
    /// No session, or it ended (`401`).
    SignedOut,
    /// The account may not use the apps (`403`).
    NoAccess,
    /// The text is longer than [`MAX_TEXT_CHARS`].
    TooLong,
    /// The server refused the request (`400`); its message.
    Rejected(String),
    /// The server failed or answered something unexpected.
    Server(String),
}

impl std::fmt::Display for GrammarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GrammarError::Offline => f.write_str("Grammar checking is paused: the TuraOffice server can't be reached."),
            GrammarError::Unavailable => f.write_str("Grammar checking isn't set up on the TuraOffice server."),
            GrammarError::RateLimited => f.write_str("Grammar checking is paused for a minute: too many checks."),
            GrammarError::SignedOut => f.write_str("Sign in to TuraOffice to check grammar."),
            GrammarError::NoAccess => f.write_str("This account can't use grammar checking."),
            GrammarError::TooLong => f.write_str("The text is too long to check for grammar at once."),
            GrammarError::Rejected(m) | GrammarError::Server(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for GrammarError {}

impl GrammarError {
    /// A short name for automation: `offline`, `unavailable`, `rateLimited`, `signedOut`,
    /// `noAccess`, `tooLong`, `rejected` or `server`.
    pub fn kind(&self) -> &'static str {
        match self {
            GrammarError::Offline => "offline",
            GrammarError::Unavailable => "unavailable",
            GrammarError::RateLimited => "rateLimited",
            GrammarError::SignedOut => "signedOut",
            GrammarError::NoAccess => "noAccess",
            GrammarError::TooLong => "tooLong",
            GrammarError::Rejected(_) => "rejected",
            GrammarError::Server(_) => "server",
        }
    }

    fn of_transport(e: Error) -> GrammarError {
        match e {
            Error::Unreachable(_) | Error::Timeout => GrammarError::Offline,
            Error::NotSignedIn => GrammarError::SignedOut,
            Error::NoAppAccess => GrammarError::NoAccess,
            Error::Unavailable => GrammarError::Unavailable,
            other => GrammarError::Server(other.to_string()),
        }
    }
}

/// Whether `code` is a language code the server may take: `auto`, or letters, digits and `-`
/// (`en-US`, `de-DE-x-simple-language`), at most 35 characters.
pub fn check_language(code: &str) -> bool {
    code == AUTO
        || (!code.is_empty()
            && code.len() <= 35
            && code.starts_with(|c: char| c.is_ascii_alphabetic())
            && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

const UNEXPECTED: &str = "The TuraOffice server answered something unexpected.";

/// The error an answer means, or `None` for a success.
fn error_of(status: u16, v: &Value) -> Option<GrammarError> {
    let message = || v.get("error").and_then(Value::as_str).map(str::to_string);
    Some(match status {
        200..=299 => return None,
        401 => GrammarError::SignedOut,
        403 => GrammarError::NoAccess,
        429 => GrammarError::RateLimited,
        503 => GrammarError::Unavailable,
        400..=499 => GrammarError::Rejected(message().unwrap_or_else(|| "The TuraOffice server refused the grammar check.".into())),
        _ => GrammarError::Server(message().unwrap_or_else(|| format!("The TuraOffice server answered with status {status}."))),
    })
}

/// The matches of `result` that fit `chars` characters of text, each with at most
/// [`MAX_REPLACEMENTS`] replacements: a server bug can't put an underline past the text.
fn sanitized(mut result: GrammarResult, chars: usize) -> GrammarResult {
    result.matches.retain(|m| m.length > 0 && m.offset.checked_add(m.length).is_some_and(|end| end <= chars));
    for m in &mut result.matches {
        m.replacements.truncate(MAX_REPLACEMENTS);
    }
    result
}

/// The grammar API over a [`Transport`].
#[derive(Clone)]
pub struct Grammar {
    transport: Arc<dyn Transport>,
}

impl Grammar {
    pub fn new(transport: Arc<dyn Transport>) -> Grammar {
        Grammar { transport }
    }

    async fn value(&self, request: Request) -> Result<Value, GrammarError> {
        let r = self.transport.send(request).await.map_err(GrammarError::of_transport)?;
        let v = r.value();
        match error_of(r.status, &v) {
            Some(e) => Err(e),
            None => Ok(v),
        }
    }

    /// `GET /v1/grammar`.
    pub async fn status(&self) -> Result<GrammarStatus, GrammarError> {
        let v = self.value(Request::new(Method::Get, "/v1/grammar")).await?;
        serde_json::from_value(v).map_err(|_| GrammarError::Server(UNEXPECTED.into()))
    }

    /// `POST /v1/grammar/check`: the matches in `text`, in `language` (a code, or [`AUTO`]).
    pub async fn check(&self, text: &str, language: &str) -> Result<GrammarResult, GrammarError> {
        let chars = text.chars().count();
        if chars > MAX_TEXT_CHARS {
            return Err(GrammarError::TooLong);
        }
        let language = if check_language(language) { language } else { AUTO };
        let body = json!({"text": text, "language": language});
        let v = self.value(Request::new(Method::Post, "/v1/grammar/check").json(&body)).await?;
        let result: GrammarResult = serde_json::from_value(v).map_err(|_| GrammarError::Server(UNEXPECTED.into()))?;
        Ok(sanitized(result, chars))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::docs::block_on;
    use crate::fake_grammar::FakeGrammar;

    #[test]
    fn a_check_sends_the_text_and_language_and_reads_char_offsets() {
        let fake = FakeGrammar::new();
        fake.add_rule("their is", "Did you mean “there is”?", &["there is"]);
        let grammar = Grammar::new(Arc::new(fake.clone()));
        // An emoji (outside the BMP) before the match: offsets count chars, not UTF-16 units.
        let text = "😀 their is a cat";
        let r = block_on(grammar.check(text, "en-US")).unwrap();
        assert_eq!(r.language, "en-US");
        assert_eq!(r.matches.len(), 1);
        let m = &r.matches[0];
        assert_eq!((m.offset, m.length), (2, 8));
        assert_eq!(text.chars().skip(m.offset).take(m.length).collect::<String>(), "their is");
        assert_eq!(m.replacements, vec!["there is".to_string()]);
        let sent = fake.requests();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].method, Method::Post);
        assert_eq!(sent[0].path, "/v1/grammar/check");
        let body: Value = serde_json::from_slice(sent[0].body.as_deref().unwrap()).unwrap();
        assert_eq!(body, json!({"text": text, "language": "en-US"}));
    }

    #[test]
    fn status_reports_availability_and_languages() {
        let fake = FakeGrammar::new();
        let grammar = Grammar::new(Arc::new(fake.clone()));
        let s = block_on(grammar.status()).unwrap();
        assert!(s.available);
        assert!(s.languages.iter().any(|l| l.code == "en-US"));
        fake.set_available(false);
        assert!(!block_on(grammar.status()).unwrap().available);
    }

    #[test]
    fn failures_are_quiet_kinds() {
        let fake = FakeGrammar::new();
        let grammar = Grammar::new(Arc::new(fake.clone()));
        fake.set_available(false);
        assert_eq!(block_on(grammar.check("x", "auto")).unwrap_err(), GrammarError::Unavailable);
        fake.set_available(true);
        fake.answer_with(Some(429));
        assert_eq!(block_on(grammar.check("x", "auto")).unwrap_err(), GrammarError::RateLimited);
        fake.answer_with(Some(401));
        assert_eq!(block_on(grammar.check("x", "auto")).unwrap_err().kind(), "signedOut");
        fake.answer_with(None);
        fake.set_down(true);
        assert_eq!(block_on(grammar.check("x", "auto")).unwrap_err(), GrammarError::Offline);
    }

    #[test]
    fn too_long_text_is_refused_before_sending() {
        let fake = FakeGrammar::new();
        let grammar = Grammar::new(Arc::new(fake.clone()));
        let text = "é".repeat(MAX_TEXT_CHARS + 1);
        assert_eq!(block_on(grammar.check(&text, "auto")).unwrap_err(), GrammarError::TooLong);
        assert!(fake.requests().is_empty());
        // Exactly the limit, in chars (more than 20,000 bytes), is sent.
        assert!(block_on(grammar.check(&"é".repeat(MAX_TEXT_CHARS), "auto")).is_ok());
    }

    #[test]
    fn a_bad_language_code_becomes_auto_and_bad_matches_are_dropped() {
        assert!(check_language("en-US") && check_language("auto") && check_language("de-DE-x-simple-language"));
        assert!(!check_language("") && !check_language("en US") && !check_language("../x") && !check_language("-en"));
        let result = GrammarResult {
            language: "en-US".into(),
            matches: vec![
                GrammarMatch { offset: 0, length: 2, replacements: (0..9).map(|i| i.to_string()).collect(), ..GrammarMatch::default() },
                GrammarMatch { offset: 3, length: 9, ..GrammarMatch::default() },
                GrammarMatch { offset: 1, length: 0, ..GrammarMatch::default() },
                GrammarMatch { offset: usize::MAX, length: 2, ..GrammarMatch::default() },
            ],
        };
        let kept = sanitized(result, 5);
        assert_eq!(kept.matches.len(), 1);
        assert_eq!(kept.matches[0].replacements.len(), MAX_REPLACEMENTS);
        let fake = FakeGrammar::new();
        let grammar = Grammar::new(Arc::new(fake.clone()));
        block_on(grammar.check("x", "en US")).unwrap();
        let body: Value = serde_json::from_slice(fake.requests()[0].body.as_deref().unwrap()).unwrap();
        assert_eq!(body["language"], "auto");
    }
}
