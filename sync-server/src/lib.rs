//! cadenze-sync: the server side of syncing Cadenze between your own devices.
//!
//! It is a mailbox, not a database: devices push encrypted row changes, the
//! server numbers them in order, and other devices pull them. It can't read
//! any of it. Files (minutes PDFs) are stored the same way, by hash.
//! See docs/design/sync.md in the Cadenze repository.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequestParts, Path as UrlPath, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};

pub static MIGRATOR: Migrator = sqlx::migrate!();

/// Most changes accepted in one push, and returned in one pull.
pub const MAX_BATCH: usize = 500;
/// Largest encrypted row accepted (base64 text).
pub const MAX_CIPHERTEXT: usize = 2 * 1024 * 1024;
/// Largest encrypted file accepted.
pub const MAX_BLOB: usize = 64 * 1024 * 1024;
/// How long an enrolment code from `add-device` stays valid.
pub const ENROLL_HOURS: i64 = 24;
/// Header `tailscale serve` adds with the caller's Tailscale login.
pub const TAILSCALE_LOGIN: &str = "tailscale-user-login";

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub blobs: PathBuf,
}

pub fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("system random source");
    b
}

/// Opens (creating if needed) the data folder: `sync.db` and `blobs/`.
pub async fn open(data: &Path) -> Result<AppState, String> {
    std::fs::create_dir_all(data.join("blobs"))
        .map_err(|e| format!("Can't create {}: {e}", data.display()))?;
    let options = SqliteConnectOptions::new()
        .filename(data.join("sync.db"))
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await
        .map_err(|e| format!("Can't open the database: {e}"))?;
    MIGRATOR
        .run(&pool)
        .await
        .map_err(|e| format!("Can't update the database: {e}"))?;
    Ok(AppState {
        pool,
        blobs: data.join("blobs"),
    })
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/v1/health", get(health))
        .route("/v1/devices/enroll", post(enroll))
        .route("/v1/changes", get(pull).post(push))
        .route(
            "/v1/blobs/{sha}",
            put(put_blob)
                .get(get_blob)
                .layer(DefaultBodyLimit::max(MAX_BLOB)),
        )
        // Pushes are capped by MAX_BATCH x MAX_CIPHERTEXT checks below; this
        // stops anything far larger before it is read.
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .with_state(state)
}

// ---------- errors ----------

#[derive(Debug)]
pub struct ApiError(StatusCode, String);

impl ApiError {
    fn bad(msg: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, msg.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        eprintln!("database error: {e}");
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Server database error".into(),
        )
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        eprintln!("file error: {e}");
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Server file error".into(),
        )
    }
}

type ApiResult<T> = Result<T, ApiError>;

// ---------- devices and auth ----------

/// The device making an authenticated request.
pub struct Device {
    pub id: String,
}

fn tailscale_login(headers: &HeaderMap) -> Option<String> {
    headers
        .get(TAILSCALE_LOGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

impl FromRequestParts<AppState> for Device {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let denied = || ApiError(StatusCode::UNAUTHORIZED, "Not signed in".into());
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(denied)?;
        let row: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT id, tailscale_login, revoked_at FROM devices WHERE token_hash = ?",
        )
        .bind(sha256_hex(token.trim().as_bytes()))
        .fetch_optional(&state.pool)
        .await?;
        let Some((id, enrolled_login, revoked)) = row else {
            return Err(denied());
        };
        if revoked.is_some() {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "This device was removed from sync".into(),
            ));
        }
        // Through `tailscale serve`, the caller's login must be the one that
        // enrolled this device: a copied token alone isn't enough.
        if let (Some(enrolled), Some(now)) = (&enrolled_login, tailscale_login(&parts.headers))
            && *enrolled != now
        {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "This device's token belongs to another Tailscale user".into(),
            ));
        }
        sqlx::query("UPDATE devices SET last_seen_at = ? WHERE id = ?")
            .bind(now())
            .bind(&id)
            .execute(&state.pool)
            .await?;
        Ok(Device { id })
    }
}

