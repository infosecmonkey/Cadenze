//! Minutes reports: assembling content, rendering the PDF, storing versions
//! and sending them. File paths in the database are relative to the profile.

pub mod action_items;
pub mod mail;
pub mod minutes;
pub mod pdf;

use std::path::{Path, PathBuf};

use serde::Deserialize;
use sqlx::SqlitePool;

use crate::domain::report::{self, ReportView, SendMethod, SendStatus};
use crate::error::{AppError, AppResult};
use crate::settings;

pub fn absolute(profile: &Path, relative: &str) -> PathBuf {
    profile.join(relative)
}

/// Marks which reports' PDFs are on this device.
pub fn mark_files(profile: &Path, views: &mut [ReportView]) {
    for v in views {
        v.on_disk =
            crate::sync::files::safe_path(profile, &v.report.pdf_path).is_some_and(|p| p.exists());
    }
}

/// Whether the meeting's recording is on this device (recordings don't sync).
pub fn recording_here(profile: &Path, audio_path: Option<&str>) -> bool {
    audio_path
        .and_then(|rel| crate::sync::files::safe_path(profile, rel))
        .is_some_and(|p| p.exists())
}

/// Renders the meeting's minutes as a new version and stores the PDF.
pub async fn generate(
    pool: &SqlitePool,
    profile: &Path,
    meeting_id: &str,
) -> AppResult<ReportView> {
    let company = crate::settings::load(profile)?.company_name;
    let content = minutes::build(pool, meeting_id)
        .await?
        .with_company(&company);
    let pdf = pdf::render(&content)?;
    let version = report::next_version(pool, meeting_id).await?;
    let name = report::file_name(
        &content.short_code,
        &content.series,
        &content.date_iso,
        version,
    );
    let relative = format!("media/reports/{meeting_id}/{name}");
    let path = absolute(profile, &relative);
    std::fs::create_dir_all(path.parent().expect("has parent"))?;
    std::fs::write(&path, pdf)?;
    report::insert(pool, meeting_id, version, &relative)
        .await
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&path);
        })
}

#[derive(Debug, Clone, Deserialize)]
pub struct SendRequest {
    pub contact_ids: Vec<String>,
    pub subject: String,
    pub body: String,
    pub method: SendMethod,
}

pub struct SendOutcome {
    pub report: ReportView,
    /// For MailClient: the draft to open in the mail app.
    pub draft: Option<PathBuf>,
}

