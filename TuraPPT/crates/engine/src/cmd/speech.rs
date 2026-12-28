//! Transcribe Recording (`crate::speech`): the built-in recogniser's status and model, transcribing an audio file
//! (WAV, MP3, M4A/AAC, Ogg, FLAC…), its progress and Cancel. Desktop only: in the browser every command answers
//! that transcription isn't available there.

use serde_json::{Value, json};

use super::{CommandSpec, always, bad, cmd, str_param};
use crate::{EngineError, Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            query "speech.status",
            "Transcription Status",
            [],
            None,
            "{} → {available, reason?, installed: model id|null, defaultModel, models: [{id, name, state: missing|ready|damaged, problem?, size, sizeText, memory, source, licence}], downloading, download?: {model, done, total}, downloadError?, transcribing, progress: 0..1, languages: [{code, name}], extensions} (available is false in the browser, with the reason)",
            always,
            |s, _| Ok(crate::speech::status(&mut s.speech))
        ),
        cmd!(
            noundo "speech.model",
            "Speech Model",
            [],
            None,
            "{action: download|remove|cancel, model?: base|tiny|small (default base), accept?: bool} → speech.status (download needs accept: true — you agree to fetch the model, its size, source and licence as speech.status lists them; in the window it runs in the background and {started: true} comes back, elsewhere it waits until done)",
            always,
            model
        ),
        cmd!(
            noundo "speech.transcribe",
            "Transcribe Recording",
            [],
            None,
            "{path? | data: base64, language?: tag|auto} → {text, timestamped, language, seconds, segments: [{start, end, text}]} (an audio file: wav, mp3, m4a/aac, ogg, opus, flac, webm; up to 3 hours; in the window it runs in the background: {started: true, seconds}, then speech.progress)",
            always,
            transcribe
        ),
        cmd!(
            query "speech.progress",
            "Transcription Progress",
            [],
            None,
            "{} → {running, progress: 0..1, cancelling?, done?, text?, timestamped?, language?, seconds?, segments?, error?, cancelled?}",
            always,
            |s, _| Ok(crate::speech::progress(&s.speech))
        ),
        cmd!(
            noundo "speech.cancel",
            "Cancel Transcription",
            [],
            None,
            "{} → {cancelled} (stops the transcription after the part being heard, and a model download)",
            always,
            |s, _| Ok(json!({"cancelled": crate::speech::cancel(&mut s.speech)}))
        ),
    ]
}

/// The language param as a Whisper code: `None` for absent, empty or `auto` (detect).
pub fn language(p: &Value) -> Result<Option<String>> {
    match str_param(p, "language").map(str::trim) {
        None | Some("" | "auto") => Ok(None),
        Some(tag) => turappt_speech::whisper_code(tag)
            .map(|c| Some(c.to_string()))
            .ok_or_else(|| bad("speech.transcribe", format!("the speech model doesn't know the language `{tag}`"))),
    }
}

#[cfg(target_arch = "wasm32")]
fn model(_: &mut Session, _: &Value) -> Result<Value> {
    Err(EngineError::Other(turappt_speech::BROWSER.into()))
}

#[cfg(target_arch = "wasm32")]
fn transcribe(_: &mut Session, _: &Value) -> Result<Value> {
    Err(EngineError::Other(turappt_speech::BROWSER.into()))
}

