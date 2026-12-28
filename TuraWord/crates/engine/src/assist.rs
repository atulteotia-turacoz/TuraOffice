//! The AI assistant: requests to ChatGPT or Claude, checked by the TuraOffice server
//! ([`turaword_account::assist`]). Text is sent only when a command asks, never as you type, and never
//! before the person agreed to the server's data notice (`assist.consent`): the server keeps that
//! consent per person and refuses requests (428 `consent_required`) until then.
//!
//! Two ways, as the administrator allows (`modes`):
//! - ChatGPT with the person's own sign-in (desktop): `assist.signIn` opens the system browser
//!   ("Continue with ChatGPT"); each request is first checked and built by the server
//!   (`POST /v1/assist/prepare`) and then sent from this computer to OpenAI with the person's own
//!   token ([`turaword_account::chatgpt`]). The sign-in stays on this computer.
//! - API keys saved on the account page (`claude`, `openai`): the server asks the provider.
//!
//! The session keeps the server's status, the ChatGPT account and models, the one request running,
//! the last reply and the conversation (for follow-up questions). The window sets a notifier
//! ([`set_notify`]): requests then run on a thread of their own (asynchronously in the browser) and
//! commands return at once; the window calls [`poll`] each frame. The CLI, MCP and tests set none:
//! requests finish before the command returns. Cancel stops reading ChatGPT's answer and closes the
//! connection; an API-key request's reply is dropped when it comes (the provider may still finish it).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use turaword_account::assist::{Ask, AssistClient, AssistError, CHATGPT, Reply, Status, Turn};
use turaword_account::documents::Transport;

use crate::server_docs::{Notify, TransportFactory};
use crate::{CmdError, CmdResult, Selection, Session, p};

pub mod mom;
pub mod plan;

#[cfg(not(target_arch = "wasm32"))]
pub use plan::set_plan;
pub use plan::{ChatGptAccount, ModelChoice};

/// The most characters of text before the caret sent with Continue writing.
const CONTINUE_CONTEXT: usize = 6000;
/// The most turns kept in the conversation.
const MAX_TURNS: usize = 40;

/// What a request is for: shown in the pane, or turned into meeting minutes when it comes.
#[derive(Clone, Debug, PartialEq)]
pub enum Purpose {
    Pane,
    Minutes(mom::Options),
}

/// A request running.
struct Job {
    id: u64,
    ask: Ask,
    purpose: Purpose,
    /// Set by Cancel: ChatGPT's stream stops at its next piece.
    cancel: Arc<AtomicBool>,
}

/// A request's end.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub ask: Ask,
    pub purpose: Purpose,
    pub reply: Result<Reply, AssistError>,
}

pub(crate) enum Arrival {
    Status(Result<Status, AssistError>),
    Consent(Result<Status, AssistError>),
    Reply(u64, Result<Reply, AssistError>),
    #[cfg(not(target_arch = "wasm32"))]
    Plan(plan::Arrival),
}

/// The session's side of the assistant.
#[derive(Default)]
pub struct Hub {
    factory: Option<TransportFactory>,
    notify: Option<Notify>,
    inbox: Arc<Mutex<Vec<Arrival>>>,
    status: Option<Result<Status, AssistError>>,
    asking_status: bool,
    /// The last consent request's failure, for the pane.
    consent_error: Option<AssistError>,
    consent_busy: bool,
    job: Option<Job>,
    next_id: u64,
    last: Option<Outcome>,
    /// Meeting minutes whose reply came and are waiting for `assist.mom {"fromResult": true}`.
    minutes_ready: bool,
    history: Vec<Turn>,
    /// ChatGPT: the sign-in, the account and its models.
    pub(crate) plan: plan::PlanHub,
}

/// Makes requests go through `factory` (`None`: HTTP with the signed-in account on the desktop,
/// `fetch` in the browser). With a factory set (tests), ChatGPT is only used when a plan is set too
/// ([`set_plan`]); the real sign-in on this computer is never touched.
pub fn set_transport(s: &mut Session, factory: Option<TransportFactory>) {
    s.assist_hub.factory = factory;
}

