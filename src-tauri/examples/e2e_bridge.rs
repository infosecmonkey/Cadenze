//! Dev-only HTTP bridge for Playwright end-to-end tests.
//!
//! Tauri's macOS webview cannot be driven by Playwright, so E2E runs the
//! frontend in a browser and routes `invoke(cmd, args)` here through
//! `mockIPC`. Every call reaches the same domain functions the Tauri commands
//! use, against a fresh SQLite database. Never shipped: it is a Cargo example.
//!
//!   cargo run --example e2e_bridge            # listens on 127.0.0.1:1430
//!
//! POST /invoke/<command> with the args object as JSON. 200 = result, 400 = AppError.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};

use std::path::Path;

use cadenze_lib::ai::Provider;
use cadenze_lib::domain::{
    contact, customer, dashboard, decision, meeting, merge, nav, note, report as domain_report,
    roll_call, series, step, task, team, workspace,
};
use cadenze_lib::error::{AppError, AppResult};
use cadenze_lib::import::csv_import;
use cadenze_lib::{
    audio, backup, bundle, fluidvoice, media, report, settings, speakers, transcribe,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sqlx::SqlitePool;

fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> AppResult<T> {
    serde_json::from_value(args.get(name).cloned().unwrap_or(Value::Null))
        .map_err(|e| AppError::Validation(format!("bad argument {name}: {e}")))
}

fn ok<T: serde::Serialize>(v: T) -> AppResult<Value> {
    Ok(serde_json::to_value(v).expect("serializable"))
}

static SYNC_SERVER: std::sync::OnceLock<(String, cadenze_sync::AppState)> =
    std::sync::OnceLock::new();

/// Sync with a memory-only vault, so tests never touch the real keychain.
fn sync() -> &'static cadenze_lib::sync::service::Service {
    use cadenze_lib::sync::service::{MemoryVault, Service};
    static SYNC: std::sync::OnceLock<Service> = std::sync::OnceLock::new();
    SYNC.get_or_init(|| Service::new(Box::new(MemoryVault::default())))
}

