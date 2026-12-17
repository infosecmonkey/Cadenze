//! Recording, transcription and AI summaries for a meeting, tying the audio,
//! Whisper and AI modules to the database. Tauri commands call into this.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use sqlx::SqlitePool;

use crate::ai::{self, Provider};
use crate::audio::{self, recorder::Recorder};
use crate::domain::meeting::{self, Meeting, MeetingStatus};
use crate::domain::series;
use crate::error::{AppError, AppResult};
use crate::jobs::{Job, Jobs};
use crate::macwhisper;
use crate::report::minutes;
use crate::settings::{Settings, TranscriptionEngine};
use crate::speakers;
use crate::transcribe::{self, Segment};

/// The error message the UI recognizes to show the consent reminder.
pub const NOTICE_REQUIRED: &str = "RECORDING_NOTICE_REQUIRED";

struct Active {
    meeting_id: String,
    recorder: Recorder,
    #[cfg(target_os = "macos")]
    system: Option<audio::system::SystemCapture>,
    /// Why system audio isn't being recorded, if it was wanted.
    system_error: Option<String>,
}

#[derive(Default)]
pub struct Media {
    active: Mutex<Option<Active>>,
    pub jobs: Arc<Jobs>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecordingStatus {
    pub meeting_id: Option<String>,
    pub level: f32,
    /// Seconds captured since recording (re)started.
    pub seconds: f64,
    pub device: Option<String>,
    /// Whether the remote side (system audio) is being recorded too.
    pub system: bool,
    pub system_level: f32,
    pub system_error: Option<String>,
}

impl Media {
    pub fn status(&self) -> RecordingStatus {
        match &*self.active.lock().expect("media lock") {
            Some(a) => {
                #[cfg(target_os = "macos")]
                let (system, system_level) = match &a.system {
                    Some(c) => (true, c.level()),
                    None => (false, 0.0),
                };
                #[cfg(not(target_os = "macos"))]
                let (system, system_level) = (false, 0.0);
                RecordingStatus {
                    meeting_id: Some(a.meeting_id.clone()),
                    level: a.recorder.level(),
                    seconds: a.recorder.seconds(),
                    device: Some(a.recorder.device.clone()),
                    system,
                    system_level,
                    system_error: a.system_error.clone(),
                }
            }
            None => RecordingStatus {
                meeting_id: None,
                level: 0.0,
                seconds: 0.0,
                device: None,
                system: false,
                system_level: 0.0,
                system_error: None,
            },
        }
    }

