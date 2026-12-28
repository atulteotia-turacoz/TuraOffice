//! The AI assistant (`assist.*` commands, `cmd::assist`; `docs/ai-assistant.md`). Two ways, as the
//! TuraOffice administrator allows:
//!
//! - One's own ChatGPT plan (desktop only, [`plan`]): the server checks the request and builds the
//!   prompt (`POST /v1/assist/prepare`), then the app sends it from this computer to OpenAI with the
//!   person's own ChatGPT sign-in.
//! - An API key saved on the TuraOffice website: the server's `/v1/assist` sends the request to
//!   Claude or OpenAI. The app never holds a provider key.
//!
//! Nothing is sent before the person agreed to the server's notice (`assist.consent`; the server
//! keeps the consent and refuses requests without it).
//!
//! What a request is about comes from the workbook: the selected cells as tab-separated text with
//! the sheet name, the column letters and row numbers ([`range_context`], at most [`MAX_ROWS`]
//! rows by default, and the reply says when rows were left out), the active cell's formula
//! ([`formula_context`]) or the selected text cells ([`text_cells`]). A formula the assistant
//! writes is checked with the formula parser ([`check_formula`]) before it can be inserted.
//!
//! Requests never wait on the UI thread: in the window ([`Assist::set_background`]) and in the
//! browser they run off it and their results wait in an inbox until the next `assist.tick`;
//! elsewhere (the CLI, MCP, tests) a request finishes before its command returns. Cancel stops
//! waiting: the answer, when it comes, is dropped (the provider may still finish the request).
//! The data sent and the answers are never logged.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use turaexcel_account::assist::{AssistError, AssistReply, AssistRequest, AssistStatus, CHATGPT, PlanError, Turn};
use turaexcel_account::docs::{self, Transport};
use turaexcel_core::{CellRef, RangeRef, Value as CellValue, col_to_letters};
use turaexcel_model::{Sheet, Workbook};

use crate::cloud::{Notify, TransportFactory};
use crate::{EngineError, Result, Session};

pub mod plan;

pub use plan::{Connected, ModelChoice, PlanState};

/// The most rows of a range sent by default (the header row included).
pub const MAX_ROWS: usize = 200;
/// The most rows a caller may ask to send.
pub const MAX_ROWS_LIMIT: usize = 2_000;
/// The most columns sent.
pub const MAX_COLS: u32 = 50;
/// The longest cell text sent, in characters; longer text is cut with `…`.
pub const MAX_CELL_CHARS: usize = 500;
/// The most characters of data sent in one request (well under the server's 400 KB).
pub const MAX_CONTEXT_CHARS: usize = 100_000;
/// The most text cells Clean up text improves at once (in one request: the server allows 20
/// requests a minute).
pub const MAX_TEXT_CELLS: usize = 50;
/// The most earlier messages sent with a follow-up question (the server's limit).
pub const MAX_HISTORY: usize = turaexcel_account::assist::MAX_HISTORY;
/// Rows of the data around the active cell sent when the assistant writes a formula.
pub const FORMULA_ROWS: usize = 20;

/// How Clean up text asks for each cell's text: the cells go as a JSON array of strings.
pub fn clean_instruction(paraphrase: bool) -> String {
    let what = if paraphrase {
        "Paraphrase each text in the JSON array: say the same thing in other words, keeping its meaning, language and any numbers, units and drug names."
    } else {
        "Improve each text in the JSON array: correct spelling, grammar and punctuation and make it clearer, keeping its meaning, language and any numbers, units and drug names."
    };
    format!("{what} Reply with only a JSON array of strings with the same number of items, in the same order, and nothing else.")
}

/// The texts in a Clean up text reply: a JSON array of `n` strings (anything around it, such as a
/// code fence, is ignored).
pub fn texts_of_reply(reply: &str, n: usize) -> std::result::Result<Vec<String>, String> {
    let unreadable = || "The assistant's answer couldn't be read. Choose Retry.".to_string();
    let (Some(start), Some(end)) = (reply.find('['), reply.rfind(']')) else { return Err(unreadable()) };
    let list: Vec<String> = reply.get(start..=end).and_then(|t| serde_json::from_str(t).ok()).ok_or_else(unreadable)?;
    if list.len() != n {
        return Err(format!("The assistant answered for {} of {n} cells. Choose Retry.", list.len()));
    }
    Ok(list)
}

/// What the assistant is asked to add to a formula request so the reply can be read.
pub const FORMULA_HINT: &str =
    "Reply with one spreadsheet formula on the first line, starting with =, using the cell references shown, then a short explanation.";

/// Data from a range, as sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    pub sheet: String,
    /// The cells sent (the selection cut to the used cells and the row and column limits).
    pub range: RangeRef,
    pub text: String,
    pub rows_sent: usize,
    pub total_rows: usize,
    pub cols_sent: usize,
    pub total_cols: usize,
}

impl Context {
    /// Rows or columns were left out.
    pub fn cut(&self) -> bool {
        self.rows_sent < self.total_rows || self.cols_sent < self.total_cols
    }

    /// The note a reader gets when rows or columns were left out.
    pub fn note(&self) -> Option<String> {
        if self.rows_sent < self.total_rows {
            Some(format!("Only the first {} of {} rows were sent.", self.rows_sent, self.total_rows))
        } else if self.cols_sent < self.total_cols {
            Some(format!("Only the first {} of {} columns were sent.", self.cols_sent, self.total_cols))
        } else {
            None
        }
    }

    pub fn json(&self) -> Value {
        json!({"sheet": self.sheet, "range": self.range.a1(), "rows": self.rows_sent, "totalRows": self.total_rows,
            "columns": self.cols_sent, "totalColumns": self.total_cols, "cut": self.cut(), "note": self.note(), "chars": self.text.chars().count()})
    }
}

/// A cell's text for one TSV field: tabs and line breaks become spaces, long text is cut.
fn field(text: &str) -> String {
    let flat: String = text.chars().map(|c| if c == '\t' || c == '\n' || c == '\r' { ' ' } else { c }).collect();
    if flat.chars().count() > MAX_CELL_CHARS {
        let mut cut: String = flat.chars().take(MAX_CELL_CHARS).collect();
        cut.push('…');
        cut
    } else {
        flat
    }
}

