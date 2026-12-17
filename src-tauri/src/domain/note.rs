use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::domain::meeting;
use crate::error::{AppError, AppResult};
use crate::util::{self, new_id, now};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct Note {
    pub id: String,
    pub meeting_id: String,
    pub body: String,
    /// Merged into this task: hidden from the feed, shown in its History.
    #[serde(default)]
    pub merged_into_task_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

pub async fn list_for_meeting(pool: &SqlitePool, meeting_id: &str) -> AppResult<Vec<Note>> {
    Ok(sqlx::query_as(
        "SELECT * FROM note WHERE meeting_id = ? AND deleted_at IS NULL AND merged_into_task_id IS NULL
         ORDER BY created_at",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await?)
}

pub async fn get(pool: &SqlitePool, id: &str) -> AppResult<Note> {
    sqlx::query_as("SELECT * FROM note WHERE id = ? AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(AppError::NotFound("Note"))
}

pub async fn create(pool: &SqlitePool, meeting_id: &str, body: String) -> AppResult<Note> {
    meeting::get(pool, meeting_id).await?;
    let body = util::required("Note", &body)?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO note (id, meeting_id, body, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
    )
    .bind(&id)
    .bind(meeting_id)
    .bind(&body)
    .bind(now())
    .execute(pool)
    .await?;
    get(pool, &id).await
}

pub async fn update(pool: &SqlitePool, id: &str, body: String) -> AppResult<Note> {
    get(pool, id).await?;
    let body = util::required("Note", &body)?;
    sqlx::query("UPDATE note SET body = ?1, updated_at = ?2 WHERE id = ?3")
        .bind(&body)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    get(pool, id).await
}

pub async fn delete(pool: &SqlitePool, id: &str) -> AppResult<()> {
    let res = sqlx::query(
        "UPDATE note SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
    )
    .bind(now())
    .bind(id)
    .execute(pool)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Note"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::fixtures;

    #[tokio::test]
    async fn crud() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;

        let n = create(&pool, &m.id, "  Change freeze starts Dec 15 ".into())
            .await
            .unwrap();
        assert_eq!(n.body, "Change freeze starts Dec 15");
        assert!(matches!(
            create(&pool, &m.id, " ".into()).await,
            Err(AppError::Validation(_))
        ));

        let n = update(&pool, &n.id, "Change freeze starts **Dec 12**".into())
            .await
            .unwrap();
        assert_eq!(
            list_for_meeting(&pool, &m.id).await.unwrap(),
            vec![n.clone()]
        );

        delete(&pool, &n.id).await.unwrap();
        assert!(list_for_meeting(&pool, &m.id).await.unwrap().is_empty());
        assert!(matches!(
            delete(&pool, &n.id).await,
            Err(AppError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn deleting_meeting_removes_its_notes() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let n = create(&pool, &m.id, "Kickoff".into()).await.unwrap();
        meeting::delete(&pool, &m.id).await.unwrap();
        assert!(get(&pool, &n.id).await.is_err());
    }
}
