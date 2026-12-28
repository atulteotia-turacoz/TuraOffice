//! The AI assistant in the window (Review › AI assistant): a task pane beside the page with quick actions on
//! the selection (Improve writing, Paraphrase in six ways, Summarize, Translate, Continue writing, Minutes of
//! meeting), a box to ask anything, the reply with Replace selection, Insert below, Copy and Retry, the
//! conversation for follow-up questions, the provider picker, progress and Cancel. The requests are the engine's
//! (`assist.*`, [`turaword_engine::assist`]); every button runs a command, so the control channel can do what the
//! pane does.
//!
//! Before anything else the pane shows the server's data notice and asks the person to agree ("I agree" / "Not
//! now"); the server keeps the consent and the pane offers "Withdraw consent". With ChatGPT picked (the default where
//! the administrator allows it) the pane offers "Continue with ChatGPT" (desktop only), shows the connected account
//! with Disconnect and the model, "Using ChatGPT plan" with "Manage usage" beside the prompt box, the one-time
//! "You're using your ChatGPT plan" message (a card at the top of the pane that takes the focus), and "Usage limit reached" with "Manage usage" as the main action.

use craft::behavior::EditEvent;
use craft::theme::Variant;
use craft::theme::variant::Tone;
use craft::ui::buttons::{Button, Link};
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::Text;
use craft::ui::layout_components::Row;
use craft::ui::notices::{Notice, NoticeLayout};
use craft::ui::pickers::Select;
use craft::ui::runtime::env::Label;
use craft::ui::runtime::focus::{self, FocusTarget};
use craft::ui::sections::Section;
use craft::ui::text::TextField;
use egui::Ui;
use serde_json::{Value, json};
use turaword_engine::assist;

use crate::WordApp;
use crate::dialogs::host::captioned;

/// The paraphrase modes: (action, label).
pub(crate) const PARAPHRASE: [(&str, &str); 6] =
    [("paraphrase", "Standard"), ("fluent", "Fluent"), ("formal", "Formal"), ("simple", "Simple"), ("shorten", "Shorten"), ("expand", "Expand")];

/// The languages offered for Translate: (BCP-47 tag, name).
const LANGUAGES: [(&str, &str); 12] = [
    ("en", "English"),
    ("hi", "Hindi"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("de", "German"),
    ("pt", "Portuguese"),
    ("it", "Italian"),
    ("zh", "Chinese"),
    ("ja", "Japanese"),
    ("ar", "Arabic"),
    ("ru", "Russian"),
    ("bn", "Bengali"),
];

/// The pane's own state; what is sent and received is the engine's.
pub(crate) struct AssistPane {
    pub(crate) pane: bool,
    pub(crate) focus_pane: bool,
    pub(crate) prompt: String,
    pub(crate) mode: String,
    pub(crate) language: String,
    /// The provider picked (`""`: the person's preferred one).
    pub(crate) provider: String,
    /// The last request's parameters, for Retry.
    pub(crate) last_request: Option<(&'static str, Value)>,
    /// A quick action asked for before the server's status came: sent when it comes, if the notice was agreed to.
    pub(crate) pending_quick: Option<Value>,
    /// Whether the one-time ChatGPT message was showing at the last frame (it takes the focus when it appears).
    pub(crate) welcomed: bool,
}

impl Default for AssistPane {
    fn default() -> Self {
        Self {
            pane: false,
            focus_pane: false,
            prompt: String::new(),
            mode: "paraphrase".into(),
            language: "en".into(),
            provider: String::new(),
            last_request: None,
            pending_quick: None,
            welcomed: false,
        }
    }
}

/// The provider's name in the pane.
pub(crate) fn provider_name(id: &str) -> &'static str {
    match id {
        "chatgpt" => "ChatGPT",
        "claude" => "Claude",
        "openai" => "OpenAI",
        _ => "the AI provider",
    }
}

/// The provider's entry in the picker: how it is paid for.
pub(crate) fn provider_choice(id: &str) -> &'static str {
    match id {
        "chatgpt" => "ChatGPT (your ChatGPT plan)",
        "claude" => "Claude (API key on your account page)",
        "openai" => "OpenAI (API key on your account page)",
        _ => "the AI provider",
    }
}

/// Where ChatGPT plan usage is reviewed and managed.
const MANAGE_USAGE: &str = turaword_engine::assist::plan::MANAGE_USAGE_URL;

/// The ChatGPT codes that need a new sign-in.
fn needs_sign_in(code: &str) -> bool {
    matches!(code, "invalid_grant" | "chatgpt_not_signed_in" | "plan_not_allowed" | "invalid_client")
}

