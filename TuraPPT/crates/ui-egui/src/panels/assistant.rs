//! The AI assistant pane (`docs/ai-assistant.md`): the server's data notice to agree to first
//! (and Withdraw consent), the provider (the person's own ChatGPT plan, or an API key on the
//! account page when the administrator allows it), "Continue with ChatGPT" with the connected
//! account, its model and "Using ChatGPT plan · Manage usage", ask a question, quick actions on the
//! selected text (Improve, Paraphrase, Summarize, Translate), slide actions (draft a slide, speaker
//! notes, summaries), design with AI (slides from a prompt or outline, design ideas for the slide,
//! a bulleted text box rewritten as a diagram, all from our own layouts and icons), the answer with
//! Replace / Insert / Copy / Retry, follow-up chat and progress with Cancel. Every change goes through engine commands (`assist.*`, `slide.notes`, `mom.slides`).

use std::sync::Arc;

use craft::i18n::Word;
use craft::ui::buttons::Button;
use craft::ui::buttons::Link;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Divider, Progress, Shade, Text};
use craft::ui::layout_components::Row;
use craft::ui::pickers::Select;
use craft::ui::style::Variant;
use craft::ui::text::TextField;
use serde_json::{Value, json};
use turappt_account::assist::{CHATGPT, MANAGE_USAGE_URL, USAGE_LIMIT};

use super::{SlideApp, Ui, run};

/// What the answer of the running or last request is for: it decides the buttons under it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Text that replaces or goes after the selection.
    #[default]
    Text,
    /// A slide draft (`assist.draftSlide`).
    Slide,
    /// Speaker notes for the current slide (`slide.notes`).
    Notes,
    /// Minutes of meeting (`mom.slides`).
    Minutes,
    /// A plan of slides in JSON (`assist.buildSlides`).
    Deck,
    /// Design ideas for the current slide in JSON (`assist.designIdeas`).
    Ideas,
    /// A diagram for the selected text box in JSON (`assist.rewriteDiagram`).
    Diagram,
}

impl Kind {
    fn of(params: &Value) -> Kind {
        match params.get("task").and_then(Value::as_str) {
            Some("draftSlide") => Kind::Slide,
            Some("speakerNotes") => Kind::Notes,
            Some("mom") => Kind::Minutes,
            Some("generateSlides") => Kind::Deck,
            Some("designIdeas") => Kind::Ideas,
            Some("rewriteDiagram") => Kind::Diagram,
            _ => Kind::Text,
        }
    }
}

/// The pane's state in the window.
#[derive(Default)]
pub struct AssistUi {
    /// The question or slide prompt being typed.
    pub ask: String,
    /// The language Translate translates into.
    pub language: String,
    /// The answer as shown (it can be edited before it is put in).
    pub answer: String,
    /// The job whose answer [`AssistUi::answer`] holds.
    answered: u64,
    /// The kind of the last request started.
    pub(crate) kind: Kind,
    /// The last request's parameters, for Retry.
    last: Option<Value>,
    /// A request waiting for the server's status and the person's consent to the notice.
    pub(crate) pending: Option<Value>,
    /// Why the last request didn't start or failed, in English (translated when shown).
    pub error: Option<String>,
    /// The error's code when the answer gave one (`subscription_sharing_usage_limit_exceeded`…).
    pub error_kind: Option<String>,
    background: bool,
    asked: bool,
    /// The ChatGPT models were asked for once for this sign-in.
    models_asked: bool,
    /// The checked design ideas of the last Design ideas answer (`assist.designIdeas`).
    pub(crate) ideas: Vec<Value>,
    /// What the last Build slides or Apply left out, in English.
    pub(crate) note: Option<String>,
}

/// The languages Translate offers: (BCP-47 code, English name).
const LANGUAGES: [(&str, &str); 12] = [
    ("en", "English"),
    ("de", "German"),
    ("fr", "French"),
    ("es", "Spanish"),
    ("it", "Italian"),
    ("pt-BR", "Portuguese (Brazil)"),
    ("hi", "Hindi"),
    ("ja", "Japanese"),
    ("zh-Hans", "Chinese (Simplified)"),
    ("ko", "Korean"),
    ("nl", "Dutch"),
    ("pl", "Polish"),
];