#[cfg(not(target_arch = "wasm32"))]
fn model(s: &mut Session, p: &Value) -> Result<Value> {
    use turappt_speech::store;
    let id = str_param(p, "model").unwrap_or(turappt_speech::DEFAULT_MODEL);
    let m = turappt_speech::model(id).ok_or_else(|| {
        bad("speech.model", format!("`model`: one of {}", turappt_speech::MODELS.iter().map(|m| m.id).collect::<Vec<_>>().join(", ")))
    })?;
    match str_param(p, "action").unwrap_or("") {
        "download" => {
            if p.get("accept").and_then(Value::as_bool) != Some(true) {
                return Err(bad(
                    "speech.model",
                    format!(
                        "downloading {} fetches {} from {} ({} licence): pass \"accept\": true to agree",
                        m.name,
                        turappt_speech::megabytes(m.download_size()),
                        m.source(),
                        m.licence
                    ),
                ));
            }
            if store::downloading() {
                return Err(EngineError::Other("a speech model is already being downloaded".into()));
            }
            if s.speech.background().is_some() {
                crate::speech::start_download(&mut s.speech, m);
                let mut v = crate::speech::status(&mut s.speech);
                v["started"] = json!(true);
                return Ok(v);
            }
            store::download(m, &store::Cancel::new(), &mut |_, _| {}).map_err(EngineError::Other)?;
        }
        "remove" => {
            turappt_speech::unload();
            store::remove(m).map_err(EngineError::Other)?;
        }
        "cancel" => {
            crate::speech::cancel(&mut s.speech);
        }
        _ => return Err(bad("speech.model", "`action`: \"download\", \"remove\" or \"cancel\"")),
    }
    Ok(crate::speech::status(&mut s.speech))
}