/// Mirrors `commands.rs`: argument names are the camelCase ones the frontend sends.
async fn dispatch(pool: &SqlitePool, profile: &Path, cmd: &str, a: &Value) -> AppResult<Value> {
    let p = pool;
    let s = |n: &str| arg::<String>(a, n);
    match cmd {
        "nav_tree" => ok(nav::tree(p).await?),
        "list_customers" => ok(customer::list(p).await?),
        "get_customer" => ok(customer::get(p, &s("id")?).await?),
        "create_customer" => ok(customer::create(p, arg(a, "input")?).await?),
        "update_customer" => ok(customer::update(p, &s("id")?, arg(a, "input")?).await?),
        "delete_customer" => ok(customer::delete(p, &s("id")?).await?),
        "list_contacts" => ok(contact::list_for_customer(p, &s("customerId")?).await?),
        "create_contact" => match arg::<Option<String>>(a, "customerId")? {
            Some(id) => ok(contact::create(p, &id, arg(a, "input")?).await?),
            None => ok(contact::create_shared(p, arg(a, "input")?).await?),
        },
        "share_contact" => ok(contact::share(p, &s("id")?).await?),
        "update_contact" => ok(contact::update(p, &s("id")?, arg(a, "input")?).await?),
        "delete_contact" => ok(contact::delete(p, &s("id")?).await?),
        "list_series" => ok(series::list_for_customer(p, &s("customerId")?).await?),
        "get_series" => ok(series::get(p, &s("id")?).await?),
        "create_series" => ok(series::create(p, &s("customerId")?, arg(a, "input")?).await?),
        "update_series" => ok(series::update(p, &s("id")?, arg(a, "input")?).await?),
        "make_series" => ok(series::make_series(p, &s("id")?, arg(a, "input")?).await?),
        "create_one_off" => {
            ok(meeting::create_one_off(p, &s("customerId")?, arg(a, "input")?).await?)
        }
        "delete_series" => ok(series::delete(p, &s("id")?).await?),
        "list_stakeholders" => ok(series::list_stakeholders(p, &s("seriesId")?).await?),
        "set_stakeholders" => {
            ok(series::set_stakeholders(p, &s("seriesId")?, arg(a, "entries")?).await?)
        }
        "list_distribution" => ok(series::list_distribution(p, &s("seriesId")?).await?),
        "set_distribution" => {
            ok(series::set_distribution(p, &s("seriesId")?, arg(a, "contactIds")?).await?)
        }
        "list_meetings" => ok(meeting::list_for_series(p, &s("seriesId")?).await?),
        "get_meeting" => ok(meeting::get(p, &s("id")?).await?),
        "create_meeting" => ok(meeting::create(p, &s("seriesId")?, arg(a, "input")?).await?),
        "update_meeting" => ok(meeting::update(p, &s("id")?, arg(a, "input")?).await?),
        "delete_meeting" => ok(meeting::delete(p, &s("id")?).await?),
        "start_meeting" => ok(meeting::start(p, &s("id")?).await?),
        "stop_meeting" => {
            *RECORDING.lock().unwrap() = None;
            let ended: Option<String> = arg(a, "endedAt")?;
            ok(meeting::stop_at(p, &s("id")?, ended.as_deref()).await?)
        }
        "find_task_by_key" => ok(task::find_by_key(p, &s("key")?).await?),
        "list_auto_stopped" => ok(meeting::list_auto_stopped(p).await?),
        "dismiss_auto_stop" => ok(meeting::dismiss_auto_stop(p, &s("id")?).await?),
        "get_workspace" => ok(workspace::load(p, &s("meetingId")?).await?),
        "set_attendance" => {
            ok(
                roll_call::set_present(p, &s("meetingId")?, &s("contactId")?, arg(a, "present")?)
                    .await?,
            )
        }
        "merge_into_task" => {
            ok(merge::merge(p, &s("meetingId")?, &s("intoId")?, arg(a, "input")?).await?)
        }
        "task_history" => ok(merge::history(p, &s("taskId")?).await?),
        "send_history_to_task" => ok(merge::send_to_main(p, &s("taskId")?, &s("entryId")?).await?),
        "list_teams" => ok(team::list_for_series(p, &s("seriesId")?).await?),
        "create_team" => ok(team::create(p, &s("seriesId")?, &s("name")?).await?),
        "rename_team" => ok(team::rename(p, &s("id")?, &s("name")?).await?),
        "set_team_members" => ok(team::set_members(p, &s("id")?, arg(a, "contactIds")?).await?),
        "delete_team" => ok(team::delete(p, &s("id")?).await?),
        "set_join_mode" => {
            ok(
                roll_call::set_join_mode(p, &s("meetingId")?, &s("contactId")?, arg(a, "mode")?)
                    .await?,
            )
        }
        "add_attendee" => ok(roll_call::add_attendee(p, &s("meetingId")?, &s("contactId")?).await?),
        "create_task" => ok(task::create(p, &s("meetingId")?, arg(a, "input")?).await?),
        "update_task" => ok(task::update(p, &s("id")?, arg(a, "input")?).await?),
        "set_task_assignees" => ok(task::set_assignees(p, &s("id")?, arg(a, "input")?).await?),
        "delete_task" => ok(task::delete(p, &s("id")?).await?),
        "add_task_update" => ok(task::add_update(
            p,
            &s("taskId")?,
            &s("meetingId")?,
            arg(a, "body")?,
            arg(a, "percentComplete")?,
        )
        .await?),
        "edit_task_update" => {
            ok(task::edit_update(p, &s("id")?, s("body")?, arg(a, "percentComplete")?).await?)
        }
        "delete_task_update" => ok(task::delete_update(p, &s("id")?).await?),
        "add_task_step" => ok(step::add(p, &s("taskId")?, s("body")?).await?),
        "edit_task_step" => ok(step::edit(p, &s("id")?, s("body")?).await?),
        "set_task_step_done" => ok(step::set_done(p, &s("id")?, arg(a, "done")?).await?),
        "delete_task_step" => ok(step::delete(p, &s("id")?).await?),
        "convert_task_step" => ok(step::convert(p, &s("id")?, &s("meetingId")?).await?),
        "create_note" => ok(note::create(p, &s("meetingId")?, arg(a, "body")?).await?),
        "update_note" => ok(note::update(p, &s("id")?, arg(a, "body")?).await?),
        "delete_note" => ok(note::delete(p, &s("id")?).await?),
        "create_decision" => ok(decision::create(p, &s("meetingId")?, arg(a, "input")?).await?),
        "update_decision" => ok(decision::update(p, &s("id")?, arg(a, "input")?).await?),
        "delete_decision" => ok(decision::delete(p, &s("id")?).await?),
        "set_task_decisions" => {
            ok(
                decision::set_for_task(p, &s("taskId")?, &s("meetingId")?, arg(a, "decisionIds")?)
                    .await?,
            )
        }
        "get_dashboard" => ok(dashboard::load(p, &s("seriesId")?).await?),
        "get_minutes" => ok(report::minutes::build(p, &s("meetingId")?).await?),
        "set_meeting_summary" => ok(meeting::set_summary(p, &s("id")?, arg(a, "text")?).await?),
        "list_reports" => {
            let mut v = domain_report::list_for_meeting(p, &s("meetingId")?).await?;
            cadenze_lib::report::mark_files(profile, &mut v);
            ok(v)
        }
        "recording_here" => {
            let m = meeting::get(p, &s("meetingId")?).await?;
            ok(cadenze_lib::report::recording_here(
                profile,
                m.audio_path.as_deref(),
            ))
        }
        "search" => ok(cadenze_lib::search::search(
            p,
            &s("query")?,
            &arg(a, "scope")?,
            &arg::<Vec<String>>(a, "kinds")?,
            cadenze_lib::search::LIMIT,
        )
        .await?),
        "ask" => ok(cadenze_lib::ask::ask(
            p,
            &settings::load(profile)?,
            arg::<Provider>(a, "provider")?,
            &s("question")?,
            &arg(a, "scope")?,
            &arg::<Vec<cadenze_lib::ask::Turn>>(a, "history")?,
            arg::<Option<Vec<String>>>(a, "terms").unwrap_or(None),
        )
        .await?),
        "ask_preview" => ok(cadenze_lib::ask::prepare(
            p,
            &settings::load(profile)?,
            arg::<Provider>(a, "provider")?,
            &s("question")?,
            &arg(a, "scope")?,
            &arg::<Vec<cadenze_lib::ask::Turn>>(a, "history")?,
            None,
        )
        .await?),
        "help_pages" => ok(cadenze_lib::help::pages()),
        "help_page" => ok(cadenze_lib::help::page(&s("stem")?)?),
        // Nothing opens a browser in tests.
        "open_link" => ok(()),
        "generate_report" => ok(report::generate(p, profile, &s("meetingId")?).await?),
        // Nothing to open in a headless test run.
        "open_report" | "reveal_report" => ok(()),
        "send_report" => ok(report::send(p, profile, &s("id")?, arg(a, "request")?)
            .await?
            .report),
        "get_settings" => ok(settings::load(profile)?),
        "save_settings" => ok(settings::save(profile, &arg(a, "settings")?)?),
        // Never touch the real keychain from tests.
        "set_smtp_password" => ok(()),
        "has_smtp_password" => ok(false),
        "write_csv_template" => {
            std::fs::write(s("path")?, csv_import::template(arg(a, "kind")?))?;
            ok(())
        }
        "preview_csv" => ok(csv_import::preview(
            p,
            arg(a, "kind")?,
            &arg(a, "target")?,
            &std::fs::read_to_string(s("path")?)?,
        )
        .await?),
        "import_csv" => ok(csv_import::commit(
            p,
            profile,
            &settings::load(profile)?,
            arg(a, "kind")?,
            &arg(a, "target")?,
            &std::fs::read_to_string(s("path")?)?,
            arg(a, "mappings")?,
        )
        .await?),
        "export_bundle" => ok(bundle::export(
            p,
            profile,
            &settings::load(profile)?,
            arg(a, "scope")?,
            Path::new(&s("path")?),
        )
        .await?),
        "preview_bundle" => {
            ok(bundle::preview(p, Path::new(&s("path")?), &arg(a, "options")?).await?)
        }
        "import_bundle" => ok(bundle::apply(
            p,
            profile,
            &settings::load(profile)?,
            Path::new(&s("path")?),
            &arg(a, "options")?,
        )
        .await?),
        "list_backups" => ok(backup::list(profile, &settings::load(profile)?)),
        "backup_now" => ok(backup::run(p, profile, &settings::load(profile)?, "manual").await?),
        "e2e_sync_server" => {
            let (base, state) = SYNC_SERVER.get().expect("sync server");
            let code = cadenze_sync::add_device(&state.pool, &s("name")?)
                .await
                .map_err(AppError::Validation)?;
            ok(json!({ "base": base, "code": code }))
        }
        "sync_status" => ok(sync().status(p).await?),
        "sync_set_up" => ok(sync().set_up(p, &s("server")?, &s("code")?).await?),
        "sync_join" => ok(sync()
            .join(p, &s("server")?, &s("code")?, &s("phrase")?)
            .await?),
        "sync_now" => ok(sync().sync_now(p, Some(profile)).await?),
        "sync_nudge" => {
            sync().nudge();
            ok(())
        }
        "sync_phrase" => ok(sync().phrase()?),
        "sync_turn_off" => ok(sync().turn_off(p).await?),
        "sync_held" => ok(cadenze_lib::sync::service::held(p).await?),
        "sync_discard_held" => {
            ok(cadenze_lib::sync::service::discard_held(p, &s("table")?, &s("rowId")?).await?)
        }
        // The real command restarts the app; here it only stages the restore.
        "restore_backup" => ok(backup::stage_restore(profile, Path::new(&s("path")?))?),
        "set_transcript" => ok(meeting::set_transcript(p, &s("id")?, arg(a, "text")?).await?),
        "recording_clip" => ok(media::recording_clip(
            p,
            profile,
            &s("meetingId")?,
            arg(a, "start")?,
            arg(a, "seconds")?,
        )
        .await?),
        "write_test_recording" => {
            let id = s("id")?;
            let rel = audio::opus_relative(&id, audio::Track::Mic);
            std::fs::create_dir_all(audio::dir(profile))?;
            let tone: Vec<f32> = (0..16_000 * 20)
                .map(|i| (i as f32 * 0.05).sin() * 0.3)
                .collect();
            audio::opus::encode_file(&tone, &profile.join(&rel))?;
            ok(meeting::set_audio_path(p, &id, &rel).await?)
        }
        "action_items" => ok(cadenze_lib::report::action_items::preview(
            p,
            &settings::load(profile)?,
            &s("meetingId")?,
            arg(a, "scope")?,
        )
        .await?),
        // Written but not opened in tests; the path lets a test check it.
        "open_action_items_pdf" => ok(cadenze_lib::report::action_items::write_pdf(
            p,
            profile,
            &s("meetingId")?,
            arg(a, "scope")?,
        )
        .await?),
        "action_items_history" => {
            ok(cadenze_lib::report::action_items::history(p, &s("meetingId")?).await?)
        }
        // Drafts aren't opened in tests.
        "send_action_items" => ok(cadenze_lib::report::action_items::send(
            p,
            profile,
            &s("meetingId")?,
            arg(a, "request")?,
        )
        .await?),
        "transcript_voices" => ok(speakers::voices(&s("text")?)),
        "rename_speakers" => {
            ok(
                media::rename_speakers(p, &s("id")?, &arg::<Vec<speakers::Rename>>(a, "renames")?)
                    .await?,
            )
        }
        "summary_prompt" => {
            ok(media::summary_prompt(p, &settings::load(profile)?, &s("meetingId")?).await?)
        }
        // Cloud providers would need the real keychain; tests use Ollama.
        "summarize_meeting" => ok(media::summarize(
            p,
            &settings::load(profile)?,
            &s("meetingId")?,
            arg::<Provider>(a, "provider")?,
        )
        .await?),
        "generate_sample_data" => ok(cadenze_lib::sample::generate(p).await?),
        "set_audio_path_for_test" => {
            // A stand-in file: a path with nothing behind it reads as a
            // recording made on another Mac.
            std::fs::create_dir_all(profile.join("media/audio"))?;
            std::fs::write(profile.join("media/audio/test.opus"), b"")?;
            ok(meeting::set_audio_path(p, &s("id")?, "media/audio/test.opus").await?)
        }
        "macwhisper_status" => ok(
            json!({"installed": true, "version": "MacWhisper 15.9 (1590)", "model": "Test model"}),
        ),
        "fluidvoice_status" => {
            let port = settings::load(profile)?.transcription.fluidvoice_port;
            ok(fluidvoice::status(&fluidvoice::base_url(port)).await)
        }
        "fluidvoice_recordings" => {
            let port = settings::load(profile)?.transcription.fluidvoice_port;
            let m = meeting::get(p, &s("meetingId")?).await?;
            let span = (m.started_at.as_deref(), m.ended_at.as_deref());
            ok(fluidvoice::recordings(&fluidvoice::base_url(port), span).await?)
        }
        "import_fluidvoice" => {
            let st = settings::load(profile)?;
            let id = s("meetingId")?;
            let m = meeting::get(p, &id).await?;
            let text = fluidvoice::transcript(
                &fluidvoice::base_url(st.transcription.fluidvoice_port),
                &arg::<fluidvoice::Recording>(a, "recording")?,
                &media::me_label(&st),
                m.started_at.as_deref(),
            )
            .await?;
            ok(meeting::set_transcript(p, &id, Some(text)).await?)
        }
        "ollama_models" => ok(cadenze_lib::ai::ollama_models(&s("url")?).await?),
        "ai_key_status" => ok(
            json!({"Anthropic": false, "OpenAI": false, "Gemini": false, "AzureOpenAI": false, "Ollama": true, "OllamaRemote": true}),
        ),
        "set_ai_key" => ok(()),
        // No microphone in tests: the real consent/running checks, a simulated recorder.
        "start_recording" => {
            let id = s("meetingId")?;
            media::check_can_record(p, &id, arg(a, "acknowledge")?).await?;
            *RECORDING.lock().unwrap() = Some(id);
            ok(recording())
        }
        "stop_recording" => {
            *RECORDING.lock().unwrap() = None;
            ok(recording())
        }
        "recording_status" => ok(recording()),
        "transcription_status" | "model_download_status" => ok(Value::Null),
        "list_whisper_models" => ok(transcribe::MODELS
            .iter()
            .map(|m| {
                json!({"id": m.id, "file": m.file, "url": m.url, "size_mb": m.size_mb,
                "description": m.description, "english": m.english,
                "speaker_turns": m.speaker_turns, "downloaded": false, "download": null})
            })
            .collect::<Vec<_>>()),
        _ => Err(AppError::Validation(format!("unknown command {cmd}"))),
    }
}

