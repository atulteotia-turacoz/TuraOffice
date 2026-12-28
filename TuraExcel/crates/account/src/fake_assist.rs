//! The AI assistant API in memory, for tests in this crate, the engine and the window (feature
//! `test-support`). It follows the server's contract: `GET /v1/assist` with the providers and
//! which of them have a key, `POST /v1/assist` with `403 assist_disabled`, `412 no_key` and
//! `413` over [`MAX_TEXT_BYTES`] of text or [`MAX_BODY_BYTES`] of body, and `400 bad_request`
//! for a missing instruction or text and a malformed history. Its "provider" answers with the reply a test set
//! ([`FakeAssist::reply_with`]), else with a fixed text naming the action; for `improve` and
//! `paraphrase` it answers with the text and ` (improved)`, and for an instruction asking for a
//! JSON array with each string of the array in `text` and ` (improved)`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use crate::Error;
use crate::assist::{MAX_BODY_BYTES, MAX_TEXT_BYTES};
use crate::docs::{Method, Pending, Request, Response, Transport};

#[derive(Default)]
struct State {
    /// Every request, oldest first.
    log: Vec<Request>,
    /// Answer every request with this status.
    status: Option<u16>,
    reply: Option<String>,
    keys: (bool, bool),
    enabled: bool,
}

/// An in-memory assistant server. Clones share it.
#[derive(Clone)]
pub struct FakeAssist {
    state: Arc<Mutex<State>>,
    down: Arc<AtomicBool>,
    /// While true, `POST /v1/assist` waits (to test progress and Cancel off the UI thread).
    hold: Arc<(Mutex<bool>, Condvar)>,
}

