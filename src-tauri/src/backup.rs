//! Backups: a consistent database snapshot (`VACUUM INTO`, never a copy of
//! the live file) plus `media/` and `settings.json`, zipped and written to
//! every target folder. Restoring is staged and applied on the next start,
//! before the database is opened; the replaced files are kept, not deleted.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use chrono::{Local, NaiveDateTime, TimeZone};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::db::{self, DB_FILE};
use crate::error::{AppError, AppResult};
use crate::legacy::LEGACY_DB_FILE;
use crate::settings::Settings;
use crate::util::new_id;

const PREFIX: &str = "Cadenze-backup-";
/// Backups FortiMeeting made; still listed, restorable and pruned.
const LEGACY_PREFIX: &str = "FortiMeeting-backup-";
const KIND: &str = "cadenze-backup";
const LEGACY_KIND: &str = "fortimeeting-backup";
const DEFAULT_DIR: &str = "backups";
const PENDING_DIR: &str = "restore-pending";
const MANIFEST: &str = "manifest.json";

/// Serializes backups so two triggers never write at once.
static LOCK: tauri::async_runtime::Mutex<()> = tauri::async_runtime::Mutex::const_new(());

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub kind: String,
    pub schema_version: i64,
    pub created_at: String,
    pub reason: String,
    pub app_version: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BackupInfo {
    pub path: String,
    pub file_name: String,
    pub target: String,
    /// Local time parsed from the file name, RFC 3339.
    pub created_at: String,
    pub reason: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BackupOutcome {
    pub written: Vec<BackupInfo>,
    /// One message per target that could not be written.
    pub errors: Vec<String>,
}

/// The configured folders, or `<profile>/backups` when none are set, so a
/// safety backup (e.g. before an import) always has somewhere to go.
pub fn targets(profile: &Path, settings: &Settings) -> Vec<PathBuf> {
    let configured: Vec<PathBuf> = settings
        .backup
        .targets
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .map(PathBuf::from)
        .collect();
    if configured.is_empty() {
        vec![profile.join(DEFAULT_DIR)]
    } else {
        configured
    }
}

fn file_name(at: NaiveDateTime, reason: &str) -> String {
    let reason: String = reason
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    format!("{PREFIX}{}-{reason}.zip", at.format("%Y%m%d-%H%M%S"))
}

fn parse_name(name: &str) -> Option<(NaiveDateTime, String)> {
    let rest = name
        .strip_prefix(PREFIX)
        .or_else(|| name.strip_prefix(LEGACY_PREFIX))?
        .strip_suffix(".zip")?;
    let at = NaiveDateTime::parse_from_str(rest.get(..15)?, "%Y%m%d-%H%M%S").ok()?;
    let reason = rest.get(16..).unwrap_or("").to_string();
    Some((at, reason))
}

fn info(path: &Path, target: &Path) -> Option<BackupInfo> {
    let name = path.file_name()?.to_str()?;
    let (at, reason) = parse_name(name)?;
    let created = Local.from_local_datetime(&at).single()?.to_rfc3339();
    Some(BackupInfo {
        path: path.to_string_lossy().into_owned(),
        file_name: name.to_string(),
        target: target.to_string_lossy().into_owned(),
        created_at: created,
        reason,
        size: fs::metadata(path).ok()?.len(),
    })
}

/// Backups in one folder, newest first.
fn in_dir(dir: &Path) -> Vec<BackupInfo> {
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut out: Vec<BackupInfo> = entries
        .flatten()
        .filter_map(|e| info(&e.path(), dir))
        .collect();
    // By time, not name: FortiMeeting's backups sort after Cadenze's by name.
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    out
}

/// Backups across all targets, newest first.
pub fn list(profile: &Path, settings: &Settings) -> Vec<BackupInfo> {
    let mut all: Vec<BackupInfo> = targets(profile, settings)
        .iter()
        .flat_map(|t| in_dir(t))
        .collect();
    all.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    all
}

/// Keeps the newest `keep` backups in the folder (other files are untouched).
pub fn prune(dir: &Path, keep: usize) -> AppResult<()> {
    for old in in_dir(dir).into_iter().skip(keep.max(1)) {
        fs::remove_file(&old.path)?;
    }
    Ok(())
}

/// Whether the schedule calls for a backup: none yet, or the newest is older
/// than the interval. An interval of 0 turns the schedule off.
pub fn due(profile: &Path, settings: &Settings, now: NaiveDateTime) -> bool {
    let hours = settings.backup.every_hours;
    if hours == 0 {
        return false;
    }
    let newest = targets(profile, settings)
        .iter()
        .flat_map(|t| in_dir(t))
        .filter_map(|b| parse_name(&b.file_name).map(|(at, _)| at))
        .max();
    match newest {
        None => true,
        Some(at) => now - at >= chrono::Duration::hours(hours.into()),
    }
}

fn add_dir(
    zip: &mut ZipWriter<File>,
    root: &Path,
    dir: &Path,
    opts: SimpleFileOptions,
) -> AppResult<()> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            add_dir(zip, root, &path, opts)?;
        } else {
            let rel = path.strip_prefix(root).expect("under root");
            let name = rel.to_string_lossy().replace('\\', "/");
            zip.start_file(name, opts).map_err(zip_error)?;
            zip.write_all(&fs::read(&path)?)?;
        }
    }
    Ok(())
}

