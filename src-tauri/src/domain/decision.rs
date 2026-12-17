use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::domain::{links, meeting, series};
use crate::error::{AppError, AppResult};
use crate::util::{self, new_id, now};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct Decision {
    pub id: String,
    pub meeting_id: String,
    pub title: String,
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DecisionView {
    #[serde(flatten)]
    pub decision: Decision,
    pub decided_by: Vec<String>,
    pub task_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DecisionInput {
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub decided_by: Vec<String>,
    #[serde(default)]
    pub task_ids: Vec<String>,
}

pub async fn list_for_meeting(pool: &SqlitePool, meeting_id: &str) -> AppResult<Vec<DecisionView>> {
    let decisions: Vec<Decision> = sqlx::query_as(
        "SELECT * FROM decision WHERE meeting_id = ? AND deleted_at IS NULL ORDER BY created_at",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await?;
    let contacts: Vec<(String, String)> = sqlx::query_as(
        "SELECT l.decision_id, l.contact_id FROM decision_contact l
         JOIN decision d ON d.id = l.decision_id
         WHERE d.meeting_id = ? AND l.deleted_at IS NULL ORDER BY l.created_at",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await?;
    // Only live tasks; a deleted task drops out of its decisions.
    let tasks: Vec<(String, String)> = sqlx::query_as(
        "SELECT l.decision_id, l.task_id FROM decision_task l
         JOIN decision d ON d.id = l.decision_id JOIN task t ON t.id = l.task_id
         WHERE d.meeting_id = ? AND l.deleted_at IS NULL AND t.deleted_at IS NULL
         ORDER BY t.task_seq",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await?;
    let group = |pairs: Vec<(String, String)>| {
        let mut m: HashMap<String, Vec<String>> = HashMap::new();
        for (d, c) in pairs {
            m.entry(d).or_default().push(c);
        }
        m
    };
    let (mut by_contact, mut by_task) = (group(contacts), group(tasks));
    Ok(decisions
        .into_iter()
        .map(|d| DecisionView {
            decided_by: by_contact.remove(&d.id).unwrap_or_default(),
            task_ids: by_task.remove(&d.id).unwrap_or_default(),
            decision: d,
        })
        .collect())
}

pub async fn get(pool: &SqlitePool, id: &str) -> AppResult<DecisionView> {
    let meeting_id: String =
        sqlx::query_scalar("SELECT meeting_id FROM decision WHERE id = ? AND deleted_at IS NULL")
            .bind(id)
            .fetch_optional(pool)
            .await?
            .ok_or(AppError::NotFound("Decision"))?;
    list_for_meeting(pool, &meeting_id)
        .await?
        .into_iter()
        .find(|d| d.decision.id == id)
        .ok_or(AppError::NotFound("Decision"))
}

/// Contacts must belong to the customer and tasks to the meeting's series.
async fn validate(pool: &SqlitePool, meeting_id: &str, input: &DecisionInput) -> AppResult<()> {
    let m = meeting::get(pool, meeting_id).await?;
    let s = series::get(pool, &m.series_id).await?;
    let contact_ids: Vec<&str> = input.decided_by.iter().map(String::as_str).collect();
    series::ensure_contacts_belong(pool, &s.customer_id, &contact_ids).await?;
    let task_ids: Vec<&str> = input.task_ids.iter().map(String::as_str).collect();
    links::ensure_unique(&task_ids, "Task")?;
    let valid: HashSet<String> =
        sqlx::query_scalar("SELECT id FROM task WHERE series_id = ? AND deleted_at IS NULL")
            .bind(&s.id)
            .fetch_all(pool)
            .await?
            .into_iter()
            .collect();
    if task_ids.iter().any(|id| !valid.contains(*id)) {
        return Err(AppError::Validation(
            "Only tasks of this series can be tagged".into(),
        ));
    }
    Ok(())
}

async fn write_links(
    pool: &SqlitePool,
    id: &str,
    input: &DecisionInput,
    now: &str,
) -> AppResult<()> {
    let contacts: Vec<&str> = input.decided_by.iter().map(String::as_str).collect();
    let tasks: Vec<&str> = input.task_ids.iter().map(String::as_str).collect();
    let mut tx = pool.begin().await?;
    links::sync(&mut tx, &links::DECISION_CONTACT, id, &contacts, now).await?;
    links::sync(&mut tx, &links::DECISION_TASK, id, &tasks, now).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn create(
    pool: &SqlitePool,
    meeting_id: &str,
    input: DecisionInput,
) -> AppResult<DecisionView> {
    let title = util::required("Title", &input.title)?;
    validate(pool, meeting_id, &input).await?;
    let id = new_id();
    let now = now();
    sqlx::query(
        "INSERT INTO decision (id, meeting_id, title, body, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
    )
    .bind(&id)
    .bind(meeting_id)
    .bind(&title)
    .bind(input.body.trim())
    .bind(&now)
    .execute(pool)
    .await?;
    write_links(pool, &id, &input, &now).await?;
    get(pool, &id).await
}

pub async fn update(pool: &SqlitePool, id: &str, input: DecisionInput) -> AppResult<DecisionView> {
    let existing = get(pool, id).await?;
    let title = util::required("Title", &input.title)?;
    validate(pool, &existing.decision.meeting_id, &input).await?;
    let now = now();
    sqlx::query("UPDATE decision SET title = ?1, body = ?2, updated_at = ?3 WHERE id = ?4")
        .bind(&title)
        .bind(input.body.trim())
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await?;
    write_links(pool, id, &input, &now).await?;
    get(pool, id).await
}

pub async fn delete(pool: &SqlitePool, id: &str) -> AppResult<()> {
    get(pool, id).await?;
    let now = now();
    let mut tx = pool.begin().await?;
    for sql in [
        "UPDATE decision_contact SET deleted_at = ?1, updated_at = ?1
         WHERE decision_id = ?2 AND deleted_at IS NULL",
        "UPDATE decision_task SET deleted_at = ?1, updated_at = ?1
         WHERE decision_id = ?2 AND deleted_at IS NULL",
        "UPDATE decision SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
    ] {
        sqlx::query(sql)
            .bind(&now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Sets which of this meeting's decisions tag the task: the task ends up
/// linked to exactly `decision_ids` among them. Links to decisions of other
/// meetings are left alone.
pub async fn set_for_task(
    pool: &SqlitePool,
    task_id: &str,
    meeting_id: &str,
    decision_ids: Vec<String>,
) -> AppResult<Vec<DecisionView>> {
    let m = meeting::get(pool, meeting_id).await?;
    let task_series: Option<String> =
        sqlx::query_scalar("SELECT series_id FROM task WHERE id = ? AND deleted_at IS NULL")
            .bind(task_id)
            .fetch_optional(pool)
            .await?;
    match task_series {
        None => return Err(AppError::NotFound("Task")),
        Some(s) if s != m.series_id => {
            return Err(AppError::Validation(
                "Only tasks of this series can be tagged".into(),
            ));
        }
        Some(_) => {}
    }
    let ids: Vec<&str> = decision_ids.iter().map(String::as_str).collect();
    links::ensure_unique(&ids, "Decision")?;
    let in_meeting: Vec<String> =
        sqlx::query_scalar("SELECT id FROM decision WHERE meeting_id = ? AND deleted_at IS NULL")
            .bind(meeting_id)
            .fetch_all(pool)
            .await?;
    if ids.iter().any(|id| !in_meeting.iter().any(|d| d == id)) {
        return Err(AppError::Validation(
            "Only decisions from this meeting can be linked here".into(),
        ));
    }

    let now = now();
    let mut tx = pool.begin().await?;
    for decision_id in &in_meeting {
        // Prefer the live link row, then the most recently touched one.
        let row: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT id, deleted_at FROM decision_task WHERE decision_id = ? AND task_id = ?
             ORDER BY deleted_at IS NOT NULL, updated_at DESC LIMIT 1",
        )
        .bind(decision_id)
        .bind(task_id)
        .fetch_optional(&mut *tx)
        .await?;
        let wanted = ids.contains(&decision_id.as_str());
        match (row, wanted) {
            (Some((id, None)), false) => {
                sqlx::query(
                    "UPDATE decision_task SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                )
                .bind(&now)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            }
            (Some((id, Some(_))), true) => {
                sqlx::query(
                    "UPDATE decision_task SET deleted_at = NULL, updated_at = ?1 WHERE id = ?2",
                )
                .bind(&now)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            }
            (None, true) => {
                sqlx::query(
                    "INSERT INTO decision_task (id, decision_id, task_id, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?4)",
                )
                .bind(new_id())
                .bind(decision_id)
                .bind(task_id)
                .bind(&now)
                .execute(&mut *tx)
                .await?;
            }
            _ => {}
        }
    }
    tx.commit().await?;
    list_for_meeting(pool, meeting_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::fixtures;

    #[tokio::test]
    async fn create_with_links_then_edit_and_delete() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let dana = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let ravi = fixtures::contact(&pool, &acme.id, "Ravi Menon").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let t1 = fixtures::task(&pool, &m.id, "Upgrade firewall firmware").await;
        let t2 = fixtures::task(&pool, &m.id, "Book maintenance window").await;

        let d = create(
            &pool,
            &m.id,
            DecisionInput {
                title: "Upgrade during the Dec 12 window".into(),
                body: "Rollback plan approved.".into(),
                decided_by: vec![dana.id.clone()],
                task_ids: vec![t1.task.id.clone(), t2.task.id.clone()],
            },
        )
        .await
        .unwrap();
        assert_eq!(d.decided_by, vec![dana.id.clone()]);
        assert_eq!(d.task_ids, vec![t1.task.id.clone(), t2.task.id.clone()]);

        let d = update(
            &pool,
            &d.decision.id,
            DecisionInput {
                title: "Upgrade during the Dec 12 window".into(),
                body: String::new(),
                decided_by: vec![dana.id.clone(), ravi.id.clone()],
                task_ids: vec![t2.task.id.clone()],
            },
        )
        .await
        .unwrap();
        assert_eq!(d.decided_by.len(), 2);
        assert_eq!(d.task_ids, vec![t2.task.id.clone()]);

        // A deleted task disappears from the tags.
        crate::domain::task::delete(&pool, &t2.task.id)
            .await
            .unwrap();
        assert!(
            get(&pool, &d.decision.id)
                .await
                .unwrap()
                .task_ids
                .is_empty()
        );

        delete(&pool, &d.decision.id).await.unwrap();
        assert!(list_for_meeting(&pool, &m.id).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn rejects_foreign_tasks_and_blank_titles() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;
        let other = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let om = fixtures::meeting(&pool, &other.id, "2026-10-15T14:00:00Z").await;
        let foreign = fixtures::task(&pool, &om.id, "Other series task").await;

        let tagged = create(
            &pool,
            &m.id,
            DecisionInput {
                title: "X".into(),
                task_ids: vec![foreign.task.id],
                ..Default::default()
            },
        )
        .await;
        assert!(matches!(tagged, Err(AppError::Validation(_))));
        let blank = create(&pool, &m.id, DecisionInput::default()).await;
        assert!(matches!(blank, Err(AppError::Validation(_))));
    }

    #[tokio::test]
    async fn task_side_linking_to_several_decisions() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let t = fixtures::task(&pool, &m.id, "Upgrade firewall firmware").await;
        let other_task = fixtures::task(&pool, &m.id, "Book maintenance window").await;
        let mk = |title: &str, task_ids: Vec<String>| DecisionInput {
            title: title.into(),
            task_ids,
            ..Default::default()
        };
        let a = create(
            &pool,
            &m.id,
            mk("Use the Dec 12 window", vec![other_task.task.id.clone()]),
        )
        .await
        .unwrap();
        let b = create(&pool, &m.id, mk("Skip 7.2, go to 7.4", vec![]))
            .await
            .unwrap();
        let c = create(&pool, &m.id, mk("Unrelated", vec![])).await.unwrap();

        let ids = |v: &[DecisionView], id: &str| {
            v.iter()
                .find(|d| d.decision.id == id)
                .unwrap()
                .task_ids
                .clone()
        };
        let v = set_for_task(
            &pool,
            &t.task.id,
            &m.id,
            vec![a.decision.id.clone(), b.decision.id.clone()],
        )
        .await
        .unwrap();
        // Existing tags on a decision are kept; the task is added alongside.
        assert_eq!(
            ids(&v, &a.decision.id),
            vec![t.task.id.clone(), other_task.task.id.clone()]
        );
        assert_eq!(ids(&v, &b.decision.id), vec![t.task.id.clone()]);
        assert!(ids(&v, &c.decision.id).is_empty());

        // Unlinking, then relinking, reuses the old link row.
        let v = set_for_task(&pool, &t.task.id, &m.id, vec![b.decision.id.clone()])
            .await
            .unwrap();
        assert_eq!(ids(&v, &a.decision.id), vec![other_task.task.id.clone()]);
        set_for_task(
            &pool,
            &t.task.id,
            &m.id,
            vec![a.decision.id.clone(), b.decision.id.clone()],
        )
        .await
        .unwrap();
        let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM decision_task WHERE task_id = ?")
            .bind(&t.task.id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rows, 2);

        // Decisions from another meeting are rejected.
        let other = fixtures::meeting(&pool, &s.id, "2026-10-29T14:00:00Z").await;
        let foreign = create(&pool, &other.id, mk("Later decision", vec![]))
            .await
            .unwrap();
        assert!(matches!(
            set_for_task(&pool, &t.task.id, &m.id, vec![foreign.decision.id]).await,
            Err(AppError::Validation(_))
        ));
    }
}
