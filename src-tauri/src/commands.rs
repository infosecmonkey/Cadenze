//! Tauri commands. Each one only unwraps state and delegates to `domain`.

use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use std::collections::HashMap;
use std::path::Path;

use crate::AppState;
use crate::ai::{self, Provider};
use crate::backup::{self, BackupInfo, BackupOutcome};
use crate::bundle::{self, ExportSummary, ImportOptions, ImportPlan, ImportResult, Scope};
use crate::domain::contact::{self, Contact, ContactInput};
use crate::domain::customer::{self, Customer, CustomerInput};
use crate::domain::dashboard::{self, Dashboard};
use crate::domain::decision::{self, DecisionInput, DecisionView};
use crate::domain::meeting::{self, Meeting, MeetingInput};
use crate::domain::merge;
use crate::domain::nav::{self, NavCustomer};
use crate::domain::note::{self, Note};
use crate::domain::report::{self as domain_report, ReportView};
use crate::domain::roll_call::{self, RollCallEntry};
use crate::domain::series::{
    self, MeetingSeries, SeriesContact, SeriesDistribution, SeriesInput, StakeholderInput,
};
use crate::domain::step;
use crate::domain::task::{self, AssigneesInput, NewTask, TaskInput, TaskView};
use crate::domain::team;
use crate::domain::workspace::{self, Workspace};
use crate::error::{AppError, AppResult};
use crate::fluidvoice;
use crate::import::csv_import::{
    self, CsvKind, EmailMapping, ImportSummary, Preview as CsvPreview, Target as CsvTarget,
};
use crate::jobs::Job;
use crate::macwhisper;
use crate::media::{self, RecordingStatus};
use crate::report::action_items;
use crate::report::minutes::{self, Minutes};
use crate::report::{self, SendRequest};
use crate::sample;
use crate::settings::{self, Settings};
use crate::speakers;
use crate::sync;
use crate::transcribe;

type S<'a> = State<'a, AppState>;

#[tauri::command]
pub async fn nav_tree(state: S<'_>) -> AppResult<Vec<NavCustomer>> {
    nav::tree(&state.pool).await
}

// Customers

#[tauri::command]
pub async fn list_customers(state: S<'_>) -> AppResult<Vec<Customer>> {
    customer::list(&state.pool).await
}

#[tauri::command]
pub async fn get_customer(state: S<'_>, id: String) -> AppResult<Customer> {
    customer::get(&state.pool, &id).await
}

#[tauri::command]
pub async fn create_customer(state: S<'_>, input: CustomerInput) -> AppResult<Customer> {
    customer::create(&state.pool, input).await
}

#[tauri::command]
pub async fn update_customer(
    state: S<'_>,
    id: String,
    input: CustomerInput,
) -> AppResult<Customer> {
    customer::update(&state.pool, &id, input).await
}

#[tauri::command]
pub async fn delete_customer(state: S<'_>, id: String) -> AppResult<()> {
    customer::delete(&state.pool, &id).await
}

// Contacts

#[tauri::command]
pub async fn list_contacts(state: S<'_>, customer_id: String) -> AppResult<Vec<Contact>> {
    contact::list_for_customer(&state.pool, &customer_id).await
}

/// `customer_id` None creates a contact shared with every customer.
#[tauri::command]
pub async fn create_contact(
    state: S<'_>,
    customer_id: Option<String>,
    input: ContactInput,
) -> AppResult<Contact> {
    match customer_id {
        Some(id) => contact::create(&state.pool, &id, input).await,
        None => contact::create_shared(&state.pool, input).await,
    }
}

#[tauri::command]
pub async fn share_contact(state: S<'_>, id: String) -> AppResult<Contact> {
    contact::share(&state.pool, &id).await
}

#[tauri::command]
pub async fn update_contact(state: S<'_>, id: String, input: ContactInput) -> AppResult<Contact> {
    contact::update(&state.pool, &id, input).await
}

#[tauri::command]
pub async fn delete_contact(state: S<'_>, id: String) -> AppResult<()> {
    contact::delete(&state.pool, &id).await
}

// Series

#[tauri::command]
pub async fn list_series(state: S<'_>, customer_id: String) -> AppResult<Vec<MeetingSeries>> {
    series::list_for_customer(&state.pool, &customer_id).await
}

#[tauri::command]
pub async fn get_series(state: S<'_>, id: String) -> AppResult<MeetingSeries> {
    series::get(&state.pool, &id).await
}