/// The paraphrase modes: (action, label).
pub(crate) const PARAPHRASE: [(&str, &str); 6] =
    [("paraphrase", "Standard"), ("fluent", "Fluent"), ("formal", "Formal"), ("simple", "Simple"), ("shorten", "Shorten"), ("expand", "Expand")];

/// Opens the pane and starts `params` (`assist.run`'s) once the server's status is known and the
/// person agreed to its data notice. The ribbon, the context menu and the pane's buttons all come
/// here.
pub(crate) fn start(app: &mut SlideApp, params: Value) {
    app.ui.pane = Some("assistant".into());
    app.assist_ui.error = None;
    app.assist_ui.error_kind = None;
    if app.session.assist.status().is_some_and(|st| st.consented()) {
        run_now(app, params);
    } else {
        app.assist_ui.pending = Some(params);
    }
}

fn run_now(app: &mut SlideApp, mut params: Value) {
    if params.get("action").and_then(Value::as_str) == Some("translate") && params.get("language").is_none() {
        let lang = if app.assist_ui.language.is_empty() { "en".to_string() } else { app.assist_ui.language.clone() };
        params["language"] = json!(lang);
    }
    app.assist_ui.kind = Kind::of(&params);
    app.assist_ui.last = Some(params.clone());
    app.assist_ui.error = None;
    app.assist_ui.error_kind = None;
    match app.session.execute("assist.run", &params) {
        Ok(v) => take_answer(app, &v),
        Err(e) => app.assist_ui.error = Some(e.to_string()),
    }
}

/// Shows a finished result (`{job, ok, text}` or `{job, ok: false, error}`) once.
fn take_answer(app: &mut SlideApp, result: &Value) {
    let Some(job) = result.get("job").and_then(Value::as_u64) else { return };
    if job == app.assist_ui.answered {
        return;
    }
    app.assist_ui.answered = job;
    app.assist_ui.ideas.clear();
    app.assist_ui.note = None;
    if result["ok"].as_bool() == Some(true) {
        app.assist_ui.answer = result["text"].as_str().unwrap_or_default().to_string();
        app.assist_ui.error = None;
        app.assist_ui.error_kind = None;
        if app.assist_ui.kind == Kind::Ideas {
            match app.session.execute("assist.designIdeas", &json!({"text": app.assist_ui.answer})) {
                Ok(v) => app.assist_ui.ideas = v["ideas"].as_array().cloned().unwrap_or_default(),
                Err(e) => app.assist_ui.error = Some(e.to_string()),
            }
        }
    } else {
        app.assist_ui.answer.clear();
        let kind = result["error"]["kind"].as_str().unwrap_or_default().to_string();
        if kind == "consent_required" {
            // The notice shows again; the request goes once the person agrees.
            app.assist_ui.pending = app.assist_ui.last.clone();
        }
        if matches!(kind.as_str(), "assist_disabled" | "no_key" | "mode_not_allowed") {
            // The account's settings changed on the website: ask what is allowed now.
            let _ = app.session.execute("assist.status", &json!({"refresh": true}));
        }
        app.assist_ui.error = Some(result["error"]["message"].as_str().unwrap_or_default().to_string());
        app.assist_ui.error_kind = Some(kind);
    }
}

/// Once per frame: requests run off the UI thread; their answers are taken here. The server is
/// asked once whether the assistant may be used, when the pane first shows; a request waiting for
/// consent starts once the person agreed.
pub(crate) fn tick(app: &mut SlideApp, ctx: &egui::Context) {
    if !app.assist_ui.background {
        app.assist_ui.background = true;
        let wake = ctx.clone();
        app.session.assist.set_background(Some(Arc::new(move || wake.request_repaint())));
    }
    if app.ui.pane.as_deref() == Some("assistant") && !app.assist_ui.asked {
        app.assist_ui.asked = true;
        let _ = app.session.execute("assist.status", &json!({"refresh": true}));
    }
    if app.session.assist.wants_poll()
        && let Ok(v) = app.session.execute("assist.poll", &json!({}))
    {
        take_answer(app, &v["result"]);
    }
    let consented = app.session.assist.status().is_some_and(|st| st.consented());
    if consented
        && app.session.assist.running().is_none()
        && let Some(p) = app.assist_ui.pending.take()
    {
        run_now(app, p);
    }
    let plan = &app.session.assist.plan;
    if !plan.signed_in() {
        app.assist_ui.models_asked = false;
    } else if plan.plan_usage() && !app.assist_ui.models_asked && app.ui.pane.as_deref() == Some("assistant") {
        app.assist_ui.models_asked = true;
        let _ = app.session.execute("assist.models", &json!({"refresh": true}));
    }
}

