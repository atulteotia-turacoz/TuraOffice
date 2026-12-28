//! A recording (WAV, MP3, AAC/M4A, FLAC, Ogg Vorbis or Opus, WebM…) as the model hears it: mono, 16 kHz, −1..1.
//!
//! Most formats are read with symphonia packet by packet: each packet is mixed down to mono at once and every
//! ten seconds of it are resampled to 16 kHz ([`crate::resample`]), so a long meeting never sits in memory at its
//! original rate and channel count. Opus, which symphonia doesn't decode, goes through TuraPPT's own decoder in
//! `turappt-media` (whole, then mixed down). A recording longer than [`MAX_SECONDS`] or a file larger than
//! [`MAX_BYTES`] is refused with a message rather than cut short quietly.

use std::io::Cursor;
use std::sync::Arc;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use turappt_media::Container;

use crate::mel::SAMPLE_RATE;
use crate::resample::resample;

/// The longest recording transcribed: three hours.
pub const MAX_SECONDS: f64 = 3.0 * 3600.0;
/// The largest file read: 2 GB.
pub const MAX_BYTES: usize = 2_000_000_000;
/// Seconds of source audio resampled at a time.
const BLOCK_SECONDS: usize = 10;
/// Demux errors in a row after which a file is taken to have no more audio.
const MAX_DEMUX_ERRORS: u32 = 64;

/// A recording ready for the recogniser.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decoded {
    /// Mono samples at 16 kHz.
    pub samples: Vec<f32>,
    /// The file's own sample rate and channel count.
    pub source_rate: u32,
    pub source_channels: u16,
}

impl Decoded {
    /// How long the recording is.
    pub fn seconds(&self) -> f64 {
        self.samples.len() as f64 / f64::from(SAMPLE_RATE)
    }
}

/// The file extensions the Transcribe Recording dialog offers.
pub const EXTENSIONS: &[&str] = &["wav", "mp3", "m4a", "aac", "mp4", "ogg", "oga", "opus", "flac", "webm", "aif", "aiff", "caf"];

fn too_long() -> String {
    format!("the recording is longer than {} hours: split it and transcribe the parts", MAX_SECONDS / 3600.0)
}

/// Decodes `bytes` (a whole audio file) to 16 kHz mono.
pub fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    if bytes.len() > MAX_BYTES {
        return Err("the recording is too large to transcribe (more than 2 GB)".into());
    }
    if bytes.is_empty() {
        return Err("the recording is empty".into());
    }
    let container = Container::sniff(bytes);
    if container == Container::Asf {
        return Err("Windows Media Audio (WMA) recordings can't be read: save the recording as MP3, M4A or WAV".into());
    }
    let owned: Arc<Vec<u8>> = Arc::new(bytes.to_vec());
    let hint = container.name();
    let streamed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| stream(&owned, hint)))
        .unwrap_or_else(|_| Err(Failure::Unreadable("the audio could not be read".into())));
    match streamed {
        Ok(d) => Ok(d),
        Err(Failure::TooLong) => Err(too_long()),
        // Opus (Ogg or WebM), which symphonia can't decode.
        Err(Failure::Unreadable(why)) if matches!(container, Container::Ogg | Container::Matroska) => {
            whole(&owned).map_err(|e| format!("{why}; {e}"))
        }
        Err(Failure::Unreadable(why)) => Err(format!("the recording couldn't be read: {why}")),
    }
}

enum Failure {
    TooLong,
    Unreadable(String),
}

/// Through `turappt-media` (whole), then mixed down and resampled.
fn whole(bytes: &Arc<Vec<u8>>) -> Result<Decoded, String> {
    let pcm = turappt_media::audio::decode(bytes).map_err(|e| format!("the recording couldn't be read: {e}"))?;
    if pcm.duration() > MAX_SECONDS {
        return Err(too_long());
    }
    let channels = usize::from(pcm.channels.max(1));
    let mono: Vec<f32> = pcm.samples.chunks(channels).map(|f| f.iter().sum::<f32>() / f.len() as f32).collect();
    let samples = resample(&mono, pcm.rate, SAMPLE_RATE);
    if samples.is_empty() {
        return Err("the recording holds no audio".into());
    }
    Ok(Decoded { samples, source_rate: pcm.rate, source_channels: pcm.channels })
}