#[cfg(not(target_arch = "wasm32"))]
fn transcribe(s: &mut Session, p: &Value) -> Result<Value> {
    let language = language(p)?;
    let bytes = match (str_param(p, "path"), str_param(p, "data")) {
        (Some(path), _) => crate::io::read_file(path).map_err(EngineError::Other)?,
        (None, Some(data)) => super::base64_decode(data).ok_or_else(|| bad("speech.transcribe", "`data` isn't base64"))?,
        (None, None) => return Err(bad("speech.transcribe", "give `path` or `data`")),
    };
    if s.speech.transcribing() {
        return Err(EngineError::Other("a recording is already being transcribed: cancel it first".into()));
    }
    let recognizer = s.speech.recognizer().ok_or_else(|| EngineError::Other(turappt_speech::unavailable()))?;
    let decoded = turappt_speech::audio::decode(&bytes).map_err(EngineError::Other)?;
    let seconds = decoded.seconds();
    if s.speech.background().is_some() {
        crate::speech::start(&mut s.speech, decoded.samples, language, recognizer);
        return Ok(json!({"started": true, "seconds": seconds}));
    }
    crate::speech::run_now(decoded.samples, language, recognizer).map_err(EngineError::Other)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use serde_json::json;
    use turappt_speech::{Recognizer, Transcript};

    use crate::Session;

    /// Answers "heard N seconds" per window; holds while `gate` is set.
    struct Fake {
        gate: Arc<AtomicBool>,
        calls: AtomicUsize,
    }

    impl Recognizer for Fake {
        fn transcribe(&self, samples: &[f32], language: Option<&str>) -> Result<Transcript, String> {
            while self.gate.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(Transcript { text: format!("heard {} seconds", samples.len() / 16_000), language: language.unwrap_or("en").into(), seconds: 0.0 })
        }
        fn name(&self) -> String {
            "fake".into()
        }
    }

    fn session() -> (Session, Arc<AtomicBool>) {
        let gate = Arc::new(AtomicBool::new(false));
        let mut s = Session::with_new();
        s.speech.set_recognizer(Some(Arc::new(Fake { gate: gate.clone(), calls: AtomicUsize::new(0) })));
        (s, gate)
    }

    /// A 16-bit mono WAV of a wavering tone.
    fn wav(rate: u32, seconds: f32) -> Vec<u8> {
        let n = (seconds * rate as f32) as usize;
        let data: Vec<u8> = (0..n)
            .flat_map(|i| {
                let t = i as f32 / rate as f32;
                let x = (0.2 + 0.1 * (t * 9.0).sin()) * (std::f32::consts::TAU * 220.0 * t).sin();
                ((x * 32767.0) as i16).to_le_bytes()
            })
            .collect();
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        for v in [1u16, 1] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * 2).to_le_bytes());
        for v in [2u16, 16] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    #[test]
    fn a_recording_file_is_transcribed_headless() {
        let (mut s, _) = session();
        let path = std::env::temp_dir().join(format!("turappt-speech-cmd-{}.wav", std::process::id()));
        std::fs::write(&path, wav(44_100, 5.0)).unwrap();
        let v = s.execute("speech.transcribe", &json!({"path": path.to_str().unwrap(), "language": "hi-IN"})).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(v["text"], "heard 5 seconds");
        assert_eq!(v["language"], "hi");
        assert!((v["seconds"].as_f64().unwrap() - 5.0).abs() < 0.01);
        assert_eq!(v["timestamped"], "[00:00] heard 5 seconds");
        assert_eq!(v["segments"][0]["start"], 0.0);
    }

    #[test]
    fn bad_input_is_refused_with_a_message() {
        let (mut s, _) = session();
        assert!(s.execute("speech.transcribe", &json!({})).unwrap_err().to_string().contains("`path` or `data`"));
        let e = s.execute("speech.transcribe", &json!({"data": "AAAA", "language": "tlh"})).unwrap_err().to_string();
        assert!(e.contains("language"), "{e}");
        let e = s.execute("speech.transcribe", &json!({"data": "AAAAAAAAAAAA"})).unwrap_err().to_string();
        assert!(e.contains("couldn't be read"), "{e}");
        let e = s.execute("speech.model", &json!({"action": "download"})).unwrap_err().to_string();
        assert!(e.contains("accept"), "{e}");
        assert!(s.execute("speech.model", &json!({"action": "download", "model": "huge", "accept": true})).is_err());
    }

    #[test]
    fn in_the_window_it_runs_in_the_background_with_progress_and_cancel() {
        let (mut s, gate) = session();
        let ticks = Arc::new(AtomicUsize::new(0));
        let t = ticks.clone();
        s.speech.set_background(Some(Arc::new(move || {
            t.fetch_add(1, Ordering::SeqCst);
        })));
        let data = crate::cmd::base64_encode(&wav(16_000, 70.0));
        gate.store(true, Ordering::SeqCst);
        let v = s.execute("speech.transcribe", &json!({"data": data})).unwrap();
        assert_eq!(v["started"], true);
        let p = s.execute("speech.progress", &json!({})).unwrap();
        assert_eq!(p["running"], true);
        assert!(s.execute("speech.status", &json!({})).unwrap()["transcribing"].as_bool().unwrap());
        assert!(s.execute("speech.transcribe", &json!({"data": data})).is_err(), "one at a time");
        assert_eq!(s.execute("speech.cancel", &json!({})).unwrap()["cancelled"], true);
        gate.store(false, Ordering::SeqCst);
        let p = wait(&mut s);
        assert_eq!(p["cancelled"], true, "{p}");
        assert!(ticks.load(Ordering::SeqCst) >= 1);

        // Run again to the end.
        s.execute("speech.transcribe", &json!({"data": data})).unwrap();
        let p = wait(&mut s);
        assert_eq!(p["done"], true);
        assert_eq!(p["progress"], 1.0);
        assert!(p["text"].as_str().unwrap().starts_with("heard "), "{p}");
        assert!(p["segments"].as_array().unwrap().len() >= 3, "70 s is heard in windows of at most 28 s");
    }

    fn wait(s: &mut Session) -> serde_json::Value {
        for _ in 0..5000 {
            let p = s.execute("speech.progress", &json!({})).unwrap();
            if p["running"] == false {
                return p;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the transcription didn't end");
    }

    #[test]
    fn status_lists_models_and_languages() {
        let (mut s, _) = session();
        let v = s.execute("speech.status", &json!({})).unwrap();
        assert_eq!(v["available"], true);
        assert_eq!(v["installed"], "custom");
        assert!(v["models"].as_array().unwrap().iter().any(|m| m["id"] == "base"));
        assert!(v["languages"].as_array().unwrap().iter().any(|l| l["code"] == "en"));
        assert!(v["extensions"].as_array().unwrap().iter().any(|e| e == "m4a"));
        assert!(turappt_speech::BROWSER.contains("browser"));
    }
}
