//! Transcribing meeting recordings with the built-in recogniser (`turappt-speech`: Whisper in Rust, model
//! downloaded on request), for the `speech.*` commands (`cmd::speech`) and Minutes of Meeting.
//!
//! In the window ([`Speech::set_background`]) a transcription or a model download runs on a thread of its own and
//! `speech.progress` / `speech.status` report it; elsewhere (CLI, MCP, tests) the command waits for the end. The
//! browser has no recogniser: every command answers [`turappt_speech::BROWSER`].

use std::sync::Arc;

use serde_json::{Value, json};
use turappt_speech::Recognizer;
#[cfg(not(target_arch = "wasm32"))]
use turappt_speech::transcribe::{Job, Transcription};

use crate::cloud::Notify;

/// A model download running on its own thread.
#[cfg(not(target_arch = "wasm32"))]
struct Download {
    model: &'static str,
    cancel: turappt_speech::store::Cancel,
    /// (bytes done, bytes in all).
    bytes: Arc<std::sync::Mutex<(u64, u64)>>,
    result: Arc<std::sync::Mutex<Option<Result<(), String>>>>,
}

/// The session's recogniser, transcription and model download.
#[derive(Default)]
pub struct Speech {
    background: Option<Notify>,
    recognizer: Option<Arc<dyn Recognizer>>,
    #[cfg(not(target_arch = "wasm32"))]
    job: Option<Job>,
    #[cfg(not(target_arch = "wasm32"))]
    download: Option<Download>,
    /// The last download's error, kept for `speech.status`.
    #[cfg(not(target_arch = "wasm32"))]
    download_error: Option<String>,
}

impl Speech {
    /// Transcriptions and downloads run off the UI thread and call `notify` as they move on (`Some`: the window);
    /// `None` makes the commands wait for the end.
    pub fn set_background(&mut self, notify: Option<Notify>) {
        self.background = notify;
    }

    /// Uses `recognizer` instead of the downloaded model (tests, a fake); `None` is the built-in one.
    pub fn set_recognizer(&mut self, recognizer: Option<Arc<dyn Recognizer>>) {
        self.recognizer = recognizer;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn background(&self) -> Option<&Notify> {
        self.background.as_ref()
    }

    /// The recogniser to use: the one set, else the downloaded model's.
    pub fn recognizer(&self) -> Option<Arc<dyn Recognizer>> {
        self.recognizer.clone().or_else(|| turappt_speech::Builtin::installed().map(turappt_speech::Builtin::shared))
    }

    /// Whether a transcription is running.
    pub fn transcribing(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.job.as_ref().is_some_and(|j| !j.finished())
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    /// Whether `speech.progress` has news the window hasn't shown: a job is running or a download is.
    pub fn busy(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.transcribing() || self.download.as_ref().is_some_and(|d| lock(&d.result).is_none())
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A transcription as commands return it: `{text, timestamped, language, seconds, segments: [{start, end, text}]}`.
#[cfg(not(target_arch = "wasm32"))]
pub fn transcription_json(t: &Transcription) -> Value {
    let segments: Vec<Value> = t.segments.iter().map(|s| json!({"start": s.start, "end": s.end, "text": s.text})).collect();
    json!({"text": t.text, "timestamped": t.timestamped(), "language": t.language, "seconds": t.seconds, "segments": segments})
}

/// Starts transcribing `samples` off the UI thread.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start(s: &mut Speech, samples: Vec<f32>, language: Option<String>, recognizer: Arc<dyn Recognizer>) {
    if let Some(old) = s.job.take() {
        old.cancel();
    }
    s.job = Some(Job::start_with(samples, language, recognizer, s.background.clone()));
}

/// Transcribes `samples` now, waiting for the end.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn run_now(samples: Vec<f32>, language: Option<String>, recognizer: Arc<dyn Recognizer>) -> Result<Value, String> {
    Job::start(samples, language, recognizer).wait().map(|t| transcription_json(&t))
}

/// Cancels the transcription and the download that are running; whether there was one.
pub(crate) fn cancel(s: &mut Speech) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut any = false;
        if let Some(j) = s.job.as_ref().filter(|j| !j.finished()) {
            j.cancel();
            any = true;
        }
        if let Some(d) = s.download.as_ref().filter(|d| lock(&d.result).is_none()) {
            d.cancel.cancel();
            any = true;
        }
        any
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        false
    }
}