/// Once per frame: background requests repaint the window as answers come; meeting minutes whose reply came
/// are written.
pub(crate) fn tick(app: &mut WordApp, ctx: &egui::Context) {
    if !assist::has_notify(&app.session) {
        let repaint = ctx.clone();
        assist::set_notify(&mut app.session, Some(std::sync::Arc::new(move || repaint.request_repaint())));
    }
    if !assist::poll(&mut app.session) {
        if assist::running(&app.session) || app.assistant.pending_quick.is_some() {
            // The browser's answers arrive without a wake-up.
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        return;
    }
    if assist::status(&app.session).is_some()
        && let Some(params) = app.assistant.pending_quick.take()
        && assist::consented(&app.session)
        && let Err(e) = request(app, "assist.run", params)
    {
        app.status(crate::i18n::t(&e).to_string());
    }
    if assist::minutes_ready(&app.session) {
        match app.run("assist.mom", json!({"fromResult": true})) {
            Ok(_) => say(app, tl!("Meeting minutes written.").to_string()),
            Err(e) => app.status(e),
        }
        return;
    }
    if let Some(o) = assist::last(&app.session) {
        let said = match &o.reply {
            Ok(_) => tl!("The AI assistant replied.").to_string(),
            Err(e) => crate::i18n::t(&e.to_string()).to_string(),
        };
        say(app, said);
    }
}

fn say(app: &mut WordApp, text: String) {
    if let Some(ctx) = app.ctx.clone() {
        crate::announce::say(app, text, &ctx);
    }
}

/// Shows the pane; asks the server for its status the first time.
pub(crate) fn open_pane(app: &mut WordApp) -> Value {
    if !app.assistant.pane {
        app.assistant.pane = true;
        say(app, tl!("AI assistant pane opened").to_string());
    }
    if assist::status(&app.session).is_none() || !assist::available(&app.session) {
        let _ = app.run("assist.status", json!({"refresh": true}));
    }
    json!({"pane": true})
}

/// Closes the pane; a request running goes on and its reply waits in the pane.
pub(crate) fn close_pane(app: &mut WordApp) -> Value {
    let was = app.assistant.pane;
    app.assistant.pane = false;
    app.assistant.focus_pane = false;
    if was && let Some(ctx) = app.ctx.clone() {
        app.canvas.focus_page(&ctx);
    }
    json!({"pane": false})
}

/// Runs `id` with `params` as the pane's request, kept for Retry; the provider picked goes with it.
fn request(app: &mut WordApp, id: &'static str, params: Value) -> Result<Value, String> {
    app.assistant.last_request = Some((id, params.clone()));
    app.run(id, params)
}

/// Meeting minutes from `transcript` (else the selection): filled in by the AI assistant when it is ready and its
/// notice agreed to, else the template with the transcript under Discussion.
pub(crate) fn minutes(app: &mut WordApp, transcript: Option<String>) -> Result<Value, String> {
    let transcript = transcript.unwrap_or_else(|| app.session.selected_text());
    let ai = assist::available(&app.session) && !transcript.trim().is_empty();
    let out = request(app, "assist.mom", json!({"transcript": transcript, "useAi": ai}))?;
    if ai {
        app.status_long(tl!("The AI assistant is writing the meeting minutes…").to_string());
    } else if assist::state_code(&app.session) == "consent_required" {
        app.status(tl!("Minutes template made. Agree to the AI assistant's notice in its pane to have minutes filled in for you."));
    } else {
        app.status(tl!("Minutes template made, with the transcript under Discussion."));
    }
    Ok(out)
}

/// `ui.assist {"action": "open"|"close"|"toggle"|"quick"|"retry"|"minutes"|"status", …}`: `quick` opens the
/// pane and sends `op` (an action such as `improve`) on the selection.
pub(crate) fn command(app: &mut WordApp, p: &Value) -> Result<Value, String> {
    match p.get("action").and_then(Value::as_str).unwrap_or("open") {
        "open" => Ok(open_pane(app)),
        "close" => Ok(close_pane(app)),
        "toggle" if app.assistant.pane => Ok(close_pane(app)),
        "toggle" => Ok(open_pane(app)),
        "quick" => {
            open_pane(app);
            let op = p.get("op").and_then(Value::as_str).unwrap_or("improve").to_string();
            let mut params = json!({"action": op});
            if let Some(l) = p.get("language") {
                params["language"] = l.clone();
            }
            if assist::status(&app.session).is_none() {
                // Sent when the server's status comes, if the notice was agreed to.
                app.assistant.pending_quick = Some(params);
                return Ok(json!({"pane": true, "waiting": true}));
            }
            if !assist::consented(&app.session) {
                // The notice comes first; the pane shows it.
                return Ok(json!({"pane": true, "notice": true}));
            }
            request(app, "assist.run", params)
        }
        "retry" => {
            let (id, params) = app.assistant.last_request.clone().ok_or("nothing to retry")?;
            app.run(id, params)
        }
        "minutes" => minutes(app, p.get("transcript").and_then(Value::as_str).map(str::to_string)),
        "status" => Ok(json!({"pane": app.assistant.pane, "provider": assist::provider(&app.session), "engine": assist::status_json(&app.session)})),
        other => Err(format!("unknown action `{other}`")),
    }
}

/// What a press in the pane asks for; run after drawing, with the app free.
enum Ask {
    Run(&'static str, Value),
    Request(&'static str, Value),
    Retry,
    Minutes,
    Copy(String),
    OpenUrl(String),
    /// "Not now" on the notice: the pane closes, and says nothing is sent.
    NotNow,
}

/// The account page, where keys are saved.
fn account_page(app: &WordApp) -> String {
    if cfg!(target_arch = "wasm32") {
        "/account".into()
    } else {
        turaword_engine::account::server(&app.session).map(|s| format!("{s}/account")).unwrap_or_default()
    }
}

/// The pane body. The pane area scrolls it.
pub(crate) fn show(app: &mut WordApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let by_key = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. })));
    let first = app.window_id("assist_pane_first");
    let mut asks = Vec::new();
    // The one-time ChatGPT message takes the focus when it appears, so it is read and answered first.
    let welcome = turaword_engine::assist::plan::welcome_pending(&app.session);
    if welcome && !app.assistant.welcomed {
        app.assistant.focus_pane = true;
    }
    app.assistant.welcomed = welcome;
    body(app, ui, first, &mut asks);
    #[cfg(not(target_arch = "wasm32"))]
    claude_desktop(app, ui, &mut asks);
    if app.assistant.focus_pane && focus::request(&ctx, FocusTarget::Id(first)) {
        app.assistant.focus_pane = false;
    }
    let pressed = !asks.is_empty();
    for ask in asks {
        let r = match ask {
            Ask::Run(id, params) => app.run(id, params),
            Ask::Request(id, params) => request(app, id, params),
            Ask::Retry => command(app, &json!({"action": "retry"})),
            Ask::Minutes => minutes(app, None),
            Ask::Copy(text) => {
                ctx.copy_text(text);
                app.status(tl!("Copied."));
                Ok(Value::Null)
            }
            Ask::OpenUrl(url) => {
                ctx.open_url(egui::OpenUrl::new_tab(url));
                Ok(Value::Null)
            }
            Ask::NotNow => {
                let out = close_pane(app);
                say(app, tl!("The AI assistant stays off until you agree to its notice. Nothing was sent.").to_string());
                Ok(out)
            }
        };
        if let Err(e) = r {
            app.status(crate::i18n::t(&e).to_string());
        }
    }
    if pressed && !by_key {
        app.canvas.focus_page(&ctx);
    }
}

