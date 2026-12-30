-- The user manual, searchable from Chat and Help (docs/design/meeting-chat.md).
-- The manual is built into the app, so this is derived data: local, never
-- synced, and rebuilt by search::help when the app's manual changes.

CREATE VIRTUAL TABLE search_help USING fts5 (
    -- The manual page (file stem, e.g. running-a-meeting); not searched.
    page UNINDEXED,
    heading,
    body,
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '2 3'
);

-- Which build of the manual search_help holds.
CREATE TABLE search_help_meta (
    id      INTEGER PRIMARY KEY CHECK (id = 1),
    version TEXT NOT NULL
);
