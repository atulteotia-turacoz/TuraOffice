//! Transcribing a whole recording on a thread of its own, with progress and Cancel.
//!
//! The recording (16 kHz mono) is cut into windows of at most [`MAX_WINDOW_SECONDS`]: each cut is made at the
//! quietest moment of the window's last third, so words are rarely split. The windows are contiguous, so each
//! keeps its place in the recording for the `[mm:ss]` stamps. A window with no sound above the voice floor is
//! skipped (the model would make words up). Each window goes to the [`Recognizer`] in turn; Cancel is seen between
//! windows.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use crate::Recognizer;
use crate::mel::SAMPLE_RATE;

/// The longest window given to the recogniser (Whisper hears 30 s at once).
pub const MAX_WINDOW_SECONDS: f32 = 28.0;
/// The error a cancelled job ends with.
pub const CANCELLED: &str = "the transcription was cancelled";
/// Frames the quiet search measures, in samples (30 ms).
const FRAME: usize = 480;
/// The level below which a window counts as silent.
const SILENT_LEVEL: f32 = 0.006;

/// Called when the job moves on (the window repaints).
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// One window's words and where they are in the recording, in seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// A transcribed recording.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transcription {
    /// The words of every window, joined with spaces.
    pub text: String,
    /// The language listened for or first detected (a Whisper code), when known.
    pub language: String,
    pub seconds: f64,
    pub segments: Vec<Segment>,
}

/// `mm:ss`, or `h:mm:ss` from an hour on.
pub fn stamp(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
}

impl Transcription {
    /// One line per window: `[mm:ss] words`.
    pub fn timestamped(&self) -> String {
        self.segments.iter().map(|s| format!("[{}] {}", stamp(s.start), s.text)).collect::<Vec<_>>().join("\n")
    }
}

fn rms(x: &[f32]) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
}

/// The windows `samples` is cut into: contiguous ranges of at most `max_seconds`, each cut at the quietest 30 ms
/// of the last third of its window.
pub fn windows(samples: &[f32], max_seconds: f32) -> Vec<Range<usize>> {
    let max = ((max_seconds.max(1.0) * SAMPLE_RATE as f32) as usize).max(FRAME * 3);
    let mut out = Vec::new();
    let mut start = 0;
    while start < samples.len() {
        if samples.len() - start <= max {
            out.push(start..samples.len());
            break;
        }
        let from = start + max * 2 / 3;
        let to = start + max;
        let cut = (from..to - FRAME)
            .step_by(FRAME / 2)
            .min_by(|a, b| rms(&samples[*a..*a + FRAME]).total_cmp(&rms(&samples[*b..*b + FRAME])))
            .map_or(to, |at| at + FRAME / 2);
        out.push(start..cut);
        start = cut;
    }
    out
}

/// Whether a window has any frame loud enough to be speech.
fn has_sound(window: &[f32]) -> bool {
    window.chunks(FRAME).any(|f| rms(f) >= SILENT_LEVEL)
}

#[derive(Default)]
struct State {
    progress: f32,
    result: Option<Result<Transcription, String>>,
}

struct Shared {
    state: Mutex<State>,
    cancel: AtomicBool,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A transcription running on its own thread.
pub struct Job {
    shared: Arc<Shared>,
    handle: Option<JoinHandle<()>>,
}

impl Job {
    /// Starts transcribing `samples` (16 kHz mono) in `language` (a Whisper code) or the language heard.
    pub fn start(samples: Vec<f32>, language: Option<String>, recognizer: Arc<dyn Recognizer>) -> Job {
        Job::start_with(samples, language, recognizer, None)
    }

