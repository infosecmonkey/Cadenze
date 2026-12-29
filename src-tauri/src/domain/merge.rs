//! Merging duplicate tasks and notes into one task. The task merged into
//! keeps its key; merged tasks are closed with "Merged into KEY" and merged
//! notes leave the feed. Nothing is lost: the survivor's History lists every
//! merged item with its description and updates, and any entry can be sent
//! to the survivor as one of its own updates.

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::domain::task::{self, TaskView};
use crate::domain::{meeting, note};
use crate::error::{AppError, AppResult};
use crate::util::{new_id, now};

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MergeInput {
    #[serde(default)]
    pub tasks: Vec<String>,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum MergedKind {
    Task,
    Note,
}

/// One line of a merged item's history.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HistoryEntry {
    /// The update's or note's id, or `desc:<task id>` for a description.
    pub id: String,
    pub at: String,
    /// "Description", "Update" or "Note".
    pub label: String,
    pub body: String,
    pub percent_complete: Option<i64>,
    /// Already sent to the main card.
    pub sent: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MergedItem {
    pub kind: MergedKind,
    pub id: String,
    /// The task key; None for a note.
    pub key: Option<String>,
    /// The task title, or the note's first line.
    pub title: String,
    pub entries: Vec<HistoryEntry>,
}

const MERGED_NOTE: &str = "Merged into ";

/// Merges tasks and notes into `into_id`, in meeting `meeting_id` (where the
/// "Merged" updates are recorded). Everything must be in the same series.
pub async fn merge(
    pool: &SqlitePool,
    meeting_id: &str,
    into_id: &str,
    input: MergeInput,
) -> AppResult<TaskView> {
    let into = task::get_task(pool, into_id).await?;
    let m = meeting::get(pool, meeting_id).await?;
    if m.series_id != into.series_id {
        return Err(AppError::Validation(
            "Merge in a meeting of the task's series".into(),
        ));
    }
    if into.merged_into_id.is_some() {
        return Err(AppError::Validation(
            "That task was merged into another one; merge into that one instead".into(),
        ));
    }
    if input.tasks.is_empty() && input.notes.is_empty() {
        return Err(AppError::Validation("Pick something to merge".into()));
    }
    let mut keys = Vec::new();
    for id in &input.tasks {
        let t = task::get_task(pool, id).await?;
        if t.id == into.id {
            return Err(AppError::Validation(
                "A task can't be merged into itself".into(),
            ));
        }
        if t.series_id != into.series_id {
            return Err(AppError::Validation(
                "Only tasks of the same series can be merged".into(),
            ));
        }
        if t.merged_into_id.is_some() {
            return Err(AppError::Validation(format!(
                "{} is already merged",
                t.task_key
            )));
        }
        keys.push(t.task_key);
    }
    for id in &input.notes {
        let n = note::get(pool, id).await?;
        if n.merged_into_task_id.is_some() {
            return Err(AppError::Validation("That note is already merged".into()));
        }
        if meeting::get(pool, &n.meeting_id).await?.series_id != into.series_id {
            return Err(AppError::Validation(
                "Only notes of the same series can be merged".into(),
            ));
        }
    }

    let now = now();
    let mut tx = pool.begin().await?;
    for id in &input.tasks {
        sqlx::query(
            "UPDATE task SET status = 'Closed', closed_at = COALESCE(closed_at, ?1),
                             merged_into_id = ?2, updated_at = ?1 WHERE id = ?3",
        )
        .bind(&now)
        .bind(into_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        insert_update(
            &mut tx,
            id,
            meeting_id,
            &format!("{MERGED_NOTE}{}", into.task_key),
            None,
            &now,
        )
        .await?;
        // Items merged into it earlier follow it.
        for sql in [
            "UPDATE task SET merged_into_id = ?1, updated_at = ?2 WHERE merged_into_id = ?3",
            "UPDATE note SET merged_into_task_id = ?1, updated_at = ?2 WHERE merged_into_task_id = ?3",
            // Its next steps still to do carry on on the merged task.
            "UPDATE task_step SET task_id = ?1, updated_at = ?2
             WHERE task_id = ?3 AND deleted_at IS NULL AND done = 0 AND converted_task_id IS NULL",
        ] {
            sqlx::query(sql)
                .bind(into_id)
                .bind(&now)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        // Decisions tagged to it now tag the task it went into.
        sqlx::query(
            "UPDATE decision_task SET deleted_at = ?1, updated_at = ?1
             WHERE task_id = ?2 AND deleted_at IS NULL AND decision_id IN
               (SELECT decision_id FROM decision_task WHERE task_id = ?3 AND deleted_at IS NULL)",
        )
        .bind(&now)
        .bind(id)
        .bind(into_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE decision_task SET task_id = ?1, updated_at = ?2 WHERE task_id = ?3 AND deleted_at IS NULL")
            .bind(into_id)
            .bind(&now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    for id in &input.notes {
        sqlx::query("UPDATE note SET merged_into_task_id = ?1, updated_at = ?2 WHERE id = ?3")
            .bind(into_id)
            .bind(&now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let mut what = keys.join(", ");
    match input.notes.len() {
        0 => {}
        n => {
            let notes = if n == 1 {
                "a note".to_string()
            } else {
                format!("{n} notes")
            };
            what = if what.is_empty() {
                notes
            } else {
                format!("{what} and {notes}")
            };
        }
    }
    insert_update(
        &mut tx,
        into_id,
        meeting_id,
        &format!("Merged in {what} (see History)"),
        None,
        &now,
    )
    .await?;
    sqlx::query("UPDATE task SET updated_at = ?1 WHERE id = ?2")
        .bind(&now)
        .bind(into_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    task::get(pool, into_id).await
}

async fn insert_update(
    conn: &mut sqlx::SqliteConnection,
    task_id: &str,
    meeting_id: &str,
    body: &str,
    copied_from: Option<&str>,
    at: &str,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO task_update (id, task_id, meeting_id, body, percent_complete, copied_from,
                                  created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?6)",
    )
    .bind(new_id())
    .bind(task_id)
    .bind(meeting_id)
    .bind(body)
    .bind(copied_from)
    .bind(at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The tasks and notes merged into a task, oldest first.
pub async fn history(pool: &SqlitePool, task_id: &str) -> AppResult<Vec<MergedItem>> {
    let into = task::get(pool, task_id).await?;
    let sent: Vec<&str> = into
        .updates
        .iter()
        .filter_map(|u| u.copied_from.as_deref())
        .collect();
    let entry = |id: String, at: &str, label: &str, body: &str, pct: Option<i64>| HistoryEntry {
        sent: sent.contains(&id.as_str()),
        id,
        at: at.to_string(),
        label: label.into(),
        body: body.to_string(),
        percent_complete: pct,
    };
    let mut items = Vec::new();
    let task_ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM task WHERE merged_into_id = ? AND deleted_at IS NULL ORDER BY task_seq",
    )
    .bind(task_id)
    .fetch_all(pool)
    .await?;
    for id in task_ids {
        let t = task::get(pool, &id).await?;
        let mut entries = Vec::new();
        if !t.task.description.trim().is_empty() {
            entries.push(entry(
                format!("desc:{id}"),
                &t.task.created_at,
                "Description",
                &t.task.description,
                None,
            ));
        }
        for u in t
            .updates
            .iter()
            .filter(|u| !u.body.starts_with(MERGED_NOTE) || u.percent_complete.is_some())
        {
            entries.push(entry(
                u.id.clone(),
                &u.created_at,
                "Update",
                &u.body,
                u.percent_complete,
            ));
        }
        items.push(MergedItem {
            kind: MergedKind::Task,
            id,
            key: Some(t.task.task_key.clone()),
            title: t.task.title.clone(),
            entries,
        });
    }
    let notes: Vec<note::Note> = sqlx::query_as(
        "SELECT * FROM note WHERE merged_into_task_id = ? AND deleted_at IS NULL ORDER BY created_at",
    )
    .bind(task_id)
    .fetch_all(pool)
    .await?;
    for n in notes {
        let title = n
            .body
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(80)
            .collect();
        items.push(MergedItem {
            kind: MergedKind::Note,
            entries: vec![entry(n.id.clone(), &n.created_at, "Note", &n.body, None)],
            id: n.id,
            key: None,
            title,
        });
    }
    Ok(items)
}

/// Copies one history entry onto the main card as an update, dated when the
/// entry was written and marked with where it came from. Each entry once.
pub async fn send_to_main(pool: &SqlitePool, task_id: &str, entry_id: &str) -> AppResult<TaskView> {
    let items = history(pool, task_id).await?;
    let (item, entry) = items
        .iter()
        .find_map(|i| i.entries.iter().find(|e| e.id == entry_id).map(|e| (i, e)))
        .ok_or(AppError::NotFound("History entry"))?;
    if entry.sent {
        return Err(AppError::Conflict(
            "That entry is already on the main card".into(),
        ));
    }
    // Recorded under the meeting the entry came from.
    let meeting_id: Option<String> = match item.kind {
        MergedKind::Note => sqlx::query_scalar("SELECT meeting_id FROM note WHERE id = ?")
            .bind(entry_id)
            .fetch_optional(pool)
            .await?,
        MergedKind::Task if entry_id.starts_with("desc:") => {
            sqlx::query_scalar::<_, Option<String>>(
                "SELECT COALESCE(created_in_meeting_id,
                   (SELECT meeting_id FROM task_update WHERE task_id = task.id ORDER BY created_at LIMIT 1))
                 FROM task WHERE id = ?",
            )
            .bind(&item.id)
            .fetch_one(pool)
            .await?
        }
        MergedKind::Task => sqlx::query_scalar("SELECT meeting_id FROM task_update WHERE id = ?")
            .bind(entry_id)
            .fetch_optional(pool)
            .await?,
    };
    let meeting_id = meeting_id.ok_or(AppError::Validation(
        "Couldn't tell which meeting that came from".into(),
    ))?;
    let from = item.key.clone().unwrap_or_else(|| "a note".into());
    let body = format!("From {from}: {}", entry.body.trim());
    let mut conn = pool.acquire().await?;
    insert_update(
        &mut conn,
        task_id,
        &meeting_id,
        &body,
        Some(entry_id),
        &entry.at,
    )
    .await?;
    sqlx::query("UPDATE task SET updated_at = ?1 WHERE id = ?2")
        .bind(now())
        .bind(task_id)
        .execute(&mut *conn)
        .await?;
    drop(conn);
    task::get(pool, task_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::fixtures;
    use crate::domain::task::{NewTask, TaskInput, TaskStatus};

    async fn new_task(
        pool: &SqlitePool,
        meeting: &str,
        title: &str,
        description: &str,
    ) -> TaskView {
        let mut input: TaskInput =
            serde_json::from_value(serde_json::json!({ "title": title })).unwrap();
        input.description = description.into();
        task::create(
            pool,
            meeting,
            NewTask {
                task: input,
                assignees: Default::default(),
            },
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn merged_items_close_keep_their_history_and_can_be_sent_to_the_main_card() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let series = fixtures::series(&pool, &acme.id, "Bi-Weekly Engineering").await;
        let m = fixtures::meeting(&pool, &series.id, "2026-10-29T14:00:00Z").await;
        let main = new_task(&pool, &m.id, "Upgrade firewall firmware", "").await;
        let dup = new_task(
            &pool,
            &m.id,
            "Firmware upgrade",
            "Target 7.6.2 on the HA pair",
        )
        .await;
        task::add_update(
            &pool,
            &dup.task.id,
            &m.id,
            "Change window booked".into(),
            Some(20),
        )
        .await
        .unwrap();
        let n = note::create(
            &pool,
            &m.id,
            "Firmware: check the release notes first".into(),
        )
        .await
        .unwrap();
        let other_series = fixtures::series(&pool, &acme.id, "Quarterly Business Review").await;
        let other = fixtures::meeting(&pool, &other_series.id, "2026-10-30T14:00:00Z").await;

        // Wrong series, itself, nothing: refused.
        assert!(
            merge(
                &pool,
                &other.id,
                &main.task.id,
                MergeInput {
                    tasks: vec![main.task.id.clone()],
                    notes: vec![]
                }
            )
            .await
            .is_err()
        );
        assert!(
            merge(&pool, &m.id, &main.task.id, MergeInput::default())
                .await
                .is_err()
        );

        let input = MergeInput {
            tasks: vec![dup.task.id.clone()],
            notes: vec![n.id.clone()],
        };
        let merged = merge(&pool, &m.id, &main.task.id, input).await.unwrap();
        assert_eq!(merged.merged_count, 2);
        assert!(
            merged
                .updates
                .last()
                .unwrap()
                .body
                .starts_with(&format!("Merged in {} and a note", dup.task.task_key))
        );
        let gone = task::get(&pool, &dup.task.id).await.unwrap();
        assert_eq!(gone.task.status, TaskStatus::Closed);
        assert_eq!(
            gone.merged_into_key.as_deref(),
            Some(main.task.task_key.as_str())
        );
        assert_eq!(
            gone.updates.last().unwrap().body,
            format!("Merged into {}", main.task.task_key)
        );
        // The note leaves the feed.
        assert!(
            note::list_for_meeting(&pool, &m.id)
                .await
                .unwrap()
                .is_empty()
        );
        // Merging the closed one again is refused; merging into it too.
        let again = MergeInput {
            tasks: vec![dup.task.id.clone()],
            notes: vec![],
        };
        assert!(merge(&pool, &m.id, &main.task.id, again).await.is_err());

        let h = history(&pool, &main.task.id).await.unwrap();
        assert_eq!(h.len(), 2);
        let labels: Vec<&str> = h[0].entries.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(labels, ["Description", "Update"]); // not its "Merged into" line
        assert_eq!(h[1].kind, MergedKind::Note);

        // Send the description to the main card, once.
        let desc = h[0].entries[0].id.clone();
        let v = send_to_main(&pool, &main.task.id, &desc).await.unwrap();
        assert!(
            v.updates
                .iter()
                .any(|u| u.body
                    == format!("From {}: Target 7.6.2 on the HA pair", dup.task.task_key))
        );
        assert!(send_to_main(&pool, &main.task.id, &desc).await.is_err());
        assert!(history(&pool, &main.task.id).await.unwrap()[0].entries[0].sent);
        let v = send_to_main(&pool, &main.task.id, &n.id).await.unwrap();
        assert!(
            v.updates
                .iter()
                .any(|u| u.body == "From a note: Firmware: check the release notes first")
        );
        // Copies don't change the main card's % complete.
        assert_eq!(v.task.percent_complete, 0);
    }

    #[tokio::test]
    async fn a_chain_of_merges_lands_on_the_last_task() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let series = fixtures::series(&pool, &acme.id, "Bi-Weekly Engineering").await;
        let m = fixtures::meeting(&pool, &series.id, "2026-10-29T14:00:00Z").await;
        let a = new_task(&pool, &m.id, "A", "").await;
        let b = new_task(&pool, &m.id, "B", "").await;
        let c = new_task(&pool, &m.id, "C", "").await;
        merge(
            &pool,
            &m.id,
            &b.task.id,
            MergeInput {
                tasks: vec![a.task.id.clone()],
                notes: vec![],
            },
        )
        .await
        .unwrap();
        let c = merge(
            &pool,
            &m.id,
            &c.task.id,
            MergeInput {
                tasks: vec![b.task.id.clone()],
                notes: vec![],
            },
        )
        .await
        .unwrap();
        assert_eq!(c.merged_count, 2);
        assert_eq!(history(&pool, &c.task.id).await.unwrap().len(), 2);
    }
}
