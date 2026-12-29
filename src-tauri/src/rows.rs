//! Whole rows as JSON, for the code that copies data between databases:
//! `.cadenze` bundles and sync. Both move every column of a row, so adding a
//! column needs no change here.

use serde_json::{Map, Value};
use sqlx::{AssertSqlSafe, SqliteConnection};

use crate::error::AppResult;

/// Every table that holds user data, parents before children (insert order).
/// Each has a UUID `id`, `created_at`, `updated_at` and `deleted_at`.
/// A test checks this against the schema, so a new table can't be left out.
pub const TABLES: [&str; 21] = [
    "customer",
    "contact",
    "team",
    "team_member",
    "meeting_series",
    "series_contact",
    "series_distribution",
    "meeting",
    "roll_call",
    "task",
    "task_assignee",
    "task_team",
    "task_update",
    "task_step",
    "note",
    "decision",
    "decision_contact",
    "decision_task",
    "minutes_report",
    "distribution",
    "action_item_send",
];

/// One row: column name to value.
pub type Row = Map<String, Value>;

/// Whether `table` is one of [`TABLES`]. Table names are put into SQL text,
/// so callers that take a name from outside check it with this first.
pub fn is_table(table: &str) -> bool {
    TABLES.contains(&table)
}

pub async fn columns(conn: &mut SqliteConnection, table: &str) -> AppResult<Vec<String>> {
    Ok(
        sqlx::query_scalar("SELECT name FROM pragma_table_info(?) ORDER BY cid")
            .bind(table)
            .fetch_all(&mut *conn)
            .await?,
    )
}

/// Rows of `table` matching `cond` (which may use `?1` bound to `ids` as a
/// JSON array), as JSON objects with every column.
pub async fn fetch(
    conn: &mut SqliteConnection,
    table: &str,
    cond: &str,
    ids: &[String],
) -> AppResult<Vec<Row>> {
    let cols = columns(conn, table).await?;
    let obj = cols
        .iter()
        .map(|c| format!("'{c}', \"{c}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let json: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT json_object({obj}) FROM {table} WHERE {cond} ORDER BY created_at, id"
    )))
    .bind(serde_json::to_string(ids).expect("serializable"))
    .fetch_all(&mut *conn)
    .await?;
    Ok(json
        .into_iter()
        .map(|j| serde_json::from_str::<Row>(&j).expect("sqlite json_object"))
        .collect())
}

/// `IN` list for [`fetch`]'s `cond`, matching the ids bound to `?1`.
pub const IN_IDS: &str = "IN (SELECT value FROM json_each(?1))";

/// One row by id, soft-deleted or not.
pub async fn fetch_one(
    conn: &mut SqliteConnection,
    table: &str,
    id: &str,
) -> AppResult<Option<Row>> {
    Ok(
        fetch(conn, table, &format!("id {IN_IDS}"), &[id.to_string()])
            .await?
            .pop(),
    )
}

pub fn bind_all<'q>(
    mut q: sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments>,
    values: &[&Value],
) -> sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments> {
    for v in values {
        q = match v {
            Value::Null => q.bind(None::<String>),
            Value::Bool(b) => q.bind(i64::from(*b)),
            Value::Number(n) => match n.as_i64() {
                Some(i) => q.bind(i),
                None => q.bind(n.as_f64()),
            },
            Value::String(s) => q.bind(s.clone()),
            other => q.bind(other.to_string()),
        };
    }
    q
}

/// Inserts `r` into `table` with exactly the columns it has.
pub async fn insert(conn: &mut SqliteConnection, table: &str, r: &Row) -> Result<(), sqlx::Error> {
    let cols: Vec<&String> = r.keys().collect();
    let marks = vec!["?"; cols.len()].join(", ");
    let names = cols
        .iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let values: Vec<&Value> = r.values().collect();
    bind_all(
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO {table} ({names}) VALUES ({marks})"
        ))),
        &values,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Overwrites the row with `r`'s id with `r`'s columns.
pub async fn update(conn: &mut SqliteConnection, table: &str, r: &Row) -> Result<(), sqlx::Error> {
    let cols: Vec<&String> = r.keys().filter(|k| *k != "id").collect();
    let sets = cols
        .iter()
        .map(|c| format!("\"{c}\" = ?"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut values: Vec<&Value> = cols.iter().map(|c| &r[*c]).collect();
    values.push(&r["id"]);
    bind_all(
        sqlx::query(AssertSqlSafe(format!(
            "UPDATE {table} SET {sets} WHERE id = ?"
        ))),
        &values,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every table with user data is in TABLES, so bundles and sync carry it.
    /// Fails when a migration adds a table: add it to TABLES (and give it the
    /// sync triggers in that migration), or list it here as local-only.
    #[tokio::test]
    async fn tables_lists_every_data_table() {
        let pool = crate::db::test_pool().await;
        let mut names: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM sqlite_master WHERE type = 'table'
             AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '_sqlx%'
             AND name NOT IN ('sync_state', 'sync_outbox', 'sync_held', 'meeting_here', 'sync_files_sent')
             AND name NOT LIKE 'search_%'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        names.sort();
        let mut listed: Vec<String> = TABLES.iter().map(|t| t.to_string()).collect();
        listed.sort();
        assert_eq!(names, listed);
    }
}