#[tauri::command]
pub async fn create_series(
    state: S<'_>,
    customer_id: String,
    input: SeriesInput,
) -> AppResult<MeetingSeries> {
    series::create(&state.pool, &customer_id, input).await
}

#[tauri::command]
pub async fn update_series(
    state: S<'_>,
    id: String,
    input: SeriesInput,
) -> AppResult<MeetingSeries> {
    series::update(&state.pool, &id, input).await
}

#[tauri::command]
pub async fn make_series(state: S<'_>, id: String, input: SeriesInput) -> AppResult<MeetingSeries> {
    series::make_series(&state.pool, &id, input).await
}

#[tauri::command]
pub async fn create_one_off(
    state: S<'_>,
    customer_id: String,
    input: crate::domain::meeting::MeetingInput,
) -> AppResult<crate::domain::meeting::Meeting> {
    crate::domain::meeting::create_one_off(&state.pool, &customer_id, input).await
}

#[tauri::command]
pub async fn delete_series(state: S<'_>, id: String) -> AppResult<()> {
    series::delete(&state.pool, &id).await
}

#[tauri::command]
pub async fn list_stakeholders(state: S<'_>, series_id: String) -> AppResult<Vec<SeriesContact>> {
    series::list_stakeholders(&state.pool, &series_id).await
}

#[tauri::command]
pub async fn set_stakeholders(
    state: S<'_>,
    series_id: String,
    entries: Vec<StakeholderInput>,
) -> AppResult<Vec<SeriesContact>> {
    series::set_stakeholders(&state.pool, &series_id, entries).await
}

#[tauri::command]
pub async fn list_distribution(
    state: S<'_>,
    series_id: String,
) -> AppResult<Vec<SeriesDistribution>> {
    series::list_distribution(&state.pool, &series_id).await
}

#[tauri::command]
pub async fn set_distribution(
    state: S<'_>,
    series_id: String,
    contact_ids: Vec<String>,
) -> AppResult<Vec<SeriesDistribution>> {
    series::set_distribution(&state.pool, &series_id, contact_ids).await
}

// Meetings

#[tauri::command]
pub async fn list_meetings(state: S<'_>, series_id: String) -> AppResult<Vec<Meeting>> {
    meeting::list_for_series(&state.pool, &series_id).await
}

#[tauri::command]
pub async fn get_meeting(state: S<'_>, id: String) -> AppResult<Meeting> {
    meeting::get(&state.pool, &id).await
}

#[tauri::command]
pub async fn create_meeting(
    state: S<'_>,
    series_id: String,
    input: MeetingInput,
) -> AppResult<Meeting> {
    meeting::create(&state.pool, &series_id, input).await
}

#[tauri::command]
pub async fn update_meeting(state: S<'_>, id: String, input: MeetingInput) -> AppResult<Meeting> {
    meeting::update(&state.pool, &id, input).await
}

#[tauri::command]
pub async fn delete_meeting(state: S<'_>, id: String) -> AppResult<()> {
    meeting::delete(&state.pool, &id).await
}

// Meeting lifecycle

#[tauri::command]
pub async fn start_meeting(state: S<'_>, id: String) -> AppResult<Meeting> {
    meeting::start(&state.pool, &id).await
}

/// Stops the meeting, then backs up in the background if enabled.
#[tauri::command]
pub async fn stop_meeting(
    state: S<'_>,
    id: String,
    ended_at: Option<String>,
) -> AppResult<Meeting> {
    let m = meeting::stop_at(&state.pool, &id, ended_at.as_deref()).await?;
    let s = settings::load(&state.profile_dir)?;
    // End and encode the recording; transcribe in the background if enabled.
    media::on_meeting_stopped(&state.pool, &state.profile_dir, &state.media, &s, &id).await?;
    let m = meeting::get(&state.pool, &m.id).await?;
    state.sync.nudge();
    if s.backup.on_stop {
        let (pool, profile) = (state.pool.clone(), state.profile_dir.clone());
        tauri::async_runtime::spawn(async move {
            if let Err(e) = backup::run(&pool, &profile, &s, "meeting-stop").await {
                eprintln!("backup after stop failed: {e}");
            }
        });
    }
    Ok(m)
}

#[tauri::command]
pub async fn find_task_by_key(state: S<'_>, key: String) -> AppResult<task::TaskLink> {
    task::find_by_key(&state.pool, &key).await
}

#[tauri::command]
pub async fn list_auto_stopped(state: S<'_>) -> AppResult<Vec<Meeting>> {
    meeting::list_auto_stopped(&state.pool).await
}