impl Default for FakeAssist {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeAssist {
    /// A server with the assistant on and a Claude key saved.
    pub fn new() -> FakeAssist {
        let state = State { enabled: true, keys: (true, false), ..State::default() };
        FakeAssist { state: Arc::new(Mutex::new(state)), down: Arc::default(), hold: Arc::default() }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every answer is `text` from now on.
    pub fn reply_with(&self, text: &str) {
        self.lock().reply = Some(text.into());
    }

    /// Which providers have the account's own key.
    pub fn set_keys(&self, claude: bool, openai: bool) {
        self.lock().keys = (claude, openai);
    }

    /// Whether the organisation turned the assistant on.
    pub fn set_enabled(&self, on: bool) {
        self.lock().enabled = on;
    }

    /// While down, every request fails as if the server couldn't be reached.
    pub fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    /// Every request is answered with `status` (e.g. 429), or normally for `None`.
    pub fn answer_with(&self, status: Option<u16>) {
        self.lock().status = status;
    }

    /// While held, `POST /v1/assist` doesn't answer. Only for requests running off the calling
    /// thread.
    pub fn hold(&self, on: bool) {
        let (m, c) = &*self.hold;
        *m.lock().unwrap_or_else(PoisonError::into_inner) = on;
        c.notify_all();
    }

    /// The requests received so far.
    pub fn requests(&self) -> Vec<Request> {
        self.lock().log.clone()
    }

    /// The JSON bodies of the `POST /v1/assist` requests so far.
    pub fn bodies(&self) -> Vec<Value> {
        self.lock().log.iter().filter(|r| r.method == Method::Post).filter_map(|r| serde_json::from_slice::<Value>(r.body.as_deref()?).ok()).collect()
    }

    fn wait_while_held(&self) {
        let (m, c) = &*self.hold;
        let mut held = m.lock().unwrap_or_else(PoisonError::into_inner);
        while *held {
            held = c.wait(held).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn answer(&self, request: &Request) -> Response {
        let mut s = self.lock();
        s.log.push(request.clone());
        if let Some(status) = s.status {
            return Response::json(status, &json!({"error": "fake_failure", "message": "fake failure"}));
        }
        let (claude, openai) = s.keys;
        match (request.method, request.path.as_str()) {
            (Method::Get, "/v1/assist") => Response::json(
                200,
                &json!({"enabled": s.enabled, "providers": ["claude", "openai"], "preferred": null,
                    "own_keys": {"claude": claude, "openai": openai}, "org_key": false,
                    "notice": "Text you send goes to the AI provider you choose."}),
            ),
            (Method::Post, "/v1/assist") => {
                if !s.enabled {
                    return Response::json(403, &json!({"error": "assist_disabled", "message": "off"}));
                }
                let body_len = request.body.as_ref().map_or(0, Vec::len);
                let body: Value = request.body.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or(Value::Null);
                let text_len = body["text"].as_str().map_or(0, str::len) + body["instruction"].as_str().map_or(0, str::len);
                if body_len > MAX_BODY_BYTES || text_len > MAX_TEXT_BYTES {
                    return Response::json(413, &json!({"error": "too_large", "code": "too_large", "message": "too large"}));
                }
                if let Some(e) = bad_request(&body) {
                    return Response::json(400, &json!({"error": "bad_request", "code": "bad_request", "message": e}));
                }
                let provider = body["provider"].as_str().unwrap_or(if claude { "claude" } else { "openai" }).to_string();
                let has = match provider.as_str() {
                    "claude" => claude,
                    "openai" => openai,
                    _ => false,
                };
                if !has {
                    return Response::json(412, &json!({"error": "no_key", "message": "no key"}));
                }
                let action = body["action"].as_str().unwrap_or_default();
                let text = body["text"].as_str().unwrap_or_default();
                let instruction = body["instruction"].as_str().unwrap_or_default();
                let list: Option<Vec<String>> = instruction.contains("JSON array").then(|| serde_json::from_str(text).ok()).flatten();
                let reply = match (&s.reply, action, list) {
                    (Some(r), ..) => r.clone(),
                    (None, _, Some(list)) => json!(list.iter().map(|t| format!("{t} (improved)")).collect::<Vec<_>>()).to_string(),
                    (None, "improve" | "paraphrase", None) => format!("{text} (improved)"),
                    (None, ..) => format!("Fake answer ({action})."),
                };
                Response::json(200, &json!({"text": reply, "provider": provider, "model": "fake-model", "truncated": false}))
            }
            _ => Response::json(404, &json!({"error": "not_found"})),
        }
    }
}

/// What the server refuses with 400: a missing instruction or text, a malformed history.
fn bad_request(body: &Value) -> Option<&'static str> {
    let action = body["action"].as_str().unwrap_or_default();
    let text = body["text"].as_str().unwrap_or_default().trim();
    let instruction = body["instruction"].as_str().unwrap_or_default().trim();
    let needs_text = ["improve", "paraphrase", "shorten", "expand", "formal", "simple", "fluent", "summarize", "continue", "mom"];
    if needs_text.contains(&action) && text.is_empty() {
        return Some("text is required");
    }
    if action == "formula" && instruction.is_empty() {
        return Some("instruction is required");
    }
    if action == "ask" && text.is_empty() && instruction.is_empty() {
        return Some("instruction or text is required");
    }
    if action == "translate" && body["language"].as_str().is_none() {
        return Some("language is required");
    }
    if let Some(h) = body["history"].as_array() {
        let alternating = h.iter().enumerate().all(|(i, t)| t["role"] == if i.is_multiple_of(2) { "user" } else { "assistant" });
        if h.len() > crate::assist::MAX_HISTORY || !h.len().is_multiple_of(2) || !alternating {
            return Some("malformed history");
        }
    }
    None
}

impl Transport for FakeAssist {
    fn send(&self, request: Request) -> Pending<'_, Result<Response, Error>> {
        let answer = if self.down.load(Ordering::SeqCst) {
            Err(Error::Unreachable("fake server down".into()))
        } else {
            if request.method == Method::Post {
                self.wait_while_held();
            }
            Ok(self.answer(&request))
        };
        Box::pin(std::future::ready(answer))
    }
}
