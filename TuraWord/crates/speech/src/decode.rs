//! Recordings for Transcribe Recording: an audio file's bytes to 16 kHz mono, the rate the model hears.
//!
//! craft-audio's native decoders read WAV and AIFF, MP3, AAC and ALAC in M4A/MP4, and Opus in Ogg or WebM/Matroska;
//! its own FLAC and Vorbis decoders read FLAC and Ogg Vorbis files. (craft-audio's symphonia fallback is left off: it
//! is MPL-2.0.) Long recordings are decoded block by block, mixed to mono and resampled as they come
//! ([`crate::resample::Stream`]), so a two-hour meeting is never held at its own rate.

use craft_audio::{AudioBuffer, DecodeOptions, Decoder};

use crate::mel::SAMPLE_RATE;
use crate::resample::{Stream, resample};

/// The largest file read, in bytes.
pub const MAX_FILE: u64 = 1 << 30;
/// The longest recording transcribed, in seconds (three hours).
pub const MAX_SECONDS: f64 = 3.0 * 3600.0;
/// The file extensions offered when picking a recording.
pub const EXTENSIONS: [&str; 12] = ["wav", "mp3", "m4a", "mp4", "aac", "ogg", "oga", "opus", "flac", "webm", "aif", "aiff"];

/// A decoded recording.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Audio {
    /// 16 kHz mono, −1..1.
    pub samples: Vec<f32>,
    /// How long it plays.
    pub seconds: f64,
}

fn mono(channels: &[Vec<f32>]) -> Vec<f32> {
    match channels {
        [] => Vec::new(),
        [one] => one.clone(),
        many => {
            let n = many.iter().map(Vec::len).min().unwrap_or(0);
            let k = many.len() as f32;
            (0..n).map(|i| many.iter().map(|c| c[i]).sum::<f32>() / k).collect()
        }
    }
}

fn finished(samples: Vec<f32>) -> Result<Audio, String> {
    if samples.is_empty() {
        return Err("the recording holds no sound".into());
    }
    let seconds = samples.len() as f64 / f64::from(SAMPLE_RATE);
    Ok(Audio { samples, seconds })
}

fn too_long(frames: u64, rate: u32) -> bool {
    rate == 0 || frames as f64 / f64::from(rate) > MAX_SECONDS
}

const TOO_LONG: &str = "the recording is longer than three hours: split it into shorter recordings";

/// A whole decoded buffer at `rate`, as 16 kHz mono.
fn whole(channels: &[Vec<f32>], rate: u32) -> Result<Audio, String> {
    let m = mono(channels);
    if too_long(m.len() as u64, rate) {
        return Err(TOO_LONG.into());
    }
    finished(resample(&m, rate, SAMPLE_RATE))
}

fn is_ogg_vorbis(bytes: &[u8]) -> bool {
    bytes.starts_with(b"OggS") && bytes.get(..200).is_some_and(|head| head.windows(7).any(|w| w == b"\x01vorbis"))
}

fn is_flac(bytes: &[u8]) -> bool {
    // An ID3v2 tag in front: its size is four 7-bit bytes after a 10-byte header.
    let start = if bytes.starts_with(b"ID3") {
        bytes.get(6..10).map_or(0, |b| b.iter().fold(0usize, |n, x| (n << 7) | usize::from(x & 0x7F)) + 10)
    } else {
        0
    };
    bytes.get(start..start.saturating_add(4)) == Some(b"fLaC".as_slice())
}

/// Decodes a recording (`ext_hint`: the file's extension, a help for raw streams such as `.aac`).
pub fn decode(bytes: &[u8], ext_hint: Option<&str>) -> Result<Audio, String> {
    if bytes.len() as u64 > MAX_FILE {
        return Err("the recording is larger than 1 GB: split it into shorter recordings".into());
    }
    if is_flac(bytes) {
        let d = craft_audio::flac::decode(bytes).map_err(|e| format!("the FLAC file can't be read: {e}"))?;
        let scale = 2f32.powi(i32::from(d.info.bits_per_sample.saturating_sub(1)));
        let channels: Vec<Vec<f32>> = d.channels.iter().map(|c| c.iter().map(|v| *v as f32 / scale).collect()).collect();
        return whole(&channels, d.info.sample_rate);
    }
    if is_ogg_vorbis(bytes) {
        let d = craft_audio::vorbis::decoder::decode_ogg(bytes).map_err(|e| format!("the Ogg Vorbis file can't be read: {e}"))?;
        return whole(&d.channels, d.sample_rate);
    }
    let opts = DecodeOptions::default().with_max_samples((MAX_SECONDS * 96_000.0 * 2.0) as u64);
    let mut d = Decoder::from_bytes(bytes, ext_hint, &opts).map_err(explain)?;
    let rate = d.info().sample_rate;
    if d.length_known() && too_long(d.info().frames, rate) {
        return Err(TOO_LONG.into());
    }
    let mut stream: Option<(u32, Stream)> = None;
    let mut out = Vec::new();
    let mut frames = 0u64;
    while let Some(AudioBuffer { sample_rate, channels }) = d.next_block().map_err(explain)? {
        if stream.as_ref().is_some_and(|(r, _)| *r != sample_rate) {
            return Err("the recording changes its sample rate part way: convert it to WAV first".into());
        }
        let (_, s) = stream.get_or_insert_with(|| (sample_rate, Stream::new(sample_rate, SAMPLE_RATE)));
        let m = mono(&channels);
        frames += m.len() as u64;
        if too_long(frames, sample_rate) {
            return Err(TOO_LONG.into());
        }
        out.extend(s.push(&m));
    }
    if let Some((_, s)) = &mut stream {
        out.extend(s.finish());
    }
    finished(out)
}