#[tauri::command]
pub async fn dismiss_auto_stop(state: S<'_>, id: String) -> AppResult<Meeting> {
    meeting::dismiss_auto_stop(&state.pool, &id).await
}

// Workspace

#[tauri::command]
pub async fn get_workspace(state: S<'_>, meeting_id: String) -> AppResult<Workspace> {
    workspace::load(&state.pool, &meeting_id).await
}

#[tauri::command]
pub async fn set_attendance(
    state: S<'_>,
    meeting_id: String,
    contact_id: String,
    present: bool,
) -> AppResult<Vec<RollCallEntry>> {
    roll_call::set_present(&state.pool, &meeting_id, &contact_id, present).await
}

// Merge

#[tauri::command]
pub async fn merge_into_task(
    state: S<'_>,
    meeting_id: String,
    into_id: String,
    input: merge::MergeInput,
) -> AppResult<TaskView> {
    merge::merge(&state.pool, &meeting_id, &into_id, input).await
}

#[tauri::command]
pub async fn task_history(state: S<'_>, task_id: String) -> AppResult<Vec<merge::MergedItem>> {
    merge::history(&state.pool, &task_id).await
}

#[tauri::command]
pub async fn send_history_to_task(
    state: S<'_>,
    task_id: String,
    entry_id: String,
) -> AppResult<TaskView> {
    merge::send_to_main(&state.pool, &task_id, &entry_id).await
}

// Teams

#[tauri::command]
pub async fn list_teams(state: S<'_>, series_id: String) -> AppResult<Vec<team::TeamView>> {
    team::list_for_series(&state.pool, &series_id).await
}

#[tauri::command]
pub async fn create_team(
    state: S<'_>,
    series_id: String,
    name: String,
) -> AppResult<team::TeamView> {
    team::create(&state.pool, &series_id, &name).await
}

#[tauri::command]
pub async fn rename_team(state: S<'_>, id: String, name: String) -> AppResult<team::TeamView> {
    team::rename(&state.pool, &id, &name).await
}

#[tauri::command]
pub async fn set_team_members(
    state: S<'_>,
    id: String,
    contact_ids: Vec<String>,
) -> AppResult<team::TeamView> {
    team::set_members(&state.pool, &id, contact_ids).await
}

#[tauri::command]
pub async fn delete_team(state: S<'_>, id: String) -> AppResult<()> {
    team::delete(&state.pool, &id).await
}

#[tauri::command]
pub async fn set_join_mode(
    state: S<'_>,
    meeting_id: String,
    contact_id: String,
    mode: roll_call::JoinMode,
) -> AppResult<Vec<roll_call::RollCallEntry>> {
    roll_call::set_join_mode(&state.pool, &meeting_id, &contact_id, mode).await
}

#[tauri::command]
pub async fn add_attendee(
    state: S<'_>,
    meeting_id: String,
    contact_id: String,
) -> AppResult<Vec<RollCallEntry>> {
    roll_call::add_attendee(&state.pool, &meeting_id, &contact_id).await
}

// Tasks

#[tauri::command]
pub async fn create_task(state: S<'_>, meeting_id: String, input: NewTask) -> AppResult<TaskView> {
    task::create(&state.pool, &meeting_id, input).await
}

#[tauri::command]
pub async fn update_task(state: S<'_>, id: String, input: TaskInput) -> AppResult<TaskView> {
    task::update(&state.pool, &id, input).await
}

#[tauri::command]
pub async fn set_task_assignees(
    state: S<'_>,
    id: String,
    input: AssigneesInput,
) -> AppResult<TaskView> {
    task::set_assignees(&state.pool, &id, input).await
}

#[tauri::command]
pub async fn delete_task(state: S<'_>, id: String) -> AppResult<()> {
    task::delete(&state.pool, &id).await
}

#[tauri::command]
pub async fn add_task_update(
    state: S<'_>,
    task_id: String,
    meeting_id: String,
    body: String,
    percent_complete: Option<i64>,
) -> AppResult<TaskView> {
    task::add_update(&state.pool, &task_id, &meeting_id, body, percent_complete).await
}

#[tauri::command]
pub async fn edit_task_update(
    state: S<'_>,
    id: String,
    body: String,
    percent_complete: Option<i64>,
) -> AppResult<TaskView> {
    task::edit_update(&state.pool, &id, body, percent_complete).await
}

#[tauri::command]
pub async fn delete_task_update(state: S<'_>, id: String) -> AppResult<TaskView> {
    task::delete_update(&state.pool, &id).await
}

// Next steps

