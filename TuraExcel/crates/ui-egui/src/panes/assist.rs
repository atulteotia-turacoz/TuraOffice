//! The AI Assistant pane (Formulas › AI Assistant; `docs/ai-assistant.md`): ask about the selected
//! data, write a formula from a description, explain the active cell's formula, summarize the data
//! or find trends in it, and clean up the selected text cells. Every request is `assist.run` (it
//! runs off the UI thread; `assist.tick` in `turaoffice::tick` applies the answer) and every change
//! to the workbook is `assist.insertFormula` or `assist.applyText`, one undo step each.
//!
//! Nothing works before the person agreed to the TuraOffice server's notice: the pane shows it with
//! **I agree** and **Not now** (`assist.consent`), and offers **Withdraw consent** afterwards.
//!
//! The provider picker offers **ChatGPT (your ChatGPT plan)** in the desktop app when the
//! administrator allows it, and **Claude (API key on your account page)** (and OpenAI) when API keys
//! are allowed. With ChatGPT the pane follows OpenAI's guidelines for using a ChatGPT plan in
//! another app: **Continue with ChatGPT** (`assist.signIn`), the connected account with
//! **Disconnect** (`assist.signOut`), **Using ChatGPT plan** with **Manage usage** beside the request
//! box, a one-time **You're using your ChatGPT plan** message, and **Manage usage** as the main
//! action when the usage limit is reached. The browser version can't sign in with ChatGPT (OpenAI
//! requires partner approval for web apps): the button is there, turned off, saying why.
//!
//! In the desktop app the pane ends with **Use with Claude Desktop** (`crate::claude_desktop`).

use egui::{RichText, Ui};
use serde_json::{Value as Json, json};

use crate::SheetApp;
use crate::i18n::Language;

/// What the pane does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Ask,
    Formula,
    Explain,
    Summarize,
    Trends,
    Clean,
}

impl Mode {
    const ALL: [Mode; 6] = [Mode::Ask, Mode::Formula, Mode::Explain, Mode::Summarize, Mode::Trends, Mode::Clean];

    fn label(self) -> &'static str {
        match self {
            Mode::Ask => "Ask about data",
            Mode::Formula => "Write a formula",
            Mode::Explain => "Explain formula",
            Mode::Summarize => "Summarize data",
            Mode::Trends => "Find trends",
            Mode::Clean => "Clean up text",
        }
    }
}

/// The pane's state between frames.
#[derive(Clone, Default)]
struct State {
    mode: Mode,
    input: String,
    /// "Not now" was chosen on the notice.
    declined: bool,
    /// Clean up text: paraphrase instead of improve.
    paraphrase: bool,
    /// The conversation of Ask about data: (user, assistant) turns.
    chat: Vec<(String, String)>,
    /// The request on its way: its id, its params and the question asked.
    waiting: Option<(u64, Json, String)>,
    /// The params of the last request, for Retry.
    last_params: Option<Json>,
    /// The last answer (`assist.run`'s outcome) and the mode it answered.
    result: Option<(Mode, Json)>,
    /// Clean up text: which suggestions are kept.
    keep: Vec<bool>,
    /// Run this request when the pane next draws (the context menu's Explain formula).
    queued: Option<(Json, String)>,
}

fn key() -> egui::Id {
    egui::Id::unique("turaexcel.assist_pane")
}

/// Opens the pane in `mode`; with `run_now`, sends that mode's request at once (Explain formula
/// from the cell menu).
pub fn open(app: &mut SheetApp, ctx: &egui::Context, mode: Mode, run_now: bool) {
    let mut st: State = ctx.data(|m| m.get_temp(key())).unwrap_or_default();
    st.mode = mode;
    if run_now
        && (mode != Mode::Explain || active_formula(app).is_some())
        && let Some(req) = request_of(&st)
    {
        st.queued = Some(req);
    }
    ctx.data_mut(|m| m.insert_temp(key(), st));
    app.grid.pane = Some("assist".into());
}

