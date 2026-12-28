//! The AI assistant API in memory, for tests here and in the engine and the window (feature
//! `test-support`). It follows the server contract: `GET /v1/assist` gives the status it was set
//! up with (modes, consent, notice version), `POST /v1/assist/consent` records an agreement or a
//! withdrawal (409 `notice_changed` for an old version), and `POST /v1/assist/prepare` and
//! `POST /v1/assist` make the server's checks in its order (403 `assist_disabled`, 403
//! `mode_not_allowed`, 428 `consent_required`, then 412 `no_key` for `POST /v1/assist`).
//! `POST /v1/assist` answers with a reply it was given for the action (else `"<action>: <text>"`);
//! prepare answers with instructions naming the action and the text as the input. It can also be
//! made out of reach, or to fail with any status.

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
    modes: Vec<String>,
    /// The notice version agreed to, if any.
    consent: Option<i64>,
    notice_version: i64,
    /// The bodies of every `POST /v1/assist/prepare` that passed the checks, in order.
    prepared: Vec<Value>,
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
    /// An assistant that is on, allowing ChatGPT sign-in and API keys, with a Claude key saved; the
    /// person hasn't agreed to the notice (version 1) yet.
    pub fn new() -> FakeAssist {
        FakeAssist {
            state: Arc::new(Mutex::new(State {
                enabled: true,
                providers: vec!["claude".into()],
                notice: "Text you send goes to the AI provider you choose.\n\nNothing is sent before you agree.".into(),
                modes: vec!["chatgpt_signin".into(), "api_key".into()],
                notice_version: 1,
                ..State::default()
            })),
        }
    }

    /// The person already agreed to the current notice.
    pub fn consented(self) -> FakeAssist {
        {
            let mut s = self.state();
            s.consent = Some(s.notice_version);
        }
        self
    }

    /// The ways the administrator allows.
    pub fn with_modes(self, modes: &[&str]) -> FakeAssist {
        self.state().modes = modes.iter().map(|m| (*m).to_string()).collect();
        self
    }

    /// The administrator turns the assistant on or off.
    pub fn set_enabled(&self, on: bool) {
        self.state().enabled = on;
    }

    /// A new notice version: everyone must agree again.
    pub fn set_notice_version(&self, v: i64) {
        self.state().notice_version = v;
    }

    /// The notice version agreed to, if any.
    pub fn consent(&self) -> Option<i64> {
        self.state().consent
    }

    /// The body of every prepare that passed the checks, in order.
    pub fn prepared(&self) -> Vec<Value> {
        self.state().prepared.clone()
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
            (Method::Get, "/v1/assist") => Ok(Response::json(200, &status(&s))),
            (Method::Post, "/v1/assist/consent") => {
                let Body::Json(body) = &r.body else { return Ok(Response::json(400, &json!({"error": "bad_request"}))) };
                if body.get("accept").and_then(Value::as_bool) == Some(true) {
                    let v = body.get("version").and_then(Value::as_i64);
                    if v != Some(s.notice_version) {
                        return Ok(Response::json(
                            409,
                            &json!({"error": "notice_changed", "code": "notice_changed", "notice_version": s.notice_version, "message": "The notice has changed."}),
                        ));
                    }
                    s.consent = v;
                } else {
                    s.consent = None;
                }
                Ok(Response::json(200, &status(&s)))
            }
            (Method::Post, "/v1/assist/prepare") => {
                let Body::Json(body) = &r.body else { return Ok(Response::json(400, &json!({"error": "bad_request"}))) };
                if let Some(refusal) = gate(&s, "chatgpt_signin") {
                    return Ok(refusal);
                }
                s.prepared.push(body.clone());
                let action = body.get("action").and_then(Value::as_str).unwrap_or_default();
                let text = body.get("text").and_then(Value::as_str).unwrap_or_default();
                let instruction = body.get("instruction").and_then(Value::as_str).unwrap_or_default();
                let history = body.get("history").cloned().unwrap_or_else(|| json!([]));
                Ok(Response::json(
                    200,
                    &json!({"instructions": format!("You help with {action}."), "input": format!("{instruction}<document_text>{text}</document_text>"),
                        "history": history, "notice_version": s.notice_version, "max_chars": 400_000}),
                ))
            }
            (Method::Post, "/v1/assist") => {
                let Body::Json(body) = &r.body else { return Ok(Response::json(400, &json!({"error": "bad_request"}))) };
                if let Some(refusal) = gate(&s, "api_key") {
                    return Ok(refusal);
                }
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

/// `GET /v1/assist`'s answer.
fn status(s: &State) -> Value {
    let own = |p: &str| s.providers.iter().any(|x| x == p);
    let given = s.consent == Some(s.notice_version);
    let modes: Vec<&String> = if s.enabled { s.modes.iter().collect() } else { Vec::new() };
    let providers: Vec<&String> = if s.enabled { s.providers.iter().collect() } else { Vec::new() };
    json!({"enabled": s.enabled, "disabled_reason": if s.enabled { Value::Null } else { json!("organisation") }, "modes": modes,
        "providers": providers, "preferred": s.providers.first(), "own_keys": {"claude": own("claude"), "openai": own("openai")},
        "org_key": false, "consent": {"given": given, "version": s.consent, "at": s.consent.map(|_| 1_800_000_000)},
        "notice_version": s.notice_version, "notice": s.notice})
}

/// The server's checks of an AI request, in its order; the refusal, if any.
fn gate(s: &State, mode: &str) -> Option<Response> {
    let refuse = |status: u16, code: &str, message: &str| Some(Response::json(status, &json!({"error": code, "code": code, "message": message})));
    if !s.enabled {
        return refuse(403, "assist_disabled", "The AI assistant is turned off for your organisation.");
    }
    if !s.modes.iter().any(|m| m == mode) {
        return refuse(403, "mode_not_allowed", "That way of using the AI assistant is turned off by your TuraOffice administrator.");
    }
    if s.consent != Some(s.notice_version) {
        return refuse(428, "consent_required", "Read the AI assistant's notice and agree to it before using the assistant.");
    }
    None
}
