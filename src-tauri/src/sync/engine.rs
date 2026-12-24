//! One round of sync: pull other devices' changes and apply them, then push
//! this device's queued changes. See docs/design/sync.md, sections 5 and 6.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::Serialize;
use serde_json::Value;
use sqlx::{AssertSqlSafe, SqliteConnection, SqlitePool};

use super::client::{Api, ChangeIn};
use super::crypto::{SyncKey, row_aad};
use crate::db;
use crate::domain::task;
use crate::error::{AppError, AppResult};
use crate::rows::{self, Row, TABLES};
use crate::util;

/// Changes per pull page (one transaction each) and per push.
pub const PAGE: usize = 500;
/// Ciphertext per push request (the server takes up to 64 MB).
pub const PUSH_BYTES: usize = 8 * 1024 * 1024;
/// Largest sealed row the server accepts (its `MAX_CIPHERTEXT`, in base64).
pub const MAX_ROW: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Rekey {
    pub old_key: String,
    pub new_key: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Report {
    /// Changes from other devices written here.
    pub applied: usize,
    /// Changes from other devices that were older than what's here.
    pub skipped: usize,
    /// Duplicate links (the same person added twice) merged into one.
    pub merged: usize,
    /// Rows waiting for something to arrive first (see `sync_held`).
    pub held: i64,
    /// This device's tasks renumbered because another device used the key first.
    pub rekeyed: Vec<Rekey>,
    /// Changes sent to the server.
    pub pushed: usize,
    /// Another device runs a newer Cadenze: its changes wait until this one updates.
    pub needs_update: bool,
    /// Minutes PDFs sent and fetched.
    pub files: super::files::FileReport,
    /// Rows too large to sync (a transcript of megabytes), left out.
    pub too_large: Vec<String>,
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// Link tables that allow one live row per pair (as in bundles).
fn natural_key(table: &str) -> Option<[&'static str; 2]> {
    Some(match table {
        "series_contact" | "series_distribution" => ["series_id", "contact_id"],
        "roll_call" => ["meeting_id", "contact_id"],
        "task_assignee" => ["task_id", "contact_id"],
        "team_member" => ["team_id", "contact_id"],
        "task_team" => ["task_id", "team_id"],
        "decision_contact" => ["decision_id", "contact_id"],
        "decision_task" => ["decision_id", "task_id"],
        _ => return None,
    })
}

fn order_case() -> String {
    let arms = TABLES
        .iter()
        .enumerate()
        .map(|(i, t)| format!("WHEN '{t}' THEN {i}"))
        .collect::<Vec<_>>()
        .join(" ");
    format!("CASE tbl {arms} ELSE 99 END")
}

/// Runs one full round. Records the outcome in `sync_state` either way.
/// With `files` (the profile folder), minutes PDFs sync too.
pub async fn run(
    pool: &SqlitePool,
    api: &Api,
    key: &SyncKey,
    files: Option<&Path>,
) -> AppResult<Report> {
    run_with_page(pool, api, key, PAGE, files).await
}

pub(crate) async fn run_with_page(
    pool: &SqlitePool,
    api: &Api,
    key: &SyncKey,
    page: usize,
    files: Option<&Path>,
) -> AppResult<Report> {
    if !super::state(pool).await?.enabled {
        return Err(AppError::Validation("Sync is off on this device".into()));
    }
    let mut report = Report::default();
    let outcome = async {
        pull(pool, api, key, page, &mut report).await?;
        if let Some(profile) = files {
            super::files::upload(pool, api, key, profile, &mut report.files).await?;
        }
        push(pool, api, key, page, &mut report).await?;
        if let Some(profile) = files {
            super::files::download(pool, api, key, profile, &mut report.files).await?;
        }
        Ok::<(), AppError>(())
    }
    .await;
    report.held = sqlx::query_scalar("SELECT COUNT(*) FROM sync_held")
        .fetch_one(pool)
        .await?;
    match &outcome {
        Ok(()) => {
            sqlx::query("UPDATE sync_state SET last_sync_at = ?, last_error = NULL WHERE id = 1")
                .bind(util::now())
                .execute(pool)
                .await?;
        }
        // Offline isn't a fault: the service shows it and tries again.
        Err(AppError::Offline(_)) => {}
        Err(e) => {
            sqlx::query("UPDATE sync_state SET last_error = ? WHERE id = 1")
                .bind(e.to_string())
                .execute(pool)
                .await?;
        }
    }
    outcome.map(|()| report)
}

async fn pull(
    pool: &SqlitePool,
    api: &Api,
    key: &SyncKey,
    page: usize,
    report: &mut Report,
) -> AppResult<()> {
    let schema = db::schema_version();
    let own: bool = sqlx::query_scalar("SELECT include_own FROM sync_state WHERE id = 1")
        .fetch_one(pool)
        .await?;
    loop {
        let cursor = super::state(pool).await?.cursor;
        let got = api.pull(cursor, page, own).await?;
        let mut items = Vec::with_capacity(got.changes.len());
        let mut stop_before = None;
        for c in &got.changes {
            if c.schema > schema {
                report.needs_update = true;
                stop_before = Some(c.seq);
                break;
            }
            super::check_table(&c.table)?;
            let plain = key.open(
                &row_aad(&c.table, &c.row_id, c.schema),
                &c.nonce,
                &c.ciphertext,
            )?;
            let row: Row = serde_json::from_slice(&plain)
                .map_err(|_| AppError::Validation("A synced row couldn't be read".into()))?;
            if s(&row["id"]) != c.row_id {
                return Err(AppError::Validation(
                    "A synced row doesn't match its id".into(),
                ));
            }
            items.push((c.table.clone(), row));
        }
        let next = stop_before.map_or(got.next_since, |seq| seq - 1);
        apply_page(pool, items, next, report).await?;
        if stop_before.is_some() {
            return Ok(());
        }
        if !got.more {
            if own {
                sqlx::query("UPDATE sync_state SET include_own = 0 WHERE id = 1")
                    .execute(pool)
                    .await?;
            }
            return Ok(());
        }
    }
}

async fn push(
    pool: &SqlitePool,
    api: &Api,
    key: &SyncKey,
    page: usize,
    report: &mut Report,
) -> AppResult<()> {
    let schema = db::schema_version();
    loop {
        let batch = super::pending(pool, page as i64).await?;
        if batch.is_empty() {
            return Ok(());
        }
        // Sealed in order; sent in requests of at most PUSH_BYTES.
        let mut chunk: Vec<ChangeIn> = Vec::new();
        let mut chunk_keys: Vec<(String, String, i64)> = Vec::new();
        let mut bytes = 0;
        for p in &batch {
            let plain = serde_json::to_vec(&p.row).expect("rows serialize");
            let (nonce, ciphertext) = key.seal(&row_aad(&p.table, &p.row_id, schema), &plain);
            let k = (p.table.clone(), p.row_id.clone(), p.version);
            if ciphertext.len() > MAX_ROW {
                // The server would refuse it every time and hold up the rest.
                super::acknowledge(pool, std::slice::from_ref(&k)).await?;
                report.too_large.push(format!("{} {}", p.table, p.row_id));
                continue;
            }
            if bytes + ciphertext.len() > PUSH_BYTES && !chunk.is_empty() {
                send(pool, api, schema, &mut chunk, &mut chunk_keys, report).await?;
                bytes = 0;
            }
            bytes += ciphertext.len();
            chunk.push(ChangeIn {
                client_change_id: util::new_id(),
                table: p.table.clone(),
                row_id: p.row_id.clone(),
                nonce,
                ciphertext,
            });
            chunk_keys.push(k);
        }
        send(pool, api, schema, &mut chunk, &mut chunk_keys, report).await?;
        if batch.len() < page {
            return Ok(());
        }
    }
}

/// Pushes one request's worth and acknowledges it.
async fn send(
    pool: &SqlitePool,
    api: &Api,
    schema: i64,
    chunk: &mut Vec<ChangeIn>,
    keys: &mut Vec<(String, String, i64)>,
    report: &mut Report,
) -> AppResult<()> {
    if chunk.is_empty() {
        return Ok(());
    }
    api.push(schema, chunk).await?;
    super::acknowledge(pool, keys).await?;
    report.pushed += chunk.len();
    chunk.clear();
    keys.clear();
    Ok(())
}

/// What a page changed, so rows that turn out to miss a parent can be undone.
#[derive(Default)]
struct Page {
    inserted: HashSet<(String, String)>,
    originals: HashMap<(String, String), Row>,
    columns: HashMap<String, HashSet<String>>,
}

/// Applies one page of rows (plus anything held from before) and moves the
/// cursor, all in one transaction.
async fn apply_page(
    pool: &SqlitePool,
    items: Vec<(String, Row)>,
    cursor: i64,
    report: &mut Report,
) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    // A child may come before its parent (compaction keeps only a row's
    // newest change), so foreign keys are checked at the end of the page.
    sqlx::query("PRAGMA defer_foreign_keys = ON")
        .execute(&mut *tx)
        .await?;
    super::begin_applying(&mut tx).await?;
    let mut page = Page::default();

    for (table, row) in items {
        apply_row(&mut tx, &mut page, &table, row, report, false).await?;
    }
    // Held rows after the new ones: a held copy that a newer version has
    // since replaced is then simply older, and skipped.
    let held: Vec<(String, String)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT tbl, row_json FROM sync_held ORDER BY {}, held_at",
        order_case()
    )))
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM sync_held")
        .execute(&mut *tx)
        .await?;
    for (table, json) in held {
        if let Ok(row) = serde_json::from_str::<Row>(&json)
            && rows::is_table(&table)
        {
            apply_row(&mut tx, &mut page, &table, row, report, false).await?;
        }
    }
    hold_orphans(&mut tx, &mut page).await?;

    sqlx::query("UPDATE sync_state SET cursor = ? WHERE id = 1")
        .bind(cursor)
        .execute(&mut *tx)
        .await?;
    super::finish_applying(tx).await
}