    /// Stops recording if this meeting (or, with None, any meeting) is recording.
    pub fn stop(&self, meeting_id: Option<&str>) -> AppResult<Option<String>> {
        let mut guard = self.active.lock().expect("media lock");
        let matches = guard
            .as_ref()
            .is_some_and(|a| meeting_id.is_none_or(|m| m == a.meeting_id));
        if !matches {
            return Ok(None);
        }
        let a = guard.take().expect("checked");
        #[cfg(target_os = "macos")]
        if let Some(sys) = a.system
            && let Err(e) = sys.stop()
        {
            eprintln!("system audio stop failed: {e}");
        }
        a.recorder.stop()?;
        Ok(Some(a.meeting_id))
    }
}

/// The meeting must be running, and the first recording in a series needs
/// the consent reminder acknowledged (`acknowledge`), else `NOTICE_REQUIRED`.
pub async fn check_can_record(
    pool: &SqlitePool,
    meeting_id: &str,
    acknowledge: bool,
) -> AppResult<()> {
    let m = meeting::get(pool, meeting_id).await?;
    if m.status != MeetingStatus::InProgress {
        return Err(AppError::Validation(
            "Start the meeting before recording".into(),
        ));
    }
    let s = series::get(pool, &m.series_id).await?;
    if s.recording_notice_at.is_none() {
        if !acknowledge {
            return Err(AppError::Conflict(NOTICE_REQUIRED.into()));
        }
        series::acknowledge_recording_notice(pool, &s.id).await?;
    }
    Ok(())
}

/// Starts recording a running meeting (see `check_can_record`).
pub async fn start_recording(
    pool: &SqlitePool,
    profile: &Path,
    media: &Media,
    settings: &Settings,
    meeting_id: &str,
    acknowledge: bool,
) -> AppResult<RecordingStatus> {
    check_can_record(pool, meeting_id, acknowledge).await?;
    {
        let guard = media.active.lock().expect("media lock");
        if let Some(a) = &*guard {
            if a.meeting_id == meeting_id {
                drop(guard);
                return Ok(media.status());
            }
            return Err(AppError::Conflict("Another meeting is recording".into()));
        }
    }
    std::fs::create_dir_all(audio::dir(profile))?;
    let recorder = Recorder::start(audio::pcm_path(profile, meeting_id, audio::Track::Mic))?;
    // The remote side, when wanted and allowed; the mic recording goes on either way.
    #[cfg(target_os = "macos")]
    let (system, system_error) = if settings.transcription.capture_system_audio {
        match audio::system::SystemCapture::start(audio::pcm_path(
            profile,
            meeting_id,
            audio::Track::System,
        )) {
            Ok(c) => (Some(c), None),
            Err(e) => (None, Some(e.to_string())),
        }
    } else {
        (None, None)
    };
    #[cfg(not(target_os = "macos"))]
    let system_error = settings
        .transcription
        .capture_system_audio
        .then(|| "System audio recording is only available on macOS".to_string());
    *media.active.lock().expect("media lock") = Some(Active {
        meeting_id: meeting_id.into(),
        recorder,
        #[cfg(target_os = "macos")]
        system,
        system_error,
    });
    Ok(media.status())
}

/// Encodes any pending audio for the meeting and records its path.
pub async fn finalize(
    pool: &SqlitePool,
    profile: &Path,
    meeting_id: &str,
) -> AppResult<Option<String>> {
    let (p, id) = (profile.to_path_buf(), meeting_id.to_string());
    let rel = tauri::async_runtime::spawn_blocking(move || audio::finalize(&p, &id))
        .await
        .map_err(|e| AppError::Validation(e.to_string()))??;
    if let Some(rel) = &rel {
        meeting::set_audio_path(pool, meeting_id, rel).await?;
    }
    Ok(rel)
}

/// Where new audio starts, in samples of each track, when it's being added
/// to a meeting that already has a transcript.
#[derive(Debug, Clone, Copy, Default)]
pub struct Resume {
    mic: usize,
    system: usize,
}

/// After Stop: end the recording, encode it, and transcribe in the
/// background if that is on and the model is present. A meeting with a
/// transcript keeps it: only new audio is transcribed, and added to the end.
pub async fn on_meeting_stopped(
    pool: &SqlitePool,
    profile: &Path,
    media: &Media,
    settings: &Settings,
    meeting_id: &str,
) -> AppResult<()> {
    media.stop(Some(meeting_id))?;
    let existing = meeting::get(pool, meeting_id).await?.transcript;
    let has_transcript = existing.is_some_and(|t| !t.trim().is_empty());
    let new_audio = audio::has_pending(profile, meeting_id);
    let resume = if has_transcript && new_audio {
        let (p, id) = (profile.to_path_buf(), meeting_id.to_string());
        let before = tauri::async_runtime::spawn_blocking(move || -> AppResult<Resume> {
            Ok(Resume {
                mic: audio::encoded_samples(&p, &id, audio::Track::Mic)?,
                system: audio::encoded_samples(&p, &id, audio::Track::System)?,
            })
        })
        .await
        .map_err(|e| AppError::Validation(e.to_string()))??;
        Some(before)
    } else {
        None
    };
    let recorded = finalize(pool, profile, meeting_id).await?.is_some();
    // Stopped a resumed meeting without recording more: nothing to do.
    if !recorded || !settings.transcription.auto_after_stop || (has_transcript && !new_audio) {
        return Ok(());
    }
    let engine = engine_for(settings)?;
    if engine.is_ready(profile) {
        start_transcription(
            pool.clone(),
            profile.to_path_buf(),
            media.jobs.clone(),
            meeting_id,
            engine,
            me_label(settings),
            resume,
        )?;
    }
    Ok(())
}

/// Encodes audio left behind by a crash (called at startup).
pub async fn finalize_pending(pool: &SqlitePool, profile: &Path) {
    for id in audio::pending(profile) {
        if meeting::get(pool, &id).await.is_ok()
            && let Err(e) = finalize(pool, profile, &id).await
        {
            eprintln!("could not finalize recording for {id}: {e}");
        }
    }
}

/// Longest moment of a recording that can be played at once.
const MAX_CLIP_SECONDS: f64 = 30.0;

/// A moment of the recording as a WAV, to hear who's speaking. Both tracks
/// are mixed, since either could hold the voice.
pub async fn recording_clip(
    pool: &SqlitePool,
    profile: &Path,
    meeting_id: &str,
    start: f64,
    seconds: f64,
) -> AppResult<Vec<u8>> {
    let m = meeting::get(pool, meeting_id).await?;
    let rel = m
        .audio_path
        .ok_or_else(|| AppError::Validation("This meeting has no recording".into()))?;
    let main = profile.join(rel);
    let system = audio::system_track(profile, meeting_id).filter(|s| *s != main);
    let seconds = seconds.min(MAX_CLIP_SECONDS);
    tauri::async_runtime::spawn_blocking(move || -> AppResult<Vec<u8>> {
        let mut mix = audio::opus::decode_range(&main, start, seconds)?;
        if let Some(system) = system {
            let other = audio::opus::decode_range(&system, start, seconds)?;
            if mix.len() < other.len() {
                mix.resize(other.len(), 0.0);
            }
            for (a, b) in mix.iter_mut().zip(&other) {
                *a = (*a + b).clamp(-1.0, 1.0);
            }
        }
        if mix.is_empty() {
            return Err(AppError::Validation(
                "That moment isn't in the recording".into(),
            ));
        }
        Ok(audio::wav(&mix))
    })
    .await
    .map_err(|e| AppError::Validation(e.to_string()))?
}

/// Puts real names on a meeting's transcript.
pub async fn rename_speakers(
    pool: &SqlitePool,
    meeting_id: &str,
    renames: &[speakers::Rename],
) -> AppResult<Meeting> {
    let m = meeting::get(pool, meeting_id).await?;
    let transcript = m
        .transcript
        .ok_or_else(|| AppError::Validation("This meeting has no transcript".into()))?;
    let text = speakers::rename(&transcript, renames)?;
    meeting::set_transcript(pool, meeting_id, Some(text)).await
}

/// Which transcriber to use, from the settings.
#[derive(Debug, Clone)]
pub enum Engine {
    Whisper(transcribe::ModelInfo),
    /// Path to MacWhisper's `mw`.
    MacWhisper(PathBuf),
}

impl Engine {
    fn is_ready(&self, profile: &Path) -> bool {
        match self {
            Engine::Whisper(model) => transcribe::is_downloaded(profile, model),
            Engine::MacWhisper(mw) => mw.is_file(),
        }
    }
}

pub fn engine_for(settings: &Settings) -> AppResult<Engine> {
    let t = &settings.transcription;
    Ok(match t.engine {
        TranscriptionEngine::Whisper => Engine::Whisper(transcribe::model(&t.model)?),
        TranscriptionEngine::MacWhisper => Engine::MacWhisper(PathBuf::from(&t.macwhisper_path)),
    })
}

/// One track: MacWhisper separates everyone by voice. Two tracks: the mic is
/// you, and only the call needs its speakers separated. `mw` reports no
/// progress of its own, so this only moves between tracks.
fn with_macwhisper(
    mw: &Path,
    mic: Vec<f32>,
    remote: Option<Vec<f32>>,
    me_label: &str,
    cancel: Arc<AtomicBool>,
    progress: impl Fn(f32),
) -> AppResult<Vec<Segment>> {
    let Some(remote) = remote else {
        let mut segments = macwhisper::transcribe(mw, &mic, true, cancel)?;
        // Short clips can come back with no speakers at all.
        for s in &mut segments {
            s.speaker
                .get_or_insert_with(|| speakers::UNKNOWN.to_string());
        }
        return Ok(segments);
    };
    let me = macwhisper::transcribe(mw, &mic, false, cancel.clone())?;
    progress(50.0);
    let them = macwhisper::transcribe(mw, &remote, true, cancel)?;
    Ok(transcribe::merge_tracks(me, them, me_label, "Remote"))
}

/// How your side is labelled in a two-track transcript: your first name, or "Me".
pub fn me_label(settings: &Settings) -> String {
    settings
        .sender_name
        .split_whitespace()
        .next()
        .map_or_else(|| "Me".to_string(), str::to_string)
}

pub fn transcription_key(meeting_id: &str) -> String {
    format!("transcribe:{meeting_id}")
}

pub fn download_key(model_id: &str) -> String {
    format!("download:{model_id}")
}

/// Transcribes the meeting's recording in the background.
pub fn start_transcription(
    pool: SqlitePool,
    profile: PathBuf,
    jobs: Arc<Jobs>,
    meeting_id: &str,
    engine: Engine,
    me_label: String,
    resume: Option<Resume>,
) -> AppResult<()> {
    if let Engine::Whisper(model) = &engine
        && !engine.is_ready(&profile)
    {
        return Err(AppError::Validation(format!(
            "Download the {} transcription model first (Settings → Transcription)",
            model.id
        )));
    }
    let key = transcription_key(meeting_id);
    let cancel = jobs.start(&key)?;
    let id = meeting_id.to_string();
    tauri::async_runtime::spawn(async move {
        let result = async {
            let m = meeting::get(&pool, &id).await?;
            let rel = m
                .audio_path
                .ok_or_else(|| AppError::Validation("This meeting has no recording".into()))?;
            let (j, k, p) = (jobs.clone(), key.clone(), profile.clone());
            let system = audio::system_track(&profile, &id);
            let (me_label, them_label) = (me_label.clone(), "Remote".to_string());
            let segments =
                tauri::async_runtime::spawn_blocking(move || -> AppResult<Vec<Segment>> {
                    let after = resume.unwrap_or_default();
                    let mut mic = audio::opus::decode_file(&p.join(&rel))?;
                    mic.drain(..after.mic.min(mic.len()));
                    // A silent call track isn't a second track: whoever spoke is on the mic.
                    let remote = system
                        .filter(|s| *s != p.join(&rel))
                        .map(|s| audio::opus::decode_file(&s))
                        .transpose()?
                        .map(|mut s| {
                            s.drain(..after.system.min(s.len()));
                            s
                        })
                        .filter(|s| !macwhisper::is_silent(s));
                    let model = match engine {
                        Engine::Whisper(model) => model,
                        Engine::MacWhisper(mw) => {
                            let progress = |pct| j.progress(&k, pct);
                            return with_macwhisper(&mw, mic, remote, &me_label, cancel, progress);
                        }
                    };
                    let model_file = transcribe::model_path(&p, &model);
                    let Some(remote) = remote else {
                        return transcribe::transcribe_segments(
                            &model_file,
                            &model,
                            &mic,
                            move |pct| j.progress(&k, pct as f32),
                            cancel,
                        );
                    };
                    // Two tracks: transcribe each, then merge as Me / Remote.
                    let (j1, k1) = (j.clone(), k.clone());
                    let me = transcribe::transcribe_segments(
                        &model_file,
                        &model,
                        &mic,
                        move |pct| j1.progress(&k1, pct as f32 / 2.0),
                        cancel.clone(),
                    )?;
                    let them = transcribe::transcribe_segments(
                        &model_file,
                        &model,
                        &remote,
                        move |pct| j.progress(&k, 50.0 + pct as f32 / 2.0),
                        cancel,
                    )?;
                    Ok(transcribe::merge_tracks(me, them, &me_label, &them_label))
                })
                .await
                .map_err(|e| AppError::Validation(e.to_string()))??;
            let text = match resume {
                // Read it now: it may have been edited while this ran.
                Some(after) => {
                    let kept = meeting::get(&pool, &id)
                        .await?
                        .transcript
                        .unwrap_or_default();
                    let offset = after.mic as f64 / f64::from(audio::RATE);
                    speakers::append(&kept, segments, offset)
                }
                None => transcribe::format(&segments),
            };
            meeting::set_transcript(&pool, &id, Some(text)).await?;
            Ok(())
        }
        .await;
        jobs.finish(&key, &result);
    });
    Ok(())
}

pub fn start_download(
    profile: PathBuf,
    jobs: Arc<Jobs>,
    model: transcribe::ModelInfo,
) -> AppResult<()> {
    let key = download_key(model.id);
    let cancel = jobs.start(&key)?;
    tauri::async_runtime::spawn(async move {
        let (j, k) = (jobs.clone(), key.clone());
        let result =
            transcribe::download(&profile, &model, move |p| j.progress(&k, p), cancel).await;
        jobs.finish(&key, &result);
    });
    Ok(())
}

pub fn job(media: &Media, key: &str) -> Option<Job> {
    media.jobs.get(key)
}

/// Exactly what a summary run would send, for the user to review first.
pub async fn summary_prompt(
    pool: &SqlitePool,
    settings: &Settings,
    meeting_id: &str,
) -> AppResult<String> {
    let m = meeting::get(pool, meeting_id).await?;
    let content = minutes::build(pool, meeting_id)
        .await?
        .with_company(&settings.company_name);
    Ok(ai::build_prompt(
        &settings.ai.prompt_template,
        &content,
        m.transcript.as_deref(),
    ))
}

/// Runs a summary with the provider chosen for this run and stores it.
/// The configured model; for Ollama with none saved, the first one it has
/// installed, so a fresh setup works without visiting Settings.
pub async fn resolve_model(provider: Provider, settings: &Settings) -> AppResult<String> {
    let saved = match provider {
        Provider::Ollama => settings.ai.ollama_model.trim(),
        Provider::OllamaRemote => settings.ai.ollama_remote_model.trim(),
        _ => return ai::model_for(provider, &settings.ai),
    };
    if !saved.is_empty() {
        return ai::model_for(provider, &settings.ai);
    }
    // No model chosen: the first one that Ollama has (after the address check).
    if provider == Provider::OllamaRemote && settings.ai.ollama_remote_url.trim().is_empty() {
        return ai::model_for(provider, &settings.ai);
    }
    let base = ai::default_base(provider, &settings.ai);
    ai::ollama_models(&base)
        .await?
        .into_iter()
        .next()
        .map(|m| m.name)
        .ok_or_else(|| {
            AppError::Validation(
                "Ollama has no models yet. In Terminal, run `ollama pull` with a model name \
                 from ollama.com/library."
                    .into(),
            )
        })
}

pub async fn summarize(
    pool: &SqlitePool,
    settings: &Settings,
    meeting_id: &str,
    provider: Provider,
) -> AppResult<Meeting> {
    let model = resolve_model(provider, settings).await?;
    let key = ai::api_key(provider)?.ok_or_else(|| {
        AppError::Validation(format!(
            "Add your {} API key in Settings → AI first",
            provider.label()
        ))
    })?;
    let prompt = summary_prompt(pool, settings, meeting_id).await?;
    let base = ai::default_base(provider, &settings.ai);
    let req = ai::build_request(provider, &base, &model, &key, ai::SYSTEM, &prompt);
    let reply = ai::send(provider, req, &model).await?;
    meeting::set_ai_summary(
        pool,
        meeting_id,
        &reply.text,
        &format!(
            "{} ({})",
            ai::display_name(provider, &settings.ai),
            reply.model
        ),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::fixtures;

    #[tokio::test]
    async fn recording_needs_a_running_meeting_and_the_notice() {
        // Exercises the checks only; nothing here opens the microphone.
        let pool = crate::db::test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;

        assert!(matches!(
            check_can_record(&pool, &m.id, true).await,
            Err(AppError::Validation(_))
        ));
        meeting::start(&pool, &m.id).await.unwrap();
        match check_can_record(&pool, &m.id, false).await {
            Err(AppError::Conflict(msg)) => assert_eq!(msg, NOTICE_REQUIRED),
            other => panic!("{other:?}"),
        }
        check_can_record(&pool, &m.id, true).await.unwrap();
        assert!(
            series::get(&pool, &s.id)
                .await
                .unwrap()
                .recording_notice_at
                .is_some()
        );
        // Remembered for the series: the next meeting doesn't ask again.
        meeting::stop(&pool, &m.id).await.unwrap();
        let next = fixtures::meeting(&pool, &s.id, "2026-10-29T14:00:00Z").await;
        meeting::start(&pool, &next.id).await.unwrap();
        check_can_record(&pool, &next.id, false).await.unwrap();
        assert_eq!(Media::default().status().meeting_id, None);
    }

    #[tokio::test]
    async fn stop_finalizes_audio_and_transcription_requires_the_model() {
        let pool = crate::db::test_pool().await;
        let profile = std::env::temp_dir().join(format!("fm-media-{}", crate::util::new_id()));
        std::fs::create_dir_all(audio::dir(&profile)).unwrap();
        let media = Media::default();
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        // As if a recording had been captured.
        std::fs::write(
            audio::pcm_path(&profile, &m.id, audio::Track::Mic),
            audio::to_i16(&vec![0.1; 16_000]),
        )
        .unwrap();

        on_meeting_stopped(&pool, &profile, &media, &Settings::default(), &m.id)
            .await
            .unwrap();
        let after = meeting::get(&pool, &m.id).await.unwrap();
        assert_eq!(
            after.audio_path.as_deref(),
            Some(audio::opus_relative(&m.id, audio::Track::Mic).as_str())
        );
        assert!(profile.join(after.audio_path.unwrap()).exists());
        // No model downloaded: transcription isn't started, and asking explains why.
        assert!(media.jobs.get(&transcription_key(&m.id)).is_none());
        let err = start_transcription(
            pool.clone(),
            profile.clone(),
            media.jobs.clone(),
            &m.id,
            Engine::Whisper(transcribe::model("small.en").unwrap()),
            "Me".into(),
            None,
        );
        assert!(
            err.unwrap_err()
                .to_string()
                .contains("Download the small.en")
        );
        std::fs::remove_dir_all(profile).unwrap();
    }

    #[tokio::test]
    async fn ollama_without_a_saved_model_uses_an_installed_one() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut settings = Settings::default();
        settings.ai.ollama_url = format!("http://{}", server.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut c, _) = server.accept().unwrap();
            let mut buf = [0u8; 2048];
            let _ = c.read(&mut buf);
            let body = r#"{"models":[{"name":"qwen-test:4b","size":1}]}"#;
            let _ = write!(
                c,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
        });
        assert_eq!(
            resolve_model(Provider::Ollama, &settings).await.unwrap(),
            "qwen-test:4b"
        );
        // A saved choice wins without asking Ollama.
        settings.ai.ollama_model = "saved:1b".into();
        assert_eq!(
            resolve_model(Provider::Ollama, &settings).await.unwrap(),
            "saved:1b"
        );
        // Cloud providers still need their model set.
        settings.ai.openai_model.clear();
        assert!(resolve_model(Provider::OpenAI, &settings).await.is_err());
    }

