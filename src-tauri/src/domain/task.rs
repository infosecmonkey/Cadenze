use std::collections::{HashMap, HashSet};

use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqliteConnection, SqlitePool};

use crate::domain::{cascade, customer, links, meeting, series, team};
use crate::error::{AppError, AppResult};
use crate::util::{self, new_id, now};

/// Used for both severity and criticality.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[sqlx(rename_all = "PascalCase")]
pub enum Level {
    Low,
    #[default]
    Medium,
    High,
    Critical,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[sqlx(rename_all = "PascalCase")]
pub enum TaskStatus {
    #[default]
    Open,
    InProgress,
    Pending,
    Delayed,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct Task {
    pub id: String,
    pub customer_id: String,
    pub series_id: String,
    pub created_in_meeting_id: Option<String>,
    pub task_seq: i64,
    pub task_key: String,
    pub title: String,
    pub description: String,
    pub severity: Level,
    pub criticality: Level,
    pub status: TaskStatus,
    pub due_date: Option<String>,
    /// Local "HH:MM". None for tasks from before due times: due at the end of the day.
    #[serde(default)]
    pub due_time: Option<String>,
    pub percent_complete: i64,
    /// When the task was last closed; None while not closed.
    pub closed_at: Option<String>,
    /// Merged into this task (and closed).
    #[serde(default)]
    pub merged_into_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct TaskAssignee {
    pub id: String,
    pub task_id: String,
    pub contact_id: String,
    pub is_primary: bool,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct TaskUpdate {
    pub id: String,
    pub task_id: String,
    pub meeting_id: String,
    pub body: String,
    pub percent_complete: Option<i64>,
    /// Sent here from a merged item's history: that entry's id.
    #[serde(default)]
    pub copied_from: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

/// A task with what the UI needs to show it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaskView {
    #[serde(flatten)]
    pub task: Task,
    /// `Delayed` when past due and not closed, otherwise the stored status.
    pub effective_status: TaskStatus,
    pub assignees: Vec<TaskAssignee>,
    /// Teams that own the task (their members get it in action items).
    pub teams: Vec<String>,
    /// How many tasks and notes were merged into this one (its History tab).
    pub merged_count: i64,
    /// The key of the task this one was merged into.
    pub merged_into_key: Option<String>,
    /// Oldest first.
    pub updates: Vec<TaskUpdate>,
    /// Next steps, oldest first.
    pub steps: Vec<crate::domain::step::TaskStep>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TaskInput {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub severity: Level,
    #[serde(default)]
    pub criticality: Level,
    #[serde(default)]
    pub status: TaskStatus,
    /// "YYYY-MM-DD", or with a time: "YYYY-MM-DD HH:MM".
    #[serde(default)]
    pub due_date: Option<String>,
    /// "HH:MM". Missing with a due date: the default time.
    #[serde(default)]
    pub due_time: Option<String>,
}

/// When a due date is given without a time (Settings → Tasks can change it).
pub const DEFAULT_DUE_TIME: &str = "09:00";

/// "9:00", "09:00" or "9:00:00" as "09:00".
pub fn parse_time(s: &str) -> Option<String> {
    let s = s.trim();
    NaiveTime::parse_from_str(s, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(s, "%H:%M:%S"))
        .ok()
        .map(|t| t.format("%H:%M").to_string())
}

impl TaskInput {
    pub(crate) fn validated(self) -> AppResult<Self> {
        self.validated_with(DEFAULT_DUE_TIME)
    }

    /// Checks the fields; a due date without a time gets `default_time`.
    pub(crate) fn validated_with(self, default_time: &str) -> AppResult<Self> {
        let (due_date, due_time) = match self.due_date.as_deref().map(str::trim) {
            None | Some("") => (None, None),
            Some(d) => {
                let (day, time_in_date) = match d.split_once([' ', 'T']) {
                    Some((day, time)) => (day, Some(time)),
                    None => (d, None),
                };
                let day = NaiveDate::parse_from_str(day, "%Y-%m-%d")
                    .map_err(|_| AppError::Validation("Due date must be YYYY-MM-DD".into()))?;
                let time = match self
                    .due_time
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .or(time_in_date)
                {
                    Some(t) => parse_time(t).ok_or_else(|| {
                        AppError::Validation("Due time must be HH:MM, like 09:00 or 14:30".into())
                    })?,
                    None => parse_time(default_time).unwrap_or_else(|| DEFAULT_DUE_TIME.into()),
                };
                (Some(day.to_string()), Some(time))
            }
        };
        Ok(Self {
            title: util::required("Title", &self.title)?,
            description: self.description.trim().to_string(),
            due_date,
            due_time,
            ..self
        })
    }
}

/// Zero assignees is allowed (a task captured quickly). Otherwise there is
/// exactly one primary and any number of secondaries.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AssigneesInput {
    pub primary: Option<String>,
    #[serde(default)]
    pub secondaries: Vec<String>,
    /// Teams that own the task, with or without people.
    #[serde(default)]
    pub teams: Vec<String>,
}

impl AssigneesInput {
    /// `(contact_id, is_primary)` pairs, primary first.
    pub(crate) fn pairs(&self) -> AppResult<Vec<(&str, bool)>> {
        let mut out = Vec::new();
        match &self.primary {
            Some(p) => out.push((p.as_str(), true)),
            None if !self.secondaries.is_empty() => {
                return Err(AppError::Validation(
                    "A task with secondary owners needs a primary owner".into(),
                ));
            }
            None => {}
        }
        out.extend(self.secondaries.iter().map(|s| (s.as_str(), false)));
        let ids: Vec<&str> = out.iter().map(|(id, _)| *id).collect();
        links::ensure_unique(&ids, "Assignee")?;
        Ok(out)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewTask {
    #[serde(flatten)]
    pub task: TaskInput,
    #[serde(default)]
    pub assignees: AssigneesInput,
}

/// Now, in local time: due dates and times are local.
pub fn local_now() -> NaiveDateTime {
    Local::now().naive_local()
}

/// When a task is due: its date and time, or the end of the day for a task
/// with no time (from before due times).
pub fn due_at(due_date: Option<&str>, due_time: Option<&str>) -> Option<NaiveDateTime> {
    let day = NaiveDate::parse_from_str(due_date?, "%Y-%m-%d").ok()?;
    match due_time.and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok()) {
        Some(t) => Some(day.and_time(t)),
        None => day.succ_opt().map(|d| d.and_time(NaiveTime::MIN)),
    }
}

pub fn effective_status(
    status: TaskStatus,
    due_date: Option<&str>,
    due_time: Option<&str>,
    now: NaiveDateTime,
) -> TaskStatus {
    let overdue = due_at(due_date, due_time).is_some_and(|due| now >= due);
    if overdue && status != TaskStatus::Closed {
        TaskStatus::Delayed
    } else {
        status
    }
}

pub fn format_key(short_code: &str, seq: i64) -> String {
    format!("{short_code}-{seq:04}")
}

pub(crate) async fn get_task(pool: &SqlitePool, id: &str) -> AppResult<Task> {
    sqlx::query_as("SELECT * FROM task WHERE id = ? AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(AppError::NotFound("Task"))
}

pub async fn get(pool: &SqlitePool, id: &str) -> AppResult<TaskView> {
    let task = get_task(pool, id).await?;
    Ok(assemble(pool, vec![task], local_now()).await?.remove(0))
}

/// Attaches assignees, updates and effective status to each task, in order.
async fn assemble(
    pool: &SqlitePool,
    tasks: Vec<Task>,
    now: NaiveDateTime,
) -> AppResult<Vec<TaskView>> {
    let Some(series_id) = tasks.first().map(|t| t.series_id.clone()) else {
        return Ok(vec![]);
    };
    // Tasks in one call always share a series, so load its links in one go.
    let assignees: Vec<TaskAssignee> = sqlx::query_as(
        "SELECT a.* FROM task_assignee a JOIN task t ON t.id = a.task_id
         WHERE t.series_id = ? AND a.deleted_at IS NULL
         ORDER BY a.is_primary DESC, a.created_at",
    )
    .bind(&series_id)
    .fetch_all(pool)
    .await?;
    let updates: Vec<TaskUpdate> = sqlx::query_as(
        "SELECT u.* FROM task_update u JOIN task t ON t.id = u.task_id
         WHERE t.series_id = ? AND u.deleted_at IS NULL ORDER BY u.created_at",
    )
    .bind(&series_id)
    .fetch_all(pool)
    .await?;
    let steps: Vec<crate::domain::step::TaskStep> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{} JOIN task t ON t.id = s.task_id
         WHERE t.series_id = ? AND s.deleted_at IS NULL ORDER BY s.created_at",
        crate::domain::step::SELECT
    )))
    .bind(&series_id)
    .fetch_all(pool)
    .await?;
    let mut by_task_s: HashMap<String, Vec<crate::domain::step::TaskStep>> = HashMap::new();
    for s in steps {
        by_task_s.entry(s.task_id.clone()).or_default().push(s);
    }
    let mut by_task_a: HashMap<String, Vec<TaskAssignee>> = HashMap::new();
    for a in assignees {
        by_task_a.entry(a.task_id.clone()).or_default().push(a);
    }
    let mut by_task_t = team::teams_by_task(pool, &series_id).await?;
    let merged: Vec<(String, i64)> = sqlx::query_as(
        "SELECT into_id, COUNT(*) FROM (
           SELECT t.merged_into_id AS into_id FROM task t
            WHERE t.series_id = ?1 AND t.merged_into_id IS NOT NULL AND t.deleted_at IS NULL
           UNION ALL
           SELECT n.merged_into_task_id FROM note n JOIN task t ON t.id = n.merged_into_task_id
            WHERE t.series_id = ?1 AND n.deleted_at IS NULL)
         GROUP BY into_id",
    )
    .bind(&series_id)
    .fetch_all(pool)
    .await?;
    let merged: HashMap<String, i64> = merged.into_iter().collect();
    let keys: HashMap<String, String> =
        sqlx::query_as::<_, (String, String)>("SELECT id, task_key FROM task WHERE series_id = ?")
            .bind(&series_id)
            .fetch_all(pool)
            .await?
            .into_iter()
            .collect();
    let mut by_task_u: HashMap<String, Vec<TaskUpdate>> = HashMap::new();
    for u in updates {
        by_task_u.entry(u.task_id.clone()).or_default().push(u);
    }
    Ok(tasks
        .into_iter()
        .map(|task| TaskView {
            effective_status: effective_status(
                task.status,
                task.due_date.as_deref(),
                task.due_time.as_deref(),
                now,
            ),
            assignees: by_task_a.remove(&task.id).unwrap_or_default(),
            teams: by_task_t.remove(&task.id).unwrap_or_default(),
            merged_count: merged.get(&task.id).copied().unwrap_or(0),
            merged_into_key: task
                .merged_into_id
                .as_ref()
                .and_then(|id| keys.get(id).cloned()),
            updates: by_task_u.remove(&task.id).unwrap_or_default(),
            steps: by_task_s.remove(&task.id).unwrap_or_default(),
            task,
        })
        .collect())
}

/// Tasks shown in a meeting's feed: everything still open in the series, plus
/// tasks created, updated or touched during this meeting even if now closed.
/// Tasks created in a later-scheduled meeting are left out, so looking back
/// at an old meeting shows what was on the table then.
pub async fn for_meeting(
    pool: &SqlitePool,
    m: &meeting::Meeting,
    now: NaiveDateTime,
) -> AppResult<Vec<TaskView>> {
    let tasks: Vec<Task> = sqlx::query_as(
        "SELECT t.* FROM task t
         WHERE t.series_id = ?1 AND t.deleted_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM meeting cm WHERE cm.id = t.created_in_meeting_id
                           AND cm.scheduled_at > ?5)
           AND (t.status <> 'Closed'
                OR t.created_in_meeting_id = ?2
                OR EXISTS (SELECT 1 FROM task_update u WHERE u.task_id = t.id
                           AND u.meeting_id = ?2 AND u.deleted_at IS NULL)
                OR (?3 IS NOT NULL AND t.updated_at >= ?3 AND (?4 IS NULL OR t.updated_at <= ?4)))
         ORDER BY t.task_seq",
    )
    .bind(&m.series_id)
    .bind(&m.id)
    .bind(&m.started_at)
    .bind(&m.ended_at)
    .bind(&m.scheduled_at)
    .fetch_all(pool)
    .await?;
    assemble(pool, tasks, now).await
}

/// Where a task key such as `HIG-0010` points: the task, its series, and the
/// meeting to show it in (the series' running meeting, else its most recent
/// one that has happened, else its next one).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaskLink {
    pub task_id: String,
    pub task_key: String,
    pub series_id: String,
    pub meeting_id: Option<String>,
}

