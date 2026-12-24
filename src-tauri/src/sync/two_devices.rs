//! Devices syncing through a real `cadenze-sync` server over HTTP.
//! Each "device" is its own in-memory database.

use std::collections::BTreeMap;

use sqlx::SqlitePool;

use super::client::Api;
use super::crypto::SyncKey;
use super::engine::{self, Report};
use super::*;
use crate::domain::fixtures;
use crate::domain::series::{self, StakeholderInput, StakeholderRole};
use crate::domain::task::{self, TaskInput};
use crate::domain::{customer, note};
use crate::rows::{self, TABLES};

struct Server {
    base: String,
    state: cadenze_sync::AppState,
    _dir: std::path::PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self._dir);
    }
}

async fn server() -> Server {
    let dir = std::env::temp_dir().join(format!("cadenze-sync-e2e-{}", util::new_id()));
    let state = cadenze_sync::open(&dir).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(cadenze_sync::serve_on(listener, state.clone()));
    Server {
        base,
        state,
        _dir: dir,
    }
}

struct Device {
    pool: SqlitePool,
    api: Api,
    key: SyncKey,
}

impl Device {
    async fn sync(&self) -> Report {
        engine::run(&self.pool, &self.api, &self.key, None)
            .await
            .unwrap()
    }
}

impl Server {
    async fn code(&self, name: &str) -> String {
        cadenze_sync::add_device(&self.state.pool, name)
            .await
            .unwrap()
    }

    /// The first device, with whatever `pool` already holds.
    async fn first(&self, pool: SqlitePool) -> Device {
        let creds = set_up(&pool, &self.base, &self.code("Office Mac").await)
            .await
            .unwrap();
        Device {
            api: Api::new(&self.base, &creds.token).unwrap(),
            key: creds.key,
            pool,
        }
    }

    async fn join(&self, name: &str, phrase: &str) -> Device {
        let pool = crate::db::test_pool().await;
        let creds = join(&pool, &self.base, &self.code(name).await, phrase)
            .await
            .unwrap();
        Device {
            api: Api::new(&self.base, &creds.token).unwrap(),
            key: creds.key,
            pool,
        }
    }
}

/// Every row of every table, for comparing devices.
async fn dump(pool: &SqlitePool) -> BTreeMap<String, Vec<rows::Row>> {
    let mut conn = pool.acquire().await.unwrap();
    let mut out = BTreeMap::new();
    for t in TABLES {
        let mut r = rows::fetch(&mut conn, t, "?1 IS NOT NULL", &[])
            .await
            .unwrap();
        r.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        out.insert(t.to_string(), r);
    }
    out
}

async fn assert_same(a: &Device, b: &Device) {
    let (da, db) = (dump(&a.pool).await, dump(&b.pool).await);
    for t in TABLES {
        assert_eq!(da[t], db[t], "{t} differs");
    }
}

async fn keys(pool: &SqlitePool) -> Vec<String> {
    let mut k: Vec<String> =
        sqlx::query_scalar("SELECT task_key FROM task WHERE deleted_at IS NULL")
            .fetch_all(pool)
            .await
            .unwrap();
    k.sort();
    k
}

/// A device with a customer, series, meeting, contact, two tasks and a note.
async fn seeded() -> (SqlitePool, String, String) {
    let pool = crate::db::test_pool().await;
    let c = fixtures::customer(&pool, "Acme Corp", "ACME").await;
    fixtures::contact(&pool, &c.id, "Dana Whitfield").await;
    let s = fixtures::series(&pool, &c.id, "Bi-weekly project").await;
    let m = fixtures::meeting(&pool, &s.id, "2026-12-17T15:00:00Z").await;
    fixtures::task(&pool, &m.id, "Move the branch VPNs").await;
    fixtures::task(&pool, &m.id, "Send the licensing quote").await;
    note::create(&pool, &m.id, "Change freeze Dec 20 to Jan 3".into())
        .await
        .unwrap();
    (pool, s.id, m.id)
}

