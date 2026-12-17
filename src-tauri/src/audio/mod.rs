//! Recording. Two tracks: the microphone (you) and, on macOS, the system
//! audio (the remote side of a Teams/Zoom call). Each is mixed to mono,
//! resampled to 16 kHz (what Whisper expects) and appended to
//! `media/audio/<meeting>[.system].pcm` (16-bit), padded with silence so both
//! stay on the wall clock. When the meeting stops, or at the next launch after
//! a crash, each is encoded to Opus (~11 MB per hour of speech) and removed.

pub mod opus;
pub mod recorder;
#[cfg(target_os = "macos")]
pub mod system;

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::error::AppResult;

/// The rate everything is stored and transcribed at.
pub const RATE: u32 = 16_000;

pub fn dir(profile: &Path) -> PathBuf {
    profile.join("media").join("audio")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Track {
    /// Your microphone.
    Mic,
    /// What the Mac plays: the remote side of a call.
    System,
}

impl Track {
    fn suffix(self) -> &'static str {
        match self {
            Track::Mic => "",
            Track::System => ".system",
        }
    }
}

pub fn pcm_path(profile: &Path, meeting_id: &str, track: Track) -> PathBuf {
    dir(profile).join(format!("{meeting_id}{}.pcm", track.suffix()))
}

/// Relative to the profile. The mic track is `meeting.audio_path`; the system
/// track sits next to it by this naming convention.
pub fn opus_relative(meeting_id: &str, track: Track) -> String {
    format!("media/audio/{meeting_id}{}.opus", track.suffix())
}

/// Appends 16 kHz samples, padding with silence whenever the stream has
/// fallen behind the wall clock (system audio only arrives while something
/// plays), so both tracks line up and timestamps match across them.
pub struct AlignedWriter {
    file: File,
    start: Instant,
    written: u64,
}

/// Gaps shorter than this are normal jitter, not silence.
const PAD_THRESHOLD: u64 = RATE as u64 / 4;

impl AlignedWriter {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        Ok(Self {
            file: OpenOptions::new().create(true).append(true).open(path)?,
            start: Instant::now(),
            written: 0,
        })
    }

    fn expected(&self) -> u64 {
        (self.start.elapsed().as_secs_f64() * f64::from(RATE)) as u64
    }

    fn pad_to(&mut self, target: u64) -> std::io::Result<()> {
        if target > self.written {
            let n = (target - self.written) as usize;
            self.file.write_all(&vec![0u8; n * 2])?;
            self.written = target;
        }
        Ok(())
    }

    /// Writes a chunk that just arrived (so it ends "now").
    pub fn write(&mut self, chunk: &[f32]) -> std::io::Result<()> {
        let starts_at = self.expected().saturating_sub(chunk.len() as u64);
        if starts_at > self.written + PAD_THRESHOLD {
            self.pad_to(starts_at)?;
        }
        self.file.write_all(&to_i16(chunk))?;
        self.written += chunk.len() as u64;
        Ok(())
    }

    pub fn samples(&self) -> u64 {
        self.written
    }

    /// Pads to the session's full length and flushes.
    pub fn finish(mut self) -> std::io::Result<()> {
        let end = self.expected();
        self.pad_to(end)?;
        self.file.flush()
    }
}

/// Converts interleaved device samples at any rate and channel count into
/// 16 kHz mono, keeping fractional position across calls so chunk boundaries
/// don't click. Linear interpolation is plenty for speech recognition.
pub struct Downmixer {
    in_rate: f64,
    channels: usize,
    /// Position of the next output sample, in input frames, relative to `prev`.
    pos: f64,
    prev: f32,
}

impl Downmixer {
    pub fn new(in_rate: u32, channels: u16) -> Self {
        Self {
            in_rate: f64::from(in_rate),
            channels: usize::from(channels.max(1)),
            pos: 0.0,
            prev: 0.0,
        }
    }

    pub fn process(&mut self, interleaved: &[f32], out: &mut Vec<f32>) {
        let mono: Vec<f32> = interleaved
            .chunks(self.channels)
            .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32)
            .collect();
        if mono.is_empty() {
            return;
        }
        let step = self.in_rate / f64::from(RATE);
        // Frame -1 is `prev` (the last frame of the previous chunk).
        let at = |i: isize| if i < 0 { self.prev } else { mono[i as usize] };
        while self.pos < (mono.len() - 1) as f64 + 1.0 - 1e-9 {
            let i = self.pos.floor();
            let frac = (self.pos - i) as f32;
            let (a, b) = (at(i as isize - 1), at(i as isize));
            out.push(a + (b - a) * frac);
            self.pos += step;
        }
        self.pos -= mono.len() as f64;
        self.prev = *mono.last().expect("non-empty");
    }
}