fn label(text: &str) -> Label {
    Label::from(text.to_string())
}

/// The server's state, in words, with what to do about it; `false` when nothing can be asked.
fn state(app: &WordApp, ui: &mut Ui, first: egui::Id, asks: &mut Vec<Ask>) -> bool {
    let code = assist::state_code(&app.session);
    let message = match assist::status(&app.session) {
        Some(Err(e)) => e.to_string(),
        _ => String::new(),
    };
    let said = match code {
        "ready" | "consent_required" | "chatgpt_sign_in" => return true,
        "chatgpt_desktop_only" => tl!(turaword_engine::assist::plan::DESKTOP_ONLY).to_string(),
        "mode_not_allowed" => tl!("Your administrator hasn't allowed any way of using the AI assistant.").to_string(),
        "claude_desktop_only" => {
            tl!("Your administrator allows the AI assistant only through Claude Desktop: see Use with Claude Desktop below.").to_string()
        }
        "starting" => tl!("Checking the AI assistant on the TuraOffice server…").to_string(),
        "no_key" => {
            tl!("No AI key is saved for your account. Add your Claude or OpenAI key on your TuraOffice account page, in the AI assistant section.")
                .to_string()
        }
        "assist_disabled" => tl!("The AI assistant is turned off by your administrator.").to_string(),
        "not_signed_in" => tl!("Sign in to your TuraOffice account to use the AI assistant.").to_string(),
        "offline" => tl!("Can't reach the TuraOffice server for the AI assistant. Check the connection and try again.").to_string(),
        _ => crate::i18n::t(&message).to_string(),
    };
    Notice::new(if code == "starting" { Tone::Info } else { Tone::Neutral }, label(&said)).layout(NoticeLayout::Inline).show(ui);
    Row::new().wrap(true).show(ui, |ui, _| {
        if code == "no_key" && Button::new(label(tl!("Open My Account Page"))).id(first).show(ui).clicked() {
            asks.push(Ask::OpenUrl(account_page(app)));
        }
        if code != "starting" && Button::new(label(tl!("Try Again"))).show(ui).clicked() {
            asks.push(Ask::Run("assist.status", json!({"refresh": true})));
        }
    });
    false
}

