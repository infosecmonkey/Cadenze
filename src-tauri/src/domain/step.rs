//! Next steps on a task: short lines of what comes next. A step can be ticked
//! off, or made into a task of its own in the same series, which then tracks
//! it with owners, a due date and updates.

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::domain::meeting;
use crate::domain::task::{self, NewTask, TaskInput, TaskView};
use crate::error::{AppError, AppResult};
use crate::util::{self, new_id, now};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct TaskStep {
    pub id: String,
    pub task_id: String,
    pub body: String,
    pub done: bool,
    /// The task this step became.
    pub converted_task_id: Option<String>,
    /// That task's key, for showing a link.
    pub converted_key: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

impl TaskStep {
    /// Still to do: not ticked off and not made into a task.
    pub fn open(&self) -> bool {
        !self.done && self.converted_task_id.is_none()
    }
}

/// Steps with the key of the task each became, for a `WHERE` on `s`.
pub(crate) const SELECT: &str = "SELECT s.*, c.task_key AS converted_key
     FROM task_step s LEFT JOIN task c ON c.id = s.converted_task_id";

async fn get(pool: &SqlitePool, id: &str) -> AppResult<TaskStep> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE s.id = ? AND s.deleted_at IS NULL"
    )))
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound("Next step"))
}

pub async fn add(pool: &SqlitePool, task_id: &str, body: String) -> AppResult<TaskView> {
    task::get(pool, task_id).await?;
    let body = util::required("Next step", &body)?;
    let now = now();
    sqlx::query(
        "INSERT INTO task_step (id, task_id, body, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
    )
    .bind(new_id())
    .bind(task_id)
    .bind(&body)
    .bind(&now)
    .execute(pool)
    .await?;
    task::get(pool, task_id).await
}

pub async fn edit(pool: &SqlitePool, id: &str, body: String) -> AppResult<TaskView> {
    let step = get(pool, id).await?;
    let body = util::required("Next step", &body)?;
    sqlx::query("UPDATE task_step SET body = ?1, updated_at = ?2 WHERE id = ?3")
        .bind(&body)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    task::get(pool, &step.task_id).await
}

pub async fn set_done(pool: &SqlitePool, id: &str, done: bool) -> AppResult<TaskView> {
    let step = get(pool, id).await?;
    sqlx::query("UPDATE task_step SET done = ?1, updated_at = ?2 WHERE id = ?3")
        .bind(done)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    task::get(pool, &step.task_id).await
}

pub async fn delete(pool: &SqlitePool, id: &str) -> AppResult<TaskView> {
    let step = get(pool, id).await?;
    let now = now();
    sqlx::query("UPDATE task_step SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2")
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await?;
    task::get(pool, &step.task_id).await
}

#[derive(Debug, Clone, Serialize)]
pub struct Converted {
    /// The task the step was on, now showing the link.
    pub from: TaskView,
    /// The new task.
    pub created: TaskView,
}

