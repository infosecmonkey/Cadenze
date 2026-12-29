-- Next steps on a task: short lines of what comes next. Each can be ticked
-- off, or made into a task of its own (converted_task_id then points at it).
CREATE TABLE task_step (
    id                 TEXT PRIMARY KEY NOT NULL,
    task_id            TEXT NOT NULL REFERENCES task (id),
    body               TEXT NOT NULL,
    done               INTEGER NOT NULL DEFAULT 0,
    converted_task_id  TEXT REFERENCES task (id),
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL,
    deleted_at         TEXT
);

CREATE INDEX task_step_task ON task_step (task_id, created_at);

-- Sync, as in 0015.
CREATE TRIGGER task_step_sync_insert AFTER INSERT ON task_step
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('task_step', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;

CREATE TRIGGER task_step_sync_update AFTER UPDATE ON task_step
WHEN (SELECT enabled = 1 AND applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    INSERT INTO sync_outbox (tbl, row_id) VALUES ('task_step', NEW.id)
    ON CONFLICT (tbl, row_id) DO UPDATE SET version = version + 1;
END;

CREATE TRIGGER task_step_stamp AFTER UPDATE ON task_step
WHEN NEW.updated_at <= OLD.updated_at
 AND (SELECT applying = 0 FROM sync_state WHERE id = 1)
BEGIN
    UPDATE task_step SET updated_at = max(
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
        coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', OLD.updated_at, '+0.001 seconds'), '')
    ) WHERE id = NEW.id;
END;

-- Search (0019): a step is found as part of its task.
CREATE TRIGGER search_step_insert AFTER INSERT ON task_step BEGIN
    INSERT INTO search_doc (kind, row_id, task_id, body)
    SELECT 'step', NEW.id, NEW.task_id, NEW.body
    WHERE NEW.deleted_at IS NULL AND trim(NEW.body) <> '';
END;

CREATE TRIGGER search_step_update AFTER UPDATE OF body, deleted_at, task_id ON task_step BEGIN
    DELETE FROM search_doc WHERE row_id = OLD.id AND kind = 'step';
    INSERT INTO search_doc (kind, row_id, task_id, body)
    SELECT 'step', NEW.id, NEW.task_id, NEW.body
    WHERE NEW.deleted_at IS NULL AND trim(NEW.body) <> '';
END;

CREATE TRIGGER search_step_delete AFTER DELETE ON task_step BEGIN
    DELETE FROM search_doc WHERE row_id = OLD.id AND kind = 'step';
END;