fn body(app: &WordApp, ui: &mut Ui, first: egui::Id, asks: &mut Vec<Ask>) {
    if !state(app, ui, first, asks) {
        // Only Claude Desktop is allowed: the consent it needs can still be withdrawn here.
        if assist::state_code(&app.session) == "claude_desktop_only" {
            withdraw(app, ui, asks);
        }
        return;
    }
    let s = &app.session;
    let code = assist::state_code(s);
    if code == "consent_required" {
        consent_screen(app, ui, first, asks);
        return;
    }
    providers(app, ui, asks);
    let chatgpt = shown_provider(app) == "chatgpt";
    if chatgpt && welcome(app, ui, first, asks) {
        return;
    }
    if chatgpt && !chatgpt_account(app, ui, first, asks) {
        withdraw(app, ui, asks);
        return;
    }
    let busy = assist::running(s);
    if busy {
        let name = provider_name(&assist::provider(s).unwrap_or_default());
        Notice::new(Tone::Accent, label(&crate::i18n::fmt(tl!("Waiting for {provider}…"), &[("provider", name)])))
            .layout(NoticeLayout::Inline)
            .show(ui);
        if Button::new(label(tl!("Cancel"))).id(first).show(ui).clicked() {
            asks.push(Ask::Run("assist.cancel", json!({})));
        }
    }
    quick_actions(app, ui, busy, first, asks);
    ask_box(app, ui, busy, chatgpt, asks);
    result(app, ui, busy, asks);
    conversation(app, ui);
    withdraw(app, ui, asks);
}

/// Use with Claude Desktop: the entry's state, Connect (after a confirmation that shows exactly what changes) and
/// Disconnect, Stop and Allow again while Claude Desktop is connected, and the entry to paste by hand with Copy.
#[cfg(not(target_arch = "wasm32"))]
fn claude_desktop(app: &WordApp, ui: &mut Ui, asks: &mut Vec<Ask>) {
    use crate::claude_desktop as cd;
    use turaword_account::claude_desktop::Status;
    let c = &app.claude;
    Section::fixed(tl!("Use with Claude Desktop")).show(ui, |ui, _| {
        Text::new(label(tl!(
            "Work on this document from Claude Desktop, signed in with your own Claude plan. Claude gets only what it asks TuraWord for, and opens or saves files only in Documents/TuraOffice/Claude/TuraWord."
        )))
        .show(ui);
        Text::new(label(&crate::i18n::fmt(tl!("Status: {status}"), &[("status", &cd::status_text(app))]))).show(ui);
        if app.ui.claude_desktop
            && let Err(e) = cd::gate(assist::status(&app.session), c.stopped)
        {
            Notice::new(Tone::Neutral, label(&crate::i18n::fmt(tl!("Claude Desktop can't work on documents now: {reason}"), &[("reason", &e)])))
                .layout(NoticeLayout::Inline)
                .show(ui);
        }
        match c.confirm.map(|change| (change, cd::preview(app, change))) {
            Some((change, Ok(preview))) => claude_confirm(ui, change, &preview, asks),
            Some((_, Err(e))) => {
                Notice::new(Tone::Neutral, label(&e)).layout(NoticeLayout::Inline).show(ui);
                if Button::new(label(tl!("Cancel"))).show(ui).clicked() {
                    asks.push(Ask::Run("ui.claudeDesktop", json!({"action": "cancel"})));
                }
            }
            None => {
                let status = c.status();
                let can_connect = c.setup.cli.is_some() && c.setup.folder.is_some() && !matches!(status, Status::NoClaude | Status::Unreadable(_));
                if c.setup.cli.is_none() && c.setup.config_path.is_some() {
                    Text::new(label(tl!("TuraWord's command-line tool isn't installed beside the app, so Claude Desktop can't start it."))).show(ui);
                }
                Row::new().wrap(true).show(ui, |ui, _| {
                    if Button::new(label(tl!("Connect to Claude Desktop"))).enabled(can_connect).show(ui).clicked() {
                        asks.push(Ask::Run("ui.claudeDesktop", json!({"action": "connect"})));
                    }
                    let connected = matches!(status, Status::Connected { .. }) || app.ui.claude_desktop;
                    if Button::new(label(tl!("Disconnect from Claude Desktop"))).enabled(connected).show(ui).clicked() {
                        asks.push(Ask::Run("ui.claudeDesktop", json!({"action": "disconnect"})));
                    }
                });
            }
        }
        if c.port().is_some() {
            Row::new().wrap(true).show(ui, |ui, _| {
                if c.stopped {
                    if Button::new(label(tl!("Allow Claude Desktop again"))).show(ui).clicked() {
                        asks.push(Ask::Run("ui.claudeDesktop", json!({"action": "allow"})));
                    }
                } else if Button::new(label(tl!("Stop Claude Desktop"))).show(ui).clicked() {
                    asks.push(Ask::Run("ui.claudeDesktop", json!({"action": "stop"})));
                }
            });
        }
        Text::new(label(tl!("To add it by hand, paste this into Claude Desktop's configuration file (Settings › Developer › Edit Config), then restart Claude Desktop:"))).show(ui);
        let snippet = c.snippet();
        Text::new(label(&snippet)).show(ui);
        if Button::new(label(tl!("Copy the configuration"))).show(ui).clicked() {
            asks.push(Ask::Copy(snippet));
        }
        Text::new(label(tl!("Claude on the web can't reach apps on your computer; it uses the TuraOffice connector instead, where your administrator offers it."))).show(ui);
    });
}

