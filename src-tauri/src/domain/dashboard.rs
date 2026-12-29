//! Series dashboard: task status counts, open vs closed trend, meeting list.

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::domain::meeting::MeetingStatus;
use crate::domain::task::{self, TaskStatus};
use crate::error::AppResult;
use crate::util::now;

/// Counts by effective status (overdue tasks count as Delayed).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusCounts {
    pub open: i64,
    pub in_progress: i64,
    pub pending: i64,
    pub delayed: i64,
    pub closed: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrendPoint {
    pub meeting_id: String,
    /// The meeting's date as shown everywhere else (labels the point).
    pub scheduled_at: String,
    /// The moment the counts are taken: when it ended, started, or was planned.
    pub at: String,
    pub open: i64,
    pub closed: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, FromRow)]
pub struct MeetingRow {
    pub id: String,
    pub title: String,
    pub scheduled_at: String,
    pub status: MeetingStatus,
    pub present: i64,
    pub roll_call: i64,
    /// Latest report version, if any.
    pub report_version: Option<i64>,
    /// Recipients the latest version reached (sent or drafted).
    pub report_recipients: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dashboard {
    pub counts: StatusCounts,
    pub trend: Vec<TrendPoint>,
    pub meetings: Vec<MeetingRow>,
}

/// How many past meetings the trend covers.
pub const TREND_MEETINGS: i64 = 12;

pub async fn status_counts(
    pool: &SqlitePool,
    series_id: &str,
    now: NaiveDateTime,
) -> AppResult<StatusCounts> {
    let rows: Vec<(TaskStatus, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT status, due_date, due_time FROM task WHERE series_id = ? AND deleted_at IS NULL",
    )
    .bind(series_id)
    .fetch_all(pool)
    .await?;
    let mut c = StatusCounts::default();
    for (status, due, time) in rows {
        match task::effective_status(status, due.as_deref(), time.as_deref(), now) {
            TaskStatus::Open => c.open += 1,
            TaskStatus::InProgress => c.in_progress += 1,
            TaskStatus::Pending => c.pending += 1,
            TaskStatus::Delayed => c.delayed += 1,
            TaskStatus::Closed => c.closed += 1,
        }
    }
    Ok(c)
}

/// For each of the last meetings that have happened, how many tasks were
/// open and how many closed at the moment it ended (or started, or was
/// scheduled). Oldest first.
pub async fn trend(pool: &SqlitePool, series_id: &str) -> AppResult<Vec<TrendPoint>> {
    let meetings: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT id, scheduled_at, at FROM (
           SELECT id, scheduled_at, COALESCE(ended_at, started_at, scheduled_at) AS at FROM meeting
           WHERE series_id = ?1 AND deleted_at IS NULL
             AND COALESCE(ended_at, started_at, scheduled_at) <= ?2
           ORDER BY at DESC LIMIT ?3)
         ORDER BY at",
    )
    .bind(series_id)
    .bind(now())
    .bind(TREND_MEETINGS)
    .fetch_all(pool)
    .await?;
    let tasks: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT created_at, closed_at FROM task WHERE series_id = ? AND deleted_at IS NULL",
    )
    .bind(series_id)
    .fetch_all(pool)
    .await?;
    Ok(meetings
        .into_iter()
        .map(|(meeting_id, scheduled_at, at)| {
            let existing = tasks.iter().filter(|(created, _)| *created <= at);
            let closed = existing
                .clone()
                .filter(|(_, closed)| closed.as_deref().is_some_and(|c| c <= at.as_str()))
                .count() as i64;
            TrendPoint {
                open: existing.count() as i64 - closed,
                closed,
                meeting_id,
                scheduled_at,
                at,
            }
        })
        .collect())
}

pub async fn meetings(pool: &SqlitePool, series_id: &str) -> AppResult<Vec<MeetingRow>> {
    Ok(sqlx::query_as(
        "SELECT m.id, m.title, m.scheduled_at, m.status,
           (SELECT COUNT(*) FROM roll_call r WHERE r.meeting_id = m.id AND r.deleted_at IS NULL
              AND r.present = 1) AS present,
           -- Everyone on the roll call list: series stakeholders plus walk-ins.
           (SELECT COUNT(*) FROM series_contact sc
              WHERE sc.series_id = m.series_id AND sc.deleted_at IS NULL)
           + (SELECT COUNT(*) FROM roll_call r WHERE r.meeting_id = m.id AND r.deleted_at IS NULL
                AND r.contact_id NOT IN (SELECT sc.contact_id FROM series_contact sc
                  WHERE sc.series_id = m.series_id AND sc.deleted_at IS NULL)) AS roll_call,
           (SELECT MAX(version) FROM minutes_report mr WHERE mr.meeting_id = m.id
              AND mr.deleted_at IS NULL) AS report_version,
           (SELECT COUNT(DISTINCT d.contact_id) FROM distribution d
              JOIN minutes_report mr ON mr.id = d.report_id
              WHERE mr.meeting_id = m.id AND mr.deleted_at IS NULL AND d.deleted_at IS NULL
                AND d.status IN ('Sent', 'Drafted')
                AND mr.version = (SELECT MAX(version) FROM minutes_report x
                                  WHERE x.meeting_id = m.id AND x.deleted_at IS NULL))
              AS report_recipients
         FROM meeting m WHERE m.series_id = ? AND m.deleted_at IS NULL
         ORDER BY m.scheduled_at DESC",
    )
    .bind(series_id)
    .fetch_all(pool)
    .await?)
}