/// The `assist.run` params of the pane's current mode, and the question as the chat shows it.
fn request_of(st: &State) -> Option<(Json, String)> {
    let input = st.input.trim().to_string();
    let p = match st.mode {
        Mode::Ask => {
            if input.is_empty() {
                return None;
            }
            let history: Vec<Json> =
                st.chat.iter().flat_map(|(q, a)| [json!({"role": "user", "content": q}), json!({"role": "assistant", "content": a})]).collect();
            json!({"action": "ask", "instruction": input, "history": history})
        }
        Mode::Formula => {
            if input.is_empty() {
                return None;
            }
            json!({"action": "formula", "instruction": input})
        }
        Mode::Explain => json!({"action": "explain"}),
        Mode::Summarize => json!({"action": "summarize", "instruction": "Summarize this data."}),
        Mode::Trends => json!({"action": "ask", "instruction": "Find the trends, patterns and outliers in this data."}),
        Mode::Clean => json!({"action": if st.paraphrase { "paraphrase" } else { "improve" }}),
    };
    Some((p, input))
}

/// Draws the pane, with "Use with Claude Desktop" at its end in the desktop app.
pub(super) fn assist(app: &mut SheetApp, ui: &mut Ui) {
    assist_body(app, ui);
    #[cfg(not(target_arch = "wasm32"))]
    crate::claude_desktop::section(app, ui, crate::i18n::current(ui.ctx()));
}

/// The assistant itself.
fn assist_body(app: &mut SheetApp, ui: &mut Ui) {
    let lang = crate::i18n::current(ui.ctx());
    let t = crate::theme::Tokens::get(ui.ctx());
    let mut st: State = ui.ctx().data(|m| m.get_temp(key())).unwrap_or_default();
    let status = app.session.run("assist.status", json!({})).unwrap_or(Json::Null);
    if status["available"] != json!(true) {
        ui.label(RichText::new(lang.tr("Sign in to TuraOffice to use the AI assistant.")).italics());
        return;
    }
    let account_page = status["accountPage"].as_str().unwrap_or("/account").to_string();
    if status["checking"] == json!(true) && status["server"].is_null() {
        ui.label(RichText::new(lang.tr("Checking the AI assistant…")).color(t.text_dim));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        return;
    }
    if let Some(msg) = status["error"]["message"].as_str() {
        ui.colored_label(t.danger, lang.tr(msg));
        if status["error"]["kind"] == json!("noKey") {
            ui.hyperlink_to(lang.tr("Open your account page"), &account_page);
        }
        if ui.button(lang.tr("Try again")).clicked() {
            let _ = app.run("assist.status", json!({"refresh": true}));
        }
        return;
    }
    let server = status["server"].clone();
    if server["enabled"] == json!(false) {
        ui.label(RichText::new(lang.tr(turaexcel_account::assist::DISABLED)).italics());
        return;
    }
    if status["consent"]["given"] != json!(true) {
        consent(app, ui, lang, &status, &mut st);
        ui.ctx().data_mut(|m| m.insert_temp(key(), st));
        return;
    }
    welcome(app, ui, lang, &status);
    let provider = status["provider"].as_str().unwrap_or_default().to_string();
    providers(app, ui, lang, &server, &provider, &account_page);
    let chatgpt = provider == turaexcel_account::assist::CHATGPT;
    // The browser version can't sign in with ChatGPT: say so where the button would be.
    if !chatgpt && server["chatgptAllowed"] == json!(true) && status["chatgpt"]["supported"] != json!(true) {
        chatgpt_section(app, ui, lang, &status["chatgpt"]);
    }
    let ready = !chatgpt || chatgpt_section(app, ui, lang, &status["chatgpt"]);
    ui.separator();
    if ready {
        ui.horizontal_wrapped(|ui| {
            for m in Mode::ALL {
                if ui.selectable_label(st.mode == m, lang.tr(m.label())).clicked() {
                    st.mode = m;
                }
            }
        });
        ui.separator();
    }
    // A finished request: its answer becomes the pane's result.
    if let Some((id, params, question)) = st.waiting.clone()
        && app.session.assist.running().is_none_or(|r| r.id != id)
    {
        st.waiting = None;
        if let Some(last) = app.session.assist.last().filter(|o| o.id == id).map(|o| o.json()) {
            if last["ok"] == json!(true) && params["action"] == json!("ask") && !question.is_empty() && st.mode == Mode::Ask {
                st.chat.push((question, last["text"].as_str().unwrap_or_default().to_string()));
                st.input.clear();
            }
            st.keep = last["cells"].as_array().map(|c| c.iter().map(|x| x["changed"] == json!(true)).collect()).unwrap_or_default();
            st.result = Some((st.mode, last));
        }
    }
    if let Some(req) = st.queued.take()
        && ready
    {
        send(app, &mut st, req);
    }
    if ready {
        mode_body(app, ui, lang, &mut st, chatgpt, &status["chatgpt"]);
    }
    progress(app, ui, lang, &mut st);
    result(app, ui, lang, &mut st, &account_page, &status["chatgpt"]);
    ui.separator();
    if ui.small_button(lang.tr("Withdraw consent")).on_hover_text(lang.tr("The AI assistant stops working for you until you agree again.")).clicked()
    {
        let _ = app.run("assist.consent", json!({"accept": false}));
    }
    ui.ctx().data_mut(|m| m.insert_temp(key(), st));
}