/// The confirmation for Connect or Disconnect: the file, exactly what changes in it, the backup, and Confirm / Cancel.
#[cfg(not(target_arch = "wasm32"))]
fn claude_confirm(ui: &mut Ui, change: crate::claude_desktop::Confirm, preview: &Value, asks: &mut Vec<Ask>) {
    let text = |key: &str| preview.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let path = text("configPath");
    let connect = change == crate::claude_desktop::Confirm::Connect;
    let heading = if connect {
        crate::i18n::fmt(tl!("Connecting adds or replaces the entry \"turaword\" under mcpServers in {path}:"), &[("path", &path)])
    } else {
        crate::i18n::fmt(tl!("Disconnecting removes only the entry \"turaword\" under mcpServers from {path}."), &[("path", &path)])
    };
    Notice::new(Tone::Accent, label(&heading)).layout(NoticeLayout::Inline).show(ui);
    if let Some(entry) = preview.get("entry").filter(|e| !e.is_null()) {
        Text::new(label(&serde_json::to_string_pretty(entry).unwrap_or_default())).show(ui);
    }
    Text::new(label(tl!("Other servers and settings in the file stay as they are."))).show(ui);
    Text::new(label(&crate::i18n::fmt(tl!("The file as it is now is kept as {backup}."), &[("backup", &text("backup"))]))).show(ui);
    Text::new(label(tl!("Restart Claude Desktop afterwards: it reads the file when it starts."))).show(ui);
    Row::new().wrap(true).show(ui, |ui, _| {
        let confirm = if connect { tl!("Confirm and connect") } else { tl!("Confirm and disconnect") };
        if Button::new(label(confirm)).variant(Variant::PRIMARY).show(ui).clicked() {
            let action = if connect { "connect" } else { "disconnect" };
            asks.push(Ask::Run("ui.claudeDesktop", json!({"action": action, "confirm": true})));
        }
        if Button::new(label(tl!("Cancel"))).show(ui).clicked() {
            asks.push(Ask::Run("ui.claudeDesktop", json!({"action": "cancel"})));
        }
    });
}

/// The server's notice, its version, and "I agree" / "Not now". Nothing is offered or sent before.
fn consent_screen(app: &WordApp, ui: &mut Ui, first: egui::Id, asks: &mut Vec<Ask>) {
    let Some(Ok(st)) = assist::status(&app.session) else { return };
    let (error, busy) = assist::consent_state(&app.session);
    Section::fixed(tl!("Before you start")).show(ui, |ui, _| {
        for para in st.notice_paragraphs() {
            Text::new(label(para)).show(ui);
        }
        Text::new(label(&crate::i18n::fmt(tl!("Notice version {version}"), &[("version", &st.notice_version.to_string())]))).show(ui);
        if let Some(e) = error {
            let said = if e.code() == "consent_required" {
                tl!("The notice changed since it was shown. Read the notice above and agree again.").to_string()
            } else {
                crate::i18n::t(&e.to_string()).to_string()
            };
            Notice::new(Tone::Neutral, label(&said)).layout(NoticeLayout::Inline).show(ui);
        }
        Text::new(label(tl!("Nothing is sent to an AI provider until you agree."))).show(ui);
        Row::new().wrap(true).show(ui, |ui, _| {
            if Button::new(label(tl!("I agree"))).id(first).variant(Variant::PRIMARY).enabled(!busy).show(ui).clicked() {
                asks.push(Ask::Run("assist.consent", json!({"accept": true})));
            }
            if Button::new(label(tl!("Not now"))).show(ui).clicked() {
                asks.push(Ask::NotNow);
            }
        });
    });
}

/// "Withdraw consent", at the end of the pane.
fn withdraw(app: &WordApp, ui: &mut Ui, asks: &mut Vec<Ask>) {
    let busy = assist::consent_state(&app.session).1;
    Section::fixed(tl!("Your consent")).show(ui, |ui, _| {
        Text::new(label(tl!("You agreed to the AI assistant's notice. Withdraw to stop the assistant sending anything for you."))).show(ui);
        if Button::new(label(tl!("Withdraw consent"))).enabled(!busy).show(ui).clicked() {
            asks.push(Ask::Run("assist.consent", json!({"accept": false})));
        }
    });
}

/// The provider the picker shows: the one picked when the server offers it (ChatGPT also in the browser,
/// where it is shown unavailable), else the one requests go to.
fn shown_provider(app: &WordApp) -> String {
    let s = &app.session;
    let offered = assist::providers(s);
    let picked = &s.prefs.assist_provider;
    if !picked.is_empty() && offered.contains(picked) {
        return picked.clone();
    }
    assist::provider(s).or_else(|| offered.first().cloned()).unwrap_or_default()
}

