//! Per-profile settings in `settings.json` next to the database. Secrets are
//! never stored here: the SMTP password lives in the OS keychain.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

const FILE: &str = "settings.json";
const KEYCHAIN_SERVICE: &str = "Cadenze";
/// Where FortiMeeting kept passwords and keys; moved over on first read.
const LEGACY_KEYCHAIN_SERVICE: &str = "FortiMeeting";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SmtpSecurity {
    /// Port 587, upgrade with STARTTLS (most providers).
    #[default]
    StartTls,
    /// Port 465, TLS from the first byte.
    Tls,
    /// No encryption. Only for local relays.
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SmtpSettings {
    pub host: String,
    pub port: u16,
    pub security: SmtpSecurity,
    /// Empty means no authentication.
    pub username: String,
}

impl Default for SmtpSettings {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 587,
            security: SmtpSecurity::StartTls,
            username: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupSettings {
    /// Folders to write backups to (local, Dropbox, iCloud Drive, OneDrive,
    /// NAS...). Empty means `<profile>/backups`.
    pub targets: Vec<String>,
    /// Newest backups kept per folder.
    pub keep: u32,
    /// Scheduled backup interval while the app is open; 0 = off.
    pub every_hours: u32,
    pub on_stop: bool,
    pub on_close: bool,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            targets: vec![],
            keep: 14,
            every_hours: 24,
            on_stop: true,
            on_close: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    /// Preselected in the "Summarize with" menu; every run still names its provider.
    pub default_provider: crate::ai::Provider,
    pub anthropic_model: String,
    pub openai_model: String,
    pub gemini_model: String,
    pub ollama_url: String,
    pub ollama_model: String,
    /// A second Ollama on another machine (e.g. a home server over Tailscale).
    pub ollama_remote_name: String,
    pub ollama_remote_url: String,
    pub ollama_remote_model: String,
    /// e.g. https://your-resource.openai.azure.com
    pub azure_endpoint: String,
    pub azure_deployment: String,
    /// Placeholders: {meeting} {attendees} {decisions} {tasks} {notes} {transcript}
    pub prompt_template: String,
    /// Asking in Chat. Placeholders: {question} {passages} {conversation} {today}
    pub ask_template: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            default_provider: crate::ai::Provider::Anthropic,
            anthropic_model: crate::ai::DEFAULT_ANTHROPIC_MODEL.into(),
            openai_model: String::new(),
            gemini_model: String::new(),
            ollama_url: "http://localhost:11434".into(),
            ollama_model: String::new(),
            ollama_remote_name: "Home server".into(),
            ollama_remote_url: String::new(),
            ollama_remote_model: String::new(),
            azure_endpoint: String::new(),
            azure_deployment: String::new(),
            prompt_template: crate::ai::DEFAULT_TEMPLATE.into(),
            ask_template: crate::ask::DEFAULT_TEMPLATE.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TranscriptionEngine {
    /// whisper.cpp inside Cadenze.
    #[default]
    Whisper,
    /// MacWhisper's `mw` command, which also detects speakers.
    MacWhisper,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TranscriptionSettings {
    pub engine: TranscriptionEngine,
    /// Where `mw` lives.
    pub macwhisper_path: String,
    /// FluidVoice's Local API port, on 127.0.0.1, for importing FluidMeet transcripts.
    pub fluidvoice_port: u16,
    /// One of `transcribe::MODELS`.
    pub model: String,
    /// Transcribe in the background as soon as a recorded meeting stops.
    pub auto_after_stop: bool,
    /// Also record what the Mac plays (the remote side of Teams/Zoom), so the
    /// transcript can tell you apart from the other side. macOS only.
    pub capture_system_audio: bool,
}

impl Default for TranscriptionSettings {
    fn default() -> Self {
        Self {
            engine: TranscriptionEngine::Whisper,
            macwhisper_path: crate::macwhisper::DEFAULT_PATH.into(),
            fluidvoice_port: crate::fluidvoice::DEFAULT_PORT,
            model: "small.en".into(),
            auto_after_stop: true,
            capture_system_audio: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskSettings {
    /// "HH:MM" given to a due date set without a time.
    pub default_due_time: String,
}

impl Default for TaskSettings {
    fn default() -> Self {
        Self {
            default_due_time: crate::domain::task::DEFAULT_DUE_TIME.into(),
        }
    }
}

/// When a running meeting counts as forgotten (a lid closed, nobody stopped it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MeetingSettings {
    /// No typing, clicks or recorded sound for this long asks "Still in the
    /// meeting?". 0 turns it off.
    pub idle_minutes: u32,
    /// How long that question waits before stopping the meeting.
    pub countdown_minutes: u32,
}

impl Default for MeetingSettings {
    fn default() -> Self {
        Self {
            idle_minutes: 60,
            countdown_minutes: 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Your company: names the Internal side in lists and the minutes.
    pub company_name: String,
    pub sender_name: String,
    pub sender_email: String,
    pub smtp: SmtpSettings,
    /// App that opens email drafts. Empty uses the system default for .eml.
    pub mail_app: String,
    /// Placeholders: {customer} {series} {title} {date}
    pub subject_template: String,
    pub body_template: String,
    pub backup: BackupSettings,
    pub ai: AiSettings,
    pub transcription: TranscriptionSettings,
    pub meeting: MeetingSettings,
    pub tasks: TaskSettings,
    /// Look for a newer release on GitHub when the app starts.
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            company_name: String::new(),
            sender_name: String::new(),
            sender_email: String::new(),
            smtp: SmtpSettings::default(),
            mail_app: if cfg!(target_os = "macos") {
                "Microsoft Outlook".into()
            } else {
                String::new()
            },
            subject_template: "Minutes: {series} – {date}".into(),
            body_template:
                "Hello,\n\nAttached are the minutes from {title} ({series}) on {date}.\n\
                            Please let me know of any corrections.\n\nThank you"
                    .into(),
            backup: BackupSettings::default(),
            ai: AiSettings::default(),
            transcription: TranscriptionSettings::default(),
            meeting: MeetingSettings::default(),
            tasks: TaskSettings::default(),
            check_updates: true,
        }
    }
}

pub fn load(profile: &Path) -> AppResult<Settings> {
    match std::fs::read(profile.join(FILE)) {
        Ok(bytes) => {
            let mut s: Settings = serde_json::from_slice(&bytes)
                .map_err(|e| AppError::Validation(format!("settings.json is not valid: {e}")))?;
            if s.ai.prompt_template == crate::ai::OLD_DEFAULT_TEMPLATE {
                s.ai.prompt_template = crate::ai::DEFAULT_TEMPLATE.into();
            }
            Ok(s)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(e.into()),
    }
}

pub fn save(profile: &Path, settings: &Settings) -> AppResult<Settings> {
    let mut s = settings.clone();
    s.sender_name = s.sender_name.trim().into();
    s.sender_email = crate::util::email(&s.sender_email)?;
    s.smtp.host = s.smtp.host.trim().into();
    s.smtp.username = s.smtp.username.trim().into();
    s.backup.targets = s
        .backup
        .targets
        .iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    crate::transcribe::model(&s.transcription.model)?;
    // A 0-minute countdown would stop meetings with no warning.
    s.meeting.countdown_minutes = s.meeting.countdown_minutes.clamp(1, 60);
    if s.ai.ask_template.trim().is_empty() {
        s.ai.ask_template = crate::ask::DEFAULT_TEMPLATE.into();
    }
    if s.ai.prompt_template.trim().is_empty() {
        s.ai.prompt_template = crate::ai::DEFAULT_TEMPLATE.into();
    }
    if s.backup.keep == 0 {
        return Err(AppError::Validation("Keep at least one backup".into()));
    }
    if s.smtp.port == 0 {
        return Err(AppError::Validation(
            "SMTP port must be between 1 and 65535".into(),
        ));
    }
    let json = serde_json::to_vec_pretty(&s).expect("serializable");
    // Write then rename so a crash never leaves half a file.
    let tmp = profile.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, profile.join(FILE))?;
    Ok(s)
}

/// Fills `{customer}`, `{series}`, `{title}` and `{date}`.
pub fn fill(template: &str, customer: &str, series: &str, title: &str, date: &str) -> String {
    template
        .replace("{customer}", customer)
        .replace("{series}", series)
        .replace("{title}", title)
        .replace("{date}", date)
}

fn keychain_error(e: keyring::Error) -> AppError {
    AppError::Validation(format!("Keychain error: {e}"))
}

fn entry(service: &str, account: &str) -> AppResult<keyring::Entry> {
    keyring::Entry::new(service, account)
        .map_err(|e| AppError::Validation(format!("Keychain unavailable: {e}")))
}

/// Reads a secret, moving it from FortiMeeting's Keychain service the first
/// time (macOS may ask once whether Cadenze can read it).
pub(crate) fn keychain_get(account: &str) -> AppResult<Option<String>> {
    match entry(KEYCHAIN_SERVICE, account)?.get_password() {
        Ok(p) => return Ok(Some(p)),
        Err(keyring::Error::NoEntry) => {}
        Err(e) => return Err(keychain_error(e)),
    }
    let old = entry(LEGACY_KEYCHAIN_SERVICE, account)?;
    match old.get_password() {
        Ok(p) => {
            if entry(KEYCHAIN_SERVICE, account)?.set_password(&p).is_ok() {
                let _ = old.delete_credential();
            }
            Ok(Some(p))
        }
        // An unreadable old item is treated as missing: the user re-enters it.
        Err(_) => Ok(None),
    }
}

/// Stores a secret; an empty one deletes it (under the old service too).
pub(crate) fn keychain_set(account: &str, secret: &str) -> AppResult<()> {
    if secret.is_empty() {
        for service in [KEYCHAIN_SERVICE, LEGACY_KEYCHAIN_SERVICE] {
            match entry(service, account)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(e) => return Err(keychain_error(e)),
            }
        }
        return Ok(());
    }
    entry(KEYCHAIN_SERVICE, account)?
        .set_password(secret)
        .map_err(keychain_error)
}

fn smtp_account(smtp: &SmtpSettings) -> String {
    format!("smtp:{}@{}", smtp.username, smtp.host)
}

pub fn set_smtp_password(smtp: &SmtpSettings, password: &str) -> AppResult<()> {
    if smtp.host.is_empty() || smtp.username.is_empty() {
        return Err(AppError::Validation(
            "Save the SMTP server and username before the password".into(),
        ));
    }
    keychain_set(&smtp_account(smtp), password)
}

pub fn smtp_password(smtp: &SmtpSettings) -> AppResult<Option<String>> {
    if smtp.username.is_empty() {
        return Ok(None);
    }
    keychain_get(&smtp_account(smtp))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("fm-settings-{}", crate::util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn defaults_when_missing_then_round_trips() {
        let dir = temp_dir();
        let s = load(&dir).unwrap();
        assert_eq!(s, Settings::default());
        let mut changed = s.clone();
        changed.sender_name = " Sam Rivera ".into();
        changed.sender_email = "sam@yourco.example".into();
        changed.smtp.host = "smtp.example.com".into();
        let saved = save(&dir, &changed).unwrap();
        assert_eq!(saved.sender_name, "Sam Rivera");
        assert_eq!(load(&dir).unwrap(), saved);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_bad_values_and_tolerates_old_files() {
        let dir = temp_dir();
        let bad = Settings {
            sender_email: "not an email".into(),
            ..Settings::default()
        };
        assert!(save(&dir, &bad).is_err());
        // A file from an older version with fewer fields still loads.
        std::fs::write(dir.join(FILE), r#"{"sender_name":"Sam"}"#).unwrap();
        let s = load(&dir).unwrap();
        assert_eq!(s.sender_name, "Sam");
        assert_eq!(s.smtp.port, 587);
        // Settings saved before updates existed check for them.
        assert!(s.check_updates);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn fills_templates() {
        assert_eq!(
            fill(
                "Minutes: {series} – {date} ({customer}, {title})",
                "Acme",
                "QBR",
                "Q4",
                "Oct 29"
            ),
            "Minutes: QBR – Oct 29 (Acme, Q4)"
        );
    }

    #[test]
    fn an_unchanged_old_prompt_moves_to_the_new_default_but_a_custom_one_stays() {
        let dir = std::env::temp_dir().join(format!("fm-prompt-{}", crate::util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Settings::default();
        s.ai.prompt_template = crate::ai::OLD_DEFAULT_TEMPLATE.into();
        std::fs::write(dir.join(FILE), serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(
            load(&dir).unwrap().ai.prompt_template,
            crate::ai::DEFAULT_TEMPLATE
        );
        s.ai.prompt_template = "My own prompt {transcript}".into();
        std::fs::write(dir.join(FILE), serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(
            load(&dir).unwrap().ai.prompt_template,
            "My own prompt {transcript}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
