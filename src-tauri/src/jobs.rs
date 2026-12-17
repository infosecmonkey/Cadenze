//! Background jobs (transcriptions, model downloads) with progress and cancel,
//! polled by the UI.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum JobState {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Job {
    pub key: String,
    /// 0–100
    pub progress: f32,
    pub state: JobState,
    pub message: Option<String>,
}

#[derive(Default)]
pub struct Jobs(Mutex<HashMap<String, (Job, Arc<AtomicBool>)>>);

impl Jobs {
    /// Registers a running job; refuses if one with this key is running.
    pub fn start(&self, key: &str) -> AppResult<Arc<AtomicBool>> {
        let mut map = self.0.lock().expect("jobs lock");
        if map
            .get(key)
            .is_some_and(|(j, _)| j.state == JobState::Running)
        {
            return Err(AppError::Conflict("That is already running".into()));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let job = Job {
            key: key.into(),
            progress: 0.0,
            state: JobState::Running,
            message: None,
        };
        map.insert(key.into(), (job, cancel.clone()));
        Ok(cancel)
    }

    pub fn progress(&self, key: &str, progress: f32) {
        if let Some((job, _)) = self.0.lock().expect("jobs lock").get_mut(key) {
            job.progress = progress.clamp(0.0, 100.0);
        }
    }

    pub fn finish(&self, key: &str, result: &AppResult<()>) {
        if let Some((job, cancel)) = self.0.lock().expect("jobs lock").get_mut(key) {
            (job.state, job.message) = match result {
                Ok(()) => (JobState::Done, None),
                Err(_) if cancel.load(Ordering::Relaxed) => (JobState::Cancelled, None),
                Err(e) => (JobState::Failed, Some(e.to_string())),
            };
            if job.state == JobState::Done {
                job.progress = 100.0;
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<Job> {
        self.0
            .lock()
            .expect("jobs lock")
            .get(key)
            .map(|(j, _)| j.clone())
    }

    pub fn cancel(&self, key: &str) {
        if let Some((_, cancel)) = self.0.lock().expect("jobs lock").get(key) {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle() {
        let jobs = Jobs::default();
        let cancel = jobs.start("t:1").unwrap();
        assert!(jobs.start("t:1").is_err());
        jobs.progress("t:1", 42.0);
        assert_eq!(jobs.get("t:1").unwrap().progress, 42.0);
        jobs.cancel("t:1");
        assert!(cancel.load(Ordering::Relaxed));
        jobs.finish("t:1", &Err(AppError::Validation("stopped".into())));
        assert_eq!(jobs.get("t:1").unwrap().state, JobState::Cancelled);
        // Can run again once finished.
        jobs.start("t:1").unwrap();
        jobs.finish("t:1", &Ok(()));
        let j = jobs.get("t:1").unwrap();
        assert_eq!((j.state, j.progress), (JobState::Done, 100.0));
        jobs.start("t:2").unwrap();
        jobs.finish("t:2", &Err(AppError::Validation("boom".into())));
        assert_eq!(jobs.get("t:2").unwrap().message.as_deref(), Some("boom"));
    }
}
