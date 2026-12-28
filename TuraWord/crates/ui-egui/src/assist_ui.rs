//! The AI assistant in the window (Review › AI assistant): a task pane beside the page with quick actions on
//! the selection (Improve writing, Paraphrase in six ways, Summarize, Translate, Continue writing, Minutes of
//! meeting), a box to ask anything, the reply with Replace selection, Insert below, Copy and Retry, the
//! conversation for follow-up questions, the provider picker, progress and Cancel. The requests are the engine's
//! (`assist.*`, [`turaword_engine::assist`]); every button runs a command, so the control channel can do what the
//! pane does. Before the first request the pane shows the server's data notice and asks the person to agree.

use craft::behavior::EditEvent;
use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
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
        }
    }
}

/// The provider's name in the pane.
pub(crate) fn provider_name(id: &str) -> &'static str {
    match id {
        "claude" => "Claude",
        "openai" => "ChatGPT (OpenAI)",
        _ => "the AI provider",
    }
}

/// Once per frame: background requests repaint the window as answers come; meeting minutes whose reply came
/// are written.
pub(crate) fn tick(app: &mut WordApp, ctx: &egui::Context) {
    if !assist::has_notify(&app.session) {
        let repaint = ctx.clone();
        assist::set_notify(&mut app.session, Some(std::sync::Arc::new(move || repaint.request_repaint())));
    }
    if !assist::poll(&mut app.session) {
        if assist::running(&app.session) {
            // The browser's answers arrive without a wake-up.
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        return;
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
fn request(app: &mut WordApp, id: &'static str, mut params: Value) -> Result<Value, String> {
    if !app.assistant.provider.is_empty()
        && let Some(o) = params.as_object_mut()
    {
        o.entry("provider").or_insert_with(|| json!(app.assistant.provider));
    }
    app.assistant.last_request = Some((id, params.clone()));
    app.run(id, params)
}

/// Meeting minutes from `transcript` (else the selection): filled in by the AI assistant when it is ready and its
/// notice agreed to, else the template with the transcript under Discussion.
pub(crate) fn minutes(app: &mut WordApp, transcript: Option<String>) -> Result<Value, String> {
    let transcript = transcript.unwrap_or_else(|| app.session.selected_text());
    let ai = assist::available(&app.session) && app.session.prefs.assist_notice && !transcript.trim().is_empty();
    let out = request(app, "assist.mom", json!({"transcript": transcript, "useAi": ai}))?;
    if ai {
        app.status_long(tl!("The AI assistant is writing the meeting minutes…").to_string());
    } else if assist::available(&app.session) {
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
            if !app.session.prefs.assist_notice {
                // The notice comes first; the pane shows it.
                return Ok(json!({"pane": true, "notice": true}));
            }
            let mut params = json!({"action": op});
            if let Some(l) = p.get("language") {
                params["language"] = l.clone();
            }
            request(app, "assist.run", params)
        }
        "retry" => {
            let (id, params) = app.assistant.last_request.clone().ok_or("nothing to retry")?;
            app.run(id, params)
        }
        "minutes" => minutes(app, p.get("transcript").and_then(Value::as_str).map(str::to_string)),
        "status" => Ok(json!({"pane": app.assistant.pane, "provider": app.assistant.provider, "engine": assist::status_json(&app.session)})),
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
    Close,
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
    body(app, ui, first, &mut asks);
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
            Ask::Close => Ok(close_pane(app)),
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
        "ready" => return true,
        "starting" => tl!("Checking the AI assistant on the TuraOffice server…").to_string(),
        "no_key" => {
            tl!("No AI key is saved for your account. Add your Claude or OpenAI key on your TuraOffice account page, in the AI assistant section.")
                .to_string()
        }
        "assist_disabled" => tl!("The AI assistant is turned off for your account on the TuraOffice server.").to_string(),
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
        return;
    }
    let s = &app.session;
    if !s.prefs.assist_notice {
        let notice = match assist::status(s) {
            Some(Ok(st)) if !st.notice.trim().is_empty() => st.notice.clone(),
            _ => tl!("Text you send goes to the AI provider you choose, with your own key.").to_string(),
        };
        Section::fixed(tl!("Before you start")).show(ui, |ui, _| {
            Notice::new(Tone::Info, label(&notice)).layout(NoticeLayout::Inline).show(ui);
            Text::new(label(tl!("Medical or personal data in the text you send leaves this computer. Send only what your organisation allows.")))
                .show(ui);
            Row::new().wrap(true).show(ui, |ui, _| {
                if Button::new(label(tl!("Agree and Continue"))).id(first).show(ui).clicked() {
                    asks.push(Ask::Run("assist.acceptNotice", json!({})));
                }
                if Button::new(label(tl!("Not Now"))).show(ui).clicked() {
                    asks.push(Ask::Close);
                }
            });
        });
        return;
    }
    providers(app, ui, asks);
    let busy = assist::running(s);
    if busy {
        let name = provider_name(if app.assistant.provider.is_empty() { preferred(app) } else { &app.assistant.provider });
        Notice::new(Tone::Accent, label(&crate::i18n::fmt(tl!("Waiting for {provider}…"), &[("provider", name)])))
            .layout(NoticeLayout::Inline)
            .show(ui);
        if Button::new(label(tl!("Cancel"))).id(first).show(ui).clicked() {
            asks.push(Ask::Run("assist.cancel", json!({})));
        }
    }
    quick_actions(app, ui, busy, first, asks);
    ask_box(app, ui, busy, asks);
    result(app, ui, busy, asks);
    conversation(app, ui);
}

fn preferred(app: &WordApp) -> &str {
    match assist::status(&app.session) {
        Some(Ok(st)) => st.preferred.as_deref().unwrap_or(""),
        _ => "",
    }
}

/// The provider picker, when the person has keys for more than one.
fn providers(app: &WordApp, ui: &mut Ui, asks: &mut Vec<Ask>) {
    let usable = match assist::status(&app.session) {
        Some(Ok(st)) => st.usable(),
        _ => Vec::new(),
    };
    if usable.len() < 2 {
        return;
    }
    let mut entries =
        vec![Entry::new(String::new(), label(&crate::i18n::fmt(tl!("Preferred ({provider})"), &[("provider", provider_name(preferred(app)))])))];
    entries.extend(usable.iter().map(|p| Entry::new(p.clone(), label(provider_name(p)))));
    let mut picked = app.assistant.provider.clone();
    captioned(ui, tl!("Provider:"), |name, ui| Select::new(name, Bind::bound(&mut picked), &entries).show(ui));
    if picked != app.assistant.provider {
        asks.push(Ask::Run("ui.assist", json!({"action": "provider", "provider": picked})));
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

fn ask_box(app: &WordApp, ui: &mut Ui, busy: bool, asks: &mut Vec<Ask>) {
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
        Err(e) => {
            Notice::new(Tone::Neutral, label(crate::i18n::t(&e.to_string()))).layout(NoticeLayout::Inline).show(ui);
            Row::new().wrap(true).show(ui, |ui, _| {
                if e.code() == "no_key" && Button::new(label(tl!("Open My Account Page"))).show(ui).clicked() {
                    asks.push(Ask::OpenUrl(account_page(app)));
                }
                if Button::new(label(tl!("Retry"))).enabled(!busy && app.assistant.last_request.is_some()).show(ui).clicked() {
                    asks.push(Ask::Retry);
                }
            });
        }
    });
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
            if !pr.is_empty() && !turaword_account::assist::PROVIDERS.contains(&pr.as_str()) {
                return Some(Err("`provider`: claude or openai".into()));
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
