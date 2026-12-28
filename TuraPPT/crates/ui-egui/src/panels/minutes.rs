//! The Meeting Minutes pane (`docs/meeting-minutes.md`): transcribe a recording with the built-in
//! recogniser (desktop), keep or paste the transcript, and make minutes-of-meeting slides from
//! it, with the AI assistant (`assist.run {task: "mom"}`, then `mom.slides`) or without it
//! (`mom.slides {parse: false}`: the template with the transcript in the notes).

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

/// The pane's state in the window.
#[derive(Default)]
pub struct MinutesUi {
    /// The transcript or notes the minutes are made from.
    pub transcript: String,
    pub title: String,
    pub date: String,
    /// The language the recording is in (`auto`: detected).
    pub language: String,
    /// The last transcription's error, in English.
    pub error: Option<String>,
    /// The finished transcription already taken (so it is taken once).
    taken: Option<String>,
    background: bool,
    status: Option<Value>,
    status_at: f64,
}

/// Once per frame: transcriptions and model downloads run off the UI thread; their progress is
/// read here while the pane shows.
pub(crate) fn tick(app: &mut SlideApp, ctx: &egui::Context) {
    if !app.minutes_ui.background {
        app.minutes_ui.background = true;
        let wake = ctx.clone();
        app.session.speech.set_background(Some(Arc::new(move || wake.request_repaint())));
    }
    if app.ui.pane.as_deref() != Some("minutes") {
        return;
    }
    let now = craft::platform::clock::monotonic_ms();
    let busy = app.session.speech.busy();
    if app.minutes_ui.status.is_none() || busy || now - app.minutes_ui.status_at > 2000.0 {
        app.minutes_ui.status = app.session.execute("speech.status", &json!({})).ok();
        app.minutes_ui.status_at = now;
    }
    if busy {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    if let Ok(p) = app.session.execute("speech.progress", &json!({})) {
        take_transcript(app, &p);
    }
}

/// Takes a finished transcription's text (or its error) once.
fn take_transcript(app: &mut SlideApp, p: &Value) {
    if p["done"].as_bool() != Some(true) {
        return;
    }
    let key = p.to_string();
    if app.minutes_ui.taken.as_deref() == Some(key.as_str()) {
        return;
    }
    app.minutes_ui.taken = Some(key);
    if let Some(e) = p["error"].as_str() {
        app.minutes_ui.error = Some(e.to_string());
        return;
    }
    if p["cancelled"].as_bool() == Some(true) {
        return;
    }
    let text = p["timestamped"].as_str().or_else(|| p["text"].as_str()).unwrap_or_default();
    if !text.trim().is_empty() {
        app.minutes_ui.transcript = text.to_string();
        app.minutes_ui.error = None;
    }
}

pub(super) fn minutes(app: &mut SlideApp, ui: &mut Ui) {
    recording(app, ui);
    Divider::horizontal().show(ui);
    let hint = Word::plain(tl!("Transcript or meeting notes"));
    TextField::new(hint, Bind::bound(&mut app.minutes_ui.transcript)).placeholder(hint).lines(10).wraps().sizing(Sizing::FillWidth).show(ui);
    let title = Word::plain(tl!("Meeting title (optional)"));
    TextField::new(title, Bind::bound(&mut app.minutes_ui.title)).placeholder(title).sizing(Sizing::FillWidth).show(ui);
    let date = Word::plain(tl!("Date (optional)"));
    TextField::new(date, Bind::bound(&mut app.minutes_ui.date)).placeholder(date).sizing(Sizing::FillWidth).show(ui);
    make_buttons(app, ui);
}

/// The recogniser's part: the model, the language, Transcribe recording… and its progress.
fn recording(app: &mut SlideApp, ui: &mut Ui) {
    let status = app.minutes_ui.status.clone().unwrap_or(Value::Null);
    if cfg!(target_arch = "wasm32") || status["available"].as_bool() == Some(false) {
        Text::new(Word::plain(tl!(
            "Transcription isn't available in the browser: use the desktop app. Paste a transcript below, or select text on a slide, to make minutes with the AI assistant."
        )))
        .shade(Shade::Muted)
        .show(ui);
        return;
    }
    if status["transcribing"].as_bool() == Some(true) || status["downloading"].as_bool() == Some(true) {
        progress(app, ui, &status);
        return;
    }
    if status.is_object() && status["installed"].is_null() {
        model_offer(app, ui, &status);
        return;
    }
    language_picker(app, ui, &status);
    if Button::new(Word::plain(tl!("Transcribe recording…"))).show(ui).clicked() {
        let language = if app.minutes_ui.language.is_empty() { "auto".to_string() } else { app.minutes_ui.language.clone() };
        app.minutes_ui.error = None;
        app.pick_and_run("audio", "speech.transcribe", json!({"language": language}));
    }
    if let Some(e) = app.minutes_ui.error.clone() {
        Text::new(tl!(&e).to_string()).shade(Shade::Muted).show(ui);
    }
}

fn progress(app: &mut SlideApp, ui: &mut Ui, status: &Value) {
    let downloading = status["downloading"].as_bool() == Some(true);
    let label = if downloading { tl!("Downloading the speech model…") } else { tl!("Transcribing…") };
    Text::new(Word::plain(label)).show(ui);
    let fraction = if downloading {
        let d = &status["download"];
        let total = d["total"].as_f64().unwrap_or(0.0);
        if total > 0.0 { (d["done"].as_f64().unwrap_or(0.0) / total) as f32 } else { 0.0 }
    } else {
        status["progress"].as_f64().unwrap_or(0.0) as f32
    };
    Progress::new(fraction).show(ui);
    if Button::new(Word::plain(tl!("Cancel"))).show(ui).clicked() {
        run(app, "speech.cancel", json!({}));
    }
}

/// The model isn't downloaded: its size and licence, and Download.
fn model_offer(app: &mut SlideApp, ui: &mut Ui, status: &Value) {
    let default = status["defaultModel"].as_str().unwrap_or("base").to_string();
    let model =
        status["models"].as_array().and_then(|m| m.iter().find(|m| m["id"].as_str() == Some(default.as_str()))).cloned().unwrap_or(Value::Null);
    let size = model["sizeText"].as_str().unwrap_or_default().to_string();
    let licence = model["licence"].as_str().unwrap_or_default().to_string();
    let text = crate::i18n::fmt(
        tl!(
            "Transcription runs on this computer with a speech model that isn't installed yet. Downloading it fetches {size} ({licence} licence); recordings never leave the computer."
        ),
        &[("size", size.as_str()), ("licence", licence.as_str())],
    );
    Text::new(text).shade(Shade::Muted).show(ui);
    if let Some(e) = status["downloadError"].as_str() {
        Text::new(tl!(e).to_string()).shade(Shade::Muted).show(ui);
    }
    if Button::new(Word::plain(tl!("Download speech model"))).show(ui).clicked() {
        run(app, "speech.model", json!({"action": "download", "model": default, "accept": true}));
        app.minutes_ui.status = None;
    }
}

fn language_picker(app: &mut SlideApp, ui: &mut Ui, status: &Value) {
    let mut entries = vec![Entry::new("auto".to_string(), Word::plain(tl!("Detect the language")))];
    for l in status["languages"].as_array().into_iter().flatten() {
        if let (Some(code), Some(name)) = (l["code"].as_str(), l["name"].as_str()) {
            entries.push(Entry::new(code.to_string(), tl!(name).to_string()));
        }
    }
    let current = if app.minutes_ui.language.is_empty() { "auto".to_string() } else { app.minutes_ui.language.clone() };
    if let Some(l) = Select::new(Word::plain(tl!("Language of the recording")), Bind::given(current), &entries).show(ui).events.committed().cloned() {
        app.minutes_ui.language = l;
    }
}

fn make_buttons(app: &mut SlideApp, ui: &mut Ui) {
    let has_text = !app.minutes_ui.transcript.trim().is_empty();
    let has_selection = app.session.active().and_then(turappt_engine::assist::selected_text).is_some();
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let ai = Button::new(Word::plain(tl!("Minutes of meeting (AI)"))).enabled(has_text || has_selection).show(ui).clicked();
        let plain = Button::new(Word::plain(tl!("Minutes template with transcript"))).enabled(has_text).show(ui).clicked();
        (ai, plain)
    });
    let (ai, plain) = row.settle(|_, v| *v).unwrap_or_default();
    let m = &app.minutes_ui;
    let (text, title, date) = (m.transcript.trim().to_string(), m.title.trim().to_string(), m.date.trim().to_string());
    if ai {
        let mut params = json!({"task": "mom"});
        if !text.is_empty() {
            params["text"] = json!(text);
        }
        let mut extra = Vec::new();
        if !title.is_empty() {
            extra.push(format!("The meeting is called \"{title}\"."));
        }
        if !date.is_empty() {
            extra.push(format!("It took place on {date}."));
        }
        if !extra.is_empty() {
            params["instruction"] = json!(extra.join(" "));
        }
        super::assistant::start(app, params);
    }
    if plain {
        run(app, "mom.slides", json!({"text": text, "parse": false, "title": title, "date": date}));
    }
}