/// The server's notice, which the person must agree to before anything is sent.
fn consent(app: &mut SheetApp, ui: &mut Ui, lang: Language, status: &Json, st: &mut State) {
    let t = crate::theme::Tokens::get(ui.ctx());
    if st.declined {
        ui.label(RichText::new(lang.tr("The AI assistant stays off until you agree to its notice. Nothing was sent.")).italics());
        if ui.button(lang.tr("Read the notice again")).clicked() {
            st.declined = false;
        }
        return;
    }
    let server = &status["server"];
    egui::Frame::NONE.fill(t.warning_fill).inner_margin(8).corner_radius(4).show(ui, |ui| {
        ui.label(RichText::new(lang.tr("Before you use the AI assistant")).strong().color(t.warning_ink));
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for para in server["noticeParagraphs"].as_array().into_iter().flatten() {
                ui.label(RichText::new(para.as_str().unwrap_or_default()).color(t.warning_ink));
                ui.add_space(4.0);
            }
        });
        let version = server["noticeVersion"].as_i64().unwrap_or_default().to_string();
        ui.label(RichText::new(lang.tr_fill("Notice version {n}", &[("n", &version)])).small().color(t.warning_ink));
        if status["consent"]["version"].is_i64() {
            ui.label(RichText::new(lang.tr("The notice has changed since you agreed. Read it and agree again.")).color(t.warning_ink));
        }
        if let Some(m) = status["consentError"]["message"].as_str() {
            ui.colored_label(t.danger, lang.tr(m));
        }
        let busy = status["consentBusy"] == json!(true);
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, egui::Button::new(lang.tr("I agree"))).clicked() {
                let _ = app.run("assist.consent", json!({"accept": true, "version": server["noticeVersion"]}));
            }
            if ui.button(lang.tr("Not now")).clicked() {
                st.declined = true;
            }
            if busy {
                ui.spinner();
            }
        });
    });
}

/// "You're using your ChatGPT plan", once after the first ChatGPT sign-in.
fn welcome(app: &mut SheetApp, ui: &mut Ui, lang: Language, status: &Json) {
    if status["chatgpt"]["welcomePending"] != json!(true) {
        return;
    }
    let url = status["chatgpt"]["manageUsageUrl"].as_str().unwrap_or_default().to_string();
    let r = egui::Modal::new(egui::Id::unique("turaexcel.assist.chatgpt_welcome")).show(ui.ctx(), |ui| {
        ui.heading(lang.tr("You're using your ChatGPT plan"));
        ui.label(lang.tr("AI requests you make in TuraExcel now use your ChatGPT plan. You can manage usage in ChatGPT settings."));
        ui.hyperlink_to(lang.tr("Manage usage"), &url);
        let got = ui.button(lang.tr("Got it"));
        got.request_focus();
        got.clicked()
    });
    if r.inner || r.should_close() {
        let _ = app.run("assist.dismissWelcome", json!({}));
    }
}

