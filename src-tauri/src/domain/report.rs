//! Minutes report versions and their distribution history.

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::domain::series;
use crate::error::{AppError, AppResult};
use crate::util::{new_id, now};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct MinutesReport {
    pub id: String,
    pub meeting_id: String,
    pub version: i64,
    pub pdf_path: String,
    /// Set by sync (see `sync::files`).
    #[serde(default)]
    pub pdf_sha256: Option<String>,
    pub generated_at: String,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
pub enum SendMethod {
    #[sqlx(rename = "SMTP")]
    #[serde(rename = "SMTP")]
    Smtp,
    MailClient,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[sqlx(rename_all = "PascalCase")]
pub enum SendStatus {
    Sent,
    Drafted,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct Distribution {
    pub id: String,
    pub report_id: String,
    pub contact_id: String,
    pub email: String,
    pub sent_at: String,
    pub method: SendMethod,
    pub status: SendStatus,
    pub error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReportView {
    #[serde(flatten)]
    pub report: MinutesReport,
    pub file_name: String,
    /// Newest first.
    pub distributions: Vec<Distribution>,
    /// The PDF is on this device (with sync, it can still be on its way).
    pub on_disk: bool,
}

/// `{CustomerShort}_{SeriesName}_{YYYY-MM-DD}_Minutes_v{n}.pdf`, with the
/// series name reduced to letters, digits and hyphens so it is safe everywhere.
pub fn file_name(short_code: &str, series_name: &str, date_iso: &str, version: i64) -> String {
    let series = slug(series_name);
    format!("{short_code}_{series}_{date_iso}_Minutes_v{version}.pdf")
}

/// `{CustomerShort}_{SeriesName}_{YYYY-MM-DD}_Action-Items.pdf`.
pub fn action_items_file_name(short_code: &str, series_name: &str, date_iso: &str) -> String {
    let series = slug(series_name);
    format!("{short_code}_{series}_{date_iso}_Action-Items.pdf")
}

fn slug(series_name: &str) -> String {
    let mut series = String::new();
    for word in series_name.split(|c: char| !c.is_alphanumeric()) {
        if word.is_empty() {
            continue;
        }
        if !series.is_empty() {
            series.push('-');
        }
        series.push_str(word);
    }
    if series.is_empty() {
        series.push_str("Series");
    }
    series
}

fn view(report: MinutesReport, distributions: Vec<Distribution>) -> ReportView {
    let file_name = report
        .pdf_path
        .rsplit('/')
        .next()
        .unwrap_or(&report.pdf_path)
        .to_string();
    ReportView {
        distributions: distributions
            .into_iter()
            .filter(|d| d.report_id == report.id)
            .collect(),
        file_name,
        on_disk: true,
        report,
    }
}

/// Newest version first.
pub async fn list_for_meeting(pool: &SqlitePool, meeting_id: &str) -> AppResult<Vec<ReportView>> {
    let reports: Vec<MinutesReport> = sqlx::query_as(
        "SELECT * FROM minutes_report WHERE meeting_id = ? AND deleted_at IS NULL
         ORDER BY version DESC",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await?;
    let distributions: Vec<Distribution> = sqlx::query_as(
        "SELECT d.* FROM distribution d JOIN minutes_report r ON r.id = d.report_id
         WHERE r.meeting_id = ? AND d.deleted_at IS NULL ORDER BY d.sent_at DESC, d.email",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await?;
    Ok(reports
        .into_iter()
        .map(|r| view(r, distributions.clone()))
        .collect())
}

pub async fn get(pool: &SqlitePool, id: &str) -> AppResult<ReportView> {
    let meeting_id: String = sqlx::query_scalar(
        "SELECT meeting_id FROM minutes_report WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound("Report"))?;
    list_for_meeting(pool, &meeting_id)
        .await?
        .into_iter()
        .find(|r| r.report.id == id)
        .ok_or(AppError::NotFound("Report"))
}

/// Versions count every report ever made for the meeting, so none is reused.
pub async fn next_version(pool: &SqlitePool, meeting_id: &str) -> AppResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(MAX(version), 0) + 1 FROM minutes_report WHERE meeting_id = ?",
    )
    .bind(meeting_id)
    .fetch_one(pool)
    .await?)
}

pub async fn insert(
    pool: &SqlitePool,
    meeting_id: &str,
    version: i64,
    pdf_path: &str,
) -> AppResult<ReportView> {
    let id = new_id();
    let now = now();
    sqlx::query(
        "INSERT INTO minutes_report (id, meeting_id, version, pdf_path, generated_at, created_at,
                                     updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?5)",
    )
    .bind(&id)
    .bind(meeting_id)
    .bind(version)
    .bind(pdf_path)
    .bind(&now)
    .execute(pool)
    .await?;
    get(pool, &id).await
}

/// A recipient resolved for sending: live contact of the meeting's customer
/// with an email address.
#[derive(Debug, Clone, PartialEq)]
pub struct Recipient {
    pub contact_id: String,
    pub name: String,
    pub email: String,
}

pub async fn resolve_recipients(
    pool: &SqlitePool,
    report: &ReportView,
    contact_ids: &[String],
) -> AppResult<Vec<Recipient>> {
    if contact_ids.is_empty() {
        return Err(AppError::Validation("Pick at least one recipient".into()));
    }
    let customer_id: String = sqlx::query_scalar(
        "SELECT s.customer_id FROM meeting m JOIN meeting_series s ON s.id = m.series_id
         WHERE m.id = ?",
    )
    .bind(&report.report.meeting_id)
    .fetch_one(pool)
    .await?;
    let ids: Vec<&str> = contact_ids.iter().map(String::as_str).collect();
    series::ensure_contacts_belong(pool, &customer_id, &ids).await?;
    let mut out = Vec::new();
    for id in contact_ids {
        let (name, email): (String, String) =
            sqlx::query_as("SELECT full_name, email FROM contact WHERE id = ?")
                .bind(id)
                .fetch_one(pool)
                .await?;
        if email.is_empty() {
            return Err(AppError::Validation(format!(
                "{name} has no email address; add one to their contact first"
            )));
        }
        out.push(Recipient {
            contact_id: id.clone(),
            name,
            email,
        });
    }
    Ok(out)
}

pub async fn record(
    pool: &SqlitePool,
    report_id: &str,
    recipients: &[Recipient],
    method: SendMethod,
    status: SendStatus,
    error: Option<&str>,
) -> AppResult<ReportView> {
    let now = now();
    let mut tx = pool.begin().await?;
    for r in recipients {
        sqlx::query(
            "INSERT INTO distribution (id, report_id, contact_id, email, sent_at, method, status,
                                       error, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?5, ?5)",
        )
        .bind(new_id())
        .bind(report_id)
        .bind(&r.contact_id)
        .bind(&r.email)
        .bind(&now)
        .bind(method)
        .bind(status)
        .bind(error)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    get(pool, report_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::fixtures;

    #[test]
    fn file_names_follow_the_brief() {
        assert_eq!(
            file_name("ACME", "Quarterly Business Review", "2026-10-15", 1),
            "ACME_Quarterly-Business-Review_2026-10-15_Minutes_v1.pdf"
        );
        assert_eq!(
            file_name("ACME", "Bi-Weekly / Eng: #2", "2026-10-15", 3),
            "ACME_Bi-Weekly-Eng-2_2026-10-15_Minutes_v3.pdf"
        );
        assert_eq!(
            file_name("ACME", "///", "2026-10-15", 1),
            "ACME_Series_2026-10-15_Minutes_v1.pdf"
        );
    }

    #[tokio::test]
    async fn versions_and_distribution_history() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let mut dana = crate::domain::contact::ContactInput {
            team: crate::domain::contact::Team::Customer,
            full_name: "Dana Whitfield".into(),
            organization: String::new(),
            title: String::new(),
            email: "dana@acme.example".into(),
            phone: String::new(),
            notes: String::new(),
        };
        let dana_c = crate::domain::contact::create(&pool, &acme.id, dana.clone())
            .await
            .unwrap();
        dana.full_name = "No Email".into();
        dana.email = String::new();
        let silent = crate::domain::contact::create(&pool, &acme.id, dana)
            .await
            .unwrap();

        assert_eq!(next_version(&pool, &m.id).await.unwrap(), 1);
        let v1 = insert(&pool, &m.id, 1, "media/reports/x/ACME_QBR_v1.pdf")
            .await
            .unwrap();
        assert_eq!(v1.file_name, "ACME_QBR_v1.pdf");
        insert(&pool, &m.id, 2, "media/reports/x/ACME_QBR_v2.pdf")
            .await
            .unwrap();
        assert_eq!(next_version(&pool, &m.id).await.unwrap(), 3);
        let list = list_for_meeting(&pool, &m.id).await.unwrap();
        assert_eq!(
            list.iter().map(|r| r.report.version).collect::<Vec<_>>(),
            [2, 1]
        );

        let recipients = resolve_recipients(&pool, &v1, std::slice::from_ref(&dana_c.id))
            .await
            .unwrap();
        assert_eq!(recipients[0].email, "dana@acme.example");
        let after = record(
            &pool,
            &v1.report.id,
            &recipients,
            SendMethod::Smtp,
            SendStatus::Sent,
            None,
        )
        .await
        .unwrap();
        assert_eq!(after.distributions.len(), 1);
        assert_eq!(after.distributions[0].method, SendMethod::Smtp);
        let raw: String = sqlx::query_scalar("SELECT method FROM distribution")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(raw, "SMTP");

        assert!(matches!(
            resolve_recipients(&pool, &v1, &[silent.id]).await,
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            resolve_recipients(&pool, &v1, &[]).await,
            Err(AppError::Validation(_))
        ));
    }
}
