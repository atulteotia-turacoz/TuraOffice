//! Live dictation: listening to the default microphone (cpal), cutting the sound into utterances at pauses
//! ([`crate::vad`]) and turning each into text on a thread of its own.
//!
//! Three threads: one owns the input stream (a stream can't move between threads on every platform), one mixes the
//! sound to mono and finds the pauses, one transcribes. The caller polls [`Listener::events`]; `wake` is called
//! whenever there is something to poll.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};

use crate::mel::SAMPLE_RATE;
use crate::resample::resample;
use crate::vad::{Chunker, Settings};
use crate::{Recognizer, Transcript};

/// What happened while listening.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The microphone is open.
    Listening { device: String },
    /// Someone started or stopped speaking.
    Hearing(bool),
    /// An utterance is being transcribed.
    Transcribing,
    /// The words of one utterance.
    Text(Transcript),
    /// The microphone gives only silence: on macOS, what a refused permission looks like.
    NoSound,
    /// Something failed; listening has stopped or will.
    Error(String),
    /// Listening has stopped and every utterance has been transcribed.
    Stopped,
}

/// Something to call when there is an event to poll.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Listening in progress. Dropping it stops listening.
pub struct Listener {
    stop: Arc<AtomicBool>,
    events: Receiver<Event>,
}

impl Listener {
    /// A listener that hears no microphone: its events are what is sent on `events`. For tests of what a caller does
    /// with the events, on machines with no microphone.
    pub fn scripted(events: Receiver<Event>) -> Self {
        Self { stop: Arc::new(AtomicBool::new(false)), events }
    }

    /// Asks it to stop: the microphone closes at once, and what was said up to now is still transcribed.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Whether [`Listener::stop`] was called.
    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// The events so far.
    pub fn events(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop();
    }
}

/// How long the microphone may give only exact zeros before it is taken as blocked.
const NO_SOUND_AFTER: Duration = Duration::from_millis(2500);

/// Starts listening to the default input device; each utterance is transcribed by `recognizer` in `language`.
pub fn listen(recognizer: Arc<dyn Recognizer>, language: Option<String>, wake: Wake) -> Result<Listener, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let (events_tx, events) = mpsc::channel();
    let (audio_tx, audio_rx) = mpsc::channel::<Vec<f32>>();
    let (opened_tx, opened_rx) = mpsc::channel::<Result<(String, u32), String>>();
    let send = Sender::clone(&events_tx);
    let notify = wake.clone();
    let emit = move |e: Event| {
        let _ = send.send(e);
        notify();
    };
    let emit = Arc::new(Mutex::new(emit));
    let say = {
        let emit = emit.clone();
        move |e: Event| (emit.lock().unwrap_or_else(PoisonError::into_inner))(e)
    };

    // The stream's thread: opens the device, then holds the stream until asked to stop.
    {
        let stop = stop.clone();
        let say = say.clone();
        std::thread::Builder::new()
            .name("turaword-microphone".into())
            .spawn(move || {
                let stream = match open(audio_tx, say.clone()) {
                    Ok((stream, name, rate)) => {
                        let _ = opened_tx.send(Ok((name, rate)));
                        stream
                    }
                    Err(e) => {
                        let _ = opened_tx.send(Err(e));
                        return;
                    }
                };
                while !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(30));
                }
                drop(stream);
            })
            .map_err(|e| e.to_string())?;
    }
    let (device, rate) = match opened_rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(opened)) => opened,
        Ok(Err(e)) => return Err(e),
        Err(_) => {
            stop.store(true, Ordering::SeqCst);
            return Err("the microphone didn't open".into());
        }
    };
    say(Event::Listening { device });

    // The transcriber's thread.
    let (chunks_tx, chunks_rx) = mpsc::channel::<Vec<f32>>();
    {
        let say = say.clone();
        std::thread::Builder::new()
            .name("turaword-dictation".into())
            .spawn(move || {
                for chunk in chunks_rx {
                    say(Event::Transcribing);
                    let samples = resample(&chunk, rate, SAMPLE_RATE);
                    match recognizer.transcribe(&samples, language.as_deref()) {
                        Ok(t) if !t.text.trim().is_empty() => say(Event::Text(t)),
                        Ok(_) => {}
                        Err(e) => say(Event::Error(e)),
                    }
                }
                say(Event::Stopped);
            })
            .map_err(|e| e.to_string())?;
    }

    // The pause finder's thread.
    {
        let stop = stop.clone();
        std::thread::Builder::new()
            .name("turaword-listening".into())
            .spawn(move || {
                let mut chunker = Chunker::new(rate, Settings::default());
                let started = Instant::now();
                let mut any_sound = false;
                let mut said_no_sound = false;
                let mut hearing = false;
                loop {
                    let block = match audio_rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(b) => Some(b),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    if let Some(block) = block {
                        any_sound |= block.iter().any(|s| *s != 0.0);
                        for chunk in chunker.push(&block) {
                            let _ = chunks_tx.send(chunk);
                        }
                    }
                    if !any_sound && !said_no_sound && started.elapsed() > NO_SOUND_AFTER {
                        said_no_sound = true;
                        say(Event::NoSound);
                    }
                    if chunker.hearing() != hearing {
                        hearing = chunker.hearing();
                        say(Event::Hearing(hearing));
                    }
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                }
                if let Some(chunk) = chunker.finish() {
                    let _ = chunks_tx.send(chunk);
                }
                if hearing {
                    say(Event::Hearing(false));
                }
            })
            .map_err(|e| e.to_string())?;
    }
    drop(events_tx);
    Ok(Listener { stop, events })
}