fn providers(app: &mut SheetApp, ui: &mut Ui, lang: Language, server: &Json, provider: &str, account_page: &str) {
    let list: Vec<(String, String, bool)> = server["providers"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|p| {
                    (
                        p["id"].as_str().unwrap_or_default().to_string(),
                        p["label"].as_str().unwrap_or_default().to_string(),
                        p["hasKey"] == json!(true),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    if list.is_empty() {
        ui.label(RichText::new(lang.tr("Your administrator allows no way of using the AI assistant here.")).italics());
        return;
    }
    let shown = |id: &str| {
        list.iter()
            .find(|(i, ..)| i == id)
            .map(
                |(_, label, has)| {
                    if *has { lang.tr(label).to_string() } else { lang.tr_fill("{provider} (no key)", &[("provider", lang.tr(label))]) }
                },
            )
            .unwrap_or_default()
    };
    let mut picked = provider.to_string();
    ui.horizontal(|ui| {
        let l = ui.label(lang.tr("Provider"));
        egui::ComboBox::from_id_salt("assist_provider")
            .selected_text(shown(provider))
            .show_ui(ui, |ui| {
                for (id, ..) in &list {
                    ui.selectable_value(&mut picked, id.clone(), shown(id));
                }
            })
            .response
            .labelled_by(l.id);
    });
    if picked != provider {
        let _ = app.run("assist.setProvider", json!({"provider": picked}));
    }
    if list.iter().any(|(id, _, has)| id == provider && !has) {
        ui.label(lang.tr("No key is saved for this provider. Add yours on the TuraOffice website."));
        ui.hyperlink_to(lang.tr("Open your account page"), account_page);
    }
}

/// The ChatGPT sign-in: Continue with ChatGPT, the connected account and its model. Whether
/// requests can be made.
fn chatgpt_section(app: &mut SheetApp, ui: &mut Ui, lang: Language, c: &Json) -> bool {
    let t = crate::theme::Tokens::get(ui.ctx());
    if c["supported"] != json!(true) {
        let why = lang.tr("Signing in with ChatGPT works only in the TuraExcel desktop app: OpenAI requires partner approval for web apps.");
        ui.add_enabled(false, egui::Button::new(lang.tr("Continue with ChatGPT"))).on_disabled_hover_text(why);
        ui.label(RichText::new(why).italics());
        return false;
    }
    if c["signedIn"] != json!(true) {
        egui::Frame::NONE.fill(t.notice_info_bg).inner_margin(8).corner_radius(4).show(ui, |ui| {
            ui.label(RichText::new(lang.tr("Use your ChatGPT plan")).strong());
            ui.label(lang.tr(
                "Complete AI requests in TuraExcel with the usage included in your ChatGPT plan (Go, Plus, Pro or Business). This is separate from your TuraOffice account, and your ChatGPT sign-in stays on this computer.",
            ));
            let waiting = c["signingIn"] == json!(true);
            if ui.add_enabled(!waiting, egui::Button::new(lang.tr("Continue with ChatGPT"))).clicked() {
                let _ = app.run("assist.signIn", json!({}));
            }
            if waiting {
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label(lang.tr("Waiting for the browser…"));
                    if ui.button(lang.tr("Cancel")).clicked() {
                        let _ = app.run("assist.signInCancel", json!({}));
                    }
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            }
        });
        if c["revokeUnconfirmed"] == json!(true) {
            ui.label(
                lang.tr(
                    "Signed out on this computer, but OpenAI didn't confirm the session ended. You can disconnect TuraExcel in ChatGPT's settings.",
                ),
            );
        }
        if let Some(m) = c["error"]["message"].as_str() {
            ui.colored_label(t.danger, lang.tr(m));
        }
        return false;
    }
    let email = c["email"].as_str().unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        ui.label(lang.tr_fill("Connected to ChatGPT as {email}", &[("email", email)]));
        let out = c["signingOut"] == json!(true);
        if ui.add_enabled(!out, egui::Button::new(lang.tr("Disconnect"))).clicked() {
            let _ = app.run("assist.signOut", json!({}));
        }
    });
    if c["planUsage"] != json!(true) {
        ui.colored_label(t.danger, lang.tr(c["error"]["message"].as_str().unwrap_or("Using your ChatGPT plan in this app wasn't allowed.")));
        if ui.button(lang.tr("Continue with ChatGPT")).clicked() {
            let _ = app.run("assist.signIn", json!({}));
        }
        return false;
    }
    models(app, ui, lang, c);
    true
}

fn models(app: &mut SheetApp, ui: &mut Ui, lang: Language, c: &Json) {
    let list: Vec<(String, String)> = c["models"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| (m["slug"].as_str().unwrap_or_default().to_string(), m["name"].as_str().unwrap_or_default().to_string()))
        .collect();
    if list.is_empty() {
        // Asked once; after a failure the error shows and nothing is asked again by itself.
        if c["modelsLoading"] != json!(true) && c["error"].is_null() {
            let _ = app.run("assist.models", json!({}));
        }
        return;
    }
    let current = c["model"].as_str().unwrap_or_default().to_string();
    let name = |slug: &str| list.iter().find(|(s, _)| s == slug).map(|(_, n)| n.clone()).unwrap_or_else(|| slug.to_string());
    let mut picked = current.clone();
    ui.horizontal(|ui| {
        let l = ui.label(lang.tr("Model"));
        egui::ComboBox::from_id_salt("assist_model")
            .selected_text(name(&current))
            .show_ui(ui, |ui| {
                for (slug, n) in &list {
                    ui.selectable_value(&mut picked, slug.clone(), n);
                }
            })
            .response
            .labelled_by(l.id);
    });
    if picked != current {
        let _ = app.run("assist.setModel", json!({"model": picked}));
    }
}

/// "Using ChatGPT plan" with Manage usage, beside the request box.
fn using_plan(ui: &mut Ui, lang: Language, c: &Json) {
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(lang.tr("Using ChatGPT plan")).small().color(t.text_dim));
        ui.hyperlink_to(RichText::new(lang.tr("Manage usage")).small(), c["manageUsageUrl"].as_str().unwrap_or_default());
    });
}