/// Run requests in the background, calling `notify` as each answer arrives (`Some`: the window), or
/// finish them before the command returns (`None`).
pub fn set_notify(s: &mut Session, notify: Option<Notify>) {
    s.assist_hub.notify = notify;
}

/// Whether requests run in the background ([`set_notify`]).
pub fn has_notify(s: &Session) -> bool {
    s.assist_hub.notify.is_some()
}

pub(crate) fn finishes_now(s: &Session) -> bool {
    cfg!(not(target_arch = "wasm32")) && s.assist_hub.notify.is_none()
}

/// Whether a real server stands behind the session (no test factory).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn real_server(s: &Session) -> bool {
    s.assist_hub.factory.is_none()
}

fn transport(s: &Session) -> Result<Box<dyn Transport>, AssistError> {
    if let Some(f) = &s.assist_hub.factory {
        return Ok(f());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if crate::account::stand_in() {
            return Err(AssistError::Unavailable);
        }
        let server = crate::account::server(s).map_err(AssistError::Server)?;
        let token = crate::account::token(&server).ok_or(AssistError::NotSignedIn)?;
        Ok(Box::new(turaword_account::documents::HttpTransport::new(&server, Some(token))))
    }
    #[cfg(target_arch = "wasm32")]
    Ok(Box::new(turaword_account::documents::FetchTransport::from_page()))
}

pub(crate) enum Work {
    Status,
    Consent(bool, i64),
    Run(u64, Ask),
    /// Prepared by the server, sent to OpenAI from here.
    #[cfg(not(target_arch = "wasm32"))]
    Chatgpt(u64, Ask, plan::Route),
}

async fn work(transport: Box<dyn Transport>, w: Work) -> Arrival {
    let c = AssistClient::new(transport.as_ref());
    match w {
        Work::Status => Arrival::Status(c.status().await),
        Work::Consent(accept, version) => Arrival::Consent(c.consent(accept, version).await),
        Work::Run(id, ask) => Arrival::Reply(id, c.run(&ask).await),
        #[cfg(not(target_arch = "wasm32"))]
        Work::Chatgpt(id, ask, route) => Arrival::Reply(id, plan::ask(&c, &ask, &route).await),
    }
}

/// Puts `arrival` in the inbox and wakes the window.
pub(crate) fn deliver(inbox: &Mutex<Vec<Arrival>>, notify: Option<&Notify>, arrival: Arrival) {
    inbox.lock().unwrap_or_else(PoisonError::into_inner).push(arrival);
    if let Some(n) = notify {
        n();
    }
}

/// Starts `w`: in the background when a notifier is set, else to its end now (applied before this returns).
fn start(s: &mut Session, w: Work) -> Result<(), AssistError> {
    let transport = transport(s)?;
    let inbox = s.assist_hub.inbox.clone();
    let notify = s.assist_hub.notify.clone();
    let run = move || async move {
        let a = work(transport, w).await;
        deliver(&inbox, notify.as_ref(), a);
    };
    #[cfg(not(target_arch = "wasm32"))]
    if s.assist_hub.notify.is_some() {
        std::thread::Builder::new()
            .name("ai-assistant".into())
            .spawn(move || turaword_account::documents::block_on(run()))
            .map_err(|_| AssistError::Offline)?;
    } else {
        turaword_account::documents::block_on(run());
    }
    #[cfg(target_arch = "wasm32")]
    turaword_account::documents::spawn(run());
    poll(s);
    Ok(())
}

