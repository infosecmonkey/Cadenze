-- Sync engine (docs/design/sync.md, phase 3).

-- Where this device syncs, and what it's called there. The token and the
-- encryption key are in the system keychain, never here.
ALTER TABLE sync_state ADD COLUMN server_url TEXT;
ALTER TABLE sync_state ADD COLUMN device_name TEXT;

-- Rows from other devices that can't be applied yet: their parent hasn't
-- arrived, or they clash with a row here that the other device will
-- renumber. Retried on every sync.
CREATE TABLE sync_held (
    tbl      TEXT NOT NULL,
    row_id   TEXT NOT NULL,
    row_json TEXT NOT NULL,
    reason   TEXT NOT NULL,
    held_at  TEXT NOT NULL,
    PRIMARY KEY (tbl, row_id)
) WITHOUT ROWID;
