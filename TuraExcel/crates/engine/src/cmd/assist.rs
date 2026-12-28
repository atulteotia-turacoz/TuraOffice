//! Formulas › AI Assistant (`crate::assist`, `docs/ai-assistant.md`): questions about the selected
//! data, formulas written from a description, formulas explained, summaries and trends, and text
//! cells cleaned up, with the person's own ChatGPT plan (signed in on this computer) or through the
//! TuraOffice server with an API key saved on the website, after they agreed to the notice.
//!
//! `assist.status`, `assist.run`, `assist.cancel`, `assist.tick`, `assist.context`, the consent and
//! the ChatGPT sign-in commands talk to the server or OpenAI, or read the workbook, and are not
//! journaled (replaying one would send data again).
//! `assist.insertFormula` and `assist.applyText` change cells through `cell.set`, each as one undo
//! step, and are journaled with the text they put in, so a replay doesn't ask the assistant again.

use serde_json::{Value, json};
use turaexcel_account::assist::{ACTIONS, Turn};
use turaexcel_core::{CellRef, RangeRef};

use super::{CommandSpec, always, bad, bool_param, cmd, has_doc, str_param, target_sheet};
use crate::assist::{self, MAX_ROWS, MAX_ROWS_LIMIT, MAX_TEXT_CELLS, RunSpec};
use crate::{EngineError, Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(query "assist.status", "AI Assistant Status", ["Formulas", "AI Assistant"], None,
            "{refresh?: bool (ask the server again)} → {available, unavailableReason, server: {enabled, disabledReason: server|organisation|account|no_apps|null, modes: [chatgpt_signin|api_key|claude_desktop|claude_connector], providers: [{id: chatgpt|claude|openai, label, hasKey}], preferred, defaultProvider, ownKeys, orgKey, chatgptAllowed, apiKeyAllowed, notice, noticeParagraphs, noticeVersion}|null, error: {kind, message}|null, checking, consent: {given, version, at (Unix seconds), noticeVersion}|null, consentBusy, consentError, provider (where requests go), chatgpt: {supported (this build can sign in), desktopOnly, allowed, signedIn, email, planUsage, models: [{slug, name}], model, modelsLoading, welcomePending, signingIn, signingOut, revokeUnconfirmed, error, manageUsageUrl}, accountPage (where API keys are saved), running: {id, action, sent, cells, provider}|null, last: outcome|null} (the AI assistant: one's own ChatGPT plan from this computer, or an API key on the TuraOffice website; the ChatGPT sign-in stays on this computer)",
            always, status),
        cmd!(query "assist.run", "Ask the AI Assistant", ["Formulas", "AI Assistant"], None,
            "{action: ask|summarize|formula|explain|improve|paraphrase (or another server action), instruction?: text (the question or description), source?: selection|formula|cells|none (default: formula for explain, cells for improve/paraphrase, else selection), range?: \"A1:D20\" (default: the selection; a single cell means the sheet's used cells), sheet?, maxRows?: n (default 200, at most 2000), history?: [{role: user|assistant, content}], provider?: chatgpt|claude|openai (default: the one picked, else the ChatGPT plan when offered), language?: BCP-47} → {id, action, ok, text, explanation, provider, model, truncated, sent: {sheet, range, rows, totalRows, cut, note}, formula?: {formula, valid, error} (action formula: checked with the formula parser), cells?: [{cell, before, after, changed, error}] (source cells: the text cells, at most 50, in one request)} (nothing is sent before the person agreed to the notice (assist.consent); chatgpt: the TuraOffice server checks the request and builds the prompt, then it goes from this computer to OpenAI with the person's own ChatGPT sign-in; claude/openai: the server sends it with the API key saved on the website; in the app it runs in the background ({started, id, sent}) and assist.tick reports the outcome; errors start with [errorKind]: consentRequired, assistDisabled, modeNotAllowed, noKey, offline, signedOut, rateLimited, tooLarge, providerError, usageLimit, notEligible, routeNotSupported, chatgptSignIn, desktopOnly, chatgptError)",
            can_run, run),
        cmd!(query "assist.context", "AI Assistant Data", ["Formulas", "AI Assistant"], None,
            "{source?: selection|formula|cells, range?, sheet?, maxRows?} → {text, sent: {sheet, range, rows, totalRows, cut, note}} or {cells: [{cell, text}], total} (what assist.run would send; nothing is sent)",
            has_doc, context),
        cmd!(query "assist.cancel", "Cancel AI Request", ["Formulas", "AI Assistant"], None,
            "{} → {cancelled, id?} (stops waiting for the running request; its answer is dropped. The provider may still finish it)",
            always, cancel),
        cmd!(query "assist.tick", "AI Assistant Tick", [], None,
            "{} → {events: [{kind: status|done|failed, id?, ...outcome}]} (applies requests that finished in the background; the app runs it while one is on its way)",
            always, tick),
        cmd!(query "assist.consent", "AI Assistant Consent", ["Formulas", "AI Assistant"], None,
            "{accept?: bool (default true; false withdraws), version?: n (the notice version shown; default: the one assist.status gave)} → {consent} or {started} (records the person's consent to the server's notice on the TuraOffice server; nothing is sent to an AI provider before it. [noticeChanged]: the notice changed since it was shown: read it again)",
            always, consent),
        cmd!(query "assist.acceptNotice", "AI Data Notice", [], None,
            "{accepted?: bool (default true)} → as assist.consent (the older name)",
            always, accept_notice),
        cmd!(query "assist.signIn", "Continue with ChatGPT", ["Formulas", "AI Assistant"], None,
            "{newAccount?: bool (register another ChatGPT account or workspace)} → chatgpt status, or {started} in the app (opens the system browser at OpenAI's sign-in; the desktop app only, not the CLI or MCP's own sessions. The tokens stay on this computer, readable only by you)",
            always, sign_in),
        cmd!(query "assist.signInCancel", "Cancel ChatGPT Sign-in", [], None,
            "{} → {cancelled} (stops waiting for the browser)",
            always, sign_in_cancel),
        cmd!(query "assist.signOut", "Disconnect ChatGPT", ["Formulas", "AI Assistant"], None,
            "{} → chatgpt status, or {started} in the app (ends the session at OpenAI and clears the tokens on this computer; revokeUnconfirmed: OpenAI didn't confirm, disconnect the app in ChatGPT's settings)",
            always, sign_out),
        cmd!(query "assist.models", "ChatGPT Models", [], None,
            "{refresh?: bool} → chatgpt status with models: [{slug, name}] (the models the ChatGPT account may use, in OpenAI's order)",
            always, models),
        cmd!(query "assist.setModel", "ChatGPT Model", [], None,
            "{model: slug (empty: the first listed)} → {model}",
            always, set_model),
        cmd!(query "assist.setProvider", "AI Provider", [], None,
            "{provider: chatgpt|claude|openai (empty: the default)} → {provider}",
            always, set_provider),
        cmd!(query "assist.dismissWelcome", "ChatGPT Plan Message Read", [], None,
            "{} → {welcomeSeen} (\"You're using your ChatGPT plan\" isn't shown again)",
            always, dismiss_welcome),
        cmd!(
            "assist.insertFormula",
            "Insert AI Formula",
            ["Formulas", "AI Assistant"],
            None,
            "{formula: \"=…\", cell?: \"B2\" (default: the active cell), sheet?} → {cell, value} (checks the formula with the formula parser and enters it like typing it; one undo step)",
            has_doc,
            insert_formula
        ),
        cmd!(
            "assist.applyText",
            "Apply AI Text",
            ["Formulas", "AI Assistant"],
            None,
            "{cells: [{cell: \"A2\", text}], sheet?} → {cells: n} (puts the text in each cell, as Clean up text's preview shows it; all of them are one undo step)",
            has_doc,
            apply_text
        ),
    ]
}