/// `range` on sheet `si` as sent: the sheet name, the range, then a header line of column letters
/// and one tab-separated line per row, each starting with its row number. The first row of the
/// range is usually the column headers. At most `max_rows` rows, [`MAX_COLS`] columns and
/// [`MAX_CONTEXT_CHARS`] characters are sent; `None` when the range has no used cells.
pub fn range_context(wb: &Workbook, si: usize, range: RangeRef, max_rows: usize) -> Option<Context> {
    let sh = wb.sheets.get(si)?;
    let range = range.intersection(&sh.used_range()?)?;
    let total_rows = range.height() as usize;
    let total_cols = range.width() as usize;
    let cols = range.width().min(MAX_COLS);
    let last_col = range.start.col + cols - 1;
    let mut text = format!("Sheet: {}\nRange: {}\nRow", sh.name, range.a1());
    for c in range.start.col..=last_col {
        text.push('\t');
        text.push_str(&col_to_letters(c));
    }
    text.push('\n');
    let mut rows_sent = 0;
    for r in range.start.row..=range.end.row {
        if rows_sent >= max_rows.max(1) || text.chars().count() >= MAX_CONTEXT_CHARS {
            break;
        }
        let mut line = (r + 1).to_string();
        for c in range.start.col..=last_col {
            line.push('\t');
            line.push_str(&field(&crate::display::value_text(wb, sh, CellRef { row: r, col: c })));
        }
        line.push('\n');
        text.push_str(&line);
        rows_sent += 1;
    }
    let sent = RangeRef::new(range.start, CellRef { row: range.start.row + rows_sent.saturating_sub(1) as u32, col: last_col });
    Some(Context { sheet: sh.name.clone(), range: sent, text, rows_sent, total_rows, cols_sent: cols as usize, total_cols })
}

/// The range a data request is about: the selection, or for a single cell the sheet's used cells.
pub fn data_range(sh: &Sheet, selection: RangeRef) -> RangeRef {
    if selection.is_single() { sh.used_range().unwrap_or(selection) } else { selection }
}

/// The active cell's formula as sent for Explain formula: the cell, the formula and its value.
/// An error when the cell has no formula or its formula is hidden by sheet protection.
pub fn formula_context(wb: &Workbook, si: usize, c: CellRef) -> std::result::Result<String, String> {
    let sh = wb.sheets.get(si).ok_or("no such sheet")?;
    let f = sh.cell(c).and_then(|cell| cell.formula.as_ref()).ok_or_else(|| format!("{} has no formula", c.a1()))?;
    if crate::display::formula_hidden(wb, sh, c) {
        return Err("the formula is hidden: the sheet is protected".into());
    }
    let value = crate::display::value_text(wb, sh, c);
    Ok(format!("Sheet: {}\nCell: {}\nFormula: ={}\nValue: {}\n", sh.name, c.a1(), f.text, field(&value)))
}

/// The text constants (not formulas) in `range` on sheet `si`, row by row, at most `max`; and
/// how many there are.
pub fn text_cells(wb: &Workbook, si: usize, range: RangeRef, max: usize) -> (Vec<(CellRef, String)>, usize) {
    let Some(sh) = wb.sheets.get(si) else { return (Vec::new(), 0) };
    let Some(range) = sh.used_range().and_then(|u| range.intersection(&u)) else { return (Vec::new(), 0) };
    let mut out = Vec::new();
    let mut total = 0;
    for c in range.iter() {
        if let Some(cell) = sh.cell(c)
            && cell.formula.is_none()
            && let CellValue::Text(t) = &cell.value
            && !t.trim().is_empty()
        {
            total += 1;
            if out.len() < max {
                out.push((c, t.to_string()));
            }
        }
    }
    (out, total)
}

/// A formula the assistant wrote, read from its reply, and whether it parses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormulaCheck {
    pub formula: String,
    pub valid: bool,
    pub error: Option<String>,
}

impl FormulaCheck {
    pub fn json(&self) -> Value {
        json!({"formula": self.formula, "valid": self.valid, "error": self.error})
    }
}

/// Whether `formula` (with its `=`) is one TuraExcel can enter: an error saying why not.
pub fn check_formula(formula: &str) -> std::result::Result<(), String> {
    let f = formula.trim();
    if !f.starts_with('=') {
        return Err("a formula starts with =".into());
    }
    if f.chars().count() > turaexcel_formula::MAX_FORMULA_LEN {
        return Err("the formula is too long".into());
    }
    turaexcel_formula::parse(f).map(|_| ()).map_err(|e| format!("the formula doesn't parse: {} (at character {})", e.msg, e.pos + 1))
}

/// The formula in a reply (in a code block, or the first line that starts with `=`) and the rest
/// of the reply as its explanation.
pub fn formula_of_reply(reply: &str) -> (Option<String>, String) {
    let lines: Vec<&str> = reply.lines().collect();
    let clean = |l: &str| l.trim().trim_matches('`').trim().to_string();
    let mut found: Option<(usize, String)> = None;
    for (i, l) in lines.iter().enumerate() {
        let t = clean(l);
        if t.starts_with('=') {
            found = Some((i, t));
            break;
        }
    }
    let Some((at, formula)) = found else { return (None, reply.trim().to_string()) };
    let explanation: Vec<&str> = lines.iter().enumerate().filter(|(i, l)| *i != at && !l.trim().starts_with("```")).map(|(_, l)| *l).collect();
    (Some(formula), explanation.join("\n").trim().to_string())
}

/// One text cell Clean up text improved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanCell {
    pub cell: CellRef,
    pub before: String,
    pub after: String,
    pub error: Option<String>,
}

impl CleanCell {
    fn json(&self) -> Value {
        json!({"cell": self.cell.a1(), "before": self.before, "after": self.after, "changed": self.error.is_none() && self.after != self.before, "error": self.error})
    }
}

