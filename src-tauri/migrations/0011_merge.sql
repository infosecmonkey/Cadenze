-- Merging tasks and notes into one task. The merged ones stay (closed, or
-- hidden for notes) and point at the task they went into, whose History tab
-- shows them. An update copied from that history remembers where it came
-- from, so it isn't sent twice.
ALTER TABLE task ADD COLUMN merged_into_id TEXT REFERENCES task (id);
ALTER TABLE note ADD COLUMN merged_into_task_id TEXT REFERENCES task (id);
ALTER TABLE task_update ADD COLUMN copied_from TEXT;
CREATE INDEX task_merged_into ON task (merged_into_id);
CREATE INDEX note_merged_into ON note (merged_into_task_id);
