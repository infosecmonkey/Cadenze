-- Which running meetings were started on this device. Not synced: with sync,
-- another Mac's running meeting shows here as InProgress, and this device
-- must not stop it on close or on launch, or count it as its own.
CREATE TABLE meeting_here (
    meeting_id TEXT PRIMARY KEY NOT NULL
) WITHOUT ROWID;

-- Whatever runs now was started here (sync wasn't usable before this).
INSERT INTO meeting_here (meeting_id)
SELECT id FROM meeting WHERE status = 'InProgress' AND deleted_at IS NULL;

-- Started here: not while applying another device's rows.
CREATE TRIGGER meeting_here_start AFTER UPDATE OF status ON meeting
WHEN NEW.status = 'InProgress' AND OLD.status <> 'InProgress'
  AND (SELECT applying FROM sync_state WHERE id = 1) = 0
BEGIN
    INSERT OR IGNORE INTO meeting_here (meeting_id) VALUES (NEW.id);
END;

CREATE TRIGGER meeting_here_insert AFTER INSERT ON meeting
WHEN NEW.status = 'InProgress' AND (SELECT applying FROM sync_state WHERE id = 1) = 0
BEGIN
    INSERT OR IGNORE INTO meeting_here (meeting_id) VALUES (NEW.id);
END;

-- Stopped anywhere (here, or on another device and synced in).
CREATE TRIGGER meeting_here_end AFTER UPDATE OF status ON meeting
WHEN NEW.status <> 'InProgress'
BEGIN
    DELETE FROM meeting_here WHERE meeting_id = NEW.id;
END;

-- Set after restoring a backup: the next pull starts over and includes this
-- device's own earlier changes, so it catches up with the server again.
ALTER TABLE sync_state ADD COLUMN include_own INTEGER NOT NULL DEFAULT 0;