/// Makes a step into a task of its own, created in `meeting_id` (a meeting of
/// the same series). The step stays, pointing at the new task.
pub async fn convert(pool: &SqlitePool, id: &str, meeting_id: &str) -> AppResult<Converted> {
    let step = get(pool, id).await?;
    if step.converted_task_id.is_some() {
        return Err(AppError::Validation("That step is already a task".into()));
    }
    let from = task::get(pool, &step.task_id).await?;
    if meeting::get(pool, meeting_id).await?.series_id != from.task.series_id {
        return Err(AppError::Validation(
            "Make it a task from a meeting of the same series".into(),
        ));
    }
    let created = task::create(
        pool,
        meeting_id,
        NewTask {
            task: TaskInput {
                title: step.body.clone(),
                description: format!("Next step from {}: {}", from.task.task_key, from.task.title),
                ..Default::default()
            },
            assignees: Default::default(),
        },
    )
    .await?;
    sqlx::query("UPDATE task_step SET converted_task_id = ?1, updated_at = ?2 WHERE id = ?3")
        .bind(&created.task.id)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(Converted {
        from: task::get(pool, &step.task_id).await?,
        created,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::fixtures;

    #[tokio::test]
    async fn steps_are_added_ticked_edited_and_removed() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "Engineering").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let t = fixtures::task(&pool, &m.id, "Replace core switches").await;

        let v = add(&pool, &t.task.id, "  Get a quote  ".into())
            .await
            .unwrap();
        let v = add(&pool, &v.task.id, "Book the window".into())
            .await
            .unwrap();
        let bodies: Vec<&str> = v.steps.iter().map(|s| s.body.as_str()).collect();
        assert_eq!(bodies, ["Get a quote", "Book the window"]);
        assert!(add(&pool, &t.task.id, " ".into()).await.is_err());

        let first = v.steps[0].id.clone();
        let v = set_done(&pool, &first, true).await.unwrap();
        assert!(v.steps[0].done && !v.steps[0].open());
        let v = edit(&pool, &first, "Get two quotes".into()).await.unwrap();
        assert_eq!(v.steps[0].body, "Get two quotes");
        let v = delete(&pool, &first).await.unwrap();
        assert_eq!(v.steps.len(), 1);
    }

    #[tokio::test]
    async fn a_step_becomes_a_task_in_the_same_series() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "Engineering").await;
        let other = fixtures::series(&pool, &acme.id, "QBR").await;
        let m1 = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let m2 = fixtures::meeting(&pool, &s.id, "2026-10-29T14:00:00Z").await;
        let elsewhere = fixtures::meeting(&pool, &other.id, "2026-10-29T14:00:00Z").await;
        let t = fixtures::task(&pool, &m1.id, "Replace core switches").await;
        let v = add(&pool, &t.task.id, "Order the optics".into())
            .await
            .unwrap();
        let step = v.steps[0].id.clone();

        assert!(convert(&pool, &step, &elsewhere.id).await.is_err());
        let c = convert(&pool, &step, &m2.id).await.unwrap();
        assert_eq!(c.created.task.title, "Order the optics");
        assert_eq!(c.created.task.task_key, "ACME-0002");
        assert_eq!(
            c.created.task.created_in_meeting_id.as_deref(),
            Some(m2.id.as_str())
        );
        assert!(c.created.task.description.contains("ACME-0001"));
        let s = &c.from.steps[0];
        assert_eq!(s.converted_key.as_deref(), Some("ACME-0002"));
        assert!(!s.open());
        assert!(convert(&pool, &step, &m2.id).await.is_err());
    }

    #[tokio::test]
    async fn steps_follow_a_merge_and_are_searchable() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "Engineering").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let a = fixtures::task(&pool, &m.id, "Replace switches").await;
        let b = fixtures::task(&pool, &m.id, "Swap switches").await;
        let v = add(&pool, &b.task.id, "Label the racks".into())
            .await
            .unwrap();
        let v = add(&pool, &v.task.id, "Old step".into()).await.unwrap();
        set_done(&pool, &v.steps[1].id, true).await.unwrap();

        let found = crate::search::search(
            &pool,
            "racks",
            &crate::search::Scope {
                kind: crate::search::ScopeKind::Meeting,
                id: Some(m.id.clone()),
            },
            &[],
            crate::search::LIMIT,
        )
        .await
        .unwrap();
        assert_eq!(found.hits.len(), 1);
        assert_eq!(found.hits[0].kind, "step");
        assert_eq!(found.hits[0].task_key.as_deref(), Some("ACME-0002"));

        let merged = crate::domain::merge::merge(
            &pool,
            &m.id,
            &a.task.id,
            crate::domain::merge::MergeInput {
                tasks: vec![b.task.id.clone()],
                notes: vec![],
            },
        )
        .await
        .unwrap();
        // The open step moves; the done one stays with the merged-away task.
        let bodies: Vec<&str> = merged.steps.iter().map(|s| s.body.as_str()).collect();
        assert_eq!(bodies, ["Label the racks"]);
    }
}