/// An answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub reply: AssistReply,
    /// For `formula`: the formula read from the reply and whether it parses.
    pub formula: Option<FormulaCheck>,
    /// The reply without the formula line (for `formula`), else the reply.
    pub explanation: String,
    /// For Clean up text: each cell's text before and after.
    pub cells: Vec<CleanCell>,
}

/// A request that ended: what was asked and what came back.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub id: u64,
    pub action: String,
    /// What was sent (see [`Context::json`]).
    pub sent: Value,
    pub result: std::result::Result<Answer, AssistError>,
}

impl Outcome {
    pub fn json(&self) -> Value {
        let mut v = json!({"id": self.id, "action": self.action, "sent": self.sent});
        match &self.result {
            Ok(a) => {
                v["ok"] = json!(true);
                v["text"] = json!(a.reply.text);
                v["explanation"] = json!(a.explanation);
                v["provider"] = json!(a.reply.provider);
                v["model"] = json!(a.reply.model);
                v["truncated"] = json!(a.reply.truncated);
                if let Some(f) = &a.formula {
                    v["formula"] = f.json();
                }
                if !a.cells.is_empty() {
                    v["cells"] = a.cells.iter().map(CleanCell::json).collect();
                }
            }
            Err(e) => {
                v["ok"] = json!(false);
                v["errorKind"] = json!(e.kind());
                v["message"] = json!(e.to_string());
            }
        }
        v
    }
}

/// What runs off the UI thread.
enum Job {
    Status,
    Consent {
        accept: bool,
        version: i64,
    },
    Ask {
        id: u64,
        request: AssistRequest,
    },
    /// One's own ChatGPT plan: the server's checks and prompt, then OpenAI from this computer.
    #[cfg(not(target_arch = "wasm32"))]
    Plan {
        id: u64,
        request: AssistRequest,
        plan: Arc<dyn turaexcel_account::chatgpt::Plan>,
        model: Option<String>,
        cancel: Arc<AtomicBool>,
    },
}

type Res<T> = std::result::Result<T, AssistError>;

enum Done {
    Status(Res<AssistStatus>),
    Consent(Res<AssistStatus>),
    /// A reply, with the model list when it had to be fetched to pick a model.
    Reply {
        id: u64,
        result: Res<AssistReply>,
        models: Option<Vec<ModelChoice>>,
    },
    /// The ChatGPT sign-in, sign-out and model list (desktop only).
    #[cfg(not(target_arch = "wasm32"))]
    SignIn(Res<(Connected, Vec<ModelChoice>)>),
    /// Signed out: whether OpenAI confirmed the session ended.
    #[cfg(not(target_arch = "wasm32"))]
    SignOut(Res<bool>),
    #[cfg(not(target_arch = "wasm32"))]
    Models(Res<Vec<ModelChoice>>),
}

#[cfg(not(target_arch = "wasm32"))]
fn plan_error(e: turaexcel_account::chatgpt::signin::Error) -> AssistError {
    AssistError::Plan(e.into())
}

#[cfg(not(target_arch = "wasm32"))]
fn choices(models: Vec<turaexcel_account::chatgpt::Model>) -> Vec<ModelChoice> {
    models.into_iter().map(|m| ModelChoice { slug: m.slug, name: m.display_name }).collect()
}

/// Asks OpenAI with the person's own ChatGPT plan, after the server checked the request and built
/// the prompt. The first listed model when none was picked.
#[cfg(not(target_arch = "wasm32"))]
async fn ask_plan(
    client: &turaexcel_account::assist::Assist,
    request: &AssistRequest,
    plan: &dyn turaexcel_account::chatgpt::Plan,
    model: Option<String>,
    cancel: &AtomicBool,
) -> (Res<AssistReply>, Option<Vec<ModelChoice>>) {
    use turaexcel_account::chatgpt::{ResponseRequest, Turn as PlanTurn};
    let prepared = match client.prepare(request).await {
        Ok(p) => p,
        Err(e) => return (Err(e), None),
    };
    let (model, listed) = match model {
        Some(m) => (m, None),
        None => match plan.models() {
            Ok(list) => {
                let list = choices(list);
                match list.first() {
                    Some(first) => (first.slug.clone(), Some(list)),
                    None => return (Err(AssistError::Server("Your ChatGPT account has no models to use.".into())), Some(list)),
                }
            }
            Err(e) => return (Err(plan_error(e)), None),
        },
    };
    let req = ResponseRequest {
        model: model.clone(),
        instructions: prepared.instructions,
        history: prepared.history.into_iter().map(|t| PlanTurn { role: t.role, content: t.content }).collect(),
        input: prepared.input,
    };
    let result = plan.respond(&req, cancel, &mut |_| {}).map_err(plan_error).map(|a| AssistReply {
        text: a.text,
        provider: CHATGPT.into(),
        model: if a.model.is_empty() { model } else { a.model },
        truncated: false,
    });
    (result, listed)
}

async fn perform(client: turaexcel_account::assist::Assist, job: Job) -> Done {
    match job {
        Job::Status => Done::Status(client.status().await),
        Job::Consent { accept, version } => Done::Consent(client.consent(accept, version).await),
        Job::Ask { id, request } => Done::Reply { id, result: client.run(&request).await, models: None },
        #[cfg(not(target_arch = "wasm32"))]
        Job::Plan { id, request, plan, model, cancel } => {
            let (result, models) = ask_plan(&client, &request, plan.as_ref(), model, &cancel).await;
            Done::Reply { id, result, models }
        }
    }
}

/// A request on its way.
#[derive(Clone, Debug)]
pub struct Running {
    pub id: u64,
    pub action: String,
    pub sent: Value,
    /// For Clean up text: the cells and their text, in the order sent.
    pub cells: Vec<(CellRef, String)>,
    /// The workbook and sheet the request is about.
    pub doc: Option<u64>,
    pub sheet: usize,
    /// `chatgpt` (one's own plan) or the API-key provider.
    pub provider: String,
    /// Stops reading OpenAI's answer (one's own ChatGPT plan).
    cancel: Option<Arc<AtomicBool>>,
}

