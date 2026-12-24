-- cadenze-sync: an ordered log of encrypted row changes, plus encrypted files.
-- The server never sees customer data: only table names, row UUIDs, sizes
-- and times. See docs/design/sync.md.

CREATE TABLE devices (
    id              TEXT PRIMARY KEY NOT NULL,
    name            TEXT NOT NULL,
    -- SHA-256 of the bearer token; the token itself is never stored.
    token_hash      TEXT NOT NULL UNIQUE,
    -- Tailscale login that enrolled it, when the request came through
    -- `tailscale serve`; later requests must match it.
    tailscale_login TEXT,
    created_at      TEXT NOT NULL,
    last_seen_at    TEXT,
    -- The highest change number this device has said it applied.
    acked_seq       INTEGER NOT NULL DEFAULT 0,
    revoked_at      TEXT
);

-- One-time codes from `cadenze-sync add-device`, traded for a token.
CREATE TABLE enrollments (
    code_hash   TEXT PRIMARY KEY NOT NULL,
    name        TEXT NOT NULL,
    created_at  TEXT NOT NULL,
    expires_at  TEXT NOT NULL
);

CREATE TABLE changes (
    seq              INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id        TEXT NOT NULL REFERENCES devices (id),
    client_change_id TEXT NOT NULL UNIQUE,
    tbl              TEXT NOT NULL,
    row_id           TEXT NOT NULL,
    schema           INTEGER NOT NULL,
    nonce            TEXT NOT NULL,
    ciphertext       TEXT NOT NULL,
    received_at      TEXT NOT NULL
);
CREATE INDEX changes_row ON changes (tbl, row_id, seq);

CREATE TABLE blobs (
    sha256      TEXT PRIMARY KEY NOT NULL,
    size        INTEGER NOT NULL,
    device_id   TEXT NOT NULL REFERENCES devices (id),
    created_at  TEXT NOT NULL
);