/// The message for an error the server or the engine gave, in the interface language.
fn error_text(message: &str) -> String {
    tl!(message).to_string()
}

/// The provider requests go with now (`chatgpt`, `claude`, `openai`), if known.
fn choice(app: &SlideApp) -> Option<String> {
    app.session.assist.choice(&app.session.prefs.assist_provider)
}

pub(super) fn assistant(app: &mut SlideApp, ui: &mut Ui) {
    body(app, ui);
    // Use with Claude Desktop shows whatever state the assistant is in: its own gate says why not.
    #[cfg(not(target_arch = "wasm32"))]
    {
        Divider::horizontal().show(ui);
        crate::claude_desktop::section(app, ui);
    }
}

fn body(app: &mut SlideApp, ui: &mut Ui) {
    if !status_lines(app, ui) {
        return;
    }
    if app.session.assist.status().is_some_and(|st| !st.consented()) {
        consent_screen(app, ui);
        return;
    }
    if app.session.assist.status().is_none() {
        if let Some(e) = app.assist_ui.error.clone() {
            Text::new(error_text(&e)).shade(Shade::Muted).show(ui);
            retry_button(app, ui);
        } else if app.assist_ui.pending.is_some() {
            Text::new(Word::plain(tl!("Checking with the TuraOffice server…"))).shade(Shade::Muted).show(ui);
        }
        return;
    }
    if welcome(app, ui) {
        return;
    }
    provider_picker(app, ui);
    if choice(app).as_deref() == Some(CHATGPT) && !chatgpt_account(app, ui) {
        Divider::horizontal().show(ui);
        withdraw(app, ui);
        return;
    }
    ask_box(app, ui);
    Divider::horizontal().show(ui);
    quick_actions(app, ui);
    Divider::horizontal().show(ui);
    slide_actions(app, ui);
    Divider::horizontal().show(ui);
    answer(app, ui);
    chat(app, ui);
    // Below the answer, so an answer's buttons stay where they were.
    Divider::horizontal().show(ui);
    design_actions(app, ui);
    Divider::horizontal().show(ui);
    withdraw(app, ui);
}

/// What the server said: turned off, no key, not reachable. `false` when nothing else can be done.
fn status_lines(app: &SlideApp, ui: &mut Ui) -> bool {
    if app.session.assist.notice_changed() {
        Text::new(Word::plain(tl!("The notice has changed since it was shown. Read it again before agreeing."))).show(ui);
    }
    let st = app.session.assist.status();
    if let Some(st) = st.filter(|st| !st.enabled) {
        Text::new(Word::plain(tl!("The AI assistant is turned off by your administrator."))).show(ui);
        let why = match st.disabled_reason.as_deref() {
            Some("account") => Some(tl!("It is turned off for your account.")),
            Some("organisation") => Some(tl!("It is turned off for your organisation.")),
            Some("server") => Some(tl!("It is turned off on this TuraOffice server.")),
            Some("no_apps") => Some(tl!("Your account may not use the TuraOffice apps.")),
            _ => None,
        };
        if let Some(why) = why {
            Text::new(Word::plain(why)).shade(Shade::Muted).show(ui);
        }
        return false;
    }
    if app.assist_ui.error.is_some() {
        // The request's own error says it below.
        return true;
    }
    let key_choice = choice(app).is_some_and(|c| c != CHATGPT);
    let line = match (st, app.session.assist.status_error()) {
        (Some(st), _) if key_choice && !st.has_key() => Some(
            tl!(
                "Add your Claude or OpenAI key on the TuraOffice website (Account › AI assistant) to use the AI assistant. TuraPPT never stores keys."
            )
            .to_string(),
        ),
        (None, Some(e)) => Some(error_text(&e.to_string())),
        _ => None,
    };
    if let Some(line) = line {
        Text::new(line).shade(Shade::Muted).show(ui);
    }
    true
}

