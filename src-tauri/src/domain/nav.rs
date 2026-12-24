//! The sidebar tree: customers, their series and each series' meetings.

use std::collections::HashMap;

use serde::Serialize;
use sqlx::{AssertSqlSafe, FromRow, SqlitePool};

use crate::domain::meeting::MeetingStatus;
use crate::domain::series::Cadence;
use crate::error::AppResult;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NavCustomer {
    pub id: String,
    pub name: String,
    pub short_code: String,
    pub contact_count: i64,
    pub series: Vec<NavSeries>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NavSeries {
    pub id: String,
    pub name: String,
    pub cadence: Cadence,
    /// None means the default color (red).
    pub color: Option<String>,
    /// A one-off meeting's hidden series: listed under "One-off meetings".
    pub one_off: bool,
    pub meetings: Vec<NavMeeting>,
}

#[derive(Debug, Clone, PartialEq, Serialize, FromRow)]
pub struct NavMeeting {
    pub id: String,
    pub title: String,
    pub scheduled_at: String,
    pub status: MeetingStatus,
    /// Running on another device (seen through sync), not this one.
    pub elsewhere: bool,
}

#[derive(FromRow)]
struct CustomerRow {
    id: String,
    name: String,
    short_code: String,
    contact_count: i64,
}

#[derive(FromRow)]
struct SeriesRow {
    id: String,
    customer_id: String,
    name: String,
    cadence: Cadence,
    color: Option<String>,
    one_off: bool,
}

#[derive(FromRow)]
struct MeetingRow {
    series_id: String,
    #[sqlx(flatten)]
    meeting: NavMeeting,
}

/// Three flat queries assembled in memory, so cost does not grow with depth.
pub async fn tree(pool: &SqlitePool) -> AppResult<Vec<NavCustomer>> {
    let customers: Vec<CustomerRow> = sqlx::query_as(
        "SELECT c.id, c.name, c.short_code,
                (SELECT COUNT(*) FROM contact k
                 WHERE (k.customer_id = c.id OR k.customer_id IS NULL)
                   AND k.deleted_at IS NULL) AS contact_count
         FROM customer c WHERE c.deleted_at IS NULL ORDER BY c.name COLLATE NOCASE",
    )
    .fetch_all(pool)
    .await?;
    let series: Vec<SeriesRow> = sqlx::query_as(
        "SELECT id, customer_id, name, cadence, color, one_off FROM meeting_series
         WHERE deleted_at IS NULL ORDER BY name COLLATE NOCASE",
    )
    .fetch_all(pool)
    .await?;
    let meetings: Vec<MeetingRow> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT id, series_id, title, scheduled_at, status, ({}) AS elsewhere FROM meeting
             WHERE deleted_at IS NULL ORDER BY scheduled_at DESC",
        super::meeting::ELSEWHERE
    )))
    .fetch_all(pool)
    .await?;

    let mut meetings_by_series: HashMap<String, Vec<NavMeeting>> = HashMap::new();
    for m in meetings {
        meetings_by_series
            .entry(m.series_id)
            .or_default()
            .push(m.meeting);
    }
    let mut series_by_customer: HashMap<String, Vec<NavSeries>> = HashMap::new();
    for s in series {
        let meetings = meetings_by_series.remove(&s.id).unwrap_or_default();
        series_by_customer
            .entry(s.customer_id)
            .or_default()
            .push(NavSeries {
                id: s.id,
                name: s.name,
                cadence: s.cadence,
                color: s.color,
                one_off: s.one_off,
                meetings,
            });
    }
    Ok(customers
        .into_iter()
        .map(|c| NavCustomer {
            series: series_by_customer.remove(&c.id).unwrap_or_default(),
            id: c.id,
            name: c.name,
            short_code: c.short_code,
            contact_count: c.contact_count,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::{fixtures, meeting};

    #[tokio::test]
    async fn builds_nested_tree_without_deleted_rows() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let globex = fixtures::customer(&pool, "Globex Health", "GLX").await;
        fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        fixtures::contact(&pool, &acme.id, "Ravi Menon").await;
        let qbr = fixtures::series(&pool, &acme.id, "Quarterly Business Review").await;
        let eng = fixtures::series(&pool, &acme.id, "Bi-Weekly Engineering").await;
        let july = fixtures::meeting(&pool, &qbr.id, "2026-07-14T14:00:00Z").await;
        let oct = fixtures::meeting(&pool, &qbr.id, "2026-10-15T14:00:00Z").await;
        let gone = fixtures::meeting(&pool, &qbr.id, "2026-11-15T14:00:00Z").await;
        meeting::delete(&pool, &gone.id).await.unwrap();

        let t = tree(&pool).await.unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].name, "Acme Logistics");
        assert_eq!(t[0].contact_count, 2);
        let series_names: Vec<_> = t[0].series.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            series_names,
            ["Bi-Weekly Engineering", "Quarterly Business Review"]
        );
        assert_eq!(t[0].series[0].id, eng.id);
        let meeting_ids: Vec<_> = t[0].series[1]
            .meetings
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(meeting_ids, [oct.id.as_str(), july.id.as_str()]);
        assert_eq!(t[1].id, globex.id);
        assert!(t[1].series.is_empty());
        assert_eq!(t[1].contact_count, 0);
    }
}