/// ChatGPT's part: "Continue with ChatGPT" while signed out, else the connected account with Disconnect and the
/// model. `true` when requests can be made with it.
fn chatgpt_account(app: &WordApp, ui: &mut Ui, first: egui::Id, asks: &mut Vec<Ask>) -> bool {
    use turaword_engine::assist::plan;
    let s = &app.session;
    if let Some(e) = plan::sign_in_error(s) {
        Notice::new(Tone::Neutral, label(crate::i18n::t(&e.to_string()))).layout(NoticeLayout::Inline).show(ui);
    }
    if plan::signed_out(s) == Some(false) {
        Notice::new(
            Tone::Neutral,
            label(tl!(
                "Disconnected on this computer, but OpenAI didn't confirm the session ended. You can also disconnect TuraWord in ChatGPT's settings."
            )),
        )
        .layout(NoticeLayout::Inline)
        .show(ui);
    }
    let Some(account) = plan::account(s) else {
        sign_in_card(app, ui, first, asks);
        return false;
    };
    let who = if account.email.is_empty() {
        tl!("Connected to ChatGPT").to_string()
    } else {
        crate::i18n::fmt(tl!("Connected to ChatGPT as {email}"), &[("email", &account.email)])
    };
    Row::new().wrap(true).show(ui, |ui, _| {
        Text::new(label(&who)).show(ui);
        if Button::new(label(tl!("Disconnect"))).loading(plan::signing_out(s)).show(ui).clicked() {
            asks.push(Ask::Run("assist.signOut", json!({})));
        }
    });
    if !account.plan_usage {
        Notice::new(
            Tone::Neutral,
            label(tl!("You're signed in, but using your ChatGPT plan in this app wasn't allowed. Continue with ChatGPT again and allow it.")),
        )
        .layout(NoticeLayout::Inline)
        .show(ui);
        if Button::new(label(tl!("Continue with ChatGPT"))).id(first).variant(Variant::PRIMARY).show(ui).clicked() {
            asks.push(Ask::Run("assist.signIn", json!({})));
        }
        return false;
    }
    model_picker(app, ui, asks);
    true
}

/// "Use your ChatGPT plan" with "Continue with ChatGPT": disabled while the browser is open (with Cancel) and in the
/// browser version (with why).
fn sign_in_card(app: &WordApp, ui: &mut Ui, first: egui::Id, asks: &mut Vec<Ask>) {
    use turaword_engine::assist::plan;
    let s = &app.session;
    let here = matches!(assist::status_json(s)["chatgpt"]["available"], Value::Bool(true));
    let waiting = plan::signing_in(s);
    Section::fixed(tl!("Use your ChatGPT plan")).show(ui, |ui, _| {
        Text::new(label(tl!(
            "Complete AI requests in TuraWord with usage included in your ChatGPT plan (Go, Plus, Pro or Business). This is separate from your TuraOffice account, and your ChatGPT sign-in stays on this computer."
        )))
        .show(ui);
        let button = Button::new(label(tl!("Continue with ChatGPT"))).variant(Variant::PRIMARY).enabled(here && !waiting);
        let button = if waiting { button } else { button.id(first) };
        if button.show(ui).clicked() {
            asks.push(Ask::Run("assist.signIn", json!({})));
        }
        if waiting {
            Notice::new(Tone::Info, label(tl!("Waiting for the browser… Finish signing in to ChatGPT there."))).layout(NoticeLayout::Inline).show(ui);
            if Button::new(label(tl!("Cancel Sign-in"))).id(first).show(ui).clicked() {
                asks.push(Ask::Run("assist.signInCancel", json!({})));
            }
        }
        if !here {
            Text::new(label(tl!(plan::DESKTOP_ONLY))).show(ui);
        }
    });
}

/// The ChatGPT model, from the account's list.
fn model_picker(app: &WordApp, ui: &mut Ui, asks: &mut Vec<Ask>) {
    use turaword_engine::assist::plan;
    let models = plan::models(&app.session);
    if models.is_empty() {
        return;
    }
    let entries: Vec<Entry<String>> = models.iter().map(|m| Entry::new(m.slug.clone(), label(&m.name))).collect();
    let current = plan::model(&app.session);
    let mut picked = current.clone();
    captioned(ui, tl!("Model:"), |name, ui| Select::new(name, Bind::bound(&mut picked), &entries).show(ui));
    if picked != current {
        asks.push(Ask::Run("assist.setModel", json!({"model": picked})));
    }
}

/// The one-time "You're using your ChatGPT plan" message after the first sign-in, at the top of the pane with the
/// focus on "Got it". `true` while it is shown: the rest of the pane waits for it.
fn welcome(app: &WordApp, ui: &mut Ui, first: egui::Id, asks: &mut Vec<Ask>) -> bool {
    if !turaword_engine::assist::plan::welcome_pending(&app.session) {
        return false;
    }
    Section::fixed(tl!("You're using your ChatGPT plan")).show(ui, |ui, _| {
        Text::new(label(tl!("AI requests you make in TuraWord now use your ChatGPT plan. You can review and manage usage in ChatGPT settings.")))
            .show(ui);
        Link::new(label(tl!("Manage usage"))).url(MANAGE_USAGE.to_string()).show(ui);
        if Button::new(label(tl!("Got it"))).id(first).variant(Variant::PRIMARY).show(ui).clicked() {
            asks.push(Ask::Run("assist.dismissWelcome", json!({})));
        }
    });
    true
}

