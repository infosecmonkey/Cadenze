//! Talking to a `cadenze-sync` server (sync-server/ in this repository).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeIn {
    pub client_change_id: String,
    pub table: String,
    pub row_id: String,
    pub nonce: String,
    pub ciphertext: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChangeOut {
    pub seq: i64,
    pub device_id: String,
    pub table: String,
    pub row_id: String,
    pub schema: i64,
    pub nonce: String,
    pub ciphertext: String,
}

#[derive(Debug, Deserialize)]
pub struct Pulled {
    pub changes: Vec<ChangeOut>,
    pub next_since: i64,
    pub more: bool,
}

#[derive(Debug, Deserialize)]
pub struct Enrolled {
    pub device_id: String,
    pub device_name: String,
    pub token: String,
}

/// Turns what a person typed into the server's base URL. A bare name gets
/// `https://`; plain `http://` is only allowed to this computer (tests and
/// local tries), never across a network.
pub fn normalize_url(input: &str) -> AppResult<String> {
    let bad = |why: &str| AppError::Validation(format!("Server address: {why}"));
    let s = input.trim().trim_end_matches('/');
    if s.is_empty() {
        return Err(bad(
            "enter the address, e.g. https://sync.your-tailnet.ts.net",
        ));
    }
    let with_scheme = if s.contains("://") {
        s.to_string()
    } else {
        format!("https://{s}")
    };
    let url = reqwest::Url::parse(&with_scheme).map_err(|_| bad("that isn't a valid address"))?;
    let host = url.host_str().unwrap_or_default().to_string();
    let local = matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]" | "::1");
    match url.scheme() {
        "https" => {}
        "http" if local => {}
        "http" => {
            return Err(bad(
                "use https:// (Tailscale gives the server a certificate)",
            ));
        }
        _ => return Err(bad("use https://")),
    }
    if url.path() != "/" && !url.path().is_empty() {
        return Err(bad("leave off any path after the server name"));
    }
    Ok(with_scheme.trim_end_matches('/').to_string())
}

fn http() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| AppError::Validation(format!("Can't start the sync connection: {e}")))
}

fn unreachable(base: &str, e: reqwest::Error) -> AppError {
    AppError::Offline(format!(
        "Can't reach the sync server at {base}. Check that Tailscale is connected. ({e})"
    ))
}

async fn check(base: &str, res: reqwest::Response) -> AppResult<reqwest::Response> {
    let status = res.status();
    if status.is_success() {
        return Ok(res);
    }
    let msg = res
        .json::<Value>()
        .await
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_string))
        .unwrap_or_else(|| status.to_string());
    Err(match status.as_u16() {
        401 => AppError::Validation(format!(
            "The sync server refused this device: {msg}. If it was removed from sync, turn sync off here and join again with a new code."
        )),
        403 => AppError::Validation(format!("The sync server refused this device: {msg}")),
        // `tailscale serve` answers 502 while the service is down.
        502..=504 => AppError::Offline(format!(
            "The sync server at {base} isn't answering right now"
        )),
        409 => AppError::Conflict(msg),
        _ => AppError::Validation(format!("The sync server at {base} said: {msg}")),
    })
}

/// Trades a one-time code from `cadenze-sync add-device` for a token.
pub async fn enroll(base: &str, code: &str) -> AppResult<Enrolled> {
    let res = http()?
        .post(format!("{base}/v1/devices/enroll"))
        .json(&json!({ "code": code }))
        .send()
        .await
        .map_err(|e| unreachable(base, e))?;
    check(base, res)
        .await?
        .json()
        .await
        .map_err(|e| unreachable(base, e))
}

/// An enrolled device's connection to its server.
#[derive(Clone)]
pub struct Api {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl Api {
    pub fn new(base: &str, token: &str) -> AppResult<Self> {
        Ok(Self {
            http: http()?,
            base: normalize_url(base)?,
            token: token.to_string(),
        })
    }

    pub async fn push(&self, schema: i64, changes: &[ChangeIn]) -> AppResult<()> {
        let res = self
            .http
            .post(format!("{}/v1/changes", self.base))
            .bearer_auth(&self.token)
            .json(&json!({ "schema": schema, "changes": changes }))
            .send()
            .await
            .map_err(|e| unreachable(&self.base, e))?;
        check(&self.base, res).await?;
        Ok(())
    }

    pub async fn pull(&self, since: i64, limit: usize, own: bool) -> AppResult<Pulled> {
        let res = self
            .http
            .get(format!(
                "{}/v1/changes?since={since}&limit={limit}&own={own}",
                self.base
            ))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| unreachable(&self.base, e))?;
        check(&self.base, res)
            .await?
            .json()
            .await
            .map_err(|e| unreachable(&self.base, e))
    }

    pub async fn put_blob(&self, sha256: &str, bytes: Vec<u8>) -> AppResult<()> {
        let res = self
            .http
            .put(format!("{}/v1/blobs/{sha256}", self.base))
            .bearer_auth(&self.token)
            .body(bytes)
            .send()
            .await
            .map_err(|e| unreachable(&self.base, e))?;
        check(&self.base, res).await?;
        Ok(())
    }

    /// A stored file, or `None` if the server doesn't have it (yet).
    pub async fn get_blob(&self, name: &str) -> AppResult<Option<Vec<u8>>> {
        let res = self
            .http
            .get(format!("{}/v1/blobs/{name}", self.base))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| unreachable(&self.base, e))?;
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(
            check(&self.base, res)
                .await?
                .bytes()
                .await
                .map_err(|e| unreachable(&self.base, e))?
                .to_vec(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_get_https_and_http_stays_local() {
        assert_eq!(
            normalize_url("sync.tail1234.ts.net").unwrap(),
            "https://sync.tail1234.ts.net"
        );
        assert_eq!(
            normalize_url(" https://sync.tail1234.ts.net/ ").unwrap(),
            "https://sync.tail1234.ts.net"
        );
        assert_eq!(
            normalize_url("http://127.0.0.1:8787").unwrap(),
            "http://127.0.0.1:8787"
        );
        assert!(normalize_url("http://sync.tail1234.ts.net").is_err());
        assert!(normalize_url("ftp://x").is_err());
        assert!(normalize_url("https://sync.example/v1").is_err());
        assert!(normalize_url("").is_err());
    }
}