/// Sends (or drafts, or records) one report version to the chosen contacts.
/// Every attempt is recorded per recipient, including SMTP failures.
pub async fn send(
    pool: &SqlitePool,
    profile: &Path,
    report_id: &str,
    req: SendRequest,
) -> AppResult<SendOutcome> {
    let view = report::get(pool, report_id).await?;
    let recipients = report::resolve_recipients(pool, &view, &req.contact_ids).await?;
    if req.method == SendMethod::Manual {
        let report = report::record(
            pool,
            report_id,
            &recipients,
            SendMethod::Manual,
            SendStatus::Sent,
            None,
        )
        .await?;
        return Ok(SendOutcome {
            report,
            draft: None,
        });
    }

    let settings = settings::load(profile)?;
    let attachment = std::fs::read(absolute(profile, &view.report.pdf_path)).map_err(|e| {
        AppError::Validation(format!(
            "The PDF for version {} is missing: {e}",
            view.report.version
        ))
    })?;
    let message = mail::build(mail::Outgoing {
        settings: &settings,
        recipients: &recipients,
        subject: req.subject.trim(),
        body: &req.body,
        attachment: Some((&view.file_name, attachment)),
    })?;

    match req.method {
        SendMethod::Smtp => {
            let password = settings::smtp_password(&settings.smtp)?;
            match mail::send_smtp(&settings, password, message).await {
                Ok(()) => {
                    let report = report::record(
                        pool,
                        report_id,
                        &recipients,
                        SendMethod::Smtp,
                        SendStatus::Sent,
                        None,
                    )
                    .await?;
                    Ok(SendOutcome {
                        report,
                        draft: None,
                    })
                }
                Err(e) => {
                    let msg = e.to_string();
                    report::record(
                        pool,
                        report_id,
                        &recipients,
                        SendMethod::Smtp,
                        SendStatus::Failed,
                        Some(&msg),
                    )
                    .await?;
                    Err(e)
                }
            }
        }
        SendMethod::MailClient => {
            let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
            let path = absolute(
                profile,
                &format!(
                    "media/drafts/{}_{stamp}.eml",
                    view.file_name.trim_end_matches(".pdf")
                ),
            );
            std::fs::create_dir_all(path.parent().expect("has parent"))?;
            std::fs::write(&path, mail::draft(&message))?;
            let report = report::record(
                pool,
                report_id,
                &recipients,
                SendMethod::MailClient,
                SendStatus::Drafted,
                None,
            )
            .await?;
            Ok(SendOutcome {
                report,
                draft: Some(path),
            })
        }
        SendMethod::Manual => unreachable!("handled above"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::contact::{self, ContactInput, Team};
    use crate::domain::fixtures;

    fn temp_profile() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fm-profile-{}", crate::util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn generates_versions_and_records_sends() {
        let pool = test_pool().await;
        let profile = temp_profile();
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let dana = contact::create(
            &pool,
            &acme.id,
            ContactInput {
                team: Team::Customer,
                full_name: "Dana Whitfield".into(),
                organization: String::new(),
                title: "IT Director".into(),
                email: "dana@acme.example".into(),
                phone: String::new(),
                notes: String::new(),
            },
        )
        .await
        .unwrap();
        let s = fixtures::series(&pool, &acme.id, "Quarterly Business Review").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        crate::domain::roll_call::add_attendee(&pool, &m.id, &dana.id)
            .await
            .unwrap();
        fixtures::task(&pool, &m.id, "Upgrade firewall firmware").await;

        let v1 = generate(&pool, &profile, &m.id).await.unwrap();
        let v2 = generate(&pool, &profile, &m.id).await.unwrap();
        assert_eq!((v1.report.version, v2.report.version), (1, 2));
        assert!(v2.file_name.starts_with("ACME_Quarterly-Business-Review_"));
        assert!(v2.file_name.ends_with("_Minutes_v2.pdf"));
        let bytes = std::fs::read(absolute(&profile, &v1.report.pdf_path)).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));

        // Manual: recorded as sent, no settings needed.
        let req = |method| SendRequest {
            contact_ids: vec![dana.id.clone()],
            subject: "Minutes".into(),
            body: "Attached.".into(),
            method,
        };
        let out = send(&pool, &profile, &v1.report.id, req(SendMethod::Manual))
            .await
            .unwrap();
        assert_eq!(out.report.distributions[0].status, SendStatus::Sent);

        // Mail client: needs a sender, then writes an Outlook draft.
        assert!(
            send(&pool, &profile, &v2.report.id, req(SendMethod::MailClient))
                .await
                .is_err()
        );
        let st = settings::Settings {
            sender_name: "Sam Rivera".into(),
            sender_email: "sam@yourco.example".into(),
            ..Default::default()
        };
        settings::save(&profile, &st).unwrap();
        let out = send(&pool, &profile, &v2.report.id, req(SendMethod::MailClient))
            .await
            .unwrap();
        let draft = std::fs::read_to_string(out.draft.unwrap()).unwrap();
        assert!(draft.starts_with("X-Unsent: 1"));
        assert_eq!(out.report.distributions[0].status, SendStatus::Drafted);

        // SMTP without a server configured fails cleanly.
        assert!(
            send(&pool, &profile, &v2.report.id, req(SendMethod::Smtp))
                .await
                .is_err()
        );

        std::fs::remove_dir_all(profile).unwrap();
    }
}
