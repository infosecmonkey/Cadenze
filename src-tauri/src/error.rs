use serde::Serialize;
use serde::ser::SerializeStruct;

/// Every fallible operation in the backend returns this error. It serializes to
/// `{ kind, message }` so the frontend can show a readable message.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("Migration error: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    Conflict(String),
    #[error("File error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Email could not be sent: {0}")]
    Mail(String),
    /// A server couldn't be reached (no network, Tailscale off). Not a fault
    /// to report loudly: sync just tries again later.
    #[error("{0}")]
    Offline(String),
}

impl AppError {
    fn kind(&self) -> &'static str {
        match self {
            AppError::Db(_) => "db",
            AppError::Migrate(_) => "migrate",
            AppError::NotFound(_) => "not_found",
            AppError::Validation(_) => "validation",
            AppError::Conflict(_) => "conflict",
            AppError::Io(_) => "io",
            AppError::Mail(_) => "mail",
            AppError::Offline(_) => "offline",
        }
    }
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("AppError", 2)?;
        s.serialize_field("kind", self.kind())?;
        s.serialize_field("message", &self.to_string())?;
        s.end()
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_kind_and_message() {
        let json = serde_json::to_value(AppError::NotFound("Customer")).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "kind": "not_found", "message": "Customer not found" })
        );
    }
}
