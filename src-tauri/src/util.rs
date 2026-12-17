//! IDs, timestamps and input validation shared by the domain modules.

use chrono::{DateTime, SecondsFormat, Utc};
use uuid::Uuid;

use crate::error::{AppError, AppResult};

/// A new UUID v7 (time ordered, so merges and sorting behave well).
pub fn new_id() -> String {
    Uuid::now_v7().to_string()
}

/// The current time as `YYYY-MM-DDTHH:MM:SS.sssZ`. One fixed format keeps
/// string comparison equal to time comparison, which import merges rely on.
pub fn now() -> String {
    format_utc(Utc::now())
}

pub(crate) fn format_utc(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Parses any RFC 3339 timestamp and normalizes it to UTC in the stored format.
pub fn timestamp(field: &str, value: &str) -> AppResult<String> {
    DateTime::parse_from_rfc3339(value.trim())
        .map(|t| format_utc(t.with_timezone(&Utc)))
        .map_err(|_| AppError::Validation(format!("{field} must be a valid date and time")))
}

/// Trims the value and rejects it if empty.
pub fn required(field: &str, value: &str) -> AppResult<String> {
    let v = value.trim();
    if v.is_empty() {
        return Err(AppError::Validation(format!("{field} is required")));
    }
    Ok(v.to_string())
}

/// Uppercases and checks a customer short code: 2 to 10 letters or digits.
pub fn short_code(value: &str) -> AppResult<String> {
    let v = value.trim().to_ascii_uppercase();
    let valid = (2..=10).contains(&v.len()) && v.chars().all(|c| c.is_ascii_alphanumeric());
    if !valid {
        return Err(AppError::Validation(
            "Short code must be 2 to 10 letters or digits (e.g. ACME)".into(),
        ));
    }
    Ok(v)
}

/// Accepts an empty value, otherwise requires a plausible address.
pub fn email(value: &str) -> AppResult<String> {
    let v = value.trim();
    if v.is_empty() {
        return Ok(String::new());
    }
    let valid = match v.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && !domain.contains('@')
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !v.chars().any(char::is_whitespace)
        }
        None => false,
    };
    if !valid {
        return Err(AppError::Validation(format!("{v} is not a valid email")));
    }
    Ok(v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_v7_and_ordered() {
        let a = new_id();
        let b = new_id();
        assert_eq!(Uuid::parse_str(&a).unwrap().get_version_num(), 7);
        assert!(a < b);
    }

    #[test]
    fn now_uses_fixed_format() {
        let t = now();
        assert_eq!(t.len(), 24);
        assert!(t.ends_with('Z'));
    }

    #[test]
    fn timestamps_normalize_to_utc() {
        assert_eq!(
            timestamp("When", "2026-10-15T10:30:00-04:00").unwrap(),
            "2026-10-15T14:30:00.000Z"
        );
        assert!(timestamp("When", "next tuesday").is_err());
    }

    #[test]
    fn short_codes() {
        assert_eq!(short_code(" acme ").unwrap(), "ACME");
        assert_eq!(short_code("GLX2").unwrap(), "GLX2");
        assert!(short_code("A").is_err());
        assert!(short_code("AC-ME").is_err());
        assert!(short_code("ABCDEFGHIJK").is_err());
    }

    #[test]
    fn emails() {
        assert_eq!(email("").unwrap(), "");
        assert_eq!(email(" dana@acme.example ").unwrap(), "dana@acme.example");
        assert!(email("dana").is_err());
        assert!(email("dana@acme").is_err());
        assert!(email("da na@acme.example").is_err());
        assert!(email("a@b@acme.example").is_err());
    }

    #[test]
    fn required_trims() {
        assert_eq!(required("Name", "  Acme ").unwrap(), "Acme");
        assert!(required("Name", "   ").is_err());
    }
}
