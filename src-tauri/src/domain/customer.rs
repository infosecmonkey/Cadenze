use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::domain::{contact, series};
use crate::error::{AppError, AppResult};
use crate::util::{self, new_id, now};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct Customer {
    pub id: String,
    pub name: String,
    pub short_code: String,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CustomerInput {
    pub name: String,
    pub short_code: String,
    #[serde(default)]
    pub notes: String,
}

impl CustomerInput {
    fn validated(self) -> AppResult<Self> {
        Ok(Self {
            name: util::required("Name", &self.name)?,
            short_code: util::short_code(&self.short_code)?,
            notes: self.notes.trim().to_string(),
        })
    }
}

pub async fn list(pool: &SqlitePool) -> AppResult<Vec<Customer>> {
    Ok(sqlx::query_as(
        "SELECT * FROM customer WHERE deleted_at IS NULL ORDER BY name COLLATE NOCASE",
    )
    .fetch_all(pool)
    .await?)
}

pub async fn get(pool: &SqlitePool, id: &str) -> AppResult<Customer> {
    sqlx::query_as("SELECT * FROM customer WHERE id = ? AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(AppError::NotFound("Customer"))
}

pub async fn create(pool: &SqlitePool, input: CustomerInput) -> AppResult<Customer> {
    let input = input.validated()?;
    ensure_short_code_free(pool, &input.short_code, None).await?;
    let id = new_id();
    let now = now();
    sqlx::query(
        "INSERT INTO customer (id, name, short_code, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
    )
    .bind(&id)
    .bind(&input.name)
    .bind(&input.short_code)
    .bind(&input.notes)
    .bind(&now)
    .execute(pool)
    .await?;
    get(pool, &id).await
}

pub async fn update(pool: &SqlitePool, id: &str, input: CustomerInput) -> AppResult<Customer> {
    let input = input.validated()?;
    let existing = get(pool, id).await?;
    if existing.short_code != input.short_code {
        // Task keys embed the short code, so it is fixed once tasks exist.
        let tasks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM task WHERE customer_id = ?")
            .bind(id)
            .fetch_one(pool)
            .await?;
        if tasks > 0 {
            return Err(AppError::Validation(format!(
                "Short code can't change once tasks exist (keys like {}-0001 use it)",
                existing.short_code
            )));
        }
    }
    ensure_short_code_free(pool, &input.short_code, Some(id)).await?;
    let res = sqlx::query(
        "UPDATE customer SET name = ?1, short_code = ?2, notes = ?3, updated_at = ?4
         WHERE id = ?5 AND deleted_at IS NULL",
    )
    .bind(&input.name)
    .bind(&input.short_code)
    .bind(&input.notes)
    .bind(now())
    .bind(id)
    .execute(pool)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Customer"));
    }
    get(pool, id).await
}

/// Soft deletes the customer together with its contacts, series and meetings.
pub async fn delete(pool: &SqlitePool, id: &str) -> AppResult<()> {
    let now = now();
    let mut tx = pool.begin().await?;
    let res = sqlx::query(
        "UPDATE customer SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
    )
    .bind(&now)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Customer"));
    }
    series::cascade_delete_for_customer(&mut tx, id, &now).await?;
    contact::cascade_delete_for_customer(&mut tx, id, &now).await?;
    tx.commit().await?;
    Ok(())
}