/// Runs `f` on a thread of its own when a notifier is set, else now; its arrival is applied by [`poll`].
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start_blocking(s: &mut Session, f: impl FnOnce() -> Arrival + Send + 'static) {
    let inbox = s.assist_hub.inbox.clone();
    let notify = s.assist_hub.notify.clone();
    if notify.is_some() {
        let spawned = std::thread::Builder::new().name("ai-assistant-chatgpt".into()).spawn({
            let inbox = inbox.clone();
            let notify = notify.clone();
            move || deliver(&inbox, notify.as_ref(), f())
        });
        if spawned.is_err() {
            deliver(&inbox, None, Arrival::Plan(plan::Arrival::Failed(AssistError::Offline)));
        }
    } else {
        deliver(&inbox, None, f());
    }
    poll(s);
}

/// Applies the answers that arrived. Returns whether any did.
pub fn poll(s: &mut Session) -> bool {
    let arrived = std::mem::take(&mut *s.assist_hub.inbox.lock().unwrap_or_else(PoisonError::into_inner));
    let any = !arrived.is_empty();
    for a in arrived {
        match a {
            Arrival::Status(st) => {
                s.assist_hub.asking_status = false;
                s.assist_hub.status = Some(st);
            }
            Arrival::Consent(r) => consent_arrived(s, r),
            Arrival::Reply(id, reply) => reply_arrived(s, id, reply),
            #[cfg(not(target_arch = "wasm32"))]
            Arrival::Plan(a) => plan::arrived(s, a),
        }
    }
    any
}

fn consent_arrived(s: &mut Session, r: Result<Status, AssistError>) {
    let hub = &mut s.assist_hub;
    hub.consent_busy = false;
    match r {
        Ok(st) => {
            hub.consent_error = None;
            hub.status = Some(Ok(st));
        }
        // The notice changed since it was shown (409): fetch the new one to show.
        Err(AssistError::ConsentRequired) => {
            hub.consent_error = Some(AssistError::ConsentRequired);
            refresh(s);
        }
        Err(e) => hub.consent_error = Some(e),
    }
}

fn reply_arrived(s: &mut Session, id: u64, reply: Result<Reply, AssistError>) {
    let hub = &mut s.assist_hub;
    // A cancelled or replaced request's reply is dropped.
    let Some(job) = hub.job.take_if(|j| j.id == id) else { return };
    match &reply {
        Ok(r) => {
            if job.purpose == Purpose::Pane {
                hub.history.push(Turn { role: "user".into(), content: said(&job.ask) });
                hub.history.push(Turn { role: "assistant".into(), content: r.text.clone() });
                let extra = hub.history.len().saturating_sub(MAX_TURNS);
                hub.history.drain(..extra);
            }
            hub.minutes_ready = matches!(job.purpose, Purpose::Minutes(_));
        }
        Err(e) => {
            hub.minutes_ready = false;
            match e {
                // The server's word on the account changed.
                AssistError::NoKey | AssistError::Disabled(_) | AssistError::NotSignedIn => hub.status = Some(Err(e.clone())),
                AssistError::ConsentRequired => {
                    if let Some(Ok(st)) = &mut hub.status {
                        st.consent.given = false;
                    }
                }
                AssistError::Plan { code, .. } => plan::after_failure(&mut hub.plan, code),
                _ => {}
            }
        }
    }
    hub.last = Some(Outcome { ask: job.ask, purpose: job.purpose, reply });
}

/// What the person asked, as the conversation shows it.
fn said(ask: &Ask) -> String {
    match ask.instruction.as_deref().filter(|i| !i.trim().is_empty()) {
        Some(i) => i.to_string(),
        None => {
            let label = action_label(&ask.action);
            let snippet: String = ask.text.chars().take(200).collect();
            if snippet.is_empty() { label.to_string() } else { format!("{label}: {snippet}") }
        }
    }
}

/// The action's name in the pane (an English key).
pub fn action_label(action: &str) -> &'static str {
    match action {
        "ask" => "Ask",
        "improve" => "Improve writing",
        "paraphrase" => "Paraphrase",
        "fluent" => "Paraphrase (fluent)",
        "formal" => "Paraphrase (formal)",
        "simple" => "Paraphrase (simple)",
        "shorten" => "Paraphrase (shorter)",
        "expand" => "Paraphrase (longer)",
        "summarize" => "Summarize",
        "translate" => "Translate",
        "continue" => "Continue writing",
        "mom" => "Meeting minutes",
        "explain" => "Explain",
        _ => "AI assistant",
    }
}

