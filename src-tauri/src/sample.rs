//! Sample data for a first look at the app: two fictional customers with
//! contacts, series, past meetings (attendance, tasks moving along, notes,
//! decisions) and upcoming ones. Everything is made up and marked as sample
//! in the customer notes, so it's easy to recognise and delete.

use chrono::{Duration, NaiveDate, TimeZone, Utc};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::domain::contact::{self, ContactInput, Team};
use crate::domain::customer::{self, CustomerInput};
use crate::domain::decision::{self, DecisionInput};
use crate::domain::meeting::{self, MeetingInput};
use crate::domain::series::{self, Cadence, SeriesInput, StakeholderInput, StakeholderRole};
use crate::domain::task::{self, AssigneesInput, Level, NewTask, TaskInput, TaskStatus};
use crate::domain::{note, roll_call};
use crate::error::{AppError, AppResult};
use crate::util::format_utc;

pub const NOTE: &str = "Sample data: a fictional customer to explore Cadenze. Safe to delete.";

#[derive(Debug, Serialize, PartialEq)]
pub struct SampleSummary {
    pub customers: usize,
    pub meetings: usize,
    pub tasks: usize,
}

fn person(team: Team, name: &str, title: &str, email: &str, org: &str) -> ContactInput {
    ContactInput {
        team,
        full_name: name.into(),
        organization: org.into(),
        title: title.into(),
        email: email.into(),
        phone: String::new(),
        notes: String::new(),
    }
}

fn at_hm(day: NaiveDate, hour: u32, minute: u32) -> String {
    format_utc(Utc.from_utc_datetime(&day.and_hms_opt(hour, minute, 0).expect("valid time")))
}

fn at(day: NaiveDate, hour: u32) -> String {
    at_hm(day, hour, 0)
}

/// The sample account manager. Deliberately not a shared contact: shared
/// contacts appear under every customer, and sample data must not reach yours.
async fn account_manager(pool: &SqlitePool, customer_id: &str) -> AppResult<String> {
    Ok(contact::create(
        pool,
        customer_id,
        person(
            Team::Internal,
            "Alex Moreno",
            "Account Manager",
            "alex.moreno@yourco.example",
            "",
        ),
    )
    .await?
    .id)
}

struct Built {
    meetings: usize,
    tasks: usize,
}

