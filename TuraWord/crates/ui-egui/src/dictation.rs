//! Home › Voice › Dictate in the window.
//!
//! - Live dictation (macOS and Windows): the microphone is heard on threads of their own
//!   (`turaword_speech::mic`); each utterance, cut at a pause, is transcribed by the built-in recogniser and typed
//!   at the caret with `tools.dictate {"text": …}`, one Undo step each. The status bar and a live region say when
//!   it is listening and when it stops.
//! - A recording: a WAV file picked in the Dictate pane is transcribed on a thread of its own, by the built-in
//!   recogniser when its model is downloaded, else by a speech add-in.
//! - The speech model: downloaded on a thread of its own after the person agrees, with progress and Cancel.
//!
//! The Dictate pane ([`crate::dictate_pane`]) is a task pane beside the page, so what is typed stays in sight. Every
//! button of it runs `ui.dictate` ([`command`]), so the control channel can do what the pane does.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use turaword_engine::addins::{self, SPEECH};
#[cfg(not(target_arch = "wasm32"))]
use turaword_engine::cmd::dictate::builtin_language;
use turaword_engine::cmd::dictate::{MAX_WAV, builtin, read_wav, transcribe};

use crate::WordApp;
use crate::dialogs::addins::Job;

/// Whether this build can listen to the microphone.
pub(crate) const MICROPHONE: bool = cfg!(any(target_os = "macos", windows));

/// A model download in progress.
pub(crate) struct Download {
    pub(crate) model: &'static turaword_speech::ModelInfo,
    /// Bytes done and in all.
    pub(crate) progress: Arc<Mutex<(u64, u64)>>,
    #[cfg(not(target_arch = "wasm32"))]
    cancel: turaword_speech::store::Cancel,
    job: Job<()>,
}

impl Download {
    /// How far it has got, 0..1.
    pub(crate) fn fraction(&self) -> f32 {
        let (done, total) = *self.progress.lock().unwrap_or_else(PoisonError::into_inner);
        if total == 0 { 0.0 } else { (done as f64 / total as f64) as f32 }
    }
}

/// A recording being transcribed window by window, with its progress and a way to stop it.
pub(crate) struct Transcription {
    job: Job<Value>,
    /// Windows done and in all.
    pub(crate) progress: Arc<Mutex<(usize, usize)>>,
    cancel: Arc<AtomicBool>,
}

impl Transcription {
    /// How far it has got, 0..1.
    pub(crate) fn fraction(&self) -> f32 {
        let (done, total) = *self.progress.lock().unwrap_or_else(PoisonError::into_inner);
        if total == 0 { 0.0 } else { done as f32 / total as f32 }
    }
}

/// What a cancelled transcription answers.
const CANCELLED: &str = "cancelled";

/// Dictation's state in the window.
pub(crate) struct Dictation {
    /// A recording being transcribed.
    job: Job<String>,
    /// The document the words go in.
    document: u64,
    /// The language picked in the pane: `editing`, `auto` or a Whisper code.
    pub(crate) language: String,
    /// The model picked in the pane.
    pub(crate) model: &'static str,
    pub(crate) download: Option<Download>,
    /// What the pane says about the last thing that went wrong or finished.
    pub(crate) message: Option<String>,
    /// The Dictate pane is shown.
    pub(crate) pane: bool,
    /// The pane's first control takes the keyboard when it is next drawn (the pane was opened from the keys).
    pub(crate) focus_pane: bool,
    /// The pane asks the person's yes to download the speech model.
    pub(crate) confirming: bool,
    /// The last phrase typed from speech.
    pub(crate) last: Option<String>,
    /// Whether someone is speaking now.
    pub(crate) hearing: bool,
    /// Utterances sent for transcription and not yet typed.
    pub(crate) pending: usize,
    #[cfg(any(target_os = "macos", windows))]
    listener: Option<turaword_speech::mic::Listener>,
    /// A whole recording being transcribed (Transcribe Recording…).
    pub(crate) transcription: Option<Transcription>,
    /// Each paragraph of a transcript starts with its time in the recording.
    pub(crate) timestamps: bool,
    /// The last transcript put in the document, for Minutes of Meeting.
    pub(crate) transcript: Option<String>,
    /// A meeting being recorded from the microphone.
    #[cfg(any(target_os = "macos", windows))]
    recorder: Option<turaword_speech::mic::Recorder>,
    /// The last recording saved, offered to transcribe.
    pub(crate) recording: Option<String>,
}

