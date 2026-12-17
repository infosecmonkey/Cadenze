-- Phase 2: meeting workspace. Roll call, tasks (with assignees and updates),
-- notes and decisions. Same conventions as 0001.

-- Set when the app closed (or crashed) while the meeting was running, so the
-- next launch can offer to resume it.
ALTER TABLE meeting ADD COLUMN auto_stopped INTEGER NOT NULL DEFAULT 0;

CREATE TABLE roll_call (
    id             TEXT PRIMARY KEY NOT NULL,
    meeting_id     TEXT NOT NULL REFERENCES meeting (id),
    contact_id     TEXT NOT NULL REFERENCES contact (id),
    present        INTEGER NOT NULL DEFAULT 0,
    checked_in_at  TEXT,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    deleted_at     TEXT
);

CREATE UNIQUE INDEX roll_call_live
    ON roll_call (meeting_id, contact_id) WHERE deleted_at IS NULL;

-- customer_id is denormalized from the series so task keys can be unique per
-- customer. task_seq is the numeric part of task_key; keys are never reused,
-- so uniqueness covers deleted rows too.
CREATE TABLE task (
    id                     TEXT PRIMARY KEY NOT NULL,
    customer_id            TEXT NOT NULL REFERENCES customer (id),
    series_id              TEXT NOT NULL REFERENCES meeting_series (id),
    created_in_meeting_id  TEXT REFERENCES meeting (id),
    task_seq               INTEGER NOT NULL,
    task_key               TEXT NOT NULL,
    title                  TEXT NOT NULL,
    description            TEXT NOT NULL DEFAULT '',
    severity               TEXT NOT NULL DEFAULT 'Medium'
                               CHECK (severity IN ('Low', 'Medium', 'High', 'Critical')),
    criticality            TEXT NOT NULL DEFAULT 'Medium'
                               CHECK (criticality IN ('Low', 'Medium', 'High', 'Critical')),
    status                 TEXT NOT NULL DEFAULT 'Open'
                               CHECK (status IN ('Open', 'InProgress', 'Pending', 'Delayed', 'Closed')),
    due_date               TEXT,
    percent_complete       INTEGER NOT NULL DEFAULT 0
                               CHECK (percent_complete BETWEEN 0 AND 100),
    created_at             TEXT NOT NULL,
    updated_at             TEXT NOT NULL,
    deleted_at             TEXT
);

CREATE UNIQUE INDEX task_key_unique ON task (customer_id, task_key);
CREATE UNIQUE INDEX task_seq_unique ON task (customer_id, task_seq);
CREATE INDEX task_series ON task (series_id);

CREATE TABLE task_assignee (
    id          TEXT PRIMARY KEY NOT NULL,
    task_id     TEXT NOT NULL REFERENCES task (id),
    contact_id  TEXT NOT NULL REFERENCES contact (id),
    is_primary  INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    deleted_at  TEXT
);

CREATE UNIQUE INDEX task_assignee_live
    ON task_assignee (task_id, contact_id) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX task_assignee_one_primary
    ON task_assignee (task_id) WHERE deleted_at IS NULL AND is_primary = 1;

CREATE TABLE task_update (
    id                TEXT PRIMARY KEY NOT NULL,
    task_id           TEXT NOT NULL REFERENCES task (id),
    meeting_id        TEXT NOT NULL REFERENCES meeting (id),
    body              TEXT NOT NULL DEFAULT '',
    percent_complete  INTEGER CHECK (percent_complete BETWEEN 0 AND 100),
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL,
    deleted_at        TEXT
);

CREATE INDEX task_update_task ON task_update (task_id, created_at);
CREATE INDEX task_update_meeting ON task_update (meeting_id);

CREATE TABLE note (
    id          TEXT PRIMARY KEY NOT NULL,
    meeting_id  TEXT NOT NULL REFERENCES meeting (id),
    body        TEXT NOT NULL,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    deleted_at  TEXT
);

CREATE INDEX note_meeting ON note (meeting_id);

CREATE TABLE decision (
    id          TEXT PRIMARY KEY NOT NULL,
    meeting_id  TEXT NOT NULL REFERENCES meeting (id),
    title       TEXT NOT NULL,
    body        TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    deleted_at  TEXT
);

CREATE INDEX decision_meeting ON decision (meeting_id);

-- decided_by
CREATE TABLE decision_contact (
    id           TEXT PRIMARY KEY NOT NULL,
    decision_id  TEXT NOT NULL REFERENCES decision (id),
    contact_id   TEXT NOT NULL REFERENCES contact (id),
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL,
    deleted_at   TEXT
);

CREATE UNIQUE INDEX decision_contact_live
    ON decision_contact (decision_id, contact_id) WHERE deleted_at IS NULL;

-- tagged tasks
CREATE TABLE decision_task (
    id           TEXT PRIMARY KEY NOT NULL,
    decision_id  TEXT NOT NULL REFERENCES decision (id),
    task_id      TEXT NOT NULL REFERENCES task (id),
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL,
    deleted_at   TEXT
);

CREATE UNIQUE INDEX decision_task_live
    ON decision_task (decision_id, task_id) WHERE deleted_at IS NULL;
CREATE INDEX decision_task_task ON decision_task (task_id);
