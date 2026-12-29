//! Everything the meeting workspace screen shows, in one round trip.

use serde::Serialize;
use sqlx::{AssertSqlSafe, SqlitePool};

use crate::domain::contact::{self, Contact};
use crate::domain::customer::{self, Customer};
use crate::domain::decision::{self, DecisionView};
use crate::domain::meeting::{self, Meeting};
use crate::domain::note::{self, Note};
use crate::domain::roll_call::{self, RollCallEntry};
use crate::domain::series::{self, MeetingSeries};
use crate::domain::task::{self, TaskView};
use crate::domain::team;
use crate::error::AppResult;

#[derive(Debug, Clone, Serialize)]
pub struct Workspace {
    pub meeting: Meeting,
    /// The meeting is running on another device (seen through sync).
    pub running_elsewhere: bool,
    pub series: MeetingSeries,
    pub customer: Customer,
    /// All of the customer's contacts, deleted ones included so historic
    /// assignees and attendees still show a name. Pickers use live ones only.
    pub contacts: Vec<Contact>,
    pub roll_call: Vec<RollCallEntry>,
    pub tasks: Vec<TaskView>,
    pub notes: Vec<Note>,
    pub decisions: Vec<DecisionView>,
    /// The customer's teams and shared ones, with members.
    pub teams: Vec<team::TeamView>,
}

pub async fn load(pool: &SqlitePool, meeting_id: &str) -> AppResult<Workspace> {
    let meeting = meeting::get(pool, meeting_id).await?;
    let series = series::get(pool, &meeting.series_id).await?;
    let customer = customer::get(pool, &series.customer_id).await?;
    let running_elsewhere: bool = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT ({}) FROM meeting WHERE id = ?",
        meeting::ELSEWHERE
    )))
    .bind(meeting_id)
    .fetch_one(pool)
    .await?;
    Ok(Workspace {
        running_elsewhere,
        contacts: contact::list_all_for_customer(pool, &customer.id).await?,
        roll_call: roll_call::entries(pool, meeting_id).await?,
        tasks: task::for_meeting(pool, &meeting, task::local_now()).await?,
        notes: note::list_for_meeting(pool, meeting_id).await?,
        decisions: decision::list_for_meeting(pool, meeting_id).await?,
        teams: team::list_for_series(pool, &series.id).await?,
        meeting,
        series,
        customer,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::fixtures;

    #[tokio::test]
    async fn loads_all_parts() {
        let pool = crate::db::test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let dana = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        fixtures::task(&pool, &m.id, "Upgrade firewall firmware").await;
        note::create(&pool, &m.id, "Kickoff".into()).await.unwrap();
        roll_call::add_attendee(&pool, &m.id, &dana.id)
            .await
            .unwrap();
        contact::delete(&pool, &dana.id).await.unwrap();

        let w = load(&pool, &m.id).await.unwrap();
        assert_eq!(w.customer.id, acme.id);
        assert_eq!(w.tasks.len(), 1);
        assert_eq!(w.notes.len(), 1);
        // Dana was removed from the series, but her check-in remains and her
        // name can still be resolved.
        assert_eq!(w.roll_call.len(), 1);
        assert!(
            w.contacts
                .iter()
                .any(|c| c.id == dana.id && c.deleted_at.is_some())
        );
    }
}
