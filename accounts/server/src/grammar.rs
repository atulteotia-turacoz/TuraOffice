//! Grammar and style checking through the organisation's own LanguageTool server
//! (`docs/grammar-check.md`): `GET /v1/grammar` says whether it is set up and which languages it
//! knows, `POST /v1/grammar/check` checks a text.
//!
//! LanguageTool runs as a separate program on the same machine (its official server, unchanged);
//! this module only speaks its HTTP API (`/v2/check`, `/v2/languages`). Its offsets count UTF-16
//! code units; the apps get offsets in Unicode scalar values (Rust `char`s). The text and the
//! matches never reach the log.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::store::{Store, User};
use crate::{App, Early, documents};

/// The longest text checked at once, in characters.
pub const MAX_TEXT_CHARS: usize = 20_000;
/// Checks one account may ask for in [`CHECK_WINDOW`].
pub const CHECKS_PER_WINDOW: u32 = 120;
/// The window [`CHECKS_PER_WINDOW`] counts in.
pub const CHECK_WINDOW: Duration = Duration::from_secs(60);
/// How long LanguageTool may take to answer.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// The most replacements kept for one match.
pub const MAX_REPLACEMENTS: usize = 5;
/// The largest check request read: room for [`MAX_TEXT_CHARS`] characters however they are
/// escaped in JSON (`\u0000` is 6 bytes), so a too-long text is told so rather than cut off.
pub const MAX_CHECK_BODY: usize = 256 * 1024;
/// How long LanguageTool's list of languages is kept after it answered.
const LANGUAGES_TTL: Duration = Duration::from_secs(60);
/// The largest answer read from LanguageTool.
const MAX_ANSWER: u64 = 8 * 1024 * 1024;

const NOT_SET_UP: &str = "Grammar checking isn't set up on this server.";
const NOT_ANSWERING: &str = "The grammar checker isn't answering. Try again in a moment.";

/// A language LanguageTool checks: its code (`en-US`) and name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Language {
    pub code: String,
    pub name: String,
}

/// One finding, as the API gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Match {
    /// Where it starts, in `char`s of the text.
    pub offset: usize,
    /// How long it is, in `char`s.
    pub length: usize,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_message: Option<String>,
    pub replacements: Vec<String>,
    pub rule: Rule,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Rule {
    pub id: String,
    /// LanguageTool's category id, such as `GRAMMAR` or `TYPOS`.
    pub category: String,
    /// LanguageTool's issue type, such as `grammar`, `misspelling` or `style`.
    pub issue_type: String,
}

/// A checked text: the language used (the one found, for `auto`) and the matches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Checked {
    pub language: String,
    pub matches: Vec<Match>,
}

/// Why a check didn't come back.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// LanguageTool refused the language.
    BadLanguage,
    /// LanguageTool didn't answer, or not usefully; the reason holds no text.
    Down(String),
}

impl Failure {
    /// Why, for the log (never the text).
    pub fn reason(&self) -> &str {
        match self {
            Failure::BadLanguage => "it refused the language",
            Failure::Down(why) => why,
        }
    }
}

// LanguageTool's answers: only the fields used, everything else ignored.

#[derive(Deserialize)]
struct LtAnswer {
    #[serde(default)]
    language: Option<LtLanguage>,
    #[serde(default)]
    matches: Vec<LtMatch>,
}

#[derive(Deserialize)]
struct LtLanguage {
    #[serde(default)]
    code: String,
    #[serde(default, rename = "detectedLanguage")]
    detected: Option<LtCode>,
}

#[derive(Deserialize)]
struct LtCode {
    #[serde(default)]
    code: String,
}

#[derive(Deserialize)]
struct LtMatch {
    #[serde(default)]
    message: String,
    #[serde(default, rename = "shortMessage")]
    short_message: String,
    #[serde(default)]
    replacements: Vec<LtReplacement>,
    offset: usize,
    length: usize,
    #[serde(default)]
    rule: LtRule,
}

#[derive(Deserialize)]
struct LtReplacement {
    #[serde(default)]
    value: String,
}

#[derive(Deserialize, Default)]
struct LtRule {
    #[serde(default)]
    id: String,
    #[serde(default, rename = "issueType")]
    issue_type: String,
    #[serde(default)]
    category: LtCategory,
}

#[derive(Deserialize, Default)]
struct LtCategory {
    #[serde(default)]
    id: String,
}

#[derive(Deserialize)]
struct LtListed {
    #[serde(default)]
    name: String,
    #[serde(default)]
    code: String,
    #[serde(default, rename = "longCode")]
    long_code: String,
}