impl Default for Dictation {
    fn default() -> Self {
        Self {
            job: Job::default(),
            document: 0,
            language: "editing".into(),
            model: turaword_speech::DEFAULT_MODEL,
            download: None,
            message: None,
            pane: false,
            focus_pane: false,
            confirming: false,
            last: None,
            hearing: false,
            pending: 0,
            #[cfg(any(target_os = "macos", windows))]
            listener: None,
            transcription: None,
            timestamps: false,
            transcript: None,
            #[cfg(any(target_os = "macos", windows))]
            recorder: None,
            recording: None,
        }
    }
}

impl Dictation {
    /// Whether a recording is being transcribed.
    pub(crate) fn running(&self) -> bool {
        self.job.running() || self.transcription.is_some()
    }

    /// Whether a meeting is being recorded.
    pub(crate) fn recording_meeting(&self) -> bool {
        #[cfg(any(target_os = "macos", windows))]
        {
            self.recorder.as_ref().is_some_and(|r| !r.stopping())
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            false
        }
    }

    /// How long the meeting being recorded is so far, seconds.
    pub(crate) fn recorded_seconds(&self) -> f64 {
        #[cfg(any(target_os = "macos", windows))]
        {
            self.recorder.as_ref().map_or(0.0, |r| r.seconds())
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            0.0
        }
    }

    /// Whether the microphone is open.
    pub(crate) fn listening(&self) -> bool {
        #[cfg(any(target_os = "macos", windows))]
        {
            self.listener.as_ref().is_some_and(|l| !l.stopping())
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            false
        }
    }

    /// Whether the microphone has been closed but what was said is still being transcribed.
    pub(crate) fn finishing(&self) -> bool {
        #[cfg(any(target_os = "macos", windows))]
        {
            self.listener.as_ref().is_some_and(|l| l.stopping())
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            false
        }
    }
}

/// The language the built-in recogniser is asked for, from the pane's choice: `None` to detect it.
#[cfg(not(target_arch = "wasm32"))]
fn picked_language(app: &WordApp) -> Option<&'static str> {
    match app.dictation.language.as_str() {
        "auto" => None,
        "editing" => builtin_language(&app.session, &json!({})).ok().flatten(),
        code => turaword_speech::whisper_code(code),
    }
}

/// The model's state: `ready`, `missing`, `damaged`, or `unavailable` in the browser.
pub(crate) fn model_state(model: &turaword_speech::ModelInfo) -> (&'static str, Option<String>) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let state = turaword_speech::store::state(model);
        let why = match &state {
            turaword_speech::store::State::Damaged(why) => Some(why.clone()),
            _ => None,
        };
        (state.code(), why)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = model;
        ("unavailable", None)
    }
}

/// Reads the recording at `path` and starts transcribing it.
pub(crate) fn start_path(app: &mut WordApp, path: &str) -> Result<Value, String> {
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    let wav = ext.as_deref() == Some("wav");
    let cap = if builtin().is_some() { max_file() } else { MAX_WAV as u64 };
    let too_big = std::fs::metadata(path).map_err(|e| e.to_string())?.len() > cap;
    if too_big {
        let e = if wav && builtin().is_none() {
            tl!("The recording is larger than 32 MB: split it into shorter recordings.").to_string()
        } else {
            tl!("The recording is larger than 1 GB: split it into shorter recordings.").to_string()
        };
        app.status(e.clone());
        return Err(e);
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    start(app, &bytes, ext.as_deref())
}

fn max_file() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        turaword_speech::decode::MAX_FILE
    }
    #[cfg(target_arch = "wasm32")]
    {
        MAX_WAV as u64
    }
}