async fn local_columns<'a>(
    conn: &mut SqliteConnection,
    page: &'a mut Page,
    table: &str,
) -> AppResult<&'a HashSet<String>> {
    if !page.columns.contains_key(table) {
        let cols = rows::columns(conn, table).await?.into_iter().collect();
        page.columns.insert(table.to_string(), cols);
    }
    Ok(&page.columns[table])
}

fn is_unique_violation(e: &sqlx::Error) -> bool {
    e.as_database_error()
        .is_some_and(|d| matches!(d.kind(), sqlx::error::ErrorKind::UniqueViolation))
}

/// Writes one incoming row if it's newer than what's here. `resolved` is set
/// after fixing a clash for it, so each row changes a local row at most once.
async fn apply_row(
    conn: &mut SqliteConnection,
    page: &mut Page,
    table: &str,
    mut row: Row,
    report: &mut Report,
    resolved: bool,
) -> AppResult<()> {
    // Columns this version doesn't have (from an older device with a column
    // since removed) are dropped; missing ones keep their defaults.
    let cols = local_columns(conn, page, table).await?.clone();
    row.retain(|k, _| cols.contains(k));
    let id = s(&row["id"]).to_string();
    let local = rows::fetch_one(conn, table, &id).await?;
    if let Some(l) = &local
        && s(&row["updated_at"]) <= s(&l["updated_at"])
    {
        report.skipped += 1;
        return Ok(());
    }

    sqlx::query("SAVEPOINT sync_row")
        .execute(&mut *conn)
        .await?;
    let written = match &local {
        Some(_) => rows::update(conn, table, &row).await,
        None => rows::insert(conn, table, &row).await,
    };
    match written {
        Ok(()) => {
            sqlx::query("RELEASE sync_row").execute(&mut *conn).await?;
            let k = (table.to_string(), id);
            match local {
                Some(l) => {
                    if !page.inserted.contains(&k) {
                        page.originals.entry(k).or_insert(l);
                    }
                }
                None => {
                    page.inserted.insert(k);
                }
            }
            report.applied += 1;
            Ok(())
        }
        Err(e) if is_unique_violation(&e) => {
            sqlx::query("ROLLBACK TO sync_row")
                .execute(&mut *conn)
                .await?;
            sqlx::query("RELEASE sync_row").execute(&mut *conn).await?;
            Box::pin(resolve_clash(conn, page, table, row, report, resolved)).await
        }
        Err(e) => Err(e.into()),
    }
}