/// A past meeting: started, people checked in, then stopped, all backdated
/// to its scheduled time so durations and timelines look real.
async fn hold(
    pool: &SqlitePool,
    meeting_id: &str,
    day: NaiveDate,
    hour: u32,
    present: &[&str],
) -> AppResult<()> {
    meeting::start(pool, meeting_id).await?;
    for c in present {
        roll_call::set_present(pool, meeting_id, c, true).await?;
    }
    meeting::stop(pool, meeting_id).await?;
    let (start, end) = (at(day, hour), at_hm(day, hour, 47));
    sqlx::query("UPDATE meeting SET started_at = ?1, ended_at = ?2 WHERE id = ?3")
        .bind(&start)
        .bind(&end)
        .bind(meeting_id)
        .execute(pool)
        .await?;
    let roll_call = "UPDATE roll_call SET checked_in_at = ?1 WHERE meeting_id = ?2";
    for sql in [
        roll_call,
        "UPDATE task_update SET created_at = ?1 WHERE meeting_id = ?2",
        "UPDATE note SET created_at = ?1 WHERE meeting_id = ?2",
        "UPDATE decision SET created_at = ?1 WHERE meeting_id = ?2",
    ] {
        sqlx::query(sql)
            .bind(&start)
            .bind(meeting_id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

fn new_task(
    title: &str,
    severity: Level,
    due: Option<NaiveDate>,
    primary: &str,
    secondaries: &[&str],
) -> NewTask {
    NewTask {
        task: TaskInput {
            title: title.into(),
            description: String::new(),
            severity,
            criticality: severity,
            status: TaskStatus::Open,
            due_date: due.map(|d| d.format("%Y-%m-%d").to_string()),
            due_time: None,
        },
        assignees: AssigneesInput {
            teams: vec![],
            primary: Some(primary.into()),
            secondaries: secondaries.iter().map(|s| s.to_string()).collect(),
        },
    }
}

async fn set_status(pool: &SqlitePool, task: &task::TaskView, status: TaskStatus) -> AppResult<()> {
    let t = &task.task;
    task::update(
        pool,
        &t.id,
        TaskInput {
            title: t.title.clone(),
            description: t.description.clone(),
            severity: t.severity,
            criticality: t.criticality,
            status,
            due_date: t.due_date.clone(),
            due_time: t.due_time.clone(),
        },
    )
    .await?;
    Ok(())
}

async fn northwind(pool: &SqlitePool, today: NaiveDate) -> AppResult<Built> {
    let c = customer::create(
        pool,
        CustomerInput {
            name: "Northwind Logistics".into(),
            short_code: "NWND".into(),
            notes: NOTE.into(),
        },
    )
    .await?;
    let manager_id = account_manager(pool, &c.id).await?;
    let manager = manager_id.as_str();
    let dana = contact::create(
        pool,
        &c.id,
        person(
            Team::Customer,
            "Dana Whitfield",
            "IT Director",
            "dana.whitfield@northwind.example",
            "Northwind Logistics",
        ),
    )
    .await?
    .id;
    let marcus = contact::create(
        pool,
        &c.id,
        person(
            Team::Customer,
            "Marcus Chen",
            "Senior Network Engineer",
            "marcus.chen@northwind.example",
            "Northwind Logistics",
        ),
    )
    .await?
    .id;
    let priya = contact::create(
        pool,
        &c.id,
        person(
            Team::Customer,
            "Priya Natarajan",
            "Security Analyst",
            "priya.natarajan@northwind.example",
            "Northwind Logistics",
        ),
    )
    .await?
    .id;
    let lena = contact::create(
        pool,
        &c.id,
        person(
            Team::Partner,
            "Lena Ortiz",
            "Solutions Architect",
            "lena.ortiz@bluepeak.example",
            "Bluepeak Integrators",
        ),
    )
    .await?
    .id;

    let rollout = series::create(
        pool,
        &c.id,
        SeriesInput {
                default_join_mode: None,
                owner_contact_id: None,
            name: "Bi-Weekly SD-WAN Rollout".into(),
            cadence: Cadence::BiWeekly,
            goals: "- Move all 42 distribution centers to SD-WAN by the end of Q1\n- Retire the MPLS contract".into(),
            intent: "Track site cutovers, unblock the change board, and keep the partner and Northwind aligned.".into(),
            color: None,
        },
    )
    .await?;
    series::set_stakeholders(
        pool,
        &rollout.id,
        [
            (dana.as_str(), StakeholderRole::PointOfContact),
            (marcus.as_str(), StakeholderRole::Stakeholder),
            (priya.as_str(), StakeholderRole::Attendee),
            (lena.as_str(), StakeholderRole::Stakeholder),
            (manager, StakeholderRole::Stakeholder),
        ]
        .into_iter()
        .map(|(id, role)| StakeholderInput {
            contact_id: id.into(),
            role,
        })
        .collect(),
    )
    .await?;
    series::set_distribution(
        pool,
        &rollout.id,
        vec![dana.clone(), marcus.clone(), lena.clone()],
    )
    .await?;

    // Five past meetings two weeks apart, then the next one.
    let days: Vec<NaiveDate> = (1..=5)
        .rev()
        .map(|k| today - Duration::days(14 * k - 3))
        .collect();
    let mut ids = vec![];
    for d in &days {
        ids.push(
            meeting::create(
                pool,
                &rollout.id,
                MeetingInput {
                    owner_contact_id: None,
                    title: "SD-WAN rollout sync".into(),
                    scheduled_at: at(*d, 15),
                },
            )
            .await?
            .id,
        );
    }
    meeting::create(
        pool,
        &rollout.id,
        MeetingInput {
            owner_contact_id: None,
            title: "SD-WAN rollout sync".into(),
            scheduled_at: at(today + Duration::days(11), 15),
        },
    )
    .await?;

    let mut tasks = 0;
    // Meeting 1: kickoff.
    let lab = task::create(
        pool,
        &ids[0],
        new_task(
            "Stand up the firewall lab with the target firmware",
            Level::High,
            Some(days[1]),
            &marcus,
            &[&lena],
        ),
    )
    .await?;
    let ipam = task::create(
        pool,
        &ids[0],
        new_task(
            "Export site IP plan from IPAM",
            Level::Medium,
            Some(days[1]),
            &marcus,
            &[],
        ),
    )
    .await?;
    let window = task::create(
        pool,
        &ids[0],
        new_task(
            "Book change windows for the first five sites",
            Level::High,
            Some(days[2]),
            &dana,
            &[],
        ),
    )
    .await?;
    tasks += 3;
    note::create(
        pool,
        &ids[0],
        "Northwind wants the pilot sites to be the two Atlanta DCs; they have on-site staff."
            .into(),
    )
    .await?;
    decision::create(
        pool,
        &ids[0],
        DecisionInput {
            title: "Pilot at the two Atlanta distribution centers".into(),
            body: "Both have on-site IT and redundant circuits.".into(),
            decided_by: vec![dana.clone()],
            task_ids: vec![window.task.id.clone()],
        },
    )
    .await?;
    hold(
        pool,
        &ids[0],
        days[0],
        15,
        &[&dana, &marcus, &lena, manager],
    )
    .await?;

    // Meeting 2: lab progress.
    task::add_update(
        pool,
        &lab.task.id,
        &ids[1],
        "Lab racked; two firewalls online.".into(),
        Some(40),
    )
    .await?;
    task::add_update(
        pool,
        &ipam.task.id,
        &ids[1],
        "Export done and shared with Bluepeak.".into(),
        Some(100),
    )
    .await?;
    set_status(pool, &ipam, TaskStatus::Closed).await?;
    let sla = task::create(
        pool,
        &ids[1],
        new_task(
            "Define SD-WAN SLA targets for voice",
            Level::Medium,
            Some(days[3]),
            &priya,
            &[&lena],
        ),
    )
    .await?;
    tasks += 1;
    note::create(
        pool,
        &ids[1],
        "Carrier confirmed the second circuit at ATL-2 is live.".into(),
    )
    .await?;
    hold(
        pool,
        &ids[1],
        days[1],
        15,
        &[&dana, &marcus, &priya, &lena, manager],
    )
    .await?;

    // Meeting 3: blocker.
    task::add_update(
        pool,
        &lab.task.id,
        &ids[2],
        "Failover test passed; waiting on the voice VLAN config.".into(),
        Some(75),
    )
    .await?;
    task::add_update(
        pool,
        &window.task.id,
        &ids[2],
        "Change board pushed back; needs a rollback plan first.".into(),
        Some(30),
    )
    .await?;
    set_status(pool, &window, TaskStatus::Pending).await?;
    let rollback = task::create(
        pool,
        &ids[2],
        new_task(
            "Write the rollback plan for the change board",
            Level::Critical,
            Some(days[3]),
            &lena,
            &[&marcus],
        ),
    )
    .await?;
    tasks += 1;
    decision::create(
        pool,
        &ids[2],
        DecisionInput {
            title: "Rollback is a full cutback to MPLS within 30 minutes".into(),
            body: String::new(),
            decided_by: vec![dana.clone(), marcus.clone()],
            task_ids: vec![rollback.task.id.clone(), window.task.id.clone()],
        },
    )
    .await?;
    hold(pool, &ids[2], days[2], 15, &[&dana, &marcus, &lena]).await?;

    // Meeting 4: pilot approved.
    task::add_update(
        pool,
        &rollback.task.id,
        &ids[3],
        "Approved by the change board.".into(),
        Some(100),
    )
    .await?;
    set_status(pool, &rollback, TaskStatus::Closed).await?;
    task::add_update(
        pool,
        &window.task.id,
        &ids[3],
        "ATL-1 and ATL-2 booked for the next two Saturdays.".into(),
        Some(70),
    )
    .await?;
    set_status(pool, &window, TaskStatus::InProgress).await?;
    task::add_update(
        pool,
        &lab.task.id,
        &ids[3],
        "Voice VLAN done; lab signed off.".into(),
        Some(100),
    )
    .await?;
    set_status(pool, &lab, TaskStatus::Closed).await?;
    task::add_update(
        pool,
        &sla.task.id,
        &ids[3],
        "Draft targets: 150 ms latency, 1% loss, 30 ms jitter.".into(),
        Some(50),
    )
    .await?;
    // Overdue on purpose, so the dashboard shows a Delayed task.
    let training = task::create(
        pool,
        &ids[3],
        new_task(
            "Train the help desk on the new central management views",
            Level::Low,
            Some(today - Duration::days(2)),
            &priya,
            &[],
        ),
    )
    .await?;
    tasks += 1;
    let _ = training;
    hold(
        pool,
        &ids[3],
        days[3],
        15,
        &[&dana, &marcus, &priya, &lena, manager],
    )
    .await?;

    // Meeting 5: first cutovers.
    task::add_update(
        pool,
        &window.task.id,
        &ids[4],
        "ATL-1 cut over cleanly; ATL-2 this Saturday.".into(),
        Some(85),
    )
    .await?;
    let wave2 = task::create(
        pool,
        &ids[4],
        new_task(
            "Plan wave 2 (eight Midwest sites)",
            Level::High,
            Some(today + Duration::days(25)),
            &dana,
            &[&lena, manager],
        ),
    )
    .await?;
    tasks += 1;
    let _ = wave2;
    note::create(
        pool,
        &ids[4],
        "Users at ATL-1 reported faster access to the WMS after cutover.".into(),
    )
    .await?;
    hold(
        pool,
        &ids[4],
        days[4],
        15,
        &[&dana, &marcus, &lena, manager],
    )
    .await?;

    // Quarterly business review: one held, one coming.
    let qbr = series::create(
        pool,
        &c.id,
        SeriesInput {
            default_join_mode: None,
            owner_contact_id: None,
            name: "Quarterly Business Review".into(),
            cadence: Cadence::Quarterly,
            goals: "- Review security posture and renewals".into(),
            intent: String::new(),
            color: Some("blue".into()),
        },
    )
    .await?;
    series::set_stakeholders(
        pool,
        &qbr.id,
        vec![
            StakeholderInput {
                contact_id: dana.clone(),
                role: StakeholderRole::PointOfContact,
            },
            StakeholderInput {
                contact_id: manager.into(),
                role: StakeholderRole::Stakeholder,
            },
        ],
    )
    .await?;
    let q_day = today - Duration::days(60);
    let q1 = meeting::create(
        pool,
        &qbr.id,
        MeetingInput {
            owner_contact_id: None,
            title: "Q3 business review".into(),
            scheduled_at: at(q_day, 17),
        },
    )
    .await?
    .id;
    meeting::create(
        pool,
        &qbr.id,
        MeetingInput {
            owner_contact_id: None,
            title: "Q4 business review".into(),
            scheduled_at: at(today + Duration::days(30), 17),
        },
    )
    .await?;
    task::create(
        pool,
        &q1,
        new_task(
            "Send security subscription renewal quote",
            Level::Medium,
            Some(q_day + Duration::days(14)),
            manager,
            &[],
        ),
    )
    .await?;
    tasks += 1;
    decision::create(
        pool,
        &q1,
        DecisionInput {
            title: "Consolidate the three security subscriptions to one co-termed renewal".into(),
            body: String::new(),
            decided_by: vec![dana.clone()],
            task_ids: vec![],
        },
    )
    .await?;
    hold(pool, &q1, q_day, 17, &[&dana, manager]).await?;

    Ok(Built {
        meetings: ids.len() + 1 + 2,
        tasks,
    })
}

async fn contoso(pool: &SqlitePool, today: NaiveDate) -> AppResult<Built> {
    let c = customer::create(
        pool,
        CustomerInput {
            name: "Contoso Health".into(),
            short_code: "CTSO".into(),
            notes: NOTE.into(),
        },
    )
    .await?;
    let manager_id = account_manager(pool, &c.id).await?;
    let manager = manager_id.as_str();
    let sam = contact::create(
        pool,
        &c.id,
        person(
            Team::Customer,
            "Sam Okafor",
            "CISO",
            "sam.okafor@contoso.example",
            "Contoso Health",
        ),
    )
    .await?
    .id;
    let jo = contact::create(
        pool,
        &c.id,
        person(
            Team::Customer,
            "Jo Lindqvist",
            "Infrastructure Manager",
            "jo.lindqvist@contoso.example",
            "Contoso Health",
        ),
    )
    .await?
    .id;
    let s = series::create(
        pool,
        &c.id,
        SeriesInput {
            default_join_mode: None,
            owner_contact_id: None,
            name: "Monthly Security Review".into(),
            cadence: Cadence::Monthly,
            goals: "- Close audit findings before the spring assessment".into(),
            intent: String::new(),
            color: Some("green".into()),
        },
    )
    .await?;
    series::set_stakeholders(
        pool,
        &s.id,
        vec![
            StakeholderInput {
                contact_id: sam.clone(),
                role: StakeholderRole::PointOfContact,
            },
            StakeholderInput {
                contact_id: jo.clone(),
                role: StakeholderRole::Stakeholder,
            },
            StakeholderInput {
                contact_id: manager.into(),
                role: StakeholderRole::Stakeholder,
            },
        ],
    )
    .await?;
    let days = [today - Duration::days(58), today - Duration::days(28)];
    let m1 = meeting::create(
        pool,
        &s.id,
        MeetingInput {
            owner_contact_id: None,
            title: "Security review".into(),
            scheduled_at: at(days[0], 16),
        },
    )
    .await?
    .id;
    let m2 = meeting::create(
        pool,
        &s.id,
        MeetingInput {
            owner_contact_id: None,
            title: "Security review".into(),
            scheduled_at: at(days[1], 16),
        },
    )
    .await?
    .id;
    meeting::create(
        pool,
        &s.id,
        MeetingInput {
            owner_contact_id: None,
            title: "Security review".into(),
            scheduled_at: at(today + Duration::days(3), 16),
        },
    )
    .await?;
    let mfa = task::create(
        pool,
        &m1,
        new_task(
            "Enforce MFA tokens for remote admins",
            Level::Critical,
            Some(days[1]),
            &jo,
            &[],
        ),
    )
    .await?;
    let logs = task::create(
        pool,
        &m1,
        new_task(
            "Forward firewall logs to the SIEM",
            Level::Medium,
            Some(today + Duration::days(10)),
            &jo,
            &[manager],
        ),
    )
    .await?;
    note::create(
        pool,
        &m1,
        "Auditor flagged shared admin accounts on two firewalls.".into(),
    )
    .await?;
    hold(pool, &m1, days[0], 16, &[&sam, &jo, manager]).await?;
    task::add_update(
        pool,
        &mfa.task.id,
        &m2,
        "Rolled out to 18 of 20 admins.".into(),
        Some(90),
    )
    .await?;
    task::add_update(
        pool,
        &logs.task.id,
        &m2,
        "Analyzer VM deployed; forwarding next week.".into(),
        Some(40),
    )
    .await?;
    set_status(pool, &logs, TaskStatus::InProgress).await?;
    hold(pool, &m2, days[1], 16, &[&sam, &jo]).await?;
    Ok(Built {
        meetings: 3,
        tasks: 2,
    })
}

/// Adds the sample customers. Refuses if they're already there.
pub async fn generate(pool: &SqlitePool) -> AppResult<SampleSummary> {
    let existing: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM customer WHERE short_code IN ('NWND', 'CTSO') AND deleted_at IS NULL",
    )
    .fetch_one(pool)
    .await?;
    if existing > 0 {
        return Err(AppError::Conflict(
            "The sample customers are already here".into(),
        ));
    }
    let running: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM meeting WHERE status = 'InProgress' AND deleted_at IS NULL",
    )
    .fetch_one(pool)
    .await?;
    if running > 0 {
        return Err(AppError::Conflict(
            "Stop the running meeting before adding sample data".into(),
        ));
    }
    let today = task::local_now().date();
    let a = northwind(pool, today).await?;
    let b = contoso(pool, today).await?;
    Ok(SampleSummary {
        customers: 2,
        meetings: a.meetings + b.meetings,
        tasks: a.tasks + b.tasks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn generates_a_believable_workspace_once() {
        let pool = crate::db::test_pool().await;
        let summary = generate(&pool).await.unwrap();
        assert_eq!(summary.customers, 2);
        let tree = crate::domain::nav::tree(&pool).await.unwrap();
        let names: Vec<&str> = tree.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Contoso Health", "Northwind Logistics"]);
        let nw = &tree[1];
        assert_eq!(nw.series.len(), 2);
        let rollout = nw
            .series
            .iter()
            .find(|s| s.name.starts_with("Bi-Weekly"))
            .unwrap();
        assert_eq!(rollout.meetings.len(), 6);
        // Past meetings are completed and backdated; the next one is planned.
        let held = meeting::get(&pool, &rollout.meetings[1].id).await.unwrap();
        assert_eq!(
            held.status,
            crate::domain::meeting::MeetingStatus::Completed
        );
        assert!(held.started_at.as_deref().unwrap() < held.ended_at.as_deref().unwrap());
        assert_eq!(
            held.started_at.as_deref().unwrap()[..10],
            held.scheduled_at[..10]
        );
        // The dashboard has something in every interesting state.
        let dash = crate::domain::dashboard::load(&pool, &rollout.id)
            .await
            .unwrap();
        let json = serde_json::to_value(&dash).unwrap().to_string();
        assert!(
            json.contains("Delayed") || json.contains("delayed"),
            "{json}"
        );
        // Task keys use the customer short code.
        let total: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM task WHERE task_key LIKE 'NWND-%'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(total, 8); // 7 in the rollout + 1 from the business review
        // Nothing runs afterwards, and a second run is refused.
        let running: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM meeting WHERE status = 'InProgress'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(running, 0);
        assert!(generate(&pool).await.is_err());
        // Delete the sample customers and they can be added again.
        for c in &tree {
            customer::delete(&pool, &c.id).await.unwrap();
        }
        generate(&pool).await.unwrap();
        // Nothing shared: sample contacts never show under your own customers.
        let shared: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM contact WHERE customer_id IS NULL")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(shared, 0);
    }
}