/// The input of the current mode and its button.
fn mode_body(app: &mut SheetApp, ui: &mut Ui, lang: Language, st: &mut State, chatgpt: bool, c: &Json) {
    let busy = st.waiting.is_some();
    let selection = app.session.active().map(|d| d.selection.current().a1()).unwrap_or_default();
    match st.mode {
        Mode::Ask => {
            for (q, a) in &st.chat {
                ui.label(RichText::new(q).strong());
                ui.label(a);
                ui.add_space(4.0);
            }
            if !st.chat.is_empty() && ui.small_button(lang.tr("New conversation")).clicked() {
                st.chat.clear();
                st.result = None;
            }
            ui.label(lang.tr_fill("Selected cells: {range}", &[("range", &selection)]));
            text_box(ui, lang, "Ask a question about the selected data:", &mut st.input);
        }
        Mode::Formula => {
            ui.label(lang.tr_fill("The formula goes in {cell}.", &[("cell", &active_cell(app))]));
            text_box(ui, lang, "Describe the formula you need:", &mut st.input);
        }
        Mode::Explain => {
            let formula = active_formula(app);
            match &formula {
                Some(f) => {
                    ui.label(lang.tr_fill("Formula in {cell}:", &[("cell", &active_cell(app))]));
                    ui.label(RichText::new(f).monospace());
                }
                None => {
                    ui.label(RichText::new(lang.tr("Select a cell with a formula.")).italics());
                }
            }
        }
        Mode::Summarize | Mode::Trends => {
            ui.label(lang.tr_fill("Selected cells: {range}", &[("range", &selection)]));
            ui.label(RichText::new(lang.tr("With one cell selected, all the sheet's data is used.")).italics());
        }
        Mode::Clean => {
            ui.label(lang.tr_fill("Selected cells: {range}", &[("range", &selection)]));
            ui.label(RichText::new(lang.tr("Each text cell gets its own suggestion; formulas, numbers and dates are left alone.")).italics());
            ui.horizontal(|ui| {
                ui.radio_value(&mut st.paraphrase, false, lang.tr("Improve"));
                ui.radio_value(&mut st.paraphrase, true, lang.tr("Paraphrase"));
            });
        }
    }
    let button = match st.mode {
        Mode::Ask => "Send",
        Mode::Formula => "Write formula",
        Mode::Explain => "Explain",
        Mode::Summarize => "Summarize",
        Mode::Trends => "Find trends",
        Mode::Clean => "Suggest changes",
    };
    let req = request_of(st);
    let enabled = !busy && req.is_some() && (st.mode != Mode::Explain || active_formula(app).is_some());
    if chatgpt {
        using_plan(ui, lang, c);
    }
    if ui.add_enabled(enabled, egui::Button::new(lang.tr(button))).clicked()
        && let Some(req) = req
    {
        send(app, st, req);
    }
}

fn text_box(ui: &mut Ui, lang: Language, label: &str, text: &mut String) {
    let l = ui.label(lang.tr(label));
    ui.add(egui::TextEdit::multiline(text).desired_rows(3).desired_width(f32::INFINITY)).labelled_by(l.id);
}