    #[tokio::test]
    async fn clips_mix_both_tracks_of_a_moment() {
        let pool = crate::db::test_pool().await;
        let profile = std::env::temp_dir().join(format!("fm-clip-{}", crate::util::new_id()));
        std::fs::create_dir_all(audio::dir(&profile)).unwrap();
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        assert!(
            recording_clip(&pool, &profile, &m.id, 0.0, 3.0)
                .await
                .is_err()
        );
        // Mic silent; the voice is on the call track.
        let rel = audio::opus_relative(&m.id, audio::Track::Mic);
        audio::opus::encode_file(&[0.0; 16_000 * 4], &profile.join(&rel)).unwrap();
        let tone: Vec<f32> = (0..16_000 * 4)
            .map(|i| (i as f32 * 0.05).sin() * 0.4)
            .collect();
        let call = profile.join(audio::opus_relative(&m.id, audio::Track::System));
        audio::opus::encode_file(&tone, &call).unwrap();
        meeting::set_audio_path(&pool, &m.id, &rel).await.unwrap();

        let wav = recording_clip(&pool, &profile, &m.id, 1.0, 2.0)
            .await
            .unwrap();
        assert_eq!(wav.len(), 44 + 2 * 32_000);
        let peak = audio::from_i16(&wav[44..])
            .iter()
            .fold(0f32, |p, s| p.max(s.abs()));
        assert!(peak > 0.2, "{peak}");
        // A long request is capped, and a time past the end says so.
        let long = recording_clip(&pool, &profile, &m.id, 0.0, 500.0)
            .await
            .unwrap();
        assert!(long.len() <= 44 + 2 * 16_000 * 30);
        assert!(
            recording_clip(&pool, &profile, &m.id, 900.0, 3.0)
                .await
                .is_err()
        );
        std::fs::remove_dir_all(profile).unwrap();
    }

