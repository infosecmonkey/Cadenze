-- Action-item emails: each person's own list of tasks, sent after a meeting.
-- One row per person per send, like `distribution` for the minutes.
CREATE TABLE action_item_send (
    id          TEXT PRIMARY KEY NOT NULL,
    meeting_id  TEXT NOT NULL REFERENCES meeting (id),
    contact_id  TEXT NOT NULL REFERENCES contact (id),
    -- The address used at the time, kept even if the contact changes later.
    email       TEXT NOT NULL,
    scope       TEXT NOT NULL CHECK (scope IN ('ThisMeeting', 'AllOpen')),
    item_count  INTEGER NOT NULL,
    sent_at     TEXT NOT NULL,
    method      TEXT NOT NULL CHECK (method IN ('SMTP', 'MailClient', 'Manual')),
    status      TEXT NOT NULL CHECK (status IN ('Sent', 'Drafted', 'Failed')),
    error       TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    deleted_at  TEXT
);
CREATE INDEX action_item_send_meeting ON action_item_send (meeting_id);
CREATE INDEX action_item_send_contact ON action_item_send (contact_id);
