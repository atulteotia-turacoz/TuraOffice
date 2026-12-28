//! The AI assistant (`assist.*` commands, `cmd::assist`; `docs/ai-assistant.md`): requests to the
//! TuraOffice server's `/v1/assist`, which sends them to Claude or ChatGPT (OpenAI) with the key
//! the person saved on the TuraOffice website. The app never holds a provider key.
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

use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use turaexcel_account::assist::{AssistError, AssistReply, AssistRequest, AssistStatus, Turn};
use turaexcel_account::docs::{self, Transport};
use turaexcel_core::{CellRef, RangeRef, Value as CellValue, col_to_letters};
use turaexcel_model::{Sheet, Workbook};

use crate::cloud::{Notify, TransportFactory};
use crate::{EngineError, Result, Session};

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
    Ask { id: u64, request: AssistRequest },
}

enum Done {
    Status(std::result::Result<AssistStatus, AssistError>),
    Reply { id: u64, result: std::result::Result<AssistReply, AssistError> },
}

async fn perform(client: turaexcel_account::assist::Assist, job: Job) -> Done {
    match job {
        Job::Status => Done::Status(client.status().await),
        Job::Ask { id, request } => Done::Reply { id, result: client.run(&request).await },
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
}

impl Running {
    fn json(&self) -> Value {
        json!({"id": self.id, "action": self.action, "sent": self.sent, "cells": self.cells.len()})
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
        self.running.is_some() || self.status_busy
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
    status_json(s, reachable.err())
}

fn status_json(s: &Session, unavailable: Option<String>) -> Value {
    let a = &s.assist;
    let server = a.status.as_ref().map(|st| {
        let providers: Vec<Value> =
            st.providers.iter().map(|p| json!({"id": p, "label": turaexcel_account::assist::provider_label(p), "hasKey": st.has_key(p)})).collect();
        json!({"enabled": st.enabled, "providers": providers, "preferred": st.preferred, "defaultProvider": st.default_provider(),
            "ownKeys": st.own_keys, "orgKey": st.org_key, "notice": st.notice})
    });
    json!({
        "available": unavailable.is_none(), "unavailableReason": unavailable,
        "server": server,
        "error": a.status_error.as_ref().map(|e| json!({"kind": e.kind(), "message": e.to_string()})),
        "checking": a.status_busy,
        "noticeAccepted": s.prefs.assist_notice_accepted,
        "accountPage": account_page(s),
        "running": a.running.as_ref().map(Running::json),
        "last": a.last.as_ref().map(Outcome::json),
    })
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
    let request = AssistRequest { action, instruction, text, history: spec.history, provider: spec.provider, language: spec.language };
    let job = Job::Ask { id, request };
    s.assist.running = Some(Running { id, action: spec.action.clone(), sent: spec.sent.clone(), cells, doc: spec.doc, sheet: spec.sheet });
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

/// `assist.cancel`: stops waiting for the request on its way.
pub fn cancel(s: &mut Session) -> Value {
    match s.assist.running.take() {
        Some(r) => json!({"cancelled": true, "id": r.id}),
        None => json!({"cancelled": false}),
    }
}

/// Puts a finished request into the session.
fn apply(s: &mut Session, done: Done) {
    match done {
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
        Done::Reply { id, result } => {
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