fn explain(e: craft_audio::AudioError) -> String {
    match e {
        craft_audio::AudioError::Unsupported(_) => {
            "this kind of recording can't be read: use WAV, MP3, M4A (AAC), Ogg (Opus or Vorbis), FLAC or WebM (Opus)".into()
        }
        craft_audio::AudioError::TooLarge(_) => TOO_LONG.into(),
        other => format!("the recording can't be read: {other}"),
    }
}

/// Writes mono samples at `rate` as a 16-bit PCM WAV file, a block at a time ([`WavWriter::push`]); the sizes in
/// the header are filled in by [`WavWriter::finish`].
pub struct WavWriter<W: std::io::Write + std::io::Seek> {
    out: W,
    rate: u32,
    samples: u64,
}

impl<W: std::io::Write + std::io::Seek> WavWriter<W> {
    /// Starts a file at `rate` Hz.
    pub fn new(mut out: W, rate: u32) -> std::io::Result<Self> {
        out.write_all(&header(rate, 0))?;
        Ok(Self { out, rate, samples: 0 })
    }

    /// Appends `block` (−1..1).
    pub fn push(&mut self, block: &[f32]) -> std::io::Result<()> {
        let bytes: Vec<u8> = block.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()).collect();
        self.out.write_all(&bytes)?;
        self.samples += block.len() as u64;
        Ok(())
    }

    /// How long it is so far.
    pub fn seconds(&self) -> f64 {
        self.samples as f64 / f64::from(self.rate.max(1))
    }

    /// Fills in the header; gives back the writer.
    pub fn finish(mut self) -> std::io::Result<W> {
        let data = u32::try_from(self.samples * 2).unwrap_or(u32::MAX - 36);
        self.out.seek(std::io::SeekFrom::Start(0))?;
        self.out.write_all(&header(self.rate, data))?;
        self.out.seek(std::io::SeekFrom::End(0))?;
        self.out.flush()?;
        Ok(self.out)
    }
}

fn header(rate: u32, data: u32) -> Vec<u8> {
    let mut h = Vec::with_capacity(44);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&data.saturating_add(36).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes());
    h.extend_from_slice(&rate.to_le_bytes());
    h.extend_from_slice(&rate.saturating_mul(2).to_le_bytes());
    h.extend_from_slice(&2u16.to_le_bytes());
    h.extend_from_slice(&16u16.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&data.to_le_bytes());
    h
}

#[cfg(test)]
mod tests {
    use craft_audio::{EncodeFormat, EncodeOptions, encode};

    use super::*;

    fn tone(rate: u32, channels: usize, seconds: f64) -> AudioBuffer {
        let n = (seconds * f64::from(rate)) as usize;
        let c: Vec<f32> = (0..n).map(|i| (std::f64::consts::TAU * 440.0 * i as f64 / f64::from(rate)).sin() as f32 * 0.4).collect();
        AudioBuffer { sample_rate: rate, channels: vec![c; channels] }
    }

    /// Sign changes per second / 2: the frequency of a pure tone.
    fn frequency(x: &[f32]) -> f64 {
        let crossings = x.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
        crossings as f64 / 2.0 / (x.len() as f64 / f64::from(SAMPLE_RATE))
    }

    fn check(audio: &Audio, seconds: f64, what: &str) {
        assert!((audio.seconds - seconds).abs() < 0.15, "{what}: {} s", audio.seconds);
        let middle = &audio.samples[audio.samples.len() / 4..audio.samples.len() * 3 / 4];
        assert!((frequency(middle) - 440.0).abs() < 6.0, "{what}: the pitch is kept, {}", frequency(middle));
    }

    #[test]
    fn wav_flac_vorbis_and_mp3_become_16_khz_mono() {
        let buf = tone(44_100, 2, 2.0);
        for (format, ext) in [(EncodeFormat::Wav, "wav"), (EncodeFormat::Flac, "flac"), (EncodeFormat::Ogg, "ogg"), (EncodeFormat::Mp3, "mp3")] {
            let bytes = encode(&buf, &EncodeOptions::new(format)).unwrap();
            let audio = decode(&bytes, Some(ext)).unwrap_or_else(|e| panic!("{ext}: {e}"));
            check(&audio, 2.0, ext);
        }
    }

    #[test]
    fn what_isnt_a_recording_is_refused_in_words() {
        assert!(decode(b"hello, this is text", Some("txt")).is_err());
        let silent = encode(&AudioBuffer::new(16_000, 1, 0), &EncodeOptions::new(EncodeFormat::Wav)).unwrap();
        assert!(decode(&silent, Some("wav")).is_err(), "no sound");
    }

    #[test]
    fn the_wav_writer_makes_a_file_the_decoder_reads_back() {
        let mut w = WavWriter::new(std::io::Cursor::new(Vec::new()), 48_000).unwrap();
        let t = tone(48_000, 1, 1.5);
        for block in t.channels[0].chunks(480) {
            w.push(block).unwrap();
        }
        assert!((w.seconds() - 1.5).abs() < 0.01);
        let bytes = w.finish().unwrap().into_inner();
        check(&decode(&bytes, Some("wav")).unwrap(), 1.5, "recorded");
    }
}