/// An incoming row clashes with a different row here on a unique key.
/// The row with the lower id (UUIDv7: in practice the older one) keeps the
/// key; the device that owns the other row changes it, so every device ends
/// up the same and only the creating device ever changes its own row.
async fn resolve_clash(
    conn: &mut SqliteConnection,
    page: &mut Page,
    table: &str,
    row: Row,
    report: &mut Report,
    resolved: bool,
) -> AppResult<()> {
    let id = s(&row["id"]).to_string();
    let rival: Option<String> = match (table, natural_key(table)) {
        ("task", _) => {
            sqlx::query_scalar(
                "SELECT id FROM task WHERE customer_id = ? AND (task_seq = ? OR task_key = ?) AND id <> ?",
            )
            .bind(s(&row["customer_id"]))
            .bind(row["task_seq"].as_i64())
            .bind(s(&row["task_key"]))
            .bind(&id)
            .fetch_optional(&mut *conn)
            .await?
        }
        ("minutes_report", _) => {
            sqlx::query_scalar("SELECT id FROM minutes_report WHERE meeting_id = ? AND version = ? AND id <> ?")
                .bind(s(&row["meeting_id"]))
                .bind(row["version"].as_i64())
                .bind(&id)
                .fetch_optional(&mut *conn)
                .await?
        }
        (_, Some([a, b])) => {
            sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT id FROM {table} WHERE {a} = ? AND {b} = ? AND deleted_at IS NULL AND id <> ?"
            )))
            .bind(s(&row[a]))
            .bind(s(&row[b]))
            .bind(&id)
            .fetch_optional(&mut *conn)
            .await?
        }
        _ => None,
    };

    let Some(rival) = rival else {
        return hold(
            conn,
            table,
            &row,
            &format!("It clashes with a {table} already on this device"),
        )
        .await;
    };
    if id > rival || resolved {
        // The row here keeps the key. Its owner device will change the
        // incoming one; a duplicate link just isn't needed.
        if natural_key(table).is_some() {
            report.merged += 1;
            return Ok(());
        }
        return hold(
            conn,
            table,
            &row,
            "Waiting for the device that made it to renumber it",
        )
        .await;
    }

    // The incoming row keeps the key: change ours, as a local change so the
    // other devices hear about it.
    local_change(conn, true).await?;
    match table {
        "task" => {
            let (customer_id, short_code, old_key): (String, String, String) = sqlx::query_as(
                "SELECT t.customer_id, c.short_code, t.task_key FROM task t JOIN customer c ON c.id = t.customer_id
                 WHERE t.id = ?",
            )
            .bind(&rival)
            .fetch_one(&mut *conn)
            .await?;
            let incoming_seq = row["task_seq"].as_i64().unwrap_or(0);
            let seq: i64 = sqlx::query_scalar(
                "SELECT max(COALESCE(MAX(task_seq), 0), ?) + 1 FROM task WHERE customer_id = ?",
            )
            .bind(incoming_seq)
            .bind(&customer_id)
            .fetch_one(&mut *conn)
            .await?;
            let new_key = task::format_key(&short_code, seq);
            sqlx::query("UPDATE task SET task_seq = ?, task_key = ?, updated_at = ? WHERE id = ?")
                .bind(seq)
                .bind(&new_key)
                .bind(util::now())
                .bind(&rival)
                .execute(&mut *conn)
                .await?;
            report.rekeyed.push(Rekey { old_key, new_key });
        }
        "minutes_report" => {
            sqlx::query(
                "UPDATE minutes_report SET version = (SELECT MAX(version) + 1 FROM minutes_report m WHERE m.meeting_id = minutes_report.meeting_id),
                 updated_at = ? WHERE id = ?",
            )
            .bind(util::now())
            .bind(&rival)
            .execute(&mut *conn)
            .await?;
        }
        _ => {
            sqlx::query(AssertSqlSafe(format!(
                "UPDATE {table} SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2"
            )))
            .bind(util::now())
            .bind(&rival)
            .execute(&mut *conn)
            .await?;
            report.merged += 1;
        }
    }
    local_change(conn, false).await?;
    Box::pin(apply_row(conn, page, table, row, report, true)).await
}

