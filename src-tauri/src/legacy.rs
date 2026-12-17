//! Carrying data over from when the app was called FortiMeeting.
//!
//! The bundle identifier sets the app data folder, so renaming the app moved
//! it: `app.fortimeeting.desktop` → `app.cadenze.desktop`. On the first launch
//! of Cadenze the old profiles are moved across (a rename, so nothing is
//! copied twice), and the database file takes its new name.

use std::fs;
use std::io;
use std::path::Path;

use sqlx::SqlitePool;

use crate::db::DB_FILE;
use crate::error::AppResult;

/// The app's identifier before the rename.
pub const LEGACY_IDENTIFIER: &str = "app.fortimeeting.desktop";
/// The database file's name before the rename.
pub const LEGACY_DB_FILE: &str = "fortimeeting.db";
/// Overrides the profile folder, as `CADENZE_DATA_DIR` does now.
pub const LEGACY_DATA_DIR_VAR: &str = "FORTIMEETING_DATA_DIR";

/// Moves `profiles/` from the old app data folder (a sibling of `app_data`
/// with the old identifier) when Cadenze has none yet. Returns whether it
/// moved anything. A note is left behind saying where the data went.
pub fn adopt_legacy_folder(app_data: &Path) -> io::Result<bool> {
    let Some(parent) = app_data.parent() else {
        return Ok(false);
    };
    let old = parent.join(LEGACY_IDENTIFIER);
    let (from, to) = (old.join("profiles"), app_data.join("profiles"));
    if old == app_data || to.exists() || !from.is_dir() {
        return Ok(false);
    }
    fs::create_dir_all(app_data)?;
    fs::rename(&from, &to)?;
    let _ = fs::write(
        old.join("MOVED-TO-CADENZE.txt"),
        format!(
            "FortiMeeting is now Cadenze. Its data was moved to:\n{}\n",
            to.display()
        ),
    );
    Ok(true)
}

/// Renames `fortimeeting.db` (and its WAL files) to the current name when
/// the profile has only the old one. The database itself is renamed last: if
/// this stops halfway, the next launch finishes it, and SQLite finds the WAL
/// under the new name either way.
pub fn rename_legacy_db(profile: &Path) -> io::Result<bool> {
    let old = profile.join(LEGACY_DB_FILE);
    if profile.join(DB_FILE).exists() || !old.exists() {
        return Ok(false);
    }
    for suffix in ["-wal", "-shm"] {
        let from = profile.join(format!("{LEGACY_DB_FILE}{suffix}"));
        if from.exists() {
            fs::rename(&from, profile.join(format!("{DB_FILE}{suffix}")))?;
        }
    }
    fs::rename(&old, profile.join(DB_FILE))?;
    Ok(true)
}

/// After a move from FortiMeeting, names your company (Settings → Your
/// company) after the organization most of your Internal contacts have, so
/// lists and minutes keep showing it rather than "Internal". Leaves a name
/// you already set alone.
pub async fn fill_company_name(pool: &SqlitePool, profile: &Path) -> AppResult<()> {
    let mut s = crate::settings::load(profile)?;
    if !s.company_name.trim().is_empty() {
        return Ok(());
    }
    let org: Option<String> = sqlx::query_scalar(
        "SELECT organization FROM contact
         WHERE team = 'Internal' AND deleted_at IS NULL AND trim(organization) <> ''
         GROUP BY organization ORDER BY COUNT(*) DESC, organization LIMIT 1",
    )
    .fetch_optional(pool)
    .await?;
    if let Some(org) = org {
        s.company_name = org.trim().to_string();
        crate::settings::save(profile, &s)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cadenze-legacy-{}", crate::util::new_id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn moves_the_old_profiles_once() {
        let root = temp();
        let old = root.join(LEGACY_IDENTIFIER).join("profiles/default");
        fs::create_dir_all(old.join("media")).unwrap();
        fs::write(old.join(LEGACY_DB_FILE), b"db").unwrap();
        let new = root.join("app.cadenze.desktop");

        assert!(adopt_legacy_folder(&new).unwrap());
        let profile = new.join("profiles/default");
        assert!(profile.join(LEGACY_DB_FILE).exists());
        assert!(profile.join("media").is_dir());
        assert!(!old.exists());
        assert!(
            root.join(LEGACY_IDENTIFIER)
                .join("MOVED-TO-CADENZE.txt")
                .exists()
        );
        // Nothing left to move the second time.
        assert!(!adopt_legacy_folder(&new).unwrap());
    }

    #[test]
    fn never_overwrites_existing_cadenze_data() {
        let root = temp();
        fs::create_dir_all(root.join(LEGACY_IDENTIFIER).join("profiles/default")).unwrap();
        let new = root.join("app.cadenze.desktop");
        fs::create_dir_all(new.join("profiles/default")).unwrap();
        assert!(!adopt_legacy_folder(&new).unwrap());
        assert!(root.join(LEGACY_IDENTIFIER).join("profiles").exists());
    }

    #[test]
    fn nothing_to_adopt() {
        let root = temp();
        assert!(!adopt_legacy_folder(&root.join("app.cadenze.desktop")).unwrap());
    }

    #[test]
    fn renames_the_database_with_its_wal() {
        let p = temp();
        for f in ["", "-wal", "-shm"] {
            fs::write(p.join(format!("{LEGACY_DB_FILE}{f}")), f).unwrap();
        }
        assert!(rename_legacy_db(&p).unwrap());
        assert_eq!(
            fs::read_to_string(p.join(format!("{DB_FILE}-wal"))).unwrap(),
            "-wal"
        );
        assert!(p.join(DB_FILE).exists() && p.join(format!("{DB_FILE}-shm")).exists());
        assert!(!p.join(LEGACY_DB_FILE).exists());
        assert!(!rename_legacy_db(&p).unwrap());
    }

    #[tokio::test]
    async fn names_your_company_from_your_contacts() {
        use crate::domain::contact::{self, ContactInput, Team};
        let pool = crate::db::test_pool().await;
        let p = temp();
        let add = async |team, name: &str, org: &str| {
            let input = ContactInput {
                team,
                full_name: name.into(),
                organization: org.into(),
                title: String::new(),
                email: String::new(),
                phone: String::new(),
                notes: String::new(),
            };
            contact::create_shared(&pool, input).await.unwrap();
        };
        add(Team::Internal, "Sam Rivera", "Northwind Security").await;
        add(Team::Internal, "Alex Moreno", "Northwind Security").await;
        add(Team::Internal, "Ravi Menon", "Contractor").await;
        add(Team::Partner, "Lena Ortiz", "Partner Co").await;
        add(Team::Partner, "Ian Cole", "Partner Co").await;
        add(Team::Partner, "Ola Berg", "Partner Co").await;

        fill_company_name(&pool, &p).await.unwrap();
        assert_eq!(
            crate::settings::load(&p).unwrap().company_name,
            "Northwind Security"
        );

        let mut s = crate::settings::load(&p).unwrap();
        s.company_name = "Mine".into();
        crate::settings::save(&p, &s).unwrap();
        fill_company_name(&pool, &p).await.unwrap();
        assert_eq!(crate::settings::load(&p).unwrap().company_name, "Mine");
    }

    #[test]
    fn keeps_a_current_database() {
        let p = temp();
        fs::write(p.join(DB_FILE), "new").unwrap();
        fs::write(p.join(LEGACY_DB_FILE), "old").unwrap();
        assert!(!rename_legacy_db(&p).unwrap());
        assert_eq!(fs::read_to_string(p.join(DB_FILE)).unwrap(), "new");
    }
}
