-- Minutes PDFs travel with sync: the row carries the SHA-256 of its file, so
-- other devices know what to fetch and can check what they got.
ALTER TABLE minutes_report ADD COLUMN pdf_sha256 TEXT;

-- Files this device has uploaded to the sync server (by plaintext SHA-256).
-- Not synced.
CREATE TABLE sync_files_sent (
    sha256 TEXT PRIMARY KEY NOT NULL
) WITHOUT ROWID;