pub fn to_i16(samples: &[f32]) -> Vec<u8> {
    samples
        .iter()
        .flat_map(|s| ((s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16).to_le_bytes())
        .collect()
}

pub fn from_i16(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| f32::from(i16::from_le_bytes(*b)) / f32::from(i16::MAX))
        .collect()
}

/// 16 kHz mono samples as a WAV file.
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data = to_i16(samples);
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend(b"RIFF");
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes()); // PCM
    out.extend(1u16.to_le_bytes()); // mono
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes()); // bytes per second
    out.extend(2u16.to_le_bytes()); // bytes per frame
    out.extend(16u16.to_le_bytes()); // bits
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

fn finalize_track(profile: &Path, meeting_id: &str, track: Track) -> AppResult<Option<String>> {
    let pcm = pcm_path(profile, meeting_id, track);
    let rel = opus_relative(meeting_id, track);
    let out = profile.join(&rel);
    let Ok(bytes) = fs::read(&pcm) else {
        return Ok(out.exists().then_some(rel));
    };
    let mut samples = if out.exists() {
        opus::decode_file(&out)?
    } else {
        vec![]
    };
    samples.extend(from_i16(&bytes));
    if samples.is_empty() {
        fs::remove_file(&pcm)?;
        return Ok(None);
    }
    let tmp = out.with_extension("opus.partial");
    opus::encode_file(&samples, &tmp)?;
    fs::rename(&tmp, &out)?;
    fs::remove_file(&pcm)?;
    Ok(Some(rel))
}

/// Encodes the meeting's pending PCM tracks into their Opus files (appending
/// to any earlier recording of the same meeting) and removes the PCM.
/// Returns the path to store as `meeting.audio_path` (the mic track, or the
/// system track if only that exists), or None if nothing was recorded.
pub fn finalize(profile: &Path, meeting_id: &str) -> AppResult<Option<String>> {
    let mic = finalize_track(profile, meeting_id, Track::Mic)?;
    let system = finalize_track(profile, meeting_id, Track::System)?;
    Ok(mic.or(system))
}

/// Whether a recording is waiting to be encoded.
pub fn has_pending(profile: &Path, meeting_id: &str) -> bool {
    [Track::Mic, Track::System]
        .iter()
        .any(|t| pcm_path(profile, meeting_id, *t).exists())
}

/// Samples already encoded for a track; 0 if there's no file yet.
pub fn encoded_samples(profile: &Path, meeting_id: &str, track: Track) -> AppResult<usize> {
    let path = profile.join(opus_relative(meeting_id, track));
    if !path.exists() {
        return Ok(0);
    }
    Ok(opus::decode_file(&path)?.len())
}

/// The system track for a meeting's recording, if one was captured.
pub fn system_track(profile: &Path, meeting_id: &str) -> Option<PathBuf> {
    let p = profile.join(opus_relative(meeting_id, Track::System));
    p.exists().then_some(p)
}

