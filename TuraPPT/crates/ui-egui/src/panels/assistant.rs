//! The AI assistant pane (`docs/ai-assistant.md`): ask a question, quick actions on the selected
//! text (Improve, Paraphrase, Summarize, Translate), slide actions (draft a slide, speaker notes,
//! summaries), the answer with Replace / Insert / Copy / Retry, follow-up chat, the provider and
//! progress with Cancel. Every change to the presentation goes through engine commands
//! (`assist.*`, `slide.notes`, `mom.slides`).

use std::sync::Arc;

use craft::i18n::Word;
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Divider, Progress, Shade, Text};
use craft::ui::layout_components::Row;
use craft::ui::pickers::Select;
use craft::ui::text::TextField;
use serde_json::{Value, json};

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
}

impl Kind {
    fn of(params: &Value) -> Kind {
        match params.get("task").and_then(Value::as_str) {
            Some("draftSlide") => Kind::Slide,
            Some("speakerNotes") => Kind::Notes,
            Some("mom") => Kind::Minutes,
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
    /// A request waiting for the data notice to be confirmed.
    pub(crate) pending: Option<Value>,
    /// Why the last request didn't start or failed, in English (translated when shown).
    pub error: Option<String>,
    background: bool,
    asked: bool,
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

/// Opens the pane and starts `params` (`assist.run`'s), after the data notice when it hasn't
/// been confirmed yet. The ribbon, the context menu and the pane's buttons all come here.
pub(crate) fn start(app: &mut SlideApp, params: Value) {
    app.ui.pane = Some("assistant".into());
    app.assist_ui.error = None;
    if !app.session.prefs.assist_notice_accepted {
        app.assist_ui.pending = Some(params);
        return;
    }
    run_now(app, params);
}

fn run_now(app: &mut SlideApp, mut params: Value) {
    if params.get("action").and_then(Value::as_str) == Some("translate") && params.get("language").is_none() {
        let lang = if app.assist_ui.language.is_empty() { "en".to_string() } else { app.assist_ui.language.clone() };
        params["language"] = json!(lang);
    }
    app.assist_ui.kind = Kind::of(&params);
    app.assist_ui.last = Some(params.clone());
    app.assist_ui.error = None;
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
    if result["ok"].as_bool() == Some(true) {
        app.assist_ui.answer = result["text"].as_str().unwrap_or_default().to_string();
        app.assist_ui.error = None;
    } else {
        app.assist_ui.answer.clear();
        app.assist_ui.error = Some(result["error"]["message"].as_str().unwrap_or_default().to_string());
    }
}

/// Once per frame: requests run off the UI thread; their answers are taken here. The server is
/// asked once whether the assistant may be used, when the pane first shows.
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
    if !app.session.assist.wants_poll() {
        return;
    }
    if let Ok(v) = app.session.execute("assist.poll", &json!({})) {
        take_answer(app, &v["result"]);
    }
}

/// The message for an error the server or the engine gave, in the interface language.
fn error_text(message: &str) -> String {
    tl!(message).to_string()
}

pub(super) fn assistant(app: &mut SlideApp, ui: &mut Ui) {
    status_lines(app, ui);
    if app.assist_ui.pending.is_some() {
        notice(app, ui);
        return;
    }
    provider_picker(app, ui);
    ask_box(app, ui);
    Divider::horizontal().show(ui);
    quick_actions(app, ui);
    Divider::horizontal().show(ui);
    slide_actions(app, ui);
    Divider::horizontal().show(ui);
    answer(app, ui);
    chat(app, ui);
}

/// What the server said: turned off, no key, not reachable.
fn status_lines(app: &SlideApp, ui: &mut Ui) {
    if app.assist_ui.error.is_some() {
        // The request's own error says it below.
        return;
    }
    let st = app.session.assist.status();
    let line = match (st, app.session.assist.status_error()) {
        (Some(st), _) if !st.enabled => Some(tl!("The AI assistant is turned off for your account. Ask your administrator.").to_string()),
        (Some(st), _) if !st.has_key() => Some(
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
}

/// The data notice, confirmed once before the first request.
fn notice(app: &mut SlideApp, ui: &mut Ui) {
    let server_notice = app.session.assist.status().map(|s| s.notice.clone()).filter(|n| !n.trim().is_empty());
    Text::new(Word::plain(tl!("Before you use the AI assistant"))).show(ui);
    Text::new(Word::plain(tl!(
        "The text you choose is sent through the TuraOffice server to the AI provider you picked (Claude or OpenAI), with the key you saved on the TuraOffice website. Check your organisation's rules before sending confidential or patient data."
    )))
    .shade(Shade::Muted)
    .show(ui);
    if let Some(n) = server_notice {
        Text::new(n).shade(Shade::Muted).show(ui);
    }
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let ok = Button::new(Word::plain(tl!("Continue"))).show(ui).clicked();
        let cancel = Button::new(Word::plain(tl!("Cancel"))).show(ui).clicked();
        (ok, cancel)
    });
    let (ok, cancel) = row.settle(|_, v| *v).unwrap_or_default();
    if ok {
        run(app, "assist.acceptNotice", json!({}));
        if let Some(p) = app.assist_ui.pending.take() {
            run_now(app, p);
        }
    } else if cancel {
        app.assist_ui.pending = None;
    }
}

fn provider_picker(app: &mut SlideApp, ui: &mut Ui) {
    let entries = vec![
        Entry::new(String::new(), Word::plain(tl!("As chosen on the website"))),
        Entry::new("claude".to_string(), Word::plain("Claude")),
        Entry::new("openai".to_string(), Word::plain("ChatGPT (OpenAI)")),
    ];
    let current = app.session.prefs.assist_provider.clone();
    let picked = Select::new(Word::plain(tl!("AI provider")), Bind::given(current), &entries).show(ui).events.committed().cloned();
    if let Some(value) = picked {
        run(app, "assist.provider", json!({"value": value}));
    }
}

fn busy(app: &SlideApp) -> bool {
    app.session.assist.running().is_some()
}

fn ask_box(app: &mut SlideApp, ui: &mut Ui) {
    let hint = Word::plain(tl!("Ask a question, or describe a slide to draft"));
    TextField::new(hint, Bind::bound(&mut app.assist_ui.ask)).placeholder(hint).lines(3).sizing(Sizing::FillWidth).show(ui);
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
    if let Some(e) = app.assist_ui.error.clone() {
        Text::new(error_text(&e)).shade(Shade::Muted).show(ui);
        retry_button(app, ui);
        return;
    }
    if app.assist_ui.answer.is_empty() {
        return;
    }
    let label = Word::plain(tl!("Answer"));
    TextField::new(label, Bind::bound(&mut app.assist_ui.answer)).lines(8).wraps().sizing(Sizing::FillWidth).show(ui);
    answer_buttons(app, ui);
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
