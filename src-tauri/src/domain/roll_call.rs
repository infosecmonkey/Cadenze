use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::domain::meeting;
use crate::domain::series::{self, StakeholderRole};
use crate::error::AppResult;
use crate::util::{new_id, now};

/// How someone joined a meeting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, sqlx::Type)]
pub enum JoinMode {
    InPerson,
    #[default]
    Web,
    Phone,
}

impl JoinMode {
    /// As the minutes say it: "Dana Whitfield (in person)".
    pub fn label(self) -> &'static str {
        match self {
            JoinMode::InPerson => "in person",
            JoinMode::Web => "web meeting",
            JoinMode::Phone => "phone",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct RollCall {
    pub id: String,
    pub meeting_id: String,
    pub contact_id: String,
    pub present: bool,
    pub checked_in_at: Option<String>,
    pub join_mode: Option<JoinMode>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

/// One line of the roll call checklist: every series stakeholder, plus anyone
/// else checked in to this meeting.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RollCallEntry {
    pub contact_id: String,
    pub role: Option<StakeholderRole>,
    pub present: bool,
    pub checked_in_at: Option<String>,
    pub join_mode: Option<JoinMode>,
}

pub async fn entries(pool: &SqlitePool, meeting_id: &str) -> AppResult<Vec<RollCallEntry>> {
    let m = meeting::get(pool, meeting_id).await?;
    let stakeholders = series::list_stakeholders(pool, &m.series_id).await?;
    let rows: Vec<RollCall> = sqlx::query_as(
        "SELECT * FROM roll_call WHERE meeting_id = ? AND deleted_at IS NULL ORDER BY created_at",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await?;

    let mut out: Vec<RollCallEntry> = stakeholders
        .iter()
        .map(|s| {
            let row = rows.iter().find(|r| r.contact_id == s.contact_id);
            RollCallEntry {
                contact_id: s.contact_id.clone(),
                role: Some(s.role),
                present: row.is_some_and(|r| r.present),
                checked_in_at: row.and_then(|r| r.checked_in_at.clone()),
                join_mode: row.and_then(|r| r.join_mode),
            }
        })
        .collect();
    for r in &rows {
        if !out.iter().any(|e| e.contact_id == r.contact_id) {
            out.push(RollCallEntry {
                contact_id: r.contact_id.clone(),
                role: None,
                present: r.present,
                checked_in_at: r.checked_in_at.clone(),
                join_mode: r.join_mode,
            });
        }
    }
    Ok(out)
}

/// Checks a contact in (stamping the time) or out.
pub async fn set_present(
    pool: &SqlitePool,
    meeting_id: &str,
    contact_id: &str,
    present: bool,
) -> AppResult<Vec<RollCallEntry>> {
    let m = meeting::get(pool, meeting_id).await?;
    let s = series::get(pool, &m.series_id).await?;
    series::ensure_contacts_belong(pool, &s.customer_id, &[contact_id]).await?;
    let now = now();
    let checked_in_at = present.then(|| now.clone());
    // A check-in starts with the series' usual mode; a mode already set stays.
    let usual = present.then(|| s.default_join_mode.unwrap_or_default());
    let res = sqlx::query(
        "UPDATE roll_call SET present = ?1, checked_in_at = ?2, updated_at = ?3,
                              join_mode = COALESCE(join_mode, ?6)
         WHERE meeting_id = ?4 AND contact_id = ?5 AND deleted_at IS NULL",
    )
    .bind(present)
    .bind(&checked_in_at)
    .bind(&now)
    .bind(meeting_id)
    .bind(contact_id)
    .bind(usual)
    .execute(pool)
    .await?;
    if res.rows_affected() == 0 {
        sqlx::query(
            "INSERT INTO roll_call (id, meeting_id, contact_id, present, checked_in_at,
                                    join_mode, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        )
        .bind(new_id())
        .bind(meeting_id)
        .bind(contact_id)
        .bind(present)
        .bind(&checked_in_at)
        .bind(usual)
        .bind(&now)
        .execute(pool)
        .await?;
    }
    entries(pool, meeting_id).await
}

/// Records how a checked-in attendee joined (changing the series' usual mode
/// for this one person, this meeting).
pub async fn set_join_mode(
    pool: &SqlitePool,
    meeting_id: &str,
    contact_id: &str,
    mode: JoinMode,
) -> AppResult<Vec<RollCallEntry>> {
    let res = sqlx::query(
        "UPDATE roll_call SET join_mode = ?1, updated_at = ?2
         WHERE meeting_id = ?3 AND contact_id = ?4 AND present = 1 AND deleted_at IS NULL",
    )
    .bind(mode)
    .bind(now())
    .bind(meeting_id)
    .bind(contact_id)
    .execute(pool)
    .await?;
    if res.rows_affected() == 0 {
        return Err(crate::error::AppError::Validation(
            "Check them in first, then say how they joined".into(),
        ));
    }
    entries(pool, meeting_id).await
}

/// Checks in someone who is not yet on the list, and adds them to the series
/// as an Attendee so they show up at the next meeting too.
pub async fn add_attendee(
    pool: &SqlitePool,
    meeting_id: &str,
    contact_id: &str,
) -> AppResult<Vec<RollCallEntry>> {
    let m = meeting::get(pool, meeting_id).await?;
    let s = series::get(pool, &m.series_id).await?;
    series::ensure_contacts_belong(pool, &s.customer_id, &[contact_id]).await?;
    let mut conn = pool.acquire().await?;
    series::ensure_stakeholder(
        &mut conn,
        &s.id,
        contact_id,
        StakeholderRole::Attendee,
        &now(),
    )
    .await?;
    drop(conn);
    set_present(pool, meeting_id, contact_id, true).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::fixtures;
    use crate::domain::series::StakeholderInput;

    #[tokio::test]
    async fn check_ins_start_with_the_series_usual_mode() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let dana = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let ravi = fixtures::contact(&pool, &acme.id, "Ravi Menon").await;
        // No usual mode set: web meeting.
        let list = set_present(&pool, &m.id, &dana.id, true).await.unwrap();
        assert_eq!(list[0].join_mode, Some(JoinMode::Web));
        // Dana was in the room.
        let list = set_join_mode(&pool, &m.id, &dana.id, JoinMode::InPerson)
            .await
            .unwrap();
        assert_eq!(list[0].join_mode, Some(JoinMode::InPerson));
        // Unchecking and checking again keeps what was chosen.
        set_present(&pool, &m.id, &dana.id, false).await.unwrap();
        let list = set_present(&pool, &m.id, &dana.id, true).await.unwrap();
        assert_eq!(list[0].join_mode, Some(JoinMode::InPerson));
        // A series that usually meets in person starts there.
        sqlx::query("UPDATE meeting_series SET default_join_mode = 'Phone' WHERE id = ?")
            .bind(&s.id)
            .execute(&pool)
            .await
            .unwrap();
        let list = set_present(&pool, &m.id, &ravi.id, true).await.unwrap();
        let r = list.iter().find(|e| e.contact_id == ravi.id).unwrap();
        assert_eq!(r.join_mode, Some(JoinMode::Phone));
        // Only someone checked in can have a mode.
        set_present(&pool, &m.id, &ravi.id, false).await.unwrap();
        assert!(
            set_join_mode(&pool, &m.id, &ravi.id, JoinMode::Web)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn checklist_combines_stakeholders_and_walk_ins() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let dana = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let ravi = fixtures::contact(&pool, &acme.id, "Ravi Menon").await;
        let lena = fixtures::contact(&pool, &acme.id, "Lena Ortiz").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;
        series::set_stakeholders(
            &pool,
            &s.id,
            vec![
                StakeholderInput {
                    contact_id: dana.id.clone(),
                    role: StakeholderRole::PointOfContact,
                },
                StakeholderInput {
                    contact_id: ravi.id.clone(),
                    role: StakeholderRole::Stakeholder,
                },
            ],
        )
        .await
        .unwrap();
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;

        let list = entries(&pool, &m.id).await.unwrap();
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|e| !e.present && e.checked_in_at.is_none()));

        let list = set_present(&pool, &m.id, &dana.id, true).await.unwrap();
        let d = list.iter().find(|e| e.contact_id == dana.id).unwrap();
        assert!(d.present && d.checked_in_at.is_some());

        let list = set_present(&pool, &m.id, &dana.id, false).await.unwrap();
        let d = list.iter().find(|e| e.contact_id == dana.id).unwrap();
        assert!(!d.present && d.checked_in_at.is_none());

        let list = add_attendee(&pool, &m.id, &lena.id).await.unwrap();
        assert_eq!(list.len(), 3);
        let l = list.iter().find(|e| e.contact_id == lena.id).unwrap();
        assert!(l.present);
        assert_eq!(l.role, Some(StakeholderRole::Attendee));

        // The walk-in is now a series attendee, so the next meeting lists them.
        let next = fixtures::meeting(&pool, &s.id, "2026-10-29T14:00:00Z").await;
        assert_eq!(entries(&pool, &next.id).await.unwrap().len(), 3);
    }

    #[tokio::test]
    async fn rejects_contacts_of_other_customers() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let globex = fixtures::customer(&pool, "Globex Health", "GLX").await;
        let mia = fixtures::contact(&pool, &globex.id, "Mia Chen").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        assert!(set_present(&pool, &m.id, &mia.id, true).await.is_err());
        assert!(add_attendee(&pool, &m.id, &mia.id).await.is_err());
    }
}
