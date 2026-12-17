//! Local transcription with whisper.cpp. Models are downloaded once into
//! `<profile>/models/` (outside `media/`, so backups don't carry them).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ModelInfo {
    pub id: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    pub size_mb: u32,
    pub description: &'static str,
    /// English-only models are told the language; multilingual ones detect it.
    pub english: bool,
    /// Marks speaker changes (tinydiarize).
    pub speaker_turns: bool,
}

pub const MODELS: [ModelInfo; 4] = [
    ModelInfo {
        id: "base.en",
        file: "ggml-base.en.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin",
        size_mb: 142,
        description: "Smaller and faster; more mistakes on names and jargon",
        english: true,
        speaker_turns: false,
    },
    ModelInfo {
        id: "small.en",
        file: "ggml-small.en.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en.bin",
        size_mb: 466,
        description: "Recommended: good accuracy for business English",
        english: true,
        speaker_turns: false,
    },
    ModelInfo {
        id: "small.en-tdrz",
        file: "ggml-small.en-tdrz.bin",
        url: "https://huggingface.co/akashmjn/tinydiarize-whisper.cpp/resolve/main/ggml-small.en-tdrz.bin",
        size_mb: 465,
        description: "Like small.en, plus experimental speaker-change markers",
        english: true,
        speaker_turns: true,
    },
    ModelInfo {
        id: "large-v3-turbo",
        file: "ggml-large-v3-turbo.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin",
        size_mb: 1620,
        description: "Best accuracy, any language; slower",
        english: false,
        speaker_turns: false,
    },
];

pub fn model(id: &str) -> AppResult<ModelInfo> {
    MODELS
        .iter()
        .copied()
        .find(|m| m.id == id)
        .ok_or_else(|| AppError::Validation(format!("Unknown transcription model {id}")))
}

pub fn models_dir(profile: &Path) -> PathBuf {
    profile.join("models")
}

pub fn model_path(profile: &Path, m: &ModelInfo) -> PathBuf {
    models_dir(profile).join(m.file)
}

pub fn is_downloaded(profile: &Path, m: &ModelInfo) -> bool {
    fs::metadata(model_path(profile, m)).is_ok_and(|md| md.len() > 1_000_000)
}

/// Downloads a model, reporting progress (0–100) and honoring `cancel`.
/// Written to a `.partial` file and renamed, so a broken download never
/// looks complete.
pub async fn download(
    profile: &Path,
    m: &ModelInfo,
    mut progress: impl FnMut(f32),
    cancel: Arc<AtomicBool>,
) -> AppResult<()> {
    let net = |e: reqwest::Error| AppError::Validation(format!("Download failed: {e}"));
    fs::create_dir_all(models_dir(profile))?;
    let dest = model_path(profile, m);
    let partial = dest.with_extension("bin.partial");
    let mut resp = reqwest::get(m.url)
        .await
        .map_err(net)?
        .error_for_status()
        .map_err(net)?;
    let total = resp
        .content_length()
        .unwrap_or(u64::from(m.size_mb) * 1_000_000);
    let mut file = fs::File::create(&partial)?;
    let mut got = 0u64;
    while let Some(chunk) = resp.chunk().await.map_err(net)? {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = fs::remove_file(&partial);
            return Err(AppError::Validation("Download cancelled".into()));
        }
        file.write_all(&chunk)?;
        got += chunk.len() as u64;
        progress((got as f32 / total as f32 * 100.0).min(100.0));
    }
    file.flush()?;
    if got < 1_000_000 {
        let _ = fs::remove_file(&partial);
        return Err(AppError::Validation(
            "Download incomplete; try again".into(),
        ));
    }
    fs::rename(&partial, &dest)?;
    Ok(())
}

/// One recognized stretch of speech, times in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub start: f64,
    /// "Me" / "Remote" for separately recorded tracks, or "Speaker 2" from MacWhisper.
    pub speaker: Option<String>,
    pub text: String,
    /// The next segment is spoken by someone else (tinydiarize models).
    pub speaker_turn_after: bool,
}

/// `[mm:ss] text` lines (`[h:mm:ss]` past an hour), with a marker line where
/// the speaker changes.
pub fn format(segments: &[Segment]) -> String {
    let stamp = |s: f64| {
        let t = s.max(0.0) as u64;
        if t >= 3600 {
            format!("[{}:{:02}:{:02}]", t / 3600, t / 60 % 60, t % 60)
        } else {
            format!("[{:02}:{:02}]", t / 60, t % 60)
        }
    };
    let mut out = String::new();
    for s in segments {
        let text = s.text.trim();
        if text.is_empty() {
            continue;
        }
        match &s.speaker {
            Some(who) => out.push_str(&format!("{} {who}: {text}\n", stamp(s.start))),
            None => out.push_str(&format!("{} {text}\n", stamp(s.start))),
        }
        if s.speaker_turn_after {
            out.push_str("— speaker change —\n");
        }
    }
    out.trim_end().to_string()
}