/// Turns UTF-16 offsets into `char` offsets in one text.
pub struct Utf16Index {
    /// Where each `char` starts, in UTF-16 code units.
    starts: Vec<usize>,
}

impl Utf16Index {
    pub fn new(text: &str) -> Utf16Index {
        let mut starts = Vec::with_capacity(text.len());
        let mut at = 0;
        for c in text.chars() {
            starts.push(at);
            at += c.len_utf16();
        }
        Utf16Index { starts }
    }

    /// The `char` offset of the UTF-16 offset `u`: the number of `char`s that start before it
    /// (an offset inside a surrogate pair moves past that `char`; past the end is the end).
    pub fn char_offset(&self, u: usize) -> usize {
        self.starts.partition_point(|&s| s < u)
    }

    /// A UTF-16 (offset, length) as a `char` (offset, length).
    pub fn span(&self, offset: usize, length: usize) -> (usize, usize) {
        let start = self.char_offset(offset);
        let end = self.char_offset(offset.saturating_add(length)).max(start);
        (start, end - start)
    }
}

/// Whether `code` looks like a language code LanguageTool takes: `auto`, or `xx`/`xxx` and up to
/// a few parts of letters and digits (`en-US`, `ca-ES-valencia`, `de-DE-x-simple-language`).
pub fn valid_language(code: &str) -> bool {
    if code == "auto" {
        return true;
    }
    if code.is_empty() || code.len() > 40 {
        return false;
    }
    let mut parts = code.split('-');
    let first_ok = parts.next().is_some_and(|p| (2..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphabetic()));
    first_ok && parts.all(|p| (1..=16).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// LanguageTool's answer to `/v2/check` for `text`, in the API's shape.
pub fn convert(text: &str, requested: &str, answer: &[u8]) -> Result<Checked, Failure> {
    // serde's messages can quote the answer, so the reason is kept plain.
    let a: LtAnswer = serde_json::from_slice(answer).map_err(|_| Failure::Down("its answer to a check isn't the expected JSON".into()))?;
    let index = Utf16Index::new(text);
    let matches = a
        .matches
        .into_iter()
        .map(|m| {
            let (offset, length) = index.span(m.offset, m.length);
            Match {
                offset,
                length,
                message: m.message,
                short_message: Some(m.short_message).filter(|s| !s.is_empty()),
                replacements: m.replacements.into_iter().map(|r| r.value).take(MAX_REPLACEMENTS).collect(),
                rule: Rule { id: m.rule.id, category: m.rule.category.id, issue_type: m.rule.issue_type },
            }
        })
        .collect();
    let language = a
        .language
        .and_then(|l| {
            let detected = l.detected.map(|d| d.code).filter(|c| !c.is_empty());
            if requested == "auto" { detected.or(Some(l.code)) } else { Some(l.code).filter(|c| !c.is_empty()).or(detected) }
        })
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| requested.to_string());
    Ok(Checked { language, matches })
}

/// LanguageTool's answer to `/v2/languages`: each long code once, in its order.
pub fn convert_languages(answer: &[u8]) -> Result<Vec<Language>, Failure> {
    let listed: Vec<LtListed> = serde_json::from_slice(answer).map_err(|_| Failure::Down("its list of languages isn't the expected JSON".into()))?;
    let mut out: Vec<Language> = Vec::new();
    for l in listed {
        let code = if l.long_code.is_empty() { l.code } else { l.long_code };
        if !code.is_empty() && !out.iter().any(|o| o.code == code) {
            out.push(Language { code, name: l.name });
        }
    }
    Ok(out)
}

/// The LanguageTool server at one address.
pub struct LanguageTool {
    base: String,
    agent: ureq::Agent,
    languages: Mutex<Option<(Instant, Arc<Vec<Language>>)>>,
}

impl LanguageTool {
    /// LanguageTool at `url` (`http://127.0.0.1:8010`). No proxy from the environment is used:
    /// the text goes straight to it.
    pub fn new(url: &str) -> LanguageTool {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(None)
            .timeout_global(Some(TIMEOUT))
            .user_agent("turaoffice-server")
            .build()
            .into();
        LanguageTool { base: url.trim().trim_end_matches('/').to_string(), agent, languages: Mutex::new(None) }
    }

    /// The languages it checks; kept for a minute after it answered.
    pub async fn languages(&self) -> Result<Arc<Vec<Language>>, Failure> {
        let now = Instant::now();
        if let Some((at, list)) = self.languages.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
            && now.saturating_duration_since(*at) < LANGUAGES_TTL
        {
            return Ok(list.clone());
        }
        let (agent, url) = (self.agent.clone(), format!("{}/v2/languages", self.base));
        let (status, body) = blocking(move || read(agent.get(&url).header("Accept", "application/json").call())).await?;
        if status != 200 {
            return Err(Failure::Down(format!("it answered {status} to the list of languages")));
        }
        let list = Arc::new(convert_languages(&body)?);
        *self.languages.lock().unwrap_or_else(PoisonError::into_inner) = Some((now, list.clone()));
        Ok(list)
    }

    /// Checks `text` in `language` (a code or `auto`).
    pub async fn check(&self, text: String, language: String) -> Result<Checked, Failure> {
        let (agent, url) = (self.agent.clone(), format!("{}/v2/check", self.base));
        let (t, l) = (text.clone(), language.clone());
        let (status, body) = blocking(move || {
            let form = [("text", t.as_str()), ("language", l.as_str())];
            read(agent.post(&url).header("Accept", "application/json").send_form(form))
        })
        .await?;
        match status {
            200 => convert(&text, &language, &body),
            400 => Err(Failure::BadLanguage),
            s => Err(Failure::Down(format!("it answered {s} to a check"))),
        }
    }
}

/// The status and body of an answer, or why there was none.
fn read(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<(u16, Vec<u8>), Failure> {
    let mut r = r.map_err(|e| Failure::Down(format!("it can't be reached: {e}")))?;
    let status = r.status().as_u16();
    let body = r.body_mut().with_config().limit(MAX_ANSWER).read_to_vec().map_err(|e| Failure::Down(format!("its answer can't be read: {e}")))?;
    Ok((status, body))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, Failure> + Send + 'static) -> Result<T, Failure> {
    tokio::task::spawn_blocking(f).await.unwrap_or_else(|e| Err(Failure::Down(format!("the request task failed: {e}"))))
}

fn coded(status: StatusCode, message: &str, code: &str) -> Response {
    (status, Json(json!({ "error": message, "code": code }))).into_response()
}

fn unavailable(message: &str) -> Response {
    coded(StatusCode::SERVICE_UNAVAILABLE, message, "unavailable")
}

/// The caller, when the account may use at least one app.
async fn checker<S: Store>(app: &App<S>, method: &Method, headers: &HeaderMap) -> Result<User, Early> {
    let me = documents::caller(app, method, headers).await?;
    if me.usable_apps().is_empty() {
        return Err(Box::new(coded(StatusCode::FORBIDDEN, "This account can't use any TuraOffice app.", crate::NO_APP_ACCESS_CODE)));
    }
    Ok(me)
}

async fn status<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap) -> Response {
    if let Err(r) = checker(&app, &method, &headers).await {
        return *r;
    }
    let languages = match &app.languagetool {
        Some(lt) => match lt.languages().await {
            Ok(l) => Some(l),
            Err(e) => {
                log::warn!("LanguageTool: {}", e.reason());
                None
            }
        },
        None => None,
    };
    match languages {
        Some(l) => Json(json!({ "available": true, "languages": *l })).into_response(),
        None => Json(json!({ "available": false, "languages": [] })).into_response(),
    }
}

#[derive(Deserialize)]
struct CheckReq {
    text: String,
    language: String,
}

async fn check<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    body: Result<Json<CheckReq>, JsonRejection>,
) -> Response {
    let me = match checker(&app, &method, &headers).await {
        Ok(me) => me,
        Err(r) => return *r,
    };
    let too_long = || coded(StatusCode::BAD_REQUEST, "The text is too long to check at once (20,000 characters at most).", "too_long");
    let req = match body {
        Ok(Json(req)) => req,
        // Past the body limit the text is too long whatever else is wrong.
        Err(r) if r.status() == StatusCode::PAYLOAD_TOO_LARGE => return too_long(),
        Err(r) => return crate::bad_json(r),
    };
    if req.text.chars().count() > MAX_TEXT_CHARS {
        return too_long();
    }
    let language = req.language.trim().to_string();
    let bad_language = || coded(StatusCode::BAD_REQUEST, "The grammar checker doesn't know that language.", "bad_language");
    if !valid_language(&language) {
        return bad_language();
    }
    let Some(lt) = &app.languagetool else {
        return unavailable(NOT_SET_UP);
    };
    let (key, now) = (format!("g:{}", me.id), Instant::now());
    if app.grammar_checks.blocked(&key, now) {
        return coded(StatusCode::TOO_MANY_REQUESTS, "Too many grammar checks. Wait a moment and try again.", "rate_limited");
    }
    app.grammar_checks.failed(&key, now);
    if req.text.trim().is_empty() {
        return Json(Checked { language, matches: Vec::new() }).into_response();
    }
    match lt.check(req.text, language).await {
        Ok(c) => Json(c).into_response(),
        Err(Failure::BadLanguage) => bad_language(),
        Err(e) => {
            log::warn!("LanguageTool: {}", e.reason());
            unavailable(NOT_ANSWERING)
        }
    }
}

