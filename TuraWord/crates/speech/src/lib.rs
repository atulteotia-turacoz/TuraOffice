//! TuraWord's built-in speech recogniser, for Home › Voice › Dictate.
//!
//! OpenAI's Whisper (multilingual), run on the CPU in pure Rust through candle. The model isn't part of TuraWord:
//! it is downloaded on request ([`store`]), from the revision and with the SHA-256 pinned in [`models`]. The
//! front end ([`mel`]), the token decoder ([`bpe`]), the resampler ([`resample`]) and the pause detection ([`vad`])
//! are our own. [`mic`] (feature `microphone`) listens to the default input device and turns each utterance into
//! text on a thread of its own.
//!
//! In the browser there is no recogniser: [`Builtin`] says so and [`store`] has nothing installed.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod bpe;
#[cfg(not(target_arch = "wasm32"))]
pub mod decode;
pub mod mel;
pub mod models;
pub mod resample;
pub mod vad;

#[cfg(all(feature = "microphone", not(target_arch = "wasm32")))]
pub mod mic;
#[cfg(not(target_arch = "wasm32"))]
pub mod store;
#[cfg(not(target_arch = "wasm32"))]
mod whisper;

use std::sync::Arc;

pub use models::{DEFAULT_MODEL, LANGUAGES, MODELS, ModelInfo, megabytes, model, whisper_code};

/// What was heard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transcript {
    /// The words, trimmed; empty when nothing was said.
    pub text: String,
    /// The language listened for or detected (a Whisper code such as `en`), when known.
    pub language: String,
    /// How long the audio was.
    pub seconds: f64,
}

/// Turns 16 kHz mono audio into text.
pub trait Recognizer: Send + Sync {
    /// The words in `samples` (16 kHz, mono, −1..1), in `language` (a Whisper code) or the language heard.
    fn transcribe(&self, samples: &[f32], language: Option<&str>) -> Result<Transcript, String>;
    /// What it is called in messages.
    fn name(&self) -> String;
}

/// The built-in recogniser with a downloaded model. The model is loaded the first time it is asked and kept, one
/// at a time, for the rest of the process.
#[derive(Clone, Copy, Debug)]
pub struct Builtin {
    pub model: &'static ModelInfo,
}

impl Builtin {
    /// The recogniser for the first downloaded model, if there is one.
    pub fn installed() -> Option<Self> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            store::installed().map(|model| Self { model })
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    /// As a shared [`Recognizer`].
    pub fn shared(self) -> Arc<dyn Recognizer> {
        Arc::new(self)
    }
}