#[tauri::command]
pub async fn add_task_step(state: S<'_>, task_id: String, body: String) -> AppResult<TaskView> {
    step::add(&state.pool, &task_id, body).await
}

#[tauri::command]
pub async fn edit_task_step(state: S<'_>, id: String, body: String) -> AppResult<TaskView> {
    step::edit(&state.pool, &id, body).await
}

#[tauri::command]
pub async fn set_task_step_done(state: S<'_>, id: String, done: bool) -> AppResult<TaskView> {
    step::set_done(&state.pool, &id, done).await
}

#[tauri::command]
pub async fn delete_task_step(state: S<'_>, id: String) -> AppResult<TaskView> {
    step::delete(&state.pool, &id).await
}

#[tauri::command]
pub async fn convert_task_step(
    state: S<'_>,
    id: String,
    meeting_id: String,
) -> AppResult<step::Converted> {
    step::convert(&state.pool, &id, &meeting_id).await
}

// Notes

#[tauri::command]
pub async fn create_note(state: S<'_>, meeting_id: String, body: String) -> AppResult<Note> {
    note::create(&state.pool, &meeting_id, body).await
}

#[tauri::command]
pub async fn update_note(state: S<'_>, id: String, body: String) -> AppResult<Note> {
    note::update(&state.pool, &id, body).await
}

#[tauri::command]
pub async fn delete_note(state: S<'_>, id: String) -> AppResult<()> {
    note::delete(&state.pool, &id).await
}

// Decisions

#[tauri::command]
pub async fn create_decision(
    state: S<'_>,
    meeting_id: String,
    input: DecisionInput,
) -> AppResult<DecisionView> {
    decision::create(&state.pool, &meeting_id, input).await
}

#[tauri::command]
pub async fn update_decision(
    state: S<'_>,
    id: String,
    input: DecisionInput,
) -> AppResult<DecisionView> {
    decision::update(&state.pool, &id, input).await
}

#[tauri::command]
pub async fn delete_decision(state: S<'_>, id: String) -> AppResult<()> {
    decision::delete(&state.pool, &id).await
}

#[tauri::command]
pub async fn set_task_decisions(
    state: S<'_>,
    task_id: String,
    meeting_id: String,
    decision_ids: Vec<String>,
) -> AppResult<Vec<DecisionView>> {
    decision::set_for_task(&state.pool, &task_id, &meeting_id, decision_ids).await
}

// Dashboard and minutes

#[tauri::command]
pub async fn get_dashboard(state: S<'_>, series_id: String) -> AppResult<Dashboard> {
    dashboard::load(&state.pool, &series_id).await
}

#[tauri::command]
pub async fn get_minutes(state: S<'_>, meeting_id: String) -> AppResult<Minutes> {
    let company = settings::load(&state.profile_dir)?.company_name;
    Ok(minutes::build(&state.pool, &meeting_id)
        .await?
        .with_company(&company))
}

#[tauri::command]
pub async fn set_meeting_summary(state: S<'_>, id: String, text: String) -> AppResult<Meeting> {
    meeting::set_summary(&state.pool, &id, text).await
}

#[tauri::command]
pub async fn list_reports(state: S<'_>, meeting_id: String) -> AppResult<Vec<ReportView>> {
    let mut views = domain_report::list_for_meeting(&state.pool, &meeting_id).await?;
    report::mark_files(&state.profile_dir, &mut views);
    Ok(views)
}

#[tauri::command]
pub async fn recording_here(state: S<'_>, meeting_id: String) -> AppResult<bool> {
    let m = meeting::get(&state.pool, &meeting_id).await?;
    Ok(report::recording_here(
        &state.profile_dir,
        m.audio_path.as_deref(),
    ))
}

#[tauri::command]
pub async fn search(
    state: S<'_>,
    query: String,
    scope: crate::search::Scope,
    kinds: Vec<String>,
) -> AppResult<crate::search::Results> {
    crate::search::search(&state.pool, &query, &scope, &kinds, crate::search::LIMIT).await
}

/// Asks a model about what search finds (docs/design/meeting-chat.md).
#[tauri::command]
pub async fn ask(
    state: S<'_>,
    question: String,
    scope: crate::search::Scope,
    provider: Provider,
    history: Vec<crate::ask::Turn>,
    terms: Option<Vec<String>>,
) -> AppResult<crate::ask::Answer> {
    let s = settings::load(&state.profile_dir)?;
    crate::ask::ask(
        &state.pool,
        &s,
        provider,
        &question,
        &scope,
        &history,
        terms,
    )
    .await
}

