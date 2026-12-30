pub mod ai;
pub mod ask;
pub mod audio;
pub mod backup;
pub mod bundle;
mod commands;
pub mod db;
pub mod domain;
pub mod error;
pub mod fluidvoice;
pub mod help;
pub mod import;
pub mod jobs;
pub mod legacy;
pub mod macwhisper;
pub mod media;
pub mod report;
pub mod rows;
pub mod sample;
pub mod search;
pub mod settings;
pub mod speakers;
pub mod sync;
pub mod transcribe;
pub mod util;

use std::path::PathBuf;

use sqlx::SqlitePool;
use tauri::{AppHandle, Manager, RunEvent};

pub struct AppState {
    pub pool: SqlitePool,
    /// The active recording and background jobs.
    pub media: media::Media,
    /// Holds the database, settings.json and media/ (reports, drafts).
    pub profile_dir: PathBuf,
    /// Background sync with this user's other devices (off unless set up).
    pub sync: std::sync::Arc<sync::service::Service>,
}

/// Where the profile lives: `$CADENZE_DATA_DIR` if set (handy for testing
/// against a scratch database), otherwise `<app data>/profiles/default`.
/// Returns whether FortiMeeting's data was just moved in (see `legacy`).
fn profile_dir(app: &AppHandle) -> Result<(PathBuf, bool), Box<dyn std::error::Error>> {
    let var = std::env::var_os("CADENZE_DATA_DIR")
        .or_else(|| std::env::var_os(legacy::LEGACY_DATA_DIR_VAR));
    let (dir, adopted) = match var {
        Some(dir) => (PathBuf::from(dir), false),
        None => {
            let root = app.path().app_data_dir()?;
            let adopted = legacy::adopt_legacy_folder(&root)?;
            (root.join("profiles").join("default"), adopted)
        }
    };
    std::fs::create_dir_all(&dir)?;
    legacy::rename_legacy_db(&dir)?;
    Ok((dir, adopted))
}

