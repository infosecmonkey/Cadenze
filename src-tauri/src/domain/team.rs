//! Teams: working groups inside one meeting series (Server Team, Security
//! Team). Members can be anyone the series could have, from any side; a
//! person can be in several teams. Teams own tasks of their series, and their
//! members get those tasks in their action items.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqliteConnection, SqlitePool};

use crate::domain::{links, series};
use crate::error::{AppError, AppResult};
use crate::util::{new_id, now, required};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct Team {
    pub id: String,
    pub customer_id: Option<String>,
    /// The series it works in (None only for an old team never placed).
    pub series_id: Option<String>,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TeamView {
    #[serde(flatten)]
    pub team: Team,
    /// Contact ids, live members only.
    pub members: Vec<String>,
}

pub async fn get(pool: &SqlitePool, id: &str) -> AppResult<Team> {
    sqlx::query_as("SELECT * FROM team WHERE id = ? AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(AppError::NotFound("Team"))
}

/// A series' teams, by name, with members.
pub async fn list_for_series(pool: &SqlitePool, series_id: &str) -> AppResult<Vec<TeamView>> {
    let teams: Vec<Team> = sqlx::query_as(
        "SELECT * FROM team WHERE series_id = ? AND deleted_at IS NULL ORDER BY name COLLATE NOCASE",
    )
    .bind(series_id)
    .fetch_all(pool)
    .await?;
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT m.team_id, m.contact_id FROM team_member m
         JOIN team t ON t.id = m.team_id JOIN contact c ON c.id = m.contact_id
         WHERE t.series_id = ? AND m.deleted_at IS NULL AND c.deleted_at IS NULL
         ORDER BY c.full_name COLLATE NOCASE",
    )
    .bind(series_id)
    .fetch_all(pool)
    .await?;
    let mut members: HashMap<String, Vec<String>> = HashMap::new();
    for (team, contact) in rows {
        members.entry(team).or_default().push(contact);
    }
    Ok(teams
        .into_iter()
        .map(|t| TeamView {
            members: members.remove(&t.id).unwrap_or_default(),
            team: t,
        })
        .collect())
}

async fn view(pool: &SqlitePool, id: &str) -> AppResult<TeamView> {
    let team = get(pool, id).await?;
    let members = sqlx::query_scalar(
        "SELECT m.contact_id FROM team_member m JOIN contact c ON c.id = m.contact_id
         WHERE m.team_id = ? AND m.deleted_at IS NULL AND c.deleted_at IS NULL
         ORDER BY c.full_name COLLATE NOCASE",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    Ok(TeamView { team, members })
}

pub async fn create(pool: &SqlitePool, series_id: &str, name: &str) -> AppResult<TeamView> {
    let name = required("Team name", name)?;
    let series = series::get(pool, series_id).await?;
    let id = new_id();
    let now = now();
    sqlx::query(
        "INSERT INTO team (id, customer_id, series_id, name, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
    )
    .bind(&id)
    .bind(&series.customer_id)
    .bind(series_id)
    .bind(&name)
    .bind(&now)
    .execute(pool)
    .await?;
    view(pool, &id).await
}

pub async fn rename(pool: &SqlitePool, id: &str, name: &str) -> AppResult<TeamView> {
    let name = required("Team name", name)?;
    get(pool, id).await?;
    sqlx::query("UPDATE team SET name = ?1, updated_at = ?2 WHERE id = ?3")
        .bind(&name)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    view(pool, id).await
}

/// Who is in the team: anyone the series' customer has, plus shared
/// contacts, from any side.
pub async fn set_members(
    pool: &SqlitePool,
    id: &str,
    contact_ids: Vec<String>,
) -> AppResult<TeamView> {
    let team = get(pool, id).await?;
    let ids: Vec<&str> = contact_ids.iter().map(String::as_str).collect();
    links::ensure_unique(&ids, "Member")?;
    let customer = team.customer_id.as_deref().ok_or(AppError::Validation(
        "This team isn't part of a series".into(),
    ))?;
    series::ensure_contacts_belong(pool, customer, &ids).await?;
    let now = now();
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE team_member SET deleted_at = ?1, updated_at = ?1 WHERE team_id = ?2 AND deleted_at IS NULL")
        .bind(&now)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for cid in &ids {
        sqlx::query(
            "INSERT INTO team_member (id, team_id, contact_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
        )
        .bind(new_id())
        .bind(id)
        .bind(cid)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE team SET updated_at = ?1 WHERE id = ?2")
        .bind(&now)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    view(pool, id).await
}

/// Deletes a team; tasks it owned keep their other owners.
pub async fn delete(pool: &SqlitePool, id: &str) -> AppResult<()> {
    get(pool, id).await?;
    let now = now();
    let mut tx = pool.begin().await?;
    for sql in [
        "UPDATE team SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
        "UPDATE team_member SET deleted_at = ?1, updated_at = ?1 WHERE team_id = ?2 AND deleted_at IS NULL",
        "UPDATE task_team SET deleted_at = ?1, updated_at = ?1 WHERE team_id = ?2 AND deleted_at IS NULL",
    ] {
        sqlx::query(sql)
            .bind(&now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Only the series' own teams can own its tasks.
pub(crate) async fn ensure_teams_belong(
    pool: &SqlitePool,
    series_id: &str,
    ids: &[&str],
) -> AppResult<()> {
    links::ensure_unique(ids, "Team")?;
    for id in ids {
        if get(pool, id).await?.series_id.as_deref() != Some(series_id) {
            return Err(AppError::Validation(
                "Only this series' teams can own its tasks".into(),
            ));
        }
    }
    Ok(())
}

/// Replaces a task's owning teams.
pub(crate) async fn sync_task_teams(
    conn: &mut SqliteConnection,
    task_id: &str,
    team_ids: &[&str],
    now: &str,
) -> AppResult<()> {
    sqlx::query("UPDATE task_team SET deleted_at = ?1, updated_at = ?1 WHERE task_id = ?2 AND deleted_at IS NULL")
        .bind(now)
        .bind(task_id)
        .execute(&mut *conn)
        .await?;
    for team in team_ids {
        sqlx::query(
            "INSERT INTO task_team (id, task_id, team_id, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
        )
        .bind(new_id())
        .bind(task_id)
        .bind(team)
        .bind(now)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Each task in the series and the teams that own it.
pub(crate) async fn teams_by_task(
    pool: &SqlitePool,
    series_id: &str,
) -> AppResult<HashMap<String, Vec<String>>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT tt.task_id, tt.team_id FROM task_team tt
         JOIN task t ON t.id = tt.task_id JOIN team m ON m.id = tt.team_id
         WHERE t.series_id = ? AND tt.deleted_at IS NULL AND m.deleted_at IS NULL
         ORDER BY m.name COLLATE NOCASE",
    )
    .bind(series_id)
    .fetch_all(pool)
    .await?;
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for (task, team) in rows {
        out.entry(task).or_default().push(team);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::contact::{self, ContactInput, Team as Side};
    use crate::domain::fixtures;

    #[tokio::test]
    async fn teams_are_working_groups_of_one_series() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let eng = fixtures::series(&pool, &acme.id, "Bi-Weekly Engineering").await;
        let qbr = fixtures::series(&pool, &acme.id, "Quarterly Business Review").await;
        let dana = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let marcus = fixtures::contact(&pool, &acme.id, "Marcus Chen").await;
        // Anyone, from any side, including shared contacts.
        let me = contact::create_shared(
            &pool,
            ContactInput {
                team: Side::Internal,
                full_name: "Sam Rivera".into(),
                organization: String::new(),
                title: String::new(),
                email: String::new(),
                phone: String::new(),
                notes: String::new(),
            },
        )
        .await
        .unwrap();
        let servers = create(&pool, &eng.id, "Server Team").await.unwrap();
        let security = create(&pool, &eng.id, "Security Team").await.unwrap();
        set_members(
            &pool,
            &servers.team.id,
            vec![dana.id.clone(), me.id.clone()],
        )
        .await
        .unwrap();
        let security = set_members(&pool, &security.team.id, vec![dana.id.clone()])
            .await
            .unwrap();
        assert_eq!(security.members, std::slice::from_ref(&dana.id));
        let names: Vec<String> = list_for_series(&pool, &eng.id)
            .await
            .unwrap()
            .into_iter()
            .map(|t| t.team.name)
            .collect();
        assert_eq!(names, ["Security Team", "Server Team"]);
        // Another series has its own (none here).
        assert!(list_for_series(&pool, &qbr.id).await.unwrap().is_empty());
        // Renaming; an empty name is refused.
        assert_eq!(
            rename(&pool, &security.team.id, "SecOps")
                .await
                .unwrap()
                .team
                .name,
            "SecOps"
        );
        assert!(rename(&pool, &security.team.id, " ").await.is_err());
        // Another customer's people can't join.
        let glx = fixtures::customer(&pool, "Globex Health", "GLX").await;
        let pat = fixtures::contact(&pool, &glx.id, "Pat Doe").await;
        assert!(
            set_members(&pool, &servers.team.id, vec![pat.id])
                .await
                .is_err()
        );
        // A deleted contact drops out of its teams.
        set_members(
            &pool,
            &servers.team.id,
            vec![dana.id.clone(), marcus.id.clone()],
        )
        .await
        .unwrap();
        contact::delete(&pool, &marcus.id).await.unwrap();
        assert_eq!(
            view(&pool, &servers.team.id).await.unwrap().members,
            std::slice::from_ref(&dana.id)
        );
        // Deleting a team, then the series takes the rest with it.
        delete(&pool, &security.team.id).await.unwrap();
        assert_eq!(list_for_series(&pool, &eng.id).await.unwrap().len(), 1);
        series::delete(&pool, &eng.id).await.unwrap();
        assert!(get(&pool, &servers.team.id).await.is_err());
    }
}
