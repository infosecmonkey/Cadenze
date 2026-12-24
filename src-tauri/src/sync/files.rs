//! Minutes PDFs in sync (design section 7). Recordings don't sync.
//!
//! Each `minutes_report` row carries `pdf_sha256`. A round:
//! 1. fills in the hash for reports whose PDF is here but unhashed (a local
//!    change, so the row goes out with it),
//! 2. uploads PDFs not yet uploaded, encrypted, before their rows are sent,
//! 3. after the rows, downloads PDFs that rows point at but aren't here.

use std::path::{Component, Path, PathBuf};

use sqlx::SqlitePool;

use super::client::Api;
use super::crypto::{SyncKey, sha256_hex};
use crate::error::AppResult;

/// What the file step did.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct FileReport {
    pub uploaded: usize,
    pub downloaded: usize,
    /// PDFs another device hasn't uploaded yet (or that are missing everywhere).
    pub waiting: usize,
}

/// A row's path, only if it stays inside the profile folder.
pub fn safe_path(profile: &Path, rel: &str) -> Option<PathBuf> {
    let p = Path::new(rel);
    if rel.is_empty() || !p.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    Some(profile.join(p))
}

/// Steps 1 and 2: before this device's rows are pushed.
pub async fn upload(
    pool: &SqlitePool,
    api: &Api,
    key: &SyncKey,
    profile: &Path,
    out: &mut FileReport,
) -> AppResult<()> {
    let unhashed: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, pdf_path FROM minutes_report WHERE pdf_sha256 IS NULL AND deleted_at IS NULL",
    )
    .fetch_all(pool)
    .await?;
    for (id, rel) in unhashed {
        let Some(path) = safe_path(profile, &rel) else {
            continue;
        };
        let Ok(bytes) = tokio::fs::read(&path).await else {
            continue;
        };
        sqlx::query("UPDATE minutes_report SET pdf_sha256 = ? WHERE id = ?")
            .bind(sha256_hex(&bytes))
            .bind(&id)
            .execute(pool)
            .await?;
    }

    let unsent: Vec<(String, String)> = sqlx::query_as(
        "SELECT pdf_sha256, min(pdf_path) FROM minutes_report
         WHERE pdf_sha256 IS NOT NULL AND deleted_at IS NULL
           AND pdf_sha256 NOT IN (SELECT sha256 FROM sync_files_sent)
         GROUP BY pdf_sha256",
    )
    .fetch_all(pool)
    .await?;
    for (sha, rel) in unsent {
        let Some(path) = safe_path(profile, &rel) else {
            continue;
        };
        let Ok(bytes) = tokio::fs::read(&path).await else {
            continue;
        };
        if sha256_hex(&bytes) != sha {
            // Changed on disk since it was hashed; not this version's file.
            continue;
        }
        api.put_blob(&key.blob_name(&sha), key.seal_file(&sha, &bytes))
            .await?;
        sqlx::query("INSERT OR IGNORE INTO sync_files_sent (sha256) VALUES (?)")
            .bind(&sha)
            .execute(pool)
            .await?;
        out.uploaded += 1;
    }
    Ok(())
}

/// Step 3: after other devices' rows are applied.
pub async fn download(
    pool: &SqlitePool,
    api: &Api,
    key: &SyncKey,
    profile: &Path,
    out: &mut FileReport,
) -> AppResult<()> {
    let wanted: Vec<(String, String)> = sqlx::query_as(
        "SELECT pdf_sha256, pdf_path FROM minutes_report
         WHERE pdf_sha256 IS NOT NULL AND deleted_at IS NULL",
    )
    .fetch_all(pool)
    .await?;
    for (sha, rel) in wanted {
        let Some(path) = safe_path(profile, &rel) else {
            continue;
        };
        if tokio::fs::try_exists(&path).await.unwrap_or(false) {
            continue;
        }
        let Some(blob) = api.get_blob(&key.blob_name(&sha)).await? else {
            out.waiting += 1;
            continue;
        };
        let bytes = key.open_file(&sha, &blob)?;
        if let Some(dir) = path.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        let tmp = path.with_extension("sync-partial");
        tokio::fs::write(&tmp, &bytes).await?;
        tokio::fs::rename(&tmp, &path).await?;
        // Already on the server: no need to upload it from here.
        sqlx::query("INSERT OR IGNORE INTO sync_files_sent (sha256) VALUES (?)")
            .bind(&sha)
            .execute(pool)
            .await?;
        out.downloaded += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_from_rows_stay_inside_the_profile() {
        let p = Path::new("/profile");
        assert_eq!(
            safe_path(p, "media/reports/a.pdf"),
            Some(PathBuf::from("/profile/media/reports/a.pdf"))
        );
        assert_eq!(safe_path(p, "../escape.pdf"), None);
        assert_eq!(safe_path(p, "media/../../x"), None);
        assert_eq!(safe_path(p, "/etc/passwd"), None);
        assert_eq!(safe_path(p, ""), None);
    }
}