/// Opens the default input device: the stream, the device's name and its sample rate. Every block is mixed to mono
/// and sent on `audio`.
fn open(audio: Sender<Vec<f32>>, say: impl Fn(Event) + Send + Clone + 'static) -> Result<(cpal::Stream, String, u32), String> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or("there is no microphone: connect one, or choose one in the system's sound settings")?;
    let name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "microphone".into());
    let config = device.default_input_config().map_err(|e| format!("the microphone can't be used: {e}"))?;
    let rate = config.sample_rate();
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.config();
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, config, audio, say),
        cpal::SampleFormat::I16 => build::<i16>(&device, config, audio, say),
        cpal::SampleFormat::U16 => build::<u16>(&device, config, audio, say),
        cpal::SampleFormat::I32 => build::<i32>(&device, config, audio, say),
        cpal::SampleFormat::F64 => build::<f64>(&device, config, audio, say),
        cpal::SampleFormat::I8 => build::<i8>(&device, config, audio, say),
        cpal::SampleFormat::U8 => build::<u8>(&device, config, audio, say),
        other => Err(format!("the microphone's sample format ({other}) isn't supported")),
    }?;
    stream.play().map_err(|e| format!("the microphone couldn't start: {e}"))?;
    Ok((stream, name, rate))
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    audio: Sender<Vec<f32>>,
    say: impl Fn(Event) + Send + 'static,
) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    device
        .build_input_stream::<T, _, _>(
            config,
            move |data: &[T], _| {
                let mono: Vec<f32> =
                    data.chunks(channels).map(|frame| frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / frame.len() as f32).collect();
                let _ = audio.send(mono);
            },
            move |e| say(Event::Error(format!("the microphone stopped: {e}"))),
            None,
        )
        .map_err(|e| format!("the microphone couldn't be opened: {e}"))
}

/// What happened while recording a meeting.
#[derive(Clone, Debug, PartialEq)]
pub enum RecordEvent {
    /// The microphone is open and the file is being written.
    Recording { device: String },
    /// The microphone gives only silence (on macOS, what a refused permission looks like).
    NoSound,
    /// Something failed; recording has stopped.
    Error(String),
    /// Recording stopped; the file is complete.
    Saved { path: std::path::PathBuf, seconds: f64 },
}

