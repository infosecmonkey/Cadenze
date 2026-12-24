-- Groundwork for sync between your own devices (docs/design/sync.md).
-- Nothing here changes behaviour while sync is off, except that a row's
-- updated_at can no longer go backwards (see the *_stamp triggers; an
-- unreadable old value counts as older than now).

-- One row: this device's sync status.
CREATE TABLE sync_state (
    id           INTEGER PRIMARY KEY CHECK (id = 1),
    device_id    TEXT,
    -- 1 while sync is on: only then are changes queued in sync_outbox.
    enabled      INTEGER NOT NULL DEFAULT 0,
    -- 1 only inside a transaction that applies rows from another device, so
    -- they are neither queued to be sent back nor re-stamped.
    applying     INTEGER NOT NULL DEFAULT 0,
    -- The last server change number this device has applied.
    cursor       INTEGER NOT NULL DEFAULT 0,
    last_sync_at TEXT,
    last_error   TEXT
);
INSERT INTO sync_state (id) VALUES (1);

-- Rows changed on this device and not yet acknowledged by the server. One
-- entry per row; version goes up on every further change, so an entry read
-- for sending is only cleared if the row didn't change again meanwhile.
CREATE TABLE sync_outbox (
    tbl     TEXT NOT NULL,
    row_id  TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (tbl, row_id)
) WITHOUT ROWID;

-- customer
CREATE TRIGGER customer_sync_insert AFTER INSERT ON customer
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('customer', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER customer_sync_update AFTER UPDATE ON customer
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('customer', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER customer_stamp AFTER UPDATE ON customer
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE customer SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- contact
CREATE TRIGGER contact_sync_insert AFTER INSERT ON contact
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('contact', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER contact_sync_update AFTER UPDATE ON contact
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('contact', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER contact_stamp AFTER UPDATE ON contact
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE contact SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- team
CREATE TRIGGER team_sync_insert AFTER INSERT ON team
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('team', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER team_sync_update AFTER UPDATE ON team
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('team', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER team_stamp AFTER UPDATE ON team
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE team SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- team_member
CREATE TRIGGER team_member_sync_insert AFTER INSERT ON team_member
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('team_member', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER team_member_sync_update AFTER UPDATE ON team_member
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('team_member', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER team_member_stamp AFTER UPDATE ON team_member
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE team_member SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- meeting_series
CREATE TRIGGER meeting_series_sync_insert AFTER INSERT ON meeting_series
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('meeting_series', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER meeting_series_sync_update AFTER UPDATE ON meeting_series
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('meeting_series', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER meeting_series_stamp AFTER UPDATE ON meeting_series
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE meeting_series SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- series_contact
CREATE TRIGGER series_contact_sync_insert AFTER INSERT ON series_contact
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('series_contact', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER series_contact_sync_update AFTER UPDATE ON series_contact
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('series_contact', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER series_contact_stamp AFTER UPDATE ON series_contact
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE series_contact SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- series_distribution
CREATE TRIGGER series_distribution_sync_insert AFTER INSERT ON series_distribution
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('series_distribution', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER series_distribution_sync_update AFTER UPDATE ON series_distribution
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('series_distribution', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER series_distribution_stamp AFTER UPDATE ON series_distribution
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE series_distribution SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- meeting
CREATE TRIGGER meeting_sync_insert AFTER INSERT ON meeting
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('meeting', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER meeting_sync_update AFTER UPDATE ON meeting
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('meeting', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER meeting_stamp AFTER UPDATE ON meeting
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE meeting SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- roll_call
CREATE TRIGGER roll_call_sync_insert AFTER INSERT ON roll_call
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('roll_call', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER roll_call_sync_update AFTER UPDATE ON roll_call
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('roll_call', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER roll_call_stamp AFTER UPDATE ON roll_call
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE roll_call SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- task
CREATE TRIGGER task_sync_insert AFTER INSERT ON task
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('task', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER task_sync_update AFTER UPDATE ON task
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('task', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER task_stamp AFTER UPDATE ON task
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE task SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- task_assignee
CREATE TRIGGER task_assignee_sync_insert AFTER INSERT ON task_assignee
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('task_assignee', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER task_assignee_sync_update AFTER UPDATE ON task_assignee
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('task_assignee', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER task_assignee_stamp AFTER UPDATE ON task_assignee
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE task_assignee SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- task_team
CREATE TRIGGER task_team_sync_insert AFTER INSERT ON task_team
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('task_team', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER task_team_sync_update AFTER UPDATE ON task_team
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('task_team', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER task_team_stamp AFTER UPDATE ON task_team
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE task_team SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- task_update
CREATE TRIGGER task_update_sync_insert AFTER INSERT ON task_update
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('task_update', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER task_update_sync_update AFTER UPDATE ON task_update
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('task_update', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER task_update_stamp AFTER UPDATE ON task_update
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE task_update SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- note
CREATE TRIGGER note_sync_insert AFTER INSERT ON note
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('note', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER note_sync_update AFTER UPDATE ON note
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('note', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER note_stamp AFTER UPDATE ON note
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE note SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- decision
CREATE TRIGGER decision_sync_insert AFTER INSERT ON decision
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('decision', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER decision_sync_update AFTER UPDATE ON decision
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('decision', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER decision_stamp AFTER UPDATE ON decision
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE decision SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- decision_contact
CREATE TRIGGER decision_contact_sync_insert AFTER INSERT ON decision_contact
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('decision_contact', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER decision_contact_sync_update AFTER UPDATE ON decision_contact
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('decision_contact', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER decision_contact_stamp AFTER UPDATE ON decision_contact
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE decision_contact SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- decision_task
CREATE TRIGGER decision_task_sync_insert AFTER INSERT ON decision_task
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('decision_task', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER decision_task_sync_update AFTER UPDATE ON decision_task
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('decision_task', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER decision_task_stamp AFTER UPDATE ON decision_task
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE decision_task SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- minutes_report
CREATE TRIGGER minutes_report_sync_insert AFTER INSERT ON minutes_report
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('minutes_report', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER minutes_report_sync_update AFTER UPDATE ON minutes_report
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('minutes_report', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER minutes_report_stamp AFTER UPDATE ON minutes_report
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE minutes_report SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- distribution
CREATE TRIGGER distribution_sync_insert AFTER INSERT ON distribution
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('distribution', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER distribution_sync_update AFTER UPDATE ON distribution
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('distribution', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER distribution_stamp AFTER UPDATE ON distribution
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE distribution SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- action_item_send
CREATE TRIGGER action_item_send_sync_insert AFTER INSERT ON action_item_send
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('action_item_send', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER action_item_send_sync_update AFTER UPDATE ON action_item_send
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('action_item_send', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;
CREATE TRIGGER action_item_send_stamp AFTER UPDATE ON action_item_send
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE action_item_send SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;
