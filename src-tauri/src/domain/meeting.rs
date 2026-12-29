use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::domain::{cascade, series};
use crate::error::{AppError, AppResult};
use crate::util::{self, new_id, now};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[sqlx(rename_all = "PascalCase")]
pub enum MeetingStatus {
    Planned,
    InProgress,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct Meeting {
    pub id: String,
    pub series_id: String,
    pub title: String,
    pub scheduled_at: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub audio_path: Option<String>,
    pub transcript: Option<String>,
    pub ai_summary: Option<String>,
    pub summary_provider: Option<String>,
    pub status: MeetingStatus,
    /// Who ran this one, when it wasn't the series owner.
    pub owner_contact_id: Option<String>,
    /// Stopped by the app closing rather than by the user; cleared on resume
    /// or dismissal.
    pub auto_stopped: bool,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

/// Title and schedule. Lifecycle changes go through `start` and `stop`.
#[derive(Debug, Clone, Deserialize)]
pub struct MeetingInput {
    #[serde(default)]
    pub title: String,
    pub scheduled_at: String,
    /// None: the series owner runs it.
    #[serde(default)]
    pub owner_contact_id: Option<String>,
}

impl MeetingInput {
    /// A blank title falls back to the series name.
    fn validated(self, series_name: &str) -> AppResult<Self> {
        let title = match self.title.trim() {
            "" => series_name.to_string(),
            t => t.to_string(),
        };
        Ok(Self {
            title,
            scheduled_at: util::timestamp("Scheduled time", &self.scheduled_at)?,
            owner_contact_id: self.owner_contact_id.filter(|id| !id.is_empty()),
        })
    }
}

/// Newest first, matching the sidebar.
pub async fn list_for_series(pool: &SqlitePool, series_id: &str) -> AppResult<Vec<Meeting>> {
    Ok(sqlx::query_as(
        "SELECT * FROM meeting WHERE series_id = ? AND deleted_at IS NULL
         ORDER BY scheduled_at DESC",
    )
    .bind(series_id)
    .fetch_all(pool)
    .await?)
}

pub async fn get(pool: &SqlitePool, id: &str) -> AppResult<Meeting> {
    sqlx::query_as("SELECT * FROM meeting WHERE id = ? AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(AppError::NotFound("Meeting"))
}

pub async fn create(pool: &SqlitePool, series_id: &str, input: MeetingInput) -> AppResult<Meeting> {
    let series = series::get(pool, series_id).await?;
    if series.one_off {
        return Err(AppError::Validation(
            "A one-off meeting can't have more meetings. Make it a series first.".into(),
        ));
    }
    let input = input.validated(&series.name)?;
    series::ensure_owner(pool, &series.customer_id, input.owner_contact_id.as_deref()).await?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO meeting (id, series_id, title, scheduled_at, status, owner_contact_id,
                              created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'Planned', ?5, ?6, ?6)",
    )
    .bind(&id)
    .bind(series_id)
    .bind(&input.title)
    .bind(&input.scheduled_at)
    .bind(&input.owner_contact_id)
    .bind(now())
    .execute(pool)
    .await?;
    get(pool, &id).await
}

/// A meeting that isn't part of a series. It gets a hidden series of its own
/// (named after the meeting, cadence one-off), so everything else works as
/// for any meeting.
pub async fn create_one_off(
    pool: &SqlitePool,
    customer_id: &str,
    input: MeetingInput,
) -> AppResult<Meeting> {
    crate::domain::customer::get(pool, customer_id).await?;
    let title = util::required("Title", &input.title)?;
    let input = input.validated(&title)?;
    series::ensure_owner(pool, customer_id, input.owner_contact_id.as_deref()).await?;
    let (series_id, id, now) = (new_id(), new_id(), now());
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO meeting_series (id, customer_id, name, cadence, goals, intent,
                                     owner_contact_id, one_off, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'OneOff', '', '', ?4, 1, ?5, ?5)",
    )
    .bind(&series_id)
    .bind(customer_id)
    .bind(&input.title)
    .bind(&input.owner_contact_id)
    .bind(&now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO meeting (id, series_id, title, scheduled_at, status, owner_contact_id,
                              created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'Planned', ?5, ?6, ?6)",
    )
    .bind(&id)
    .bind(&series_id)
    .bind(&input.title)
    .bind(&input.scheduled_at)
    .bind(&input.owner_contact_id)
    .bind(&now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    get(pool, &id).await
}

pub async fn update(pool: &SqlitePool, id: &str, input: MeetingInput) -> AppResult<Meeting> {
    let existing = get(pool, id).await?;
    let series = series::get(pool, &existing.series_id).await?;
    let input = input.validated(&series.name)?;
    series::ensure_owner(pool, &series.customer_id, input.owner_contact_id.as_deref()).await?;
    sqlx::query(
        "UPDATE meeting SET title = ?1, scheduled_at = ?2, owner_contact_id = ?3, updated_at = ?4
         WHERE id = ?5 AND deleted_at IS NULL",
    )
    .bind(&input.title)
    .bind(&input.scheduled_at)
    .bind(&input.owner_contact_id)
    .bind(now())
    .bind(id)
    .execute(pool)
    .await?;
    // A one-off's series carries its name (minutes file name, action items).
    if series.one_off && series.name != input.title {
        sqlx::query("UPDATE meeting_series SET name = ?1, updated_at = ?2 WHERE id = ?3")
            .bind(&input.title)
            .bind(now())
            .bind(&series.id)
            .execute(pool)
            .await?;
    }
    get(pool, id).await
}

/// Soft deletes the meeting and everything recorded in it. Tasks created in
/// it belong to the series and are kept.
pub async fn delete(pool: &SqlitePool, id: &str) -> AppResult<()> {
    // A one-off goes with its hidden series, tasks included.
    let series = series::get(pool, &get(pool, id).await?.series_id).await?;
    if series.one_off {
        return series::delete(pool, &series.id).await;
    }
    let now = now();
    let mut tx = pool.begin().await?;
    let res = sqlx::query(
        "UPDATE meeting SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
    )
    .bind(&now)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Meeting"));
    }
    cascade::meeting_content(&mut tx, cascade::MEETING_BY_ID, id, &now).await?;
    tx.commit().await?;
    Ok(())
}

/// Starts (or resumes) the meeting. Only one meeting may run at a time.
/// `started_at` is kept on resume so the duration covers the whole meeting.
pub async fn start(pool: &SqlitePool, id: &str) -> AppResult<Meeting> {
    let meeting = get(pool, id).await?;
    if meeting.status == MeetingStatus::InProgress {
        return Ok(meeting);
    }
    let running: Option<String> = sqlx::query_scalar(
        "SELECT title FROM meeting WHERE status = 'InProgress' AND deleted_at IS NULL AND id <> ?
           AND id IN (SELECT meeting_id FROM meeting_here)",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    if let Some(title) = running {
        return Err(AppError::Conflict(format!(
            "Stop \"{title}\" before starting another meeting"
        )));
    }
    let now = now();
    sqlx::query(
        "UPDATE meeting SET status = 'InProgress', started_at = COALESCE(started_at, ?1),
                            ended_at = NULL, auto_stopped = 0, updated_at = ?1
         WHERE id = ?2",
    )
    .bind(&now)
    .bind(id)
    .execute(pool)
    .await?;
    get(pool, id).await
}

pub async fn stop(pool: &SqlitePool, id: &str) -> AppResult<Meeting> {
    stop_at(pool, id, None).await
}

/// Stops a meeting, optionally as of an earlier moment: when it was left
/// running idle (a lid closed mid-meeting), it ends when activity stopped,
/// not hours later. The time must fall between its start and now.
pub async fn stop_at(pool: &SqlitePool, id: &str, ended_at: Option<&str>) -> AppResult<Meeting> {
    let meeting = get(pool, id).await?;
    if meeting.status != MeetingStatus::InProgress {
        return Err(AppError::Validation("This meeting is not running".into()));
    }
    let now = now();
    let ended = match ended_at {
        None => now.clone(),
        Some(t) => {
            let t = util::timestamp("End time", t)?;
            let started = meeting.started_at.as_deref().unwrap_or(&t);
            if t.as_str() < started || t > now {
                return Err(AppError::Validation(
                    "The end time must fall between the meeting's start and now".into(),
                ));
            }
            t
        }
    };
    sqlx::query(
        "UPDATE meeting SET status = 'Completed', ended_at = ?1, updated_at = ?2 WHERE id = ?3",
    )
    .bind(&ended)
    .bind(&now)
    .bind(id)
    .execute(pool)
    .await?;
    get(pool, id).await
}

/// Sets the summary that leads the minutes. Editing an AI summary keeps its
/// provider (it is still AI-generated, now reviewed); clearing it removes both.
pub async fn set_summary(pool: &SqlitePool, id: &str, text: String) -> AppResult<Meeting> {
    get(pool, id).await?;
    let text = text.trim().to_string();
    sqlx::query(
        "UPDATE meeting SET ai_summary = ?1,
                            summary_provider = CASE WHEN ?1 IS NULL THEN NULL ELSE summary_provider END,
                            updated_at = ?2
         WHERE id = ?3",
    )
    .bind((!text.is_empty()).then_some(text))
    .bind(now())
    .bind(id)
    .execute(pool)
    .await?;
    get(pool, id).await
}

/// Stores the transcript (from Whisper, or edited by hand).
pub async fn set_transcript(
    pool: &SqlitePool,
    id: &str,
    text: Option<String>,
) -> AppResult<Meeting> {
    get(pool, id).await?;
    let text = text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    sqlx::query("UPDATE meeting SET transcript = ?1, updated_at = ?2 WHERE id = ?3")
        .bind(text)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    get(pool, id).await
}

/// Stores an AI-written summary and which provider and model wrote it.
pub async fn set_ai_summary(
    pool: &SqlitePool,
    id: &str,
    text: &str,
    provider: &str,
) -> AppResult<Meeting> {
    get(pool, id).await?;
    sqlx::query(
        "UPDATE meeting SET ai_summary = ?1, summary_provider = ?2, updated_at = ?3 WHERE id = ?4",
    )
    .bind(text.trim())
    .bind(provider)
    .bind(now())
    .bind(id)
    .execute(pool)
    .await?;
    get(pool, id).await
}

/// Points the meeting at its recording (relative to the profile).
pub async fn set_audio_path(pool: &SqlitePool, id: &str, path: &str) -> AppResult<()> {
    sqlx::query("UPDATE meeting SET audio_path = ?1, updated_at = ?2 WHERE id = ?3")
        .bind(path)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Meetings that another device is running (seen here through sync).
pub const ELSEWHERE: &str =
    "status = 'InProgress' AND id NOT IN (SELECT meeting_id FROM meeting_here)";

/// Called when the app exits: stops any meeting running here now and flags it.
pub async fn auto_stop_running(pool: &SqlitePool) -> AppResult<u64> {
    let res = sqlx::query(
        "UPDATE meeting SET status = 'Completed', ended_at = ?1, auto_stopped = 1, updated_at = ?1
         WHERE status = 'InProgress' AND deleted_at IS NULL
           AND id IN (SELECT meeting_id FROM meeting_here)",
    )
    .bind(now())
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

/// Called on launch: a meeting still running means the app did not exit
/// cleanly. Its end is taken as the last thing recorded in it.
pub async fn recover_interrupted(pool: &SqlitePool) -> AppResult<u64> {
    let res = sqlx::query(
        "UPDATE meeting SET status = 'Completed', auto_stopped = 1, updated_at = ?1,
           ended_at = COALESCE(max(
             started_at,
             COALESCE((SELECT MAX(updated_at) FROM note n WHERE n.meeting_id = meeting.id), started_at),
             COALESCE((SELECT MAX(updated_at) FROM decision d WHERE d.meeting_id = meeting.id), started_at),
             COALESCE((SELECT MAX(updated_at) FROM task_update u WHERE u.meeting_id = meeting.id), started_at),
             COALESCE((SELECT MAX(updated_at) FROM roll_call r WHERE r.meeting_id = meeting.id), started_at)
           ), ?1)
         WHERE status = 'InProgress' AND deleted_at IS NULL
           AND id IN (SELECT meeting_id FROM meeting_here)",
    )
    .bind(now())
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

pub async fn list_auto_stopped(pool: &SqlitePool) -> AppResult<Vec<Meeting>> {
    Ok(sqlx::query_as(
        "SELECT * FROM meeting WHERE auto_stopped = 1 AND deleted_at IS NULL ORDER BY ended_at DESC",
    )
    .fetch_all(pool)
    .await?)
}

/// Keeps an auto-stopped meeting stopped and clears the flag.
pub async fn dismiss_auto_stop(pool: &SqlitePool, id: &str) -> AppResult<Meeting> {
    sqlx::query("UPDATE meeting SET auto_stopped = 0, updated_at = ?1 WHERE id = ?2")
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    get(pool, id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::fixtures;

    fn one_off_input(title: &str) -> MeetingInput {
        MeetingInput {
            title: title.into(),
            scheduled_at: "2026-12-18T15:00:00Z".into(),
            owner_contact_id: None,
        }
    }

    #[tokio::test]
    async fn a_one_off_meeting_stands_alone_and_can_become_a_series() {
        use crate::domain::{nav, series::SeriesInput, task};
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;

        // A title is required: there's no series name to fall back on.
        assert!(
            create_one_off(&pool, &acme.id, one_off_input(" "))
                .await
                .is_err()
        );
        let m = create_one_off(&pool, &acme.id, one_off_input("Firewall workshop"))
            .await
            .unwrap();
        let s = series::get(&pool, &m.series_id).await.unwrap();
        assert!(s.one_off);
        assert_eq!(
            (s.name.as_str(), s.cadence),
            ("Firewall workshop", series::Cadence::OneOff)
        );
        let t = fixtures::task(&pool, &m.id, "Send the lab guide").await;
        assert_eq!(t.task.task_key, "ACME-0001");

        // It has one meeting only, and renaming it renames the hidden series.
        assert!(
            create(&pool, &s.id, one_off_input("Another"))
                .await
                .is_err()
        );
        update(&pool, &m.id, one_off_input("Firewall lab workshop"))
            .await
            .unwrap();
        assert_eq!(
            series::get(&pool, &s.id).await.unwrap().name,
            "Firewall lab workshop"
        );
        let tree = nav::tree(&pool).await.unwrap();
        assert!(tree[0].series[0].one_off);

        // Made a series: more meetings, and the open task carries forward.
        let input = SeriesInput {
            name: "Firewall project".into(),
            cadence: series::Cadence::Weekly,
            goals: String::new(),
            intent: String::new(),
            color: None,
            owner_contact_id: None,
            default_join_mode: None,
        };
        let made = series::make_series(&pool, &s.id, input.clone())
            .await
            .unwrap();
        assert!(!made.one_off);
        assert_eq!(made.name, "Firewall project");
        assert!(series::make_series(&pool, &s.id, input).await.is_err());
        let next = fixtures::meeting(&pool, &s.id, "2026-12-25T15:00:00Z").await;
        let open = task::open_in_series(&pool, &next.series_id, task::local_now())
            .await
            .unwrap();
        assert_eq!(open.len(), 1);
    }

    #[tokio::test]
    async fn deleting_a_one_off_removes_it_with_its_tasks() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let m = create_one_off(&pool, &acme.id, one_off_input("Kickoff"))
            .await
            .unwrap();
        fixtures::task(&pool, &m.id, "Book the room").await;
        delete(&pool, &m.id).await.unwrap();
        assert!(series::get(&pool, &m.series_id).await.is_err());
        let live: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM task WHERE deleted_at IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(live, 0);
    }

    #[tokio::test]
    async fn an_idle_meeting_can_end_when_activity_stopped() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        start(&pool, &m.id).await.unwrap();
        let started = get(&pool, &m.id).await.unwrap().started_at.unwrap();
        // Before it started, or in the future: refused, and it keeps running.
        assert!(
            stop_at(&pool, &m.id, Some("2000-01-01T00:00:00Z"))
                .await
                .is_err()
        );
        assert!(
            stop_at(&pool, &m.id, Some("2999-01-01T00:00:00Z"))
                .await
                .is_err()
        );
        assert_eq!(
            get(&pool, &m.id).await.unwrap().status,
            MeetingStatus::InProgress
        );
        let stopped = stop_at(&pool, &m.id, Some(&started)).await.unwrap();
        assert_eq!(stopped.status, MeetingStatus::Completed);
        assert_eq!(stopped.ended_at.as_deref(), Some(started.as_str()));
    }

    #[tokio::test]
    async fn create_defaults_and_normalizes() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "Quarterly Business Review").await;
        let m = create(
            &pool,
            &s.id,
            MeetingInput {
                owner_contact_id: None,
                title: "  ".into(),
                scheduled_at: "2026-10-15T10:00:00-04:00".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(m.title, "Quarterly Business Review");
        assert_eq!(m.scheduled_at, "2026-10-15T14:00:00.000Z");
        assert_eq!(m.status, MeetingStatus::Planned);
        assert!(m.started_at.is_none() && m.audio_path.is_none());
    }

    #[tokio::test]
    async fn list_newest_first_and_update_delete() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let july = fixtures::meeting(&pool, &s.id, "2026-07-14T14:00:00Z").await;
        let oct = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let ids: Vec<_> = list_for_series(&pool, &s.id)
            .await
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, [oct.id.clone(), july.id.clone()]);

        let moved = update(
            &pool,
            &july.id,
            MeetingInput {
                owner_contact_id: None,
                title: "Q3 review".into(),
                scheduled_at: "2026-12-01T15:00:00Z".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(moved.title, "Q3 review");
        assert_eq!(list_for_series(&pool, &s.id).await.unwrap()[0].id, july.id);

        assert!(matches!(
            update(
                &pool,
                &july.id,
                MeetingInput {
                    owner_contact_id: None,
                    title: String::new(),
                    scheduled_at: "soon".into()
                }
            )
            .await,
            Err(AppError::Validation(_))
        ));

        delete(&pool, &oct.id).await.unwrap();
        assert_eq!(list_for_series(&pool, &s.id).await.unwrap().len(), 1);
        assert!(matches!(
            delete(&pool, &oct.id).await,
            Err(AppError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn start_stop_and_resume() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;

        assert!(matches!(
            stop(&pool, &m.id).await,
            Err(AppError::Validation(_))
        ));
        let started = start(&pool, &m.id).await.unwrap();
        assert_eq!(started.status, MeetingStatus::InProgress);
        let first_start = started.started_at.clone().unwrap();
        // Starting again is a no-op.
        assert_eq!(
            start(&pool, &m.id).await.unwrap().started_at,
            started.started_at
        );

        let stopped = stop(&pool, &m.id).await.unwrap();
        assert_eq!(stopped.status, MeetingStatus::Completed);
        assert!(stopped.ended_at.is_some());

        let resumed = start(&pool, &m.id).await.unwrap();
        assert_eq!(resumed.status, MeetingStatus::InProgress);
        assert_eq!(resumed.started_at.unwrap(), first_start);
        assert!(resumed.ended_at.is_none());
    }

    #[tokio::test]
    async fn only_one_meeting_runs_at_a_time() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let a = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let b = fixtures::meeting(&pool, &s.id, "2026-10-16T14:00:00Z").await;
        start(&pool, &a.id).await.unwrap();
        assert!(matches!(
            start(&pool, &b.id).await,
            Err(AppError::Conflict(_))
        ));
        stop(&pool, &a.id).await.unwrap();
        start(&pool, &b.id).await.unwrap();
    }

    #[tokio::test]
    async fn auto_stop_and_recovery() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let a = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;

        start(&pool, &a.id).await.unwrap();
        assert_eq!(auto_stop_running(&pool).await.unwrap(), 1);
        let flagged = list_auto_stopped(&pool).await.unwrap();
        assert_eq!(flagged.len(), 1);
        assert_eq!(flagged[0].status, MeetingStatus::Completed);
        assert!(flagged[0].ended_at.is_some());

        // Resuming clears the flag.
        start(&pool, &a.id).await.unwrap();
        assert!(list_auto_stopped(&pool).await.unwrap().is_empty());

        // Simulated crash: still InProgress at launch. The end time is the
        // last activity (here: a note), not the launch time.
        crate::domain::note::create(&pool, &a.id, "Firewall cutover moved to Friday".into())
            .await
            .unwrap();
        let note_time: String = sqlx::query_scalar("SELECT updated_at FROM note")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(recover_interrupted(&pool).await.unwrap(), 1);
        let recovered = get(&pool, &a.id).await.unwrap();
        assert_eq!(recovered.ended_at.unwrap(), note_time);
        assert!(recovered.auto_stopped);

        let dismissed = dismiss_auto_stop(&pool, &a.id).await.unwrap();
        assert!(!dismissed.auto_stopped);
        assert_eq!(dismissed.status, MeetingStatus::Completed);
    }

    #[tokio::test]
    async fn summary_set_edit_and_clear() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let m1 = set_summary(&pool, &m.id, " Agreed on the Dec window. ".into())
            .await
            .unwrap();
        assert_eq!(m1.ai_summary.as_deref(), Some("Agreed on the Dec window."));
        assert!(m1.summary_provider.is_none());
        // An AI-written summary keeps its provider when edited.
        sqlx::query("UPDATE meeting SET summary_provider = 'Claude' WHERE id = ?")
            .bind(&m.id)
            .execute(&pool)
            .await
            .unwrap();
        let m2 = set_summary(&pool, &m.id, "Edited".into()).await.unwrap();
        assert_eq!(m2.summary_provider.as_deref(), Some("Claude"));
        let m3 = set_summary(&pool, &m.id, "  ".into()).await.unwrap();
        assert!(m3.ai_summary.is_none() && m3.summary_provider.is_none());
    }
}