/// A recording in progress. Dropping it stops recording (the file is still finished).
pub struct Recorder {
    stop: Arc<AtomicBool>,
    events: Receiver<RecordEvent>,
    seconds: Arc<Mutex<f64>>,
}

impl Recorder {
    /// Asks it to stop; the file is finished and [`RecordEvent::Saved`] follows.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Whether [`Recorder::stop`] was called.
    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// How long the recording is so far.
    pub fn seconds(&self) -> f64 {
        *self.seconds.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The events so far.
    pub fn events(&self) -> Vec<RecordEvent> {
        self.events.try_iter().collect()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Records the default input device to a 16-bit mono WAV file at `path` (at the device's rate) until stopped.
pub fn record(path: std::path::PathBuf, wake: Wake) -> Result<Recorder, String> {
    let file = std::fs::File::create(&path).map_err(|e| format!("the recording can't be saved: {e}"))?;
    let stop = Arc::new(AtomicBool::new(false));
    let seconds = Arc::new(Mutex::new(0.0));
    let (events_tx, events) = mpsc::channel();
    let (audio_tx, audio_rx) = mpsc::channel::<Vec<f32>>();
    let (opened_tx, opened_rx) = mpsc::channel::<Result<(String, u32), String>>();
    let say = {
        let tx = Sender::clone(&events_tx);
        let wake = wake.clone();
        move |e: RecordEvent| {
            let _ = tx.send(e);
            wake();
        }
    };
    // Errors from the stream's callback while recording.
    let stream_errors = {
        let say = say.clone();
        move |e: Event| {
            if let Event::Error(m) = e {
                say(RecordEvent::Error(m));
            }
        }
    };
    {
        let stop = stop.clone();
        std::thread::Builder::new()
            .name("turaword-recorder-input".into())
            .spawn(move || {
                let stream = match open(audio_tx, stream_errors) {
                    Ok((stream, name, rate)) => {
                        let _ = opened_tx.send(Ok((name, rate)));
                        stream
                    }
                    Err(e) => {
                        let _ = opened_tx.send(Err(e));
                        return;
                    }
                };
                while !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(30));
                }
                drop(stream);
            })
            .map_err(|e| e.to_string())?;
    }
    let (device, rate) = match opened_rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(opened)) => opened,
        Ok(Err(e)) => return Err(e),
        Err(_) => {
            stop.store(true, Ordering::SeqCst);
            return Err("the microphone didn't open".into());
        }
    };
    let mut writer = crate::decode::WavWriter::new(std::io::BufWriter::new(file), rate).map_err(|e| format!("the recording can't be saved: {e}"))?;
    say(RecordEvent::Recording { device });
    {
        let stop = stop.clone();
        let shown = seconds.clone();
        std::thread::Builder::new()
            .name("turaword-recorder".into())
            .spawn(move || {
                let started = Instant::now();
                let (mut any_sound, mut said_no_sound) = (false, false);
                loop {
                    match audio_rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(block) => {
                            any_sound |= block.iter().any(|s| *s != 0.0);
                            if let Err(e) = writer.push(&block) {
                                say(RecordEvent::Error(format!("the recording can't be saved: {e}")));
                                stop.store(true, Ordering::SeqCst);
                            }
                            *shown.lock().unwrap_or_else(PoisonError::into_inner) = writer.seconds();
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    if !any_sound && !said_no_sound && started.elapsed() > NO_SOUND_AFTER {
                        said_no_sound = true;
                        say(RecordEvent::NoSound);
                    }
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                }
                // What is still on its way from the device goes in too.
                while let Ok(block) = audio_rx.try_recv() {
                    let _ = writer.push(&block);
                }
                let seconds = writer.seconds();
                match writer.finish() {
                    Ok(_) => say(RecordEvent::Saved { path, seconds }),
                    Err(e) => say(RecordEvent::Error(format!("the recording can't be saved: {e}"))),
                }
            })
            .map_err(|e| e.to_string())?;
    }
    drop(events_tx);
    Ok(Recorder { stop, events, seconds })
}
