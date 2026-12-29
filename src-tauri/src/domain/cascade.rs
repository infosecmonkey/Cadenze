//! Soft-delete cascades shared by meeting, series and customer deletion.
//!
//! Each scope is a `SELECT id ...` subquery taking its one parameter as `?2`;
//! `?1` is always the deletion timestamp. Scopes are compile-time constants.

use sqlx::{AssertSqlSafe, SqliteConnection};

use crate::error::AppResult;

pub(crate) const MEETING_BY_ID: &str = "SELECT id FROM meeting WHERE id = ?2";
pub(crate) const MEETINGS_OF_SERIES: &str = "SELECT id FROM meeting WHERE series_id = ?2";
pub(crate) const MEETINGS_OF_CUSTOMER: &str = "SELECT m.id FROM meeting m
     JOIN meeting_series s ON s.id = m.series_id WHERE s.customer_id = ?2";

pub(crate) const TASK_BY_ID: &str = "SELECT id FROM task WHERE id = ?2";
pub(crate) const TASKS_OF_SERIES: &str = "SELECT id FROM task WHERE series_id = ?2";
pub(crate) const TASKS_OF_CUSTOMER: &str = "SELECT id FROM task WHERE customer_id = ?2";

async fn run(conn: &mut SqliteConnection, sql: String, param: &str, now: &str) -> AppResult<()> {
    sqlx::query(AssertSqlSafe(sql))
        .bind(now)
        .bind(param)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Everything recorded in the scoped meetings: roll call, notes, decisions
/// (with their links), task updates and minutes reports with their send
/// history (PDF files stay on disk). Tasks themselves belong to the series
/// and survive; their percent complete falls back to the latest remaining update.
pub(crate) async fn meeting_content(
    conn: &mut SqliteConnection,
    scope: &str,
    param: &str,
    now: &str,
) -> AppResult<()> {
    let set = "SET deleted_at = ?1, updated_at = ?1";
    for table in ["decision_contact", "decision_task"] {
        run(
            conn,
            format!(
                "UPDATE {table} {set} WHERE deleted_at IS NULL AND decision_id IN
                 (SELECT id FROM decision WHERE meeting_id IN ({scope}))"
            ),
            param,
            now,
        )
        .await?;
    }
    run(
        conn,
        format!(
            "UPDATE distribution {set} WHERE deleted_at IS NULL AND report_id IN
             (SELECT id FROM minutes_report WHERE meeting_id IN ({scope}))"
        ),
        param,
        now,
    )
    .await?;
    for table in [
        "roll_call",
        "note",
        "decision",
        "task_update",
        "minutes_report",
    ] {
        run(
            conn,
            format!("UPDATE {table} {set} WHERE deleted_at IS NULL AND meeting_id IN ({scope})"),
            param,
            now,
        )
        .await?;
    }
    // Updates deleted just now carry deleted_at = ?1.
    run(
        conn,
        format!(
            "UPDATE task SET updated_at = ?1, percent_complete = {LATEST_PERCENT}
             WHERE deleted_at IS NULL AND id IN
               (SELECT task_id FROM task_update WHERE deleted_at = ?1 AND meeting_id IN ({scope}))"
        ),
        param,
        now,
    )
    .await
}

/// The latest live update's percent for the task in the outer `UPDATE task`.
pub(crate) const LATEST_PERCENT: &str = "COALESCE((SELECT u.percent_complete FROM task_update u
     WHERE u.task_id = task.id AND u.deleted_at IS NULL AND u.percent_complete IS NOT NULL
     ORDER BY u.created_at DESC LIMIT 1), 0)";

/// The scoped tasks with their assignees, updates and decision tags.
pub(crate) async fn tasks(
    conn: &mut SqliteConnection,
    scope: &str,
    param: &str,
    now: &str,
) -> AppResult<()> {
    let set = "SET deleted_at = ?1, updated_at = ?1";
    for table in [
        "task_assignee",
        "task_team",
        "task_update",
        "task_step",
        "decision_task",
    ] {
        run(
            conn,
            format!("UPDATE {table} {set} WHERE deleted_at IS NULL AND task_id IN ({scope})"),
            param,
            now,
        )
        .await?;
    }
    run(
        conn,
        format!("UPDATE task {set} WHERE deleted_at IS NULL AND id IN ({scope})"),
        param,
        now,
    )
    .await
}