pub async fn find_by_key(pool: &SqlitePool, key: &str) -> AppResult<TaskLink> {
    let found: Option<(String, String, String)> = sqlx::query_as(
        "SELECT id, task_key, series_id FROM task WHERE task_key = ? COLLATE NOCASE
           AND deleted_at IS NULL",
    )
    .bind(key.trim())
    .fetch_optional(pool)
    .await?;
    let (task_id, task_key, series_id) =
        found.ok_or_else(|| AppError::Validation(format!("There's no task {}", key.trim())))?;
    let meeting_id: Option<String> = sqlx::query_scalar(
        "SELECT id FROM meeting WHERE series_id = ?1 AND deleted_at IS NULL
         ORDER BY status = 'InProgress' DESC, scheduled_at <= ?2 DESC,
                  CASE WHEN scheduled_at <= ?2 THEN scheduled_at END DESC, scheduled_at
         LIMIT 1",
    )
    .bind(&series_id)
    .bind(now())
    .fetch_optional(pool)
    .await?;
    Ok(TaskLink {
        task_id,
        task_key,
        series_id,
        meeting_id,
    })
}

/// Every task in a series that isn't closed, whichever meeting it came from.
pub async fn open_in_series(
    pool: &SqlitePool,
    series_id: &str,
    now: NaiveDateTime,
) -> AppResult<Vec<TaskView>> {
    let tasks: Vec<Task> = sqlx::query_as(
        "SELECT * FROM task WHERE series_id = ? AND deleted_at IS NULL AND status <> 'Closed'
         ORDER BY task_seq",
    )
    .bind(series_id)
    .fetch_all(pool)
    .await?;
    assemble(pool, tasks, now).await
}

