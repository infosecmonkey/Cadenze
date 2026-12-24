//! Sync as the app runs it: this device's credentials in the system keychain,
//! a round every minute in the background (and on demand), and a status for
//! the screens. The rounds themselves are in [`super::engine`].

use std::path::Path;
use std::sync::Mutex as StdMutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use serde::Serialize;
use sqlx::SqlitePool;
use tokio::sync::{Mutex, Notify};

use super::client::Api;
use super::crypto::SyncKey;
use super::engine::{self, Report};
use super::{Credentials, SyncState};
use crate::error::{AppError, AppResult};
use crate::settings;

/// How often a round runs while the app is open.
pub const INTERVAL: Duration = Duration::from_secs(60);

const TOKEN_ACCOUNT: &str = "sync:token";
const KEY_ACCOUNT: &str = "sync:key";

/// Where the device token and sync key are kept.
pub trait Vault: Send + Sync {
    fn get(&self, account: &str) -> AppResult<Option<String>>;
    /// An empty secret deletes it.
    fn set(&self, account: &str, secret: &str) -> AppResult<()>;
}

/// The system keychain (macOS Keychain, Windows Credential Manager, Secret Service).
pub struct Keychain;

impl Vault for Keychain {
    fn get(&self, account: &str) -> AppResult<Option<String>> {
        settings::keychain_get(account)
    }
    fn set(&self, account: &str, secret: &str) -> AppResult<()> {
        settings::keychain_set(account, secret)
    }
}

/// Memory only: tests and the e2e bridge.
#[derive(Default)]
pub struct MemoryVault(StdMutex<std::collections::HashMap<String, String>>);