/// Why there is no built-in recognition here.
pub fn unavailable() -> String {
    if cfg!(target_arch = "wasm32") {
        "speech recognition isn't available in the browser: use the desktop app".into()
    } else {
        "the speech model isn't downloaded: download it in the Dictate pane, or with tools.speechModel {\"action\": \"download\", \"accept\": true}"
            .into()
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod loaded {
    use std::sync::{Mutex, PoisonError};

    use super::whisper::Whisper;

    /// The loaded model and its id.
    pub(super) static MODEL: Mutex<Option<(&'static str, Whisper)>> = Mutex::new(None);

    /// Runs `f` with model `id` loaded (checking its files first when it isn't yet).
    pub(super) fn with<T>(m: &'static crate::ModelInfo, f: impl FnOnce(&mut Whisper) -> Result<T, String>) -> Result<T, String> {
        let mut held = MODEL.lock().unwrap_or_else(PoisonError::into_inner);
        if held.as_ref().is_none_or(|(id, _)| *id != m.id) {
            *held = None;
            let dir = crate::store::verify(m)?;
            *held = Some((m.id, Whisper::load(&dir)?));
        }
        match held.as_mut() {
            Some((_, w)) => f(w),
            None => Err("the speech model isn't loaded".into()),
        }
    }

    /// Forgets the loaded model (it was removed).
    pub(super) fn forget() {
        *MODEL.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Forgets the loaded model, so the memory is given back and a removed model isn't used.
pub fn unload() {
    #[cfg(not(target_arch = "wasm32"))]
    loaded::forget();
}

impl Recognizer for Builtin {
    fn transcribe(&self, samples: &[f32], language: Option<&str>) -> Result<Transcript, String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            loaded::with(self.model, |w| w.transcribe(samples, language))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (samples, language);
            Err(unavailable())
        }
    }

    fn name(&self) -> String {
        format!("TuraWord ({})", self.model.name)
    }
}

/// One window of a long recording and what was said in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Segment {
    /// Where it starts and ends in the recording, seconds.
    pub start: f64,
    pub end: f64,
    /// The words, trimmed; empty when nothing was said.
    pub text: String,
}

/// Why a long transcription stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LongError {
    /// The caller said stop.
    Cancelled,
    /// The recogniser failed.
    Failed(String),
}

/// The longest window handed to the recogniser at once, seconds (under Whisper's 30).
pub const WINDOW_SECONDS: f32 = 28.0;

/// Transcribes a whole recording (16 kHz mono) window by window ([`vad::windows`]). `progress(done, total)` is
/// called before each window and after the last, and transcription stops when it gives `false`. Gives the windows
/// in order and the language heard first.
pub fn transcribe_long(
    recognizer: &dyn Recognizer,
    samples: &[f32],
    language: Option<&str>,
    progress: &mut dyn FnMut(usize, usize) -> bool,
) -> Result<(Vec<Segment>, String), LongError> {
    let rate = mel::SAMPLE_RATE;
    let windows = vad::windows(samples, rate, WINDOW_SECONDS);
    let total = windows.len();
    let mut out = Vec::with_capacity(total);
    let mut heard = String::new();
    for (done, w) in windows.into_iter().enumerate() {
        if !progress(done, total) {
            return Err(LongError::Cancelled);
        }
        let t = recognizer.transcribe(&samples[w.clone()], language).map_err(LongError::Failed)?;
        if heard.is_empty() {
            heard = t.language;
        }
        out.push(Segment { start: w.start as f64 / f64::from(rate), end: w.end as f64 / f64::from(rate), text: t.text.trim().to_string() });
    }
    if !progress(total, total) {
        return Err(LongError::Cancelled);
    }
    Ok((out, heard))
}

/// `seconds` as `[h:mm:ss]`.
pub fn timestamp(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("[{}:{:02}:{:02}]", s / 3600, s / 60 % 60, s % 60)
}

/// The transcript as text: one paragraph per window that holds words, each starting with its time when
/// `timestamps` is on.
pub fn format_transcript(segments: &[Segment], timestamps: bool) -> String {
    segments
        .iter()
        .filter(|s| !s.text.is_empty())
        .map(|s| if timestamps { format!("{} {}", timestamp(s.start), s.text) } else { s.text.clone() })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod long_tests {
    use super::*;

    /// Says how long each window is, so the test can check that every sample was heard once.
    struct Counter;

    impl Recognizer for Counter {
        fn transcribe(&self, samples: &[f32], _: Option<&str>) -> Result<Transcript, String> {
            Ok(Transcript { text: format!("{} ", samples.len()), language: "en".into(), seconds: 0.0 })
        }
        fn name(&self) -> String {
            "counter".into()
        }
    }

    #[test]
    fn a_long_recording_is_heard_whole_with_progress_and_can_be_cancelled() {
        let samples = vec![0.01f32; 16_000 * 70];
        let mut calls = Vec::new();
        let (segs, lang) = transcribe_long(&Counter, &samples, None, &mut |d, t| {
            calls.push((d, t));
            true
        })
        .unwrap();
        assert_eq!(lang, "en");
        assert!(segs.len() >= 3);
        let heard: usize = segs.iter().map(|s| s.text.parse::<usize>().unwrap()).sum();
        assert_eq!(heard, samples.len(), "every sample once");
        assert!(segs.windows(2).all(|p| p[0].end <= p[1].start + 1e-9 && p[0].start < p[1].start));
        assert_eq!(calls.last(), Some(&(segs.len(), segs.len())));
        assert!(calls.windows(2).all(|p| p[0].0 < p[1].0), "progress only goes forward");

        let mut n = 0;
        let r = transcribe_long(&Counter, &samples, None, &mut |_, _| {
            n += 1;
            n < 2
        });
        assert_eq!(r, Err(LongError::Cancelled));
    }

    #[test]
    fn timestamps_head_each_window_with_words() {
        let segs = vec![
            Segment { start: 0.0, end: 28.0, text: "Hello all.".into() },
            Segment { start: 28.0, end: 56.0, text: String::new() },
            Segment { start: 3725.0, end: 3740.0, text: "Bye.".into() },
        ];
        assert_eq!(format_transcript(&segs, true), "[0:00:00] Hello all.\n[1:02:05] Bye.");
        assert_eq!(format_transcript(&segs, false), "Hello all.\nBye.");
    }
}
