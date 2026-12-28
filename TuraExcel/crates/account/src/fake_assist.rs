//! The AI assistant API in memory, for tests in this crate, the engine and the window (feature
//! `test-support`). It follows the server's contract: `GET /v1/assist` with the modes, providers,
//! which of them have a key and the consent; `POST /v1/assist/consent` (`409 notice_changed` for an
//! old version); `POST /v1/assist/prepare` and `POST /v1/assist` refused with `403 assist_disabled`,
//! `403 mode_not_allowed` and `428 consent_required`; `POST /v1/assist` with `412 no_key` and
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
    modes: Vec<String>,
    consent: Option<i64>,
    /// The current notice version ([`NOTICE_VERSION`] unless a test raised it).
    notice: i64,
}

/// The fake's notice version at the start (a test can raise it: [`FakeAssist::set_notice_version`]).
pub const NOTICE_VERSION: i64 = 1;
/// The fake's notice: two paragraphs.
pub const NOTICE: &str = "Text you send goes to the AI provider you connect.\n\nYou can withdraw your consent at any time.";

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
    /// A server with the assistant on, both ways of using it allowed, a Claude key saved and the
    /// notice already agreed to.
    pub fn new() -> FakeAssist {
        let state = State {
            enabled: true,
            keys: (true, false),
            modes: vec![crate::assist::MODE_CHATGPT.into(), crate::assist::MODE_API_KEY.into()],
            consent: Some(NOTICE_VERSION),
            notice: NOTICE_VERSION,
            ..State::default()
        };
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

    /// The ways of using the assistant the administrator allows.
    pub fn set_modes(&self, modes: &[&str]) {
        self.lock().modes = modes.iter().map(|m| (*m).to_string()).collect();
    }

    /// Whether the person agreed to the current notice.
    pub fn set_consent(&self, given: bool) {
        let mut s = self.lock();
        s.consent = given.then_some(s.notice);
    }

    /// The notice changed to version `v`: consent to an earlier version no longer counts.
    pub fn set_notice_version(&self, v: i64) {
        self.lock().notice = v;
    }

    /// The person agreed to the current notice.
    pub fn consented(&self) -> bool {
        let s = self.lock();
        s.consent == Some(s.notice)
    }

    /// The bodies of the requests to `path` so far.
    pub fn bodies_to(&self, path: &str) -> Vec<Value> {
        self.lock()
            .log
            .iter()
            .filter(|r| r.method == Method::Post && r.path == path)
            .filter_map(|r| serde_json::from_slice::<Value>(r.body.as_deref()?).ok())
            .collect()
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
        self.bodies_to("/v1/assist")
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
        let body: Value = request.body.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or(Value::Null);
        match (request.method, request.path.as_str()) {
            (Method::Get, "/v1/assist") => Response::json(200, &status_json(&s)),
            (Method::Post, "/v1/assist/consent") => match (body["accept"].as_bool(), body["version"].as_i64()) {
                (Some(true), Some(v)) if v == s.notice => {
                    s.consent = Some(v);
                    Response::json(200, &status_json(&s))
                }
                (Some(true), Some(_)) => Response::json(
                    409,
                    &json!({"error": "notice_changed", "code": "notice_changed", "notice_version": s.notice, "message": "The notice has changed."}),
                ),
                (Some(false), _) => {
                    s.consent = None;
                    Response::json(200, &status_json(&s))
                }
                _ => Response::json(400, &json!({"error": "bad_request", "code": "bad_request", "message": "bad consent"})),
            },
            (Method::Post, "/v1/assist/prepare") => {
                if let Some(refusal) = gate(&s, crate::assist::MODE_CHATGPT) {
                    return refusal;
                }
                if let Some(e) = bad_request(&body) {
                    return Response::json(400, &json!({"error": "bad_request", "code": "bad_request", "message": e}));
                }
                let action = body["action"].as_str().unwrap_or_default();
                let text = body["text"].as_str().unwrap_or_default();
                let instruction = body["instruction"].as_str().unwrap_or_default();
                Response::json(
                    200,
                    &json!({"instructions": format!("You help with spreadsheets (action {action})."),
                        "input": format!("{instruction}\n<document_text>\n{text}\n</document_text>"),
                        "history": body["history"].as_array().cloned().unwrap_or_default(),
                        "notice_version": s.notice, "max_chars": MAX_TEXT_BYTES}),
                )
            }
            (Method::Post, "/v1/assist") => {
                if let Some(refusal) = gate(&s, crate::assist::MODE_API_KEY) {
                    return refusal;
                }
                let body_len = request.body.as_ref().map_or(0, Vec::len);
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

/// `GET /v1/assist`'s answer.
fn status_json(s: &State) -> Value {
    let (claude, openai) = s.keys;
    let modes: Vec<&String> = if s.enabled { s.modes.iter().collect() } else { Vec::new() };
    let api = s.enabled && s.modes.iter().any(|m| m == crate::assist::MODE_API_KEY);
    let providers: Vec<&str> =
        if api { ["claude", "openai"].into_iter().filter(|p| if *p == "claude" { claude } else { openai }).collect() } else { Vec::new() };
    json!({"enabled": s.enabled, "disabled_reason": if s.enabled { Value::Null } else { json!("organisation") },
        "modes": modes, "providers": providers, "preferred": null,
        "own_keys": {"claude": claude, "openai": openai}, "org_key": false,
        "consent": {"given": s.consent == Some(s.notice), "version": s.consent, "at": s.consent.map(|_| 1_798_000_000)},
        "notice_version": s.notice, "notice": NOTICE})
}

/// The refusals every AI request gets, in the server's order: off, the way not allowed, no consent.
fn gate(s: &State, mode: &str) -> Option<Response> {
    if !s.enabled {
        return Some(Response::json(
            403,
            &json!({"error": "assist_disabled", "code": "assist_disabled", "message": "Your organisation turned the AI assistant off."}),
        ));
    }
    if !s.modes.iter().any(|m| m == mode) {
        return Some(Response::json(
            403,
            &json!({"error": "mode_not_allowed", "code": "mode_not_allowed", "message": "Your administrator doesn't allow this."}),
        ));
    }
    if s.consent != Some(s.notice) {
        return Some(Response::json(
            428,
            &json!({"error": "consent_required", "code": "consent_required", "notice_version": s.notice, "message": "Agree first."}),
        ));
    }
    None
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