fn can_run(s: &Session) -> std::result::Result<(), String> {
    assist::available(s)
}

fn status(s: &mut Session, p: &Value) -> Result<Value> {
    Ok(assist::status(s, bool_param(p, "refresh").unwrap_or(false)))
}

fn max_rows(p: &Value) -> usize {
    p.get("maxRows").and_then(Value::as_u64).map_or(MAX_ROWS, |n| usize::try_from(n).unwrap_or(MAX_ROWS_LIMIT).clamp(1, MAX_ROWS_LIMIT))
}

/// The range a request is about: `range`, else the selection; a single cell is the used cells.
fn source_range(s: &Session, p: &Value, si: usize) -> Result<RangeRef> {
    let d = s.doc()?;
    let sh = d.wb.sheets.get(si).ok_or_else(|| bad("assist", "no such sheet"))?;
    if let Some(r) = str_param(p, "range") {
        let (_, body) = super::split_sheet(r);
        let r = RangeRef::parse(body).ok_or_else(|| bad("assist", format!("not a range: `{r}`")))?;
        return Ok(assist::data_range(sh, r));
    }
    let selection = if si == d.wb.active_sheet() { d.selection.current() } else { RangeRef::cell(CellRef::default()) };
    Ok(assist::data_range(sh, selection))
}

/// The cell a request or an insert is about: `cell`, else the active cell.
fn cell_of(s: &Session, p: &Value, si: usize) -> Result<CellRef> {
    Ok(super::cell_param_on(s, p, "cell", si)?.unwrap_or(s.doc()?.selection.active))
}

fn default_source(action: &str) -> &'static str {
    match action {
        "explain" => "formula",
        "improve" | "paraphrase" => "cells",
        _ => "selection",
    }
}

/// What a request sends: (text, sent, cells for Clean up text).
type Gathered = (String, Value, Option<Vec<(CellRef, String)>>);

