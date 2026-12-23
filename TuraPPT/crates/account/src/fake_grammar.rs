//! The grammar API in memory, for tests in this crate, the engine and the window (feature
//! `test-support`). It follows `docs/grammar-check.md`: `GET /v1/grammar` and
//! `POST /v1/grammar/check` with char offsets. Its "LanguageTool" flags each occurrence of the
//! phrases a test adds with [`FakeGrammar::add_rule`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use crate::Error;
use crate::docs::{Method, Pending, Request, Response, Transport};
use crate::grammar::MAX_TEXT_CHARS;

#[derive(Default)]
struct State {
    /// (phrase, message, replacements)
    rules: Vec<(String, String, Vec<String>)>,
    /// Every request, oldest first.
    log: Vec<Request>,
    /// Answer every request with this status (and no matches).
    status: Option<u16>,
}

/// An in-memory grammar server. Clones share it.
#[derive(Clone)]
pub struct FakeGrammar {
    state: Arc<Mutex<State>>,
    available: Arc<AtomicBool>,
    down: Arc<AtomicBool>,
}

impl Default for FakeGrammar {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeGrammar {
    /// A server whose LanguageTool is set up and flags nothing yet.
    pub fn new() -> FakeGrammar {
        FakeGrammar { state: Arc::default(), available: Arc::new(AtomicBool::new(true)), down: Arc::default() }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Flags every occurrence of `phrase` with `message` and `replacements` (rule id
    /// `FAKE_<n>`, category `GRAMMAR`, issue type `grammar`).
    pub fn add_rule(&self, phrase: &str, message: &str, replacements: &[&str]) {
        self.lock().rules.push((phrase.into(), message.into(), replacements.iter().map(|r| (*r).to_string()).collect()));
    }

    /// Whether LanguageTool is set up (without it, checks answer 503).
    pub fn set_available(&self, on: bool) {
        self.available.store(on, Ordering::SeqCst);
    }

    /// While down, every request fails as if the server couldn't be reached.
    pub fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    /// Every request is answered with `status` (e.g. 429), or normally for `None`.
    pub fn answer_with(&self, status: Option<u16>) {
        self.lock().status = status;
    }

    /// The requests received so far.
    pub fn requests(&self) -> Vec<Request> {
        self.lock().log.clone()
    }

    /// The texts sent to `POST /v1/grammar/check` so far.
    pub fn checked_texts(&self) -> Vec<String> {
        self.lock()
            .log
            .iter()
            .filter(|r| r.path == "/v1/grammar/check")
            .filter_map(|r| serde_json::from_slice::<Value>(r.body.as_deref()?).ok()?.get("text")?.as_str().map(str::to_string))
            .collect()
    }

    fn answer(&self, request: &Request) -> Response {
        let mut s = self.lock();
        s.log.push(request.clone());
        if let Some(status) = s.status {
            return Response::json(status, &json!({"error": "fake failure"}));
        }
        let available = self.available.load(Ordering::SeqCst);
        match (request.method, request.path.as_str()) {
            (Method::Get, "/v1/grammar") => {
                let languages =
                    if available { json!([{"code": "en-US", "name": "English (US)"}, {"code": "de-DE", "name": "German"}]) } else { json!([]) };
                Response::json(200, &json!({"available": available, "languages": languages}))
            }
            (Method::Post, "/v1/grammar/check") => {
                if !available {
                    return Response::json(503, &json!({"error": "unavailable", "code": "unavailable"}));
                }
                let body: Value = request.body.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or(Value::Null);
                let text = body["text"].as_str().unwrap_or_default();
                if text.chars().count() > MAX_TEXT_CHARS {
                    return Response::json(400, &json!({"error": "too long"}));
                }
                let language = body["language"].as_str().unwrap_or("auto");
                let chars: Vec<char> = text.chars().collect();
                let mut matches = Vec::new();
                for (n, (phrase, message, replacements)) in s.rules.iter().enumerate() {
                    let needle: Vec<char> = phrase.chars().collect();
                    if needle.is_empty() || needle.len() > chars.len() {
                        continue;
                    }
                    for at in 0..=chars.len() - needle.len() {
                        if chars.get(at..at + needle.len()) == Some(needle.as_slice()) {
                            matches.push(json!({
                                "offset": at, "length": needle.len(), "message": message, "replacements": replacements,
                                "rule": {"id": format!("FAKE_{n}"), "category": "GRAMMAR", "issue_type": "grammar"}
                            }));
                        }
                    }
                }
                let language = if language == "auto" { "en-US" } else { language };
                Response::json(200, &json!({"language": language, "matches": matches}))
            }
            _ => Response::json(404, &json!({"error": "not found"})),
        }
    }
}

impl Transport for FakeGrammar {
    fn send(&self, request: Request) -> Pending<'_, Result<Response, Error>> {
        let answer = if self.down.load(Ordering::SeqCst) { Err(Error::Unreachable("fake server down".into())) } else { Ok(self.answer(&request)) };
        Box::pin(std::future::ready(answer))
    }
}
