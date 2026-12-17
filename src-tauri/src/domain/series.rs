use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqliteConnection, SqlitePool};

use crate::domain::{cascade, customer, links};
use crate::error::{AppError, AppResult};
use crate::util::{self, new_id, now};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[sqlx(rename_all = "PascalCase")]
pub enum Cadence {
    OneOff,
    Weekly,
    BiWeekly,
    Monthly,
    Quarterly,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[sqlx(rename_all = "PascalCase")]
pub enum StakeholderRole {
    Stakeholder,
    PointOfContact,
    Attendee,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct MeetingSeries {
    pub id: String,
    pub customer_id: String,
    pub name: String,
    pub cadence: Cadence,
    pub goals: String,
    pub intent: String,
    /// When the recording-consent reminder was acknowledged for this series.
    pub recording_notice_at: Option<String>,
    /// One of `COLORS`; None shows the default, red.
    pub color: Option<String>,
    /// Who runs the series; its meetings have this owner unless one says otherwise.
    pub owner_contact_id: Option<String>,
    /// How people usually join (check-ins start with it); None means Web.
    pub default_join_mode: Option<crate::domain::roll_call::JoinMode>,
    /// A one-off meeting's own series: one meeting, not shown as a series.
    pub one_off: bool,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeriesInput {
    pub name: String,
    pub cadence: Cadence,
    #[serde(default)]
    pub goals: String,
    #[serde(default)]
    pub intent: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub owner_contact_id: Option<String>,
    #[serde(default)]
    pub default_join_mode: Option<crate::domain::roll_call::JoinMode>,
}

/// The colors a series can wear in the sidebar. The UI holds the actual
/// shades (light and dark); only these names are stored.
pub const COLORS: [&str; 8] = [
    "red", "orange", "yellow", "green", "aqua", "blue", "violet", "magenta",
];

impl SeriesInput {
    fn validated(self) -> AppResult<Self> {
        let color = match self.color.as_deref().map(str::trim) {
            None | Some("") | Some("red") => None,
            Some(c) if COLORS.contains(&c) => Some(c.to_string()),
            Some(c) => return Err(AppError::Validation(format!("Unknown series color {c}"))),
        };
        Ok(Self {
            name: util::required("Name", &self.name)?,
            cadence: self.cadence,
            goals: self.goals.trim().to_string(),
            intent: self.intent.trim().to_string(),
            color,
            owner_contact_id: self.owner_contact_id.filter(|id| !id.is_empty()),
            default_join_mode: self.default_join_mode,
        })
    }
}

/// A contact's stakeholder link to a series.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct SeriesContact {
    pub id: String,
    pub series_id: String,
    pub contact_id: String,
    pub role: StakeholderRole,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

/// A contact on the series' default distribution list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct SeriesDistribution {
    pub id: String,
    pub series_id: String,
    pub contact_id: String,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StakeholderInput {
    pub contact_id: String,
    pub role: StakeholderRole,
}

pub async fn list_for_customer(
    pool: &SqlitePool,
    customer_id: &str,
) -> AppResult<Vec<MeetingSeries>> {
    Ok(sqlx::query_as(
        "SELECT * FROM meeting_series WHERE customer_id = ? AND deleted_at IS NULL
         ORDER BY name COLLATE NOCASE",
    )
    .bind(customer_id)
    .fetch_all(pool)
    .await?)
}

pub async fn get(pool: &SqlitePool, id: &str) -> AppResult<MeetingSeries> {
    sqlx::query_as("SELECT * FROM meeting_series WHERE id = ? AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(AppError::NotFound("Series"))
}

pub async fn create(
    pool: &SqlitePool,
    customer_id: &str,
    input: SeriesInput,
) -> AppResult<MeetingSeries> {
    customer::get(pool, customer_id).await?;
    let input = input.validated()?;
    ensure_owner(pool, customer_id, input.owner_contact_id.as_deref()).await?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO meeting_series (id, customer_id, name, cadence, goals, intent, color,
                                     owner_contact_id, default_join_mode, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
    )
    .bind(&id)
    .bind(customer_id)
    .bind(&input.name)
    .bind(input.cadence)
    .bind(&input.goals)
    .bind(&input.intent)
    .bind(&input.color)
    .bind(&input.owner_contact_id)
    .bind(input.default_join_mode)
    .bind(now())
    .execute(pool)
    .await?;
    get(pool, &id).await
}

pub async fn update(pool: &SqlitePool, id: &str, input: SeriesInput) -> AppResult<MeetingSeries> {
    let input = input.validated()?;
    let existing = get(pool, id).await?;
    ensure_owner(
        pool,
        &existing.customer_id,
        input.owner_contact_id.as_deref(),
    )
    .await?;
    let res = sqlx::query(
        "UPDATE meeting_series SET name = ?1, cadence = ?2, goals = ?3, intent = ?4,
                                   color = ?5, owner_contact_id = ?6, default_join_mode = ?7,
                                   updated_at = ?8
         WHERE id = ?9 AND deleted_at IS NULL",
    )
    .bind(&input.name)
    .bind(input.cadence)
    .bind(&input.goals)
    .bind(&input.intent)
    .bind(&input.color)
    .bind(&input.owner_contact_id)
    .bind(input.default_join_mode)
    .bind(now())
    .bind(id)
    .execute(pool)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Series"));
    }
    get(pool, id).await
}

/// Turns a one-off meeting's hidden series into a real one: the meeting
/// becomes its first meeting, and its open tasks carry forward from then on.
pub async fn make_series(
    pool: &SqlitePool,
    id: &str,
    input: SeriesInput,
) -> AppResult<MeetingSeries> {
    if !get(pool, id).await?.one_off {
        return Err(AppError::Validation("This is already a series".into()));
    }
    update(pool, id, input).await?;
    sqlx::query("UPDATE meeting_series SET one_off = 0, updated_at = ?1 WHERE id = ?2")
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    get(pool, id).await
}

/// Records that the recording-consent reminder was shown and acknowledged.
pub async fn acknowledge_recording_notice(pool: &SqlitePool, id: &str) -> AppResult<MeetingSeries> {
    get(pool, id).await?;
    let now = now();
    sqlx::query(
        "UPDATE meeting_series SET recording_notice_at = COALESCE(recording_notice_at, ?1),
                                   updated_at = ?1 WHERE id = ?2",
    )
    .bind(&now)
    .bind(id)
    .execute(pool)
    .await?;
    get(pool, id).await
}

/// Soft deletes the series with its meetings (and everything recorded in
/// them), its tasks and its contact links.
pub async fn delete(pool: &SqlitePool, id: &str) -> AppResult<()> {
    let now = now();
    let mut tx = pool.begin().await?;
    let res = sqlx::query(
        "UPDATE meeting_series SET deleted_at = ?1, updated_at = ?1
         WHERE id = ?2 AND deleted_at IS NULL",
    )
    .bind(&now)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Series"));
    }
    cascade::meeting_content(&mut tx, cascade::MEETINGS_OF_SERIES, id, &now).await?;
    cascade::tasks(&mut tx, cascade::TASKS_OF_SERIES, id, &now).await?;
    for sql in [
        "UPDATE meeting SET deleted_at = ?1, updated_at = ?1
         WHERE series_id = ?2 AND deleted_at IS NULL",
        "UPDATE series_contact SET deleted_at = ?1, updated_at = ?1
         WHERE series_id = ?2 AND deleted_at IS NULL",
        "UPDATE series_distribution SET deleted_at = ?1, updated_at = ?1
         WHERE series_id = ?2 AND deleted_at IS NULL",
        "UPDATE team_member SET deleted_at = ?1, updated_at = ?1 WHERE deleted_at IS NULL
           AND team_id IN (SELECT id FROM team WHERE series_id = ?2)",
        "UPDATE team SET deleted_at = ?1, updated_at = ?1
         WHERE series_id = ?2 AND deleted_at IS NULL",
    ] {
        sqlx::query(sql)
            .bind(&now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn cascade_delete_for_customer(
    conn: &mut SqliteConnection,
    customer_id: &str,
    now: &str,
) -> AppResult<()> {
    cascade::meeting_content(conn, cascade::MEETINGS_OF_CUSTOMER, customer_id, now).await?;
    cascade::tasks(conn, cascade::TASKS_OF_CUSTOMER, customer_id, now).await?;
    for sql in [
        "UPDATE meeting SET deleted_at = ?1, updated_at = ?1
         WHERE deleted_at IS NULL
           AND series_id IN (SELECT id FROM meeting_series WHERE customer_id = ?2)",
        "UPDATE series_contact SET deleted_at = ?1, updated_at = ?1
         WHERE deleted_at IS NULL
           AND series_id IN (SELECT id FROM meeting_series WHERE customer_id = ?2)",
        "UPDATE series_distribution SET deleted_at = ?1, updated_at = ?1
         WHERE deleted_at IS NULL
           AND series_id IN (SELECT id FROM meeting_series WHERE customer_id = ?2)",
        "UPDATE meeting_series SET deleted_at = ?1, updated_at = ?1
         WHERE customer_id = ?2 AND deleted_at IS NULL",
    ] {
        sqlx::query(sql)
            .bind(now)
            .bind(customer_id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

pub async fn list_stakeholders(
    pool: &SqlitePool,
    series_id: &str,
) -> AppResult<Vec<SeriesContact>> {
    Ok(sqlx::query_as(
        "SELECT * FROM series_contact WHERE series_id = ? AND deleted_at IS NULL ORDER BY created_at",
    )
    .bind(series_id)
    .fetch_all(pool)
    .await?)
}

pub async fn list_distribution(
    pool: &SqlitePool,
    series_id: &str,
) -> AppResult<Vec<SeriesDistribution>> {
    Ok(sqlx::query_as(
        "SELECT * FROM series_distribution WHERE series_id = ? AND deleted_at IS NULL
         ORDER BY created_at",
    )
    .bind(series_id)
    .fetch_all(pool)
    .await?)
}

/// Replaces the stakeholder list. Rows are diffed rather than rewritten: an
/// unchanged link keeps its id and `updated_at`, a removed link is soft deleted,
/// and re-adding a removed contact revives its old row. This keeps merges sane.
pub async fn set_stakeholders(
    pool: &SqlitePool,
    series_id: &str,
    entries: Vec<StakeholderInput>,
) -> AppResult<Vec<SeriesContact>> {
    let series = get(pool, series_id).await?;
    let ids: Vec<&str> = entries.iter().map(|e| e.contact_id.as_str()).collect();
    ensure_contacts_belong(pool, &series.customer_id, &ids).await?;

    let now = now();
    let mut tx = pool.begin().await?;
    let rows: Vec<SeriesContact> = sqlx::query_as(
        "SELECT * FROM series_contact WHERE series_id = ?
         ORDER BY deleted_at IS NOT NULL, updated_at DESC",
    )
    .bind(series_id)
    .fetch_all(&mut *tx)
    .await?;
    // Prefer the live row, then the most recently touched one.
    let mut by_contact: HashMap<String, SeriesContact> = HashMap::new();
    for row in rows {
        by_contact.entry(row.contact_id.clone()).or_insert(row);
    }

    let wanted: HashSet<&str> = ids.iter().copied().collect();
    for row in by_contact.values() {
        if row.deleted_at.is_none() && !wanted.contains(row.contact_id.as_str()) {
            sqlx::query("UPDATE series_contact SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2")
                .bind(&now)
                .bind(&row.id)
                .execute(&mut *tx)
                .await?;
        }
    }
    for entry in &entries {
        match by_contact.get(&entry.contact_id) {
            Some(row) if row.deleted_at.is_none() && row.role == entry.role => {}
            Some(row) => {
                sqlx::query(
                    "UPDATE series_contact SET role = ?1, deleted_at = NULL, updated_at = ?2
                     WHERE id = ?3",
                )
                .bind(entry.role)
                .bind(&now)
                .bind(&row.id)
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query(
                    "INSERT INTO series_contact (id, series_id, contact_id, role, created_at,
                                                 updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                )
                .bind(new_id())
                .bind(series_id)
                .bind(&entry.contact_id)
                .bind(entry.role)
                .bind(&now)
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    tx.commit().await?;
    list_stakeholders(pool, series_id).await
}

/// Replaces the default distribution list, diffing rows like `set_stakeholders`.
pub async fn set_distribution(
    pool: &SqlitePool,
    series_id: &str,
    contact_ids: Vec<String>,
) -> AppResult<Vec<SeriesDistribution>> {
    let series = get(pool, series_id).await?;
    let ids: Vec<&str> = contact_ids.iter().map(String::as_str).collect();
    ensure_contacts_belong(pool, &series.customer_id, &ids).await?;
    let mut tx = pool.begin().await?;
    links::sync(
        &mut tx,
        &links::SERIES_DISTRIBUTION,
        series_id,
        &ids,
        &now(),
    )
    .await?;
    tx.commit().await?;
    list_distribution(pool, series_id).await
}

/// Adds the contact as a stakeholder with `role` unless it already is one
/// (in which case its existing role is kept).
pub(crate) async fn ensure_stakeholder(
    conn: &mut SqliteConnection,
    series_id: &str,
    contact_id: &str,
    role: StakeholderRole,
    now: &str,
) -> AppResult<()> {
    let live: Option<String> = sqlx::query_scalar(
        "SELECT id FROM series_contact
         WHERE series_id = ? AND contact_id = ? AND deleted_at IS NULL",
    )
    .bind(series_id)
    .bind(contact_id)
    .fetch_optional(&mut *conn)
    .await?;
    if live.is_none() {
        sqlx::query(
            "INSERT INTO series_contact (id, series_id, contact_id, role, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        )
        .bind(new_id())
        .bind(series_id)
        .bind(contact_id)
        .bind(role)
        .bind(now)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Every id must be unique and refer to a live contact of the given customer.
/// An owner must be one of the customer's contacts or a shared one.
pub(crate) async fn ensure_owner(
    pool: &SqlitePool,
    customer_id: &str,
    owner: Option<&str>,
) -> AppResult<()> {
    match owner {
        Some(id) => ensure_contacts_belong(pool, customer_id, &[id]).await,
        None => Ok(()),
    }
}

pub(crate) async fn ensure_contacts_belong(
    pool: &SqlitePool,
    customer_id: &str,
    ids: &[&str],
) -> AppResult<()> {
    links::ensure_unique(ids, "Contact")?;
    let valid: HashSet<String> = sqlx::query_scalar(
        "SELECT id FROM contact WHERE (customer_id = ? OR customer_id IS NULL)
             AND deleted_at IS NULL",
    )
    .bind(customer_id)
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect();
    if ids.iter().any(|id| !valid.contains(*id)) {
        return Err(AppError::Validation(
            "Only contacts of this customer can be added".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::fixtures;

    fn input(name: &str, cadence: Cadence) -> SeriesInput {
        SeriesInput {
            owner_contact_id: None,
            default_join_mode: None,
            name: name.into(),
            cadence,
            goals: "## Goals\n- Ship the SD-WAN rollout".into(),
            intent: String::new(),
            color: None,
        }
    }

    fn sh(contact_id: &str, role: StakeholderRole) -> StakeholderInput {
        StakeholderInput {
            contact_id: contact_id.into(),
            role,
        }
    }

    #[tokio::test]
    async fn color_defaults_to_red_and_is_validated() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = create(&pool, &acme.id, input("QBR", Cadence::Quarterly))
            .await
            .unwrap();
        assert_eq!(s.color, None); // shown as red
        let mut i = input("QBR", Cadence::Quarterly);
        i.color = Some("blue".into());
        assert_eq!(
            update(&pool, &s.id, i).await.unwrap().color.as_deref(),
            Some("blue")
        );
        // Choosing red again stores the default.
        let mut i = input("QBR", Cadence::Quarterly);
        i.color = Some("red".into());
        assert_eq!(update(&pool, &s.id, i).await.unwrap().color, None);
        let mut i = input("QBR", Cadence::Quarterly);
        i.color = Some("chartreuse".into());
        assert!(update(&pool, &s.id, i).await.is_err());
        let tree = crate::domain::nav::tree(&pool).await.unwrap();
        assert_eq!(tree[0].series[0].color, None);
    }

    #[tokio::test]
    async fn crud() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let qbr = create(
            &pool,
            &acme.id,
            input("Quarterly Business Review", Cadence::Quarterly),
        )
        .await
        .unwrap();
        create(
            &pool,
            &acme.id,
            input("Bi-Weekly Engineering", Cadence::BiWeekly),
        )
        .await
        .unwrap();
        assert_eq!(qbr.cadence, Cadence::Quarterly);
        let names: Vec<_> = list_for_customer(&pool, &acme.id)
            .await
            .unwrap()
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert_eq!(
            names,
            ["Bi-Weekly Engineering", "Quarterly Business Review"]
        );

        let updated = update(&pool, &qbr.id, input("QBR", Cadence::Custom))
            .await
            .unwrap();
        assert_eq!(updated.name, "QBR");
        assert_eq!(updated.cadence, Cadence::Custom);

        assert!(matches!(
            create(&pool, &acme.id, input("", Cadence::Weekly)).await,
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            create(&pool, "missing", input("X", Cadence::Weekly)).await,
            Err(AppError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn cadence_round_trips_as_text() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = create(&pool, &acme.id, input("One-off workshop", Cadence::OneOff))
            .await
            .unwrap();
        let raw: String = sqlx::query_scalar("SELECT cadence FROM meeting_series WHERE id = ?")
            .bind(&s.id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(raw, "OneOff");
        assert_eq!(serde_json::to_value(Cadence::BiWeekly).unwrap(), "BiWeekly");
    }

    #[tokio::test]
    async fn delete_cascades_to_meetings_and_links() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let dana = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        set_stakeholders(&pool, &s.id, vec![sh(&dana.id, StakeholderRole::Attendee)])
            .await
            .unwrap();
        delete(&pool, &s.id).await.unwrap();
        assert!(get(&pool, &s.id).await.is_err());
        assert!(crate::domain::meeting::get(&pool, &m.id).await.is_err());
        let live: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM series_contact WHERE deleted_at IS NULL")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(live, 0);
        // The contact itself survives.
        assert!(crate::domain::contact::get(&pool, &dana.id).await.is_ok());
    }

    #[tokio::test]
    async fn set_stakeholders_diffs_rows() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let a = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let b = fixtures::contact(&pool, &acme.id, "Ravi Menon").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;

        let first = set_stakeholders(
            &pool,
            &s.id,
            vec![
                sh(&a.id, StakeholderRole::PointOfContact),
                sh(&b.id, StakeholderRole::Stakeholder),
            ],
        )
        .await
        .unwrap();
        assert_eq!(first.len(), 2);
        let a_row = first.iter().find(|r| r.contact_id == a.id).unwrap().clone();

        // Unchanged entries keep their row untouched; removed ones go away.
        let second = set_stakeholders(
            &pool,
            &s.id,
            vec![sh(&a.id, StakeholderRole::PointOfContact)],
        )
        .await
        .unwrap();
        assert_eq!(second, vec![a_row.clone()]);

        // Re-adding revives the old row with the same id.
        let b_id_before = first
            .iter()
            .find(|r| r.contact_id == b.id)
            .unwrap()
            .id
            .clone();
        let third = set_stakeholders(
            &pool,
            &s.id,
            vec![
                sh(&a.id, StakeholderRole::Attendee),
                sh(&b.id, StakeholderRole::Attendee),
            ],
        )
        .await
        .unwrap();
        let b_row = third.iter().find(|r| r.contact_id == b.id).unwrap();
        assert_eq!(b_row.id, b_id_before);
        assert!(third.iter().all(|r| r.role == StakeholderRole::Attendee));
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM series_contact")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(total, 2);
    }

    #[tokio::test]
    async fn links_reject_foreign_and_duplicate_contacts() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let globex = fixtures::customer(&pool, "Globex Health", "GLX").await;
        let ours = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let theirs = fixtures::contact(&pool, &globex.id, "Mia Chen").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;

        let foreign = set_stakeholders(
            &pool,
            &s.id,
            vec![sh(&theirs.id, StakeholderRole::Stakeholder)],
        )
        .await;
        assert!(matches!(foreign, Err(AppError::Validation(_))));
        let dup = set_distribution(&pool, &s.id, vec![ours.id.clone(), ours.id.clone()]).await;
        assert!(matches!(dup, Err(AppError::Validation(_))));
    }

    #[tokio::test]
    async fn set_distribution_diffs_rows() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let a = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let b = fixtures::contact(&pool, &acme.id, "Ravi Menon").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;

        let first = set_distribution(&pool, &s.id, vec![a.id.clone(), b.id.clone()])
            .await
            .unwrap();
        assert_eq!(first.len(), 2);
        let second = set_distribution(&pool, &s.id, vec![b.id.clone()])
            .await
            .unwrap();
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].contact_id, b.id);
        let third = set_distribution(&pool, &s.id, vec![a.id.clone(), b.id.clone()])
            .await
            .unwrap();
        let a_first = first.iter().find(|r| r.contact_id == a.id).unwrap();
        assert!(third.iter().any(|r| r.id == a_first.id));
        assert!(
            set_distribution(&pool, &s.id, vec![])
                .await
                .unwrap()
                .is_empty()
        );
    }
}