/// Bytes as a symphonia source without copying them.
struct Shared(Arc<Vec<u8>>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// Collects mono audio at the source rate and resamples it to 16 kHz a block at a time.
struct Sink {
    rate: u32,
    pending: Vec<f32>,
    out: Vec<f32>,
    frames: u64,
}

impl Sink {
    fn push(&mut self, interleaved: &[f32], channels: usize) -> Result<(), Failure> {
        let channels = channels.max(1);
        for frame in interleaved.chunks(channels) {
            self.pending.push(frame.iter().sum::<f32>() / frame.len() as f32);
        }
        self.frames += (interleaved.len() / channels) as u64;
        if self.frames as f64 / f64::from(self.rate.max(1)) > MAX_SECONDS {
            return Err(Failure::TooLong);
        }
        if self.pending.len() >= BLOCK_SECONDS * self.rate as usize {
            self.flush();
        }
        Ok(())
    }

    fn flush(&mut self) {
        if !self.pending.is_empty() {
            self.out.extend(resample(&self.pending, self.rate, SAMPLE_RATE));
            self.pending.clear();
        }
    }
}

fn unreadable(e: SymError) -> Failure {
    Failure::Unreadable(match e {
        SymError::Unsupported(what) => format!("this audio format isn't supported ({what})"),
        other => other.to_string(),
    })
}

fn stream(bytes: &Arc<Vec<u8>>, ext: &str) -> Result<Decoded, Failure> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(Shared(bytes.clone()))), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    if ext != "unknown" {
        hint.with_extension(ext);
    }
    let opts = FormatOptions { enable_gapless: true, ..Default::default() };
    let probed = symphonia::default::get_probe().format(&hint, mss, &opts, &MetadataOptions::default()).map_err(unreadable)?;
    let mut format = probed.format;
    let codecs = symphonia::default::get_codecs();
    let (track_id, mut decoder) = format
        .tracks()
        .iter()
        .filter(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .find_map(|t| codecs.make(&t.codec_params, &DecoderOptions::default()).ok().map(|d| (t.id, d)))
        .ok_or_else(|| Failure::Unreadable("it has no audio track that can be decoded".into()))?;
    let mut sink: Option<Sink> = None;
    let mut channels = 0usize;
    let mut buf: Option<SampleBuffer<f32>> = None;
    let mut demux_errors = 0u32;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => {
                demux_errors = 0;
                p
            }
            Err(SymError::IoError(_) | SymError::ResetRequired) => break,
            Err(SymError::DecodeError(_)) => {
                demux_errors += 1;
                if demux_errors > MAX_DEMUX_ERRORS {
                    break;
                }
                continue;
            }
            Err(e) if sink.is_none() => return Err(unreadable(e)),
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else { continue };
        let spec = *decoded.spec();
        let ch = spec.channels.count();
        if decoded.frames() == 0 || spec.rate == 0 {
            continue;
        }
        let s = sink.get_or_insert_with(|| {
            channels = ch;
            Sink { rate: spec.rate, pending: Vec::new(), out: Vec::new(), frames: 0 }
        });
        if ch != channels || spec.rate != s.rate {
            continue;
        }
        let need = decoded.capacity() as u64;
        if buf.as_ref().is_none_or(|b| (b.capacity() as u64) < need * ch as u64) {
            buf = Some(SampleBuffer::<f32>::new(need, spec));
        }
        if let Some(b) = buf.as_mut() {
            b.copy_interleaved_ref(decoded);
            s.push(b.samples(), ch)?;
        }
    }
    let mut s = sink.ok_or_else(|| Failure::Unreadable("it holds no audio".into()))?;
    s.flush();
    if s.out.is_empty() {
        return Err(Failure::Unreadable("it holds no audio".into()));
    }
    Ok(Decoded { samples: s.out, source_rate: s.rate, source_channels: u16::try_from(channels).unwrap_or(u16::MAX) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WAV file: `channels` interleaved, as 16-bit PCM (`float` false) or 32-bit float.
    pub(crate) fn wav(rate: u32, channels: u16, frames: &[Vec<f32>], float: bool) -> Vec<u8> {
        let bits: u16 = if float { 32 } else { 16 };
        let block = channels * bits / 8;
        let mut data = Vec::new();
        for f in frames {
            for &x in f {
                if float {
                    data.extend_from_slice(&x.to_le_bytes());
                } else {
                    data.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
                }
            }
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&(if float { 3u16 } else { 1u16 }).to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
        out.extend_from_slice(&block.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    fn tone(rate: u32, seconds: f32, hz: f32, amp: f32) -> Vec<f32> {
        (0..(seconds * rate as f32) as usize).map(|i| amp * (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin()).collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }

    #[test]
    fn stereo_pcm16_at_44k_becomes_16k_mono() {
        let left = tone(44_100, 12.5, 440.0, 0.5);
        let frames: Vec<Vec<f32>> = left.iter().map(|&l| vec![l, l]).collect();
        let d = decode(&wav(44_100, 2, &frames, false)).unwrap();
        assert_eq!((d.source_rate, d.source_channels), (44_100, 2));
        assert!((d.seconds() - 12.5).abs() < 0.01, "{}", d.seconds());
        // A sine of amplitude 0.5 has an RMS of 0.354; both channels the same, so the mix keeps it.
        let level = rms(&d.samples[16_000..d.samples.len() - 16_000]);
        assert!((level - 0.354).abs() < 0.01, "{level}");
    }

    #[test]
    fn opposite_channels_cancel_in_the_mix_and_float_wav_reads() {
        let x = tone(48_000, 2.0, 300.0, 0.4);
        let frames: Vec<Vec<f32>> = x.iter().map(|&s| vec![s, -s]).collect();
        let d = decode(&wav(48_000, 2, &frames, true)).unwrap();
        assert!(rms(&d.samples) < 1e-3, "left and right cancel");
        let mono: Vec<Vec<f32>> = x.iter().map(|&s| vec![s]).collect();
        let d = decode(&wav(48_000, 1, &mono, true)).unwrap();
        assert_eq!(d.samples.len(), 32_000);
        assert!((rms(&d.samples[1000..31_000]) - 0.283).abs() < 0.01);
    }

    #[test]
    fn audio_already_at_16k_is_kept_as_it_is() {
        let x = tone(16_000, 1.0, 200.0, 0.25);
        let mono: Vec<Vec<f32>> = x.iter().map(|&s| vec![s]).collect();
        let d = decode(&wav(16_000, 1, &mono, true)).unwrap();
        assert_eq!(d.samples, x);
    }

    /// A FLAC file of 16-bit mono samples in VERBATIM subframes (the simplest valid FLAC).
    fn flac(rate: u32, x: &[f32]) -> Vec<u8> {
        fn crc8(b: &[u8]) -> u8 {
            b.iter().fold(0u8, |mut c, &v| {
                c ^= v;
                for _ in 0..8 {
                    c = if c & 0x80 != 0 { (c << 1) ^ 0x07 } else { c << 1 };
                }
                c
            })
        }
        fn crc16(b: &[u8]) -> u16 {
            b.iter().fold(0u16, |mut c, &v| {
                c ^= u16::from(v) << 8;
                for _ in 0..8 {
                    c = if c & 0x8000 != 0 { (c << 1) ^ 0x8005 } else { c << 1 };
                }
                c
            })
        }
        const BLOCK: usize = 4096;
        let mut out = b"fLaC".to_vec();
        out.extend_from_slice(&[0x80, 0, 0, 34]);
        out.extend_from_slice(&(BLOCK as u16).to_be_bytes());
        out.extend_from_slice(&(BLOCK as u16).to_be_bytes());
        out.extend_from_slice(&[0; 6]);
        let packed = (u64::from(rate) << 44) | (15u64 << 36) | x.len() as u64;
        out.extend_from_slice(&packed.to_be_bytes());
        out.extend_from_slice(&[0; 16]);
        for (n, block) in x.chunks(BLOCK).enumerate() {
            assert!(n < 128, "one-byte frame numbers only");
            let mut f = vec![0xFF, 0xF8, 0x70, 0x08, n as u8];
            f.extend_from_slice(&((block.len() - 1) as u16).to_be_bytes());
            f.push(crc8(&f));
            f.push(0x02);
            for &v in block {
                f.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_be_bytes());
            }
            let c = crc16(&f);
            f.extend_from_slice(&c.to_be_bytes());
            out.extend_from_slice(&f);
        }
        out
    }

    #[test]
    fn flac_is_read_and_resampled() {
        let x = tone(22_050, 3.0, 440.0, 0.5);
        let d = decode(&flac(22_050, &x)).unwrap();
        assert_eq!((d.source_rate, d.source_channels), (22_050, 1));
        assert!((d.seconds() - 3.0).abs() < 0.01, "{}", d.seconds());
        assert!((rms(&d.samples[2000..46_000]) - 0.354).abs() < 0.01);
    }

    #[test]
    fn garbage_empty_and_wma_are_refused_with_a_message() {
        assert!(decode(b"").unwrap_err().contains("empty"));
        let junk: Vec<u8> = (0..4000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let e = decode(&junk).unwrap_err();
        assert!(e.contains("couldn't be read"), "{e}");
        // The ASF header GUID.
        let mut asf = vec![0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C];
        asf.resize(200, 0);
        assert!(decode(&asf).unwrap_err().contains("WMA"));
        // A WAV header with no samples.
        assert!(decode(&wav(16_000, 1, &[], false)).is_err());
    }
}
