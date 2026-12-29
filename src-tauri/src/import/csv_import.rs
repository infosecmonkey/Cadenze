//! CSV import of tasks and notes: templates, a validated preview, and a
//! commit that runs only on a clean file, after a safety backup.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::domain::contact::{self, ContactInput, Team};
use crate::domain::task::{self, Level, TaskInput, TaskStatus};
use crate::domain::{customer, meeting, series};
use crate::error::{AppError, AppResult};
use crate::settings::Settings;
use crate::util::{self, now};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CsvKind {
    Tasks,
    Notes,
}

pub const TASK_COLUMNS: [&str; 9] = [
    "title",
    "description",
    "severity",
    "criticality",
    "status",
    "due_date",
    "primary_assignee_email",
    "secondary_assignee_emails",
    "percent_complete",
];
pub const NOTE_COLUMNS: [&str; 1] = ["body"];

/// A header row plus one fictional example row.
pub fn template(kind: CsvKind) -> String {
    match kind {
        CsvKind::Tasks => format!(
            "{}\n\"Upgrade firewall firmware\",\"Lab test first, then production\",High,Medium,In progress,2026-11-15,dana@example.com,ravi@example.com;lena@example.com,40\n",
            TASK_COLUMNS.join(",")
        ),
        CsvKind::Notes => format!(
            "{}\n\"Change freeze starts Dec 12. Help desk to be briefed.\"\n",
            NOTE_COLUMNS.join(",")
        ),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaskRow {
    pub line: u64,
    pub title: String,
    pub description: String,
    pub severity: Level,
    pub criticality: Level,
    pub status: TaskStatus,
    pub due_date: Option<String>,
    pub primary_email: Option<String>,
    pub secondary_emails: Vec<String>,
    pub percent_complete: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NoteRow {
    pub line: u64,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RowError {
    pub line: u64,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Parsed {
    pub tasks: Vec<TaskRow>,
    pub notes: Vec<NoteRow>,
    pub errors: Vec<RowError>,
}

fn level(s: &str) -> Result<Level, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "" | "medium" => Ok(Level::Medium),
        "low" => Ok(Level::Low),
        "high" => Ok(Level::High),
        "critical" => Ok(Level::Critical),
        other => Err(format!("\"{other}\" is not Low, Medium, High or Critical")),
    }
}

fn status(s: &str) -> Result<TaskStatus, String> {
    let key: String = s
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    match key.as_str() {
        "" | "open" => Ok(TaskStatus::Open),
        "inprogress" => Ok(TaskStatus::InProgress),
        "pending" => Ok(TaskStatus::Pending),
        "delayed" => Ok(TaskStatus::Delayed),
        "closed" | "done" => Ok(TaskStatus::Closed),
        _ => Err(format!(
            "\"{}\" is not Open, In progress, Pending, Delayed or Closed",
            s.trim()
        )),
    }
}

/// YYYY-MM-DD, or M/D/YYYY as Excel writes it in the US.
fn date(s: &str) -> Result<Option<String>, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    // A time may follow the date: "2026-11-05 14:30".
    let (day, time) = match s.split_once(' ') {
        Some((d, t)) => (d, Some(t)),
        None => (s, None),
    };
    let day = NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(day, "%m/%d/%Y"))
        .map_err(|_| format!("\"{s}\" is not a date (use YYYY-MM-DD, optionally with HH:MM)"))?;
    match time {
        None => Ok(Some(day.to_string())),
        Some(t) => crate::domain::task::parse_time(t)
            .map(|t| Some(format!("{day} {t}")))
            .ok_or_else(|| format!("\"{s}\" has a time that isn't HH:MM")),
    }
}

fn percent(s: &str) -> Result<i64, String> {
    let t = s.trim().trim_end_matches('%').trim();
    if t.is_empty() {
        return Ok(0);
    }
    match t.parse::<i64>() {
        Ok(n) if (0..=100).contains(&n) => Ok(n),
        _ => Err(format!(
            "\"{}\" is not a percentage from 0 to 100",
            s.trim()
        )),
    }
}

fn email(s: &str) -> Result<Option<String>, String> {
    match util::email(s) {
        Ok(e) if e.is_empty() => Ok(None),
        Ok(e) => Ok(Some(e.to_ascii_lowercase())),
        Err(e) => Err(e.to_string()),
    }
}

/// Parses and validates a whole file. Column names are matched case-
/// insensitively; unknown columns are ignored; blank lines are skipped.
pub fn parse(kind: CsvKind, text: &str) -> Parsed {
    let mut out = Parsed::default();
    let text = text.trim_start_matches('\u{feff}');
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = match reader.headers() {
        Ok(h) => h.iter().map(|h| h.trim().to_ascii_lowercase()).collect(),
        Err(e) => {
            out.errors.push(RowError {
                line: 1,
                message: format!("Unreadable header: {e}"),
            });
            return out;
        }
    };
    let required = match kind {
        CsvKind::Tasks => "title",
        CsvKind::Notes => "body",
    };
    if !headers.iter().any(|h| h == required) {
        out.errors.push(RowError {
            line: 1,
            message: format!(
                "Missing the \"{required}\" column. Download the template for the expected columns."
            ),
        });
        return out;
    }
    let col = |name: &str| headers.iter().position(|h| h == name);
    // The line as a spreadsheet shows it. The csv crate's own line count
    // skips blank lines, so count newlines up to the record's byte offset.
    // A record's offset can point at blank lines skipped before it; step over them.
    let line_at = |byte: u64| {
        let bytes = text.as_bytes();
        let mut start = (byte as usize).min(bytes.len());
        while start < bytes.len() && (bytes[start] == b'\n' || bytes[start] == b'\r') {
            start += 1;
        }
        bytes[..start].iter().filter(|b| **b == b'\n').count() as u64 + 1
    };

    for record in reader.records() {
        let record = match record {
            Ok(r) => r,
            Err(e) => {
                let line = e.position().map_or(0, |p| line_at(p.byte()));
                out.errors.push(RowError {
                    line,
                    message: format!("Unreadable row: {e}"),
                });
                continue;
            }
        };
        let line = record.position().map_or(0, |p| line_at(p.byte()));
        if record.iter().all(|f| f.trim().is_empty()) {
            continue;
        }
        let get = |name: &str| {
            col(name)
                .and_then(|i| record.get(i))
                .unwrap_or("")
                .to_string()
        };
        let mut problems = Vec::new();
        let mut check = |r: Result<(), String>| {
            if let Err(e) = r {
                problems.push(e);
            }
        };

        match kind {
            CsvKind::Notes => {
                let body = get("body");
                if body.trim().is_empty() {
                    check(Err("The note is empty".into()));
                }
                if problems.is_empty() {
                    out.notes.push(NoteRow { line, body });
                }
            }
            CsvKind::Tasks => {
                let title = get("title");
                if title.trim().is_empty() {
                    check(Err("Title is required".into()));
                }
                let severity = level(&get("severity")).map_err(|e| format!("Severity: {e}"));
                let criticality =
                    level(&get("criticality")).map_err(|e| format!("Criticality: {e}"));
                let st = status(&get("status")).map_err(|e| format!("Status: {e}"));
                let due = date(&get("due_date")).map_err(|e| format!("Due date: {e}"));
                let pct =
                    percent(&get("percent_complete")).map_err(|e| format!("Percent complete: {e}"));
                let primary = email(&get("primary_assignee_email"))
                    .map_err(|e| format!("Primary assignee: {e}"));
                let mut secondary = Vec::new();
                for part in get("secondary_assignee_emails").split([';', ',']) {
                    match email(part) {
                        Ok(Some(e)) if !secondary.contains(&e) => secondary.push(e),
                        Ok(_) => {}
                        Err(e) => problems.push(format!("Secondary assignee: {e}")),
                    }
                }
                for r in [
                    severity.as_ref().err(),
                    criticality.as_ref().err(),
                    st.as_ref().err(),
                    due.as_ref().err(),
                    pct.as_ref().err(),
                    primary.as_ref().err(),
                ]
                .into_iter()
                .flatten()
                {
                    problems.push(r.clone());
                }
                if let Ok(None) = primary
                    && !secondary.is_empty()
                {
                    problems.push("Secondary assignees need a primary assignee".into());
                }
                if problems.is_empty() {
                    let primary = primary.unwrap();
                    secondary.retain(|e| Some(e) != primary.as_ref());
                    out.tasks.push(TaskRow {
                        line,
                        title: title.trim().to_string(),
                        description: get("description").trim().to_string(),
                        severity: severity.unwrap(),
                        criticality: criticality.unwrap(),
                        status: st.unwrap(),
                        due_date: due.unwrap(),
                        primary_email: primary,
                        secondary_emails: secondary,
                        percent_complete: pct.unwrap(),
                    });
                }
            }
        }
        out.errors.extend(
            problems
                .into_iter()
                .map(|message| RowError { line, message }),
        );
    }
    if out.tasks.is_empty() && out.notes.is_empty() && out.errors.is_empty() {
        out.errors.push(RowError {
            line: 2,
            message: "The file has no rows to import".into(),
        });
    }
    out
}

/// Where rows go: tasks belong to the series (and optionally the meeting
/// they are imported into); notes need a meeting.
#[derive(Debug, Clone, Deserialize)]
pub struct Target {
    pub series_id: String,
    pub meeting_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UnmatchedEmail {
    pub email: String,
    pub lines: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Preview {
    pub kind: CsvKind,
    #[serde(flatten)]
    pub parsed: Parsed,
    /// Assignee emails that match a contact: email -> name.
    pub matched: BTreeMap<String, String>,
    pub unmatched: Vec<UnmatchedEmail>,
}

async fn check_target(
    pool: &SqlitePool,
    kind: CsvKind,
    target: &Target,
) -> AppResult<series::MeetingSeries> {
    let s = series::get(pool, &target.series_id).await?;
    match &target.meeting_id {
        Some(mid) => {
            if meeting::get(pool, mid).await?.series_id != s.id {
                return Err(AppError::Validation(
                    "That meeting is not in this series".into(),
                ));
            }
        }
        None if kind == CsvKind::Notes => {
            return Err(AppError::Validation(
                "Notes are imported into a meeting".into(),
            ));
        }
        None => {}
    }
    Ok(s)
}

/// Live contacts of the customer (and shared ones) by lowercased email.
async fn by_email(
    pool: &SqlitePool,
    customer_id: &str,
) -> AppResult<HashMap<String, contact::Contact>> {
    Ok(contact::list_for_customer(pool, customer_id)
        .await?
        .into_iter()
        .filter(|c| !c.email.is_empty())
        .map(|c| (c.email.to_ascii_lowercase(), c))
        .collect())
}

pub async fn preview(
    pool: &SqlitePool,
    kind: CsvKind,
    target: &Target,
    text: &str,
) -> AppResult<Preview> {
    let s = check_target(pool, kind, target).await?;
    let parsed = parse(kind, text);
    let known = by_email(pool, &s.customer_id).await?;
    let mut matched = BTreeMap::new();
    let mut unmatched: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    for t in &parsed.tasks {
        for e in t.primary_email.iter().chain(&t.secondary_emails) {
            match known.get(e) {
                Some(c) => {
                    matched.insert(e.clone(), c.full_name.clone());
                }
                None => unmatched.entry(e.clone()).or_default().push(t.line),
            }
        }
    }
    Ok(Preview {
        kind,
        parsed,
        matched,
        unmatched: unmatched
            .into_iter()
            .map(|(email, lines)| UnmatchedEmail { email, lines })
            .collect(),
    })
}

/// What to do with an email that matched no contact.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind")]
pub enum EmailMapping {
    /// Use this existing contact.
    Existing { contact_id: String },
    /// Create a contact for the customer with this email.
    Create { full_name: String, team: Team },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImportSummary {
    pub created: usize,
    pub contacts_created: usize,
    /// The safety backup taken first.
    pub backup: Option<String>,
}

pub async fn commit(
    pool: &SqlitePool,
    profile: &Path,
    settings: &Settings,
    kind: CsvKind,
    target: &Target,
    text: &str,
    mappings: HashMap<String, EmailMapping>,
) -> AppResult<ImportSummary> {
    let preview = preview(pool, kind, target, text).await?;
    if !preview.parsed.errors.is_empty() {
        return Err(AppError::Validation(format!(
            "Fix the {} problem(s) in the file first",
            preview.parsed.errors.len()
        )));
    }
    let mappings: HashMap<String, EmailMapping> = mappings
        .into_iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v))
        .collect();
    if let Some(missing) = preview
        .unmatched
        .iter()
        .find(|u| !mappings.contains_key(&u.email))
    {
        return Err(AppError::Validation(format!(
            "Choose a contact for {} first",
            missing.email
        )));
    }
    let s = series::get(pool, &target.series_id).await?;
    let c = customer::get(pool, &s.customer_id).await?;
    let mut known: HashMap<String, String> = by_email(pool, &c.id)
        .await?
        .into_iter()
        .map(|(e, contact)| (e, contact.id))
        .collect();
    // Mapped contacts must belong to the customer (or be shared).
    let existing: Vec<&str> = mappings
        .values()
        .filter_map(|m| match m {
            EmailMapping::Existing { contact_id } => Some(contact_id.as_str()),
            EmailMapping::Create { .. } => None,
        })
        .collect();
    series::ensure_contacts_belong(pool, &c.id, &existing)
        .await
        .or_else(|e| match e {
            AppError::Validation(m) if m.contains("listed twice") => Ok(()),
            e => Err(e),
        })?;

    let backup = crate::backup::run(pool, profile, settings, "before-import").await?;

    // New contacts first (each validated by the normal contact rules).
    let mut contacts_created = 0;
    for u in &preview.unmatched {
        let id = match &mappings[&u.email] {
            EmailMapping::Existing { contact_id } => contact_id.clone(),
            EmailMapping::Create { full_name, team } => {
                contacts_created += 1;
                contact::create(
                    pool,
                    &c.id,
                    ContactInput {
                        team: *team,
                        full_name: full_name.clone(),
                        organization: String::new(),
                        title: String::new(),
                        email: u.email.clone(),
                        phone: String::new(),
                        notes: String::new(),
                    },
                )
                .await?
                .id
            }
        };
        known.insert(u.email.clone(), id);
    }

    let now = now();
    let mut tx = pool.begin().await?;
    match kind {
        CsvKind::Tasks => {
            for row in &preview.parsed.tasks {
                let input = TaskInput {
                    title: row.title.clone(),
                    description: row.description.clone(),
                    severity: row.severity,
                    criticality: row.criticality,
                    status: row.status,
                    due_date: row.due_date.clone(),
                    due_time: None,
                }
                .validated_with(&settings.tasks.default_due_time)?;
                let mut pairs: Vec<(&str, bool)> = Vec::new();
                if let Some(p) = &row.primary_email {
                    pairs.push((known[p].as_str(), true));
                }
                for e in &row.secondary_emails {
                    let id = known[e].as_str();
                    if !pairs.iter().any(|(x, _)| *x == id) {
                        pairs.push((id, false));
                    }
                }
                task::insert(
                    &mut tx,
                    &c,
                    &s.id,
                    target.meeting_id.as_deref(),
                    &input,
                    &pairs,
                    row.percent_complete,
                    &now,
                )
                .await?;
            }
        }
        CsvKind::Notes => {
            let meeting_id = target.meeting_id.as_deref().expect("checked");
            for row in &preview.parsed.notes {
                sqlx::query(
                    "INSERT INTO note (id, meeting_id, body, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?4)",
                )
                .bind(util::new_id())
                .bind(meeting_id)
                .bind(row.body.trim())
                .bind(&now)
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    tx.commit().await?;
    Ok(ImportSummary {
        created: preview.parsed.tasks.len() + preview.parsed.notes.len(),
        contacts_created,
        backup: backup.written.first().map(|b| b.path.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::domain::fixtures;

    #[test]
    fn templates_parse_cleanly() {
        let t = parse(CsvKind::Tasks, &template(CsvKind::Tasks));
        assert!(t.errors.is_empty(), "{:?}", t.errors);
        assert_eq!(t.tasks.len(), 1);
        assert_eq!(t.tasks[0].status, TaskStatus::InProgress);
        assert_eq!(
            t.tasks[0].secondary_emails,
            ["ravi@example.com", "lena@example.com"]
        );
        let n = parse(CsvKind::Notes, &template(CsvKind::Notes));
        assert!(n.errors.is_empty());
        assert_eq!(n.notes.len(), 1);
    }

    #[test]
    fn reports_every_problem_with_its_line() {
        let csv = "\u{feff}Title,Severity,Status,Due_Date,percent_complete,primary_assignee_email,secondary_assignee_emails\n\
                   Good one,low,DONE,11/05/2026,50%,A@Example.com,\n\
                   ,urgent,maybe,tomorrow,150,not-an-email,\n\
                   \n\
                   Needs primary,,,,,,b@example.com\n";
        let p = parse(CsvKind::Tasks, csv);
        assert_eq!(p.tasks.len(), 1);
        let t = &p.tasks[0];
        assert_eq!(
            (t.severity, t.status, t.percent_complete),
            (Level::Low, TaskStatus::Closed, 50)
        );
        assert_eq!(t.due_date.as_deref(), Some("2026-11-05"));
        assert_eq!(t.primary_email.as_deref(), Some("a@example.com"));
        let line3: Vec<_> = p.errors.iter().filter(|e| e.line == 3).collect();
        assert_eq!(line3.len(), 6, "{:?}", p.errors);
        assert!(
            p.errors
                .iter()
                .any(|e| e.line == 5 && e.message.contains("need a primary")),
            "{:?}",
            p.errors
        );
    }

    #[test]
    fn missing_required_column_and_empty_files() {
        assert!(
            parse(CsvKind::Tasks, "name\nx\n").errors[0]
                .message
                .contains("\"title\"")
        );
        assert!(
            parse(CsvKind::Notes, "body\n").errors[0]
                .message
                .contains("no rows")
        );
    }

    #[tokio::test]
    async fn preview_maps_emails_and_commit_writes_after_a_backup() {
        let profile = std::env::temp_dir().join(format!("fm-csv-{}", util::new_id()));
        std::fs::create_dir_all(&profile).unwrap();
        let pool = db::open(&profile.join(db::DB_FILE)).await.unwrap();
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let dana = contact::create(
            &pool,
            &acme.id,
            ContactInput {
                team: Team::Customer,
                full_name: "Dana Whitfield".into(),
                organization: String::new(),
                title: String::new(),
                email: "dana@acme.example".into(),
                phone: String::new(),
                notes: String::new(),
            },
        )
        .await
        .unwrap();
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let target = Target {
            series_id: s.id.clone(),
            meeting_id: Some(m.id.clone()),
        };
        let csv = "title,primary_assignee_email,secondary_assignee_emails,percent_complete\n\
                   Upgrade firmware,DANA@acme.example,new@partner.example;dana@acme.example,40\n\
                   Book window,,,\n";

        let p = preview(&pool, CsvKind::Tasks, &target, csv).await.unwrap();
        assert!(p.parsed.errors.is_empty());
        assert_eq!(
            p.matched.get("dana@acme.example").map(String::as_str),
            Some("Dana Whitfield")
        );
        assert_eq!(
            p.unmatched,
            vec![UnmatchedEmail {
                email: "new@partner.example".into(),
                lines: vec![2]
            }]
        );

        // Refused until the unknown email is mapped.
        let settings = Settings::default();
        assert!(
            commit(
                &pool,
                &profile,
                &settings,
                CsvKind::Tasks,
                &target,
                csv,
                HashMap::new()
            )
            .await
            .is_err()
        );

        let mut map = HashMap::new();
        map.insert(
            "new@partner.example".to_string(),
            EmailMapping::Create {
                full_name: "Lena Ortiz".into(),
                team: Team::Partner,
            },
        );
        let out = commit(
            &pool,
            &profile,
            &settings,
            CsvKind::Tasks,
            &target,
            csv,
            map,
        )
        .await
        .unwrap();
        assert_eq!((out.created, out.contacts_created), (2, 1));
        assert!(std::path::Path::new(out.backup.as_ref().unwrap()).exists());

        let tasks = task::for_meeting(
            &pool,
            &meeting::get(&pool, &m.id).await.unwrap(),
            task::local_now(),
        )
        .await
        .unwrap();
        assert_eq!(tasks.len(), 2);
        let up = tasks
            .iter()
            .find(|t| t.task.title == "Upgrade firmware")
            .unwrap();
        assert_eq!(up.task.task_key, "ACME-0001");
        assert_eq!(up.task.percent_complete, 40);
        assert_eq!(up.assignees.len(), 2);
        assert!(
            up.assignees
                .iter()
                .any(|a| a.is_primary && a.contact_id == dana.id)
        );

        // Notes need a meeting; with one they import.
        let series_only = Target {
            series_id: s.id.clone(),
            meeting_id: None,
        };
        assert!(
            preview(&pool, CsvKind::Notes, &series_only, "body\nx\n")
                .await
                .is_err()
        );
        let out = commit(
            &pool,
            &profile,
            &settings,
            CsvKind::Notes,
            &target,
            "body\nFirst\nSecond\n",
            HashMap::new(),
        )
        .await
        .unwrap();
        assert_eq!(out.created, 2);
        pool.close().await;
        std::fs::remove_dir_all(profile).unwrap();
    }
}