impl Running {
    fn json(&self) -> Value {
        json!({"id": self.id, "action": self.action, "sent": self.sent, "cells": self.cells.len(), "provider": self.provider})
    }
}

/// The session's assistant: what the server last said and the request on its way.
#[derive(Default)]
pub struct Assist {
    factory: Option<TransportFactory>,
    background: Option<Notify>,
    status: Option<AssistStatus>,
    status_error: Option<AssistError>,
    status_busy: bool,
    running: Option<Running>,
    next_id: u64,
    inbox: Arc<Mutex<Vec<Done>>>,
    last: Option<Outcome>,
    events: Vec<Value>,
    consent_busy: bool,
    /// Why the last consent change failed.
    consent_error: Option<AssistError>,
    /// One's own ChatGPT plan.
    pub plan: PlanState,
}

impl Assist {
    /// Requests go through `factory` (tests); `None` is the TuraOffice server.
    pub fn set_transport(&mut self, factory: Option<TransportFactory>) {
        self.factory = factory;
    }

    /// Requests run off the UI thread and call `notify` when done (`Some`: the window); `None`
    /// finishes them before the command returns (except in the browser, which can't wait).
    pub fn set_background(&mut self, notify: Option<Notify>) {
        self.background = notify;
    }

    /// What `GET /v1/assist` last said.
    pub fn status(&self) -> Option<&AssistStatus> {
        self.status.as_ref()
    }

    /// Why `GET /v1/assist` last failed.
    pub fn status_error(&self) -> Option<&AssistError> {
        self.status_error.as_ref()
    }

    pub fn status_busy(&self) -> bool {
        self.status_busy
    }

    /// The request on its way.
    pub fn running(&self) -> Option<&Running> {
        self.running.as_ref()
    }

    /// The last request that ended.
    pub fn last(&self) -> Option<&Outcome> {
        self.last.as_ref()
    }

    /// Whether `assist.tick` has results to apply or events to report.
    pub fn wants_tick(&self) -> bool {
        !self.events.is_empty() || !self.inbox.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
    }

    /// Something is on its way.
    pub fn busy(&self) -> bool {
        self.running.is_some()
            || self.status_busy
            || self.consent_busy
            || self.plan.signing_in.is_some()
            || self.plan.signing_out
            || self.plan.models_busy
    }

    /// ChatGPT sign-in can be used here: the desktop app with a sign-in folder, or a test's plan.
    pub fn chatgpt_here(&mut self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let real = self.factory.is_none();
            self.plan.handle(real).is_some()
        }
        #[cfg(target_arch = "wasm32")]
        false
    }

    fn runs_in_background(&self) -> bool {
        self.background.is_some() || cfg!(target_arch = "wasm32")
    }
}

/// Whether the assistant can be reached from here: in the browser (the website's session), with
/// a test's transport, or signed in to the TuraOffice server.
pub fn available(s: &Session) -> std::result::Result<(), String> {
    if s.assist.factory.is_some() {
        return Ok(());
    }
    crate::cloud::available(s)
}

fn transport(s: &Session) -> std::result::Result<Arc<dyn Transport>, AssistError> {
    if let Some(f) = &s.assist.factory {
        return Ok(f());
    }
    crate::cloud::transport(s).map_err(|e| match e {
        docs::DocError::Account(a) => AssistError::of_transport(a),
        other => AssistError::Server(other.to_string()),
    })
}

/// The website's account page, where keys are saved (relative in the browser).
pub fn account_page(s: &Session) -> String {
    if cfg!(target_arch = "wasm32") {
        return "/account".into();
    }
    crate::account::server(s).map(|base| format!("{}/account", base.trim_end_matches('/'))).unwrap_or_else(|_| "/account".into())
}

fn error_text(e: &AssistError) -> EngineError {
    EngineError::Other(format!("[{}] {e}", e.kind()))
}

/// Starts `job`; in the background `Ok(None)`, else what it found.
fn start(s: &mut Session, job: Job) -> std::result::Result<Option<Done>, AssistError> {
    let transport = transport(s)?;
    let client = turaexcel_account::assist::Assist::new(transport);
    if s.assist.runs_in_background() {
        let inbox = s.assist.inbox.clone();
        let notify = s.assist.background.clone();
        docs::spawn(move || {
            Box::pin(async move {
                let done = perform(client, job).await;
                inbox.lock().unwrap_or_else(PoisonError::into_inner).push(done);
                if let Some(n) = notify {
                    n();
                }
            })
        })
        .map_err(|e| AssistError::Server(format!("Couldn't start the AI request: {e}")))?;
        return Ok(None);
    }
    Ok(Some(docs::block_on(perform(client, job))))
}

/// `assist.status`: asks the server again when `refresh` or never asked.
pub fn status(s: &mut Session, refresh: bool) -> Value {
    let reachable = available(s);
    let here = s.assist.chatgpt_here();
    #[cfg(not(target_arch = "wasm32"))]
    {
        if refresh {
            s.assist.plan.account_read = false;
        }
        let real = s.assist.factory.is_none();
        s.assist.plan.read_account(real);
    }
    if reachable.is_ok() && !s.assist.status_busy && (refresh || (s.assist.status.is_none() && s.assist.status_error.is_none())) {
        s.assist.status_busy = true;
        match start(s, Job::Status) {
            Ok(Some(done)) => apply(s, done),
            Ok(None) => {}
            Err(e) => {
                s.assist.status_busy = false;
                s.assist.status_error = Some(e);
            }
        }
    }
    status_json(s, reachable.err(), here)
}

/// The provider requests go to: the one picked when it is offered, else the default.
pub fn chosen_provider(s: &Session, here: bool) -> Option<String> {
    let picked = Some(s.prefs.assist_provider.clone()).filter(|p| !p.is_empty());
    match &s.assist.status {
        Some(st) => picked.filter(|p| st.choices(here).contains(p)).or_else(|| st.default_provider(here)),
        None => picked,
    }
}