    /// [`Job::start`], calling `notify` after each window and at the end.
    pub fn start_with(samples: Vec<f32>, language: Option<String>, recognizer: Arc<dyn Recognizer>, notify: Option<Notify>) -> Job {
        let shared = Arc::new(Shared { state: Mutex::new(State::default()), cancel: AtomicBool::new(false) });
        let worker = shared.clone();
        let spawned = std::thread::Builder::new().name("turappt-transcribe".into()).spawn(move || {
            let r =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&samples, language.as_deref(), &*recognizer, &worker, notify.as_ref())))
                    .unwrap_or_else(|_| Err("the speech recogniser failed".into()));
            let mut st = worker.lock();
            if r.is_ok() {
                st.progress = 1.0;
            }
            st.result = Some(r);
            drop(st);
            if let Some(n) = &notify {
                n();
            }
        });
        match spawned {
            Ok(h) => Job { shared, handle: Some(h) },
            Err(e) => {
                shared.lock().result = Some(Err(format!("the transcription couldn't start: {e}")));
                Job { shared, handle: None }
            }
        }
    }

    /// How far it has got, 0..1.
    pub fn progress(&self) -> f32 {
        self.shared.lock().progress
    }

    /// Stops it after the window being transcribed; it then ends with [`CANCELLED`].
    pub fn cancel(&self) {
        self.shared.cancel.store(true, Ordering::SeqCst);
    }

    /// Whether Cancel was asked.
    pub fn cancelled(&self) -> bool {
        self.shared.cancel.load(Ordering::SeqCst)
    }

    /// Whether it has ended (done, failed or cancelled).
    pub fn finished(&self) -> bool {
        self.shared.lock().result.is_some()
    }

    /// The result once it has ended (without taking it).
    pub fn result(&self) -> Option<Result<Transcription, String>> {
        self.shared.lock().result.clone()
    }

    /// Waits for the end and gives the result.
    pub fn wait(mut self) -> Result<Transcription, String> {
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        self.shared.lock().result.clone().unwrap_or_else(|| Err("the transcription ended without a result".into()))
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // A job dropped unfinished stops at its next window; its thread isn't waited for.
        if !self.finished() {
            self.cancel();
        }
    }
}