/// Normalizes an enrolment code: case and separators don't matter.
fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Creates a one-time enrolment code for a device called `name`.
/// Returns the code to type into the app, e.g. `K7QM-2XPA-9DWF`.
pub async fn add_device(pool: &SqlitePool, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 80 {
        return Err("Give the device a name (up to 80 characters)".into());
    }
    // No 0/O or 1/I/L, so it can be read aloud and typed.
    const ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
    let raw: String = random_bytes::<12>()
        .iter()
        .map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char)
        .collect();
    let expires = Utc::now() + chrono::Duration::hours(ENROLL_HOURS);
    sqlx::query(
        "INSERT INTO enrollments (code_hash, name, created_at, expires_at) VALUES (?, ?, ?, ?)",
    )
    .bind(sha256_hex(raw.as_bytes()))
    .bind(name)
    .bind(now())
    .bind(expires.to_rfc3339_opts(SecondsFormat::Millis, true))
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(format!("{}-{}-{}", &raw[..4], &raw[4..8], &raw[8..]))
}

#[derive(Deserialize)]
struct EnrollRequest {
    code: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Enrolled {
    pub device_id: String,
    pub device_name: String,
    pub token: String,
}

async fn enroll(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<EnrollRequest>,
) -> ApiResult<Json<Enrolled>> {
    let code_hash = sha256_hex(normalize_code(&req.code).as_bytes());
    let mut tx = state.pool.begin().await?;
    let found: Option<(String, String)> =
        sqlx::query_as("DELETE FROM enrollments WHERE code_hash = ? RETURNING name, expires_at")
            .bind(&code_hash)
            .fetch_optional(&mut *tx)
            .await?;
    let invalid = || {
        ApiError(
            StatusCode::UNAUTHORIZED,
            "That code isn't valid. Make a new one with cadenze-sync add-device.".into(),
        )
    };
    let Some((name, expires_at)) = found else {
        return Err(invalid());
    };
    if expires_at < now() {
        tx.commit().await?; // the expired code is used up either way
        return Err(invalid());
    }
    let token = format!("cz_{}", hex::encode(random_bytes::<32>()));
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO devices (id, name, token_hash, tailscale_login, created_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&name)
    .bind(sha256_hex(token.as_bytes()))
    .bind(tailscale_login(&headers))
    .bind(now())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(Enrolled {
        device_id: id,
        device_name: name,
        token,
    }))
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub last_seen_at: Option<String>,
    pub acked_seq: i64,
    pub revoked_at: Option<String>,
}

pub async fn list_devices(pool: &SqlitePool) -> Result<Vec<DeviceInfo>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, created_at, last_seen_at, acked_seq, revoked_at FROM devices ORDER BY created_at",
    )
    .fetch_all(pool)
    .await
}

/// Revokes a device by id, or by name when exactly one live device has it.
/// Returns the revoked device's name.
pub async fn revoke(pool: &SqlitePool, which: &str) -> Result<String, String> {
    let live: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, name FROM devices WHERE revoked_at IS NULL AND (id = ?1 OR name = ?1)",
    )
    .bind(which)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?;
    match live.as_slice() {
        [] => Err(format!("No active device called {which}")),
        [(id, name)] => {
            sqlx::query("UPDATE devices SET revoked_at = ? WHERE id = ?")
                .bind(now())
                .bind(id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
            Ok(name.clone())
        }
        _ => Err(format!(
            "More than one device is called {which}; use its id (see `devices`)"
        )),
    }
}

// ---------- changes ----------

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChangeIn {
    pub client_change_id: String,
    pub table: String,
    pub row_id: String,
    pub nonce: String,
    pub ciphertext: String,
}

#[derive(Debug, Deserialize)]
struct PushRequest {
    schema: i64,
    changes: Vec<ChangeIn>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Accepted {
    pub client_change_id: String,
    pub seq: i64,
}

fn is_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn is_table(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_lowercase() || c == '_')
}

fn is_base64(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_'))
}