/// The provider picker: ChatGPT (the person's plan) and, when the administrator allows API keys, the providers
/// with a key.
fn providers(app: &WordApp, ui: &mut Ui, asks: &mut Vec<Ask>) {
    let offered = assist::providers(&app.session);
    if offered.is_empty() {
        return;
    }
    let entries: Vec<Entry<String>> = offered.iter().map(|p| Entry::new(p.clone(), label(tl!(provider_choice(p))))).collect();
    let current = shown_provider(app);
    let mut picked = current.clone();
    captioned(ui, tl!("Provider:"), |name, ui| Select::new(name, Bind::bound(&mut picked), &entries).show(ui));
    if picked != current {
        asks.push(Ask::Run("assist.setProvider", json!({"provider": picked})));
    }
}

fn quick_actions(app: &WordApp, ui: &mut Ui, busy: bool, first: egui::Id, asks: &mut Vec<Ask>) {
    let selected = !app.session.sel.is_collapsed();
    Section::fixed(tl!("On the selection")).show(ui, |ui, _| {
        if !selected {
            Text::new(label(tl!("Select text in the document to improve, paraphrase, summarize or translate it."))).show(ui);
        }
        let on = selected && !busy;
        let improve = Button::new(label(tl!("Improve Writing"))).enabled(on);
        let improve = if busy { improve } else { improve.id(first) };
        if improve.show(ui).clicked() {
            asks.push(Ask::Request("assist.run", json!({"action": "improve"})));
        }
        let modes: Vec<Entry<String>> = PARAPHRASE.iter().map(|(a, l)| Entry::new((*a).to_string(), label(tl!(l)))).collect();
        let mut mode = app.assistant.mode.clone();
        captioned(ui, tl!("Paraphrase mode:"), |name, ui| Select::new(name, Bind::bound(&mut mode), &modes).show(ui));
        if mode != app.assistant.mode {
            asks.push(Ask::Run("ui.assist", json!({"action": "mode", "mode": mode})));
        }
        if Button::new(label(tl!("Paraphrase"))).enabled(on).show(ui).clicked() {
            asks.push(Ask::Request("assist.run", json!({"action": app.assistant.mode})));
        }
        if Button::new(label(tl!("Summarize"))).enabled(on).show(ui).clicked() {
            asks.push(Ask::Request("assist.run", json!({"action": "summarize"})));
        }
        let languages: Vec<Entry<String>> = LANGUAGES.iter().map(|(c, n)| Entry::new((*c).to_string(), label(tl!(n)))).collect();
        let mut language = app.assistant.language.clone();
        captioned(ui, tl!("Translate into:"), |name, ui| Select::new(name, Bind::bound(&mut language), &languages).show(ui));
        if language != app.assistant.language {
            asks.push(Ask::Run("ui.assist", json!({"action": "language", "language": language})));
        }
        if Button::new(label(tl!("Translate"))).enabled(on).show(ui).clicked() {
            asks.push(Ask::Request("assist.run", json!({"action": "translate", "language": app.assistant.language})));
        }
        if Button::new(label(tl!("Continue Writing"))).enabled(!busy).show(ui).clicked() {
            asks.push(Ask::Request("assist.run", json!({"action": "continue"})));
        }
        if Button::new(label(tl!("Minutes of Meeting"))).enabled(on).show(ui).clicked() {
            asks.push(Ask::Minutes);
        }
    });
}

fn ask_box(app: &WordApp, ui: &mut Ui, busy: bool, chatgpt: bool, asks: &mut Vec<Ask>) {
    let follow_up = !assist::history(&app.session).is_empty();
    Section::fixed(tl!("Ask")).show(ui, |ui, _| {
        let id = app.window_id("assist_pane_prompt");
        let out = TextField::new(tl!("Question or instruction").to_owned(), Bind::given(app.assistant.prompt.clone()))
            .id(id)
            .lines(3)
            .max_lines(8)
            .sizing(Sizing::FillWidth)
            .placeholder(if follow_up { tl!("Ask a follow-up question") } else { tl!("Ask about the selection, or anything") }.to_owned())
            .show(ui);
        for event in out.events.iter() {
            match event {
                EditEvent::Update { value, .. } | EditEvent::Commit { after: value, .. } | EditEvent::Set { after: value, .. } => {
                    asks.push(Ask::Run("ui.assist", json!({"action": "prompt", "prompt": value})));
                }
                _ => {}
            }
        }
        if chatgpt {
            Row::new().wrap(true).show(ui, |ui, _| {
                Text::new(label(tl!("Using ChatGPT plan"))).show(ui);
                Link::new(label(tl!("Manage usage"))).url(MANAGE_USAGE.to_string()).show(ui);
            });
        }
        Row::new().wrap(true).show(ui, |ui, _| {
            let typed = !app.assistant.prompt.trim().is_empty();
            if Button::new(label(tl!("Ask"))).enabled(typed && !busy).show(ui).clicked() {
                asks.push(Ask::Request("assist.run", json!({"action": "ask", "instruction": app.assistant.prompt, "followUp": follow_up})));
                asks.push(Ask::Run("ui.assist", json!({"action": "prompt", "prompt": ""})));
            }
            if follow_up && Button::new(label(tl!("New Conversation"))).enabled(!busy).show(ui).clicked() {
                asks.push(Ask::Run("assist.clear", json!({})));
            }
        });
    });
}