unsafe extern "C" fn abort_requested(flag: *mut std::ffi::c_void) -> bool {
    // SAFETY: set up in `transcribe` to point at a live AtomicBool.
    unsafe { (*(flag as *const AtomicBool)).load(Ordering::Relaxed) }
}

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Merges the mic ("me") and system ("them") tracks into one timeline.
/// On speakers rather than headphones the mic also hears the remote side;
/// a mic segment whose words mostly appear in a remote segment within a few
/// seconds is that echo, and is dropped.
pub fn merge_tracks(
    me: Vec<Segment>,
    them: Vec<Segment>,
    me_label: &str,
    them_label: &str,
) -> Vec<Segment> {
    let them_words: Vec<(f64, std::collections::HashSet<String>)> = them
        .iter()
        .map(|s| (s.start, words(&s.text).into_iter().collect()))
        .collect();
    let is_echo = |seg: &Segment| {
        let w = words(&seg.text);
        if w.len() < 3 {
            return false;
        }
        them_words.iter().any(|(start, set)| {
            (start - seg.start).abs() <= 4.0
                && w.iter().filter(|x| set.contains(*x)).count() as f64 / w.len() as f64 >= 0.6
        })
    };
    let mut out: Vec<Segment> = me
        .into_iter()
        .filter(|s| !is_echo(s))
        .map(|s| Segment {
            speaker: Some(me_label.into()),
            ..s
        })
        // Speaker labels from diarization stay; otherwise they're all "Remote".
        .chain(them.into_iter().map(|s| Segment {
            speaker: s.speaker.or_else(|| Some(them_label.into())),
            ..s
        }))
        .collect();
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

/// Transcribes 16 kHz mono audio. Blocking: run it off the async runtime.
/// `progress` gets 0–100; setting `cancel` stops early with an error.
pub fn transcribe(
    model_file: &Path,
    m: &ModelInfo,
    audio: &[f32],
    progress: impl FnMut(i32) + 'static,
    cancel: Arc<AtomicBool>,
) -> AppResult<String> {
    Ok(format(&transcribe_segments(
        model_file, m, audio, progress, cancel,
    )?))
}

pub fn transcribe_segments(
    model_file: &Path,
    m: &ModelInfo,
    audio: &[f32],
    progress: impl FnMut(i32) + 'static,
    cancel: Arc<AtomicBool>,
) -> AppResult<Vec<Segment>> {
    let fail =
        |e: whisper_rs::WhisperError| AppError::Validation(format!("Transcription failed: {e}"));
    let ctx = WhisperContext::new_with_params(
        model_file.to_string_lossy().as_ref(),
        WhisperContextParameters::default(),
    )
    .map_err(fail)?;
    let mut state = ctx.create_state().map_err(fail)?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(if m.english { Some("en") } else { None });
    params.set_n_threads(std::thread::available_parallelism().map_or(4, |n| n.get().min(8)) as i32);
    params.set_tdrz_enable(m.speaker_turns);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    params.set_progress_callback_safe(progress);
    // whisper-rs 0.16's `set_abort_callback_safe` casts its user data to the
    // wrong type (it boxes the closure twice), so whisper aborts at random.
    // Use the raw hook with a trampoline that only reads our flag.
    // SAFETY: `cancel` outlives `state.full` (it is held until this function
    // returns), and the trampoline only reads an AtomicBool through it.
    unsafe {
        params.set_abort_callback(Some(abort_requested));
        params.set_abort_callback_user_data(Arc::as_ptr(&cancel) as *mut std::ffi::c_void);
    }

    let result = state.full(params, audio);
    if cancel.load(Ordering::Relaxed) {
        return Err(AppError::Validation("Transcription cancelled".into()));
    }
    result.map_err(fail)?;
    Ok(state
        .as_iter()
        .map(|seg| Segment {
            start: seg.start_timestamp() as f64 / 100.0,
            speaker: None,
            text: seg
                .to_str_lossy()
                .map(|t| t.into_owned())
                .unwrap_or_default(),
            speaker_turn_after: seg.next_segment_speaker_turn(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_timestamps_and_speaker_turns() {
        let segs = vec![
            Segment {
                start: 3.2,
                speaker: None,
                text: " Let's start with the firmware. ".into(),
                speaker_turn_after: true,
            },
            Segment {
                start: 65.0,
                speaker: None,
                text: "Lab testing is done.".into(),
                speaker_turn_after: false,
            },
            Segment {
                start: 70.0,
                speaker: None,
                text: "   ".into(),
                speaker_turn_after: false,
            },
            Segment {
                start: 3725.0,
                speaker: None,
                text: "Thanks, everyone.".into(),
                speaker_turn_after: false,
            },
        ];
        assert_eq!(
            format(&segs),
            "[00:03] Let's start with the firmware.\n— speaker change —\n[01:05] Lab testing is done.\n[1:02:05] Thanks, everyone."
        );
    }

    #[test]
    fn cancelled_before_start_stops_immediately() {
        // No model needed: an invalid path fails first, so check the flag path
        // through the trampoline directly.
        let flag = Arc::new(AtomicBool::new(false));
        let ptr = Arc::as_ptr(&flag) as *mut std::ffi::c_void;
        assert!(!unsafe { abort_requested(ptr) });
        flag.store(true, Ordering::Relaxed);
        assert!(unsafe { abort_requested(ptr) });
    }

    fn seg(start: f64, text: &str) -> Segment {
        Segment {
            start,
            speaker: None,
            text: text.into(),
            speaker_turn_after: false,
        }
    }

    #[test]
    fn merges_tracks_and_drops_echo() {
        let me = vec![
            seg(1.0, "Thanks for joining, everyone."),
            // The remote voice leaking into the mic through the speakers:
            seg(5.4, "we finished lab testing on seven four five"),
            seg(12.0, "Great, let's book the window."),
        ];
        let them = vec![
            seg(5.0, "We finished lab testing on 7.4.5 yesterday."),
            seg(9.0, "Rollback is ready."),
        ];
        // (the number reads differently, but most of the words match)
        let merged = merge_tracks(me, them, "Sam", "Remote");
        let lines: Vec<String> = merged
            .iter()
            .map(|s| format!("{}|{}", s.speaker.as_deref().unwrap(), s.text))
            .collect();
        assert_eq!(
            lines,
            [
                "Sam|Thanks for joining, everyone.",
                "Remote|We finished lab testing on 7.4.5 yesterday.",
                "Remote|Rollback is ready.",
                "Sam|Great, let's book the window.",
            ]
        );
        assert_eq!(
            format(&merged[..1]),
            "[00:01] Sam: Thanks for joining, everyone."
        );
    }

    #[test]
    fn detected_speakers_survive_the_merge() {
        let mut remote = seg(2.0, "Rollback is ready.");
        remote.speaker = Some("Speaker 2".into());
        let merged = merge_tracks(vec![seg(1.0, "Thanks.")], vec![remote], "Sam", "Remote");
        let who: Vec<_> = merged
            .iter()
            .map(|s| s.speaker.as_deref().unwrap())
            .collect();
        assert_eq!(who, ["Sam", "Speaker 2"]);
    }

    #[test]
    fn short_or_distant_matches_are_not_echo() {
        let me = vec![seg(1.0, "Yes."), seg(30.0, "Rollback is ready to go")];
        let them = vec![seg(1.2, "Yes."), seg(2.0, "Rollback is ready to go")];
        assert_eq!(merge_tracks(me, them, "Me", "Remote").len(), 4);
    }

    #[test]
    fn model_table() {
        assert_eq!(model("small.en").unwrap().file, "ggml-small.en.bin");
        assert!(model("small.en-tdrz").unwrap().speaker_turns);
        assert!(model("nope").is_err());
        for m in MODELS {
            assert!(m.url.ends_with(m.file), "{}", m.id);
        }
    }

    /// Real model on real speech:
    /// FM_WHISPER_MODEL=.../ggml-base.en.bin FM_WHISPER_WAV=.../speech.wav \
    ///   cargo test -- --ignored whisper_transcribes_speech --nocapture
    /// (the WAV must be 16 kHz mono 16-bit, e.g. from `say` + `afconvert`).
    #[test]
    #[ignore]
    fn whisper_transcribes_speech() {
        let model_path = std::env::var("FM_WHISPER_MODEL").expect("set FM_WHISPER_MODEL");
        let wav = fs::read(std::env::var("FM_WHISPER_WAV").expect("set FM_WHISPER_WAV")).unwrap();
        let data = wav
            .windows(4)
            .position(|w| w == b"data")
            .expect("data chunk")
            + 8;
        let audio = crate::audio::from_i16(&wav[data..]);
        let seen = std::rc::Rc::new(std::cell::Cell::new(0));
        let s2 = seen.clone();
        let started = std::time::Instant::now();
        let out = transcribe(
            Path::new(&model_path),
            &model("base.en").unwrap(),
            &audio,
            move |p| s2.set(p),
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        eprintln!(
            "{:.1}s audio in {:.2?} (last progress {}%):\n{out}",
            audio.len() as f32 / 16000.0,
            started.elapsed(),
            seen.get()
        );
        let lower = out.to_lowercase();
        assert!(lower.contains("december"), "{out}");
        assert!(lower.contains("maintenance window"), "{out}");
        assert!(out.starts_with("[00:0"), "{out}");
    }
}
