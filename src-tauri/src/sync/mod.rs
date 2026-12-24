//! Sync between your own devices: the local side's groundwork
//! (docs/design/sync.md, phase 1).
//!
//! Triggers from migration 0015 do the bookkeeping, so every write path
//! (commands, imports, merges) is covered without touching domain code:
//! - While sync is on, each changed row is queued once in `sync_outbox`.
//! - A row's `updated_at` never goes backwards, so "newer wins" holds even
//!   if a device's clock steps back.
//! - Rows applied from another device are neither queued nor re-stamped:
//!   that happens inside [`begin_applying`] / [`finish_applying`].
//!
//! [`engine`] runs a round of sync against a `cadenze-sync` server
//! ([`client`]), with rows sealed by [`crypto`]. Sync stays off until a
//! device is set up with [`set_up`] or [`join`].

pub mod client;
pub mod crypto;
pub mod engine;
pub mod files;
pub mod service;

use serde::Serialize;
use sqlx::{AssertSqlSafe, Sqlite, SqlitePool, Transaction};

use crate::error::{AppError, AppResult};
use crate::rows::{self, Row, TABLES};
use crate::util;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SyncState {
    /// Set the first time sync is turned on, and kept after that.
    pub device_id: Option<String>,
    pub enabled: bool,
    /// The last server change number applied on this device.
    pub cursor: i64,
    pub last_sync_at: Option<String>,
    pub last_error: Option<String>,
    /// Rows changed here and not yet acknowledged by the server.
    pub pending: i64,
    pub server_url: Option<String>,
    /// This device's name on the server.
    pub device_name: Option<String>,
    /// Rows from other devices waiting to be applied (see `sync_held`).
    pub held: i64,
}

pub async fn state(pool: &SqlitePool) -> AppResult<SyncState> {
    #[allow(clippy::type_complexity)]
    let (device_id, enabled, cursor, last_sync_at, last_error, server_url, device_name): (
        Option<String>,
        bool,
        i64,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT device_id, enabled, cursor, last_sync_at, last_error, server_url, device_name
         FROM sync_state WHERE id = 1",
    )
    .fetch_one(pool)
    .await?;
    let pending: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_outbox")
        .fetch_one(pool)
        .await?;
    let held: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_held")
        .fetch_one(pool)
        .await?;
    Ok(SyncState {
        device_id,
        enabled,
        cursor,
        last_sync_at,
        last_error,
        pending,
        server_url,
        device_name,
        held,
    })
}

/// Turns sync on and queues every existing row, so the first sync sends
/// everything this device has. Turning it on again changes nothing.
pub async fn enable(pool: &SqlitePool) -> AppResult<SyncState> {
    let mut tx = pool.begin().await?;
    let enabled: bool = sqlx::query_scalar("SELECT enabled FROM sync_state WHERE id = 1")
        .fetch_one(&mut *tx)
        .await?;
    if !enabled {
        sqlx::query(
            "UPDATE sync_state SET enabled = 1, device_id = coalesce(device_id, ?), cursor = 0,
               include_own = 0, last_error = NULL WHERE id = 1",
        )
        .bind(util::new_id())
        .execute(&mut *tx)
        .await?;
        for table in TABLES {
            sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO sync_outbox (tbl, row_id) SELECT '{table}', id FROM {table} WHERE true
                 ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1"
            )))
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    state(pool).await
}

/// What a device needs to keep in the system keychain after setting up.
pub struct Credentials {
    pub token: String,
    pub key: crypto::SyncKey,
}

async fn enrol(
    pool: &SqlitePool,
    server: &str,
    code: &str,
) -> AppResult<(String, client::Enrolled)> {
    let base = client::normalize_url(server)?;
    let enrolled = client::enroll(&base, code).await?;
    sqlx::query("UPDATE sync_state SET server_url = ?, device_name = ? WHERE id = 1")
        .bind(&base)
        .bind(&enrolled.device_name)
        .execute(pool)
        .await?;
    Ok((base, enrolled))
}