impl Vault for MemoryVault {
    fn get(&self, account: &str) -> AppResult<Option<String>> {
        Ok(self.0.lock().expect("vault").get(account).cloned())
    }
    fn set(&self, account: &str, secret: &str) -> AppResult<()> {
        let mut m = self.0.lock().expect("vault");
        if secret.is_empty() {
            m.remove(account);
        } else {
            m.insert(account.into(), secret.into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    #[serde(flatten)]
    pub state: SyncState,
    /// A round is running now.
    pub running: bool,
    /// Goes up each time a round writes other devices' changes here, so open
    /// screens know to reload.
    pub changes: u64,
    /// The last round's outcome since the app started.
    pub last_report: Option<Report>,
    /// Live customers on this device (joining merges them with the server's).
    pub local_customers: i64,
}

pub struct Service {
    vault: Box<dyn Vault>,
    round: Mutex<()>,
    wake: Notify,
    running: AtomicBool,
    changes: AtomicU64,
    last_report: StdMutex<Option<Report>>,
    creds: StdMutex<Option<(String, SyncKey)>>,
}

impl Service {
    pub fn new(vault: Box<dyn Vault>) -> Self {
        Self {
            vault,
            round: Mutex::new(()),
            wake: Notify::new(),
            running: AtomicBool::new(false),
            changes: AtomicU64::new(0),
            last_report: StdMutex::new(None),
            creds: StdMutex::new(None),
        }
    }

    pub fn keychain() -> Self {
        Self::new(Box::new(Keychain))
    }

    pub async fn status(&self, pool: &SqlitePool) -> AppResult<Status> {
        let local_customers =
            sqlx::query_scalar("SELECT COUNT(*) FROM customer WHERE deleted_at IS NULL")
                .fetch_one(pool)
                .await?;
        Ok(Status {
            state: super::state(pool).await?,
            running: self.running.load(Ordering::Relaxed),
            changes: self.changes.load(Ordering::Relaxed),
            last_report: self.last_report.lock().expect("report").clone(),
            local_customers,
        })
    }

    fn keep(&self, creds: &Credentials) -> AppResult<()> {
        self.vault.set(TOKEN_ACCOUNT, &creds.token)?;
        self.vault.set(KEY_ACCOUNT, &creds.key.to_secret())?;
        *self.creds.lock().expect("creds") = Some((creds.token.clone(), creds.key.clone()));
        Ok(())
    }

    fn credentials(&self) -> AppResult<(String, SyncKey)> {
        if let Some(c) = self.creds.lock().expect("creds").clone() {
            return Ok(c);
        }
        let missing = || {
            AppError::Validation(
                "This Mac's sync sign-in is missing from the Keychain. Turn sync off and join again.".into(),
            )
        };
        let token = self.vault.get(TOKEN_ACCOUNT)?.ok_or_else(missing)?;
        let key = SyncKey::from_secret(&self.vault.get(KEY_ACCOUNT)?.ok_or_else(missing)?)?;
        *self.creds.lock().expect("creds") = Some((token.clone(), key.clone()));
        Ok((token, key))
    }

    /// The first device. Returns the pairing phrase for the others.
    pub async fn set_up(&self, pool: &SqlitePool, server: &str, code: &str) -> AppResult<String> {
        self.ensure_off(pool).await?;
        let creds = super::set_up(pool, server, code).await?;
        self.after_joining(pool, &creds).await?;
        Ok(creds.key.to_phrase())
    }

    pub async fn join(
        &self,
        pool: &SqlitePool,
        server: &str,
        code: &str,
        phrase: &str,
    ) -> AppResult<()> {
        self.ensure_off(pool).await?;
        let creds = super::join(pool, server, code, phrase).await?;
        self.after_joining(pool, &creds).await
    }

    async fn ensure_off(&self, pool: &SqlitePool) -> AppResult<()> {
        if super::state(pool).await?.enabled {
            return Err(AppError::Conflict("Sync is already on for this Mac".into()));
        }
        Ok(())
    }

    async fn after_joining(&self, pool: &SqlitePool, creds: &Credentials) -> AppResult<()> {
        if let Err(e) = self.keep(creds) {
            // Without the keychain the device can't sync; don't leave it half on.
            super::disable(pool).await?;
            return Err(e);
        }
        self.nudge();
        Ok(())
    }

    /// Turns sync off here and forgets the sign-in. Local data stays.
    pub async fn turn_off(&self, pool: &SqlitePool) -> AppResult<()> {
        let _round = self.round.lock().await;
        super::disable(pool).await?;
        *self.creds.lock().expect("creds") = None;
        self.vault.set(TOKEN_ACCOUNT, "")?;
        self.vault.set(KEY_ACCOUNT, "")?;
        Ok(())
    }

    /// The pairing phrase again, for adding another device.
    pub fn phrase(&self) -> AppResult<String> {
        Ok(self.credentials()?.1.to_phrase())
    }

    /// Runs a round now, unless sync is off. One round at a time.
    /// `profile` is the folder minutes PDFs live under; `None` syncs rows only.
    pub async fn sync_now(
        &self,
        pool: &SqlitePool,
        profile: Option<&Path>,
    ) -> AppResult<Option<Report>> {
        let _round = self.round.lock().await;
        let state = super::state(pool).await?;
        if !state.enabled {
            return Ok(None);
        }
        self.running.store(true, Ordering::Relaxed);
        let outcome = async {
            let (token, key) = self.credentials()?;
            let server = state
                .server_url
                .ok_or_else(|| AppError::Validation("No sync server is set".into()))?;
            engine::run(pool, &Api::new(&server, &token)?, &key, profile).await
        }
        .await;
        self.running.store(false, Ordering::Relaxed);
        if let Err(e) = &outcome {
            // engine::run records its own errors; this covers the ones before it.
            sqlx::query("UPDATE sync_state SET last_error = ? WHERE id = 1")
                .bind(e.to_string())
                .execute(pool)
                .await?;
        }
        let report = outcome?;
        if report.applied > 0 || !report.rekeyed.is_empty() || report.files.downloaded > 0 {
            self.changes.fetch_add(1, Ordering::Relaxed);
        }
        *self.last_report.lock().expect("report") = Some(report.clone());
        Ok(Some(report))
    }

    /// Asks the background loop for a round soon (after a meeting stops, say).
    pub fn nudge(&self) {
        self.wake.notify_one();
    }

    /// The background loop: a round shortly after launch, then every
    /// [`INTERVAL`] or when nudged. Errors are kept in `sync_state`.
    pub async fn run_forever(&self, pool: SqlitePool, profile: std::path::PathBuf) {
        tokio::time::sleep(Duration::from_secs(3)).await;
        loop {
            if let Err(e) = self.sync_now(&pool, Some(&profile)).await {
                eprintln!("sync: {e}");
            }
            tokio::select! {
                () = tokio::time::sleep(INTERVAL) => {}
                () = self.wake.notified() => {}
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct HeldRow {
    pub table: String,
    pub row_id: String,
    pub reason: String,
    pub held_at: String,
    /// A name, title or key from the row, to recognise it by.
    pub label: Option<String>,
}

/// Rows from other devices that couldn't be applied yet.
pub async fn held(pool: &SqlitePool) -> AppResult<Vec<HeldRow>> {
    Ok(sqlx::query_as(
        "SELECT tbl AS \"table\", row_id, reason, held_at,
                coalesce(json_extract(row_json, '$.name'), json_extract(row_json, '$.full_name'),
                         json_extract(row_json, '$.task_key') || ' ' || json_extract(row_json, '$.title'),
                         json_extract(row_json, '$.title'), json_extract(row_json, '$.email')) AS label
         FROM sync_held ORDER BY held_at",
    )
    .fetch_all(pool)
    .await?)
}

/// Gives up on a held row: this device won't have it (the device it came
/// from keeps it).
pub async fn discard_held(pool: &SqlitePool, table: &str, row_id: &str) -> AppResult<()> {
    sqlx::query("DELETE FROM sync_held WHERE tbl = ? AND row_id = ?")
        .bind(table)
        .bind(row_id)
        .execute(pool)
        .await?;
    Ok(())
}