/// The server's data notice: nothing is sent until the person agrees.
fn consent_screen(app: &mut SlideApp, ui: &mut Ui) {
    let Some(st) = app.session.assist.status().cloned() else { return };
    Text::new(Word::plain(tl!("Before you use the AI assistant"))).show(ui);
    for para in st.notice_paragraphs() {
        Text::new(para.to_string()).shade(Shade::Muted).show(ui);
    }
    Text::new(tl!("Notice version {n}").replace("{n}", &st.notice_version.to_string())).shade(Shade::Muted).show(ui);
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let agree = Button::new(Word::plain(tl!("I agree"))).variant(Variant::PRIMARY).show(ui).clicked();
        let later = Button::new(Word::plain(tl!("Not now"))).show(ui).clicked();
        (agree, later)
    });
    let (agree, later) = row.settle(|_, v| *v).unwrap_or_default();
    if agree {
        if let Err(e) = app.session.execute("assist.consent", &json!({"accept": true})) {
            app.assist_ui.error = Some(e.to_string());
        }
    } else if later {
        app.assist_ui.pending = None;
        app.ui.pane = None;
    }
    if let Some(e) = app.assist_ui.error.clone() {
        Text::new(error_text(&e)).shade(Shade::Muted).show(ui);
    }
}

/// "Withdraw consent": the assistant stops until the person agrees again.
fn withdraw(app: &mut SlideApp, ui: &mut Ui) {
    let clicked = Button::new(Word::plain(tl!("Withdraw consent")))
        .variant(Variant::GHOST)
        .tooltip(craft::ui::contract::TooltipSpec::new(tl!(
            "The AI assistant stops until you agree to the notice again. Text already sent isn't recalled."
        )))
        .show(ui)
        .clicked();
    if clicked {
        app.assist_ui.answer.clear();
        if let Err(e) = app.session.execute("assist.consent", &json!({"accept": false})) {
            app.assist_ui.error = Some(e.to_string());
        }
    }
}

/// The one-time "You're using your ChatGPT plan" message after the first sign-in: it covers the
/// pane until dismissed. `true` while it shows.
fn welcome(app: &mut SlideApp, ui: &mut Ui) -> bool {
    let plan = &app.session.assist.plan;
    if app.session.prefs.assist_chatgpt_welcomed || !plan.plan_usage() || choice(app).as_deref() != Some(CHATGPT) {
        return false;
    }
    Text::new(Word::plain(tl!("You're using your ChatGPT plan"))).show(ui);
    Text::new(Word::plain(tl!(
        "AI requests you make in TuraPPT now use your ChatGPT plan. You can review and manage your usage in ChatGPT settings."
    )))
    .shade(Shade::Muted)
    .show(ui);
    if Button::new(Word::plain(tl!("Got it"))).variant(Variant::PRIMARY).show(ui).clicked() {
        run(app, "assist.dismissWelcome", json!({}));
    }
    true
}

fn provider_picker(app: &mut SlideApp, ui: &mut Ui) {
    let Some(st) = app.session.assist.status() else { return };
    let mut entries = Vec::new();
    if st.chatgpt_allowed() {
        entries.push(Entry::new(CHATGPT.to_string(), Word::plain(tl!("ChatGPT (your ChatGPT plan)"))));
    }
    for p in st.key_providers() {
        let label = match p.as_str() {
            "claude" => tl!("Claude (API key on your account page)"),
            _ => tl!("OpenAI (API key on your account page)"),
        };
        entries.push(Entry::new(p, Word::plain(label)));
    }
    if entries.is_empty() {
        Text::new(Word::plain(tl!("Your administrator allows no way of using the AI assistant yet."))).shade(Shade::Muted).show(ui);
        return;
    }
    let current = choice(app).or_else(|| st.preferred.clone().filter(|p| st.key_providers().contains(p))).unwrap_or_default();
    let picked = Select::new(Word::plain(tl!("AI provider")), Bind::given(current), &entries).show(ui).events.committed().cloned();
    if let Some(value) = picked {
        run(app, "assist.provider", json!({"value": value}));
    }
}