async fn ensure_short_code_free(
    pool: &SqlitePool,
    code: &str,
    except_id: Option<&str>,
) -> AppResult<()> {
    let taken: Option<String> = sqlx::query_scalar(
        "SELECT name FROM customer WHERE short_code = ? AND deleted_at IS NULL AND id IS NOT ?",
    )
    .bind(code)
    .bind(except_id)
    .fetch_optional(pool)
    .await?;
    match taken {
        Some(name) => Err(AppError::Conflict(format!(
            "Short code {code} is already used by {name}"
        ))),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;
    use crate::domain::fixtures;

    #[tokio::test]
    async fn create_get_list() {
        let pool = test_pool().await;
        let globex = fixtures::customer(&pool, "Globex Health", "glx").await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        assert_eq!(globex.short_code, "GLX");
        assert_eq!(get(&pool, &acme.id).await.unwrap(), acme);
        let names: Vec<_> = list(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, ["Acme Logistics", "Globex Health"]);
    }

    #[tokio::test]
    async fn rejects_invalid_input() {
        let pool = test_pool().await;
        let err = create(
            &pool,
            CustomerInput {
                name: " ".into(),
                short_code: "ACME".into(),
                notes: String::new(),
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, AppError::Validation(_)));
    }

    #[tokio::test]
    async fn short_code_is_unique_among_live_customers() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let dup = CustomerInput {
            name: "Acme Two".into(),
            short_code: "acme".into(),
            notes: String::new(),
        };
        let err = create(&pool, dup.clone()).await.unwrap_err();
        assert!(matches!(err, AppError::Conflict(_)), "{err:?}");

        // Re-saving a customer with its own code is fine.
        let same = CustomerInput {
            name: "Acme Logistics Inc".into(),
            short_code: "ACME".into(),
            notes: String::new(),
        };
        update(&pool, &acme.id, same).await.unwrap();

        // Once deleted, the code is free again.
        delete(&pool, &acme.id).await.unwrap();
        create(&pool, dup).await.unwrap();
    }

    #[tokio::test]
    async fn update_changes_fields_and_timestamp() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let updated = update(
            &pool,
            &acme.id,
            CustomerInput {
                name: "Acme Freight".into(),
                short_code: "ACMF".into(),
                notes: " Key account ".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(updated.name, "Acme Freight");
        assert_eq!(updated.short_code, "ACMF");
        assert_eq!(updated.notes, "Key account");
        assert_eq!(updated.created_at, acme.created_at);
        assert!(updated.updated_at >= acme.updated_at);
    }

    #[tokio::test]
    async fn delete_cascades_softly() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let other = fixtures::customer(&pool, "Globex Health", "GLX").await;
        let dana = fixtures::contact(&pool, &acme.id, "Dana Whitfield").await;
        let s = fixtures::series(&pool, &acme.id, "Quarterly Business Review").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        let keep = fixtures::series(&pool, &other.id, "Weekly Sync").await;

        delete(&pool, &acme.id).await.unwrap();

        assert!(matches!(
            get(&pool, &acme.id).await,
            Err(AppError::NotFound(_))
        ));
        assert!(contact::get(&pool, &dana.id).await.is_err());
        assert!(series::get(&pool, &s.id).await.is_err());
        assert!(crate::domain::meeting::get(&pool, &m.id).await.is_err());
        assert!(series::get(&pool, &keep.id).await.is_ok());

        // Rows remain with deleted_at set so deletions can propagate on merge.
        let deleted: Option<String> =
            sqlx::query_scalar("SELECT deleted_at FROM meeting WHERE id = ?")
                .bind(&m.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(deleted.is_some());

        assert!(matches!(
            delete(&pool, &acme.id).await,
            Err(AppError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn short_code_locks_once_tasks_exist() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let input = |code: &str| CustomerInput {
            name: "Acme Logistics".into(),
            short_code: code.into(),
            notes: String::new(),
        };
        update(&pool, &acme.id, input("ACML")).await.unwrap();
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        fixtures::task(&pool, &m.id, "Upgrade firewall firmware").await;
        let err = update(&pool, &acme.id, input("ACME")).await.unwrap_err();
        assert!(matches!(err, AppError::Validation(_)), "{err:?}");
        // Other fields can still change.
        update(&pool, &acme.id, input("ACML")).await.unwrap();
    }

    #[tokio::test]
    async fn delete_cascades_to_meeting_content_and_tasks() {
        let pool = test_pool().await;
        let acme = fixtures::customer(&pool, "Acme Logistics", "ACME").await;
        let s = fixtures::series(&pool, &acme.id, "QBR").await;
        let m = fixtures::meeting(&pool, &s.id, "2026-10-15T14:00:00Z").await;
        fixtures::task(&pool, &m.id, "Upgrade firewall firmware").await;
        crate::domain::note::create(&pool, &m.id, "Kickoff".into())
            .await
            .unwrap();
        delete(&pool, &acme.id).await.unwrap();
        for table in ["task", "note"] {
            let live: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT COUNT(*) FROM {table} WHERE deleted_at IS NULL"
            )))
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(live, 0, "{table}");
        }
    }
}