static RECORDING: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn recording() -> Value {
    let id = RECORDING.lock().unwrap().clone();
    json!({"meeting_id": id, "level": if id.is_some() { 0.08 } else { 0.0 }, "seconds": 12.0,
        "device": "Test mic", "system": id.is_some(), "system_level": 0.05, "system_error": null})
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: POST, OPTIONS\r\n\
         Access-Control-Allow-Headers: content-type\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

async fn handle(pool: &SqlitePool, profile: &Path, mut stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line == "\r\n" || line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("content-length")
        {
            content_length = v.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; content_length];
    reader.read_exact(&mut body)?;

    let mut parts = request_line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    if method == "OPTIONS" {
        respond(&mut stream, "204 No Content", "");
        return Ok(());
    }
    let Some(cmd) = path.strip_prefix("/invoke/") else {
        respond(&mut stream, "404 Not Found", "{}");
        return Ok(());
    };
    let args: Value = serde_json::from_slice(&body).unwrap_or(json!({}));
    match dispatch(pool, profile, cmd, &args).await {
        Ok(v) => respond(&mut stream, "200 OK", &v.to_string()),
        Err(e) => respond(
            &mut stream,
            "400 Bad Request",
            &serde_json::to_string(&e).expect("serializable"),
        ),
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    let port = std::env::var("E2E_BRIDGE_PORT").unwrap_or_else(|_| "1430".into());
    let dir = std::env::temp_dir().join(format!("cadenze-e2e-{}", cadenze_lib::util::new_id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let pool = cadenze_lib::db::open(&dir.join("e2e.db"))
        .await
        .expect("open db");
    // A real sync server, for the Settings → Sync tests.
    let state = cadenze_sync::open(&dir.join("sync-server"))
        .await
        .expect("sync server");
    let sync_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind sync");
    let base = format!("http://{}", sync_listener.local_addr().expect("addr"));
    tokio::spawn(cadenze_sync::serve_on(sync_listener, state.clone()));
    SYNC_SERVER.set((base, state)).ok();
    let listener = TcpListener::bind(format!("127.0.0.1:{port}")).expect("bind");
    println!(
        "e2e bridge listening on 127.0.0.1:{port} (db in {})",
        dir.display()
    );
    for stream in listener.incoming().flatten() {
        if let Err(e) = handle(&pool, &dir, stream).await {
            eprintln!("request failed: {e}");
        }
    }
}