/// Sets up the first device: enrols it, makes the sync key and turns sync
/// on, queueing everything here for the first upload. Show the user
/// `key.to_phrase()` to pair the other devices.
pub async fn set_up(pool: &SqlitePool, server: &str, code: &str) -> AppResult<Credentials> {
    let (_, enrolled) = enrol(pool, server, code).await?;
    enable(pool).await?;
    Ok(Credentials {
        token: enrolled.token,
        key: crypto::SyncKey::generate(),
    })
}

/// Adds another device with the pairing phrase from the first. If the
/// server already holds data, the phrase is checked against it before sync
/// is turned on.
pub async fn join(
    pool: &SqlitePool,
    server: &str,
    code: &str,
    phrase: &str,
) -> AppResult<Credentials> {
    let key = crypto::SyncKey::from_phrase(phrase)?;
    let (base, enrolled) = enrol(pool, server, code).await?;
    let api = client::Api::new(&base, &enrolled.token)?;
    if let Some(c) = api.pull(0, 1, false).await?.changes.first() {
        key.open(&crypto::row_aad(&c.table, &c.row_id, c.schema), &c.nonce, &c.ciphertext)
            .map_err(|_| {
                AppError::Validation(
                    "That pairing phrase doesn't match the data on this server. Copy it again from your first device."
                        .into(),
                )
            })?;
    }
    enable(pool).await?;
    Ok(Credentials {
        token: enrolled.token,
        key,
    })
}

/// Turns sync off on this device. Local data stays; the queue is cleared,
/// since turning sync on again queues everything anyway.
pub async fn disable(pool: &SqlitePool) -> AppResult<SyncState> {
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE sync_state SET enabled = 0 WHERE id = 1")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sync_outbox")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sync_held")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sync_files_sent")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    state(pool).await
}

/// After restoring a backup on a synced device: its sync position is as old
/// as the backup, so start over. Everything here is sent again, and the next
/// pull includes this device's own changes, so it ends up like the others
/// (newest edit wins, as always). Returns whether sync is on.
pub async fn after_restore(pool: &SqlitePool) -> AppResult<bool> {
    let mut tx = pool.begin().await?;
    let enabled: bool = sqlx::query_scalar("SELECT enabled FROM sync_state WHERE id = 1")
        .fetch_one(&mut *tx)
        .await?;
    if enabled {
        sqlx::query("UPDATE sync_state SET cursor = 0, include_own = 1, applying = 0 WHERE id = 1")
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM sync_held")
            .execute(&mut *tx)
            .await?;
        for table in TABLES {
            sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO sync_outbox (tbl, row_id) SELECT '{table}', id FROM {table} WHERE true
                 ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1"
            )))
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(enabled)
}

/// A queued change: the row as it is now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pending {
    pub table: String,
    pub row_id: String,
    /// Pass back to [`acknowledge`]; a later change raises it.
    pub version: i64,
    pub row: Row,
}

/// Up to `limit` queued changes, parents before children, so a device that
/// applies them in order never sees a child before its parent.
pub async fn pending(pool: &SqlitePool, limit: i64) -> AppResult<Vec<Pending>> {
    let mut conn = pool.acquire().await?;
    let order = TABLES
        .iter()
        .enumerate()
        .map(|(i, t)| format!("WHEN '{t}' THEN {i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let queued: Vec<(String, String, i64)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT tbl, row_id, version FROM sync_outbox
         ORDER BY CASE tbl {order} ELSE 99 END, row_id LIMIT ?"
    )))
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;
    let mut out = Vec::with_capacity(queued.len());
    for (table, row_id, version) in queued {
        if !rows::is_table(&table) {
            continue;
        }
        // Rows are only ever soft-deleted, so a queued row always exists.
        if let Some(row) = rows::fetch_one(&mut conn, &table, &row_id).await? {
            out.push(Pending {
                table,
                row_id,
                version,
                row,
            });
        }
    }
    Ok(out)
}