/// The status as the server last gave it; `None` until it has answered.
pub fn status(s: &Session) -> Option<&Result<Status, AssistError>> {
    s.assist_hub.status.as_ref()
}

/// Whether a request is running.
pub fn running(s: &Session) -> bool {
    s.assist_hub.job.is_some()
}

/// What is being asked now, if anything.
pub fn running_action(s: &Session) -> Option<&str> {
    s.assist_hub.job.as_ref().map(|j| j.ask.action.as_str())
}

/// The last request's end.
pub fn last(s: &Session) -> Option<&Outcome> {
    s.assist_hub.last.as_ref()
}

/// The conversation so far.
pub fn history(s: &Session) -> &[Turn] {
    &s.assist_hub.history
}

/// Whether meeting minutes' reply has come and waits for `assist.mom {"fromResult": true}`.
pub fn minutes_ready(s: &Session) -> bool {
    s.assist_hub.minutes_ready
}

/// Whether the assistant can be asked now ([`state_code`] is `ready`).
pub fn available(s: &Session) -> bool {
    state_code(s) == "ready"
}

/// Whether the person agreed to the server's current notice.
pub fn consented(s: &Session) -> bool {
    matches!(status(s), Some(Ok(st)) if st.consented())
}

/// The last consent request's failure, and whether one is being sent.
pub fn consent_state(s: &Session) -> (Option<&AssistError>, bool) {
    (s.assist_hub.consent_error.as_ref(), s.assist_hub.consent_busy)
}

/// Asks the server for its status (again), and looks at the ChatGPT sign-in on this computer. In
/// the window the answer comes later.
pub fn refresh(s: &mut Session) {
    plan::refresh_account(s);
    if s.assist_hub.asking_status {
        return;
    }
    s.assist_hub.asking_status = true;
    if let Err(e) = start(s, Work::Status) {
        s.assist_hub.asking_status = false;
        s.assist_hub.status = Some(Err(e));
    }
}

/// The provider requests go to: the one picked (`assist.setProvider`) while the server allows it,
/// else ChatGPT where it can be used (allowed, and the desktop app), else the server's preferred
/// API key (`None`). `chatgpt` even when not signed in yet: the pane then offers the sign-in.
pub fn provider(s: &Session) -> Option<String> {
    let Some(Ok(st)) = status(s) else { return None };
    let chatgpt = st.chatgpt_allowed() && plan::usable_here(s);
    let picked = s.prefs.assist_provider.as_str();
    match picked {
        CHATGPT if chatgpt => return Some(CHATGPT.into()),
        p if !p.is_empty() && st.api_key_allowed() && st.usable().iter().any(|u| u == p) => return Some(p.into()),
        _ => {}
    }
    if chatgpt {
        Some(CHATGPT.into())
    } else {
        st.usable().first().map(|_| st.preferred.clone().filter(|p| st.usable().contains(p)).unwrap_or_else(|| st.usable()[0].clone()))
    }
}

/// The providers the pane offers, in order: `chatgpt` when the server allows ChatGPT sign-in (also in
/// the browser, where it is shown unavailable), then the API-key providers the server can use.
pub fn providers(s: &Session) -> Vec<String> {
    let Some(Ok(st)) = status(s) else { return Vec::new() };
    let mut out = Vec::new();
    if st.chatgpt_allowed() {
        out.push(CHATGPT.to_string());
    }
    if st.api_key_allowed() {
        out.extend(st.usable());
    }
    out
}