pub async fn create(pool: &SqlitePool, meeting_id: &str, new: NewTask) -> AppResult<TaskView> {
    let m = meeting::get(pool, meeting_id).await?;
    let s = series::get(pool, &m.series_id).await?;
    let c = customer::get(pool, &s.customer_id).await?;
    let input = new.task.validated()?;
    let pairs = new.assignees.pairs()?;
    let ids: Vec<&str> = pairs.iter().map(|(id, _)| *id).collect();
    series::ensure_contacts_belong(pool, &c.id, &ids).await?;
    let teams: Vec<&str> = new.assignees.teams.iter().map(String::as_str).collect();
    team::ensure_teams_belong(pool, &s.id, &teams).await?;

    // Retry if a concurrent insert took the same key first.
    for _ in 0..3 {
        let now = now();
        let mut tx = pool.begin().await?;
        let inserted = insert(
            &mut tx,
            &c,
            &s.id,
            Some(meeting_id),
            &input,
            &pairs,
            0,
            &now,
        )
        .await;
        match inserted {
            Err(AppError::Db(sqlx::Error::Database(e))) if e.is_unique_violation() => continue,
            Err(e) => return Err(e),
            Ok(id) => {
                team::sync_task_teams(&mut tx, &id, &teams, &now).await?;
                tx.commit().await?;
                return get(pool, &id).await;
            }
        }
    }
    Err(AppError::Conflict(
        "Could not allocate a task key, try again".into(),
    ))
}