/// The ChatGPT model requests use: the one picked when it is listed, else the first listed.
pub fn chosen_model(s: &Session) -> Option<String> {
    let models = &s.assist.plan.models;
    let picked = Some(s.prefs.assist_model.clone()).filter(|m| !m.is_empty());
    picked.filter(|m| models.is_empty() || models.iter().any(|x| &x.slug == m)).or_else(|| models.first().map(|m| m.slug.clone()))
}

fn error_json(e: &AssistError) -> Value {
    let mut v = json!({"kind": e.kind(), "message": e.to_string()});
    if let AssistError::Plan(p) = e {
        v["code"] = json!(p.code);
    }
    v
}

fn chatgpt_json(s: &Session, here: bool) -> Value {
    let a = &s.assist;
    let p = &a.plan;
    let models: Vec<Value> = p.models.iter().map(|m| json!({"slug": m.slug, "name": m.name})).collect();
    json!({
        "supported": here,
        "desktopOnly": cfg!(target_arch = "wasm32"),
        "allowed": a.status.as_ref().is_some_and(AssistStatus::chatgpt_allowed),
        "signedIn": p.account.is_some(),
        "email": p.account.as_ref().map(|c| c.email.clone()),
        "planUsage": p.account.as_ref().is_some_and(|c| c.plan_usage),
        "models": models,
        "model": chosen_model(s),
        "modelsLoading": p.models_busy,
        "welcomePending": p.welcome_pending,
        "signingIn": p.signing_in.is_some(),
        "signingOut": p.signing_out,
        "revokeUnconfirmed": p.revoke_unconfirmed,
        "error": p.error.as_ref().map(error_json),
        "manageUsageUrl": MANAGE_USAGE_URL,
    })
}

/// Where people review and manage their ChatGPT plan usage.
pub const MANAGE_USAGE_URL: &str = "https://chatgpt.com/settings/usage";

fn status_json(s: &Session, unavailable: Option<String>, here: bool) -> Value {
    let a = &s.assist;
    let server = a.status.as_ref().map(|st| {
        let providers: Vec<Value> = st
            .choices(here)
            .iter()
            .map(|p| json!({"id": p, "label": turaexcel_account::assist::provider_label(p), "hasKey": st.has_key(p)}))
            .collect();
        json!({"enabled": st.enabled, "disabledReason": st.disabled_reason, "modes": st.modes, "providers": providers,
            "preferred": st.preferred, "defaultProvider": st.default_provider(here), "ownKeys": st.own_keys, "orgKey": st.org_key,
            "chatgptAllowed": st.chatgpt_allowed(), "apiKeyAllowed": st.api_key_allowed(),
            "notice": st.notice, "noticeParagraphs": st.notice_paragraphs(), "noticeVersion": st.notice_version})
    });
    let consent = a
        .status
        .as_ref()
        .map(|st| json!({"given": st.consent.given, "version": st.consent.version, "at": st.consent.at, "noticeVersion": st.notice_version}));
    json!({
        "available": unavailable.is_none(), "unavailableReason": unavailable,
        "server": server,
        "error": a.status_error.as_ref().map(error_json),
        "checking": a.status_busy,
        "consent": consent,
        "consentBusy": a.consent_busy,
        "consentError": a.consent_error.as_ref().map(error_json),
        "provider": chosen_provider(s, here),
        "chatgpt": chatgpt_json(s, here),
        "accountPage": account_page(s),
        "running": a.running.as_ref().map(Running::json),
        "last": a.last.as_ref().map(Outcome::json),
    })
}

/// `assist.consent`: agree to the server's notice (the version shown; by default the one the
/// server last gave) or withdraw. In the background `{started}`, else the new consent.
pub fn consent(s: &mut Session, accept: bool, version: Option<i64>) -> Result<Value> {
    let version = match (version, &s.assist.status) {
        (Some(v), _) => v,
        (None, Some(st)) => st.notice_version,
        (None, None) if !accept => 0,
        (None, None) => return Err(EngineError::Other("read the notice first: assist.status gives it and its version".into())),
    };
    if s.assist.consent_busy {
        return Err(EngineError::Other("the consent is being saved".into()));
    }
    s.assist.consent_busy = true;
    s.assist.consent_error = None;
    match start(s, Job::Consent { accept, version }) {
        Ok(None) => Ok(json!({"started": true})),
        Ok(Some(done)) => {
            apply(s, done);
            s.assist.events.clear();
            if let Some(e) = &s.assist.consent_error {
                return Err(error_text(e));
            }
            Ok(json!({"consent": s.assist.status.as_ref().map(|st| st.consent.given)}))
        }
        Err(e) => {
            s.assist.consent_busy = false;
            s.assist.consent_error = Some(e.clone());
            Err(error_text(&e))
        }
    }
}

/// What `assist.run` was asked for.
pub struct RunSpec {
    pub action: String,
    pub instruction: Option<String>,
    pub text: String,
    pub sent: Value,
    pub history: Vec<Turn>,
    pub provider: Option<String>,
    pub language: Option<String>,
    /// Clean up text: the cells to improve, sent together as a JSON array.
    pub cells: Option<Vec<(CellRef, String)>>,
    pub doc: Option<u64>,
    pub sheet: usize,
}