fn active_cell(app: &SheetApp) -> String {
    app.session.active().map(|d| d.selection.active.a1()).unwrap_or_default()
}

fn active_formula(app: &SheetApp) -> Option<String> {
    let d = app.session.active()?;
    let sh = d.wb.active()?;
    let f = sh.cell(d.selection.active)?.formula.as_ref()?;
    Some(format!("={}", f.text))
}

/// Sends `req` (the notice was agreed to: the pane shows nothing else before).
fn send(app: &mut SheetApp, st: &mut State, req: (Json, String)) {
    let (mut params, question) = req;
    // Answers in the interface's language.
    params["language"] = json!(app.ui.language.code());
    st.result = None;
    st.last_params = Some(params.clone());
    match app.run("assist.run", params.clone()) {
        Ok(v) => match v["id"].as_u64() {
            Some(id) if v["started"] == json!(true) => st.waiting = Some((id, params, question)),
            // Finished at once (no background): it is the last outcome.
            _ => {
                if v["ok"] == json!(true) && params["action"] == json!("ask") && !question.is_empty() && st.mode == Mode::Ask {
                    st.chat.push((question, v["text"].as_str().unwrap_or_default().to_string()));
                    st.input.clear();
                }
                st.keep = v["cells"].as_array().map(|c| c.iter().map(|x| x["changed"] == json!(true)).collect()).unwrap_or_default();
                st.result = Some((st.mode, v));
            }
        },
        Err(e) => {
            let (kind, message) = match e.split_once("] ") {
                Some((k, m)) => (k.trim_start_matches('[').to_string(), m.to_string()),
                None => (String::new(), e.clone()),
            };
            st.result = Some((st.mode, json!({"ok": false, "message": message, "errorKind": kind})));
        }
    }
}

fn progress(app: &mut SheetApp, ui: &mut Ui, lang: Language, st: &mut State) {
    let Some((id, ..)) = st.waiting else { return };
    let cells = app.session.assist.running().filter(|r| r.id == id).map_or(0, |r| r.cells.len());
    ui.horizontal(|ui| {
        ui.spinner();
        if cells > 0 {
            ui.label(lang.tr_fill("Improving {n} cells…", &[("n", &cells.to_string())]));
        } else {
            ui.label(lang.tr("Waiting for the AI assistant…"));
        }
        if ui.button(lang.tr("Cancel")).clicked() {
            let _ = app.run("assist.cancel", json!({}));
            st.waiting = None;
        }
    });
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
}

/// The last answer, with what can be done with it.
fn result(app: &mut SheetApp, ui: &mut Ui, lang: Language, st: &mut State, account_page: &str, c: &Json) {
    let Some((mode, r)) = st.result.clone() else { return };
    if mode != st.mode || st.waiting.is_some() {
        return;
    }
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.separator();
    if r["ok"] != json!(true) {
        ui.colored_label(t.danger, lang.tr(r["message"].as_str().unwrap_or("The AI assistant didn't answer.")));
        match r["errorKind"].as_str() {
            Some("noKey") => {
                ui.hyperlink_to(lang.tr("Open your account page"), account_page);
            }
            Some("offline") => {
                ui.label(lang.tr("Check your connection, then choose Retry."));
            }
            Some("usageLimit") => {
                // OpenAI's guidelines: Manage usage is the main action, with ChatGPT named.
                ui.label(RichText::new(lang.tr("ChatGPT: Usage limit reached")).strong());
                let url = c["manageUsageUrl"].as_str().unwrap_or_default().to_string();
                if ui.add(egui::Button::new(RichText::new(lang.tr("Manage usage")).strong()).fill(t.accent_soft)).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                return;
            }
            Some("chatgptSignIn") => {
                if ui.button(lang.tr("Continue with ChatGPT")).clicked() {
                    let _ = app.run("assist.signIn", json!({}));
                }
                return;
            }
            Some("notEligible" | "routeNotSupported" | "consentRequired" | "assistDisabled" | "modeNotAllowed" | "desktopOnly") => return,
            _ => {}
        }
        retry(app, ui, lang, st);
        return;
    }
    if let Some(note) = r["sent"]["note"].as_str() {
        ui.label(RichText::new(lang.tr(note)).italics().color(t.text_dim));
    }
    let provider = r["provider"].as_str().unwrap_or_default();
    if !provider.is_empty() {
        let label = turaexcel_account::assist::provider_label(provider);
        ui.label(RichText::new(lang.tr_fill("Answer from {provider}", &[("provider", label)])).small().color(t.text_dim));
    }
    if r["truncated"] == json!(true) {
        ui.label(RichText::new(lang.tr("The answer was cut short.")).italics());
    }
    match mode {
        Mode::Formula => formula_result(app, ui, lang, &r),
        Mode::Clean => clean_result(app, ui, lang, st, &r),
        // Ask shows its answers in the conversation above.
        Mode::Ask => {}
        _ => {
            let text = r["text"].as_str().unwrap_or_default().to_string();
            ui.label(&text);
            if ui.button(lang.tr("Copy")).clicked() {
                ui.ctx().copy_text(text);
            }
        }
    }
    retry(app, ui, lang, st);
}