/// `speech.progress`: `{running, progress, cancelling?, done?, text?, timestamped?, language?, seconds?,
/// segments?, error?, cancelled?}`.
pub fn progress(s: &Speech) -> Value {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(job) = &s.job else { return json!({"running": false, "progress": 0.0}) };
        match job.result() {
            None => json!({"running": true, "progress": job.progress(), "cancelling": job.cancelled()}),
            Some(Ok(t)) => {
                let mut v = transcription_json(&t);
                v["running"] = json!(false);
                v["done"] = json!(true);
                v["progress"] = json!(1.0);
                v
            }
            Some(Err(e)) => json!({"running": false, "done": true, "progress": job.progress(), "error": e,
                "cancelled": e == turappt_speech::transcribe::CANCELLED}),
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        json!({"running": false, "progress": 0.0, "error": turappt_speech::BROWSER})
    }
}

/// Starts downloading model `m` off the UI thread.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start_download(s: &mut Speech, m: &'static turappt_speech::ModelInfo) {
    let d = Download {
        model: m.id,
        cancel: turappt_speech::store::Cancel::new(),
        bytes: Arc::new(std::sync::Mutex::new((0, m.download_size()))),
        result: Arc::new(std::sync::Mutex::new(None)),
    };
    let (cancel, bytes, result, notify) = (d.cancel.clone(), d.bytes.clone(), d.result.clone(), s.background.clone());
    s.download_error = None;
    let spawned = std::thread::Builder::new().name("turappt-speech-model".into()).spawn(move || {
        let r = turappt_speech::store::download(m, &cancel, &mut |done, total| {
            *lock(&bytes) = (done, total);
            if let Some(n) = &notify {
                n();
            }
        });
        *lock(&result) = Some(r.map(|_| ()));
        if let Some(n) = &notify {
            n();
        }
    });
    match spawned {
        Ok(_) => s.download = Some(d),
        Err(e) => s.download_error = Some(format!("the download couldn't start: {e}")),
    }
}

/// `speech.status`.
pub fn status(s: &mut Speech) -> Value {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use turappt_speech::store;
        let mut download = Value::Null;
        if let Some(d) = &s.download {
            let (done, total) = *lock(&d.bytes);
            match lock(&d.result).clone() {
                None => download = json!({"model": d.model, "done": done, "total": total}),
                Some(Err(e)) => s.download_error = Some(e),
                Some(Ok(())) => {}
            }
        }
        if s.download.as_ref().is_some_and(|d| lock(&d.result).is_some()) {
            s.download = None;
        }
        let models: Vec<Value> = turappt_speech::MODELS
            .iter()
            .map(|m| {
                let state = store::state(m);
                let problem = match &state {
                    store::State::Damaged(why) => Some(why.clone()),
                    _ => None,
                };
                json!({"id": m.id, "name": m.name, "state": state.code(), "problem": problem, "size": m.download_size(),
                    "sizeText": turappt_speech::megabytes(m.download_size()), "memory": m.memory, "source": m.source(), "licence": m.licence})
            })
            .collect();
        let installed = if s.recognizer.is_some() { Some("custom") } else { store::installed().map(|m| m.id) };
        json!({
            "available": true,
            "installed": installed,
            "defaultModel": turappt_speech::DEFAULT_MODEL,
            "models": models,
            "downloading": !download.is_null() || store::downloading(),
            "download": download,
            "downloadError": s.download_error,
            "transcribing": s.transcribing(),
            "progress": s.job.as_ref().map_or(0.0, Job::progress),
            "languages": languages(),
            "extensions": turappt_speech::audio::EXTENSIONS,
        })
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        json!({"available": false, "reason": turappt_speech::BROWSER, "installed": null, "models": [], "downloading": false,
            "transcribing": false, "progress": 0.0, "languages": languages()})
    }
}

fn languages() -> Vec<Value> {
    turappt_speech::LANGUAGES.iter().map(|(code, name)| json!({"code": code, "name": name})).collect()
}