/// The file extensions Transcribe Recording… offers.
pub(crate) fn extensions() -> Vec<&'static str> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        turaword_speech::decode::EXTENSIONS.to_vec()
    }
    #[cfg(target_arch = "wasm32")]
    {
        vec!["wav"]
    }
}

/// Has the built-in recogniser transcribe the whole recording `bytes` on a thread of its own, window by window,
/// with progress and Cancel.
#[cfg(not(target_arch = "wasm32"))]
fn start_long(app: &mut WordApp, r: Arc<dyn turaword_speech::Recognizer>, bytes: Vec<u8>, ext: Option<String>) -> String {
    let language = picked_language(app);
    let timestamps = app.dictation.timestamps;
    let name = r.name();
    let progress = Arc::new(Mutex::new((0usize, 0usize)));
    let cancel = Arc::new(AtomicBool::new(false));
    let ctx = app.ctx.clone().unwrap_or_default();
    let (to, stop, wake) = (progress.clone(), cancel.clone(), ctx.clone());
    let job = Job::start(&ctx, move || {
        let mut tell = |done: usize, total: usize| {
            *to.lock().unwrap_or_else(PoisonError::into_inner) = (done, total);
            wake.request_repaint();
            !stop.load(Ordering::SeqCst)
        };
        turaword_engine::cmd::dictate::transcribe_file(r.as_ref(), &bytes, ext.as_deref(), language, timestamps, &mut tell).map_err(|e| match e {
            turaword_speech::LongError::Cancelled => CANCELLED.to_string(),
            turaword_speech::LongError::Failed(m) => m,
        })
    });
    app.dictation.transcription = Some(Transcription { job, progress, cancel });
    app.dictation.document = app.session.document_id();
    app.dictation.message = None;
    name
}

/// Checks the recording `bytes` and has the built-in recogniser transcribe it (any format it reads, the whole
/// recording), or else the first speech add-in (WAV only), on a thread of its own.
pub(crate) fn start(app: &mut WordApp, bytes: &[u8], ext: Option<&str>) -> Result<Value, String> {
    let started = (|| {
        if app.dictation.running() {
            return Err(tl!("A recording is already being transcribed.").to_string());
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(r) = builtin() {
            return Ok(start_long(app, r, bytes.to_vec(), ext.map(str::to_string)));
        }
        if ext.is_some_and(|e| e != "wav") {
            return Err(tl!("Download the speech model first: speech add-ins take WAV recordings only.").to_string());
        }
        let wav = read_wav(bytes)?;
        let ctx = app.ctx.clone().unwrap_or_default();
        let host = addins::host().ok_or_else(|| tl!("Download the speech model first, or install a speech add-in.").to_string())?;
        let addin =
            addins::pick(host.as_ref(), SPEECH, None).map_err(|_| tl!("Download the speech model first, or install a speech add-in.").to_string())?;
        let language = turaword_engine::cmd::dictate::language(&app.session, &json!({})).map_err(|e| e.to_string())?;
        let name = addin.name.clone();
        let job = Job::start(&ctx, move || transcribe(host.as_ref(), &addin, &wav, &language));
        app.dictation.job = job;
        app.dictation.document = app.session.document_id();
        Ok(name)
    })();
    match started {
        Ok(name) => {
            app.status_long(crate::i18n::fmt(tl!("{addin} is transcribing the recording…"), &[("addin", &name)]));
            Ok(json!({"pending": true}))
        }
        Err(e) => {
            app.status(crate::i18n::t(&e).to_string());
            Err(e)
        }
    }
}

/// Where a meeting recording is saved: Documents › TuraWord Recordings › Meeting <date> <time>.wav.
#[cfg(any(target_os = "macos", windows))]
fn recording_path() -> Result<std::path::PathBuf, String> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok_or("no home folder")?;
    let dir = std::path::PathBuf::from(home).join("Documents").join("TuraWord Recordings");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = chrono::Local::now().format("%Y-%m-%d %H%M%S");
    Ok(dir.join(format!("Meeting {stamp}.wav")))
}

