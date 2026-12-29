//! The content of a minutes report, assembled from the database. The PDF
//! template and the in-app preview both render this one structure.

use chrono::{DateTime, Local};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::domain::contact::{Contact, Team};
use crate::domain::dashboard::{self, StatusCounts};
use crate::domain::task::{Level, TaskStatus, TaskView};
use crate::domain::workspace;
use crate::error::AppResult;

#[derive(Debug, Clone, Serialize)]
pub struct Minutes {
    pub customer: String,
    pub short_code: String,
    pub series: String,
    pub title: String,
    /// e.g. "Thursday, October 29, 2026"
    pub date: String,
    /// YYYY-MM-DD, local, for the file name.
    pub date_iso: String,
    pub start: Option<String>,
    pub end: Option<String>,
    pub duration: Option<String>,
    /// Who ran it: the meeting's own owner, or the series owner.
    pub owner: Option<String>,
    pub attendees: Vec<TeamGroup>,
    /// Stakeholders who were not checked in.
    pub absent: Vec<Person>,
    pub summary: Option<Summary>,
    pub decisions: Vec<DecisionLine>,
    pub new_tasks: Vec<TaskLine>,
    pub updated_tasks: Vec<UpdatedTask>,
    pub notes: Vec<String>,
    pub snapshot: StatusCounts,
    pub generated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TeamGroup {
    pub team: Team,
    /// The heading: "Customer", "Partner", or your company for Internal.
    pub label: String,
    pub people: Vec<Person>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Person {
    pub name: String,
    pub title: String,
    pub organization: String,
    pub team: Team,
    /// `team` as shown: your company's name for Internal (see `side_label`).
    pub side: String,
    /// "in person", "web meeting", "phone"; attendees only.
    pub joined: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub text: String,
    /// The text laid out for reading; `text` stays as written, for editing.
    pub blocks: Vec<SummaryBlock>,
    /// Marked as AI-generated in the report when a provider wrote it.
    pub ai: bool,
    pub provider: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockKind {
    Heading,
    Bullet,
    Text,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SummaryBlock {
    pub kind: BlockKind,
    pub text: String,
}

/// A short label on its own line, like "Next steps". Sentences end in
/// punctuation or run longer.
fn is_label(line: &str) -> bool {
    line.chars().next().is_some_and(char::is_uppercase)
        && line.chars().count() <= 40
        && line.split_whitespace().count() <= 5
        && !line.ends_with(['.', '?', '!', ',', ';'])
}

/// Lays out a summary: section labels, bullets and paragraphs. Models add
/// Markdown even when told not to, and the minutes shouldn't print `**`.
pub fn summary_blocks(text: &str) -> Vec<SummaryBlock> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let mut out = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let marked = line.starts_with('#');
        let bold = line.len() > 4 && line.starts_with("**") && line.ends_with("**");
        let clean = line.trim_start_matches('#').trim().replace("**", "");
        let (kind, clean) = match ["- ", "* ", "• "].iter().find_map(|b| line.strip_prefix(b)) {
            Some(rest) => (BlockKind::Bullet, rest.trim().replace("**", "")),
            None => {
                let label = clean.strip_suffix(':').unwrap_or(&clean);
                // A last line with nothing under it isn't a section.
                if marked || bold || (i + 1 < lines.len() && is_label(label)) {
                    (BlockKind::Heading, label.to_string())
                } else {
                    (BlockKind::Text, clean.clone())
                }
            }
        };
        out.push(SummaryBlock { kind, text: clean });
    }
    out
}

#[derive(Debug, Clone, Serialize)]
pub struct DecisionLine {
    pub title: String,
    pub body: String,
    pub decided_by: Vec<String>,
    /// "ACME-0001 Upgrade firewall firmware"
    pub tasks: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskLine {
    pub key: String,
    pub title: String,
    pub primary: Option<String>,
    pub secondary: Vec<String>,
    /// Owning teams, by name.
    pub teams: Vec<String>,
    pub severity: Level,
    pub criticality: Level,
    pub due: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdatedTask {
    pub key: String,
    pub title: String,
    pub updates: Vec<UpdateLine>,
    pub percent: i64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateLine {
    pub time: String,
    pub body: String,
    pub percent: Option<i64>,
}

pub fn status_label(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Open => "Open",
        TaskStatus::InProgress => "In progress",
        TaskStatus::Pending => "Pending",
        TaskStatus::Delayed => "Delayed",
        TaskStatus::Closed => "Closed",
    }
}

fn local(ts: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|t| t.with_timezone(&Local))
}

fn time_of(ts: &str) -> Option<String> {
    local(ts).map(|t| t.format("%-I:%M %p").to_string())
}

/// How a side of the meeting is named: Internal shows your company's name
/// (Settings → Your company) when one is set.
pub fn side_label(team: Team, company: &str) -> String {
    match (team, company.trim()) {
        (Team::Internal, "") => "Internal".into(),
        (Team::Internal, name) => name.into(),
        (Team::Customer, _) => "Customer".into(),
        (Team::Partner, _) => "Partner".into(),
    }
}

impl Minutes {
    /// Names the Internal side after your company.
    pub fn with_company(mut self, company: &str) -> Self {
        for g in &mut self.attendees {
            g.label = side_label(g.team, company);
            for p in &mut g.people {
                p.side = side_label(p.team, company);
            }
        }
        for p in &mut self.absent {
            p.side = side_label(p.team, company);
        }
        self
    }
}

pub fn format_duration(minutes: i64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02} min"),
    }
}

/// "Nov 23, 2026" or, with a time, "Nov 23, 2026, 9:00 AM".
pub fn due_label(date: &str, time: Option<&str>) -> String {
    let day = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|d| d.format("%b %-d, %Y").to_string())
        .unwrap_or_else(|_| date.to_string());
    match time.and_then(|t| chrono::NaiveTime::parse_from_str(t, "%H:%M").ok()) {
        Some(t) => format!("{day}, {}", t.format("%-I:%M %p")),
        None => day,
    }
}