/// Switches the applying mark off (`true`) or back on (`false`) inside the
/// page's transaction, so a fix made here is stamped and queued.
async fn local_change(conn: &mut SqliteConnection, start: bool) -> AppResult<()> {
    sqlx::query("UPDATE sync_state SET applying = ? WHERE id = 1")
        .bind(i64::from(!start))
        .execute(&mut *conn)
        .await?;
    Ok(())
}

async fn hold(conn: &mut SqliteConnection, table: &str, row: &Row, reason: &str) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO sync_held (tbl, row_id, row_json, reason, held_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (tbl, row_id) DO UPDATE SET row_json = excluded.row_json, reason = excluded.reason,
           held_at = excluded.held_at
         WHERE json_extract(excluded.row_json, '$.updated_at') >= json_extract(sync_held.row_json, '$.updated_at')",
    )
    .bind(table)
    .bind(s(&row["id"]))
    .bind(serde_json::to_string(row).expect("rows serialize"))
    .bind(reason)
    .bind(util::now())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Rows written in this page whose parent isn't here yet are taken back out
/// and held until it arrives; an update is undone to the row as it was.
async fn hold_orphans(conn: &mut SqliteConnection, page: &mut Page) -> AppResult<()> {
    loop {
        let broken: Vec<(String, i64)> =
            sqlx::query_as("SELECT \"table\", rowid FROM pragma_foreign_key_check")
                .fetch_all(&mut *conn)
                .await?;
        if broken.is_empty() {
            return Ok(());
        }
        let mut seen = HashSet::new();
        for (table, rowid) in broken {
            if !rows::is_table(&table) || !seen.insert((table.clone(), rowid)) {
                continue;
            }
            let id: String = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT id FROM {table} WHERE rowid = ?"
            )))
            .bind(rowid)
            .fetch_one(&mut *conn)
            .await?;
            let row = rows::fetch_one(conn, &table, &id)
                .await?
                .expect("row exists");
            let k = (table.clone(), id.clone());
            if page.inserted.remove(&k) {
                hold(conn, &table, &row, "Waiting for a related record to arrive").await?;
                sqlx::query(AssertSqlSafe(format!("DELETE FROM {table} WHERE id = ?")))
                    .bind(&id)
                    .execute(&mut *conn)
                    .await?;
            } else if let Some(original) = page.originals.remove(&k) {
                hold(conn, &table, &row, "Waiting for a related record to arrive").await?;
                rows::update(conn, &table, &original).await?;
            } else {
                return Err(AppError::Validation(format!(
                    "Sync stopped: a {table} on this device points at a record that doesn't exist"
                )));
            }
        }
    }
}