/// The ChatGPT sign-in: "Continue with ChatGPT", or the connected account with Disconnect and the
/// model. `true` when requests can go.
fn chatgpt_account(app: &mut SlideApp, ui: &mut Ui) -> bool {
    let plan = &app.session.assist.plan;
    if plan.signed_in() && plan.plan_usage() {
        connected(app, ui);
        return true;
    }
    Text::new(Word::plain(tl!("Use your ChatGPT plan"))).show(ui);
    Text::new(Word::plain(tl!(
        "Complete AI requests in TuraPPT with the usage included in your ChatGPT plan (Go, Plus, Pro or Business). This is separate from your TuraOffice account, and your ChatGPT sign-in stays on this computer."
    )))
    .shade(Shade::Muted)
    .show(ui);
    let available = plan.available();
    let waiting = plan.signing_in();
    let continue_clicked =
        Button::new(Word::plain(tl!("Continue with ChatGPT"))).variant(Variant::PRIMARY).enabled(available && !waiting).show(ui).clicked();
    if !available {
        let why = if cfg!(target_arch = "wasm32") {
            tl!("Signing in with ChatGPT works only in the TuraPPT desktop app: OpenAI requires partner approval for web apps.")
        } else {
            tl!("Signing in with ChatGPT works only in the TuraPPT desktop app.")
        };
        Text::new(Word::plain(why)).shade(Shade::Muted).show(ui);
    }
    if waiting {
        Text::new(Word::plain(tl!("Waiting for the browser…"))).show(ui);
        if Button::new(Word::plain(tl!("Cancel"))).show(ui).clicked() {
            run(app, "assist.signInCancel", json!({}));
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    let plan = &app.session.assist.plan;
    let (signed_in, unconfirmed) = (plan.signed_in(), plan.signed_out_revoked() == Some(false));
    let plan_error = plan.error().map(ToString::to_string);
    let mut disconnect = false;
    if signed_in {
        // Signed in, but the grant doesn't include plan usage.
        Text::new(Word::plain(tl!(
            "You're signed in, but using your ChatGPT plan in this app wasn't allowed. Continue with ChatGPT again and allow it."
        )))
        .shade(Shade::Muted)
        .show(ui);
        disconnect = Button::new(Word::plain(tl!("Disconnect"))).show(ui).clicked();
    } else if let Some(e) = plan_error {
        Text::new(error_text(&e)).shade(Shade::Muted).show(ui);
    }
    if unconfirmed {
        Text::new(Word::plain(tl!(
            "Disconnected on this computer, but ChatGPT didn't confirm the sign-out. You can disconnect TuraPPT in ChatGPT's settings."
        )))
        .shade(Shade::Muted)
        .show(ui);
    }
    if disconnect {
        run(app, "assist.signOut", json!({}));
    }
    if continue_clicked {
        run(app, "assist.signIn", json!({}));
    }
    false
}

/// "Connected to ChatGPT as …", Disconnect and the model picker.
fn connected(app: &mut SlideApp, ui: &mut Ui) {
    let plan = &app.session.assist.plan;
    let email = plan.email().filter(|e| !e.is_empty()).unwrap_or_else(|| tl!("your account").to_string());
    let line = tl!("Connected to ChatGPT as {email}").replace("{email}", &email);
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        Text::new(line.clone()).show(ui);
        Button::new(Word::plain(tl!("Disconnect"))).variant(Variant::GHOST).show(ui).clicked()
    });
    if row.settle(|_, v| *v).unwrap_or_default() {
        run(app, "assist.signOut", json!({}));
        return;
    }
    let models = app.session.assist.plan.model_entries();
    if models.is_empty() {
        return;
    }
    let entries: Vec<_> = models.iter().map(|(slug, name)| Entry::new(slug.clone(), name.clone())).collect();
    let current = app.session.assist.plan.model(&app.session.prefs.assist_model).unwrap_or_default();
    if let Some(m) = Select::new(Word::plain(tl!("Model")), Bind::given(current), &entries).show(ui).events.committed().cloned() {
        run(app, "assist.setModel", json!({"model": m}));
    }
}

/// "Using ChatGPT plan · Manage usage", near the prompt box while the plan is in use.
fn using_plan(app: &mut SlideApp, ui: &mut Ui) {
    if choice(app).as_deref() != Some(CHATGPT) || !app.session.assist.plan.plan_usage() {
        return;
    }
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        Text::new(Word::plain(tl!("Using ChatGPT plan"))).shade(Shade::Muted).show(ui);
        Link::new(Word::plain(tl!("Manage usage"))).show(ui).clicked()
    });
    if row.settle(|_, v| *v).unwrap_or_default() {
        app.open_url(MANAGE_USAGE_URL);
    }
}

fn busy(app: &SlideApp) -> bool {
    app.session.assist.running().is_some()
}