/// The grammar routes. A check's body may be up to [`MAX_CHECK_BODY`]; the rest keep the 16 KiB
/// limit.
pub fn routes<S: Store>() -> Router<Arc<App<S>>> {
    Router::new().route("/v1/grammar", get(status::<S>)).route("/v1/grammar/check", post(check::<S>).layer(DefaultBodyLimit::max(MAX_CHECK_BODY)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_offsets_become_char_offsets() {
        // "a😀b": 😀 is one char, two UTF-16 units.
        let i = Utf16Index::new("a😀b");
        assert_eq!(i.span(0, 1), (0, 1));
        assert_eq!(i.span(1, 2), (1, 1));
        assert_eq!(i.span(3, 1), (2, 1));
        // Inside the surrogate pair moves past it; past the end is the end.
        assert_eq!(i.char_offset(2), 2);
        assert_eq!(i.span(10, 5), (3, 0));
        // BMP text outside ASCII is one unit per char.
        let i = Utf16Index::new("é中x");
        assert_eq!(i.span(2, 1), (2, 1));
        assert_eq!(Utf16Index::new("").span(0, 3), (0, 0));
    }

    #[test]
    fn answers_keep_only_the_contracts_fields() {
        let text = "𝔘 teh 👍🏽 teh";
        let answer = json!({
            "software": {"name": "LanguageTool"},
            "language": {"name": "English (US)", "code": "en-US", "detectedLanguage": {"code": "en-GB"}},
            "matches": [
                {"message": "Typo", "shortMessage": "", "offset": 3, "length": 3,
                 "replacements": [{"value": "the"}, {"value": "ten"}, {"value": "tea"}, {"value": "tech"}, {"value": "Ted"}, {"value": "tee"}],
                 "context": {"text": "…"}, "sentence": "…",
                 "rule": {"id": "MORFOLOGIK_RULE_EN_US", "description": "Possible spelling mistake", "issueType": "misspelling", "category": {"id": "TYPOS", "name": "Possible Typo"}}},
                {"message": "Again", "shortMessage": "Spelling", "offset": 12, "length": 3, "replacements": [], "rule": {"id": "R", "issueType": "x", "category": {"id": "C"}}}
            ]
        });
        let c = convert(text, "en-US", answer.to_string().as_bytes()).unwrap();
        assert_eq!(c.language, "en-US");
        assert_eq!((c.matches[0].offset, c.matches[0].length), (2, 3));
        assert_eq!(c.matches[0].replacements, vec!["the", "ten", "tea", "tech", "Ted"]);
        assert_eq!(c.matches[0].short_message, None);
        assert_eq!(c.matches[0].rule, Rule { id: "MORFOLOGIK_RULE_EN_US".into(), category: "TYPOS".into(), issue_type: "misspelling".into() });
        let chars: Vec<char> = text.chars().collect();
        let m = &c.matches[1];
        assert_eq!(chars[m.offset..m.offset + m.length].iter().collect::<String>(), "teh");
        assert_eq!(m.short_message.as_deref(), Some("Spelling"));
        let v = serde_json::to_value(&c.matches[0]).unwrap();
        assert!(v.get("short_message").is_none() && v.get("context").is_none());
        // For auto, the language found.
        assert_eq!(convert(text, "auto", answer.to_string().as_bytes()).unwrap().language, "en-GB");
        assert!(matches!(convert(text, "auto", b"<html>"), Err(Failure::Down(_))));
    }

    #[test]
    fn language_codes() {
        for ok in ["auto", "en", "en-US", "de-DE", "ca-ES-valencia", "de-DE-x-simple-language", "ast-ES"] {
            assert!(valid_language(ok), "{ok}");
        }
        for bad in ["", "e", "english", "en_US", "en-", "en US", "12-US", "en-US;x", &"en-".repeat(20)] {
            assert!(!valid_language(bad), "{bad}");
        }
    }

    #[test]
    fn languages_are_listed_once_by_long_code() {
        let answer = br#"[{"name":"English","code":"en","longCode":"en"},{"name":"English (US)","code":"en","longCode":"en-US"},{"name":"English (US)","code":"en","longCode":"en-US"},{"name":"Old","code":"xx"}]"#;
        let l = convert_languages(answer).unwrap();
        assert_eq!(l.iter().map(|l| l.code.as_str()).collect::<Vec<_>>(), vec!["en", "en-US", "xx"]);
    }
}
