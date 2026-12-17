-- Phase 3: minutes reports, their distribution, and task closing times for
-- the dashboard trend. Same conventions as 0001.

-- When a task was last closed (NULL while not closed). Lets the dashboard
-- count open vs closed as of each past meeting. Existing closed tasks get
-- their last change time as the best available estimate.
ALTER TABLE task ADD COLUMN closed_at TEXT;
UPDATE task SET closed_at = updated_at WHERE status = 'Closed';

-- Every generated PDF is kept; regenerating adds a version.
CREATE TABLE minutes_report (
    id            TEXT PRIMARY KEY NOT NULL,
    meeting_id    TEXT NOT NULL REFERENCES meeting (id),
    version       INTEGER NOT NULL,
    -- Relative to the profile directory, so bundles and restores can move it.
    pdf_path      TEXT NOT NULL,
    generated_at  TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    deleted_at    TEXT
);

-- Versions are never reused, so uniqueness covers deleted rows too.
CREATE UNIQUE INDEX minutes_report_version ON minutes_report (meeting_id, version);

-- One row per recipient per send, so "who got which version, how, when" is
-- answerable and minutes can be resent to anyone who missed them.
CREATE TABLE distribution (
    id          TEXT PRIMARY KEY NOT NULL,
    report_id   TEXT NOT NULL REFERENCES minutes_report (id),
    contact_id  TEXT NOT NULL REFERENCES contact (id),
    -- The address used at the time, kept even if the contact changes later.
    email       TEXT NOT NULL,
    sent_at     TEXT NOT NULL,
    method      TEXT NOT NULL CHECK (method IN ('SMTP', 'MailClient', 'Manual')),
    status      TEXT NOT NULL CHECK (status IN ('Sent', 'Drafted', 'Failed')),
    error       TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    deleted_at  TEXT
);

CREATE INDEX distribution_report ON distribution (report_id);
CREATE INDEX distribution_contact ON distribution (contact_id);