/// Starts a request (`assist.run`): `{started, id, sent}` in the background, else the outcome.
pub fn run(s: &mut Session, spec: RunSpec) -> Result<Value> {
    if s.assist.running.is_some() {
        return Err(EngineError::Other("an AI request is already running: wait for it or cancel it (assist.cancel)".into()));
    }
    s.assist.next_id += 1;
    let id = s.assist.next_id;
    let cells = spec.cells.unwrap_or_default();
    let (action, instruction, text) = if cells.is_empty() {
        (spec.action.clone(), spec.instruction, spec.text)
    } else {
        let texts: Vec<&str> = cells.iter().map(|(_, t)| t.as_str()).collect();
        let mut instruction = clean_instruction(spec.action == "paraphrase");
        if let Some(extra) = spec.instruction {
            instruction.push_str(&format!(" Also: {extra}"));
        }
        // `ask`, so the reply follows the JSON format rather than a rewriting action's.
        ("ask".to_string(), Some(instruction), json!(texts).to_string())
    };
    // The server's word on modes and consent first (the window asked for it already).
    if s.assist.status.is_none() && !s.assist.runs_in_background() && available(s).is_ok() {
        status(s, false);
    }
    // Nothing is sent before the person agreed to the notice (the server refuses it too).
    if s.assist.status.as_ref().is_some_and(|st| !st.consented()) {
        return Err(error_text(&AssistError::ConsentRequired));
    }
    let here = s.assist.chatgpt_here();
    let provider = spec.provider.or_else(|| chosen_provider(s, here));
    let request = AssistRequest { action, instruction, text, history: spec.history, provider: provider.clone(), language: spec.language };
    let (job, cancel) = job_for(s, id, request)?;
    s.assist.running = Some(Running {
        id,
        action: spec.action.clone(),
        sent: spec.sent.clone(),
        cells,
        doc: spec.doc,
        sheet: spec.sheet,
        provider: provider.unwrap_or_default(),
        cancel,
    });
    match start(s, job) {
        Ok(None) => Ok(json!({"started": true, "id": id, "sent": spec.sent})),
        Ok(Some(d)) => {
            apply(s, d);
            s.assist.events.clear();
            let outcome = s.assist.last.as_ref().filter(|o| o.id == id).ok_or_else(|| EngineError::Other("the AI request was lost".into()))?;
            match &outcome.result {
                Ok(_) => Ok(outcome.json()),
                Err(e) => Err(error_text(e)),
            }
        }
        Err(e) => {
            s.assist.running = None;
            s.assist.last = Some(Outcome { id, action: spec.action, sent: spec.sent, result: Err(e.clone()) });
            Err(error_text(&e))
        }
    }
}