    #[tokio::test]
    async fn renaming_speakers_updates_the_saved_transcript() {
        let pool = crate::db::test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let rename = speakers::Rename {
            from: "Speaker 1".into(),
            to: "Dana Whitfield".into(),
        };
        // Nothing to rename yet.
        assert!(
            rename_speakers(&pool, &m.id, std::slice::from_ref(&rename))
                .await
                .is_err()
        );
        meeting::set_transcript(&pool, &m.id, Some("[00:01] Speaker 1: Hello.\n".into()))
            .await
            .unwrap();
        let after = rename_speakers(&pool, &m.id, &[rename]).await.unwrap();
        assert_eq!(
            after.transcript.as_deref(),
            Some("[00:01] Dana Whitfield: Hello.")
        );
    }

    /// Recording more on a meeting: earlier lines and names stay, and only
    /// the new audio reaches the transcriber.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn more_recording_is_added_to_the_transcript() {
        use std::os::unix::fs::PermissionsExt;
        let pool = crate::db::test_pool().await;
        let profile = std::env::temp_dir().join(format!("fm-append-{}", crate::util::new_id()));
        std::fs::create_dir_all(audio::dir(&profile)).unwrap();
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        // Fake mw: reports how much audio it was given, in the WAV's size.
        let mw = profile.join("mw");
        std::fs::write(
            &mw,
            r#"#!/bin/sh
wav="$2"
size=$(wc -c < "$wav" | tr -d ' ')
while [ "$1" != "-o" ]; do shift; done
echo "{\"segments\":[{\"start\":1000,\"speaker\":\"Speaker 1\",\"text\":\"Got $size bytes.\"}]}" > "$2"
"#,
        )
        .unwrap();
        std::fs::set_permissions(&mw, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut settings = Settings::default();
        settings.transcription.engine = TranscriptionEngine::MacWhisper;
        settings.transcription.macwhisper_path = mw.to_string_lossy().into_owned();

        // 10 s already recorded and named; 2 s more waiting to be encoded.
        let rel = audio::opus_relative(&m.id, audio::Track::Mic);
        audio::opus::encode_file(&[0.2; 160_000], &profile.join(&rel)).unwrap();
        meeting::set_audio_path(&pool, &m.id, &rel).await.unwrap();
        meeting::set_transcript(&pool, &m.id, Some("[00:01] Dana Whitfield: Hello.".into()))
            .await
            .unwrap();
        let pcm = audio::pcm_path(&profile, &m.id, audio::Track::Mic);
        std::fs::write(&pcm, audio::to_i16(&[0.2; 32_000])).unwrap();

        let media = Media::default();
        on_meeting_stopped(&pool, &profile, &media, &settings, &m.id)
            .await
            .unwrap();
        let key = transcription_key(&m.id);
        for _ in 0..200 {
            if media
                .jobs
                .get(&key)
                .is_some_and(|j| j.state != crate::jobs::JobState::Running)
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let text = meeting::get(&pool, &m.id)
            .await
            .unwrap()
            .transcript
            .unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert_eq!(lines[0], "[00:01] Dana Whitfield: Hello.");
        // About 11 s in (decoding trims a few ms, so it shows as 10): the earlier
        // 10 s plus 1 s into the new audio. Only the new 2 s was sent (2 bytes a
        // sample, plus the header).
        assert!(lines[1].starts_with("[00:10] Speaker 1: Got "), "{text}");
        let sent: usize = lines[1].split_whitespace().nth(4).unwrap().parse().unwrap();
        assert!(sent < 44 + 2 * 33_000, "{sent}");

        // Stopping again with nothing new leaves it all alone.
        let before = media.jobs.get(&key).map(|j| j.state);
        on_meeting_stopped(&pool, &profile, &media, &settings, &m.id)
            .await
            .unwrap();
        assert_eq!(media.jobs.get(&key).map(|j| j.state), before);
        assert_eq!(
            meeting::get(&pool, &m.id)
                .await
                .unwrap()
                .transcript
                .unwrap(),
            text
        );
        std::fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn the_engine_follows_settings() {
        let mut s = Settings::default();
        assert!(matches!(engine_for(&s).unwrap(), Engine::Whisper(_)));
        s.transcription.engine = TranscriptionEngine::MacWhisper;
        s.transcription.macwhisper_path = "/nowhere/mw".into();
        let engine = engine_for(&s).unwrap();
        assert!(matches!(engine, Engine::MacWhisper(_)));
        // Not installed: stopping a meeting simply doesn't start a transcript.
        assert!(!engine.is_ready(Path::new("/nowhere")));
    }

    /// Mic and call go to `mw` separately: the mic isn't diarized and is you;
    /// the call keeps its detected speakers.
    #[cfg(unix)]
    #[test]
    fn two_tracks_label_you_and_the_detected_speakers() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("fm-two-{}", crate::util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mw = dir.join("mw");
        std::fs::write(
            &mw,
            r#"#!/bin/sh
case "$*" in
  *--no-speakers*) out='{"segments":[{"start":1000,"text":"Thanks for joining."}]}' ;;
  *) out='{"segments":[{"start":3000,"speaker":"Speaker 1","text":"Rollback is ready."},{"start":6000,"speaker":"Speaker 2","text":"Good news."}]}' ;;
esac
while [ "$1" != "-o" ]; do shift; done
echo "$out" > "$2"
"#,
        )
        .unwrap();
        std::fs::set_permissions(&mw, std::fs::Permissions::from_mode(0o755)).unwrap();
        let moves = Mutex::new(vec![]);
        let text = transcribe::format(
            &with_macwhisper(
                &mw,
                vec![0.3; 16_000],
                Some(vec![0.3; 16_000]),
                "Sam",
                Arc::new(AtomicBool::new(false)),
                |p| moves.lock().unwrap().push(p),
            )
            .unwrap(),
        );
        assert_eq!(
            text.trim(),
            "[00:01] Sam: Thanks for joining.\n\
             [00:03] Speaker 1: Rollback is ready.\n\
             [00:06] Speaker 2: Good news."
        );
        assert_eq!(*moves.lock().unwrap(), [50.0]);

        // One track: everyone is told apart by voice, including you.
        let text = transcribe::format(
            &with_macwhisper(
                &mw,
                vec![0.3; 16_000],
                None,
                "Sam",
                Arc::new(AtomicBool::new(false)),
                |_| {},
            )
            .unwrap(),
        );
        assert!(text.starts_with("[00:03] Speaker 1:"), "{text}");

        // No speakers detected: the lines are still there to be named.
        std::fs::write(
            &mw,
            "#!/bin/sh\nwhile [ \"$1\" != \"-o\" ]; do shift; done\necho '{\"segments\":[{\"start\":0,\"text\":\"Hi.\"}]}' > \"$2\"\n",
        )
        .unwrap();
        let text = transcribe::format(
            &with_macwhisper(
                &mw,
                vec![0.3; 16_000],
                None,
                "Sam",
                Arc::new(AtomicBool::new(false)),
                |_| {},
            )
            .unwrap(),
        );
        assert_eq!(text.trim(), "[00:00] Unknown: Hi.");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn me_label_is_first_name_or_me() {
        let mut s = Settings::default();
        assert_eq!(me_label(&s), "Me");
        s.sender_name = "Sam Rivera".into();
        assert_eq!(me_label(&s), "Sam");
    }

    #[tokio::test]
    async fn summary_prompt_uses_the_template_and_transcript() {
        let pool = crate::db::test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        fixtures::task(&pool, &m.id, "Upgrade firewall firmware").await;
        meeting::set_transcript(&pool, &m.id, Some("[00:01] We agreed on Friday.".into()))
            .await
            .unwrap();
        let p = summary_prompt(&pool, &Settings::default(), &m.id)
            .await
            .unwrap();
        assert!(p.contains("ACME-0001 Upgrade firewall firmware"));
        assert!(p.contains("[00:01] We agreed on Friday."));
        // No model saved and no Ollama to ask: nothing is sent, and it says why.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut settings = Settings::default();
        settings.ai.ollama_url = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let err = summarize(&pool, &settings, &m.id, Provider::Ollama)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("isn't installed or isn't running"), "{err}");
    }
}