fn ask_box(app: &mut SlideApp, ui: &mut Ui) {
    let hint = Word::plain(tl!("Ask a question, or describe a slide to draft"));
    TextField::new(hint, Bind::bound(&mut app.assist_ui.ask)).placeholder(hint).lines(3).sizing(Sizing::FillWidth).show(ui);
    using_plan(app, ui);
    let idle = !busy(app);
    let has_text = !app.assist_ui.ask.trim().is_empty();
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let ask = Button::new(Word::plain(tl!("Ask"))).enabled(idle && has_text).show(ui).clicked();
        let new_chat = Button::new(Word::plain(tl!("New chat"))).enabled(!app.session.assist.chat().is_empty()).show(ui).clicked();
        (ask, new_chat)
    });
    let (ask, new_chat) = row.settle(|_, v| *v).unwrap_or_default();
    if ask {
        let q = app.assist_ui.ask.trim().to_string();
        start(app, json!({"action": "ask", "instruction": q, "followUp": true}));
    }
    if new_chat {
        run(app, "assist.clearChat", json!({}));
    }
}

fn quick_actions(app: &mut SlideApp, ui: &mut Ui) {
    Text::new(Word::plain(tl!("Selected text"))).show(ui);
    let idle = !busy(app);
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let mut chosen = None;
        for (action, label) in [("improve", "Improve"), ("summarize", "Summarize"), ("translate", "Translate")] {
            if Button::new(Word::plain(tl!(label))).enabled(idle).show(ui).clicked() {
                chosen = Some(action);
            }
        }
        chosen
    });
    let mut chosen = row.settle(|_, v| *v).flatten();
    let entries: Vec<_> = LANGUAGES.iter().map(|(code, name)| Entry::new((*code).to_string(), Word::plain(tl!(name)))).collect();
    let lang = if app.assist_ui.language.is_empty() { "en".to_string() } else { app.assist_ui.language.clone() };
    if let Some(l) = Select::new(Word::plain(tl!("Translate into")), Bind::given(lang), &entries).show(ui).events.committed().cloned() {
        app.assist_ui.language = l;
    }
    Text::new(Word::plain(tl!("Paraphrase"))).show(ui);
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let mut chosen = None;
        for (action, label) in PARAPHRASE {
            if Button::new(Word::plain(tl!(label))).enabled(idle).show(ui).clicked() {
                chosen = Some(action);
            }
        }
        chosen
    });
    chosen = chosen.or(row.settle(|_, v| *v).flatten());
    if let Some(action) = chosen {
        start(app, json!({"action": action}));
    }
}

fn slide_actions(app: &mut SlideApp, ui: &mut Ui) {
    Text::new(Word::plain(tl!("Slides"))).show(ui);
    let idle = !busy(app);
    let prompt = app.assist_ui.ask.trim().to_string();
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let mut chosen = None;
        let draft = Button::new(Word::plain(tl!("Draft slide from prompt")))
            .enabled(idle && !prompt.is_empty())
            .tooltip(craft::ui::contract::TooltipSpec::new(tl!("Type what the slide is about in the box above")))
            .show(ui)
            .clicked();
        if draft {
            chosen = Some("draftSlide");
        }
        for (task, label) in
            [("speakerNotes", "Speaker notes from slide"), ("summarizeSlide", "Summarize slide"), ("summarizeDeck", "Summarize presentation")]
        {
            if Button::new(Word::plain(tl!(label))).enabled(idle).show(ui).clicked() {
                chosen = Some(task);
            }
        }
        chosen
    });
    match row.settle(|_, v| *v).flatten() {
        Some("draftSlide") => start(app, json!({"task": "draftSlide", "instruction": prompt})),
        Some(task) => start(app, json!({"task": task})),
        None => {}
    }
}