/// `state` for scripts and the pane: `starting`; an error's code (`not_signed_in`, `offline`…);
/// `assist_disabled` (turned off by the administrator); `consent_required` (the notice must be
/// agreed to first); `claude_desktop_only` (the administrator allows only Claude Desktop, which the pane's
/// Use with Claude Desktop connects); `chatgpt_desktop_only` (only ChatGPT sign-in is allowed, and this is the
/// browser); `mode_not_allowed` (no way of asking is allowed); `no_key` (API keys only, none
/// saved); `chatgpt_sign_in` (ChatGPT picked, not signed in, or without plan usage); `ready`.
pub fn state_code(s: &Session) -> &'static str {
    let st = match status(s) {
        None => return "starting",
        Some(Err(e)) => return e.code(),
        Some(Ok(st)) => st,
    };
    if !st.enabled {
        return "assist_disabled";
    }
    if !st.consented() {
        return "consent_required";
    }
    match provider(s).as_deref() {
        Some(CHATGPT) if plan::ready(s) => "ready",
        Some(CHATGPT) => "chatgpt_sign_in",
        Some(_) => "ready",
        None if st.chatgpt_allowed() => "chatgpt_desktop_only",
        None if st.modes.iter().any(|m| m == turaword_account::assist::MODE_API_KEY) => "no_key",
        None if st.claude_desktop_allowed() => "claude_desktop_only",
        None => "mode_not_allowed",
    }
}

fn reply_json(r: &Result<Reply, AssistError>) -> Value {
    match r {
        Ok(r) => json!({"ok": true, "text": r.text, "provider": r.provider, "model": r.model, "truncated": r.truncated}),
        Err(e) => json!({"ok": false, "error": e.code(), "message": e.to_string()}),
    }
}

fn server_json(st: &Status) -> Value {
    json!({"enabled": st.enabled, "disabledReason": st.disabled_reason, "modes": st.modes, "providers": st.usable(),
        "preferred": st.preferred, "ownKeys": {"claude": st.own_keys.claude, "openai": st.own_keys.openai}, "orgKey": st.org_key,
        "notice": st.notice, "noticeVersion": st.notice_version,
        "consent": {"given": st.consent.given, "version": st.consent.version, "at": st.consent.at}})
}

/// Everything the pane shows, for scripts (`assist.status`).
pub fn status_json(s: &Session) -> Value {
    let st = match status(s) {
        Some(Ok(st)) => server_json(st),
        _ => Value::Null,
    };
    let message = match status(s) {
        Some(Err(e)) => Some(e.to_string()),
        _ => None,
    };
    json!({
        "state": state_code(s),
        "message": message,
        "server": st,
        "consented": consented(s),
        "consentError": s.assist_hub.consent_error.as_ref().map(|e| json!({"error": e.code(), "message": e.to_string()})),
        "provider": provider(s),
        "providers": providers(s),
        "chatgpt": plan::status_json(s),
        "running": running_action(s),
        "result": last(s).map(|o| json!({"action": o.ask.action, "reply": reply_json(&o.reply), "minutes": matches!(o.purpose, Purpose::Minutes(_))})),
        "history": history(s).iter().map(|t| json!({"role": t.role, "content": t.content})).collect::<Vec<_>>(),
    })
}

/// The status, asked for now in the CLI when it hasn't come yet.
fn ensure_status(s: &mut Session) {
    poll(s);
    if status(s).is_none() {
        refresh(s);
    }
}

/// `assist.status`: how the assistant stands; `"refresh": true` asks the server again.
pub(crate) fn status_cmd(s: &mut Session, v: &Value) -> CmdResult {
    poll(s);
    if p::bool(v, "refresh").unwrap_or(false) || status(s).is_none() {
        refresh(s);
    }
    Ok(status_json(s))
}