/// What [`ask`] would send, without sending it.
#[tauri::command]
pub async fn ask_preview(
    state: S<'_>,
    question: String,
    scope: crate::search::Scope,
    provider: Provider,
    history: Vec<crate::ask::Turn>,
) -> AppResult<crate::ask::Prepared> {
    let s = settings::load(&state.profile_dir)?;
    crate::ask::prepare(&state.pool, &s, provider, &question, &scope, &history, None).await
}

#[tauri::command]
pub fn help_pages() -> Vec<crate::help::PageInfo> {
    crate::help::pages()
}

#[tauri::command]
pub fn help_page(stem: String) -> AppResult<&'static str> {
    crate::help::page(&stem)
}

/// Opens a web link from the manual in the browser.
#[tauri::command]
pub async fn open_link(app: AppHandle, url: String) -> AppResult<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(AppError::Validation("Only web links can be opened".into()));
    }
    app.opener()
        .open_url(url, None::<String>)
        .map_err(opener_error)
}

#[tauri::command]
pub async fn generate_report(state: S<'_>, meeting_id: String) -> AppResult<ReportView> {
    report::generate(&state.pool, &state.profile_dir, &meeting_id).await
}

fn report_path(state: &AppState, view: &ReportView) -> String {
    report::absolute(&state.profile_dir, &view.report.pdf_path)
        .to_string_lossy()
        .into_owned()
}

fn opener_error(e: tauri_plugin_opener::Error) -> AppError {
    AppError::Validation(format!("Could not open it: {e}"))
}

#[tauri::command]
pub async fn open_report(app: AppHandle, state: S<'_>, id: String) -> AppResult<()> {
    let view = domain_report::get(&state.pool, &id).await?;
    app.opener()
        .open_path(report_path(&state, &view), None::<String>)
        .map_err(opener_error)
}

#[tauri::command]
pub async fn reveal_report(app: AppHandle, state: S<'_>, id: String) -> AppResult<()> {
    let view = domain_report::get(&state.pool, &id).await?;
    app.opener()
        .reveal_item_in_dir(report_path(&state, &view))
        .map_err(opener_error)
}

/// Sends, drafts or records a report. A mail-client draft is opened in the
/// configured mail app (Outlook by default on macOS).
#[tauri::command]
pub async fn send_report(
    app: AppHandle,
    state: S<'_>,
    id: String,
    request: SendRequest,
) -> AppResult<ReportView> {
    let outcome = report::send(&state.pool, &state.profile_dir, &id, request).await?;
    if let Some(draft) = outcome.draft {
        let app_name = settings::load(&state.profile_dir)?.mail_app;
        let with = (!app_name.is_empty()).then_some(app_name);
        app.opener()
            .open_path(draft.to_string_lossy(), with)
            .map_err(opener_error)?;
    }
    Ok(outcome.report)
}

#[tauri::command]
pub async fn action_items(
    state: S<'_>,
    meeting_id: String,
    scope: action_items::Scope,
) -> AppResult<Vec<action_items::Person>> {
    let s = settings::load(&state.profile_dir)?;
    action_items::preview(&state.pool, &s, &meeting_id, scope).await
}

/// Writes everyone's action items to a PDF and opens it.
#[tauri::command]
pub async fn open_action_items_pdf(
    app: AppHandle,
    state: S<'_>,
    meeting_id: String,
    scope: action_items::Scope,
) -> AppResult<()> {
    let path = action_items::write_pdf(&state.pool, &state.profile_dir, &meeting_id, scope).await?;
    app.opener()
        .open_path(path.to_string_lossy(), None::<String>)
        .map_err(opener_error)
}

#[tauri::command]
pub async fn action_items_history(
    state: S<'_>,
    meeting_id: String,
) -> AppResult<Vec<action_items::Sent>> {
    action_items::history(&state.pool, &meeting_id).await
}

/// Sends, drafts or records each person's action items; drafts open in the
/// mail app, one per person.
#[tauri::command]
pub async fn send_action_items(
    app: AppHandle,
    state: S<'_>,
    meeting_id: String,
    request: action_items::SendRequest,
) -> AppResult<action_items::Outcome> {
    let outcome = action_items::send(&state.pool, &state.profile_dir, &meeting_id, request).await?;
    let app_name = settings::load(&state.profile_dir)?.mail_app;
    for draft in &outcome.drafts {
        let with = (!app_name.is_empty()).then(|| app_name.clone());
        app.opener()
            .open_path(draft.to_string_lossy(), with)
            .map_err(opener_error)?;
    }
    Ok(outcome)
}

