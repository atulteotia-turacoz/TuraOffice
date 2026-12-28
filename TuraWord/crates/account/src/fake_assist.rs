//! The AI assistant API in memory, for tests here and in the engine and the window (feature
//! `test-support`). It follows the server contract: `GET /v1/assist` gives the status it was set
//! up with, `POST /v1/assist` answers with a reply it was given for the action (else
//! `"<action>: <text>"`), and it can be made to answer as a server that is off (403
//! `assist_disabled`), has no key for the person (412 `no_key`), is out of reach, or fails.

use std::collections::HashMap;
use std::future::ready;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use crate::documents::{Body, DocError, Method, Reply, Request, Response, Transport};

#[derive(Default)]
struct State {
    enabled: bool,
    providers: Vec<String>,
    notice: String,
    /// Replies by action.
    replies: HashMap<String, String>,
    /// Every request answers with this status and error code when set.
    fail: Option<(u16, String)>,
    offline: bool,
    /// The bodies of every `POST /v1/assist`, in order.
    asked: Vec<Value>,
}

/// A shared in-memory assistant: clones see the same state.
#[derive(Clone)]
pub struct FakeAssist {
    state: Arc<Mutex<State>>,
}

impl Default for FakeAssist {
    fn default() -> FakeAssist {
        FakeAssist::new()
    }
}

impl FakeAssist {
    /// An assistant that is on, with a Claude key saved.
    pub fn new() -> FakeAssist {
        FakeAssist {
            state: Arc::new(Mutex::new(State {
                enabled: true,
                providers: vec!["claude".into()],
                notice: "Text you send goes to the AI provider you choose.".into(),
                ..State::default()
            })),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The providers the person has keys for.
    pub fn with_providers(self, providers: &[&str]) -> FakeAssist {
        self.state().providers = providers.iter().map(|p| (*p).to_string()).collect();
        self
    }

    /// Answers `action` with `text`.
    pub fn reply(self, action: &str, text: &str) -> FakeAssist {
        self.state().replies.insert(action.into(), text.into());
        self
    }

    /// Every request answers `status` with error `code` from now on (`None`: normally again).
    pub fn fail_with(&self, failure: Option<(u16, &str)>) {
        self.state().fail = failure.map(|(s, c)| (s, c.to_string()));
    }

    /// Nothing reaches the server (`true`) or it does again.
    pub fn set_offline(&self, offline: bool) {
        self.state().offline = offline;
    }

    /// The body of every request sent so far, in order.
    pub fn asked(&self) -> Vec<Value> {
        self.state().asked.clone()
    }

    fn answer(&self, r: &Request) -> Result<Response, DocError> {
        let mut s = self.state();
        if s.offline {
            return Err(DocError::Offline("the fake server is out of reach".into()));
        }
        if let Some((status, code)) = &s.fail {
            return Ok(Response::json(*status, &json!({"error": code, "message": "refused"})));
        }
        match (r.method, r.route()) {
            (Method::Get, "/v1/assist") => {
                let own = |p: &str| s.providers.iter().any(|x| x == p);
                Ok(Response::json(
                    200,
                    &json!({"enabled": s.enabled, "providers": s.providers, "preferred": s.providers.first(),
                        "own_keys": {"claude": own("claude"), "openai": own("openai")}, "org_key": false, "notice": s.notice}),
                ))
            }
            (Method::Post, "/v1/assist") => {
                let Body::Json(body) = &r.body else { return Ok(Response::json(400, &json!({"error": "bad_request"}))) };
                if s.providers.is_empty() {
                    return Ok(Response::json(412, &json!({"error": "no_key", "message": "no key"})));
                }
                s.asked.push(body.clone());
                let action = body.get("action").and_then(Value::as_str).unwrap_or_default().to_string();
                let text = body.get("text").and_then(Value::as_str).unwrap_or_default();
                let provider =
                    body.get("provider").and_then(Value::as_str).map(str::to_string).or_else(|| s.providers.first().cloned()).unwrap_or_default();
                let reply = s.replies.get(&action).cloned().unwrap_or_else(|| format!("{action}: {text}"));
                Ok(Response::json(200, &json!({"text": reply, "provider": provider, "model": "fake-model"})))
            }
            _ => Ok(Response::json(404, &json!({"error": "not_found"}))),
        }
    }
}

impl Transport for FakeAssist {
    fn send(&self, request: Request) -> Reply<'_> {
        Box::pin(ready(self.answer(&request)))
    }
}