/// Clears queued changes the server has stored. An entry that changed again
/// since [`pending`] read it (a higher version) stays queued. Returns how
/// many were cleared.
pub async fn acknowledge(pool: &SqlitePool, sent: &[(String, String, i64)]) -> AppResult<u64> {
    let mut tx = pool.begin().await?;
    let mut cleared = 0;
    for (table, row_id, version) in sent {
        cleared +=
            sqlx::query("DELETE FROM sync_outbox WHERE tbl = ? AND row_id = ? AND version = ?")
                .bind(table)
                .bind(row_id)
                .bind(version)
                .execute(&mut *tx)
                .await?
                .rows_affected();
    }
    tx.commit().await?;
    Ok(cleared)
}

/// Marks `tx` as applying rows from another device: until
/// [`finish_applying`], its writes are not queued and keep their
/// `updated_at` as given. Other connections never see the mark, since it's
/// part of the uncommitted transaction.
pub async fn begin_applying(tx: &mut Transaction<'_, Sqlite>) -> AppResult<()> {
    sqlx::query("UPDATE sync_state SET applying = 1 WHERE id = 1")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Clears the mark and commits.
pub async fn finish_applying(mut tx: Transaction<'_, Sqlite>) -> AppResult<()> {
    sqlx::query("UPDATE sync_state SET applying = 0 WHERE id = 1")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Clears an applying mark left committed by mistake, which would otherwise
/// stop changes being queued. Run when the database opens.
pub async fn recover(pool: &SqlitePool) -> AppResult<()> {
    sqlx::query("UPDATE sync_state SET applying = 0 WHERE id = 1 AND applying <> 0")
        .execute(pool)
        .await?;
    Ok(())
}

/// Checks a table name that came from outside (another device) before it is
/// put into SQL.
pub fn check_table(table: &str) -> AppResult<()> {
    if rows::is_table(table) {
        Ok(())
    } else {
        Err(AppError::Validation(format!("Unknown table {table}")))
    }
}

#[cfg(test)]
mod two_devices;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::customer::{self, CustomerInput};

    fn acme() -> CustomerInput {
        CustomerInput {
            name: "Acme Corp".into(),
            short_code: "ACME".into(),
            notes: String::new(),
        }
    }

    async fn queued(pool: &SqlitePool) -> Vec<(String, String, i64)> {
        sqlx::query_as("SELECT tbl, row_id, version FROM sync_outbox ORDER BY tbl, row_id")
            .fetch_all(pool)
            .await
            .unwrap()
    }

    async fn updated_at(pool: &SqlitePool, id: &str) -> String {
        sqlx::query_scalar("SELECT updated_at FROM customer WHERE id = ?")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn nothing_is_queued_while_sync_is_off() {
        let pool = crate::db::test_pool().await;
        let c = customer::create(&pool, acme()).await.unwrap();
        customer::update(
            &pool,
            &c.id,
            CustomerInput {
                name: "Acme".into(),
                ..acme()
            },
        )
        .await
        .unwrap();
        assert!(queued(&pool).await.is_empty());
        let s = state(&pool).await.unwrap();
        assert!(!s.enabled);
        assert_eq!(s.device_id, None);
    }

    #[tokio::test]
    async fn turning_sync_on_queues_existing_rows_then_each_change_once() {
        let pool = crate::db::test_pool().await;
        let a = customer::create(&pool, acme()).await.unwrap();

        let s = enable(&pool).await.unwrap();
        assert!(s.enabled);
        let device = s.device_id.clone().expect("device id set");
        assert_eq!(
            queued(&pool).await,
            vec![("customer".into(), a.id.clone(), 1)]
        );

        // A new row and two edits to it: one entry, version raised.
        let b = customer::create(
            &pool,
            CustomerInput {
                name: "Bluewater Labs".into(),
                short_code: "BWL".into(),
                notes: String::new(),
            },
        )
        .await
        .unwrap();
        for name in ["Bluewater", "Bluewater Labs Inc"] {
            customer::update(
                &pool,
                &b.id,
                CustomerInput {
                    name: name.into(),
                    short_code: "BWL".into(),
                    notes: String::new(),
                },
            )
            .await
            .unwrap();
        }
        let q = queued(&pool).await;
        assert_eq!(q.len(), 2);
        assert!(q.iter().any(|(_, id, v)| id == &b.id && *v > 1));

        // A soft delete is a change like any other.
        customer::delete(&pool, &a.id).await.unwrap();
        let p = pending(&pool, 10).await.unwrap();
        let deleted = p.iter().find(|x| x.row_id == a.id).unwrap();
        assert!(deleted.row["deleted_at"].is_string());
        assert_eq!(deleted.row["name"], "Acme Corp");

        // Turning it on again keeps the device id and the queue.
        let again = enable(&pool).await.unwrap();
        assert_eq!(again.device_id.as_deref(), Some(device.as_str()));
        assert_eq!(again.pending, 2);
    }

    #[tokio::test]
    async fn acknowledging_keeps_rows_that_changed_again() {
        let pool = crate::db::test_pool().await;
        enable(&pool).await.unwrap();
        let a = customer::create(&pool, acme()).await.unwrap();
        let b = customer::create(
            &pool,
            CustomerInput {
                name: "Bluewater Labs".into(),
                short_code: "BWL".into(),
                notes: String::new(),
            },
        )
        .await
        .unwrap();

        let sent: Vec<(String, String, i64)> = pending(&pool, 10)
            .await
            .unwrap()
            .into_iter()
            .map(|p| (p.table, p.row_id, p.version))
            .collect();
        assert_eq!(sent.len(), 2);

        // b changes while the batch is on its way to the server.
        customer::update(
            &pool,
            &b.id,
            CustomerInput {
                name: "Bluewater".into(),
                short_code: "BWL".into(),
                notes: String::new(),
            },
        )
        .await
        .unwrap();

        assert_eq!(acknowledge(&pool, &sent).await.unwrap(), 1);
        let left = queued(&pool).await;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].1, b.id);
        assert!(!left.iter().any(|(_, id, _)| id == &a.id));
    }

    #[tokio::test]
    async fn pending_sends_parents_before_children() {
        let pool = crate::db::test_pool().await;
        enable(&pool).await.unwrap();
        let c = customer::create(&pool, acme()).await.unwrap();
        crate::domain::contact::create(
            &pool,
            &c.id,
            crate::domain::contact::ContactInput {
                team: crate::domain::contact::Team::Customer,
                full_name: "Dana Whitfield".into(),
                organization: String::new(),
                title: String::new(),
                email: "dana@example.com".into(),
                phone: String::new(),
                notes: String::new(),
            },
        )
        .await
        .unwrap();
        let tables: Vec<String> = pending(&pool, 10)
            .await
            .unwrap()
            .into_iter()
            .map(|p| p.table)
            .collect();
        assert_eq!(tables, ["customer", "contact"]);
    }

    #[tokio::test]
    async fn updated_at_never_goes_backwards() {
        let pool = crate::db::test_pool().await;
        let c = customer::create(&pool, acme()).await.unwrap();
        // As if another device with a clock running ahead had edited it.
        let ahead = "2099-01-01T00:00:00.999Z";
        sqlx::query("UPDATE sync_state SET applying = 1")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE customer SET updated_at = ? WHERE id = ?")
            .bind(ahead)
            .bind(&c.id)
            .execute(&pool)
            .await
            .unwrap();
        recover(&pool).await.unwrap();

        // A local edit stamps "now", which is earlier: it lands just after.
        customer::update(
            &pool,
            &c.id,
            CustomerInput {
                name: "Acme".into(),
                ..acme()
            },
        )
        .await
        .unwrap();
        assert_eq!(updated_at(&pool, &c.id).await, "2099-01-01T00:00:01.000Z");

        // An update that doesn't touch updated_at still moves it forward.
        sqlx::query("UPDATE customer SET notes = 'x' WHERE id = ?")
            .bind(&c.id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(updated_at(&pool, &c.id).await, "2099-01-01T00:00:01.001Z");
    }

    #[tokio::test]
    async fn an_unreadable_old_timestamp_is_replaced_with_now() {
        let pool = crate::db::test_pool().await;
        let c = customer::create(&pool, acme()).await.unwrap();
        sqlx::query("UPDATE sync_state SET applying = 1")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE customer SET updated_at = 't' WHERE id = ?")
            .bind(&c.id)
            .execute(&pool)
            .await
            .unwrap();
        recover(&pool).await.unwrap();
        // "now" sorts below "t", so the stamp kicks in and must not go NULL.
        sqlx::query("UPDATE customer SET notes = 'x', updated_at = ? WHERE id = ?")
            .bind(util::now())
            .bind(&c.id)
            .execute(&pool)
            .await
            .unwrap();
        let at = updated_at(&pool, &c.id).await;
        assert!(at.starts_with("20") && at.ends_with('Z'), "{at}");
    }

    #[tokio::test]
    async fn rows_from_another_device_are_not_queued_or_restamped() {
        let pool = crate::db::test_pool().await;
        let c = customer::create(&pool, acme()).await.unwrap();
        enable(&pool).await.unwrap();
        acknowledge(&pool, &[("customer".into(), c.id.clone(), 1)])
            .await
            .unwrap();

        let mut theirs = {
            let mut conn = pool.acquire().await.unwrap();
            rows::fetch_one(&mut conn, "customer", &c.id)
                .await
                .unwrap()
                .unwrap()
        };
        theirs.insert("name".into(), "Acme (from the laptop)".into());
        theirs.insert("updated_at".into(), "2026-01-02T03:04:05.006Z".into());

        let mut tx = pool.begin().await.unwrap();
        begin_applying(&mut tx).await.unwrap();
        rows::update(&mut tx, "customer", &theirs).await.unwrap();
        finish_applying(tx).await.unwrap();

        assert!(queued(&pool).await.is_empty());
        // Kept exactly, even though it's older than the local row was.
        assert_eq!(updated_at(&pool, &c.id).await, "2026-01-02T03:04:05.006Z");
        let applying: i64 = sqlx::query_scalar("SELECT applying FROM sync_state")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(applying, 0);

        // Local edits after that are queued again.
        customer::update(&pool, &c.id, acme()).await.unwrap();
        assert_eq!(queued(&pool).await.len(), 1);
    }

    #[tokio::test]
    async fn an_abandoned_apply_leaves_nothing_behind() {
        let pool = crate::db::test_pool().await;
        enable(&pool).await.unwrap();
        {
            let mut tx = pool.begin().await.unwrap();
            begin_applying(&mut tx).await.unwrap();
            // dropped without finishing: rolled back
        }
        customer::create(&pool, acme()).await.unwrap();
        assert_eq!(queued(&pool).await.len(), 1);
    }

    #[test]
    fn table_names_from_outside_are_checked() {
        assert!(check_table("task").is_ok());
        assert!(check_table("sync_outbox").is_err());
        assert!(check_table("task; DROP TABLE task").is_err());
    }

    /// Each synced table has its three triggers, so no table is silently
    /// left out of sync.
    #[tokio::test]
    async fn every_table_has_sync_triggers() {
        let pool = crate::db::test_pool().await;
        for t in TABLES {
            for suffix in ["sync_insert", "sync_update", "stamp"] {
                let n: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger' AND name = ? AND tbl_name = ?",
                )
                .bind(format!("{t}_{suffix}"))
                .bind(t)
                .fetch_one(&pool)
                .await
                .unwrap();
                assert_eq!(n, 1, "{t}_{suffix}");
            }
        }
    }
}
