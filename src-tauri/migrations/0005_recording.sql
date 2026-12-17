-- Phase 5: when the "tell everyone they're being recorded" reminder was
-- acknowledged for a series. The reminder shows on the first recording in each
-- series (all-party consent states, e.g. Florida).
ALTER TABLE meeting_series ADD COLUMN recording_notice_at TEXT;