/// `ui.recordMeeting {"action": "start"|"stop"|"toggle"|"status"}`: records the microphone to a WAV file in the
/// Documents folder; when it stops, the Dictate pane offers to transcribe it.
pub(crate) fn record_command(app: &mut WordApp, p: &Value) -> Result<Value, String> {
    let action = p.get("action").and_then(Value::as_str).unwrap_or("toggle");
    let action = match action {
        "toggle" if app.dictation.recording_meeting() => "stop",
        "toggle" => "start",
        other => other,
    };
    match action {
        "status" => Ok(
            json!({"recording": app.dictation.recording_meeting(), "seconds": app.dictation.recorded_seconds(), "saved": app.dictation.recording, "microphone": MICROPHONE}),
        ),
        "stop" => {
            #[cfg(any(target_os = "macos", windows))]
            if let Some(r) = &app.dictation.recorder {
                r.stop();
            }
            Ok(json!({"recording": false}))
        }
        "start" => start_recording(app),
        other => Err(format!("unknown action `{other}`")),
    }
}

fn start_recording(app: &mut WordApp) -> Result<Value, String> {
    #[cfg(any(target_os = "macos", windows))]
    {
        if app.dictation.recording_meeting() {
            return Ok(json!({"recording": true}));
        }
        if app.dictation.listening() {
            return Err(tl!("Stop dictating before recording a meeting.").to_string());
        }
        let path = recording_path()?;
        let ctx = app.ctx.clone().unwrap_or_default();
        let wake: turaword_speech::mic::Wake = Arc::new(move || ctx.request_repaint());
        match turaword_speech::mic::record(path.clone(), wake) {
            Ok(r) => {
                app.dictation.recorder = Some(r);
                app.dictation.message = None;
                open_pane(app);
                Ok(json!({"recording": true, "path": path}))
            }
            Err(e) => {
                let e = crate::i18n::fmt(tl!("The microphone couldn't be used: {why}"), &[("why", &e)]);
                app.dictation.message = Some(e.clone());
                app.status(e.clone());
                Err(e)
            }
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let e = tl!("Recording from the microphone isn't in this build of TuraWord yet. Record with another program, then use Transcribe Recording.")
            .to_string();
        app.dictation.message = Some(e.clone());
        app.status(e.clone());
        Err(e)
    }
}

#[cfg(any(target_os = "macos", windows))]
fn poll_recorder(app: &mut WordApp) {
    use turaword_speech::mic::RecordEvent;
    let Some(events) = app.dictation.recorder.as_ref().map(|r| r.events()) else { return };
    for event in events {
        match event {
            RecordEvent::Recording { device } => {
                let s = crate::i18n::fmt(tl!("Recording the meeting… ({device})"), &[("device", &device)]);
                app.status_long(s);
                say(app, tl!("Recording").to_string());
            }
            RecordEvent::NoSound => {
                let e = tl!("TuraWord hears only silence from the microphone. Allow it in System Settings › Privacy & Security › Microphone, or check the input device.").to_string();
                app.dictation.message = Some(e.clone());
                app.status_long(e);
            }
            RecordEvent::Error(e) => {
                let e = crate::i18n::t(&e).to_string();
                app.dictation.message = Some(e.clone());
                app.status(e);
            }
            RecordEvent::Saved { path, seconds } => {
                app.dictation.recorder = None;
                let path = path.to_string_lossy().into_owned();
                let minutes = format!("{:.0}", (seconds / 60.0).ceil());
                let said = crate::i18n::fmt(tl!("Recording saved ({minutes} min): {path}"), &[("minutes", &minutes), ("path", &path)]);
                app.dictation.recording = Some(path);
                app.dictation.message = Some(said.clone());
                app.status_long(said.clone());
                say(app, said);
            }
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn poll_recorder(_: &mut WordApp) {}

/// Starts downloading the picked model (the person has agreed to it).
fn download(app: &mut WordApp) -> Result<Value, String> {
    let model = turaword_speech::model(app.dictation.model).ok_or("no such speech model")?;
    if app.dictation.download.is_some() {
        return Err(tl!("The speech model is already being downloaded.").to_string());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let progress = Arc::new(Mutex::new((0u64, model.download_size())));
        let cancel = turaword_speech::store::Cancel::new();
        let ctx = app.ctx.clone().unwrap_or_default();
        let (to, stop, wake) = (progress.clone(), cancel.clone(), ctx.clone());
        let job = Job::start(&ctx, move || {
            turaword_speech::store::download(model, &stop, &mut |done, total| {
                *to.lock().unwrap_or_else(PoisonError::into_inner) = (done, total);
                wake.request_repaint();
            })
            .map(|_| ())
        });
        app.dictation.download = Some(Download { model, progress, cancel, job });
        app.dictation.message = None;
        app.status_long(crate::i18n::fmt(
            tl!("Downloading the speech model ({size})…"),
            &[("size", &turaword_speech::megabytes(model.download_size()))],
        ));
        Ok(json!({"downloading": model.id}))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = model;
        Err(turaword_speech::unavailable())
    }
}

/// Starts listening to the microphone.
fn listen(app: &mut WordApp) -> Result<Value, String> {
    #[cfg(any(target_os = "macos", windows))]
    {
        if app.dictation.listening() {
            return Ok(json!({"listening": true}));
        }
        let Some(r) = builtin() else {
            let e = tl!("Download the speech model to dictate from the microphone.").to_string();
            app.dictation.message = Some(e.clone());
            return Err(e);
        };
        let language = picked_language(app).map(str::to_string);
        let ctx = app.ctx.clone().unwrap_or_default();
        let wake: turaword_speech::mic::Wake = Arc::new(move || ctx.request_repaint());
        match turaword_speech::mic::listen(r, language, wake) {
            Ok(l) => {
                app.dictation.listener = Some(l);
                app.dictation.document = app.session.document_id();
                app.dictation.message = None;
                app.dictation.pending = 0;
                Ok(json!({"listening": true}))
            }
            Err(e) => {
                let e = crate::i18n::fmt(tl!("The microphone couldn't be used: {why}"), &[("why", &e)]);
                app.dictation.message = Some(e.clone());
                app.status(e.clone());
                Err(e)
            }
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let e = tl!("Live dictation from the microphone isn't in this build of TuraWord yet. Transcribe a recording instead.").to_string();
        app.dictation.message = Some(e.clone());
        Err(e)
    }
}

/// Stops listening; what was already said is still typed.
fn stop(app: &mut WordApp) -> Value {
    #[cfg(any(target_os = "macos", windows))]
    if let Some(l) = &app.dictation.listener {
        l.stop();
    }
    // Elsewhere there is no live dictation, so nothing listens.
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = app;
    json!({"listening": false})
}

/// Shows the Dictate pane beside the page; the page keeps the keyboard.
pub(crate) fn open_pane(app: &mut WordApp) -> Value {
    if !app.dictation.pane {
        app.dictation.pane = true;
        say(app, tl!("Dictate pane opened").to_string());
    }
    json!({"pane": true})
}

/// Closes the Dictate pane and stops listening; what was already said is still typed.
pub(crate) fn close_pane(app: &mut WordApp) -> Value {
    let was = app.dictation.pane;
    app.dictation.pane = false;
    app.dictation.focus_pane = false;
    app.dictation.confirming = false;
    stop(app);
    if was && let Some(ctx) = app.ctx.clone() {
        // Focus left in the closed pane goes back to the page, where the words go in.
        app.canvas.focus_page(&ctx);
    }
    json!({"pane": false, "listening": false})
}

/// The ribbon's Dictate button: stops listening when it listens; otherwise opens the Dictate pane and, when the
/// speech model is there, starts listening. Pressed with the keys, the pane's first control takes the keyboard;
/// pressed with the pointer, the page keeps it, so the words typed at the caret stay in sight and can be edited
/// between phrases.
pub(crate) fn ribbon(app: &mut WordApp) {
    if app.dictation.listening() {
        stop(app);
        return;
    }
    let opening = !app.dictation.pane;
    open_pane(app);
    let by_key = app.ctx.as_ref().is_some_and(|ctx| ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))));
    if opening && by_key {
        app.dictation.focus_pane = true;
    } else {
        app.canvas.focus_page_after_pass();
    }
    if MICROPHONE && builtin().is_some() {
        let _ = listen(app);
    }
}

/// `ui.dictate {"action": "open"|"close"|"listen"|"stop"|"toggle"|"download"|"cancel"|"language"|"model"|"status", …}`:
/// `open` and `close` show and close the Dictate pane (closing stops listening).
pub(crate) fn command(app: &mut WordApp, p: &Value) -> Result<Value, String> {
    match p.get("action").and_then(Value::as_str).unwrap_or("status") {
        "open" => Ok(open_pane(app)),
        "close" => Ok(close_pane(app)),
        "listen" => listen(app),
        "stop" => Ok(stop(app)),
        "toggle" if app.dictation.listening() => Ok(stop(app)),
        "toggle" => listen(app),
        "download" => download(app),
        "cancel" => {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(d) = &app.dictation.download {
                d.cancel.cancel();
            }
            Ok(status(app))
        }
        "language" => {
            let l = p.get("language").and_then(Value::as_str).unwrap_or("editing");
            if !matches!(l, "editing" | "auto") && turaword_speech::whisper_code(l).is_none() {
                return Err(format!(
                    "`language`: editing, auto or one of {}",
                    turaword_speech::LANGUAGES.iter().map(|(c, _)| *c).collect::<Vec<_>>().join(", ")
                ));
            }
            app.dictation.language = l.to_string();
            Ok(status(app))
        }
        "model" => {
            let m = p.get("model").and_then(Value::as_str).and_then(turaword_speech::model).ok_or("`model`: base, tiny or small")?;
            app.dictation.model = m.id;
            Ok(status(app))
        }
        "status" => Ok(status(app)),
        "cancelTranscription" => {
            if let Some(t) = &app.dictation.transcription {
                t.cancel.store(true, Ordering::SeqCst);
            }
            Ok(status(app))
        }
        "timestamps" => {
            app.dictation.timestamps = p.get("value").and_then(Value::as_bool).unwrap_or(!app.dictation.timestamps);
            Ok(status(app))
        }
        "transcribeSaved" => {
            let path = app.dictation.recording.clone().ok_or("no meeting recording has been saved")?;
            start_path(app, &path)
        }
        other => Err(format!("unknown action `{other}`")),
    }
}

fn status(app: &WordApp) -> Value {
    let d = &app.dictation;
    json!({
        "listening": d.listening(), "finishing": d.finishing(), "hearing": d.hearing, "pending": d.pending,
        "microphone": MICROPHONE, "language": d.language, "model": d.model, "pane": d.pane, "lastPhrase": d.last,
        "modelState": turaword_speech::model(d.model).map(|m| model_state(m).0),
        "downloading": d.download.as_ref().map(|x| x.fraction()), "message": d.message, "transcribing": d.running(),
        "progress": d.transcription.as_ref().map(Transcription::fraction), "timestamps": d.timestamps, "transcript": d.transcript.is_some(),
        "recordingMeeting": d.recording_meeting(), "recording": d.recording,
    })
}

/// Takes what the background work has done: a transcript is typed, a download finishes, the microphone's events
/// are acted on.
pub(crate) fn poll(app: &mut WordApp) {
    if let Some(d) = &mut app.dictation.download
        && let Some(out) = d.job.take()
    {
        let name = d.model.name;
        app.dictation.download = None;
        let said = match out {
            Ok(()) => crate::i18n::fmt(tl!("The speech model {model} is ready."), &[("model", name)]),
            Err(e) => crate::i18n::fmt(tl!("The speech model wasn't downloaded: {why}"), &[("why", crate::i18n::t(&e))]),
        };
        app.dictation.message = Some(said.clone());
        app.status(said.clone());
        say(app, said);
    }
    poll_listener(app);
    poll_recorder(app);
    if app.dictation.document != app.session.document_id() {
        return;
    }
    poll_transcription(app);
    match app.dictation.job.take() {
        Some(Ok(text)) => match app.run("tools.dictate", json!({"text": text})) {
            Ok(_) => app.dictation.last = Some(text),
            Err(e) => app.status(e),
        },
        Some(Err(e)) => app.status(crate::i18n::t(&e).to_string()),
        None => {}
    }
}

/// A whole recording's transcript goes in at the caret when it is done.
fn poll_transcription(app: &mut WordApp) {
    let Some(out) = app.dictation.transcription.as_mut().and_then(|t| t.job.take()) else { return };
    app.dictation.transcription = None;
    let said = match out {
        Ok(v) => {
            let text = v["text"].as_str().unwrap_or_default().to_string();
            match app.run("tools.transcribe", json!({"text": text})) {
                Ok(_) => {
                    app.dictation.transcript = Some(text);
                    tl!("The transcript is in the document. Minutes of Meeting can make minutes from it.").to_string()
                }
                Err(e) => e,
            }
        }
        Err(e) if e == CANCELLED => tl!("Transcription cancelled.").to_string(),
        Err(e) => crate::i18n::fmt(tl!("The recording wasn't transcribed: {why}"), &[("why", crate::i18n::t(&e))]),
    };
    app.dictation.message = Some(said.clone());
    app.status_long(said.clone());
    say(app, said);
}

fn say(app: &mut WordApp, text: String) {
    if let Some(ctx) = app.ctx.clone() {
        crate::announce::say(app, text, &ctx);
    }
}

#[cfg(any(target_os = "macos", windows))]
fn poll_listener(app: &mut WordApp) {
    use turaword_speech::mic::Event;
    let Some(events) = app.dictation.listener.as_ref().map(|l| l.events()) else { return };
    for event in events {
        match event {
            Event::Listening { device } => {
                let s = crate::i18n::fmt(tl!("Listening… ({device}) Speak, then pause; the words go in at the caret."), &[("device", &device)]);
                app.status_long(s);
                say(app, tl!("Listening").to_string());
            }
            Event::Hearing(h) => app.dictation.hearing = h,
            Event::Transcribing => app.dictation.pending += 1,
            Event::Text(t) => {
                app.dictation.pending = app.dictation.pending.saturating_sub(1);
                // Words for another document than the one shown are dropped rather than typed into the wrong one.
                if app.dictation.document == app.session.document_id() {
                    match app.run("tools.dictate", json!({"text": t.text})) {
                        Ok(_) => app.dictation.last = Some(t.text),
                        Err(e) => app.status(e),
                    }
                }
            }
            Event::NoSound => {
                let e = tl!("TuraWord hears only silence from the microphone. Allow it in System Settings › Privacy & Security › Microphone, or check the input device.").to_string();
                app.dictation.message = Some(e.clone());
                app.status_long(e.clone());
                say(app, e);
            }
            Event::Error(e) => {
                app.dictation.pending = app.dictation.pending.saturating_sub(1);
                let e = crate::i18n::t(&e).to_string();
                app.dictation.message = Some(e.clone());
                app.status(e);
            }
            Event::Stopped => {
                app.dictation.listener = None;
                app.dictation.hearing = false;
                app.dictation.pending = 0;
                app.status(tl!("Stopped listening."));
                say(app, tl!("Stopped listening").to_string());
            }
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn poll_listener(_: &mut WordApp) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A finished transcript goes in at the caret as typing, once.
    #[test]
    fn a_finished_transcript_is_typed_into_its_document() {
        let mut app = WordApp::new(turaword_engine::Session::new(turaword_doc::Document::new()), crate::Services::default());
        let before = app.session.doc.plain_text(turaword_doc::StoryRef::Body);
        app.dictation.job = Job::done(Ok("dictated words".into()));
        app.dictation.document = app.session.document_id();
        poll(&mut app);
        let after = app.session.doc.plain_text(turaword_doc::StoryRef::Body);
        assert!(after.contains("dictated words") && after != before, "{after:?}");
        poll(&mut app);
        assert_eq!(app.session.doc.plain_text(turaword_doc::StoryRef::Body), after, "it goes in only once");
    }

    /// Without the model, listening says to download it instead of pretending to listen; the language picker takes
    /// only languages the recogniser knows.
    #[test]
    fn listening_without_the_model_says_what_is_missing() {
        let mut app = WordApp::new(turaword_engine::Session::new(turaword_doc::Document::new()), crate::Services::default());
        turaword_engine::cmd::dictate::with_recognizer(None, || {
            assert!(command(&mut app, &json!({"action": "listen"})).is_err());
            assert!(!app.dictation.listening());
            assert!(app.dictation.message.is_some(), "the pane says why");
        });
        assert!(command(&mut app, &json!({"action": "language", "language": "hi"})).is_ok());
        assert!(command(&mut app, &json!({"action": "language", "language": "tlh"})).is_err());
        assert_eq!(app.dictation.language, "hi");
    }

    /// A listener fed by the test instead of a microphone, and the sender that feeds it.
    #[cfg(any(target_os = "macos", windows))]
    fn scripted(app: &mut WordApp) -> std::sync::mpsc::Sender<turaword_speech::mic::Event> {
        let (tx, rx) = std::sync::mpsc::channel();
        app.dictation.listener = Some(turaword_speech::mic::Listener::scripted(rx));
        app.dictation.document = app.session.document_id();
        tx
    }

    /// Words heard while the Dictate pane is open go in at the caret, and the pane shows the last phrase.
    #[test]
    #[cfg(any(target_os = "macos", windows))]
    fn words_heard_with_the_pane_open_go_into_the_document() {
        use turaword_speech::mic::Event;
        let mut app = WordApp::new(turaword_engine::Session::new(turaword_doc::Document::new()), crate::Services::default());
        command(&mut app, &json!({"action": "open"})).unwrap();
        let tx = scripted(&mut app);
        assert!(app.dictation.listening());
        let heard = turaword_speech::Transcript { text: "spoken words".into(), language: "en".into(), seconds: 1.0 };
        tx.send(Event::Transcribing).unwrap();
        tx.send(Event::Text(heard)).unwrap();
        poll(&mut app);
        assert!(app.session.doc.plain_text(turaword_doc::StoryRef::Body).contains("spoken words"));
        assert!(app.dictation.pane && app.dictation.listening(), "the pane stays open and listening");
        assert_eq!(status(&app)["lastPhrase"], "spoken words");
        assert_eq!(app.dictation.pending, 0);
    }

    /// Closing the Dictate pane, from its Close button or `ui.dictate {"action": "close"}`, stops listening.
    #[test]
    #[cfg(any(target_os = "macos", windows))]
    fn closing_the_dictate_pane_stops_listening() {
        use crate::panes::Pane;
        use craft::ui::patterns::dock::PaneRequest;
        let mut app = WordApp::new(turaword_engine::Session::new(turaword_doc::Document::new()), crate::Services::default());
        command(&mut app, &json!({"action": "open"})).unwrap();
        let _tx = scripted(&mut app);
        assert!(crate::panes::open(&app).contains(&Pane::Dictate));
        crate::panes::apply(&mut app, PaneRequest::Close(Pane::Dictate), false);
        assert!(!app.dictation.listening(), "closing the pane stops listening");
        assert!(!crate::panes::open(&app).contains(&Pane::Dictate));

        command(&mut app, &json!({"action": "open"})).unwrap();
        let _tx = scripted(&mut app);
        assert_eq!(command(&mut app, &json!({"action": "close"})).unwrap()["listening"], false);
        assert!(!app.dictation.listening() && !app.dictation.pane);
    }
}