pub async fn build(pool: &SqlitePool, meeting_id: &str) -> AppResult<Minutes> {
    let ws = workspace::load(pool, meeting_id).await?;
    let m = &ws.meeting;
    let contact = |id: &str| ws.contacts.iter().find(|c| c.id == id);
    let name =
        |id: &str| contact(id).map_or_else(|| "Unknown".to_string(), |c| c.full_name.clone());
    let person = |c: &Contact| Person {
        name: c.full_name.clone(),
        title: c.title.clone(),
        organization: c.organization.clone(),
        team: c.team,
        side: side_label(c.team, ""),
        joined: None,
    };

    // The meeting's day is when it started, falling back to when it was planned.
    let when = local(m.started_at.as_deref().unwrap_or(&m.scheduled_at)).unwrap_or_else(Local::now);
    let duration = match (&m.started_at, &m.ended_at) {
        (Some(s), Some(e)) => match (local(s), local(e)) {
            (Some(s), Some(e)) => Some(format_duration((e - s).num_minutes().max(0))),
            _ => None,
        },
        _ => None,
    };

    let mut attendees = Vec::new();
    for team in [Team::Customer, Team::Internal, Team::Partner] {
        let people: Vec<Person> = ws
            .roll_call
            .iter()
            .filter(|r| r.present)
            .filter_map(|r| contact(&r.contact_id).map(|c| (c, r.join_mode)))
            .filter(|(c, _)| c.team == team)
            .map(|(c, mode)| Person {
                joined: mode.map(|m| m.label().to_string()),
                ..person(c)
            })
            .collect();
        if !people.is_empty() {
            attendees.push(TeamGroup {
                team,
                label: side_label(team, ""),
                people,
            });
        }
    }
    let absent = ws
        .roll_call
        .iter()
        .filter(|r| !r.present && r.role.is_some())
        .filter_map(|r| contact(&r.contact_id))
        .map(person)
        .collect();

    let task_label = |id: &str| {
        ws.tasks
            .iter()
            .find(|t| t.task.id == id)
            .map(|t| format!("{} {}", t.task.task_key, t.task.title))
    };
    let decisions = ws
        .decisions
        .iter()
        .map(|d| DecisionLine {
            title: d.decision.title.clone(),
            body: d.decision.body.clone(),
            decided_by: d.decided_by.iter().map(|id| name(id)).collect(),
            tasks: d.task_ids.iter().filter_map(|id| task_label(id)).collect(),
        })
        .collect();

    let created_here = |t: &TaskView| t.task.created_in_meeting_id.as_deref() == Some(&m.id);
    let new_tasks = ws
        .tasks
        .iter()
        .filter(|t| created_here(t))
        .map(|t| TaskLine {
            key: t.task.task_key.clone(),
            title: t.task.title.clone(),
            primary: t
                .assignees
                .iter()
                .find(|a| a.is_primary)
                .map(|a| name(&a.contact_id)),
            secondary: t
                .assignees
                .iter()
                .filter(|a| !a.is_primary)
                .map(|a| name(&a.contact_id))
                .collect(),
            teams: ws
                .teams
                .iter()
                .filter(|x| t.teams.contains(&x.team.id))
                .map(|x| x.team.name.clone())
                .collect(),
            severity: t.task.severity,
            criticality: t.task.criticality,
            due: t
                .task
                .due_date
                .as_deref()
                .map(|d| due_label(d, t.task.due_time.as_deref())),
            status: status_label(t.effective_status).into(),
        })
        .collect();
    let updated_tasks = ws
        .tasks
        .iter()
        .filter(|t| !created_here(t))
        .filter_map(|t| {
            let updates: Vec<UpdateLine> = t
                .updates
                .iter()
                .filter(|u| u.meeting_id == m.id)
                .map(|u| UpdateLine {
                    time: time_of(&u.created_at).unwrap_or_default(),
                    body: u.body.clone(),
                    percent: u.percent_complete,
                })
                .collect();
            (!updates.is_empty()).then(|| UpdatedTask {
                key: t.task.task_key.clone(),
                title: t.task.title.clone(),
                updates,
                percent: t.task.percent_complete,
                status: status_label(t.effective_status).into(),
            })
        })
        .collect();

    let summary = m
        .ai_summary
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|text| Summary {
            text: text.to_string(),
            blocks: summary_blocks(text),
            ai: m.summary_provider.is_some(),
            provider: m.summary_provider.clone(),
        });

    let owner = m
        .owner_contact_id
        .as_deref()
        .or(ws.series.owner_contact_id.as_deref())
        .map(name);

    Ok(Minutes {
        owner,
        customer: ws.customer.name.clone(),
        short_code: ws.customer.short_code.clone(),
        series: if ws.series.one_off {
            "One-off meeting".into()
        } else {
            ws.series.name.clone()
        },
        title: m.title.clone(),
        date: when.format("%A, %B %-d, %Y").to_string(),
        date_iso: when.format("%Y-%m-%d").to_string(),
        start: m.started_at.as_deref().and_then(time_of),
        end: m.ended_at.as_deref().and_then(time_of),
        duration,
        attendees,
        absent,
        summary,
        decisions,
        new_tasks,
        updated_tasks,
        notes: ws.notes.iter().map(|n| n.body.clone()).collect(),
        snapshot: dashboard::status_counts(pool, &ws.series.id, crate::domain::task::local_now())
            .await?,
        generated_at: Local::now().format("%B %-d, %Y at %-I:%M %p").to_string(),
    })
}