/// `assist.consent {"accept": bool}`: agrees to the server's current notice (the version shown), or
/// withdraws. The server keeps the answer for the person; nothing is sent to an AI provider before
/// they agree. In the window the answer comes later.
pub(crate) fn consent(s: &mut Session, v: &Value) -> CmdResult {
    ensure_status(s);
    let accept = p::bool(v, "accept").or_else(|| p::bool(v, "value")).unwrap_or(true);
    let version = match status(s) {
        Some(Ok(st)) => st.notice_version,
        Some(Err(e)) => return Err(CmdError::Failed(e.to_string())),
        None => return Err(CmdError::Failed("the TuraOffice server hasn't answered yet: try again".into())),
    };
    s.assist_hub.consent_busy = true;
    s.assist_hub.consent_error = None;
    if let Err(e) = start(s, Work::Consent(accept, version)) {
        s.assist_hub.consent_busy = false;
        return Err(CmdError::Failed(e.to_string()));
    }
    if !finishes_now(s) {
        return Ok(json!({"started": true}));
    }
    if let Some(e) = &s.assist_hub.consent_error {
        return Err(CmdError::Failed(e.to_string()));
    }
    Ok(json!({"consented": consented(s), "noticeVersion": version}))
}

/// `assist.acceptNotice`: the former name of `assist.consent` (`"value": false` withdraws).
pub(crate) fn accept_notice(s: &mut Session, v: &Value) -> CmdResult {
    let accept = p::bool(v, "value").unwrap_or(true);
    consent(s, &json!({"accept": accept}))
}

/// The text before the caret in its story, at most [`CONTINUE_CONTEXT`] characters.
fn text_before_caret(s: &Session) -> String {
    let at = s.sel.ordered().0;
    let mut out = String::new();
    for path in s.doc.para_paths(at.story) {
        let Some(para) = s.doc.para(at.story, &path) else { continue };
        if path == at.path {
            out.push_str(para.text.get(..at.off).unwrap_or(&para.text));
            break;
        }
        out.push_str(&para.text);
        out.push('\n');
    }
    let out: String = out.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
    let skip = out.chars().count().saturating_sub(CONTINUE_CONTEXT);
    out.chars().skip(skip).collect()
}

/// The request `v` describes, with the selection as its text when none is given.
fn ask_from(s: &Session, v: &Value) -> Result<Ask, CmdError> {
    let action = p::str(v, "action").unwrap_or("ask").to_string();
    let selected = s.selected_text();
    let text = match p::str(v, "text") {
        Some(t) => t.to_string(),
        None if action == "continue" && s.sel.is_collapsed() => text_before_caret(s),
        None => selected,
    };
    let needs_text = !matches!(action.as_str(), "ask" | "continue");
    if needs_text && text.trim().is_empty() {
        return Err(CmdError::Params("select some text first, or give `text`".into()));
    }
    let history = if p::bool(v, "followUp").unwrap_or(false) { s.assist_hub.history.clone() } else { Vec::new() };
    let provider = p::str(v, "provider").filter(|p| !p.is_empty()).map(str::to_string);
    let language = p::str(v, "language").filter(|l| !l.is_empty()).map(str::to_string);
    let ask = Ask { action, instruction: p::str(v, "instruction").map(str::to_string), text, history, provider, language };
    turaword_account::assist::check(&ask).map_err(|e| match e {
        AssistError::Rejected(m) => CmdError::Params(m),
        e => CmdError::Failed(e.to_string()),
    })?;
    Ok(ask)
}

/// Nothing is sent before the person agreed to the server's notice. `"acceptNotice": true` agrees
/// first (the CLI and scripts; the pane asks).
fn consent_check(s: &mut Session, v: &Value) -> Result<(), CmdError> {
    ensure_status(s);
    // The last answer was a failure (no key, signed out…): ask again rather than repeat it.
    if matches!(status(s), Some(Err(_))) && finishes_now(s) {
        refresh(s);
    }
    if p::bool(v, "acceptNotice") == Some(true) && !consented(s) && finishes_now(s) {
        consent(s, &json!({"accept": true}))?;
    }
    match status(s) {
        Some(Ok(st)) if !st.enabled => Err(CmdError::Disabled(AssistError::Disabled(String::new()).to_string())),
        Some(Ok(st)) if st.consented() => Ok(()),
        Some(Ok(st)) => Err(CmdError::Disabled(format!(
            "{} Nothing is sent until you agree: assist.consent {{\"accept\": true}} (notice version {}), or pass \"acceptNotice\": true",
            st.notice.split("\n\n").next().unwrap_or_default(),
            st.notice_version
        ))),
        Some(Err(e)) => Err(CmdError::Failed(e.to_string())),
        None => Err(CmdError::Disabled("checking the AI assistant on the TuraOffice server: try again in a moment".into())),
    }
}

