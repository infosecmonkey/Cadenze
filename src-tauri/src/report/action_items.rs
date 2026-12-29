//! Action-item emails: after a meeting, each owner gets their own list of
//! tasks, with due dates and the latest update. One email per person, so no
//! one sees anyone else's list. Sent, drafted or recorded like the minutes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::domain::contact::{self, Contact, Team};
use crate::domain::report::{Recipient, SendMethod, SendStatus};
use crate::domain::task::{self, TaskStatus, TaskView};
use crate::domain::{series, workspace};
use crate::error::{AppError, AppResult};
use crate::report::{mail, minutes};
use crate::settings::{self, Settings};
use crate::util::{new_id, now};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
pub enum Scope {
    /// Tasks created or updated in this meeting.
    ThisMeeting,
    /// Every task in the series that isn't closed.
    AllOpen,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub key: String,
    pub title: String,
    pub status: String,
    pub percent: i64,
    /// e.g. "Nov 23, 2026"
    pub due: Option<String>,
    pub overdue: bool,
    /// Assigned as a secondary owner rather than the one responsible.
    pub supporting: bool,
    /// Theirs as a member of this team, not by name.
    pub via_team: Option<String>,
    pub latest_update: Option<String>,
    /// Next steps still to do.
    pub next_steps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Person {
    pub contact_id: String,
    pub name: String,
    pub email: String,
    pub team: Team,
    pub items: Vec<Item>,
    pub subject: String,
    /// The email as it will go out (without any note added in the dialog).
    pub body: String,
    /// When their action items from this meeting were last sent.
    pub last_sent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct Sent {
    pub id: String,
    pub meeting_id: String,
    pub contact_id: String,
    pub email: String,
    pub scope: Scope,
    pub item_count: i64,
    pub sent_at: String,
    pub method: SendMethod,
    pub status: SendStatus,
    pub error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SendRequest {
    pub scope: Scope,
    pub contact_ids: Vec<String>,
    /// Added to every email under the greeting; may be empty.
    #[serde(default)]
    pub note: String,
    pub method: SendMethod,
}

#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub sent: usize,
    /// Name and reason, for each email that couldn't go out.
    pub failed: Vec<(String, String)>,
    /// For MailClient: one draft per person, to open in the mail app.
    #[serde(skip)]
    pub drafts: Vec<PathBuf>,
}

/// What the emails say about the meeting.
struct Context {
    series: String,
    date: String,
    sender: String,
    scope: Scope,
}

const UPDATE_CHARS: usize = 200;

fn shorten(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= UPDATE_CHARS {
        return text;
    }
    let cut: String = text.chars().take(UPDATE_CHARS).collect();
    format!("{}…", cut.trim_end())
}

fn item(t: &TaskView, supporting: bool) -> Item {
    Item {
        key: t.task.task_key.clone(),
        title: t.task.title.clone(),
        status: minutes::status_label(t.effective_status).into(),
        percent: t.task.percent_complete,
        due: t
            .task
            .due_date
            .as_deref()
            .map(|d| minutes::due_label(d, t.task.due_time.as_deref())),
        overdue: t.effective_status == TaskStatus::Delayed && t.task.due_date.is_some(),
        supporting,
        via_team: None,
        latest_update: t.updates.last().map(|u| shorten(&u.body)),
        next_steps: t
            .steps
            .iter()
            .filter(|s| s.open())
            .map(|s| shorten(&s.body))
            .collect(),
    }
}

/// Overdue first, then by due date (none last), then by key.
fn order(items: &mut [Item], tasks: &[&TaskView]) {
    let due = |key: &str| {
        tasks
            .iter()
            .find(|t| t.task.task_key == key)
            .and_then(|t| {
                let date = t.task.due_date.clone()?;
                Some(format!(
                    "{date} {}",
                    t.task.due_time.as_deref().unwrap_or("24:00")
                ))
            })
            .unwrap_or_else(|| "9999".into())
    };
    items.sort_by(|a, b| {
        b.overdue
            .cmp(&a.overdue)
            .then_with(|| due(&a.key).cmp(&due(&b.key)))
            .then_with(|| a.key.cmp(&b.key))
    });
}

fn subject(ctx: &Context) -> String {
    match ctx.scope {
        Scope::ThisMeeting => format!("Your action items: {} – {}", ctx.series, ctx.date),
        Scope::AllOpen => format!("Your open action items: {}", ctx.series),
    }
}

/// The email text for one person.
fn compose(name: &str, items: &[Item], ctx: &Context, note: &str) -> String {
    let first = name.split_whitespace().next().unwrap_or(name);
    let mut out = format!("Hi {first},\n\n");
    if !note.trim().is_empty() {
        out.push_str(note.trim());
        out.push_str("\n\n");
    }
    out.push_str(&match ctx.scope {
        Scope::ThisMeeting => format!(
            "Here are your action items from the {} meeting on {}.\n",
            ctx.series, ctx.date
        ),
        Scope::AllOpen => format!(
            "Here are your open action items for {}, as of the meeting on {}.\n",
            ctx.series, ctx.date
        ),
    });
    for i in items {
        out.push_str(&format!("\n{}  {}", i.key, i.title));
        if i.supporting {
            out.push_str("  (supporting)");
        }
        if let Some(team) = &i.via_team {
            out.push_str(&format!("  (via {team})"));
        }
        out.push('\n');
        let due = match (&i.due, i.overdue) {
            (Some(d), true) => format!("OVERDUE, was due {d}"),
            (Some(d), false) => format!("Due {d}"),
            (None, _) => "No due date".into(),
        };
        out.push_str(&format!("  {due} · {} · {}%\n", i.status, i.percent));
        if let Some(u) = &i.latest_update {
            out.push_str(&format!("  Latest update: {u}\n"));
        }
        for s in &i.next_steps {
            out.push_str(&format!("  Next step: {s}\n"));
        }
    }
    out.push_str("\nPlease reply if anything has changed.\n");
    if !ctx.sender.is_empty() {
        out.push_str(&format!("\n{}\n", ctx.sender));
    }
    out
}

fn team_order(t: Team) -> u8 {
    match t {
        Team::Customer => 0,
        Team::Partner => 1,
        Team::Internal => 2,
    }
}

/// Each owner with their items and their email, as it would go out now.
pub async fn preview(
    pool: &SqlitePool,
    settings: &Settings,
    meeting_id: &str,
    scope: Scope,
) -> AppResult<Vec<Person>> {
    let ws = workspace::load(pool, meeting_id).await?;
    let content = minutes::build(pool, meeting_id).await?;
    let m = &ws.meeting;
    let teams = ws.teams.clone();
    let tasks: Vec<TaskView> = match scope {
        Scope::ThisMeeting => ws
            .tasks
            .into_iter()
            .filter(|t| {
                t.task.created_in_meeting_id.as_deref() == Some(&m.id)
                    || t.updates.iter().any(|u| u.meeting_id == m.id)
            })
            .collect(),
        Scope::AllOpen => task::open_in_series(pool, &m.series_id, task::local_now()).await?,
    };
    // Nothing left to do on a closed task.
    let tasks: Vec<&TaskView> = tasks
        .iter()
        .filter(|t| t.effective_status != TaskStatus::Closed)
        .collect();
    let mut by_person: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    for t in &tasks {
        for a in &t.assignees {
            by_person
                .entry(a.contact_id.clone())
                .or_default()
                .push(item(t, !a.is_primary));
        }
        // A team owns it: each member gets it, unless they already have it by name.
        for team in teams.iter().filter(|x| t.teams.contains(&x.team.id)) {
            for member in &team.members {
                let list = by_person.entry(member.clone()).or_default();
                if !list.iter().any(|i| i.key == t.task.task_key) {
                    list.push(Item {
                        via_team: Some(team.team.name.clone()),
                        ..item(t, false)
                    });
                }
            }
        }
    }
    let ctx = Context {
        series: content.series,
        date: content.date,
        sender: settings.sender_name.clone(),
        scope,
    };
    let sent = history(pool, meeting_id).await?;
    let mut people = Vec::new();
    for (contact_id, mut items) in by_person {
        let c: Contact = contact::get(pool, &contact_id).await?;
        order(&mut items, &tasks);
        people.push(Person {
            subject: subject(&ctx),
            body: compose(&c.full_name, &items, &ctx, ""),
            last_sent: sent
                .iter()
                .find(|s| s.contact_id == contact_id && s.status != SendStatus::Failed)
                .map(|s| s.sent_at.clone()),
            contact_id,
            name: c.full_name,
            email: c.email,
            team: c.team,
            items,
        });
    }
    people.sort_by(|a, b| {
        team_order(a.team)
            .cmp(&team_order(b.team))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(people)
}

/// Everyone's action items for one meeting, as a printable sheet.
#[derive(Debug, Clone, Serialize)]
pub struct Sheet {
    pub customer: String,
    #[serde(skip)]
    pub short_code: String,
    pub series: String,
    pub title: String,
    pub date: String,
    pub date_iso: String,
    /// "From this meeting" or "All open".
    pub scope: String,
    pub people: Vec<SheetPerson>,
    pub generated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SheetPerson {
    pub name: String,
    /// Customer, Partner, or your company for Internal.
    pub side: String,
    pub email: String,
    pub items: Vec<Item>,
}

pub async fn sheet(
    pool: &SqlitePool,
    settings: &Settings,
    meeting_id: &str,
    scope: Scope,
) -> AppResult<Sheet> {
    let content = minutes::build(pool, meeting_id).await?;
    let people = preview(pool, settings, meeting_id, scope).await?;
    Ok(Sheet {
        customer: content.customer,
        short_code: content.short_code,
        series: content.series,
        title: content.title,
        date: content.date,
        date_iso: content.date_iso,
        scope: match scope {
            Scope::ThisMeeting => "From this meeting".into(),
            Scope::AllOpen => "All open".into(),
        },
        people: people
            .into_iter()
            .map(|p| SheetPerson {
                side: minutes::side_label(p.team, &settings.company_name),
                name: p.name,
                email: p.email,
                items: p.items,
            })
            .collect(),
        generated_at: content.generated_at,
    })
}

/// Renders everyone's action items to a PDF in the profile and returns its
/// path. Not versioned or synced: it's a view, made fresh each time.
pub async fn write_pdf(
    pool: &SqlitePool,
    profile: &Path,
    meeting_id: &str,
    scope: Scope,
) -> AppResult<PathBuf> {
    let settings = settings::load(profile)?;
    let sheet = sheet(pool, &settings, meeting_id, scope).await?;
    if sheet.people.is_empty() {
        return Err(AppError::Validation("No open action items to show".into()));
    }
    let pdf = crate::report::pdf::render_action_items(&sheet)?;
    let name = crate::domain::report::action_items_file_name(
        &sheet.short_code,
        &sheet.series,
        &sheet.date_iso,
    );
    let path = profile
        .join("media/action-items")
        .join(meeting_id)
        .join(name);
    std::fs::create_dir_all(path.parent().expect("has parent"))?;
    std::fs::write(&path, pdf)?;
    Ok(path)
}

/// Every action-item email for a meeting, newest first.
pub async fn history(pool: &SqlitePool, meeting_id: &str) -> AppResult<Vec<Sent>> {
    Ok(sqlx::query_as(
        "SELECT * FROM action_item_send WHERE meeting_id = ? AND deleted_at IS NULL
         ORDER BY sent_at DESC, created_at DESC",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await?)
}

async fn record(
    pool: &SqlitePool,
    meeting_id: &str,
    p: &Person,
    scope: Scope,
    method: SendMethod,
    status: SendStatus,
    error: Option<&str>,
) -> AppResult<()> {
    let now = now();
    sqlx::query(
        "INSERT INTO action_item_send (id, meeting_id, contact_id, email, scope, item_count,
                                       sent_at, method, status, error, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?7, ?7)",
    )
    .bind(new_id())
    .bind(meeting_id)
    .bind(&p.contact_id)
    .bind(&p.email)
    .bind(scope)
    .bind(p.items.len() as i64)
    .bind(&now)
    .bind(method)
    .bind(status)
    .bind(error)
    .execute(pool)
    .await?;
    Ok(())
}

/// Sends each chosen person their own email. A failure for one person is
/// recorded and reported, and the others still go out.
pub async fn send(
    pool: &SqlitePool,
    profile: &Path,
    meeting_id: &str,
    req: SendRequest,
) -> AppResult<Outcome> {
    if req.contact_ids.is_empty() {
        return Err(AppError::Validation("Pick at least one person".into()));
    }
    let settings = settings::load(profile)?;
    let customer_id: String = sqlx::query_scalar(
        "SELECT s.customer_id FROM meeting m JOIN meeting_series s ON s.id = m.series_id
         WHERE m.id = ?",
    )
    .bind(meeting_id)
    .fetch_one(pool)
    .await?;
    let ids: Vec<&str> = req.contact_ids.iter().map(String::as_str).collect();
    series::ensure_contacts_belong(pool, &customer_id, &ids).await?;
    let people: Vec<Person> = preview(pool, &settings, meeting_id, req.scope)
        .await?
        .into_iter()
        .filter(|p| req.contact_ids.contains(&p.contact_id))
        .collect();
    if let Some(p) = people.iter().find(|p| p.email.is_empty()) {
        return Err(AppError::Validation(format!(
            "{} has no email address; add one to their contact first",
            p.name
        )));
    }
    let password = match req.method {
        SendMethod::Smtp => settings::smtp_password(&settings.smtp)?,
        _ => None,
    };
    let ctx_note = req.note.trim();
    let mut outcome = Outcome {
        sent: 0,
        failed: vec![],
        drafts: vec![],
    };
    for p in &people {
        if req.method == SendMethod::Manual {
            record(
                pool,
                meeting_id,
                p,
                req.scope,
                req.method,
                SendStatus::Sent,
                None,
            )
            .await?;
            outcome.sent += 1;
            continue;
        }
        let body = if ctx_note.is_empty() {
            p.body.clone()
        } else {
            // The greeting, then the note, then the list.
            let (greeting, rest) = p.body.split_once("\n\n").unwrap_or(("", &p.body));
            format!("{greeting}\n\n{ctx_note}\n\n{rest}")
        };
        let recipient = [Recipient {
            contact_id: p.contact_id.clone(),
            name: p.name.clone(),
            email: p.email.clone(),
        }];
        let message = mail::build(mail::Outgoing {
            settings: &settings,
            recipients: &recipient,
            subject: &p.subject,
            body: &body,
            attachment: None,
        })?;
        match req.method {
            SendMethod::Smtp => match mail::send_smtp(&settings, password.clone(), message).await {
                Ok(()) => {
                    record(
                        pool,
                        meeting_id,
                        p,
                        req.scope,
                        req.method,
                        SendStatus::Sent,
                        None,
                    )
                    .await?;
                    outcome.sent += 1;
                }
                Err(e) => {
                    let msg = e.to_string();
                    record(
                        pool,
                        meeting_id,
                        p,
                        req.scope,
                        req.method,
                        SendStatus::Failed,
                        Some(&msg),
                    )
                    .await?;
                    outcome.failed.push((p.name.clone(), msg));
                }
            },
            SendMethod::MailClient => {
                let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
                let safe: String = p
                    .name
                    .chars()
                    .map(|c| if c.is_alphanumeric() { c } else { '-' })
                    .collect();
                let path = profile.join(format!("media/drafts/ActionItems_{safe}_{stamp}.eml"));
                std::fs::create_dir_all(path.parent().expect("has parent"))?;
                std::fs::write(&path, mail::draft(&message))?;
                record(
                    pool,
                    meeting_id,
                    p,
                    req.scope,
                    req.method,
                    SendStatus::Drafted,
                    None,
                )
                .await?;
                outcome.drafts.push(path);
                outcome.sent += 1;
            }
            SendMethod::Manual => unreachable!("handled above"),
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::contact::ContactInput;
    use crate::domain::fixtures;
    use crate::domain::meeting;
    use crate::domain::task::{AssigneesInput, Level, NewTask, TaskInput};

    fn person(name: &str, email: &str, team: Team) -> ContactInput {
        ContactInput {
            team,
            full_name: name.into(),
            organization: String::new(),
            title: String::new(),
            email: email.into(),
            phone: String::new(),
            notes: String::new(),
        }
    }

    fn new_task(title: &str, due: Option<&str>, primary: &str, also: &[&str]) -> NewTask {
        NewTask {
            task: TaskInput {
                title: title.into(),
                description: String::new(),
                severity: Level::Medium,
                criticality: Level::Medium,
                status: TaskStatus::Open,
                due_date: due.map(str::to_string),
                due_time: None,
            },
            assignees: AssigneesInput {
                teams: vec![],
                primary: Some(primary.into()),
                secondaries: also.iter().map(|s| s.to_string()).collect(),
            },
        }
    }

    struct World {
        pool: SqlitePool,
        first: String,
        second: String,
        dana: String,
        ravi: String,
        lena: String,
    }

    /// Two meetings: an older task from the first, and work in the second.
    async fn world() -> World {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "SD-WAN Rollout").await;
        let first = fixtures::meeting(&pool, &s.id, "2026-10-01T14:00:00Z")
            .await
            .id;
        let second = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z")
            .await
            .id;
        let c = |n, e, t| person(n, e, t);
        let dana = contact::create(
            &pool,
            &acme.id,
            c("Dana Whitfield", "dana@acme.example", Team::Customer),
        )
        .await
        .unwrap()
        .id;
        let ravi = contact::create(
            &pool,
            &acme.id,
            c("Ravi Menon", "ravi@yourco.example", Team::Internal),
        )
        .await
        .unwrap()
        .id;
        let lena = contact::create(&pool, &acme.id, c("Lena Ortiz", "", Team::Partner))
            .await
            .unwrap()
            .id;
        // Older, still open, overdue; not touched in the second meeting.
        task::create(
            &pool,
            &first,
            new_task("Book change windows", Some("2026-01-05"), &dana, &[]),
        )
        .await
        .unwrap();
        // From the second meeting: Dana leads, Ravi supports.
        let plan = task::create(
            &pool,
            &second,
            new_task("Plan wave 2", Some("2099-11-23"), &dana, &[&ravi]),
        )
        .await
        .unwrap();
        task::add_update(
            &pool,
            &plan.task.id,
            &second,
            "Draft site list shared.".into(),
            Some(20),
        )
        .await
        .unwrap();
        crate::domain::step::add(&pool, &plan.task.id, "Confirm site contacts".into())
            .await
            .unwrap();
        // Closed in the second meeting: nothing left to do.
        let done = task::create(&pool, &second, new_task("Export IP plan", None, &lena, &[]))
            .await
            .unwrap();
        task::update(
            &pool,
            &done.task.id,
            TaskInput {
                title: "Export IP plan".into(),
                status: TaskStatus::Closed,
                ..TaskInput::default()
            },
        )
        .await
        .unwrap();
        World {
            pool,
            first,
            second,
            dana,
            ravi,
            lena,
        }
    }

    fn sender() -> Settings {
        Settings {
            sender_name: "Sam Rivera".into(),
            sender_email: "sam@yourco.example".into(),
            ..Settings::default()
        }
    }

    #[tokio::test]
    async fn the_sheet_shows_everyone_and_renders_a_pdf() {
        let w = world().await;
        let mut s = sender();
        s.company_name = "Northwind".into();
        let sheet = sheet(&w.pool, &s, &w.second, Scope::AllOpen).await.unwrap();
        assert_eq!(sheet.scope, "All open");
        assert_eq!(sheet.short_code, "ACME");
        assert!(!sheet.people.is_empty());
        assert_eq!(sheet.people[0].side, "Customer");
        assert!(sheet.people.iter().any(|p| p.side == "Northwind"));
        let pdf = crate::report::pdf::render_action_items(&sheet).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        // FM_DUMP_PDF=/path/to/file.pdf cargo test the_sheet_shows  -> look at it.
        if let Some(path) = std::env::var_os("FM_DUMP_PDF") {
            std::fs::write(path, &pdf).unwrap();
        }
    }

    #[tokio::test]
    async fn this_meeting_lists_new_and_updated_open_tasks_per_owner() {
        let w = world().await;
        let people = preview(&w.pool, &sender(), &w.second, Scope::ThisMeeting)
            .await
            .unwrap();
        let names: Vec<&str> = people.iter().map(|p| p.name.as_str()).collect();
        // Customer team first; Lena's only task is closed, so she's left out.
        assert_eq!(names, ["Dana Whitfield", "Ravi Menon"]);
        let dana = &people[0];
        assert_eq!(dana.items.len(), 1);
        assert_eq!(dana.items[0].title, "Plan wave 2");
        assert!(!dana.items[0].supporting);
        assert_eq!(
            dana.items[0].latest_update.as_deref(),
            Some("Draft site list shared.")
        );
        let ravi = &people[1];
        assert!(ravi.items[0].supporting);
        assert!(ravi.body.contains("Plan wave 2  (supporting)"));
        assert!(
            dana.subject
                .starts_with("Your action items: SD-WAN Rollout – ")
        );
        assert!(dana.body.starts_with(
            "Hi Dana,\n\nHere are your action items from the SD-WAN Rollout meeting on "
        ));
        assert!(dana.body.contains("ACME-0002  Plan wave 2\n  Due Nov 23, 2099, 9:00 AM · Open · 20%\n  Latest update: Draft site list shared.\n  Next step: Confirm site contacts\n"));
        assert!(
            dana.body
                .ends_with("Please reply if anything has changed.\n\nSam Rivera\n")
        );
        let _ = (&w.first, &w.lena);
    }

    #[tokio::test]
    async fn all_open_adds_older_tasks_with_overdue_ones_first() {
        let w = world().await;
        let people = preview(&w.pool, &sender(), &w.second, Scope::AllOpen)
            .await
            .unwrap();
        let dana = people.iter().find(|p| p.contact_id == w.dana).unwrap();
        let titles: Vec<&str> = dana.items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Book change windows", "Plan wave 2"]);
        assert!(dana.items[0].overdue);
        assert!(
            dana.body
                .contains("OVERDUE, was due Jan 5, 2026, 9:00 AM · Delayed")
        );
        assert!(
            dana.subject
                .starts_with("Your open action items: SD-WAN Rollout")
        );
        assert!(!people.iter().any(|p| p.contact_id == w.lena));
    }

    #[tokio::test]
    async fn manual_sends_are_recorded_per_person_and_shown_next_time() {
        let w = world().await;
        let profile = std::env::temp_dir().join(format!("fm-ai-{}", new_id()));
        std::fs::create_dir_all(&profile).unwrap();
        let req = SendRequest {
            scope: Scope::ThisMeeting,
            contact_ids: vec![w.dana.clone(), w.ravi.clone()],
            note: String::new(),
            method: SendMethod::Manual,
        };
        let out = send(&w.pool, &profile, &w.second, req).await.unwrap();
        assert_eq!(out.sent, 2);
        let h = history(&w.pool, &w.second).await.unwrap();
        assert_eq!(h.len(), 2);
        assert!(
            h.iter()
                .all(|s| s.scope == Scope::ThisMeeting && s.item_count == 1)
        );
        let again = preview(&w.pool, &sender(), &w.second, Scope::ThisMeeting)
            .await
            .unwrap();
        assert!(again.iter().all(|p| p.last_sent.is_some()));
        std::fs::remove_dir_all(profile).unwrap();
    }

    #[tokio::test]
    async fn drafts_are_one_email_per_person_with_the_note() {
        let w = world().await;
        let profile = std::env::temp_dir().join(format!("fm-ai-{}", new_id()));
        std::fs::create_dir_all(&profile).unwrap();
        settings::save(&profile, &sender()).unwrap();
        let req = SendRequest {
            scope: Scope::ThisMeeting,
            contact_ids: vec![w.dana.clone(), w.ravi.clone()],
            note: "Thanks for a productive session.".into(),
            method: SendMethod::MailClient,
        };
        let out = send(&w.pool, &profile, &w.second, req).await.unwrap();
        assert_eq!(out.drafts.len(), 2);
        let dana = std::fs::read_to_string(
            out.drafts
                .iter()
                .find(|p| p.to_string_lossy().contains("Dana"))
                .unwrap(),
        )
        .unwrap();
        assert!(
            dana.contains("To: \"Dana Whitfield\" <dana@acme.example>")
                || dana.contains("To: Dana Whitfield <dana@acme.example>"),
            "{dana}"
        );
        assert!(
            !dana.contains("ravi@yourco.example"),
            "each person only sees their own list"
        );
        assert!(
            dana.contains(
                "Hi Dana,\r\n\r\nThanks for a productive session.\r\n\r\nHere are your action items"
            ),
            "{dana}"
        );
        assert!(!dana.contains("Content-Disposition: attachment"));
        std::fs::remove_dir_all(profile).unwrap();
    }

    #[tokio::test]
    async fn people_without_email_or_from_another_customer_are_refused() {
        let w = world().await;
        let profile = std::env::temp_dir().join(format!("fm-ai-{}", new_id()));
        std::fs::create_dir_all(&profile).unwrap();
        // Give Lena an open task so she's on the list, still without an email.
        let t = task::create(
            &w.pool,
            &w.second,
            new_task("Check licences", None, &w.lena, &[]),
        )
        .await
        .unwrap();
        let _ = t;
        let req = |ids: Vec<String>| SendRequest {
            scope: Scope::ThisMeeting,
            contact_ids: ids,
            note: String::new(),
            method: SendMethod::Manual,
        };
        let err = send(&w.pool, &profile, &w.second, req(vec![w.lena.clone()]))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("no email"), "{err}");
        assert!(
            send(&w.pool, &profile, &w.second, req(vec![]))
                .await
                .is_err()
        );
        let other = fixtures::customer(&w.pool, "Globex Health", "GLX").await;
        let stranger = fixtures::contact(&w.pool, &other.id, "Pat Doe").await;
        assert!(
            send(&w.pool, &profile, &w.second, req(vec![stranger.id]))
                .await
                .is_err()
        );
        let _ = meeting::get(&w.pool, &w.second).await.unwrap();
        std::fs::remove_dir_all(profile).unwrap();
    }

    #[tokio::test]
    async fn a_team_owned_task_reaches_every_member() {
        let w = world().await;
        let acme: String = sqlx::query_scalar("SELECT customer_id FROM meeting_series LIMIT 1")
            .fetch_one(&w.pool)
            .await
            .unwrap();
        let marcus = contact::create(
            &w.pool,
            &acme,
            person("Marcus Chen", "marcus@acme.example", Team::Customer),
        )
        .await
        .unwrap()
        .id;
        let series_id: String = sqlx::query_scalar("SELECT series_id FROM meeting WHERE id = ?")
            .bind(&w.second)
            .fetch_one(&w.pool)
            .await
            .unwrap();
        let net = crate::domain::team::create(&w.pool, &series_id, "Networking Team")
            .await
            .unwrap();
        crate::domain::team::set_members(
            &w.pool,
            &net.team.id,
            vec![w.dana.clone(), marcus.clone()],
        )
        .await
        .unwrap();
        let mut owned = new_task("Patch the core switches", None, &w.dana, &[]);
        owned.assignees.primary = None;
        owned.assignees.teams = vec![net.team.id.clone()];
        let t = task::create(&w.pool, &w.second, owned).await.unwrap();
        assert_eq!(t.teams, std::slice::from_ref(&net.team.id));
        let people = preview(&w.pool, &sender(), &w.second, Scope::ThisMeeting)
            .await
            .unwrap();
        let marcus_list = people.iter().find(|p| p.contact_id == marcus).unwrap();
        assert_eq!(
            marcus_list.items[0].via_team.as_deref(),
            Some("Networking Team")
        );
        assert!(
            marcus_list
                .body
                .contains("Patch the core switches  (via Networking Team)")
        );
        // Dana is in the team too; she gets it once.
        let dana = people.iter().find(|p| p.contact_id == w.dana).unwrap();
        assert_eq!(
            dana.items
                .iter()
                .filter(|i| i.title == "Patch the core switches")
                .count(),
            1
        );
        // The minutes name the team as owner.
        let m = crate::report::minutes::build(&w.pool, &w.second)
            .await
            .unwrap();
        let line = m
            .new_tasks
            .iter()
            .find(|l| l.title == "Patch the core switches")
            .unwrap();
        assert_eq!(
            (line.primary.as_deref(), line.teams.as_slice()),
            (None, ["Networking Team".to_string()].as_slice())
        );
        // Another series' team can't own it.
        let other = fixtures::series(&w.pool, &acme, "Quarterly Business Review").await;
        let theirs = crate::domain::team::create(&w.pool, &other.id, "Their Team")
            .await
            .unwrap();
        let input = AssigneesInput {
            teams: vec![theirs.team.id],
            primary: None,
            secondaries: vec![],
        };
        assert!(
            task::set_assignees(&w.pool, &t.task.id, input)
                .await
                .is_err()
        );
    }

    #[test]
    fn long_updates_are_shortened() {
        let long = "word ".repeat(80);
        assert!(shorten(&long).ends_with('…'));
        assert_eq!(shorten("  a\n b  "), "a b");
    }
}