/// Meetings with PCM left over from a crash, to finalize at startup.
pub fn pending(profile: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir(profile)) else {
        return vec![];
    };
    let mut ids: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".pcm")?;
            Some(id.strip_suffix(".system").unwrap_or(id).to_string())
        })
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, channels: u16, secs: f32) -> Vec<f32> {
        let n = (rate as f32 * secs) as usize;
        (0..n)
            .flat_map(|i| {
                let v = (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5;
                std::iter::repeat_n(v, channels as usize)
            })
            .collect()
    }

    #[test]
    fn downmix_keeps_duration_across_chunks() {
        for (rate, ch) in [(48_000, 2), (44_100, 1), (16_000, 1)] {
            let input = tone(rate, ch, 1.0);
            let mut d = Downmixer::new(rate, ch);
            let mut out = Vec::new();
            for chunk in input.chunks(ch as usize * 441) {
                d.process(chunk, &mut out);
            }
            let diff = (out.len() as i64 - i64::from(RATE)).abs();
            assert!(diff <= 2, "{rate} Hz x{ch}: {} samples", out.len());
            assert!(out.iter().all(|s| s.abs() <= 0.5001));
        }
    }

    #[test]
    fn i16_round_trip() {
        let s = vec![0.0, 0.5, -0.5, 1.0, -1.0, 2.0];
        let back = from_i16(&to_i16(&s));
        assert!((back[1] - 0.5).abs() < 1e-3);
        assert!((back[5] - 1.0).abs() < 1e-3); // clamped
    }

    #[test]
    fn finalize_encodes_and_appends() {
        let profile = std::env::temp_dir().join(format!("fm-audio-{}", crate::util::new_id()));
        fs::create_dir_all(dir(&profile)).unwrap();
        assert_eq!(finalize(&profile, "m1").unwrap(), None);

        fs::write(
            pcm_path(&profile, "m1", Track::Mic),
            to_i16(&tone(RATE, 1, 2.0)),
        )
        .unwrap();
        assert_eq!(pending(&profile), vec!["m1".to_string()]);
        let rel = finalize(&profile, "m1").unwrap().unwrap();
        assert!(!pcm_path(&profile, "m1", Track::Mic).exists());
        let first = opus::decode_file(&profile.join(&rel)).unwrap().len();
        assert!((first as i64 - 32_000).abs() < 400, "{first}");

        // Recording again later appends to the same file.
        fs::write(
            pcm_path(&profile, "m1", Track::Mic),
            to_i16(&tone(RATE, 1, 1.0)),
        )
        .unwrap();
        finalize(&profile, "m1").unwrap();
        let both = opus::decode_file(&profile.join(&rel)).unwrap().len();
        assert!((both as i64 - 48_000).abs() < 800, "{both}");
        let size = fs::metadata(profile.join(&rel)).unwrap().len();
        assert!(
            size < 20_000,
            "3 s of Opus should be small, got {size} bytes"
        );
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn both_tracks_finalize_and_pending_dedupes() {
        let profile = std::env::temp_dir().join(format!("fm-audio2-{}", crate::util::new_id()));
        fs::create_dir_all(dir(&profile)).unwrap();
        fs::write(
            pcm_path(&profile, "m2", Track::Mic),
            to_i16(&tone(RATE, 1, 1.0)),
        )
        .unwrap();
        fs::write(
            pcm_path(&profile, "m2", Track::System),
            to_i16(&tone(RATE, 1, 1.0)),
        )
        .unwrap();
        assert_eq!(pending(&profile), vec!["m2".to_string()]);
        assert_eq!(
            finalize(&profile, "m2").unwrap().as_deref(),
            Some("media/audio/m2.opus")
        );
        assert!(system_track(&profile, "m2").is_some());
        // System audio only (e.g. a muted mic) still counts as a recording.
        fs::write(
            pcm_path(&profile, "m3", Track::System),
            to_i16(&tone(RATE, 1, 1.0)),
        )
        .unwrap();
        assert_eq!(
            finalize(&profile, "m3").unwrap().as_deref(),
            Some("media/audio/m3.system.opus")
        );
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn aligned_writer_pads_gaps_but_not_jitter() {
        let path = std::env::temp_dir().join(format!("fm-aligned-{}.pcm", crate::util::new_id()));
        let mut w = AlignedWriter::open(&path).unwrap();
        // Pretend the session started 2 s ago and nothing arrived until now.
        w.start -= std::time::Duration::from_secs(2);
        w.write(&[0.5; 1600]).unwrap(); // 0.1 s chunk ending now
        let after_gap = w.samples();
        assert!((31_000..=33_000).contains(&after_gap), "{after_gap}");
        // A chunk arriving on time adds just itself.
        w.start -= std::time::Duration::from_millis(100);
        w.write(&[0.5; 1600]).unwrap();
        assert_eq!(w.samples(), after_gap + 1600);
        w.finish().unwrap();
        let len = fs::metadata(&path).unwrap().len();
        assert!(len >= (after_gap + 1600) * 2, "{len}");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn wav_header_describes_the_audio() {
        let bytes = wav(&[0.5; 1600]);
        assert_eq!(bytes.len(), 44 + 3200);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
            36 + 3200
        );
        assert_eq!(
            u32::from_le_bytes(bytes[24..28].try_into().unwrap()),
            16_000
        );
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 3200);
    }
}