pub(crate) fn zip_error(e: zip::result::ZipError) -> AppError {
    AppError::Io(std::io::Error::other(e.to_string()))
}

/// Writes one backup to every target. Fails only if no target could be written.
pub async fn run(
    pool: &SqlitePool,
    profile: &Path,
    settings: &Settings,
    reason: &str,
) -> AppResult<BackupOutcome> {
    let _guard = LOCK.lock().await;
    let work = profile.join(format!(".backup-{}", new_id()));
    fs::create_dir_all(&work)?;
    let result = build_and_copy(pool, profile, settings, reason, &work).await;
    let _ = fs::remove_dir_all(&work);
    result
}

async fn build_and_copy(
    pool: &SqlitePool,
    profile: &Path,
    settings: &Settings,
    reason: &str,
    work: &Path,
) -> AppResult<BackupOutcome> {
    // A transactionally consistent copy, taken while the app keeps running.
    let snapshot = work.join(DB_FILE);
    sqlx::query("VACUUM INTO ?")
        .bind(snapshot.to_string_lossy().into_owned())
        .execute(pool)
        .await?;

    let now = Local::now();
    let name = file_name(now.naive_local(), reason);
    let archive = work.join(&name);
    {
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let mut zip = ZipWriter::new(File::create(&archive)?);
        let manifest = Manifest {
            kind: KIND.into(),
            schema_version: db::schema_version(),
            created_at: now.to_rfc3339(),
            reason: reason.into(),
            app_version: env!("CARGO_PKG_VERSION").into(),
        };
        zip.start_file(MANIFEST, opts).map_err(zip_error)?;
        zip.write_all(&serde_json::to_vec_pretty(&manifest).expect("serializable"))?;
        zip.start_file(DB_FILE, opts).map_err(zip_error)?;
        zip.write_all(&fs::read(&snapshot)?)?;
        if let Ok(s) = fs::read(profile.join("settings.json")) {
            zip.start_file("settings.json", opts).map_err(zip_error)?;
            zip.write_all(&s)?;
        }
        add_dir(&mut zip, profile, &profile.join("media"), opts)?;
        zip.finish().map_err(zip_error)?;
    }

    let mut out = BackupOutcome {
        written: vec![],
        errors: vec![],
    };
    for target in targets(profile, settings) {
        let attempt = (|| -> AppResult<BackupInfo> {
            fs::create_dir_all(&target)?;
            // Copy under a temporary name, then rename: never a half-written backup.
            let partial = target.join(format!("{name}.partial"));
            fs::copy(&archive, &partial)?;
            let dest = target.join(&name);
            fs::rename(&partial, &dest)?;
            prune(&target, settings.backup.keep as usize)?;
            info(&dest, &target).ok_or_else(|| AppError::Validation("backup not readable".into()))
        })();
        match attempt {
            Ok(i) => out.written.push(i),
            Err(e) => out.errors.push(format!("{}: {e}", target.display())),
        }
    }
    if out.written.is_empty() {
        return Err(AppError::Validation(format!(
            "Backup failed: {}",
            out.errors.join("; ")
        )));
    }
    Ok(out)
}

fn read_manifest(zip: &mut ZipArchive<File>) -> AppResult<Manifest> {
    let mut text = String::new();
    zip.by_name(MANIFEST)
        .map_err(|_| AppError::Validation("This is not a Cadenze backup".into()))?
        .read_to_string(&mut text)?;
    let manifest: Manifest = serde_json::from_str(&text)
        .map_err(|_| AppError::Validation("The backup's manifest is unreadable".into()))?;
    if manifest.kind != KIND && manifest.kind != LEGACY_KIND {
        return Err(AppError::Validation("This is not a Cadenze backup".into()));
    }
    if manifest.schema_version > db::schema_version() {
        return Err(AppError::Validation(
            "This backup is from a newer version of Cadenze; update the app first".into(),
        ));
    }
    Ok(manifest)
}

