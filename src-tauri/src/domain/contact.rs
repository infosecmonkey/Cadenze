use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqliteConnection, SqlitePool};

use crate::domain::customer;
use crate::error::{AppError, AppResult};
use crate::util::{self, new_id, now};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[sqlx(rename_all = "PascalCase")]
pub enum Team {
    Customer,
    /// Your own side of the meeting. Called "Fortinet" before the app became
    /// Cadenze; the alias reads older bundles and settings.
    #[serde(alias = "Fortinet")]
    Internal,
    Partner,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct Contact {
    pub id: String,
    /// None = shared with every customer (Internal and Partner only).
    pub customer_id: Option<String>,
    pub team: Team,
    pub organization: String,
    pub full_name: String,
    pub title: String,
    pub email: String,
    pub phone: String,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ContactInput {
    pub team: Team,
    pub full_name: String,
    #[serde(default)]
    pub organization: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub notes: String,
}

impl ContactInput {
    /// Validates fields. A blank organization defaults to the customer's name
    /// for customer contacts.
    /// `customer_name` is None for a shared contact, which can't be on the
    /// Customer team.
    fn validated(self, customer_name: Option<&str>) -> AppResult<Self> {
        if customer_name.is_none() && self.team == Team::Customer {
            return Err(AppError::Validation(
                "Only Internal and Partner contacts can be shared with all customers".into(),
            ));
        }
        let organization = match (self.organization.trim(), self.team) {
            ("", Team::Customer) => customer_name.unwrap_or_default().to_string(),
            (org, _) => org.to_string(),
        };
        Ok(Self {
            team: self.team,
            full_name: util::required("Full name", &self.full_name)?,
            organization,
            title: self.title.trim().to_string(),
            email: util::email(&self.email)?,
            phone: self.phone.trim().to_string(),
            notes: self.notes.trim().to_string(),
        })
    }
}

/// The customer's own contacts plus the shared ones.
pub async fn list_for_customer(pool: &SqlitePool, customer_id: &str) -> AppResult<Vec<Contact>> {
    Ok(sqlx::query_as(
        "SELECT * FROM contact
         WHERE (customer_id = ? OR customer_id IS NULL) AND deleted_at IS NULL
         ORDER BY full_name COLLATE NOCASE",
    )
    .bind(customer_id)
    .fetch_all(pool)
    .await?)
}

/// Like `list_for_customer` but including soft-deleted contacts, for
/// resolving names in history.
pub async fn list_all_for_customer(
    pool: &SqlitePool,
    customer_id: &str,
) -> AppResult<Vec<Contact>> {
    Ok(sqlx::query_as(
        "SELECT * FROM contact WHERE customer_id = ? OR customer_id IS NULL
         ORDER BY full_name COLLATE NOCASE",
    )
    .bind(customer_id)
    .fetch_all(pool)
    .await?)
}

pub async fn get(pool: &SqlitePool, id: &str) -> AppResult<Contact> {
    sqlx::query_as("SELECT * FROM contact WHERE id = ? AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(AppError::NotFound("Contact"))
}

pub async fn create(
    pool: &SqlitePool,
    customer_id: &str,
    input: ContactInput,
) -> AppResult<Contact> {
    insert(pool, Some(customer_id), input).await
}

/// A contact available to every customer (e.g. you and your account manager).
pub async fn create_shared(pool: &SqlitePool, input: ContactInput) -> AppResult<Contact> {
    insert(pool, None, input).await
}

async fn insert(
    pool: &SqlitePool,
    customer_id: Option<&str>,
    input: ContactInput,
) -> AppResult<Contact> {
    let customer_name = match customer_id {
        Some(id) => Some(customer::get(pool, id).await?.name),
        None => None,
    };
    let input = input.validated(customer_name.as_deref())?;
    ensure_email_free(pool, customer_id, &input.email, None).await?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO contact (id, customer_id, team, organization, full_name, title, email,
                              phone, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
    )
    .bind(&id)
    .bind(customer_id)
    .bind(input.team)
    .bind(&input.organization)
    .bind(&input.full_name)
    .bind(&input.title)
    .bind(&input.email)
    .bind(&input.phone)
    .bind(&input.notes)
    .bind(now())
    .execute(pool)
    .await?;
    get(pool, &id).await
}

pub async fn update(pool: &SqlitePool, id: &str, input: ContactInput) -> AppResult<Contact> {
    let existing = get(pool, id).await?;
    let customer_name = match &existing.customer_id {
        Some(cid) => Some(customer::get(pool, cid).await?.name),
        None => None,
    };
    let input = input.validated(customer_name.as_deref())?;
    ensure_email_free(
        pool,
        existing.customer_id.as_deref(),
        &input.email,
        Some(id),
    )
    .await?;
    sqlx::query(
        "UPDATE contact SET team = ?1, organization = ?2, full_name = ?3, title = ?4,
                            email = ?5, phone = ?6, notes = ?7, updated_at = ?8
         WHERE id = ?9 AND deleted_at IS NULL",
    )
    .bind(input.team)
    .bind(&input.organization)
    .bind(&input.full_name)
    .bind(&input.title)
    .bind(&input.email)
    .bind(&input.phone)
    .bind(&input.notes)
    .bind(now())
    .bind(id)
    .execute(pool)
    .await?;
    get(pool, id).await
}

/// Makes an Internal or Partner contact shared with every customer. Copies of
/// the same person (same email) under other customers are merged into it:
/// their series, roll call, assignments, decisions and send history are
/// re-pointed, then the copies are removed. If a shared contact with that
/// email already exists, this contact is merged into that one instead.
pub async fn share(pool: &SqlitePool, id: &str) -> AppResult<Contact> {
    let contact = get(pool, id).await?;
    if contact.customer_id.is_none() {
        return Ok(contact);
    }
    if contact.team == Team::Customer {
        return Err(AppError::Validation(
            "Only Internal and Partner contacts can be shared with all customers".into(),
        ));
    }
    let now = now();
    let mut tx = pool.begin().await?;
    let existing_shared: Option<String> = if contact.email.is_empty() {
        None
    } else {
        sqlx::query_scalar(
            "SELECT id FROM contact WHERE customer_id IS NULL AND deleted_at IS NULL
             AND lower(email) = lower(?)",
        )
        .bind(&contact.email)
        .fetch_optional(&mut *tx)
        .await?
    };
    let target = match existing_shared {
        Some(shared_id) => shared_id,
        None => {
            sqlx::query("UPDATE contact SET customer_id = NULL, updated_at = ?1 WHERE id = ?2")
                .bind(&now)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            id.to_string()
        }
    };
    let duplicates: Vec<String> = if contact.email.is_empty() {
        if target == id {
            vec![]
        } else {
            vec![id.to_string()]
        }
    } else {
        sqlx::query_scalar(
            "SELECT id FROM contact WHERE id <> ?1 AND deleted_at IS NULL
             AND lower(email) = lower(?2) AND customer_id IS NOT NULL",
        )
        .bind(&target)
        .bind(&contact.email)
        .fetch_all(&mut *tx)
        .await?
    };
    for dup in &duplicates {
        merge_into(&mut tx, dup, &target, &now).await?;
    }
    tx.commit().await?;
    get(pool, &target).await
}

/// Re-points every reference from `from` to `to`, then soft deletes `from`.
/// Where `to` is already linked to the same parent, `from`'s link is dropped.
async fn merge_into(conn: &mut SqliteConnection, from: &str, to: &str, now: &str) -> AppResult<()> {
    for (table, parent) in [
        ("series_contact", "series_id"),
        ("series_distribution", "series_id"),
        ("roll_call", "meeting_id"),
        ("task_assignee", "task_id"),
        ("decision_contact", "decision_id"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET deleted_at = ?1, updated_at = ?1
             WHERE contact_id = ?2 AND deleted_at IS NULL AND EXISTS (
               SELECT 1 FROM {table} x WHERE x.{parent} = {table}.{parent}
               AND x.contact_id = ?3 AND x.deleted_at IS NULL)"
        )))
        .bind(now)
        .bind(from)
        .bind(to)
        .execute(&mut *conn)
        .await?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET contact_id = ?3, updated_at = ?1
             WHERE contact_id = ?2 AND deleted_at IS NULL"
        )))
        .bind(now)
        .bind(from)
        .bind(to)
        .execute(&mut *conn)
        .await?;
    }
    sqlx::query("UPDATE distribution SET contact_id = ?3, updated_at = ?1 WHERE contact_id = ?2")
        .bind(now)
        .bind(from)
        .bind(to)
        .execute(&mut *conn)
        .await?;
    sqlx::query("UPDATE contact SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2")
        .bind(now)
        .bind(from)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Soft deletes the contact and removes it from every series it was linked to.