pub async fn load(pool: &SqlitePool, series_id: &str) -> AppResult<Dashboard> {
    crate::domain::series::get(pool, series_id).await?;
    Ok(Dashboard {
        counts: status_counts(pool, series_id, task::local_now()).await?,
        trend: trend(pool, series_id).await?,
        meetings: meetings(pool, series_id).await?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::fixtures;
    use crate::domain::task::TaskInput;

    async fn set_status(
        pool: &SqlitePool,
        id: &str,
        title: &str,
        status: TaskStatus,
        due: Option<&str>,
    ) {
        task::update(
            pool,
            id,
            TaskInput {
                title: title.into(),
                status,
                due_date: due.map(Into::into),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn counts_use_effective_status() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let a = fixtures::task(&pool, &m.id, "A").await;
        let b = fixtures::task(&pool, &m.id, "B").await;
        let c = fixtures::task(&pool, &m.id, "C").await;
        let d = fixtures::task(&pool, &m.id, "D").await;
        let gone = fixtures::task(&pool, &m.id, "Gone").await;
        set_status(&pool, &b.task.id, "B", TaskStatus::InProgress, None).await;
        set_status(&pool, &c.task.id, "C", TaskStatus::Open, Some("2020-01-01")).await;
        set_status(
            &pool,
            &d.task.id,
            "D",
            TaskStatus::Closed,
            Some("2020-01-01"),
        )
        .await;
        task::delete(&pool, &gone.task.id).await.unwrap();
        let _ = a;

        let counts = status_counts(&pool, &s.id, task::local_now())
            .await
            .unwrap();
        assert_eq!(
            counts,
            StatusCounts {
                open: 1,
                in_progress: 1,
                pending: 0,
                delayed: 1,
                closed: 1
            }
        );
    }

    #[tokio::test]
    async fn trend_counts_as_of_each_meeting() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let first = fixtures::meeting(&pool, &s.id, "2020-01-01T14:00:00Z").await;
        let t1 = fixtures::task(&pool, &first.id, "First").await;
        let t2 = fixtures::task(&pool, &first.id, "Second").await;
        // Pin creation and closing times so the trend is deterministic.
        sqlx::query("UPDATE task SET created_at = '2020-01-01T14:10:00.000Z'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE meeting SET ended_at = '2020-01-01T15:00:00.000Z', status = 'Completed'
             WHERE id = ?",
        )
        .bind(&first.id)
        .execute(&pool)
        .await
        .unwrap();
        set_status(&pool, &t1.task.id, "First", TaskStatus::Closed, None).await;
        sqlx::query("UPDATE task SET closed_at = '2020-02-01T14:30:00.000Z' WHERE id = ?")
            .bind(&t1.task.id)
            .execute(&pool)
            .await
            .unwrap();
        let second = fixtures::meeting(&pool, &s.id, "2020-02-01T14:00:00Z").await;
        sqlx::query("UPDATE meeting SET ended_at = '2020-02-01T15:00:00.000Z' WHERE id = ?")
            .bind(&second.id)
            .execute(&pool)
            .await
            .unwrap();
        // A future meeting is not part of the trend.
        fixtures::meeting(&pool, &s.id, "2099-01-01T14:00:00Z").await;
        let _ = t2;

        let points = trend(&pool, &s.id).await.unwrap();
        let summary: Vec<_> = points.iter().map(|p| (p.open, p.closed)).collect();
        assert_eq!(summary, [(2, 0), (1, 1)]);
    }

    #[tokio::test]
    async fn closing_sets_and_reopening_clears_closed_at() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let t = fixtures::task(&pool, &m.id, "T").await;
        let closed_at = |pool: SqlitePool, id: String| async move {
            sqlx::query_scalar::<_, Option<String>>("SELECT closed_at FROM task WHERE id = ?")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap()
        };
        assert!(closed_at(pool.clone(), t.task.id.clone()).await.is_none());
        set_status(&pool, &t.task.id, "T", TaskStatus::Closed, None).await;
        let first = closed_at(pool.clone(), t.task.id.clone()).await.unwrap();
        // Saving again while closed keeps the original closing time.
        set_status(&pool, &t.task.id, "T renamed", TaskStatus::Closed, None).await;
        assert_eq!(
            closed_at(pool.clone(), t.task.id.clone()).await.unwrap(),
            first
        );
        set_status(&pool, &t.task.id, "T", TaskStatus::Open, None).await;
        assert!(closed_at(pool.clone(), t.task.id.clone()).await.is_none());
    }

    #[tokio::test]
    async fn meeting_rows_show_attendance_and_reports() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let dana = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let ravi = fixtures::contact(&pool, &acme.id, "Ravi Menon").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        crate::domain::roll_call::add_attendee(&pool, &m.id, &dana.id)
            .await
            .unwrap();
        crate::domain::roll_call::set_present(&pool, &m.id, &ravi.id, false)
            .await
            .unwrap();
        crate::domain::report::insert(&pool, &m.id, 1, "a.pdf")
            .await
            .unwrap();
        crate::domain::report::insert(&pool, &m.id, 2, "b.pdf")
            .await
            .unwrap();

        let rows = meetings(&pool, &s.id).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].present, rows[0].roll_call), (1, 2));
        assert_eq!(rows[0].report_version, Some(2));
        assert_eq!(rows[0].report_recipients, 0);
    }
}
