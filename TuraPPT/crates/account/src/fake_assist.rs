//! The AI assistant API in memory, for tests in this crate, the engine and the window (feature
//! `test-support`). It follows the server contract: `GET /v1/assist`, `POST /v1/assist/consent`,
//! `POST /v1/assist/prepare` and `POST /v1/assist`, with the same checks in the same order (on,
//! mode allowed, consent to the current notice version: 1 unless [`FakeAssist::set_notice_version`]
//! raises it). Its "provider" answers each action with the reply a
//! test set with [`FakeAssist::reply_with`], or echoes `<action>: <text>`;
//! [`FakeAssist::fail_with`] makes every request fail with a status and error code (`412 no_key`,
//! `403 assist_disabled`…).
//!
//! It starts with the person's consent given and only the `api_key` mode, as earlier servers
//! behaved; [`FakeAssist::set_consent`] and [`FakeAssist::set_modes`] change that.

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
    consent: bool,
    modes: Vec<String>,
    /// The current notice version ([`NOTICE_VERSION`] at first).
    notice: i64,
    /// The version the person last agreed to.
    agreed: i64,
}

impl State {
    /// Agreed to the current notice: an agreement to an older one doesn't count.
    fn given(&self) -> bool {
        self.consent && self.agreed == self.notice
    }
}

/// The fake's first notice version.
pub const NOTICE_VERSION: i64 = 1;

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
        let state = State {
            enabled: true,
            own_claude: true,
            consent: true,
            modes: vec!["api_key".into()],
            notice: NOTICE_VERSION,
            agreed: NOTICE_VERSION,
            ..State::default()
        };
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

    /// Whether the person agreed to the current notice.
    pub fn set_consent(&self, given: bool) {
        let mut s = self.lock();
        s.consent = given;
        s.agreed = s.notice;
    }

    /// A new notice: everyone must agree again (the earlier agreement no longer counts).
    pub fn set_notice_version(&self, version: i64) {
        self.lock().notice = version;
    }

    /// The modes the administrator allows (`chatgpt_signin`, `api_key`).
    pub fn set_modes(&self, modes: &[&str]) {
        self.lock().modes = modes.iter().map(|m| (*m).to_string()).collect();
    }

    /// The JSON bodies of the requests to `path` so far.
    pub fn bodies_to(&self, path: &str) -> Vec<Value> {
        self.lock()
            .log
            .iter()
            .filter(|r| r.method == Method::Post && r.path == path)
            .filter_map(|r| serde_json::from_slice(r.body.as_deref()?).ok())
            .collect()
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
        self.bodies_to("/v1/assist")
    }

    fn status(s: &State) -> Value {
        let modes: Vec<&String> = if s.enabled { s.modes.iter().collect() } else { Vec::new() };
        let key_mode = s.modes.iter().any(|m| m == "api_key");
        let providers: Vec<&str> = if s.enabled && key_mode { vec!["claude", "openai"] } else { Vec::new() };
        json!({
            "enabled": s.enabled, "disabled_reason": if s.enabled { Value::Null } else { json!("organisation") },
            "modes": modes, "providers": providers, "preferred": "claude",
            "own_keys": {"claude": s.own_claude, "openai": s.own_openai}, "org_key": false,
            "consent": {"given": s.given(), "version": if s.consent { json!(s.agreed) } else { Value::Null },
                        "at": if s.consent { json!(1_767_000_000) } else { Value::Null }},
            "notice_version": s.notice,
            "notice": "The selected text is sent to the AI provider you connect.\n\nCheck your organisation's rules first."
        })
    }

    /// The checks every AI request passes, in the server's order.
    fn gate(s: &State, mode: &str) -> Option<Response> {
        if !s.enabled {
            return Some(Response::json(
                403,
                &json!({"error": "assist_disabled", "code": "assist_disabled", "message": "The AI assistant is turned off for your organisation."}),
            ));
        }
        if !s.modes.iter().any(|m| m == mode) {
            return Some(Response::json(
                403,
                &json!({"error": "mode_not_allowed", "code": "mode_not_allowed", "message": "Not allowed by your administrator."}),
            ));
        }
        if !s.given() {
            return Some(Response::json(
                428,
                &json!({"error": "consent_required", "code": "consent_required", "notice_version": s.notice, "message": "Agree first."}),
            ));
        }
        None
    }

    fn answer(&self, request: &Request) -> Response {
        let mut s = self.lock();
        s.log.push(request.clone());
        if let Some((status, code)) = &s.failure {
            return Response::json(*status, &json!({"error": code, "code": code, "message": format!("fake {code}")}));
        }
        let body: Value = request.body.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or(Value::Null);
        match (request.method, request.path.as_str()) {
            (Method::Get, "/v1/assist") => Response::json(200, &Self::status(&s)),
            (Method::Post, "/v1/assist/consent") => {
                match (body["accept"].as_bool(), body["version"].as_i64()) {
                    (Some(true), Some(v)) if v == s.notice => {
                        s.consent = true;
                        s.agreed = v;
                    }
                    (Some(true), Some(_)) => {
                        return Response::json(
                            409,
                            &json!({"error": "notice_changed", "code": "notice_changed", "notice_version": s.notice, "message": "changed"}),
                        );
                    }
                    (Some(false), _) => s.consent = false,
                    _ => return Response::json(400, &json!({"error": "bad_request", "code": "bad_request", "message": "bad"})),
                }
                Response::json(200, &Self::status(&s))
            }
            (Method::Post, "/v1/assist/prepare") => {
                if let Some(refused) = Self::gate(&s, "chatgpt_signin") {
                    return refused;
                }
                let action = body["action"].as_str().unwrap_or_default();
                let text = body["text"].as_str().unwrap_or_default();
                let instruction = body["instruction"].as_str().unwrap_or_default();
                Response::json(
                    200,
                    &json!({"instructions": format!("You are TuraPPT's assistant: {action}."),
                            "input": format!("{instruction}\n\n<document_text>\n{text}\n</document_text>"),
                            "history": body.get("history").cloned().unwrap_or_else(|| json!([])),
                            "notice_version": s.notice, "max_chars": 400_000}),
                )
            }
            (Method::Post, "/v1/assist") => {
                if let Some(refused) = Self::gate(&s, "api_key") {
                    return refused;
                }
                if !s.own_claude && !s.own_openai {
                    return Response::json(412, &json!({"error": "no_key", "message": "no key"}));
                }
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
