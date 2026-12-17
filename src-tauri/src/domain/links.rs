//! Plain many-to-many link tables (parent id, child id, sync columns).

use std::collections::{HashMap, HashSet};

use sqlx::{AssertSqlSafe, SqliteConnection};

use crate::error::{AppError, AppResult};
use crate::util::new_id;

pub(crate) struct LinkTable {
    pub table: &'static str,
    pub parent: &'static str,
    pub child: &'static str,
}

pub(crate) const SERIES_DISTRIBUTION: LinkTable = LinkTable {
    table: "series_distribution",
    parent: "series_id",
    child: "contact_id",
};
pub(crate) const DECISION_CONTACT: LinkTable = LinkTable {
    table: "decision_contact",
    parent: "decision_id",
    child: "contact_id",
};
pub(crate) const DECISION_TASK: LinkTable = LinkTable {
    table: "decision_task",
    parent: "decision_id",
    child: "task_id",
};

/// Rejects a list that names the same child twice.
pub(crate) fn ensure_unique(ids: &[&str], what: &str) -> AppResult<()> {
    let mut seen = HashSet::new();
    match ids.iter().find(|id| !seen.insert(**id)) {
        Some(dup) => Err(AppError::Validation(format!(
            "{what} {dup} is listed twice"
        ))),
        None => Ok(()),
    }
}

/// Makes the live children of `parent_id` exactly `wanted`. Unchanged links are
/// left alone, removed ones are soft deleted, and re-added ones revive their
/// previous row so ids stay stable across merges.
pub(crate) async fn sync(
    conn: &mut SqliteConnection,
    link: &LinkTable,
    parent_id: &str,
    wanted: &[&str],
    now: &str,
) -> AppResult<()> {
    let LinkTable {
        table,
        parent,
        child,
    } = link;
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT id, {child}, deleted_at FROM {table} WHERE {parent} = ?
         ORDER BY deleted_at IS NOT NULL, updated_at DESC"
    )))
    .bind(parent_id)
    .fetch_all(&mut *conn)
    .await?;
    // Prefer the live row, then the most recently touched one.
    let mut by_child: HashMap<String, (String, bool)> = HashMap::new();
    for (id, child_id, deleted_at) in rows {
        by_child
            .entry(child_id)
            .or_insert((id, deleted_at.is_none()));
    }

    let wanted_set: HashSet<&str> = wanted.iter().copied().collect();
    for (child_id, (id, live)) in &by_child {
        if *live && !wanted_set.contains(child_id.as_str()) {
            sqlx::query(AssertSqlSafe(format!(
                "UPDATE {table} SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2"
            )))
            .bind(now)
            .bind(id)
            .execute(&mut *conn)
            .await?;
        }
    }
    for child_id in wanted {
        match by_child.get(*child_id) {
            Some((_, true)) => {}
            Some((id, false)) => {
                sqlx::query(AssertSqlSafe(format!(
                    "UPDATE {table} SET deleted_at = NULL, updated_at = ?1 WHERE id = ?2"
                )))
                .bind(now)
                .bind(id)
                .execute(&mut *conn)
                .await?;
            }
            None => {
                sqlx::query(AssertSqlSafe(format!(
                    "INSERT INTO {table} (id, {parent}, {child}, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?4)"
                )))
                .bind(new_id())
                .bind(parent_id)
                .bind(*child_id)
                .bind(now)
                .execute(&mut *conn)
                .await?;
            }
        }
    }
    Ok(())
}