/// Inserts a validated task with the next key for the customer, inside the
/// caller's transaction. The sequence is MAX + 1 over all of the customer's
/// tasks, deleted ones included, so a key is never reused.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert(
    conn: &mut SqliteConnection,
    customer: &customer::Customer,
    series_id: &str,
    created_in_meeting_id: Option<&str>,
    input: &TaskInput,
    assignees: &[(&str, bool)],
    percent_complete: i64,
    now: &str,
) -> AppResult<String> {
    let id = new_id();
    let seq: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(task_seq), 0) + 1 FROM task WHERE customer_id = ?")
            .bind(&customer.id)
            .fetch_one(&mut *conn)
            .await?;
    sqlx::query(
        "INSERT INTO task (id, customer_id, series_id, created_in_meeting_id, task_seq,
                           task_key, title, description, severity, criticality, status,
                           due_date, percent_complete, closed_at, created_at, updated_at, due_time)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
                 CASE WHEN ?11 = 'Closed' THEN ?14 END, ?14, ?14, ?15)",
    )
    .bind(&id)
    .bind(&customer.id)
    .bind(series_id)
    .bind(created_in_meeting_id)
    .bind(seq)
    .bind(format_key(&customer.short_code, seq))
    .bind(&input.title)
    .bind(&input.description)
    .bind(input.severity)
    .bind(input.criticality)
    .bind(input.status)
    .bind(&input.due_date)
    .bind(percent_complete)
    .bind(now)
    .bind(&input.due_time)
    .execute(&mut *conn)
    .await?;
    sync_assignees(conn, &id, assignees, now).await?;
    Ok(id)
}

pub async fn update(pool: &SqlitePool, id: &str, input: TaskInput) -> AppResult<TaskView> {
    get_task(pool, id).await?;
    let input = input.validated()?;
    sqlx::query(
        "UPDATE task SET title = ?1, description = ?2, severity = ?3, criticality = ?4,
                         status = ?5, due_date = ?6, updated_at = ?7,
                         closed_at = CASE WHEN ?5 = 'Closed' THEN COALESCE(closed_at, ?7) END,
                         due_time = ?9
         WHERE id = ?8",
    )
    .bind(&input.title)
    .bind(&input.description)
    .bind(input.severity)
    .bind(input.criticality)
    .bind(input.status)
    .bind(&input.due_date)
    .bind(now())
    .bind(id)
    .bind(&input.due_time)
    .execute(pool)
    .await?;
    get(pool, id).await
}

pub async fn set_assignees(
    pool: &SqlitePool,
    id: &str,
    input: AssigneesInput,
) -> AppResult<TaskView> {
    let task = get_task(pool, id).await?;
    let pairs = input.pairs()?;
    let ids: Vec<&str> = pairs.iter().map(|(id, _)| *id).collect();
    series::ensure_contacts_belong(pool, &task.customer_id, &ids).await?;
    let teams: Vec<&str> = input.teams.iter().map(String::as_str).collect();
    team::ensure_teams_belong(pool, &task.series_id, &teams).await?;
    let now = now();
    let mut tx = pool.begin().await?;
    sync_assignees(&mut tx, id, &pairs, &now).await?;
    team::sync_task_teams(&mut tx, id, &teams, &now).await?;
    sqlx::query("UPDATE task SET updated_at = ?1 WHERE id = ?2")
        .bind(&now)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    get(pool, id).await
}