/// Unpacks a backup next to the profile. It replaces the current data the
/// next time the app starts (see `apply_pending_restore`).
pub fn stage_restore(profile: &Path, backup: &Path) -> AppResult<Manifest> {
    let mut zip = ZipArchive::new(File::open(backup)?).map_err(zip_error)?;
    let manifest = read_manifest(&mut zip)?;
    // FortiMeeting's backups hold the database under its old name.
    let db_name = if zip.by_name(DB_FILE).is_ok() {
        DB_FILE
    } else if zip.by_name(LEGACY_DB_FILE).is_ok() {
        LEGACY_DB_FILE
    } else {
        return Err(AppError::Validation("The backup has no database".into()));
    };
    let pending = profile.join(PENDING_DIR);
    let _ = fs::remove_dir_all(&pending);
    fs::create_dir_all(&pending)?;
    // `extract` rejects entries that would escape the folder.
    zip.extract(&pending).map_err(zip_error)?;
    if db_name != DB_FILE {
        fs::rename(pending.join(db_name), pending.join(DB_FILE))?;
    }
    fs::write(pending.join("ready"), &manifest.created_at)?;
    Ok(manifest)
}

/// Called at startup before the database opens. Swaps in a staged restore,
/// moving the current database and media aside into `replaced-<time>/`.
/// Current settings are kept; the backup's settings are used only if there
/// are none (e.g. restoring on a new machine).
pub fn apply_pending_restore(profile: &Path) -> AppResult<bool> {
    let pending = profile.join(PENDING_DIR);
    if !pending.join("ready").exists() {
        return Ok(false);
    }
    let aside = profile.join(format!("replaced-{}", Local::now().format("%Y%m%d-%H%M%S")));
    fs::create_dir_all(&aside)?;
    for name in [
        DB_FILE.to_string(),
        format!("{DB_FILE}-wal"),
        format!("{DB_FILE}-shm"),
    ] {
        let from = profile.join(&name);
        if from.exists() {
            fs::rename(&from, aside.join(&name))?;
        }
    }
    if profile.join("media").exists() {
        fs::rename(profile.join("media"), aside.join("media"))?;
    }
    fs::rename(pending.join(DB_FILE), profile.join(DB_FILE))?;
    if pending.join("media").exists() {
        fs::rename(pending.join("media"), profile.join("media"))?;
    }
    if !profile.join("settings.json").exists() && pending.join("settings.json").exists() {
        fs::rename(pending.join("settings.json"), profile.join("settings.json"))?;
    }
    fs::remove_dir_all(&pending)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::fixtures;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fm-{name}-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names_round_trip() {
        let at = NaiveDateTime::parse_from_str("2026-10-29 15:30:05", "%Y-%m-%d %H:%M:%S").unwrap();
        let name = file_name(at, "before import");
        assert_eq!(name, "Cadenze-backup-20261029-153005-before-import.zip");
        assert_eq!(parse_name(&name), Some((at, "before-import".into())));
        assert_eq!(parse_name("notes.zip"), None);
    }

    #[test]
    fn schedule_due() {
        let profile = temp("due");
        let mut s = Settings::default();
        let now =
            NaiveDateTime::parse_from_str("2026-10-29 12:00:00", "%Y-%m-%d %H:%M:%S").unwrap();
        assert!(due(&profile, &s, now));
        let dir = profile.join(DEFAULT_DIR);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(file_name(now - chrono::Duration::hours(3), "x")),
            b"z",
        )
        .unwrap();
        assert!(!due(&profile, &s, now));
        assert!(due(&profile, &s, now + chrono::Duration::hours(22)));
        s.backup.every_hours = 0;
        assert!(!due(&profile, &s, now + chrono::Duration::days(9)));
        fs::remove_dir_all(profile).unwrap();
    }

    #[tokio::test]
    async fn backs_up_prunes_and_restores() {
        let profile = temp("profile");
        let other = temp("target");
        let pool = db::open(&profile.join(DB_FILE)).await.unwrap();
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        fs::create_dir_all(profile.join("media/reports/m1")).unwrap();
        fs::write(profile.join("media/reports/m1/v1.pdf"), b"%PDF-1.7 report").unwrap();

        let mut s = Settings::default();
        s.backup.targets = vec![
            profile.join("local").to_string_lossy().into(),
            other.to_string_lossy().into(),
        ];
        s.backup.keep = 2;
        let out = run(&pool, &profile, &s, "manual").await.unwrap();
        assert_eq!(out.written.len(), 2);
        assert!(out.errors.is_empty());

        // The archive holds a consistent DB, the media and a manifest.
        let mut zip = ZipArchive::new(File::open(&out.written[0].path).unwrap()).unwrap();
        let m = read_manifest(&mut zip).unwrap();
        assert_eq!(
            (m.reason.as_str(), m.schema_version),
            ("manual", db::schema_version())
        );
        assert!(zip.by_name("media/reports/m1/v1.pdf").is_ok());

        // Pruning keeps the newest N per folder.
        for (i, reason) in ["a", "b", "c"].iter().enumerate() {
            fs::write(
                other.join(file_name(
                    NaiveDateTime::parse_from_str(
                        &format!("2020-01-0{} 10:00:00", i + 1),
                        "%Y-%m-%d %H:%M:%S",
                    )
                    .unwrap(),
                    reason,
                )),
                b"old",
            )
            .unwrap();
        }
        prune(&other, 2).unwrap();
        let kept: Vec<_> = in_dir(&other).into_iter().map(|b| b.reason).collect();
        assert_eq!(kept, ["manual", "c"]);
        assert_eq!(list(&profile, &s).first().unwrap().reason, "manual");

        // Change the data, then restore the backup over it.
        crate::domain::customer::delete(&pool, &acme.id)
            .await
            .unwrap();
        fs::write(profile.join("media/reports/m1/v1.pdf"), b"changed").unwrap();
        stage_restore(&profile, Path::new(&out.written[0].path)).unwrap();
        pool.close().await;
        assert!(apply_pending_restore(&profile).unwrap());
        assert!(!apply_pending_restore(&profile).unwrap());

        let pool = db::open(&profile.join(DB_FILE)).await.unwrap();
        assert!(crate::domain::customer::get(&pool, &acme.id).await.is_ok());
        assert_eq!(
            fs::read(profile.join("media/reports/m1/v1.pdf")).unwrap(),
            b"%PDF-1.7 report"
        );
        // The replaced data was set aside, not deleted.
        let aside = fs::read_dir(&profile)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("replaced-"));
        assert!(aside.unwrap().path().join(DB_FILE).exists());
        pool.close().await;
        fs::remove_dir_all(profile).unwrap();
        fs::remove_dir_all(other).unwrap();
    }

    /// A backup FortiMeeting wrote: old file prefix, kind and database name.
    #[tokio::test]
    async fn restores_fortimeeting_backups() {
        let profile = temp("legacy");
        let target = temp("legacy-target");
        let pool = db::open(&profile.join(DB_FILE)).await.unwrap();
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let snapshot = target.join("snap.db");
        sqlx::query("VACUUM INTO ?")
            .bind(snapshot.to_string_lossy().into_owned())
            .execute(&pool)
            .await
            .unwrap();
        let at = NaiveDateTime::parse_from_str("2026-12-01 09:00:00", "%Y-%m-%d %H:%M:%S").unwrap();
        let old = target.join(format!("{LEGACY_PREFIX}20261201-090000-scheduled.zip"));
        {
            let opts = SimpleFileOptions::default();
            let mut zip = ZipWriter::new(File::create(&old).unwrap());
            let manifest = Manifest {
                kind: LEGACY_KIND.into(),
                schema_version: 12,
                created_at: Local.from_local_datetime(&at).unwrap().to_rfc3339(),
                reason: "scheduled".into(),
                app_version: "0.1.0".into(),
            };
            zip.start_file(MANIFEST, opts).unwrap();
            zip.write_all(&serde_json::to_vec(&manifest).unwrap())
                .unwrap();
            zip.start_file(LEGACY_DB_FILE, opts).unwrap();
            zip.write_all(&fs::read(&snapshot).unwrap()).unwrap();
            zip.finish().unwrap();
        }
        fs::remove_file(&snapshot).unwrap();
        // A newer Cadenze backup lists first, even though "F" sorts after "C".
        fs::write(
            target.join(file_name(at + chrono::Duration::days(1), "x")),
            b"z",
        )
        .unwrap();
        let listed: Vec<_> = in_dir(&target).into_iter().map(|b| b.reason).collect();
        assert_eq!(listed, ["x", "scheduled"]);

        crate::domain::customer::delete(&pool, &acme.id)
            .await
            .unwrap();
        stage_restore(&profile, &old).unwrap();
        pool.close().await;
        assert!(apply_pending_restore(&profile).unwrap());
        let pool = db::open(&profile.join(DB_FILE)).await.unwrap();
        assert!(crate::domain::customer::get(&pool, &acme.id).await.is_ok());
        pool.close().await;
        fs::remove_dir_all(profile).unwrap();
        fs::remove_dir_all(target).unwrap();
    }

    #[test]
    fn rejects_non_backups() {
        let profile = temp("bad");
        let path = profile.join("not-a-backup.zip");
        {
            let mut zip = ZipWriter::new(File::create(&path).unwrap());
            zip.start_file("hello.txt", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"hi").unwrap();
            zip.finish().unwrap();
        }
        assert!(matches!(
            stage_restore(&profile, &path),
            Err(AppError::Validation(_))
        ));
        fs::remove_dir_all(profile).unwrap();
    }
}
