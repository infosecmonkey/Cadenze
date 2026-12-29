use std::path::Path;
use std::time::Duration;

use sqlx::SqlitePool;
use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};

use crate::error::AppResult;

pub static MIGRATOR: Migrator = sqlx::migrate!();

/// The database file inside a profile folder.
pub const DB_FILE: &str = "cadenze.db";

/// The newest migration this build knows; written into backups and bundles
/// so a newer file is never loaded into an older app.
pub fn schema_version() -> i64 {
    MIGRATOR.iter().map(|m| m.version).max().unwrap_or(0)
}

/// Opens (creating if needed) the profile database and applies pending migrations.
pub async fn open(path: &Path) -> AppResult<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await?;
    MIGRATOR.run(&pool).await?;
    crate::sync::recover(&pool).await?;
    Ok(pool)
}

/// A migrated in-memory database. A single connection that never expires, since
/// every in-memory connection is its own database.
#[cfg(test)]
pub async fn test_pool() -> SqlitePool {
    use std::str::FromStr;
    let options = SqliteConnectOptions::from_str("sqlite::memory:")
        .unwrap()
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .idle_timeout(None)
        .max_lifetime(None)
        .connect_with(options)
        .await
        .unwrap();
    MIGRATOR.run(&pool).await.unwrap();
    pool
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED_TABLES: &[&str] = &[
        "action_item_send",
        "contact",
        "customer",
        "decision",
        "decision_contact",
        "decision_task",
        "distribution",
        "meeting",
        "meeting_series",
        "minutes_report",
        "note",
        "roll_call",
        "series_contact",
        "series_distribution",
        "task",
        "task_assignee",
        "task_step",
        "task_team",
        "task_update",
        "team",
        "team_member",
    ];

    async fn tables(pool: &SqlitePool) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT name FROM sqlite_master WHERE type = 'table'
             AND name NOT LIKE 'sqlite_%' AND name <> '_sqlx_migrations'
             AND name NOT IN ('sync_state', 'sync_outbox', 'sync_held', 'meeting_here', 'sync_files_sent')
             AND name NOT LIKE 'search_%' ORDER BY name",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn migrations_create_expected_tables() {
        let pool = test_pool().await;
        assert_eq!(tables(&pool).await, EXPECTED_TABLES);
    }

    #[tokio::test]
    async fn every_table_has_sync_columns() {
        let pool = test_pool().await;
        for table in tables(&pool).await {
            let cols: Vec<String> = sqlx::query_scalar("SELECT name FROM pragma_table_info(?)")
                .bind(&table)
                .fetch_all(&pool)
                .await
                .unwrap();
            for required in ["id", "created_at", "updated_at", "deleted_at"] {
                assert!(
                    cols.iter().any(|c| c == required),
                    "{table} is missing {required}"
                );
            }
        }
    }

    #[tokio::test]
    async fn open_creates_file_and_is_idempotent() {
        let dir = std::env::temp_dir().join(format!("cadenze-test-{}", crate::util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.db");
        open(&path).await.unwrap().close().await;
        let pool = open(&path).await.unwrap();
        assert_eq!(tables(&pool).await, EXPECTED_TABLES);
        pool.close().await;
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Upgrading a database with data across the contact table rebuild (0004)
    /// keeps every row and every link, and leaves foreign keys enforced.
    #[tokio::test]
    async fn upgrade_from_v3_keeps_data_and_foreign_keys() {
        use sqlx::migrate::Migrator;
        let dir = std::env::temp_dir().join(format!("cadenze-up-{}", crate::util::new_id()));
        let migrations = dir.join("migrations");
        std::fs::create_dir_all(&migrations).unwrap();
        for (name, sql) in [
            (
                "0001_foundation.sql",
                include_str!("../migrations/0001_foundation.sql"),
            ),
            (
                "0002_meeting_workspace.sql",
                include_str!("../migrations/0002_meeting_workspace.sql"),
            ),
            (
                "0003_reports.sql",
                include_str!("../migrations/0003_reports.sql"),
            ),
        ] {
            std::fs::write(migrations.join(name), sql).unwrap();
        }
        let options = SqliteConnectOptions::new()
            .filename(dir.join("up.db"))
            .create_if_missing(true)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();
        Migrator::new(migrations.as_path())
            .await
            .unwrap()
            .run(&pool)
            .await
            .unwrap();

        for sql in [
            "INSERT INTO customer VALUES ('c1','Acme Logistics','ACME','','t','t',NULL)",
            "INSERT INTO contact VALUES ('k1','c1','Fortinet','Fortinet','Sam Rivera','','sam@f.example','','','t','t',NULL)",
            "INSERT INTO meeting_series VALUES ('s1','c1','QBR','Quarterly','','','t','t',NULL)",
            "INSERT INTO series_contact VALUES ('sc1','s1','k1','Stakeholder','t','t',NULL)",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(&pool)
                .await
                .unwrap();
        }

        MIGRATOR.run(&pool).await.unwrap();

        let (name, customer, team): (String, Option<String>, String) =
            sqlx::query_as("SELECT full_name, customer_id, team FROM contact WHERE id = 'k1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        // 0013 renamed the "Fortinet" team to "Internal".
        assert_eq!(
            (name.as_str(), customer.as_deref(), team.as_str()),
            ("Sam Rivera", Some("c1"), "Internal")
        );
        let linked: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM series_contact sc JOIN contact k ON k.id = sc.contact_id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(linked, 1);
        let violations: Vec<(String,)> =
            sqlx::query_as("SELECT \"table\" FROM pragma_foreign_key_check")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert!(violations.is_empty(), "{violations:?}");
        let fk_on: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(fk_on, 1);
        // Shared contacts are now allowed, but not on the Customer team.
        sqlx::query(
            "INSERT INTO contact (id, customer_id, team, full_name, created_at, updated_at)
             VALUES ('k2', NULL, 'Internal', 'Account Manager', 't', 't')",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            sqlx::query(
                "INSERT INTO contact (id, customer_id, team, full_name, created_at, updated_at)
                 VALUES ('k3', NULL, 'Customer', 'Nope', 't', 't')",
            )
            .execute(&pool)
            .await
            .is_err()
        );
        pool.close().await;
        std::fs::remove_dir_all(dir).unwrap();
    }
}
