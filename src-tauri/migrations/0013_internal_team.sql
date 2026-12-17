-- no-transaction
-- The app is now Cadenze and no longer assumes one company: the "Fortinet"
-- team (your own side of the meeting) becomes "Internal". The company name
-- shown for it comes from Settings.
--
-- A CHECK constraint can't be changed in place, so the table is rebuilt the
-- same way as 0004 (https://sqlite.org/lang_altertable.html#otheralter).
-- updated_at is kept as is: renaming the team isn't an edit by anyone, and a
-- newer timestamp would make every contact look changed in a bundle merge.

PRAGMA foreign_keys = OFF;

BEGIN;

CREATE TABLE contact_new (
    id            TEXT PRIMARY KEY NOT NULL,
    -- NULL = shared with all customers (Internal and Partner teams only).
    customer_id   TEXT REFERENCES customer (id),
    team          TEXT NOT NULL CHECK (team IN ('Customer', 'Internal', 'Partner')),
    organization  TEXT NOT NULL DEFAULT '',
    full_name     TEXT NOT NULL,
    title         TEXT NOT NULL DEFAULT '',
    email         TEXT NOT NULL DEFAULT '',
    phone         TEXT NOT NULL DEFAULT '',
    notes         TEXT NOT NULL DEFAULT '',
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    deleted_at    TEXT,
    CHECK (customer_id IS NOT NULL OR team <> 'Customer')
);

INSERT INTO contact_new
    (id, customer_id, team, organization, full_name, title, email, phone, notes,
     created_at, updated_at, deleted_at)
SELECT id, customer_id,
       CASE team WHEN 'Fortinet' THEN 'Internal' ELSE team END,
       organization, full_name, title, email, phone, notes,
       created_at, updated_at, deleted_at
FROM contact;

DROP TABLE contact;
ALTER TABLE contact_new RENAME TO contact;

CREATE INDEX contact_customer ON contact (customer_id);
CREATE UNIQUE INDEX contact_email_live
    ON contact (customer_id, lower(email))
    WHERE deleted_at IS NULL AND email <> '' AND customer_id IS NOT NULL;
CREATE UNIQUE INDEX contact_email_shared_live
    ON contact (lower(email))
    WHERE deleted_at IS NULL AND email <> '' AND customer_id IS NULL;

COMMIT;

PRAGMA foreign_keys = ON;