fn gather(s: &Session, p: &Value, source: &str, action: &str) -> Result<Gathered> {
    const ID: &str = "assist.run";
    if source == "none" {
        return Ok((String::new(), json!({}), None));
    }
    let si = target_sheet(s, p)?;
    let wb = &s.doc()?.wb;
    match source {
        "selection" => {
            let range = source_range(s, p, si)?;
            if action == "formula" {
                // The data around the formula, so the assistant knows the columns and rows.
                let active = cell_of(s, p, si)?;
                let sheet = wb.sheets.get(si).map(|sh| sh.name.clone()).unwrap_or_default();
                let ctx = assist::range_context(wb, si, range, assist::FORMULA_ROWS);
                let mut text = format!("The formula goes in cell {} of sheet {sheet}.\n", active.a1());
                let sent = match &ctx {
                    Some(c) => {
                        text.push_str(&c.text);
                        c.json()
                    }
                    None => json!({"sheet": sheet, "rows": 0}),
                };
                return Ok((text, sent, None));
            }
            let ctx = assist::range_context(wb, si, range, max_rows(p)).ok_or_else(|| bad(ID, "the selected cells are empty"))?;
            let mut text = ctx.text.clone();
            if let Some(note) = ctx.note() {
                text.push_str(&format!("({note})\n"));
            }
            Ok((text, ctx.json(), None))
        }
        "formula" => {
            let c = cell_of(s, p, si)?;
            let text = assist::formula_context(wb, si, c).map_err(|e| bad(ID, e))?;
            let sheet = wb.sheets.get(si).map(|sh| sh.name.clone()).unwrap_or_default();
            Ok((text, json!({"sheet": sheet, "cell": c.a1()}), None))
        }
        "cells" => {
            let range = source_range(s, p, si)?;
            let (cells, total) = assist::text_cells(wb, si, range, MAX_TEXT_CELLS);
            if cells.is_empty() {
                return Err(bad(ID, "the selection has no text cells (cells with formulas, numbers and dates are left alone)"));
            }
            let note = (total > cells.len()).then(|| format!("Only the first {} of {} text cells are sent.", cells.len(), total));
            let sheet = wb.sheets.get(si).map(|sh| sh.name.clone()).unwrap_or_default();
            let sent =
                json!({"sheet": sheet, "range": range.a1(), "cells": cells.len(), "totalCells": total, "cut": total > cells.len(), "note": note});
            Ok((String::new(), sent, Some(cells)))
        }
        other => Err(bad(ID, format!("`source` must be selection, formula, cells or none, not `{other}`"))),
    }
}

fn history(p: &Value) -> Result<Vec<Turn>> {
    let Some(list) = p.get("history").and_then(Value::as_array) else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for t in list {
        let role = t.get("role").and_then(Value::as_str).unwrap_or_default();
        let content = t.get("content").and_then(Value::as_str).unwrap_or_default();
        if !matches!(role, "user" | "assistant") {
            return Err(bad("assist.run", "each `history` entry needs role user or assistant"));
        }
        out.push(Turn { role: role.into(), content: content.into() });
    }
    let skip = out.len().saturating_sub(assist::MAX_HISTORY);
    Ok(out.split_off(skip))
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "assist.run";
    let action = str_param(p, "action").map(str::trim).filter(|a| !a.is_empty()).ok_or_else(|| bad(ID, "`action` is required"))?;
    if !ACTIONS.contains(&action) {
        return Err(bad(ID, format!("`action` must be one of {}", ACTIONS.join(", "))));
    }
    let instruction = str_param(p, "instruction").map(str::trim).filter(|i| !i.is_empty()).map(str::to_string);
    if action == "formula" && instruction.is_none() {
        return Err(bad(ID, "describe the formula in `instruction`"));
    }
    let source = str_param(p, "source").unwrap_or(default_source(action));
    let (text, sent, cells) = if s.active().is_some() || source == "none" {
        gather(s, p, source, action)?
    } else {
        return Err(EngineError::NoDocument);
    };
    let instruction = if action == "formula" { instruction.map(|i| format!("{i}\n\n{}", assist::FORMULA_HINT)) } else { instruction };
    let provider = str_param(p, "provider").map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    if let Some(pr) = &provider
        && !turaexcel_account::assist::PROVIDERS.iter().any(|(id, _)| id == pr)
    {
        return Err(bad(ID, "`provider` must be chatgpt, claude or openai"));
    }
    let doc = s.active().map(|d| d.uid);
    let sheet = if doc.is_some() { target_sheet(s, p)? } else { 0 };
    let spec = RunSpec {
        action: action.to_string(),
        instruction,
        text,
        sent,
        history: history(p)?,
        provider,
        language: str_param(p, "language").map(str::to_string),
        cells,
        doc,
        sheet,
    };
    assist::run(s, spec)
}

fn context(s: &mut Session, p: &Value) -> Result<Value> {
    let source = str_param(p, "source").unwrap_or("selection");
    let (text, sent, cells) = gather(s, p, source, "ask")?;
    Ok(match cells {
        Some(cells) => {
            let list: Vec<Value> = cells.iter().map(|(c, t)| json!({"cell": c.a1(), "text": t})).collect();
            json!({"cells": list, "sent": sent})
        }
        None => json!({"text": text, "sent": sent}),
    })
}

fn cancel(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(assist::cancel(s))
}

fn tick(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(assist::tick(s))
}

fn consent(s: &mut Session, p: &Value) -> Result<Value> {
    assist::consent(s, bool_param(p, "accept").unwrap_or(true), p.get("version").and_then(Value::as_i64))
}

fn accept_notice(s: &mut Session, p: &Value) -> Result<Value> {
    assist::consent(s, bool_param(p, "accepted").unwrap_or(true), p.get("version").and_then(Value::as_i64))
}

fn sign_in(s: &mut Session, p: &Value) -> Result<Value> {
    assist::sign_in(s, bool_param(p, "newAccount").unwrap_or(false))
}

