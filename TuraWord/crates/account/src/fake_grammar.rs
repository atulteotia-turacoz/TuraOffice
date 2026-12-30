//! The grammar API in memory, for tests here and in the engine and the window (feature
//! `test-support`). It follows `docs/grammar-check.md`: it flags the words it was told to, with
//! offsets in characters, refuses texts over [`MAX_TEXT_CHARS`], and can be made to answer as a
//! server without grammar checking (503), one that is overloaded (429) or one out of reach.

use std::future::ready;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use crate::documents::{Body, DocError, Method, Reply, Request, Response, Transport};
use crate::grammar::MAX_TEXT_CHARS;

/// A word the fake flags, with what it says and offers.
#[derive(Clone)]
struct Flag {
    word: String,
    category: &'static str,
    issue_type: &'static str,
    rule: String,
    message: String,
    replacements: Vec<String>,
}

#[derive(Default)]
struct State {
    flags: Vec<Flag>,
    available: bool,
    /// Every request answers with this status (and no body) when set.
    fail: Option<u16>,
    offline: bool,
    /// The texts checked, in order.
    checked: Vec<(String, String)>,
    /// `GET /v1/grammar` answers so far.
    status_asked: usize,
    /// Every request that reached the server, answered or refused.
    requests: usize,
}

/// A shared in-memory grammar server: clones see the same state.
#[derive(Clone)]
pub struct FakeGrammar {
    state: Arc<Mutex<State>>,
}

impl Default for FakeGrammar {
    fn default() -> FakeGrammar {
        FakeGrammar::new()
    }
}

impl FakeGrammar {
    /// A server with grammar checking set up that flags nothing yet.
    pub fn new() -> FakeGrammar {
        FakeGrammar { state: Arc::new(Mutex::new(State { available: true, ..State::default() })) }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Flags every `word` (rule `rule`), saying `message` and offering `replacements`.
    pub fn flag(self, word: &str, rule: &str, message: &str, replacements: &[&str]) -> FakeGrammar {
        self.state().flags.push(Flag {
            word: word.into(),
            category: "GRAMMAR",
            issue_type: "grammar",
            rule: rule.into(),
            message: message.into(),
            replacements: replacements.iter().map(|r| (*r).to_string()).collect(),
        });
        self
    }

    /// Flags every `word` as a misspelling, as LanguageTool's spelling rules do: category `TYPOS`,
    /// issue type `misspelling`.
    pub fn flag_misspelling(self, word: &str, replacements: &[&str]) -> FakeGrammar {
        self.flag_as(word, "SPELLING", "TYPOS", "misspelling", replacements)
    }

    /// Flags every `word` with rule `rule` in `category` with `issue_type`, as LanguageTool gives
    /// them: its `EN_A_VS_AN` ("a apple") is category `MISC` with issue type `misspelling`.
    pub fn flag_as(self, word: &str, rule: &str, category: &'static str, issue_type: &'static str, replacements: &[&str]) -> FakeGrammar {
        self.state().flags.push(Flag {
            word: word.into(),
            category,
            issue_type,
            rule: rule.into(),
            message: format!("{rule} on {word}"),
            replacements: replacements.iter().map(|r| (*r).to_string()).collect(),
        });
        self
    }

    /// Whether `GET /v1/grammar` says grammar checking is set up.
    pub fn set_available(&self, available: bool) {
        self.state().available = available;
    }

    /// Every request answers `status` from now on (`None`: normally again).
    pub fn fail_with(&self, status: Option<u16>) {
        self.state().fail = status;
    }

    /// Nothing reaches the server (`true`) or it does again.
    pub fn set_offline(&self, offline: bool) {
        self.state().offline = offline;
    }

    /// The (text, language) of every check so far, in order.
    pub fn checked(&self) -> Vec<(String, String)> {
        self.state().checked.clone()
    }

    /// How many times `GET /v1/grammar` was asked.
    pub fn status_asked(&self) -> usize {
        self.state().status_asked
    }

    /// How many requests reached the server, refused ones included.
    pub fn requests(&self) -> usize {
        self.state().requests
    }

    fn answer(&self, r: &Request) -> Result<Response, DocError> {
        let mut s = self.state();
        s.requests += 1;
        if s.offline {
            return Err(DocError::Offline("the fake server is out of reach".into()));
        }
        if let Some(status) = s.fail {
            return Ok(Response::json(status, &json!({"error": "refused", "code": if status == 503 { "unavailable" } else { "" }})));
        }
        match (r.method, r.route()) {
            (Method::Get, "/v1/grammar") => {
                s.status_asked += 1;
                let languages =
                    if s.available { json!([{"code": "en-US", "name": "English (US)"}, {"code": "de-DE", "name": "German"}]) } else { json!([]) };
                Ok(Response::json(200, &json!({"available": s.available, "languages": languages})))
            }
            (Method::Post, "/v1/grammar/check") => {
                if !s.available {
                    return Ok(Response::json(503, &json!({"error": "not set up", "code": "unavailable"})));
                }
                let Body::Json(body) = &r.body else { return Ok(Response::json(400, &json!({"error": "JSON expected"}))) };
                let text = body.get("text").and_then(Value::as_str).unwrap_or_default().to_string();
                let language = body.get("language").and_then(Value::as_str).unwrap_or_default().to_string();
                if text.chars().count() > MAX_TEXT_CHARS {
                    return Ok(Response::json(400, &json!({"error": "too long"})));
                }
                let mut matches = Vec::new();
                for f in &s.flags {
                    for (at, _) in text.match_indices(f.word.as_str()) {
                        matches.push((
                            text[..at].chars().count(),
                            json!({
                                "offset": text[..at].chars().count(), "length": f.word.chars().count(), "message": f.message,
                                "replacements": f.replacements, "rule": {"id": f.rule, "category": f.category, "issue_type": f.issue_type},
                            }),
                        ));
                    }
                }
                matches.sort_by_key(|(at, _)| *at);
                s.checked.push((text, language.clone()));
                let matches: Vec<Value> = matches.into_iter().map(|(_, m)| m).collect();
                Ok(Response::json(200, &json!({"language": language, "matches": matches})))
            }
            _ => Ok(Response::json(404, &json!({"error": "not found"}))),
        }
    }
}

impl Transport for FakeGrammar {
    fn send(&self, request: Request) -> Reply<'_> {
        Box::pin(ready(self.answer(&request)))
    }
}
