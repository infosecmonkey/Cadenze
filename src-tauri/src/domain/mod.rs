mod cascade;
pub mod contact;
pub mod customer;
pub mod dashboard;
pub mod decision;
mod links;
pub mod meeting;
pub mod merge;
pub mod nav;
pub mod note;
pub mod report;
pub mod roll_call;
pub mod series;
pub mod step;
pub mod task;
pub mod team;
pub mod workspace;

/// Fake sample data for tests. Never use real customer names here.
#[cfg(test)]
pub(crate) mod fixtures {
    use sqlx::SqlitePool;

    use super::contact::{self, Contact, ContactInput, Team};
    use super::customer::{self, Customer, CustomerInput};
    use super::meeting::{self, Meeting, MeetingInput};
    use super::series::{self, Cadence, MeetingSeries, SeriesInput};
    use super::task::{self, NewTask, TaskInput, TaskView};

    pub async fn customer(pool: &SqlitePool, name: &str, code: &str) -> Customer {
        customer::create(
            pool,
            CustomerInput {
                name: name.into(),
                short_code: code.into(),
                notes: String::new(),
            },
        )
        .await
        .unwrap()
    }

    pub async fn contact(pool: &SqlitePool, customer_id: &str, name: &str) -> Contact {
        contact::create(
            pool,
            customer_id,
            ContactInput {
                team: Team::Customer,
                full_name: name.into(),
                organization: String::new(),
                title: String::new(),
                email: String::new(),
                phone: String::new(),
                notes: String::new(),
            },
        )
        .await
        .unwrap()
    }

    pub async fn series(pool: &SqlitePool, customer_id: &str, name: &str) -> MeetingSeries {
        series::create(
            pool,
            customer_id,
            SeriesInput {
                default_join_mode: None,
                owner_contact_id: None,
                name: name.into(),
                cadence: Cadence::Weekly,
                goals: String::new(),
                intent: String::new(),
                color: None,
            },
        )
        .await
        .unwrap()
    }

    pub async fn meeting(pool: &SqlitePool, series_id: &str, at: &str) -> Meeting {
        meeting::create(
            pool,
            series_id,
            MeetingInput {
                owner_contact_id: None,
                title: String::new(),
                scheduled_at: at.into(),
            },
        )
        .await
        .unwrap()
    }

    pub async fn task(pool: &SqlitePool, meeting_id: &str, title: &str) -> TaskView {
        task::create(
            pool,
            meeting_id,
            NewTask {
                task: TaskInput {
                    title: title.into(),
                    ..Default::default()
                },
                assignees: Default::default(),
            },
        )
        .await
        .unwrap()
    }
}
