//! The AI assistant: requests to Claude or ChatGPT through the TuraOffice server, with the person's own
//! key saved on the website ([`turaword_account::assist`]). Text is sent only when a command asks, never
//! as you type.
//!
//! The session keeps the server's status, the one request running, the last reply and the conversation
//! (for follow-up questions). Requests travel like grammar checks: the signed-in account's token on the
//! desktop, the website's cookie in the browser. The window sets a notifier ([`set_notify`]): requests
//! then run on a thread of their own (asynchronously in the browser) and `assist.run` returns at once;
//! the window calls [`poll`] each frame. The CLI, MCP and tests set none: requests finish before the
//! command returns. Cancel forgets the request running; its reply is dropped when it comes (the
//! provider may still finish it).
//!
//! Before the first request the server's data notice must be agreed to (`assist.acceptNotice`, or
//! `"acceptNotice": true` on the request): medical text goes to the chosen provider.

use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use turaword_account::assist::{Ask, AssistClient, AssistError, Reply, Status, Turn};
use turaword_account::documents::Transport;

use crate::server_docs::{Notify, TransportFactory};
use crate::{CmdError, CmdResult, Selection, Session, p};

pub mod mom;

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
}

/// A request's end.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub ask: Ask,
    pub purpose: Purpose,
    pub reply: Result<Reply, AssistError>,
}

enum Arrival {
    Status(Result<Status, AssistError>),
    Reply(u64, Result<Reply, AssistError>),
}

/// The session's side of the assistant.
#[derive(Default)]
pub struct Hub {
    factory: Option<TransportFactory>,
    notify: Option<Notify>,
    inbox: Arc<Mutex<Vec<Arrival>>>,
    status: Option<Result<Status, AssistError>>,
    asking_status: bool,
    job: Option<Job>,
    next_id: u64,
    last: Option<Outcome>,
    /// Meeting minutes whose reply came and are waiting for `assist.mom {"fromResult": true}`.
    minutes_ready: bool,
    history: Vec<Turn>,
}

/// Makes requests go through `factory` (`None`: HTTP with the signed-in account on the desktop,
/// `fetch` in the browser).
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

fn finishes_now(s: &Session) -> bool {
    cfg!(not(target_arch = "wasm32")) && s.assist_hub.notify.is_none()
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

enum Work {
    Status,
    Run(u64, Ask),
}

async fn work(transport: Box<dyn Transport>, w: Work, inbox: Arc<Mutex<Vec<Arrival>>>, notify: Option<Notify>) {
    let c = AssistClient::new(transport.as_ref());
    let arrival = match w {
        Work::Status => Arrival::Status(c.status().await),
        Work::Run(id, ask) => Arrival::Reply(id, c.run(&ask).await),
    };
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
    #[cfg(not(target_arch = "wasm32"))]
    match notify {
        Some(notify) => {
            std::thread::Builder::new()
                .name("ai-assistant".into())
                .spawn(move || turaword_account::documents::block_on(work(transport, w, inbox, Some(notify))))
                .map_err(|_| AssistError::Offline)?;
        }
        None => turaword_account::documents::block_on(work(transport, w, inbox, None)),
    }
    #[cfg(target_arch = "wasm32")]
    turaword_account::documents::spawn(work(transport, w, inbox, notify));
    poll(s);
    Ok(())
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
            Arrival::Reply(id, reply) => {
                let hub = &mut s.assist_hub;
                // A cancelled or replaced request's reply is dropped.
                let Some(job) = hub.job.take_if(|j| j.id == id) else { continue };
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
                        // The server's word on the account changed: ask for the status again next time.
                        if matches!(e, AssistError::NoKey | AssistError::Disabled | AssistError::NotSignedIn) {
                            hub.status = Some(Err(e.clone()));
                        }
                        hub.minutes_ready = false;
                    }
                }
                hub.last = Some(Outcome { ask: job.ask, purpose: job.purpose, reply });
            }
        }
    }
    any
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

/// Whether the assistant can be asked: the server said it is on and has a provider for the account.
pub fn available(s: &Session) -> bool {
    matches!(status(s), Some(Ok(st)) if st.enabled && !st.usable().is_empty())
}

/// Asks the server for its status (again). In the window the answer comes later.
pub fn refresh(s: &mut Session) {
    if s.assist_hub.asking_status {
        return;
    }
    s.assist_hub.asking_status = true;
    if let Err(e) = start(s, Work::Status) {
        s.assist_hub.asking_status = false;
        s.assist_hub.status = Some(Err(e));
    }
}