/// Fixed, fictional content for template tests.
#[cfg(test)]
pub fn sample() -> Minutes {
    let p = |name: &str, title: &str, org: &str, team| Person {
        name: name.into(),
        title: title.into(),
        organization: org.into(),
        team,
        side: side_label(team, ""),
        joined: Some("web meeting".into()),
    };
    Minutes {
        customer: "Acme Logistics".into(),
        short_code: "ACME".into(),
        series: "Bi-Weekly Engineering".into(),
        title: "Engineering sync".into(),
        date: "Thursday, October 29, 2026".into(),
        date_iso: "2026-10-29".into(),
        start: Some("10:00 AM".into()),
        end: Some("10:47 AM".into()),
        duration: Some("47 min".into()),
        owner: Some("Sam Rivera".into()),
        attendees: vec![
            TeamGroup {
                team: Team::Customer,
                label: "Customer".into(),
                people: vec![p(
                    "Dana Whitfield",
                    "IT Director",
                    "Acme Logistics",
                    Team::Customer,
                )],
            },
            TeamGroup {
                team: Team::Internal,
                label: "Northwind Security".into(),
                people: vec![p(
                    "Ravi Menon",
                    "Systems Engineer",
                    "Northwind Security",
                    Team::Internal,
                )],
            },
        ],
        absent: vec![p(
            "Lena Ortiz",
            "Architect",
            "Northwind Integrators",
            Team::Partner,
        )],
        summary: Some(Summary {
            text: "The team agreed to upgrade during the December window.\nRollback is approved."
                .into(),
            blocks: summary_blocks(
                "Overview\nThe team agreed to upgrade in December.\n\nNext steps\n- Rollback is approved.",
            ),
            ai: true,
            provider: Some("Claude".into()),
        }),
        decisions: vec![DecisionLine {
            title: "Upgrade during the Dec 12 window".into(),
            body: "Rollback plan approved by the CAB.".into(),
            decided_by: vec!["Dana Whitfield".into()],
            tasks: vec!["ACME-0001 Upgrade firewall firmware".into()],
        }],
        new_tasks: vec![TaskLine {
            teams: vec!["Networking Team".into()],
            key: "ACME-0002".into(),
            title: "Book the maintenance window".into(),
            primary: Some("Dana Whitfield".into()),
            secondary: vec!["Ravi Menon".into()],
            severity: Level::High,
            criticality: Level::Medium,
            due: Some("Nov 5, 2026".into()),
            status: "Open".into(),
        }],
        updated_tasks: vec![UpdatedTask {
            key: "ACME-0001".into(),
            title: "Upgrade firewall firmware".into(),
            updates: vec![UpdateLine {
                time: "10:12 AM".into(),
                body: "Lab tested on 7.4.5".into(),
                percent: Some(40),
            }],
            percent: 40,
            status: "In progress".into(),
        }],
        notes: vec!["Change freeze starts Dec 15.\nHelp desk to be briefed.".into()],
        snapshot: StatusCounts {
            open: 3,
            in_progress: 2,
            pending: 1,
            delayed: 1,
            closed: 5,
        },
        generated_at: "October 29, 2026 at 11:02 AM".into(),
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn the_owner_is_the_meetings_own_or_the_series() {
        use crate::domain::contact::{self, ContactInput, Team};
        use crate::domain::{fixtures, meeting, series};
        let pool = crate::db::test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let shared = |name: &str| ContactInput {
            team: Team::Internal,
            full_name: name.into(),
            organization: String::new(),
            title: String::new(),
            email: String::new(),
            phone: String::new(),
            notes: String::new(),
        };
        let se = contact::create_shared(&pool, shared("Sam Rivera"))
            .await
            .unwrap();
        let am = contact::create_shared(&pool, shared("Alex Moreno"))
            .await
            .unwrap();
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        assert_eq!(build(&pool, &m.id).await.unwrap().owner, None);
        // The series owner runs every meeting...
        let mut input = series::SeriesInput {
            name: "QBR".into(),
            cadence: series::Cadence::Quarterly,
            goals: String::new(),
            intent: String::new(),
            color: None,
            owner_contact_id: Some(se.id.clone()),
            default_join_mode: None,
        };
        series::update(&pool, &s.id, input.clone()).await.unwrap();
        assert_eq!(
            build(&pool, &m.id).await.unwrap().owner.as_deref(),
            Some("Sam Rivera")
        );
        // ...unless someone else covered this one.
        let covered = meeting::MeetingInput {
            title: String::new(),
            scheduled_at: m.scheduled_at.clone(),
            owner_contact_id: Some(am.id.clone()),
        };
        meeting::update(&pool, &m.id, covered).await.unwrap();
        assert_eq!(
            build(&pool, &m.id).await.unwrap().owner.as_deref(),
            Some("Alex Moreno")
        );
        // Owners must belong to the customer, or be shared.
        let other = fixtures::customer(&pool, "Globex Health", "GLX").await;
        let stranger = fixtures::contact(&pool, &other.id, "Pat Doe").await;
        input.owner_contact_id = Some(stranger.id);
        assert!(series::update(&pool, &s.id, input).await.is_err());
    }

    fn kinds(text: &str) -> Vec<(BlockKind, String)> {
        summary_blocks(text)
            .into_iter()
            .map(|b| (b.kind, b.text))
            .collect()
    }

    #[test]
    fn a_summary_is_laid_out_in_sections() {
        let text = "Overview\nThe pilot went well.\n\nNext steps\n- Dana plans wave 2.\n- Marcus sends the runbook.\n";
        assert_eq!(
            kinds(text),
            [
                (BlockKind::Heading, "Overview".into()),
                (BlockKind::Text, "The pilot went well.".into()),
                (BlockKind::Heading, "Next steps".into()),
                (BlockKind::Bullet, "Dana plans wave 2.".into()),
                (BlockKind::Bullet, "Marcus sends the runbook.".into()),
            ]
        );
    }

    #[test]
    fn stray_markdown_is_tidied() {
        let text = "## Overview\n**Key points:**\n* **Dana** owns wave 2.\n• Failover works.\nNext steps:\nNone yet.";
        assert_eq!(
            kinds(text),
            [
                (BlockKind::Heading, "Overview".into()),
                (BlockKind::Heading, "Key points".into()),
                (BlockKind::Bullet, "Dana owns wave 2.".into()),
                (BlockKind::Bullet, "Failover works.".into()),
                (BlockKind::Heading, "Next steps".into()),
                (BlockKind::Text, "None yet.".into()),
            ]
        );
    }

    #[test]
    fn a_plain_paragraph_stays_a_paragraph() {
        let para = "The team met to review the rollout, and it went well overall.";
        assert_eq!(kinds(para), [(BlockKind::Text, para.to_string())]);
        // Short final line: nothing follows it, so it isn't a heading.
        assert_eq!(
            kinds("A full sentence here.\nThanks all")[1].0,
            BlockKind::Text
        );
        assert!(kinds("  \n").is_empty());
    }

    use super::*;

    #[test]
    fn the_internal_side_takes_your_companys_name() {
        assert_eq!(side_label(Team::Internal, ""), "Internal");
        assert_eq!(side_label(Team::Internal, " Contoso "), "Contoso");
        assert_eq!(side_label(Team::Customer, "Contoso"), "Customer");
        let m = sample().with_company("Contoso");
        let internal = m
            .attendees
            .iter()
            .find(|g| g.team == Team::Internal)
            .unwrap();
        assert_eq!(internal.label, "Contoso");
        assert_eq!(internal.people[0].side, "Contoso");
        assert_eq!(m.attendees[0].label, "Customer");
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(47), "47 min");
        assert_eq!(format_duration(60), "1 h");
        assert_eq!(format_duration(65), "1 h 05 min");
    }
}
