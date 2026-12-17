-- Phase 1: customers, contacts, meeting series (with stakeholders and
-- default distribution) and meetings.
--
-- Conventions for every table:
--   id          TEXT  UUID v7, primary key
--   created_at  TEXT  UTC ISO 8601 (YYYY-MM-DDTHH:MM:SS.sssZ)
--   updated_at  TEXT  UTC ISO 8601
--   deleted_at  TEXT  nullable; soft delete so merges can propagate deletions
-- Uniqueness constraints only apply to live rows (deleted_at IS NULL).

CREATE TABLE customer (
    id          TEXT PRIMARY KEY NOT NULL,
    name        TEXT NOT NULL,
    short_code  TEXT NOT NULL,
    notes       TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    deleted_at  TEXT
);

CREATE UNIQUE INDEX customer_short_code_live
    ON customer (short_code) WHERE deleted_at IS NULL;

CREATE TABLE contact (
    id            TEXT PRIMARY KEY NOT NULL,
    customer_id   TEXT NOT NULL REFERENCES customer (id),
    team          TEXT NOT NULL CHECK (team IN ('Customer', 'Fortinet', 'Partner')),
    organization  TEXT NOT NULL DEFAULT '',
    full_name     TEXT NOT NULL,
    title         TEXT NOT NULL DEFAULT '',
    email         TEXT NOT NULL DEFAULT '',
    phone         TEXT NOT NULL DEFAULT '',
    notes         TEXT NOT NULL DEFAULT '',
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    deleted_at    TEXT
);

CREATE INDEX contact_customer ON contact (customer_id);

-- CSV import matches assignees by email, so emails are unique per customer.
CREATE UNIQUE INDEX contact_email_live
    ON contact (customer_id, lower(email))
    WHERE deleted_at IS NULL AND email <> '';

CREATE TABLE meeting_series (
    id           TEXT PRIMARY KEY NOT NULL,
    customer_id  TEXT NOT NULL REFERENCES customer (id),
    name         TEXT NOT NULL,
    cadence      TEXT NOT NULL CHECK (cadence IN
                     ('OneOff', 'Weekly', 'BiWeekly', 'Monthly', 'Quarterly', 'Custom')),
    goals        TEXT NOT NULL DEFAULT '',
    intent       TEXT NOT NULL DEFAULT '',
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL,
    deleted_at   TEXT
);

CREATE INDEX meeting_series_customer ON meeting_series (customer_id);

-- Stakeholders: one role per contact per series.
CREATE TABLE series_contact (
    id          TEXT PRIMARY KEY NOT NULL,
    series_id   TEXT NOT NULL REFERENCES meeting_series (id),
    contact_id  TEXT NOT NULL REFERENCES contact (id),
    role        TEXT NOT NULL CHECK (role IN ('Stakeholder', 'PointOfContact', 'Attendee')),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    deleted_at  TEXT
);

CREATE UNIQUE INDEX series_contact_live
    ON series_contact (series_id, contact_id) WHERE deleted_at IS NULL;
CREATE INDEX series_contact_contact ON series_contact (contact_id);

-- Default distribution: who normally receives the minutes.
CREATE TABLE series_distribution (
    id          TEXT PRIMARY KEY NOT NULL,
    series_id   TEXT NOT NULL REFERENCES meeting_series (id),
    contact_id  TEXT NOT NULL REFERENCES contact (id),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    deleted_at  TEXT
);

CREATE UNIQUE INDEX series_distribution_live
    ON series_distribution (series_id, contact_id) WHERE deleted_at IS NULL;
CREATE INDEX series_distribution_contact ON series_distribution (contact_id);

CREATE TABLE meeting (
    id                TEXT PRIMARY KEY NOT NULL,
    series_id         TEXT NOT NULL REFERENCES meeting_series (id),
    title             TEXT NOT NULL,
    scheduled_at      TEXT NOT NULL,
    started_at        TEXT,
    ended_at          TEXT,
    audio_path        TEXT,
    transcript        TEXT,
    ai_summary        TEXT,
    summary_provider  TEXT,
    status            TEXT NOT NULL DEFAULT 'Planned'
                          CHECK (status IN ('Planned', 'InProgress', 'Completed')),
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL,
    deleted_at        TEXT
);

CREATE INDEX meeting_series_scheduled ON meeting (series_id, scheduled_at);