/// Sends `ask` the way its provider needs (prepared by the server and sent to ChatGPT from here,
/// or asked by the server with an API key); in the CLI the reply is applied before this returns.
fn send(s: &mut Session, mut ask: Ask, purpose: Purpose) -> Result<u64, CmdError> {
    if ask.provider.is_none() {
        ask.provider = provider(s);
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let chatgpt = ask.provider.as_deref() == Some(CHATGPT);
    #[cfg(not(target_arch = "wasm32"))]
    let route = if chatgpt { Some(plan::route(s, cancel.clone())?) } else { None };
    #[cfg(target_arch = "wasm32")]
    if chatgpt {
        return Err(CmdError::Disabled(plan::DESKTOP_ONLY.into()));
    }
    s.assist_hub.next_id += 1;
    let id = s.assist_hub.next_id;
    s.assist_hub.job = Some(Job { id, ask: ask.clone(), purpose, cancel });
    s.assist_hub.minutes_ready = false;
    #[cfg(not(target_arch = "wasm32"))]
    let w = match route {
        Some(r) => Work::Chatgpt(id, ask, r),
        None => Work::Run(id, ask),
    };
    #[cfg(target_arch = "wasm32")]
    let w = Work::Run(id, ask);
    if let Err(e) = start(s, w) {
        s.assist_hub.job = None;
        return Err(CmdError::Failed(e.to_string()));
    }
    Ok(id)
}

/// `assist.run`: sends a request. The CLI gets the reply; the window gets `{"started": true}` and the
/// reply in the pane.
pub(crate) fn run(s: &mut Session, v: &Value) -> CmdResult {
    poll(s);
    consent_check(s, v)?;
    let ask = ask_from(s, v)?;
    let id = send(s, ask, Purpose::Pane)?;
    if !finishes_now(s) {
        return Ok(json!({"started": true, "id": id}));
    }
    let out = last(s).map(|o| reply_json(&o.reply)).unwrap_or(Value::Null);
    if out["ok"] == false {
        return Err(CmdError::Failed(out["message"].as_str().unwrap_or("the AI assistant failed").to_string()));
    }
    Ok(out)
}

/// `assist.cancel`: stops the request running. ChatGPT's answer stops being read and its connection
/// is closed; an API-key request's reply is dropped when it comes.
pub(crate) fn cancel(s: &mut Session, _: &Value) -> CmdResult {
    let job = s.assist_hub.job.take();
    if let Some(j) = &job {
        j.cancel.store(true, Ordering::Relaxed);
    }
    let was = job.is_some();
    s.assist_hub.minutes_ready = false;
    Ok(json!({"cancelled": was}))
}

/// `assist.clear`: forgets the conversation and the last reply.
pub(crate) fn clear(s: &mut Session, _: &Value) -> CmdResult {
    s.assist_hub.history.clear();
    s.assist_hub.last = None;
    Ok(json!({"cleared": true}))
}

/// The last reply's text, when it succeeded.
pub fn last_text(s: &Session) -> Option<&str> {
    last(s).and_then(|o| o.reply.as_ref().ok()).map(|r| r.text.as_str())
}

/// `assist.insert`: puts the last reply (or `text`) in the document, one Undo step:
/// `replace` the selection, `below` the selection's last paragraph, or at the `cursor`.
pub(crate) fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let text = match p::str(v, "text") {
        Some(t) => t.to_string(),
        None => last_text(s).map(str::to_string).ok_or_else(|| CmdError::Failed("there is no AI reply to insert yet".into()))?,
    };
    let text = text.trim_matches('\n').to_string();
    if text.trim().is_empty() {
        return Err(CmdError::Params("the text to insert is empty".into()));
    }
    let mode = p::str(v, "mode").unwrap_or("replace");
    match mode {
        "replace" => {}
        "cursor" => {
            let end = s.sel.ordered().1;
            s.sel = Selection::caret(end);
        }
        "below" => {
            let end = s.sel.ordered().1;
            let len = s.doc.para(end.story, &end.path).map_or(end.off, |p| p.text.len());
            s.sel = Selection::caret(turaword_doc::Pos { off: len, ..end });
        }
        _ => return Err(CmdError::Params("`mode`: \"replace\", \"below\" or \"cursor\"".into())),
    }
    let typed = if mode == "below" { format!("\n{text}") } else { text };
    crate::cmd::paste::insert_text(s, &typed)?;
    s.status = "Inserted the AI assistant's text".into();
    crate::cmd::sel_result(s)
}