/// Diffs assignee rows. Demotions and removals run before promotions so the
/// one-primary index is never violated mid-way.
async fn sync_assignees(
    conn: &mut SqliteConnection,
    task_id: &str,
    wanted: &[(&str, bool)],
    now: &str,
) -> AppResult<()> {
    let rows: Vec<TaskAssignee> = sqlx::query_as(
        "SELECT * FROM task_assignee WHERE task_id = ?
         ORDER BY deleted_at IS NOT NULL, updated_at DESC",
    )
    .bind(task_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut by_contact: HashMap<String, TaskAssignee> = HashMap::new();
    for row in rows {
        by_contact.entry(row.contact_id.clone()).or_insert(row);
    }
    let wanted_map: HashMap<&str, bool> = wanted.iter().copied().collect();

    for row in by_contact.values() {
        if row.deleted_at.is_some() {
            continue;
        }
        match wanted_map.get(row.contact_id.as_str()) {
            None => {
                sqlx::query(
                    "UPDATE task_assignee SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                )
                .bind(now)
                .bind(&row.id)
                .execute(&mut *conn)
                .await?;
            }
            Some(false) if row.is_primary => {
                sqlx::query(
                    "UPDATE task_assignee SET is_primary = 0, updated_at = ?1 WHERE id = ?2",
                )
                .bind(now)
                .bind(&row.id)
                .execute(&mut *conn)
                .await?;
            }
            _ => {}
        }
    }
    let live_seen: HashSet<&str> = by_contact
        .values()
        .filter(|r| r.deleted_at.is_none())
        .map(|r| r.contact_id.as_str())
        .collect();
    for (contact_id, is_primary) in wanted {
        match by_contact.get(*contact_id) {
            Some(row) if live_seen.contains(contact_id) && (row.is_primary || !*is_primary) => {}
            Some(row) => {
                sqlx::query(
                    "UPDATE task_assignee SET is_primary = ?1, deleted_at = NULL, updated_at = ?2
                     WHERE id = ?3",
                )
                .bind(*is_primary)
                .bind(now)
                .bind(&row.id)
                .execute(&mut *conn)
                .await?;
            }
            None => {
                sqlx::query(
                    "INSERT INTO task_assignee (id, task_id, contact_id, is_primary, created_at,
                                                updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                )
                .bind(new_id())
                .bind(task_id)
                .bind(*contact_id)
                .bind(*is_primary)
                .bind(now)
                .execute(&mut *conn)
                .await?;
            }
        }
    }
    Ok(())
}

pub async fn delete(pool: &SqlitePool, id: &str) -> AppResult<()> {
    get_task(pool, id).await?;
    let now = now();
    let mut tx = pool.begin().await?;
    cascade::tasks(&mut tx, cascade::TASK_BY_ID, id, &now).await?;
    tx.commit().await?;
    Ok(())
}

/// Records an update given in a meeting. A percentage also becomes the
/// task's current percent complete.
pub async fn add_update(
    pool: &SqlitePool,
    task_id: &str,
    meeting_id: &str,
    body: String,
    percent_complete: Option<i64>,
) -> AppResult<TaskView> {
    let task = get_task(pool, task_id).await?;
    let m = meeting::get(pool, meeting_id).await?;
    if m.series_id != task.series_id {
        return Err(AppError::Validation(
            "Updates must be given in a meeting of the task's series".into(),
        ));
    }
    let body = body.trim().to_string();
    check_update(&body, percent_complete)?;
    let now = now();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO task_update (id, task_id, meeting_id, body, percent_complete, created_at,
                                  updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
    )
    .bind(new_id())
    .bind(task_id)
    .bind(meeting_id)
    .bind(&body)
    .bind(percent_complete)
    .bind(&now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE task SET percent_complete = COALESCE(?1, percent_complete), updated_at = ?2
         WHERE id = ?3",
    )
    .bind(percent_complete)
    .bind(&now)
    .bind(task_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    get(pool, task_id).await
}

fn check_update(body: &str, percent_complete: Option<i64>) -> AppResult<()> {
    if body.is_empty() && percent_complete.is_none() {
        return Err(AppError::Validation(
            "Write an update or set a percentage".into(),
        ));
    }
    if percent_complete.is_some_and(|p| !(0..=100).contains(&p)) {
        return Err(AppError::Validation(
            "Percent complete must be between 0 and 100".into(),
        ));
    }
    Ok(())
}

/// Corrects an update (say, a % complete missed when it was given). The
/// task's % complete then follows its latest update again.
pub async fn edit_update(
    pool: &SqlitePool,
    update_id: &str,
    body: String,
    percent_complete: Option<i64>,
) -> AppResult<TaskView> {
    let task_id: String =
        sqlx::query_scalar("SELECT task_id FROM task_update WHERE id = ? AND deleted_at IS NULL")
            .bind(update_id)
            .fetch_optional(pool)
            .await?
            .ok_or(AppError::NotFound("Update"))?;
    let body = body.trim().to_string();
    check_update(&body, percent_complete)?;
    let now = now();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE task_update SET body = ?1, percent_complete = ?2, updated_at = ?3 WHERE id = ?4",
    )
    .bind(&body)
    .bind(percent_complete)
    .bind(&now)
    .bind(update_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE task SET percent_complete = {}, updated_at = ?1 WHERE id = ?2",
        cascade::LATEST_PERCENT
    )))
    .bind(&now)
    .bind(&task_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    get(pool, &task_id).await
}

pub async fn delete_update(pool: &SqlitePool, update_id: &str) -> AppResult<TaskView> {
    let task_id: String =
        sqlx::query_scalar("SELECT task_id FROM task_update WHERE id = ? AND deleted_at IS NULL")
            .bind(update_id)
            .fetch_optional(pool)
            .await?
            .ok_or(AppError::NotFound("Update"))?;
    let now = now();
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE task_update SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2")
        .bind(&now)
        .bind(update_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE task SET percent_complete = {}, updated_at = ?1 WHERE id = ?2",
        cascade::LATEST_PERCENT
    )))
    .bind(&now)
    .bind(&task_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    get(pool, &task_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::fixtures;

    fn date(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn new(title: &str) -> NewTask {
        NewTask {
            task: TaskInput {
                title: title.into(),
                ..Default::default()
            },
            assignees: AssigneesInput::default(),
        }
    }

    async fn setup(pool: &SqlitePool) -> (String, String, meeting::Meeting) {
        let acme = fixtures::customer(pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(pool, &acme.id, "Bi-Weekly Engineering").await;
        let m = fixtures::meeting(pool, &s.id, "2026-10-15T14:00:00Z").await;
        (acme.id, s.id, m)
    }

    #[test]
    fn delayed_when_past_due_and_not_closed() {
        // Tasks from before due times: due at the end of their day.
        let now = date("2026-10-29").and_hms_opt(10, 0, 0).unwrap();
        let e = |s, d| effective_status(s, d, None, now);
        assert_eq!(e(TaskStatus::Open, Some("2026-10-28")), TaskStatus::Delayed);
        assert_eq!(
            e(TaskStatus::Pending, Some("2026-10-28")),
            TaskStatus::Delayed
        );
        assert_eq!(e(TaskStatus::Open, Some("2026-10-29")), TaskStatus::Open);
        assert_eq!(
            e(TaskStatus::Closed, Some("2026-01-01")),
            TaskStatus::Closed
        );
        assert_eq!(e(TaskStatus::InProgress, None), TaskStatus::InProgress);
    }

    #[test]
    fn a_due_time_makes_it_late_once_that_time_passes() {
        let at = |h, m| date("2026-10-29").and_hms_opt(h, m, 0).unwrap();
        let e = |now| effective_status(TaskStatus::Open, Some("2026-10-29"), Some("09:00"), now);
        assert_eq!(e(at(8, 59)), TaskStatus::Open);
        assert_eq!(e(at(9, 0)), TaskStatus::Delayed);
        assert_eq!(
            due_at(Some("2026-10-29"), None),
            Some(date("2026-10-30").and_hms_opt(0, 0, 0).unwrap())
        );
    }

    #[test]
    fn a_due_date_without_a_time_gets_the_default() {
        let input = |date: &str, time: Option<&str>| TaskInput {
            title: "Order switches".into(),
            due_date: Some(date.into()),
            due_time: time.map(Into::into),
            ..Default::default()
        };
        let v = input("2026-11-05", None).validated().unwrap();
        assert_eq!(v.due_time.as_deref(), Some("09:00"));
        let v = input("2026-11-05", None).validated_with("8:30").unwrap();
        assert_eq!(v.due_time.as_deref(), Some("08:30"));
        let v = input("2026-11-05", Some("14:30")).validated().unwrap();
        assert_eq!(v.due_time.as_deref(), Some("14:30"));
        let v = input("2026-11-05 16:00", None).validated().unwrap();
        assert_eq!(
            (v.due_date.as_deref(), v.due_time.as_deref()),
            (Some("2026-11-05"), Some("16:00"))
        );
        assert!(input("2026-11-05", Some("25:00")).validated().is_err());
        // No date, no time.
        let v = TaskInput {
            title: "x".into(),
            due_time: Some("10:00".into()),
            ..Default::default()
        }
        .validated()
        .unwrap();
        assert_eq!(v.due_time, None);
    }

    #[test]
    fn keys_are_zero_padded() {
        assert_eq!(format_key("ACME", 42), "ACME-0042");
        assert_eq!(format_key("ACME", 12345), "ACME-12345");
    }

    #[tokio::test]
    async fn a_task_key_finds_its_task_and_the_meeting_to_show_it_in() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let past = fixtures::meeting(&pool, &s.id, "2026-01-15T14:00:00Z").await;
        let later = fixtures::meeting(&pool, &s.id, "2026-03-15T14:00:00Z").await;
        let future = fixtures::meeting(&pool, &s.id, "2099-01-15T14:00:00Z").await;
        let t = fixtures::task(&pool, &past.id, "Upgrade firmware").await;
        let link = find_by_key(&pool, "acme-0001").await.unwrap();
        assert_eq!(
            (link.task_id.as_str(), link.task_key.as_str()),
            (t.task.id.as_str(), "ACME-0001")
        );
        // The most recent meeting that has happened, not the planned one.
        assert_eq!(link.meeting_id.as_deref(), Some(later.id.as_str()));
        // A running meeting wins.
        meeting::start(&pool, &future.id).await.unwrap();
        assert_eq!(
            find_by_key(&pool, "ACME-0001")
                .await
                .unwrap()
                .meeting_id
                .as_deref(),
            Some(future.id.as_str())
        );
        assert!(find_by_key(&pool, "ACME-9999").await.is_err());
    }

    #[tokio::test]
    async fn an_update_can_be_corrected_and_percent_follows() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let t = fixtures::task(&pool, &m.id, "Upgrade firmware").await;
        let first = add_update(&pool, &t.task.id, &m.id, "Lab ready".into(), Some(30))
            .await
            .unwrap();
        // The % was missed on the second update.
        let v = add_update(&pool, &t.task.id, &m.id, "Tested failover".into(), None)
            .await
            .unwrap();
        assert_eq!(v.task.percent_complete, 30);
        let missed = v.updates.last().unwrap().id.clone();
        let v = edit_update(&pool, &missed, " Tested failover ".into(), Some(60))
            .await
            .unwrap();
        assert_eq!(v.task.percent_complete, 60);
        assert_eq!(v.updates.last().unwrap().body, "Tested failover");
        assert_eq!(v.updates.last().unwrap().percent_complete, Some(60));
        // Correcting an older one leaves the task on its latest %.
        let older = first.updates[0].id.clone();
        let v = edit_update(&pool, &older, "Lab racked".into(), Some(25))
            .await
            .unwrap();
        assert_eq!(v.task.percent_complete, 60);
        // Same rules as adding one.
        assert!(
            edit_update(&pool, &missed, "  ".into(), None)
                .await
                .is_err()
        );
        assert!(
            edit_update(&pool, &missed, "x".into(), Some(101))
                .await
                .is_err()
        );
        assert!(
            edit_update(&pool, "missing", "x".into(), None)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn keys_are_sequential_per_customer_and_never_reused() {
        let pool = test_pool().await;
        let (_, s_id, m) = setup(&pool).await;
        let a = create(&pool, &m.id, new("Upgrade firewall firmware"))
            .await
            .unwrap();
        let b = create(&pool, &m.id, new("Review SD-WAN rules"))
            .await
            .unwrap();
        assert_eq!(a.task.task_key, "ACME-0001");
        assert_eq!(b.task.task_key, "ACME-0002");
        assert_eq!(a.task.series_id, s_id);
        assert_eq!(a.task.created_in_meeting_id.as_deref(), Some(m.id.as_str()));

        delete(&pool, &b.task.id).await.unwrap();
        let c = create(&pool, &m.id, new("Schedule maintenance window"))
            .await
            .unwrap();
        assert_eq!(c.task.task_key, "ACME-0003");

        // Another series of the same customer continues the sequence.
        let acme_id = a.task.customer_id.clone();
        let other = fixtures::series(&pool, &acme_id, "QBR").await;
        let om = fixtures::meeting(&pool, &other.id, "2026-11-01T14:00:00Z").await;
        assert_eq!(
            create(&pool, &om.id, new("X")).await.unwrap().task.task_key,
            "ACME-0004"
        );

        // A different customer starts at 1.
        let globex = fixtures::customer(&pool, "Globex Health", "GLX").await;
        let gs = fixtures::series(&pool, &globex.id, "Weekly").await;
        let gm = fixtures::meeting(&pool, &gs.id, "2026-11-01T14:00:00Z").await;
        assert_eq!(
            create(&pool, &gm.id, new("Y")).await.unwrap().task.task_key,
            "GLX-0001"
        );
    }

    #[tokio::test]
    async fn validates_input() {
        let pool = test_pool().await;
        let (_, _, m) = setup(&pool).await;
        assert!(matches!(
            create(&pool, &m.id, new(" ")).await,
            Err(AppError::Validation(_))
        ));
        let mut bad_date = new("Task");
        bad_date.task.due_date = Some("10/31/2026".into());
        assert!(matches!(
            create(&pool, &m.id, bad_date).await,
            Err(AppError::Validation(_))
        ));
        let mut blank_date = new("Task");
        blank_date.task.due_date = Some(" ".into());
        assert_eq!(
            create(&pool, &m.id, blank_date)
                .await
                .unwrap()
                .task
                .due_date,
            None
        );
    }

    #[tokio::test]
    async fn assignees_need_one_primary() {
        let pool = test_pool().await;
        let (acme_id, _, m) = setup(&pool).await;
        let dana = fixtures::contact(&pool, &acme_id, "Dana Whitfield").await;
        let ravi = fixtures::contact(&pool, &acme_id, "Ravi Menon").await;
        let lena = fixtures::contact(&pool, &acme_id, "Lena Ortiz").await;

        let mut t = new("Upgrade firewall firmware");
        t.assignees = AssigneesInput {
            teams: vec![],
            primary: Some(dana.id.clone()),
            secondaries: vec![ravi.id.clone()],
        };
        let v = create(&pool, &m.id, t).await.unwrap();
        assert_eq!(v.assignees.len(), 2);
        assert!(v.assignees[0].is_primary && v.assignees[0].contact_id == dana.id);

        // Swap primary and secondary in one call.
        let v = set_assignees(
            &pool,
            &v.task.id,
            AssigneesInput {
                teams: vec![],
                primary: Some(ravi.id.clone()),
                secondaries: vec![dana.id.clone(), lena.id.clone()],
            },
        )
        .await
        .unwrap();
        let primary: Vec<_> = v.assignees.iter().filter(|a| a.is_primary).collect();
        assert_eq!(primary.len(), 1);
        assert_eq!(primary[0].contact_id, ravi.id);
        assert_eq!(v.assignees.len(), 3);

        let no_primary = set_assignees(
            &pool,
            &v.task.id,
            AssigneesInput {
                teams: vec![],
                primary: None,
                secondaries: vec![dana.id.clone()],
            },
        )
        .await;
        assert!(matches!(no_primary, Err(AppError::Validation(_))));
        let dup = set_assignees(
            &pool,
            &v.task.id,
            AssigneesInput {
                teams: vec![],
                primary: Some(dana.id.clone()),
                secondaries: vec![dana.id.clone()],
            },
        )
        .await;
        assert!(matches!(dup, Err(AppError::Validation(_))));

        let cleared = set_assignees(&pool, &v.task.id, AssigneesInput::default())
            .await
            .unwrap();
        assert!(cleared.assignees.is_empty());
    }

    #[tokio::test]
    async fn assignees_must_belong_to_customer() {
        let pool = test_pool().await;
        let (_, _, m) = setup(&pool).await;
        let globex = fixtures::customer(&pool, "Globex Health", "GLX").await;
        let mia = fixtures::contact(&pool, &globex.id, "Mia Chen").await;
        let mut t = new("Task");
        t.assignees.primary = Some(mia.id);
        assert!(matches!(
            create(&pool, &m.id, t).await,
            Err(AppError::Validation(_))
        ));
    }

    #[tokio::test]
    async fn updates_drive_percent_complete() {
        let pool = test_pool().await;
        let (_, _, m) = setup(&pool).await;
        let t = create(&pool, &m.id, new("Upgrade firewall firmware"))
            .await
            .unwrap();
        let id = t.task.id;
        let v = add_update(&pool, &id, &m.id, "Lab tested".into(), Some(40))
            .await
            .unwrap();
        assert_eq!(v.task.percent_complete, 40);
        let v = add_update(&pool, &id, &m.id, "Waiting on change window".into(), None)
            .await
            .unwrap();
        assert_eq!(v.task.percent_complete, 40);
        let v = add_update(&pool, &id, &m.id, String::new(), Some(75))
            .await
            .unwrap();
        assert_eq!(v.task.percent_complete, 75);
        assert_eq!(v.updates.len(), 3);

        // Removing the latest update falls back to the previous percentage.
        let latest = v.updates.last().unwrap().id.clone();
        let v = delete_update(&pool, &latest).await.unwrap();
        assert_eq!(v.task.percent_complete, 40);

        assert!(matches!(
            add_update(&pool, &id, &m.id, " ".into(), None).await,
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            add_update(&pool, &id, &m.id, "x".into(), Some(101)).await,
            Err(AppError::Validation(_))
        ));
    }

    #[tokio::test]
    async fn update_from_other_series_is_rejected() {
        let pool = test_pool().await;
        let (acme_id, _, m) = setup(&pool).await;
        let t = create(&pool, &m.id, new("Task")).await.unwrap();
        let other = fixtures::series(&pool, &acme_id, "QBR").await;
        let om = fixtures::meeting(&pool, &other.id, "2026-11-01T14:00:00Z").await;
        assert!(matches!(
            add_update(&pool, &t.task.id, &om.id, "x".into(), None).await,
            Err(AppError::Validation(_))
        ));
    }

    #[tokio::test]
    async fn feed_carries_open_tasks_and_keeps_this_meetings_closed_ones() {
        let pool = test_pool().await;
        let (_, s_id, first) = setup(&pool).await;
        let open = create(&pool, &first.id, new("Carried over")).await.unwrap();
        let closed_before = create(&pool, &first.id, new("Closed last time"))
            .await
            .unwrap();
        let mut input = TaskInput {
            title: "Closed last time".into(),
            status: TaskStatus::Closed,
            ..Default::default()
        };
        update(&pool, &closed_before.task.id, input.clone())
            .await
            .unwrap();
        meeting::start(&pool, &first.id).await.unwrap();
        meeting::stop(&pool, &first.id).await.unwrap();

        let second = fixtures::meeting(&pool, &s_id, "2026-10-29T14:00:00Z").await;
        let second = meeting::start(&pool, &second.id).await.unwrap();
        let mine = create(&pool, &second.id, new("New this meeting"))
            .await
            .unwrap();
        // Closed during this meeting: still shown so it doesn't vanish mid-meeting.
        input.title = "New this meeting".into();
        update(&pool, &mine.task.id, input).await.unwrap();

        let keys: Vec<_> = for_meeting(
            &pool,
            &meeting::get(&pool, &second.id).await.unwrap(),
            local_now(),
        )
        .await
        .unwrap()
        .into_iter()
        .map(|v| v.task.task_key)
        .collect();
        assert_eq!(
            keys,
            [open.task.task_key.clone(), mine.task.task_key.clone()]
        );

        // Looking back at the first meeting: tasks created later are not shown.
        let first = meeting::get(&pool, &first.id).await.unwrap();
        let keys: Vec<_> = for_meeting(&pool, &first, local_now())
            .await
            .unwrap()
            .into_iter()
            .map(|v| v.task.task_key)
            .collect();
        assert!(keys.contains(&open.task.task_key));
        assert!(!keys.contains(&mine.task.task_key));
    }

    #[tokio::test]
    async fn effective_status_is_attached() {
        let pool = test_pool().await;
        let (_, _, m) = setup(&pool).await;
        let mut t = new("Overdue");
        t.task.due_date = Some("2020-01-01".into());
        let v = create(&pool, &m.id, t).await.unwrap();
        assert_eq!(v.task.status, TaskStatus::Open);
        assert_eq!(v.effective_status, TaskStatus::Delayed);
    }

    #[tokio::test]
    async fn deleting_a_task_removes_its_links() {
        let pool = test_pool().await;
        let (acme_id, _, m) = setup(&pool).await;
        let dana = fixtures::contact(&pool, &acme_id, "Dana Whitfield").await;
        let mut t = new("Task");
        t.assignees.primary = Some(dana.id);
        let v = create(&pool, &m.id, t).await.unwrap();
        add_update(&pool, &v.task.id, &m.id, "x".into(), Some(10))
            .await
            .unwrap();
        delete(&pool, &v.task.id).await.unwrap();
        assert!(matches!(
            get(&pool, &v.task.id).await,
            Err(AppError::NotFound(_))
        ));
        let live: i64 = sqlx::query_scalar(
            "SELECT (SELECT COUNT(*) FROM task_assignee WHERE deleted_at IS NULL)
                  + (SELECT COUNT(*) FROM task_update WHERE deleted_at IS NULL)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(live, 0);
    }
}
