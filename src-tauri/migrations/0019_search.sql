-- Search inside meetings (docs/design/meeting-chat.md). Derived data, local
-- to this device and never synced: rebuilt from the rows, which do sync.
--
-- search_doc holds one searchable passage per row (a task, an update, a note,
-- a decision, a meeting's AI summary) or per transcript chunk. search_fts is
-- the FTS5 index over its text. Whether a passage is still live (its meeting
-- or task not deleted) is checked when searching, so these triggers only
-- follow each row's own text.

CREATE TABLE search_doc (
    docid       INTEGER PRIMARY KEY,
    -- task | update | note | decision | summary | transcript
    kind        TEXT NOT NULL,
    -- The source row (for summary and transcript: the meeting).
    row_id      TEXT NOT NULL,
    meeting_id  TEXT,
    task_id     TEXT,
    -- A transcript chunk's start, in seconds.
    at_s        INTEGER,
    body        TEXT NOT NULL
);

CREATE INDEX search_doc_row ON search_doc (row_id, kind);
CREATE INDEX search_doc_meeting ON search_doc (meeting_id);
CREATE INDEX search_doc_task ON search_doc (task_id);

-- Prefix indexes make "device*" fast.
CREATE VIRTUAL TABLE search_fts USING fts5 (
    body,
    content = 'search_doc',
    content_rowid = 'docid',
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '2 3'
);

CREATE TRIGGER search_doc_ai AFTER INSERT ON search_doc BEGIN
    INSERT INTO search_fts (rowid, body) VALUES (NEW.docid, NEW.body);
END;

CREATE TRIGGER search_doc_ad AFTER DELETE ON search_doc BEGIN
    INSERT INTO search_fts (search_fts, rowid, body) VALUES ('delete', OLD.docid, OLD.body);
END;

-- Meetings whose transcript changed. Transcripts are split into chunks in
-- Rust (search::refresh), before each search.
CREATE TABLE search_dirty (
    meeting_id TEXT PRIMARY KEY NOT NULL
) WITHOUT ROWID;

-- Tasks ---------------------------------------------------------------------

CREATE TRIGGER search_task_insert AFTER INSERT ON task BEGIN
    INSERT INTO search_doc (kind, row_id, meeting_id, task_id, body)
    SELECT 'task', NEW.id, NEW.created_in_meeting_id, NEW.id,
           NEW.task_key || ' ' || NEW.title || char(10) || NEW.description
    WHERE NEW.deleted_at IS NULL;
END;

CREATE TRIGGER search_task_update AFTER UPDATE OF task_key, title, description, deleted_at, created_in_meeting_id ON task BEGIN
    DELETE FROM search_doc WHERE row_id = OLD.id AND kind = 'task';
    INSERT INTO search_doc (kind, row_id, meeting_id, task_id, body)
    SELECT 'task', NEW.id, NEW.created_in_meeting_id, NEW.id,
           NEW.task_key || ' ' || NEW.title || char(10) || NEW.description
    WHERE NEW.deleted_at IS NULL;
END;

CREATE TRIGGER search_task_delete AFTER DELETE ON task BEGIN
    DELETE FROM search_doc WHERE row_id = OLD.id AND kind = 'task';
END;

-- Task updates --------------------------------------------------------------

CREATE TRIGGER search_update_insert AFTER INSERT ON task_update BEGIN
    INSERT INTO search_doc (kind, row_id, meeting_id, task_id, body)
    SELECT 'update', NEW.id, NEW.meeting_id, NEW.task_id, NEW.body
    WHERE NEW.deleted_at IS NULL AND trim(NEW.body) <> '';
END;

CREATE TRIGGER search_update_update AFTER UPDATE OF body, deleted_at, meeting_id, task_id ON task_update BEGIN
    DELETE FROM search_doc WHERE row_id = OLD.id AND kind = 'update';
    INSERT INTO search_doc (kind, row_id, meeting_id, task_id, body)
    SELECT 'update', NEW.id, NEW.meeting_id, NEW.task_id, NEW.body
    WHERE NEW.deleted_at IS NULL AND trim(NEW.body) <> '';
END;

CREATE TRIGGER search_update_delete AFTER DELETE ON task_update BEGIN
    DELETE FROM search_doc WHERE row_id = OLD.id AND kind = 'update';
END;

-- Notes ---------------------------------------------------------------------

CREATE TRIGGER search_note_insert AFTER INSERT ON note BEGIN
    INSERT INTO search_doc (kind, row_id, meeting_id, body)
    SELECT 'note', NEW.id, NEW.meeting_id, NEW.body
    WHERE NEW.deleted_at IS NULL AND trim(NEW.body) <> '';
END;

CREATE TRIGGER search_note_update AFTER UPDATE OF body, deleted_at, meeting_id ON note BEGIN
    DELETE FROM search_doc WHERE row_id = OLD.id AND kind = 'note';
    INSERT INTO search_doc (kind, row_id, meeting_id, body)
    SELECT 'note', NEW.id, NEW.meeting_id, NEW.body
    WHERE NEW.deleted_at IS NULL AND trim(NEW.body) <> '';
END;

CREATE TRIGGER search_note_delete AFTER DELETE ON note BEGIN
    DELETE FROM search_doc WHERE row_id = OLD.id AND kind = 'note';
END;

-- Decisions -----------------------------------------------------------------

CREATE TRIGGER search_decision_insert AFTER INSERT ON decision BEGIN
    INSERT INTO search_doc (kind, row_id, meeting_id, body)
    SELECT 'decision', NEW.id, NEW.meeting_id, NEW.title || char(10) || NEW.body
    WHERE NEW.deleted_at IS NULL;
END;

CREATE TRIGGER search_decision_update AFTER UPDATE OF title, body, deleted_at, meeting_id ON decision BEGIN
    DELETE FROM search_doc WHERE row_id = OLD.id AND kind = 'decision';
    INSERT INTO search_doc (kind, row_id, meeting_id, body)
    SELECT 'decision', NEW.id, NEW.meeting_id, NEW.title || char(10) || NEW.body
    WHERE NEW.deleted_at IS NULL;
END;

CREATE TRIGGER search_decision_delete AFTER DELETE ON decision BEGIN
    DELETE FROM search_doc WHERE row_id = OLD.id AND kind = 'decision';
END;

-- Meetings: the AI summary here, the transcript through search_dirty --------

CREATE TRIGGER search_meeting_insert AFTER INSERT ON meeting BEGIN
    INSERT INTO search_doc (kind, row_id, meeting_id, body)
    SELECT 'summary', NEW.id, NEW.id, NEW.ai_summary
    WHERE trim(coalesce(NEW.ai_summary, '')) <> '';
    INSERT OR IGNORE INTO search_dirty (meeting_id)
    SELECT NEW.id WHERE NEW.transcript IS NOT NULL;
END;

CREATE TRIGGER search_meeting_summary AFTER UPDATE OF ai_summary ON meeting BEGIN
    DELETE FROM search_doc WHERE row_id = OLD.id AND kind = 'summary';
    INSERT INTO search_doc (kind, row_id, meeting_id, body)
    SELECT 'summary', NEW.id, NEW.id, NEW.ai_summary
    WHERE trim(coalesce(NEW.ai_summary, '')) <> '';
END;

CREATE TRIGGER search_meeting_transcript AFTER UPDATE OF transcript ON meeting
WHEN NEW.transcript IS NOT OLD.transcript BEGIN
    INSERT OR IGNORE INTO search_dirty (meeting_id) VALUES (NEW.id);
END;

CREATE TRIGGER search_meeting_delete AFTER DELETE ON meeting BEGIN
    DELETE FROM search_doc WHERE row_id = OLD.id AND kind IN ('summary', 'transcript');
    DELETE FROM search_dirty WHERE meeting_id = OLD.id;
END;

-- What's already here -------------------------------------------------------

INSERT INTO search_doc (kind, row_id, meeting_id, task_id, body)
SELECT 'task', id, created_in_meeting_id, id, task_key || ' ' || title || char(10) || description
FROM task WHERE deleted_at IS NULL;

INSERT INTO search_doc (kind, row_id, meeting_id, task_id, body)
SELECT 'update', id, meeting_id, task_id, body
FROM task_update WHERE deleted_at IS NULL AND trim(body) <> '';

INSERT INTO search_doc (kind, row_id, meeting_id, body)
SELECT 'note', id, meeting_id, body
FROM note WHERE deleted_at IS NULL AND trim(body) <> '';

INSERT INTO search_doc (kind, row_id, meeting_id, body)
SELECT 'decision', id, meeting_id, title || char(10) || body
FROM decision WHERE deleted_at IS NULL;

INSERT INTO search_doc (kind, row_id, meeting_id, body)
SELECT 'summary', id, id, ai_summary
FROM meeting WHERE trim(coalesce(ai_summary, '')) <> '';

INSERT INTO search_dirty (meeting_id)
SELECT id FROM meeting WHERE transcript IS NOT NULL;