fn sign_in_cancel(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(assist::sign_in_cancel(s))
}

fn sign_out(s: &mut Session, _: &Value) -> Result<Value> {
    assist::sign_out(s)
}

fn models(s: &mut Session, p: &Value) -> Result<Value> {
    assist::models(s, bool_param(p, "refresh").unwrap_or(false))
}

fn set_model(s: &mut Session, p: &Value) -> Result<Value> {
    assist::set_model(s, str_param(p, "model").unwrap_or_default())
}

fn set_provider(s: &mut Session, p: &Value) -> Result<Value> {
    assist::set_provider(s, str_param(p, "provider").unwrap_or_default())
}

fn dismiss_welcome(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(assist::dismiss_welcome(s))
}

fn insert_formula(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "assist.insertFormula";
    let formula = str_param(p, "formula").map(str::trim).filter(|f| !f.is_empty()).ok_or_else(|| bad(ID, "`formula` is required"))?;
    assist::check_formula(formula).map_err(|e| bad(ID, e))?;
    let si = target_sheet(s, p)?;
    let cell = cell_of(s, p, si)?;
    s.execute("cell.set", json!({"cell": cell.a1(), "input": formula, "sheet": si}))
}

fn apply_text(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "assist.applyText";
    let list = p.get("cells").and_then(Value::as_array).ok_or_else(|| bad(ID, "`cells` (a list of {cell, text}) is required"))?;
    let si = target_sheet(s, p)?;
    let mut edits = Vec::new();
    for item in list {
        let cell =
            item.get("cell").and_then(Value::as_str).and_then(CellRef::parse).ok_or_else(|| bad(ID, "each entry needs a `cell` such as A2"))?;
        let text = item.get("text").and_then(Value::as_str).ok_or_else(|| bad(ID, "each entry needs its `text`"))?;
        edits.push((cell, text.to_string()));
    }
    for (cell, text) in &edits {
        // Text stays text: a leading ' keeps "1/2" or "=x" from turning into a date or a formula.
        let input = if text.starts_with(['=', '+', '-', '\'']) || text.parse::<f64>().is_ok() { format!("'{text}") } else { text.clone() };
        s.execute("cell.set", json!({"cell": cell.a1(), "input": input, "sheet": si}))?;
    }
    Ok(json!({"cells": edits.len()}))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Arc;

    use serde_json::json;
    use turaexcel_account::docs::Transport;
    use turaexcel_account::fake_assist::FakeAssist;

    use crate::Session;

    fn session(fake: &FakeAssist) -> Session {
        let mut s = Session::new();
        s.new_workbook();
        let f = fake.clone();
        s.assist.set_transport(Some(Arc::new(move || Arc::new(f.clone()) as Arc<dyn Transport>)));
        s
    }

    fn set(s: &mut Session, cell: &str, input: &str) {
        s.execute("cell.set", json!({"cell": cell, "input": input})).unwrap();
    }

    fn text(s: &Session, cell: &str) -> String {
        let d = s.active().unwrap();
        crate::display::value_text(&d.wb, d.wb.active().unwrap(), turaexcel_core::CellRef::parse(cell).unwrap())
    }

    #[test]
    fn status_reports_the_servers_providers_and_keys() {
        let fake = FakeAssist::new();
        let mut s = session(&fake);
        let v = s.execute("assist.status", json!({})).unwrap();
        assert_eq!(v["available"], true);
        assert_eq!(v["server"]["enabled"], true);
        assert_eq!(v["server"]["providers"][0], json!({"id": "claude", "label": "Claude (API key on your account page)", "hasKey": true}));
        assert_eq!(v["server"]["providers"].as_array().unwrap().len(), 1, "no ChatGPT sign-in without a plan here");
        assert_eq!(v["server"]["defaultProvider"], "claude");
        assert_eq!(v["consent"]["given"], true);
        assert_eq!(v["chatgpt"]["supported"], false);
    }

    #[test]
    fn ask_sends_the_selected_range_with_sheet_name_and_headers() {
        let fake = FakeAssist::new();
        fake.reply_with("North sold the most.");
        let mut s = session(&fake);
        set(&mut s, "A1", "Region");
        set(&mut s, "B1", "Sales");
        set(&mut s, "A2", "North");
        set(&mut s, "B2", "10");
        s.execute("selection.set", json!({"range": "A1:B2"})).unwrap();
        let v = s.execute("assist.run", json!({"action": "ask", "instruction": "Who sold most?"})).unwrap();
        assert_eq!(v["text"], "North sold the most.");
        assert_eq!(v["sent"]["rows"], 2);
        assert_eq!(v["sent"]["cut"], false);
        let body = &fake.bodies()[0];
        assert_eq!(body["action"], "ask");
        assert_eq!(body["instruction"], "Who sold most?");
        assert_eq!(body["text"], "Sheet: Sheet1\nRange: A1:B2\nRow\tA\tB\n1\tRegion\tSales\n2\tNorth\t10\n");
        assert_eq!(s.execute("assist.status", json!({})).unwrap()["last"]["text"], "North sold the most.");
    }

    #[test]
    fn a_large_range_is_capped_with_a_note() {
        let fake = FakeAssist::new();
        let mut s = session(&fake);
        let rows: Vec<Vec<i32>> = (0..300).map(|i| vec![i, i * 2]).collect();
        s.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
        let v = s.execute("assist.run", json!({"action": "summarize", "range": "A1:B300"})).unwrap();
        assert_eq!(v["sent"]["rows"], 200);
        assert_eq!(v["sent"]["totalRows"], 300);
        assert_eq!(v["sent"]["cut"], true);
        assert_eq!(v["sent"]["note"], "Only the first 200 of 300 rows were sent.");
        let body = fake.bodies()[0]["text"].as_str().unwrap().to_string();
        assert!(body.contains("\n200\t199\t398\n") && !body.contains("\n201\t"));
        assert!(body.ends_with("(Only the first 200 of 300 rows were sent.)\n"));
        let v = s.execute("assist.context", json!({"range": "A1:B300", "maxRows": 10})).unwrap();
        assert_eq!(v["sent"]["rows"], 10);
        // A whole-column selection is cut to the used cells.
        let v = s.execute("assist.context", json!({"range": "A:B"})).unwrap();
        assert_eq!(v["sent"]["totalRows"], 300);
        assert_eq!(fake.bodies().len(), 1, "assist.context sends nothing");
    }

    #[test]
    fn a_written_formula_is_validated_and_inserted_as_one_undo_step() {
        let fake = FakeAssist::new();
        fake.reply_with("=SUM(A1:A3)\nAdds the three numbers.");
        let mut s = session(&fake);
        for (c, v) in [("A1", "1"), ("A2", "2"), ("A3", "3")] {
            set(&mut s, c, v);
        }
        s.execute("selection.set", json!({"range": "A4"})).unwrap();
        let v = s.execute("assist.run", json!({"action": "formula", "instruction": "total of column A"})).unwrap();
        assert_eq!(v["formula"], json!({"formula": "=SUM(A1:A3)", "valid": true, "error": null}));
        assert_eq!(v["explanation"], "Adds the three numbers.");
        let body = &fake.bodies()[0];
        assert!(body["instruction"].as_str().unwrap().starts_with("total of column A"));
        assert!(body["text"].as_str().unwrap().starts_with("The formula goes in cell A4 of sheet Sheet1.\nSheet: Sheet1"));
        let undo_before = s.active().unwrap().undo.len();
        s.execute("assist.insertFormula", json!({"formula": "=SUM(A1:A3)"})).unwrap();
        assert_eq!(text(&s, "A4"), "6");
        assert_eq!(s.active().unwrap().undo.len(), undo_before + 1);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(text(&s, "A4"), "");
        // A formula that doesn't parse is refused and nothing changes.
        let e = s.execute("assist.insertFormula", json!({"formula": "=SUM(A1:A3"})).unwrap_err().to_string();
        assert!(e.contains("doesn't parse"), "{e}");
        assert_eq!(text(&s, "A4"), "");
    }

    #[test]
    fn an_invalid_reply_formula_is_reported_not_inserted() {
        let fake = FakeAssist::new();
        fake.reply_with("=SUM(A1:\nOops.");
        let mut s = session(&fake);
        let v = s.execute("assist.run", json!({"action": "formula", "instruction": "x"})).unwrap();
        assert_eq!(v["formula"]["valid"], false);
        assert!(v["formula"]["error"].as_str().unwrap().contains("doesn't parse"));
    }

    #[test]
    fn explain_sends_the_active_cells_formula() {
        let fake = FakeAssist::new();
        let mut s = session(&fake);
        set(&mut s, "A1", "4");
        set(&mut s, "B1", "=A1*2");
        s.execute("selection.set", json!({"range": "B1"})).unwrap();
        s.execute("assist.run", json!({"action": "explain"})).unwrap();
        assert_eq!(fake.bodies()[0]["text"], "Sheet: Sheet1\nCell: B1\nFormula: =A1*2\nValue: 8\n");
        s.execute("selection.set", json!({"range": "A1"})).unwrap();
        let e = s.execute("assist.run", json!({"action": "explain"})).unwrap_err().to_string();
        assert!(e.contains("A1 has no formula"), "{e}");
    }

    #[test]
    fn clean_up_text_previews_each_text_cell_and_applies_in_one_undo_step() {
        let fake = FakeAssist::new();
        let mut s = session(&fake);
        set(&mut s, "A1", "teh patient");
        set(&mut s, "A2", "5");
        set(&mut s, "A3", "=A2+1");
        set(&mut s, "A4", "side efects");
        s.execute("selection.set", json!({"range": "A1:A4"})).unwrap();
        let v = s.execute("assist.run", json!({"action": "improve"})).unwrap();
        let cells = v["cells"].as_array().unwrap();
        assert_eq!(cells.len(), 2, "numbers and formulas are left alone");
        assert_eq!(cells[0], json!({"cell": "A1", "before": "teh patient", "after": "teh patient (improved)", "changed": true, "error": null}));
        // One request for all the cells (the server allows 20 a minute), as a JSON array.
        assert_eq!(fake.bodies().len(), 1);
        assert_eq!(fake.bodies()[0]["action"], "ask");
        assert_eq!(fake.bodies()[0]["text"], r#"["teh patient","side efects"]"#);
        assert!(fake.bodies()[0]["instruction"].as_str().unwrap().starts_with("Improve each text"));
        assert_eq!(text(&s, "A1"), "teh patient", "nothing changes before applying");
        let undo_before = s.active().unwrap().undo.len();
        let apply: Vec<_> = cells.iter().map(|c| json!({"cell": c["cell"], "text": c["after"]})).collect();
        s.execute("assist.applyText", json!({"cells": apply})).unwrap();
        assert_eq!(text(&s, "A4"), "side efects (improved)");
        assert_eq!(s.active().unwrap().undo.len(), undo_before + 1, "one undo step");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!((text(&s, "A1"), text(&s, "A4")), ("teh patient".into(), "side efects".into()));
        // Text that looks like a number or a formula stays text.
        s.execute("assist.applyText", json!({"cells": [{"cell": "B1", "text": "=1+1"}, {"cell": "B2", "text": "12"}]})).unwrap();
        assert_eq!((text(&s, "B1"), text(&s, "B2")), ("=1+1".into(), "12".into()));
    }

    #[test]
    fn errors_carry_their_kind() {
        let fake = FakeAssist::new();
        let mut s = session(&fake);
        set(&mut s, "A1", "x");
        fake.set_keys(false, false);
        let e = s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi"})).unwrap_err().to_string();
        assert!(e.contains("[noKey]"), "{e}");
        assert_eq!(s.execute("assist.status", json!({})).unwrap()["last"]["errorKind"], "noKey");
        fake.set_keys(true, false);
        fake.set_enabled(false);
        let e = s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi"})).unwrap_err().to_string();
        assert!(e.contains("[assistDisabled]"), "{e}");
        fake.set_enabled(true);
        fake.set_down(true);
        let e = s.execute("assist.run", json!({"action": "summarize"})).unwrap_err().to_string();
        assert!(e.contains("[offline]"), "{e}");
        assert!(s.assist.running().is_none());
        let e = s.execute("assist.run", json!({"action": "dance"})).unwrap_err().to_string();
        assert!(e.contains("must be one of"), "{e}");
    }

    #[test]
    fn in_the_background_a_request_can_be_cancelled_and_its_answer_is_dropped() {
        let fake = FakeAssist::new();
        let mut s = session(&fake);
        s.assist.set_background(Some(Arc::new(|| {})));
        fake.hold(true);
        let v = s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi"})).unwrap();
        assert_eq!(v["started"], true);
        assert!(s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "again"})).is_err(), "one at a time");
        assert_eq!(s.execute("assist.cancel", json!({})).unwrap()["cancelled"], true);
        fake.hold(false);
        for _ in 0..200 {
            if s.assist.wants_tick() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(s.execute("assist.tick", json!({})).unwrap()["events"], json!([]), "the cancelled answer is dropped");
        // The next request runs and its outcome arrives through the tick.
        let id = s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi"})).unwrap()["id"].clone();
        let mut events = json!([]);
        for _ in 0..200 {
            events = s.execute("assist.tick", json!({})).unwrap()["events"].clone();
            if events.as_array().is_some_and(|e| !e.is_empty()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(events[0]["kind"], "done");
        assert_eq!(events[0]["id"], id);
        assert_eq!(events[0]["text"], "Fake answer (ask).");
    }

    use turaexcel_account::chatgpt::Plan;
    use turaexcel_account::chatgpt::signin::Error as PlanErr;
    use turaexcel_account::chatgpt::signin::fake::FakePlan;

    /// A session with the fake server and a fake ChatGPT sign-in (no browser, no network).
    fn plan_session(fake: &FakeAssist, plan: &FakePlan) -> Session {
        let mut s = session(fake);
        s.assist.plan.set_plan(Some(Arc::new(plan.clone())));
        s
    }

    #[test]
    fn with_a_chatgpt_sign_in_the_server_prepares_and_openai_answers_from_here() {
        let fake = FakeAssist::new();
        let plan = FakePlan::new().reply("Sales rose in March.");
        let mut s = plan_session(&fake, &plan);
        let v = s.execute("assist.status", json!({})).unwrap();
        assert_eq!(v["provider"], "chatgpt", "one's own plan is the default where it can be used");
        assert_eq!(v["server"]["providers"][0]["label"], "ChatGPT (your ChatGPT plan)");
        assert_eq!(v["chatgpt"]["signedIn"], false);
        // Not signed in: the request fails without reaching OpenAI.
        let e = s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi"})).unwrap_err().to_string();
        assert!(e.contains("[chatgptSignIn]"), "{e}");
        assert!(plan.requests().is_empty());
        let v = s.execute("assist.signIn", json!({})).unwrap();
        assert_eq!(v["signedIn"], true);
        assert_eq!(v["email"], "writer@example.com");
        assert_eq!(v["welcomePending"], true);
        assert_eq!(v["models"][0]["slug"], "fake-flagship");
        assert_eq!(v["model"], "fake-flagship", "the first listed model by default");
        set(&mut s, "A1", "Month");
        set(&mut s, "A2", "March");
        s.execute("selection.set", json!({"range": "A1:A2"})).unwrap();
        let history = json!([{"role": "user", "content": "q1"}, {"role": "assistant", "content": "a1"}]);
        let v = s.execute("assist.run", json!({"action": "ask", "instruction": "Trend?", "history": history})).unwrap();
        assert_eq!(v["text"], "Sales rose in March.");
        assert_eq!(v["provider"], "chatgpt");
        assert_eq!(v["model"], "fake-flagship");
        // The server checked and built the prompt; it was not asked to answer.
        let prepared = fake.bodies_to("/v1/assist/prepare");
        assert_eq!(prepared.len(), 1);
        assert!(prepared[0].get("provider").is_none());
        assert!(fake.bodies().is_empty());
        let sent = &plan.requests()[0];
        assert_eq!(sent.model, "fake-flagship");
        assert!(sent.instructions.contains("action ask"));
        assert!(sent.input.starts_with("Trend?\n<document_text>\nSheet: Sheet1"));
        assert_eq!(sent.history.len(), 2);
        assert_eq!((sent.history[1].role.as_str(), sent.history[1].content.as_str()), ("assistant", "a1"));
        // The picked model is used next.
        s.execute("assist.setModel", json!({"model": "fake-mini"})).unwrap();
        s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "again"})).unwrap();
        assert_eq!(plan.requests()[1].model, "fake-mini");
        assert!(s.execute("assist.setModel", json!({"model": "nope"})).is_err());
        s.execute("assist.dismissWelcome", json!({})).unwrap();
        assert!(s.prefs.assist_welcome_seen);
        // Signing out clears the account; the API-key provider can still be picked.
        let v = s.execute("assist.signOut", json!({})).unwrap();
        assert_eq!(v["signedIn"], false);
        assert_eq!(v["revokeUnconfirmed"], false);
        assert_eq!(plan.counts(), (1, 1));
        s.execute("assist.setProvider", json!({"provider": "claude"})).unwrap();
        s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "via key"})).unwrap();
        assert_eq!(fake.bodies()[0]["provider"], "claude");
        assert!(s.execute("assist.setProvider", json!({"provider": "gemini"})).is_err());
    }

    #[test]
    fn nothing_reaches_openai_or_the_server_before_consent() {
        let fake = FakeAssist::new();
        fake.set_consent(false);
        let plan = FakePlan::new().signed_in();
        let mut s = plan_session(&fake, &plan);
        let v = s.execute("assist.status", json!({})).unwrap();
        assert_eq!(v["consent"]["given"], false);
        assert_eq!(v["server"]["noticeParagraphs"].as_array().unwrap().len(), 2);
        let e = s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi"})).unwrap_err().to_string();
        assert!(e.contains("[consentRequired]"), "{e}");
        assert!(plan.requests().is_empty());
        assert!(fake.bodies_to("/v1/assist/prepare").is_empty(), "the text didn't leave the app");
        let v = s.execute("assist.consent", json!({})).unwrap();
        assert_eq!(v["consent"], true);
        assert!(fake.consented());
        s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi"})).unwrap();
        assert_eq!(plan.requests().len(), 1);
        // Withdrawing stops it again; the older command name still agrees.
        s.execute("assist.consent", json!({"accept": false})).unwrap();
        assert!(!fake.consented());
        assert!(s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi"})).is_err());
        assert_eq!(plan.requests().len(), 1);
        s.execute("assist.acceptNotice", json!({})).unwrap();
        assert!(fake.consented());
    }

    #[test]
    fn a_changed_notice_must_be_read_again() {
        let fake = FakeAssist::new();
        fake.set_consent(false);
        let mut s = session(&fake);
        s.execute("assist.status", json!({})).unwrap();
        let e = s.execute("assist.consent", json!({"version": 0})).unwrap_err().to_string();
        assert!(e.contains("[noticeChanged]"), "{e}");
        assert!(!fake.consented());
        // The status is asked for again, with the current notice.
        let v = s.execute("assist.status", json!({})).unwrap();
        assert_eq!(v["server"]["noticeVersion"], 1);
    }

    #[test]
    fn a_server_that_learned_of_a_missing_consent_is_asked_again() {
        let fake = FakeAssist::new();
        let mut s = session(&fake);
        s.execute("assist.status", json!({})).unwrap();
        // Withdrawn on the website meanwhile: the server refuses with 428.
        fake.set_consent(false);
        let e = s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi"})).unwrap_err().to_string();
        assert!(e.contains("[consentRequired]"), "{e}");
        assert_eq!(s.execute("assist.status", json!({})).unwrap()["consent"]["given"], false);
    }

    #[test]
    fn the_administrator_can_turn_off_the_assistant_or_chatgpt_sign_in() {
        let fake = FakeAssist::new();
        let plan = FakePlan::new().signed_in();
        let mut s = plan_session(&fake, &plan);
        fake.set_modes(&["api_key"]);
        let v = s.execute("assist.status", json!({"refresh": true})).unwrap();
        assert_eq!(v["chatgpt"]["allowed"], false);
        assert_eq!(v["provider"], "claude");
        assert!(s.execute("assist.signIn", json!({})).unwrap_err().to_string().contains("[modeNotAllowed]"));
        let e =
            s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi", "provider": "chatgpt"})).unwrap_err().to_string();
        assert!(e.contains("[modeNotAllowed]"), "{e}");
        assert!(plan.requests().is_empty());
        fake.set_modes(&["chatgpt_signin", "api_key"]);
        fake.set_enabled(false);
        let e =
            s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi", "provider": "chatgpt"})).unwrap_err().to_string();
        assert!(e.contains("[assistDisabled]") && e.contains("turned off by your administrator"), "{e}");
        assert!(plan.requests().is_empty());
        let v = s.execute("assist.status", json!({})).unwrap();
        assert_eq!(v["server"]["disabledReason"], "organisation");
    }

    #[test]
    fn chatgpt_plan_errors_keep_their_kind() {
        let fake = FakeAssist::new();
        let plan = FakePlan::new().signed_in();
        let mut s = plan_session(&fake, &plan);
        for (err, kind) in [
            (PlanErr::UsageLimit, "usageLimit"),
            (PlanErr::NotEligible, "notEligible"),
            (PlanErr::RouteNotSupported, "routeNotSupported"),
            (PlanErr::SignInAgain, "chatgptSignIn"),
        ] {
            plan.set_fail(Some(err));
            let e = s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi"})).unwrap_err().to_string();
            assert!(e.contains(&format!("[{kind}]")), "{e}");
            assert_eq!(s.execute("assist.status", json!({})).unwrap()["last"]["errorKind"], kind);
        }
        plan.set_fail(Some(PlanErr::UsageLimit));
        s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi"})).unwrap_err();
        let last = s.execute("assist.status", json!({})).unwrap()["last"].clone();
        assert!(last["message"].as_str().unwrap().starts_with("Usage limit reached"));
        assert_eq!(s.execute("assist.status", json!({})).unwrap()["chatgpt"]["manageUsageUrl"], "https://chatgpt.com/settings/usage");
    }

    #[test]
    fn a_sign_in_without_plan_usage_says_so_and_a_failed_one_reports_why() {
        let fake = FakeAssist::new();
        let plan = FakePlan::new().with_plan_usage(false);
        let mut s = plan_session(&fake, &plan);
        let v = s.execute("assist.signIn", json!({})).unwrap();
        assert_eq!(v["planUsage"], false);
        assert_eq!(v["welcomePending"], false);
        assert!(v["error"]["message"].as_str().unwrap().contains("wasn't allowed"));
        let plan = FakePlan::new();
        plan.set_sign_in_error(Some(PlanErr::Denied));
        let mut s = plan_session(&fake, &plan);
        let e = s.execute("assist.signIn", json!({})).unwrap_err().to_string();
        assert!(e.contains("declined"), "{e}");
        assert_eq!(s.execute("assist.status", json!({})).unwrap()["chatgpt"]["signedIn"], false);
    }

    #[test]
    fn in_the_background_cancel_stops_a_chatgpt_request_and_a_sign_in() {
        let fake = FakeAssist::new();
        let plan = FakePlan::new().signed_in();
        let mut s = plan_session(&fake, &plan);
        s.assist.set_background(Some(Arc::new(|| {})));
        fake.hold(true);
        let v = s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "hi"})).unwrap();
        assert_eq!(v["started"], true);
        assert_eq!(s.execute("assist.cancel", json!({})).unwrap()["cancelled"], true);
        fake.hold(false);
        for _ in 0..200 {
            if s.assist.wants_tick() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(s.execute("assist.tick", json!({})).unwrap()["events"], json!([]), "the cancelled answer is dropped");
        // The cancel switch reached the plan: it refused to answer.
        assert!(plan.requests().len() <= 1);
        // A sign-in waits in the background and can be cancelled.
        plan.sign_out().unwrap();
        let v = s.execute("assist.signIn", json!({})).unwrap();
        assert_eq!(v["started"], true);
        let mut signed = false;
        for _ in 0..200 {
            let events = s.execute("assist.tick", json!({})).unwrap()["events"].clone();
            if events.as_array().is_some_and(|e| e.iter().any(|x| x["kind"] == "signIn")) {
                signed = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(signed);
        assert_eq!(s.execute("assist.signInCancel", json!({})).unwrap()["cancelled"], false, "nothing waits any more");
    }

    #[test]
    fn without_the_desktop_app_turning_it_on_nothing_signs_in_with_chatgpt() {
        // No test transport and no plan: the real sign-in would open a browser. It stays off.
        let mut s = Session::new();
        let e = s.execute("assist.signIn", json!({})).unwrap_err().to_string();
        assert!(e.contains("[desktopOnly]"), "{e}");
        assert!(s.execute("assist.signOut", json!({})).is_err());
        assert!(s.execute("assist.models", json!({})).is_err());
        assert!(!s.assist.chatgpt_here());
    }

    #[test]
    fn follow_ups_send_the_conversation() {
        let fake = FakeAssist::new();
        let mut s = session(&fake);
        let history = json!([{"role": "user", "content": "q1"}, {"role": "assistant", "content": "a1"}]);
        s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "q2", "history": history, "provider": "claude"})).unwrap();
        assert_eq!(fake.bodies()[0]["history"], history);
        assert_eq!(fake.bodies()[0]["provider"], "claude");
        assert!(s.execute("assist.run", json!({"action": "ask", "source": "none", "instruction": "q", "provider": "other"})).is_err());
    }
}