// Settings

#[tauri::command]
pub async fn get_settings(state: S<'_>) -> AppResult<Settings> {
    settings::load(&state.profile_dir)
}

#[tauri::command]
pub async fn save_settings(state: S<'_>, settings: Settings) -> AppResult<Settings> {
    settings::save(&state.profile_dir, &settings)
}

#[tauri::command]
pub async fn set_smtp_password(state: S<'_>, password: String) -> AppResult<()> {
    let s = settings::load(&state.profile_dir)?;
    settings::set_smtp_password(&s.smtp, &password)
}

#[tauri::command]
pub async fn has_smtp_password(state: S<'_>) -> AppResult<bool> {
    let s = settings::load(&state.profile_dir)?;
    Ok(settings::smtp_password(&s.smtp)?.is_some())
}

// Import, export, backup

fn read_text(path: &str) -> AppResult<String> {
    let bytes = std::fs::read(path)?;
    // Spreadsheet apps don't always write UTF-8; never fail on encoding.
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[tauri::command]
pub async fn write_csv_template(kind: CsvKind, path: String) -> AppResult<()> {
    std::fs::write(path, csv_import::template(kind))?;
    Ok(())
}

#[tauri::command]
pub async fn preview_csv(
    state: S<'_>,
    kind: CsvKind,
    target: CsvTarget,
    path: String,
) -> AppResult<CsvPreview> {
    csv_import::preview(&state.pool, kind, &target, &read_text(&path)?).await
}

#[tauri::command]
pub async fn import_csv(
    state: S<'_>,
    kind: CsvKind,
    target: CsvTarget,
    path: String,
    mappings: HashMap<String, EmailMapping>,
) -> AppResult<ImportSummary> {
    let s = settings::load(&state.profile_dir)?;
    csv_import::commit(
        &state.pool,
        &state.profile_dir,
        &s,
        kind,
        &target,
        &read_text(&path)?,
        mappings,
    )
    .await
}

#[tauri::command]
pub async fn export_bundle(state: S<'_>, scope: Scope, path: String) -> AppResult<ExportSummary> {
    let s = settings::load(&state.profile_dir)?;
    bundle::export(&state.pool, &state.profile_dir, &s, scope, Path::new(&path)).await
}

#[tauri::command]
pub async fn preview_bundle(
    state: S<'_>,
    path: String,
    options: ImportOptions,
) -> AppResult<ImportPlan> {
    bundle::preview(&state.pool, Path::new(&path), &options).await
}

#[tauri::command]
pub async fn import_bundle(
    state: S<'_>,
    path: String,
    options: ImportOptions,
) -> AppResult<ImportResult> {
    let s = settings::load(&state.profile_dir)?;
    bundle::apply(
        &state.pool,
        &state.profile_dir,
        &s,
        Path::new(&path),
        &options,
    )
    .await
}

#[tauri::command]
pub async fn list_backups(state: S<'_>) -> AppResult<Vec<BackupInfo>> {
    Ok(backup::list(
        &state.profile_dir,
        &settings::load(&state.profile_dir)?,
    ))
}

#[tauri::command]
pub async fn backup_now(state: S<'_>) -> AppResult<BackupOutcome> {
    let s = settings::load(&state.profile_dir)?;
    backup::run(&state.pool, &state.profile_dir, &s, "manual").await
}

/// Stages the backup and restarts; it is swapped in before the database opens.
#[tauri::command]
pub async fn restore_backup(app: AppHandle, state: S<'_>, path: String) -> AppResult<()> {
    let s = settings::load(&state.profile_dir)?;
    // A backup of what is about to be replaced, in case this was a mistake.
    backup::run(&state.pool, &state.profile_dir, &s, "before-restore").await?;
    backup::stage_restore(&state.profile_dir, Path::new(&path))?;
    app.restart();
}

// Recording, transcription, AI

#[tauri::command]
pub async fn start_recording(
    state: S<'_>,
    meeting_id: String,
    acknowledge: bool,
) -> AppResult<RecordingStatus> {
    let s = settings::load(&state.profile_dir)?;
    media::start_recording(
        &state.pool,
        &state.profile_dir,
        &state.media,
        &s,
        &meeting_id,
        acknowledge,
    )
    .await
}

#[tauri::command]
pub async fn stop_recording(state: S<'_>) -> AppResult<RecordingStatus> {
    state.media.stop(None)?;
    Ok(state.media.status())
}

#[tauri::command]
pub async fn recording_status(state: S<'_>) -> AppResult<RecordingStatus> {
    Ok(state.media.status())
}

#[tauri::command]
pub async fn reveal_recording(app: AppHandle, state: S<'_>, meeting_id: String) -> AppResult<()> {
    let m = meeting::get(&state.pool, &meeting_id).await?;
    let rel = m.audio_path.ok_or(AppError::NotFound("Recording"))?;
    app.opener()
        .reveal_item_in_dir(state.profile_dir.join(rel))
        .map_err(opener_error)
}

#[tauri::command]
pub async fn generate_sample_data(state: S<'_>) -> AppResult<sample::SampleSummary> {
    sample::generate(&state.pool).await
}

#[tauri::command]
pub async fn ollama_models(url: String) -> AppResult<Vec<ai::OllamaModel>> {
    ai::ollama_models(&url).await
}

#[tauri::command]
pub async fn macwhisper_status(state: S<'_>) -> AppResult<macwhisper::Status> {
    let s = settings::load(&state.profile_dir)?;
    let path = std::path::PathBuf::from(s.transcription.macwhisper_path);
    tauri::async_runtime::spawn_blocking(move || macwhisper::status(&path))
        .await
        .map_err(|e| AppError::Validation(e.to_string()))
}

#[tauri::command]
pub async fn fluidvoice_status(state: S<'_>) -> AppResult<fluidvoice::Status> {
    let s = settings::load(&state.profile_dir)?;
    Ok(fluidvoice::status(&fluidvoice::base_url(s.transcription.fluidvoice_port)).await)
}

/// FluidMeet recordings, the one overlapping this meeting first.
#[tauri::command]
pub async fn fluidvoice_recordings(
    state: S<'_>,
    meeting_id: String,
) -> AppResult<Vec<fluidvoice::Recording>> {
    let s = settings::load(&state.profile_dir)?;
    let m = meeting::get(&state.pool, &meeting_id).await?;
    let span = (m.started_at.as_deref(), m.ended_at.as_deref());
    fluidvoice::recordings(&fluidvoice::base_url(s.transcription.fluidvoice_port), span).await
}

/// Replaces the meeting's transcript with a FluidMeet recording's.
#[tauri::command]
pub async fn import_fluidvoice(
    state: S<'_>,
    meeting_id: String,
    recording: fluidvoice::Recording,
) -> AppResult<Meeting> {
    let s = settings::load(&state.profile_dir)?;
    let m = meeting::get(&state.pool, &meeting_id).await?;
    let text = fluidvoice::transcript(
        &fluidvoice::base_url(s.transcription.fluidvoice_port),
        &recording,
        &media::me_label(&s),
        m.started_at.as_deref(),
    )
    .await?;
    meeting::set_transcript(&state.pool, &meeting_id, Some(text)).await
}

#[tauri::command]
pub async fn transcribe_meeting(state: S<'_>, meeting_id: String) -> AppResult<()> {
    let s = settings::load(&state.profile_dir)?;
    media::start_transcription(
        state.pool.clone(),
        state.profile_dir.clone(),
        state.media.jobs.clone(),
        &meeting_id,
        media::engine_for(&s)?,
        media::me_label(&s),
        None,
    )
}

#[tauri::command]
pub async fn transcription_status(state: S<'_>, meeting_id: String) -> AppResult<Option<Job>> {
    Ok(media::job(
        &state.media,
        &media::transcription_key(&meeting_id),
    ))
}

#[tauri::command]
pub async fn cancel_transcription(state: S<'_>, meeting_id: String) -> AppResult<()> {
    state
        .media
        .jobs
        .cancel(&media::transcription_key(&meeting_id));
    Ok(())
}

#[tauri::command]
pub async fn set_transcript(state: S<'_>, id: String, text: Option<String>) -> AppResult<Meeting> {
    meeting::set_transcript(&state.pool, &id, text).await
}

/// Raw bytes, not JSON: a clip is a few hundred KB.
#[tauri::command]
pub async fn recording_clip(
    state: S<'_>,
    meeting_id: String,
    start: f64,
    seconds: f64,
) -> AppResult<tauri::ipc::Response> {
    media::recording_clip(&state.pool, &state.profile_dir, &meeting_id, start, seconds)
        .await
        .map(tauri::ipc::Response::new)
}

#[tauri::command]
pub fn transcript_voices(text: String) -> Vec<speakers::Voice> {
    speakers::voices(&text)
}

#[tauri::command]
pub async fn rename_speakers(
    state: S<'_>,
    id: String,
    renames: Vec<speakers::Rename>,
) -> AppResult<Meeting> {
    media::rename_speakers(&state.pool, &id, &renames).await
}

#[derive(serde::Serialize)]
pub struct WhisperModel {
    #[serde(flatten)]
    info: transcribe::ModelInfo,
    downloaded: bool,
    download: Option<Job>,
}

#[tauri::command]
pub async fn list_whisper_models(state: S<'_>) -> AppResult<Vec<WhisperModel>> {
    Ok(transcribe::MODELS
        .iter()
        .map(|m| WhisperModel {
            info: *m,
            downloaded: transcribe::is_downloaded(&state.profile_dir, m),
            download: media::job(&state.media, &media::download_key(m.id)),
        })
        .collect())
}

#[tauri::command]
pub async fn download_whisper_model(state: S<'_>, id: String) -> AppResult<()> {
    media::start_download(
        state.profile_dir.clone(),
        state.media.jobs.clone(),
        transcribe::model(&id)?,
    )
}

#[tauri::command]
pub async fn cancel_model_download(state: S<'_>, id: String) -> AppResult<()> {
    state.media.jobs.cancel(&media::download_key(&id));
    Ok(())
}

#[tauri::command]
pub async fn summary_prompt(state: S<'_>, meeting_id: String) -> AppResult<String> {
    media::summary_prompt(
        &state.pool,
        &settings::load(&state.profile_dir)?,
        &meeting_id,
    )
    .await
}

#[tauri::command]
pub async fn summarize_meeting(
    state: S<'_>,
    meeting_id: String,
    provider: Provider,
) -> AppResult<Meeting> {
    media::summarize(
        &state.pool,
        &settings::load(&state.profile_dir)?,
        &meeting_id,
        provider,
    )
    .await
}

#[tauri::command]
pub async fn set_ai_key(provider: Provider, key: String) -> AppResult<()> {
    ai::set_api_key(provider, &key)
}

/// Which providers have a key saved (Ollama needs none).
#[tauri::command]
pub async fn ai_key_status() -> AppResult<HashMap<Provider, bool>> {
    let mut out = HashMap::new();
    for p in [
        Provider::Anthropic,
        Provider::OpenAI,
        Provider::Gemini,
        Provider::AzureOpenAI,
        Provider::Ollama,
        Provider::OllamaRemote,
    ] {
        out.insert(p, ai::api_key(p)?.is_some());
    }
    Ok(out)
}

// ---- Sync (docs/design/sync.md) ----

#[tauri::command]
pub async fn sync_status(state: S<'_>) -> AppResult<sync::service::Status> {
    state.sync.status(&state.pool).await
}

/// Sets up this device as the first; returns the pairing phrase.
#[tauri::command]
pub async fn sync_set_up(state: S<'_>, server: String, code: String) -> AppResult<String> {
    state.sync.set_up(&state.pool, &server, &code).await
}

/// Joins with the pairing phrase. Data already here is merged, so it's
/// backed up first.
#[tauri::command]
pub async fn sync_join(
    state: S<'_>,
    server: String,
    code: String,
    phrase: String,
) -> AppResult<()> {
    if state.sync.status(&state.pool).await?.local_customers > 0 {
        let s = settings::load(&state.profile_dir)?;
        backup::run(&state.pool, &state.profile_dir, &s, "before-sync").await?;
    }
    state.sync.join(&state.pool, &server, &code, &phrase).await
}

#[tauri::command]
pub async fn sync_now(state: S<'_>) -> AppResult<Option<sync::engine::Report>> {
    state
        .sync
        .sync_now(&state.pool, Some(&state.profile_dir))
        .await
}

/// Asks for a round soon (the window came back into focus, say).
#[tauri::command]
pub async fn sync_nudge(state: S<'_>) -> AppResult<()> {
    state.sync.nudge();
    Ok(())
}

#[tauri::command]
pub async fn sync_phrase(state: S<'_>) -> AppResult<String> {
    state.sync.phrase()
}

#[tauri::command]
pub async fn sync_turn_off(state: S<'_>) -> AppResult<()> {
    state.sync.turn_off(&state.pool).await
}

#[tauri::command]
pub async fn sync_held(state: S<'_>) -> AppResult<Vec<sync::service::HeldRow>> {
    sync::service::held(&state.pool).await
}

#[tauri::command]
pub async fn sync_discard_held(state: S<'_>, table: String, row_id: String) -> AppResult<()> {
    sync::service::discard_held(&state.pool, &table, &row_id).await
}