fn run(
    samples: &[f32],
    language: Option<&str>,
    recognizer: &dyn Recognizer,
    shared: &Shared,
    notify: Option<&Notify>,
) -> Result<Transcription, String> {
    let ranges = windows(samples, MAX_WINDOW_SECONDS);
    let total = samples.len().max(1) as f32;
    let rate = f64::from(SAMPLE_RATE);
    let mut out = Transcription { seconds: samples.len() as f64 / rate, ..Transcription::default() };
    let mut language = language.map(str::to_string);
    for range in ranges {
        if shared.cancel.load(Ordering::SeqCst) {
            return Err(CANCELLED.into());
        }
        let window = &samples[range.clone()];
        if has_sound(window) {
            let heard = recognizer.transcribe(window, language.as_deref())?;
            if out.language.is_empty() && !heard.language.is_empty() {
                out.language.clone_from(&heard.language);
                // The rest of the recording is heard in the language the first words were in.
                language = language.or_else(|| Some(heard.language.clone()));
            }
            let words = heard.text.trim();
            if !words.is_empty() {
                if !out.text.is_empty() {
                    out.text.push(' ');
                }
                out.text.push_str(words);
                out.segments.push(Segment { start: range.start as f64 / rate, end: range.end as f64 / rate, text: words.to_string() });
            }
        }
        shared.lock().progress = range.end as f32 / total;
        if let Some(n) = notify {
            n();
        }
    }
    if out.language.is_empty() {
        out.language = language.unwrap_or_default();
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;
    use crate::Transcript;

    const RATE: usize = SAMPLE_RATE as usize;

    fn voice(seconds: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                (0.15 + 0.1 * (t * 9.0).sin()) * (std::f32::consts::TAU * 220.0 * t).sin()
            })
            .collect()
    }

    fn hush(seconds: f32) -> Vec<f32> {
        vec![0.0; (seconds * RATE as f32) as usize]
    }

    /// Says how long each window it hears is, and counts its calls; waits on `gate` while it is set.
    struct Fake {
        calls: AtomicUsize,
        gate: Arc<AtomicBool>,
    }

    impl Recognizer for Fake {
        fn transcribe(&self, samples: &[f32], language: Option<&str>) -> Result<Transcript, String> {
            while self.gate.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(Transcript { text: format!("w{n}({}s)", samples.len() / RATE), language: language.unwrap_or("en").into(), seconds: 0.0 })
        }
        fn name(&self) -> String {
            "fake".into()
        }
    }

    fn fake() -> (Arc<Fake>, Arc<AtomicBool>) {
        let gate = Arc::new(AtomicBool::new(false));
        (Arc::new(Fake { calls: AtomicUsize::new(0), gate: gate.clone() }), gate)
    }

    #[test]
    fn long_audio_is_cut_at_its_pauses() {
        // 25 s of voice, 1 s pause, 25 s of voice: the cut lands in the pause.
        let mut x = voice(25.0);
        x.extend(hush(1.0));
        x.extend(voice(25.0));
        let w = windows(&x, MAX_WINDOW_SECONDS);
        assert_eq!(w.len(), 2, "{w:?}");
        let cut = w[0].end as f32 / RATE as f32;
        assert!((25.0..=26.0).contains(&cut), "cut at {cut}");
        assert_eq!(w[1].start, w[0].end, "contiguous");
        assert_eq!(w[1].end, x.len());
        // Speech with no pause is still cut, every window within the limit.
        let w = windows(&voice(100.0), MAX_WINDOW_SECONDS);
        assert!(w.iter().all(|r| r.len() <= (MAX_WINDOW_SECONDS * RATE as f32) as usize));
        assert_eq!(w.last().map(|r| r.end), Some(100 * RATE));
    }

    #[test]
    fn a_job_reports_progress_to_the_end_and_stamps_segments() {
        let (rec, _) = fake();
        let mut x = voice(20.0);
        x.extend(hush(40.0));
        x.extend(voice(20.0));
        let job = Job::start(x, None, rec.clone());
        let t = job.wait().unwrap();
        assert_eq!(rec.calls.load(Ordering::SeqCst), t.segments.len(), "silent windows aren't sent");
        assert!(t.segments.len() >= 2);
        assert_eq!(t.language, "en");
        assert!((t.seconds - 80.0).abs() < 0.01);
        assert!(t.timestamped().starts_with("[00:00] w1("), "{}", t.timestamped());
        assert!(t.segments.last().unwrap().start >= 40.0);
        assert_eq!(stamp(3725.0), "1:02:05");
    }

    #[test]
    fn progress_rises_and_cancel_stops_between_windows() {
        let (rec, gate) = fake();
        gate.store(true, Ordering::SeqCst);
        let ticks = Arc::new(AtomicUsize::new(0));
        let t2 = ticks.clone();
        let job = Job::start_with(
            voice(120.0),
            Some("de".into()),
            rec.clone(),
            Some(Arc::new(move || {
                t2.fetch_add(1, Ordering::SeqCst);
            })),
        );
        assert_eq!(job.progress(), 0.0);
        assert!(!job.finished());
        job.cancel();
        gate.store(false, Ordering::SeqCst);
        let shared = job.shared.clone();
        let r = job.wait();
        assert_eq!(r.unwrap_err(), CANCELLED);
        assert!(rec.calls.load(Ordering::SeqCst) <= 1, "stopped after the window in hand");
        assert!(shared.lock().progress < 1.0);
        assert!(ticks.load(Ordering::SeqCst) >= 1, "the end is notified");

        let (rec, _) = fake();
        let job = Job::start(voice(70.0), None, rec);
        while !job.finished() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(job.progress(), 1.0);
        assert!(job.result().unwrap().is_ok());
    }

    #[test]
    fn a_recogniser_error_ends_the_job_with_it() {
        struct Broken;
        impl Recognizer for Broken {
            fn transcribe(&self, _: &[f32], _: Option<&str>) -> Result<Transcript, String> {
                Err("model missing".into())
            }
            fn name(&self) -> String {
                "broken".into()
            }
        }
        assert_eq!(Job::start(voice(3.0), None, Arc::new(Broken)).wait().unwrap_err(), "model missing");
        // Silence only: nothing is sent and the text is empty.
        let t = Job::start(hush(5.0), None, Arc::new(Broken)).wait().unwrap();
        assert!(t.text.is_empty() && t.segments.is_empty());
    }
}
