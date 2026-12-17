-- no-transaction
-- Shared contacts: a contact with no customer (customer_id NULL) is available
-- to every customer, e.g. the SE themselves and their account manager.
--
-- SQLite cannot drop NOT NULL in place, so the table is rebuilt with the
-- documented procedure (https://sqlite.org/lang_altertable.html#otheralter).
-- Foreign keys must be off for the drop, which needs a connection outside a
-- transaction, hence "no-transaction" and the explicit BEGIN / COMMIT.

PRAGMA foreign_keys = OFF;

BEGIN;

CREATE TABLE contact_new (
    id            TEXT PRIMARY KEY NOT NULL,
    -- NULL = shared with all customers (Fortinet and Partner teams only).
    customer_id   TEXT REFERENCES customer (id),
    team          TEXT NOT NULL CHECK (team IN ('Customer', 'Fortinet', 'Partner')),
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
SELECT id, customer_id, team, organization, full_name, title, email, phone, notes,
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