/// The job for `request`: one's own ChatGPT plan (with its cancel switch), else the server's.
fn job_for(s: &mut Session, id: u64, request: AssistRequest) -> Result<(Job, Option<Arc<AtomicBool>>)> {
    if request.provider.as_deref() != Some(CHATGPT) {
        return Ok((Job::Ask { id, request }, None));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let real = s.assist.factory.is_none();
        let plan = s.assist.plan.handle(real).ok_or_else(|| error_text(&AssistError::Plan(PlanError::desktop_only())))?;
        // Not signed in: nothing goes to the server either.
        if plan.account().is_none() {
            s.assist.plan.account_read = false;
            return Err(error_text(&AssistError::Plan(turaexcel_account::chatgpt::signin::Error::NotSignedIn.into())));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let model = chosen_model(s);
        Ok((Job::Plan { id, request, plan, model, cancel: cancel.clone() }, Some(cancel)))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (s, id);
        Err(error_text(&AssistError::Plan(PlanError::desktop_only())))
    }
}

/// `assist.cancel`: stops waiting for the request on its way. A request to OpenAI with one's own
/// ChatGPT plan stops reading the answer and closes the connection; the server's provider may
/// still finish a request it was sent.
pub fn cancel(s: &mut Session) -> Value {
    match s.assist.running.take() {
        Some(r) => {
            if let Some(c) = &r.cancel {
                c.store(true, Ordering::Relaxed);
            }
            json!({"cancelled": true, "id": r.id})
        }
        None => json!({"cancelled": false}),
    }
}

/// Puts a finished request into the session.
fn apply(s: &mut Session, done: Done) {
    match done {
        Done::Consent(result) => {
            s.assist.consent_busy = false;
            match result {
                Ok(st) => {
                    s.assist.status = Some(st);
                    s.assist.status_error = None;
                }
                Err(e) => {
                    // A changed notice: read it again before agreeing.
                    if e == AssistError::NoticeChanged {
                        s.assist.status = None;
                    }
                    s.assist.consent_error = Some(e);
                }
            }
            s.assist.events.push(json!({"kind": "consent"}));
        }
        #[cfg(not(target_arch = "wasm32"))]
        Done::SignIn(result) => apply_sign_in(s, result),
        #[cfg(not(target_arch = "wasm32"))]
        Done::SignOut(result) => {
            s.assist.plan.signing_out = false;
            match result {
                Ok(revoked) => {
                    s.assist.plan.account = None;
                    s.assist.plan.models.clear();
                    s.assist.plan.revoke_unconfirmed = !revoked;
                    s.assist.plan.error = None;
                }
                Err(e) => s.assist.plan.error = Some(e),
            }
            s.assist.events.push(json!({"kind": "signOut"}));
        }
        #[cfg(not(target_arch = "wasm32"))]
        Done::Models(result) => {
            s.assist.plan.models_busy = false;
            match result {
                Ok(list) => s.assist.plan.models = list,
                Err(e) => s.assist.plan.error = Some(e),
            }
            s.assist.events.push(json!({"kind": "models"}));
        }
        Done::Status(result) => {
            s.assist.status_busy = false;
            match result {
                Ok(st) => {
                    s.assist.status = Some(st);
                    s.assist.status_error = None;
                }
                Err(e) => s.assist.status_error = Some(e),
            }
            s.assist.events.push(json!({"kind": "status"}));
        }
        Done::Reply { id, result, models } => {
            if let Some(list) = models {
                s.assist.plan.models = list;
            }
            if let Err(e) = &result {
                after_failure(s, e);
            }
            let Some(running) = s.assist.running.take_if(|r| r.id == id) else { return };
            let result = result.and_then(|reply| {
                if !running.cells.is_empty() {
                    let texts = texts_of_reply(&reply.text, running.cells.len()).map_err(AssistError::Server)?;
                    let cells: Vec<CleanCell> = running
                        .cells
                        .iter()
                        .zip(texts)
                        .map(|((cell, before), after)| CleanCell {
                            cell: *cell,
                            before: before.clone(),
                            after: after.trim().to_string(),
                            error: None,
                        })
                        .collect();
                    let changed = cells.iter().filter(|c| c.after != c.before).count();
                    let text = format!("{changed} of {} cells would change.", cells.len());
                    return Ok(Answer { reply: AssistReply { text: text.clone(), ..reply }, formula: None, explanation: text, cells });
                }
                Ok(if running.action == "formula" {
                    let (formula, explanation) = formula_of_reply(&reply.text);
                    let formula = formula.map(|f| {
                        let error = check_formula(&f).err();
                        FormulaCheck { valid: error.is_none(), formula: f, error }
                    });
                    Answer { reply, formula, explanation, cells: Vec::new() }
                } else {
                    let explanation = reply.text.trim().to_string();
                    Answer { reply, formula: None, explanation, cells: Vec::new() }
                })
            });
            finish(s, running, result);
        }
    }
}

/// What a failed request says about the server's view or the sign-in: read them again.
fn after_failure(s: &mut Session, e: &AssistError) {
    match e.kind() {
        "consentRequired" | "noticeChanged" | "assistDisabled" | "modeNotAllowed" => {
            s.assist.status = None;
            s.assist.status_error = None;
        }
        "chatgptSignIn" => s.assist.plan.account_read = false,
        _ => {}
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn apply_sign_in(s: &mut Session, result: Res<(Connected, Vec<ModelChoice>)>) {
    s.assist.plan.signing_in = None;
    match result {
        Ok((account, models)) => {
            s.assist.plan.welcome_pending = account.plan_usage && !s.prefs.assist_welcome_seen;
            s.assist.plan.error = (!account.plan_usage).then(|| {
                AssistError::Plan(turaexcel_account::assist::PlanError {
                    code: "plan_not_allowed".into(),
                    message: "You're signed in, but using your ChatGPT plan in this app wasn't allowed. Continue with ChatGPT again and allow it."
                        .into(),
                    needs_sign_in: true,
                })
            });
            s.assist.plan.account = Some(account);
            s.assist.plan.account_read = true;
            s.assist.plan.models = models;
            s.assist.plan.revoke_unconfirmed = false;
            if s.prefs.assist_provider.is_empty() || s.prefs.assist_provider == CHATGPT {
                s.prefs.assist_provider = CHATGPT.into();
            }
        }
        Err(e) => s.assist.plan.error = Some(e),
    }
    s.assist.events.push(json!({"kind": "signIn"}));
}

fn finish(s: &mut Session, running: Running, result: std::result::Result<Answer, AssistError>) {
    let outcome = Outcome { id: running.id, action: running.action, sent: running.sent, result };
    let mut event = outcome.json();
    event["kind"] = json!(if outcome.result.is_ok() { "done" } else { "failed" });
    if let Err(e) = &outcome.result {
        log::info!("assist: request failed: {}", e.kind());
    }
    s.assist.events.push(event);
    s.assist.last = Some(outcome);
}

/// Runs blocking work (the ChatGPT sign-in, sign-out, model list) on a thread of its own in the
/// window, else before the command returns.
#[cfg(not(target_arch = "wasm32"))]
fn start_blocking(s: &mut Session, work: impl FnOnce() -> Done + Send + 'static) -> std::result::Result<Option<Done>, AssistError> {
    let Some(notify) = s.assist.background.clone() else { return Ok(Some(work())) };
    let inbox = s.assist.inbox.clone();
    std::thread::Builder::new()
        .name("chatgpt-signin".into())
        .spawn(move || {
            let done = work();
            inbox.lock().unwrap_or_else(PoisonError::into_inner).push(done);
            notify();
        })
        .map(|_| None)
        .map_err(|e| AssistError::Server(format!("Couldn't start: {e}")))
}

/// The plan, or why ChatGPT sign-in can't be used here.
#[cfg(not(target_arch = "wasm32"))]
fn plan_handle(s: &mut Session) -> Result<Arc<dyn turaexcel_account::chatgpt::Plan>> {
    let real = s.assist.factory.is_none();
    s.assist.plan.handle(real).ok_or_else(|| error_text(&AssistError::Plan(PlanError::desktop_only())))
}

#[cfg(target_arch = "wasm32")]
fn desktop_only() -> EngineError {
    error_text(&AssistError::Plan(PlanError::desktop_only()))
}

/// Applies `done` now (no background), or says it started.
#[cfg(not(target_arch = "wasm32"))]
fn started_or_applied(s: &mut Session, done: Option<Done>) -> Value {
    match done {
        None => json!({"started": true}),
        Some(d) => {
            apply(s, d);
            s.assist.events.clear();
            let here = s.assist.chatgpt_here();
            chatgpt_json(s, here)
        }
    }
}

/// `assist.signIn`: "Continue with ChatGPT" in the system browser (desktop only). `new_account`
/// registers another ChatGPT account or workspace instead of the one saved on this computer.
pub fn sign_in(s: &mut Session, new_account: bool) -> Result<Value> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if s.assist.status.as_ref().is_some_and(|st| !st.chatgpt_allowed()) {
            return Err(error_text(&AssistError::ModeNotAllowed("Signing in with ChatGPT is turned off by your TuraOffice administrator.".into())));
        }
        if s.assist.plan.signing_in.is_some() {
            return Err(EngineError::Other("ChatGPT sign-in is already waiting for the browser".into()));
        }
        let plan = plan_handle(s)?;
        let cancel = Arc::new(AtomicBool::new(false));
        s.assist.plan.signing_in = Some(cancel.clone());
        s.assist.plan.error = None;
        let kind =
            if new_account { turaexcel_account::chatgpt::SignInKind::NewRegistration } else { turaexcel_account::chatgpt::SignInKind::Continue };
        let work = move || {
            Done::SignIn(plan.sign_in(kind, &cancel).map_err(plan_error).map(|a| {
                let models = if a.plan_usage { plan.models().map(choices).unwrap_or_default() } else { Vec::new() };
                (Connected { email: a.email, plan_usage: a.plan_usage }, models)
            }))
        };
        match start_blocking(s, work) {
            Ok(done) => {
                let out = started_or_applied(s, done);
                if let Some(e) = s.assist.plan.error.as_ref().filter(|_| out.get("started").is_none() && s.assist.plan.account.is_none()) {
                    return Err(error_text(e));
                }
                Ok(out)
            }
            Err(e) => {
                s.assist.plan.signing_in = None;
                Err(error_text(&e))
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (s, new_account);
        Err(desktop_only())
    }
}

/// `assist.signInCancel`: stops waiting for the browser.
pub fn sign_in_cancel(s: &mut Session) -> Value {
    match s.assist.plan.signing_in.take() {
        Some(c) => {
            c.store(true, Ordering::Relaxed);
            json!({"cancelled": true})
        }
        None => json!({"cancelled": false}),
    }
}

/// `assist.signOut`: ends the ChatGPT session at OpenAI and clears the tokens on this computer.
pub fn sign_out(s: &mut Session) -> Result<Value> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let plan = plan_handle(s)?;
        s.assist.plan.signing_out = true;
        let work = move || Done::SignOut(plan.sign_out().map(|o| o.revoked).map_err(plan_error));
        match start_blocking(s, work) {
            Ok(done) => Ok(started_or_applied(s, done)),
            Err(e) => {
                s.assist.plan.signing_out = false;
                Err(error_text(&e))
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        Err(desktop_only())
    }
}

/// `assist.models`: the models the ChatGPT account may use; `refresh` asks OpenAI again.
pub fn models(s: &mut Session, refresh: bool) -> Result<Value> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let plan = plan_handle(s)?;
        if (refresh || s.assist.plan.models.is_empty()) && !s.assist.plan.models_busy && s.assist.plan.account.is_some() {
            s.assist.plan.models_busy = true;
            let work = move || Done::Models(plan.models().map(choices).map_err(plan_error));
            match start_blocking(s, work) {
                Ok(done) => return Ok(started_or_applied(s, done)),
                Err(e) => {
                    s.assist.plan.models_busy = false;
                    return Err(error_text(&e));
                }
            }
        }
        let here = s.assist.chatgpt_here();
        Ok(chatgpt_json(s, here))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (s, refresh);
        Err(desktop_only())
    }
}

/// `assist.setModel`: the ChatGPT model to use (one of those listed; empty for the first).
pub fn set_model(s: &mut Session, model: &str) -> Result<Value> {
    let model = model.trim();
    if !model.is_empty() && !s.assist.plan.models.is_empty() && !s.assist.plan.models.iter().any(|m| m.slug == model) {
        return Err(EngineError::Other(format!("`{model}` isn't one of the models your ChatGPT account may use")));
    }
    s.prefs.assist_model = model.to_string();
    Ok(json!({"model": chosen_model(s)}))
}

/// `assist.setProvider`: `chatgpt` (one's own ChatGPT plan), `claude` or `openai` (an API key on
/// the TuraOffice website); empty for the default.
pub fn set_provider(s: &mut Session, provider: &str) -> Result<Value> {
    let provider = provider.trim();
    if !provider.is_empty() && !turaexcel_account::assist::PROVIDERS.iter().any(|(id, _)| *id == provider) {
        return Err(EngineError::Other("`provider` must be chatgpt, claude or openai".into()));
    }
    let here = s.assist.chatgpt_here();
    if let Some(st) = &s.assist.status
        && !provider.is_empty()
        && !st.choices(here).iter().any(|p| p == provider)
    {
        return Err(EngineError::Other(format!("`{provider}` isn't offered here: {}", st.choices(here).join(", "))));
    }
    s.prefs.assist_provider = provider.to_string();
    Ok(json!({"provider": chosen_provider(s, here)}))
}

/// `assist.dismissWelcome`: "You're using your ChatGPT plan" was read; it isn't shown again.
pub fn dismiss_welcome(s: &mut Session) -> Value {
    s.assist.plan.welcome_pending = false;
    s.prefs.assist_welcome_seen = true;
    json!({"welcomeSeen": true})
}

/// `assist.tick`: applies requests that finished in the background; what happened.
pub fn tick(s: &mut Session) -> Value {
    let done: Vec<Done> = std::mem::take(&mut *s.assist.inbox.lock().unwrap_or_else(PoisonError::into_inner));
    for d in done {
        apply(s, d);
    }
    json!({"events": std::mem::take(&mut s.assist.events)})
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_formula_is_read_from_a_reply_in_a_code_block_or_on_its_own_line() {
        let (f, why) = formula_of_reply("```\n=SUM(B2:B9)\n```\nAdds column B.");
        assert_eq!(f.as_deref(), Some("=SUM(B2:B9)"));
        assert_eq!(why, "Adds column B.");
        let (f, why) = formula_of_reply("Use this:\n`=AVERAGE(C2:C20)`\nIt averages.");
        assert_eq!(f.as_deref(), Some("=AVERAGE(C2:C20)"));
        assert_eq!(why, "Use this:\nIt averages.");
        let (f, why) = formula_of_reply("I can't write that.");
        assert_eq!((f, why.as_str()), (None, "I can't write that."));
    }

    #[test]
    fn formulas_are_checked_with_the_parser() {
        assert!(check_formula("=SUM(A1:A3)*2").is_ok());
        assert!(check_formula("SUM(A1)").unwrap_err().contains("starts with ="));
        assert!(check_formula("=SUM(A1:A3").unwrap_err().contains("doesn't parse"));
        assert!(check_formula(&format!("={}", "1+".repeat(5000))).is_err());
    }

    #[test]
    fn clean_up_replies_are_read_as_a_json_array_of_the_same_length() {
        assert_eq!(texts_of_reply("```json\n[\"a\", \"b\\nc\"]\n```", 2).unwrap(), vec!["a".to_string(), "b\nc".to_string()]);
        assert!(texts_of_reply("[\"a\"]", 2).unwrap_err().contains("1 of 2"));
        assert!(texts_of_reply("Sorry, no.", 1).unwrap_err().contains("couldn't be read"));
    }

    #[test]
    fn long_cell_text_is_cut_and_flattened() {
        assert_eq!(field("a\tb\nc"), "a b c");
        let long = "é".repeat(MAX_CELL_CHARS + 10);
        let f = field(&long);
        assert_eq!(f.chars().count(), MAX_CELL_CHARS + 1);
        assert!(f.ends_with('…'));
    }
}