/// AI design: slides from the prompt (or an outline typed or pasted in it), design ideas for the
/// current slide, and the selected bulleted text box as a diagram. The model chooses among our own
/// diagram layouts and icons; what it answers is checked and built with our commands.
fn design_actions(app: &mut SlideApp, ui: &mut Ui) {
    Text::new(Word::plain(tl!("Design with AI"))).show(ui);
    let idle = !busy(app);
    let prompt = app.assist_ui.ask.trim().to_string();
    let has_slide = app.session.active().is_some_and(|st| !st.doc.slides.is_empty());
    let has_text = turappt_engine::cmd::assist_design::has_text_shape(&app.session).is_ok();
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let mut chosen = None;
        if Button::new(Word::plain(tl!("Generate slides from prompt")))
            .enabled(idle && !prompt.is_empty())
            .tooltip(craft::ui::contract::TooltipSpec::new(tl!("Type a topic or paste an outline in the box above")))
            .show(ui)
            .clicked()
        {
            chosen = Some("generateSlides");
        }
        if Button::new(Word::plain(tl!("Design ideas for this slide"))).enabled(idle && has_slide).show(ui).clicked() {
            chosen = Some("designIdeas");
        }
        if Button::new(Word::plain(tl!("Rewrite as diagram")))
            .enabled(idle && has_text)
            .tooltip(craft::ui::contract::TooltipSpec::new(tl!("Select a text box with bullets first")))
            .show(ui)
            .clicked()
        {
            chosen = Some("rewriteDiagram");
        }
        chosen
    });
    match row.settle(|_, v| *v).flatten() {
        Some("generateSlides") => start(app, json!({"task": "generateSlides", "instruction": prompt})),
        Some(task) => start(app, json!({"task": task})),
        None => {}
    }
}

/// The slides an answer plans, by title, for the person to look at before building them.
fn planned_titles(answer: &str) -> Vec<String> {
    let Some(v) = turappt_engine::cmd::assist_design::json_in(answer) else { return vec![] };
    v["slides"].as_array().into_iter().flatten().filter_map(|s| s["title"].as_str()).map(str::to_string).collect()
}

/// Design ideas, each with Apply.
fn ideas_list(app: &mut SlideApp, ui: &mut Ui) {
    let ideas = app.assist_ui.ideas.clone();
    let mut chosen = None;
    for (k, idea) in ideas.iter().enumerate() {
        let label = idea["label"].as_str().unwrap_or_default().to_string();
        let mut row = Row::new().wrap(true).show(ui, |ui, _| {
            Text::new(format!("{}. {label}", k + 1)).show(ui);
            Button::new(Word::plain(tl!("Apply"))).show(ui).clicked()
        });
        if row.settle(|_, v| *v).unwrap_or_default() {
            chosen = Some(idea.clone());
        }
    }
    if let Some(idea) = chosen
        && let Err(e) = app.run("assist.applyDesignIdea", json!({"idea": idea}))
    {
        app.assist_ui.note = Some(e);
    }
}

/// Progress and Cancel while a request runs; else the answer and what can be done with it.
fn answer(app: &mut SlideApp, ui: &mut Ui) {
    if busy(app) {
        Text::new(Word::plain(tl!("The AI assistant is working…"))).show(ui);
        Progress::indeterminate().show(ui);
        if Button::new(Word::plain(tl!("Cancel"))).show(ui).clicked() {
            run(app, "assist.cancel", json!({}));
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        return;
    }
    if app.assist_ui.error_kind.as_deref() == Some(USAGE_LIMIT) {
        usage_limit(app, ui);
        return;
    }
    if let Some(e) = app.assist_ui.error.clone() {
        Text::new(error_text(&e)).shade(Shade::Muted).show(ui);
        retry_button(app, ui);
        return;
    }
    if app.assist_ui.answer.is_empty() {
        return;
    }
    if let Some(note) = app.assist_ui.note.clone() {
        Text::new(error_text(&note)).shade(Shade::Muted).show(ui);
    }
    match app.assist_ui.kind {
        Kind::Ideas => {
            Text::new(Word::plain(tl!("Design ideas"))).show(ui);
            ideas_list(app, ui);
            answer_buttons(app, ui);
            return;
        }
        Kind::Deck => {
            let titles = planned_titles(&app.assist_ui.answer);
            if !titles.is_empty() {
                Text::new(format!("{} {}", titles.len(), tl!("slides planned:"))).show(ui);
                for t in titles.iter().take(30) {
                    Text::new(format!("• {t}")).shade(Shade::Muted).show(ui);
                }
            }
        }
        _ => {}
    }
    let label = Word::plain(tl!("Answer"));
    TextField::new(label, Bind::bound(&mut app.assist_ui.answer)).lines(8).wraps().sizing(Sizing::FillWidth).show(ui);
    answer_buttons(app, ui);
}

/// ChatGPT's usage limit: "Manage usage" first, then Retry.
fn usage_limit(app: &mut SlideApp, ui: &mut Ui) {
    Text::new(Word::plain(tl!("ChatGPT: Usage limit reached"))).show(ui);
    Text::new(Word::plain(tl!("Review your ChatGPT plan or this app's limit in ChatGPT settings."))).shade(Shade::Muted).show(ui);
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let manage = Button::new(Word::plain(tl!("Manage usage"))).variant(Variant::PRIMARY).show(ui).clicked();
        let retry = Button::new(Word::plain(tl!("Retry"))).show(ui).clicked();
        (manage, retry)
    });
    let (manage, retry) = row.settle(|_, v| *v).unwrap_or_default();
    if manage {
        app.open_url(MANAGE_USAGE_URL);
    }
    if retry && let Some(last) = app.assist_ui.last.clone() {
        run_now(app, last);
    }
}