fn result(app: &WordApp, ui: &mut Ui, busy: bool, asks: &mut Vec<Ask>) {
    let Some(o) = assist::last(&app.session) else { return };
    if matches!(o.purpose, assist::Purpose::Minutes(_)) && o.reply.is_ok() {
        return;
    }
    let heading = tl!(assist::action_label(&o.ask.action)).to_string();
    Section::fixed(heading).show(ui, |ui, _| match &o.reply {
        Ok(r) => {
            Text::new(label(&r.text)).show(ui);
            let by = crate::i18n::fmt(tl!("From {provider}."), &[("provider", provider_name(&r.provider))]);
            Text::new(label(&by)).show(ui);
            if r.truncated {
                Notice::new(Tone::Neutral, label(tl!("The reply was cut short by the provider."))).layout(NoticeLayout::Inline).show(ui);
            }
            Row::new().wrap(true).show(ui, |ui, _| {
                let selected = !app.session.sel.is_collapsed();
                if Button::new(label(tl!("Replace Selection"))).enabled(selected).show(ui).clicked() {
                    asks.push(Ask::Run("assist.insert", json!({"mode": "replace"})));
                }
                if Button::new(label(tl!("Insert Below"))).show(ui).clicked() {
                    asks.push(Ask::Run("assist.insert", json!({"mode": "below"})));
                }
                if Button::new(label(tl!("Copy"))).show(ui).clicked() {
                    asks.push(Ask::Copy(r.text.clone()));
                }
                if Button::new(label(tl!("Retry"))).enabled(!busy && app.assistant.last_request.is_some()).show(ui).clicked() {
                    asks.push(Ask::Retry);
                }
            });
        }
        Err(e) if e.code() == "subscription_sharing_usage_limit_exceeded" => usage_limit(ui, asks),
        Err(e) => {
            Notice::new(Tone::Neutral, label(crate::i18n::t(&e.to_string()))).layout(NoticeLayout::Inline).show(ui);
            Row::new().wrap(true).show(ui, |ui, _| {
                if e.code() == "no_key" && Button::new(label(tl!("Open My Account Page"))).show(ui).clicked() {
                    asks.push(Ask::OpenUrl(account_page(app)));
                }
                if needs_sign_in(e.code()) && Button::new(label(tl!("Continue with ChatGPT"))).variant(Variant::PRIMARY).show(ui).clicked() {
                    asks.push(Ask::Run("assist.signIn", json!({})));
                }
                if Button::new(label(tl!("Retry"))).enabled(!busy && app.assistant.last_request.is_some()).show(ui).clicked() {
                    asks.push(Ask::Retry);
                }
            });
        }
    });
}

/// "Usage limit reached": ChatGPT's identity stays visible, and "Manage usage" is the main action.
fn usage_limit(ui: &mut Ui, asks: &mut Vec<Ask>) {
    Notice::new(Tone::Neutral, label(tl!("ChatGPT: Usage limit reached"))).layout(NoticeLayout::Inline).show(ui);
    Text::new(label(tl!("Review your ChatGPT plan or this app's limit in ChatGPT settings. The limit may apply to your plan or to TuraWord.")))
        .show(ui);
    if Button::new(label(tl!("Manage usage"))).variant(Variant::PRIMARY).show(ui).clicked() {
        asks.push(Ask::OpenUrl(MANAGE_USAGE.to_string()));
    }
}

/// The conversation so far, before the last reply.
fn conversation(app: &WordApp, ui: &mut Ui) {
    let history = assist::history(&app.session);
    if history.len() <= 2 {
        return;
    }
    Section::fixed(tl!("Conversation")).show(ui, |ui, _| {
        for turn in &history[..history.len() - 2] {
            let who = if turn.role == "user" { tl!("You: {text}") } else { tl!("Assistant: {text}") };
            Text::new(label(&crate::i18n::fmt(who, &[("text", &turn.content)]))).show(ui);
        }
    });
}

/// The pane's own settings changed through `ui.assist` (so the control channel can set them too).
pub(crate) fn setting(app: &mut WordApp, p: &Value) -> Option<Result<Value, String>> {
    let s = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    match p.get("action").and_then(Value::as_str)? {
        "prompt" => app.assistant.prompt = s("prompt"),
        "mode" => {
            let m = s("mode");
            if !PARAPHRASE.iter().any(|(a, _)| *a == m) {
                return Some(Err("`mode`: paraphrase, fluent, formal, simple, shorten or expand".into()));
            }
            app.assistant.mode = m;
        }
        "language" => app.assistant.language = s("language"),
        "provider" => {
            let pr = s("provider");
            if let Err(e) = app.run("assist.setProvider", json!({"provider": pr})) {
                return Some(Err(e));
            }
            app.assistant.provider = pr;
        }
        _ => return None,
    }
    Some(Ok(
        json!({"prompt": app.assistant.prompt, "mode": app.assistant.mode, "language": app.assistant.language, "provider": app.assistant.provider}),
    ))
}

#[cfg(test)]
mod tests;
