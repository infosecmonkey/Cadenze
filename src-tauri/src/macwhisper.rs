//! Transcription through MacWhisper's `mw` command line, for its speaker
//! detection. `mw` can only transcribe files: recording stays in Cadenze
//! and summaries stay with the AI providers. It uses whichever model is
//! selected in MacWhisper, and launches the app if it isn't running.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::audio;
use crate::error::{AppError, AppResult};
use crate::transcribe::Segment;

pub const DEFAULT_PATH: &str = "/Applications/MacWhisper.app/Contents/MacOS/mw";

/// Below this peak a track is silence, and there's nothing to send.
const SILENCE: f32 = 0.002;

pub fn is_silent(samples: &[f32]) -> bool {
    samples.iter().all(|s| s.abs() < SILENCE)
}

fn missing() -> AppError {
    AppError::Validation(
        "MacWhisper's command line tool wasn't found. Install or update MacWhisper, \
         or switch to the built-in engine in Settings → Transcription."
            .into(),
    )
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Status {
    pub installed: bool,
    pub version: Option<String>,
    /// The model selected in MacWhisper.
    pub model: Option<String>,
}

/// Runs a quick `mw` query. It may launch MacWhisper, so only ask when the
/// MacWhisper engine is in use.
fn query(path: &Path, args: &[&str]) -> Option<String> {
    let mut child = Command::new(path)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait().ok()? {
            Some(s) if s.success() => break,
            Some(_) => return None,
            None if start.elapsed() > Duration::from_secs(20) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let output = child.wait_with_output().ok()?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn status(path: &Path) -> Status {
    if !path.is_file() {
        return Status::default();
    }
    Status {
        installed: true,
        version: query(path, &["version"]).map(|v| v.trim().to_string()),
        model: query(path, &["models", "list"]).and_then(|l| selected_model(&l)),
    }
}

/// The name of the row marked ▸ in `mw models list`:
/// `▸ parakeet-pro:nvidia_parakeet-v3_494MB   Parakeet v3 (494MB)   494 MB`
fn selected_model(list: &str) -> Option<String> {
    let line = list.lines().find(|l| l.trim_start().starts_with('▸'))?;
    let columns: Vec<&str> = line
        .trim_start()
        .trim_start_matches('▸')
        .trim()
        .split("  ")
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect();
    columns.get(1).or(columns.first()).map(|c| c.to_string())
}

#[derive(Deserialize)]
struct Output {
    #[serde(default)]
    segments: Vec<OutputSegment>,
}

#[derive(Deserialize)]
struct OutputSegment {
    /// Milliseconds.
    start: f64,
    text: String,
    speaker: Option<String>,
}

/// Reads `mw --format json`. Segments can end mid-sentence, so a segment by
/// the same speaker continues the previous one until a sentence ends.
fn parse_segments(json: &str) -> AppResult<Vec<Segment>> {
    let output: Output = serde_json::from_str(json)
        .map_err(|e| AppError::Validation(format!("MacWhisper's output wasn't readable: {e}")))?;
    let mut out: Vec<Segment> = vec![];
    for s in output.segments {
        let text = s.text.trim();
        if text.is_empty() {
            continue;
        }
        if let Some(last) = out.last_mut()
            && last.speaker == s.speaker
            && !last.text.ends_with(['.', '?', '!'])
        {
            last.text.push(' ');
            last.text.push_str(text);
            continue;
        }
        out.push(Segment {
            start: s.start / 1000.0,
            speaker: s.speaker,
            text: text.into(),
            speaker_turn_after: false,
        });
    }
    Ok(out)
}

/// Temporary files holding meeting audio: removed however the run ends.
struct TempFiles(Vec<PathBuf>);

impl Drop for TempFiles {
    fn drop(&mut self) {
        for f in &self.0 {
            let _ = fs::remove_file(f);
        }
    }
}

fn wait(mut child: Child, cancel: &AtomicBool) -> AppResult<()> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::Validation("Transcription cancelled".into()));
        }
        if let Some(status) = child.try_wait()? {
            if status.success() {
                return Ok(());
            }
            let detail = child
                .wait_with_output()
                .map(|o| String::from_utf8_lossy(&o.stderr).trim().to_string())
                .unwrap_or_default();
            return Err(AppError::Validation(format!(
                "MacWhisper couldn't transcribe this recording. {detail}"
            )));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Transcribes 16 kHz mono audio. Blocking: run it off the async runtime.
/// `--persist` is left off, so nothing is added to MacWhisper's history.
pub fn transcribe(
    mw: &Path,
    samples: &[f32],
    speakers: bool,
    cancel: Arc<AtomicBool>,
) -> AppResult<Vec<Segment>> {
    if !mw.is_file() {
        return Err(missing());
    }
    if is_silent(samples) {
        return Ok(vec![]);
    }
    let base = std::env::temp_dir().join(format!("cadenze-{}", crate::util::new_id()));
    let (wav, json) = (base.with_extension("wav"), base.with_extension("json"));
    let _cleanup = TempFiles(vec![wav.clone(), json.clone()]);
    fs::write(&wav, audio::wav(samples))?;
    let child = Command::new(mw)
        .arg("transcribe")
        .arg(&wav)
        .arg(if speakers {
            "--speakers"
        } else {
            "--no-speakers"
        })
        .args(["--format", "json", "--overwrite", "-o"])
        .arg(&json)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| missing())?;
    wait(child, &cancel)?;
    parse_segments(&fs::read_to_string(&json)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_speakers_and_rejoins_split_sentences() {
        let json = r#"{"text": "x", "segments": [
            {"start": 1, "end": 4400, "speaker": "Speaker 1", "text": "We finished the lab.", "words": []},
            {"start": 4400, "end": 8880, "speaker": "Speaker 2", "text": "I will notify the help", "id": "a"},
            {"start": 9120, "end": 9840, "speaker": "Speaker 2", "text": "desk."},
            {"start": 9840, "end": 9900, "speaker": "Speaker 2", "text": " "},
            {"start": 10000, "end": 13120, "speaker": "Speaker 2", "text": "Anything else?"},
            {"start": 65000, "end": 66000, "speaker": "Speaker 1", "text": "No."}
        ]}"#;
        let segments = parse_segments(json).unwrap();
        assert_eq!(
            crate::transcribe::format(&segments).trim(),
            "[00:00] Speaker 1: We finished the lab.\n\
             [00:04] Speaker 2: I will notify the help desk.\n\
             [00:10] Speaker 2: Anything else?\n\
             [01:05] Speaker 1: No."
        );
        assert!(parse_segments("not json").is_err());
    }

    #[test]
    fn output_without_speakers_has_no_labels() {
        let json = r#"{"segments": [{"start": 0, "end": 900, "text": "Hello there."}]}"#;
        assert_eq!(parse_segments(json).unwrap()[0].speaker, None);
    }

    #[test]
    fn finds_the_selected_model() {
        let list = "  ID                 NAME                 SIZE\n\
                    \x20 whisperkit:large   Large v3 Turbo       -\n\
                    ▸ parakeet-pro:v3     Parakeet v3 (494MB)  494 MB\n";
        assert_eq!(selected_model(list).as_deref(), Some("Parakeet v3 (494MB)"));
        assert_eq!(selected_model("  ID  NAME\n"), None);
    }

    /// A stand-in for `mw`: records its arguments, writes canned output.
    #[cfg(unix)]
    fn fake_mw(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("mw");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn runs_mw_and_leaves_no_audio_behind() {
        let dir = std::env::temp_dir().join(format!("fm-mw-{}", crate::util::new_id()));
        fs::create_dir_all(&dir).unwrap();
        let args = dir.join("args");
        let wav_kept = dir.join("wav-path");
        let mw = fake_mw(
            &dir,
            &format!(
                "echo \"$@\" > {args}\necho \"$2\" > {wav}\n\
                 while [ \"$1\" != \"-o\" ]; do shift; done\n\
                 echo '{{\"segments\":[{{\"start\":0,\"text\":\"Hi.\",\"speaker\":\"Speaker 1\"}}]}}' > \"$2\"",
                args = args.display(),
                wav = wav_kept.display()
            ),
        );
        let cancel = Arc::new(AtomicBool::new(false));
        let segments = transcribe(&mw, &[0.5; 1600], true, cancel.clone()).unwrap();
        assert_eq!(segments[0].text, "Hi.");
        let used = fs::read_to_string(&args).unwrap();
        assert!(used.starts_with("transcribe "), "{used}");
        assert!(
            used.contains("--speakers --format json --overwrite -o"),
            "{used}"
        );
        assert!(!used.contains("--persist"), "{used}");
        let wav = fs::read_to_string(&wav_kept).unwrap();
        assert!(
            !Path::new(wav.trim()).exists(),
            "temporary audio left behind"
        );

        transcribe(&mw, &[0.5; 1600], false, cancel).unwrap();
        assert!(fs::read_to_string(&args).unwrap().contains("--no-speakers"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn silence_is_skipped_failures_are_reported_and_cancel_stops_it() {
        let dir = std::env::temp_dir().join(format!("fm-mw-{}", crate::util::new_id()));
        fs::create_dir_all(&dir).unwrap();
        let cancel = || Arc::new(AtomicBool::new(false));
        let fail = fake_mw(&dir, "echo 'model not loaded' >&2\nexit 3");
        // Silent tracks never reach MacWhisper, or this would fail.
        assert!(
            transcribe(&fail, &[0.0; 1600], true, cancel())
                .unwrap()
                .is_empty()
        );
        let err = transcribe(&fail, &[0.5; 1600], true, cancel())
            .unwrap_err()
            .to_string();
        assert!(err.contains("model not loaded"), "{err}");

        let slow = fake_mw(&dir, "exec sleep 30");
        let flag = cancel();
        let setter = flag.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            setter.store(true, Ordering::Relaxed);
        });
        let start = Instant::now();
        let err = transcribe(&slow, &[0.5; 1600], true, flag)
            .unwrap_err()
            .to_string();
        assert!(err.contains("cancelled"), "{err}");
        assert!(start.elapsed() < Duration::from_secs(5));

        let gone = dir.join("nothing-here");
        let err = transcribe(&gone, &[0.5; 1600], true, cancel())
            .unwrap_err()
            .to_string();
        assert!(err.contains("wasn't found"), "{err}");
        assert!(!status(&gone).installed);
        fs::remove_dir_all(dir).unwrap();
    }

    /// Needs MacWhisper and a 16 kHz mono WAV of speech:
    /// `FM_MW_WAV=clip.wav cargo test -- --ignored mw_transcribes_speech`
    #[test]
    #[ignore]
    fn mw_transcribes_speech() {
        let wav = fs::read(std::env::var("FM_MW_WAV").unwrap()).unwrap();
        let samples = audio::from_i16(&wav[44..]);
        let mw = Path::new(DEFAULT_PATH);
        println!("{:?}", status(mw));
        let segments = transcribe(mw, &samples, true, Arc::new(AtomicBool::new(false))).unwrap();
        println!("{}", crate::transcribe::format(&segments));
        assert!(segments.iter().any(|s| s.speaker.is_some()));
    }
}
