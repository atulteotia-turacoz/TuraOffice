//! The AI assistant API in memory, for tests in this crate, the engine and the window (feature
//! `test-support`). It follows the server contract: `GET /v1/assist` and `POST /v1/assist`. Its
//! "provider" answers each action with the reply a test set with [`FakeAssist::reply_with`], or
//! echoes `<action>: <text>`; [`FakeAssist::fail_with`] makes every request fail with a status and
//! error code (`412 no_key`, `403 assist_disabled`…).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use crate::Error;
use crate::docs::{Method, Pending, Request, Response, Transport};

#[derive(Default)]
struct State {
    replies: HashMap<String, String>,
    log: Vec<Request>,
    failure: Option<(u16, String)>,
    enabled: bool,
    own_claude: bool,
    own_openai: bool,
}

/// An in-memory assistant server. Clones share it.
#[derive(Clone)]
pub struct FakeAssist {
    state: Arc<Mutex<State>>,
    down: Arc<AtomicBool>,
}

impl Default for FakeAssist {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeAssist {
    /// A server where the assistant is on and the user saved a Claude key.
    pub fn new() -> FakeAssist {
        let state = State { enabled: true, own_claude: true, ..State::default() };
        FakeAssist { state: Arc::new(Mutex::new(state)), down: Arc::default() }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Answers `action` with `text`.
    pub fn reply_with(&self, action: &str, text: &str) {
        self.lock().replies.insert(action.into(), text.into());
    }

    /// Every request fails with this status and error code, or is answered normally for `None`.
    pub fn fail_with(&self, failure: Option<(u16, &str)>) {
        self.lock().failure = failure.map(|(s, c)| (s, c.to_string()));
    }

    /// Whether the assistant is on for the account (`GET` says so; `POST` answers 403 when off).
    pub fn set_enabled(&self, on: bool) {
        self.lock().enabled = on;
    }

    /// Which provider keys the user saved (with none, `POST` answers 412 `no_key`).
    pub fn set_keys(&self, claude: bool, openai: bool) {
        let mut s = self.lock();
        s.own_claude = claude;
        s.own_openai = openai;
    }

    /// While down, every request fails as if the server couldn't be reached.
    pub fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    /// The requests received so far.
    pub fn requests(&self) -> Vec<Request> {
        self.lock().log.clone()
    }

    /// The JSON bodies of the `POST /v1/assist` requests so far.
    pub fn bodies(&self) -> Vec<Value> {
        self.lock().log.iter().filter(|r| r.method == Method::Post).filter_map(|r| serde_json::from_slice(r.body.as_deref()?).ok()).collect()
    }

    fn answer(&self, request: &Request) -> Response {
        let mut s = self.lock();
        s.log.push(request.clone());
        if let Some((status, code)) = &s.failure {
            return Response::json(*status, &json!({"error": code, "code": code, "message": format!("fake {code}")}));
        }
        match (request.method, request.path.as_str()) {
            (Method::Get, "/v1/assist") => Response::json(
                200,
                &json!({
                    "enabled": s.enabled, "providers": ["claude", "openai"], "preferred": "claude",
                    "own_keys": {"claude": s.own_claude, "openai": s.own_openai}, "org_key": false,
                    "notice": "The selected text is sent to the AI provider you chose, with your key."
                }),
            ),
            (Method::Post, "/v1/assist") => {
                if !s.enabled {
                    return Response::json(403, &json!({"error": "assist_disabled", "message": "off"}));
                }
                if !s.own_claude && !s.own_openai {
                    return Response::json(412, &json!({"error": "no_key", "message": "no key"}));
                }
                let body: Value = request.body.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or(Value::Null);
                let action = body["action"].as_str().unwrap_or_default();
                let text = body["text"].as_str().unwrap_or_default();
                let provider = body["provider"].as_str().unwrap_or("claude");
                let reply = s.replies.get(action).cloned().unwrap_or_else(|| format!("{action}: {text}"));
                Response::json(200, &json!({"text": reply, "provider": provider, "model": "fake-model"}))
            }
            _ => Response::json(404, &json!({"error": "not_found"})),
        }
    }
}

impl Transport for FakeAssist {
    fn send(&self, request: Request) -> Pending<'_, Result<Response, Error>> {
        let answer = if self.down.load(Ordering::SeqCst) { Err(Error::Unreachable("fake server down".into())) } else { Ok(self.answer(&request)) };
        Box::pin(std::future::ready(answer))
    }
}