/// `state` for scripts and the pane: `starting`, `ready`, `off` (the server has it turned off), or an
/// error's code (`no_key`, `not_signed_in`, `offline`…).
pub fn state_code(s: &Session) -> &'static str {
    match status(s) {
        None => "starting",
        Some(Err(e)) => e.code(),
        Some(Ok(st)) if !st.enabled => "assist_disabled",
        Some(Ok(st)) if st.usable().is_empty() => "no_key",
        Some(Ok(_)) => "ready",
    }
}

fn reply_json(r: &Result<Reply, AssistError>) -> Value {
    match r {
        Ok(r) => json!({"ok": true, "text": r.text, "provider": r.provider, "model": r.model, "truncated": r.truncated}),
        Err(e) => json!({"ok": false, "error": e.code(), "message": e.to_string()}),
    }
}

/// Everything the pane shows, for scripts (`assist.status`).
pub fn status_json(s: &Session) -> Value {
    let st = match status(s) {
        Some(Ok(st)) => {
            json!({"enabled": st.enabled, "providers": st.usable(), "preferred": st.preferred, "ownKeys": {"claude": st.own_keys.claude, "openai": st.own_keys.openai}, "orgKey": st.org_key, "notice": st.notice})
        }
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
        "noticeAccepted": s.prefs.assist_notice,
        "running": running_action(s),
        "result": last(s).map(|o| json!({"action": o.ask.action, "reply": reply_json(&o.reply), "minutes": matches!(o.purpose, Purpose::Minutes(_))})),
        "history": history(s).iter().map(|t| json!({"role": t.role, "content": t.content})).collect::<Vec<_>>(),
    })
}

/// `assist.status`: how the assistant stands; `"refresh": true` asks the server again.
pub(crate) fn status_cmd(s: &mut Session, v: &Value) -> CmdResult {
    poll(s);
    if p::bool(v, "refresh").unwrap_or(false) || status(s).is_none() {
        refresh(s);
    }
    Ok(status_json(s))
}

/// `assist.acceptNotice`: the person agreed to the data notice (`"value": false` takes it back).
pub(crate) fn accept_notice(s: &mut Session, v: &Value) -> CmdResult {
    s.prefs.assist_notice = p::bool(v, "value").unwrap_or(true);
    Ok(json!({"noticeAccepted": s.prefs.assist_notice}))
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

fn notice_check(s: &mut Session, v: &Value) -> Result<(), CmdError> {
    if p::bool(v, "acceptNotice") == Some(true) {
        s.prefs.assist_notice = true;
    }
    if s.prefs.assist_notice {
        return Ok(());
    }
    let notice = match status(s) {
        Some(Ok(st)) if !st.notice.is_empty() => st.notice.clone(),
        _ => "Text you send goes to the AI provider you choose.".into(),
    };
    Err(CmdError::Disabled(format!("{notice} Agree first: assist.acceptNotice, or pass \"acceptNotice\": true")))
}

/// Sends `ask`; in the CLI the reply is applied before this returns.
fn send(s: &mut Session, ask: Ask, purpose: Purpose) -> Result<u64, CmdError> {
    s.assist_hub.next_id += 1;
    let id = s.assist_hub.next_id;
    s.assist_hub.job = Some(Job { id, ask: ask.clone(), purpose });
    s.assist_hub.minutes_ready = false;
    if let Err(e) = start(s, Work::Run(id, ask)) {
        s.assist_hub.job = None;
        return Err(CmdError::Failed(e.to_string()));
    }
    Ok(id)
}

/// `assist.run`: sends a request. The CLI gets the reply; the window gets `{"started": true}` and the
/// reply in the pane.
pub(crate) fn run(s: &mut Session, v: &Value) -> CmdResult {
    poll(s);
    notice_check(s, v)?;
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

/// `assist.cancel`: forgets the request running.
pub(crate) fn cancel(s: &mut Session, _: &Value) -> CmdResult {
    let was = s.assist_hub.job.take().is_some();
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
    let ready = available(s) && s.prefs.assist_notice;
    if wanted == Some(false) || (wanted.is_none() && !ready) || opts.transcript.trim().is_empty() {
        let mut out = mom::write(s, &opts, None)?;
        out["ai"] = json!(false);
        return Ok(out);
    }
    notice_check(s, v)?;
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
