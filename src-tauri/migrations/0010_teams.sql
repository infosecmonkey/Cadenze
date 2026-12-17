-- Teams of contacts (Networking Team, Dev Team); a person can be in several.
-- A team belongs to a customer, or (customer_id NULL) is shared with all
-- customers, like shared contacts. A task can be owned by teams as well as,
-- or instead of, people.
CREATE TABLE team (
    id           TEXT PRIMARY KEY NOT NULL,
    customer_id  TEXT REFERENCES customer (id),
    name         TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL,
    deleted_at   TEXT
);
CREATE INDEX team_customer ON team (customer_id);

CREATE TABLE team_member (
    id          TEXT PRIMARY KEY NOT NULL,
    team_id     TEXT NOT NULL REFERENCES team (id),
    contact_id  TEXT NOT NULL REFERENCES contact (id),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    deleted_at  TEXT
);
CREATE UNIQUE INDEX team_member_live ON team_member (team_id, contact_id) WHERE deleted_at IS NULL;
CREATE INDEX team_member_contact ON team_member (contact_id);

CREATE TABLE task_team (
    id          TEXT PRIMARY KEY NOT NULL,
    task_id     TEXT NOT NULL REFERENCES task (id),
    team_id     TEXT NOT NULL REFERENCES team (id),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    deleted_at  TEXT
);
CREATE UNIQUE INDEX task_team_live ON task_team (task_id, team_id) WHERE deleted_at IS NULL;
CREATE INDEX task_team_team ON task_team (team_id);