#[tokio::test]
async fn a_second_device_gets_everything_and_edits_flow_both_ways() {
    let srv = server().await;
    let (pool, _, meeting) = seeded().await;
    let mini = srv.first(pool).await;
    let first = mini.sync().await;
    assert!(first.pushed >= 7, "{first:?}");

    let laptop = srv.join("Laptop", &mini.key.to_phrase()).await;
    let got = laptop.sync().await;
    assert!(got.applied >= 7, "{got:?}");
    assert_eq!(got.pushed, 0, "nothing echoed back");
    assert_same(&mini, &laptop).await;

    // Edit a task on the laptop; the Mac gets it.
    let t: String = sqlx::query_scalar("SELECT id FROM task WHERE task_key = 'ACME-0001'")
        .fetch_one(&laptop.pool)
        .await
        .unwrap();
    task::update(
        &laptop.pool,
        &t,
        TaskInput {
            title: "Move the branch VPNs to the new hub".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(laptop.sync().await.pushed, 1);
    assert_eq!(mini.sync().await.applied, 1);
    assert_same(&mini, &laptop).await;

    // Delete a note on the Mac; the laptop sees it deleted.
    let n: String = sqlx::query_scalar("SELECT id FROM note")
        .fetch_one(&mini.pool)
        .await
        .unwrap();
    note::delete(&mini.pool, &n).await.unwrap();
    mini.sync().await;
    laptop.sync().await;
    assert_same(&mini, &laptop).await;
    assert!(
        note::list_for_meeting(&laptop.pool, &meeting)
            .await
            .unwrap()
            .is_empty()
    );

    // A quiet round does nothing.
    let quiet = laptop.sync().await;
    assert_eq!((quiet.applied, quiet.pushed), (0, 0));
}

#[tokio::test]
async fn the_server_sees_only_ciphertext() {
    let srv = server().await;
    let (pool, _, _) = seeded().await;
    let mini = srv.first(pool).await;
    mini.sync().await;
    let stored: Vec<String> = sqlx::query_scalar("SELECT ciphertext FROM changes")
        .fetch_all(&srv.state.pool)
        .await
        .unwrap();
    assert!(!stored.is_empty());
    for ct in stored {
        assert!(!ct.contains("Acme") && !ct.contains("VPN"));
    }
}

#[tokio::test]
async fn the_same_task_key_made_offline_on_two_devices_is_renumbered_once() {
    // Both orders: who syncs first decides which side waits.
    for mini_first in [true, false] {
        let srv = server().await;
        let (pool, _, meeting) = seeded().await;
        let mini = srv.first(pool).await;
        mini.sync().await;
        let laptop = srv.join("Laptop", &mini.key.to_phrase()).await;
        laptop.sync().await;

        // Offline on both: each makes ACME-0003. The Mac's is older (lower id).
        let a = fixtures::task(&mini.pool, &meeting, "From the Mac").await;
        let b = fixtures::task(&laptop.pool, &meeting, "From the laptop").await;
        assert_eq!(
            (a.task.task_key.as_str(), b.task.task_key.as_str()),
            ("ACME-0003", "ACME-0003")
        );

        let (x, y) = if mini_first {
            (&mini, &laptop)
        } else {
            (&laptop, &mini)
        };
        for _ in 0..2 {
            x.sync().await;
            y.sync().await;
        }
        assert_same(&mini, &laptop).await;
        assert_eq!(
            keys(&mini.pool).await,
            ["ACME-0001", "ACME-0002", "ACME-0003", "ACME-0004"]
        );
        let mac_key: String = sqlx::query_scalar("SELECT task_key FROM task WHERE id = ?")
            .bind(&a.task.id)
            .fetch_one(&laptop.pool)
            .await
            .unwrap();
        assert_eq!(
            mac_key, "ACME-0003",
            "the older task keeps its key (mini_first={mini_first})"
        );
        let held: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_held")
            .fetch_one(&mini.pool)
            .await
            .unwrap();
        assert_eq!(held, 0);
    }
}

#[tokio::test]
async fn the_same_person_added_on_two_devices_ends_up_once() {
    let srv = server().await;
    let (pool, series_id, _) = seeded().await;
    let mini = srv.first(pool).await;
    mini.sync().await;
    let laptop = srv.join("Laptop", &mini.key.to_phrase()).await;
    laptop.sync().await;

    let dana: String = sqlx::query_scalar("SELECT id FROM contact")
        .fetch_one(&mini.pool)
        .await
        .unwrap();
    for d in [&mini, &laptop] {
        series::set_stakeholders(
            &d.pool,
            &series_id,
            vec![StakeholderInput {
                contact_id: dana.clone(),
                role: StakeholderRole::Attendee,
            }],
        )
        .await
        .unwrap();
    }
    for _ in 0..2 {
        laptop.sync().await;
        mini.sync().await;
    }
    assert_same(&mini, &laptop).await;
    assert_eq!(
        series::list_stakeholders(&mini.pool, &series_id)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn a_child_that_arrives_before_its_parent_waits_for_it() {
    let srv = server().await;
    let (pool, _, _) = seeded().await;
    let mini = srv.first(pool).await;
    mini.sync().await;
    // A later edit to the customer, then compaction drops its first change:
    // the customer's only change now comes after its series and tasks.
    let c: String = sqlx::query_scalar("SELECT id FROM customer")
        .fetch_one(&mini.pool)
        .await
        .unwrap();
    customer::update(
        &mini.pool,
        &c,
        customer::CustomerInput {
            name: "Acme Corporation".into(),
            short_code: "ACME".into(),
            notes: String::new(),
        },
    )
    .await
    .unwrap();
    mini.sync().await;
    // Two more rounds: the Mac pulls past its own change, then tells the
    // server so. Compaction only goes as far as every device has confirmed.
    mini.sync().await;
    mini.sync().await;
    assert!(cadenze_sync::compact(&srv.state.pool).await.unwrap() >= 1);

    // A new device pulling one change per page sees children first.
    let laptop = srv.join("Laptop", &mini.key.to_phrase()).await;
    engine::run_with_page(&laptop.pool, &laptop.api, &laptop.key, 1, None)
        .await
        .unwrap();
    let r = laptop.sync().await;
    assert_eq!(r.held, 0, "{r:?}");
    assert_same(&mini, &laptop).await;
}

#[tokio::test]
async fn a_wrong_phrase_is_refused_before_anything_changes() {
    let srv = server().await;
    let (pool, _, _) = seeded().await;
    let mini = srv.first(pool).await;
    mini.sync().await;
    let pool = crate::db::test_pool().await;
    let err = join(
        &pool,
        &srv.base,
        &srv.code("Laptop").await,
        &SyncKey::generate().to_phrase(),
    )
    .await
    .err()
    .expect("refused");
    assert!(err.to_string().contains("doesn't match"), "{err}");
    assert!(!state(&pool).await.unwrap().enabled);
}

#[tokio::test]
async fn changes_from_a_newer_cadenze_wait_for_an_update() {
    let srv = server().await;
    let (pool, _, _) = seeded().await;
    let mini = srv.first(pool).await;
    mini.sync().await;
    let laptop = srv.join("Laptop", &mini.key.to_phrase()).await;
    laptop.sync().await;
    let cursor = state(&laptop.pool).await.unwrap().cursor;

    // The Mac "updates" and sends a row stamped with a newer schema.
    let future = crate::db::schema_version() + 1;
    let row = {
        let mut conn = mini.pool.acquire().await.unwrap();
        let id: String = sqlx::query_scalar("SELECT id FROM note")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
        rows::fetch_one(&mut conn, "note", &id)
            .await
            .unwrap()
            .unwrap()
    };
    let id = row["id"].as_str().unwrap().to_string();
    let (nonce, ciphertext) = mini.key.seal(
        &crypto::row_aad("note", &id, future),
        &serde_json::to_vec(&row).unwrap(),
    );
    mini.api
        .push(
            future,
            &[client::ChangeIn {
                client_change_id: util::new_id(),
                table: "note".into(),
                row_id: id,
                nonce,
                ciphertext,
            }],
        )
        .await
        .unwrap();

    let r = laptop.sync().await;
    assert!(r.needs_update);
    assert_eq!(r.applied, 0);
    assert_eq!(
        state(&laptop.pool).await.unwrap().cursor,
        cursor,
        "not skipped past"
    );
}

#[tokio::test]
async fn a_revoked_device_is_told_so() {
    let srv = server().await;
    let (pool, _, _) = seeded().await;
    let mini = srv.first(pool).await;
    cadenze_sync::revoke(&srv.state.pool, "Office Mac")
        .await
        .unwrap();
    let err = engine::run(&mini.pool, &mini.api, &mini.key, None)
        .await
        .err()
        .unwrap();
    assert!(err.to_string().contains("removed from sync"), "{err}");
    assert!(state(&mini.pool).await.unwrap().last_error.is_some());
}

#[tokio::test]
async fn a_meeting_running_on_another_device_is_left_alone_here() {
    use crate::domain::{meeting, nav};
    let srv = server().await;
    let (pool, _, meeting_id) = seeded().await;
    let mini = srv.first(pool).await;
    mini.sync().await;
    let laptop = srv.join("Laptop", &mini.key.to_phrase()).await;
    laptop.sync().await;

    meeting::start(&mini.pool, &meeting_id).await.unwrap();
    mini.sync().await;
    laptop.sync().await;

    let on_laptop = &nav::tree(&laptop.pool).await.unwrap()[0].series[0].meetings[0];
    assert_eq!(on_laptop.status, meeting::MeetingStatus::InProgress);
    assert!(on_laptop.elsewhere);
    assert!(!nav::tree(&mini.pool).await.unwrap()[0].series[0].meetings[0].elsewhere);
    // Closing or relaunching the laptop doesn't stop the Mac's meeting.
    assert_eq!(meeting::auto_stop_running(&laptop.pool).await.unwrap(), 0);
    assert_eq!(meeting::recover_interrupted(&laptop.pool).await.unwrap(), 0);
    // And it doesn't block a meeting of the laptop's own.
    let other = fixtures::meeting(
        &laptop.pool,
        &on_laptop_series(&laptop.pool).await,
        "2026-12-18T15:00:00Z",
    )
    .await;
    meeting::start(&laptop.pool, &other.id).await.unwrap();
    assert_eq!(meeting::auto_stop_running(&laptop.pool).await.unwrap(), 1);

    // Stopped on the Mac: the laptop sees it finished.
    meeting::stop(&mini.pool, &meeting_id).await.unwrap();
    mini.sync().await;
    laptop.sync().await;
    assert_eq!(
        meeting::get(&laptop.pool, &meeting_id)
            .await
            .unwrap()
            .status,
        meeting::MeetingStatus::Completed
    );
}

async fn on_laptop_series(pool: &SqlitePool) -> String {
    sqlx::query_scalar("SELECT id FROM meeting_series")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn after_a_restore_a_device_catches_up_including_its_own_changes() {
    let srv = server().await;
    let (pool, _, _) = seeded().await;
    let mini = srv.first(pool).await;
    mini.sync().await;
    let laptop = srv.join("Laptop", &mini.key.to_phrase()).await;
    laptop.sync().await;
    let old_cursor = state(&laptop.pool).await.unwrap().cursor;
    let t: String = sqlx::query_scalar("SELECT id FROM task WHERE task_key = 'ACME-0001'")
        .fetch_one(&laptop.pool)
        .await
        .unwrap();
    let old = {
        let mut c = laptop.pool.acquire().await.unwrap();
        rows::fetch_one(&mut c, "task", &t).await.unwrap().unwrap()
    };
    task::update(
        &laptop.pool,
        &t,
        TaskInput {
            title: "Edited on the laptop".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    laptop.sync().await;

    // "Restore" an older backup: the old row and the old sync position.
    {
        let mut tx = laptop.pool.begin().await.unwrap();
        begin_applying(&mut tx).await.unwrap();
        rows::update(&mut tx, "task", &old).await.unwrap();
        sqlx::query("UPDATE sync_state SET cursor = ?")
            .bind(old_cursor)
            .execute(&mut *tx)
            .await
            .unwrap();
        finish_applying(tx).await.unwrap();
    }
    assert!(after_restore(&laptop.pool).await.unwrap());
    laptop.sync().await;
    mini.sync().await;
    let title: String = sqlx::query_scalar("SELECT title FROM task WHERE id = ?")
        .bind(&t)
        .fetch_one(&laptop.pool)
        .await
        .unwrap();
    assert_eq!(title, "Edited on the laptop");
    assert_same(&mini, &laptop).await;
}

#[tokio::test]
async fn the_service_keeps_the_sign_in_and_runs_rounds() {
    use super::service::{MemoryVault, Service};
    let srv = server().await;
    let (pool, _, _) = seeded().await;
    let mini = Service::new(Box::new(MemoryVault::default()));
    let phrase = mini
        .set_up(&pool, &srv.base, &srv.code("Office Mac").await)
        .await
        .unwrap();
    assert_eq!(mini.phrase().unwrap(), phrase);
    // Already on: setting up again is refused.
    assert!(mini.set_up(&pool, &srv.base, "X").await.is_err());
    let r = mini.sync_now(&pool, None).await.unwrap().unwrap();
    assert!(r.pushed > 0);

    let laptop_pool = crate::db::test_pool().await;
    let laptop = Service::new(Box::new(MemoryVault::default()));
    laptop
        .join(&laptop_pool, &srv.base, &srv.code("Laptop").await, &phrase)
        .await
        .unwrap();
    laptop.sync_now(&laptop_pool, None).await.unwrap();
    let st = laptop.status(&laptop_pool).await.unwrap();
    assert!(st.state.enabled && st.state.last_error.is_none());
    assert_eq!(st.local_customers, 1);
    assert_eq!(st.changes, 1, "screens are told to reload");
    assert_eq!(st.state.device_name.as_deref(), Some("Laptop"));

    laptop.turn_off(&laptop_pool).await.unwrap();
    assert!(laptop.phrase().is_err(), "the sign-in is forgotten");
    assert!(laptop.sync_now(&laptop_pool, None).await.unwrap().is_none());
    assert_eq!(
        laptop.status(&laptop_pool).await.unwrap().local_customers,
        1,
        "data stays"
    );
}

#[tokio::test]
async fn minutes_pdfs_travel_encrypted_and_arrive_intact() {
    let srv = server().await;
    let (pool, _, meeting_id) = seeded().await;
    let mini = srv.first(pool).await;
    let mini_dir = std::env::temp_dir().join(format!("cadenze-mini-{}", util::new_id()));
    let laptop_dir = std::env::temp_dir().join(format!("cadenze-laptop-{}", util::new_id()));
    let report = crate::report::generate(&mini.pool, &mini_dir, &meeting_id)
        .await
        .unwrap();
    let pdf = std::fs::read(mini_dir.join(&report.report.pdf_path)).unwrap();

    let up = engine::run(&mini.pool, &mini.api, &mini.key, Some(&mini_dir))
        .await
        .unwrap();
    assert_eq!(up.files.uploaded, 1, "{up:?}");
    // The server holds one blob, and it isn't the PDF.
    let blobs: Vec<_> = std::fs::read_dir(&srv.state.blobs)
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(blobs.len(), 1);
    let stored = std::fs::read(blobs[0].path()).unwrap();
    assert!(!stored.windows(4).any(|w| w == b"%PDF"));

    let laptop = srv.join("Laptop", &mini.key.to_phrase()).await;
    let down = engine::run(&laptop.pool, &laptop.api, &laptop.key, Some(&laptop_dir))
        .await
        .unwrap();
    assert_eq!(down.files.downloaded, 1, "{down:?}");
    assert_eq!(
        std::fs::read(laptop_dir.join(&report.report.pdf_path)).unwrap(),
        pdf
    );
    let mut views = crate::domain::report::list_for_meeting(&laptop.pool, &meeting_id)
        .await
        .unwrap();
    crate::report::mark_files(&laptop_dir, &mut views);
    assert!(views[0].on_disk);

    // Nothing more to do on either side.
    let again = engine::run(&laptop.pool, &laptop.api, &laptop.key, Some(&laptop_dir))
        .await
        .unwrap();
    assert_eq!(again.files, Default::default());
    mini.sync().await;
    assert_same(&mini, &laptop).await;

    // A PDF that isn't uploaded yet is waited for, not an error.
    let third_dir = std::env::temp_dir().join(format!("cadenze-third-{}", util::new_id()));
    std::fs::remove_file(mini_dir.join(&report.report.pdf_path)).unwrap();
    let v2 = crate::report::generate(&mini.pool, &mini_dir, &meeting_id)
        .await
        .unwrap();
    std::fs::remove_file(mini_dir.join(&v2.report.pdf_path)).unwrap(); // lost before upload
    mini.sync().await;
    let third = srv.join("Studio", &mini.key.to_phrase()).await;
    let r = engine::run(&third.pool, &third.api, &third.key, Some(&third_dir))
        .await
        .unwrap();
    assert_eq!(
        (r.files.downloaded, r.files.waiting),
        (1, 0),
        "v2 never got a hash, so isn't asked for: {r:?}"
    );
    for d in [mini_dir, laptop_dir, third_dir] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[tokio::test]
async fn an_offline_round_loses_nothing_and_isnt_reported_as_a_fault() {
    let srv = server().await;
    let (pool, _, meeting_id) = seeded().await;
    let mini = srv.first(pool).await;
    mini.sync().await;
    note::create(&mini.pool, &meeting_id, "Written on the plane".into())
        .await
        .unwrap();
    let before = state(&mini.pool).await.unwrap();
    assert_eq!(before.pending, 1);

    // Nothing listens here.
    let dead = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    let offline = Api::new(&dead, "cz_unused").unwrap();
    let err = engine::run(&mini.pool, &offline, &mini.key, None)
        .await
        .err()
        .unwrap();
    assert!(matches!(err, crate::error::AppError::Offline(_)), "{err:?}");
    let after = state(&mini.pool).await.unwrap();
    assert_eq!(
        (after.pending, after.cursor),
        (before.pending, before.cursor)
    );
    assert!(after.last_error.is_none(), "offline isn't an error to show");

    // Back online: it goes out, and the laptop gets it.
    assert_eq!(mini.sync().await.pushed, 1);
    let laptop = srv.join("Laptop", &mini.key.to_phrase()).await;
    laptop.sync().await;
    assert_eq!(
        note::list_for_meeting(&laptop.pool, &meeting_id)
            .await
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn the_service_backs_off_while_offline_and_says_so() {
    use super::service::{MemoryVault, Service};
    let srv = server().await;
    let (pool, _, _) = seeded().await;
    let svc = Service::new(Box::new(MemoryVault::default()));
    svc.set_up(&pool, &srv.base, &srv.code("Office Mac").await)
        .await
        .unwrap();
    // Point it at an address nothing answers.
    let dead = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    sqlx::query("UPDATE sync_state SET server_url = ?")
        .bind(&dead)
        .execute(&pool)
        .await
        .unwrap();
    assert!(svc.sync_now(&pool, None).await.is_err());
    let st = svc.status(&pool).await.unwrap();
    assert!(st.offline && st.state.last_error.is_none());

    sqlx::query("UPDATE sync_state SET server_url = ?")
        .bind(&srv.base)
        .execute(&pool)
        .await
        .unwrap();
    svc.sync_now(&pool, None).await.unwrap();
    assert!(!svc.status(&pool).await.unwrap().offline);
}

#[tokio::test]
async fn long_transcripts_go_in_several_requests_and_a_huge_one_doesnt_block_the_rest() {
    let srv = server().await;
    let (pool, series_id, _) = seeded().await;
    // Twelve meetings with ~1 MB transcripts (over one request's worth), and
    // one with 3 MB (more than the server takes for a row).
    let mut huge = String::new();
    for i in 0..13 {
        let m = fixtures::meeting(
            &pool,
            &series_id,
            &format!("2026-11-{:02}T15:00:00Z", i + 1),
        )
        .await;
        let size = if i == 12 { 3_000_000 } else { 1_000_000 };
        sqlx::query("UPDATE meeting SET transcript = ? WHERE id = ?")
            .bind("word ".repeat(size / 5))
            .bind(&m.id)
            .execute(&pool)
            .await
            .unwrap();
        if i == 12 {
            huge = m.id;
        }
    }
    let mini = srv.first(pool).await;
    let r = mini.sync().await;
    assert_eq!(r.too_large, [format!("meeting {huge}")]);
    assert_eq!(state(&mini.pool).await.unwrap().pending, 0);

    let laptop = srv.join("Laptop", &mini.key.to_phrase()).await;
    laptop.sync().await;
    let n: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM meeting WHERE length(transcript) > 900000")
            .fetch_one(&laptop.pool)
            .await
            .unwrap();
    assert_eq!(n, 12);
}