fn check_change(c: &ChangeIn) -> ApiResult<()> {
    if !is_id(&c.client_change_id) || !is_id(&c.row_id) {
        return Err(ApiError::bad("Change and row ids must be UUIDs"));
    }
    if !is_table(&c.table) {
        return Err(ApiError::bad("Bad table name"));
    }
    if !is_base64(&c.nonce, 64) || !is_base64(&c.ciphertext, MAX_CIPHERTEXT) {
        return Err(ApiError::bad(
            "Nonce and ciphertext must be base64, within size limits",
        ));
    }
    Ok(())
}

async fn push(
    State(state): State<AppState>,
    device: Device,
    Json(req): Json<PushRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    if req.changes.len() > MAX_BATCH {
        return Err(ApiError::bad(format!(
            "At most {MAX_BATCH} changes per push"
        )));
    }
    if !(1..=100_000).contains(&req.schema) {
        return Err(ApiError::bad("Bad schema version"));
    }
    for c in &req.changes {
        check_change(c)?;
    }
    let received = now();
    let mut tx = state.pool.begin().await?;
    let mut accepted = Vec::with_capacity(req.changes.len());
    for c in &req.changes {
        sqlx::query(
            "INSERT INTO changes (device_id, client_change_id, tbl, row_id, schema, nonce, ciphertext, received_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (client_change_id) DO NOTHING",
        )
        .bind(&device.id)
        .bind(&c.client_change_id)
        .bind(&c.table)
        .bind(&c.row_id)
        .bind(req.schema)
        .bind(&c.nonce)
        .bind(&c.ciphertext)
        .bind(&received)
        .execute(&mut *tx)
        .await?;
        // A retry of a change already stored gets its original number back.
        // Another device's change id is never revealed.
        let seq: Option<i64> = sqlx::query_scalar(
            "SELECT seq FROM changes WHERE client_change_id = ? AND device_id = ?",
        )
        .bind(&c.client_change_id)
        .bind(&device.id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(seq) = seq else {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "Change id already used".into(),
            ));
        };
        accepted.push(Accepted {
            client_change_id: c.client_change_id.clone(),
            seq,
        });
    }
    tx.commit().await?;
    Ok(Json(json!({ "accepted": accepted })))
}

#[derive(Debug, Deserialize)]
struct PullQuery {
    #[serde(default)]
    since: i64,
    limit: Option<usize>,
    /// Include this device's own changes too (after a restore from backup).
    #[serde(default)]
    own: bool,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, sqlx::FromRow)]
pub struct ChangeOut {
    pub seq: i64,
    pub device_id: String,
    pub table: String,
    pub row_id: String,
    pub schema: i64,
    pub nonce: String,
    pub ciphertext: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PullResponse {
    /// Other devices' changes after `since`, in order.
    pub changes: Vec<ChangeOut>,
    /// Pass as `since` next time: the last change number looked at, which
    /// can be past the last one returned (this device's own are left out).
    pub next_since: i64,
    pub more: bool,
}

async fn pull(
    State(state): State<AppState>,
    device: Device,
    Query(q): Query<PullQuery>,
) -> ApiResult<Json<PullResponse>> {
    let since = q.since.max(0);
    let limit = q.limit.unwrap_or(MAX_BATCH).clamp(1, MAX_BATCH);
    // Asking for changes after `since` means everything up to it is applied.
    sqlx::query("UPDATE devices SET acked_seq = max(acked_seq, ?) WHERE id = ?")
        .bind(since)
        .bind(&device.id)
        .execute(&state.pool)
        .await?;
    let mut rows: Vec<ChangeOut> = sqlx::query_as(
        "SELECT seq, device_id, tbl AS \"table\", row_id, schema, nonce, ciphertext FROM changes
         WHERE seq > ? ORDER BY seq LIMIT ?",
    )
    .bind(since)
    .bind(limit as i64 + 1)
    .fetch_all(&state.pool)
    .await?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next_since = rows.last().map_or(since, |r| r.seq);
    let changes = rows
        .into_iter()
        .filter(|r| q.own || r.device_id != device.id)
        .collect();
    Ok(Json(PullResponse {
        changes,
        next_since,
        more,
    }))
}

/// Drops changes that a later change to the same row replaces, as long as
/// every active device has already pulled past both. The newest change of
/// each row is always kept, so a new device still gets everything.
/// Returns how many were dropped.
pub async fn compact(pool: &SqlitePool) -> Result<u64, sqlx::Error> {
    let floor: Option<i64> =
        sqlx::query_scalar("SELECT min(acked_seq) FROM devices WHERE revoked_at IS NULL")
            .fetch_one(pool)
            .await?;
    let Some(floor) = floor else { return Ok(0) };
    Ok(sqlx::query(
        "DELETE FROM changes WHERE seq <= ?1 AND EXISTS (
            SELECT 1 FROM changes later
            WHERE later.tbl = changes.tbl AND later.row_id = changes.row_id
              AND later.seq > changes.seq AND later.seq <= ?1)",
    )
    .bind(floor)
    .execute(pool)
    .await?
    .rows_affected())
}