pub async fn delete(pool: &SqlitePool, id: &str) -> AppResult<()> {
    let now = now();
    let mut tx = pool.begin().await?;
    let res = sqlx::query(
        "UPDATE contact SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
    )
    .bind(&now)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Contact"));
    }
    for sql in [
        "UPDATE series_contact SET deleted_at = ?1, updated_at = ?1
         WHERE contact_id = ?2 AND deleted_at IS NULL",
        "UPDATE series_distribution SET deleted_at = ?1, updated_at = ?1
         WHERE contact_id = ?2 AND deleted_at IS NULL",
        "UPDATE team_member SET deleted_at = ?1, updated_at = ?1
         WHERE contact_id = ?2 AND deleted_at IS NULL",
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

pub(crate) async fn cascade_delete_for_customer(
    conn: &mut SqliteConnection,
    customer_id: &str,
    now: &str,
) -> AppResult<()> {
    // The customer's teams go too, and its people leave shared teams.
    for sql in [
        "UPDATE team_member SET deleted_at = ?1, updated_at = ?1 WHERE deleted_at IS NULL
           AND (team_id IN (SELECT id FROM team WHERE customer_id = ?2)
                OR contact_id IN (SELECT id FROM contact WHERE customer_id = ?2))",
        "UPDATE team SET deleted_at = ?1, updated_at = ?1 WHERE customer_id = ?2 AND deleted_at IS NULL",
        "UPDATE contact SET deleted_at = ?1, updated_at = ?1
         WHERE customer_id = ?2 AND deleted_at IS NULL",
    ] {
        sqlx::query(sql)
            .bind(now)
            .bind(customer_id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// An email belongs to one person among a customer's contacts plus the
/// shared ones. A shared contact's email must not be used by any customer
/// contact either (share that contact instead).
async fn ensure_email_free(
    pool: &SqlitePool,
    customer_id: Option<&str>,
    email: &str,
    except_id: Option<&str>,
) -> AppResult<()> {
    if email.is_empty() {
        return Ok(());
    }
    let taken: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT full_name, customer_id FROM contact
         WHERE lower(email) = lower(?1) AND deleted_at IS NULL AND id IS NOT ?2
           AND (?3 IS NULL OR customer_id = ?3 OR customer_id IS NULL)
         LIMIT 1",
    )
    .bind(email)
    .bind(except_id)
    .bind(customer_id)
    .fetch_optional(pool)
    .await?;
    match taken {
        None => Ok(()),
        Some((name, None)) => Err(AppError::Conflict(format!(
            "{name} is a shared contact with the email {email}"
        ))),
        Some((name, Some(_))) if customer_id.is_none() => Err(AppError::Conflict(format!(
            "{name} already has the email {email} under a customer; use \"Share with all customers\" on that contact instead"
        ))),
        Some((name, Some(_))) => Err(AppError::Conflict(format!(
            "{name} already uses the email {email}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::fixtures;

    fn input(team: Team, name: &str, email: &str) -> ContactInput {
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

    #[tokio::test]
    async fn create_defaults_organization_by_team() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let c = create(&pool, &acme.id, input(Team::Customer, "Dana Whitfield", ""))
            .await
            .unwrap();
        let f = create(&pool, &acme.id, input(Team::Internal, "Ravi Menon", ""))
            .await
            .unwrap();
        let mut partner = input(Team::Partner, "Lena Ortiz", "");
        partner.organization = "Northwind Integrators".into();
        let p = create(&pool, &acme.id, partner).await.unwrap();

        assert_eq!(c.organization, "Acme Logistics");
        assert_eq!(f.organization, "");
        assert_eq!(p.organization, "Northwind Integrators");
        assert_eq!(p.team, Team::Partner);
    }

    #[tokio::test]
    async fn list_is_scoped_and_sorted() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let globex = fixtures::customer(&pool, "Globex Health", "GLX").await;
        fixtures::contact(&pool, &acme.id, "zoe Park").await;
        fixtures::contact(&pool, &acme.id, "Arjun Rao").await;
        fixtures::contact(&pool, &globex.id, "Mia Chen").await;
        let names: Vec<_> = list_for_customer(&pool, &acme.id)
            .await
            .unwrap()
            .into_iter()
            .map(|c| c.full_name)
            .collect();
        assert_eq!(names, ["Arjun Rao", "zoe Park"]);
    }

    #[tokio::test]
    async fn email_is_unique_per_customer() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let globex = fixtures::customer(&pool, "Globex Health", "GLX").await;
        let dana = create(
            &pool,
            &acme.id,
            input(Team::Customer, "Dana", "dana@acme.example"),
        )
        .await
        .unwrap();
        let err = create(
            &pool,
            &acme.id,
            input(Team::Customer, "D2", "DANA@acme.example"),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, AppError::Conflict(_)));
        // Same address under another customer is allowed.
        create(
            &pool,
            &globex.id,
            input(Team::Internal, "Dana", "dana@acme.example"),
        )
        .await
        .unwrap();
        // Updating a contact with its own email is allowed.
        update(
            &pool,
            &dana.id,
            input(Team::Customer, "Dana W", "dana@acme.example"),
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn update_and_validation() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let dana = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let mut changed = input(Team::Partner, "Dana Whitfield", "dana@northwind.example");
        changed.organization = "Northwind Integrators".into();
        changed.title = "Network Architect".into();
        let updated = update(&pool, &dana.id, changed).await.unwrap();
        assert_eq!(updated.team, Team::Partner);
        assert_eq!(updated.title, "Network Architect");
        assert_eq!(updated.customer_id, Some(acme.id));

        let bad = update(&pool, &dana.id, input(Team::Customer, "Dana", "nope")).await;
        assert!(matches!(bad, Err(AppError::Validation(_))));
        let missing = create(&pool, "no-such-customer", input(Team::Customer, "X", "")).await;
        assert!(matches!(missing, Err(AppError::NotFound(_))));
    }

    #[tokio::test]
    async fn delete_unlinks_from_series() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let dana = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let s = fixtures::series(&pool, &acme.id, "Weekly Sync").await;
        crate::domain::series::set_stakeholders(
            &pool,
            &s.id,
            vec![crate::domain::series::StakeholderInput {
                contact_id: dana.id.clone(),
                role: crate::domain::series::StakeholderRole::Stakeholder,
            }],
        )
        .await
        .unwrap();
        crate::domain::series::set_distribution(&pool, &s.id, vec![dana.id.clone()])
            .await
            .unwrap();

        delete(&pool, &dana.id).await.unwrap();

        assert!(list_for_customer(&pool, &acme.id).await.unwrap().is_empty());
        assert!(
            crate::domain::series::list_stakeholders(&pool, &s.id)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            crate::domain::series::list_distribution(&pool, &s.id)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn shared_contacts_show_for_every_customer() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let globex = fixtures::customer(&pool, "Globex Health", "GLX").await;
        let me = create_shared(
            &pool,
            input(Team::Internal, "Sam Rivera", "sam@yourco.example"),
        )
        .await
        .unwrap();
        assert!(me.customer_id.is_none());
        assert_eq!(me.organization, "");
        fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;

        let names = |v: Vec<Contact>| v.into_iter().map(|c| c.full_name).collect::<Vec<_>>();
        assert_eq!(
            names(list_for_customer(&pool, &acme.id).await.unwrap()),
            ["Dana Whitfield", "Sam Rivera"]
        );
        assert_eq!(
            names(list_for_customer(&pool, &globex.id).await.unwrap()),
            ["Sam Rivera"]
        );

        // Usable in any customer's series.
        let s = fixtures::series(&pool, &globex.id, "QBR").await;
        crate::domain::series::set_distribution(&pool, &s.id, vec![me.id.clone()])
            .await
            .unwrap();

        // Customer-team people can't be shared; emails stay unique.
        assert!(matches!(
            create_shared(&pool, input(Team::Customer, "X", "")).await,
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            create(
                &pool,
                &acme.id,
                input(Team::Internal, "Sam R", "SAM@yourco.example")
            )
            .await,
            Err(AppError::Conflict(_))
        ));
        // Deleting a customer leaves shared contacts alone.
        customer::delete(&pool, &acme.id).await.unwrap();
        assert!(get(&pool, &me.id).await.is_ok());
    }

    #[tokio::test]
    async fn sharing_merges_copies_under_other_customers() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let globex = fixtures::customer(&pool, "Globex Health", "GLX").await;
        let a = create(
            &pool,
            &acme.id,
            input(Team::Internal, "Sam Rivera", "sam@yourco.example"),
        )
        .await
        .unwrap();
        let g = create(
            &pool,
            &globex.id,
            input(Team::Internal, "Sam R.", "sam@yourco.example"),
        )
        .await
        .unwrap();
        let gs = fixtures::series(&pool, &globex.id, "Weekly").await;
        let gm = fixtures::meeting(&pool, &gs.id, "2026-10-15T14:00:00Z").await;
        crate::domain::roll_call::add_attendee(&pool, &gm.id, &g.id)
            .await
            .unwrap();
        let mut t = crate::domain::task::NewTask {
            task: crate::domain::task::TaskInput {
                title: "Renew support".into(),
                ..Default::default()
            },
            assignees: Default::default(),
        };
        t.assignees.primary = Some(g.id.clone());
        let task = crate::domain::task::create(&pool, &gm.id, t).await.unwrap();

        let shared = share(&pool, &a.id).await.unwrap();
        assert_eq!(shared.id, a.id);
        assert!(shared.customer_id.is_none());
        // Globex's copy is gone and its history now points at the shared contact.
        assert!(get(&pool, &g.id).await.is_err());
        let rc = crate::domain::roll_call::entries(&pool, &gm.id)
            .await
            .unwrap();
        assert!(rc.iter().any(|e| e.contact_id == a.id && e.present));
        let view = crate::domain::task::get(&pool, &task.task.id)
            .await
            .unwrap();
        assert_eq!(view.assignees[0].contact_id, a.id);
        assert!(view.assignees[0].is_primary);
        let live: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM contact WHERE deleted_at IS NULL AND email = 'sam@yourco.example'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(live, 1);

        // Sharing a customer contact is refused; sharing twice is a no-op.
        let dana = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        assert!(matches!(
            share(&pool, &dana.id).await,
            Err(AppError::Validation(_))
        ));
        assert_eq!(share(&pool, &a.id).await.unwrap().id, a.id);
    }

    #[tokio::test]
    async fn sharing_a_contact_without_email_just_shares_it() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let me = create_shared(&pool, input(Team::Internal, "Sam Rivera", ""))
            .await
            .unwrap();
        let copy = create(&pool, &acme.id, input(Team::Internal, "Sam (copy)", ""))
            .await
            .unwrap();
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        crate::domain::series::set_distribution(&pool, &s.id, vec![me.id.clone(), copy.id.clone()])
            .await
            .unwrap();
        let shared = share(&pool, &copy.id).await.unwrap();
        assert_eq!(shared.id, copy.id);
        assert_eq!(
            crate::domain::series::list_distribution(&pool, &s.id)
                .await
                .unwrap()
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn sharing_into_an_existing_shared_contact_drops_colliding_links() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let me = create_shared(
            &pool,
            input(Team::Internal, "Sam Rivera", "sam@yourco.example"),
        )
        .await
        .unwrap();
        // The app refuses this duplicate, but an import (phase 4) can bring one in.
        sqlx::query(
            "INSERT INTO contact (id, customer_id, team, full_name, email, created_at, updated_at)
             VALUES ('dup', ?, 'Internal', 'Sam (copy)', 'sam@yourco.example', 't', 't')",
        )
        .bind(&acme.id)
        .execute(&pool)
        .await
        .unwrap();
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        crate::domain::series::set_distribution(&pool, &s.id, vec![me.id.clone(), "dup".into()])
            .await
            .unwrap();
        crate::domain::roll_call::set_present(&pool, &m.id, "dup", true)
            .await
            .unwrap();

        let shared = share(&pool, "dup").await.unwrap();
        assert_eq!(shared.id, me.id);
        let dist = crate::domain::series::list_distribution(&pool, &s.id)
            .await
            .unwrap();
        assert_eq!(dist.len(), 1);
        assert_eq!(dist[0].contact_id, me.id);
        let rc = crate::domain::roll_call::entries(&pool, &m.id)
            .await
            .unwrap();
        assert!(rc.iter().any(|e| e.contact_id == me.id && e.present));
        assert!(get(&pool, "dup").await.is_err());
    }
}