fn retry(app: &mut SheetApp, ui: &mut Ui, lang: Language, st: &mut State) {
    if let Some(params) = st.last_params.clone()
        && ui.button(lang.tr("Retry")).clicked()
    {
        let question = params["instruction"].as_str().unwrap_or_default().to_string();
        let question = if st.mode == Mode::Ask { question } else { String::new() };
        send(app, st, (params, question));
    }
}

fn formula_result(app: &mut SheetApp, ui: &mut Ui, lang: Language, r: &Json) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let Some(formula) = r["formula"]["formula"].as_str() else {
        ui.label(lang.tr("The answer has no formula:"));
        ui.label(r["text"].as_str().unwrap_or_default());
        return;
    };
    let formula = formula.to_string();
    ui.label(RichText::new(&formula).monospace().strong());
    let valid = r["formula"]["valid"] == json!(true);
    if let Some(e) = r["formula"]["error"].as_str() {
        ui.colored_label(t.danger, lang.tr_fill("This formula can't be inserted: {error}", &[("error", e)]));
    }
    if let Some(why) = r["explanation"].as_str().filter(|w| !w.is_empty()) {
        ui.label(why);
    }
    ui.horizontal(|ui| {
        if ui.add_enabled(valid, egui::Button::new(lang.tr("Insert in active cell"))).clicked() {
            app.run_or_alert("assist.insertFormula", json!({"formula": formula}));
        }
        if ui.button(lang.tr("Copy")).clicked() {
            ui.ctx().copy_text(formula.clone());
        }
    });
}

fn clean_result(app: &mut SheetApp, ui: &mut Ui, lang: Language, st: &mut State, r: &Json) {
    let cells = r["cells"].as_array().cloned().unwrap_or_default();
    if cells.is_empty() {
        ui.label(r["text"].as_str().unwrap_or_default());
        return;
    }
    st.keep.resize(cells.len(), false);
    ui.label(r["text"].as_str().unwrap_or_default());
    for (i, c) in cells.iter().enumerate() {
        let cell = c["cell"].as_str().unwrap_or_default();
        if let Some(e) = c["error"].as_str() {
            ui.label(format!("{cell}: {}", lang.tr(e)));
            continue;
        }
        if c["changed"] != json!(true) {
            ui.label(lang.tr_fill("{cell}: no change", &[("cell", cell)]));
            continue;
        }
        let text = format!("{cell}: {} → {}", c["before"].as_str().unwrap_or_default(), c["after"].as_str().unwrap_or_default());
        if let Some(k) = st.keep.get_mut(i) {
            ui.checkbox(k, text);
        }
    }
    let chosen: Vec<Json> = cells
        .iter()
        .zip(&st.keep)
        .filter(|(c, k)| **k && c["changed"] == json!(true))
        .map(|(c, _)| json!({"cell": c["cell"], "text": c["after"]}))
        .collect();
    ui.horizontal(|ui| {
        if ui.add_enabled(!chosen.is_empty(), egui::Button::new(lang.tr("Apply selected changes"))).clicked() {
            let mut p = json!({"cells": chosen});
            if let Some(sheet) = r["sent"]["sheet"].as_str() {
                p["sheet"] = json!(sheet);
            }
            match app.run("assist.applyText", p) {
                Ok(_) => st.result = None,
                Err(e) => st.result = Some((Mode::Clean, json!({"ok": false, "message": e}))),
            }
        }
        if ui.button(lang.tr("Discard")).clicked() {
            st.result = None;
        }
    });
}