fn retry_button(app: &mut SlideApp, ui: &mut Ui) {
    if let Some(last) = app.assist_ui.last.clone()
        && Button::new(Word::plain(tl!("Retry"))).show(ui).clicked()
    {
        run_now(app, last);
    }
}

/// What a button under the answer does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    Replace,
    Insert,
    Slide,
    Notes,
    Minutes,
    Build,
    Diagram,
    Copy,
    Retry,
}

fn answer_buttons(app: &mut SlideApp, ui: &mut Ui) {
    let kind = app.assist_ui.kind;
    let buttons: &[(Use, &str)] = match kind {
        Kind::Text => &[(Use::Replace, "Replace"), (Use::Insert, "Insert"), (Use::Copy, "Copy"), (Use::Retry, "Retry")],
        Kind::Slide => &[(Use::Slide, "Add slide"), (Use::Copy, "Copy"), (Use::Retry, "Retry")],
        Kind::Notes => &[(Use::Notes, "Put in speaker notes"), (Use::Copy, "Copy"), (Use::Retry, "Retry")],
        Kind::Minutes => &[(Use::Minutes, "Make slides"), (Use::Copy, "Copy"), (Use::Retry, "Retry")],
        Kind::Deck => &[(Use::Build, "Build slides"), (Use::Copy, "Copy"), (Use::Retry, "Retry")],
        Kind::Ideas => &[(Use::Retry, "More ideas")],
        Kind::Diagram => &[(Use::Diagram, "Make diagram"), (Use::Copy, "Copy"), (Use::Retry, "Retry")],
    };
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let mut chosen = None;
        for (u, label) in buttons {
            if Button::new(Word::plain(tl!(label))).show(ui).clicked() {
                chosen = Some(*u);
            }
        }
        chosen
    });
    let Some(chosen) = row.settle(|_, v| *v).flatten() else { return };
    let text = app.assist_ui.answer.clone();
    match chosen {
        Use::Replace => run(app, "assist.replace", json!({"text": text})),
        Use::Insert => run(app, "assist.insert", json!({"text": text})),
        Use::Slide => run(app, "assist.draftSlide", json!({"text": text})),
        Use::Notes => run(app, "slide.notes", json!({"text": text})),
        Use::Minutes => {
            let (title, date) = (app.minutes_ui.title.trim().to_string(), app.minutes_ui.date.trim().to_string());
            run(app, "mom.slides", json!({"text": text, "title": title, "date": date}));
        }
        Use::Build => match app.run("assist.buildSlides", json!({"text": text})) {
            Ok(v) => {
                let dropped: Vec<&str> = v["dropped"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                app.assist_ui.note = (!dropped.is_empty()).then(|| format!("{} {}", tl!("Left out (not in our sets):"), dropped.join(", ")));
            }
            Err(e) => app.assist_ui.note = Some(e),
        },
        Use::Diagram => {
            if let Err(e) = app.run("assist.rewriteDiagram", json!({"text": text})) {
                app.assist_ui.note = Some(e);
            }
        }
        Use::Copy => ui.ctx().copy_text(text),
        Use::Retry => {
            if let Some(last) = app.assist_ui.last.clone() {
                run_now(app, last);
            }
        }
    }
}

fn chat(app: &SlideApp, ui: &mut Ui) {
    let turns = app.session.assist.chat();
    if turns.len() <= 2 {
        return;
    }
    Divider::horizontal().show(ui);
    Text::new(Word::plain(tl!("Conversation"))).show(ui);
    // The last answer is shown above; the earlier turns here.
    for turn in &turns[..turns.len() - 1] {
        let who = if turn.role == "user" { tl!("You") } else { tl!("Assistant") };
        let shade = if turn.role == "user" { Shade::Muted } else { Shade::Normal };
        Text::new(format!("{who}: {}", turn.content)).shade(shade).show(ui);
    }
}