/// Checks every 10 minutes whether a scheduled backup is due.
fn spawn_backup_schedule(pool: SqlitePool, profile: PathBuf) {
    tauri::async_runtime::spawn(async move {
        loop {
            if let Ok(s) = settings::load(&profile)
                && backup::due(&profile, &s, chrono::Local::now().naive_local())
                && let Err(e) = backup::run(&pool, &profile, &s, "scheduled").await
            {
                eprintln!("scheduled backup failed: {e}");
            }
            tokio::time::sleep(std::time::Duration::from_secs(600)).await;
        }
    });
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let (profile_dir, adopted) = profile_dir(app.handle())?;
            if adopted {
                eprintln!("moved FortiMeeting's data into Cadenze");
            }
            // A restore chosen last session is swapped in before anything opens.
            let restored = backup::apply_pending_restore(&profile_dir)?;
            if restored {
                eprintln!("restored data from a backup");
            }
            let db_path = profile_dir.join(db::DB_FILE);
            let pool = tauri::async_runtime::block_on(async {
                let pool = db::open(&db_path).await?;
                // A restored database's sync position is out of date.
                if restored && sync::after_restore(&pool).await? {
                    eprintln!("sync starts over after the restore");
                }
                // A meeting still running here means the last session crashed.
                domain::meeting::recover_interrupted(&pool).await?;
                // Audio left unencoded by a crash becomes the meeting's recording.
                media::finalize_pending(&pool, &profile_dir).await;
                if adopted && let Err(e) = legacy::fill_company_name(&pool, &profile_dir).await {
                    eprintln!("couldn't name your company: {e}");
                }
                Ok::<_, error::AppError>(pool)
            })?;
            spawn_backup_schedule(pool.clone(), profile_dir.clone());
            let sync = std::sync::Arc::new(sync::service::Service::keychain());
            {
                let (sync, pool, profile) = (sync.clone(), pool.clone(), profile_dir.clone());
                tauri::async_runtime::spawn(async move { sync.run_forever(pool, profile).await });
            }
            app.manage(AppState {
                pool,
                profile_dir,
                media: media::Media::default(),
                sync,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::nav_tree,
            commands::list_customers,
            commands::get_customer,
            commands::create_customer,
            commands::update_customer,
            commands::delete_customer,
            commands::list_contacts,
            commands::create_contact,
            commands::update_contact,
            commands::delete_contact,
            commands::share_contact,
            commands::list_series,
            commands::get_series,
            commands::create_series,
            commands::update_series,
            commands::make_series,
            commands::create_one_off,
            commands::delete_series,
            commands::list_stakeholders,
            commands::set_stakeholders,
            commands::list_distribution,
            commands::set_distribution,
            commands::list_meetings,
            commands::get_meeting,
            commands::create_meeting,
            commands::update_meeting,
            commands::delete_meeting,
            commands::start_meeting,
            commands::stop_meeting,
            commands::find_task_by_key,
            commands::list_auto_stopped,
            commands::dismiss_auto_stop,
            commands::get_workspace,
            commands::set_attendance,
            commands::add_attendee,
            commands::set_join_mode,
            commands::merge_into_task,
            commands::task_history,
            commands::send_history_to_task,
            commands::list_teams,
            commands::create_team,
            commands::rename_team,
            commands::set_team_members,
            commands::delete_team,
            commands::create_task,
            commands::update_task,
            commands::set_task_assignees,
            commands::delete_task,
            commands::add_task_update,
            commands::edit_task_update,
            commands::delete_task_update,
            commands::add_task_step,
            commands::edit_task_step,
            commands::set_task_step_done,
            commands::delete_task_step,
            commands::convert_task_step,
            commands::create_note,
            commands::update_note,
            commands::delete_note,
            commands::create_decision,
            commands::update_decision,
            commands::delete_decision,
            commands::set_task_decisions,
            commands::get_dashboard,
            commands::get_minutes,
            commands::set_meeting_summary,
            commands::list_reports,
            commands::generate_report,
            commands::open_report,
            commands::reveal_report,
            commands::send_report,
            commands::action_items,
            commands::action_items_history,
            commands::open_action_items_pdf,
            commands::send_action_items,
            commands::get_settings,
            commands::save_settings,
            commands::set_smtp_password,
            commands::has_smtp_password,
            commands::write_csv_template,
            commands::preview_csv,
            commands::import_csv,
            commands::export_bundle,
            commands::preview_bundle,
            commands::import_bundle,
            commands::list_backups,
            commands::backup_now,
            commands::recording_here,
            commands::search,
            commands::ask,
            commands::ask_preview,
            commands::help_pages,
            commands::help_page,
            commands::open_link,
            commands::sync_status,
            commands::sync_set_up,
            commands::sync_join,
            commands::sync_now,
            commands::sync_nudge,
            commands::sync_phrase,
            commands::sync_turn_off,
            commands::sync_held,
            commands::sync_discard_held,
            commands::restore_backup,
            commands::start_recording,
            commands::stop_recording,
            commands::recording_status,
            commands::reveal_recording,
            commands::ollama_models,
            commands::macwhisper_status,
            commands::fluidvoice_status,
            commands::fluidvoice_recordings,
            commands::import_fluidvoice,
            commands::generate_sample_data,
            commands::transcribe_meeting,
            commands::transcription_status,
            commands::cancel_transcription,
            commands::set_transcript,
            commands::transcript_voices,
            commands::recording_clip,
            commands::rename_speakers,
            commands::list_whisper_models,
            commands::download_whisper_model,
            commands::cancel_model_download,
            commands::summary_prompt,
            commands::summarize_meeting,
            commands::set_ai_key,
            commands::ai_key_status,
        ])
        .build(tauri::generate_context!())
        .expect("failed to start Cadenze");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            // Stop any running meeting (flagged so the next launch offers to
            // resume), then close the pool to checkpoint the WAL.
            if let Some(state) = handle.try_state::<AppState>() {
                tauri::async_runtime::block_on(async {
                    // Finish any recording so nothing is lost on close.
                    if let Err(e) = state.media.stop(None) {
                        eprintln!("failed to stop recording: {e}");
                    }
                    media::finalize_pending(&state.pool, &state.profile_dir).await;
                    if let Err(e) = domain::meeting::auto_stop_running(&state.pool).await {
                        eprintln!("failed to auto-stop meetings: {e}");
                    }
                    match settings::load(&state.profile_dir) {
                        Ok(s) if s.backup.on_close => {
                            if let Err(e) =
                                backup::run(&state.pool, &state.profile_dir, &s, "app-close").await
                            {
                                eprintln!("backup on close failed: {e}");
                            }
                        }
                        Ok(_) => {}
                        Err(e) => eprintln!("could not read settings on close: {e}"),
                    }
                    state.pool.close().await;
                });
            }
        }
    });
}