/// `assist.mom`: meeting minutes from a transcript (`transcript`, else the selection). With the
/// assistant (`"useAi"`, by default when it is ready and its notice agreed to) the model fills the
/// headings and the action items' table; without it the template gets the transcript under
/// Discussion. `reply` gives a model's reply to use; `fromResult` uses the reply that came for the
/// window's request. In a new document (default) or at the caret (`"newDocument": false`).
pub(crate) fn minutes(s: &mut Session, v: &Value) -> CmdResult {
    poll(s);
    if p::bool(v, "fromResult").unwrap_or(false) {
        let Some(Outcome { purpose: Purpose::Minutes(opts), reply: Ok(reply), .. }) = s.assist_hub.last.clone() else {
            return Err(CmdError::Failed("no meeting minutes have come from the AI assistant".into()));
        };
        s.assist_hub.minutes_ready = false;
        return mom::write(s, &opts, Some(&reply.text));
    }
    let opts = mom::Options::from_params(s, v)?;
    if let Some(reply) = p::str(v, "reply") {
        return mom::write(s, &opts, Some(reply));
    }
    let wanted = p::bool(v, "useAi");
    if wanted != Some(false) {
        ensure_status(s);
    }
    let ready = available(s);
    if wanted == Some(false) || (wanted.is_none() && !ready) || opts.transcript.trim().is_empty() {
        let mut out = mom::write(s, &opts, None)?;
        out["ai"] = json!(false);
        return Ok(out);
    }
    consent_check(s, v)?;
    let ask = Ask {
        action: "mom".into(),
        instruction: Some(mom::INSTRUCTION.into()),
        text: opts.transcript.clone(),
        language: p::str(v, "language").map(str::to_string),
        provider: p::str(v, "provider").map(str::to_string),
        ..Ask::default()
    };
    turaword_account::assist::check(&ask).map_err(|e| CmdError::Failed(e.to_string()))?;
    let id = send(s, ask, Purpose::Minutes(opts.clone()))?;
    if !finishes_now(s) {
        return Ok(json!({"started": true, "id": id}));
    }
    match last(s).map(|o| o.reply.clone()) {
        Some(Ok(reply)) => {
            s.assist_hub.minutes_ready = false;
            mom::write(s, &opts, Some(&reply.text))
        }
        Some(Err(e)) if wanted == Some(true) => Err(CmdError::Failed(e.to_string())),
        // Asked by default: the template still comes, and the result says why the model wasn't used.
        Some(Err(e)) => {
            let mut out = mom::write(s, &opts, None)?;
            out["ai"] = json!(false);
            out["aiError"] = json!(e.to_string());
            Ok(out)
        }
        None => Err(CmdError::Failed("the AI assistant gave no reply".into())),
    }
}

#[cfg(test)]
mod tests;