// ---------- blobs ----------

fn check_sha(sha: &str) -> ApiResult<()> {
    if sha.len() == 64
        && sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(())
    } else {
        Err(ApiError::bad("Blob names are lowercase SHA-256 hex"))
    }
}

/// Stores an encrypted file under the SHA-256 of its plaintext (computed on
/// the device; the server can't check it). Storing one that exists is a no-op.
async fn put_blob(
    State(state): State<AppState>,
    device: Device,
    UrlPath(sha): UrlPath<String>,
    body: Bytes,
) -> ApiResult<StatusCode> {
    check_sha(&sha)?;
    if body.is_empty() {
        return Err(ApiError::bad("Empty file"));
    }
    let path = state.blobs.join(&sha);
    if tokio::fs::try_exists(&path).await? {
        return Ok(StatusCode::OK);
    }
    let tmp = state
        .blobs
        .join(format!(".{sha}.{}", hex::encode(random_bytes::<6>())));
    tokio::fs::write(&tmp, &body).await?;
    tokio::fs::rename(&tmp, &path).await?;
    sqlx::query(
        "INSERT INTO blobs (sha256, size, device_id, created_at) VALUES (?, ?, ?, ?)
         ON CONFLICT (sha256) DO NOTHING",
    )
    .bind(&sha)
    .bind(body.len() as i64)
    .bind(&device.id)
    .bind(now())
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::CREATED)
}

async fn get_blob(
    State(state): State<AppState>,
    _device: Device,
    UrlPath(sha): UrlPath<String>,
) -> ApiResult<Response> {
    check_sha(&sha)?;
    match tokio::fs::read(state.blobs.join(&sha)).await {
        Ok(bytes) => {
            Ok(([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(ApiError(StatusCode::NOT_FOUND, "No such file".into()))
        }
        Err(e) => Err(e.into()),
    }
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "ok": true, "server": "cadenze-sync", "version": env!("CARGO_PKG_VERSION") }))
}

// ---------- listening ----------

/// Serves on an already-bound listener (used by `serve` and by tests).
pub async fn serve_on(listener: tokio::net::TcpListener, state: AppState) -> std::io::Result<()> {
    axum::serve(listener, router(state)).await
}

/// Whether `addr` is safe to listen on without `--public`: this machine
/// only (127.0.0.1, ::1) or a Tailscale address (100.64.0.0/10,
/// fd7a:115c:a1e0::/48).
pub fn private_listen_address(addr: &str) -> bool {
    let host = addr.rsplit_once(':').map_or(addr, |(h, _)| h);
    let host = host.trim_start_matches('[').trim_end_matches(']');
    match IpAddr::from_str(host) {
        Ok(IpAddr::V4(v4)) => {
            let o = v4.octets();
            v4.is_loopback() || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        Ok(IpAddr::V6(v6)) => {
            let s = v6.segments();
            v6.is_loopback() || (s[0] == 0xfd7a && s[1] == 0x115c && s[2] == 0xa1e0)
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests;
